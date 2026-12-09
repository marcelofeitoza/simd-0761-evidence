#!/bin/bash
# Random structured run: PROCS processes, each COUNT calls with its own seed, through Agave and
# Firedancer and the model. Usage: random.sh NAME FIRST_SEED PROCS COUNT AGAVE_SO FD_SO [extra pfuzz flags]
# Logs: ~/fuzz/out/NAME/seed-<n>.log; problem contexts in ~/fuzz/out/NAME/problems/; if a process
# dies, the call in flight is kept as ~/fuzz/out/NAME/crash-seed-<n>.ctx
set -u
NAME=$1 S0=$2 PROCS=$3 COUNT=$4 A=$5 F=$6; shift 6
D=~/fuzz/out/$NAME; mkdir -p $D/problems
P=~/fuzz/pfuzz/target/release/pfuzz
for k in $(seq 0 $((PROCS-1))); do
  s=$((S0+k))
  ( if [ -n "${KEEP_LAST:-}" ]; then export PF_LAST=$D/last-$s.ctx; fi  # writing every call slows the run: off by default
    nice $P run --agave $A --fd $F --seed $s --count $COUNT --every 100000 --save $D/problems "$@" > $D/seed-$s.log 2>&1
    grep -q "^SUMMARY" $D/seed-$s.log || { [ -n "${KEEP_LAST:-}" ] && cp $D/last-$s.ctx $D/crash-seed-$s.ctx; echo "seed $s: the process died; call in flight kept"; } ) &
done
wait
grep -h "^SUMMARY" $D/seed-*.log | awk '{c+=$7; p+=$9} END {print "ALL: " c " calls, " p " with a problem"}' > $D/total.txt
cat $D/total.txt
