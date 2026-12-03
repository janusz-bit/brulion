#include "pagesview.h"

#include "lookmap.h"
#include "matchspans.h"

#include "pageicons.h"
#include "pagelistmodel.h" // (its roles)

#include <QCoreApplication>

#include <algorithm>
#include <cmath>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using content::PageListModel;
using editor::atr::u16View;
using namespace Qt::StringLiterals;

namespace {

// AllPagesView's words (its translations; not lupdate's: no context of its own).
QString viewWords(const char *text, int n = -1)
{
    return QCoreApplication::translate("AllPagesView", text, nullptr, n);
}

constexpr ColorField<PagesLook> kColors[] = {
        {"background", &PagesLook::background}, {"text", &PagesLook::text},         {"muted", &PagesLook::muted},
        {"faint", &PagesLook::faint},           {"match", &PagesLook::match},       {"tag", &PagesLook::tag},
        {"hover", &PagesLook::hover},           {"selected", &PagesLook::selected}, {"pressed", &PagesLook::pressed},
        {"divider", &PagesLook::divider}};
constexpr SizeField<PagesLook> kSizes[] = {{"textSize", &PagesLook::textSize},
                                           {"largeSize", &PagesLook::largeSize},
                                           {"smallSize", &PagesLook::smallSize},
                                           {"rowHeight", &PagesLook::rowHeight},
                                           {"rowHeightTwoLine", &PagesLook::rowHeightTwoLine},
                                           {"sideMargin", &PagesLook::sideMargin},
                                           {"bottomMargin", &PagesLook::bottomMargin},
                                           {"radius", &PagesLook::radius},
                                           {"metaSize", &PagesLook::metaSize}};
constexpr FlagField<PagesLook> kFlags[] = {{"wide", &PagesLook::wide}, {"newLook", &PagesLook::newLook}};
constexpr TextField<PagesLook> kTexts[] = {{"metaFamily", &PagesLook::metaFamily}};

// The wide layout's fixed columns (AllPagesView's `columns`): the folder 18 % of the row, the change
// 150 px, the backlinks 64, the tags 22 %; the title has the rest.
struct Columns {
    float folder, modified, backlinks, tags;
    static Columns of(float rowWidth)
    {
        return {std::round(rowWidth * 0.18f), 150, 64, std::round(rowWidth * 0.22f)};
    }
};

// A page's backlinks as its column shows them ("–" for none).
QString backlinksText(const PagesView::RowData &d)
{
    return d.backlinks > 0 ? QString::number(d.backlinks) : u"–"_s;
}

} // namespace

QString shownFolder(const QString &folder, const QVariantMap &names)
{
    const qsizetype slash = folder.indexOf(u'/');
    const QString first = slash < 0 ? folder : folder.left(slash);
    const auto it = names.constFind(first);
    if (first.isEmpty() || it == names.cend())
        return folder;
    return it->toString() + (slash < 0 ? QString() : folder.mid(slash));
}

QVariantMap systemFolderNames(const QString &journalsFolder)
{
    // (The words of AllPagesAtramentList, where they were first written.)
    QVariantMap names{{u"templates"_s, QCoreApplication::translate("AllPagesAtramentList", "Templates")}};
    if (journalsFolder.isEmpty() || journalsFolder == u"journals")
        names.insert(u"journals"_s, QCoreApplication::translate("AllPagesAtramentList", "Journal"));
    return names;
}

PagesLook PagesLook::fromMap(const QVariantMap &map)
{
    PagesLook look = lookFrom(map, kColors, kSizes, kFlags, kTexts);
    look.folders = map.value(u"folders"_s).toList();
    look.journalsFolder = map.value(u"journalsFolder"_s).toString();
    look.folderNames = map.value(u"systemFolders"_s).toBool() ? systemFolderNames(look.journalsFolder)
                                                             : map.value(u"folderNames"_s).toMap();
    return look;
}

PagesView::Part PagesView::partNamed(const QString &name)
{
    return partByName(name,
                      {{u"title"_s, Part::Title},
                       {u"folder"_s, Part::Folder},
                       {u"modified"_s, Part::Modified},
                       {u"backlinks"_s, Part::Backlinks},
                       {u"tags"_s, Part::Tags}},
                      Part::Row);
}

