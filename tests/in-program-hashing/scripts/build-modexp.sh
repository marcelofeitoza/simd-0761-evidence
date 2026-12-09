#!/bin/sh
# Generates, checks and builds the SIMD-0529 program on this Mac (small build).
#   scripts/build-modexp.sh [extra ipnt-gen args, e.g. --mutate 5]
# Output: bin/poseidon-bls-modexp<suffix>.so, bin/workspace<suffix>.bin, logs/gen<suffix>.log
set -eu
T=$(cd "$(dirname "$0")/.." && pwd)
A=$T/../../simd-poseidon-bls-doc/v5/assets
SUF=${SUF:-}
mkdir -p "$T/bin" "$T/logs"
(cd "$T/gen" && cargo +1.98.1 build --release --offline -q)
set +e
"$T/gen/target/release/ipnt-gen" "$A/bls12381_x5_params.txt" "$A/test-vectors.json" "$T/gen/out$SUF" "$@" > "$T/logs/gen$SUF.log" 2>&1
st=$?
set -e
tail -25 "$T/logs/gen$SUF.log"
cp "$T/gen/out$SUF/consts.rs" "$T/gen/out$SUF/ws_hash.s" "$T/modexp-program/src/gen/"
cp "$T/gen/out$SUF/workspace.bin" "$T/bin/workspace$SUF.bin"
cp "$T/gen/out$SUF/expected-chain-le.txt" "$T/bin/expected-chain-le$SUF.txt"
cp "$T/gen/out$SUF/cases-le.txt" "$T/bin/cases-le$SUF.txt"
cp "$T/gen/out$SUF/consts.rs" "$T/bin/consts-modexp$SUF.rs"
[ -d "$T/target/sbf-sdk" ] || "$T/scripts/sbf-sdk.sh" "$T/target/sbf-sdk"
PT=$HOME/.cache/solana/v1.58/platform-tools
export PATH=$PT/rust/bin:$HOME/.local/share/solana/install/active_release/bin:$PATH RUSTC=$PT/rust/bin/rustc RUSTC_BOOTSTRAP=1
(cd "$T/modexp-program" && cargo-build-sbf --sbf-sdk "$T/target/sbf-sdk" --tools-version v1.58 --no-rustup-override --arch v3 --sbf-out-dir "$T/target/sbf-out" 2>&1 | tail -2)
cp "$T/target/sbf-out/poseidon_bls_modexp.so" "$T/bin/poseidon-bls-modexp$SUF.so"
shasum -a 256 "$T/bin/poseidon-bls-modexp$SUF.so" "$T/bin/workspace$SUF.bin"
echo "generator exit status: $st"
