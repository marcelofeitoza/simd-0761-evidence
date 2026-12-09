//! Checks of the patched `solana-poseidon` (host path), and its speed.
//!
//!   check                 all correctness checks (exit code 1 on any failure)
//!   check timing [iters]  ns per hash for 1 to 12 inputs: BN254 untouched, a second copy of the untouched
//!                         crate (the noise floor), BN254 patched, BLS12-381 patched
//!   check first-call <parameters> <inputs>   first call of the process with these parameters, then the next ones
//!   check kat             value of the known-answer test added to the crate, from the independent implementation
//!   check loop <untouched|control|patched|bls> <inputs> <iterations>   hash in a loop, to count instructions
//!
//! `patched` is ../../patched/solana-poseidon, `untouched` is solana-poseidon 5.0.1 from crates.io, and `control`
//! is ../../orig/solana-poseidon (the same source as `untouched`, compiled a second time). The independent
//! implementation below uses `ark_bls12_381::Fr` and its own permutation, with constants parsed from
//! data/bls12381_x5_params.txt (sha256 1b3deaa9...), not from the table of the patch.
use {
    ark_bls12_381::Fr,
    ark_ff::{BigInt, BigInteger, Field, PrimeField, Zero},
    std::{hint::black_box, time::Instant},
};

const PARAMS_TXT: &str = include_str!("../data/bls12381_x5_params.txt");
const VECTORS_JSON: &str = include_str!("../data/test-vectors.json");
const BLS_R: &str = "73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001";
const BN_R: &str = "30644e72e131a029b85045b68181585d2833e84879b9709143e1f593f0000001";

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ---------------- independent implementation ----------------
struct Width {
    rf: usize,
    rp: usize,
    ark: Vec<Fr>,
    mds: Vec<Vec<Fr>>,
}
fn canonical(be: &[u8]) -> Option<Fr> {
    assert_eq!(be.len(), 32);
    let limbs: [u64; 4] = std::array::from_fn(|i| u64::from_be_bytes(be[24 - 8 * i..32 - 8 * i].try_into().unwrap()));
    Fr::from_bigint(BigInt::new(limbs)) // None when the integer is >= r
}
fn reference_table() -> Vec<Option<Width>> {
    let mut out: Vec<Option<Width>> = (0..14).map(|_| None).collect();
    let mut lines = PARAMS_TXT.lines();
    while let Some(h) = lines.next() {
        let f: Vec<&str> = h.split(' ').collect();
        assert_eq!(f[0], "T");
        let (t, rf, rp): (usize, usize, usize) = (f[1].parse().unwrap(), f[2].parse().unwrap(), f[3].parse().unwrap());
        let mut next = || canonical(&unhex(lines.next().unwrap())).expect("table value below r");
        let ark = (0..(rf + rp) * t).map(|_| next()).collect();
        let mds = (0..t).map(|_| (0..t).map(|_| next()).collect()).collect();
        out[t] = Some(Width { rf, rp, ark, mds });
    }
    out
}
/// Poseidon, state [0, in_1..in_n], x^5, output = state[0]. Errors are reduced to `None`.
fn reference(table: &[Option<Width>], le: bool, vals: &[&[u8]]) -> Option<[u8; 32]> {
    let w = table.get(vals.len() + 1)?.as_ref()?;
    let t = vals.len() + 1;
    let mut state = vec![Fr::zero()];
    for v in vals {
        if v.len() != 32 {
            return None;
        }
        let mut be = v.to_vec();
        if le {
            be.reverse();
        }
        state.push(canonical(&be)?);
    }
    for r in 0..w.rf + w.rp {
        for i in 0..t {
            state[i] += w.ark[r * t + i];
        }
        let full = r < w.rf / 2 || r >= w.rf / 2 + w.rp;
        for x in state.iter_mut().take(if full { t } else { 1 }) {
            *x = x.square().square() * *x;
        }
        state = (0..t).map(|i| (0..t).map(|j| w.mds[i][j] * state[j]).sum()).collect();
    }
    let mut out = state[0].into_bigint().to_bytes_be();
    if le {
        out.reverse();
    }
    Some(out.try_into().unwrap())
}

