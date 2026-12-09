#!/bin/bash
# On machine 1. Builds vector-poseidon (../vector-poseidon: the two prototypes of
# pull request 714 are pinned by commit in its Cargo.toml and Cargo.lock) and runs it: the measurement
# on both prototypes, then its two controls (vector instructions off; one round constant + 1), then
# its unit test. Needs assets/ (the proposal's constants file and vector file) next to it.
# Output: logs/vector-poseidon-m1.log. At most 24 threads.
set -u
. ~/.cargo/env
H=~/in-program-new-tools; V=$H/vector-poseidon; A=$H/assets; LOG=$H/logs/vector-poseidon-m1.log
mkdir -p $H/logs
{
echo "# $(date -u +%FT%TZ) $(uname -sm), cpu: $(lscpu | grep 'Model name' | sed 's/.*: *//'), avx512f in /proc/cpuinfo: $(grep -c -m1 avx512f /proc/cpuinfo)"
echo "# $(rustc +1.98.1 --version)"
echo "# prototypes as locked in Cargo.lock:"
grep -A2 'name = "solana-sbpf"' $V/Cargo.lock | grep source
echo "# sha256 of the sources and of the asset files:"
(cd $V && sha256sum Cargo.toml Cargo.lock src/*.rs)
sha256sum $A/bls12381_x5_params.txt $A/test-vectors.json
cd $V && CARGO_TARGET_DIR=$H/target-vp cargo +1.98.1 build --release --locked -j 24 2>&1 | tail -2
echo "# command: vector-poseidon assets/bls12381_x5_params.txt assets/test-vectors.json"
$H/target-vp/release/vector-poseidon $A/bls12381_x5_params.txt $A/test-vectors.json
echo "exit status of vector-poseidon: $?"
echo "# its unit test (field multiplication and fifth power of the 36-operation code, 20 inputs each)"
CARGO_TARGET_DIR=$H/target-vp cargo +1.98.1 test --release --locked -j 24 2>&1 | grep -E "^test |test result"
} > $LOG 2>&1
echo done >> $LOG
