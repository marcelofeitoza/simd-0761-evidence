//! fdhash: calls the PATCHED Firedancer Poseidon (compiled by build.rs for this
//! machine) through FFI and compares it with independent Rust implementations.
//!
//!   fdhash            the checks. Deterministic log on standard output.
//!   fdhash --timing   nanoseconds per hash instead. Not deterministic.
//!
//! Exit status: 0 PASS, 1 FAIL, 2 refused to run (the code was compiled for CPU
//! features this CPU does not report).

#[cfg(fd_syscall)]
mod syscall;

use ark_ff::{BigInteger, Field, PrimeField};
#[cfg(not(target_os = "linux"))]
use blst as _; // links the C functions the patch calls (on Linux build.rs compiles the tree's own blst)
use light_poseidon::{Poseidon, PoseidonBytesHasher};
use sha2::{Digest, Sha256};
use solana_poseidon::{Endianness, Parameters};
use std::alloc::{alloc_zeroed, dealloc, Layout};
use std::ffi::CStr;
use std::os::raw::{c_char, c_int, c_ulong, c_void};

type BlsFr = ark_bls12_381::Fr;
type BnFr = ark_bn254::Fr;

/// An earlier copy of the vector file (see ../../../README.md).
const TEST_VECTORS_JSON: &str = include_str!("../../test-vectors.json");
const TEST_VECTORS_JSON_SHA256: &str = "10467864d46fa1d46e3697018f646854d9c064aca5c88d7365f3156d7ec776f8";
/// Copy of assets/simd-0761/bls12381_x5_params.txt.
const BLS_PARAMS_TXT: &str = include_str!("../../vendor/solana-poseidon/src/bls12381_x5_params.txt");
const BLS_PARAMS_TXT_SHA256: &str = "1b3deaa99f1af1485535bf80b63b09fead229b2bc4db19e1b92a7b9a4ee9f4bf";

const BUILD_REPORT: &str = include_str!(concat!(env!("OUT_DIR"), "/build_report.txt"));
const MACHINE_DESC: &str = include_str!(concat!(env!("OUT_DIR"), "/machine_desc.txt"));

/// Values of shim_variant(): which tree build.rs compiled.
const VARIANT_UNPATCHED: u64 = 0;
const VARIANT_BASELINE: u64 = 1;
const VARIANT_PATCH: u64 = 2;

/// Random hashes per input count, in groups b and c.
const RANDOM_PER_COUNT: usize = 20_000;
/// SplitMix64 seeds. The generator of input count n starts at seed + n.
const SEED_BLS: u64 = 0x0b15_0381_5eed_0000;
const SEED_BN254: u64 = 0x0b02_5400_5eed_0000;
const SEED_FIELD: u64 = 0x0f1e_1d00_5eed_0000;
/// Random operand pairs in the field function check (group g).
const FIELD_PAIRS: usize = 100_000;

extern "C" {
    // src/ballet/bn254/fd_poseidon.h of the patched tree
    fn fd_poseidon_init(pos: *mut c_void, big_endian: c_int) -> *mut c_void;
    fn fd_poseidon_append(pos: *mut c_void, data: *const u8, sz: c_ulong) -> *mut c_void;
    fn fd_poseidon_fini(pos: *mut c_void, hash: *mut u8) -> *mut u8;
    // Added by this folder's patch (src/ballet/bn254/fd_poseidon_bls12_381.c); a
    // calculation starts with fd_poseidon_init, as in the syscall.
    // For the two other trees that --timing accepts, shim.c defines the
    // fd_poseidon_bls12_381_ names itself: over fd_poseidon_init_with_params for the baseline
    // prototype, as functions that return NULL for the unpatched tree.
    fn fd_poseidon_bls12_381_init(pos: *mut c_void, big_endian: c_int) -> *mut c_void;
    fn fd_poseidon_bls12_381_append(pos: *mut c_void, data: *const u8, sz: c_ulong) -> *mut c_void;
    fn fd_poseidon_bls12_381_fini(pos: *mut c_void, hash: *mut u8) -> *mut u8;
    // shim.c
    fn shim_variant() -> c_ulong;
    fn shim_poseidon_footprint() -> c_ulong;
    fn shim_poseidon_align() -> c_ulong;
    fn shim_path_flags() -> c_ulong;
    fn shim_cpu_features() -> c_ulong;
    fn shim_compiler() -> *const c_char;
    fn shim_const(i: c_ulong) -> c_ulong;
    fn shim_bls_validate(a: *const U256) -> c_int;
    fn shim_bls_add(r: *mut U256, a: *const U256, b: *const U256);
    fn shim_bls_mul(r: *mut U256, a: *const U256, b: *const U256);
    fn shim_bls_sqr(r: *mut U256, a: *const U256);
    fn shim_bls_to_mont(r: *mut U256, a: *const U256);
    fn shim_bls_from_mont(r: *mut U256, a: *const U256);
}

/// fd_uint256_t: four little-endian limbs. Aligned to 64 bytes, at least what
/// any Firedancer build asks for.
#[repr(C, align(64))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct U256([u64; 4]);

/// Which set of Firedancer functions does the calculation.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Init {
    /// fd_poseidon_{init,append,fini}: BN254, the functions existing callers use.
    Legacy,
    /// fd_poseidon_init, fd_poseidon_bls12_381_{append,fini}: added by the patch.
    Bls,
}

/// One fd_poseidon_t, allocated with the size and alignment the C side reports.
struct Pos {
    ptr: *mut c_void,
    layout: Layout,
    /// The set the last init used; append and fini use the same.
    set: Init,
}

