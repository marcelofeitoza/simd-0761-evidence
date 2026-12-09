#!/bin/bash
# Mixed cluster: one private cluster of patched Firedancer and patched Agave validators with equal stake, so that no block
# is final unless both clients vote for it (finality needs 60 percent of the stake). Unstaked Firedancer observers of control
# builds follow it, and each must leave the chain. The same traffic as in the ledger replay runs through the activation of the feature.
# Then the ledger of an Agave node, whose blocks both clients produced, is replayed by Firedancer's backtest and by Agave's
# ledger tool, patched and as controls.
#   exp-live.sh [run name] [nodes, default "FP FP AP AP fU fC"]
set -u
H=~/clients-together; R=$H/run/${1:-live}; CT=$H/target/release/ct
NODES=(${2:-FP FP AP AP fU fC})
[ -e $R ] && { echo "$R exists"; exit 1; }
$H/cluster.sh $R net
$H/cluster.sh $R genesis "${NODES[*]}" 256
rpcs=(); ledger=""
for i in "${!NODES[@]}"; do [[ ${NODES[$i]:0:1} =~ [Ff] ]] && $H/cluster.sh $R start $i; done
sleep 10
for i in "${!NODES[@]}"; do
  [[ ${NODES[$i]:0:1} =~ [Aa] ]] || continue
  $H/cluster.sh $R start $i; sleep 5
  rpcs+=(10.77.0.$((11 + i)):8899); [ -z "$ledger" ] && ledger=$i
done
$CT traffic $R $(IFS=,; echo "${rpcs[*]}") 3 4
sleep 5
$CT banks $R
$CT results $R
$H/cluster.sh $R stop
for b in P U N W C; do $H/replay-fd.sh $R $ledger $b $([ $b = P -o $b = C ] && echo events); done
$CT results $R $R/bt-P/events.txt backtest-P
$CT results $R $R/bt-C/events.txt backtest-C
$CT gate $R
for b in P U N W; do $H/replay-agave.sh $R $ledger $b; done
# give back the huge pages this run reserved (pages in use elsewhere stay)
echo 0 | sudo tee /proc/sys/vm/nr_hugepages > /dev/null
echo ALL DONE
