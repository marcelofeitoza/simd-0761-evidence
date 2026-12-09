//! The payment circuit: two input notes, two output notes, over the BLS12-381 scalar field, with
//! the proposal's Poseidon. Unlike the test circuit of simd-poseidon-bls-e2e it proves membership.
//!
//!   note commitment   cm = H4(amount, pk, blind, rho),  pk = H1(sk)
//!   nullifier         nf = H2(sk, cm)                   (does not depend on the position)
//!   output rho        rho of output k = nf of input k   (so output commitments never repeat)
//!   value             in0 + in1 + ext0 = out0 + out1,  outputs below 2^64
//!   extra             ext3 = ext1 * ext2                (opaque public data, as in the e2e circuit)
//!   membership        for an input with amount != 0: the path from cm, 32 hashes up, reaches
//!                       Std:    the public root at level 32
//!                       Forest: at a private level 1..32, one of the M anchor values
//! Leaves are 4-input hashes and inner nodes 2-input hashes (different widths, independent
//! constants), so no path can start or stop at the wrong height without a cross-width collision.
//!
//! Public inputs, in order:
//!   Std:            root, nf0, nf1, cm0, cm1, ext0..ext3                         (9)
//!   Forest direct:  nf0, nf1, node, ext0..ext3, P_0..P_{M-1}                      (7 + M)
//!   Forest eval:    nf0, nf1, node, ext0..ext3, h, rho, y                         (10)
//!   + merge fact:   A, B, C with C = H2(A, B)                                     (+3)
//!   node = H2(cm0, cm1). Eval: W is a private copy of the anchors, h = chain_digest(W),
//!   y = sum W_i rho^i; the program computes rho from h and ITS anchors, and y from its anchors.
use crate::poseidon::{chain_digest, chain_digest_var, Params};
use ark_bls12_381::Fr;
use ark_ff::{Field, PrimeField, Zero};
use ark_r1cs_std::{alloc::AllocVar, boolean::Boolean, eq::EqGadget, fields::fp::FpVar, select::CondSelectGadget};
use ark_relations::gr1cs::{ConstraintSynthesizer, ConstraintSystemRef, SynthesisError};
use sha2::{Digest, Sha256};
use std::sync::Arc;

pub const M: usize = 32;
pub const DEPTH: usize = 32;
pub const DOMAIN: &[u8] = b"in-program-tricks/forest-anchors/v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Std,
    Forest { eval: bool, merge: bool },
    /// forest B3: anchors by evaluation, up to FACTS merge facts inside the same evaluation
    Facts,
}
pub const FACTS: usize = 3;
pub const MODES: [Mode; 6] = [
    Mode::Facts,
    Mode::Std,
    Mode::Forest { eval: false, merge: false },
    Mode::Forest { eval: true, merge: false },
    Mode::Forest { eval: false, merge: true },
    Mode::Forest { eval: true, merge: true },
];
impl Mode {
    pub fn n_public(&self) -> usize {
        match self {
            Mode::Std => 9,
            Mode::Forest { eval, merge } => 7 + if *eval { 3 } else { M } + if *merge { 3 } else { 0 },
            Mode::Facts => 10,
        }
    }
    /// artifact stem, matches program/src/lib.rs (vk_<stem>.bin)
    pub fn stem(&self) -> &'static str {
        match self {
            Mode::Std => "std",
            Mode::Forest { eval: false, merge: false } => "fd",
            Mode::Forest { eval: true, merge: false } => "fe",
            Mode::Forest { eval: false, merge: true } => "fdm",
            Mode::Forest { eval: true, merge: true } => "fem",
            Mode::Facts => "fe3",
        }
    }
    pub fn describe(&self) -> &'static str {
        match self {
            Mode::Std => "standard depth-32 tree (comparator, needs the proposal)",
            Mode::Forest { eval: false, merge: false } => "forest A, anchors as public inputs",
            Mode::Forest { eval: true, merge: false } => "forest A, anchors by evaluation",
            Mode::Forest { eval: false, merge: true } => "forest B, anchors as public inputs, merge fact",
            Mode::Forest { eval: true, merge: true } => "forest B, anchors by evaluation, merge fact",
            Mode::Facts => "forest B3, anchors and up to 3 merge facts by evaluation",
        }
    }
    pub fn seed(&self) -> u64 {
        381_000 + self.n_public() as u64 * 10 + matches!(self, Mode::Forest { eval: true, .. }) as u64 + 5 * matches!(self, Mode::Facts) as u64
    }
}