impl Pos {
    fn new() -> Self {
        let size = unsafe { shim_poseidon_footprint() } as usize;
        let align = unsafe { shim_poseidon_align() } as usize;
        let layout = Layout::from_size_align(size, align).expect("layout");
        let ptr = unsafe { alloc_zeroed(layout) } as *mut c_void;
        assert!(!ptr.is_null());
        Pos { ptr, layout, set: Init::Legacy }
    }
    /// Returns false when Firedancer returned NULL.
    fn init(&mut self, init: Init, big_endian: bool) -> bool {
        self.set = init;
        let r = unsafe {
            match init {
                Init::Legacy => fd_poseidon_init(self.ptr, big_endian as c_int),
                Init::Bls if shim_variant() as u64 == VARIANT_BASELINE => fd_poseidon_bls12_381_init(self.ptr, big_endian as c_int),
                Init::Bls => fd_poseidon_init(self.ptr, big_endian as c_int),
            }
        };
        !r.is_null()
    }
    /// Passes data.len() as sz. Returns false when Firedancer returned NULL.
    fn append(&mut self, data: &[u8]) -> bool {
        let r = unsafe {
            match self.set {
                Init::Legacy => fd_poseidon_append(self.ptr, data.as_ptr(), data.len() as c_ulong),
                Init::Bls => fd_poseidon_bls12_381_append(self.ptr, data.as_ptr(), data.len() as c_ulong),
            }
        };
        !r.is_null()
    }
    /// Returns false when Firedancer returned NULL.
    fn fini(&mut self, out: &mut [u8; 32]) -> bool {
        let r = unsafe {
            match self.set {
                Init::Legacy => fd_poseidon_fini(self.ptr, out.as_mut_ptr()),
                Init::Bls => fd_poseidon_bls12_381_fini(self.ptr, out.as_mut_ptr()),
            }
        };
        !r.is_null()
    }
    /// init, one append per input, fini. None as soon as one step fails.
    fn hash(&mut self, init: Init, big_endian: bool, inputs: &[[u8; 32]]) -> Option<[u8; 32]> {
        if !self.init(init, big_endian) {
            return None;
        }
        for i in inputs {
            if !self.append(i) {
                return None;
            }
        }
        let mut out = [0u8; 32];
        if self.fini(&mut out) {
            Some(out)
        } else {
            None
        }
    }
}

impl Drop for Pos {
    fn drop(&mut self) {
        unsafe { dealloc(self.ptr as *mut u8, self.layout) }
    }
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn next_bytes32(&mut self) -> [u8; 32] {
        let mut b = [0u8; 32];
        for chunk in b.chunks_mut(8) {
            chunk.copy_from_slice(&self.next_u64().to_le_bytes());
        }
        b
    }
    /// 256 random bits reduced modulo the field order.
    fn next_field<F: PrimeField>(&mut self) -> F {
        F::from_le_bytes_mod_order(&self.next_bytes32())
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn le32<F: PrimeField>(x: &F) -> [u8; 32] {
    let v = x.into_bigint().to_bytes_le();
    let mut out = [0u8; 32];
    out.copy_from_slice(&v);
    out
}

fn rev(b: &[u8; 32]) -> [u8; 32] {
    let mut out = *b;
    out.reverse();
    out
}

fn limbs_le(b: &[u8; 32]) -> U256 {
    let mut l = [0u64; 4];
    for i in 0..4 {
        l[i] = u64::from_le_bytes(b[8 * i..8 * i + 8].try_into().unwrap());
    }
    U256(l)
}

fn bytes_of(u: &U256) -> [u8; 32] {
    let mut b = [0u8; 32];
    for i in 0..4 {
        b[8 * i..8 * i + 8].copy_from_slice(&u.0[i].to_le_bytes());
    }
    b
}

fn hex32(s: &str) -> [u8; 32] {
    assert_eq!(s.len(), 64);
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).expect("hex");
    }
    out
}

/// 256-bit little-endian integer plus a small value, no reduction.
fn add_small(b: &[u8; 32], k: u64) -> [u8; 32] {
    let mut l = limbs_le(b).0;
    let mut carry = k;
    for limb in l.iter_mut() {
        let (v, c) = limb.overflowing_add(carry);
        *limb = v;
        carry = c as u64;
    }
    assert_eq!(carry, 0);
    bytes_of(&U256(l))
}

fn sub_small(b: &[u8; 32], k: u64) -> [u8; 32] {
    let mut l = limbs_le(b).0;
    let mut borrow = k;
    for limb in l.iter_mut() {
        let (v, c) = limb.overflowing_sub(borrow);
        *limb = v;
        borrow = c as u64;
    }
    assert_eq!(borrow, 0);
    bytes_of(&U256(l))
}

// ---------------------------------------------------------------------------
// Reference 2 for BLS12-381: plain arkworks, written from the constants file.
// State [0, in_1..in_n], textbook rounds (add constants, x^5, full MDS matrix),
// output = first state element.
// ---------------------------------------------------------------------------

struct PlainWidth {
    partial_rounds: usize,
    ark: Vec<BlsFr>,
    /// Row-major.
    mds: Vec<BlsFr>,
}

struct PlainBls {
    /// Index = width t (2..=13).
    widths: Vec<Option<PlainWidth>>,
}

impl PlainBls {
    fn from_txt(txt: &str) -> Self {
        let mut widths: Vec<Option<PlainWidth>> = (0..14).map(|_| None).collect();
        let mut lines = txt.lines();
        while let Some(h) = lines.next() {
            let f: Vec<&str> = h.split(' ').collect();
            assert!(f.len() == 4 && f[0] == "T");
            let t: usize = f[1].parse().unwrap();
            let rf: usize = f[2].parse().unwrap();
            let rp: usize = f[3].parse().unwrap();
            assert_eq!(rf, 8);
            let mut take = |n: usize| -> Vec<BlsFr> {
                (0..n)
                    .map(|_| {
                        let be = hex32(lines.next().expect("truncated table"));
                        let x = BlsFr::from_be_bytes_mod_order(&be);
                        // canonical: the reduction did not change the value
                        assert_eq!(rev(&le32(&x)), be);
                        x
                    })
                    .collect()
            };
            let ark = take((rf + rp) * t);
            let mds = take(t * t);
            widths[t] = Some(PlainWidth { partial_rounds: rp, ark, mds });
        }
        PlainBls { widths }
    }

    fn hash(&self, inputs: &[BlsFr]) -> BlsFr {
        let t = inputs.len() + 1;
        let w = self.widths[t].as_ref().expect("width");
        let mut state: Vec<BlsFr> = Vec::with_capacity(t);
        state.push(BlsFr::from(0u64));
        state.extend_from_slice(inputs);
        let pow5 = |x: BlsFr| {
            let x2 = x * x;
            x2 * x2 * x
        };
        let rounds = 8 + w.partial_rounds;
        let mut next = vec![BlsFr::from(0u64); t];
        for round in 0..rounds {
            for i in 0..t {
                state[i] += w.ark[round * t + i];
            }
            if round < 4 || round >= 4 + w.partial_rounds {
                for s in state.iter_mut() {
                    *s = pow5(*s);
                }
            } else {
                state[0] = pow5(state[0]);
            }
            for i in 0..t {
                let mut acc = BlsFr::from(0u64);
                for j in 0..t {
                    acc += state[j] * w.mds[i * t + j];
                }
                next[i] = acc;
            }
            state.copy_from_slice(&next);
        }
        state[0]
    }
}

