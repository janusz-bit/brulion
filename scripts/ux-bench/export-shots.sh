#!/usr/bin/env bash
# export-shots.sh <round-dir> <dest> — a round's judged screenshots into the repository
# (docs/UX-BENCHMARK.md "Round N"): the judged variants' runs (lib/primary.mjs) as WebP (quality 70,
# full size) with their result.json, plus the results; under ~15 MB for a round. Needs ImageMagick
# (`magick`) on PATH or in MAGICK. Brulion's old look (desktop-dark-old) comes too, for the "New look" comparison.
set -euo pipefail
src="${1:?usage: export-shots.sh <round-dir> <dest>}"
dest="${2:?usage: export-shots.sh <round-dir> <dest>}"
magick="${MAGICK:-magick}"
rm -rf "$dest"
mkdir -p "$dest"
for pair in brulion/desktop-dark-new brulion/desktop-dark-old brulion/phone-dark-new obsidian/desktop-dark obsidian/phone-dark \
  t3code/desktop-dark t3code/phone-dark; do
  [[ -d "$src/runs/$pair" ]] || continue
  for run in "$src/runs/$pair"/*/; do
    scenario="$(basename "$run")"
    case "$pair" in */phone-*) [[ "$scenario" == phone ]] || continue ;; esac
    out="$dest/$pair/$scenario"
    mkdir -p "$out"
    cp "$run/result.json" "$out/"
    for png in "$run"/[0-9]*.png; do
      [[ -e "$png" ]] || continue
      "$magick" "$png" -quality 70 -define webp:method=6 "$out/$(basename "${png%.png}").webp"
    done
  done
done
[[ -d "$src/results" ]] && cp "$src/results/results.md" "$src/results/results.json" "$dest/"
[[ -f "$src/manifest.json" ]] && cp "$src/manifest.json" "$dest/"
du -sh "$dest"
