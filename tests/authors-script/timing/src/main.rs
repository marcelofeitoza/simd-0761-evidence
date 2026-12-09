//! Time per hash: the proposal's partial rounds against two alternatives.
//!   t = 3 (2 inputs):   56 (proposal)  against 57 (the authors' published file, the Solana Foundation example)
//!   t = 11, 12, 13:     57 (proposal)  against 66, 60, 65 (Bn254X5's numbers, the same rule rounded up to a multiple of t)
//! Every hash goes through the code path of the patched solana-poseidon: the parameters are built from the constant table on
//! every call and light-poseidon 0.4.1 hashes. Every hash has new inputs (1,024 sets in turn), as in
//! an earlier benchmark. Columns, interleaved sample by sample:
//!   proposal      this program's path with the proposal's block
//!   alternative   the same path with the alternative block (its own Grain constants and matrix)
//!   again         the proposal's block loaded a second time: the noise of this measurement
//!   patched       the patched solana-poseidon crate itself (hashv, Bls12381X5): shows that this path is the syscall's path
//! Before any timing, the program checks itself and stops on any failure.
#![allow(unexpected_cfgs)] // in derive(MontConfig), as in the patched crate
use ark_ff::{BigInteger, Fp256, MontBackend, MontConfig, PrimeField};
use light_poseidon::{Poseidon, PoseidonBytesHasher, PoseidonParameters};
use std::{hint::black_box, process::exit, time::Instant};

#[derive(MontConfig)]
#[modulus = "52435875175126190479447740508185965837690552500527637822603658699938581184513"]
#[generator = "7"]
pub struct FrConfig;
type Fr = Fp256<MontBackend<FrConfig, 4>>;

struct Block {
    name: String,
    t: usize,
    rf: usize,
    rp: usize,
    ark: Vec<Fr>,
    mds: Vec<Fr>,
}

fn hex32(s: &str) -> [u8; 32] {
    assert_eq!(s.len(), 64, "not 64 hex digits: {s}");
    std::array::from_fn(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).expect("hex"))
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// A block file: "T t RF RP", then (RF+RP)*t round constants and t*t matrix entries, one hex number per line (the proposal's format).
fn load(dir: &str, name: &str) -> Block {
    let path = format!("{dir}/{name}.txt");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut lines = text.lines();
    let head: Vec<usize> = lines.next().unwrap().split_whitespace().skip(1).map(|x| x.parse().unwrap()).collect();
    let (t, rf, rp) = (head[0], head[1], head[2]);
    let nums: Vec<Fr> = lines
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let b = hex32(l.trim());
            let f = Fr::from_be_bytes_mod_order(&b);
            assert_eq!(f.into_bigint().to_bytes_be(), b.to_vec(), "{path}: a number is not below r");
            f
        })
        .collect();
    let n_ark = (rf + rp) * t;
    assert_eq!(nums.len(), n_ark + t * t, "{path}: {} numbers, expected {}", nums.len(), n_ark + t * t);
    Block { name: name.into(), t, rf, rp, ark: nums[..n_ark].to_vec(), mds: nums[n_ark..].to_vec() }
}

// What the patched crate does on every call (bls12381_x5::parameters, then Poseidon::new and hash_bytes_be).
fn hash_rp(b: &Block, rp: usize, inputs: &[&[u8]]) -> [u8; 32] {
    let params = PoseidonParameters::new(b.ark.to_vec(), b.mds.chunks(b.t).map(Vec::from).collect(), b.rf, rp, b.t, 5);
    Poseidon::new(params).hash_bytes_be(inputs).unwrap()
}
fn hash(b: &Block, inputs: &[&[u8]]) -> [u8; 32] {
    hash_rp(b, b.rp, inputs)
}
fn patched(inputs: &[&[u8]]) -> [u8; 32] {
    patched::hashv(patched::Parameters::Bls12381X5, patched::Endianness::BigEndian, inputs).unwrap().to_bytes()
}

