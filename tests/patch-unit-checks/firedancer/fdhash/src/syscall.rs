//! Group s: runs the tree's own fd_vm_syscall_sol_poseidon, compiled by build.rs
//! from src/flamenco/vm/syscall/fd_vm_syscall_crypto.c, and compares everything a
//! program can see (return code, compute units, register 0, output buffer) with
//! the rules of the syscall and with the hash of the vendored solana-poseidon.

use ark_ff::{BigInteger, PrimeField};
use solana_poseidon::{hashv, Endianness, Parameters};
use std::os::raw::c_int;

extern "C" {
    /// shim.c
    fn shim_syscall(arg: *const u64, state: *mut u64, heap: *mut u8, heap_sz: u32, slot: u64, feature_slot: u64) -> c_int;
}

/// What fd_vm_syscall_crypto.c calls when an address is not in a mapped region.
/// 0 is the sentinel the caller passes: not mapped.
#[no_mangle]
extern "C" fn fd_vm_mem_haddr_slow() -> u64 {
    0
}

/// Every other function fd_vm_syscall_crypto.c refers to. sol_poseidon calls
/// none of them (the other syscalls of that file do, and the logger).
macro_rules! never_called {
    ($($name:ident)*) => { $(
        #[no_mangle]
        extern "C" fn $name() {
            eprintln!("{} was called", stringify!($name));
            std::process::abort();
        }
    )* };
}
never_called! {
    fd_bn254_g1_add_syscall fd_bn254_g1_compress fd_bn254_g1_decompress fd_bn254_g1_scalar_mul_syscall
    fd_bn254_g2_add_syscall fd_bn254_g2_compress fd_bn254_g2_decompress fd_bn254_g2_scalar_mul_syscall
    fd_bn254_pairing_is_one_syscall fd_secp256k1_recover fd_log_private_0 fd_log_private_1 fd_log_private_2 fd_log_wallclock
}

/// src/flamenco/vm/fd_vm_base.h
const ERR_INVALID_LENGTH: i32 = -15;
const ERR_COMPUTE_BUDGET_EXCEEDED: i32 = -24;
const ERR_SEGFAULT: i32 = -25;
const ERR_POSEIDON_INVALID_PARAMS: i32 = 1;
const ERR_POSEIDON_INVALID_ENDIANNESS: i32 = 2;

const HEAP_VADDR: u64 = 3 << 32;
const UNMAPPED_VADDR: u64 = 5 << 32;
const DATA: usize = 1024;
const RESULT: usize = 3000;
const R0_BEFORE: u64 = 0xdead;

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Valid,
    Zeros,
    /// The last input is this big-endian value.
    Last([u8; 32]),
    /// The last input has this many bytes.
    LastLen(usize),
    ResultUnmapped,
    InputsUnmapped,
    OneUnitShort,
}

