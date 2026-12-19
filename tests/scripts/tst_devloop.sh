#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Tests scripts/devloop.sh: syntax check, --help, --dry-run plans (--fast, --rust [crate], --web,
# --full), deterministic per-checkout CARGO_TARGET_DIR isolation (including Polish paths and
# DEVLOOP_TARGET_DIR / XDG_CACHE_HOME overrides), and rejection of unknown flags.
#
# Usage: tests/scripts/tst_devloop.sh [path/to/devloop.sh [repository root]]
set -euo pipefail

script=$(realpath -- "${1:-$(dirname -- "${BASH_SOURCE[0]}")/../../scripts/devloop.sh}")
root=$(realpath -- "${2:-$(dirname -- "$script")/..}")
[[ -f $script ]] || {
  echo "no $script" >&2
  exit 2
}

tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

failed=0
pass() { printf 'PASS   : %s\n' "$1"; }
fail() {
  printf 'FAIL!  : %s\n' "$1"
  failed=$((failed + 1))
}
expect() {
  local what=$1
  shift
  if "$@"; then pass "$what"; else fail "$what"; fi
}

status=0
out=""
err=""
run_devloop() {
  status=0
  out=$(bash "$script" "$@" 2>"$tmp/err") || status=$?
  err=$(<"$tmp/err")
}
has() { grep -qF -- "$1" <<<"$out"; }
err_has() { grep -qF -- "$1" <<<"$err"; }

# 1. Syntax check
expect "scripts/devloop.sh passes bash -n" bash -n "$script"

# 2. --help and -h
run_devloop --help
expect "--help exits 0" test "$status" = 0
expect "--help documents --fast" has "--fast"
expect "--help documents --rust" has "--rust"
expect "--help documents --web" has "--web"
expect "--help documents --dry-run" has "--dry-run"
expect "--help documents CARGO_TARGET_DIR" has "CARGO_TARGET_DIR"

run_devloop -h
expect "-h exits 0" test "$status" = 0

# 3. Default / --fast --dry-run plan
fake_cache="$tmp/xdg-cache"
mkdir -p -- "$tmp/checkout-a/rust" "$tmp/checkout-a/web" "$tmp/checkout-żółć/rust" "$tmp/checkout-żółć/web"

status=0
out=$(env -u DEVLOOP_TARGET_DIR XDG_CACHE_HOME="$fake_cache" bash "$script" --root "$tmp/checkout-a" --fast --dry-run 2>"$tmp/err") || status=$?
expect "--fast --dry-run exits 0" test "$status" = 0
expect "--fast --dry-run includes rust-bridge-check.py" has "rust-bridge-check.py"
expect "--fast --dry-run includes sync-versions.py" has "sync-versions.py"
expect "--fast --dry-run includes recursion-audit.py" has "recursion-audit.py"
expect "--fast --dry-run includes cargo fmt" has "cargo fmt --all --check"
expect "--fast --dry-run includes cargo metadata --locked" has "cargo metadata --format-version 1 --locked"
expect "--fast --dry-run includes web typecheck" has "run typecheck"
expect "--fast --dry-run includes web lint" has "run lint"
expect "--dry-run does not create rust/target inside checkout" test ! -e "$tmp/checkout-a/rust/target"
expect "--dry-run does not create cache dir on disk" test ! -e "$fake_cache"

target_a1=$(printf '%s\n' "$out" | awk -F= '/^devloop: CARGO_TARGET_DIR=/{print $2}')
expect "CARGO_TARGET_DIR lives under XDG_CACHE_HOME/brulion-devloop/<16-hex>" \
  grep -Eq "^${fake_cache}/brulion-devloop/[0-9a-f]{16}$" <<<"$target_a1"

