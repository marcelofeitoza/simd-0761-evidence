#!/bin/bash
# Only the Agave part of build-cov.sh (rerun after a failure).
set -u
J=${J:-6}
# rustc 1.99.1 crashes (SIGSEGV in ThinLTOBitcodeWriterPass) when the sancov pass meets thin LTO: no LTO here
export PATH=$HOME/.cargo/bin:$PATH CARGO_TARGET_DIR=$HOME/fuzz/t-agave-cov CARGO_PROFILE_RELEASE_LTO=off
export RUSTFLAGS="$(grep -o 'RUSTFLAGS="[^"]*"' ~/fuzz/scripts/build-cov.sh | head -1 | sed 's/RUSTFLAGS="//; s/"$//')"
echo "RUSTFLAGS=$RUSTFLAGS"
cd ~/fuzz/src/agave/svm-conformance && nice cargo +1.99.1 build -j $J --release --target x86_64-unknown-linux-gnu -p solana-svm-conformance --lib && cp $CARGO_TARGET_DIR/x86_64-unknown-linux-gnu/release/libsolana_svm_conformance.so ~/fuzz/libs/agave-cov.so
echo agave-cov exit $?
