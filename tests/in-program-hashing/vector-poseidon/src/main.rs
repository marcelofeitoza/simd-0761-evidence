//! Measures the proposal's two-input hash written with the vector instructions that pull request 714
//! of the SIMD repository proposes, on the public prototypes of its authors. Prints one report.
//!
//! `vm.rs` has `run_gate` (the prototype's own `enable_vector_ops` switch). This file builds the
//! targets in one function and ends with two controls that must fail: the vector instructions
//! switched off, and a program built from one round constant changed by 1 (round 2, element 1).
//! The exit status is 0 only if every measurement check passes and both controls fail.
//!
//! usage: vector-poseidon CONSTANTS_FILE TEST_VECTORS_FILE
//! A compute unit is counted by the prototype's own interpreter (one per instruction, vector or not),
//! so the figures do not depend on the machine. Nothing is timed.
mod asm;
mod field;
mod now;
mod vm;
mod wide;
use field::*;
use num_bigint::BigUint;
use sha2::{Digest, Sha256};

const BUDGET: u64 = 1_400_000;
/// CU of the test payment without its 32 hashes: 142,207 - 32 * 786 (proposal, "Motivation")
const REST_OF_PAYMENT: u64 = 117_055;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn rnd(seed: u64, f: &Field) -> F {
    let mut x = seed.wrapping_mul(0x9E3779B97F4A7C15) | 1;
    let mut v = F::from(0u32);
    for _ in 0..5 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v = (v << 64) + x;
    }
    v % &f.r
}

type RunFn = fn(&[u64], &mut [u8], u64, u64, u64, bool) -> Result<u64, String>;

struct Target {
    name: &'static str,
    run: RunFn,
    write: Box<dyn Fn(&mut [u8], usize, &F)>,
    read: Box<dyn Fn(&[u8], usize) -> F>,
    code: Vec<u64>,
    mem: Vec<u8>,
    in1: usize,
    in2: usize,
    report: String,
}

impl Target {
    /// hashes h = H(h, b) `n` times in one call, returns (CU, h)
    fn chain_gate(&self, f: &Field, p: &Params, a: &F, b: &F, n: u64, budget: u64, gate: bool) -> Result<(u64, F), String> {
        let mut mem = self.mem.clone();
        (self.write)(&mut mem, self.in1, &f.add(a, &p.rc[0][1]));
        (self.write)(&mut mem, self.in2, &f.add(b, &p.rc[0][2]));
        let cu = (self.run)(&self.code, &mut mem, 32768, n, budget, gate)?;
        Ok((cu, f.sub(&(self.read)(&mem, self.in1), &p.rc[0][1])))
    }
    fn chain(&self, f: &Field, p: &Params, a: &F, b: &F, n: u64, budget: u64) -> Result<(u64, F), String> {
        self.chain_gate(f, p, a, b, n, budget, true)
    }
}

/// the three programs, generated from a schedule
fn make_targets(f: &Field, sch: &Schedule) -> Vec<Target> {
    let n = now::generate(f, sch, true);
    let w = wide::generate(f, sch, 30);
    let w16 = wide::generate(f, sch, 16);
    let (ff, ff2, ff3, ff4, ff5) = (f.clone(), f.clone(), f.clone(), f.clone(), f.clone());
    vec![
        Target {
            name: "36 operations (pull request 714 since 2026-12-02, temporalxyz/sbpf 6a73ef1)",
            run: vm::now::run_gate,
            write: Box::new(now::write_digits),
            read: Box::new(move |m, at| now::read_digits(m, at) % &ff.r),
            code: n.code,
            mem: n.mem,
            in1: n.in1,
            in2: n.in2,
            report: n.report,
        },
        Target {
            name: "wide first draft with 52-bit multiply-add (temporalxyz/sbpf 13149d0)",
            run: vm::wide::run_gate,
            write: Box::new(move |m, at, x| wide::write(m, at, x, &ff2)),
            read: Box::new(move |m, at| wide::read(m, at, &ff4)),
            code: w.code,
            mem: w.mem,
            in1: w.in1,
            in2: w.in2,
            report: w.report,
        },
        Target {
            name: "the same with 16 registers, as the text of pull request 714 said on 2026-11-02 (same prototype)",
            run: vm::wide::run_gate,
            write: Box::new(move |m, at, x| wide::write(m, at, x, &ff3)),
            read: Box::new(move |m, at| wide::read(m, at, &ff5)),
            code: w16.code,
            mem: w16.mem,
            in1: w16.in1,
            in2: w16.in2,
            report: w16.report,
        },
    ]
}

