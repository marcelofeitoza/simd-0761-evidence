//! Linear algebra over GF(p), enough to port the MDS security checks of
//! `generate_params_poseidon.sage` (Sage `matrix`, `VectorSpace`, `subspace`, `right_kernel`,
//! `intersection`, `eigenspaces_right`).
use crate::field::{El, Field};
use num_bigint::BigUint;
use num_traits::{One, Zero};

pub type Vector = Vec<El>;
/// Row-major matrix.
pub type Matrix = Vec<Vec<El>>;

pub fn identity(f: &Field, t: usize) -> Matrix {
    (0..t)
        .map(|i| (0..t).map(|j| if i == j { f.one() } else { f.zero() }).collect())
        .collect()
}

pub fn mat_mul(f: &Field, a: &Matrix, b: &Matrix) -> Matrix {
    let n = a.len();
    let m = b[0].len();
    let k = b.len();
    let mut out = vec![vec![BigUint::zero(); m]; n];
    for i in 0..n {
        for j in 0..m {
            let mut acc = BigUint::zero();
            for l in 0..k {
                acc += &a[i][l] * &b[l][j];
            }
            out[i][j] = acc % &f.p;
        }
    }
    out
}

/// `M * v` (column vector), the orientation used by the reference permutation (`state = M * state`).
pub fn mat_vec(f: &Field, m: &Matrix, v: &Vector) -> Vector {
    m.iter()
        .map(|row| {
            let mut acc = BigUint::zero();
            for (a, b) in row.iter().zip(v.iter()) {
                acc += a * b;
            }
            acc % &f.p
        })
        .collect()
}

pub fn mat_pow(f: &Field, m: &Matrix, e: usize) -> Matrix {
    let mut out = identity(f, m.len());
    for _ in 0..e {
        out = mat_mul(f, &out, m);
    }
    out
}

pub fn transpose(m: &Matrix) -> Matrix {
    if m.is_empty() {
        return vec![];
    }
    (0..m[0].len()).map(|j| m.iter().map(|r| r[j].clone()).collect()).collect()
}

/// Reduced row echelon form. Returns the non-zero rows and the pivot column of each.
pub fn rref(f: &Field, rows: &[Vector], ncols: usize) -> (Matrix, Vec<usize>) {
    let mut m: Matrix = rows.to_vec();
    let mut pivots = vec![];
    let mut r = 0;
    for c in 0..ncols {
        if r == m.len() {
            break;
        }
        let Some(pr) = (r..m.len()).find(|&i| !m[i][c].is_zero()) else { continue };
        m.swap(r, pr);
        let inv = f.inv(&m[r][c]);
        for j in 0..ncols {
            m[r][j] = f.mul(&m[r][j], &inv);
        }
        for i in 0..m.len() {
            if i != r && !m[i][c].is_zero() {
                let factor = m[i][c].clone();
                for j in 0..ncols {
                    let d = f.mul(&factor, &m[r][j]);
                    m[i][j] = f.sub(&m[i][j], &d);
                }
            }
        }
        pivots.push(c);
        r += 1;
    }
    m.truncate(r);
    (m, pivots)
}

pub fn rank(f: &Field, rows: &[Vector], ncols: usize) -> usize {
    rref(f, rows, ncols).0.len()
}

/// Basis of `{ v : M v = 0 }` for a matrix given by rows, with `ncols` columns
/// (Sage `right_kernel`). An empty matrix has the whole space as kernel.
pub fn right_kernel(f: &Field, rows: &[Vector], ncols: usize) -> Vec<Vector> {
    let (r, pivots) = rref(f, rows, ncols);
    let mut basis = vec![];
    for free in (0..ncols).filter(|c| !pivots.contains(c)) {
        let mut v = vec![BigUint::zero(); ncols];
        v[free] = BigUint::one();
        for (ri, &pc) in pivots.iter().enumerate() {
            v[pc] = f.neg(&r[ri][free]);
        }
        basis.push(v);
    }
    basis
}

