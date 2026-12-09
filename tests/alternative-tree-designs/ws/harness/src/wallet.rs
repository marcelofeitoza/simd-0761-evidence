//! Wallet side shared by `run` (Bank) and `emit` (test validator): notes, keys, the assignment of
//! one payment, the instruction data, proving.
use crate::circuit::{InNote, Mode, OutNote, Pay, FACTS, MODES, M};
use crate::forest::{Forest, RefTree};
use crate::kit;
use crate::poseidon::{le, Params};
use ark_bls12_381::Fr;
use ark_ff::Zero;
use ark_groth16::{Proof, ProvingKey, VerifyingKey};
use ark_relations::gr1cs::{ConstraintSynthesizer, ConstraintSystem};
use std::{collections::BTreeMap, sync::Arc, time::Instant};

pub type E = ark_bls12_381::Bls12_381;
pub const IX_INIT: u8 = 0;
pub const IX_PAY: u8 = 1;
pub const IX_PAY_STD: u8 = 2;
pub const IX_MERGE: u8 = 3;
pub const FLAG_COMPRESSED: u8 = 1;
pub const FLAG_EVAL: u8 = 2;
pub const FLAG_MERGE: u8 = 4;
pub const FLAG_FACTS3: u8 = 8;
pub const STD_LEN: usize = 1328;
/// forest payments end with cm0, cm1 (64 bytes): not verified by the program, for the recipients
pub const CM_TAIL: usize = 64;

/// A note the wallet owns.
#[derive(Clone)]
pub struct Note {
    pub amount: u64,
    pub sk: Fr,
    pub blind: Fr,
    pub rho: Fr,
    pub cm: Fr,
}

pub struct Keys {
    pub p: Arc<Params>,
    pub keys: BTreeMap<&'static str, (ProvingKey<E>, VerifyingKey<E>)>,
}
impl Keys {
    pub fn new(p: Arc<Params>) -> Self {
        let mut keys = BTreeMap::new();
        for m in MODES {
            keys.insert(m.stem(), kit::setup(p.clone(), m));
        }
        Keys { p, keys }
    }
    pub fn pk(&self, m: Mode) -> &ProvingKey<E> {
        &self.keys[m.stem()].0
    }
    pub fn vk(&self, m: Mode) -> &VerifyingKey<E> {
        &self.keys[m.stem()].1
    }
}

/// Everything one payment needs: the circuit assignment and what goes into the instruction.
pub struct Built {
    pub pay: Pay,
    pub slots: Vec<u8>,
    pub fact: Option<(usize, usize)>,
    /// Facts mode: up to FACTS offered merges (slot pairs), None for an unused one
    pub facts3: Vec<Option<(usize, usize)>>,
    pub outs: [Note; 2],
}

