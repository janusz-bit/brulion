// PaletteView — the command palette's content drawn by Atrament (docs/ATRAMENT.md "The views in
// Atrament (M3)", step 12, the shell's slice 4): BPalette's search row, its results, its empty state
// and the keys' hints, for both of its users — Ctrl K's BCommandPalette and Ctrl O's
// BQuickSwitcher. The popup stays QML (its scrim, place, transitions, Escape and a press outside
// closing it); the rows are BPalette's PaletteFilter's, given as the view's model, the query and
// the current row the host's (its look's `query` and `current`).
//
// The field keeps its window's focus (the item's keys and input method are its own). The view does
// nothing itself; it asks through `onAction(action, args)`:
//
//   "query"    {text}  what the field holds, when it changed (not while a word is composed)
//   "current"  {row}   ↑ ↓ (wrapping), Page Up / Page Down, Ctrl+N / Ctrl+J, Ctrl+P / Ctrl+K, the
//                      pointer over a row
//   "activate" {row}   Enter (the current row), a click
//   "close"            the back button (full screen)
//
// Its height is its content's, told through `onContentHeight`: the search row, the list's whole
// rows up to the look's `listRoom`, the empty state, the hints. For screen readers the field a text
// input named by the placeholder, the results a list (the look's `label`) of list items named by
// their title and subtitle (a shortcut their description), the current one selected.
//
// The look's `newLook` ("Nowy wygląd", docs/REDESIGN.md "Search and the palette") draws the remake:
// the rows grouped under their `group` with its count, two-line rows, the current row's Enter cap.
#pragma once

#include "lookmap.h"
#include "partrecorder.h"
#include "ui/atrament.h"
#include "ui/textinput.h"

#include <QPointer>
#include <QString>
#include <QVariantMap>

#include <functional>
#include <optional>
#include <vector>

namespace brulion::ui {
class PaletteFilter;
}

namespace brulion::views::atr {

// A row of the filter's `rows` (PaletteFilter: BListItem's names).
struct PaletteRow {
    QString title, subtitle, icon, emoji;
    QString group;             // its group's name (the new look's heads: "Strony", "Polecenia")
    std::vector<QString> keys; // its shortcut's keys ("Ctrl+K": Ctrl, K)
    std::vector<int> matches;  // the title's matched characters
    static PaletteRow fromMap(const QVariantMap &row);
};

// BPalette's look: the theme's tokens, its colour roles, its sizes and words by name.
struct PaletteLook {
    ThemeTokens tokens;
    atrament::Color text = atrament::rgb(0x1f2328);        // Theme.fg
    atrament::Color muted = atrament::rgb(0x6e7781);       // Theme.fgMuted
    atrament::Color faint = atrament::rgb(0x8c959f);       // Theme.fgFaint
    atrament::Color mark = atrament::rgb(0x0969da);        // the matched characters: Theme.palette.link
    atrament::Color selected = atrament::rgba(0x0969da26); // the current row: Theme.bgSelected
    atrament::Color hover = atrament::rgba(0x8c959f1f);    // Theme.bgHover
    atrament::Color pressed = atrament::rgba(0x1f23281a);  // Theme.bgPressed
    atrament::Color border = atrament::rgb(0xd0d7de);      // the hairlines: Theme.border
    atrament::Color caret = atrament::rgb(0x0969da);
    atrament::Color selection = atrament::rgba(0x0969da40);
    atrament::Color keyFill = atrament::rgb(0xffffff);  // BKbd's cap: Theme.bgElevated
    atrament::Color keyFrame = atrament::rgb(0xd0d7de); // Theme.borderStrong
    atrament::Color keyText = atrament::rgb(0x6e7781);  // Theme.fgMuted
    atrament::Color accent = atrament::rgb(0x0969da);   // the new look's current row's icon: Theme.accentText
    atrament::Color sunken = atrament::rgb(0xf0f2f4);   // the new look's hints' layer: Theme.bgSunken
    float fieldHeight = 52;                             // the search row (56 on touch screens)
    float listRoom = 420;        // the most the list takes (the popup's own limits less its chrome)
    float rowHeight = 34;        // Theme.listItemHeight
    float rowHeightTwoLine = 48; // Theme.listItemHeightTwoLine
    float hintsHeight = 34;
    float panelRadius = 0; // the popup's corners (the new look's hints round theirs inside them)
    QString placeholder, emptyTitle, emptyDescription;
    QString label;      // the results' name ("Results")
    QString query;      // the host's query (put into the field when it differs, never told back)
    QString closeLabel; // the back button's ("Close")
    QString hintNavigate, hintOpen, hintClose, hintCommands;
    QString scope;                  // the new look's field end ("Strony, bloki i polecenia")
    QString group;                  // the group of a row without its own (the callers': "Polecenia")
    std::vector<QString> scopeKeys; // its key ("Ctrl", "K")
    int current = 0;
    bool fullScreen = false;    // compact: the whole window, a back button, two-line rows
    bool newLook = false;       // "Nowy wygląd"
    bool fieldAtBottom = false; // the new look on a phone: the field above the keyboard
    static PaletteLook fromMap(const QVariantMap &look);
};

class PaletteView {
public:
    using Look = PaletteLook;
    enum class Part { Row, Field, Clear, Back };
    static Part partNamed(const QString &name);

