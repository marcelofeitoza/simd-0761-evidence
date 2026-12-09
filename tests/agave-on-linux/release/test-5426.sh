#!/bin/bash
# Agave 5426d0ee's own test suite, as its CI runs it (ci/stable/run-partition.sh, as one partition), on the patched tree
# of build.sh (~/agave-edge/src/agave: patches 1 to 3, the throwaway feature id). Failures are then run on an untouched
# clone (~/agave-edge/src/agave-u). At the lowest priority. Logs in ~/agave-edge/release/tests/5426-*.log.
set -ux
. ~/.cargo/env; export PATH=~/agave-edge/tools/bin:$PATH RUST_BACKTRACE=1 RUSTFLAGS="-D warnings"
OUT=~/agave-edge/release/tests; mkdir -p $OUT
cd ~/agave-edge/src/agave
git log -1 --format='%H %s' > $OUT/5426-P-tree.txt; git status --short >> $OUT/5426-P-tree.txt; git diff >> $OUT/5426-P-tree.txt
ulimit -n 1000000
export CARGO_TARGET_DIR=~/agave-edge/target-5426-test
nice -n 19 cargo nextest run --profile ci --cargo-profile ci --workspace --tests --exclude solana-local-cluster --build-jobs 24 -j 16 --no-fail-fast > $OUT/5426-P-nextest.log 2>&1
echo "P exit $?"
# the tests that failed or were flaky, on the untouched tree
F=$(grep -E '^\s+(FAIL|FLAKY|TIMEOUT)' $OUT/5426-P-nextest.log | sed -E 's/.*\) [^ ]+ //' | sort -u | sed 's/^/test(=/; s/$/)/' | paste -sd'|' | sed 's/|/ | /g')
echo "rerun on the untouched tree: $F"
[ -n "$F" ] || exit 0
cd ~/agave-edge/src/agave-u
export CARGO_TARGET_DIR=~/agave-edge/target-5426-test-u
nice -n 19 cargo nextest run --profile ci --cargo-profile ci --workspace --tests --exclude solana-local-cluster --build-jobs 24 -j 8 --no-fail-fast -E "$F" > $OUT/5426-U-rerun.log 2>&1
echo "U exit $?"
