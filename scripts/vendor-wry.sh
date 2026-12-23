#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Brulion's copy of wry (src-tauri/vendor/wry, taken by `[patch.crates-io]` in
# src-tauri/Cargo.toml): the package of crates.io with src-tauri/vendor/wry.patch on it and nothing
# else. Why there is one, and when it goes: docs/ANDROID.md "The copy of wry".
#
# Usage:
#   scripts/vendor-wry.sh            makes the copy anew
#   scripts/vendor-wry.sh --check    fails with the differences when the copy is anything else
#                                    (CI: script-tests.yml)
#   --crate FILE                     the package from a file instead of static.crates.io; its
#                                    checksum is checked all the same
#
# A new version of wry: change VERSION and SHA256 (the `checksum` of `wry` in Cargo.lock without
# the patch), run this, mend the patch if it no longer applies, and run
# `cargo test --test wry_main_queue` in src-tauri.
set -euo pipefail
VERSION=0.57.4
SHA256=2c7bdc0b007462dd8a6cdb598e131e6899efa7eec16afdab4ee94b33f344c705
# What a build does not read.
LEFT_OUT=(.cargo .cargo_vcs_info.json .gitignore .license_template CHANGELOG.md Cargo.lock
  Cargo.toml.orig MOBILE.md SECURITY.md examples renovate.json)

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
copy="$root/src-tauri/vendor/wry"
patch_file="$root/src-tauri/vendor/wry.patch"

die() {
  echo "vendor-wry: $*" >&2
  exit "${code:-2}"
}

check=false
crate=""
while [[ $# -gt 0 ]]; do
  case $1 in
    --check) check=true; shift ;;
    --crate) [[ $# -ge 2 ]] || die "--crate requires a file"; crate=$2; shift 2 ;;
    -h | --help) awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$0"; exit 0 ;;
    *) die "unknown option $1" ;;
  esac
done

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
if [[ -z $crate ]]; then
  crate="$work/wry.crate"
  curl --fail --silent --show-error --location --retry 3 --output "$crate" \
    "https://static.crates.io/crates/wry/wry-$VERSION.crate" || code=1 die "wry $VERSION cannot be downloaded"
fi
sum=$(sha256sum "$crate" | cut -d' ' -f1)
[[ $sum == "$SHA256" ]] || code=1 die "the package's SHA-256 is $sum, not $SHA256"

tar -xzf "$crate" -C "$work"
new="$work/wry-$VERSION"
for name in "${LEFT_OUT[@]}"; do
  rm -rf "${new:?}/$name"
done
# Without the examples: cargo refuses a section whose file is not there.
awk '/^\[/ { keep = $0 != "[[example]]" } keep || !seen { print } /^\[/ { seen = 1 }' \
  "$new/Cargo.toml" > "$work/Cargo.toml"
mv "$work/Cargo.toml" "$new/Cargo.toml"
patch --quiet --strip=1 --fuzz=0 --no-backup-if-mismatch --directory="$new" < "$patch_file" ||
  code=1 die "src-tauri/vendor/wry.patch does not apply to wry $VERSION"

if $check; then
  diff --recursive --unified "$new" "$copy" ||
    code=1 die "src-tauri/vendor/wry is not wry $VERSION with src-tauri/vendor/wry.patch (run scripts/vendor-wry.sh)"
  echo "vendor-wry: src-tauri/vendor/wry is wry $VERSION with the patch"
else
  rm -rf "$copy"
  mkdir -p "$copy"
  cp -R "$new/." "$copy/"
  echo "vendor-wry: wrote src-tauri/vendor/wry (wry $VERSION with the patch)"
fi
