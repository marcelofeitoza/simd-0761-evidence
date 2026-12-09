//! A model (not the chain) of the forest under concurrent payments, for the question the chain run
//! cannot answer with a few dozen proofs: how many live nodes, how often a merge fact goes stale,
//! how often the program must fall back to a hash in its own code.
//!
//! Payments arrive as a Poisson process of rate `lambda` per second. Each one reads the state when
//! it starts (that is when its proof is made), offers one merge fact chosen from that snapshot, and
//! lands `delay` seconds later (uniform in [d/2, 3d/2]). Landing applies the same rules as
//! program/src/lib.rs: KIND_B applies the fact only if both nodes are still live (else it is stale),
//! inserts the new level-1 node, and merges one pair in program code if more than LIVE_MAX = 40 are
//! live. KIND_A always merges the lowest pair in program code, which needs no snapshot.
//! Hash values do not matter here, so nodes are numbers.
use ark_std::rand::{rngs::StdRng, Rng, SeedableRng};
use std::collections::{BTreeMap, VecDeque};

const LIVE_MAX: usize = 40;

#[derive(Clone)]
struct State {
    /// level -> live node ids, oldest first
    by_level: BTreeMap<u8, VecDeque<u64>>,
    next_id: u64,
    live: usize,
}
impl State {
    fn new() -> Self {
        State { by_level: BTreeMap::new(), next_id: 0, live: 0 }
    }
    fn insert(&mut self, level: u8) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.by_level.entry(level).or_default().push_back(id);
        self.live += 1;
        id
    }
    fn is_live(&self, level: u8, id: u64) -> bool {
        self.by_level.get(&level).map(|q| q.contains(&id)).unwrap_or(false)
    }
    fn remove(&mut self, level: u8, id: u64) {
        let q = self.by_level.get_mut(&level).unwrap();
        let i = q.iter().position(|x| *x == id).unwrap();
        q.remove(i);
        self.live -= 1;
    }
    fn lowest_pair(&self) -> Option<(u8, u64, u64)> {
        self.by_level.iter().find(|(_, q)| q.len() >= 2).map(|(l, q)| (*l, q[0], q[1]))
    }
    /// uniform over all pairs of live nodes on the same level (the wallet rule of forest.rs random_pairs)
    fn random_pair(&self, rng: &mut StdRng) -> Option<(u8, u64, u64)> {
        let total: usize = self.by_level.values().map(|q| q.len() * q.len().saturating_sub(1) / 2).sum();
        if total == 0 {
            return None;
        }
        let mut pick = rng.gen_range(0..total);
        for (l, q) in &self.by_level {
            let n = q.len() * q.len().saturating_sub(1) / 2;
            if pick < n {
                for i in 0..q.len() {
                    for j in i + 1..q.len() {
                        if pick == 0 {
                            return Some((*l, q[i], q[j]));
                        }
                        pick -= 1;
                    }
                }
            }
            pick -= n;
        }
        unreachable!()
    }
    fn merge(&mut self, l: u8, a: u64, b: u64) {
        self.remove(l, a);
        self.remove(l, b);
        self.insert(l + 1);
    }
    fn merge_lowest(&mut self) -> bool {
        match self.lowest_pair() {
            Some((l, a, b)) => {
                self.merge(l, a, b);
                true
            }
            None => false,
        }
    }
}

#[derive(Default)]
struct Out {
    stale: u64,
    applied: u64,
    no_offer: u64,
    fallback: u64,
    max_live: usize,
    over_32: u64,
    live_hist: Vec<u64>,
}

fn run_b(lambda: f64, delay: f64, n: u64, random_rule: bool, k: usize, seed: u64, live_max: usize) -> Out {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut st = State::new();
    let mut out = Out { live_hist: vec![0; 200], ..Default::default() };
    // pending landings: (land time, offers)
    let mut pending: Vec<(f64, Vec<(u8, u64, u64)>)> = Vec::new();
    let mut t = 0.0f64;
    let mut started = 0u64;
    let mut landed = 0u64;
    while landed < n {
        let next_arrival = if started < n { t - (1.0 - rng.gen::<f64>()).ln() / lambda } else { f64::INFINITY };
        // land everything due before the next arrival, in landing order
        pending.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        while !pending.is_empty() && pending[0].0 <= next_arrival {
            let (_, offers) = pending.remove(0);
            if offers.is_empty() {
                out.no_offer += 1;
            }
            for (l, a, b) in offers {
                if st.is_live(l, a) && st.is_live(l, b) {
                    st.merge(l, a, b);
                    out.applied += 1;
                } else {
                    out.stale += 1;
                }
            }
            st.insert(1);
            if st.live > live_max && st.merge_lowest() {
                out.fallback += 1;
            }
            out.max_live = out.max_live.max(st.live);
            if st.live > live_max.min(128) - 8 {
                out.over_32 += 1;
            }
            out.live_hist[st.live.min(199)] += 1;
            landed += 1;
        }
        if started < n {
            t = next_arrival;
            // up to k facts on disjoint nodes, chosen in a scratch copy of the snapshot
            let mut scratch = st.clone();
            let mut offers = Vec::new();
            for _ in 0..k {
                let o = if random_rule { scratch.random_pair(&mut rng) } else { scratch.lowest_pair() };
                match o {
                    Some((l, a, b)) => {
                        scratch.remove(l, a);
                        scratch.remove(l, b);
                        offers.push((l, a, b));
                    }
                    None => break,
                }
            }
            let d = delay * (0.5 + rng.gen::<f64>());
            pending.push((t + d, offers));
            started += 1;
        }
    }
    out
}

