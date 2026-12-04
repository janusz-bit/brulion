#!/usr/bin/env python3
r"""The terminal's VT engine in Rust against the one in C++: throughput on the same workloads.

    nix develop -c scripts/term-bench.py [--rounds 5] [--runs 3] [--mb 10]

Workloads (generated from fixed seeds): random bytes, random escape sequences (tst_term_fuzz's
mix), `yes` (100 000 lines), coloured Polish output (SGR and Polish words, as ls/compilers colour
it), full-screen redraws (cursor addressing, erasing, colours: htop-like frames) and a plain ASCII
log. Each is fed to a new 120 × 40 terminal with a 5000-line scrollback in 4 KB reads. The C++ side
compiles src/core/term at -O2 (with moc) into a small bench program; the Rust side is
brulion-term's example `term_bench` in the release profile. Rounds alternate C++ and Rust (another
session's load shifts both alike); each round runs every workload `runs` times; the medians of all
runs are printed as a Markdown table (ms and MB/s).
"""
import argparse
import glob
import os
import random
import statistics
import subprocess
import tempfile

BENCH = r'''
#include "term/terminal.h"
#include <QElapsedTimer>
#include <QFile>
#include <cstdio>
#include <cstdlib>
int main(int argc, char **argv) {
    const int runs = std::atoi(argv[1]);
    for (int a = 2; a < argc; ++a) {
        QFile f(QString::fromLocal8Bit(argv[a]));
        if (!f.open(QIODevice::ReadOnly)) return 1;
        const QByteArray data = f.readAll();
        for (int r = 0; r < runs; ++r) {
            brulion::term::Terminal t(120, 40, 5000);
            QElapsedTimer timer;
            timer.start();
            for (qsizetype at = 0; at < data.size(); at += 4096)
                t.feed(QByteArrayView(data.constData() + at, std::min<qsizetype>(4096, data.size() - at)));
            const qint64 ns = timer.nsecsElapsed();
            volatile int sink = t.screen().cursorRow();
            (void)sink;
            std::printf("%s %lld\n", argv[a], (long long)ns);
        }
    }
}
'''

POLISH = ['zażółć', 'gęślą', 'jaźń', 'Źdźbło', 'pszczoła', 'chrząszcz', 'brzmi', 'w', 'trzcinie', 'łódź', 'ŻÓŁW']


def workloads(size, rnd):
    out = {}
    out['random-bytes'] = bytes(rnd.getrandbits(8) for _ in range(size))
    import importlib.util
    spec = importlib.util.spec_from_file_location('d', os.path.join(os.path.dirname(__file__), 'term-differential.py'))
    d = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(d)
    seq = bytearray()
    while len(seq) < size:
        seq += d.sequence(rnd)
    out['random-sequences'] = bytes(seq)
    out['yes-100k-lines'] = b'y\r\n' * 100000
    polish = bytearray()
    while len(polish) < size:
        words = ' '.join(rnd.choice(POLISH) for _ in range(rnd.randrange(3, 12)))
        polish += ('\x1b[1;%dm%s\x1b[0m %s \x1b[38;5;%dm%d\x1b[m\r\n' % (
            rnd.randrange(31, 37), rnd.choice(POLISH), words, rnd.randrange(256), rnd.randrange(100000))).encode()
    out['polish-colour'] = bytes(polish)
    screen = bytearray()
    while len(screen) < size:
        screen += b'\x1b[?2026h\x1b[H'
        for row in range(1, 41):
            screen += b'\x1b[%d;1H\x1b[K\x1b[3%dm%-8d\x1b[0m %s' % (
                row, rnd.randrange(8), rnd.randrange(10 ** 6),
                ' '.join(rnd.choice(POLISH) for _ in range(rnd.randrange(2, 10))).encode())
        screen += b'\x1b[?2026l'
    out['full-screen'] = bytes(screen)
    log = bytearray()
    n = 0
    while len(log) < size:
        n += 1
        log += b'[%6d/100000] Building CXX object src/core/term/CMakeFiles/brulion_core_term.dir/screen.cpp.o\r\n' % n
    out['ascii-log'] = bytes(log)
    return out


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('--rounds', type=int, default=5)
    p.add_argument('--runs', type=int, default=3)
    p.add_argument('--mb', type=float, default=10)
    a = p.parse_args()
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    work = tempfile.mkdtemp(prefix='term-bench-')
    files = []
    for name, data in workloads(int(a.mb * 1024 * 1024), random.Random(2026)).items():
        path = os.path.join(work, name)
        open(path, 'wb').write(data)
        files.append(path)
    libexec = subprocess.run(['pkg-config', '--variable=libexecdir', 'Qt6Core'], capture_output=True, text=True,
                             check=True).stdout.strip()
    moc = os.path.join(work, 'moc_terminal.cpp')
    subprocess.run([os.path.join(libexec, 'moc'), os.path.join(root, 'src/core/term/terminal.h'), '-o', moc], check=True)
    main_cpp = os.path.join(work, 'bench.cpp')
    open(main_cpp, 'w').write(BENCH)
    flags = subprocess.run(['pkg-config', '--cflags', '--libs', 'Qt6Core'], capture_output=True, text=True,
                           check=True).stdout.split()
    exe = os.path.join(work, 'bench')
    sources = sorted(glob.glob(os.path.join(root, 'src/core/term/*.cpp')))
    subprocess.run(['c++', '-std=c++20', '-O2', '-DNDEBUG', '-fPIC', '-I', os.path.join(root, 'src/core'),
                    '-I', os.path.join(root, 'src/core/term'), main_cpp, moc] + sources + flags + ['-o', exe], check=True)
    subprocess.run(['cargo', 'build', '-q', '--release', '-p', 'brulion-term', '--example', 'term_bench'],
                   cwd=os.path.join(root, 'rust'), check=True)
    rust = os.path.join(root, 'rust/target/release/examples/term_bench')
    times = {(side, f): [] for side in ('C++', 'Rust') for f in files}
    for _ in range(a.rounds):
        for side, cmd in (('C++', exe), ('Rust', rust)):
            out = subprocess.run([cmd, str(a.runs)] + files, capture_output=True, text=True, check=True).stdout
            for line in out.splitlines():
                f, ns = line.rsplit(' ', 1)
                times[(side, f)].append(int(ns) / 1e6)
    print('| Workload | MB | C++ -O2 ms | Rust release ms | C++ MB/s | Rust MB/s | Rust / C++ |')
    print('|---|---|---|---|---|---|---|')
    for f in files:
        mb = os.path.getsize(f) / (1024 * 1024)
        c = statistics.median(times[('C++', f)])
        r = statistics.median(times[('Rust', f)])
        print(f'| {os.path.basename(f)} | {mb:.1f} | {c:.1f} | {r:.1f} | {mb / c * 1000:.0f} | {mb / r * 1000:.0f} | {r / c:.2f} |')


if __name__ == '__main__':
    main()
