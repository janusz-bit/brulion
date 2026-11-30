// Code mode's diff drawn by Atrament (docs/ATRAMENT.md "The views in Atrament (M3)", step 10;
// views/atrament/diffview.h): CodeGit.diffRows' rows from the look's map — parsed where they enter
// and only when the list is another one —, each kind's look in both layouts, changed words and found
// text marked, wrapped lines' heights, what a click, a hunk's buttons, "N unchanged lines" and the
// keys ask, the current match shown, what screen readers are told.
#include "diffview.h"
#include "pageicons.h"
#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QTest>

#include <algorithm>
#include <memory>
#include <optional>

using namespace brulion;
using namespace brulion::views::atr;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;

namespace {

std::shared_ptr<at::FontCollection> loadFonts()
{
    static std::shared_ptr<at::FontCollection> fonts = [] {
        auto f = std::make_shared<at::FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        for (const char *file :
             {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf", "ui/BrulionJetBrainsMono-Regular.ttf"})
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

QVariantList segs(std::initializer_list<std::pair<QString, bool>> pieces)
{
    QVariantList out;
    for (const auto &[text, changed] : pieces)
        out.append(QVariantMap{{u"text"_s, text}, {u"changed"_s, changed}});
    return out;
}

// A row as gitdiffrows.h gives it: every key.
QVariantMap row(const QString &kind, int oldNo, int newNo, const QString &line, const QVariantMap &more = {})
{
    QVariantMap m{{u"kind"_s, kind},
                  {u"hunk"_s, 0},
                  {u"oldNo"_s, oldNo},
                  {u"newNo"_s, newNo},
                  {u"line"_s, line},
                  {u"leftLine"_s, QString()},
                  {u"rightLine"_s, QString()},
                  {u"segs"_s, QVariantList()},
                  {u"leftSegs"_s, QVariantList()},
                  {u"rightSegs"_s, QVariantList()},
                  {u"hiddenLines"_s, 0},
                  {u"oldFirst"_s, 0},
                  {u"oldLast"_s, 0},
                  {u"newFirst"_s, 0},
                  {u"newLast"_s, 0}};
    for (auto it = more.cbegin(); it != more.cend(); ++it)
        m[it.key()] = it.value();
    return m;
}

// A unified diff of a shopping list: a hunk, a line kept, one changed (removed, added), one added, then
// eight unchanged lines folded.
QVariantList unifiedSample()
{
    return {row(u"hunk"_s, 0, 0, u"@@ -1,2 +1,3 @@"_s,
                {{u"oldFirst"_s, 1}, {u"oldLast"_s, 2}, {u"newFirst"_s, 1}, {u"newLast"_s, 3}}),
            row(u"equal"_s, 1, 1, u"- [ ] chleb"_s),
            row(u"delete"_s, 2, 0, u"- [ ] mleko 2%"_s,
                {{u"segs"_s, segs({{u"- [ ] mleko "_s, false}, {u"2%"_s, true}})}}),
            row(u"insert"_s, 0, 2, u"- [ ] mleko 3,2%"_s,
                {{u"segs"_s, segs({{u"- [ ] mleko "_s, false}, {u"3,2%"_s, true}})}}),
            row(u"insert"_s, 0, 3, u"- [ ] żółty ser"_s),
            row(u"skip"_s, 0, 0, QString(), {{u"hunk"_s, -1}, {u"hiddenLines"_s, 8}})};
}

QVariantList splitSample()
{
    return {row(u"hunk"_s, 0, 0, u"@@ -1,2 +1,3 @@"_s),
            row(u"equal"_s, 1, 1, QString(), {{u"leftLine"_s, u"- [ ] chleb"_s}, {u"rightLine"_s, u"- [ ] chleb"_s}}),
            row(u"change"_s, 2, 2, QString(),
                {{u"leftLine"_s, u"- [ ] mleko 2%"_s},
                 {u"rightLine"_s, u"- [ ] mleko 3,2%"_s},
                 {u"leftSegs"_s, segs({{u"- [ ] mleko "_s, false}, {u"2%"_s, true}})},
                 {u"rightSegs"_s, segs({{u"- [ ] mleko "_s, false}, {u"3,2%"_s, true}})}}),
            row(u"insert"_s, 0, 3, QString(), {{u"rightLine"_s, u"- [ ] żółty ser"_s}})};
}

// Colours a test tells apart.
QVariantMap look(const QVariantList &rows, const QVariantMap &more = {})
{
    QVariantMap m{{u"rows"_s, rows},
                  {u"delBg"_s, QColor(0xff, 0xd0, 0xd0)},
                  {u"addBg"_s, QColor(0xd0, 0xff, 0xd0)},
                  {u"sunken"_s, QColor(0xe0, 0xe0, 0xe0)},
                  {u"mark"_s, QColor(0xff, 0xff, 0x00)},
                  {u"selection"_s, QColor(0x00, 0x00, 0xff, 0x40)},
                  {u"delStrong"_s, QColor(0xff, 0x80, 0x80)},
                  {u"addStrong"_s, QColor(0x80, 0xff, 0x80)}};
    for (auto it = more.cbegin(); it != more.cend(); ++it)
        m[it.key()] = it.value();
    return m;
}

struct Harness {
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<DiffView> view;
    QStringList actions; // "action key=value …"

    explicit Harness(const QVariantMap &map, at::Size size = {640, 400}) : tw(platform->newWindow(size, 1))
    {
        view = app.newEntity<DiffView>(nullptr);
        view.update(app, [this](DiffView &v, at::Context<DiffView> &) {
            v.onAction = [this](const QString &action, const QVariantMap &args) {
                QStringList parts{action};
                for (auto it = args.cbegin(); it != args.cend(); ++it)
                    parts.append(it.key() + u'=' + it.value().toString());
                actions.append(parts.join(u' '));
            };
        });
        setLook(map);
        app.openWindow(tw, view);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    at::Window &window() { return *app.windows().front(); }
    void setLook(const QVariantMap &map)
    {
        view.update(app, [&map](DiffView &v, at::Context<DiffView> &cx) { v.setLook(DiffLook::fromMap(map), cx); });
        if (!app.windows().empty())
            tw.settle();
    }
    const at::AccessibilityNode *node(at::Role role, std::u16string_view name)
    {
        for (const at::AccessibilityNode *n : window().accessibilityTree().nodes())
            if (n->role == role && n->name.find(name) != std::u16string_view::npos)
                return n;
        return nullptr;
    }
    QString dump() { return str(window().accessibilityTree().dump()); }
    at::Rect part(int row, DiffView::Part part) { return view.read(app).partBounds(row, part).value_or(at::Rect{}); }
    // The quads of `c` within `r`.
    int quadsIn(at::Color c, at::Rect r)
    {
        int n = 0;
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p);
                q && q->background.color == c && r.contains(q->bounds.center()))
                ++n;
        return n;
    }
};

at::Color rgb(int r, int g, int b, int a = 255)
{
    return at::Color{r / 255.0f, g / 255.0f, b / 255.0f, a / 255.0f};
}

} // namespace

class TestAtramentDiff : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }
    void rowsParsed();
    void rowsParsedOnlyWhenAnotherList();
    void lineSpans_data();
    void lineSpans();
    void unifiedRows();
    void splitRows();
    void hunkButtonsAsk();
    void skipRowExpands();
    void clickSelects();
    void selectedRowsTinted();
    void currentMatchMarkedAndShown();
    void wrappedLinesAreTaller();
    void keysAsk();
    void revealRowScrollsTheLeast();
    void numbersAndSigns();
    void longPressExtendsAndPartsByName();
    void sidewaysScroll();
    void noSidewaysScrollWrappedOrSplit();
    void fingerAcrossMovesTheLines();
    void fingerDragsPressNothing();
    void wordsInTheUiFamily();
    void tabThroughHunkButtons();
};

void TestAtramentDiff::rowsParsed()
{
    const DiffLook l = DiffLook::fromMap(look(unifiedSample()));
    QCOMPARE(l.rows.size(), 6);
    Harness h(look(unifiedSample()));
    const std::vector<DiffRow> &rows = h.view.read(h.app).rows();
    QCOMPARE(int(rows.size()), 6);
    QVERIFY(rows[0].kind == DiffKind::Hunk);
    QCOMPARE(rows[0].line, u"@@ -1,2 +1,3 @@"_s);
    QCOMPARE(rows[0].newLast, 3);
    QVERIFY(rows[2].kind == DiffKind::Delete);
    QCOMPARE(rows[2].oldNo, 2);
    QCOMPARE(rows[2].newNo, 0);
    QCOMPARE(int(rows[2].segs.size()), 2);
    QCOMPARE(rows[2].segs[1].text, u"2%"_s);
    QVERIFY(rows[2].segs[1].changed && !rows[2].segs[0].changed);
    QVERIFY(rows[5].kind == DiffKind::Skip);
    QCOMPARE(rows[5].hiddenLines, 8);
    // A kind not among gitdiffrows.h's: an equal line.
    QVERIFY(DiffRow::fromMap(row(u"conflict"_s, 1, 1, u"x"_s)).kind == DiffKind::Equal);
}

// A new selection, match or query keeps the rows parsed; another list parses them again.
void TestAtramentDiff::rowsParsedOnlyWhenAnotherList()
{
    const QVariantList rows = unifiedSample();
    Harness h(look(rows));
    QCOMPARE(h.view.read(h.app).parses(), 1);
    h.setLook(look(rows, {{u"selFirst"_s, 1}, {u"selLast"_s, 2}, {u"query"_s, u"mleko"_s}}));
    QCOMPARE(h.view.read(h.app).parses(), 1);
    QVariantList other = rows;
    other.removeLast();
    h.setLook(look(other));
    QCOMPARE(h.view.read(h.app).parses(), 2);
    QCOMPARE(int(h.view.read(h.app).rows().size()), 5);
}

void TestAtramentDiff::lineSpans_data()
{
    QTest::addColumn<QString>("line");
    QTest::addColumn<QVariantList>("segs");
    QTest::addColumn<QString>("query");
    QTest::addColumn<QString>("expected"); // "from-to:s|m …" (s strong, m mark)
    QTest::newRow("nothing marked") << u"- [ ] chleb"_s << QVariantList() << QString() << QString();
    QTest::newRow("changed words") << u"- [ ] mleko 2%"_s << segs({{u"- [ ] mleko "_s, false}, {u"2%"_s, true}})
                                   << QString() << u"12-14:s"_s;
    QTest::newRow("found, ignoring case") << u"Żółw i żółw"_s << QVariantList() << u"ŻÓŁW"_s << u"0-4:m 7-11:m"_s;
    QTest::newRow("both") << u"mleko 2%"_s << segs({{u"mleko "_s, false}, {u"2%"_s, true}}) << u"mleko"_s
                          << u"6-8:s 0-5:m"_s;
    QTest::newRow("query not there") << u"chleb"_s << QVariantList() << u"ser"_s << QString();
    QTest::newRow("an empty changed piece")
            << u"chleb"_s << segs({{u"chleb"_s, false}, {QString(), true}}) << QString() << QString();
}

void TestAtramentDiff::lineSpans()
{
    QFETCH(QString, line);
    QFETCH(QVariantList, segs);
    QFETCH(QString, query);
    QFETCH(QString, expected);
    const at::Color strong = rgb(255, 0, 0), mark = rgb(255, 255, 0);
    std::vector<DiffSeg> pieces;
    for (const QVariant &s : segs)
        pieces.push_back({s.toMap().value(u"text"_s).toString(), s.toMap().value(u"changed"_s).toBool()});
    QStringList got;
    for (const at::TextSpan &span : diffLineSpans(line, pieces, query, strong, mark)) {
        QVERIFY(span.style.background && *span.style.background);
        const at::Color c = (*span.style.background)->color;
        got.append(u"%1-%2:%3"_s.arg(span.range.start).arg(span.range.end).arg(c == strong ? u"s"_s : u"m"_s));
    }
    QCOMPARE(got.join(u' '), expected);
}

// One below the other: the removed line on the delete tint, the added ones on the add tint, the kept
// one on none; for screen readers "Removed: …", "Added: …", the line.
void TestAtramentDiff::unifiedRows()
{
    Harness h(look(unifiedSample()));
    QVERIFY(h.quadsIn(rgb(0xff, 0xd0, 0xd0), h.part(2, DiffView::Part::Row)) > 0);
    QVERIFY(h.quadsIn(rgb(0xd0, 0xff, 0xd0), h.part(3, DiffView::Part::Row)) > 0);
    QCOMPARE(h.quadsIn(rgb(0xff, 0xd0, 0xd0), h.part(1, DiffView::Part::Row)), 0);
    QCOMPARE(h.quadsIn(rgb(0xd0, 0xff, 0xd0), h.part(1, DiffView::Part::Row)), 0);
    QVERIFY2(h.node(at::Role::ListItem, u"Removed: - [ ] mleko 2%"), qPrintable(h.dump()));
    QVERIFY(h.node(at::Role::ListItem, u"Added: - [ ] żółty ser"));
    QVERIFY(h.node(at::Role::ListItem, u"- [ ] chleb"));
    // The line's text after both gutters and the sign.
    QVERIFY(h.part(2, DiffView::Part::Text).left() >= 2 * h.view.read(h.app).gutterWidth() + 16 - 0.5f);
    // The hunk's header and the fold on the sunken band.
    QVERIFY(h.quadsIn(rgb(0xe0, 0xe0, 0xe0), h.part(0, DiffView::Part::Row)) > 0);
    QVERIFY(h.quadsIn(rgb(0xe0, 0xe0, 0xe0), h.part(5, DiffView::Part::Row)) > 0);
}

// Side by side: a changed line's left half on the delete tint and its right half on the add tint, an
// added line's left half sunken; "Before: … After: …".
void TestAtramentDiff::splitRows()
{
    Harness h(look(splitSample(), {{u"split"_s, true}}));
    const at::Rect change = h.part(2, DiffView::Part::Row);
    const float half = change.left() + change.width() / 2;
    const at::Rect left = at::Rect::fromLTRB(change.left(), change.top(), half, change.bottom());
    const at::Rect right = at::Rect::fromLTRB(half, change.top(), change.right(), change.bottom());
    QVERIFY(h.quadsIn(rgb(0xff, 0xd0, 0xd0), left) > 0);
    QVERIFY(h.quadsIn(rgb(0xd0, 0xff, 0xd0), right) > 0);
    QCOMPARE(h.quadsIn(rgb(0xd0, 0xff, 0xd0), left), 0);
    const at::Rect insert = h.part(3, DiffView::Part::Row);
    QVERIFY(h.quadsIn(rgb(0xe0, 0xe0, 0xe0), at::Rect::fromLTRB(insert.left(), insert.top(), half, insert.bottom()))
            > 0);
    QVERIFY2(h.node(at::Role::ListItem, u"Before: - [ ] mleko 2%. After: - [ ] mleko 3,2%"), qPrintable(h.dump()));
    QVERIFY(h.node(at::Role::ListItem, u"- [ ] chleb"));
}

// A hunk's buttons, those the file allows: Stage, Discard and Revert the new side's lines, Unstage the
// old side's.
void TestAtramentDiff::hunkButtonsAsk()
{
    Harness h(look(unifiedSample(), {{u"canStage"_s, true}, {u"canDiscard"_s, true}}));
    QVERIFY(!h.node(at::Role::Button, u"Unstage"));
    QVERIFY(!h.node(at::Role::Button, u"Revert"));
    const at::AccessibilityNode *stage = h.node(at::Role::Button, u"Stage");
    QVERIFY2(stage, qPrintable(h.dump()));
    h.tw.simulateClick(stage->bounds.center());
    QCOMPARE(h.actions.last(), u"hunk action=stage first=1 last=3"_s);
    h.tw.simulateClick(h.part(0, DiffView::Part::Discard).center());
    QCOMPARE(h.actions.last(), u"hunk action=discard first=1 last=3"_s);
    h.setLook(look(unifiedSample(), {{u"canUnstage"_s, true}, {u"canRevert"_s, true}}));
    QVERIFY(!h.view.read(h.app).partBounds(0, DiffView::Part::Stage));
    h.tw.simulateClick(h.part(0, DiffView::Part::Unstage).center());
    QCOMPARE(h.actions.last(), u"hunk action=unstage first=1 last=2"_s);
    h.tw.simulateClick(h.part(0, DiffView::Part::Revert).center());
    QCOMPARE(h.actions.last(), u"hunk action=revert first=1 last=3"_s);
    QCOMPARE(h.actions.size(), 4); // (a button's click is not the row's too)
}

void TestAtramentDiff::skipRowExpands()
{
    Harness h(look(unifiedSample()));
    // (Its words in the plural the translation gives: none in a test, "line(s)".)
    const at::AccessibilityNode *skip = h.node(at::Role::Button, u"8 unchanged line");
    QVERIFY2(skip, qPrintable(h.dump()));
    h.tw.simulateClick(skip->bounds.center());
    QCOMPARE(h.actions, (QStringList{u"expand"_s}));
}

// A click on a line selects it, Shift+click extends; a hunk's header and the fold select nothing.
void TestAtramentDiff::clickSelects()
{
    Harness h(look(unifiedSample()));
    h.tw.simulateClick(h.part(2, DiffView::Part::Text).center());
    QCOMPARE(h.actions.last(), u"select extend=false row=2"_s);
    at::Modifiers shift;
    shift.shift = true;
    h.tw.simulateClick(h.part(4, DiffView::Part::Text).center(), at::MouseButton::Left, shift);
    QCOMPARE(h.actions.last(), u"select extend=true row=4"_s);
    const int asked = int(h.actions.size());
    const at::Rect hunk = h.part(0, DiffView::Part::Row);
    h.tw.simulateClick({hunk.left() + 20, hunk.center().y});
    QCOMPARE(int(h.actions.size()), asked);
}

void TestAtramentDiff::selectedRowsTinted()
{
    Harness h(look(unifiedSample(), {{u"selFirst"_s, 2}, {u"selLast"_s, 3}}));
    const at::Color selection = rgb(0, 0, 0xff, 0x40);
    QVERIFY(h.quadsIn(selection, h.part(2, DiffView::Part::Row)) > 0);
    QVERIFY(h.quadsIn(selection, h.part(3, DiffView::Part::Row)) > 0);
    QCOMPARE(h.quadsIn(selection, h.part(1, DiffView::Part::Row)), 0);
    QCOMPARE(h.quadsIn(selection, h.part(4, DiffView::Part::Row)), 0);
}

// The current match's row on the mark colour; showRow puts a far one in the middle of the view.
void TestAtramentDiff::currentMatchMarkedAndShown()
{
    QVariantList rows;
    for (int i = 1; i <= 200; ++i)
        rows.append(row(u"equal"_s, i, i, u"wiersz %1"_s.arg(i)));
    Harness h(look(rows, {{u"currentMatch"_s, 150}, {u"query"_s, u"wiersz 150"_s}}));
    QVERIFY(!h.view.read(h.app).partBounds(150, DiffView::Part::Row));
    h.view.update(h.app, [](DiffView &v, at::Context<DiffView> &cx) { v.showRow(150, cx); });
    h.tw.settle();
    const at::Rect shown = h.part(150, DiffView::Part::Row);
    QVERIFY(shown.height() > 0);
    QVERIFY2(std::abs(shown.center().y - 200) < shown.height(), qPrintable(QString::number(shown.center().y)));
    QVERIFY(h.quadsIn(rgb(0xff, 0xff, 0x00), shown) > 0);
    QCOMPARE(h.view.read(h.app).currentRow(), 150);
}

// Wrapped (the default), a long line is as tall as its lines; not wrapped, one line.
void TestAtramentDiff::wrappedLinesAreTaller()
{
    const QString longLine = u"- [ ] "_s + u"zażółć gęślą jaźń "_s.repeated(12);
    const QVariantList rows{row(u"equal"_s, 1, 1, u"krótki"_s), row(u"insert"_s, 0, 2, longLine)};
    Harness h(look(rows));
    const float shortRow = h.part(0, DiffView::Part::Row).height();
    QVERIFY2(h.part(1, DiffView::Part::Row).height() > 2 * shortRow - 4,
             qPrintable(u"%1 %2"_s.arg(shortRow).arg(h.part(1, DiffView::Part::Row).height())));
    h.setLook(look(rows, {{u"wrap"_s, false}}));
    QVERIFY(std::abs(h.part(1, DiffView::Part::Row).height() - shortRow) < 1);
}

void TestAtramentDiff::keysAsk()
{
    // (With a hunk's button: the keys that are not Tab still not the buttons'.)
    Harness h(look(unifiedSample(), {{u"canStage"_s, true}}));
    h.tw.simulateClick(h.part(1, DiffView::Part::Text).center()); // (the view has the keys)
    QVERIFY(h.tw.simulateKeystrokes(u"escape"));
    QCOMPARE(h.actions.last(), u"escape"_s);
    QVERIFY(h.tw.simulateKeystrokes(u"ctrl-f"));
    QCOMPARE(h.actions.last(), u"find"_s);
    // Other keys are not the view's.
    const int asked = int(h.actions.size());
    QVERIFY(!h.tw.simulateKeystrokes(u"x"));
    QCOMPARE(int(h.actions.size()), asked);
}

// revealRow: the least scroll that shows a row (it ends at the view's bottom); a row out of range,
// nothing.
void TestAtramentDiff::revealRowScrollsTheLeast()
{
    QVariantList rows;
    for (int i = 1; i <= 200; ++i)
        rows.append(row(u"equal"_s, i, i, u"wiersz %1"_s.arg(i)));
    Harness h(look(rows));
    auto reveal = [&h](int r) {
        h.view.update(h.app, [r](DiffView &v, at::Context<DiffView> &cx) { v.revealRow(r, cx); });
        h.tw.settle();
    };
    reveal(500);
    reveal(200);
    reveal(-1);
    QVERIFY(h.part(0, DiffView::Part::Row).height() > 0);
    reveal(60);
    const at::Rect shown = h.part(60, DiffView::Part::Row);
    QVERIFY(shown.height() > 0);
    QVERIFY2(std::abs(shown.bottom() - 400) < 1, qPrintable(QString::number(shown.bottom())));
    QVERIFY(!h.view.read(h.app).partBounds(0, DiffView::Part::Row));
    // (The first row too: back at the top.)
    reveal(0);
    QVERIFY(std::abs(h.part(0, DiffView::Part::Row).top()) < 1);
    h.view.update(h.app, [](DiffView &v, at::Context<DiffView> &cx) { v.showRow(150, cx); });
    h.tw.settle();
    h.view.update(h.app, [](DiffView &v, at::Context<DiffView> &cx) { v.showRow(0, cx); });
    h.tw.settle();
    QVERIFY(h.part(0, DiffView::Part::Row).height() > 0);
}

// The numbers: a side's gutter empty where the line has no number there (no "0"); the sign in the
// delete / insert colour, none on a kept line.
void TestAtramentDiff::numbersAndSigns()
{
    Harness h(look(unifiedSample(), {{u"delFg"_s, QColor(0xc0, 0, 0)}, {u"addFg"_s, QColor(0, 0x90, 0)}}));
    const float gutter = h.view.read(h.app).gutterWidth();
    auto glyphs = [&h](at::Rect r, std::optional<at::Color> colour = {}) {
        int n = 0;
        for (const at::Primitive &p : h.tw.lastScene()->primitives())
            if (const auto *g = std::get_if<at::MonochromeSprite>(&p);
                g && r.contains(g->bounds.center()) && (!colour || g->color == *colour))
                ++n;
        return n;
    };
    auto column = [](at::Rect row, float from, float to) {
        return at::Rect::fromLTRB(row.left() + from, row.top(), row.left() + to, row.bottom());
    };
    const at::Rect removed = h.part(2, DiffView::Part::Row), added = h.part(3, DiffView::Part::Row),
                   kept = h.part(1, DiffView::Part::Row);
    QVERIFY(glyphs(column(removed, 0, gutter)) > 0);
    QCOMPARE(glyphs(column(removed, gutter, 2 * gutter)), 0);
    QCOMPARE(glyphs(column(added, 0, gutter)), 0);
    QVERIFY(glyphs(column(added, gutter, 2 * gutter)) > 0);
    QVERIFY(glyphs(column(removed, 2 * gutter, 2 * gutter + 16), rgb(0xc0, 0, 0)) > 0);
    QVERIFY(glyphs(column(added, 2 * gutter, 2 * gutter + 16), rgb(0, 0x90, 0)) > 0);
    QCOMPARE(glyphs(column(kept, 2 * gutter, 2 * gutter + 16)), 0);
}

// A finger held on a line extends the selection to it (touch's Shift+click); the parts' names (the
// self-tests' and AtramentView.viewPartRect's).
void TestAtramentDiff::longPressExtendsAndPartsByName()
{
    using namespace std::chrono_literals;
    Harness h(look(unifiedSample()));
    const at::Point line = h.part(4, DiffView::Part::Text).center();
    h.tw.simulateTouchDown(line);
    h.tw.advance(900ms);
    h.tw.simulateTouchUp(line);
    QVERIFY2(h.actions.contains(u"select extend=true row=4"_s), qPrintable(h.actions.join(u'|')));
    QCOMPARE(DiffView::partNamed(u"text"_s), DiffView::Part::Text);
    QCOMPARE(DiffView::partNamed(u"stage"_s), DiffView::Part::Stage);
    QCOMPARE(DiffView::partNamed(u"unstage"_s), DiffView::Part::Unstage);
    QCOMPARE(DiffView::partNamed(u"discard"_s), DiffView::Part::Discard);
    QCOMPARE(DiffView::partNamed(u"revert"_s), DiffView::Part::Revert);
    QCOMPARE(DiffView::partNamed(u"row"_s), DiffView::Part::Row);
}

namespace {

// The left edges of the glyphs drawn in `r` clipped to `mask` (a line's text in its part) or, with
// no mask given, of those left of `r`'s left edge (its numbers).
QList<float> glyphLefts(at::TestWindow &tw, at::Rect r, std::optional<at::Rect> mask)
{
    QList<float> out;
    for (const at::Primitive &p : tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p);
            g && g->bounds.center().y > r.top() && g->bounds.center().y < r.bottom()
            && (mask ? g->mask.bounds == *mask : g->bounds.right() <= r.left()))
            out.append(g->bounds.left());
    std::sort(out.begin(), out.end());
    return out;
}

QVariantList withLongLine()
{
    QVariantList rows = unifiedSample();
    rows.insert(2, row(u"equal"_s, 2, 2, QString(200, u'x')));
    return rows;
}

} // namespace

