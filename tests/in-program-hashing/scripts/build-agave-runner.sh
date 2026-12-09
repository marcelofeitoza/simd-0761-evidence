#!/bin/bash
# On machine 1. Clones Agave at 5426d0ee (untouched) and builds agave-runner against its crates,
# with Agave's own Cargo.lock and its pinned Rust. At most 24 threads.
set -eux
H=~/in-program-new-tools
source ~/.cargo/env
[ -d $H/agave/.git ] || git clone --filter=blob:none https://github.com/anza-xyz/agave $H/agave
git -C $H/agave checkout -q 5426d0eec802b30661120a70fe3d48c7e0518434
git -C $H/agave log -1 --format='agave %H %cd'
test -z "$(git -C $H/agave status --porcelain)"
TC=$(grep channel $H/agave/rust-toolchain.toml | sed 's/.*"\(.*\)".*/\1/')
echo "agave toolchain: $TC"
cp $H/agave/Cargo.lock $H/agave-runner/Cargo.lock
cd $H/agave-runner
CARGO_TARGET_DIR=$H/target cargo +$TC build --release -j 24
ls -la $H/target/release/ipnt-agave-runner
