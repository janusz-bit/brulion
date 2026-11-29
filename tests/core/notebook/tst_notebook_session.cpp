// Notebook (notebook/session.h): a missing folder is never created and a file is refused; the
// index is built on first use and follows the vault; edits are intents applied to the current
// text — retried when another writer changes the file between reading and writing, a conflict
// after the last attempt —, recorded in History with the reason "cli", refused on a wrong
// expected hash or invalid UTF-8, and a dry run writes nothing (a new file starts from its initial
// text in both); the write lock keeps a second writer out.
#include "notebook/session.h"

#include "index/vaultindex.h"
#include "notebook/journals.h"
#include "vault/vault.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QLockFile>
#include <QSaveFile>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;
using namespace brulion;
using namespace brulion::notebook;

namespace {

void writeBehind(const QString &file, const QByteArray &bytes)
{
    QDir().mkpath(QFileInfo(file).absolutePath());
    QSaveFile f(file);
    QVERIFY(f.open(QIODevice::WriteOnly));
    f.write(bytes);
    QVERIFY(f.commit());
}

QByteArray readRaw(const QString &file)
{
    QFile f(file);
    return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
}

Notebook::WriteOptions opts(const QString &expectHash = {}, bool dryRun = false, bool mayCreate = false,
                            int attempts = 3)
{
    Notebook::WriteOptions o;
    o.expectHash = expectHash;
    o.dryRun = dryRun;
    o.mayCreate = mayCreate;
    o.attempts = attempts;
    return o;
}

/// An edit that appends a block (what `journal append` does).
Notebook::Edit append(const QString &block)
{
    return [block](const QString &current, bool, QString *next) {
        *next = notebook::appendBlock(current, block);
        return true;
    };
}

} // namespace

class TestNotebookSession : public QObject {
    Q_OBJECT
    QTemporaryDir m_tmp;
    int m_n = 0;

    QString vaultDir(const QHash<QString, QByteArray> &files)
    {
        const QString dir = m_tmp.filePath(u"v%1"_s.arg(++m_n));
        QDir().mkpath(dir);
        for (auto it = files.cbegin(); it != files.cend(); ++it)
            writeBehind(dir + u'/' + it.key(), it.value());
        return dir;
    }
    Notebook::Options options() { return {m_tmp.filePath(u"state%1"_s.arg(m_n)), false, u"cli"_s, {}, {}}; }

private Q_SLOTS:
    void missingFolderIsNotCreated()
    {
        Notebook nb;
        QString error;
        Notebook::OpenError kind = Notebook::OpenError::None;
        const QString missing = m_tmp.filePath(u"brak/Notatki"_s);
        QVERIFY(!nb.open(missing, options(), &error, &kind));
        QCOMPARE(kind, Notebook::OpenError::Missing);
        QVERIFY(!QFileInfo::exists(missing));
        QVERIFY(!QFileInfo::exists(m_tmp.filePath(u"brak"_s)));
        QVERIFY(!error.isEmpty());
        QVERIFY(!nb.open(QString(), options(), &error, &kind));
        QCOMPARE(kind, Notebook::OpenError::Missing);
        // A file is no notebook.
        writeBehind(m_tmp.filePath(u"plik.md"_s), "x");
        QVERIFY(!nb.open(m_tmp.filePath(u"plik.md"_s), options(), &error, &kind));
        QCOMPARE(kind, Notebook::OpenError::NotAFolder);
        QVERIFY(!nb.isOpen());
    }

