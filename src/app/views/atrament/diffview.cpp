#include "diffview.h"

#include "lookmap.h"
#include "pageicons.h"
#include "renderedspans.h"
#include "swipe.h"

#include <QCoreApplication>

#include <algorithm>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using namespace Qt::StringLiterals;
using editor::atr::u16View;

namespace {

constexpr ColorField<DiffLook> kColors[] = {{"background", &DiffLook::background},
                                            {"text", &DiffLook::text},
                                            {"muted", &DiffLook::muted},
                                            {"faint", &DiffLook::faint},
                                            {"sunken", &DiffLook::sunken},
                                            {"hover", &DiffLook::hover},
                                            {"border", &DiffLook::border},
                                            {"borderSubtle", &DiffLook::borderSubtle},
                                            {"delBg", &DiffLook::delBg},
                                            {"addBg", &DiffLook::addBg},
                                            {"delStrong", &DiffLook::delStrong},
                                            {"addStrong", &DiffLook::addStrong},
                                            {"delFg", &DiffLook::delFg},
                                            {"addFg", &DiffLook::addFg},
                                            {"mark", &DiffLook::mark},
                                            {"selection", &DiffLook::selection},
                                            {"focusRing", &DiffLook::focusRing}};
constexpr SizeField<DiffLook> kSizes[] = {{"textSize", &DiffLook::textSize},   {"numberSize", &DiffLook::numberSize},
                                          {"smallSize", &DiffLook::smallSize}, {"lineHeight", &DiffLook::lineHeight},
                                          {"charWidth", &DiffLook::charWidth}, {"iconSize", &DiffLook::iconSize},
                                          {"radius", &DiffLook::radius},       {"barHeight", &DiffLook::barHeight}};
// The state's numbers and switches (GitDiffView's).
constexpr std::pair<const char *, int DiffLook::*> kInts[] = {
        {"selFirst", &DiffLook::selFirst}, {"selLast", &DiffLook::selLast}, {"currentMatch", &DiffLook::currentMatch}};
constexpr std::pair<const char *, bool DiffLook::*> kFlags[] = {
        {"split", &DiffLook::split},           {"wrap", &DiffLook::wrap},
        {"touch", &DiffLook::touch},           {"canStage", &DiffLook::canStage},
        {"canUnstage", &DiffLook::canUnstage}, {"canDiscard", &DiffLook::canDiscard},
        {"canRevert", &DiffLook::canRevert}};

constexpr std::pair<QStringView, DiffKind> kKinds[] = {{u"hunk", DiffKind::Hunk},     {u"equal", DiffKind::Equal},
                                                       {u"delete", DiffKind::Delete}, {u"insert", DiffKind::Insert},
                                                       {u"change", DiffKind::Change}, {u"skip", DiffKind::Skip}};

// A row's numbers by their keys.
constexpr std::pair<const char *, int DiffRow::*> kRowInts[] = {
        {"hunk", &DiffRow::hunk},         {"oldNo", &DiffRow::oldNo},
        {"newNo", &DiffRow::newNo},       {"hiddenLines", &DiffRow::hiddenLines},
        {"oldFirst", &DiffRow::oldFirst}, {"oldLast", &DiffRow::oldLast},
        {"newFirst", &DiffRow::newFirst}, {"newLast", &DiffRow::newLast}};

QString diffWords(const char *text, int n = -1)
{
    return QCoreApplication::translate("GitDiffView", text, nullptr, n);
}

// Tab's step: 1, Shift+Tab's −1, another key's 0.
int tabStep(const at::Keystroke &k)
{
    const std::u16string name = k.toString();
    return name == u"tab" ? 1 : name == u"shift-tab" ? -1 : 0;
}

// A unified row's sign column and its text's padding after the line.
constexpr float kSignWidth = 16;
constexpr float kTextPadding = 8;

// The widest unified line's columns (a hunk's header and a skip row are no line).
int widestLine(const std::vector<DiffRow> &rows)
{
    int widest = 0;
    for (const DiffRow &r : rows)
        if (r.kind != DiffKind::Hunk && r.kind != DiffKind::Skip)
            widest = std::max(widest, int(r.line.size()));
    return widest;
}

at::Background solid(at::Color c)
{
    return at::Background::solid(c);
}

} // namespace

