#!/bin/bash
# On machine 1. Every input pair of bin/cases-le.txt (the 4 input sets of the vectors, 4 edge pairs,
# 24 random; 30 distinct pairs) through each sol_multi3 variant, one hash each (n = 1), in Firedancer
# 63597192's VM (fd-runner/test_ipnt.c, built by build-fd-runner.sh). Instruction data,
# plain-rust's format: [1][n u16 LE][a 32 LE][b 32 LE]. One account of 32 bytes receives the hash.
# Pass rule, fixed before the run: every output equals the expected hash, result err 0, in every variant.
# Controls, each must fail: (A) each output compared with the expected hash of the next pair;
# (B) the three sol_multi3 variants with the SIMD-0645 gate closed.
# Output: logs/fd-multi3-cases.log
set -u
H=~/in-program-new-tools; X=$H/fd/build/native/gcc/13.3.0/unit-test/test_ipnt; C=$H/bin/cases-le.txt; LOG=$H/logs/fd-multi3-cases.log
head -c 32 /dev/zero > $H/bin/acc32.bin
mapfile -t L < $C
N=${#L[@]}
run() { $X --log-path "" --elf $1 --ws $H/bin/acc32.bin --ix $2 --features $3 --out 0x400000060 --reps 1 2>&1; }
{
echo "# $(date -u +%FT%TZ) firedancer 63597192 + fd-runner/test_ipnt.c; cpu: $(lscpu | grep 'Model name' | sed 's/.*: *//')"
echo "# cases: $(sha256sum $C | cut -c1-16) ($N pairs); runner: $(sha256sum $X | cut -c1-16)"
for v in v5-m3 v5s-m3 v2a-m3 v5; do
  so=$H/bin/poseidon-bls-multi3-$v.so
  r=$(run $so 00 on); base=$(echo "$r" | awk '/^units/{print $3}')
  echo "### $v $(sha256sum $so | cut -c1-16), empty instruction: $base units"
  ok=0; ctl=0; umin=999999999; umax=0
  for i in $(seq 0 $((N-1))); do
    set -- ${L[$i]}; a=$1; b=$2; e=$3
    set -- ${L[$(( (i+1) % N ))]}; enext=$3
    r=$(run $so 010100$a$b on)
    o=$(echo "$r" | awk '/^output/{print $2}'); u=$(echo "$r" | awk '/^units/{print $3}')
    if echo "$r" | grep -q "^result: err 0 " && [ "$o" = "$e" ]; then ok=$((ok+1)); s=PASS; else s=FAIL; fi
    [ "$o" = "$enext" ] && ctl=$((ctl+1))
    h=$((u-base)); [ $h -lt $umin ] && umin=$h; [ $h -gt $umax ] && umax=$h
    echo "pair $((i+1)) $s, units $u (hash $h), output $o"
  done
  echo "$v: $ok of $N equal the expected hash; units of one hash $umin to $umax"
  echo "$v control A (expected hash of the next pair): $ctl of $N equal, must be 0"
done
for v in v5-m3 v5s-m3 v2a-m3; do
  set -- ${L[0]}
  r=$(run $H/bin/poseidon-bls-multi3-$v.so 010100$1$2 multi3-off)
  echo "control B, $v with the SIMD-0645 gate closed (must fail): $(echo "$r" | grep -E '^result|^units' | tr '\n' ' ')"
done
} > $LOG 2>&1
echo done >> $LOG
