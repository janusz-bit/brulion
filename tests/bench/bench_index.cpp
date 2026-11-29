// Benchmarks of the index module on synthetic vaults (bench::makeVault: 1/3 journals, the rest
// document pages; mean ≈ 2 KB per note) of 1k / 10k / 50k notes (small profile: 1k / 10k):
// full build (in memory, and the app's open path from disk: scan + read + index; the loader's
// merge of prepared notes alone, mergePrepared), the first search (builds the full-text index),
// memory, incremental updates after one file change,
// full-text search (exact, prefix, diacritics, fuzzy, many results), page/block suggestions,
// the query language, backlinks / unlinked references and the vault-wide lists; moving and
// renaming (planRelocation, the move dialog's and the drag's notebook::relocationImpact), tags as
// pages on page open and the `#` completion (relocationVault(): 1250 / 5000 / 20000 notes); a save's
// round trip as the app's GUI thread runs it (saveRoundTrip: 1000 / 3000 / 10000 notes on disk).
#include "benchdata.h"

#include "index/index.h"
#include "index/querycache.h"
#include "markdown/markdown.h"
#include "notebook/pages.h"
#include "vault/vault.h"

#include <QFileInfo>
#include <QRegularExpression>
#include <QSet>
#include <QTemporaryDir>
#include <QTest>
#include <QThreadPool>

// The index loader (L1) and the index cache (L2) — the same bench sources build on trees without
// them (bench.sh compare needs equal sources): their rows are skipped there.
#if __has_include("notebook/indexloader.h")
#include "notebook/indexloader.h"
#define BENCH_HAS_LOADER 1
#endif
#if __has_include("index/indexcache.h")
#include "index/indexcache.h"
#include "notebook/indexcachekeeper.h"
#define BENCH_HAS_CACHE 1
#endif

#include <algorithm>
#include <limits>
#include <map>
#include <memory>
#include <numeric>
#include <vector>

using namespace brulion;
using namespace Qt::StringLiterals;

namespace {

struct Fixture {
    QList<bench::VaultFile> files;
    std::unique_ptr<VaultIndex> index; ///< built and search-flushed
};

/// saveRoundTrip(): bench::makeVault(notes) and a 5 KB note on disk, opened with a device state
/// folder (History), indexed from the disk, Vault::changed handled as Workspace::onVaultChanged.
struct SaveFixture {
    std::unique_ptr<QTemporaryDir> root, state;
    std::unique_ptr<Vault> vault;
    std::unique_ptr<VaultIndex> index;
    QString path, a, b; ///< the saved note and its two texts (b: one more word typed)
    int handled = 0;    ///< changes handled
};

/// The note the most links point to (pageTarget() favours pages 0–9).
const QString kPopular = u"Strony/Folder 1/Strona 1.md"_s;

/// The moved page "Strona n" of relocationVault(): pages with n % 20 < 3 are in "Projekty".
bool inProjekty(int n)
{
    return n % 20 < 3;
}

/// bench::makeVault(notes) for moving, renaming and tags as pages: a tenth of the notes in the
/// folder "Projekty" (the pages "Strona n" with n % 20 < 3, in their "Folder F" subfolders —
/// 500 of 5000 notes), the pages tags name ("Projekty/Praca.md" for #praca, "Dom.md",
/// "Projekt/Kuchnia.md" for #projekt/kuchnia), in every tenth note a block with a path-qualified
/// link and a bracketed tag naming a page in "Projekty" (rewritten when the folder is renamed),
/// and in every 200th note a ```query block naming the folder, a page in it and tags. The
/// additions draw nothing from an Rng: the same vault on every machine.
QList<bench::VaultFile> relocationVault(int notes)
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
            const int n = 20 * int((i * 7) % steps) + int(i % 3); // a page in "Projekty"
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

/// The moves of `from` (a folder of `files`, or one file) to `to`.
QList<FileMove> movesOf(const QList<bench::VaultFile> &files, const QString &from, const QString &to)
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

} // namespace

class BenchIndex : public QObject {
    Q_OBJECT

    std::map<int, std::unique_ptr<Fixture>> m_fixtures;
    std::map<int, std::unique_ptr<QTemporaryDir>> m_disk;
    std::map<int, std::unique_ptr<QTemporaryDir>> m_cacheDirs; ///< cacheFile(notes), removed at exit
    std::map<int, std::unique_ptr<Fixture>> m_relocation;      ///< relocationVault(), no search index
    std::unique_ptr<QTemporaryDir> m_moveDir;                  ///< relocationVault(5000) on disk
    std::unique_ptr<Vault> m_moveVault;
    std::map<int, std::unique_ptr<SaveFixture>> m_save; ///< one size at a time

    /// saveRoundTrip()'s notebook of `notes` notes (made once per process; the other sizes' are
    /// dropped first: three on-disk vaults with their indexes would not fit the Pi).
    SaveFixture &saveFixture(int notes)
    {
        for (auto it = m_save.begin(); it != m_save.end();)
            it = it->first == notes ? std::next(it) : m_save.erase(it);
        auto &f = m_save[notes];
        if (f)
            return *f;
        f = std::make_unique<SaveFixture>();
        bench::Rng r{5};
        f->path = u"Bench/Zapis.md"_s;
        f->a = bench::documentNote(r, 4242, 500, 5 * 1024);
        f->b = f->a + u"\n- nowe słowo zażółć\n"_s;
        bench::reportInput(u"saveRoundTrip note"_s, f->a);
        QList<bench::VaultFile> all = files(notes);
        all.append({f->path, f->a});
        f->root = bench::makeTempDir();
        f->state = bench::makeTempDir();
        if (!bench::writeVault(f->root->path(), all))
            qFatal("cannot write the benchmark vault");
        f->vault = std::make_unique<Vault>(f->root->path(), f->state->path());
        if (!f->vault->open())
            qFatal("cannot open the benchmark vault");
        f->index = std::make_unique<VaultIndex>(f->vault->config());
        {
            VaultIndex::Batch batch(*f->index);
            for (const FileStat &file : f->vault->markdownFiles()) {
                bool ok = false;
                const QString content = f->vault->readText(file.path, &ok);
                if (ok)
                    f->index->update(file.path, content);
            }
        }
        f->index->flushSearch(); // the app's state once its full-text index has caught up
        // Workspace::onVaultChanged: every changed note read back and indexed in one batch.
        SaveFixture *fx = f.get();
        QObject::connect(fx->vault.get(), &Vault::changed, fx->index.get(), [fx](const QList<VaultChange> &changes) {
            VaultIndex::Batch batch(*fx->index);
            for (const VaultChange &c : changes) {
                ++fx->handled;
                switch (c.type) {
                case ChangeType::Created:
                case ChangeType::Modified: {
                    bool ok = false;
                    const QString content = fx->vault->readText(c.path, &ok);
                    if (ok)
                        fx->index->update(c.path, content);
                    break;
                }
                case ChangeType::Deleted: fx->index->remove(c.path); break;
                case ChangeType::Renamed: fx->index->rename(c.oldPath, c.path, fx->vault->readText(c.path)); break;
                }
            }
        });
        return *f;
    }