// ---------------- the two crates behind one signature ----------------
/// Ok(hash) or Err(error code as the crate converts it to u64).
type R = Result<[u8; 32], u64>;
fn patched_hash(params: u64, le: bool, vals: &[&[u8]]) -> R {
    use patched::{hashv, Endianness, Parameters};
    let p = Parameters::try_from(params).map_err(u64::from)?;
    let e = if le { Endianness::LittleEndian } else { Endianness::BigEndian };
    hashv(p, e, vals).map(|h| h.to_bytes()).map_err(u64::from)
}
fn untouched_hash(params: u64, le: bool, vals: &[&[u8]]) -> R {
    use untouched::{hashv, Endianness, Parameters};
    let p = Parameters::try_from(params).map_err(u64::from)?;
    let e = if le { Endianness::LittleEndian } else { Endianness::BigEndian };
    hashv(p, e, vals).map(|h| h.to_bytes()).map_err(u64::from)
}

/// splitmix64
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn bytes(&mut self) -> [u8; 32] {
        let mut b = [0u8; 32];
        b.chunks_exact_mut(8).for_each(|c| c.copy_from_slice(&self.next().to_le_bytes()));
        b
    }
}
fn refs(v: &[Vec<u8>]) -> Vec<&[u8]> {
    v.iter().map(|x| &x[..]).collect()
}
fn reversed(v: &[Vec<u8>]) -> Vec<Vec<u8>> {
    v.iter().map(|x| x.iter().rev().copied().collect()).collect()
}

fn check_vectors(table: &[Option<Width>]) -> bool {
    let field = |line: &str, key: &str, end: char| -> String {
        let start = line.find(key).unwrap_or_else(|| panic!("{key} in {line}")) + key.len();
        line[start..start + line[start..].find(end).unwrap()].to_string()
    };
    let (mut n, mut ok, mut big, mut little) = (0, 0, 0, 0);
    for line in VECTORS_JSON.lines().filter(|l| l.trim_start().starts_with("{\"n_inputs\"")) {
        let le = match field(line, "\"endianness\": \"", '"').as_str() {
            "big" => false,
            "little" => true,
            other => panic!("endianness {other}"),
        };
        let inputs: Vec<Vec<u8>> = field(line, "\"inputs\": [", ']').split(", ").map(|s| unhex(s.trim_matches('"'))).collect();
        let want = unhex(&field(line, "\"output\": \"", '"'));
        let count: usize = field(line, "{\"n_inputs\": ", ',').parse().unwrap();
        assert_eq!(count, inputs.len());
        let got = patched_hash(1, le, &refs(&inputs));
        let indep = reference(table, le, &refs(&inputs));
        n += 1;
        if le {
            little += 1
        } else {
            big += 1
        }
        if got.as_ref().map(|h| h.to_vec()) == Ok(want.clone()) && indep.map(|h| h.to_vec()) == Some(want) {
            ok += 1;
        } else {
            println!("  MISMATCH {line}");
        }
    }
    println!("[1] test-vectors.json through patched hashv(Bls12381X5): {ok}/{n} equal the expected output ({big} big-endian, {little} little-endian); the independent implementation agrees on the same {ok}");
    n == 96 && ok == 96 && big == 48 && little == 48
}

