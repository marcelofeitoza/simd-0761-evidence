# The patches

The code of the proposal for two validator clients. `sol_poseidon` accepts `parameters = 1`, Poseidon x^5 over the
BLS12-381 scalar field, behind a feature gate.

| File | Applies to | What it is |
|---|---|---|
| `1-agave-5426d0ee-gate.patch` | Agave `5426d0eec802b30661120a70fe3d48c7e0518434` | The feature id and its flag, the gate in `SyscallPoseidon`, the pinned bank hash of one runtime test |
| `2-solana-sdk-916c242f.patch` | solana-sdk `916c242ffb0dd7318de6ff6b8996bf13aceb50ae` | `Parameters::Bls12381X5 = 1`, the generated parameter module, the choice of hasher in `hashv`, one test |
| `2-solana-sdk-916c242f.without-the-table.diff` | | Patch 2 for reading: the generated file cut to its first and last lines |
| `3-agave-5426d0ee-bump.patch` | Agave `5426d0ee`, after patch 1 | `solana-poseidon` 5.0.1 to 6.0.0 in two manifests. It builds only once 6.0.0 is published |
| `firedancer-poseidon-bls12381.diff` | Firedancer `63597192773461e98a1aef91fcf36f6db828b91a` | The hash, its generated table, the feature, the syscall change, one unit test |
| `firedancer-poseidon-bls12381.hand-written-only.diff` | | The Firedancer diff without its generated files, for reading |
| `logs/apply-and-count.log` | | Each patch applied to a fresh shallow clone of its base, and counted (2026-12-09) |
| `logs/rustfmt-patch1.log` | | rustfmt on the four files patch 1 touches, with a control (2026-12-09). It ran with rustfmt nightly 2026-01-11 and stable 1.98.1, not the toolchains Agave pins |
| `SHA256SUMS` | | Digests of the six patch files |

The feature id `EqxSSjYTcCk14ue5Q7pZKkgPAxePHJz23kJazY4nqeRU` and the description `SIMD-0000: Poseidon BLS12` are
placeholders, the same in both clients. The description still says SIMD-0000. It is to be changed together with the
feature id. No test signed for the placeholder id. The tests used other feature ids, made for the tests and thrown
away, so that the feature could be activated by a signed transaction: `8EH4jhBKbrA5jEdnUhmUJNuD5T6vUDuhUBkC1o6xfqPc`
on Linux and `8DuFUCtEu3XWTxXiVa2F3XC3wTMVGwp1HuXKHY5UEQN5` in `../tests/agave-validators/`.

## Line counts

Each patch is applied to a fresh shallow clone of its base with `git apply --cached`, then counted with
`git diff --cached -M --numstat`. For Firedancer the log shows `git apply`, `git add -A`, then the same diff against
the base commit. Added plus removed. Comments and blank lines count. All output is in `logs/apply-and-count.log`.

Agave and solana-sdk:

| Patch | Added | Removed | File | Kind |
|---|---|---|---|---|
| 1 | 9 | 0 | `feature-set/src/lib.rs` | hand-written |
| 1 | 1 | 1 | `runtime/src/bank/tests.rs` | hand-written. The value is copied from the test's output |
| 1 | 2 | 0 | `svm-feature-set/src/lib.rs` | hand-written |
| 1 | 3 | 0 | `syscalls/src/lib.rs` | hand-written |
| 2 | 1 | 0 | `poseidon/Cargo.toml` | hand-written |
| 2 | 18 | 4 | `poseidon/src/lib.rs` | hand-written. 8 of the added lines are the test |
| 2 | 921 | 0 | `poseidon/src/bls12381_x5.rs` | generated, new file |
| 2 | 1 | 0 | `Cargo.lock` | written by cargo, not counted |
| 3 | 1 | 1 | `Cargo.toml` | hand-written |
| 3 | 1 | 1 | `programs/sbf/Cargo.toml` | hand-written |

All three: 43 hand-written lines and 921 generated. One new file, 8 existing files touched, and
`Cargo.lock`. The generated file is 495,292 bytes, SHA-256
`2af7508a33792e83108ed3649e128fcbbe5fbf060a03915100c15e26764f6c12`. It is written by
`../tests/patch-unit-checks/agave/checks/tablegen` (`../tests/patch-unit-checks/agave/logs/tablegen.log`).

Firedancer:

| Added | Removed | File | Kind |
|---|---|---|---|
| 1 | 0 | `src/ballet/bn254/Local.mk` | hand-written |
| 5 | 2 | `src/ballet/bn254/fd_poseidon.c` | hand-written |
| 2 | 1 | `src/ballet/bn254/fd_poseidon.h` | hand-written |
| 15 | 0 | `src/ballet/bn254/fd_poseidon_bls12_381.c` | hand-written, new file |
| 4 | 0 | `src/ballet/bn254/generate_poseidon.py` | hand-written |
| 7 | 0 | `src/ballet/bn254/test_poseidon.c` | hand-written |
| 1 | 0 | `src/flamenco/features/feature_map.json` | hand-written |
| 3 | 3 | `src/flamenco/vm/syscall/fd_vm_syscall_crypto.c` | hand-written |
| 12,847 | 0 | `src/ballet/bn254/fd_poseidon_bls12_381_params.c` | generated, new file |
| 11 | 2 | `src/flamenco/features/fd_features_generated.c` | generated |
| 3 | 2 | `src/flamenco/features/fd_features_generated.h` | generated |

44 hand-written lines and 12,865 generated. Both clients together: 87 hand-written lines.

