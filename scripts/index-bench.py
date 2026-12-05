#!/usr/bin/env python3
r"""The index module in Rust against the one in C++: building, updates, suggestions, links, lists,
relocation plans, tags as pages.

    nix develop -c scripts/index-bench.py [--rounds 3] [--filter TEXT]

The rows are tests/bench/bench_index.cpp's in its order at its small profile's sizes, on the vaults
tests/bench/benchdata.h generates (makeVault(1000 / 10000), relocationVault(1250 / 5000)) — all but
memory, openFromDisk and moveImpact (heap statistics, a vault on disk, the notebook module: see
the example's docs). relocationSteps' "turns" rows are counts (printed in the µs columns). The C++ side compiles src/core/{index,canvas,markdown,dates,text,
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
#include "index/querycache.h"
#include <QCoreApplication>
#include <QHash>
#include <limits>
#include <map>
#include <memory>
#include <numeric>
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

template<class S, class Setup, class Run>
static double once(int k, Setup setup, Run run, S &last)
{
    std::vector<double> samples;
    for (int i = 0; i < k; ++i) {
        S state = setup();
        QElapsedTimer t;
        t.start();
        run(state);
        samples.push_back(double(t.nsecsElapsed()));
        last = std::move(state);
    }
    std::sort(samples.begin(), samples.end());
    return samples[samples.size() / 2];
}

static void reportText(const QString &name, const QString &text)
{
    std::printf("[bench] input %s: %lld bytes, sha256 %s\n", qPrintable(name), qlonglong(text.toUtf8().size()),
                bench::digest(text).constData());
    std::fflush(stdout);
}

struct Fixtures {
    std::map<int, QList<bench::VaultFile>> vaults;
    std::map<int, std::unique_ptr<VaultIndex>> indexes;
    std::map<int, std::pair<QList<bench::VaultFile>, std::unique_ptr<VaultIndex>>> relocation;

    const QList<bench::VaultFile> &files(int n)
    {
        auto it = vaults.find(n);
        if (it == vaults.end()) {
            it = vaults.emplace(n, bench::makeVault(n)).first;
            report(u"makeVault %1 notes"_s.arg(n), it->second);
        }
        return it->second;
    }
    VaultIndex &index(int n)
    {
        auto &idx = indexes[n];
        if (!idx) {
            idx = std::make_unique<VaultIndex>();
            build(*idx, files(n));
            idx->flushSearch();
        }
        return *idx;
    }
    std::pair<QList<bench::VaultFile>, std::unique_ptr<VaultIndex>> &reloc(int n)
    {
        auto &r = relocation[n];
        if (!r.second) {
            r.first = relocationVault(n);
            report(u"relocationVault %1 notes"_s.arg(n), r.first);
            r.second = std::make_unique<VaultIndex>();
            build(*r.second, r.first);
        }
        return r;
    }
};

static QString largest(const QList<bench::VaultFile> &files, bool pagesOnly)
{
    QString path = kPopular;
    qsizetype best = 0;
    for (const bench::VaultFile &f : files) {
        if (pagesOnly && f.path.startsWith(u"journals/"_s))
            continue;
        if (f.content.size() > best) {
            best = f.content.size();
            path = f.path;
        }
    }
    return path;
}

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    const QString filter = argc > 1 ? QString::fromUtf8(argv[1]) : QString();
    const auto wanted = [&](const QString &name) { return name.contains(filter); };
    Fixtures fx;
    const VaultConfig config;
    const QDate today = bench::fixedToday();

    for (int n : {1000, 10000}) {
        const QString name = u"buildInMemory %1 notes"_s.arg(n);
        if (!wanted(name))
            continue;
        const auto &files = fx.files(n);
        std::unique_ptr<VaultIndex> idx;
        const double ns = once(5, [] { return std::make_unique<VaultIndex>(); },
                               [&](std::unique_ptr<VaultIndex> &i) { build(*i, files); }, idx);
        if (idx->paths().size() != n)
            qFatal("wrong count");
        row(name, ns);
    }
    for (int n : {1000, 10000}) {
        const QString name = u"firstSearch %1 notes"_s.arg(n);
        if (!wanted(name))
            continue;
        const auto &files = fx.files(n);
        std::unique_ptr<VaultIndex> idx;
        const double ns = once(
                3,
                [&] {
                    auto i = std::make_unique<VaultIndex>();
                    build(*i, files);
                    return i;
                },
                [&](std::unique_ptr<VaultIndex> &i) { i->flushSearch(); }, idx);
        if (idx->pendingSearchDocuments() != 0)
            qFatal("pending");
        row(name, ns);
    }
    for (int n : {1000, 10000}) {
        const QString name = u"prepare %1 notes"_s.arg(n);
        if (!wanted(name))
            continue;
        const auto &files = fx.files(n);
        std::shared_ptr<std::vector<PreparedNote>> prepared;
        const double ns = once(
                3,
                [&] {
                    auto v = std::make_shared<std::vector<PreparedNote>>();
                    v->reserve(size_t(files.size()));
                    return v;
                },
                [&](std::shared_ptr<std::vector<PreparedNote>> &v) {
                    for (const bench::VaultFile &f : files)
                        v->push_back(VaultIndex::prepare(f.path, f.content, config));
                },
                prepared);
        if (qsizetype(prepared->size()) != n)
            qFatal("wrong count");
        row(name, ns);
    }
    for (int n : {1000, 10000}) {
        const QString name = u"mergePrepared %1 notes"_s.arg(n);
        if (!wanted(name))
            continue;
        const auto &all = fx.files(n);
        QList<qsizetype> byPath(all.size());
        std::iota(byPath.begin(), byPath.end(), qsizetype(0));
        std::ranges::sort(byPath, {}, [&](qsizetype i) { return all[i].path; });
        QList<qsizetype> journals, order;
        QHash<qsizetype, quint64> rank;
        for (qsizetype r = 0; r < byPath.size(); ++r) {
            rank.insert(byPath[r], quint64(r));
            (all[byPath[r]].path.startsWith(config.journalsFolder + u'/') ? journals : order).append(byPath[r]);
        }
        std::ranges::reverse(journals);
        order = journals + order;
        struct State {
            std::shared_ptr<std::vector<PreparedNote>> prepared;
            std::shared_ptr<VaultIndex> idx;
        };
        State last;
        const double ns = once(
                3,
                [&] {
                    State s{std::make_shared<std::vector<PreparedNote>>(), std::make_shared<VaultIndex>(config)};
                    s.prepared->reserve(size_t(all.size()));
                    for (const bench::VaultFile &f : all)
                        s.prepared->push_back(VaultIndex::prepare(f.path, f.content, config));
                    return s;
                },
                [&](State &s) {
                    VaultIndex::Batch batch(*s.idx, VaultIndex::Links::AtEnd);
                    const quint64 base = s.idx->reserveSequence(all.size());
                    for (const qsizetype i : std::as_const(order))
                        s.idx->updatePrepared(std::move((*s.prepared)[size_t(i)]), base + rank.value(i));
                },
                last);
        if (last.idx->paths().size() != n)
            qFatal("wrong count");
        row(name, ns);
    }

    const auto identity = indexcache::Identity::current(config, u"bench"_s);
    const auto statOne = [](const VaultPath &p) -> std::optional<FileStat> { return FileStat{p, false, 1, 1}; };
    for (int n : {1000, 10000}) {
        const QString name = u"cacheEncode %1 notes"_s.arg(n);
        if (!wanted(name))
            continue;
        VaultIndex &idx = fx.index(n);
        QByteArray out;
        const double ns = once(3, [] { return QByteArray(); },
                               [&](QByteArray &o) { o = indexcache::encode(idx, identity, statOne); }, out);
        std::fprintf(stderr, "[bench] index cache %d notes: %lld bytes\n", n, qlonglong(out.size()));
        row(name, ns);
    }
    for (int n : {1000, 10000}) {
        const QString name = u"cacheSnapshot %1 notes"_s.arg(n);
        if (!wanted(name))
            continue;
        VaultIndex &idx = fx.index(n);
        std::shared_ptr<const indexcache::Snapshot> snapshot;
        const double ns = once(3, [] { return std::shared_ptr<const indexcache::Snapshot>(); },
                               [&](std::shared_ptr<const indexcache::Snapshot> &s) {
                                   s = indexcache::Snapshot::take(idx, identity, statOne);
                               },
                               snapshot);
        if (snapshot->noteCount() != n || !snapshot->hasSearch())
            qFatal("bad snapshot");
        row(name, ns);
    }
    for (int n : {1000, 10000}) {
        const QString name = u"cacheDecode %1 notes"_s.arg(n);
        if (!wanted(name))
            continue;
        VaultIndex &idx = fx.index(n);
        const auto &files = fx.files(n);
        QHash<VaultPath, qint64> sizes;
        for (const bench::VaultFile &f : files)
            sizes.insert(f.path, f.content.toUtf8().size());
        const QByteArray bytes = indexcache::encode(idx, identity, [&](const VaultPath &p) -> std::optional<FileStat> {
            return FileStat{p, false, sizes.value(p), 1};
        });
        qsizetype decoded = 0;
        const double ns = once(3, [] { return qsizetype(0); },
                               [&](qsizetype &d) {
                                   const auto reader = indexcache::Reader::open(bytes, identity);
                                   for (const bench::VaultFile &f : files) {
                                       if (const indexcache::Record *r = reader->find(f.path))
                                           d += reader->decodeNote(*r, f.path, f.content, config) ? 1 : 0;
                                   }
                                   indexcache::Reader::SearchDecoder search = reader->searchDecoder();
                                   search.step(std::numeric_limits<int>::max());
                                   if (search.failed())
                                       qFatal("search failed");
                               },
                               decoded);
        if (decoded != n)
            qFatal("decoded %lld", qlonglong(decoded));
        row(name, ns);
    }

    for (const QString &change :
         {u"append to journal"_s, u"edit popular page"_s, u"edit 20 KB page"_s, u"rename popular page"_s}) {
        for (const bool flush : {false, true}) {
            const QString name =
                    u"incrementalUpdate 10000 notes %1%2"_s.arg(change, flush ? u" + search"_s : QString());
            if (!wanted(name))
                continue;
            VaultIndex &idx = fx.index(10000);
            const auto &files = fx.files(10000);
            QString path = files.first().path;
            if (change.contains(u"popular"_s))
                path = kPopular;
            if (change.contains(u"20 KB"_s))
                path = largest(files, true);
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
                if (flush)
                    idx.flushSearch();
            });
            if (change.startsWith(u"rename"_s)) {
                if (idx.contains(renamed))
                    idx.rename(renamed, path, original);
            } else {
                idx.update(path, original);
            }
            idx.flushSearch();
            QCoreApplication::processEvents();
            row(name, ns);
        }
    }

    for (int kb : {50, 200, 1000}) {
        const QString name = u"searchLargeNote %1 KB note"_s.arg(kb);
        if (!wanted(name))
            continue;
        bench::Rng r{quint64(kb)};
        const QString big = bench::documentNote(r, 99999, 500, qsizetype(kb) * 1024);
        reportText(u"searchLargeNote %1 KB"_s.arg(kb), big);
        VaultIndex &idx = fx.index(1000);
        const QString path = u"Strony/Duża notatka.md"_s;
        const QString other = big + u"\nkoniec\n"_s;
        int flip = 0;
        const double ns = measure([&] {
            idx.update(path, (flip++ & 1) ? big : other);
            idx.flushSearch();
        });
        idx.remove(path);
        idx.flushSearch();
        QCoreApplication::processEvents();
        row(name, ns);
    }
    for (int kb : {50, 200, 1000}) {
        const QString name = u"searchApplyLargeNote %1 KB note"_s.arg(kb);
        if (!wanted(name))
            continue;
        VaultIndex &idx = fx.index(1000);
        SearchIndex search;
        for (const VaultPath &p : idx.paths())
            search.set(p, p, {}, idx.content(p));
        bench::Rng r{quint64(kb)};
        const QString big = bench::documentNote(r, 99999, 500, qsizetype(kb) * 1024);
        const QString path = u"Strony/Duża notatka.md"_s;
        const SearchIndex::Document a = SearchIndex::prepare(path, {}, big);
        const SearchIndex::Document b = SearchIndex::prepare(path, {}, QString(big + u"\nkoniec\n"_s));
        search.set(path, a);
        int flip = 0;
        row(name, measure([&] { search.set(path, (flip++ & 1) ? a : b); }));
    }

    const std::pair<QString, QString> searches[] = {
            {u"exact"_s, u"spotkanie"_s},       {u"prefix"_s, u"spot"_s},
            {u"folded"_s, u"zolw"_s},           {u"diacritics"_s, u"żółw"_s},
            {u"fuzzy"_s, u"spotkanei"_s},       {u"two words"_s, u"budżet faktura"_s},
            {u"common word"_s, u"się"_s},       {u"one letter"_s, u"s"_s},
            {u"no hits"_s, u"xyzzyqwerty"_s},   {u"title"_s, u"Strona 1234"_s},
            {u"five words"_s, u"kupić farbę do ogrodu jutro"_s},
    };
    for (const auto &[label, q] : searches) {
        const QString name = u"search 10000 notes %1"_s.arg(label);
        if (!wanted(name))
            continue;
        VaultIndex &idx = fx.index(10000);
        row(name, measure([&] { (void)idx.search(q); }));
    }
    const std::pair<QString, QString> prefixes[] = {
            {u"'stro'"_s, u"stro"_s}, {u"empty"_s, QString()}, {u"'Strona 12'"_s, u"Strona 12"_s},
            {u"fuzzy 'sotrna'"_s, u"sotrna"_s}};
    for (const auto &[label, prefix] : prefixes) {
        const QString name = u"suggestPages 10000 notes %1"_s.arg(label);
        if (!wanted(name))
            continue;
        VaultIndex &idx = fx.index(10000);
        row(name, measure([&] { (void)idx.suggestPages(prefix, 20); }));
    }
    const std::pair<QString, QString> texts[] = {{u"'kawa ogród'"_s, u"kawa ogród"_s}, {u"empty"_s, QString()}};
    for (const auto &[label, text] : texts) {
        const QString name = u"suggestBlocks 10000 notes %1"_s.arg(label);
        if (!wanted(name))
            continue;
        VaultIndex &idx = fx.index(10000);
        row(name, measure([&] { (void)idx.suggestBlocks(text, 20); }));
    }

    const std::pair<QString, QString> queries[] = {
            {u"open due this week"_s, u"status:open due:<=+7d sort:due"_s},
            {u"overdue"_s, u"status:open due:overdue sort:due limit:20"_s},
            {u"tag praca"_s, u"tag:praca"_s},
            {u"tag + -tag"_s, u"type:tasks tag:zakupy -tag:dom"_s},
            {u"all tasks sorted"_s, u"type:tasks sort:due,-priority,page"_s},
            {u"text group page"_s, u"type:blocks \"łódź\" group:page"_s},
            {u"reminders week"_s, u"remind:this-week"_s},
            {u"ref popular"_s, u"type:blocks ref:[[Strona 1]]"_s},
    };
    for (const auto &[label, source] : queries) {
        const QString name = u"query 10000 notes %1"_s.arg(label);
        if (!wanted(name))
            continue;
        VaultIndex &idx = fx.index(10000);
        if (!std::holds_alternative<Query>(parseQuery(source)))
            qFatal("bad query");
        row(name, measure([&] {
                const auto parsed = parseQuery(source);
                const QueryResult r = runQuery(std::get<Query>(parsed), idx, today);
                Q_UNUSED(r);
            }));
    }
    const std::pair<QString, QString> cachedQueries[] = {
            {u"tag praca"_s, u"tag:praca"_s}, {u"all tasks sorted"_s, u"type:tasks sort:due,-priority,page"_s}};
    for (const auto &[label, source] : cachedQueries) {
        for (const bool cached : {true, false}) {
            const QString name = u"queryCache 10000 notes %1, one note edited, %2"_s.arg(
                    label, cached ? u"QueryCache"_s : u"runQuery"_s);
            if (!wanted(name))
                continue;
            VaultIndex &idx = fx.index(10000);
            const QString path = fx.files(10000).first().path;
            const QString original = idx.content(path);
            const QString edited = original + u"\n- [ ] nowe zadanie #praca 📅 2026-10-20\n"_s;
            const Query query = std::get<Query>(parseQuery(source));
            QueryCache cache;
            (void)cache.run(query, idx, today);
            int flip = 0;
            qsizetype sink = 0;
            const double ns = measure([&] {
                idx.update(path, (flip++ & 1) ? original : edited);
                sink += cached ? cache.run(query, idx, today).total : runQuery(query, idx, today).total;
            });
            idx.update(path, original);
            idx.flushSearch();
            QCoreApplication::processEvents();
            row(name, ns);
        }
    }

    for (const QString &what : {u"backlinks popular"_s, u"backlinks journal"_s, u"linksTo popular"_s,
                                u"unlinked popular"_s, u"outgoing 20 KB page"_s, u"resolveLink"_s}) {
        const QString name = u"links 10000 notes %1"_s.arg(what);
        if (!wanted(name))
            continue;
        VaultIndex &idx = fx.index(10000);
        const auto &files = fx.files(10000);
        const QString journal = files.first().path;
        const QString big = largest(files, false);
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
    for (int mentions : {1000, 5000, 20000}) {
        const QString name = u"unlinkedLongLine %1 partial mentions on one line"_s.arg(mentions);
        if (!wanted(name))
            continue;
        VaultIndex idx;
        idx.update(u"Strona 1.md"_s, u"# Strona 1\n"_s);
        QString line;
        for (int i = 0; i < mentions; ++i)
            line += u"Strona 1%1 "_s.arg(i % 10);
        idx.update(u"Długa notatka.md"_s, line + u"i na końcu Strona 1.\n"_s);
        row(name, measure([&] {
                if (idx.unlinkedReferences(u"Strona 1.md"_s).size() != 1)
                    qFatal("unlinked");
            }));
    }

    for (int n : {1250, 5000}) {
        for (const QString &what : {u"folder rename"_s, u"folder move"_s, u"page rename"_s}) {
            const QString name = u"planRelocation %1 notes %2"_s.arg(n).arg(what);
            if (!wanted(name))
                continue;
            auto &[files, idx] = fx.reloc(n);
            QList<FileMove> moves;
            if (what == u"folder rename")
                moves = movesOf(files, u"Projekty"_s, u"Archiwum"_s);
            else if (what == u"folder move")
                moves = movesOf(files, u"Projekty"_s, u"Archiwum/Projekty"_s);
            else
                moves = {{u"Projekty/Folder 1/Strona 1.md"_s, u"Projekty/Folder 1/Strona pierwsza.md"_s}};
            RelocationPlan plan;
            row(name, measure([&] { plan = idx->planRelocation(moves); }));
            std::fprintf(stderr, "[bench] planRelocation %d notes %s: %lld moves, %lld notes rewritten, %d links, "
                                 "%d tags, %d queries\n",
                         n, qPrintable(what), qlonglong(plan.moves().size()), qlonglong(plan.files().size()),
                         plan.links(), plan.tags(), plan.queries());
        }
        for (const QString &what : {u"folder move prepare"_s, u"folder move longest step"_s, u"folder move turns"_s,
                                    u"folder rename prepare"_s, u"folder rename longest step"_s}) {
            const QString name = u"relocationSteps %1 notes %2"_s.arg(n).arg(what);
            if (!wanted(name))
                continue;
            auto &[files, idx] = fx.reloc(n);
            const QList<FileMove> moves = what.contains(u"rename"_s)
                                                  ? movesOf(files, u"Projekty"_s, u"Archiwum"_s)
                                                  : movesOf(files, u"Projekty"_s, u"Archiwum/Projekty"_s);
            if (what.endsWith(u"prepare"_s)) {
                row(name, measure([&] {
                        RelocationPlanner planner(*idx, moves);
                        if (planner.done())
                            qFatal("done");
                    }));
                continue;
            }
            std::vector<double> results;
            for (int run = 0; run < 7; ++run) {
                RelocationPlanner planner(*idx, moves);
                qint64 longest = 0;
                int turns = 0;
                bool done = false;
                while (!done) {
                    QElapsedTimer t;
                    t.start();
                    done = planner.step(8);
                    longest = std::max(longest, t.nsecsElapsed());
                    ++turns;
                }
                if (planner.plan().files().isEmpty())
                    qFatal("empty plan");
                results.push_back(what.endsWith(u"turns"_s) ? double(turns) * 1000.0 : double(longest));
            }
            std::sort(results.begin(), results.end());
            row(name, results[3]);
        }
        for (const QString &what : {u"warm"_s, u"after a save"_s, u"save"_s}) {
            const QString name = u"tagPageOpen %1 notes %2"_s.arg(n).arg(what);
            if (!wanted(name))
                continue;
            auto &[files, idx] = fx.reloc(n);
            const QString page = u"Projekty/Praca.md"_s;
            const QString journal = files.first().path;
            const QString original = idx->content(journal);
            const QString edited = original + u"- nowy wpis #praca\n"_s;
            int flip = 0;
            row(name, measure([&] {
                    if (what != u"warm")
                        idx->update(journal, (flip++ & 1) ? original : edited);
                    if (what != u"save") {
                        qsizetype k = idx->tags().size() + idx->tagsNaming(page).size();
                        k += idx->tagReferences(page).size();
                        k += idx->backlinks(page).size();
                        (void)k;
                    }
                }));
            idx->update(journal, original);
            QCoreApplication::processEvents();
        }
        const std::pair<QString, QString> tagPrefixes[] = {
                {u"'pra'"_s, u"pra"_s}, {u"empty"_s, QString()}, {u"'stro'"_s, u"stro"_s}, {u"'kuch'"_s, u"kuch"_s}};
        for (const auto &[label, prefix] : tagPrefixes) {
            const QString name = u"suggestTags %1 notes %2"_s.arg(n).arg(label);
            if (!wanted(name))
                continue;
            auto &[files, idx] = fx.reloc(n);
            row(name, measure([&] { (void)idx->suggestTags(prefix, 20); }));
        }
    }

    for (const QString &what :
         {u"tasks"_s, u"tags"_s, u"reminders"_s, u"journals"_s, u"missingPages"_s, u"paths"_s, u"graph"_s}) {
        const QString name = u"lists 10000 notes %1"_s.arg(what);
        if (!wanted(name))
            continue;
        VaultIndex &idx = fx.index(10000);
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
