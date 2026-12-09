//! Text reports shared by the `paramgen` binary and an earlier prototype's runner.
use crate::field::Field;
use crate::linalg::det;
use crate::mds_checks::*;
use crate::rounds::{self, RoundNumbers};
use crate::table::{Generated, ALPHA, SECURITY_LEVEL};
use crate::{hex_to_big, BLS12_381_R_HEX, BN254_R_HEX};
use std::fmt::Write;

/// Partial rounds of `Parameters::Bn254X5` (t = 2..13), from the doc comment in solana-poseidon 5.0.1.
pub const BN254_DEPLOYED_RP: [u32; 12] = [56, 57, 56, 60, 60, 63, 64, 63, 60, 66, 60, 65];

pub struct RoundRow {
    pub t: u32,
    /// exact integer scan of the script's whole search space for this width
    pub scan: rounds::exact::WidthScan,
    pub current: RoundNumbers,
    pub current_no_margin: RoundNumbers,
    pub deprecated: RoundNumbers,
    pub deprecated_no_margin: RoundNumbers,
    pub bn254_current: RoundNumbers,
}

pub fn round_rows() -> Vec<RoundRow> {
    let bls = hex_to_big(BLS12_381_R_HEX);
    let bn = hex_to_big(BN254_R_HEX);
    // one thread per width: the searches are independent
    std::thread::scope(|s| {
        let hs: Vec<_> = (2..=13u32)
            .map(|t| {
                let (bls, bn) = (&bls, &bn);
                s.spawn(move || {
                    let ti = t as i64;
                    RoundRow {
                        t,
                        scan: rounds::exact::scan_width(bls, 255, t, ALPHA as u32, SECURITY_LEVEL as u32),
                        current: rounds::current::calc_final_numbers_fixed(bls, 255, ti, ALPHA, SECURITY_LEVEL, true),
                        current_no_margin: rounds::current::calc_final_numbers_fixed(bls, 255, ti, ALPHA, SECURITY_LEVEL, false),
                        deprecated: rounds::deprecated::calc_final_numbers_fixed(bls, ti, ALPHA, SECURITY_LEVEL, true),
                        deprecated_no_margin: rounds::deprecated::calc_final_numbers_fixed(bls, ti, ALPHA, SECURITY_LEVEL, false),
                        bn254_current: rounds::current::calc_final_numbers_fixed(bn, 254, ti, ALPHA, SECURITY_LEVEL, true),
                    }
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

/// Content of `round-numbers.txt`.
pub fn round_numbers_txt(rows: &[RoundRow]) -> String {
    let mut o = String::new();
    let w = &mut o;
    writeln!(w, "Round numbers for Poseidon with the x^5 S-box over the BLS12-381 scalar field Fr").unwrap();
    writeln!(w, "(r = 0x{BLS12_381_R_HEX}, 255 bits), security level M = 128 bits,").unwrap();
    writeln!(w, "with the authors' security margin (+2 full rounds, +7.5% partial rounds). t = state width = inputs + 1.").unwrap();
    writeln!(w).unwrap();
    writeln!(w, "HOW OBTAINED (Rust only; crate `paramgen`, `cargo run --release -p paramgen -- rounds`)").unwrap();
    writeln!(w, "  The authors' Sage and Python scripts were NOT run. Every number below comes from a Rust port that follows").unwrap();
    writeln!(w, "  their algorithm. Column [A] equals the round numbers of two independent published parameter sets that state they").unwrap();
    writeln!(w, "  were generated with the current script: soroban-poseidon 25.0.1 (t = 2..6) and poseidon-bls12381-circom at").unwrap();
    writeln!(w, "  commit d4f60a7e (t = 2..13); the crosscheck tests compare them.").unwrap();
    writeln!(w, "  [A] FINAL. Port of the round-number code of the authors' CURRENT script, hadeshash commit").unwrap();
    writeln!(w, "      208b5a164c6a252b137997694d90931b2bb851c5, code/generate_params_poseidon.sage (the script its README says to use),").unwrap();
    writeln!(w, "      called as the script calls it: calc_final_numbers_fixed(p, t, 5, 128, True) with FIELD_SIZE = 255.").unwrap();
    writeln!(w, "      Source: paramgen/src/rounds.rs, module `current`. Each line quotes the reference line it ports.").unwrap();
    writeln!(w, "  [B] Port of the DEPRECATED code/calc_round_numbers.py (same commit), module `deprecated`. Same result.").unwrap();
    writeln!(w, "  [N] Both scripts without the security margin, for reference.").unwrap();
    writeln!(w, "  [L] LEGACY, not used by the syscall: [A] rounded up to a multiple of t. This is the convention behind the two").unwrap();
    writeln!(w, "      BLS12-381 instance files published in hadeshash (poseidonperm_x5_255_3.sage: R_P = 57, poseidonperm_x5_255_5.sage:").unwrap();
    writeln!(w, "      R_P = 60) and behind every BN254 number of Parameters::Bn254X5. Column [C] is the deployed BN254 list and the").unwrap();
    writeln!(w, "      unit test `legacy_numbers_are_the_port_result_rounded_up_to_a_multiple_of_t` checks [L] == [C] for t = 2..13").unwrap();
    writeln!(w, "      (the port gives the same R_P for the 254-bit BN254 prime as for the 255-bit BLS12-381 prime at every width).").unwrap();
    writeln!(w).unwrap();
    writeln!(w, "  t | inputs | [A] FINAL R_F,R_P | S-boxes | [B] deprecated | [N] no margin (A / B) | [L] legacy R_P | [C] BN254 deployed R_P").unwrap();
    for r in rows {
        let legacy = rounds::round_up_to_multiple(r.bn254_current.r_p, r.t);
        writeln!(
            w,
            " {:>2} | {:>6} | {},{:<15} | {:>7} | {},{:<12} | {},{} / {},{:<11} | {:<14} | {}",
            r.t,
            r.t - 1,
            r.current.r_f,
            r.current.r_p,
            r.current.sbox_cost,
            r.deprecated.r_f,
            r.deprecated.r_p,
            r.current_no_margin.r_f,
            r.current_no_margin.r_p,
            r.deprecated_no_margin.r_f,
            r.deprecated_no_margin.r_p,
            legacy,
            BN254_DEPLOYED_RP[r.t as usize - 2],
        )
        .unwrap();
    }
    writeln!(w).unwrap();
    writeln!(w, "USED BY THE PROTOTYPE SYSCALL (Parameters::Bls12381X5): column [A] for every width, no exception.").unwrap();
    writeln!(w, "The Grain LFSR seed contains R_F and R_P, so the legacy numbers give entirely different constants; the legacy").unwrap();
    writeln!(w, "instance is kept only as the test `legacy_published_instances_reproduced` (paramgen/tests/reference.rs), which").unwrap();
    writeln!(w, "regenerates the published files and their test vectors bit for bit.").unwrap();
    writeln!(w).unwrap();
    writeln!(w, "WHY 56 AND 57. The binding bound is the interpolation bound R_F_2 = 1 + ceil(log_5(2) * 128) + ceil(log_5(t)) - R_P <= R_F,").unwrap();
    writeln!(w, "with ceil(log_5(2) * 128) = 56 (5^56 >= 2^128 > 5^55) and ceil(log_5(t)) = 1 for t = 2..5, 2 for t = 6..13.").unwrap();
    writeln!(w, "Without margin: R_F = 6, R_P = 52 (t <= 5) or 53 (t >= 6). With margin: R_F = 8, R_P = ceil(52 * 1.075) = 56 or").unwrap();
    writeln!(w, "ceil(53 * 1.075) = 57. Both ceilings are checked against exact integer arithmetic in the unit tests.").unwrap();
    writeln!(w).unwrap();
    // the eprint 2023/537 binomial term, from the exact scan done in this run
    let grid_points: u64 = rows.iter().map(|r| r.scan.grid_points).sum();
    let visited_points: u64 = rows.iter().map(|r| r.scan.visited_points).sum();
    let binding: Vec<rounds::exact::BindingPoint> = rows.iter().flat_map(|r| r.scan.grid_binding.iter().copied()).collect();
    let visited_binding: usize = rows.iter().map(|r| r.scan.visited_binding.len()).sum();
    let mismatches: u64 = rows.iter().map(|r| r.scan.grid_float_mismatches + r.scan.visited_float_mismatches).sum();
    let all_cost_more = rows.iter().all(|r| r.scan.grid_binding.iter().chain(r.scan.visited_binding.iter()).all(|b| b.cost_with_margin > r.scan.chosen.sbox_cost as i64));
    let exact_same = rows.iter().all(|r| r.scan.exact_search == r.scan.chosen);
    writeln!(w, "THE eprint 2023/537 BINOMIAL TERM of the current script does not bind at or near the optimum. It does bind elsewhere.").unwrap();
    writeln!(w, "Scan of the script's whole search space in exact integer arithmetic (R_P 1..499, even R_F 4..98, t = 2..13:").unwrap();
    writeln!(w, "{grid_points} points): {} points where the five R_F bounds hold and the binomial term alone rejects.", binding.len()).unwrap();
    if let (Some(first), Some(cheapest)) = (binding.first(), binding.iter().min_by_key(|b| b.cost_with_margin)) {
        let widths: std::collections::BTreeSet<u32> = binding.iter().map(|b| b.t).collect();
        let min_rf = binding.iter().map(|b| b.r_f).min().unwrap();
        let max_rp = binding.iter().map(|b| b.r_p).max().unwrap();
        let opt = rows.iter().find(|r| r.t == cheapest.t).unwrap().scan.chosen.sbox_cost;
        let widths = widths.iter().map(|t| t.to_string()).collect::<Vec<_>>().join(", ");
        writeln!(w, "They are all at t = {widths}, with R_F >= {min_rf} and R_P <= {max_rp}. First: t = {}, R_F = {}, R_P = {}. Cheapest: t = {}, R_F = {},", first.t, first.r_f, first.r_p, cheapest.t, cheapest.r_f).unwrap();
        writeln!(w, "R_P = {}, which would cost {} S-boxes with the margin, against {opt} for the chosen numbers at that width.", cheapest.r_p, cheapest.cost_with_margin).unwrap();
    }
    writeln!(w, "Every binding point costs more than the chosen optimum of its width: {all_cost_more}. The search loop itself evaluates").unwrap();
    writeln!(w, "{visited_points} points (it also reaches R_P values above 499); {visited_binding} of those are binding, same conclusion.").unwrap();
    writeln!(w, "The search run with the exact predicate returns the same numbers as the floating-point port at every width: {exact_same}.").unwrap();
    writeln!(w, "Points where the floating-point port and the exact arithmetic decide differently: {mismatches}.").unwrap();
    writeln!(w, "Test: `groebner_2023_537_term_whole_search_space_exact` (paramgen/src/rounds.rs).").unwrap();
    o
}

pub fn params_tsv(rows: &[RoundRow]) -> String {
    let mut o = String::from("# t\tRF\tRP\tsource\n");
    for r in rows {
        writeln!(o, "{}\t{}\t{}\tRust port of generate_params_poseidon.sage (hadeshash 208b5a16); the Sage script was not run", r.t, r.current.r_f, r.current.r_p).unwrap();
    }
    o
}

/// Per-width report of the generated table and of every MDS check run on it.
/// `exhaustive_minors_up_to`: widths up to this value get the direct all-minors MDS test.
pub fn table_report(f: &Field, table: &[Generated], exhaustive_minors_up_to: usize, threads: u32) -> (String, bool) {
    let mut o = String::new();
    let mut all_ok = true;
    writeln!(o, " t | R_F | R_P | constants | Cauchy samples drawn | alg1 | alg2 | alg3 | det != 0 | Cauchy hypotheses | det == closed form | all square minors != 0").unwrap();
    for g in table {
        let p = &g.params;
        let d = det(f, &p.mds);
        let inv_ok = invertible(f, &p.mds);
        let pre_ok = cauchy_preconditions(f, &g.matrix.sample);
        let closed_ok = cauchy_determinant(f, &g.matrix.sample) == d;
        let minors = if p.t <= exhaustive_minors_up_to {
            match all_square_minors_nonzero_parallel(f, &p.mds, threads) {
                Some(n) => {
                    assert_eq!(n, square_submatrix_count(p.t as u64));
                    format!("yes ({n} tested, all of them)")
                }
                None => {
                    all_ok = false;
                    "NO".to_string()
                }
            }
        } else {
            "not run (implied by Cauchy hypotheses)".to_string()
        };
        let ok = g.matrix.algorithm_1.0 && g.matrix.algorithm_2.0 && g.matrix.algorithm_3.0 && inv_ok && pre_ok && closed_ok;
        all_ok &= ok;
        let yn = |b: bool| if b { "pass" } else { "FAIL" };
        writeln!(
            o,
            "{:>2} | {:>3} | {:>3} | {:>9} | {:>20} | {} | {} | {} | {:<8} | {:<17} | {:<18} | {}",
            p.t,
            p.r_f,
            p.r_p,
            p.round_constants.len(),
            g.matrix.samples_drawn,
            yn(g.matrix.algorithm_1.0),
            yn(g.matrix.algorithm_2.0),
            yn(g.matrix.algorithm_3.0),
            yn(inv_ok),
            yn(pre_ok),
            yn(closed_ok),
            minors
        )
        .unwrap();
    }
    (o, all_ok)
}
