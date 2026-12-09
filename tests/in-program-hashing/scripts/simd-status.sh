#!/bin/bash
# On machine 1. The status line of each proposal these tests use, read from the public SIMD
# repository (solana-foundation/solana-improvement-documents, main), with the dates and subjects of the
# last commits that changed it; the head of pull request 714 (vector instructions) and its state from
# the public GitHub API, without a token. Output: logs/simd-status.log
set -u
H=~/in-program-new-tools; D=$H/simd-docs; LOG=$H/logs/simd-status.log
R=https://github.com/solana-foundation/solana-improvement-documents
{
echo "# $(date -u +%FT%TZ) $R"
[ -d $D/.git ] || git clone -q $R $D
git -C $D fetch -q origin main '+refs/pull/714/head:refs/remotes/pr/714'
echo "main is at $(git -C $D rev-parse origin/main), $(git -C $D log -1 --format=%cI origin/main)"
for n in 0529 0645 0174 0302 0388 0565; do
  f=$(git -C $D ls-tree --name-only origin/main proposals/ | grep "/$n-" | head -1)
  echo
  echo "### $f"
  [ -n "$f" ] || { echo "not on main"; continue; }
  git -C $D show origin/main:$f | sed -n '1,20p' | grep -E '^(simd|title|status|created|feature|supersedes|superseded-by|extends|development):'
  echo "last commits that changed it:"
  git -C $D log -4 --format='  %h %cs %s' origin/main -- $f
done
echo
echo "### pull request 714, head $(git -C $D rev-parse pr/714)"
git -C $D log -1 --format='head commit date: %cI' pr/714
for f in $(git -C $D diff --name-only origin/main...pr/714); do
  echo "file: $f"
  git -C $D show pr/714:$f | sed -n '1,20p' | grep -E '^(simd|title|status|created|feature):'
  echo "  mentions of a 52-bit or high multiply in the head text: $(git -C $D show pr/714:$f | grep -ciE 'madd52|52-bit|mulhi|mul_hi|high 64')"
  echo "  vector registers in the head text: $(git -C $D show pr/714:$f | grep -oiE '[0-9]+ vector registers|v[0-9]+ ?(-|to) ?v[0-9]+' | sort | uniq -c | tr '\n' ';')"
done
echo "commits of the pull request branch:"
git -C $D log --format='  %h %cs %s' origin/main..pr/714 | head -30
echo
echo "### GitHub API (no token)"
for n in 714 529 645; do
  curl -s https://api.github.com/repos/solana-foundation/solana-improvement-documents/pulls/$n | grep -E '^  "(number|state|title|draft|created_at|updated_at|merged_at|closed_at)"' | tr -s ' ' | tr '\n' ' '
  echo
done
} > $LOG 2>&1
echo done >> $LOG