/// Wallet side of a payment: spend `ins` (None = a dummy input of amount 0), make two outputs.
pub fn build(keys: &Keys, mode: Mode, f: Option<&Forest>, std_tree: Option<&RefTree>, ins: [Option<&Note>; 2], outs: [u64; 2], tag: u64, offer: bool) -> Built {
    let p = keys.p.clone();
    let deposit: u64 = outs[0] + outs[1] - ins.iter().map(|n| n.map(|x| x.amount).unwrap_or(0)).sum::<u64>();
    let (slots, anchors) = match f {
        Some(f) => {
            let s = f.anchor_slots();
            let a = f.anchor_values(&s);
            (s, a)
        }
        None => (vec![0; M], vec![Fr::zero(); M]),
    };
    let mut in_notes = Vec::new();
    for (j, n) in ins.iter().enumerate() {
        let inn = match n {
            None => InNote { amount: 0, sk: kit::test_scalar("dummy input sk", tag * 2 + j as u64), blind: Fr::zero(), rho: Fr::zero(), siblings: vec![Fr::zero(); 32], bits: vec![false; 32], level: 1 },
            Some(n) => {
                let (siblings, bits, level) = match (f, std_tree) {
                    (Some(f), _) => f.path(n.cm, &anchors).expect("note under an anchor"),
                    (None, Some(t)) => {
                        let i = t.leaves.iter().position(|x| *x == n.cm).expect("note in tree");
                        let (s, b) = t.path(&p, i);
                        (s, b, 32)
                    }
                    _ => unreachable!(),
                };
                InNote { amount: n.amount, sk: n.sk, blind: n.blind, rho: n.rho, siblings, bits, level }
            }
        };
        in_notes.push(inn);
    }
    let out_sk = [kit::test_scalar("out sk", tag * 2), kit::test_scalar("out sk", tag * 2 + 1)];
    let out_notes = [
        OutNote { amount: outs[0], pk: crate::circuit::note_pk(&p, out_sk[0]), blind: kit::test_scalar("out blind", tag * 2) },
        OutNote { amount: outs[1], pk: crate::circuit::note_pk(&p, out_sk[1]), blind: kit::test_scalar("out blind", tag * 2 + 1) },
    ];
    let ext1 = kit::test_scalar("ext1", tag);
    let ext2 = kit::test_scalar("ext2", tag);
    let fact = if offer { f.and_then(|f| f.lowest_pair()) } else { None };
    let merge = match (fact, f) {
        (Some((a, b)), Some(f)) => [f.value(a), f.value(b)],
        _ => [Fr::zero(), Fr::zero()],
    };
    let root = std_tree.map(|t| t.root(&p)).unwrap_or(Fr::zero());
    let mut facts3: Vec<Option<(usize, usize)>> = vec![None; FACTS];
    if mode == Mode::Facts && offer {
        if let Some(f) = f {
            for (i, pr) in f.random_pairs(tag, FACTS).into_iter().enumerate() {
                facts3[i] = Some(pr);
            }
        }
    }
    let facts: Vec<[Fr; 2]> = facts3.iter().map(|x| match (x, f) { (Some((a, b)), Some(f)) => [f.value(*a), f.value(*b)], _ => [Fr::zero(), Fr::zero()] }).collect();
    let mut pay = Pay { p: p.clone(), mode, ins: [in_notes[0].clone(), in_notes[1].clone()], outs: out_notes.clone(), ext: [Fr::from(deposit), ext1, ext2, ext1 * ext2], root, verifier_anchors: anchors.clone(), anchors, merge, facts, verifier_facts: vec![] };
    pay.verifier_facts = pay.facts_flat();
    let nf = [pay.nf(0), pay.nf(1)];
    let outs_n = [0, 1].map(|k| Note { amount: outs[k], sk: out_sk[k], blind: out_notes[k].blind, rho: nf[k], cm: pay.out_cm(k) });
    Built { pay, slots, fact, facts3, outs: outs_n }
}

pub fn satisfied(pay: &Pay) -> bool {
    let cs = ConstraintSystem::<Fr>::new_ref();
    pay.clone().generate_constraints(cs.clone()).unwrap();
    cs.is_satisfied().unwrap()
}

