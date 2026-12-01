// The tag list drawn by Atrament (src/app/views/atrament/tagsview.h; docs/ATRAMENT.md "Views of the
// notebook", Tags): rows of TagListModel's roles (a QStandardItemModel with them here) drawn headless
// on Atrament's test platform — a tag's name with the filter's matches, its notes and the page it
// names, its count, the overview's button; nested tags by their last part, indented; clicks and keys
// asking their actions; the rows following the model.
#include "taglistmodel.h"
#include "pageicons.h"
#include "tagsview.h"
#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QStandardItemModel>
#include <QTest>

#include <cmath>
#include <functional>
#include <memory>

using namespace brulion;
using namespace brulion::views::atr;
using brulion::content::TagListModel;
using namespace Qt::StringLiterals;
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

QStandardItem *tag(const QString &key, const QString &display, int count, int pages, int depth, const QString &leaf,
                   const QString &pageTitle = {}, const QVariantList &matches = {})
{
    auto *item = new QStandardItem;
    item->setData(key, TagListModel::TagRole);
    item->setData(display, TagListModel::DisplayRole);
    item->setData(count, TagListModel::CountRole);
    item->setData(pages, TagListModel::PageCountRole);
    item->setData(depth, TagListModel::DepthRole);
    item->setData(leaf, TagListModel::LeafRole);
    item->setData(pageTitle, TagListModel::PageTitleRole);
    item->setData(matches, TagListModel::MatchesRole);
    return item;
}

struct Harness {
    QStandardItemModel model;
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<TagListView> view;
    QStringList actions;

    explicit Harness(bool nested = false, const std::function<void(TagsLook &)> &styled = {})
        : tw(platform->newWindow({600, 700}, 1))
    {
        model.appendRow(tag(u"praca"_s, u"Praca"_s, 12, 5, 0, u"Praca"_s, u"Praca"_s, {0, 1}));
        model.appendRow(tag(u"praca/projekt"_s, u"Praca/projekt"_s, 4, 2, 1, u"projekt"_s, u"Projekty firmy"_s));
        model.appendRow(tag(u"zakupy"_s, u"zakupy"_s, 1, 1, 0, u"zakupy"_s));
        view = app.newEntity<TagListView>(&model);
        view.update(app, [this, nested, styled](TagListView &v, at::Context<TagListView> &cx) {
            v.onAction = [this](const QString &action, const QVariantMap &args) {
                QStringList parts{action};
                for (auto it = args.cbegin(); it != args.cend(); ++it)
                    parts.append(it.key() + u'=' + it.value().toString());
                actions.append(parts.join(u' '));
            };
            TagsLook look;
            look.nested = nested;
            look.match = at::rgb(0xd03050);
            if (styled)
                styled(look);
            v.setLook(look, cx);
        });
        app.openWindow(tw, view);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    const TagListView &tags() { return view.read(app); }
    at::Window &window() { return *app.windows().front(); }
    at::Rect part(int row, TagListView::Part p) { return tags().partBounds(row, p).value_or(at::Rect{}); }
    QString dump() { return str(window().accessibilityTree().dump()); }
    void keys(std::u16string_view k)
    {
        tw.simulateKeystrokes(k);
        tw.settle();
    }
    int quads(at::Color colour)
    {
        int n = 0;
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == colour)
                ++n;
        return n;
    }
    int glyphs(at::Color colour)
    {
        int n = 0;
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *g = std::get_if<at::MonochromeSprite>(&p); g && g->color == colour)
                ++n;
        return n;
    }
};

} // namespace

class TestAtramentTags : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }
    void rowsDrawn();
    void nestedByTheirLastPart();
    void clicksAndKeys();
    void subtitles_data();
    void subtitles();
    void rowsFollowTheModel();
    void newLookRows();
    void newLookSubTagsGuided();
    void oldLookUnchanged();
    void lookFromItsMap();
};

namespace {

// The new look's fields (Theme.newLook; DESIGN.md "Rows"), distinct colours.
void newLookFields(TagsLook &look, bool on)
{
    look.newLook = on;
    look.guide = at::rgb(0x2a2b2c);
    look.metaSize = 11;
    look.metaFamily = u"Brulion Inter";
}

} // namespace

