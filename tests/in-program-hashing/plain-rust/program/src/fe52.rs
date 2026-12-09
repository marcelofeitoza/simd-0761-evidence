//! V5 field arithmetic. It needs a 64x64 -> high-64 multiply instruction to be cheap. Where the
//! build target has none, it still computes the right value but the high multiply is emulated
//! and the variant is slow; the runner's table shows on which sBPF versions that happens.
//! BLS12-381 scalar field, UNSATURATED: 5 limbs of 52 bits in u64 slots, Montgomery form with
//! R = 2^260. No heap, no assembly. This file holds the safe variant V5s (`OpsSafe`) and is
//! compiled under `#![forbid(unsafe_code)]`. The volatile variant V5 (`vol::v52::OpsVol`) uses
//! `read_volatile` (unsafe Rust) and lives in vol.rs, see fe29.rs.
//!
//! A limb product is up to 104 bits. With one operand stored pre-shifted (xs = x << 12):
//!     low  52 bits of x*y = (xs * y mod 2^64) >> 12        (one `lmul`, one shift)
//!     high bits   of x*y = (xs * y) >> 64                   (one `uhmul`)
//! Both halves are below 2^54, so whole columns are summed in plain u64 accumulators with no
//! carry handling. 25 limb products per multiplication instead of 81 (9x29) or 16 saturated
//! ones that each need two carry chains.
//!
//! Multiplicative constants are stored pre-shifted; additive constants are stored plain.
//!
//! BOUNDS (r-units; rho = r / 2^260 < 0.0284; R / r = 35.3). redc(T) < T/R + r always.
//!  - an operand that gets shifted (or is stored shifted) must have every limb < 2^52;
//!    the other operand may have limbs up to 2^54 (state[1], state[2] reach < 62 r during the
//!    partial rounds: top limb < 2^53);
//!  - a column holds at most 15 low halves (< 2^52), 15 high halves (< 2^54), the reduction's
//!    10 halves (< 2^52) and a carry: below 2^59;
//!  - S-box inputs are below 6 r (top limb < 2^52). After the partial rounds state[1] and
//!    state[2] are multiplied once by the Montgomery form of 1, which brings them back below 3 r.
//! The harness compiles this file on the host with overflow panics and debug assertions on.
#![forbid(unsafe_code)]

use crate::fe29::{barrier, ld, st, Mode, Safe};

pub type Fe = [u64; 5];
pub const B: u32 = 52;
pub const SH: u32 = 12;
pub const MASK: u64 = (1u64 << B) - 1;
pub const ZERO: Fe = [0; 5];

pub const HALF: usize = 4;
pub const RP: usize = 56;

const MODULUS64: [u64; 4] = [0xffff_ffff_0000_0001, 0x53bd_a402_fffe_5bfe, 0x3339_d808_09a1_d805, 0x73ed_a753_299d_7d48];

const fn split52(l: [u64; 4]) -> Fe {
    [
        l[0] & MASK,
        ((l[0] >> 52) | (l[1] << 12)) & MASK,
        ((l[1] >> 40) | (l[2] << 24)) & MASK,
        ((l[2] >> 28) | (l[3] << 36)) & MASK,
        l[3] >> 16,
    ]
}
/// the modulus in 52-bit limbs
pub const P: Fe = split52(MODULUS64);
/// -r^{-1} mod 2^52
pub const N0: u64 = {
    let mut x: u64 = 1;
    let mut i = 0;
    while i < 7 {
        x = x.wrapping_mul(2u64.wrapping_sub(P[0].wrapping_mul(x)));
        i += 1;
    }
    x.wrapping_neg() & MASK
};

#[cfg(not(target_os = "solana"))]
pub mod count {
    use std::cell::Cell;
    thread_local! {
        pub static MUL: Cell<u64> = Cell::new(0);
        pub static SQR: Cell<u64> = Cell::new(0);
        pub static RED: Cell<u64> = Cell::new(0);
    }
    pub fn reset() {
        MUL.with(|c| c.set(0));
        SQR.with(|c| c.set(0));
        RED.with(|c| c.set(0));
    }
    pub fn get() -> (u64, u64, u64) {
        (MUL.with(|c| c.get()), SQR.with(|c| c.get()), RED.with(|c| c.get()))
    }
}
#[inline(always)]
#[allow(unused_variables)]
fn count(mul: u64, sqr: u64, red: u64) {
    #[cfg(not(target_os = "solana"))]
    {
        count::MUL.with(|c| c.set(c.get() + mul));
        count::SQR.with(|c| c.set(c.get() + sqr));
        count::RED.with(|c| c.set(c.get() + red));
    }
}

