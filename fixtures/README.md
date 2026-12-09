# Fixtures

398 syscall fixtures in the format of `firedancer-io/test-vectors`. `SHA256SUMS` lists the 398 fixture files.

They carry the placeholder feature key `EqxSSjYTcCk14ue5Q7pZKkgPAxePHJz23kJazY4nqeRU` and the provisional cost.
Every fixture that turns the gate on has to be made again once the real key and the final cost exist.

## `syscall-398/`: 398 syscall fixtures

Made on Linux x86-64 by the fuzzing test (`../tests/fuzzing/`) with the unchanged conformance harnesses of both
patched clients. A fixture was kept only where Agave, Firedancer and a model written from the proposal's text agreed
on every field. `syscall-398/NOTE.md` says how they were made and how to run them. `syscall-398/MANIFEST.txt` says
what each one is.

- `edge/enable_poseidon_bls12_381/syscall/fixtures/poseidon/`: the 299 that turn the gate on.
- `edge/new/syscall/fixtures/poseidon/`: the 99 that do not.

Result with each client's own runner (`../tests/fuzzing/logs/fixtures/`): both patched clients pass all 398.
Unpatched Firedancer refuses all 299 gate-on fixtures. Unpatched Agave fails 173 of the 176 that turn the gate on
with `parameters = 1`, and passes 3. Those 3 abort on `endianness`, and the shared harnesses report both Poseidon
errors as one code, so they cannot tell a patched Agave from an unpatched one. `MANIFEST.txt` marks them.

These are syscall fixtures only. They do not cover activation at an epoch boundary.

## Block fixtures: not included

Five block fixtures were made on 2026-12-08 on an arm64 Mac: gate off, gate on, feature requested but not yet
active, the activation block at an epoch boundary, and an epoch boundary without the request. They are not in this
folder, for two reasons.

- Their starting state (accounts, sysvars, blockhash queue, stake tables) is taken unchanged from two block fixtures
  of `firedancer-io/test-vectors` at commit `ff69ca2f`. That repository has no licence file.
- The run left a question open. The patched Agave build on that Mac passed 30 of the first 40 block fixtures of that
  repository, and unpatched Agave was not run on them, so the cause of the 10 failures is not known.

So this folder has no block fixture. The proposal asks for one that covers activation at an epoch boundary. That is
still to be made, on Linux x86-64. Activation at an epoch boundary was tested in clusters instead:
`../tests/clients-together/` and `../tests/four-machine-cluster/`.
