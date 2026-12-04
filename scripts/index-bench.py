#!/usr/bin/env python3
r"""The index module in Rust against the one in C++: building, updates, suggestions, links, lists,
relocation plans, tags as pages.

    nix develop -c scripts/index-bench.py [--rounds 3] [--filter TEXT]

The rows are tests/bench/bench_index.cpp's that the Rust crate can run so far (no full-text index
or query language yet), on the vaults tests/bench/benchdata.h generates (makeVault(1000 / 10000),
relocationVault(1250 / 5000)). The C++ side compiles src/core/{index,canvas,markdown,dates,text,
util} at -O2 into a small program; the Rust side is brulion-index's example `bench_index` in the
release profile (it prints the same "[bench] input" digests, checked here for identity). Each side
times a row as the median of seven batches of about 100 ms (building: the median of five builds);
rounds alternate C++ and Rust and the medians of the rounds are printed as a Markdown table.
"""
import argparse
import concurrent.futures
import glob
import os
import statistics
import subprocess
import tempfile

BENCH = r'''
#include "benchdata.h"
#include "index/index.h"
#include <QCoreApplication>
#include <QRegularExpression>
#include <algorithm>
#include <cstdio>
#include <functional>
#include <vector>

using namespace brulion;
using namespace Qt::StringLiterals;

static double measure(const std::function<void()> &f)
{
    QElapsedTimer t;
    qint64 n = 2;
    qint64 perBatch = 2;
    for (;;) {
        t.start();
        for (qint64 k = 0; k < n; ++k)
            f();
        const qint64 took = t.nsecsElapsed();
        if (took >= 10'000'000) {
            perBatch = ((std::max<qint64>(2, n * 100'000'000 / took)) + 1) & ~qint64(1);
            break;
        }
        n *= 2;
    }
    std::vector<double> samples;
    for (int b = 0; b < 7; ++b) {
        t.restart();
        for (qint64 k = 0; k < perBatch; ++k)
            f();
        samples.push_back(double(t.nsecsElapsed()) / double(perBatch));
    }
    std::sort(samples.begin(), samples.end());
    return samples[samples.size() / 2];
}

static void row(const QString &name, double ns)
{
    std::printf("%s\t%.0f\n", qPrintable(name), ns);
    std::fflush(stdout);
}

static void report(const QString &name, const QList<bench::VaultFile> &files)
{
    std::printf("[bench] input %s: %lld bytes, sha256 %s\n", qPrintable(name), qlonglong(bench::totalBytes(files)),
                bench::digest(files).constData());
    std::fflush(stdout);
}

static bool inProjekty(int n) { return n % 20 < 3; }

static QList<bench::VaultFile> relocationVault(int notes)
{
    QList<bench::VaultFile> files = bench::makeVault(notes, 77);
    int pageCount = 0;
    for (bench::VaultFile &f : files) {
        static const QRegularExpression page(u"^Strony/(Folder \\d+)/Strona (\\d+)\\.md$"_s);
        const QRegularExpressionMatch m = page.match(f.path);
        if (!m.hasMatch())
            continue;
        ++pageCount;
        if (inProjekty(m.captured(2).toInt()))
            f.path = u"Projekty/%1/Strona %2.md"_s.arg(m.captured(1), m.captured(2));
    }
    const int steps = std::max(1, pageCount / 20);
    for (qsizetype i = 0; i < files.size(); ++i) {
        QString &content = files[i].content;
        if (i % 10 == 5) {
            const int n = 20 * int((i * 7) % steps) + int(i % 3);
            const QString target = u"Projekty/Folder %1/Strona %2"_s.arg(n % 50).arg(n);
            content += u"- Zobacz [[%1]] i #[[%1]] oraz [[Strona %2]]\n"_s.arg(target).arg(n + 1);
        }
        if (i % 200 == 7) {
            content += u"\n```query\ntag:praca path:Projekty/ ref:[[Projekty/Folder 1/Strona 1]]\n```\n"_s
                       u"\n```query\ntag:[[Projekty/Folder 1/Strona 1]] -tag:dom\n```\n"_s;
        }
    }
    files.append({u"Projekty/Praca.md"_s, u"# Praca\n\n- strona tagu #ważne\n"_s});
    files.append({u"Dom.md"_s, u"- dom i ogród\n"_s});
    files.append({u"Projekt/Kuchnia.md"_s, u"- przepisy #dom\n"_s});
    return files;
}

static QList<FileMove> movesOf(const QList<bench::VaultFile> &files, const QString &from, const QString &to)
{
    QList<FileMove> moves;
    for (const bench::VaultFile &f : files) {
        if (f.path == from)
            moves.append({f.path, to});
        else if (f.path.startsWith(from + u'/'))
            moves.append({f.path, to + f.path.mid(from.size())});
    }
    return moves;
}

static void build(VaultIndex &index, const QList<bench::VaultFile> &files)
{
    VaultIndex::Batch batch(index);
    for (const bench::VaultFile &f : files)
        index.update(f.path, f.content);
}

static const QString kPopular = u"Strony/Folder 1/Strona 1.md"_s;

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    const QString filter = argc > 1 ? QString::fromUtf8(argv[1]) : QString();
    const auto wanted = [&](const QString &name) { return name.contains(filter); };
    const auto group = [&](const QString &g) { return filter.isEmpty() || filter.startsWith(g) || g.startsWith(filter); };

    for (int n : {1000, 10000}) {
        const QString name = u"buildInMemory %1 notes"_s.arg(n);
        if (!wanted(name))
            continue;
        const QList<bench::VaultFile> files = bench::makeVault(n);
        report(u"makeVault %1 notes"_s.arg(n), files);
        std::vector<double> samples;
        for (int k = 0; k < 5; ++k) {
            auto idx = std::make_unique<VaultIndex>();
            QElapsedTimer t;
            t.start();
            build(*idx, files);
            samples.push_back(double(t.nsecsElapsed()));
            if (idx->paths().size() != n)
                qFatal("wrong count");
        }
        std::sort(samples.begin(), samples.end());
        row(name, samples[2]);
    }

    const int n = 10000;
    bool needsVault = false;
    for (const QString &g : {u"incrementalUpdate"_s, u"suggestPages"_s, u"suggestBlocks"_s, u"links"_s, u"lists"_s})
        needsVault = needsVault || group(g);
    if (needsVault) {
        const QList<bench::VaultFile> files = bench::makeVault(n);
        report(u"makeVault %1 notes"_s.arg(n), files);
        VaultIndex idx;
        build(idx, files);
        idx.flushSearch();
        for (const QString &change :
             {u"append to journal"_s, u"edit popular page"_s, u"edit 20 KB page"_s, u"rename popular page"_s}) {
            const QString name = u"incrementalUpdate %1 notes %2"_s.arg(n).arg(change);
            if (!wanted(name))
                continue;
            QString path = files.first().path;
            if (change.contains(u"popular"_s))
                path = kPopular;
            if (change.contains(u"20 KB"_s)) {
                qsizetype best = 0;
                for (const bench::VaultFile &f : files) {
                    if (!f.path.startsWith(u"journals/"_s) && f.content.size() > best) {
                        best = f.content.size();
                        path = f.path;
                    }
                }
            }
            const QString original = idx.content(path);
            const QString edited = original + u"\n- nowy wpis o [[Strona 3]] #praca ⏰ 2026-10-20 09:00\n"_s;
            const QString renamed = u"Strony/Folder 1/Strona pierwsza.md"_s;
            int flip = 0;
            const double ns = measure([&] {
                if (change.startsWith(u"rename"_s)) {
                    if (flip++ & 1)
                        idx.rename(renamed, path, original);
                    else
                        idx.rename(path, renamed, original);
                } else {
                    idx.update(path, (flip++ & 1) ? original : edited);
                }
            });
            if (change.startsWith(u"rename"_s)) {
                if (idx.contains(renamed))
                    idx.rename(renamed, path, original);
            } else {
                idx.update(path, original);
            }
            QCoreApplication::processEvents();
            row(name, ns);
        }
        const std::pair<QString, QString> prefixes[] = {
                {u"'stro'"_s, u"stro"_s}, {u"empty"_s, QString()}, {u"'Strona 12'"_s, u"Strona 12"_s},
                {u"fuzzy 'sotrna'"_s, u"sotrna"_s}};
        for (const auto &[label, prefix] : prefixes) {
            const QString name = u"suggestPages %1 notes %2"_s.arg(n).arg(label);
            if (wanted(name))
                row(name, measure([&] { (void)idx.suggestPages(prefix, 20); }));
        }
        const std::pair<QString, QString> texts[] = {{u"'kawa ogród'"_s, u"kawa ogród"_s}, {u"empty"_s, QString()}};
        for (const auto &[label, text] : texts) {
            const QString name = u"suggestBlocks %1 notes %2"_s.arg(n).arg(label);
            if (wanted(name))
                row(name, measure([&] { (void)idx.suggestBlocks(text, 20); }));
        }
        const QString journal = files.first().path;
        QString big = kPopular;
        qsizetype best = 0;
        for (const bench::VaultFile &f : files) {
            if (f.content.size() > best) {
                best = f.content.size();
                big = f.path;
            }
        }
        for (const QString &what : {u"backlinks popular"_s, u"backlinks journal"_s, u"linksTo popular"_s,
                                    u"unlinked popular"_s, u"outgoing 20 KB page"_s, u"resolveLink"_s}) {
            const QString name = u"links %1 notes %2"_s.arg(n).arg(what);
            if (!wanted(name))
                continue;
            qsizetype sink = 0;
            row(name, measure([&] {
                    if (what == u"backlinks popular")
                        sink += idx.backlinks(kPopular).size();
                    else if (what == u"backlinks journal")
                        sink += idx.backlinks(journal).size();
                    else if (what == u"linksTo popular")
                        sink += idx.linksTo(kPopular).size();
                    else if (what == u"unlinked popular")
                        sink += idx.unlinkedReferences(kPopular).size();
                    else if (what == u"outgoing 20 KB page")
                        sink += idx.outgoingLinks(big).size();
                    else
                        sink += idx.resolveLink(u"strona 4321"_s, journal).has_value();
                }));
        }
        for (const QString &what :
             {u"tasks"_s, u"tags"_s, u"reminders"_s, u"journals"_s, u"missingPages"_s, u"paths"_s, u"graph"_s}) {
            const QString name = u"lists %1 notes %2"_s.arg(n).arg(what);
            if (!wanted(name))
                continue;
            qsizetype sink = 0;
            row(name, measure([&] {
                    if (what == u"tasks")
                        sink += idx.tasks().size();
                    else if (what == u"tags")
                        sink += idx.tags().size();
                    else if (what == u"reminders")
                        sink += idx.reminders().size();
                    else if (what == u"journals")
                        sink += idx.journals().size();
                    else if (what == u"missingPages")
                        sink += idx.missingPages().size();
                    else if (what == u"paths")
                        sink += idx.paths().size();
                    else
                        sink += idx.graph(true, true).edges.size();
                }));
        }
    }

    for (int n : {1250, 5000}) {
        if (!group(u"planRelocation"_s) && !group(u"tagPageOpen"_s) && !group(u"suggestTags"_s))
            continue;
        const QList<bench::VaultFile> files = relocationVault(n);
        report(u"relocationVault %1 notes"_s.arg(n), files);
        VaultIndex idx;
        build(idx, files);
        for (const QString &what : {u"folder rename"_s, u"folder move"_s, u"page rename"_s}) {
            const QString name = u"planRelocation %1 notes %2"_s.arg(n).arg(what);
            if (!wanted(name))
                continue;
            QList<FileMove> moves;
            if (what == u"folder rename")
                moves = movesOf(files, u"Projekty"_s, u"Archiwum"_s);
            else if (what == u"folder move")
                moves = movesOf(files, u"Projekty"_s, u"Archiwum/Projekty"_s);
            else
                moves = {{u"Projekty/Folder 1/Strona 1.md"_s, u"Projekty/Folder 1/Strona pierwsza.md"_s}};
            RelocationPlan plan;
            row(name, measure([&] { plan = idx.planRelocation(moves); }));
        }
        for (const QString &what : {u"warm"_s, u"after a save"_s, u"save"_s}) {
            const QString name = u"tagPageOpen %1 notes %2"_s.arg(n).arg(what);
            if (!wanted(name))
                continue;
            const QString page = u"Projekty/Praca.md"_s;
            const QString journal = files.first().path;
            const QString original = idx.content(journal);
            const QString edited = original + u"- nowy wpis #praca\n"_s;
            int flip = 0;
            row(name, measure([&] {
                    if (what != u"warm")
                        idx.update(journal, (flip++ & 1) ? original : edited);
                    if (what != u"save") {
                        qsizetype k = idx.tags().size() + idx.tagsNaming(page).size();
                        k += idx.tagReferences(page).size();
                        k += idx.backlinks(page).size();
                        (void)k;
                    }
                }));
            idx.update(journal, original);
            QCoreApplication::processEvents();
        }
        const std::pair<QString, QString> tagPrefixes[] = {
                {u"'pra'"_s, u"pra"_s}, {u"empty"_s, QString()}, {u"'stro'"_s, u"stro"_s}, {u"'kuch'"_s, u"kuch"_s}};
        for (const auto &[label, prefix] : tagPrefixes) {
            const QString name = u"suggestTags %1 notes %2"_s.arg(n).arg(label);
            if (wanted(name))
                row(name, measure([&] { (void)idx.suggestTags(prefix, 20); }));
        }
    }
    return 0;
}
'''


