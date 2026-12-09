#!/bin/bash
# On machine 1. Runs the SIMD-0529 program in Agave 5426d0ee's program runtime (agave-runner), interpreter
# and JIT, with n = 0 (baseline), 1, 2 and 33 chained hashes; then the controls that must fail.
# Usage: run-agave2.sh <tag> <program.so> <workspace.bin> <expected-chain-le.txt>
set -u
TAG=$1; SO=$2; WSB=$3; EXP=$4
H=~/in-program-new-tools; RUN=$H/target/release/ipnt-agave-runner; LOG=$H/logs/agave-$TAG.log
LE1=0100000000000000000000000000000000000000000000000000000000000000
LE2=0200000000000000000000000000000000000000000000000000000000000000
ZERO=0000000000000000000000000000000000000000000000000000000000000000
exp() { awk -v n=$1 '$1==n{print $2}' $EXP; }
{
echo "agave $(git -C $H/agave log -1 --format=%H) (untouched: $(git -C $H/agave status --porcelain | wc -l) changed files)"
echo "program $(sha256sum $SO)"; echo "workspace $(sha256sum $WSB)"; echo "cpu: $(lscpu | grep 'Model name' | sed 's/.*: *//')"
run() { # label n-byte expected mode features
  printf '=== %s n-byte=%s mode=%s features=%s\n' "$1" "$2" "$4" "$5"
  $RUN $SO $WSB $(printf '%02x' $2)$LE1$LE2$3 $4 $5
}
for mode in interpreter jit; do
  run baseline 0 $ZERO $mode on
  run one 1 $(exp 1) $mode on
  run two 2 $(exp 2) $mode on
  run chain33 33 $(exp 33) $mode on
done
run logged 129 $(exp 1) interpreter on
run control-wrong-expected 1 $(exp 2) interpreter on
run control-gate-off 1 $(exp 1) interpreter off
run control-all-features-off 1 $(exp 1) interpreter default
} > $LOG 2>&1
echo done >> $LOG
