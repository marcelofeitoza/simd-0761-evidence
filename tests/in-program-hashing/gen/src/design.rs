//! The construction. Every multiplication of the hash is done by sol_big_mod_exp with exponent 1,
//! that is a single reduction `base mod N`, with three tricks:
//!
//! 1. A modulus that contains a variable. With v at the bottom of N = v + 2^(8k) - W, a base
//!    D + v * 2^(8k) reduces to D + v*W - v^2 exactly (no wrap, D >= v^2). So one call squares v
//!    and multiplies it by the constants packed in W, each into its own slot of the result.
//!    Base and modulus overlap in memory: v is stored once.
//! 2. A constant modulus N = 2^(8k) - W turns base = low + s * 2^(8k) into low + s*W: one call
//!    multiplies s by several constants and adds them to several slots.
//! 3. A modulus N_C = v_q + 2^(8*99) with base y * 2^(16*99) gives y * v_q^2 exactly: the fifth
//!    power needs only one intermediate reduction (q = v^2 mod r).
//! Field elements are never reduced except by the modulus r itself; scales (gauges) of every
//! S-box input are chosen so that most constants become 1 or a power of two.
use crate::field::*;
use crate::machine::*;
use crate::poseidon::*;
use num_traits::{One, Zero};

pub const SLOT: usize = 66;

pub struct SqFrame {
    pub base: usize,
    pub n: usize,
    pub lows: Vec<usize>,
    pub nmod: usize,
    pub y: usize,
    pub k: usize,
}
pub struct CFrame {
    pub base: usize,
    pub y: usize,
}
pub struct Elem {
    pub fr: SqFrame,
    pub cf: CFrame,
    pub alpha: F,
}
impl Elem {
    pub fn beta(&self) -> F {
        fmul(&p2(16), &pow5(&self.alpha))
    }
}

/// D = -1/256 mod r, as an integer in [2^526, 2^528): it absorbs the borrow of -v^2 and makes
/// v_q = 256*q + 1 equal to -256 v^2 modulo r.
fn d_int() -> F {
    let dres = fneg(&finv(&fu(256)));
    let lo = F::one() << 526u32;
    let lor = &lo % r();
    let d = lo + fsub(&dres, &lor);
    if WEAK_D.load(std::sync::atomic::Ordering::Relaxed) {
        // CONTROL for the bound check only: the same residue, but just above (256 (r - 2^200))^2, so
        // D - v^2 goes negative only when an S-box input is within 2^200 of r (about 2^-55 of inputs)
        let t = {
            let v = (r() - (F::one() << 200u32)) * 256u32;
            &v * &v
        };
        return &t + ((&d - &t) % r());
    }
    d
}
/// set by `--weak-d`: a control that random inputs cannot catch and the bound check must
pub static WEAK_D: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn odd(c: &F) -> F {
    let c = c % r();
    if c.bit(0) {
        c
    } else {
        c + r()
    }
}

