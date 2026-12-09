//! The hash for the wide prototype of the first draft of pull request 714 (branch full-isa, 30
//! registers), whose `madd52lo` and `madd52hi` add the low or high 52 bits of eight 52 x 52-bit
//! products. That draft was replaced on 2026-12-02 by the 36 operations of `now.rs`.
//!
//! An element is six digits of 50 bits, stored doubled (each below 2^52, as the multiply needs). For
//! 2a * 2b, the low 52 bits are 4 times (a*b mod 2^50) and the high 52 bits are a*b / 2^50, so each
//! product splits into the two halves of radix 2^50, the low one in units of 1/4.
//! Elements are kept in Montgomery form (times R = 2^50 mod r); one step of Montgomery's reduction
//! follows each sum of products.
use crate::asm::*;
use crate::field::*;
use num_bigint::BigUint;
use num_traits::{One, ToPrimitive, Zero};

const WINDOW: i64 = 65536;
const M50: u64 = (1 << 50) - 1;
const LANE_MAX: u128 = 1 << 63;

fn limbs50(v: &BigUint) -> [u64; 6] {
    let mut v = v.clone();
    let mut out = [0u64; 6];
    for l in out.iter_mut() {
        *l = (&v & BigUint::from(M50)).to_u64().unwrap();
        v >>= 50;
    }
    assert!(v.is_zero());
    out
}
/// 2 * limbs, lanes 6 and 7 zero
fn doubled(v: &BigUint) -> Lanes {
    let l = limbs50(v);
    std::array::from_fn(|j| if j < 6 { 2 * l[j] } else { 0 })
}

#[derive(Clone)]
struct Win {
    base: i64,
    next: i64,
    s: i64,
    fdig: i64,
    krow: [i64; 6],
    tx: i64,
    t: [i64; 3],
    u: [i64; 4],
}

/// A value in W form: its lanes are below `lanes`, and the number it stands for is below `value`.
#[derive(Clone)]
struct Wb {
    lanes: [u128; 8],
    value: BigUint,
}

pub struct Gen<'a> {
    f: &'a Field,
    a: Asm,
    wins: Vec<Win>,
    w: usize,
    zero: V,
    m50: V,
    m50t: V,
    m6: V,
    np: V,
    r2: V,
    /// the fold rows, in registers (30 registers) or loaded each time (16 registers)
    k: Vec<V>,
    rmont: BigUint,
    /// bound on every element in D form
    dmax: BigUint,
    pub sbox_cu: usize,
}

pub struct Program {
    pub code: Vec<u64>,
    pub mem: Vec<u8>,
    pub in1: usize,
    pub in2: usize,
    pub report: String,
}

