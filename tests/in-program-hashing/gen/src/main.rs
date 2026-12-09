//! ipnt-gen: build, check and emit the SIMD-0529 Poseidon.
//!   ipnt-gen <params.txt> <test-vectors.json> <out dir> [--mutate <index>] [--ws <hex vaddr>] [--weak-d]
//! Checks (all must pass, else exit 1):
//!   - SHA-256 of both files equal the proposal's
//!   - the 8 two-input vectors (4 input sets, 2 byte orders)
//!   - every intermediate value against the textbook trace, on the vectors and 200 random inputs
//!   - 3 hashes in a row on the same workspace (the workspace is reused, as an account would be)
//!   - the bound check (bounds.rs): every call exact for ALL inputs below 2^256, no byte read before
//!     this hash writes it, the output below r; and the bounds hold on real runs (40 hashes in a row)
//! --weak-d is a control: D lowered by a multiple of r, so that only S-box inputs within 2^200 of r
//! break the hash. Random inputs cannot find that; the bound check must.
//! Writes: workspace.bin, ops.txt, program source (generated.rs), expected.txt, report.txt
mod bounds;
mod design;
mod emit;
mod field;
mod machine;
mod poseidon;

use field::*;
use machine::*;
use poseidon::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn fe(&mut self) -> F {
        let mut b = [0u8; 32];
        for c in b.chunks_mut(8) {
            c.copy_from_slice(&self.next().to_le_bytes());
        }
        F::from_bytes_le(&b) % r()
    }
}