/// (a0, a1) += split(x * y) where `xs` = x << 12, x < 2^52
#[inline(always)]
fn term(a0: &mut u64, a1: &mut u64, xs: u64, y: u64) {
    *a1 += (((xs as u128) * (y as u128)) >> 64) as u64;
    *a0 += xs.wrapping_mul(y) >> SH;
}

/// column k of a * b, `bs` = b pre-shifted; the first `M::NC` limbs of `a` come from `ac`
#[inline(always)]
fn pcol<M: Mode>(a0: &mut u64, a1: &mut u64, a: &Fe, ac: &Fe, bs: &Fe, k: usize) {
    let lo = if k > 4 { k - 4 } else { 0 };
    let hi = if k < 4 { k } else { 4 };
    let mut i = lo;
    while i <= hi {
        let ai = if i < M::NC { ac[i] } else { ld::<M>(&a[i]) };
        term(a0, a1, ld::<M>(&bs[k - i]), ai);
        i += 1;
    }
}
/// column k of a * a: cross terms once, doubled, plus the diagonal term. `asx` = a pre-shifted.
#[inline(always)]
fn scol<M: Mode>(a0: &mut u64, a1: &mut u64, a: &Fe, asx: &Fe, k: usize) {
    let lo = if k > 4 { k - 4 } else { 0 };
    let (mut c0, mut c1) = (0u64, 0u64);
    let mut i = lo;
    while 2 * i < k {
        term(&mut c0, &mut c1, ld::<M>(&asx[i]), ld::<M>(&a[k - i]));
        i += 1;
    }
    *a0 += c0 + c0;
    *a1 += c1 + c1;
    if k % 2 == 0 {
        term(a0, a1, ld::<M>(&asx[k / 2]), ld::<M>(&a[k / 2]));
    }
}

#[inline(always)]
fn lo_step<M: Mode>(k: usize, ms: &mut Fe, a0: &mut u64, a1: &mut u64) {
    let mut i = 0;
    while i < k {
        term(a0, a1, ld::<M>(&ms[i]), P[k - i]);
        i += 1;
    }
    // quotient digit, already in shifted form: ((a0 * N0) mod 2^52) << 12
    let mk = a0.wrapping_mul(N0) << SH;
    st::<M>(&mut ms[k], mk);
    term(a0, a1, mk, P[0]);
    debug_assert!(*a0 & MASK == 0);
    *a0 = *a1 + (*a0 >> B);
    *a1 = 0;
}
#[inline(always)]
fn hi_step<M: Mode>(k: usize, ms: &Fe, a0: &mut u64, a1: &mut u64) -> u64 {
    let mut i = k - 4;
    while i < 5 {
        term(a0, a1, ld::<M>(&ms[i]), P[k - i]);
        i += 1;
    }
    let o = *a0 & MASK;
    *a0 = *a1 + (*a0 >> B);
    *a1 = 0;
    o
}

/// Product-scanning Montgomery reduction interleaved with the column producer (two accumulators:
/// the current column and the pending high halves for the next one).
macro_rules! fips52 {
    (@lo $M:ident $m:ident $a0:ident $a1:ident |$k:ident, $x0:ident, $x1:ident| $col:expr; $($n:literal)*) => {
        $( { let $k: usize = $n; { let ($x0, $x1) = (&mut $a0, &mut $a1); $col; } lo_step::<$M>($n, &mut $m, &mut $a0, &mut $a1); } )*
    };
    (@hi $M:ident $out:expr, $m:ident $a0:ident $a1:ident |$k:ident, $x0:ident, $x1:ident| $col:expr, |$i:ident| $hi:expr; $($n:literal)*) => {
        $( { let $k: usize = $n; let $i: usize = $n - 5; { let ($x0, $x1) = (&mut $a0, &mut $a1); $col; } $a0 += $hi; let o = hi_step::<$M>($n, &$m, &mut $a0, &mut $a1); st::<$M>(&mut $out[$n - 5], o); } )*
    };
    ($M:ident, $out:expr, |$k:ident, $x0:ident, $x1:ident| $col:expr, |$i:ident| $hi:expr) => {{
        let mut m = [0u64; 5];
        let mut a0: u64 = 0;
        let mut a1: u64 = 0;
        fips52!(@lo $M m a0 a1 |$k, $x0, $x1| $col; 0 1 2 3 4);
        fips52!(@hi $M $out, m a0 a1 |$k, $x0, $x1| $col, |$i| $hi; 5 6 7 8);
        let $i: usize = 4;
        let top = a0 + $hi;
        debug_assert!(a1 == 0 && top < (1u64 << 54), "top limb out of range");
        st::<$M>(&mut $out[4], top);
    }};
}

