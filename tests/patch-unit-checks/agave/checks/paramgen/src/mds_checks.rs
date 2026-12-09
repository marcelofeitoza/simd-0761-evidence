//! MDS matrix checks.
//!
//! Ported from `generate_params_poseidon.sage`: `generate_vectorspace`, `subspace_times_matrix`,
//! `algorithm_1`, `algorithm_2`, `algorithm_3`, and the GF(p) branch of `generate_matrix`
//! (sample, test, resample from the same Grain stream until all three algorithms accept).
//! These are the subspace-trail tests of Grassi, Rechberger, Schofnegger, "Proving Resistance
//! Against Infinitely Long Subspace Trails" (the paper the script implements), for one S-box per
//! partial round (`s = 1` in the script).
//!
//! Added here, not in the reference script (which relies on the Cauchy construction for them):
//! `invertible` (det != 0), `cauchy_preconditions` (x distinct, y distinct, x_i + y_j != 0, and
//! every entry equals `(x_i + y_j)^-1`), and `all_square_minors_nonzero` (the MDS property checked
//! directly, exhaustively).
use crate::field::{El, Field};
use crate::grain::{create_mds_p, CauchySample, Grain};
use crate::linalg::*;
use num_bigint::BigUint;
use num_traits::{One, Zero};

/// `generate_vectorspace(round_num, M, M_round, NUM_CELLS)` with `s = 1`.
/// `m_round[k] = M^(k+1)`.
pub fn generate_vectorspace(f: &Field, round_num: usize, m_round: &[Matrix], t: usize) -> Subspace {
    let s = 1;
    if round_num == 0 {
        return Subspace::full(f, t);
    }
    if round_num == 1 {
        // V.subspace(V.basis()[s:])
        let id = identity(f, t);
        return Subspace::span(f, &id[s..], t);
    }
    // mat_temp rows: for i in range(0, round_num-1): for j in range(0, s): M_round[i].rows()[j][s:]
    let mut mat_temp: Vec<Vector> = vec![];
    for mr in m_round.iter().take(round_num - 1) {
        for j in 0..s {
            mat_temp.push(mr[j][s..].to_vec());
        }
    }
    // r_k = mat_temp.right_kernel(); extended with s leading zeros
    let r_k = right_kernel(f, &mat_temp, t - s);
    let extended: Vec<Vector> = r_k
        .into_iter()
        .map(|v| {
            let mut e = vec![BigUint::zero(); s];
            e.extend(v);
            e
        })
        .collect();
    Subspace::span(f, &extended, t)
}

/// Result of one of the three algorithms: `(secure, code)`; `code` is the script's failure code for
/// algorithm 1 (1, 2 or 3) and 0 otherwise.
pub type CheckResult = (bool, u8);

/// `algorithm_1(M, NUM_CELLS)`.
pub fn algorithm_1(f: &Field, m: &Matrix) -> CheckResult {
    let t = m.len();
    let s = 1;
    // r = floor((t - s) / float(s))
    let r = (t - s) / s;
    // M_round = [M^(j+1) for j in range(0, t+1)]
    let mut m_round: Vec<Matrix> = Vec::with_capacity(t + 1);
    let mut cur = m.clone();
    for _ in 0..=t {
        m_round.push(cur.clone());
        cur = mat_mul(f, &cur, m);
    }
    for i in 1..=r {
        let mat_test = &m_round[i - 1]; // M^i
        // mat_target = circulant([entry, 0, ..., 0]) = entry * I; fail if M^i is that scalar matrix
        let entry = &mat_test[0][0];
        let is_scalar = (0..t).all(|a| (0..t).all(|b| if a == b { &mat_test[a][b] == entry } else { mat_test[a][b].is_zero() }));
        if is_scalar {
            return (false, 1);
        }
        let s_space = generate_vectorspace(f, i, &m_round, t);
        // intersection of S with every eigenspace whose eigenvalue is in F
        let mut basis_vectors: Vec<Vector> = vec![];
        for (_lambda, eig) in eigenspaces_in_field(f, mat_test) {
            let inter = s_space.intersection(f, &eig);
            basis_vectors.extend(inter.basis);
        }
        let is_space = Subspace::span(f, &basis_vectors, t);
        // if IS.dimension() >= 1 and IS != V: return [False, 2]
        if is_space.dim() >= 1 && is_space.dim() != t {
            return (false, 2);
        }
        // for j in range(1, i+1): if S == subspace_times_matrix(S, M^j, t): return [False, 3]
        for j in 1..=i {
            let s_mat_mul = s_space.times_matrix(f, &m_round[j - 1]);
            if s_space == s_mat_mul {
                return (false, 3);
            }
        }
    }
    (true, 0)
}