PagesView::PagesView(at::Context<PagesView> &cx, QAbstractItemModel *model)
    : m_cursor(model, m_look.rowHeight)
{
    m_cursor.follow(cx, &PagesView::m_cursor);
}

PagesView::~PagesView() = default;

void PagesView::setLook(PagesLook look, at::Context<PagesView> &cx)
{
    m_cursor.rows.restyle(m_look, std::move(look), cx);
}

PagesView::RowData PagesView::rowData(int row) const
{
    RowData d;
    const QModelIndex i = m_cursor.model ? m_cursor.model->index(row, 0) : QModelIndex(); // (out of the rows: invalid, nothing)
    d.path = i.data(PageListModel::PathRole).toString();
    d.title = i.data(PageListModel::TitleRole).toString();
    d.folder = i.data(PageListModel::FolderRole).toString();
    d.modified = i.data(PageListModel::ModifiedLabelRole).toString();
    d.journalDate = i.data(PageListModel::JournalDateRole).toString();
    d.tags = i.data(PageListModel::TagsRole).toStringList();
    d.titleMatches = i.data(PageListModel::TitleMatchesRole).toList();
    d.backlinks = i.data(PageListModel::BacklinksRole).toInt();
    return d;
}

QString PagesView::tagsText(const QStringList &tags)
{
    return tags.isEmpty() ? QString() : u"#"_s + tags.join(u" #"_s);
}

QString PagesView::detailsText(const RowData &d, const QVariantMap &folderNames, bool withChange)
{
    QStringList parts{shownFolder(d.folder, folderNames), withChange ? d.modified : QString(),
                      d.backlinks > 0 ? viewWords("%n link(s)", d.backlinks) : QString(), tagsText(d.tags)};
    parts.removeAll(QString());
    return parts.join(u" · "_s);
}

at::AnyElement PagesView::render(at::Window &window, at::Context<PagesView> &cx)
{
    m_parts.clear();
    if (!m_focus)
        m_focus = cx.newFocusHandle();
    // (Nothing in the window has the keys — the filter's ↓ gave the item Qt's focus —: the list has.)
    if (window.focusedId() == 0)
        m_focus.focus(window);
    m_width = window.viewportSize().width;
    PagesView *self = this;
    const at::EntityId id = cx.entityId();
    const std::u16string family = m_look.uiFamily;
    at::MeasuredList list = at::list(u"pages", m_cursor.rows.heights(),
                                     [self](std::size_t row, at::Window &, at::App &) -> at::AnyElement {
                                         return self->renderRow(row);
                                     })
                                    .trackScroll(m_cursor.rows.list())
                                    .ariaLabel(u16View(viewWords("Pages")))
                                    .flex1();
    // (The ListView's bottomMargin: the last page scrolls clear of a phone's floating bottom bar.)
    const float bottom = m_look.bottomMargin;
    list = std::move(list).footer([bottom](at::Window &, at::App &) -> at::AnyElement { return at::div().h(bottom); });
    if (!m_look.folders.isEmpty())
        list = std::move(list).header([self](at::Window &, at::App &) { return self->folders(); });
    return at::div()
            .id(u"pages")
            .sizeFull()
            .flexCol()
            .bg(m_look.background)
            .textColor(m_look.text)
            .when(!family.empty(), [family](at::Div &&d) { return std::move(d).fontFamily(family); })
            .trackFocus(m_focus)
            .onKeyDown([id](const at::KeyDownEvent &e, at::Window &w, at::App &a) {
                a.updateEntity<PagesView>(id, [&](PagesView &v, at::Context<PagesView> &c) {
                    if (v.keyDown(e, c))
                        w.stopPropagation();
                });
            })
            .child(std::move(list));
}

