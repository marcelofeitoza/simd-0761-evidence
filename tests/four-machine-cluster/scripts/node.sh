#!/bin/bash
# One validator process on this machine. Layout: ~/rc/genesis (the genesis ledger and genesis.out), ~/rc/keys/<node>/
# (id, vote, stake: throwaway keys made by genesis.sh), ~/rc/nodes/<name>/ (ledger, logs). Builds in ~/builds.
#   node.sh agave <name> <key> <build U|P|N|W> <ip> <port base> vote|novote fetch|nofetch [entrypoint ip:port ...]
#       port base 8000: gossip 8001, RPC 8899, dynamic 8100-8400; port base 9000: gossip 9001, RPC 9899, dynamic 9100-9400
#   node.sh fd <name> <key> <build U|P|N|W|C> <ip> [entrypoint ip:port ...]
#   node.sh stop <name> [KILL]
set -eu
RC=~/rc; B=~/builds
cmd=$1; name=$2; d=$RC/nodes/$name; mkdir -p $d
gh=$(awk '/^Genesis hash/{print $3}' $RC/genesis/genesis.out); sv=$(awk '/^Shred version/{print $3}' $RC/genesis/genesis.out)
stamp() { date -u +%FT%T.%3NZ; }
case $cmd in
agave)
  key=$3; build=$4; ip=$5; base=$6; vote=$7; fetch=$8; shift 8
  K=$RC/keys/$key; ent=(); for e in "$@"; do ent+=(--entrypoint $e); done
  [ -f $d/ledger/genesis.bin ] || { mkdir -p $d/ledger; cp -r $RC/genesis/ledger/. $d/ledger/; }
  mkdir -p $d/home
  va=(--no-voting); [ $vote = vote ] && va=(--vote-account $(~/builds/agave/U/bin/solana-keygen pubkey $K/vote.json))
  fa=(--no-snapshot-fetch); [ $fetch = fetch ] && fa=()
  [ -f $d/agave.log ] && mv $d/agave.log $d/agave.log.$(date +%s)   # one file per start
  echo "$(stamp) start agave $build key $key ip $ip base $base $vote $fetch $* ${EXTRA:-}" >> $d/events.log
  echo $build > $d/build
  HOME=$d/home RUST_LOG=info setsid $B/agave/$build/bin/agave-validator --identity $K/id.json "${va[@]}" \
    --ledger $d/ledger --bind-address $ip --rpc-bind-address $ip --rpc-port $((base + 899)) --gossip-port $((base + 1)) \
    --dynamic-port-range $((base + 100))-$((base + 400)) --log $d/agave.log --expected-genesis-hash $gh --expected-shred-version $sv \
    "${ent[@]}" --no-port-check --full-rpc-api --enable-rpc-transaction-history --enable-extended-tx-metadata-storage \
    --allow-private-addr --no-os-network-limits-test --no-os-network-stats-reporting --no-os-memory-stats-reporting \
    --no-os-cpu-stats-reporting --no-os-disk-stats-reporting --no-xdp --no-genesis-fetch "${fa[@]}" \
    --full-snapshot-interval-slots 1000 --maximum-full-snapshots-to-retain 500 --maximum-incremental-snapshots-to-retain 500 ${EXTRA:-} \
    </dev/null >> $d/agave.out 2>&1 &
  echo $! > $d/pid; echo "$name: agave $build pid $(cat $d/pid) at $ip:$((base + 899))" ;;
fd)
  key=$3; build=$4; ip=$5; shift 5
  K=$RC/keys/$key; ents=""; snaps=""; for e in "$@"; do ents="$ents\"$e\", "; snaps="$snaps\"http://${e%:*}:8899\", "; done
  mkdir -p $d/fd/snapshots; [ -f $d/fd/genesis.bin ] || cp $RC/genesis/ledger/genesis.bin $d/fd/
  sed -e "s#@NAME@#rc-$name#g; s#@DIR@#$d#g; s#@KEYS@#$K#g; s#@IP@#$ip#g; s#@GH@#$gh#g; s#@SV@#$sv#g; s#@USER@#$(id -un)#g; s#@ENTRYPOINTS@#${ents%, }#g; s#@SNAPSERVERS@#${snaps%, }#g; s#@INCREMENTAL@#${INCREMENTAL:-false}#g" ~/scripts/fd.toml.in > $d/fd.toml
  F=$B/firedancer/$build/firedancer
  [ -f $d/fd.log ] && sudo mv $d/fd.log $d/fd.log.$(date +%s)
  echo "$(stamp) start fd $build key $key ip $ip entrypoints $*" >> $d/events.log
  echo $build > $d/build
  # workspaces a stopped run of this node left in its own mount hold huge pages
  sudo find /mnt/.fdrc -maxdepth 2 -name "rc-${name}_*.wksp" -print -delete >> $d/configure.out 2>&1 || true
  sudo $F configure init hugetlbfs sysctl --config $d/fd.toml >> $d/configure.out 2>&1 || { tail -20 $d/configure.out; exit 1; }
  sudo setsid $F run --config $d/fd.toml </dev/null >> $d/fd.out 2>&1 &
  echo $! > $d/pid; echo "$name: firedancer $build pid $(cat $d/pid) at $ip" ;;
stop)
  sig=${3:-TERM}
  echo "$(stamp) stop $sig" >> $d/events.log
  if [ -f $d/fd.toml ]; then sudo pkill -$sig -f "[f]iredancer run --config $d/fd.toml" || true
  else [ -f $d/pid ] && kill -$sig $(cat $d/pid) 2>/dev/null || true; fi
  for _ in $(seq 1 60); do pgrep -f "$d/(ledger|fd.toml)" >/dev/null || break; sleep 1; done
  pgrep -af "$d/(ledger|fd.toml)" | head -3 || true; echo "$name: stopped ($sig)" ;;
*) echo "unknown command $cmd"; exit 1 ;;
esac
