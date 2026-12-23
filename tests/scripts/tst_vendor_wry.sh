#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Tests scripts/vendor-wry.sh, and with it the committed copy: src-tauri/vendor/wry is wry's package
# of crates.io with src-tauri/vendor/wry.patch on it and nothing else, and a copy that is not is
# refused. Downloads the package once (its checksum stands in the script).
#
# Usage: tests/scripts/tst_vendor_wry.sh [repository root]
set -euo pipefail

root=$(realpath -- "${1:-$(dirname -- "${BASH_SOURCE[0]}")/../..}")
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

version=$(sed -n 's/^VERSION=//p' "$root/scripts/vendor-wry.sh")
curl --fail --silent --show-error --location --retry 3 --output "$tmp/wry.crate" \
  "https://static.crates.io/crates/wry/wry-$version.crate"

failed=0
# A repository of its own to spoil.
fresh() {
  rm -rf "$tmp/repo"
  mkdir -p "$tmp/repo/scripts" "$tmp/repo/src-tauri"
  cp "$root/scripts/vendor-wry.sh" "$tmp/repo/scripts/"
  cp -R "$root/src-tauri/vendor" "$tmp/repo/src-tauri/"
}
# expect <what> <exit code> <words of the output> <arguments…>
expect() {
  local what=$1 code=$2 words=$3 output status=0
  shift 3
  output=$("$tmp/repo/scripts/vendor-wry.sh" --crate "$tmp/wry.crate" "$@" 2>&1) || status=$?
  if [[ $status -eq $code && $output == *"$words"* ]]; then
    echo "ok: $what"
  else
    echo "FAILED: $what (exit $status, expected $code and \"$words\")" >&2
    tail -n 20 <<< "$output" >&2
    failed=1
  fi
}

fresh
expect "the committed copy is wry with the patch" 0 "is wry $version with the patch" --check

echo '// żółw' >> "$tmp/repo/src-tauri/vendor/wry/src/lib.rs"
expect "a changed file is refused" 1 "+// żółw" --check
expect "the copy is made anew" 0 "wrote src-tauri/vendor/wry"
expect "… and is right again" 0 "with the patch" --check

echo 'mod x;' > "$tmp/repo/src-tauri/vendor/wry/src/obcy.rs"
expect "a file wry does not have is refused" 1 "obcy.rs" --check

fresh
rm "$tmp/repo/src-tauri/vendor/wry/LICENSE-MIT"
expect "a missing file is refused" 1 "LICENSE-MIT" --check

fresh
sed -i.bak 's/bounded(8)/bounded(9)/' "$tmp/repo/src-tauri/vendor/wry.patch"
expect "a patch for another wry is refused" 1 "does not apply" --check

fresh
printf 'x' >> "$tmp/wry.crate"
expect "a package with another checksum is refused" 1 "SHA-256" --check

exit "$failed"
