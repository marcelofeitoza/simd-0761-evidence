#!/bin/bash
# Machine 1: build the timing program (generic x86-64, as Agave ships) with both of Agave's LTO settings, and run its checks.
# Machine 2 only runs it (timing-run.sh). Needs ~/authors-script/timing (the crate), ~/authors-script/patched-solana-poseidon
# (the solana-poseidon crate with patch 2) and the blocks made by history-runs.sh.
H=~/authors-script; cd $H/timing || exit 1; export PATH=$HOME/.cargo/bin:$PATH
cargo --version; rustc --version
cargo build --release -j 8 2>&1 | tail -2; cargo build --profile thin -j 8 2>&1 | tail -2
cp Cargo.lock $H/timing-Cargo.lock
for p in release thin; do echo "== $p build: checks"; ./target/$p/rp-timing $H/hist-runs/blocks --checks-only; echo "exit $?"; done
rm -rf $H/timing-dist; mkdir -p $H/timing-dist && cp target/release/rp-timing $H/timing-dist/rp-timing-fat && cp target/thin/rp-timing $H/timing-dist/rp-timing-thin \
  && cp -r $H/hist-runs/blocks $H/timing-dist/ && cp $H/timing-Cargo.lock $H/timing-dist/Cargo.lock
cd $H/timing-dist && sha256sum rp-timing-fat rp-timing-thin blocks/*
