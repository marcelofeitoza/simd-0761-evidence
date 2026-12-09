#!/bin/bash
# solana-runtime's test_bank_hash_deterministic_with_stakes_cache pins the bank hash of a genesis that holds every
# feature account ("adding or rekeying a feature requires updating the expected hash"). The release suite fails it
# with the patches. This runs it on Agave 5426d0ee and on v4.5.0-rc.1: untouched (must pass), patched with the
# placeholder feature id of patch 1 (prints the hash the patch must put in the test), and patched with that hash
# put in (must pass). At the lowest priority. Logs in ~/agave-edge/release/tests/runtime-hash-*.log.
set -ux
. ~/.cargo/env; export PATH=~/agave-edge/tools/bin:$PATH RUST_BACKTRACE=1 RUSTFLAGS="-D warnings"
OUT=~/agave-edge/release/tests; mkdir -p $OUT
T='test(=bank::tests::test_bank_hash_deterministic_with_stakes_cache)'
PLACEHOLDER=EqxSSjYTcCk14ue5Q7pZKkgPAxePHJz23kJazY4nqeRU
F=$(~/shared/agave/U/bin/solana-keygen pubkey ~/shared/agave/P/feature-keypair.json)
run() { # <tree> <target> <label>
  (cd $1 && nice -n 19 cargo nextest run --cargo-profile ci -p solana-runtime --build-jobs 24 --no-fail-fast -E "$T") > $OUT/runtime-hash-$3.log 2>&1
  echo "$3: exit $? $(grep -E 'left:|right:' $OUT/runtime-hash-$3.log | tr -s ' ' | tr '\n' ' ')"
}
for name in agave rel; do
  if [ $name = agave ]; then P=~/agave-edge/src/agave; U=~/agave-edge/src/agave-u; TAG=v5426; REF=5426d0eec802b30661120a70fe3d48c7e0518434
  else P=~/agave-edge/src/rel; U=~/agave-edge/src/rel-u; TAG=rel; REF=refs/tags/v4.5.0-rc.1; fi
  [ -d $U ] || { git init -q $U; git -C $U fetch -q --depth 1 https://github.com/anza-xyz/agave $REF; git -C $U checkout -q FETCH_HEAD; }
  # the release reuses the target folders of test-rel.sh (same profile and flags)
  if [ $name = rel ]; then TU=~/agave-edge/target-rel-test-u; TP=~/agave-edge/target-rel-test; else TU=~/agave-edge/target-hash-$TAG-u; TP=~/agave-edge/target-hash-$TAG-p; fi
  export CARGO_TARGET_DIR=$TU; run $U x $TAG-untouched
  export CARGO_TARGET_DIR=$TP
  sed -i "s/$F/$PLACEHOLDER/" $P/feature-set/src/lib.rs
  run $P x $TAG-patched-placeholder
  NEW=$(grep -m1 'left:' $OUT/runtime-hash-$TAG-patched-placeholder.log | sed 's/.*"\(.*\)".*/\1/')
  OLD=$(grep -A1 'bank2.hash().to_string(),' $P/runtime/src/bank/tests.rs | tail -1 | sed 's/.*"\(.*\)".*/\1/')
  echo "$TAG: expected hash in the test $OLD, with patch 1 (placeholder id) $NEW"
  sed -i "s/\"$OLD\"/\"$NEW\"/" $P/runtime/src/bank/tests.rs
  (cd $P && git diff -- runtime/src/bank/tests.rs) > $OUT/runtime-hash-$TAG.patch
  run $P x $TAG-patched-placeholder-updated
  # leave the trees as they were
  (cd $P && git checkout -q -- runtime/src/bank/tests.rs)
  sed -i "s/$PLACEHOLDER/$F/" $P/feature-set/src/lib.rs
done
