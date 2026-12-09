#!/bin/bash
# On machine 1. Runs a program in Firedancer 63597192's VM (fd-runner/test_ipnt.c), n = 0, 1, 2, 33
# chained hashes, then the controls that must fail. Bit 6 of the n byte: no return data (the runner has
# no transaction). Usage: run-fd.sh <tag> <program.so> <workspace.bin or -> <expected-chain-le.txt> <consts.rs>
set -u
TAG=$1; SO=$2; WSB=$3; EXP=$4; CONSTS=$5
H=~/in-program-new-tools; X=$H/fd/build/native/gcc/13.3.0/unit-test/test_ipnt; LOG=$H/logs/fd-$TAG.log
OUT=$(grep "const OUT" $CONSTS | sed 's/.*= *\(0x[0-9a-f]*\);.*/\1/')
LE1=0100000000000000000000000000000000000000000000000000000000000000
LE2=0200000000000000000000000000000000000000000000000000000000000000
ZERO=0000000000000000000000000000000000000000000000000000000000000000
exp() { awk -v n=$1 '$1==n{print $2}' $EXP; }
{
echo "firedancer 63597192 (git archive of the untouched tree) + fd-runner/test_ipnt.c; gcc $(gcc -dumpfullversion); cpu: $(lscpu | grep 'Model name' | sed 's/.*: *//')"
echo "program $(sha256sum $SO)"; [ "$WSB" != - ] && echo "workspace $(sha256sum $WSB)"
run() { # label n-byte expected features reps
  printf '=== %s n-byte=%s features=%s\n' "$1" "$2" "$4"
  $X --log-path "" --elf $SO --ws $WSB --ix $(printf '%02x' $2)$LE1$LE2$3 --features $4 --out $OUT --reps $5 2>&1 | grep -v "^Log at\|log-path"
}
run baseline 64 $ZERO on 5
run one 65 $(exp 1) on 20
run two 66 $(exp 2) on 5
run chain33 97 $(exp 33) on 3
run control-wrong-expected 65 $(exp 2) on 1
run control-gate-off 65 $(exp 1) off 1
run control-all-off 65 $(exp 1) all-off 1
} > $LOG 2>&1
echo done >> $LOG
