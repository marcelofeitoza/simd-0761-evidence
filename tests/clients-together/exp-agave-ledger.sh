#!/bin/bash
# Ledger replay: patched Agave validators (two, equal stake) make a ledger with all the traffic, through the activation
# of the feature; then Firedancer replays it with its own tool, patched (must agree in every slot) and as four controls (must
# each leave the chain where the landed transactions say). Agave's own ledger tool replays it too.
#   exp-agave-ledger.sh [run name]
set -u
H=~/clients-together; R=$H/run/${1:-agave-ledger}; CT=$H/target/release/ct
[ -e $R ] && { echo "$R exists"; exit 1; }
$H/cluster.sh $R net
$H/cluster.sh $R genesis "AP AP" 256
$H/cluster.sh $R start 0; sleep 5; $H/cluster.sh $R start 1
$CT traffic $R 10.77.0.11:8899,10.77.0.12:8899 3 4
sleep 3
$CT banks $R
$H/cluster.sh $R stop
for b in P U N W C; do $H/replay-fd.sh $R 0 $b $([ $b = P -o $b = C ] && echo events); done
$CT results $R $R/bt-P/events.txt backtest-P
$CT results $R $R/bt-C/events.txt backtest-C
$CT gate $R
$H/replay-agave.sh $R 0 P
# give back the huge pages this run reserved (pages in use elsewhere stay)
echo 0 | sudo tee /proc/sys/vm/nr_hugepages > /dev/null
echo ALL DONE
