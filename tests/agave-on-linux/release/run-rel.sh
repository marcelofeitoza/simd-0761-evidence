#!/bin/bash
# ./release/run-rel.sh edge a | fork cut | ...: a test of the edge harness with the builds of Agave v4.5.0-rc.1
# (~/agave-edge/rel-builds), in namespaces and a work folder of their own; logs end in -rel.
mkdir -p ~/agave-edge/vt-rel/src/agave-u/feature-set/src
git -C ~/agave-edge/src/rel show HEAD:feature-set/src/lib.rs > ~/agave-edge/vt-rel/src/agave-u/feature-set/src/lib.rs
export EDGE_BUILDS=~/agave-edge/rel-builds EDGE_FEATURE_SOURCE=~/agave-edge/vt-rel/src/agave-u/feature-set/src/lib.rs \
  EDGE_WORK=~/agave-edge/work-rel EDGE_TAG=-rel EDGE_SUBNET_OFFSET=40
exec ~/agave-edge/run.sh "$@"