    /// The index of relocationVault(notes) (once per process; the full-text index not built).
    Fixture &relocation(int notes)
    {
        auto &f = m_relocation[notes];
        if (!f) {
            f = std::make_unique<Fixture>();
            f->files = relocationVault(notes);
            bench::reportInput(u"relocationVault %1 notes"_s.arg(notes), f->files);
            f->index = std::make_unique<VaultIndex>();
            VaultIndex::Batch batch(*f->index);
            for (const bench::VaultFile &file : std::as_const(f->files))
                f->index->update(file.path, file.content);
        }
        return *f;
    }

    const QList<bench::VaultFile> &files(int notes)
    {
        auto &f = m_fixtures[notes];
        if (!f) {
            f = std::make_unique<Fixture>();
            f->files = bench::makeVault(notes);
        }
        return f->files;
    }

    VaultIndex &index(int notes)
    {
        files(notes);
        auto &f = m_fixtures[notes];
        if (!f->index) {
            f->index = std::make_unique<VaultIndex>();
            VaultIndex::Batch batch(*f->index);
            for (const bench::VaultFile &file : std::as_const(f->files))
                f->index->update(file.path, file.content);
        }
        f->index->flushSearch();
        return *f->index;
    }

    /// The vault of `notes` notes written to a temporary folder (once per process).
    QString diskVault(int notes)
    {
        auto &d = m_disk[notes];
        if (!d) {
            d = bench::makeTempDir();
            if (!bench::writeVault(d->path(), files(notes)))
                qFatal("cannot write the benchmark vault");
        }
        return d->path();
    }

#ifdef BENCH_HAS_CACHE
    /// The index cache of diskVault(notes) (written once per process, not timed), in a temporary
    /// folder of its own: outside the vault (not one of its files) and removed at exit.
    QString cacheFile(int notes)
    {
        auto &dir = m_cacheDirs[notes];
        if (!dir)
            dir = bench::makeTempDir();
        const QString path = dir->filePath(u"index-cache.bin"_s);
        if (!QFileInfo::exists(path)) {
            Vault vault(diskVault(notes), QString());
            if (!vault.open())
                qFatal("cannot open the benchmark vault");
            VaultIndex idx(vault.config());
            notebook::IndexLoader loader(vault, idx, {}, {});
            loader.start(vault.files());
            loader.finish();
            idx.flushSearch();
            notebook::IndexCacheKeeper::Policy policy;
            policy.minNotes = 0;
            notebook::IndexCacheKeeper keeper(vault, idx, {}, path, policy);
            if (!keeper.saveNow())
                qFatal("cannot write the index cache");
            qInfo("[bench] index cache %d notes: %lld bytes (vault %lld bytes)", notes,
                  qlonglong(QFileInfo(path).size()), qlonglong(bench::totalBytes(files(notes))));
        }
        return path;
    }
#endif

    static void addSizeRows(std::initializer_list<int> full, std::initializer_list<int> small)
    {
        QTest::addColumn<int>("notes");
        for (int n : bench::sizes(full, small))
            QTest::newRow(qPrintable(u"%1 notes"_s.arg(n))) << n;
    }

private Q_SLOTS:
    void initTestCase()
    {
        // In-line sizes of the parsed model.
        qInfo("[bench] sizeof: ParsedNote %zu, Block %zu, Task %zu, Reminder %zu, Link %zu, DateSpec %zu, QString %zu",
              sizeof(ParsedNote), sizeof(Block), sizeof(Task), sizeof(Reminder), sizeof(Link), sizeof(DateSpec),
              sizeof(QString));
    }

    void cleanupTestCase()
    {
        // Report the generated vault sizes (for the README tables).
        for (const auto &[notes, f] : m_fixtures)
            qInfo("[bench] vault %d notes: %lld bytes, sha256 %s", notes, qlonglong(bench::totalBytes(f->files)),
                  bench::digest(f->files).constData());
        m_moveVault.reset();
        m_moveDir.reset();
    }

    // ---- building ---------------------------------------------------------------------------

    void buildInMemory_data() { addSizeRows({1000, 10000, 50000}, {1000, 10000}); }
    void buildInMemory()
    {
        QFETCH(int, notes);
        const QList<bench::VaultFile> &all = files(notes);
        auto idx = std::make_unique<VaultIndex>();
        bench::timeOnce([] {},
                        [&] {
                            VaultIndex::Batch batch(*idx);
                            for (const bench::VaultFile &f : all)
                                idx->update(f.path, f.content);
                        });
        QCOMPARE(idx->paths().size(), qsizetype(notes));
    }

    // The first search after opening a vault: builds every full-text document.
    void firstSearch_data() { addSizeRows({1000, 10000, 50000}, {1000, 10000}); }
    void firstSearch()
    {
        QFETCH(int, notes);
        const QList<bench::VaultFile> &all = files(notes);
        VaultIndex idx;
        bench::timeOnce(
                [&] {
                    VaultIndex::Batch batch(idx);
                    for (const bench::VaultFile &f : all)
                        idx.update(f.path, f.content);
                },
                [&] { idx.flushSearch(); });
        QCOMPARE(idx.pendingSearchDocuments(), 0);
    }

