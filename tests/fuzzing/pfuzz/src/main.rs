//! pfuzz: the same sol_poseidon calls through Agave's and Firedancer's own conformance
//! libraries, compared field by field with each other and with a model of the proposal.
//!
//!   pfuzz selftest <constants file> <test-vectors.json>
//!   pfuzz run    --agave A.so --fd F.so --seed S --count N [--detail] [--save DIR] [--fixtures DIR]
//!   pfuzz run    --agave A.so --agave-only-memory ...   (Agave and the model, memory features on and off)
//!   pfuzz run    --fd F.so --fd-only ...                (Firedancer and the model: sanitizer builds)
//!   pfuzz budget --agave A.so --fd F.so                 every budget from 0 to the price + 1, n = 0..13
//!   pfuzz params --agave A.so --fd F.so                 parameters and endianness over their edges
//!   pfuzz one    --agave A.so --fd F.so --seed S --index I
//!   pfuzz replay --agave A.so --fd F.so FILE...         saved contexts or fixtures
//!   pfuzz info   FILE...                                 what each fixture is (no library needed)

mod case;
mod field;
mod mem;
mod model;
mod pb;
mod refhash;
mod src;

use case::{Case, Env, Gen};
use prost::Message;
use protosol::protos::{SyscallContext, SyscallEffects, SyscallFixture};
use sha2::Digest;
use std::collections::BTreeMap;
use std::io::Write;

struct Opts {
    agave: Option<String>,
    fd: Option<String>,
    seed: u64,
    count: u64,
    index: u64,
    detail: bool,
    agave_only_memory: bool,
    fd_only: bool,
    save: Option<String>,
    fixtures: Option<String>,
    files: Vec<String>,
    every: u64,
    stop: u64,
}

fn opts(args: &[String]) -> Opts {
    let mut o = Opts { agave: None, fd: None, seed: 1, count: 1000, index: 0, detail: false, agave_only_memory: false, fd_only: false, save: None, fixtures: None, files: vec![], every: 0, stop: 0 };
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let mut val = || {
            i += 1;
            args[i].clone()
        };
        match a {
            "--agave" => o.agave = Some(val()),
            "--fd" => o.fd = Some(val()),
            "--seed" => o.seed = val().parse().unwrap(),
            "--count" => o.count = val().parse().unwrap(),
            "--index" => o.index = val().parse().unwrap(),
            "--every" => o.every = val().parse().unwrap(),
            "--stop" => o.stop = val().parse().unwrap(),
            "--save" => o.save = Some(val()),
            "--fixtures" => o.fixtures = Some(val()),
            "--detail" => o.detail = true,
            "--agave-only-memory" => o.agave_only_memory = true,
            "--fd-only" => o.fd_only = true,
            _ => o.files.push(a.to_string()),
        }
        i += 1;
    }
    o
}

struct Runner {
    r: refhash::Ref,
    agave: Option<pb::Lib>,
    fd: Option<pb::Lib>,
    env: Env,
    detail: bool,
    stats: BTreeMap<String, u64>,
    problems: u64,
    calls: u64,
    save: Option<String>,
    fixtures: Option<String>,
    fixture_seen: BTreeMap<String, u32>,
    fixture_tag: u64,
    manifest: Vec<String>,
    force_next: Option<String>,
    last: Option<String>,
}

fn diff(a: &SyscallEffects, b: &SyscallEffects) -> String {
    let mut d = vec![];
    if a.error != b.error || a.error_kind != b.error_kind {
        d.push(format!("error {}/{} vs {}/{}", a.error, a.error_kind, b.error, b.error_kind));
    }
    if a.r0 != b.r0 {
        d.push(format!("r0 {} vs {}", a.r0, b.r0));
    }
    if a.cu_avail != b.cu_avail {
        d.push(format!("cu_avail {} vs {}", a.cu_avail, b.cu_avail));
    }
    if a.heap_hash != b.heap_hash {
        d.push("heap".into());
    }
    if a.stack_hash != b.stack_hash {
        d.push("stack".into());
    }
    if a.rodata_hash != b.rodata_hash {
        d.push("rodata".into());
    }
    if a.input_data_regions != b.input_data_regions {
        d.push(format!("input regions {:?} vs {:?}", a.input_data_regions, b.input_data_regions));
    }
    if a.frame_count != b.frame_count || a.pc != b.pc {
        d.push("frame/pc".into());
    }
    if d.is_empty() && a != b {
        d.push(format!("other fields: {a:?} vs {b:?}"));
    }
    d.join("; ")
}

