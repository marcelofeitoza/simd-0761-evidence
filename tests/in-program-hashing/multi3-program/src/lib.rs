//! Measurement spike, NOT production code: the 2-input Poseidon hash of the proposal (x^5 S-box,
//! width 3, 8 full rounds, 56 partial rounds, BLS12-381 scalar field, the proposal's real round
//! constants and matrix) computed by the program itself, in increasingly hand-tuned variants.
//!
//! ONE variant is compiled into each program file, chosen by a cargo feature:
//!
//!   v0e  ark-ff 0.6, textbook (dense) schedule. The untuned baseline.
//!   v1a  hand-written 4x64 Montgomery (CIOS no-carry + dedicated squaring), u128 limb products
//!   v1b  the same with every limb product written out as four 32x32 multiplies
//!   v2a  v1a + optimised schedule (sparse partial rounds)
//!   v2b  v1b + optimised schedule (sparse partial rounds)
//!   v3   9 limbs of 29 bits, lazy reduction, optimised schedule, safe Rust (fe29.rs)
//!   v4   v3 with volatile limb loads (unsafe Rust, no assembly; vol.rs)
//!   v5s  5 limbs of 52 bits, needs a 64x64 high multiply instruction, safe Rust (fe52.rs)
//!   v5   v5s with volatile limb loads (unsafe Rust, no assembly; vol.rs)
//!
//! WHERE `unsafe` IS, checked by the compiler:
//!   - consts.rs, fe29.rs, fe52.rs and fe64.rs start with `#![forbid(unsafe_code)]`, and every
//!     hash item of this file carries `#[forbid(unsafe_code)]`;
//!   - vol.rs (the volatile loads of v4 and v5) is the only hash source with `unsafe`, and it is
//!     compiled only under the features `v4` and `v5`;
//!   - in every other build (the variants marked safe) the whole crate is compiled under
//!     `deny(unsafe_code)` with exactly one exception written out below: `run`, which hands the
//!     result to the `sol_set_return_data` syscall. The SDK entrypoint macro also expands to
//!     `unsafe` code; the lint does not look inside a macro of another crate.
//!
//! Instruction data:
//!   [0]                                   empty instruction (entry and exit cost only)
//!   [1][n: u16 LE][a: 32 LE][b: 32 LE]    h = a; repeat n times: h = Poseidon(h, b); return h
//! The result is returned as 32 little-endian bytes through `sol_set_return_data`. The harness
//! compares it with a reference value; the program does not check anything itself.
#![cfg_attr(not(any(feature = "v4", feature = "v5")), deny(unsafe_code))]
use solana_account_info::AccountInfo;
use solana_program_error::{ProgramError, ProgramResult};
use solana_pubkey::Pubkey;

#[allow(dead_code)]
pub mod consts;
#[allow(dead_code)]
pub mod fe29;
#[allow(dead_code)]
pub mod fe52;
#[allow(dead_code)]
pub mod fe64;
/// the volatile loads of v4 and v5: the only hash source with `unsafe`, absent from safe builds
#[cfg(any(feature = "v4", feature = "v5"))]
#[allow(dead_code)]
pub mod vol;
/// the limb product: sol_multi3 under the feature `m3` (this fork's only change to the hash code)
#[allow(unsafe_code)]
pub mod wide;

solana_program_entrypoint::entrypoint!(process_instruction);

// SDK definition, so that a static-syscall target (sBPF v3) encodes the call correctly.
use solana_define_syscall::definitions::sol_set_return_data;

pub const ERR_BAD_OP: u32 = 0x300;
pub const ERR_BAD_DATA: u32 = 0x301;
/// the program file was built without a variant feature
pub const ERR_NO_VARIANT: u32 = 0x302;

pub const OP_EMPTY: u8 = 0;
pub const OP_CHAIN: u8 = 1;
pub const CHAIN_DATA_LEN: usize = 1 + 2 + 32 + 32;

fn custom(c: u32) -> ProgramError {
    ProgramError::Custom(c)
}