/// Returns (calls made, calls where everything is as expected).
pub fn run() -> (usize, usize) {
    let be = |m: Vec<u8>| -> [u8; 32] { m.try_into().unwrap() };
    let minus_1 = |mut m: [u8; 32]| {
        m[31] -= 1; // both moduli end in 01
        m
    };
    let bls_r = be(ark_bls12_381::Fr::MODULUS.to_bytes_be());
    let bn_r = be(ark_bn254::Fr::MODULUS.to_bytes_be());
    let cases = [
        Case::Valid,
        Case::Zeros,
        Case::Last(bls_r),
        Case::Last(minus_1(bls_r)),
        Case::Last(bn_r),
        Case::Last(minus_1(bn_r)),
        Case::LastLen(31),
        Case::LastLen(0),
        Case::ResultUnmapped,
        Case::InputsUnmapped,
        Case::OneUnitShort,
    ];
    let mut heap = vec![0u64; 1024];
    let heap_sz = (heap.len() * 8) as u32;
    let heap_ptr = heap.as_mut_ptr() as *mut u8;
    let h = unsafe { std::slice::from_raw_parts_mut(heap_ptr, heap_sz as usize) };
    let (mut calls, mut equal) = (0usize, 0usize);
    // (slot of the bank, slot at which the feature activates): off, one slot early, at the slot, after
    for (slot, feature_slot) in [(100u64, u64::MAX), (99, 100), (100, 100), (100, 0)] {
        for params in [0u64, 1, 2, 1 << 32, (1 << 32) + 1, u64::MAX] {
            for endianness in 0..=2u64 {
                // the most significant byte of an ordinary input is 0: canonical in both fields
                let msb = if endianness == 0 { 0 } else { 31 };
                for n in 0..=13usize {
                    for case in cases {
                        // the heap: the vector of (address, length), the inputs, the result
                        h.fill(0);
                        h[RESULT..RESULT + 32].fill(0xa5);
                        let mut inputs: Vec<Vec<u8>> = (0..n)
                            .map(|i| (0..32).map(|k| if case == Case::Zeros || k == msb { 0 } else { (i * 37 + k * 11 + 5) as u8 }).collect())
                            .collect();
                        if let Some(last) = inputs.last_mut() {
                            match case {
                                Case::Last(mut v) => {
                                    if endianness != 0 {
                                        v.reverse();
                                    }
                                    *last = v.to_vec();
                                }
                                Case::LastLen(len) => *last = last[..len].to_vec(),
                                _ => {}
                            }
                        }
                        for (i, v) in inputs.iter().enumerate() {
                            h[16 * i..16 * i + 8].copy_from_slice(&(HEAP_VADDR + (DATA + 64 * i) as u64).to_le_bytes());
                            h[16 * i + 8..16 * i + 16].copy_from_slice(&(v.len() as u64).to_le_bytes());
                            h[DATA + 64 * i..DATA + 64 * i + v.len()].copy_from_slice(v);
                        }
                        let cost = (61 * n * n + 542) as u64;
                        let cu = if case == Case::OneUnitShort { cost - 1 } else { 1_000_000 };
                        let vals = if case == Case::InputsUnmapped { UNMAPPED_VADDR } else { HEAP_VADDR };
                        let result = if case == Case::ResultUnmapped { UNMAPPED_VADDR } else { HEAP_VADDR + RESULT as u64 };

                        let arg = [params, endianness, vals, n as u64, result];
                        let mut state = [cu, R0_BEFORE, 0, 0];
                        let ret = unsafe { shim_syscall(arg.as_ptr(), state.as_mut_ptr(), heap_ptr, heap_sz, slot, feature_slot) };
                        let out: [u8; 32] = h[RESULT..RESULT + 32].try_into().unwrap();
                        let got = (ret, cu - state[0], state[1], out);

                        // the rules, in the order the syscall applies them
                        let unchanged = [0xa5u8; 32];
                        let want = if !(params == 0 || (params == 1 && slot >= feature_slot)) {
                            (ERR_POSEIDON_INVALID_PARAMS, 0, R0_BEFORE, unchanged)
                        } else if endianness > 1 {
                            (ERR_POSEIDON_INVALID_ENDIANNESS, 0, R0_BEFORE, unchanged)
                        } else if n > 12 {
                            (ERR_INVALID_LENGTH, 0, R0_BEFORE, unchanged)
                        } else if cu < cost {
                            (ERR_COMPUTE_BUDGET_EXCEEDED, cu, R0_BEFORE, unchanged)
                        } else if case == Case::ResultUnmapped {
                            (ERR_SEGFAULT, cost, R0_BEFORE, unchanged)
                        } else if n == 0 {
                            (0, cost, 1, unchanged)
                        } else if case == Case::InputsUnmapped {
                            (ERR_SEGFAULT, cost, R0_BEFORE, unchanged)
                        } else {
                            let slices: Vec<&[u8]> = inputs.iter().map(|x| &x[..]).collect();
                            let p = if params == 0 { Parameters::Bn254X5 } else { Parameters::Bls12381X5 };
                            let e = if endianness == 0 { Endianness::BigEndian } else { Endianness::LittleEndian };
                            match hashv(p, e, &slices) {
                                Ok(x) => (0, cost, 0, x.to_bytes()),
                                Err(_) => (0, cost, 1, unchanged),
                            }
                        };
                        calls += 1;
                        if got == want {
                            equal += 1;
                        } else if calls - equal <= 5 {
                            println!("[s]   MISMATCH slot {slot} feature slot {feature_slot} params {params} endianness {endianness} inputs {n}: got {got:?}, want {want:?}");
                        }
                    }
                }
            }
        }
    }
    (calls, equal)
}
