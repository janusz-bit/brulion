// The AI chat's messages drawn by Atrament (src/app/views/atrament/chattranscript.h; docs/ATRAMENT.md
// "The views in Atrament (M3)", step 11): rows of ChatMessageModel's roles (a QStandardItemModel
// with them here: the view reads nothing else) drawn headless on Atrament's test platform — the
// user's bubble on the right, the AI's on the left, each as wide as its text; a day's header, the
// "not sent" rule, a reported answer folded to a line; the blocks of a message (a heading, a list,
// code, a table as a grid); a link followed, the menu at the pointer; a message's blocks parsed
// once; the list shown from its end, kept there while messages come.
#include "chatmodels.h"
#include "chattranscript.h"
#include "markdown/inlinerenderer.h"
#include "pageicons.h"
#include "qtpicturecodec.h"
#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QImage>
#include <QStandardItemModel>
#include <QTemporaryDir>
#include <QTest>
#include <QUrl>

#include <array>
#include <memory>
#include <utility>

using namespace brulion;
using namespace brulion::views::atr;
using brulion::content::ChatMessageModel;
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

// A pixel of the test window's frame is `c` (a few levels off).
bool near(at::Pixel p, at::Color c, int tolerance = 3)
{
    auto ch = [](float v) { return int(v * 255.0f + 0.5f); };
    return std::abs(int(p.r) - ch(c.r)) <= tolerance && std::abs(int(p.g) - ch(c.g)) <= tolerance
           && std::abs(int(p.b) - ch(c.b)) <= tolerance;
}

QString str(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

// A message's roles: who wrote it, its Markdown, its number; `more` the rest by role name.
QStandardItem *message(const QString &sender, const QString &markdown, int number, const QVariantMap &more = {})
{
    auto *item = new QStandardItem;
    item->setData(sender, ChatMessageModel::RoleRole);
    item->setData(markdown, ChatMessageModel::TextRole);
    item->setData(more.value(u"html"_s, QString(u"<p>"_s + markdown.toHtmlEscaped() + u"</p>"_s)),
                  ChatMessageModel::HtmlRole);
    item->setData(number, ChatMessageModel::NumberRole);
    item->setData(more.value(u"line"_s, number * 2), ChatMessageModel::LineRole);
    item->setData(more.value(u"time"_s, u"10:0%1"_s.arg(number % 10)), ChatMessageModel::TimeRole);
    item->setData(more.value(u"day"_s), ChatMessageModel::DayRole);
    item->setData(more.value(u"sent"_s, true), ChatMessageModel::SentRole);
    item->setData(more.value(u"firstSent"_s, false), ChatMessageModel::FirstSentRole);
    item->setData(more.value(u"flag"_s), ChatMessageModel::FlagRole);
    item->setData(more.value(u"revealed"_s, false), ChatMessageModel::RevealedRole);
    item->setData(more.value(u"wakeFrom"_s), ChatMessageModel::WakeFromRole);
    item->setData(more.value(u"wakeName"_s), ChatMessageModel::WakeNameRole);
    return item;
}

const QString kAnswer = u"## Plan na jutro\n\n- kupić **chleb**\n- zadzwonić do mamy\n\n"
                        u"Szczegóły w [[Spis treści]].\n\n```sh\nnix build .#brulion\n```\n\n"
                        u"| Krok | Wynik |\n|---|---:|\n| ewaluacja | przechodzi |\n"_s;

struct Harness {
    QStandardItemModel model;
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<ChatTranscriptView> view;
    QStringList actions;
    QVariantMap lastArgs;

    explicit Harness(float width = 700, float height = 700, bool fill = true)
        : tw(platform->newWindow({width, height}, 1))
    {
        if (fill) {
            model.appendRow(message(u"user"_s, u"Co mam jutro?"_s, 1, {{u"day"_s, u"Dziś"_s}}));
            model.appendRow(message(u"assistant"_s, kAnswer, 2));
        }
        view = app.newEntity<ChatTranscriptView>(&model);
        view.update(app, [this](ChatTranscriptView &v, at::Context<ChatTranscriptView> &) {
            v.onAction = [this](const QString &action, const QVariantMap &args) {
                lastArgs = args;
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
    const ChatTranscriptView &chat() { return view.read(app); }
    void setLook(const QVariantMap &map)
    {
        view.update(app, [&map](ChatTranscriptView &v, at::Context<ChatTranscriptView> &cx) {
            v.setLook(ChatLook::fromMap(map), cx);
        });
        tw.settle();
    }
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
    // The bounds of node(role, name), copied (the tree is made anew with each frame); empty: none.
    at::Rect bounds(at::Role role, std::u16string_view name)
    {
        const at::AccessibilityNode *n = node(role, name);
        return n ? n->bounds : at::Rect{};
    }
    int count(at::Role role)
    {
        int n = 0;
        for (const at::AccessibilityNode *node : window().accessibilityTree().nodes())
            n += node->role == role ? 1 : 0;
        return n;
    }
    at::Window &window() { return *app.windows().front(); }
    at::Rect part(int row, ChatTranscriptView::Part p) { return chat().partBounds(row, p).value_or(at::Rect{}); }
    QString dump() { return str(window().accessibilityTree().dump()); }
    bool hasQuad(at::Color c)
    {
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == c)
                return true;
        return false;
    }
    // The quads framed in `c` whose frame is `widths` (top, right, bottom, left).
    int framed(at::Color c, std::array<float, 4> widths)
    {
        int n = 0;
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p);
                q && q->borderColor == c
                && std::array{q->borderWidths.top, q->borderWidths.right, q->borderWidths.bottom, q->borderWidths.left}
                           == widths)
                ++n;
        return n;
    }
    // A text's ground (a span's background: painted as a quad) of colour `c` is drawn.
    bool hasTextGround(at::Color c) { return hasQuad(c); }
    // The left and right ends of the glyphs drawn inside `r`.
    std::pair<float, float> glyphs(at::Rect r)
    {
        float left = r.right(), right = r.left();
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *g = std::get_if<at::MonochromeSprite>(&p);
                g && g->bounds.center().x > r.left() && g->bounds.center().x < r.right()
                && g->bounds.center().y > r.top() && g->bounds.center().y < r.bottom()) {
                left = std::min(left, g->bounds.left());
                right = std::max(right, g->bounds.right());
            }
        return {left, right};
    }
    bool hasBorder(at::Color c)
    {
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p); q && q->borderColor == c)
                return true;
        return false;
    }
};

} // namespace

class TestAtramentChatTranscript : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase()
    {
        editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons"));
        // (Pictures decoded as the Qt app does: platform/picturecodec.h, installed by main.cpp.)
        brulion::platform::installQtPictureCodec();
    }
    void messagesDrawn();
    void bubblesOnTheirSides();
    void bubbleAsWideAsItsText();
    void blocksOfAMessage();
    void headingsBySize();
    void tableGrid();
    void listNesting();
    void ruleDrawn();
    void quoteAndTask();
    void linkFollowed();
    void menuAtThePointer();
    void menuOnALongPress();
    void notSentFadedAndRuled();
    void reportedAnswerFolded();
    void subConversationOpens();
    void parsedOncePerMessage();
    void shownFromItsEnd();
    void messageShownInTheMiddle();
    void foundMessageFramed();
    void timeOnItsSide();
    void dayAboveALaterMessage();
    void longMessageOpensAtItsEnd();
    void revealAndParts();
    void rowsAfterTheViewOpened();
    void bubblePaddingAndSpacing();
    void tableInANarrowBubble();
    void emptyMessageBubble();
    void firstLinkOfMany();
    void footerReserved();
    void picturesAboveTheText();
    void picturesCroppedAndNarrow();
    void selectionRange_data();
    void selectionRange();
    void selectedTextOfBlocks();
    void dragSelectsAndCopies();
    void dragBeyondTheText();
    void slopAndPlainClick();
    void selectionForgottenWithItsMessage();
    void tableCellsNotSelectable();
    void keysWithAndWithoutASelection();
    void dragFromOutsideMovesNothing();
    void selectionAcrossBlocks();
    void clickClearsTheSelection();
    void menuOnTheSelection();
    void workLogHostedAboveTheBubble();
    void drawingsHostedInTheBubble();
    void hostedPartsOfRowsShownOnly();
    void lookFromItsMap();
};

