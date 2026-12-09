//! End-to-end test program, NOT production code. One program, five instructions:
//!
//!   [0][curve]                                    Init: set up an empty depth-32 tree account
//!   [1][flags][proof][9 x 32 public inputs]       Transact: verify a Groth16 proof, append two
//!                                                 leaves with the `sol_poseidon` syscall
//!   [2][flags][n][proof][9 x 32 public inputs]    SplitStart: verify the proof, stage the two
//!                                                 leaves, do up to n hashes IN PROGRAM CODE
//!   [3][level][n]                                 SplitStep: continue, up to n hashes in program
//!                                                 code; `level` must equal the stored level
//!   [4][parameters][endianness]                   Probe: one sol_poseidon call with these two
//!                                                 values (feature-gate test only)
//!
//! Accounts of every instruction: [0] the tree account, writable, owned by this program.
//!
//! curve (stored in the tree account at Init, read by the other instructions):
//!   0 = BN254: proof checked with the alt_bn128 syscalls (big-endian), tree hashed with
//!       sol_poseidon(parameters = 0, big-endian). This is what exists today.
//!   1 = BLS12-381: proof checked with the SIMD-0388 syscalls (little-endian encodings), tree
//!       hashed with sol_poseidon(parameters = 1, little-endian). parameters = 1 is the proposal.
//! SplitStart and SplitStep exist only for curve 1 and hash with the safe tuned in-program
//! Poseidon of tests/in-program-hashing/plain-rust (fe29.rs): "BLS12-381 today".
//!
//! flags: bit 0 = the proof points are compressed (decompressed on chain with a syscall),
//!        bit 1 = update mode: 0 = one batched append of the two sibling leaves (32 hashes),
//!                             1 = two separate single-leaf appends (64 hashes).
//!
//! proof: A (G1), B (G2), C (G1).
//!   BLS12-381 uncompressed 96 + 192 + 96 = 384 bytes, compressed 48 + 96 + 48 = 192 bytes.
//!   BN254     uncompressed 64 + 128 + 64 = 256 bytes, compressed 32 + 64 + 32 = 128 bytes.
//! public inputs, 32 bytes each, in the curve's byte order:
//!   [0] root (must be in the tree account's root history)   [1] n0   [2] n1
//!   [3] leaf0   [4] leaf1   [5..9] ext0..ext3
//!
//! The verifying keys and the empty-subtree values live IN THE PROGRAM (include_bytes! of
//! artifacts/*.bin, written by the host generator before the build). The verifying key stores
//! -beta, -gamma, -delta, so the check is  e(A,B) e(alpha,-beta) e(vk_x,-gamma) e(C,-delta) = 1
//! and the proof is passed as the prover made it (no negation by the client or on chain).
use solana_account_info::AccountInfo;
use solana_define_syscall::curve_constants::{BLS12_381_G1_LE, BLS12_381_G2_LE, BLS12_381_LE, GROUP_OP_ADD, GROUP_OP_MUL};
use solana_define_syscall::definitions::{sol_alt_bn128_compression, sol_alt_bn128_group_op, sol_curve_decompress, sol_curve_group_op, sol_curve_pairing_map, sol_poseidon};
use solana_program_error::{ProgramError, ProgramResult};
use solana_pubkey::Pubkey;

#[allow(dead_code)]
pub mod consts;
#[allow(dead_code)]
pub mod fe29;

solana_program_entrypoint::entrypoint!(process_instruction);

// ---------------------------------------------------------------- instruction tags and flags
pub const IX_INIT: u8 = 0;
pub const IX_TRANSACT: u8 = 1;
pub const IX_SPLIT_START: u8 = 2;
pub const IX_SPLIT_STEP: u8 = 3;
pub const IX_PROBE: u8 = 4;
pub const FLAG_COMPRESSED: u8 = 1;
pub const FLAG_TWO_SINGLES: u8 = 2;
pub const CURVE_BN254: u8 = 0;
pub const CURVE_BLS12_381: u8 = 1;
pub const N_PUBLIC: usize = 9;
pub const PUB_ROOT: usize = 0;
pub const PUB_LEAF0: usize = 3;
pub const PUB_LEAF1: usize = 4;