DiffSeg DiffSeg::fromMap(const QVariantMap &seg)
{
    return {seg.value(u"text"_s).toString(), seg.value(u"changed"_s).toBool()};
}

DiffRow DiffRow::fromMap(const QVariantMap &row)
{
    DiffRow r;
    const QString kind = row.value(u"kind"_s).toString();
    for (const auto &[name, k] : kKinds)
        if (name == kind)
            r.kind = k;
    for (const auto &[key, field] : kRowInts)
        r.*field = row.value(QString::fromLatin1(key), r.*field).toInt();
    r.line = row.value(u"line"_s).toString();
    r.leftLine = row.value(u"leftLine"_s).toString();
    r.rightLine = row.value(u"rightLine"_s).toString();
    r.segs = mapsAs(row.value(u"segs"_s).toList(), &DiffSeg::fromMap);
    r.leftSegs = mapsAs(row.value(u"leftSegs"_s).toList(), &DiffSeg::fromMap);
    r.rightSegs = mapsAs(row.value(u"rightSegs"_s).toList(), &DiffSeg::fromMap);
    return r;
}

std::vector<at::TextSpan> diffLineSpans(const QString &line, const std::vector<DiffSeg> &segs, const QString &query,
                                        at::Color strong, at::Color mark)
{
    std::vector<at::TextSpan> spans;
    auto add = [&spans](int from, int to, at::Color c) {
        at::TextStyleRefinement style;
        style.background = at::TextBackground{c};
        spans.push_back(at::TextSpan{at::Range{from, to}, style});
    };
    int at = 0;
    for (const DiffSeg &s : segs) {
        const int end = at + int(s.text.size());
        if (s.changed && end > at)
            add(at, end, strong);
        at = end;
    }
    if (query.isEmpty())
        return spans;
    for (qsizetype i = line.indexOf(query, 0, Qt::CaseInsensitive); i >= 0;
         i = line.indexOf(query, i + query.size(), Qt::CaseInsensitive))
        add(int(i), int(i + query.size()), mark);
    return spans;
}

DiffLook DiffLook::fromMap(const QVariantMap &look)
{
    DiffLook t = lookFrom(look, kColors, kSizes);
    for (const auto &[key, field] : kInts)
        t.*field = look.value(QString::fromLatin1(key), t.*field).toInt();
    for (const auto &[key, field] : kFlags)
        t.*field = look.value(QString::fromLatin1(key), t.*field).toBool();
    t.monoFamily = look.value(u"monoFamily"_s).toString().toStdU16String();
    t.query = look.value(u"query"_s).toString();
    t.rows = look.value(u"rows"_s).toList();
    return t;
}

DiffView::Part DiffView::partNamed(const QString &name)
{
    return partByName(name,
                      {{u"text"_s, Part::Text},
                       {u"stage"_s, Part::Stage},
                       {u"unstage"_s, Part::Unstage},
                       {u"discard"_s, Part::Discard},
                       {u"revert"_s, Part::Revert}},
                      Part::Row);
}

DiffView::DiffView(at::Context<DiffView> &cx, QObject *) : m_id(cx.entityId()), m_focus(cx.newFocusHandle()) { }

// The rows parsed again only when they are another list (QList compares its shared data first);
// their heights measured again when the rows or what their heights depend on changed.
void DiffView::setLook(DiffLook look, at::Context<DiffView> &cx)
{
    const bool sameRows = look.rows == m_look.rows; // (an empty first list: nothing to parse)
    const bool sameLayout = look.layoutKey() == m_look.layoutKey();
    m_look = std::move(look);
    if (!sameRows) {
        m_rows = mapsAs(m_look.rows, &DiffRow::fromMap);
        m_columns = widestLine(m_rows);
        m_buttonFocus.clear();
        for (std::size_t r = 0; r < m_rows.size(); ++r)
            if (m_rows[r].kind == DiffKind::Hunk)
                m_buttonFocus.emplace(int(r), std::array{cx.newFocusHandle(), cx.newFocusHandle(), cx.newFocusHandle(),
                                                         cx.newFocusHandle()});
        m_heights.reset(m_rows.size(), m_look.lineHeight + 6);
        ++m_parses;
    } else if (!sameLayout) {
        m_heights.markAllEstimated();
    }
    cx.notify();
}