// Both messages drawn: who wrote each and when, for screen readers; the day above the first.
void TestAtramentChatTranscript::messagesDrawn()
{
    Harness h;
    QCOMPARE(h.chat().drawnRows(), 2);
    const QString dump = h.dump();
    for (const QString &text : {u"Dziś"_s, u"You 10:01"_s, u"Co mam jutro?"_s, u"AI 10:02"_s, u"Plan na jutro"_s,
                                u"zadzwonić do mamy"_s, u"nix build .#brulion"_s, u"przechodzi"_s, u"10:02"_s})
        QVERIFY2(dump.contains(text), qPrintable(text + u" in "_s + dump));
    QVERIFY(h.part(0, ChatTranscriptView::Part::Day).height() > 0);
    QVERIFY(h.part(0, ChatTranscriptView::Part::Day).bottom() <= h.part(0, ChatTranscriptView::Part::Bubble).top());
    // The day centred over the row.
    const at::Rect day = h.part(0, ChatTranscriptView::Part::Day);
    const auto [d0, d1] = h.glyphs(day);
    QVERIFY2(std::abs((d0 + d1) / 2 - day.center().x) < 2,
             qPrintable(u"%1…%2 in %3"_s.arg(d0).arg(d1).arg(day.center().x)));
    QCOMPARE(h.chat().partBounds(1, ChatTranscriptView::Part::Day), std::nullopt);
    // The time under its bubble.
    QVERIFY(h.part(1, ChatTranscriptView::Part::Time).top() >= h.part(1, ChatTranscriptView::Part::Bubble).bottom());
    QVERIFY(h.part(1, ChatTranscriptView::Part::Row).top() >= h.part(0, ChatTranscriptView::Part::Row).bottom() - 0.5f);
}

// The user's bubble on the right on the accent, the AI's on the left framed.
void TestAtramentChatTranscript::bubblesOnTheirSides()
{
    Harness h;
    const at::Rect mine = h.part(0, ChatTranscriptView::Part::Bubble);
    const at::Rect theirs = h.part(1, ChatTranscriptView::Part::Bubble);
    const ChatLook &look = h.chat().look();
    QCOMPARE(mine.right(), 700 - look.sideMargin());
    QCOMPARE(theirs.left(), look.sideMargin());
    QVERIFY(h.hasQuad(look.mine));
    QVERIFY(h.hasQuad(look.theirs));
    QVERIFY(h.hasBorder(look.borderSubtle));
    // The AI's frame over its bubble's edge, taking no room.
    bool frameOnEdge = false;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p);
            q && q->borderColor == look.borderSubtle && std::abs(q->bounds.top() - theirs.top()) < 0.6f
            && std::abs(q->bounds.left() - theirs.left()) < 0.6f && std::abs(q->bounds.right() - theirs.right()) < 0.6f
            && std::abs(q->bounds.bottom() - theirs.bottom()) < 0.6f)
            frameOnEdge = true;
    QVERIFY(frameOnEdge); // (snapped to pixels: within half of one)
    // The time on its bubble's side.
    QVERIFY(h.part(0, ChatTranscriptView::Part::Time).right() > mine.left());
}

// A short message's bubble as wide as its words; a long one's 82 % of the row (the user's), 92 %
// (the AI's), never more than 720 px.
void TestAtramentChatTranscript::bubbleAsWideAsItsText()
{
    const QString longText = QString(u"Bardzo długa wiadomość o żółwiach i kaczkach. "_s).repeated(12);
    for (const float width : {700.0f, 1600.0f}) {
        Harness h(width, 900, false);
        h.model.appendRow(message(u"user"_s, u"Tak"_s, 1));
        h.model.appendRow(message(u"user"_s, longText, 2));
        h.model.appendRow(message(u"assistant"_s, longText, 3));
        h.tw.settle();
        const float row = width - 2 * h.chat().look().sideMargin();
        QVERIFY2(h.part(0, ChatTranscriptView::Part::Bubble).width() < 80,
                 qPrintable(QString::number(h.part(0, ChatTranscriptView::Part::Bubble).width())));
        QCOMPARE(h.part(1, ChatTranscriptView::Part::Bubble).width(), std::min(row * 0.82f, 720.0f));
        QCOMPARE(h.part(2, ChatTranscriptView::Part::Bubble).width(), std::min(row * 0.92f, 720.0f));
    }
}

// The answer's blocks: its heading, list items (their bullets), the code's lines, the table a grid
// of cells (its header's cells naming the columns) with each column's alignment.
void TestAtramentChatTranscript::blocksOfAMessage()
{
    Harness h;
    QVERIFY(h.node(at::Role::Heading, u"Plan na jutro"));
    QCOMPARE(h.count(at::Role::Table), 1);
    QCOMPARE(h.count(at::Role::ColumnHeader), 2);
    QCOMPARE(h.count(at::Role::Cell), 2);
    const at::AccessibilityNode *krok = h.node(at::Role::ColumnHeader, u"Krok");
    const at::AccessibilityNode *wynik = h.node(at::Role::ColumnHeader, u"Wynik");
    QVERIFY(krok && wynik);
    QVERIFY(krok->bounds.right() <= wynik->bounds.left() + 0.5f);
    const QString dump = h.dump();
    QVERIFY2(dump.count(u"•"_s) == 2, qPrintable(dump));
}

// A heading's size by its level: the first level the largest, each larger than the text.
void TestAtramentChatTranscript::headingsBySize()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"assistant"_s, u"# Jeden\n\n## Dwa\n\n### Trzy\n\n#### Cztery\n\nZwykły akapit"_s, 1));
    h.tw.settle();
    const auto height = [&h](std::u16string_view name) {
        const at::AccessibilityNode *n = h.node(at::Role::Heading, name);
        return n ? n->bounds.height() : 0.0f;
    };
    const at::AccessibilityNode *text = h.node(at::Role::Text, u"Zwykły akapit");
    QVERIFY(text);
    QVERIFY2(height(u"Jeden") > height(u"Dwa") && height(u"Dwa") > height(u"Trzy")
                     && height(u"Trzy") > height(u"Cztery"),
             qPrintable(u"%1 %2 %3 %4"_s.arg(height(u"Jeden"))
                                .arg(height(u"Dwa"))
                                .arg(height(u"Trzy"))
                                .arg(height(u"Cztery"))));
    QCOMPARE(height(u"Cztery"), text->bounds.height());
}

// A table: its frame, a hairline between the columns (not before the first) and above each row;
// a column aligned right ends its cells' text at their right, one aligned left starts it at their left.
void TestAtramentChatTranscript::tableGrid()
{
    Harness h;
    const ChatLook &look = h.chat().look();
    QCOMPARE(h.framed(look.borderSubtle, {1, 1, 1, 1}), 2); // (the AI's bubble and the table)
    QCOMPARE(h.framed(look.borderSubtle, {0, 0, 0, 1}), 2); // the second column's cells
    QCOMPARE(h.framed(look.borderSubtle, {1, 0, 0, 0}), 1); // the row
    QCOMPARE(h.framed(look.borderSubtle, {1, 0, 0, 1}), 0);
    const at::AccessibilityNode *left = h.node(at::Role::Cell, u"ewaluacja");
    const at::AccessibilityNode *right = h.node(at::Role::Cell, u"przechodzi");
    QVERIFY(left && right);
    const auto [l0, l1] = h.glyphs(left->bounds);
    const auto [r0, r1] = h.glyphs(right->bounds);
    QVERIFY2(l0 - left->bounds.left() < 12, qPrintable(QString::number(l0 - left->bounds.left())));
    QVERIFY2(right->bounds.right() - r1 < 12, qPrintable(QString::number(right->bounds.right() - r1)));
    // ("Wynik", shorter than the column's widest cell, ends at the right too, room before it.)
    const at::AccessibilityNode *header = h.node(at::Role::ColumnHeader, u"Wynik");
    QVERIFY(header);
    const auto [w0, w1] = h.glyphs(header->bounds);
    QVERIFY2(header->bounds.right() - w1 < 12, qPrintable(QString::number(header->bounds.right() - w1)));
    QVERIFY2(w0 - header->bounds.left() > r0 - right->bounds.left() + 10,
             qPrintable(u"%1 / %2"_s.arg(w0 - header->bounds.left()).arg(r0 - right->bounds.left())));
}

// A nested list item further in than its parent, by its depth.
void TestAtramentChatTranscript::listNesting()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"assistant"_s, u"- owoce\n  - jabłka\n    - papierówki"_s, 1));
    h.tw.settle();
    const at::AccessibilityNode *a = h.node(at::Role::Text, u"owoce");
    const at::AccessibilityNode *b = h.node(at::Role::Text, u"jabłka");
    const at::AccessibilityNode *c = h.node(at::Role::Text, u"papierówki");
    QVERIFY(a && b && c);
    QCOMPARE(b->bounds.left() - a->bounds.left(), 18.0f);
    QCOMPARE(c->bounds.left() - b->bounds.left(), 18.0f);
}