// ---------------------------------------------------------------- errors (ProgramError::Custom)
pub const ERR_BAD_DATA: u32 = 0x10;
pub const ERR_BAD_ACCOUNT: u32 = 0x11;
pub const ERR_ALREADY_INIT: u32 = 0x12;
pub const ERR_NOT_INIT: u32 = 0x13;
pub const ERR_PENDING: u32 = 0x14;
pub const ERR_NO_PENDING: u32 = 0x15;
pub const ERR_WRONG_CURVE: u32 = 0x16;
pub const ERR_NOT_CANONICAL: u32 = 0x20;
pub const ERR_UNKNOWN_ROOT: u32 = 0x21;
pub const ERR_CURVE_SYSCALL: u32 = 0x22;
pub const ERR_PROOF_INVALID: u32 = 0x23;
pub const ERR_HASH_SYSCALL: u32 = 0x24;
pub const ERR_TREE: u32 = 0x25;

// ---------------------------------------------------------------- tree account layout (1,400 bytes)
pub const DEPTH: usize = 32;
pub const ROOT_HISTORY: usize = 8;
/// u8: 1 once initialised
pub const O_INIT: usize = 0;
/// u8: curve (CURVE_BN254 or CURVE_BLS12_381)
pub const O_CURVE: usize = 1;
/// u8: split flow: 0 = nothing pending, 1 = batched pair in progress,
/// 2 = first of two single appends in progress, 3 = second single append in progress
pub const O_PENDING: usize = 2;
/// u8: split flow: level of the node stored at O_PNODE (0 = leaf level, 32 = root)
pub const O_PLEVEL: usize = 3;
/// u32 LE: slot of the current root in the root history ring
pub const O_ROOT_POS: usize = 4;
/// u64 LE: index of the next free leaf
pub const O_NEXT: usize = 8;
/// [u8; 32]: current root
pub const O_ROOT: usize = 16;
/// 32 x [u8; 32]: filled subtrees, level 0 first
pub const O_FILLED: usize = 48;
/// 8 x [u8; 32]: root history ring
pub const O_HISTORY: usize = O_FILLED + DEPTH * 32;
/// [u8; 32]: split flow: the node being carried up
pub const O_PNODE: usize = O_HISTORY + ROOT_HISTORY * 32;
/// [u8; 32]: split flow: the second leaf (the right sibling, or the leaf of the second append)
pub const O_PLEAF: usize = O_PNODE + 32;
/// u64 LE: split flow: position of the node at O_PNODE within its level
pub const O_PINDEX: usize = O_PLEAF + 32;
pub const ACCOUNT_LEN: usize = O_PINDEX + 8;
const _: () = assert!(ACCOUNT_LEN == 1400);

// ---------------------------------------------------------------- embedded keys and constants
/// alpha (G1 96) | -beta (G2 192) | -gamma (G2 192) | -delta (G2 192) | IC[0..10] (G1 96 each); SIMD-0388 little-endian
pub const VK_BLS_LEN: usize = 96 + 3 * 192 + 10 * 96;
/// alpha (G1 64) | -beta (G2 128) | -gamma (G2 128) | -delta (G2 128) | IC[0..10] (G1 64 each); alt_bn128 big-endian
pub const VK_BN_LEN: usize = 64 + 3 * 128 + 10 * 64;
static VK_BLS: [u8; VK_BLS_LEN] = *include_bytes!("../../artifacts/vk_bls12_381.bin");
static VK_BN: [u8; VK_BN_LEN] = *include_bytes!("../../artifacts/vk_bn254.bin");
/// 33 values: zeros[0] = 0 (the empty leaf), zeros[i + 1] = Poseidon(zeros[i], zeros[i]); zeros[32] = empty root
static ZEROS_BLS: [u8; 33 * 32] = *include_bytes!("../../artifacts/zeros_bls12_381.bin");
static ZEROS_BN: [u8; 33 * 32] = *include_bytes!("../../artifacts/zeros_bn254.bin");

