#!/bin/bash
# More MSan in the same wall time: four more replays of the same record files, starting at record
# 30,000 (fdrun's 4th argument skips records), 12,000 records each.
set -u
cd ~/fuzz/out/records
export MSAN_OPTIONS=abort_on_error=1
for s in 400 401 402 403; do
  ( nice ~/fuzz/libs/fdrun-msan-skip ~/fuzz/libs/fd-msan.so rec-$s.bin 12000 30000 > msan-skip-$s.log 2>&1; echo "exit $?" >> msan-skip-$s.log ) &
done
wait
grep -h "^fdrun\|exit" msan-skip-*.log
