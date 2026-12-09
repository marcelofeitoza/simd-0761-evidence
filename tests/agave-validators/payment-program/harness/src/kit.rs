//! Per-curve pieces: the Poseidon instance, the byte encodings the syscalls expect, and the
//! Groth16 key and proof serialisation that matches program/src/lib.rs.
use crate::{
    circuit::TestCircuit,
    poseidon::{bls_params, bn_params, Params},
};
use ark_ec::{pairing::Pairing, AffineRepr, CurveGroup};
use ark_ff::{BigInteger, PrimeField, Zero};
use ark_groth16::{Groth16, Proof, ProvingKey, VerifyingKey};
use ark_serialize::CanonicalSerialize;
use ark_snark::{CircuitSpecificSetupSNARK, SNARK};
use ark_std::rand::{rngs::StdRng, SeedableRng};
use sha2::{Digest, Sha256};
use std::sync::Arc;

pub type Fr<K> = <<K as Kit>::E as Pairing>::ScalarField;

pub trait Kit {
    type E: Pairing;
    /// the value stored in the tree account and understood by the program
    const CURVE: u8;
    const NAME: &'static str;
    /// file stem of the generated artifacts
    const STEM: &'static str;
    const SETUP_SEED: u64;
    fn params() -> Params<Fr<Self>>;
    /// a scalar in the byte order the program uses for this curve
    fn fr_bytes(x: &Fr<Self>) -> [u8; 32];
    /// alpha | -beta | -gamma | -delta | IC[0..10], uncompressed, in the syscalls' encoding
    fn vk_bytes(vk: &VerifyingKey<Self::E>) -> Vec<u8>;
    /// A | B | C in the syscalls' encoding
    fn proof_bytes(p: &Proof<Self::E>, compressed: bool) -> Vec<u8>;
    /// what the validator's `sol_poseidon` host function returns for two inputs of this instance
    fn syscall_host_hash(a: &[u8; 32], b: &[u8; 32]) -> [u8; 32];
}

/// Deterministic test scalar from a label (sha256, reduced).
pub fn test_scalar<F: PrimeField>(label: &str, i: u64) -> F {
    let mut h = Sha256::new();
    h.update(label.as_bytes());
    h.update(i.to_le_bytes());
    let a = h.finalize();
    let mut h2 = Sha256::new();
    h2.update(a);
    let mut bytes = a.to_vec();
    bytes.extend_from_slice(&h2.finalize());
    F::from_le_bytes_mod_order(&bytes)
}

/// Deterministic trusted setup of the test circuit (a seeded RNG: fine for a test, never for real keys).
pub fn setup<K: Kit>() -> (ProvingKey<K::E>, VerifyingKey<K::E>) {
    let p = Arc::new(K::params());
    let f = |n: u64| Fr::<K>::from(n);
    let c = TestCircuit::honest(p, f(0), f(1), f(2), f(3), f(4), f(5));
    let mut rng = StdRng::seed_from_u64(K::SETUP_SEED);
    Groth16::<K::E>::setup(c, &mut rng).unwrap()
}

pub fn prove<K: Kit>(pk: &ProvingKey<K::E>, c: TestCircuit<Fr<K>>, seed: u64) -> Proof<K::E> {
    let mut rng = StdRng::seed_from_u64(seed);
    Groth16::<K::E>::prove(pk, c, &mut rng).unwrap()
}

pub fn verify_host<K: Kit>(vk: &VerifyingKey<K::E>, publics: &[Fr<K>], proof: &Proof<K::E>) -> bool {
    Groth16::<K::E>::verify(vk, publics, proof).unwrap()
}

/// A different valid proof-shaped object: A replaced by 2A (still a point of the group).
pub fn tamper_a<E: Pairing>(p: &Proof<E>) -> Proof<E> {
    Proof { a: (p.a.into_group() + p.a.into_group()).into_affine(), b: p.b, c: p.c }
}