// SplitMix64. The first byte keeps every input below r.
fn random(state: &mut u64) -> [u8; 32] {
    let mut b = [0u8; 32];
    for c in b.chunks_mut(8) {
        *state = state.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = *state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        c.copy_from_slice(&(z ^ (z >> 31)).to_be_bytes());
    }
    b[0] &= 0x1f;
    b
}
fn sets(n: usize, count: usize, seed: u64) -> Vec<Vec<[u8; 32]>> {
    let mut s = seed;
    (0..count).map(|_| (0..n).map(|_| random(&mut s)).collect()).collect()
}

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| "blocks".into());
    let mut failed = 0;
    let mut check = |ok: bool, what: String| {
        println!("{} {what}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            failed += 1;
        }
    };
    let pairs = [("t3_rp56", "t3_rp57"), ("t11_rp57", "t11_rp66"), ("t12_rp57", "t12_rp60"), ("t13_rp57", "t13_rp65")];
    let blocks: Vec<(Block, Block, Block)> =
        pairs.iter().map(|(p, a)| (load(&dir, p), load(&dir, a), load(&dir, p))).collect();

    println!("== checks (the program stops if one fails)");
    let one = hex32("0000000000000000000000000000000000000000000000000000000000000001");
    let two = hex32("0000000000000000000000000000000000000000000000000000000000000002");
    let (p3, a3, _) = &blocks[0];
    let h = hex(&hash(p3, &[&one, &two]));
    check(h == "3fb8310b0e962b75bffec5f9cfcbf3f965a7b1d2dcac8d95ccb13d434e08e5fa", format!("t=3 RP=56, hash(1, 2) = {h}: the proposal's test vector"));
    let h57 = hex(&hash(a3, &[&one, &two]));
    check(h57 == "28ce19420fc246a05553ad1e8c98f5c9d67166be2c18e9e4cb4b4e317dd2a78a",
        format!("t=3 RP=57 (deprecated generator, 57), hash(1, 2) = {h57}: element 0 of the authors' unchanged poseidonperm_x5_255_3.sage"));
    let hc = hex(&hash_rp(a3, 56, &[&one, &two]));
    check(hc != h && hc != h57, format!("control: the 57 constants run with RP=56 give {hc}, which must equal neither"));
    for (p, a, _) in &blocks {
        let n = p.t - 1;
        let v = sets(n, 256, 1000 + n as u64);
        let same = v.iter().filter(|s| { let r: Vec<&[u8]> = s.iter().map(|b| &b[..]).collect(); hash(p, &r) == patched(&r) }).count();
        check(same == 256, format!("{}: this program's path equals the patched crate on {same} of 256 random input sets", p.name));
        let same_a = v.iter().filter(|s| { let r: Vec<&[u8]> = s.iter().map(|b| &b[..]).collect(); hash(a, &r) == patched(&r) }).count();
        check(same_a == 0, format!("control {}: equal to the patched crate on {same_a} of 256 (must be 0)", a.name));
    }
    if failed > 0 {
        println!("{failed} check(s) failed: no timing");
        exit(1);
    }
    if std::env::args().nth(2).as_deref() == Some("--checks-only") {
        return;
    }

    const SAMPLES: usize = 31;
    println!("\n== ns per hash, median of {SAMPLES} interleaved samples of 2000/inputs hashes over 1,024 new input sets; one core");
    println!("price = (61 n^2 + 542) x 33 ns, the proposal's Compute Cost at 33 ns per compute unit");
    for (p, a, p2) in &blocks {
        let n = p.t - 1;
        let v = sets(n, 1024, n as u64);
        let refs: Vec<Vec<&[u8]>> = v.iter().map(|s| s.iter().map(|b| &b[..]).collect()).collect();
        let run = |k: usize, r: &[&[u8]]| -> [u8; 32] {
            match k {
                0 => hash(p, r),
                1 => hash(a, r),
                2 => hash(p2, r),
                _ => patched(r),
            }
        };
        let hashes = 2000usize.div_ceil(n);
        let mut times = vec![vec![]; 4];
        let mut next = 0usize;
        for sample in 0..=SAMPLES {
            for k in (0..4).map(|k| (k + sample) % 4) {
                let start = Instant::now();
                for i in 0..hashes {
                    black_box(run(k, black_box(&refs[(next + i) % refs.len()])));
                }
                let ns = start.elapsed().as_nanos() as f64 / hashes as f64;
                if sample > 0 {
                    times[k].push(ns);
                }
            }
            next += hashes;
        }
        let m: Vec<f64> = times.iter_mut().map(|t| { t.sort_by(f64::total_cmp); t[SAMPLES / 2] }).collect();
        let price = (61 * n * n + 542) as f64 * 33.0;
        let pct = |x: f64| format!("{:+.1}%", 100.0 * (x / m[0] - 1.0));
        println!(
            "t={:2} n={:2} | proposal RP={}: {:.0} | alternative RP={}: {:.0} ({}) | again: {:.0} ({}) | patched: {:.0} ({}) | price {:.0} | patched/price {:.3} | with the alternative's ratio: {:.3}",
            p.t, n, p.rp, m[0], a.rp, m[1], pct(m[1]), m[2], pct(m[2]), m[3], pct(m[3]), price, m[3] / price, m[3] * (m[1] / m[0]) / price
        );
    }
}
