#!/bin/bash
# Collects the files needed to check a run into ~/clients-together/logs/<run>.tgz: the harness's own logs (every PASS
# and FAIL line), the tables, and from each node and replay the lines that matter (bank hashes, refusals), whole: no line is
# cut. Full node logs stay on the machine.
# recheck.sh recomputes banks.tsv, the results and the gate from what this keeps.
#   pack-logs.sh <run name>
set -u
H=~/clients-together; R=$H/run/$1; O=$H/logs/$1
rm -rf $O; mkdir -p $O
cp $R/nodes $R/genesis.out $O/ 2>/dev/null
for f in traffic.log banks.log banks.tsv txs.tsv results.log results-backtest-P.log results-backtest-C.log gate.log blockstore2shredcap.log; do [ -f $R/$f ] && cp $R/$f $O/; done
cp $R/replay-*.log $O/ 2>/dev/null
[ -f $H/exp-$1.out ] && cp $H/exp-$1.out $O/experiment.out
# slot, matches|mismatch, the hash the block's footer declares, the hash this node executed
fdtab() { grep -E "\[replay_block_complete\]: slot [0-9]+: bank hash (matches|mismatch)" "$1" | sed -E 's/.*\[replay_block_complete\]: slot ([0-9]+): bank hash (matches|mismatch), footer declares ([A-Za-z0-9]+)(,| but) executed ([A-Za-z0-9]+).*/\1\t\2\t\3\t\5/'; }
for d in $R/n[0-9]*; do
  n=$(basename $d); mkdir -p $O/$n
  cp $d/build $O/$n/ 2>/dev/null; [ -f $d/fd.toml ] && cp $d/fd.toml $O/$n/
  if [ -f $d/agave.log ]; then
    grep -E "bank frozen|leader said the bank hash|bank hash mismatch|panicked" $d/agave.log | gzip > $O/$n/agave-bank-lines.log.gz
    grep -m3 -E "agave-validator [0-9]|Starting validator with" $d/agave.log > $O/$n/agave-version.log
  fi
  if [ -f $d/fd.log ]; then
    grep -E "bank hash matches|bank hash mismatch|HARD FORK|marked slot|booting validator|becoming leader" $d/fd.log | gzip > $O/$n/fd-bank-lines.log.gz
    { printf "slot\tresult\tdeclared\texecuted\n"; fdtab $d/fd.log; } > $O/$n/fd-banks.tsv
    grep -E "^(ERR|CRIT)" $d/fd.log | cut -c1-400 > $O/$n/fd-errors.log
  fi
  [ -f $d/events.txt ] && gzip -c $d/events.txt > $O/$n/events.txt.gz
done
for b in $R/bt-*; do [ -d $b ] || continue; k=$(basename $b); mkdir -p $O/$k
  cp $b/bt.toml $b/backtest.out $O/$k/ 2>/dev/null
  grep -E "Bank hash matches|Bank hash mismatch|marked slot|Backtest playback done|bank hash mismatch|booting" $b/backtest.log | gzip > $O/$k/backtest-bank-lines.log.gz
  [ -f $b/events.txt ] && gzip -c $b/events.txt > $O/$k/events.txt.gz
done
for l in $R/lt-*; do [ -d $l ] || continue; k=$(basename $l); mkdir -p $O/$k
  grep -E "bank frozen|bank hash mismatch|panicked|Error|error" $l/verify.log | gzip > $O/$k/verify-bank-lines.log.gz
  tail -3 $l/verify.log > $O/$k/verify-tail.log
done
(cd $H/logs && tar czf $1.tgz $1)
du -sh $O $H/logs/$1.tgz
