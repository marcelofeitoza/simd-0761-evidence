#!/bin/bash
# Replays the records through Firedancer's library under ASan+UBSan or MSan (fdrun, built with the
# same sanitizer). The effects must equal, byte for byte, those of the release build.
# Usage: sanitize.sh asan|msan FIRST_SEED PROCS
set -u
K=$1 S0=$2 PROCS=$3
D=~/fuzz/out/records; L=~/fuzz/libs
export ASAN_OPTIONS=abort_on_error=1:detect_leaks=0:allocator_may_return_null=1 UBSAN_OPTIONS=print_stacktrace=1:halt_on_error=1 MSAN_OPTIONS=abort_on_error=1
for k in $(seq 0 $((PROCS-1))); do
  s=$((S0+k))
  ( nice $L/fdrun-$K $L/fd-$K.so $D/rec-$s.bin ${MAX:-1000000} > $D/$K-$s.log 2>&1; echo "exit $?" >> $D/$K-$s.log ) &
done
wait
for k in $(seq 0 $((PROCS-1))); do s=$((S0+k)); echo "$K seed $s: $(grep -h '^fdrun' $D/$K-$s.log) $(tail -n1 $D/$K-$s.log) | sanitizer reports: $(grep -c 'ERROR: \(Address\|Memory\)Sanitizer\|runtime error' $D/$K-$s.log)"; done
