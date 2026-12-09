//! Checks that do not reuse the port's arithmetic.
//!
//! The generated C text is parsed back (Montgomery limbs to field elements) and
//! the optimized permutation is run in the same shape as Firedancer's C code
//! (`fd_poseidon_permute` in src/ballet/bn254/fd_poseidon.c). It is compared
//! with a textbook permutation (add round constants, S-box, full MDS matrix in
//! every round, as in the Poseidon paper) that takes its round constants and
//! MDS matrix from a source the port did not produce:
//!   BN254      light-poseidon 0.4.1, parameters::bn254_x5
//!   BLS12-381  the Agave-side prototype's bls12381_x5_params.txt
//! Field arithmetic here is arkworks, not the big integers of the port.

use ark_ff::PrimeField;
use num_bigint::BigUint;
use std::collections::HashMap;

pub const FULL_ROUNDS: usize = 8;
pub const HALF_ROUNDS: usize = 4;

/// SplitMix64, fixed seed, so that every run draws the same states.
pub struct SplitMix64(pub u64);

impl SplitMix64 {
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// A field element from 256 random bits reduced modulo the field order.
    pub fn next_field<F: PrimeField>(&mut self) -> F {
        let mut bytes = [0u8; 32];
        for chunk in bytes.chunks_mut(8) {
            chunk.copy_from_slice(&self.next_u64().to_le_bytes());
        }
        F::from_le_bytes_mod_order(&bytes)
    }
}

/// Arrays of the generated C file: name -> elements as four 64-bit limbs.
pub type Arrays = HashMap<String, Vec<[u64; 4]>>;

/// Reads back the text that `port::render` wrote (or Firedancer's own file).
pub fn parse_table(text: &str, c_type: &str) -> Result<Arrays, String> {
    let mut out: Arrays = HashMap::new();
    let mut current: Option<(String, Vec<[u64; 4]>)> = None;
    let open = format!("static const {c_type} ");
    for (no, line) in text.lines().enumerate() {
        if let Some(rest) = line.strip_prefix(&open) {
            if current.is_some() {
                return Err(format!("line {}: array inside an array", no + 1));
            }
            let name = rest.strip_suffix("[] = {").ok_or_else(|| format!("line {}: bad array header", no + 1))?;
            current = Some((name.to_string(), Vec::new()));
        } else if line == "};" {
            let (name, values) = current.take().ok_or_else(|| format!("line {}: stray close", no + 1))?;
            if out.insert(name.clone(), values).is_some() {
                return Err(format!("array {name} defined twice"));
            }
        } else if let Some(rest) = line.strip_prefix("  {{ ") {
            let body = rest.strip_suffix(", }},").ok_or_else(|| format!("line {}: bad element", no + 1))?;
            let limbs: Vec<&str> = body.split(", ").collect();
            if limbs.len() != 4 {
                return Err(format!("line {}: expected 4 limbs", no + 1));
            }
            let mut v = [0u64; 4];
            for (i, l) in limbs.iter().enumerate() {
                let hex = l.strip_prefix("0x").ok_or_else(|| format!("line {}: limb without 0x", no + 1))?;
                if hex.len() != 16 {
                    return Err(format!("line {}: limb is not 16 hex digits", no + 1));
                }
                v[i] = u64::from_str_radix(hex, 16).map_err(|e| format!("line {}: {e}", no + 1))?;
            }
            match current.as_mut() {
                Some((_, values)) => values.push(v),
                None => return Err(format!("line {}: element outside an array", no + 1)),
            }
        }
    }
    if current.is_some() {
        return Err("unterminated array".to_string());
    }
    Ok(out)
}

/// Montgomery limbs (value * 2^256 mod p) to a field element. Refuses limbs
/// that are not below the modulus.
fn from_mont<F: PrimeField>(limbs: &[u64; 4], r_inv: F) -> F {
    let mut bytes = [0u8; 32];
    for (i, l) in limbs.iter().enumerate() {
        bytes[8 * i..8 * i + 8].copy_from_slice(&l.to_le_bytes());
    }
    let as_int = BigUint::from_bytes_le(&bytes);
    let modulus: BigUint = F::MODULUS.into();
    assert!(as_int < modulus, "table element is not below the modulus");
    F::from_le_bytes_mod_order(&bytes) * r_inv
}

