#!/bin/bash
# The test programs for a feature set without sol_remaining_compute_units (mainnet's, on 2026-12-08), into
# ~/agave-edge/sbf-nm under the same names as in ~/agave-edge/sbf. The probe reads 0 instead of the meter: one
# line of each copy differs. The CPI program does not use the meter and is copied as it is.
set -eux
. ~/.cargo/env; export PATH=~/agave-edge/tools/bin:$PATH
W=~/agave-edge; P=$W/top/simd-poseidon-bls-validator/program; O=$W/sbf-nm; mkdir -p $O
export CARGO_TARGET_DIR=$W/target-sbf-nm
cp $W/sbf/cpi_program.so $W/sbf/cpi_v3.so $W/sbf/cpi_branch.so $O/
mk() { # <crate name> <entrypoint line sed> <unmapped sed> <out name> <arch>
  local D=$W/programs/nm-$1; mkdir -p $D/src
  sed -e "s/name = \"probe-program\"/name = \"$1\"/" $P/Cargo.toml > $D/Cargo.toml
  [ "$2" = v1 ] && sed -i 's/^solana-program-entrypoint = "3"/solana-program = "=6.0.0"/' $D/Cargo.toml
  sed -e 's/sol_remaining_compute_units()/0/g' $P/src/lib.rs > $D/src/lib.rs
  [ "$2" = v1 ] && sed -i 's/^solana_program_entrypoint::entrypoint!/solana_program::entrypoint_deprecated!/' $D/src/lib.rs
  [ "$3" = hi ] && sed -i 's/^const UNMAPPED: u64 = 0x10;$/const UNMAPPED: u64 = 0x7_0000_0010;/' $D/src/lib.rs
  diff $P/src/lib.rs $D/src/lib.rs || true
  (cd $D && cargo build-sbf --arch $5 --sbf-out-dir $O/$5) && cp $O/$5/$(echo $1 | tr - _).so $O/$4
}
for v in v0 v1 v2 v3; do mk nm-probe-$v x x probe_sbp$v.so $v; done
cp $O/probe_sbpv0.so $O/probe_program.so
mk nm-probe-hi0 x hi probe_hi_v0.so v0
mk nm-probe-hi3 x hi probe_hi_v3.so v3
mk nm-probe-v1 v1 x probe_v1.so v0
sha256sum $O/*.so
# none of them calls the meter
for f in $O/*.so; do echo "$f: $(strings $f | grep -c sol_remaining_compute_units)"; done