#[allow(dead_code)]
trait Variant {
    type E: Copy;
    /// canonical little-endian bytes -> internal form
    fn load(b: &[u8; 32]) -> Self::E;
    /// internal form -> canonical little-endian bytes
    fn store(e: &Self::E) -> [u8; 32];
    /// h <- H(h, b), n times
    fn chain(a: &Self::E, b: &Self::E, n: usize) -> Self::E;
}

// ---- v0e: ark-ff 0.6, textbook schedule, tables embedded in the program ----
#[cfg(feature = "v0e")]
#[forbid(unsafe_code)]
mod ark {
    use super::{consts, Variant};
    use ark_bls12_381::Fr;
    use ark_ff::{BigInt, Field, PrimeField};

    pub const RF: usize = 8;
    pub const RP: usize = 56;
    pub const ROUNDS: usize = RF + RP;

    #[inline(never)]
    fn mul(a: Fr, b: Fr) -> Fr {
        a * b
    }
    #[inline(never)]
    fn sq(a: Fr) -> Fr {
        a.square()
    }
    #[inline(never)]
    fn sbox(x: Fr) -> Fr {
        let x2 = sq(x);
        let x4 = sq(x2);
        mul(x4, x)
    }
    #[inline(always)]
    fn fr_c(l: &[u64; 4]) -> Fr {
        Fr::new_unchecked(BigInt::<4>(*l))
    }
    #[inline(never)]
    fn poseidon(a: Fr, b: Fr) -> Fr {
        use consts::{MDS64, RC64};
        let mut s0 = Fr::from(0u64);
        let mut s1 = a;
        let mut s2 = b;
        for r in 0..ROUNDS {
            s0 += fr_c(&RC64[r * 3]);
            s1 += fr_c(&RC64[r * 3 + 1]);
            s2 += fr_c(&RC64[r * 3 + 2]);
            let full = r < RF / 2 || r >= RF / 2 + RP;
            s0 = sbox(s0);
            if full {
                s1 = sbox(s1);
                s2 = sbox(s2);
            }
            let n0 = mul(fr_c(&MDS64[0]), s0) + mul(fr_c(&MDS64[1]), s1) + mul(fr_c(&MDS64[2]), s2);
            let n1 = mul(fr_c(&MDS64[3]), s0) + mul(fr_c(&MDS64[4]), s1) + mul(fr_c(&MDS64[5]), s2);
            let n2 = mul(fr_c(&MDS64[6]), s0) + mul(fr_c(&MDS64[7]), s1) + mul(fr_c(&MDS64[8]), s2);
            s0 = n0;
            s1 = n1;
            s2 = n2;
        }
        s0
    }
    pub struct V0E;
    impl Variant for V0E {
        type E = Fr;
        fn load(b: &[u8; 32]) -> Fr {
            let mut l = [0u64; 4];
            for i in 0..4 {
                let mut w = [0u8; 8];
                w.copy_from_slice(&b[i * 8..i * 8 + 8]);
                l[i] = u64::from_le_bytes(w);
            }
            // plain -> Montgomery: one multiplication by R^2
            mul(Fr::new_unchecked(BigInt::<4>(l)), fr_c(&consts::R2_64))
        }
        fn store(e: &Fr) -> [u8; 32] {
            let l = e.into_bigint().0;
            let mut o = [0u8; 32];
            for i in 0..4 {
                o[i * 8..i * 8 + 8].copy_from_slice(&l[i].to_le_bytes());
            }
            o
        }
        fn chain(a: &Fr, b: &Fr, n: usize) -> Fr {
            let mut h = *a;
            for _ in 0..n {
                h = poseidon(h, *b);
            }
            h
        }
    }
}

