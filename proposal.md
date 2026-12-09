---
simd: "0761"
title: Poseidon Syscall for BLS12-381 Scalar Field
authors:
  - Marcelo Feitoza (Cloak)
category: Standard
type: Core
status: Draft
created: 2026-12-08
feature:
---

## Summary

Add one parameter set, `Bls12381X5`, to the existing `sol_poseidon` syscall:
Poseidon with the x^5 S-box over the scalar field of BLS12-381, for 1 to 12
inputs, selected by `parameters = 1` behind a new feature gate. The signature
and `Bn254X5` do not change. This proposal follows the process of
[SIMD-0709], an open pull request read at commit `3d3175e`. Its open
parameters are the compute cost and the feature key.

## Motivation

[SIMD-0388] lets programs verify proofs over BLS12-381 but left Poseidon out.
The Solana Foundation's [migration examples] from BN254 to BLS12-381 say the
same: "there is no Poseidon syscall for the BLS12-381 scalar field".

A program that keeps a Merkle tree of notes needs that hash. Its circuit
proves that a note is in the tree and the program adds notes, so both must
compute the same hash. A hash is cheap in a BLS12-381 circuit only if it
works modulo that curve's scalar prime, and `sol_poseidon` works only modulo
BN254's. Several public payment pools hash their tree with `Bn254X5`.

One Groth16 proof and two new leaves in a tree of depth 32, in a test program
that moves no tokens and records no nullifier, on a local validator:

| Check one proof, add two leaves            | Transactions | Compute units |
|--------------------------------------------|--------------|---------------|
| BN254, `Bn254X5`                           | 1            | 141,215       |
| BLS12-381, 32 hashes in safe Rust          | 11           | 11,432,656    |
| BLS12-381, `Bls12381X5`, provisional cost  | 1            | 142,207       |

The provisional cost is probably too low (see "Compute Cost"). At two to
four times it the last row is about 167,000 to 218,000 units. It stays one
transaction while a hash costs under about 40,000 units.

A queue settled by a second proof, or a forest of subtrees, also fits a
payment in one transaction, and at a calibrated cost both use fewer compute
units (see "Alternatives Considered"). The syscall lets a program keep a
standard tree, one circuit and one trusted setup, as programs on BN254 do
today, with no helper process and a compute limit that does not depend on
other payments.

## Dependencies

- [SIMD-0129] sets which failures abort the call and which return 1.
- [SIMD-0359] sets the length of every input to 32 bytes.
- [SIMD-0709], not yet merged, is the process followed. If it is not merged,
  [SIMD-0001] applies and the open parameters are set before acceptance.

## New Terminology

- `r`: `0x73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001`,
  the prime order of the scalar field of BLS12-381.
- Abort: the instruction fails with an error.
- Return 1: the program goes on with 1 in the return register.

## Detailed Design

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD",
"SHOULD NOT", "RECOMMENDED", "NOT RECOMMENDED", "MAY", and "OPTIONAL" in this
document are to be interpreted as described in [RFC 2119] and [RFC 8174].

### Interface

```text
sol_poseidon(
    parameters:  u64,        // 0 is Bn254X5, 1 is Bls12381X5 (new)
    endianness:  u64,        // 0 is big-endian, 1 is little-endian
    vals:        *const u8,  // address of the input descriptors
    val_len:     u64,        // number of inputs
    hash_result: *mut u8,    // address of the output, 32 bytes
) -> u64                     // 0: the hash was written, 1: it was not
```

Only the value 1 is new. At `vals` are `val_len` descriptors of 16 bytes, in
input order. Each holds an input's address, then its length, as two 64-bit
little-endian integers, whatever `endianness` says.

The virtual machine's memory rules govern, as for `Bn254X5`. As of this
writing:

- The descriptors are `16 * val_len` readable bytes, aligned to 8 bytes
  except under the deprecated loader version 1.
- An input is as many readable bytes as its descriptor says, at any address,
  at most 2^63 - 1. An input of length 0 is not translated.
- The output is 32 writable bytes at any address.

A range that breaks one of these rules is a memory fault.

### Order of Checks

The first step that aborts or returns decides the outcome.

1. If `parameters` is neither 0 nor 1, or is 1 while the feature gate is
   inactive, abort (`InvalidParameters`).