pub fn det(f: &Field, m: &Matrix) -> El {
    let n = m.len();
    let mut a = m.clone();
    let mut d = f.one();
    for c in 0..n {
        let Some(pr) = (c..n).find(|&i| !a[i][c].is_zero()) else { return f.zero() };
        if pr != c {
            a.swap(c, pr);
            d = f.neg(&d);
        }
        d = f.mul(&d, &a[c][c]);
        let inv = f.inv(&a[c][c]);
        for i in c + 1..n {
            if a[i][c].is_zero() {
                continue;
            }
            let factor = f.mul(&a[i][c], &inv);
            for j in c..n {
                let s = f.mul(&factor, &a[c][j]);
                a[i][j] = f.sub(&a[i][j], &s);
            }
        }
    }
    d
}

/// A subspace of GF(p)^n stored as its reduced row echelon basis, which is canonical, so two
/// subspaces are equal exactly when the stored bases are equal (Sage compares subspaces the same way).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subspace {
    pub n: usize,
    pub basis: Matrix,
}

impl Subspace {
    pub fn span(f: &Field, vectors: &[Vector], n: usize) -> Self {
        Subspace { n, basis: rref(f, vectors, n).0 }
    }
    pub fn full(f: &Field, n: usize) -> Self {
        Subspace { n, basis: identity(f, n) }
    }
    pub fn dim(&self) -> usize {
        self.basis.len()
    }
    /// `{ a : a in U and a in W }`. Solve `sum_i x_i u_i - sum_j y_j w_j = 0`; the left kernel of
    /// the stacked matrix `[U; W]` gives the coefficients, and `sum_i x_i u_i` spans the intersection.
    pub fn intersection(&self, f: &Field, other: &Subspace) -> Subspace {
        assert_eq!(self.n, other.n);
        let k = self.basis.len();
        let mut stacked: Matrix = self.basis.clone();
        stacked.extend(other.basis.iter().cloned());
        if stacked.is_empty() {
            return Subspace { n: self.n, basis: vec![] };
        }
        // left kernel of `stacked` = right kernel of its transpose
        let tr = transpose(&stacked);
        let ker = right_kernel(f, &tr, stacked.len());
        let mut vecs = vec![];
        for c in ker {
            let mut v = vec![BigUint::zero(); self.n];
            for i in 0..k {
                if c[i].is_zero() {
                    continue;
                }
                for j in 0..self.n {
                    v[j] = f.add(&v[j], &f.mul(&c[i], &self.basis[i][j]));
                }
            }
            vecs.push(v);
        }
        Subspace::span(f, &vecs, self.n)
    }
    /// `{ M v : v in self }` (reference `subspace_times_matrix`).
    pub fn times_matrix(&self, f: &Field, m: &Matrix) -> Subspace {
        let imgs: Vec<Vector> = self.basis.iter().map(|v| mat_vec(f, m, v)).collect();
        Subspace::span(f, &imgs, self.n)
    }
}

// ---------------------------------------------------------------------------------------------
// Polynomials over GF(p): coefficient vectors, lowest degree first, no trailing zeros.
// ---------------------------------------------------------------------------------------------
pub type Poly = Vec<El>;

fn trim(mut a: Poly) -> Poly {
    while a.last().map(|x| x.is_zero()).unwrap_or(false) {
        a.pop();
    }
    a
}

pub fn poly_rem(f: &Field, a: &Poly, m: &Poly) -> Poly {
    let mut a = trim(a.clone());
    let dm = m.len() - 1;
    let lead_inv = f.inv(&m[dm]);
    while a.len() > dm {
        let da = a.len() - 1;
        let q = f.mul(&a[da], &lead_inv);
        for i in 0..=dm {
            let s = f.mul(&q, &m[i]);
            a[da - dm + i] = f.sub(&a[da - dm + i], &s);
        }
        a = trim(a);
    }
    a
}

pub fn poly_divexact(f: &Field, a: &Poly, m: &Poly) -> Poly {
    let mut a = trim(a.clone());
    let dm = m.len() - 1;
    let lead_inv = f.inv(&m[dm]);
    let mut q = vec![BigUint::zero(); a.len().saturating_sub(dm).max(1)];
    while a.len() > dm {
        let da = a.len() - 1;
        let c = f.mul(&a[da], &lead_inv);
        for i in 0..=dm {
            let s = f.mul(&c, &m[i]);
            a[da - dm + i] = f.sub(&a[da - dm + i], &s);
        }
        q[da - dm] = c;
        a = trim(a);
    }
    assert!(a.is_empty(), "division was not exact");
    trim(q)
}

