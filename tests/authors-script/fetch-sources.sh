#!/bin/bash
# Clones every public source read for this test, at the commit read, into an empty folder given as argument.
#   ./fetch-sources.sh /an/empty/folder
set -eu; D=$1; mkdir -p "$D"; cd "$D"
pin() { git clone -q --filter=blob:none --no-checkout "$1" "$2"; (cd "$2" && { [ -n "${4:-}" ] && git sparse-checkout set --no-cone $4 || true; } && git checkout -q "$3"); echo "$2 $(git -C "$2" rev-parse HEAD)"; }
pin https://extgit.isec.tugraz.at/krypto/hadeshash.git hadeshash 208b5a164c6a252b137997694d90931b2bb851c5
pin https://github.com/solana-foundation/program-examples pe afbb92d6a6d00b94e240cc0cc1d1985474a6c8d2 '/cryptography/bn254-to-bls12-381/*'
pin https://github.com/jmagan/poseidon-bls12381-circom jmagan d4f60a7ee906aa2aa06179d6a3d2b7a8dbb2b36e
pin https://github.com/arkworks-rs/crypto-primitives ark 7816710fc19cd4d18d6239785dac8937d7b9b3ce '/crypto-primitives/src/sponge/* /crypto-primitives/src/crh/*'
pin https://github.com/Consensys/gnark-crypto gnark-crypto ab8d0bc4707b1dd0e20811be12807f269fdd3628 '/ecc/bls12-381/fr/*'
pin https://github.com/Consensys/gnark gnark 4807887a14cd3454bccde66415b826d1f3bc5620 '/std/hash/* /std/permutation/*'
pin https://github.com/iden3/circomlib circomlib 8852c3bc91e3ede890f2143f36457b25302abce2 '/circuits/poseidon*'
cp circomlib/circuits/poseidon.circom circomlib-poseidon.circom
pin https://github.com/s1fr0/slipway slipway 7183797ebec0f8fdc2dc67eda37b2bbbe087b5f6
pin https://github.com/khovratovich/poseidon-tools poseidon-tools 60075da7c0521d9493749a035b1f30d4eda37138
mkdir -p crate/x && curl -sSL -o crate/soroban-poseidon-25.0.1.crate https://static.crates.io/crates/soroban-poseidon/soroban-poseidon-25.0.1.crate && tar -xzf crate/soroban-poseidon-25.0.1.crate -C crate/x
echo "soroban-poseidon-25.0.1.crate $(shasum -a 256 crate/soroban-poseidon-25.0.1.crate | cut -c1-64)  (read: 3ea4815af86664539b3665fe5d2f3f8a87a6a8bf8186f22f2976497c362d370f)"
# Papers read in full. The ePrint server refuses automated downloads of PDFs (HTTP 403 with a browser check); these mirrors served them:
mkdir -p papers
curl -sSL -o papers/bariant2022-tosc.pdf https://ojs.ub.rub.de/index.php/ToSC/article/download/9850/9350
curl -sSL -o papers/gkr2025-tosc.pdf https://ojs.ub.rub.de/index.php/ToSC/article/download/12244/12051
curl -sSL -o papers/initiative.html https://www.poseidon-initiative.info/
curl -sSL -o papers/survey-2024-11-22.pdf "https://drive.google.com/uc?export=download&id=1bqmIk5I8s-4S9TQJO0xk26fnSSU0q_Hx"   # EF programme page: "Survey of attacks"
curl -sSL -o papers/starknet-report-hal-02883253.pdf "http://web.archive.org/web/20210813010321id_/https://hal.inria.fr/hal-02883253/document"  # "StarkNet security report"; HAL itself answers with a bot check
curl -sSL -o papers/ef-bounty-2025-details.md "https://hackmd.io/gW6ccot5QfSRXvgXqoL8GA/download"   # the 2025 bounty "details here" link
for p in "2026/1579 20260919192450" "2026/1692 20260924174714" "2026/1760 20260928162356" "2026/1792 20260907011348" "2026/1905 20260918234320" \
         "2026/967 20260527052620" "2026/1254 20260919192452" "2026/306 20260928065145" "2026/409 20260420163538" "2026/1969 20260924034555" \
         "2025/950 20250526220312" "2025/1916 20260527084525" "2025/2040 20251105212900" "2026/1281 20260918234324"; do set -- $p   # the Internet Archive's copies of the ePrint PDFs
  curl -sSL -o "papers/eprint-${1/\//-}.pdf" "http://web.archive.org/web/${2}id_/https://eprint.iacr.org/$1.pdf"; sleep 2; done
for i in 2026/1281 2020/179 2020/188 2020/500 2022/1403 2023/537 2024/310 2024/886 2025/937 2025/950 2025/954 2025/1916 2025/2040 2026/150 2026/306 2026/409 2026/967 \
         2026/1254 2026/1579 2026/1692 2026/1760 2026/1792 2026/1905 2026/1969 2026/3174; do curl -sSL -o "papers/abstract-${i/\//-}.html" "https://eprint.iacr.org/$i"; sleep 4; done
shasum -a 256 papers/*
