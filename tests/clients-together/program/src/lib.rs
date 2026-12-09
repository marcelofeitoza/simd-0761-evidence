//! Probe program of the two-client test. NOT production code. It is the probe of simd-poseidon-bls-validator with three
//! changes: it does not read the meter (Firedancer does not have sol_remaining_compute_units), it has more ways to place
//! the output, the descriptors and the inputs, and it can call itself.
//!
//!   [0] Call: one `sol_poseidon` call, every argument chosen by the caller.
//!       u64 nonce | u64 parameters | u64 endianness | u64 val_len | u8 result mode | u8 vals mode | u8 n |
//!       n x (u8 input mode, u64 length) | n x 33 bytes of input memory
//!       Return data: u64 return value | 32 bytes at the output (0xAA before the call) | 0xEE
//!   [1] Chain: x = H(n copies of x), `count` times for every n from first to last; fails unless the result is the expected one.
//!       u64 nonce | u64 parameters | u64 endianness | u8 first | u8 last | u16 count | 32 x | 32 expected
//!   [2] the rest is an instruction: call this program with it (CPI)
//!
//! Accounts (optional): [0] a writable record of 128 bytes owned by this program, [1] another record, read-only.
//! After a call or chain that did not abort, the output and the return value are folded into record 0, so that they reach the
//! bank hash. A call that aborts changes nothing but the fee payer, and that reaches the bank hash too.
//!
//! result mode: 0 stack | 1 does not map | 2 read-only memory | 3 the first input | 4 account data, writable (+64) |
//!              5 account data, read-only | 6 the last 16 bytes of the account data and 16 beyond | 7 the last 32 bytes of a
//!              heap of 64 KiB | 8 one byte further | 9 address 2^64 - 16 | 10 address 0 | 11 the instruction data
//! vals mode:   0 stack | 1 does not map | 2 misaligned by 4 | 3 does not map and misaligned | 4 the end of the heap |
//!              5 the end of the heap, 8 bytes further | 6 address 2^64 - 8 | 7 account data, read-only (its bytes)
//! input mode:  0 its own memory | 1 does not map | 2 account data, writable | 3 the last 16 bytes of it and 16 beyond |
//!              4 the last 32 bytes of the heap (zeros) | 5 one byte further | 6 account data, read-only |
//!              7 read-only memory (0x55...) | 8 address 2^64 - 16 | 9 the memory of input 0 | 10 the program's code
use solana_define_syscall::definitions::{sol_poseidon, sol_set_return_data};
use solana_program_error::{ProgramError, ProgramResult};

/// unmapped in sBPF v0 and v3 alike (in v3 the address 0x10 is in the read-only data)
const UNMAPPED: u64 = 0x1000_0000_0000_0010;
const HEAP_END: u64 = 0x3_0000_0000 + 65536;
const MAX: usize = 13;
const STRIDE: usize = 33;
static READ_ONLY: [u8; 32] = [0x55; 32];

pub const ERR_DATA: u32 = 0x10;
pub const ERR_RETURN_1: u32 = 0x11;
pub const ERR_WRONG_HASH: u32 = 0x12;

/// the two accounts, as addresses
struct Env {
    rec: *mut u8,
    rec_len: usize,
    ro: *const u8,
}

fn u64_at(d: &[u8], off: usize) -> u64 {
    let mut w = [0u8; 8];
    w.copy_from_slice(&d[off..off + 8]);
    u64::from_le_bytes(w)
}
/// 32 bytes the syscall wrote behind the compiler's back
fn written(p: *const u8) -> [u8; 32] {
    let mut o = [0u8; 32];
    for i in 0..32 {
        o[i] = unsafe { core::ptr::read_volatile(p.add(i)) };
    }
    o
}

#[inline(never)]
fn poseidon(a: &[u64; 5]) -> u64 {
    unsafe { sol_poseidon(a[0], a[1], a[2] as *const u8, a[3], a[4] as *mut u8) }
}

#[inline(never)]
fn call(d: &[u8], e: &Env) -> (u64, [u8; 32]) {
    let (parameters, endianness, val_len) = (u64_at(d, 8), u64_at(d, 16), u64_at(d, 24));
    let (result_mode, vals_mode, n) = (d[32], d[33], d[34] as usize);
    let (descriptors, memory) = d[35..].split_at(n * 9);
    let mut inputs = [0u8; MAX * STRIDE];
    inputs[..memory.len()].copy_from_slice(memory);
    // one spare word so that the descriptors can also be written 4 bytes off
    let mut words = [0u64; MAX * 2 + 1];
    let vals: u64 = match vals_mode {
        2 => words.as_mut_ptr() as u64 + 4,
        4 => HEAP_END - 16 * n as u64,
        5 => HEAP_END - 16 * n as u64 + 8,
        _ => words.as_mut_ptr() as u64,
    };
    if vals_mode != 5 {
        for i in 0..n {
            let address = match descriptors[i * 9] {
                1 => UNMAPPED,
                2 => e.rec as u64,
                3 => e.rec as u64 + e.rec_len as u64 - 16,
                4 => HEAP_END - 32,
                5 => HEAP_END - 31,
                6 => e.ro as u64,
                7 => READ_ONLY.as_ptr() as u64,
                8 => u64::MAX - 15,
                9 => inputs.as_ptr() as u64,
                10 => poseidon as *const () as u64,
                _ => unsafe { inputs.as_ptr().add(i * STRIDE) as u64 },
            };
            let at = (vals + 16 * i as u64) as *mut [u8; 8];
            unsafe {
                at.write_unaligned(address.to_le_bytes());
                at.add(1).write_unaligned(u64_at(descriptors, i * 9 + 1).to_le_bytes());
            }
        }
    }
    let vals = match vals_mode {
        1 => UNMAPPED,
        3 => UNMAPPED + 1,
        6 => u64::MAX - 7,
        7 => e.ro as u64,
        _ => vals,
    };
    let mut out = [0xAAu8; 32];
    let result: u64 = match result_mode {
        1 => UNMAPPED,
        2 => READ_ONLY.as_ptr() as u64,
        3 => inputs.as_mut_ptr() as u64,
        4 => e.rec as u64 + 64,
        5 => e.ro as u64,
        6 => e.rec as u64 + e.rec_len as u64 - 16,
        7 => HEAP_END - 32,
        8 => HEAP_END - 31,
        9 => u64::MAX - 15,
        10 => 0,
        11 => d.as_ptr() as u64 + 35,
        _ => out.as_mut_ptr() as u64,
    };
    let rc = poseidon(&[parameters, endianness, vals, val_len, result]);
    let shown = written(match result_mode {
        3 => inputs.as_ptr(),
        4 | 5 | 7 | 11 => result as *const u8,
        _ => out.as_ptr(),
    });
    let mut ret = [0xEEu8; 41];
    ret[..8].copy_from_slice(&rc.to_le_bytes());
    ret[8..40].copy_from_slice(&shown);
    unsafe { sol_set_return_data(ret.as_ptr(), ret.len() as u64) };
    (rc, shown)
}