    void lazyIndexFollowsTheVault()
    {
        const QString dir = vaultDir({{u"Dom.md"_s, "- [[Ogród]] #żółw\n"}, {u"Ogród.md"_s, "x"}});
        Notebook nb;
        QVERIFY(nb.open(dir, options()));
        QVERIFY(!nb.hasIndex());
        QCOMPARE(nb.index().backlinks(u"Ogród.md"_s).size(), 1);
        QVERIFY(nb.hasIndex());
        const auto r = nb.edit(u"Nowa.md"_s, append(u"- [[Ogród]]"_s), opts({}, false, true));
        QCOMPARE(r.status, Notebook::WriteResult::Written);
        QVERIFY(r.created);
        QCOMPARE(nb.index().backlinks(u"Ogród.md"_s).size(), 2); // the vault's change reached the index
        QCOMPARE(nb.index().search(u"zolw"_s).size(), 1);
    }

    // The index cache in the state folder: written when the notebook closes after a load that
    // parsed, used by the next process; a note changed on disk meanwhile is parsed; without a
    // state folder or with the cache off, no file.
    void indexCacheAcrossNotebooks()
    {
        QHash<QString, QByteArray> files;
        for (int i = 0; i < 60; ++i)
            files.insert(u"Strony/Strona %1.md"_s.arg(i), "- [[Strona 0]] żółw #t\n");
        files.insert(u"Zadania.md"_s, "- [ ] stare\n");
        const QString dir = vaultDir(files);
        const Notebook::Options o = options();
        const QString cache = o.stateDir + u"/index-cache.bin"_s;
        {
            Notebook nb;
            nb.setIndexCacheMinNotes(10);
            QVERIFY(nb.open(dir, o));
            QCOMPARE(nb.indexCachePath(), cache);
            QCOMPARE(nb.index().paths().size(), 61);
            QCOMPARE(nb.indexStats().cache, u"absent"_s);
            QCOMPARE(nb.indexStats().parsed, 61);
        } // closed: saved
        QVERIFY(QFileInfo::exists(cache));
        writeBehind(dir + u"/Zadania.md"_s, "- [ ] nowe z innego programu\n");
        {
            Notebook nb;
            nb.setIndexCacheMinNotes(10);
            QVERIFY(nb.open(dir, o));
            QCOMPARE(nb.index().tasks().size(), 1);
            QCOMPARE(nb.index().tasks().first().task.text, u"nowe z innego programu"_s);
            QCOMPARE(nb.indexStats().cache, u"used"_s);
            QCOMPARE(nb.indexStats().fromCache, 60);
            QCOMPARE(nb.indexStats().parsed, 1);
        }
        // Cache off: not read, not written.
        Notebook::Options off = o;
        off.indexCache = false;
        QVERIFY(QFile::remove(cache));
        {
            Notebook nb;
            nb.setIndexCacheMinNotes(10);
            QVERIFY(nb.open(dir, off));
            QVERIFY(nb.indexCachePath().isEmpty());
            QCOMPARE(nb.index().paths().size(), 61);
            QCOMPARE(nb.indexStats().cache, u"disabled"_s);
        }
        QVERIFY(!QFileInfo::exists(cache));
        // Small notebooks (the default minimum of 200 notes): none.
        {
            Notebook nb;
            QVERIFY(nb.open(dir, o));
            nb.index();
        }
        QVERIFY(!QFileInfo::exists(cache));
    }