impl<'a> Gen<'a> {
    fn win(&self) -> &Win {
        &self.wins[self.w]
    }
    fn data(&mut self, l: &Lanes) -> i64 {
        let w = &mut self.wins[self.w];
        let at = w.next;
        w.next += 64;
        assert!(w.next <= w.base + WINDOW, "window {} is full", self.w);
        self.a.poke(at, l);
        at
    }
    fn new_win(a: &mut Asm, index: i64, krows: &[Lanes]) -> Win {
        let base = index * WINDOW;
        a.mem.resize((base + WINDOW + 64) as usize, 0);
        let mut next = base;
        let mut take = |n: i64| {
            let at = next;
            next += n;
            at
        };
        let s = take(80);
        let fdig = take(128);
        let krow: [i64; 6] = std::array::from_fn(|_| take(64));
        let mut rec = || take(64 + 48 + 64) + 64;
        let tx = rec();
        let t = std::array::from_fn(|_| rec());
        let u = std::array::from_fn(|_| rec());
        for (at, l) in krow.iter().zip(krows) {
            a.poke(*at, l);
        }
        Win { base, next, s, fdig, krow, tx, t, u }
    }
    fn mask_shri(&mut self, out: &V, a: &V, n: u8) {
        // mask mode 2 (zero) with the mask r2 = 1: only lane 0
        let imm = (SHRI as u32) << 24 | (n as u32) << 16 | (out.0 as u32) << 10 | (a.0 as u32) << 5;
        self.a.code.push(CALL_IMM as u64 | (2 << 8) | 2 << 12 | (imm as u64) << 32);
    }
    fn madd(&mut self, op: u8, acc: &V, x: &V, y: &V) {
        self.a.op3(op, acc, x, y);
    }
    /// L/4 + H shifted up one lane, into L; frees H
    fn combine(&mut self, l: &V, h: V) {
        self.a.op2i(SHRI, 2, l, l);
        self.a.op3i(ALIGN_Q, 7, &h, &h, &self.zero);
        self.a.op3(ADD, l, l, &h);
        self.a.free(h);
    }
    /// One step of Montgomery's reduction: W -> (W + q r) / 2^50, with W_0 + q r_0 = 0 mod 2^50.
    fn redc(&mut self, w: &V, b: &Wb) -> Wb {
        let s = &mut self.a;
        let q = s.alloc();
        s.op3(MULLO, &q, w, &self.np);
        s.op3(AND, &q, &q, &self.m50);
        s.op3(PERMQ, &q, &self.zero, &q);
        s.op3(ADD, &q, &q, &q);
        let l = s.zero();
        s.op3(MADD52LO, &l, &q, &self.r2);
        s.op2i(SHRI, 2, &l, &l);
        s.op3(ADD, w, w, &l);
        s.free(l);
        let c = self.a.alloc();
        self.mask_shri(&c, w, 50);
        let s = &mut self.a;
        s.op3i(ALIGN_Q, 1, w, &self.zero, w);
        s.op3(ADD, w, w, &c);
        s.free(c);
        s.op3(MADD52HI, w, &q, &self.r2);
        s.free(q);
        // r has six limbs, so q * r adds to lanes 0 to 5 only (and its high halves to lanes 1 to 6)
        let lanes: [u128; 8] = std::array::from_fn(|j| match j {
            0 => b.lanes[1] + (1 << 50) + ((b.lanes[0] + (1 << 50)) >> 50) + (1 << 50),
            1..=4 => b.lanes[j + 1] + (1 << 50) + (1 << 50),
            5 => b.lanes[6] + (1 << 50),
            6 => b.lanes[7],
            _ => 0,
        });
        let value = (&b.value + &self.f.r * BigUint::from(M50)) >> 50;
        for l in lanes {
            assert!(l < LANE_MAX);
        }
        for l in b.lanes {
            assert!(l + (1 << 52) < LANE_MAX);
        }
        Wb { lanes, value }
    }
    /// W form -> doubled digits at `at`
    fn normalize(&mut self, w: V, b: &Wb, at: i64) {
        // all lanes are sums of nonnegative terms, so lane 5 is at most value / 2^250
        let top = (&b.value >> 250u32).to_u128().unwrap() + (b.lanes[4] >> 50) + 1;
        assert!(top < 1 << 51, "the top digit is too large: {top}");
        assert!(b.value <= self.dmax, "the value is above the bound of the D form");
        for j in 6..8 {
            assert!(b.lanes[j] == 0 || j == 6 && b.value < BigUint::one() << 300);
        }
        let s = &mut self.a;
        let t = s.alloc();
        s.op2i(SHRI, 50, &t, &w);
        s.op3(AND, &w, &w, &self.m50t);
        s.op3i(ALIGN_Q, 7, &t, &t, &self.zero);
        s.op3(ADD, &w, &w, &t);
        s.free(t);
        s.op3(ADD, &w, &w, &w);
        s.st(at, &w);
        s.free(w);
    }