float DiffView::contentWidth() const
{
    return 2 * gutterWidth() + kSignWidth + float(m_columns) * m_look.charWidth + kTextPadding;
}

void DiffView::showRow(int row, at::Context<DiffView> &cx)
{
    scrollTo(row, at::ListPosition::Center, cx);
}

void DiffView::revealRow(int row, at::Context<DiffView> &cx)
{
    scrollTo(row, at::ListPosition::Nearest, cx);
}

void DiffView::scrollTo(int row, at::ListPosition position, at::Context<DiffView> &cx)
{
    if (row < 0 || std::size_t(row) >= m_rows.size())
        return;
    m_list.scrollToRow(std::size_t(row), position);
    cx.notify();
}

// A row's tints, unified (the first) or each half of a split one: the current match on the mark
// colour, a removed line on the delete tint, an added one on the add tint, the side a split line
// has not sunken.
std::pair<at::Color, at::Color> DiffView::tints(int row, const DiffRow &d) const
{
    if (row == m_look.currentMatch)
        return {m_look.mark, m_look.mark};
    switch (d.kind) {
    case DiffKind::Delete: return {m_look.delBg, m_look.split ? m_look.sunken : m_look.delBg};
    case DiffKind::Insert: return {m_look.split ? m_look.sunken : m_look.addBg, m_look.addBg};
    case DiffKind::Change: return {m_look.delBg, m_look.addBg};
    default: return {at::transparent(), at::transparent()};
    }
}

// What screen readers are told of a line: "Removed: …", "Added: …", the line; split "Before: %1.
// After: %2" (an unchanged one: the line).
QString DiffView::rowName(const DiffRow &d) const
{
    if (d.kind == DiffKind::Equal)
        return m_look.split ? d.leftLine : d.line;
    if (m_look.split)
        return diffWords("Before: %1. After: %2").arg(d.leftLine, d.rightLine);
    return (d.kind == DiffKind::Delete ? diffWords("Removed: ") : diffWords("Added: ")) + d.line;
}

void DiffView::act(const QString &action, const QVariantMap &args) const
{
    if (onAction)
        onAction(action, args);
}

bool DiffView::keyDown(const at::KeyDownEvent &e)
{
    const std::u16string key = e.keystroke.toString();
    if (key == u"escape")
        act(u"escape"_s, {});
    else if (key == u"ctrl-f")
        act(u"find"_s, {});
    else
        return false;
    return true;
}

at::AnyElement DiffView::number(int n)
{
    return at::div()
            .w(gutterWidth())
            .flexShrink0()
            .flexRow()
            .justifyEnd()
            .pr(6)
            .pt(3)
            .textSize(m_look.numberSize)
            .textColor(m_look.faint)
            .when(!m_look.monoFamily.empty(),
                  [this](at::Div &&d) { return std::move(d).fontFamily(m_look.monoFamily); })
            .when(n > 0,
                  [n](at::Div &&d) { return std::move(d).child(at::text(QString::number(n).toStdU16String())); });
}

