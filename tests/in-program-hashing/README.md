# In-program hashing: what the hash costs without a syscall

## What was run

A two-input Poseidon hash over the BLS12-381 scalar field, with the proposal's constants, written as program code and
measured in compute units. First with what programs can use today, then with three proposals that are not active
on any cluster.

The bar: a payment of one Groth16 proof and 32 hashes fits one transaction of 1,400,000 units only if a hash costs at
most 40,092 units, with 117,055 units for the proof check.

| Folder | What it is |
|---|---|
| `plain-rust/` | Nine variants in plain Rust, safe and unsafe, built for sBPF v0, v2 and v3. `table.txt` has every figure |
| `gen/`, `modexp-program/` | The hash built on `sol_big_mod_exp` of SIMD-0529: a generator, a simulator, a bound check, and the generated program |
| `multi3-program/` | A port of the plain Rust code to `sol_multi3` of SIMD-0645. `consts.rs`, `fe29.rs` and `vol.rs` are unchanged copies. The port changes `fe52.rs`, `fe64.rs` and `lib.rs` and adds `wide.rs` |
| `vector-poseidon/` | The hash on the vector instructions of pull request 714, for two versions of its text |
| `agave-runner/`, `fd-runner/` | Runners that call each client's VM directly |

## Result

| Tool | Status on 2026-12-08 | Units per hash | Transactions per payment | Log |
|---|---|---|---|---|
| Plain safe Rust, sBPF v3 | usable today | 353,612 for one hash | 11, also run on validators in `../agave-validators/` | `plain-rust/table.txt` |
| Plain unsafe Rust, sBPF v3 | usable today | 305,695 | 8 for the 32 hashes alone | `plain-rust/table.txt` |
| Plain unsafe Rust, sBPF v2 | not checked whether sBPF v2 can still be deployed | 243,276 | 7 for the 32 hashes alone | `plain-rust/table.txt` |
| SIMD-0529 `sol_big_mod_exp` | status Idea, implemented in both clients behind a feature, active nowhere | 38,400, and 38,417 in a chain | 1, computed: about 1,346,600 units | `logs/agave-m1.log`, `logs/fd-m1.log` |
| Vector instructions, current text of PR 714 | open pull request, prototypes only | 43,364 | 2 | `logs/vector-poseidon-m1.log` |
| Vector instructions, first-draft set with a 52-bit multiply-add | not among the 36 operations of the text since commit `6825b8a` of 2026-12-02 | 31,217 | 1 | `logs/vector-poseidon-m1.log`, `logs/vector-prototype-tests-pinned.log` |
| SIMD-0645 `sol_multi3`, a port | status Draft. Run here in Firedancer only | 292,202 for one hash, 290,490 for each further hash in a chain, an upper bound | 8 | `logs/fd-multi3.log`, `logs/fd-multi3-cases.log` |

How the figures of two rows are derived. SIMD-0529: 38,400 is the run of one hash minus the empty call, 38,575 - 175
in Agave and 38,472 - 72 in Firedancer. 38,417 is (1,267,920 - 175) / 33, rounded. The payment figure is 117,055 +
175 + 32 x 38,417 = 1,346,574. `sol_multi3`, variant v5s-m3: 292,486 - 284 for one hash, and 582,976 - 292,486 for
the second. `logs/simd-status.log` counts one line of the head text of pull request 714 that still matches the
search for a 52-bit or high multiply. That line was not inspected.

So today no active tool reaches the bar. It would be reached if SIMD-0529 were activated at its current costs, or if
pull request 714 got a wide multiply back.

Checks behind the SIMD-0529 row:

- Agave `5426d0ee` and Firedancer `63597192`, both untouched, charge the same units: 38,400 for one hash, in Agave's
  interpreter and JIT and in Firedancer's VM.
- The hash is 461 calls of the syscall. `gen/src/bounds.rs` proves for all inputs below 2^256 that each call returns
  the intended integer (`logs/gen.log`). A control that lowers one operand is caught by the bound check and by none
  of the sampled checks (`logs/gen-weakd.log`). A control that changes one round constant is in `logs/gen-mut.log`,
  and `logs/gen-checks.log` has the exit status of the three generator runs.
- 30 input pairs pass in both clients, and a workspace built from one changed constant fails all 30 (`logs/cases.log`).
- With the feature gate closed the program stops at its first call. `agave-ledger-tool program run` builds its
  context with every feature off, so the program stops at its first call there too (`logs/agave-ledgertool.log`,
  `scripts/run-agave.sh`). `agave-runner/` does the same steps with a chosen feature set.
- 94 percent of the units are SIMD-0529's charges. A rise of more than 4.6 percent in those charges puts the hash
  over the bar.