pub fn poly_mulmod(f: &Field, a: &Poly, b: &Poly, m: &Poly) -> Poly {
    if a.is_empty() || b.is_empty() {
        return vec![];
    }
    let mut out = vec![BigUint::zero(); a.len() + b.len() - 1];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            out[i + j] += x * y;
        }
    }
    let out: Poly = out.into_iter().map(|c| c % &f.p).collect();
    poly_rem(f, &out, m)
}

pub fn poly_powmod(f: &Field, base: &Poly, e: &BigUint, m: &Poly) -> Poly {
    let mut result: Poly = poly_rem(f, &vec![f.one()], m);
    let base = poly_rem(f, base, m);
    for i in (0..e.bits()).rev() {
        result = poly_mulmod(f, &result, &result, m);
        if e.bit(i) {
            result = poly_mulmod(f, &result, &base, m);
        }
    }
    result
}

pub fn poly_monic(f: &Field, a: &Poly) -> Poly {
    let a = trim(a.clone());
    if a.is_empty() {
        return a;
    }
    let inv = f.inv(a.last().unwrap());
    a.iter().map(|c| f.mul(c, &inv)).collect()
}

pub fn poly_gcd(f: &Field, a: &Poly, b: &Poly) -> Poly {
    let mut a = trim(a.clone());
    let mut b = trim(b.clone());
    while !b.is_empty() {
        let r = poly_rem(f, &a, &b);
        a = b;
        b = r;
    }
    poly_monic(f, &a)
}

pub fn poly_eval(f: &Field, a: &Poly, x: &El) -> El {
    let mut acc = f.zero();
    for c in a.iter().rev() {
        acc = f.add(&f.mul(&acc, x), c);
    }
    acc
}

/// Characteristic polynomial `det(x I - A)`, monic of degree n, by Faddeev-LeVerrier
/// (needs division by 1..n, fine because p is far larger than n).
pub fn charpoly(f: &Field, a: &Matrix) -> Poly {
    let n = a.len();
    let mut c = vec![BigUint::zero(); n + 1];
    c[n] = f.one();
    let mut m = identity(f, n); // M_1
    for k in 1..=n {
        let am = mat_mul(f, a, &m);
        let mut tr = f.zero();
        for i in 0..n {
            tr = f.add(&tr, &am[i][i]);
        }
        let ck = f.neg(&f.mul(&tr, &f.inv(&f.el(k as u64))));
        c[n - k] = ck.clone();
        // M_{k+1} = A M_k + c_{n-k} I
        m = am;
        for i in 0..n {
            m[i][i] = f.add(&m[i][i], &ck);
        }
    }
    c
}

/// All distinct roots in GF(p) of a polynomial: `gcd(poly, x^p - x)` keeps exactly the linear
/// factors, which are then separated by equal-degree splitting (Cantor-Zassenhaus) with the
/// deterministic shifts a = 0, 1, 2, ...
pub fn roots_in_field(f: &Field, poly: &Poly) -> Vec<El> {
    let poly = poly_monic(f, poly);
    if poly.len() <= 1 {
        return vec![];
    }
    let x: Poly = vec![f.zero(), f.one()];
    let mut xp = poly_powmod(f, &x, &f.p, &poly);
    // xp - x
    while xp.len() < 2 {
        xp.push(f.zero());
    }
    xp[1] = f.sub(&xp[1], &f.one());
    let xp = trim(xp);
    let g = if xp.is_empty() { poly.clone() } else { poly_gcd(f, &poly, &xp) };
    let mut roots = vec![];
    split_linear(f, &g, &mut roots);
    roots.sort();
    roots
}

