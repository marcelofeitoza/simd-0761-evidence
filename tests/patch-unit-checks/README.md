# Unit checks of each patch, and library timings

## What was run

Each patch alone, before any validator ran it. On 2026-12-07, on an arm64 Mac and on two x86-64 cloud virtual
machines: AMD EPYC 9B14 (Zen 4) and Intel Xeon Platinum 8481C (Sapphire Rapids), Ubuntu 24.04. The checks of this
part are written in Rust, apart from `firedancer/fdhash/shim.c`, which lets Rust call Firedancer's C.

| Folder | What it is |
|---|---|
| `agave/checks/` | `check`: vectors, random differential runs, errors. `tablegen`: writes the generated file of patch 2. `paramgen`: a Rust port of the authors' script. `control`: the untouched crate a second time, for the noise of the timing |
| `agave/checks-syscall/`, `agave/checks-agave-master/` | `SyscallPoseidon` called directly, with the gate on and off, on published crates and on Agave master |
| `agave/patched-crates.diff` | the changes of patches 1 and 2 on the published crates that `checks/` and `checks-syscall/` build |
| `agave/logs/` | the runs on the Mac |
| `agave/hardware/` | the runs on the two Linux machines |
| `firedancer/fdhash/`, `firedancer/fdparams/` | Firedancer's patched hash and syscall function called from Rust, and the check of its generated files |
| `firedancer/logs/`, `firedancer/hardware/` | the runs on the Mac and on the two Linux machines |
| `timings-new-inputs/` | time per hash as a library, with new inputs for every hash, on the two Linux machines |

These runs used patch 1 as it was before the bank hash line was added. `agave/logs/numstat.log` therefore counts 14
lines for patch 1, where `../../patches/README.md` counts 16.

`paramgen` is a port of two scripts of the Poseidon authors' repository `hadeshash` at commit `208b5a16`
(`generate_params_poseidon.sage`, `calc_round_numbers.py`; MIT licence, Copyright (c) 2019 Graz University of
Technology). Its comments quote lines of those scripts. The licence of that repository is in
`agave/checks/paramgen/LICENSE-hadeshash`.

## Result

Agave and solana-sdk (`agave/logs/`):

| Check | Result | Log |
|---|---|---|
| The 96 vectors | 96 of 96 | `check.log` [1] |
| Random BLS12-381 hashes against an independent implementation, 20,000 per input count, both byte orders | 240,000 of 240,000 | `check.log` [2] |
| Random BN254 hashes against the untouched crate | 240,000 input sets, 0 differences | `check.log` [3] |
| Each of the 6,654 constants altered, one at a time | the chained value of the unit test changes every time | `check.log` [6] |
| 31 planted errors in the crate, the gate, the feature set and a test vector | all caught | `mutations.log` |
| solana-sdk `916c242f`: its own tests, clippy with its CI rules, fmt | pass | `solana-sdk-916c242f.log` |
| Agave `5426d0ee`: type check, feature-set and solana-syscalls tests, clippy, fmt | pass | `agave-5426d0ee.log` |
| `SyscallPoseidon` called 192 times | gate on: as the value 0. Gate off: as an unassigned value | `syscall-boundary.log` |
| The generated file of patch 2, written again by `tablegen` | equal byte for byte | `tablegen.log` |

Firedancer (`firedancer/logs/`):

| Check | Result | Log |
|---|---|---|
| The 96 vectors, random hashes against two other implementations, error cases | pass | `fdhash.*.log` [a] to [h] |
| BN254 through the patched code against light-poseidon 0.4.1 | 480,000 hashes equal | `fdhash.*.log` [c] |
| 11,088 calls of the syscall function | pass | `fdhash.*.log` [s] |
| Firedancer's own unit test `test_poseidon`, built with its make | passes, and fails with planted errors | `test_poseidon.*.txt` |
| The generated table, written again by a Rust port of Firedancer's `generate_poseidon.py`. The Python script was not run | equal byte for byte. The same port gives Firedancer's existing BN254 file byte for byte | `fdparams.log` |
| The generated feature files, written again by a Rust port of `gen_features.py`. The Python script was not run | equal byte for byte | `fdfeatures.log` |
| Build with warnings as errors, by Firedancer's make, on the two Linux machines | pass | `../hardware/final-patch/*/make.exits.txt` |