// Not wrapped and unified, the lines scroll sideways together — the wheel's x, Shift's vertical
// wheel — their numbers staying; the offset stops where the widest line ends; a bar under them.
void TestAtramentDiff::sidewaysScroll()
{
    Harness h(look(withLongLine(), {{u"wrap"_s, false}, {u"charWidth"_s, 8}}), {400, 300});
    // (Two gutters of 5 × 8 + 12, the sign's 16, 200 columns, the text's 8 after them.)
    QCOMPARE(h.view.read(h.app).contentWidth(), 2 * 52 + 16 + 200 * 8 + 8.0f);
    const at::Rect text = h.part(2, DiffView::Part::Text);
    const QList<float> numbers = glyphLefts(h.tw, text, std::nullopt);
    const QList<float> before = glyphLefts(h.tw, text, text);
    QVERIFY2(!numbers.isEmpty() && !before.isEmpty(), qPrintable(h.dump()));
    QVERIFY(std::abs(before.first() - text.left()) < 2);
    h.tw.simulateScroll({200, text.center().y}, {120, 0});
    h.tw.settle();
    QCOMPARE(h.view.read(h.app).scrollX(), 120.0f);
    // (Each glyph now 120 px left of where one was: those cut by the part's left edge drawn, the
    // ones wholly before it not.)
    const QList<float> after = glyphLefts(h.tw, text, text);
    QVERIFY2(!after.isEmpty() && after.first() < text.left(), qPrintable(QString::number(after.value(0))));
    int matched = 0;
    for (const float a : after)
        if (a + 120 < before.last())
            matched +=
                    std::any_of(before.begin(), before.end(), [a](float b) { return std::abs(b - (a + 120)) < 0.5f; })
                            ? 1
                            : -1000;
    QVERIFY2(matched > 10, qPrintable(QString::number(matched)));
    QCOMPARE(glyphLefts(h.tw, text, std::nullopt), numbers);
    // Shift and a vertical wheel, as far as the widest line's end.
    h.tw.simulateScroll({200, text.center().y}, {0, 1e5f}, at::Modifiers{.shift = true});
    h.tw.settle();
    QCOMPARE(h.view.read(h.app).scrollX(), h.view.read(h.app).contentWidth() - 400);
    // The bar under the lines: the platform's thumb at its far right.
    bool thumb = false;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p);
            q && q->background.color == at::rgba(0x8080808c) && q->bounds.top() > 285 && q->bounds.right() > 380)
            thumb = true;
    QVERIFY(thumb);
}

