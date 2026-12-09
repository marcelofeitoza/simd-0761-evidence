#!/bin/sh
# Builds the sol_multi3 variants of plain-rust's field code for sBPF v3 (this Mac, small build).
#   v5+m3   5 limbs of 52 bits, volatile loads (unsafe), every limb product by sol_multi3
#   v5s+m3  the same, safe Rust
#   v2a+m3  4 limbs of 64 bits (Montgomery, sparse partial rounds), limb product by sol_multi3
#   v5      control: v5 without m3 (the compiler's software 128-bit multiply)
set -eu
T=$(cd "$(dirname "$0")/.." && pwd)
PT=$HOME/.cache/solana/v1.58/platform-tools
export PATH=$PT/rust/bin:$HOME/.local/share/solana/install/active_release/bin:$PATH RUSTC=$PT/rust/bin/rustc
[ -d "$T/target/sbf-sdk" ] || "$T/scripts/sbf-sdk.sh" "$T/target/sbf-sdk"
mkdir -p "$T/bin"
for f in "v5 m3" "v5s m3" "v2a m3" "v5"; do
  name=$(echo "$f" | tr ' ' '-')
  (cd "$T/multi3-program" && cargo-build-sbf --sbf-sdk "$T/target/sbf-sdk" --tools-version v1.58 --no-rustup-override --arch v3 \
     --features "$f" --sbf-out-dir "$T/target/sbf-out-m3" -- --target-dir "$T/target/m3-$name" 2>&1 | grep -E "^error|warning: unused|Finished" | head -5)
  cp "$T/target/sbf-out-m3/poseidon_bls_multi3.so" "$T/bin/poseidon-bls-multi3-$name.so"
  echo "$name: $($PT/llvm/bin/llvm-objdump -d "$T/bin/poseidon-bls-multi3-$name.so" | grep -c 'call -0x24f092ed') static calls of sol_multi3"
done
shasum -a 256 "$T"/bin/poseidon-bls-multi3-*.so
