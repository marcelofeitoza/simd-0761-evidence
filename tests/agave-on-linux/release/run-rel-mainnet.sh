#!/bin/bash
# ./release/run-rel-mainnet.sh edge a: the edge test with the builds of Agave v4.5.0-rc.1 and mainnet's feature set:
# genesis deactivates every feature of the release that is not active on mainnet (release/mainnet-inactive.txt, read
# from a public RPC by mainnet-features.sh). Two of them change the test: sol_remaining_compute_units does not exist
# (the probes come from sbf-nm and do not read the meter, so charges are measured for aborts only), and the CPI limit
# is 4 levels (SIMD-0268 is pending), so the depths go to 3. Logs end in -rel-mainnet.
mkdir -p ~/agave-edge/vt-rel/src/agave-u/feature-set/src
git -C ~/agave-edge/src/rel show HEAD:feature-set/src/lib.rs > ~/agave-edge/vt-rel/src/agave-u/feature-set/src/lib.rs
export EDGE_BUILDS=~/agave-edge/rel-builds EDGE_FEATURE_SOURCE=~/agave-edge/vt-rel/src/agave-u/feature-set/src/lib.rs \
  EDGE_WORK=~/agave-edge/work-rel-mainnet EDGE_TAG=-rel-mainnet EDGE_SUBNET_OFFSET=50 \
  EDGE_SBF=~/agave-edge/sbf-nm EDGE_NO_METER=1 EDGE_MAX_DEPTH=3 \
  EDGE_GENESIS_EXTRA="$(cut -d'|' -f1 ~/agave-edge/release/mainnet-inactive.txt | sed 's/^/--deactivate-feature /' | tr '\n' ' ')"
exec ~/agave-edge/run.sh "$@"