    /// a * b for two elements in D form -> W form before the reduction
    fn mul(&mut self, a: i64, b: i64) -> (V, Wb) {
        let fd = self.win().fdig;
        let s = &mut self.a;
        let (l1, h1, l2, h2) = (s.zero(), s.zero(), s.zero(), s.zero());
        for i in 0..6i64 {
            let d = s.ldbc(a + 8 * i);
            let t = s.ld(b - 8 * i);
            s.op3(MADD52LO, &l1, &d, &t);
            s.op3(MADD52HI, &h1, &d, &t);
            s.free(t);
            if i >= 3 {
                let t = s.ld(b + 8 * (8 - i));
                s.op3(MADD52LO, &l2, &d, &t);
                s.op3(MADD52HI, &h2, &d, &t);
                s.free(t);
            }
            s.free(d);
        }
        // positions 0 to 7 in l1, 8 to 15 in l2
        s.op2i(SHRI, 2, &l1, &l1);
        s.op2i(SHRI, 2, &l2, &l2);
        s.op3i(ALIGN_Q, 7, &h2, &h2, &h1);
        s.op3(ADD, &l2, &l2, &h2);
        s.op3i(ALIGN_Q, 7, &h1, &h1, &self.zero);
        s.op3(ADD, &l1, &l1, &h1);
        // carry once, so that positions 6 to 11 are digits
        s.op2i(SHRI, 50, &h1, &l1);
        s.op2i(SHRI, 50, &h2, &l2);
        s.op3(AND, &l1, &l1, &self.m50);
        s.op3(AND, &l2, &l2, &self.m50);
        s.op3i(ALIGN_Q, 7, &h2, &h2, &h1);
        s.op3(ADD, &l2, &l2, &h2);
        s.op3i(ALIGN_Q, 7, &h1, &h1, &self.zero);
        s.op3(ADD, &l1, &l1, &h1);
        s.op3(ADD, &h1, &l1, &l1);
        s.st(fd, &h1);
        s.op3(ADD, &l2, &l2, &l2);
        s.st(fd + 64, &l2);
        s.free(l2);
        s.free(h2);
        s.op3(AND, &l1, &l1, &self.m6);
        // fold positions 6 to 11 with 2^(50p) mod r
        let h = h1;
        let lo = s.zero();
        s.op3(AND, &h, &h, &self.zero);
        for p in 6..12i64 {
            let d = s.ldbc(fd + 8 * p);
            if self.k.is_empty() {
                let t = s.ld(self.wins[self.w].krow[(p - 6) as usize]);
                s.op3(MADD52LO, &lo, &d, &t);
                s.op3(MADD52HI, &h, &d, &t);
                s.free(t);
            } else {
                s.op3(MADD52LO, &lo, &d, &self.k[(p - 6) as usize]);
                s.op3(MADD52HI, &h, &d, &self.k[(p - 6) as usize]);
            }
            s.free(d);
        }
        s.op2i(SHRI, 2, &lo, &lo);
        s.op3(ADD, &l1, &l1, &lo);
        s.free(lo);
        s.op3i(ALIGN_Q, 7, &h, &h, &self.zero);
        s.op3(ADD, &l1, &l1, &h);
        s.free(h);
        // bounds: digits below 2^51 (doubled below 2^52)
        let d2 = (1u128 << 52) - 1;
        let lo_l = 6 * d2 / 4 + 6 * d2;
        assert!(lo_l < 1 << 56);
        let carried = (1u128 << 50) - 1 + (lo_l >> 50);
        assert!(2 * carried < 1 << 52);
        let lanes: [u128; 8] = std::array::from_fn(|j| if j < 6 { carried + 6 * d2 / 4 + 6 * d2 } else if j == 6 { 6 * d2 } else { 0 });
        let low = (0..6u32).fold(BigUint::zero(), |acc, j| acc + (BigUint::from(carried) << (50 * j)));
        let value = low + &self.f.r * BigUint::from(6u64 << 51);
        (l1, Wb { lanes, value })
    }

