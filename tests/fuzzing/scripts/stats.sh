#!/bin/bash
# Sums the statistics lines ("  count  label") of all seed logs of one run. Usage: stats.sh RUN_DIR
awk '/^ +[0-9]+  / { n=$1; $1=""; sub(/^ /,""); s[$0]+=n } END { for (k in s) printf "%12d  %s\n", s[k], k }' "$1"/seed-*.log | sort -k2