/// The table of one width, decoded out of Montgomery form.
pub struct WidthTable<F: PrimeField> {
    pub width: usize,
    pub partial_rounds: usize,
    pub ark: Vec<F>,
    pub mds: Vec<F>,
    pub ark_start: Vec<F>,
    pub ark_partial: Vec<F>,
    pub ark_end: Vec<F>,
    pub pre_sparse_mds: Vec<F>,
    pub sparse_mds_row: Vec<F>,
    pub sparse_mds_col: Vec<F>,
}

pub fn width_table<F: PrimeField>(arrays: &Arrays, prefix: &str, width: usize, partial_rounds: usize) -> Result<WidthTable<F>, String> {
    let r_inv = F::from(2u64).pow([256u64]).inverse().expect("2^256 is invertible");
    let get = |kind: &str, expected: usize| -> Result<Vec<F>, String> {
        let name = format!("{prefix}_{kind}_{width}");
        let raw = arrays.get(&name).ok_or_else(|| format!("array {name} is missing"))?;
        if raw.len() != expected {
            return Err(format!("array {name} has {} elements, expected {expected}", raw.len()));
        }
        Ok(raw.iter().map(|l| from_mont::<F>(l, r_inv)).collect())
    };
    let w = width;
    let rp = partial_rounds;
    Ok(WidthTable {
        width,
        partial_rounds,
        // The BLS12-381 table of this folder's patch has no ark arrays (the C
        // code never reads them). When the array is absent, ark is empty here
        // and algebra_check compares the mds arrays only.
        ark: if arrays.contains_key(&format!("{prefix}_ark_{width}")) { get("ark", (FULL_ROUNDS + rp) * w)? } else { Vec::new() },
        mds: get("mds", w * w)?,
        ark_start: get("ark_start", (HALF_ROUNDS + 1) * w)?,
        ark_partial: get("ark_partial", rp)?,
        ark_end: get("ark_end", (HALF_ROUNDS - 1) * w)?,
        pre_sparse_mds: get("pre_sparse_mds", w * w)?,
        sparse_mds_row: get("sparse_mds_row", rp * w)?,
        sparse_mds_col: get("sparse_mds_col", rp * (w - 1))?,
    })
}

fn pow5<F: PrimeField>(x: F) -> F {
    let x2 = x * x;
    let x4 = x2 * x2;
    x4 * x
}

fn apply_mds<F: PrimeField>(state: &mut [F], mds: &[F]) {
    let w = state.len();
    let mut out = vec![F::zero(); w];
    for i in 0..w {
        for j in 0..w {
            out[i] += state[j] * mds[i * w + j];
        }
    }
    state.copy_from_slice(&out);
}

/// Same sequence of steps as `fd_poseidon_permute`, except that the last step
/// applies the whole MDS matrix (Firedancer computes row 0 only, the hash
/// output), so that every state element can be compared.
pub fn optimized_permute<F: PrimeField>(t: &WidthTable<F>, state: &mut [F]) {
    let w = t.width;
    assert_eq!(state.len(), w);

    for i in 0..w {
        state[i] += t.ark_start[i];
    }
    for s in state.iter_mut() {
        *s = pow5(*s);
    }

    for round in 1..HALF_ROUNDS {
        for i in 0..w {
            state[i] += t.ark_start[round * w + i];
        }
        apply_mds(state, &t.mds);
        for s in state.iter_mut() {
            *s = pow5(*s);
        }
    }

    for i in 0..w {
        state[i] += t.ark_start[HALF_ROUNDS * w + i];
    }
    apply_mds(state, &t.pre_sparse_mds);

    for round in 0..t.partial_rounds {
        state[0] = pow5(state[0]);
        state[0] += t.ark_partial[round];
        // fd_poseidon_apply_sparse_mds
        let row = &t.sparse_mds_row[round * w..(round + 1) * w];
        let col = &t.sparse_mds_col[round * (w - 1)..(round + 1) * (w - 1)];
        let old_s0 = state[0];
        let mut new_s0 = F::zero();
        for j in 0..w {
            new_s0 += state[j] * row[j];
        }
        for i in 1..w {
            state[i] += old_s0 * col[i - 1];
        }
        state[0] = new_s0;
    }

    for s in state.iter_mut() {
        *s = pow5(*s);
    }
    for round in 0..HALF_ROUNDS - 1 {
        for i in 0..w {
            state[i] += t.ark_end[round * w + i];
        }
        apply_mds(state, &t.mds);
        for s in state.iter_mut() {
            *s = pow5(*s);
        }
    }
    apply_mds(state, &t.mds);
}

