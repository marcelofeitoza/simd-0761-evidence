#!/bin/bash
# The own test suite of Agave v4.5.0-rc.1, as its CI runs it (ci/stable/run-partition.sh, here as one partition:
# cargo nextest, profile ci, the whole workspace but solana-local-cluster, RUSTFLAGS=-D warnings), on a tree.
#   ./test-rel.sh P      the patched tree (~/agave-edge/src/rel as build-rel.sh leaves it: patches 1 to 3)
#   ./test-rel.sh U <filter>   an untouched clone (~/agave-edge/src/rel-u), only the tests that the filter names
# At the lowest priority. Logs in ~/agave-edge/release/tests/.
set -ux
. ~/.cargo/env; export PATH=~/agave-edge/tools/bin:$PATH
K=${1:-P}; FILTER=${2:-}
OUT=~/agave-edge/release/tests; mkdir -p $OUT
if [ "$K" = U ]; then
  R=~/agave-edge/src/rel-u
  [ -d $R ] || { git init -q $R; git -C $R fetch -q --depth 1 https://github.com/anza-xyz/agave refs/tags/v4.5.0-rc.1; git -C $R checkout -q FETCH_HEAD; }
  export CARGO_TARGET_DIR=~/agave-edge/target-rel-test-u
else
  R=~/agave-edge/src/rel
  export CARGO_TARGET_DIR=~/agave-edge/target-rel-test
fi
export RUST_BACKTRACE=1 RUSTFLAGS="-D warnings"
cd $R
git log -1 --format='%H %s' > $OUT/$K-tree.txt; git status --short >> $OUT/$K-tree.txt; git diff >> $OUT/$K-tree.txt
ulimit -n 1000000
if [ -z "$FILTER" ]; then
  nice -n 19 cargo nextest run --profile ci --cargo-profile ci --workspace --tests --exclude solana-local-cluster --build-jobs 24 -j 16 --no-fail-fast > $OUT/$K-nextest.log 2>&1
else
  nice -n 19 cargo nextest run --profile ci --cargo-profile ci --workspace --tests --exclude solana-local-cluster --build-jobs 24 -j 8 --no-fail-fast -E "$FILTER" > $OUT/$K-rerun.log 2>&1
fi
echo "exit $?"