    fn fifth(&mut self, x: i64) -> (V, Wb) {
        let before = self.a.code.len();
        let tx = self.win().tx;
        let (w, b) = self.mul(x, x);
        let b = self.redc(&w, &b);
        self.normalize(w, &b, tx);
        let (w, b) = self.mul(tx, tx);
        let b = self.redc(&w, &b);
        self.normalize(w, &b, tx);
        let r = self.mul(tx, x);
        self.sbox_cu += self.a.code.len() - before;
        r
    }
    fn fifth_to(&mut self, x: i64, to: i64) {
        let (w, b) = self.fifth(x);
        let b = self.redc(&w, &b);
        self.normalize(w, &b, to);
    }
    /// outputs: y (unreduced) + rows + k, then reduction and normal form
    fn linear(&mut self, outs: &[Out], vars: &[i64], y: Option<(V, Wb)>, dests: &[i64]) {
        let f = self.f;
        let mut rows = vec![];
        for (v, _) in vars.iter().enumerate() {
            for i in 0..6u64 {
                for o in outs {
                    let c = f.mul(&f.mul(&o.coef[v], &f.pow2(50 * i)), &self.rmont);
                    rows.push(self.data(&doubled(&c)));
                }
            }
        }
        let consts: Vec<i64> = outs
            .iter()
            .map(|o| {
                let k = f.mul(&f.mul(&o.k, &self.rmont), &self.rmont);
                self.data(&std::array::from_fn(|j| if j < 6 { limbs50(&k)[j] } else { 0 }))
            })
            .collect();
        let mut rows = rows.into_iter();
        let acc: Vec<(V, V)> = outs.iter().map(|_| (self.a.zero(), self.a.zero())).collect();
        for at in vars {
            for i in 0..6i64 {
                let d = self.a.ldbc(at + 8 * i);
                for (l, h) in &acc {
                    let t = self.a.ld(rows.next().unwrap());
                    self.madd(MADD52LO, l, &d, &t);
                    self.madd(MADD52HI, h, &d, &t);
                    self.a.free(t);
                }
                self.a.free(d);
            }
        }
        let n = 6 * vars.len() as u128;
        let d2 = (1u128 << 52) - 1;
        let mut out = vec![];
        for ((l, h), (o, c)) in acc.into_iter().zip(outs.iter().zip(consts)) {
            self.combine(&l, h);
            let t = self.a.ld(c);
            self.a.op3(ADD, &l, &l, &t);
            self.a.free(t);
            let mut b = Wb {
                lanes: std::array::from_fn(|j| if j < 7 { n * d2 / 4 + n * d2 + (1 << 50) } else { 0 }),
                value: &self.f.r * BigUint::from((n as u64) * (1u64 << 51) + 1),
            };
            if let (true, Some((y, yb))) = (o.y, &y) {
                self.a.op3(ADD, &l, &l, y);
                for j in 0..8 {
                    b.lanes[j] += yb.lanes[j];
                }
                b.value += &yb.value;
            }
            out.push((l, b));
        }
        if let Some((y, _)) = y {
            self.a.free(y);
        }
        for ((l, b), d) in out.into_iter().zip(dests) {
            let b = self.redc(&l, &b);
            self.normalize(l, &b, *d);
        }
    }
    fn switch(&mut self, to: usize, from_to: &[(i64, i64)]) {
        let regs: Vec<V> = from_to.iter().map(|(from, _)| self.a.ld(*from)).collect();
        self.w = to;
        let r1 = self.win().base + WINDOW / 2;
        self.a.point(r1);
        for (v, (_, dst)) in regs.into_iter().zip(from_to) {
            self.a.st(*dst, &v);
            self.a.free(v);
        }
    }
}