const fn hex32(s: &str) -> [u8; 32] {
    let b = s.as_bytes();
    assert!(b.len() == 64);
    let mut o = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        let (h, l) = (b[2 * i], b[2 * i + 1]);
        let hv = if h <= b'9' { h - b'0' } else { h - b'a' + 10 };
        let lv = if l <= b'9' { l - b'0' } else { l - b'a' + 10 };
        o[i] = hv * 16 + lv;
        i += 1;
    }
    o
}
/// scalar field orders, big-endian
static R_BLS_BE: [u8; 32] = hex32("73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001");
static R_BN_BE: [u8; 32] = hex32("30644e72e131a029b85045b68181585d2833e84879b9709143e1f593f0000001");

fn custom(c: u32) -> ProgramError {
    ProgramError::Custom(c)
}

fn arr32(d: &[u8], off: usize) -> [u8; 32] {
    let mut o = [0u8; 32];
    o.copy_from_slice(&d[off..off + 32]);
    o
}
fn rd_u64(d: &[u8], off: usize) -> u64 {
    let mut w = [0u8; 8];
    w.copy_from_slice(&d[off..off + 8]);
    u64::from_le_bytes(w)
}
fn wr_u64(d: &mut [u8], off: usize, v: u64) {
    d[off..off + 8].copy_from_slice(&v.to_le_bytes());
}
fn rd_u32(d: &[u8], off: usize) -> u32 {
    let mut w = [0u8; 4];
    w.copy_from_slice(&d[off..off + 4]);
    u32::from_le_bytes(w)
}

// ---------------------------------------------------------------- the three hash back ends
pub trait Hasher {
    fn zeros() -> &'static [u8; 33 * 32];
    fn hash(l: &[u8; 32], r: &[u8; 32]) -> Result<[u8; 32], ProgramError>;
}

#[inline(never)]
fn poseidon_syscall(parameters: u64, endianness: u64, l: &[u8; 32], r: &[u8; 32]) -> Result<[u8; 32], ProgramError> {
    // On SBF a `&[u8]` is (address, length), which is the descriptor the syscall reads.
    let vals: [&[u8]; 2] = [l, r];
    let mut out = [0u8; 32];
    let rc = unsafe { sol_poseidon(parameters, endianness, vals.as_ptr() as *const u8, 2, out.as_mut_ptr()) };
    if rc != 0 {
        return Err(custom(ERR_HASH_SYSCALL));
    }
    Ok(out)
}

/// today: parameters = 0 (Bn254X5), endianness = 0 (big-endian)
pub struct SysBn254;
impl Hasher for SysBn254 {
    fn zeros() -> &'static [u8; 33 * 32] {
        &ZEROS_BN
    }
    #[inline(always)]
    fn hash(l: &[u8; 32], r: &[u8; 32]) -> Result<[u8; 32], ProgramError> {
        poseidon_syscall(0, 0, l, r)
    }
}
/// the proposal: parameters = 1 (Bls12381X5), endianness = 1 (little-endian)
pub struct SysBls12381;
impl Hasher for SysBls12381 {
    fn zeros() -> &'static [u8; 33 * 32] {
        &ZEROS_BLS
    }
    #[inline(always)]
    fn hash(l: &[u8; 32], r: &[u8; 32]) -> Result<[u8; 32], ProgramError> {
        poseidon_syscall(1, 1, l, r)
    }
}
/// "BLS12-381 today": the same function computed by the program (fe29.rs, safe Rust), no syscall.
/// Inputs and output are canonical little-endian bytes, exactly as the syscall's.
pub struct InProgramBls12381;
#[inline(never)]
fn poseidon_in_program(l: &[u8; 32], r: &[u8; 32]) -> [u8; 32] {
    let tables = fe29::Tables29 {
        init: &consts::C29_INIT[0],
        mds: &consts::MDS29,
        pre: &consts::PRE29,
        add_first: &consts::ADD_FIRST29,
        part_row: &consts::PART_ROW29,
        part_w: &consts::PART_W29,
        c_after: &consts::C_AFTER_29,
        add_last: &consts::ADD_LAST29,
    };
    let (mut a, mut b, mut t) = (fe29::ZERO, fe29::ZERO, fe29::ZERO);
    fe29::from_le_bytes::<fe29::OpsSafe>(&mut a, l, &consts::R2_29);
    fe29::from_le_bytes::<fe29::OpsSafe>(&mut b, r, &consts::R2_29);
    fe29::poseidon::<fe29::OpsSafe>(&tables, &a, &b, &mut t);
    fe29::to_le_bytes(&t)
}
impl Hasher for InProgramBls12381 {
    fn zeros() -> &'static [u8; 33 * 32] {
        &ZEROS_BLS
    }
    #[inline(always)]
    fn hash(l: &[u8; 32], r: &[u8; 32]) -> Result<[u8; 32], ProgramError> {
        Ok(poseidon_in_program(l, r))
    }
}

