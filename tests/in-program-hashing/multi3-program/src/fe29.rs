//! V3 / V4 field arithmetic: BLS12-381 scalar field in an UNSATURATED representation chosen for
//! a 64-bit VM that has no widening multiply (sBPF v0, v1, v3): 9 limbs of 29 bits in u64 slots,
//! Montgomery form with R = 2^261. No heap, no assembly.
//!  - V3 (`OpsSafe`, this file): safe Rust only. This file is compiled under
//!    `#![forbid(unsafe_code)]`, so the compiler rejects any `unsafe` in it.
//!  - V4 (`vol::v29::OpsVol`, in vol.rs): identical arithmetic, limbs read with `read_volatile`
//!    (unsafe Rust) so the compiler cannot hoist 18+ limbs into 10 registers and spill them. The
//!    arithmetic below is generic over a `Mode`; `ld` and `st` pick the ordinary or the volatile
//!    access by the constant `Mode::VOL`. The volatile `Mode`, its `read_volatile` and
//!    `write_volatile`, and everything instantiated with it live in vol.rs, the only hash source
//!    file with `unsafe`, which is not compiled into the programs of the safe variants.
//!
//! Why this is cheaper on sBPF:
//!  - a limb product is below 2^58, so a whole product column (9 terms, even 27 for a 3-term dot
//!    product) is summed in ONE u64 with plain `mul` + `add`: no 128-bit emulation, no carry flags;
//!  - r = 1 mod 2^29, so the Montgomery quotient digit is just `(-acc) & MASK` (no multiply) and
//!    the lowest modulus limb is 1;
//!  - R / r is about 70.7, so values are kept in a redundant range (no conditional subtraction
//!    anywhere in the permutation); only the final output is made canonical;
//!  - lazy reduction: a dot product of 3 pairs uses ONE reduction, and `w*x + s` and
//!    "+ round constant" are folded into the upper half of a reduction for 2 instructions a limb.
//!
//! BOUNDS (r-units for values; rho = r / 2^261 < 0.01416). redc(T) < T/R + r always.
//!  - "tight": every limb < 2^29 (the top limb holds any excess), value < 2^261 = 70.67 r.
//!  - Column sums: a 3-term dot product of tight operands is < 27 * 2^58 < 2^62.8; a square or
//!    product with one operand's limbs < 2^30 is < 9 * 2^60 < 2^63.2; the reduction adds
//!    < 8 * 2^58 = 2^61 plus a carry < 2^35. Everything stays below 2^64.
//!  - Values: S-box outputs are < 1.1 r for inputs < 3.7 r. In the 56 sparse partial rounds
//!    state[1] and state[2] grow by < 1.016 r per round (they are never squared there), reaching
//!    < 60 r < 70.67 r, so their top limb stays below 2^29. The next full round brings them down.
//! The harness compiles this exact file on the host with integer-overflow panics enabled and
//! checks the limb bound after every operation (`debug_assert!`), on random and extreme inputs.
//!
//! Operation counters exist only off-chain.
#![forbid(unsafe_code)]

pub type Fe = [u64; 9];
pub const B: u32 = 29;
pub const MASK: u64 = (1u64 << B) - 1;
pub const ZERO: Fe = [0; 9];

pub const HALF: usize = 4;
pub const RP: usize = 56;

const MODULUS64: [u64; 4] = [0xffff_ffff_0000_0001, 0x53bd_a402_fffe_5bfe, 0x3339_d808_09a1_d805, 0x73ed_a753_299d_7d48];

const fn split29(l: [u64; 4]) -> Fe {
    let mut o = [0u64; 9];
    let mut i = 0;
    while i < 9 {
        let bit = 29 * i;
        let (w, s) = (bit / 64, bit % 64);
        let mut v = l[w] >> s;
        if s + 29 > 64 && w + 1 < 4 {
            v |= l[w + 1] << (64 - s);
        }
        o[i] = v & MASK;
        i += 1;
    }
    o
}
/// the modulus in 29-bit limbs; P[0] == 1
pub const P: Fe = split29(MODULUS64);
const _: () = assert!(P[0] == 1);

