//! agave-edge: what the validator test of simd-poseidon-bls-validator did not show, on Linux x86-64.
//!   edge a|b   loaders v1 to v4, sBPF v0 to v3, CPI at every depth with return data, memory regions,
//!              simulation and preflight, programs deployed and upgraded before the boundary and called
//!              after it. b: another feature that changes the program runtime environment activates at
//!              the same boundary, so the program cache is rebuilt there.
//!   snap       restarts from snapshots before, across and after activation; nodes that join late from
//!              a downloaded snapshot, and of the other builds as controls
//!   big        7 validators, more than 5,000 slots, delay and loss between them (tc netem); big control: all P
//!   fork       the leader of the first slot of the new epoch cut off: a fork at activation
//! Builds: EDGE_BUILDS (default ~/shared/agave) with U, P, N, W; the feature key is P/feature-keypair.json.
//! EDGE_WORK (default ~/agave-edge/work): keys, ledgers. Every PASS or FAIL line is also in logs/<test>.log.
#![allow(dead_code)]
mod big;
mod edge;
mod fork;
mod net;
#[path = "../../top/simd-poseidon-bls-validator/src/probe.rs"]
mod probe;
#[path = "../../top/simd-poseidon-bls-validator/src/refhash.rs"]
mod refhash;
mod rpc;
mod snap;
mod traffic;

use net::Build;
use solana_keypair::Keypair;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
    time::Instant,
};

pub struct Env {
    pub work: PathBuf,
    pub top: PathBuf,
    pub sbf: PathBuf,
    pub u: Build,
    pub p: Build,
    pub n: Build,
    pub w: Build,
    pub feature: Keypair,
    pub simd_0500: String,
    pub feature_source: PathBuf,
    pub reference: refhash::Reference,
    log: Mutex<fs::File>,
    score: Mutex<(u32, u32)>,
    start: Instant,
}

impl Env {
    fn new(name: &str) -> Env {
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        let here = fs::canonicalize(env!("CARGO_MANIFEST_DIR")).unwrap();
        let top = here.parent().unwrap().join("top");
        let builds = PathBuf::from(std::env::var("EDGE_BUILDS").unwrap_or(home.join("shared/agave").display().to_string()));
        let work = PathBuf::from(std::env::var("EDGE_WORK").unwrap_or(home.join("agave-edge/work").display().to_string()));
        fs::create_dir_all(&work).unwrap();
        let logs = here.parent().unwrap().join("logs");
        fs::create_dir_all(&logs).unwrap();
        let b = |l: &str| Build { name: l.into(), dir: builds.join(l).join("bin") };
        let feature = net::read_key(&builds.join("P/feature-keypair.json")).expect("P/feature-keypair.json");
        // the id of SIMD-0500, from the feature list of the untouched source
        // EDGE_FEATURE_SOURCE: the untouched feature list of the build under test
        let feature_source = PathBuf::from(std::env::var("EDGE_FEATURE_SOURCE").unwrap_or(home.join("agave-edge/vt/src/agave-u/feature-set/src/lib.rs").display().to_string()));
        let source = fs::read_to_string(&feature_source).unwrap();
        let simd_0500 = feature_id(&source, "disable_sbpf_v0_v1_v2_deployment");
        let reference = refhash::Reference::load(&fs::read_to_string(top.join("simd-poseidon-bls-doc/v5/assets/bls12381_x5_params.txt")).unwrap());
        Env {
            // EDGE_SBF: another folder of test programs (sbf-nm for a feature set without sol_remaining_compute_units)
            sbf: std::env::var("EDGE_SBF").map(PathBuf::from).unwrap_or(home.join("agave-edge/sbf")),
            work,
            top,
            u: b("U"),
            p: b("P"),
            n: b("N"),
            w: b("W"),
            feature,
            simd_0500,
            feature_source,
            reference,
            log: Mutex::new(fs::File::create(logs.join(format!("{name}.log"))).unwrap()),
            score: Mutex::new((0, 0)),
            start: Instant::now(),
        }
    }
    pub fn say(&self, s: &str) {
        let mut s = s.replace(&self.work.display().to_string(), "<work>");
        if let Ok(home) = std::env::var("HOME") {
            s = s.replace(&home, "~");
        }
        println!("{s}");
        writeln!(self.log.lock().unwrap(), "{s}").unwrap();
    }
    pub fn head(&self, s: &str) {
        self.say(&format!("\n#### {s} ({} s)", self.start.elapsed().as_secs()));
    }
    pub fn check(&self, name: &str, ok: bool, detail: &str) -> bool {
        self.say(&format!("{} {name} | {detail}", if ok { "PASS" } else { "FAIL" }));
        let mut g = self.score.lock().unwrap();
        if ok {
            g.0 += 1;
        } else {
            g.1 += 1;
        }
        ok
    }
    /// Run a program with HOME in the work folder, so that no key or configuration of the user is read.
    pub fn run(&self, program: &Path, args: &[&str]) -> Result<String, String> {
        let o = Command::new(program).env("HOME", self.work.join("home")).args(args).output().map_err(|e| format!("{}: {e}", program.display()))?;
        let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        if o.status.success() {
            Ok(text)
        } else {
            Err(format!("{} {}: {text}", program.display(), args.join(" ")))
        }
    }
}

pub fn feature_id(source: &str, module: &str) -> String {
    let after = source.split(&format!("pub mod {module} {{")).nth(1).unwrap_or_else(|| panic!("no feature {module}"));
    after.split('"').nth(1).unwrap().to_string()
}

fn test(name: &str, f: impl Fn(&Env) -> Result<(), String>) -> bool {
    // EDGE_TAG is appended to the name of the log, to tell runs of other builds apart
    let name = &format!("{name}{}", std::env::var("EDGE_TAG").unwrap_or_default());
    let env = Env::new(name);
    for b in [&env.u, &env.p, &env.n, &env.w] {
        let v = env.run(&b.bin("agave-validator"), &["--version"]).unwrap_or_default();
        env.say(&format!("{}: {}", b.name, v.trim()));
    }
    env.say(&format!("machine: {}", net::sh("nproc; uname -srm; grep -m1 'model name' /proc/cpuinfo; cut -d' ' -f1-3 /proc/loadavg").unwrap_or_default().replace('\n', " | ")));
    if let Err(e) = f(&env) {
        env.check("the run", false, &e);
    }
    let (pass, fail) = *env.score.lock().unwrap();
    env.say(&format!("\nRESULT: {pass} PASS, {fail} FAIL, {} s", env.start.elapsed().as_secs()));
    fail == 0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a = |i: usize| args.get(i).map(|s| s.as_str()).unwrap_or("");
    let ok = match a(0) {
        "edge" => test(&format!("edge-{}", a(1)), |env| edge::run(env, a(1) == "b")),
        "snap" => test("snap", snap::run),
        "big" => test(if a(1) == "control" { "big-control" } else { "big" }, |env| big::run(env, a(1) == "control")),
        "fork" => test(&format!("fork-{}", a(1)), |env| fork::run(env, a(1))),
        "stall" => test(&format!("stall-{}", a(1)), |env| snap::stall(env, a(1))),
        "upgrade" => test("upgrade", snap::upgrade),
        other => panic!("unknown command {other:?}"),
    };
    std::process::exit(if ok { 0 } else { 1 });
}
