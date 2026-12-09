//! Round-number calculation, ported line by line from the two reference scripts.
//!
//! `current`     = `code/generate_params_poseidon.sage` (the script the hadeshash README says to use
//!                 since 2023-05-02). It adds the Groebner bound of eprint 2023/537 (binomial term).
//! `deprecated`  = `code/calc_round_numbers.py` (marked deprecated in the same README).
//!
//! The reference code works in IEEE double precision (`from math import *`), so this port does
//! too: `math.log(x, b)` is `ln(x) / ln(b)`, `ceil`/`floor` are the libm ones. The comments on each
//! line quote the reference line it ports. The tests check that, for every width used here, the two
//! ceilings that decide the result agree with an exact integer computation, so the outcome does not
//! depend on floating-point rounding. Module `exact` re-does every decision of the current script in
//! integer arithmetic over its whole search space (R_P 1..499, even R_F 4..98).
use num_bigint::BigUint;
use num_traits::{One, ToPrimitive, Zero};

/// `math.log(x, base)` of CPython: `log(x) / log(base)`.
fn log_base(x: f64, base: f64) -> f64 {
    x.ln() / base.ln()
}

/// `float(p)` of CPython for an integer below 2^1024 (correctly rounded), then used inside `log`.
fn big_to_f64(p: &BigUint) -> f64 {
    p.to_f64().expect("prime fits in f64")
}

/// Exact binomial coefficient.
pub fn binomial(n: u64, k: u64) -> BigUint {
    if k > n {
        return BigUint::zero();
    }
    let k = k.min(n - k);
    let mut num = BigUint::one();
    let mut den = BigUint::one();
    for i in 0..k {
        num *= BigUint::from(n - i);
        den *= BigUint::from(i + 1);
    }
    num / den
}

/// `log(binomial(over, under), 2)` as the Sage script evaluates it: the exact integer is converted to
/// a double (a value at or above 2^1024 becomes `inf`), then `math.log(x, 2)`.
///
/// The binomial is built with the multiplicative formula `C(n-k+i, i)`, i = 1..k, whose
/// intermediate values are integers and never decrease, so once one of them has more than 1024
/// bits the final value is at least 2^1024 and the result is `inf` without finishing the product.
fn log2_of_binomial_like_reference(n: u64, k: u64) -> f64 {
    // `under <= over` always holds in the script (over = under + non-negative terms).
    assert!(k <= n, "binomial(over, under) with under > over is not reachable");
    let k = k.min(n - k);
    let mut c = BigUint::one();
    for i in 1..=k {
        c = c * BigUint::from(n - k + i) / BigUint::from(i);
        if c.bits() > 1024 {
            return f64::INFINITY;
        }
    }
    let v = c.to_f64().unwrap_or(f64::INFINITY);
    if v.is_infinite() {
        f64::INFINITY
    } else {
        log_base(v, 2.0)
    }
}

/// The result of `calc_final_numbers_fixed`: `[R_F, R_P, min_sbox_cost, min_size_cost]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoundNumbers {
    pub r_f: u32,
    pub r_p: u32,
    pub sbox_cost: u64,
    pub size_cost: u64,
}

/// The five lower bounds on R_F and the Groebner cost of one evaluation, kept for reporting.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub r_f_1: f64,
    pub r_f_2: f64,
    pub r_f_3: f64,
    pub r_f_4: f64,
    pub r_f_5: f64,
    pub r_f_max: i64,
    /// `cost_gb4` of the current script (`None` for the deprecated script, which has no such term).
    pub cost_gb4: Option<f64>,
}

fn get_sbox_cost(r_f: i64, r_p: i64, _n: i64, t: i64) -> i64 {
    // return int(t * R_F + R_P)
    t * r_f + r_p
}

fn get_size_cost(r_f: i64, r_p: i64, big_n: i64, t: i64) -> i64 {
    // n = ceil(float(N) / t); return int((N * R_F) + (n * R_P))
    let n = (big_n as f64 / t as f64).ceil() as i64;
    big_n * r_f + n * r_p
}