2. If `endianness` is neither 0 nor 1, abort (`InvalidEndianness`).
3. If `val_len` is greater than 12, abort (`InvalidLength`).
4. Charge the cost for `val_len` inputs. If fewer units remain, set them to
   0 and abort (compute budget exceeded).
5. Translate `hash_result` for writing. Abort on a memory fault.
6. If `val_len` is 0, return 1.
7. Translate the descriptors, then each input in order. Abort at the first
   memory fault.
8. If any input is not exactly 32 bytes, or encodes an integer not below the
   modulus of the set (`r` for `Bls12381X5`), return 1.
9. Write the hash to `hash_result` and return 0.

Steps 1 to 3 compare all 64 bits and charge nothing. Step 7 ends before step 8
starts. The output is written only in step 9, after every read, so it may
overlap the inputs and descriptors. Step 5 is a write access under the
virtual machine's rules, with the side effects those rules give any write
access, before steps 6 to 8.

These are the steps of `Bn254X5` with the value 1 added. For every call,
implementations MUST agree on whether it aborts, the return value, the units
left and memory. The error of an abort does not enter the bank hash. It
SHOULD be the one named in the step, as for `Bn254X5`, or the virtual
machine's for a memory fault. So the order of steps 1 to 3 among themselves
decides only the error. Another order MAY be used with the same results.

### Compute Cost

The cost of `Bls12381X5` is an open parameter. Provisionally it is the
formula of `Bn254X5`, `61 * n^2 + 542` for `n = val_len` inputs, so 786 units
for two. The final cost is set in this proposal's final amendment
([SIMD-0709], step 4), from a cluster calibration like that of [PR 695] for
[SIMD-0565]. The feature gate MUST NOT be activated before this proposal is
Implemented, that is, before every implementation charges the final cost.

A first measurement, whose logs are not yet published and which is being
repeated, indicates that the provisional formula is too low for both sets.
Inside a validator of one implementation, on one cloud virtual machine, a
two-input hash took 24.5 microseconds with `Bls12381X5` and 33.0 with
`Bn254X5`. The other implementation, the faster of the two as a library,
was not timed inside a validator. The secp256r1
multiplication that [PR 695] set at 9,000 units took 103 microseconds there.
At that rate two inputs would cost about 2,100 and 2,900 units, not 786. Over
all input counts the provisional cost is roughly 2 to 4 times too low for
`Bls12381X5` and 3 to 5 times for `Bn254X5`. These figures are provisional
until the calibration run is published. A change to the cost of `Bn254X5` is
outside this proposal, and the final cost of `Bls12381X5` may differ from it.

### Hash

An input is the 32-byte encoding of an integer below `r`, most significant
byte first if `endianness` is 0, last if 1. The output is encoded the same
way. Inputs are never padded or reduced.

For `n` inputs `in[0]` to `in[n-1]` the state has width `t = n + 1`, with
`RF = 8` full rounds and `RP` partial rounds: 56 for `t` up to 5, 57 above.
Each width has `(RF + RP) * t` round constants `C` and a `t` by `t` matrix
`M`. All indexes start at 0. Arithmetic is modulo `r`:

```text
s = [0, in[0], ..., in[n-1]]
for k from 0 to RF + RP - 1:
    for i from 0 to t - 1: s[i] = s[i] + C[k * t + i]
    if k < RF / 2 or k >= RF / 2 + RP:
        for i from 0 to t - 1: s[i] = s[i]^5
    else: s[0] = s[0]^5
    s = M * s       // new s[i] = sum over j of M[i][j] * old s[j]
hash = s[0]
```

This is the construction of `Bn254X5` with another modulus, other constants
and other values of `RP`. Any equivalent form MAY be used. The round numbers
are part of the interface. They cannot change once the interface is merged.

### Constants

`assets/simd-0761/bls12381_x5_params.txt` is normative. Its SHA-256 is:

```text
1b3deaa99f1af1485535bf80b63b09fead229b2bc4db19e1b92a7b9a4ee9f4bf
```

For each width from 2 to 13 it has a line `T t RF RP`, such as `T 3 8 56`,
then `C` in index order and `M` row by row: 6,654 constants, each one line of
64 lowercase hexadecimal digits, most significant first, ending with LF. The
Poseidon authors' [reference script], run unchanged as
`generate_params_poseidon.sage 1 0 255 t 5 128 r` for each `t`, gives every
value. `assets/simd-0761/constants.md` gives the same procedure in seven
steps.

### Feature Gate

