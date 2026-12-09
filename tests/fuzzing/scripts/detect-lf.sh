#!/bin/bash
# Five controls per client (digit, norange, price, one order change, nogate), given to the coverage-guided fuzzer: libFuzzer from an empty
# corpus, one worker, until the first difference or 600 s. The control library is not instrumented,
# so the coverage comes from the other client's instrumented library.
# Usage: detect-lf.sh fd|agave NAMES...
set -u
side=$1; shift
L=~/fuzz/libs; D=~/fuzz/out/detect-lf; mkdir -p $D
for n in "$@"; do
  W=$D/$side-$n; mkdir -p $W/corpus $W/crashes
  if [ $side = fd ]; then A=$L/agave-cov.so; F=$L/fd-$n.so; else A=$L/agave-$n.so; F=$L/fd-cov.so; fi
  t0=$(date +%s)
  PF_ARTIFACTS=$W/crashes PF_AGAVE=$A PF_FD=$F PF_DETAIL=1 timeout 700 $L/pfuzz-lf -max_total_time=600 -timeout=0 -rss_limit_mb=0 -max_len=2048 -use_value_profile=1 -seed=1 $W/corpus > $W/libfuzzer.log 2>&1
  t1=$(date +%s)
  execs=$(grep -a -o "^#[0-9]*" $W/libfuzzer.log | tail -n1)
  echo "$side-$n: $(ls $W/crashes/*.txt 2>/dev/null | wc -l) difference(s) after $((t1-t0)) s, last libFuzzer count $execs | $(cat $W/crashes/*.txt 2>/dev/null | head -n1 | cut -c1-200)"
done
