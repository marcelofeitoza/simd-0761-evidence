# Alternative tree designs: is the syscall needed at all?

## What was run

This test tried to make the proposal unnecessary with what is active on mainnet today. Four designs were built on
BLS12-381, with the proposal's Poseidon, a payment circuit (two notes in, two out, membership, nullifiers, value
balance) and real Groth16 proofs. The program is in `program/`, the circuits and the harness in `ws/harness/`.

| Design | What the program does per payment | What the proof does |
|---|---|---|
| Comparator | 32 calls of `sol_poseidon` with `parameters = 1`, standard tree of depth 32 | membership in a root |
| A, forest | stores one node and merges one pair with one hash in its own code | membership under one of 32 subtree roots |
| B, forest | stores one node and applies one merge that the proof proved | as A, plus one merge as public inputs |
| B3, forest | as B, up to three merges | as A, plus up to three merges |
| C, queue | stores the two notes in a queue of 64 leaves, no hash | membership in a root of the standard tree |
| C, settle | anyone moves 16 queued leaves into the tree | a second circuit: the leaves, their subtree, the new root |

Every transaction of the four designs ran in a Bank with exactly the 259 features that were active on mainnet on
2026-12-08 (`logs/mainnet-active-features.txt`). The comparator ran in the same Bank with the proposal's gate on as
well. Then the 231 transactions that need no patch were sent to an Agave 4.5.0-rc.1 test validator with mainnet's
feature set, with the same outcome, error and units (`logs/validator.log`: 238 of 238 comparisons the same, the
final accounts included). The comparator needs patched crates, so it ran only in the Bank.

The Bank is built from the published Agave 4.4.2 crates. Its four patched crates are those of an earlier prototype
of the proposal, with that prototype's gate and hash, not `../../patches/` on Agave `5426d0ee`. So the comparator's
figures were not measured with the published patches. `logs/run.log` shows that this hash gives the proposal's
value for the inputs 1 and 2.

`batch-proof/` is an earlier, smaller tool: one prover appends queued leaves in batches with a proof, measured on an
unpatched Agave validator on a Mac.

## Result

One payment, one Groth16 proof, two new leaves (`logs/run.log`):

| Design | Transactions | Units per payment | Limit a wallet must ask for |
|---|---|---|---|
| Comparator, syscall at the provisional 786 units | 1 | 142,607 | 157,000 |
| C, queue, with a settle of 16 leaves every 8 payments | 1 and 1/8 | 114,342 + 114,457 / 8 = 128,649 | 126,000 |
| B3, forest with three merge facts | 1 | 155,254 | 566,000 near the cap |
| B, forest with one merge fact | 1 | 162,474 | 574,000 |
| A, forest with one hash in program code | 1 | 506,217 | 557,000 |
| Standard tree, hash in program code (another test and another program: `../agave-validators/logs/single.log`, check 2.9) | 11 | 11,432,656 | |

Four designs fit one payment in one transaction today, without the syscall.

For the first payment the comparator's units are 117,455 plus 32 times the cost of a hash. Over ten payments the
fixed part is 117,440 to 117,465. It was run again at six costs, 786 to 7,860 units a hash (`logs/run.log`, rows
`proposal.priced*`). The queue C is below the comparator at each of the six costs. The two would meet at about 350
units a hash, under half the provisional 786. The forest B3 is below the comparator once a two-input hash costs more
than 1,181 units. The rows at 3,367 and 3,846 units are labelled "the author's estimate" in the log. They come from
an earlier estimate of the cost that the proposal no longer makes.

What the alternatives cost that the syscall does not:

- C stops when its queue is full. With no settle, payment 33 fails and so would every payment after it
  (`today.C.full.*`). A new note can be spent only after its batch is settled. C needs a second circuit, its
  trusted setup, and a process that sends settles.
- In B3 and A the units a payment needs depend on what landed before it. A B3 payment simulated at 155,567 units,
  and sent with the limit of 172,000 that follows from it, runs out of units when another payment lands first near
  the cap of 40 live roots. The same proof lands at 514,166 units with a limit of 566,000 (`today.B3.land.*`).
- B3 and C tie on-chain values to the proof with a new step: a Poseidon digest inside the circuit and a SHA-256
  challenge on chain. It was written for this test and nobody has reviewed it. This is a property of the design,
  not the result of a run.
- In the forest designs a nullifier must not depend on the leaf position. This too is a property of the design.

Other figures the proposal uses:

- A proof that sets the new root itself: a test circuit for a batch of 2 leaves has 63 hashes
  (`batch-proof/logs/circuits.log`).
