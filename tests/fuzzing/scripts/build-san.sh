#!/bin/bash
# Firedancer's sol_compat library under its own sanitizer build options (clang), and the small
# replayer fdrun built with the same sanitizer. ASan+UBSan: EXTRAS="asan ubsan handholding".
# MSan: EXTRAS=msan; Firedancer's x86 machine files assemble blst, which MSan cannot see, so the
# MSan build also uses MACHINE=linux_clang_noarch64 (Firedancer's own portable machine file),
# where blst takes its pure C path. Both from the patched tree with the detail harness change.
set -u
J=${J:-6}
cd ~/fuzz/src/firedancer
nice make -j$J MACHINE=native CC=clang EXTRAS="asan ubsan handholding" BUILDDIR=asan build/asan/lib/libfd_exec_sol_compat.so > ~/fuzz/san-asan.build.log 2>&1 \
  && cp build/asan/lib/libfd_exec_sol_compat.so ~/fuzz/libs/fd-asan.so && echo built fd-asan || { echo FAILED fd-asan; tail -20 ~/fuzz/san-asan.build.log; }
# Firedancer's vendored zstd calls __msan_test_shadow without declaring it (its MSan support is cut): turn that part of zstd off
nice make -j$J MACHINE=linux_clang_noarch64 EXTRAS="msan" EXTRA_CPPFLAGS="-DZSTD_MEMORY_SANITIZER=0" BUILDDIR=msan build/msan/lib/libfd_exec_sol_compat.so > ~/fuzz/san-msan.build.log 2>&1 \
  && cp build/msan/lib/libfd_exec_sol_compat.so ~/fuzz/libs/fd-msan.so && echo built fd-msan || { echo FAILED fd-msan; tail -20 ~/fuzz/san-msan.build.log; }
cd ~/fuzz/fdrun
clang -O1 -g -fno-omit-frame-pointer -fsanitize=address,undefined fdrun.c -o ~/fuzz/libs/fdrun-asan -ldl && echo built fdrun-asan
clang -O1 -g -fno-omit-frame-pointer -fsanitize=memory fdrun.c -o ~/fuzz/libs/fdrun-msan -ldl && echo built fdrun-msan
clang -O2 -g fdrun.c -o ~/fuzz/libs/fdrun -ldl && echo built fdrun