// A line's text: mono, its changed words on `strong` and the query's occurrences marked; wrapped, or
// on one line (unified: moved sideways in its part; split: cut with "…").
at::AnyElement DiffView::lineText(const QString &line, const std::vector<DiffSeg> &segs, at::Color strong)
{
    return at::div()
            .flex1()
            .minW(0)
            .pt(3)
            .pr(kTextPadding)
            .textSize(m_look.textSize)
            .lineHeight(m_look.lineHeight)
            .textColor(m_look.text)
            .when(!m_look.monoFamily.empty(),
                  [this](at::Div &&d) { return std::move(d).fontFamily(m_look.monoFamily); })
            .when(!m_look.wrap, [](at::Div &&d) { return std::move(d).whitespaceNowrap(); })
            // (Split: cut at its half's end with "…" — the text as wide as its part: a column's.)
            .when(!m_look.wrap && m_look.split, [](at::Div &&d) { return std::move(d).flexCol().lineClamp(1); })
            // (Unified: moved by the sideways offset inside its clipped part.)
            .when(sideways(), [this](at::Div &&d) { return std::move(d).ml(-m_sideways.offset()); })
            .child(at::text(u16View(line)).spans(diffLineSpans(line, segs, m_look.query, strong, m_look.mark)));
}

// A line's row (unified or split): its height, its click (select; Shift: extend; a touch's long press
// extends), its parts, the selection's tint over it.
at::Div DiffView::lineRow(int row)
{
    const DiffView *self = this;
    return at::div()
            .relative()
            .wFull()
            .flexRow()
            .minH(22)
            .pb(3)
            .cursorPointer()
            .role(at::Role::ListItem)
            .onClick([self, row](const at::ClickEvent &e, at::Window &, at::App &a) {
                if (!fingerPanned(e, a))
                    self->act(u"select"_s, {{u"row"_s, row}, {u"extend"_s, e.down.modifiers.shift}});
            })
            .onLongPress([self, row](at::Point, at::Window &, at::App &) {
                self->act(u"select"_s, {{u"row"_s, row}, {u"extend"_s, true}});
            })
            .when(m_look.selects(row),
                  [this](at::Div &&d) {
                      return std::move(d).child(at::div().absolute().inset(0).bg(m_look.selection));
                  })
            .child(m_parts.tracker(row, Part::Row, true));
}

at::AnyElement DiffView::unifiedRow(int row, const DiffRow &d)
{
    const bool del = d.kind == DiffKind::Delete, ins = d.kind == DiffKind::Insert;
    return lineRow(row)
            .bg(tints(row, d).first)
            .ariaLabel(u16View(rowName(d)))
            .child(number(d.oldNo))
            .child(number(d.newNo))
            .child(at::div()
                           .w(kSignWidth)
                           .flexShrink0()
                           .pt(3)
                           .textSize(m_look.textSize)
                           .fontSemibold()
                           .textColor(del ? m_look.delFg : m_look.addFg)
                           .when(del || ins,
                                 [del](at::Div &&e) { return std::move(e).child(at::text(del ? u"−" : u"+")); }))
            .child(at::div()
                           .relative()
                           .flex1()
                           .minW(0)
                           .flexRow()
                           .overflowHidden()
                           .child(lineText(d.line, d.segs, del ? m_look.delStrong : m_look.addStrong))
                           .child(m_parts.tracker(row, Part::Text, false)));
}

at::AnyElement DiffView::splitRow(int row, const DiffRow &d)
{
    const auto [left, right] = tints(row, d);
    auto half = [this](at::Color fill, int n, const QString &line, const std::vector<DiffSeg> &segs, at::Color strong) {
        // (Not wrapped, a long line is cut at its half's end.)
        return at::div().relative().flex1().minW(0).flexRow().overflowHidden().bg(fill).child(number(n)).child(
                lineText(line, segs, strong));
    };
    return lineRow(row)
            .ariaLabel(u16View(rowName(d)))
            .child(half(left, d.oldNo, d.leftLine, d.leftSegs, m_look.delStrong)
                           .child(m_parts.tracker(row, Part::Text, false)))
            .child(at::div().w(1).flexShrink0().bg(m_look.border))
            .child(half(right, d.newNo, d.rightLine, d.rightSegs, m_look.addStrong));
}

