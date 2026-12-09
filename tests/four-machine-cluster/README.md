# Four machines: both clients in one cluster over a real network

## What was run

Four Linux x86-64 cloud virtual machines (machines 3 to 6: AMD EPYC 7B13, 32 threads, 128 GB, Ubuntu 24.04) in three
zones of one region, on one private network. The round trip between zones was measured with ping as 0.76 ms. That
output was not kept. One validator on each machine, a quarter of the stake each. Run on 2026-12-08, 18:45 to 23:01
UTC.

| Node | Machine, address in the scripts | Build | Role |
|---|---|---|---|
| A1 | machine 3, `192.0.2.6` | Agave `5426d0ee` with the three patches (P) | voting |
| A2 | machine 5, `192.0.2.3`, "the hub" in the scripts | Agave P | voting. Its machine also ran the traffic generator and the checker |
| AU | machine 4, `192.0.2.4` | Agave `5426d0ee`, untouched (U) | voting, until it refused the first block of the new epoch |
| AUP | machine 4 | Agave P with AU's identity and ledger | AU's replacement after activation |
| FP | machine 6, `192.0.2.5` | Firedancer `63597192` with the diff, the full client, in its production scheduling mode | voting |
| N | machine 3 | Agave P without the three lines of the gate | control, not voting |
| W | machine 4 | Agave P with one wrong digit in one constant of the 12-input hash | control, not voting |

Epochs are 4,500 slots. The genesis sets a slot time of 300 ms (64 ticks of 4.6875 ms). From slot 4,500 on slots took
about 200 ms. Before that they were slower: the first idle window, slots 2,786 to 5,058, averaged 264 ms
(`logs/out/final/report.txt`). The control N left the chain in that slower part. The genesis was made by the untouched Agave, so the new feature is not
in it. It leaves 21 features off: 20 that this Firedancer does not know or implement, and SIMD-0500
(`scripts/deactivate.txt`). The feature was requested by a signed transaction in slot 14,129 and became active at
slot 18,000. Traffic ran until slot 69,465, 3 hours 6 minutes after activation.

Traffic (`harness/`) is 40 transactions a second of 16 kinds: chains and single hashes for both parameter sets, the 96
vectors, the 46 malformed and edge calls, unassigned values of `parameters`, and calls with exact compute limits.
Load windows add 45 transactions a second, each 240 hashes. Each call folds its result into an account, so it reaches
the bank hash.

The classes of the mixed traffic. Before activation every call with `parameters = 1` must fail with
`InvalidParameters`. The table gives the outcome a class must have after activation. Rule 5 of `PASS-RULES.md` and
`harness/src/gen.rs` refer to this table.

