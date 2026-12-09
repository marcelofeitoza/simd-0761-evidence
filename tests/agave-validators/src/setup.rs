//! Makes everything the tests need in the work folder: sources, keys, four builds, the probe program.
//!   U  Agave 5426d0ee as it is
//!   P  with the three patches and a throwaway feature key, so that it can be activated
//!   N  control: P without the three lines of the gate (ledger tool only)
//!   W  control: P with one wrong digit in one constant (ledger tool only)
//! Every build has a target folder of its own. Cargo gives the same crate in two copies of a
//! workspace the same identity, so in a shared folder U would silently reuse crates of P.
use crate::cluster::{read_key, write_key};
use solana_keypair::Keypair;
use solana_signer::Signer;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const AGAVE: &str = "5426d0eec802b30661120a70fe3d48c7e0518434";
const SDK: &str = "916c242ffb0dd7318de6ff6b8996bf13aceb50ae";
const PLACEHOLDER: &str = "EqxSSjYTcCk14ue5Q7pZKkgPAxePHJz23kJazY4nqeRU";
const GATE: &str = "        if parameters == 1 && !invoke_context.get_feature_set().enable_poseidon_bls12_381 {
            return Err(poseidon::PoseidonSyscallError::InvalidParameters.into());
        }
";
/// a constant of the last round of the 12-input hash
const CONSTANT: &str = "0x4aa40fe16bb7bf8206d7018d2a32aa2269d277d36eb08ebe11e5c42da1276579";

fn sh(dir: &Path, program: &str, args: &[&str], env: &[(&str, &str)]) {
    println!("({}) {program} {}", dir.file_name().unwrap_or_default().to_string_lossy(), args.join(" "));
    let mut c = Command::new(program);
    c.args(args).current_dir(dir).envs(env.iter().copied());
    // this process was started by cargo: the builds must not inherit that
    for (k, _) in std::env::vars() {
        if (k.starts_with("CARGO") || k.starts_with("RUST")) && !k.ends_with("_HOME") {
            c.env_remove(&k);
        }
    }
    for (k, v) in env {
        c.env(k, v);
    }
    assert!(c.status().expect(program).success(), "{program} failed");
}

/// Replace text that must be in the file exactly once.
fn change(file: PathBuf, from: &str, to: &str) {
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(text.matches(from).count(), 1, "{}: {from}", file.display());
    fs::write(&file, text.replace(from, to)).unwrap();
}

fn fetch(dir: &Path, url: &str, commit: &str) {
    fs::create_dir_all(dir).unwrap();
    sh(dir, "git", &["init", "-q"], &[]);
    sh(dir, "git", &["fetch", "-q", "--depth", "1", url, commit], &[]);
    sh(dir, "git", &["checkout", "-q", "FETCH_HEAD"], &[]);
}

pub fn sources(top: &Path, work: &Path) {
    let src = work.join("src");
    for d in ["src", "keys", "home", "sbf", "bin/u", "bin/p", "bin/n", "bin/w"] {
        fs::create_dir_all(work.join(d)).unwrap();
    }
    let key = work.join("keys/feature.json");
    if !key.exists() {
        write_key(&key, &Keypair::new());
    }
    let feature = read_key(&key).unwrap().pubkey().to_string();
    let patches = top.join("simd-poseidon-bls-minimal/agave/final/patches");
    let patch = |n: &str| patches.join(n).display().to_string();

    fetch(&src.join("sdk"), "https://github.com/anza-xyz/solana-sdk", SDK);
    sh(&src.join("sdk"), "git", &["apply", &patch("2-solana-sdk-916c242f.patch")], &[]);
    // solana-poseidon 6.0.0 is not published: this copy stands in for it
    change(src.join("sdk/poseidon/Cargo.toml"), "version = \"5.0.1\"", "version = \"6.0.0\"");
    sh(&src, "cp", &["-R", "sdk", "sdk-w"], &[]);
    change(src.join("sdk-w/poseidon/src/bls12381_x5.rs"), CONSTANT, &format!("{}8", &CONSTANT[..CONSTANT.len() - 1]));

    fetch(&src.join("agave-u"), "https://github.com/anza-xyz/agave", AGAVE);
    sh(&src, "cp", &["-R", "agave-u", "agave-p"], &[]);
    let p = src.join("agave-p");
    sh(&p, "git", &["apply", &patch("1-agave-5426d0ee-gate.patch"), &patch("3-agave-5426d0ee-bump.patch")], &[]);
    // nobody holds a key for the placeholder id, so this test puts its own in
    change(p.join("feature-set/src/lib.rs"), PLACEHOLDER, &feature);
    change(p.join("Cargo.toml"), "[patch.crates-io]\n", "[patch.crates-io]\nsolana-poseidon = { path = \"../sdk/poseidon\" }\n");
    sh(&src, "cp", &["-R", "agave-p", "agave-n"], &[]);
    change(src.join("agave-n/syscalls/src/lib.rs"), GATE, "");
    println!("sources ready, feature {feature}");
}

