// Golden screenshots of the new look (docs/REDESIGN.md "Stage 5", DESIGN.md "Nocny 2"): the real
// app (BRULION_BIN) with the sample notebook and `--new-look` takes a screenshot of the journal, a
// page and Settings → Appearance on the desktop and the phone, light and dark, and of Settings,
// Tasks (also in the old look, which stays as it was while the new one is a setting), Search (a
// query's results), the command palette and its switcher, and the extensions' pages (the habits,
// the flashcards) drawn by Atrament (`--atrament-views`, the default where it is built); each is
// compared, shrunk to an eighth of its size, with its golden in tests/data/goldens/newlook. Shrinking keeps
// what the look is — the layers, the colours, where things are — and drops what differs between
// machines (the font rasteriser's hinting, a caret's blink): a token or layout change fails, a
// different FreeType does not.
//
//   BRULION_UPDATE_GOLDENS=1 ctest -R tst_shell_newlook_goldens   # writes the goldens again
//
// A failed shot leaves the app's picture, its small one and the golden side by side in the
// test's work directory (BRULION_GOLDENS_WORK) for review.
#include <QDir>
#include <QFile>
#include <QImage>
#include <QProcess>
#include <QTemporaryDir>
#include <QTest>

#include <algorithm>
#include <cmath>
#include <cstdlib>

using namespace Qt::StringLiterals;

namespace {

/// The shrunk picture's scale: 1280 × 800 → 160 × 100, 412 × 915 → 52 × 114.
constexpr int kShrink = 8;
/// A pixel differs when a channel moved by more than this (0 … 255).
constexpr int kPixelTolerance = 40;

struct Difference {
    double mean = 0;     ///< mean absolute channel difference, 0 … 255
    double changed = 0;  ///< the share of pixels that differ, 0 … 1
};

Difference compare(const QImage &a, const QImage &b)
{
    Difference d;
    if (a.size() != b.size() || a.isNull())
        return {255, 1};
    qint64 sum = 0;
    qint64 changed = 0;
    for (int y = 0; y < a.height(); ++y) {
        const auto *pa = reinterpret_cast<const QRgb *>(a.constScanLine(y));
        const auto *pb = reinterpret_cast<const QRgb *>(b.constScanLine(y));
        for (int x = 0; x < a.width(); ++x) {
            const int dr = std::abs(qRed(pa[x]) - qRed(pb[x]));
            const int dg = std::abs(qGreen(pa[x]) - qGreen(pb[x]));
            const int db = std::abs(qBlue(pa[x]) - qBlue(pb[x]));
            sum += dr + dg + db;
            if (std::max({dr, dg, db}) > kPixelTolerance)
                ++changed;
        }
    }
    const double pixels = double(a.width()) * a.height();
    d.mean = sum / (pixels * 3);
    d.changed = changed / pixels;
    return d;
}

} // namespace

class TestNewLookGoldens : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void initTestCase();
    void shot_data();
    void shot();

private:
    QImage take(const QString &route, QStringList extra, int delay, const QString &file, QString *why);

    QString m_bin;
    QString m_goldens;
    QString m_work;
    bool m_update = false;
};

void TestNewLookGoldens::initTestCase()
{
    m_bin = qEnvironmentVariable("BRULION_BIN");
    if (m_bin.isEmpty() || !QFileInfo::exists(m_bin))
        QSKIP("BRULION_BIN does not name the app");
    m_goldens = QStringLiteral(BRULION_TEST_DATA "/goldens/newlook");
    m_work = qEnvironmentVariable("BRULION_GOLDENS_WORK", QDir::tempPath() + u"/brulion-newlook-goldens"_s);
    QDir(m_work).removeRecursively();
    QVERIFY(QDir().mkpath(m_work));
    m_update = qEnvironmentVariableIsSet("BRULION_UPDATE_GOLDENS");
    if (m_update)
        QVERIFY(QDir().mkpath(m_goldens));
}

