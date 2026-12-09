//! What each design costs the PROVER, and what other tree hashes cost inside a BLS12-381 circuit.
//!   count circuits <runs>   constraints and Groth16 proving time of the five payment circuits
//!                           (threads: RAYON_NUM_THREADS; the run script uses 16 and 1)
//!   count hashes            constraints of one two-to-one hash, for each candidate tree hash
use ark_bls12_381::Fr;
use ark_crypto_primitives::crh::sha256::constraints::Sha256Gadget;
use ark_ff::{Field, PrimeField, UniformRand, Zero};
use ark_r1cs_std::{alloc::AllocVar, convert::ToBitsGadget, GR1CSVar, eq::EqGadget, fields::emulated_fp::EmulatedFpVar, fields::fp::FpVar, fields::FieldVar, uint8::UInt8};
use ark_relations::gr1cs::{ConstraintSynthesizer, ConstraintSystem, OptimizationGoal};
use ark_std::rand::{rngs::StdRng, SeedableRng};
use forest_harness::{circuit::MODES, kit, poseidon::Params};
use std::{sync::Arc, time::Instant};

fn circuits(runs: usize) {
    // every round proves each circuit once, in turn, so that load from other jobs on the machine
    // falls on all circuits alike; the median per circuit is reported
    let p = Arc::new(Params::load());
    let threads = std::env::var("RAYON_NUM_THREADS").unwrap_or_else(|_| "all".into());
    let mut keys = Vec::new();
    for m in MODES {
        let cs = ConstraintSystem::<Fr>::new_ref();
        kit::dummy(p.clone(), m).generate_constraints(cs.clone()).unwrap();
        keys.push((m.describe().to_string(), cs.num_constraints(), m.n_public(), Some(m), kit::setup(p.clone(), m)));
    }
    let cs = ConstraintSystem::<Fr>::new_ref();
    kit::settle_dummy(p.clone()).generate_constraints(cs.clone()).unwrap();
    keys.push(("settle 16 queued leaves (design C)".to_string(), cs.num_constraints(), 6, None, kit::settle_setup(p.clone())));
    let mut times: Vec<Vec<f64>> = vec![Vec::new(); keys.len()];
    for r in 0..runs {
        for (i, (_, _, _, m, (pk, vk))) in keys.iter().enumerate() {
            let t = Instant::now();
            match m {
                Some(m) => {
                    let c = kit::dense(p.clone(), *m, 77 + r as u64);
                    let publics = c.publics();
                    let t0 = Instant::now();
                    let proof = kit::prove(pk, c, 77 + r as u64);
                    times[i].push(t0.elapsed().as_secs_f64() * 1000.0);
                    assert!(kit::verify_host(vk, &publics, &proof));
                }
                None => {
                    let mut c = kit::settle_dummy(p.clone());
                    c.leaves = (0..16).map(|k| kit::test_scalar("leaf", r as u64 * 100 + k)).collect();
                    c.verifier_leaves = c.leaves.clone();
                    c.siblings = (0..28).map(|k| kit::test_scalar("sib", r as u64 * 100 + k)).collect();
                    c.start = 16 * (5 + r as u64);
                    c.old_root = c.old_root_from_path();
                    let publics = c.publics();
                    let t0 = Instant::now();
                    let proof = kit::settle_prove(pk, c, 77 + r as u64);
                    times[i].push(t0.elapsed().as_secs_f64() * 1000.0);
                    assert!(kit::verify_host(vk, &publics, &proof));
                }
            }
            let _ = t;
        }
    }
    for (i, (name, n, np, _, _)) in keys.iter().enumerate() {
        let mut t = times[i].clone();
        t.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!("PROVER {name} | {n} constraints | {np} public inputs | threads {threads} | Groth16 prove over BLS12-381, median of {runs} (interleaved): {:.0} ms (min {:.0}, max {:.0})", t[runs / 2], t[0], t[runs - 1]);
    }
}