/// `algorithm_2(M, NUM_CELLS)` with `s = 1` (so `I = [0]` and the only non-empty subset is `[0]`).
pub fn algorithm_2(f: &Field, m: &Matrix) -> CheckResult {
    let t = m.len();
    let s = 1;
    let id = identity(f, t);
    // I_powerset = list(powerset(range(0, s)))[1:]
    let i_powerset: Vec<Vec<usize>> = (1usize..(1 << s)).map(|mask| (0..s).filter(|b| mask & (1 << b) != 0).collect()).collect();
    for i_s in i_powerset {
        let mut test_next = false;
        let mut new_basis: Vec<Vector> = i_s.iter().map(|&l| id[l].clone()).collect();
        let mut is_space = Subspace::span(f, &new_basis, t);
        for row in id.iter().take(t).skip(s) {
            new_basis.push(row.clone());
        }
        let full_iota_space = Subspace::span(f, &new_basis, t);
        for &l in &i_s {
            let mut v = id[l].clone();
            loop {
                let delta = is_space.dim();
                v = mat_vec(f, m, &v);
                let mut b = is_space.basis.clone();
                b.push(v.clone());
                is_space = Subspace::span(f, &b, t);
                if is_space.dim() == t || is_space.intersection(f, &full_iota_space) != is_space {
                    test_next = true;
                    break;
                }
                if is_space.dim() <= delta {
                    break;
                }
            }
            if test_next {
                break;
            }
        }
        if test_next {
            continue;
        }
        return (false, 0);
    }
    (true, 0)
}

/// `algorithm_3(M, NUM_CELLS)`: `algorithm_2(M^r)` for r = 2 .. 4t.
pub fn algorithm_3(f: &Field, m: &Matrix) -> CheckResult {
    let t = m.len();
    let l = 4 * t;
    let mut pw = mat_mul(f, m, m); // M^2
    for _r in 2..=l {
        if !algorithm_2(f, &pw).0 {
            return (false, 0);
        }
        pw = mat_mul(f, &pw, m);
    }
    (true, 0)
}

#[derive(Clone, Debug)]
pub struct GeneratedMatrix {
    pub sample: CauchySample,
    /// How many Cauchy matrices were drawn; 1 means the first one passed all three algorithms.
    pub samples_drawn: u32,
    pub algorithm_1: CheckResult,
    pub algorithm_2: CheckResult,
    pub algorithm_3: CheckResult,
}

/// `generate_matrix(FIELD = 1, FIELD_SIZE, NUM_CELLS)`.
pub fn generate_matrix(g: &mut Grain, f: &Field, n: u64, t: usize) -> GeneratedMatrix {
    let mut samples_drawn = 0;
    loop {
        let sample = create_mds_p(g, f, n, t);
        samples_drawn += 1;
        let r1 = algorithm_1(f, &sample.m);
        let r2 = algorithm_2(f, &sample.m);
        let r3 = algorithm_3(f, &sample.m);
        if r1.0 && r2.0 && r3.0 {
            return GeneratedMatrix { sample, samples_drawn, algorithm_1: r1, algorithm_2: r2, algorithm_3: r3 };
        }
    }
}

// ----------------------------- additional checks (not in the reference script) -----------------------------

pub fn invertible(f: &Field, m: &Matrix) -> bool {
    !det(f, m).is_zero()
}

