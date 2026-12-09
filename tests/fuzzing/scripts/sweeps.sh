#!/bin/bash
# The two exhaustive sweeps: every budget from 0 to the price + 1 for n = 0..13; parameters and
# endianness over their edges (all values up to 2^16, around every power of two, the top 2^16,
# 2^32 + k, k * 2^32 + 1, k * 2^48 + 1, 100,000 random), each with the gate on and off.
set -u
A=$1 F=$2; shift 2
D=~/fuzz/out/sweeps; mkdir -p $D
P=~/fuzz/pfuzz/target/release/pfuzz
$P budget --agave $A --fd $F "$@" > $D/budget.log 2>&1 &
$P params --agave $A --fd $F --seed 7 "$@" > $D/params.log 2>&1 &
wait
grep -h SUMMARY $D/*.log
