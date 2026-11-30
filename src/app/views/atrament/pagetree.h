// PageTreeView — the sidebar's page tree drawn by Atrament (docs/ATRAMENT.md "the shell's slice 5"):
// the rows of a FolderTreeModel (src/app/shell/foldertreemodel.h — a folder's children follow it,
// `depth` deep) in a measured list, in place of ShellSidebar's ListView of BListItems. The rows are
// read by their roles' names (title, path, isDir, depth, expanded, hasChildren, fileIcon, special,
// journalDate, pageIcon), so any model with them is one — the tests' QStandardItemModel — and the
// views' library does not link the shell's (M4's gate).
//
// A row as ShellSidebar's BListItem: its indent (the look's `inset`, then `step` a level, `deepStep`
// past the fourth), a 1-px guide under each ancestor's icon, the icon (a folder's chevron when it
// has children, the journals folder's calendar in the accent, the page's own icon or emoji), the
// title (a daily note's date in words, the notebook's own folders "Journal" and "Templates" in
// the interface's language) cut with "…"; an open folder with nothing in it says so under its
// name. The current page (the look's `current`) is selected.
//
// The view does nothing itself: what a row asks goes to `onAction(action, args)`, which
// ShellSidebar answers with what its delegates do:
//
//   "open"    {path, newTab}   a page clicked (Ctrl or the middle button: a new tab), Enter on it
//   "toggle"  {path}           a folder clicked, Enter on it, → on a closed one, ← on an open one
//   "delete"  {path}           Delete on the current row
//
// Folding is the model's (FolderTreeModel::toggle), so the view keeps no folder state. Keys while
// it has the focus: ↑ / ↓ move the current row (kept in view).
#pragma once

#include "listcursor.h"
#include "partrecorder.h"
#include "ui/atrament.h"

#include <QHash>
#include <QString>
#include <QVariantMap>

#include <functional>
#include <optional>
#include <string>

namespace brulion::views::atr {

// ShellSidebar's look (Theme): the colours, BListItem's sizes, the current page.
struct PageTreeLook {
    atrament::Color background = atrament::rgb(0xf3f1ec);  // Theme.bgSunken (the new look's bgPane)
    atrament::Color text = atrament::rgb(0x1f2328);        // Theme.fg
    atrament::Color muted = atrament::rgb(0x6e7781);       // Theme.fgMuted (an empty folder's line)
    atrament::Color faint = atrament::rgb(0x8c959f);       // Theme.fgFaint (the icons)
    atrament::Color accent = atrament::rgb(0xd9633b);      // Theme.accent (the journals folder's icon)
    atrament::Color guide = atrament::rgba(0x8c959f40);    // Theme.guideOnSunken
    atrament::Color hover = atrament::rgba(0x8c959f1a);    // Theme.bgHover
    atrament::Color pressed = atrament::rgba(0x1f23281a);  // Theme.bgPressed
    atrament::Color selected = atrament::rgba(0xd9633b1f); // Theme.bgSelected
    float rowHeight = 26;                                  // Theme.listItemHeightDense (Theme.touchTarget on touch)
    float rowHeightTwoLine = 52;                           // Theme.listItemHeightTwoLine (an empty folder's two lines)
    float inset = 10;                                      // BListItem's padding (14 on touch)
    float endPadding = 8;                                  // BListItem's right padding (12 on touch)
    float step = 14;                                       // a level's indent (18 on touch)
    float deepStep = 8;                                    // a level's past the fourth
    float gap = 10;                                        // between the icon and the title (14 on touch)
    float sideMargin = 4;                                  // the list's margins (Theme.space1)
    float iconSize = 16;                                   // Theme.iconSize
    float textSize = 14;                                   // Theme.textBase
    float smallSize = 12;                                  // Theme.textSm
    float radius = 6;                                      // Theme.radius
    QString current;                                       // the current route's page (selected)
    std::u16string uiFamily;

    // From AtramentView.viewLook: its fields by name (the colours, the sizes, current, uiFamily).
    static PageTreeLook fromMap(const QVariantMap &look);
    // A row's indent at `depth` (ShellSidebar.indent): `step` a level, `deepStep` past the fourth.
    float indent(int depth) const;
};

class PageTreeView {
public:
    using Look = PageTreeLook;
    enum class Part { Row, Icon, Title, Subtitle };
    // A part by its name ("icon", "title", "subtitle"; anything else: the row).
    static Part partNamed(const QString &name);

    PageTreeView(atrament::Context<PageTreeView> &cx, QAbstractItemModel *model);
    ~PageTreeView();
    PageTreeView(const PageTreeView &) = delete;
    PageTreeView &operator=(const PageTreeView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<PageTreeView> &cx);
    // A new look; a new current page is made the current row and shown.
    void setLook(PageTreeLook look, atrament::Context<PageTreeView> &cx);
    const PageTreeLook &look() const { return m_look; }

    std::function<void(const QString &action, const QVariantMap &args)> onAction;
    // A daily note's date ("YYYY-MM-DD") in words (DatesHelper.formatShort); unset: as it is.
    std::function<QString(const QString &date)> formatDate;
    // The keys while it has the focus (↑ / ↓, Enter, →, ←, Delete): whether it took them.
    bool keyDown(const atrament::KeyDownEvent &e, atrament::Context<PageTreeView> &cx);

    // The current row (↑ / ↓, the current page), shown in the next frame.
    void revealRow(int row, atrament::Context<PageTreeView> &cx);
    int currentRow() const { return m_cursor.current; }
    atrament::FocusHandle focusHandle() const { return m_focus; }
    std::optional<atrament::Rect> partBounds(int row, Part part) const { return m_parts.bounds(row, part); }
    int drawnRows() const { return m_parts.rows(); }

    // A row as the model's roles give it.
    struct RowData {
        QString path, title, fileIcon, special, journalDate, iconKind, iconName;
        bool isDir = false, expanded = false, hasChildren = false;
        int depth = 0;
    };
    RowData rowData(int row) const;
    // What a row says: a daily note's date in words, the notebook's own folders in the interface's
    // language, else its title.
    QString titleOf(const RowData &d) const;
    // The row's icon by name (empty: the page's emoji instead).
    static QString iconOf(const RowData &d);
    // What a key does on a row ("open", "toggle", "delete"; empty: nothing).
    static QString keyAction(std::u16string_view key, const RowData &d);

private:
    atrament::AnyElement renderRow(std::size_t row);
    atrament::Div rowLine(std::size_t row, const RowData &d, bool selected, const QString &name) const;
    atrament::Div oneLine(int row, Part part, const QString &text);
    atrament::Div rowActions(atrament::Div &&line, const RowData &d) const;
    atrament::Div withGuides(atrament::Div &&line, int depth) const;
    atrament::AnyElement icon(int row, const RowData &d);
    atrament::AnyElement tracker(int row, Part part) { return m_parts.tracker(row, part, part == Part::Row); }
    bool keyOnCurrent(std::u16string_view key) const;
    void act(const QString &action, const QVariantMap &args) const;
    int roleOf(const char *name) const { return m_roles.value(QByteArray(name), -1); }
    // The look's current page's row (−1: not a row now, or a folder).
    int currentPageRow() const;

    PageTreeLook m_look;
    ListCursor m_cursor;
    QHash<QByteArray, int> m_roles;
    atrament::FocusHandle m_focus;
    PartRecorder<Part> m_parts;
    QString m_revealed; // the current page last made the current row (a new one: once its row is there)
};

} // namespace brulion::views::atr
