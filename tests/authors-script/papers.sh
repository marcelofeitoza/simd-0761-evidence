#!/bin/bash
# Lists every paper page and full text read for this test: identifier, title, authors, dates, how it was read, sha256 of the saved copy.
#   ./papers.sh <folder with abstract-*.html from fetch-sources.sh> <folder with full texts>
# Second version (2026-12-08): the full texts of 14 ePrint papers came from the Internet Archive's copies of the PDFs (snapshot
# times in fetch-sources.sh), and three documents of the EF programme page were added (survey, StarkNet report, 2025 bounty details).
A=$1; F=$2
meta() { grep -o "<meta name=\"$1\" content=\"[^\"]*\"" "$3" | sed -E 's/.*content="([^"]*)"/\1/' | sed 's/&#39;/'"'"'/g; s/&amp;/\&/g; s/\\&#34;/"/g' | head -${2}; }
echo "== ePrint abstract pages (opened: https://eprint.iacr.org/<id>; the server refused automated PDF downloads, HTTP 403 with a browser check)"
for f in "$A"/abstract-*.html; do id=$(basename "$f" .html | sed 's/abstract-//; s/-/\//')
  echo "$id | $(meta citation_title 1 "$f") | $(meta citation_author 12 "$f" | paste -sd ';' -) | $(grep -oE '[0-9]{4}-[0-9]{2}-[0-9]{2}: (received|approved|revised|last|withdrawn)' "$f" | paste -sd ',' -) | sha256 $(shasum -a 256 "$f" | cut -c1-16)"; done
echo "== full texts read (eprint-*: from eprint.iacr.org, directly on 2026-12-07 or through web.archive.org; see fetch-sources.sh)"
for f in "$F"/*; do t=""
  case "$f" in *.pdf) t=" | $(pdfinfo "$f" 2>/dev/null | grep -E '^Pages' | tr -s ' ') | first line: $(pdftotext -l 1 "$f" - 2>/dev/null | grep -m1 -E '[A-Za-z]{3}' | tr -s ' ' | cut -c1-90)";; esac
  echo "$(basename "$f")$t | sha256 $(shasum -a 256 "$f" | cut -c1-64)"; done