// A finger's drag across the unified lines not wrapped moves them sideways from the platform's slop
// on (as the code view's), the numbers staying, its release selecting nothing.
void TestAtramentDiff::fingerAcrossMovesTheLines()
{
    Harness h(look(withLongLine(), {{u"wrap"_s, false}, {u"charWidth"_s, 8}}), {400, 300});
    const at::Rect text = h.part(2, DiffView::Part::Text);
    const QList<float> numbers = glyphLefts(h.tw, text, std::nullopt);
    const QList<float> before = glyphLefts(h.tw, text, text);
    const float y = text.center().y;
    const float slop = h.platform->touchSlop();
    h.tw.simulateTouchDown({300, y});
    for (float x = 290; x >= 100; x -= 10)
        h.tw.simulateTouchMove({x, y});
    h.tw.simulateTouchUp({100, y});
    h.tw.settle();
    QVERIFY2(std::abs(h.view.read(h.app).scrollX() - (200 - slop)) < 0.5f,
             qPrintable(QString::number(h.view.read(h.app).scrollX())));
    QCOMPARE(glyphLefts(h.tw, text, std::nullopt), numbers);
    // (Drawn moved: the glyphs now where glyphs were, the offset to the left.)
    const float offset = h.view.read(h.app).scrollX();
    const QList<float> after = glyphLefts(h.tw, text, text);
    int moved = 0;
    for (const float a : after)
        moved += std::any_of(before.begin(), before.end(),
                             [a, offset](float b) { return std::abs(b - (a + offset)) < 0.5f; });
    QVERIFY2(moved > 10, qPrintable(QString::number(moved)));
    QVERIFY2(h.actions.filter(u"select"_s).isEmpty(), qPrintable(h.actions.join(u", "_s)));
}

