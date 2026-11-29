// CodeLinesView — Code mode's file view drawn by Atrament (docs/ATRAMENT.md "The views in Atrament
// (M3)", step 7): CodeFileView.qml's lines of a model with CodeFileDocument's roles, read by name
// (`number`, `text`, `segments`: maps of text, colour, matched; its `maxColumns` property) — so a
// test's QStandardItemModel is one. A uniform list of lines of the look's line height: each line's
// number right-aligned in a gutter that stays at the view's left edge while the lines scroll
// sideways together (scrollX: the wheel's x, setScrollX, a bar under the lines), its text in its
// segments' colours (a match bold), the marked line and the selected lines (their numbers too)
// tinted.
//
// The selection and the marked line are CodeFileView's (one writer: its selFrom, selTo and
// markedLine come with the look, so the panel's clearSelection() reaches the view too); the view
// asks for changes through `onAction(action, args)`:
//
//   "select" {line, extend}      a click on a line (Shift: extend), a press on its number, the line a
//                                drag over the numbers reaches (extend)
//   "menu"   {line, x, y}        a right-click on a line (CodeFileView selects it unless selected)
//   "clear"  {}                  Esc over a selection
//   "copy"   {}                  Ctrl+C over a selection
//   "find"   {}                  Ctrl+F
//
// showRow(row) puts line row + 1 in the middle of the view (−1: the start); revealRow(row) puts it
// at the top; currentRow() is the first line in view. For screen readers a list of lines, each
// named by its number and text.
#pragma once

#include "lookmap.h"
#include "partrecorder.h"
#include "ui/atrament.h"

#include <QAbstractItemModel>
#include <QHash>
#include <QPointer>
#include <QString>
#include <QVariantMap>

#include <functional>
#include <optional>
#include <string>

namespace brulion::views::atr {

// CodeFileView.qml's look (Theme).
struct CodeLinesLook {
    atrament::Color background = atrament::rgb(0xffffff);   // Theme.bg
    atrament::Color text = atrament::rgb(0x1f2328);         // Theme.fg: the text, a marked or selected line's number
    atrament::Color faint = atrament::rgb(0x8c959f);        // Theme.fgFaint: the other numbers
    atrament::Color gutter = atrament::rgb(0xf0f2f4);       // Theme.bgSunken
    atrament::Color selection = atrament::rgba(0x3b5bdb33); // Theme.selection
    atrament::Color mark = atrament::rgba(0xf2b33d40);      // Theme.mark
    float textSize = 13;                                    // Theme.textSm
    float lineHeight = 18;                                  // ceil(the mono font's height × 1.35)
    float charWidth = 8;                                    // the mono font's "0"
    float padding = 8;                                      // Theme.space2
    float barHeight = 10;                                   // the sideways bar under the lines
    std::u16string uiFamily;
    std::u16string monoFamily; // Theme.fontMono
    // CodeFileView's state: the selected lines (from 1, either way round; 0: none), the marked one.
    int selFrom = 0, selTo = 0, marked = 0;
    int selectionFirst() const { return std::min(selFrom, selTo); }
    int selectionLast() const { return std::max(selFrom, selTo); }
    bool selects(int line) const { return selectionFirst() > 0 && line >= selectionFirst() && line <= selectionLast(); }

    // From AtramentView.viewLook: the fields by name, monoFamily and the state too.
    static CodeLinesLook fromMap(const QVariantMap &look);
};

class CodeLinesView {
public:
    using Look = CodeLinesLook;
    // A drawn line's parts: the line, its number's gutter, its text.
    enum class Part { Line, Number, Text };
    static Part partNamed(const QString &name);

    CodeLinesView(atrament::Context<CodeLinesView> &cx, QAbstractItemModel *model);
    ~CodeLinesView();
    CodeLinesView(const CodeLinesView &) = delete;
    CodeLinesView &operator=(const CodeLinesView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<CodeLinesView> &cx);
    void setLook(CodeLinesLook look, atrament::Context<CodeLinesView> &cx);

    std::function<void(const QString &action, const QVariantMap &args)> onAction;

    void showRow(int row, atrament::Context<CodeLinesView> &cx);
    void revealRow(int row, atrament::Context<CodeLinesView> &cx);
    int currentRow() const;

    // The lines' width: the gutter, a padding, the longest line's columns and two more; the gutter's
    // (the digits of the last number, at least two, and a padding on each side).
    float contentWidth() const;
    float gutterWidth() const;
    float scrollX() const { return m_scrollX; }
    void setScrollX(float x, atrament::Context<CodeLinesView> &cx);

    std::optional<atrament::Rect> partBounds(int row, Part part) const { return m_parts.bounds(row, part); }
    int drawnRows() const { return m_parts.rows(); }

private:
    atrament::AnyElement renderLine(std::size_t row);
    atrament::AnyElement gutter(int row, int line, bool strong, atrament::Color fill);
    atrament::AnyElement lineText(int row, const QVariantList &segments);
    atrament::AnyElement bar();
    atrament::AnyElement linesArea();
    void laidOut(atrament::Rect lines, atrament::Window &window);
    void wheel(const atrament::ScrollWheelEvent &e, atrament::Context<CodeLinesView> &cx);
    void mouseMoved(const atrament::MouseMoveEvent &e);
    void syncBar(atrament::Window &window);
    float clampX(float x) const;
    atrament::AnyElement tracker(int row, Part part) { return m_parts.tracker(row, part, part == Part::Line); }
    bool keyDown(const atrament::KeyDownEvent &e);
    void dragTo(float y);
    void act(const QString &action, const QVariantMap &args) const;
    int lineCount() const;
    int roleOf(const char *name) const { return m_roles.value(QByteArray(name), -1); }

    QPointer<QAbstractItemModel> m_model;
    atrament::EntityId m_id;
    QHash<QByteArray, int> m_roles;
    std::vector<QMetaObject::Connection> m_connections;
    CodeLinesLook m_look;
    atrament::ScrollHandle m_scroll;
    atrament::ScrollHandle m_barScroll;
    atrament::FocusHandle m_focus;
    float m_scrollX = 0;
    float m_barX = 0; // the bar's offset as last synced with m_scrollX (a drag moves it)
    float m_viewWidth = 0;
    float m_listTop = 0;
    bool m_dragging = false;
    int m_dragLine = 0; // the line a drag over the numbers last asked for
    // A scroll asked for before the lines were laid out: applied once they are (in their prepaint).
    std::optional<float> m_pendingY;
    PartRecorder<Part> m_parts;
};

} // namespace brulion::views::atr
