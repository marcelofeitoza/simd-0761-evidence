//! The hash for the 36 operations that pull request 714 proposes since 2026-12-02. Its only wide
//! multiply is `mullo.q`, the low 64 bits of eight 64-bit products.
//!
//! Two forms of a field element:
//! - D: nine digits of 29 bits, in memory. The digits are multiplied one at a time (`ldbc.q`).
//! - W: eight lanes of 64 bits, where lane k has the weight 2^(32k) and may be far larger than 32 bits.
//!
//! A product of a digit and a 32-bit constant fits a lane with room to add, so `c * x` for a constant c is
//! the sum over i of `digit_i * (c * 2^(29i) mod r)`, nine rows of load, load, multiply, add. A product of
//! two elements is a product of digits, whose upper half is then folded by the same kind of rows.
use crate::asm::*;
use crate::field::*;
use num_bigint::BigInt;
use num_traits::{One, ToPrimitive, Zero};

const WINDOW: i64 = 65536;
/// bit of lane k at which digit k+1 starts: 29(k+1) - 32k
const O: [u32; 8] = [29, 26, 23, 20, 17, 14, 11, 8];
/// what is subtracted from digit i, by way of the constants, to centre it around zero
const CENTER: [u64; 9] = [1 << 28, 1 << 28, 1 << 28, 1 << 28, 1 << 28, 1 << 28, 1 << 28, 1 << 28, 1 << 26];
/// shift of lane 7 before the quotient is estimated
const A: u8 = 34;

type Iv = [(i128, i128); 8];

fn digit_max(i: usize) -> u64 {
    match i {
        0 => (1 << 29) - 1,
        8 => 1 << 27,
        _ => (1u64 << 29) - 1 + ((1u64 << 33) >> O[i - 1]),
    }
}
fn lanes32(v: &BigInt) -> [i64; 8] {
    let mut v = v.clone();
    let base = BigInt::one() << 32;
    let half = BigInt::one() << 31;
    let mut out = [0i64; 8];
    for l in out.iter_mut().take(7) {
        let mut d: BigInt = ((&v % &base) + &base) % &base;
        if d >= half {
            d -= &base;
        }
        *l = d.to_i64().unwrap();
        v = (v - d) >> 32;
    }
    out[7] = v.to_i64().expect("top lane");
    out
}
fn u(l: &[i64; 8]) -> Lanes {
    l.map(|x| x as u64)
}
fn int(f: &F) -> BigInt {
    BigInt::from(f.clone())
}

/// one copy of everything that a piece of code needs within reach of r1
#[derive(Clone)]
struct Win {
    base: i64,
    next: i64,
    k: [i64; 9],
    low: i64,
    bias: i64,
    s: i64,
    c: i64,
    x: i64,
    pm: i64,
    ltmp: i64,
    tx: i64,
    t: [i64; 3],
    u: [i64; 4],
}

pub struct Gen<'a> {
    f: &'a Field,
    a: Asm,
    wins: Vec<Win>,
    w: usize,
    // constants that stay in registers
    m29: V,
    m29t: V,
    m32t: V,
    rot: V,
    m35: V,
    mu: V,
    idx7: V,
    rv: V,
    sh: V,
    bias: [i128; 8],
    rl: [i64; 8],
    krows: Vec<[i64; 8]>,
    fold_iv: Iv,
    /// the largest share of the 64-bit lane that any value can take, over the whole program
    pub worst: f64,
    sbox_cu: usize,
    reduce_y: bool,
}

pub struct Program {
    pub code: Vec<u64>,
    pub mem: Vec<u8>,
    /// addresses of the digits of input 1 (and of the result) and of input 2
    pub in1: usize,
    pub in2: usize,
    pub report: String,
}

enum Dest {
    /// digits next to each other with zeros around, for a product of two elements
    T(i64),
    /// digits for products with constants
    U(i64),
}

