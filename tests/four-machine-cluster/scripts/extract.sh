#!/bin/bash
# On each machine: from the logs of every node of this machine, into ~/rc/extract/<node>/:
#   frozen.txt     time slot hash        Agave: "bank frozen: <slot> hash: <h>"; Firedancer: "slot <s>: bank hash matches,
#                                        footer declares <h>, executed <h>" (a block it replayed; its own blocks carry their
#                                        hash in the footer, which the other nodes check)
#   mismatch.txt   every line that reports a bank hash that differs, and every panic
#   replay.txt     Agave: slot replay_total_elapsed_us execute_us total_transactions (datapoint replay-slot-stats; execute_us is
#                  the time spent executing the transactions, summed over the threads that ran them)
#   leader.txt     slots this node was leader of (Firedancer: "becoming leader for slot"; Agave: the datapoints leader-slot-start-to-cleared-elapsed-ms and cost_tracker_stats with is_leader=true)
# A node's log is cut at its restarts only by time, so a slot frozen twice appears twice.
set -u
for d in ~/rc/nodes/*; do
  n=$(basename $d); o=~/rc/extract/$n; mkdir -p $o
  if [ -f $d/fd.toml ]; then
    sudo cat $(ls -tr $d/fd.log*) | grep -a 'bank hash matches, footer declares' | sed -E 's/^[A-Z]+ +([0-9-]+ [0-9:.]+) .*slot ([0-9]+): bank hash matches, footer declares ([1-9A-HJ-NP-Za-km-z]+), executed ([1-9A-HJ-NP-Za-km-z]+).*/\1 \2 \4 \3/' | awk '{print $1"T"$2, $3, $4, ($4==$5 ? "" : "FOOTER-DIFFERS:"$5)}' > $o/frozen.txt
    sudo cat $(ls -tr $d/fd.log*) | grep -a -E 'mismatch|does not match|bank hash differs|panicked' > $o/mismatch.txt
    sudo cat $(ls -tr $d/fd.log*) | grep -a 'becoming leader for slot' | sed -E 's/.*becoming leader for slot ([0-9]+), parent slot is ([0-9]+).*/\1 \2/' > $o/leader.txt
  else
    cat $(ls -tr $d/agave.log*) | grep -a "bank frozen: " | sed -E 's/^\[([^ ]+) .*bank frozen: ([0-9]+) hash: ([1-9A-HJ-NP-Za-km-z]+).*/\1 \2 \3/' > $o/frozen.txt
    grep -a -hE 'leader said the bank hash should be|bank hash mismatch|panicked at|has been finalized, however' $(ls -tr $d/agave.log*) $d/agave.out > $o/mismatch.txt
    cat $(ls -tr $d/agave.log*) | grep -a -o -E "cost_tracker_stats,is_leader=true bank_slot=[0-9]+|datapoint: leader-slot-start-to-cleared-elapsed-ms slot=[0-9]+" | grep -o -E "[0-9]+$" | sort -nu > $o/leader.txt
    cat $(ls -tr $d/agave.log*) | grep -a "datapoint: replay-slot-stats " | sed -E 's/.* slot=([0-9]+)i.*/\1 &/' | awk '{s=$1; t=""; e=""; x=""; for(i=1;i<=NF;i++){ if($i ~ /^replay_total_elapsed=/){t=$i}; if($i ~ /^execute_us=/){e=$i}; if($i ~ /^total_transactions=/){x=$i} } gsub(/[a-z_]+=|i/,"",t); gsub(/[a-z_]+=|i/,"",e); gsub(/[a-z_]+=|i/,"",x); print s, t, e, x}' > $o/replay.txt
  fi
  cp $d/events.log $o/ 2>/dev/null
  echo "$n: $(wc -l < $o/frozen.txt) frozen, $(wc -l < $o/mismatch.txt) mismatch lines"
done
