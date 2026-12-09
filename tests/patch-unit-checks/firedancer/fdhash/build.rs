// Compiles the PATCHED Firedancer Poseidon and shim.c natively, with the cc
// crate, for the machine this crate is built on.
//
// Environment:
//   FD_ROOT_PATCHED  required. Root of a Firedancer tree (the folder that holds
//                    src/ and config/) at commit
//                    63597192773461e98a1aef91fcf36f6db828b91a with this folder's
//                    patch applied (firedancer-poseidon-bls12381.diff).
//                    Only read. Two other trees are accepted, for
//                    `fdhash --timing` only: the same commit with the baseline
//                    prototype's diff, and the unpatched commit. Which of the
//                    three it is is found from the files present (see VARIANT).
//   SHIM_CC          C compiler. Default: the cc crate's default.
//   SHIM_MARCH       value of -march. Default on x86-64: native. Not used on
//                    arm64 macOS, where the machine file fixes -mcpu=apple-m1.
//
// Flags. They are copied from Firedancer's own build files, named below next to
// each group. Two things differ from Firedancer's build on purpose:
//   - no -Werror: a warning does not stop this build, it is counted and
//     printed in the log instead;
//   - no linker flags (nothing of Firedancer is linked except the objects below;
//     on Linux blst is the tree's own copy, elsewhere the blst crate, same
//     version).
// All files are compiled with the current directory set to FD_ROOT_PATCHED,
// as Firedancer's make does, because fd_uint256_mul.h pulls the assembly in
// with `.include "src/ballet/bigint/fd_uint256_mul.inc"`.

use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::Command;

/// Files of the tree that end up in the compiled Poseidon. Their digests go to
/// the log so that two machines can tell they built the same source. A file
/// that the tree does not have is left out (the three trees differ in which of
/// these exist).
const SOURCES: [&str; 14] = [
    "src/third_party/blst/bindings/blst.h",
    "src/flamenco/vm/syscall/fd_vm_syscall_crypto.c",
    "src/ballet/bn254/fd_poseidon.c",
    "src/ballet/bn254/fd_poseidon_bls12_381.c",
    "src/ballet/bn254/fd_poseidon_tmpl.c",
    "src/ballet/bn254/fd_poseidon.h",
    "src/ballet/bn254/fd_poseidon_params.c",
    "src/ballet/bn254/fd_poseidon_bls12_381_params.c",
    "src/ballet/bn254/fd_bn254_scalar.h",
    "src/ballet/bls/fd_bls12_381_fr.h",
    "src/ballet/bigint/fd_uint256.h",
    "src/ballet/bigint/fd_uint256_mul.h",
    "src/ballet/bigint/fd_uint256_mul.inc",
    "src/third_party/fiat-crypto/bn254_scalar_64.c",
];

/// config/machine/native.mk, FD_NATIVE_FEATURES: -D<feature>=1 when the
/// compiler predefines <macro> for the chosen -march. FD_HAS_AVX512 is handled
/// apart (same file: not for GCC before 10).
const NATIVE_FEATURES: [(&str, &str); 10] = [
    ("FD_HAS_SHANI", "__SHA__"),
    ("FD_HAS_INT128", "__SIZEOF_INT128__"),
    ("FD_HAS_ALLOCA", "__linux__"),
    ("FD_HAS_THREADS", "__linux__"),
    ("FD_HAS_X86", "__x86_64__"),
    ("FD_HAS_SSE", "__SSE4_2__"),
    ("FD_HAS_AVX", "__AVX2__"),
    ("FD_HAS_GFNI", "__GFNI__"),
    ("FD_IS_X86_64", "__x86_64__"),
    ("FD_HAS_AESNI", "__AES__"),
];

/// File names the patch adds or changes among the compiled sources, plus the shim.
const PATCH_FILES: [&str; 10] = [
    "fd_poseidon.c",
    "fd_poseidon_bls12_381.c",
    "fd_poseidon_tmpl.c",
    "fd_poseidon.h",
    "fd_poseidon_bls12_381_params.c",
    "fd_bls12_381_fr.h",
    "fd_vm_syscall_crypto.c",
    "fd_features_generated.c",
    "fd_features_generated.h",
    "shim.c",
];