// Each tag the list's item: its name, "N notes" (and the page it names when titled otherwise), its
// count, the overview's button; the filter's matches in the accent and bold.
void TestAtramentTags::rowsDrawn()
{
    Harness h;
    QCOMPARE(h.tags().drawnRows(), 3);
    const QString dump = h.dump();
    for (const QString &item : {u"listItem \"Praca 5 note(s) 12\""_s,
                                u"listItem \"Praca/projekt 2 note(s) · → Projekty firmy 4\""_s,
                                u"listItem \"zakupy 1 note(s) 1\""_s})
        QVERIFY2(dump.contains(item), qPrintable(item + u" in "_s + dump));
    QVERIFY2(dump.contains(u"button \"Tag overview\""_s), qPrintable(dump)); // (its own node in each)
    QCOMPARE(h.glyphs(h.tags().look().match), 2); // ("Pr")
    QCOMPARE(h.part(0, TagListView::Part::Row).height(), h.tags().look().rowHeight);
    // The badge and the button at the row's end, the name 8 px after the icon's start + its width.
    QVERIFY(h.part(0, TagListView::Part::Overview).right() <= h.part(0, TagListView::Part::Row).right());
    QVERIFY(h.part(0, TagListView::Part::Badge).right() <= h.part(0, TagListView::Part::Overview).left());
    QCOMPARE(h.part(0, TagListView::Part::Overview).width(), h.tags().look().buttonSize);
    QCOMPARE(h.part(0, TagListView::Part::Title).left(),
             h.part(0, TagListView::Part::Row).left() + 8 + h.tags().look().iconSize + h.tags().look().gap);
    QCOMPARE(h.part(1, TagListView::Part::Title).left(), h.part(0, TagListView::Part::Title).left()); // (not nested)
    QCOMPARE(h.part(0, TagListView::Part::Row).left(), h.tags().look().sideMargin - 8);
    // A name longer than the row: cut before the badge, no glyph past it.
    h.model.item(2)->setData(u"zakupy/spożywcze/warzywa i owoce/sezonowe/lokalne z targu na rogu ulicy"_s, TagListModel::DisplayRole);
    h.model.item(2)->setData(u"Bardzo długi tytuł strony, który nazywa ten tag i nie mieści się w wierszu"_s, TagListModel::PageTitleRole);
    h.tw.settle();
    const at::Rect badge = h.part(2, TagListView::Part::Badge);
    const at::Rect row2 = h.part(2, TagListView::Part::Row);
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p); g && g->bounds.center().y > row2.top()
            && g->bounds.center().y < row2.bottom() && g->bounds.left() < badge.left() - 4)
            QVERIFY2(g->bounds.right() <= badge.left(), qPrintable(u"a glyph to %1, the badge at %2"_s.arg(g->bounds.right()).arg(badge.left())));
}

// Sorted A–Z, not filtered: a nested tag by its last part, indented by its depth, no matches.
void TestAtramentTags::nestedByTheirLastPart()
{
    Harness h(true);
    QVERIFY2(h.dump().contains(u"listItem \"projekt 2 note(s)"_s), qPrintable(h.dump()));
    QCOMPARE(h.part(1, TagListView::Part::Title).left(), h.part(0, TagListView::Part::Title).left() + h.tags().look().indent);
}

