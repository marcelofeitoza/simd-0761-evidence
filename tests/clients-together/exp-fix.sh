#!/bin/bash
# Runs agave-ledger5 and live4, the first runs with the budget calls, the boundary burst and the stricter checks.
#   agave-ledger5: ledger replay (two patched Agave validators; Firedancer backtests P, U, N, W, C, with events of P and C)
#   live4: mixed cluster, 1 Firedancer P + 1 Agave P at 50 percent each, observer Firedancer C; replays both ways
H=~/clients-together
cd $H
./exp-agave-ledger.sh agave-ledger5 > exp-agave-ledger5.out 2>&1
./exp-live.sh live4 "FP AP fC" > exp-live4.out 2>&1
$H/cluster.sh $H/run/live4 unnet
for r in agave-ledger5 live4; do ./pack-logs.sh $r; done
echo FIX DONE
