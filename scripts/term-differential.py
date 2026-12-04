#!/usr/bin/env python3
r"""The terminal's VT engine in Rust against the one in C++ on generated streams (docs/RUST.md R6).

    nix develop -c scripts/term-differential.py [--cases 5000] [--seed 1] [--build build-clang]

Random cases — a terminal of a random size and scrollback, fed random escape sequences (CSI with
random parameters and finals, private modes, OSC titles / working directories / hyperlinks / colour
queries, SGR, DCS and APC strings), Polish text, wide characters, emoji, ZWJ sequences, combining
marks, broken UTF-8 and random bytes, with resizes in between — go through both terminals: their
whole state afterwards must be the same (every cell of the scrollback and the screen with its
colours, attributes, link and cluster; the cursor; the modes; the title and working directory; the
replies to the program and the bells). The C++ side is a small runner compiled here against the
build directory's libbrulion_core_term.a (build it first: `BRULION_CLANG=1 BUILD_DIR=build-clang
scripts/dev-build.sh brulion_core_term`); the Rust side is brulion-term's example `term_dump`. The
first differing line of each differing case is printed.
"""
import argparse
import os
import random
import subprocess
import sys
import tempfile

RUNNER = r'''
#include "term/term.h"
#include <QByteArray>
#include <algorithm>
#include <cstdio>
#include <iostream>
#include <sstream>
#include <string>
using namespace brulion::term;
static std::string hexOf(const QByteArray &b) { return b.toHex().toStdString(); }
static void line(std::string &out, const char *tag, const Line &l) {
    char buf[160];
    std::snprintf(buf, sizeof buf, "%s w%d n%d", tag, int(l.wrapped), int(l.cells.size()));
    out += buf;
    for (const Cell &c : l.cells) {
        std::snprintf(buf, sizeof buf, " %x:%x:%x:%x:%u", unsigned(c.ch), unsigned(c.fg.raw()), unsigned(c.bg.raw()),
                      unsigned(c.attrs), unsigned(c.link));
        out += buf;
    }
    QList<int> keys = l.clusters.keys();
    std::sort(keys.begin(), keys.end());
    for (int k : keys)
        out += " c" + std::to_string(k) + "=" + hexOf(l.clusters.value(k).toUtf8());
    out += "\n";
}
static const char *shapeName(CursorShape s) { return s == CursorShape::Block ? "Block" : s == CursorShape::Underline ? "Underline" : "Bar"; }
static const char *trackingName(MouseTracking m) {
    switch (m) { case MouseTracking::Off: return "Off"; case MouseTracking::X10: return "X10"; case MouseTracking::Click: return "Click";
    case MouseTracking::Drag: return "Drag"; case MouseTracking::Motion: return "Motion"; }
    return "?";
}
int main() {
    std::string caseLine;
    while (std::getline(std::cin, caseLine)) {
        std::istringstream words(caseLine);
        int columns = 1, rows = 1, scrollback = 0;
        words >> columns >> rows >> scrollback;
        Terminal t(columns, rows, scrollback);
        QByteArray replies;
        int bells = 0, titles = 0, cwds = 0;
        QObject::connect(&t, &Terminal::reply, [&](const QByteArray &r) { replies += r; });
        QObject::connect(&t, &Terminal::bell, [&] { ++bells; });
        QObject::connect(&t, &Terminal::titleChanged, [&](const QString &) { ++titles; });
        QObject::connect(&t, &Terminal::workingDirectoryChanged, [&](const QString &) { ++cwds; });
        std::string step;
        while (words >> step) {
            if (step.rfind("f:", 0) == 0) {
                t.feed(QByteArray::fromHex(QByteArray::fromStdString(step.substr(2))));
            } else if (step.rfind("r:", 0) == 0) {
                const auto x = step.find('x');
                t.resize(std::stoi(step.substr(2, x - 2)), std::stoi(step.substr(x + 1)));
            }
        }
        const Screen &s = t.screen();
        std::string out;
        char buf[400];
        std::snprintf(buf, sizeof buf, "size %dx%d cursor %d,%d wrap%d vis%d shape%s blink%d aw%d alt%d om%d im%d lnm%d rv%d region %d-%d gc%d\n",
                      s.columns(), s.rows(), s.cursorRow(), s.cursorColumn(), int(s.pendingWrap()), int(s.cursorVisible()),
                      shapeName(s.cursorShape()), int(s.cursorBlinking()), int(s.autoWrap()), int(s.alternateScreen()),
                      int(s.originMode()), int(s.insertMode()), int(s.newLineMode()), int(s.reverseVideo()), s.scrollTop(),
                      s.scrollBottom(), int(s.graphemeClusters()));
        out += buf;
        const InputModes &m = t.modes();
        std::snprintf(buf, sizeof buf, "modes ck%d kp%d bp%d fe%d mt%s sgr%d so%d\n", int(m.applicationCursorKeys),
                      int(m.applicationKeypad), int(m.bracketedPaste), int(m.focusEvents), trackingName(m.mouseTracking),
                      int(m.mouseSgr), int(m.synchronizedOutput));
        out += buf;
        const Pen &pen = s.pen();
        std::snprintf(buf, sizeof buf, "pen %x:%x:%x:%u\n", unsigned(pen.fg.raw()), unsigned(pen.bg.raw()), unsigned(pen.attrs), unsigned(pen.link));
        out += buf;
        out += "title " + hexOf(t.title().toUtf8()) + "\n";
        out += "cwd " + hexOf(t.workingDirectory().toUtf8()) + "\n";
        out += "replies " + hexOf(replies) + " bells " + std::to_string(bells) + " titles " + std::to_string(titles) + " cwds " + std::to_string(cwds) + "\n";
        for (int id = 1; id <= 4096; ++id) {
            const QString uri = s.hyperlink(quint16(id));
            if (uri.isEmpty()) break;
            out += "link " + std::to_string(id) + " " + hexOf(uri.toUtf8()) + "\n";
        }
        out += "history " + std::to_string(s.historySize()) + "\n";
        for (int i = 0; i < s.historySize(); ++i) line(out, "h", s.historyLine(i));
        for (int r = 0; r < s.rows(); ++r) line(out, "r", s.line(r));
        std::cout << out << "end\n";
    }
}
'''