at::AnyElement DiffView::hunkButton(int row, Part part, const QString &label, const QString &action, int first,
                                    int last)
{
    const DiffView *self = this;
    return at::div()
            .relative()
            .flexShrink0()
            .flexRow()
            .itemsCenter()
            .px(10)
            .h(m_look.touch ? 44 : 24)
            .rounded(m_look.radius)
            .hover([c = m_look.hover](at::Style &s) { s.background = solid(c); })
            .textSize(m_look.textSize)
            .fontMedium()
            .textColor(m_look.text)
            .cursorPointer()
            .role(at::Role::Button)
            .ariaLabel(u16View(label))
            .trackFocus(buttonFocus(row, part))
            // (A ring outside it: its layout stays.)
            .focused([c = m_look.focusRing](at::Style &s) { s.addShadow(at::BoxShadow{c, {}, 0, 2}); })
            .onClick([self, action, first, last](const at::ClickEvent &e, at::Window &w, at::App &a) {
                if (fingerPanned(e, a))
                    return; // (a finger's drag across that ends over it stages nothing)
                self->act(u"hunk"_s, {{u"action"_s, action}, {u"first"_s, first}, {u"last"_s, last}});
                w.stopPropagation();
            })
            .child(at::text(u16View(label)))
            .child(m_parts.tracker(row, part, false));
}

std::vector<DiffView::HunkButton> DiffView::hunkButtons() const
{
    std::vector<HunkButton> out;
    const std::pair<bool, HunkButton> all[] = {{m_look.canStage, {Part::Stage, "Stage", u"stage", false}},
                                               {m_look.canUnstage, {Part::Unstage, "Unstage", u"unstage", true}},
                                               {m_look.canDiscard, {Part::Discard, "Discard…", u"discard", false}},
                                               {m_look.canRevert, {Part::Revert, "Revert…", u"revert", false}}};
    for (const auto &[shown, button] : all)
        if (shown)
            out.push_back(button);
    return out;
}

// A hunk button's focus: Stage … Revert are the parts after Text.
const at::FocusHandle &DiffView::buttonFocus(int row, Part part) const
{
    return m_buttonFocus.at(row)[std::size_t(int(part) - int(Part::Stage))];
}

// The hunks' buttons in Tab's order: by row, each hunk's as drawn.
std::vector<std::pair<int, DiffView::Part>> DiffView::buttonOrder() const
{
    std::vector<std::pair<int, Part>> order;
    const std::vector<HunkButton> buttons = hunkButtons();
    for (const auto &[row, handles] : m_buttonFocus)
        for (const HunkButton &b : buttons)
            order.emplace_back(row, b.part);
    return order;
}

bool DiffView::tabKey(const at::KeyDownEvent &e, at::Window &window, at::Context<DiffView> &cx)
{
    const int by = tabStep(e.keystroke);
    if (by == 0)
        return false;
    // (From none focused: before the first / after the last.)
    const std::vector<std::pair<int, Part>> order = buttonOrder();
    const auto focused = std::find_if(order.begin(), order.end(), [this, &window](const std::pair<int, Part> &b) {
        return buttonFocus(b.first, b.second).isFocused(window);
    });
    const int from = focused != order.end() ? int(focused - order.begin()) : by > 0 ? -1 : int(order.size());
    const int to = from + by;
    if (to < 0 || to >= int(order.size()))
        return false;
    const auto [row, part] = order[std::size_t(to)];
    buttonFocus(row, part).focus(window);
    revealRow(row, cx);
    return true;
}

// A hunk's header on the sunken band (muted, mono, cut at its end) and the actions the file allows.
at::AnyElement DiffView::hunkRow(int row, const DiffRow &d)
{
    at::Div band =
            at::div()
                    .relative()
                    .wFull()
                    .flexRow()
                    .itemsCenter()
                    .gap(4)
                    .px(8)
                    .h(m_look.touch ? 44 : 28)
                    .bg(m_look.sunken)
                    .role(at::Role::Group)
                    .ariaLabel(u16View(d.line))
                    .child(at::div().absolute().top(0).left(0).right(0).h(1).bg(m_look.borderSubtle))
                    .child(at::div()
                                   .flex1()
                                   .minW(0)
                                   .whitespaceNowrap()
                                   .overflowHidden()
                                   .textSize(m_look.numberSize)
                                   .textColor(m_look.muted)
                                   .when(!m_look.monoFamily.empty(),
                                         [this](at::Div &&e) { return std::move(e).fontFamily(m_look.monoFamily); })
                                   .child(at::text(u16View(d.line))));
    for (const HunkButton &b : hunkButtons())
        std::move(band).child(hunkButton(row, b.part, diffWords(b.label), QString::fromUtf16(b.action),
                                         b.oldSide ? d.oldFirst : d.newFirst, b.oldSide ? d.oldLast : d.newLast));
    return std::move(band).child(m_parts.tracker(row, Part::Row, true));
}

