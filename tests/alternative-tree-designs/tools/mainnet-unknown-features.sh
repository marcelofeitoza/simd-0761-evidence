#!/bin/bash
# A check that CAN fail: is every feature active on mainnet-beta known to Agave 4.4.2 (the Bank of the
# harness)? tools/mainnet-all-features.sh only asks mainnet about the ids 4.4.2 declares, so it cannot
# see a feature that mainnet has active and 4.4.2 does not know. This script takes the feature lists of
# newer Agave sources (the v4.5.0-rc.1 tag, which is the test validator's release, and master), asks
# mainnet about every id of the union, and lists the active ones that 4.4.2 does not declare.
# Control: with CONTROL_DROP=<id> that id is removed from the 4.4.2 list first; the script must then
# report it as unknown (a check that sees nothing when something is missing would be worthless).
# Usage: tools/mainnet-unknown-features.sh [rpc-url]   (writes to stdout; reads only public data)
set -eu
RPC=${1:-https://api.mainnet-beta.solana.com}
DIR=$(cd "$(dirname "$0")/.." && pwd)
T=$(mktemp -d)
trap 'rm -f "$T"/*; rmdir "$T"' EXIT
# id name, from a feature-set lib.rs: the module name above each declare_id!
ids_of() { awk '/pub mod [A-Za-z0-9_]+ *\{/ { n = $3; sub(/\{.*/, "", n) } /declare_id!\("/ { s = $0; sub(/.*declare_id!\("/, "", s); sub(/"\).*/, "", s); print s, n }' "$1" | sort -u; }
ids_of "$DIR/ext/spike-vendor/agave-feature-set/src/lib.rs" > "$T/v442"
if [ -n "${CONTROL_DROP:-}" ]; then
  grep -v "^$CONTROL_DROP " "$T/v442" > "$T/v442.x" || true
  mv "$T/v442.x" "$T/v442"
  echo "# CONTROL: $CONTROL_DROP removed from the 4.4.2 list on purpose"
fi
for src in v4.5.0-rc.1 master; do
  curl -s -f -m 60 "https://raw.githubusercontent.com/anza-xyz/agave/$src/feature-set/src/lib.rs" > "$T/$src.rs"
  ids_of "$T/$src.rs" > "$T/$src"
done
echo "# $(date -u '+%Y-%m-%d %H:%M:%S UTC') rpc $RPC"
echo "# feature ids declared: 4.4.2 (ext/spike-vendor, with the proposal's placeholder gate) $(wc -l < "$T/v442" | tr -d ' '), agave v4.5.0-rc.1 $(wc -l < "$T/v4.5.0-rc.1" | tr -d ' '), agave master $(wc -l < "$T/master" | tr -d ' ')"
cat "$T/v442" "$T/v4.5.0-rc.1" "$T/master" | awk '{print $1}' | sort -u > "$T/all"
echo "# union: $(wc -l < "$T/all" | tr -d ' ') ids"
split -l 100 "$T/all" "$T/c-"
: > "$T/active"
for chunk in "$T"/c-*; do
  q=$(jq -R . < "$chunk" | jq -s -c .)
  resp=$(curl -s -m 60 "$RPC" -X POST -H 'content-type: application/json' \
    -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"getMultipleAccounts\",\"params\":[$q,{\"encoding\":\"base64\"}]}")
  echo "$resp" | jq -e .result.value >/dev/null || { echo "# RPC error: $resp"; exit 1; }
  i=0
  while read -r id; do
    data=$(echo "$resp" | jq -r ".result.value[$i].data[0] // empty")
    if [ -n "$data" ] && [ "$(echo "$data" | base64 -d | xxd -p | head -c 2)" = "01" ]; then echo "$id" >> "$T/active"; fi
    i=$((i + 1))
  done < "$chunk"
done
sort -u "$T/active" -o "$T/active"
echo "# active on mainnet among the union: $(wc -l < "$T/active" | tr -d ' ')"
for src in v442 v4.5.0-rc.1 master; do
  n=$(awk '{print $1}' "$T/$src" | sort -u | comm -12 - "$T/active" | wc -l | tr -d ' ')
  echo "# active on mainnet and declared by $src: $n"
done
awk '{print $1}' "$T/v442" | sort -u > "$T/v442.ids"
comm -23 "$T/active" "$T/v442.ids" > "$T/unknown"
cat "$T/v4.5.0-rc.1" "$T/master" | sort -u > "$T/names"
u=$(wc -l < "$T/unknown" | tr -d ' ')
while read -r id; do echo "UNKNOWN-TO-4.4.2 $id $(awk -v i="$id" '$1 == i {print $2; exit}' "$T/names")"; done < "$T/unknown"
awk '{print $1}' "$T/v4.5.0-rc.1" | sort -u > "$T/v45.ids"
echo "RESULT mainnet-active features unknown to Agave 4.4.2: $u | active on mainnet but not declared by v4.5.0-rc.1: $(comm -23 "$T/active" "$T/v45.ids" | wc -l | tr -d ' ') | $([ "$u" = 0 ] && echo 'PASS: the Bank can activate every feature mainnet has active' || echo 'FAIL: the Bank lacks these mainnet features')"
# the list the validator check uses: every id v4.5.0-rc.1 declares that is active on mainnet
comm -12 "$T/v45.ids" "$T/active" > "$DIR/logs/mainnet-active-features-v4.5.0-rc.1.txt"
# and the ids v4.5.0-rc.1 declares that are NOT active on mainnet (they must be inactive on the validator too)
comm -23 "$T/v45.ids" "$T/active" > "$DIR/logs/mainnet-inactive-features-v4.5.0-rc.1.txt"
echo "# wrote logs/mainnet-active-features-v4.5.0-rc.1.txt ($(wc -l < "$DIR/logs/mainnet-active-features-v4.5.0-rc.1.txt" | tr -d ' ') ids) and logs/mainnet-inactive-features-v4.5.0-rc.1.txt ($(wc -l < "$DIR/logs/mainnet-inactive-features-v4.5.0-rc.1.txt" | tr -d ' ') ids)"
