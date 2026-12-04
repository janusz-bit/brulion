// An extension's view drawn by Atrament (extensionviews/atrament/extensionpageview.h, docs/EXTENSIONS.md
// "Views drawn by Atrament"): an extension page of a notebook, its view rendered by the shell's
// ExtensionViewModel and drawn on Atrament's test platform — what each line kind shows, what a
// screen reader is told, a tap, a key and a menu as the user makes them, a card's lines as one card.
#include "extensionpageview.h"
#include "extensionviewmodel.h"
#include "workspaceextensions.h"

#include "editorhost.h"
#include "index/vaultindex.h"
#include "pageicons.h"
#include "text/fonts.h"
#include "ui/testplatform.h"
#include "util/paths.h"
#include "vault/vault.h"

#include <QColor>
#include <QDir>
#include <QFile>
#include <QImage>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

#include <cmath>
#include <memory>

using namespace Qt::StringLiterals;
using namespace brulion;
using namespace brulion::shell;
using brulion::extensionviews::atr::ExtensionPageLook;
using brulion::extensionviews::atr::ExtensionPageView;
namespace at = brulion::atrament;

namespace {

std::shared_ptr<at::FontCollection> loadFonts()
{
    static std::shared_ptr<at::FontCollection> fonts = [] {
        auto f = std::make_shared<at::FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        for (const char *file : {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf"})
            f->addFontFile(dir + file);
        f->setFallbackFamilies({u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

QString str(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

// What shows the view's pictures in place of the Workspace: the notebook's files under `dir`, the
// pictures from the internet "ask" until loadWebPicture() makes one "loading".
class PictureHost : public brulion::EditorHost {
public:
    QString dir;
    QHash<QString, QVariantMap> web;

    QVariantMap webPicture(const QString &url) const override { return web.value(url, {{u"state"_s, u"ask"_s}}); }
    void loadWebPicture(const QString &url, bool) override
    {
        web.insert(url, {{u"state"_s, u"loading"_s}});
        Q_EMIT webPictureChanged(url);
    }
    QUrl assetUrl(const QString &path) const override { return QUrl::fromLocalFile(dir + u'/' + path); }
    QString read(const QString &, bool *ok) override
    {
        if (ok)
            *ok = false;
        return {};
    }
    bool write(const QString &, const QString &) override { return false; }
    QVariantList suggestPages(const QString &, int) const override { return {}; }
    QVariantList suggestBlocks(const QString &, int) const override { return {}; }
    QVariantList suggestTags(const QString &, int) const override { return {}; }
    QString resolveLink(const QString &, const QString &) const override { return {}; }
    QString blockText(const QString &) const override { return {}; }
    QString ensureBlockId(const QString &, int) override { return {}; }
    QVariantList templates() const override { return {}; }
    QString saveAttachment(const QString &, const QByteArray &) override { return {}; }
    QVariantMap vaultConfig() const override { return {}; }
    void navigate(const QVariantMap &, bool) override { }
    void openUrl(const QUrl &) override { }
};

// The view of the tests: a word for what each action got in its last line.
const QString kPage = u"Rozszerzenia/Widok.md"_s;
const QString kSource =
        u"---\ntags: [extension]\n---\n```luau\n"
        "local said = \"\"\n"
        "local weight, level, walked = 80, 5, false\n"
        "brulion.view(\"v\", function(params)\n"
        "    return brulion.ui.column({\n"
        "        brulion.ui.heading(\"Dziś\"),\n"
        "        brulion.ui.text(\"Seria 5 dni\", { icon = \"flame\", tone = \"success\" }),\n"
        "        brulion.ui.stats({ { label = \"Serie\", value = 3 }, { label = \"Kg\", value = 82.5, tone = \"accent\" } "
        "}),\n"
        "        brulion.ui.card({\n"
        "            brulion.ui.row({\n"
        "                brulion.ui.check(false, \"tick\", { what = \"check\" }, { label = \"Medytacja\", menu = { { label = "
        "\"Pomiń\", action = \"tick\", args = { what = \"menu\" } } } }),\n"
        "                brulion.ui.text(\"Medytacja\"),\n"
        "                brulion.ui.link(\"Siad\", \"Przysiad\"),\n"
        "                brulion.ui.button(\"Dobrze\", \"tick\", { what = \"good\" }, { key = \"g\", hint = \"4 d\" }),\n"
        "                brulion.ui.button(\"Zwykły\", \"tick\", { what = \"plain\" }),\n"
        "            }),\n"
        "            brulion.ui.divider(),\n"
        "            brulion.ui.progress(3, 4, \"3 z 4\"),\n"
        "        }),\n"
        "        brulion.ui.open(\"Lista\", \"lista\", { tag = \"a\" }, { icon = \"list\" }),\n"
        "        brulion.ui.run(\"Zacznij\", \"start\"),\n"
        "        brulion.ui.menu({ { label = \"Strona\", page = \"Siad\" } }, \"Więcej\"),\n"
        "        brulion.ui.text(`said: {said}`),\n"
        "        brulion.ui.markdown(\"**Następne:** [[Książki]]\\n\\n- jeden\\n- dwa\", { size = \"large\" }),\n"
        "        brulion.ui.empty(\"Pusto\", \"Nic tu nie ma.\", \"inbox\"),\n"
        "        brulion.ui.button(\"Usuń\", \"tick\", { what = \"danger\" }, { tone = \"danger\" }),\n"
        "        brulion.ui.row({\n"
        "            brulion.ui.input({ placeholder = \"Co?\", label = \"Notatka\", action = \"field\", args = { what = "
        "\"note\" } }),\n"
        "            brulion.ui.stepper({ value = weight, step = 2.5, unit = \"kg\", action = \"weigh\" }),\n"
        "            brulion.ui.select({ options = { { label = \"Słońce\", value = \"sun\" }, \"Deszcz\" }, value = \"sun\", "
        "label = \"Pogoda\", action = \"field\", args = { what = \"weather\" } }),\n"
        "            brulion.ui.slider({ value = level, min = 0, max = 10, step = 2.5, label = \"Poziom\", action = "
        "\"level\" }),\n"
        "            brulion.ui.date({ value = \"2026-11-21\", label = \"Dzień\", action = \"field\", args = { what = "
        "\"day\" } }),\n"
        "            brulion.ui.toggle(walked, \"walk\", nil, { label = \"Spacer\" }),\n"
        "            brulion.ui.select({ options = {}, label = \"Pusto\", action = \"field\" }),\n"
        "        }),\n"
        "        brulion.ui.table({ \"Ćwiczenie\", \"Seria\", \"kg\" }, { { \"Siad\", \"5×5\", \"100\" } }),\n"
        "        brulion.ui.chart({ kind = \"bar\", title = \"Ciężar\", labels = { \"pn\", \"wt\" }, series = { { name = "
        "\"kg\", values = { 80, 82.5 } } } }),\n"
        "        brulion.ui.heatmap({ columns = { \"1\", \"2\", \"3\" }, label = \"Objętość\", rows = { { label = \"Nogi\", "
        "values = { 0, 5, 10 }, note = \"10\" } } }),\n"
        "        brulion.ui.month({ month = \"2026-11\", label = \"Listopad\", days = {\n"
        "            [\"2026-11-03\"] = { state = \"done\", action = \"field\", args = { what = \"day3\" }, menu = { { "
        "label = \"Dziennik\", journal = \"2026-11-03\" } } },\n"
        "            [\"2026-11-04\"] = { state = \"missed\" },\n"
        "        } }),\n"
        "        brulion.ui.pictures({ { src = \"assets/kot.png\", alt = \"Kot\", caption = \"Mruczek\" }, \"https:\" .. "
        "\"//example.org/pies.png\" }, { label = \"Zwierzęta\" }),\n"
        "        brulion.ui.header(\"Siłownia\", { text = \"Treningi w dzienniku, każdy dzień od nowa\", button = "
        "brulion.ui.run(\"Odpocznij\", \"rest\") }),\n"
        "        brulion.ui.tabs({ { label = \"Ten\", view = \"v\", icon = \"dumbbell\" }, { label = \"Lista\", view = "
        "\"lista\", params = { a = 1 } } }, { label = \"Widoki\" }),\n"
        "        brulion.ui.timer({ stop = \"Pomiń\" }),\n"
        "        brulion.ui.pager(\"listopad 2026\", { previous = { label = \"Poprzedni miesiąc\", params = { month = "
        "\"2026-10\" } },\n"
        "            next = { label = \"Następny miesiąc\", params = { month = \"2026-12\" } }, reset = { label = "
        "\"Ten miesiąc\", params = {} } }),\n"
        "    })\n"
        "end, {\n"
        "    tick = function(a) said = a.what end,\n"
        "    field = function(a) said = `{a.what}={a.value}` end,\n"
        "    weigh = function(a) weight = a.value; said = `weight={a.value}` end,\n"
        "    level = function(a) level = a.value; said = `level={a.value}` end,\n"
        "    walk = function(a) walked = a.value; said = `walk={a.value}` end,\n"
        "})\n"
        "brulion.command(\"start\", function() said = \"start\" end)\n"
        "brulion.command(\"rest\", function() brulion.timer(60, { label = \"Przerwa\" }) end)\n"
        "```\n"_s;

// The view's lines by their place.
enum LineAt {
    HeadingLine,
    StreakLine,
    StatsLine,
    RowLine,
    DividerLine,
    ProgressLine,
    OpenLine,
    RunLine,
    MenuLine,
    SaidLine,
    MarkdownLine,
    EmptyLine,
    DangerLine,
    FieldsLine,
    TableHeadLine,
    TableRowLine,
    ChartLine,
    HeatHeadLine,
    HeatRowLine,
    MonthLine,
    PicturesLine,
    HeaderLine,
    TabsLine,
    TimerLine,
    PagerLine
};

} // namespace

class TestAtramentExtensionView : public QObject {
    Q_OBJECT

    QTemporaryDir m_tmp;
    std::unique_ptr<Vault> m_vault;
    std::unique_ptr<VaultIndex> m_index;
    std::unique_ptr<WorkspaceExtensions> m_ext;
    std::unique_ptr<ExtensionViewModel> m_model;
    PictureHost m_pictures;

    std::shared_ptr<at::TestPlatform> m_platform;
    std::unique_ptr<at::App> m_app;
    at::TestWindow *m_tw = nullptr;
    at::Entity<ExtensionPageView> m_view;
    QList<QVariantMap> m_asked; // what the view asked of its host ("menu")

    at::Window &window() { return *m_app->windows().front(); }
    QString dump() { return str(window().accessibilityTree().dump()); }
    const at::AccessibilityNode *node(at::Role role, std::u16string_view name)
    {
        for (const at::AccessibilityNode *n : window().accessibilityTree().nodes())
            if (n->role == role && n->name == name)
                return n;
        return nullptr;
    }
    at::Point centre(int row, ExtensionPageView::Part part)
    {
        const std::optional<at::Rect> r = m_view.read(*m_app).partBounds(row, part);
        return r ? r->center() : at::Point{-1, -1};
    }
    QString said() { return m_model->data(m_model->index(SaidLine), ExtensionViewModel::TextRole).toString(); }
    // A focus ring around the point (the keyboard's focus is there).
    bool ringAround(at::Point p)
    {
        const at::Color ring = m_view.read(*m_app).look().focusRing;
        for (const at::Primitive &prim : m_tw->lastScene()->primitives())
            if (const auto *sh = std::get_if<at::Shadow>(&prim); sh && sh->color == ring && sh->bounds.contains(p))
                return true;
        return false;
    }

private Q_SLOTS:
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }

    void init()
    {
        m_asked.clear();
        const QString dir = m_tmp.filePath(u"n"_s + QString::number(QDateTime::currentMSecsSinceEpoch()));
        QDir().mkpath(dir);
        m_vault = std::make_unique<Vault>(dir, dir + u"-state"_s);
        QVERIFY(m_vault->open());
        m_index = std::make_unique<VaultIndex>(m_vault->config());
        m_ext = std::make_unique<WorkspaceExtensions>([] { return QDateTime(QDate(2026, 11, 30), QTime(10, 0)); });
        connect(m_vault.get(), &Vault::changed, this, [this](const QList<VaultChange> &changes) {
            QStringList changed;
            for (const VaultChange &c : changes) {
                bool ok = false;
                const QString content = m_vault->readText(c.path, &ok);
                if (ok && paths::isMarkdown(c.path))
                    m_index->update(c.path, content);
                changed << c.path;
            }
            m_ext->notesChanged(changed);
        });
        m_ext->attach(m_vault.get(), m_index.get());
        m_ext->indexReady();
        // A picture of the notebook (the index knows it), the pictures' host.
        QDir().mkpath(dir + u"/assets"_s);
        QImage kot(60, 40, QImage::Format_RGB32);
        kot.fill(QColor(0xe0, 0x80, 0x30));
        QVERIFY(kot.save(dir + u"/assets/kot.png"_s));
        m_index->update(u"assets/kot.png"_s, QString());
        m_pictures.dir = dir;
        m_pictures.web.clear();
        m_ext->setPictureHost(&m_pictures);
        QVERIFY(m_vault->writeText(kPage, kSource, ChangeSource::User));
        QTRY_VERIFY(!m_ext->pageState(kPage).isEmpty());
        m_ext->approve(kPage);
        QVERIFY2(m_ext->pageState(kPage) == u"running", qPrintable(m_ext->pageMessage(kPage)));

        m_model = std::make_unique<ExtensionViewModel>();
        m_model->setExtensions(m_ext.get());
        m_model->setExtension(u"widok"_s);
        m_model->setView(u"v"_s);
        m_model->refresh();
        QVERIFY2(m_model->error().isEmpty(), qPrintable(m_model->error()));

        m_platform = std::make_shared<at::TestPlatform>();
        m_app = std::make_unique<at::App>(m_platform, loadFonts());
        m_tw = &m_platform->newWindow({720, 3000}, 1); // (every line of the view on screen)
        m_tw->setRasterize(false);                     // (the scene is what these tests read: no pixels needed)
        m_view = m_app->newEntity<ExtensionPageView>(m_model.get());
        m_view.update(*m_app, [this](ExtensionPageView &v, at::Context<ExtensionPageView> &cx) {
            v.onAction = [this](const QString &action, QVariantMap args) {
                args.insert(u"action"_s, action);
                m_asked << args;
            };
            QVariantMap look{
                    {u"label"_s, u"Widok"_s},
                    {u"card"_s, QColor(0xf0, 0xf0, 0xff)},
                    {u"today"_s, u"2026-11-30"_s},
                    {u"weekStart"_s, 1},
                    {u"weekdays"_s, QStringList{u"pn"_s, u"wt"_s, u"śr"_s, u"cz"_s, u"pt"_s, u"so"_s, u"nd"_s}}};
            v.setLook(ExtensionPageLook::fromMap(look), cx);
        });
        m_app->openWindow(*m_tw, m_view);
        window().setAccessibilityEnabled(true);
        m_tw->settle();
    }

    void cleanup()
    {
        if (m_ext)
            m_ext->setPictureHost(nullptr);
        m_view = {};
        m_app.reset();
        m_platform.reset();
        m_model.reset();
        m_ext.reset();
        m_index.reset();
        m_vault.reset();
    }

    void everyLineIsDrawn()
    {
        QCOMPARE(m_model->rowCount(), PagerLine + 1);
        QCOMPARE(m_view.read(*m_app).drawnRows(), m_model->rowCount());
        // What a screen reader is told of each line.
        QVERIFY2(node(at::Role::List, u"Widok"), qPrintable(dump()));
        QVERIFY2(node(at::Role::Heading, u"Dziś"), qPrintable(dump()));
        QVERIFY2(node(at::Role::ListItem, u"Seria 5 dni"), qPrintable(dump())); // (a text names its line)
        QVERIFY2(node(at::Role::Text, u"Kg: 82.5"), qPrintable(dump()));
        const at::AccessibilityNode *check = node(at::Role::CheckBox, u"Medytacja: not done");
        QVERIFY2(check, qPrintable(dump()));
        QCOMPARE(str(check->description), u"Right-click or press and hold for more"_s);
        QVERIFY2(node(at::Role::Link, u"Przysiad"), qPrintable(dump()));
        const at::AccessibilityNode *good = node(at::Role::Button, u"Dobrze, 4 d");
        QVERIFY2(good, qPrintable(dump()));
        QCOMPARE(str(good->description), u"Shortcut: G"_s);
        QVERIFY2(node(at::Role::ProgressBar, u"3 z 4"), qPrintable(dump()));
        QVERIFY2(node(at::Role::Button, u"Lista"), qPrintable(dump()));
        QVERIFY2(node(at::Role::Button, u"Zacznij"), qPrintable(dump()));
        QVERIFY2(node(at::Role::Button, u"Więcej"), qPrintable(dump()));
        QVERIFY2(node(at::Role::Heading, u"Pusto"), qPrintable(dump())); // the empty state's title
        QVERIFY2(node(at::Role::Button, u"Usuń"), qPrintable(dump()));
        // A toned button in its tone's colours: the danger's tint behind its words.
        const at::Color tint = m_view.read(*m_app).look().dangerBg;
        const at::Rect danger = *m_view.read(*m_app).partBounds(DangerLine, 0);
        bool tinted = false;
        for (const at::Primitive &p : m_tw->lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p);
                q && q->background.color == tint && q->bounds.contains(danger.center()))
                tinted = true;
        QVERIFY(tinted);
        QVERIFY(m_tw->simulateClick(danger.center()));
        QCOMPARE(said(), u"said: danger"_s);
    }

    void controlsInTheirQmlTwinsColours()
    {
        // At night, as the QML controls draw them (BSegmented, BSlider, BSwitch): brulion.ui.tabs' selected
        // tab raised in the look's `segment` and framed in its `segmentBorder`, on a band of `sunken`
        // without a frame (`segmentTrack`); a slider's thumb the card's, ringed in the link's colour;
        // its rail a switch's when off; a switch that is on its knob in the page's background.
        enum { Note, Weight, Weather, Level, Day, Walk };
        m_view.update(*m_app, [](ExtensionPageView &v, at::Context<ExtensionPageView> &cx) {
            v.setLook(ExtensionPageLook::fromMap({{u"segment"_s, QColor(0x3e, 0x3e, 0x43)},
                                                  {u"segmentBorder"_s, QColor(0x7a, 0x7a, 0x84)},
                                                  {u"segmentTrack"_s, QColor(Qt::transparent)},
                                                  {u"sunken"_s, QColor(0x14, 0x14, 0x17)},
                                                  {u"card"_s, QColor(0x1c, 0x1c, 0x20)},
                                                  {u"link"_s, QColor(0x86, 0xb7, 0xff)},
                                                  {u"accent"_s, QColor(0xff, 0x7a, 0x66)},
                                                  {u"background"_s, QColor(0x00, 0x00, 0x01)},
                                                  {u"switchKnob"_s, QColor(0xff, 0xff, 0xfe)},
                                                  {u"switchOff"_s, QColor(0x5a, 0x5a, 0x64)},
                                                  {u"dark"_s, true}}),
                      cx);
        });
        m_tw->settle();
        const auto quadsIn = [this](at::Rect r) {
            std::vector<const at::Quad *> found;
            for (const at::Primitive &p : m_tw->lastScene()->primitives())
                if (const auto *q = std::get_if<at::Quad>(&p); q && r.contains(q->bounds.center()))
                    found.push_back(q);
            return found;
        };
        const auto filled = [](const std::vector<const at::Quad *> &quads, at::Color c) -> const at::Quad * {
            for (const at::Quad *q : quads)
                if (q->background.color == c)
                    return q;
            return nullptr;
        };
        // The tabs.
        const at::Rect selected = *m_view.read(*m_app).partBounds(TabsLine, 0);
        const at::Quad *raised = filled(quadsIn(selected), at::rgb(0x3e3e43));
        QVERIFY(raised);
        QCOMPARE(raised->borderColor, at::rgb(0x7a7a84));
        const at::Rect line = *m_view.read(*m_app).partBounds(TabsLine, ExtensionPageView::kLine);
        const at::Quad *band = filled(quadsIn(line), at::rgb(0x141417));
        QVERIFY(band);
        QVERIFY(band->borderColor.isTransparent());
        // The slider's thumb and rail.
        const std::vector<const at::Quad *> slider = quadsIn(*m_view.read(*m_app).partBounds(FieldsLine, Level));
        const at::Quad *thumb = filled(slider, at::rgb(0x1c1c20));
        QVERIFY(thumb);
        QCOMPARE(thumb->borderColor, at::rgb(0x86b7ff));
        QVERIFY(filled(slider, at::rgb(0x5a5a64)));
        // The switch, off, then on.
        const at::Rect walk = *m_view.read(*m_app).partBounds(FieldsLine, Walk);
        QVERIFY(filled(quadsIn(walk), at::rgb(0xfffffe)));
        QVERIFY(m_tw->simulateClick(walk.center()));
        QTRY_COMPARE(said(), u"said: walk=true"_s);
        m_tw->settle();
        QVERIFY(filled(quadsIn(walk), at::rgb(0x000001)));
        QVERIFY(!filled(quadsIn(walk), at::rgb(0xfffffe)));
        // And off again.
        QVERIFY(m_tw->simulateClick(walk.center()));
        QTRY_COMPARE(said(), u"said: walk=false"_s);
    }

    void theModelGoneMidway()
    {
        // The page closed (its model deleted) while the view still draws: nothing left to show,
        // no harm.
        m_model.reset();
        m_view.update(*m_app, [](ExtensionPageView &, at::Context<ExtensionPageView> &cx) { cx.notify(); });
        m_tw->settle();
        QCOMPARE(m_view.read(*m_app).drawnRows(), 0);
    }

    void markdownAsANoteShowsIt()
    {
        // Its blocks one under another: the words with their bold run, the list items after their
        // bullets; a link asks the host to open it (as a note's link opens).
        const at::AccessibilityNode *link = nullptr;
        for (const at::AccessibilityNode *n : window().accessibilityTree().nodes())
            if (n->role == at::Role::Link && n->name.find(u"Książki") != std::u16string_view::npos)
                link = n;
        QVERIFY2(link, qPrintable(dump()));
        QVERIFY(window().performAccessibilityAction(link->id, at::AccessibilityAction::Click));
        QCOMPARE(m_asked.size(), 1);
        QCOMPARE(m_asked[0].value(u"action"_s).toString(), u"link"_s);
        QVERIFY2(m_asked[0].value(u"url"_s).toString().contains(u"Ksi"_s),
                 qPrintable(m_asked[0].value(u"url"_s).toString()));
        // The blocks: a paragraph and two list items, each drawn.
        const QList<ExtensionViewModel::MarkdownBlock> *blocks = m_model->markdownAt(MarkdownLine);
        QVERIFY(blocks);
        QCOMPARE(blocks->size(), 3);
        QVERIFY(blocks->at(1).html.startsWith(u"•"_s));
        QVERIFY2(dump().contains(u"jeden"_s), qPrintable(dump()));
    }

    void partsByName_data()
    {
        QTest::addColumn<QString>("name");
        QTest::addColumn<int>("part");
        QTest::newRow("the line") << u"line"_s << ExtensionPageView::kLine;
        QTest::newRow("a control") << u"control3"_s << 3;
        QTest::newRow("the first") << u"control0"_s << 0;
        QTest::newRow("no number") << u"controlx"_s << ExtensionPageView::kLine;
        QTest::newRow("below 0") << u"control-1"_s << ExtensionPageView::kLine;
        QTest::newRow("another word") << u"box"_s << ExtensionPageView::kLine;
        QTest::newRow("a field's button") << u"submit2"_s << ExtensionPageView::kSubmit + 2;
        QTest::newRow("a button of no number") << u"submit"_s << ExtensionPageView::kLine;
    }
    void partsByName()
    {
        // What a self-test names (AtramentView.viewPartRect): the line, or a row's n-th control.
        QFETCH(QString, name);
        QFETCH(int, part);
        QCOMPARE(ExtensionPageView::partNamed(name), part);
    }

    void aCardsLinesAreOneCard()
    {
        // The row, the divider and the progress bar are the card's first, middle and last part:
        // drawn on the card's surface from the row's top to the bar's bottom, one width.
        const at::Rect row = *m_view.read(*m_app).partBounds(RowLine, ExtensionPageView::kLine);
        const at::Rect bar = *m_view.read(*m_app).partBounds(ProgressLine, ExtensionPageView::kLine);
        const at::Color card = m_view.read(*m_app).look().card;
        QList<at::Rect> surfaces;
        for (const at::Primitive &p : m_tw->lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == card && q->bounds.width() > 300)
                surfaces << q->bounds;
        QCOMPARE(surfaces.size(), 3);
        QCOMPARE(surfaces[0].left(), surfaces[2].left());
        QCOMPARE(surfaces[0].width(), surfaces[2].width());
        QVERIFY(surfaces[0].top() < row.top());
        QVERIFY(surfaces[2].bottom() > bar.bottom());
        QCOMPARE(surfaces[1].top(), surfaces[0].bottom()); // the parts join: no gap between them
        QCOMPARE(surfaces[2].top(), surfaces[1].bottom());
    }

    void tapsGoToTheModel()
    {
        // A button of a row: its action, the view drawn again in place.
        QVERIFY(m_tw->simulateClick(centre(RowLine, 3)));
        QCOMPARE(said(), u"said: good"_s);
        // The check: its action.
        QVERIFY(m_tw->simulateClick(centre(RowLine, 0)));
        QCOMPARE(said(), u"said: check"_s);
        // A run: the extension's command (the view drawn again after it).
        QVERIFY(m_tw->simulateClick(centre(RunLine, 0)));
        QTRY_COMPARE(said(), u"said: start"_s);
        // A link and an open: the model's requests.
        QSignalSpy pages(m_model.get(), &ExtensionViewModel::pageRequested);
        QSignalSpy views(m_model.get(), &ExtensionViewModel::viewRequested);
        QVERIFY(m_tw->simulateClick(centre(RowLine, 2)));
        QCOMPARE(pages.count(), 1);
        QCOMPARE(pages.first().at(0).toString(), u"Siad"_s);
        QVERIFY(m_tw->simulateClick(centre(OpenLine, 0)));
        QCOMPARE(views.count(), 1);
        QCOMPARE(views.first().at(0).toString(), u"lista"_s);
        // The new words are drawn.
        m_tw->settle();
        QVERIFY2(node(at::Role::ListItem, u"said: start"), qPrintable(dump()));
    }

    void keysTapTheirButtons()
    {
        QVERIFY(m_tw->simulateClick(centre(HeadingLine, ExtensionPageView::kLine))); // the view takes the keys
        QVERIFY(m_tw->simulateKeystrokes(u"g"));
        QCOMPARE(said(), u"said: good"_s);
        m_tw->simulateKeystrokes(u"x"); // a key no button names
        QCOMPARE(said(), u"said: good"_s);
    }

    void tabGoesThroughTheControls()
    {
        // Tab: the row's check, its link, its button, then the open, the run, the "⋯" — a ring
        // around the focused one; Space and Enter press it (and nothing else a key names).
        QVERIFY(m_tw->simulateClick(centre(HeadingLine, ExtensionPageView::kLine)));
        QVERIFY(!ringAround(centre(RowLine, 0)));
        QVERIFY(m_tw->simulateKeystrokes(u"tab"));
        QVERIFY(ringAround(centre(RowLine, 0)));
        QVERIFY(m_tw->simulateKeystrokes(u"space"));
        QCOMPARE(said(), u"said: check"_s);
        m_tw->settle();
        QVERIFY(m_tw->simulateKeystrokes(u"tab tab"));
        QVERIFY(ringAround(centre(RowLine, 3)));
        QVERIFY(!ringAround(centre(RowLine, 0)));
        QVERIFY(m_tw->simulateKeystrokes(u"enter"));
        QCOMPARE(said(), u"said: good"_s);
        // Back to the link; on to the open, the run, the menu; past the last the focus leaves.
        QVERIFY(m_tw->simulateKeystrokes(u"shift-tab"));
        QVERIFY(ringAround(centre(RowLine, 2)));
        QVERIFY(m_tw->simulateKeystrokes(u"tab tab tab tab")); // the button, the plain one, the open, the run
        QVERIFY(ringAround(centre(RunLine, 0)));
        QVERIFY(m_tw->simulateKeystrokes(u"tab"));
        QVERIFY(ringAround(centre(MenuLine, 0)));
        QVERIFY(m_tw->simulateKeystrokes(u"enter"));
        QCOMPARE(m_asked.size(), 1); // the menu asked of the host, under the "⋯" (not at the corner)
        QCOMPARE(m_asked[0].value(u"row"_s).toInt(), int(MenuLine));
        const at::Rect dots = *m_view.read(*m_app).partBounds(MenuLine, 0);
        QCOMPARE(m_asked[0].value(u"x"_s).toReal(), qreal(dots.left()));
        QCOMPARE(m_asked[0].value(u"y"_s).toReal(), qreal(dots.bottom()));
        // A click: no ring (a ring is the keyboard's), until Tab again.
        QVERIFY(m_tw->simulateClick(centre(RowLine, 0)));
        QVERIFY(!ringAround(centre(RowLine, 0)));
        QVERIFY(!ringAround(centre(MenuLine, 0)));
        QVERIFY(m_tw->simulateKeystrokes(u"tab"));
        QVERIFY(ringAround(centre(RowLine, 2)));
    }

    void theKeyboardsMenuAndThePlainButton()
    {
        // The check's menu with the Menu key, under its box.
        QVERIFY(m_tw->simulateClick(centre(HeadingLine, ExtensionPageView::kLine)));
        QVERIFY(m_tw->simulateKeystrokes(u"tab"));
        QVERIFY(m_tw->simulateKeystrokes(u"shift-f10"));
        QCOMPARE(m_asked.size(), 1);
        QCOMPARE(m_asked[0].value(u"control"_s).toInt(), 0);
        const at::Rect box = *m_view.read(*m_app).partBounds(RowLine, 0);
        QCOMPARE(m_asked[0].value(u"y"_s).toReal(), qreal(box.bottom()));
        // A button with no look of its own is the small one (lower than a styled one), and taps.
        const at::Rect plain = *m_view.read(*m_app).partBounds(RowLine, 4);
        const at::Rect styled = *m_view.read(*m_app).partBounds(RowLine, 3);
        QCOMPARE(plain.height() + 2, m_view.read(*m_app).look().smallButtonHeight); // (the part inside its frame)
        QVERIFY(styled.height() > plain.height());
        QVERIFY(m_tw->simulateClick(plain.center()));
        QCOMPARE(said(), u"said: plain"_s);
    }

    void fieldsTakeWhatIsTypedOrChosen()
    {
        enum { Note, Weight, Weather, Level, Day, Walk };
        // A text field: typed into, Enter gives its text to the action, the field emptied.
        QVERIFY(m_tw->simulateClick(centre(FieldsLine, Note)));
        m_tw->simulateTyping(u"Zażółć");
        QVERIFY(m_tw->simulateKeystrokes(u"enter"));
        QTRY_COMPARE(said(), u"said: note=Zażółć"_s);
        m_tw->settle();
        QVERIFY2(node(at::Role::TextInput, u"Notatka"), qPrintable(dump()));
        // Its button gives the text too.
        m_tw->simulateTyping(u"Łąka");
        const at::AccessibilityNode *add = node(at::Role::Button, u"Add");
        QVERIFY2(add, qPrintable(dump()));
        QVERIFY(m_tw->simulateClick(add->bounds.center()));
        QTRY_COMPARE(said(), u"said: note=Łąka"_s);
        m_tw->settle();
        // The stepper: + steps from the number shown; a number typed in and Enter is written.
        const at::Rect weight = *m_view.read(*m_app).partBounds(FieldsLine, Weight);
        QVERIFY(m_tw->simulateClick({weight.right() - 10, weight.center().y}));
        QTRY_COMPARE(said(), u"said: weight=82.5"_s);
        m_tw->settle();
        QVERIFY(m_tw->simulateClick(weight.center()));
        QVERIFY(m_tw->simulateKeystrokes(u"ctrl-a"));
        m_tw->simulateTyping(u"90,5");
        QVERIFY(m_tw->simulateKeystrokes(u"enter"));
        QTRY_COMPARE(said(), u"said: weight=90.5"_s);
        m_tw->settle();
        // ↑ / ↓ in the number step it (onto the step's grid); − steps down.
        QVERIFY(m_tw->simulateKeystrokes(u"up"));
        QTRY_COMPARE(said(), u"said: weight=92.5"_s);
        m_tw->settle();
        QVERIFY(m_tw->simulateKeystrokes(u"down"));
        QTRY_COMPARE(said(), u"said: weight=90"_s);
        m_tw->settle();
        const at::AccessibilityNode *less = node(at::Role::Button, u"Less: 90 kg");
        QVERIFY2(less, qPrintable(dump()));
        QVERIFY(m_tw->simulateClick(less->bounds.center()));
        QTRY_COMPARE(said(), u"said: weight=87.5"_s);
        m_tw->settle();
        // What is typed goes first, then the step from it.
        QVERIFY(m_tw->simulateClick(weight.center()));
        QVERIFY(m_tw->simulateKeystrokes(u"ctrl-a"));
        m_tw->simulateTyping(u"50");
        QVERIFY(m_tw->simulateClick({weight.right() - 10, weight.center().y}));
        QTRY_COMPARE(said(), u"said: weight=52.5"_s);
        m_tw->settle();
        // Typed and left (the focus elsewhere): what was typed is written.
        QVERIFY(m_tw->simulateClick(weight.center()));
        QVERIFY(m_tw->simulateKeystrokes(u"ctrl-a"));
        m_tw->simulateTyping(u"60");
        QVERIFY(m_tw->simulateClick(centre(FieldsLine, Note)));
        QTRY_COMPARE(said(), u"said: weight=60"_s);
        m_tw->settle();
        // An empty text field's Enter gives nothing.
        QVERIFY(m_tw->simulateKeystrokes(u"enter"));
        QTest::qWait(20);
        QCOMPARE(said(), u"said: weight=60"_s);
        // The select and the date ask the host: its menu, its calendar.
        m_tw->settle();
        QVERIFY(m_tw->simulateClick(centre(FieldsLine, Weather)));
        QCOMPARE(m_asked.size(), 1);
        QCOMPARE(m_asked.last().value(u"action"_s).toString(), u"menu"_s);
        QCOMPARE(m_model->menuLabels(FieldsLine, Weather, QString()), (QStringList{u"Słońce"_s, u"Deszcz"_s}));
        QVERIFY2(node(at::Role::Button, u"Pogoda: Słońce"), qPrintable(dump()));
        // A select with nothing to choose: dimmed and dead (no menu, no focus, no hover's look).
        const at::AccessibilityNode *none = node(at::Role::Button, u"Pusto: Choose…");
        QVERIFY2(none && none->states.disabled && !none->states.focusable, qPrintable(dump()));
        m_tw->simulateClick(none->bounds.center());
        QCOMPARE(m_asked.size(), 1);
        QVERIFY(m_tw->simulateClick(centre(FieldsLine, Day)));
        QCOMPARE(m_asked.size(), 2);
        QCOMPARE(m_asked.last().value(u"action"_s).toString(), u"date"_s);
        QCOMPARE(m_asked.last().value(u"date"_s).toString(), u"2026-11-21"_s);
        // The switch asks for the other state.
        QVERIFY(m_tw->simulateClick(centre(FieldsLine, Walk)));
        QTRY_COMPARE(said(), u"said: walk=true"_s);
        m_tw->settle();
        const at::AccessibilityNode *walk = node(at::Role::Switch, u"Spacer");
        QVERIFY2(walk, qPrintable(dump()));
        // The slider: dragged, its action once let go, on its step's grid.
        const at::Rect level = *m_view.read(*m_app).partBounds(FieldsLine, Level);
        const float y = level.bottom() - 8;
        QVERIFY(m_tw->simulateMouseDown({level.left() + 4, y}));
        QVERIFY(m_tw->simulateMouseMove({level.left() + 0.8f * (level.width() - 60), y}, at::MouseButton::Left));
        QCOMPARE(said(), u"said: walk=true"_s); // nothing yet
        QVERIFY(m_tw->simulateMouseUp({level.left() + 0.8f * (level.width() - 60), y}));
        QTRY_VERIFY(said().startsWith(u"said: level="_s));
        const double chosen = said().mid(12).toDouble();
        QCOMPARE(std::fmod(chosen, 2.5), 0.0);

        // On touch screens a small button stands in a finger's target: a tap just above its frame
        // is still its own.
        m_view.update(*m_app, [](ExtensionPageView &v, at::Context<ExtensionPageView> &cx) {
            ExtensionPageLook look = v.look();
            look.touch = true;
            look.controlHeight = 44;
            v.setLook(look, cx);
        });
        m_tw->settle();
        const at::Rect weather = *m_view.read(*m_app).partBounds(FieldsLine, Weather);
        QVERIFY(m_view.read(*m_app).partBounds(FieldsLine, Walk)->height() >= 44); // (the switch: a finger's)
        QVERIFY(m_tw->simulateClick({weather.center().x, weather.top() - 3}));
        QCOMPARE(m_asked.last().value(u"action"_s).toString(), u"menu"_s);
        QCOMPARE(m_asked.last().value(u"control"_s).toInt(), int(Weather));
    }

    void theKeyboardInFieldsAndPageParts()
    {
        enum { Note, Weight, Weather, Level, Day, Walk };
        // A key a button names ("g": Dobrze) typed into a text field is the field's.
        QVERIFY(m_tw->simulateClick(centre(FieldsLine, Note)));
        m_tw->simulateTyping(u"gęś");
        QVERIFY(m_tw->simulateKeystrokes(u"enter"));
        QTRY_COMPARE(said(), u"said: note=gęś"_s);
        m_tw->settle();
        // Tab goes on from the field: its button (BButton's: a stop of its own), then the stepper's
        // number takes what is typed.
        QVERIFY(m_tw->simulateKeystrokes(u"tab"));
        QVERIFY(ringAround(centre(FieldsLine, ExtensionPageView::partNamed(u"submit0"_s))));
        QVERIFY(m_tw->simulateKeystrokes(u"tab ctrl-a"));
        m_tw->simulateTyping(u"7");
        QVERIFY(m_tw->simulateKeystrokes(u"enter"));
        QTRY_COMPARE(said(), u"said: weight=7"_s);
        m_tw->settle();
        // The slider moved by a key: its action at once, on its step's grid.
        QVERIFY(m_tw->simulateKeystrokes(u"tab tab"));
        QVERIFY(ringAround(centre(FieldsLine, Level)));
        QVERIFY(m_tw->simulateKeystrokes(u"right"));
        QTRY_COMPARE(said(), u"said: level=7.5"_s);
        m_tw->settle();
        // A screen reader's step too (it hears the value as it shows, the label once: the slider's name).
        const at::AccessibilityNode *slider = node(at::Role::Slider, u"Poziom");
        QVERIFY2(slider, qPrintable(dump()));
        QCOMPARE(str(slider->value), u"7,5"_s);
        QVERIFY2(!node(at::Role::Text, u"Poziom"), qPrintable(dump()));
        QVERIFY(window().performAccessibilityAction(slider->id, at::AccessibilityAction::Increment));
        QTRY_COMPARE(said(), u"said: level=10"_s);
        m_tw->settle();
        // On past the date and the switch: the pictures' button, the header's, the tabs.
        QVERIFY(m_tw->simulateClick(centre(FieldsLine, Walk)));
        QTRY_COMPARE(said(), u"said: walk=true"_s);
        m_tw->settle();
        QVERIFY(m_tw->simulateKeystrokes(u"tab"));
        QVERIFY(ringAround(centre(PicturesLine, 0)));
        QVERIFY(m_tw->simulateKeystrokes(u"tab"));
        QVERIFY(ringAround(centre(HeaderLine, 0)));
        QVERIFY(m_tw->simulateKeystrokes(u"enter")); // (its run starts the timer)
        QTRY_VERIFY(m_model->timerRemaining() > 0);
        m_tw->settle();
        QVERIFY(m_tw->simulateKeystrokes(u"tab"));
        QVERIFY(ringAround(centre(TabsLine, 0)));
        // A running timer's button last.
        QVERIFY(m_tw->simulateKeystrokes(u"tab"));
        QVERIFY(ringAround(centre(TimerLine, 0)));
        QVERIFY(m_tw->simulateKeystrokes(u"space"));
        QTRY_COMPARE(m_model->timerRemaining(), 0);
    }

    void tablesChartsHeatMapsAndMonths()
    {
        // A table's head and row as their cells, a chart as a picture described, a heat map's
        // cells named by what they say, a month's days in their weeks.
        QVERIFY2(node(at::Role::ColumnHeader, u"Ćwiczenie"), qPrintable(dump()));
        QVERIFY2(node(at::Role::Cell, u"5×5"), qPrintable(dump()));
        const at::AccessibilityNode *chart = node(at::Role::Image, u"Bar chart");
        QVERIFY2(chart || dump().contains(u"image"_s), qPrintable(dump()));
        QVERIFY(m_view.read(*m_app).partBounds(ChartLine, ExtensionPageView::kLine)->height() > 100);
        QVERIFY2(node(at::Role::Row, u"Nogi: 10"), qPrintable(dump()));
        QVERIFY2(node(at::Role::Cell, u"10"), qPrintable(dump()));
        // A heat cell's words in the host's tooltip over it while the pointer rests on it (or once
        // tapped, till tapped again).
        const at::Rect hot = node(at::Role::Cell, u"10")->bounds;
        const auto tip = [this] {
            for (qsizetype i = m_asked.size() - 1; i >= 0; --i)
                if (m_asked[i].value(u"action"_s) == u"tip"_s)
                    return m_asked[i];
            return QVariantMap();
        };
        QVERIFY(m_tw->simulateMouseMove(hot.center()));
        QCOMPARE(tip().value(u"text"_s).toString(), u"10"_s);
        QCOMPARE(tip().value(u"x"_s).toReal(), qreal(hot.left()));
        QCOMPARE(tip().value(u"width"_s).toReal(), qreal(hot.width()));
        m_tw->simulateMouseMove({hot.right() + 200, hot.bottom() + 200});
        QCOMPARE(tip().value(u"text"_s).toString(), QString());
        QVERIFY(m_tw->simulateClick(node(at::Role::Cell, u"10")->bounds.center()));
        m_tw->simulateMouseMove({hot.right() + 200, hot.bottom() + 200});
        QCOMPARE(tip().value(u"text"_s).toString(), u"10"_s); // (tapped: it stays)
        QVERIFY(m_tw->simulateClick(node(at::Role::Cell, u"10")->bounds.center()));
        m_tw->simulateMouseMove({hot.right() + 200, hot.bottom() + 200});
        QCOMPARE(tip().value(u"text"_s).toString(), QString());
        m_asked.clear();
        QVERIFY2(node(at::Role::Table, u"Listopad"), qPrintable(dump()));
        // Its weeks rows of the table: six in November 2026 from Monday (the 1st a Sunday, the 30th a Monday).
        const at::Rect month = node(at::Role::Table, u"Listopad")->bounds;
        int weeks = 0;
        for (const at::AccessibilityNode *n : window().accessibilityTree().nodes())
            weeks += n->role == at::Role::Row && month.contains(n->bounds.center()) ? 1 : 0;
        QCOMPARE(weeks, 6);
        const at::AccessibilityNode *day = node(at::Role::Button, u"2026-11-03: done");
        QVERIFY2(day, qPrintable(dump()));
        QVERIFY2(node(at::Role::Cell, u"2026-11-04: missed"), qPrintable(dump()));
        // November 2026 begins on a Sunday: the 1st is the first week's last cell, the 2nd starts
        // the second week (Monday first).
        QVERIFY(day->bounds.left() < node(at::Role::Cell, u"2026-11-01: nothing due")->bounds.left());
        // A day tapped: its action; its menu asked of the host on a right-click.
        QVERIFY(m_tw->simulateClick(day->bounds.center()));
        QCOMPARE(said(), u"said: day3=nil"_s); // (a day gives its args, no value)
        m_tw->settle();
        const at::AccessibilityNode *again = node(at::Role::Button, u"2026-11-03: done");
        QVERIFY(again);
        m_tw->simulateClick(again->bounds.center(), at::MouseButton::Right);
        QCOMPARE(m_asked.size(), 1);
        QCOMPARE(m_asked[0].value(u"date"_s).toString(), u"2026-11-03"_s);
        QCOMPARE(m_model->menuLabels(MonthLine, -1, u"2026-11-03"_s), QStringList{u"Dziennik"_s});
    }

    void picturesInTheirBoxes()
    {
        // The notebook's picture fitted into its box once decoded (the cache tells the view); one
        // from the internet waits to be allowed: "Show the pictures", then a spinner while it loads.
        const at::Rect line = *m_view.read(*m_app).partBounds(PicturesLine, ExtensionPageView::kLine);
        const auto picture = [this] {
            for (const at::Primitive &p : m_tw->lastScene()->primitives())
                if (std::holds_alternative<at::Picture>(p))
                    return true;
            return false;
        };
        const QVariantList items = m_model->data(m_model->index(PicturesLine), ExtensionViewModel::ItemsRole).toList();
        QCOMPARE(items.value(0).toMap().value(u"state"_s).toString(), u"ready"_s);
        // (Decoded on the cache's worker: the window draws what came.)
        QTRY_VERIFY2((m_tw->settle(), picture()), qPrintable(dump()));
        const at::AccessibilityNode *kot = node(at::Role::Image, u"Kot");
        QVERIFY2(kot, qPrintable(dump()));
        QVERIFY(str(kot->description).isEmpty()); // (it shows)
        // Two pictures: each half the line, less the gap.
        QVERIFY(kot->bounds.width() < line.width() / 2);
        QVERIFY(kot->bounds.width() > line.width() / 2 - 20);
        const at::AccessibilityNode *dog = nullptr;
        for (const at::AccessibilityNode *n : window().accessibilityTree().nodes())
            if (n->role == at::Role::Image && str(n->description) == u"Picture from example.org"_s)
                dog = n;
        QVERIFY2(dog, qPrintable(dump()));
        QCOMPARE(str(dog->name), u"pies.png"_s); // (no words of its own: its file's name)
        const at::AccessibilityNode *show = node(at::Role::Button, u"Show the pictures");
        QVERIFY2(show, qPrintable(dump()));
        QVERIFY(m_tw->simulateClick(show->bounds.center()));
        QCOMPARE(m_pictures.web.size(), 1); // asked for
        m_tw->settle();
        QVERIFY2(!node(at::Role::Button, u"Show the pictures"), qPrintable(dump())); // (none waits now)
        const at::AccessibilityNode *loading = node(at::Role::Image, u"pies.png");
        QVERIFY2(loading && str(loading->description) == u"Loading"_s, qPrintable(dump())); // (BSpinner's word)
    }

    void aPagesOwnParts()
    {
        // The header: its title for a screen reader, its button (a run here) at its end.
        QVERIFY2(node(at::Role::Heading, u"Siłownia"), qPrintable(dump()));
        // No timer runs: its line shows nothing.
        QCOMPARE(m_view.read(*m_app).partBounds(TimerLine, ExtensionPageView::kLine)->height(), 0.0f);
        QVERIFY(m_tw->simulateClick(centre(HeaderLine, 0)));
        QTRY_VERIFY(m_model->timerRemaining() > 0);
        m_tw->settle();
        QVERIFY2(node(at::Role::Text, u"Przerwa: 1:00 left"), qPrintable(dump()));
        QVERIFY(m_view.read(*m_app).partBounds(TimerLine, ExtensionPageView::kLine)->height() > 40);
        // Its button stops it.
        QVERIFY(m_tw->simulateClick(centre(TimerLine, 0)));
        QTRY_COMPARE(m_model->timerRemaining(), 0);
        // On a phone the header's button is its icon alone, a square; a line too long for the room
        // left is cut, never drawn under the button.
        m_view.update(*m_app, [](ExtensionPageView &v, at::Context<ExtensionPageView> &cx) {
            ExtensionPageLook look = v.look();
            look.touch = true;
            look.controlHeight = 44;
            v.setLook(look, cx);
        });
        m_tw->resize({300, 3000});
        m_tw->settle();
        const at::Rect button = *m_view.read(*m_app).partBounds(HeaderLine, 0);
        QCOMPARE(button.width(), button.height());
        QCOMPARE(button.height(), 44.0f);
        const at::Rect header = *m_view.read(*m_app).partBounds(HeaderLine, ExtensionPageView::kLine);
        const at::Color muted = m_view.read(*m_app).look().muted;
        int words = 0;
        for (const at::Primitive &p : m_tw->lastScene()->primitives())
            if (const auto *glyph = std::get_if<at::MonochromeSprite>(&p);
                glyph && glyph->color == muted && header.contains(glyph->bounds.center())) {
                ++words;
                QVERIFY2(glyph->bounds.right() <= button.left(), "a glyph of the header's line under its button");
            }
        QVERIFY(words > 5); // (its line is drawn)
        // The tabs: the view drawn raised; another tab opens its view.
        const at::AccessibilityNode *tabs = node(at::Role::TabList, u"Widoki");
        QVERIFY2(tabs, qPrintable(dump()));
        const at::AccessibilityNode *other = node(at::Role::Tab, u"Lista");
        QVERIFY2(other, qPrintable(dump()));
        QVERIFY(node(at::Role::Tab, u"Ten")->states.selected);
        QSignalSpy views(m_model.get(), &ExtensionViewModel::viewRequested);
        QVERIFY(m_tw->simulateClick(other->bounds.center()));
        QCOMPARE(views.count(), 1);
        QCOMPARE(views.first().at(0).toString(), u"lista"_s);
    }

    void aPeriodsPager()
    {
        // ‹ the title ›, "This month" at the line's end: each its view drawn again with its params,
        // ← / Page Up and → / Page Down the arrows', Tab through the three.
        QVERIFY2(node(at::Role::Heading, u"listopad 2026"), qPrintable(dump()));
        QSignalSpy views(m_model.get(), &ExtensionViewModel::viewRequested);
        const at::AccessibilityNode *previous = node(at::Role::Button, u"Poprzedni miesiąc");
        QVERIFY2(previous, qPrintable(dump()));
        QVERIFY(m_tw->simulateClick(previous->bounds.center()));
        QCOMPARE(views.count(), 1);
        QCOMPARE(views.last().at(0).toString(), u"v"_s);
        QCOMPARE(views.last().at(1).toMap(), (QVariantMap{{u"month"_s, u"2026-10"_s}}));
        QVERIFY(m_tw->simulateClick(node(at::Role::Button, u"Ten miesiąc")->bounds.center()));
        QCOMPARE(views.last().at(1).toMap(), QVariantMap());
        QVERIFY(node(at::Role::Button, u"Następny miesiąc")->bounds.left()
                > node(at::Role::Heading, u"listopad 2026")->bounds.right());
        QVERIFY(m_tw->simulateClick(centre(HeadingLine, ExtensionPageView::kLine))); // the view takes the keys
        QVERIFY(m_tw->simulateKeystrokes(u"left"));
        QCOMPARE(views.last().at(1).toMap(), (QVariantMap{{u"month"_s, u"2026-10"_s}}));
        QVERIFY(m_tw->simulateKeystrokes(u"pagedown"));
        QCOMPARE(views.last().at(1).toMap(), (QVariantMap{{u"month"_s, u"2026-12"_s}}));
        QCOMPARE(views.count(), 4);
        QVERIFY(m_tw->simulateKeystrokes(u"shift-tab")); // (the last thing Tab reaches: "This month")
        QVERIFY(ringAround(centre(PagerLine, 2)));
        QVERIFY(m_tw->simulateKeystrokes(u"shift-tab"));
        QVERIFY(ringAround(centre(PagerLine, 1)));
        QVERIFY(m_tw->simulateKeystrokes(u"enter"));
        QCOMPARE(views.last().at(1).toMap(), (QVariantMap{{u"month"_s, u"2026-12"_s}}));
    }

    void embeddedAsTallAsItsLines()
    {
        // A ```view block's or a side panel's: every line at once, no list of its own (the wheel
        // is the page's), its height told to the host (its item as tall), no room after the last.
        float told = 0;
        m_view.update(*m_app, [&told](ExtensionPageView &v, at::Context<ExtensionPageView> &cx) {
            v.onContentHeight = [&told](float height) { told = height; };
            ExtensionPageLook look = v.look();
            look.embedded = true;
            look.inset = 0;
            v.setLook(look, cx);
        });
        m_tw->settle();
        QCOMPARE(m_view.read(*m_app).drawnRows(), m_model->rowCount());
        const at::Rect last = *m_view.read(*m_app).partBounds(PagerLine, ExtensionPageView::kLine);
        QVERIFY(told > 1000);
        QCOMPARE(told, last.bottom());
        QCOMPARE(m_view.read(*m_app).partBounds(HeadingLine, ExtensionPageView::kLine)->left(), 0.0f); // (no inset)
        // A wheel over it is not the window's (nothing in it scrolls): AtramentItem leaves it to
        // the page holding the view, which scrolls.
        QVERIFY(!m_tw->simulateScroll(centre(HeadingLine, ExtensionPageView::kLine), {0, 120}));
        QVERIFY2(node(at::Role::List, u"Widok"), qPrintable(dump()));
        // Its keys as on a page.
        QVERIFY(m_tw->simulateClick(centre(HeadingLine, ExtensionPageView::kLine)));
        QVERIFY(m_tw->simulateKeystrokes(u"g"));
        QCOMPARE(said(), u"said: good"_s);
    }

    void menusAreAskedOfTheHost()
    {
        // A "⋯" and a check's right-click: the host's menu at the pointer, over the model's items.
        QVERIFY(m_tw->simulateClick(centre(MenuLine, 0))); // the "⋯" at the line's end
        QCOMPARE(m_asked.size(), 1);
        QCOMPARE(m_asked[0].value(u"action"_s).toString(), u"menu"_s);
        QCOMPARE(m_asked[0].value(u"row"_s).toInt(), int(MenuLine));
        QCOMPARE(m_asked[0].value(u"control"_s).toInt(), -1);
        QVERIFY(m_asked[0].value(u"x"_s).toReal() > 0);
        QCOMPARE(m_model->menuLabels(MenuLine, -1, QString()), QStringList{u"Strona"_s});
        m_tw->simulateClick(centre(RowLine, 0), at::MouseButton::Right);
        QCOMPARE(m_asked.size(), 2);
        QCOMPARE(m_asked[1].value(u"row"_s).toInt(), int(RowLine));
        QCOMPARE(m_asked[1].value(u"control"_s).toInt(), 0);
        QCOMPARE(said(), u"said: "_s); // a right-click is no tap
        // Its item chosen (the host calls the model): the item's action.
        m_model->activateMenuItem(RowLine, 0, QString(), 0);
        QCOMPARE(said(), u"said: menu"_s);
    }
};

QTEST_MAIN(TestAtramentExtensionView)
#include "tst_atrament_extensionview.moc"
