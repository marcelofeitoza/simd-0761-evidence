#!/bin/bash
# What the shared fixtures cannot see: two Firedancer controls built with the OFFICIAL harness
# (the detail harness change undone), then the 398 fixtures replayed through them.
#  order-endian: endianness checked before parameters (fixtures should catch a wrong order, cannot)
#  digit:        one wrong constant (the fixtures must catch it: the control of this control)
set -u
J=${J:-6}
FD=~/fuzz/src/firedancer; H=$FD/src/flamenco/runtime/tests/fd_vm_harness.c; SYS=$FD/src/flamenco/vm/syscall/fd_vm_syscall_crypto.c
PAR=$FD/src/ballet/bn254/fd_poseidon_bls12_381_params.c; L=~/fuzz/libs; P=~/fuzz/pfuzz/target/release/pfuzz
X=~/fuzz/out/fixtures/tree/edge/enable_poseidon_bls12_381/syscall/fixtures/poseidon; N=~/fuzz/out/fixtures/tree/edge/new/syscall/fixtures/poseidon; D=~/fuzz/out/blindspot; mkdir -p $D
cp $H $H.detail && (cd $FD && git show HEAD:src/flamenco/runtime/tests/fd_vm_harness.c > $H)
build() { (cd $FD && nice make -j$J MACHINE=native BUILDDIR=plain build/plain/lib/libfd_exec_sol_compat.so > /dev/null 2>&1) && cp $FD/build/plain/lib/libfd_exec_sol_compat.so $L/fd-$1-official.so && echo "built fd-$1-official"; }
cp $SYS $SYS.orig
perl -0pi -e 's/(fd_vm_syscall_sol_poseidon\(.*?ulong     ret = 1UL; \/\* by default return Ok\(1\) == error \*\/\n)/$1  if( FD_UNLIKELY( endianness>1UL ) ) { FD_VM_ERR_FOR_LOG_SYSCALL( vm, FD_VM_SYSCALL_ERR_POSEIDON_INVALID_ENDIANNESS ); return FD_VM_SYSCALL_ERR_POSEIDON_INVALID_ENDIANNESS; }\n/s' $SYS
build order-endian; mv $SYS.orig $SYS; touch $SYS
cp $PAR $PAR.orig; perl -0pi -e 's/0xb27768567c8ff98b/0xb27768567c8ff98c/' $PAR; build digit; mv $PAR.orig $PAR; touch $PAR
build unmutated
mv $H.detail $H; touch $H
(cd $FD && nice make -j$J MACHINE=native BUILDDIR=plain build/plain/lib/libfd_exec_sol_compat.so > /dev/null 2>&1 && cmp build/plain/lib/libfd_exec_sol_compat.so $L/fd-detail2.so && echo "tree restored: same library as fd-detail2")
for n in unmutated order-endian digit; do
  $P replay --fd $L/fd-$n-official.so $X/*.fix $N/*.fix > $D/replay-$n.log 2>&1
  echo "fixtures through fd-$n (official harness): $(grep -h SUMMARY $D/replay-$n.log)"
done
