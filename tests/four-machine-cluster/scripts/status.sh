#!/bin/bash
# On the hub: a short health report of every node of the run (and any control node that exists).
declare -A IP=([A1]=192.0.2.6 [AU]=192.0.2.4 [A2]=192.0.2.3 [FP]=192.0.2.5)
for n in A1 AU A2 FP; do
  ip=${IP[$n]}
  ssh -o ConnectTimeout=5 $ip "for d in ~/rc/nodes/*; do
    m=\$(basename \$d); b=\$(cat \$d/build 2>/dev/null)
    if [ -f \$d/fd.toml ]; then
      up=\$(pgrep -f \"run --config \$d/fd.toml\" >/dev/null && echo up || echo DOWN)
      last=\$(grep 'bank hash matches' \$d/fd.log | tail -1 | sed -E 's/.*slot ([0-9]+):.*/\\1/')
      mm=\$(grep -c 'mismatch' \$d/fd.log)
      echo \"\$m (fd \$b) \$up: replayed-and-matched \$(grep -c 'bank hash matches' \$d/fd.log), last \$last, lines with mismatch \$mm\"
    else
      up=\$(kill -0 \$(cat \$d/pid) 2>/dev/null && echo up || echo DOWN)
      last=\$(grep 'bank frozen' \$d/agave.log | tail -1 | sed -E 's/.*bank frozen: ([0-9]+) .*/\\1/')
      mm=\$(grep -c 'leader said the bank hash should be' \$d/agave.log)
      echo \"\$m (agave \$b) \$up: frozen \$(grep -c 'bank frozen' \$d/agave.log), last \$last, mismatches \$mm, panics \$(grep -c 'panicked' \$d/agave.out \$d/agave.log | awk -F: '{s+=\$2} END {print s}')\"
    fi
  done"
done
for n in A1 A2 AU; do
  r=$(curl -s -m 3 -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getSlot","params":[{"commitment":"finalized"}]}' http://${IP[$n]}:8899)
  echo "$n finalized: $r"
done
