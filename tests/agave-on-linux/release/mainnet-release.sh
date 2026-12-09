#!/bin/bash
# Which release mainnet runs: the stake of every vote account (getVoteAccounts, current and delinquent), joined by node
# identity with the version each node announces in gossip (getClusterNodes), summed per version.
# Public RPC only; nothing but the two method names is sent. Run from this folder (Mac or machine 1; needs curl and jq).
# Writes mainnet-vote-accounts.json and mainnet-cluster-nodes.json (the raw answers) and mainnet-release.txt (the table).
set -eu
cd "$(dirname "$0")"
URL=${URL:-https://api.mainnet-beta.solana.com}
q() { curl -s -m 120 "$URL" -X POST -H 'Content-Type: application/json' -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\"}"; }
q getVoteAccounts > mainnet-vote-accounts.json
q getClusterNodes > mainnet-cluster-nodes.json
jq -e '.result.current | length > 0' mainnet-vote-accounts.json >/dev/null
jq -e '.result | length > 0' mainnet-cluster-nodes.json >/dev/null
{
  echo "queried at $(date -u +%FT%TZ) from $URL"
  echo "vote accounts: $(jq '.result.current | length' mainnet-vote-accounts.json) current, $(jq '.result.delinquent | length' mainnet-vote-accounts.json) delinquent; nodes in gossip: $(jq '.result | length' mainnet-cluster-nodes.json)"
  echo
  echo "version | percent of all vote-account stake | percent of current (not delinquent) stake | vote accounts"
  jq -r --slurpfile n mainnet-cluster-nodes.json '
    ($n[0].result | map({key: .pubkey, value: (.version // "not in gossip")}) | from_entries) as $ver
    | [(.result.current[] | {v: ($ver[.nodePubkey] // "not in gossip"), s: .activatedStake, cur: 1}),
       (.result.delinquent[] | {v: ($ver[.nodePubkey] // "not in gossip"), s: .activatedStake, cur: 0})] as $all
    | ($all | map(.s) | add) as $tot
    | ($all | map(select(.cur == 1) | .s) | add) as $curtot
    | $all | group_by(.v)
    | map({v: .[0].v, s: (map(.s) | add), c: (map(select(.cur == 1) | .s) | add // 0), k: length})
    | sort_by(-.s)[]
    | "\(.v) | \((.s * 10000 / $tot | round) / 100) | \((.c * 10000 / $curtot | round) / 100) | \(.k)"
  ' mainnet-vote-accounts.json
  echo
  echo "version and client (clientId of getClusterNodes) | percent of all vote-account stake"
  jq -r --slurpfile n mainnet-cluster-nodes.json '
    ($n[0].result | map({key: .pubkey, value: "\(.version // "not in gossip") \(.clientId // "-")"}) | from_entries) as $vc
    | [(.result.current[], .result.delinquent[]) | {v: ($vc[.nodePubkey] // "not in gossip"), s: .activatedStake}] as $all
    | ($all | map(.s) | add) as $tot
    | $all | group_by(.v) | map({v: .[0].v, s: (map(.s) | add)}) | sort_by(-.s)[] | select(.s * 1000 >= $tot)
    | "\(.v) | \((.s * 10000 / $tot | round) / 100)"
  ' mainnet-vote-accounts.json
} > mainnet-release.txt
cat mainnet-release.txt