/// Shared port of `find_FD_round_numbers` + `calc_final_numbers_fixed`; `sat` is the script's
/// `sat_inequiv_alpha`. The loop body mutates `R_P_t` exactly as the Python code does: after a
/// satisfying pair is found, `R_P_t` keeps its margin-inflated value for the remaining `R_F_t`
/// of the same outer iteration.
fn find_fd_round_numbers(t: i64, big_n: i64, security_margin: bool, sat: &dyn Fn(i64, i64) -> bool) -> (i64, i64) {
    let mut r_p: i64 = 0;
    let mut r_f: i64 = 0;
    let mut min_cost = f64::INFINITY; // min_cost = float("inf")
    let mut max_cost_rf: i64 = 0;
    // for R_P_t in range(1, 500):
    for r_p_outer in 1..500i64 {
        let mut r_p_t = r_p_outer;
        // for R_F_t in range(4, 100):
        for r_f_outer in 4..100i64 {
            let mut r_f_t = r_f_outer;
            // if R_F_t % 2 == 0:
            if r_f_t % 2 == 0 {
                // if (sat_inequiv(p, t, R_F_t, R_P_t, alpha, M) == True):
                if sat(r_f_t, r_p_t) {
                    // if security_margin == True: R_F_t += 2; R_P_t = int(ceil(float(R_P_t) * 1.075))
                    if security_margin {
                        r_f_t += 2;
                        r_p_t = (r_p_t as f64 * 1.075).ceil() as i64;
                    }
                    // cost = cost_function(R_F_t, R_P_t, N, t)
                    let cost = get_sbox_cost(r_f_t, r_p_t, big_n, t);
                    // if (cost < min_cost) or ((cost == min_cost) and (R_F_t < max_cost_rf)):
                    if (cost as f64) < min_cost || ((cost as f64) == min_cost && r_f_t < max_cost_rf) {
                        r_p = r_p_t;
                        r_f = r_f_t;
                        min_cost = cost as f64;
                        max_cost_rf = r_f;
                    }
                }
            }
        }
    }
    (r_f, r_p)
}

fn finalize(t: i64, big_n: i64, r_f: i64, r_p: i64) -> RoundNumbers {
    RoundNumbers {
        r_f: r_f as u32,
        r_p: r_p as u32,
        sbox_cost: get_sbox_cost(r_f, r_p, big_n, t) as u64,
        size_cost: get_size_cost(r_f, r_p, big_n, t) as u64,
    }
}

pub mod current {
    //! `generate_params_poseidon.sage`, lines "def sat_inequiv_alpha" to "def calc_final_numbers_fixed".
    //! The script reads `FIELD_SIZE` (n, argv[3]) and `NUM_CELLS` (t, argv[4]) as globals.
    use super::*;

    pub fn bounds(p: &BigUint, field_size: i64, t: i64, r_f: i64, r_p: i64, alpha: i64, m: i64) -> Bounds {
        assert!(alpha > 0, "only the x^alpha branch is ported");
        let (tf, mf, af) = (t as f64, m as f64, alpha as f64);
        let (r_ff, r_pf) = (r_f as f64, r_p as f64);
        let log_p_2 = log_base(big_to_f64(p), 2.0); // log(p, 2)
        let log_2_alpha = log_base(2.0, af); // log(2, alpha)

        // R_F_1 = 6 if M <= ((floor(log(p, 2) - ((alpha-1)/2.0))) * (t + 1)) else 10 # Statistical
        let r_f_1 = if mf <= (log_p_2 - ((af - 1.0) / 2.0)).floor() * (tf + 1.0) { 6.0 } else { 10.0 };
        // R_F_2 = 1 + ceil(log(2, alpha) * min(M, FIELD_SIZE)) + ceil(log(t, alpha)) - R_P # Interpolation
        let r_f_2 = 1.0 + (log_2_alpha * (m.min(field_size) as f64)).ceil() + log_base(tf, af).ceil() - r_pf;
        // R_F_3 = (log(2, alpha) * min(M, log(p, 2))) - R_P # Groebner 1
        let r_f_3 = (log_2_alpha * mf.min(log_p_2)) - r_pf;
        // R_F_4 = t - 1 + log(2, alpha) * min(M / float(t + 1), log(p, 2) / float(2)) - R_P # Groebner 2
        let r_f_4 = tf - 1.0 + log_2_alpha * (mf / (tf + 1.0)).min(log_p_2 / 2.0) - r_pf;
        // R_F_5 = (t - 2 + (M / float(2 * log(alpha, 2))) - R_P) / float(t - 1) # Groebner 3
        let r_f_5 = (tf - 2.0 + (mf / (2.0 * log_base(af, 2.0))) - r_pf) / (tf - 1.0);
        // R_F_max = max(ceil(R_F_1), ceil(R_F_2), ceil(R_F_3), ceil(R_F_4), ceil(R_F_5))
        let r_f_max = [r_f_1, r_f_2, r_f_3, r_f_4, r_f_5].iter().map(|x| x.ceil() as i64).max().unwrap();

        // # Addition due to https://eprint.iacr.org/2023/537.pdf
        // r_temp = floor(t / 3.0)
        let r_temp = (tf / 3.0).floor();
        // over = (R_F - 1) * t + R_P + r_temp + r_temp * (R_F / 2.0) + R_P + alpha
        let over = (r_ff - 1.0) * tf + r_pf + r_temp + r_temp * (r_ff / 2.0) + r_pf + af;
        // under = r_temp * (R_F / 2.0) + R_P + alpha
        let under = r_temp * (r_ff / 2.0) + r_pf + af;
        // binom_log = log(binomial(over, under), 2); if binom_log == inf: binom_log = M + 1
        assert!(over.fract() == 0.0 && under.fract() == 0.0 && over >= 0.0 && under >= 0.0);
        let mut binom_log = log2_of_binomial_like_reference(over as u64, under as u64);
        if binom_log == f64::INFINITY {
            binom_log = mf + 1.0;
        }
        // cost_gb4 = ceil(2 * binom_log) # Paper uses 2.3727, we are more conservative here
        let cost_gb4 = (2.0 * binom_log).ceil();
        Bounds { r_f_1, r_f_2, r_f_3, r_f_4, r_f_5, r_f_max, cost_gb4: Some(cost_gb4) }
    }

