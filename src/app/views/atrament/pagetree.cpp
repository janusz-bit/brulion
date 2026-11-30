#include "pagetree.h"

#include "lookmap.h"

#include "pageicons.h"
#include "renderedspans.h" // (u16View)

#include <QCoreApplication>

#include <algorithm>
#include <cmath>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using editor::atr::u16View;
using namespace Qt::StringLiterals;

namespace {

// ShellSidebar's words (its translations; not lupdate's: no context of its own).
QString sidebarWords(const char *text)
{
    return QCoreApplication::translate("ShellSidebar", text);
}

constexpr ColorField<PageTreeLook> kColors[] = {
        {"background", &PageTreeLook::background}, {"text", &PageTreeLook::text},
        {"muted", &PageTreeLook::muted},           {"faint", &PageTreeLook::faint},
        {"accent", &PageTreeLook::accent},         {"guide", &PageTreeLook::guide},
        {"hover", &PageTreeLook::hover},           {"pressed", &PageTreeLook::pressed},
        {"selected", &PageTreeLook::selected}};
constexpr SizeField<PageTreeLook> kSizes[] = {{"rowHeight", &PageTreeLook::rowHeight},
                                              {"rowHeightTwoLine", &PageTreeLook::rowHeightTwoLine},
                                              {"inset", &PageTreeLook::inset},
                                              {"endPadding", &PageTreeLook::endPadding},
                                              {"step", &PageTreeLook::step},
                                              {"deepStep", &PageTreeLook::deepStep},
                                              {"gap", &PageTreeLook::gap},
                                              {"sideMargin", &PageTreeLook::sideMargin},
                                              {"iconSize", &PageTreeLook::iconSize},
                                              {"textSize", &PageTreeLook::textSize},
                                              {"smallSize", &PageTreeLook::smallSize},
                                              {"radius", &PageTreeLook::radius}};

constexpr QStringField<PageTreeLook> kTexts[] = {{"current", &PageTreeLook::current}};

} // namespace

PageTreeLook PageTreeLook::fromMap(const QVariantMap &map)
{
    return lookFrom(map, kColors, kSizes, kTexts);
}

float PageTreeLook::indent(int depth) const
{
    return float(std::min(depth, 4)) * step + float(std::max(depth - 4, 0)) * deepStep;
}

PageTreeView::Part PageTreeView::partNamed(const QString &name)
{
    return partByName(name, {{u"icon"_s, Part::Icon}, {u"title"_s, Part::Title}, {u"subtitle"_s, Part::Subtitle}},
                      Part::Row);
}

PageTreeView::PageTreeView(at::Context<PageTreeView> &cx, QAbstractItemModel *model)
    : m_cursor(cx, &PageTreeView::m_cursor, model, m_look.rowHeight), m_roles(rolesByName(model))
{ }

PageTreeView::~PageTreeView() = default;

void PageTreeView::setLook(PageTreeLook look, at::Context<PageTreeView> &cx)
{
    m_cursor.rows.restyle(m_look, std::move(look), cx);
}

PageTreeView::RowData PageTreeView::rowData(int row) const
{
    RowData d;
    const QModelIndex i =
            m_cursor.model ? m_cursor.model->index(row, 0) : QModelIndex(); // (out of the rows: invalid, nothing)
    const auto value = [this, &i](const char *role) { return i.data(roleOf(role)); };
    d.path = value("path").toString();
    d.title = value("title").toString();
    d.fileIcon = value("fileIcon").toString();
    d.special = value("special").toString();
    d.journalDate = value("journalDate").toString();
    d.isDir = value("isDir").toBool();
    d.expanded = value("expanded").toBool();
    d.hasChildren = value("hasChildren").toBool();
    d.depth = value("depth").toInt();
    const QVariantMap icon = value("pageIcon").toMap();
    d.iconKind = icon.value(u"kind"_s).toString();
    d.iconName = icon.value(u"name"_s).toString();
    return d;
}

QString PageTreeView::titleOf(const RowData &d) const
{
    if (!d.journalDate.isEmpty())
        return formatDate ? formatDate(d.journalDate) : d.journalDate;
    // The notebook's own folders under their default names (as Logseq names them) in the
    // interface's language; a name the person chose stays.
    if (d.special == u"journals" && d.title == u"journals")
        return sidebarWords("Journal");
    if (d.isDir && d.depth == 0 && d.title == u"templates")
        return sidebarWords("Templates");
    return d.title;
}

