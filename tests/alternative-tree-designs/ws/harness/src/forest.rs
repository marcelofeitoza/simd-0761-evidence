//! Host model of the forest account, written independently of the program (arkworks arithmetic,
//! the reference hash of poseidon.rs). After every transaction the run compares the account bytes
//! on chain with `account_bytes()` of this model. It also keeps every parent link, which is what a
//! wallet needs to build its membership path.
use crate::circuit::M;
use crate::poseidon::{le, Params};
use ark_bls12_381::Fr;
use ark_ff::Zero;
use std::collections::HashMap;

pub const SLOTS: usize = 256;
pub const SLOT: usize = 48;
pub const HEADER: usize = 32;
pub const FOREST_LEN: usize = HEADER + SLOTS * SLOT;
pub const LIVE_MAX: u32 = 40;
pub const KIND_A: u8 = 1;
pub const KIND_B: u8 = 2;
pub const KIND_STD: u8 = 3;

#[derive(Clone, Debug)]
pub struct Slot {
    pub value: Fr,
    pub seq: u64,
    pub level: u8,
    pub live: bool,
}

#[derive(Clone)]
pub struct Forest {
    pub kind: u8,
    pub slots: Vec<Option<Slot>>,
    pub wptr: usize,
    pub seq: u64,
    pub live: u32,
    pub stale: u32,
    pub leaves: u64,
    /// child value bytes -> (parent value, sibling value, child is the right one)
    pub up: HashMap<[u8; 32], (Fr, Fr, bool)>,
    pub merges_in_program: u64,
}

/// What one payment did to the forest.
#[derive(Clone, Debug, Default)]
pub struct Effect {
    pub merged_in_program: bool,
    pub fact_applied: bool,
    pub fact_stale: bool,
    /// Facts mode: how many offered facts were applied and how many were stale
    pub applied: u32,
    pub stale_n: u32,
}