// ---------------------------------------------------------------- the tree
fn set_root(acc: &mut [u8], root: &[u8; 32]) {
    let pos = (rd_u32(acc, O_ROOT_POS) as usize + 1) % ROOT_HISTORY;
    acc[O_ROOT_POS..O_ROOT_POS + 4].copy_from_slice(&(pos as u32).to_le_bytes());
    acc[O_HISTORY + pos * 32..O_HISTORY + pos * 32 + 32].copy_from_slice(root);
    acc[O_ROOT..O_ROOT + 32].copy_from_slice(root);
}

fn is_known_root(acc: &[u8], root: &[u8]) -> bool {
    let mut i = 0;
    while i < ROOT_HISTORY {
        if &acc[O_HISTORY + i * 32..O_HISTORY + i * 32 + 32] == root {
            return true;
        }
        i += 1;
    }
    false
}

/// One level of an append: `node` sits at `level`, position `idx` within the level. Returns its parent.
#[inline(always)]
fn level_step<H: Hasher>(acc: &mut [u8], level: usize, idx: u64, node: &[u8; 32]) -> Result<[u8; 32], ProgramError> {
    if idx & 1 == 0 {
        // a left child: remember it, its right sibling is still the empty subtree
        acc[O_FILLED + level * 32..O_FILLED + level * 32 + 32].copy_from_slice(node);
        H::hash(node, &arr32(H::zeros(), level * 32))
    } else {
        H::hash(&arr32(acc, O_FILLED + level * 32), node)
    }
}

/// Mode (b) building block: append ONE leaf. 32 hashes.
#[inline(never)]
fn append_single<H: Hasher>(acc: &mut [u8], leaf: &[u8; 32]) -> ProgramResult {
    let next = rd_u64(acc, O_NEXT);
    if next >= 1u64 << DEPTH {
        return Err(custom(ERR_TREE));
    }
    let mut idx = next;
    let mut node = *leaf;
    let mut level = 0;
    while level < DEPTH {
        node = level_step::<H>(acc, level, idx, &node)?;
        idx >>= 1;
        level += 1;
    }
    set_root(acc, &node);
    wr_u64(acc, O_NEXT, next + 1);
    Ok(())
}

/// Mode (a): append two sibling leaves at an even index in one pass. 32 hashes.
#[inline(never)]
fn append_pair<H: Hasher>(acc: &mut [u8], leaf0: &[u8; 32], leaf1: &[u8; 32]) -> ProgramResult {
    let next = rd_u64(acc, O_NEXT);
    if next & 1 != 0 || next + 2 > 1u64 << DEPTH {
        return Err(custom(ERR_TREE));
    }
    // the same state two single appends would leave at level 0
    acc[O_FILLED..O_FILLED + 32].copy_from_slice(leaf0);
    let mut node = H::hash(leaf0, leaf1)?;
    let mut idx = next >> 1;
    let mut level = 1;
    while level < DEPTH {
        node = level_step::<H>(acc, level, idx, &node)?;
        idx >>= 1;
        level += 1;
    }
    set_root(acc, &node);
    wr_u64(acc, O_NEXT, next + 2);
    Ok(())
}

