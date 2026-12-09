//! The scalar field of BLS12-381, the parameters of the proposal for two inputs, the reference hash
//! in its textbook form, and the form of the partial rounds that the vector programs use.
use num_bigint::{BigInt, BigUint};
use num_traits::{One, Zero};

pub type F = BigUint;

#[derive(Clone)]
pub struct Field {
    pub r: BigUint,
}
impl Field {
    pub fn new() -> Self {
        Field { r: BigUint::parse_bytes(b"73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001", 16).unwrap() }
    }
    pub fn add(&self, a: &F, b: &F) -> F {
        (a + b) % &self.r
    }
    pub fn sub(&self, a: &F, b: &F) -> F {
        (a + &self.r - b) % &self.r
    }
    pub fn mul(&self, a: &F, b: &F) -> F {
        (a * b) % &self.r
    }
    pub fn pow5(&self, a: &F) -> F {
        a.modpow(&BigUint::from(5u32), &self.r)
    }
    pub fn inv(&self, a: &F) -> F {
        assert!(!a.is_zero(), "inverse of zero");
        a.modpow(&(&self.r - 2u32), &self.r)
    }
    pub fn div(&self, a: &F, b: &F) -> F {
        self.mul(a, &self.inv(b))
    }
    pub fn pow2(&self, e: u64) -> F {
        BigUint::from(2u32).modpow(&BigUint::from(e), &self.r)
    }
    /// the representative in (-r/2, r/2)
    pub fn centered(&self, a: &F) -> BigInt {
        let a = a % &self.r;
        if &a * 2u32 > self.r {
            BigInt::from(a) - BigInt::from(self.r.clone())
        } else {
            BigInt::from(a)
        }
    }
}

pub const ROUNDS: usize = 64;

pub struct Params {
    pub rc: Vec<[F; 3]>,
    pub m: [[F; 3]; 3],
}
/// Reads the `T 3 8 56` block of the normative constants file.
pub fn read_params(text: &str) -> Params {
    let mut lines = text.lines().skip_while(|l| *l != "T 3 8 56").skip(1);
    let mut next = || BigUint::parse_bytes(lines.next().unwrap().as_bytes(), 16).unwrap();
    let rc = (0..ROUNDS).map(|_| std::array::from_fn(|_| next())).collect();
    let m = std::array::from_fn(|_| std::array::from_fn(|_| next()));
    Params { rc, m }
}

/// The hash as the proposal writes it.
pub fn textbook(f: &Field, p: &Params, a: &F, b: &F) -> F {
    let mut s = [F::zero(), a.clone(), b.clone()];
    for k in 0..ROUNDS {
        for i in 0..3 {
            s[i] = f.add(&s[i], &p.rc[k][i]);
        }
        let full = !(4..60).contains(&k);
        for x in s.iter_mut().take(if full { 3 } else { 1 }) {
            *x = f.pow5(x);
        }
        s = std::array::from_fn(|i| (0..3).fold(F::zero(), |acc, j| f.add(&acc, &f.mul(&p.m[i][j], &s[j]))));
    }
    s[0].clone()
}

/// One output of a linear step: `y + sum coef[v] * var[v] + k`, where y is the fifth power whose
/// coefficient was scaled to 1.
#[derive(Clone)]
pub struct Out {
    pub y: bool,
    pub coef: Vec<F>,
    pub k: F,
}
/// The whole hash as steps. The elements are kept scaled: the program holds s*x instead of x, with the
/// scales chosen so that one fifth power in each linear step has coefficient 1.
pub struct Schedule {
    /// round 0: outputs from (y1, [y2])
    pub first: [Out; 3],
    /// rounds 1, 2, then 3 (whose outputs are x, z0, z1): from (y0, [y1, y2])
    pub head: Vec<[Out; 3]>,
    /// partial rounds 4 to 58: x' and z1' from (y, [z0, z1]); z0' = z1
    pub partial: Vec<[Out; 2]>,
    /// partial round 59: the three S-box inputs of round 60 from (y, [z0, z1])
    pub last_partial: [Out; 3],
    /// rounds 60 to 62: from (y0, [y1, y2])
    pub tail: Vec<[Out; 3]>,
    /// round 63: the hash plus the constant that the next hash of a chain adds to input 1, not scaled,
    /// from ([y0, y1, y2])
    pub end: Out,
}

