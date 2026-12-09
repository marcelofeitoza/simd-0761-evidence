#!/bin/bash
# On the hub, once the windows before activation are over: the activation, then rule 8a (A2 killed with SIGKILL in the
# epoch in which the feature is pending, restarted 60 s later in the same epoch, from its own ledger).
until [ $(grep -c "window bn end" ~/rc/windows.log) -ge 2 ]; do sleep 2; done
# send early in an epoch, so that the pending epoch leaves room for rule 8a
until [ "$(curl -s -H "Content-Type: application/json" -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"getEpochInfo\"}" http://192.0.2.6:8899 | jq .result.slotIndex)" -lt 2500 ] 2>/dev/null; do sleep 2; done
bash ~/scripts/ev.sh "activation: transaction signed by the feature key, sent through A1"
~/harness/target/release/rc ~/rc/gen activate 192.0.2.6:8899 > ~/rc/activation.out 2>&1
bash ~/scripts/ev.sh "activation result: $(head -1 ~/rc/activation.out)"
sleep 60
bash ~/scripts/ev.sh "rule 8a: A2 killed with SIGKILL (feature pending)"
bash ~/scripts/node.sh stop A2 KILL
sleep 60
bash ~/scripts/ev.sh "rule 8a: A2 restarted on its own ledger, same epoch"
bash ~/scripts/node.sh agave A2 A2 P 192.0.2.3 8000 vote nofetch 192.0.2.6:8001 192.0.2.4:8001 192.0.2.5:8001