impl<'a> Gen<'a> {
    fn win(&self) -> &Win {
        &self.wins[self.w]
    }
    /// 64 bytes of constants in the current window
    fn data(&mut self, l: &Lanes) -> i64 {
        let w = &mut self.wins[self.w];
        let at = w.next;
        w.next += 64;
        assert!(w.next <= w.base + WINDOW, "window {} is full", self.w);
        self.a.poke(at, l);
        at
    }
    fn new_win(a: &mut Asm, index: i64, krows: &[[i64; 8]], bias: &Lanes) -> Win {
        let base = index * WINDOW;
        a.mem.resize((base + WINDOW + 64) as usize, 0);
        let mut next = base;
        let mut take = |n: i64| {
            let at = next;
            next += n;
            at
        };
        let k = std::array::from_fn(|_| take(64));
        let low = take(64);
        let bias_at = take(64);
        let s = take(72);
        let c = take(144);
        let x = take(72);
        let pm = take(64);
        let ltmp = take(72);
        let mut rec = || take(64 + 72 + 64) + 64;
        let tx = rec();
        let t = std::array::from_fn(|_| rec());
        let uu = std::array::from_fn(|_| take(136));
        for (at, row) in k.iter().zip(krows) {
            a.poke(*at, &u(row));
        }
        a.poke(low, &[(1 << 29) - 1, 0, 0, 0, 0, 0, 0, 0]);
        a.poke(bias_at, bias);
        Win { base, next, k, low, bias: bias_at, s, c, x, pm, ltmp, tx, t, u: uu }
    }

    /// a * b for two elements in T form -> W form
    fn mul(&mut self, a: i64, b: i64) -> V {
        let w = self.win().clone();
        let s = &mut self.a;
        // digits: position 0 alone, positions 1 to 8 in `lo`, 9 to 16 in `hi`
        let d = s.ldbc(a);
        let p0 = if a == b {
            let p = s.alloc();
            s.op3(MULLO, &p, &d, &d);
            p
        } else {
            let t = s.ldbc(b);
            s.op3(MULLO, &t, &d, &t);
            t
        };
        let lo = s.ld(b + 8);
        s.op3(MULLO, &lo, &d, &lo);
        s.free(d);
        let mut hi: Option<V> = None;
        for i in 1..9i64 {
            let d = s.ldbc(a + 8 * i);
            let t = s.ld(b + 8 * (1 - i));
            s.op3(MULLO, &t, &d, &t);
            s.op3(ADD, &lo, &lo, &t);
            s.free(t);
            let t = s.ld(b + 8 * (9 - i));
            s.op3(MULLO, &t, &d, &t);
            s.free(d);
            match &hi {
                None => hi = Some(t),
                Some(h) => {
                    s.op3(ADD, h, h, &t);
                    s.free(t);
                }
            }
        }
        let hi = hi.unwrap();
        // one carry pass over all positions
        let t = s.alloc();
        s.op2i(SHRI, 29, &t, &p0);
        s.st(w.c, &t);
        s.op2i(SHRI, 29, &t, &lo);
        s.st(w.c + 8, &t);
        s.op2i(SHRI, 29, &t, &hi);
        s.st(w.c + 72, &t);
        s.free(t);
        s.op3(AND, &lo, &lo, &self.m29);
        let t = s.ld(w.c);
        s.op3(ADD, &lo, &lo, &t);
        s.free(t);
        s.op3(AND, &hi, &hi, &self.m29);
        let t = s.ld(w.c + 64);
        s.op3(ADD, &hi, &hi, &t);
        // a second one over the upper positions
        s.op2i(SHRI, 29, &t, &hi);
        s.st(w.x + 8, &t);
        s.free(t);
        s.op3(AND, &hi, &hi, &self.m29t);
        let t = s.ld(w.x);
        s.op3(ADD, &hi, &hi, &t);
        s.free(t);
        s.st(w.pm, &hi);
        s.free(hi);
        // lower half to lanes, upper half folded with the rows 2^(29p) mod r
        s.op3(ROLV, &lo, &lo, &self.sh);
        let t = s.ld(w.low);
        s.op3(AND, &p0, &p0, &t);
        s.free(t);
        s.op3(ADD, &lo, &lo, &p0);
        s.free(p0);
        for p in 0..9i64 {
            let d = s.ldbc(if p < 8 { w.pm + 8 * p } else { w.c + 128 });
            let t = s.ld(w.k[p as usize]);
            s.op3(MULLO, &t, &d, &t);
            s.op3(ADD, &lo, &lo, &t);
            s.free(t);
            s.free(d);
        }
        lo
    }

