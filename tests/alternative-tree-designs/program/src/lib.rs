//! Test program of the alternative tree designs. NOT production code.
//!
//! Question: can a program that verifies BLS12-381 Groth16 proofs keep a Poseidon note tree in ONE
//! transaction per payment on mainnet today, without `sol_poseidon(parameters = 1)`?
//!
//! The trick tested here: do not keep one depth-32 tree whose root is recomputed for every payment.
//! Keep a FOREST of perfect binary trees (a Merkle mountain range):
//!   - the payment's proof hashes its own two new notes into one node of level 1 (public input `node`);
//!   - the program stores that node and merges at most ONE pair of equal-level live nodes per payment;
//!   - a spend proves that its note is under one of M = 32 anchor nodes read from the account.
//! A level-L node holds 2^L leaves, so the forest holds up to 2^32 leaves like a depth-32 tree.
//! With one merge per payment and lowest level first, at most 32 nodes are live (pigeonhole:
//! 33 nodes on 32 levels put two on one level, and that pair is merged).
//!
//! Two ways to do the one merge, one account kind each:
//!   KIND_A: the program computes the merge hash in its own code (fe29.rs, the best safe in-program
//!           Poseidon of poseidon-bls-tuned-spike). No extra proof, no helper, no queue.
//!   KIND_B: the payment's proof also proves one merge fact C = H(A, B) for two live nodes A, B it
//!           names. The program checks A and B are still live and of equal level, then stores C.
//!           If another payment merged them first, the fact is ignored (the payment still lands).
//!           If more than LIVE_MAX nodes are live, the program merges one pair itself (KIND_A code).
//! And the comparator:
//!   KIND_STD: the usual depth-32 incremental tree, 32 calls of sol_poseidon(parameters = 1), as in
//!             simd-poseidon-bls-e2e. Works only on a validator with the proposal's patch and gate.
//!
//! Two ways to bind the M anchors to the proof (flag bit 1):
//!   direct: the M anchor values are M public inputs of the Groth16 proof (M scalar multiplications).
//!   eval:   the proof commits to its private copy W of the anchors with h = Poseidon-sponge(W)
//!           (public), the program derives rho = sha256(domain, h, anchors) and y = sum P_i rho^i
//!           mod r in its own code, and the proof shows sum W_i rho^i = y. W != P passes with
//!           probability at most 31 / 2^248 per sha256 query.
//!
//! Instructions (account 0: the state account, writable, owned by this program):
//!   [0][kind]                                                     Init
//!   [1][flags][32 anchor slots][ia][ib][proof][7 x 32][h?][mC?][cm0 cm1]   Pay (forest kinds)
//!       public inputs given: n0, n1, node, ext0, ext1, ext2, ext3; h with eval; mC with KIND_B
//!       flags: bit 0 compressed proof points, bit 1 eval binding, bit 2 a merge fact is offered (KIND_B)
//!   [1][flags][32 slots][3 x (ia ib)][proof][7 x 32][h][C0 C1 C2][cm0 cm1]   Pay, KIND_B, flag bit 3: up to three
//!       merge facts inside the evaluation (bits 4..6: which are offered), 10 public inputs
//!   cm0 cm1 (64 bytes) in the forest payments: the two new commitments, NOT checked by the program (that
//!       would cost a hash). A recipient needs the sibling commitment to build its path below `node`; its
//!       wallet checks H(cm0, cm1) == node off chain. In KIND_STD and KIND_Q they are public inputs.
//!   [2][flags][proof][9 x 32]                                     PayStd: root, n0, n1, cm0, cm1, ext0..3
//!   [3]                                                           Merge: one in-program merge (anyone)
//!   [4][flags][proof][9 x 32]                                     PayQ (KIND_Q): as PayStd, but only queues cm0, cm1
//!   [5][flags][proof][new_root][h]                                Settle (KIND_Q, anyone): 16 queued leaves into the tree
//! Not modelled (as in simd-poseidon-bls-e2e): nullifier accounts, token transfers, fees, events.
#![allow(clippy::needless_range_loop)]
extern crate alloc;
use alloc::vec::Vec;
use solana_account_info::AccountInfo;
use solana_define_syscall::curve_constants::{BLS12_381_G1_LE, BLS12_381_G2_LE, BLS12_381_LE, GROUP_OP_ADD, GROUP_OP_MUL};
use solana_define_syscall::definitions::{sol_curve_decompress, sol_curve_group_op, sol_curve_pairing_map, sol_poseidon, sol_sha256};
use solana_program_error::{ProgramError, ProgramResult};
use solana_pubkey::Pubkey;

