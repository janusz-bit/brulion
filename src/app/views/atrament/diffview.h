// DiffView — Code mode's diff drawn by Atrament (docs/ATRAMENT.md "The views in Atrament (M3)", step
// 10): GitDiffView.qml's rows — a hunk's header with its actions, "N unchanged lines", a unified or a
// split line — as a measured list. AtramentView's model-less kind "diff": the look's map brings the
// rows (CodeGit.diffRows: gitdiffrows.h's keys) and GitDiffView's state (split, wrap, the selected
// rows, the current match, the query, the hunks' actions the file allows). The rows are parsed where
// they enter (DiffRow::fromMap), again only when the list is another one.
//
// The view does nothing itself; it asks through `onAction(action, args)`:
//
//   "select" {row, extend}          a click on a line (Shift: extend), a touch's long press (extend)
//   "hunk"   {action, first, last}  a hunk's button: "stage", "discard", "revert" with the lines it
//                                   changes on the new side, "unstage" on the old side
//   "expand" {}                     a click on "N unchanged lines"
//   "escape" {}                     Esc
//   "find"   {}                     Ctrl+F
//
// Tab and Shift+Tab go through the hunks' buttons (a hunk out of view shown), Enter or Space presses
// the focused one; past the last (the first) the key is not the view's.
//
// Unified and not wrapped, the lines scroll sideways together (the wheel's x, Shift's vertical
// wheel, a bar under them; SidewaysScroll), their numbers staying.
// showRow(row) puts a row in the middle of the view (a match), revealRow(row) scrolls the least
// that shows it; currentRow() is the current match's row. For screen readers a list of rows: a
// unified line "Removed: …" / "Added: …" / the line, a split one "Before: %1. After: %2", a hunk
// its header and its buttons, "N unchanged lines" a button.
#pragma once

#include "partrecorder.h"
#include "sideways.h"
#include "ui/atrament.h"
#include "ui/measuredlist.h"

#include <QObject>
#include <QString>
#include <QVariantList>
#include <QVariantMap>

#include <array>
#include <functional>
#include <map>
#include <optional>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

namespace brulion::views::atr {

// A row's kind (gitdiffrows.h): a hunk's header, a line on both sides, one removed, one added, a
// removed line beside the one that replaced it (split), unchanged lines folded.
enum class DiffKind { Hunk, Equal, Delete, Insert, Change, Skip };

// A piece of a paired line: changed words or not.
struct DiffSeg {
    QString text;
    bool changed = false;
    static DiffSeg fromMap(const QVariantMap &seg); // {text, changed}
};

struct DiffRow {
    DiffKind kind = DiffKind::Equal;
    int hunk = -1;
    int oldNo = 0, newNo = 0;    // 1-based (0: none on that side)
    QString line;                // unified: the line; a hunk: its header
    QString leftLine, rightLine; // split
    std::vector<DiffSeg> segs, leftSegs, rightSegs;
    int hiddenLines = 0;                                      // a skip row's
    int oldFirst = 0, oldLast = 0, newFirst = 0, newLast = 0; // a hunk's lines on each side
    // From one of CodeGit.diffRows' maps (a kind not among gitdiffrows.h's: an equal line).
    static DiffRow fromMap(const QVariantMap &row);
};

// A line's text runs: the changed segments on `strong`, every occurrence of `query` (ignoring case)
// on `mark` — over the line's UTF-16 offsets. Pure (the view's and the tests').
std::vector<atrament::TextSpan> diffLineSpans(const QString &line, const std::vector<DiffSeg> &segs,
                                              const QString &query, atrament::Color strong, atrament::Color mark);

struct DiffLook {
    atrament::Color background = atrament::rgb(0xffffff);   // Theme.bgElevated
    atrament::Color text = atrament::rgb(0x1f2328);         // Theme.fg
    atrament::Color muted = atrament::rgb(0x6e7781);        // Theme.fgMuted
    atrament::Color faint = atrament::rgb(0x8c959f);        // Theme.fgFaint
    atrament::Color sunken = atrament::rgb(0xf0f2f4);       // Theme.bgSunken
    atrament::Color hover = atrament::rgba(0x8c959f1f);     // Theme.bgHover
    atrament::Color border = atrament::rgb(0xd0d7de);       // Theme.border: the split's hairline
    atrament::Color borderSubtle = atrament::rgb(0xeaeef2); // Theme.borderSubtle: above a hunk
    atrament::Color delBg = atrament::rgba(0xff818226);     // Theme.diffDelBg
    atrament::Color addBg = atrament::rgba(0x4ac26b26);     // Theme.diffAddBg
    atrament::Color delStrong = atrament::rgba(0xff818266); // Theme.diffDelStrong: changed words
    atrament::Color addStrong = atrament::rgba(0x4ac26b66); // Theme.diffAddStrong
    atrament::Color delFg = atrament::rgb(0xcf222e);        // Theme.diffDelFg: the − sign
    atrament::Color addFg = atrament::rgb(0x1a7f37);        // Theme.diffAddFg: the + sign
    atrament::Color mark = atrament::rgba(0xf2b33d66);      // Theme.mark: found text, the current match
    atrament::Color selection = atrament::rgba(0x3b5bdb59); // Theme.selection at the QML's 0.35
    atrament::Color focusRing = atrament::rgb(0x3b5bdb);    // Theme.focusRing: a hunk's button reached by Tab
    float textSize = 13;                                    // Theme.textSm: the lines
    float numberSize = 12;                                  // Theme.textXs + 1: numbers, a hunk's header
    float smallSize = 11;                                   // Theme.textXs: "N unchanged lines", buttons
    float lineHeight = 17;                                  // a line's: the mono font's height × 1.15 (GitDiffView's)
    float charWidth = 8;                                    // the mono font's "0"
    float iconSize = 14;                                    // Theme.iconSizeSm
    float radius = 8;                                       // Theme.radius: a button's
    float barHeight = 10;                                   // the sideways bar under the lines
    bool touch = false;                                     // Theme.touchUi: 44-px rows to press
    std::u16string uiFamily;
    std::u16string monoFamily; // Theme.fontMono
    // GitDiffView's state.
    bool split = false;
    bool wrap = true;
    int selFirst = -1, selLast = -1; // the selected rows (−1: none)
    int currentMatch = -1;           // the current match's row (−1: none)
    QString query;                   // found text marked (while finding)
    bool canStage = false, canUnstage = false, canDiscard = false, canRevert = false;
    QVariantList rows; // CodeGit.diffRows, parsed by the view when it is another list

