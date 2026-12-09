//! The proposal's Poseidon over the BLS12-381 scalar field, every width, on the host: the
//! constants (read from the normative file), a reference hash in plain arkworks arithmetic, and the
//! same hash as R1CS constraints. Adapted from an earlier circuit.
use ark_bls12_381::Fr;
use ark_ff::{BigInteger, Field, PrimeField, Zero};
use ark_r1cs_std::fields::{fp::FpVar, FieldVar};
use ark_relations::gr1cs::SynthesisError;
use std::collections::BTreeMap;

/// The normative constants file of the proposal (copied unchanged into ext/; sha256 is checked by run).
pub const PARAMS_TXT: &str = include_str!("../../../ext/bls12381_x5_params.txt");
pub const PARAMS_SHA256: &str = "1b3deaa99f1af1485535bf80b63b09fead229b2bc4db19e1b92a7b9a4ee9f4bf";

#[derive(Clone)]
pub struct P {
    pub rf: usize,
    pub rp: usize,
    pub ark: Vec<Vec<Fr>>,
    pub mds: Vec<Vec<Fr>>,
}

pub struct Params {
    pub by_t: BTreeMap<usize, P>,
}

fn fr_hex(h: &str) -> Fr {
    let b: Vec<u8> = (0..32).map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap()).collect();
    let x = Fr::from_be_bytes_mod_order(&b);
    assert_eq!(x.into_bigint().to_bytes_be(), b, "non-canonical constant");
    x
}

impl Params {
    pub fn load() -> Params {
        let mut lines = PARAMS_TXT.lines();
        let mut by_t = BTreeMap::new();
        while let Some(h) = lines.next() {
            let f: Vec<usize> = h.split(' ').skip(1).map(|x| x.parse().unwrap()).collect();
            let (t, rf, rp) = (f[0], f[1], f[2]);
            let mut take = |n: usize| -> Vec<Fr> { (0..n).map(|_| fr_hex(lines.next().unwrap())).collect() };
            let ark = take((rf + rp) * t).chunks(t).map(|c| c.to_vec()).collect();
            let mds = take(t * t).chunks(t).map(|c| c.to_vec()).collect();
            by_t.insert(t, P { rf, rp, ark, mds });
        }
        assert_eq!(by_t.len(), 12);
        Params { by_t }
    }

    /// Reference hash of 1 to 12 inputs: state [0, inputs], output state[0].
    pub fn hash(&self, inputs: &[Fr]) -> Fr {
        let t = inputs.len() + 1;
        let p = &self.by_t[&t];
        let mut s = vec![Fr::zero()];
        s.extend_from_slice(inputs);
        for r in 0..p.rf + p.rp {
            for i in 0..t {
                s[i] += p.ark[r][i];
            }
            if r < p.rf / 2 || r >= p.rf / 2 + p.rp {
                for x in s.iter_mut() {
                    *x = x.pow([5u64]);
                }
            } else {
                s[0] = s[0].pow([5u64]);
            }
            let mut n = vec![Fr::zero(); t];
            for i in 0..t {
                for j in 0..t {
                    n[i] += p.mds[i][j] * s[j];
                }
            }
            s = n;
        }
        s[0]
    }
    pub fn h2(&self, a: Fr, b: Fr) -> Fr {
        self.hash(&[a, b])
    }

    /// The same hash as constraints: 3 multiplications per x^5.
    pub fn hash_var(&self, inputs: &[FpVar<Fr>]) -> Result<FpVar<Fr>, SynthesisError> {
        let t = inputs.len() + 1;
        let p = &self.by_t[&t];
        let mut s: Vec<FpVar<Fr>> = vec![FpVar::Constant(Fr::zero())];
        s.extend_from_slice(inputs);
        let sbox = |x: &FpVar<Fr>| -> Result<FpVar<Fr>, SynthesisError> {
            let x2 = x.square()?;
            let x4 = x2.square()?;
            Ok(&x4 * x)
        };
        for r in 0..p.rf + p.rp {
            for i in 0..t {
                s[i] = &s[i] + FpVar::Constant(p.ark[r][i]);
            }
            if r < p.rf / 2 || r >= p.rf / 2 + p.rp {
                for i in 0..t {
                    s[i] = sbox(&s[i])?;
                }
            } else {
                s[0] = sbox(&s[0])?;
            }
            let mut n = Vec::with_capacity(t);
            for i in 0..t {
                let mut acc = FpVar::Constant(Fr::zero());
                for j in 0..t {
                    acc = acc + &s[j] * FpVar::Constant(p.mds[i][j]);
                }
                n.push(acc);
            }
            s = n;
        }
        Ok(s[0].clone())
    }
}

/// Commitment to a list of field elements with the 12-input hash: first 12 values, then the
/// running digest and the next 11, the last chunk padded with zeros. Host and circuit agree.
pub fn chain_digest(p: &Params, vals: &[Fr]) -> Fr {
    let mut d: Option<Fr> = None;
    let mut i = 0;
    while i < vals.len() || d.is_none() {
        let mut chunk = Vec::with_capacity(12);
        if let Some(x) = d {
            chunk.push(x);
        }
        while chunk.len() < 12 && i < vals.len() {
            chunk.push(vals[i]);
            i += 1;
        }
        while chunk.len() < 12 {
            chunk.push(Fr::zero());
        }
        d = Some(p.hash(&chunk));
    }
    d.unwrap()
}
pub fn chain_digest_var(p: &Params, vals: &[FpVar<Fr>]) -> Result<FpVar<Fr>, SynthesisError> {
    let mut d: Option<FpVar<Fr>> = None;
    let mut i = 0;
    while i < vals.len() || d.is_none() {
        let mut chunk = Vec::with_capacity(12);
        if let Some(x) = &d {
            chunk.push(x.clone());
        }
        while chunk.len() < 12 && i < vals.len() {
            chunk.push(vals[i].clone());
            i += 1;
        }
        while chunk.len() < 12 {
            chunk.push(FpVar::Constant(Fr::zero()));
        }
        d = Some(p.hash_var(&chunk)?);
    }
    Ok(d.unwrap())
}

pub fn le(x: &Fr) -> [u8; 32] {
    let mut o = [0u8; 32];
    o.copy_from_slice(&x.into_bigint().to_bytes_le());
    o
}
pub fn from_le(b: &[u8; 32]) -> Fr {
    let x = Fr::from_le_bytes_mod_order(b);
    assert_eq!(&le(&x), b, "non-canonical");
    x
}
