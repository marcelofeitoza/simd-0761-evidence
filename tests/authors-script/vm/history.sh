#!/bin/bash
# Where 56 and 57 come from in the authors' own repository: its whole history, read with git only.
# Second version (2026-12-08). The first version read only the first line of a round_constants list that runs over several
# lines, and so reported 142 of 192 constants for the June 2020 file. Every list is now read whole: from the line that starts
# "round_constants = " (or "MDS_matrix = ") to the line that ends with "]".
#   bash history.sh [repository] [proposal's constants file]
G=${1:-$HOME/authors-script/hadeshash}; P=${2:-$HOME/authors-script/params.txt}
cd "$G" || exit 1
T=$(mktemp -d)
H3=3fb8310b0e962b75bffec5f9cfcbf3f965a7b1d2dcac8d95ccb13d434e08e5fa   # proposal: hash(1, 2), t = 3
H5=2ebfd520dd8b5f26dfdc74e4ca0861495e119e6b43f7df3369dbb2f190cd5866   # proposal: hash(1, 2, 3, 4), t = 5
block() { sed -n "/^T $1 /,/^T /p" "$P" | grep -v '^T'; }                # the proposal's t-block: round constants, then the matrix
block 3 > $T/p3; block 5 > $T/p5
# whole list, one hex number per line, without 0x
list() { awk -v k="^$1 = " '$0 ~ k {f=1} f {print} f && /\][[:space:]]*$/ && !/\[\[/ {exit} f && /\]\][[:space:]]*$/ {exit}' "$2" | grep -oE "0x[0-9a-fA-F]+" | sed 's/^0x//' | tr 'A-F' 'a-f'; }
val() { grep -E "^$1 = " "$2" | head -1 | sed -E "s/^$1 = //" | tr -d '\r'; }
echo "== git HEAD: $(git rev-parse HEAD)"
echo
echo "== A. every commit that touches the BLS12-381 or BN254 instance files, test_vectors.txt or README.md"
git log --format="%h %ad %an: %s" --date=iso -- code/poseidonperm_x5_255_3.sage code/poseidonperm_x5_255_5.sage code/poseidonperm_x5_254_3.sage \
    code/poseidonperm_x5_254_5.sage code/test_vectors.txt README.md | cat
echo
echo "== B. the BLS12-381 instance files (255 bits) at every commit that touches them: R_F, R_P, how many constants the whole list has,"
echo "      and whether round constants + matrix equal the proposal's block for that width (the proposal: t=3 and t=5 both have R_P = 56)"
for c in $(git log --format=%h --reverse -- code/poseidonperm_x5_255_3.sage code/poseidonperm_x5_255_5.sage); do
  d=$(git log -1 --format=%ad --date=short $c)
  for w in 3 5; do f=code/poseidonperm_x5_255_$w.sage
    git show $c:$f > $T/f 2>/dev/null || { echo "$c $d t=$w: file absent"; continue; }
    list round_constants $T/f > $T/rc; list MDS_matrix $T/f > $T/m; cat $T/rc $T/m > $T/all
    rf=$(val R_F $T/f); rp=$(val R_P $T/f); need=$(( (rf + rp) * w ))
    if cmp -s $T/all $T/p$w; then eq="EQUAL to the proposal's t=$w block ($(wc -l < $T/all) numbers)"
    else eq="differs from the proposal's t=$w block; numbers in common: $(comm -12 <(sort $T/all) <(sort $T/p$w) | wc -l)"; fi
    echo "$c $d t=$w: R_F=$rf R_P=$rp round constants $(wc -l < $T/rc) (needs $need), matrix entries $(wc -l < $T/m); $eq"
  done
