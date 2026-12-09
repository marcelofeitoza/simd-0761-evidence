#!/bin/bash
# On machine 1 (Linux x86-64). Runs the SIMD-0529 program in untouched Agave 5426d0ee
# (~/shared/agave/U, read only) with `agave-ledger-tool program run`, in the interpreter and the JIT.
# Two genesis ledgers: all features active (development cluster), and the same with the
# SIMD-0529 feature deactivated (control: the program must not run).
# Keys are throwaway, made here. Usage: run-agave.sh <tag> <program.so> <workspace.bin> <expected.txt>
# Writes logs/agave-<tag>.log (the tool's JSON output, one run per block) and a summary line per run.
set -u
TAG=$1; SO=$2; WSB=$3; EXP=$4
H=~/in-program-new-tools; AG=~/shared/agave/U/bin; KG=$AG/solana-keygen; R=$H/agave-run
mkdir -p $R $H/logs
for k in id vote stake payer program ws; do [ -f $R/$k.json ] || $KG new --no-bip39-passphrase --silent -o $R/$k.json; done
genesis() { # dir, extra args
  [ -f $1/genesis.bin ] && return
  $AG/solana-genesis --ledger $1 --cluster-type development --hashes-per-tick sleep \
    --faucet-pubkey $($KG pubkey $R/payer.json) --faucet-lamports 1000000000000 \
    --bootstrap-validator $($KG pubkey $R/id.json) $($KG pubkey $R/vote.json) $($KG pubkey $R/stake.json) \
    --bootstrap-validator-bls-pubkey $($KG bls-pubkey $R/id.json) "${@:2}" > $1.genesis.out 2>&1 || { cat $1.genesis.out; exit 1; }
}
genesis $R/ledger-on
genesis $R/ledger-off --deactivate-feature expHkkpN92z71GU7EwB7AXCy8Mz4kzDJFpGY1dZV9A7
PID=$($KG pubkey $R/program.json); WSK=$($KG pubkey $R/ws.json)
DATA=$(od -An -tu1 -v $WSB | tr -s ' \n' ',' | sed 's/^,//; s/,$//')
bytes() { echo "$1" | fold -w2 | while read b; do printf '%d,' 0x$b; done; }
LE1=0100000000000000000000000000000000000000000000000000000000000000
LE2=0200000000000000000000000000000000000000000000000000000000000000
input() { # file, n byte, expected hex
  echo "{\"program_id\":\"$PID\",\"accounts\":[{\"key\":\"$WSK\",\"owner\":\"$PID\",\"is_signer\":false,\"is_writable\":true,\"lamports\":1000000000,\"data\":[$DATA]}],\"instruction_data\":[$2,$(bytes $LE1)$(bytes $LE2)$(bytes $3 | sed 's/,$//')]}" > $1
}
exp() { awk -v n=$1 '$1==n{print $2}' $EXP; }
ZERO=0000000000000000000000000000000000000000000000000000000000000000
LOG=$H/logs/agave-$TAG.log
: > $LOG
run() { # label, ledger, mode, n byte, expected
  input $R/in.json $4 $5
  echo "=== $1 ledger=$(basename $2) mode=$3 n=$4" >> $LOG
  $AG/agave-ledger-tool program run --ledger $2 --mode $3 --input $R/in.json --output json $SO >> $LOG 2>> $R/ledger-tool.err
  echo "" >> $LOG
}
for mode in interpreter jit; do
  run base $R/ledger-on $mode 0 $ZERO
  run one $R/ledger-on $mode 1 $(exp 1)
  run two $R/ledger-on $mode 2 $(exp 2)
  run chain33 $R/ledger-on $mode 33 $(exp 33)
done
run logged $R/ledger-on interpreter 129 $(exp 1)
# controls that must fail
run ctrl-wrong-expected $R/ledger-on interpreter 1 $(exp 2)
run ctrl-feature-off $R/ledger-off interpreter 1 $(exp 1)
echo done >> $LOG
