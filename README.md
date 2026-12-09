# Evidence for SIMD-0761: Poseidon syscall for the BLS12-381 scalar field

This folder holds what a reviewer needs to check the claims of the proposal in `proposal.md`: the patches for two
validator clients, the constants and test vectors, the fixtures, and for each test the scripts, the key logs and a
short README.

Everything here is a draft. The feature key in the patches is a placeholder. The compute cost is not set.

The tests ran on 2026-12-07 and 2026-12-08. The patches were applied and counted again on 2026-12-09
(`patches/logs/`), and the payment test program was built again that day
(`tests/agave-validators/payment-program/rebuild.log`). The bases are Agave `5426d0ee` (head of `master`) and
Firedancer `63597192` (head of `main`) as they were on 2026-12-07, before newer commits landed that day, and
solana-sdk `916c242f`. Some tests also used Agave v4.5.0-rc.1 or the published Agave 4.4.2 crates. Each test README
says which.

The number 0761 is that of pull request 761 of `solana-foundation/solana-improvement-documents`, which was opened
and closed on 2026-12-08. `proposal.md` is a later draft than the file in that pull request. A new pull request
would get another number.

## What is here

| Path | What it is |
|---|---|
| `proposal.md` | The proposal text these files belong to |
| `assets/simd-0761/` | The normative constants file, the 96 test vectors, the procedure that makes the constants, `SHA256SUMS` |
| `patches/` | The patches for Agave, solana-sdk and Firedancer, with line counts and `SHA256SUMS` |
| `fixtures/` | 398 syscall fixtures in the format of `firedancer-io/test-vectors`. No block fixture |
| `tests/patch-unit-checks/` | Unit checks of each patch alone, and library timings on two Linux machines |
| `tests/agave-validators/` | Patched Agave validators on one machine: 61 check lines, the figures of the Motivation table, and the payment test program behind them |
| `tests/clients-together/` | Agave and Firedancer in one cluster, and each replaying the other's ledger |
| `tests/fuzzing/` | Both clients' conformance libraries compared call by call, with a model written from the text |
| `tests/four-machine-cluster/` | Three Agave nodes and one Firedancer node on four machines, through activation |
| `tests/agave-on-linux/` | Agave on x86-64: snapshots, old loaders, CPI, forks, a rolling upgrade, its own test suite |
| `tests/authors-script/` | The Poseidon authors' own scripts, run unchanged, against the constants and round numbers |
| `tests/in-program-hashing/` | The hash written in program code, with and without proposed new instructions |
| `tests/alternative-tree-designs/` | Tree designs that need no syscall, built and measured |
| `tests/price/` | The method of the price test. Its result is pending |

Each test README says what was run, the result, what it does not show, and how to repeat it.
`tests/price/README.md` has the method only.

`.gitleaks.toml` lists six bank hashes of the logs that a secret scanner reports because they contain the letters
"key". With it, `gitleaks detect --no-git --source .` reports no leaks.

## Where each claim of the proposal can be checked

| Claim | Where |
|---|---|
| The constants file has SHA-256 `1b3deaa9...f4bf` and is the output of the authors' script, run unchanged | `assets/simd-0761/SHA256SUMS`, `tests/authors-script/logs/vm/compare.log` |
| Round numbers 8 and 56 (width up to 5), 8 and 57 (above) | `tests/authors-script/logs/vm/rounds.log`, `tests/authors-script/logs/vm/history-runs.log` |
| The 96 vectors and the chained value, in both patches | `tests/patch-unit-checks/agave/logs/check.log` [1] and [5], `tests/patch-unit-checks/firedancer/logs/fdhash.*.log` [a] and [h]. The model written from the text gives the same: `tests/fuzzing/logs/official-and-selftest/selftest.log` |
| Motivation table: 141,215 units, 11 transactions and 11,432,656 units, 142,207 units | `tests/agave-validators/logs/single.log`, checks 1.3, 2.4 and 2.9. The program is in `tests/agave-validators/payment-program/` |
| Order of checks and edge cases, the same in both clients | `tests/fuzzing/`, `tests/clients-together/` |
| An output placed after a writable account's data grows that account | `tests/fuzzing/README.md`, "What went against the text" |
| No differing bank hash between patched nodes of both clients | `tests/clients-together/logs/agave-ledger6/`, `tests/clients-together/logs/live5/`, `tests/four-machine-cluster/logs/out/` |
| A node without the gate, or with a wrong constant, leaves the chain | the control rows of the same two tests |
| An address that sBPF v3 does not map (`0x700000010`) | `tests/agave-on-linux/README.md`, item 3 |
| Alternatives 1 and 2: units per hash in program code | `tests/in-program-hashing/` |
| Alternatives 3 to 6: proof-set root, queue, forest, SHA-256 tree | `tests/alternative-tree-designs/` |
| Round numbers of published instances and libraries, attack reach | `tests/authors-script/logs/`: `history.log`, `compat.log`, `reach.log`, `papers-quotes.log` |