- The program keeps its constants and work buffers in one writable account of 104,712 bytes.

Status lines of the proposals are in `logs/simd-status.log`, and the feature accounts on the public clusters in
`logs/feature-status.log`.

## What it does not show

- Nothing here ran in a validator or as a transaction. The runners call each client's VM directly. The vector code
  ran in the prototypes' interpreters only.
- The one-transaction payments are computed, not run.
- That each intended integer is the right field element is checked at every round on 206 input pairs (the 4 of the
  vector file, 2 more edge pairs and 200 random ones), not proven.
- The SIMD-0529 design, its generated assembly and the vector code are one attempt each, and nobody else has
  reviewed them. A cheaper design may exist.
- `sol_multi3` ran in Firedancer only, and its row is a port of older code, so an upper bound.
- Worst-case inputs, big-endian inputs, and the cost of turning each sibling of a Merkle path into the digit form
  the vector code needs.

## Repeat it

On a Mac or Linux with Rust 1.98.1 (`cargo +1.98.1`), `cargo-build-sbf` and platform-tools v1.58. `build-modexp.sh`
and `gen-checks.sh` read the constants and the vectors from `simd-poseidon-bls-doc/v5/assets` in the root of this
repository. Make that link first (`mkdir -p simd-poseidon-bls-doc/v5 && ln -s ../../assets/simd-0761
simd-poseidon-bls-doc/v5/assets`). Both scripts build with `--offline`. Remove that flag unless the crates are
already in cargo's cache.

    plain-rust/run.sh --allow-missing-prototype   # builds the nine variants and rewrites table.txt and results.log
    scripts/build-modexp.sh              # the generator and its checks, then the SIMD-0529 program and its workspace
    SUF=-mut scripts/build-modexp.sh --mutate 7    # the control workspace that the next script and run-cases.sh use
    scripts/gen-checks.sh                # the generator alone, with the two controls
    scripts/build-multi3.sh

`plain-rust/` compares its constants with an earlier prototype folder and its figures with an `archive/` folder of
earlier runs. Neither is included. A new run with `--allow-missing-prototype` therefore says NOT COMPARED in its
PARAMS, BASELINE and TRIAL lines, and its `table.txt` differs from the one here in those lines. This was not run
again from this folder. The names `poseidon-bls-tuned-spike` and `simd-poseidon-bls-spike` in `table.txt`,
`results.log` and the sources are `plain-rust/` and that earlier prototype.

The line `RUST-ONLY ok` of `plain-rust/results.log` comes from `rust_only_check` in `plain-rust/xtask/src/main.rs`,
which fails the run if the folder holds a file in another language: a house rule of that test folder, not evidence.

On Linux x86-64 with gcc 13.3.0: copy this folder to `~/in-program-new-tools`, with the `bin/` folder made by the
steps above. Copy the two files of `../../assets/simd-0761/` into `~/in-program-new-tools/assets/`. Clone Firedancer
to `~/shared/firedancer/U`. Then:

    scripts/build-agave-runner.sh        # clones Agave 5426d0ee and builds agave-runner against it
    scripts/build-fd-runner.sh           # copies Firedancer 63597192 and adds fd-runner/test_ipnt.c
    scripts/run-agave2.sh m1 bin/poseidon-bls-modexp.so bin/workspace.bin bin/expected-chain-le.txt
    scripts/run-fd.sh m1 bin/poseidon-bls-modexp.so bin/workspace.bin bin/expected-chain-le.txt bin/consts-modexp.rs
    scripts/run-cases.sh
    scripts/run-fd-multi3.sh; scripts/run-fd-multi3-cases.sh
    scripts/run-vector.sh; scripts/run-vector-prototype-tests.sh; scripts/simd-status.sh

Each script's header gives its arguments. The files under `bin/` are the ones `build-modexp.sh` writes. The built
programs and the workspace file are not included.

Notes on the logs:

- `logs/timing-m2.log` has the time per charged unit of the SIMD-0529 program on machine 2.
- `logs/build-fd-runner.log` ends with an `ls` error, because the script lists a path without the gcc version. The
  link step before it succeeded. The binary is at `build/native/gcc/13.3.0/unit-test/test_ipnt`.
- `logs/feature-status.log` was made by hand with `getAccountInfo` calls to the three public RPC endpoints named
  in it.
- `logs/agave-m1-run1.log` is a second run of `logs/agave-m1.log`, with the same units.
- `vector-poseidon/results-mac-original.log` is the same program on the Mac, in its earlier folder, with the same
  units.
- `vector-poseidon/src/main.rs` differs from the file that ran in its header comment only. So its SHA-256 is not the
  `bf384f2c...` that `logs/vector-poseidon-m1.log` prints. The other sources match the log.