fn le32(x: &F) -> [u8; 32] {
    let v = le_bytes(x, 32);
    let mut o = [0u8; 32];
    o.copy_from_slice(&v);
    o
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (pp, vp, out) = (&args[1], &args[2], &args[3]);
    let mutate = args.iter().position(|a| a == "--mutate").map(|i| args[i + 1].parse::<usize>().unwrap());
    let ws = args
        .iter()
        .position(|a| a == "--ws")
        .map(|i| u64::from_str_radix(args[i + 1].trim_start_matches("0x"), 16).unwrap())
        .unwrap_or(0x4_0000_0060);
    let (p, psha) = load_params(pp, mutate);
    let (vecs, vsha) = load_vectors(vp);
    let mut rep = String::new();
    let mut ok = true;
    macro_rules! say { ($($t:tt)*) => {{ let s = format!($($t)*); println!("{s}"); rep.push_str(&s); rep.push('\n'); }} }
    say!("constants file sha256 {psha} {}", if psha == PARAMS_SHA256 { "(the proposal's)" } else { "(NOT the proposal's)" });
    say!("vectors file   sha256 {vsha} {}", if vsha == VECTORS_SHA256 { "(the proposal's)" } else { "(NOT the proposal's)" });
    if let Some(i) = mutate {
        say!("CONTROL: constant number {i} of the width-3 block changed by +1");
    }
    if args.iter().any(|a| a == "--weak-d") {
        design::WEAK_D.store(true, std::sync::atomic::Ordering::Relaxed);
        say!("CONTROL: D lowered by a multiple of r (same residue); D - v^2 < 0 only for S-box inputs within 2^200 of r");
    }
    ok &= psha == PARAMS_SHA256 && vsha == VECTORS_SHA256;
    // the textbook hash itself against the vectors (guards the reader)
    let mut ref_ok = 0;
    for v in &vecs {
        let a = decode(&v.inputs[0], v.big_endian);
        let b = decode(&v.inputs[1], v.big_endian);
        let (h, _) = hash_trace(&p, &a, &b);
        ref_ok += (encode(&h, v.big_endian) == v.output) as usize;
    }
    say!("textbook hash (reference in this tool) matches {ref_ok} of {} two-input vectors", vecs.len());

    let (m, info) = design::design(&p, ws);
    say!("workspace: {} bytes at virtual address 0x{ws:x}", m.img.len());
    say!("a/2^24 is a fourth power (round-invariant gauge possible): {}", info.alpha_fixed_point);

    // vectors, with all intermediate checks
    let mut vec_ok = 0;
    let mut units = Units::default();
    for v in &vecs {
        let a = decode(&v.inputs[0], v.big_endian);
        let b = decode(&v.inputs[1], v.big_endian);
        let (_, tr) = hash_trace(&p, &a, &b);
        let mut mem = m.img.clone();
        let mut u = Units::default();
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.run(&mut mem, [&le32(&a), &le32(&b)], Some(&tr), &mut u)));
        match res {
            Ok(h) => {
                let hv = F::from_bytes_le(&h);
                let got = encode(&hv, v.big_endian);
                let good = got == v.output;
                vec_ok += good as usize;
                say!("vector {:<7} {:<22} expected {} got {} {}", if v.big_endian { "big" } else { "little" }, v.label, v.output, got, if good { "PASS" } else { "FAIL" });
                units = u;
            }
            Err(_) => say!("vector {} {}: an intermediate check failed", if v.big_endian { "big" } else { "little" }, v.label),
        }
    }
    say!("two-input vectors: {vec_ok} of {}", vecs.len());
    ok &= vec_ok == vecs.len();

    // random inputs, every intermediate value checked
    let mut rng = Rng(0x9e3779b97f4a7c15);
    let mut rand_ok = 0;
    let n_rand = 200;
    for _ in 0..n_rand {
        let a = rng.fe();
        let b = rng.fe();
        let (h, tr) = hash_trace(&p, &a, &b);
        let mut mem = m.img.clone();
        let mut u = Units::default();
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.run(&mut mem, [&le32(&a), &le32(&b)], Some(&tr), &mut u)));
        if let Ok(o) = res {
            rand_ok += (F::from_bytes_le(&o) == h) as usize;
        }
    }
    say!("random inputs with every intermediate value checked: {rand_ok} of {n_rand}");
    ok &= rand_ok == n_rand;
    // edge inputs: 0, r-1
    let rm1 = r() - 1u32;
    let mut edge_ok = 0;
    let edges = [(zero(), zero()), (rm1.clone(), rm1.clone()), (zero(), rm1.clone()), (rm1.clone(), one())];
    for (a, b) in &edges {
        let (h, tr) = hash_trace(&p, a, b);
        let mut mem = m.img.clone();
        let mut u = Units::default();
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.run(&mut mem, [&le32(a), &le32(b)], Some(&tr), &mut u)));
        if let Ok(o) = res {
            edge_ok += (F::from_bytes_le(&o) == h) as usize;
        }
    }
    say!("edge inputs (0, r-1): {edge_ok} of {}", edges.len());
    ok &= edge_ok == edges.len();
    // chained on one workspace: h = H(h, s) three times, workspace kept
    let mut mem = m.img.clone();
    let mut h = fu(1);
    let s = fu(2);
    let mut chain_ok = true;
    for _ in 0..3 {
        let (want, _) = hash_trace(&p, &h, &s);
        let mut u = Units::default();
        let o = m.run(&mut mem, [&le32(&h), &le32(&s)], None, &mut u);
        let got = F::from_bytes_le(&o);
        chain_ok &= got == want;
        h = got;
    }
    say!("three chained hashes on one reused workspace: {}", if chain_ok { "PASS" } else { "FAIL" });
    ok &= chain_ok;

    // the bound check: exact for every input, not only for the inputs tried
    say!("");
    say!("bound check (every input below 2^256, intervals; see bounds.rs):");
    let br = bounds::check(&m);
    for e in &br.errors {
        say!("  VIOLATION {e}");
    }
    say!("  calls modulo r (any result is the right residue): {}", br.mod_r_calls);
    for (k, s) in &br.kinds {
        if s.min_low_slack.is_finite() {
            say!("  {k:<16} {:>3} calls proved exact; smallest slack below N {:.2} bits (op {}), smallest slack of D over v^2 {:.2} bits (op {})", s.calls, s.min_slack, s.at, s.min_low_slack, s.low_at);
        } else {
            say!("  {k:<16} {:>3} calls proved exact; smallest slack below N {:.2} bits (op {})", s.calls, s.min_slack, s.at);
        }
    }
    let total: usize = br.mod_r_calls + br.kinds.values().map(|s| s.calls).sum::<usize>();
    say!("  calls covered: {total} of {} per hash", units.calls);
    say!("  no workspace byte is read before this hash writes it: {}", if br.errors.iter().any(|e| e.contains("read before")) { "NO" } else { "yes" });
    say!("  the output is below r for every input: {}", if br.output_below_r { "yes" } else { "NO" });
    // the bounds must hold on real runs: 40 hashes in a row on one workspace
    let mut rng = Rng(0x1234_5678_9abc_def1);
    let mut ins: Vec<([u8; 32], [u8; 32])> = edges.iter().map(|(a, b)| (le32(a), le32(b))).collect();
    let max256 = [0xffu8; 32];
    ins.push((max256, max256));
    while ins.len() < 40 {
        ins.push((le32(&rng.fe()), le32(&rng.fe())));
    }
    let vres = if br.errors.is_empty() { bounds::validate(&m, &br, &ins) } else { Err("not run: the bound check failed".into()) };
    match &vres {
        Ok(n) => say!("  bounds hold on real runs: {n} values written by 40 hashes in a row (edges, 2^256-1, random)"),
        Err(e) => say!("  bounds on real runs: {e}"),
    }
    let bound_ok = br.ok && vres.is_ok() && total as u64 == units.calls;
    say!("bound check: {}", if bound_ok { "PASS, exact for all inputs" } else { "FAIL" });
    ok &= bound_ok;

    say!("");
    say!("units charged by sol_big_mod_exp per hash (SIMD-0529 price, exponent 1): {}", units.syscall);
    say!("calls per hash: {}", units.calls);
    say!("words copied per hash: {} (2 instructions each)", units.copy_words);
    for (t, v) in &units.by_tag {
        say!("  {t:<4} {v}");
    }
    let est = units.syscall + 3 * units.calls + 2 * units.copy_words + 2 * 8 + 8;
    say!("estimate with 3 instructions per call and 2 per copied word, before the real program: {est}");

    std::fs::create_dir_all(out).unwrap();
    std::fs::write(format!("{out}/workspace.bin"), &m.img).unwrap();
    let em = emit::write_program(&m, out);
    say!("ws_hash: {} straight-line instructions per hash (each syscall 3, each copied word 2, one exit)", em.instructions);
    say!("estimate per hash, syscalls plus ws_hash instructions: {}", units.syscall + em.instructions);
    // expected outputs for the harnesses: chained hashes from (1, 2), little-endian
    let mut exp = String::new();
    let mut h = fu(1);
    for n in 1..=33 {
        let (o, _) = hash_trace(&p, &h, &s);
        exp.push_str(&format!("{n} {}\n", encode(&o, false)));
        h = o;
    }
    std::fs::write(format!("{out}/expected-chain-le.txt"), exp).unwrap();
    // cases for the real VMs: the 4 input sets of the vectors, 4 edge pairs, 24 random pairs (seeded)
    let mut cases = String::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut add = |a: &F, b: &F, cases: &mut String| {
        if seen.insert((a.clone(), b.clone())) {
            let (o, _) = hash_trace(&p, a, b);
            cases.push_str(&format!("{} {} {}\n", encode(a, false), encode(b, false), encode(&o, false)));
        }
    };
    for v in &vecs {
        add(&decode(&v.inputs[0], v.big_endian), &decode(&v.inputs[1], v.big_endian), &mut cases);
    }
    for (a, b) in &edges {
        add(a, b, &mut cases);
    }
    let mut rng = Rng(0x2545f4914f6cdd1d);
    for _ in 0..24 {
        let (a, b) = (rng.fe(), rng.fe());
        add(&a, &b, &mut cases);
    }
    std::fs::write(format!("{out}/cases-le.txt"), cases).unwrap();
    say!("{}", if ok { "ALL CHECKS PASS" } else { "SOME CHECK FAILED" });
    std::fs::write(format!("{out}/report.txt"), rep).unwrap();
    std::process::exit(if ok { 0 } else { 1 });
}