// ---------------------------------------------------------------- Groth16, BLS12-381 (SIMD-0388 syscalls)
/// `true` if the 32-byte value (little-endian if `le`) is below the big-endian modulus `m`.
fn below_modulus(v: &[u8], m: &[u8; 32], le: bool) -> bool {
    let mut i = 0;
    while i < 32 {
        let b = if le { v[31 - i] } else { v[i] };
        if b < m[i] {
            return true;
        }
        if b > m[i] {
            return false;
        }
        i += 1;
    }
    false
}

#[inline(never)]
fn verify_bls12_381(proof: &[u8], compressed: bool, publics: &[u8]) -> ProgramResult {
    let vk = &VK_BLS;
    // pairs: (A, B) (alpha, -beta) (vk_x, -gamma) (C, -delta)
    let mut g1 = [0u8; 4 * 96];
    let mut g2 = [0u8; 4 * 192];
    unsafe {
        if compressed {
            if sol_curve_decompress(BLS12_381_G1_LE, proof.as_ptr(), g1.as_mut_ptr()) != 0
                || sol_curve_decompress(BLS12_381_G2_LE, proof[48..].as_ptr(), g2.as_mut_ptr()) != 0
                || sol_curve_decompress(BLS12_381_G1_LE, proof[144..].as_ptr(), g1[288..].as_mut_ptr()) != 0
            {
                return Err(custom(ERR_CURVE_SYSCALL));
            }
        } else {
            g1[..96].copy_from_slice(&proof[..96]);
            g2[..192].copy_from_slice(&proof[96..288]);
            g1[288..].copy_from_slice(&proof[288..384]);
        }
    }
    g1[96..192].copy_from_slice(&vk[..96]);
    g2[192..].copy_from_slice(&vk[96..96 + 3 * 192]);
    // vk_x = IC[0] + sum x_i * IC[i + 1]
    let ic = &vk[96 + 3 * 192..];
    let mut acc = [0u8; 96];
    acc.copy_from_slice(&ic[..96]);
    let mut i = 0;
    while i < N_PUBLIC {
        let mut prod = [0u8; 96];
        let mut next = [0u8; 96];
        unsafe {
            if sol_curve_group_op(BLS12_381_G1_LE, GROUP_OP_MUL, publics[i * 32..].as_ptr(), ic[(i + 1) * 96..].as_ptr(), prod.as_mut_ptr()) != 0
                || sol_curve_group_op(BLS12_381_G1_LE, GROUP_OP_ADD, acc.as_ptr(), prod.as_ptr(), next.as_mut_ptr()) != 0
            {
                return Err(custom(ERR_CURVE_SYSCALL));
            }
        }
        acc = next;
        i += 1;
    }
    g1[192..288].copy_from_slice(&acc);
    let mut gt = [0u8; 576];
    if unsafe { sol_curve_pairing_map(BLS12_381_LE, 4, g1.as_ptr(), g2.as_ptr(), gt.as_mut_ptr()) } != 0 {
        return Err(custom(ERR_CURVE_SYSCALL));
    }
    // the identity of the target group in the little-endian encoding: 1, then zeros
    let mut ok = gt[0] == 1;
    let mut k = 1;
    while k < 576 {
        ok &= gt[k] == 0;
        k += 1;
    }
    if !ok {
        return Err(custom(ERR_PROOF_INVALID));
    }
    Ok(())
}

// ---------------------------------------------------------------- Groth16, BN254 (alt_bn128 syscalls, big-endian)
const BN_ADD: u64 = 0;
const BN_MUL: u64 = 2;
const BN_PAIRING: u64 = 3;
const BN_G1_DECOMPRESS: u64 = 1;
const BN_G2_DECOMPRESS: u64 = 3;