#[derive(Clone)]
pub struct InNote {
    pub amount: u64,
    pub sk: Fr,
    pub blind: Fr,
    pub rho: Fr,
    /// sibling at each level 0..32 (only the first `level` matter)
    pub siblings: Vec<Fr>,
    /// true: the running node is the RIGHT child at that level
    pub bits: Vec<bool>,
    /// height of the anchor (Forest) - ignored by Std, which always uses 32
    pub level: usize,
}
#[derive(Clone)]
pub struct OutNote {
    pub amount: u64,
    pub pk: Fr,
    pub blind: Fr,
}

#[derive(Clone)]
pub struct Pay {
    pub p: Arc<Params>,
    pub mode: Mode,
    pub ins: [InNote; 2],
    pub outs: [OutNote; 2],
    pub ext: [Fr; 4],
    /// Std: the root the inputs are proved against
    pub root: Fr,
    /// Forest: the M anchor values (direct: public inputs; eval: the private copy W)
    pub anchors: Vec<Fr>,
    /// Forest eval: the anchors the VERIFIER uses for rho and y (equal to `anchors` when honest)
    pub verifier_anchors: Vec<Fr>,
    /// merge fact A, B (C = H2(A, B)); zeros when no merge is offered
    pub merge: [Fr; 2],
    /// Facts mode: FACTS pairs (A, B), zeros for an unused one; C = H2(A, B) is derived
    pub facts: Vec<[Fr; 2]>,
    /// Facts mode: the (A, B, C) triples the VERIFIER uses (equal to the facts when honest)
    pub verifier_facts: Vec<Fr>,
}

pub fn note_pk(p: &Params, sk: Fr) -> Fr {
    p.hash(&[sk])
}
pub fn note_cm(p: &Params, amount: u64, pk: Fr, blind: Fr, rho: Fr) -> Fr {
    p.hash(&[Fr::from(amount), pk, blind, rho])
}
pub fn nullifier(p: &Params, sk: Fr, cm: Fr) -> Fr {
    p.h2(sk, cm)
}
/// rho = first 31 bytes of sha256(DOMAIN || h || anchors), little-endian (as program/src/lib.rs)
pub fn challenge(h: &Fr, anchors: &[Fr]) -> Fr {
    challenge_with(DOMAIN, h, anchors)
}
pub fn challenge_with(domain: &[u8], h: &Fr, anchors: &[Fr]) -> Fr {
    let mut s = Sha256::new();
    s.update(domain);
    s.update(crate::poseidon::le(h));
    for a in anchors {
        s.update(crate::poseidon::le(a));
    }
    let mut d: [u8; 32] = s.finalize().into();
    d[31] = 0;
    Fr::from_le_bytes_mod_order(&d)
}
/// sum a_i rho^i
pub fn evaluate(anchors: &[Fr], rho: &Fr) -> Fr {
    let mut acc = Fr::zero();
    for a in anchors.iter().rev() {
        acc = acc * rho + a;
    }
    acc
}