void TestNewLookGoldens::shot_data()
{
    QTest::addColumn<QString>("route");
    QTest::addColumn<QStringList>("extra");
    const QString journals = u"journals"_s;
    const QString page = uR"({"view":"page","path":"Projekty/Remont mieszkania.md"})"_s;
    const QString appearance = uR"({"view":"settings","section":"appearance"})"_s;
    const QStringList desktop{u"--size"_s, u"1280x800"_s};
    const QStringList phone{u"--size"_s, u"412x915"_s, u"--touch"_s};
    for (const QString &theme : {u"dark"_s, u"light"_s}) {
        const QStringList mode{u"--theme"_s, theme};
        QTest::addRow("journals-desktop-%s", qPrintable(theme)) << journals << desktop + mode;
        QTest::addRow("journals-phone-%s", qPrintable(theme)) << journals << phone + mode;
        QTest::addRow("page-desktop-%s", qPrintable(theme)) << page << desktop + mode;
    }
    QTest::addRow("page-lines-desktop-light")
            << page << desktop + QStringList{u"--theme"_s, u"light"_s, u"--outline-style"_s, u"lines"_s};
    QTest::addRow("settings-appearance-desktop-dark") << appearance << desktop + QStringList{u"--theme"_s, u"dark"_s};
    QTest::addRow("settings-appearance-phone-light") << appearance << phone + QStringList{u"--theme"_s, u"light"_s};
    // The phone's drawer, one column and one scroll (DESIGN.md "Drawer (phone)"; UX benchmark round 5):
    // the notebook's row, the places the bottom bar does not hold, the tree, the foot's sync, theme and
    // Settings — in both looks (the old look's bar holds other views).
    QTest::addRow("drawer-phone-dark") << journals << phone + QStringList{u"--theme"_s, u"dark"_s, u"--popup"_s, u"drawer"_s};
    QTest::addRow("drawer-phone-light-oldlook")
            << journals << phone + QStringList{u"--theme"_s, u"light"_s, u"--popup"_s, u"drawer"_s, u"--old-look"_s};
    // Agenci (the shell's step 3, docs/ATRAMENT.md "The shell in the new look"): Code mode with the
    // rail of the notebook's views kept, Agenci selected at their end.
    QTest::addRow("agents-desktop-dark") << u"code"_s << desktop + QStringList{u"--theme"_s, u"dark"_s};
    // … with the user's other devices (docs/REDESIGN.md "Agents" → "Your devices"): a computer's
    // thread working, a phone's asking, a browser offline, a computer offered not paired; in the old
    // look Code mode's sidebar has none of it.
    const QStringList sample{u"--sample-devices"_s};
    QTest::addRow("agents-desktop-dark-devices") << u"code"_s << desktop + QStringList{u"--theme"_s, u"dark"_s} + sample;
    QTest::addRow("agents-desktop-light-devices-old")
            << u"code"_s << desktop + QStringList{u"--theme"_s, u"light"_s, u"--old-look"_s} + sample;
    // Settings → AI → Devices on a phone (its computers' devices), in both looks.
    const QString devicesSettings = uR"({"view":"settings","section":"ai","group":"devices"})"_s;
    QTest::addRow("settings-devices-phone-dark")
            << devicesSettings << phone + QStringList{u"--theme"_s, u"dark"_s, u"--as-phone"_s} + sample;
    QTest::addRow("settings-devices-phone-light-old")
            << devicesSettings << phone + QStringList{u"--theme"_s, u"light"_s, u"--as-phone"_s, u"--old-look"_s} + sample;
    // … drawn by Atrament (as people see it: AppSettings.viewsAtrament on by default).
    QTest::addRow("settings-devices-phone-dark-atrament")
            << devicesSettings
            << phone + QStringList{u"--theme"_s, u"dark"_s, u"--as-phone"_s, u"--atrament-views"_s} + sample;
    // The views drawn by Atrament, as people see them (AppSettings.viewsAtrament is on by default;
    // tests keep the QML views unless asked): Settings and Tasks read the same tokens through
    // their looks (viewLook).
    const QStringList atrament{u"--atrament-views"_s};
    QTest::addRow("settings-appearance-desktop-dark-atrament")
            << appearance << desktop + QStringList{u"--theme"_s, u"dark"_s} + atrament;
    QTest::addRow("settings-appearance-phone-light-atrament")
            << appearance << phone + QStringList{u"--theme"_s, u"light"_s} + atrament;
    QTest::addRow("tasks-desktop-dark-atrament") << u"tasks"_s << desktop + QStringList{u"--theme"_s, u"dark"_s} + atrament;
    QTest::addRow("tasks-phone-light-atrament") << u"tasks"_s << phone + QStringList{u"--theme"_s, u"light"_s} + atrament;
    // Stream 7: All pages, Tags, Graph (docs/REDESIGN.md "Screens → All pages, Tags, Graph"), each in
    // both looks (`--old-look`): All pages' system folders in the interface's language, its chips in
    // one row on a phone, the last change and the counts in meta; the tags as one-line rows with
    // their counts in meta; the graph's dots ringed in Ground, its links in ink faint, today coral,
    // its labels inside the view.
    for (const bool old : {false, true}) {
        const QStringList look = old ? QStringList{u"--old-look"_s} : QStringList();
        const char *suffix = old ? "-oldlook" : "";
        const QStringList darkDesktop = desktop + QStringList{u"--theme"_s, u"dark"_s} + atrament + look;
        const QStringList lightPhone = phone + QStringList{u"--theme"_s, u"light"_s} + atrament + look;
        QTest::addRow("pages-phone-light-atrament%s", suffix) << u"allPages"_s << lightPhone;
        QTest::addRow("pages-desktop-dark-atrament%s", suffix) << u"allPages"_s << darkDesktop;
        QTest::addRow("tags-desktop-dark-atrament%s", suffix) << u"tags"_s << darkDesktop;
        QTest::addRow("tags-phone-light-atrament%s", suffix) << u"tags"_s << lightPhone;
        QTest::addRow("graph-desktop-dark-atrament%s", suffix) << u"graph"_s << darkDesktop;
    }
    // Search (docs/REDESIGN.md "Screens → Search and the palette"): the results of a query as rows
    // rendered like the note (chips and tags drawn), the kind's icon, the folder in meta, the field a
    // capsule.
    const QString search = uR"({"view":"search","query":"remont"})"_s;
    QTest::addRow("search-desktop-dark-atrament") << search << desktop + QStringList{u"--theme"_s, u"dark"_s} + atrament;
    QTest::addRow("search-phone-light-atrament") << search << phone + QStringList{u"--theme"_s, u"light"_s} + atrament;
    // Tasks in the old look too (`--old-look`: the shot without `--new-look`): it stays as it was
    // while the new look is a setting (docs/REDESIGN.md "The streams": a view's goldens in both looks).
    const QStringList oldLook{u"--old-look"_s};
    QTest::addRow("tasks-desktop-dark-atrament-oldlook")
            << u"tasks"_s << desktop + QStringList{u"--theme"_s, u"dark"_s} + atrament + oldLook;
    QTest::addRow("tasks-phone-light-atrament-oldlook")
            << u"tasks"_s << phone + QStringList{u"--theme"_s, u"light"_s} + atrament + oldLook;
    // The Calendar drawn by Atrament (docs/REDESIGN.md "Screens → Calendar"): the month with the
    // day's panel on the desktop (the remake's calendar-light mockup), the agenda on the phone.
    QTest::addRow("calendar-month-desktop-light-atrament")
            << uR"({"view":"calendar","mode":"month"})"_s << desktop + QStringList{u"--theme"_s, u"light"_s} + atrament;
    QTest::addRow("calendar-agenda-phone-light-atrament")
            << uR"({"view":"calendar","mode":"agenda"})"_s << phone + QStringList{u"--theme"_s, u"light"_s} + atrament;
    // The editor drawn by Atrament (AppSettings.editorAtrament): the margin and Linie there too,
    // the note in the editor's font (Literata in the new look).
    const QStringList atramentEditor{u"--atrament-editor"_s};
    QTest::addRow("page-desktop-dark-atrament-editor")
            << page << desktop + QStringList{u"--theme"_s, u"dark"_s} + atramentEditor;
    QTest::addRow("journals-phone-light-lines-atrament-editor")
            << journals << phone + QStringList{u"--theme"_s, u"light"_s, u"--outline-style"_s, u"lines"_s} + atramentEditor;
    // The command palette (Ctrl K, a command typed) and the switcher (Ctrl O) over the journal, and
    // the extensions' pages (brulion.ui: the habits' month, the flashcards' decks), drawn by Atrament.
    QTest::addRow("palette-desktop-dark-atrament")
            << journals << desktop + QStringList{u"--theme"_s, u"dark"_s, u"--popup"_s, u"palette:zad"_s} + atrament;
    QTest::addRow("switcher-phone-light-atrament")
            << journals << phone + QStringList{u"--theme"_s, u"light"_s, u"--popup"_s, u"switcher:re"_s} + atrament;
    QTest::addRow("habits-desktop-dark-atrament")
            << u"habits"_s << desktop + QStringList{u"--theme"_s, u"dark"_s} + atrament;
    QTest::addRow("flashcards-phone-light-atrament")
            << uR"({"view":"flashcards","tab":"decks"})"_s << phone + QStringList{u"--theme"_s, u"light"_s} + atrament;
    // Stream 7: media, Bases, canvas, drawings, file viewers (docs/REDESIGN.md "The streams"), each in
    // both looks: a PDF's pages on Layer 2 unframed at night, a picture, the canvas's groups and cards
    // parted by shade, a drawing's default paper on the page's ground, a page with a base (a board
    // and a calendar: today in the accent, whole titles). The PDF, the drawing and the base come from
    // the test's own notebook (`--fixture-vault`: makeFixtureVault), the picture and the canvas from
    // the sample's.
    const QStringList fixture{u"--fixture-vault"_s};
    const QStringList night = desktop + QStringList{u"--theme"_s, u"dark"_s};
    const struct {
        const char *name;
        QString route;
        QStringList extra;
    } stream7[] = {
            {"pdf-desktop-dark-atrament", uR"({"view":"page","path":"wyklad.pdf"})"_s, night + atrament + fixture},
            {"picture-desktop-dark-atrament", uR"({"view":"page","path":"assets/plan-mieszkania.svg"})"_s,
             night + atrament},
            {"canvas-desktop-dark-atrament", uR"({"view":"canvas","path":"Projekty/Plan remontu.canvas"})"_s,
             night + atrament},
            {"drawing-desktop-dark-atrament", uR"({"view":"drawing","path":"assets/Diagram.svg"})"_s,
             night + atrament + fixture},
            {"base-desktop-dark-atrament-editor", uR"({"view":"page","path":"Zakupy.md"})"_s,
             night + atrament + atramentEditor + fixture},
    };
    for (const auto &row : stream7) {
        QTest::addRow("%s", row.name) << row.route << row.extra;
        QTest::addRow("%s-oldlook", row.name) << row.route << row.extra + oldLook;
    }
    QTest::addRow("drawing-desktop-light-atrament")
            << uR"({"view":"drawing","path":"assets/Diagram.svg"})"_s
            << desktop + QStringList{u"--theme"_s, u"light"_s} + atrament + fixture;
}