pub fn sq_frame(m: &mut Machine, consts: &[F]) -> SqFrame {
    let n = consts.len();
    let k = if n == 0 { 67 } else { SLOT * (n + 1) };
    let base = m.alloc(SLOT * (n + 1) + k);
    m.put_int(base, SLOT, &d_int());
    let nmod = base + SLOT * (n + 1);
    m.img[nmod] = 1;
    if n == 0 {
        m.img[nmod + 66] = 1;
    } else {
        let mut w = F::zero();
        for (j, c) in consts.iter().enumerate() {
            w += (c % r()) << (8 * SLOT * (j + 1));
        }
        let t = (F::one() << (8 * k)) - w;
        let tb = le_bytes(&t, k);
        assert!(tb[..SLOT].iter().all(|&x| x == 0));
        m.put(nmod + 33, &tb[33..k]);
    }
    let lows = (0..n).map(|j| base + SLOT * (j + 1)).collect();
    SqFrame { base, n, lows, nmod, y: nmod + 1, k }
}
pub fn cframe_at(m: &mut Machine, off: usize) -> CFrame {
    m.img[off + 198] = 1;
    CFrame { base: off, y: off + 199 }
}
pub fn cframe(m: &mut Machine) -> CFrame {
    let off = m.alloc(231);
    cframe_at(m, off)
}
/// constant modulus 2^(8*len) - sum c * 2^bit, the lowest term made odd
fn cmod(m: &mut Machine, len: usize, terms: &[(F, usize)]) -> usize {
    let mut w = F::zero();
    for (c, bit) in terms {
        let c = if *bit == 0 { odd(c) } else { c % r() };
        w += c << *bit;
    }
    let n = (F::one() << (8 * len)) - w;
    assert!(n.bit(0));
    let off = m.alloc(len);
    m.put_int(off, len, &n);
    off
}
fn sbox(m: &mut Machine, e: &Elem, g: usize, zdest: usize) {
    m.mx(e.fr.base, SLOT * (e.fr.n + 1) + 33, e.fr.nmod, e.fr.k, g, "SQ");
    m.red(g, 66, m.nc + 1, "B");
    let nc = m.nc;
    m.mx(e.cf.base, 231, nc, 100, zdest, "C");
}
fn check_y(m: &mut Machine, off: usize, round: usize, i: usize, alpha: &F, what: &str) {
    let mut c = [zero(), zero(), zero()];
    c[i] = alpha.clone();
    m.check(Check { off, len: 32, mulv: fu(256), addv: one(), round, post: false, coeffs: c, cst: zero(), what: what.into() });
}
fn e(n: usize, i: usize) -> Vec<F> {
    let mut v = vec![zero(); n];
    v[i] = one();
    v
}
fn lin(a: &[F], s: &F) -> Vec<F> {
    a.iter().map(|x| fmul(x, s)).collect()
}
fn vadd(a: &[F], b: &[F]) -> Vec<F> {
    a.iter().zip(b).map(|(x, y)| fadd(x, y)).collect()
}
fn vneg(a: &[F]) -> Vec<F> {
    a.iter().map(fneg).collect()
}

pub struct InA {
    pub s0: usize,
    pub z2: usize,
}
impl InA {
    fn new(m: &mut Machine) -> Self {
        InA { s0: m.alloc(232), z2: m.alloc(100) }
    }
    fn zd(&self) -> [usize; 3] {
        [self.s0, self.s0 + 100, self.z2]
    }
}

/// Full layer from round j to j+1: the S-box outputs Z0, Z1, Z2 of round j sit at inp; returns
/// the elements of round j+1, whose S-boxes are emitted here with their results at `next_zd`.
fn layer_a(m: &mut Machine, p: &Params, j: usize, src: &[Elem; 3], inp: &InA, next_zd: [usize; 3]) -> [Elem; 3] {
    let b: Vec<F> = src.iter().map(|e| e.beta()).collect();
    let x: Vec<Vec<F>> = (0..3).map(|i| vec![p.m[i][0].clone(), p.m[i][1].clone(), p.m[i][2].clone(), p.ck(j + 1, i)]).collect();
    let k256 = fu(256);
    let a0 = fdiv(&fmul(&k256, &b[0]), &p.m[0][0]);
    let u01 = fdiv(&fmul(&a0, &p.m[0][1]), &fmul(&k256, &b[1]));
    // y'1 = reduce(w1 + 2^256 K1 + l10 v'0), w1 = Z1 + U12 z2
    let s1 = solve_cols(
        &[lin(&e(4, 2), &fmul(&k256, &b[2])), x[0].clone(), vneg(&x[1]), e(4, 3)],
        &vneg(&vadd(&lin(&e(4, 1), &fmul(&k256, &b[1])), &e(4, 3))),
    );
    let (u12, l10, a1, k1) = (s1[0].clone(), fdiv(&s1[1], &fmul(&k256, &a0)), s1[2].clone(), fdiv(&s1[3], &fmul(&k256, &p2(256))));
    let u02 = fsub(&fdiv(&fmul(&a0, &p.m[0][2]), &fmul(&k256, &b[2])), &fmul(&u01, &u12));
    let low0 = fdiv(&fsub(&fmul(&a0, &p.ck(j + 1, 0)), &one()), &k256);
    m.put_int(src[0].cf.base, 32, &low0);
    // y'2 = reduce(s21 + 2^528 (z2 + 2^256 K2 + l20 v'0)), s21 = l21 v'1
    let s2 = solve_cols(
        &[x[1].clone(), x[0].clone(), vneg(&x[2]), e(4, 3)],
        &vneg(&vadd(&lin(&e(4, 2), &fmul(&fmul(&k256, &p2(528)), &b[2])), &e(4, 3))),
    );
    let l21 = fdiv(&s2[0], &fmul(&k256, &a1));
    let l20 = fdiv(&s2[1], &fmul(&fmul(&k256, &p2(528)), &a0));
    let a2 = s2[2].clone();
    let k2 = fdiv(&s2[3], &fmul(&k256, &p2(784)));
    let f0 = sq_frame(m, &[l10, l20]);
    let f1 = sq_frame(m, &[l21]);
    let f2 = sq_frame(m, &[]);
    let n = [cframe(m), cframe(m), cframe(m)];
    let [c0, c1, c2] = n;
    m.put_int(f0.lows[0] + 32, 32, &k1);
    m.put_int(f0.lows[1] + 32, 32, &k2);
    // operations
    let s0 = inp.s0;
    m.red(inp.z2, 100, s0 + 200, "zt");
    let n2 = cmod(m, 200, &[(u02, 0), (u12, 800)]);
    m.mx(s0, 232, n2, 200, s0, "R");
    m.red(s0 + 100, 100, s0 + 100, "zt");
    let n1 = cmod(m, 100, &[(u01, 0)]);
    m.mx(s0, 132, n1, 100, s0, "R");
    m.red(s0, 100, f0.y, "Y");
    m.copy(c0.y, f0.y, 32);
    check_y(m, f0.y, j + 1, 0, &a0, "full y0");
    m.copy(f0.lows[0], s0 + 100, 32);
    m.copy(f0.lows[1], s0 + 200, 32);
    let e0 = Elem { fr: f0, cf: c0, alpha: a0 };
    let a0b = m.alloc(198);
    sbox(m, &e0, a0b, next_zd[0]);
    m.red(a0b + 66, 66, f1.y, "Y");
    m.copy(c1.y, f1.y, 32);
    check_y(m, f1.y, j + 1, 1, &a1, "full y1");
    let e1 = Elem { fr: f1, cf: c1, alpha: a1 };
    sbox(m, &e1, a0b, next_zd[1]);
    m.red(a0b + 66, 132, f2.y, "Y");
    m.copy(c2.y, f2.y, 32);
    check_y(m, f2.y, j + 1, 2, &a2, "full y2");
    let e2 = Elem { fr: f2, cf: c2, alpha: a2 };
    let g2 = m.alloc(67);
    sbox(m, &e2, g2, next_zd[2]);
    [e0, e1, e2]
}

