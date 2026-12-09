#!/bin/bash
# The rise of skipped P-led slots in logs/big.log (B6), tested after the fact: if the skip rate were the same before and
# after activation, each of the sb + sa skips would fall after the boundary with probability na / (nb + na). p is the
# chance of at least sa of them doing so (one-sided, conditional binomial test). The same test is in edge/src/big.rs.
#   ./b6-test.sh logs/big.log > logs/big-b6-test.txt
set -eu
grep -o 'before [0-9]* of [0-9]*, after [0-9]* of [0-9]*' "$1" | head -1 | awk '{
  sb = $2; nb = $4; sa = $6; na = $8; n = sb + sa; p = na / (na + nb)
  pmf = (1 - p) ^ n; below = 0
  for (i = 0; i < sa; i++) { below += pmf; pmf *= (n - i) / (i + 1) * p / (1 - p) }
  printf "skipped P-led slots: before %d of %d (%.2f%%), after %d of %d (%.2f%%), %.1f times the rate\n", sb, nb, 100 * sb / nb, sa, na, 100 * sa / na, (sa / na) / (sb / nb)
  printf "if the rate did not change: %d skips, each after the boundary with probability %.3f, expected %.1f after; P(at least %d) = %.4f\n", n, p, n * p, sa, 1 - below
  printf "for comparison, taking the before rate as exact: %.1f expected after\n", sb / nb * na
}'
