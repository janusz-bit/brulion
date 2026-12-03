// The app's entry without Qt Quick (src/app/entry/appentry.h, docs/ATRAMENT.md "The app's entry"):
// makeApp opens the notebook (a real Workspace, no QML) and loads the platform's fonts, openApp puts
// the journal in the window — the days written in the notebook drawn by Atrament (read back from
// the window's accessibility tree); a notebook that cannot open says why. Atrament's test platform.
#include "appentry.h"
#include "clipboard.h"
#include "editorhost.h"
#include "openurl.h"
#include "pagecontroller.h"
#include "picturecodec.h"

#include "text/fonts.h"
#include "ui/atrament.h"
#include "ui/testplatform.h"

#include <QBuffer>
#include <QDate>
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMimeData>
#include <QScopeGuard>
#include <QTemporaryDir>
#include <QTest>
#include <QTranslator>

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

    // The app's state across a process's end (Android's onSaveInstanceState): the journal's place —
    // the day at the top and how far into it — given back by saveState and restored from
    // AppStart::savedState once the notebook's days are listed.
    void savedStateRestoresTheJournalsPlace()
    {
        QTemporaryDir dir;
        for (int d = 1; d <= 12; ++d) {
            QByteArray note;
            for (int b = 0; b < 20; ++b)
                note += "- dzień " + QByteArray::number(d) + ", blok " + QByteArray::number(b) + ": zażółć gęślą jaźń\n";
            write(dir.filePath(u"Notatki/journals/%1.md"_s.arg(QDate::currentDate().addDays(-d).toString(Qt::ISODate))),
                  note);
        }
        int fontLoads = 0;
        std::string saved;
        {
            auto platform = std::make_shared<at::TestPlatform>();
            AppEntry entry = makeApp(platform, startIn(dir, &fontLoads));
            at::TestWindow &window = platform->newWindow({600, 500}, 1);
            const OpenedApp opened = openApp(entry, window);
            opened.window->setAccessibilityEnabled(true);
            QTRY_VERIFY_WITH_TIMEOUT((window.settle(), window.draw(), str(opened.window->accessibilityTree().dump()).contains(u"dzień 1,")), 10000);
            for (int i = 0; i < 40; ++i)
                window.simulateScroll({300, 250}, {0, 400});
            window.settle();
            saved = opened.saveState();
            QVERIFY(!saved.empty());
        }
        // A day down the stream, not today nor the stream's start.
        const QString day = QJsonDocument::fromJson(QByteArray::fromStdString(saved)).object().value(u"date"_s).toString();
        QVERIFY2(!day.isEmpty() && day != QDate::currentDate().toString(Qt::ISODate), saved.c_str());
        // Started again with it: the same place, once the days are there.
        AppStart again = startIn(dir, &fontLoads);
        again.savedState = saved;
        auto platform = std::make_shared<at::TestPlatform>();
        AppEntry entry = makeApp(platform, std::move(again));
        at::TestWindow &window = platform->newWindow({600, 500}, 1);
        const OpenedApp opened = openApp(entry, window);
        // (The same day and px into it; the block at the top is told too once a frame found it.)
        const auto place = [](const std::string &state) {
            const QJsonObject o = QJsonDocument::fromJson(QByteArray::fromStdString(state)).object();
            return std::pair{o.value(u"date"_s).toString(), o.value(u"offset"_s).toInt()};
        };
        QTRY_COMPARE_WITH_TIMEOUT((window.settle(), place(opened.saveState())), place(saved), 10000);
    }

    // Today's place (the stream's first day, row 0) is restored too; a day listed only after the
    // user scrolled is not jumped to (theirs wins).
    void savedTodayAndAUserFirst()
    {
        QTemporaryDir dir;
        const auto longDay = [](const QByteArray &name) {
            QByteArray note;
            for (int b = 0; b < 40; ++b)
                note += "- " + name + ", blok " + QByteArray::number(b) + ": zażółć gęślą jaźń\n";
            return note;
        };
        const QString today = QDate::currentDate().toString(Qt::ISODate);
        write(dir.filePath(u"Notatki/journals/%1.md"_s.arg(today)), longDay("dziś"));
        for (int d = 1; d <= 4; ++d)
            write(dir.filePath(u"Notatki/journals/%1.md"_s.arg(QDate::currentDate().addDays(-d).toString(Qt::ISODate))),
                  longDay("dzień " + QByteArray::number(d)));
        int fontLoads = 0;
        {
            AppStart start = startIn(dir, &fontLoads);
            start.savedState = QJsonDocument(QJsonObject{{u"view"_s, u"journal"_s}, {u"date"_s, today}, {u"offset"_s, 300}})
                                       .toJson(QJsonDocument::Compact)
                                       .toStdString();
            auto platform = std::make_shared<at::TestPlatform>();
            AppEntry entry = makeApp(platform, std::move(start));
            at::TestWindow &window = platform->newWindow({600, 500}, 1);
            const OpenedApp opened = openApp(entry, window);
            QTRY_VERIFY_WITH_TIMEOUT((window.settle(), QString::fromStdString(opened.saveState()).contains(today)), 10000);
        }
        // A day not there yet: the user scrolls, then it comes.
        const QString later = QDate::currentDate().addDays(-9).toString(Qt::ISODate);
        AppStart start = startIn(dir, &fontLoads);
        start.savedState = QJsonDocument(QJsonObject{{u"view"_s, u"journal"_s}, {u"date"_s, later}, {u"offset"_s, 0}})
                                   .toJson(QJsonDocument::Compact)
                                   .toStdString();
        auto platform = std::make_shared<at::TestPlatform>();
        AppEntry entry = makeApp(platform, std::move(start));
        at::TestWindow &window = platform->newWindow({600, 500}, 1);
        const OpenedApp opened = openApp(entry, window);
        QTRY_VERIFY_WITH_TIMEOUT((window.settle(), window.simulateScroll({300, 250}, {0, 200}),
                                  !QString::fromStdString(opened.saveState()).contains(u"\"date\":\"\""_s)),
                                 10000);
        const std::string mine = opened.saveState();
        write(dir.filePath(u"Notatki/journals/%1.md"_s.arg(later)), longDay("później"));
        QTest::qWait(2000); // (the Workspace notices the file and lists the day)
        window.settle();
        QVERIFY2(!QString::fromStdString(opened.saveState()).contains(later), opened.saveState().c_str());
        QCOMPARE(opened.saveState(), mine);
        // (It was listed: at the stream's end.)
        opened.window->setAccessibilityEnabled(true);
        QTRY_VERIFY_WITH_TIMEOUT((window.simulateScroll({300, 250}, {0, 2000}), window.draw(),
                                  str(opened.window->accessibilityTree().dump()).contains(u"później")),
                                 10000);
    }

    // A place deep in a long day (a phone's narrow window: its blocks wrap) comes back there once the
    // day's note is read and measured — not the day below it (the Android stream's report: the next
    // day at the top when the offset was most of the day's height).
    void savedPlaceDeepInADayHolds()
    {
        QTemporaryDir dir;
        const QString today = QDate::currentDate().toString(Qt::ISODate);
        QByteArray note;
        for (int b = 0; b < 40; ++b)
            note += "- dziś, blok " + QByteArray::number(b) + ": zażółć gęślą jaźń, a potem jeszcze trochę tekstu\n";
        write(dir.filePath(u"Notatki/journals/%1.md"_s.arg(today)), note);
        for (int d = 1; d <= 3; ++d)
            write(dir.filePath(u"Notatki/journals/%1.md"_s.arg(QDate::currentDate().addDays(-d).toString(Qt::ISODate))),
                  "- inny dzień " + QByteArray::number(d) + "\n");
        int fontLoads = 0;
        // The topmost text shown (a day's block or its heading).
        const auto topText = [](at::TestWindow &window, at::Window *w) {
            window.settle();
            window.draw();
            QString top;
            float y = 1e9f;
            for (const at::AccessibilityNode *n : w->accessibilityTree().nodes())
                if (n->role == at::Role::Text && n->bounds.origin.y >= 0 && n->bounds.origin.y < y) {
                    y = n->bounds.origin.y;
                    top = str(n->name);
                }
            return top;
        };
        std::string saved;
        QString shown;
        {
            auto platform = std::make_shared<at::TestPlatform>();
            AppEntry entry = makeApp(platform, startIn(dir, &fontLoads));
            at::TestWindow &window = platform->newWindow({360, 640}, 1);
            const OpenedApp opened = openApp(entry, window);
            opened.window->setAccessibilityEnabled(true);
            QTRY_VERIFY_WITH_TIMEOUT(topText(window, opened.window).contains(u"dziś, blok"), 10000);
            // Down most of today, in small steps.
            for (int i = 0; i < 60 && !topText(window, opened.window).contains(u"blok 3"); ++i)
                window.simulateScroll({180, 320}, {0, 40});
            saved = opened.saveState();
            shown = topText(window, opened.window);
        }
        QVERIFY2(QString::fromStdString(saved).contains(today), saved.c_str());
        QVERIFY2(shown.contains(u"dziś, blok 3"), qPrintable(shown));
        AppStart again = startIn(dir, &fontLoads);
        again.savedState = saved;
        auto platform = std::make_shared<at::TestPlatform>();
        AppEntry entry = makeApp(platform, std::move(again));
        // (As a phone's view starts: its window sized only after the app opened in it.)
        at::TestWindow &window = platform->newWindow({1, 1}, 1);
        const OpenedApp opened = openApp(entry, window);
        opened.window->setAccessibilityEnabled(true);
        window.settle();
        window.resize({360, 640});
        QTRY_VERIFY_WITH_TIMEOUT(!topText(window, opened.window).isEmpty(), 10000);
        QTest::qWait(300); // (the note read, its rows measured)
        const auto place = [](const std::string &state) {
            const QJsonObject o = QJsonDocument::fromJson(QByteArray::fromStdString(state)).object();
            return std::pair{o.value(u"date"_s).toString(), o.value(u"offset"_s).toInt()};
        };
        QCOMPARE(place(opened.saveState()), place(saved));
        QVERIFY2(saved.find("\"block\"") != std::string::npos, saved.c_str()); // (kept by block too)
        QCOMPARE(topText(window, opened.window), shown);
    }

    // A saved state the app cannot use (broken, another kind, a day no longer listed): the journal
    // opens at today as without one.
    void unusableSavedState_data()
    {
        QTest::addColumn<QByteArray>("saved");
        QTest::newRow("not JSON") << QByteArray("{zażółć");
        QTest::newRow("another view") << QByteArray(R"({"view":"page","date":"%YESTERDAY%","offset":10})");
        QTest::newRow("a day not listed") << QByteArray(R"({"view":"journal","date":"1999-01-01","offset":50})");
        QTest::newRow("no date") << QByteArray(R"({"view":"journal","offset":50})");
    }
    void unusableSavedState()
    {
        QFETCH(QByteArray, saved);
        saved.replace("%YESTERDAY%", QDate::currentDate().addDays(-1).toString(Qt::ISODate).toUtf8());
        QTemporaryDir dir;
        // (Long enough to scroll: a place restored would show.)
        QByteArray note;
        for (int b = 0; b < 40; ++b)
            note += "- wczoraj, blok " + QByteArray::number(b) + ": zażółć\n";
        write(dir.filePath(u"Notatki/journals/%1.md"_s.arg(QDate::currentDate().addDays(-1).toString(Qt::ISODate))),
              note);
        int fontLoads = 0;
        AppStart start = startIn(dir, &fontLoads);
        start.savedState = saved.toStdString();
        auto platform = std::make_shared<at::TestPlatform>();
        AppEntry entry = makeApp(platform, std::move(start));
        at::TestWindow &window = platform->newWindow({600, 500}, 1);
        const OpenedApp opened = openApp(entry, window);
        opened.window->setAccessibilityEnabled(true);
        QTRY_VERIFY_WITH_TIMEOUT((window.settle(), window.draw(), str(opened.window->accessibilityTree().dump()).contains(u"wczoraj")), 10000);
        // (At the top: the stream's start, today's day — also once the queued listing's handlers ran.)
        QTest::qWait(100);
        window.settle();
        QCOMPARE(opened.saveState(), std::string(R"({"date":"","offset":0,"view":"journal"})"));
    }

    // The journal's words as the Qt app's (ContentJournalDay's, translated: Polish here) and for the
    // device — a touch-first one taps (AppStart::touch), a desktop clicks —; the days' long dates in
    // the app's language.
    void wordsForTheDeviceAndLanguage_data()
    {
        QTest::addColumn<bool>("touch");
        QTest::addColumn<QString>("prompt");
        QTest::newRow("desktop") << false << u"Co dziś w planach? Kliknij, aby zacząć pisać."_s;
        QTest::newRow("touch") << true << u"Co dziś w planach? Stuknij, aby zacząć pisać."_s;
    }
    void wordsForTheDeviceAndLanguage()
    {
        QFETCH(bool, touch);
        QFETCH(QString, prompt);
        QTranslator polish;
        QVERIFY(polish.load(QStringLiteral(BRULION_APP_BINARY_DIR "/brulion_pl.qm")));
        QCoreApplication::installTranslator(&polish);
        const auto uninstall = qScopeGuard([&] { QCoreApplication::removeTranslator(&polish); });
        QTemporaryDir dir;
        const QDate yesterday = QDate::currentDate().addDays(-1);
        write(dir.filePath(u"Notatki/journals/%1.md"_s.arg(yesterday.toString(Qt::ISODate))), "- wczoraj\n");
        int fontLoads = 0;
        AppStart start = startIn(dir, &fontLoads);
        start.touch = touch;
        auto platform = std::make_shared<at::TestPlatform>();
        AppEntry entry = makeApp(platform, std::move(start));
        at::TestWindow &window = platform->newWindow({600, 500}, 1);
        const OpenedApp opened = openApp(entry, window);
        opened.window->setAccessibilityEnabled(true);
        QString tree;
        QTRY_VERIFY2_WITH_TIMEOUT((window.settle(), window.draw(), tree = str(opened.window->accessibilityTree().dump()),
                                   tree.contains(u"wczoraj")),
                                  qPrintable(tree), 10000);
        QVERIFY2(tree.contains(prompt), qPrintable(tree));
        QVERIFY2(tree.contains(u"Otwórz jako stronę"_s), qPrintable(tree));
        QVERIFY2(tree.contains(QLocale(u"pl"_s).standaloneDayName(yesterday.dayOfWeek()), Qt::CaseInsensitive)
                         || tree.contains(QLocale(u"pl"_s).dayName(yesterday.dayOfWeek()), Qt::CaseInsensitive),
                 qPrintable(tree));
    }

    // The editor's clipboard under a QCoreApplication (the entry's: no QtGui application): nothing
    // copied, nothing pasted, no picture — and no QGuiApplication assumed (UBSan's downcast).
    void clipboardWithoutAGuiApplication()
    {
        QVERIFY(!qobject_cast<QGuiApplication *>(QCoreApplication::instance()));
        brulion::editor::PageController page;
        QVERIFY(!page.copyText(u"zażółć gęślą jaźń"_s).value(u"ok"_s).toBool());
        QVERIFY(!page.clipboardHasImage());
        QVERIFY(page.copySelection().value(u"text"_s).toString().isEmpty());
    }

    // The journal's text column as the Qt app's (BlockEditor's rule, textColumn): a phone's keeps a
    // margin from the screen's edges, a wide window's is centred at the measure.
    void journalColumnFollowsTheWindow()
    {
        QTemporaryDir dir;
        write(dir.filePath(u"Notatki/journals/%1.md"_s.arg(QDate::currentDate().addDays(-1).toString(Qt::ISODate))),
              "- wczoraj: zażółć\n");
        int fontLoads = 0;
        auto platform = std::make_shared<at::TestPlatform>();
        AppEntry entry = makeApp(platform, startIn(dir, &fontLoads));
        at::TestWindow &window = platform->newWindow({360, 700}, 1);
        const OpenedApp opened = openApp(entry, window);
        opened.window->setAccessibilityEnabled(true);
        const auto textX = [&]() -> float {
            window.settle();
            window.draw();
            const at::AccessibilityTree &tree = opened.window->accessibilityTree();
            for (const at::AccessibilityNode *n : tree.nodes())
                if (n->name.find(u"wczoraj: zażółć") != std::u16string_view::npos && n->role == at::Role::Text)
                    return n->bounds.origin.x;
            return -1;
        };
        float x = -1;
        QTRY_VERIFY_WITH_TIMEOUT((x = textX()) >= 0, 10000);
        // A phone: 12 px from the edge, the gutter after it.
        QVERIFY2(x >= 12 + 16 && x < 80, qPrintable(QString::number(x))); // (16: the gutter)
        window.resize({1600, 700});
        x = textX();
        // A wide window: the column at (1600 − 680) / 2.
        QVERIFY2(x > 460 && x < 540, qPrintable(QString::number(x)));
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

    // The app's clipboard (platform/clipboard.h) while the entry lives: the platform's, carrying
    // text — what the app set given back as it was (its HTML too) while the system holds its text,
    // the system's own text read when asked, the selection apart; none once the entry is gone.
    void clipboardIsThePlatforms()
    {
        QTemporaryDir dir;
        int fontLoads = 0;
        auto platform = std::make_shared<at::TestPlatform>();
        {
            AppEntry entry = makeApp(platform, startIn(dir, &fontLoads));
            QVERIFY2(entry.error.empty(), entry.error.c_str());
            brulion::platform::Clipboard *clipboard = brulion::platform::clipboard();
            QVERIFY(clipboard);
            auto *data = new QMimeData;
            data->setText(u"- zażółć gęślą jaźń"_s);
            data->setHtml(u"<ul><li>zażółć gęślą jaźń</li></ul>"_s);
            clipboard->setMimeData(data);
            QCOMPARE(platform->readClipboard(), std::optional<std::u16string>(u"- zażółć gęślą jaźń"));
            QCOMPARE(clipboard->mimeData(), data); // (the editor's own copy: its HTML kept)
            platform->writeClipboard(u"z innej aplikacji");
            QCOMPARE(clipboard->text(), u"z innej aplikacji"_s);
            clipboard->setText(u"środkowy klik"_s, brulion::platform::Clipboard::Mode::Selection);
            QCOMPARE(platform->readPrimarySelection(), std::optional<std::u16string>(u"środkowy klik"));
            QCOMPARE(clipboard->text(), u"z innej aplikacji"_s);
            QVERIFY(clipboard->imagePng().isEmpty()); // (text only: no picture to paste)
        }
        QVERIFY(!brulion::platform::clipboard());
    }

    // Pictures decoded by the platform's decoders while the entry lives (platform/picturecodec.h),
    // written as PNG (no JPEG yet), formats as the platform says; none once it is gone.
    void picturesThroughThePlatform()
    {
        QTemporaryDir dir;
        int fontLoads = 0;
        auto platform = std::make_shared<at::TestPlatform>();
        platform->setDecodedFormats({"png", "webp"});
        platform->setDecoder([](std::span<const std::uint8_t> bytes, int maxSide) -> std::optional<at::DecodedImage> {
            if (bytes.size() != 3)
                return std::nullopt;
            const int side = maxSide > 0 ? std::min(maxSide, 4) : 4;
            return at::DecodedImage{side, 1, std::vector<std::uint8_t>(std::size_t(side) * 4, 255)};
        });
        {
            AppEntry entry = makeApp(platform, startIn(dir, &fontLoads));
            QVERIFY2(entry.error.empty(), entry.error.c_str());
            const std::shared_ptr<brulion::platform::PictureCodec> codec = brulion::platform::pictureCodec();
            QVERIFY(codec);
            QVERIFY(codec->canDecode("PNG") && codec->canDecode("webp") && !codec->canDecode("heic"));
            const brulion::util::Pixels pixels = codec->decode("abc", "png", 2);
            QCOMPARE(pixels.width, 2);
            QCOMPARE(pixels.height, 1);
            QVERIFY(codec->decode("not a picture", "png", 0).isNull());
            const QByteArray png = codec->encode(pixels, "png");
            QVERIFY(png.startsWith("\x89PNG"));
            QVERIFY(codec->encode(pixels, "jpeg", 85).isEmpty());
            // An SVG's size by Atrament's reader.
            QByteArray svg("<svg xmlns=\"http:\x2f\x2fwww.w3.org/2000/svg\" width=\"120\" height=\"45\"/>");
            QBuffer buffer(&svg);
            buffer.open(QIODevice::ReadOnly);
            QCOMPARE(codec->size(&buffer, "svg"), QSize(120, 45));
            QCOMPARE(buffer.pos(), 0);
        }
        QVERIFY(!brulion::platform::pictureCodec());
    }

    // Links and folders go to the platform's apps while the entry lives (platform/openurl.h), as
    // encoded URLs; none once it is gone.
    void urlsOpenThroughThePlatform()
    {
        QTemporaryDir dir;
        int fontLoads = 0;
        auto platform = std::make_shared<at::TestPlatform>();
        {
            AppEntry entry = makeApp(platform, startIn(dir, &fontLoads));
            QVERIFY2(entry.error.empty(), entry.error.c_str());
            QVERIFY(brulion::platform::openUrl(QUrl(u"https://pl.wikipedia.org/wiki/Żółw"_s)));
            QVERIFY(brulion::platform::openUrl(QUrl::fromLocalFile(u"/home/u/Notatki/kopie zapasowe"_s)));
            platform->setOpensUrls(false);
            QVERIFY(!brulion::platform::openUrl(QUrl(u"mailto:jan@example.org"_s)));
            const std::vector<std::string> expected{"https://pl.wikipedia.org/wiki/%C5%BB%C3%B3%C5%82w",
                                                    "file:///home/u/Notatki/kopie%20zapasowe",
                                                    "mailto:jan@example.org"};
            QVERIFY(platform->openedUrls() == expected);
        }
        QVERIFY(!brulion::platform::openUrl(QUrl(u"https://example.org"_s)));
        QCOMPARE(platform->openedUrls().size(), std::size_t(3));
    }
};

QTEST_GUILESS_MAIN(TestAppEntry)
#include "tst_app_entry.moc"
