#!/bin/bash
# Why an emit log can hold a backtrace from Firedancer's library although the run finishes (the first
# batch of emit logs for seeds 300 to 307, which is not kept, did). Firedancer's sol_compat_init installs a handler for SIGHUP, SIGPIPE, SIGALRM and other
# signals (src/util/log/fd_log.c, fd_log_private_sig_trap) with SA_RESETHAND; the handler prints a
# backtrace and returns, so the first such signal does not stop the process.
# Test: send one SIGHUP to a running pfuzz emit (Firedancer loaded), and the same to pfuzz with only
# Agave loaded (the control: there the default action must end the process).
# Pass rule, fixed before the run: with Firedancer loaded the log has a backtrace whose first frames
# are fd-detail2.so and libc, and the run still prints its SUMMARY; without Firedancer the process
# is ended by SIGHUP (exit 129) and prints no SUMMARY.
set -u
L=~/fuzz/libs; P=~/fuzz/pfuzz/target/release/pfuzz; O=~/fuzz/out/sighup; mkdir -p $O
$P features --fd $L/fd-detail2.so 2>/dev/null | grep -E '^[hs] ' > $O/features.txt
$P emit --agave $L/agave-detail2.so --fd $L/fd-detail2.so --detail --seed 9300 --count 20000 $O/rec.bin > $O/with-fd.log 2>&1 &
pid=$!; sleep 5; kill -HUP $pid; wait $pid; echo "exit $?" >> $O/with-fd.log
PF_FEATURES=$O/features.txt $P run --agave $L/agave-detail2.so --agave-only-memory --detail --seed 9300 --count 20000 > $O/agave-only.log 2>&1 &
pid=$!; sleep 5; kill -HUP $pid; wait $pid; echo "exit $?" >> $O/agave-only.log
rm -f $O/rec.bin
for f in with-fd agave-only; do
  echo "$f: backtrace lines: $(grep -c '^/' $O/$f.log), first frame: $(grep -m1 '^/' $O/$f.log | sed 's#.*/##'), SUMMARY: $(grep -c '^SUMMARY' $O/$f.log), $(tail -n1 $O/$f.log)"
done
