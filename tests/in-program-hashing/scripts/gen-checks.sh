#!/bin/sh
# Runs the generator's checks on this Mac without rebuilding the sBPF program (build-modexp.sh does
# both). Three runs, each with its own log and output folder:
#   logs/gen.log        the real construction: vectors, 200 random pairs, edges, chain, bound check
#   logs/gen-mut.log    control: round constant number 7 + 1 (must fail the vectors)
#   logs/gen-weakd.log  control: D lowered by a multiple of r (sampling passes, the bound check must fail)
# Then it checks that the workspaces written now are the ones the VMs ran (bin/).
# Its own output: logs/gen-checks.log
set -u
exec > "$(cd "$(dirname "$0")/.." && pwd)/logs/gen-checks.log" 2>&1
echo "# $(date -u +%FT%TZ) $(uname -sm)"
T=$(cd "$(dirname "$0")/.." && pwd)
A=$T/../../simd-poseidon-bls-doc/v5/assets
(cd "$T/gen" && cargo +1.98.1 build --release --offline -q 2>&1 | grep -v "never used\|field.rs\|^ *|\|^$\|= note" )
G=$T/gen/target/release/ipnt-gen
$G "$A/bls12381_x5_params.txt" "$A/test-vectors.json" "$T/gen/out" > "$T/logs/gen.log" 2>&1; echo "gen: exit $?"
$G "$A/bls12381_x5_params.txt" "$A/test-vectors.json" "$T/gen/out-mut" --mutate 7 > "$T/logs/gen-mut.log" 2>&1; echo "gen --mutate 7 (control): exit $?"
$G "$A/bls12381_x5_params.txt" "$A/test-vectors.json" "$T/gen/out-weakd" --weak-d > "$T/logs/gen-weakd.log" 2>&1; echo "gen --weak-d (control): exit $?"
for p in ":" "-mut:-mut"; do
  s=${p%%:*}; b=${p##*:}
  if cmp -s "$T/gen/out$s/workspace.bin" "$T/bin/workspace$b.bin" && cmp -s "$T/gen/out$s/consts.rs" "$T/bin/consts-modexp$b.rs"; then
    echo "gen/out$s: workspace and constants identical to bin/ (the files the VMs ran)"
  else
    echo "gen/out$s: DIFFERENT from bin/"
  fi
done
cmp -s "$T/gen/out/ws_hash.s" "$T/modexp-program/src/gen/ws_hash.s" && echo "gen/out/ws_hash.s identical to the program source that was built"