// A thematic break: a line of the border's colour, one pixel tall.
void TestAtramentChatTranscript::ruleDrawn()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"assistant"_s, u"Przed\n\n---\n\nPo"_s, 1));
    h.tw.settle();
    int lines = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p);
            q && q->background.color == h.chat().look().border && q->bounds.height() == 1)
            ++lines;
    QCOMPARE(lines, 1);
}

// A quote: as ChatView shows one, a paragraph — no bar down its side, in by `quoteIndent` (0 today);
// a task item: its box in its text, no bullet.
void TestAtramentChatTranscript::quoteAndTask()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"assistant"_s, u"> Cytat z „Lalki”\n\n- [ ] kupić bułki"_s, 1));
    h.tw.settle();
    const ChatLook &look = h.chat().look();
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p))
            QVERIFY(!(q->borderWidths.left > 0 && q->borderWidths.top == 0 && q->borderWidths.right == 0));
    const at::Rect cytat = h.bounds(at::Role::Text, u"Lalki");
    QCOMPARE(cytat.left() - h.part(0, ChatTranscriptView::Part::Bubble).left(), look.tokens.space3 + look.quoteIndent);
    Harness in(700, 700, false);
    in.setLook({{u"quoteIndent"_s, 20}});
    in.model.appendRow(message(u"assistant"_s, u"> Cytat z „Lalki”"_s, 1));
    in.tw.settle();
    QCOMPARE(in.bounds(at::Role::Text, u"Lalki").left() - in.part(0, ChatTranscriptView::Part::Bubble).left(),
             in.chat().look().tokens.space3 + 20);
    const QString dump = h.dump();
    QVERIFY2(dump.contains(u"kupić bułki"_s) && !dump.contains(u"•"_s), qPrintable(dump));
}

// A click on a link asks to follow it (its href and the message's row).
void TestAtramentChatTranscript::linkFollowed()
{
    Harness h;
    const at::Rect link = h.part(1, ChatTranscriptView::Part::Link);
    QVERIFY(link.width() > 0);
    h.tw.simulateClick(link.center());
    QVERIFY2(!h.actions.isEmpty() && h.actions.last().startsWith(u"link href="_s),
             qPrintable(h.actions.join(u" | "_s)));
    QVERIFY2(h.actions.last().contains(u"Spis"_s) && h.actions.last().endsWith(u" row=1"_s),
             qPrintable(h.actions.last()));
    const at::AccessibilityNode *a11y = h.node(at::Role::Link, u"Spis treści");
    QVERIFY(a11y);
    // Its link gone (the answer written again): no link there.
    h.model.item(1)->setData(u"Bez odnośników"_s, ChatMessageModel::TextRole);
    h.tw.settle();
    QCOMPARE(h.chat().partBounds(1, ChatTranscriptView::Part::Link), std::nullopt);
}

// A right click on a bubble asks for the message's menu at the pointer (on the release), with what the menu shows
// (whose it is, its mark) and what it does (its number and line in the page).
void TestAtramentChatTranscript::menuAtThePointer()
{
    Harness h;
    const at::Rect bubble = h.part(0, ChatTranscriptView::Part::Bubble);
    const at::Point at{bubble.left() + 6, bubble.top() + 5};
    // (On the release: a menu opened on the press would take the release as a click on its item.)
    h.tw.simulateMouseDown(at, at::MouseButton::Right);
    QVERIFY(h.actions.isEmpty());
    h.tw.simulateMouseUp(at, at::MouseButton::Right);
    QVERIFY(!h.actions.isEmpty());
    QVERIFY2(h.actions.last().startsWith(u"menu flag= line=2 mine=true number=1 row=0 "_s),
             qPrintable(h.actions.last()));
    QCOMPARE(h.lastArgs.value(u"x"_s).toFloat(), at.x);
    QCOMPARE(h.lastArgs.value(u"y"_s).toFloat(), at.y);
    // Outside every bubble: nothing.
    h.actions.clear();
    h.tw.simulateClick({5, bubble.top() + 5}, at::MouseButton::Right);
    QVERIFY(h.actions.isEmpty());
}

// On a touch screen a long press opens the menu (a tap on the text does not).
void TestAtramentChatTranscript::menuOnALongPress()
{
    Harness h;
    h.setLook({{u"theme"_s, QVariantMap{{u"touch"_s, true}}}});
    const at::Point at = h.part(0, ChatTranscriptView::Part::Bubble).center();
    h.tw.simulateTap(at);
    QVERIFY(h.actions.isEmpty());
    h.tw.simulateTouchDown(at);
    h.tw.advance(std::chrono::milliseconds(900));
    h.tw.simulateTouchUp(at);
    QVERIFY2(!h.actions.isEmpty() && h.actions.last().startsWith(u"menu flag= line=2 mine=true number=1 row=0"_s),
             qPrintable(h.actions.join(u" | "_s)));
}

// A message not sent faded; above the first the model gets, the look's words between two lines.
void TestAtramentChatTranscript::notSentFadedAndRuled()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"user"_s, u"Stare pytanie"_s, 1));
    h.model.appendRow(message(u"user"_s, u"Nowe pytanie"_s, 2, {{u"firstSent"_s, true}, {u"sent"_s, false}}));
    h.setLook({{u"notSent"_s, u"The AI does not get the 1 message(s) above: too long"_s}});
    QVERIFY(h.dump().contains(u"too long"_s));
    const ChatLook &look = h.chat().look();
    QVERIFY(h.hasQuad(look.border));
    QVERIFY(h.hasQuad(look.mine.fadedBy(0.6f)));
    QVERIFY(h.hasQuad(look.mine));
}

// A reported answer: a line in its place, Show asks to open it; opened, its text and Fold.
void TestAtramentChatTranscript::reportedAnswerFolded()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"assistant"_s, u"Zła odpowiedź o żółwiach"_s, 1, {{u"flag"_s, u"reported"_s}}));
    h.tw.settle();
    QVERIFY(h.dump().contains(u"Reported response"_s));
    QVERIFY(!h.dump().contains(u"żółwiach"_s));
    QCOMPARE(h.chat().drawnRows(), 1);
    QCOMPARE(h.chat().partBounds(0, ChatTranscriptView::Part::Bubble), std::nullopt);
    h.tw.simulateClick(h.part(0, ChatTranscriptView::Part::Reveal).center());
    QCOMPARE(h.actions.last(), u"reveal revealed=true row=0"_s);
    h.model.item(0)->setData(true, ChatMessageModel::RevealedRole);
    h.tw.settle();
    QVERIFY(h.dump().contains(u"żółwiach"_s));
    QVERIFY(h.dump().contains(u"Fold"_s));
    h.tw.simulateClick(h.part(0, ChatTranscriptView::Part::Reveal).center());
    QCOMPARE(h.actions.last(), u"reveal revealed=false row=0"_s);
    // A hidden one says so.
    h.model.item(0)->setData(u"hidden"_s, ChatMessageModel::FlagRole);
    h.tw.settle();
    QVERIFY(h.dump().contains(u"Hidden response"_s));
}

// A sub-conversation's header: its name, a click opens it.
void TestAtramentChatTranscript::subConversationOpens()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"user"_s, u"Wynik podzadania"_s, 1,
                              {{u"wakeFrom"_s, u"AI/2026-11-29 Podzadanie.md"_s}, {u"wakeName"_s, u"Podzadanie"_s}}));
    h.tw.settle();
    QVERIFY(h.dump().contains(u"From a sub-conversation: Podzadanie"_s));
    QCOMPARE(h.chat().drawnRows(), 1);
    h.tw.simulateClick(h.part(0, ChatTranscriptView::Part::Wake).center());
    QCOMPARE(h.actions.last(), u"open path=AI/2026-11-29 Podzadanie.md"_s);
}

// A message's blocks parsed once: its time changed parses nothing again, its Markdown another one
// parses it alone; a message added before keeps the others'; one gone forgets its blocks.
void TestAtramentChatTranscript::parsedOncePerMessage()
{
    Harness h;
    QCOMPARE(h.chat().parses(), 2);
    h.model.item(1)->setData(u"10:30"_s, ChatMessageModel::TimeRole);
    h.tw.settle();
    QCOMPARE(h.chat().parses(), 2);
    QVERIFY(h.dump().contains(u"10:30"_s));
    h.model.item(1)->setData(u"Inna odpowiedź"_s, ChatMessageModel::TextRole);
    h.tw.settle();
    QCOMPARE(h.chat().parses(), 3);
    QVERIFY(h.dump().contains(u"Inna odpowiedź"_s));
    h.model.insertRow(0, message(u"user"_s, u"Wcześniej"_s, 7));
    h.tw.settle();
    QCOMPARE(h.chat().parses(), 4);
    // A message gone forgets its blocks: the same one back is parsed again.
    h.model.removeRow(0);
    h.tw.settle();
    h.model.insertRow(0, message(u"user"_s, u"Wcześniej"_s, 7));
    h.tw.settle();
    QCOMPARE(h.chat().parses(), 5);
}