impl Pay {
    pub fn in_cm(&self, j: usize) -> Fr {
        let n = &self.ins[j];
        note_cm(&self.p, n.amount, note_pk(&self.p, n.sk), n.blind, n.rho)
    }
    pub fn nf(&self, j: usize) -> Fr {
        nullifier(&self.p, self.ins[j].sk, self.in_cm(j))
    }
    pub fn out_cm(&self, k: usize) -> Fr {
        let o = &self.outs[k];
        note_cm(&self.p, o.amount, o.pk, o.blind, self.nf(k))
    }
    pub fn node(&self) -> Fr {
        self.p.h2(self.out_cm(0), self.out_cm(1))
    }
    /// Facts mode: A0, B0, C0, A1, B1, C1, ... with C = H2(A, B)
    pub fn facts_flat(&self) -> Vec<Fr> {
        self.facts.iter().flat_map(|[a, b]| [*a, *b, self.p.h2(*a, *b)]).collect()
    }
    /// the private list W and the verifier's list V of the evaluation
    pub fn eval_lists(&self) -> (Vec<Fr>, Vec<Fr>) {
        let mut w = self.anchors.clone();
        let mut v = self.verifier_anchors.clone();
        if self.mode == Mode::Facts {
            w.extend(self.facts_flat());
            v.extend(self.verifier_facts.iter().copied());
        }
        (w, v)
    }
    /// h, rho, y as the program will compute them (rho and y from the verifier's list)
    pub fn eval_triplet(&self) -> (Fr, Fr, Fr) {
        let (w, v) = self.eval_lists();
        let h = chain_digest(&self.p, &w);
        let rho = challenge(&h, &v);
        let y = evaluate(&v, &rho);
        (h, rho, y)
    }
    pub fn publics(&self) -> Vec<Fr> {
        let nf = [self.nf(0), self.nf(1)];
        match self.mode {
            Mode::Std => vec![self.root, nf[0], nf[1], self.out_cm(0), self.out_cm(1), self.ext[0], self.ext[1], self.ext[2], self.ext[3]],
            Mode::Forest { eval, merge } => {
                let mut v = vec![nf[0], nf[1], self.node(), self.ext[0], self.ext[1], self.ext[2], self.ext[3]];
                if eval {
                    let (h, rho, y) = self.eval_triplet();
                    v.extend([h, rho, y]);
                } else {
                    v.extend(self.verifier_anchors.iter().copied());
                }
                if merge {
                    v.extend([self.merge[0], self.merge[1], self.p.h2(self.merge[0], self.merge[1])]);
                }
                v
            }
            Mode::Facts => {
                let (h, rho, y) = self.eval_triplet();
                vec![nf[0], nf[1], self.node(), self.ext[0], self.ext[1], self.ext[2], self.ext[3], h, rho, y]
            }
        }
    }
}