fn main() {
    let mut args = std::env::args().skip(1);
    let params_path = args.next().expect("usage: vector-poseidon CONSTANTS_FILE TEST_VECTORS_FILE");
    let vectors_path = args.next().expect("usage: vector-poseidon CONSTANTS_FILE TEST_VECTORS_FILE");
    let text = std::fs::read(&params_path).unwrap();
    let vectors = std::fs::read(&vectors_path).unwrap();
    println!("constants file {params_path} sha256 {}", hex(&Sha256::digest(&text)));
    println!("test vectors   {vectors_path} sha256 {}", hex(&Sha256::digest(&vectors)));
    let f = Field::new();
    let p = read_params(std::str::from_utf8(&text).unwrap());
    let sch = schedule(&f, &p);

    // the known answers with two inputs, big-endian (the little-endian ones are the same numbers)
    let json: serde_json::Value = serde_json::from_slice(&vectors).unwrap();
    let mut known = vec![];
    for v in json["vectors"].as_array().unwrap() {
        if v["n_inputs"] == 2 && v["endianness"] == "big" {
            let h = |s: &serde_json::Value| BigUint::parse_bytes(s.as_str().unwrap().as_bytes(), 16).unwrap();
            known.push((h(&v["inputs"][0]), h(&v["inputs"][1]), h(&v["output"]), v["label"].as_str().unwrap().to_string()));
        }
    }
    assert_eq!(known.len(), 4);
    for (a, b, out, _) in &known {
        assert_eq!(&textbook(&f, &p, a, b), out, "the textbook hash disagrees with the vector file");
        assert_eq!(&by_schedule(&f, &p, &sch, a, b), out, "the schedule disagrees with the vector file");
    }
    println!("host: the textbook hash and the rewritten schedule give the 4 two-input answers of the vector file");

    let targets = make_targets(&f, &sch);
    for t in &targets {
        println!();
        println!("== {}", t.name);
        println!("program: {} instruction words; {}", t.code.len(), t.report);
        // the answers of the vector file
        for (a, b, out, label) in &known {
            let (cu, h) = t.chain(&f, &p, a, b, 1, BUDGET).unwrap();
            assert_eq!(&h, out, "{}: {label}", t.name);
            println!("vector file, {label}: {h:064x} as expected, {cu} CU");
        }
        // random inputs and the edges
        let mut cus = std::collections::BTreeSet::new();
        let cases = 300u64;
        for i in 0..cases {
            let (a, b) = match i {
                0 => (f.r.clone() - 1u32, f.r.clone() - 1u32),
                1 => (F::from(0u32), f.r.clone() - 1u32),
                _ => (rnd(2 * i, &f), rnd(2 * i + 1, &f)),
            };
            let (cu, h) = t.chain(&f, &p, &a, &b, 1, BUDGET).unwrap();
            assert_eq!(h, textbook(&f, &p, &a, &b), "{} case {i}", t.name);
            cus.insert(cu);
        }
        println!("{cases} more input pairs (r-1 and r-1, 0 and r-1, then pseudo-random): all equal the textbook hash; CU per call {cus:?}");
        // a chain of 32 hashes in one call, as in the depth-32 tree
        let (a, b) = (rnd(7777, &f), rnd(8888, &f));
        let mut h = a.clone();
        for _ in 0..32 {
            h = textbook(&f, &p, &h, &b);
        }
        let (cu1, _) = t.chain(&f, &p, &a, &b, 1, u64::MAX / 2).unwrap();
        let (cu32, got) = t.chain(&f, &p, &a, &b, 32, u64::MAX / 2).unwrap();
        assert_eq!(got, h, "{}: chain of 32", t.name);
        let per = (cu32 - cu1) / 31;
        let fixed = cu1 - per;
        println!("32 chained hashes in one call: {cu32} CU, result equals the textbook chain");
        println!("per hash {per} CU, once per call {fixed} CU (registers loaded, loop)");
        // how many fit under the limit of one transaction
        let mut fit = 0;
        for k in 1..=80u64 {
            match t.chain(&f, &p, &a, &b, k, BUDGET) {
                Ok(_) => fit = k,
                Err(_) => break,
            }
        }
        println!("most chained hashes that ran under {BUDGET} CU: {fit} (the next one was refused by the meter)");
        let pay = REST_OF_PAYMENT + cu32;
        println!(
            "the test payment (proof check and other work {REST_OF_PAYMENT} CU, plus these 32 hashes): {pay} CU, {:.2} times the limit of one transaction; with the proposal: 142,207",
            pay as f64 / BUDGET as f64
        );
    }

    // ---- controls: each must fail, or the run above means nothing ----
    println!();
    println!("== controls (each must fail)");
    let mut controls_fail = true;
    // 1. the gate closed: the prototype's own switch for vector instructions off
    for t in &targets {
        let (a, b, _, _) = &known[0];
        match t.chain_gate(&f, &p, a, b, 1, BUDGET, false) {
            Ok((cu, h)) => {
                controls_fail = false;
                println!("CONTROL DID NOT FAIL: vector instructions off, {}: ran, {cu} CU, {h:064x}", t.name);
            }
            Err(e) => println!("vector instructions off, {}: refused as required: {}", t.name, e.chars().take(120).collect::<String>()),
        }
    }
    // 2. one wrong digit: the programs built from round constant (round 2, element 1) + 1; the inputs are
    //    still prepared with the true constants, and the answers are those of the vector file
    let mut pm = read_params(std::str::from_utf8(&text).unwrap());
    pm.rc[2][1] = f.add(&pm.rc[2][1], &F::from(1u32));
    let schm = schedule(&f, &pm);
    for t in &make_targets(&f, &schm) {
        let mut right = 0;
        for (a, b, out, _) in &known {
            if let Ok((_, h)) = t.chain(&f, &p, a, b, 1, BUDGET) {
                right += (&h == out) as usize;
            }
        }
        let fails = right == 0;
        controls_fail &= fails;
        println!(
            "round constant (2, 1) + 1, {}: {right} of 4 vector answers {}",
            t.name,
            if fails { "(fails as required)" } else { "CONTROL DID NOT FAIL" }
        );
    }
    println!("{}", if controls_fail { "ALL CONTROLS FAIL AS REQUIRED" } else { "SOME CONTROL DID NOT FAIL" });
    std::process::exit(if controls_fail { 0 } else { 1 });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn units() {
        let f = Field::new();
        for what in 0..5u8 {
            if what == 3 || what == 4 {
                continue;
            }
            let (code, mem0, at) = now::unit(&f, what);
            for n in 0..20u64 {
                let (a, b) = match n {
                    0 => (f.r.clone() - 1u32, f.r.clone() - 1u32),
                    1 => (F::from(0u32), F::from(0u32)),
                    _ => (rnd(n, &f), rnd(n + 100, &f)),
                };
                let mut mem = mem0.clone();
                now::write_digits(&mut mem, at[0], &a);
                now::write_digits(&mut mem, at[1], &b);
                let cu = vm::now::run(&code, &mut mem, 32768, 0, 10_000_000).unwrap();
                let (got, want) = match what {
                    1 => (now::read_u(&mem, at[2]) % &f.r, f.pow5(&a)),
                    _ => (now::read_digits(&mem, at[2]) % &f.r, f.mul(&a, &b)),
                };
                assert_eq!(got, want, "unit {what} case {n} ({cu} CU)");
            }
        }
    }
}