fn hexs(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

impl Runner {
    fn new(o: &Opts) -> Runner {
        let r = refhash::Ref::new();
        let fd = o.fd.as_ref().map(|p| pb::Lib::load(p));
        let agave = if o.fd_only { None } else { o.agave.as_ref().map(|p| pb::Lib::load(p)) };
        let mut env = Env::default();
        match fd.as_ref().and_then(|f| f.features()) {
            Some((h, s)) => {
                env.hardcoded = h;
                env.supported = s;
            }
            None => {
                // no Firedancer library: take the lists from a file written by an earlier run
                let t = std::fs::read_to_string(std::env::var("PF_FEATURES").expect("PF_FEATURES")).unwrap();
                for line in t.lines() {
                    let mut w = line.split_whitespace();
                    let (k, v) = (w.next().unwrap(), u64::from_str_radix(w.next().unwrap(), 16).unwrap());
                    if k == "h" { env.hardcoded.push(v) } else { env.supported.push(v) }
                }
            }
        }
        env.agave_only_memory_features = o.agave_only_memory;
        Runner { r, agave, fd, env, detail: o.detail, stats: BTreeMap::new(), problems: 0, calls: 0, save: o.save.clone(), fixtures: o.fixtures.clone(), fixture_seen: BTreeMap::new(), fixture_tag: o.seed, manifest: vec![], force_next: None, last: std::env::var("PF_LAST").ok() }
    }

    fn bump(&mut self, k: String) {
        *self.stats.entry(k).or_insert(0) += 1;
    }

    /// Run one case on both libraries and the model. Returns the problems found.
    fn check(&mut self, c: &Case, label: &str) -> Vec<String> {
        let ctx = pb::context(c);
        let bytes = ctx.encode_to_vec();
        if let Some(path) = &self.last {
            let _ = std::fs::write(path, &bytes); // the input in flight, in case a library crashes
        }
        let a = self.agave.as_mut().map(|l| l.run(&bytes));
        let f = self.fd.as_mut().map(|l| l.run(&bytes));
        let p = model::predict(&self.r, c);
        let m = model::effects(&p, c, self.detail);
        self.calls += 1;
        let mut probs = vec![];
        if let Some(a) = &a {
            match a {
                None => probs.push("Agave harness refused the input".to_string()),
                Some(a) if *a != m => probs.push(format!("Agave != model: {}", diff(a, &m))),
                _ => {}
            }
        }
        if let Some(f) = &f {
            match f {
                None => probs.push("Firedancer harness refused the input".to_string()),
                Some(f) if *f != m => probs.push(format!("Firedancer != model: {}", diff(f, &m))),
                _ => {}
            }
        }
        if let (Some(Some(a)), Some(Some(f))) = (&a, &f) {
            if a != f {
                probs.push(format!("Agave != Firedancer: {}", diff(a, f)));
            }
        }
        let gate = if c.has(case::GATE) { "gate on" } else { "gate off" };
        self.bump(format!("{} | {gate}", p.why));
        self.bump(format!("~ sbpf v{} | loader {}", c.sbpf, loader_name(&c.loader)));
        for t in model::tags(c, &p) {
            self.bump(format!("# {t}"));
        }
        if !probs.is_empty() {
            self.problems += 1;
            if let Some(dir) = &self.save {
                let name = format!("{dir}/problem-{label}.ctx");
                std::fs::write(&name, &bytes).unwrap();
            }
            if self.problems <= 300 { println!("PROBLEM {label}: {} | model: {} | case: params={:#x} endian={:#x} vals={:#x} n={:#x} result={:#x} cu={} sbpf={} loader={} gate={}", probs.join(" || "), p.why, c.params(), c.endian(), c.vals_addr(), c.vals_len(), c.result_addr(), c.cu, c.sbpf, loader_name(&c.loader), c.has(case::GATE)); }
        } else if let (Some(dir), Some(Some(out))) = (&self.fixtures, a.as_ref().or(f.as_ref())) {
            // keep the first two of every kind of outcome as a fixture
            let grew = if p.mem.resize_delta > 0 { " account grew in step 5" } else { "" };
            let key = format!("{} {gate}{}{grew}", p.why, if p.why.starts_with('9') { if c.endian() == 1 { " le" } else { " be" } } else { "" });
            let forced = self.force_next.take();
            let key = forced.clone().unwrap_or(key);
            let n = self.fixture_seen.entry(key.clone()).or_insert(0);
            if *n < 1 || forced.is_some() {
                *n += 1;
                let slug: String = key.chars().map(|ch| if ch.is_ascii_alphanumeric() { ch.to_ascii_lowercase() } else { '_' }).collect();
                let h = sha2::Sha256::digest(&bytes);
                let name = format!("{dir}/{}_{}.fix", hexs(&h[..20]), self.fixture_tag);
                std::fs::write(&name, pb::fixture(&ctx, out)).unwrap();
                self.manifest.push(format!("{} {}", name.rsplit('/').next().unwrap(), slug.trim_matches('_')));
            }
        }
        probs
    }

    fn summary(&self, what: &str) {
        if let Some(dir) = &self.fixtures {
            if !self.manifest.is_empty() {
                std::fs::write(format!("{dir}/MANIFEST-{}.txt", self.fixture_tag), self.manifest.join("\n") + "\n").unwrap();
            }
        }
        println!("SUMMARY {what}: {} calls, {} with a problem", self.calls, self.problems);
        for (k, v) in &self.stats {
            println!("  {v:>10}  {k}");
        }
    }
}

fn loader_name(l: &[u8; 32]) -> &'static str {
    for (n, s) in [("v1-deprecated", case::LOADER_V1), ("v2", case::LOADER_V2), ("v3-upgradeable", case::LOADER_V3), ("v4", case::LOADER_V4), ("native", case::NATIVE)] {
        if *l == case::b58(s) {
            return n;
        }
    }
    "other"
}