// A long conversation opens at its end and stays there while messages come; scrolled up, a new
// message moves nothing.
void TestAtramentChatTranscript::shownFromItsEnd()
{
    Harness h(700, 500, false);
    for (int i = 1; i <= 40; ++i)
        h.model.appendRow(message(i % 2 ? u"user"_s : u"assistant"_s, u"Wiadomość numer %1"_s.arg(i), i));
    h.setLook({{u"conversation"_s, u"AI/Rozmowa.md"_s}});
    QVERIFY(h.part(39, ChatTranscriptView::Part::Bubble).height() > 0);
    QVERIFY(h.part(39, ChatTranscriptView::Part::Row).bottom() <= 500.5f);
    QCOMPARE(h.chat().partBounds(0, ChatTranscriptView::Part::Row), std::nullopt);
    h.model.appendRow(message(u"assistant"_s, u"Najnowsza"_s, 41));
    h.tw.settle();
    QVERIFY(h.part(40, ChatTranscriptView::Part::Bubble).height() > 0);
    // Scrolled up: a new message comes below, out of view.
    h.tw.simulateScroll({350, 250}, {0, -600});
    h.tw.settle();
    int shown = 0;
    while (shown < 41 && !h.chat().partBounds(shown, ChatTranscriptView::Part::Row))
        ++shown;
    QVERIFY(shown < 40);
    const at::Rect before = h.part(shown, ChatTranscriptView::Part::Row);
    h.model.appendRow(message(u"assistant"_s, u"Jeszcze jedna"_s, 42));
    h.tw.settle();
    QCOMPARE(h.chat().partBounds(41, ChatTranscriptView::Part::Row), std::nullopt);
    QCOMPARE(h.part(shown, ChatTranscriptView::Part::Row).top(), before.top());
    // Another conversation: from its end again.
    h.setLook({{u"conversation"_s, u"AI/Inna.md"_s}});
    QVERIFY(h.part(41, ChatTranscriptView::Part::Bubble).height() > 0);
}

// showRow: a message far up in the middle of the view (a search's match); no such row: nothing.
void TestAtramentChatTranscript::messageShownInTheMiddle()
{
    Harness h(700, 500, false);
    for (int i = 1; i <= 40; ++i)
        h.model.appendRow(message(i % 2 ? u"user"_s : u"assistant"_s, u"Wiadomość numer %1"_s.arg(i), i));
    h.tw.settle();
    QCOMPARE(h.chat().partBounds(5, ChatTranscriptView::Part::Row), std::nullopt);
    h.view.update(h.app, [](ChatTranscriptView &v, at::Context<ChatTranscriptView> &cx) { v.showRow(5, cx); });
    h.tw.settle();
    const at::Rect row = h.part(5, ChatTranscriptView::Part::Row);
    QVERIFY(row.height() > 0);
    QVERIFY2(std::abs(row.center().y - 250) < row.height(), qPrintable(QString::number(row.center().y)));
    for (const int bad : {-1, 40}) {
        h.view.update(h.app, [bad](ChatTranscriptView &v, at::Context<ChatTranscriptView> &cx) { v.showRow(bad, cx); });
        h.tw.settle();
        QCOMPARE(h.part(5, ChatTranscriptView::Part::Row).top(), row.top());
    }
}

// A search's match: the message at that line of the page framed in the accent.
void TestAtramentChatTranscript::foundMessageFramed()
{
    Harness h;
    const at::Color accent = h.chat().look().accent;
    QVERIFY(!h.hasBorder(accent));
    h.setLook({{u"foundLine"_s, 4}});
    QCOMPARE(h.framed(accent, {2, 2, 2, 2}), 1); // (the answer's alone, two pixels wide)
    h.setLook({{u"foundLine"_s, 0}});
    QCOMPARE(h.framed(accent, {2, 2, 2, 2}), 0);
    // A message on the page's first line (no frontmatter) is one too; −1 is none, a line-less one's too.
    h.model.item(0)->setData(0, ChatMessageModel::LineRole);
    h.tw.settle();
    QCOMPARE(h.framed(accent, {2, 2, 2, 2}), 1);
    h.model.item(0)->setData(-1, ChatMessageModel::LineRole);
    h.setLook({{u"foundLine"_s, -1}});
    QCOMPARE(h.framed(accent, {2, 2, 2, 2}), 0);
}

// The time under a bubble, on its side, in from the bubble's edge by the bubble's padding.
void TestAtramentChatTranscript::timeOnItsSide()
{
    Harness h;
    const float in = h.chat().look().tokens.space3;
    const at::AccessibilityNode *mine = h.node(at::Role::Text, u"10:01");
    const at::AccessibilityNode *theirs = h.node(at::Role::Text, u"10:02");
    QVERIFY(mine && theirs);
    const auto [m0, m1] = h.glyphs(mine->bounds);
    const auto [t0, t1] = h.glyphs(theirs->bounds);
    QVERIFY2(std::abs(h.part(0, ChatTranscriptView::Part::Bubble).right() - in - m1) < 2,
             qPrintable(QString::number(m1)));
    QVERIFY2(std::abs(h.part(1, ChatTranscriptView::Part::Bubble).left() + in - t0) < 2,
             qPrintable(QString::number(t0)));
}

// A day's header above a later message has room above it (the first's does not).
void TestAtramentChatTranscript::dayAboveALaterMessage()
{
    Harness h;
    h.model.item(1)->setData(u"Wczoraj"_s, ChatMessageModel::DayRole);
    h.tw.settle();
    const float first = h.part(0, ChatTranscriptView::Part::Day).height();
    const float later = h.part(1, ChatTranscriptView::Part::Day).height();
    QCOMPARE(later - first, h.chat().look().tokens.space2);
}

// One message taller than the view opens at its end.
void TestAtramentChatTranscript::longMessageOpensAtItsEnd()
{
    Harness h(700, 300, false);
    h.model.appendRow(
            message(u"assistant"_s, QString(u"Długi akapit o żółwiach. "_s).repeated(80) + u"\n\nKoniec."_s, 1));
    h.setLook({{u"conversation"_s, u"AI/Długa.md"_s}});
    const at::Rect bubble = h.part(0, ChatTranscriptView::Part::Bubble);
    QVERIFY(bubble.height() > 300);
    QVERIFY2(bubble.bottom() <= 300 && bubble.bottom() > 250, qPrintable(QString::number(bubble.bottom())));
}

// revealRow: the least scroll that shows a message; parts by their names.
void TestAtramentChatTranscript::revealAndParts()
{
    Harness h(700, 500, false);
    for (int i = 1; i <= 40; ++i)
        h.model.appendRow(message(i % 2 ? u"user"_s : u"assistant"_s, u"Wiadomość numer %1"_s.arg(i), i));
    h.tw.settle();
    h.view.update(h.app, [](ChatTranscriptView &v, at::Context<ChatTranscriptView> &cx) { v.revealRow(3, cx); });
    h.tw.settle();
    QVERIFY(h.part(3, ChatTranscriptView::Part::Row).height() > 0);
    QVERIFY(h.part(3, ChatTranscriptView::Part::Row).top() >= -0.5f);
    // (What the last frame drew: the end it showed before is gone.)
    QCOMPARE(h.chat().partBounds(39, ChatTranscriptView::Part::Row), std::nullopt);
    QCOMPARE(h.chat().currentRow(), -1);
    QVERIFY(ChatTranscriptView::partNamed(u"footer"_s) == ChatTranscriptView::Part::Footer);
    const std::pair<QString, ChatTranscriptView::Part> names[] = {
            {u"bubble"_s, ChatTranscriptView::Part::Bubble}, {u"link"_s, ChatTranscriptView::Part::Link},
            {u"day"_s, ChatTranscriptView::Part::Day},       {u"reveal"_s, ChatTranscriptView::Part::Reveal},
            {u"wake"_s, ChatTranscriptView::Part::Wake},     {u"time"_s, ChatTranscriptView::Part::Time},
            {u"row"_s, ChatTranscriptView::Part::Row},       {u"cokolwiek"_s, ChatTranscriptView::Part::Row}};
    for (const auto &[name, part] : names)
        QVERIFY2(ChatTranscriptView::partNamed(name) == part, qPrintable(name));
}

