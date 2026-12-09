#!/bin/bash
# detect.sh for every control of one client, one after the other. Usage: detect-all.sh fd|agave NAMES...
side=$1; shift
for n in "$@"; do echo "== $side-$n"; bash ~/fuzz/scripts/detect.sh $side $n 8 3000000; done