#[inline(never)]
fn verify_bn254(proof: &[u8], compressed: bool, publics: &[u8]) -> ProgramResult {
    let vk = &VK_BN;
    // four pairs of (G1 64 | G2 128): (A, B) (alpha, -beta) (vk_x, -gamma) (C, -delta)
    let mut inp = [0u8; 4 * 192];
    unsafe {
        if compressed {
            if sol_alt_bn128_compression(BN_G1_DECOMPRESS, proof.as_ptr(), 32, inp.as_mut_ptr()) != 0
                || sol_alt_bn128_compression(BN_G2_DECOMPRESS, proof[32..].as_ptr(), 64, inp[64..].as_mut_ptr()) != 0
                || sol_alt_bn128_compression(BN_G1_DECOMPRESS, proof[96..].as_ptr(), 32, inp[576..].as_mut_ptr()) != 0
            {
                return Err(custom(ERR_CURVE_SYSCALL));
            }
        } else {
            inp[..192].copy_from_slice(&proof[..192]);
            inp[576..640].copy_from_slice(&proof[192..256]);
        }
    }
    inp[192..256].copy_from_slice(&vk[..64]);
    inp[256..384].copy_from_slice(&vk[64..192]);
    inp[448..576].copy_from_slice(&vk[192..320]);
    inp[640..768].copy_from_slice(&vk[320..448]);
    let ic = &vk[448..];
    let mut acc = [0u8; 64];
    acc.copy_from_slice(&ic[..64]);
    let mut i = 0;
    while i < N_PUBLIC {
        let mut m = [0u8; 96];
        m[..64].copy_from_slice(&ic[(i + 1) * 64..(i + 2) * 64]);
        m[64..].copy_from_slice(&publics[i * 32..(i + 1) * 32]);
        let mut a = [0u8; 128];
        let mut next = [0u8; 64];
        a[..64].copy_from_slice(&acc);
        unsafe {
            if sol_alt_bn128_group_op(BN_MUL, m.as_ptr(), 96, a[64..].as_mut_ptr()) != 0 || sol_alt_bn128_group_op(BN_ADD, a.as_ptr(), 128, next.as_mut_ptr()) != 0 {
                return Err(custom(ERR_CURVE_SYSCALL));
            }
        }
        acc = next;
        i += 1;
    }
    inp[384..448].copy_from_slice(&acc);
    let mut out = [0u8; 32];
    if unsafe { sol_alt_bn128_group_op(BN_PAIRING, inp.as_ptr(), 768, out.as_mut_ptr()) } != 0 {
        return Err(custom(ERR_CURVE_SYSCALL));
    }
    let mut ok = out[31] == 1;
    let mut k = 0;
    while k < 31 {
        ok &= out[k] == 0;
        k += 1;
    }
    if !ok {
        return Err(custom(ERR_PROOF_INVALID));
    }
    Ok(())
}

// ---------------------------------------------------------------- instructions
fn proof_len(curve: u8, compressed: bool) -> usize {
    match (curve, compressed) {
        (CURVE_BLS12_381, false) => 384,
        (CURVE_BLS12_381, true) => 192,
        (_, false) => 256,
        (_, true) => 128,
    }
}

/// Checks shared by Transact and SplitStart: canonical public inputs, known root, valid proof.
/// `d` = [proof][public inputs].
#[inline(never)]
fn check_proof(acc: &[u8], curve: u8, compressed: bool, d: &[u8]) -> Result<([u8; 32], [u8; 32]), ProgramError> {
    let pl = proof_len(curve, compressed);
    if d.len() != pl + N_PUBLIC * 32 {
        return Err(custom(ERR_BAD_DATA));
    }
    let (proof, publics) = d.split_at(pl);
    let (modulus, le) = if curve == CURVE_BLS12_381 { (&R_BLS_BE, true) } else { (&R_BN_BE, false) };
    let mut i = 0;
    while i < N_PUBLIC {
        if !below_modulus(&publics[i * 32..i * 32 + 32], modulus, le) {
            return Err(custom(ERR_NOT_CANONICAL));
        }
        i += 1;
    }
    if !is_known_root(acc, &publics[PUB_ROOT * 32..PUB_ROOT * 32 + 32]) {
        return Err(custom(ERR_UNKNOWN_ROOT));
    }
    if curve == CURVE_BLS12_381 {
        verify_bls12_381(proof, compressed, publics)?;
    } else {
        verify_bn254(proof, compressed, publics)?;
    }
    Ok((arr32(publics, PUB_LEAF0 * 32), arr32(publics, PUB_LEAF1 * 32)))
}

