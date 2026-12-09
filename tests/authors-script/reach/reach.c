// reach.c: how many rounds each published attack formula reaches against Poseidon x^5 over the BLS12-381 scalar field
// (log2 p = 254.86, 255-bit), 128-bit target, and how much is left, for widths t = 2 to 13.
// Every formula is the paper's own; the source and the equation are named at each function.
// Second version (2026-12-08): t = 2 gets a 1-round skip (Bariant et al. skip the second round only for t >= 3); the EF
// sensitivity reports both EF sources and the 2026/150 table inconsistency; the survey's and 2025/1916's cost models are added.
// Build: cc -O2 -o reach reach.c -lm      Run: ./reach            (no input; prints tables)
#include <math.h>
#include <stdio.h>
#include <string.h>

static const double LOG2P = 254.857089413;  // log2 of r = 0x73eda753...00000001
static const double M = 128.0;              // security target in bits
static const double A = 5.0;                // S-box degree alpha
static double l2(double x) { return log(x) / log(2.0); }
static double l5(double x) { return log(x) / log(5.0); }
static double lbin(double n, double k) { return (lgamma(n + 1) - lgamma(k + 1) - lgamma(n - k + 1)) / log(2.0); } // log2 C(n,k), small n
static double lbin_big(double l2n, int k) { // log2 C(N,k) for N = 2^l2n >> k
  double s = 0; for (int i = 0; i < k; i++) s += l2n + l2(1.0 - i / pow(2.0, l2n)); return s - lgamma(k + 1) / log(2.0); }

// [P19] Poseidon paper, ePrint 2019/458, Sect. 5.5.1 Eq. (3): rounds the interpolation attack reaches.
static int p19_interp_reach(int t) { return (int)ceil(log(2) / log(A) * fmin(M, LOG2P)) + (int)ceil(l5(t) - 1e-12); }
// [P19] Eq. (4), first two Groebner conditions: an attack works if RF+RP <= the bound.
static double p19_gb1(int t) { (void)t; return log(2) / log(A) * fmin(M, LOG2P); }
static double p19_gb2(int t) { return t - 1 + log(2) / log(A) * fmin(M / (t + 1), LOG2P / 2); }
// [script] generate_params_poseidon.sage R_F_5 ("Groebner 3"): secure iff RF >= (t-2 + M/(2 log2 alpha) - RP)/(t-1),
// i.e. the attack needs (t-1)RF + RP < t - 2 + M/(2 log2 alpha).
static double gb3_need(int t) { return t - 2 + M / (2 * l2(A)); }
// [ABM23] ePrint 2023/537, Sect. 3, corrected round-level condition: secure iff (t-1)RF + RP >= C^-1 min{lambda + C(t-2), log2(p)(t-1)},
// C = 2 log2(alpha^alpha / (alpha-1)^(alpha-1)).
static double abm23_need(int t) { double C = 2 * l2(pow(A, A) / pow(A - 1, A - 1)); return fmin(M + C * (t - 2), LOG2P * (t - 1)) / C; }
// [script] the 2023/537 term as the authors' script adopted it: cost_gb4 = ceil(2 log2 binom(over, under)) bits.
static double script_gb4_bits(int t, int rf, int rp) {
  double r = floor(t / 3.0); double over = (rf - 1) * t + rp + r + r * (rf / 2.0) + rp + A, under = r * (rf / 2.0) + rp + A;
  return ceil(2 * lbin(over, under)); }
