#!/usr/bin/env python3
r"""The Vim engine in Rust against the one in C++ on generated rows (docs/RUST.md R6).

    nix develop -c scripts/vim-differential.py [--rows 20000] [--seed 1] [--build build-clang]

Random rows — a text of Polish words, emoji, combining marks, brackets, numbers and blanks with the
caret somewhere, and random keys (commands, counts, registers, text objects, :s :g :normal, macros,
visual block mode, insert-mode typing) — go through both engines on their TextBuffer, each in a
fresh buffer with fresh registers: the text and caret after the keys, the mode and the message
must be the same — except where the C++ engine split a surrogate pair (`gi` after an edit before the
insert's end can put its caret inside one: a C++ bug UTF-8 cannot have), which are counted apart.
The C++ side is a small runner compiled here against the build directory's
libbrulion_core_vim.a (build it first: `BRULION_CLANG=1 BUILD_DIR=build-clang scripts/dev-build.sh
brulion_core_vim`); the Rust side is brulion-vim's example `vim_rows`. Rows that differ are printed
as JSON: [before, keys, C++ after, Rust after, C++ mode/message, Rust mode/message].
"""
import argparse
import json
import os
import random
import subprocess
import sys
import tempfile

RUNNER = r'''
#include "vim/textbuffer.h"
#include "vim/vim.h"
#include <QByteArray>
#include <iostream>
#include <string>
using namespace brulion::vim;
static QString fromHex(const std::string &h) { return QString::fromUtf8(QByteArray::fromHex(QByteArray::fromStdString(h))); }
static std::string toHex(const QString &s) { return s.toUtf8().toHex().toStdString(); }
int main() {
    std::string line;
    while (std::getline(std::cin, line)) {
        const auto space = line.find(' ');
        if (space == std::string::npos) continue;
        QString text = fromHex(line.substr(0, space));
        const QString keys = fromHex(line.substr(space + 1));
        Shared shared;
        TextBuffer b;
        Engine e(&b, &shared);
        const int at = int(text.indexOf(u'|'));
        if (at >= 0) text.remove(at, 1);
        b.setText(text);
        if (at >= 0) {
            const QString head = text.left(at);
            b.setCursor(Position{int(head.count(u'\n')), int(head.size() - (head.lastIndexOf(u'\n') + 1))});
        }
        for (const Key &k : keysFromNotation(keys)) {
            if (e.feed(k) || e.mode() != Mode::Insert) continue;
            const Position c = b.cursor();
            if (k.key == Qt::Key_Return) {
                b.replace(c, c, QStringLiteral("\n"));
                b.setCursor(Position{c.line + 1, 0});
            } else if (k.key == Qt::Key_Backspace) {
                if (c.column > 0) {
                    const QString s = b.line(c.line);
                    const int w = c.column >= 2 && s[c.column - 1].isLowSurrogate() && s[c.column - 2].isHighSurrogate() ? 2 : 1;
                    b.replace(Position{c.line, c.column - w}, c, {});
                    b.setCursor(Position{c.line, c.column - w});
                }
            } else if (!k.text.isEmpty() && k.text[0].unicode() >= 0x20) {
                b.replace(c, c, k.text);
                b.setCursor(Position{c.line, c.column + int(k.text.size())});
            }
        }
        QStringList lines;
        for (int i = 0; i < b.lineCount(); ++i) lines.append(b.line(i));
        const Position c = b.cursor();
        // A lone surrogate in the text: the C++ engine split a pair (gi after an edit before the
        // insert's end puts the caret inside one) — UTF-8 cannot hold it, the Rust port never does.
        const bool split = !lines.join(u'\n').isValidUtf16();
        lines[c.line].insert(c.column, u'|');
        std::cout << toHex(lines.join(u'\n')) << ' ' << int(e.mode()) << ' ' << int(e.message()) << (split ? " split" : "") << '\n';
    }
}
'''

LINES = ['', 'Zażółć gęślą jaźń.', '  wcięty (nawias) i [kwadrat] {klamra}', '😀 emoji 👩‍💻 i é złożone',
         '\tliczby: 2026-12-04, 0x1F, 0b101, -42', 'np. dr Kowalski. Ala ma kota! Czy?', '"cudzysłów" \'apostrof\' `kod`',
         'ąąą ęęę', '   ', 'foo(bar(baz), qux) <tag>', '- [ ] zadanie', '1. pierwszy']