pub struct Info {
    pub alpha_fixed_point: bool,
    pub notes: Vec<String>,
}

pub fn design(p: &Params, ws: u64) -> (Machine, Info) {
    let mut m = Machine::new(ws);
    m.nc = m.alloc(100);
    let nc = m.nc;
    m.img[nc] = 1;
    m.img[nc + 99] = 1;
    let k256 = fu(256);
    let mut info = Info { alpha_fixed_point: false, notes: vec![] };

    // ---- round 0: inputs. y = in + 2^256 K, so 256 y + 1 = 256 (in + C0[i]) ----
    let mut ins = vec![];
    for i in 1..3 {
        let buf = m.alloc(64);
        let k = fdiv(&fsub(&fmul(&k256, &p.ck(0, i)), &one()), &p2(264));
        m.put_int(buf + 32, 32, &k);
        m.ops.push(Op::Input { dst: buf, which: i - 1 });
        ins.push(buf);
    }
    let s1blk = m.alloc(132);
    let z2b = m.alloc(100);
    let mut r0 = vec![];
    for i in 1..3 {
        let fr = sq_frame(&mut m, &[]);
        let cf = cframe(&mut m);
        m.red(ins[i - 1], 64, fr.y, "IN");
        m.copy(cf.y, fr.y, 32);
        check_y(&mut m, fr.y, 0, i, &k256, "input");
        r0.push(Elem { fr, cf, alpha: k256.clone() });
    }
    let g = m.alloc(67);
    sbox(&mut m, &r0[0], g, s1blk);
    sbox(&mut m, &r0[1], g, z2b);

    // ---- layer after round 0 (z0 is the constant C0[0]^5) ----
    let kap = pow5(&p.ck(0, 0));
    let x: Vec<Vec<F>> = (0..3)
        .map(|i| vec![p.m[i][1].clone(), p.m[i][2].clone(), fadd(&fmul(&p.m[i][0], &kap), &p.ck(1, i))])
        .collect();
    let b1 = r0[0].beta();
    let b2 = r0[1].beta();
    let a0 = fdiv(&fmul(&k256, &b1), &p.m[0][1]);
    let u = fdiv(&fmul(&a0, &p.m[0][2]), &fmul(&k256, &b2));
    let low1 = fdiv(&fsub(&fmul(&a0, &x[0][2]), &one()), &k256);
    m.put_int(r0[0].cf.base, 32, &low1);
    let s = solve_cols(&[x[0].clone(), vneg(&x[1]), e(3, 2)], &vneg(&vadd(&lin(&e(3, 1), &fmul(&k256, &b2)), &e(3, 2))));
    let (l10, a1, k1) = (fdiv(&s[0], &fmul(&k256, &a0)), s[1].clone(), fdiv(&s[2], &fmul(&k256, &p2(256))));
    let a2 = one();
    let s = solve_cols(&[x[1].clone(), x[0].clone(), e(3, 2)], &vadd(&lin(&x[2], &a2), &vneg(&e(3, 2))));
    let l21 = fdiv(&s[0], &fmul(&k256, &a1));
    let l20 = fdiv(&s[1], &fmul(&fmul(&k256, &p2(528)), &a0));
    let k2 = fdiv(&s[2], &fmul(&k256, &p2(528)));
    let f0 = sq_frame(&mut m, &[l10, l20]);
    let f1 = sq_frame(&mut m, &[l21]);
    let f2 = sq_frame(&mut m, &[]);
    let (c0, c1, c2) = (cframe(&mut m), cframe(&mut m), cframe(&mut m));
    m.put_int(f0.lows[0] + 32, 32, &k1);
    m.put_int(f0.lows[1], 32, &k2);
    let in1 = InA::new(&mut m);
    let zd = in1.zd();
    m.red(z2b, 100, s1blk + 100, "zt");
    let n = cmod(&mut m, 100, &[(u, 0)]);
    m.mx(s1blk, 132, n, 100, s1blk, "R");
    m.red(s1blk, 100, f0.y, "Y");
    m.copy(c0.y, f0.y, 32);
    check_y(&mut m, f0.y, 1, 0, &a0, "round1 y0");
    m.copy(f0.lows[0], s1blk + 100, 32);
    let e0 = Elem { fr: f0, cf: c0, alpha: a0 };
    let a0b = m.alloc(198);
    sbox(&mut m, &e0, a0b, zd[0]);
    m.red(a0b + 66, 66, f1.y, "Y");
    m.copy(c1.y, f1.y, 32);
    check_y(&mut m, f1.y, 1, 1, &a1, "round1 y1");
    let e1 = Elem { fr: f1, cf: c1, alpha: a1 };
    sbox(&mut m, &e1, a0b, zd[1]);
    m.red(a0b + 66, 132, f2.y, "Y");
    m.copy(c2.y, f2.y, 32);
    check_y(&mut m, f2.y, 1, 2, &a2, "round1 y2");
    let e2 = Elem { fr: f2, cf: c2, alpha: a2 };
    let g2 = m.alloc(67);
    sbox(&mut m, &e2, g2, zd[2]);
    let mut cur = [e0, e1, e2];
    let mut cur_in = in1;

    // ---- full layer 1->2 ----
    let nin = InA::new(&mut m);
    let next = layer_a(&mut m, p, 1, &cur, &cur_in, nin.zd());
    cur = next;
    cur_in = nin;
    // layer 2->3: round 3 feeds the transition into the partial rounds (other input block)
    let eb = m.alloc(264);
    let xb = m.alloc(264);
    let tz1 = m.alloc(100);
    let tz2 = m.alloc(100);
    let r3 = layer_a(&mut m, p, 2, &cur, &cur_in, [eb, tz1, tz2]);

    // ---- transition: round 3 -> partial round 4 ----
    let a = p.m[0][0].clone();
    let w = [p.m[0][1].clone(), p.m[0][2].clone()];
    let bv = [p.m[1][0].clone(), p.m[2][0].clone()];
    let ap = [
        [fsub(&p.m[1][1], &fdiv(&fmul(&bv[0], &w[0]), &a)), fsub(&p.m[1][2], &fdiv(&fmul(&bv[0], &w[1]), &a))],
        [fsub(&p.m[2][1], &fdiv(&fmul(&bv[1], &w[0]), &a)), fsub(&p.m[2][2], &fdiv(&fmul(&bv[1], &w[1]), &a))],
    ];
    let tr = fadd(&ap[0][0], &ap[1][1]);
    let det = fsub(&fmul(&ap[0][0], &ap[1][1]), &fmul(&ap[0][1], &ap[1][0]));
    let wa = [fadd(&fmul(&w[0], &ap[0][0]), &fmul(&w[1], &ap[1][0])), fadd(&fmul(&w[0], &ap[0][1]), &fmul(&w[1], &ap[1][1]))];
    assert!(!is_zero(&fsub(&fmul(&w[0], &wa[1]), &fmul(&w[1], &wa[0]))), "w and wA' dependent");
    let dot = |x: &[F; 2], y: &[F; 2]| fadd(&fmul(&x[0], &y[0]), &fmul(&x[1], &y[1]));
    let b: Vec<F> = r3.iter().map(|e| e.beta()).collect();
    let xr: Vec<Vec<F>> = (0..3).map(|i| vec![p.m[i][0].clone(), p.m[i][1].clone(), p.m[i][2].clone(), p.ck(4, i)]).collect();
    let mut alpha = vec![zero(); 64];
    alpha[4] = fdiv(&fmul(&k256, &b[0]), &p.m[0][0]);
    for k in 4..63 {
        alpha[k + 1] = fdiv(&fmul(&p2(24), &pow5(&alpha[k])), &a);
    }
    // is a / 2^24 a fourth power (a gauge that does not change from round to round)?
    let q = (r() - 1u32) / 4u32;
    info.alpha_fixed_point = fdiv(&a, &p2(24)).modpow(&q, r()) == one();
    let pi = |k: usize| -> [F; 2] { [fdiv(&fmul(&alpha[k + 1], &w[0]), &k256), fdiv(&fmul(&alpha[k + 1], &w[1]), &k256)] };
    let rho = |k: usize| -> [F; 2] {
        let s = fdiv(&alpha[k + 2], &k256);
        [fmul(&s, &fsub(&wa[0], &fmul(&tr, &w[0]))), fmul(&s, &fsub(&wa[1], &fmul(&tr, &w[1])))]
    };
    let lam = |k: usize| fdiv(&dot(&pi(k), &bv), &fmul(&a, &alpha[k]));
    let gam = |k: usize| fdiv(&dot(&rho(k), &bv), &fmul(&a, &alpha[k]));
    let a1k = |k: usize| fdiv(&fmul(&tr, &alpha[k + 2]), &alpha[k + 1]);
    let a2k = |k: usize| fneg(&fdiv(&fmul(&det, &alpha[k + 3]), &alpha[k + 1]));
    let dprime = |k: usize| -> [F; 2] {
        let c = p.ck(k + 1, 0);
        [fsub(&p.ck(k + 1, 1), &fdiv(&fmul(&bv[0], &c), &a)), fsub(&p.ck(k + 1, 2), &fdiv(&fmul(&bv[1], &c), &a))]
    };
    let u0: Vec<F> = (1..3).map(|i| fdiv(&fmul(&alpha[4], &p.m[0][i]), &fmul(&k256, &b[i]))).collect();
    let low0 = fdiv(&fsub(&fmul(&alpha[4], &p.ck(4, 0)), &one()), &k256);
    m.put_int(r3[0].cf.base, 32, &low0);
    let (p4, r4) = (pi(4), rho(4));
    let lp = vadd(&vadd(&lin(&xr[1], &p4[0]), &lin(&xr[2], &p4[1])), &vneg(&lin(&xr[0], &fmul(&lam(4), &alpha[4]))));
    let lq = vadd(&vadd(&lin(&xr[1], &r4[0]), &lin(&xr[2], &r4[1])), &vneg(&lin(&xr[0], &fmul(&gam(4), &alpha[4]))));
    assert!(is_zero(&lp[0]) && is_zero(&lq[0]));
    m.put_int(eb + 100, 32, &lp[3]);
    m.put_int(eb + 166, 32, &lq[3]);
    let ps = [fdiv(&lp[1], &b[1]), fdiv(&lp[2], &b[2])];
    let qs = [fdiv(&lq[1], &b[1]), fdiv(&lq[2], &b[2])];

    // frames of the partial rounds 4..59 and of round 60 element 0
    let mut fr: Vec<Option<SqFrame>> = (0..61).map(|_| None).collect();
    let mut gb = vec![0usize; 60];
    let mut cfs: Vec<Option<CFrame>> = (0..61).map(|_| None).collect();
    let mut zb = vec![0usize; 60];
    for k in 4..60 {
        fr[k] = Some(sq_frame(&mut m, &[lam(k), gam(k)]));
        gb[k] = m.alloc(198 + 66 + 231);
        cfs[k] = Some(cframe_at(&mut m, gb[k] + 264));
        zb[k] = m.alloc(100);
    }
    // transition operations
    m.red(tz1, 100, eb + 232, "zt");
    let n = cmod(&mut m, 232, &[(u0[0].clone(), 0), (ps[0].clone(), 800), (qs[0].clone(), 1328)]);
    m.mx(eb, 264, n, 232, xb, "R");
    m.red(tz2, 100, xb + 232, "zt");
    let n = cmod(&mut m, 232, &[(u0[1].clone(), 0), (ps[1].clone(), 800), (qs[1].clone(), 1328)]);
    m.mx(xb, 264, n, 232, xb, "R");
    let f4y = fr[4].as_ref().unwrap().y;
    let c4y = cfs[4].as_ref().unwrap().y;
    m.red(xb, 100, f4y, "Y");
    m.copy(c4y, f4y, 32);
    check_y(&mut m, f4y, 4, 0, &alpha[4], "round 4 y");
    let lows4 = fr[4].as_ref().unwrap().lows.clone();
    m.copy(lows4[0], xb + 100, 64);
    m.copy(lows4[1], xb + 166, 64);

    // ---- affine constants of the partial rounds ----
    let mut pi0 = vec![zero(); 61];
    let mut rho0 = vec![zero(); 61];
    let mut kz = vec![zero(); 61];
    for k in 4..59 {
        let d = dprime(k);
        pi0[k + 1] = fsub(&fadd(&rho0[k], &fmul(&a1k(k), &pi0[k])), &dot(&pi(k + 1), &d));
        rho0[k + 1] = fsub(&fmul(&a2k(k), &pi0[k]), &dot(&rho(k + 1), &d));
    }
    // ---- partial -> full (round 59 -> 60): solve on the basis (u59[0], u59[1], x60, 1) ----
    let d59 = dprime(59);
    let pf = vec![pi(59)[0].clone(), pi(59)[1].clone(), zero(), pi0[59].clone()];
    let qh = vec![rho(59)[0].clone(), rho(59)[1].clone(), zero(), zero()];
    let x1 = vec![ap[0][0].clone(), ap[0][1].clone(), fdiv(&bv[0], &a), d59[0].clone()];
    let x2 = vec![ap[1][0].clone(), ap[1][1].clone(), fdiv(&bv[1], &a), d59[1].clone()];
    let s = solve_cols(&[pf.clone(), e(4, 2), e(4, 3), vneg(&x1)], &vneg(&vadd(&lin(&qh, &k256), &e(4, 3))));
    let c1v = fdiv(&s[0], &k256);
    let m1v = fdiv(&s[1], &fmul(&k256, &alpha[60]));
    let rho0_59 = fdiv(&s[2], &k256);
    let al1 = s[3].clone();
    let al2 = one();
    let s = solve_cols(&[x1.clone(), pf.clone(), e(4, 2), e(4, 3)], &vadd(&lin(&x2, &al2), &vneg(&e(4, 3))));
    let lv = fdiv(&s[0], &fmul(&k256, &al1));
    let c2v = fdiv(&s[1], &fmul(&k256, &p2(528)));
    let m2v = fdiv(&s[2], &fmul(&fmul(&k256, &p2(528)), &alpha[60]));
    let kz59 = fdiv(&s[3], &fmul(&k256, &p2(528)));
    // the zero slot of round 58 sets the constant of Q_59
    kz[58] = fsub(&rho0_59, &rho0[59]);
    rho0[59] = rho0_59.clone();
    kz[59] = kz59;
    for k in 4..60 {
        m.put_int(gb[k] + 198, 32, &kz[k]);
        let lowc = fdiv(&fsub(&fsub(&fmul(&alpha[k + 1], &p.ck(k + 1, 0)), &one()), &fmul(&k256, &pi0[k])), &p2(264));
        m.put_int(gb[k] + 264 + 32, 32, &lowc);
    }
    let f60 = [sq_frame(&mut m, &[m1v, m2v]), sq_frame(&mut m, &[lv]), sq_frame(&mut m, &[])];
    let c60 = [cframe(&mut m), cframe(&mut m), cframe(&mut m)];

    // ---- partial rounds ----
    for k in 4..60 {
        let f = fr[k].take().unwrap();
        let cf = cfs[k].take().unwrap();
        let g = gb[k];
        m.mx(f.base, SLOT * 3 + 33, f.nmod, f.k, g, "SQ");
        m.red(g, 66, nc + 1, "B");
        m.red(g + 66, 66, cf.base, "S");
        let (pk, p0) = (pi(k), pi0[k].clone());
        m.check(Check { off: cf.base, len: 32, mulv: one(), addv: zero(), round: k, post: false, coeffs: [zero(), pk[0].clone(), pk[1].clone()], cst: p0, what: "P_k".into() });
        let (nl, ny, ncy) = if k < 59 {
            let n = cmod(&mut m, 132, &[(a1k(k), 0), (a2k(k), 528)]);
            let nf = fr[k + 1].as_ref().unwrap();
            let (l, y) = (nf.lows[0], nf.y);
            let cy = cfs[k + 1].as_ref().unwrap().y;
            m.mx(g + 132, 164, n, 132, l, "R");
            (l, y, cy)
        } else {
            let n = cmod(&mut m, 132, &[(c1v.clone(), 0), (c2v.clone(), 528)]);
            m.mx(g + 132, 164, n, 132, f60[0].lows[0], "R");
            (f60[0].lows[0], f60[0].y, c60[0].y)
        };
        let _ = nl;
        m.mx(cf.base, 231, nc, 100, zb[k], "C");
        m.red(zb[k], 100, ny, "D");
        m.copy(ncy, ny, 32);
        check_y(&mut m, ny, k + 1, 0, &alpha[k + 1], "partial y");
    }
    // ---- round 60 ----
    let [f600, f601, f602] = f60;
    let [c600, c601, c602] = c60;
    let in61 = InA::new(&mut m);
    let zd = in61.zd();
    let e0 = Elem { fr: f600, cf: c600, alpha: alpha[60].clone() };
    let a0b = m.alloc(198);
    sbox(&mut m, &e0, a0b, zd[0]);
    m.red(a0b + 66, 66, f601.y, "Y");
    m.copy(c601.y, f601.y, 32);
    check_y(&mut m, f601.y, 60, 1, &al1, "round 60 y1");
    let e1 = Elem { fr: f601, cf: c601, alpha: al1 };
    sbox(&mut m, &e1, a0b, zd[1]);
    m.red(a0b + 66, 132, f602.y, "Y");
    m.copy(c602.y, f602.y, 32);
    check_y(&mut m, f602.y, 60, 2, &al2, "round 60 y2");
    let e2 = Elem { fr: f602, cf: c602, alpha: al2 };
    let g2 = m.alloc(67);
    sbox(&mut m, &e2, g2, zd[2]);
    let mut cur = [e0, e1, e2];
    let mut cur_in = in61;
    for j in 60..62 {
        let nin = InA::new(&mut m);
        let next = layer_a(&mut m, p, j, &cur, &cur_in, nin.zd());
        cur = next;
        cur_in = nin;
    }
    // layer 62 -> 63, then the output
    let zo = [m.alloc(100), m.alloc(100), m.alloc(100)];
    let r63 = layer_a(&mut m, p, 62, &cur, &cur_in, zo);
    let b: Vec<F> = r63.iter().map(|e| e.beta()).collect();
    let c: Vec<F> = (0..3).map(|i| fdiv(&p.m[0][i], &b[i])).collect();
    let zb0 = m.alloc(98);
    let hb = m.alloc(98);
    let out = m.alloc(32);
    m.red(zo[0], 100, zb0 + 66, "zt");
    let n = cmod(&mut m, 66, &[(c[0].clone(), 0)]);
    m.mx(zb0, 98, n, 66, hb, "R");
    for i in 1..3 {
        m.red(zo[i], 100, hb + 66, "zt");
        let n = cmod(&mut m, 66, &[(c[i].clone(), 0)]);
        m.mx(hb, 98, n, 66, hb, "R");
    }
    m.red(hb, 66, out, "OUT");
    m.ops.push(Op::Output { src: out });
    info.notes.push(format!("workspace bytes: {}", m.img.len()));
    (m, info)
}
