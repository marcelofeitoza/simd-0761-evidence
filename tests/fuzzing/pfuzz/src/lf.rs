//! Coverage-guided mode: libFuzzer mutates the bytes that drive the generator; the coverage
//! comes from the two clients' libraries, built with coverage instrumentation and loaded
//! before fuzzing starts. Any difference between Agave, Firedancer and the model aborts,
//! so libFuzzer keeps the input as a crash file.
//!   PF_AGAVE=agave.so PF_FD=fd.so [PF_DETAIL=1] pfuzz-lf [libFuzzer flags] corpus/
#![no_main]

mod case;
mod field;
mod mem;
mod model;
mod pb;
mod refhash;
mod src;

use prost::Message;
use std::sync::{Mutex, OnceLock};

struct St {
    r: refhash::Ref,
    a: Option<pb::Lib>,
    f: Option<pb::Lib>,
    env: case::Env,
    detail: bool,
}

static ST: OnceLock<Mutex<St>> = OnceLock::new();

fn st() -> &'static Mutex<St> {
    ST.get_or_init(|| {
        let a = std::env::var("PF_AGAVE").ok().map(|p| pb::Lib::load(&p));
        let f = std::env::var("PF_FD").ok().map(|p| pb::Lib::load(&p));
        let mut env = case::Env::default();
        let (h, s) = f.as_ref().and_then(|l| l.features()).expect("PF_FD is needed for the feature lists");
        env.hardcoded = h;
        env.supported = s;
        Mutex::new(St { r: refhash::Ref::new(), a, f, env, detail: std::env::var("PF_DETAIL").is_ok() })
    })
}

libfuzzer_sys::fuzz_target!(init: { let _ = st(); }, |data: &[u8]| {
    let mut g = st().lock().unwrap();
    let mut s = src::Bytes { d: data, i: 0 };
    let c = case::Gen::generate(&g.env, &mut s);
    let bytes = pb::context(&c).encode_to_vec();
    if let Ok(path) = std::env::var("PF_LAST") {
        let _ = std::fs::write(&path, &bytes); // the input in flight, in case a library crashes
    }
    let p = model::predict(&g.r, &c);
    let m = model::effects(&p, &c, g.detail);
    let a = g.a.as_mut().map(|l| l.run(&bytes));
    let f = g.f.as_mut().map(|l| l.run(&bytes));
    let mut bad = vec![];
    if let Some(a) = &a {
        if a.as_ref() != Some(&m) {
            bad.push(format!("Agave != model: {a:?} vs {m:?}"));
        }
    }
    if let Some(f) = &f {
        if f.as_ref() != Some(&m) {
            bad.push(format!("Firedancer != model: {f:?} vs {m:?}"));
        }
    }
    if let (Some(a), Some(f)) = (&a, &f) {
        if a != f {
            bad.push("Agave != Firedancer".into());
        }
    }
    if !bad.is_empty() {
        // Firedancer traps SIGABRT, so libFuzzer may not get to write the crash file: write it here
        if let Ok(dir) = std::env::var("PF_ARTIFACTS") {
            use sha2::Digest;
            let h: String = sha2::Sha256::digest(data).iter().take(10).map(|x| format!("{x:02x}")).collect();
            let _ = std::fs::write(format!("{dir}/diff-{h}.bin"), data);
            let _ = std::fs::write(format!("{dir}/diff-{h}.txt"), format!("{}: {}\n", p.why, bad.join(" || ")));
            let _ = std::fs::write(format!("{dir}/diff-{h}.ctx"), &bytes);
        }
        panic!("DIFFERENCE ({}): {}", p.why, bad.join(" || "));
    }
});