// A finger's drag across that ends over a hunk's button or the unchanged lines' fold presses
// neither (it moved the lines); a tap does.
void TestAtramentDiff::fingerDragsPressNothing()
{
    Harness h(look(unifiedSample(), {{u"canStage"_s, true}}));
    const float slop = h.platform->touchSlop();
    const auto across = [&h, slop](at::Point from) {
        h.tw.simulateTouchDown(from);
        h.tw.simulateTouchMove({from.x - slop - 4, from.y});
        h.tw.simulateTouchMove({from.x - 2 * slop - 2, from.y});
        h.tw.simulateTouchUp({from.x - 2 * slop - 2, from.y});
        h.tw.settle();
    };
    const at::Point stage = h.part(0, DiffView::Part::Stage).center();
    QVERIFY(h.part(0, DiffView::Part::Stage).width() > 2 * (2 * slop + 2));
    across(stage);
    const at::AccessibilityNode *skip = h.node(at::Role::Button, u"8 unchanged line");
    QVERIFY2(skip, qPrintable(h.dump()));
    across(skip->bounds.center());
    QVERIFY2(h.actions.isEmpty(), qPrintable(h.actions.join(u", "_s)));
    h.tw.simulateTouchDown(stage);
    h.tw.simulateTouchUp(stage);
    QCOMPARE(h.actions, (QStringList{u"hunk action=stage first=1 last=3"_s}));
}