#[allow(dead_code)]
pub mod consts;
#[allow(dead_code)]
pub mod fe29;

solana_program_entrypoint::entrypoint!(process_instruction);

pub const IX_INIT: u8 = 0;
pub const IX_PAY: u8 = 1;
pub const IX_PAY_STD: u8 = 2;
pub const IX_MERGE: u8 = 3;
pub const IX_PAY_Q: u8 = 4;
pub const IX_SETTLE: u8 = 5;
pub const KIND_A: u8 = 1;
pub const KIND_B: u8 = 2;
pub const KIND_STD: u8 = 3;
pub const KIND_Q: u8 = 4;
pub const FLAG_COMPRESSED: u8 = 1;
pub const FLAG_EVAL: u8 = 2;
pub const FLAG_MERGE: u8 = 4;
/// KIND_B: up to FACTS merge facts inside the evaluation (bits 4..6 say which are offered)
pub const FLAG_FACTS3: u8 = 8;
pub const FACTS: usize = 3;
/// forest payments end with cm0, cm1 (not verified on chain, for the recipients)
pub const CM_TAIL: usize = 64;

pub const ERR_BAD_DATA: u32 = 0x10;
pub const ERR_BAD_ACCOUNT: u32 = 0x11;
pub const ERR_ALREADY_INIT: u32 = 0x12;
pub const ERR_NOT_INIT: u32 = 0x13;
pub const ERR_WRONG_KIND: u32 = 0x16;
pub const ERR_NOT_CANONICAL: u32 = 0x20;
pub const ERR_UNKNOWN_ROOT: u32 = 0x21;
pub const ERR_CURVE_SYSCALL: u32 = 0x22;
pub const ERR_PROOF_INVALID: u32 = 0x23;
pub const ERR_HASH_SYSCALL: u32 = 0x24;
pub const ERR_TREE: u32 = 0x25;
pub const ERR_NOTHING_TO_MERGE: u32 = 0x26;
pub const ERR_QUEUE: u32 = 0x27;

// ---------------------------------------------------------------- forest account (12,320 bytes)
pub const M: usize = 32;
pub const SLOTS: usize = 256;
pub const SLOT: usize = 48;
pub const LIVE_MAX: u32 = 40;
pub const H_INIT: usize = 0;
pub const H_KIND: usize = 1;
/// u32: next slot to try for a new node (ring; live slots are skipped)
pub const H_WPTR: usize = 4;
/// u64: sequence number of the next node (age order)
pub const H_SEQ: usize = 8;
/// u32: live nodes
pub const H_LIVE: usize = 16;
/// u32: merge facts offered but not applied (their nodes were merged already)
pub const H_STALE: usize = 20;
/// u64: leaves appended
pub const H_LEAVES: usize = 24;
pub const HEADER: usize = 32;
/// slot: value [0..32], seq u64 [32..40], level u8 [40], live u8 [41]
pub const FOREST_LEN: usize = HEADER + SLOTS * SLOT;
const _: () = assert!(FOREST_LEN == 12_320);

// ---------------------------------------------------------------- standard tree account (1,328 bytes)
pub const DEPTH: usize = 32;
pub const ROOT_HISTORY: usize = 8;
pub const O_ROOT_POS: usize = 4;
pub const O_NEXT: usize = 8;
pub const O_ROOT: usize = 16;
pub const O_FILLED: usize = 48;
pub const O_HISTORY: usize = O_FILLED + DEPTH * 32;
pub const STD_LEN: usize = O_HISTORY + ROOT_HISTORY * 32;
const _: () = assert!(STD_LEN == 1328);

// ---------------------------------------------------------------- queue account (design C, 3,384 bytes)
/// the standard tree layout above (root, history, next = leaves settled), then:
/// u64: leaves pushed so far
pub const O_QTAIL: usize = STD_LEN;
/// ring of Q_CAP queued leaves; leaf i sits at i % Q_CAP
pub const O_QUEUE: usize = O_QTAIL + 8;
pub const Q_CAP: usize = 64;
pub const BATCH: usize = 16;
pub const Q_LEN: usize = O_QUEUE + Q_CAP * 32;
const _: () = assert!(Q_LEN == 3384);