fn check_random_bls(table: &[Option<Width>]) -> bool {
    let mut rng = Rng(0x5eed_b15_0001);
    let (mut total, mut bad) = (0u64, 0u64);
    let mut fold = [0u8; 32];
    for n in 1..=12usize {
        for _ in 0..20_000 {
            // uniform 256-bit integer reduced mod r: a canonical element, any value below r can occur
            let be: Vec<Vec<u8>> = (0..n).map(|_| Fr::from_be_bytes_mod_order(&rng.bytes()).into_bigint().to_bytes_be()).collect();
            let le = reversed(&be);
            let want = reference(table, false, &refs(&be)).unwrap();
            let got_be = patched_hash(1, false, &refs(&be));
            let got_le = patched_hash(1, true, &refs(&le)).map(|mut h| {
                h.reverse();
                h
            });
            total += 1;
            if got_be != Ok(want) || got_le != Ok(want) {
                bad += 1;
            }
            fold.iter_mut().zip(want).for_each(|(a, b)| *a = a.rotate_left(1) ^ b);
        }
    }
    println!("[2] random BLS12-381 hashes, 20000 per input count 1..12, both byte orders, patched vs independent arkworks implementation: {} of {total} equal (xor-rotate fold of all outputs {})", total - bad, hex(&fold));
    total == 240_000 && bad == 0
}

fn check_random_bn254() -> bool {
    let mut rng = Rng(0x5eed_b254_0002);
    let (mut total, mut bad, mut oks, mut errs) = (0u64, 0u64, 0u64, 0u64);
    for n in 1..=12usize {
        for i in 0..20_000 {
            // 15 of 16 samples are canonical (below 2^253); the others are raw 256-bit values, almost
            // always above the modulus, so the error path is compared too.
            let be: Vec<Vec<u8>> = (0..n)
                .map(|_| {
                    let mut b = rng.bytes();
                    if i % 16 != 0 {
                        b[0] &= 0x1f;
                    }
                    b.to_vec()
                })
                .collect();
            let le = reversed(&be);
            for (is_le, v) in [(false, &be), (true, &le)] {
                let a = untouched_hash(0, is_le, &refs(v));
                let b = patched_hash(0, is_le, &refs(v));
                if a != b {
                    bad += 1;
                }
                if is_le {
                    continue;
                }
                total += 1;
                if a.is_ok() {
                    oks += 1
                } else {
                    errs += 1
                }
            }
        }
    }
    println!("[3] random BN254 inputs, 20000 per input count 1..12, both byte orders, patched vs untouched crate: {total} input sets ({oks} hash, {errs} are rejected), differences: {bad}");
    total == 240_000 && bad == 0 && oks > 200_000 && errs > 10_000
}

