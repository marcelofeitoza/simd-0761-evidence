#!/bin/bash
# On a machine: restart an Agave node of this machine from a snapshot ARCHIVE (not the bank state it kept on disk).
#   snapshot-restart.sh <node> <key> <ip> before <B> <entrypoint...>   all archives of slot B or later are moved aside, so
#                                                                      the node loads the newest full snapshot before B
#   snapshot-restart.sh <node> <key> <ip> after <B> <entrypoint...>    the newest archives, which must be after B
# The node then replays its own blockstore from the snapshot's slot to the cluster's tip.
set -eu
n=$1; key=$2; ip=$3; when=$4; B=$5; shift 5
d=~/rc/nodes/$n; L=$d/ledger
bash ~/scripts/node.sh stop $n
sleep 15   # the stopped process can hold the ledger lock a little longer (attempt 1 of rule 8b failed on it)
aside=$d/aside-$(date +%s); mkdir -p $aside
ls $L | grep -E '^(incremental-)?snapshot-.*\.tar' > $aside/archives-before-restart.txt || true
if [ $when = before ]; then
  for f in $(ls $L | grep -E '^snapshot-[0-9]+-.*\.tar'); do s=$(echo $f | cut -d- -f2); [ $s -ge $B ] && mv $L/$f $aside/; done
  for f in $(ls $L | grep -E '^incremental-snapshot-[0-9]+-[0-9]+-.*\.tar'); do s=$(echo $f | cut -d- -f4); [ $s -ge $B ] && mv $L/$f $aside/; done
fi
full=$(ls $L | grep -E '^snapshot-[0-9]+-.*\.tar' | sort -t- -k2 -n | tail -1)
inc=$(ls $L | grep -E '^incremental-snapshot-[0-9]+-[0-9]+-.*\.tar' | sort -t- -k4 -n | tail -1)
echo "$(date -u +%FT%T.%3NZ) snapshot restart ($when B=$B): full $full, newest incremental $inc, moved aside $(ls $aside | grep -c tar)" | tee -a $d/events.log
EXTRA="--use-snapshot-archives-at-startup always" bash ~/scripts/node.sh agave $n $key P $ip 8000 vote nofetch "$@"
