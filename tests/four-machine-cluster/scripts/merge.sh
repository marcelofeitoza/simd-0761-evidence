#!/bin/bash
# On the hub: every node's extract (extract.sh, run on each machine) into ~/rc/all/<node>/, then
#   bank-hashes.csv   slot, leader, finalized block (1/0), one column per node: every distinct hash it froze the slot with
#                     ("+" between two). FP's own blocks: "led" (their hash is in the footer the others check)
#   agreement.txt     the counts of rules 1, 2 and 3 of PASS-RULES.md
#   merge.sh <B>      B: the first slot of the epoch in which the feature is active (or 0 when not yet)
set -u
B=${1:-0}
declare -A IP=([A1]=192.0.2.6 [AU]=192.0.2.4 [A2]=192.0.2.3 [FP]=192.0.2.5)
mkdir -p ~/rc/all
for m in A1 AU A2 FP; do
  ssh ${IP[$m]} "bash ~/scripts/extract.sh" | sed "s/^/[$m machine] /"
  rsync -a ${IP[$m]}:rc/extract/ ~/rc/all/
done
last=$(cat ~/rc/all/*/frozen.txt | awk '{print $2}' | sort -n | tail -1)
~/harness/target/release/rc ~/rc/gen blocks 192.0.2.6:8899 0 $last > ~/rc/all/blocks.csv 2>/dev/null \
  || ~/harness/target/release/rc ~/rc/gen blocks 192.0.2.3:8899 0 $last > ~/rc/all/blocks.csv
nodes=$(ls ~/rc/all | grep -vE '\.(csv|txt)$' | tr '\n' ' ')
# the leader of every slot by name: from the schedule where a node still has it (only recent epochs), else from the
# nodes' own logs (leader.txt), else from the other slots of its 4-slot leader window; AUP leads as AU (same identity)
awk -F, -v IDS="$HOME/rc/genesis/identities.txt" -v ALL="$HOME/rc/all" -v NODES="$nodes" '
BEGIN { while ((getline l < IDS) > 0) { split(l, f, " "); name[f[2]] = f[1] }
  n = split(NODES, nd, " "); for (i = 1; i <= n; i++) { m = (nd[i] == "AUP") ? "AU" : nd[i]; file = ALL "/" nd[i] "/leader.txt"; while ((getline l < file) > 0) { split(l, f, " "); L[f[1]] = m } } }
NR == 1 { next }
{ s = $1; ld = ($2 in name) ? name[$2] : ""; if (ld == "" && (s in L)) ld = L[s]; row[s] = ld; blk[s] = $3; ord[++k] = s }
END { print "slot,leader,block"; for (i = 1; i <= k; i++) { s = ord[i]; ld = row[s]; w = s - s % 4
  if (ld == "") for (j = w; j < w + 4; j++) if (row[j] != "") { ld = row[j]; break }
  if (ld == "") for (j = w; j < w + 4; j++) if (j in L) { ld = L[j]; break }
  print s "," (ld == "" ? "?" : ld) "," blk[s] } }' ~/rc/all/blocks.csv > ~/rc/all/blocks-named.csv
echo "leaders: $(awk -F, 'NR>1 {c[$2]++} END {for (k in c) printf "%s %d  ", k, c[k]}' ~/rc/all/blocks-named.csv)"
# patched nodes: every node whose build is P (from its events.log), the replaced AU included
patched=""; for n in $nodes; do grep -q " start [a-z]* P " ~/rc/all/$n/events.log 2>/dev/null && patched="$patched $n"; done
echo "nodes: $nodes; patched: $patched; B = $B; last frozen slot $last"
awk -v B=$B -v NODES="$nodes" -v PATCHED="$patched" -v IDS="$HOME/rc/genesis/identities.txt" -v ALL="$HOME/rc/all" '
BEGIN {
  n = split(NODES, node, " "); split(PATCHED, pp, " "); for (i in pp) isp[pp[i]] = 1
  ctl["N"] = 1; ctl["W"] = 1; ncl = 0; for (i = 1; i <= n; i++) if (!(node[i] in ctl)) ncl++   # the controls are not cluster nodes
  while ((getline l < IDS) > 0) { split(l, f, " "); name[f[2]] = f[1] }
  FS = ","; while ((getline l < (ALL "/blocks-named.csv")) > 0) { split(l, f, ","); if (f[1] ~ /^[0-9]+$/) { lead[f[1]] = (f[2] in name) ? name[f[2]] : f[2]; blk[f[1]] = f[3] } }
  FS = " "
  for (i = 1; i <= n; i++) {
    file = ALL "/" node[i] "/frozen.txt"
    while ((getline l < file) > 0) { split(l, f, " "); k = node[i] SUBSEP f[2]; if (index(" " h[k] " ", " " f[3] " ") == 0) h[k] = (h[k] == "" ? f[3] : h[k] " " f[3]); if (f[2] > maxs) maxs = f[2] }
  }
  hdr = "slot,leader,block"; for (i = 1; i <= n; i++) hdr = hdr "," node[i]; print hdr > (ALL "/bank-hashes.csv")
  for (s = 0; s <= maxs; s++) {
    line = s "," lead[s] "," blk[s]; any = 0
    for (i = 1; i <= n; i++) { k = node[i] SUBSEP s; c = h[k]; if (c == "" && node[i] == "FP" && lead[s] == "FP" && blk[s] == 1) c = "led"; gsub(/ /, "+", c); line = line "," c; if (h[k] != "") any = 1 }
    if (any || blk[s] == 1) print line > (ALL "/bank-hashes.csv")
    # rule 2: patched nodes; rule 1: all nodes before B
    delete d; nd = 0; delete e; ne = 0; cnt = 0; four = 0
    for (i = 1; i <= n; i++) { k = node[i] SUBSEP s; if (h[k] == "") continue; m = split(h[k], hh, " "); if (!(node[i] in ctl)) cnt++; if (node[i] ~ /^(A1|A2|AU|FP)$/) four++
      for (j = 1; j <= m; j++) { if (!(node[i] in ctl) && !(hh[j] in e)) { e[hh[j]] = 1; ne++ } ; if (isp[node[i]] && !(hh[j] in d)) { d[hh[j]] = 1; nd++ } } }
    if (nd > 1) { r2bad++; if (r2first == "") r2first = s }
    if (nd >= 1) r2n++
    if (B == 0 || s < B) { if (cnt >= 2) { r1n++; if (ne > 1) { r1bad++; if (r1first == "") r1first = s } } ; if (four == 4) r1all++ }
  }
  close(ALL "/bank-hashes.csv")
  printf "rule 1 (before B, all nodes): %d slots frozen by two or more, %d of them by all four of A1, A2, AU, FP; %d differ (first %s)\n", r1n, r1all, r1bad, r1first
  printf "rule 2 (patched nodes, whole run): %d slots frozen by a patched node, %d with more than one hash among patched nodes (first %s)\n", r2n, r2bad, r2first
}' /dev/null | tee ~/rc/all/agreement.txt
for n in $nodes; do echo "$n: $(wc -l < ~/rc/all/$n/frozen.txt) frozen lines, $(wc -l < ~/rc/all/$n/mismatch.txt) mismatch lines"; done | tee -a ~/rc/all/agreement.txt
