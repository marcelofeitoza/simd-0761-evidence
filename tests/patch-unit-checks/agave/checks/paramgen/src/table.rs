//! The final parameter table of the proposal and its text encoding.
//!
//! For each width t = 2..=13: round numbers from the CURRENT reference script
//! (`rounds::current::calc_final_numbers_fixed(r, 255, t, 5, 128, true)`), then round constants and
//! MDS matrix from the Grain LFSR seeded with exactly those numbers, the MDS matrix being accepted
//! only if it passes the reference script's three algorithms.
//!
//! Text encoding (the file embedded by the vendored `solana-poseidon`): per width a header line
//! `T <t> <R_F> <R_P>`, then `(R_F + R_P) * t` round constants, then `t * t` MDS entries row-major,
//! one 64-digit big-endian hex number per line.
use crate::field::Field;
use crate::grain::{generate_constants, Grain};
use crate::mds_checks::{generate_matrix, GeneratedMatrix};
use crate::perm::Params;
use crate::rounds::{self, RoundNumbers};
use crate::{big_to_hex64, hex_to_big};
use std::fmt::Write;

pub const MIN_T: usize = 2;
pub const MAX_T: usize = 13;
pub const ALPHA: i64 = 5;
pub const SECURITY_LEVEL: i64 = 128;

pub struct Generated {
    pub params: Params,
    pub matrix: GeneratedMatrix,
    /// Grain bits consumed in total (constants + matrix sampling).
    pub grain_bits: u64,
}

/// `init_generator` + `generate_constants` + `generate_matrix` for explicit round numbers
/// (field = 1 for GF(p), sbox = 0 for x^alpha, as the script is invoked: `1 0 <n> <t> 5 128 <p>`).
pub fn generate_with_rounds(f: &Field, n: u64, t: usize, r_f: usize, r_p: usize) -> Generated {
    let mut g = Grain::new(1, 0, n, t as u64, r_f as u64, r_p as u64);
    let round_constants = generate_constants(&mut g, f, n, t as u64, r_f as u64, r_p as u64);
    let matrix = generate_matrix(&mut g, f, n, t);
    Generated { params: Params { t, r_f, r_p, round_constants, mds: matrix.sample.m.clone() }, grain_bits: g.bits_out, matrix }
}

/// Round numbers of the current reference script for one width.
pub fn current_rounds(f: &Field, n: u64, t: usize) -> RoundNumbers {
    rounds::current::calc_final_numbers_fixed(&f.p, n as i64, t as i64, ALPHA, SECURITY_LEVEL, true)
}

/// The Rust port of what `sage generate_params_poseidon.sage 1 0 <n> <t> 5 128 <p>` computes, end
/// to end. The Sage script itself is not run anywhere in this folder.
pub fn generate_like_reference_script(f: &Field, n: u64, t: usize) -> Generated {
    let r = current_rounds(f, n, t);
    generate_with_rounds(f, n, t, r.r_f as usize, r.r_p as usize)
}

/// The proposal's table: BLS12-381 Fr, t = 2..=13.
pub fn bls12_381_table() -> (Field, Vec<Generated>) {
    let f = Field::from_hex(crate::BLS12_381_R_HEX);
    let v = (MIN_T..=MAX_T).map(|t| generate_like_reference_script(&f, 255, t)).collect();
    (f, v)
}

pub fn encode(table: &[&Params]) -> String {
    let mut out = String::new();
    for p in table {
        writeln!(out, "T {} {} {}", p.t, p.r_f, p.r_p).unwrap();
        for x in &p.round_constants {
            writeln!(out, "{}", big_to_hex64(x)).unwrap();
        }
        for row in &p.mds {
            for x in row {
                writeln!(out, "{}", big_to_hex64(x)).unwrap();
            }
        }
    }
    out
}

pub fn decode(txt: &str) -> Vec<Params> {
    let mut lines = txt.lines();
    let mut out = vec![];
    while let Some(h) = lines.next() {
        let f: Vec<&str> = h.split(' ').collect();
        assert_eq!(f[0], "T", "bad header {h:?}");
        let (t, r_f, r_p): (usize, usize, usize) = (f[1].parse().unwrap(), f[2].parse().unwrap(), f[3].parse().unwrap());
        let mut take = |n: usize| -> Vec<_> {
            (0..n)
                .map(|_| {
                    let l = lines.next().expect("truncated table");
                    assert_eq!(l.len(), 64);
                    hex_to_big(l)
                })
                .collect()
        };
        let round_constants = take((r_f + r_p) * t);
        let flat = take(t * t);
        out.push(Params { t, r_f, r_p, round_constants, mds: flat.chunks(t).map(|c| c.to_vec()).collect() });
    }
    out
}

/// Same as `generate_with_rounds` but with explicit Grain seed tags for the field (2 bits) and the
/// S-box (4 bits). The reference script is invoked with `1 0` (GF(p), x^alpha); some third-party
/// parameter sets were seeded with S-box tag 1, which this function can reproduce for comparison.
/// `check_matrix = false` returns the first Cauchy sample without running the three algorithms.
pub fn generate_with_seed(f: &Field, field_tag: u64, sbox_tag: u64, n: u64, t: usize, r_f: usize, r_p: usize) -> Generated {
    let mut g = Grain::new(field_tag, sbox_tag, n, t as u64, r_f as u64, r_p as u64);
    let round_constants = generate_constants(&mut g, f, n, t as u64, r_f as u64, r_p as u64);
    let matrix = generate_matrix(&mut g, f, n, t);
    Generated { params: Params { t, r_f, r_p, round_constants, mds: matrix.sample.m.clone() }, grain_bits: g.bits_out, matrix }
}