QString PageTreeView::iconOf(const RowData &d)
{
    if (d.special == u"journals")
        return d.fileIcon;
    if (d.isDir && d.hasChildren)
        return d.expanded ? u"chevron-down"_s : u"chevron-right"_s;
    if (d.iconKind == u"emoji")
        return {};
    return d.iconKind == u"app" ? d.iconName : d.fileIcon;
}

at::AnyElement PageTreeView::render(at::Window &, at::Context<PageTreeView> &cx)
{
    m_parts.clear();
    if (!m_focus)
        m_focus = cx.newFocusHandle();
    // The current page made the current row and shown, once its row is there (a folder opened
    // above it inserts it after the look told it).
    if (const int row = m_look.current != m_revealed ? currentPageRow() : -1; row >= 0) {
        m_revealed = m_look.current;
        m_cursor.reveal(row);
    }
    PageTreeView *self = this;
    at::MeasuredList list = at::list(u"pagetree", m_cursor.rows.heights(),
                                     [self](std::size_t row, at::Window &, at::App &) -> at::AnyElement {
                                         return self->renderRow(row);
                                     })
                                    .trackScroll(m_cursor.rows.list())
                                    .ariaLabel(u16View(sidebarWords("Pages")))
                                    .flex1();
    return listRoot(u"pagetree", m_look, m_focus, cx).child(std::move(list));
}

int PageTreeView::currentPageRow() const
{
    const int row = rowWhere(m_cursor.model, roleOf("path"), m_look.current);
    return row >= 0 && !rowData(row).isDir ? row : -1;
}

// A row (ShellSidebar's BListItem): the indent, the guides, the icon, the title (an empty open
// folder's line under it); the current page selected.
at::AnyElement PageTreeView::renderRow(std::size_t row)
{
    const RowData d = rowData(int(row));
    const int r = int(row);
    const bool selected = !d.isDir && d.path == m_look.current;
    const QString title = titleOf(d);
    const QString subtitle = d.isDir && d.expanded && !d.hasChildren ? sidebarWords("Empty folder") : QString();
    return rowActions(rowLine(row, d, selected, subtitle.isEmpty() ? title : title + u", "_s + subtitle), d)
            .when(!selected, [this, &d](at::Div &&e) { return withGuides(std::move(e), d.depth); })
            .child(icon(r, d))
            .child(at::div()
                           .flex1()
                           .minW(0)
                           .flexCol()
                           .child(oneLine(r, Part::Title, title)
                                          .when(selected, [](at::Div &&e) { return std::move(e).fontSemibold(); }))
                           .when(!subtitle.isEmpty(),
                                 [&](at::Div &&e) {
                                     return std::move(e).child(oneLine(r, Part::Subtitle, subtitle)
                                                                       .textSize(m_look.smallSize)
                                                                       .textColor(m_look.muted));
                                 }))
            .child(tracker(r, Part::Row));
}

// The row's box: BListItem's height (two lines when it says more), padding and states; a list
// item for screen readers named by what it says, a folder expanded or not.
at::Div PageTreeView::rowLine(std::size_t row, const RowData &d, bool selected, const QString &name) const
{
    const bool twoLines = d.isDir && d.expanded && !d.hasChildren;
    return at::div()
            .id(at::ElementId::number(row))
            .relative()
            .flexRow()
            .itemsCenter()
            .gap(m_look.gap)
            .h(twoLines ? m_look.rowHeightTwoLine : m_look.rowHeight)
            .mx(m_look.sideMargin)
            .pl(m_look.inset + m_look.indent(d.depth))
            .pr(m_look.endPadding)
            .rounded(m_look.radius)
            .bg(selected ? m_look.selected : at::transparent())
            .hover([look = m_look.hover, selected](at::Style &s) {
                if (!selected)
                    s.background = at::Background::solid(look);
            })
            .active([look = m_look.pressed](at::Style &s) { s.background = at::Background::solid(look); })
            .textSize(m_look.textSize)
            .cursorPointer()
            .role(at::Role::ListItem)
            .ariaLabel(u16View(name))
            .selected(selected)
            .when(d.isDir, [&d](at::Div &&e) {
                return std::move(e)
                        .expanded(d.expanded)
                        .ariaDescription(u16View(sidebarWords(d.expanded ? "expanded folder" : "collapsed folder")));
            });
}