    /// `sat_inequiv_alpha(p, t, R_F, R_P, alpha, M)`: `return ((R_F >= R_F_max) and (cost_gb4 >= M))`.
    pub fn sat_inequiv_alpha(p: &BigUint, field_size: i64, t: i64, r_f: i64, r_p: i64, alpha: i64, m: i64) -> bool {
        let b = bounds(p, field_size, t, r_f, r_p, alpha, m);
        r_f >= b.r_f_max && b.cost_gb4.unwrap() >= m as f64
    }

    /// `calc_final_numbers_fixed(p, t, alpha, M, security_margin)` with the script's globals
    /// `FIELD_SIZE = field_size`, `NUM_CELLS = t`.
    pub fn calc_final_numbers_fixed(p: &BigUint, field_size: i64, t: i64, alpha: i64, m: i64, security_margin: bool) -> RoundNumbers {
        // N = int(FIELD_SIZE * NUM_CELLS)
        let big_n = field_size * t;
        let (r_f, r_p) = find_fd_round_numbers(t, big_n, security_margin, &|rf, rp| sat_inequiv_alpha(p, field_size, t, rf, rp, alpha, m));
        finalize(t, big_n, r_f, r_p)
    }
}

pub mod deprecated {
    //! `calc_round_numbers.py`, `alpha > 0` branch.
    use super::*;

    pub fn bounds(p: &BigUint, t: i64, r_p: i64, alpha: i64, m: i64) -> Bounds {
        assert!(alpha > 0, "only the x^alpha branch is ported");
        let (tf, mf, af, r_pf) = (t as f64, m as f64, alpha as f64, r_p as f64);
        let log_p_2 = log_base(big_to_f64(p), 2.0);
        let log_2_alpha = log_base(2.0, af);
        // n = ceil(log(p, 2))
        let n = log_p_2.ceil();
        // R_F_1 = 6 if M <= ((floor(log(p, 2) - ((alpha-1)/2.0))) * (t + 1)) else 10 # Statistical
        let r_f_1 = if mf <= (log_p_2 - ((af - 1.0) / 2.0)).floor() * (tf + 1.0) { 6.0 } else { 10.0 };
        // R_F_2 = 1 + ceil(log(2, alpha) * min(M, n)) + ceil(log(t, alpha)) - R_P # Interpolation
        let r_f_2 = 1.0 + (log_2_alpha * mf.min(n)).ceil() + log_base(tf, af).ceil() - r_pf;
        // R_F_3 = 1 + (log(2, alpha) * min(M/float(3), log(p, 2)/float(2))) - R_P # Groebner 1
        let r_f_3 = 1.0 + (log_2_alpha * (mf / 3.0).min(log_p_2 / 2.0)) - r_pf;
        // R_F_4 = t - 1 + min((log(2, alpha) * M) / float(t+1), ((log(2, alpha)*log(p, 2)) / float(2))) - R_P # Groebner 2
        let r_f_4 = tf - 1.0 + ((log_2_alpha * mf) / (tf + 1.0)).min((log_2_alpha * log_p_2) / 2.0) - r_pf;
        // R_F_max = max(ceil(R_F_1), ceil(R_F_2), ceil(R_F_3), ceil(R_F_4))
        let r_f_max = [r_f_1, r_f_2, r_f_3, r_f_4].iter().map(|x| x.ceil() as i64).max().unwrap();
        Bounds { r_f_1, r_f_2, r_f_3, r_f_4, r_f_5: f64::NAN, r_f_max, cost_gb4: None }
    }