fn split_linear(f: &Field, g: &Poly, roots: &mut Vec<El>) {
    let g = poly_monic(f, g);
    match g.len() {
        0 | 1 => {}
        2 => roots.push(f.neg(&g[0])),
        _ => {
            let half = (&f.p - BigUint::one()) >> 1;
            let mut a = 0u64;
            loop {
                // h = gcd(g, (x + a)^((p-1)/2) - 1)
                let base: Poly = vec![f.el(a), f.one()];
                let mut w = poly_powmod(f, &base, &half, &g);
                if w.is_empty() {
                    w.push(f.zero());
                }
                w[0] = f.sub(&w[0], &f.one());
                let w = trim(w);
                if !w.is_empty() {
                    let h = poly_gcd(f, &g, &w);
                    if h.len() > 1 && h.len() < g.len() {
                        let other = poly_divexact(f, &g, &h);
                        split_linear(f, &h, roots);
                        split_linear(f, &other, roots);
                        return;
                    }
                }
                a += 1;
                assert!(a < 10_000, "equal-degree splitting did not terminate");
            }
        }
    }
}

/// Right eigenspaces for the eigenvalues that lie in GF(p)
/// (Sage `eigenspaces_right(format='galois')` restricted to `eigenvalue in F`).
pub fn eigenspaces_in_field(f: &Field, m: &Matrix) -> Vec<(El, Subspace)> {
    let n = m.len();
    let cp = charpoly(f, m);
    roots_in_field(f, &cp)
        .into_iter()
        .map(|lambda| {
            let mut shifted = m.clone();
            for i in 0..n {
                shifted[i][i] = f.sub(&shifted[i][i], &lambda);
            }
            let ker = right_kernel(f, &shifted, n);
            assert!(!ker.is_empty(), "root of the characteristic polynomial without eigenvector");
            (lambda, Subspace::span(f, &ker, n))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small() -> Field {
        Field::new(BigUint::from(101u32))
    }
    fn m(f: &Field, rows: &[&[u64]]) -> Matrix {
        rows.iter().map(|r| r.iter().map(|&x| f.el(x)).collect()).collect()
    }

    #[test]
    fn det_and_rank() {
        let f = small();
        let a = m(&f, &[&[1, 2], &[3, 4]]);
        assert_eq!(det(&f, &a), f.el(99)); // -2 mod 101
        let b = m(&f, &[&[1, 2, 3], &[2, 4, 6], &[1, 0, 1]]);
        assert_eq!(det(&f, &b), f.zero());
        assert_eq!(rank(&f, &b, 3), 2);
    }

    #[test]
    fn kernel_vectors_are_in_the_kernel() {
        let f = small();
        let b = m(&f, &[&[1, 2, 3], &[2, 4, 6], &[1, 0, 1]]);
        let k = right_kernel(&f, &b, 3);
        assert_eq!(k.len(), 1);
        assert!(mat_vec(&f, &b, &k[0]).iter().all(|x| x.is_zero()));
        // empty matrix: kernel is everything
        assert_eq!(right_kernel(&f, &[], 4).len(), 4);
    }

    #[test]
    fn intersection_of_planes() {
        let f = small();
        let u = Subspace::span(&f, &m(&f, &[&[1, 0, 0], &[0, 1, 0]]), 3);
        let w = Subspace::span(&f, &m(&f, &[&[0, 1, 0], &[0, 0, 1]]), 3);
        let i = u.intersection(&f, &w);
        assert_eq!(i, Subspace::span(&f, &m(&f, &[&[0, 1, 0]]), 3));
        let z = Subspace::span(&f, &m(&f, &[&[1, 0, 0]]), 3).intersection(&f, &Subspace::span(&f, &m(&f, &[&[0, 0, 1]]), 3));
        assert_eq!(z.dim(), 0);
        assert_eq!(u.intersection(&f, &Subspace::full(&f, 3)), u);
    }

    #[test]
    fn charpoly_cayley_hamilton_and_roots() {
        let f = small();
        // diag(2, 3) plus a rotation-like block with no eigenvalue in GF(101)?  x^2 + 1 splits iff -1 is a
        // square mod 101 (101 = 1 mod 4, so it does: 10^2 = 100 = -1). Use x^2 - 2 instead: 2 is a
        // non-residue mod 101 (101 = 5 mod 8).
        let a = m(&f, &[&[2, 0, 0, 0], &[0, 3, 0, 0], &[0, 0, 0, 2], &[0, 0, 1, 0]]);
        let cp = charpoly(&f, &a);
        assert_eq!(cp.len(), 5);
        // Cayley-Hamilton: cp(A) = 0
        let mut acc = vec![vec![BigUint::zero(); 4]; 4];
        let mut pw = identity(&f, 4);
        for c in &cp {
            for i in 0..4 {
                for j in 0..4 {
                    acc[i][j] = f.add(&acc[i][j], &f.mul(c, &pw[i][j]));
                }
            }
            pw = mat_mul(&f, &pw, &a);
        }
        assert!(acc.iter().flatten().all(|x| x.is_zero()));
        assert_eq!(roots_in_field(&f, &cp), vec![f.el(2), f.el(3)]);
        let es = eigenspaces_in_field(&f, &a);
        assert_eq!(es.len(), 2);
        for (l, s) in es {
            assert_eq!(s.dim(), 1);
            let v = &s.basis[0];
            let av = mat_vec(&f, &a, v);
            let lv: Vector = v.iter().map(|x| f.mul(x, &l)).collect();
            assert_eq!(av, lv);
        }
    }

    #[test]
    fn roots_with_multiplicity_and_many_roots() {
        let f = small();
        // (x-1)^2 (x-5)(x-7)(x-100)
        let mut p: Poly = vec![f.one()];
        for r in [1u64, 1, 5, 7, 100] {
            let mut q = vec![BigUint::zero(); p.len() + 1];
            for (i, c) in p.iter().enumerate() {
                q[i + 1] = f.add(&q[i + 1], c);
                q[i] = f.sub(&q[i], &f.mul(c, &f.el(r)));
            }
            p = q;
        }
        assert_eq!(roots_in_field(&f, &p), vec![f.el(1), f.el(5), f.el(7), f.el(100)]);
        for r in roots_in_field(&f, &p) {
            assert!(poly_eval(&f, &p, &r).is_zero());
        }
    }

    /// Same machinery in the real field (BLS12-381 Fr, 255 bits): a triangular matrix has its
    /// diagonal as eigenvalues, a companion-like block contributes none when its polynomial is
    /// irreducible, and every reported eigenvector satisfies M v = lambda v.
    #[test]
    fn eigenspaces_in_the_bls12_381_scalar_field() {
        let f = Field::from_hex(crate::BLS12_381_R_HEX);
        let big = |s: &str| crate::hex_to_big(s);
        let d = [big("1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef"), f.el(7), big("73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000000")];
        // upper triangular 3x3 with distinct diagonal d, extended by the block [[0, 5], [1, 0]] (x^2 - 5)
        let z = f.zero();
        let m: Matrix = vec![
            vec![d[0].clone(), f.el(3), f.el(9), z.clone(), z.clone()],
            vec![z.clone(), d[1].clone(), f.el(4), z.clone(), z.clone()],
            vec![z.clone(), z.clone(), d[2].clone(), z.clone(), z.clone()],
            vec![z.clone(), z.clone(), z.clone(), z.clone(), f.el(5)],
            vec![z.clone(), z.clone(), z.clone(), f.one(), z.clone()],
        ];
        let five_is_square = f.pow(&f.el(5), &((&f.p - BigUint::one()) >> 1)) == f.one();
        let es = eigenspaces_in_field(&f, &m);
        let mut want: Vec<El> = d.to_vec();
        if five_is_square {
            // then x^2 - 5 splits and contributes its two roots
            assert_eq!(es.len(), 5);
        } else {
            assert_eq!(es.len(), 3);
            want.sort();
            assert_eq!(es.iter().map(|(l, _)| l.clone()).collect::<Vec<_>>(), want);
        }
        for (l, s) in &es {
            assert_eq!(s.dim(), 1);
            let v = &s.basis[0];
            assert_eq!(mat_vec(&f, &m, v), v.iter().map(|x| f.mul(x, l)).collect::<Vec<_>>());
        }
        // charpoly(M)(lambda) = 0 for each, and det(M) = product of the diagonal times det of the block (-5)
        let cp = charpoly(&f, &m);
        for (l, _) in &es {
            assert!(poly_eval(&f, &cp, l).is_zero());
        }
        let prod = f.mul(&f.mul(&d[0], &d[1]), &d[2]);
        assert_eq!(det(&f, &m), f.mul(&prod, &f.neg(&f.el(5))));
    }
}
