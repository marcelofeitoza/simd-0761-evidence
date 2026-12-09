#!/bin/bash
# C: P that charges one unit less for the value 1, in sol_poseidon only
set -eux
D=~/shared/firedancer; H=~/clients-together
cp $D/P/src/flamenco/vm/syscall/fd_vm_syscall_crypto.c $D/C/src/flamenco/vm/syscall/fd_vm_syscall_crypto.c
perl -0pi -e 's|  FD_VM_CU_UPDATE\( vm, cost \);\n\n(  /\* https://github.com/anza-xyz/agave/blob/v1.18.12/programs/bpf_loader/src/syscalls/mod.rs#L1710-L1715 \*/)|  FD_VM_CU_UPDATE( vm, cost-params );\n\n$1|' $D/C/src/flamenco/vm/syscall/fd_vm_syscall_crypto.c
diff -u -r $D/P/src $D/C/src | grep -v '^Only in' > $D/C.diff || true; cat $D/C.diff; test $(grep -c '^+ ' $D/C.diff) = 1
(cd $D/C; make -j20 firedancer firedancer-dev > $H/build-fd-C.log 2>&1; tail -1 $H/build-fd-C.log)
OBJ=build/native/gcc/13.3.0
for k in P W; do (cd $D/$k && make -j20 test_poseidon >> $H/build-fd-$k.log 2>&1; echo "$k unit test:"; $OBJ/unit-test/test_poseidon --log-path "" 2>&1 | tail -2 || true); done
F=$(~/shared/agave/U/bin/solana-keygen pubkey ~/shared/agave/P/feature-keypair.json)
{ echo "Firedancer 63597192773461e98a1aef91fcf36f6db828b91a, full client, $(gcc --version | head -1), MACHINE=native on $(lscpu | grep 'Model name' | sed 's/.*: *//')"
  echo "U untouched; P the patch with the feature id below; N P without the gate; W P with one wrong digit (12 inputs); C P that charges one unit less for the value 1. What differs from P: N.diff W.diff C.diff"
  echo "made by ~/clients-together/build-fd.sh and fix-c.sh"
  echo "feature id: $F"; (cd $D; sha256sum */$OBJ/bin/firedancer */$OBJ/bin/firedancer-dev); } > $D/READY
cat $D/READY
