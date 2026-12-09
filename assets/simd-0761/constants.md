# How the constants of SIMD-0761 are generated

`bls12381_x5_params.txt` is normative. This file says how to make it again. It
has 6,654 constants in 432,622 bytes of ASCII text. Hexadecimal digits are
lowercase, each line ends with one LF, and there are no blank lines.

The values follow the Grain LFSR procedure of the Poseidon authors'
[reference script], in these steps for each width `t`, with `RF`, `RP` and `r`
as in the proposal:

1. Fill 80 bits `b[0]` to `b[79]` with these numbers, each most significant
   bit first: 1 in 2 bits, 0 in 4 bits, 255 in 12 bits, `t` in 12 bits, `RF`
   in 10 bits, `RP` in 10 bits, then 30 bits that are all 1.
2. An update computes `z = b[62] ^ b[51] ^ b[38] ^ b[23] ^ b[13] ^ b[0]`,
   drops `b[0]`, moves every other bit down by one place, stores `z` as the
   new `b[79]`, and emits `z`.
3. Make 160 updates and ignore the bits they emit.
4. From then on, take emitted bits in pairs. If the first bit of a pair is 1,
   the second is an output bit. If the first is 0, drop the pair.
5. A draw is 255 output bits, read as an integer, first bit most significant.
6. `C` is `(RF + RP) * t` draws in order. A draw of `r` or more is dropped
   and drawn again.
7. Take `2 * t` more draws and reduce each modulo `r`. The first `t` are
   `x[0]` to `x[t - 1]` and the others are `y[0]` to `y[t - 1]`. Then
   `M[i][j]` is the inverse of `x[i] + y[j]` modulo `r`.

In step 7 the script draws again if two values are equal, if a sum is 0, or if
the matrix fails one of three tests. None of this happens for these widths.

The second number of step 1 tags the S-box. Some other Poseidon instances over
this field use 1 there and have other constants.

[reference script]: https://extgit.isec.tugraz.at/krypto/hadeshash/-/blob/208b5a164c6a252b137997694d90931b2bb851c5/code/generate_params_poseidon.sage
