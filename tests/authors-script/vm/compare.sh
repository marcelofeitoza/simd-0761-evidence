#!/bin/bash
# R1: the script's output against the proposal's file, and controls
cd ~/authors-script
P=params.txt; sha256sum $P
F=$(for t in 2 3 4 5 6 7 8 9 10 11 12 13; do echo gen/$t/poseidon_params_n255_t${t}_alpha5_M128.txt; done)
bash to-params.sh $F > from-script.txt; sha256sum from-script.txt
echo "constants in the proposal's file: $(grep -vc T $P)   from the script: $(grep -vc T from-script.txt)"
cmp $P from-script.txt && echo "R1: IDENTICAL, byte for byte"
awk 'FNR==NR{a[FNR]=$0;next} /^T/{if(t)print t": "n" constants, "d" differ"; t=$0;n=0;d=0;if(a[FNR]!=$0)d++;next}{n++; if(a[FNR]!=$0)d++} END{print t": "n" constants, "d" differ"}' $P from-script.txt
echo "--- control: one hexadecimal digit changed, at 40 places spread over the file; every one has to be seen"
L=$(wc -l < $P); ok=0
for k in $(seq 1 40); do n=$(( (k*L/40) )); c=$(( (k*7)%64+1 ))
  awk -v n=$n -v c=$c 'NR==n && !/^T/{d=substr($0,c,1); e=(d=="0")?"1":"0"; $0=substr($0,1,c-1) e substr($0,c+1)} {print}' $P > bad.txt
  if cmp -s $P bad.txt; then echo "place $k: line is a T line, nothing changed"; continue; fi
  if cmp -s bad.txt from-script.txt; then echo "place $k NOT SEEN"; else ok=$((ok+1)); fi; done
echo "seen: $ok"
