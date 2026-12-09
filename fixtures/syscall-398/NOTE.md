# Fixtures for sol_poseidon with parameters = 1

398 files in the format of firedancer-io/test-vectors: each is one `SyscallFixture` protobuf
(`org.solana.sealevel.v1`, protosol 17), `fn_entrypoint` `sol_compat_vm_syscall_execute_v1`, an input
context and the expected effects. Names follow that repository: 40 hex digits, then `_<seed>.fix`.
`MANIFEST.txt` says what each one is and which folder it is in. `pfuzz info <files>` prints, from
the file itself, `parameters`, `endianness`, the input count, the gate and the expected effects
(`../../tests/fuzzing/logs/fixtures/info.txt`).

## Where they go

The test-vectors README (main 29194540, read 2026-12-08) says: `edge/<feature>/<harness>/` holds the
vectors for a feature, and "each vector turns on that feature"; `edge/new/<harness>/` holds new
vectors that do not belong to a feature. So:

- `edge/enable_poseidon_bls12_381/syscall/fixtures/poseidon/`: the 299 that turn the gate on.
- `edge/new/syscall/fixtures/poseidon/`: the 99 that do not (BN254 calls, and calls with
  `parameters` 1 or unassigned while the gate is off). They pass on both unpatched clients today.

The feature key in the 299 is the placeholder `EqxSSjYTcCk14ue5Q7pZKkgPAxePHJz23kJazY4nqeRU`. They
must be made again after the rekey (`../../tests/fuzzing/scripts/fixtures.sh gen` then `split`, with libraries
built with the new key), as the section "A feature is rekeyed" of the test-vectors README says.

## How they were made

With the official harnesses of both patched clients (no change to the harness), from random calls (one
per kind of outcome), the budget sweep (one below, at and one above the price, at every input count, both
parameter sets) and explicit cases of the proposal's sections "Order of Checks" and "Edge Cases", which its
"Conformance" section asks fixtures to cover (`grid_...`, `edge_...`, `two_faults_...` in `MANIFEST.txt`). A fixture
was kept only when Agave, Firedancer and the model agreed on every field.

They are syscall fixtures only. The "Conformance" section also says that "a block fixture MUST cover activation at
an epoch boundary". None is in this folder (see `../README.md`).

## How to run them

    # Agave 5426d0ee with the patches, its own runner
    test_exec_vm_syscall edge/enable_poseidon_bls12_381/syscall/fixtures/poseidon/*.fix
    # Firedancer 63597192 with the patch, its own runner (the path must contain /syscall/fixtures/)
    test_sol_compat edge/enable_poseidon_bls12_381/syscall/fixtures/poseidon

The same for `edge/new/syscall/fixtures/poseidon`.

Results (`../../tests/fuzzing/logs/fixtures/fixtures-verify-and-control.txt`):

| Folder | Agave patched | Firedancer patched | Agave unpatched | Firedancer unpatched |
|---|---|---|---|---|
| feature (299) | 299 pass | 299 pass | 126 pass, 173 fail | 299 refused (unknown feature) |
| new (99) | 99 pass | 99 pass | 99 pass | 99 pass |

The control rule, written before the first run: a fixture that turns the gate on with
`parameters = 1` must not pass on an unpatched client. There are 176 such fixtures. Unpatched
Firedancer refuses all 176: met. **Unpatched Agave passes 3 of them: not met for Agave.** The 123
other fixtures that pass on unpatched Agave turn the gate on but use `parameters` 0 or an unassigned
value, which the patch does not change.

## What they cannot check

The 3 above are `2__endianness_p1_gate_on`, `endianness_2_32_1_aborts` and
`two_faults_endianness_2_and_13_inputs`. Patched, they abort at step 2 (`InvalidEndianness`); unpatched Agave aborts at step 1
(`InvalidParameters`). Both official harnesses report every Poseidon error as -1, and neither step
charges a unit, so the effects are the same. They stay in the feature folder because they turn the
feature on and both patched clients pass them, but they cannot tell a patched Agave from an unpatched
one. `MANIFEST.txt` marks them.

After an abort, both official harnesses drop the input regions (the account and instruction data).
Agave drops them when `virtual_address_space_adjustments` is on; Firedancer always drops them (it has
no gate for that feature: always on). The
heap, the stack and the read-only data are still compared after an abort (for example
`5__result_does_not_map_p1_gate_on`: error 12, heap, stack and read-only hashes, no input region).
So a fixture cannot show that an account grew in step 5 when the call then aborts.
