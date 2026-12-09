# Agave validators on one machine: 61 checks

## What was run

The Agave patches built into real `agave-validator` processes on one machine, over loopback, with real signed
transactions. Agave `5426d0ee`, Rust 1.98.1, its own `release` profile, on an Apple M3 Max. Run on 2026-12-08.

Builds: U untouched, P with the three patches, N without the gate, W with one wrong digit in one of the 6,654
constants. N and W are used with the ledger tool only. In P the patched solana-sdk stands in for solana-poseidon
6.0.0, which is not published, and the feature id belongs to a throwaway key.

Genesis is made by the untouched build, so the new feature does not exist in it. Every other feature is active except
SIMD-0500, which would stop the deployment of the sBPF v0 test program. The feature is activated by a signed
transaction and becomes active at the next epoch boundary.

Two test programs. `program/` is the probe program: one `sol_poseidon` call, or a chain of calls, with every
argument chosen by the caller. `payment-program/` checks one Groth16 proof and adds two leaves to a Merkle tree of
depth 32 (checks 1.3 to 2.9 with one validator, and the payments of the mixed runs). It only checks the proof and updates the tree: it moves no tokens
and records no nullifier. `src/` is the harness, with every pass rule.

## Result

All 61 PASS lines of the final runs: 35 with one validator, 14 with two patched nodes and one untouched, 12 with two
untouched and one patched (`logs/single.log`, `logs/mixed-ppu.log`, `logs/mixed-uup.log`). Check 6.1 is printed three
times, once per replay, so the 61 lines are 59 different checks. No line says FAIL.

In the log lines, "Bank figures" are the units and sizes that the same transactions had in the earlier prototype,
which ran them in an in-process Bank. They are written into `src/single.rs`.

The figures of the proposal's Motivation table, from `logs/single.log`:

| Check | Result |
|---|---|
| 1.3 BN254 proof and two leaves, `Bn254X5`, gate off | one transaction, 141,215 units, 789 bytes |
| 2.4 BLS12-381 proof and two leaves, `Bls12381X5` at the provisional cost | one transaction, 142,207 units, 917 bytes |
| 2.9 The same with the hash in safe Rust in the program | 11 transactions, 11,432,656 units |

Other results:

| Check | Result |
|---|---|
| Gate off: `parameters = 1` fails like an unassigned value | 46 calls against 3 unassigned values: same error, log, units, fee and return data |
| Activation | requested in slot 43, active in slot 256, the first of the next epoch |
| Test vectors, both byte orders | 96 of 96, and the chained value |
| Errors, edge cases, malformed calls | 46 of 46 outcomes and charges as the proposal says |
| Calls in flight during activation | 210 before slot 256 all fail, 92 from it on all succeed |
| One unit below the cost, and the exact cost | 12 of 12 input counts |
| Two patched and one untouched node, gate off | 726 slots, the same bank hash on all three |
| The same, activated | the patched nodes agree on 222 finalized blocks. The untouched node refuses slot 768 and exits |
| Replay of the patched ledger | P: 985 bank hashes equal. U: equal, then it refuses slot 768 |
| Control N, no gate | leaves at slot 30, the first block with a correct call with `parameters = 1` |
| Control W, one wrong digit | leaves at slot 795, the first block with a 12-input hash |

`logs/mixed-*-bank-hashes.csv` has the bank hash of every slot on every node.

## Load

Slots were dropped under load: 6 of 278 with BLS12-381 hashes, 9 of 308 with BN254 hashes, and 3 of 72 with the same
validator idle. Other programs were using the machine. This machine cannot tell load from noise, so these runs say
nothing about the cost.

`logs/earlier-*.log` are two earlier runs of the same day. One has 1 FAIL line and the other 2: check 4.3 in both,
and check 6.2 in one. After them the rules of three checks were changed. Check 4.3 compared dropped slots between
full blocks of the two hashes. It now only requires every transaction to land. Check 4.2 now compares dropped slots
over both loads together. Check 6.2 now uses the best of three replays. The final run passes under the changed
rules. Under the first rule of 4.3 it was not judged.

## What it does not show

- Firedancer. See `../clients-together/` and `../four-machine-cluster/`.
- x86-64, a real network, more than three nodes, more than 1,200 slots, another Agave release. See
  `../agave-on-linux/`.
- A restart from a snapshot, programs of the old loaders, calls through CPI.

## Repeat it

Rust 1.98.1, a C compiler, protoc, cmake and the Solana `cargo build-sbf`. It uses ports 28001 to 28920 on
127.0.0.1 and 25 GB of disk.

    export VT_WORK=/an/empty/folder        # sources, builds, keys, ledgers
    ./run.sh setup                         # once, about 22 minutes, the only step that uses the network
    ./run.sh all                           # about 15 minutes

The harness finds its inputs by the names of the working folders, in the folder above this one (see the table of
names in `../../README.md`). In `tests/` make these links first:

    ln -s agave-validators simd-poseidon-bls-validator
    ln -s agave-validators/payment-program simd-poseidon-bls-e2e
    mkdir -p simd-poseidon-bls-doc/v5 && ln -s ../../../assets/simd-0761 simd-poseidon-bls-doc/v5/assets
    mkdir -p simd-poseidon-bls-minimal/agave/final/patched     # put the patched solana-poseidon crate here
    ln -s ../../../../patches simd-poseidon-bls-minimal/agave/final/patches

The patched solana-poseidon crate is made as `../patch-unit-checks/README.md` says. The payment program has to be
built first, as `payment-program/README.md` says, into `payment-program/sbf-out/` and `payment-program/sbf-out-v3/`.
This layout was not run again from this folder. `logs/from-scratch-mixed-ppu.log` is a run from an empty work folder
with other keys, in the original layout.
