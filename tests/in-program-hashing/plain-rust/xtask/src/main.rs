//! The runner. One command (`./run.sh`) does everything and prints one table:
//!
//!   1. reads the pinned parameter block from disk, checks its sha256 against the pinned value
//!      and compares it with the prototype's table (read-only). A missing prototype folder is a
//!      FAILURE unless `./run.sh --allow-missing-prototype` is used; the mode is printed;
//!   2. regenerates program/src/consts.rs from the pinned block (`gen`, Rust);
//!   3. runs the host validation (`cargo test -p harness`): the on-chain sources against ark-ff;
//!   4. builds the program once per variant and per sBPF version (`cargo build-sbf`);
//!   5. executes every program file in mollusk-svm for 0, 1, 32, 33 and 64 chained hashes,
//!      asserts every output against the reference value, and finds by execution how many
//!      chained hashes fit in one 1,400,000 CU instruction;
//!   6. prints the table (gross and net compute units), a summary block and the limits of the
//!      measurement, writes results.log and table.txt.
//!
//! It spawns only `cargo` (including `cargo build-sbf`). No shell tools, no Python, no Node.
//!
//! Two runs are compared in two ways: every run prints `REPEAT CHECK` (the table against the one
//! the previous run wrote) and `LOG REPEAT CHECK` (the log against the previous log, without the
//! lines that hold the clock or free disk space); and src/bin/logdiff.rs compares two saved logs
//! line by line (`cargo +1.98.1 run --release -p xtask --bin logdiff -- <first> <second>`).
use ark_bls12_381::Fr;
use harness::{be_hex, dense_params, hash_dense, known_answers_wording, le32, read_params_unchecked, rnd_fr, sha256_hex, Dense, PARAMS_FILE, PARAMS_HEADER, PARAMS_SHA256};
use mollusk_svm::{program::loader_keys, result::ProgramResult, Mollusk};
use solana_instruction::Instruction;
use solana_pubkey::Pubkey;
use std::{
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// compute unit limit of one transaction: one "budget" in the table
const TX_CU: u64 = 1_400_000;
/// stop before a build when less than this is free on /
const MIN_FREE_BYTES: u64 = 6 << 30;
/// the only argument the runner accepts
const FLAG_ALLOW_MISSING: &str = "--allow-missing-prototype";
/// results.log of the run made before the safe variants got their own source files; this run's
/// compute units and outputs are compared with it line by line
const BASELINE_LOG: &str = "archive/2026-12-07-before-safe-split-results.log";
/// an archived trial run with the limb load written another way (see `trial_note`)
const TRIAL_DIR: &str = "archive/2026-12-07-trait-method-trial";
const TRIAL_LOG: &str = "archive/2026-12-07-trait-method-trial/results.log";
/// chain lengths reported in the table; every one is executed
const CHAINS: [u16; 4] = [1, 32, 33, 64];
const HOST_TOOLCHAIN: &str = "+1.98.1";
/// platform-tools release used for the sBPF v3 build (the default one cannot build v3)
const V3_TOOLS: &str = "v1.58";

struct Variant {
    name: &'static str,
    safety: &'static str,
    what: &'static str,
}
const VARIANTS: [Variant; 9] = [
    Variant { name: "v0e", safety: "safe", what: "none: ark-ff 0.6 field type, textbook schedule (untuned baseline)" },
    Variant { name: "v1a", safety: "safe", what: "hand-written 4x64 Montgomery multiply and dedicated square (u128 limb products), textbook schedule" },
    Variant { name: "v1b", safety: "safe", what: "v1a with each 64x64 limb product written as four 32x32 multiplies, textbook schedule" },
    Variant { name: "v2a", safety: "safe", what: "v1a + optimised constants (sparse partial rounds)" },
    Variant { name: "v2b", safety: "safe", what: "v1b + optimised constants (sparse partial rounds)" },
    Variant { name: "v3", safety: "safe", what: "9 limbs of 29 bits, lazy reduction, optimised constants (sparse partial rounds)" },
    Variant { name: "v4", safety: "unsafe", what: "v3 with volatile limb loads (read_volatile) so limbs are not spilled" },
    Variant { name: "v5s", safety: "safe", what: "5 limbs of 52 bits using the 64x64 high multiply, lazy reduction, optimised constants (sparse partial rounds)" },
    Variant { name: "v5", safety: "unsafe", what: "v5s with volatile limb loads (read_volatile)" },
];

struct Arch {
    name: &'static str,
    /// extra arguments for `cargo build-sbf`
    args: &'static [&'static str],
    /// value the ELF header's e_flags field must have
    e_flags: u32,
    /// built with the non-default platform-tools through a private SDK folder
    private_tools: bool,
}
const ARCHES: [Arch; 3] = [
    Arch { name: "v0", args: &[], e_flags: 0, private_tools: false },
    Arch { name: "v2", args: &["--arch", "v2"], e_flags: 2, private_tools: false },
    Arch { name: "v3", args: &["--arch", "v3"], e_flags: 3, private_tools: true },
];

/// What one program file measured. GROSS = compute units of the whole instruction. NET = gross
/// minus the empty instruction of the same program file.
struct Measured {
    /// CU of the empty instruction (entry and exit only)
    empty: u64,
    /// gross CU of the instruction with 0 hashes (parse, convert in and out, return)
    zero: u64,
    /// gross CU for 1, 32, 33, 64 chained hashes
    gross: [u64; 4],
    /// largest chain that ran inside one 1,400,000 CU instruction (found by execution)
    fit: u16,
    /// gross CU of the chain of fit + 1 hashes, the first that is over 1,400,000
    one_more: u64,
    /// gross CU of one hash of a second, different input pair
    alt_one: u64,
}
/// The same variant built with fat LTO and one codegen unit: 33 chained hashes only.
struct Lto {
    gross33: u64,
    empty: u64,
    bytes: u64,
}
impl Lto {
    fn net33(&self) -> u64 {
        self.gross33 - self.empty
    }
}
struct Row {
    variant: usize,
    arch: usize,
    bytes: u64,
    m: Measured,
    /// None if the link-time-optimised build failed
    lto: Option<Lto>,
}
impl Row {
    fn gross(&self, i: usize) -> u64 {
        self.m.gross[i]
    }
    fn net(&self, i: usize) -> u64 {
        self.m.gross[i] - self.m.empty
    }
    fn name(&self) -> &'static str {
        VARIANTS[self.variant].name
    }
    fn safe(&self) -> bool {
        VARIANTS[self.variant].safety == "safe"
    }
    /// every variant except the untuned ark-ff baseline
    fn hand_written(&self) -> bool {
        self.name() != "v0e"
    }
}
/// index into the CU arrays of the 33-hash chain
const I33: usize = 2;

struct Run {
    root: PathBuf,
    log: String,
    failures: Vec<String>,
}

impl Run {
    fn say(&mut self, s: &str) {
        println!("{s}");
        self.log.push_str(s);
        self.log.push('\n');
    }
    fn header(&mut self, s: &str) {
        self.say("");
        self.say(&format!("## {s}"));
    }
    fn fail(&mut self, what: String) {
        self.say(&format!("FAILED: {what}"));
        self.failures.push(what);
    }

    /// Spawns `cargo <args>` in `dir` with stdout and stderr merged and returns (success, lines).
    /// `path_prefix` is put in front of PATH for this one child process.
    fn cargo(&mut self, dir: &Path, args: &[String], path_prefix: Option<&Path>) -> (bool, Vec<String>) {
        let (reader, writer) = std::io::pipe().expect("pipe");
        let mut cmd = Command::new("cargo");
        cmd.args(args).current_dir(dir).stdin(Stdio::null()).stdout(writer.try_clone().unwrap()).stderr(writer);
        cmd.env("CARGO_TARGET_DIR", self.root.join("target"));
        // Do not leak this process' own cargo and rustup context into the nested build.
        for (k, _) in std::env::vars() {
            let drop = k == "RUSTUP_TOOLCHAIN" || k == "CARGO" || k == "RUSTC" || k == "RUSTDOC" || k == "RUSTC_WRAPPER" || k.starts_with("CARGO_PKG_") || k.starts_with("CARGO_BIN_") || k.starts_with("CARGO_CRATE_") || k.starts_with("CARGO_MANIFEST_") || k == "CARGO_PRIMARY_PACKAGE";
            if drop {
                cmd.env_remove(k);
            }
        }
        if let Some(p) = path_prefix {
            let old = std::env::var("PATH").unwrap_or_default();
            cmd.env("PATH", format!("{}:{old}", p.display()));
        }
        let mut child = cmd.spawn().expect("spawn cargo");
        drop(cmd); // closes our copies of the write end so the reader sees EOF
        // compiler output names files by absolute path: print them relative to the workspace folder
        let strip = format!("{}/", self.root.display());
        let lines: Vec<String> = BufReader::new(reader).lines().map(|l| l.unwrap_or_default().replace(&strip, &here(""))).collect();
        let ok = child.wait().expect("wait").success();
        (ok, lines)
    }
    /// `cargo` that must succeed; prints the lines selected by `keep`, or the tail on failure.
    fn cargo_checked(&mut self, dir: &Path, args: &[&str], keep: &[&str]) -> Vec<String> {
        let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        self.say(&format!("command (in {}): cargo {}", here(&rel(&self.root, dir)).trim_end_matches('/'), a.join(" ")));
        let (ok, lines) = self.cargo(dir, &a, None);
        for l in &lines {
            // libtest prints "test <name> ... " in front of a test's first output line
            let shown = l.split_once(" ... ").filter(|(head, _)| head.starts_with("test ")).map_or(l.as_str(), |(_, rest)| rest);
            // libtest's wall-clock time is the only part of its summary that differs between runs
            let shown = shown.split("; finished in ").next().unwrap_or(shown);
            if keep.iter().any(|k| shown.starts_with(k)) {
                self.say(shown);
            }
        }
        if !ok {
            for l in lines.iter().rev().take(40).rev() {
                self.say(&format!("    {l}"));
            }
            self.fail(format!("cargo {} exited with an error", a.join(" ")));
        }
        lines
    }
}

