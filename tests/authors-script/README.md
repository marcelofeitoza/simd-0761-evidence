# The authors' scripts: constants, round numbers and published attacks

## What was run

The Poseidon authors' repository, `https://extgit.isec.tugraz.at/krypto/hadeshash.git` at commit `208b5a16`
(2023-05-02), the commit the proposal links. SageMath 10.10 and Python 3.12 on machine 1. Python 2.7 for the scripts
of 2019 and 2020. The scripts ran unchanged. Where a copy had to differ, for a control or a print statement, it
was made with `sed`, by cutting lines or by appending call lines, and the log prints the difference or the number
of lines kept.

Four questions. Rules R1 to R7 of `PASS-RULES.md` were written before the first run. R8 to R10 were added the same
day after the first runs. They restate checks that the scripts print.

1. Does the unchanged script give the proposal's 6,654 constants?
2. Does it give the proposal's round numbers, and where does the 57 at width 3 of other instances come from?
3. Do the script's own matrix checks pass?
4. How far do published attacks reach?

Copies of the authors' files are not included. `vm/history.sh` and `vm/history-runs.sh` read them from the
repository with `git show <commit>:<file>`. The logs quote lines of the authors' repository (MIT licence, Copyright
(c) 2019 Graz University of Technology) and passages of papers. Those lines remain their authors'.

## Result

Questions 1 to 3 pass. Question 4 is incomplete: seven texts were read as abstracts only (listed below).

| Check | Result | Log |
|---|---|---|
| `generate_params_poseidon.sage 1 0 255 t 5 128 r`, unchanged, widths 2 to 13, against the constants file | identical byte for byte, SHA-256 `1b3deaa9...f4bf` on both, 0 of 6,654 differ | `logs/vm/compare.log`, `logs/vm/gen/` |
| Control: one digit changed at 40 places | 40 of 40 seen | `logs/vm/compare.log` |
| Round numbers from the current script, with margin | 8 and 56 for widths up to 5, 8 and 57 above | `logs/vm/rounds.log` |
| Every version of the authors' round-number code, 2019 to 2023 | none gives 57 at width 3. All versions since June 2020 give the proposal's numbers at every width | `logs/vm/history-runs.log`, `logs/vm/hist-runs/` |
| The script's three matrix checks at every width | pass at all 12 widths | `logs/vm/gen/*/poseidon_params_*.txt` |
| Control: four weak matrices | all four fail | `logs/vm/controls2.log` |
| The authors' width-3 permutation with 56 partial rounds and these constants, input [0, 1, 2] | state element 0 is the proposal's hash of (1, 2) | `logs/vm/controls.log` |
| History of the repository | read whole, see below | `logs/history.log` |
| Other libraries | `poseidon-bls12381-circom` equal at all 12 widths, `soroban-poseidon` 25.0.1 at widths 2 to 6 | `logs/compat.log` |

### 56 and 57 at width 3

The 57 of the authors' paper (Table 2) and of their published instance files is 56 rounded up to a multiple of the
width. The same rounding gives 60 at width 5. `Bn254X5` uses the rounded numbers. The history, from `logs/history.log`:

- 2020-06-18 to 2020-09-07: the published width-3 file for this field had 56 partial rounds and the proposal's
  constants.
- 2020-09-07: 56 became 57 and 57 became 60, with a header comment that the number is raised to the closest multiple
  of the width.
- 2021-03-31: the authors set 56 for widths 3 and 5 in their published files, "in order to match the results from
  `code/calc_round_numbers.py`". Those files have exactly the proposal's constants, and run unchanged they give the
  proposal's hashes.
- 2021-04-01: they went back to 57 and 60. No reason is given.

So 56 is what the authors' procedure outputs, and 57 is a choice the authors made for their published files. Rounding
up at every width would change the constants at ten widths and 80 of the 96 vectors (`logs/cost-model.log`).

### Speed of the rounded numbers

Timed on machine 2, one core, new inputs for every hash, 3 runs of 2 builds (`logs/vm/timing-run.log`): 57 instead of
56 at width 3 costs 1.5 to 2.2 percent more time. The rounded numbers of `Bn254X5` cost 12.8 to 14.6 percent more at
width 11, 4.1 to 4.7 at width 12 and 11.8 to 12.3 at width 13. One of 24 lines is an outlier at 22.0 percent.
Machine 2 was also running another test at the time.

The log also prints each time against the provisional cost at 33 ns per compute unit (column `patched/price`): 0.93
to 1.18 over both builds, so the patched crate takes up to 18 percent longer than that rate allows, on a machine that
was running another test. 33 ns is a figure written into the timing program, not a measured limit. The cost is the
subject of `../price/`, not of this test.

