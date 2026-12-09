#!/bin/bash
# Wall time of 33 chained hashes of the SIMD-0529 program, best of 7, in Agave's runtime (JIT and
# interpreter, a new process per run, the JIT compiled before the clock starts) and in Firedancer's VM
# (interpreter, the only one it has). Usage: run-timing.sh <dir with bin/ and the two runners> <tag>
set -u
H=$1; TAG=$2; A=$H/ipnt-agave-runner; F=$H/test_ipnt; B=$H/bin; LOG=$H/logs/timing-$TAG.log
mkdir -p $H/logs
E=$(awk '$1==33{print $2}' $B/expected-chain-le.txt)
LE1=0100000000000000000000000000000000000000000000000000000000000000
LE2=0200000000000000000000000000000000000000000000000000000000000000
OUT=$(grep "const OUT" $B/consts-modexp.rs | sed 's/.*= *\(0x[0-9a-f]*\);.*/\1/')
{
echo "cpu: $(lscpu | grep 'Model name' | sed 's/.*: *//'), $(nproc) threads, load: $(cat /proc/loadavg)"
for mode in jit interpreter; do
  best=999999999
  for i in 1 2 3 4 5 6 7; do
    r=$($A $B/poseidon-bls-modexp.so $B/workspace.bin 21$LE1$LE2$E $mode on)
    echo "$r" | grep -q "Ok(0)" || { echo "agave $mode run $i failed"; echo "$r"; }
    t=$(echo "$r" | grep "^wall" | awk '{print $3}'); [ $t -lt $best ] && best=$t
    u=$(echo "$r" | grep "instruction meter" | awk '{print $NF}')
  done
  echo "agave $mode: 33 hashes, $u units, best of 7: $best us, = $(echo "scale=2; $best*1000/$u" | bc) ns per unit"
done
r=$($F --log-path "" --elf $B/poseidon-bls-modexp.so --ws $B/workspace.bin --ix 61$LE1$LE2$E --features on --out $OUT --reps 7 2>/dev/null)
echo "$r" | grep -q "r0 0" || echo "firedancer run failed: $r"
u=$(echo "$r" | grep "^units" | awk '{print $3}'); ns=$(echo "$r" | grep "^best" | awk '{print $(NF-1)}')
echo "firedancer: 33 hashes, $u units, best of 7: $((ns/1000)) us = $(echo "scale=2; $ns/$u" | bc) ns per unit"
echo "cpu: $(cat /proc/loadavg) at the end"
} > $LOG 2>&1
cat $LOG