// The words around the code (a hunk's buttons) in the look's UI family when it names one.
void TestAtramentDiff::wordsInTheUiFamily()
{
    Harness plain(look(unifiedSample(), {{u"canStage"_s, true}}));
    Harness mono(look(unifiedSample(), {{u"canStage"_s, true}, {u"uiFamily"_s, u"Brulion JetBrains Mono"_s}}));
    const float inter = plain.part(0, DiffView::Part::Stage).width();
    const float jetBrains = mono.part(0, DiffView::Part::Stage).width();
    QVERIFY2(std::abs(jetBrains - inter) > 1,
             qPrintable(QString::number(inter) + u" / "_s + QString::number(jetBrains)));
}

// Wrapped, split, or narrower than the view: no offset, no bar.
void TestAtramentDiff::noSidewaysScrollWrappedOrSplit()
{
    Harness wrapped(look(withLongLine(), {{u"charWidth"_s, 8}}), {400, 300});
    wrapped.tw.simulateScroll({200, 60}, {120, 0});
    wrapped.tw.settle();
    QCOMPARE(wrapped.view.read(wrapped.app).scrollX(), 0.0f);
    Harness split(look(splitSample(), {{u"wrap"_s, false}, {u"split"_s, true}, {u"charWidth"_s, 8}}), {300, 300});
    split.tw.simulateScroll({150, 60}, {120, 0});
    split.tw.settle();
    QCOMPARE(split.view.read(split.app).scrollX(), 0.0f);
    Harness narrow(look(unifiedSample(), {{u"wrap"_s, false}, {u"charWidth"_s, 8}}), {640, 300});
    narrow.tw.simulateScroll({200, 60}, {120, 0});
    narrow.tw.settle();
    QCOMPARE(narrow.view.read(narrow.app).scrollX(), 0.0f);
    // Split and not wrapped, a long line is cut at its half's end.
    QVariantList rows = splitSample();
    QVariantMap equal = rows[1].toMap();
    equal[u"leftLine"_s] = QString(200, u'x');
    rows[1] = equal;
    Harness cut(look(rows, {{u"wrap"_s, false}, {u"split"_s, true}, {u"charWidth"_s, 8}}), {400, 300});
    const at::Rect row = cut.part(1, DiffView::Part::Row);
    std::optional<float> hairline;
    for (const at::Primitive &p : cut.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->bounds.width() <= 1 && row.contains(q->bounds.center()))
            hairline = q->bounds.left();
    QVERIFY(hairline);
    // (Ending with "…" inside its half, before the text's padding — a sprite a px or two wider than its
    // glyph —: no glyph cut by the half's end.)
    for (const at::Primitive &p : cut.tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p);
            g && row.contains(g->bounds.center()) && g->bounds.left() < *hairline)
            QVERIFY2(g->bounds.right() <= *hairline - 3,
                     qPrintable(u"%1 by the hairline at %2"_s.arg(g->bounds.right()).arg(*hairline)));
    // A diff of no lines (a hunk's header only): both gutters, the sign and the padding.
    Harness headers(look(QVariantList{unifiedSample().first()}, {{u"wrap"_s, false}, {u"charWidth"_s, 8}}), {400, 300});
    QCOMPARE(headers.view.read(headers.app).contentWidth(), 2 * 52 + 16 + 8.0f);
    for (Harness *h : {&wrapped, &split, &narrow})
        for (const at::Primitive &p : h->tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p))
                QVERIFY(q->background.color != at::rgba(0x8080808c));
}

