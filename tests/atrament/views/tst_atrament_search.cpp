// The Search view's results drawn by Atrament (src/app/views/atrament/searchview.h; docs/ATRAMENT.md
// "The views in Atrament (M3)", Search): rows of SearchResultModel's roles (a QStandardItemModel
// with them here: the view reads nothing else) drawn headless on Atrament's test platform — a
// result's title and excerpt with their matches in the accent and bold, its folder, "Close in
// meaning", an attachment's place and "Recognized text", a daily note's date in words; a click
// asking to open it (Ctrl: its modifiers), a middle click a new tab; the current result
// highlighted and kept in view; the rows following the model. The new look (SearchLook::newLook):
// the excerpt rendered as the note renders it (chips and tags drawn), the kind's icon in ink faint,
// the folder in meta with the notebook's own folders named, the matched words bold (in the accent
// outside a chip); the old look drawn exactly as before.
#include "markdown/inlinerenderer.h"
#include "markdown/renderedtext.h"
#include "searchmodel.h"
#include "pageicons.h"
#include "searchview.h"
#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QStandardItemModel>
#include <QTest>

#include <memory>

using namespace brulion;
using namespace brulion::views::atr;
using brulion::content::SearchResultModel;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;

namespace {

std::shared_ptr<at::FontCollection> loadFonts()
{
    static std::shared_ptr<at::FontCollection> fonts = [] {
        auto f = std::make_shared<at::FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        for (const char *file : {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf",
                                 "ui/BrulionJetBrainsMono-Regular.ttf"})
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

// A result's roles; `matches` the UTF-16 positions of matched characters.
QStandardItem *result(const QString &title, const QString &excerpt, const QVariantList &titleMatches,
                      const QVariantList &excerptMatches, const QVariantMap &more = {})
{
    auto *item = new QStandardItem;
    item->setData(title, SearchResultModel::TitleRole);
    item->setData(excerpt, SearchResultModel::ExcerptRole);
    item->setData(titleMatches, SearchResultModel::TitleMatchesRole);
    item->setData(excerptMatches, SearchResultModel::ExcerptMatchesRole);
    item->setData(more.value(u"kind"_s, u"note"_s), SearchResultModel::KindRole);
    item->setData(more.value(u"folder"_s), SearchResultModel::FolderRole);
    item->setData(more.value(u"journalDate"_s), SearchResultModel::JournalDateRole);
    for (const auto &[key, role] : {std::pair{u"page"_s, int(SearchResultModel::PageRole)},
                                    std::pair{u"pageCount"_s, int(SearchResultModel::PageCountRole)},
                                    std::pair{u"matchedPages"_s, int(SearchResultModel::MatchedPagesRole)}})
        item->setData(more.value(key, 0), role);
    item->setData(more.value(u"ocr"_s, false), SearchResultModel::OcrRole);
    item->setData(more.value(u"byMeaning"_s, false), SearchResultModel::ByMeaningRole);
    return item;
}

QVariantList span(int from, int to)
{
    QVariantList out;
    for (int i = from; i < to; ++i)
        out.append(i);
    return out;
}

// The new look's map as SearchAtramentList.qml gives it (its own fields; `on`: Theme.newLook).
QVariantMap newLookMap(bool on)
{
    return {{u"newLook"_s, on},
            {u"link"_s, QColor(u"#2a5fc0"_s)},
            {u"metaSize"_s, 11},
            {u"rowRadius"_s, 7},
            {u"narrowWidth"_s, 600},
            {u"textFamily"_s, u"Brulion Inter"_s},
            {u"metaFamily"_s, u"Brulion Inter"_s},
            {u"systemFolders"_s, on},
            {u"journalsFolder"_s, QString()}};
}

// The tag's colours of the rendered excerpts here.
constexpr auto kTagFg = u"#6a4bd6";
constexpr auto kTagBg = u"#216a4bd6";

// A note's excerpt as SearchResultModel renders it (excerptHtml): its HTML and the display
// positions of `words` in the rendered text (each occurrence).
std::pair<QString, QVariantList> rendered(const QString &excerpt, const QStringList &words)
{
    markdown::RenderContext context;
    context.palette.tag = {QString::fromUtf16(kTagFg), QString::fromUtf16(kTagBg)};
    context.today = QDate(2026, 10, 14);
    context.locale = dates::UiLocale::English;
    context.taskCheckbox = false;
    const markdown::RenderedText rt = markdown::InlineRenderer(context).renderRuns(excerpt);
    QVariantList positions;
    for (const QString &word : words)
        for (qsizetype at = rt.text.indexOf(word); at >= 0; at = rt.text.indexOf(word, at + 1))
            for (qsizetype k = at; k < at + word.size(); ++k)
                positions.append(int(k));
    return {markdown::runsToHtml(rt), positions};
}

struct Harness {
    QStandardItemModel model;
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<SearchResultsView> view;
    QStringList actions;

    explicit Harness(float width = 600, const QVariantMap &look = {}) : tw(platform->newWindow({width, 700}, 1))
    {
        model.appendRow(result(u"Remont mieszkania"_s, u"kafelki do łazienki i remont kuchni"_s, span(0, 6), span(22, 28),
                               {{u"folder"_s, u"Projekty"_s}}));
        model.appendRow(result(u"2026-10-13"_s, u"zadzwonić do fachowca od remontu"_s, {}, span(25, 31),
                               {{u"journalDate"_s, u"2026-10-13"_s}}));
        model.appendRow(result(u"Instrukcja.pdf"_s, u"przed remontem wyłącz prąd"_s, {}, span(6, 12),
                               {{u"kind"_s, u"pdf"_s}, {u"page"_s, 3}, {u"pageCount"_s, 12}, {u"matchedPages"_s, 3},
                                {u"ocr"_s, true}}));
        model.appendRow(result(u"Wakacje"_s, u"plaża i słońce"_s, {}, {}, {{u"byMeaning"_s, true}}));
        view = app.newEntity<SearchResultsView>(&model);
        view.update(app, [this, &look](SearchResultsView &v, at::Context<SearchResultsView> &cx) {
            if (!look.isEmpty())
                v.setLook(SearchLook::fromMap(look), cx);
            v.formatDate = [](const QString &date) { return u"wtorek, 13 października "_s + date.left(4); };
            v.onAction = [this](const QString &action, const QVariantMap &args) {
                QStringList parts{action};
                for (auto it = args.cbegin(); it != args.cend(); ++it)
                    parts.append(it.key() + u'=' + it.value().toString());
                actions.append(parts.join(u' '));
            };
        });
        app.openWindow(tw, view);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    const SearchResultsView &results() { return view.read(app); }
    // The smallest node of `role` whose name holds `name`.
    const at::AccessibilityNode *node(at::Role role, std::u16string_view name)
    {
        const at::AccessibilityNode *best = nullptr;
        for (const at::AccessibilityNode *n : window().accessibilityTree().nodes())
            if (n->role == role && n->name.find(name) != std::u16string_view::npos
                && (!best || n->bounds.width() * n->bounds.height() < best->bounds.width() * best->bounds.height()))
                best = n;
        return best;
    }
    at::Window &window() { return *app.windows().front(); }
    at::Rect part(int row, SearchResultsView::Part p) { return results().partBounds(row, p).value_or(at::Rect{}); }
    QString dump() { return str(window().accessibilityTree().dump()); }
    // The glyphs drawn in `c` inside `row` (any row: −1).
    int glyphs(at::Color c, int row = -1)
    {
        const at::Rect r = row < 0 ? at::Rect{} : part(row, SearchResultsView::Part::Row);
        int n = 0;
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *g = std::get_if<at::MonochromeSprite>(&p);
                g && g->color == c && (row < 0 || r.contains(g->bounds.center())))
                ++n;
        return n;
    }
    // A result whose excerpt the model rendered (`html`, `matches` its display positions).
    void setRendered(int row, const std::pair<QString, QVariantList> &excerpt)
    {
        model.item(row)->setData(excerpt.first, SearchResultModel::ExcerptHtmlRole);
        model.item(row)->setData(excerpt.second, SearchResultModel::ExcerptHtmlMatchesRole);
        tw.settle();
    }
    int quads(at::Color c)
    {
        int n = 0;
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == c)
                ++n;
        return n;
    }
};

} // namespace

class TestAtramentSearch : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }
    void resultsDrawn();
    void clicksOpen();
    void currentResult();
    void rowsFollowTheModel();
    void pageInfo_data();
    void pageInfo();
    void lookFromItsMap();
    void kindIcons();
    void laidOutAsTheDelegate();
    void matchesWhereTheModelSays();
    void hoverAndCaptionIcons();
    void farResultRevealedAndRestyled();
    void recentSearchesWhileIdle();
    void recentSearchesInTheLooksInk();
    void pressedRowShown();
    void newLookExcerptRenderedLikeTheNote();
    void newLookMatchesBoldOutsideChipsInTheAccent();
    void newLookKindIconAndFolderMeta();
    void newLookFromItsMap();
    void oldLookUnchanged();
    void newLookCaptionsClampAndMetaFont();
};

