#!/bin/bash
# On the hub: write one event of the run to ~/rc/events.log with the time and the processed slot of A1 (else A2).
s=-
for ip in 192.0.2.6 192.0.2.3; do s=$(curl -s -m 2 -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getSlot","params":[{"commitment":"processed"}]}' http://$ip:8899 | jq -r .result 2>/dev/null); [ -n "$s" ] && [ "$s" != null ] && break; done
echo "$(date -u +%FT%T.%3NZ) $s $*" | tee -a ~/rc/events.log
