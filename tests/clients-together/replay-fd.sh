#!/bin/bash
# Firedancer replays a stopped node's Agave ledger with its own tool, `firedancer-dev backtest`, from genesis: the ledger is
# converted to a shred capture by Firedancer's contrib/blockstore/blockstore2shredcap, with the bank hash Agave froze each
# slot with, and backtest stops at the first slot whose bank hash differs.
#   replay-fd.sh <run dir> <node with the ledger> <build: U P N W C> [events]
set -eu
R=$1; i=$2; b=$3; H=~/clients-together; B=~/shared/firedancer/$b/build/native/gcc/13.3.0/bin/firedancer-dev
[ -f $R/shreds.pcapng.zst ] || $H/blockstore2shredcap --rocksdb $R/n$i/ledger/rocksdb --out $R/shreds.pcapng.zst --zstd > $R/blockstore2shredcap.log 2>&1
d=$R/bt-$b; [ -d $d ] && sudo rm -r $d; mkdir -p $d/snapshots; chmod 700 $d $d/snapshots
ev=""; tel=false
if [ "${4:-}" = events ]; then
  tel=true; ev="http://127.0.0.1:7899"
  setsid $H/target/release/ct-events 7899 $d/events.txt > $d/events.out 2>&1 & echo $! > $d/events.pid; sleep 1
fi
cat > $d/bt.toml <<C
name = "ctbt$b"
user = "$(id -un)"
telemetry = $tel
[snapshots]
    [snapshots.sources]
        servers = []
        [snapshots.sources.gossip]
            allow_any = false
            allow_list = []
[layout]
    affinity = "f64"
    execrp_tile_count = 4
[tiles.replay]
    enable_features = []
[tiles.gui]
    enabled = false
[tiles.rpc]
    enabled = false
[tiles.event]
    url = "$ev"
[runtime]
    max_live_slots = 32
[log]
    path = "$d/backtest.log"
    colorize = "false"
    level_stderr = "NOTICE"
    level_logfile = "INFO"
[paths]
    base = "$d"
    snapshots = "$d/snapshots"
    accounts = "$d/accounts.db"
    genesis = "$R/genesis/genesis.bin"
[hugetlbfs]
    mount_path = "/mnt/.fdct"
    max_page_size = "huge"
[accounts]
    max_accounts = 2000000
    cache_size_gib = 4
[development]
    fixed_fec_sets = false
    [development.genesis]
        validate_genesis_hash = false
    [development.ledger_input]
        path = "$R/shreds.pcapng.zst"
        end_slot = 0
    [development.backtest]
        affinity = "f32"
        root_distance = 2
    [development.event]
        report_runtime_diffs = $tel
    [development.hugetlbfs]
        min_size = false
C
# host-global stages (irq-affinity, kworkers) are skipped, and floating tiles create no cpuset partition
export FD_BACKTEST_SHARED_HOST=1
sudo $B configure init hugetlbfs --config $d/bt.toml > $d/configure.out 2>&1
# the hugetlbfs stage does not raise the page count when the mount exists: keep 14,000 pages (28 GiB) free for the backtest
free=$(awk "/HugePages_Free/{print \$2}" /proc/meminfo); tot=$(awk "/HugePages_Total/{print \$2}" /proc/meminfo)
[ $free -lt 14000 ] && { echo 1 | sudo tee /proc/sys/vm/compact_memory > /dev/null; echo $(( tot - free + 14000 )) | sudo tee /proc/sys/vm/nr_hugepages > /dev/null; }
set +e
sudo FD_BACKTEST_SHARED_HOST=1 taskset -c 32-63 timeout 1800 $B backtest --config $d/bt.toml --no-watch > $d/backtest.out 2>&1
echo "backtest exit $?" | tee -a $d/backtest.out
[ -f $d/events.pid ] && { sleep 2; kill $(cat $d/events.pid); }
sudo rm -f $d/accounts.db
sudo rm -f /mnt/.fdct/.huge/ctbt${b}_* /mnt/.fdct/.gigantic/ctbt${b}_*
grep -E "Backtest playback done|Bank hash mismatch|marked slot|ERR " $d/backtest.log | tail -3 | cut -c1-300
$H/target/release/ct replay $R $d/backtest.log firedancer $b | tail -4