// The conversation's rows come after the view opened (the model reads the page later): shown from
// their end.
void TestAtramentChatTranscript::rowsAfterTheViewOpened()
{
    Harness h(700, 500, false);
    h.setLook({{u"conversation"_s, u"AI/Rozmowa.md"_s}});
    for (int i = 1; i <= 40; ++i)
        h.model.appendRow(message(i % 2 ? u"user"_s : u"assistant"_s, u"Wiadomość numer %1"_s.arg(i), i));
    h.tw.settle();
    QVERIFY(h.part(39, ChatTranscriptView::Part::Bubble).height() > 0);
    QCOMPARE(h.chat().partBounds(0, ChatTranscriptView::Part::Row), std::nullopt);
}

// A bubble's text starts inside its frame and padding; lines of a list one after another 2 px
// apart, a paragraph after a blank line further down; a bullet's text after the marker's column.
void TestAtramentChatTranscript::bubblePaddingAndSpacing()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"assistant"_s, u"- pierwszy\n- drugi\n\nAkapit po przerwie\n"_s, 1));
    h.tw.settle();
    const ChatLook &look = h.chat().look();
    const at::Rect bubble = h.part(0, ChatTranscriptView::Part::Bubble);
    const at::AccessibilityNode *first = h.node(at::Role::Text, u"pierwszy");
    const at::AccessibilityNode *second = h.node(at::Role::Text, u"drugi");
    const at::AccessibilityNode *para = h.node(at::Role::Text, u"Akapit po przerwie");
    QVERIFY(first && second && para);
    QCOMPARE(first->bounds.top() - bubble.top(), look.tokens.space2 + 1);        // the padding (the frame over it)
    QCOMPARE(first->bounds.left() - bubble.left(), look.tokens.space3 + 14 + 6); // the marker's column, the gap
    QCOMPARE(second->bounds.top() - first->bounds.bottom(), 2.0f);
    QCOMPARE(para->bounds.top() - second->bounds.bottom(), look.tokens.space2);
    // Under the last block only the padding.
    QCOMPARE(bubble.bottom() - para->bounds.bottom(), look.tokens.space2 + 1);
}

// A table in a narrow bubble (its width the text's): the text after it on one line, under it only
// the padding (the bubble's width found once, its blocks laid out at it).
void TestAtramentChatTranscript::tableInANarrowBubble()
{
    Harness h(1280, 800, false);
    h.model.appendRow(message(u"assistant"_s,
                              u"Jutro masz trzy rzeczy:\n\n- kupić **chleb**\n- zadzwonić do mamy\n\n"
                              u"| Kiedy | Co |\n|---|---|\n| 10:00 | dentysta |\n\nSzczegóły w [[Spis treści]]."_s,
                              1));
    h.tw.settle();
    const at::Rect bubble = h.part(0, ChatTranscriptView::Part::Bubble);
    const at::Rect last = h.bounds(at::Role::Text, u"Szczegóły");
    QVERIFY(last.width() > 0);
    QVERIFY2(bubble.bottom() - last.bottom() < h.chat().look().tokens.space2 + 2,
             qPrintable(u"bubble %1..%2, its last text %3..%4"_s.arg(bubble.top())
                                .arg(bubble.bottom())
                                .arg(last.top())
                                .arg(last.bottom())));
}

// An empty message (a picture's alone): a bubble as small as ChatView's, 24 px and the padding.
void TestAtramentChatTranscript::emptyMessageBubble()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"user"_s, QString(), 1));
    h.tw.settle();
    QCOMPARE(h.part(0, ChatTranscriptView::Part::Bubble).width(), 24 + 2 * h.chat().look().tokens.space3);
}

// A message with links: its first is the row's link part (a self-test clicks there).
void TestAtramentChatTranscript::firstLinkOfMany()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"assistant"_s, u"Zobacz [[Alfa]], potem [[Beta]] i [[Gamma]]."_s, 1));
    h.tw.settle();
    h.tw.simulateClick(h.part(0, ChatTranscriptView::Part::Link).center());
    QVERIFY2(h.actions.last().contains(u"Alfa"_s), qPrintable(h.actions.last()));
}

// The list's footer: as tall as the view is told (ChatView's QML footer, placed there by
// AtramentView), under the last message as wide as a message's row; kept at the view's bottom while
// it grows at the end; scrolled up, its growth moves nothing.
void TestAtramentChatTranscript::footerReserved()
{
    Harness h(700, 500, false);
    for (int i = 1; i <= 20; ++i)
        h.model.appendRow(message(i % 2 ? u"user"_s : u"assistant"_s, u"Wiadomość numer %1"_s.arg(i), i));
    h.setLook({{u"conversation"_s, u"AI/Rozmowa.md"_s}});
    const auto setFooter = [&h](float height) {
        h.view.update(h.app, [height](ChatTranscriptView &v, at::Context<ChatTranscriptView> &cx) {
            v.setFooterHeight(height, cx);
        });
        h.tw.settle();
    };
    setFooter(120);
    const at::Rect footer = h.part(-1, ChatTranscriptView::Part::Footer);
    const at::Rect last = h.part(19, ChatTranscriptView::Part::Row);
    QCOMPARE(footer.height(), 120.0f);
    QVERIFY(footer.top() >= last.bottom() - 0.5f);
    QCOMPARE(footer.left(), h.chat().look().sideMargin());
    QCOMPARE(footer.width(), 700 - 2 * h.chat().look().sideMargin());
    QVERIFY2(footer.bottom() <= 500.5f && footer.bottom() > 480, qPrintable(QString::number(footer.bottom())));
    // Growing at the end (the answer being written): its bottom stays at the view's.
    setFooter(260);
    QVERIFY2(h.part(-1, ChatTranscriptView::Part::Footer).bottom() > 480,
             qPrintable(QString::number(h.part(-1, ChatTranscriptView::Part::Footer).bottom())));
    QCOMPARE(h.part(-1, ChatTranscriptView::Part::Footer).height(), 260.0f);
    // Scrolled up: its growth moves nothing.
    h.tw.simulateScroll({350, 250}, {0, -400});
    h.tw.settle();
    int shown = 0;
    while (shown < 20 && !h.chat().partBounds(shown, ChatTranscriptView::Part::Row))
        ++shown;
    const at::Rect before = h.part(shown, ChatTranscriptView::Part::Row);
    setFooter(300);
    QCOMPARE(h.part(shown, ChatTranscriptView::Part::Row).top(), before.top());
}

// A message's pictures above its text: one as wide as the bubble allows (280 px at most), two side by
// side; each an image for screen readers, a click asking to open it; the bubble as wide as they are.
void TestAtramentChatTranscript::picturesAboveTheText()
{
    QTemporaryDir dir;
    QImage wide(400, 200, QImage::Format_RGB32);
    wide.fill(Qt::red);
    const QString a = dir.filePath(u"kot.png"_s), b = dir.filePath(u"pies.png"_s);
    QVERIFY(wide.save(a) && wide.save(b));
    Harness h(700, 900, false);
    auto *one = message(u"user"_s, u"Zobacz"_s, 1);
    one->setData(QVariant::fromValue(QList<QUrl>{QUrl::fromLocalFile(a)}), ChatMessageModel::PicturesRole);
    one->setData(QStringList{u"attachments/kot.png"_s}, ChatMessageModel::PicturePathsRole);
    auto *two = message(u"user"_s, QString(), 2);
    two->setData(QVariant::fromValue(QList<QUrl>{QUrl::fromLocalFile(a), QUrl::fromLocalFile(b)}),
                 ChatMessageModel::PicturesRole);
    two->setData(QStringList{u"attachments/mysz.png"_s, u"attachments/pies.png"_s}, ChatMessageModel::PicturePathsRole);
    h.model.appendRow(one);
    h.model.appendRow(two);
    h.tw.settle();
    const float pad = h.chat().look().tokens.space3;
    // (Decoded on the cache's threads: as tall as ¾ of its width until its shape is read.)
    const auto kotHeight = [&h] {
        h.tw.settle();
        const at::AccessibilityNode *n = h.node(at::Role::Image, u"attachments/kot.png");
        return n ? n->bounds.height() : -1.0f;
    };
    QTRY_COMPARE(kotHeight(), 140.0f); // (its shape: 2 : 1, under ¾ of its width)
    const at::AccessibilityNode *kot = h.node(at::Role::Image, u"attachments/kot.png");
    QVERIFY2(kot, qPrintable(h.dump()));
    QCOMPARE(kot->bounds.width(), 280.0f);
    // Painted once decoded (red), not the placeholder.
    QTRY_VERIFY((h.tw.settle(),
                 near(h.tw.pixel(int(kot->bounds.center().x), int(kot->bounds.center().y)), at::rgb(0xff0000))));
    QCOMPARE(h.part(0, ChatTranscriptView::Part::Bubble).width(), 280 + 2 * pad);
    const at::AccessibilityNode *text = h.node(at::Role::Text, u"Zobacz");
    QVERIFY(text && text->bounds.top() >= kot->bounds.bottom());
    // Two: side by side, each half the width.
    int images = 0;
    for (const at::AccessibilityNode *n : h.window().accessibilityTree().nodes())
        images += n->role == at::Role::Image && n->bounds.top() > h.part(1, ChatTranscriptView::Part::Bubble).top() ? 1
                                                                                                                    : 0;
    QCOMPARE(images, 2);
    const at::AccessibilityNode *pies = h.node(at::Role::Image, u"attachments/pies.png");
    QVERIFY(pies);
    QCOMPARE(pies->bounds.width(), (280 - h.chat().look().tokens.space1) / 2);
    // A click opens it.
    h.tw.simulateClick(pies->bounds.center());
    QCOMPARE(h.actions.last(), u"picture path=attachments/pies.png"_s);
}

