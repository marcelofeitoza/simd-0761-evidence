#!/bin/bash
# The validity rule of validity.patch, applied after the fact to the single-validator logs of runs 1 to 4 (which ran
# without it). A full-block comparison of n inputs is like-for-like when both curves landed at least 95 percent of their
# transactions and the units a slot of one are within 0.8 to 1.25 times those of the other. Where it is not, 4.2 (its
# full-block part), 4.3, 4.3s, 6.2 and 6.2s are no measurement. Units come from the replay lines of the same log
# (rounded there to millions), slots from the saturation lines.
#   ./rejudge.sh ../logs/61-x86/single.log ...      (from this folder)
set -eu
for f in "$@"; do
  echo "== $f"
  awk '
    / with +(2|12) inputs: [0-9]+ of [0-9]+ transactions landed/ {
      side = ($1 == "BLS12-381") ? "BLS12-381" : "BN254"; n = $3
      split($0, a, ": "); split(a[2], b, " "); landed[side, n] = b[1]; sent[side, n] = b[3]
      match($0, /over slots [0-9]+ to [0-9]+/); split(substr($0, RSTART, RLENGTH), s, " "); slots[side, n] = s[5] - s[3] + 1
    }
    / with +(2|12) inputs: slots [0-9]+ to [0-9]+, [0-9]+ million units, replayed/ && !((($1 == "BLS12-381") ? "BLS12-381" : "BN254", $3) in units) {
      side = ($1 == "BLS12-381") ? "BLS12-381" : "BN254"; n = $3
      match($0, /, [0-9]+ million units/); split(substr($0, RSTART + 2, RLENGTH), u, " "); units[side, n] = u[1]
    }
    END {
      all = 1
      for (i = 1; i <= 2; i++) {
        n = (i == 1) ? 2 : 12
        pa = units["BN254", n] / slots["BN254", n]; pb = units["BLS12-381", n] / slots["BLS12-381", n]
        r = (pa > 0) ? pb / pa : 0
        la = landed["BN254", n] * 100 >= 95 * sent["BN254", n]; lb = landed["BLS12-381", n] * 100 >= 95 * sent["BLS12-381", n]
        ok = la && lb && r >= 0.8 && r <= 1.25
        if (!ok) all = 0; else valid++
        printf "  %2d inputs: BN254 %d of %d landed, %.1f million units a slot over %d slots; BLS12-381 %d of %d landed, %.1f million units a slot over %d slots; ratio %.2f: %s\n", n, landed["BN254", n], sent["BN254", n], pa, slots["BN254", n], landed["BLS12-381", n], sent["BLS12-381", n], pb, slots["BLS12-381", n], r, ok ? "like-for-like" : "NOT like-for-like"
      }
      print all ? "  4.2 (full-block part), 4.3, 4.3s, 6.2, 6.2s: judged" : (valid ? "  4.2, 4.3, 4.3s: NO MEASUREMENT; 6.2, 6.2s: judged for the like-for-like shape only" : "  4.2, 4.3, 4.3s, 6.2, 6.2s: NO MEASUREMENT (no shape is like-for-like)")
    }' "$f"
done
