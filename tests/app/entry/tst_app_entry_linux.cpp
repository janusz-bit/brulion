// The Linux entry's start (src/app/entry/linux/linuxstart.h): --vault names the notebook (a Polish
// folder name kept in UTF-8), none or an empty one is an error; data and settings in the standard
// locations; the fonts from the folder given, its `ui` folder too, only font files.
#include "linuxstart.h"

#include "text/fonts.h"

#include <QDir>
#include <QFile>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QTest>

using namespace brulion::app;
using namespace Qt::StringLiterals;

class TestAppEntryLinux : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase() { QStandardPaths::setTestModeEnabled(true); }

    void commandLine_data()
    {
        QTest::addColumn<QStringList>("arguments");
        QTest::addColumn<QString>("notebook"); // empty: an error
        QTest::newRow("vault") << QStringList{u"brulion-atrament"_s, u"--vault"_s, u"/tmp/Zażółć notatki"_s}
                               << u"/tmp/Zażółć notatki"_s;
        QTest::newRow("after the profile")
            << QStringList{u"brulion-atrament"_s, u"--profile"_s, u"próba"_s, u"--vault"_s, u"/dom/Notatki"_s}
            << u"/dom/Notatki"_s;
        QTest::newRow("the last one") << QStringList{u"brulion-atrament"_s, u"--vault"_s, u"/a"_s, u"--vault"_s, u"/b"_s}
                                      << u"/b"_s;
        QTest::newRow("none") << QStringList{u"brulion-atrament"_s} << QString();
        QTest::newRow("no folder after it") << QStringList{u"brulion-atrament"_s, u"--vault"_s} << QString();
        QTest::newRow("the program's own name") << QStringList{u"--vault"_s, u"/tmp/n"_s} << QString();
        QTest::newRow("an empty one") << QStringList{u"brulion-atrament"_s, u"--vault"_s, QString()} << QString();
    }
    void commandLine()
    {
        QFETCH(QStringList, arguments);
        QFETCH(QString, notebook);
        const LinuxStart s = linuxStart(arguments, u"/nonexistent"_s);
        QCOMPARE(s.error.isEmpty(), !notebook.isEmpty());
        QCOMPARE(QString::fromStdString(s.start.notebook), notebook);
        if (notebook.isEmpty()) {
            QVERIFY(!s.start.loadFonts);
            return;
        }
        QCOMPARE(QString::fromStdString(s.start.dataDir), QStandardPaths::writableLocation(QStandardPaths::AppDataLocation));
        QCOMPARE(QString::fromStdString(s.start.configDir),
                 QStandardPaths::writableLocation(QStandardPaths::AppConfigLocation));
        QVERIFY(!s.start.dataDir.empty());
        QCOMPARE(QString::fromStdString(s.start.locale), QLocale::system().bcp47Name());
        QVERIFY(s.start.savedState.empty());
        // (No fonts in a folder that is not there.)
        brulion::atrament::FontCollection fonts;
        s.start.loadFonts(fonts);
        QCOMPARE(fonts.faceCount(), std::size_t(0));
    }

    // Where the fonts are: BRULION_ATRAMENT_FONTS when set; else installed beside the program
    // (<prefix>/bin/brulion-atrament → <prefix>/share/brulion/fonts) when that folder is there; else
    // the source tree's (a build run where it was built).
    void fontsFolderInOrder()
    {
        QTemporaryDir prefix;
        const QString bin = prefix.filePath(u"bin"_s);
        const QString installed = prefix.filePath(u"share/brulion/fonts"_s);
        const QString source = u"/źródła/assets/fonts"_s;
        QVERIFY(QDir().mkpath(bin));
        QCOMPARE(fontsFolder(u"/moje/czcionki"_s, bin, source), u"/moje/czcionki"_s);
        QCOMPARE(fontsFolder(QString(), bin, source), source); // (nothing installed yet)
        QVERIFY(QDir().mkpath(installed));
        QCOMPARE(QDir::cleanPath(fontsFolder(QString(), bin, source)), installed);
        QCOMPARE(fontsFolder(u"/moje/czcionki"_s, bin, source), u"/moje/czcionki"_s); // (the variable first)
    }

    // The folder's fonts and its `ui` folder's; other files and deeper folders left.
    void fontsOfTheFolder()
    {
        QTemporaryDir dir;
        const QString source = QStringLiteral(BRULION_SOURCE_DIR "/assets/fonts/");
        QVERIFY(QDir(dir.path()).mkpath(u"ui"_s));
        QVERIFY(QDir(dir.path()).mkpath(u"inne/głębiej"_s));
        QVERIFY(QFile::copy(source + u"ui/BrulionInter-Regular.ttf"_s, dir.filePath(u"ui/BrulionInter-Regular.ttf"_s)));
        QVERIFY(QFile::copy(source + u"BrulionEmoji.ttf"_s, dir.filePath(u"BrulionEmoji.ttf"_s)));
        QVERIFY(QFile::copy(source + u"ui/BrulionInter-Bold.ttf"_s, dir.filePath(u"inne/głębiej/BrulionInter-Bold.ttf"_s)));
        QFile notes(dir.filePath(u"czytaj.txt"_s));
        QVERIFY(notes.open(QIODevice::WriteOnly));
        notes.write("nie font");
        notes.close();
        const LinuxStart s = linuxStart({u"brulion-atrament"_s, u"--vault"_s, u"/tmp/n"_s}, dir.path());
        brulion::atrament::FontCollection fonts;
        s.start.loadFonts(fonts);
        QCOMPARE(fonts.faceCount(), std::size_t(2));
        QVERIFY(fonts.match(u"Brulion Inter") != brulion::atrament::kNoFace);
        QVERIFY(fonts.match(u"Brulion Emoji") != brulion::atrament::kNoFace);
    }
};

QTEST_GUILESS_MAIN(TestAppEntryLinux)
#include "tst_app_entry_linux.moc"