// Each result a row — its title (a daily note's date in words), its folder (not a daily note's),
// its excerpt, "Close in meaning", an attachment's place and "Recognized text" — read by screen
// readers as its texts; the matched characters in the accent (on the current row: the text's
// colour, still bold).
void TestAtramentSearch::resultsDrawn()
{
    Harness h;
    QCOMPARE(h.results().drawnRows(), 4);
    const QString dump = h.dump();
    for (const QString &text : {u"Remont mieszkania"_s, u"Projekty"_s, u"kafelki do łazienki"_s, u"wtorek, 13 października 2026"_s,
                                u"zadzwonić do fachowca"_s, u"Close in meaning"_s, u"plaża i słońce"_s,
                                u"Page 3 of 12 · 2 more page(s) match  ·  Recognized text"_s})
        QVERIFY2(dump.contains(text), qPrintable(text + u" in "_s + dump));
    QVERIFY2(!dump.contains(u"\"2026-10-13\""_s), qPrintable(dump));
    for (int r = 1; r < 4; ++r)
        QVERIFY(h.part(r, SearchResultsView::Part::Row).top() >= h.part(r - 1, SearchResultsView::Part::Row).bottom() - 0.5f);
    // The matches of the rows not current: "remont" twice (the daily note's excerpt, the PDF's).
    int matched = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p); g && g->color == h.results().look().match)
            ++matched;
    QCOMPARE(matched, 12);
    // A daily note's folder is not shown (its heading is its date).
    Harness journal;
    journal.model.item(1)->setData(u"journals"_s, SearchResultModel::FolderRole);
    journal.tw.settle();
    QVERIFY2(!journal.dump().contains(u"journals"_s), qPrintable(journal.dump()));
    QCOMPARE(journal.results().rowData(-1).title, QString());
}

