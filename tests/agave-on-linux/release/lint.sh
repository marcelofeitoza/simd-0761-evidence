#!/bin/bash
# rustfmt and clippy on the patched trees. port.sh's rustfmt check never ran: rustfmt was not installed
# for Rust 1.99.1 (release/port.log). This installs it and clippy for 1.99.1, and the nightly Agave's CI formats with
# (ci/rust-nightly-version.toml: the options of rustfmt.toml are nightly-only), then, on the release tree (the port,
# ~/agave-edge/src/rel) and on the 5426d0ee tree (~/agave-edge/src/agave), both holding P:
#   1. stable rustfmt 1.99.1 --check on the three changed files (what port.sh meant to run)
#   2. cargo +nightly fmt --all -- --check on the root workspace, as ci/test-checks.sh does
#   3. cargo clippy --all-targets -- --deny=warnings on the three changed crates, as scripts/cargo-clippy.sh does for
#      the whole workspace (the CI features dummy-for-ci-check and stable-abi do not exist in these crates)
# Writes release/lint-<tree>.log with the exit status of each step. At most 24 threads, lowest priority.
set -u
. ~/.cargo/env
rustup component add --toolchain 1.99.1 rustfmt clippy
N=nightly-$(grep '^nightly' ~/agave-edge/src/rel/ci/rust-nightly-version.toml | cut -d'"' -f2)
rustup toolchain install $N --profile minimal -c rustfmt
for t in rel agave; do
  R=~/agave-edge/src/$t; L=~/agave-edge/release/lint-$t.log
  cd $R
  {
    echo "tree $R at $(git rev-parse HEAD), changed: $(git diff --stat | tail -1)"
    F="feature-set/src/lib.rs svm-feature-set/src/lib.rs syscalls/src/lib.rs"
    rustfmt +1.99.1 --version; rustfmt +1.99.1 --check --edition 2024 $F; echo "STEP 1 stable rustfmt on the changed files: exit $?"
    rustfmt +$N --version; cargo +$N fmt --all -- --check; echo "STEP 2 $N cargo fmt --all --check: exit $?"
    CARGO_TARGET_DIR=~/agave-edge/target-clippy-$t nice -n 19 cargo +1.99.1 clippy -j 24 --locked -p agave-feature-set -p solana-svm-feature-set -p solana-syscalls --all-targets -- --deny=warnings
    echo "STEP 3 clippy 1.99.1 --all-targets --deny=warnings on agave-feature-set, solana-svm-feature-set, solana-syscalls: exit $?"
  } > $L 2>&1
  grep '^STEP' $L
done
