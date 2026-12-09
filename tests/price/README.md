# The price test: method only

**The result of this test is pending.** A first run was made on 2026-12-08. Its logs are not in this folder, and the
test is being run again. Three timings of the first run are quoted in `../../proposal.md`, "Compute Cost" (24.5, 33.0
and 103 microseconds), with the factors derived from them. No log in this folder backs them. They are provisional
until the new run is published here.

The first run is not published for two reasons. Its pass rule for the cost was extended after a pilot run. Its costs
were not scaled to the machine of [pull request 695]: the secp256r1 multiplication took 103 microseconds on machine 2,
so costs in units found there do not carry over. The new run is to fix both. The method below is that of the first
run.

## The question

The provisional cost of `Bls12381X5` is the formula of `Bn254X5`, `61 * n^2 + 542` units for `n` inputs. Two things
have to be measured before a final cost can be proposed:

1. Does an account kept loaded with these hashes make validators miss slots?
2. At which cost does a follower replay such a block as fast as it replays an empty one?

## The method

It follows the calibration of [pull request 695] for SIMD-0565, on a much smaller set-up.

- One Linux x86-64 cloud virtual machine (machine 2: AMD EPYC 9B14, Zen 4, 8 cores, 16 threads) with nothing else
  running on it. Validators and load tool are pinned to separate cores, 3 or 4 cores for each validator. Agave
  `5426d0ee` with the three patches, built with its own `release` profile, plus a test-only patch that lets the cost
  of one call be set per run and lets a leader charge for a call without computing it. Slots of 200 ms, an account
  limit of 20 million units.
- Missed slots: two validators with equal stake, so neither can finalize alone. Nine kinds of load, each run once
  per round in a new random order, in segments of 140 slots, 40 rounds. All transactions write one account, so they
  run one after the other. The loads are: idle; plain arithmetic that fills the account; 500 transactions a second
  that do nothing; 500 payments a second of 32 two-input hashes, once for each parameter set, at today's cost; and
  an account kept as full as the leader packs it with `Bn254X5` hashes at today's cost, and with `Bls12381X5` hashes
  at today's cost and at two higher costs.
- The rule for missed slots, written before the first run: the first 15 slots of each segment are not counted. A slot
  is missed if it has no finalized block at the end of the run. For each pair of loads, the mean of the per-round
  differences of the miss rates is taken, with a 95 % bootstrap interval over the rounds. "Yes" if the interval is
  above 0, "no" if it is below +0.5 percentage points, otherwise "cannot tell".
- Cost: one validator holds nearly all the stake and leads every slot. A second one follows. Every transaction
  writes one account and asks for 500,000 units, so 40 fill the account's limit and the follower has to run them one
  after the other. Each point is one operation (a hash of 1, 2, 3, 6 or 12 inputs of either set, or a secp256r1
  multiplication) at one cost, taken from a grid of costs. For each point the first leader window whose 4 slots are
  all full is measured, 10 windows per point. Two leaders are used: an honest one, and one that charges the units but
  does not compute, which is the worst case for a follower.
- The rule for the cost, written before the first run: a cost fits if, at each of the 4 positions of the leader
  window, the follower's median replay time is at most 7.0 ms above that of empty slots at the same position. 7.0 ms
  is the largest excess that pull request 695 accepted. The result is the lowest cost of the grid that fits with the
  honest leader, with every higher cost fitting too. After a pilot run a second rule was added, which compares the
  worst slot of the window with one median over all empty slots, as pull request 695 does. This is the change named
  above.
- Controls: plain arithmetic that fills the account must fit. `Bn254X5` at today's cost must not. The secp256r1
  multiplication at the starting cost (7,500) and at the final cost (9,000) of pull request 695 shows how this
  machine compares with the machine used there.
- The validator build is first checked against the 96 vectors and the chained value.

## What it will not show

- Two validators on 3 or 4 cores each of one 8-core virtual machine, on loopback. Pull request 695 used ten 32-core
  machines on a network.
- Transactions reach the leader through RPC, so a block is not full from the start of a slot.
- One machine type and one client's validator (Agave). Firedancer's hash is not run inside a validator. A cost that
  both clients share has to cover the slower one.
- The machine is not the one of pull request 695, so costs in units do not carry over without scaling.
- No search for the slowest inputs.

## Repeat it

Not possible from this folder yet. The load program, the harness, the scripts and the test-only patch are to be added
with the logs of the new run.

[pull request 695]: https://github.com/solana-foundation/solana-improvement-documents/pull/695
