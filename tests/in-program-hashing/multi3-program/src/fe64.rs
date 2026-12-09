//! V1 / V2 field arithmetic: BLS12-381 scalar field, 4 saturated 64-bit limbs, Montgomery form
//! with R = 2^256. Hand-written, safe Rust, no heap, no assembly.
//!
//! Multiplication is CIOS with the "no-carry" optimisation (valid because the top limb of the
//! modulus is below 2^63). Squaring is dedicated (10 limb products instead of 16, then a
//! Montgomery reduction). The 64x64->128 limb product is pluggable (`Wide`), because sBPF v0 has
//! no widening multiply instruction:
//!   - `U128`:    `(a as u128) * (b as u128)`, what general libraries do;
//!   - `Split32`: four 32x32->64 native multiplies, written out by hand.
//!
//! This file is also compiled on the host (included by path from the harness) so the exact same
//! source is validated against ark-ff. Operation counters exist only off-chain.
//! Compiled under `#![forbid(unsafe_code)]`.
#![forbid(unsafe_code)]

pub type Fe = [u64; 4];

/// r = 0x73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001
pub const MODULUS: Fe = [0xffff_ffff_0000_0001, 0x53bd_a402_fffe_5bfe, 0x3339_d808_09a1_d805, 0x73ed_a753_299d_7d48];
/// -r^{-1} mod 2^64
pub const INV: u64 = 0xffff_fffe_ffff_ffff;
pub const ONE_PLAIN: Fe = [1, 0, 0, 0];

pub const ROUNDS: usize = 64;
pub const HALF: usize = 4;
pub const RP: usize = 56;

#[cfg(not(target_os = "solana"))]
pub mod count {
    use std::cell::Cell;
    thread_local! {
        pub static MUL: Cell<u64> = Cell::new(0);
        pub static SQR: Cell<u64> = Cell::new(0);
    }
    pub fn reset() {
        MUL.with(|c| c.set(0));
        SQR.with(|c| c.set(0));
    }
    pub fn get() -> (u64, u64) {
        (MUL.with(|c| c.get()), SQR.with(|c| c.get()))
    }
}
#[inline(always)]
fn count_mul() {
    #[cfg(not(target_os = "solana"))]
    count::MUL.with(|c| c.set(c.get() + 1));
}
#[inline(always)]
fn count_sqr() {
    #[cfg(not(target_os = "solana"))]
    count::SQR.with(|c| c.set(c.get() + 1));
}

/// (lo, hi) of acc + a*b + carry. Never overflows 128 bits.
pub trait Wide {
    fn mac(acc: u64, a: u64, b: u64, carry: u64) -> (u64, u64);
}

pub struct U128;
impl Wide for U128 {
    #[inline(always)]
    fn mac(acc: u64, a: u64, b: u64, carry: u64) -> (u64, u64) {
        let (lo, hi) = crate::wide::mul(a, b);
        let t = (((hi as u128) << 64) | lo as u128) + (acc as u128) + (carry as u128);
        (t as u64, (t >> 64) as u64)
    }
}

pub struct Split32;
const M32: u64 = 0xffff_ffff;
impl Wide for Split32 {
    #[inline(always)]
    fn mac(acc: u64, a: u64, b: u64, carry: u64) -> (u64, u64) {
        let (a0, a1) = (a & M32, a >> 32);
        let (b0, b1) = (b & M32, b >> 32);
        let p00 = a0 * b0;
        let p01 = a0 * b1;
        let p10 = a1 * b0;
        let p11 = a1 * b1;
        // fold acc and carry into the 32-bit columns: every partial sum stays below 2^64
        let c0 = (p00 & M32) + (acc & M32) + (carry & M32);
        let c1 = (p00 >> 32) + (p01 & M32) + (p10 & M32) + (acc >> 32) + (carry >> 32) + (c0 >> 32);
        let lo = (c0 & M32) | (c1 << 32);
        let hi = p11 + (p01 >> 32) + (p10 >> 32) + (c1 >> 32);
        (lo, hi)
    }
}

#[inline(always)]
fn adc(a: u64, b: u64, carry: u64) -> (u64, u64) {
    let (s, c1) = a.overflowing_add(b);
    let (s, c2) = s.overflowing_add(carry);
    (s, (c1 as u64) + (c2 as u64))
}
#[inline(always)]
fn sbb(a: u64, b: u64, borrow: u64) -> (u64, u64) {
    let (d, b1) = a.overflowing_sub(b);
    let (d, b2) = d.overflowing_sub(borrow);
    (d, (b1 as u64) + (b2 as u64))
}