#[inline(never)]
fn chain(d: &[u8]) -> Result<(u64, [u8; 32]), ProgramError> {
    let (parameters, endianness) = (u64_at(d, 8), u64_at(d, 16));
    let (first, last, count) = (d[24] as usize, d[25] as usize, u16::from_le_bytes([d[26], d[27]]));
    let mut x = [0u8; 32];
    x.copy_from_slice(&d[28..60]);
    let mut vals = [0u64; 24];
    for i in 0..12 {
        vals[2 * i] = x.as_ptr() as u64;
        vals[2 * i + 1] = 32;
    }
    for n in first..=last {
        for _ in 0..count {
            if unsafe { sol_poseidon(parameters, endianness, vals.as_ptr() as *const u8, n as u64, x.as_mut_ptr()) } != 0 {
                return Err(ProgramError::Custom(ERR_RETURN_1));
            }
        }
    }
    let x = written(x.as_ptr());
    if x[..] != d[60..92] {
        return Err(ProgramError::Custom(ERR_WRONG_HASH));
    }
    Ok((0, x))
}

/// Everything but the CPI.
fn work(data: &[u8], e: &Env) -> ProgramResult {
    let (rc, value) = match data.first() {
        Some(0) => call(&data[1..], e),
        Some(1) => chain(&data[1..])?,
        _ => return Err(ProgramError::Custom(ERR_DATA)),
    };
    if e.rec_len >= 64 {
        let d = unsafe { core::slice::from_raw_parts_mut(e.rec, 64) };
        for i in 0..32 {
            d[i] = d[i].wrapping_add(value[i]);
        }
        d[32] = d[32].wrapping_add(1);
        // depends on the order of the calls
        let mix = u64_at(d, 40).wrapping_mul(0x100000001b3).wrapping_add(rc ^ u64_at(&value, 0));
        d[40..48].copy_from_slice(&mix.to_le_bytes());
    }
    Ok(())
}

#[cfg(not(feature = "loader-v1"))]
mod entry {
    use super::*;
    use solana_account_info::AccountInfo;
    use solana_instruction::{AccountMeta, Instruction};
    use solana_pubkey::Pubkey;
    solana_program_entrypoint::entrypoint!(process_instruction);

    pub fn process_instruction(id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
        if data.first() == Some(&2) {
            // the last account is this program
            let metas = accounts[..accounts.len() - 1].iter().map(|a| if a.is_writable { AccountMeta::new(*a.key, false) } else { AccountMeta::new_readonly(*a.key, false) }).collect();
            return solana_cpi::invoke(&Instruction { program_id: *id, accounts: metas, data: data[1..].to_vec() }, accounts);
        }
        let at = |i: usize| accounts.get(i).map(|a| unsafe { ((*a.data.as_ptr()).as_mut_ptr(), a.data_len()) }).unwrap_or((core::ptr::null_mut(), 0));
        let ((rec, rec_len), (ro, _)) = (at(0), at(1));
        work(data, &Env { rec, rec_len, ro })
    }
}

#[cfg(feature = "loader-v1")]
mod entry {
    use super::*;
    solana_program_entrypoint::custom_heap_default!();
    solana_program_entrypoint::custom_panic_default!();

    /// The deprecated loader's layout: nothing is padded or aligned.
    #[no_mangle]
    pub unsafe extern "C" fn entrypoint(input: *mut u8) -> u64 {
        let word = |p: usize| (input.add(p) as *const [u8; 8]).read_unaligned();
        let num = |p: usize| u64::from_le_bytes(word(p)) as usize;
        let mut at = 8;
        let mut found = [(core::ptr::null_mut::<u8>(), 0usize); 4];
        for i in 0..num(0) {
            if *input.add(at) != 0xff {
                at += 1; // the same account again
                continue;
            }
            let len = num(at + 1 + 2 + 32 + 8);
            let data = at + 1 + 2 + 32 + 8 + 8;
            if i < 4 {
                found[i] = (input.add(data), len);
            }
            at = data + len + 32 + 1 + 8;
        }
        let len = num(at);
        let data = core::slice::from_raw_parts(input.add(at + 8), len);
        match work(data, &Env { rec: found[0].0, rec_len: found[0].1, ro: found[1].0 }) {
            Ok(()) => 0,
            Err(e) => e.into(),
        }
    }
}
