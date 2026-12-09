#!/bin/bash
# What other libraries and the Solana Foundation example use, from public sources cloned by fetch-sources.sh. Shell only; prints what it compares.
#   ./compat.sh <sources folder> <proposal params file>
# Sources folder layout (made by fetch-sources.sh): pe/ (program-examples at afbb92d6), jmagan/ (poseidon-bls12381-circom at d4f60a7e),
# crate/x/soroban-poseidon-25.0.1/, ark/ (arkworks crypto-primitives), gnark/ and gnark-crypto/, hadeshash/ (at 208b5a16).
S=$1; P=$2; set -u
hex64() { grep -oE "0x[0-9a-f]+" | sed 's/^0x//' | awk '{printf "%064s\n",$0}' | tr ' ' 0; }
blk() { sed -n "/^T $1 /,/^T /p" $P | grep -v '^T'; }
echo "proposal file sha256: $(shasum -a 256 $P | cut -c1-64)"
echo "== 1. Solana Foundation example (program-examples afbb92d6, poseidon-onchain/after/pinocchio): numbers, output element, constants"
E=$S/pe/cryptography/bn254-to-bls12-381/poseidon-onchain/after/pinocchio/program/src/poseidon.rs
grep -n -E "^const (FULL|PARTIAL)_ROUNDS|state\[1\], &ONE|The state starts as" $E
H=$S/hadeshash/code/poseidonperm_x5_255_3.sage
ex=$(awk '/^static ROUND_CONSTANTS/{f=1} f' $E | grep -oE '"[0-9a-f]{64}"' | tr -d '"'); exm=$(awk '/^static MDS/{f=1} f&&/\]\);/{f=0} f' $E | grep -oE '"[0-9a-f]{64}"' | tr -d '"')
pu=$(grep -E "^round_constants = " $H | hex64); pum=$(grep -E "^MDS_matrix = " $H | hex64)
[ "$ex" = "$pu" ] && [ "$exm" = "$pum" ] && echo "example constants and matrix = hadeshash poseidonperm_x5_255_3.sage (R_P = $(grep '^R_P' $H | cut -d' ' -f3)): $(echo "$ex" | wc -l | tr -d ' ') + $(echo "$exm" | wc -l | tr -d ' ') numbers" || echo "example: DIFFERENT from the published instance"
[ "$(printf '%s\n%s\n' "$ex" "$exm")" = "$(blk 3)" ] && echo "example = proposal t=3: yes (unexpected)" || echo "control: example = proposal t=3? no, as expected (other R_P, so other seed)"
echo "== 2. poseidon-bls12381-circom (jmagan, d4f60a7e): round table, state layout, output; constants per width"
C=$S/jmagan/circuits; grep -n -E "N_P_ARRAY\[16\] =|ark\[i\]\.in\[j\] <== 0|in\[j - 1\]|^    out <==" $C/poseidon255.circom
ok=0; for t in 2 3 4 5 6 7 8 9 10 11 12 13; do
  c=$(awk -v t=$t '/function CONSTANTS/{f=1} /function MATRIX/{f=0} f && $0 ~ "if \\(t == "t"\\)"{g=1; next} g && /return/{print; exit}' $C/poseidon255_constants.circom | hex64)
  m=$(awk -v t=$t '/function MATRIX/{f=1} f && $0 ~ "if \\(t == "t"\\)"{g=1} g' $C/poseidon255_constants.circom | awk 'f==0 && /return/{f=1} f{print} f && /\];/{exit}' | hex64)
  [ "$(printf '%s\n%s\n' "$c" "$m")" = "$(blk $t)" ] && ok=$((ok+1)) || echo "t=$t DIFFERENT"; [ $t = 3 ] && C3="$c"; done
echo "circom constants equal to the proposal: $ok of 12 widths"
[ "$C3" = "$pu" ] && echo "control FAILED" || echo "control: circom t=3 against the published 57-round instance: different, as expected"
echo "== 3. soroban-poseidon 25.0.1: state layout, output, BLS12-381 presets"
X=$S/crate/x/soroban-poseidon-25.0.1/src/poseidon; (cd $X && grep -n -E "self.state.set\(i \+ CAPACITY|self.state.get_unchecked\(0\)|We do not round up rounds_p|Circom rounds up" sponge.rs params.rs | cut -c1-180)
for t in 2 3 4 5 6; do rp=$(awk "/impl PoseidonConfig<$t, BlsScalar>/{f=1} f&&/ROUNDS_P/{print; exit}" $X/sponge.rs | tr -s " "); r=$(awk "/fn get_rc_bls12_381_t_$t\(/{f=1} f&&/^}/{f=0} f" $X/params.rs | hex64); m=$(awk "/fn get_mds_bls12_381_t_$t\(/{f=1} f&&/^}/{f=0} f" $X/params.rs | hex64)
  [ "$(printf '%s\n%s\n' "$r" "$m")" = "$(blk $t)" ] && echo "t=$t: soroban constants = proposal ($(echo "$r" | wc -l | tr -d ' ') + $(echo "$m" | wc -l | tr -d ' ')) $rp" || echo "t=$t: DIFFERENT ($(echo "$r" | wc -l | tr -d ' ') + $(echo "$m" | wc -l | tr -d ' ')) $rp"; done
echo "== 4. arkworks crypto-primitives: CRH output and sponge layout"
A=$S/ark/crypto-primitives/src; grep -n -E "squeeze_field_elements::<F>\(1\)|Ok\(res\[0\]\)" $A/crh/poseidon/mod.rs | head -2; (cd $A && grep -n -E "self.state\[self.parameters.capacity \+ i \+ rate_start_index\] \+= element|pub state: Vec<F>|pub fn find_poseidon_ark_and_mds" sponge/poseidon/*.rs | head -4)
echo "== 5. gnark and gnark-crypto: hash packages for BLS12-381 (original Poseidon present?)"
ls $S/gnark-crypto/ecc/bls12-381/fr | grep -i -E "poseidon|mimc" | tr '\n' ' '; echo; ls $S/gnark/std/hash $S/gnark/std/permutation | grep -i -E "poseidon|mimc" | tr '\n' ' '; echo
echo "== 6. circomlib (iden3, BN254 only): round table and output"
grep -n -E "N_ROUNDS_P\[16\]|initialState <== 0|out <== pEx.out\[0\]" $S/circomlib-poseidon.circom
