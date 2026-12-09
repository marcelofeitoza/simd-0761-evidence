#!/bin/bash
# On machine 1. Every case of bin/cases-le.txt (the 4 input sets of the vectors, 4 edge pairs, 24 random
# pairs; inputs and expected hash little-endian) through the SIMD-0529 program, n = 1, in Agave's runtime
# (interpreter and JIT) and in Firedancer's VM. The program fails with 5 unless its hash equals the
# expected one. Controls: (1) the same cases with a workspace built from constants with one changed
# digit: every case must fail; (2) one case with the expected hash of another case: must fail.
set -u
H=~/in-program-new-tools; A=$H/target/release/ipnt-agave-runner; F=$H/fd/build/native/gcc/13.3.0/unit-test/test_ipnt
SO=$H/bin/poseidon-bls-modexp.so; LOG=$H/logs/cases.log
OUT=$(grep "const OUT" $H/bin/consts-modexp.rs | sed 's/.*= *\(0x[0-9a-f]*\);.*/\1/')
{
echo "program $(sha256sum $SO | cut -c1-64)"; echo "workspace $(sha256sum $H/bin/workspace.bin | cut -c1-64)"; echo "control workspace $(sha256sum $H/bin/workspace-mut.bin | cut -c1-64)"
pa=0; pj=0; pf=0; n=0; ma=0; mf=0
while read a b o; do
  n=$((n+1))
  ra=$($A $SO $H/bin/workspace.bin 01$a$b$o interpreter on | grep -E "^result|^return")
  rj=$($A $SO $H/bin/workspace.bin 01$a$b$o jit on | grep -E "^result|^return")
  rf=$($F --log-path "" --elf $SO --ws $H/bin/workspace.bin --ix 41$a$b$o --features on --out $OUT 2>/dev/null | grep -E "^result|^output")
  echo "$a $b"; echo "  expected $o"; echo "$ra" | sed 's/^/  agave interpreter /'; echo "$rj" | sed 's/^/  agave jit /'; echo "$rf" | sed 's/^/  firedancer /'
  echo "$ra" | grep -q "Ok(0)" && echo "$ra" | grep -q "return data: $o" && pa=$((pa+1))
  echo "$rj" | grep -q "Ok(0)" && echo "$rj" | grep -q "return data: $o" && pj=$((pj+1))
  echo "$rf" | grep -q "err 0 (SUCCESS success), r0 0" && echo "$rf" | grep -q "output: $o" && pf=$((pf+1))
  $A $SO $H/bin/workspace-mut.bin 01$a$b$o interpreter on | grep -q "Ok(5)" && ma=$((ma+1))
  $F --log-path "" --elf $SO --ws $H/bin/workspace-mut.bin --ix 41$a$b$o --features on 2>/dev/null | grep -q "r0 5" && mf=$((mf+1))
done < $H/bin/cases-le.txt
echo "cases: $n"
echo "agave interpreter: $pa of $n match"; echo "agave jit: $pj of $n match"; echo "firedancer: $pf of $n match"
echo "control, one changed constant: agave fails $ma of $n, firedancer fails $mf of $n"
read a b o < <(sed -n 5p $H/bin/cases-le.txt); read a2 b2 o2 < <(sed -n 6p $H/bin/cases-le.txt)
echo "control, expected hash of another case: agave $($A $SO $H/bin/workspace.bin 01$a$b$o2 interpreter on | grep ^result), firedancer $($F --log-path "" --elf $SO --ws $H/bin/workspace.bin --ix 41$a$b$o2 --features on 2>/dev/null | grep ^result)"
} > $LOG 2>&1
echo done >> $LOG
