# Clients together: do Agave and Firedancer agree?

## What was run

Agave `5426d0ee` and Firedancer `63597192`, each with its patch, on one Linux x86-64 machine (machine 1). Each node
has its own dummy network interface. Epochs are 256 slots, and the feature activates at slot 512.

Three kinds of run:

- Ledger replay: two patched Agave validators make a ledger through activation. Firedancer's own replay tool,
  `backtest`, replays it, and so does Agave's ledger tool.
- Mixed cluster: patched Firedancer and patched Agave nodes run one cluster with equal stake, and both lead.
- Firedancer leads: one Firedancer node holds all the stake and makes every block. Agave nodes follow.

The traffic of the final runs is 1,569 different calls, sent again and again from before activation to after it.
They cover every way to abort or return 1 in "Order of Checks", the "Edge Cases", calls with two faults, unassigned
values of `parameters`, outputs and inputs in every kind of memory, three loaders (v1, v2 and the upgradeable loader,
the last with sBPF v0 and v3), CPI, the 96 test vectors and random inputs at every input count. 207 calls have a
compute limit set to end at the syscall: 156 run out of units inside it or at the next instruction, 12 stop one
instruction before it, and 39 are faults of steps 1 to 3 of "Order of Checks" that must still end with their own
error. Each call folds its output and return value into an account, so results reach the bank hash. The calls start
in the second epoch (slot 264): in the first epoch many sent transactions did not land. Each run also sends three
transactions of the payment test program of `../agave-validators/payment-program/` (a Groth16 proof and two leaves,
on BN254 and on BLS12-381). `harness/src/main.rs` holds the traffic and every pass rule.

Controls, each a Firedancer or Agave build with one change: U untouched, N without the gate, W with one wrong digit
in a constant, C charging one unit less (Firedancer only). A control passes only if it leaves the chain at the slot
the landed transactions predict.

Both commits form one cluster as built, without any change of version. The genesis gives each validator a BLS key
(`cluster.sh`), as Alpenglow needs. No kept log line records which consensus ran. The genesis leaves 21 features
inactive: 20 that this Firedancer does not know or implement, and SIMD-0500 (`deactivate.txt`,
`compare-features.sh`, `logs/builds/compare-features2.log`).

Each Firedancer build tree is a new git repository made from `git archive` of `63597192` (`build-fd.sh`). The commit
in its version string (`2b99cf07` for P, `f5dc8140` for C) is therefore local. `logs/builds/build-fd.log` shows the
upstream commit. In `logs/builds/versions.txt` the first line is Firedancer P and the two others are the Agave
builds.

## Result

Final runs, 2026-12-08:

| Check | Result | Log |
|---|---|---|
| `agave-ledger6`: the two Agave nodes | 852 slots, 0 differ | `logs/agave-ledger6/banks.log` |
| Firedancer replays that ledger | 851 slots, every bank hash equal | `logs/agave-ledger6/replay-firedancer-P.log` |
| The same, per transaction: error, units and fee | 11,274 of 11,274 equal (11,271 calls and the 3 payment transactions), 163 of them aborts in step 4 with `parameters = 1` | `logs/agave-ledger6/results-backtest-P.log` |
| The gate at the boundary | correct calls with `parameters = 1`: 7 failed in slot 511, 7 succeeded in slot 512 | `logs/agave-ledger6/gate.log` |
| Controls on that ledger | U leaves at 512, N at 46, W at 513, C at 537, each as predicted | `logs/agave-ledger6/replay-firedancer-{U,N,W,C}.log` |
| `live5`: two Firedancer and two Agave nodes, live | 934 slots, 929 of them frozen by all four nodes, 0 differ, 0 mismatch lines | `logs/live5/banks.log` |
| Each Firedancer node against Agave, per transaction | 11,419 of 11,419 equal on both nodes (11,416 calls and the 3 payment transactions) | `logs/live5/results.log` |
| Both clients led finalized blocks before and after activation | yes | `logs/live5/traffic.log` |
| Live control, a Firedancer C observer | left at slot 537, as predicted | `logs/live5/banks.log` |

Every landed transaction ended as the proposal says where the harness predicts the outcome. For 60 calls nothing is
predicted, and for 12 only that the call aborts: together about 400 of 11,300 transactions. Their outcome depends on
how Agave maps account data and code. For those the only evidence is that both clients gave the same error, units
and fee.

One earlier run has Firedancer as the only leader:

| Check | Result | Log |
|---|---|---|
| `fd-leads2`: Firedancer leads every block, a patched and an untouched Agave follow without stake | 847 slots, 0 differ. 10,899 of 10,899 transactions equal. The untouched Agave left at slot 512 | `logs/fd-leads2/banks.log`, `logs/fd-leads2/results.log` |

Its traffic was an earlier list: 1,362 calls, none that runs out of units.

Earlier runs are in `logs/` with their judgement files only. Read these before citing them:

- `agave-ledger4`, `fd-leads2`, `live2` and `live3` ran 1,362 calls, with no call that runs out of units inside the
  syscall.
- `live2`, `agave-ledger5` and `live4` fail the gate check. In `live2` no correct call landed between slots 508 and
  515. In the other two the burst at the boundary sent its calls in an order that left slot 511 without a correct
  call. Their bank hash and per-transaction checks pass.