pub fn schedule(f: &Field, p: &Params) -> Schedule {
    let m = &p.m;
    // round 0: the capacity element is the constant rc[0][0]
    let y0 = f.pow5(&p.rc[0][0]);
    let mut s: [F; 3] = std::array::from_fn(|i| f.inv(&m[i][1]));
    let first = std::array::from_fn(|i| Out {
        y: true,
        coef: vec![f.mul(&s[i], &m[i][2])],
        k: f.mul(&s[i], &f.add(&f.mul(&m[i][0], &y0), &p.rc[1][i])),
    });
    // a full linear step with any 3x3 matrix and constants; updates the scales
    let full = |s: &mut [F; 3], mat: &[[F; 3]; 3], c: &[F; 3]| -> [Out; 3] {
        let s5: [F; 3] = std::array::from_fn(|j| f.pow5(&s[j]));
        let ns: [F; 3] = std::array::from_fn(|i| if mat[i][0].is_zero() { F::one() } else { f.div(&s5[0], &mat[i][0]) });
        let out = std::array::from_fn(|i| Out {
            y: !mat[i][0].is_zero(),
            coef: (1..3).map(|j| f.div(&f.mul(&ns[i], &mat[i][j]), &s5[j])).collect(),
            k: f.mul(&ns[i], &c[i]),
        });
        *s = ns;
        out
    };
    let mut head = vec![full(&mut s, m, &p.rc[2]), full(&mut s, m, &p.rc[3])];
    // partial rounds. u = (s1, s2) without the constants follows u' = A u + b y, and
    // x' = m00 y + m0.u + const. In the basis T, z = T^-1 u follows z0' = z1, z1' = a1 z0 + a2 z1 + y.
    let a = [[&m[1][1], &m[1][2]], [&m[2][1], &m[2][2]]];
    let b = [&m[1][0], &m[2][0]];
    let mv = |v: &[F; 2]| -> [F; 2] { std::array::from_fn(|i| f.add(&f.mul(a[i][0], &v[0]), &f.mul(a[i][1], &v[1]))) };
    let a2 = f.add(a[0][0], a[1][1]);
    let det = f.sub(&f.mul(a[0][0], a[1][1]), &f.mul(a[0][1], a[1][0]));
    let a1 = f.sub(&F::zero(), &det);
    let col1: [F; 2] = [b[0].clone(), b[1].clone()];
    let ab = mv(&col1);
    let col0: [F; 2] = std::array::from_fn(|i| f.sub(&ab[i], &f.mul(&a2, &col1[i])));
    let dt = f.sub(&f.mul(&col0[0], &col1[1]), &f.mul(&col0[1], &col1[0]));
    let di = f.inv(&dt);
    // T^-1, T = [col0 col1]
    let ti = [
        [f.mul(&col1[1], &di), f.sub(&F::zero(), &f.mul(&col1[0], &di))],
        [f.sub(&F::zero(), &f.mul(&col0[1], &di)), f.mul(&col0[0], &di)],
    ];
    let g0 = f.add(&f.mul(&m[0][1], &col0[0]), &f.mul(&m[0][2], &col0[1]));
    let g1 = f.add(&f.mul(&m[0][1], &col1[0]), &f.mul(&m[0][2], &col1[1]));
    // round 3: outputs x_4 and z_4 = T^-1 u_4
    let mat3: [[F; 3]; 3] = [
        m[0].clone(),
        std::array::from_fn(|j| f.add(&f.mul(&ti[0][0], &m[1][j]), &f.mul(&ti[0][1], &m[2][j]))),
        std::array::from_fn(|j| f.add(&f.mul(&ti[1][0], &m[1][j]), &f.mul(&ti[1][1], &m[2][j]))),
    ];
    head.push(full(&mut s, &mat3, &[p.rc[4][0].clone(), F::zero(), F::zero()]));
    let (mut sx, mut d0, mut d1) = (s[0].clone(), s[1].clone(), s[2].clone());
    let mut e = [F::zero(), F::zero()];
    let mut partial = vec![];
    for k in 4..59 {
        let eu: [F; 2] = std::array::from_fn(|i| f.add(&e[i], &p.rc[k][i + 1]));
        let kappa = f.add(&f.add(&f.mul(&m[0][1], &eu[0]), &f.mul(&m[0][2], &eu[1])), &p.rc[k + 1][0]);
        e = mv(&eu);
        let s5 = f.pow5(&sx);
        let nsx = f.div(&s5, &m[0][0]);
        let nd1 = s5;
        partial.push([
            Out { y: true, coef: vec![f.div(&f.mul(&nsx, &g0), &d0), f.div(&f.mul(&nsx, &g1), &d1)], k: f.mul(&nsx, &kappa) },
            Out { y: true, coef: vec![f.div(&f.mul(&nd1, &a1), &d0), f.div(&f.mul(&nd1, &a2), &d1)], k: F::zero() },
        ]);
        sx = nsx;
        d0 = d1;
        d1 = nd1;
    }
    // round 59: x_60, and u_60 = T (z1, y + a1 z0 + a2 z1) + e_60
    let eu: [F; 2] = std::array::from_fn(|i| f.add(&e[i], &p.rc[59][i + 1]));
    let kappa = f.add(&f.add(&f.mul(&m[0][1], &eu[0]), &f.mul(&m[0][2], &eu[1])), &p.rc[60][0]);
    e = mv(&eu);
    let s5 = f.pow5(&sx);
    // rows: coefficients of (y, z0, z1), constant
    let rows: [([F; 3], F); 3] = [
        ([m[0][0].clone(), g0, g1], kappa),
        ([col1[0].clone(), f.mul(&col1[0], &a1), f.add(&col0[0], &f.mul(&col1[0], &a2))], f.add(&e[0], &p.rc[60][1])),
        ([col1[1].clone(), f.mul(&col1[1], &a1), f.add(&col0[1], &f.mul(&col1[1], &a2))], f.add(&e[1], &p.rc[60][2])),
    ];
    let mut s: [F; 3] = std::array::from_fn(|i| f.div(&s5, &rows[i].0[0]));
    let last_partial = std::array::from_fn(|i| Out {
        y: true,
        coef: vec![f.div(&f.mul(&s[i], &rows[i].0[1]), &d0), f.div(&f.mul(&s[i], &rows[i].0[2]), &d1)],
        k: f.mul(&s[i], &rows[i].1),
    });
    let tail = (61..64).map(|k| full(&mut s, m, &p.rc[k])).collect();
    let end = Out { y: false, coef: (0..3).map(|j| f.div(&m[0][j], &f.pow5(&s[j]))).collect(), k: p.rc[0][1].clone() };
    Schedule { first, head, partial, last_partial, tail, end }
}

