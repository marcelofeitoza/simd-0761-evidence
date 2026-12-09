#!/bin/bash
# On the hub, after end.sh: every analysis of the README, into ~/rc/final/, then collect.sh packs it with the logs.
set -u
B=$(awk '/^boundary/{print $2}' ~/rc/gen/activation.txt)
F=~/rc/final; mkdir -p $F
echo mixed > ~/rc/gen/mode
[ -s $F/check.txt ] || { E=$(curl -s -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getSlot","params":[{"commitment":"finalized"}]}' http://192.0.2.3:8899 | jq .result)
echo idle > ~/rc/gen/mode   # traffic ends here
bash ~/scripts/ev.sh "traffic stopped; final check of slots 2030 to $E"
~/harness/target/release/rc ~/rc/gen check 192.0.2.3:8899 2030 $E > $F/check.txt 2>&1
cp ~/rc/gen/check/2030-$E.slots.csv $F/check-slots.csv; }
bash ~/scripts/merge.sh $B > $F/merge.txt 2>&1
R=""; for n in A1 A2 AU AUP; do R="$R $HOME/rc/all/$n/replay.txt"; done
~/harness/target/release/rc ~/rc/gen stats ~/rc/all/blocks-named.csv ~/rc/windows.log ~/rc/exclude.txt $B $R > $F/stats.txt 2>&1
bash ~/scripts/report.sh > $F/report.txt 2>&1
# execution time per unit of the generator's transactions, by window kind (Agave nodes, slots they replayed)
for n in A1 A2 AUP; do
  awk -v N=$n 'FNR==1 {f++} f==1 {if ($3=="window") { if ($5=="start") {k=$4; s0=$2} else {nw++; K[nw]=k; S[nw]=s0; E[nw]=$2} } next}
    f==2 { split($0, c, ","); if (c[1] ~ /^[0-9]+$/) cu[c[1]]=c[4]; next }
    f==3 { s=$1; for (i=1;i<=nw;i++) if (s>=S[i] && s<E[i] && (s in cu) && cu[s]>0) { ph=(S[i]>='$B')?"after":"before"; x[ph" "K[i]]+=$3; u[ph" "K[i]]+=cu[s]; m[ph" "K[i]]++ } }
    END { for (k in x) printf "%s %s: %d slots, %.1f ns of execution per unit consumed (execute_us / computeUnitsConsumed)\n", N, k, m[k], 1000*x[k]/u[k] }' \
    FS=" " ~/rc/windows.log FS="," $F/check-slots.csv FS=" " ~/rc/all/$n/replay.txt | sort
done > $F/ns-per-unit.txt
# rule 3 and 10: first slot where each of AU, N, W differs from the patched nodes, and their mismatch lines
awk -F, 'NR==1 {for (i=1;i<=NF;i++) c[$i]=i; next} { p=""; for (k in c) if (k ~ /^(A1|A2|AUP)$/ && $c[k]!="") { p=$c[k]; break }
  for (k in c) if (k ~ /^(AU|N|W)$/ && $c[k]!="") { n[k]++; if (p!="" && $c[k]!=p && !(k in first)) first[k]=$1 } }
  END { for (k in n) printf "%s: froze %d slots; first slot with another hash than the patched nodes: %s\n", k, n[k], first[k] }' ~/rc/all/bank-hashes.csv > $F/divergence.txt
for n in AU N W; do echo "== $n"; cut -c1-400 ~/rc/all/$n/mismatch.txt; done >> $F/divergence.txt
bash ~/scripts/collect.sh $B
cp -r $F ~/rc/out/final && (cd ~/rc && tar czf out.tgz out) && du -sh ~/rc/out.tgz
bash ~/scripts/ev.sh "final analysis done"