| Class | What it sends | Outcome it must have after activation |
|---|---|---|
| `bn-chain`, `bn-chain16` | `Bn254X5`: x = H(n copies of x) three times, n from 1 to 12 in turn, both byte orders; and 16 hashes of 2 inputs | succeeds. The program checks the result against light-poseidon's |
| `bn-call` | one `Bn254X5` hash of random inputs, n from 1 to 12, both byte orders | returns 0, output equal to light-poseidon's |
| `bls-chain`, `bls-chain16` | the same chains with `parameters = 1` | succeeds. The program checks against the reference (arkworks with the proposal's constants file) |
| `bls-call` | one `Bls12381X5` hash of random inputs below r, often above the BN254 modulus | returns 0, output equal to the reference |
| `vector` | the proposal's 96 test vectors | returns 0, output equal to the published one |
| `case1` | the 46 malformed and edge calls from "Order of Checks", "Edge Cases" and the two-fault calls | the outcome the proposal gives: abort with its error, return 1, or the hash |
| `case0` | the same calls with `parameters = 0` | what `Bn254X5` gives |
| `unknown` | `parameters` 2, 3, 4, 255, 2^32, 2^32+1, 2^63+1, 2^64-1 | `InvalidParameters`, always |
| `cu-exact-total`, `cu-total-minus-1` | one call of n inputs, with the smallest limit at which it succeeds, and one unit less | succeeds; fails ("exceeded CUs meter at BPF instruction") |
| `cu-syscall-short`, `cu-syscall-exact` | the limit at which the syscall gets one unit less than its cost, and exactly its cost | fails in the syscall ("Computational budget exceeded"); the syscall succeeds and a later instruction runs out |
| `load-bn`, `load-bls` | the load windows: a chain through all 12 input counts, 20 hashes per count | succeeds |

The ten pass rules were written before the cluster started and were not changed: `PASS-RULES.md`.

## Result

Nine rules pass in full. Rule 5 passes on every transaction that landed (0 unexpected), but one of its clauses was
not met, stated below.

| # | Rule | Result | Log |
|---|---|---|---|
| 1 | Before activation all nodes agree | 17,464 slots frozen by two or more nodes, 12,563 by all four, 0 differ. The control N has 5 mismatch lines at slot 2,035, as rule 10 requires | `logs/out/agreement.txt` |
| 2 | Patched nodes never differ | no slot with two hashes among A1, A2, AUP and FP, and 0 mismatch lines in their logs | `logs/out/agreement.txt`, `logs/out/bank-hashes.csv.gz` |
| 3 | The untouched node leaves exactly at activation | AU agreed on 17,464 slots up to 17,999, computed another hash for slot 18,000 and exited | `logs/out/final/divergence.txt` |
| 4 | Activation by a signed transaction | landed in slot 14,129, and the account reads active since 18,000 on all four nodes | `logs/out/run/activation.txt`, `logs/feature-account-at-end.txt` |
| 5 | Traffic does what the proposal says | 669,401 transactions in 65,340 finalized blocks, 0 unexpected | `logs/out/final/check.txt` |
| 6 | The smallest limit at which a call succeeds is the same for both parameter sets | yes, at all 12 input counts and in both programs | `logs/out/run/cu-*.txt`, `logs/out/final/check.txt` |
| 7 | Missed slots under load | BLS12-381 load 12 of 11,915 slots, BN254 load 20 of 11,806, idle 12 of 12,728 | `logs/out/final/stats.txt`, `logs/out/final/rule7-windows.txt` |
| 8 | Restarts: after SIGKILL, from snapshots taken before and after activation, and U replaced by P | each node froze the same hashes again and reached the tip | `logs/out/run/events.log`, `logs/out/nodes/*/events.log`, `logs/out/run/watch-slots.csv.gz`, `logs/out/bank-hashes.csv.gz` |
| 9 | 100 ms delay and 2 % loss on one machine for 15 minutes | 0 hash differences, and the finalized slot went from 56,067 to about 60,700 | `logs/out/run/events.log`, `logs/out/run/watch-slots.csv.gz`, `logs/netem-qdisc-at-start.txt` |
| 10 | Controls must fail | N refused slot 2,035, the first block with a correct `parameters = 1` call. W refused slot 18,007, the first with a 12-input hash after activation | `logs/out/final/divergence.txt` |

How many slots rule 2 covers. Both counts come from `scripts/merge.sh`, run twice after traffic had stopped and while
the nodes still ran. `logs/out/final/merge.txt` was written at slot 73,139 and counts 70,603 slots frozen by a
patched node. `logs/out/agreement.txt` was written at slot 73,510 and counts 70,971 (`logs/out/merge.out`).
`logs/out/bank-hashes.csv.gz` is that later table: 70,971 slots have a hash from at least one patched node, 70,888
from two or more, and none has two different hashes.

The clause of rule 5 that was not met: "each class at least 100 times before and after". The class `load-bls` was
sent only after activation, so it has no transaction before it. Chains with `parameters = 1` were sent before
activation only as `bls-chain` (3 hashes at one input count, not 240 through all 12), 10,716 times, and all were
refused.

Firedancer does not log the bank hash of the blocks it makes itself. Those cells read `led` in the table. The Agave
nodes replay those blocks and accept them only if their own hash equals the one in the block's footer. From
activation to the last checked slot, 69,465, Firedancer made 11,340 blocks. 8,105 of them carry generator
transactions, 129,821 in all. The three patched Agave nodes froze them (`logs/out/blocks-named.csv`,
`logs/out/bank-hashes.csv.gz`, `logs/out/final/check-slots.csv.gz`).

Time spent executing, per compute unit consumed, on the Agave nodes: 29.3 to 29.9 ns under BLS12-381 load and 35.8
to 36.6 ns under BN254 load, at about 8.5 million units of hashing per block (`logs/out/final/ns-per-unit.txt`). This
does not set the cost.

## What went wrong in the run

1. The cluster halted for 20 minutes, from 19:54:30 to 20:14 UTC, at slot 19,263. A1 was down for the restart of
   rule 8, which left 75 % of the stake. The Firedancer node never received two slots and its repair requests
   expired, so only 50 % could vote. No node reported a different hash. Restarted with incremental snapshots,
   Firedancer voted again and the cluster moved on. Why its repair failed was not found. This was read from the
   Firedancer log, which is not included. `logs/out/run/events.log` has the note written at the time.
2. Later, after a SIGKILL, the Firedancer node did not catch up from a full snapshot: it stayed 570 to 1,530 slots
   behind for 18 minutes and was 1,331 behind when it was killed (`logs/out/run/watch-slots.csv.gz`). Restarted
   with incremental snapshots it reached the tip in 40 seconds. Not explained.
3. The first attempt to start the cluster failed. Firedancer led the first window alone and the Agave nodes went on
   from slot 0. The second attempt used a genesis in which an Agave node leads the first window, and Firedancer
   joined from Agave's snapshot of slot 1,328. So its state before slot 1,329 came from Agave, not from its own replay.
4. The checker first expected the wrong error when an instruction after the syscall runs out of units. It was
   fixed at about slot 2,200, before the measurement windows. No pass rule changed.
5. In the first 8 minutes Firedancer was started five times and killed three times before it booted from an Agave
   snapshot (`logs/out/nodes/FP/events.log`).
6. The first restart of A1 for rule 8b failed because the stopping process still held the ledger lock
   (`logs/out/nodes/A1/agave.out`). It was started again from the same snapshot, and a 15 s wait was added to
   `scripts/snapshot-restart.sh` during the run.
7. A short netem test (100 ms delay, no loss) ran on A1's machine at slot 6,428, inside a BN254 window before
   activation that `logs/out/final/stats.txt` keeps. Rule 7 counts only windows after activation.

No log ties any of these to the proposal.

## What it does not show

- More than one Firedancer node. Two Firedancer nodes never had to agree with each other here.
- An untouched Firedancer, or a Firedancer control build. Those ran in `../clients-together/`.
- A Firedancer restart from a snapshot taken before activation.
- Full blocks, or a search for the slowest inputs.
- CPI and loader v1.
- That a call given exactly its cost leaves 0 units is shown by Agave's log text only.
- Mainnet's feature set, other machines, other releases of either client.
- The rule 7 test treats slots as independent, but missed slots come in leader windows of 4. Counted by window the
  conclusion is the same (`logs/out/final/rule7-windows.txt`).

## Repeat it

Four Linux x86-64 machines on one private network, each with the build packages of Agave and Firedancer, Rust
1.98.1, tmux, jq, rsync, passwordless ssh to each other and passwordless sudo. Addresses `192.0.2.x` in the scripts
and logs stand for the machines' private addresses. The four addresses and the interface name `ens4` are fixed in
the scripts and must be changed.

Where the scripts expect things:

| Path | What must be there |
|---|---|
| `~/scripts` on all four machines | `scripts/` |
| `~/harness` on the machine of A2 | `harness/` |
| `~/builds/agave/{U,P,N,W}` on each machine | the Agave builds of `../agave-on-linux/build.sh` (`~/shared/agave/` there), with `P/feature-keypair.json` |
| `~/builds/firedancer/P` | the Firedancer build of `../clients-together/build-fd.sh` (`~/shared/firedancer/P` there) |
| `~/program/so/probe2-v0.so`, `probe2-v3.so` | the probe program built as in `../clients-together/` (`sbf-v0/probe2.so`, `sbf-v3/probe2.so` there) |
| `~/assets` | `bls12381_x5_params.txt` and `test-vectors.json` of `../../assets/simd-0761/` |
| `~/rc/exclude.txt` | written by hand during the run: the slot ranges left out of rule 7 (`logs/out/run/exclude.txt`) |

1. On the machine of A2: `scripts/first-leader.sh 4500`. It makes throwaway keys and a genesis until an Agave node
   leads the first window, and copies both to the other machines.
2. Start A2, A1 and AU with `scripts/node.sh`. Start FP once the Agave nodes have a full snapshot. The exact
   commands are in `logs/out/nodes/*/events.log`.
3. Build `harness/` with `cargo build --release`. Then `rc ~/rc/gen setup <rpc>`, `rc ... calibrate <rpc> 0`,
   `rc ... gen <rpcs>` and `rc ... watch`. Start the controls N and W before any traffic.
4. `scripts/windows.sh idle bn idle bn`, then `scripts/activation.sh`, `scripts/post.sh` and `scripts/end.sh`. Then
   `scripts/final.sh`, which runs the checker over the whole run, `scripts/merge.sh` and `scripts/report.sh`, and
   then `scripts/collect.sh`, which packs the logs into `~/rc/out`. `logs/out/` is that folder.

The probe program is built from `program/src/lib.rs` as in `../clients-together/` (`program/` is the same source).
Its two built files are not included. The node logs are not included either. Also left out for size: each node's
`frozen.txt` and `replay.txt`, the lists that `scripts/extract.sh` made from the node logs and that
`bank-hashes.csv.gz`, the replay table of `stats.txt` and `ns-per-unit.txt` were computed from, and the generator's
list of sent transactions, the input of the checker. So `agreement.txt`, `stats.txt`, `ns-per-unit.txt` and
`check.txt` cannot be computed again from this folder. `logs/out/extract/*/leader.txt` are the lists `merge.sh` used
to name the leader of each slot.

Four logs were not written by a script:

- `logs/feature-account-at-end.txt`: `getAccountInfo` of the feature address on each node's RPC after the run. The 9
  bytes are the flag 1 and the slot 18,000 as a little-endian 64-bit number.
- `logs/netem-qdisc-at-start.txt` was copied by hand from a terminal. The script's own log stayed on the machine.
- `logs/out/final/rule7-windows.txt`: a leader window of 4 slots counts as missed if any of its slots has no block.
  It was computed from `blocks-named.csv` and `windows.log`. The command was not kept.
- `logs/out/run/sha256-speed.txt`: a SHA-256 speed figure of each machine. The command and the time were not
  recorded. Machine 6, where Firedancer ran, shows a lower figure than the three others. The reason was not looked
  into.