impl ConstraintSynthesizer<Fr> for Pay {
    fn generate_constraints(self, cs: ConstraintSystemRef<Fr>) -> Result<(), SynthesisError> {
        let p = &self.p;
        let pubs: Vec<FpVar<Fr>> = self.publics().iter().map(|x| FpVar::new_input(cs.clone(), || Ok(*x))).collect::<Result<_, _>>()?;
        let w = |x: Fr| FpVar::new_witness(cs.clone(), || Ok(x));
        let zero = FpVar::Constant(Fr::zero());
        let (nf_pub, ext_at) = match self.mode {
            Mode::Std => ([pubs[1].clone(), pubs[2].clone()], 5),
            Mode::Forest { .. } | Mode::Facts => ([pubs[0].clone(), pubs[1].clone()], 3),
        };
        let ext: Vec<FpVar<Fr>> = pubs[ext_at..ext_at + 4].to_vec();
        // the anchors the membership check uses
        let anchors: Vec<FpVar<Fr>> = match self.mode {
            Mode::Std => vec![],
            Mode::Forest { eval: false, .. } => pubs[7..7 + M].to_vec(),
            Mode::Forest { eval: true, .. } | Mode::Facts => {
                let (wl, _) = self.eval_lists();
                let wv: Vec<FpVar<Fr>> = wl.iter().map(|a| w(*a)).collect::<Result<_, _>>()?;
                chain_digest_var(p, &wv)?.enforce_equal(&pubs[7])?;
                let rho = &pubs[8];
                let n = wv.len();
                let mut acc = wv[n - 1].clone();
                for i in (0..n - 1).rev() {
                    acc = &acc * rho + &wv[i];
                }
                acc.enforce_equal(&pubs[9])?;
                // Facts mode: every triple after the anchors is a true merge, C = H2(A, B)
                for f in 0..(n - M) / 3 {
                    let at = M + 3 * f;
                    p.hash_var(&[wv[at].clone(), wv[at + 1].clone()])?.enforce_equal(&wv[at + 2])?;
                }
                wv[..M].to_vec()
            }
        };
        let mut amounts_in = Vec::new();
        for j in 0..2 {
            let n = &self.ins[j];
            let sk = w(n.sk)?;
            let amount = w(Fr::from(n.amount))?;
            let pk = p.hash_var(&[sk.clone()])?;
            let cm = p.hash_var(&[amount.clone(), pk, w(n.blind)?, w(n.rho)?])?;
            p.hash_var(&[sk, cm.clone()])?.enforce_equal(&nf_pub[j])?;
            let mut xs = vec![cm];
            for l in 0..DEPTH {
                let bit = Boolean::new_witness(cs.clone(), || Ok(n.bits[l]))?;
                let sib = w(n.siblings[l])?;
                let x = xs[l].clone();
                let left = FpVar::conditionally_select(&bit, &sib, &x)?;
                let right = FpVar::conditionally_select(&bit, &x, &sib)?;
                xs.push(p.hash_var(&[left, right])?);
            }
            match self.mode {
                Mode::Std => ((&xs[DEPTH] - &pubs[0]) * &amount).enforce_equal(&zero)?,
                Mode::Forest { .. } | Mode::Facts => {
                    // one-hot level selector over 1..=32
                    let mut t = zero.clone();
                    let mut sum = zero.clone();
                    for l in 1..=DEPTH {
                        let e = Boolean::new_witness(cs.clone(), || Ok(n.level == l))?;
                        let ef = FpVar::from(e);
                        t += &ef * &xs[l];
                        sum += ef;
                    }
                    sum.enforce_equal(&FpVar::Constant(Fr::ONE))?;
                    let mut prod = &t - &anchors[0];
                    for a in &anchors[1..] {
                        prod = &prod * (&t - a);
                    }
                    (prod * &amount).enforce_equal(&zero)?;
                }
            }
            amounts_in.push(amount);
        }
        let mut cms = Vec::new();
        let mut amounts_out = Vec::new();
        for k in 0..2 {
            let o = &self.outs[k];
            let bits: Vec<Boolean<Fr>> = (0..64).map(|i| Boolean::new_witness(cs.clone(), || Ok((o.amount >> i) & 1 == 1))).collect::<Result<_, _>>()?;
            let mut amt = zero.clone();
            for (i, b) in bits.iter().enumerate() {
                amt += FpVar::from(b.clone()) * FpVar::Constant(Fr::from(2u64).pow([i as u64]));
            }
            let cm = p.hash_var(&[amt.clone(), w(o.pk)?, w(o.blind)?, nf_pub[k].clone()])?;
            cms.push(cm);
            amounts_out.push(amt);
        }
        match self.mode {
            Mode::Std => {
                cms[0].enforce_equal(&pubs[3])?;
                cms[1].enforce_equal(&pubs[4])?;
            }
            Mode::Forest { .. } | Mode::Facts => p.hash_var(&[cms[0].clone(), cms[1].clone()])?.enforce_equal(&pubs[2])?,
        }
        (&amounts_in[0] + &amounts_in[1] + &ext[0]).enforce_equal(&(&amounts_out[0] + &amounts_out[1]))?;
        (&ext[1] * &ext[2]).enforce_equal(&ext[3])?;
        if let Mode::Forest { merge: true, eval } = self.mode {
            let at = 7 + if eval { 3 } else { M };
            p.hash_var(&[pubs[at].clone(), pubs[at + 1].clone()])?.enforce_equal(&pubs[at + 2])?;
        }
        Ok(())
    }
}

// ======================================================================== design C: queue + settle
// Design C (as Light Protocol's batched trees, on BLS12-381): payments prove membership against a
// root of the STANDARD depth-32 tree (the Std circuit, no hashing on chain) and only push their two
// commitments into a queue. Anyone settles BATCH queued leaves with one proof of this circuit:
//   public: old_root, new_root, start, h, rho, y
//   private: the BATCH leaves W, the 28 siblings of the batch's subtree (level 4) on the way up
//   - h = chain_digest(W); the program derives rho from h and ITS queued leaves, y = sum leaf_i rho^i,
//     and the circuit shows sum W_i rho^i = y (so W equals the queue)
//   - start = 16 * (28-bit index): the subtree's position; under old_root that subtree was empty
//     (the constant zeros[4]); new_root is the same path with the subtree of W
pub const BATCH: usize = 16;
pub const SUB: usize = 4;
pub const SETTLE_DOMAIN: &[u8] = b"in-program-tricks/settle/v1";