    /// `return (R_F >= R_F_max)`
    pub fn sat_inequiv_alpha(p: &BigUint, t: i64, r_f: i64, r_p: i64, alpha: i64, m: i64) -> bool {
        r_f >= bounds(p, t, r_p, alpha, m).r_f_max
    }

    pub fn calc_final_numbers_fixed(p: &BigUint, t: i64, alpha: i64, m: i64, security_margin: bool) -> RoundNumbers {
        // n = ceil(log(p, 2)); N = int(n * t)
        let n = log_base(big_to_f64(p), 2.0).ceil() as i64;
        let big_n = n * t;
        let (r_f, r_p) = find_fd_round_numbers(t, big_n, security_margin, &|rf, rp| sat_inequiv_alpha(p, t, rf, rp, alpha, m));
        finalize(t, big_n, r_f, r_p)
    }
}

/// Exact integer versions of the two ceilings that decide R_P for x^5 at M = 128, used by the
/// tests to show that the floating-point evaluation is not on a rounding edge.
pub mod exact {
    use super::*;

    /// Smallest k with `alpha^k >= 2^e`, equal to `ceil(log(2, alpha) * e)` because
    /// `log_alpha(2) * e` is irrational for alpha not a power of two and e > 0.
    pub fn ceil_log_alpha_of_two_pow(alpha: u32, e: u32) -> u32 {
        let target = BigUint::one() << e;
        let mut k = 0;
        let mut v = BigUint::one();
        while v < target {
            v *= alpha;
            k += 1;
        }
        k
    }

    /// Smallest k with `alpha^k >= t`, the mathematical value of `ceil(log(t, alpha))`.
    pub fn ceil_log_alpha(alpha: u32, t: u32) -> u32 {
        let mut k = 0;
        let mut v: u64 = 1;
        while v < t as u64 {
            v *= alpha as u64;
            k += 1;
        }
        k
    }

    /// Exact form of `ceil(2 * log2(B)) >= M` for integer M: `B^2 > 2^(M-1)`.
    pub fn cost_gb4_at_least(b: &BigUint, m: u32) -> bool {
        (b * b) > (BigUint::one() << (m - 1))
    }

    /// Smallest k with `alpha^k >= x` (x >= 1).
    pub fn ceil_log_alpha_big(alpha: u32, x: &BigUint) -> i64 {
        let mut k = 0;
        let mut v = BigUint::one();
        while &v < x {
            v *= alpha;
            k += 1;
        }
        k
    }

    /// `binomial(n, k)^2 > 2^(m-1)` decided exactly, without building a huge number: the
    /// multiplicative formula `C(n-k+i, i)`, i = 1..k, only passes through integers that never
    /// decrease, so once one of them has more than `m` bits the final value has too and its square
    /// exceeds `2^(m-1)`.
    pub fn binomial_squared_exceeds(n: u64, k: u64, m: u32) -> bool {
        assert!(k <= n);
        let k = k.min(n - k);
        let mut c = BigUint::one();
        for i in 1..=k {
            c = c * BigUint::from(n - k + i) / BigUint::from(i);
            if c.bits() > m as u64 {
                return true;
            }
        }
        cost_gb4_at_least(&c, m)
    }

    /// The integer thresholds behind the five R_F bounds of the current script, for an odd
    /// `alpha` (so no power of `alpha` equals a power of two, and no ceiling sits on an edge).
    pub struct Thresholds {
        pub alpha: u32,
        pub m: u32,
        pub t: i64,
        /// `R_F_1`: 6 or 10
        pub r_f_1: i64,
        /// `1 + ceil(log_alpha(2) * min(M, FIELD_SIZE)) + ceil(log_alpha(t))`; `R_F_2` is this minus `R_P`
        pub r_f_2_base: i64,
        /// smallest k with `alpha^k >= 2^M` (or `>= p` when `M > log2(p)`): `R_F_3 <= R_F` iff `R_F + R_P >= k`
        pub k3: i64,
        /// `R_F_4 <= R_F` iff `(R_F + R_P - t + 1) * mult4 >= k4`
        pub mult4: i64,
        pub k4: i64,
        /// smallest k with `alpha^k >= 2^M`: `R_F_5 <= R_F` iff `2 * (R_F * (t - 1) + R_P - t + 2) >= k5`
        pub k5: i64,
    }

