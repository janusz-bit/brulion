// Programs started for the desktop's services (src/atrament/freedesktop/launch.h): a detached
// program runs with its arguments as given (no shell between), leaves no child of ours behind,
// one not on PATH is a failure; a URL goes to xdg-open (a fake one on PATH here), one that would be
// read as an option never does; the Linux platforms' openUrl is that.
#include "freedesktop/launch.h"
#include "freedesktop/loopplatform.h"

#include "testtiming.h"

#include <QDir>
#include <QFile>
#include <QTemporaryDir>
#include <QtTest>

#include <sys/wait.h>

#include <cerrno>

using namespace brulion::atrament;
using namespace brulion::atrament::freedesktop;
using namespace Qt::StringLiterals;
using brulion::test::kRoomyMs;

namespace {

QByteArray readAll(const QString &path)
{
    QFile f(path);
    return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
}

// No child of this process left, running or a zombie.
bool noChildLeft()
{
    errno = 0;
    return waitpid(-1, nullptr, WNOHANG) < 0 && errno == ECHILD;
}

// A Linux platform with no display (only openUrl is asked of it).
class NoDisplay final : public LoopPlatform {
public:
    std::unique_ptr<PlatformWindow> openWindow(const WindowOptions &) override { return nullptr; }
    void writeClipboard(std::u16string_view) override { }
    std::optional<std::u16string> readClipboard() override { return std::nullopt; }

protected:
    bool round(std::chrono::milliseconds) override { return true; }
    bool allClosed() const override { return true; }
};

} // namespace

class TestAtramentLaunch : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void init()
    {
        QVERIFY(m_dir.isValid());
        m_path = qgetenv("PATH");
        // A fake xdg-open first on PATH: its arguments, one per line, into a file.
        QFile fake(m_dir.filePath(u"xdg-open"_s));
        QVERIFY(fake.open(QIODevice::WriteOnly));
        fake.write("#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done > \"$0.args.tmp\"\n"
                   "mv \"$0.args.tmp\" \"$0.args\"\n");
        fake.close();
        QVERIFY(fake.setPermissions(QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner));
        QFile::remove(args());
        qputenv("PATH", QByteArray(QFile::encodeName(m_dir.path()) + ':' + m_path));
    }
    void cleanup() { qputenv("PATH", m_path); }

    void runsWithItsArgumentsAsGiven()
    {
        const QString out = m_dir.filePath(u"out"_s);
        // (Words a shell would split, expand or redirect: given to the program as they are.)
        const std::string word = "zażółć gęślą $HOME > `jaźń`";
        QVERIFY(startDetached({"sh", "-c", "printf '%s' \"$1\" > \"$2.tmp\" && mv \"$2.tmp\" \"$2\"", "sh", word,
                               QFile::encodeName(out).toStdString()}));
        QTRY_VERIFY_WITH_TIMEOUT(QFile::exists(out), kRoomyMs);
        QCOMPARE(readAll(out), QByteArray::fromStdString(word));
        QVERIFY(noChildLeft());
    }

    void notStartedIsFalse()
    {
        QVERIFY(!startDetached({}));
        QVERIFY(!startDetached({""}));
        QVERIFY(!startDetached({"brulion-nie-ma-takiego-programu"}));
        QVERIFY(!startDetached({m_dir.filePath(u"brak"_s).toStdString()}));
        QVERIFY(noChildLeft());
    }

    void urlGoesToXdgOpen()
    {
        const std::string url = "https://example.org/zażółć?q=a%20b&x=1";
        QVERIFY(openWithXdgOpen(url));
        QTRY_VERIFY_WITH_TIMEOUT(QFile::exists(args()), kRoomyMs);
        QCOMPARE(readAll(args()), QByteArray::fromStdString(url + "\n"));
        QVERIFY(noChildLeft());
    }

    void platformOpensThroughXdgOpen()
    {
        NoDisplay platform;
        QVERIFY(platform.openUrl("file:///tmp/Notatki%20%C5%BC%C3%B3%C5%82te"));
        QTRY_VERIFY_WITH_TIMEOUT(QFile::exists(args()), kRoomyMs);
        QCOMPARE(readAll(args()), "file:///tmp/Notatki%20%C5%BC%C3%B3%C5%82te\n"_ba);
    }

    void optionsAndEmptyNeverReachIt()
    {
        QVERIFY(!openWithXdgOpen(""));
        QVERIFY(!openWithXdgOpen("--help"));
        QVERIFY(!openWithXdgOpen("-x https://example.org"));
        QTest::qWait(200);
        QVERIFY(!QFile::exists(args()));
    }

    void noXdgOpenIsFalse()
    {
        qputenv("PATH", QFile::encodeName(m_dir.filePath(u"pusty"_s)));
        QVERIFY(!openWithXdgOpen("https://example.org"));
    }

private:
    QString args() const { return m_dir.filePath(u"xdg-open.args"_s); }
    QTemporaryDir m_dir;
    QByteArray m_path;
};

QTEST_GUILESS_MAIN(TestAtramentLaunch)
#include "tst_atrament_launch.moc"
