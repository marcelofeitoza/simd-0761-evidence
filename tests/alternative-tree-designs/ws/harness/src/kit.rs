//! Groth16 keys and proofs over BLS12-381, and the byte encodings the program expects
//! (SIMD-0388 little-endian). Encodings adapted from simd-poseidon-bls-e2e/harness/src/kit.rs.
use crate::circuit::{InNote, Mode, OutNote, Pay, FACTS, M};
use crate::poseidon::Params;
use ark_bls12_381::{Bls12_381, Fq, Fr, G1Affine, G2Affine};
use ark_ec::{AffineRepr, CurveGroup};
use ark_ff::{PrimeField, Zero};
use ark_groth16::{Groth16, Proof, ProvingKey, VerifyingKey};
use ark_serialize::CanonicalSerialize;
use ark_snark::{CircuitSpecificSetupSNARK, SNARK};
use ark_std::rand::{rngs::StdRng, SeedableRng};
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// Deterministic test scalar from a label.
pub fn test_scalar(label: &str, i: u64) -> Fr {
    let mut h = Sha256::new();
    h.update(label.as_bytes());
    h.update(i.to_le_bytes());
    let a = h.finalize();
    let mut bytes = a.to_vec();
    bytes.extend_from_slice(&Sha256::digest(a));
    Fr::from_le_bytes_mod_order(&bytes)
}

/// A satisfiable-shaped assignment for key generation (values do not matter to setup).
pub fn dummy(p: Arc<Params>, mode: Mode) -> Pay {
    let inn = |i: u64| InNote { amount: 0, sk: test_scalar("dummy sk", i), blind: Fr::zero(), rho: Fr::zero(), siblings: vec![Fr::zero(); 32], bits: vec![false; 32], level: 1 };
    let out = |i: u64| OutNote { amount: 0, pk: test_scalar("dummy pk", i), blind: Fr::zero() };
    let anchors = vec![Fr::zero(); M];
    let mut pay = Pay { p, mode, ins: [inn(0), inn(1)], outs: [out(0), out(1)], ext: [Fr::zero(); 4], root: Fr::zero(), verifier_anchors: anchors.clone(), anchors, merge: [Fr::zero(); 2], facts: vec![[Fr::zero(); 2]; FACTS], verifier_facts: vec![] };
    pay.verifier_facts = pay.facts_flat();
    pay
}

/// A satisfying assignment with dense (random) values everywhere, for prover timing: inputs of
/// amount 0 (so their random paths need not reach an anchor), random anchors, root, merge fact.
pub fn dense(p: Arc<Params>, mode: Mode, seed: u64) -> Pay {
    let s = |l: &str, i: u64| test_scalar(l, seed * 1000 + i);
    let inn = |j: u64| InNote {
        amount: 0,
        sk: s("sk", j),
        blind: s("blind", j),
        rho: s("rho", j),
        siblings: (0..32).map(|l| s("sib", j * 100 + l)).collect(),
        bits: (0..32).map(|l| (seed >> (l % 16)) & 1 == 1 || l % 3 == 0).collect(),
        level: 1 + (seed as usize + j as usize * 7) % 32,
    };
    let out = |k: u64| OutNote { amount: 600 + k * 17, pk: s("pk", k), blind: s("oblind", k) };
    let anchors: Vec<Fr> = (0..M as u64).map(|i| s("anchor", i)).collect();
    let (e1, e2) = (s("ext1", 0), s("ext2", 0));
    let mut pay = Pay {
        p,
        mode,
        ins: [inn(0), inn(1)],
        outs: [out(0), out(1)],
        ext: [Fr::from(600u64 + 617), e1, e2, e1 * e2],
        root: s("root", 0),
        verifier_anchors: anchors.clone(),
        anchors,
        merge: [s("ma", 0), s("mb", 0)],
        facts: (0..FACTS as u64).map(|f| [s("fa", f), s("fb", f)]).collect(),
        verifier_facts: vec![],
    };
    pay.verifier_facts = pay.facts_flat();
    pay
}

