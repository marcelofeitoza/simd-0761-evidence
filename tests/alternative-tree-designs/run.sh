#!/bin/bash
# Driver of this test. Runs on Linux x86-64 (test machine 1), from this folder.
#   ./run.sh build       generate the keys the program embeds, build the program (sBPF v3, the default of
#                        cargo-build-sbf 4.5.0) and the harness
#   ./run.sh run         the Bank run                         -> logs/run.log, and $WORK/plan/plan.tsv
#   ./run.sh count       prover cost and hash constraint counts -> logs/count-*.log
#   ./run.sh sim         concurrency model                    -> logs/sim.log
#   ./run.sh validator   every TODAY transaction of the Bank run again, on a real Agave 4.5.0-rc.1 test
#                        validator with mainnet's feature set -> logs/validator.log
# Needs: Rust 1.98.1 (rustup), cargo-build-sbf 4.5.0 in $TOOLS/bin (cargo install cargo-build-sbf --version 4.5.0 --root $TOOLS), the Agave
# 4.5.0-rc.1 release in $AGAVE (for `validator`), jq, curl. logs/mainnet-active-features.txt comes from
# tools/mainnet-all-features.sh, logs/mainnet-*-features-v4.5.0-rc.1.txt from tools/mainnet-unknown-features.sh.
# At most 24 build threads and 16 proving threads.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
WORK=${WORK:-$HOME/in-program-tricks}
TOOLS=${TOOLS:-$WORK/tools}
AGAVE=${AGAVE:-$WORK/dl/solana-release}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$WORK/target}
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-24}
export RAYON_NUM_THREADS=${RAYON_NUM_THREADS:-16}
export TRICKS_ROOT=$HERE
source "$HOME/.cargo/env"
cd "$HERE"
mkdir -p logs sbf-out artifacts
H="cargo +1.98.1 run --release --manifest-path ws/Cargo.toml --bin"
PLAN="$WORK/plan/plan.tsv"