    PaletteView(atrament::Context<PaletteView> &cx, ui::PaletteFilter *filter);
    ~PaletteView();
    PaletteView(const PaletteView &) = delete;
    PaletteView &operator=(const PaletteView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<PaletteView> &cx);
    void setLook(PaletteLook look, atrament::Context<PaletteView> &cx);
    const PaletteLook &look() const { return m_look; }
    const atrament::Entity<atrament::TextInput> &input() const { return m_input; }
    std::function<void(const QString &action, const QVariantMap &args)> onAction;
    std::function<void(float height)> onContentHeight;

    // AtramentView's: the current row; a row by its index (Part::Row), the field's parts (row 0).
    int currentRow() const { return m_look.current; }
    void revealRow(int row, atrament::Context<PaletteView> &cx);
    std::optional<atrament::Rect> partBounds(int row, Part part) const { return m_parts.bounds(row, part); }

    // The list's height: all its rows when they fit the room, else the whole rows that do (one at
    // least), with its margins; none without rows.
    float listHeight() const;

private:
    void rowsChanged(atrament::Context<PaletteView> &cx);
    void textChanged(atrament::Context<PaletteView> &cx);
    bool keyDown(const atrament::Keystroke &k, atrament::Context<PaletteView> &cx);
    void setText(const QString &text, atrament::Context<PaletteView> &cx);
    void act(const QString &action, const QVariantMap &args) const;
    void tellHeight(float height);
    float rowHeight(const PaletteRow &row) const;
    const QString &groupOf(const PaletteRow &row) const;
    bool startsGroup(std::size_t index) const;
    int groupSize(std::size_t from) const;
    float rowRoom(std::size_t index) const;
    int rowsPerPage() const;

    atrament::AnyElement searchRow(atrament::Window &window, atrament::Context<PaletteView> &cx);
    atrament::AnyElement results();
    atrament::AnyElement rowElement(int index, const PaletteRow &row);
    atrament::AnyElement rowIcon(const PaletteRow &row, bool current) const;
    std::vector<QString> rowKeys(const PaletteRow &row, bool current) const;
    atrament::Div pointerOn(atrament::Div &&row, int index) const;
    atrament::AnyElement rowWords(const PaletteRow &row, bool current) const;
    atrament::AnyElement groupHead(const QString &group, int count) const;
    atrament::AnyElement empty() const;
    atrament::AnyElement hints() const;
    atrament::AnyElement sunkenLayer() const;
    atrament::AnyElement iconButton(const QString &icon, const QString &name, Part part, const char16_t *action);

    atrament::EntityId m_id;
    QPointer<ui::PaletteFilter> m_filter;
    std::vector<PaletteRow> m_rows;
    QMetaObject::Connection m_rowsChanged;
    atrament::Entity<atrament::TextInput> m_input;
    atrament::Subscription m_changed;
    atrament::ScrollHandle m_scroll;
    PaletteLook m_look;
    QString m_told; // the text last told or given (no echo)
    float m_toldHeight = -1;
    PartRecorder<Part> m_parts;
};

} // namespace brulion::views::atr
