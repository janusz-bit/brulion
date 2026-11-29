// Workspace.git — a notebook that is a Git work tree, synced through the git program (desktop):
// told apart from a plain folder, its changes counted, Sync committing them, pulling what came
// (fast-forward, or rebased over when both sides committed) and pushing; a conflict on both sides
// stops it with the work tree as it was before; a folder without a remote only commits.
#include "workspace.h"
#include "workspacegit.h"

#include <QDir>
#include <QFile>
#include <QProcess>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

#include <memory>

using namespace Qt::StringLiterals;
using brulion::shell::Workspace;
using brulion::shell::WorkspaceGit;

namespace {

bool writeFile(const QString &path, const QByteArray &data)
{
    QDir().mkpath(QFileInfo(path).absolutePath());
    QFile f(path);
    return f.open(QIODevice::WriteOnly | QIODevice::Truncate) && f.write(data) == data.size();
}

QByteArray readFile(const QString &path)
{
    QFile f(path);
    return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
}

/// git in `folder`, its exit code.
int git(const QString &folder, const QStringList &args)
{
    QProcess p;
    p.setProgram(u"git"_s);
    p.setArguments(QStringList{u"-C"_s, folder} + args);
    p.setProcessChannelMode(QProcess::MergedChannels);
    p.start();
    p.waitForFinished(30000);
    if (p.exitCode() != 0)
        qWarning() << "git" << args << p.readAll();
    return p.exitCode();
}

QString gitOut(const QString &folder, const QStringList &args)
{
    QProcess p;
    p.start(u"git"_s, QStringList{u"-C"_s, folder} + args);
    p.waitForFinished(30000);
    return QString::fromUtf8(p.readAllStandardOutput()).trimmed();
}

} // namespace

class TestWorkspaceGit : public QObject {
    Q_OBJECT

    QTemporaryDir m_tmp;
    int m_n = 0;

    /// A bare "server" with one commit (Plan.md), and a clone of it as `name`.
    QString cloneOf(const QString &remote, const QString &name)
    {
        const QString folder = m_tmp.filePath(name);
        if (git(m_tmp.path(), {u"clone"_s, u"--quiet"_s, remote, folder}) != 0)
            return {};
        return folder;
    }
    QString server()
    {
        const QString bare = m_tmp.filePath(u"serwer-%1.git"_s.arg(++m_n));
        const QString seed = m_tmp.filePath(u"seed-%1"_s.arg(m_n));
        git(m_tmp.path(), {u"init"_s, u"--quiet"_s, u"--bare"_s, bare});
        git(m_tmp.path(), {u"clone"_s, u"--quiet"_s, bare, seed});
        writeFile(seed + u"/Plan.md"_s, "- plan\n");
        git(seed, {u"add"_s, u"-A"_s});
        git(seed, {u"commit"_s, u"--quiet"_s, u"-m"_s, u"Pierwszy"_s});
        git(seed, {u"push"_s, u"--quiet"_s, u"origin"_s, u"HEAD:main"_s});
        return bare;
    }
    std::unique_ptr<Workspace> open(const QString &folder)
    {
        auto ws = std::make_unique<Workspace>();
        ws->setUiLanguage(u"en"_s);
        if (!ws->open(folder, folder + u"-state"_s))
            qWarning() << "cannot open" << folder;
        ws->finishIndexing();
        return ws;
    }
    static bool sync(WorkspaceGit *g, QString *message = nullptr)
    {
        QSignalSpy finished(g, &WorkspaceGit::syncFinished);
        g->sync(QString());
        if (!finished.wait(60000) && finished.isEmpty())
            return false;
        if (message)
            *message = finished.first().at(1).toString();
        return finished.first().at(0).toBool();
    }

private Q_SLOTS:
    void initTestCase()
    {
        QVERIFY(m_tmp.isValid());
        // An identity and settings of the tests' own, whatever the machine's are.
        const QString config = m_tmp.filePath(u"gitconfig"_s);
        QVERIFY(writeFile(config, "[user]\n\tname = Ala\n\temail = ala@example.com\n[init]\n\tdefaultBranch = main\n"
                                  "[commit]\n\tgpgsign = false\n[pull]\n\trebase = false\n"));
        qputenv("GIT_CONFIG_GLOBAL", config.toLocal8Bit());
        qputenv("GIT_CONFIG_NOSYSTEM", "1");
    }