def run(cmd, filt):
    """{row: ns} and {row: input digest line} of one run."""
    done = subprocess.run([cmd, filt], capture_output=True, text=True, check=True)
    out = done.stdout + '\n' + done.stderr
    times, inputs = {}, {}
    for line in out.splitlines():
        if line.startswith('[bench] input '):
            name, rest = line[len('[bench] input '):].split(': ', 1)
            inputs[name] = rest
        elif '\t' in line:
            name, ns = line.rsplit('\t', 1)
            times[name] = float(ns)
    return times, inputs


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('--rounds', type=int, default=3, help='rounds alternating C++ and Rust')
    p.add_argument('--filter', default='', help='only the rows whose name contains this text')
    p.add_argument('--jobs', type=int, default=8, help='C++ files compiled at once')
    a = p.parse_args()
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    work = tempfile.mkdtemp(prefix='index-bench-')
    main_cpp = os.path.join(work, 'bench.cpp')
    open(main_cpp, 'w').write(BENCH)
    flags = subprocess.run(['pkg-config', '--cflags', '--libs', 'Qt6Core', 'Qt6Test'], capture_output=True, text=True,
                           check=True).stdout.split()
    libexec = subprocess.run(['pkg-config', '--variable=libexecdir', 'Qt6Core'], capture_output=True, text=True,
                             check=True).stdout.strip()
    exe = os.path.join(work, 'bench')
    sources = []
    for module in ('index', 'canvas', 'markdown', 'dates', 'text', 'util'):
        sources += sorted(glob.glob(os.path.join(root, f'src/core/{module}/*.cpp')))
    # util's pictures (miniz, no use here) stay out.
    sources = [s for s in sources if os.path.basename(s) not in ('pixels.cpp', 'pictureheader.cpp')]
    cflags = ['-std=c++20', '-O2', '-DNDEBUG', '-fPIC', '-DQT_NO_KEYWORDS', '-DQT_NO_CAST_FROM_ASCII',
              '-DQT_USE_QSTRINGBUILDER', '-I', os.path.join(root, 'src/core'), '-I', os.path.join(root, 'tests/bench')]
    cflags += [f for f in flags if not f.startswith(('-L', '-l'))]
    # VaultIndex is a QObject: its moc.
    moc_cpp = os.path.join(work, 'moc_vaultindex.cpp')
    subprocess.run([os.path.join(libexec, 'moc'), '-DQT_NO_KEYWORDS', os.path.join(root, 'src/core/index/vaultindex.h'),
                    '-o', moc_cpp], check=True)

    def compile_one(source):
        obj = os.path.join(work, f'{len(source)}-{abs(hash(source))}.o')
        subprocess.run(['c++', '-c', source, '-o', obj] + cflags, check=True)
        return obj

    with concurrent.futures.ThreadPoolExecutor(max_workers=a.jobs) as pool:
        objects = list(pool.map(compile_one, [main_cpp, moc_cpp] + sources))
    subprocess.run(['c++'] + objects + [f for f in flags if f.startswith(('-L', '-l'))] + ['-o', exe], check=True)
    subprocess.run(['cargo', 'build', '-q', '--release', '-p', 'brulion-index', '--example', 'bench_index'],
                   cwd=os.path.join(root, 'rust'), check=True)
    rust = os.path.join(root, 'rust/target/release/examples/bench_index')
    times = {}
    rows = []
    for _ in range(a.rounds):
        digests = {}
        for side, cmd in (('C++', exe), ('Rust', rust)):
            t, inputs = run(cmd, a.filter)
            digests[side] = inputs
            for name, ns in t.items():
                if name not in rows:
                    rows.append(name)
                times.setdefault((side, name), []).append(ns)
        for name, d in digests['C++'].items():
            if digests['Rust'].get(name) != d:
                raise SystemExit(f'input {name} differs: C++ {d}, Rust {digests["Rust"].get(name)}')
    print('| Row | C++ -O2 µs | Rust release µs | Rust / C++ |')
    print('|---|---|---|---|')
    for name in rows:
        if ('C++', name) not in times or ('Rust', name) not in times:
            continue
        c = statistics.median(times[('C++', name)]) / 1000
        r = statistics.median(times[('Rust', name)]) / 1000
        print(f'| {name} | {c:.1f} | {r:.1f} | {r / c:.2f} |')


if __name__ == '__main__':
    main()