    impl Thresholds {
        pub fn new(p: &BigUint, field_size: u32, t: u32, alpha: u32, m: u32) -> Self {
            assert!(alpha % 2 == 1 && alpha > 1 && t >= 2);
            let bits = p.bits() as u32; // 2^(bits-1) < p < 2^bits for an odd prime
            let two_m = BigUint::one() << m;
            let k_m = ceil_log_alpha_big(alpha, &two_m);
            // R_F_1 = 6 if M <= floor(log2(p) - (alpha-1)/2) * (t+1) else 10; (alpha-1)/2 is an integer
            let r_f_1 = if (m as i64) <= ((bits - 1) as i64 - ((alpha - 1) / 2) as i64) * (t as i64 + 1) { 6 } else { 10 };
            // R_F_2 = 1 + ceil(log_alpha(2) * min(M, FIELD_SIZE)) + ceil(log_alpha(t)) - R_P
            let r_f_2_base = 1 + ceil_log_alpha_of_two_pow(alpha, m.min(field_size)) as i64 + ceil_log_alpha(alpha, t) as i64;
            // R_F_3 = log_alpha(2) * min(M, log2(p)) - R_P; M <= bits-1 < log2(p) picks M, else log2(p)
            let k3 = if m <= bits - 1 { k_m } else { ceil_log_alpha_big(alpha, p) };
            // R_F_4 = t - 1 + log_alpha(2) * min(M / (t+1), log2(p) / 2) - R_P.
            // M/(t+1) < log2(p)/2  iff  2^(2M) < p^(t+1).
            let (mult4, k4) = if (BigUint::one() << (2 * m)) < p.pow(t + 1) { (t as i64 + 1, k_m) } else { (2, ceil_log_alpha_big(alpha, p)) };
            // R_F_5 = (t - 2 + M / (2 * log2(alpha)) - R_P) / (t - 1)
            Thresholds { alpha, m, t: t as i64, r_f_1, r_f_2_base, k3, mult4, k4, k5: k_m }
        }

        /// `R_F >= max(ceil(R_F_1), .., ceil(R_F_5))`, exactly.
        pub fn five_bounds_hold(&self, r_f: i64, r_p: i64) -> bool {
            r_f >= self.r_f_1
                && r_f >= self.r_f_2_base - r_p
                && r_f + r_p >= self.k3
                && (r_f + r_p - self.t + 1) * self.mult4 >= self.k4
                && 2 * (r_f * (self.t - 1) + r_p - self.t + 2) >= self.k5
        }

        /// `cost_gb4 >= M`, exactly (the eprint 2023/537 binomial term). `R_F` must be even.
        pub fn binomial_term_holds(&self, r_f: i64, r_p: i64) -> bool {
            assert!(r_f % 2 == 0);
            let r_temp = self.t / 3;
            let over = (r_f - 1) * self.t + r_p + r_temp + r_temp * (r_f / 2) + r_p + self.alpha as i64;
            let under = r_temp * (r_f / 2) + r_p + self.alpha as i64;
            binomial_squared_exceeds(over as u64, under as u64, self.m)
        }

        /// `sat_inequiv_alpha` of the current script, exactly.
        pub fn sat(&self, r_f: i64, r_p: i64) -> bool {
            self.five_bounds_hold(r_f, r_p) && self.binomial_term_holds(r_f, r_p)
        }
    }

    /// `int(ceil(float(R_P) * 1.075))` as an exact rational: `ceil(R_P * 1075 / 1000)`.
    pub fn with_margin_r_p(r_p: i64) -> i64 {
        (r_p * 1075 + 999) / 1000
    }