    bool selects(int row) const { return selFirst >= 0 && row >= selFirst && row <= selLast; }
    // What the rows' heights depend on (besides the width): another one measures them again.
    auto layoutKey() const
    {
        return std::tuple(split, wrap, textSize, numberSize, smallSize, lineHeight, charWidth, touch, monoFamily);
    }
    // From AtramentView.viewLook: the colours and sizes by name, uiFamily, monoFamily, the state.
    static DiffLook fromMap(const QVariantMap &look);
};

class DiffView {
public:
    using Look = DiffLook;
    // A drawn row's parts: the row, its text (a split row's left half), a hunk's buttons.
    enum class Part { Row, Text, Stage, Unstage, Discard, Revert };
    static Part partNamed(const QString &name);

    // (`model`: none — AtramentView's model-less kind.)
    DiffView(atrament::Context<DiffView> &cx, QObject *model);
    DiffView(const DiffView &) = delete;
    DiffView &operator=(const DiffView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<DiffView> &cx);
    void setLook(DiffLook look, atrament::Context<DiffView> &cx);
    const DiffLook &look() const { return m_look; }
    const std::vector<DiffRow> &rows() const { return m_rows; }
    // How often the rows were parsed (a test's: a new selection does not parse them again).
    int parses() const { return m_parses; }

    std::function<void(const QString &action, const QVariantMap &args)> onAction;

    void showRow(int row, atrament::Context<DiffView> &cx);
    void revealRow(int row, atrament::Context<DiffView> &cx);
    int currentRow() const { return m_look.currentMatch; }
    std::optional<atrament::Rect> partBounds(int row, Part part) const { return m_parts.bounds(row, part); }

    // The numbers' gutter: five digits and a padding (GitDiffView's gutterWidth).
    float gutterWidth() const { return m_look.charWidth * 5 + 12; }
    // Unified and not wrapped, the lines scroll sideways together (their numbers staying): as wide
    // as both gutters, the sign, the widest unified line and the text's padding; the offset.
    float contentWidth() const;
    float scrollX() const { return m_sideways.offset(); }
    // (withFingerPan's: a finger's drag across the lines moves them sideways.)
    SidewaysScroll &sidewaysScroll() { return m_sideways; }
    void fingerPressed(const atrament::MouseDownEvent &e) { m_sideways.fingerDown(e); }
    void fingerMoved(const atrament::MouseMoveEvent &e, float slop) { m_sideways.fingerMove(e, slop); }

private:
    // A hunk's button: its part, words, the action it asks and the side whose lines it gives.
    struct HunkButton {
        Part part;
        const char *label;
        const char16_t *action;
        bool oldSide;
    };
    // The buttons the file allows, in their order.
    std::vector<HunkButton> hunkButtons() const;
    std::vector<std::pair<int, Part>> buttonOrder() const;
    // Tab / Shift+Tab: the next / previous hunk button (the row shown); false past the ends.
    bool tabKey(const atrament::KeyDownEvent &e, atrament::Window &window, atrament::Context<DiffView> &cx);
    const atrament::FocusHandle &buttonFocus(int row, Part part) const;
    atrament::AnyElement renderRow(std::size_t row);
    atrament::AnyElement hunkRow(int row, const DiffRow &d);
    atrament::AnyElement hunkButton(int row, Part part, const QString &label, const QString &action, int first,
                                    int last);
    atrament::AnyElement skipRow(int row, const DiffRow &d);
    atrament::AnyElement unifiedRow(int row, const DiffRow &d);
    atrament::AnyElement splitRow(int row, const DiffRow &d);
    atrament::AnyElement number(int n);
    atrament::AnyElement lineText(const QString &line, const std::vector<DiffSeg> &segs, atrament::Color strong);
    atrament::Div lineRow(int row);
    void scrollTo(int row, atrament::ListPosition position, atrament::Context<DiffView> &cx);
    std::pair<atrament::Color, atrament::Color> tints(int row, const DiffRow &d) const;
    QString rowName(const DiffRow &d) const;
    bool keyDown(const atrament::KeyDownEvent &e);
    void act(const QString &action, const QVariantMap &args) const;
    bool sideways() const { return !m_look.wrap && !m_look.split; }

    atrament::EntityId m_id;
    DiffLook m_look;
    std::vector<DiffRow> m_rows;
    atrament::RowHeights m_heights;
    atrament::ListHandle m_list;
    atrament::FocusHandle m_focus;
    int m_parses = 0;
    int m_columns = 0; // the widest unified line's
    SidewaysScroll m_sideways;
    // Each hunk row's buttons' focus (by row, then the part's place among Stage … Revert), made
    // with the rows.
    std::map<int, std::array<atrament::FocusHandle, 4>> m_buttonFocus;
    PartRecorder<Part> m_parts;
};

} // namespace brulion::views::atr