/// shifted copy of an operand (all limbs must be below 2^52)
#[inline(always)]
fn shifted<M: Mode>(b: &Fe) -> Fe {
    let mut s = [0u64; 5];
    let mut i = 0;
    while i < 5 {
        debug_assert!(b[i] <= MASK, "operand to shift is not tight");
        st::<M>(&mut s[i], b[i] << SH);
        i += 1;
    }
    s
}
#[inline(always)]
fn cache<M: Mode>(a: &Fe) -> Fe {
    let mut c = [0u64; 5];
    let mut i = 0;
    while i < M::NC {
        c[i] = a[i];
        i += 1;
    }
    c
}

// The four generic bodies are `pub` so that vol.rs can instantiate them with the volatile mode.
/// out = a*b/R; `b` tight
#[inline(always)]
pub fn mul_impl<M: Mode>(out: &mut Fe, a: &Fe, b: &Fe) {
    count(1, 0, 1);
    let bs = shifted::<M>(b);
    let ac = cache::<M>(a);
    fips52!(M, out, |k, x0, x1| pcol::<M>(x0, x1, a, &ac, &bs, k), |_i| 0u64);
}
/// out = a*a/R; `a` tight
#[inline(always)]
pub fn sqr_impl<M: Mode>(out: &mut Fe, a: &Fe) {
    count(0, 1, 1);
    let asx = shifted::<M>(a);
    fips52!(M, out, |k, x0, x1| scol::<M>(x0, x1, a, &asx, k), |_i| 0u64);
}
/// out = (x0*c0 + x1*c1 + x2*c2)/R + add; `cs` = the constants pre-shifted
#[inline(always)]
pub fn dot3_add_impl<M: Mode>(out: &mut Fe, x: &[Fe; 3], cs: &[Fe; 3], add: &Fe) {
    count(3, 0, 1);
    let ac = cache::<M>(&x[0]);
    let z = ZERO;
    let mut slot = 0u64;
    fips52!(
        M,
        out,
        |k, x0, x1| {
            pcol::<M>(x0, x1, &x[0], &ac, &cs[0], k);
            barrier::<M>(x0, &mut slot);
            pcol::<NoCache<M>>(x0, x1, &x[1], &z, &cs[1], k);
            barrier::<M>(x0, &mut slot);
            pcol::<NoCache<M>>(x0, x1, &x[2], &z, &cs[2], k)
        },
        |i| ld::<M>(&add[i])
    );
}
/// acc = x*c/R + acc; `cs` = the constant pre-shifted
#[inline(always)]
pub fn mul_acc_impl<M: Mode>(acc: &mut Fe, x: &Fe, cs: &Fe) {
    count(1, 0, 1);
    let ac = cache::<M>(x);
    fips52!(M, acc, |k, x0, x1| pcol::<M>(x0, x1, x, &ac, cs, k), |i| ld::<M>(&acc[i]));
}