    /// W form -> D form. `c` is the address of the constants to add first; they contain the bias.
    /// `iv` is what each lane can hold before that (without the bias), `add` what `c` adds to it.
    fn normalize(&mut self, w: V, c: i64, dest: Dest, iv: &Iv) {
        self.check(iv);
        let win = self.win().clone();
        let s = &mut self.a;
        let t = s.ld(c);
        s.op3(ADD, &w, &w, &t);
        // subtract q * r, with q estimated from the top lane
        s.op2i(SARI, A, &t, &w);
        s.op3(MULLO, &t, &t, &self.mu);
        s.op2i(SARI, 31, &t, &t);
        s.op3(PERMQ, &t, &self.idx7, &t);
        s.op3(MULLO, &t, &t, &self.rv);
        s.op3(SUB, &w, &w, &t);
        // carry
        s.op2i(SHRI, 32, &t, &w);
        s.st(win.s + 8, &t);
        s.free(t);
        s.op3(AND, &w, &w, &self.m32t);
        let t = s.ld(win.s);
        s.op3(ADD, &w, &w, &t);
        s.free(t);
        // split each lane at the bit where a digit starts
        s.op3(ROLV, &w, &w, &self.rot);
        let l = s.alloc();
        s.op2i(SHRI, 35, &l, &w);
        let tmp = match dest {
            Dest::T(_) => win.ltmp,
            Dest::U(at) => at,
        };
        s.st(tmp, &l);
        let t = s.ld(tmp + 8);
        s.op3(AND, &w, &w, &self.m35);
        s.op3(ADD, &w, &w, &t);
        s.free(t);
        match dest {
            Dest::T(at) => {
                s.st(at, &l);
                s.st(at + 8, &w);
            }
            Dest::U(at) => s.st(at + 72, &w),
        }
        s.free(l);
        s.free(w);
    }

    /// a carry pass in W form, so that only the top lane stays large
    fn carry(&mut self, w: &V, iv: &Iv) -> Iv {
        for l in iv {
            assert!(l.0 >= -(1i128 << 63) && l.1 < 1i128 << 63, "a lane does not fit 64 bits: {l:?}");
        }
        let win = self.win().clone();
        let s = &mut self.a;
        let t = s.alloc();
        s.op2i(SARI, 32, &t, w);
        s.st(win.s + 8, &t);
        s.free(t);
        s.op3(AND, w, w, &self.m32t);
        let t = s.ld(win.s);
        s.op3(ADD, w, w, &t);
        s.free(t);
        std::array::from_fn(|j| {
            let (lo, hi) = if j == 7 { iv[7] } else { (0, (1i128 << 32) - 1) };
            if j == 0 {
                (lo, hi)
            } else {
                (lo + (iv[j - 1].0 >> 32), hi + (iv[j - 1].1 >> 32))
            }
        })
    }