    // Heap memory held by an index (contents are shared with the generated list, so this is the
    // parsed model + lookup maps + full-text index; the app also keeps every note's content —
    // about 2 bytes per character of the vault). glibc malloc statistics, not RSS.
    // "ParsedNote only": the same notes parsed with markdown::parseNote() and kept in a list
    // (no index maps, no search) — how much of the index is the parsed model itself.
    void memory_data()
    {
        QTest::addColumn<int>("notes");
        QTest::addColumn<int>("what");
        for (int n : bench::sizes({10000, 50000}, {10000})) {
            QTest::newRow(qPrintable(u"%1 notes ParsedNote only"_s.arg(n))) << n << 0;
            QTest::newRow(qPrintable(u"%1 notes parsed"_s.arg(n))) << n << 1;
            QTest::newRow(qPrintable(u"%1 notes + search index"_s.arg(n))) << n << 2;
        }
        // From the disk with the loader (vault, texts, index and full-text index): parsed, and
        // taken from the index cache — the same heap within a few percent.
        QTest::newRow("10000 notes loaded from disk") << 10000 << 3;
        QTest::newRow("10000 notes loaded from the index cache") << 10000 << 4;
    }
    void memory()
    {
        QFETCH(int, notes);
        QFETCH(int, what);
        const QList<bench::VaultFile> &all = files(notes);
        if (bench::heapBytes() < 0)
            QSKIP("no malloc statistics on this platform");
        if (what >= 3) {
#ifdef BENCH_HAS_CACHE
            const QString root = diskVault(notes);
            const QString cache = what == 4 ? cacheFile(notes) : QString();
            const qint64 start = bench::heapBytes();
            {
                Vault vault(root, QString());
                QVERIFY(vault.open());
                VaultIndex idx(vault.config());
                notebook::IndexLoader::Options options;
                options.cachePath = cache;
                notebook::IndexLoader loader(vault, idx, {}, options);
                loader.start(vault.files());
                loader.finish();
                idx.flushSearch();
                QCOMPARE(loader.stats().fromCache, what == 4 ? qsizetype(notes) : 0);
                QTest::setBenchmarkResult(qreal(bench::heapBytes() - start), QTest::BytesAllocated);
            }
            return;
#else
            QSKIP("no index cache in this tree");
#endif
        }
        const qint64 before = bench::heapBytes();
        if (what == 0) {
            const VaultConfig config;
            QList<ParsedNote> parsed;
            parsed.reserve(all.size());
            qsizetype blocks = 0;
            for (const bench::VaultFile &f : all) {
                parsed.append(markdown::parseNote(f.path, f.content, config));
                blocks += parsed.last().blocks.size();
            }
            const qint64 bytes = bench::heapBytes() - before;
            qInfo("[bench] %d notes: %lld blocks, %lld bytes of ParsedNote heap (%lld per note, %lld per block)", notes,
                  qlonglong(blocks), qlonglong(bytes), qlonglong(bytes / notes),
                  qlonglong(bytes / qMax<qsizetype>(1, blocks)));
            // What the model holds (docs/PERFORMANCE.md "Wave 5", L8): the same on every tree.
            qsizetype tasks = 0, withProperties = 0, withId = 0, links = 0, refs = 0, rawChars = 0, textChars = 0;
            QSet<QString> tags;
            for (const ParsedNote &n : std::as_const(parsed)) {
                for (const Block &b : n.blocks) {
                    tasks += b.task ? 1 : 0;
                    withProperties += b.properties.isEmpty() ? 0 : 1;
                    withId += b.id.isEmpty() ? 0 : 1;
                    rawChars += QStringView(b.raw).size();
                    textChars += b.text.size();
                }
                for (const Link &l : n.links) {
                    ++links;
                    refs += l.kind == LinkKind::BlockRef || l.kind == LinkKind::BlockEmbed ? 1 : 0;
                }
                for (const QString &t : n.tags)
                    tags.insert(t);
            }
            qInfo("[bench] %d notes model: %lld blocks, %lld tasks, %lld with properties, %lld with an id, %lld links "
                  "(%lld block refs), %lld distinct tags, %lld raw + %lld text characters",
                  notes, qlonglong(blocks), qlonglong(tasks), qlonglong(withProperties), qlonglong(withId),
                  qlonglong(links), qlonglong(refs), qlonglong(tags.size()), qlonglong(rawChars), qlonglong(textChars));
            QTest::setBenchmarkResult(qreal(bytes), QTest::BytesAllocated);
            return;
        }
        {
            VaultIndex idx;
            {
                VaultIndex::Batch batch(idx);
                for (const bench::VaultFile &f : all)
                    idx.update(f.path, f.content);
            }
            if (what == 2)
                idx.flushSearch();
            QTest::setBenchmarkResult(qreal(bench::heapBytes() - before), QTest::BytesAllocated);
        }
    }

    // The app's open path: Vault::open() (scan), readText() of every note, VaultIndex::update();
    // and with the index loader (notebook::IndexLoader, L1): reading, parsing and the full-text
    // index on worker threads (QThreadPool, 1 or 4 parse workers + 1 for the search), merged on
    // this thread — "loader inline" is the single-threaded loader (WebAssembly). Timed until
    // finish() returns: every note merged and the full-text index adopted.
    void openFromDisk_data()
    {
        QTest::addColumn<int>("notes");
        QTest::addColumn<int>("phase");
        const int workers = bench::smallProfile() ? 3 : 4;
        for (int n : bench::sizes({1000, 10000, 50000}, {1000, 10000})) {
            QTest::newRow(qPrintable(u"%1 notes scan"_s.arg(n))) << n << 0;
            QTest::newRow(qPrintable(u"%1 notes scan+read"_s.arg(n))) << n << 1;
            QTest::newRow(qPrintable(u"%1 notes scan+read+index"_s.arg(n))) << n << 2;
            QTest::newRow(qPrintable(u"%1 notes loader inline"_s.arg(n))) << n << 3;
            QTest::newRow(qPrintable(u"%1 notes loader 1 worker"_s.arg(n))) << n << 4;
            QTest::newRow(qPrintable(u"%1 notes loader %2 workers"_s.arg(n).arg(workers))) << n << 4 + workers;
            QTest::newRow(qPrintable(u"%1 notes loader warm cache inline"_s.arg(n))) << n << 20;
            QTest::newRow(qPrintable(u"%1 notes loader warm cache %2 workers"_s.arg(n).arg(workers)))
                    << n << 20 + workers;
        }
    }
    void openFromDisk()
    {
        QFETCH(int, notes);
        QFETCH(int, phase);
        const QString root = diskVault(notes);
        if (phase >= 3) {
#ifdef BENCH_HAS_LOADER
            const bool warm = phase >= 20;
#ifdef BENCH_HAS_CACHE
            const QString cache = warm ? cacheFile(notes) : QString();
#else
            const QString cache;
            if (warm)
                QSKIP("no index cache in this tree");
#endif
            const int threads = warm ? phase - 20 : (phase == 3 ? 0 : (phase == 4 ? 1 : phase - 4)); // N workers
            QThreadPool pool;
            pool.setMaxThreadCount(threads + 1);
            notebook::WorkerPool workers;
            if (threads > 0)
                workers = {threads, [&pool](std::function<void()> job) { pool.start(std::move(job)); }};
            QElapsedTimer t;
            t.start();
            Vault vault(root, QString());
            QVERIFY(vault.open());
            VaultIndex idx;
            notebook::IndexLoader::Options options;
            options.firstFolder = vault.config().journalsFolder;
            options.cachePath = cache;
            notebook::IndexLoader loader(vault, idx, workers, options);
            loader.start(vault.files());
            loader.finish();
            bench::reportMs(t);
            QCOMPARE(idx.paths().size(), qsizetype(notes));
            QCOMPARE(loader.stats().fromCache, warm ? qsizetype(notes) : 0);
            QCOMPARE(idx.pendingSearchDocuments(), threads > 0 || warm ? 0 : notes);
            return;
#else
            QSKIP("no index loader in this tree");
#endif
        }
        QElapsedTimer t;
        t.start();
        Vault vault(root, QString());
        QVERIFY(vault.open());
        qsizetype count = 0;
        if (phase >= 1) {
            VaultIndex idx;
            VaultIndex::Batch batch(idx);
            for (const FileStat &f : vault.markdownFiles()) {
                bool ok = false;
                const QString content = vault.readText(f.path, &ok);
                if (phase >= 2 && ok)
                    idx.update(f.path, content);
                count += ok;
            }
            bench::reportMs(t); // before the index is destroyed
        } else {
            count = vault.markdownFiles().size();
            bench::reportMs(t);
        }
        QCOMPARE(count, qsizetype(notes));
    }