    void editKeepsBytesAndHistory()
    {
        const QString dir = vaultDir({{u"journals/2026-10-14.md"_s, "\xEF\xBB\xBF- rano\r\n"}});
        Notebook nb;
        QVERIFY(nb.open(dir, options()));
        const Notebook::Current before = nb.read(u"journals/2026-10-14.md"_s);
        QVERIFY(before.exists);
        QCOMPARE(before.text, u"- rano\r\n"_s);
        QCOMPARE(before.hash, contentHash("\xEF\xBB\xBF- rano\r\n"));
        const auto r = nb.edit(u"journals/2026-10-14.md"_s, append(u"- [ ] Zadzwonić do Łukasza"_s), opts());
        QCOMPARE(r.status, Notebook::WriteResult::Written);
        QCOMPARE(r.hashBefore, before.hash);
        QCOMPARE(readRaw(dir + u"/journals/2026-10-14.md"_s),
                 "\xEF\xBB\xBF- rano\r\n- [ ] Zadzwonić do Łukasza\r\n"_ba);
        QCOMPARE(r.hashAfter, contentHash(readRaw(dir + u"/journals/2026-10-14.md"_s)));
        // Every replaced text is kept, with the reason "cli" (no five-minute throttle).
        const auto again = nb.edit(u"journals/2026-10-14.md"_s, append(u"- drugi"_s), opts());
        QCOMPARE(again.status, Notebook::WriteResult::Written);
        const QList<HistoryEntry> versions = nb.vault().history()->list(u"journals/2026-10-14.md"_s);
        QCOMPARE(versions.size(), 2);
        QCOMPARE(versions.first().reason, u"cli"_s);
        QCOMPARE(versions.last().reason, u"cli"_s);
        QCOMPARE(nb.vault().history()->readBytes(versions.last().id), "\xEF\xBB\xBF- rano\r\n"_ba);
        // Unchanged: nothing written.
        const auto same = nb.edit(
                u"journals/2026-10-14.md"_s,
                [](const QString &c, bool, QString *n) {
                    *n = c;
                    return true;
                },
                opts());
        QCOMPARE(same.status, Notebook::WriteResult::Unchanged);
        QCOMPARE(nb.vault().history()->list(u"journals/2026-10-14.md"_s).size(), 2);
    }

    // A missing file created by an edit starts from initialText (a daily note's template): the
    // dry run shows what the real run writes; an existing file never gets it.
    void initialTextOfANewFile()
    {
        const QString dir = vaultDir({});
        Notebook nb;
        QVERIFY(nb.open(dir, options()));
        const QString path = u"journals/2026-10-14.md"_s;
        Notebook::WriteOptions o = opts({}, true, true);
        o.initialText = u"## środa\n- \n"_s;
        const auto dry = nb.edit(path, append(u"- żółw"_s), o);
        QCOMPARE(dry.status, Notebook::WriteResult::DryRun);
        QVERIFY(dry.created);
        QCOMPARE(dry.before, QString());
        QCOMPARE(dry.after, u"## środa\n- żółw\n"_s);
        QVERIFY(!QFile::exists(dir + u'/' + path));
        o.dryRun = false;
        const auto real = nb.edit(path, append(u"- żółw"_s), o);
        QCOMPARE(real.status, Notebook::WriteResult::Written);
        QVERIFY(real.created);
        QCOMPARE(real.after, dry.after);
        QCOMPARE(readRaw(dir + u'/' + path), "## środa\n- żółw\n"_ba);
        const auto again = nb.edit(path, append(u"- kot"_s), o);
        QVERIFY(!again.created);
        QCOMPARE(readRaw(dir + u'/' + path), "## środa\n- żółw\n- kot\n"_ba);
    }

    void retriesWhenAnotherWriterChangesTheFile()
    {
        const QString dir = vaultDir({{u"a.md"_s, "- 1\n"}});
        Notebook nb;
        QVERIFY(nb.open(dir, options()));
        // Between reading and writing another program appends (twice): the intent is applied to
        // its text each time and nothing is lost.
        int calls = 0;
        nb.setBeforeWrite([&](const VaultPath &, int attempt) {
            ++calls;
            if (attempt < 2)
                writeBehind(dir + u"/a.md"_s,
                            readRaw(dir + u"/a.md"_s) + "- z Syncthinga " + QByteArray::number(attempt) + '\n');
        });
        const auto r = nb.edit(u"a.md"_s, append(u"- od agenta"_s), opts());
        QCOMPARE(r.status, Notebook::WriteResult::Written);
        QCOMPARE(calls, 3);
        QCOMPARE(readRaw(dir + u"/a.md"_s), "- 1\n- z Syncthinga 0\n- z Syncthinga 1\n- od agenta\n"_ba);
        // A writer that never stops: a conflict, the file left to it.
        nb.setBeforeWrite([&](const VaultPath &, int attempt) {
            writeBehind(dir + u"/a.md"_s, "- inny " + QByteArray::number(attempt) + '\n');
        });
        const auto conflict = nb.edit(u"a.md"_s, append(u"- moje"_s), opts({}, false, false, 3));
        QCOMPARE(conflict.status, Notebook::WriteResult::Conflict);
        QCOMPARE(readRaw(dir + u"/a.md"_s), "- inny 2\n"_ba);
    }