case "${1:-}" in
build)
  $H gen 2>&1 | tee logs/gen.log
  # cargo-build-sbf links its platform tools as a rustup toolchain. The rustup and cargo folders of
  # machine 1 are shared with other tests, so the build gets a HOME, RUSTUP_HOME and CARGO_HOME of its
  # own. The private rustup home knows only a link to the host toolchain and the platform tools.
  SBF_HOME="$WORK/home"; SBF_RUSTUP="$WORK/rustup-sbf"; SBF_CARGO="$WORK/cargo-sbf"
  HOST_TC="$HOME/.rustup/toolchains/1.98.1-x86_64-unknown-linux-gnu"
  mkdir -p "$SBF_HOME" "$SBF_RUSTUP" "$SBF_CARGO"
  { echo "# $(date -u '+%F %T UTC') shared rustup toolchains BEFORE the build:"; rustup toolchain list -v; ls -l "$HOME/.rustup/toolchains/"; } > logs/build-sbf.log
  RUSTUP_HOME="$SBF_RUSTUP" CARGO_HOME="$SBF_CARGO" rustup toolchain link host-1.98.1 "$HOST_TC" >> logs/build-sbf.log 2>&1
  RUSTUP_HOME="$SBF_RUSTUP" CARGO_HOME="$SBF_CARGO" rustup default host-1.98.1 >> logs/build-sbf.log 2>&1
  HOME="$SBF_HOME" RUSTUP_HOME="$SBF_RUSTUP" CARGO_HOME="$SBF_CARGO" \
    "$TOOLS/bin/cargo-build-sbf" --manifest-path program/Cargo.toml --sbf-out-dir sbf-out 2>&1 | tail -8 | tee -a logs/build-sbf.log
  { echo "# shared rustup toolchains AFTER the build (must be unchanged):"; rustup toolchain list -v; ls -l "$HOME/.rustup/toolchains/";
    echo "# the build's private rustup home:"; RUSTUP_HOME="$SBF_RUSTUP" rustup toolchain list -v; } >> logs/build-sbf.log 2>&1
  echo "# ELF e_flags (sBPF version): $(od -An -t u4 -j 48 -N 4 sbf-out/forest_program.so | tr -d ' ')" | tee -a logs/build-sbf.log
  sha256sum sbf-out/forest_program.so artifacts/* | tee -a logs/build-sbf.log
  cargo +1.98.1 build --release --manifest-path ws/Cargo.toml --bins 2>&1 | tail -3
  ;;
run)
  mkdir -p "$(dirname "$PLAN")"
  PLAN="$PLAN" $H run 2>&1 | tee logs/run.log
  ;;
count)
  RAYON_NUM_THREADS=1 $H count circuits 7 2>&1 | tee logs/count-prover-1thread.log
  RAYON_NUM_THREADS=8 $H count circuits 7 2>&1 | tee logs/count-prover-8threads.log
  $H count hashes 2>&1 | tee logs/count-hashes.log
  ;;
sim) $H sim 2>&1 | tee logs/sim.log ;;
validator)
  exec > >(tee logs/validator.log) 2>&1
  RPC=http://127.0.0.1:38899
  V="$WORK/validator"
  E="$CARGO_TARGET_DIR/release/emit"
  [ -s "$PLAN" ] || { echo "no $PLAN: run ./run.sh run first"; exit 1; }
  cargo +1.98.1 build --release --manifest-path ws/Cargo.toml --bin emit 2>&1 | tail -1
  mkdir -p "$V"
  rm -rf "$V/ledger"
  "$AGAVE/bin/solana-test-validator" --version
  "$AGAVE/bin/solana-test-validator" --ledger "$V/ledger" --rpc-port 38899 --faucet-port 39900 --gossip-port 38001 \
    --dynamic-port-range 38010-38100 --clone-feature-set --url https://api.mainnet-beta.solana.com --quiet > "$V/validator.out" 2>&1 &
  VPID=$!
  trap 'kill $VPID 2>/dev/null || true' EXIT
  for _ in $(seq 1 120); do curl -s $RPC -X POST -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getHealth"}' | grep -q ok && break; sleep 1; done
  rpc() { curl -s $RPC -X POST -H 'content-type: application/json' -d "$1"; }
  echo "VAL version $(rpc '{"jsonrpc":"2.0","id":1,"method":"getVersion"}' | jq -c .result)"
  # The local feature set must equal mainnet's for every feature v4.5.0-rc.1 declares, both ways:
  # every id active on mainnet is active here, and no id inactive on mainnet is active here.
  count_active() {
    local ids n total=0 arr k
    ids=$(grep -v '^#' "$1" | awk '{print $1}')
    n=$(echo "$ids" | grep -c .)
    for s in $(seq 1 100 "$n"); do
      arr=$(echo "$ids" | sed -n "${s},$((s + 99))p" | jq -R . | jq -s -c .)
      k=$(rpc "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"getMultipleAccounts\",\"params\":[$arr,{\"encoding\":\"base64\"}]}" | jq '[.result.value[] | select(. != null) | select((.data[0] | @base64d | explode[0]) == 1)] | length')
      total=$((total + k))
    done
    echo "$total"
  }
  FA=logs/mainnet-active-features-v4.5.0-rc.1.txt; FI=logs/mainnet-inactive-features-v4.5.0-rc.1.txt
  na=$(grep -vc '^#' $FA); ni=$(grep -vc '^#' $FI); a=$(count_active $FA); i=$(count_active $FI)
  echo "VAL features declared by v4.5.0-rc.1: active on mainnet $na, active here $a | not active on mainnet $ni, active here $i | same feature set: $([ "$a" = "$na" ] && [ "$i" = 0 ] && echo yes || echo NO)"
  for f in b1sgUiJ3qu7hYm3tNDyyqZNQd6gLGJmJppnLNa93PCQ EqxSSjYTcCk14ue5Q7pZKkgPAxePHJz23kJazY4nqeRU; do
    echo "VAL feature $f on the local validator: $(rpc "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"getAccountInfo\",\"params\":[\"$f\",{\"encoding\":\"base64\"}]}" | jq -c '.result.value | if . == null then "absent" else .data[0] end')"
  done
  K="$V/keys"
  "$E" keys "$K" | tee "$V/keys.txt"
  PAYER=$(awk '/^PAYER/{print $2}' "$V/keys.txt")
  S="$AGAVE/bin/solana --url $RPC --keypair $K/payer.json"
  $S airdrop 100 "$PAYER" >/dev/null
  $S program deploy --program-id "$K/program.json" sbf-out/forest_program.so 2>&1 | tail -2
  echo "VAL plan $(head -1 "$PLAN") | program here sha256 $(sha256sum sbf-out/forest_program.so | cut -c1-64)"
  N=$(grep -c '^tx' "$PLAN")
  pass=0; fail=0
  # sign 20 at a time with a fresh blockhash, send in order, wait for each
  for start in $(seq 0 20 $((N - 1))); do
    BH=$(rpc '{"jsonrpc":"2.0","id":1,"method":"getLatestBlockhash","params":[{"commitment":"confirmed"}]}' | jq -r .result.value.blockhash)
    "$E" sign "$PLAN" "$BH" "$start" 20 > "$V/batch.tsv"
    while IFS=$'\t' read -r id b64 bank_cu bank_ok limit sig bank_err; do
      rpc "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"sendTransaction\",\"params\":[\"$b64\",{\"encoding\":\"base64\",\"skipPreflight\":true}]}" >/dev/null
      for _ in $(seq 1 60); do
        st=$(rpc "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"getSignatureStatuses\",\"params\":[[\"$sig\"]]}" | jq -c '.result.value[0]')
        echo "$st" | grep -q '"confirmationStatus":"\(confirmed\|finalized\)"' && break
        sleep 0.5
      done
      tx=$(rpc "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"getTransaction\",\"params\":[\"$sig\",{\"encoding\":\"json\",\"commitment\":\"confirmed\",\"maxSupportedTransactionVersion\":0}]}")
      # a transaction the validator never executed (for example an expired blockhash) has no result
      if [ "$(echo "$tx" | jq -c .result)" = "null" ]; then
        ok=none; cu=none; verr=none
      else
        cu=$(echo "$tx" | jq .result.meta.computeUnitsConsumed)
        verr=$(echo "$tx" | jq -r '.result.meta.err | if . == null then "ok" elif type == "object" and has("InstructionError") then (.InstructionError[1] | if type == "object" then (to_entries[0] | "\(.key)(\(.value))") else tostring end) else tostring end')
        ok=$([ "$verr" = ok ] && echo 1 || echo 0)
      fi
      same=$([ "$ok" = "$bank_ok" ] && [ "$cu" = "$bank_cu" ] && [ "$verr" = "$bank_err" ] && echo yes || echo NO)
      [ "$same" = yes ] && pass=$((pass + 1)) || fail=$((fail + 1))
      logline=$(echo "$tx" | jq -r '[.result.meta.logMessages[]? | select(test("failed|Invalid|exceeded"))] | join(" / ")')
      echo "VAL $id | limit $limit | validator: ok $ok CU $cu err $verr | Bank: ok $bank_ok CU $bank_cu err $bank_err | same: $same | $logline"
    done < "$V/batch.tsv"
  done
  grep '^acct' "$PLAN" > "$V/accts.tsv"
  while IFS=$'\t' read -r _ acct want; do
    got=$(rpc "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"getAccountInfo\",\"params\":[\"$acct\",{\"encoding\":\"base64\",\"commitment\":\"confirmed\"}]}" | jq -r .result.value.data[0] | base64 -d | xxd -p | tr -d "\n")
    if [ "$got" = "$want" ]; then echo "VAL account $acct on the validator == Bank (${#got} hex digits): yes"; pass=$((pass + 1)); else echo "VAL account $acct differs: NO"; fail=$((fail + 1)); fi
  done < "$V/accts.tsv"
  echo "VAL transactions ($N) and accounts ($(wc -l < "$V/accts.tsv")) with the same outcome, error, CU and bytes on validator and Bank: $pass, different: $fail"
  ;;
*) sed -n 2,14p "$0" ;;
esac
