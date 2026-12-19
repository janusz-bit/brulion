#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Unified local verification gate for Brulion with checkout-isolated CARGO_TARGET_DIR.
#
# Isolates Cargo build artifacts outside the git worktree under:
#   ${DEVLOOP_TARGET_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/brulion-devloop/<sha256-16>}
# where <sha256-16> is the first 16 hex chars of SHA-256(canonical checkout path).
#
# Usage:
#   scripts/devloop.sh [--fast] [--rust [CRATE]] [--web] [--full] [--dry-run] [--root DIR] [--help]
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: scripts/devloop.sh [OPTIONS]

Unified verification gate for Brulion with per-checkout isolated CARGO_TARGET_DIR.
Defaults to --fast when no mode flag is given.

Modes:
  --fast           Fast non-compiling gate:
                     - scripts/rust-bridge-check.py
                     - scripts/sync-versions.py --check
                     - scripts/recursion-audit.py --check
                     - cargo fmt --all --check
                     - cargo metadata --format-version 1 --locked
                     - npm --prefix web run typecheck
                     - npm --prefix web run lint
  --rust [CRATE]   Rust verification with isolated CARGO_TARGET_DIR:
                     - cargo fmt --all --check
                     - cargo metadata --format-version 1 --locked
                     - cargo clippy (-p CRATE | --workspace) --all-targets -- -D warnings
                     - cargo test (-p CRATE | --workspace)
  --web            Web frontend verification:
                     - npm --prefix web run check
                     - npm --prefix web run build
  --full           Run --fast, --rust, and --web in sequence.

Options:
  --root DIR       Override repository root (defaults to parent of scripts/).
  --dry-run        Print resolved ROOT, CARGO_TARGET_DIR, and planned steps without running them.
  -h, --help       Show this help message and exit.

Environment:
  DEVLOOP_TARGET_DIR   Explicit CARGO_TARGET_DIR override.
  XDG_CACHE_HOME       Base cache directory (defaults to $HOME/.cache).
EOF
}

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$script_dir/.." && pwd -P)

run_fast=0
run_rust=0
run_web=0
dry_run=0
rust_crates=()