pub struct NoCache<M>(core::marker::PhantomData<M>);
impl<M: Mode> Mode for NoCache<M> {
    const VOL: bool = M::VOL;
    const NC: usize = 0;
    #[inline(always)]
    fn ld_vol(p: &u64) -> u64 {
        M::ld_vol(p)
    }
    #[inline(always)]
    fn st_vol(p: &mut u64, v: u64) {
        M::st_vol(p, v)
    }
}
/// load mode and cache size for this module (the volatile one, `vol::Vol52`, is in vol.rs)
pub struct Safe52;
impl Mode for Safe52 {
    const VOL: bool = Safe::VOL;
    const NC: usize = 0;
    // never called (`VOL` is false); ordinary read and write, see fe29.rs
    #[inline(always)]
    fn ld_vol(p: &u64) -> u64 {
        Safe::ld_vol(p)
    }
    #[inline(always)]
    fn st_vol(p: &mut u64, v: u64) {
        Safe::st_vol(p, v)
    }
}

pub trait Ops {
    fn mul(out: &mut Fe, a: &Fe, b: &Fe);
    fn sqr(out: &mut Fe, a: &Fe);
    fn dot3_add(out: &mut Fe, x: &[Fe; 3], cs: &[Fe; 3], add: &Fe);
    fn mul_acc(acc: &mut Fe, x: &Fe, cs: &Fe);
}
macro_rules! ops_impl {
    ($name:ident, $mode:ident, $mul:ident, $sqr:ident, $dot:ident, $macc:ident) => {
        #[inline(never)]
        pub fn $mul(out: &mut Fe, a: &Fe, b: &Fe) {
            mul_impl::<$mode>(out, a, b)
        }
        #[inline(never)]
        pub fn $sqr(out: &mut Fe, a: &Fe) {
            sqr_impl::<$mode>(out, a)
        }
        #[inline(never)]
        pub fn $dot(out: &mut Fe, x: &[Fe; 3], cs: &[Fe; 3], add: &Fe) {
            dot3_add_impl::<$mode>(out, x, cs, add)
        }
        #[inline(never)]
        pub fn $macc(acc: &mut Fe, x: &Fe, cs: &Fe) {
            mul_acc_impl::<$mode>(acc, x, cs)
        }
        pub struct $name;
        impl Ops for $name {
            #[inline(always)]
            fn mul(out: &mut Fe, a: &Fe, b: &Fe) {
                $mul(out, a, b)
            }
            #[inline(always)]
            fn sqr(out: &mut Fe, a: &Fe) {
                $sqr(out, a)
            }
            #[inline(always)]
            fn dot3_add(out: &mut Fe, x: &[Fe; 3], cs: &[Fe; 3], add: &Fe) {
                $dot(out, x, cs, add)
            }
            #[inline(always)]
            fn mul_acc(acc: &mut Fe, x: &Fe, cs: &Fe) {
                $macc(acc, x, cs)
            }
        }
    };
}
ops_impl!(OpsSafe, Safe52, mul, sqr, dot3_add, mul_acc);
// vol.rs invokes the same macro for the volatile mode (`vol::v52::OpsVol`).
#[allow(unused_imports)]
pub(crate) use ops_impl;

/// out = a + b with carry propagation (result tight when the value is below 2^260)
#[inline(always)]
pub fn add_norm(out: &mut Fe, a: &Fe, b: &Fe) {
    let mut c = 0u64;
    let mut i = 0;
    while i < 4 {
        let t = a[i] + b[i] + c;
        out[i] = t & MASK;
        c = t >> B;
        i += 1;
    }
    out[4] = a[4] + b[4] + c;
}

/// canonical little-endian bytes -> Montgomery form. `r2s` = (2^520 mod r) pre-shifted.
pub fn from_le_bytes<O: Ops>(out: &mut Fe, b: &[u8; 32], r2s: &Fe) {
    let mut l = [0u64; 4];
    let mut i = 0;
    while i < 4 {
        let mut w = [0u8; 8];
        w.copy_from_slice(&b[i * 8..i * 8 + 8]);
        l[i] = u64::from_le_bytes(w);
        i += 1;
    }
    let x = split52(l);
    *out = ZERO;
    O::mul_acc(out, &x, r2s);
}

/// Montgomery form (tight) -> canonical little-endian bytes in [0, r)
pub fn to_le_bytes(a: &Fe) -> [u8; 32] {
    count(0, 0, 1);
    let mut o = ZERO;
    fips52!(Safe52, o, |k, x0, _x1| if k < 5 { *x0 += a[k] }, |_i| 0u64);
    let mut l = [o[0] | (o[1] << 52), (o[1] >> 12) | (o[2] << 40), (o[2] >> 24) | (o[3] << 28), (o[3] >> 36) | (o[4] << 16)];
    if l == MODULUS64 {
        l = [0; 4];
    }
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 4 {
        out[i * 8..i * 8 + 8].copy_from_slice(&l[i].to_le_bytes());
        i += 1;
    }
    out
}