/// The hypotheses of the Cauchy determinant theorem, plus entry-by-entry reconstruction.
/// With them every square submatrix of `M` is itself a Cauchy matrix with non-zero determinant,
/// i.e. `M` is MDS.
pub fn cauchy_preconditions(f: &Field, c: &CauchySample) -> bool {
    let t = c.xs.len();
    let distinct = |v: &[El]| {
        let mut s = v.to_vec();
        s.sort();
        s.windows(2).all(|w| w[0] != w[1])
    };
    if !distinct(&c.xs) || !distinct(&c.ys) {
        return false;
    }
    for i in 0..t {
        for j in 0..t {
            let s = f.add(&c.xs[i], &c.ys[j]);
            if s.is_zero() || f.mul(&s, &c.m[i][j]) != BigUint::one() {
                return false;
            }
        }
    }
    true
}

/// Closed form of the Cauchy determinant for `M[i][j] = 1 / (x_i + y_j)`:
/// `prod_{i<j} (x_j - x_i)(y_j - y_i) / prod_{i,j} (x_i + y_j)`.
pub fn cauchy_determinant(f: &Field, c: &CauchySample) -> El {
    let t = c.xs.len();
    let mut num = f.one();
    let mut den = f.one();
    for i in 0..t {
        for j in 0..t {
            den = f.mul(&den, &f.add(&c.xs[i], &c.ys[j]));
            if i < j {
                num = f.mul(&num, &f.sub(&c.xs[j], &c.xs[i]));
                num = f.mul(&num, &f.sub(&c.ys[j], &c.ys[i]));
            }
        }
    }
    f.mul(&num, &f.inv(&den))
}

/// Direct MDS test: every square submatrix (all row subsets x all column subsets of equal size)
/// has non-zero determinant. Returns the number of submatrices tested, or `None` on a singular one.
/// The count is `C(2t, t) - 1`.
pub fn all_square_minors_nonzero(f: &Field, m: &Matrix) -> Option<u64> {
    let t = m.len();
    let mut tested = 0u64;
    for rmask in 1u32..(1 << t) {
        let rows: Vec<usize> = (0..t).filter(|i| rmask & (1 << i) != 0).collect();
        for cmask in 1u32..(1 << t) {
            if cmask.count_ones() != rmask.count_ones() {
                continue;
            }
            let cols: Vec<usize> = (0..t).filter(|i| cmask & (1 << i) != 0).collect();
            let sub: Matrix = rows.iter().map(|&i| cols.iter().map(|&j| m[i][j].clone()).collect()).collect();
            if det(f, &sub).is_zero() {
                return None;
            }
            tested += 1;
        }
    }
    Some(tested)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small() -> Field {
        Field::new(BigUint::from(10007u32))
    }
    fn mat(f: &Field, rows: &[&[u64]]) -> Matrix {
        rows.iter().map(|r| r.iter().map(|&x| f.el(x)).collect()).collect()
    }

    /// A scalar matrix is rejected by algorithm 1 with code 1 (first branch).
    #[test]
    fn algorithm_1_rejects_scalar_matrix() {
        let f = small();
        let m = mat(&f, &[&[3, 0, 0], &[0, 3, 0], &[0, 0, 3]]);
        assert_eq!(algorithm_1(&f, &m), (false, 1));
    }

    /// A matrix with an invariant subspace inside {x_0 = 0}: the vector e_2 is an eigenvector that
    /// never activates the S-box position. Algorithm 1 must reject it (code 2), and algorithm 2
    /// must reject a matrix for which e_0 is not a cyclic vector.
    #[test]
    fn rejects_matrices_with_an_inactive_invariant_subspace() {
        let f = small();
        // column 2 = 5 * e_2  =>  M e_2 = 5 e_2, and e_2 has x_0 = 0
        let m = mat(&f, &[&[1, 2, 0], &[3, 4, 0], &[6, 7, 5]]);
        let r1 = algorithm_1(&f, &m);
        assert!(!r1.0, "algorithm 1 must reject, got {r1:?}");
        assert_eq!(r1.1, 2);
        // block diagonal: e_0 only ever reaches span(e_0, e_1)
        let m2 = mat(&f, &[&[1, 2, 0], &[3, 4, 0], &[0, 0, 5]]);
        assert!(!algorithm_2(&f, &m2).0);
        assert!(!algorithm_3(&f, &m2).0);
    }

    /// The cyclic shift has M^3 = I, so e_0 is not cyclic for M^3: algorithm 3 rejects it (algorithm 2
    /// alone accepts). A matrix that maps {x_0 = 0} to itself is rejected by algorithm 1.
    #[test]
    fn rejects_cyclic_shift_and_invariant_hyperplane() {
        let f = small();
        let m = mat(&f, &[&[0, 0, 1], &[1, 0, 0], &[0, 1, 0]]);
        assert!(algorithm_2(&f, &m).0);
        assert!(!algorithm_3(&f, &m).0);
        // first row (2, 0, 0): the hyperplane {x_0 = 0} is invariant
        let h = mat(&f, &[&[2, 0, 0], &[1, 1, 1], &[1, 1, 2]]);
        let r = algorithm_1(&f, &h);
        assert!(!r.0 && (r.1 == 2 || r.1 == 3), "got {r:?}");
    }

    #[test]
    fn minors_and_cauchy_formula() {
        let f = small();
        let xs: Vec<El> = [1u64, 2, 3].iter().map(|&x| f.el(x)).collect();
        let ys: Vec<El> = [10u64, 20, 30].iter().map(|&x| f.el(x)).collect();
        let m: Matrix = xs.iter().map(|x| ys.iter().map(|y| f.inv(&f.add(x, y))).collect()).collect();
        let c = CauchySample { xs, ys, m: m.clone() };
        assert!(cauchy_preconditions(&f, &c));
        assert_eq!(cauchy_determinant(&f, &c), det(&f, &m));
        assert_eq!(all_square_minors_nonzero(&f, &m), Some(19)); // C(6,3) - 1
        // a matrix with a zero entry is not MDS
        let bad = mat(&f, &[&[1, 0], &[1, 1]]);
        assert_eq!(all_square_minors_nonzero(&f, &bad), None);
    }
}

