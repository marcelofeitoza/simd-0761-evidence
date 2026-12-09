#!/bin/bash
# On machine 1. The prototype's own vector tests at each of the two commits that vector-poseidon uses,
# with the commit, its date and the processor's AVX-512 support written to the log.
#   6a73ef1c: branch frank/src2, the 36 operations of pull request 714 since 2026-12-02
#   13149d02: branch full-isa, the first draft's wide instruction set (52-bit multiply-add)
# Output: logs/vector-prototype-tests-pinned.log. At most 24 threads.
set -u
. ~/.cargo/env
H=~/in-program-new-tools; LOG=$H/logs/vector-prototype-tests-pinned.log
mkdir -p $H/logs
{
echo "# $(date -u +%FT%TZ) $(uname -sm), cpu: $(lscpu | grep 'Model name' | sed 's/.*: *//')"
echo "# avx512 flags of this cpu: $(grep -m1 '^flags' /proc/cpuinfo | tr ' ' '\n' | grep -c avx512) (0 = none: the prototype's JIT uses its fallback path)"
for c in 6a73ef1cf206f90582bfdf58bd7bc5f1c902fef2 13149d02a2c001a7ea91abe07ee0650ffbe0a6ea; do
  D=$H/sbpf-proto-${c:0:8}
  [ -d $D/.git ] || git clone -q https://github.com/temporalxyz/sbpf $D
  git -C $D fetch -q origin
  git -C $D checkout -q --detach $c
  echo
  echo "### temporalxyz/sbpf at $(git -C $D rev-parse HEAD)"
  echo "commit date and subject: $(git -C $D log -1 --format='%cI %s')"
  echo "remote branches that contain it: $(git -C $D branch -r --contains $c | tr -d ' ' | tr '\n' ' ')"
  echo "toolchain file: $(cat $D/rust-toolchain.toml 2>/dev/null | tr '\n' ' ')"
  if [ -f $D/tests/vector.rs ]; then T="--test vector"; else T="vector"; fi
  echo "command: cargo test --release $T"
  (cd $D && CARGO_TARGET_DIR=$H/target-proto-${c:0:8} cargo test --release -j 24 $T 2>&1 | grep -E "^test |test result|^error|Running")
done
} > $LOG 2>&1
echo done >> $LOG