/// Stream 7's notebook (`--fixture-vault`): a PDF (tests/data/pdf/wyklad.pdf), a drawing
/// (tests/data/drawing/excalidraw_shapes.svg as assets/Diagram.svg), and Zakupy.md with a base of the
/// shopping in Lista.md as a calendar and as a board (October 2026, the shots' `--now`).
static bool makeFixtureVault(const QString &dir)
{
    const QDir data(QStringLiteral(BRULION_TEST_DATA));
    if (!QDir().mkpath(dir + u"/assets"_s))
        return false;
    const auto write = [&dir](const QString &path, const QString &text) {
        QFile f(dir + u'/' + path);
        return f.open(QIODevice::WriteOnly) && f.write(text.toUtf8()) > 0;
    };
    return QFile::copy(data.filePath(u"pdf/wyklad.pdf"_s), dir + u"/wyklad.pdf"_s)
           && QFile::copy(data.filePath(u"drawing/excalidraw_shapes.svg"_s), dir + u"/assets/Diagram.svg"_s)
           && write(u"Lista.md"_s, u"- [ ] Farba do salonu, ciepła biel #zakupy 📅 2026-10-14\n"
                                   "- [ ] Wałek i kuweta #zakupy 📅 2026-10-14\n"
                                   "- [ ] Listwy przypodłogowe z marketu budowlanego na Żeraniu #zakupy 📅 2026-10-16\n"
                                   "- [/] Panele dębowe #zakupy 📅 2026-10-20\n"
                                   "- [x] Taśma malarska #zakupy 📅 2026-10-09\n"
                                   "- [ ] Klej do płytek #zakupy 📅 2026-10-27\n"_s)
           && write(u"Zakupy.md"_s, u"# Zakupy\n\n```query\ntype:tasks tag:zakupy view:calendar\n```\n\n"
                                    "```query\ntype:tasks tag:zakupy view:board\n```\n"_s);
}