while [[ $# -gt 0 ]]; do
  case "$1" in
    --fast)
      run_fast=1
      shift
      ;;
    --rust)
      run_rust=1
      shift
      if [[ $# -gt 0 && "$1" != -* ]]; then
        rust_crates+=("$1")
        shift
      fi
      ;;
    --web)
      run_web=1
      shift
      ;;
    --full)
      run_fast=1
      run_rust=1
      run_web=1
      shift
      ;;
    --dry-run)
      dry_run=1
      shift
      ;;
    --root)
      if [[ $# -lt 2 || -z "$2" ]]; then
        echo "devloop: --root requires a directory argument" >&2
        exit 2
      fi
      if [[ ! -d "$2" ]]; then
        echo "devloop: --root directory does not exist: $2" >&2
        exit 2
      fi
      root=$(cd -- "$2" && pwd -P)
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "devloop: unknown option or argument: $1" >&2
      echo "Run 'scripts/devloop.sh --help' for usage." >&2
      exit 2
      ;;
  esac
done

# Default to --fast if no explicit mode was requested.
if [[ $run_fast -eq 0 && $run_rust -eq 0 && $run_web -eq 0 ]]; then
  run_fast=1
fi

sha256_16() {
  local input=$1
  if command -v sha256sum >/dev/null 2>&1; then
    printf '%s' "$input" | sha256sum | awk '{print substr($1, 1, 16)}'
  elif command -v shasum >/dev/null 2>&1; then
    printf '%s' "$input" | shasum -a 256 | awk '{print substr($1, 1, 16)}'
  elif command -v python3 >/dev/null 2>&1; then
    python3 -c 'import hashlib, sys; print(hashlib.sha256(sys.argv[1].encode("utf-8")).hexdigest()[:16])' "$input"
  else
    echo "devloop: need sha256sum, shasum, or python3 to hash checkout path" >&2
    exit 1
  fi
}

cache_base=${XDG_CACHE_HOME:-${HOME}/.cache}
path_hash=$(sha256_16 "$root")
target_dir=${DEVLOOP_TARGET_DIR:-"${cache_base}/brulion-devloop/${path_hash}"}
export CARGO_TARGET_DIR="$target_dir"

modes=()
[[ $run_fast -eq 1 ]] && modes+=("fast")
if [[ $run_rust -eq 1 ]]; then
  if [[ ${#rust_crates[@]} -gt 0 ]]; then
    modes+=("rust(${rust_crates[*]})")
  else
    modes+=("rust(workspace)")
  fi
fi
[[ $run_web -eq 1 ]] && modes+=("web")

step_num=0
run_step() {
  local label=$1
  local workdir=$2
  shift 2
  step_num=$((step_num + 1))
  if [[ $dry_run -eq 1 ]]; then
    printf '[dry-run] step %d: %s\n' "$step_num" "$label"
    printf '  cwd: %s\n' "$workdir"
    printf '  cmd:'
    printf ' %q' "$@"
    printf '\n'
    return 0
  fi
  printf '==> [%d] %s\n' "$step_num" "$label"
  (cd -- "$workdir" && "$@")
}

printf 'devloop: root=%s\n' "$root"
printf 'devloop: CARGO_TARGET_DIR=%s\n' "$CARGO_TARGET_DIR"
printf 'devloop: modes=%s\n' "${modes[*]}"

if [[ $dry_run -eq 0 && $run_rust -eq 1 ]]; then
  mkdir -p -- "$CARGO_TARGET_DIR"
fi

if [[ $run_fast -eq 1 ]]; then
  run_step "Rust workspace rules (rust-bridge-check.py)" "$root" \
    python3 "$root/scripts/rust-bridge-check.py" "$root"
  run_step "Cross-manifest version sync (sync-versions.py --check)" "$root" \
    python3 "$root/scripts/sync-versions.py" --check --root "$root"
  run_step "Static recursion audit (recursion-audit.py --check)" "$root" \
    python3 "$root/scripts/recursion-audit.py" --root "$root" --check
  run_step "Rust formatting check (cargo fmt --all --check)" "$root/rust" \
    cargo fmt --all --check
  run_step "Rust Cargo.lock check (cargo metadata --locked)" "$root/rust" \
    cargo metadata --format-version 1 --locked --no-deps
  run_step "Web TypeScript typecheck" "$root" \
    npm --prefix "$root/web" run typecheck
  run_step "Web linter (oxlint)" "$root" \
    npm --prefix "$root/web" run lint
fi

if [[ $run_rust -eq 1 ]]; then
  if [[ $run_fast -eq 0 ]]; then
    run_step "Rust formatting check (cargo fmt --all --check)" "$root/rust" \
      cargo fmt --all --check
    run_step "Rust Cargo.lock check (cargo metadata --locked)" "$root/rust" \
      cargo metadata --format-version 1 --locked --no-deps
  fi
  if [[ ${#rust_crates[@]} -gt 0 ]]; then
    pkg_args=()
    for crate in "${rust_crates[@]}"; do
      pkg_args+=(-p "$crate")
    done
    run_step "Rust clippy (${rust_crates[*]})" "$root/rust" \
      cargo clippy "${pkg_args[@]}" --all-targets -- -D warnings
    run_step "Rust tests (${rust_crates[*]})" "$root/rust" \
      cargo test "${pkg_args[@]}"
  else
    run_step "Rust clippy (workspace)" "$root/rust" \
      cargo clippy --workspace --all-targets -- -D warnings
    run_step "Rust tests (workspace)" "$root/rust" \
      cargo test --workspace
  fi
fi

if [[ $run_web -eq 1 ]]; then
  run_step "Web checks (typecheck + lint + vitest)" "$root" \
    npm --prefix "$root/web" run check
  run_step "Web production build" "$root" \
    npm --prefix "$root/web" run build
fi

printf 'devloop: OK (%d step(s)%s)\n' "$step_num" "$([[ $dry_run -eq 1 ]] && printf ', dry-run' || true)"