fn pct(h: &[u64], q: f64) -> usize {
    let total: u64 = h.iter().sum();
    let mut acc = 0u64;
    for (i, c) in h.iter().enumerate() {
        acc += c;
        if acc as f64 >= q * total as f64 {
            return i;
        }
    }
    h.len() - 1
}

fn main() {
    // KIND_A: the program decides at landing, so concurrency does not matter. 2^20 payments.
    let mut st = State::new();
    let (mut max_live, mut no_merge) = (0usize, 0u64);
    let n_a: u64 = 1 << 20;
    for _ in 0..n_a {
        st.insert(1);
        if !st.merge_lowest() {
            no_merge += 1;
        }
        max_live = max_live.max(st.live);
    }
    let top = st.by_level.iter().filter(|(_, q)| !q.is_empty()).map(|(l, _)| *l).max().unwrap();
    println!(
        "SIM A | {n_a} payments ({} leaves) | at most one in-program merge each; payments with nothing to merge: {no_merge} | max live nodes {max_live} | live now {} | highest level {top}",
        2 * n_a,
        st.live
    );
    // the pigeonhole bound, checked on the model: with one merge after each insert, live <= 32
    println!("SIM A | bound: 33 nodes on levels 1..32 always hold a pair, so live <= 32. Max seen {max_live} <= 32: {}", max_live <= 32);

    println!("SIM B | facts offered per payment | lambda (payments/s) | mean delay (s) | rule | payments | facts applied | stale | payments with no fact to offer | in-program fallbacks | live p50 | p99 | max | payments landing with > 32 live");
    // what a larger table would do (NOT built): LIVE_MAX 120 and 128 anchors, 3 facts, random pairs
    println!("SIM B-wide | (not built) LIVE_MAX 120, 128 anchors, 3 facts, random pairs | lambda | delay | payments | stale | in-program fallbacks | live p50 | p99 | max | payments landing with > 112 live");
    for &(lambda, delay) in &[(1.0, 3.0), (5.0, 3.0), (20.0, 3.0), (1.0, 20.0), (100.0, 3.0)] {
        let n = 100_000u64;
        let o = run_b(lambda, delay, n, true, 3, 7, 120);
        println!(
            "SIM B-wide | {lambda} | {delay} | {n} | {} ({:.2} %) | {} ({:.3} %) | {} | {} | {} | {}",
            o.stale,
            100.0 * o.stale as f64 / n as f64,
            o.fallback,
            100.0 * o.fallback as f64 / n as f64,
            pct(&o.live_hist, 0.5),
            pct(&o.live_hist, 0.99),
            o.max_live,
            o.over_32
        );
    }
    for k in [1usize, 2, 3] {
    for &(lambda, delay) in &[(0.1, 3.0), (1.0, 3.0), (5.0, 3.0), (20.0, 3.0), (100.0, 3.0), (1.0, 20.0), (20.0, 20.0), (400.0, 3.0)] {
        for random_rule in [false, true] {
            let n = 100_000u64;
            let o = run_b(lambda, delay, n, random_rule, k, 7, LIVE_MAX);
            println!(
                "SIM B | {k} | {lambda} | {delay} | {} | {n} | {} | {} ({:.2} %) | {} | {} ({:.3} %) | {} | {} | {} | {} ({:.3} %)",
                if random_rule { "random pairs" } else { "lowest oldest pairs" },
                o.applied,
                o.stale,
                100.0 * o.stale as f64 / n as f64,
                o.no_offer,
                o.fallback,
                100.0 * o.fallback as f64 / n as f64,
                pct(&o.live_hist, 0.5),
                pct(&o.live_hist, 0.99),
                o.max_live,
                o.over_32,
                100.0 * o.over_32 as f64 / n as f64
            );
        }
    }
    }
}