/// The app's screenshot of `route` (+ `extra`) after `delay` ms in a fresh home, shrunk; null on
/// failure (`why` says what went wrong). `--old-look` in `extra` (the test's own) takes the shot
/// without `--new-look`.
QImage TestNewLookGoldens::take(const QString &route, QStringList extra, int delay, const QString &file, QString *why)
{
    // A fresh home per shot (settings, the sample notebook): nothing of another run or the user.
    QTemporaryDir home(m_work + u"/home-XXXXXX"_s);
    if (!home.isValid()) {
        *why = u"no home"_s;
        return {};
    }
    QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
    for (const char *dir : {"XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME"})
        env.insert(QString::fromLatin1(dir), home.path() + u'/' + QString::fromLatin1(dir).toLower());
    env.insert(u"QT_QPA_PLATFORM"_s, u"offscreen"_s);
    env.insert(u"QT_QUICK_BACKEND"_s, u"software"_s);
    QFile::remove(file);
    const bool oldLook = extra.removeAll(u"--old-look"_s) > 0;
    // (Agenci's devices: the sample of devicedirectory.h, no host asked; "--as-phone": the app as a
    // phone, its settings listing the devices of its computers.)
    if (extra.removeAll(u"--sample-devices"_s) > 0)
        env.insert(u"BRULION_TEST_SAMPLE_DEVICES"_s, u"1"_s);
    if (extra.removeAll(u"--as-phone"_s) > 0)
        env.insert(u"BRULION_TEST_DEVICE_KIND"_s, u"phone"_s);
    QStringList notebook{u"--demo"_s};
    if (extra.removeAll(u"--fixture-vault"_s) > 0) {
        const QString vault = home.path() + u"/vault"_s;
        if (!makeFixtureVault(vault)) {
            *why = u"no fixture notebook"_s;
            return {};
        }
        notebook = QStringList{u"--vault"_s, vault};
    }
    QProcess app;
    app.setProcessEnvironment(env);
    app.setProcessChannelMode(QProcess::MergedChannels);
    app.start(m_bin,
              notebook + QStringList{u"--route"_s, route, u"--no-single-instance"_s}
                      + (oldLook ? QStringList() : QStringList{u"--new-look"_s})
                      + QStringList{u"--locale"_s, u"pl"_s, u"--now"_s, u"2026-10-14 10:00"_s, u"--reduced-motion"_s,
                                    u"--delay"_s, QString::number(delay), u"--screenshot"_s, file}
                      + extra);
    if (!app.waitForStarted()) {
        *why = app.errorString();
        return {};
    }
    if (!app.waitForFinished(120000 * BRULION_TEST_SLOWDOWN)) {
        app.kill();
        app.waitForFinished();
        *why = u"the app did not end: "_s + QString::fromLocal8Bit(app.readAll().right(2000));
        return {};
    }
    const QImage picture(file);
    if (picture.isNull()) {
        *why = u"no screenshot: "_s + QString::fromLocal8Bit(app.readAll().right(2000));
        return {};
    }
    return picture.convertToFormat(QImage::Format_RGB32)
            .scaled(picture.size() / kShrink, Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
}

void TestNewLookGoldens::shot()
{
    QFETCH(QString, route);
    QFETCH(QStringList, extra);
    const QString name = QString::fromLatin1(QTest::currentDataTag());
    const QString full = m_work + u'/' + name + u".png"_s;
    const QString goldenPath = m_goldens + u'/' + name + u".png"_s;
    const int delay = 1500 * std::max(1, BRULION_TEST_SLOWDOWN / 5);
    QString why;
    if (m_update) {
        // Written after a long wait: the sample notebook surely indexed and laid out.
        const QImage small = take(route, extra, 4 * delay, full, &why);
        QVERIFY2(!small.isNull(), qPrintable(why));
        QVERIFY(small.save(goldenPath));
        return;
    }
    const QImage golden = QImage(goldenPath).convertToFormat(QImage::Format_RGB32);
    QVERIFY2(!golden.isNull(), qPrintable(u"no golden "_s + goldenPath + u" (BRULION_UPDATE_GOLDENS=1 writes it)"_s));
    // A look that holds: on average at most 4 levels in 255, at most 3 % of the small pixels apart
    // (another rasteriser's text stays well under both; a moved block, a new colour of a layer, a
    // missing margin go far past them). A busy machine can take the shot before the sample notebook
    // is read (an empty journal): a second shot after four times the wait decides.
    QImage small;
    Difference d;
    for (const int wait : {delay, 4 * delay}) {
        small = take(route, extra, wait, full, &why);
        QVERIFY2(!small.isNull(), qPrintable(why));
        d = compare(small, golden);
        if (d.mean <= 4.0 && d.changed <= 0.03)
            return;
    }
    small.save(m_work + u'/' + name + u"-small.png"_s);
    golden.save(m_work + u'/' + name + u"-golden.png"_s);
    QFAIL(qPrintable(u"%1 differs from its golden: mean %2, %3 % of pixels (pictures in %4)"_s.arg(name)
                             .arg(d.mean, 0, 'f', 2)
                             .arg(d.changed * 100, 0, 'f', 1)
                             .arg(m_work)));
}

QTEST_GUILESS_MAIN(TestNewLookGoldens)
#include "tst_newlook_goldens.moc"