### Attacks

`reach/reach.c` computes how many rounds the published univariate attack reaches under each cost model
(`logs/reach.log`). This is arithmetic from the papers' formulas, not a bound and not an attack run.

- Costed as in ePrint 2026/150, it reaches 49 rounds at width 3 and above and 48 at width 2. The set has 64 or 65,
  which leaves 15 or 16.
- On the Ethereum Foundation's own attack estimates it reaches 54, which leaves 10 or 11.
- No paper read reaches the full instance below 2^128.
- One 2026 paper (ePrint 2026/1760) breaks a full-round Poseidon instance whose matrix is chosen after the
  constants. Here one seeded stream gives the constants and then the matrix (`logs/vm/controls2.log`, R3: one matrix
  draw per width, no redraw). ePrint 2026/1579 is quoted in `logs/papers-quotes.log` only for what it is not.
- Smaller margins in the same log: 6 or 7 rounds if the Ethereum Foundation's security labels are read as attack
  costs (they are inputs of the round-number script, not costs); 5 rounds at width 13 under a round skip that no
  paper claims for this structure; 7 rounds over the interpolation bound of the 2019 paper.

`logs/papers.log` lists every text opened, with a checksum. `logs/papers-quotes.log` has the passages relied on.

## What it does not show

- The full text of ePrint 2020/179, 2020/188, 2020/500, 2024/310 (withdrawn), 2024/886, 2026/3174 and of the October
  revision of ePrint 2026/1692. They were read as abstracts only. Rule R7 asks for every listed paper in full, so
  R7 is incomplete.
- ePrint 2022/1403 is in the list by mistake. It is a paper on another subject. Which identifier was meant is not
  recorded.
- Papers without the word "Poseidon" in the title. The search could have missed some.
- Any attack run, even on a reduced instance.
- Why the authors round to a multiple of the width, and why they reverted on 2021-04-01.
- Which cost model is right, and whether reading state element 0 matters. Those are questions for a cryptographer.
- Anything about validators.

## Repeat it

On a Linux x86-64 machine with room for SageMath. The runs here used machine 1 (64 threads), and the scripts start
12 to 24 Sage processes at once. Copy `vm/*.sh` and the constants file (as `params.txt`) into `~/authors-script`,
then:

    bash setup.sh        # SageMath from conda-forge and the authors' repository
    bash run-gen.sh; bash compare.sh; bash controls.sh; bash controls2.sh
    bash rounds.sh; bash history.sh; bash history-runs.sh
    bash timing-build.sh; bash timing-run.sh

The timing step needs `timing/` as `~/authors-script/timing`, `logs/vm/timing-Cargo.lock` as its `Cargo.lock`, the
patched solana-poseidon crate as `~/authors-script/patched-solana-poseidon` (`../patch-unit-checks/README.md` says
how to make it) and Rust 1.98.1. These steps were not run again from this folder.

With a C compiler only:

    cc -O2 -o reach.bin reach/reach.c -lm && ./reach.bin
    ./fetch-sources.sh /an/empty/folder      # public sources at the commits read
    ./compat.sh /an/empty/folder ../../assets/simd-0761/bls12381_x5_params.txt
    ./cost-model.sh

`papers.sh` and `papers-quotes.sh` made `logs/papers.log` and `logs/papers-quotes.log`. They cannot be repeated from
`fetch-sources.sh` alone: four full texts (ePrint 2019/458, 2023/537, 2025/937, 2026/150) were saved from
eprint.iacr.org in a browser on 2026-12-07, and `logs/papers.log` has their SHA-256. `initiative.html` is a live
page, so its checksum differs between `logs/papers.log` and `logs/fetch-sources.log`.

Notes on the logs:

- `logs/vm/controls.log` is from the first version of `vm/controls.sh`. Three of its sections are wrong and must be
  ignored. C6 compared a line that the authors' test vector file does not contain. R3 and the R2 control ran the
  unchanged script, because the `sed` patterns missed its CRLF line ends, so the weak matrices appear to pass there.
  `logs/vm/controls2.log` has the three checks done correctly.
- Each log in `logs/vm/hist-runs/` is named after what ran: `calc_<commit>_<width>.log`, `gp_<commit>_<width>.log`,
  `perm_<commit>_<width>.log`, `grain_<width>_<RP>.log`.
- `logs/vm/setup.log` ends with a traceback from `sage --version` called outside its environment. The installation
  itself succeeded (`logs/vm/versions.log`).
- No script for `logs/vm/versions.log` is included. It was written by hand-typed commands. The command that
  captured each log appended the last line `done` or `exit 0`.
- Three control bytes that `pdftotext` left in `logs/papers-quotes.log` were removed.
