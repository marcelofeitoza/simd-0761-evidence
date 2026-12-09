//! Test program of the agave-on-linux tests. NOT production code.
//!
//! [0] Nest: u8 depth | u8 flags | leaf data
//!     accounts: [0] this program, [1] the leaf program, [2..] passed on
//!     depth > 0: call this program with depth - 1. depth 0: call the leaf program with the leaf data.
//!     flags bit 0: on the way up every level takes 32 bytes x from the return data of the call it made
//!       (bytes 24..56 of the probe's 57, or the 32 of this program), checks which program set it, and
//!       sets H(x, x) over BLS12-381 as its own return data.
//!     flags bit 1: hash before the call too (H(1, 2) with parameters = 1), so that a level that only
//!       passes on also runs the syscall before and after a CPI.
//!     flags bit 2: the parameters of bits 0 and 1 are 0 (BN254).
//! [1] Memory: u64 parameters | u8 out | u8 in | 64 bytes
//!     accounts: [0] writable, owned by this program, 64 bytes; [1] read-only, owned by this program, 64 bytes;
//!               [2] writable, owned by another program, 64 bytes
//!     One call with two inputs and the output in the place asked for. Return data: u64 return value | 32 bytes of output.
//!     out: 0 stack, 1 heap, 2 account 0 at offset 0, 3 account 0 at offset 1, 4 the last 32 bytes of account 0,
//!          5 account 0 starting 31 bytes before its end, 6 account 1, 7 account 2, 8 the instruction data, 9 just past the end of account 0
//!     in:  0 stack, 1 the first 64 bytes of account 0, 2 account 1, 3 the instruction data, 4 account 0 from 63 bytes before
//!          its end (the second input crosses it), 5 the same memory as the output (both inputs)
use solana_account_info::AccountInfo;
use solana_cpi::{get_return_data, invoke, set_return_data};
use solana_define_syscall::definitions::sol_poseidon;
use solana_instruction::{AccountMeta, Instruction};
use solana_program_error::{ProgramError, ProgramResult};
use solana_pubkey::Pubkey;

solana_program_entrypoint::entrypoint!(process_instruction);

fn volatile(p: *const u8) -> [u8; 32] {
    let mut o = [0u8; 32];
    for i in 0..32 {
        o[i] = unsafe { core::ptr::read_volatile(p.add(i)) };
    }
    o
}

#[inline(never)]
fn hash2(parameters: u64, x: &[u8; 32], y: &[u8; 32]) -> Result<[u8; 32], ProgramError> {
    let vals = [x.as_ptr() as u64, 32, y.as_ptr() as u64, 32];
    let mut out = [0u8; 32];
    match unsafe { sol_poseidon(parameters, 0, vals.as_ptr() as *const u8, 2, out.as_mut_ptr()) } {
        0 => Ok(volatile(out.as_ptr())),
        _ => Err(ProgramError::Custom(0x21)),
    }
}

fn nest(me: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    let (depth, flags, leaf_data) = (data[0], data[1], &data[2..]);
    // no branch, so that both curves run the same instructions and their units can be compared
    let parameters = 1 - ((flags as u64 >> 2) & 1);
    if flags & 2 != 0 {
        let (mut one, mut two) = ([0u8; 32], [0u8; 32]);
        (one[31], two[31]) = (1, 2);
        hash2(parameters, &one, &two)?;
    }
    let leaf = accounts[1].key;
    let ix = if depth > 0 {
        let mut d = vec![0u8, depth - 1, flags];
        d.extend_from_slice(leaf_data);
        Instruction { program_id: *me, accounts: metas(accounts), data: d }
    } else {
        Instruction { program_id: *leaf, accounts: metas(&accounts[2..]), data: leaf_data.to_vec() }
    };
    invoke(&ix, accounts)?;
    if flags & 1 != 0 {
        let Some((setter, ret)) = get_return_data() else { return Err(ProgramError::Custom(0x22)) };
        let x: [u8; 32] = if depth > 0 {
            if setter != *me || ret.len() != 32 {
                return Err(ProgramError::Custom(0x23));
            }
            ret[..].try_into().unwrap()
        } else {
            if setter != *leaf || ret.len() != 57 {
                return Err(ProgramError::Custom(0x24));
            }
            ret[24..56].try_into().unwrap()
        };
        set_return_data(&hash2(parameters, &x, &x)?);
    }
    Ok(())
}

fn metas(accounts: &[AccountInfo]) -> Vec<AccountMeta> {
    accounts.iter().map(|a| AccountMeta { pubkey: *a.key, is_signer: a.is_signer, is_writable: a.is_writable }).collect()
}

fn memory(accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    let mut w = [0u8; 8];
    w.copy_from_slice(&data[..8]);
    let (parameters, out, inp) = (u64::from_le_bytes(w), data[8], data[9]);
    // raw addresses on purpose: this is about what the syscall does with them
    let start = |i: usize| accounts[i].data.borrow().as_ptr() as u64;
    let len = |i: usize| accounts[i].data_len() as u64;
    let ix_data = data[10..].as_ptr() as u64;
    let mut stack_in = [0u8; 64];
    stack_in.copy_from_slice(&data[10..74]);
    let mut stack_out = [0xAAu8; 32];
    let heap: Box<[u8; 32]> = Box::new([0xAA; 32]);
    let heap = Box::into_raw(heap) as u64;
    let o: u64 = match out {
        0 => stack_out.as_mut_ptr() as u64,
        1 => heap,
        2 => start(0),
        3 => start(0) + 1,
        4 => start(0) + len(0) - 32,
        5 => start(0) + len(0) - 31,
        6 => start(1),
        7 => start(2),
        8 => ix_data,
        _ => start(0) + len(0),
    };
    let i: u64 = match inp {
        0 => stack_in.as_ptr() as u64,
        1 => start(0),
        2 => start(1),
        3 => ix_data,
        4 => start(0) + len(0) - 63,
        _ => o,
    };
    let vals = if inp == 5 { [i, 32, i, 32] } else { [i, 32, i + 32, 32] };
    let rc = unsafe { sol_poseidon(parameters, 0, vals.as_ptr() as *const u8, 2, o as *mut u8) };
    let mut ret = rc.to_le_bytes().to_vec();
    ret.extend_from_slice(&volatile(o as *const u8));
    set_return_data(&ret);
    Ok(())
}

pub fn process_instruction(me: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    match data.first() {
        Some(0) => nest(me, accounts, &data[1..]),
        Some(1) => memory(accounts, &data[1..]),
        // write the instruction data into account 0 (to fill it)
        Some(2) => {
            accounts[0].data.borrow_mut()[..data.len() - 1].copy_from_slice(&data[1..]);
            Ok(())
        }
        _ => Err(ProgramError::Custom(0x20)),
    }
}
