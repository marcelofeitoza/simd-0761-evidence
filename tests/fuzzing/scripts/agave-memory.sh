#!/bin/bash
# Firedancer no longer gates virtual_address_space_adjustments and account_data_direct_mapping
# (cleaned up, always on). Agave still does. This run compares Agave with the model with each of
# the two features on and off (direct mapping only with the adjustments on), Firedancer not loaded.
# Usage: agave-memory.sh FIRST_SEED PROCS COUNT
set -u
S0=$1 PROCS=$2 COUNT=$3
D=~/fuzz/out/agave-memory; mkdir -p $D/problems
P=~/fuzz/pfuzz/target/release/pfuzz; L=~/fuzz/libs
$P features --fd $L/fd-detail2.so 2>/dev/null | grep -E '^[hs] ' > $D/features.txt
for k in $(seq 0 $((PROCS-1))); do
  s=$((S0+k))
  PF_FEATURES=$D/features.txt nice $P run --agave $L/agave-detail2.so --agave-only-memory --detail --seed $s --count $COUNT --every 100000 --save $D/problems > $D/seed-$s.log 2>&1 &
done
wait
grep -h "^SUMMARY" $D/seed-*.log | awk '{c+=$7; p+=$9} END {print "ALL: " c " calls, " p " with a problem"}' | tee $D/total.txt