fn init(acc: &mut [u8], d: &[u8]) -> ProgramResult {
    if d.len() != 2 || d[1] > CURVE_BLS12_381 {
        return Err(custom(ERR_BAD_DATA));
    }
    if acc[O_INIT] != 0 {
        return Err(custom(ERR_ALREADY_INIT));
    }
    let zeros = if d[1] == CURVE_BLS12_381 { &ZEROS_BLS } else { &ZEROS_BN };
    acc[O_INIT] = 1;
    acc[O_CURVE] = d[1];
    let empty_root = arr32(zeros, DEPTH * 32);
    acc[O_ROOT..O_ROOT + 32].copy_from_slice(&empty_root);
    let mut i = 0;
    while i < DEPTH {
        acc[O_FILLED + i * 32..O_FILLED + i * 32 + 32].copy_from_slice(&zeros[i * 32..i * 32 + 32]);
        i += 1;
    }
    // every history slot starts as the empty root, so an all-zero "root" is never accepted
    let mut i = 0;
    while i < ROOT_HISTORY {
        acc[O_HISTORY + i * 32..O_HISTORY + i * 32 + 32].copy_from_slice(&empty_root);
        i += 1;
    }
    Ok(())
}

fn transact(acc: &mut [u8], d: &[u8]) -> ProgramResult {
    if d.len() < 2 {
        return Err(custom(ERR_BAD_DATA));
    }
    if acc[O_PENDING] != 0 {
        return Err(custom(ERR_PENDING));
    }
    let (curve, flags) = (acc[O_CURVE], d[1]);
    let (leaf0, leaf1) = check_proof(acc, curve, flags & FLAG_COMPRESSED != 0, &d[2..])?;
    let two_singles = flags & FLAG_TWO_SINGLES != 0;
    if curve == CURVE_BLS12_381 {
        if two_singles {
            append_single::<SysBls12381>(acc, &leaf0)?;
            append_single::<SysBls12381>(acc, &leaf1)
        } else {
            append_pair::<SysBls12381>(acc, &leaf0, &leaf1)
        }
    } else if two_singles {
        append_single::<SysBn254>(acc, &leaf0)?;
        append_single::<SysBn254>(acc, &leaf1)
    } else {
        append_pair::<SysBn254>(acc, &leaf0, &leaf1)
    }
}

/// The split flow: at most `n` in-program hashes, state carried in the tree account.
#[inline(never)]
fn split_run(acc: &mut [u8], n: usize) -> ProgramResult {
    let mut kind = acc[O_PENDING];
    let mut level = acc[O_PLEVEL] as usize;
    let mut idx = rd_u64(acc, O_PINDEX);
    let mut node = arr32(acc, O_PNODE);
    let mut left = n;
    while left > 0 && kind != 0 {
        if kind == 1 && level == 0 {
            // batched pair: the first hash joins the two leaves
            acc[O_FILLED..O_FILLED + 32].copy_from_slice(&node);
            node = InProgramBls12381::hash(&node, &arr32(acc, O_PLEAF))?;
        } else {
            node = level_step::<InProgramBls12381>(acc, level, idx, &node)?;
        }
        idx >>= 1;
        level += 1;
        left -= 1;
        if level == DEPTH {
            set_root(acc, &node);
            let next = rd_u64(acc, O_NEXT);
            match kind {
                1 => {
                    wr_u64(acc, O_NEXT, next + 2);
                    kind = 0;
                }
                2 => {
                    // first single append done: start the second one with the waiting leaf
                    wr_u64(acc, O_NEXT, next + 1);
                    kind = 3;
                    node = arr32(acc, O_PLEAF);
                    level = 0;
                    idx = next + 1;
                }
                _ => {
                    wr_u64(acc, O_NEXT, next + 1);
                    kind = 0;
                }
            }
        }
    }
    if kind == 0 {
        // finished: clear the scratch area so the account equals the one-transaction result
        let mut i = O_PNODE;
        while i < ACCOUNT_LEN {
            acc[i] = 0;
            i += 1;
        }
        acc[O_PENDING] = 0;
        acc[O_PLEVEL] = 0;
    } else {
        acc[O_PENDING] = kind;
        acc[O_PLEVEL] = level as u8;
        wr_u64(acc, O_PINDEX, idx);
        acc[O_PNODE..O_PNODE + 32].copy_from_slice(&node);
    }
    Ok(())
}

