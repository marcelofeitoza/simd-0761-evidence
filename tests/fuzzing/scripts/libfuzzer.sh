#!/bin/bash
# Coverage-guided: libFuzzer, N workers, for SECONDS, on the instrumented libraries of
# both clients (detail harness), keeping going after a difference (each one is saved as a crash file).
# Usage: libfuzzer.sh NAME N SECONDS [AGAVE_SO] [FD_SO]
set -u
NAME=$1 N=$2 T=$3 A=${4:-$HOME/fuzz/libs/agave-cov.so} F=${5:-$HOME/fuzz/libs/fd-cov.so}
D=~/fuzz/lf/$NAME; mkdir -p $D/corpus $D/crashes
cd $D
# -timeout=0: libFuzzer arms SIGALRM for its timeout but does not replace a handler already set, and
# Firedancer's library sets one that aborts the process (exit 142). Fork mode fails the same way. Instead N
# independent workers, each restarted after a difference (saved as a crash file) until the time is up.
end=$(($(date +%s)+T))
for w in $(seq 1 $N); do (
  while [ $(date +%s) -lt $end ]; do
    left=$((end-$(date +%s)))
    PF_LAST=$D/last-$w.ctx PF_ARTIFACTS=$D/crashes PF_AGAVE=$A PF_FD=$F PF_DETAIL=1 nice ~/fuzz/libs/pfuzz-lf -max_total_time=$left -rss_limit_mb=0 -malloc_limit_mb=0 \
  -max_len=2048 -use_value_profile=1 -timeout=0 -print_final_stats=1 -artifact_prefix=$D/crashes/ $D/corpus >> $D/worker-$w.log 2>&1
    rc=$?
    # a library crash: Firedancer's signal handler stops the process before libFuzzer can save the input
    if [ $rc -ne 0 ] && [ $(date +%s) -lt $end ]; then cp $D/last-$w.ctx $D/crashes/crash-$(date +%s)-w$w.ctx; echo "worker $w: exit $rc, input saved" >> $D/restarts.log; fi
    sleep 1
  done ) & done
wait
cat $D/worker-*.log > $D/libfuzzer.log
echo "corpus: $(ls $D/corpus | wc -l) inputs; crash files: $(ls $D/crashes | wc -l)" >> $D/libfuzzer.log
tail -n 25 $D/libfuzzer.log
