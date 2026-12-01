// PagesView — All pages drawn by Atrament (docs/ATRAMENT.md "The views in Atrament (M3)", All pages):
// the rows of a PageListModel (src/app/content/pagelistmodel.h: read through its roles, so any model
// with them is one — the tests' QStandardItemModel) in a measured list, in place of AllPagesView.qml's
// ListView of its delegates. Wide (`wide`), a page is a row of columns: its icon and title (a daily
// note's date in words: `formatDate`) with the filter's matched characters in the accent and bold, its
// folder, its last change, its backlinks ("–" for none) and its tags; narrow, its title over one line
// of details ("Projekty · today 09:12 · 3 links · #remont"). The folder's subfolders (the look's
// `folders`: {path, name, pages}; the journals folder's icon a calendar) are the list's header, under
// "Folders", scrolling with the pages.
//
// The view does nothing itself: what a row asks goes to `onAction(action, args)`, which
// AllPagesView.qml answers with what its delegates do:
//
//   "open"       {row, modifiers}       a click (Ctrl: a new tab, OpenIn.clickTarget)
//   "open"       {row, target: "tab"}   a middle click
//   "open"       {row, newPane}         Enter (Ctrl+Enter: the side panel) on the current page
//   "menu"       {row, x, y}            a right click, a finger held (the row's menu at x, y)
//   "folder"     {path}                 a subfolder clicked
//   "folderMenu" {path, x, y}           a right click or a finger held on one
//   "up"                                ↑ on the first page (the keyboard back to the filter)
//
// Keys while it has the focus: ↑ / ↓ move the current page (highlighted, kept in view).
#pragma once

#include "listcursor.h"
#include "partrecorder.h"
#include "ui/atrament.h"

#include <QPointer>
#include <QString>
#include <QStringList>
#include <QVariantList>
#include <QVariantMap>

#include <functional>
#include <optional>
#include <string>

namespace brulion::views::atr {

// `folder` (a vault path) as shown: its first segment named by `names` where it has a name there
// (the notebook's own folders in the interface's language), the rest as it is. Pure.
QString shownFolder(const QString &folder, const QVariantMap &names);
// The notebook's own folders in the interface's language, as the sidebar names them (ShellSidebar):
// "templates", and "journals" while the journals folder (`journalsFolder`, "" for the default) has
// that default name — the `names` of shownFolder() for the new look's views.
QVariantMap systemFolderNames(const QString &journalsFolder);

// AllPagesView.qml's look (Theme), its layout and the folder's subfolders.
struct PagesLook {
    atrament::Color background = atrament::rgb(0xffffff);
    atrament::Color text = atrament::rgb(0x1f2328);
    atrament::Color muted = atrament::rgb(0x6e7781);
    atrament::Color faint = atrament::rgb(0x8c959f);
    atrament::Color match = atrament::rgb(0x3b5bdb);       // Theme.accentText
    atrament::Color tag = atrament::rgb(0x3b5bdb);         // Theme.tagFg
    atrament::Color hover = atrament::rgba(0x8c959f1a);    // Theme.bgHover
    atrament::Color selected = atrament::rgba(0x3b5bdb1f); // Theme.bgSelected
    atrament::Color pressed = atrament::rgba(0x1f23281a);  // Theme.bgPressed
    atrament::Color divider = atrament::rgba(0x8c959f33);  // Theme.borderSubtle
    float textSize = 14;         // Theme.textBase
    float largeSize = 15;        // a narrow row's title (Theme.textMd)
    float smallSize = 12;        // details, captions
    float rowHeight = 44;        // Theme.listItemHeight
    float rowHeightTwoLine = 60; // Theme.listItemHeightTwoLine
    float sideMargin = 24;       // AllPagesView.rowMargin
    float radius = 10;
    float bottomMargin = 24; // room under the last page (a phone's floating bottom bar over it)
    bool wide = true;
    QVariantList folders; // the folder's subfolders: {path, name, pages}
    QString journalsFolder; // its subfolder's icon a calendar
    // The new look: the notebook's own folders by their path in the interface's language
    // ({"journals": "Dziennik", "templates": "Szablony"}; empty: shown as they are).
    QVariantMap folderNames;
    std::u16string uiFamily;
    // The new look (Theme.newLook; DESIGN.md "Rows (menu-sheet style)", docs/REDESIGN.md "Screens →
    // All pages"): the last change and the counts in meta (ink faint, its size and font), a page's
    // last change at its title's line's end when narrow, no line under each row but one between the
    // folders and the pages, a folder's count without its pill; off, the fields below are not read.
    bool newLook = false;
    float metaSize = 11;       // Theme.textXs
    std::u16string metaFamily; // Theme.fontMono