// A page (AllPagesView's delegate): wide its columns, narrow its two lines; the current one
// highlighted; a click opens it (Ctrl: a new tab), a middle click in a new tab, a right click or a
// finger held asks for its menu.
at::AnyElement PagesView::renderRow(std::size_t row)
{
    const RowData d = rowData(int(row));
    const int r = int(row);
    const bool current = r == m_cursor.current;
    // (On the current row the accent is too light: the text's colour, the matches staying bold.)
    const at::Color match = current ? m_look.text : m_look.match;
    at::Div line = at::div()
            .id(at::ElementId::number(row))
            .relative()
            .flexRow()
            .itemsCenter()
            .h(m_look.wide ? m_look.rowHeight : m_look.rowHeightTwoLine)
            .mx(m_look.sideMargin)
            .px(m_look.wide ? 0 : 12)
            .rounded(m_look.radius)
            .bg(current ? m_look.selected : at::transparent())
            .hover([look = m_look.hover, current](at::Style &s) {
                if (!current)
                    s.background = at::Background::solid(look);
            })
            .active([look = m_look.pressed](at::Style &s) { s.background = at::Background::solid(look); })
            .textSize(m_look.textSize)
            .cursorPointer();
    return rowActions(std::move(line), r)
            .child(m_look.wide ? wideColumns(r, d, match) : narrowLines(r, d, match))
            .when(underlined(current),
                  [this](at::Div &&e) {
                      return std::move(e).child(at::div().absolute().left(0).right(0).bottom(0).h(1).bg(m_look.divider));
                  })
            .child(tracker(r, Part::Row));
}

// Whether a row has a thin line along its bottom: wide, inside it, as the delegate's (not the
// current row's); the new look's none (DESIGN.md "Rows": dividers only between groups).
bool PagesView::underlined(bool current) const
{
    return m_look.wide && !current && !m_look.newLook;
}

// What a page's row does: a click opens it (Ctrl: a new tab), a middle click in a new tab, a right
// click or a finger held asks for its menu where it was.
at::Div PagesView::rowActions(at::Div &&line, int r) const
{
    const PagesView *self = this;
    auto menu = [self, r](at::Point p) { self->act(u"menu"_s, {{u"row"_s, r}, {u"x"_s, p.x}, {u"y"_s, p.y}}); };
    return std::move(line)
            .onClick([self, r](const at::ClickEvent &click, at::Window &, at::App &) {
                self->act(u"open"_s, {{u"row"_s, r}, {u"modifiers"_s, click.up.modifiers.control ? int(Qt::ControlModifier) : 0}});
            })
            .onMouseUp(at::MouseButton::Middle,
                       [self, r](const at::MouseUpEvent &, at::Window &, at::App &) {
                           self->act(u"open"_s, {{u"row"_s, r}, {u"target"_s, u"tab"_s}});
                       })
            .onMouseDown(at::MouseButton::Right,
                         [menu](const at::MouseDownEvent &e, at::Window &w, at::App &) {
                             menu(e.position);
                             w.stopPropagation();
                         })
            .onLongPress([menu](at::Point p, at::Window &, at::App &) { menu(p); });
}

// Wide: the icon and title, then the folder, the change, the backlinks, the tags.
at::AnyElement PagesView::wideColumns(int row, const RowData &d, at::Color match)
{
    const Columns c = Columns::of(std::max(0.0f, m_width - 2 * m_look.sideMargin));
    return at::div()
            .flexRow()
            .itemsCenter()
            .wFull()
            .child(at::div().flex1().minW(0).px(8).child(titleLine(row, d, match, m_look.textSize, true)))
            .child(column(row, Part::Folder, c.folder, shownFolder(d.folder, m_look.folderNames), m_look.muted))
            // (The new look: the change and the backlinks in meta.)
            .child(column(row, Part::Modified, c.modified, d.modified, m_look.muted, false, m_look.newLook))
            .child(column(row, Part::Backlinks, c.backlinks, backlinksText(d),
                          d.backlinks > 0 ? m_look.text : m_look.faint, true, m_look.newLook))
            .child(column(row, Part::Tags, c.tags, tagsText(d.tags), m_look.tag));
}

// The new look's meta: its size, its font (the numbers' and times' voice, DESIGN.md "Typography"),
// ink faint.
at::Div PagesView::meta(at::Div &&e) const
{
    return std::move(e)
            .textSize(m_look.metaSize)
            .textColor(m_look.faint)
            .when(!m_look.metaFamily.empty(),
                  [this](at::Div &&d) { return std::move(d).fontFamily(m_look.metaFamily); });
}