fn sha256_hex(bytes: &[u8]) -> String {
    let mut s = String::new();
    for b in Sha256::digest(bytes) {
        write!(s, "{:02x}", b).unwrap();
    }
    s
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// The compiler the cc crate found, with the arguments the cc crate adds for
/// this target (target selection, -O3, -fPIC, section flags), minus its
/// warning switches: depending on its version the cc crate passes -w, which
/// would hide every warning, or -Wall and -Wextra. The warning flags used
/// here are Firedancer's, added by the caller.
fn compiler_command(tool: &cc::Tool) -> Command {
    let mut cmd = Command::new(tool.path());
    for a in tool.args() {
        if a == "-w" || a == "-Wall" || a == "-Wextra" {
            continue;
        }
        cmd.arg(a);
    }
    #[allow(deprecated)]
    let envs = tool.env();
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd
}

/// Predefined macros of the compiler for the given machine flags
/// (`<cc> <flags> -E -dM -x c /dev/null`, the probe of config/machine/native.mk).
fn predefined(tool: &cc::Tool, machine_flags: &[String]) -> Vec<(String, String)> {
    let mut cmd = compiler_command(tool);
    cmd.args(machine_flags).args(["-E", "-dM", "-x", "c", "/dev/null"]);
    let out = cmd.output().unwrap_or_else(|e| panic!("cannot run the C compiler: {e}"));
    if !out.status.success() {
        panic!(
            "the C compiler rejected the machine flags {:?}:\n{}",
            machine_flags,
            String::from_utf8_lossy(&out.stderr)
        );
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut it = l.splitn(3, ' ');
            if it.next() != Some("#define") {
                return None;
            }
            let name = it.next()?.to_string();
            Some((name, it.next().unwrap_or("").to_string()))
        })
        .collect()
}