// A tall picture cropped to its box (¾ of its width): nothing of it below; in a narrow window the
// pictures as wide as the bubble allows inside its padding.
void TestAtramentChatTranscript::picturesCroppedAndNarrow()
{
    QTemporaryDir dir;
    QImage tall(200, 400, QImage::Format_RGB32);
    tall.fill(Qt::red);
    const QString path = dir.filePath(u"wieża.png"_s);
    QVERIFY(tall.save(path));
    Harness h(320, 700, false);
    auto *one = message(u"user"_s, u"Wieża"_s, 1);
    one->setData(QVariant::fromValue(QList<QUrl>{QUrl::fromLocalFile(path)}), ChatMessageModel::PicturesRole);
    one->setData(QStringList{u"attachments/wieża.png"_s}, ChatMessageModel::PicturePathsRole);
    h.model.appendRow(one);
    h.tw.settle();
    const ChatLook &look = h.chat().look();
    const float width = (320 - 2 * look.sideMargin()) * 0.82f - 2 * look.tokens.space3;
    const auto box = [&h] {
        h.tw.settle();
        const at::AccessibilityNode *n = h.node(at::Role::Image, u"attachments/wieża.png");
        return n ? n->bounds : at::Rect{};
    };
    QTRY_VERIFY(near(h.tw.pixel(int(box().center().x), int(box().center().y)), at::rgb(0xff0000)));
    const at::Rect b = box();
    QCOMPARE(b.width(), width);
    QCOMPARE(b.height(), width * 0.75f);
    QVERIFY(!near(h.tw.pixel(int(b.center().x), int(b.bottom() + 2)), at::rgb(0xff0000)));
}

// A block's selected part: the ends' blocks from / to their offsets (clamped to the text), the
// blocks between whole, either way round; another row, an empty selection, a block outside: none.
void TestAtramentChatTranscript::selectionRange_data()
{
    QTest::addColumn<int>("row");
    QTest::addColumn<int>("block");
    QTest::addColumn<int>("from"); // the range, −1: none
    QTest::addColumn<int>("to");
    // The selection: row 2, from (1, 3) to (3, 2); texts 10 long.
    QTest::newRow("before") << 2 << 0 << -1 << -1;
    QTest::newRow("its first block") << 2 << 1 << 3 << 10;
    QTest::newRow("between") << 2 << 2 << 0 << 10;
    QTest::newRow("its last block") << 2 << 3 << 0 << 2;
    QTest::newRow("after") << 2 << 4 << -1 << -1;
    QTest::newRow("another row") << 1 << 2 << -1 << -1;
}

void TestAtramentChatTranscript::selectionRange()
{
    QFETCH(int, row);
    QFETCH(int, block);
    QFETCH(int, from);
    QFETCH(int, to);
    for (const bool reversed : {false, true}) {
        ChatSelection s{2, {1, 3}, {3, 2}};
        if (reversed)
            std::swap(s.anchor, s.focus);
        const std::optional<at::Range> r = s.rangeIn(row, block, 10);
        if (from < 0) {
            QVERIFY(!r);
            continue;
        }
        QVERIFY(r);
        QCOMPARE(r->start, from);
        QCOMPARE(r->end, to);
    }
    // Within one block; an end past the text clamped; the ends at one place: nothing.
    QCOMPARE(ChatSelection({0, {1, 4}, {1, 7}}).rangeIn(0, 1, 10)->start, 4);
    QCOMPARE(ChatSelection({0, {1, 4}, {1, 70}}).rangeIn(0, 1, 10)->end, 10);
    QVERIFY(!ChatSelection({0, {1, 4}, {1, 4}}).rangeIn(0, 1, 10));
    QVERIFY(!ChatSelection({0, {1, 4}, {2, 0}}).rangeIn(0, 2, 10));  // (its last block from 0 to 0)
    QVERIFY(!ChatSelection({0, {1, 10}, {2, 3}}).rangeIn(0, 1, 10)); // (its first block from its end)
    QVERIFY(!ChatSelection().rangeIn(-1, 0, 10));
}

// The selected text of a message's blocks: parts of the ends', the blocks between, a table or a rule
// adding nothing, no-break spaces as spaces, an end past the last block ending there.
void TestAtramentChatTranscript::selectedTextOfBlocks()
{
    const std::vector<ChatBlock> blocks =
            chatBlocks(u"Żółwie jedzą sałatę\n\n---\n\n| a |\n|---|\n| b |\n\n```\nkod\n```\n\nKoniec i\u00A0już"_s,
                       markdown::RenderContext{});
    QCOMPARE(int(blocks.size()), 5);
    QCOMPARE(chatSelectedText(blocks, {0, 7}, {0, 12}), u"jedzą"_s);
    QCOMPARE(chatSelectedText(blocks, {4, 6}, {0, 7}), u"jedzą sałatę\nkod\nKoniec"_s);
    QCOMPARE(chatSelectedText(blocks, {4, 7}, {9, 0}), u"i już"_s);
    QCOMPARE(chatSelectedText(blocks, {1, 0}, {2, 1}), QString());
}

// A drag over a message's text selects it (drawn on the selection's ground); Ctrl+C copies it.
void TestAtramentChatTranscript::dragSelectsAndCopies()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"assistant"_s, u"Żółwie jedzą sałatę i ogórki."_s, 1));
    h.tw.settle();
    const at::Rect text = h.bounds(at::Role::Text, u"Żółwie jedzą");
    QVERIFY(text.width() > 0);
    const float y = text.center().y;
    h.tw.simulateMouseDown({text.left() + 1, y});
    h.tw.simulateMouseMove({text.left() + 60, y}, at::MouseButton::Left);
    h.tw.simulateMouseMove({text.right() - 1, y}, at::MouseButton::Left);
    h.tw.simulateMouseUp({text.right() - 1, y});
    h.tw.settle();
    // (No-break spaces copied as spaces.)
    QCOMPARE(h.chat().selectedText(), u"Żółwie jedzą sałatę i ogórki."_s.left(h.chat().selectedText().size()));
    QVERIFY2(h.chat().selectedText().size() > 20, qPrintable(h.chat().selectedText()));
    QVERIFY(h.hasTextGround(h.chat().look().selection));
    h.tw.simulateKeystrokes(u"ctrl-c");
    QCOMPARE(QString::fromStdU16String(h.platform->readClipboard().value_or(u"")), h.chat().selectedText());
    // Esc: none.
    h.tw.simulateKeystrokes(u"escape");
    h.tw.settle();
    QCOMPARE(h.chat().selectedText(), QString());
    QVERIFY(!h.hasTextGround(h.chat().look().selection));
}

