#!/bin/bash
# Fixtures in the format of firedancer-io/test-vectors (SyscallFixture, fn_entrypoint
# sol_compat_vm_syscall_execute_v1), made with the OFFICIAL harnesses of both patched clients
# (no harness change), kept only where Agave, Firedancer and the model agree.
# Laid out where they would go in that repository (its README at main 29194540: "edge/<feature>/<harness>/
# vectors for a feature", "Each vector turns on that feature"; "edge/new/<harness>/ new vectors that do
# not belong to a feature"):
#   edge/enable_poseidon_bls12_381/syscall/fixtures/poseidon/   the fixtures that turn the gate on
#   edge/new/syscall/fixtures/poseidon/                         the ones that do not
# Then each fixture is run by both teams' own fixture runners, patched (all must pass) and unpatched
# (the control).
# Usage: fixtures.sh gen|split|verify|control|all
set -u
D=~/fuzz/out/fixtures; T=$D/tree
X=$T/edge/enable_poseidon_bls12_381/syscall/fixtures/poseidon
N=$T/edge/new/syscall/fixtures/poseidon
P=~/fuzz/pfuzz/target/release/pfuzz; L=~/fuzz/libs
step=${1:-all}
if [ $step = gen ] || [ $step = all ]; then
  mkdir -p $X
  $P run --agave $L/agave-official.so --fd $L/fd-official.so --seed 761 --count 400000 --fixtures $X > $D/gen-random.log 2>&1
  $P budget --agave $L/agave-official.so --fd $L/fd-official.so --seed 762 --fixtures $X > $D/gen-budget.log 2>&1
  $P edge --agave $L/agave-official.so --fd $L/fd-official.so --seed 763 --fixtures $X > $D/gen-edge.log 2>&1
  grep -h SUMMARY $D/gen-*.log
  cat $X/MANIFEST-*.txt | sort -k2 > $D/MANIFEST.txt && rm $X/MANIFEST-*.txt
fi
if [ $step = split ] || [ $step = all ]; then
  # what each fixture is, read from the file; the ones that do not turn the gate on go to edge/new/
  mkdir -p $N
  for f in $N/*.fix; do [ -e "$f" ] && mv "$f" $X/; done
  $P info $X/*.fix > $D/info.txt
  awk 'NR>1 && $5=="off" {print $1}' $D/info.txt | while read -r f; do mv $X/$f $N/; done
  echo "turn the gate on: $(ls $X/*.fix | wc -l) in edge/enable_poseidon_bls12_381/; do not: $(ls $N/*.fix | wc -l) in edge/new/"
fi
if [ $step = verify ] || [ $step = all ]; then
  for w in feature new; do
    [ $w = feature ] && Y=$X || Y=$N
    echo "== $w folder: $(ls $Y/*.fix | wc -l) fixtures"
    (cd $Y && $L/agave-test_exec_vm_syscall *.fix > $D/run-$w-agave-patched.log 2>&1); echo "Agave patched: $(grep -c '^OK' $D/run-$w-agave-patched.log) OK, $(grep -c '^FAIL' $D/run-$w-agave-patched.log) FAIL"
    : > $D/run-$w-fd-patched.log; FD_LOG_PATH=$D/run-$w-fd-patched.log $L/fd-test_sol_compat $Y > /dev/null 2>&1; echo "Firedancer patched: $(grep -c ']: OK ' $D/run-$w-fd-patched.log) OK, $(grep -c ']: FAIL' $D/run-$w-fd-patched.log) FAIL"
    (cd $Y && $L/agave-unpatched-test_exec_vm_syscall *.fix > $D/run-$w-agave-unpatched.log 2>&1); echo "Agave unpatched: $(grep -c '^OK' $D/run-$w-agave-unpatched.log) OK, $(grep -c '^FAIL' $D/run-$w-agave-unpatched.log) FAIL"
    # unpatched Firedancer stops at a feature it does not know, so one fixture per process
    : > $D/run-$w-fd-unpatched.log
    for f in $Y/*.fix; do
      : > $D/one.log  # the runner appends to its log: empty it for each fixture
      FD_LOG_PATH=$D/one.log timeout 120 $L/fd-unpatched-test_sol_compat $f > /dev/null 2>&1
      # an unknown feature stops the runner with an FD_TEST message that also contains "FAIL": test it first
      if grep -q 'unsupported feature' $D/one.log; then r=REFUSED; elif grep -q ']: OK ' $D/one.log; then r=OK; elif grep -q ']: FAIL' $D/one.log; then r=FAIL; else r=OTHER; fi
      echo "$r $(basename $f)" >> $D/run-$w-fd-unpatched.log
    done
    rm -f $D/one.log
    echo "Firedancer unpatched: $(grep -c '^OK' $D/run-$w-fd-unpatched.log) OK, $(grep -c '^FAIL' $D/run-$w-fd-unpatched.log) FAIL, $(grep -c '^REFUSED' $D/run-$w-fd-unpatched.log) refused (unknown feature), $(grep -c '^OTHER' $D/run-$w-fd-unpatched.log) other"
  done
fi
if [ $step = control ] || [ $step = all ]; then
  # The control, rule as written before the first run: "gate-on BLS fixtures (gate on, parameters = 1)
  # must not pass on the unpatched clients". Every fixture that passes unpatched is listed.
  grep -o '^OK: "[^"]*"' $D/run-feature-agave-unpatched.log | sed 's/^OK: "//; s/"$//' | sort > $D/agave-unpatched-ok.txt
  awk 'NR>1 && $5=="on" && $2=="0x1" {print $1}' $D/info.txt | sort > $D/gate-on-p1.txt
  echo "gate on and parameters = 1: $(wc -l < $D/gate-on-p1.txt) fixtures"
  echo "  pass on unpatched Agave (must be 0): $(comm -12 $D/gate-on-p1.txt $D/agave-unpatched-ok.txt | wc -l)"
  comm -12 $D/gate-on-p1.txt $D/agave-unpatched-ok.txt | while read -r f; do echo "    $f  $(grep "^$f " $D/MANIFEST.txt | cut -d' ' -f2)  info: $(grep "^$f " $D/info.txt | cut -d' ' -f2-9)"; done
  echo "  pass on unpatched Firedancer (must be 0): $(grep '^OK' $D/run-feature-fd-unpatched.log | awk '{print $2}' | sort | comm -12 $D/gate-on-p1.txt - | wc -l)"
  echo "gate on, other parameters: $(awk 'NR>1 && $5=="on" && $2!="0x1"' $D/info.txt | wc -l) fixtures (informational: BN254 and unassigned values behave the same unpatched)"
  echo "  pass on unpatched Agave: $(awk 'NR>1 && $5=="on" && $2!="0x1" {print $1}' $D/info.txt | sort | comm -12 - $D/agave-unpatched-ok.txt | wc -l)"
fi