- A SHA-256 hash of two inputs is 74,270 constraints in a BLS12-381 circuit, against 238 for this hash
  (`logs/count-hashes.log`).
- Constraints and proving times of every circuit are in `logs/count-prover-*.log`. The times come from a loaded
  shared machine.

## What it does not show

- Mainnet itself. No cluster, no fee market, no contention between real wallets. Races were ordered by hand.
- The comparator on a validator, at any cost other than through the Bank's cost override.
- A production circuit. No audit, no token transfer, no encrypted notes, no nullifier accounts.
- B3 under real concurrency. `logs/sim.log` is a model. With three facts, 3 seconds between proving and landing,
  and merge pairs chosen at random, no payment fell back at one payment a second and 49 % did at five a second.
  With the lowest and oldest pairs offered first, 20 % and 82 % fell back.
- The latency of a note in C, queues larger than 64 leaves, and the cost of loading a large queue account.
- Proving on a phone or in a browser.

## Repeat it

Linux x86-64, Rust 1.98.1 with rustup, `cargo install cargo-build-sbf --version 4.5.0`, the Agave 4.5.0-rc.1 release
(for the validator), `jq` and `curl`. From this folder:

    tools/mainnet-features.sh            # what mainnet has active now
    tools/mainnet-all-features.sh        # the list the Bank activates
    tools/mainnet-unknown-features.sh    # fails if mainnet has a feature this Agave does not know
    ./run.sh build       # the keys the program embeds, the program, the harness
    ./run.sh run         # logs/run.log and the transaction plan for the validator
    ./run.sh validator   # logs/validator.log
    ./run.sh sim         # logs/sim.log
    ./run.sh count       # logs/count-*.log

`run.sh` uses fixed paths. Set `WORK` (default `~/in-program-tricks`), `TOOLS` (install with
`cargo install cargo-build-sbf --version 4.5.0 --root $TOOLS`) and `AGAVE` (the unpacked 4.5.0-rc.1 release, by
default `$WORK/dl/solana-release`).

The build cannot be repeated from this folder alone. `ws/Cargo.toml` takes four patched crates from
`ext/spike-vendor/` (solana-poseidon 5.0.1, and solana-syscalls, agave-feature-set and solana-svm-feature-set 4.4.2).
They were the crates of an earlier prototype of the proposal, which is not included. The crates that
`../patch-unit-checks/README.md` makes under `agave/patched/` have the same names and versions and the changes of the
published patches. This test was not run with them. `ext/` also needs the constants file:
`cp ../../assets/simd-0761/bls12381_x5_params.txt ext/`. The verifying keys and the built program are made by
`./run.sh build` and are not included either. All keys are seeded test keys.

`batch-proof/`: `cargo run --release -- gen`, then `circuits`, `sha 32` and `chain`. `chain` needs `BT_BIN`, a folder
with `u/agave-validator`, `u/solana-genesis` and `p/solana-keygen` from the builds of `../agave-validators/`, and
`BT_WORK`, an empty folder. Its three source paths that named other working folders now point into this repository.
That build was not made again.

Notes on the logs:

- `logs/run.log`, line 9, says five Groth16 setups. Six were made: the log lists six circuits.
- Two logs are first attempts. `logs/validator-first-try-blockhash-expired.log` is a validator run with an older
  build of the program in which blockhashes expired: 19 of 39 comparisons the same.
  `logs/count-prover-16threads-first-try-not-interleaved.log` has five circuits only, proved one after another.
- `logs/mainnet-unknown-features-control.log` is the same check with one id removed on purpose. It reports FAIL, as
  it must.
- `logs/mainnet-inactive-features-v4.5.0-rc.1.txt` has 44 inactive ids of 303, and
  `../agave-on-linux/release/mainnet-inactive.txt` has 43 of 302: both tests found the same 259 ids active on mainnet
  on 2026-12-08, but `tools/mainnet-unknown-features.sh` counts every `declare_id!` of v4.5.0-rc.1's
  `feature-set/src/lib.rs`, and one of them, `BM11F4hq...` in the module `vote_state_v4::stake_program_buffer`, is
  not an entry of `FEATURE_NAMES`, which is what the other test's script reads.
- `batch-proof/logs/chain.log` has the cost on chain per batch size and the waiting time.
  `batch-proof/logs/sha-path-32*.log` has a SHA-256 path of 32 levels: 2,386,288 constraints.
- The last line of `logs/validator.log`, `exit 0 done`, was printed by the command that started the script.
