#!/bin/bash
# Control builds: the same two commits without the proposal's patches (and without the detail harness
# change), to show that the fixtures need the patch. Firedancer 63597192, Agave 5426d0ee.
set -u
J=${J:-6}
cd ~/fuzz/src
[ -d fd-unpatched ] || git -C firedancer worktree add -q --detach ~/fuzz/src/fd-unpatched 63597192773461e98a1aef91fcf36f6db828b91a
[ -d agave-unpatched ] || git -C agave worktree add -q --detach ~/fuzz/src/agave-unpatched 5426d0eec802b30661120a70fe3d48c7e0518434
git -C fd-unpatched status --short | head -3; git -C agave-unpatched status --short | head -3
(cd fd-unpatched && nice make -j$J MACHINE=native BUILDDIR=plain build/plain/lib/libfd_exec_sol_compat.so test_sol_compat > ~/fuzz/unpatched-fd.build.log 2>&1) \
  && cp fd-unpatched/build/plain/lib/libfd_exec_sol_compat.so ~/fuzz/libs/fd-unpatched.so && cp fd-unpatched/build/plain/unit-test/test_sol_compat ~/fuzz/libs/fd-unpatched-test_sol_compat && echo built fd-unpatched
export PATH=$HOME/.cargo/bin:$PATH CARGO_TARGET_DIR=$HOME/fuzz/t-agave-unpatched
(cd agave-unpatched/svm-conformance && nice cargo +1.99.1 build -j $J --release --locked -p solana-svm-conformance --lib --bin test_exec_vm_syscall > ~/fuzz/unpatched-agave.build.log 2>&1) \
  && cp $CARGO_TARGET_DIR/release/libsolana_svm_conformance.so ~/fuzz/libs/agave-unpatched.so && cp $CARGO_TARGET_DIR/release/test_exec_vm_syscall ~/fuzz/libs/agave-unpatched-test_exec_vm_syscall && echo built agave-unpatched
