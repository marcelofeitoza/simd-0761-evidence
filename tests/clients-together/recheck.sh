#!/bin/bash
# Recomputes, from a packed run (logs/<run> as pack-logs.sh makes it), every node's bank hashes and the comparisons: `ct banks`
# (every column of banks.tsv, the observers' too), `ct gate` and, if the run has Firedancer validators with events, `ct results`.
# It works on a copy and compares the recomputed banks.tsv with the kept one.
#   recheck.sh <packed run dir> [ct]
set -eu
P=$(cd "$1" && pwd); CT=${2:-~/clients-together/target/release/ct}; T=$(mktemp -d); [ -n "${KEEP:-}" ] || trap "rm -r $T" EXIT
cp $P/nodes $P/traffic.log $P/txs.tsv $T/
for d in $P/n[0-9]*; do
  n=$(basename $d); mkdir -p $T/$n; cp $d/build $T/$n/ 2>/dev/null || true
  if [ -f $d/agave-bank-lines.log.gz ]; then gunzip -c $d/agave-bank-lines.log.gz > $T/$n/agave.log; fi
  if [ -f $d/fd-bank-lines.log.gz ]; then gunzip -c $d/fd-bank-lines.log.gz > $T/$n/fd.log; cat $d/fd-errors.log >> $T/$n/fd.log 2>/dev/null || true; fi
  if [ -f $d/events.txt.gz ]; then gunzip -c $d/events.txt.gz > $T/$n/events.txt; fi
done
$CT banks $T > /dev/null || true
$CT gate $T > /dev/null || true
if ls $T/n*/events.txt > /dev/null 2>&1; then $CT results $T > /dev/null || true; fi
echo "== $P"
grep -hE "^(PASS|FAIL)" $T/banks.log $T/gate.log $T/results.log 2>/dev/null | cut -c1-500
if cmp -s $T/banks.tsv $P/banks.tsv; then echo "banks.tsv recomputed from the kept lines: identical to the kept banks.tsv"
else
  # The kept banks.tsv was made while the nodes still ran; the kept lines were taken after they stopped, so they may hold
  # more slots at the end. Compare the rows of the slots from the first to the last test transaction, which the checks use.
  lo=$(awk -F'\t' 'NR>1{print $4}' $P/txs.tsv | sort -n | head -1); hi=$(awk -F'\t' 'NR>1{print $4}' $P/txs.tsv | sort -n | tail -1)
  cut_rows() { awk -F'\t' -v lo=$lo -v hi=$hi 'NR==1 || ($1>=lo && $1<=hi)' $1; }
  if cmp -s <(cut_rows $T/banks.tsv) <(cut_rows $P/banks.tsv); then
    echo "banks.tsv recomputed from the kept lines: identical to the kept banks.tsv in slots $lo to $hi (the test transactions); outside them: $(diff $T/banks.tsv $P/banks.tsv | grep -c '^[<>]') rows differ, the slots after the kept table was made"
  else echo "banks.tsv recomputed from the kept lines: DIFFERENT in slots $lo to $hi"; diff <(cut_rows $T/banks.tsv) <(cut_rows $P/banks.tsv) | head -5; fi
fi