/// t in [0, 2r) -> [0, r)
#[inline(always)]
fn reduce_once(t: &mut Fe) {
    let ge = if t[3] != MODULUS[3] {
        t[3] > MODULUS[3]
    } else if t[2] != MODULUS[2] {
        t[2] > MODULUS[2]
    } else if t[1] != MODULUS[1] {
        t[1] > MODULUS[1]
    } else {
        t[0] >= MODULUS[0]
    };
    if ge {
        let (d0, b) = sbb(t[0], MODULUS[0], 0);
        let (d1, b) = sbb(t[1], MODULUS[1], b);
        let (d2, b) = sbb(t[2], MODULUS[2], b);
        let (d3, _) = sbb(t[3], MODULUS[3], b);
        *t = [d0, d1, d2, d3];
    }
}

/// CIOS, no-carry variant. `a` must be below r; `b` may be any 256-bit value.
#[inline(always)]
fn mul_impl<W: Wide>(out: &mut Fe, a: &Fe, b: &Fe) {
    let mut t = [0u64; 4];
    let mut i = 0;
    while i < 4 {
        let bi = b[i];
        let (lo, mut c1) = W::mac(t[0], a[0], bi, 0);
        let m = lo.wrapping_mul(INV);
        let (_, mut c2) = W::mac(lo, m, MODULUS[0], 0);
        let mut j = 1;
        while j < 4 {
            let (lo, c) = W::mac(t[j], a[j], bi, c1);
            c1 = c;
            let (lo, c) = W::mac(lo, m, MODULUS[j], c2);
            c2 = c;
            t[j - 1] = lo;
            j += 1;
        }
        t[3] = c1 + c2;
        i += 1;
    }
    reduce_once(&mut t);
    *out = t;
}

/// Dedicated squaring: 6 cross products, doubled, plus 4 squares, then Montgomery reduction.
#[inline(always)]
fn sqr_impl<W: Wide>(out: &mut Fe, a: &Fe) {
    let (r1, c) = W::mac(0, a[0], a[1], 0);
    let (r2, c) = W::mac(0, a[0], a[2], c);
    let (r3, r4) = W::mac(0, a[0], a[3], c);
    let (r3, c) = W::mac(r3, a[1], a[2], 0);
    let (r4, r5) = W::mac(r4, a[1], a[3], c);
    let (r5, r6) = W::mac(r5, a[2], a[3], 0);
    let r7 = r6 >> 63;
    let r6 = (r6 << 1) | (r5 >> 63);
    let r5 = (r5 << 1) | (r4 >> 63);
    let r4 = (r4 << 1) | (r3 >> 63);
    let r3 = (r3 << 1) | (r2 >> 63);
    let r2 = (r2 << 1) | (r1 >> 63);
    let r1 = r1 << 1;
    let (r0, c) = W::mac(0, a[0], a[0], 0);
    let (r1, c) = adc(r1, 0, c);
    let (r2, c) = W::mac(r2, a[1], a[1], c);
    let (r3, c) = adc(r3, 0, c);
    let (r4, c) = W::mac(r4, a[2], a[2], c);
    let (r5, c) = adc(r5, 0, c);
    let (r6, c) = W::mac(r6, a[3], a[3], c);
    let (r7, _) = adc(r7, 0, c);
    // Montgomery reduction of the 8-limb value
    let k = r0.wrapping_mul(INV);
    let (_, c) = W::mac(r0, k, MODULUS[0], 0);
    let (r1, c) = W::mac(r1, k, MODULUS[1], c);
    let (r2, c) = W::mac(r2, k, MODULUS[2], c);
    let (r3, c) = W::mac(r3, k, MODULUS[3], c);
    let (r4, c2) = adc(r4, 0, c);
    let k = r1.wrapping_mul(INV);
    let (_, c) = W::mac(r1, k, MODULUS[0], 0);
    let (r2, c) = W::mac(r2, k, MODULUS[1], c);
    let (r3, c) = W::mac(r3, k, MODULUS[2], c);
    let (r4, c) = W::mac(r4, k, MODULUS[3], c);
    let (r5, c2) = adc(r5, c2, c);
    let k = r2.wrapping_mul(INV);
    let (_, c) = W::mac(r2, k, MODULUS[0], 0);
    let (r3, c) = W::mac(r3, k, MODULUS[1], c);
    let (r4, c) = W::mac(r4, k, MODULUS[2], c);
    let (r5, c) = W::mac(r5, k, MODULUS[3], c);
    let (r6, c2) = adc(r6, c2, c);
    let k = r3.wrapping_mul(INV);
    let (_, c) = W::mac(r3, k, MODULUS[0], 0);
    let (r4, c) = W::mac(r4, k, MODULUS[1], c);
    let (r5, c) = W::mac(r5, k, MODULUS[2], c);
    let (r6, c) = W::mac(r6, k, MODULUS[3], c);
    let (r7, _) = adc(r7, c2, c);
    let mut t = [r4, r5, r6, r7];
    reduce_once(&mut t);
    *out = t;
}

