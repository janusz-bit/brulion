// M4's gate on Linux (docs/ATRAMENT.md "M4's gate … split"): the app's entry (brulion-atrament:
// makeApp / openApp), its window open on a headless sway, maps neither libQt6Gui nor libQt6Quick
// (read from its /proc/<pid>/maps), and SIGTERM ends it cleanly. No libQt6Quick is required (cut
// 2026-11-30); libQt6Gui is an expected failure until the core's QtGui users are cut (E5), as on the
// Android emulator (ATRAMENT_M4_GATE=enforce, or a build with BRULION_ATRAMENT_APP, makes it one).
#include "headlesssway.h"

#include <QDate>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QFileInfo>
#include <QProcess>
#include <QRegularExpression>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;
using brulion::atrament::wayland::test::HeadlessSway;
using brulion::atrament::wayland::test::VirtualSeat;

namespace {

// The libraries of Qt's GUI and Qt Quick a process's maps (/proc/<pid>/maps) name, each once, by
// file name (libQt6Gui.so.6, libQt6QuickControls2.so.6…).
QStringList guiLibraries(const QByteArray &maps)
{
    QStringList out;
    for (const QByteArray &line : maps.split('\n')) {
        const qsizetype slash = line.lastIndexOf('/');
        if (slash < 0)
            continue;
        const QString name = QString::fromLocal8Bit(line.mid(slash + 1));
        if ((name.startsWith(u"libQt6Gui.") || name.startsWith(u"libQt6Quick")) && !out.contains(name))
            out << name;
    }
    return out;
}

bool enforced()
{
#ifdef BRULION_ATRAMENT_APP
    return true;
#else
    return qgetenv("ATRAMENT_M4_GATE") == "enforce";
#endif
}


// brulion-atrament run on a headless sway with a notebook and XDG folders of its own.
struct EntryRun {
    HeadlessSway sway;
    QTemporaryDir home;
    QProcess app;
    QByteArray output;

    ~EntryRun()
    {
        if (app.state() != QProcess::NotRunning) {
            app.kill();
            app.waitForFinished();
        }
    }
    QString dayPath(QDate date) const
    {
        return home.filePath(u"Notatki/journals/%1.md"_s.arg(date.toString(Qt::ISODate)));
    }
    bool writeDay(QDate date, const QByteArray &note)
    {
        QFile f(dayPath(date));
        return QDir().mkpath(QFileInfo(f).path()) && f.open(QIODevice::WriteOnly) && f.write(note) == note.size();
    }
    // Started, its window shown on the compositor (by its desktop id).
    bool start()
    {
        QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
        for (const char *name : {"DISPLAY", "AT_SPI_BUS_ADDRESS", "DBUS_SESSION_BUS_ADDRESS", "BRULION_PROFILE"})
            env.remove(QString::fromLatin1(name));
        env.insert(u"XDG_RUNTIME_DIR"_s, QFileInfo(QString::fromLocal8Bit(sway.socket())).path());
        env.insert(u"WAYLAND_DISPLAY"_s, QString::fromLocal8Bit(sway.socket()));
        env.insert(u"HOME"_s, home.path());
        for (const auto &[name, dir] : {std::pair{"XDG_CONFIG_HOME", "config"}, {"XDG_DATA_HOME", "data"},
                                        {"XDG_CACHE_HOME", "cache"}, {"XDG_STATE_HOME", "state"}}) {
            QDir(home.path()).mkpath(QString::fromLatin1(dir));
            env.insert(QString::fromLatin1(name), home.filePath(QString::fromLatin1(dir)));
        }
        app.setProcessEnvironment(env);
        app.setProcessChannelMode(QProcess::MergedChannels);
        app.start(QStringLiteral(BRULION_APP), {u"--profile"_s, u"m4gate"_s, u"--vault"_s, home.filePath(u"Notatki"_s)});
        if (!app.waitForStarted())
            return false;
        QElapsedTimer t;
        t.start();
        while (t.elapsed() < 60000 && app.state() == QProcess::Running) {
            if (sway.windowRect(u"io.github.januszbit.brulion"_s)) // (its .desktop file's name)
                return true;
            QTest::qWait(100);
        }
        return false;
    }
    // Ended as a session ends it (SIGTERM): cleanly, code 0 (the notebook's writes done).
    bool terminate()
    {
        app.terminate();
        const bool ended = app.waitForFinished(30000);
        return ended && app.exitStatus() == QProcess::NormalExit && app.exitCode() == 0;
    }
    QByteArray said()
    {
        output += app.readAll();
        return output.right(4000);
    }
};

} // namespace