#[derive(Clone)]
pub struct Settle {
    pub p: Arc<Params>,
    pub leaves: Vec<Fr>,
    pub verifier_leaves: Vec<Fr>,
    pub old_root: Fr,
    pub start: u64,
    pub siblings: Vec<Fr>,
    pub zeros: Vec<Fr>,
}
impl Settle {
    pub fn sub_root(&self) -> Fr {
        let mut lv = self.leaves.clone();
        while lv.len() > 1 {
            lv = lv.chunks(2).map(|c| self.p.h2(c[0], c[1])).collect();
        }
        lv[0]
    }
    /// the root with the batch's subtree still empty (zeros[4]) at this position and these siblings
    pub fn old_root_from_path(&self) -> Fr {
        let mut x = self.zeros[SUB];
        let idx = self.start >> SUB;
        for k in 0..DEPTH - SUB {
            x = if (idx >> k) & 1 == 1 { self.p.h2(self.siblings[k], x) } else { self.p.h2(x, self.siblings[k]) };
        }
        x
    }
    pub fn new_root(&self) -> Fr {
        let mut x = self.sub_root();
        let idx = self.start >> SUB;
        for k in 0..DEPTH - SUB {
            x = if (idx >> k) & 1 == 1 { self.p.h2(self.siblings[k], x) } else { self.p.h2(x, self.siblings[k]) };
        }
        x
    }
    pub fn publics(&self) -> Vec<Fr> {
        let h = chain_digest(&self.p, &self.leaves);
        let rho = challenge_with(SETTLE_DOMAIN, &h, &self.verifier_leaves);
        let y = evaluate(&self.verifier_leaves, &rho);
        vec![self.old_root, self.new_root(), Fr::from(self.start), h, rho, y]
    }
}
impl ConstraintSynthesizer<Fr> for Settle {
    fn generate_constraints(self, cs: ConstraintSystemRef<Fr>) -> Result<(), SynthesisError> {
        let p = &self.p;
        let pubs: Vec<FpVar<Fr>> = self.publics().iter().map(|x| FpVar::new_input(cs.clone(), || Ok(*x))).collect::<Result<_, _>>()?;
        let wv: Vec<FpVar<Fr>> = self.leaves.iter().map(|x| FpVar::new_witness(cs.clone(), || Ok(*x))).collect::<Result<_, _>>()?;
        chain_digest_var(p, &wv)?.enforce_equal(&pubs[3])?;
        let mut acc = wv[BATCH - 1].clone();
        for i in (0..BATCH - 1).rev() {
            acc = &acc * &pubs[4] + &wv[i];
        }
        acc.enforce_equal(&pubs[5])?;
        let mut lv = wv.clone();
        while lv.len() > 1 {
            let mut next = Vec::new();
            for c in lv.chunks(2) {
                next.push(p.hash_var(&[c[0].clone(), c[1].clone()])?);
            }
            lv = next;
        }
        let idx = self.start >> SUB;
        let bits: Vec<Boolean<Fr>> = (0..DEPTH - SUB).map(|k| Boolean::new_witness(cs.clone(), || Ok((idx >> k) & 1 == 1))).collect::<Result<_, _>>()?;
        let mut s = FpVar::Constant(Fr::zero());
        for (k, b) in bits.iter().enumerate() {
            s += FpVar::from(b.clone()) * FpVar::Constant(Fr::from(1u64 << (k + SUB)));
        }
        s.enforce_equal(&pubs[2])?;
        let mut old = FpVar::Constant(self.zeros[SUB]);
        let mut new = lv[0].clone();
        for k in 0..DEPTH - SUB {
            let sib = FpVar::new_witness(cs.clone(), || Ok(self.siblings[k]))?;
            for cur in [&mut old, &mut new] {
                let left = FpVar::conditionally_select(&bits[k], &sib, cur)?;
                let right = FpVar::conditionally_select(&bits[k], cur, &sib)?;
                *cur = p.hash_var(&[left, right])?;
            }
        }
        old.enforce_equal(&pubs[0])?;
        new.enforce_equal(&pubs[1])
    }
}
