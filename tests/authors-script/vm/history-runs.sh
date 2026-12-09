#!/bin/bash
# Second version (2026-12-08), machine 1. Runs the history (history.sh) can only read:
#   R10 parameter blocks from the deprecated generator, unchanged, for other round numbers (for R8 and the timing runs)
#   R8  the authors' BLS12-381 instance files of 2021-03-31 (R_P = 56), run unchanged; the revert of 2021-04-01 as the control;
#       the files of 2020-06-18 (Python 2 syntax: run as a copy with only the print statements changed)
#   R9  every distinct version of the authors' round-number calculators, t = 2 to 13, this prime, 128 bits
# Every changed copy of an authors' script is made here by sed or by appended call lines, and its diff (or a count of it) is printed.
H=~/authors-script; cd $H; export MAMBA_ROOT_PREFIX=$H/mm; MM=$H/bin/micromamba; S="$MM run -n sage sage"
R=0x73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001
B=0x30644e72e131a029b85045b68181585d2833e84879b9709143e1f593f0000001
H3=3fb8310b0e962b75bffec5f9cfcbf3f965a7b1d2dcac8d95ccb13d434e08e5fa   # proposal: hash(1, 2), t = 3
H5=2ebfd520dd8b5f26dfdc74e4ca0861495e119e6b43f7df3369dbb2f190cd5866   # proposal: hash(1, 2, 3, 4), t = 5
G=$H/hadeshash; P=$H/params.txt; mkdir -p hist-runs && cd hist-runs
block() { sed -n "/^T $1 /,/^T /p" $P | grep -v '^T'; }
list() { awk -v k="^$1 = " '$0 ~ k {f=1} f {print} f && /\][[:space:]]*$/ && !/\[\[/ {exit} f && /\]\][[:space:]]*$/ {exit}' "$2" | grep -oE "0x[0-9a-fA-F]+" | sed 's/^0x//' | tr 'A-F' 'a-f'; }
nums() { awk 'p{print; p=0} /^Round constants for GF\(p\):$/||/^MDS matrix:$/{p=1}' "$1" | grep -oE "0x[0-9a-f]+" | sed 's/^0x//'; }
gv() { git -C $G show $1:$2; }
s0() { grep -A1 '^Output:$' "$1" | tail -1 | grep -oE "0x[0-9a-f]+" | head -1 | sed 's/^0x//'; }
echo "repository $(git -C $G rev-parse HEAD); $($S --version 2>&1 | tail -1)"

echo "== R10. the deprecated generator generate_parameters_grain.sage (208b5a16, unchanged) with R_F = 8 and other R_P"
gv HEAD code/generate_parameters_grain.sage > generate_parameters_grain.sage
echo "sha256 $(sha256sum < generate_parameters_grain.sage | cut -c1-64)"
for a in "3 57" "5 57" "11 66" "12 60" "13 65"; do set -- $a
  [ -s grain_$1_$2.log ] || $S generate_parameters_grain.sage 1 0 255 $1 8 $2 $R > grain_$1_$2.log 2>&1 &