fn check_errors(table: &[Option<Width>]) -> bool {
    let mut ok = true;
    let mut expect = |what: &str, cond: bool| {
        println!("    {} {what}", if cond { "ok  " } else { "FAIL" });
        ok &= cond;
    };
    let one = {
        let mut b = vec![0u8; 32];
        b[31] = 1;
        b
    };
    println!("[4] error behaviour (codes are PoseidonSyscallError as u64: 1 InvalidParameters, 2 InvalidEndianness, 4 EmptyInput, 5 InvalidInputLength, 7 InputLargerThanModulus, 11 InvalidWidthCircom)");
    for (name, params, modulus) in [("BN254", 0u64, BN_R), ("BLS12-381", 1u64, BLS_R)] {
        let r = unhex(modulus);
        let mut r_minus_1 = r.clone();
        r_minus_1[31] -= 1;
        let cases: Vec<(&str, Vec<Vec<u8>>, Option<u64>)> = vec![
            ("0 inputs", vec![], Some(11)),
            ("13 inputs", vec![one.clone(); 13], Some(11)),
            ("14 inputs", vec![one.clone(); 14], Some(11)),
            ("input = modulus", vec![r.clone()], Some(7)),
            ("input = modulus, second of 2", vec![one.clone(), r.clone()], Some(7)),
            ("input = 2^256 - 1", vec![vec![0xff; 32]], Some(7)),
            ("input = modulus - 1", vec![r_minus_1.clone()], None),
            ("12 inputs = modulus - 1", vec![r_minus_1.clone(); 12], None),
            ("31-byte input", vec![vec![1; 31]], Some(5)),
            ("33-byte input", vec![vec![1; 33]], Some(5)),
            ("empty input", vec![vec![]], Some(4)),
            ("1-byte inputs, 2 of them", vec![vec![1], vec![1]], Some(5)),
            ("13 inputs, one too long", vec![vec![1; 33]; 13], Some(11)),
        ];
        for (what, be, code) in cases {
            for is_le in [false, true] {
                let v = if is_le { reversed(&be) } else { be.clone() };
                let got = patched_hash(params, is_le, &refs(&v));
                let pass = match code {
                    Some(c) => got == Err(c),
                    None => got.is_ok(),
                } && if params == 0 {
                    // BN254: exactly what the untouched crate returns
                    got == untouched_hash(0, is_le, &refs(&v))
                } else {
                    // BLS12-381: accepted exactly when the independent implementation accepts, same output
                    got.ok() == reference(table, is_le, &refs(&v))
                };
                let shown = match &got {
                    Ok(_) => "Ok".to_string(),
                    Err(c) => format!("Err({c})"),
                };
                expect(&format!("{name} {} {what}: {shown}", if is_le { "LE" } else { "BE" }), pass);
            }
        }
    }
    // The wire values.
    for v in [2u64, 3, 255, 256, 1 << 32, u64::MAX] {
        let a = untouched::Parameters::try_from(v).map_err(u64::from).err();
        let b = patched::Parameters::try_from(v).map_err(u64::from).err();
        expect(&format!("Parameters::try_from({v}): untouched {a:?}, patched {b:?}"), a == Some(1) && b == Some(1));
    }
    expect("Parameters::try_from(0) is Bn254X5 in both crates", matches!(untouched::Parameters::try_from(0), Ok(untouched::Parameters::Bn254X5)) && matches!(patched::Parameters::try_from(0), Ok(patched::Parameters::Bn254X5)));
    expect("Parameters::try_from(1): untouched Err(1) (InvalidParameters), patched Bls12381X5", untouched::Parameters::try_from(1).map_err(u64::from).err() == Some(1) && matches!(patched::Parameters::try_from(1), Ok(patched::Parameters::Bls12381X5)));
    expect("u64::from(Bn254X5) == 0, u64::from(Bls12381X5) == 1, Bls12381X5 as u64 == 1", u64::from(patched::Parameters::Bn254X5) == 0 && u64::from(patched::Parameters::Bls12381X5) == 1 && patched::Parameters::Bls12381X5 as u64 == 1);
    for v in [0u64, 1, 2, u64::MAX] {
        let a = untouched::Endianness::try_from(v).map(u64::from).map_err(u64::from);
        let b = patched::Endianness::try_from(v).map(u64::from).map_err(u64::from);
        expect(&format!("Endianness::try_from({v}): untouched {a:?}, patched {b:?}"), a == b);
    }
    ok
}

/// The known-answer test added to the crate: the hash of n copies of the previous hash, for
/// n = 1..=12, starting from 32 zero bytes. Every width's whole table takes part in the result.
fn kat(table: &[Option<Width>]) -> [u8; 32] {
    let mut hash = [0u8; 32];
    for n in 1..=12 {
        hash = reference(table, false, &vec![&hash[..]; n]).unwrap();
    }
    hash
}

fn control_hash(params: u64, le: bool, vals: &[&[u8]]) -> R {
    use control::{hashv, Endianness, Parameters};
    let p = Parameters::try_from(params).map_err(u64::from)?;
    let e = if le { Endianness::LittleEndian } else { Endianness::BigEndian };
    hashv(p, e, vals).map(|h| h.to_bytes()).map_err(u64::from)
}