// ---------------------------------------------------------------- verifying keys (written by the host generator)
/// alpha (G1 96) | -beta (G2 192) | -gamma (G2 192) | -delta (G2 192) | IC[0..=n] (G1 96 each), SIMD-0388 little-endian
pub const fn vk_len(n: usize) -> usize {
    96 + 3 * 192 + (n + 1) * 96
}
pub const N_STD: usize = 9;
pub const N_FD: usize = 7 + M;
pub const N_FE: usize = 7 + 3;
pub const N_FDM: usize = 7 + M + 3;
pub const N_FEM: usize = 7 + 3 + 3;
pub const N_SETTLE: usize = 6;
static VK_STD: [u8; vk_len(N_STD)] = *include_bytes!("../../artifacts/vk_std.bin");
static VK_FD: [u8; vk_len(N_FD)] = *include_bytes!("../../artifacts/vk_fd.bin");
static VK_FE: [u8; vk_len(N_FE)] = *include_bytes!("../../artifacts/vk_fe.bin");
static VK_FDM: [u8; vk_len(N_FDM)] = *include_bytes!("../../artifacts/vk_fdm.bin");
static VK_FEM: [u8; vk_len(N_FEM)] = *include_bytes!("../../artifacts/vk_fem.bin");
static VK_FE3: [u8; vk_len(N_FE)] = *include_bytes!("../../artifacts/vk_fe3.bin");
static VK_SETTLE: [u8; vk_len(N_SETTLE)] = *include_bytes!("../../artifacts/vk_settle.bin");
/// zeros[0] = 0, zeros[i + 1] = H(zeros[i], zeros[i]), little-endian
static ZEROS: [u8; 33 * 32] = *include_bytes!("../../artifacts/zeros.bin");

pub const DOMAIN: &[u8] = b"in-program-tricks/forest-anchors/v1";
pub const SETTLE_DOMAIN: &[u8] = b"in-program-tricks/settle/v1";

/// r of BLS12-381, big-endian
static R_BE: [u8; 32] = [
    0x73, 0xed, 0xa7, 0x53, 0x29, 0x9d, 0x7d, 0x48, 0x33, 0x39, 0xd8, 0x08, 0x09, 0xa1, 0xd8, 0x05, 0x53, 0xbd, 0xa4, 0x02, 0xff, 0xfe, 0x5b, 0xfe, 0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x01,
];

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
fn wr_u32(d: &mut [u8], off: usize, v: u32) {
    d[off..off + 4].copy_from_slice(&v.to_le_bytes());
}
/// little-endian value below r
fn canonical(v: &[u8]) -> bool {
    let mut i = 0;
    while i < 32 {
        let b = v[31 - i];
        if b < R_BE[i] {
            return true;
        }
        if b > R_BE[i] {
            return false;
        }
        i += 1;
    }
    false
}