pub struct Tables52<'a> {
    /// constants of round 0 (plain)
    pub init: &'a [Fe; 3],
    /// MDS rows, pre-shifted
    pub mds: &'a [[Fe; 3]; 3],
    /// replaces the MDS in full round 3, pre-shifted
    pub pre: &'a [[Fe; 3]; 3],
    /// added after the linear layer of full rounds 0..3 (plain)
    pub add_first: &'a [[Fe; 3]; 4],
    /// per partial round: sparse row 0 = [m00, vh0, vh1], pre-shifted
    pub part_row: &'a [[Fe; 3]; RP],
    /// per partial round: [w0 (shifted), w1 (shifted), constant added to the new state[0] (plain)]
    pub part_w: &'a [[Fe; 3]; RP],
    /// constants of the first full round after the partial rounds, for state[1], state[2] (plain)
    pub c_after: &'a [Fe; 2],
    /// added after the linear layer of the last four full rounds except the final one (plain)
    pub add_last: &'a [[Fe; 3]; 3],
    /// Montgomery form of 1 (2^260 mod r), pre-shifted
    pub one_s: &'a Fe,
}

/// V5: same schedule as fe29::poseidon. 428 limb-level products, 160 squarings, 432 reductions;
/// the harness counts them on the host and asserts these numbers.
#[inline(never)]
pub fn poseidon<O: Ops>(t: &Tables52, a: &Fe, b: &Fe, out: &mut Fe) {
    let mut s: [Fe; 3] = [t.init[0], ZERO, ZERO];
    add_norm(&mut s[1], a, &t.init[1]);
    add_norm(&mut s[2], b, &t.init[2]);
    let mut x: [Fe; 3] = [ZERO; 3];
    let (mut t2, mut t4) = (ZERO, ZERO);
    let mut r = 0;
    while r < HALF {
        let mut i = 0;
        while i < 3 {
            O::sqr(&mut t2, &s[i]);
            O::sqr(&mut t4, &t2);
            O::mul(&mut x[i], &t4, &s[i]);
            i += 1;
        }
        let m = if r == HALF - 1 { t.pre } else { t.mds };
        let mut i = 0;
        while i < 3 {
            O::dot3_add(&mut s[i], &x, &m[i], &t.add_first[r][i]);
            i += 1;
        }
        r += 1;
    }
    let mut cur = s[0];
    x[1] = s[1];
    x[2] = s[2];
    let mut p = 0;
    while p < RP {
        O::sqr(&mut t2, &cur);
        O::sqr(&mut t4, &t2);
        O::mul(&mut x[0], &t4, &cur);
        let w = &t.part_w[p];
        O::dot3_add(&mut cur, &x, &t.part_row[p], &w[2]);
        let [x0, x1, x2] = &mut x;
        O::mul_acc(x1, x0, &w[0]);
        O::mul_acc(x2, x0, &w[1]);
        p += 1;
    }
    // state[1], state[2] have grown to tens of r: one multiplication by 1 brings them back,
    // with the next round's constant folded in.
    s[0] = cur;
    s[1] = t.c_after[0];
    O::mul_acc(&mut s[1], &x[1], t.one_s);
    s[2] = t.c_after[1];
    O::mul_acc(&mut s[2], &x[2], t.one_s);
    let mut r = 0;
    while r < HALF {
        let mut i = 0;
        while i < 3 {
            O::sqr(&mut t2, &s[i]);
            O::sqr(&mut t4, &t2);
            O::mul(&mut x[i], &t4, &s[i]);
            i += 1;
        }
        if r < HALF - 1 {
            let mut i = 0;
            while i < 3 {
                O::dot3_add(&mut s[i], &x, &t.mds[i], &t.add_last[r][i]);
                i += 1;
            }
        } else {
            O::dot3_add(out, &x, &t.mds[0], &ZERO);
        }
        r += 1;
    }
}
