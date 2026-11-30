#include "tagsview.h"

#include "lookmap.h"
#include "matchspans.h"

#include "pageicons.h"
#include "taglistmodel.h" // (its roles)

#include <QCoreApplication>

#include <algorithm>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using content::TagListModel;
using editor::atr::u16View;
using namespace Qt::StringLiterals;

namespace {

// TagsView's words (its translations; not lupdate's: no context of its own).
QString viewWords(const char *text, int n = -1)
{
    return QCoreApplication::translate("TagsView", text, nullptr, n);
}

constexpr ColorField<TagsLook> kColors[] = {
        {"background", &TagsLook::background}, {"text", &TagsLook::text},         {"muted", &TagsLook::muted},
        {"faint", &TagsLook::faint},           {"match", &TagsLook::match},       {"tag", &TagsLook::tag},
        {"hover", &TagsLook::hover},           {"selected", &TagsLook::selected}, {"pressed", &TagsLook::pressed},
        {"badge", &TagsLook::badge},           {"badgeText", &TagsLook::badgeText}};
constexpr SizeField<TagsLook> kSizes[] = {{"textSize", &TagsLook::textSize},     {"smallSize", &TagsLook::smallSize},
                                          {"rowHeight", &TagsLook::rowHeight},   {"sideMargin", &TagsLook::sideMargin},
                                          {"indent", &TagsLook::indent},         {"bottomMargin", &TagsLook::bottomMargin},
                                          {"radius", &TagsLook::radius},         {"iconSize", &TagsLook::iconSize},
                                          {"gap", &TagsLook::gap},               {"buttonSize", &TagsLook::buttonSize}};

constexpr FlagField<TagsLook> kFlags[] = {{"nested", &TagsLook::nested}};

} // namespace

TagsLook TagsLook::fromMap(const QVariantMap &map)
{
    return lookFrom(map, kColors, kSizes, kFlags);
}

TagListView::Part TagListView::partNamed(const QString &name)
{
    return partByName(name, {{u"title"_s, Part::Title}, {u"badge"_s, Part::Badge}, {u"overview"_s, Part::Overview}},
                      Part::Row);
}

TagListView::TagListView(at::Context<TagListView> &cx, QAbstractItemModel *model)
    : m_cursor(model, m_look.rowHeight)
{
    m_cursor.follow(cx, &TagListView::m_cursor);
}

TagListView::~TagListView() = default;

void TagListView::setLook(TagsLook look, at::Context<TagListView> &cx)
{
    m_cursor.rows.restyle(m_look, std::move(look), cx);
}

TagListView::RowData TagListView::rowData(int row) const
{
    RowData d;
    const QModelIndex i = m_cursor.model ? m_cursor.model->index(row, 0) : QModelIndex(); // (out of the rows: invalid, nothing)
    d.tag = i.data(TagListModel::TagRole).toString();
    d.display = i.data(TagListModel::DisplayRole).toString();
    d.leaf = i.data(TagListModel::LeafRole).toString();
    d.pageTitle = i.data(TagListModel::PageTitleRole).toString();
    d.matches = i.data(TagListModel::MatchesRole).toList();
    d.count = i.data(TagListModel::CountRole).toInt();
    d.pageCount = i.data(TagListModel::PageCountRole).toInt();
    d.depth = i.data(TagListModel::DepthRole).toInt();
    return d;
}

QString TagListView::subtitle(const RowData &d)
{
    const QString notes = viewWords("%n note(s)", d.pageCount);
    if (d.pageTitle.isEmpty() || d.pageTitle.toLower() == d.leaf.toLower())
        return notes;
    return notes + u" · → "_s + d.pageTitle;
}

at::AnyElement TagListView::render(at::Window &window, at::Context<TagListView> &cx)
{
    m_parts.clear();
    if (!m_focus)
        m_focus = cx.newFocusHandle();
    // (Nothing in the window has the keys — the filter's ↓ gave the item Qt's focus —: the list has.)
    if (window.focusedId() == 0)
        m_focus.focus(window);
    TagListView *self = this;
    const at::EntityId id = cx.entityId();
    const std::u16string family = m_look.uiFamily;
    const float bottom = m_look.bottomMargin;
    return at::div()
            .id(u"tags")
            .sizeFull()
            .flexCol()
            .bg(m_look.background)
            .textColor(m_look.text)
            .when(!family.empty(), [family](at::Div &&d) { return std::move(d).fontFamily(family); })
            .trackFocus(m_focus)
            .onKeyDown([id](const at::KeyDownEvent &e, at::Window &w, at::App &a) {
                a.updateEntity<TagListView>(id, [&](TagListView &v, at::Context<TagListView> &c) {
                    if (v.keyDown(e, c))
                        w.stopPropagation();
                });
            })
            .child(at::list(u"tags", m_cursor.rows.heights(),
                            [self](std::size_t row, at::Window &, at::App &) -> at::AnyElement { return self->renderRow(row); })
                           .trackScroll(m_cursor.rows.list())
                           .ariaLabel(u16View(viewWords("Tags")))
                           // (The ListView's bottomMargin: the last tag clear of a phone's floating bar.)
                           .footer([bottom](at::Window &, at::App &) -> at::AnyElement { return at::div().h(bottom); })
                           .flex1());
}