/// a += b (mod r); both below r.
#[inline(never)]
pub fn add_assign(a: &mut Fe, b: &Fe) {
    let (s0, c) = adc(a[0], b[0], 0);
    let (s1, c) = adc(a[1], b[1], c);
    let (s2, c) = adc(a[2], b[2], c);
    let (s3, _) = adc(a[3], b[3], c);
    let mut t = [s0, s1, s2, s3];
    reduce_once(&mut t);
    *a = t;
}

/// One concrete field implementation (out-of-line multiply and square).
pub trait Field64 {
    fn mul(out: &mut Fe, a: &Fe, b: &Fe);
    fn sqr(out: &mut Fe, a: &Fe);
}

#[inline(never)]
pub fn mul_u128(out: &mut Fe, a: &Fe, b: &Fe) {
    count_mul();
    mul_impl::<U128>(out, a, b)
}
#[inline(never)]
pub fn sqr_u128(out: &mut Fe, a: &Fe) {
    count_sqr();
    sqr_impl::<U128>(out, a)
}
#[inline(never)]
pub fn mul_split(out: &mut Fe, a: &Fe, b: &Fe) {
    count_mul();
    mul_impl::<Split32>(out, a, b)
}
#[inline(never)]
pub fn sqr_split(out: &mut Fe, a: &Fe) {
    count_sqr();
    sqr_impl::<Split32>(out, a)
}

pub struct FU128;
impl Field64 for FU128 {
    #[inline(always)]
    fn mul(out: &mut Fe, a: &Fe, b: &Fe) {
        mul_u128(out, a, b)
    }
    #[inline(always)]
    fn sqr(out: &mut Fe, a: &Fe) {
        sqr_u128(out, a)
    }
}
pub struct FSplit;
impl Field64 for FSplit {
    #[inline(always)]
    fn mul(out: &mut Fe, a: &Fe, b: &Fe) {
        mul_split(out, a, b)
    }
    #[inline(always)]
    fn sqr(out: &mut Fe, a: &Fe) {
        sqr_split(out, a)
    }
}

/// canonical little-endian bytes -> Montgomery form (one multiplication by R^2)
pub fn from_le_bytes<F: Field64>(out: &mut Fe, b: &[u8; 32], r2: &Fe) {
    let mut x = [0u64; 4];
    let mut i = 0;
    while i < 4 {
        let mut w = [0u8; 8];
        w.copy_from_slice(&b[i * 8..i * 8 + 8]);
        x[i] = u64::from_le_bytes(w);
        i += 1;
    }
    F::mul(out, r2, &x);
}
/// Montgomery form -> canonical little-endian bytes (one multiplication by 1)
pub fn to_le_bytes<F: Field64>(a: &Fe) -> [u8; 32] {
    let mut x = [0u64; 4];
    F::mul(&mut x, a, &ONE_PLAIN);
    let mut o = [0u8; 32];
    let mut i = 0;
    while i < 4 {
        o[i * 8..i * 8 + 8].copy_from_slice(&x[i].to_le_bytes());
        i += 1;
    }
    o
}

/// x <- x^5, using two scratch elements
#[inline(always)]
fn sbox<F: Field64>(x: &mut Fe, t2: &mut Fe, t4: &mut Fe) {
    F::sqr(t2, x);
    F::sqr(t4, t2);
    F::mul(t2, t4, x);
    *x = *t2;
}