    // VaultIndex::prepare() of every note on one thread (what the loader's workers share out):
    // the loader's parallel efficiency is prepare / (loader N workers x N).
    void prepare_data() { addSizeRows({1000, 10000}, {1000, 10000}); }
    void prepare()
    {
        QFETCH(int, notes);
#ifdef BENCH_HAS_LOADER
        const QList<bench::VaultFile> &all = files(notes);
        const VaultConfig config;
        std::vector<PreparedNote> prepared; // move-only
        prepared.reserve(size_t(all.size()));
        bench::timeOnce([]{}, [&] {
            for (const bench::VaultFile &f : all)
                prepared.push_back(VaultIndex::prepare(f.path, f.content, config));
        });
        QCOMPARE(qsizetype(prepared.size()), qsizetype(notes));
#else
        Q_UNUSED(notes);
        QSKIP("no VaultIndex::prepare() in this tree");
#endif
    }

    // The owner's part of a load (L1b): every note prepared beforehand (not timed), then merged
    // with updatePrepared() in the loader's order — the journals newest first, then the rest by
    // path, recency by path (reserveSequence()) — in one batch: what the GUI thread does with the
    // workers' results, without the vault's bookkeeping of the reads.
    void mergePrepared_data() { addSizeRows({1000, 10000}, {1000, 10000}); }
    void mergePrepared()
    {
        QFETCH(int, notes);
#ifdef BENCH_HAS_LOADER
        const QList<bench::VaultFile> &all = files(notes);
        const VaultConfig config;
        std::vector<PreparedNote> prepared; // move-only
        QList<qsizetype> order;             // merge order: indices into `all`
        QHash<qsizetype, quint64> rank;     // position in path order
        std::unique_ptr<VaultIndex> idx;
        bench::timeOnce(
                [&] {
                    QList<qsizetype> byPath(all.size());
                    std::iota(byPath.begin(), byPath.end(), qsizetype(0));
                    std::ranges::sort(byPath, {}, [&](qsizetype i) { return all[i].path; });
                    QList<qsizetype> journals;
                    for (qsizetype r = 0; r < byPath.size(); ++r) {
                        rank.insert(byPath[r], quint64(r));
                        (all[byPath[r]].path.startsWith(config.journalsFolder + u'/') ? journals : order)
                                .append(byPath[r]);
                    }
                    std::ranges::reverse(journals);
                    order = journals + order;
                    prepared.reserve(size_t(all.size()));
                    for (const bench::VaultFile &f : all)
                        prepared.push_back(VaultIndex::prepare(f.path, f.content, config));
                    idx = std::make_unique<VaultIndex>(config);
                },
                [&] {
                    // (As the loader: the links resolved once, at the batch's end.)
                    VaultIndex::Batch batch(*idx, VaultIndex::Links::AtEnd);
                    const quint64 base = idx->reserveSequence(all.size());
                    for (const qsizetype i : std::as_const(order))
                        idx->updatePrepared(std::move(prepared[size_t(i)]), base + rank.value(i));
                });
        QCOMPARE(idx->paths().size(), qsizetype(notes));
#else
        Q_UNUSED(notes);
        QSKIP("no VaultIndex::updatePrepared() in this tree");
#endif
    }

    // The index cache: encoding a whole index with its full-text index (the keeper's work: on a
    // pool thread since the snapshot, in slices on the GUI thread before), the snapshot (the GUI
    // thread's part of it now), and decoding every note and the full-text index on one thread
    // (what a warm load shares out to the workers).
    void cacheEncode_data() { addSizeRows({1000, 10000, 50000}, {1000, 10000}); }
    void cacheEncode()
    {
        QFETCH(int, notes);
#ifdef BENCH_HAS_CACHE
        VaultIndex &idx = index(notes);
        const auto identity = indexcache::Identity::current(idx.config(), u"bench"_s);
        const auto stat = [](const VaultPath &p) -> std::optional<FileStat> { return FileStat{p, false, 1, 1}; };
        QByteArray out;
        bench::timeOnce([]{}, [&] { out = indexcache::encode(idx, identity, stat); });
        QVERIFY(out.size() > notes * 100);
        qInfo("[bench] index cache %d notes: %lld bytes", notes, qlonglong(out.size()));
#else
        Q_UNUSED(notes);
        QSKIP("no index cache in this tree");
#endif
    }

    void cacheSnapshot_data() { addSizeRows({1000, 10000, 50000}, {1000, 10000}); }
    void cacheSnapshot()
    {
        QFETCH(int, notes);
#if defined(BENCH_HAS_CACHE) && defined(BRULION_INDEX_CACHE_SNAPSHOT)
        VaultIndex &idx = index(notes);
        const auto identity = indexcache::Identity::current(idx.config(), u"bench"_s);
        const auto stat = [](const VaultPath &p) -> std::optional<FileStat> { return FileStat{p, false, 1, 1}; };
        std::shared_ptr<const indexcache::Snapshot> snapshot;
        bench::timeOnce([&] { snapshot.reset(); }, [&] { snapshot = indexcache::Snapshot::take(idx, identity, stat); });
        QCOMPARE(snapshot->noteCount(), qsizetype(notes));
        QVERIFY(snapshot->hasSearch());
#else
        Q_UNUSED(notes);
        QSKIP("no index cache snapshot in this tree");
#endif
    }

