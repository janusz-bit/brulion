// TagListView — the tag list drawn by Atrament (docs/ATRAMENT.md "Views of the notebook", Tags): the
// rows of a TagListModel (src/app/content/taglistmodel.h, read through its roles: the tests'
// QStandardItemModel is one too) in a measured list, in place of TagsView.qml's ListView of
// BListItem delegates. A tag is its "#" icon, its name with the filter's matched characters in the
// accent and bold (sorted A–Z and not filtered, `nested`: a nested tag by its last part, indented by
// its depth), "N notes" (and "→ Page" when the tag names a page of another title), its count as a
// badge and the tag overview's button.
//
// The view does nothing itself: what a row asks goes to `onAction(action, args)`, answered by
// TagsView.qml as its delegates do:
//
//   "open"     {tag}   a click, Enter on the current tag (AppController.openTag)
//   "overview" {tag}   the overview button ({view: "tag", tag, overview: true})
//   "up"               ↑ on the first tag (the keyboard back to the filter)
//
// Keys while it has the focus: ↑ / ↓ move the current tag (highlighted, kept in view).
#pragma once

#include "listcursor.h"
#include "partrecorder.h"
#include "ui/atrament.h"

#include <QPointer>
#include <QString>
#include <QVariantList>
#include <QVariantMap>

#include <functional>
#include <optional>
#include <string>

namespace brulion::views::atr {

// TagsView.qml's look (Theme) and how the list is sorted.
struct TagsLook {
    atrament::Color background = atrament::rgb(0xffffff);
    atrament::Color text = atrament::rgb(0x1f2328);
    atrament::Color muted = atrament::rgb(0x6e7781);
    atrament::Color faint = atrament::rgb(0x8c959f);
    atrament::Color match = atrament::rgb(0x3b5bdb);       // Theme.accentText
    atrament::Color tag = atrament::rgb(0x8250df);         // Theme.tagFg: the "#" icon
    atrament::Color hover = atrament::rgba(0x8c959f1a);    // Theme.bgHover
    atrament::Color selected = atrament::rgba(0x3b5bdb1f); // Theme.bgSelected
    atrament::Color pressed = atrament::rgba(0x1f23281a);  // Theme.bgPressed
    atrament::Color badge = atrament::rgba(0x8c959f26);    // BBadge "neutral"
    atrament::Color badgeText = atrament::rgb(0x57606a);
    float textSize = 14;
    float smallSize = 12;
    float rowHeight = 56;     // BListItem with a subtitle
    float sideMargin = 24;    // TagsView.sideMargin
    float indent = 20;        // per level of a nested tag (a finger's 22)
    float bottomMargin = 24;  // room under the last tag (a phone's floating bottom bar)
    float radius = 10;
    float iconSize = 16;      // the "#" (a finger's 18)
    float gap = 10;           // between the icon and the name (a finger's 14)
    float buttonSize = 28;    // the overview's button (a finger's 36: its target)
    bool nested = false;      // sorted A–Z, not filtered: nested tags by their last part, indented
    std::u16string uiFamily;

    // The new look (Theme.newLook; DESIGN.md "Rows (menu-sheet style)", docs/REDESIGN.md "Screens →
    // Tags"): one line a tag — the "#" in ink faint, the name, the page it names in meta, its count
    // trailing in meta —, a sub-tag's guide under each ancestor's "#"; off, the fields below are not
    // read.
    bool newLook = false;
    atrament::Color guide = atrament::rgba(0x8c959f40); // Theme.guide
    float metaSize = 11;                                // Theme.textXs
    std::u16string metaFamily;                          // Theme.fontMono

    // From AtramentView.viewLook: its fields by name (the colours, the sizes, nested, uiFamily; the
    // new look's newLook, guide, metaSize, metaFamily).
    static TagsLook fromMap(const QVariantMap &look);
};

class TagListView {
public:
    using Look = TagsLook;
    enum class Part { Row, Title, Badge, Overview };
    // A part by its name ("title", "badge", "overview"; anything else: the row).
    static Part partNamed(const QString &name);

    TagListView(atrament::Context<TagListView> &cx, QAbstractItemModel *model);
    ~TagListView();
    TagListView(const TagListView &) = delete;
    TagListView &operator=(const TagListView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<TagListView> &cx);
    void setLook(TagsLook look, atrament::Context<TagListView> &cx);
    const TagsLook &look() const { return m_look; }

    std::function<void(const QString &action, const QVariantMap &args)> onAction;

    void revealRow(int row, atrament::Context<TagListView> &cx);
    int currentRow() const { return m_cursor.current; }
    atrament::FocusHandle focusHandle() const { return m_focus; }
    std::optional<atrament::Rect> partBounds(int row, Part part) const { return m_parts.bounds(row, part); }
    int drawnRows() const { return m_parts.rows(); }

    // A tag as the model's roles give it.
    struct RowData {
        QString tag, display, leaf, pageTitle;
        QVariantList matches;
        int count = 0, pageCount = 0, depth = 0;
    };
    RowData rowData(int row) const;
    // "3 notes", "3 notes · → Page" when the tag names a page titled otherwise than its last part.
    static QString subtitle(const RowData &d);

private:
    atrament::AnyElement renderRow(std::size_t row);
    atrament::Div rowFrame(int row, const RowData &d, bool current, bool nested) const;
    atrament::AnyElement newLookRow(int row, const RowData &d, bool current, bool nested);
    atrament::AnyElement trailing(int row, const RowData &d, bool current);
    atrament::AnyElement overviewButton(int row, const QString &tag);
    atrament::AnyElement tracker(int row, Part part) { return m_parts.tracker(row, part, part == Part::Row); }
    bool keyDown(const atrament::KeyDownEvent &e, atrament::Context<TagListView> &cx);
    void act(const QString &action, const QVariantMap &args) const;

    TagsLook m_look;
    ListCursor m_cursor;
    atrament::FocusHandle m_focus;
    PartRecorder<Part> m_parts;
};

} // namespace brulion::views::atr