Not backed by a log in this folder:

- The timings in "Compute Cost" (24.5, 33.0 and 103 microseconds inside a validator, and the factors derived from
  them). They come from a first run of the price test, which is being run again. See `tests/price/README.md`.
  Library timings from an earlier run are in `tests/patch-unit-checks/timings-new-inputs/`. "The faster of the two
  as a library" rests on them.
- Sums and ranges that the proposal computes from logged figures, such as "about 167,000 to 218,000 units" and
  "under about 40,000 units", which also uses the limit of 1,400,000 units for one transaction.
- The papers themselves. `tests/authors-script/logs/papers.log` lists each one with a checksum, and
  `papers-quotes.log` beside it has the passages relied on. Two sentences of "Security Considerations" rest on no
  quoted passage and no log: that the Poseidon paper makes its claim for a sponge that keeps another state element,
  and that generic collisions take about 2^127 hashes.
- A block fixture for activation at an epoch boundary, which the proposal asks for. See `fixtures/README.md`.
- The quotation in "Motivation", "there is no Poseidon syscall for the BLS12-381 scalar field". No copy of its
  source is here. It is line 9 of `cryptography/bn254-to-bls12-381/poseidon/README.md` of
  `solana-foundation/program-examples` at commit `afbb92d6`:
  <https://github.com/solana-foundation/program-examples/blob/afbb92d6a6d00b94e240cc0cc1d1985474a6c8d2/cryptography/bn254-to-bls12-381/poseidon/README.md>.
  What that example's hash does is in `tests/authors-script/logs/compat.log`, part 1.
- "Several public payment pools hash their tree with `Bn254X5`." No file here names or examines one.
- What the proposal says other documents contain: SIMD-0709 at commit `3d3175e` and its step 4, SIMD-0388 leaving
  Poseidon out, SIMD-0129, SIMD-0359, the 9,000 units and the cluster calibration of pull request 695, and
  Discussion 569. The proposal links each one. Only status lines of SIMD-0388, 0529, 0565 and 0645 and of pull
  request 714 are here, in `tests/in-program-hashing/logs/simd-status.log`.
- "The published Poseidon2 instances for this field differ from each other." No file here compares them.
- "The error of an abort does not enter the bank hash." No log in this folder tests that.

## The machines

| Name in the logs | What it is |
|---|---|
| the Mac | Apple M3 Max, arm64, macOS |
| machine 1 | Linux x86-64 cloud virtual machine, AMD EPYC 7B13, 64 threads, 256 GB. Several tests shared it at the same time |
| machine 2 | Linux x86-64 cloud virtual machine, AMD EPYC 9B14 (Zen 4), 8 cores, 16 threads. Used for timings |
| machines 3 to 6 | Four Linux x86-64 cloud virtual machines, AMD EPYC 7B13, 32 threads, 128 GB each, in three zones of one region, on one private network |
| the two timing machines of `tests/patch-unit-checks/` | Linux x86-64 cloud virtual machines, AMD EPYC 9B14 (Zen 4) and Intel Xeon Platinum 8481C (Sapphire Rapids), used on 2026-12-07 |

All Linux machines ran Ubuntu 24.04 and were virtual machines of one cloud provider. The kernel string in some logs
names it. No dedicated server was used, so no timing here is from a machine known to be quiet.

## How the files were prepared

- Logs are copies of what the tests wrote, after the replacements listed here. Scripts and sources are as they ran,
  with these exceptions: comments that named working notes or other folders were reworded; a few source lines that
  included a file of another working folder now name its copy in this repository (`tests/agave-validators/src/main.rs`,
  `tests/clients-together/harness/src/main.rs`, `tests/alternative-tree-designs/batch-proof/`); a dummy e-mail
  address in `tests/clients-together/build-fd.sh` is now `none`; one type of the payment test program was renamed.
  `tests/agave-on-linux/README.md` names code that was written after its runs and never run. The tests ran patch 1
  without the pinned bank hash line that the published patch 1 has (`patches/README.md`).
- Home folders are written `~`, the login name is `user`, and host names are `machine-1` to `machine-6`. Temporary
  build folders are written `<work>`.
- Addresses `192.0.2.x` stand for the private addresses of machines 3 to 6. Addresses `10.77.0.x` and `10.187.x.x`
  are made by the test scripts themselves, on dummy interfaces and in network namespaces of one machine.