/// Reference 1 for BLS12-381: the Agave-side prototype's patched solana-poseidon.
fn vendored_bls(big_endian: bool, inputs: &[[u8; 32]]) -> Option<[u8; 32]> {
    let slices: Vec<&[u8]> = inputs.iter().map(|x| &x[..]).collect();
    let e = if big_endian { Endianness::BigEndian } else { Endianness::LittleEndian };
    solana_poseidon::hashv(Parameters::Bls12381X5, e, &slices).ok().map(|h| h.to_bytes())
}

// ---------------------------------------------------------------------------
// CPU
// ---------------------------------------------------------------------------

/// Same order as the bits of shim_cpu_features() in shim.c.
const CPU_FEATURES: [&str; 33] = [
    "sse3", "ssse3", "sse4.1", "sse4.2", "popcnt", "avx", "avx2", "fma", "bmi1", "bmi2", "adx", "lzcnt", "movbe", "aes",
    "pclmulqdq", "sha", "avx512f", "avx512bw", "avx512cd", "avx512dq", "avx512vl", "avx512ifma", "avx512vbmi", "gfni",
    "vaes", "vpclmulqdq", "f16c", "avx512vnni", "avx512bitalg", "avx512vbmi2", "avx512vpopcntdq", "avx512bf16", "sse4a",
];

#[cfg(target_arch = "x86_64")]
fn cpu_has(i: usize) -> bool {
    match i {
        0 => std::is_x86_feature_detected!("sse3"),
        1 => std::is_x86_feature_detected!("ssse3"),
        2 => std::is_x86_feature_detected!("sse4.1"),
        3 => std::is_x86_feature_detected!("sse4.2"),
        4 => std::is_x86_feature_detected!("popcnt"),
        5 => std::is_x86_feature_detected!("avx"),
        6 => std::is_x86_feature_detected!("avx2"),
        7 => std::is_x86_feature_detected!("fma"),
        8 => std::is_x86_feature_detected!("bmi1"),
        9 => std::is_x86_feature_detected!("bmi2"),
        10 => std::is_x86_feature_detected!("adx"),
        11 => std::is_x86_feature_detected!("lzcnt"),
        12 => std::is_x86_feature_detected!("movbe"),
        13 => std::is_x86_feature_detected!("aes"),
        14 => std::is_x86_feature_detected!("pclmulqdq"),
        15 => std::is_x86_feature_detected!("sha"),
        16 => std::is_x86_feature_detected!("avx512f"),
        17 => std::is_x86_feature_detected!("avx512bw"),
        18 => std::is_x86_feature_detected!("avx512cd"),
        19 => std::is_x86_feature_detected!("avx512dq"),
        20 => std::is_x86_feature_detected!("avx512vl"),
        21 => std::is_x86_feature_detected!("avx512ifma"),
        22 => std::is_x86_feature_detected!("avx512vbmi"),
        23 => std::is_x86_feature_detected!("gfni"),
        24 => std::is_x86_feature_detected!("vaes"),
        25 => std::is_x86_feature_detected!("vpclmulqdq"),
        26 => std::is_x86_feature_detected!("f16c"),
        27 => std::is_x86_feature_detected!("avx512vnni"),
        28 => std::is_x86_feature_detected!("avx512bitalg"),
        29 => std::is_x86_feature_detected!("avx512vbmi2"),
        30 => std::is_x86_feature_detected!("avx512vpopcntdq"),
        31 => std::is_x86_feature_detected!("avx512bf16"),
        32 => std::is_x86_feature_detected!("sse4a"),
        _ => false,
    }
}

#[cfg(not(target_arch = "x86_64"))]
fn cpu_has(_i: usize) -> bool {
    false
}

/// (brand string, CPUID.(EAX=7,ECX=0):EBX bit 8 = BMI2, bit 19 = ADX), read with
/// the CPUID instruction.
#[cfg(target_arch = "x86_64")]
fn cpuid_info() -> Option<(String, bool, bool)> {
    use std::arch::x86_64::{__cpuid, __cpuid_count};
    #[allow(unused_unsafe)]
    let (max_basic, max_ext) = unsafe { (__cpuid(0).eax, __cpuid(0x8000_0000).eax) };
    let mut brand = String::new();
    if max_ext >= 0x8000_0004 {
        let mut bytes: Vec<u8> = Vec::new();
        for leaf in 0x8000_0002u32..=0x8000_0004 {
            #[allow(unused_unsafe)]
            let r = unsafe { __cpuid(leaf) };
            for reg in [r.eax, r.ebx, r.ecx, r.edx] {
                bytes.extend_from_slice(&reg.to_le_bytes());
            }
        }
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        brand = String::from_utf8_lossy(&bytes[..end]).split_whitespace().collect::<Vec<_>>().join(" ");
    }
    let (bmi2, adx) = if max_basic >= 7 {
        #[allow(unused_unsafe)]
        let r = unsafe { __cpuid_count(7, 0) };
        ((r.ebx >> 8) & 1 == 1, (r.ebx >> 19) & 1 == 1)
    } else {
        (false, false)
    };
    Some((brand, bmi2, adx))
}

#[cfg(not(target_arch = "x86_64"))]
fn cpuid_info() -> Option<(String, bool, bool)> {
    None
}

// ---------------------------------------------------------------------------
// Constants of the compiled code
// ---------------------------------------------------------------------------

/// -1/p mod 2^64 for an odd p (Newton iteration on the low limb).
fn neg_inv_64(p0: u64) -> u64 {
    let mut inv: u64 = 1;
    for _ in 0..6 {
        inv = inv.wrapping_mul(2u64.wrapping_sub(p0.wrapping_mul(inv)));
    }
    inv.wrapping_neg()
}

fn check_constants() -> (usize, usize) {
    let c = |i: u64| unsafe { shim_const(i as c_ulong) } as u64;
    let bn_r = <BnFr as PrimeField>::MODULUS.0;
    let mut want: Vec<u64> = Vec::new();
    want.extend_from_slice(&bn_r);
    want.push(neg_inv_64(bn_r[0]));
    let equal = want.iter().enumerate().filter(|(i, w)| c(*i as u64) == **w).count();
    (want.len(), equal)
}

