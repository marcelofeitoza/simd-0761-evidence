#!/bin/bash
# Cost of the alternatives to the proposal's round numbers and output element, counted, not timed (timings: logs/vm/timing-run.log).
# Second version (2026-12-08): adds the two state[1] options; the conversion to nanoseconds is removed.
# Model: the proposal's pseudo-code. A full round costs t S-boxes of 3 multiplications plus t*t for the matrix; a partial round 3 + t*t.
# Lines: the Agave generated file has one line per round and one per matrix row; the constants file one line per constant and one T line.
# Options:  A = 57 at t=3 (state[0])   B = Bn254X5's numbers (state[0])   C = 57 at t=3 and state[1]   D = the proposal's numbers and state[1]
awk 'BEGIN {
  split("56 56 56 56 57 57 57 57 57 57 57 57", P); split("56 57 56 56 57 57 57 57 57 57 57 57", A); split("56 57 56 60 60 63 64 63 60 66 60 65", B)
  printf "t | RP proposal / A: 57 at t=3 / B: Bn254X5 numbers | multiplications per hash: proposal, +%% A, +%% B (C = A, D = proposal) | extra constants A, B\n"
  for (i = 1; i <= 12; i++) { t = i + 1; f = 3*t + t*t; p = 3 + t*t
    mp = 8*f + P[i]*p; ma = 8*f + A[i]*p; mb = 8*f + B[i]*p
    ca += t*(A[i]-P[i]); cb += t*(B[i]-P[i]); ra += A[i]-P[i]; rb += B[i]-P[i]; if (B[i] != P[i]) wb++
    printf "%2d | %d / %d / %d | %5d, %+5.1f%%, %+5.1f%% | %d, %d\n", t, P[i], A[i], B[i], mp, 100*(ma-mp)/mp, 100*(mb-mp)/mp, t*(A[i]-P[i]), t*(B[i]-P[i]) }
  printf "\nA, 57 at t=3: 1 width changes, %d more partial round, %d more constants (6,654 -> %d), %d more line in the Agave generated file.\n", ra, ca, 6654+ca, ra
  printf "B, Bn254X5 numbers: %d widths change, %d more partial rounds, %d more constants (6,654 -> %d), %d more lines in the Agave generated file.\n", wb, rb, cb, 6654+cb, rb
  printf "A changed width gets a new Grain seed, so every constant of that width changes, not only the added ones.\n"
  printf "C, 57 at t=3 and state[1] at every width: the multiplications and constants of A; the output element changes at all 12 widths.\n"
  printf "D, the proposal'"'"'s numbers and state[1] at every width: no change in multiplications, constants or the constants file.\n"
  printf "Test vectors (4 input sets x 2 byte orders per input count, 96 in all): A changes 8, B changes %d, C and D change all 96; the chained value changes in all four.\n", 8*wb
  printf "Code for C and D: light-poseidon 0.4.1 returns state[0] (src/lib.rs line 427, let result = self.state[0]) and has no call that returns\n"
  printf "  another element, so Agave needs a change in that third-party crate or a permutation of its own. Firedancer computes only row 0\n"
  printf "  of the last matrix product (fd_poseidon_apply_mds_row0, then fd_bn254_scalar_from_mont of pos->state[0]); state[1] needs row 1.\n"
}'