pub fn generate(f: &Field, sch: &Schedule, registers: u8) -> Program {
    const PARTIAL_WINDOWS: usize = 2;
    let mut a = Asm::new(registers, WINDOW / 2);
    let krows: Vec<Lanes> = (6..12u64).map(|p| doubled(&f.pow2(50 * p))).collect();
    let wins: Vec<Win> = (0..=PARTIAL_WINDOWS as i64).map(|i| Gen::new_win(&mut a, i, &krows)).collect();
    let mut slot = 0i64;
    let mut pin = |a: &mut Asm, l: Lanes| -> V {
        slot += 1;
        let at = WINDOW - 64 * slot;
        a.poke(at, &l);
        a.ld(at)
    };
    let zero = pin(&mut a, [0; 8]);
    let m50 = pin(&mut a, [M50; 8]);
    let m50t = pin(&mut a, std::array::from_fn(|j| if j < 5 { M50 } else { u64::MAX }));
    let m6 = pin(&mut a, std::array::from_fn(|j| if j < 6 { u64::MAX } else { 0 }));
    let r = f.r.clone();
    let two50 = BigUint::one() << 50u32;
    let rinv = r.modpow(&(&two50 / 2u32 - 1u32), &two50); // r^-1 mod 2^50 by Euler (phi = 2^49)
    assert_eq!((&r * &rinv) % &two50, BigUint::one());
    let np = pin(&mut a, [((&two50 - rinv) % &two50).to_u64().unwrap(); 8]);
    let r2 = pin(&mut a, doubled(&r));
    let k: Vec<V> = if registers >= 30 { krows.iter().map(|l| pin(&mut a, *l)).collect() } else { vec![] };
    let mut prologue = std::mem::take(&mut a.code);
    let rmont = f.pow2(50);
    let dmax = BigUint::one() << 261u32;
    let mut g = Gen { f, a, wins, w: 0, zero, m50, m50t, m6, np, r2, k, rmont, dmax, sbox_cu: 0 };
    let sibling = {
        let w = &mut g.wins[0];
        let at = w.next + 64;
        w.next += 176;
        at
    };
    let w0 = g.wins[0].clone();
    let in1 = w0.t[1];
    g.fifth_to(sibling, w0.u[0]);
    let y = g.fifth(in1);
    g.linear(&sch.first, &[w0.u[0]], Some(y), &w0.t);
    for (n, o) in sch.head.iter().enumerate() {
        g.fifth_to(w0.t[1], w0.u[0]);
        g.fifth_to(w0.t[2], w0.u[1]);
        let y = g.fifth(w0.t[0]);
        let dests = if n == 2 { [w0.t[0], w0.u[2], w0.u[3]] } else { w0.t };
        g.linear(o, &[w0.u[0], w0.u[1]], Some(y), &dests);
    }
    let per_window = sch.partial.len().div_ceil(PARTIAL_WINDOWS);
    let (mut z0, mut z1, mut spare) = (2usize, 3usize, 0usize);
    for (n, o) in sch.partial.iter().enumerate() {
        if n % per_window == 0 {
            let (from, to) = (g.win().clone(), n / per_window + 1);
            let dst = g.wins[to].clone();
            g.switch(to, &[(from.t[0], dst.t[0]), (from.u[z0], dst.u[z0]), (from.u[z1], dst.u[z1])]);
        }
        let w = g.win().clone();
        let y = g.fifth(w.t[0]);
        g.linear(o, &[w.u[z0], w.u[z1]], Some(y), &[w.t[0], w.u[spare]]);
        (z0, z1, spare) = (z1, spare, z0);
    }
    let w = g.win().clone();
    let y = g.fifth(w.t[0]);
    g.linear(&sch.last_partial, &[w.u[z0], w.u[z1]], Some(y), &w.t);
    g.switch(0, &[(w.t[0], w0.t[0]), (w.t[1], w0.t[1]), (w.t[2], w0.t[2])]);
    for o in &sch.tail {
        g.fifth_to(w0.t[1], w0.u[0]);
        g.fifth_to(w0.t[2], w0.u[1]);
        let y = g.fifth(w0.t[0]);
        g.linear(o, &[w0.u[0], w0.u[1]], Some(y), &w0.t);
    }
    for j in 0..3 {
        g.fifth_to(w0.t[j], w0.u[j]);
    }
    g.linear(std::slice::from_ref(&sch.end), &[w0.u[0], w0.u[1], w0.u[2]], None, &[in1]);
    g.a.code.push(insn(EXIT, 0, 0, 0, 0));
    assert!(g.wins[0].next <= WINDOW - 64 * slot);
    let hash_len = g.a.code.len();
    let mut code = std::mem::take(&mut prologue);
    code.push(insn(MOV64_REG, 6, 2, 0, 0));
    code.push(insn(MOV64_IMM, 2, 0, 0, 1));
    let call = code.len();
    code.push(insn(CALL_IMM, 0, 1, 0, 4));
    code.push(insn(ADD64_IMM, 6, 0, 0, -1));
    code.push(insn(JNE_IMM, 6, 0, (call as i64 - (code.len() as i64 + 1)) as i16, 0));
    code.push(insn(MOV64_IMM, 0, 0, 0, 0));
    code.push(insn(EXIT, 0, 0, 0, 0));
    code.extend_from_slice(&g.a.code);
    let data: i64 = g.wins.iter().map(|w| w.next - w.base).sum();
    let report = format!(
        "instructions of one hash {hash_len}, of which the 79 fifth powers {}; data {} bytes; fewest free registers {}",
        g.sbox_cu, data, g.a.least_free
    );
    Program { code, mem: g.a.mem, in1: in1 as usize, in2: sibling as usize, report }
}

/// x in Montgomery form, six doubled digits
pub fn write(mem: &mut [u8], at: usize, x: &F, f: &Field) {
    let m = f.mul(x, &f.pow2(50));
    for (i, d) in doubled(&m).iter().take(6).enumerate() {
        mem[at + 8 * i..at + 8 * i + 8].copy_from_slice(&d.to_le_bytes());
    }
}
pub fn read(mem: &[u8], at: usize, f: &Field) -> F {
    let v = (0..6).rev().fold(F::zero(), |acc, i| (acc << 50) + u64::from_le_bytes(mem[at + 8 * i..at + 8 * i + 8].try_into().unwrap()) / 2);
    f.mul(&(v % &f.r), &f.inv(&f.pow2(50)))
}
