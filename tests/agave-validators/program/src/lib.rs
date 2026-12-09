//! Probe program of the validator test. NOT production code. Two instructions:
//!
//!   [0] Call: exactly one `sol_poseidon` call, with every argument chosen by the caller.
//!       u64 parameters | u64 endianness | u64 val_len | u8 result mode | u8 vals mode |
//!       u8 n | n x (u8 input mode, u64 length) | n x 33 bytes of input memory
//!       Return data: u64 return value | u64 units before | u64 units after | 32 bytes of output
//!       buffer (0xAA before the call) | 0xEE.
//!   [1] Chain: x = H(n copies of x), `count` times, and fail unless the result is the expected one.
//!       u64 parameters | u64 endianness | u8 first n | u8 last n | u16 count | 32 x | 32 expected
//!       `count` rounds are run for every n from first to last. The output buffer is the input.
//!
//! result mode: 0 a stack buffer, 1 an address that does not map, 2 read-only memory,
//!              3 the memory of the first input (overlap)
//! vals mode:   0 the descriptors, 1 an address that does not map, 2 misaligned by 4,
//!              3 does not map and misaligned
//! input mode:  0 the input's memory, 1 an address that does not map
//!
//! Account (optional): a record of 33 bytes owned by this program. The output is added to its
//! first 32 bytes and 1 to the last, so a hash, and whether a call fails at all, reach the state
//! and so the bank hash. Without it neither would: these transactions change nothing else.
use solana_account_info::AccountInfo;
use solana_define_syscall::definitions::{sol_poseidon, sol_remaining_compute_units, sol_set_return_data};
use solana_program_error::{ProgramError, ProgramResult};
use solana_pubkey::Pubkey;

solana_program_entrypoint::entrypoint!(process_instruction);

const UNMAPPED: u64 = 0x10;
const MAX: usize = 13;
const STRIDE: usize = 33;
static READ_ONLY: [u8; 32] = [0x55; 32];

pub const ERR_DATA: u32 = 0x10;
pub const ERR_RETURN_1: u32 = 0x11;
pub const ERR_WRONG_HASH: u32 = 0x12;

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

/// A function of its own, so that the same instructions run between the two readings of the meter
/// whatever the arguments are.
#[inline(never)]
fn metered(a: &[u64; 5], before: &mut u64, after: &mut u64) -> u64 {
    unsafe {
        *before = sol_remaining_compute_units();
        let rc = sol_poseidon(a[0], a[1], a[2] as *const u8, a[3], a[4] as *mut u8);
        *after = sol_remaining_compute_units();
        rc
    }
}

#[inline(never)]
fn call(d: &[u8]) -> Result<[u8; 32], ProgramError> {
    let (parameters, endianness, val_len) = (u64_at(d, 0), u64_at(d, 8), u64_at(d, 16));
    let (result_mode, vals_mode, n) = (d[24], d[25], d[26] as usize);
    let (descriptors, memory) = d[27..].split_at(n * 9);
    let mut inputs = [0u8; MAX * STRIDE];
    inputs[..memory.len()].copy_from_slice(memory);
    // one spare word so that the descriptors can also be written 4 bytes off
    let mut words = [0u64; MAX * 2 + 1];
    let shift = if vals_mode == 2 { 4 } else { 0 };
    let vals = unsafe { (words.as_mut_ptr() as *mut u8).add(shift) };
    for i in 0..n {
        let address = if descriptors[i * 9] == 1 { UNMAPPED } else { unsafe { inputs.as_ptr().add(i * STRIDE) as u64 } };
        unsafe {
            (vals.add(i * 16) as *mut [u8; 8]).write_unaligned(address.to_le_bytes());
            (vals.add(i * 16 + 8) as *mut [u8; 8]).write_unaligned(u64_at(descriptors, i * 9 + 1).to_le_bytes());
        }
    }
    let vals = match vals_mode {
        1 => UNMAPPED as *const u8,
        3 => (UNMAPPED + 1) as *const u8,
        _ => vals as *const u8,
    };
    let mut out = [0xAAu8; 32];
    let result = match result_mode {
        1 => UNMAPPED as *mut u8,
        2 => READ_ONLY.as_ptr() as *mut u8,
        3 => inputs.as_mut_ptr(),
        _ => out.as_mut_ptr(),
    };
    let (mut before, mut after) = (0, 0);
    let rc = metered(&[parameters, endianness, vals as u64, val_len, result as u64], &mut before, &mut after);
    let shown = written(if result_mode == 3 { inputs.as_ptr() } else { out.as_ptr() });
    let mut ret = [0xEEu8; 57];
    ret[..8].copy_from_slice(&rc.to_le_bytes());
    ret[8..16].copy_from_slice(&before.to_le_bytes());
    ret[16..24].copy_from_slice(&after.to_le_bytes());
    ret[24..56].copy_from_slice(&shown);
    unsafe { sol_set_return_data(ret.as_ptr(), ret.len() as u64) };
    Ok(shown)
}

#[inline(never)]
fn chain(d: &[u8]) -> Result<[u8; 32], ProgramError> {
    let (parameters, endianness) = (u64_at(d, 0), u64_at(d, 8));
    let (first, last, count) = (d[16] as usize, d[17] as usize, u16::from_le_bytes([d[18], d[19]]));
    let mut x = [0u8; 32];
    x.copy_from_slice(&d[20..52]);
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
    if x[..] != d[52..84] {
        return Err(ProgramError::Custom(ERR_WRONG_HASH));
    }
    Ok(x)
}

pub fn process_instruction(_: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    let value = match data.first() {
        Some(0) => call(&data[1..])?,
        Some(1) => chain(&data[1..])?,
        _ => return Err(ProgramError::Custom(ERR_DATA)),
    };
    if let Some(record) = accounts.first() {
        let mut d = record.try_borrow_mut_data()?;
        for i in 0..32 {
            d[i] = d[i].wrapping_add(value[i]);
        }
        d[32] = d[32].wrapping_add(1);
    }
    Ok(())
}