    void cacheDecode_data() { addSizeRows({1000, 10000, 50000}, {1000, 10000}); }
    void cacheDecode()
    {
        QFETCH(int, notes);
#ifdef BENCH_HAS_CACHE
        VaultIndex &idx = index(notes);
        const auto identity = indexcache::Identity::current(idx.config(), u"bench"_s);
        QHash<VaultPath, qint64> sizes;
        for (const bench::VaultFile &f : files(notes))
            sizes.insert(f.path, f.content.toUtf8().size());
        const QByteArray bytes = indexcache::encode(idx, identity, [&](const VaultPath &p) -> std::optional<FileStat> {
            return FileStat{p, false, sizes.value(p), 1};
        });
        qsizetype decoded = 0;
        bench::timeOnce([]{}, [&] {
            const auto reader = indexcache::Reader::open(bytes, identity);
            for (const bench::VaultFile &f : files(notes)) {
                if (const indexcache::Record *r = reader->find(f.path))
                    decoded += reader->decodeNote(*r, f.path, f.content, idx.config()) ? 1 : 0;
            }
            indexcache::Reader::SearchDecoder search = reader->searchDecoder();
            search.step(std::numeric_limits<int>::max());
            QVERIFY(!search.failed());
        });
        QCOMPARE(decoded, qsizetype(notes));
#else
        Q_UNUSED(notes);
        QSKIP("no index cache in this tree");
#endif
    }

    // ---- incremental updates ------------------------------------------------------------------

    void incrementalUpdate_data()
    {
        QTest::addColumn<int>("notes");
        QTest::addColumn<QString>("change");
        QTest::addColumn<bool>("flush");
        for (int n : bench::sizes({10000, 50000}, {10000})) {
            for (const QString &c :
                 {u"append to journal"_s, u"edit popular page"_s, u"edit 20 KB page"_s, u"rename popular page"_s}) {
                QTest::newRow(qPrintable(u"%1 notes %2"_s.arg(n).arg(c))) << n << c << false;
                QTest::newRow(qPrintable(u"%1 notes %2 + search"_s.arg(n).arg(c))) << n << c << true;
            }
        }
    }
    void incrementalUpdate()
    {
        QFETCH(int, notes);
        QFETCH(QString, change);
        QFETCH(bool, flush);
        VaultIndex &idx = index(notes);
        const QList<bench::VaultFile> &all = files(notes);
        // Targets: the first journal, the popular page, the largest page.
        QString path = all.first().path;
        if (change.contains(u"popular"_s))
            path = kPopular;
        if (change.contains(u"20 KB"_s)) {
            qsizetype best = 0;
            for (const bench::VaultFile &f : all) {
                if (!f.path.startsWith(u"journals/"_s) && f.content.size() > best) {
                    best = f.content.size();
                    path = f.path;
                }
            }
        }
        const QString original = idx.content(path);
        QVERIFY(!original.isNull());
        const QString edited = original + u"\n- nowy wpis o [[Strona 3]] #praca ⏰ 2026-10-20 09:00\n"_s;
        const QString renamed = u"Strony/Folder 1/Strona pierwsza.md"_s;
        int flip = 0;
        QBENCHMARK {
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
        }
        // Leave the fixture as it was.
        if (change.startsWith(u"rename"_s)) {
            if (idx.contains(renamed))
                idx.rename(renamed, path, original);
        } else {
            idx.update(path, original);
        }
        QVERIFY(idx.contains(path));
    }

    // One large note (re)indexed for search in a vault of 1000 notes: what saving it costs once
    // the background search update runs (search documents are folded with text::foldKey()).
    void searchLargeNote_data()
    {
        QTest::addColumn<int>("kb");
        for (int kb : bench::sizes({50, 200, 1000}, {50, 200}))
            QTest::newRow(qPrintable(u"%1 KB note"_s.arg(kb))) << kb;
    }
    void searchLargeNote()
    {
        QFETCH(int, kb);
        VaultIndex &idx = index(1000);
        bench::Rng r{quint64(kb)};
        const QString big = bench::documentNote(r, 99999, 500, qsizetype(kb) * 1024);
        bench::reportInput(u"searchLargeNote %1 KB"_s.arg(kb), big);
        const QString path = u"Strony/Duża notatka.md"_s;
        int flip = 0;
        QBENCHMARK {
            idx.update(path, (flip++ & 1) ? big : big + u"\nkoniec\n"_s);
            idx.flushSearch();
        }
        idx.remove(path);
    }

    // The owner's thread's part of that update with a search worker (VaultIndex::
    // setSearchWorker()): set() of the document prepared on the worker (old postings out, new in).
    void searchApplyLargeNote_data()
    {
        QTest::addColumn<int>("kb");
        for (int kb : bench::sizes({50, 200, 1000}, {50, 200}))
            QTest::newRow(qPrintable(u"%1 KB note"_s.arg(kb))) << kb;
    }
    void searchApplyLargeNote()
    {
        QFETCH(int, kb);
        VaultIndex &idx = index(1000);
        SearchIndex search;
        for (const VaultPath &p : idx.paths())
            search.set(p, p, {}, idx.content(p));
        bench::Rng r{quint64(kb)};
        const QString big = bench::documentNote(r, 99999, 500, qsizetype(kb) * 1024);
        const QString path = u"Strony/Duża notatka.md"_s;
        const SearchIndex::Document a = SearchIndex::prepare(path, {}, big);
        const QString edited = big + u"\nkoniec\n"_s;
        const SearchIndex::Document b = SearchIndex::prepare(path, {}, edited);
        search.set(path, a);
        int flip = 0;
        QBENCHMARK {
            search.set(path, (flip++ & 1) ? a : b);
        }
    }

    // ---- search and suggestions -------------------------------------------------------------

    void search_data()
    {
        QTest::addColumn<int>("notes");
        QTest::addColumn<QString>("query");
        for (int n : bench::sizes({10000, 50000}, {10000})) {
            const QList<std::pair<QString, QString>> queries = {
                    {u"exact"_s, u"spotkanie"_s},
                    {u"prefix"_s, u"spot"_s},
                    {u"folded"_s, u"zolw"_s},
                    {u"diacritics"_s, u"żółw"_s},
                    {u"fuzzy"_s, u"spotkanei"_s},
                    {u"two words"_s, u"budżet faktura"_s},
                    {u"common word"_s, u"się"_s},
                    {u"one letter"_s, u"s"_s},
                    {u"no hits"_s, u"xyzzyqwerty"_s},
                    {u"title"_s, u"Strona 1234"_s},
                    {u"five words"_s, u"kupić farbę do ogrodu jutro"_s},
            };
            for (const auto &[name, q] : queries)
                QTest::newRow(qPrintable(u"%1 notes %2"_s.arg(n).arg(name))) << n << q;
        }
    }
    void search()
    {
        QFETCH(int, notes);
        QFETCH(QString, query);
        const VaultIndex &idx = index(notes);
        QBENCHMARK {
            const QList<SearchHit> hits = idx.search(query);
            Q_UNUSED(hits);
        }
    }