fn split_start(acc: &mut [u8], d: &[u8]) -> ProgramResult {
    if d.len() < 3 {
        return Err(custom(ERR_BAD_DATA));
    }
    if acc[O_CURVE] != CURVE_BLS12_381 {
        return Err(custom(ERR_WRONG_CURVE));
    }
    if acc[O_PENDING] != 0 {
        return Err(custom(ERR_PENDING));
    }
    let (flags, n) = (d[1], d[2] as usize);
    let (leaf0, leaf1) = check_proof(acc, CURVE_BLS12_381, flags & FLAG_COMPRESSED != 0, &d[3..])?;
    let next = rd_u64(acc, O_NEXT);
    let two_singles = flags & FLAG_TWO_SINGLES != 0;
    if next + 2 > 1u64 << DEPTH || (!two_singles && next & 1 != 0) {
        return Err(custom(ERR_TREE));
    }
    acc[O_PENDING] = if two_singles { 2 } else { 1 };
    acc[O_PLEVEL] = 0;
    acc[O_PNODE..O_PNODE + 32].copy_from_slice(&leaf0);
    acc[O_PLEAF..O_PLEAF + 32].copy_from_slice(&leaf1);
    wr_u64(acc, O_PINDEX, next);
    split_run(acc, n)
}

fn split_step(acc: &mut [u8], d: &[u8]) -> ProgramResult {
    if d.len() != 3 {
        return Err(custom(ERR_BAD_DATA));
    }
    // `level` makes every step transaction distinct and stops a replayed or reordered step
    if acc[O_PENDING] == 0 || acc[O_PLEVEL] != d[1] {
        return Err(custom(ERR_NO_PENDING));
    }
    split_run(acc, d[2] as usize)
}

/// Probe for the feature-gate test: one `sol_poseidon` call with the given `parameters` and
/// `endianness` values on two zero inputs. Writes nothing.
fn probe(d: &[u8]) -> ProgramResult {
    if d.len() != 3 {
        return Err(custom(ERR_BAD_DATA));
    }
    let z = [0u8; 32];
    poseidon_syscall(d[1] as u64, d[2] as u64, &z, &z).map(|_| ())
}

pub fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    let tag = *data.first().ok_or(custom(ERR_BAD_DATA))?;
    let tree = accounts.first().ok_or(custom(ERR_BAD_ACCOUNT))?;
    if tree.owner != program_id || !tree.is_writable {
        return Err(custom(ERR_BAD_ACCOUNT));
    }
    let mut guard = tree.try_borrow_mut_data()?;
    let acc: &mut [u8] = &mut guard;
    if acc.len() != ACCOUNT_LEN {
        return Err(custom(ERR_BAD_ACCOUNT));
    }
    if tag == IX_INIT {
        return init(acc, data);
    }
    if acc[O_INIT] != 1 {
        return Err(custom(ERR_NOT_INIT));
    }
    match tag {
        IX_TRANSACT => transact(acc, data),
        IX_SPLIT_START => split_start(acc, data),
        IX_SPLIT_STEP => split_step(acc, data),
        IX_PROBE => probe(data),
        _ => Err(custom(ERR_BAD_DATA)),
    }
}