    /// Subtracts q * r with q estimated from the top lane, as `normalize` does, without a bias. Lanes 0
    /// to 6 must stay within signed 64 bits; the top lane becomes small.
    fn barrett(&mut self, w: &V, iv: &Iv) -> Iv {
        let s = &mut self.a;
        let t = s.alloc();
        s.op2i(SARI, A, &t, w);
        s.op3(MULLO, &t, &t, &self.mu);
        s.op2i(SARI, 31, &t, &t);
        s.op3(PERMQ, &t, &self.idx7, &t);
        s.op3(MULLO, &t, &t, &self.rv);
        s.op3(SUB, w, w, &t);
        s.free(t);
        let rho = self.rl[7] as f64 + 0.2;
        let (lo7, hi7) = iv[7];
        assert!((lo7.abs().max(hi7.abs()) as f64) < 2f64.powi(62) * 1.7);
        let (qmin, qmax) = ((lo7 as f64 / rho) as i128 - 13, (hi7 as f64 / rho) as i128 + 2);
        let mu_over = (1u128 << (A + 31)) as f64 / rho;
        let slack = (lo7.abs().max(hi7.abs()) as f64 * (1.0 - self.rl[7] as f64 / rho).abs()) as i128 + 2;
        let top = (self.rl[7] as f64 * (mu_over / 2f64.powi(A as i32) + 1.0)) as i128 + 1;
        std::array::from_fn(|j| {
            if j == 7 {
                (-slack - top, slack + top)
            } else {
                let r = self.rl[j] as i128;
                let (x, y) = (qmin * r, qmax * r);
                let l = (iv[j].0 - x.max(y), iv[j].1 - x.min(y));
                assert!(l.0 >= -(1i128 << 63) && l.1 < 1i128 << 63, "lane {j} after the reduction: {l:?}");
                l
            }
        })
    }

    /// The proof that no lane overflows: `iv` is the range of each lane before the bias is added.
    fn check(&mut self, iv: &Iv) {
        let b = |j: usize| (iv[j].0 + self.bias[j], iv[j].1 + self.bias[j]);
        let rho = self.rl[7] as f64 + 0.2;
        let (lo7, hi7) = b(7);
        let m = lo7.abs().max(hi7.abs());
        assert!((m as f64) < 2f64.powi(62) * 1.7, "top lane: {m}");
        let (qmin, qmax) = ((lo7 as f64 / rho) as i128 - 13, (hi7 as f64 / rho) as i128 + 2);
        let mut low_min = BigInt::zero();
        let mut low_max = BigInt::zero();
        for j in 0..7 {
            let (lo, hi) = b(j);
            let r = self.rl[j] as i128;
            let (x, y) = (qmin * r, qmax * r);
            let (lo2, hi2) = (lo - x.max(y), hi - x.min(y));
            let half = (1i128 << 63) as f64;
            let share = ((half - lo2 as f64) / half).max((hi2 as f64 - half) / half);
            self.worst = self.worst.max(share);
            assert!(lo2 >= 0 && hi2 < 1i128 << 64, "lane {j} can overflow: {share}");
            low_min += BigInt::from(lo) << (32 * j);
            low_max += BigInt::from(hi) << (32 * j);
        }
        let r = BigInt::from(self.f.r.clone());
        // q is at most 0.2 above and 11 below the exact quotient of the top lane alone
        assert!(&low_min * 5 > r, "the result can be negative");
        assert!(low_max + &r * 11 < BigInt::one() << 259, "the result can be too large");
    }

