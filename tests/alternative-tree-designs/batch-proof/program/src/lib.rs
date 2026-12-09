//! Test program, NOT production code: a tree of 32 levels that only a proof can change. It computes
//! no tree hash and uses no new syscall.
//!   [0]                              Init
//!   [1][leaf]...                     Queue: new leaves, an even number. It stands in for a payment
//!                                    and checks no proof of its own.
//!   [2][k][new root][A B C]          Append 2^k queued leaves. Every leaf is a public input.
//!   [3][k][new root][c][A B C]       The same, tied to the leaves at a random point (see circuit.rs)
//! Account 0 is the tree, writable, owned by this program:
//!   0  u64  leaves in the tree        8  u64  leaves in the tree or in the queue
//!   16 [u8; 32] root                  48 1,024 x 32 bytes: the queue, leaf i at i mod 1,024
use solana_account_info::AccountInfo;
use solana_define_syscall::curve_constants::{BLS12_381_G1_LE, BLS12_381_LE, GROUP_OP_ADD, GROUP_OP_MUL};
use solana_define_syscall::definitions::{sol_curve_group_op, sol_curve_pairing_map, sol_sha256};
use solana_program_error::{ProgramError, ProgramResult};
use solana_pubkey::Pubkey;

#[allow(dead_code)]
#[path = "../../../program/src/consts.rs"]
mod consts;
#[allow(dead_code)]
#[path = "../../../program/src/fe29.rs"]
mod fe29;

solana_program_entrypoint::entrypoint!(process);

const CAP: u64 = 1024;
const HEAD: usize = 48;
const LEN: usize = HEAD + 32 * CAP as usize;
static EMPTY_ROOT: &[u8; 32] = include_bytes!("../../artifacts/empty_root.bin");
/// alpha, -beta, -gamma, -delta, then one G1 point and one more for each public input
fn vk(point: bool, k: u8) -> Option<&'static [u8]> {
    Some(match (point, k) {
        (false, 1) => include_bytes!("../../artifacts/vk_public_1.bin"),
        (false, 2) => include_bytes!("../../artifacts/vk_public_2.bin"),
        (false, 3) => include_bytes!("../../artifacts/vk_public_3.bin"),
        (false, 4) => include_bytes!("../../artifacts/vk_public_4.bin"),
        (false, 5) => include_bytes!("../../artifacts/vk_public_5.bin"),
        (false, 6) => include_bytes!("../../artifacts/vk_public_6.bin"),
        (false, 7) => include_bytes!("../../artifacts/vk_public_7.bin"),
        (true, 1) => include_bytes!("../../artifacts/vk_point_1.bin"),
        (true, 2) => include_bytes!("../../artifacts/vk_point_2.bin"),
        (true, 3) => include_bytes!("../../artifacts/vk_point_3.bin"),
        (true, 4) => include_bytes!("../../artifacts/vk_point_4.bin"),
        (true, 5) => include_bytes!("../../artifacts/vk_point_5.bin"),
        (true, 6) => include_bytes!("../../artifacts/vk_point_6.bin"),
        (true, 7) => include_bytes!("../../artifacts/vk_point_7.bin"),
        _ => return None,
    })
}

fn fail<T>(code: u32) -> Result<T, ProgramError> {
    Err(ProgramError::Custom(code))
}
fn u64_at(d: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(d[o..o + 8].try_into().unwrap())
}
/// a canonical element of the scalar field, little-endian
fn canonical(x: &[u8]) -> bool {
    const R: [u64; 4] = [0xffff_ffff_0000_0001, 0x53bd_a402_fffe_5bfe, 0x3339_d808_09a1_d805, 0x73ed_a753_299d_7d48];
    let mut i = 4;
    while i > 0 {
        i -= 1;
        let w = u64_at(x, 8 * i);
        if w != R[i] {
            return w < R[i];
        }
    }
    false
}

/// The sum of the public inputs times their points of the key.
struct Inputs<'a> {
    points: &'a [u8],
    sum: [u8; 96],
}
impl Inputs<'_> {
    #[inline(never)]
    fn add(&mut self, scalar: &[u8]) -> ProgramResult {
        let (mut prod, mut sum) = ([0u8; 96], [0u8; 96]);
        let rc = unsafe {
            sol_curve_group_op(BLS12_381_G1_LE, GROUP_OP_MUL, scalar.as_ptr(), self.points.as_ptr(), prod.as_mut_ptr())
                | sol_curve_group_op(BLS12_381_G1_LE, GROUP_OP_ADD, self.sum.as_ptr(), prod.as_ptr(), sum.as_mut_ptr())
        };
        if rc != 0 {
            return fail(0x30);
        }
        self.sum = sum;
        self.points = &self.points[96..];
        Ok(())
    }
}

/// e(A, B) e(alpha, -beta) e(inputs, -gamma) e(C, -delta) = 1
#[inline(never)]
fn verify(vk: &[u8], proof: &[u8], inputs: &[u8; 96]) -> ProgramResult {
    let (mut g1, mut g2, mut gt) = ([0u8; 4 * 96], [0u8; 4 * 192], [0u8; 576]);
    g1[..96].copy_from_slice(&proof[..96]);
    g1[96..192].copy_from_slice(&vk[..96]);
    g1[192..288].copy_from_slice(inputs);
    g1[288..].copy_from_slice(&proof[288..384]);
    g2[..192].copy_from_slice(&proof[96..288]);
    g2[192..].copy_from_slice(&vk[96..96 + 3 * 192]);
    if unsafe { sol_curve_pairing_map(BLS12_381_LE, 4, g1.as_ptr(), g2.as_ptr(), gt.as_mut_ptr()) } != 0 {
        return fail(0x31);
    }
    gt[0] ^= 1;
    if gt.iter().any(|b| *b != 0) {
        return fail(0x32);
    }
    Ok(())
}

