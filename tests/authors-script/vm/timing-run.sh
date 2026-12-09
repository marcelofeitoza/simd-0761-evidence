#!/bin/bash
# Machine 2 (AMD EPYC 9B14, Zen 4; another test ran on it at the same time): run the timing program built on machine 1, pinned to one core, three runs of each build.
cd ~/authors-script/timing-dist || exit 1
grep -m1 'model name' /proc/cpuinfo; echo "threads $(nproc)"; uptime; tmux ls 2>/dev/null
sha256sum rp-timing-fat rp-timing-thin
for r in 1 2 3; do for b in fat thin; do echo "== run $r, $b LTO"; taskset -c 3 ./rp-timing-$b blocks; done; done
uptime
