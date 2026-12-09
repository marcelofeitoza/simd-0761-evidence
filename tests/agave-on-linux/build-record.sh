#!/bin/bash
# Completes the record of the builds: what W changes, and which generated constants P used.
# The generated file poseidon/src/bls12381_x5.rs is new in patch 2, so it is untracked in the SDK clone and `git diff`
# never showed it: P/sdk.diff and W/sdk.diff were identical. This writes, for each build set:
#   P/bls12381_x5.sha256, W/bls12381_x5.sha256   the file as P and as W were built (W: build.sh's sed on P's file)
#   W/bls12381_x5-P-to-W.diff                    the one line W changes
#   P/sdk-full.diff, W/sdk-full.diff             git diff of the SDK clone plus the whole generated file
#   <set>/lockfile-drift.txt                     Cargo.lock lines P/N/W change besides solana-poseidon and its syscall crate
# and appends a note to READY. Run on machine 1, after build.sh and release/build-rel.sh (the clones hold P's sources).
set -eu
CONSTANT=0x4aa40fe16bb7bf8206d7018d2a32aa2269d277d36eb08ebe11e5c42da1276579
E=~/agave-edge
for set in "$HOME/shared/agave $E/src/sdk $E/src/agave" "$E/rel-builds $E/src/sdk-rel $E/src/rel"; do
  read -r OUT SDK SRC <<< "$set"
  f=$SDK/poseidon/src/bls12381_x5.rs
  # the clone must hold P's file: the original constant once, the wrong one never
  [ "$(grep -c "$CONSTANT" $f)" = 1 ] && ! grep -q "${CONSTANT%9}8" $f
  T=$(mktemp -d)
  cp $f $T/P.rs; sed "s/$CONSTANT/${CONSTANT%9}8/" $f > $T/W.rs
  for k in P W; do
    (cd $T && sha256sum $k.rs | sed "s#$k.rs#poseidon/src/bls12381_x5.rs ($k)#") > $OUT/$k/bls12381_x5.sha256
    { git -C $SDK diff; git -C $SDK diff --no-index /dev/null $T/$k.rs | sed "s#$T/$k.rs#poseidon/src/bls12381_x5.rs#g" || true; } > $OUT/$k/sdk-full.diff
  done
  (cd $T && diff -u P.rs W.rs | sed -e "s#^--- P.rs.*#--- a/poseidon/src/bls12381_x5.rs (P)#" -e "s#^+++ W.rs.*#+++ b/poseidon/src/bls12381_x5.rs (W)#") > $OUT/W/bls12381_x5-P-to-W.diff || true
  rm -rf $T
  # Cargo.lock: every changed line that is not about solana-poseidon or the solana-define-syscall copy it brings
  git -C $SRC diff -U4 -- Cargo.lock dev-bins/Cargo.lock | grep -v -e 'solana-define-syscall' -e '^ ' -e '^@@' | grep '^[+-][^+-]' \
    | grep -v -e 'name = "solana-poseidon"' -e 'version = "6.0.0"' -e 'version = "5.0.1"' -e 'checksum = "3a066cf8' -e 'source = "registry' -e '"ark-ff",' -e 'name = "solana-define-syscall"' -e 'version = "5.4.0"' \
    > $OUT/lockfile-drift.txt || true
  {
    echo
    echo "ADDENDUM $(date -u +%F) (build-record.sh): the generated constants file is untracked in the SDK clone,"
    echo "so agave.diff/sdk.diff do not show it and are the same for P and W. What W changes is W/bls12381_x5-P-to-W.diff:"
    sed -n '/^[-+]  *.*0x4aa40fe1/p' $OUT/W/bls12381_x5-P-to-W.diff
    cat $OUT/P/bls12381_x5.sha256 $OUT/W/bls12381_x5.sha256
    echo "Cargo.lock of P, N and W also differs from U's beyond solana-poseidon (a side effect of 'cargo update -p solana-poseidon'):"
    sed 's/^/  /' $OUT/lockfile-drift.txt
    echo "  so U and P differ by more than patches 1 to 3: by the lines above (the random source of tempfile, a crate that names temporary files)."
  } >> $OUT/READY
  echo "== $OUT"; tail -n 12 $OUT/READY
done