FINALS = b"@ABCDEFGHIJKLMPSTXZ`abcdefghlmnqrstu"
ESC_FINALS = b"78DEHMcZ=>\\NO"
MODES = [1, 5, 6, 7, 9, 12, 25, 47, 1000, 1002, 1003, 1004, 1006, 1047, 1048, 1049, 2004, 2026, 2027]
TEXTS = ['zażółć gęślą jaźń'.encode(), '中文'.encode(), '😀'.encode(), 'é'.encode(), '‍'.encode(),
         '️'.encode(), '👨‍👩‍👧'.encode(), '🇵🇱'.encode(), '👍🏽'.encode(), b'\xc5', b'\xff\xfe',
         b'\xed\xa0\x80', b'\xf0\x9f\x98', b'\r\n', b'\t', b'\b', b'\x07', b'\x0e', b'\x0f', b'\x1b(0', b'\x1b(B',
         b'\x1b)0', b'\x1b(A', b'\x1b#8', b'\x18', b'\x1a', b'\x7f', '\u0085'.encode(), 'ł'.encode() * 40]


def sequence(rnd):
    k = rnd.randrange(10)
    if k == 0:  # CSI with parameters
        out = b'\x1b['
        prefix = rnd.randrange(6)
        if prefix < 4:
            out += b'?><='[prefix:prefix + 1]
        for i in range(rnd.randrange(6)):
            if i:
                out += b':' if rnd.randrange(5) == 0 else b';'
            if rnd.randrange(4):
                out += str(rnd.randrange(10 if rnd.randrange(2) == 0 else 100000)).encode()
        if rnd.randrange(8) == 0:
            out += b' !$'[rnd.randrange(3):][:1]
        return out + FINALS[rnd.randrange(len(FINALS)):][:1]
    if k == 1:
        return b'\x1b[?%d%s' % (rnd.choice(MODES), rnd.choice([b'h', b'l', b'$p']))
    if k == 2:
        return b'\x1b' + ESC_FINALS[rnd.randrange(len(ESC_FINALS)):][:1]
    if k == 3:  # OSC
        head = rnd.choice([b'0;', b'2;', b'7;file:///tmp/', b'7;file://host/home/u%C5%BC%20x', b'7;file:/x', b'7;http://x/',
                           b'8;;https://example.com/', b'8;;', b'8;id=1;https://x.pl/', b'52;c;', b'10;?', b'11;?', b'4;1;',
                           b'', b'1;'])
        body = bytes(rnd.randrange(0x20, 0x100) for _ in range(rnd.randrange(20)))
        return b'\x1b]' + head + body + (b'\x1b\\' if rnd.randrange(3) == 0 else b'\x07')
    if k == 4:  # SGR
        parts = [str(rnd.randrange(110))]
        if rnd.randrange(2):
            parts += ['38', '5', str(rnd.randrange(300))] if rnd.randrange(2) else ['48', '2', '1', '2', str(rnd.randrange(300))]
        sep = ':' if rnd.randrange(4) == 0 else ';'
        return ('\x1b[' + sep.join(parts) + 'm').encode()
    if k in (5, 6):
        return rnd.choice(TEXTS)
    if k == 7:
        return rnd.choice([b'\x1bP+q', b'\x1b_G', b'\x1b^', b'\x1bX']) + bytes(rnd.randrange(0x20, 0x7f) for _ in range(rnd.randrange(10))) + b'\x1b\\'
    if k == 8:
        return bytes(rnd.randrange(256) for _ in range(rnd.randrange(1, 8)))
    return bytes(rnd.randrange(0x20, 0x7f) for _ in range(rnd.randrange(1, 60)))


