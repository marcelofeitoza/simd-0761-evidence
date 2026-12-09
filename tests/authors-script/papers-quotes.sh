#!/bin/bash
# The passages of each full text that the README relies on, printed from the saved copies (pdftotext -layout), so that a reader can
# check every attack claim without opening 22 PDFs. Each block names the file, its sha256 and the search string.
#   ./papers-quotes.sh <folder with full texts, as listed in logs/papers.log>
F=$1; T=$(mktemp -d)
q() { f="$F/$1"; [ -f "$f" ] || { echo "### $1: MISSING"; return; }
  case "$f" in *.pdf) pdftotext -layout "$f" $T/x.txt 2>/dev/null;; *) cp "$f" $T/x.txt;; esac
  echo "### $1 (sha256 $(shasum -a 256 "$f" | cut -c1-16)) | search: $2"
  grep -n -m1 -A "$3" -- "$2" $T/x.txt | sed 's/^/    /' | tr -s ' ' | cut -c1-170; echo; }
q bariant2022-tosc.pdf "General case (" 3
q bariant2022-tosc.pdf "Second round. When" 2
q eprint-2026-150.pdf "For the CICO-1 problem on Poseidon-256" 3
q eprint-2026-150.pdf "Poseidon-256        Poseidon" 4
q eprint-2026-150.pdf "Poseidon-256         6     8" 4
q ef-bounty-2025-details.md "To produce an instance with" 1
q ef-bounty-2025-details.md "Poseidon-256              | 31" 0
q ef-bounty-2025-details.md "Poseidon-256              | 36" 0
q ef-bounty-2025-details.md "Poseidon-256              | 38" 0
q ef-bounty-2025-details.md "Poseidon-256              | 50" 0
q ef-bounty-2025-details.md "Poseidon-256              | 149" 0
q survey-2024-11-22.pdf "Name           Field" 7
q survey-2024-11-22.pdf "Following a bounty call" 5
q survey-2024-11-22.pdf "R = 65 we obtain" 1
q starknet-report-hal-02883253.pdf "None of the" 4
q starknet-report-hal-02883253.pdf "complexity 𝑞 on HadesMiMC" 1
q eprint-2025-1916.pdf "For 128-bit security, the estimation script" 9
q eprint-2025-1916.pdf "It is crucial to remark" 3
q eprint-2026-1792.pdf "stance with t = 24, α = 7" 4
q eprint-2026-1792.pdf "Table C.1: Number of internal rounds" 16
q eprint-2026-1792.pdf "We fix rF = 6" 3
q eprint-2026-967.pdf "Considering preimage attacks in sponge mode" 4
q eprint-2026-1692.pdf "We present GSR" 3
q eprint-2026-1692.pdf "results apply to the Poseidon structure" 1
q eprint-2026-1579.pdf "matrices; it is not an attack" 1
q eprint-2026-1760.pdf "A standard way to avoid such adaptive" 3
q eprint-2026-1760.pdf "L + 2 ≤ t" 3
q eprint-2026-1905.pdf "any attack on full versions" 1
q eprint-2026-1254.pdf "extending coefficient cancellation" 3
q eprint-2025-2040.pdf "do not threaten the security" 1
q eprint-2026-1969.pdf "Remark 9. For the special case of CICO-1" 1
q eprint-2026-1281.pdf "When the AO per-" 6
q eprint-2026-306.pdf "the 128-bit security of Poseidon2(b) with respect to" 1
q eprint-2026-409.pdf "we do not obtain meaningful forgeries" 1
q eprint-2019-458.pdf "Instance (S-box: f (x) = x5 )" 8
rm -rf $T
