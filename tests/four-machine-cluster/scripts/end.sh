#!/bin/bash
# On the hub, after the windows that follow activation: rule 9 (netem on machine 3, 15 minutes), rule 8c (A2 restarted
# from a snapshot taken after B), and, beyond the rules, Firedancer killed with SIGKILL and restarted from a peer snapshot.
# The mixed traffic runs throughout.
set -u
ev() { bash ~/scripts/ev.sh "$*"; }
slot() { curl -s -m 2 -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getSlot","params":[{"commitment":"processed"}]}' http://$1:8899 | jq -r .result 2>/dev/null; }
caught() { # <ip> <name> <reference ip>
  local t0=$(date +%s)
  while true; do
    r=$(slot $3); s=$(slot $1)
    [ -n "$s" ] && [ "$s" != null ] && [ -n "$r" ] && [ "$r" != null ] && [ $s -ge $((r - 8)) ] && { ev "$2 caught up: $s against $r, $(( $(date +%s) - t0 )) s"; return; }
    sleep 3
  done
}
until grep -q "windows after activation end" ~/rc/events.log; do sleep 5; done
B=$(awk '/^boundary/{print $2}' ~/rc/gen/activation.txt)
echo mixed > ~/rc/gen/mode
sleep 30
ev "rule 9: netem on machine 3 (A1): 100 ms +- 20 ms delay, 2 % loss, on everything it sends to the private network"
ssh 192.0.2.6 "bash ~/scripts/netem.sh on 100 20 2" > ~/rc/netem.log 2>&1
sleep 900
ssh 192.0.2.6 "bash ~/scripts/netem.sh show; bash ~/scripts/netem.sh off" >> ~/rc/netem.log 2>&1
ev "rule 9: netem off"
caught 192.0.2.6 A1-after-netem 192.0.2.3
sleep 60
ev "rule 8c: A2 stopped, restart from the newest snapshot archives (after B)"
bash ~/scripts/snapshot-restart.sh A2 A2 192.0.2.3 after $B 192.0.2.6:8001 192.0.2.4:8001 192.0.2.5:8001
caught 192.0.2.3 A2 192.0.2.6
sleep 60
ev "extra: FP killed with SIGKILL"
ssh 192.0.2.5 "bash ~/scripts/node.sh stop FP KILL"
sleep 30
ev "extra: FP restarted, from a peer snapshot"
ssh 192.0.2.5 "bash ~/scripts/node.sh fd FP FP P 192.0.2.5 192.0.2.3:8001 192.0.2.6:8001 192.0.2.4:8001"
caught 192.0.2.5 FP 192.0.2.3
sleep 300
ev "end of the events"