/// Group h: the expected hash the patch adds to Firedancer's unit test,
/// computed here three ways. The unit test starts from h = 0 and, for n = 1 to
/// 12, replaces h by the hash of n times h, big endian.
fn unit_test_chain(mut hash: impl FnMut(&[[u8; 32]]) -> Option<[u8; 32]>) -> Option<[u8; 32]> {
    let mut h = [0u8; 32];
    for n in 1..=12 {
        h = hash(&vec![h; n])?;
    }
    Some(h)
}

/// The "\x.." string literals of the tree's test_poseidon.c, in file order:
/// the BLS12-381 modulus and the expected hash, big endian.
fn unit_test_literals() -> Vec<Vec<u8>> {
    let c = std::fs::read_to_string(env!("FD_TEST_POSEIDON_C")).expect("test_poseidon.c");
    let hex = |l: &str| l.split("\\x").skip(1).map(|b| u8::from_str_radix(b, 16).ok()).collect();
    c.split('"').filter(|l| l.starts_with("\\x")).filter_map(hex).collect()
}

// ---------------------------------------------------------------------------
// Groups
// ---------------------------------------------------------------------------

struct Vector {
    big_endian: bool,
    inputs: Vec<[u8; 32]>,
    output: [u8; 32],
}

/// Reads the "vectors" array of test-vectors.json. The file has one vector per
/// line, each an object with "endianness", "inputs" and "output".
fn parse_vectors(json: &str) -> Vec<Vector> {
    let mut out = Vec::new();
    let quoted_after = |line: &str, key: &str| -> String {
        let at = line.find(key).unwrap_or_else(|| panic!("{key} missing"));
        let rest = &line[at + key.len()..];
        let a = rest.find('"').expect("quote");
        let b = rest[a + 1..].find('"').expect("quote");
        rest[a + 1..a + 1 + b].to_string()
    };
    let mut in_vectors = false;
    for line in json.lines() {
        if line.trim_start().starts_with("\"vectors\": [") {
            in_vectors = true;
            continue;
        }
        if !in_vectors {
            continue;
        }
        if line.trim_start().starts_with(']') {
            break;
        }
        let endianness = quoted_after(line, "\"endianness\":");
        let big_endian = match endianness.as_str() {
            "big" => true,
            "little" => false,
            other => panic!("endianness {other}"),
        };
        let at = line.find("\"inputs\": [").expect("inputs");
        let rest = &line[at + "\"inputs\": [".len()..];
        let end = rest.find(']').expect("inputs end");
        let inputs: Vec<[u8; 32]> = rest[..end].split(',').map(|x| hex32(x.trim().trim_matches('"'))).collect();
        let output = hex32(&quoted_after(line, "\"output\":"));
        out.push(Vector { big_endian, inputs, output });
    }
    out
}

struct RandomResult {
    hashes: usize,
    fd_ok: usize,
    eq_vendored: usize,
    eq_plain: usize,
    /// Firedancer outputs in order: for each input set, little endian then big endian.
    outputs: Vec<u8>,
}

/// Group b for one input count.
fn random_bls(n: usize, plain: &PlainBls) -> RandomResult {
    let mut rng = SplitMix64(SEED_BLS + n as u64);
    let mut pos = Pos::new();
    let mut res = RandomResult { hashes: 0, fd_ok: 0, eq_vendored: 0, eq_plain: 0, outputs: Vec::with_capacity(RANDOM_PER_COUNT * 64) };
    for _ in 0..RANDOM_PER_COUNT {
        let elems: Vec<BlsFr> = (0..n).map(|_| rng.next_field::<BlsFr>()).collect();
        let le: Vec<[u8; 32]> = elems.iter().map(le32).collect();
        let be: Vec<[u8; 32]> = le.iter().map(rev).collect();
        let want_le = le32(&plain.hash(&elems));
        for (big_endian, inputs, want) in [(false, &le, want_le), (true, &be, rev(&want_le))] {
            res.hashes += 1;
            let got = pos.hash(Init::Bls, big_endian, inputs);
            if let Some(g) = got {
                res.fd_ok += 1;
                res.outputs.extend_from_slice(&g);
                if g == want {
                    res.eq_plain += 1;
                }
                if vendored_bls(big_endian, inputs) == Some(g) {
                    res.eq_vendored += 1;
                }
            } else {
                res.outputs.extend_from_slice(&[0u8; 32]);
            }
        }
    }
    res
}

struct Bn254Result {
    hashes: usize,
    eq_light_legacy: usize,
}

/// Group c for one input count.
fn random_bn254(n: usize) -> Bn254Result {
    let mut rng = SplitMix64(SEED_BN254 + n as u64);
    let mut pos = Pos::new();
    let mut light = Poseidon::<BnFr>::new_circom(n).expect("light-poseidon");
    let mut res = Bn254Result { hashes: 0, eq_light_legacy: 0 };
    for _ in 0..RANDOM_PER_COUNT {
        let le: Vec<[u8; 32]> = (0..n).map(|_| le32(&rng.next_field::<BnFr>())).collect();
        let be: Vec<[u8; 32]> = le.iter().map(rev).collect();
        for (big_endian, inputs) in [(false, &le), (true, &be)] {
            res.hashes += 1;
            let slices: Vec<&[u8]> = inputs.iter().map(|x| &x[..]).collect();
            let want: Option<[u8; 32]> =
                if big_endian { light.hash_bytes_be(&slices) } else { light.hash_bytes_le(&slices) }.ok();
            assert!(want.is_some(), "light-poseidon rejected a canonical input");
            if pos.hash(Init::Legacy, big_endian, inputs) == want {
                res.eq_light_legacy += 1;
            }
        }
    }
    res
}

struct Checks {
    total: usize,
    passed: usize,
    lines: Vec<String>,
}

impl Checks {
    fn add(&mut self, label: &str, ok: bool) {
        self.total += 1;
        if ok {
            self.passed += 1;
        }
        self.lines.push(format!("[d]   {} {label}", if ok { "ok  " } else { "FAIL" }));
    }
}