/// Singularity test by cross-multiplication elimination (no field inversions), used by the
/// exhaustive minor check where only "zero or not" matters.
pub fn is_singular(f: &Field, m: &Matrix) -> bool {
    let n = m.len();
    let mut a = m.clone();
    for c in 0..n {
        let Some(pr) = (c..n).find(|&i| !a[i][c].is_zero()) else { return true };
        a.swap(c, pr);
        let piv = a[c][c].clone();
        for i in c + 1..n {
            if a[i][c].is_zero() {
                continue;
            }
            let fi = a[i][c].clone();
            for j in c + 1..n {
                let lhs = &a[i][j] * &piv;
                let rhs = (&fi * &a[c][j]) % &f.p;
                a[i][j] = (lhs + &f.p - rhs) % &f.p;
            }
            a[i][c] = BigUint::zero();
        }
    }
    false
}

/// Same test as `all_square_minors_nonzero`, split over `threads` OS threads (row subsets are
/// partitioned by `rmask % threads`). Returns the number of submatrices tested or `None`.
pub fn all_square_minors_nonzero_parallel(f: &Field, m: &Matrix, threads: u32) -> Option<u64> {
    let t = m.len();
    let results: Vec<Option<u64>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|w| {
                scope.spawn(move || {
                    let mut tested = 0u64;
                    for rmask in (1u32..(1 << t)).filter(|r| r % threads == w) {
                        let rows: Vec<usize> = (0..t).filter(|i| rmask & (1 << i) != 0).collect();
                        for cmask in 1u32..(1 << t) {
                            if cmask.count_ones() != rmask.count_ones() {
                                continue;
                            }
                            let sub: Matrix = rows
                                .iter()
                                .map(|&i| (0..t).filter(|j| cmask & (1 << j) != 0).map(|j| m[i][j].clone()).collect())
                                .collect();
                            if is_singular(f, &sub) {
                                return None;
                            }
                            tested += 1;
                        }
                    }
                    Some(tested)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut total = 0;
    for r in results {
        total += r?;
    }
    Some(total)
}

/// `C(2t, t) - 1`, the number of square submatrices of a t x t matrix.
pub fn square_submatrix_count(t: u64) -> u64 {
    use num_traits::ToPrimitive;
    crate::rounds::binomial(2 * t, t).to_u64().unwrap() - 1
}