Both patches give the same 96 vectors and the same chained value: `agave/logs/check.log` [1] and [5],
`firedancer/logs/fdhash.*.log` [a] and [h].

Library timings with new inputs for every hash (`timings-new-inputs/summary.txt`), in nanoseconds per unit of the
provisional cost, over all 12 input counts and both Linux machines:

| | `Bn254X5` | `Bls12381X5` |
|---|---|---|
| Agave, medians of three runs | 32 to 49 | 24 to 41 |
| Firedancer, lowest of three runs | 9 to 20 | 7 to 17 |

These are library calls, not calls inside a validator, and they do not set the cost. With new inputs for every hash
a BLS12-381 hash in Agave's crate takes 7 to 29 percent longer than with one repeated set of inputs
(`timings-new-inputs/summary.txt`). The earlier benchmark in `agave/hardware/` repeated one set of inputs. Use it
only to compare BN254 before and after the patch: over both machines BN254 through the patched crate took from 2.3
percent less to 2.7 percent more than through the untouched crate, and a second copy of the untouched crate from 3.4
percent less to 2.8 percent more.

## The other logs

- `agave/hardware/run1/` has 1, 2, 3 and 12 inputs. `agave/hardware/all-inputs/` has all 12 input counts.
- `firedancer/hardware/final-patch/<machine>/`: `fdhash.<compiler>.log`, `timing.<compiler>.fd-mul.run*.txt` (1, 2,
  3 and 12 inputs) and `timing.<compiler>.fd.run*.txt` (all 12 input counts) are the published diff.
  `fdhash.<compiler>.fd-mul.log` is a second copy of `fdhash.<compiler>.log`. `timing.<compiler>.fd0.run*.txt` is the
  untouched commit. `test_poseidon.<build>.log` is Firedancer's unit test in eight builds.
- `firedancer/logs/timing/`: `this-patch.*` is the published diff and `unpatched.*` the untouched commit, on the Mac.
- `agave/logs/instructions.log`, `binary-size.log`, `build-time.log` and `first-call.log` are side measurements on
  the Mac: instructions per hash, the size of a small program with and without the patch, the build time of the
  crate, and the first call of a process. `agave/logs/timing*.log` are timings on the Mac while other programs used
  it (load averages of 20 to 35 are in the logs). Use the Linux runs for timings.
- The feature name printed in the logs is `SIMD-0000: Poseidon BLS12`, the placeholder of patch 1.
- The Firedancer diff had earlier forms, which are not published: two called `alternatives/blst` and
  `alternatives/own-field` in the working folders, and a first one called "the baseline prototype". Their 35 logs
  were removed from this folder on 2026-12-09: the `fdhash` and `timing` logs that printed `88fc9deb...` or
  `8574cc44...` as the SHA-256 of `src/ballet/bn254/fd_poseidon_bls12_381.c`, and the Mac timings named
  `alternative-*` and `baseline.*`. Every `fdhash` and `timing` log of the patched tree that remains under
  `firedancer/hardware/` and `timings-new-inputs/`, and the two `firedancer/logs/fdhash.arm64-macos*.log`, print
  `23f4196b...`, the SHA-256 of that file in `../../patches/firedancer-poseidon-bls12381.diff`. The Mac timings
  `firedancer/logs/timing/this-patch.*` print no checksum.