fn main() {
    println!("cargo:rerun-if-env-changed=FD_ROOT_PATCHED");
    println!("cargo:rerun-if-env-changed=SHIM_CC");
    println!("cargo:rerun-if-env-changed=SHIM_MARCH");
    println!("cargo:rerun-if-changed=shim.c");
    println!("cargo:rerun-if-changed=build.rs");

    let root = PathBuf::from(
        std::env::var("FD_ROOT_PATCHED").expect("set FD_ROOT_PATCHED to the root of the patched Firedancer tree"),
    );
    let root = root.canonicalize().expect("FD_ROOT_PATCHED does not exist");
    assert!(root.join("src/ballet/bn254/fd_poseidon.c").is_file(), "FD_ROOT_PATCHED is not a Firedancer tree");
    // VARIANT: 2 this folder's patch, 1 the baseline prototype, 0 the unpatched commit.
    let variant: u32 = if root.join("src/ballet/bn254/fd_poseidon_bls12_381.c").is_file() {
        2
    } else if root.join("src/ballet/bn254/fd_poseidon_tmpl.c").is_file() {
        1
    } else {
        0
    };
    // Cargo feature "syscall" (on by default): also compile and run the syscall.
    let syscall = variant == 2 && std::env::var("CARGO_FEATURE_SYSCALL").is_ok();
    println!("cargo:rustc-check-cfg=cfg(fd_syscall)");
    if syscall {
        println!("cargo:rustc-cfg=fd_syscall");
    }
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    let shim_cc = std::env::var("SHIM_CC").ok().filter(|v| !v.is_empty());
    let shim_march = std::env::var("SHIM_MARCH").ok().filter(|v| !v.is_empty());

    let mut rep = String::new();

    // Read by group h: the expected value of Firedancer's own unit test.
    println!("cargo:rustc-env=FD_TEST_POSEIDON_C={}", root.join("src/ballet/bn254/test_poseidon.c").display());
    println!("cargo:rerun-if-changed={}", root.join("src/ballet/bn254/test_poseidon.c").display());

    // --- the source that is compiled ----------------------------------------
    for rel in SOURCES {
        println!("cargo:rerun-if-changed={}", root.join(rel).display());
        if !root.join(rel).is_file() {
            continue;
        }
        let bytes = std::fs::read(root.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
        writeln!(rep, "[build] sha256 {} {}", sha256_hex(&bytes), rel).unwrap();
    }

    // --- the compiler ----------------------------------------------------------
    let mut base = cc::Build::new();
    base.cargo_metadata(false).warnings(false).extra_warnings(false).opt_level(3).debug(false);
    if let Some(cc) = &shim_cc {
        base.compiler(cc);
    }
    let tool = base.try_get_compiler().expect("no C compiler");
    let plain = predefined(&tool, &[]);
    let has = |defs: &[(String, String)], name: &str| defs.iter().any(|(n, _)| n == name);
    let val = |defs: &[(String, String)], name: &str| -> u32 {
        defs.iter().find(|(n, _)| n == name).and_then(|(_, v)| v.trim().parse().ok()).unwrap_or(0)
    };
    let is_clang = has(&plain, "__clang__");
    let is_gcc = !is_clang && has(&plain, "__GNUC__");
    assert!(is_clang || is_gcc, "the C compiler is neither gcc nor clang");
    let major = if is_clang { val(&plain, "__clang_major__") } else { val(&plain, "__GNUC__") };
    let version = String::from_utf8_lossy(&compiler_command(&tool).arg("--version").output().expect("cc --version").stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    writeln!(
        rep,
        "[build] C compiler: {} ({}{})",
        version,
        if is_clang { "clang" } else { "gcc" },
        if shim_cc.is_some() { ", chosen with SHIM_CC" } else { ", the cc crate's default" }
    )
    .unwrap();

    // --- flags -----------------------------------------------------------------
    let mut flags: Vec<String> = Vec::new();
    let machine_desc: String;
    let flag_source: String;

    // config/base.mk: CFLAGS
    flags.extend(s(&["-std=c17", "-fno-strict-overflow"]));
    if os == "macos" {
        // As Firedancer's make needs on a Mac: EXTRA_CPPFLAGS=-DSIGPOLL=SIGIO
        flags.push("-DSIGPOLL=SIGIO".to_string());
    }
    // config/extra/with-gcc.mk, with-clang.mk
    flags.push(if is_clang { "-DFD_USING_CLANG=1" } else { "-DFD_USING_GCC=1" }.to_string());
    // config/extra/with-debug.mk
    flags.extend(s(&["-g2", "-fno-omit-frame-pointer"]));
    if is_gcc {
        flags.extend(s(&["-fno-var-tracking", "-gno-statement-frontiers"]));
    }
    // config/extra/with-optimization.mk
    flags.extend(s(&["-O3", "-ffp-contract=off", "-fno-math-errno", "-DFD_HAS_OPTIMIZATION=1"]));

    // config/extra/with-brutality.mk, without -Werror (see the top of this file)
    let mut brutality = s(&[
        "-Wall",
        "-Wextra",
        "-Wpedantic",
        "-Wstrict-aliasing=2",
        "-Wconversion",
        "-Wdouble-promotion",
        "-Wformat-security",
    ]);
    if is_clang {
        brutality.extend(s(&[
            "-Wimplicit-fallthrough",
            "-Wno-address-of-packed-member",
            "-Wno-unused-command-line-argument",
            "-Wno-bitwise-instead-of-logical",
            "-Wno-gnu-zero-variadic-macro-arguments",
        ]));
        if major >= 21 {
            brutality.push("-Wno-unterminated-string-initialization".to_string());
        }
        if major >= 24 {
            brutality.push("-Wno-gnu-statement-expression-from-macro-expansion".to_string());
        }
    } else {
        brutality.extend(s(&["-Wimplicit-fallthrough=2", "-Wstrict-prototypes", "-Wformat-signedness"]));
    }

    if arch == "x86_64" {
        let march = shim_march.clone().unwrap_or_else(|| "native".to_string());
        // -mtune as the machine files do (same name as -march). The x86-64,
        // x86-64-v2.. levels are not valid -mtune values, so none is passed for them.
        let mut machine = vec![format!("-march={march}")];
        if !march.starts_with("x86-64") {
            machine.push(format!("-mtune={march}"));
        }
        let defs = predefined(&tool, &machine);
        // config/machine/native.mk: features from the predefined macros
        let mut feature_defs: Vec<String> = Vec::new();
        for (feature, macro_name) in NATIVE_FEATURES {
            if has(&defs, macro_name) {
                feature_defs.push(format!("-D{feature}=1"));
            }
        }
        if has(&defs, "__AVX512IFMA__") && !(is_gcc && major < 10) {
            feature_defs.push("-DFD_HAS_AVX512=1".to_string());
        }
        feature_defs.push("-DFD_HAS_DOUBLE=1".to_string());

        // config/extra/with-x86-64.mk
        flags.extend(s(&["-mfpmath=sse", "-falign-functions=32"]));
        if is_gcc {
            flags.extend(s(&["-mbranch-cost=5", "-falign-jumps=32", "-falign-labels=32", "-falign-loops=32"]));
        } else {
            flags.extend(s(&["-Xclang", "-target-feature", "-Xclang", "+fast-vector-fsqrt"]));
        }
        flags.extend(brutality);
        if os == "linux" {
            // config/extra/with-security.mk (compile flags only) and the
            // -fcf-protection line of config/everything.mk
            flags.extend(s(&["-fPIC", "-fstack-protector-strong", "-D_FORTIFY_SOURCE=2", "-fcf-protection=return"]));
            // config/extra/with-threads.mk, with-hosted.mk
            flags.extend(s(&["-D_XOPEN_SOURCE=700", "-DFD_HAS_HOSTED=1", "-pthread", "-DFD_HAS_ATOMIC=1"]));
            flag_source = "config/machine/native.mk (feature macros from the compiler's predefined macros for this -march, the rule that file uses), config/base.mk, config/extra/with-gcc.mk or with-clang.mk, with-x86-64.mk, with-debug.mk, with-security.mk, with-brutality.mk (without -Werror), with-optimization.mk, with-threads.mk, with-hosted.mk, config/everything.mk (-fcf-protection=return)".to_string();
        } else if os == "macos" {
            // Not a Firedancer build target. Only for a smoke run of the x86-64
            // code paths of this crate on a Mac. The Linux-only groups are left
            // out and the style macros of config/machine/macos_clang_m1.mk are used.
            feature_defs.extend(s(&["-DFD_HAS_ALLOCA=1", "-DFD_ENV_STYLE=0", "-DFD_IO_STYLE=0", "-DFD_LOG_STYLE=0", "-DFD_HAS_ATOMIC=1"]));
            flag_source = "x86-64 macOS is NOT a Firedancer build target: the x86-64 Linux flags without with-security.mk, with-threads.mk and with-hosted.mk, plus the style macros of config/machine/macos_clang_m1.mk".to_string();
        } else {
            panic!("unsupported target: x86_64 {os}");
        }
        flags.extend(machine.iter().cloned());
        flags.extend(feature_defs);
        machine_desc = machine.join(" ");
    } else if arch == "aarch64" && os == "macos" {
        // config/machine/macos_clang_m1.mk
        assert!(is_clang, "config/machine/macos_clang_m1.mk is a clang machine file");
        flags.extend(s(&[
            "-DFD_HAS_INT128=1",
            "-DFD_HAS_DOUBLE=1",
            "-DFD_HAS_ALLOCA=1",
            "-DFD_ENV_STYLE=0",
            "-DFD_IO_STYLE=0",
            "-DFD_LOG_STYLE=0",
            "-DFD_HAS_ATOMIC=1",
            "-mcpu=apple-m1",
        ]));
        machine_desc = if shim_march.is_some() {
            "-mcpu=apple-m1 (SHIM_MARCH is set but not used on arm64 macOS)".to_string()
        } else {
            "-mcpu=apple-m1".to_string()
        };
        flag_source = "config/machine/macos_clang_m1.mk (config/base.mk, config/extra/with-clang.mk, with-debug.mk, with-optimization.mk and the machine file's own lines; that machine file does not include with-brutality.mk)".to_string();
    } else {
        panic!("unsupported target: {arch} {os}. Supported: x86_64 linux, aarch64 macos (and x86_64 macos for a smoke run)");
    }
    writeln!(rep, "[build] flags from: {flag_source}").unwrap();
    writeln!(rep, "[build] flags: {}", flags.join(" ")).unwrap();

    // --- compile, current directory = FD_ROOT_PATCHED ---------------------------
    let mut units: Vec<(&str, PathBuf, &str, Vec<String>)> = Vec::new();
    for (wanted, src, obj) in [
        (true, "src/ballet/bn254/fd_poseidon.c", "fd_poseidon.o"),
        (variant == 2, "src/ballet/bn254/fd_poseidon_bls12_381.c", "fd_poseidon_bls12_381.o"),
        (syscall, "src/flamenco/vm/syscall/fd_vm_syscall_crypto.c", "fd_vm_syscall_crypto.o"),
    ] {
        if wanted {
            units.push((src, PathBuf::from(src), obj, flags.clone()));
        }
    }
    let mut shim_flags = flags.clone();
    shim_flags.push(format!("-DSHIM_VARIANT={variant}"));
    shim_flags.push(format!("-DSHIM_SYSCALL={}", syscall as u32));
    units.push(("shim.c", manifest.join("shim.c"), "shim.o", shim_flags));
    // blst. On Linux Firedancer's own vendored copy, the three files and the
    // flags of src/third_party/blst/Local.mk. Elsewhere the blst crate (same
    // version): the vendored copy only has the ELF assembly.
    if variant == 2 && os == "linux" {
        let mut blst_flags: Vec<String> = flags.iter().filter(|f| !f.starts_with("-W")).cloned().collect();
        blst_flags.extend(s(&["-fno-builtin", "-D__BLST_PORTABLE__", "-mno-avx"]));
        for (src, obj) in [
            ("src/third_party/blst/fd_blst_curve.c", "fd_blst_curve.o"),
            ("src/third_party/blst/fd_blst_field.c", "fd_blst_field.o"),
            ("src/third_party/blst/build/assembly.S", "fd_blst_assembly.o"),
        ] {
            units.push((src, PathBuf::from(src), obj, blst_flags.clone()));
        }
        writeln!(rep, "[build] blst: the tree's src/third_party/blst").unwrap();
    } else if variant == 2 {
        writeln!(rep, "[build] blst: the Rust crate blst 0.3.17 (the tree's copy has no assembly for this system)").unwrap();
    }
    let mut objects: Vec<PathBuf> = Vec::new();
    let mut warning_lines: Vec<String> = Vec::new();
    for (label, src, obj_name, unit_flags) in &units {
        let obj = out_dir.join(obj_name);
        let mut cmd = compiler_command(&tool);
        cmd.current_dir(&root).args(unit_flags).arg("-Isrc").arg("-c").arg(src).arg("-o").arg(&obj);
        let out = cmd.output().unwrap_or_else(|e| panic!("cannot run the C compiler: {e}"));
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        if !out.status.success() {
            panic!("compiling {label} failed:\n{stderr}");
        }
        let mut n = 0usize;
        for line in stderr.lines() {
            if line.contains("warning:") {
                n += 1;
                // Keep the log free of absolute paths.
                let clean = line
                    .replace(&format!("{}/", root.display()), "")
                    .replace(&format!("{}/", manifest.display()), "");
                warning_lines.push(format!("{label}: {clean}"));
            }
        }
        writeln!(rep, "[build] compiled {label}: {n} compiler warning(s)").unwrap();
        objects.push(obj);
    }
    for w in &warning_lines {
        writeln!(rep, "[build] warning in {w}").unwrap();
    }
    // Where each warning is: in a file the patch adds or changes (or in
    // shim.c), or in a Firedancer file the patch does not touch.
    let own = |w: &str| -> bool {
        // "<unit>: <path>:<line>:<col>: warning: ..."
        let location = w.splitn(2, ": ").nth(1).unwrap_or("");
        let path = location.split(':').next().unwrap_or("");
        let name = path.rsplit('/').next().unwrap_or("");
        PATCH_FILES.contains(&name)
    };
    let n_own = warning_lines.iter().filter(|w| own(w)).count();
    writeln!(
        rep,
        "[build] compiler warnings located in files the patch adds or changes, or in shim.c: {}; located in Firedancer files the patch does not touch: {} (Firedancer's make uses -Werror; this build does not)",
        n_own,
        warning_lines.len() - n_own
    )
    .unwrap();

    // --- archive and link ---------------------------------------------------------
    let mut ar = cc::Build::new();
    if let Some(cc) = &shim_cc {
        ar.compiler(cc);
    }
    for o in &objects {
        ar.object(o);
    }
    ar.compile("fdposeidon_patched");

    std::fs::write(out_dir.join("build_report.txt"), rep).unwrap();
    std::fs::write(out_dir.join("machine_desc.txt"), machine_desc).unwrap();
}