// A click opens the result (with Ctrl: its modifiers, a new tab for OpenIn); a middle click: a tab.
void TestAtramentSearch::clicksOpen()
{
    Harness h;
    h.tw.simulateClick(h.part(1, SearchResultsView::Part::Row).center());
    QCOMPARE(h.actions.last(), u"open modifiers=0 row=1"_s);
    at::Modifiers ctrl;
    ctrl.control = true;
    h.tw.simulateClick(h.part(0, SearchResultsView::Part::Title).center(), at::MouseButton::Left, ctrl);
    QCOMPARE(h.actions.last(), u"open modifiers=%1 row=0"_s.arg(int(Qt::ControlModifier)));
    h.tw.simulateClick(h.part(2, SearchResultsView::Part::Row).center(), at::MouseButton::Middle);
    QCOMPARE(h.actions.last(), u"open row=2 target=tab"_s);
}

// The current result (the field's ↑ / ↓): highlighted alone, kept in view.
void TestAtramentSearch::currentResult()
{
    Harness h;
    QCOMPARE(h.results().currentRow(), 0);
    QCOMPARE(h.quads(h.results().look().selected), 1);
    h.view.update(h.app, [](SearchResultsView &v, at::Context<SearchResultsView> &cx) { v.revealRow(2, cx); });
    h.tw.settle();
    QCOMPARE(h.results().currentRow(), 2);
    QCOMPARE(h.quads(h.results().look().selected), 1);
    QVERIFY(h.part(2, SearchResultsView::Part::Row).height() > 0);
}

// A query typed again: the model's rows replaced, the view's with them.
void TestAtramentSearch::rowsFollowTheModel()
{
    Harness h;
    h.model.removeRows(1, 3);
    h.tw.settle();
    QCOMPARE(h.results().drawnRows(), 1);
    h.model.appendRow(result(u"Żółw"_s, u"karmić żółwia sałatą"_s, span(0, 4), span(7, 13)));
    h.tw.settle();
    QCOMPARE(h.results().drawnRows(), 2);
    QVERIFY(h.dump().contains(u"karmić żółwia"_s));
}

// An attachment's place (SearchView's pageInfo).
void TestAtramentSearch::pageInfo_data()
{
    QTest::addColumn<QString>("kind");
    QTest::addColumn<int>("page");
    QTest::addColumn<int>("pages");
    QTest::addColumn<int>("matched");
    QTest::addColumn<QString>("info");
    QTest::newRow("a note") << u"note"_s << 0 << 0 << 0 << QString();
    QTest::newRow("its name") << u"pdf"_s << 1 << 5 << 0 << u"Found by its name"_s;
    QTest::newRow("a PDF's page") << u"pdf"_s << 2 << 5 << 1 << u"Page 2 of 5"_s;
    QTest::newRow("one more page") << u"pdf"_s << 2 << 5 << 2 << u"Page 2 of 5 · 1 more page(s) match"_s;
    QTest::newRow("and more pages") << u"pdf"_s << 2 << 5 << 3 << u"Page 2 of 5 · 2 more page(s) match"_s;
    QTest::newRow("a picture") << u"picture"_s << 0 << 0 << 1 << u"Picture"_s;
    QTest::newRow("a slide") << u"presentation"_s << 4 << 9 << 1 << u"Slide 4 of 9"_s;
    QTest::newRow("slides") << u"presentation"_s << 4 << 9 << 2 << u"Slide 4 of 9 · 1 more slide(s) match"_s;
    QTest::newRow("a document's part") << u"document"_s << 2 << 3 << 4 << u"Part 2 of 3 · 3 more part(s) match"_s;
}

void TestAtramentSearch::pageInfo()
{
    QFETCH(QString, kind);
    QFETCH(int, page);
    QFETCH(int, pages);
    QFETCH(int, matched);
    QFETCH(QString, info);
    SearchResultsView::RowData d;
    d.kind = kind;
    d.page = page;
    d.pageCount = pages;
    d.matchedPages = matched;
    QCOMPARE(SearchResultsView::pageInfo(d), info);
}