    /// Emits `sum over vars of coef * var`, returns one accumulator for each output.
    fn rows(&mut self, coefs: &[Vec<F>], vars: &[i64]) -> Vec<V> {
        let mut addr = vec![];
        for (v, _) in vars.iter().enumerate() {
            for i in 0..9 {
                for c in coefs {
                    let row = lanes32(&self.f.centered(&self.f.mul(&c[v], &self.f.pow2(29 * i))));
                    addr.push(self.data(&u(&row)));
                }
            }
        }
        let mut addr = addr.into_iter();
        let mut acc: Vec<V> = vec![];
        for (v, at) in vars.iter().enumerate() {
            for i in 0..9i64 {
                let d = self.a.ldbc(if i == 0 { *at } else { at + 72 + 8 * (i - 1) });
                for o in 0..coefs.len() {
                    let t = self.a.ld(addr.next().unwrap());
                    self.a.op3(MULLO, &t, &d, &t);
                    if v == 0 && i == 0 {
                        acc.push(t);
                    } else {
                        self.a.op3(ADD, &acc[o], &acc[o], &t);
                        self.a.free(t);
                    }
                }
                self.a.free(d);
            }
        }
        acc
    }
    /// range of the rows of one output
    fn rows_iv(&self, coefs: &[F], centered: bool) -> Iv {
        let mut iv: Iv = [(0, 0); 8];
        for c in coefs {
            for i in 0..9usize {
                let row = lanes32(&self.f.centered(&self.f.mul(c, &self.f.pow2(29 * i as u64))));
                let off = if centered { CENTER[i] as i128 } else { 0 };
                for j in 0..8 {
                    let (x, y) = (-off * row[j] as i128, (digit_max(i) as i128 - off) * row[j] as i128);
                    iv[j].0 += x.min(y);
                    iv[j].1 += x.max(y);
                }
            }
        }
        iv
    }
    /// The vector to add before `normalize`: the constant k, the correction for the centred digits, the bias.
    fn constant(&mut self, coefs: &[F], k: &F) -> (i64, [i64; 8]) {
        let mut value = int(k);
        let mut fix = [0u64; 8];
        for c in coefs {
            for i in 0..9usize {
                let v = self.f.centered(&self.f.mul(c, &self.f.pow2(29 * i as u64)));
                value += &v * CENTER[i];
                let row = lanes32(&v);
                for j in 0..8 {
                    fix[j] = fix[j].wrapping_sub(CENTER[i].wrapping_mul(row[j] as u64));
                }
            }
        }
        let r = BigInt::from(self.f.r.clone());
        let value = ((value % &r) + &r) % &r;
        let l = lanes32(&self.f.centered(&value.to_biguint().unwrap()));
        let lanes: Lanes = std::array::from_fn(|j| fix[j].wrapping_add(l[j] as u64).wrapping_add(self.bias[j] as u64));
        (self.data(&lanes), l)
    }

    /// x^5 for the element at `x` (T form) -> W form
    fn fifth(&mut self, x: i64) -> V {
        let before = self.a.code.len();
        let w = self.win().clone();
        let iv = self.fold_iv;
        let x2 = self.mul(x, x);
        self.normalize(x2, w.bias, Dest::T(w.tx), &iv);
        let x4 = self.mul(w.tx, w.tx);
        self.normalize(x4, w.bias, Dest::T(w.tx), &iv);
        let y = self.mul(w.tx, x);
        self.sbox_cu += self.a.code.len() - before;
        y
    }
    fn fifth_to_u(&mut self, x: i64, to: i64) {
        let y = self.fifth(x);
        let (bias, iv) = (self.win().bias, self.fold_iv);
        self.normalize(y, bias, Dest::U(to), &iv);
    }
    fn linear(&mut self, outs: &[Out], vars: &[i64], y: V, dests: Vec<Dest>) {
        let iv = self.fold_iv;
        let iv = if self.reduce_y { self.barrett(&y, &iv) } else { iv };
        let yiv = self.carry(&y, &iv);
        let coefs: Vec<Vec<F>> = outs.iter().map(|o| o.coef.clone()).collect();
        let acc = self.rows(&coefs, vars);
        for (o, v) in outs.iter().zip(&acc) {
            if o.y {
                self.a.op3(ADD, v, v, &y);
            }
        }
        self.a.free(y);
        for ((o, v), d) in outs.iter().zip(acc).zip(dests) {
            let (c, l) = self.constant(&o.coef, &o.k);
            let mut iv = self.rows_iv(&o.coef, true);
            for j in 0..8 {
                iv[j].0 += l[j] as i128 + if o.y { yiv[j].0 } else { 0 };
                iv[j].1 += l[j] as i128 + if o.y { yiv[j].1 } else { 0 };
            }
            self.normalize(v, c, d, &iv);
        }
    }
    /// Goes to another window and copies elements there: T form (72 bytes) or U form (136 bytes).
    fn switch(&mut self, to: usize, from_to: &[(i64, i64, bool)]) {
        let mut regs = vec![];
        for (from, _, t) in from_to {
            let a = self.a.ld(*from);
            let b = self.a.ld(from + if *t { 8 } else { 72 });
            regs.push((a, b));
        }
        self.w = to;
        let r1 = self.win().base + WINDOW / 2;
        self.a.point(r1);
        for ((a, b), (_, dst, t)) in regs.into_iter().zip(from_to) {
            self.a.st(*dst, &a);
            self.a.st(dst + if *t { 8 } else { 72 }, &b);
            self.a.free(a);
            self.a.free(b);
        }
    }
}

