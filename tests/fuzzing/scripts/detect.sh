#!/bin/bash
# Each control must be found by the fuzzer by itself: random structured calls with fresh seeds,
# stopping at the first difference. Usage: detect.sh fd|agave NAME [PROCS] [MAX]
# Log: ~/fuzz/out/detect/<client>-<name>.log (one line per seed: calls until found)
set -u
side=$1 name=$2 PROCS=${3:-8} MAX=${4:-3000000}
D=~/fuzz/out/detect; mkdir -p $D/problems
P=~/fuzz/pfuzz/target/release/pfuzz
if [ $side = fd ]; then A=~/fuzz/libs/agave-detail2.so; F=~/fuzz/libs/fd-$name.so; else A=~/fuzz/libs/agave-$name.so; F=~/fuzz/libs/fd-detail2.so; fi
for k in $(seq 1 $PROCS); do
  s=$((9000+k))
  ( $P run --agave $A --fd $F --detail --seed $s --count $MAX --stop 1 --save $D/problems > $D/$side-$name.seed$s.log 2>&1
    echo "seed $s: $(grep -h -m1 -o 'STOPPED after [0-9]* calls' $D/$side-$name.seed$s.log || echo 'NOT FOUND in' $MAX calls) | $(grep -h -m1 '^PROBLEM' $D/$side-$name.seed$s.log | cut -c1-400)" ) &
done > $D/$side-$name.log
wait
cat $D/$side-$name.log