void TestAtramentSearch::lookFromItsMap()
{
    const SearchLook defaults;
    const SearchLook look = SearchLook::fromMap({{u"match"_s, QColor(u"#aa0000"_s)}, {u"textSize"_s, 17}, {u"uiFamily"_s, u"X"_s}});
    QCOMPARE(look.match, at::rgb(0xaa0000));
    QCOMPARE(look.textSize, 17.0f);
    QCOMPARE(look.faint, defaults.faint);
    QVERIFY(look.uiFamily == u"X");
}

// The kind's icon: a daily note's calendar, a PDF's file, a picture's image, a note's text.
void TestAtramentSearch::kindIcons()
{
    SearchResultsView::RowData d;
    d.kind = u"note"_s;
    QCOMPARE(SearchResultsView::kindIcon(d), u"file-text"_s);
    d.kind = u"pdf"_s;
    QCOMPARE(SearchResultsView::kindIcon(d), u"file"_s);
    d.kind = u"picture"_s;
    QCOMPARE(SearchResultsView::kindIcon(d), u"image"_s);
    d.kind = u"note"_s;
    d.journalDate = u"2026-10-13"_s;
    QCOMPARE(SearchResultsView::kindIcon(d), u"calendar-days"_s);
}

// A result far below made current is shown; a bigger text from the look measures the rows again,
// the row at the view's top staying there.
void TestAtramentSearch::farResultRevealedAndRestyled()
{
    Harness h;
    for (int k = 0; k < 40; ++k)
        h.model.appendRow(result(u"Wynik %1"_s.arg(k), u"remont numer %1"_s.arg(k), {}, span(0, 6)));
    h.tw.settle();
    const int last = h.model.rowCount() - 1;
    QVERIFY(!h.results().partBounds(last, SearchResultsView::Part::Row));
    h.view.update(h.app, [last](SearchResultsView &v, at::Context<SearchResultsView> &cx) { v.revealRow(last, cx); });
    h.tw.settle();
    QVERIFY(h.results().partBounds(last, SearchResultsView::Part::Row));
    QCOMPARE(h.results().currentRow(), last);
    const auto firstDrawn = [&h, last] {
        int r = 0;
        while (r < last && !h.results().partBounds(r, SearchResultsView::Part::Row))
            ++r;
        return r;
    };
    const int top = firstDrawn();
    QVERIFY(top > 0);
    const float before = h.part(top + 1, SearchResultsView::Part::Row).height();
    h.view.update(h.app, [](SearchResultsView &v, at::Context<SearchResultsView> &cx) {
        SearchLook look = v.look();
        look.textSize = 26;
        look.lineHeight = 36;
        v.setLook(look, cx);
    });
    h.tw.settle();
    QCOMPARE(firstDrawn(), top);
    QVERIFY2(h.part(top + 1, SearchResultsView::Part::Row).height() > before + 10,
             qPrintable(u"%1 → %2"_s.arg(before).arg(h.part(top + 1, SearchResultsView::Part::Row).height())));
}

// A row as SearchView's delegate: inset by the side margin less 8 px, padded 12 px across and 8 px
// down, its title's and excerpt's lines 2 px apart; in a narrow window the title stays on one line,
// the excerpt on two at most, the attachment's place on one.
void TestAtramentSearch::laidOutAsTheDelegate()
{
    Harness h;
    const at::Rect row = h.part(0, SearchResultsView::Part::Row);
    const at::Rect title = h.part(0, SearchResultsView::Part::Title);
    const SearchLook &look = h.results().look();
    QCOMPARE(row.left(), look.sideMargin - 8);
    QCOMPARE(row.width(), 600 - 2 * (look.sideMargin - 8));
    QCOMPARE(title.left() - row.left(), 12.0f);
    QCOMPARE(title.top() - row.top(), 8.0f);
    QCOMPARE(row.height(), 8 + look.lineHeight + 2 + look.lineHeight + 8);
    Harness narrow(240);
    const float pdf = narrow.part(2, SearchResultsView::Part::Row).height();
    QVERIFY2(pdf <= 8 + look.lineHeight + 2 + 2 * look.lineHeight + 2 + look.lineHeight + 8 + 0.5f, qPrintable(QString::number(pdf)));
    QCOMPARE(narrow.part(2, SearchResultsView::Part::Title).height(), look.lineHeight);
}

// The matched characters are where the model's positions say — the first one too, "pl" and "ż"
// apart, positions outside the text ignored —, on any row not current.
void TestAtramentSearch::matchesWhereTheModelSays()
{
    Harness h;
    h.model.item(3)->setData(QVariantList{0, 1, 3, -1, 14, 999}, SearchResultModel::ExcerptMatchesRole);
    h.tw.settle();
    const auto matched = [&h] {
        int n = 0;
        for (const at::Primitive &p : h.tw.lastScene()->primitives())
            if (const auto *g = std::get_if<at::MonochromeSprite>(&p); g && g->color == h.results().look().match)
                ++n;
        return n;
    };
    QCOMPARE(matched(), 12 + 3);
    // Row 0 not current: its title's "Remont" (from position 0) and its excerpt's "remont" too; row
    // 3's in the text's colour now.
    h.view.update(h.app, [](SearchResultsView &v, at::Context<SearchResultsView> &cx) { v.revealRow(3, cx); });
    h.tw.settle();
    QCOMPARE(matched(), 12 + 12);
}