- In `live2` one observer control did not start.
- In `agave-ledger5` the first judgement of the C control failed (`results-backtest-C.first.log`): the harness
  counted six faults of steps 2 and 3 as step-4 calls. The rule was corrected and the same data judged again
  (`results-backtest-C.log`).
- `exp-final.sh` made `agave-ledger4`, `fd-leads2` and `live3`. `exp-live.sh live2` made `live2`. `exp-fix.sh` made
  `agave-ledger5` and `live4`. `exp-fix2.sh` made `agave-ledger6` and `live5`.

## What went against the text

Nothing in its rules. One sentence of an earlier draft was too broad: a difference in a charge forks only where it
changes state. The Firedancer C control ran 55 step-4 calls with another error and 151 calls that consumed one unit
less, kept the cluster's bank hash through slot 536, and left at slot 537, the first block where one unit decided
success or failure (`logs/agave-ledger6/results-backtest-C.log`). The proposal now says "fork or disagree on
transaction results".

## What it does not show

- Mainnet's feature set. Every feature of this Agave was active except the 21 above. Tower BFT and the migration
  to Alpenglow were not run.
- More than one machine, more than five nodes, more than about 970 slots, full blocks.
- Firedancer in its production mode. These runs used its "efficient" mode with socket networking.
- A node that joins from a snapshot or restarts.
- Loader v4.
- Calls that run out of units inside the syscall through CPI or under loader v2.
- Timing.

## Repeat it

On a Linux x86-64 machine with 64 CPUs (Firedancer is pinned to CPUs 32 to 63), passwordless sudo, Rust 1.98.1, gcc
13.3.0, make, `python3-base58`, `librocksdb-dev`, `libzstd-dev` and `protoc`. The scripts use fixed paths:

| Path | What must be there |
|---|---|
| `~/shared/agave/{U,P,N,W}` | the Agave builds of `../agave-on-linux/build.sh`, with `P/feature-keypair.json` |
| `~/shared/firedancer/U` | Firedancer `63597192`, built with `make -j20 firedancer firedancer-dev` |
| `~/clients-together` | the scripts of this folder, `fd.toml.in`, `deactivate.txt`, a copy of `../../patches/firedancer-poseidon-bls12381.diff`, and `blockstore2shredcap` built from Firedancer's `contrib/blockstore` |
| `~/clients-together/repo` | a link to the root of this repository |
| `~/clients-together/target` | the build folder of `ct` and `ct-events` |

The harness finds its inputs by the names of the working folders (see the table of names in `../../README.md`). In
the root of this repository make these links first:

    ln -s tests simd-poseidon-bls-coverage
    mkdir -p simd-poseidon-bls-doc/v5 && ln -s ../../assets/simd-0761 simd-poseidon-bls-doc/v5/assets
    ln -s tests/agave-validators/payment-program simd-poseidon-bls-e2e
    mkdir -p simd-poseidon-bls-minimal/agave/final/patched     # put the patched solana-poseidon crate here

The patched solana-poseidon crate is made as `../patch-unit-checks/README.md` says. The payment program and its
verifying keys are made as `../agave-validators/payment-program/README.md` says. Then:

    ./build-fd.sh && ./fix-c.sh                      # Firedancer P, N, W, C
    (cd harness && CARGO_TARGET_DIR=~/clients-together/target cargo +1.98.1 build --release)    # ct
    cp -r ~/shared/firedancer/U/contrib/event-test-server ets && (cd ets && patch -p3 < ../events/events.diff && cp ../events/Cargo.lock . \
      && CARGO_TARGET_DIR=~/clients-together/target cargo +1.98.1 build --release)              # ct-events
    ./exp-fix2.sh                                    # agave-ledger6 and live5
    ./recheck.sh logs/agave-ledger6                  # recompute banks.tsv, the gate and the results from the kept lines
    ./recheck.sh logs/live5

`exp-fix2.sh` waits for the line `done` that the command which started `exp-fix.sh` appended to `exp-fix.out`. To
run it alone, remove its `until` line. `compare-features.sh` takes the path of Agave's `feature-set/src/lib.rs` as
its first argument. Its default is a path of `../agave-on-linux/`.

The three builds of the probe program (`program/`, sBPF v0, v3, and v0 for loader v1) are not included. Build them
with `cargo build-sbf --sbf-out-dir ../sbf-v0`, the same with `--features loader-v1` into `../sbf-loader1`, and for
`../sbf-v3` with platform-tools 1.58 and the target `sbpfv3-solana-solana`. `logs/*/txs.tsv.gz` must be unpacked
before `recheck.sh`. Each Firedancer node needs about 25 GB of huge pages. `firedancer-dev backtest` changes
interrupt affinities and cpusets of the host unless `FD_BACKTEST_SHARED_HOST=1` is set.

`recheck.sh` works on `logs/agave-ledger6` and `logs/live5` only: the per-node lines of the six earlier runs are not
in this folder. `logs/recheck.log` is the same check on all eight runs, made on machine 1 while those lines were
still there.

`events/events.diff` is the change to Firedancer's `contrib/event-test-server` (Apache-2.0) that makes `ct-events`:
it writes each transaction's result and each completed block to a file. `events/Cargo.lock` is the lock file of that
build.
