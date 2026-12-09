#!/bin/bash
# On a machine: delay and loss on every packet this machine sends to the other machines of the private network
# (192.0.2.0/24). Packets to anything else, the ssh session included, are not touched.
#   netem.sh on [delay ms] [jitter ms] [loss %]     default 100 20 2
#   netem.sh off
#   netem.sh show
set -eu
I=ens4
case $1 in
on)
  sudo tc qdisc del dev $I root 2>/dev/null || true
  sudo tc qdisc add dev $I root handle 1: prio bands 4
  sudo tc qdisc add dev $I parent 1:4 handle 40: netem delay ${2:-100}ms ${3:-20}ms loss ${4:-2}%
  sudo tc filter add dev $I protocol ip parent 1:0 prio 1 u32 match ip dst 192.0.2.0/24 flowid 1:4
  tc qdisc show dev $I; tc filter show dev $I ;;
off) sudo tc qdisc del dev $I root 2>/dev/null || true; tc qdisc show dev $I ;;
show) tc -s qdisc show dev $I ;;
esac