// The pointer over a result not current shows the hover's background, over the current one its
// own; a caption's icon (OCR's, "Close in meaning"'s) drawn in the faint colour.
void TestAtramentSearch::hoverAndCaptionIcons()
{
    Harness h;
    const at::Color hover = h.results().look().hover;
    QCOMPARE(h.quads(hover), 0);
    h.tw.simulateMouseMove(h.part(1, SearchResultsView::Part::Row).center());
    QCOMPARE(h.quads(hover), 1);
    h.tw.simulateMouseMove(h.part(0, SearchResultsView::Part::Row).center());
    QCOMPARE(h.quads(hover), 0);
    QCOMPARE(h.quads(h.results().look().selected), 1);
    const auto faintIcons = [&h](int row) {
        const at::Rect r = h.part(row, SearchResultsView::Part::Row);
        int n = 0;
        for (const at::Primitive &p : h.tw.lastScene()->primitives())
            if (const auto *path = std::get_if<at::PathPrimitive>(&p);
                path && path->color == h.results().look().faint && r.contains(path->bounds.center()))
                ++n;
        return n;
    };
    QVERIFY(faintIcons(2) > 0); // OCR's
    QVERIFY(faintIcons(3) > 0); // "Close in meaning"'s
    QCOMPARE(faintIcons(0), 0);
}

// Nothing typed yet (`idle`): the recent searches from the look's map instead of the results —
// "Recent searches" with its "Clear", a row per search; a row's click asks for its query, "Clear"
// for none left; with none, nothing (SearchView's empty state shows); typing: the results again.
void TestAtramentSearch::recentSearchesWhileIdle()
{
    Harness h;
    const auto lookOf = [](const QStringList &recent, bool idle) {
        return SearchLook::fromMap({{u"recent"_s, recent}, {u"idle"_s, idle}});
    };
    const SearchLook look = lookOf({u"remont"_s, u"żółw"_s}, true);
    QCOMPARE(look.recent, (QStringList{u"remont"_s, u"żółw"_s}));
    QVERIFY(look.idle);
    h.view.update(h.app, [&](SearchResultsView &v, at::Context<SearchResultsView> &cx) { v.setLook(look, cx); });
    h.tw.settle();
    const QString dump = h.dump();
    QVERIFY2(dump.contains(u"heading \"Recent searches\""_s), qPrintable(dump));
    QVERIFY2(!dump.contains(u"Remont mieszkania"_s), qPrintable(dump)); // (no results while idle)
    const at::AccessibilityNode *zolw = h.node(at::Role::Button, u"żółw");
    QVERIFY2(zolw, qPrintable(dump));
    h.tw.simulateClick(zolw->bounds.center());
    QCOMPARE(h.actions.value(0), u"recent query=żółw"_s);
    QCOMPARE(SearchResultsView::partNamed(u"recent"_s), SearchResultsView::Part::Recent);
    QVERIFY(h.part(0, SearchResultsView::Part::Recent).width() > 0);
    const at::AccessibilityNode *clear = h.node(at::Role::Button, u"Clear");
    QVERIFY(clear);
    h.tw.simulateClick(clear->bounds.center());
    QCOMPARE(h.actions.value(1), u"clearRecent"_s);
    // None left: nothing drawn; typing: the results.
    h.view.update(h.app,
                  [&](SearchResultsView &v, at::Context<SearchResultsView> &cx) { v.setLook(lookOf({}, true), cx); });
    h.tw.settle();
    QVERIFY(!h.dump().contains(u"Recent searches"_s));
    h.view.update(h.app, [&](SearchResultsView &v, at::Context<SearchResultsView> &cx) {
        v.setLook(lookOf({u"remont"_s}, false), cx);
    });
    h.tw.settle();
    QVERIFY(!h.dump().contains(u"Recent searches"_s));
    QVERIFY(h.dump().contains(u"Remont mieszkania"_s));
}

// The recent searches' words in the look's ink (a phone at night: they were drawn in the default
// colour, black on the night's ground, so only the history icons showed).
void TestAtramentSearch::recentSearchesInTheLooksInk()
{
    Harness h;
    const SearchLook look = SearchLook::fromMap({{u"recent"_s, QStringList{u"remont"_s, u"żółw"_s}},
                                                 {u"idle"_s, true},
                                                 {u"background"_s, QColor(u"#000000"_s)},
                                                 {u"text"_s, QColor(u"#e8e6e3"_s)}});
    h.view.update(h.app, [&](SearchResultsView &v, at::Context<SearchResultsView> &cx) { v.setLook(look, cx); });
    h.tw.settle();
    // "remont", "żółw" and "Clear": every glyph of theirs in the look's text colour.
    const int inInk = h.glyphs(at::rgb(0xe8e6e3));
    QVERIFY2(inInk >= int(u"remontżółwClear"_s.size()), qPrintable(QString::number(inInk)));
}