pub fn builds(top: &Path, work: &Path) {
    let src = work.join("src");
    let tools = Command::new("xcode-select").arg("-p").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    // macOS: rocksdb's build script needs libclang
    let clang = format!("{tools}/usr/lib:{tools}/Toolchains/XcodeDefault.xctoolchain/usr/lib");
    let cargo = |dir: &Path, target: &str, args: &[&str]| {
        let t = work.join(target).display().to_string();
        sh(dir, "cargo", args, &[("CARGO_TARGET_DIR", &t), ("DYLD_FALLBACK_LIBRARY_PATH", &clang)]);
    };
    let keep = |target: &str, kind: &str, bins: &[&str]| {
        for b in bins {
            fs::copy(work.join(target).join("release").join(b), work.join("bin").join(kind).join(b)).unwrap();
        }
    };
    const BUILD: [&str; 7] = ["+1.98.1", "build", "--release", "--locked", "--ignore-rust-version", "-j", "10"];
    const UPDATE: [&str; 5] = ["+1.98.1", "update", "--ignore-rust-version", "-p", "solana-poseidon"];
    let with = |a: &[&'static str], b: &[&'static str]| -> Vec<&'static str> { a.iter().chain(b).copied().collect() };

    cargo(&src.join("agave-u"), "target-u", &with(&BUILD, &["-p", "agave-validator", "-p", "solana-genesis", "--bin", "agave-validator", "--bin", "solana-genesis"]));
    keep("target-u", "u", &["agave-validator", "solana-genesis"]);
    cargo(&src.join("agave-p"), "target-p", &UPDATE);
    cargo(&src.join("agave-p"), "target-p", &with(&BUILD, &["-p", "agave-validator", "-p", "solana-cli", "-p", "solana-keygen", "--bin", "agave-validator", "--bin", "solana", "--bin", "solana-keygen"]));
    keep("target-p", "p", &["agave-validator", "solana", "solana-keygen"]);

    // the ledger tool lives in a workspace of its own
    for (kind, source, sdk) in [("u", "agave-u", ""), ("p", "agave-p", "sdk"), ("n", "agave-n", "sdk"), ("w", "agave-p", "sdk-w")] {
        let dir = src.join(source).join("dev-bins");
        let target = format!("target-{kind}-dev");
        let config = format!("patch.crates-io.solana-poseidon.path=\"{}\"", src.join(sdk).join("poseidon").display());
        let extra: Vec<&str> = if sdk.is_empty() { vec![] } else { vec!["--config", &config] };
        if !sdk.is_empty() && kind != "w" {
            cargo(&dir, &target, &[&UPDATE[..], &extra].concat());
        }
        cargo(&dir, &target, &[&BUILD[..], &extra, &["-p", "agave-ledger-tool", "--bin", "agave-ledger-tool"]].concat());
        keep(&target, kind, &["agave-ledger-tool"]);
    }
    let out = work.join("sbf").display().to_string();
    sh(&top.join("simd-poseidon-bls-validator/program"), "cargo", &["build-sbf", "--sbf-out-dir", &out], &[("CARGO_TARGET_DIR", &work.join("target-sbf").display().to_string())]);
}
