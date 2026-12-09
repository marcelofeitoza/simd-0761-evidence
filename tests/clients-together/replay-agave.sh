#!/bin/bash
# Agave replays a stopped node's ledger from genesis with `agave-ledger-tool verify` of one build, on a copy of the ledger.
#   replay-agave.sh <run dir> <node with the ledger> <build: U P N W>
set -eu
R=$1; i=$2; b=$3; H=~/clients-together
d=$R/lt-$b; [ -d $d ] && rm -r $d; mkdir -p $d/home
cp -r $R/n$i/ledger $d/ledger
set +e
HOME=$d/home RUST_LOG=info,solana_metrics=warn timeout 1800 ~/shared/agave/$b/bin/agave-ledger-tool --ledger $d/ledger verify > $d/verify.log 2>&1
echo "ledger tool exit $?" | tee -a $d/verify.log
rm -r $d/ledger
$H/target/release/ct replay $R $d/verify.log agave $b | tail -4
