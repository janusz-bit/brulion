// The app's entry without Qt Quick (src/app/entry/appentry.h, docs/ATRAMENT.md "The app's entry"):
// makeApp opens the notebook (a real Workspace, no QML) and loads the platform's fonts, openApp puts
// the journal in the window — the days written in the notebook drawn by Atrament (read back from
// the window's accessibility tree); a notebook that cannot open says why. Atrament's test platform.
#include "appentry.h"

#include "text/fonts.h"
#include "ui/atrament.h"
#include "ui/testplatform.h"

#include <QDate>
#include <QDir>
#include <QFile>
#include <QTemporaryDir>
#include <QTest>

using namespace brulion::app;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;

namespace {

QString str(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

void write(const QString &path, const QByteArray &text)
{
    QVERIFY(QDir().mkpath(QFileInfo(path).path()));
    QFile f(path);
    QVERIFY(f.open(QIODevice::WriteOnly));
    f.write(text);
}

void addTestFonts(at::FontCollection &fonts)
{
    const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
    for (const char *file : {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf", "BrulionEmoji.ttf"})
        fonts.addFontFile(dir + file);
}

AppStart startIn(const QTemporaryDir &dir, int *fontLoads)
{
    AppStart start;
    start.notebook = dir.filePath(u"Notatki"_s).toStdString();
    start.dataDir = dir.filePath(u"data"_s).toStdString();
    start.configDir = dir.filePath(u"config"_s).toStdString();
    start.locale = "pl-PL";
    start.loadFonts = [fontLoads](at::FontCollection &fonts) {
        ++*fontLoads;
        addTestFonts(fonts);
    };
    return start;
}

} // namespace

class TestAppEntry : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void opensTheJournal()
    {
        QTemporaryDir dir;
        const QString yesterday = QDate::currentDate().addDays(-1).toString(Qt::ISODate);
        write(dir.filePath(u"Notatki/journals/%1.md"_s.arg(yesterday)), "- wczoraj: zażółć gęślą jaźń\n");
        int fontLoads = 0;
        auto platform = std::make_shared<at::TestPlatform>();
        AppEntry entry = makeApp(platform, startIn(dir, &fontLoads));
        QVERIFY2(entry.error.empty(), entry.error.c_str());
        QVERIFY(entry.app);
        QCOMPARE(fontLoads, 1);

        at::TestWindow &window = platform->newWindow({800, 600}, 1);
        const OpenedApp opened = openApp(entry, window);
        QVERIFY(opened.window);
        QVERIFY(opened.saveState);
        opened.window->setAccessibilityEnabled(true);
        // (The notebook's days come as the Workspace lists them: Qt's events, then a frame.)
        QString tree;
        QTRY_VERIFY2_WITH_TIMEOUT((window.settle(), window.draw(), tree = str(opened.window->accessibilityTree().dump()),
                                   tree.contains(u"zażółć gęślą jaźń")),
                                  qPrintable(tree), 10000);
        QVERIFY(window.framesPresented() > 0);
    }

    // The notebook's folder is a file: nothing opens, the error says so.
    void notebookThatCannotOpen()
    {
        QTemporaryDir dir;
        write(dir.filePath(u"Notatki"_s), "nie folder");
        int fontLoads = 0;
        AppEntry entry = makeApp(std::make_shared<at::TestPlatform>(), startIn(dir, &fontLoads));
        QVERIFY(!entry.error.empty());
        QVERIFY(!entry.state);
    }
};

QTEST_GUILESS_MAIN(TestAppEntry)
#include "tst_app_entry.moc"