const PARTIAL_WINDOWS: usize = 3;

fn start(f: &Field, reduce_y: bool) -> (Gen<'_>, Vec<u64>) {
    let mut a = Asm::new(16, WINDOW / 2);
    let r = BigInt::from(f.r.clone());
    let rl = lanes32(&r);
    // the bias: a multiple of r whose lanes 0 to 6 are near 2^63
    let mut rest = &r * 2;
    for k in 0..7 {
        rest -= BigInt::one() << (63 + 32 * k);
    }
    let x = lanes32(&rest);
    let bias: [i128; 8] = std::array::from_fn(|j| x[j] as i128 + if j < 7 { 1i128 << 63 } else { 0 });
    let bias_lanes: Lanes = bias.map(|b| b as u64);
    let krows: Vec<[i64; 8]> = (9..18).map(|p| lanes32(&f.centered(&f.pow2(29 * p)))).collect();
    let wins: Vec<Win> = (0..=PARTIAL_WINDOWS as i64).map(|i| Gen::new_win(&mut a, i, &krows, &bias_lanes)).collect();
    // range of W after a product: digit products, their carries, the fold
    let fold_iv: Iv = std::array::from_fn(|j| {
        let pos = |p: usize| (0..9).filter(|i| p >= *i && p - i < 9).map(|i| digit_max(i) as i128 * digit_max(p - i) as i128).sum::<i128>();
        assert!((0..17).all(|p| pos(p) < 1i128 << 64));
        let mask = (1i128 << 29) - 1;
        let carried = |p: usize| mask + (pos(p - 1) >> 29);
        assert!(pos(16) >> 29 <= 1 << 25);
        assert!(carried(16) < 1 << 30);
        let mut lo = 0i128;
        let mut hi = carried(j + 1) << (29 - 3 * j);
        assert!(hi < 1i128 << 63);
        if j == 0 {
            hi += mask;
        }
        for p in 9..18usize {
            let max = match p {
                17 => pos(16) >> 29,
                16 => carried(16) + (carried(15) >> 29),
                9 => mask,
                _ => mask + (carried(p - 1) >> 29),
            };
            let k = krows[p - 9][j] as i128 * max;
            lo += k.min(0);
            hi += k.max(0);
        }
        (lo, hi)
    });
    // prologue: constants in registers
    let mut pin = |l: Lanes, slot: i64| -> V {
        let at = wins[0].base + WINDOW - 64 * (slot + 1);
        a.poke(at, &l);
        a.ld(at)
    };
    let t29 = (1u64 << 29) - 1;
    let t32 = (1u64 << 32) - 1;
    let m29 = pin([t29; 8], 0);
    let m29t = pin(std::array::from_fn(|j| if j < 7 { t29 } else { u64::MAX }), 1);
    let m32t = pin(std::array::from_fn(|j| if j < 7 { t32 } else { u64::MAX }), 2);
    let rot = pin(std::array::from_fn(|j| 64 - O[j] as u64), 3);
    let m35 = pin([(1 << 35) - 1; 8], 4);
    let rho = &r >> 224;
    let mu_value: BigInt = (BigInt::one() << (A as usize + 31)) / (rho + 1);
    let mu = pin([mu_value.to_u64().unwrap(); 8], 5);
    let idx7 = pin([7; 8], 6);
    let rv = pin(u(&rl), 7);
    let sh = pin(std::array::from_fn(|j| 29 - 3 * j as u64), 8);
    let prologue = std::mem::take(&mut a.code);
    let g = Gen { f, a, wins, w: 0, m29, m29t, m32t, rot, m35, mu, idx7, rv, sh, bias, rl, krows: krows.clone(), fold_iv, worst: 0.0, sbox_cu: 0, reduce_y };
    (g, prologue)
}

