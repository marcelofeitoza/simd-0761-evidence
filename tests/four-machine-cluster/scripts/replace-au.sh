#!/bin/bash
# On machine 4, after the untouched node AU refused the first block of the epoch in which the feature is active:
# the same identity, vote account and ledger, now with the patched build P, as node AUP. Slots that AU marked dead at or
# after B are cleared first (with P's ledger tool), or P would never replay them.
#   replace-au.sh <B> <entrypoint...>
set -eu
B=$1; shift
d=~/rc/nodes/AUP; mkdir -p $d
bash ~/scripts/node.sh stop AU
[ -d $d/ledger ] || mv ~/rc/nodes/AU/ledger $d/ledger
T=~/builds/agave/P/bin/agave-ledger-tool
dead=$($T --ledger $d/ledger dead-slots --starting-slot $((B - 10)) 2>/dev/null | grep -oE '^[0-9]+' || true)
echo "$(date -u +%FT%T.%3NZ) AU's ledger moved to AUP; dead slots from $((B - 10)): $(echo $dead | tr '\n' ' ')" | tee -a $d/events.log
for s in $dead; do [ $s -ge $B ] && $T --ledger $d/ledger remove-dead-slot $s 2>&1 | tail -1 | tee -a $d/events.log; done
bash ~/scripts/node.sh agave AUP AU P 192.0.2.4 8000 vote nofetch "$@"
