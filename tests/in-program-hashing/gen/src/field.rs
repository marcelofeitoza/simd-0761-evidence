//! Arithmetic modulo r, the order of the BLS12-381 scalar field, on plain big integers.
use num_bigint::BigUint;
use num_traits::{One, Zero};
use std::sync::OnceLock;

pub type F = BigUint;

pub fn r() -> &'static F {
    static R: OnceLock<F> = OnceLock::new();
    R.get_or_init(|| {
        F::parse_bytes(b"73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001", 16).unwrap()
    })
}
pub fn fu(u: u64) -> F {
    F::from(u)
}
pub fn fadd(a: &F, b: &F) -> F {
    (a + b) % r()
}
pub fn fsub(a: &F, b: &F) -> F {
    (a % r() + r() - (b % r())) % r()
}
pub fn fmul(a: &F, b: &F) -> F {
    (a * b) % r()
}
pub fn fneg(a: &F) -> F {
    fsub(&F::zero(), a)
}
pub fn finv(a: &F) -> F {
    assert!(!(a % r()).is_zero(), "inverse of zero");
    a.modpow(&(r() - 2u32), r())
}
pub fn fdiv(a: &F, b: &F) -> F {
    fmul(a, &finv(b))
}
pub fn p2(n: u32) -> F {
    (F::one() << n) % r()
}
pub fn pow5(a: &F) -> F {
    a.modpow(&fu(5), r())
}
pub fn hex_be(x: &F) -> String {
    let mut b = x.to_bytes_be();
    while b.len() < 32 {
        b.insert(0, 0);
    }
    b.iter().map(|v| format!("{v:02x}")).collect()
}
pub fn from_hex_be(s: &str) -> F {
    F::parse_bytes(s.as_bytes(), 16).unwrap()
}

/// Solves the square system `m x = rhs` modulo r (Gaussian elimination). Panics if singular.
pub fn solve(mut m: Vec<Vec<F>>, mut rhs: Vec<F>) -> Vec<F> {
    let n = rhs.len();
    for c in 0..n {
        let p = (c..n).find(|&i| !(m[i][c].clone() % r()).is_zero()).expect("singular system");
        m.swap(c, p);
        rhs.swap(c, p);
        let iv = finv(&m[c][c]);
        for j in 0..n {
            m[c][j] = fmul(&m[c][j], &iv);
        }
        rhs[c] = fmul(&rhs[c], &iv);
        for i in 0..n {
            if i != c && !(m[i][c].clone() % r()).is_zero() {
                let f = m[i][c].clone();
                for j in 0..n {
                    let t = fmul(&f, &m[c][j]);
                    m[i][j] = fsub(&m[i][j], &t);
                }
                let t = fmul(&f, &rhs[c]);
                rhs[i] = fsub(&rhs[i], &t);
            }
        }
    }
    rhs
}

/// Solves sum_j unknown_j * cols[j] = rhs, where every column and rhs is a vector of the same
/// length as the number of unknowns.
pub fn solve_cols(cols: &[Vec<F>], rhs: &[F]) -> Vec<F> {
    let n = rhs.len();
    assert_eq!(cols.len(), n);
    let m: Vec<Vec<F>> = (0..n).map(|i| (0..n).map(|j| cols[j][i].clone()).collect()).collect();
    solve(m, rhs.to_vec())
}

pub fn is_zero(a: &F) -> bool {
    (a % r()).is_zero()
}
pub fn one() -> F {
    F::one()
}
pub fn zero() -> F {
    F::zero()
}
