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
                                           {"radius", &PagesLook::radius}};

// The wide layout's fixed columns (AllPagesView's `columns`): the folder 18 % of the row, the change
// 150 px, the backlinks 64, the tags 22 %; the title has the rest.
struct Columns {
    float folder, modified, backlinks, tags;
    static Columns of(float rowWidth)
    {
        return {std::round(rowWidth * 0.18f), 150, 64, std::round(rowWidth * 0.22f)};
    }
    float fixed() const { return folder + modified + backlinks + tags; }
};

} // namespace

PagesLook PagesLook::fromMap(const QVariantMap &map)
{
    PagesLook look = lookFrom(map, kColors, kSizes);
    look.wide = map.value(u"wide"_s, true).toBool();
    look.folders = map.value(u"folders"_s).toList();
    look.journalsFolder = map.value(u"journalsFolder"_s).toString();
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
    : m_model(model)
    , m_rows(m_look.rowHeight)
{
    // (Rows gone: the current one kept on the list.)
    m_rows.followFor(model, cx, [](PagesView &v) {
        const int count = v.m_model ? v.m_model->rowCount() : 0;
        v.m_current = std::min(v.m_current, count - 1);
    });
}

PagesView::~PagesView() = default;

void PagesView::setLook(PagesLook look, at::Context<PagesView> &cx)
{
    m_rows.restyle(m_look, std::move(look), cx);
}

PagesView::RowData PagesView::rowData(int row) const
{
    RowData d;
    if (!m_model || row < 0 || row >= m_model->rowCount())
        return d;
    const QModelIndex i = m_model->index(row, 0);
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

QString PagesView::detailsText(const RowData &d)
{
    QStringList parts{d.folder, d.modified, d.backlinks > 0 ? viewWords("%n link(s)", d.backlinks) : QString(),
                      tagsText(d.tags)};
    parts.removeAll(QString());
    return parts.join(u" · "_s);
}

at::AnyElement PagesView::render(at::Window &window, at::Context<PagesView> &cx)
{
    m_parts.clear();
    if (!m_focus)
        m_focus = cx.newFocusHandle();
    m_width = window.viewportSize().width;
    PagesView *self = this;
    const at::EntityId id = cx.entityId();
    const std::u16string family = m_look.uiFamily;
    at::MeasuredList list = at::list(u"pages", m_rows.heights(),
                                     [self](std::size_t row, at::Window &, at::App &) -> at::AnyElement {
                                         return self->renderRow(row);
                                     })
                                    .trackScroll(m_rows.list())
                                    .ariaLabel(u16View(viewWords("Pages")))
                                    .flex1();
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
    const bool current = r == m_current;
    // (On the current row the accent is too light: the text's colour, the matches staying bold.)
    const at::Color match = current ? m_look.text : m_look.match;
    const PagesView *self = this;
    const QString title = !d.journalDate.isEmpty() && formatDate ? formatDate(d.journalDate) : d.title;
    auto menu = [self, r](at::Point p) { self->act(u"menu"_s, {{u"row"_s, r}, {u"x"_s, p.x}, {u"y"_s, p.y}}); };
    return at::div()
            .id(at::ElementId::number(row))
            .relative()
            .flexRow()
            .itemsCenter()
            .h(m_look.wide ? m_look.rowHeight : m_look.rowHeightTwoLine)
            .mx(m_look.sideMargin)
            .px(m_look.wide ? 0 : 12)
            .rounded(m_look.radius)
            .bg(current ? m_look.selected : at::transparent())
            // (Wide: a thin line under a row not hovered nor current.)
            .when(m_look.wide && !current, [this](at::Div &&e) { return std::move(e).borderB(1).borderColor(m_look.divider); })
            .hover([look = m_look.hover, current](at::Style &s) {
                if (!current)
                    s.background = at::Background::solid(look);
            })
            .active([look = m_look.pressed](at::Style &s) { s.background = at::Background::solid(look); })
            .textSize(m_look.textSize)
            .cursorPointer()
            .role(at::Role::ListItem)
            .ariaLabel(u16View(d.folder.isEmpty() ? title : title + u", "_s + d.folder))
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
            .onLongPress([menu](at::Point p, at::Window &, at::App &) { menu(p); })
            .child(m_look.wide ? wideColumns(r, d, match) : narrowLines(r, d, match))
            .child(tracker(r, Part::Row));
}

// Wide: the icon and title, then the folder, the change, the backlinks, the tags.
at::AnyElement PagesView::wideColumns(int row, const RowData &d, at::Color match)
{
    const Columns c = Columns::of(std::max(0.0f, m_width - 2 * m_look.sideMargin));
    return at::div()
            .flexRow()
            .itemsCenter()
            .wFull()
            .child(at::div().flex1().minW(0).px(8).child(titleLine(row, d, match, m_look.textSize)))
            .child(column(row, Part::Folder, c.folder, d.folder, m_look.muted))
            .child(column(row, Part::Modified, c.modified, d.modified, m_look.muted))
            .child(column(row, Part::Backlinks, c.backlinks, d.backlinks > 0 ? QString::number(d.backlinks) : u"–"_s,
                          d.backlinks > 0 ? m_look.text : m_look.faint, true))
            .child(column(row, Part::Tags, c.tags, tagsText(d.tags), m_look.tag));
}

// Narrow: the title over one line of details.
at::AnyElement PagesView::narrowLines(int row, const RowData &d, at::Color match)
{
    return at::div()
            .flexCol()
            .gap(2)
            .wFull()
            .minW(0)
            .child(titleLine(row, d, match, m_look.largeSize))
            .child(at::div()
                           .textSize(m_look.smallSize)
                           .textColor(m_look.muted)
                           .whitespaceNowrap()
                           .overflowHidden()
                           .child(at::text(u16View(detailsText(d))).maxLines(1)));
}

// The page's icon (a daily note's calendar) and title with the filter's matches (a daily note's
// date in words: none).
at::AnyElement PagesView::titleLine(int row, const RowData &d, at::Color match, float size)
{
    const bool journal = !d.journalDate.isEmpty();
    const QString title = journal && formatDate ? formatDate(d.journalDate) : d.title;
    return at::div()
            .relative()
            .flexRow()
            .itemsCenter()
            .gap(8)
            .textSize(size)
            .fontMedium()
            .child(editor::atr::iconElement(journal ? u"calendar-days"_s : u"file-text"_s, 16, m_look.faint))
            .child(at::div().flex1().minW(0).whitespaceNowrap().overflowHidden().child(
                    matchedText(title, journal ? QVariantList() : d.titleMatches, match, 1)))
            .child(tracker(row, Part::Title));
}

// A fixed column: its text on one line, cut at its width.
at::AnyElement PagesView::column(int row, Part part, float width, const QString &text, at::Color colour, bool alignRight)
{
    return at::div()
            .relative()
            .w(width)
            .flexShrink0()
            .pr(alignRight ? 16 : 12)
            .flexRow()
            .when(alignRight, [](at::Div &&d) { return std::move(d).justifyEnd(); })
            .textSize(part == Part::Tags ? m_look.smallSize : m_look.textSize)
            .textColor(colour)
            .whitespaceNowrap()
            .overflowHidden()
            .child(at::text(u16View(text)).maxLines(1))
            .child(tracker(row, part));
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
    return std::move(header);
}

// A subfolder (BListItem): its icon (the journals folder's calendar), its name, its pages' count; a
// click opens it, a right click or a finger held asks for its menu.
at::AnyElement PagesView::folderRow(const QVariantMap &folder)
{
    const QString path = folder.value(u"path"_s).toString();
    const QString name = folder.value(u"name"_s).toString();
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
            .px(8)
            .rounded(m_look.radius)
            .hover([look = m_look.hover](at::Style &s) { s.background = at::Background::solid(look); })
            .active([look = m_look.pressed](at::Style &s) { s.background = at::Background::solid(look); })
            .cursorPointer()
            .role(at::Role::ListItem)
            .ariaLabel(u16View(name + u", "_s + viewWords("%n page(s)", pages)))
            .onClick([self, path](const at::ClickEvent &, at::Window &, at::App &) { self->act(u"folder"_s, {{u"path"_s, path}}); })
            .onMouseDown(at::MouseButton::Right,
                         [menu](const at::MouseDownEvent &e, at::Window &w, at::App &) {
                             menu(e.position);
                             w.stopPropagation();
                         })
            .onLongPress([menu](at::Point p, at::Window &, at::App &) { menu(p); })
            .child(editor::atr::iconElement(path == m_look.journalsFolder ? u"calendar-days"_s : u"folder"_s, 18,
                                            m_look.muted))
            .child(at::div().flex1().minW(0).whitespaceNowrap().overflowHidden().child(at::text(u16View(name)).maxLines(1)))
            .child(at::div().textSize(m_look.smallSize).textColor(m_look.faint).child(
                    at::text(u16View(QString::number(pages)))));
}

// ↓ / ↑ move the current page (↑ on the first: back to the filter), Enter opens it (Ctrl: in the
// side panel).
bool PagesView::keyDown(const at::KeyDownEvent &e, at::Context<PagesView> &cx)
{
    const at::Keystroke &k = e.keystroke;
    const int count = m_model ? m_model->rowCount() : 0;
    if (k.key == u"enter" && m_current >= 0 && m_current < count && !k.modifiers.shift && !k.modifiers.alt) {
        act(u"open"_s, {{u"row"_s, m_current}, {u"newPane"_s, k.modifiers.control}});
        return true;
    }
    if (k.modifiers.any())
        return false;
    if (k.key == u"down" && count > 0) {
        revealRow(std::min(m_current + 1, count - 1), cx);
        return true;
    }
    if (k.key != u"up")
        return false;
    if (m_current <= 0)
        act(u"up"_s, {});
    else
        revealRow(m_current - 1, cx);
    return true;
}

void PagesView::act(const QString &action, const QVariantMap &args) const
{
    if (onAction)
        onAction(action, args);
}

void PagesView::revealRow(int row, at::Context<PagesView> &cx)
{
    m_current = row;
    m_rows.reveal(row);
    cx.notify();
}

} // namespace brulion::views::atr
