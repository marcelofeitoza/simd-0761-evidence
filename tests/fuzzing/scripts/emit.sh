#!/bin/bash
# Records for the sanitizer replays: PROCS files of COUNT calls each, only calls where Agave,
# Firedancer and the model agree (detail harness). Usage: emit.sh FIRST_SEED PROCS COUNT
set -u
S0=$1 PROCS=$2 COUNT=$3
D=~/fuzz/out/records; mkdir -p $D
P=~/fuzz/pfuzz/target/release/pfuzz; L=~/fuzz/libs
for k in $(seq 0 $((PROCS-1))); do
  s=$((S0+k))
  nice $P emit --agave $L/agave-detail2.so --fd $L/fd-detail2.so --detail --seed $s --count $COUNT $D/rec-$s.bin > $D/emit-$s.log 2>&1 &
done
wait
grep -h "^SUMMARY" $D/emit-*.log
