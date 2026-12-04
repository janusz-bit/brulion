#!/usr/bin/env python3
r"""The markdown module in Rust against the one in C++: parseNote, BlockDocument and the renderer.

    nix develop -c scripts/markdown-bench.py [--rounds 3] [--filter TEXT]

The rows are tests/bench/bench_markdown.cpp's (full profile), on the inputs tests/bench/benchdata.h
generates: parseNote on typical notes and pathological input, BlockDocument's load and typing
(setBody the short and the long way, a keystroke as PageController handles it: setBody + the whole
text + the frontmatter's mode key) and the InlineRenderer per block and per page. The C++ side
compiles src/core/{markdown,dates,text,util} at -O2 into a small program; the Rust side is
brulion-markdown's example `bench_markdown` in the release profile (it prints the same "[bench]
input" digests, checked here for identity). Each side times a row as the median of seven batches
of about 100 ms; rounds alternate C++ and Rust (another session's load shifts both alike) and the
medians of the rounds are printed as a Markdown table.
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
#include "markdown/markdown.h"
#include <QHash>
#include <algorithm>
#include <cstdio>
#include <functional>
#include <vector>

using namespace brulion;
using namespace brulion::markdown;
using namespace Qt::StringLiterals;

static double measure(const std::function<void()> &f)
{
    // The batch size from doubling runs of at least 10 ms (an even count: the typing rows
    // alternate two bodies, one of which changes nothing).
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

static bool wanted(const QString &name, const QString &filter) { return name.contains(filter); }

static void row(const QString &name, double ns)
{
    std::printf("%s\t%.0f\n", qPrintable(name), ns);
    std::fflush(stdout);
}

static QString typicalNote(int kb)
{
    bench::Rng r(quint64(kb) * 31 + 1);
    return bench::documentNote(r, kb, 500, qsizetype(kb) * 1024);
}

static QString outline(int blocks)
{
    bench::Rng r{quint64(blocks)};
    return bench::outlineNote(r, blocks, 500);
}

static int middleItem(const BlockDocument &doc)
{
    for (int i = doc.count() / 2; i < doc.count(); ++i) {
        if (doc.at(i).kind != BlockKind::ListItem || doc.hasChildren(i))
            continue;
        for (int j = i - 1; j >= 0; --j) {
            if (doc.at(j).depth < doc.at(i).depth)
                break;
            if (doc.at(j).depth == doc.at(i).depth && doc.at(j).parent == doc.at(i).parent)
                return i;
        }
    }
    return doc.count() / 2;
}

int main(int argc, char **argv)
{
    const QString filter = argc > 1 ? QString::fromLocal8Bit(argv[1]) : QString();
    const VaultConfig config;
    QList<std::pair<QString, QString>> parseRows;
    for (int kb : {1, 5, 20, 50})
        parseRows.append({u"document %1 KB"_s.arg(kb), typicalNote(kb)});
    parseRows.append({u"document 1 MB"_s, typicalNote(1024)});
    parseRows.append({u"journal outline 200 blocks"_s, outline(200)});
    parseRows.append({u"outline 5000 blocks"_s, outline(5000)});
    for (int n : {2000, 5000, 20000})
        parseRows.append({u"inline html x%1"_s.arg(n), bench::inlineHtml(n)});
    for (int n : {1000, 5000, 20000, 50000})
        parseRows.append({u"flat list %1 items"_s.arg(n), bench::longList(n)});
    for (int n : {1000, 5000, 20000})
        parseRows.append({u"links+tags %1 lines"_s.arg(n), bench::manyLinksTags(n)});
    for (int n : {1000, 5000}) {
        QString p;
        for (int i = 0; i < n; ++i)
            p += u"[[Strona %1]] #tag%2 "_s.arg(i).arg(i % 50);
        parseRows.append({u"one paragraph %1 links"_s.arg(n), p + u'\n'});
    }
    for (int n : {5000, 20000}) {
        QString p;
        for (int i = 0; i < n; ++i)
            p += u"a < b "_s;
        parseRows.append({u"one paragraph %1 '<'"_s.arg(n), p + u'\n'});
    }
    for (const auto &[rowName, content] : parseRows) {
        const QString name = u"parse "_s + rowName;
        if (!wanted(name, filter))
            continue;
        bench::reportInput(name, content);
        std::fflush(stdout);
        row(name, measure([&] {
                const ParsedNote note = parseNote(u"Strony/Notatka.md"_s, content, config);
                Q_UNUSED(note);
            }));
    }
    for (int n : {500, 5000}) {
        const QString content = outline(n);
        const QString load = u"blockdoc load outline %1 blocks"_s.arg(n);
        if (wanted(load, filter))
            row(load, measure([&] {
                    BlockDocument doc(content);
                    Q_UNUSED(doc);
                }));
        for (const QString &op : {u"setBody"_s, u"setBody the long way"_s, u"keystroke"_s}) {
            const QString name = u"blockdoc %1 blocks %2"_s.arg(n).arg(op);
            if (!wanted(name, filter))
                continue;
            BlockDocument doc(content);
            const int i = middleItem(doc);
            const QString body = doc.at(i).body;
            const QString longer = op == u"keystroke" ? body + u"x"_s : body + u" x"_s;
            if (op == u"setBody the long way")
                doc.setTypingShortcut(false);
            int flip = 0;
            qsizetype sink = 0;
            row(name, measure([&] {
                    ++flip;
                    doc.setBody(i, (flip & 1) ? body : longer);
                    if (op == u"keystroke") {
                        const QString text = doc.toString();
                        const std::optional<NoteMode> key = markdown::frontmatterNoteMode(text);
                        sink += text.size() + (key ? 1 : 0);
                    }
                }));
            if (sink < 0)
                return 1;
        }
    }
    QHash<QString, QString> pages;
    for (int i = 0; i < 500; ++i)
        pages.insert(u"Strona %1"_s.arg(i), u"Strony/Folder %1/Strona %2.md"_s.arg(i % 50).arg(i));
    RenderContext ctx;
    ctx.resolvePage = [&](const QString &target) -> std::optional<QString> {
        const auto it = pages.constFind(target);
        return it == pages.cend() ? std::nullopt : std::optional<QString>(*it);
    };
    ctx.blockText = [](const QString &id) -> std::optional<QString> { return u"Tekst bloku "_s + id; };
    ctx.inlineCalc = [](const QString &) { return u"42"_s; };
    ctx.linkTitle = journalLinkTitle(VaultConfig(), dates::UiLocale::Polish, bench::fixedToday());
    ctx.today = bench::fixedToday();
    const InlineRenderer renderer(ctx);
    bench::Rng r(2);
    QString longPara;
    for (int k = 0; k < 20; ++k) {
        const QString text = bench::sentence(r);
        const QString target = bench::pageTarget(r, 500);
        const QString tag = r.pick(bench::tagNames());
        longPara += text + u" [["_s + target + u"]] #"_s + tag + u' ';
    }
    const QList<std::pair<QString, QString>> blocks = {
            {u"plain sentence"_s, u"Kupić farbę do łazienki i zadzwonić do mamy w sprawie obiadu."_s},
            {u"link + tag + bold"_s,
             u"Spotkanie o **budżecie** z [[Strona 12]] i [[Strona 7|zespołem]] #praca #projekt/brulion"_s},
            {u"task with dates"_s, u"[ ] Opłacić rachunek za prąd 📅 2026-10-20 🔁 every month ⏰ 2026-10-19 18:00"_s},
            {u"journal link + url + code"_s,
             u"Notatki z [[2026-10-13]]: `kod` i https://example.com/a/b?c=d oraz ((b12x3))"_s},
            {u"paragraph 2 KB, 20 links"_s, longPara},
    };
    for (const auto &[rowName, body] : blocks) {
        const QString name = u"renderBlock "_s + rowName;
        if (!wanted(name, filter))
            continue;
        bench::reportInput(name, body);
        std::fflush(stdout);
        const BlockKind kind = body.startsWith(u"[ ]"_s) ? BlockKind::ListItem : BlockKind::Paragraph;
        row(name, measure([&] {
                const QString html = renderer.renderBlock(body, kind);
                Q_UNUSED(html);
            }));
    }
    for (int n : {200, 5000}) {
        const QString name = u"renderPage %1 blocks"_s.arg(n);
        if (!wanted(name, filter))
            continue;
        const BlockDocument doc(outline(n));
        row(name, measure([&] {
                qsizetype total = 0;
                for (int i = 0; i < doc.count(); ++i)
                    total += renderer.renderBlock(doc.at(i).body, doc.at(i).kind).size();
                Q_UNUSED(total);
            }));
    }
}
'''


def run(cmd, filt):
    """{row: ns} and {row: input digest line} of one run."""
    done = subprocess.run([cmd, filt], capture_output=True, text=True, check=True)
    out = done.stdout + '\n' + done.stderr  # qInfo() writes the C++'s input lines to stderr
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
    p.add_argument('--rounds', type=int, default=3)
    p.add_argument('--filter', default='')
    p.add_argument('--jobs', type=int, default=8, help='C++ files compiled at once')
    a = p.parse_args()
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    work = tempfile.mkdtemp(prefix='markdown-bench-')
    main_cpp = os.path.join(work, 'bench.cpp')
    open(main_cpp, 'w').write(BENCH)
    flags = subprocess.run(['pkg-config', '--cflags', '--libs', 'Qt6Core', 'Qt6Test'], capture_output=True,
                           text=True, check=True).stdout.split()
    exe = os.path.join(work, 'bench')
    sources = []
    for module in ('markdown', 'dates', 'text', 'util'):
        sources += sorted(glob.glob(os.path.join(root, f'src/core/{module}/*.cpp')))
    # util's pictures (miniz, no use here) stay out.
    sources = [s for s in sources if os.path.basename(s) not in ('pixels.cpp', 'pictureheader.cpp')]
    cflags = ['-std=c++20', '-O2', '-DNDEBUG', '-fPIC', '-DQT_NO_KEYWORDS', '-DQT_NO_CAST_FROM_ASCII',
              '-DQT_USE_QSTRINGBUILDER', '-I', os.path.join(root, 'src/core'), '-I', os.path.join(root, 'tests/bench')]
    cflags += [f for f in flags if not f.startswith(('-L', '-l'))]

    def compile_one(source):
        obj = os.path.join(work, f'{len(source)}-{abs(hash(source))}.o')
        subprocess.run(['c++', '-c', source, '-o', obj] + cflags, check=True)
        return obj

    with concurrent.futures.ThreadPoolExecutor(max_workers=a.jobs) as pool:
        objects = list(pool.map(compile_one, [main_cpp] + sources))
    subprocess.run(['c++'] + objects + [f for f in flags if f.startswith(('-L', '-l'))] + ['-o', exe], check=True)
    subprocess.run(['cargo', 'build', '-q', '--release', '-p', 'brulion-markdown', '--example', 'bench_markdown'],
                   cwd=os.path.join(root, 'rust'), check=True)
    rust = os.path.join(root, 'rust/target/release/examples/bench_markdown')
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
        c = statistics.median(times[('C++', name)]) / 1000
        r = statistics.median(times[('Rust', name)]) / 1000
        print(f'| {name} | {c:.1f} | {r:.1f} | {r / c:.2f} |')


if __name__ == '__main__':
    main()