def case(rnd):
    steps = ['%d %d %d' % (rnd.randrange(1, 40), rnd.randrange(1, 15), rnd.choice([0, 3, 50, 1000]))]
    for _ in range(rnd.randrange(1, 12)):
        if rnd.randrange(4) == 0:
            steps.append('r:%dx%d' % (rnd.randrange(0, 45), rnd.randrange(0, 18)))
        else:
            steps.append('f:' + b''.join(sequence(rnd) for _ in range(rnd.randrange(1, 25))).hex())
    return ' '.join(steps)


def run(cmd, cases, cwd=None):
    out = subprocess.run(cmd, input=''.join(c + '\n' for c in cases), capture_output=True, text=True, check=True,
                         cwd=cwd).stdout
    return out.split('end\n')[:-1]


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('--cases', type=int, default=5000)
    p.add_argument('--seed', type=int, default=1)
    p.add_argument('--build', default='build-clang')
    a = p.parse_args()
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    rnd = random.Random(a.seed)
    cases = [case(rnd) for _ in range(a.cases)]
    work = tempfile.mkdtemp(prefix='term-differential-')
    src = os.path.join(work, 'runner.cpp')
    open(src, 'w').write(RUNNER)
    flags = subprocess.run(['pkg-config', '--cflags', '--libs', 'Qt6Core'], capture_output=True, text=True,
                           check=True).stdout.split()
    exe = os.path.join(work, 'runner')
    subprocess.run(['c++', '-std=c++20', '-O1', '-fPIC', '-I', os.path.join(root, 'src/core'), src,
                    os.path.join(root, a.build, 'src/core/term/libbrulion_core_term.a')] + flags + ['-o', exe], check=True)
    cpp = run([exe], cases)
    rust = run(['cargo', 'run', '-q', '--release', '-p', 'brulion-term', '--example', 'term_dump'], cases,
               cwd=os.path.join(root, 'rust'))
    differ = 0
    for c, x, y in zip(cases, cpp, rust):
        if x != y:
            differ += 1
            first = next(i for i, (l, m) in enumerate(zip(x.split('\n'), y.split('\n'))) if l != m)
            print('case:', c[:2000])
            print('  C++ :', x.split('\n')[first][:400])
            print('  Rust:', y.split('\n')[first][:400])
    if len(cpp) != len(rust) or len(cpp) != len(cases):
        print(f'outputs: {len(cpp)} C++, {len(rust)} Rust, {len(cases)} cases', file=sys.stderr)
        return 1
    print(f'{differ} of {len(cases)} cases differ', file=sys.stderr)
    return 1 if differ else 0


if __name__ == '__main__':
    sys.exit(main())