    /// A point where the five R_F bounds hold and the binomial term alone rejects.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct BindingPoint {
        pub t: u32,
        pub r_f: i64,
        pub r_p: i64,
        /// S-box cost `t * (R_F + 2) + ceil(R_P * 1.075)` this point would have with the margin
        pub cost_with_margin: i64,
    }

    /// Result of scanning one width over the script's search space.
    #[derive(Clone, Debug)]
    pub struct WidthScan {
        pub t: u32,
        /// the round numbers the search returns (with margin) and their S-box cost
        pub chosen: RoundNumbers,
        /// nominal grid: R_P in 1..=499, even R_F in 4..=98
        pub grid_points: u64,
        pub grid_binding: Vec<BindingPoint>,
        /// points where the float decision of the port differs from the exact one (must be 0)
        pub grid_float_mismatches: u64,
        /// every (R_F, R_P) the search loop really evaluates, including the larger R_P values it
        /// reaches because `R_P_t` keeps its inflated value inside one outer iteration
        pub visited_points: u64,
        pub visited_max_r_p: i64,
        pub visited_binding: Vec<BindingPoint>,
        pub visited_float_mismatches: u64,
        /// the search run with the exact predicate returns the same numbers
        pub exact_search: RoundNumbers,
    }

    /// Scans the whole search space of `find_FD_round_numbers` for one width, in exact integer
    /// arithmetic, and compares every decision with the floating-point port.
    pub fn scan_width(p: &BigUint, field_size: u32, t: u32, alpha: u32, m: u32) -> WidthScan {
        let th = Thresholds::new(p, field_size, t, alpha, m);
        let (fs, ti, ai, mi) = (field_size as i64, t as i64, alpha as i64, m as i64);
        let chosen = super::current::calc_final_numbers_fixed(p, fs, ti, ai, mi, true);
        let point = |r_f: i64, r_p: i64| BindingPoint { t, r_f, r_p, cost_with_margin: ti * (r_f + 2) + with_margin_r_p(r_p) };
        let float_sat = |r_f: i64, r_p: i64| {
            let b = super::current::bounds(p, fs, ti, r_f, r_p, ai, mi);
            (r_f >= b.r_f_max, b.cost_gb4.unwrap() >= m as f64)
        };
        let mut s = WidthScan {
            t,
            chosen,
            grid_points: 0,
            grid_binding: vec![],
            grid_float_mismatches: 0,
            visited_points: 0,
            visited_max_r_p: 0,
            visited_binding: vec![],
            visited_float_mismatches: 0,
            exact_search: chosen,
        };
        for r_p in 1..500i64 {
            for r_f in (4..100i64).step_by(2) {
                s.grid_points += 1;
                let (five, binom) = (th.five_bounds_hold(r_f, r_p), th.binomial_term_holds(r_f, r_p));
                if float_sat(r_f, r_p) != (five, binom) {
                    s.grid_float_mismatches += 1;
                }
                if five && !binom {
                    s.grid_binding.push(point(r_f, r_p));
                }
            }
        }
        // the loop as the script runs it, with the exact predicate, recording what it evaluates
        let visited = std::cell::RefCell::new(Vec::<(i64, i64)>::new());
        let big_n = fs * ti;
        let (r_f, r_p) = super::find_fd_round_numbers(ti, big_n, true, &|rf, rp| {
            visited.borrow_mut().push((rf, rp));
            th.sat(rf, rp)
        });
        s.exact_search = super::finalize(ti, big_n, r_f, r_p);
        for (r_f, r_p) in visited.into_inner() {
            s.visited_points += 1;
            s.visited_max_r_p = s.visited_max_r_p.max(r_p);
            let (five, binom) = (th.five_bounds_hold(r_f, r_p), th.binomial_term_holds(r_f, r_p));
            if float_sat(r_f, r_p) != (five, binom) {
                s.visited_float_mismatches += 1;
            }
            if five && !binom {
                s.visited_binding.push(point(r_f, r_p));
            }
        }
        s
    }
}

