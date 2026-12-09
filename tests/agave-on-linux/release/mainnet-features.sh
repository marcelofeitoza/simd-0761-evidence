#!/bin/bash
# Which features of Agave v4.5.0-rc.1's list are active on mainnet: reads every feature account from a public mainnet RPC
# (only the feature ids are sent). Writes release/mainnet-features.txt (id|state|module|description for every feature)
# and release/mainnet-inactive.txt (those not active).
set -eu
OUT=~/agave-edge/release; URL=https://api.mainnet-beta.solana.com; R=$OUT/.feature-set.rs
# the untouched source of the release (the clone may hold the patched one while it builds)
git -C ~/agave-edge/src/rel show HEAD:feature-set/src/lib.rs > $R
# module and description of every entry of FEATURE_NAMES, one per line
awk '/pub static FEATURE_NAMES/,/ADD NEW FEATURES HERE/' $R | tr '\n' ' ' | tr -s ' ' \
  | grep -o '( *[a-z0-9_:]*::id(), *"[^"]*",* *)' | sed -E 's/^\( *([a-z0-9_:]*)::id\(\), *"(.*)",* *\)$/\1|\2/' > $OUT/.names
# the id declared in that module; nested modules (a::b::c) are looked up by their last name inside the first
while IFS='|' read -r path desc; do
  first=${path%%::*}; last=${path##*::}
  id=$(awk -v a="pub mod $first {" -v b="pub mod $last {" 'index($0, a) {f=1} f && index($0, b) {g=1} f && g && /declare_id!/ {match($0, /"[^"]+"/); print substr($0, RSTART+1, RLENGTH-2); exit}' $R)
  echo "$id|$path|$desc"
done < $OUT/.names > $OUT/.ids
cut -d'|' -f1 $OUT/.ids | split -l 100 - $OUT/.chunk.
for f in $OUT/.chunk.??; do
  ids=$(jq -R . < $f | jq -s -c .)
  curl -s -m 60 $URL -X POST -H 'Content-Type: application/json' -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"getMultipleAccounts\",\"params\":[$ids,{\"encoding\":\"base64\"}]}" \
    | jq -r '.result.value[] | if . == null then "absent" else (.data[0] | @base64d | explode | if .[0] == 1 then "active" else "pending" end) end' > $f.state
  [ "$(wc -l < $f)" = "$(wc -l < $f.state)" ] || { echo "RPC answer incomplete for $f"; exit 1; }
  cat $f.state
done > $OUT/.states
paste -d'|' <(cut -d'|' -f1 $OUT/.ids) $OUT/.states <(cut -d'|' -f2- $OUT/.ids) > $OUT/mainnet-features.txt
grep -v '|active|' $OUT/mainnet-features.txt > $OUT/mainnet-inactive.txt || true
rm -f $OUT/.chunk.* $OUT/.names $OUT/.ids $OUT/.states $R
echo "features in v4.5.0-rc.1: $(wc -l < $OUT/mainnet-features.txt); active on mainnet: $(grep -c '|active|' $OUT/mainnet-features.txt); not active: $(wc -l < $OUT/mainnet-inactive.txt)"
echo "queried at $(date -u +%FT%TZ) from $URL"