/// The generated file of the patch, read as text: for each match arm `[inputs, full rounds, partial rounds, width,
/// exponent]` and the values in order.
fn table_of_the_patch() -> Vec<([usize; 5], Vec<String>)> {
    let mut out: Vec<([usize; 5], Vec<String>)> = vec![];
    for line in include_str!("../../../patched/solana-poseidon/src/bls12381_x5.rs").lines().filter(|l| !l.starts_with("//")) {
        if let Some((inputs, _)) = line.split_once(" => { const ARK") {
            out.push(([inputs.parse().unwrap(); 5], vec![]));
        } else if let Some((_, rest)) = line.split_once("collect(), ") {
            let numbers: Vec<usize> = rest.strip_suffix(")) }").unwrap().split(", ").map(|n| n.parse().unwrap()).collect();
            out.last_mut().unwrap().0[1..].copy_from_slice(&numbers);
        }
        for value in line.split("F!(\"0x").skip(1) {
            assert_eq!(&value[64..66], "\")");
            out.last_mut().unwrap().1.push(value[..64].to_string());
        }
    }
    out
}

/// Is one altered value anywhere in the table seen by the test added to the crate, which compares
/// the first 8 bytes of the chained hash? Every value is replaced by itself plus one, one at a time.
fn check_every_value_counts(mut table: Vec<Option<Width>>, expected: &[u8; 32]) -> bool {
    let (mut tried, mut seen) = (0, 0);
    let mut altered = |table: &[Option<Width>]| {
        tried += 1;
        seen += (kat(table)[..8] != expected[..8]) as usize;
    };
    for t in 2..=13 {
        for i in 0..table[t].as_ref().unwrap().ark.len() {
            table[t].as_mut().unwrap().ark[i] += Fr::from(1u64);
            altered(&table);
            table[t].as_mut().unwrap().ark[i] -= Fr::from(1u64);
        }
        for i in 0..t * t {
            table[t].as_mut().unwrap().mds[i / t][i % t] += Fr::from(1u64);
            altered(&table);
            table[t].as_mut().unwrap().mds[i / t][i % t] -= Fr::from(1u64);
        }
    }
    println!("[6] each table value altered by one, one at a time (independent implementation): the first 8 bytes of the chained value change in {seen} of {tried} cases");
    tried == 6654 && seen == 6654 && kat(&table) == *expected
}