fn case_seed(seed: u64, i: u64) -> u64 {
    seed.wrapping_mul(0x9e3779b97f4a7c15) ^ i.wrapping_mul(0xbf58476d1ce4e5b9)
}

fn selftest(files: &[String]) {
    let r = refhash::Ref::new();
    let rendered = r.bls.render();
    let want = std::fs::read(&files[0]).unwrap();
    let d = sha2::Sha256::digest(rendered.as_bytes());
    println!("constants made from the text of \"Constants\": {} bytes, sha256 {}", rendered.len(), hexs(&d));
    println!("equal to {}: {}", files[0], rendered.as_bytes() == want.as_slice());
    let n: usize = r.bls.widths.iter().map(|w| w.c_plain.len() + w.m_plain.len()).sum();
    println!("constants: {n}");
    let t = std::fs::read_to_string(&files[1]).unwrap();
    let (mut ok, mut all) = (0, 0);
    for line in t.lines().filter(|l| l.contains("\"n_inputs\"")) {
        let le = line.contains("\"endianness\": \"little\"");
        let ins_s = line.split("\"inputs\": [").nth(1).unwrap().split(']').next().unwrap();
        let ins: Vec<Vec<u8>> = ins_s.split(',').map(|x| x.trim().trim_matches('"')).map(|h| (0..32).map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap()).collect()).collect();
        let out = line.split("\"output\": \"").nth(1).unwrap().split('"').next().unwrap();
        let refs: Vec<&[u8]> = ins.iter().map(|x| x.as_slice()).collect();
        let h = r.hash(1, le, &refs).unwrap();
        all += 1;
        if hexs(&h) == out {
            ok += 1;
        } else {
            println!("vector {all} differs: {} vs {out}", hexs(&h));
        }
    }
    println!("test vectors: {ok} of {all}");
    let mut v = vec![0u8; 32];
    for n in 1..=12 {
        let refs: Vec<&[u8]> = (0..n).map(|_| v.as_slice()).collect();
        v = r.hash(1, false, &refs).unwrap().to_vec();
    }
    println!("chained value: {}", hexs(&v));
    let one = |x: u8| { let mut b = [0u8; 32]; b[31] = x; b };
    println!("inputs 1, 2: {}", hexs(&r.hash(1, false, &[&one(1), &one(2)]).unwrap()));
    let mut l1 = one(1); l1.reverse(); let mut l2 = one(2); l2.reverse();
    println!("inputs 1, 2 little-endian: {}", hexs(&r.hash(1, true, &[&l1, &l2]).unwrap()));
    println!("inputs 1..5: {}", hexs(&r.hash(1, false, &[&one(1), &one(2), &one(3), &one(4), &one(5)]).unwrap()));
    // BN254 from the same procedure: the known circom value for inputs 1, 2
    println!("BN254 inputs 1, 2: {}", hexs(&r.hash(0, false, &[&one(1), &one(2)]).unwrap()));
}

