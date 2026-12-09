#!/bin/bash
# Controls for the sanitizer replays. One planted memory error at a time goes into the new code path
# of the patched Firedancer tree (a wrapper around fd_poseidon_bls12_381_append, so parameters = 1
# only), built with the same sanitizer options as the replay build, saved as
# ~/fuzz/libs/fd-<plant>-planted.so, and the source restored. Then the first 2,000 records of
# rec-400.bin are replayed through it. The pass rule, fixed before the run: the log holds the named
# report of that sanitizer itself (a report of another sanitizer does not count).
#   asan-heap  read one byte past a 31-byte malloc buffer, through a pointer the compiler cannot
#              follow (so UBSan's object-size check cannot see it)   -> "ERROR: AddressSanitizer: heap-buffer-overflow"
#   asan-uaf   read a malloc buffer after free                         -> "ERROR: AddressSanitizer: heap-use-after-free"
#   msan-heap  branch on an uninitialized byte of a malloc buffer      -> "WARNING: MemorySanitizer: use-of-uninitialized-value"
#   msan-stack branch on uninitialized stack bytes                     -> "WARNING: MemorySanitizer: use-of-uninitialized-value"
#   ubsan      the first ASan plant: read one byte past a 31-byte malloc buffer through the malloc
#              pointer itself; UBSan's object-size check sees it first -> "runtime error: load of address"
# Usage: san-controls.sh PLANT...   then the two sanitizer trees are rebuilt and compared with fd-asan.so and fd-msan.so.
set -u
J=${J:-6}
FD=~/fuzz/src/firedancer; BLS=$FD/src/ballet/bn254/fd_poseidon_bls12_381.c; L=~/fuzz/libs; D=~/fuzz/out/records
M=~/fuzz/mutants; mkdir -p $M; O=~/fuzz/out/san-controls; mkdir -p $O
ASAN_BUILD() { (cd $FD && nice make -j$J MACHINE=native CC=clang EXTRAS="asan ubsan handholding" BUILDDIR=asan build/asan/lib/libfd_exec_sol_compat.so > $M/san-$1.build.log 2>&1) && cp $FD/build/asan/lib/libfd_exec_sol_compat.so $L/fd-$1-planted.so; }
MSAN_BUILD() { (cd $FD && nice make -j$J MACHINE=linux_clang_noarch64 EXTRAS="msan" EXTRA_CPPFLAGS="-DZSTD_MEMORY_SANITIZER=0" BUILDDIR=msan build/msan/lib/libfd_exec_sol_compat.so > $M/san-$1.build.log 2>&1) && cp $FD/build/msan/lib/libfd_exec_sol_compat.so $L/fd-$1-planted.so; }

plant() { # name, C body of the plant
  cp $BLS $BLS.orig
  perl -0pi -e 's/#define fd_poseidon_append             fd_poseidon_bls12_381_append\n/#define fd_poseidon_append             fd_poseidon_bls12_381_append_real\n/' $BLS
  cat >> $BLS <<C
/* SANITIZER CONTROL $1: planted error, see san-controls.sh */
#include <stdlib.h>
fd_poseidon_t * fd_poseidon_bls12_381_append( fd_poseidon_t * pos, uchar const * data, ulong sz ) {
$2
  return fd_poseidon_bls12_381_append_real( pos, data, sz );
}
C
  diff -u $BLS.orig $BLS | sed "s#$HOME/fuzz/src/##" > $M/sanitizer-control-$1.diff
}
restore() { mv $BLS.orig $BLS; touch $BLS; }

for p in "$@"; do
  case $p in
  asan-heap)  plant $p '  uchar * t = malloc( 31 ); fd_memset( t, 0, 31 );
  uchar * volatile tv = t; /* the compiler cannot follow the pointer: the object size is unknown to UBSan */
  volatile uchar x = tv[ 31 ]; (void)x; free( t );'; ASAN_BUILD $p; restore ;;
  asan-uaf)   plant $p '  uchar * t = malloc( 32 ); fd_memset( t, 0, 32 ); free( t );
  uchar * volatile tv = t;
  volatile uchar x = tv[ sz&31 ]; (void)x;'; ASAN_BUILD $p; restore ;;
  msan-heap)  plant $p '  uchar * h = malloc( 32 ); uchar * volatile hv = h;
  if( hv[ sz&31 ]==0x5a ) __asm__ volatile( "" ::: "memory" ); /* a branch on an uninitialized heap byte */
  free( h );'; MSAN_BUILD $p; restore ;;
  msan-stack) plant $p '  volatile uchar u[ 2 ]; if( u[ sz&1 ]==0x5a ) __asm__ volatile( "" ::: "memory" ); /* a branch on uninitialized stack bytes */'; MSAN_BUILD $p; restore ;;
  ubsan)      plant $p '  uchar * t = malloc( 31 ); fd_memset( t, 0, 31 ); volatile uchar x = t[ 31 ]; (void)x; free( t );'; ASAN_BUILD $p; restore ;;
  esac
  [ -e $L/fd-$p-planted.so ] && echo "built fd-$p-planted" || { echo "BUILD FAILED fd-$p-planted"; tail -5 $M/san-$p.build.log; }
done
# put the trees back to their built state: the rebuilt libraries must equal the replay builds byte for byte
(cd $FD && nice make -j$J MACHINE=native CC=clang EXTRAS="asan ubsan handholding" BUILDDIR=asan build/asan/lib/libfd_exec_sol_compat.so > /dev/null 2>&1 && cmp build/asan/lib/libfd_exec_sol_compat.so $L/fd-asan.so && echo "asan tree restored: same library as fd-asan.so")
(cd $FD && nice make -j$J MACHINE=linux_clang_noarch64 EXTRAS="msan" EXTRA_CPPFLAGS="-DZSTD_MEMORY_SANITIZER=0" BUILDDIR=msan build/msan/lib/libfd_exec_sol_compat.so > /dev/null 2>&1 && cmp build/msan/lib/libfd_exec_sol_compat.so $L/fd-msan.so && echo "msan tree restored: same library as fd-msan.so")
# the same environment as sanitize.sh
export ASAN_OPTIONS=abort_on_error=1:detect_leaks=0:allocator_may_return_null=1 UBSAN_OPTIONS=print_stacktrace=1:halt_on_error=1 MSAN_OPTIONS=abort_on_error=1
for p in "$@"; do
  case $p in asan-*|ubsan) k=asan ;; msan-*) k=msan ;; esac
  case $p in
  asan-heap) want="ERROR: AddressSanitizer: heap-buffer-overflow" ;;
  asan-uaf)  want="ERROR: AddressSanitizer: heap-use-after-free" ;;
  msan-*)    want="WARNING: MemorySanitizer: use-of-uninitialized-value" ;;
  ubsan)     want="runtime error: load of address" ;;
  esac
  $L/fdrun-$k $L/fd-$p-planted.so $D/rec-400.bin 2000 > $O/planted-$p.log 2>&1; rc=$?
  n=$(grep -c "$want" $O/planted-$p.log)
  echo "planted $p: exit $rc | '$want': $n | ASan reports: $(grep -c 'ERROR: AddressSanitizer' $O/planted-$p.log) | UBSan reports: $(grep -c 'runtime error' $O/planted-$p.log) | MSan reports: $(grep -c 'WARNING: MemorySanitizer' $O/planted-$p.log) | $([ $n -ge 1 ] && echo PASS || echo FAIL)"
done
