//! fdparams: Rust port of Firedancer's src/ballet/bn254/generate_poseidon.py,
//! parameterized by field, with the controls on its output.
//!
//!   fdparams <FD_ROOT> [--out <DIR>]
//!
//! FD_ROOT is a Firedancer tree (the public repository at commit
//! 63597192773461e98a1aef91fcf36f6db828b91a, patched or not). It is only read.
//! With --out, the generated table of the patch is written to DIR:
//!   fd_poseidon_bls12_381_params.c        the BLS12-381 table, the text that
//!                                         `python3 generate_poseidon.py fd_poseidon_bls12_381_params.c`
//!                                         must write with the patched script
//! The log goes to standard output. It holds no timing and no absolute path.

mod check;
mod port;
mod vectors;

use ark_ff::PrimeField;
use num_bigint::BigUint;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Copy of assets/simd-0761/bls12381_x5_params.txt.
const BLS_PARAMS_TXT: &str = include_str!("../../vendor/solana-poseidon/src/bls12381_x5_params.txt");
const BLS_PARAMS_TXT_SHA256: &str = "1b3deaa99f1af1485535bf80b63b09fead229b2bc4db19e1b92a7b9a4ee9f4bf";
/// An earlier copy of the vector file (see ../../../README.md).
const TEST_VECTORS_JSON: &str = include_str!("../../test-vectors.json");
const TEST_VECTORS_JSON_SHA256: &str = "10467864d46fa1d46e3697018f646854d9c064aca5c88d7365f3156d7ec776f8";

/// Digests of the two Firedancer files at commit 63597192773461e98a1aef91fcf36f6db828b91a.
const FD_COMMIT: &str = "63597192773461e98a1aef91fcf36f6db828b91a";
const FD_PARAMS_C_SHA256: &str = "8d8def0ab6dae1e41c55e02171978975cc9174bc1a240ca8d58c46fc05d03a15";
const FD_GENERATE_PY_SHA256: &str = "eaa6b666107af032a4197a8238ea0c1c358f6da4fe282b7b6d032b1a1d7e5d4c";
/// Digest of generate_poseidon.py with this folder's patch applied (the text
/// port.rs mirrors).
const FD_GENERATE_PY_PATCHED_SHA256: &str = "3423b813f70f5aca6adcbb8d6bd94afd7c8418d559ddd29965cddaf241da7b06";

const TABLE_FILE: &str = "fd_poseidon_bls12_381_params.c";

/// Random states per width in the algebra check, and its seed.
const ALGEBRA_STATES: usize = 1000;
const ALGEBRA_SEED: u64 = 0x5eed_0f_a1_9e_b7a5;

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn yes_no(b: bool) -> &'static str {
    if b {
        "yes"
    } else {
        "NO"
    }
}

/// One width of bls12381_x5_params.txt.
struct TxtWidth {
    width: usize,
    full_rounds: usize,
    partial_rounds: usize,
    ark: Vec<BigUint>,
    /// Row-major.
    mds: Vec<BigUint>,
}

/// Format: per width a line `T <t> <R_F> <R_P>`, then (R_F + R_P) * t round
/// constants, then t * t MDS entries row-major, one 64-digit big-endian hex
/// number per line.
fn parse_params_txt(txt: &str) -> Vec<TxtWidth> {
    let mut lines = txt.lines();
    let mut out = Vec::new();
    while let Some(h) = lines.next() {
        let f: Vec<&str> = h.split(' ').collect();
        assert!(f.len() == 4 && f[0] == "T", "bad header line {h:?}");
        let width: usize = f[1].parse().unwrap();
        let full_rounds: usize = f[2].parse().unwrap();
        let partial_rounds: usize = f[3].parse().unwrap();
        let mut take = |n: usize| -> Vec<BigUint> {
            (0..n)
                .map(|_| {
                    let l = lines.next().expect("truncated table");
                    assert_eq!(l.len(), 64, "not 64 hex digits");
                    BigUint::parse_bytes(l.as_bytes(), 16).expect("hex")
                })
                .collect()
        };
        let ark = take((full_rounds + partial_rounds) * width);
        let mds = take(width * width);
        out.push(TxtWidth { width, full_rounds, partial_rounds, ark, mds });
    }
    out
}

fn to_field<F: PrimeField>(x: &BigUint) -> F {
    let modulus: BigUint = F::MODULUS.into();
    assert!(x < &modulus);
    F::from(x.clone())
}

