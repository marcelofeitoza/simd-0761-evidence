# Pass rules. R1 to R7 were written on 2026-12-08 before the first run

The proposal's numbers: width t = 2 to 13, RF = 8, RP = 56 (t = 2 to 5) or 57 (t = 6 to 13), prime r of BLS12-381, 255 bits, S-box x^5.

**R1. Constants.** The authors' parameter script, byte for byte as in their repository, is run with `1 0 255 t RF RP r` for each t.
Pass: all 6,654 numbers it prints (round constants in order, then the matrix row by row) equal those of
`bls12381_x5_params.txt` in every digit, for all 12 widths, and the file's SHA-256 is the one in the proposal. One wrong digit is a fail.
Controls that must fail: (a) the same comparison with one digit of the file changed, at several places; (b) the script run with S-box tag 1;
(c) with RP one higher; (d) with the BN254 prime.

**R2. Matrix checks.** The script's own three algorithms are run on every one of the 12 matrices and each verdict is reported, width by width.
Pass: all three say "secure" for all 12. Control: the script run on a matrix known to be weak has to say "not secure".

**R3. The script makes one draw.** The proposal says that the script never redraws a matrix at these widths. Pass: shown by the output of R1
(a redraw would change the matrix) and by a run that counts the calls.

**R4. Round numbers.** The authors' calculators, unchanged, for this prime, 128 bits, each t. Pass: with margin they give RF = 8 and the proposal's RP
at all 12 widths. Any calculator of theirs that gives another number is reported as a difference, with the reason.
Control: the same calculators give their own published table entries for other instances.

**R5. The script is what it says.** Pass: it reproduces the authors' own published instances (poseidonperm_x5_255_3, _255_5, _254_3, _254_5) with
their round numbers, digit by digit.

**R6. The hash.** The proposal's hash for inputs 1, 2 computed by the authors' own permutation code with these constants. Pass: element 0 of the
state equals the proposal's value.

**R7. Attacks.** For each paper: opened, the formula or code quoted, the number of rounds it reaches for the proposal's parameters computed for each width, and
the margin that is left. Pass: no published attack, by its own authors' claim or by its own formula put to the proposal's parameters, breaks the full
instance below 2^127 (generic collision) or 2^128 (the target). If one does, the result of this test is fail, whatever the other rules give.
A formula below the target for a problem that is not collision or preimage (for example CICO with several free elements) is reported as a result
against the proposal, with what it means.

# Rules added on 2026-12-08 after the first runs

These rules were fixed in the scripts before their runs: each script prints PASS/FAIL, EQUAL/differs or "must be 0" against the
values written in it (vm/history.sh, vm/history-runs.sh, timing/src/main.rs). This text was written after the runs and restates them.
Nothing below loosens R1 to R7.

**R7, restated.** R7 is met only if every paper in the list is read in full and its formula is applied, or the reason it does not
apply to this instance is quoted from the paper. A paper read only as an abstract makes R7 "incomplete", whatever the other papers give.

**R8. The authors' own history.** Every commit that touches the BLS12-381 instance files, test_vectors.txt or README.md is listed, and
each list of constants is read whole. Expected: the 2021-03-31 files (R_P = 56 at t = 3 and 5) carry the
proposal's constants and give 3fb8310b... and 2ebfd520...; run unchanged under Sage 10.10 they must give the same. Control: the
2021-04-01 files must differ. The June 2020 t=3 file must have 192 round constants, equal to the proposal's.

**R9. Every calculator version.** Each distinct version of the round-number code (2019 x3, 2020-2021 x2, 2022-2023 x3) is run for
t = 2 to 13 with this prime. A claim "no calculator gives 57 at t = 3" holds only if none of them does.

**R10. Speed of the alternatives.** On machine 2, new inputs for every hash, the patched crate's code path. Pass for the measurement
(not for the proposal): the program's own checks pass (hash(1, 2) = 3fb8310b... at 56 and 28ce1942... at 57; equal to the patched
crate on 256 of 256 input sets; the alternative blocks equal on 0 of 256); the proposal measured twice ("again") differs by at most
1 percent. Each result is reported as measured, outliers included.