done; wait
mkdir -p blocks
for t in 3 11 12 13; do rp=$([ $t = 3 ] && echo 56 || echo 57); { echo "T $t 8 $rp"; block $t; } > blocks/t${t}_rp$rp.txt; done
for a in "3 57" "11 66" "12 60" "13 65"; do set -- $a; { echo "T $1 8 $2"; nums grain_$1_$2.log; } > blocks/t$1_rp$2.txt; done
for f in blocks/*.txt; do echo "$f: $(head -1 $f), $(($(wc -l < $f) - 1)) numbers, $(tail -n +2 $f | awk 'length($0) != 64' | wc -l) not of 64 hex digits"; done
cmp -s <(tail -n +2 blocks/t3_rp57.txt) <(list round_constants $G/code/poseidonperm_x5_255_3.sage; list MDS_matrix $G/code/poseidonperm_x5_255_3.sage) \
  && echo "control: blocks/t3_rp57 equals the published poseidonperm_x5_255_3.sage (R_P = 57)" || echo "control: blocks/t3_rp57 DIFFERS from the published file"

echo
echo "== R8a. 2021-03-31 (59898e2): the BLS12-381 instance files with R_P = 56, run unchanged; control: the same files after the revert (659de89)"
for w in 3 5; do for c in 59898e2 659de89; do
  gv $c code/poseidonperm_x5_255_$w.sage > perm_${c}_$w.sage
  echo "$c poseidonperm_x5_255_$w.sage: sha256 $(sha256sum < perm_${c}_$w.sage | cut -c1-16), $(grep -E '^R_P = ' perm_${c}_$w.sage)"
  $S perm_${c}_$w.sage > perm_${c}_$w.log 2>&1; echo "  exit $?"
  cmp -s <(list round_constants perm_${c}_$w.sage; list MDS_matrix perm_${c}_$w.sage) <(block $w) \
    && echo "  constants: EQUAL to the proposal's t=$w block" || echo "  constants: differ from the proposal's t=$w block"
  o=$(s0 perm_${c}_$w.log); e=$([ $w = 3 ] && echo $H3 || echo $H5)
  echo "  output state[0] = $o  $([ "$o" = "$e" ] && echo 'EQUALS the proposal' || echo 'differs from the proposal')"
  out=$(grep -A1 '^Output:$' perm_${c}_$w.log | tail -1)
  tv=$(gv $c code/test_vectors.txt | awk -v h="# poseidonperm_x5_255_$w" '$0==h{f=1} f&&/^Output:$/{getline; print; exit}')
  echo "  whole output list equals test_vectors.txt of the same commit: $([ -n "$out" ] && [ "$out" = "$tv" ] && echo yes || echo NO)"
done; done

echo
echo "== R8b. 2020-06-18 (d9382db): t=3 (R_P = 56) and t=5 (R_P = 57). Python 2 print statements: a copy with only those changed (sed)"
for w in 3 5; do gv d9382db code/poseidonperm_x5_255_$w.sage > june_$w.sage
  sed -E 's/^( *)print (.*)$/\1print(\2)/' june_$w.sage > june_${w}_py3.sage
  echo "-- t=$w: $(grep -E '^R_P = ' june_$w.sage); diff of the copy:"; diff june_$w.sage june_${w}_py3.sage | grep '^[<>]' | cut -c1-110
  $S june_${w}_py3.sage > june_${w}_py3.log 2>&1; echo "  exit $?"
  o=$(s0 june_${w}_py3.log); e=$([ $w = 3 ] && echo $H3 || echo $H5)
  echo "  output state[0] = $o  $([ "$o" = "$e" ] && echo 'EQUALS the proposal' || echo 'differs from the proposal')"
done
cmp -s <(list round_constants june_5.sage; list MDS_matrix june_5.sage) <(nums grain_5_57.log) \
  && echo "the June 2020 t=5 file equals the deprecated generator with R_P = 57 ($(nums grain_5_57.log | wc -l) numbers)" \
  || echo "the June 2020 t=5 file DIFFERS from the deprecated generator with R_P = 57"
echo "-- t=3 with the two bugs fixed on 2021-03-07 (M * state instead of state * M; the matrix also in the last round), by sed:"
sed -E -e 's/list\(vector\(state_words\) \* MDS_matrix_field\)/list(MDS_matrix_field * vector(state_words))/' \
  -e 's/for r in range\(0, R_f - 1\):/for r in range(0, R_f):/' \
  -e '/# Last round \(no matrix multiplication\)/,/^    return state_words/{/^    return state_words/!d}' june_3_py3.sage > june_3_fixed.sage
diff june_3_py3.sage june_3_fixed.sage | cut -c1-110
$S june_3_fixed.sage > june_3_fixed.log 2>&1; echo "  exit $?"
o=$(s0 june_3_fixed.log); echo "  output state[0] = $o  $([ "$o" = "$H3" ] && echo 'EQUALS the proposal' || echo 'differs from the proposal')"

echo
echo "== R9. round-number calculators: every distinct version, this prime (255 bits), x^5, 128 bits, t = 2 to 13"
[ -x $H/mm/envs/py2/bin/python ] || $MM create -y -q -n py2 -c conda-forge python=2.7 pycryptodome > py2env.log 2>&1
PY2="$MM run -n py2 python"; PY3="$MM run -n py python"
echo "python 2: $($PY2 --version 2>&1), pycryptodome $($PY2 -c 'import Crypto; print(Crypto.__version__)' 2>&1); python 3: $($PY3 --version 2>&1)"
echo "-- 2019 versions (code/scripts/calc_round_numbers.py), command line <N> <t> <M> <field> <sbox> = 255t t 128 1 1, run unchanged."
echo "   12be4ee and f07495e print their recommendation without margin, 9d80ec0 with. A copy cut after the recommendation adds one"
echo "   line that prints the other setting."
for c in 12be4ee f07495e 9d80ec0; do gv $c code/scripts/calc_round_numbers.py > calc_$c.py
  other=$([ $c = 9d80ec0 ] && echo False || echo True)
  { sed -n '1,/^print "Size cost =", ret_fixed\[3\]$/p' calc_$c.py; echo "print \"OTHER MARGIN ($other):\", calc_final_numbers_fixed($other)"; } > calc_${c}_other.py
  echo "$c: sha256 $(sha256sum < calc_$c.py | cut -c1-16); the copy keeps lines 1-$(($(wc -l < calc_${c}_other.py) - 1)) of $(wc -l < calc_$c.py) and adds: $(tail -1 calc_${c}_other.py)"
done
for c in 12be4ee f07495e 9d80ec0; do for t in 2 3 4 5 6 7 8 9 10 11 12 13; do
  echo "$PY2 calc_$c.py $((255 * t)) $t 128 1 1 > calc_${c}_$t.log 2>&1"; echo "$PY2 calc_${c}_other.py $((255 * t)) $t 128 1 1 > calc_${c}_other_$t.log 2>&1"
done; done | xargs -P 8 -I{} bash -c '{}'
for c in 12be4ee f07495e 9d80ec0; do for t in 2 3 4 5 6 7 8 9 10 11 12 13; do
  echo "$c t=$t: unchanged $(grep -E '^R_(F|P) =' calc_${c}_$t.log | tr '\n' ' ')| $(grep '^OTHER MARGIN' calc_${c}_other_$t.log)"
done; done
echo "-- 2020-06-18 (d9382db, Python 2) and 2021-03-31 (59898e2, Python 3): prime-based. Unchanged (random primes), then with the exact"
echo "   primes: the lines after '# Single tests' replaced by call lines"
gv d9382db code/calc_round_numbers.py > calc_d9382db.py; gv 59898e2 code/calc_round_numbers.py > calc_59898e2.py
$PY2 calc_d9382db.py > calc_d9382db_unchanged.log 2>&1; echo "d9382db unchanged: exit $?; first lines: $(head -5 calc_d9382db_unchanged.log | tr '\n' ' ')"
$PY3 calc_59898e2.py > calc_59898e2_unchanged.log 2>&1; echo "59898e2 unchanged: exit $?; all it prints (255, 255, 254, 254 bits with t = 3, 5, 3, 5, then 64 bits t=24): $(cat calc_59898e2_unchanged.log | tr '\n' ' ')"
for c in d9382db 59898e2; do sed '/^# Single tests/,$d' calc_$c.py > calc_${c}_exact.py
  for p in R B; do for t in 2 3 4 5 6 7 8 9 10 11 12 13; do v=${!p}
    if [ $c = d9382db ]; then echo "print '$p t=$t with margin', calc_final_numbers_fixed($v, $t, 5, 128, True), 'without', calc_final_numbers_fixed($v, $t, 5, 128, False)"
    else echo "print('$p t=$t with margin', calc_final_numbers_fixed($v, $t, 5, 128, True), 'without', calc_final_numbers_fixed($v, $t, 5, 128, False))"; fi
  done; done >> calc_${c}_exact.py
  echo "$c: the copy keeps $(grep -c '' < <(sed '/^# Single tests/,$d' calc_$c.py)) of $(wc -l < calc_$c.py) lines and adds $(grep -c "^print.*t=.*with margin" calc_${c}_exact.py) call lines"
done
$PY2 calc_d9382db_exact.py > calc_d9382db_exact.log 2>&1; echo "d9382db exact: exit $?"; cat calc_d9382db_exact.log
$PY3 calc_59898e2_exact.py > calc_59898e2_exact.log 2>&1; echo "59898e2 exact: exit $?"; cat calc_59898e2_exact.log
echo "-- generate_params_poseidon.sage, the three versions whose round-number code differs: a38e1c1 (2022-07-17), 32d64c0 (2023-03-14),"
echo "   053a139 (2023-05-02, = 208b5a16). Copy: CR removed, everything from 'FILE = None' on removed, one print line added"
for c in a38e1c1 32d64c0 053a139; do
  gv $c code/generate_params_poseidon.sage > gp_$c.orig
  { tr -d '\r' < gp_$c.orig | sed '/^FILE = None$/,$d'; echo 'print("ROUNDS with margin", ROUND_NUMBERS[:2], "without", calc_final_numbers_fixed(PRIME_NUMBER, NUM_CELLS, ALPHA, SECURITY_LEVEL, False)[:2])'; } > gp_$c.sage
  echo "$c: sha256 $(sha256sum < gp_$c.orig | cut -c1-16); the copy keeps $(($(wc -l < gp_$c.sage) - 1)) of $(wc -l < gp_$c.orig) lines"
  for t in 2 3 4 5 6 7 8 9 10 11 12 13; do cp gp_$c.sage gp_${c}_$t.sage; done
done
for c in a38e1c1 32d64c0 053a139; do for t in 2 3 4 5 6 7 8 9 10 11 12 13; do echo "$S gp_${c}_$t.sage 1 0 255 $t 5 128 $R > gp_${c}_$t.log 2>&1"; done; done | xargs -P 8 -I{} bash -c '{}'
for c in a38e1c1 32d64c0 053a139; do for t in 2 3 4 5 6 7 8 9 10 11 12 13; do echo "$c t=$t: $(grep '^ROUNDS' gp_${c}_$t.log)"; done; done
