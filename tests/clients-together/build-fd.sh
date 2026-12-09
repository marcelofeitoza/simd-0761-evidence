#!/bin/bash
# Firedancer 63597192, the full client, in ~/shared/firedancer. On the Linux machine: needs gcc, make, python3-base58.
#   U  untouched (cloned and built before this script: make -j20 firedancer firedancer-dev)
#   P  the patch of simd-poseidon-bls-minimal/firedancer/final, with the feature id of ~/shared/agave/P/feature-keypair.json
#   N  control: P without the gate (the value 1 always hashes)
#   W  control: P with one wrong digit in one constant of the 12-input hash
#   C  control: P that charges one compute unit less for the value 1
set -eux
J=${J:-20}; D=~/shared/firedancer; H=~/clients-together
PLACEHOLDER=EqxSSjYTcCk14ue5Q7pZKkgPAxePHJz23kJazY4nqeRU
F=$(~/shared/agave/U/bin/solana-keygen pubkey ~/shared/agave/P/feature-keypair.json)
OBJ=build/native/gcc/13.3.0
git -C $D/U rev-parse HEAD; test -z "$(git -C $D/U status --porcelain)"
for k in P N W C; do
  [ -d $D/$k ] || { mkdir $D/$k; git -C $D/U archive HEAD | tar x -C $D/$k; (cd $D/$k && git init -q && git add -A >/dev/null && git -c user.name=t -c user.email=none commit -qm base && git apply $H/firedancer-poseidon-bls12381.diff
    sed -i "s/$PLACEHOLDER/$F/" src/flamenco/features/feature_map.json; grep -q $F src/flamenco/features/feature_map.json
    (cd src/flamenco/features && python3 gen_features.py); git add -A); }
done
# N
sed -i 's/params!=0UL \&\& ( params!=1UL || !FD_FEATURE_ACTIVE_BANK( vm->instr_ctx->bank, enable_poseidon_bls12_381 ) )/params!=0UL \&\& params!=1UL/' $D/N/src/flamenco/vm/syscall/fd_vm_syscall_crypto.c
grep -q 'params!=0UL && params!=1UL ) )' $D/N/src/flamenco/vm/syscall/fd_vm_syscall_crypto.c
# W: the last digit of the lowest word of the first constant of the first round of the 12-input hash
f=$D/W/src/ballet/bn254/fd_poseidon_bls12_381_params.c
cp $D/P/src/ballet/bn254/fd_poseidon_bls12_381_params.c $f
sed -i "s/0x3b3b14ce0e0ea2c5/0x3b3b14ce0e0ea2c4/" $f; grep -c 0x3b3b14ce0e0ea2c4 $f
# C
sed -i 's|^  FD_VM_CU_UPDATE( vm, cost );|  FD_VM_CU_UPDATE( vm, cost-params );|' $D/C/src/flamenco/vm/syscall/fd_vm_syscall_crypto.c
for k in N W C; do (cd $D/$k; git add -A; diff -r -q $D/P/src $D/$k/src || true; diff -u -r $D/P/src $D/$k/src > $D/$k.diff || true; cat $D/$k.diff); done
for k in P N W C; do (cd $D/$k; make -j$J firedancer firedancer-dev > $H/build-fd-$k.log 2>&1; tail -1 $H/build-fd-$k.log; git diff --cached --stat | tail -12 > $D/$k.stat); done
(cd $D/P && make -j$J test_poseidon >> $H/build-fd-P.log 2>&1; $OBJ/unit-test/test_poseidon --log-path "" 2>&1 | tail -3)
(cd $D/W && make -j$J test_poseidon >> $H/build-fd-W.log 2>&1; $OBJ/unit-test/test_poseidon --log-path "" 2>&1 | tail -3 || true)
{ echo "Firedancer 63597192773461e98a1aef91fcf36f6db828b91a, full client, $(gcc --version | head -1), MACHINE=native on $(lscpu | grep 'Model name' | sed 's/.*: *//')"
  echo "U untouched; P the patch; N P without the gate; W P with one wrong digit (12 inputs); C P that charges one unit less for the value 1. What differs from P: N.diff W.diff C.diff"
  echo "feature id: $F"; (cd $D; sha256sum */$OBJ/bin/firedancer */$OBJ/bin/firedancer-dev); } > $D/READY
cat $D/READY