/// Instruction data of a forest payment. `scalars` override the publics given in the data.
pub fn pay_data(b: &Built, proof: &Proof<E>, compressed: bool) -> Vec<u8> {
    if b.pay.mode == Mode::Facts {
        return facts_data(b, proof, compressed);
    }
    let Mode::Forest { eval, merge } = b.pay.mode else { unreachable!() };
    let publics = b.pay.publics();
    let mut flags = 0u8;
    if compressed {
        flags |= FLAG_COMPRESSED;
    }
    if eval {
        flags |= FLAG_EVAL;
    }
    if b.fact.is_some() {
        flags |= FLAG_MERGE;
    }
    let mut d = vec![IX_PAY, flags];
    d.extend_from_slice(&b.slots);
    let (ia, ib) = b.fact.unwrap_or((0, 0));
    d.push(ia as u8);
    d.push(ib as u8);
    d.extend(kit::proof_bytes(proof, compressed));
    for x in &publics[..7] {
        d.extend(le(x));
    }
    if eval {
        d.extend(le(&publics[7]));
    }
    if merge {
        d.extend(le(publics.last().unwrap()));
    }
    cm_tail(&mut d, b);
    d
}
/// the two new commitments, as the recipients read them (not verified on chain)
fn cm_tail(d: &mut Vec<u8>, b: &Built) {
    d.extend(le(&b.pay.out_cm(0)));
    d.extend(le(&b.pay.out_cm(1)));
}
/// What a recipient reads from a forest payment: (cm0, cm1, node). Its wallet accepts the note only
/// if H(cm0, cm1) == node; then the sibling commitment and `node` give the first two path levels.
pub fn recipient_view(d: &[u8]) -> (Fr, Fr, Fr) {
    let flags = d[1];
    let pl = if flags & FLAG_COMPRESSED != 0 { 192 } else { 384 };
    let pre = if flags & FLAG_FACTS3 != 0 { 2 + M + 2 * FACTS } else { 2 + M + 2 };
    let node_at = pre + pl + 2 * 32;
    let f = |o: usize| crate::poseidon::from_le(&d[o..o + 32].try_into().unwrap());
    (f(d.len() - 64), f(d.len() - 32), f(node_at))
}
/// Replace the merge facts of a Facts-mode payment (used to build two payments that offer the same facts)
pub fn set_facts(b: &mut Built, f: &Forest, facts3: &[Option<(usize, usize)>]) {
    b.facts3 = facts3.to_vec();
    b.pay.facts = facts3.iter().map(|x| match x { Some((a, c)) => [f.value(*a), f.value(*c)], None => [Fr::zero(), Fr::zero()] }).collect();
    b.pay.verifier_facts = b.pay.facts_flat();
}
/// Facts mode: [1][flags][32 slots][ia0 ib0 ia1 ib1 ia2 ib2][proof][7 x 32][h][C0 C1 C2]; flags bit 3 =
/// this layout, bits 4..6 = which facts are offered.
pub fn facts_data(b: &Built, proof: &Proof<E>, compressed: bool) -> Vec<u8> {
    let publics = b.pay.publics();
    let mut flags = FLAG_EVAL | FLAG_FACTS3;
    if compressed {
        flags |= FLAG_COMPRESSED;
    }
    for (i, x) in b.facts3.iter().enumerate() {
        if x.is_some() {
            flags |= 16 << i;
        }
    }
    let mut d = vec![IX_PAY, flags];
    d.extend_from_slice(&b.slots);
    for x in &b.facts3 {
        let (ia, ib) = x.unwrap_or((0, 0));
        d.push(ia as u8);
        d.push(ib as u8);
    }
    d.extend(kit::proof_bytes(proof, compressed));
    for x in &publics[..8] {
        d.extend(le(x));
    }
    let flat = b.pay.facts_flat();
    for i in 0..FACTS {
        d.extend(le(&flat[3 * i + 2]));
    }
    cm_tail(&mut d, b);
    d
}
pub fn std_data(pay: &Pay, proof: &Proof<E>, compressed: bool) -> Vec<u8> {
    let mut d = vec![IX_PAY_STD, if compressed { FLAG_COMPRESSED } else { 0 }];
    d.extend(kit::proof_bytes(proof, compressed));
    for x in pay.publics() {
        d.extend(le(&x));
    }
    d
}

pub struct Stats {
    pub rows: Vec<String>,
}

pub fn prove_timed(keys: &Keys, pay: &Pay, seed: u64) -> (Proof<E>, f64) {
    let t = Instant::now();
    let proof = kit::prove(keys.pk(pay.mode), pay.clone(), seed);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    assert!(kit::verify_host(keys.vk(pay.mode), &pay.publics(), &proof), "host verification");
    (proof, ms)
}

pub const CU_MAX: u32 = 1_400_000;
use solana_instruction::{AccountMeta, Instruction};
use solana_pubkey::Pubkey;
pub fn pk(b: [u8; 32]) -> Pubkey {
    Pubkey::new_from_array(b)
}
pub fn ix_cu_limit(units: u32) -> Instruction {
    let mut data = vec![2u8];
    data.extend_from_slice(&units.to_le_bytes());
    Instruction { program_id: pk(solana_sdk_ids::compute_budget::id().to_bytes()), accounts: vec![], data }
}
pub fn ix_create_account(from: &Pubkey, new: &Pubkey, lamports: u64, space: u64, owner: &Pubkey) -> Instruction {
    let mut data = 0u32.to_le_bytes().to_vec();
    data.extend_from_slice(&lamports.to_le_bytes());
    data.extend_from_slice(&space.to_le_bytes());
    data.extend_from_slice(owner.as_ref());
    Instruction { program_id: pk(solana_sdk_ids::system_program::id().to_bytes()), accounts: vec![AccountMeta::new(*from, true), AccountMeta::new(*new, true)], data }
}
pub fn ix_program(pid: &Pubkey, st: &Pubkey, data: Vec<u8>) -> Instruction {
    Instruction { program_id: *pid, accounts: vec![AccountMeta::new(*st, false)], data }
}
pub fn tight_limit(simulated: u64) -> u32 {
    let want = simulated + simulated / 10;
    (want.div_ceil(1000) * 1000).min(CU_MAX as u64) as u32
}
