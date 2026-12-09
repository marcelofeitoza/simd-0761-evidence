#!/bin/bash
# A private cluster of Agave and Firedancer validators on this Linux machine, each on its own address 10.77.0.x of its own dummy
# interface ctN (Firedancer takes its address from its interface), so that every node can use the standard ports. Throwaway keys only, made here.
#   cluster.sh <run dir> genesis "<nodes>" [slots per epoch]   nodes: AU AP AN AW FU FP FN FW FC (client, build), e.g. "AP FP";
#       a lower-case client letter (aP, fU) is an observer: not in genesis, no stake, no vote
#   cluster.sh <run dir> start <i> [build]   start node i (from 0); build overrides the letter of genesis (to start a control)
#   cluster.sh <run dir> stop [i]            stop all nodes of this run, or node i
#   cluster.sh <run dir> net | unnet         make or remove ct0
# Each node has an interface ctN of its own with one address. Agave: ~/shared/agave/<build>/bin. Firedancer: ~/shared/firedancer/<build>/build/native/gcc/13.3.0/bin/firedancer, run as root
# (it drops to this user), only with the configure stages hugetlbfs and sysctl, efficient mode, tiles floating on CPUs 32-63.
set -eu
R=$1; cmd=$2; shift 2
AG=~/shared/agave; FD=~/shared/firedancer; OBJ=build/native/gcc/13.3.0/bin; H=~/clients-together
KG=$AG/U/bin/solana-keygen
ip_of() { echo 10.77.0.$((11 + $1)); }
fdbin() { echo $FD/$1/$OBJ/firedancer; }
mkdir -p $R
case $cmd in
net)
  # one interface per node: Firedancer takes its own address from its interface
  for i in 0 1 2 3 4 5; do
    ip link show ct$i >/dev/null 2>&1 || { sudo ip link add ct$i type dummy; sudo ip link set ct$i up; }
    ip addr show ct$i | grep -q "$(ip_of $i)/" || sudo ip addr add $(ip_of $i)/32 dev ct$i
  done
  ip -br addr | grep "^ct" ;;
unnet) for i in 0 1 2 3 4 5; do sudo ip link del ct$i 2>/dev/null; done; true ;;
genesis)
  nodes=($1); epoch=${2:-256}
  echo "${nodes[*]}" > $R/nodes
  [ -f $R/payer.json ] || $KG new --no-bip39-passphrase -s -o $R/payer.json >/dev/null
  for p in loader1 loader2; do [ -f $R/$p.json ] || $KG new --no-bip39-passphrase -s -o $R/$p.json >/dev/null; done
  args=()
  for i in "${!nodes[@]}"; do
    d=$R/n$i; mkdir -p $d
    [[ ${nodes[$i]:0:1} =~ [af] ]] && { [ -f $d/id.json ] || $KG new --no-bip39-passphrase -s -o $d/id.json >/dev/null; continue; }
    for k in id vote stake; do [ -f $d/$k.json ] || $KG new --no-bip39-passphrase -s -o $d/$k.json >/dev/null; done
    args+=(--bootstrap-validator $($KG pubkey $d/id.json) $($KG pubkey $d/vote.json) $($KG pubkey $d/stake.json))
    args+=(--bootstrap-validator-bls-pubkey $($KG bls-pubkey $d/id.json))
  done
  for f in $(grep -v '^#' $H/deactivate.txt | awk '{print $1}'); do args+=(--deactivate-feature $f); done
  rm -rf $R/genesis
  $AG/U/bin/solana-genesis --ledger $R/genesis --cluster-type development --hashes-per-tick sleep --slots-per-epoch $epoch \
    --faucet-pubkey $($KG pubkey $R/payer.json) --faucet-lamports 1000000000000000 --bootstrap-validator-stake-lamports 1000000000000 \
    --bpf-program $($KG pubkey $R/loader1.json) BPFLoader1111111111111111111111111111111111 $H/repo/simd-poseidon-bls-coverage/clients-together/sbf-loader1/probe2.so \
    --bpf-program $($KG pubkey $R/loader2.json) BPFLoader2111111111111111111111111111111111 $H/repo/simd-poseidon-bls-coverage/clients-together/sbf-v0/probe2.so \
    "${args[@]}" > $R/genesis.out 2>&1 || { cat $R/genesis.out; exit 1; }
  grep -E "Genesis hash|Shred version|Slots per epoch|Cluster type" $R/genesis.out ;;
