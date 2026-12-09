#!/bin/bash
# On the hub: make genesis until an Agave node leads the first window of epoch 0, so that Firedancer never produces a
# block alone at the start (attempt 1: it did, the three Agave nodes skipped those slots, and it never joined their chain).
# Each try makes new keys for FP, a new genesis, and reads the schedule from an Agave node started alone on this machine.
set -u
for try in 1 2 3 4 5 6; do
  rm -rf ~/rc/keys/FP
  bash ~/scripts/genesis.sh ${1:-4500} > ~/rc/genesis-try.log 2>&1 || { cat ~/rc/genesis-try.log; exit 1; }
  rm -rf ~/rc/nodes/probe
  bash ~/scripts/node.sh agave probe A2 U 192.0.2.3 9000 novote nofetch >/dev/null
  for _ in $(seq 1 40); do
    s=$(curl -s -m 2 -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getSlotLeaders","params":[0,40]}' http://192.0.2.3:9899 | jq -r '.result | join(" ")' 2>/dev/null)
    [ -n "$s" ] && [ "$s" != null ] && break; sleep 1
  done
  bash ~/scripts/node.sh stop probe KILL >/dev/null; rm -rf ~/rc/nodes/probe
  fp=$(awk '/^FP /{print $2}' ~/rc/genesis/identities.txt)
  first=$(echo $s | awk '{print $2}')
  echo "try $try: FP $fp, leaders of slots 0-39: $s"
  [ -n "$first" ] && [ "$first" != "$fp" ] && { echo "first window led by $first"; exit 0; }
done
exit 1
