#!/bin/bash
# Which of the features in features.txt are active on mainnet-beta right now.
# Reads each feature account through the public RPC (getMultipleAccounts). A feature account holds
# bincode Option<u64>: byte 0 = 1 and then the activation slot (little-endian) when it is active.
# A missing account means nobody has even proposed the feature on this cluster.
# Usage: tools/mainnet-features.sh [rpc-url]  > logs/mainnet-features.log
set -eu
RPC=${1:-https://api.mainnet-beta.solana.com}
DIR=$(cd "$(dirname "$0")" && pwd)
ids=$(awk '{print $1}' "$DIR/features.txt" | jq -R . | jq -s -c .)
body="{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"getMultipleAccounts\",\"params\":[$ids,{\"encoding\":\"base64\"}]}"
ver=$(curl -s -m 30 "$RPC" -X POST -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getVersion"}')
epoch=$(curl -s -m 30 "$RPC" -X POST -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getEpochInfo"}')
resp=$(curl -s -m 30 "$RPC" -X POST -H 'content-type: application/json' -d "$body")
echo "# $(date -u '+%Y-%m-%d %H:%M:%S UTC') rpc $RPC"
echo "# version $(echo "$ver" | jq -c .result)"
echo "# epoch   $(echo "$epoch" | jq -c '.result | {epoch, absoluteSlot}')"
echo "# context slot $(echo "$resp" | jq .result.context.slot)"
i=0
while read -r id name; do
  acc=$(echo "$resp" | jq -c ".result.value[$i]")
  if [ "$acc" = "null" ]; then
    state="no account (not proposed)"
  else
    owner=$(echo "$acc" | jq -r .owner)
    hex=$(echo "$acc" | jq -r '.data[0]' | base64 -d | xxd -p | tr -d '\n')
    if [ "${hex:0:2}" = "01" ]; then
      le=${hex:2:16}; be=""; for k in 14 12 10 8 6 4 2 0; do be="$be${le:$k:2}"; done
      state="ACTIVE since slot $((16#$be)) (owner $owner)"
    else
      state="pending: account exists, not yet active (owner $owner, data $hex)"
    fi
  fi
  printf '%-46s %-50s %s\n' "$id" "$name" "$state"
  i=$((i + 1))
done < "$DIR/features.txt"