// A click opens the tag, the overview's button its overview (not the tag too); ↓ / ↑ move the
// current tag, Enter opens it, ↑ on the first goes back to the filter; no tags: nothing.
void TestAtramentTags::clicksAndKeys()
{
    // The keys before any click: the list has them (nothing else in its window does); handled or
    // not, as the window reports it.
    Harness fresh;
    QVERIFY(fresh.tw.simulateKeystrokes(u"down"));
    QCOMPARE(fresh.tags().currentRow(), 0);
    QVERIFY(!fresh.tw.simulateKeystrokes(u"shift-down"));
    QVERIFY(!fresh.tw.simulateKeystrokes(u"x"));
    QVERIFY(fresh.tw.simulateKeystrokes(u"enter"));
    QVERIFY(!fresh.tw.simulateKeystrokes(u"shift-enter"));
    Harness h;
    h.tw.simulateClick(h.part(1, TagListView::Part::Title).center());
    QCOMPARE(h.actions.last(), u"open tag=praca/projekt"_s);
    h.tw.simulateClick(h.part(2, TagListView::Part::Overview).center());
    QCOMPARE(h.actions.last(), u"overview tag=zakupy"_s);
    QCOMPARE(h.actions.size(), 2);
    h.keys(u"down");
    QCOMPARE(h.tags().currentRow(), 0);
    h.keys(u"down down down");
    QCOMPARE(h.tags().currentRow(), 2);
    h.keys(u"enter");
    QCOMPARE(h.actions.last(), u"open tag=zakupy"_s);
    h.keys(u"shift-enter");
    QCOMPARE(h.actions.size(), 3);
    h.keys(u"up up up");
    QCOMPARE(h.tags().currentRow(), 0);
    QCOMPARE(h.actions.last(), u"up"_s);
    Harness empty;
    empty.model.clear();
    empty.tw.settle();
    empty.keys(u"down");
    QVERIFY(!empty.tw.simulateKeystrokes(u"enter")); // (no tag: not the list's)
    QCOMPARE(empty.tags().currentRow(), -1);
    QVERIFY(empty.actions.isEmpty());
}

void TestAtramentTags::subtitles_data()
{
    QTest::addColumn<QString>("leaf");
    QTest::addColumn<QString>("pageTitle");
    QTest::addColumn<QString>("subtitle");
    QTest::newRow("no page") << u"zakupy"_s << QString() << u"3 note(s)"_s;
    QTest::newRow("its own page") << u"Zakupy"_s << u"zakupy"_s << u"3 note(s)"_s;
    QTest::newRow("another title") << u"zakupy"_s << u"Lista zakupów"_s << u"3 note(s) · → Lista zakupów"_s;
}

void TestAtramentTags::subtitles()
{
    QFETCH(QString, leaf);
    QFETCH(QString, pageTitle);
    QFETCH(QString, subtitle);
    TagListView::RowData d;
    d.leaf = leaf;
    d.pageTitle = pageTitle;
    d.pageCount = 3;
    QCOMPARE(TagListView::subtitle(d), subtitle);
}

void TestAtramentTags::rowsFollowTheModel()
{
    Harness h;
    h.view.update(h.app, [](TagListView &v, at::Context<TagListView> &cx) { v.revealRow(2, cx); });
    h.model.removeRow(2);
    h.tw.settle();
    QCOMPARE(h.tags().currentRow(), 1);
    QVERIFY(!h.dump().contains(u"zakupy"_s));
    h.model.insertRow(0, tag(u"dom"_s, u"dom"_s, 2, 2, 0, u"dom"_s));
    h.tw.settle();
    QVERIFY(h.dump().contains(u"listItem \"dom 2 note(s) 2\""_s));
    QCOMPARE(h.tags().rowData(99).tag, QString());
}

