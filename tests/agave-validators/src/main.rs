//! Tests of `sol_poseidon` over BLS12-381 on real Agave validators, on this machine only.
//!   setup          sources, patches, builds (about 22 minutes, once)
//!   all            every test
//!   single         one patched validator: tests 1, 2, 3, 4, 7, and the replay of its ledger
//!   mixed ppu|uup  three validators, patched and unpatched: test 5, then 6
//!   stop           stop validators a killed run left behind
//! VT_WORK is the folder for sources, builds, keys and ledgers. Every PASS or FAIL line is also in
//! logs/<test>.log. See README.md.
#![allow(dead_code)]
mod cluster;
mod flow;
mod mixed;
mod probe;
mod refhash;
mod rpc;
mod setup;
mod single;

// The test circuit, the proofs and the reference tree of the payment test program.
#[path = "../payment-program/harness/src/circuit.rs"]
mod circuit;
#[path = "../payment-program/harness/src/kit.rs"]
mod kit;
#[path = "../payment-program/harness/src/poseidon.rs"]
mod poseidon;
#[path = "../payment-program/harness/src/tree.rs"]
mod tree;

use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::Mutex,
    time::Instant,
};

pub struct Run {
    /// the folder that holds this test and its siblings
    pub top: PathBuf,
    /// binaries, ledgers and keys
    pub work: PathBuf,
    pub simd_0500: String,
    log: Mutex<fs::File>,
    score: Mutex<(u32, u32)>,
    start: Instant,
}

impl Run {
    fn new(name: &str) -> Run {
        let here = fs::canonicalize(env!("CARGO_MANIFEST_DIR")).unwrap();
        let work = fs::canonicalize(std::env::var("VT_WORK").expect("VT_WORK")).unwrap();
        fs::create_dir_all(here.join("logs")).unwrap();
        let source = fs::read_to_string(work.join("src/agave-u/feature-set/src/lib.rs")).expect("run setup first");
        let after = source.split(&format!("pub mod {} {{", cluster::SIMD_0500)).nth(1).unwrap();
        let simd_0500 = after.split('"').nth(1).unwrap().to_string();
        Run { top: here.parent().unwrap().into(), log: Mutex::new(fs::File::create(here.join(format!("logs/{name}.log"))).unwrap()), work, simd_0500, score: Mutex::new((0, 0)), start: Instant::now() }
    }
    pub fn say(&self, s: &str) {
        let mut s = s.replace(&self.work.display().to_string(), "<work>").replace(&self.top.display().to_string(), "..");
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
    pub fn remember_pid(&self, pid: u32) {
        let mut f = fs::OpenOptions::new().create(true).append(true).open(self.work.join("pids")).unwrap();
        writeln!(f, "{pid}").unwrap();
    }
}

/// One test with a log of its own. Returns whether everything passed.
fn test(name: &str, f: impl Fn(&Run) -> Result<(), String>) -> bool {
    let run = Run::new(name);
    for kind in [cluster::Kind::U, cluster::Kind::P] {
        let v = cluster::output(&run, kind, "agave-validator", &["--version"]).unwrap_or_default();
        run.say(&format!("{kind:?}: {}", v.trim()));
    }
    if let Err(e) = f(&run) {
        run.check("the run", false, &e);
    }
    let (pass, fail) = *run.score.lock().unwrap();
    run.say(&format!("\nRESULT: {pass} PASS, {fail} FAIL, {} s", run.start.elapsed().as_secs()));
    fail == 0
}

/// Stop validators of this work folder that a killed run left behind.
fn stop() {
    let work = fs::canonicalize(std::env::var("VT_WORK").expect("VT_WORK")).unwrap();
    for pid in fs::read_to_string(work.join("pids")).unwrap_or_default().lines() {
        let o = std::process::Command::new("ps").args(["-o", "command=", "-p", pid]).output().unwrap();
        if String::from_utf8_lossy(&o.stdout).contains(&work.join("bin").display().to_string()) {
            println!("stopping {pid}");
            let _ = std::process::Command::new("kill").arg(pid).status();
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a = |i: usize| args.get(i).map(|s| s.as_str()).unwrap_or("");
    let work = fs::canonicalize(std::env::var("VT_WORK").expect("VT_WORK")).unwrap();
    let top = fs::canonicalize(env!("CARGO_MANIFEST_DIR")).unwrap().parent().unwrap().to_path_buf();
    let single = || test("single", single::run);
    let mixed = |which: &str| test(&format!("mixed-{which}"), |run| mixed::run(run, which));
    let ok = match a(0) {
        "sources" => {
            setup::sources(&top, &work);
            true
        }
        "setup" => {
            setup::sources(&top, &work);
            setup::builds(&top, &work);
            true
        }
        "single" => single(),
        "mixed" => mixed(a(1)),
        "all" => [single(), mixed("ppu"), mixed("uup")].iter().all(|x| *x),
        "stop" => {
            stop();
            true
        }
        other => panic!("unknown command {other:?}"),
    };
    std::process::exit(if ok { 0 } else { 1 });
}