- The earlier forms are still named in three places. The sources in `firedancer/fdhash/` could build them. One line
  that those sources print is in the remaining logs ("in the trees that do not call blst", "except in
  alternatives/blst"). And `firedancer/logs/x86-64-linux.object-code.txt` is a mixed log: the size of the new object
  in its first six lines is that of an earlier form, its two lines with `alternatives/firedancer-mul` are the
  published diff, and its two lines with `alternatives/own-field` are an earlier form.
- `agave/logs/earlier-candidates-under-sdk-clippy.log` runs solana-sdk's clippy rules on four earlier forms of
  patch 2, which are not published. All four fail. The published patch 2 passes (`agave/logs/solana-sdk-916c242f.log`).

## What it does not show

- A validator. See the other tests.
- Agave's solana-runtime tests. The pinned bank hash test was found later, in `../agave-on-linux/`.
- Firedancer's whole unit-test suite.
- A search for the slowest inputs.
- The scripts that planted the errors (`agave/logs/mutations.log`, `firedancer/logs/*.mutations.txt`), that ran the
  checks on the two Linux machines (`*/hardware/`), and that made `timings-new-inputs/summary.txt` are not included.
  Those runs cannot be repeated from this folder.
- The tests of `paramgen` read instance files of the authors' repository from a folder `ref/`, which is not included.

## Repeat it

The crates take the patched sources from folders that are not included. Make them first.

`agave/orig/` and `agave/patched/`: the published crates solana-poseidon 5.0.1, agave-feature-set 4.4.2,
solana-svm-feature-set 4.4.2 and solana-syscalls 4.4.2, untouched and with the changes of patches 1 and 2:

    cd agave && mkdir orig patched
    for c in solana-poseidon/5.0.1 agave-feature-set/4.4.2 solana-svm-feature-set/4.4.2 solana-syscalls/4.4.2; do
      n=${c%/*}; v=${c#*/}
      curl -sL https://crates.io/api/v1/crates/$n/$v/download | tar xz
      cp -r $n-$v orig/$n && mv $n-$v patched/$n
    done
    patch -p1 -d patched < patched-crates.diff
    # the generated table: poseidon/src/bls12381_x5.rs of solana-sdk 916c242f with patch 2 applied
    cp <solana-sdk>/poseidon/src/bls12381_x5.rs patched/solana-poseidon/src/
    cp ../../../assets/simd-0761/bls12381_x5_params.txt checks/check/data/

`agave/upstream/agave`: Agave `5426d0ee` with patch 1 applied, for `checks-agave-master`.

`firedancer/vendor/solana-poseidon`: a copy of `agave/patched/solana-poseidon`, with
`assets/simd-0761/bls12381_x5_params.txt` copied into its `src/`. `<tree>` below is Firedancer `63597192` with
`../../patches/firedancer-poseidon-bls12381.diff` applied.

Then, with Rust 1.98.1:

    cd agave/checks && cargo run --locked --release -p check
    cd agave/checks && cargo run --locked --release -p tablegen -- t.rs     # must equal poseidon/src/bls12381_x5.rs of patch 2
    cd agave/checks-syscall && cargo test --release
    cd agave/checks-agave-master && cargo test --locked --ignore-rust-version -- --nocapture
    cd firedancer && FD_ROOT_PATCHED=<tree> cargo run --locked --release -p fdhash
    cd firedancer && cargo run --locked --release -p fdparams -- <tree>
    cd firedancer && cargo run --locked --release -p fdparams --bin fdfeatures -- <tree>

`firedancer/test-vectors.json` and `agave/checks/check/data/test-vectors.json` are one file, an earlier copy of the
vector file with extra fields. Its SHA-256 `10467864...` is the one the logs print. Its 96 vectors are the ones in
`../../assets/simd-0761/test-vectors.json`. Its `parameter_source` field and comments in `paramgen` and `fdparams`
were written before the authors' script was run, and say that the script was not run. That was true then.
`../authors-script/` ran it on 2026-12-08.
