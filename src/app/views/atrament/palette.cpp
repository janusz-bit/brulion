#include "palette.h"

#include "keycaps.h"
#include "matchspans.h"
#include "pageicons.h"
#include "renderedspans.h"
#include "uimodels.h"

#include <QCoreApplication>

#include <algorithm>
#include <cmath>
#include <numeric>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using namespace Qt::StringLiterals;
using editor::atr::u16View;

namespace {

constexpr ColorField<PaletteLook> kColors[] = {
        {"text", &PaletteLook::text},         {"muted", &PaletteLook::muted},
        {"faint", &PaletteLook::faint},       {"mark", &PaletteLook::mark},
        {"selected", &PaletteLook::selected}, {"hover", &PaletteLook::hover},
        {"pressed", &PaletteLook::pressed},   {"border", &PaletteLook::border},
        {"caret", &PaletteLook::caret},       {"selection", &PaletteLook::selection},
        {"keyFill", &PaletteLook::keyFill},   {"keyFrame", &PaletteLook::keyFrame},
        {"keyText", &PaletteLook::keyText},   {"accent", &PaletteLook::accent},
        {"sunken", &PaletteLook::sunken}};
constexpr SizeField<PaletteLook> kSizes[] = {
        {"fieldHeight", &PaletteLook::fieldHeight}, {"listRoom", &PaletteLook::listRoom},
        {"rowHeight", &PaletteLook::rowHeight},     {"rowHeightTwoLine", &PaletteLook::rowHeightTwoLine},
        {"hintsHeight", &PaletteLook::hintsHeight}, {"panelRadius", &PaletteLook::panelRadius}};
constexpr FlagField<PaletteLook> kFlags[] = {{"fullScreen", &PaletteLook::fullScreen},
                                             {"newLook", &PaletteLook::newLook},
                                             {"fieldAtBottom", &PaletteLook::fieldAtBottom}};
constexpr std::pair<const char *, QString PaletteLook::*> kWords[] = {
        {"placeholder", &PaletteLook::placeholder},
        {"emptyTitle", &PaletteLook::emptyTitle},
        {"emptyDescription", &PaletteLook::emptyDescription},
        {"label", &PaletteLook::label},
        {"query", &PaletteLook::query},
        {"closeLabel", &PaletteLook::closeLabel},
        {"hintNavigate", &PaletteLook::hintNavigate},
        {"hintOpen", &PaletteLook::hintOpen},
        {"hintClose", &PaletteLook::hintClose},
        {"hintCommands", &PaletteLook::hintCommands},
        {"scope", &PaletteLook::scope},
        {"group", &PaletteLook::group}};

constexpr float kListMargin = 6;  // the list's margins (BPalette's ListView)
constexpr float kHeadHeight = 28; // a group's head (the new look)

// The keys that move the current row (BPalette's field): by one; Page Up / Page Down by a page.
struct MoveKey {
    std::u16string_view key;
    int by; // 0: a page down, 2: a page up (rowsPerPage)
};
constexpr MoveKey kMoves[] = {{u"down", 1},    {u"up", -1},     {u"ctrl-n", 1},   {u"ctrl-j", 1},
                              {u"ctrl-p", -1}, {u"ctrl-k", -1}, {u"pagedown", 0}, {u"pageup", 2}};

QString qstr(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

// A shortcut's keys joined again ("Ctrl+K"), as screen readers hear them.
QString joinedKeys(const std::vector<QString> &keys)
{
    QStringList list;
    for (const QString &k : keys)
        list << k;
    return list.join(u'+');
}

// A shortcut's keys as BKbd splits its sequence ("Ctrl+Shift+F", "↑+↓").
std::vector<QString> keysOf(const QString &sequence)
{
    std::vector<QString> keys;
    for (const QString &key : sequence.split(u'+', Qt::SkipEmptyParts))
        keys.push_back(key.trimmed());
    return keys;
}

} // namespace

PaletteRow PaletteRow::fromMap(const QVariantMap &row)
{
    PaletteRow r;
    r.title = row.value(u"text"_s).toString();
    r.subtitle = row.value(u"subtitle"_s).toString();
    r.icon = row.value(u"iconName"_s).toString();
    r.emoji = row.value(u"iconEmoji"_s).toString();
    r.keys = keysOf(row.value(u"shortcut"_s).toString());
    for (const QVariant &m : row.value(u"matches"_s).toList())
        r.matches.push_back(m.toInt());
    return r;
}

PaletteLook PaletteLook::fromMap(const QVariantMap &look)
{
    PaletteLook t = withWordsFrom(lookFields(look, kColors, kSizes), look, kWords);
    for (const auto &[key, field] : kFlags)
        t.*field = look.value(QString::fromLatin1(key), t.*field).toBool();
    t.tokens = ThemeTokens::fromMap(look.value(u"theme"_s).toMap());
    t.current = look.value(u"current"_s, 0).toInt();
    t.scopeKeys = keysOf(look.value(u"scopeKeys"_s).toString());
    return t;
}

PaletteView::Part PaletteView::partNamed(const QString &name)
{
    return partByName(name, {{u"field"_s, Part::Field}, {u"clear"_s, Part::Clear}, {u"back"_s, Part::Back}}, Part::Row);
}

PaletteView::PaletteView(at::Context<PaletteView> &cx, ui::PaletteFilter *filter)
    : m_id(cx.entityId()), m_filter(filter)
{
    at::TextInputOptions options;
    options.purpose = at::InputHandler::Purpose::Search; // (every letter as typed: no word predictions)
    options.caretColor = m_look.caret;
    options.selectionColor = m_look.selection;
    m_input = cx.newEntity<at::TextInput>(std::move(options));
    m_changed = cx.subscribe<at::TextInput::Changed>(m_input, [](PaletteView &v, const at::TextInput::Changed &,
                                                                 at::Context<PaletteView> &c) { v.textChanged(c); });
    if (!filter)
        return;
    // (The filter's rows change with the query and the items: drawn again.)
    at::App *app = &cx.app();
    const at::EntityId id = m_id;
    m_rowsChanged = QObject::connect(filter, &ui::PaletteFilter::rowsChanged, filter, [app, id] {
        app->updateEntity<PaletteView>(id, [](PaletteView &v, at::Context<PaletteView> &c) { v.rowsChanged(c); });
    });
    rowsChanged(cx);
}

PaletteView::~PaletteView()
{
    QObject::disconnect(m_rowsChanged);
}

void PaletteView::rowsChanged(at::Context<PaletteView> &cx)
{
    m_rows.clear();
    if (m_filter) {
        const QVariantList rows = m_filter->rows();
        for (int i = 0; i < rows.size(); ++i) {
            m_rows.push_back(PaletteRow::fromMap(rows.at(i).toMap()));
            // (A row's group is its item's: the callers' `group`, read as BPalette reads any field.)
            m_rows.back().group = m_filter->itemString(i, u"group"_s);
        }
    }
    m_scroll.setOffset({});
    cx.notify();
}

void PaletteView::setLook(PaletteLook look, at::Context<PaletteView> &cx)
{
    m_look = std::move(look);
    const QString placeholder = m_look.placeholder;
    m_input.update(cx.app(), [&](at::TextInput &t, at::Context<at::TextInput> &c) {
        t.setColors(m_look.caret, m_look.selection, c);
        t.setPlaceholder(u16View(placeholder), c);
        t.setLabel(u16View(placeholder), c);
    });
    // (The host's query into the field — empty when the popup opens —, never told back.)
    if (m_look.query != qstr(m_input.read(cx.app()).text()) && !m_input.read(cx.app()).markedRange()) {
        m_told = m_look.query;
        setText(m_look.query, cx);
    }
    revealRow(m_look.current, cx);
    cx.notify();
}

// What the field holds now, told when it changed (not while a word is being composed).
void PaletteView::textChanged(at::Context<PaletteView> &cx)
{
    const at::TextInput &input = m_input.read(cx.app());
    cx.notify(); // (the clear button)
    if (input.markedRange())
        return;
    const QString text = qstr(input.text());
    if (text == m_told)
        return;
    m_told = text;
    act(u"query"_s, {{u"text"_s, text}});
}

void PaletteView::setText(const QString &text, at::Context<PaletteView> &cx)
{
    const std::u16string value(u16View(text));
    m_input.update(cx.app(), [&value](at::TextInput &t, at::Context<at::TextInput> &c) {
        t.setText(value, c); // (the caret at its end)
    });
}

// The rows a page moves (Page Up / Page Down): those the list shows, one at least.
int PaletteView::rowsPerPage() const
{
    return std::max(1, int(std::floor((listHeight() - 2 * kListMargin) / std::max(1.0f, m_look.rowHeight))));
}

bool PaletteView::keyDown(const at::Keystroke &k, at::Context<PaletteView> &cx)
{
    if (m_input.read(cx.app()).markedRange())
        return false; // (the input method's keys)
    const std::u16string name = k.toString();
    const int count = int(m_rows.size());
    if (name == u"enter") {
        if (count > 0)
            act(u"activate"_s, {{u"row"_s, std::clamp(m_look.current, 0, count - 1)}});
        return true;
    }
    const auto move =
            std::find_if(std::begin(kMoves), std::end(kMoves), [&](const MoveKey &m) { return m.key == name; });
    if (move == std::end(kMoves))
        return false;
    if (count > 0) {
        // (One row wraps around; a page stops at the ends, as BPalette's move() wraps them too.)
        const int by = move->by == 0 ? rowsPerPage() : move->by == 2 ? -rowsPerPage() : move->by;
        act(u"current"_s, {{u"row"_s, ((m_look.current + by) % count + count) % count}});
    }
    return true;
}

void PaletteView::act(const QString &action, const QVariantMap &args) const
{
    if (onAction)
        onAction(action, args);
}

void PaletteView::tellHeight(float height)
{
    if (std::abs(height - m_toldHeight) < 0.5f)
        return;
    m_toldHeight = height;
    if (onContentHeight)
        onContentHeight(height);
}

// A row's height: one line (BListItem's), two with its subtitle under the title (full screen, the
// new look).
float PaletteView::rowHeight(const PaletteRow &row) const
{
    const bool twoLines = !row.subtitle.isEmpty() && (m_look.fullScreen || m_look.newLook);
    return twoLines ? m_look.rowHeightTwoLine : m_look.rowHeight;
}

// A row's group: its own, else the callers' for their rows (the look's `group`).
const QString &PaletteView::groupOf(const PaletteRow &row) const
{
    return row.group.isEmpty() ? m_look.group : row.group;
}

// The new look's head before row `index`: the first of a group.
bool PaletteView::startsGroup(std::size_t index) const
{
    const QString &group = groupOf(m_rows[index]);
    return m_look.newLook && !group.isEmpty() && (index == 0 || groupOf(m_rows[index - 1]) != group);
}

// The rows under the head before row `from`: it and those after it in its group, up to the next head.
int PaletteView::groupSize(std::size_t from) const
{
    std::size_t end = from + 1;
    while (end < m_rows.size() && !startsGroup(end))
        ++end;
    return int(end - from);
}

// What a row takes of the list: its height, and its group's head before a group's first row (the
// new look).
float PaletteView::rowRoom(std::size_t index) const
{
    return rowHeight(m_rows[index]) + (startsGroup(index) ? kHeadHeight : 0);
}

float PaletteView::listHeight() const
{
    if (m_rows.empty())
        return 0;
    float all = 2 * kListMargin;
    for (std::size_t i = 0; i < m_rows.size(); ++i)
        all += rowRoom(i);
    if (m_look.fullScreen || all <= m_look.listRoom)
        return std::min(all, 420.0f);
    float h = 2 * kListMargin;
    for (std::size_t i = 0; i < m_rows.size(); ++i) {
        const float next = rowRoom(i);
        if (i > 0 && h + next > m_look.listRoom)
            break;
        h += next;
    }
    return h;
}

void PaletteView::revealRow(int row, at::Context<PaletteView> &cx)
{
    if (row < 0 || row >= int(m_rows.size()))
        return;
    float top = kListMargin;
    for (int i = 0; i < row; ++i)
        top += rowRoom(std::size_t(i));
    m_scroll.scrollToReveal(
            at::Rect{{0, top - kListMargin}, {1, rowHeight(m_rows[std::size_t(row)]) + 2 * kListMargin}});
    cx.notify();
}

// An icon button of the search row (BIconButton's: the back button, the field's clear button).
at::AnyElement PaletteView::iconButton(const QString &icon, const QString &name, Part part, const char16_t *action)
{
    const at::EntityId id = m_id;
    const QString what = QString::fromUtf16(action);
    // (The back button BIconButton's square; the clear button BTextField's, 24 wide.)
    const float side = m_look.tokens.touch   ? m_look.tokens.touchTarget
                       : part == Part::Clear ? 24
                                             : m_look.tokens.controlHeight;
    return at::div()
            .relative()
            .size(side)
            .flexRow()
            .itemsCenter()
            .justifyCenter()
            .rounded(m_look.tokens.radiusMd)
            .cursorPointer()
            .hover([c = m_look.hover](at::Style &s) { s.background = at::Background::solid(c); })
            .active([c = m_look.pressed](at::Style &s) { s.background = at::Background::solid(c); })
            .role(at::Role::Button)
            .ariaLabel(u16View(name))
            .child(editor::atr::iconElement(icon, m_look.tokens.iconSize, m_look.muted))
            .child(m_parts.tracker(0, part, false))
            .onClick([id, what](const at::ClickEvent &, at::Window &, at::App &a) {
                a.updateEntity<PaletteView>(id, [&what](PaletteView &v, at::Context<PaletteView> &c) {
                    if (what == u"clear")
                        v.setText(QString(), c);
                    else
                        v.act(what, {});
                });
            });
}

// The search row: the search icon (full screen a back button), the field, its clear button while
// it holds text.
at::AnyElement PaletteView::searchRow(at::Window &window, at::Context<PaletteView> &cx)
{
    const at::TextInput &input = m_input.read(cx.app());
    if (!input.focusHandle().isFocused(window))
        input.focusHandle().focus(window);
    const at::EntityId id = m_id;
    const ThemeTokens &t = m_look.tokens;
    const QString clear = QCoreApplication::translate("BTextField", "Clear");
    at::AnyElement start = m_look.fullScreen
                                   ? iconButton(u"arrow-left"_s, m_look.closeLabel, Part::Back, u"close")
                                   : at::AnyElement(editor::atr::iconElement(u"search"_s, t.iconSizeLg, m_look.faint));
    at::Div row = at::div()
                          .wFull()
                          .flexRow()
                          .itemsCenter()
                          .gap(t.space1)
                          .pl(m_look.fullScreen ? t.space1 : t.space3)
                          .pr(t.space2)
                          .h(m_look.fieldHeight)
                          .captureKeyDown([id](const at::KeyDownEvent &e, at::Window &w, at::App &a) {
                              bool handled = false;
                              a.updateEntity<PaletteView>(id, [&](PaletteView &v, at::Context<PaletteView> &c) {
                                  handled = v.keyDown(e.keystroke, c);
                              });
                              if (handled)
                                  w.stopPropagation();
                          })
                          .child(std::move(start))
                          .child(at::div().flex1().minW0().relative().pl(10).textSize(t.textMd).child(m_input).child(
                                  m_parts.tracker(0, Part::Field, true)));
    if (!input.text().empty())
        std::move(row).child(iconButton(u"x"_s, clear, Part::Clear, u"clear"));
    if (m_look.newLook && !m_look.scope.isEmpty() && !t.touch)
        std::move(row).child(at::div()
                                     .flexRow()
                                     .itemsCenter()
                                     .gap(t.space2)
                                     .textSize(t.textSm)
                                     .textColor(m_look.muted)
                                     .ariaHidden()
                                     .child(at::text(u16View(m_look.scope)))
                                     .child(keyCaps(m_look.scopeKeys, {m_look.keyFill, m_look.keyFrame, m_look.keyText,
                                                                       16, t.textXs - 1, 4})));
    return row;
}

// A row's words: its title with the matched characters marked (bold, the link's colour), its
// subtitle after it (floating) or under it (full screen, the new look).
at::AnyElement PaletteView::rowWords(const PaletteRow &row, bool current) const
{
    const ThemeTokens &t = m_look.tokens;
    QVariantList matches;
    for (const int m : row.matches)
        matches.append(m);
    at::Div title = at::div()
                            .minW0()
                            .textSize(t.textBase)
                            .textColor(m_look.text)
                            .when(current, [](at::Div &&d) { return std::move(d).fontSemibold(); })
                            .lineClamp(1)
                            .child(matchedText(row.title, matches, m_look.mark, 1));
    if (row.subtitle.isEmpty())
        return at::div().flex1().minW0().flexRow().child(std::move(title));
    at::Div subtitle = at::div()
                               .minW0()
                               .textSize(t.textSm)
                               .textColor(m_look.muted)
                               .lineClamp(1)
                               .child(at::text(u16View(row.subtitle)));
    const bool below = m_look.fullScreen || m_look.newLook;
    return at::div()
            .flex1()
            .minW0()
            .when(below, [](at::Div &&d) { return std::move(d).flexCol().gap(1); })
            .when(!below, [&](at::Div &&d) { return std::move(d).flexRow().itemsBaseline().gap(t.space2); })
            .child(std::move(title).flexShrink(0))
            .child(std::move(subtitle).flexShrink(1));
}

// A row's icon or emoji: the current row's in the text's colour (the new look's in the accent).
at::AnyElement PaletteView::rowIcon(const PaletteRow &row, bool current) const
{
    const ThemeTokens &t = m_look.tokens;
    if (row.emoji.isEmpty()) {
        const at::Color color = !current ? m_look.muted : m_look.newLook ? m_look.accent : m_look.text;
        return editor::atr::iconElement(row.icon, t.iconSize, color);
    }
    return at::div()
            .size(t.iconSize)
            .flexRow()
            .itemsCenter()
            .justifyCenter()
            .textSize(std::round(t.iconSize * 0.85f))
            .ariaHidden()
            .child(at::text(u16View(row.emoji)));
}

// A row's caps: its shortcut's keys; the new look's current row without one its Enter (a keyboard's
// key: none on a touch screen).
std::vector<QString> PaletteView::rowKeys(const PaletteRow &row, bool current) const
{
    if (row.keys.empty() && current && m_look.newLook && !m_look.tokens.touch)
        return {u"Enter"_s};
    return row.keys;
}

// The pointer over row `index` makes it current, a click activates it.
at::Div PaletteView::pointerOn(at::Div &&row, int index) const
{
    const at::EntityId id = m_id;
    return std::move(row)
            .cursorPointer()
            .onHover([id, index](bool on, at::Window &, at::App &a) {
                if (on)
                    a.updateEntity<PaletteView>(id, [index](PaletteView &v, at::Context<PaletteView> &) {
                        if (v.m_look.current != index)
                            v.act(u"current"_s, {{u"row"_s, index}});
                    });
            })
            .onClick([id, index](const at::ClickEvent &, at::Window &, at::App &a) {
                a.updateEntity<PaletteView>(id, [index](PaletteView &v, at::Context<PaletteView> &) {
                    v.act(u"activate"_s, {{u"row"_s, index}});
                });
            });
}

// A row (BListItem's: its icon or emoji, its words, its caps): the current one raised, the others
// hovered; pressed; for a screen reader a list item named by its words, its shortcut its description.
at::AnyElement PaletteView::rowElement(int index, const PaletteRow &row)
{
    const ThemeTokens &t = m_look.tokens;
    const bool current = index == m_look.current;
    const KeyCapLook caps{m_look.keyFill, m_look.keyFrame, m_look.keyText, 16, t.textXs - 1, 4};
    const std::vector<QString> keys = rowKeys(row, current);
    const QString name = row.subtitle.isEmpty() ? row.title : row.title + u", "_s + row.subtitle;
    const float side = t.touch ? 14 : 10;
    at::Div frame =
            at::div()
                    .relative()
                    .wFull()
                    .h(rowHeight(row))
                    .flexShrink(0)
                    .flexRow()
                    .itemsCenter()
                    .gap(side)
                    .pl(side)
                    .pr(side - 2)
                    .rounded(t.radiusMd)
                    .when(current, [this](at::Div &&d) { return std::move(d).bg(m_look.selected); })
                    .when(!current,
                          [this](at::Div &&d) {
                              return std::move(d).hover(
                                      [c = m_look.hover](at::Style &s) { s.background = at::Background::solid(c); });
                          })
                    .active([c = m_look.pressed](at::Style &s) { s.background = at::Background::solid(c); })
                    .role(at::Role::ListItem)
                    .ariaLabel(u16View(name))
                    .when(!row.keys.empty(),
                          [&](at::Div &&d) { return std::move(d).ariaDescription(u16View(joinedKeys(row.keys))); })
                    .selected(current);
    return pointerOn(std::move(frame), index)
            .child(rowIcon(row, current))
            .child(rowWords(row, current))
            .when(!keys.empty(), [&](at::Div &&d) { return std::move(d).child(keyCaps(keys, caps).ml(8)); })
            .child(m_parts.tracker(index, Part::Row, false));
}

// A group's head (the new look): its name and its count, in meta.
at::AnyElement PaletteView::groupHead(const QString &group, int count) const
{
    const ThemeTokens &t = m_look.tokens;
    return at::div()
            .flexRow()
            .itemsCenter()
            .gap(t.space2)
            .h(kHeadHeight)
            .flexShrink(0)
            .px(12)
            .textSize(t.textSm)
            .textColor(m_look.muted)
            .role(at::Role::Heading)
            .ariaLevel(2)
            .ariaLabel(u16View(group))
            .ariaDescription(u16View(QString::number(count)))
            .child(at::text(u16View(group)))
            .child(at::div().textColor(m_look.faint).ariaHidden().child(at::text(u16View(QString::number(count)))));
}

// The results: the rows in a list of their own scroll, its margins round them; the new look's
// groups under their heads.
at::AnyElement PaletteView::results()
{
    at::Div list =
            at::div().wFull().flexShrink(0).flexCol().p(kListMargin); // (as tall as its rows: the scroll's content)
    for (int i = 0; i < int(m_rows.size()); ++i) {
        const PaletteRow &row = m_rows[std::size_t(i)];
        if (startsGroup(std::size_t(i)))
            std::move(list).child(groupHead(groupOf(row), groupSize(std::size_t(i))));
        std::move(list).child(rowElement(i, row));
    }
    return at::div()
            .id(u"palette-results")
            .wFull()
            .when(m_look.fullScreen, [](at::Div &&d) { return std::move(d).flex1(); })
            .when(!m_look.fullScreen, [this](at::Div &&d) { return std::move(d).h(listHeight()); })
            .flexCol()
            .overflowYScroll()
            .trackScroll(m_scroll)
            .role(at::Role::List)
            .ariaLabel(u16View(m_look.label))
            .child(std::move(list));
}

// Nothing matched: BEmptyState's compact one — the search icon, its title and its line.
at::AnyElement PaletteView::empty() const
{
    const ThemeTokens &t = m_look.tokens;
    return at::div()
            .wFull()
            .flexCol()
            .itemsCenter()
            .gap(t.space2)
            .py(t.space5)
            .px(t.space6)
            .when(m_look.fullScreen, [](at::Div &&d) { return std::move(d).flex1(); })
            .role(at::Role::Text)
            .ariaLabel(u16View(m_look.emptyTitle))
            .ariaDescription(u16View(m_look.emptyDescription))
            .child(at::div().size(40).flexRow().itemsCenter().justifyCenter().ariaHidden().child(
                    editor::atr::iconElement(u"search"_s, 24, m_look.faint)))
            .child(at::div()
                           .textSize(t.textMd)
                           .fontSemibold()
                           .textColor(m_look.text)
                           .textCenter()
                           .ariaHidden()
                           .child(at::text(u16View(m_look.emptyTitle))))
            .when(!m_look.emptyDescription.isEmpty(), [&](at::Div &&d) {
                return std::move(d).child(at::div()
                                                  .maxW(380)
                                                  .textSize(t.textSm)
                                                  .textColor(m_look.muted)
                                                  .textCenter()
                                                  .ariaHidden()
                                                  .child(at::text(u16View(m_look.emptyDescription))));
            });
}

// The new look's hints' layer: the sunken one, behind them inside the floating panel's 1-px frame
// (BPalette's) and its rounded corners.
at::AnyElement PaletteView::sunkenLayer() const
{
    const float frame = m_look.fullScreen ? 0 : 1;
    return at::div()
            .absolute()
            .left(frame)
            .right(frame)
            .top(0)
            .bottom(frame)
            .roundedB(std::max(0.0f, m_look.panelRadius - frame))
            .bg(m_look.sunken);
}

// The keys' hints on the panel's surface under a hairline (not on touch screens): ↑ ↓ navigate,
// Enter open, Esc close — the new look's on the sunken layer (no hairline: it parts by shade, inside
// the panel's frame and corners), "> only commands" at their end.
at::AnyElement PaletteView::hints() const
{
    const ThemeTokens &t = m_look.tokens;
    const KeyCapLook caps{m_look.keyFill, m_look.keyFrame, m_look.keyText, 16, t.textXs - 1, 4};
    const auto hint = [&](std::vector<QString> keys, const QString &words) {
        return at::div()
                .flexRow()
                .itemsCenter()
                .gap(5)
                .child(keyCaps(keys, caps))
                .child(at::div().textSize(t.textXs).textColor(m_look.muted).child(at::text(u16View(words))));
    };
    at::Div row =
            at::div()
                    .wFull()
                    .h(m_look.hintsHeight)
                    .flexRow()
                    .itemsCenter()
                    .gap(t.space4)
                    .px(t.space4)
                    .when(!m_look.newLook,
                          [&](at::Div &&d) { return std::move(d).borderT(1).borderColor(m_look.border); })
                    .when(m_look.newLook, [&](at::Div &&d) { return std::move(d).relative().child(sunkenLayer()); })
                    .ariaHidden()
                    .child(hint({u"↑"_s, u"↓"_s}, m_look.hintNavigate))
                    .child(hint({u"Enter"_s}, m_look.hintOpen))
                    .child(hint({u"Esc"_s}, m_look.hintClose));
    if (m_look.newLook && !m_look.hintCommands.isEmpty())
        std::move(row).child(at::div().flex1()).child(hint({u">"_s}, m_look.hintCommands));
    return row;
}

at::AnyElement PaletteView::render(at::Window &window, at::Context<PaletteView> &cx)
{
    m_parts.clear();
    PaletteView *self = this;
    at::AnyElement field = searchRow(window, cx);
    at::AnyElement body = m_rows.empty() ? empty() : results();
    const bool showHints = !m_look.tokens.touch;
    at::Div root = at::div()
                           .wFull()
                           .relative()
                           .flexCol()
                           .when(m_look.fullScreen, [](at::Div &&d) { return std::move(d).sizeFull(); })
                           .textColor(m_look.text);
    if (m_look.fieldAtBottom && m_look.fullScreen)
        std::move(root).child(std::move(body)).child(at::div().wFull().h(1).bg(m_look.border)).child(std::move(field));
    else
        std::move(root).child(std::move(field)).child(at::div().wFull().h(1).bg(m_look.border)).child(std::move(body));
    if (showHints)
        std::move(root).child(hints());
    return inUiFont(std::move(root).child(at::canvas({})
                                                  .onPrepaint([self](at::Rect b, at::Window &, at::App &) {
                                                      self->tellHeight(b.height());
                                                  })
                                                  .absolute()
                                                  .inset(0)),
                    m_look.tokens);
}

} // namespace brulion::views::atr