// A row held down shows the delegate's pressed background (Theme.bgPressed), gone on release.
void TestAtramentSearch::pressedRowShown()
{
    Harness h;
    const SearchLook look = SearchLook::fromMap({{u"pressed"_s, QColor(u"#334455"_s)}});
    QCOMPARE(look.pressed, at::rgb(0x334455));
    h.view.update(h.app, [&](SearchResultsView &v, at::Context<SearchResultsView> &cx) { v.setLook(look, cx); });
    h.tw.settle();
    const at::Point in = h.part(1, SearchResultsView::Part::Row).center();
    QCOMPARE(h.quads(look.pressed), 0);
    h.tw.simulateMouseDown(in);
    QCOMPARE(h.quads(look.pressed), 1);
    h.tw.simulateMouseUp(in);
    QCOMPARE(h.quads(look.pressed), 0);
}

// The new look: a note's excerpt drawn from the model's rendering — its date chip in words and its
// tag a pill, not "📅 2026-10-16" as typed —; without a rendering (an attachment's, a model without
// a palette) the plain excerpt as before; the old look draws the plain excerpt whatever the model has.
void TestAtramentSearch::newLookExcerptRenderedLikeTheNote()
{
    const QString excerpt = u"farbę na remont 📅 2026-10-16 #remont"_s;
    const auto html = rendered(excerpt, {u"remont"_s});
    Harness h(600, newLookMap(true));
    h.model.item(0)->setData(excerpt, SearchResultModel::ExcerptRole);
    h.setRendered(0, html);
    QVERIFY(h.results().rowData(0).excerptHtml == html.first);
    QCOMPARE(h.results().rowData(0).excerptHtmlMatches, html.second);
    const QString dump = h.dump();
    QVERIFY2(!dump.contains(u"2026-10-16"_s), qPrintable(dump));
    QVERIFY2(dump.contains(u"farbę na remont"_s) && dump.contains(u"📅"_s) && dump.contains(u"#remont"_s), qPrintable(dump));
    // The tag a pill of its colour (one shape, its matched words bold inside it), its words in its colour.
    QCOMPARE(h.quads(at::rgba(0x6a4bd621)), 1);
    QVERIFY(h.glyphs(at::rgb(0x6a4bd6), 0) >= 7);
    // The PDF's excerpt has no rendering: plain, as typed.
    QVERIFY2(dump.contains(u"przed remontem wyłącz prąd"_s), qPrintable(dump));
    // The old look: the plain excerpt as typed.
    Harness old(600, newLookMap(false));
    old.model.item(0)->setData(excerpt, SearchResultModel::ExcerptRole);
    old.setRendered(0, html);
    QVERIFY2(old.dump().contains(excerpt), qPrintable(old.dump()));
    QCOMPARE(old.quads(at::rgba(0x6a4bd621)), 0);
}

// The matched words of a rendered excerpt bold — in the accent where the text is plain; inside a
// chip or a tag in its own colour (one job per colour) —; positions outside the text skipped; on the
// current row the text's colour.
void TestAtramentSearch::newLookMatchesBoldOutsideChipsInTheAccent()
{
    const QString excerpt = u"farbę na remont #remont"_s;
    auto html = rendered(excerpt, {u"remont"_s});
    QCOMPARE(html.second.size(), 12); // (the plain word's and the tag's)
    html.second.append(-1);
    html.second.append(999);
    Harness h(600, newLookMap(true));
    h.model.item(0)->setData(excerpt, SearchResultModel::ExcerptRole);
    h.model.item(0)->setData(QVariantList(), SearchResultModel::TitleMatchesRole);
    h.setRendered(1, html);
    h.setRendered(0, html);
    const at::Color match = h.results().look().match;
    // Row 1 not current: only the plain "remont" in the accent (the tag's in the tag's colour).
    QCOMPARE(h.glyphs(match, 1), 6);
    QCOMPARE(h.glyphs(at::rgb(0x6a4bd6), 1), 7);
    // Row 0 current: none in the accent.
    QCOMPARE(h.glyphs(match, 0), 0);
    // The plain one and the tag's both bold: wider than the same words not matched.
    Harness plain(600, newLookMap(true));
    plain.model.item(1)->setData(excerpt, SearchResultModel::ExcerptRole);
    plain.setRendered(1, {html.first, QVariantList()});
    const auto widthOf = [](Harness &x) {
        float right = 0;
        const at::Rect r = x.part(1, SearchResultsView::Part::Row);
        const at::Rect title = x.part(1, SearchResultsView::Part::Title);
        for (const at::Primitive &p : x.tw.lastScene()->primitives())
            if (const auto *g = std::get_if<at::MonochromeSprite>(&p);
                g && r.contains(g->bounds.center()) && g->bounds.top() >= title.bottom())
                right = std::max(right, g->bounds.right());
        return right;
    };
    QVERIFY2(widthOf(h) > widthOf(plain) + 2, qPrintable(u"%1 vs %2"_s.arg(widthOf(h)).arg(widthOf(plain))));
}

