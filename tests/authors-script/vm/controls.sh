#!/bin/bash
# Controls and further runs (R1 controls, R2 control, R3, R5, R6). Every changed copy of an authors' script is made here by sed,
# and its diff against the original is printed, so the change can be read in the log.
H=~/authors-script; cd $H; export MAMBA_ROOT_PREFIX=$H/mm; S="$H/bin/micromamba run -n sage sage"
R=0x73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001
B=0x30644e72e131a029b85045b68181585d2833e84879b9709143e1f593f0000001
C=$H/hadeshash/code; mkdir -p ctl && cd ctl
nums() { awk 'p{print; p=0} /^Round constants for GF\(p\):$/||/^MDS matrix:$/{p=1}' "$1" | grep -oE "0x[0-9a-f]+"; }
pubnums() { grep -E "^(round_constants|MDS_matrix) = " "$1" | grep -oE "0x[0-9a-f]+"; }
echo "== C1 control: S-box tag 1 in the seed (the script's x^-1 setting; alpha stays 5 for the round numbers), t=3"
mkdir -p tag1 && (cd tag1 && cp $C/generate_params_poseidon.sage . && $S generate_params_poseidon.sage 1 1 255 3 5 128 $R > out.log 2>&1)
echo "tag 1: $(head -1 tag1/poseidon_params_n255_t3_alpha5_M128.txt); first constant $(nums tag1/poseidon_params_n255_t3_alpha5_M128.txt | head -1)"
echo "tag 0: $(head -1 $H/gen/3/poseidon_params_n255_t3_alpha5_M128.txt); first constant $(nums $H/gen/3/poseidon_params_n255_t3_alpha5_M128.txt | head -1)"
echo "numbers in common between tag 1 and tag 0: $(comm -12 <(nums tag1/poseidon_params_n255_t3_alpha5_M128.txt | sort) <(nums $H/gen/3/poseidon_params_n255_t3_alpha5_M128.txt | sort) | wc -l)"
echo "== C2 control: BN254 prime, current script, every width (Bn254X5 deploys 56 57 56 60 60 63 64 63 60 66 60 65)"
for t in 2 3 4 5 6 7 8 9 10 11 12 13; do mkdir -p bn/$t; cp $C/generate_params_poseidon.sage bn/$t/; done
for t in 2 3 4 5 6 7 8 9 10 11 12 13; do echo "cd bn/$t && sage generate_params_poseidon.sage 1 0 254 $t 5 128 $B > out.log 2>&1"; done | xargs -P 12 -I{} $H/bin/micromamba run -n sage bash -c '{}'
for t in 2 3 4 5 6 7 8 9 10 11 12 13; do echo "BN254 t=$t: $(head -1 bn/$t/poseidon_params_n254_t${t}_alpha5_M128.txt)"; done
echo "== C3: deprecated generator (takes RF and RP on the command line)"
cp $C/generate_parameters_grain.sage .
run_grain() { [ -s grain_$1_$2_$3_$5.log ] || $S generate_parameters_grain.sage 1 0 $4 $1 $2 $3 $5 > grain_$1_$2_$3_$5.log 2>&1; }
for a in "3 8 56 255 $R" "3 8 57 255 $R" "5 8 60 255 $R" "13 8 57 255 $R" "13 8 58 255 $R" "3 8 57 254 $B" "5 8 60 254 $B"; do set -- $a; run_grain $@ &
done; wait
head -c 400 grain_3_8_56_$R.log; echo
for t in 3 13; do rp=$([ $t = 3 ] && echo 56 || echo 57)
  if diff <(nums grain_${t}_8_${rp}_$R.log | sed 's/^0x//') <(sed -n "/^T $t /,/^T /p" $H/params.txt | grep -v '^T') > /dev/null; then echo "t=$t RP=$rp: deprecated generator equals the proposal's file ($(nums grain_${t}_8_${rp}_$R.log | wc -l) numbers)"; else echo "t=$t RP=$rp: DIFFERENT"; fi; done
echo "control RP+1: t=3 RP=57 has $(comm -12 <(nums grain_3_8_57_$R.log | sort) <(nums grain_3_8_56_$R.log | sort) | wc -l) numbers in common with RP=56; t=13 RP=58 with RP=57: $(comm -12 <(nums grain_13_8_58_$R.log | sort) <(nums grain_13_8_57_$R.log | sort) | wc -l)"
echo "== C5: published instance files against the deprecated generator with their own round numbers"
for i in "255_3 3 8 57 255 $R" "255_5 5 8 60 255 $R" "254_3 3 8 57 254 $B" "254_5 5 8 60 254 $B"; do set -- $i
  if diff <(pubnums $C/poseidonperm_x5_$1.sage) <(nums grain_$2_$3_$4_$6.log) > /dev/null; then echo "poseidonperm_x5_$1: all $(pubnums $C/poseidonperm_x5_$1.sage | wc -l) numbers equal"; else echo "poseidonperm_x5_$1: DIFFERENT"; fi; done
echo "== C6: the published permutation scripts, run unchanged, against test_vectors.txt (the Output list)"
# Fixed on 2026-12-08. The first run compared the 'Output (concat):' line, a concatenation that test_vectors.txt does not contain,
# so controls.log of that run shows DIFFERENT for all four. The comparison is now the one of controls2.sh, which gave 'equals' for all four.
for i in 255_3 255_5 254_3 254_5; do $S $C/poseidonperm_x5_$i.sage > perm_$i.log 2>&1
  o=$(grep -A1 '^Output:$' perm_$i.log | tail -1); e=$(awk -v h="# poseidonperm_x5_$i" '$0==h{f=1} f&&/^Output:$/{getline; print; exit}' $C/test_vectors.txt)
  [ -n "$o" ] && [ "$o" = "$e" ] && echo "poseidonperm_x5_$i: output list equals test_vectors.txt" || echo "poseidonperm_x5_$i: DIFFERENT"; done
echo "== R6: the published t=3 permutation script with the proposal's RP and the script's own output for t=3; input [0, 1, 2]"
G=$H/gen/3/poseidon_params_n255_t3_alpha5_M128.txt
RC=$(grep -A1 '^Round constants for GF(p):$' $G | tail -1); MD=$(grep -A1 '^MDS matrix:$' $G | tail -1)
sed -e 's/^R_P = 57$/R_P = 56/' -e "s/^round_constants = .*/round_constants = $RC/" -e "s/^MDS_matrix = .*/MDS_matrix = $MD/" $C/poseidonperm_x5_255_3.sage > perm56.sage
diff $C/poseidonperm_x5_255_3.sage perm56.sage | cut -c1-120
$S perm56.sage > perm56.log 2>&1; grep -A1 '^Output:$' perm56.log | cut -c1-80
echo "state[0] = $(grep -A1 '^Output:$' perm56.log | tail -1 | grep -oE "0x[0-9a-f]+" | head -1)   proposal: 0x3fb8310b0e962b75bffec5f9cfcbf3f965a7b1d2dcac8d95ccb13d434e08e5fa"
echo "control, the unchanged published script (RP 57): state[0] = $(grep -A1 '^Output:$' perm_255_3.log | tail -1 | grep -oE "0x[0-9a-f]+" | head -1)"
# R3 and the R2 control were here in the first run; their sed patterns missed the CRLF line ends of generate_params_poseidon.sage,
# so nothing was changed (controls.log shows empty COUNT lines and weak matrices passing). controls2.sh does both correctly.
