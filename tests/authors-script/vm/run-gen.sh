#!/bin/bash
# The authors' current script, unchanged, for widths 2 to 13 over the BLS12-381 scalar field. One folder per width: the script writes a file there.
cd ~/authors-script; export MAMBA_ROOT_PREFIX=$PWD/mm
R=0x73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001
git -C hadeshash status --short; git -C hadeshash rev-parse HEAD; sha256sum hadeshash/code/generate_params_poseidon.sage
for t in 2 3 4 5 6 7 8 9 10 11 12 13; do
  mkdir -p gen/$t; cp hadeshash/code/generate_params_poseidon.sage gen/$t/
  echo "cd gen/$t && sage generate_params_poseidon.sage 1 0 255 $t 5 128 $R > stdout.log 2>&1; echo \$? > exit"
done | xargs -P 12 -I{} ./bin/micromamba run -n sage bash -c '{}'
for t in 2 3 4 5 6 7 8 9 10 11 12 13; do echo "t=$t exit=$(cat gen/$t/exit) $(head -1 gen/$t/stdout.log | cut -c1-100)"; done