// [U] univariate CICO-1 root finding after skipping s rounds. Bariant et al., ToSC 2022(3), Sect. 4.2-4.3: the first round is free
// for any t; the linearisation trick skips the second round "when t >= 3" (their Conclusions, "Second round"). So s = 2 for t >= 3
// and s = 1 for t = 2. Cost as in ePrint 2026/150 Sect. 2: delta = d^(RF-2+RP), cost M(delta) log(delta p),
// M(delta) = delta log delta log log delta; this reproduces that paper's own estimates 43.1 and 45.6 for Poseidon-256 (6,8) and (6,9).
static int skip_of(int t) { return t >= 3 ? 2 : 1; }
static double u150_bits(double e) { double ld = e * l2(A); return ld + l2(ld) + l2(l2(ld)) + l2(ld + LOG2P); }
// [GKR25 Eq. 11] the same attack as costed in ToSC 2025(2) 34-86: D log D (log D + log p) log log D, D = alpha^e.
static double gkr11_bits(double e) { double ld = e * l2(A); return ld + l2(ld) + l2(ld + LOG2P) + l2(l2(ld)); }
// [SURV] the EF's "Survey of attacks on Poseidon and Poseidon2" (Grassi, Rechberger, Schofnegger, Khovratovich, 22 Nov 2024),
// Sect. 3.3.1, quoting [Bou23]: attack on R rounds with cost d^(R-2) (R-2) log_d(R-2).
static double surv_bits(double e) { return e * l2(A) + l2(e) + l2(l5(e)); }
// [ZSVD25] ePrint 2025/1916 Sect. 4.2 (= 2025/950 Sect. 4.2): memory-bound model, cost in SHA-256 evaluations
// (D / 7^15)^(4/3) * 2^59, D = 5^e. The paper's own figure for the 128-bit Poseidon-256 instance: about 2^198.
static double zsvd_bits(double e) { return (e * l2(A) - 15 * l2(7.0)) * 4.0 / 3.0 + 59; }
static int reach_from(double (*f)(double), int skip) { int e = 1; while (f(e + 1) < M) e++; return e + skip; } // largest R with cost < 2^M
static int reach_gap(double gap, int skip) { int e = 1; while (u150_bits(e + 1) - gap < M) e++; return e + skip; }
// [GKR25 Sect. 7.1] forward Groebner attack with a subspace trail of length l = t - (c + d), here c = d = 1, sponge mode;
// cost ~ ( binom(1 + 2 sqrt(t d) alpha^(rf + (rP - l)/2), t + d) )^omega, rf = RF/2 - 1 for Poseidon (first full round skipped).
static double gkr_fw_bits(int t, int rf_total, int rp, int l, double omega) {
  int d = 1; double rf = rf_total / 2.0 - 1; double ex = rf + (rp - l) / 2.0; if (ex < 0) ex = 0;
  double l2n = l2(1 + 2 * sqrt((double)t * d) * pow(A, ex)); return omega * lbin_big(l2n, t + d); }
// [BH26] ePrint 2026/1905: CICO-2 in time quasi-linear in D_I delta^(1-1/w), D_I = d^(2RF+RP), delta = d^(RF+RP), 2 <= w < 2.38.
static double bh26_bits(int rf, int rp, double w) { return l2(A) * ((2 * rf + rp) + (rf + rp) * (1 - 1 / w)); }