impl Forest {
    pub fn new(kind: u8) -> Self {
        Forest { kind, slots: vec![None; SLOTS], wptr: 0, seq: 0, live: 0, stale: 0, leaves: 0, up: HashMap::new(), merges_in_program: 0 }
    }
    fn insert(&mut self, value: Fr, level: u8) -> usize {
        loop {
            let s = self.wptr;
            self.wptr = (self.wptr + 1) % SLOTS;
            if !self.slots[s].as_ref().map(|x| x.live).unwrap_or(false) {
                self.slots[s] = Some(Slot { value, seq: self.seq, level, live: true });
                self.seq += 1;
                self.live += 1;
                return s;
            }
        }
    }
    fn retire(&mut self, s: usize) {
        self.slots[s].as_mut().unwrap().live = false;
        self.live -= 1;
    }
    fn link(&mut self, left: Fr, right: Fr, parent: Fr) {
        self.up.insert(le(&left), (parent, right, false));
        self.up.insert(le(&right), (parent, left, true));
    }
    pub fn is_live(&self, s: usize) -> bool {
        self.slots[s].as_ref().map(|x| x.live).unwrap_or(false)
    }
    pub fn value(&self, s: usize) -> Fr {
        self.slots[s].as_ref().map(|x| x.value).unwrap_or(Fr::zero())
    }
    pub fn level(&self, s: usize) -> u8 {
        self.slots[s].as_ref().map(|x| x.level).unwrap_or(0)
    }
    /// live slots, oldest first
    pub fn live_slots(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..SLOTS).filter(|s| self.is_live(*s)).collect();
        v.sort_by_key(|s| self.slots[*s].as_ref().unwrap().seq);
        v
    }
    /// The M anchor slots a wallet names: every live slot, padded with the oldest one. With more
    /// than M live nodes (only possible in KIND_B when merge facts go stale) the M oldest are named,
    /// and a note under a newer node cannot be spent until that node is merged.
    pub fn anchor_slots(&self) -> Vec<u8> {
        let mut v: Vec<u8> = self.live_slots().into_iter().map(|s| s as u8).collect();
        v.truncate(M);
        let pad = *v.first().unwrap_or(&0);
        while v.len() < M {
            v.push(pad);
        }
        v
    }
    pub fn anchor_values(&self, slots: &[u8]) -> Vec<Fr> {
        slots.iter().map(|s| self.value(*s as usize)).collect()
    }
    /// The pair to offer as a merge fact: the lowest level with two live nodes, its two oldest.
    pub fn lowest_pair(&self) -> Option<(usize, usize)> {
        let live = self.live_slots();
        for level in 0..=33u8 {
            let at: Vec<usize> = live.iter().copied().filter(|s| self.level(*s) == level).collect();
            if at.len() >= 2 {
                return Some((at[0], at[1]));
            }
        }
        None
    }
    /// Up to k merge pairs on disjoint live nodes, chosen at random (seeded), as a wallet offers them.
    pub fn random_pairs(&self, seed: u64, k: usize) -> Vec<(usize, usize)> {
        use ark_std::rand::{rngs::StdRng, Rng, SeedableRng};
        let mut rng = StdRng::seed_from_u64(seed ^ 0x5eed);
        let mut used = vec![false; SLOTS];
        let mut out = Vec::new();
        for _ in 0..k {
            let live: Vec<usize> = self.live_slots().into_iter().filter(|s| !used[*s]).collect();
            let mut cands = Vec::new();
            for (i, a) in live.iter().enumerate() {
                for b in &live[i + 1..] {
                    if self.level(*a) == self.level(*b) && self.level(*a) < 32 {
                        cands.push((*a, *b));
                    }
                }
            }
            if cands.is_empty() {
                break;
            }
            let (a, b) = cands[rng.gen_range(0..cands.len())];
            used[a] = true;
            used[b] = true;
            out.push((a, b));
        }
        out
    }
    /// The program's Pay with FLAG_FACTS3: every offered fact is checked against the state BEFORE
    /// any change (both nodes live, equal level, not taken by an earlier fact of this payment), the
    /// fresh ones are applied, then the new node is inserted, then the fallback.
    pub fn pay_facts(&mut self, p: &Params, cm0: Fr, cm1: Fr, facts: &[Option<(usize, usize)>]) -> Effect {
        let node = p.h2(cm0, cm1);
        self.link(cm0, cm1, node);
        self.leaves += 2;
        let mut e = Effect::default();
        let mut used = vec![false; SLOTS];
        let mut fresh = Vec::new();
        for (ia, ib) in facts.iter().flatten().copied() {
            let ok = ia != ib && !used[ia] && !used[ib] && self.is_live(ia) && self.is_live(ib) && self.level(ia) == self.level(ib) && self.level(ia) < 32;
            if ok {
                used[ia] = true;
                used[ib] = true;
                fresh.push((ia, ib));
            } else {
                self.stale += 1;
                e.stale_n += 1;
            }
        }
        let mut made = Vec::new();
        for (ia, ib) in &fresh {
            let (va, vb, level) = (self.value(*ia), self.value(*ib), self.level(*ia));
            self.retire(*ia);
            self.retire(*ib);
            made.push((va, vb, level));
        }
        for (va, vb, level) in made {
            let c = p.h2(va, vb);
            self.insert(c, level + 1);
            self.link(va, vb, c);
            e.applied += 1;
        }
        self.insert(node, 1);
        if self.live > LIVE_MAX {
            e.merged_in_program = self.merge_lowest(p);
        }
        e
    }
    pub fn merge_lowest(&mut self, p: &Params) -> bool {
        match self.lowest_pair() {
            None => false,
            Some((a, b)) => {
                let (va, vb, level) = (self.value(a), self.value(b), self.level(a));
                let c = p.h2(va, vb);
                self.retire(a);
                self.retire(b);
                self.insert(c, level + 1);
                self.link(va, vb, c);
                self.merges_in_program += 1;
                true
            }
        }
    }
    /// The program's Pay, after the proof was accepted. `fact` = (ia, ib) offered (KIND_B).
    pub fn pay(&mut self, p: &Params, cm0: Fr, cm1: Fr, fact: Option<(usize, usize)>) -> Effect {
        let node = p.h2(cm0, cm1);
        self.link(cm0, cm1, node);
        self.leaves += 2;
        let mut e = Effect::default();
        if self.kind == KIND_A {
            self.insert(node, 1);
            e.merged_in_program = self.merge_lowest(p);
            return e;
        }
        if let Some((ia, ib)) = fact {
            let fresh = ia != ib && self.is_live(ia) && self.is_live(ib) && self.level(ia) == self.level(ib) && self.level(ia) < 32;
            if fresh {
                let (va, vb, level) = (self.value(ia), self.value(ib), self.level(ia));
                let c = p.h2(va, vb);
                self.retire(ia);
                self.retire(ib);
                self.insert(c, level + 1);
                self.link(va, vb, c);
                e.fact_applied = true;
            } else {
                self.stale += 1;
                e.fact_stale = true;
            }
        }
        self.insert(node, 1);
        if self.live > LIVE_MAX {
            e.merged_in_program = self.merge_lowest(p);
        }
        e
    }
    /// Path of a leaf up to the highest of its ancestors that is among `anchors`:
    /// (siblings, bits, level). None if no ancestor is an anchor.
    pub fn path(&self, leaf: Fr, anchors: &[Fr]) -> Option<(Vec<Fr>, Vec<bool>, usize)> {
        let mut sibs = Vec::new();
        let mut bits = Vec::new();
        let mut cur = leaf;
        let mut best: Option<usize> = None;
        while let Some((parent, sib, right)) = self.up.get(&le(&cur)) {
            sibs.push(*sib);
            bits.push(*right);
            cur = *parent;
            if anchors.contains(&cur) {
                best = Some(sibs.len());
            }
        }
        let level = best?;
        sibs.truncate(level);
        bits.truncate(level);
        while sibs.len() < 32 {
            sibs.push(Fr::zero());
            bits.push(false);
        }
        Some((sibs, bits, level))
    }
    /// The account bytes the program must hold.
    pub fn account_bytes(&self) -> Vec<u8> {
        let mut a = vec![0u8; FOREST_LEN];
        a[0] = 1;
        a[1] = self.kind;
        a[4..8].copy_from_slice(&(self.wptr as u32).to_le_bytes());
        a[8..16].copy_from_slice(&self.seq.to_le_bytes());
        a[16..20].copy_from_slice(&self.live.to_le_bytes());
        a[20..24].copy_from_slice(&self.stale.to_le_bytes());
        a[24..32].copy_from_slice(&self.leaves.to_le_bytes());
        for (s, slot) in self.slots.iter().enumerate() {
            if let Some(x) = slot {
                let o = HEADER + s * SLOT;
                a[o..o + 32].copy_from_slice(&le(&x.value));
                a[o + 32..o + 40].copy_from_slice(&x.seq.to_le_bytes());
                a[o + 40] = x.level;
                a[o + 41] = x.live as u8;
            }
        }
        a
    }
    pub fn live_levels(&self) -> Vec<u8> {
        self.live_slots().iter().map(|s| self.level(*s)).collect()
    }
}

