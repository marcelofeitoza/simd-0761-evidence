#!/bin/bash
# Builds the test programs on the machine, into ~/agave-edge/sbf. cargo-build-sbf 4.5.0 makes sBPF v3 unless told.
#   probe_program.so        the probe of simd-poseidon-bls-validator, sBPF v0 (as on the Mac), for loaders v2 and v3
#   probe_sbpv{1,2,3}.so    the same probe for sBPF v1, v2 and v3
#   probe_v1.so             the same source with the entrypoint of loader v1 (one line differs), sBPF v0
#   cpi_program.so          programs/cpi, sBPF v0; cpi_v3.so the same for sBPF v3
set -eux
. ~/.cargo/env; export PATH=~/agave-edge/tools/bin:$PATH
W=~/agave-edge; P=$W/top/simd-poseidon-bls-validator/program; O=$W/sbf; rm -rf $O; mkdir -p $O
export CARGO_TARGET_DIR=$W/target-sbf
cargo-build-sbf --version
for v in v0 v1 v2 v3; do (cd $P && cargo build-sbf --arch $v --sbf-out-dir $O/$v && cp $O/$v/probe_program.so $O/probe_sbp$v.so); done
cp $O/probe_sbpv0.so $O/probe_program.so
(cd $W/programs/cpi && cargo build-sbf --arch v0 --sbf-out-dir $O/v0 && cargo build-sbf --arch v3 --sbf-out-dir $O/v3)
cp $O/v0/cpi_program.so $O/cpi_program.so; cp $O/v3/cpi_program.so $O/cpi_v3.so
D=$W/programs/probe-v1; mkdir -p $D/src
sed -e 's/name = "probe-program"/name = "probe-v1"/' -e 's/^solana-program-entrypoint = "3"/solana-program = "=6.0.0"/' $P/Cargo.toml > $D/Cargo.toml
sed -e 's/^solana_program_entrypoint::entrypoint!/solana_program::entrypoint_deprecated!/' $P/src/lib.rs > $D/src/lib.rs
diff $P/Cargo.toml $D/Cargo.toml || true
diff $P/src/lib.rs $D/src/lib.rs || true
(cd $D && cargo build-sbf --arch v0 --sbf-out-dir $O/v0) && cp $O/v0/probe_v1.so $O/probe_v1.so
sha256sum $O/*.so
for f in $O/*.so; do echo "$(basename $f) $(stat -c %s $f) bytes, sBPF version byte $(od -An -tu1 -j48 -N1 $f)"; done
# probe_hi_v{0,3}.so: the probe with an "unmapped" address that maps in no sBPF version. The probe's 0x10 is
# read-only data in sBPF v3 (solana-sbpf 0.29: MM_RODATA_START = 0), so there it maps. One line differs.
D=$W/programs/probe-hi; mkdir -p $D/src
sed -e 's/name = "probe-program"/name = "probe-hi"/' $P/Cargo.toml > $D/Cargo.toml
sed -e 's/^const UNMAPPED: u64 = 0x10;$/const UNMAPPED: u64 = 0x7_0000_0010;/' $P/src/lib.rs > $D/src/lib.rs
diff $P/src/lib.rs $D/src/lib.rs || true
for v in v0 v3; do (cd $D && cargo build-sbf --arch $v --sbf-out-dir $O/$v) && cp $O/$v/probe_hi.so $O/probe_hi_$v.so; done
sha256sum $O/probe_hi_*.so $O/cpi_program.so $O/cpi_v3.so
# cpi_branch.so: programs/cpi as it was in the first edge-a run, where the curve was chosen by a branch
D=$W/programs/cpi-branch; mkdir -p $D/src
sed -e 's/name = "cpi-program"/name = "cpi-branch"/' $W/programs/cpi/Cargo.toml > $D/Cargo.toml
sed -e 's/^    let parameters = 1 - ((flags as u64 >> 2) & 1);$/    let parameters = if flags \& 4 != 0 { 0 } else { 1 };/' $W/programs/cpi/src/lib.rs > $D/src/lib.rs
diff $W/programs/cpi/src/lib.rs $D/src/lib.rs || true
(cd $D && cargo build-sbf --arch v0 --sbf-out-dir $O/v0) && cp $O/v0/cpi_branch.so $O/cpi_branch.so
sha256sum $O/cpi_branch.so