/// Group d.
fn error_behaviour(plain: &PlainBls) -> Checks {
    let mut c = Checks { total: 0, passed: 0, lines: Vec::new() };
    let mut pos = Pos::new();

    let bls_r: [u8; 32] = bytes_of(&U256(<BlsFr as PrimeField>::MODULUS.0));
    let bn_r: [u8; 32] = bytes_of(&U256(<BnFr as PrimeField>::MODULUS.0));
    let all_ones = [0xffu8; 32];
    let bls = Init::Bls;

    for big_endian in [false, true] {
        let e = if big_endian { "big endian" } else { "little endian" };
        let enc = |v: &[u8; 32]| if big_endian { rev(v) } else { *v };
        // The reference value for a single canonical little-endian integer.
        let plain_one = |v: &[u8; 32]| -> [u8; 32] {
            let x = BlsFr::from_le_bytes_mod_order(v);
            assert_eq!(le32(&x), *v);
            enc(&le32(&plain.hash(&[x])))
        };

        // Non-canonical input is rejected by BLS12-381.
        for (name, v) in [("r", bls_r), ("r+1", add_small(&bls_r, 1)), ("2^256-1", all_ones)] {
            let ok = pos.init(bls, big_endian) && !pos.append(&enc(&v));
            c.add(&format!("BLS12-381, {e}: input {name} rejected by append"), ok);
        }
        // The largest canonical value is accepted.
        let r_minus_1 = sub_small(&bls_r, 1);
        let got = pos.hash(bls, big_endian, &[enc(&r_minus_1)]);
        c.add(&format!("BLS12-381, {e}: input r-1 accepted, hash equals the plain arkworks reference"), got == Some(plain_one(&r_minus_1)));

        // Values in [BN254 modulus, r): accepted by BLS12-381, rejected by BN254.
        for (name, v) in [("BN254 modulus", bn_r), ("BN254 modulus + 1", add_small(&bn_r, 1)), ("r-1", r_minus_1)] {
            let got = pos.hash(bls, big_endian, &[enc(&v)]);
            c.add(&format!("BLS12-381, {e}: input {name} accepted, hash equals the plain arkworks reference"), got == Some(plain_one(&v)));
            let ok = pos.init(Init::Legacy, big_endian) && !pos.append(&enc(&v));
            c.add(&format!("BN254 (fd_poseidon_init), {e}: input {name} rejected by append"), ok);
        }
        // The largest canonical BN254 value is still accepted by BN254.
        let bn_r_minus_1 = sub_small(&bn_r, 1);
        let mut light = Poseidon::<BnFr>::new_circom(1).expect("light-poseidon");
        let v = enc(&bn_r_minus_1);
        let want = if big_endian { light.hash_bytes_be(&[&v[..]]) } else { light.hash_bytes_le(&[&v[..]]) }.ok();
        c.add(
            &format!("BN254 (fd_poseidon_init), {e}: input BN254 modulus - 1 accepted, hash equals light-poseidon"),
            want.is_some() && pos.hash(Init::Legacy, big_endian, &[v]) == want,
        );

        // 13 inputs: the 13th append is rejected, the 12 before are still hashed.
        let mut rng = SplitMix64(0x13_0000 + big_endian as u64);
        let elems: Vec<BlsFr> = (0..12).map(|_| rng.next_field::<BnFr>()).map(|x| BlsFr::from_le_bytes_mod_order(&le32(&x))).collect();
        let inputs: Vec<[u8; 32]> = elems.iter().map(|x| enc(&le32(x))).collect();
        let mut ok = pos.init(bls, big_endian);
        for i in &inputs {
            ok &= pos.append(i);
        }
        let thirteenth_rejected = !pos.append(&inputs[0]);
        let mut out = [0u8; 32];
        let fini_ok = pos.fini(&mut out);
        c.add(&format!("BLS12-381, {e}: 12 inputs accepted, the 13th append rejected"), ok && thirteenth_rejected);
        c.add(
            &format!("BLS12-381, {e}: after the rejected 13th append, fini gives the hash of the 12 inputs"),
            fini_ok && out == enc(&le32(&plain.hash(&elems))),
        );
        let mut ok = pos.init(Init::Legacy, big_endian);
        for i in &inputs {
            ok &= pos.append(i);
        }
        c.add(&format!("BN254 (fd_poseidon_init), {e}: 12 inputs accepted, the 13th append rejected"), ok && !pos.append(&inputs[0]));

        // Zero inputs: fini fails and leaves the output buffer alone.
        for (name, init) in [("BLS12-381", bls), ("BN254 (fd_poseidon_init)", Init::Legacy)] {
            let mut out = [0xabu8; 32];
            let ok = pos.init(init, big_endian) && !pos.fini(&mut out) && out == [0xabu8; 32];
            c.add(&format!("{name}, {e}: zero inputs, fini rejected, output buffer unchanged"), ok);
        }

        // A rejected input is not appended.
        let x = inputs[0];
        let ok = pos.init(bls, big_endian) && !pos.append(&enc(&bls_r)) && pos.append(&x) && {
            let mut out = [0u8; 32];
            pos.fini(&mut out) && Some(out) == pos.hash(bls, big_endian, &[x])
        };
        c.add(&format!("BLS12-381, {e}: a rejected input is not appended (hash equals the hash without it)"), ok);
    }

    // Wrong input size.
    let buf = [0u8; 64];
    for sz in [0usize, 1, 31, 33, 64] {
        let ok = pos.init(bls, false) && !pos.append(&buf[..sz]);
        c.add(&format!("BLS12-381: input of {sz} bytes rejected by append"), ok);
    }
    // The baseline prototype had six more checks through
    // fd_poseidon_init_with_params with params 0, and three for an unknown
    // params value. This patch has no such function and no params value in the
    // library: the parameter set is chosen by the function name, and an unknown
    // value of the syscall argument is rejected in the syscall layer.
    for sz in [0usize, 1, 31, 33, 64] {
        let ok = pos.init(Init::Legacy, false) && !pos.append(&buf[..sz]);
        c.add(&format!("BN254 (fd_poseidon_init): input of {sz} bytes rejected by append"), ok);
    }
    // NULL is passed through, as in the BN254 functions (chaining).
    let mut out = [0xabu8; 32];
    let null = std::ptr::null_mut::<c_void>();
    let ok = unsafe {
        fd_poseidon_init(null, 0).is_null()
            && fd_poseidon_bls12_381_append(null, buf.as_ptr(), 32).is_null()
            && fd_poseidon_bls12_381_fini(null, out.as_mut_ptr()).is_null()
    } && out == [0xabu8; 32];
    c.add("BLS12-381: init, append and fini return NULL for pos = NULL, output buffer unchanged", ok);
    c
}

