# The payment test program

The program behind the three figures of the proposal's Motivation table. It checks one Groth16 proof and adds two
leaves to a Merkle tree of depth 32. It moves no tokens and records no nullifier. It is a test program, not
production code.

It comes from an earlier prototype. The tests in `../`, `../../clients-together/` and `../../agave-on-linux/`
deploy its build. The harnesses of the first two include four files of its harness.

| Path | What it is |
|---|---|
| `program/` | the on-chain program. `src/lib.rs` has the five instructions. `src/fe29.rs` and `src/consts.rs` are the hash in safe Rust for check 2.9, the same files as in `../../alternative-tree-designs/program/src/` |
| `harness/src/circuit.rs` | the test circuit: nine public inputs, two private ones |
| `harness/src/poseidon.rs`, `tree.rs` | the reference hash and tree on the host, in arkworks arithmetic |
| `harness/src/kit.rs` | the Groth16 setup with a fixed seed, and the encodings of keys and proofs |
| `harness/src/bin/gen.rs` | writes the four files the program embeds: two verifying keys and the empty-subtree values of both trees |
| `rebuild.log` | the generator and the sBPF v0 build made again from this folder on 2026-12-09 |

The trusted setup uses a seeded random generator, so the keys are the same on every run. That is fine for a test and
never for real keys.

The logs of the tests name the builds by SHA-256: `1184b99c...6192` for sBPF v0 and `21ba5da8...f411` for sBPF v3
(`../logs/single.log`, lines 15 and 16). `rebuild.log` shows that this folder gives the same four embedded files and
the same sBPF v0 program. The sBPF v3 build was not made again.

Changed against the prototype: comments that named other working folders, the name of the circuit type, and the path
of the constants file in `harness/src/poseidon.rs`, which now points at `assets/simd-0761/`. The prototype also had
a harness that ran the program in an in-process Bank. It is not included, so `harness/Cargo.toml`, `Cargo.toml` and
`harness/src/lib.rs` are cut down to the generator.

## Build it

Put the patched solana-poseidon crate at `../../simd-poseidon-bls-minimal/agave/final/patched/solana-poseidon`
(`../../patch-unit-checks/README.md` says how to make it). Then, with Rust 1.98.1 and `cargo build-sbf`:

    cargo +1.98.1 run --release --locked -p e2e-harness --bin gen      # writes artifacts/
    (cd program && cargo build-sbf --sbf-out-dir ../sbf-out)           # sBPF v0

The sBPF v3 build was made with platform-tools v1.58 and `--arch v3` into `sbf-out-v3/`.
