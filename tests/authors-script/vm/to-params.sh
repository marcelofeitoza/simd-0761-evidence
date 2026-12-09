#!/bin/bash
# Turns the files the authors' script wrote into the format of bls12381_x5_params.txt. Nothing is computed here.
#   to-params.sh <file for width 2> <file for width 3> ...
for f in "$@"; do
  sed -nE '1s/^Params: n=255, t=([0-9]+), alpha=5, M=128, R_F=([0-9]+), R_P=([0-9]+)$/T \1 \2 \3/p' "$f"
  # the line after each heading is a list of '0x...' numbers
  awk 'p{print; p=0} /^Round constants for GF\(p\):$/||/^MDS matrix:$/{p=1}' "$f" | grep -oE "'0x[0-9a-f]+'" | sed -E "s/'0x(.*)'/\1/"
done