/// Group g: the BLS12-381 field operations against arkworks.
/// Returns (operations compared, equal).
fn field_functions() -> (usize, usize) {
    let r = U256(<BlsFr as PrimeField>::MODULUS.0);
    let r_bytes = bytes_of(&r);
    let r_inv_mont = BlsFr::from(2u64).pow([256u64]).inverse().expect("inverse");
    let big_r = BlsFr::from(2u64).pow([256u64]);
    let fr = |u: &U256| BlsFr::from_le_bytes_mod_order(&bytes_of(u));
    let to_u = |x: &BlsFr| limbs_le(&le32(x));

    let mut rng = SplitMix64(SEED_FIELD);
    let mut operands: Vec<(U256, U256)> = Vec::new();
    let edge: Vec<U256> = vec![
        U256([0, 0, 0, 0]),
        U256([1, 0, 0, 0]),
        U256([2, 0, 0, 0]),
        limbs_le(&sub_small(&r_bytes, 1)),
        limbs_le(&sub_small(&r_bytes, 2)),
        U256([u64::MAX, 0, 0, 0]),
        U256([0, 0, 0, 1]),
    ];
    for a in &edge {
        for b in &edge {
            operands.push((*a, *b));
        }
    }
    for _ in 0..FIELD_PAIRS {
        operands.push((to_u(&rng.next_field::<BlsFr>()), to_u(&rng.next_field::<BlsFr>())));
    }

    let (mut compared, mut equal) = (0usize, 0usize);
    let mut cmp = |got: U256, want: BlsFr| {
        compared += 1;
        if got == to_u(&want) {
            equal += 1;
        }
    };
    for (a, b) in &operands {
        let (fa, fb) = (fr(a), fr(b));
        let mut out = U256([0; 4]);
        unsafe { shim_bls_add(&mut out, a, b) };
        cmp(out, fa + fb);
        unsafe { shim_bls_mul(&mut out, a, b) };
        cmp(out, fa * fb * r_inv_mont);
        unsafe { shim_bls_sqr(&mut out, a) };
        cmp(out, fa * fa * r_inv_mont);
        unsafe { shim_bls_to_mont(&mut out, a) };
        cmp(out, fa * big_r);
        unsafe { shim_bls_from_mont(&mut out, a) };
        cmp(out, fa * r_inv_mont);
    }
    // validate: 1 below r, 0 from r on.
    for (v, want) in [
        (U256([0, 0, 0, 0]), 1),
        (limbs_le(&sub_small(&r_bytes, 1)), 1),
        (r, 0),
        (limbs_le(&add_small(&r_bytes, 1)), 0),
        (U256([u64::MAX; 4]), 0),
        (U256([0, 0, 0, r.0[3] + 1]), 0),
        (U256([u64::MAX, u64::MAX, u64::MAX, r.0[3] - 1]), 1),
    ] {
        compared += 1;
        if unsafe { shim_bls_validate(&v) } == want {
            equal += 1;
        }
    }
    (compared, equal)
}

fn timing(has_bls: bool) {
    use std::time::Instant;
    let mut rng = SplitMix64(0x71_0000);
    // Canonical for both fields: reduced modulo the smaller modulus.
    // 1,024 different sets in turn, so that the processor cannot learn the branches of one repeated hash.
    let sets: Vec<Vec<[u8; 32]>> = (0..1024).map(|_| (0..12).map(|_| le32(&rng.next_field::<BnFr>())).collect()).collect();
    let mut next = 0;
    let mut pos = Pos::new();
    println!("nanoseconds per hash, new inputs for every hash, through Firedancer's code (init, one append per input, fini), little endian");
    println!("each figure: min and median of 21 repetitions; one repetition is 2000 hashes (500 from 4 inputs up)");
    for n in 1usize..=12 {
        let per_rep = if n > 3 { 500 } else { 2000 };
        let mut line = format!("inputs {n:>2}:");
        let mut mins = Vec::new();
        for (name, init) in [("BN254", Init::Legacy), ("BLS12-381", Init::Bls)] {
            if init == Init::Bls && !has_bls {
                continue;
            }
            let mut samples: Vec<f64> = Vec::new();
            let mut sink = 0u8;
            for _ in 0..21 {
                let start = Instant::now();
                for _ in 0..per_rep {
                    next = (next + 1) % sets.len();
                    let out = pos.hash(init, false, &sets[next][..n]).expect("hash");
                    sink ^= out[0];
                }
                samples.push(start.elapsed().as_nanos() as f64 / per_rep as f64);
            }
            std::hint::black_box(sink);
            samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let (min, median) = (samples[0], samples[samples.len() / 2]);
            mins.push(min);
            line.push_str(&format!("  {name} min {min:>9.1} median {median:>9.1}"));
        }
        if has_bls {
            line.push_str(&format!("  BLS12-381/BN254 (min) {:.3}", mins[1] / mins[0]));
        }
        println!("{line}");
    }
}

