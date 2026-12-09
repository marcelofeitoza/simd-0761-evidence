#!/bin/bash
# R4: the authors' round-number calculators for the BLS12-381 scalar prime, widths 2 to 13, 128 bits, with and without margin.
# Every changed copy is made by sed or by appending call lines, and printed in full or as a diff.
H=~/authors-script; cd $H; export MAMBA_ROOT_PREFIX=$H/mm; MM=$H/bin/micromamba
R=0x73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001
B=0x30644e72e131a029b85045b68181585d2833e84879b9709143e1f593f0000001
C=$H/hadeshash/code; mkdir -p rounds && cd rounds
[ -x $H/mm/envs/py/bin/python ] || $MM create -y -q -n py -c conda-forge python=3.12 pycryptodome > env.log 2>&1
echo "python env: $($MM run -n py python --version) pycryptodome $($MM run -n py python -c 'import Crypto; print(Crypto.__version__)')"
echo "== A. deprecated calc_round_numbers.py, unchanged (it draws random primes of 255, 254 and 64 bits; t = 3 and 6 for 255 bits)"
$MM run -n py python $C/calc_round_numbers.py > calc-unchanged.log 2>&1; echo "exit $?"; head -5 calc-unchanged.log
echo "== B. the same script for the exact primes and every width: the lines after '# Single tests' replaced by these calls"
sed '/^# Single tests/,$d' $C/calc_round_numbers.py > calc_exact.py
for p in R B; do for t in 2 3 4 5 6 7 8 9 10 11 12 13; do v=${!p}
  echo "print('$p t=$t with margin', calc_final_numbers_fixed($v, $t, 5, 128, True), 'without', calc_final_numbers_fixed($v, $t, 5, 128, False))" >> calc_exact.py; done; done
diff $C/calc_round_numbers.py calc_exact.py | grep '^[<>]' | head -3; echo "(the removed lines are the script's own examples and tables; $(grep -c '^print(.R t=' calc_exact.py) + $(grep -c '^print(.B t=' calc_exact.py) call lines added)"
$MM run -n py python calc_exact.py > calc-exact.log 2>&1; echo "exit $?"; cat calc-exact.log
echo "== C. current generate_params_poseidon.sage, only the round numbers: margin True (as shipped) and False; everything from 'FILE = None' on removed"
for m in True False; do
  sed -e "s/ALPHA, SECURITY_LEVEL, True)\r$/ALPHA, SECURITY_LEVEL, $m)\r/" -e '/^FILE = None\r$/,$d' $C/generate_params_poseidon.sage > rn_$m.sage; done
diff $C/generate_params_poseidon.sage rn_False.sage | tr -d '\r' | grep -E '^[0-9]|^[<>] ROUND' | head -4
for m in True False; do for t in 2 3 4 5 6 7 8 9 10 11 12 13; do echo "$MM run -n sage sage rn_$m.sage 1 0 255 $t 5 128 $R > rn_${m}_$t.log 2>&1"; done; done | xargs -P 24 -I{} bash -c '{}'
for m in True False; do for t in 2 3 4 5 6 7 8 9 10 11 12 13; do echo "margin $m: $(grep '^Params' rn_${m}_$t.log) $(grep '^Number of S-boxes' rn_${m}_$t.log)"; done; done
echo "== D. where the bound sits: the script's own sat_inequiv_alpha at RF = 6, around the chosen RP (call lines appended to C's copy)"
sed -e '/^ROUND_NUMBERS = /,$d' $C/generate_params_poseidon.sage | tr -d '\r' > edge.sage
for t in 2 3 5 6 13; do echo "print('t=$t', [(rf, rp, sat_inequiv_alpha(PRIME_NUMBER, $t, rf, rp, 5, 128)) for rf in (4, 6) for rp in range(50, 55)])" >> edge.sage; done
$MM run -n sage sage edge.sage 1 0 255 3 5 128 $R > edge.log 2>&1; grep -v Warning edge.log | grep -v field_string