KEYS = (list('hjklwbeWBE0^$gG{}()%fFtT;,nN*#xXdcypPuU.~JrRiaoOIAsSCDYvV><qm@\'`"/?:&|+-_HMLzZ123')
        + ['ą', 'ż', 'ó', '😀', 'é', ' ', '<lt>', '<Space>', '<Esc>', '<CR>', '<BS>', '<Del>', '<C-v>', '<C-a>',
           '<C-x>', '<C-r>', '<C-o>', '<C-i>', '<C-d>', '<C-u>', '<C-w>', '<C-h>', '<Left>', '<Right>', '<Up>', '<Down>',
           '<Home>', '<End>', 'iw', 'aw', 'ip', 'is', 'as', 'i(', 'a"', 'i{', 'ib', '%s/', 's/a/b/g<CR>', 'g/a/d<CR>',
           'v/a/d<CR>', 'norm ', '\\(', '\\)', '\\v', '0x1f', '-7', '"a', '"A', '"_', 'qa', 'q', '@a', '@@', 'gv', 'gJ',
           'g~', 'gu', 'gU', 'g<C-a>', 'gp', 'gi', 'ge', 'zz', ':s/\\w\\+/\\u&/g<CR>', ':%s/ą/Ą/<CR>', ':2,$d<CR>', ':j<CR>',
           ':>', '.', '<C-v>j$A', '<C-v>jI', '<C-v>jc', 'xp', 'ddp', 'yyP', 'cw', 'ciw', 'dap', 'yi(', '5', '9'])


def row(rnd):
    lines = [rnd.choice(LINES) for _ in range(rnd.randint(1, 5))]
    li = rnd.randrange(len(lines))
    col = rnd.randint(0, len(lines[li]))
    lines[li] = lines[li][:col] + '|' + lines[li][col:]
    keys = ''.join(rnd.choice(KEYS) for _ in range(rnd.randint(1, 25)))
    return '\n'.join(lines), keys


def run(cmd, rows, cwd=None):
    data = ''.join(b.encode().hex() + ' ' + k.encode().hex() + '\n' for b, k in rows)
    out = subprocess.run(cmd, input=data, capture_output=True, text=True, check=True, cwd=cwd).stdout.splitlines()
    return [(bytes.fromhex(o.split(' ')[0]).decode('utf-8', 'replace'), o.split(' ', 1)[1]) for o in out]


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('--rows', type=int, default=20000)
    p.add_argument('--seed', type=int, default=1)
    p.add_argument('--build', default='build-clang')
    a = p.parse_args()
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    rnd = random.Random(a.seed)
    rows = [row(rnd) for _ in range(a.rows)]
    work = tempfile.mkdtemp(prefix='vim-differential-')
    src = os.path.join(work, 'runner.cpp')
    open(src, 'w').write(RUNNER)
    flags = subprocess.run(['pkg-config', '--cflags', '--libs', 'Qt6Core'], capture_output=True, text=True,
                           check=True).stdout.split()
    exe = os.path.join(work, 'runner')
    subprocess.run(['c++', '-std=c++20', '-O1', '-fPIC', '-I', os.path.join(root, 'src/core'), src,
                    os.path.join(root, a.build, 'src/core/vim/libbrulion_core_vim.a')] + flags + ['-o', exe], check=True)
    cpp = run([exe], rows)
    rust = run(['cargo', 'run', '-q', '--release', '-p', 'brulion-vim', '--example', 'vim_rows'], rows,
               cwd=os.path.join(root, 'rust'))
    differ = 0
    split = 0
    for (before, keys), c, r in zip(rows, cpp, rust):
        if c[1].endswith(' split'):
            split += 1  # (the C++ bug the port does not have: not compared)
            continue
        if c != r:
            differ += 1
            print(json.dumps([before, keys, c[0], r[0], c[1], r[1]], ensure_ascii=False))
    print(f'{differ} of {len(rows)} rows differ ({split} where the C++ engine split a surrogate pair, not compared)',
          file=sys.stderr)
    return 1 if differ else 0


if __name__ == '__main__':
    sys.exit(main())