fn main() {
    let timing_mode = std::env::args().skip(1).any(|a| a == "--timing");
    if std::env::args().skip(1).any(|a| a != "--timing") {
        eprintln!("usage: fdhash [--timing]");
        std::process::exit(2);
    }

    // --- e. what was compiled, and whether this CPU can run it ---------------
    let flags = unsafe { shim_path_flags() } as u64;
    let compiled = unsafe { shim_cpu_features() } as u64;
    let compiler = unsafe { CStr::from_ptr(shim_compiler()) }.to_string_lossy().into_owned();
    let asm_branch = flags & 8 != 0;
    let cpu = cpuid_info();
    let host = format!("{} {}", std::env::consts::ARCH, std::env::consts::OS);

    println!("fdhash: the patched Firedancer Poseidon, compiled natively, against independent Rust implementations");
    print!("{BUILD_REPORT}");
    println!(
        "[e] compiled code path: FD_HAS_X86 {}, __BMI2__ {}, __ADX__ {}, FD_HAS_INT128 {}, USE_FIAT_CRYPTO_MUL {}, FD_HAS_AVX {}, FD_HAS_AVX512 {}",
        flags & 1,
        (flags >> 1) & 1,
        (flags >> 2) & 1,
        (flags >> 5) & 1,
        (flags >> 4) & 1,
        (flags >> 6) & 1,
        (flags >> 7) & 1
    );
    let branch = if asm_branch {
        "ASSEMBLY branch of fd_uint256_mul.h (src/ballet/bigint/fd_uint256_mul.inc: mulx, adcx, adox)"
    } else {
        "portable C branch of fd_uint256_mul.h"
    };
    println!("[e] multiplication fd_uint256_mul_mod_p (BN254; also BLS12-381, except in alternatives/blst): {branch}");
    println!(
        "[e] fd_poseidon_t: {} bytes, alignment {}",
        unsafe { shim_poseidon_footprint() },
        unsafe { shim_poseidon_align() }
    );
    let compiled_names: Vec<&str> = (0..CPU_FEATURES.len()).filter(|i| compiled >> i & 1 == 1).map(|i| CPU_FEATURES[i]).collect();
    let mut missing: Vec<&str> = Vec::new();
    match &cpu {
        Some((brand, bmi2, adx)) => {
            println!("[e] host CPU (CPUID brand string): {brand}");
            println!("[e] CPUID leaf 7 subleaf 0 EBX: bit 8 (BMI2) {}, bit 19 (ADX) {}", *bmi2 as u8, *adx as u8);
            println!("[e] x86 extensions the compiler was allowed to use (-march): {}", compiled_names.join(" "));
            for i in 0..CPU_FEATURES.len() {
                if compiled >> i & 1 == 1 && !cpu_has(i) {
                    missing.push(CPU_FEATURES[i]);
                }
            }
            if asm_branch && !(*bmi2 && *adx) && !missing.contains(&"bmi2") && !missing.contains(&"adx") {
                missing.push("bmi2/adx (CPUID leaf 7)");
            }
            println!(
                "[e] every one of them is reported by this CPU: {}",
                if missing.is_empty() { "yes".to_string() } else { format!("NO, missing: {}", missing.join(" ")) }
            );
        }
        None => {
            println!("[e] host is not x86-64: no CPUID, and FD_HAS_X86 is {}", flags & 1);
            if flags & 1 != 0 {
                missing.push("x86-64");
            }
        }
    }
    let sentence = format!(
        "Run on {host}{}, compiler {compiler}, {MACHINE_DESC}, multiplication branch: {}.",
        match &cpu {
            Some((brand, _, _)) => format!(", CPU {brand}"),
            None => String::new(),
        },
        if asm_branch { "assembly (mulx, adcx, adox)" } else { "portable C" }
    );
    if !missing.is_empty() {
        println!("[e] REFUSED: the code was compiled for features this CPU does not report. No Firedancer hash was called.");
        println!("{sentence}");
        println!("RESULT: FAIL (refused to run)");
        std::process::exit(2);
    }

    let variant = unsafe { shim_variant() } as u64;
    println!(
        "[e] tree that was compiled: {}",
        match variant {
            VARIANT_PATCH => "this folder's patch (fd_poseidon_bls12_381.c compiles fd_poseidon.c a second time)",
            VARIANT_BASELINE => "the baseline prototype (fd_poseidon_tmpl.c, fd_poseidon_init_with_params); only --timing is supported for it",
            VARIANT_UNPATCHED => "the unpatched commit (BN254 only); only --timing is supported for it",
            _ => "unknown",
        }
    );

    if timing_mode {
        timing(variant != VARIANT_UNPATCHED);
        println!("{sentence}");
        return;
    }
    if variant != VARIANT_PATCH {
        println!("RESULT: FAIL (the checks need the tree with this folder's patch; this tree only supports --timing)");
        std::process::exit(1);
    }

    let mut pass = true;

    // --- inputs -----------------------------------------------------------------
    let json_sha = sha256_hex(TEST_VECTORS_JSON.as_bytes());
    let txt_sha = sha256_hex(BLS_PARAMS_TXT.as_bytes());
    println!(
        "[input] test-vectors.json sha256 {json_sha}, expected {TEST_VECTORS_JSON_SHA256}: {}",
        if json_sha == TEST_VECTORS_JSON_SHA256 { "yes" } else { "NO" }
    );
    println!(
        "[input] vendor/solana-poseidon/src/bls12381_x5_params.txt sha256 {txt_sha}, expected {BLS_PARAMS_TXT_SHA256}: {}",
        if txt_sha == BLS_PARAMS_TXT_SHA256 { "yes" } else { "NO" }
    );
    if json_sha != TEST_VECTORS_JSON_SHA256 || txt_sha != BLS_PARAMS_TXT_SHA256 {
        println!("{sentence}");
        println!("RESULT: FAIL (an input file does not have the expected digest)");
        std::process::exit(1);
    }
    let plain = PlainBls::from_txt(BLS_PARAMS_TXT);

    let (n_const, eq_const) = check_constants();
    println!(
        "[const] constants of the compiled code (BN254 r and -1/r mod 2^64; the BLS12-381 ones are checked in [g]) against values recomputed with arkworks: words compared {n_const}, equal {eq_const}"
    );
    pass &= n_const == eq_const;

    // --- a. the published vectors ---------------------------------------------------
    let vectors = parse_vectors(TEST_VECTORS_JSON);
    let mut pos = Pos::new();
    let (mut a_fd, mut a_vendored, mut a_plain) = (0usize, 0usize, 0usize);
    for v in &vectors {
        if pos.hash(Init::Bls, v.big_endian, &v.inputs) == Some(v.output) {
            a_fd += 1;
        }
        if vendored_bls(v.big_endian, &v.inputs) == Some(v.output) {
            a_vendored += 1;
        }
        let elems: Vec<BlsFr> = v
            .inputs
            .iter()
            .map(|b| if v.big_endian { BlsFr::from_be_bytes_mod_order(b) } else { BlsFr::from_le_bytes_mod_order(b) })
            .collect();
        let want = le32(&plain.hash(&elems));
        if (if v.big_endian { rev(&want) } else { want }) == v.output {
            a_plain += 1;
        }
    }
    let n_be = vectors.iter().filter(|v| v.big_endian).count();
    println!(
        "[a] test-vectors.json: {} byte strings ({} big endian, {} little endian); patched Firedancer equals the expected output: {}; the two references equal it too: vendored solana-poseidon {}, plain arkworks {}",
        vectors.len(),
        n_be,
        vectors.len() - n_be,
        a_fd,
        a_vendored,
        a_plain
    );
    pass &= vectors.len() == 96 && n_be == 48 && a_fd == 96 && a_vendored == 96 && a_plain == 96;

    // --- b. random hashes, BLS12-381 ----------------------------------------------
    let plain_ref = &plain;
    let b_results: Vec<RandomResult> = std::thread::scope(|s| {
        let handles: Vec<_> = (1..=12usize).map(|n| s.spawn(move || random_bls(n, plain_ref))).collect();
        handles.into_iter().map(|h| h.join().expect("worker")).collect()
    });
    let b_hashes: usize = b_results.iter().map(|r| r.hashes).sum();
    let b_ok: usize = b_results.iter().map(|r| r.fd_ok).sum();
    let b_vendored: usize = b_results.iter().map(|r| r.eq_vendored).sum();
    let b_plain: usize = b_results.iter().map(|r| r.eq_plain).sum();
    println!(
        "[b] BLS12-381 random: {RANDOM_PER_COUNT} input sets per input count 1..12 (SplitMix64, seed 0x{SEED_BLS:016x} + input count), each in little endian and in big endian: hashes through patched Firedancer {b_hashes}, accepted {b_ok}, equal to vendored solana-poseidon {b_vendored}, equal to plain arkworks {b_plain}"
    );
    pass &= b_hashes == 2 * 12 * RANDOM_PER_COUNT && b_ok == b_hashes && b_vendored == b_hashes && b_plain == b_hashes;

    // --- c. BN254 control -----------------------------------------------------------
    let c_results: Vec<Bn254Result> = std::thread::scope(|s| {
        let handles: Vec<_> = (1..=12usize).map(|n| s.spawn(move || random_bn254(n))).collect();
        handles.into_iter().map(|h| h.join().expect("worker")).collect()
    });
    let c_hashes: usize = c_results.iter().map(|r| r.hashes).sum();
    let c_legacy: usize = c_results.iter().map(|r| r.eq_light_legacy).sum();
    println!(
        "[c] BN254 control: {RANDOM_PER_COUNT} input sets per input count 1..12 (SplitMix64, seed 0x{SEED_BN254:016x} + input count), each in little endian and in big endian: compared with light-poseidon 0.4.1 {c_hashes}; equal through fd_poseidon_init, fd_poseidon_append, fd_poseidon_fini (the only BN254 functions, the ones existing callers use) {c_legacy}"
    );
    pass &= c_hashes == 2 * 12 * RANDOM_PER_COUNT && c_legacy == c_hashes;

    // --- d. error behaviour -----------------------------------------------------------
    let d = error_behaviour(&plain);
    println!("[d] error behaviour: checks {}, passed {}", d.total, d.passed);
    for l in &d.lines {
        println!("{l}");
    }
    pass &= d.total == d.passed;

    // --- g. field functions -------------------------------------------------------------
    let (g_n, g_eq) = field_functions();
    println!(
        "[g] BLS12-381 field operations of fd_poseidon_bls12_381.c (the six that replace fd_bn254_scalar_*) add, mul, sqr, to_mont, from_mont on 49 edge pairs and {FIELD_PAIRS} random pairs (SplitMix64, seed 0x{SEED_FIELD:016x}), and validate on 7 values, against arkworks: compared {g_n}, equal {g_eq}"
    );
    pass &= g_n == g_eq;

    // --- h. the expected value of Firedancer's own unit test -----------------------------
    let h_fd = unit_test_chain(|i| pos.hash(Init::Bls, true, i));
    let h_vendored = unit_test_chain(|i| vendored_bls(true, i));
    let h_plain = unit_test_chain(|i| {
        let elems: Vec<BlsFr> = i.iter().map(|b| BlsFr::from_be_bytes_mod_order(b)).collect();
        Some(rev(&le32(&plain.hash(&elems))))
    });
    let h_c = unit_test_literals();
    let h_mod = h_c.len() == 2 && h_c[0] == BlsFr::MODULUS.to_bytes_be();
    let h_eq = |x: &Option<[u8; 32]>| if h_mod && x.is_some_and(|b| h_c[1] == b) { "yes" } else { "NO" };
    println!(
        "[h] the two values in the tree's test_poseidon.c: modulus {}; expected hash equal to patched Firedancer {}, vendored solana-poseidon {}, plain arkworks {}; plain arkworks value {:02x?}",
        if h_mod { "yes" } else { "NO" },
        h_eq(&h_fd),
        h_eq(&h_vendored),
        h_eq(&h_plain),
        h_plain.unwrap()
    );
    pass &= [&h_fd, &h_vendored, &h_plain].iter().all(|x| h_eq(x) == "yes");

    // --- s. the syscall -------------------------------------------------------------------
    #[cfg(fd_syscall)]
    {
        let (s_n, s_eq) = syscall::run();
        println!(
            "[s] sol_poseidon, the tree's fd_vm_syscall_crypto.c: gate off, one slot early, at the slot, after; parameters 0, 1, 2, 2^32, 2^32+1, 2^64-1; endianness 0, 1, 2; 0 to 13 inputs; 11 cases (valid, zeros, last input at r, r-1 and at the BN254 modulus and modulus-1, 31 and 0 bytes, unmapped result, unmapped inputs, one compute unit short). Return code, compute units, register 0 and output buffer as expected: calls {s_n}, equal {s_eq}"
        );
        pass &= s_n == s_eq;
    }
    #[cfg(not(fd_syscall))]
    println!("[s] sol_poseidon: NOT RUN (built without the cargo feature syscall)");

    // --- f. one digest over group b -------------------------------------------------------
    let mut h = Sha256::new();
    for r in &b_results {
        h.update(&r.outputs);
    }
    let digest: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    println!(
        "[f] sha256 over the {} Firedancer outputs of group b (input count 1..12, input set 0..{}, little endian then big endian, 32 bytes each): {digest}",
        b_hashes,
        RANDOM_PER_COUNT - 1
    );

    println!("{sentence}");
    if !pass {
        println!("RESULT: FAIL");
        std::process::exit(1);
    }
    if cpu.is_none() {
        println!("RESULT: PASS (portable branch only)");
    } else if !asm_branch {
        println!("RESULT: PASS (x86-64 host, but this -march selects the portable branch, not the assembly)");
    } else {
        println!("RESULT: PASS");
    }
}
