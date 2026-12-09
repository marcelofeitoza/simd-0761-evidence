# Fuzzing: Agave and Firedancer compared call by call

## What was run

Each client ships a conformance library with the entry point `sol_compat_vm_syscall_execute_v1`, the one the shared
fixtures of `firedancer-io/test-vectors` use. Both run the real syscall function in a real VM memory map. The driver
`pfuzz/` loads both libraries in one process, gives them the same call, and compares the effects field by field:
error, return value, compute units left, and hashes of the heap, the stack, the read-only data and every input
region.

A third opinion comes from a model (`pfuzz/src/model.rs`, `refhash.rs`, `mem.rs`). It follows "Order of Checks" step
by step and hashes with constants it makes itself from the constants procedure. The hash and the order of checks
come from the proposal's text only. The memory rules come from the runtime, so there the model is not independent of
Agave.

Clients: Agave `5426d0ee` with patches 1, 2 and 3, Rust 1.99.1. Firedancer `63597192` with its diff, gcc 13.3. Linux
x86-64, AMD EPYC 7B13 (machine 1).

Two configurations of the harnesses:

- Official: the harnesses as shipped. Both report every Poseidon error as -1, and both drop account and instruction
  data after an abort (Agave's only when `virtual_address_space_adjustments` is on, which Firedancer always has).
- Detail (`harness-patches/agave-detail.diff`, `fd-detail.diff`): two small changes per client, in harness code only.
  It reports the two Poseidon errors apart and keeps the input regions after an abort.

## Result

37,230,537 calls were compared three ways, with 0 differences. Another 2,000,000 compared Agave with the model only.

| Check | Result | Log |
|---|---|---|
| The 7,576 syscall fixtures of test-vectors `ff69ca2f`, patched clients | Agave 7,576 pass, Firedancer 7,576 pass | `logs/official-and-selftest/` |
| The model: constants file, 96 vectors, chained value, one known BN254 hash | all equal | `logs/official-and-selftest/selftest.log` |
| Random run 1, official harnesses, seeds 100 to 115 | 16,000,000 calls, 0 differences | `logs/random-r1/total.txt` |
| Random run 2, detail harnesses, seeds 200 to 207 | 8,000,000 calls, 0 differences | `logs/random-r2/total.txt`, `stats.txt` |
| Every budget from 0 to the cost plus 1, 0 to 13 inputs, both sets, both byte orders | 186,904 calls, 0 differences | `logs/sweeps/budget.log` |
| Sweeps of `parameters` and `endianness`, gate on and off | 1,283,361 calls, 0 differences | `logs/sweeps/params.log` |
| Coverage-guided run (libFuzzer), 8 workers, 1 hour | 9,720,174 executions, no difference saved. The 7 files in the crash folder are slow-unit notes: replayed alone each takes 0 to 2 ms (`slow-units-replay.log`) | `logs/libfuzzer/lf2/` |
| Firedancer under ASan and UBSan, replaying recorded calls | 1,440,000 calls, all equal, 0 reports | `logs/sanitizers/asan-summary.txt` |
| Firedancer under MSan, two sets of four replays, stopped by hand after about an hour, before their limits | 70,000 calls equal at the last progress lines (47,000 and 23,000), 0 reports. These logs have no final line and no exit status | `logs/sanitizers/msan-summary.txt` |
| Memory-mapping features on and off, Agave against the model | 2,000,000 calls, 0 differences | `logs/agave-memory/` |
| 17 planted errors (12 in Firedancer, 5 in Agave), 8 seeds each | all 17 found by every seed, after 1 to 2,919 calls | `logs/detect/` |
| 5 of the planted errors per client, given to libFuzzer with an empty corpus | all 10 found, after 2 to 511 s | `logs/detect-lf/` |
| 5 planted memory errors, one per sanitizer check | each reported by its own sanitizer | `logs/sanitizers/san-controls/`, `controls/sanitizer-control-*.diff` |
| 398 fixtures made and run by each client's own runner | all pass on both patched clients | `logs/fixtures/` |

The total of 37,230,537 is 24,000,000 random calls, 9,720,174 from libFuzzer, 1,470,265 in sweeps, 1,440,000
records for the sanitizers, and 600,098 in fixture and coverage runs.

The planted errors are in `controls/`: a wrong digit in a constant, no range check, a range check off by one, a cost
one unit too high, five changes to the order of checks, a missing gate, `parameters` compared on 32 bits, an output
written when the call returns 1, and 56 partial rounds where 57 belong. `controls/mutants-agave.log` is the first
build of the Agave controls: the cost control did not compile, and its last line compares the restored tree with an
older library, `agave-detail.so`. `controls/mutants-agave2.log` is the second build of the cost control, as in
`scripts/mutants.sh`. There the restored tree gives the same library as `agave-detail2.so`.

Line coverage of the patched code is in `logs/coverage/`. In Firedancer's syscall function 49 of 50 lines ran, and the
50th is a declaration (`fd-sol_poseidon.txt`). Not run in `fd_poseidon.c`: the NULL, count and empty checks that the
earlier steps of the syscall exclude, and `fd_poseidon_bls12_381_init`, which the syscall does not call
(`fd-functions.txt`, `fd-fd_poseidon.c.txt`). In Agave's `SyscallPoseidon` every line ran except the cost-overflow
branch, lines 2464 to 2468 (`agave-SyscallPoseidon.txt`). In solana-sdk's `poseidon/src/lib.rs` 55 of 91 lines did
not run: conversions, `hash()` and error mappings that the syscall does not use (`agave-report.txt`,
`agave-poseidon-lib.rs.txt`). The coverage replay ran 200,000
random calls, the budget sweep and 23,413 inputs of the libFuzzer corpus as it stood then. The corpus ended at
31,761 inputs.

`agave-SyscallPoseidon.txt` is cut from the llvm-cov listing of Agave's `syscalls/src/lib.rs`, lines 2435 to 2504.
`fd-fd_poseidon.c.txt` and `agave-poseidon-lib.rs.txt` are excerpts of the llvm-cov listings of two files that the
patches change. The first has the three public functions of `fd_poseidon.c` (source lines 158 to 253), which hold
all 13 lines that did not run. The second has the lines of `poseidon/src/lib.rs` that llvm-cov counts, 91 lines in
11 functions, without the error enum, the doc comments and the test module. The first line of each file says what
it is cut from. `scripts/coverage.sh` writes the full listings.

One control failed. Of the 176 fixtures that turn the gate on with `parameters = 1`, unpatched Agave passes 3
(`logs/fixtures/fixtures-verify-and-control.txt`). See `../../fixtures/README.md`.

## What went against the text

1. An earlier draft said that a call that returns 1 writes nothing. That was incomplete. Step 5 checks the
   output for writing. If `hash_result` lies in the space after a writable account's data, that check grows the
   account with zero bytes, as any write there does, even when the call then returns 1 or aborts. Both clients do
   it the same way, and `Bn254X5` does it today. 17,501 calls in run 2 and 35,013 in run 1 did this. The proposal
   now says so in "Order of Checks" and "Edge Cases".
2. The shared syscall fixtures cannot check everything. Both official harnesses report the two Poseidon errors as
   one code. A Firedancer build that checks `endianness` before `parameters`, built with the official harness, passes
   all 398 fixtures (`logs/blindspot/`), while one wrong constant fails 9 of them. After an abort both harnesses drop
   account and instruction data (Agave's only with `virtual_address_space_adjustments` on), so a fixture cannot show an account that grew in step 5 when the call then aborts.
3. One harness difference is not about the syscall. A fixture that lists one account address twice makes the two
   harnesses disagree. A transaction cannot do that, and the generator gives every account its own address.
   `logs/libfuzzer/artefact-duplicate-address/worker-1.log` is the log of one worker of an earlier libFuzzer run,
   made with an earlier build of the driver. It has 12 DIFFERENCE lines. The log alone does not show their cause:
   the repeated address was found by replaying single inputs, and no log of that is in this folder. The same log
   shows Agave's harness panic with `UnsupportedSysvar` in `svm/src/conformance/setup.rs`, line 59. The cause of
   that panic is not recorded. It did not occur in the final run `lf2`.

## What it does not show

- Programs. The harness calls the syscall function directly. No sBPF program, interpreter, JIT, CPI or
  transaction ran here.
- Block fixtures and activation at an epoch boundary.
- Memory-mapping features off in Firedancer, which has removed those gates.
- Agave under sanitizers. Stable Rust has none.
- Log messages. Both harnesses turn logging off. Error codes were compared, not texts.
- Memory is compared through 64-bit hashes, as the harnesses report it.
- Sizes beyond the generator's range: at most 4 accounts, account data up to 3,000 bytes, heap up to 256 KiB.
- One platform. No timing.
- libFuzzer runs do not repeat call by call. The random runs do: the same seed makes the same calls
  (`logs/repeat-check/result.txt`).

## Repeat it

On a Linux x86-64 machine with Rust 1.98.1 and 1.99.1, clang 18, gcc and protoc. The scripts expect the source trees
in `~/fuzz/src`, this folder's `scripts/`, `pfuzz/` and `fdrun/` in `~/fuzz/`, and write to `~/fuzz/libs` and
`~/fuzz/out`. Below, `L=~/fuzz/libs`.

1. Clone Agave `5426d0ee`, solana-sdk `916c242f`, Firedancer `63597192` and test-vectors `ff69ca2f`. Apply the
   patches. Set solana-sdk's `poseidon/Cargo.toml` to version 6.0.0 and point Agave's `dev-bins/Cargo.toml` at it with
   `[patch.crates-io]`. Build `solana-svm-conformance` and Firedancer's `libfd_exec_sol_compat.so` and save them as
   `$L/agave-official.so` and `$L/fd-official.so`, with the two runners as `$L/agave-test_exec_vm_syscall` and
   `$L/fd-test_sol_compat`. Give Cargo an absolute path to solana-sdk: the path in
   `harness-patches/agave-tree-full.diff` is shortened to `~`.
2. Apply `harness-patches/agave-detail.diff` and `fd-detail.diff`, build again: `$L/agave-detail2.so`, `$L/fd-detail2.so`.
3. `cd ~/fuzz/pfuzz && cargo +1.98.1 build --release --locked`, then
   `pfuzz selftest ../../assets/simd-0761/bls12381_x5_params.txt ../../assets/simd-0761/test-vectors.json`.
4. `scripts/random.sh r1 100 16 1000000 $L/agave-official.so $L/fd-official.so`,
   `scripts/random.sh r2 200 8 1000000 $L/agave-detail2.so $L/fd-detail2.so --detail`,
   `scripts/sweeps.sh $L/agave-detail2.so $L/fd-detail2.so --detail`, `scripts/agave-memory.sh 700 4 500000`.
5. `scripts/build-cov.sh`, `scripts/libfuzzer.sh lf2 8 3600`. Run libFuzzer with `-timeout=0`: Firedancer's library
   traps SIGALRM.
6. `scripts/build-san.sh`, `scripts/emit.sh 300 8 150000`, `scripts/sanitize.sh asan 300 8`,
   `scripts/emit.sh 400 4 60000`, `scripts/sanitize.sh asan 400 4`, `MAX=15000 scripts/sanitize.sh msan 400 4`,
   `scripts/msan-more.sh` (it needs `fdrun-msan-skip`, which is `fdrun.c` built as in `build-san.sh` with
   `-fsanitize=memory`), `scripts/san-controls.sh asan-heap asan-uaf msan-heap msan-stack ubsan`.
7. `scripts/mutants.sh fd digit norange rangeeq price order-len order-endian order-zero order-charge nogate u32 write1 rounds`,
   `scripts/mutants.sh agave digit norange price order nogate`, then `scripts/detect-all.sh` with the same names,
   and `scripts/detect-lf.sh` for the libFuzzer row.
8. `scripts/build-unpatched.sh`, `scripts/fixtures.sh all`, `scripts/blindspot.sh`, `scripts/coverage.sh all`.

`pfuzz one --seed S --index I` prints any single random call in full, with both clients' effects.

Other files:

- `scripts/stats.sh` prints the counts per kind of call of a run. `scripts/build-msan.sh` and
  `scripts/build-agave-cov.sh` are parts of the builds of steps 5 and 6.
- `harness-patches/agave-tree-full.diff` is `git diff` of the Agave tree as built: patches 1 and 3, the path to
  the patched solana-sdk, and the detail change. The feature name `SIMD-0000` in it is the placeholder of patch 1.
  `firedancer-tree-status.txt` and `solana-sdk-tree.stat` are `git status` and `git diff --stat` of the two other
  trees.
- The second line of each `total.txt` ("PROBLEM lines in the seed logs") was added afterwards with
  `grep -c '^PROBLEM'` over the seed logs. The scripts write the first line only.
- `scripts/sighup.sh` and `logs/sighup/` explain a backtrace. The first batch of emit logs for seeds 300 to 307,
  which is not included, held a backtrace from Firedancer's library although the runs finished. Firedancer's
  library installs a handler for SIGHUP and other signals that prints a backtrace and returns. Which signal
  reached those processes was not recorded. The batch was run again, and `logs/sanitizers/records-300-307/` is
  that second batch, without a backtrace.