    void suggestPages_data()
    {
        QTest::addColumn<int>("notes");
        QTest::addColumn<QString>("prefix");
        for (int n : bench::sizes({10000, 50000}, {10000})) {
            QTest::newRow(qPrintable(u"%1 notes 'stro'"_s.arg(n))) << n << u"stro"_s;
            QTest::newRow(qPrintable(u"%1 notes empty"_s.arg(n))) << n << QString();
            QTest::newRow(qPrintable(u"%1 notes 'Strona 12'"_s.arg(n))) << n << u"Strona 12"_s;
            QTest::newRow(qPrintable(u"%1 notes fuzzy 'sotrna'"_s.arg(n))) << n << u"sotrna"_s;
        }
    }
    void suggestPages()
    {
        QFETCH(int, notes);
        QFETCH(QString, prefix);
        const VaultIndex &idx = index(notes);
        QBENCHMARK {
            const auto s = idx.suggestPages(prefix, 20);
            Q_UNUSED(s);
        }
    }

    void suggestBlocks_data()
    {
        QTest::addColumn<int>("notes");
        QTest::addColumn<QString>("text");
        for (int n : bench::sizes({10000, 50000}, {10000})) {
            QTest::newRow(qPrintable(u"%1 notes 'kawa ogród'"_s.arg(n))) << n << u"kawa ogród"_s;
            QTest::newRow(qPrintable(u"%1 notes empty"_s.arg(n))) << n << QString();
        }
    }
    void suggestBlocks()
    {
        QFETCH(int, notes);
        QFETCH(QString, text);
        const VaultIndex &idx = index(notes);
        QBENCHMARK {
            const auto s = idx.suggestBlocks(text, 20);
            Q_UNUSED(s);
        }
    }

    // ---- query language -------------------------------------------------------------------------

    void query_data()
    {
        QTest::addColumn<int>("notes");
        QTest::addColumn<QString>("source");
        for (int n : bench::sizes({10000, 50000}, {10000})) {
            const QList<std::pair<QString, QString>> queries = {
                    {u"open due this week"_s, u"status:open due:<=+7d sort:due"_s},
                    {u"overdue"_s, u"status:open due:overdue sort:due limit:20"_s},
                    {u"tag praca"_s, u"tag:praca"_s},
                    {u"tag + -tag"_s, u"type:tasks tag:zakupy -tag:dom"_s},
                    {u"all tasks sorted"_s, u"type:tasks sort:due,-priority,page"_s},
                    {u"text group page"_s, u"type:blocks \"łódź\" group:page"_s},
                    {u"reminders week"_s, u"remind:this-week"_s},
                    {u"ref popular"_s, u"type:blocks ref:[[Strona 1]]"_s},
            };
            for (const auto &[name, q] : queries)
                QTest::newRow(qPrintable(u"%1 notes %2"_s.arg(n).arg(name))) << n << q;
        }
    }
    void query()
    {
        QFETCH(int, notes);
        QFETCH(QString, source);
        const VaultIndex &idx = index(notes);
        const QDate today = bench::fixedToday();
        QVERIFY2(std::holds_alternative<Query>(parseQuery(source)), qPrintable(source));
        QBENCHMARK {
            const auto parsed = parseQuery(source);
            const QueryResult r = runQuery(std::get<Query>(parsed), idx, today);
            Q_UNUSED(r);
        }
    }

    // A query asked again after a save (a ```query block of the open page, the Tasks view): one
    // note edited, then the query — with the QueryCache the app keeps (only the saved note is
    // evaluated again; L3) and with runQuery() alone.
    void queryCache_data()
    {
        QTest::addColumn<int>("notes");
        QTest::addColumn<QString>("source");
        QTest::addColumn<bool>("cached");
        for (int n : bench::sizes({10000}, {10000})) {
            const QList<std::pair<QString, QString>> queries = {
                    {u"tag praca"_s, u"tag:praca"_s},
                    {u"all tasks sorted"_s, u"type:tasks sort:due,-priority,page"_s},
            };
            for (const auto &[name, q] : queries) {
                for (const bool cached : {true, false}) {
                    QTest::newRow(qPrintable(u"%1 notes %2, one note edited, %3"_s.arg(n).arg(
                            name, cached ? u"QueryCache"_s : u"runQuery"_s)))
                            << n << q << cached;
                }
            }
        }
    }
    void queryCache()
    {
        QFETCH(int, notes);
        QFETCH(QString, source);
        QFETCH(bool, cached);
        VaultIndex &idx = index(notes);
        const QDate today = bench::fixedToday();
        const QString path = files(notes).first().path;
        const QString original = idx.content(path);
        QVERIFY(!original.isNull());
        const QString edited = original + u"\n- [ ] nowe zadanie #praca 📅 2026-10-20\n"_s;
        const auto parsed = parseQuery(source);
        QVERIFY2(std::holds_alternative<Query>(parsed), qPrintable(source));
        const Query query = std::get<Query>(parsed);
        QueryCache cache;
        QVERIFY(cache.run(query, idx, today).total >= 0);
        int flip = 0;
        qsizetype sink = 0;
        QBENCHMARK {
            idx.update(path, (flip++ & 1) ? original : edited);
            sink += cached ? cache.run(query, idx, today).total : runQuery(query, idx, today).total;
        }
        idx.update(path, original);
        QVERIFY(sink >= 0);
    }

    // ---- links ----------------------------------------------------------------------------------

    void links_data()
    {
        QTest::addColumn<int>("notes");
        QTest::addColumn<QString>("what");
        for (int n : bench::sizes({10000, 50000}, {10000})) {
            for (const QString &w : {u"backlinks popular"_s, u"backlinks journal"_s, u"linksTo popular"_s,
                                     u"unlinked popular"_s, u"outgoing 20 KB page"_s, u"resolveLink"_s})
                QTest::newRow(qPrintable(u"%1 notes %2"_s.arg(n).arg(w))) << n << w;
        }
    }
    void links()
    {
        QFETCH(int, notes);
        QFETCH(QString, what);
        const VaultIndex &idx = index(notes);
        const QString journal = files(notes).first().path;
        QString big = kPopular;
        qsizetype best = 0;
        for (const bench::VaultFile &f : files(notes)) {
            if (f.content.size() > best) {
                best = f.content.size();
                big = f.path;
            }
        }
        qsizetype sink = 0;
        QBENCHMARK {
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
        }
        QVERIFY(sink >= 0);
    }