    void aPlainFolderIsNoRepository()
    {
        const QString folder = m_tmp.filePath(u"zwykły folder"_s);
        QDir().mkpath(folder);
        auto ws = open(folder);
        QTRY_VERIFY(ws->git()->checked());
        QVERIFY(!ws->git()->available());
        QCOMPARE(ws->git()->statusText(), QString());
        ws->git()->sync(QString()); // nothing to do: never busy
        QVERIFY(!ws->git()->busy());
    }

    void syncsBothWays()
    {
        const QString remote = server();
        const QString mine = cloneOf(remote, u"laptop"_s);
        const QString theirs = cloneOf(remote, u"komputer Ani"_s);
        auto ws = std::make_unique<Workspace>();
        ws->setUiLanguage(u"en"_s);
        WorkspaceGit *g = ws->git();
        // Never shown as a repository before its state is known (the card would have no branch).
        bool shownEmpty = false;
        connect(g, &WorkspaceGit::changed, this, [g, &shownEmpty] {
            if (g->available() && g->branch().isEmpty())
                shownEmpty = true;
        });
        QVERIFY(ws->open(mine, mine + u"-state"_s));
        ws->finishIndexing();
        QTRY_VERIFY(g->available());
        QVERIFY(!shownEmpty);
        QCOMPARE(g->branch(), u"main"_s);
        QCOMPARE(g->changeCount(), 0);

        // A change here: committed and pushed.
        QVERIFY(ws->writeFile(u"Plan.md"_s, u"- plan\n- z laptopa: żółw\n"_s));
        QVERIFY(ws->writeFile(u"Nowa.md"_s, u"- nowa\n"_s));
        QCOMPARE(g->statusText(), u"Up to date on “main”"_s);
        g->refresh();
        QTRY_COMPARE(g->changeCount(), 2);
        QCOMPARE(g->statusText(), u"2 change(s) not committed"_s);
        QString message;
        QVERIFY2(sync(g, &message), qPrintable(message));
        QCOMPARE(g->ahead(), 0); // read again before it finished
        QVERIFY(g->lastOk());
        QCOMPARE(g->lastMessage(), u"Synced with Git."_s);
        QCOMPARE(gitOut(remote, {u"show"_s, u"main:Plan.md"_s}), u"- plan\n- z laptopa: żółw"_s);
        QCOMPARE(gitOut(remote, {u"log"_s, u"-1"_s, u"--format=%s"_s, u"main"_s}), u"Update 2 note(s) from Brulion"_s);
        QTRY_COMPARE(g->changeCount(), 0);

        // Changes on both sides, in different notes: theirs pulled (rebased over), ours pushed.
        QVERIFY(git(theirs, {u"pull"_s, u"--quiet"_s}) == 0);
        writeFile(theirs + u"/Ania.md"_s, "- od Ani\n");
        git(theirs, {u"add"_s, u"-A"_s});
        git(theirs, {u"commit"_s, u"--quiet"_s, u"-m"_s, u"Od Ani"_s});
        git(theirs, {u"push"_s, u"--quiet"_s});
        QVERIFY(ws->writeFile(u"Nowa.md"_s, u"- nowa\n- jeszcze\n"_s));
        QVERIFY2(sync(g, &message), qPrintable(message));
        QCOMPARE(readFile(mine + u"/Ania.md"_s), QByteArray("- od Ani\n"));
        QCOMPARE(gitOut(remote, {u"show"_s, u"main:Nowa.md"_s}), u"- nowa\n- jeszcze"_s);
        QCOMPARE(gitOut(mine, {u"rev-list"_s, u"--merges"_s, u"--count"_s, u"HEAD"_s}), u"0"_s); // rebased
        QTRY_COMPARE(g->ahead(), 0);
        QCOMPARE(g->behind(), 0);

        // Only the remote moved: a fast-forward, nothing to push.
        QCOMPARE(git(theirs, {u"pull"_s, u"--quiet"_s, u"--rebase"_s}), 0);
        writeFile(theirs + u"/Ania.md"_s, "- od Ani\n- znowu\n");
        git(theirs, {u"commit"_s, u"--quiet"_s, u"-am"_s, u"Znowu Ania"_s});
        git(theirs, {u"push"_s, u"--quiet"_s});
        git(mine, {u"fetch"_s, u"--quiet"_s});
        g->refresh();
        QTRY_COMPARE(g->behind(), 1);
        QCOMPARE(g->statusText(), u"1 commit(s) to pull"_s);
        QVERIFY2(sync(g, &message), qPrintable(message));
        QCOMPARE(message, u"Up to date."_s);
        QCOMPARE(readFile(mine + u"/Ania.md"_s), QByteArray("- od Ani\n- znowu\n"));
        QCOMPARE(gitOut(mine, {u"rev-list"_s, u"--merges"_s, u"--count"_s, u"HEAD"_s}), u"0"_s);
    }

