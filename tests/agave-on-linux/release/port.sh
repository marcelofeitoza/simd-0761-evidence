#!/bin/bash
# Ports patch 1 (the gate) and patch 3 (the version bump) to Agave v4.5.0-rc.1, the release that most mainnet stake runs
# on 2026-12-08, and writes them as release/1-agave-v4.5.0-rc.1-gate.patch and release/3-agave-v4.5.0-rc.1-bump.patch.
# Patch 1 does not apply as it is: its context lines name features this release does not have, and the release has no
# from_runtime_features. The added lines are the same, in the same places, without the one of from_runtime_features.
# Runs on the test machine, on its own clone of the release (~/agave-edge/src/rel).
set -eux
R=${1:-$HOME/agave-edge/src/rel}; OUT=${2:-$HOME/agave-edge/release}
cd $R
git checkout -q -- .
add_after() { # <file> <line> <text>: insert the text after that line
  printf '%s\n' "$3" > $OUT/.ins; sed -i "$2r $OUT/.ins" "$1"
}
line() { grep -n -F -- "$2" "$1" | head -1 | cut -d: -f1; }
mkdir -p $OUT
F=feature-set/src/lib.rs
L=$(line $F 'loaderv3_programdata_size_floor::id(),'); add_after $F $((L+2)) '        (enable_poseidon_bls12_381::id(), "SIMD-0000: Poseidon BLS12"),'
L=$(line $F 'pub mod loaderv3_programdata_size_floor {'); add_after $F $((L+2)) '
pub mod enable_poseidon_bls12_381 {
    solana_pubkey::declare_id!("EqxSSjYTcCk14ue5Q7pZKkgPAxePHJz23kJazY4nqeRU");
}'
L=$(line $F 'loaderv3_programdata_size_floor: snapshot.loaderv3_programdata_size_floor,'); add_after $F $L '            enable_poseidon_bls12_381: snapshot.enable_poseidon_bls12_381,'
L=$(line $F 'loaderv3_programdata_size_floor: is_active(&loaderv3_programdata_size_floor::ID),'); add_after $F $L '            enable_poseidon_bls12_381: is_active(&enable_poseidon_bls12_381::ID),'
L=$(line $F '    pub loaderv3_programdata_size_floor: bool,'); add_after $F $L '    pub enable_poseidon_bls12_381: bool,'
S=svm-feature-set/src/lib.rs
L=$(line $S 'loaderv3_programdata_size_floor: true,'); add_after $S $L '            enable_poseidon_bls12_381: true,'
L=$(line $S '    pub loaderv3_programdata_size_floor: bool,'); add_after $S $L '    pub enable_poseidon_bls12_381: bool,'
Y=syscalls/src/lib.rs
L=$(line $Y 'let parameters: poseidon::Parameters = parameters.try_into()?;'); add_after $Y $((L-1)) '        if parameters == 1 && !invoke_context.get_feature_set().enable_poseidon_bls12_381 {
            return Err(poseidon::PoseidonSyscallError::InvalidParameters.into());
        }'
git diff > $OUT/1-agave-v4.5.0-rc.1-gate.patch
sed -i 's/^solana-poseidon = "5.0.1"$/solana-poseidon = "6.0.0"/' Cargo.toml
sed -i 's/^solana-poseidon = "=5.0.1"$/solana-poseidon = "=6.0.0"/' programs/sbf/Cargo.toml
git diff -- Cargo.toml programs/sbf/Cargo.toml > $OUT/3-agave-v4.5.0-rc.1-bump.patch
git checkout -q -- Cargo.toml programs/sbf/Cargo.toml
grep -c '^[+-][^+-]' $OUT/1-agave-v4.5.0-rc.1-gate.patch $OUT/3-agave-v4.5.0-rc.1-bump.patch
# the same added lines as the original patch 1, in the same order, without the one of from_runtime_features
diff <(grep '^+[^+]' ~/agave-edge/patches/1-agave-5426d0ee-gate.patch | grep -v -e '^+            enable_poseidon_bls12_381,$') <(grep '^+[^+]' $OUT/1-agave-v4.5.0-rc.1-gate.patch) && echo "added lines: those of patch 1, without the one of from_runtime_features"
# rustfmt of the release accepts the changed files
. ~/.cargo/env; rustfmt +1.99.1 --check --edition 2024 $F $S $Y && echo "rustfmt: no change"