fn print_algebra(label: &str, source: &str, r: &check::AlgebraResult, pass: &mut bool) {
    println!(
        "[algebra] {label}: base arrays of the table (ark, mds, all widths) against {source}: compared {}, equal {}",
        r.base_compared, r.base_equal
    );
    println!(
        "[algebra] {label}: textbook permutation on {source} against the optimized permutation on the table, widths 2..13, {} random states per width: permutations compared {}, equal {} ({} field elements compared)",
        ALGEBRA_STATES, r.permutations, r.permutations_equal, r.elements_compared
    );
    println!(
        "[algebra] {label}: negative control, width 2, one sparse_mds_row constant changed by 1: difference detected: {}",
        yes_no(r.negative_control_detected)
    );
    if r.base_compared != r.base_equal || r.permutations != r.permutations_equal || !r.negative_control_detected {
        *pass = false;
    }
}

fn compare_in_tree(root: &Path, file: &str, generated: &str, pass: &mut bool) {
    let rel = format!("src/ballet/bn254/{file}");
    match std::fs::read(root.join(&rel)) {
        Ok(bytes) => {
            let same = bytes == generated.as_bytes();
            println!(
                "[tree] {rel} in FD_ROOT: present, sha256 {}, byte-identical to the file generated in this run: {}",
                sha256_hex(&bytes),
                yes_no(same)
            );
            if !same {
                *pass = false;
            }
        }
        Err(_) => println!("[tree] {rel} in FD_ROOT: absent (this tree does not have the patch)"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut root: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--out" {
            i += 1;
            out_dir = Some(PathBuf::from(args.get(i).expect("--out needs a folder")));
        } else if root.is_none() {
            root = Some(PathBuf::from(&args[i]));
        } else {
            eprintln!("usage: fdparams <FD_ROOT> [--out <DIR>]");
            std::process::exit(2);
        }
        i += 1;
    }
    let root = root.unwrap_or_else(|| {
        eprintln!("usage: fdparams <FD_ROOT> [--out <DIR>]");
        std::process::exit(2);
    });

    let mut pass = true;
    println!("fdparams: Rust port of Firedancer src/ballet/bn254/generate_poseidon.py, parameterized by field");
    println!("[input] Firedancer commit the digests below refer to: {FD_COMMIT}");

    // --- inputs ---------------------------------------------------------
    let txt_sha = sha256_hex(BLS_PARAMS_TXT.as_bytes());
    println!(
        "[input] vendor/solana-poseidon/src/bls12381_x5_params.txt sha256 {txt_sha}, expected {BLS_PARAMS_TXT_SHA256}: {}",
        yes_no(txt_sha == BLS_PARAMS_TXT_SHA256)
    );
    let json_sha = sha256_hex(TEST_VECTORS_JSON.as_bytes());
    println!(
        "[input] test-vectors.json sha256 {json_sha}, expected {TEST_VECTORS_JSON_SHA256}: {}",
        yes_no(json_sha == TEST_VECTORS_JSON_SHA256)
    );
    if txt_sha != BLS_PARAMS_TXT_SHA256 || json_sha != TEST_VECTORS_JSON_SHA256 {
        println!("RESULT: FAIL (an input file does not have the expected digest)");
        std::process::exit(1);
    }
    let py = std::fs::read(root.join("src/ballet/bn254/generate_poseidon.py")).expect("FD_ROOT/src/ballet/bn254/generate_poseidon.py");
    let py_sha = sha256_hex(&py);
    println!(
        "[input] FD_ROOT src/ballet/bn254/generate_poseidon.py (the script that was ported, read, never run) sha256 {py_sha}: {}",
        if py_sha == FD_GENERATE_PY_PATCHED_SHA256 {
            "the script with this folder's patch"
        } else if py_sha == FD_GENERATE_PY_SHA256 {
            "the script at the commit, without the patch"
        } else {
            "NEITHER the script at the commit NOR the patched script"
        }
    );
    if py_sha != FD_GENERATE_PY_SHA256 && py_sha != FD_GENERATE_PY_PATCHED_SHA256 {
        pass = false;
    }

    // --- control: BN254, byte for byte ------------------------------------
    let bn = port::render(&port::BN254);
    let fd_file = std::fs::read(root.join("src/ballet/bn254/fd_poseidon_params.c")).expect("FD_ROOT/src/ballet/bn254/fd_poseidon_params.c");
    let fd_sha = sha256_hex(&fd_file);
    let bn_sha = sha256_hex(bn.text.as_bytes());
    println!(
        "[control] BN254, partial rounds for widths 2..13 = {:?} (the script's own table)",
        port::BN254.partial_rounds
    );
    println!(
        "[control] BN254 port output:                                   sha256 {bn_sha}, {} bytes, {} lines",
        bn.text.len(),
        bn.text.lines().count()
    );
    println!(
        "[control] BN254 FD_ROOT src/ballet/bn254/fd_poseidon_params.c: sha256 {fd_sha}, {} bytes, {} lines",
        fd_file.len(),
        String::from_utf8_lossy(&fd_file).lines().count()
    );
    println!(
        "[control] BN254 FD_ROOT file has the digest of the file at the commit ({FD_PARAMS_C_SHA256}): {}",
        yes_no(fd_sha == FD_PARAMS_C_SHA256)
    );
    let identical = bn.text.as_bytes() == fd_file.as_slice();
    println!("[control] BN254 port output is byte-identical to Firedancer's file: {}", yes_no(identical));
    if !identical || fd_sha != FD_PARAMS_C_SHA256 {
        pass = false;
        if let Some((no, (a, b))) = bn
            .text
            .lines()
            .zip(String::from_utf8_lossy(&fd_file).lines())
            .enumerate()
            .find(|(_, (a, b))| a != b)
        {
            println!("[control] first differing line {}: port {:?}, file {:?}", no + 1, a, b);
        }
    }

    // --- the BLS12-381 table ------------------------------------------------
    let bls = port::render(&port::BLS12_381);
    println!(
        "[table] BLS12-381, modulus 0x{}, field bits {}, partial rounds for widths 2..13 = {:?}",
        port::BLS12_381.modulus_hex,
        port::BLS12_381.field_bits,
        port::BLS12_381.partial_rounds
    );
    println!(
        "[table] BLS12-381 port output ({TABLE_FILE}), what `python3 generate_poseidon.py {TABLE_FILE}` must write with the patched script: sha256 {}, {} bytes, {} lines",
        sha256_hex(bls.text.as_bytes()),
        bls.text.len(),
        bls.text.lines().count()
    );
    let with_ark = port::render(&port::BLS12_381_WITH_ARK);
    println!(
        "[table] for comparison only, the same table if the fd_poseidon_ark_w arrays were kept (not an output of the script): sha256 {}, {} bytes, {} lines",
        sha256_hex(with_ark.text.as_bytes()),
        with_ark.text.len(),
        with_ark.text.lines().count()
    );
    // The script output must be the text with the arrays, minus exactly the
    // lines of the 12 ark arrays and the one comment line about them.
    let mut kept = String::new();
    let mut skipping = false;
    for line in with_ark.text.lines() {
        if line.starts_with("static const fd_bn254_scalar_t fd_poseidon_ark_") && !line.contains("ark_start") && !line.contains("ark_partial") && !line.contains("ark_end") {
            skipping = true;
        }
        if !skipping && line != "   fd_poseidon_ark_w is a vector of w x number of rounds." {
            kept.push_str(line);
            kept.push('\n');
        }
        if skipping && line.is_empty() {
            skipping = false;
        }
    }
    println!(
        "[table] the script output equals that text without the 12 fd_poseidon_ark_<width> arrays and the comment line about them: {}",
        yes_no(kept == bls.text)
    );
    if kept != bls.text {
        pass = false;
    }

    // --- base constants against the Agave-side prototype's table ------------
    let txt = parse_params_txt(BLS_PARAMS_TXT);
    let (mut compared, mut equal) = (0usize, 0usize);
    let mut widths_ok = txt.len() == bls.base.len();
    for (t, b) in txt.iter().zip(&bls.base) {
        let rounds_equal = t.width == b.width && t.full_rounds == port::FULL_ROUNDS && t.partial_rounds == b.partial_rounds;
        let flat_mds: Vec<&BigUint> = b.mds.iter().flatten().collect();
        let ark_eq = t.ark.len() == b.ark.len() && t.ark.iter().zip(&b.ark).all(|(x, y)| x == y);
        let ark_cnt_eq = t.ark.iter().zip(&b.ark).filter(|(x, y)| x == y).count();
        let mds_cnt_eq = t.mds.iter().zip(&flat_mds).filter(|(x, y)| x == *y).count();
        let mds_eq = t.mds.len() == flat_mds.len() && mds_cnt_eq == t.mds.len();
        println!(
            "[base] BLS12-381 width {:>2}: round numbers (8, {}) equal: {}; round constants compared {}, equal {}; MDS entries compared {}, equal {}",
            b.width,
            b.partial_rounds,
            yes_no(rounds_equal),
            t.ark.len().max(b.ark.len()),
            ark_cnt_eq,
            t.mds.len().max(flat_mds.len()),
            mds_cnt_eq
        );
        compared += t.ark.len().max(b.ark.len()) + t.mds.len().max(flat_mds.len());
        equal += ark_cnt_eq + mds_cnt_eq;
        if !(rounds_equal && ark_eq && mds_eq) {
            widths_ok = false;
        }
    }
    println!(
        "[base] BLS12-381 base constants generated by the port (before the optimized transformation) against bls12381_x5_params.txt, widths 2..13: compared {compared}, equal {equal}, widths {}",
        txt.len()
    );
    if !widths_ok || compared != equal || txt.len() != 12 {
        pass = false;
    }

    // --- algebra, independent of the port -----------------------------------
    // BN254: Firedancer's own file against light-poseidon's constants.
    let fd_text = String::from_utf8(fd_file.clone()).expect("utf8");
    match check::parse_table(&fd_text, port::BN254.c_type) {
        Ok(arrays) => {
            let mut tables = Vec::new();
            let mut independent = Vec::new();
            for (idx, &rp) in port::BN254.partial_rounds.iter().enumerate() {
                let w = port::MIN_WIDTH + idx;
                tables.push(check::width_table::<ark_bn254::Fr>(&arrays, port::BN254.sym_prefix, w, rp).expect("BN254 table"));
                let lp = light_poseidon::parameters::bn254_x5::get_poseidon_parameters::<ark_bn254::Fr>(w as u8).expect("light-poseidon parameters");
                assert_eq!(lp.width, w);
                assert_eq!(lp.full_rounds, port::FULL_ROUNDS);
                assert_eq!(lp.partial_rounds, rp, "light-poseidon partial rounds differ at width {w}");
                independent.push(check::Independent {
                    width: w,
                    partial_rounds: rp,
                    ark: lp.ark.clone(),
                    mds: lp.mds.iter().flatten().cloned().collect(),
                });
            }
            let r = check::algebra_check(&tables, &independent, ALGEBRA_STATES, ALGEBRA_SEED);
            print_algebra("BN254 (Firedancer's fd_poseidon_params.c)", "light-poseidon 0.4.1 bn254_x5 constants", &r, &mut pass);
        }
        Err(e) => {
            println!("[algebra] BN254: cannot parse Firedancer's file: {e}");
            pass = false;
        }
    }
    // BLS12-381: the port's output against the Agave-side prototype's constants.
    match check::parse_table(&bls.text, port::BLS12_381.c_type) {
        Ok(arrays) => {
            let mut tables = Vec::new();
            let mut independent = Vec::new();
            for t in &txt {
                tables.push(
                    check::width_table::<ark_bls12_381::Fr>(&arrays, port::BLS12_381.sym_prefix, t.width, t.partial_rounds).expect("BLS12-381 table"),
                );
                independent.push(check::Independent {
                    width: t.width,
                    partial_rounds: t.partial_rounds,
                    ark: t.ark.iter().map(to_field::<ark_bls12_381::Fr>).collect(),
                    mds: t.mds.iter().map(to_field::<ark_bls12_381::Fr>).collect(),
                });
            }
            let r = check::algebra_check(&tables, &independent, ALGEBRA_STATES, ALGEBRA_SEED);
            print_algebra("BLS12-381 (the port's table)", "bls12381_x5_params.txt constants", &r, &mut pass);
        }
        Err(e) => {
            println!("[algebra] BLS12-381: cannot parse the port's output: {e}");
            pass = false;
        }
    }

    // --- unit test vectors ----------------------------------------------------
    let vecs = vectors::parse(TEST_VECTORS_JSON).expect("test-vectors.json");
    let n_be = vecs.iter().filter(|v| v.big_endian).count();
    println!(
        "[vectors] test-vectors.json: {} vectors ({} big endian, {} little endian); the patch has no generated vectors file",
        vecs.len(),
        n_be,
        vecs.len() - n_be
    );
    if vecs.len() != 96 || n_be != 48 {
        pass = false;
    }

    // --- the file in the tree, and writing -------------------------------------
    compare_in_tree(&root, TABLE_FILE, &bls.text, &mut pass);
    if let Some(dir) = out_dir {
        std::fs::write(dir.join(TABLE_FILE), &bls.text).expect("write table");
        println!("[write] wrote {TABLE_FILE} to the folder given with --out");
    }

    if pass {
        println!("RESULT: PASS");
    } else {
        println!("RESULT: FAIL");
        std::process::exit(1);
    }
}