// ---------------------------------------------------------------- BLS12-381, SIMD-0388 little-endian
// Encodings: each base-field element is 48 little-endian bytes; G2 coordinates are c0 then c1; a
// compressed point is x with bit 7 of the last byte set and bit 5 set when y is the larger root.
pub struct Bls;
mod bls {
    use super::*;
    use ark_bls12_381::{Fq, G1Affine, G2Affine};
    pub fn fq(x: &Fq) -> Vec<u8> {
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
}
impl Kit for Bls {
    type E = ark_bls12_381::Bls12_381;
    const CURVE: u8 = 1;
    const NAME: &'static str = "BLS12-381";
    const STEM: &'static str = "bls12_381";
    const SETUP_SEED: u64 = 381;
    fn params() -> Params<ark_bls12_381::Fr> {
        bls_params()
    }
    fn fr_bytes(x: &ark_bls12_381::Fr) -> [u8; 32] {
        let mut o = [0u8; 32];
        o.copy_from_slice(&x.into_bigint().to_bytes_le());
        o
    }
    fn vk_bytes(vk: &VerifyingKey<Self::E>) -> Vec<u8> {
        assert_eq!(vk.gamma_abc_g1.len(), 10);
        let mut v = bls::g1(&vk.alpha_g1);
        v.extend(bls::g2(&(-vk.beta_g2)));
        v.extend(bls::g2(&(-vk.gamma_g2)));
        v.extend(bls::g2(&(-vk.delta_g2)));
        for p in &vk.gamma_abc_g1 {
            v.extend(bls::g1(p));
        }
        v
    }
    fn proof_bytes(p: &Proof<Self::E>, compressed: bool) -> Vec<u8> {
        let mut v = if compressed { bls::g1c(&p.a) } else { bls::g1(&p.a) };
        v.extend(if compressed { bls::g2c(&p.b) } else { bls::g2(&p.b) });
        v.extend(if compressed { bls::g1c(&p.c) } else { bls::g1(&p.c) });
        v
    }
    fn syscall_host_hash(a: &[u8; 32], b: &[u8; 32]) -> [u8; 32] {
        solana_poseidon::hashv(solana_poseidon::Parameters::Bls12381X5, solana_poseidon::Endianness::LittleEndian, &[a, b]).unwrap().to_bytes()
    }
}

// ---------------------------------------------------------------- BN254, alt_bn128 big-endian
// Encodings: 32-byte
// big-endian coordinates, G2 coordinates are c1 then c0; compression by solana-bn254.
pub struct Bn;
mod bn {
    use super::*;
    use ark_bn254::{Fq, G1Affine, G2Affine};
    pub fn fq(x: &Fq) -> Vec<u8> {
        x.into_bigint().to_bytes_be()
    }
    pub fn g1(p: &G1Affine) -> Vec<u8> {
        assert!(!p.is_zero());
        let mut v = fq(&p.x);
        v.extend(fq(&p.y));
        v
    }
    pub fn g2(p: &G2Affine) -> Vec<u8> {
        assert!(!p.is_zero());
        let mut v = fq(&p.x.c1);
        v.extend(fq(&p.x.c0));
        v.extend(fq(&p.y.c1));
        v.extend(fq(&p.y.c0));
        v
    }
}
impl Kit for Bn {
    type E = ark_bn254::Bn254;
    const CURVE: u8 = 0;
    const NAME: &'static str = "BN254";
    const STEM: &'static str = "bn254";
    const SETUP_SEED: u64 = 254;
    fn params() -> Params<ark_bn254::Fr> {
        bn_params()
    }
    fn fr_bytes(x: &ark_bn254::Fr) -> [u8; 32] {
        let mut o = [0u8; 32];
        o.copy_from_slice(&x.into_bigint().to_bytes_be());
        o
    }
    fn vk_bytes(vk: &VerifyingKey<Self::E>) -> Vec<u8> {
        assert_eq!(vk.gamma_abc_g1.len(), 10);
        let mut v = bn::g1(&vk.alpha_g1);
        v.extend(bn::g2(&(-vk.beta_g2)));
        v.extend(bn::g2(&(-vk.gamma_g2)));
        v.extend(bn::g2(&(-vk.delta_g2)));
        for p in &vk.gamma_abc_g1 {
            v.extend(bn::g1(p));
        }
        v
    }
    fn proof_bytes(p: &Proof<Self::E>, compressed: bool) -> Vec<u8> {
        use solana_bn254::compression::prelude::{alt_bn128_g1_compress_be, alt_bn128_g2_compress_be};
        if !compressed {
            let mut v = bn::g1(&p.a);
            v.extend(bn::g2(&p.b));
            v.extend(bn::g1(&p.c));
            return v;
        }
        let a: [u8; 32] = alt_bn128_g1_compress_be(&bn::g1(&p.a)).unwrap();
        let b: [u8; 64] = alt_bn128_g2_compress_be(&bn::g2(&p.b)).unwrap();
        let c: [u8; 32] = alt_bn128_g1_compress_be(&bn::g1(&p.c)).unwrap();
        let mut v = a.to_vec();
        v.extend(b);
        v.extend(c);
        v
    }
    fn syscall_host_hash(a: &[u8; 32], b: &[u8; 32]) -> [u8; 32] {
        solana_poseidon::hashv(solana_poseidon::Parameters::Bn254X5, solana_poseidon::Endianness::BigEndian, &[a, b]).unwrap().to_bytes()
    }
}