/// The permutation as the Poseidon paper states it: in every round add the
/// round constants, apply x^5 (to every element in a full round, to the first
/// element in a partial round), multiply by the MDS matrix.
pub fn textbook_permute<F: PrimeField>(state: &mut [F], ark: &[F], mds: &[F], partial_rounds: usize) {
    let w = state.len();
    assert_eq!(ark.len(), (FULL_ROUNDS + partial_rounds) * w);
    assert_eq!(mds.len(), w * w);
    for round in 0..FULL_ROUNDS + partial_rounds {
        for i in 0..w {
            state[i] += ark[round * w + i];
        }
        let full = round < HALF_ROUNDS || round >= HALF_ROUNDS + partial_rounds;
        if full {
            for s in state.iter_mut() {
                *s = pow5(*s);
            }
        } else {
            state[0] = pow5(state[0]);
        }
        apply_mds(state, mds);
    }
}

/// Base parameters of one width from a source the port did not produce.
pub struct Independent<F: PrimeField> {
    pub width: usize,
    pub partial_rounds: usize,
    pub ark: Vec<F>,
    /// Row-major.
    pub mds: Vec<F>,
}

pub struct AlgebraResult {
    pub base_compared: usize,
    pub base_equal: usize,
    pub permutations: usize,
    pub permutations_equal: usize,
    pub elements_compared: usize,
    pub negative_control_detected: bool,
}

/// For every width: (1) the table's own base arrays against the independent
/// source, (2) textbook permutation on the independent base against the
/// optimized permutation on the table, on `states` random states, (3) at one
/// width a negative control: one optimized constant changed by 1 must make the
/// comparison fail.
pub fn algebra_check<F: PrimeField>(tables: &[WidthTable<F>], independent: &[Independent<F>], states: usize, seed: u64) -> AlgebraResult {
    assert_eq!(tables.len(), independent.len());
    let mut rng = SplitMix64(seed);
    let mut res = AlgebraResult {
        base_compared: 0,
        base_equal: 0,
        permutations: 0,
        permutations_equal: 0,
        elements_compared: 0,
        negative_control_detected: false,
    };
    for (t, ind) in tables.iter().zip(independent) {
        assert_eq!(t.width, ind.width);
        assert_eq!(t.partial_rounds, ind.partial_rounds);
        assert!(t.ark.is_empty() || t.ark.len() == ind.ark.len());
        assert_eq!(t.mds.len(), ind.mds.len());
        for (a, b) in t.ark.iter().zip(&ind.ark).chain(t.mds.iter().zip(&ind.mds)) {
            res.base_compared += 1;
            if a == b {
                res.base_equal += 1;
            }
        }
        for _ in 0..states {
            let input: Vec<F> = (0..t.width).map(|_| rng.next_field::<F>()).collect();
            let mut a = input.clone();
            textbook_permute(&mut a, &ind.ark, &ind.mds, ind.partial_rounds);
            let mut b = input.clone();
            optimized_permute(t, &mut b);
            res.permutations += 1;
            res.elements_compared += t.width;
            if a == b {
                res.permutations_equal += 1;
            }
        }
    }

    // Negative control on the first table: add 1 to one sparse row constant of
    // the last partial round and expect a different output.
    let t = &tables[0];
    let ind = &independent[0];
    let mut broken = WidthTable {
        width: t.width,
        partial_rounds: t.partial_rounds,
        ark: t.ark.clone(),
        mds: t.mds.clone(),
        ark_start: t.ark_start.clone(),
        ark_partial: t.ark_partial.clone(),
        ark_end: t.ark_end.clone(),
        pre_sparse_mds: t.pre_sparse_mds.clone(),
        sparse_mds_row: t.sparse_mds_row.clone(),
        sparse_mds_col: t.sparse_mds_col.clone(),
    };
    let last = broken.sparse_mds_row.len() - 1;
    broken.sparse_mds_row[last] += F::one();
    let input: Vec<F> = (0..t.width).map(|_| rng.next_field::<F>()).collect();
    let mut a = input.clone();
    textbook_permute(&mut a, &ind.ark, &ind.mds, ind.partial_rounds);
    let mut b = input.clone();
    optimized_permute(&broken, &mut b);
    res.negative_control_detected = a != b;
    res
}