/// `R_P` rounded up to the next multiple of `t`: the convention behind the BN254 round numbers that
/// circomlib and `Parameters::Bn254X5` use (checked in the tests against the published list).
pub fn round_up_to_multiple(r_p: u32, t: u32) -> u32 {
    r_p.div_ceil(t) * t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{hex_to_big, BLS12_381_R_HEX, BN254_R_HEX};

    /// Partial rounds of `Parameters::Bn254X5` for t = 2..13, as documented in solana-poseidon 5.0.1
    /// (`src/lib.rs`, doc comment of `Bn254X5`) and implemented by light-poseidon / circomlib.
    const BN254_CIRCOM_RP: [u32; 12] = [56, 57, 56, 60, 60, 63, 64, 63, 60, 66, 60, 65];

    #[test]
    fn current_script_bls12_381_table() {
        let p = hex_to_big(BLS12_381_R_HEX);
        assert_eq!(p.bits(), 255);
        for t in 2..=13i64 {
            let r = current::calc_final_numbers_fixed(&p, 255, t, 5, 128, true);
            let expect_rp = if t <= 5 { 56 } else { 57 };
            assert_eq!((r.r_f, r.r_p), (8, expect_rp), "t={t}");
            assert_eq!(r.sbox_cost, (8 * t + expect_rp as i64) as u64);
        }
    }

    #[test]
    fn deprecated_script_bls12_381_table() {
        let p = hex_to_big(BLS12_381_R_HEX);
        for t in 2..=13i64 {
            let r = deprecated::calc_final_numbers_fixed(&p, t, 5, 128, true);
            let expect_rp = if t <= 5 { 56 } else { 57 };
            assert_eq!((r.r_f, r.r_p), (8, expect_rp), "t={t}");
            let r0 = deprecated::calc_final_numbers_fixed(&p, t, 5, 128, false);
            assert_eq!((r0.r_f, r0.r_p), (6, if t <= 5 { 52 } else { 53 }), "t={t} no margin");
        }
    }

    #[test]
    fn without_margin_current() {
        let p = hex_to_big(BLS12_381_R_HEX);
        for t in 2..=13i64 {
            let r = current::calc_final_numbers_fixed(&p, 255, t, 5, 128, false);
            assert_eq!((r.r_f, r.r_p), (6, if t <= 5 { 52 } else { 53 }), "t={t}");
        }
    }

    /// The published BN254 numbers (and the legacy BLS12-381 instances 57 at t=3, 60 at t=5) are the
    /// port's result rounded up to a multiple of t.
    #[test]
    fn legacy_numbers_are_the_port_result_rounded_up_to_a_multiple_of_t() {
        let bn = hex_to_big(BN254_R_HEX);
        assert_eq!(bn.bits(), 254);
        let bls = hex_to_big(BLS12_381_R_HEX);
        for t in 2..=13u32 {
            let r_bn = current::calc_final_numbers_fixed(&bn, 254, t as i64, 5, 128, true);
            assert_eq!(r_bn.r_f, 8);
            assert_eq!(round_up_to_multiple(r_bn.r_p, t), BN254_CIRCOM_RP[t as usize - 2], "BN254 t={t}");
            let r_bls = current::calc_final_numbers_fixed(&bls, 255, t as i64, 5, 128, true);
            assert_eq!(r_bls.r_p, r_bn.r_p, "same result of the port for both primes at t={t}");
        }
        // hadeshash poseidonperm_x5_255_3.sage has R_P = 57, poseidonperm_x5_255_5.sage has R_P = 60
        assert_eq!(round_up_to_multiple(56, 3), 57);
        assert_eq!(round_up_to_multiple(56, 5), 60);
    }

    /// The result is decided by R_F_2 (interpolation bound). Its two ceilings agree with exact
    /// integer arithmetic for every width in range, so no floating-point edge is involved.
    #[test]
    fn deciding_ceilings_match_exact_integer_arithmetic() {
        let p = hex_to_big(BLS12_381_R_HEX);
        assert_eq!(exact::ceil_log_alpha_of_two_pow(5, 128), 56);
        assert_eq!((log_base(2.0, 5.0) * 128.0).ceil() as u32, 56);
        for t in 2..=13u32 {
            let float = log_base(t as f64, 5.0).ceil() as u32;
            assert_eq!(float, exact::ceil_log_alpha(5, t), "t={t}");
            // without margin: R_F = 6, and R_P is the smallest value with R_F_2 <= 6
            let rp_min = 1 + 56 + exact::ceil_log_alpha(5, t) - 6;
            let b_ok = current::bounds(&p, 255, t as i64, 6, rp_min as i64, 5, 128);
            let b_bad = current::bounds(&p, 255, t as i64, 6, rp_min as i64 - 1, 5, 128);
            assert!(b_ok.r_f_max <= 6 && b_bad.r_f_max > 6, "t={t}");
            // R_F_2 is the binding bound: the other four are strictly below it
            assert_eq!(b_ok.r_f_2, 6.0);
            for other in [b_ok.r_f_3, b_ok.r_f_4, b_ok.r_f_5] {
                assert!(other.ceil() < 6.0, "t={t} other bound {other}");
            }
            assert_eq!(b_ok.r_f_1, 6.0);
            // margin: ceil(rp_min * 1.075)
            let with_margin = (rp_min as f64 * 1.075).ceil() as u32;
            assert_eq!(with_margin, if t <= 5 { 56 } else { 57 });
            // exact: rp_min * 1075 / 1000 rounded up
            assert_eq!((rp_min * 1075).div_ceil(1000), with_margin);
        }
    }

    /// The eprint 2023/537 binomial term over the script's whole search space (R_P 1..499, even
    /// R_F 4..98, plus every point the loop really evaluates), in exact integer arithmetic.
    /// It does bind at some points, all of them far from the optimum: each one costs more S-boxes
    /// than the chosen round numbers, so the 56/57 table does not depend on it.
    #[test]
    fn groebner_2023_537_term_whole_search_space_exact() {
        let p = hex_to_big(BLS12_381_R_HEX);
        let (mut grid_total, mut grid_binding, mut visited_total, mut visited_binding) = (0u64, 0usize, 0u64, 0usize);
        let mut first: Option<exact::BindingPoint> = None;
        let mut cheapest: Option<exact::BindingPoint> = None;
        for t in 2..=13u32 {
            let s = exact::scan_width(&p, 255, t, 5, 128);
            assert_eq!(s.grid_points, 499 * 48, "t={t}");
            assert_eq!(s.grid_float_mismatches, 0, "t={t}: the float port and the exact arithmetic disagree on the grid");
            assert_eq!(s.visited_float_mismatches, 0, "t={t}: the float port and the exact arithmetic disagree on a visited point");
            assert_eq!(s.exact_search, s.chosen, "t={t}: the search with the exact predicate must return the same numbers");
            assert_eq!((s.chosen.r_f, s.chosen.r_p), (8, if t <= 5 { 56 } else { 57 }));
            let opt = s.chosen.sbox_cost as i64;
            for b in s.grid_binding.iter().chain(s.visited_binding.iter()) {
                assert!(b.cost_with_margin > opt, "t={t}: binding point R_F={} R_P={} costs {} <= optimum {opt}", b.r_f, b.r_p, b.cost_with_margin);
                // near the optimum (the no-margin optimum is R_F = 6, R_P = 52 or 53) nothing binds
                assert!(b.r_f >= 20, "t={t}: a binding point with R_F={} would be near the optimum", b.r_f);
            }
            let min = s.grid_binding.iter().chain(s.visited_binding.iter()).map(|b| b.cost_with_margin).min();
            println!(
                "BINOMIAL t={t:>2}: grid {} points, {} binding; loop visits {} points (largest R_P {}), {} binding; optimum cost {opt}; cheapest binding cost {}",
                s.grid_points,
                s.grid_binding.len(),
                s.visited_points,
                s.visited_max_r_p,
                s.visited_binding.len(),
                min.map(|x| x.to_string()).unwrap_or_else(|| "none".into())
            );
            grid_total += s.grid_points;
            grid_binding += s.grid_binding.len();
            visited_total += s.visited_points;
            visited_binding += s.visited_binding.len();
            for b in &s.grid_binding {
                if first.is_none() {
                    first = Some(*b);
                }
                if cheapest.map(|c| b.cost_with_margin < c.cost_with_margin).unwrap_or(true) {
                    cheapest = Some(*b);
                }
            }
        }
        println!("BINOMIAL total t=2..13: nominal grid {grid_total} points, {grid_binding} where the five R_F bounds hold and the binomial term alone rejects; the search loop evaluates {visited_total} points, {visited_binding} of them binding; first on the grid {first:?}; cheapest on the grid {cheapest:?}; every binding point costs more than the chosen optimum; float port == exact arithmetic at every point");
        assert!(grid_binding > 0, "the binomial term must bind somewhere on the grid");
    }

    #[test]
    fn exact_helpers() {
        for r_p in 1..=20000i64 {
            assert_eq!(exact::with_margin_r_p(r_p), (r_p as f64 * 1.075).ceil() as i64, "R_P={r_p}");
        }
        assert!(exact::binomial_squared_exceeds(200, 100, 128));
        for (n, k) in [(10u64, 3u64), (70, 35), (66, 33), (68, 34), (124, 58), (40, 2)] {
            assert_eq!(exact::binomial_squared_exceeds(n, k, 128), exact::cost_gb4_at_least(&binomial(n, k), 128), "C({n},{k})");
        }
        assert_eq!(exact::ceil_log_alpha_big(5, &(BigUint::one() << 128u32)), 56);
    }

    #[test]
    fn binomial_small() {
        assert_eq!(binomial(10, 3), BigUint::from(120u32));
        assert_eq!(binomial(124, 58), binomial(124, 66));
        assert_eq!(binomial(5, 0), BigUint::one());
        assert_eq!(binomial(3, 5), BigUint::zero());
    }
}