// The new look's row: the kind's icon in ink faint left of the title's line, the folder in meta at
// the line's end with the notebook's own folders named ("templates" → "Templates"; a daily note's
// none), narrower on a narrow window; the old look's icon muted, the folder as it is.
void TestAtramentSearch::newLookKindIconAndFolderMeta()
{
    Harness h(600, newLookMap(true));
    h.model.item(0)->setData(u"templates/zadania"_s, SearchResultModel::FolderRole);
    h.model.item(1)->setData(u"journals"_s, SearchResultModel::FolderRole);
    h.tw.settle();
    const QString dump = h.dump();
    QVERIFY2(dump.contains(u"Templates/zadania"_s) && !dump.contains(u"templates/zadania"_s), qPrintable(dump));
    QVERIFY2(!dump.contains(u"Journal"_s) && !dump.contains(u"journals"_s), qPrintable(dump));
    QCOMPARE(h.results().folderShown(h.results().rowData(1)), QString());
    const SearchLook &look = h.results().look();
    // The icon at the start of the title's line (the new look's beside it, the old one's at its
    // start) in colour `c`.
    const auto iconLeftOfTitle = [](Harness &x, at::Color c) {
        const at::Rect title = x.part(0, SearchResultsView::Part::Title);
        int n = 0;
        for (const at::Primitive &p : x.tw.lastScene()->primitives())
            if (const auto *path = std::get_if<at::PathPrimitive>(&p); path && path->color == c
                && path->bounds.right() <= title.left() + 17 && path->bounds.top() >= title.top() - 1
                && path->bounds.bottom() <= title.bottom() + 1)
                ++n;
        return n;
    };
    QVERIFY(iconLeftOfTitle(h, look.faint) > 0);
    QCOMPARE(iconLeftOfTitle(h, look.muted), 0);
    // The folder's text at the end of the title's line.
    const at::Rect title = h.part(0, SearchResultsView::Part::Title);
    float folderRight = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p);
            g && g->color == look.faint && title.contains(g->bounds.center()))
            folderRight = std::max(folderRight, g->bounds.right());
    const at::Rect row0 = h.part(0, SearchResultsView::Part::Row);
    QVERIFY2(folderRight >= row0.right() - 12 - 2, qPrintable(u"%1 vs %2"_s.arg(folderRight).arg(row0.right()))); // (at the line's end)
    // Narrow: the folder takes at most 120 px.
    Harness narrow(400, newLookMap(true));
    narrow.model.item(0)->setData(u"Projekty/Bardzo długa nazwa folderu z remontem"_s, SearchResultModel::FolderRole);
    narrow.tw.settle();
    const at::Rect t = narrow.part(0, SearchResultsView::Part::Title);
    float left = t.right();
    for (const at::Primitive &p : narrow.tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p);
            g && g->color == look.faint && t.contains(g->bounds.center()))
            left = std::min(left, g->bounds.left());
    QVERIFY2(t.right() - left <= 120 + 1, qPrintable(QString::number(t.right() - left)));
    // The old look: the icon muted, the folder as it is.
    Harness old(600, newLookMap(false));
    old.model.item(0)->setData(u"templates/zadania"_s, SearchResultModel::FolderRole);
    old.tw.settle();
    QVERIFY(old.dump().contains(u"templates/zadania"_s));
    QCOMPARE(iconLeftOfTitle(old, look.faint), 0);
    QVERIFY(iconLeftOfTitle(old, look.muted) > 0);
}

void TestAtramentSearch::newLookFromItsMap()
{
    const SearchLook look = SearchLook::fromMap({{u"newLook"_s, true},
                                                 {u"link"_s, QColor(u"#112233"_s)},
                                                 {u"metaSize"_s, 12},
                                                 {u"rowRadius"_s, 5},
                                                 {u"narrowWidth"_s, 500},
                                                 {u"textFamily"_s, u"Brulion Literata"_s},
                                                 {u"metaFamily"_s, u"Brulion JetBrains Mono"_s},
                                                 {u"systemFolders"_s, true},
                                                 {u"journalsFolder"_s, u"Dni"_s}});
    QVERIFY(look.newLook);
    QCOMPARE(look.link, at::rgb(0x112233));
    QCOMPARE(look.metaSize, 12.0f);
    QCOMPARE(look.rowRadius, 5.0f);
    QCOMPARE(look.narrowWidth, 500.0f);
    QVERIFY(look.textFamily == u"Brulion Literata");
    QVERIFY(look.metaFamily == u"Brulion JetBrains Mono");
    QCOMPARE(look.folderNames, (QVariantMap{{u"templates"_s, u"Templates"_s}})); // (journals renamed: its own)
    const SearchLook defaults = SearchLook::fromMap({});
    QVERIFY(!defaults.newLook);
    QVERIFY(defaults.folderNames.isEmpty());
    QVERIFY(defaults.textFamily.empty());
    QCOMPARE(SearchLook::fromMap({{u"systemFolders"_s, true}}).folderNames.size(), 2);
}