// A drag from a message's text above it: to its start; below it: to its end; into the gap between
// two blocks: the end of the one above.
void TestAtramentChatTranscript::dragBeyondTheText()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"assistant"_s, u"Pierwszy akapit\n\nDrugi akapit"_s, 1));
    h.tw.settle();
    const at::Rect first = h.bounds(at::Role::Text, u"Pierwszy");
    const at::Rect second = h.bounds(at::Role::Text, u"Drugi");
    QVERIFY(first.width() > 0 && second.width() > 0);
    const auto drag = [&h](at::Point from, at::Point to) {
        h.tw.simulateMouseDown(from);
        h.tw.simulateMouseMove(to, at::MouseButton::Left);
        h.tw.simulateMouseUp(to);
        h.tw.settle();
        return h.chat().selectedText();
    };
    const at::Point middle{first.left() + 1, first.center().y};
    QCOMPARE(drag({second.left() + 30, second.center().y}, {second.left() + 30, first.top() - 40}),
             u"Pierwszy akapit\nDrug"_s.left(
                     drag({second.left() + 30, second.center().y}, {second.left() + 30, first.top() - 40}).size()));
    QVERIFY(drag({second.left() + 30, second.center().y}, {second.left() + 30, first.top() - 40})
                    .startsWith(u"Pierwszy"_s));
    QCOMPARE(drag(middle, {first.left() + 1, second.bottom() + 200}), u"Pierwszy akapit\nDrugi akapit"_s);
    // In the gap between them: the first paragraph whole (the second's start is as far).
    const float gap = (first.bottom() + second.top()) / 2 + 2;
    QCOMPARE(drag(middle, {first.right() + 50, gap}), u"Pierwszy akapit"_s);
}

// A move inside the slop selects nothing; past it, it does; a plain click on the text clears it.
void TestAtramentChatTranscript::slopAndPlainClick()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"assistant"_s, u"Żółwie jedzą sałatę i ogórki."_s, 1));
    h.tw.settle();
    const at::Rect text = h.bounds(at::Role::Text, u"Żółwie");
    const float y = text.center().y;
    h.tw.simulateMouseDown({text.left() + 40, y});
    h.tw.simulateMouseMove({text.left() + 42, y}, at::MouseButton::Left);
    h.tw.simulateMouseUp({text.left() + 42, y});
    h.tw.settle();
    QCOMPARE(h.chat().selectedText(), QString());
    h.tw.simulateMouseDown({text.left() + 40, y});
    h.tw.simulateMouseMove({text.left() + 44.5f, y}, at::MouseButton::Left);
    h.tw.simulateMouseMove({text.right() - 1, y}, at::MouseButton::Left);
    h.tw.simulateMouseUp({text.right() - 1, y});
    h.tw.settle();
    QVERIFY(!h.chat().selectedText().isEmpty());
    h.tw.simulateClick({text.left() + 10, y});
    h.tw.settle();
    QCOMPARE(h.chat().selectedText(), QString());
}

// The selected message gone: its selection with it (a message coming in its place is not selected).
void TestAtramentChatTranscript::selectionForgottenWithItsMessage()
{
    Harness h;
    const at::Rect text = h.bounds(at::Role::Text, u"Szczegóły");
    QVERIFY(text.width() > 0);
    h.tw.simulateMouseDown({text.left() + 1, text.center().y});
    h.tw.simulateMouseMove({text.right() - 1, text.center().y}, at::MouseButton::Left);
    h.tw.simulateMouseUp({text.right() - 1, text.center().y});
    h.tw.settle();
    QVERIFY(!h.chat().selectedText().isEmpty());
    h.model.removeRow(1);
    h.tw.settle();
    h.model.appendRow(message(u"assistant"_s, kAnswer, 2));
    h.tw.settle();
    QCOMPARE(h.chat().selectedText(), QString());
}

// A table's cells are not selectable: a drag over the paragraph before a table selects that paragraph.
void TestAtramentChatTranscript::tableCellsNotSelectable()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"assistant"_s, u"Wyniki pomiarów\n\n| a | b |\n|---|---|\n| 1 | 2 |"_s, 1));
    h.tw.settle();
    const at::Rect text = h.bounds(at::Role::Text, u"Wyniki");
    QVERIFY(text.width() > 0);
    h.tw.simulateMouseDown({text.left() + 1, text.center().y});
    h.tw.simulateMouseMove({text.right() - 1, text.center().y}, at::MouseButton::Left);
    h.tw.simulateMouseUp({text.right() - 1, text.center().y});
    h.tw.settle();
    QVERIFY2(h.chat().selectedText().startsWith(u"Wyniki pomiar"_s), qPrintable(h.chat().selectedText()));
}

// Ctrl+C with nothing selected copies nothing; with a selection a plain C copies nothing and
// another key keeps it.
void TestAtramentChatTranscript::keysWithAndWithoutASelection()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"assistant"_s, u"Żółwie jedzą sałatę i ogórki."_s, 1));
    h.tw.settle();
    const at::Rect text = h.bounds(at::Role::Text, u"Żółwie");
    h.tw.simulateClick(text.center()); // (the view takes the keyboard)
    h.tw.simulateKeystrokes(u"ctrl-c");
    QVERIFY(!h.platform->readClipboard());
    h.tw.simulateMouseDown({text.left() + 1, text.center().y});
    h.tw.simulateMouseMove({text.right() - 1, text.center().y}, at::MouseButton::Left);
    h.tw.simulateMouseUp({text.right() - 1, text.center().y});
    h.tw.settle();
    const QString selected = h.chat().selectedText();
    QVERIFY(!selected.isEmpty());
    h.tw.simulateKeystrokes(u"c");
    QVERIFY(!h.platform->readClipboard());
    h.tw.simulateKeystrokes(u"a");
    h.tw.settle();
    QCOMPARE(h.chat().selectedText(), selected);
}

// A press outside every bubble and a drag over a message's text: the selection stays as it was.
void TestAtramentChatTranscript::dragFromOutsideMovesNothing()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"assistant"_s, u"Żółwie jedzą sałatę i ogórki."_s, 1));
    h.tw.settle();
    const at::Rect text = h.bounds(at::Role::Text, u"Żółwie");
    h.tw.simulateMouseDown({text.left() + 1, text.center().y});
    h.tw.simulateMouseMove({text.left() + 60, text.center().y}, at::MouseButton::Left);
    h.tw.simulateMouseUp({text.left() + 60, text.center().y});
    h.tw.settle();
    const QString selected = h.chat().selectedText();
    QVERIFY(!selected.isEmpty());
    const at::Point outside{690, text.center().y};
    h.tw.simulateMouseDown(outside);
    h.tw.simulateMouseMove({text.right() - 1, text.center().y}, at::MouseButton::Left);
    h.tw.simulateMouseUp({text.right() - 1, text.center().y});
    h.tw.settle();
    QCOMPARE(h.chat().selectedText(), selected);
}

// From a paragraph down into the list below: the blocks between whole, joined by new lines.
void TestAtramentChatTranscript::selectionAcrossBlocks()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"assistant"_s, u"Na zakupy:\n\n- chleb\n- masło\n\nI tyle."_s, 1));
    h.tw.settle();
    const at::Rect first = h.bounds(at::Role::Text, u"Na zakupy");
    const at::Rect last = h.bounds(at::Role::Text, u"masło");
    QVERIFY(first.width() > 0 && last.width() > 0);
    h.tw.simulateMouseDown({first.left() + 1, first.center().y});
    h.tw.simulateMouseMove({last.right() + 40, last.center().y}, at::MouseButton::Left);
    h.tw.simulateMouseUp({last.right() + 40, last.center().y});
    h.tw.settle();
    QCOMPARE(h.chat().selectedText(), u"Na zakupy:\nchleb\nmasło"_s);
}

// A press that does not move is a click: the selection goes, a link is followed.
void TestAtramentChatTranscript::clickClearsTheSelection()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"assistant"_s, u"Zobacz [[Spis treści]] i notatki o żółwiach."_s, 1));
    h.tw.settle();
    const at::Rect text = h.bounds(at::Role::Text, u"notatki");
    QVERIFY(text.width() > 0);
    const float y = text.center().y;
    h.tw.simulateMouseDown({text.left() + 1, y});
    h.tw.simulateMouseMove({text.right() - 1, y}, at::MouseButton::Left);
    h.tw.simulateMouseUp({text.right() - 1, y});
    h.tw.settle();
    QVERIFY(!h.chat().selectedText().isEmpty());
    h.tw.simulateClick(h.part(0, ChatTranscriptView::Part::Link).center());
    h.tw.settle();
    QCOMPARE(h.chat().selectedText(), QString());
    QVERIFY2(h.actions.last().startsWith(u"link href="_s), qPrintable(h.actions.last()));
}