// A line of the row's words, cut with "…" at the row's end.
at::Div PageTreeView::oneLine(int row, Part part, const QString &text)
{
    return at::div()
            .relative()
            .flexCol()
            .lineClamp(1)
            .whitespaceNowrap()
            .child(at::text(u16View(text)))
            .child(tracker(row, part));
}

// A 1-px line under each ancestor's icon, over the row's height (rows touch: the lines run on).
at::Div PageTreeView::withGuides(at::Div &&line, int depth) const
{
    for (int level = 0; level < depth; ++level) {
        const float x = std::round(m_look.inset + m_look.indent(level) + m_look.iconSize / 2);
        std::move(line).child(at::div().absolute().left(x).top(0).bottom(0).w(1).bg(m_look.guide));
    }
    return std::move(line);
}

// The row's icon (BListItem's): a folder's chevron, the journals folder's calendar in the accent,
// the page's own icon, or its emoji in the text's colour.
at::AnyElement PageTreeView::icon(int row, const RowData &d)
{
    const QString name = iconOf(d);
    at::Div box = at::div()
                          .relative()
                          .w(m_look.iconSize)
                          .h(m_look.iconSize)
                          .flexShrink0()
                          .flexCol()
                          .itemsCenter()
                          .justifyCenter();
    if (name.isEmpty())
        std::move(box)
                .textSize(std::round(m_look.iconSize * 0.85f))
                .textColor(m_look.text)
                .child(at::text(u16View(d.iconName)));
    else
        std::move(box).child(editor::atr::iconElement(name, m_look.iconSize,
                                                      d.special == u"journals" ? m_look.accent : m_look.faint));
    return std::move(box).child(tracker(row, Part::Icon));
}

// What a row does: a click opens a page (Ctrl: a new tab) or folds a folder, a middle click opens a
// page in a new tab.
at::Div PageTreeView::rowActions(at::Div &&line, const RowData &d) const
{
    const PageTreeView *self = this;
    const QString path = d.path;
    if (d.isDir)
        return std::move(line).onClick([self, path](const at::ClickEvent &, at::Window &, at::App &) {
            self->act(u"toggle"_s, {{u"path"_s, path}});
        });
    return std::move(line)
            .onClick([self, path](const at::ClickEvent &click, at::Window &, at::App &) {
                self->act(u"open"_s, {{u"path"_s, path}, {u"newTab"_s, click.up.modifiers.control}});
            })
            .onMouseUp(at::MouseButton::Middle, [self, path](const at::MouseUpEvent &, at::Window &, at::App &) {
                self->act(u"open"_s, {{u"path"_s, path}, {u"newTab"_s, true}});
            });
}

// ↓ / ↑ move the current row (the ends stay); Enter, →, ← and Delete act on it.
bool PageTreeView::keyDown(const at::KeyDownEvent &e, at::Context<PageTreeView> &cx)
{
    const at::Keystroke &k = e.keystroke;
    if (k.modifiers.any())
        return false;
    if (k.key == u"down" || k.key == u"up") {
        if (const std::optional<int> row = m_cursor.stepped(k.key == u"down" ? 1 : -1); row && *row >= 0)
            revealRow(*row, cx);
        return true;
    }
    return keyOnCurrent(k.key);
}

// What a key does on a row: Enter opens a page or folds a folder, → opens a closed folder, ← closes
// an open one, Delete asks to delete it; empty: nothing.
QString PageTreeView::keyAction(std::u16string_view key, const RowData &d)
{
    if (key == u"delete")
        return u"delete"_s;
    if (key == u"enter")
        return d.isDir ? u"toggle"_s : u"open"_s;
    const bool fold = d.isDir && ((key == u"right" && !d.expanded) || (key == u"left" && d.expanded));
    return fold ? u"toggle"_s : QString();
}

bool PageTreeView::keyOnCurrent(std::u16string_view key) const
{
    const int current = m_cursor.current;
    const RowData d = rowData(current);
    const QString action = current >= 0 ? keyAction(key, d) : QString();
    if (action.isEmpty())
        return false;
    QVariantMap args{{u"path"_s, d.path}};
    if (action == u"open")
        args.insert(u"newTab"_s, false);
    act(action, args);
    return true;
}

void PageTreeView::act(const QString &action, const QVariantMap &args) const
{
    if (onAction)
        onAction(action, args);
}

void PageTreeView::revealRow(int row, at::Context<PageTreeView> &cx)
{
    m_cursor.reveal(row);
    cx.notify();
}

} // namespace brulion::views::atr