    // From AtramentView.viewLook: its fields by name (the colours, the sizes, wide, folders,
    // journalsFolder, folderNames, uiFamily; `systemFolders`: folderNames are systemFolderNames();
    // the new look's newLook, metaSize, metaFamily).
    static PagesLook fromMap(const QVariantMap &look);
};

class PagesView {
public:
    using Look = PagesLook;
    enum class Part { Row, Title, Folder, Modified, Backlinks, Tags };
    // A part by its name ("title", "folder", "modified", "backlinks", "tags"; anything else: the row).
    static Part partNamed(const QString &name);

    PagesView(atrament::Context<PagesView> &cx, QAbstractItemModel *model);
    ~PagesView();
    PagesView(const PagesView &) = delete;
    PagesView &operator=(const PagesView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<PagesView> &cx);
    void setLook(PagesLook look, atrament::Context<PagesView> &cx);
    const PagesLook &look() const { return m_look; }

    std::function<void(const QString &action, const QVariantMap &args)> onAction;
    // A daily note's date ("YYYY-MM-DD") in words (DatesHelper.formatLong); unset: as it is.
    std::function<QString(const QString &date)> formatDate;

    // The current page (highlighted; ↑ / ↓, the filter's ↓), shown in the next frame.
    void revealRow(int row, atrament::Context<PagesView> &cx);
    int currentRow() const { return m_cursor.current; }
    atrament::FocusHandle focusHandle() const { return m_focus; }
    std::optional<atrament::Rect> partBounds(int row, Part part) const { return m_parts.bounds(row, part); }
    int drawnRows() const { return m_parts.rows(); }

    // A page as the model's roles give it.
    struct RowData {
        QString path, title, folder, modified, journalDate;
        QStringList tags;
        QVariantList titleMatches;
        int backlinks = 0;
    };
    RowData rowData(int row) const;
    // "#a #b" of a page's tags.
    static QString tagsText(const QStringList &tags);
    // A narrow row's details: the folder, the change (unless `withChange` is off: the new look's at
    // the title's line), "N links", the tags, the empty ones left out.
    static QString detailsText(const RowData &d, const QVariantMap &folderNames = {}, bool withChange = true);

private:
    atrament::AnyElement renderRow(std::size_t row);
    atrament::AnyElement wideColumns(int row, const RowData &d, atrament::Color match);
    atrament::AnyElement narrowLines(int row, const RowData &d, atrament::Color match);
    atrament::AnyElement titleLine(int row, const RowData &d, atrament::Color match, float size, bool icon);
    atrament::AnyElement column(int row, Part part, float width, const QString &text, atrament::Color colour,
                                bool alignRight = false, bool inMeta = false);
    atrament::Div meta(atrament::Div &&e) const;
    atrament::AnyElement newLookTitleLine(int row, const RowData &d, atrament::Color match);
    atrament::AnyElement folderCount(int pages) const;
    atrament::AnyElement folders();
    atrament::AnyElement folderRow(const QVariantMap &folder);
    atrament::AnyElement tracker(int row, Part part) { return m_parts.tracker(row, part, part == Part::Row); }
    atrament::Div rowActions(atrament::Div &&line, int r) const;
    bool underlined(bool current) const;
    bool keyDown(const atrament::KeyDownEvent &e, atrament::Context<PagesView> &cx);
    bool openCurrent(const atrament::Modifiers &m) const;
    void act(const QString &action, const QVariantMap &args) const;

    PagesLook m_look;
    ListCursor m_cursor;
    atrament::FocusHandle m_focus;
    PartRecorder<Part> m_parts;
    float m_width = 0; // the list's, last frame (the columns' widths)
};

} // namespace brulion::views::atr