// Narrow: the title over one line of details (the new look: the last change at the title's line's
// end).
at::AnyElement PagesView::narrowLines(int row, const RowData &d, at::Color match)
{
    return at::div()
            .flexCol()
            .gap(2)
            .wFull()
            .minW(0)
            .child(m_look.newLook ? newLookTitleLine(row, d, match) : titleLine(row, d, match, m_look.largeSize, false))
            .child(at::div()
                           .textSize(m_look.smallSize)
                           .textColor(m_look.muted)
                           .flexCol()
                           .lineClamp(1)
                           .whitespaceNowrap()
                           .child(at::text(u16View(detailsText(d, m_look.folderNames, !m_look.newLook)))));
}

// The new look's narrow title line: the title, then the last change in meta (never cut: the title
// is).
at::AnyElement PagesView::newLookTitleLine(int row, const RowData &d, at::Color match)
{
    at::Div line = at::div().flexRow().itemsCenter().gap(8).wFull().minW(0).child(
            at::div().flex1().minW(0).child(titleLine(row, d, match, m_look.largeSize, false)));
    if (d.modified.isEmpty())
        return std::move(line);
    return std::move(line).child(meta(at::div().relative().flexShrink0().whitespaceNowrap())
                                         .child(at::text(u16View(d.modified)))
                                         .child(tracker(row, Part::Modified)));
}

// The page's icon (a daily note's calendar; wide only, as the delegate's fallback) and title with
// the filter's matches (a daily note's date in words: none).
at::AnyElement PagesView::titleLine(int row, const RowData &d, at::Color match, float size, bool icon)
{
    const bool journal = !d.journalDate.isEmpty();
    const QString title = journal && formatDate ? formatDate(d.journalDate) : d.title;
    return at::div()
            .relative()
            .flexRow()
            .itemsCenter()
            .minW(0) // (a long title cut at its column, not pushing the others)
            .gap(8)
            .textSize(size)
            .fontMedium()
            .when(icon, [&](at::Div &&e) {
                return std::move(e).child(editor::atr::iconElement(journal ? u"calendar-days"_s : u"file-text"_s, 16, m_look.faint));
            })
            .child(at::div().flex1().minW(0).flexCol().lineClamp(1).whitespaceNowrap().child(
                    matchedText(title, journal ? QVariantList() : d.titleMatches, match, 1)))
            .child(tracker(row, Part::Title));
}

// A fixed column: its text on one line, cut at its width with "…" (`inMeta`: in meta).
at::AnyElement PagesView::column(int row, Part part, float width, const QString &text, at::Color colour,
                                 bool alignRight, bool inMeta)
{
    at::Div cell = at::div()
                           .relative()
                           .w(width)
                           .flexShrink0()
                           .pr(alignRight ? 16 : 12)
                           .when(alignRight, [](at::Div &&d) { return std::move(d).textRight(); })
                           .textSize(part == Part::Tags ? m_look.smallSize : m_look.textSize)
                           .textColor(colour)
                           .flexCol() // (the text as wide as the column: cut there with "…")
                           .lineClamp(1)
                           .whitespaceNowrap();
    return (inMeta ? meta(std::move(cell)) : std::move(cell)).child(at::text(u16View(text))).child(tracker(row, part));
}

// The folder's subfolders (the list's header): "Folders", then each.
at::AnyElement PagesView::folders()
{
    at::Div header = at::div().flexCol().pb(8).child(at::div()
                                                             .px(m_look.sideMargin + 8)
                                                             .py(4)
                                                             .textSize(m_look.smallSize)
                                                             .textColor(m_look.faint)
                                                             .role(at::Role::Heading)
                                                             .ariaLabel(u16View(viewWords("Folders")))
                                                             .child(at::text(u16View(viewWords("Folders")))));
    for (const QVariant &f : m_look.folders)
        std::move(header).child(folderRow(f.toMap()));
    // (The new look: a thin line between the folders and the pages, two groups.)
    if (m_look.newLook)
        std::move(header).child(at::div().mt(8).mx(m_look.sideMargin).h(1).bg(m_look.divider));
    return std::move(header);
}