// "N unchanged lines": a click shows them all.
at::AnyElement DiffView::skipRow(int row, const DiffRow &d)
{
    const DiffView *self = this;
    const QString words = diffWords("%n unchanged line(s)", d.hiddenLines);
    return at::div()
            .relative()
            .wFull()
            .flexRow()
            .itemsCenter()
            .gap(8)
            .pl(10)
            .h(m_look.touch ? 44 : 26)
            .bg(m_look.sunken)
            .hover([c = m_look.hover](at::Style &s) { s.background = solid(c); })
            .cursorPointer()
            .role(at::Role::Button)
            .ariaLabel(u16View(words))
            .onClick([self](const at::ClickEvent &e, at::Window &, at::App &a) {
                if (!fingerPanned(e, a))
                    self->act(u"expand"_s, {});
            })
            .child(editor::atr::iconElement(u"chevrons-up-down"_s, m_look.iconSize, m_look.faint))
            .child(at::div().textSize(m_look.smallSize).textColor(m_look.muted).child(at::text(u16View(words))))
            .child(m_parts.tracker(row, Part::Row, true));
}

at::AnyElement DiffView::renderRow(std::size_t row)
{
    const DiffRow &d = m_rows[row];
    switch (d.kind) {
    case DiffKind::Hunk: return hunkRow(int(row), d);
    case DiffKind::Skip: return skipRow(int(row), d);
    default: return m_look.split ? splitRow(int(row), d) : unifiedRow(int(row), d);
    }
}

at::AnyElement DiffView::render(at::Window &window, at::Context<DiffView> &)
{
    m_parts.clear();
    // (Wrapped or split: the content as wide as the view, so no offset.)
    const float view = window.viewportSize().width;
    m_sideways.setWidths(sideways() ? contentWidth() : view, view);
    DiffView *self = this;
    const at::EntityId id = m_id;
    const std::u16string family = m_look.uiFamily;
    return withFingerPan<DiffView>(
                   at::div()
                           .id(u"diff")
                           .sizeFull()
                           .flexCol()
                           .bg(m_look.background)
                           .when(!family.empty(), [family](at::Div &&d) { return std::move(d).fontFamily(family); })
                           .trackFocus(m_focus)
                           .onKeyDown([id](const at::KeyDownEvent &e, at::Window &w, at::App &a) {
                               a.updateEntity<DiffView>(id, [&](DiffView &v, at::Context<DiffView> &c) {
                                   if (v.keyDown(e) || v.tabKey(e, w, c))
                                       w.stopPropagation();
                               });
                           })
                           .onScrollWheel([id](const at::ScrollWheelEvent &e, at::Window &w, at::App &a) {
                               a.updateEntity<DiffView>(id, [&e, &w](DiffView &v, at::Context<DiffView> &c) {
                                   if (v.m_sideways.wheel(e)) {
                                       c.notify();
                                       w.stopPropagation(); // (used: not the page's too)
                                   }
                               });
                           }),
                   id) // (a finger's drag across the lines moves them sideways)
            .child(at::list(u"rows", m_heights,
                            [self](std::size_t row, at::Window &, at::App &) -> at::AnyElement {
                                return self->renderRow(row);
                            })
                           .trackScroll(m_list)
                           .ariaLabel(u"Changes")
                           .flex1())
            .when(m_sideways.overflows(),
                  [this](at::Div &&d) { return std::move(d).child(m_sideways.bar(m_look.barHeight)); });
}

} // namespace brulion::views::atr