/// The schedule evaluated with big integers: returns the hash of (a, b).
pub fn by_schedule(f: &Field, p: &Params, sch: &Schedule, a: &F, b: &F) -> F {
    let ev = |o: &Out, y: &F, vars: &[&F]| -> F {
        let mut t = if o.y { f.add(y, &o.k) } else { o.k.clone() };
        assert_eq!(o.coef.len(), vars.len());
        for (c, v) in o.coef.iter().zip(vars) {
            t = f.add(&t, &f.mul(c, v));
        }
        t
    };
    let p5 = |x: &F| f.pow5(x);
    let (x1, x2) = (f.add(a, &p.rc[0][1]), f.add(b, &p.rc[0][2]));
    let (y1, y2) = (p5(&x1), p5(&x2));
    let mut x: [F; 3] = std::array::from_fn(|i| ev(&sch.first[i], &y1, &[&y2]));
    let full = |x: &[F; 3], o: &[Out; 3]| -> [F; 3] {
        let y: [F; 3] = std::array::from_fn(|i| p5(&x[i]));
        std::array::from_fn(|i| ev(&o[i], &y[0], &[&y[1], &y[2]]))
    };
    for o in &sch.head {
        x = full(&x, o);
    }
    let [mut xx, mut z0, mut z1] = x;
    for o in &sch.partial {
        let y = p5(&xx);
        let nx = ev(&o[0], &y, &[&z0, &z1]);
        let nz = ev(&o[1], &y, &[&z0, &z1]);
        xx = nx;
        z0 = z1;
        z1 = nz;
    }
    let y = p5(&xx);
    let mut x: [F; 3] = std::array::from_fn(|i| ev(&sch.last_partial[i], &y, &[&z0, &z1]));
    for o in &sch.tail {
        x = full(&x, o);
    }
    let y: [F; 3] = std::array::from_fn(|i| p5(&x[i]));
    let h = ev(&sch.end, &F::zero(), &[&y[0], &y[1], &y[2]]);
    f.sub(&h, &p.rc[0][1])
}