struct set { const char *name; int rf; int rp[12]; };
int main(void) {
  struct set sets[] = {
    {"proposal (8; 56 for t<=5, 57 for t>=6)", 8, {56, 56, 56, 56, 57, 57, 57, 57, 57, 57, 57, 57}},
    {"Bn254X5 deployed numbers (same rule, rounded up to a multiple of t)", 8, {56, 57, 56, 60, 60, 63, 64, 63, 60, 66, 60, 65}},
  };
  printf("Field: BLS12-381 scalar, log2 p = %.3f; alpha = 5; target M = %.0f bits. R = RF + RP.\n\n", LOG2P, M);
  int ru150 = reach_from(u150_bits, 2), rgkr = reach_from(gkr11_bits, 2), ru150_t2 = reach_from(u150_bits, 1);
  int rsurv = reach_from(surv_bits, 2), rzsvd = reach_from(zsvd_bits, 2);
  printf("Univariate CICO-1 attack, 2-round skip (t >= 3): reaches R = %d (2026/150 costing), R = %d (ToSC 2025 Eq. 11 costing).\n", ru150, rgkr);
  printf("At t = 2 only the first round is free (1-round skip): reaches R = %d (2026/150 costing).\n", ru150_t2);
  printf("Other cost models of the same attack: the EF survey's d^(R-2)(R-2)log_d(R-2) reaches R = %d; 2025/1916's memory-bound model\n"
         "  (5^(R-2)/7^15)^(4/3) 2^59 SHA-256 evaluations reaches R = %d (its value at R-2 = 63: %.1f bits; the paper prints about 2^198).\n",
         rsurv, rzsvd, zsvd_bits(63));
  printf("Check of the costing against 2026/150's own Poseidon-256 numbers: (6,8) -> %.1f bits (paper: 43.1), (6,9) -> %.1f (paper: 45.6).\n\n",
         u150_bits(6 + 8 - 2), u150_bits(6 + 9 - 2));
  for (unsigned s = 0; s < sizeof sets / sizeof *sets; s++) {
    printf("=== %s\n", sets[s].name);
    printf(" t | RP |  R | P19 interp reach, left | P19 GB1, GB2 reach | (t-1)RF+RP: the set, GB3 needs, ABM23 needs | script 2023/537 term | univariate CICO-1 (skip 2, or 1 at t=2): bits at R, over 128, rounds left | GKR25 FW-GB bits (l=t-2), with l=2(t-2) as 2026/1792 states | 2026/1905 CICO-2 bits | hypothetical, in no paper for 4 initial full rounds: skip + (t-2) partial, reach, left\n");
    for (int t = 2; t <= 13; t++) {
      int rf = sets[s].rf, rp = sets[s].rp[t - 2], R = rf + rp, sk = skip_of(t);
      int ir = p19_interp_reach(t);
      double ub = u150_bits(R - sk);
      int ur = reach_from(u150_bits, sk);
      int hyp = reach_from(u150_bits, sk + (t - 2));
      printf("%2d | %2d | %2d | %2d, %2d | %5.1f, %4.1f | %3d, %5.1f, %5.1f | %4.0f bits | %5.1f, %+5.1f, %2d | %5.0f, %5.0f | %5.0f | %2d, %2d\n",
             t, rp, R, ir, R - ir, p19_gb1(t), p19_gb2(t), (t - 1) * rf + rp, gb3_need(t), abm23_need(t), script_gb4_bits(t, rf, rp),
             ub, ub - M, R - ur, gkr_fw_bits(t, rf, rp, t - 2, 2.0), gkr_fw_bits(t, rf, rp, 2 * (t - 2), 2.0), bh26_bits(rf, rp, 2.0), hyp, R - hyp);
    }
    printf("\n");
  }
  // Sensitivity to the Ethereum Foundation's own figures for Poseidon-256 (this field, t = 3, RF = 6), 2025 bounty programme.
  // Two different EF sources exist:
  //  (a) the attack estimates of the bounty details page (hackmd.io/gW6ccot5QfSRXvgXqoL8GA, "Attack estimates", Interpolation column):
  //      31, 36, 38, 50 bits for RP = 8, 9, 11, 16. ePrint 2026/150 Table 2 copies them as "EF estimate", but prints RP = 12 in the
  //      last row while its own Table 1 lists 16; its 62.7 for that row is the formula's value at RP = 16 (at 12 it is 52.9).
  //  (b) the labels on the programme page ("24-bit estimated security" ... "40-bit"). The details page says how they were made:
  //      "we plugged kappa into the round number script with parameter R_F=6". They are inputs of the round-number script, not costs.
  { int rps[4] = {8, 9, 11, 16}; double est[4] = {31, 36, 38, 50}, lab[4] = {24, 28, 32, 40}, ge = 0, gl = 0;
    printf("2026/150 formula at (6,12): %.1f bits; at (6,16): %.1f bits (2026/150 Table 2 prints 62.7 in a row labelled RP = 12)\n",
           u150_bits(6 + 12 - 2), u150_bits(6 + 16 - 2));
    for (int i = 0; i < 4; i++) {
      double u = u150_bits(6 + rps[i] - 2), g1 = u - est[i], g2 = u - lab[i];
      printf("(6,%2d): 2026/150 costing %.1f | EF attack estimate %.0f, gap %.1f | EF label %.0f, gap %.1f | survey formula %.1f\n",
             rps[i], u, est[i], g1, lab[i], g2, surv_bits(6 + rps[i] - 2));
      if (g1 > ge) ge = g1; if (g2 > gl) gl = g2; }
    int re = reach_gap(ge, 2), rl = reach_gap(gl, 2);
    printf("(a) EF attack estimates, largest gap %.1f bits: reach R = %d; R = 64 keeps %d rounds (%.1f bits), R = 65 keeps %d (%.1f bits)\n",
           ge, re, 64 - re, u150_bits(62) - ge - M, 65 - re, u150_bits(63) - ge - M);
    printf("(b) EF labels read as costs, largest gap %.1f bits: reach R = %d; R = 64 keeps %d rounds (%.1f bits), R = 65 keeps %d (%.1f bits)\n",
           gl, rl, 64 - rl, u150_bits(62) - gl - M, 65 - rl, u150_bits(63) - gl - M);
    printf("The same details page gives 149 bits (interpolation) for its 128-bit Poseidon-256 row; it does not state that row's RF and RP.\n"
           "  For comparison, 2026/150 costing: R = 58 (RF 6, RP 52, the script without margin) %.1f; R = 62 (RF 6, RP 56) %.1f; R = 65 (8, 57) %.1f.\n\n",
           u150_bits(56), u150_bits(60), u150_bits(63)); }
  // the alternative at t = 3: 57 partial rounds
  printf("t = 3 with RP = 57 (the published instance and the Solana Foundation example): R = 65, univariate bits %.1f, rounds left %d\n", u150_bits(65 - 2), 65 - ru150);
  // control: the formulas must flag the published reduced-round bounty instances as attackable and give the paper's numbers
  printf("\nControls (must hold): reduced instance (RF,RP)=(6,8): univariate %.1f bits < 128: %s; (8,40) at t=3: %.1f bits < 128: %s; P19 interpolation flags R=57 at t=3 (needs R > reach %d): %s\n",
         u150_bits(12), u150_bits(12) < 128 ? "yes" : "NO", u150_bits(46), u150_bits(46) < 128 ? "yes" : "NO", p19_interp_reach(3), 57 <= p19_interp_reach(3) ? "yes" : "NO");
  printf("Control: 2025/1916's model at 5^63 gives %.1f bits; the paper prints about 2^198: %s\n", zsvd_bits(63), fabs(zsvd_bits(63) - 198) < 1 ? "yes" : "NO");
  return 0;
}
