#!/bin/bash
# On the hub, at the end: everything the README cites into ~/rc/out, then ~/rc/out.tgz for the Mac.
#   collect.sh <B>
# Raw logs stay on the machines' disks; here: each node's log without the metrics datapoints (they are summarised in
# replay.txt), compressed, plus the extracts, the checker's output, the windows, the events, the watcher's CSVs.
set -u
B=$1
declare -A IP=([A1]=192.0.2.6 [AU]=192.0.2.4 [A2]=192.0.2.3 [FP]=192.0.2.5)
O=~/rc/out; rm -rf $O; mkdir -p $O/nodes $O/run
bash ~/scripts/merge.sh $B > $O/merge.out 2>&1
cp ~/rc/all/bank-hashes.csv ~/rc/all/agreement.txt ~/rc/all/blocks.csv ~/rc/all/blocks-named.csv $O/
cp -r ~/rc/all $O/extract; rm -f $O/extract/*.csv
for m in A1 AU A2 FP; do
  ssh ${IP[$m]} 'for d in ~/rc/nodes/*; do n=$(basename $d); mkdir -p ~/rc/pack/$n; cp $d/events.log $d/build ~/rc/pack/$n/ 2>/dev/null; [ -f $d/fd.toml ] && cp $d/fd.toml $d/fd.out ~/rc/pack/$n/;
    for f in $(ls $d/agave.log* 2>/dev/null); do grep -a -v "datapoint: " $f | gzip > ~/rc/pack/$n/$(basename $f).nodatapoints.gz; done
    [ -f $d/agave.out ] && cp $d/agave.out ~/rc/pack/$n/
    for f in $(ls $d/fd.log* 2>/dev/null); do sudo cat $f | gzip > ~/rc/pack/$n/$(basename $f).gz; done
    ls $d/ledger 2>/dev/null | grep -E "snapshot-.*tar" > ~/rc/pack/$n/snapshot-archives.txt; ls -d $d/aside-* 2>/dev/null | while read a; do cp $a/archives-before-restart.txt ~/rc/pack/$n/$(basename $a)-archives.txt; ls $a >> ~/rc/pack/$n/$(basename $a)-archives.txt; done; done'
  rsync -a ${IP[$m]}:rc/pack/ $O/nodes/
done
cp ~/rc/events.log ~/rc/windows.log ~/rc/exclude.txt ~/rc/sha256-speed.txt ~/rc/genesis/genesis.out ~/rc/genesis/identities.txt $O/run/ 2>/dev/null
cp ~/rc/gen/activation.txt ~/rc/gen/cu-*.txt ~/rc/gen/programs.txt ~/rc/gen.err ~/rc/watch.err $O/run/ 2>/dev/null
cp -r ~/rc/gen/check $O/check
gzip -c ~/rc/gen/watch-slots.csv > $O/run/watch-slots.csv.gz; gzip -c ~/rc/gen/watch-votes.csv > $O/run/watch-votes.csv.gz
cat ~/rc/gen/sent/*.log | gzip > $O/run/sent.log.gz
cp ~/scripts/deactivate.txt $O/run/
(cd ~/rc && tar czf out.tgz out) && du -sh ~/rc/out.tgz