class TestAtramentM4Gate : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void guiLibrariesOfMaps_data()
    {
        QTest::addColumn<QByteArray>("maps");
        QTest::addColumn<QStringList>("libraries");
        const QByteArray core = "7f1c00000000-7f1c00100000 r-xp 00000000 00:1f 123 /nix/store/abc-qtbase/lib/libQt6Core.so.6.12.0\n";
        const QByteArray gui = "7f1d00000000-7f1d00100000 r--p 00000000 00:1f 124 /nix/store/abc-qtbase/lib/libQt6Gui.so.6.12.0\n";
        const QByteArray quick = "7f1e00000000-7f1e00100000 r-xp 00000000 00:1f 125 /nix/store/d-qtdecl/lib/libQt6Quick.so.6\n";
        const QByteArray controls = "7f1f00000000-7f1f00100000 r-xp 00000000 00:1f 126 /nix/store/d-qtdecl/lib/libQt6QuickControls2.so.6\n";
        const QByteArray anonymous = "7ffd00000000-7ffd00021000 rw-p 00000000 00:00 0 [stack]\n7f2000000000-7f2000001000 rw-p 00000000 00:00 0\n";
        QTest::newRow("the core alone") << core + anonymous << QStringList{};
        QTest::newRow("gui, mapped twice") << core + gui + gui << QStringList{u"libQt6Gui.so.6.12.0"_s};
        QTest::newRow("quick and its controls") << quick + controls << QStringList{u"libQt6Quick.so.6"_s, u"libQt6QuickControls2.so.6"_s};
        QTest::newRow("a folder named like it") << QByteArray("1-2 r--p 0 0:0 1 /tmp/libQt6Gui.d/notes ąę.md\n") << QStringList{};
        QTest::newRow("empty") << QByteArray() << QStringList{};
        QTest::newRow("no newline at the end") << gui.chopped(1) << QStringList{u"libQt6Gui.so.6.12.0"_s};
    }
    void guiLibrariesOfMaps()
    {
        QFETCH(QByteArray, maps);
        QFETCH(QStringList, libraries);
        QCOMPARE(guiLibraries(maps), libraries);
    }

    // The app with a notebook of its own (fresh XDG folders: never the user's profile), its window
    // on the compositor: what its process mapped then.
    void appMapsNoQtGuiOrQuick()
    {
        if (!HeadlessSway::available())
            QSKIP("no sway on PATH (nix shell nixpkgs#sway)");
        EntryRun run;
        QVERIFY2(run.sway.start(), run.sway.log().constData());
        QVERIFY(run.writeDay(QDate::currentDate(), "- dzień próbny: zażółć gęślą jaźń\n"));
        QVERIFY2(run.start(), run.said().constData());

        QFile maps(u"/proc/%1/maps"_s.arg(run.app.processId()));
        QVERIFY(maps.open(QIODevice::ReadOnly));
        const QStringList loaded = guiLibraries(maps.readAll());
        qInfo("%s mapped: %s", BRULION_APP, loaded.isEmpty() ? "no QtGui / QtQuick" : qPrintable(loaded.join(u", ")));
        const QStringList quick = loaded.filter(QRegularExpression(u"^libQt6Quick"_s));
        const QStringList gui = loaded.filter(QRegularExpression(u"^libQt6Gui\\."_s));
        QVERIFY2(run.terminate(), run.said().constData());
        // No Qt Quick, for good (E1–E4 cut it, 2026-11-30): nothing may bring it back.
        QVERIFY2(quick.isEmpty(), qPrintable(quick.join(u", ")));
        // QtGui until E5 (the lead's): QImage, QColor and QTextDocument in the core (paperdoc, the
        // picture cache, the looks). (PDFs are PDFium's since 2026-11-30: poppler-qt6 is gone.)
        if (!enforced())
            QEXPECT_FAIL("", "QtGui stays until M4's edge E5 (QImage, QColor, QTextDocument)", Abort);
        QVERIFY2(gui.isEmpty(), qPrintable(gui.join(u", ")));
    }

    // The entry end to end on Wayland: a click on today's prompt begins the day, an input method's
    // Polish text (input-method-v2, as fcitx5 gives it) is written into it, and the notebook's file
    // has it once SIGTERM ended the app (its writes done).
    void typingThroughTheEntryReachesTheNote()
    {
        if (!HeadlessSway::available())
            QSKIP("no sway on PATH (nix shell nixpkgs#sway)");
        EntryRun run;
        QVERIFY2(run.sway.start(), run.sway.log().constData());
        QVERIFY(run.writeDay(QDate::currentDate().addDays(-1), "- wczoraj\n"));
        QVERIFY2(run.start(), run.said().constData());
        VirtualSeat seat(run.sway.socket());
        QVERIFY(seat.ok());
        // Today's prompt: under the day's heading in the text column (where exactly: the look's) —
        // clicked down the column until a text input takes the input method.
        const auto imOn = [&] {
            for (int i = 0; i < 20; ++i) {
                seat.sync();
                if (seat.imActive())
                    return true;
                QTest::qWait(25);
            }
            return false;
        };
        bool editing = false;
        for (int y = 60; y < 400 && !editing; y += 20) {
            seat.click({500, double(y)});
            editing = imOn();
        }
        QVERIFY2(editing, run.said().constData());
        seat.commitString(u"Dziś: zażółć gęślą jaźń"_s);
        seat.commitIm();
        seat.sync();
        QTest::qWait(300);
        QVERIFY2(run.terminate(), run.said().constData());
        QFile today(run.dayPath(QDate::currentDate()));
        QVERIFY2(today.open(QIODevice::ReadOnly), qPrintable(today.fileName()));
        const QString text = QString::fromUtf8(today.readAll());
        QVERIFY2(text.contains(u"Dziś: zażółć gęślą jaźń"), qPrintable(text));
    }
};

QTEST_GUILESS_MAIN(TestAtramentM4Gate)
#include "tst_atrament_m4gate.moc"