/// BN254 Poseidon shape (width 3, 8 full + 57 partial rounds, the BN254 set behind parameters = 0),
/// computed with EMULATED BN254 arithmetic inside a BLS12-381 circuit. The constants are random:
/// the count does not depend on their values.
fn bn254_poseidon_emulated() -> (usize, f64) {
    type Ef = EmulatedFpVar<ark_bn254::Fr, Fr>;
    let mut rng = StdRng::seed_from_u64(1);
    let cs = ConstraintSystem::<Fr>::new_ref();
    cs.set_optimization_goal(OptimizationGoal::Constraints);
    let t0 = Instant::now();
    let (rf, rp) = (8, 57);
    let ark: Vec<ark_bn254::Fr> = (0..(rf + rp) * 3).map(|_| ark_bn254::Fr::rand(&mut rng)).collect();
    let mds: Vec<ark_bn254::Fr> = (0..9).map(|_| ark_bn254::Fr::rand(&mut rng)).collect();
    let a = Ef::new_witness(cs.clone(), || Ok(ark_bn254::Fr::from(1u64))).unwrap();
    let b = Ef::new_witness(cs.clone(), || Ok(ark_bn254::Fr::from(2u64))).unwrap();
    let mut s: Vec<Ef> = vec![Ef::zero(), a, b];
    for r in 0..rf + rp {
        for i in 0..3 {
            s[i] = &s[i] + Ef::constant(ark[r * 3 + i]);
        }
        let full = r < rf / 2 || r >= rf / 2 + rp;
        for i in 0..3 {
            if full || i == 0 {
                let x2 = s[i].square().unwrap();
                let x4 = x2.square().unwrap();
                s[i] = &x4 * &s[i];
            }
        }
        let mut n = Vec::new();
        for i in 0..3 {
            let mut acc = Ef::zero();
            for j in 0..3 {
                acc = acc + &s[j] * Ef::constant(mds[i * 3 + j]);
            }
            n.push(acc);
        }
        s = n;
    }
    let out = Ef::new_input(cs.clone(), || s[0].value()).unwrap();
    s[0].enforce_equal(&out).unwrap();
    (cs.num_constraints(), t0.elapsed().as_secs_f64())
}

/// Knapsack (subset-sum, Ajtai) hash over Fr with digests of `n` field elements: the 2n input
/// elements are split into bits (non-unique split: soundness rests on collision resistance of the
/// map on bit strings), and each output element is a fixed linear combination of the bits.
fn knapsack(n: usize) -> usize {
    let cs = ConstraintSystem::<Fr>::new_ref();
    let mut rng = StdRng::seed_from_u64(2);
    let ins: Vec<FpVar<Fr>> = (0..2 * n).map(|_| FpVar::new_witness(cs.clone(), || Ok(Fr::rand(&mut rng))).unwrap()).collect();
    let mut bits = Vec::new();
    for x in &ins {
        bits.extend(x.to_non_unique_bits_le().unwrap());
    }
    for k in 0..n {
        let mut acc = FpVar::Constant(Fr::zero());
        for (i, b) in bits.iter().enumerate() {
            let a = Fr::from((i * 7 + k * 13 + 1) as u64).pow([3u64]);
            acc += FpVar::from(b.clone()) * FpVar::Constant(a);
        }
        let out = FpVar::new_input(cs.clone(), || acc.value()).unwrap();
        acc.enforce_equal(&out).unwrap();
    }
    cs.num_constraints()
}

fn hashes() {
    let p = Params::load();
    let cs = ConstraintSystem::<Fr>::new_ref();
    let a = FpVar::new_witness(cs.clone(), || Ok(Fr::from(1u64))).unwrap();
    let b = FpVar::new_witness(cs.clone(), || Ok(Fr::from(2u64))).unwrap();
    let o = FpVar::new_input(cs.clone(), || Ok(p.h2(Fr::from(1u64), Fr::from(2u64)))).unwrap();
    p.hash_var(&[a, b]).unwrap().enforce_equal(&o).unwrap();
    println!("HASH proposal's Poseidon, 2 inputs (t = 3), native: {} constraints, satisfied {}", cs.num_constraints(), cs.is_satisfied().unwrap());
    let cs = ConstraintSystem::<Fr>::new_ref();
    let data = UInt8::new_witness_vec(cs.clone(), &[7u8; 64]).unwrap();
    let _ = Sha256Gadget::digest(&data).unwrap();
    println!("HASH SHA-256 of 64 bytes (two compressions, arkworks gadget), no output check: {} constraints", cs.num_constraints());
    for n in [2, 3, 4] {
        println!("HASH knapsack (subset-sum) over Fr, digest of {n} elements (2 x {n} x 255 input bits): {} constraints", knapsack(n));
    }
    let (c, s) = bn254_poseidon_emulated();
    println!("HASH BN254 Poseidon (t = 3, 8 + 57 rounds) in EMULATED BN254 arithmetic inside a BLS12-381 circuit (arkworks EmulatedFpVar, goal: constraints): {c} constraints ({s:.1} s to build)");
    let _ = Fr::MODULUS;
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("circuits") => circuits(args.get(2).map(|x| x.parse().unwrap()).unwrap_or(5)),
        Some("hashes") => hashes(),
        _ => eprintln!("usage: count circuits <runs> | count hashes"),
    }
}