// The menu opened on a message with a selection tells it (its "Copy selection").
void TestAtramentChatTranscript::menuOnTheSelection()
{
    Harness h(700, 700, false);
    h.model.appendRow(message(u"assistant"_s, u"Żółwie jedzą sałatę."_s, 1));
    h.model.appendRow(message(u"user"_s, u"Dzięki"_s, 2));
    h.tw.settle();
    const at::Rect text = h.bounds(at::Role::Text, u"Żółwie");
    QVERIFY(text.width() > 0);
    const float y = text.center().y;
    h.tw.simulateMouseDown({text.left() + 1, y});
    h.tw.simulateMouseMove({text.right() - 1, y}, at::MouseButton::Left);
    h.tw.simulateMouseUp({text.right() - 1, y});
    h.tw.settle();
    const QString selected = h.chat().selectedText();
    QVERIFY(!selected.isEmpty());
    h.tw.simulateClick(text.center(), at::MouseButton::Right);
    QCOMPARE(h.lastArgs.value(u"selected"_s).toString(), selected);
    // Another message's menu: no selection of its.
    h.tw.simulateClick(h.part(1, ChatTranscriptView::Part::Bubble).center(), at::MouseButton::Right);
    QCOMPARE(h.lastArgs.value(u"selected"_s).toString(), QString());
}

// An AI message's work log is a part still QML: a box above its bubble of the size the host tells
// (0 until told: no room), recorded with its row and number for the host to put its item on; the
// user's messages have none.
void TestAtramentChatTranscript::workLogHostedAboveTheBubble()
{
    Harness h;
    const auto partOf = [&h](int number, const QString &kind) -> std::optional<at::Rect> {
        for (const ChatTranscriptView::HostedPart &p : h.chat().hostedParts())
            if (p.number == number && p.part == kind)
                return p.bounds;
        return std::nullopt;
    };
    QVERIFY(!partOf(1, u"worklog"_s)); // (the user's)
    QVERIFY(partOf(2, u"worklog"_s));
    QCOMPARE(partOf(2, u"worklog"_s)->height(), 0.0f);
    const float bubbleTop = h.part(1, ChatTranscriptView::Part::Bubble).top();
    h.view.update(h.app, [](ChatTranscriptView &v, at::Context<ChatTranscriptView> &cx) {
        v.setPartSize(2, u"worklog"_s, {300, 50}, cx);
    });
    h.tw.settle();
    const at::Rect log = *partOf(2, u"worklog"_s);
    QCOMPARE(log.height(), 50.0f);
    QCOMPARE(log.left(), h.chat().look().sideMargin());
    QCOMPARE(log.width(), std::min(700 - 2 * h.chat().look().sideMargin(), 640.0f));
    QVERIFY(log.bottom() <= h.part(1, ChatTranscriptView::Part::Bubble).top());
    QVERIFY(h.part(1, ChatTranscriptView::Part::Bubble).top() >= bubbleTop + 50);
    // The user's message above it gone: the answer keeps its work log's size.
    h.model.removeRow(0);
    h.tw.settle();
    QCOMPARE(partOf(2, u"worklog"_s)->height(), 50.0f);
    // Another conversation: no size told yet (its message 2 is another message).
    h.setLook({{u"conversation"_s, u"AI/Inna.md"_s}});
    QCOMPARE(partOf(2, u"worklog"_s)->height(), 0.0f);
    // (No list item of its own for screen readers: the item's nodes are Qt Quick's.)
    QVERIFY(h.dump().contains(u"Plan na jutro"_s));
}

// A message with drawings (the model's `segments`): its bubble's content is a part still QML — no
// blocks drawn —, as wide as the host tells (the bubble's padding around it, its maximum at most).
void TestAtramentChatTranscript::drawingsHostedInTheBubble()
{
    Harness h(700, 700, false);
    auto *chart = message(u"assistant"_s, u"Wykres:\n\n```chart\nbar\n```"_s, 1);
    chart->setData(QVariantList{QVariantMap{{u"kind"_s, u"html"_s}}, QVariantMap{{u"kind"_s, u"chart"_s}}},
                   ChatMessageModel::SegmentsRole);
    h.model.appendRow(chart);
    h.tw.settle();
    QVERIFY(!h.dump().contains(u"Wykres"_s));
    h.view.update(h.app, [](ChatTranscriptView &v, at::Context<ChatTranscriptView> &cx) {
        v.setPartSize(1, u"drawings"_s, {320, 180}, cx);
    });
    h.tw.settle();
    std::optional<at::Rect> drawings;
    for (const ChatTranscriptView::HostedPart &p : h.chat().hostedParts())
        if (p.part == u"drawings")
            drawings = p.bounds;
    QVERIFY(drawings);
    QCOMPARE(drawings->width(), 320.0f);
    QCOMPARE(drawings->height(), 180.0f);
    const at::Rect bubble = h.part(0, ChatTranscriptView::Part::Bubble);
    QCOMPARE(bubble.width(), 320 + 2 * h.chat().look().tokens.space3);
    QCOMPARE(drawings->left(), bubble.left() + h.chat().look().tokens.space3);
    // Wider than the bubble may be: the bubble's maximum.
    h.view.update(h.app, [](ChatTranscriptView &v, at::Context<ChatTranscriptView> &cx) {
        v.setPartSize(1, u"drawings"_s, {2000, 180}, cx);
    });
    h.tw.settle();
    QCOMPARE(h.part(0, ChatTranscriptView::Part::Bubble).width(),
             std::min((700 - 2 * h.chat().look().sideMargin()) * 0.92f, 720.0f));
    for (const ChatTranscriptView::HostedPart &p : h.chat().hostedParts())
        if (p.part == u"drawings")
            QCOMPARE(p.bounds.width(),
                     h.part(0, ChatTranscriptView::Part::Bubble).width() - 2 * h.chat().look().tokens.space3);
}

// Only the parts of rows the frame drew are recorded (the host makes items for them alone).
void TestAtramentChatTranscript::hostedPartsOfRowsShownOnly()
{
    Harness h(700, 500, false);
    for (int i = 1; i <= 40; ++i)
        h.model.appendRow(message(i % 2 ? u"user"_s : u"assistant"_s, u"Wiadomość numer %1"_s.arg(i), i));
    h.setLook({{u"conversation"_s, u"AI/Rozmowa.md"_s}});
    QVERIFY(!h.chat().hostedParts().empty());
    for (const ChatTranscriptView::HostedPart &p : h.chat().hostedParts()) {
        QVERIFY(h.chat().partBounds(p.row, ChatTranscriptView::Part::Row));
        QCOMPARE(p.number, p.row + 1);
    }
    QVERIFY(int(h.chat().hostedParts().size()) < 20);
}

void TestAtramentChatTranscript::lookFromItsMap()
{
    const ChatLook defaults;
    const QVariantMap theme{{u"textBase"_s, 17},
                            {u"space3"_s, 14},
                            {u"fontEditor"_s, u"Brulion Literata"_s},
                            {u"fontMono"_s, u"Brulion Mono"_s},
                            {u"fontUi"_s, u"X"_s},
                            {u"touch"_s, true},
                            {u"narrow"_s, true}};
    const ChatLook look = ChatLook::fromMap({{u"mine"_s, QColor(u"#aa0000"_s)},
                                             {u"text"_s, QColor(u"#00aa00"_s)},
                                             {u"theme"_s, theme},
                                             {u"listIndent"_s, 20},
                                             {u"notSent"_s, u"nie dostaje"_s},
                                             {u"foundLine"_s, 7}});
    QCOMPARE(look.mine, at::rgb(0xaa0000));
    QCOMPARE(look.page.text, at::rgb(0x00aa00));
    QCOMPARE(look.theirs, defaults.theirs);
    // The theme's tokens: the text's size and line, the fonts, touch; a narrow window's margin.
    QCOMPARE(look.tokens.textBase, 17.0f);
    QCOMPARE(look.lineHeight(), ThemeTokens::lineHeightPx(17, defaults.lineHeightFactor));
    QVERIFY(look.page.bodyFamily == u"Brulion Literata");
    QVERIFY(look.page.codeFamily == u"Brulion Mono");
    QVERIFY(look.tokens.fontUi == u"X");
    QVERIFY(look.tokens.touch);
    QCOMPARE(look.sideMargin(), 14.0f); // (narrow: space3)
    QCOMPARE(defaults.sideMargin(), defaults.tokens.space5);
    // The chat's own sizes by their names, today's values for the rest.
    QCOMPARE(look.listIndent, 20.0f);
    QCOMPARE(look.picturesMaxWidth, defaults.picturesMaxWidth);
    QCOMPARE(look.notSent, u"nie dostaje"_s);
    QCOMPARE(look.foundLine, 7);
    QCOMPARE(ChatLook::fromMap({}).foundLine, -1);
    QVERIFY(ChatLook::fromMap({}).page.bodyFamily == defaults.page.bodyFamily);
}

QTEST_GUILESS_MAIN(TestAtramentChatTranscript)
#include "tst_atrament_chattranscript.moc"