start)
  i=$1; nodes=($(cat $R/nodes)); kind=${nodes[$i]}; build=${2:-${kind:1:1}}; d=$R/n$i; ip=$(ip_of $i)
  client=${kind:0:1}; staked=1; [[ $client =~ [af] ]] && { staked=0; client=${client^^}; }
  gh=$(grep "Genesis hash" $R/genesis.out | awk '{print $3}'); sv=$(grep "Shred version" $R/genesis.out | awk '{print $3}')
  ent=(); fde=()
  for j in "${!nodes[@]}"; do [ $j != $i ] && { [[ ${nodes[$j]:0:1} =~ [Ff] ]] || [ $j -lt $i ]; } && ent+=(--entrypoint $(ip_of $j):8001); done
  echo "$build" > $d/build
  if [ $client = A ]; then
    vote=(--vote-account $($KG pubkey $d/vote.json 2>/dev/null || true)); [ $staked = 0 ] && vote=(--no-voting)
    mkdir -p $d/ledger $d/home; [ -f $d/ledger/genesis.bin ] || cp -r $R/genesis/. $d/ledger/
    HOME=$d/home RUST_LOG=info,solana_metrics=warn setsid $AG/$build/bin/agave-validator --identity $d/id.json "${vote[@]}" \
      --ledger $d/ledger --bind-address $ip --rpc-bind-address $ip --rpc-port 8899 --gossip-port 8001 --dynamic-port-range 8100-8400 \
      --log $d/agave.log --expected-genesis-hash $gh --expected-shred-version $sv "${ent[@]}" --no-port-check \
      --full-rpc-api --private-rpc --enable-rpc-transaction-history --enable-extended-tx-metadata-storage --allow-private-addr \
      --no-os-network-limits-test --no-os-network-stats-reporting --no-os-memory-stats-reporting --no-os-cpu-stats-reporting \
      --no-os-disk-stats-reporting --no-snapshots --no-xdp --no-genesis-fetch --no-snapshot-fetch \
      </dev/null > $d/agave.out 2>&1 &
    echo $! > $d/pid
  else
    mkdir -p $d/fd/snapshots; [ -f $d/fd/genesis.bin ] || cp $R/genesis/genesis.bin $d/fd/
    # observers: no block production, no RPC, no telemetry (less memory); their bank hashes come from their log
    port=$((7880 + i)); rm -f $d/events.txt; tel=false; events=""; leader=false; vote=""
    if [ $staked = 1 ]; then
      tel=true; events=http://127.0.0.1:$port; leader=true; vote=$d/vote.json
      setsid $H/target/release/ct-events $port $d/events.txt > $d/events.out 2>&1 & echo $! > $d/events.pid
    fi
    sed -e "s#@VOTE@#$vote#g; s#@NAME@#ct$i#g; s#@DIR@#$d#g; s#@IP@#$ip#g; s#@IF@#ct$i#g; s#@GH@#$gh#g; s#@SV@#$sv#g; s#@USER@#$(id -un)#g; s#@TELEMETRY@#$tel#g; s#@EVENTS@#$events#g; s#@LEADER@#$leader#g" $H/fd.toml.in > $d/fd.toml
    B=$(fdbin $build)
    sudo $B configure init hugetlbfs sysctl --config $d/fd.toml > $d/configure.out 2>&1 || { cat $d/configure.out; exit 1; }
    # make sure the pages this node needs are free: the hugetlbfs stage counts one configuration only
    need=$(( $(sudo $B mem --config $d/fd.toml 2>/dev/null | grep "Total Memory Locked" | sed -E "s/.*\(([0-9]+) bytes\).*/\1/") / 2097152 + 64 ))
    tot=$(awk "/HugePages_Total/{print \$2}" /proc/meminfo); free=$(awk "/HugePages_Free/{print \$2}" /proc/meminfo)
    [ $free -lt $need ] && { echo 1 | sudo tee /proc/sys/vm/compact_memory > /dev/null; echo $(( tot - free + need )) | sudo tee /proc/sys/vm/nr_hugepages > /dev/null; }
    echo "node $i needs $need huge pages; total now $(awk "/HugePages_Total/{print \$2}" /proc/meminfo)"
    sudo setsid taskset -c 32-63 $B run --config $d/fd.toml </dev/null > $d/fd.out 2>&1 &
    echo $! > $d/pid
    # the next node may start only when this one holds its memory: hugetlbfs reserves for one configuration at a time
    for _ in $(seq 1 90); do grep -q "loaded local genesis.bin\|ERR " $d/fd.out 2>/dev/null && break; sleep 1; done
    grep "ERR " $d/fd.out && { echo "node $i did not start"; exit 1; }
  fi
  echo "node $i ($kind, build $build) at $ip: started" ;;
stop)
  nodes=($(cat $R/nodes))
  for i in "${!nodes[@]}"; do
    [ $# -gt 0 ] && [ "$1" != $i ] && continue
    d=$R/n$i
    if [[ ${nodes[$i]:0:1} =~ [Aa] ]]; then [ -f $d/pid ] && kill $(cat $d/pid) 2>/dev/null || true
    else sudo pkill -f "[r]un --config $d/fd.toml" 2>/dev/null || true; sleep 3; sudo pkill -9 -f "[r]un --config $d/fd.toml" 2>/dev/null || true; sleep 1; sudo rm -f /mnt/.fdct/.huge/ct${i}_* /mnt/.fdct/.gigantic/ct${i}_*; sudo rm -f $d/fd/accounts.db; [ -f $d/events.pid ] && kill $(cat $d/events.pid) 2>/dev/null || true; fi
  done
  sleep 2; echo stopped ;;
*) echo "unknown command $cmd"; exit 1 ;;
esac