Until the gate is active, the value 1 fails in step 1 exactly as an
unassigned value does. The feature key is an open parameter. It goes in the
`feature` field when it is created.

### Test Vectors

`assets/simd-0761/test-vectors.json` has 96 known answers: for each input
count and byte order, the inputs all 0, all `r - 1`, the integers 1 to `n`,
and one pseudo-random set. Each entry of `vectors` gives `n_inputs`,
`width_t`, `endianness` (`big` or `little`), a `label`, and `inputs` and
`output` in hexadecimal. Its SHA-256 is:

```text
5d160e86bb1052d7a9eb11cf9407db871556a539f33500d9ff807a5f29d2d9fa
```

For the chained value, start with 32 zero bytes and, for `n` from 1 to 12,
replace it by the big-endian hash of `n` copies of it:
`1d8293672b600af8c2226d8651ef1f10abab8324b485dc9e5dd03a2d84b738e2`.

### Edge Cases

- 0 and `r - 1` are valid inputs. `r` and `2^256 - 1` return 1.
- Inputs of 0, 31 and 33 bytes return 1.
- With `val_len = 0`, an unmapped `vals` returns 1 and an unmapped
  `hash_result` aborts.
- With exactly the cost left, the call succeeds and leaves 0. With one unit
  less it aborts in step 4.
- With two faults the earlier step decides: an unmapped input aborts even if
  an earlier input has a wrong length.
- With `val_len` above 0, misaligned descriptors abort, except under loader
  version 1.
- An output that overlaps an input or the descriptors gives the same hash.
- An output placed after a writable account's data follows step 5. In test
  harnesses it grew that account's region, also when the call returned 1.

### Validator Components Affected

| Validator Component             | Impact                              |
|---------------------------------|-------------------------------------|
| Transaction Execution (Runtime) | New parameter set in `sol_poseidon` |
| Consensus                       | Clients must agree on every result  |
| All others                      | None                                |

## Alternatives Considered

Costs are per payment. Items 4 and 5 use another payment circuit, which with
the syscall takes 117,455 units plus 32 hashes: 142,607 at the provisional
cost, about 168,000 to 218,000 at two to four times it. Both tie on-chain
values to the proof with an unreviewed step of the author's design.

1. Hash in program code. About 354,000 units per hash in safe Rust: 11
   transactions, with the tree locked until the last. The fastest code
   measured, unsafe Rust for sBPF v2, takes about 243,000, which would make
   it 7.
2. New arithmetic for programs. With [SIMD-0529] (merged with status Idea,
   implemented in both clients, not activated) the hash takes about 38,400
   units in program code and a payment about 1.35 million, with 4.6 percent
   of headroom on that proposal's costs. A `sol_multi3` port ([SIMD-0645],
   status Draft) took about 290,000, an upper bound. The vector instructions
   of [PR 714], an open pull request, gave about 43,400.
3. The proof sets the root. The program does no hashing; a test circuit for
   the update has 63 hashes. Two payments proved against the same root cannot
   both land.
4. A queue settled by a second proof. Anyone moves 16 queued leaves into the
   tree with a second proof: about 129,000 units per payment, below the
   syscall at any cost above about 350 units a hash. It adds a second circuit
   and trusted setup that decide what enters the tree, and a settling
   process. New notes wait for their batch, and a full queue fails every
   payment.
5. A forest of subtrees. Each payment proves up to three merges: about
   155,000 units, below the syscall once a hash costs about 1,200 units. It
   replaces the standard tree, and a nullifier must not depend on the leaf
   position. Once about 40 subtree roots are live a payment costs about
   514,000 units, so a wallet must then ask for about 566,000.
6. A SHA-256 tree. Cheap on chain. In a BLS12-381 circuit a two-input
   SHA-256 hash took about 74,000 constraints, against 238 for this hash, in
   every spending proof.
7. Poseidon2. [Discussion 569] proposes it for BN254. The published Poseidon2
   instances for this field differ from each other. It can be a later value.
8. A new syscall. The same work, and one more syscall.
9. Fewer input counts. Two inputs cover the tree. All 12 are kept so that
   both sets have one interface, and because a program that creates a note
   itself hashes its commitment, which has more inputs.

## Impact

Programs can keep a standard Poseidon tree next to BLS12-381 proofs. A move
from BN254 still needs a new circuit, a new tree and a new trusted setup.
Each implementation keeps one more parameter set and table of constants, and
keeps them even if proofs over this field go out of use.