/// n = M * s with a dense 3x3 matrix: 9 multiplications, 6 modular additions.
#[inline(always)]
fn mat_apply<F: Field64>(m: &[Fe; 9], s: &[Fe; 3], n: &mut [Fe; 3], u: &mut Fe) {
    let mut i = 0;
    while i < 3 {
        F::mul(&mut n[i], &m[i * 3], &s[0]);
        F::mul(u, &m[i * 3 + 1], &s[1]);
        add_assign(&mut n[i], u);
        F::mul(u, &m[i * 3 + 2], &s[2]);
        add_assign(&mut n[i], u);
        i += 1;
    }
}

/// V1: dense schedule, the textbook permutation. 656 multiplications + 160 squarings.
#[inline(never)]
pub fn poseidon_dense<F: Field64>(rc: &[Fe; ROUNDS * 3], mds: &[Fe; 9], a: &Fe, b: &Fe, out: &mut Fe) {
    let mut s = [[0u64; 4], *a, *b];
    let mut n = [[0u64; 4]; 3];
    let (mut t2, mut t4) = ([0u64; 4], [0u64; 4]);
    let mut r = 0;
    while r < ROUNDS {
        add_assign(&mut s[0], &rc[r * 3]);
        add_assign(&mut s[1], &rc[r * 3 + 1]);
        add_assign(&mut s[2], &rc[r * 3 + 2]);
        let full = r < HALF || r >= HALF + RP;
        sbox::<F>(&mut s[0], &mut t2, &mut t4);
        if full {
            sbox::<F>(&mut s[1], &mut t2, &mut t4);
            sbox::<F>(&mut s[2], &mut t2, &mut t4);
        }
        mat_apply::<F>(mds, &s, &mut n, &mut t2);
        s = n;
        r += 1;
    }
    *out = s[0];
}

pub struct Tables64<'a> {
    pub first: &'a [Fe; 12],
    pub mds: &'a [Fe; 9],
    pub pre: &'a [Fe; 9],
    /// per partial round: [k, m00, vh0, vh1, w0, w1]
    pub part: &'a [[Fe; 6]; RP],
    pub last: &'a [Fe; 12],
}

/// V2: optimised schedule (sparse partial rounds). 432 multiplications + 160 squarings.
#[inline(never)]
pub fn poseidon_sparse<F: Field64>(t: &Tables64, a: &Fe, b: &Fe, out: &mut Fe) {
    let mut s = [[0u64; 4], *a, *b];
    let mut n = [[0u64; 4]; 3];
    let (mut t2, mut t4) = ([0u64; 4], [0u64; 4]);
    let mut r = 0;
    while r < HALF {
        let mut i = 0;
        while i < 3 {
            add_assign(&mut s[i], &t.first[r * 3 + i]);
            sbox::<F>(&mut s[i], &mut t2, &mut t4);
            i += 1;
        }
        mat_apply::<F>(if r == HALF - 1 { t.pre } else { t.mds }, &s, &mut n, &mut t2);
        s = n;
        r += 1;
    }
    let mut p = 0;
    while p < RP {
        let c = &t.part[p];
        add_assign(&mut s[0], &c[0]);
        sbox::<F>(&mut s[0], &mut t2, &mut t4);
        // row 0: m00*x + vh0*s1 + vh1*s2
        F::mul(&mut n[0], &c[1], &s[0]);
        F::mul(&mut t2, &c[2], &s[1]);
        add_assign(&mut n[0], &t2);
        F::mul(&mut t2, &c[3], &s[2]);
        add_assign(&mut n[0], &t2);
        // rows 1, 2: s_i + w_i*x
        F::mul(&mut t2, &c[4], &s[0]);
        add_assign(&mut s[1], &t2);
        F::mul(&mut t2, &c[5], &s[0]);
        add_assign(&mut s[2], &t2);
        s[0] = n[0];
        p += 1;
    }
    let mut r = 0;
    while r < HALF {
        let mut i = 0;
        while i < 3 {
            add_assign(&mut s[i], &t.last[r * 3 + i]);
            sbox::<F>(&mut s[i], &mut t2, &mut t4);
            i += 1;
        }
        mat_apply::<F>(t.mds, &s, &mut n, &mut t2);
        s = n;
        r += 1;
    }
    *out = s[0];
}
