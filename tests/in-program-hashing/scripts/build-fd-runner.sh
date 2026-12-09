#!/bin/bash
# On machine 1. Copies untouched Firedancer 63597192 (git archive of ~/shared/firedancer/U, read only)
# into ~/in-program-new-tools/fd, adds fd-runner/test_ipnt.c to src/flamenco/vm with one build line,
# and builds it with gcc (MACHINE=native). At most 24 threads.
set -eux
H=~/in-program-new-tools; D=$H/fd
if [ ! -d $D/src ]; then
  mkdir -p $D
  git -C ~/shared/firedancer/U archive 63597192773461e98a1aef91fcf36f6db828b91a | tar x -C $D
fi
cp $H/fd-runner/test_ipnt.c $D/src/flamenco/vm/test_ipnt.c
grep -q test_ipnt $D/src/flamenco/vm/Local.mk || \
  echo '$(call make-unit-test,test_ipnt,test_ipnt test_vm_util,fd_flamenco_test fd_flamenco fd_ballet fd_util fd_disco,$(BLST_LIBS))' >> $D/src/flamenco/vm/Local.mk
cd $D
make -j24 test_ipnt
ls -la build/native/gcc/unit-test/test_ipnt
