#!/bin/bash
# On machine 1. The sol_multi3 variants in Firedancer 63597192's VM (fd-runner/test_ipnt.c).
# Instruction data (plain-rust's format): [0] empty; [1][n u16 LE][a 32 LE][b 32 LE] h = a, n times h = H(h, b).
# One writable account of 32 bytes receives h. Baseline = the empty instruction.
set -u
H=~/in-program-new-tools; X=$H/fd/build/native/gcc/13.3.0/unit-test/test_ipnt; LOG=$H/logs/fd-multi3.log; EXP=$H/bin/expected-chain-le.txt
head -c 32 /dev/zero > $H/bin/acc32.bin
LE1=0100000000000000000000000000000000000000000000000000000000000000
LE2=0200000000000000000000000000000000000000000000000000000000000000
exp() { awk -v n=$1 '$1==n{print $2}' $EXP; }
{
echo "firedancer 63597192 + fd-runner/test_ipnt.c; cpu: $(lscpu | grep 'Model name' | sed 's/.*: *//')"
run() { # so ix features reps
  $X --log-path "" --elf $1 --ws $H/bin/acc32.bin --ix $2 --features $3 --out 0x400000060 --reps $4 2>&1 | grep -E "^result|^units|^output|^best|features"
}
for v in v5-m3 v5s-m3 v2a-m3 v5; do
  so=$H/bin/poseidon-bls-multi3-$v.so
  echo "### $v $(sha256sum $so | cut -c1-16)"
  echo "--- empty"; run $so 00 on 3
  echo "--- n=1 expected $(exp 1)"; run $so 01$(printf '%04x' 256)$LE1$LE2 on 5
  echo "--- n=2 expected $(exp 2)"; run $so 01$(printf '%04x' 512)$LE1$LE2 on 3
  echo "--- n=33 expected $(exp 33)"; run $so 01$(printf '%04x' 8448)$LE1$LE2 on 1
done
echo "### control: v5-m3 with the SIMD-0645 gate closed (must fail)"
run $H/bin/poseidon-bls-multi3-v5-m3.so 01$(printf '%04x' 256)$LE1$LE2 multi3-off 1
} > $LOG 2>&1
echo done >> $LOG