fn inputs(n: usize) -> Vec<[u8; 32]> {
    (0..n).map(|i| std::array::from_fn(|j| if j == 0 { 0x10 } else { (i * 31 + j * 7) as u8 })).collect()
}
fn time(f: fn(u64, bool, &[&[u8]]) -> R, params: u64, n: usize, iters: usize) -> f64 {
    let input = inputs(n);
    let vals: Vec<&[u8]> = input.iter().map(|x| &x[..]).collect();
    let start = Instant::now();
    for _ in 0..iters {
        black_box(f(params, false, black_box(&vals)).unwrap());
    }
    start.elapsed().as_nanos() as f64 / iters as f64
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        None => {
            let table = reference_table();
            // The table of the patch against the text table, value by value.
            let mut txt: Vec<([usize; 5], Vec<String>)> = vec![];
            for line in PARAMS_TXT.lines() {
                match line.strip_prefix("T ") {
                    Some(header) => {
                        let n: Vec<usize> = header.split(' ').map(|n| n.parse().unwrap()).collect();
                        txt.push(([n[0] - 1, n[1], n[2], n[0], 5], vec![]));
                    }
                    None => txt.last_mut().unwrap().1.push(line.to_string()),
                }
            }
            let patch = table_of_the_patch();
            let values: usize = patch.iter().map(|w| w.1.len()).sum();
            let below_r = patch.iter().flat_map(|w| &w.1).filter(|v| canonical(&unhex(v)).is_some()).count();
            println!("[0] bls12381_x5.rs of the patch: {} widths, {values} values, {below_r} below r; input counts, round numbers, widths, exponents and values equal to those of bls12381_x5_params.txt in the same order: {}", patch.len(), patch == txt);
            let mut ok = patch == txt && patch.len() == 12 && values == 6654 && below_r == 6654;
            ok &= check_vectors(&table);
            ok &= check_random_bls(&table);
            ok &= check_random_bn254();
            ok &= check_errors(&table);
            let k = kat(&table);
            let crate_kat = {
                let mut hash = [0u8; 32];
                for n in 1..=12 {
                    hash = patched_hash(1, false, &vec![&hash[..]; n]).unwrap();
                }
                hash == k
            };
            println!("[5] chained known-answer value (independent implementation) {}: patched crate agrees: {crate_kat}", hex(&k));
            ok &= crate_kat;
            ok &= check_every_value_counts(table, &k);
            println!("RESULT: {}", if ok { "ALL CHECKS PASSED" } else { "FAILED" });
            std::process::exit(if ok { 0 } else { 1 });
        }
        Some("kat") => {
            let k = kat(&reference_table());
            println!("{}\n{:?}", hex(&k), k);
        }
        Some("first-call") => {
            let params: u64 = args[2].parse().unwrap();
            let n: usize = args[3].parse().unwrap();
            let input = inputs(n);
            let vals: Vec<&[u8]> = input.iter().map(|x| &x[..]).collect();
            // warm the allocator with the same amount of work through the untouched crate
            for _ in 0..20 {
                black_box(untouched_hash(0, false, &vals).unwrap());
            }
            let mut ns: Vec<u128> = vec![];
            for _ in 0..101 {
                let t = Instant::now();
                black_box(patched_hash(params, false, &vals).unwrap());
                ns.push(t.elapsed().as_nanos());
            }
            let (first, second) = (ns[0], ns[1]);
            ns.remove(0);
            ns.sort();
            println!("parameters {params}, {n} inputs: first call {first} ns, second {second} ns, median of the next 100 {} ns, one-time cost {} ns", ns[50], first as i128 - ns[50] as i128);
        }
        // For an instruction count from outside: /usr/bin/time -l (macOS) or perf stat (Linux).
        Some("loop") => {
            let (f, params): (fn(u64, bool, &[&[u8]]) -> R, u64) = match args[2].as_str() {
                "untouched" => (untouched_hash, 0),
                "control" => (control_hash, 0),
                "patched" => (patched_hash, 0),
                "bls" => (patched_hash, 1),
                other => panic!("unknown crate {other}"),
            };
            time(f, params, args[3].parse().unwrap(), args[4].parse().unwrap());
        }
        Some("timing") => {
            let iters: usize = args.get(2).map(|s| s.parse().unwrap()).unwrap_or(2000);
            type Row = (&'static str, fn(u64, bool, &[&[u8]]) -> R, u64);
            let rows: [Row; 4] = [
                ("BN254 untouched 5.0.1", untouched_hash, 0),
                ("BN254 untouched, 2nd copy", control_hash, 0),
                ("BN254 patched", patched_hash, 0),
                ("BLS12-381 patched", patched_hash, 1),
            ];
            let counts: Vec<usize> = (1..=12).collect();
            // Interleaved, with the order of the rows rotated, so drift and position hit all rows equally.
            let mut all: Vec<Vec<Vec<f64>>> = vec![vec![vec![]; 12]; 4];
            for round in 0..75 {
                for (c, &n) in counts.iter().enumerate() {
                    for r in (0..4).map(|i| (i + round) % 4) {
                        let (_, f, p) = rows[r];
                        all[r][c].push(time(f, p, n, iters.div_ceil(n)));
                    }
                }
            }
            all.iter_mut().flatten().for_each(|v| v.sort_by(|a, b| a.partial_cmp(b).unwrap()));
            println!("ns per hash, 75 interleaved samples of {iters}/inputs hashes each: best (median) median against untouched");
            println!("{:<7}{:>27}{:>27}{:>27}{:>27}", "inputs", rows[0].0, rows[1].0, rows[2].0, rows[3].0);
            for (c, n) in counts.iter().enumerate() {
                print!("{n:<7}");
                for r in 0..4 {
                    let change = 100.0 * (all[r][c][37] / all[0][c][37] - 1.0);
                    print!("{:>27}", format!("{:.0} ({:.0}) {change:+.1}%", all[r][c][0], all[r][c][37]));
                }
                println!();
            }
        }
        Some(other) => panic!("unknown command {other}"),
    }
}