/// Independent reference of the standard depth-32 tree: keeps all leaves, recomputes the root.
pub struct RefTree {
    pub zeros: Vec<Fr>,
    pub leaves: Vec<Fr>,
}
impl RefTree {
    pub fn new(p: &Params) -> Self {
        let mut zeros = vec![Fr::zero()];
        for i in 0..32 {
            zeros.push(p.h2(zeros[i], zeros[i]));
        }
        RefTree { zeros, leaves: vec![] }
    }
    fn levels(&self, p: &Params) -> Vec<Vec<Fr>> {
        let mut out = vec![self.leaves.clone()];
        for l in 0..32 {
            let cur = &out[l];
            let mut next = Vec::new();
            for pair in cur.chunks(2) {
                let right = if pair.len() == 2 { pair[1] } else { self.zeros[l] };
                next.push(p.h2(pair[0], right));
            }
            if next.is_empty() {
                next.push(self.zeros[l + 1]);
            }
            out.push(next);
        }
        out
    }
    pub fn root(&self, p: &Params) -> Fr {
        if self.leaves.is_empty() {
            return self.zeros[32];
        }
        self.levels(p)[32][0]
    }
    /// siblings and bits of leaf `i`
    pub fn path(&self, p: &Params, i: usize) -> (Vec<Fr>, Vec<bool>) {
        let lv = self.levels(p);
        let mut sibs = Vec::new();
        let mut bits = Vec::new();
        let mut idx = i;
        for l in 0..32 {
            let sib = idx ^ 1;
            sibs.push(*lv[l].get(sib).unwrap_or(&self.zeros[l]));
            bits.push(idx & 1 == 1);
            idx >>= 1;
        }
        (sibs, bits)
    }
}
