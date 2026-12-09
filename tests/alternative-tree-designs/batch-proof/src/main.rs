//! A design that needs no Poseidon syscall over BLS12-381, measured: the program only keeps the
//! new leaves in a queue, and one prover appends them to the tree in batches, with a proof.
//!   circuits   constraints and proving times (no chain)
//!   sha [n]    the same for a user's proof when the tree hash is SHA-256, n levels
//!   gen        writes the files that the program embeds
//!   chain      on a real, unpatched Agave validator on this machine: cost, bad proofs, waiting time
//! It needs no change to Solana. Run from this folder. `chain` needs BT_BIN and BT_WORK (see chain.rs).
mod chain;
mod circuit;
#[allow(dead_code)]
#[path = "../../../agave-validators/src/rpc.rs"]
mod rpc;

use ark_bls12_381::{Bls12_381, Fr, G1Affine, G2Affine};
use ark_ff::{One, Zero};
use ark_groth16::{Groth16, Proof};
use ark_relations::gr1cs::ConstraintSynthesizer;
use ark_serialize::{CanonicalSerialize, Compress};
use ark_snark::SNARK;
use ark_std::rand::{rngs::StdRng, SeedableRng};
use circuit::*;
use std::time::Instant;

/// The batch sizes of the test program, 2^k leaves: 2 to 128.
pub const SIZES: [usize; 7] = [1, 2, 3, 4, 5, 6, 7];

// ---------------------------------------------------------------- SIMD-0388 encodings, little-endian, uncompressed
fn g1(p: &G1Affine) -> Vec<u8> {
    let mut v = vec![];
    p.x.serialize_uncompressed(&mut v).unwrap();
    p.y.serialize_uncompressed(&mut v).unwrap();
    v
}
fn g2(p: &G2Affine) -> Vec<u8> {
    let mut v = vec![];
    for c in [&p.x.c0, &p.x.c1, &p.y.c0, &p.y.c1] {
        c.serialize_uncompressed(&mut v).unwrap();
    }
    v
}
pub fn proof_bytes(p: &Proof<Bls12_381>) -> Vec<u8> {
    [g1(&p.a), g2(&p.b), g1(&p.c)].concat()
}

fn gen() {
    let p = params();
    std::fs::create_dir_all("artifacts").unwrap();
    let t = Tree::new(&p);
    std::fs::write("artifacts/empty_root.bin", le(&t.zeros[DEPTH])).unwrap();
    for bind in [Bind::Public, Bind::Point] {
        for k in SIZES {
            let vk = setup(Tree::new(&p).append(&vec![Fr::one(); 1 << k], bind)).vk;
            let mut v = [g1(&vk.alpha_g1), g2(&-vk.beta_g2), g2(&-vk.gamma_g2), g2(&-vk.delta_g2)].concat();
            vk.gamma_abc_g1.iter().for_each(|x| v.extend(g1(x)));
            std::fs::write(format!("artifacts/vk_{bind:?}_{k}.bin").to_lowercase(), v).unwrap();
        }
    }
}

// ---------------------------------------------------------------- times
fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}
/// Prove `runs` times, check every proof, and check that a changed public input is refused.
fn measure<C: ConstraintSynthesizer<Fr> + Clone>(name: &str, c: C, publics: &[Fr], runs: usize) {
    let (n, ok) = count(c.clone());
    assert!(ok, "{name}: not satisfied");
    let t = Instant::now();
    let pk = setup(c.clone());
    let setup_s = t.elapsed().as_secs_f64();
    let mut rng = StdRng::seed_from_u64(1);
    let mut ms = vec![];
    for _ in 0..runs {
        let t = Instant::now();
        let proof = Groth16::<Bls12_381>::prove(&pk, c.clone(), &mut rng).unwrap();
        ms.push(t.elapsed().as_secs_f64() * 1e3);
        assert!(Groth16::<Bls12_381>::verify(&pk.vk, publics, &proof).unwrap());
        for i in 0..publics.len().min(3) {
            let mut bad = publics.to_vec();
            bad[i] += Fr::one();
            assert!(!Groth16::<Bls12_381>::verify(&pk.vk, &bad, &proof).unwrap());
        }
    }
    let (m, lo, hi) = (median(&mut ms), ms[0], ms[ms.len() - 1]);
    println!(
        "{name} | {n} constraints | {} public inputs | prove, median of {runs}: {m:.0} ms ({lo:.0} to {hi:.0}) | test setup {setup_s:.1} s | proving key {:.1} MB",
        publics.len(),
        pk.serialized_size(Compress::No) as f64 / 1e6
    );
}
fn batch(bind: Bind, k: usize, runs: usize) {
    let p = params();
    let mut t = Tree::new(&p);
    let leaves = |a: u64| -> Vec<Fr> { (0..1u64 << k).map(|i| hash2(&p, &Fr::from(a), &Fr::from(i))).collect() };
    t.append(&leaves(1), bind); // one batch is in the tree already
    let b = t.append(&leaves(2), bind);
    // constraints that must not hold: another leaf than the one in the queue, another position
    let mut other = b.clone();
    other.leaves[0] += Fr::one();
    if bind != Bind::Public && bind != Bind::Sha {
        assert!(!count(other).1);
    }
    let name = format!("batch of {:>4} leaves, tied by {bind:?} | {} hashes", 1 << k, b.hashes());
    let publics = b.publics();
    measure(&name, b, &publics, runs);
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let threads = std::env::var("RAYON_NUM_THREADS").unwrap_or("16 (all)".into());
    match a.get(1).map(|s| s.as_str()) {
        Some("circuits") => {
            println!("arkworks 0.6 Groth16 over BLS12-381, Apple M3 Max, threads: {threads}");
            for k in [1, 3, 5, 7, 8, 10] {
                batch(Bind::Public, k, 7);
            }
            for k in [5, 7, 10] {
                batch(Bind::Chain, k, 7);
            }
            for k in [5, 7, 10] {
                batch(Bind::Point, k, 7);
            }
            for k in [1, 3, 5] {
                batch(Bind::Sha, k, 5);
            }
            let path = Path::new(&params(), false, 32);
            measure("path of one note, 32 levels, Poseidon", path.clone(), &path.publics(), 9);
        }
        Some("sha") => {
            let levels = a.get(2).map(|s| s.parse().unwrap()).unwrap_or(8);
            println!("threads: {threads}");
            let path = Path::new(&params(), true, levels);
            measure(&format!("path of one note, {levels} levels, SHA-256"), path.clone(), &path.publics(), 3);
        }
        Some("gen") => gen(),
        Some("chain") => chain::run(),
        _ => panic!("circuits, sha, gen or chain"),
    }
    let _ = Fr::zero();
}