    void refusals()
    {
        const QString dir = vaultDir({{u"a.md"_s, "- a\n"}, {u"zly.md"_s, "\xFF\xFE- zły\n"}});
        Notebook nb;
        QVERIFY(nb.open(dir, options()));
        const QString hash = nb.read(u"a.md"_s).hash;
        // A wrong expected hash.
        auto r = nb.edit(u"a.md"_s, append(u"- b"_s), opts(u"0000000000000000"_s));
        QCOMPARE(r.status, Notebook::WriteResult::HashMismatch);
        r = nb.edit(u"a.md"_s, append(u"- b"_s), opts(hash));
        QCOMPARE(r.status, Notebook::WriteResult::Written);
        // A dry run computes, writes nothing.
        const QByteArray now = readRaw(dir + u"/a.md"_s);
        r = nb.edit(u"a.md"_s, append(u"- c"_s), opts({}, true));
        QCOMPARE(r.status, Notebook::WriteResult::DryRun);
        QCOMPARE(r.after, u"- a\n- b\n- c\n"_s);
        QCOMPARE(readRaw(dir + u"/a.md"_s), now);
        // Missing and not allowed to create.
        QCOMPARE(nb.edit(u"brak.md"_s, append(u"- x"_s), opts()).status, Notebook::WriteResult::NotFound);
        QVERIFY(!QFile::exists(dir + u"/brak.md"_s));
        // Not UTF-8: rewriting would change bytes nobody touched.
        QCOMPARE(nb.edit(u"zly.md"_s, append(u"- x"_s), opts()).status, Notebook::WriteResult::Encoding);
        QCOMPARE(readRaw(dir + u"/zly.md"_s), "\xFF\xFE- zły\n"_ba);
        QVERIFY(!nb.read(u"zly.md"_s).validUtf8);
        // The edit itself refuses.
        QCOMPARE(nb.edit(
                           u"a.md"_s, [](const QString &, bool, QString *) { return false; }, opts())
                         .status,
                 Notebook::WriteResult::Refused);
    }

    void writeLock()
    {
        const QString dir = vaultDir({});
        Notebook a;
        QVERIFY(a.open(dir, options()));
        QString error;
        auto lock = a.lock(1000, &error);
        QVERIFY2(lock, qPrintable(error));
        QVERIFY(QFile::exists(QDir(a.stateDir()).filePath(u"cli.lock"_s)));
        Notebook b;
        QVERIFY(b.open(dir, options()));
        QVERIFY(!b.lock(50, &error));
        QVERIFY(error.contains(u"cli.lock"_s));
        lock.reset();
        QVERIFY(b.lock(1000));
        // Without a state folder the lock is in the temp folder, named by the vault.
        Notebook c;
        QVERIFY(c.open(dir, {QString(), false, u"cli"_s, {}, {}}));
        QVERIFY(c.lock(1000));
    }

    void deviceStatePathIsTheApps()
    {
        const QString dir = vaultDir({});
        QCOMPARE(deviceStatePath(u"/home/ala/.local/share/Brulion/Brulion"_s, dir),
                 u"/home/ala/.local/share/Brulion/Brulion/vaults/"_s + Vault::idForPath(dir));
        QCOMPARE(decodeText("\xEF\xBB\xBFżółw"), u"żółw"_s);
    }

