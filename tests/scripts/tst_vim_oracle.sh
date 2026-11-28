#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Tests scripts/vim-oracle.py, which runs tst_vim's rows through real Vim (docs/UI.md "Vim mode",
# Tests) — its parts that need no Vim: the rows read out of tst_vim.cpp (Polish text, escapes,
# the caret) and the Vim script written for them (the keys' notation, the caret's place, a fresh
# buffer each). With a `vim` on PATH also a short run: rows Vim agrees with print nothing.
# Exits 77 (skipped) without python3.
#
# Usage: tests/scripts/tst_vim_oracle.sh [path/to/vim-oracle.py [path/to/tst_vim.cpp]]
set -euo pipefail

script=$(realpath -- "${1:-$(dirname -- "${BASH_SOURCE[0]}")/../../scripts/vim-oracle.py}")
rows=$(realpath -- "${2:-$(dirname -- "$script")/../tests/core/vim/tst_vim.cpp}")
[[ -f $script && -f $rows ]] || {
  echo "no $script or $rows" >&2
  exit 2
}
command -v python3 >/dev/null || {
  echo "SKIP: no python3"
  exit 77
}
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

failed=0
pass() { printf 'PASS   : %s\n' "$1"; }
fail() {
  printf 'FAIL!  : %s\n' "$1"
  failed=1
}
expect() { # name, file, fixed string
  if grep -qF -- "$3" "$2"; then pass "$1"; else fail "$1: no «$3»"; fi
}

python3 "$script" --script "$rows" >"$tmp/run.vim"
expect "a Polish row is read with its caret" "$tmp/run.vim" 'call setline(1, ["Zażółć gęślą jaźń"])'
expect "the caret's place" "$tmp/run.vim" 'call setcursorcharpos(1, 8)'
expect "a key name in Vim's notation" "$tmp/run.vim" 'exe "normal \<C-v>jld"'
expect "<lt> is a <" "$tmp/run.vim" 'exe "normal :normal G<C-o>x\<CR>"'
expect "a backslash of a pattern stays one" "$tmp/run.vim" 'exe "normal /\\d\\+\<CR>"'
expect "each row in a fresh buffer" "$tmp/run.vim" 'enew!'
if [[ $(grep -c '^enew!$' "$tmp/run.vim") -gt 500 ]]; then pass "every row of keys_data"; else fail "every row of keys_data"; fi

if command -v vim >/dev/null; then
  cat >"$tmp/rows.json" <<'ROWS'
[["dw", "|Zażółć gęślą", "dw", "|gęślą"], ["Ctrl+V d", "|abc\ndef", "<C-v>jld", "|c\nf"]]
ROWS
  python3 "$script" --rows "$tmp/rows.json" >"$tmp/out.txt"
  if [[ ! -s $tmp/out.txt ]]; then pass "rows Vim agrees with print nothing"; else fail "Vim differs: $(cat "$tmp/out.txt")"; fi
fi
exit "$failed"
