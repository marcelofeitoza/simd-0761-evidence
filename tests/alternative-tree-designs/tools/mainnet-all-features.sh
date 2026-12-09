#!/bin/bash
# Every feature id that Agave 4.4.2 knows (the declare_id! lines of ext/spike-vendor/agave-feature-set,
# which is 4.4.2 plus the proposal's placeholder gate), checked against mainnet-beta through the
# public RPC. Writes logs/mainnet-active-features.txt: the ids that are ACTIVE there, with slot.
# The Bank of the harness activates exactly these, so it runs with mainnet's rules of today.
# Usage: tools/mainnet-all-features.sh [rpc-url]
set -eu
RPC=${1:-https://api.mainnet-beta.solana.com}
DIR=$(cd "$(dirname "$0")/.." && pwd)
SRC="$DIR/ext/spike-vendor/agave-feature-set/src/lib.rs"
OUT="$DIR/logs/mainnet-active-features.txt"
ALL=$(grep -o 'declare_id!("[1-9A-HJ-NP-Za-km-z]*")' "$SRC" | sed 's/declare_id!("//; s/")//' | sort -u)
n=$(echo "$ALL" | wc -l | tr -d ' ')
{
  echo "# $(date -u '+%Y-%m-%d %H:%M:%S UTC') rpc $RPC: $n feature ids from $(basename "$(dirname "$(dirname "$SRC")")")"
  active=0
  T=$(mktemp -d)
  echo "$ALL" | split -l 100 - "$T/c-"
  for chunk in "$T"/c-*; do
    ids=$(jq -R . < "$chunk" | jq -s -c .)
    resp=$(curl -s -m 60 "$RPC" -X POST -H 'content-type: application/json' \
      -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"getMultipleAccounts\",\"params\":[$ids,{\"encoding\":\"base64\"}]}")
    echo "$resp" | jq -e .result.value >/dev/null || { echo "# RPC error: $resp"; exit 1; }
    i=0
    while read -r id; do
      data=$(echo "$resp" | jq -r ".result.value[$i].data[0] // empty")
      if [ -n "$data" ]; then
        hex=$(echo "$data" | base64 -d | xxd -p | tr -d '\n')
        if [ "${hex:0:2}" = "01" ]; then
          le=${hex:2:16}; be=""; for k in 14 12 10 8 6 4 2 0; do be="$be${le:$k:2}"; done
          echo "$id $((16#$be))"
        fi
      fi
      i=$((i + 1))
    done < "$chunk"
    rm -f "$chunk"
  done
  rmdir "$T"
} > "$OUT.tmp"
grep -vc '^#' "$OUT.tmp" | xargs -I{} echo "# active on mainnet: {} of $n" >> "$OUT.tmp"
mv "$OUT.tmp" "$OUT"
tail -1 "$OUT"