- A few log lines were changed by hand: descriptive lines in
  `patches/logs/apply-and-count.log`, notes in `tests/patch-unit-checks/agave/logs/instructions.log`, one line of
  `tests/agave-on-linux/logs/big-b6-test.txt`, two header lines of `tests/authors-script/logs/reach.log` (the program
  was run again), and three control bytes in `tests/authors-script/logs/papers-quotes.log`.
- Every key was made for a test and thrown away. No key file is in this folder. The long base58 strings in the logs
  are public keys, bank hashes and transaction signatures.
- Eight large text files are stored with gzip: four tables of the four-machine run, two logs of the fuzzing test and
  the two `txs.tsv.gz` of the cluster runs. The other 28 `.gz` files were written by
  `tests/clients-together/pack-logs.sh`.
- Built programs, libraries and other build output are left out. Each README says how to build them.
- Logs of earlier forms of the Firedancer diff, which are not published, are left out
  (`tests/patch-unit-checks/README.md`, "The other logs").
- Node logs of the four-machine run (about 190 MB compressed) and the per-transaction tables of the earlier cluster
  runs are left out for size. The tables derived from them are here.
- Full third-party listings were cut down: Firedancer's event test server is kept as a diff
  (`tests/clients-together/events/events.diff`), and the three coverage listings of source files in
  `tests/fuzzing/logs/coverage/` are cut to the functions concerned: `SyscallPoseidon` of Agave's
  `syscalls/src/lib.rs`, the three public functions of Firedancer's `fd_poseidon.c`, and the counted lines of
  solana-sdk's `poseidon/src/lib.rs`.

## Names of the working folders

Scripts expect the layout of the working folders they ran in. They do not run from this folder as it is. Each test
README says which links or copies to make. This table gives the names that scripts, sources and logs use:

| Name in scripts and logs | Here |
|---|---|
| `simd-poseidon-bls-minimal/agave/final/patches`, `~/agave-edge/patches` | `patches/` |
| `simd-poseidon-bls-minimal/agave/final`, `simd-poseidon-bls-minimal/firedancer/final` | `tests/patch-unit-checks/agave/`, `tests/patch-unit-checks/firedancer/` |
| `.../patched/solana-poseidon`, `vendor/solana-poseidon`, `~/authors-script/patched-solana-poseidon` | the patched solana-poseidon crate. `tests/patch-unit-checks/README.md` says how to make it |
| `simd-poseidon-bls-doc/v5/assets`, `~/assets` | `assets/simd-0761/` |
| `simd-poseidon-bls-validator` | `tests/agave-validators/` |
| `simd-poseidon-bls-e2e` | `tests/agave-validators/payment-program/` |
| `simd-poseidon-bls-coverage/clients-together`, `~/clients-together` | `tests/clients-together/` |
| `~/fuzz` | `tests/fuzzing/` |
| `~/rc`, `~/scripts`, `~/harness`, `~/builds`, `~/program` | `tests/four-machine-cluster/` |
| `~/agave-edge` | `tests/agave-on-linux/` |
| `~/authors-script` | `tests/authors-script/` |
| `~/in-program-new-tools` | `tests/in-program-hashing/` |
| `poseidon-bls-tuned-spike` | `tests/in-program-hashing/plain-rust/` |
| `~/in-program-tricks`, `in-program-tricks` | `tests/alternative-tree-designs/` |
| `~/afinal`, `~/t-up`, `~/t-agave` | build folders on the two timing machines of `tests/patch-unit-checks/` |
| `simd-poseidon-bls-spike`, `ext/spike-vendor` | an earlier prototype of the patches, not included |
| `~/shared/agave/{U,P,N,W}`, `~/shared/firedancer/{U,P,N,W,C}` | the builds on machine 1: untouched, patched, and the controls |

The builds have one-letter names in every test. U is the untouched client. P has the patches. N is P without the
gate. W is P with one wrong digit in one constant. C, for Firedancer only, charges one unit less. N, W and C are
controls: a test passes only if each of them is caught.

## Licence

Apache-2.0, see `LICENSE`, for everything the author wrote. The patches, the diff in
`tests/clients-together/events/` and the coverage listings contain code of Agave, solana-sdk and Firedancer, which
carry the same licence. `tests/patch-unit-checks/agave/checks/paramgen/` is a port of scripts of the Poseidon
authors' repository `hadeshash` (MIT licence, Copyright (c) 2019 Graz University of Technology), and the logs of
`tests/authors-script/` quote lines of it. The licence of that repository is copied unchanged, from its commit
`208b5a16`, to `tests/patch-unit-checks/agave/checks/paramgen/LICENSE-hadeshash`. The passages in `tests/authors-script/logs/papers-quotes.log` are short
quotations and belong to their authors. The 398 fixtures are in the format of `firedancer-io/test-vectors`. Their
contents were made by the fuzzing test.