    // unlinkedReferences() of "Strona 1" when another note has one long line with n mentions of
    // "Strona 1x" — prefixes of the title that are not whole words, so the matcher retries at the
    // next offset each time (QRegularExpression::match(line, offset) re-validates the line).
    void unlinkedLongLine_data()
    {
        QTest::addColumn<int>("mentions");
        for (int n : bench::sizes({1000, 5000, 20000}, {1000, 5000}))
            QTest::newRow(qPrintable(u"%1 partial mentions on one line"_s.arg(n))) << n;
    }
    void unlinkedLongLine()
    {
        QFETCH(int, mentions);
        VaultIndex idx;
        idx.update(u"Strona 1.md"_s, u"# Strona 1\n"_s);
        QString line;
        for (int i = 0; i < mentions; ++i)
            line += u"Strona 1%1 "_s.arg(i % 10);
        idx.update(u"Długa notatka.md"_s, line + u"i na końcu Strona 1.\n"_s);
        QBENCHMARK {
            const auto refs = idx.unlinkedReferences(u"Strona 1.md"_s);
            QCOMPARE(refs.size(), qsizetype(1));
        }
    }

    // ---- moving and renaming ---------------------------------------------------------------------

    // VaultIndex::planRelocation() of the folder "Projekty" of relocationVault() — a tenth of the
    // notes — renamed in place ("Archiwum": its path-qualified links, bracketed tags and query
    // filters are rewritten) or moved into another folder ("Archiwum/Projekty": every link
    // still resolves; the plan checks them all), and of the most linked page renamed.
    void planRelocation_data()
    {
        QTest::addColumn<int>("notes");
        QTest::addColumn<QString>("what");
        for (int n : bench::sizes({1250, 5000, 20000}, {1250, 5000})) {
            for (const QString &w : {u"folder rename"_s, u"folder move"_s, u"page rename"_s})
                QTest::newRow(qPrintable(u"%1 notes %2"_s.arg(n).arg(w))) << n << w;
        }
    }
    void planRelocation()
    {
        QFETCH(int, notes);
        QFETCH(QString, what);
        Fixture &f = relocation(notes);
        QList<FileMove> moves;
        if (what == u"folder rename")
            moves = movesOf(f.files, u"Projekty"_s, u"Archiwum"_s);
        else if (what == u"folder move")
            moves = movesOf(f.files, u"Projekty"_s, u"Archiwum/Projekty"_s);
        else
            moves = {{u"Projekty/Folder 1/Strona 1.md"_s, u"Projekty/Folder 1/Strona pierwsza.md"_s}};
        RelocationPlan plan;
        QBENCHMARK {
            plan = f.index->planRelocation(moves);
        }
        qInfo("[bench] planRelocation %d notes %s: %lld moves, %lld notes rewritten, %d links, %d tags, %d queries",
              notes, qPrintable(what), qlonglong(plan.moves().size()), qlonglong(plan.files().size()), plan.links(),
              plan.tags(), plan.queries());
        QVERIFY(!plan.moves().isEmpty());
        QVERIFY(!plan.files().isEmpty());
    }

    // notebook::relocationImpact() — what the move dialog and the dragged row's ghost ask for each
    // target (Workspace::moveImpact): the checks against the vault on disk, the file moves of the
    // folder and the plan. relocationVault(5000) opened from disk.
    void moveImpact_data()
    {
        QTest::addColumn<QString>("from");
        QTest::addColumn<QString>("to");
        QTest::newRow("5000 notes folder rename") << u"Projekty"_s << u"Archiwum"_s;
        QTest::newRow("5000 notes folder move") << u"Projekty"_s << u"Archiwum/Projekty"_s;
        QTest::newRow("5000 notes page move") << u"Projekty/Folder 1/Strona 1.md"_s << u"Archiwum/Strona 1.md"_s;
    }
    void moveImpact()
    {
        QFETCH(QString, from);
        QFETCH(QString, to);
        Fixture &f = relocation(5000);
        if (!m_moveVault) {
            m_moveDir = bench::makeTempDir();
            if (!bench::writeVault(m_moveDir->path(), f.files))
                qFatal("cannot write the benchmark vault");
            m_moveVault = std::make_unique<Vault>(m_moveDir->path(), QString());
            if (!m_moveVault->open())
                qFatal("cannot open the benchmark vault");
        }
        notebook::RelocationImpact impact;
        QBENCHMARK {
            impact = notebook::relocationImpact(*m_moveVault, f.index.get(), from, to);
        }
        QVERIFY(impact.ok);
        QVERIFY(impact.notes > 0);
    }

    // The same plans a few notes per event-loop turn (RelocationPlanner, Workspace's
    // requestMoveImpact() for the dragged row's ghost: 8 ms per turn): what the GUI thread is
    // blocked for at most — the preparation (lookup tables, the notes to look at), then the
    // longest step; and the number of turns.
    void relocationSteps_data()
    {
        QTest::addColumn<int>("notes");
        QTest::addColumn<QString>("what");
        for (int n : bench::sizes({1250, 5000, 20000}, {1250, 5000})) {
            for (const QString &w : {u"folder move prepare"_s, u"folder move longest step"_s, u"folder move turns"_s,
                                     u"folder rename prepare"_s, u"folder rename longest step"_s})
                QTest::newRow(qPrintable(u"%1 notes %2"_s.arg(n).arg(w))) << n << w;
        }
    }
    void relocationSteps()
    {
        QFETCH(int, notes);
        QFETCH(QString, what);
        Fixture &f = relocation(notes);
        const QList<FileMove> moves = what.contains(u"rename"_s)
                                              ? movesOf(f.files, u"Projekty"_s, u"Archiwum"_s)
                                              : movesOf(f.files, u"Projekty"_s, u"Archiwum/Projekty"_s);
        if (what.endsWith(u"prepare"_s)) {
            QBENCHMARK {
                RelocationPlanner planner(*f.index, moves);
                QVERIFY(!planner.done());
            }
            return;
        }
        // One planner per repetition: the longest step (or the number of turns) of the median run.
        QList<qreal> results;
        for (int run = 0; run < 7; ++run) {
            RelocationPlanner planner(*f.index, moves);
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
            QVERIFY(!planner.plan().files().isEmpty());
            results.append(what.endsWith(u"turns"_s) ? qreal(turns) : qreal(longest) / 1e6);
        }
        std::sort(results.begin(), results.end());
        QTest::setBenchmarkResult(results.at(results.size() / 2),
                                  what.endsWith(u"turns"_s) ? QTest::Events : QTest::WalltimeMilliseconds);
    }

