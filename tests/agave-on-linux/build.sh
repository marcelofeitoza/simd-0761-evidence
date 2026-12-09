#!/bin/bash
# Builds Agave 5426d0ee four times into ~/shared/agave/{U,P,N,W}/bin, on Linux x86-64, with the Rust version Agave pins.
#   U untouched   P the three patches   N P without the three lines of the gate   W P with one wrong digit in one constant
# The patches are in ~/agave-edge/patches. One source folder and one target folder: each build is made by editing the same
# files in place, so cargo sees every change by its time stamp. Nothing is reused from another path.
set -eux
. ~/.cargo/env
J=${J:-48}
W=~/agave-edge; S=$W/src; OUT=~/shared/agave; P=$W/patches
AGAVE=5426d0eec802b30661120a70fe3d48c7e0518434; SDK=916c242ffb0dd7318de6ff6b8996bf13aceb50ae
PLACEHOLDER=EqxSSjYTcCk14ue5Q7pZKkgPAxePHJz23kJazY4nqeRU
CONSTANT=0x4aa40fe16bb7bf8206d7018d2a32aa2269d277d36eb08ebe11e5c42da1276579  # last round of the 12-input hash
export CARGO_TARGET_DIR=$W/target
mkdir -p $S $OUT
[ -d $S/agave ] || { git init -q $S/agave; git -C $S/agave fetch -q --depth 1 https://github.com/anza-xyz/agave $AGAVE; git -C $S/agave checkout -q FETCH_HEAD; }
[ -d $S/sdk ] || { git init -q $S/sdk; git -C $S/sdk fetch -q --depth 1 https://github.com/anza-xyz/solana-sdk $SDK; git -C $S/sdk checkout -q FETCH_HEAD; }
git -C $S/agave rev-parse HEAD; git -C $S/sdk rev-parse HEAD
cat $S/agave/rust-toolchain.toml
cd $S/agave

build() { # <letter> [extra cargo arguments]
  local k=$1; shift
  (cd $S/agave && cargo build --release --locked -j $J -p agave-validator -p solana-genesis -p solana-keygen -p solana-cli \
     --bin agave-validator --bin solana-genesis --bin solana-keygen --bin solana)
  (cd $S/agave/dev-bins && cargo build --release --locked -j $J -p agave-ledger-tool --bin agave-ledger-tool "$@")
  mkdir -p $OUT/$k/bin
  cp $CARGO_TARGET_DIR/release/{agave-validator,solana-genesis,solana-keygen,solana,agave-ledger-tool} $OUT/$k/bin/
  git -C $S/agave diff > $OUT/$k/agave.diff; git -C $S/sdk diff -- poseidon/Cargo.toml poseidon/src/lib.rs > $OUT/$k/sdk.diff
  $OUT/$k/bin/agave-validator --version
}

git reset -q --hard; git -C $S/sdk reset -q --hard; git -C $S/sdk clean -fdq
build U

# ---------------- P
[ -f $OUT/P/feature-keypair.json ] || { mkdir -p $OUT/P; $OUT/U/bin/solana-keygen new --no-bip39-passphrase --silent --force -o $OUT/P/feature-keypair.json >/dev/null; }
F=$($OUT/U/bin/solana-keygen pubkey $OUT/P/feature-keypair.json)
git apply $P/1-agave-5426d0ee-gate.patch $P/3-agave-5426d0ee-bump.patch
git -C $S/sdk apply $P/2-solana-sdk-916c242f.patch
sed -i 's/^version = "5.0.1"/version = "6.0.0"/' $S/sdk/poseidon/Cargo.toml; grep -q '^version = "6.0.0"' $S/sdk/poseidon/Cargo.toml
sed -i "s/$PLACEHOLDER/$F/" feature-set/src/lib.rs; grep -q $F feature-set/src/lib.rs
sed -i 's#^\[patch.crates-io\]#[patch.crates-io]\nsolana-poseidon = { path = "../sdk/poseidon" }#' Cargo.toml; grep -A1 '^\[patch.crates-io' Cargo.toml
C="patch.crates-io.solana-poseidon.path=\"$S/sdk/poseidon\""
cargo update -p solana-poseidon
(cd dev-bins && cargo update -p solana-poseidon --config "$C")
build P --config "$C"

# ---------------- N: P without the gate
grep -n 'parameters == 1 &&' syscalls/src/lib.rs
sed -i '/if parameters == 1 && !invoke_context.get_feature_set().enable_poseidon_bls12_381 {/,+2d' syscalls/src/lib.rs
! grep -q 'parameters == 1 &&' syscalls/src/lib.rs
build N --config "$C"

# ---------------- W: P with one wrong digit
git checkout -q syscalls/src/lib.rs; git apply --include=syscalls/src/lib.rs $P/1-agave-5426d0ee-gate.patch
grep -q 'parameters == 1 &&' syscalls/src/lib.rs
grep -c "$CONSTANT" $S/sdk/poseidon/src/bls12381_x5.rs
sed -i "s/$CONSTANT/${CONSTANT%9}8/" $S/sdk/poseidon/src/bls12381_x5.rs
build W --config "$C"
git -C $S/sdk diff --stat > $OUT/W/sdk.stat
sed -i "s/${CONSTANT%9}8/$CONSTANT/" $S/sdk/poseidon/src/bls12381_x5.rs  # leave the sources as P

cat > $OUT/READY <<R
Agave 5426d0eec802b30661120a70fe3d48c7e0518434 (solana-sdk 916c242f for solana-poseidon), $(rustc --version) on $(uname -sm), cargo profile "release"
made by ~/agave-edge/build.sh; <letter>/agave.diff and <letter>/sdk.diff are what differs from the untouched sources
U  untouched
P  patches 1, 2 and 3 of simd-poseidon-bls-minimal/agave/final. Two local changes: the patched SDK stands in for solana-poseidon 6.0.0
   (not published), and the feature id is the throwaway key P/feature-keypair.json, so that the feature can be activated
N  control: P without the three lines of the gate
W  control: P with one wrong digit in one of the 6,654 constants (12 inputs, last round: ...6579 -> ...6578)
feature id: $F
each bin/ has agave-validator, agave-ledger-tool, solana-genesis, solana-keygen, solana
$(cd $OUT && sha256sum */bin/*)
R
cat $OUT/READY