The Firedancer diff is the smallest change that passed the tests. It is not a proposed final layout. The new file
`fd_poseidon_bls12_381.c` renames seven symbols with `#define` and includes `fd_poseidon.c` a second time, and it
sits under `src/ballet/bn254`. The diff also touches lines of the BN254 code: the struct loses its `ark` member and
`fd_poseidon.c` gets `#ifndef` guards. The BN254 results did not change: 480,000 `Bn254X5` hashes through the
patched code equal light-poseidon 0.4.1 (`../tests/patch-unit-checks/firedancer/logs/fdhash.arm64-macos.log`, item
[c], and the same item in the logs of the two Linux machines).

## The pinned bank hash in patch 1

Agave's runtime test `test_bank_hash_deterministic_with_stakes_cache` pins the bank hash of a genesis that holds
every feature account. Its own comment says that adding or rekeying a feature requires updating the expected hash.
Patch 1 adds a feature, so it changes that value from `9f3U1RDhJVFbZeTAn6UvE6KsaJBmLfnN1LSmDDcszNfq` to
`4viWPVQmasXBDGxojDzBkzWigwCJ5515SmLbm6ecgRY`. The test passes untouched, fails with the patch and the old value, and
passes with the new one: `../tests/agave-on-linux/release/tests/runtime-hash-v5426-*.log` and `runtime-hash.status`.
The value belongs to the placeholder id. It changes again when the real feature id is set.

## Order of landing

- `solana-poseidon` 5.0.1 rejects the value 1 when it converts `parameters`. An Agave build with patch 1 alone and
  the feature active would pass the gate and then return `InvalidParameters` at the conversion, while Firedancer with its diff
  returns the hash. The two clients would disagree. This follows from the code. No test ran patch 1 without patches 2
  and 3.
- So `solana-poseidon` 6.0.0 with patch 2 would have to be published first. Patch 2 itself does not change the
  version number. One Agave change could then carry patches 1 and 3, the real key, and the pinned hash that key
  gives. The Firedancer diff has the gate, the key and the hash in one change.
- The version is 6.0.0 and not 5.1.0 because `Parameters` is a public enum without `#[non_exhaustive]`, so a new
  value is a breaking change.
- Patch 3 changes no lockfile. In the build of `../tests/agave-on-linux` the root `Cargo.lock` also moved `tempfile`
  from getrandom 0.3.4 to 0.4.3, a side effect of `cargo update -p solana-poseidon`
  (`../tests/agave-on-linux/release/tests/5426-P-tree.txt`). Read the lockfile diff before landing.
- Patch 1 does not apply to Agave v4.5.0-rc.1. A port is in `../tests/agave-on-linux/release/`. rustfmt and clippy
  were not run on that port.

## How the patches were tested

Unless a line says otherwise, the runs used the patched solana-sdk in place of a published 6.0.0, the throwaway
feature key, and patch 1 as it was before the bank hash line was added.

| Test | What it covers |
|---|---|
| `../tests/patch-unit-checks/` | Each patch alone: vectors, random differential runs, planted errors, each client's own unit tests |
| `../tests/agave-validators/` | Patched Agave validators on one machine, activation, mixed patched and untouched nodes |
| `../tests/agave-on-linux/` | Agave's own suite, snapshots, old loaders, CPI, forks, a rolling upgrade, the bank hash test |
| `../tests/fuzzing/` | Agave's conformance library against Firedancer's and a model of the text |
| `../tests/clients-together/` | Both clients in one cluster, and each replaying the other's ledger |
| `../tests/four-machine-cluster/` | Three Agave nodes and one Firedancer node on four machines |
| `../tests/authors-script/` | The constants in the generated files against the Poseidon authors' script |

## What is not shown

- Agave's whole suite with the bank hash line. Only that one test was run again with it. The suite ran with the
  throwaway feature id: 6,051 of 6,053 passed, and the two failures are `test_nice`, which fails on the untouched
  tree too, and the bank hash test.
- Patch 1 without patches 2 and 3.
- Agave's SBF test suite and `solana-local-cluster`, which its CI runs apart. clippy on the bank hash line.
- The pinned hash for the real feature id.
- Firedancer's whole unit-test suite. Only `test_poseidon` ran.
- The compute cost. Both patches charge the value 1 with the formula of `Bn254X5`, which the proposal calls provisional.
- rustfmt with the toolchains Agave pins (stable 1.99.1 and nightly 2026-08-16). `logs/rustfmt-patch1.log` used
  nightly 2026-01-11 and stable 1.98.1. `../tests/agave-on-linux/release/lint.sh` would use the pinned ones and was
  not run.

A note on the generated Agave file: its header comment names the host `extgit.iaik.tugraz.at`, and the proposal links
`extgit.isec.tugraz.at`. On 2026-12-09 the old host redirected to the new one.

## Repeat the checks

    git init agave && git -C agave fetch --depth 1 https://github.com/anza-xyz/agave 5426d0eec802b30661120a70fe3d48c7e0518434 && git -C agave checkout FETCH_HEAD
    git -C agave apply --check <this folder>/1-agave-5426d0ee-gate.patch
    git -C agave apply --index <this folder>/1-agave-5426d0ee-gate.patch && git -C agave diff --cached -M --numstat
    shasum -a 256 -c SHA256SUMS      # inside this folder; sha256sum -c on Linux

`--index` patches the index and the working tree. The counts are the same as with `--cached`. The same for
solana-sdk `916c242f` with patch 2, and Firedancer `63597192` with the diff. To check the pinned hash on a machine
with room for Agave's build, run this inside `agave`, with patch 1 in the working tree:

    cargo nextest run --cargo-profile ci -p solana-runtime -E 'test(=bank::tests::test_bank_hash_deterministic_with_stakes_cache)'
