#!/bin/sh
# Makes a private copy of the installed SBF SDK whose platform-tools link points at
# ~/.cache/solana/v1.58 (the release that builds sBPF v3), so that nothing global changes.
# Usage: scripts/sbf-sdk.sh <dest dir>; then cargo build-sbf --sbf-sdk <dest> --tools-version v1.58 --no-rustup-override --arch v3
set -eu
dest=$1
exe=$(command -v cargo-build-sbf)
sdk=$(cd "$(dirname "$(readlink -f "$exe" 2>/dev/null || echo "$exe")")" && pwd)/platform-tools-sdk/sbf
tools=$HOME/.cache/solana/v1.58/platform-tools
[ -x "$tools/rust/bin/cargo" ] || { echo "platform-tools v1.58 missing in $tools"; exit 1; }
mkdir -p "$dest/dependencies"
cp -R "$sdk/scripts" "$sdk/c" "$dest/"
cp "$sdk/env.sh" "$sdk/syscalls.txt" "$dest/"
for p in "$sdk"/dependencies/*; do
  n=$(basename "$p"); [ "$n" = platform-tools ] && continue
  if [ -L "$p" ]; then ln -sfn "$(readlink "$p")" "$dest/dependencies/$n"; elif [ -f "$p" ]; then cp "$p" "$dest/dependencies/$n"; fi
done
ln -sfn "$tools" "$dest/dependencies/platform-tools"
echo "private SDK in $dest -> $tools"
