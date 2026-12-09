#!/bin/bash
# Only the MSan part of build-san.sh (rerun).
set -u
J=${J:-6}
cd ~/fuzz/src/firedancer
nice make -j$J MACHINE=linux_clang_noarch64 EXTRAS="msan" EXTRA_CPPFLAGS="-DZSTD_MEMORY_SANITIZER=0" BUILDDIR=msan build/msan/lib/libfd_exec_sol_compat.so > ~/fuzz/san-msan.build.log 2>&1 \
  && cp build/msan/lib/libfd_exec_sol_compat.so ~/fuzz/libs/fd-msan.so && echo built fd-msan || { echo FAILED fd-msan; grep -m5 error ~/fuzz/san-msan.build.log; }