    // ---- tags as pages ----------------------------------------------------------------------------

    // Opening the page a tag names (PageTools::pageInfo, the references list): the tag list, the
    // tags naming the page, the blocks tagged with it, its backlinks — with the caches built
    // ("warm"), and right after a save elsewhere, which drops them ("after a save"; "save" alone
    // for comparison). relocationVault(): #praca names "Projekty/Praca.md".
    void tagPageOpen_data()
    {
        QTest::addColumn<int>("notes");
        QTest::addColumn<QString>("what");
        for (int n : bench::sizes({1250, 5000, 20000}, {1250, 5000})) {
            for (const QString &w : {u"warm"_s, u"after a save"_s, u"save"_s})
                QTest::newRow(qPrintable(u"%1 notes %2"_s.arg(n).arg(w))) << n << w;
        }
    }
    void tagPageOpen()
    {
        QFETCH(int, notes);
        QFETCH(QString, what);
        Fixture &f = relocation(notes);
        VaultIndex &idx = *f.index;
        const QString page = u"Projekty/Praca.md"_s;
        const QString journal = f.files.first().path;
        const QString original = idx.content(journal);
        const QString edited = original + u"- nowy wpis #praca\n"_s;
        int flip = 0;
        qsizetype references = 0;
        QBENCHMARK {
            if (what != u"warm")
                idx.update(journal, (flip++ & 1) ? original : edited);
            if (what != u"save") {
                qsizetype n = idx.tags().size() + idx.tagsNaming(page).size();
                references = idx.tagReferences(page).size();
                n += idx.backlinks(page).size();
                QVERIFY(n > 0);
            }
        }
        idx.update(journal, original);
        if (what != u"save")
            QVERIFY(references > 0);
    }

    // `#` completion (VaultIndex::suggestTags: tags in use, then the pages a tag would name):
    // a tag's prefix, nothing typed yet, many pages and no tag ('stro'), a tag that only contains
    // the text ('kuch').
    void suggestTags_data()
    {
        QTest::addColumn<int>("notes");
        QTest::addColumn<QString>("prefix");
        for (int n : bench::sizes({1250, 5000, 20000}, {1250, 5000})) {
            QTest::newRow(qPrintable(u"%1 notes 'pra'"_s.arg(n))) << n << u"pra"_s;
            QTest::newRow(qPrintable(u"%1 notes empty"_s.arg(n))) << n << QString();
            QTest::newRow(qPrintable(u"%1 notes 'stro'"_s.arg(n))) << n << u"stro"_s;
            QTest::newRow(qPrintable(u"%1 notes 'kuch'"_s.arg(n))) << n << u"kuch"_s;
        }
    }
    void suggestTags()
    {
        QFETCH(int, notes);
        QFETCH(QString, prefix);
        const VaultIndex &idx = *relocation(notes).index;
        qsizetype count = 0;
        QBENCHMARK {
            count = idx.suggestTags(prefix, 20).size();
        }
        QVERIFY(count > 0);
    }

    // ---- saving ---------------------------------------------------------------------------------

    // One save as the app's GUI thread runs it (PageController's autosave ->
    // Workspace::writeIfUnchanged): Vault::writeTextIfUnchanged() of a 5 KB note in a notebook on
    // disk with a device state folder — the compare-and-swap reads the file, History, the atomic
    // write (QSaveFile: fsync, rename) —, Vault::changed handled as Workspace::onVaultChanged does
    // (the note read back, VaultIndex::update() in a batch), then changesSince() of the version
    // before (what every list model asks next, WorkspaceModel). "throttled": History's own policy
    // (one snapshot per note per 5 minutes: a typing session stores none after the first);
    // "history stored": a snapshot on every save (throttle 0). No file system watcher (the app's
    // echo of the write is found unchanged by its hash). A save must not grow with the notebook
    // (limits.csv: k <= 0.25).
    void saveRoundTrip_data()
    {
        QTest::addColumn<int>("notes");
        QTest::addColumn<bool>("history");
        for (int n : bench::sizes({1000, 3000, 10000}, {1000, 3000, 10000})) {
            QTest::newRow(qPrintable(u"%1 notes throttled"_s.arg(n))) << n << false;
            QTest::newRow(qPrintable(u"%1 notes history stored"_s.arg(n))) << n << true;
        }
    }
    void saveRoundTrip()
    {
        QFETCH(int, notes);
        QFETCH(bool, history);
        SaveFixture &f = saveFixture(notes);
        HistoryPolicy policy;
        if (history)
            policy.throttleSeconds = 0;
        QVERIFY(f.vault->history());
        f.vault->history()->setPolicy(policy);
        bool onDisk = false;
        const QString current = f.vault->readText(f.path, &onDisk);
        QVERIFY(onDisk);
        bool flip = current == f.a;
        int version = f.index->version();
        int failed = 0;
        qsizetype changed = 0;
        const int handledBefore = f.handled;
        QBENCHMARK {
            const QString &next = flip ? f.b : f.a;
            const QString &expected = flip ? f.a : f.b;
            flip = !flip;
            if (f.vault->writeTextIfUnchanged(f.path, next, expected) != WriteOutcome::Written)
                ++failed;
            const IndexChanges changes = f.index->changesSince(version);
            version = f.index->version();
            changed += changes.notes.size();
        }
        QCOMPARE(failed, 0);
        QVERIFY(f.handled > handledBefore);
        QVERIFY(changed > 0);
        QCOMPARE(f.index->content(f.path), flip ? f.a : f.b); // the text written last
        qInfo("[bench] saveRoundTrip %d notes%s: %lld history entries", notes, history ? " history stored" : "",
              qlonglong(f.vault->history()->list(f.path).size()));
    }

    // ---- vault-wide lists -----------------------------------------------------------------------

    void lists_data()
    {
        QTest::addColumn<int>("notes");
        QTest::addColumn<QString>("what");
        for (int n : bench::sizes({10000, 50000}, {10000})) {
            for (const QString &w :
                 {u"tasks"_s, u"tags"_s, u"reminders"_s, u"journals"_s, u"missingPages"_s, u"paths"_s, u"graph"_s})
                QTest::newRow(qPrintable(u"%1 notes %2"_s.arg(n).arg(w))) << n << w;
        }
    }
    void lists()
    {
        QFETCH(int, notes);
        QFETCH(QString, what);
        const VaultIndex &idx = index(notes);
        qsizetype sink = 0;
        QBENCHMARK {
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
        }
        QVERIFY(sink >= 0);
    }
};

QTEST_GUILESS_MAIN(BenchIndex)
#include "bench_index.moc"
