#!/bin/bash
# Firedancer leads: a patched Firedancer validator holds all the stake and produces every block; a
# patched and an untouched Agave validator follow it without stake. The same traffic runs through the activation of the feature.
# Agave replays the blocks live, and afterwards with its ledger tool, patched and as controls.
#   exp-fd-leads.sh [run name]
set -u
H=~/clients-together; R=$H/run/${1:-fd-leads}; CT=$H/target/release/ct
[ -e $R ] && { echo "$R exists"; exit 1; }
$H/cluster.sh $R net
$H/cluster.sh $R genesis "FP aP aU" 256
$H/cluster.sh $R start 0; sleep 15
$H/cluster.sh $R start 1; sleep 5; $H/cluster.sh $R start 2
$CT traffic $R 10.77.0.12:8899 3 4
sleep 5
$CT banks $R
$CT results $R
$H/cluster.sh $R stop
for b in P U N W; do $H/replay-agave.sh $R 1 $b; done
$H/replay-fd.sh $R 1 P events
$CT results $R $R/bt-P/events.txt backtest-P
$CT gate $R
# give back the huge pages this run reserved (pages in use elsewhere stay)
echo 0 | sudo tee /proc/sys/vm/nr_hugepages > /dev/null
echo ALL DONE
