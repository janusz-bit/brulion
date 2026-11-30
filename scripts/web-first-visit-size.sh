#!/usr/bin/env bash
# What a first visit of a built site downloads, against M5's gate for the browser (docs/ATRAMENT.md
# "M5 in the browser": under 6 MB): every file of the site compressed as a server would send it
# (brotli -q 11, gzip -9), summed. An upper bound of the first visit (a site's icons and its service
# worker's extra files count too). Reports; the exit code is 0 either way.
#
#   scripts/web-first-visit-size.sh NAME DIR [GATE_MB]     # GATE_MB default 6
set -euo pipefail
name=$1
dir=$2
gate=${3:-6}
br=0
gz=0
raw=0
while IFS= read -r -d '' f; do
    raw=$((raw + $(stat -c%s "$f")))
    gz=$((gz + $(gzip -9c "$f" | wc -c)))
    br=$((br + $(brotli -c -q 11 "$f" | wc -c)))
done < <(find "$dir" -type f -print0)
mb() { awk -v b="$1" 'BEGIN { printf "%.2f MB", b / 1000000 }'; }
verdict=$(awk -v b="$br" -v g="$gate" 'BEGIN { print (b <= g * 1000000) ? "under the gate" : "over the gate" }')
echo "$name: first visit $(mb "$br") brotli ($(mb "$gz") gzip, $(mb "$raw") raw) — M5's gate ${gate} MB: $verdict"