// ---- v1 / v2: hand-written 4x64 ----
#[allow(dead_code)]
struct V64<F, const SPARSE: bool>(core::marker::PhantomData<F>);
#[allow(dead_code)]
#[forbid(unsafe_code)]
fn tables64() -> fe64::Tables64<'static> {
    fe64::Tables64 { first: &consts::O64_FIRST, mds: &consts::MDS64, pre: &consts::O64_PRE, part: &consts::O64_PART, last: &consts::O64_LAST }
}
#[forbid(unsafe_code)]
impl<F: fe64::Field64, const SPARSE: bool> Variant for V64<F, SPARSE> {
    type E = fe64::Fe;
    fn load(b: &[u8; 32]) -> fe64::Fe {
        let mut o = [0u64; 4];
        fe64::from_le_bytes::<F>(&mut o, b, &consts::R2_64);
        o
    }
    fn store(e: &fe64::Fe) -> [u8; 32] {
        fe64::to_le_bytes::<F>(e)
    }
    fn chain(a: &fe64::Fe, b: &fe64::Fe, n: usize) -> fe64::Fe {
        let mut h = *a;
        let mut t = [0u64; 4];
        let tb = tables64();
        for _ in 0..n {
            if SPARSE {
                fe64::poseidon_sparse::<F>(&tb, &h, b, &mut t);
            } else {
                fe64::poseidon_dense::<F>(&consts::RC64, &consts::MDS64, &h, b, &mut t);
            }
            h = t;
        }
        h
    }
}

// ---- v3 / v4: 9x29 unsaturated + lazy reduction + optimised schedule ----
#[allow(dead_code)]
struct V29<O>(core::marker::PhantomData<O>);
#[allow(dead_code)]
#[forbid(unsafe_code)]
fn tables29() -> fe29::Tables29<'static> {
    fe29::Tables29 {
        init: &consts::C29_INIT[0],
        mds: &consts::MDS29,
        pre: &consts::PRE29,
        add_first: &consts::ADD_FIRST29,
        part_row: &consts::PART_ROW29,
        part_w: &consts::PART_W29,
        c_after: &consts::C_AFTER_29,
        add_last: &consts::ADD_LAST29,
    }
}
#[forbid(unsafe_code)]
impl<O: fe29::Ops> Variant for V29<O> {
    type E = fe29::Fe;
    fn load(b: &[u8; 32]) -> fe29::Fe {
        let mut o = fe29::ZERO;
        fe29::from_le_bytes::<O>(&mut o, b, &consts::R2_29);
        o
    }
    fn store(e: &fe29::Fe) -> [u8; 32] {
        fe29::to_le_bytes(e)
    }
    fn chain(a: &fe29::Fe, b: &fe29::Fe, n: usize) -> fe29::Fe {
        let mut h = *a;
        let mut t = fe29::ZERO;
        let tb = tables29();
        for _ in 0..n {
            fe29::poseidon::<O>(&tb, &h, b, &mut t);
            h = t;
        }
        h
    }
}

// ---- v5s / v5: 5x52 unsaturated (wants a 64x64 high multiply instruction) ----
#[allow(dead_code)]
struct V52<O>(core::marker::PhantomData<O>);
#[allow(dead_code)]
#[forbid(unsafe_code)]
fn tables52() -> fe52::Tables52<'static> {
    fe52::Tables52 {
        init: &consts::C52_INIT[0],
        mds: &consts::MDS52S,
        pre: &consts::PRE52S,
        add_first: &consts::ADD_FIRST52,
        part_row: &consts::PART_ROW52S,
        part_w: &consts::PART_W52,
        c_after: &consts::C_AFTER_52,
        add_last: &consts::ADD_LAST52,
        one_s: &consts::ONE52S,
    }
}
#[forbid(unsafe_code)]
impl<O: fe52::Ops> Variant for V52<O> {
    type E = fe52::Fe;
    fn load(b: &[u8; 32]) -> fe52::Fe {
        let mut o = fe52::ZERO;
        fe52::from_le_bytes::<O>(&mut o, b, &consts::R2_52S);
        o
    }
    fn store(e: &fe52::Fe) -> [u8; 32] {
        fe52::to_le_bytes(e)
    }
    fn chain(a: &fe52::Fe, b: &fe52::Fe, n: usize) -> fe52::Fe {
        let mut h = *a;
        let mut t = fe52::ZERO;
        let tb = tables52();
        for _ in 0..n {
            fe52::poseidon::<O>(&tb, &h, b, &mut t);
            h = t;
        }
        h
    }
}