// The old look stays as it was: the new look's fields in the map (off) and the model's renderings
// change nothing drawn — the same primitives, in the same places, as without them.
void TestAtramentSearch::oldLookUnchanged()
{
    const QVariantMap base{{u"textSize"_s, 15}, {u"radius"_s, 10}, {u"uiFamily"_s, u"Brulion Inter"_s}};
    QVariantMap withFields = base;
    withFields.insert(newLookMap(false));
    Harness before(600, base);
    Harness after(600, withFields);
    after.setRendered(0, rendered(u"kafelki do łazienki i remont kuchni #dom"_s, {u"remont"_s}));
    after.model.item(1)->setData(u"templates"_s, SearchResultModel::FolderRole);
    before.model.item(1)->setData(u"templates"_s, SearchResultModel::FolderRole);
    before.tw.settle();
    after.tw.settle();
    QCOMPARE(after.results().look().radius, 10.0f);
    QVERIFY(before.tw.lastScene()->primitives() == after.tw.lastScene()->primitives());
    QCOMPARE(after.dump(), before.dump());
}

// The new look keeps a result's captions ("Close in meaning", an attachment's page), clamps a long
// rendered excerpt to two lines, sets the folder in the meta font (wider glyphs in JetBrains Mono)
// and gives it its full width from 600 px on.
void TestAtramentSearch::newLookCaptionsClampAndMetaFont()
{
    Harness h(600, newLookMap(true));
    const QString dump = h.dump();
    QVERIFY2(dump.contains(u"Close in meaning"_s) && dump.contains(u"Page 3 of 12"_s), qPrintable(dump));
    // Two lines at most.
    QString longText;
    for (int k = 0; k < 30; ++k)
        longText += u"remont kuchni i łazienki "_s;
    h.model.item(3)->setData(longText, SearchResultModel::ExcerptRole);
    h.setRendered(3, rendered(longText, {}));
    const SearchLook &look = h.results().look();
    const at::Rect row = h.part(3, SearchResultsView::Part::Row);
    const at::Rect title = h.part(3, SearchResultsView::Part::Title);
    // (The row: its title, two lines of excerpt, "Close in meaning", its padding.)
    QVERIFY2(row.bottom() - title.bottom() <= 2 + 2 * look.lineHeight + 2 + look.lineHeight + 8 + 1,
             qPrintable(QString::number(row.bottom() - title.bottom())));
    // An attachment's excerpt (never rendered) too: its title, two lines, its page, its padding.
    h.model.item(2)->setData(longText, SearchResultModel::ExcerptRole);
    h.tw.settle();
    const at::Rect pdf = h.part(2, SearchResultsView::Part::Row);
    const at::Rect pdfTitle = h.part(2, SearchResultsView::Part::Title);
    QVERIFY2(pdf.bottom() - pdfTitle.bottom() <= 2 + 2 * look.lineHeight + 2 + look.lineHeight + 8 + 1,
             qPrintable(QString::number(pdf.bottom() - pdfTitle.bottom())));
    // A match at the rendered text's very start is marked too.
    h.model.item(1)->setData(u"remont kuchni"_s, SearchResultModel::ExcerptRole);
    h.setRendered(1, rendered(u"remont kuchni"_s, {u"remont"_s}));
    QCOMPARE(h.glyphs(look.match, 1), 6);
    // The folder's glyphs in the meta font: wider than the UI font's; at 600 px not cut to 120.
    const QString folder = u"iiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiii"_s;
    const auto folderWidth = [&folder](const QString &family) {
        QVariantMap map = newLookMap(true);
        map.insert(u"metaFamily"_s, family);
        Harness x(600, map);
        x.model.item(0)->setData(folder, SearchResultModel::FolderRole);
        x.tw.settle();
        const at::Rect t = x.part(0, SearchResultsView::Part::Title);
        float left = t.right(), right = t.left();
        for (const at::Primitive &p : x.tw.lastScene()->primitives())
            if (const auto *g = std::get_if<at::MonochromeSprite>(&p);
                g && g->color == x.results().look().faint && t.contains(g->bounds.center())) {
                left = std::min(left, g->bounds.left());
                right = std::max(right, g->bounds.right());
            }
        return right - left;
    };
    const float mono = folderWidth(u"Brulion JetBrains Mono"_s);
    const float ui = folderWidth(u"Brulion Inter"_s);
    QVERIFY2(mono > ui + 20, qPrintable(u"%1 vs %2"_s.arg(mono).arg(ui)));
    QVERIFY2(mono > 140, qPrintable(QString::number(mono)));
}

QTEST_GUILESS_MAIN(TestAtramentSearch)
#include "tst_atrament_search.moc"
