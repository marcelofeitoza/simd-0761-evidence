#!/bin/bash
# ./run.sh edge a|b, snap, big, fork delay|cut: one test of the edge harness, with the builds in ~/shared/agave.
# Its PASS/FAIL lines go to ~/agave-edge/logs/<test>.log, everything it prints to ~/agave-edge/logs/<test>.out,
# the machine's load every 10 s to ~/agave-edge/logs/<test>.load. Validators' own logs: ~/agave-edge/work/run/<test>/.
set -u
E=~/agave-edge; T="$1${2:+-$2}${EDGE_TAG:-}"
mkdir -p $E/logs
(cd $E/edge && . ~/.cargo/env && cargo build --release -j 16 -q) || exit 1
(while sleep 10; do echo "$(date -u +%T) $(cut -d' ' -f1-3 /proc/loadavg)"; done) > $E/logs/$T.load 2>&1 &
MON=$!
ulimit -n 1000000
$E/edge/target/release/edge "$@" > $E/logs/$T.out 2>&1
echo "exit $?" >> $E/logs/$T.out
kill $MON