// ---------------------------------------------------------------- hashes
/// The proposal's Poseidon (width 3, 8 + 56 rounds) computed by the program: fe29.rs, its safe variant.
#[inline(never)]
pub fn poseidon_in_program(l: &[u8; 32], r: &[u8; 32]) -> [u8; 32] {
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

/// The proposal: sol_poseidon(parameters = 1, little-endian). Only for KIND_STD.
#[inline(never)]
fn poseidon_syscall(l: &[u8; 32], r: &[u8; 32]) -> Result<[u8; 32], ProgramError> {
    let vals: [&[u8]; 2] = [l, r];
    let mut out = [0u8; 32];
    let rc = unsafe { sol_poseidon(1, 1, vals.as_ptr() as *const u8, 2, out.as_mut_ptr()) };
    if rc != 0 {
        return Err(custom(ERR_HASH_SYSCALL));
    }
    Ok(out)
}

/// 32 little-endian bytes split into 9 limbs of 29 bits, no reduction (the raw integer).
fn split29(b: &[u8; 32]) -> fe29::Fe {
    let mut l = [0u64; 4];
    let mut i = 0;
    while i < 4 {
        let mut w = [0u8; 8];
        w.copy_from_slice(&b[i * 8..i * 8 + 8]);
        l[i] = u64::from_le_bytes(w);
        i += 1;
    }
    let m = fe29::MASK;
    [
        l[0] & m,
        (l[0] >> 29) & m,
        ((l[0] >> 58) | (l[1] << 6)) & m,
        (l[1] >> 23) & m,
        ((l[1] >> 52) | (l[2] << 12)) & m,
        (l[2] >> 17) & m,
        ((l[2] >> 46) | (l[3] << 18)) & m,
        (l[3] >> 11) & m,
        l[3] >> 40,
    ]
}

/// y = sum_{i < M} p_i rho^i mod r (Horner from the top), all values little-endian canonical.
/// Raw limbs are used as they are: mul(acc, rho R) = acc * rho, so no conversion per element.
#[inline(never)]
pub fn horner(p: &[[u8; 32]], rho: &[u8; 32]) -> [u8; 32] {
    let mut rho_m = fe29::ZERO;
    fe29::from_le_bytes::<fe29::OpsSafe>(&mut rho_m, rho, &consts::R2_29);
    let mut acc = split29(&p[p.len() - 1]);
    let mut i = p.len() - 1;
    while i > 0 {
        i -= 1;
        let mut t = fe29::ZERO;
        fe29::mul(&mut t, &acc, &rho_m);
        fe29::add(&mut acc, &t, &split29(&p[i]));
    }
    // acc is the integer sum (below 2^262); acc * R^2 / R = acc R, then to_le_bytes divides by R
    let mut t = fe29::ZERO;
    fe29::mul(&mut t, &acc, &consts::R2_29);
    fe29::to_le_bytes(&t)
}

/// rho = first 31 bytes of sha256(DOMAIN || h || p_0 || ... || p_{M-1}), little-endian, below 2^248.
#[inline(never)]
pub fn challenge(domain: &[u8], h: &[u8; 32], p: &[[u8; 32]]) -> [u8; 32] {
    let mut slices: Vec<&[u8]> = Vec::with_capacity(2 + p.len());
    slices.push(domain);
    slices.push(h);
    for x in p {
        slices.push(x);
    }
    let mut out = [0u8; 32];
    unsafe { sol_sha256(slices.as_ptr() as *const u8, slices.len() as u64, out.as_mut_ptr()) };
    out[31] = 0;
    out
}

// ---------------------------------------------------------------- Groth16 over BLS12-381 (SIMD-0388)
#[inline(never)]
fn verify(vk: &[u8], proof: &[u8], compressed: bool, publics: &[[u8; 32]]) -> ProgramResult {
    if vk.len() != vk_len(publics.len()) {
        return Err(custom(ERR_BAD_DATA));
    }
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
    let ic = &vk[96 + 3 * 192..];
    let mut acc = [0u8; 96];
    acc.copy_from_slice(&ic[..96]);
    let mut i = 0;
    while i < publics.len() {
        let mut prod = [0u8; 96];
        let mut next = [0u8; 96];
        unsafe {
            if sol_curve_group_op(BLS12_381_G1_LE, GROUP_OP_MUL, publics[i].as_ptr(), ic[(i + 1) * 96..].as_ptr(), prod.as_mut_ptr()) != 0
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

fn proof_len(compressed: bool) -> usize {
    if compressed {
        192
    } else {
        384
    }
}

// ---------------------------------------------------------------- the forest
fn slot_off(s: usize) -> usize {
    HEADER + s * SLOT
}
fn slot_value(acc: &[u8], s: usize) -> [u8; 32] {
    arr32(acc, slot_off(s))
}
fn slot_live(acc: &[u8], s: usize) -> bool {
    acc[slot_off(s) + 41] == 1
}
fn slot_level(acc: &[u8], s: usize) -> u8 {
    acc[slot_off(s) + 40]
}
fn slot_seq(acc: &[u8], s: usize) -> u64 {
    rd_u64(acc, slot_off(s) + 32)
}
fn retire(acc: &mut [u8], s: usize) {
    acc[slot_off(s) + 41] = 0;
    let live = rd_u32(acc, H_LIVE);
    wr_u32(acc, H_LIVE, live - 1);
}
/// Store a new live node in the next slot of the ring that is not live.
fn insert(acc: &mut [u8], value: &[u8; 32], level: u8) {
    let mut w = rd_u32(acc, H_WPTR) as usize;
    loop {
        let s = w;
        w = (w + 1) % SLOTS;
        if !slot_live(acc, s) {
            let o = slot_off(s);
            acc[o..o + 32].copy_from_slice(value);
            let seq = rd_u64(acc, H_SEQ);
            wr_u64(acc, o + 32, seq);
            wr_u64(acc, H_SEQ, seq + 1);
            acc[o + 40] = level;
            acc[o + 41] = 1;
            break;
        }
    }
    wr_u32(acc, H_WPTR, w as u32);
    let live = rd_u32(acc, H_LIVE);
    wr_u32(acc, H_LIVE, live + 1);
}

/// One merge in program code: the lowest level that holds two live nodes, its two oldest nodes,
/// older on the left. Returns false when no level holds two.
#[inline(never)]
fn merge_lowest(acc: &mut [u8]) -> bool {
    let mut count = [0u8; 34];
    let mut s = 0;
    while s < SLOTS {
        if slot_live(acc, s) {
            let l = slot_level(acc, s) as usize;
            if count[l] < 2 {
                count[l] += 1;
            }
        }
        s += 1;
    }
    let mut level = 0usize;
    while level < 34 && count[level] < 2 {
        level += 1;
    }
    if level >= 33 {
        return false;
    }
    let (mut a, mut b) = (usize::MAX, usize::MAX);
    let (mut sa, mut sb) = (u64::MAX, u64::MAX);
    let mut s = 0;
    while s < SLOTS {
        if slot_live(acc, s) && slot_level(acc, s) as usize == level {
            let q = slot_seq(acc, s);
            if q < sa {
                b = a;
                sb = sa;
                a = s;
                sa = q;
            } else if q < sb {
                b = s;
                sb = q;
            }
        }
        s += 1;
    }
    let parent = poseidon_in_program(&slot_value(acc, a), &slot_value(acc, b));
    retire(acc, a);
    retire(acc, b);
    insert(acc, &parent, level as u8 + 1);
    true
}

fn pay_forest(acc: &mut [u8], d: &[u8]) -> ProgramResult {
    if d.len() >= 2 && d[1] & FLAG_FACTS3 != 0 {
        return pay_facts3(acc, d);
    }
    let kind = acc[H_KIND];
    if kind != KIND_A && kind != KIND_B {
        return Err(custom(ERR_WRONG_KIND));
    }
    if d.len() < 2 {
        return Err(custom(ERR_BAD_DATA));
    }
    let flags = d[1];
    let compressed = flags & FLAG_COMPRESSED != 0;
    let eval = flags & FLAG_EVAL != 0;
    let offer = flags & FLAG_MERGE != 0;
    if kind == KIND_A && offer {
        return Err(custom(ERR_BAD_DATA));
    }
    let pl = proof_len(compressed);
    let given = 7 + eval as usize + (kind == KIND_B) as usize;
    let want = 2 + M + 2 + pl + given * 32 + CM_TAIL;
    if d.len() != want {
        return Err(custom(ERR_BAD_DATA));
    }
    let slots = &d[2..2 + M];
    let (ia, ib) = (d[2 + M] as usize, d[3 + M] as usize);
    let proof = &d[4 + M..4 + M + pl];
    let sc = &d[4 + M + pl..];
    let mut i = 0;
    while i < given {
        if !canonical(&sc[i * 32..i * 32 + 32]) {
            return Err(custom(ERR_NOT_CANONICAL));
        }
        i += 1;
    }
    let mut anchors: Vec<[u8; 32]> = Vec::with_capacity(M);
    for s in slots {
        anchors.push(slot_value(acc, *s as usize));
    }
    let mut publics: Vec<[u8; 32]> = Vec::with_capacity(7 + M + 3);
    for k in 0..7 {
        publics.push(arr32(sc, k * 32));
    }
    let vk: &[u8] = if eval {
        let h = arr32(sc, 7 * 32);
        let rho = challenge(DOMAIN, &h, &anchors);
        let y = horner(&anchors, &rho);
        publics.push(h);
        publics.push(rho);
        publics.push(y);
        if kind == KIND_A {
            &VK_FE
        } else {
            &VK_FEM
        }
    } else {
        publics.extend_from_slice(&anchors);
        if kind == KIND_A {
            &VK_FD
        } else {
            &VK_FDM
        }
    };
    let (ma, mb) = if offer { (slot_value(acc, ia), slot_value(acc, ib)) } else { ([0u8; 32], [0u8; 32]) };
    if kind == KIND_B {
        publics.push(ma);
        publics.push(mb);
        publics.push(arr32(sc, (given - 1) * 32));
    }
    verify(vk, proof, compressed, &publics)?;

    let leaves = rd_u64(acc, H_LEAVES);
    if leaves + 2 > 1u64 << DEPTH {
        return Err(custom(ERR_TREE));
    }
    wr_u64(acc, H_LEAVES, leaves + 2);
    let node = arr32(sc, 2 * 32);
    if kind == KIND_A {
        insert(acc, &node, 1);
        merge_lowest(acc);
        return Ok(());
    }
    // KIND_B: apply the merge fact first, while slots ia and ib still hold the values the proof used
    if offer {
        let fresh = ia != ib && slot_live(acc, ia) && slot_live(acc, ib) && slot_level(acc, ia) == slot_level(acc, ib) && slot_level(acc, ia) < DEPTH as u8;
        if fresh {
            let level = slot_level(acc, ia);
            retire(acc, ia);
            retire(acc, ib);
            insert(acc, &arr32(sc, (given - 1) * 32), level + 1);
        } else {
            let st = rd_u32(acc, H_STALE);
            wr_u32(acc, H_STALE, st + 1);
        }
    }
    insert(acc, &node, 1);
    if rd_u32(acc, H_LIVE) > LIVE_MAX {
        merge_lowest(acc);
    }
    Ok(())
}

/// KIND_B with FLAG_FACTS3: [1][flags][32 slots][ia0 ib0 ia1 ib1 ia2 ib2][proof][7 x 32][h][C0 C1 C2][cm0 cm1].
/// The evaluation covers the 32 anchors and, per fact, A and B (read from the named slots, or 0 if the
/// fact is not offered) and C (given). The proof shows C = H(A, B) for each. 10 public inputs.
fn pay_facts3(acc: &mut [u8], d: &[u8]) -> ProgramResult {
    if acc[H_KIND] != KIND_B {
        return Err(custom(ERR_WRONG_KIND));
    }
    let flags = d[1];
    let compressed = flags & FLAG_COMPRESSED != 0;
    let pl = proof_len(compressed);
    let given = 8 + FACTS;
    if flags & FLAG_EVAL == 0 || d.len() != 2 + M + 2 * FACTS + pl + given * 32 + CM_TAIL {
        return Err(custom(ERR_BAD_DATA));
    }
    let slots = &d[2..2 + M];
    let fs = &d[2 + M..2 + M + 2 * FACTS];
    let proof = &d[2 + M + 2 * FACTS..2 + M + 2 * FACTS + pl];
    let sc = &d[2 + M + 2 * FACTS + pl..];
    let mut i = 0;
    while i < given {
        if !canonical(&sc[i * 32..i * 32 + 32]) {
            return Err(custom(ERR_NOT_CANONICAL));
        }
        i += 1;
    }
    let mut vals: Vec<[u8; 32]> = Vec::with_capacity(M + 3 * FACTS);
    for s in slots {
        vals.push(slot_value(acc, *s as usize));
    }
    for f in 0..FACTS {
        if flags & (16 << f) != 0 {
            vals.push(slot_value(acc, fs[2 * f] as usize));
            vals.push(slot_value(acc, fs[2 * f + 1] as usize));
        } else {
            vals.push([0u8; 32]);
            vals.push([0u8; 32]);
        }
        vals.push(arr32(sc, (8 + f) * 32));
    }
    let h = arr32(sc, 7 * 32);
    let rho = challenge(DOMAIN, &h, &vals);
    let y = horner(&vals, &rho);
    let mut publics: Vec<[u8; 32]> = Vec::with_capacity(10);
    for k in 0..7 {
        publics.push(arr32(sc, k * 32));
    }
    publics.push(h);
    publics.push(rho);
    publics.push(y);
    verify(&VK_FE3, proof, compressed, &publics)?;

    let leaves = rd_u64(acc, H_LEAVES);
    if leaves + 2 > 1u64 << DEPTH {
        return Err(custom(ERR_TREE));
    }
    wr_u64(acc, H_LEAVES, leaves + 2);
    // every fact is judged on the state before any change; the fresh ones are applied together
    let mut used = [false; SLOTS];
    let mut fresh: [(usize, usize, usize); FACTS] = [(0, 0, 0); FACTS];
    let mut nf = 0;
    for f in 0..FACTS {
        if flags & (16 << f) == 0 {
            continue;
        }
        let (ia, ib) = (fs[2 * f] as usize, fs[2 * f + 1] as usize);
        let ok = ia != ib && !used[ia] && !used[ib] && slot_live(acc, ia) && slot_live(acc, ib) && slot_level(acc, ia) == slot_level(acc, ib) && slot_level(acc, ia) < DEPTH as u8;
        if ok {
            used[ia] = true;
            used[ib] = true;
            fresh[nf] = (ia, ib, f);
            nf += 1;
        } else {
            let st = rd_u32(acc, H_STALE);
            wr_u32(acc, H_STALE, st + 1);
        }
    }
    let mut made: [([u8; 32], u8); FACTS] = [([0u8; 32], 0); FACTS];
    for k in 0..nf {
        let (ia, ib, f) = fresh[k];
        let level = slot_level(acc, ia);
        let c = arr32(sc, (8 + f) * 32);
        retire(acc, ia);
        retire(acc, ib);
        made[k] = (c, level + 1);
    }
    for k in 0..nf {
        insert(acc, &made[k].0, made[k].1);
    }
    insert(acc, &arr32(sc, 2 * 32), 1);
    if rd_u32(acc, H_LIVE) > LIVE_MAX {
        merge_lowest(acc);
    }
    Ok(())
}

// ---------------------------------------------------------------- the standard tree (comparator)
fn set_root(acc: &mut [u8], root: &[u8; 32]) {
    let pos = (rd_u32(acc, O_ROOT_POS) as usize + 1) % ROOT_HISTORY;
    wr_u32(acc, O_ROOT_POS, pos as u32);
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
#[inline(never)]
fn append_pair_syscall(acc: &mut [u8], leaf0: &[u8; 32], leaf1: &[u8; 32]) -> ProgramResult {
    let next = rd_u64(acc, O_NEXT);
    if next & 1 != 0 || next + 2 > 1u64 << DEPTH {
        return Err(custom(ERR_TREE));
    }
    acc[O_FILLED..O_FILLED + 32].copy_from_slice(leaf0);
    let mut node = poseidon_syscall(leaf0, leaf1)?;
    let mut idx = next >> 1;
    let mut level = 1;
    while level < DEPTH {
        node = if idx & 1 == 0 {
            acc[O_FILLED + level * 32..O_FILLED + level * 32 + 32].copy_from_slice(&node);
            poseidon_syscall(&node, &arr32(&ZEROS, level * 32))?
        } else {
            poseidon_syscall(&arr32(acc, O_FILLED + level * 32), &node)?
        };
        idx >>= 1;
        level += 1;
    }
    set_root(acc, &node);
    wr_u64(acc, O_NEXT, next + 2);
    Ok(())
}
/// PayStd (KIND_STD: append with 32 syscall hashes) and PayQ (KIND_Q: push the two commitments to
/// the queue, no hashing). The same circuit and verifying key: membership against a known root.
fn pay_std(acc: &mut [u8], d: &[u8]) -> ProgramResult {
    let kind = acc[H_KIND];
    if (d[0] == IX_PAY_STD && kind != KIND_STD) || (d[0] == IX_PAY_Q && kind != KIND_Q) {
        return Err(custom(ERR_WRONG_KIND));
    }
    if d.len() < 2 {
        return Err(custom(ERR_BAD_DATA));
    }
    let compressed = d[1] & FLAG_COMPRESSED != 0;
    let pl = proof_len(compressed);
    if d.len() != 2 + pl + N_STD * 32 {
        return Err(custom(ERR_BAD_DATA));
    }
    let proof = &d[2..2 + pl];
    let sc = &d[2 + pl..];
    let mut publics: Vec<[u8; 32]> = Vec::with_capacity(N_STD);
    for k in 0..N_STD {
        if !canonical(&sc[k * 32..k * 32 + 32]) {
            return Err(custom(ERR_NOT_CANONICAL));
        }
        publics.push(arr32(sc, k * 32));
    }
    if !is_known_root(acc, &publics[0]) {
        return Err(custom(ERR_UNKNOWN_ROOT));
    }
    verify(&VK_STD, proof, compressed, &publics)?;
    if kind == KIND_STD {
        return append_pair_syscall(acc, &publics[3], &publics[4]);
    }
    let tail = rd_u64(acc, O_QTAIL);
    let next = rd_u64(acc, O_NEXT);
    if tail + 2 - next > Q_CAP as u64 || tail + 2 > 1u64 << DEPTH {
        return Err(custom(ERR_QUEUE));
    }
    let a = O_QUEUE + (tail as usize % Q_CAP) * 32;
    acc[a..a + 32].copy_from_slice(&publics[3]);
    let b = O_QUEUE + ((tail as usize + 1) % Q_CAP) * 32;
    acc[b..b + 32].copy_from_slice(&publics[4]);
    wr_u64(acc, O_QTAIL, tail + 2);
    Ok(())
}

/// Settle (KIND_Q, anyone): [5][flags][proof][new_root][h]. Moves the BATCH oldest queued leaves into
/// the tree. The program supplies old_root, start and the leaves; rho and y come from its leaves.
fn settle(acc: &mut [u8], d: &[u8]) -> ProgramResult {
    if acc[H_KIND] != KIND_Q {
        return Err(custom(ERR_WRONG_KIND));
    }
    if d.len() < 2 {
        return Err(custom(ERR_BAD_DATA));
    }
    let compressed = d[1] & FLAG_COMPRESSED != 0;
    let pl = proof_len(compressed);
    if d.len() != 2 + pl + 64 {
        return Err(custom(ERR_BAD_DATA));
    }
    let proof = &d[2..2 + pl];
    let new_root = arr32(d, 2 + pl);
    let h = arr32(d, 2 + pl + 32);
    if !canonical(&new_root) || !canonical(&h) {
        return Err(custom(ERR_NOT_CANONICAL));
    }
    let next = rd_u64(acc, O_NEXT);
    let tail = rd_u64(acc, O_QTAIL);
    if tail - next < BATCH as u64 {
        return Err(custom(ERR_QUEUE));
    }
    let mut leaves: Vec<[u8; 32]> = Vec::with_capacity(BATCH);
    for i in 0..BATCH {
        leaves.push(arr32(acc, O_QUEUE + ((next as usize + i) % Q_CAP) * 32));
    }
    let rho = challenge(SETTLE_DOMAIN, &h, &leaves);
    let y = horner(&leaves, &rho);
    let mut start = [0u8; 32];
    start[..8].copy_from_slice(&next.to_le_bytes());
    let publics = [arr32(acc, O_ROOT), new_root, start, h, rho, y];
    verify(&VK_SETTLE, proof, compressed, &publics)?;
    set_root(acc, &new_root);
    wr_u64(acc, O_NEXT, next + BATCH as u64);
    Ok(())
}

fn init(acc: &mut [u8], d: &[u8]) -> ProgramResult {
    if d.len() != 2 {
        return Err(custom(ERR_BAD_DATA));
    }
    if acc[H_INIT] != 0 {
        return Err(custom(ERR_ALREADY_INIT));
    }
    let kind = d[1];
    match kind {
        KIND_A | KIND_B => {
            if acc.len() != FOREST_LEN {
                return Err(custom(ERR_BAD_ACCOUNT));
            }
        }
        KIND_STD | KIND_Q => {
            if acc.len() != if kind == KIND_STD { STD_LEN } else { Q_LEN } {
                return Err(custom(ERR_BAD_ACCOUNT));
            }
            let empty_root = arr32(&ZEROS, DEPTH * 32);
            acc[O_ROOT..O_ROOT + 32].copy_from_slice(&empty_root);
            let mut i = 0;
            while i < DEPTH {
                acc[O_FILLED + i * 32..O_FILLED + i * 32 + 32].copy_from_slice(&ZEROS[i * 32..i * 32 + 32]);
                i += 1;
            }
            let mut i = 0;
            while i < ROOT_HISTORY {
                acc[O_HISTORY + i * 32..O_HISTORY + i * 32 + 32].copy_from_slice(&empty_root);
                i += 1;
            }
        }
        _ => return Err(custom(ERR_BAD_DATA)),
    }
    acc[H_INIT] = 1;
    acc[H_KIND] = kind;
    Ok(())
}

pub fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    let tag = *data.first().ok_or(custom(ERR_BAD_DATA))?;
    let st = accounts.first().ok_or(custom(ERR_BAD_ACCOUNT))?;
    if st.owner != program_id || !st.is_writable {
        return Err(custom(ERR_BAD_ACCOUNT));
    }
    let mut guard = st.try_borrow_mut_data()?;
    let acc: &mut [u8] = &mut guard;
    if acc.len() < HEADER {
        return Err(custom(ERR_BAD_ACCOUNT));
    }
    if tag == IX_INIT {
        return init(acc, data);
    }
    if acc[H_INIT] != 1 {
        return Err(custom(ERR_NOT_INIT));
    }
    match tag {
        IX_PAY => pay_forest(acc, data),
        IX_PAY_STD | IX_PAY_Q => pay_std(acc, data),
        IX_SETTLE => settle(acc, data),
        IX_MERGE => {
            if acc[H_KIND] != KIND_A && acc[H_KIND] != KIND_B {
                return Err(custom(ERR_WRONG_KIND));
            }
            if merge_lowest(acc) {
                Ok(())
            } else {
                Err(custom(ERR_NOTHING_TO_MERGE))
            }
        }
        _ => Err(custom(ERR_BAD_DATA)),
    }
}