    void aConflictStopsWithTheWorkTreeKept()
    {
        const QString remote = server();
        const QString mine = cloneOf(remote, u"laptop-%1"_s.arg(m_n));
        const QString theirs = cloneOf(remote, u"ania-%1"_s.arg(m_n));
        auto ws = open(mine);
        WorkspaceGit *g = ws->git();
        QTRY_VERIFY(g->available());
        writeFile(theirs + u"/Plan.md"_s, "- plan Ani\n");
        git(theirs, {u"commit"_s, u"--quiet"_s, u"-am"_s, u"Ania"_s});
        git(theirs, {u"push"_s, u"--quiet"_s});
        QVERIFY(ws->writeFile(u"Plan.md"_s, u"- plan z laptopa\n"_s));
        QString message;
        QVERIFY(!sync(g, &message));
        QVERIFY2(message.contains(u"both"_s), qPrintable(message));
        // No rebase left half done; this device's change committed and kept.
        QVERIFY(!QFileInfo::exists(mine + u"/.git/rebase-merge"_s));
        QCOMPARE(readFile(mine + u"/Plan.md"_s), QByteArray("- plan z laptopa\n"));
        QCOMPARE(gitOut(remote, {u"show"_s, u"main:Plan.md"_s}), u"- plan Ani"_s);
    }

    void failuresSaySo()
    {
        // A commit a hook refuses, a remote that cannot be reached: Sync stops and says why; a
        // second Sync while one runs is not started.
        const QString remote = server();
        const QString mine = cloneOf(remote, u"laptop-hook-%1"_s.arg(m_n));
        auto ws = open(mine);
        WorkspaceGit *g = ws->git();
        QTRY_VERIFY(g->available());
        const QString hook = mine + u"/.git/hooks/pre-commit"_s;
        QVERIFY(writeFile(hook, "#!/bin/sh\necho 'nie dziś' >&2\nexit 1\n"));
        QFile::setPermissions(hook, QFile::permissions(hook) | QFileDevice::ExeOwner);
        QVERIFY(ws->writeFile(u"Plan.md"_s, u"- zmiana\n"_s));
        QSignalSpy finished(g, &WorkspaceGit::syncFinished);
        g->sync(QString());
        QVERIFY(g->busy());
        QCOMPARE(g->statusText(), u"Syncing with Git…"_s);
        g->sync(QString()); // already running
        QTRY_COMPARE_WITH_TIMEOUT(finished.size(), 1, 60000);
        QTest::qWait(100);
        QCOMPARE(finished.size(), 1);
#ifndef Q_OS_WIN
        QCOMPARE(finished.first().at(0).toBool(), false);
        QVERIFY2(finished.first().at(1).toString().contains(u"nie dziś"_s),
                 qPrintable(finished.first().at(1).toString()));
        QVERIFY(!g->lastOk());
#endif
        QFile::remove(hook);
        // The remote gone: committed, then the fetch fails.
        QVERIFY(git(mine, {u"remote"_s, u"set-url"_s, u"origin"_s, m_tmp.filePath(u"nie ma"_s)}) == 0);
        QString message;
        QVERIFY(!sync(g, &message));
        QVERIFY(!message.isEmpty());
        QVERIFY(!g->busy());
    }

    void withoutARemoteItCommits()
    {
        const QString folder = m_tmp.filePath(u"bez zdalnego"_s);
        QDir().mkpath(folder);
        git(folder, {u"init"_s, u"--quiet"_s});
        writeFile(folder + u"/A.md"_s, "- a\n");
        auto ws = open(folder);
        WorkspaceGit *g = ws->git();
        QTRY_VERIFY(g->available());
        QTRY_COMPARE(g->changeCount(), 1);
        QCOMPARE(g->statusText(), u"1 change(s) not committed"_s);
        QString message;
        QVERIFY2(sync(g, &message), qPrintable(message));
        QCOMPARE(gitOut(folder, {u"log"_s, u"-1"_s, u"--format=%s"_s}), u"Update 1 note(s) from Brulion"_s);
        QVERIFY2(message.contains(u"no remote"_s), qPrintable(message));
    }
};

QTEST_MAIN(TestWorkspaceGit)
#include "tst_workspace_git.moc"