// The new look's row (DESIGN.md "Rows (menu-sheet style)"): the "#" in ink faint, the name, the page
// it names after it in meta, its count trailing in meta (no badge's pill) before the overview's
// button; one line, read by screen readers as the name, its notes and its count.
void TestAtramentTags::newLookRows()
{
    Harness h(false, [](TagsLook &l) { newLookFields(l, true); });
    const TagsLook &look = h.tags().look();
    QCOMPARE(h.tags().drawnRows(), 3);
    const QString dump = h.dump();
    for (const QString &item : {u"listItem \"Praca, 5 note(s), 12\""_s,
                                u"listItem \"Praca/projekt, 2 note(s) · → Projekty firmy, 4\""_s,
                                u"listItem \"zakupy, 1 note(s), 1\""_s})
        QVERIFY2(dump.contains(item), qPrintable(item + u" in "_s + dump));
    QCOMPARE(h.quads(look.badge), 0);
    QCOMPARE(h.glyphs(look.badgeText), 0);
    QCOMPARE(h.glyphs(look.tag), 0); // (the "#" in ink faint)
    QCOMPARE(h.glyphs(look.match), 2); // ("Pr")
    // The count in meta, its line's end before the overview's button; the name and the count on
    // one line.
    const at::Rect count = h.part(0, TagListView::Part::Badge);
    QVERIFY(count.right() <= h.part(0, TagListView::Part::Overview).left());
    QVERIFY(std::abs(count.center().y - h.part(0, TagListView::Part::Title).center().y) < 1.0f);
    QVERIFY(h.glyphs(look.faint) >= 4); // (the counts "12", "4", "1")
    QCOMPARE(h.part(0, TagListView::Part::Row).height(), look.rowHeight);
    // "→ Projekty firmy" (ink muted) only where the tag names a page of another title.
    auto mutedIn = [&](int row) {
        const at::Rect r = h.part(row, TagListView::Part::Row);
        int n = 0;
        for (const at::Primitive &p : h.tw.lastScene()->primitives())
            if (const auto *g = std::get_if<at::MonochromeSprite>(&p); g && g->color == look.muted && r.contains(g->bounds.center()))
                ++n;
        return n;
    };
    QCOMPARE(mutedIn(0), 0); // ("Praca" names "Praca")
    QVERIFY(mutedIn(1) >= 10);
    QCOMPARE(mutedIn(2), 0);
}

// The new look, nested (sorted A–Z, not filtered): a sub-tag under its tag, indented, a guide line
// under each ancestor's "#" the row's height.
void TestAtramentTags::newLookSubTagsGuided()
{
    Harness h(true, [](TagsLook &l) { newLookFields(l, true); });
    const TagsLook &look = h.tags().look();
    QCOMPARE(h.part(1, TagListView::Part::Title).left(), h.part(0, TagListView::Part::Title).left() + look.indent);
    QCOMPARE(h.quads(look.guide), 1);
    const at::Rect row = h.part(1, TagListView::Part::Row);
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == look.guide) {
            QCOMPARE(q->bounds.height(), row.height());
            QVERIFY(std::abs(q->bounds.center().x - (row.left() + 8 + look.iconSize / 2)) <= 0.5f); // (on whole pixels)
        }
}

// With the new look off its fields change nothing: the same frame as a look without them.
void TestAtramentTags::oldLookUnchanged()
{
    for (const bool nested : {false, true}) {
        Harness before(nested);
        Harness after(nested, [](TagsLook &l) { newLookFields(l, false); });
        QVERIFY(before.tw.lastScene()->primitives() == after.tw.lastScene()->primitives());
        QCOMPARE(after.dump(), before.dump());
    }
}

void TestAtramentTags::lookFromItsMap()
{
    const TagsLook look = TagsLook::fromMap({{u"tag"_s, QColor(u"#405060"_s)},
                                             {u"rowHeight"_s, 64},
                                             {u"indent"_s, 22},
                                             {u"bottomMargin"_s, 96},
                                             {u"nested"_s, true},
                                             {u"buttonSize"_s, 36},
                                             {u"newLook"_s, true},
                                             {u"guide"_s, QColor(u"#2a2b2c"_s)},
                                             {u"metaSize"_s, 11},
                                             {u"metaFamily"_s, u"Brulion Mono"_s},
                                             {u"uiFamily"_s, u"Brulion Inter"_s}});
    QCOMPARE(look.tag, at::rgb(0x405060));
    QCOMPARE(look.rowHeight, 64.0f);
    QCOMPARE(look.indent, 22.0f);
    QCOMPARE(look.bottomMargin, 96.0f);
    QVERIFY(look.nested);
    QCOMPARE(look.buttonSize, 36.0f);
    QCOMPARE(look.uiFamily, std::u16string(u"Brulion Inter"));
    QVERIFY(look.newLook);
    QCOMPARE(look.guide, at::rgb(0x2a2b2c));
    QCOMPARE(look.metaSize, 11.0f);
    QCOMPARE(look.metaFamily, std::u16string(u"Brulion Mono"));
    QVERIFY(!TagsLook::fromMap({}).nested);
    QVERIFY(!TagsLook::fromMap({}).newLook);
}

QTEST_MAIN(TestAtramentTags)
#include "tst_atrament_tags.moc"