/// A plain valid call used by the sweeps: n inputs 1..n on the heap, result on the stack.
fn plain(env: &Env, n: u64, params: u64, endian: u64, gate: bool) -> Case {
    let mut c = Case::default();
    c.program_id = [7; 32];
    c.loader = case::b58(case::LOADER_V3);
    c.sbpf = 3;
    c.heap_max = 32 * 1024;
    c.features = env.hardcoded.clone();
    if gate {
        c.features.push(case::feature_id(case::GATE));
    }
    c.features.sort_unstable();
    let mut heap = vec![0u8; 1024];
    for i in 0..n.min(12) as usize {
        let a = case::MM_HEAP + 512 + 32 * i as u64;
        heap[16 * i..16 * i + 8].copy_from_slice(&a.to_le_bytes());
        heap[16 * i + 8..16 * i + 16].copy_from_slice(&32u64.to_le_bytes());
        let mut v = [0u8; 32];
        v[if endian == 1 { 0 } else { 31 }] = i as u8 + 1;
        heap[512 + 32 * i..512 + 32 * i + 32].copy_from_slice(&v);
    }
    c.heap = heap;
    c.regs[1] = params;
    c.regs[2] = endian;
    c.regs[3] = case::MM_HEAP;
    c.regs[4] = n;
    c.regs[5] = case::MM_STACK + 64;
    c.cu = 1_400_000;
    c
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).cloned().unwrap_or_default();
    let o = opts(&args[2.min(args.len())..]);
    match mode.as_str() {
        "selftest" => selftest(&o.files),
        "features" => {
            let r = Runner::new(&o);
            for f in &r.env.hardcoded {
                println!("h {f:016x}");
            }
            for f in &r.env.supported {
                println!("s {f:016x}");
            }
        }
        "run" => {
            let mut r = Runner::new(&o);
            let t0 = std::time::Instant::now();
            for i in 0..o.count {
                let mut rng = src::Rng::new(case_seed(o.seed, i));
                let c = Gen::generate(&r.env, &mut rng);
                r.check(&c, &format!("{}-{}", o.seed, i));
                if o.stop > 0 && r.problems >= o.stop {
                    println!("STOPPED after {} calls ({} problems)", i + 1, r.problems);
                    break;
                }
                if o.every > 0 && (i + 1) % o.every == 0 {
                    println!("PROGRESS {} calls, {} problems, {:.0} s", i + 1, r.problems, t0.elapsed().as_secs_f64());
                    std::io::stdout().flush().ok();
                }
            }
            r.summary(&format!("seed {} in {:.0} s", o.seed, t0.elapsed().as_secs_f64()));
        }
        "emit" => {
            // records for the sanitizer builds: [u32 len][context][u32 len][Firedancer effects], only for calls where
            // Agave, Firedancer and the model agree
            let mut r = Runner::new(&o);
            let mut w = std::io::BufWriter::new(std::fs::File::create(&o.files[0]).unwrap());
            let mut kept = 0u64;
            for i in 0..o.count {
                let mut rng = src::Rng::new(case_seed(o.seed, i));
                let c = Gen::generate(&r.env, &mut rng);
                if !r.check(&c, &format!("{}-{}", o.seed, i)).is_empty() {
                    continue;
                }
                let ctx = pb::context(&c).encode_to_vec();
                let out = r.fd.as_mut().unwrap().run_raw(&ctx).unwrap();
                w.write_all(&(ctx.len() as u32).to_le_bytes()).unwrap();
                w.write_all(&ctx).unwrap();
                w.write_all(&(out.len() as u32).to_le_bytes()).unwrap();
                w.write_all(&out).unwrap();
                kept += 1;
            }
            r.summary(&format!("emit seed {}: {kept} records written", o.seed));
        }
        "one" => {
            let mut r = Runner::new(&o);
            let mut rng = src::Rng::new(case_seed(o.seed, o.index));
            let c = Gen::generate(&r.env, &mut rng);
            println!("{c:#?}");
            let p = model::predict(&r.r, &c);
            println!("model: {} abort={:?} r0={} cu={}", p.why, p.abort, p.r0, p.cu);
            let bytes = pb::context(&c).encode_to_vec();
            if let Some(a) = r.agave.as_mut() { println!("agave: {:?}", a.run(&bytes)); }
            if let Some(f) = r.fd.as_mut() { println!("firedancer: {:?}", f.run(&bytes)); }
            println!("model effects: {:?}", model::effects(&p, &c, r.detail));
            if let Some(dir) = &o.save { std::fs::write(format!("{dir}/one-{}-{}.ctx", o.seed, o.index), &bytes).unwrap(); }
        }
        "budget" => {
            let mut r = Runner::new(&o);
            for params in [0u64, 1] {
                for endian in [0u64, 1] {
                    for n in 0..=13u64 {
                        let price = model::cost(n);
                        let top = if n == 13 { 3 } else { price + 1 };
                        for cu in 0..=top {
                            let mut c = plain(&r.env, n, params, endian, true);
                            c.cu = cu;
                            if endian == 0 && cu + 1 >= price && n <= 12 {
                                r.force_next = Some(format!("budget p{params} n{n} cu {} the price", match cu + 1 - price { 0 => "one below", 1 => "exactly", _ => "one above" }));
                            }
                            r.check(&c, &format!("budget-p{params}-e{endian}-n{n}-cu{cu}"));
                        }
                    }
                }
            }
            r.summary("every budget from 0 to the price + 1, n = 0 to 13, both parameter sets, both byte orders, gate on");
        }
        "params" => {
            let mut r = Runner::new(&o);
            let mut vals: Vec<u64> = (0..=65536).collect();
            for k in 0..64 {
                for d in [-1i64, 0, 1] {
                    vals.push((1u64 << k).wrapping_add(d as u64));
                }
            }
            for k in 0..65536u64 {
                vals.push(u64::MAX - k);
                vals.push((1u64 << 32) + k);
                vals.push((k << 32) | 1);
                vals.push((k << 48) | 1);
            }
            let mut rng = src::Rng::new(o.seed);
            for _ in 0..100_000 {
                vals.push(rng.next_u64());
            }
            vals.sort_unstable();
            vals.dedup();
            let n = vals.len();
            for (i, v) in vals.iter().enumerate() {
                let gate = i % 2 == 0;
                let c = plain(&r.env, 2, *v, (i as u64 >> 1) % 2, gate);
                r.check(&c, &format!("params-{v:#x}-gate{gate}"));
                let c = plain(&r.env, 2, 1, *v, true);
                r.check(&c, &format!("endian-{v:#x}"));
                let c = plain(&r.env, 2, *v, *v, !gate);
                r.check(&c, &format!("both-{v:#x}-gate{}", !gate));
            }
            r.summary(&format!("{n} values of parameters, each also as endianness, and both at once"));
        }
        "edge" => {
            // The cases the proposal's Conformance section lists, built one by one, each checked on
            // both clients and the model and kept as a fixture with a name that says what it is.
            let mut r = Runner::new(&o);
            let bls_r = field::from_hex(refhash::BLS_R);
            let bn_p = field::from_hex(refhash::BN_P);
            let one: field::U = [1, 0, 0, 0];
            let be = |x: &field::U| field::to_be(x).to_vec();
            let set_in = |c: &mut Case, i: usize, b: &[u8]| c.heap[512 + 32 * i..512 + 32 * i + b.len().min(32)].copy_from_slice(&b[..b.len().min(32)]);
            let set_desc = |c: &mut Case, i: usize, addr: u64, len: u64| {
                c.heap[16 * i..16 * i + 8].copy_from_slice(&addr.to_le_bytes());
                c.heap[16 * i + 8..16 * i + 16].copy_from_slice(&len.to_le_bytes());
            };
            let unmapped = 0x5_0000_0000u64;
            let mut cases: Vec<(String, Case)> = vec![];
            // the value 1, gate on and off, every input count, both byte orders; and BN254 with the gate off
            for gate in [true, false] {
                for n in 0..=12u64 {
                    for endian in [0u64, 1] {
                        cases.push((format!("grid parameters=1 gate {} n={n} {}", if gate { "on" } else { "off" }, if endian == 1 { "le" } else { "be" }), plain(&r.env, n, 1, endian, gate)));
                    }
                    if !gate {
                        cases.push((format!("grid parameters=0 gate off n={n} be"), plain(&r.env, n, 0, 0, false)));
                    }
                }
            }
            let base = || plain(&r.env, 2, 1, 0, true);
            let mut c = base(); set_in(&mut c, 0, &[0; 32]); set_in(&mut c, 1, &be(&field::sub(&bls_r, &one))); cases.push(("edge inputs 0 and r-1 hash".into(), c));
            let mut c = base(); set_in(&mut c, 0, &be(&bls_r)); cases.push(("edge input r returns 1".into(), c));
            let mut c = base(); set_in(&mut c, 0, &[0xff; 32]); cases.push(("edge input 2^256-1 returns 1".into(), c));
            for len in [0u64, 31, 33] {
                let mut c = base(); set_desc(&mut c, 0, case::MM_HEAP + 512, len); cases.push((format!("edge input of {len} bytes returns 1"), c));
            }
            let mut c = base(); c.regs[4] = 0; c.regs[3] = unmapped; cases.push(("edge zero inputs and descriptors unmapped returns 1".into(), c));
            let mut c = base(); c.regs[4] = 0; c.regs[5] = unmapped; cases.push(("edge zero inputs and output unmapped aborts".into(), c));
            let mut c = base(); c.cu = model::cost(2); cases.push(("edge budget exactly the cost hashes and leaves 0".into(), c));
            let mut c = base(); c.cu = model::cost(2) - 1; cases.push(("edge budget one unit below the cost".into(), c));
            let between = field::add_raw(&bn_p, &[5, 0, 0, 0]).0;
            let mut c = base(); set_in(&mut c, 0, &be(&between)); cases.push(("edge value between the BN254 prime and r hashes with parameters=1".into(), c));
            let mut c = plain(&r.env, 2, 0, 0, true); set_in(&mut c, 0, &be(&between)); cases.push(("edge value between the BN254 prime and r returns 1 with parameters=0".into(), c));
            let mut c = base(); c.regs[3] = case::MM_HEAP + 1; cases.push(("edge descriptors misaligned upgradeable loader aborts".into(), c));
            let mut c = base(); c.loader = case::b58(case::LOADER_V1);
            let h = c.heap.clone(); c.heap[1..].copy_from_slice(&h[..h.len() - 1]); c.regs[3] = case::MM_HEAP + 1; cases.push(("edge descriptors misaligned deprecated loader hashes".into(), c));
            let mut c = base(); c.regs[5] = case::MM_HEAP + 512; cases.push(("edge output overlaps an input".into(), c));
            let mut c = base(); c.regs[5] = case::MM_HEAP + 8; cases.push(("edge output overlaps the descriptors".into(), c));
            let mut c = base(); set_desc(&mut c, 1, case::MM_HEAP + 512, 32); cases.push(("edge the same input twice".into(), c));
            let mut c = base(); c.regs[5] = case::MM_PROGRAM; c.sbpf = 2; c.rodata = vec![9; 64]; cases.push(("edge output read-only aborts".into(), c));
            let mut c = base(); c.regs[5] = case::MM_STACK + case::STACK_SIZE - 31; cases.push(("edge output crosses the end of the stack aborts".into(), c));
            let mut c = base(); set_desc(&mut c, 1, case::MM_HEAP + 32 * 1024 - 16, 32); cases.push(("edge an input crosses the end of the heap aborts".into(), c));
            let mut c = base(); set_desc(&mut c, 0, case::MM_HEAP + 512, 1u64 << 63); cases.push(("edge input length 2^63 aborts".into(), c));
            // two faults
            let mut c = base(); c.regs[2] = 2; c.regs[4] = 13; cases.push(("two faults endianness 2 and 13 inputs".into(), c));
            let mut c = base(); c.regs[1] = 2; c.regs[2] = 2; cases.push(("two faults parameters 2 and endianness 2".into(), c));
            let mut c = base(); c.regs[4] = 13; c.regs[5] = unmapped; c.cu = 0; cases.push(("two faults 13 inputs and no budget".into(), c));
            let mut c = base(); c.cu = model::cost(2) - 1; c.regs[5] = unmapped; cases.push(("two faults budget one below and output unmapped".into(), c));
            let mut c = base(); c.regs[5] = unmapped; set_desc(&mut c, 0, unmapped, 32); cases.push(("two faults output unmapped and input unmapped".into(), c));
            let mut c = base(); set_desc(&mut c, 0, unmapped, 32); set_in(&mut c, 1, &be(&bls_r)); cases.push(("two faults input 0 unmapped and input 1 = r".into(), c));
            let mut c = base(); set_in(&mut c, 0, &be(&bls_r)); set_desc(&mut c, 1, unmapped, 32); cases.push(("two faults input 0 = r and input 1 unmapped".into(), c));
            let mut c = base(); set_desc(&mut c, 0, case::MM_HEAP + 512, 31); set_in(&mut c, 1, &be(&bls_r)); cases.push(("two faults input 0 of 31 bytes and input 1 = r".into(), c));
            let mut c = base(); c.regs[1] = (1u64 << 32) | 1; cases.push(("parameters 2^32+1 aborts".into(), c));
            let mut c = base(); c.regs[2] = (1u64 << 32) | 1; cases.push(("endianness 2^32+1 aborts".into(), c));
            // an account grows on the write check of the output, also when the call then returns 1
            for (valid, name) in [(true, "hashes into it"), (false, "then returns 1")] {
                let mut c = base();
                c.accts.push(case::Acct { key: { let mut k = [3u8; 32]; k[1] = 0xac; k }, owner: c.program_id, lamports: 1, data: vec![0x11; 64], executable: false });
                c.metas.push((0, true, false));
                let l = mem::layout(&c);
                c.regs[5] = case::MM_INPUT + l.data_off[0] + 64 + 8;
                if !valid { set_in(&mut c, 0, &be(&bls_r)); }
                cases.push((format!("edge output past the data of a writable account grows it and {name}"), c));
            }
            for (name, c) in cases {
                r.force_next = Some(name.clone());
                let p = r.check(&c, &name);
                r.force_next = None;
                println!("{} {name}", if p.is_empty() { "OK  " } else { "FAIL" });
            }
            r.summary("the cases of the Conformance section, one by one");
        }
        "info" => {
            // What each fixture is, read from the file itself: parameters (r1), endianness (r2), input
            // count (r4), whether it turns the gate on, and the expected effects it holds.
            let gate = case::feature_id(case::GATE);
            println!("file parameters endianness n gate error error_kind r0 cu_avail input_regions heap_hash stack_hash rodata_hash");
            for f in &o.files {
                let fx = SyscallFixture::decode(std::fs::read(f).unwrap().as_slice()).unwrap();
                let i = fx.input.unwrap_or_default();
                let vm = i.vm_ctx.unwrap_or_default();
                let on = i.instr_ctx.as_ref().and_then(|c| c.features.as_ref()).is_some_and(|fs| fs.features.contains(&gate));
                let e = fx.output.unwrap_or_default();
                println!("{} {:#x} {:#x} {:#x} {} {} {} {} {} {} {:016x} {:016x} {:016x}", f.rsplit('/').next().unwrap(), vm.r1, vm.r2, vm.r4, if on { "on" } else { "off" }, e.error, e.error_kind, e.r0, e.cu_avail, e.input_data_regions.len(), e.heap_hash, e.stack_hash, e.rodata_hash);
            }
        }
        "replay" => {
            let mut r = Runner::new(&o);
            let mut bad = 0;
            for f in &o.files {
                let b = std::fs::read(f).unwrap();
                let (ctx, want) = match SyscallFixture::decode(b.as_slice()) {
                    Ok(fx) if fx.input.is_some() => (fx.input.unwrap(), fx.output),
                    _ => (SyscallContext::decode(b.as_slice()).unwrap(), None),
                };
                let bytes = ctx.encode_to_vec();
                let a = r.agave.as_mut().and_then(|l| l.run(&bytes));
                let fe = r.fd.as_mut().and_then(|l| l.run(&bytes));
                let ok = match (&a, &fe, &want) {
                    (Some(a), Some(f), Some(w)) => a == w && f == w,
                    (Some(a), Some(f), None) => a == f,
                    (Some(a), None, Some(w)) => a == w,
                    (None, Some(f), Some(w)) => f == w,
                    _ => false,
                };
                if !ok {
                    bad += 1;
                }
                println!("{} {f}{}", if ok { "OK  " } else { "FAIL" }, match (&a, &fe) {
                    (Some(a), Some(f)) if !ok => format!(" | agave vs firedancer: {}", diff(a, f)),
                    _ => String::new(),
                });
            }
            println!("SUMMARY replay: {} of {} pass", o.files.len() - bad, o.files.len());
        }
        _ => {
            eprintln!("usage: see the top of src/main.rs");
            std::process::exit(2);
        }
    }
}