/// A path inside this folder the way every printed line writes it: relative to the workspace
/// folder that holds this spike and the prototype, e.g. `poseidon-bls-tuned-spike/run.sh`.
/// `here("")` is the folder name with a trailing slash.
fn here(rel: &str) -> String {
    if rel.is_empty() {
        format!("{}/", harness::here(""))
    } else {
        harness::here(rel)
    }
}

fn rel(root: &Path, p: &Path) -> String {
    let r = p.strip_prefix(root).unwrap_or(p).display().to_string();
    if r.is_empty() {
        ".".into()
    } else {
        r
    }
}

/// `num / den` with `decimals` digits after the point, rounded half up (never cut off).
fn ratio(num: u64, den: u64, decimals: u32) -> String {
    let scale = 10u128.pow(decimals);
    let q = (num as u128 * scale * 2 + den as u128) / (den as u128 * 2);
    let whole = commas((q / scale) as u64);
    if decimals == 0 {
        whole
    } else {
        format!("{whole}.{:0w$}", q % scale, w = decimals as usize)
    }
}
/// `part` as a percentage of `base`, two digits after the point, rounded half up.
fn percent(part: u64, base: u64) -> String {
    ratio(part * 100, base, 2)
}

fn free_bytes(path: &Path) -> u64 {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` is a valid NUL-terminated path and `s` is a valid out pointer.
    let rc = unsafe { libc::statvfs(c.as_ptr(), &mut s) };
    assert_eq!(rc, 0, "statvfs failed");
    s.f_bavail as u64 * s.f_frsize as u64
}

/// 1234567 -> "1,234,567"
fn commas(n: u64) -> String {
    let d = n.to_string();
    let mut out = String::new();
    for (i, ch) in d.chars().enumerate() {
        if i > 0 && (d.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// UTC date and time from the system clock, without any date library.
fn utc_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // civil-from-days (proleptic Gregorian calendar)
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC", rem / 3_600, rem % 3_600 / 60, rem % 60)
}

/// version of a package in Cargo.lock (first entry with that name)
fn locked_version(lock: &str, name: &str) -> String {
    let needle = format!("name = \"{name}\"");
    let mut lines = lock.lines();
    while let Some(l) = lines.next() {
        if l == needle {
            if let Some(v) = lines.next() {
                return v.trim_start_matches("version = ").trim_matches('"').to_string();
            }
        }
    }
    "not found".into()
}

fn files_under(dir: &Path, skip: &[&str], out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if skip.contains(&name.as_str()) {
            continue;
        }
        if p.is_dir() {
            files_under(&p, skip, out);
        } else {
            out.push(p);
        }
    }
}

/// run.sh passes its arguments on, so that `./run.sh --allow-missing-prototype` reaches the runner.
const RUN_SH: &str = "#!/bin/sh\nexec cargo +1.98.1 run --release --manifest-path \"$(dirname \"$0\")/Cargo.toml\" -p xtask -- \"$@\"\n";

/// Checks that this folder has no script in another language and that run.sh is exactly the
/// one-line exec of cargo.
fn rust_only_check(r: &mut Run) {
    let mut files = vec![];
    files_under(&r.root.clone(), &["target", "sbf-out", ".git"], &mut files);
    let banned = ["py", "sage", "js", "mjs", "cjs", "ts", "awk", "pl", "rb", "bash", "zsh"];
    let mut bad = vec![];
    let mut scripts = 0;
    for f in &files {
        let ext = f.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
        if banned.contains(&ext.as_str()) {
            bad.push(here(&rel(&r.root, f)));
        }
        if ext == "sh" {
            scripts += 1;
            let body = std::fs::read_to_string(f).unwrap_or_default();
            if rel(&r.root, f) != "run.sh" || body != RUN_SH {
                bad.push(format!("{} (a shell script other than the one-line run.sh)", here(&rel(&r.root, f))));
            }
        }
    }
    if bad.is_empty() {
        r.say(&format!(
            "RUST-ONLY ok: {} files in {} outside target and sbf-out; no file in another programming language; {scripts} shell file, {}, which is exactly one `exec cargo` line",
            files.len(),
            here("").trim_end_matches('/'),
            here("run.sh")
        ));
    } else {
        r.fail(format!("not Rust only: {}", bad.join(", ")));
    }
}

const PROTO_TABLE: &str = "simd-poseidon-bls-spike/vendor/solana-poseidon/src/bls12381_x5_params.txt";
const PROTO_ROUNDS: &str = "simd-poseidon-bls-spike/params/round_numbers.tsv";

/// Reads the pinned width-3 block from disk (now, not at compile time), checks its sha256 against
/// the pinned value and compares it with the prototype's files (read-only).
///
/// The prototype folder is expected next to this one. If one of its two files cannot be read the
/// run FAILS, unless `--allow-missing-prototype` was passed. Returns the sentence for the table.
fn params_check(r: &mut Run, allow_missing: bool) -> String {
    let (pinned, sha) = match read_params_unchecked() {
        Ok(x) => x,
        Err(e) => {
            r.fail(e);
            return "the pinned block could not be read".into();
        }
    };
    let header = pinned.lines().next().unwrap_or("");
    let (file, pin_src) = (here(PARAMS_FILE), here("harness/src/lib.rs"));
    r.say(&format!("PARAMS pinned block {file}: read from disk in this run (not compiled in), header `{header}`, {} lines, sha256 {sha}", pinned.lines().count()));
    if sha == PARAMS_SHA256 {
        r.say(&format!("PARAMS pin: that sha256 equals the value pinned in {pin_src} (PARAMS_SHA256)"));
    } else {
        r.fail(format!("{file} has sha256 {sha}, but the value pinned in {pin_src} is {PARAMS_SHA256}: the constants file was changed"));
    }
    if header != PARAMS_HEADER {
        r.fail(format!("{file} starts with `{header}`, expected `{PARAMS_HEADER}`"));
    }
    let workspace = r.root.parent().unwrap().to_path_buf();
    let table = std::fs::read_to_string(workspace.join(PROTO_TABLE));
    let rounds = std::fs::read_to_string(workspace.join(PROTO_ROUNDS));
    let mut unreadable: Vec<String> = vec![];
    if let Err(e) = &table {
        unreadable.push(format!("{PROTO_TABLE}: {e}"));
    }
    if let Err(e) = &rounds {
        unreadable.push(format!("{PROTO_ROUNDS}: {e}"));
    }
    let flag = if allow_missing { format!("{FLAG_ALLOW_MISSING} was passed") } else { format!("{FLAG_ALLOW_MISSING} was not passed") };
    // which mode this run is in; printed in every case
    let mode = if unreadable.is_empty() {
        format!("COMPARED WITH THE PROTOTYPE (both prototype files were read; {flag})")
    } else if allow_missing {
        format!("STANDALONE, NOT COMPARED WITH THE PROTOTYPE ({flag}; not readable: {})", unreadable.join("; "))
    } else {
        format!("FAILED, PROTOTYPE MISSING ({flag}; not readable: {})", unreadable.join("; "))
    };
    r.say(&format!("PARAMS mode: {mode}"));
    if !unreadable.is_empty() && !allow_missing {
        r.fail(format!(
            "the prototype folder simd-poseidon-bls-spike is missing or incomplete next to this folder ({}), so the pinned constants cannot be compared with the prototype's table. To run without that comparison pass the flag: {} {FLAG_ALLOW_MISSING}",
            unreadable.join("; "),
            here("run.sh")
        ));
    }
    let mut status = format!("mode {mode}. The pinned width-3 block {file} was read from disk at run time and its sha256 {sha} was checked against the value pinned in {pin_src}");
    match &table {
        Ok(txt) => {
            let mut block = String::new();
            let mut inside = false;
            for l in txt.lines() {
                if l.starts_with("T ") {
                    inside = l == PARAMS_HEADER;
                }
                if inside {
                    block.push_str(l);
                    block.push('\n');
                }
            }
            if block == pinned {
                let s = format!("identical to the `{PARAMS_HEADER}` block of {PROTO_TABLE} (whole-file sha256 {})", sha256_hex(txt.as_bytes()));
                r.say(&format!("PARAMS source check: pinned block is {s}"));
                status.push_str(&format!(". It was {s}"));
            } else {
                status.push_str(". It is DIFFERENT from the prototype's table");
                r.fail(format!("the pinned parameter block differs from {PROTO_TABLE}"));
            }
        }
        Err(e) => {
            r.say(&format!("PARAMS source check: NOT COMPARED in this run ({PROTO_TABLE} not readable: {e})"));
            status.push_str(". It was NOT compared with the prototype's table in this run");
        }
    }
    match &rounds {
        Ok(txt) => {
            let row = txt.lines().find(|l| l.starts_with("3\t")).unwrap_or("");
            let f: Vec<&str> = row.split('\t').collect();
            if f.len() >= 3 && f[1] == "8" && f[2] == "56" {
                r.say(&format!("PARAMS round numbers: {PROTO_ROUNDS} row for width 3 says 8 full rounds and 56 partial rounds, the same as the pinned block"));
            } else {
                r.fail(format!("{PROTO_ROUNDS} row for width 3 is `{row}`, expected 8 and 56"));
            }
        }
        Err(e) => r.say(&format!("PARAMS round numbers: NOT COMPARED in this run ({PROTO_ROUNDS} not readable: {e})")),
    }
    status
}

/// `unsafe` keywords in the code part of a source text (line comments are cut off first).
fn unsafe_keywords(src: &str) -> usize {
    src.lines().map(|l| l.split("//").next().unwrap_or("")).flat_map(|code| code.split(|c: char| !(c.is_alphanumeric() || c == '_'))).filter(|tok| *tok == "unsafe").count()
}

/// Where `unsafe` is in the program sources. A text scan that states what the compiler enforces
/// at build time through `forbid(unsafe_code)` and `deny(unsafe_code)`. Returns a sentence.
fn safe_source_check(r: &mut Run) -> String {
    const FORBID: &str = "#![forbid(unsafe_code)]";
    const CRATE_DENY: &str = "#![cfg_attr(not(any(feature = \"v4\", feature = \"v5\")), deny(unsafe_code))]";
    const VOL_GATE: &str = "#[cfg(any(feature = \"v4\", feature = \"v5\"))]\n#[allow(dead_code)]\npub mod vol;";
    let dir = r.root.join("program/src");
    let src_dir = here("program/src");
    let mut files = vec![];
    files_under(&dir, &[], &mut files);
    let mut forbidden: Vec<String> = vec![];
    let mut vol_count = 0;
    let mut lib_count = usize::MAX;
    let mut bad: Vec<String> = vec![];
    for f in &files {
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        let src = std::fs::read_to_string(f).unwrap_or_default();
        let n = unsafe_keywords(&src);
        let has_forbid = src.lines().any(|l| l == FORBID);
        match name.as_str() {
            "consts.rs" | "fe29.rs" | "fe52.rs" | "fe64.rs" => {
                if has_forbid && n == 0 {
                    forbidden.push(name);
                } else {
                    bad.push(format!("{src_dir}/{name} must contain `{FORBID}` and no `unsafe` keyword (found: forbid line {has_forbid}, {n} keywords)"));
                }
            }
            "vol.rs" => vol_count = n,
            "lib.rs" => {
                lib_count = n;
                if !src.contains(CRATE_DENY) {
                    bad.push(format!("{src_dir}/lib.rs lacks the crate attribute `{CRATE_DENY}`"));
                }
                if !src.contains(VOL_GATE) {
                    bad.push(format!("{src_dir}/lib.rs does not declare `mod vol` under the features v4 and v5 only"));
                }
            }
            other => bad.push(format!("{src_dir}/{other} is not a known source file")),
        }
    }
    if forbidden.len() != 4 || vol_count == 0 || lib_count != 1 {
        bad.push(format!("expected 4 files under forbid, `unsafe` in vol.rs and exactly 1 `unsafe` keyword in lib.rs; found {} files, {vol_count} in vol.rs, {lib_count} in lib.rs", forbidden.len()));
    }
    let s = format!(
        "in {src_dir}, {} each contain `{FORBID}` and no `unsafe` keyword; vol.rs ({vol_count} `unsafe` keywords, the volatile limb load and store) is declared in lib.rs only under the cargo features v4 and v5; lib.rs has the crate attribute `{CRATE_DENY}` and 1 `unsafe` keyword (the `sol_set_return_data` call in `run`, allowed explicitly)",
        forbidden.join(", ")
    );
    if bad.is_empty() {
        r.say(&format!("SAFE-SOURCE scan (a text scan of {src_dir}; the compiler enforces the same at build time): {s}"));
    } else {
        for b in bad {
            r.fail(b);
        }
    }
    s
}

/// A private copy of the SBF SDK folder whose platform-tools link points at the v3-capable
/// release. `cargo build-sbf --sbf-sdk <copy> --no-rustup-override` then builds with it without
/// touching the default SDK link or any rustup toolchain.
fn private_sdk(r: &mut Run) -> Option<(PathBuf, PathBuf)> {
    let home = PathBuf::from(std::env::var("HOME").ok()?);
    let tools = home.join(".cache/solana").join(V3_TOOLS).join("platform-tools");
    if !tools.join("rust/bin/cargo").is_file() {
        r.say(&format!("sBPF v3: platform-tools {V3_TOOLS} not found in ~/.cache/solana; v3 rows will be missing"));
        return None;
    }
    // locate the installed SDK next to the cargo-build-sbf executable
    let path = std::env::var("PATH").unwrap_or_default();
    let exe = path.split(':').map(|d| Path::new(d).join("cargo-build-sbf")).find(|p| p.is_file())?;
    let sdk = std::fs::canonicalize(exe).ok()?.parent()?.join("platform-tools-sdk/sbf");
    let default_link = std::fs::read_link(sdk.join("dependencies/platform-tools")).ok();
    let copy = r.root.join("target").join(format!("sbf-sdk-{V3_TOOLS}"));
    let _ = std::fs::remove_dir_all(&copy);
    let deps = copy.join("dependencies");
    std::fs::create_dir_all(&deps).ok()?;
    for name in ["scripts", "c"] {
        copy_dir(&sdk.join(name), &copy.join(name)).ok()?;
    }
    for name in ["env.sh", "syscalls.txt"] {
        std::fs::copy(sdk.join(name), copy.join(name)).ok()?;
    }
    std::os::unix::fs::symlink(&tools, deps.join("platform-tools")).ok()?;
    // The SDK's own install step re-links the default tools and rustup toolchains unless these
    // marker files and links are present. With them it does nothing.
    for e in std::fs::read_dir(sdk.join("dependencies")).ok()? {
        let p = e.ok()?.path();
        let name = p.file_name()?.to_string_lossy().to_string();
        if name == "platform-tools" {
            continue;
        }
        if let Ok(target) = std::fs::read_link(&p) {
            std::os::unix::fs::symlink(target, deps.join(&name)).ok()?;
        } else if p.is_file() {
            std::fs::copy(&p, deps.join(&name)).ok()?;
        }
    }
    let version = std::fs::read_to_string(tools.join("version.md")).unwrap_or_default();
    let rust_commit = version.lines().next().unwrap_or("").split_whitespace().next().unwrap_or("unknown").to_string();
    r.say(&format!(
        "sBPF v3 tools: private SDK copy {}-{V3_TOOLS} -> ~/.cache/solana/{V3_TOOLS}/platform-tools (rust commit {rust_commit}); default SDK link left at {}",
        here("target/sbf-sdk"),
        default_link.map(|p| p.display().to_string().replace(&home.display().to_string(), "~")).unwrap_or_else(|| "unknown".into())
    ));
    Some((copy, tools.join("rust/bin")))
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let p = e?.path();
        let dst = to.join(p.file_name().unwrap());
        if p.is_dir() {
            copy_dir(&p, &dst)?;
        } else {
            std::fs::copy(&p, &dst)?;
        }
    }
    Ok(())
}

fn program_id() -> Pubkey {
    Pubkey::new_from_array([7u8; 32])
}

struct Outcome {
    cu: u64,
    ok: bool,
    ret: Vec<u8>,
    detail: String,
}
fn exec(m: &Mollusk, data: &[u8]) -> Outcome {
    let ix = Instruction::new_with_bytes(program_id(), data, vec![]);
    let res = m.process_instruction(&ix, &[]);
    Outcome { cu: res.compute_units_consumed, ok: matches!(res.program_result, ProgramResult::Success), ret: res.return_data.clone(), detail: format!("{:?}", res.program_result) }
}
fn chain_data(n: u16, a: &Fr, b: &Fr) -> Vec<u8> {
    let mut v = vec![1u8];
    v.extend_from_slice(&n.to_le_bytes());
    v.extend_from_slice(&le32(a));
    v.extend_from_slice(&le32(b));
    v
}

/// Reference chain values h_0 = a, h_n = Poseidon(h_{n-1}, b), textbook form with ark-ff.
struct Reference {
    params: Dense,
    b: Fr,
    values: Vec<Fr>,
}
impl Reference {
    fn at(&mut self, n: u16) -> Fr {
        while self.values.len() <= n as usize {
            let last = *self.values.last().unwrap();
            self.values.push(hash_dense(&self.params, last, self.b));
        }
        self.values[n as usize]
    }
}

/// Runs one program file. Returns None (after recording the failure) if anything is off.
fn measure(r: &mut Run, tag: &str, elf: &[u8], a: &Fr, b: &Fr, reference: &mut Reference) -> Option<Measured> {
    let mut m = Mollusk::default();
    m.add_program_with_loader_and_elf(&program_id(), &loader_keys::LOADER_V3, elf);
    m.set_compute_unit_limit(500_000_000);
    let empty = exec(&m, &[0u8]);
    if !empty.ok {
        r.fail(format!("{tag}: the empty instruction failed: {}", empty.detail));
        return None;
    }
    let c0 = empty.cu;
    let (a2, b2) = (rnd_fr("in", 2), -Fr::from(1u64));
    let want2 = hash_dense(&reference.params, a2, b2);
    // every chain length is executed and its output compared with the reference value
    let mut run_chain = |r: &mut Run, m: &Mollusk, n: u16| -> Option<u64> {
        let o = exec(m, &chain_data(n, a, b));
        let want = reference.at(n);
        if !o.ok {
            r.fail(format!("{tag}: {n} chained hashes failed: {}", o.detail));
            return None;
        }
        if o.ret != le32(&want).to_vec() {
            r.fail(format!("{tag}: output of {n} chained hashes differs from the reference value"));
            return None;
        }
        r.say(&format!("RUN {tag} n={n:>2}: CU={} output={} == reference", o.cu, be_hex(&want)));
        Some(o.cu)
    };
    let cu0 = run_chain(r, &m, 0)?;
    let mut raw = [0u64; 4];
    for (i, n) in CHAINS.iter().enumerate() {
        raw[i] = run_chain(r, &m, *n)?;
    }
    if !(cu0 < raw[0] && raw[0] < raw[1] && raw[1] < raw[2] && raw[2] < raw[3]) {
        r.fail(format!("{tag}: CU does not grow with the chain length"));
        return None;
    }
    // One hash of a second input pair (b = r - 1), to see how much the cost depends on the data.
    let alt = exec(&m, &chain_data(1, &a2, &b2));
    if !alt.ok || alt.ret != le32(&want2).to_vec() {
        r.fail(format!("{tag}: one hash of the second input pair is wrong or failed: {}", alt.detail));
        return None;
    }
    r.say(&format!("RUN {tag} n= 1, second input pair: CU={} output={} == reference", alt.cu, be_hex(&want2)));
    // How many chained hashes fit in ONE instruction of 1,400,000 CU: found by execution.
    let per_hash = (raw[3] - raw[1]) / 32;
    let mut k = (TX_CU.saturating_sub(cu0) / per_hash).min(1000) as u16;
    let mut cu_k = if k == 0 { cu0 } else { run_chain(r, &m, k)? };
    while k > 0 && cu_k > TX_CU {
        k -= 1;
        cu_k = if k == 0 { cu0 } else { run_chain(r, &m, k)? };
    }
    // gross CU of the first chain that does NOT fit (run under the high limit)
    let one_more;
    loop {
        let next = run_chain(r, &m, k + 1)?;
        if next > TX_CU {
            one_more = next;
            break;
        }
        k += 1;
    }
    // the same statement checked by the VM itself: with the limit set to 1,400,000, k passes and k + 1 does not
    m.set_compute_unit_limit(TX_CU);
    if k > 0 {
        let o = exec(&m, &chain_data(k, a, b));
        if !o.ok || o.ret != le32(&reference.at(k)).to_vec() {
            r.fail(format!("{tag}: {k} chained hashes did not run under a {TX_CU} CU limit: {}", o.detail));
            return None;
        }
    }
    let over = exec(&m, &chain_data(k + 1, a, b));
    if over.ok {
        r.fail(format!("{tag}: {} chained hashes unexpectedly ran under a {TX_CU} CU limit", k + 1));
        return None;
    }
    r.say(&format!("FIT {tag}: with the limit set to {TX_CU} CU, {k} chained hashes succeed and {} fail ({})", k + 1, over.detail));
    r.say(&format!("BASE {tag}: empty instruction {c0} CU; instruction with 0 hashes (parse, convert in and out, return) {cu0} CU"));
    Some(Measured { empty: c0, zero: cu0, gross: raw, fit: k, one_more, alt_one: alt.cu })
}

/// The link-time-optimised build of a variant: only the 33-hash chain is executed (and checked).
fn measure_33(r: &mut Run, tag: &str, elf: &[u8], a: &Fr, b: &Fr, reference: &mut Reference) -> Option<Lto> {
    let mut m = Mollusk::default();
    m.add_program_with_loader_and_elf(&program_id(), &loader_keys::LOADER_V3, elf);
    m.set_compute_unit_limit(500_000_000);
    let empty = exec(&m, &[0u8]);
    let o = exec(&m, &chain_data(33, a, b));
    let want = reference.at(33);
    if !empty.ok || !o.ok || o.ret != le32(&want).to_vec() {
        r.fail(format!("{tag}: 33 chained hashes failed or differ from the reference: {}", o.detail));
        return None;
    }
    r.say(&format!("RUN {tag} n=33: CU={} output={} == reference; empty instruction {} CU", o.cu, be_hex(&want), empty.cu));
    Some(Lto { gross33: o.cu, empty: empty.cu, bytes: elf.len() as u64 })
}

/// One `cargo build-sbf` of one variant for one sBPF version. `lto` adds fat link-time
/// optimisation and a single codegen unit and writes to a separate folder.
fn build_one(r: &mut Run, arch: &Arch, v: &Variant, sdk: &Option<(PathBuf, PathBuf)>, lto: bool) -> Option<PathBuf> {
    let root = r.root.clone();
    let out_dir = root.join("sbf-out").join(arch.name).join(if lto { format!("{}-lto", v.name) } else { v.name.to_string() });
    let mut args: Vec<String> = vec!["build-sbf".into(), "--features".into(), v.name.into(), "--sbf-out-dir".into(), out_dir.display().to_string()];
    args.extend(arch.args.iter().map(|s| s.to_string()));
    let mut shown = format!("cargo build-sbf --features {}", v.name);
    for a in arch.args {
        shown.push(' ');
        shown.push_str(a);
    }
    let mut prefix = None;
    if arch.private_tools {
        let (copy, bin) = sdk.as_ref()?;
        args.extend(["--sbf-sdk".to_string(), copy.display().to_string(), "--tools-version".into(), V3_TOOLS.into(), "--no-rustup-override".into()]);
        shown.push_str(&format!(" --tools-version {V3_TOOLS} --no-rustup-override --sbf-sdk <private copy>"));
        prefix = Some(bin.clone());
    }
    if lto {
        let extra = ["--", "--config", "profile.release.lto=\"fat\"", "--config", "profile.release.codegen-units=1"];
        args.extend(extra.iter().map(|s| s.to_string()));
        shown.push_str(" -- --config profile.release.lto=\"fat\" --config profile.release.codegen-units=1");
    }
    let tag = format!("{} {}{}", arch.name, v.name, if lto { " +LTO" } else { "" });
    let (ok, lines) = r.cargo(&root.join("program"), &args, prefix.as_deref());
    let so = out_dir.join("spike_program.so");
    if !ok || !so.is_file() {
        let reason = lines.iter().find(|l| l.starts_with("error")).cloned().unwrap_or_else(|| "no error line".into());
        r.say(&format!("BUILD {tag}: FAILED ({reason}); command: {shown}"));
        return None;
    }
    let elf = std::fs::read(&so).unwrap();
    let e_flags = u32::from_le_bytes([elf[48], elf[49], elf[50], elf[51]]);
    r.say(&format!("BUILD {tag}: {shown} -> {} bytes, ELF e_flags {e_flags}, sha256 {}", elf.len(), sha256_hex(&elf)));
    if e_flags != arch.e_flags {
        r.fail(format!("{tag}: ELF e_flags is {e_flags}, expected {}", arch.e_flags));
        return None;
    }
    Some(so)
}

/// 1,400,000 CU budgets needed for `n` chained hashes when `fit` whole hashes run in one budget:
/// n divided by fit, rounded up. Arithmetic on the executed `fit`, not a run of its own.
fn budgets_needed(n: u16, fit: u16) -> String {
    if fit == 0 {
        "none".into()
    } else {
        n.div_ceil(fit).to_string()
    }
}

/// Lowest gross CU for 33 chained hashes among the rows of one sBPF version (or of all).
fn best<'a>(rows: &'a [Row], arch: Option<usize>, safe_only: bool) -> Option<&'a Row> {
    rows.iter().filter(|r| arch.map_or(true, |a| r.arch == a)).filter(|r| !safe_only || r.safe()).min_by_key(|r| r.gross(I33))
}
fn same(a: &Row, b: &Row) -> bool {
    a.variant == b.variant && a.arch == b.arch
}
/// The mark of a row: best safe and/or best overall of its sBPF version.
fn mark(rows: &[Row], row: &Row) -> &'static str {
    let safe = best(rows, Some(row.arch), true).is_some_and(|b| same(b, row));
    let overall = best(rows, Some(row.arch), false).is_some_and(|b| same(b, row));
    match (safe, overall) {
        (true, true) => "best safe, best overall",
        (true, false) => "best safe",
        (false, true) => "best overall",
        (false, false) => "",
    }
}

fn table(rows: &[Row]) -> Vec<String> {
    let head = [
        "variant", "sBPF", "Rust", "best of its sBPF", "empty", "gross 0", "gross 1", "net 1", "gross 32", "net 32", "gross 33", "net 33", "gross 64", "net 64", "hashes/budget", "budgets 32", "budgets 33", "budgets 64", "bytes", "gross 33 +LTO",
        "net 33 +LTO", "optimisation",
    ];
    let mut cells: Vec<Vec<String>> = vec![head.iter().map(|s| s.to_string()).collect()];
    for row in rows {
        let v = &VARIANTS[row.variant];
        let mut line = vec![v.name.to_string(), ARCHES[row.arch].name.to_string(), v.safety.to_string(), mark(rows, row).to_string(), commas(row.m.empty), commas(row.m.zero)];
        for i in 0..4 {
            line.push(commas(row.gross(i)));
            line.push(commas(row.net(i)));
        }
        line.extend([
            row.m.fit.to_string(),
            budgets_needed(32, row.m.fit),
            budgets_needed(33, row.m.fit),
            budgets_needed(64, row.m.fit),
            commas(row.bytes),
            row.lto.as_ref().map_or("no build".to_string(), |l| commas(l.gross33)),
            row.lto.as_ref().map_or("no build".to_string(), |l| commas(l.net33())),
            v.what.to_string(),
        ]);
        cells.push(line);
    }
    let n = head.len();
    let width: Vec<usize> = (0..n).map(|c| cells.iter().map(|r| r[c].len()).max().unwrap()).collect();
    let mut out = vec![];
    for (i, row) in cells.iter().enumerate() {
        let mut line = String::new();
        for c in 0..n {
            let last = c == n - 1;
            let left = c <= 3 || last;
            if left && !last {
                line.push_str(&format!("{:<w$}  ", row[c], w = width[c]));
            } else if left {
                line.push_str(&row[c]);
            } else {
                line.push_str(&format!("{:>w$}  ", row[c], w = width[c]));
            }
        }
        out.push(line);
        if i == 0 {
            out.push(width.iter().map(|w| "-".repeat(*w)).collect::<Vec<_>>().join("  "));
        }
    }
    out
}

/// One selected build, in the words a document can quote.
fn describe(r: &Row) -> String {
    format!(
        "{} ({} Rust): 33 chained hashes cost {} CU gross and {} CU net (empty instruction {} CU), that is {} gross and {} net CU per hash; one hash alone costs {} CU gross and {} CU net; {} whole hashes per {} CU budget (the chain of {} hashes costs {} CU gross, {} over the budget); budgets needed for 32, 33 and 64 hashes: {}, {} and {}; program {} bytes",
        r.name(),
        VARIANTS[r.variant].safety,
        commas(r.gross(I33)),
        commas(r.net(I33)),
        commas(r.m.empty),
        ratio(r.gross(I33), 33, 1),
        ratio(r.net(I33), 33, 1),
        commas(r.gross(0)),
        commas(r.net(0)),
        r.m.fit,
        commas(TX_CU),
        r.m.fit + 1,
        commas(r.m.one_more),
        commas(r.m.one_more - TX_CU),
        budgets_needed(32, r.m.fit),
        budgets_needed(33, r.m.fit),
        budgets_needed(64, r.m.fit),
        commas(r.bytes)
    )
}
/// "from <min> (<who>) to <max> (<who>)" of one figure over a set of rows.
fn span(set: &[&Row], key: impl Fn(&Row) -> u64, with_arch: bool) -> String {
    let who = |r: &Row| if with_arch { format!("{} on sBPF {}", r.name(), ARCHES[r.arch].name) } else { r.name().to_string() };
    let lo = set.iter().min_by_key(|r| key(r)).unwrap();
    let hi = set.iter().max_by_key(|r| key(r)).unwrap();
    format!("from {} ({}) to {} ({})", commas(key(lo)), who(lo), commas(key(hi)), who(hi))
}
/// The true minimum and maximum over a set of builds, gross and net, for 33 chained hashes.
fn range_line(label: &str, set: &[&Row], with_arch: bool) -> String {
    format!("{label}: 33 chained hashes cost gross {}, net {}", span(set, |r| r.gross(I33), with_arch), span(set, |r| r.net(I33), with_arch))
}

/// The block a document can quote. Every figure in it is also in the table.
fn summary(rows: &[Row]) -> Vec<String> {
    let mut t = vec![];
    t.push("Summary block (33 chained hashes unless stated; every figure is also in the table)".into());
    t.push(format!(
        "- Words: gross = compute units of the whole instruction. net = gross minus the empty instruction of the same program file. budget = {} CU, the compute limit of one transaction. hashes per budget = the whole chained hashes that ran in one instruction under that limit (executed, gross). budgets needed for n hashes = n divided by hashes per budget, rounded up (arithmetic, no split run was executed). best = lowest gross CU for 33 chained hashes.",
        commas(TX_CU)
    ));
    for (ai, arch) in ARCHES.iter().enumerate() {
        let all: Vec<&Row> = rows.iter().filter(|r| r.arch == ai).collect();
        if all.is_empty() {
            continue;
        }
        if let (Some(s), Some(o)) = (best(rows, Some(ai), true), best(rows, Some(ai), false)) {
            t.push(format!("- sBPF {}, best safe variant: {}", arch.name, describe(s)));
            if same(s, o) {
                t.push(format!("- sBPF {}, best overall variant: the same build, {}", arch.name, o.name()));
            } else {
                t.push(format!("- sBPF {}, best overall variant: {}", arch.name, describe(o)));
            }
            // does another figure pick another build?
            let mut other: Vec<String> = vec![];
            for (what, safe_only, chosen) in [("best safe", true, s), ("best overall", false, o)] {
                let set: Vec<&Row> = all.iter().copied().filter(|r| !safe_only || r.safe()).collect();
                for (i, n) in CHAINS.iter().enumerate() {
                    let g = set.iter().min_by_key(|r| r.gross(i)).unwrap();
                    let ne = set.iter().min_by_key(|r| r.net(i)).unwrap();
                    if !same(g, chosen) {
                        other.push(format!("{what} by gross CU for {n} hashes is {}", g.name()));
                    }
                    if !same(ne, chosen) {
                        other.push(format!("{what} by net CU for {n} hashes is {}", ne.name()));
                    }
                }
            }
            if other.is_empty() {
                t.push(format!("- sBPF {}: the same two builds are also the lowest for 1, 32 and 64 chained hashes, gross and net.", arch.name));
            } else {
                t.push(format!("- sBPF {}: another figure picks another build: {}.", arch.name, other.join("; ")));
            }
        }
        t.push(format!("- {}", range_line(&format!("sBPF {}, true minimum and maximum over all {} variants", arch.name, all.len()), &all, false)));
        let hand: Vec<&Row> = all.iter().copied().filter(|r| r.hand_written()).collect();
        if !hand.is_empty() {
            t.push(format!("- {}", range_line(&format!("sBPF {}, true minimum and maximum over the {} hand-written variants (all but the untuned baseline v0e)", arch.name, hand.len()), &hand, false)));
        }
        let fits = span(&all, |r| r.m.fit as u64, false);
        let none = all.iter().filter(|r| r.m.fit == 0).count();
        t.push(format!("- sBPF {}: whole hashes per budget {fits}; {none} of {} variants cannot run one hash in one budget.", arch.name, all.len()));
    }
    let all: Vec<&Row> = rows.iter().collect();
    if !all.is_empty() {
        t.push(format!("- {}", range_line(&format!("All {} builds (variants times sBPF versions), true minimum and maximum", all.len()), &all, true)));
        let hand: Vec<&Row> = all.iter().copied().filter(|r| r.hand_written()).collect();
        if !hand.is_empty() {
            t.push(format!("- {}", range_line(&format!("The {} hand-written builds (all but the untuned baseline v0e), true minimum and maximum", hand.len()), &hand, true)));
        }
        let safe: Vec<&Row> = all.iter().copied().filter(|r| r.safe()).collect();
        if !safe.is_empty() {
            t.push(format!("- {}", range_line(&format!("The {} builds of variants marked safe, true minimum and maximum", safe.len()), &safe, true)));
        }
        if let (Some(s), Some(o)) = (best(rows, None, true), best(rows, None, false)) {
            t.push(format!("- Best safe build of any sBPF version: {} on sBPF {}. Best overall build of any sBPF version: {} on sBPF {}.", s.name(), ARCHES[s.arch].name, o.name(), ARCHES[o.arch].name));
        }
    }
    t
}

/// A second, archived run of the same sources with ONE change: the limb load and store of the
/// safe variants written as a trait method instead of a branch on a constant. The outputs were
/// the same; some compute units were not. This reads that log and says which builds differ from
/// this run, so the table can state how much the figures depend on the way the code is written.
fn trial_note(r: &mut Run, rows: &[Row]) -> Option<String> {
    let old = std::fs::read_to_string(r.root.join(TRIAL_LOG)).ok()?;
    if !old.lines().any(|l| l.starts_with("DONE: ")) {
        return None;
    }
    let mut cu_diffs: Vec<String> = vec![];
    let mut fit_diffs: Vec<String> = vec![];
    let mut seen = 0;
    for row in rows {
        let tag = format!("{} {}", ARCHES[row.arch].name, row.name());
        let who = format!("{} on sBPF {}", row.name(), ARCHES[row.arch].name);
        let first_number = |prefix: &str| old.lines().find_map(|l| l.strip_prefix(prefix)).and_then(|s| s.split(' ').next()).and_then(|s| s.parse::<u64>().ok());
        let cu = first_number(&format!("RUN {tag} n=33: CU="));
        let fit = first_number(&format!("FIT {tag}: with the limit set to {TX_CU} CU, "));
        let (Some(cu), Some(fit)) = (cu, fit) else { continue };
        seen += 1;
        let here = row.gross(I33);
        if cu != here {
            cu_diffs.push(format!("{who} {} in the trial against {} here ({} percent {})", commas(cu), commas(here), percent(cu.abs_diff(here), here), if cu < here { "lower" } else { "higher" }));
        }
        if fit != row.m.fit as u64 {
            fit_diffs.push(format!("{who} ran {fit} hashes per budget in the trial against {} here", row.m.fit));
        }
    }
    let mut s = format!(
        "a trial of these sources with the limb load and store of the safe variants written as a trait method instead of a branch on a constant (its own complete run, kept in {} with the three source files that differed; not part of this table) gave the same outputs and, of the {seen} builds found in its log, other compute units in {}",
        here(TRIAL_DIR),
        cu_diffs.len()
    );
    if !cu_diffs.is_empty() {
        s.push_str(&format!(", gross CU for 33 chained hashes: {}", cu_diffs.join("; ")));
    }
    if fit_diffs.is_empty() {
        s.push_str("; hashes per budget were the same in all of them");
    } else {
        s.push_str(&format!("; {}", fit_diffs.join("; ")));
    }
    r.say(&format!("TRIAL: {s}"));
    Some(s)
}

/// The lines of a log that do not depend on the clock or on free disk space.
fn stable_lines(log: &str) -> Vec<&str> {
    log.lines().filter(|l| !(l.starts_with("INFO ") || l.starts_with("REPEAT CHECK") || l.starts_with("LOG REPEAT CHECK") || l.starts_with("  line "))).collect()
}

/// Compares this run's compute units and outputs with the archived log of the run made before
/// the safe variants got their own source files. Returns a sentence for the table.
fn baseline_check(r: &mut Run) -> String {
    let baseline_log = here(BASELINE_LOG);
    let old = match std::fs::read_to_string(r.root.join(BASELINE_LOG)) {
        Ok(t) => t,
        Err(e) => {
            r.say(&format!("BASELINE: {baseline_log} not readable ({e}); nothing compared"));
            return format!("The comparison with the run before the split was NOT made ({baseline_log} not readable).");
        }
    };
    r.say(&format!("BASELINE: comparing this run with {baseline_log} (sha256 {}), the run made before the safe variants got their own source files", sha256_hex(old.as_bytes())));
    let new = r.log.clone();
    let key = |l: &str| l.split(": ").next().unwrap_or("").to_string();
    // executions: same compute units and same output
    let is_exec = |l: &&str| l.starts_with("RUN ") || l.starts_with("FIT ") || l.starts_with("BASE ");
    let old_exec: Vec<&str> = old.lines().filter(is_exec).collect();
    let new_exec: Vec<&str> = new.lines().filter(is_exec).collect();
    let mut differ: Vec<String> = vec![];
    for l in &old_exec {
        if !new_exec.contains(l) {
            let now = new_exec.iter().find(|n| key(n) == key(l)).map_or("no such line in this run".to_string(), |n| n.to_string());
            differ.push(format!("  was: {l}\n  now: {now}"));
        }
    }
    let extra = new_exec.iter().filter(|l| !old_exec.contains(l)).count();
    let exec = format!(
        "of the {} RUN, FIT and BASE lines of the archived log (one per execution: compute units and output), {} are in this run byte for byte and {} are not; this run has {} such lines, {} of them not in the archived log",
        old_exec.len(),
        old_exec.len() - differ.len(),
        differ.len(),
        new_exec.len(),
        extra
    );
    r.say(&format!("BASELINE executions: {exec}"));
    for d in &differ {
        for l in d.lines() {
            r.say(l);
        }
    }
    // program files: size and sha256
    let field = |l: &str, before: &str| l.split(before).next().and_then(|s| s.split(' ').last()).unwrap_or("").to_string();
    let old_build: Vec<&str> = old.lines().filter(|l| l.starts_with("BUILD ") && l.contains(" bytes, ")).collect();
    let new_build: Vec<&str> = new.lines().filter(|l| l.starts_with("BUILD ") && l.contains(" bytes, ")).collect();
    let (mut same_sha, mut same_size, mut other_size, mut gone) = (0, 0, 0, 0);
    let mut size_changes: Vec<String> = vec![];
    for l in &old_build {
        match new_build.iter().find(|n| key(n) == key(l)) {
            None => gone += 1,
            Some(n) if n == l => same_sha += 1,
            Some(n) => {
                let (was, now) = (field(l, " bytes, "), field(n, " bytes, "));
                if was == now {
                    same_size += 1;
                } else {
                    other_size += 1;
                    size_changes.push(format!("{} {was} -> {now}", key(l).trim_start_matches("BUILD ")));
                }
            }
        }
    }
    let mut build = format!("of the {} program files of the archived log, {same_sha} have the same sha256 in this run, {same_size} have the same size but another sha256, {other_size} have another size and {gone} were not built", old_build.len());
    if !size_changes.is_empty() {
        build.push_str(&format!(" (bytes: {})", size_changes.join("; ")));
    }
    r.say(&format!("BASELINE program files: {build}"));
    format!("Compared with the run before the split ({baseline_log}): {exec}; {build}.")
}

fn main() {
    // mollusk installs a logger that prints one DEBUG line per program log; keep the output to our own lines
    std::env::set_var("RUST_LOG", "off");
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("run through ./run.sh (cargo run -p xtask)");
    let root = Path::new(&manifest).parent().expect("workspace root").to_path_buf();
    let mut r = Run { root: root.clone(), log: String::new(), failures: vec![] };
    let mut allow_missing = false;
    for a in std::env::args().skip(1) {
        if a == FLAG_ALLOW_MISSING {
            allow_missing = true;
        } else {
            eprintln!("unknown argument `{a}`. The only argument is {FLAG_ALLOW_MISSING} (run without the comparison against the prototype folder).");
            std::process::exit(2);
        }
    }
    let previous_table = std::fs::read_to_string(root.join("table.txt")).ok();
    let previous_log = std::fs::read_to_string(root.join("results.log")).ok();
    // the two files this run writes, as every printed line names them
    let (tbl, log) = (here("table.txt"), here("results.log"));

    r.say("# poseidon-bls-tuned-spike: in-program Poseidon (BLS12-381 scalar field, width 3, 8 full + 56 partial rounds, real proposal constants), hand-tuned variants");
    r.say(&format!("INFO started {}", utc_now()));
    r.say("runner: xtask (Rust). It spawns only `cargo` (including `cargo build-sbf`).");
    r.say("paths: every path in this log and in the table is relative to the workspace folder that holds this folder and the prototype folder simd-poseidon-bls-spike. The one exception is the arguments of the commands shown in `command (in <folder>)` lines, which are relative to that folder. `~` is the home folder.");
    let lock = std::fs::read_to_string(root.join("Cargo.lock")).unwrap_or_default();
    r.cargo_checked(&root, &[HOST_TOOLCHAIN, "--version"], &["cargo "]);
    let sbf_version = r.cargo_checked(&root, &["build-sbf", "--version"], &["solana-cargo-build-sbf", "platform-tools", "rustc"]);
    let default_tools = sbf_version.iter().find_map(|l| l.strip_prefix("platform-tools ")).unwrap_or("unknown").to_string();
    r.say(&format!(
        "VM: mollusk-svm {}, solana-program-runtime {}, solana-sbpf {} (from Cargo.lock)",
        locked_version(&lock, "mollusk-svm"),
        locked_version(&lock, "solana-program-runtime"),
        locked_version(&lock, "solana-sbpf")
    ));

    r.header("step 1: Rust-only check, where `unsafe` is, and parameters");
    rust_only_check(&mut r);
    let safe_source = safe_source_check(&mut r);
    let params_status = params_check(&mut r, allow_missing);

    r.header("step 2: constant tables");
    r.cargo_checked(&root, &[HOST_TOOLCHAIN, "run", "--release", "-q", "-p", "harness", "--bin", "gen", "--", "program/src/consts.rs"], &["GEN"]);

    r.header("step 3: host validation (on-chain sources against ark-ff, overflow checks on)");
    let lines = r.cargo_checked(&root, &[HOST_TOOLCHAIN, "test", "--release", "-p", "harness", "--test", "host", "--", "--nocapture", "--test-threads=1"], &["HOST", "test result"]);
    if !lines.iter().any(|l| l.starts_with("test result: ok. 7 passed; 0 failed")) {
        r.fail("host validation did not report 7 passed tests".into());
    }

    r.header("step 4: SBF builds, one program file per variant and sBPF version");
    let out_root = root.join("sbf-out");
    let _ = std::fs::remove_dir_all(&out_root); // never measure a stale program file
    let sdk = private_sdk(&mut r);
    if let Some((_, bin)) = &sdk {
        // which cargo the v3 builds run: the one of the private tools, found first on PATH
        let (ok, lines) = r.cargo(&root, &["--version".to_string()], Some(bin));
        let line = lines.first().cloned().unwrap_or_default();
        r.say(&format!("sBPF v3 tools: `cargo --version` with the private tools first on PATH prints: {line}"));
        if !ok {
            r.fail("the platform-tools cargo for sBPF v3 did not run".into());
        }
    }
    let mut built: Vec<(usize, usize, PathBuf, Option<PathBuf>)> = vec![];
    let mut missing: Vec<String> = vec![];
    if r.failures.is_empty() {
        'all: for (ai, arch) in ARCHES.iter().enumerate() {
            for (vi, v) in VARIANTS.iter().enumerate() {
                if arch.private_tools && sdk.is_none() {
                    missing.push(format!("{} on sBPF {}: not built (platform-tools {V3_TOOLS} not available)", v.name, arch.name));
                    continue;
                }
                let mut pair = [None, None];
                for lto in [false, true] {
                    let free = free_bytes(Path::new("/"));
                    if free < MIN_FREE_BYTES {
                        r.fail(format!("STOP: only {} bytes free on /, less than 6 GiB", commas(free)));
                        break 'all;
                    }
                    pair[lto as usize] = build_one(&mut r, arch, v, &sdk, lto);
                }
                let [plain, lto] = pair;
                match plain {
                    Some(so) => built.push((vi, ai, so, lto)),
                    None => missing.push(format!("{} on sBPF {}: build failed, see the BUILD line in {log}", v.name, arch.name)),
                }
            }
        }
        r.say(&format!("INFO free on / after the builds: {} bytes", commas(free_bytes(Path::new("/")))));
    }

    r.header("step 5: execution in mollusk-svm, every output compared with the reference");
    let (a, b) = (rnd_fr("in", 0), rnd_fr("in", 1));
    r.say(&format!("inputs: a = {}, b = {} (fixed pseudo-random field elements); h = a, then h = Poseidon(h, b) n times", be_hex(&a), be_hex(&b)));
    let mut rows: Vec<Row> = vec![];
    if !r.failures.is_empty() {
        r.say("nothing was executed: an earlier step failed");
    } else {
        // the reference constants are read (and their sha256 checked again) only now: with a
        // changed constants file the run has already failed above and must end with its summary
        let mut reference = Reference { params: dense_params(), b, values: vec![a] };
        for (vi, ai, so, lto_so) in &built {
            let tag = format!("{} {}", ARCHES[*ai].name, VARIANTS[*vi].name);
            let elf = std::fs::read(so).unwrap();
            if let Some(m) = measure(&mut r, &tag, &elf, &a, &b, &mut reference) {
                let lto = lto_so.as_ref().and_then(|p| {
                    let elf = std::fs::read(p).unwrap();
                    measure_33(&mut r, &format!("{tag} +LTO"), &elf, &a, &b, &mut reference)
                });
                rows.push(Row { variant: *vi, arch: *ai, bytes: elf.len() as u64, m, lto });
            }
        }
    }
    let baseline = if r.failures.is_empty() && !rows.is_empty() { baseline_check(&mut r) } else { "The comparison with the run before the split was not made in this run.".to_string() };
    let trial = if r.failures.is_empty() && !rows.is_empty() { trial_note(&mut r, &rows) } else { None };

    // ---------------------------------------------------------------- the table
    let mut t: Vec<String> = vec![];
    t.push("TABLE: in-program Poseidon, 2 inputs, BLS12-381 scalar field, width 3, 8 full + 56 partial rounds, real proposal constants".into());
    t.push(String::new());
    t.extend(table(&rows));
    t.push(String::new());
    t.push("How to read it".into());
    t.push("- One program file per row: the variant is selected by a cargo feature, so `bytes` is the size of a program that contains only that variant (file size of the .so that `cargo build-sbf` wrote, default release profile).".into());
    t.push(format!("- sBPF: v0 is the default `cargo build-sbf` build (platform-tools {default_tools}), v2 is `--arch v2` with the same tools, v3 is `--arch v3` with platform-tools {V3_TOOLS}. The version was read back from each ELF header."));
    t.push(format!(
        "- Rust: `safe` means the variant's hash code is compiled under forbid(unsafe_code), so the compiler rejects any `unsafe` in it: {safe_source}. In the program files of the variants marked safe, vol.rs is not compiled at all and the whole crate is under deny(unsafe_code) with that one written exception; the SDK entrypoint macro also expands to `unsafe` code, which the lint does not report for a macro of another crate. `unsafe` marks v4 and v5: they are the same generic arithmetic of fe29.rs and fe52.rs with the limb load and store of vol.rs (`read_volatile`, `write_volatile`), selected by a compile-time constant. v0e uses the ark-ff 0.6 crate for the field; ark-ff's own source is outside this check. {baseline}"
    ));
    t.push("- best of its sBPF: marks, for each sBPF version, the variant marked safe with the lowest gross CU for 33 chained hashes (`best safe`) and the variant with the lowest of all (`best overall`).".into());
    t.push("- empty: compute units of the empty instruction of that program file (entry and exit only, no hash code runs). gross 0: the whole instruction with a chain of 0 hashes (parse, convert the two inputs to the internal form and one value back to bytes, return); it is part of every gross figure.".into());
    t.push("- gross and net columns: for h = Poseidon(h, b) chained 1, 32, 33 and 64 times, `gross` is the compute units of the whole instruction and `net` is gross minus `empty` of the same row. Each is its own execution, none is rescaled. Both include converting the two inputs to the internal form and the result back to bytes, once per instruction.".into());
    t.push(format!(
        "- hashes/budget: the largest number of chained hashes that ran in ONE instruction with the VM limit set to {} CU (the compute limit of one transaction); the next larger chain was executed too and failed. It is a gross figure. budgets 32, budgets 33, budgets 64 = chain length divided by hashes/budget, rounded up: arithmetic on the executed figure, no split across instructions or transactions was executed; `none` means one hash does not run in one budget.",
        commas(TX_CU)
    ));
    {
        // effect of link-time optimisation, from the extra build of every row
        let with: Vec<(&Row, &Lto)> = rows.iter().filter_map(|x| x.lto.as_ref().map(|l| (x, l))).collect();
        let count = |f: &dyn Fn(&Row, &Lto) -> std::cmp::Ordering, want: std::cmp::Ordering| with.iter().filter(|(x, l)| f(x, l) == want).count();
        let by_gross = |x: &Row, l: &Lto| l.gross33.cmp(&x.gross(I33));
        let by_net = |x: &Row, l: &Lto| l.net33().cmp(&x.net(I33));
        let by_empty = |x: &Row, l: &Lto| l.empty.cmp(&x.m.empty);
        use std::cmp::Ordering::{Equal, Greater, Less};
        let mut s = format!(
            "- gross 33 +LTO and net 33 +LTO: the same variant built a second time with fat link-time optimisation and one codegen unit, 33 chained hashes, output checked the same way; net subtracts the empty instruction of that second program file. All other columns are the default release profile. Of {} rows, link-time optimisation lowered the gross 33-hash figure in {}, raised it in {} and left it equal in {}; it lowered the net figure in {}, raised it in {} and left it equal in {}; the empty instruction of the link-time-optimised file was cheaper in {}, dearer in {} and equal in {} rows",
            with.len(),
            count(&by_gross, Less),
            count(&by_gross, Greater),
            count(&by_gross, Equal),
            count(&by_net, Less),
            count(&by_net, Greater),
            count(&by_net, Equal),
            count(&by_empty, Less),
            count(&by_empty, Greater),
            count(&by_empty, Equal)
        );
        // largest relative change of the gross figure, compared exactly as a fraction
        let frac = |x: &Row, l: &Lto| (l.gross33.abs_diff(x.gross(I33)) as u128, x.gross(I33) as u128);
        let mut worst: Option<&(&Row, &Lto)> = None;
        for c in &with {
            let better = worst.map_or(true, |w| {
                let (cn, cd) = frac(c.0, c.1);
                let (wn, wd) = frac(w.0, w.1);
                cn * wd > wn * cd
            });
            if better {
                worst = Some(c);
            }
        }
        if let Some((w, l)) = worst {
            s.push_str(&format!(
                "; the largest relative change was {} percent of the gross figure ({} on sBPF {}: {} against {} CU gross, a difference of {}; net {} against {}, {} percent; program {} against {} bytes)",
                percent(l.gross33.abs_diff(w.gross(I33)), w.gross(I33)),
                w.name(),
                ARCHES[w.arch].name,
                commas(l.gross33),
                commas(w.gross(I33)),
                commas(l.gross33.abs_diff(w.gross(I33))),
                commas(l.net33()),
                commas(w.net(I33)),
                percent(l.net33().abs_diff(w.net(I33)), w.net(I33)),
                commas(l.bytes),
                commas(w.bytes)
            ));
        }
        s.push_str(". Percentages are rounded half up to two decimals.");
        t.push(s);
    }
    t.push(format!(
        "- Every output (0, 1, 32, 33, 64 hashes and the two fit runs) was compared byte for byte with the reference: the textbook form over ark-ff on the host. That reference reproduces {}.",
        known_answers_wording()
    ));
    t.push(String::new());
    t.extend(summary(&rows));
    for (ai, arch) in ARCHES.iter().enumerate() {
        // where the 52-bit limbs pay off: compare the two unsafe variants on each sBPF version
        let find = |name: &str| rows.iter().find(|x| x.arch == ai && x.name() == name);
        if let (Some(v4), Some(v5)) = (find("v4"), find("v5")) {
            let verdict = if v5.gross(I33) < v4.gross(I33) { "cheaper than" } else { "more expensive than" };
            t.push(format!(
                "- sBPF {}: the 52-bit limb variant v5 is {verdict} the 29-bit limb variant v4 ({} against {} CU gross, {} against {} CU net, for 33 hashes). The 52-bit variants need a 64x64 high multiply instruction; where the build has none the multiply is emulated.",
                arch.name,
                commas(v5.gross(I33)),
                commas(v4.gross(I33)),
                commas(v5.net(I33)),
                commas(v4.net(I33))
            ));
        }
    }
    if !missing.is_empty() {
        t.push(String::new());
        t.push("Rows that are missing".into());
        for m in &missing {
            t.push(format!("- {m}"));
        }
    }
    t.push(String::new());
    t.push("Limits of this measurement".into());
    t.push(format!("- Parameters: {params_status}. If the prototype folder is missing the run fails, unless `{} {FLAG_ALLOW_MISSING}` is used, and then this line says NOT COMPARED.", here("run.sh")));
    t.push(format!("- One machine, and compute units come from mollusk-svm (the Agave program runtime and sBPF interpreter as a library, versions in {log}), not from a validator, a cluster or a real transaction. Compute units are counted instructions plus syscall costs, so they should not depend on the machine, but nothing here was run on another machine or client."));
    t.push("- The budget counts cover the hashing only: no account loading, no signature or proof check, no other program logic, and no cost for carrying the chain value from one transaction to the next (a real split needs an account write and read per transaction). They are lower bounds on the number of transactions a real program would need, and no split was executed here.".into());
    t.push(format!(
        "- Whether each sBPF version can be deployed on mainnet today was not checked in this run. The earlier placeholder-constants run kept in {} has lines starting with FEATURE that recorded the mainnet feature accounts at that time; that log was made with a shell script and Python, its compute unit figures are for placeholder constants and 57 partial rounds, and it is superseded by this table.",
        here("archive/2026-12-07-placeholder-constants-run.log")
    ));
    {
        // data dependence, from the second input pair that every program also ran for one hash
        let same: Vec<String> = rows.iter().filter(|x| x.m.alt_one == x.gross(0)).map(|x| format!("{} {}", x.name(), ARCHES[x.arch].name)).collect();
        let worst = rows.iter().max_by_key(|x| x.m.alt_one.abs_diff(x.gross(0)));
        let mut s = format!("- Inputs: the table uses one fixed input pair. Every program also ran one hash of a second pair (b = r - 1), checked against the reference. Its compute units were the same as for the first pair in {} of {} rows", same.len(), rows.len());
        if !same.is_empty() {
            s.push_str(&format!(" ({})", same.join(", ")));
        }
        if let Some(w) = worst {
            s.push_str(&format!("; the largest difference was {} CU ({} on sBPF {}: {} against {} CU gross)", commas(w.m.alt_one.abs_diff(w.gross(0))), w.name(), ARCHES[w.arch].name, commas(w.m.alt_one), commas(w.gross(0))));
        }
        s.push_str(". Two pairs do not bound the data dependence.");
        t.push(s);
    }
    match &trial {
        Some(s) => t.push(format!("- The figures depend on how the same arithmetic is written, not only on the algorithm: {s}. So `best safe` means the best of the variants as they are written here. It is not a lower bound for safe Rust, and a variant that is a few thousand CU over a whole number of hashes per budget (see the Summary block) can move to the next number with an equivalent rewrite.")),
        None => t.push(format!("- How much the figures depend on the way the same arithmetic is written was not shown in this run ({} is missing or incomplete).", here(TRIAL_LOG))),
    }
    t.push("- Width 3 only (2 inputs). Other widths were not built.".into());
    t.push("- Not tried: hand-written sBPF assembly; the sol_big_mod_exp syscall for the S-box or the multiplication; optimisation levels other than 3 and compiler flags other than the link-time optimisation column; other limb sizes than 29 and 52 bits; Karatsuba or other sub-quadratic limb products; addition chains or a different S-box evaluation order; precomputed tables for the constant multiplications; sBPF v1 and v4; reusing work between the hashes of a chain.".into());
    t.push("- The variants are measurement code: no input validation (a non-canonical input is reduced, not rejected), no audit, and the volatile-load variants rely on how the compiler happens to lay out loads.".into());

    r.header("step 6: the table");
    for l in &t {
        r.say(l);
    }
    let table_txt = format!("{}\n", t.join("\n"));

    r.say("");
    if r.failures.is_empty() && rows.len() + missing.len() == VARIANTS.len() * ARCHES.len() {
        match &previous_table {
            Some(prev) if *prev == table_txt => r.say(&format!("REPEAT CHECK: this table is byte-identical to the {tbl} the previous run wrote (sha256 {})", sha256_hex(table_txt.as_bytes()))),
            Some(prev) => {
                r.say(&format!("REPEAT CHECK: this table DIFFERS from the {tbl} the previous run wrote (previous sha256 {}, now {})", sha256_hex(prev.as_bytes()), sha256_hex(table_txt.as_bytes())));
                for (i, (x, y)) in prev.lines().zip(table_txt.lines()).enumerate() {
                    if x != y {
                        r.say(&format!("  line {} was: {x}", i + 1));
                        r.say(&format!("  line {} now: {y}", i + 1));
                    }
                }
            }
            None => r.say(&format!("REPEAT CHECK: no {tbl} from a previous run to compare with (this table sha256 {})", sha256_hex(table_txt.as_bytes()))),
        }
        std::fs::write(root.join("table.txt"), &table_txt).expect("write table.txt");
        r.say(&format!("DONE: {} rows measured, {} missing, 0 failures. Wrote {tbl} and {log}.", rows.len(), missing.len()));
    } else {
        let f = r.failures.clone();
        r.say(&format!("NOT DONE: {} failure(s); {tbl} was not written.", f.len()));
        for x in f {
            r.say(&format!("  - {x}"));
        }
    }
    // The whole log against the previous run's log, leaving out the lines that depend on the
    // clock, on free disk space or on what the previous run was.
    {
        let rule = "all lines except those starting with `INFO `, `REPEAT CHECK`, `LOG REPEAT CHECK` or two spaces and `line `";
        let now_log = r.log.clone();
        let now = stable_lines(&now_log);
        let now_sha = sha256_hex(now.join("\n").as_bytes());
        match &previous_log {
            Some(prev_log) => {
                let prev = stable_lines(prev_log);
                if prev == now {
                    r.say(&format!("LOG REPEAT CHECK: the {} comparable lines of this log ({rule}) are byte-identical to those of the {log} the previous run wrote (sha256 of those lines {now_sha})", now.len()));
                } else {
                    let first = prev.iter().zip(now.iter()).position(|(x, y)| x != y).unwrap_or(prev.len().min(now.len()));
                    let differing = prev.iter().zip(now.iter()).filter(|(x, y)| x != y).count() + prev.len().abs_diff(now.len());
                    r.say(&format!(
                        "LOG REPEAT CHECK: the comparable lines of this log ({rule}) DIFFER from those of the {log} the previous run wrote: {} lines then (sha256 {}), {} lines now (sha256 {now_sha}), {differing} lines differ, the first at comparable line {}",
                        prev.len(),
                        sha256_hex(prev.join("\n").as_bytes()),
                        now.len(),
                        first + 1
                    ));
                }
            }
            None => r.say(&format!("LOG REPEAT CHECK: no {log} from a previous run to compare with ({} comparable lines, sha256 {now_sha}; {rule})", now.len())),
        }
    }
    r.say(&format!("INFO finished {}", utc_now()));
    std::fs::write(root.join("results.log"), &r.log).expect("write results.log");
    // standard output only: a file cannot hold its own digest
    println!("WROTE {log}: {} bytes, sha256 {}", r.log.len(), sha256_hex(r.log.as_bytes()));
    if let Ok(t) = std::fs::read(root.join("table.txt")) {
        println!("ON DISK {tbl}: {} bytes, sha256 {}{}", t.len(), sha256_hex(&t), if r.failures.is_empty() { "" } else { " (from an earlier run; this run did not write it)" });
    }
    if !r.failures.is_empty() {
        std::process::exit(1);
    }
}
