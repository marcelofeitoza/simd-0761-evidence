#!/bin/bash
# On the hub, at the end: slot time per window, and vote and root progress per node, from windows.log and the watcher.
#   report.sh
W=~/rc/gen
echo "== slot time per window (from windows.log: A1's or A2's processed slot at start and end)"
awk '{split($1,a,"T"); split(a[2],t,":"); s=t[1]*3600+t[2]*60+t[3]; k=$4; if ($5=="start") {st[k]=s; ss[k]=$2} else if (ss[k]!="") {printf "%s %s..%s: %.1f ms per slot\n", k, ss[k], $2, 1000*(s-st[k])/($2-ss[k]); sum[k]+=s-st[k]; n[k]+=$2-ss[k]}} END {for (k in sum) printf "ALL %s: %d slots, %.1f ms per slot\n", k, n[k], 1000*sum[k]/n[k]}' ~/rc/windows.log
echo
echo "== finalized slot behind the highest processed slot of the cluster, per node (watcher, every 2 s)"
awk -F, '{t=$1; if (t!=pt) {for (k in fin) {lag=mx-fin[k]; c[k]++; L[k]+=lag; if (lag>M[k]) M[k]=lag; if (lag>32) b[k]++}; delete fin; mx=0; pt=t}
  if ($3 ~ /^[0-9]+$/ && $3>mx) mx=$3; if ($5 ~ /^[0-9]+$/) fin[$2]=$5}
  END {for (k in c) printf "%s: %d samples, mean %.1f slots behind, max %d, %d samples more than 32 behind\n", k, c[k], L[k]/c[k], M[k], b[k]}' $W/watch-slots.csv | sort
echo
echo "== votes and roots (getVoteAccounts every 10 s, from the first node that answered): root behind the highest last vote"
awk -F, '$3=="current" || $3=="delinquent" {t=$1; if (t!=pt) {for (k in r) {lag=mv-r[k]; c[k]++; L[k]+=lag; if (lag>M[k]) M[k]=lag}; delete r; mv=0; pt=t}
  if ($6+0>mv) mv=$6+0; r[substr($4,1,6)]=$7+0; if ($3=="delinquent") d[substr($4,1,6)]++}
  END {for (k in c) printf "%s: %d samples, root mean %.1f slots behind the highest vote, max %d, delinquent in %d samples\n", k, c[k], L[k]/c[k], M[k], d[k]+0}' $W/watch-votes.csv | sort
