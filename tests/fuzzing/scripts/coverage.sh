#!/bin/bash
# Line coverage of the patched code by the fuzzer's calls, in both clients.
#  Firedancer: its own EXTRAS=llvm-cov build (clang source-based coverage).
#  Agave: rustc -Cinstrument-coverage, report with the llvm-tools of the same Rust (1.99.1).
# Calls replayed: 200,000 random (detail harness), the budget sweep, and the libFuzzer corpus.
set -u
J=${J:-6}
C=~/fuzz/cov; mkdir -p $C; L=~/fuzz/libs; P=~/fuzz/pfuzz/target/release/pfuzz
step=${1:-all}
if [ $step = build ] || [ $step = all ]; then
  (cd ~/fuzz/src/firedancer && nice make -j$J MACHINE=native CC=clang EXTRAS="llvm-cov" BUILDDIR=llvmcov build/llvmcov/lib/libfd_exec_sol_compat.so > $C/fd-build.log 2>&1) && cp ~/fuzz/src/firedancer/build/llvmcov/lib/libfd_exec_sol_compat.so $L/fd-llvmcov.so && echo built fd-llvmcov
  export PATH=$HOME/.cargo/bin:$PATH
  rustup component add llvm-tools --toolchain 1.99.1 > $C/rustup.log 2>&1
  (cd ~/fuzz/src/agave/svm-conformance && CARGO_TARGET_DIR=$HOME/fuzz/t-agave-llvmcov CARGO_PROFILE_RELEASE_LTO=off RUSTFLAGS="-Cinstrument-coverage" nice cargo +1.99.1 build -j $J --release -p solana-svm-conformance --lib > $C/agave-build.log 2>&1) && cp ~/fuzz/t-agave-llvmcov/release/libsolana_svm_conformance.so $L/agave-llvmcov.so && echo built agave-llvmcov
fi
if [ $step = run ] || [ $step = all ]; then
  rm -f $C/*.profraw
  export LLVM_PROFILE_FILE=$C/%p-%m.profraw
  $P run --agave $L/agave-llvmcov.so --fd $L/fd-llvmcov.so --detail --seed 600 --count 200000 > $C/run-random.log 2>&1
  $P budget --agave $L/agave-llvmcov.so --fd $L/fd-llvmcov.so --detail > $C/run-budget.log 2>&1
  PF_AGAVE=$L/agave-llvmcov.so PF_FD=$L/fd-llvmcov.so PF_DETAIL=1 $L/pfuzz-lf -runs=0 -rss_limit_mb=0 ~/fuzz/lf/lf2/corpus > $C/run-corpus.log 2>&1
  grep -h "SUMMARY\|^Done" $C/run-*.log
fi
if [ $step = report ] || [ $step = all ]; then
  cd ~/fuzz/src/firedancer
  ls $C/*.profraw | head -3
  LP=$(ls ~/.rustup/toolchains/1.99.1-x86_64-unknown-linux-gnu/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-profdata)
  LC=$(ls ~/.rustup/toolchains/1.99.1-x86_64-unknown-linux-gnu/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-cov)
  # each library wrote its own raw profiles; sort them by the library they belong to
  mkdir -p $C/fd $C/agave
  for f in $C/*.profraw; do [ -e "$f" ] || continue; if llvm-profdata-18 show $f >/dev/null 2>&1; then mv $f $C/fd/; else mv $f $C/agave/; fi; done
  llvm-profdata-18 merge -o $C/fd.profdata $C/fd/*.profraw
  llvm-cov-18 report $L/fd-llvmcov.so -instr-profile $C/fd.profdata src/flamenco/vm/syscall/fd_vm_syscall_crypto.c src/ballet/bn254/fd_poseidon.c src/ballet/bn254/fd_poseidon_bls12_381.c > $C/fd-report.txt
  llvm-cov-18 show $L/fd-llvmcov.so -instr-profile $C/fd.profdata -name=fd_vm_syscall_sol_poseidon -show-line-counts-or-regions > $C/fd-sol_poseidon.txt
  llvm-cov-18 show $L/fd-llvmcov.so -instr-profile $C/fd.profdata src/ballet/bn254/fd_poseidon.c -show-line-counts-or-regions > $C/fd-fd_poseidon.c.txt
  $LP merge -o $C/agave.profdata $C/agave/*.profraw
  $LC report $L/agave-llvmcov.so -instr-profile $C/agave.profdata ~/fuzz/src/agave/syscalls/src/lib.rs ~/fuzz/src/solana-sdk/poseidon/src/lib.rs > $C/agave-report.txt
  $LC show $L/agave-llvmcov.so -instr-profile $C/agave.profdata ~/fuzz/src/agave/syscalls/src/lib.rs -show-line-counts-or-regions > $C/agave-syscalls-lib.rs.txt
  $LC show $L/agave-llvmcov.so -instr-profile $C/agave.profdata ~/fuzz/src/solana-sdk/poseidon/src/lib.rs -show-line-counts-or-regions > $C/agave-poseidon-lib.rs.txt
  cat $C/fd-report.txt $C/agave-report.txt
fi
