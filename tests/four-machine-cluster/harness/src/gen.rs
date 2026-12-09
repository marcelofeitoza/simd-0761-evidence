//! The traffic generator: the fifth process. It reads the file `mode` in its work folder twice a second:
//!   idle       nothing is sent
//!   mixed      the mixed traffic only, about 40 transactions a second (table in README)
//!   mixed+bn   the mixed traffic and the BN254 load
//!   mixed+bls  the mixed traffic and the BLS12-381 load (the same chains with parameters = 1)
//!   stop       exit
//! Every transaction that a node accepted is written to sent/<start>.log with the outcome it must have.
use crate::{refhash::Reference, rpc::*, traffic::*, Work};
use solana_hash::Hash;
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_pubkey::Pubkey;
use std::{
    collections::HashMap,
    fs,
    io::Write,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, RwLock,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub const MIXED_RATE: f64 = 40.0;
pub const LOAD_RATE: f64 = 45.0;
pub const LOAD_COUNT: u16 = 20;
pub const LOAD_LIMIT: u32 = 1_000_000;
const POOL: usize = 512;

pub struct Item {
    pub class: &'static str,
    pub gated: bool,
    pub expect: Expect,
    pub prog: usize,
    /// the largest input count of a hash this transaction computes when it succeeds (0: none)
    pub nmax: u8,
    pub data: Vec<u8>,
    pub limit: u32,
    /// which case, vector or input count (for the coverage counts)
    pub tag: u64,
}

/// One row of a calibration file: the limits of the price check for one input count.
#[derive(Clone, Debug)]
pub struct Cu {
    pub ok: u32,
    pub sys: u32,
    pub t_sys: String,
    pub t_late: String,
}
pub fn load_cu(w: &Work, prog: usize, p: u64) -> Option<HashMap<u8, Cu>> {
    let text = fs::read_to_string(w.dir.join(format!("cu-{prog}-{p}.txt"))).ok()?;
    let mut out = HashMap::new();
    for l in text.lines() {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() == 5 {
            out.insert(f[0].parse().ok()?, Cu { ok: f[1].parse().ok()?, sys: f[2].parse().ok()?, t_sys: f[3].into(), t_late: f[4].into() });
        }
    }
    (out.len() == 12).then_some(out)
}

pub struct Gen {
    pub w: Work,
    pub reference: Reference,
    pub cases: Vec<Case>,
    pub bn_cases: Vec<(Call, Expect)>,
    pub vectors: Vec<(Call, [u8; 32])>,
    pub cu: RwLock<HashMap<(usize, u64), HashMap<u8, Cu>>>,
    pub nonce: AtomicU64,
}

fn int(i: u64) -> Vec<u8> {
    let mut v = vec![0u8; 24];
    v.extend_from_slice(&i.to_be_bytes());
    v
}

impl Gen {
    pub fn new(w: Work) -> Gen {
        let reference = w.reference();
        let cases = cases(&reference);
        let bn_cases = cases.iter().filter_map(as_bn254).collect();
        let tv: serde_json::Value = serde_json::from_str(&fs::read_to_string(w.dir.join("test-vectors.json")).unwrap()).unwrap();
        let vectors = tv["vectors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                let little = v["endianness"].as_str() == Some("little");
                let inputs: Vec<Vec<u8>> = v["inputs"].as_array().unwrap().iter().map(|x| crate::refhash::unhex(x.as_str().unwrap())).collect();
                let out: [u8; 32] = crate::refhash::unhex(v["output"].as_str().unwrap()).try_into().unwrap();
                (Call::new(1, little as u64, &inputs), out)
            })
            .collect::<Vec<_>>();
        assert_eq!(vectors.len(), 96);
        // the reference must give the published answers, or nothing below means anything
        for (c, out) in &vectors {
            assert_eq!(&c.bls(&reference), out, "the reference does not reproduce a test vector");
        }
        let start = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
        Gen { w, reference, cases, bn_cases, vectors, cu: RwLock::new(HashMap::new()), nonce: AtomicU64::new(start << 16) }
    }

    fn reload_cu(&self) {
        let mut g = self.cu.write().unwrap();
        for prog in 0..2 {
            for p in 0..2 {
                if !g.contains_key(&(prog, p)) {
                    if let Some(t) = load_cu(&self.w, prog, p) {
                        eprintln!("calibration of program {prog}, parameters {p} loaded");
                        g.insert((prog, p), t);
                    }
                }
            }
        }
    }

    /// The i-th transaction of the mixed traffic.
    pub fn mixed(&self, i: u64) -> Item {
        let nonce = self.nonce.fetch_add(1, Ordering::Relaxed);
        let (k, m) = (i % 16, i / 16);
        let prog = (m % 2) as usize;
        let n = (m % 12 + 1) as usize;
        let little = (m / 12) % 2 == 1;
        let e = little as u64;
        let mut rnd = Rand(nonce);
        let item = |class, gated, expect, nmax: usize, data, limit| Item { class, gated, expect, prog, nmax: nmax as u8, data, limit, tag: 0 };
        let idx = m * 2 + (k == 15) as u64;
        let tag = match k {
            4 | 13 => (m * 2 + (k == 13) as u64) % 96,
            5 | 6 => (m * 2 + k - 5) % self.cases.len() as u64,
            7 => m % self.bn_cases.len() as u64,
            8 => m % 8,
            9 | 15 => idx % 12 + 1 + 100 * ((idx / 12) % 2) + 1000 * ((idx / 24) % 4),
            10 | 11 => 2 + 100 * little as u64,
            _ => n as u64 + 100 * little as u64,
        };
        let mut it = match k {
            0 | 10 => {
                let (n, count) = if k == 0 { (n, 3) } else { (2, 16) };
                let start = order(rnd.element(true), little);
                let y = chain(None, little, n, n, count, start);
                item(if k == 0 { "bn-chain" } else { "bn-chain16" }, false, Expect::Ok, n, chain_data(nonce, 0, e, n as u8, n as u8, count as u16, &start, &y), 200_000)
            }
            2 | 11 | 12 => {
                let (n, count) = if k == 11 { (2, 16) } else { (n, 3) };
                let start = order(rnd.element(false), little);
                let y = chain(Some(&self.reference), little, n, n, count, start);
                item(if k == 11 { "bls-chain16" } else { "bls-chain" }, true, Expect::Ok, n, chain_data(nonce, 1, e, n as u8, n as u8, count as u16, &start, &y), 200_000)
            }
            1 | 14 => {
                let inputs: Vec<Vec<u8>> = (0..n).map(|_| order(rnd.element(true), little).to_vec()).collect();
                let c = Call::new(0, e, &inputs);
                item("bn-call", false, Expect::Hash(c.bn254().unwrap()), n, c.data(nonce), 100_000)
            }
            3 => {
                let inputs: Vec<Vec<u8>> = (0..n).map(|_| order(rnd.element(false), little).to_vec()).collect();
                let c = Call::new(1, e, &inputs);
                item("bls-call", true, Expect::Hash(c.bls(&self.reference)), n, c.data(nonce), 100_000)
            }
            4 | 13 => {
                let (c, out) = &self.vectors[((m * 2 + (k == 13) as u64) % 96) as usize];
                item("vector", true, Expect::Hash(*out), c.inputs.len(), c.data(nonce), 100_000)
            }
            5 | 6 => {
                let c = &self.cases[((m * 2 + k - 5) % self.cases.len() as u64) as usize];
                let nmax = if matches!(c.want, Expect::Hash(_)) { c.call.inputs.len() } else { 0 };
                item("case1", c.call.parameters == 1, c.want.clone(), nmax, c.call.data(nonce), 100_000)
            }
            7 => {
                let (c, want) = &self.bn_cases[(m % self.bn_cases.len() as u64) as usize];
                item("case0", false, want.clone(), 0, c.data(nonce), 100_000)
            }
            8 => {
                let values = [2u64, 3, 4, 255, 1 << 32, (1 << 32) + 1, (1 << 63) + 1, u64::MAX];
                let c = Call::new(values[(m % values.len() as u64) as usize], e, &[int(1), int(2)]);
                item("unknown", false, Expect::Abort(ERR_PARAMS.into()), 0, c.data(nonce), 100_000)
            }
            _ => {
                // the price: one call of n inputs at four limits (k = 9 or 15)
                let (n, p, variant) = ((idx % 12 + 1) as u8, (idx / 12) % 2, (idx / 24) % 4);
                let c = Call::new(p, 0, &(1..=n as u64).map(int).collect::<Vec<_>>());
                let g = self.cu.read().unwrap();
                // before the feature is active the value 1 has no price of its own: it is refused first
                let Some(t) = g.get(&(prog, p)).or_else(|| g.get(&(prog, 0))).and_then(|t| t.get(&n)) else {
                    let c = Call::new(0, 0, &(1..=n as u64).map(int).collect::<Vec<_>>());
                    let mut it = item("bn-call", false, Expect::Hash(c.bn254().unwrap()), n as usize, c.data(nonce), 100_000);
                    it.tag = n as u64;
                    return it;
                };
                let hash = if p == 1 { c.bls(&self.reference) } else { c.bn254().unwrap() };
                let (class, limit, expect) = match variant {
                    0 => ("cu-exact-total", t.ok, Expect::Hash(hash)),
                    1 => ("cu-total-minus-1", t.ok - 1, Expect::Budget(t.t_late.clone())),
                    2 => ("cu-syscall-short", t.sys, Expect::Budget(t.t_sys.clone())),
                    _ => ("cu-syscall-exact", t.sys + 1, Expect::Budget(t.t_late.clone())),
                };
                Item { class, gated: p == 1, expect, prog, nmax: if variant == 0 { n } else { 0 }, data: c.data(nonce), limit, tag: 0 }
            }
        };
        it.tag = tag;
        it
    }
}

