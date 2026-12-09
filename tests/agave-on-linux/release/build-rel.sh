#!/bin/bash
# Builds Agave v4.5.0-rc.1 (the release that most mainnet stake runs on 2026-12-08) four times, as build.sh does for
# 5426d0ee: U untouched, P with the ported patches 1 and 3 and patch 2 (solana-sdk 916c242f, standing in for
# solana-poseidon 6.0.0), N = P without the gate, W = P with one wrong digit. Into ~/agave-edge/rel-builds/<letter>/bin,
# with the Rust version the release pins. Runs at the lowest priority, on at most 24 threads.
set -eux
. ~/.cargo/env
J=${J:-24}
W=~/agave-edge; S=$W/src; OUT=$W/rel-builds; R=$S/rel; SDK=$S/sdk-rel; P=$W/patches; RP=$W/release
CONSTANT=0x4aa40fe16bb7bf8206d7018d2a32aa2269d277d36eb08ebe11e5c42da1276579
export CARGO_TARGET_DIR=$W/target-rel
mkdir -p $OUT
git -C $R log -1 --format='%H %s'
[ -d $SDK ] || { git init -q $SDK; git -C $SDK fetch -q --depth 1 https://github.com/anza-xyz/solana-sdk 916c242ffb0dd7318de6ff6b8996bf13aceb50ae; git -C $SDK checkout -q FETCH_HEAD; }
cd $R
build() { # <letter> [extra cargo arguments]
  local k=$1; shift
  (cd $R && nice -n 19 cargo build --release --locked -j $J -p agave-validator -p solana-genesis -p solana-keygen -p solana-cli \
     --bin agave-validator --bin solana-genesis --bin solana-keygen --bin solana)
  (cd $R/dev-bins && nice -n 19 cargo build --release --locked -j $J -p agave-ledger-tool --bin agave-ledger-tool "$@")
  mkdir -p $OUT/$k/bin
  cp $CARGO_TARGET_DIR/release/{agave-validator,solana-genesis,solana-keygen,solana,agave-ledger-tool} $OUT/$k/bin/
  git -C $R diff > $OUT/$k/agave.diff
  $OUT/$k/bin/agave-validator --version
}
git checkout -q -- .; git -C $SDK checkout -q -- .; git -C $SDK clean -fdq
build U
mkdir -p $OUT/P; cp ~/shared/agave/P/feature-keypair.json $OUT/P/
F=$($OUT/U/bin/solana-keygen pubkey $OUT/P/feature-keypair.json)
git apply $RP/1-agave-v4.5.0-rc.1-gate.patch $RP/3-agave-v4.5.0-rc.1-bump.patch
git -C $SDK apply $P/2-solana-sdk-916c242f.patch
sed -i 's/^version = "5.0.1"/version = "6.0.0"/' $SDK/poseidon/Cargo.toml; grep -q '^version = "6.0.0"' $SDK/poseidon/Cargo.toml
sed -i "s/EqxSSjYTcCk14ue5Q7pZKkgPAxePHJz23kJazY4nqeRU/$F/" feature-set/src/lib.rs; grep -q $F feature-set/src/lib.rs
sed -i 's#^\[patch.crates-io\]#[patch.crates-io]\nsolana-poseidon = { path = "../sdk-rel/poseidon" }#' Cargo.toml
C="patch.crates-io.solana-poseidon.path=\"$SDK/poseidon\""
cargo update -p solana-poseidon
(cd dev-bins && cargo update -p solana-poseidon --config "$C")
build P --config "$C"
sed -i '/if parameters == 1 && !invoke_context.get_feature_set().enable_poseidon_bls12_381 {/,+2d' syscalls/src/lib.rs
! grep -q 'parameters == 1 &&' syscalls/src/lib.rs
build N --config "$C"
git checkout -q syscalls/src/lib.rs; git apply --include=syscalls/src/lib.rs $RP/1-agave-v4.5.0-rc.1-gate.patch
sed -i "s/$CONSTANT/${CONSTANT%9}8/" $SDK/poseidon/src/bls12381_x5.rs
build W --config "$C"
sed -i "s/${CONSTANT%9}8/$CONSTANT/" $SDK/poseidon/src/bls12381_x5.rs
cat > $OUT/READY <<R
Agave v4.5.0-rc.1 $(git -C $R rev-parse HEAD), solana-sdk 916c242f for solana-poseidon, $(rustc --version) (the release pins it)
U untouched; P ported patches 1 and 3 (release/) and patch 2; N P without the gate; W P with ...6579 -> ...6578
feature id: $F
$(cd $OUT && sha256sum */bin/*)
R
cat $OUT/READY
