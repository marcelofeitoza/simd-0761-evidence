#!/bin/bash
# On the hub: measurement windows of the missed-slot comparison, one after the other, each `LEN` seconds (default 600).
#   windows.sh idle bn bls ...     idle: nothing is sent; bn: mixed traffic + BN254 load; bls: mixed traffic + BLS12-381 load
# Each start and end is written to ~/rc/windows.log with the time and A1's (else A2's) processed slot. Afterwards the
# generator goes back to the mixed traffic alone.
LEN=${LEN:-600}
slot() { for ip in 192.0.2.6 192.0.2.3; do s=$(curl -s -m 2 -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getSlot","params":[{"commitment":"processed"}]}' http://$ip:8899 | jq -r .result 2>/dev/null); [ -n "$s" ] && [ "$s" != null ] && { echo $s; return; }; done; echo -; }
for k in "$@"; do
  case $k in idle) m=idle ;; bn) m=mixed+bn ;; bls) m=mixed+bls ;; mixed) m=mixed ;; *) echo "unknown window $k"; exit 1 ;; esac
  echo $m > ~/rc/gen/mode
  echo "$(date -u +%FT%T.%3NZ) $(slot) window $k start" >> ~/rc/windows.log
  sleep $LEN
  echo "$(date -u +%FT%T.%3NZ) $(slot) window $k end" >> ~/rc/windows.log
done
echo mixed > ~/rc/gen/mode