/// Deterministic trusted setup (a seeded RNG: test keys only).
pub fn setup(p: Arc<Params>, mode: Mode) -> (ProvingKey<Bls12_381>, VerifyingKey<Bls12_381>) {
    let mut rng = StdRng::seed_from_u64(mode.seed());
    Groth16::<Bls12_381>::setup(dummy(p, mode), &mut rng).unwrap()
}
pub fn prove(pk: &ProvingKey<Bls12_381>, c: Pay, seed: u64) -> Proof<Bls12_381> {
    let mut rng = StdRng::seed_from_u64(seed);
    Groth16::<Bls12_381>::prove(pk, c, &mut rng).unwrap()
}
pub fn verify_host(vk: &VerifyingKey<Bls12_381>, publics: &[Fr], proof: &Proof<Bls12_381>) -> bool {
    Groth16::<Bls12_381>::verify(vk, publics, proof).unwrap()
}
pub fn tamper_a(p: &Proof<Bls12_381>) -> Proof<Bls12_381> {
    Proof { a: (p.a.into_group() + p.a.into_group()).into_affine(), b: p.b, c: p.c }
}

fn fq(x: &Fq) -> Vec<u8> {
    let mut v = Vec::new();
    x.serialize_uncompressed(&mut v).unwrap();
    assert_eq!(v.len(), 48);
    v
}
pub fn g1(p: &G1Affine) -> Vec<u8> {
    assert!(!p.is_zero());
    let mut v = fq(&p.x);
    v.extend(fq(&p.y));
    v
}
pub fn g2(p: &G2Affine) -> Vec<u8> {
    assert!(!p.is_zero());
    let mut v = fq(&p.x.c0);
    v.extend(fq(&p.x.c1));
    v.extend(fq(&p.y.c0));
    v.extend(fq(&p.y.c1));
    v
}
fn larger(y: &Fq) -> bool {
    y.into_bigint() > (-*y).into_bigint()
}
pub fn g1c(p: &G1Affine) -> Vec<u8> {
    let mut v = fq(&p.x);
    v[47] |= 0x80;
    if larger(&p.y) {
        v[47] |= 0x20;
    }
    v
}
pub fn g2c(p: &G2Affine) -> Vec<u8> {
    let mut v = fq(&p.x.c0);
    v.extend(fq(&p.x.c1));
    v[95] |= 0x80;
    let l = if !p.y.c1.is_zero() { larger(&p.y.c1) } else { larger(&p.y.c0) };
    if l {
        v[95] |= 0x20;
    }
    v
}
/// alpha | -beta | -gamma | -delta | IC[0..=n]
pub fn vk_bytes(vk: &VerifyingKey<Bls12_381>) -> Vec<u8> {
    let mut v = g1(&vk.alpha_g1);
    v.extend(g2(&(-vk.beta_g2)));
    v.extend(g2(&(-vk.gamma_g2)));
    v.extend(g2(&(-vk.delta_g2)));
    for p in &vk.gamma_abc_g1 {
        v.extend(g1(p));
    }
    v
}
pub fn proof_bytes(p: &Proof<Bls12_381>, compressed: bool) -> Vec<u8> {
    let mut v = if compressed { g1c(&p.a) } else { g1(&p.a) };
    v.extend(if compressed { g2c(&p.b) } else { g2(&p.b) });
    v.extend(if compressed { g1c(&p.c) } else { g1(&p.c) });
    v
}

/// Empty-subtree values of the standard tree: zeros[0] = 0, zeros[i + 1] = H(zeros[i], zeros[i]).
pub fn zeros(p: &Params) -> Vec<Fr> {
    let mut z = vec![Fr::zero()];
    for i in 0..32 {
        z.push(p.h2(z[i], z[i]));
    }
    z
}
pub fn settle_dummy(p: Arc<Params>) -> crate::circuit::Settle {
    let z = zeros(&p);
    let leaves = vec![Fr::zero(); crate::circuit::BATCH];
    crate::circuit::Settle { p, verifier_leaves: leaves.clone(), leaves, old_root: Fr::zero(), start: 0, siblings: vec![Fr::zero(); 28], zeros: z }
}
pub fn settle_setup(p: Arc<Params>) -> (ProvingKey<Bls12_381>, VerifyingKey<Bls12_381>) {
    let mut rng = StdRng::seed_from_u64(381_006);
    Groth16::<Bls12_381>::setup(settle_dummy(p), &mut rng).unwrap()
}
pub fn settle_prove(pk: &ProvingKey<Bls12_381>, c: crate::circuit::Settle, seed: u64) -> Proof<Bls12_381> {
    let mut rng = StdRng::seed_from_u64(seed);
    Groth16::<Bls12_381>::prove(pk, c, &mut rng).unwrap()
}