## Security Considerations

An input of `r` or more is refused, never reduced, so no two encodings share
a hash.

The round numbers are the output of the Poseidon authors' [reference script]
for this prime, x^5 and 128 bits, margin included, in every version of their
code since June 2020. Their paper, their [instance files] and `Bn254X5` round
`RP` up to a multiple of `t`, so at ten input counts `RP` is one to nine
below that of `Bn254X5`. [poseidon-bls12381-circom] has these constants at
every width, [soroban-poseidon] at widths 2 to 6. The [migration examples]
use the rounded width-3 file and return state element 1, so their hash
differs either way.

Reduced versions over this field have been solved at width 3 with 6 full and
8 or 9 partial rounds ([ePrint 2025/937], [ePrint 2026/150]). This set has 8
and 56 there. That is not a bound on the best attack. Two attacks on
full-round Poseidon need a matrix chosen after the constants
([ePrint 2026/1579], [ePrint 2026/1760]). Here one seeded stream gives the
constants and then the matrix.

The hash keeps the state element that held the zero, as `Bn254X5` does. The
Poseidon paper ([ePrint 2019/458]) makes its claim for a sponge that keeps
another element, so this proposal claims nothing beyond what holds for
`Bn254X5`. Generic collisions take about 2^127 hashes. Nothing separates two
uses with the same input count.

Implementations that differ in a hash, in whether a call fails, or in a
charge fork or disagree on transaction results. An implementation that
accepts the value 1 without the gate forks at its first use.

The hash rests on no curve assumption. This proposal makes no claim about the
security of BLS12-381 and asks no program to migrate.

## Backwards Compatibility

`Bn254X5` keeps its outputs, failures and cost. The value 1 aborts today.

## Conformance

Each implementation MUST reproduce the 96 vectors and the chained value, and
meet the testing of [SIMD-0709]. Fixtures in the shared test-vector
repository MUST cover each case of "Order of Checks" and "Edge Cases", with
the gate on and off, and a block fixture MUST cover activation at an epoch
boundary. A test of an unmapped address needs one that sBPF versions 0 to 3
do not map today, such as `0x700000010`: sBPF v3 maps read-only data from
address 0.

[Discussion 569]: https://github.com/solana-foundation/solana-improvement-documents/discussions/569
[ePrint 2019/458]: https://eprint.iacr.org/2019/458
[ePrint 2025/937]: https://eprint.iacr.org/2025/937
[ePrint 2026/150]: https://eprint.iacr.org/2026/150
[ePrint 2026/1579]: https://eprint.iacr.org/2026/1579
[ePrint 2026/1760]: https://eprint.iacr.org/2026/1760
[instance files]: https://extgit.isec.tugraz.at/krypto/hadeshash/-/tree/208b5a164c6a252b137997694d90931b2bb851c5/code
[migration examples]: https://github.com/solana-foundation/program-examples/tree/afbb92d6a6d00b94e240cc0cc1d1985474a6c8d2/cryptography/bn254-to-bls12-381
[poseidon-bls12381-circom]: https://github.com/jmagan/poseidon-bls12381-circom
[PR 695]: https://github.com/solana-foundation/solana-improvement-documents/pull/695
[PR 714]: https://github.com/solana-foundation/solana-improvement-documents/pull/714
[reference script]: https://extgit.isec.tugraz.at/krypto/hadeshash/-/blob/208b5a164c6a252b137997694d90931b2bb851c5/code/generate_params_poseidon.sage
[RFC 2119]: https://www.ietf.org/rfc/rfc2119.txt
[RFC 8174]: https://www.ietf.org/rfc/rfc8174.txt
[SIMD-0001]: https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0001-simd-process.md
[SIMD-0129]: https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0129-alt-bn128-simplified-error-code.md
[SIMD-0359]: https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0359-poseidon-enforce-input-length.md
[SIMD-0388]: https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0388-bls12-381-syscalls.md
[SIMD-0529]: https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0529-big-integer-modexp-syscall.md
[SIMD-0565]: https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0565-secp256r1-syscalls.md
[SIMD-0645]: https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0645-svm-jit-intrinsics.md
[SIMD-0709]: https://github.com/solana-foundation/solana-improvement-documents/pull/709
[soroban-poseidon]: https://crates.io/crates/soroban-poseidon/25.0.1
