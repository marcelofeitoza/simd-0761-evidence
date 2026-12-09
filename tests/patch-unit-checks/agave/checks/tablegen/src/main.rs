//! Writes `poseidon/src/bls12381_x5.rs` of the patch, byte for byte, from scratch: round numbers,
//! Grain LFSR round constants and Cauchy MDS matrices come from `paramgen` (the Rust port of
//! `generate_params_poseidon.sage`), which also runs the reference script's three MDS checks.
//!
//! The file has the shape of light-poseidon's generated `parameters/bn254_x5.rs`, which BN254 uses: one function
//! that returns the `PoseidonParameters` of a width. One line per round (t constants) and one per matrix row
//! (t values). HEAD and TAIL are everything in it that is not data. It stays below 500,000 bytes, because GitHub
//! does not show a larger file in a pull request.
//!
//!   tablegen <out.rs>
use paramgen::table;

const HEAD: &str = r#"// Generated. Poseidon parameters over the BLS12-381 scalar field: round constants (one line per
// round) and MDS matrix (one line per row) of https://extgit.iaik.tugraz.at/krypto/hadeshash,
// `sage generate_params_poseidon.sage 1 0 255 <width> 5 128 0x73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001`.
#![allow(unexpected_cfgs)] // in `derive(MontConfig)`

use ark_ff::{Fp256, MontBackend, MontConfig, MontFp as F};

#[derive(MontConfig)]
#[modulus = "52435875175126190479447740508185965837690552500527637822603658699938581184513"]
#[generator = "7"]
pub struct FrConfig;
type Fr = Fp256<MontBackend<FrConfig, 4>>;

#[rustfmt::skip]
pub fn parameters(inputs: usize) -> Result<light_poseidon::PoseidonParameters<Fr>, crate::PoseidonSyscallError> {
match inputs {
"#;
const TAIL: &str = "\
_ => Err(crate::PoseidonSyscallError::InvalidWidthCircom),
}
}
";

fn main() {
    let out = std::env::args().nth(1).expect("usage: tablegen <out.rs>");
    let (_, widths) = table::bls12_381_table();
    let mut text = HEAD.to_string();
    let mut values = 0;
    for (g, t) in widths.iter().zip(2usize..) {
        let p = &g.params;
        assert_eq!((p.t, p.r_f, p.r_p), (t, 8, if t < 6 { 56 } else { 57 }));
        assert_eq!(p.round_constants.len(), (p.r_f + p.r_p) * t);
        text += &format!("{} => {{ const ARK: &[Fr] = &[\n", t - 1);
        for round in p.round_constants.chunks(t) {
            let round: Vec<_> = round.iter().map(|x| format!("F!(\"0x{x:064x}\")")).collect();
            text += &format!("{},\n", round.join(", "));
            values += round.len();
        }
        text += "]; const MDS: &[Fr] = &[\n";
        for row in &p.mds {
            let row: Vec<_> = row.iter().map(|x| format!("F!(\"0x{x:064x}\")")).collect();
            text += &format!("{},\n", row.join(", "));
            values += row.len();
        }
        let rows = format!("MDS.chunks({t}).map(Vec::from).collect()");
        text += &format!("]; Ok(light_poseidon::PoseidonParameters::new(ARK.to_vec(), {rows}, {}, {}, {t}, 5)) }}\n", p.r_f, p.r_p);
    }
    text += TAIL;
    assert_eq!(values, 6654);
    assert!(text.len() + text.lines().count() < 500_000);
    std::fs::write(&out, &text).unwrap();
    println!("wrote {out}: {} bytes, {} lines, {values} field elements", text.len(), text.lines().count());
}