pub fn generate(f: &Field, sch: &Schedule, reduce_y: bool) -> Program {
    let (mut g, prologue) = start(f, reduce_y);
    // keep the pinned constants apart from the data of window 0
    let sibling = {
        let w = &mut g.wins[0];
        let at = w.next + 64;
        w.next += 200;
        at
    };
    let w0 = g.wins[0].clone();
    let in1 = w0.t[1];
    // round 0
    g.fifth_to_u(sibling, w0.u[0]);
    let y = g.fifth(in1);
    g.linear(&sch.first, &[w0.u[0]], y, vec![Dest::T(w0.t[0]), Dest::T(w0.t[1]), Dest::T(w0.t[2])]);
    // rounds 1 to 3
    for (n, o) in sch.head.iter().enumerate() {
        g.fifth_to_u(w0.t[1], w0.u[0]);
        g.fifth_to_u(w0.t[2], w0.u[1]);
        let y = g.fifth(w0.t[0]);
        let dests = if n == 2 {
            vec![Dest::T(w0.t[0]), Dest::U(w0.u[2]), Dest::U(w0.u[3])]
        } else {
            vec![Dest::T(w0.t[0]), Dest::T(w0.t[1]), Dest::T(w0.t[2])]
        };
        g.linear(o, &[w0.u[0], w0.u[1]], y, dests);
    }
    // partial rounds
    let per_window = sch.partial.len().div_ceil(PARTIAL_WINDOWS);
    let (mut z0, mut z1, mut spare) = (2usize, 3usize, 0usize);
    for (n, o) in sch.partial.iter().enumerate() {
        if n % per_window == 0 {
            let (from, to) = (g.win().clone(), n / per_window + 1);
            let dst = g.wins[to].clone();
            g.switch(to, &[(from.t[0], dst.t[0], true), (from.u[z0], dst.u[z0], false), (from.u[z1], dst.u[z1], false)]);
        }
        let w = g.win().clone();
        let y = g.fifth(w.t[0]);
        g.linear(o, &[w.u[z0], w.u[z1]], y, vec![Dest::T(w.t[0]), Dest::U(w.u[spare])]);
        (z0, z1, spare) = (z1, spare, z0);
    }
    let w = g.win().clone();
    let y = g.fifth(w.t[0]);
    g.linear(&sch.last_partial, &[w.u[z0], w.u[z1]], y, vec![Dest::T(w.t[0]), Dest::T(w.t[1]), Dest::T(w.t[2])]);
    g.switch(0, &[(w.t[0], w0.t[0], true), (w.t[1], w0.t[1], true), (w.t[2], w0.t[2], true)]);
    // rounds 60 to 62
    for o in &sch.tail {
        g.fifth_to_u(w0.t[1], w0.u[0]);
        g.fifth_to_u(w0.t[2], w0.u[1]);
        let y = g.fifth(w0.t[0]);
        g.linear(o, &[w0.u[0], w0.u[1]], y, vec![Dest::T(w0.t[0]), Dest::T(w0.t[1]), Dest::T(w0.t[2])]);
    }
    // round 63: one output, three products
    for j in 0..3 {
        g.fifth_to_u(w0.t[j], w0.u[j]);
    }
    let c = &sch.end.coef;
    let third = g.rows(&[vec![c[2].clone()]], &[w0.u[2]]).pop().unwrap();
    let iv = g.rows_iv(&c[2..], false);
    let yiv = g.carry(&third, &iv);
    let acc = g.rows(&[c[..2].to_vec()], &[w0.u[0], w0.u[1]]).pop().unwrap();
    g.a.op3(ADD, &acc, &acc, &third);
    g.a.free(third);
    let (at, l) = g.constant(&c[..2], &sch.end.k);
    let mut iv = g.rows_iv(&c[..2], true);
    for j in 0..8 {
        iv[j].0 += l[j] as i128 + yiv[j].0;
        iv[j].1 += l[j] as i128 + yiv[j].1;
    }
    g.normalize(acc, at, Dest::T(in1), &iv);
    g.a.code.push(insn(EXIT, 0, 0, 0, 0));
    assert!(g.wins[0].next <= WINDOW - 64 * 9, "the pinned constants are overwritten");
    let hash_len = g.a.code.len();
    // main: r2 = number of hashes
    let mut code = prologue;
    code.push(insn(MOV64_REG, 6, 2, 0, 0));
    let call = code.len();
    code.push(insn(CALL_IMM, 0, 1, 0, 4));
    code.push(insn(ADD64_IMM, 6, 0, 0, -1));
    code.push(insn(JNE_IMM, 6, 0, (call as i64 - (code.len() as i64 + 1)) as i16, 0));
    code.push(insn(MOV64_IMM, 0, 0, 0, 0));
    code.push(insn(EXIT, 0, 0, 0, 0));
    code.extend_from_slice(&g.a.code);
    let data: i64 = g.wins.iter().map(|w| w.next - w.base).sum();
    let report = format!(
        "instructions of one hash {hash_len}, of which the 79 fifth powers {}; data {} bytes; fewest free registers {}; largest share of a lane {:.3}",
        g.sbox_cu, data, g.a.least_free, g.worst
    );
    let _ = &g.krows;
    Program { code, mem: g.a.mem, in1: in1 as usize, in2: sibling as usize, report }
}

