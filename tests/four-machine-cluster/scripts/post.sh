#!/bin/bash
# On the hub, after the activation transaction: rule 8d (AU replaced by P on its own ledger), rule 8b (A1 restarted from
# a snapshot taken before B), then the windows after activation: 4 cycles of idle, BN254 load, BLS12-381 load.
set -u
ev() { bash ~/scripts/ev.sh "$*"; }
slot() { curl -s -m 2 -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getSlot","params":[{"commitment":"processed"}]}' http://$1:8899 | jq -r .result 2>/dev/null; }
caught() { # <ip> <name>: wait until the node is within 8 slots of A2 (else A1)
  local t0=$(date +%s)
  while true; do
    r=$(slot 192.0.2.3); [ -z "$r" ] || [ "$r" = null ] && r=$(slot 192.0.2.6)
    s=$(slot $1)
    [ -n "$s" ] && [ "$s" != null ] && [ -n "$r" ] && [ "$r" != null ] && [ $s -ge $((r - 8)) ] && { ev "$2 caught up: $s against $r, $(( $(date +%s) - t0 )) s"; return; }
    sleep 3
  done
}
until grep -q '^boundary' ~/rc/gen/activation.txt 2>/dev/null; do sleep 2; done
B=$(awk '/^boundary/{print $2}' ~/rc/gen/activation.txt)
ev "post.sh: B = $B"
until [ "$(slot 192.0.2.3)" -ge $B ] 2>/dev/null; do sleep 2; done
ev "the cluster reached B = $B"
sleep 5
~/harness/target/release/rc ~/rc/gen calibrate 192.0.2.3:8899 1 > ~/rc/calibrate-1.log 2>&1
ev "rule 6: calibration of parameters = 1 done: $(tail -1 ~/rc/calibrate-1.log | cut -c1-120)"
# AU must refuse the first block of the epoch: wait until it exits, or at most until the cluster is 600 slots further
while ssh 192.0.2.4 'kill -0 $(cat ~/rc/nodes/AU/pid) 2>/dev/null'; do
  [ "$(slot 192.0.2.3)" -ge $((B + 600)) ] 2>/dev/null && { ev "AU still running 600 slots after B"; break; }
  sleep 2
done
ev "AU process: $(ssh 192.0.2.4 'kill -0 $(cat ~/rc/nodes/AU/pid) 2>/dev/null && echo running || echo exited')"
ev "rule 8d: AU replaced by P on its own ledger (node AUP)"
ssh 192.0.2.4 "bash ~/scripts/replace-au.sh $B 192.0.2.6:8001 192.0.2.3:8001 192.0.2.5:8001"
caught 192.0.2.4 AUP
sleep 30
ev "rule 8b: A1 stopped, restart from the newest full snapshot before B"
ssh 192.0.2.6 "bash ~/scripts/snapshot-restart.sh A1 A1 192.0.2.6 before $B 192.0.2.3:8001 192.0.2.4:8001 192.0.2.5:8001"
caught 192.0.2.6 A1
sleep 30
ev "windows after activation start"
bash ~/scripts/windows.sh idle bn bls idle bn bls idle bn bls idle bn bls
ev "windows after activation end"