    void theDeviceStateIsTheOwnersAlone()
    {
        // The history, the texts a sync merges with and the search index hold the notes: their
        // folder is closed to other users of the device — a new one, and one an older version
        // left open.
#ifdef Q_OS_WIN
        QSKIP("Windows: a user's files are closed to others by the profile's access list, not by these permissions");
#endif
        QTemporaryDir dir;
        const auto others = QFileDevice::ReadGroup | QFileDevice::WriteGroup | QFileDevice::ExeGroup | QFileDevice::ReadOther
                            | QFileDevice::WriteOther | QFileDevice::ExeOther;
        const auto owner = QFileDevice::ReadOwner | QFileDevice::WriteOwner | QFileDevice::ExeOwner;
        const QString open = dir.filePath(u"dane/vaults/żółw"_s);
        QVERIFY(QDir().mkpath(open));
        QVERIFY(QFile::setPermissions(open, owner | others));
        if (!(QFileInfo(open).permissions() & QFileDevice::ReadOther))
            QSKIP("no permissions for others on this file system");
        QVERIFY(QFile(open + u"/store.json"_s).open(QIODevice::WriteOnly));
        keepDeviceStatePrivate(open);
        QCOMPARE(QFileInfo(open).permissions() & others, QFileDevice::Permissions{});
        QVERIFY(QFileInfo(open).permissions().testFlags(owner));
        QVERIFY(QFileInfo::exists(open + u"/store.json"_s)); // what was there stays
        const QString fresh = dir.filePath(u"dane/vaults/nowy"_s);
        keepDeviceStatePrivate(fresh);
        QVERIFY(QFileInfo(fresh).isDir());
        QCOMPARE(QFileInfo(fresh).permissions() & others, QFileDevice::Permissions{});
        // The folders above it are as the system makes them: only the notebook's state is closed.
        QVERIFY(QFileInfo(dir.filePath(u"dane"_s)).permissions().testFlags(owner));
        // No state folder (brulion-cli --no-history): nothing is made.
        keepDeviceStatePrivate(QString());
        // A notebook opened with it keeps working there.
        const QString root = vaultDir({{u"a.md"_s, "- a\n"}});
        Notebook notebook;
        QVERIFY(notebook.open(root, {fresh, false, u"cli"_s, {}, {}}));
        QVERIFY(notebook.lock(1000));
    }

    void documentationNotebookFolders()
    {
        // Each language's documentation has its own folder; both are recognised whatever the UI
        // language is now (a Polish notebook stays the documentation after a switch to English).
        const QString data = u"/home/ala/.local/share/Brulion/Brulion"_s;
        QCOMPARE(docsNotebookFolder(u"pl"), u"Dokumentacja Brulionu"_s);
        QCOMPARE(docsNotebookFolder(u"en"), u"Brulion Documentation"_s);
        QCOMPARE(docsNotebookFolder(u"de"), u"Brulion-Dokumentation"_s);
        QCOMPARE(docsNotebookFolder(u"fr"), u"Brulion Documentation"_s);
        QCOMPARE(docsNotebookLanguage(data, data + u"/Dokumentacja Brulionu"_s), u"pl"_s);
        QCOMPARE(docsNotebookLanguage(data, data + u"/Brulion Documentation/"_s), u"en"_s);
        QCOMPARE(docsNotebookLanguage(data, data + u"/./Brulion Documentation"_s), u"en"_s);
        QCOMPARE(docsNotebookLanguage(data, data + u"/Brulion-Dokumentation"_s), u"de"_s);
        QCOMPARE(docsNotebookLanguage(data, data + u"/Przykładowy brulion"_s), QString());
        QCOMPARE(docsNotebookLanguage(data, u"/home/ala/Dokumentacja Brulionu"_s), QString());
        QCOMPARE(docsNotebookLanguage(data, QString()), QString());
        QCOMPARE(docsNotebookLanguage(QString(), u"/Dokumentacja Brulionu"_s), QString());
    }
};

QTEST_GUILESS_MAIN(TestNotebookSession)
#include "tst_notebook_session.moc"