done
echo
echo "== C. test_vectors.txt at every commit that touches it: element 0 of the output for [0,1,2] (t=3) and [0,1,2,3,4] (t=5), 255 bits"
echo "      (the proposal: t=3 $H3, t=5 $H5)"
for c in $(git log --format=%h --reverse -- code/test_vectors.txt); do
  d=$(git log -1 --format=%ad --date=short $c)
  git show $c:code/test_vectors.txt > $T/tv 2>/dev/null || { echo "$c $d: absent"; continue; }
  for w in 3 5; do
    o=$(awk -v h="# poseidonperm_x5_255_$w" '$0==h{f=1} f&&/^Output:/{getline; print; exit}' $T/tv | grep -oE "0x[0-9a-f]+" | head -1 | sed 's/^0x//')
    e=$([ $w = 3 ] && echo $H3 || echo $H5)
    s=$o; [ ${#o} -gt 64 ] && s="${o:0:24}... (${#o} hex digits: before 2021-03-07 the file gave the whole state as one number)"
    echo "$c $d t=$w: state[0] = ${s:-none}  $([ "$o" = "$e" ] && echo 'EQUALS the proposal' || echo 'differs from the proposal')"
  done
done
echo
echo "== D. README.md: every added or removed line, commit by commit"
for c in $(git log --format=%h --reverse -- README.md); do
  echo "-- $c $(git log -1 --format='%ad %an: %s' --date=iso $c)"
  git show --format= $c -- README.md | grep -E '^[-+]' | grep -v -E '^(\+\+\+|---)' | grep -v -E '^[-+][[:space:]]*$' | cut -c1-260
done
echo
echo "== E. the round-number lines of the deprecated generator's header and of the calculator's own call lines, before and after"
echo "      2020-09-07 (d9c525e), 2021-03-31 (59898e2) and 2021-04-01 (659de89)"
for c in d9c525e 59898e2 659de89; do echo "-- $c $(git log -1 --format='%ad %s' --date=short $c)"
  git show --format= $c -- code/generate_parameters_grain.sage code/calc_round_numbers.py | grep -E '^[-+](# Note|# GF\(p\), alpha=5, N = (765|1275|762|1270)|print\(calc_final|exit)' | cut -c1-150; done
echo
echo "== F. every line of any version that says 'multiple'"
git grep -n -i "multiple" $(git rev-list --all) -- code | sed -E 's/^([0-9a-f]{7})[0-9a-f]*/\1/' | sort -u -t: -k2,4 | cat
echo
echo "== G. the permutation code of the instance files: 2020-06-18 (d9382db) against 2021-03-07 (26ddaa9), t=3, lines without constants"
git diff d9382db 26ddaa9 -- code/poseidonperm_x5_255_3.sage | grep -E '^[-+]' | grep -v -E "0x[0-9a-f]{16}|^(\+\+\+|---)" | grep -E 'MDS_matrix_field|R_f|Last|matrix mul|R_P' | cut -c1-140
echo
echo "== H. the June 2020 t=3 file in detail (d9382db): lines of the round_constants list and their lengths"
git show d9382db:code/poseidonperm_x5_255_3.sage > $T/j3
awk '/^round_constants = /{f=1} f{printf "line %d: %d characters, %d numbers\n", NR, length($0), gsub(/0x[0-9a-f]+/, "&")} f && /\]$/{exit}' $T/j3
echo "the first version of this script read line 10 only: $(grep -E '^round_constants = ' $T/j3 | grep -oE '0x[0-9a-f]{64}' | wc -l) numbers"
echo "read whole: $(list round_constants $T/j3 | wc -l) round constants + $(list MDS_matrix $T/j3 | wc -l) matrix entries"
cmp <(list round_constants $T/j3; list MDS_matrix $T/j3) $T/p3 && echo "cmp: no difference from the proposal's t=3 block (192 + 9 numbers)"
echo "control: the same comparison against the proposal's t=5 block: $(cmp -s <(list round_constants $T/j3; list MDS_matrix $T/j3) $T/p5 && echo EQUAL || echo different)"
wait; sleep 1; rm -rf $T   # wait: cmp -s can stop reading before a process substitution ends
