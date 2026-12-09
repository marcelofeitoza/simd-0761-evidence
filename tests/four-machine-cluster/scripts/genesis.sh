#!/bin/bash
# On the hub (machine 5): throwaway keys, the genesis of the private cluster, and a copy of both on every machine.
#   genesis.sh <slots per epoch>
# Genesis is made by the UNTOUCHED solana-genesis (U), so the new feature does not exist in it, as on a live cluster.
# Four bootstrap validators with the same stake: A1 (machine 3), AU (4), A2 (5), FP (6). Features that Firedancer 63597192
# does not know or implement are left inactive (deactivate.txt, found in the clients-together test). The two probe
# programs are in genesis: sBPF v0 under loader v2, sBPF v3 under the upgradeable loader (no upgrade authority).
set -eu
EPOCH=$1
RC=~/rc; KG=~/builds/agave/U/bin/solana-keygen; GEN=~/builds/agave/U/bin/solana-genesis; W=$RC/gen
declare -A IP=([A1]=192.0.2.6 [AU]=192.0.2.4 [A2]=192.0.2.3 [FP]=192.0.2.5)
NODES="A1 AU A2 FP"
mkdir -p $RC/keys $W
for n in $NODES N W; do mkdir -p $RC/keys/$n; for k in id vote stake; do [ -f $RC/keys/$n/$k.json ] || $KG new --no-bip39-passphrase -s -o $RC/keys/$n/$k.json >/dev/null; done; done
for k in payer prog-v0 prog-v3; do [ -f $W/$k.json ] || $KG new --no-bip39-passphrase -s -o $W/$k.json >/dev/null; done
cp ~/builds/agave/P/feature-keypair.json $W/feature.json      # the throwaway key whose id is built into P (made by ../agave-on-linux/build.sh)
cp ~/assets/bls12381_x5_params.txt ~/assets/test-vectors.json $W/
echo "$($KG pubkey $W/prog-v0.json) $($KG pubkey $W/prog-v3.json)" > $W/programs.txt
args=()
for n in $NODES; do
  args+=(--bootstrap-validator $($KG pubkey $RC/keys/$n/id.json) $($KG pubkey $RC/keys/$n/vote.json) $($KG pubkey $RC/keys/$n/stake.json))
  args+=(--bootstrap-validator-bls-pubkey $($KG bls-pubkey $RC/keys/$n/id.json))
done
for f in $(grep -v '^#' ~/scripts/deactivate.txt | awk '{print $1}'); do args+=(--deactivate-feature $f); done
rm -rf $RC/genesis; mkdir -p $RC/genesis
$GEN --ledger $RC/genesis/ledger --cluster-type development --hashes-per-tick sleep --slots-per-epoch $EPOCH \
  --faucet-pubkey $($KG pubkey $W/payer.json) --faucet-lamports 1000000000000000 --bootstrap-validator-stake-lamports 1000000000000 \
  --bpf-program $($KG pubkey $W/prog-v0.json) BPFLoader2111111111111111111111111111111111 ~/program/so/probe2-v0.so \
  --upgradeable-program $($KG pubkey $W/prog-v3.json) BPFLoaderUpgradeab1e11111111111111111111111 ~/program/so/probe2-v3.so none \
  "${args[@]}" > $RC/genesis/genesis.out 2>&1 || { cat $RC/genesis/genesis.out; exit 1; }
cat $RC/genesis/genesis.out
for n in $NODES N W; do echo "$n $($KG pubkey $RC/keys/$n/id.json) vote $($KG pubkey $RC/keys/$n/vote.json)"; done > $RC/genesis/identities.txt
echo "feature $($KG pubkey $W/feature.json)" >> $RC/genesis/identities.txt
echo "programs $(cat $W/programs.txt)" >> $RC/genesis/identities.txt
cat $RC/genesis/identities.txt
for n in A1 AU FP; do
  ip=${IP[$n]}
  ssh $ip "rm -rf ~/rc; mkdir -p ~/rc/keys"
  rsync -a $RC/genesis $ip:rc/
  rsync -a $RC/keys/$n $RC/keys/N $RC/keys/W $ip:rc/keys/
done
echo "genesis on all machines"