#[allow(dead_code)]
#[forbid(unsafe_code)]
fn arr32(d: &[u8], off: usize) -> [u8; 32] {
    let mut o = [0u8; 32];
    o.copy_from_slice(&d[off..off + 32]);
    o
}

/// The one place where a safe variant's own code uses `unsafe`: the syscall that returns the
/// result. The hash itself (`V::load`, `V::chain`, `V::store`) is in items that forbid it.
#[allow(dead_code)]
#[allow(unsafe_code)]
#[inline(never)]
fn run<V: Variant>(d: &[u8], acc: &[AccountInfo]) -> ProgramResult {
    if d.len() != CHAIN_DATA_LEN {
        return Err(custom(ERR_BAD_DATA));
    }
    let n = u16::from_le_bytes([d[1], d[2]]) as usize;
    let a = V::load(&arr32(d, 3));
    let b = V::load(&arr32(d, 35));
    let out = V::store(&V::chain(&a, &b, n));
    // this fork: with an account of at least 32 bytes the result goes into its data (a VM harness
    // without a transaction has no return data); otherwise as return data, as in the spike
    if let Some(a0) = acc.first() {
        if a0.data_len() >= 32 {
            a0.try_borrow_mut_data()?[..32].copy_from_slice(&out);
            return Ok(());
        }
    }
    unsafe { sol_set_return_data(out.as_ptr(), out.len() as u64) };
    Ok(())
}

#[cfg(feature = "v0e")]
fn selected(d: &[u8], acc: &[AccountInfo]) -> ProgramResult {
    run::<ark::V0E>(d, acc)
}
#[cfg(feature = "v1a")]
fn selected(d: &[u8], acc: &[AccountInfo]) -> ProgramResult {
    run::<V64<fe64::FU128, false>>(d, acc)
}
#[cfg(feature = "v1b")]
fn selected(d: &[u8], acc: &[AccountInfo]) -> ProgramResult {
    run::<V64<fe64::FSplit, false>>(d, acc)
}
#[cfg(feature = "v2a")]
fn selected(d: &[u8], acc: &[AccountInfo]) -> ProgramResult {
    run::<V64<fe64::FU128, true>>(d, acc)
}
#[cfg(feature = "v2b")]
fn selected(d: &[u8], acc: &[AccountInfo]) -> ProgramResult {
    run::<V64<fe64::FSplit, true>>(d, acc)
}
#[cfg(feature = "v3")]
fn selected(d: &[u8], acc: &[AccountInfo]) -> ProgramResult {
    run::<V29<fe29::OpsSafe>>(d, acc)
}
#[cfg(feature = "v4")]
fn selected(d: &[u8], acc: &[AccountInfo]) -> ProgramResult {
    run::<V29<vol::v29::OpsVol>>(d, acc)
}
#[cfg(feature = "v5s")]
fn selected(d: &[u8], acc: &[AccountInfo]) -> ProgramResult {
    run::<V52<fe52::OpsSafe>>(d, acc)
}
#[cfg(feature = "v5")]
fn selected(d: &[u8], acc: &[AccountInfo]) -> ProgramResult {
    run::<V52<vol::v52::OpsVol>>(d, acc)
}
#[cfg(not(any(feature = "v0e", feature = "v1a", feature = "v1b", feature = "v2a", feature = "v2b", feature = "v3", feature = "v4", feature = "v5s", feature = "v5")))]
fn selected(_d: &[u8], _acc: &[AccountInfo]) -> ProgramResult {
    Err(custom(ERR_NO_VARIANT))
}

pub fn process_instruction(_pid: &Pubkey, _acc: &[AccountInfo], data: &[u8]) -> ProgramResult {
    match data.first() {
        Some(&OP_EMPTY) => Ok(()),
        Some(&OP_CHAIN) => selected(data, _acc),
        Some(_) => Err(custom(ERR_BAD_OP)),
        None => Err(custom(ERR_BAD_DATA)),
    }
}
