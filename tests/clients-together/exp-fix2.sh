#!/bin/bash
# Runs agave-ledger6 and live5, with the boundary burst interleaved (random call, budget call, ...):
#   agave-ledger6: ledger replay (two patched Agave validators; Firedancer backtests P, U, N, W, C with events of P and C)
#   live5: mixed cluster, 2 Firedancer P + 2 Agave P with equal stake, observer Firedancer C; replays both ways
# It waits for exp-fix.sh (agave-ledger5, live4) to end first.
H=~/clients-together
cd $H
until grep -q "^done" exp-fix.out 2>/dev/null; do sleep 10; done
./exp-agave-ledger.sh agave-ledger6 > exp-agave-ledger6.out 2>&1
./exp-live.sh live5 "FP FP AP AP fC" > exp-live5.out 2>&1
$H/cluster.sh $H/run/live5 unnet
for r in agave-ledger6 live5; do ./pack-logs.sh $r; done
echo FIX2 DONE