# 4. Determinism & per-checkout isolation (including Polish path)
out=$(env -u DEVLOOP_TARGET_DIR XDG_CACHE_HOME="$fake_cache" bash "$script" --root "$tmp/checkout-a" --dry-run 2>"$tmp/err")
target_a2=$(printf '%s\n' "$out" | awk -F= '/^devloop: CARGO_TARGET_DIR=/{print $2}')
expect "same checkout path produces identical deterministic CARGO_TARGET_DIR" test "$target_a1" = "$target_a2"

out=$(env -u DEVLOOP_TARGET_DIR XDG_CACHE_HOME="$fake_cache" bash "$script" --root "$tmp/checkout-żółć" --dry-run 2>"$tmp/err")
target_b=$(printf '%s\n' "$out" | awk -F= '/^devloop: CARGO_TARGET_DIR=/{print $2}')
expect "different checkout path (with Polish diacritics) gets distinct 16-hex CARGO_TARGET_DIR" \
  grep -Eq "^${fake_cache}/brulion-devloop/[0-9a-f]{16}$" <<<"$target_b"
expect "two checkouts have isolated CARGO_TARGET_DIR values" test "$target_a1" != "$target_b"

# 5. DEVLOOP_TARGET_DIR override
custom_target="$tmp/custom-target"
out=$(DEVLOOP_TARGET_DIR="$custom_target" XDG_CACHE_HOME="$fake_cache" bash "$script" --root "$tmp/checkout-a" --dry-run 2>"$tmp/err")
target_override=$(printf '%s\n' "$out" | awk -F= '/^devloop: CARGO_TARGET_DIR=/{print $2}')
expect "DEVLOOP_TARGET_DIR overrides computed cache directory" test "$target_override" = "$custom_target"

# 6. --rust [crate] and --web and --full --dry-run plans
run_devloop --root "$tmp/checkout-a" --rust brulion-markdown --dry-run
expect "--rust <crate> --dry-run exits 0" test "$status" = 0
expect "--rust <crate> scopes clippy to -p brulion-markdown" has "cargo clippy -p brulion-markdown --all-targets -- -D warnings"
expect "--rust <crate> scopes test to -p brulion-markdown" has "cargo test -p brulion-markdown"

run_devloop --root "$tmp/checkout-a" --rust --dry-run
expect "--rust (no crate) --dry-run exits 0" test "$status" = 0
expect "--rust (no crate) uses --workspace for clippy" has "cargo clippy --workspace --all-targets -- -D warnings"
expect "--rust (no crate) uses --workspace for test" has "cargo test --workspace"

run_devloop --root "$tmp/checkout-a" --web --dry-run
expect "--web --dry-run exits 0" test "$status" = 0
expect "--web runs npm run check" has "run check"
expect "--web runs npm run build" has "run build"

run_devloop --root "$tmp/checkout-a" --full --dry-run
expect "--full --dry-run exits 0" test "$status" = 0
expect "--full includes recursion-audit, rust workspace, and web build" \
  bash -c 'grep -qF "recursion-audit.py" <<<"$1" && grep -qF "cargo test --workspace" <<<"$1" && grep -qF "run build" <<<"$1"' _ "$out"

# 7. Reject unknown flags and missing --root directory
run_devloop --bogus-flag
expect "unknown flag exits non-zero (2)" test "$status" = 2
expect "unknown flag reports error to stderr" err_has "unknown option"

run_devloop --fast --nope
expect "trailing unknown flag exits non-zero (2)" test "$status" = 2

run_devloop --root "$tmp/does-not-exist" --dry-run
expect "non-existent --root exits non-zero (2)" test "$status" = 2
expect "non-existent --root reports error to stderr" err_has "does not exist"

# 8. Real repository dry-run
run_devloop --root "$root" --fast --dry-run
expect "real repository --fast --dry-run exits 0" test "$status" = 0

echo
if [[ $failed -ne 0 ]]; then
  echo "tst_devloop: FAILED, $failed failure(s)"
  exit 1
fi
echo "tst_devloop: all passed"