#[cfg(not(target_os = "solana"))]
pub mod count {
    use std::cell::Cell;
    thread_local! {
        pub static MUL: Cell<u64> = Cell::new(0);  // full 9x9 limb products
        pub static SQR: Cell<u64> = Cell::new(0);  // dedicated squarings
        pub static RED: Cell<u64> = Cell::new(0);  // Montgomery reductions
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

/// How limbs are read from memory. Purely a code-generation choice; the arithmetic is identical.
///  - `Safe` (here): ordinary reads. The compiler hoists all limbs into (10) registers and then
///    spills.
///  - `vol::Vol` (vol.rs): `read_volatile` (unsafe Rust, no assembly): each use is one load
///    straight from the operand, in source order, so nothing is spilled.
pub trait Mode {
    /// true only for the volatile modes of vol.rs
    const VOL: bool;
    /// how many low limbs of the second operand are read once and kept in registers
    const NC: usize;
    /// The load used when `VOL` is true. The volatile modes implement it in vol.rs with
    /// `read_volatile`; this file cannot, because it forbids `unsafe`.
    fn ld_vol(p: &u64) -> u64;
    /// The store used when `VOL` is true (`write_volatile` in vol.rs).
    fn st_vol(p: &mut u64, v: u64);
}
pub struct Safe;
impl Mode for Safe {
    const VOL: bool = false;
    const NC: usize = 0;
    // Never called: `VOL` is false, so `ld` and `st` below take the ordinary branch. They are
    // ordinary reads and writes here so that this mode stays safe whatever calls them.
    #[inline(always)]
    fn ld_vol(p: &u64) -> u64 {
        *p
    }
    #[inline(always)]
    fn st_vol(p: &mut u64, v: u64) {
        *p = v
    }
}
/// Volatile mode only: park the running sum in a stack slot and read it back (2 instructions).
/// It splits a very long add chain so the instruction scheduler cannot pile up pending products.
#[inline(always)]
pub fn barrier<M: Mode>(acc: &mut u64, slot: &mut u64) {
    if M::VOL {
        st::<M>(slot, *acc);
        *acc = ld::<M>(slot);
    }
}
/// read the first NC limbs once (ordinary reads)
#[inline(always)]
fn cache<M: Mode>(b: &Fe) -> Fe {
    let mut c = [0u64; 9];
    let mut i = 0;
    while i < M::NC {
        c[i] = b[i];
        i += 1;
    }
    c
}
/// same load mode, cache size used by the squaring
pub struct Sq<M>(core::marker::PhantomData<M>);
impl<M: Mode> Mode for Sq<M> {
    const VOL: bool = M::VOL;
    const NC: usize = if M::VOL { 4 } else { 0 };
    #[inline(always)]
    fn ld_vol(p: &u64) -> u64 {
        M::ld_vol(p)
    }
    #[inline(always)]
    fn st_vol(p: &mut u64, v: u64) {
        M::st_vol(p, v)
    }
}
/// same load mode, no cached limbs (dot products have six operands)
pub struct Dot<M>(core::marker::PhantomData<M>);
impl<M: Mode> Mode for Dot<M> {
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
/// Load one limb the way mode `M` does it. For the safe modes `VOL` is the constant false, so
/// this is the ordinary read and the other branch is never compiled into the program.
#[inline(always)]
pub fn ld<M: Mode>(p: &u64) -> u64 {
    if M::VOL {
        M::ld_vol(p)
    } else {
        *p
    }
}
/// Store one limb the way mode `M` does it; see `ld`.
#[inline(always)]
pub fn st<M: Mode>(p: &mut u64, v: u64) {
    if M::VOL {
        M::st_vol(p, v)
    } else {
        *p = v
    }
}

/// acc += column k of a*b; `bc` holds the cached low limbs of b
#[inline(always)]
fn pcol<M: Mode>(acc: &mut u64, a: &Fe, b: &Fe, bc: &Fe, k: usize) {
    let lo = if k > 8 { k - 8 } else { 0 };
    let hi = if k < 8 { k } else { 8 };
    let mut i = lo;
    while i <= hi {
        let bj = if k - i < M::NC { bc[k - i] } else { ld::<M>(&b[k - i]) };
        *acc += ld::<M>(&a[i]) * bj;
        i += 1;
    }
}
/// acc += column k of a*a: cross terms once, doubled, plus the diagonal term; `ac` = cached low limbs
#[inline(always)]
fn scol<M: Mode>(acc: &mut u64, a: &Fe, ac: &Fe, k: usize) {
    let lo = if k > 8 { k - 8 } else { 0 };
    let mut s = 0u64;
    let mut i = lo;
    while 2 * i < k {
        let ai = if i < M::NC { ac[i] } else { ld::<M>(&a[i]) };
        let aj = if k - i < M::NC { ac[k - i] } else { ld::<M>(&a[k - i]) };
        s += ai * aj;
        i += 1;
    }
    *acc += s + s;
    if k % 2 == 0 {
        let d = if k / 2 < M::NC { ac[k / 2] } else { ld::<M>(&a[k / 2]) };
        *acc += d * d;
    }
}

/// Montgomery step for a low column (k in 0..9): add the column, add m_i * P[k-i] for earlier
/// digits, derive this column's digit, shift.
#[inline(always)]
fn lo_step<M: Mode>(k: usize, m: &mut [u64; 9], acc: &mut u64) {
    let mut i = 0;
    while i < k {
        *acc += ld::<M>(&m[i]) * P[k - i];
        i += 1;
    }
    let mk = acc.wrapping_neg() & MASK;
    st::<M>(&mut m[k], mk);
    *acc = (*acc + mk) >> B; // P[0] == 1, so adding m_k clears the low 29 bits
}
/// Montgomery step for a high column (k in 9..17): returns result limb k-9.
#[inline(always)]
fn hi_step<M: Mode>(k: usize, m: &[u64; 9], acc: &mut u64) -> u64 {
    let mut i = k - 8;
    while i < 9 {
        *acc += ld::<M>(&m[i]) * P[k - i];
        i += 1;
    }
    let o = *acc & MASK;
    *acc >>= B;
    o
}

/// Product-scanning Montgomery reduction, interleaved with the column producer.
/// `$col` adds the unreduced column k to the running accumulator; `$hi` is an addend for result
/// limb i (already in the Montgomery domain), folded in before the carry so limbs stay tight.
macro_rules! fips {
    (@lo $M:ident $m:ident $acc:ident |$k:ident, $a:ident| $col:expr; $($n:literal)*) => {
        $( { let $k: usize = $n; { let $a = &mut $acc; $col; } lo_step::<$M>($n, &mut $m, &mut $acc); } )*
    };
    (@hi $M:ident $out:expr, $m:ident $acc:ident |$k:ident, $a:ident| $col:expr, |$i:ident| $hi:expr; $($n:literal)*) => {
        $( { let $k: usize = $n; let $i: usize = $n - 9; { let $a = &mut $acc; $col; } $acc += $hi; let o = hi_step::<$M>($n, &$m, &mut $acc); st::<$M>(&mut $out[$n - 9], o); } )*
    };
    ($M:ident, $out:expr, |$k:ident, $a:ident| $col:expr, |$i:ident| $hi:expr) => {{
        let mut m = [0u64; 9];
        let mut acc: u64 = 0;
        fips!(@lo $M m acc |$k, $a| $col; 0 1 2 3 4 5 6 7 8);
        fips!(@hi $M $out, m acc |$k, $a| $col, |$i| $hi; 9 10 11 12 13 14 15 16);
        let $i: usize = 8;
        let top = acc + $hi;
        debug_assert!(top <= MASK, "top limb out of range");
        st::<$M>(&mut $out[8], top);
    }};
}

// The four generic bodies are `pub` so that vol.rs can instantiate them with the volatile mode.
#[inline(always)]
pub fn mul_impl<M: Mode>(out: &mut Fe, a: &Fe, b: &Fe) {
    count(1, 0, 1);
    let bc = cache::<M>(b);
    fips!(M, out, |k, acc| pcol::<M>(acc, a, b, &bc, k), |_i| 0u64);
}
#[inline(always)]
pub fn sqr_impl<M: Mode>(out: &mut Fe, a: &Fe) {
    count(0, 1, 1);
    let ac = cache::<Sq<M>>(a);
    fips!(M, out, |k, acc| scol::<Sq<M>>(acc, a, &ac, k), |_i| 0u64);
}
#[inline(always)]
pub fn dot3_add_impl<M: Mode>(out: &mut Fe, x: &[Fe; 3], c: &[Fe; 3], add: &Fe) {
    count(3, 0, 1);
    let z = ZERO;
    let bc = cache::<M>(&c[0]);
    let mut slot = 0u64;
    fips!(
        M,
        out,
        |k, acc| {
            pcol::<M>(acc, &x[0], &c[0], &bc, k);
            barrier::<M>(acc, &mut slot);
            pcol::<Dot<M>>(acc, &x[1], &c[1], &z, k);
            barrier::<M>(acc, &mut slot);
            pcol::<Dot<M>>(acc, &x[2], &c[2], &z, k)
        },
        |i| ld::<M>(&add[i])
    );
}
#[inline(always)]
pub fn mul_acc_impl<M: Mode>(acc_fe: &mut Fe, x: &Fe, c: &Fe) {
    count(1, 0, 1);
    let bc = cache::<M>(c);
    fips!(M, acc_fe, |k, acc| pcol::<M>(acc, x, c, &bc, k), |i| ld::<M>(&acc_fe[i]));
}

/// The four out-of-line field operations of one code-generation mode.
pub trait Ops {
    /// out = a*b/R. One operand may have limbs up to 2^30 (see BOUNDS).
    fn mul(out: &mut Fe, a: &Fe, b: &Fe);
    /// out = a*a/R (45 limb products instead of 81)
    fn sqr(out: &mut Fe, a: &Fe);
    /// out = (x0*c0 + x1*c1 + x2*c2)/R + add: three products, ONE reduction, addend folded in.
    fn dot3_add(out: &mut Fe, x: &[Fe; 3], c: &[Fe; 3], add: &Fe);
    /// acc = x*c/R + acc
    fn mul_acc(acc: &mut Fe, x: &Fe, c: &Fe);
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
        pub fn $dot(out: &mut Fe, x: &[Fe; 3], c: &[Fe; 3], add: &Fe) {
            dot3_add_impl::<$mode>(out, x, c, add)
        }
        #[inline(never)]
        pub fn $macc(acc: &mut Fe, x: &Fe, c: &Fe) {
            mul_acc_impl::<$mode>(acc, x, c)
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
            fn dot3_add(out: &mut Fe, x: &[Fe; 3], c: &[Fe; 3], add: &Fe) {
                $dot(out, x, c, add)
            }
            #[inline(always)]
            fn mul_acc(acc: &mut Fe, x: &Fe, c: &Fe) {
                $macc(acc, x, c)
            }
        }
    };
}
ops_impl!(OpsSafe, Safe, mul, sqr, dot3_add, mul_acc);
// vol.rs invokes the same macro for the volatile mode (`vol::v29::OpsVol`).
#[allow(unused_imports)]
pub(crate) use ops_impl;

/// out = a + b, limb-wise, no carry (limbs below 2^30 afterwards)
#[inline(always)]
pub fn add(out: &mut Fe, a: &Fe, b: &Fe) {
    let mut i = 0;
    while i < 9 {
        out[i] = a[i] + b[i];
        i += 1;
    }
}

/// canonical little-endian bytes -> Montgomery form (one multiplication by R^2 mod r).
/// Any 256-bit input is accepted and reduced mod r.
pub fn from_le_bytes<O: Ops>(out: &mut Fe, b: &[u8; 32], r2: &Fe) {
    let mut l = [0u64; 4];
    let mut i = 0;
    while i < 4 {
        let mut w = [0u8; 8];
        w.copy_from_slice(&b[i * 8..i * 8 + 8]);
        l[i] = u64::from_le_bytes(w);
        i += 1;
    }
    let x: Fe = [
        l[0] & MASK,
        (l[0] >> 29) & MASK,
        ((l[0] >> 58) | (l[1] << 6)) & MASK,
        (l[1] >> 23) & MASK,
        ((l[1] >> 52) | (l[2] << 12)) & MASK,
        (l[2] >> 17) & MASK,
        ((l[2] >> 46) | (l[3] << 18)) & MASK,
        (l[3] >> 11) & MASK,
        l[3] >> 40,
    ];
    O::mul(out, &x, r2);
}

/// Montgomery form (any tight value) -> canonical little-endian bytes in [0, r).
pub fn to_le_bytes(a: &Fe) -> [u8; 32] {
    count(0, 0, 1);
    let mut o = [0u64; 9];
    // a/R mod r: reduction of the single-width value; result is in [0, r]
    fips!(Safe, o, |k, acc| if k < 9 { *acc += a[k] }, |_i| 0u64);
    let mut l = [
        o[0] | (o[1] << 29) | (o[2] << 58),
        (o[2] >> 6) | (o[3] << 23) | (o[4] << 52),
        (o[4] >> 12) | (o[5] << 17) | (o[6] << 46),
        (o[6] >> 18) | (o[7] << 11) | (o[8] << 40),
    ];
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

pub struct Tables29<'a> {
    /// constants of round 0
    pub init: &'a [Fe; 3],
    pub mds: &'a [[Fe; 3]; 3],
    /// replaces the MDS in full round 3
    pub pre: &'a [[Fe; 3]; 3],
    /// added after the linear layer of full rounds 0..3 (= next round's constants)
    pub add_first: &'a [[Fe; 3]; 4],
    /// per partial round: sparse row 0 = [m00, vh0, vh1]
    pub part_row: &'a [[Fe; 3]; RP],
    /// per partial round: [w0, w1, constant added to the new state[0]]
    pub part_w: &'a [[Fe; 3]; RP],
    /// constants of the first full round after the partial rounds, for state[1], state[2]
    pub c_after: &'a [Fe; 2],
    /// added after the linear layer of the last four full rounds except the final one
    pub add_last: &'a [[Fe; 3]; 3],
}

/// V3: optimised schedule + lazy reduction. `a`, `b` tight Montgomery values; `out` tight.
/// 426 limb-level products, 160 squarings, 430 reductions (the last round computes only row 0);
/// the harness counts them on the host and asserts these numbers.
#[inline(never)]
pub fn poseidon<O: Ops>(t: &Tables29, a: &Fe, b: &Fe, out: &mut Fe) {
    let mut s: [Fe; 3] = [t.init[0], ZERO, ZERO];
    add(&mut s[1], a, &t.init[1]);
    add(&mut s[2], b, &t.init[2]);
    let mut x: [Fe; 3] = [ZERO; 3];
    let (mut t2, mut t4) = (ZERO, ZERO);
    // first half: full rounds 0..3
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
    // partial rounds: `cur` = state[0] before the S-box; x[0] = S-box output; x[1], x[2] = state[1], state[2]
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
    // second half: the last four full rounds
    s[0] = cur;
    add(&mut s[1], &x[1], &t.c_after[0]);
    add(&mut s[2], &x[2], &t.c_after[1]);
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
            // only state[0] is the output: rows 1 and 2 of the last linear layer are dead
            O::dot3_add(out, &x, &t.mds[0], &ZERO);
        }
        r += 1;
    }
}