// Tab goes through the hunks' buttons in order (a hunk below the view shown first), Shift+Tab back;
// Enter presses the focused one; past the last the key is not the view's.
void TestAtramentDiff::tabThroughHunkButtons()
{
    QVariantList rows = unifiedSample();
    for (int i = 0; i < 60; ++i)
        rows.append(row(u"equal"_s, 20 + i, 20 + i, u"wiersz %1"_s.arg(i)));
    rows.append(
            row(u"hunk"_s, 0, 0, u"@@ -90,2 +90,2 @@"_s,
                {{u"hunk"_s, 1}, {u"oldFirst"_s, 90}, {u"oldLast"_s, 91}, {u"newFirst"_s, 90}, {u"newLast"_s, 91}}));
    const int second = int(rows.size()) - 1;
    Harness h(look(rows, {{u"canStage"_s, true}, {u"canDiscard"_s, true}, {u"focusRing"_s, QColor(0x10, 0x20, 0x30)}}),
              {640, 300});
    h.tw.simulateClick(h.part(1, DiffView::Part::Text).center()); // (the view has the keys)
    const auto focusedButton = [&h]() -> QString {
        for (const at::AccessibilityNode *n : h.window().accessibilityTree().nodes())
            if (n->role == at::Role::Button && n->states.focused)
                return str(n->name);
        return {};
    };
    QVERIFY(h.tw.simulateKeystrokes(u"tab"));
    QCOMPARE(focusedButton(), u"Stage"_s);
    QVERIFY(h.tw.simulateKeystrokes(u"tab"));
    QCOMPARE(focusedButton(), u"Discard…"_s);
    // The next hunk's, scrolled into view.
    QVERIFY(h.tw.simulateKeystrokes(u"tab"));
    h.tw.settle();
    QCOMPARE(focusedButton(), u"Stage"_s);
    const at::Rect stage = h.part(second, DiffView::Part::Stage);
    QVERIFY2(stage.height() > 0 && stage.bottom() <= 300, qPrintable(QString::number(stage.bottom())));
    QVERIFY(h.tw.simulateKeystrokes(u"enter"));
    QCOMPARE(h.actions.last(), u"hunk action=stage first=90 last=91"_s);
    QVERIFY(h.tw.simulateKeystrokes(u"shift-tab"));
    h.tw.settle();
    QCOMPARE(focusedButton(), u"Discard…"_s);
    QVERIFY(h.part(0, DiffView::Part::Discard).height() > 0); // (its hunk shown again)
    QVERIFY(h.tw.simulateKeystrokes(u"tab"));
    QVERIFY(h.tw.simulateKeystrokes(u"tab"));
    QCOMPARE(focusedButton(), u"Discard…"_s);
    // (A ring outside the focused one: Theme.focusRing's 2 px, not blurred.)
    const at::Rect discard = h.part(second, DiffView::Part::Discard);
    std::optional<at::Shadow> ring;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *sh = std::get_if<at::Shadow>(&p); sh && sh->color == at::rgb(0x102030))
            ring = *sh;
    QVERIFY(ring);
    QCOMPARE(ring->blurRadius, 0.0f);
    QCOMPARE(ring->bounds.width(), discard.width() + 4);
    // Past the last: not the view's.
    QVERIFY(!h.tw.simulateKeystrokes(u"tab"));
    // Other rows: the buttons are the new hunks' (the one at the old hunk's row is a line now).
    QVariantList moved = unifiedSample();
    moved.move(0, 2);
    h.setLook(look(moved, {{u"canStage"_s, true}, {u"focusRing"_s, QColor(0x10, 0x20, 0x30)}}));
    h.tw.simulateClick(h.part(0, DiffView::Part::Text).center());
    QVERIFY(h.tw.simulateKeystrokes(u"tab"));
    QCOMPARE(focusedButton(), u"Stage"_s);
}

QTEST_GUILESS_MAIN(TestAtramentDiff)
#include "tst_atrament_diff.moc"