// A subfolder (BListItem): its icon (the journals folder's calendar), its name, its pages' count; a
// click opens it, a right click or a finger held asks for its menu.
at::AnyElement PagesView::folderRow(const QVariantMap &folder)
{
    const QString path = folder.value(u"path"_s).toString();
    // (The notebook's own folders in the interface's language in the new look.)
    const QString named = shownFolder(path, m_look.folderNames);
    const QString name = named == path ? folder.value(u"name"_s).toString() : named;
    const int pages = folder.value(u"pages"_s).toInt();
    const PagesView *self = this;
    auto menu = [self, path](at::Point p) {
        self->act(u"folderMenu"_s, {{u"path"_s, path}, {u"x"_s, p.x}, {u"y"_s, p.y}});
    };
    return at::div()
            .id(at::ElementId(u16View(u"folder:"_s + path)))
            .flexRow()
            .itemsCenter()
            .gap(12)
            .h(m_look.rowHeight)
            .mx(m_look.sideMargin)
            .px(m_look.wide ? 8 : 16) // (BListItem's padding, a finger's wider)
            .rounded(m_look.radius)
            .hover([look = m_look.hover](at::Style &s) { s.background = at::Background::solid(look); })
            .active([look = m_look.pressed](at::Style &s) { s.background = at::Background::solid(look); })
            .cursorPointer()
            .role(at::Role::ListItem)
            .ariaLabel(u16View(name + u", "_s + viewWords("%n page(s)", pages)))
            .onClick([self, path](const at::ClickEvent &, at::Window &, at::App &) {
                self->act(u"folder"_s, {{u"path"_s, path}});
            })
            .onMouseDown(at::MouseButton::Right,
                         [menu](const at::MouseDownEvent &e, at::Window &w, at::App &) {
                             menu(e.position);
                             w.stopPropagation();
                         })
            .onLongPress([menu](at::Point p, at::Window &, at::App &) { menu(p); })
            .child(editor::atr::iconElement(path == m_look.journalsFolder ? u"calendar-days"_s : u"folder"_s, 18,
                                            m_look.newLook ? m_look.faint : m_look.muted))
            .child(at::div().flex1().minW(0).flexCol().lineClamp(1).whitespaceNowrap().child(at::text(u16View(name))))
            .child(folderCount(pages));
}

// A folder's count: BListItem's small pill; the new look's in meta (DESIGN.md "Rows": a trailing
// count).
at::AnyElement PagesView::folderCount(int pages) const
{
    const QString count = QString::number(pages);
    if (m_look.newLook)
        return meta(at::div().px(7)).child(at::text(u16View(count)));
    return at::div()
            .px(7)
            .py(1)
            .roundedFull()
            .bg(m_look.hover)
            .textSize(m_look.smallSize)
            .textColor(m_look.muted)
            .child(at::text(u16View(count)));
}

// ↓ / ↑ move the current page (↑ on the first: back to the filter), Enter opens it (Ctrl: in the
// side panel).
bool PagesView::keyDown(const at::KeyDownEvent &e, at::Context<PagesView> &cx)
{
    const at::Keystroke &k = e.keystroke;
    if (k.key == u"enter")
        return openCurrent(k.modifiers);
    if (k.modifiers.any() || (k.key != u"down" && k.key != u"up"))
        return false;
    stepList(*this, m_cursor, k.key == u"down" ? 1 : -1, cx);
    return true;
}

// Enter on the current page: opened (Ctrl: in the side panel); Shift or Alt: not ours.
bool PagesView::openCurrent(const at::Modifiers &m) const
{
    const int current = m_cursor.current;
    if (current < 0 || current >= m_cursor.count() || m.shift || m.alt)
        return false;
    act(u"open"_s, {{u"row"_s, current}, {u"newPane"_s, m.control}});
    return true;
}

void PagesView::act(const QString &action, const QVariantMap &args) const
{
    if (onAction)
        onAction(action, args);
}

void PagesView::revealRow(int row, at::Context<PagesView> &cx)
{
    m_cursor.reveal(row);
    cx.notify();
}

} // namespace brulion::views::atr