/// nine digits of 29 bits
pub fn write_digits(mem: &mut [u8], at: usize, v: &F) {
    let mut v = v.clone();
    for i in 0..9 {
        let d = (&v % (1u64 << 29)).to_u64().unwrap();
        mem[at + 8 * i..at + 8 * i + 8].copy_from_slice(&d.to_le_bytes());
        v >>= 29;
    }
    assert!(v.is_zero());
}
pub fn read_digits(mem: &[u8], at: usize) -> F {
    (0..9).rev().fold(F::zero(), |acc, i| (acc << 29) + u64::from_le_bytes(mem[at + 8 * i..at + 8 * i + 8].try_into().unwrap()))
}

/// Small programs for the tests: `what` = 0: a*b to T form; 1: x^5 to U form; 2: a carry and back.
pub fn unit(f: &Field, what: u8) -> (Vec<u64>, Vec<u8>, [usize; 3]) {
    let (mut g, prologue) = start(f, true);
    let w = g.win().clone();
    let (a, b, c) = (w.t[0], w.t[1], w.t[2]);
    match what {
        0 => {
            let x = g.mul(a, b);
            let iv = g.fold_iv;
            g.normalize(x, w.bias, Dest::T(c), &iv);
        }
        1 => g.fifth_to_u(a, w.u[0]),
        3 => {
            let x = g.mul(a, b);
            g.a.st(c, &x);
            g.a.free(x);
        }
        4 => {
            let x = g.a.ld(a);
            let iv = g.fold_iv;
            g.normalize(x, w.bias, Dest::T(c), &iv);
        }
        _ => {
            let x = g.mul(a, b);
            let iv = g.fold_iv;
            let iv = g.barrett(&x, &iv);
            let iv = g.carry(&x, &iv);
            g.normalize(x, w.bias, Dest::T(c), &iv);
        }
    }
    let mut code = prologue;
    code.extend_from_slice(&g.a.code);
    code.push(insn(EXIT, 0, 0, 0, 0));
    let out = if what == 1 { w.u[0] as usize } else { c as usize };
    (code, g.a.mem, [a as usize, b as usize, out])
}
pub fn read_u(mem: &[u8], at: usize) -> F {
    let d = |i: usize| -> u64 {
        let o = if i == 0 { at } else { at + 72 + 8 * (i - 1) };
        u64::from_le_bytes(mem[o..o + 8].try_into().unwrap())
    };
    (0..9).rev().fold(F::zero(), |acc, i| (acc << 29) + d(i))
}