// A tag (TagsView's BListItem): its icon, its name (nested: its last part, indented) with the
// filter's matches, its notes; its count and the overview's button; a click opens the tag.
at::AnyElement TagListView::renderRow(std::size_t row)
{
    const RowData d = rowData(int(row));
    const int r = int(row);
    const bool current = r == m_cursor.current;
    const bool nested = m_look.nested && d.depth > 0;
    const at::Color match = current ? m_look.text : m_look.match;
    const TagListView *self = this;
    const QString tag = d.tag;
    return at::div()
            .id(at::ElementId::number(row))
            .relative()
            .flexRow()
            .itemsCenter()
            .gap(m_look.gap)
            .h(m_look.rowHeight)
            .mx(m_look.sideMargin - 8)
            .pl(8 + (nested ? float(d.depth) * m_look.indent : 0))
            .pr(8)
            .rounded(m_look.radius)
            .bg(current ? m_look.selected : at::transparent())
            .hover([look = m_look.hover, current](at::Style &s) {
                if (!current)
                    s.background = at::Background::solid(look);
            })
            .active([look = m_look.pressed](at::Style &s) { s.background = at::Background::solid(look); })
            .cursorPointer()
            .onClick([self, tag](const at::ClickEvent &, at::Window &, at::App &) { self->act(u"open"_s, {{u"tag"_s, tag}}); })
            .child(editor::atr::iconElement(u"hash"_s, m_look.iconSize, m_look.tag))
            .child(at::div()
                           .relative()
                           .flex1()
                           .minW(0)
                           .flexCol()
                           .gap(2)
                           .child(at::div().flexCol().lineClamp(1).whitespaceNowrap().textSize(m_look.textSize).fontMedium().child(
                                   matchedText(nested ? d.leaf : d.display, nested ? QVariantList() : d.matches, match, 1)))
                           .child(at::div().flexCol().lineClamp(1).whitespaceNowrap().textSize(m_look.smallSize).textColor(m_look.muted).child(
                                   at::text(u16View(subtitle(d)))))
                           .child(tracker(r, Part::Title)))
            .child(trailing(r, d, current))
            .child(tracker(r, Part::Row));
}

// The count as a badge, the tag overview's button.
at::AnyElement TagListView::trailing(int row, const RowData &d, bool current)
{
    const TagListView *self = this;
    const QString tag = d.tag;
    const QString overview = viewWords("Tag overview");
    return at::div()
            .flexRow()
            .itemsCenter()
            .gap(4)
            .child(at::div()
                           .relative()
                           .px(7)
                           .py(1)
                           .roundedFull()
                           .bg(current ? m_look.selected : m_look.badge)
                           .textSize(m_look.smallSize)
                           .textColor(current ? m_look.match : m_look.badgeText)
                           .child(at::text(u16View(QString::number(d.count))))
                           .child(tracker(row, Part::Badge)))
            .child(at::div()
                           .relative()
                           .size(m_look.buttonSize)
                           .flexRow()
                           .itemsCenter()
                           .justifyCenter()
                           .rounded(m_look.radius)
                           .hover([look = m_look.hover](at::Style &s) { s.background = at::Background::solid(look); })
                           .cursorPointer()
                           .role(at::Role::Button)
                           .ariaLabel(u16View(overview))
                           .onClick([self, tag](const at::ClickEvent &, at::Window &w, at::App &) {
                               self->act(u"overview"_s, {{u"tag"_s, tag}});
                               w.stopPropagation();
                           })
                           .child(editor::atr::iconElement(u"tags"_s, 16, m_look.muted))
                           .child(tracker(row, Part::Overview)));
}

// ↓ / ↑ move the current tag (↑ on the first: back to the filter), Enter opens it.
bool TagListView::keyDown(const at::KeyDownEvent &e, at::Context<TagListView> &cx)
{
    const at::Keystroke &k = e.keystroke;
    if (k.modifiers.any())
        return false;
    if (k.key == u"enter") {
        const RowData d = rowData(m_cursor.current);
        if (d.tag.isEmpty())
            return false;
        act(u"open"_s, {{u"tag"_s, d.tag}});
        return true;
    }
    if (k.key != u"down" && k.key != u"up")
        return false;
    stepList(*this, m_cursor, k.key == u"down" ? 1 : -1, cx);
    return true;
}


void TagListView::act(const QString &action, const QVariantMap &args) const
{
    if (onAction)
        onAction(action, args);
}

void TagListView::revealRow(int row, at::Context<TagListView> &cx)
{
    m_cursor.reveal(row);
    cx.notify();
}

} // namespace brulion::views::atr