/// The load: chains through all 12 input counts, `LOAD_COUNT` hashes each. The same starts for both fields.
pub fn pool(g: &Gen, bls: bool) -> Vec<(bool, [u8; 32], [u8; 32])> {
    let t = Instant::now();
    let out: Vec<(bool, [u8; 32], [u8; 32])> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..16)
            .map(|part| {
                s.spawn(move || {
                    (part..POOL)
                        .step_by(16)
                        .map(|j| {
                            let little = j % 2 == 1;
                            let start = order(Rand(0x10ad_0000 + j as u64).element(true), little);
                            let y = chain(if bls { Some(&g.reference) } else { None }, little, 1, 12, LOAD_COUNT as usize, start);
                            (j, (little, start, y))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let mut all: Vec<_> = hs.into_iter().flat_map(|h| h.join().unwrap()).collect();
        all.sort_by_key(|x| x.0);
        all.into_iter().map(|x| x.1).collect()
    });
    eprintln!("{} load chains of {} hashes made in {:.1} s", if bls { "BLS12-381" } else { "BN254" }, 12 * LOAD_COUNT as usize, t.elapsed().as_secs_f32());
    out
}

pub fn run(w: Work, targets: Vec<String>) {
    let g = Arc::new(Gen::new(w.clone()));
    g.reload_cu();
    let pools = Arc::new([pool(&g, false), pool(&g, true)]);
    let rpcs: Arc<Vec<Rpc>> = Arc::new(targets.iter().map(|a| Rpc::new(a)).collect());
    let payers: Arc<Vec<Keypair>> = Arc::new(w.payers());
    let progs = w.programs();
    let records = Arc::new(w.records());
    let bh: Arc<RwLock<Option<Hash>>> = Arc::new(RwLock::new(None));
    let mode = Arc::new(RwLock::new(String::from("idle")));
    fs::create_dir_all(w.dir.join("sent")).unwrap();
    let start = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
    let log = Arc::new(Mutex::new(fs::File::create(w.dir.join(format!("sent/{start}.log"))).unwrap()));
    let counter = Arc::new(AtomicU64::new(0));
    eprintln!("generator up: {} targets, {} payers", rpcs.len(), payers.len());

    // the blockhash, the mode and the calibration
    {
        let (rpcs, bh, mode, g, w) = (rpcs.clone(), bh.clone(), mode.clone(), g.clone(), w.clone());
        std::thread::spawn(move || {
            let mut n = 0u64;
            loop {
                if n % 2 == 0 {
                    for r in rpcs.iter() {
                        if let Ok(h) = r.blockhash() {
                            *bh.write().unwrap() = Some(h);
                            break;
                        }
                    }
                }
                let m = fs::read_to_string(w.dir.join("mode")).unwrap_or_else(|_| "idle".into()).trim().to_string();
                if *mode.read().unwrap() != m {
                    eprintln!("{} mode {m}", now_ms());
                    *mode.write().unwrap() = m;
                }
                if n % 20 == 0 {
                    g.reload_cu();
                }
                n += 1;
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }
    let stream = |load: bool, rate: f64| {
        let (g, rpcs, payers, records, bh, mode, log, counter, pools) = (g.clone(), rpcs.clone(), payers.clone(), records.clone(), bh.clone(), mode.clone(), log.clone(), counter.clone(), pools.clone());
        std::thread::spawn(move || {
            let mut i = 0u64;
            let mut t0 = Instant::now();
            let mut sent = 0u64;
            loop {
                let m = mode.read().unwrap().clone();
                if m == "stop" {
                    return;
                }
                let on = if load { m == "mixed+bn" || m == "mixed+bls" } else { m.starts_with("mixed") };
                if !on {
                    std::thread::sleep(Duration::from_millis(100));
                    t0 = Instant::now();
                    sent = 0;
                    continue;
                }
                let due = t0 + Duration::from_secs_f64(sent as f64 / rate);
                if let Some(d) = due.checked_duration_since(Instant::now()) {
                    std::thread::sleep(d);
                }
                sent += 1;
                let Some(h) = bh.read().unwrap().clone() else { continue };
                let item = if load {
                    let bls = m == "mixed+bls";
                    let (little, start, y) = pools[bls as usize][(i % POOL as u64) as usize];
                    let nonce = g.nonce.fetch_add(1, Ordering::Relaxed);
                    Item {
                        class: if bls { "load-bls" } else { "load-bn" },
                        gated: bls,
                        expect: Expect::Ok,
                        prog: (i / POOL as u64 % 2) as usize,
                        nmax: 12,
                        data: chain_data(nonce, bls as u64, little as u64, 1, 12, LOAD_COUNT, &start, &y),
                        limit: LOAD_LIMIT,
                        tag: i % POOL as u64,
                    }
                } else {
                    g.mixed(i)
                };
                i += 1;
                let c = counter.fetch_add(1, Ordering::Relaxed);
                let j = (c % payers.len() as u64) as usize;
                let ix = Instruction { program_id: progs[item.prog], accounts: vec![AccountMeta::new(records[item.prog][j], false)], data: item.data.clone() };
                let (w, sig) = wire(&[ix_cu_limit(item.limit), ix], &payers[j], &[], &h);
                let mut ok = false;
                for t in 0..rpcs.len() {
                    if rpcs[(c as usize + t) % rpcs.len()].send_wire(&w).is_ok() {
                        ok = true;
                        break;
                    }
                }
                if ok {
                    let line = format!("{} {sig} {} {} {} {} {} {m} {}\n", now_ms(), item.class, item.gated as u8, item.expect.token(), item.prog, item.nmax, item.tag);
                    log.lock().unwrap().write_all(line.as_bytes()).unwrap();
                }
            }
        })
    };
    let a = stream(false, MIXED_RATE);
    let b = stream(true, LOAD_RATE);
    a.join().unwrap();
    b.join().unwrap();
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}

/// The limits of the price check, found by simulation on a patched Agave node: `ok` is the smallest limit at which the
/// call succeeds; `sys` the largest at which the syscall itself runs out (the reason in the log differs from the one of
/// a later instruction running out). Written to cu-<program>-<parameters>.txt.
pub fn calibrate(w: &Work, rpc: &Rpc, p: u64) -> Result<(), String> {
    let payers = w.payers();
    let progs = w.programs();
    let records = w.records();
    let reference = w.reference();
    for prog in 0..2 {
        let mut out = String::new();
        for n in 1..=12u8 {
            let c = Call::new(p, 0, &(1..=n as u64).map(int).collect::<Vec<_>>());
            let ix = |limit: u32| {
                let ix = Instruction { program_id: progs[prog], accounts: vec![AccountMeta::new(records[prog][0], false)], data: c.data(n as u64) };
                wire(&[ix_cu_limit(limit), ix], &payers[0], &[], &Hash::default()).0
            };
            let sim = |limit: u32| rpc.simulate(&ix(limit));
            let (err, used, logs) = sim(1_400_000)?;
            if err.is_some() {
                return Err(format!("n = {n}, parameters {p}: the call fails with all units: {err:?} {logs:?}"));
            }
            let want = if p == 1 { c.bls(&reference) } else { c.bn254().unwrap() };
            let _ = want;
            // smallest limit that succeeds
            let (mut lo, mut hi) = (1u32, 1_400_000u32);
            while lo < hi {
                let mid = (lo + hi) / 2;
                if sim(mid)?.0.is_none() {
                    hi = mid
                } else {
                    lo = mid + 1
                }
            }
            let ok = lo;
            let late = norm(&why(&sim(ok - 1)?.2));
            // largest limit below `ok` whose reason differs from that of a late instruction. Far below, an early
            // instruction runs out and reads like a late one, so step down from `ok` until the reason changes.
            let hi0 = ok - 1;
            let mut lo = hi0;
            loop {
                lo = lo.saturating_sub(32);
                if lo == 0 || ok - lo > 5_000 {
                    return Err(format!("n = {n}: no limit where the syscall itself runs out is distinguishable: {late}"));
                }
                if norm(&why(&sim(lo)?.2)) != late {
                    break;
                }
            }
            let mut hi = hi0;
            while lo + 1 < hi {
                let mid = (lo + hi) / 2;
                if norm(&why(&sim(mid)?.2)) == late {
                    hi = mid
                } else {
                    lo = mid
                }
            }
            let sys = lo;
            let t_sys = norm(&why(&sim(sys)?.2));
            let t_exact = norm(&why(&sim(sys + 1)?.2));
            if t_exact != late {
                return Err(format!("n = {n}: at {} the reason is {t_exact:?}, not {late:?}", sys + 1));
            }
            let cost = 61 * (n as u32) * (n as u32) + 542;
            eprintln!("program {prog} parameters {p} n {n}: succeeds from {ok} (simulated {used}); the syscall runs out at {sys} ({t_sys:?}), with one more unit a later instruction does ({late:?}); {} units between them and the end, cost {cost}", ok - sys - 1);
            out.push_str(&format!("{n}\t{ok}\t{sys}\t{t_sys}\t{late}\n"));
        }
        fs::write(w.dir.join(format!("cu-{prog}-{p}.txt")), out).unwrap();
    }
    Ok(())
}

pub fn records_meta(records: &[Pubkey]) -> Vec<AccountMeta> {
    records.iter().map(|r| AccountMeta::new(*r, false)).collect()
}