fn unpack(b: &[u8]) -> fe29::Fe {
    use fe29::MASK;
    let l = [u64_at(b, 0), u64_at(b, 8), u64_at(b, 16), u64_at(b, 24)];
    [
        l[0] & MASK,
        (l[0] >> 29) & MASK,
        ((l[0] >> 58) | (l[1] << 6)) & MASK,
        (l[1] >> 23) & MASK,
        ((l[1] >> 52) | (l[2] << 12)) & MASK,
        (l[2] >> 17) & MASK,
        ((l[2] >> 46) | (l[3] << 18)) & MASK,
        (l[3] >> 11) & MASK,
        l[3] >> 40,
    ]
}
/// z = SHA-256(c, leaves) without its last byte. y = the polynomial with these coefficients at z.
#[inline(never)]
fn random_point(c: &[u8], leaves: &[u8]) -> ([u8; 32], [u8; 32]) {
    use fe29::{Ops, OpsSafe};
    let mut z = [0u8; 32];
    let parts: [&[u8]; 2] = [c, leaves];
    unsafe { sol_sha256(parts.as_ptr() as *const u8, 2, z.as_mut_ptr()) };
    z[31] = 0;
    let mut zm = fe29::ZERO;
    fe29::from_le_bytes::<OpsSafe>(&mut zm, &z, &consts::R2_29);
    let mut y = fe29::ZERO;
    for leaf in leaves.chunks_exact(32) {
        let mut next = unpack(leaf);
        OpsSafe::mul_acc(&mut next, &y, &zm); // y * z + leaf
        y = next;
    }
    let mut ym = fe29::ZERO;
    OpsSafe::mul(&mut ym, &y, &consts::R2_29);
    (z, fe29::to_le_bytes(&ym))
}

fn append(acc: &mut [u8], point: bool, d: &[u8]) -> ProgramResult {
    let head = if point { 1 + 32 + 32 } else { 1 + 32 };
    if d.len() != head + 384 {
        return fail(0x10);
    }
    let (k, new_root, c, proof) = (d[0], &d[1..33], &d[33..head], &d[head..]);
    let Some(vk) = vk(point, k) else { return fail(0x11) };
    let (done, queued, n) = (u64_at(acc, 0), u64_at(acc, 8), 1u64 << k);
    if done % n != 0 || queued - done < n {
        return fail(0x12);
    }
    if !canonical(new_root) || (point && !canonical(c)) {
        return fail(0x13);
    }
    // n divides CAP, so the leaves are next to each other
    let at = HEAD + 32 * (done % CAP) as usize;
    let leaves = &acc[at..at + 32 * n as usize];
    let points = &vk[96 + 3 * 192..];
    let mut inputs = Inputs { points: &points[96..], sum: points[..96].try_into().unwrap() };
    let mut start = [0u8; 32];
    start[..8].copy_from_slice(&done.to_le_bytes());
    inputs.add(&acc[16..48])?;
    inputs.add(new_root)?;
    inputs.add(&start)?;
    if point {
        let (z, y) = random_point(c, leaves);
        inputs.add(c)?;
        inputs.add(&z)?;
        inputs.add(&y)?;
    } else {
        for leaf in leaves.chunks_exact(32) {
            inputs.add(leaf)?;
        }
    }
    if !inputs.points.is_empty() {
        return fail(0x14);
    }
    verify(vk, proof, &inputs.sum)?;
    acc[16..48].copy_from_slice(new_root);
    acc[..8].copy_from_slice(&(done + n).to_le_bytes());
    Ok(())
}

fn queue(acc: &mut [u8], d: &[u8]) -> ProgramResult {
    if d.is_empty() || d.len() % 64 != 0 {
        return fail(0x20);
    }
    let (done, mut queued) = (u64_at(acc, 0), u64_at(acc, 8));
    for leaf in d.chunks_exact(32) {
        if queued - done == CAP || !canonical(leaf) {
            return fail(0x21);
        }
        let at = HEAD + 32 * (queued % CAP) as usize;
        acc[at..at + 32].copy_from_slice(leaf);
        queued += 1;
    }
    acc[8..16].copy_from_slice(&queued.to_le_bytes());
    Ok(())
}

fn process(id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    let (Some(tree), Some((tag, d))) = (accounts.first(), data.split_first()) else { return fail(1) };
    if tree.owner != id || !tree.is_writable || tree.data_len() != LEN {
        return fail(2);
    }
    let mut acc = tree.try_borrow_mut_data()?;
    let zero = acc[16..48].iter().all(|b| *b == 0);
    match tag {
        0 if zero => acc[16..48].copy_from_slice(EMPTY_ROOT),
        1 if !zero => queue(&mut acc, d)?,
        2 if !zero => append(&mut acc, false, d)?,
        3 if !zero => append(&mut acc, true, d)?,
        _ => return fail(3),
    }
    Ok(())
}
