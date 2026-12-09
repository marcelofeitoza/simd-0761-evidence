#!/bin/bash
# The 61 checks of simd-poseidon-bls-validator on Linux x86-64, plus the first, stricter rules for dropped slots and replay
# time (first-rules.patch adds them as 4.2s, 4.3s and 6.2s; nothing else changes), and the validity rule of
# validity.patch: 4.2's full-block part, 4.3, 4.3s, 6.2 and 6.2s are judged only when the full blocks of the
# two curves are like-for-like (both land >= 95 percent, units a slot within 0.8 to 1.25 of each other), else they print
# NO MEASUREMENT. VT_AA=1: the A/A run, BN254 on both sides, to measure the noise of the machine.
#   ./run.sh [all|single|"mixed ppu"|"mixed uup"]          with the builds of ~/shared/agave (Agave 5426d0ee)
#   BUILDS=~/agave-edge/rel-builds SRC=~/agave-edge/src/rel VT=~/agave-edge/vt-rel OUT=~/agave-edge/results/61-rel NS=ae62 ./run.sh all
#   VT_AA=1 OUT=~/agave-edge/results/61-aa ./run.sh single
# Runs inside a network namespace of its own, so its ports (28001 to 28920) cannot meet those of another test.
# A second process logs the machine's load every 10 s, because other tests share it.
set -eux
. ~/.cargo/env
E=~/agave-edge; V=$E/top/simd-poseidon-bls-validator
VT=${VT:-$E/vt}; OUT=${OUT:-$E/results/61}; BUILDS=${BUILDS:-$HOME/shared/agave}; SRC=${SRC:-$E/src/agave}; NS=${NS:-ae61}
mkdir -p $VT/src/agave-u/feature-set/src $VT/keys $VT/sbf $VT/home $VT/bin $OUT
git -C $SRC show HEAD:feature-set/src/lib.rs > $VT/src/agave-u/feature-set/src/lib.rs
for k in u p n w; do ln -sfn $BUILDS/${k^^}/bin $VT/bin/$k; done
cp $BUILDS/P/feature-keypair.json $VT/keys/feature.json
cp $E/sbf/probe_program.so $VT/sbf/
grep -q '4.2s (first rule)' $V/src/single.rs || patch -d $V/src -p1 < $E/strict61/first-rules.patch
grep -q 'fn like_for_like' $V/src/single.rs || patch -d $V/src -p1 < $E/strict61/validity.patch
cargo build --release --locked -j 24 --manifest-path $V/Cargo.toml --target-dir $E/vt/target-client
sudo ip netns add $NS 2>/dev/null || true
sudo ip netns exec $NS ip link set lo up
(while sleep 10; do echo "== $(date -u +%T) $(cut -d' ' -f1-3 /proc/loadavg)"; top -bn1 -o %CPU | sed -n 8,14p | awk '{print $1, $2, $9, $12}'; done) > $OUT/machine-load.log 2>&1 &
MON=$!
set +e
rm -f $V/logs/*.log $V/logs/*.csv
sudo ip netns exec $NS setpriv --reuid=$(id -u) --regid=$(id -g) --init-groups env HOME=$HOME PATH=$PATH VT_WORK=$VT ${VT_AA:+VT_AA=1} \
  bash -c "ulimit -n 1000000; cd $V && $E/vt/target-client/release/validator-test ${1:-all} ${2:-}"
echo "exit $?"
kill $MON
cp $V/logs/*.log $V/logs/*.csv $OUT/ 2>/dev/null
grep -h "^RESULT\|^FAIL\|^NO MEASUREMENT\|^VALIDITY" $OUT/*.log
