#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Recompute the hash of the npm dependencies in nix/packages/tauri-npm-deps.nix from web/package-lock.json.
# The root version fields (.version and .packages[""].version) are normalized to "0.0.0" in a
# temporary copy before hashing (matching nix/packages/tauri-npm-deps.nix and nix/packages/tauri.nix), so routine
# release version bumps do not invalidate the hash; run this script whenever dependencies in
# web/package-lock.json change and commit both files together.
#
# Usage: scripts/update-nix-npm-hash.sh [--check]
#   --check  only compare: exit 1 when nix/packages/tauri-npm-deps.nix is out of date (CI, pre-commit)
# Exit status 2: the hash could not be computed (no nix, network, unexpected file layout).
#
# The hash comes from prefetch-npm-deps of the nixpkgs pinned in flake.lock, the same tool
# fetchNpmDeps runs in the build. Cargo needs no hash: nix/packages/tauri.nix vendors the crates straight
# from src-tauri/Cargo.lock (only git dependencies would need `outputHashes`).
set -euo pipefail

ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT"

FILE=nix/packages/tauri-npm-deps.nix
LOCKFILE=web/package-lock.json
HASH_LINE='^  hash = ("sha256-[A-Za-z0-9+/]*=*"|lib\.fakeHash);$'

die() { printf 'error: %s\n' "$*" >&2; exit 2; }

check=0
for arg in "$@"; do
  case $arg in
    --check) check=1 ;;
    -h | --help)
      awk 'NR > 2 && /^#/ { sub(/^# ?/, ""); print; next } NR > 2 { exit }' "${BASH_SOURCE[0]}"
      exit 0
      ;;
    *) die "unknown argument $arg (see --help)" ;;
  esac
done

command -v nix >/dev/null 2>&1 || die "nix is not installed"
[[ -f $LOCKFILE ]] || die "$LOCKFILE not found"
[[ -f $FILE ]] || die "$FILE not found"

matches=$(grep -Ec -- "$HASH_LINE" "$FILE" || true)
[[ $matches == 1 ]] || die "expected exactly one 'hash = \"sha256-...\";' (or lib.fakeHash) line in $FILE"

current=$(sed -En 's/^  hash = ("(sha256-[^"]*)"|(lib\.fakeHash));$/\2\3/p' "$FILE")

tmp=$(mktemp -d)
cleanup() { rm -rf -- "${tmp:-}"; }
trap cleanup EXIT

normalized="$tmp/package-lock.json"
echo "Normalizing root version in $LOCKFILE..." >&2
nix --extra-experimental-features 'nix-command flakes' \
  run --inputs-from . nixpkgs#jq -- \
  '.version = "0.0.0" | .packages[""].version = "0.0.0"' "$LOCKFILE" > "$normalized" \
  || die "jq normalization of $LOCKFILE failed (see above)"

echo "Fetching the npm dependencies of $LOCKFILE (prefetch-npm-deps)..." >&2
# NPM_FETCHER_VERSION must match `fetcherVersion` of fetchNpmDeps (default 1).
new=$(
  NPM_FETCHER_VERSION=1 nix --extra-experimental-features 'nix-command flakes' \
    run --inputs-from . nixpkgs#prefetch-npm-deps -- "$normalized"
) || die "prefetch-npm-deps failed (see above)"
new=${new##*$'\n'}
[[ $new =~ ^sha256-[A-Za-z0-9+/]+=*$ ]] || die "unexpected output of prefetch-npm-deps: $new"

if [[ $new == "$current" ]]; then
  echo "$FILE is up to date ($new)."
  exit 0
fi

if ((check)); then
  printf '%s is out of date (%s changed):\n  has:    %s\n  should: %s\n' \
    "$FILE" "$LOCKFILE" "$current" "$new" >&2
  printf 'Run scripts/update-nix-npm-hash.sh and commit %s together with %s.\n' \
    "$FILE" "$LOCKFILE" >&2
  exit 1
fi

sed -Ei "s#^  hash = (\"sha256-[^\"]*\"|lib\.fakeHash);\$#  hash = \"$new\";#" "$FILE"
echo "Updated $FILE: $current -> $new"
