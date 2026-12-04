#!/usr/bin/env python3
r"""Real Vim as the oracle of tst_vim's rows (docs/UI.md "Vim mode", Tests).

    nix shell nixpkgs#vim -c scripts/vim-oracle.py tests/core/vim/tst_vim.cpp
    nix shell nixpkgs#vim -c scripts/vim-oracle.py rust/crates/brulion-vim/tests/rows/keys.rs   # the Rust port's rows
    scripts/vim-oracle.py --rows rows.json          # [name, before, keys] rows of one's own
    scripts/vim-oracle.py --script tests/core/vim/tst_vim.cpp   # the Vim script only (no Vim)

keys_data()'s rows — or the Rust port's table of the same rows (brulion-vim's tests/rows/keys.rs:
`("name", "before", "keys", "after"),`) — (before with `|` the caret, keys in tst_vim's notation,
after) go through
`vim -u NONE -N -n -es` — each in a fresh buffer, the jump list and registers cleared, with
ignorecase, smartcase, autoindent and nrformats=bin,hex as the engine has them — and every row
whose result in Vim differs is printed as JSON: [name, before, keys, Vim's after, ours]. For
--rows, Vim's after for every row.

The keys go through :normal, so some rows differ for the oracle's reasons, not the engine's: a
failing command ends the keys, Esc in a command line runs it, `q` records nothing, undo steps
are :normal's. Others differ on purpose (docs/UI.md: Ctrl+A on dates and at the 64-bit limits,
abbreviations in sentences, decomposed and Polish letters as word characters (\w too), <Esc>
notation in :normal, a visual p of an empty register refused).
"""
import json
import os
import re
import subprocess
import sys
import tempfile

KEY_NAME = re.compile(r'[A-Za-z][A-Za-z0-9-]*|[CcAaSs]-\[')
LITERAL = r'u"((?:[^"\\]|\\.)*)"_s'
ROW = re.compile(r'QTest::newRow\("((?:[^"\\]|\\.)*)"\)\s*<<\s*' + LITERAL + r'\s*<<\s*' + LITERAL + r'\s*<<\s*'
                 + LITERAL + r'\s*;')


def unescape(s):
    """A C++ string literal's text (\\n \\t \\xNN \\uNNNN \\\\ \\")."""
    out = []
    i = 0
    while i < len(s):
        if s[i] != '\\' or i + 1 >= len(s):
            out.append(s[i])
            i += 1
            continue
        d = s[i + 1]
        if d == 'x':
            digits = re.match(r'[0-9a-fA-F]+', s[i + 2:]).group(0)
            out.append(chr(int(digits, 16)))
            i += 2 + len(digits)
        elif d == 'u':
            out.append(chr(int(s[i + 2:i + 6], 16)))
            i += 6
        else:
            out.append({'n': '\n', 't': '\t'}.get(d, d))
            i += 2
    return ''.join(out)


RUST_LITERAL = r'"((?:[^"\\]|\\.)*)"'
RUST_ROW = re.compile(r'^\s*\(\s*' + r'\s*,\s*'.join([RUST_LITERAL] * 4) + r'\s*,?\s*\),', re.M)


def rust_unescape(s):
    """A Rust string literal's text (\\n \\t \\r \\0 \\\\ \\" \\' \\u{…})."""
    out = []
    i = 0
    while i < len(s):
        if s[i] != '\\' or i + 1 >= len(s):
            out.append(s[i])
            i += 1
            continue
        d = s[i + 1]
        if d == 'u':
            j = s.index('}', i)
            out.append(chr(int(s[i + 3:j], 16)))
            i = j + 1
        else:
            out.append({'n': '\n', 't': '\t', 'r': '\r', '0': '\0'}.get(d, d))
            i += 2
    return ''.join(out)


def rust_rows_of(source):
    """The Rust table's rows: [name, before, keys, after]."""
    return [[rust_unescape(g) for g in m.groups()] for m in RUST_ROW.finditer(source)]


def rows_of(source):
    """keys_data()'s rows: [name, before, keys, after]."""
    if 'void TestVim::keys_data()' not in source:
        return rust_rows_of(source)
    body = source[source.index('void TestVim::keys_data()'):]
    body = body[:body.index('\n}\n')]
    return [[unescape(g) for g in m.groups()] for m in ROW.finditer(body)]


def vim_string(keys):
    """tst_vim's notation as a Vim double-quoted string: <C-v> -> \\<C-v>, <lt> -> <."""
    out = []
    i = 0
    while i < len(keys):
        if keys[i] == '<':
            j = keys.find('>', i + 1)
            if j > i + 1 and KEY_NAME.fullmatch(keys[i + 1:j]):
                name = keys[i + 1:j]
                out.append('<' if name.lower() == 'lt' else '\\<' + name + '>')
                i = j + 1
                continue
        out.append('\\' + keys[i] if keys[i] in '"\\' else keys[i])
        i += 1
    return ''.join(out)


def script_of(rows, out_path):
    lines = ['set nocompatible', 'set encoding=utf-8', 'set autoindent', 'set nrformats=bin,hex', 'set ignorecase',
             'set smartcase', 'let g:out = []']
    for name, before, keys, *_ in rows:
        text = before.split('\n')
        line = next(i for i, l in enumerate(text) if '|' in l)
        column = text[line].index('|')
        text[line] = text[line].replace('|', '', 1)
        lines += ['enew!', 'clearjumps',
                  "for r in split('\"abcdefghijklmnopqrstuvwxyz0123456789-', '\\zs') | call setreg(r, '') | endfor",
                  "let @/ = ''", 'let s:ul = &undolevels | set undolevels=-1',
                  'call setline(1, %s)' % json.dumps(text, ensure_ascii=False), 'let &undolevels = s:ul',
                  'call setcursorcharpos(%d, %d)' % (line + 1, column + 1), 'exe "normal %s"' % vim_string(keys),
                  'let p = getcursorcharpos()', "call add(g:out, json_encode([getline(1, '$'), p[1], p[2]]))"]
    lines += ["call writefile(g:out, '%s')" % out_path, 'qa!']
    return '\n'.join(lines) + '\n'


def with_caret(lines, lnum, charcol):
    line = lines[lnum - 1]
    c = min(charcol - 1, len(line))
    lines[lnum - 1] = line[:c] + '|' + line[c:]
    return '\n'.join(lines)


def main(argv):
    if len(argv) == 3 and argv[1] == '--rows':
        rows = json.load(open(argv[2], encoding='utf-8'))
    elif len(argv) == 3 and argv[1] == '--script':
        sys.stdout.write(script_of(rows_of(open(argv[2], encoding='utf-8').read()), 'out.txt'))
        return 0
    elif len(argv) == 2:
        rows = rows_of(open(argv[1], encoding='utf-8').read())
    else:
        sys.stderr.write(__doc__)
        return 2
    work = tempfile.mkdtemp(prefix='vim-oracle-')
    out = os.path.join(work, 'out.txt')
    path = os.path.join(work, 'run.vim')
    open(path, 'w', encoding='utf-8').write(script_of(rows, out))
    subprocess.run(['timeout', '600', 'vim', '-u', 'NONE', '-N', '-n', '-es', '-S', path], cwd=work,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
    results = open(out, encoding='utf-8').read().splitlines()
    for (name, before, keys, *ours), result in zip(rows, results):
        lines, lnum, charcol = json.loads(result)
        after = with_caret(lines, lnum, charcol)
        if not ours or ours[0] != after:
            print(json.dumps([name, before, keys, after] + ours, ensure_ascii=False))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
