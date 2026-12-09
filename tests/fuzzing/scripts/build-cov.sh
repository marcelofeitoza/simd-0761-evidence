#!/bin/bash
# Coverage-instrumented builds of both clients' sol_compat libraries, for libFuzzer.
# Firedancer: its own EXTRAS=fuzz (clang, -fsanitize=fuzzer-no-link). Agave: rustc's sancov pass.
# Both from the trees with the proposal's patches and the detail harness change.
set -u
J=${J:-6}
cd ~/fuzz/src/firedancer
nice make -j$J MACHINE=native CC=clang EXTRAS="fuzz" BUILDDIR=fuzz build/fuzz/lib/libfd_exec_sol_compat.so && cp build/fuzz/lib/libfd_exec_sol_compat.so ~/fuzz/libs/fd-cov.so
echo fd-cov exit $?
# rustc 1.99.1 crashes (SIGSEGV in ThinLTOBitcodeWriterPass) when the sancov pass meets thin LTO: no LTO here
export PATH=$HOME/.cargo/bin:$PATH CARGO_TARGET_DIR=$HOME/fuzz/t-agave-cov CARGO_PROFILE_RELEASE_LTO=off
export RUSTFLAGS="-Cpasses=sancov-module -Cllvm-args=-sanitizer-coverage-level=3 -Cllvm-args=-sanitizer-coverage-inline-8bit-counters -Cllvm-args=-sanitizer-coverage-pc-table -Cllvm-args=-sanitizer-coverage-trace-compares -Clink-arg=-Wl,-z,undefs"
cd ~/fuzz/src/agave/svm-conformance && nice cargo +1.99.1 build -j $J --release --target x86_64-unknown-linux-gnu -p solana-svm-conformance --lib && cp $CARGO_TARGET_DIR/x86_64-unknown-linux-gnu/release/libsolana_svm_conformance.so ~/fuzz/libs/agave-cov.so
echo agave-cov exit $?
unset RUSTFLAGS CARGO_TARGET_DIR
cd ~/fuzz/pfuzz && RUSTFLAGS="-Clink-arg=-rdynamic" CARGO_TARGET_DIR=$HOME/fuzz/pfuzz/target-lf cargo +1.98.1 build --release -j $J --features lf --bin pfuzz-lf && cp target-lf/release/pfuzz-lf ~/fuzz/libs/
echo pfuzz-lf exit $?
