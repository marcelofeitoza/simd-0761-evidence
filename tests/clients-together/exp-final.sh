#!/bin/bash
# Runs agave-ledger4, fd-leads2 and live3, one after another, and packs their logs and those of live2.
H=~/clients-together
cd $H
./exp-agave-ledger.sh agave-ledger4 > exp-agave-ledger4.out 2>&1
./exp-fd-leads.sh fd-leads2 > exp-fd-leads2.out 2>&1
./exp-live.sh live3 "FP AP fN fW fC" > exp-live3.out 2>&1
for r in agave-ledger4 fd-leads2 live2 live3; do ./pack-logs.sh $r; done
echo FINAL DONE
