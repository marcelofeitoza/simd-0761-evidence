//! Poseidon, width 3 (two inputs), on the host: the parameters, a reference permutation written
//! with arkworks field arithmetic only, and the same hash as R1CS constraints.
//!
//! State layout of both instances: [0, a, b], output = state[0] after the permutation. This is
//! what `sol_poseidon` computes for two inputs with `parameters = 0` (BN254, today) and with
//! `parameters = 1` (BLS12-381, the proposal).
use ark_ff::PrimeField;
use ark_r1cs_std::fields::{fp::FpVar, FieldVar};
use ark_relations::gr1cs::SynthesisError;

#[derive(Clone)]
pub struct Params<F> {
    pub rf: usize,
    pub rp: usize,
    /// round constants, one row of 3 per round
    pub ark: Vec<[F; 3]>,
    /// new[i] = sum_j mds[i][j] * state[j]
    pub mds: [[F; 3]; 3],
}

/// The proposal's constants. This line named the same file in an earlier folder.
pub const BLS_PARAMS_TXT: &str = include_str!("../../../../../assets/simd-0761/bls12381_x5_params.txt");

/// Parser: blocks of
/// `T <width> <full rounds> <partial rounds>`, then (rf + rp) * t round constants, then t * t
/// matrix entries (row-major), each a 64-digit big-endian hex number. Returns the width-3 block.
pub fn bls_params() -> Params<ark_bls12_381::Fr> {
    use ark_bls12_381::Fr;
    use ark_ff::BigInteger;
    let hex = |l: &str| -> Fr {
        let b: Vec<u8> = (0..32).map(|i| u8::from_str_radix(&l[2 * i..2 * i + 2], 16).unwrap()).collect();
        let x = Fr::from_be_bytes_mod_order(&b);
        assert_eq!(x.into_bigint().to_bytes_be(), b, "non-canonical constant");
        x
    };
    let mut lines = BLS_PARAMS_TXT.lines();
    while let Some(h) = lines.next() {
        let f: Vec<usize> = h.split(' ').skip(1).map(|x| x.parse().unwrap()).collect();
        let (t, rf, rp) = (f[0], f[1], f[2]);
        let mut take = |n: usize| -> Vec<Fr> { (0..n).map(|_| hex(lines.next().unwrap())).collect() };
        let ark = take((rf + rp) * t);
        let m = take(t * t);
        if t == 3 {
            let ark = ark.chunks(3).map(|c| [c[0], c[1], c[2]]).collect();
            let mds = [[m[0], m[1], m[2]], [m[3], m[4], m[5]], [m[6], m[7], m[8]]];
            return Params { rf, rp, ark, mds };
        }
    }
    panic!("no width-3 block in the parameter file");
}

/// The constants behind `parameters = 0`: light-poseidon's circom-compatible BN254 table (the
/// crate the deployed syscall uses). light-poseidon is on arkworks 0.5, this harness on 0.6, so
/// each constant crosses over as canonical bytes.
pub fn bn_params() -> Params<ark_bn254::Fr> {
    let p = light_poseidon::parameters::bn254_x5::get_poseidon_parameters::<ark_bn254_05::Fr>(3).unwrap();
    assert_eq!(p.width, 3);
    let conv = |x: &ark_bn254_05::Fr| -> ark_bn254::Fr {
        let big = ark_ff_05::PrimeField::into_bigint(*x);
        let bytes = ark_ff_05::BigInteger::to_bytes_le(&big);
        ark_bn254::Fr::from_le_bytes_mod_order(&bytes)
    };
    let ark: Vec<[ark_bn254::Fr; 3]> = p.ark.chunks(3).map(|c| [conv(&c[0]), conv(&c[1]), conv(&c[2])]).collect();
    assert_eq!(ark.len(), p.full_rounds + p.partial_rounds);
    let m = &p.mds;
    let mds = [[conv(&m[0][0]), conv(&m[0][1]), conv(&m[0][2])], [conv(&m[1][0]), conv(&m[1][1]), conv(&m[1][2])], [conv(&m[2][0]), conv(&m[2][1]), conv(&m[2][2])]];
    Params { rf: p.full_rounds, rp: p.partial_rounds, ark, mds }
}

/// Reference hash: per round add constants, S-box x^5 (only state[0] in partial rounds), then
/// state = M * state. Plain field arithmetic, no shortcut.
pub fn hash2<F: PrimeField>(p: &Params<F>, a: F, b: F) -> F {
    let mut s = [F::zero(), a, b];
    for r in 0..p.rf + p.rp {
        for i in 0..3 {
            s[i] += p.ark[r][i];
        }
        let full = r < p.rf / 2 || r >= p.rf / 2 + p.rp;
        for i in 0..3 {
            if full || i == 0 {
                let x2 = s[i] * s[i];
                let x4 = x2 * x2;
                s[i] = x4 * s[i];
            }
        }
        let mut n = [F::zero(); 3];
        for i in 0..3 {
            for j in 0..3 {
                n[i] += p.mds[i][j] * s[j];
            }
        }
        s = n;
    }
    s[0]
}

/// The same hash as constraints, generic over the field, width fixed to 3:
/// 3 multiplications per x^5; additions and constant multiplications add no constraint.
pub fn hash2_var<F: PrimeField>(p: &Params<F>, a: &FpVar<F>, b: &FpVar<F>) -> Result<FpVar<F>, SynthesisError> {
    let mut s: Vec<FpVar<F>> = vec![FpVar::Constant(F::zero()), a.clone(), b.clone()];
    let sbox = |x: &FpVar<F>| -> Result<FpVar<F>, SynthesisError> {
        let x2 = x.square()?;
        let x4 = x2.square()?;
        Ok(&x4 * x)
    };
    for r in 0..p.rf + p.rp {
        for i in 0..3 {
            s[i] = &s[i] + FpVar::Constant(p.ark[r][i]);
        }
        if r < p.rf / 2 || r >= p.rf / 2 + p.rp {
            for i in 0..3 {
                s[i] = sbox(&s[i])?;
            }
        } else {
            s[0] = sbox(&s[0])?;
        }
        let mut n = Vec::with_capacity(3);
        for i in 0..3 {
            let mut acc = FpVar::Constant(F::zero());
            for j in 0..3 {
                acc = acc + &s[j] * FpVar::Constant(p.mds[i][j]);
            }
            n.push(acc);
        }
        s = n;
    }
    Ok(s[0].clone())
}
