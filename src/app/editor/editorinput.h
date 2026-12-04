// EditorInput — text and input-method helpers for the block editor's QML (singleton
// `EditorInput` of the module Brulion, registered in editorforeign.h).
//
//   const t = EditorInput.plainText(edit.textDocument)   // exact text, no-break spaces kept
//   EditorInput.commitPreedit(edit)                       // before Enter/Backspace/Tab/… handling
//
// Why: a QML TextEdit's `text` is QTextDocument::toPlainText(), which turns no-break spaces
// (U+00A0 — Polish typography keeps one-letter words like "w", "z", "i" on the line with them)
// into spaces and U+2028 into line feeds; editing a block must not rewrite its other characters.
// And keys the editor handles itself arrive while an input method may still be composing a word
// (Android keyboards compose every word as preedit text, outside `text` and `cursorPosition`):
// splitting or merging blocks then would lose or misplace that word, so it is committed first.
//
// sendKey() / sendInputMethod() deliver real key and input-method events (the playground's
// self test `brulion --editor --editor-script selftest` drives the editor with them).
#pragma once

#include <QObject>
#include <QString>
#include <QVariantList>

class QQuickItem;
class QQuickTextDocument;
class QTextDocument;

namespace brulion::editor {

/// The exact plain text of a QTextDocument (EditorInput::plainText()); "" for null.
QString documentPlainText(const QTextDocument *document);
/// A QTextDocument's paragraph separators and frame markers in `text` (its raw text, or a part of
/// it: QTextCursor::selectedText()) turned into "\n", in place.
void mapDocumentSeparators(QString &text);

class EditorInput : public QObject {
    Q_OBJECT
    /// Blocks' rendered text drawn by RenderedTextItem instead of rich text (environment
    /// BRULION_TEXT_ITEM=1; off by default: docs/UI.md "Rendered text without rich text"). On with
    /// journalDayItem too: a day's rows draw their text as the day item did.
    Q_PROPERTY(bool textItem READ textItem CONSTANT FINAL)
    /// A page's blocks shown by one PageItem instead of a ListView of delegates (environment
    /// BRULION_PAGE_ITEM=1; off by default: docs/UI.md "One item per page (Z10 stage C)").
    Q_PROPERTY(bool pageItem READ pageItem CONSTANT FINAL)
    /// A journal day that is not edited drawn by one JournalDayItem instead of a BlockDelegate per
    /// block (environment BRULION_JOURNAL_DAY_ITEM=1; off by default: docs/UI.md "A journal day as
    /// one item").
    Q_PROPERTY(bool journalDayItem READ journalDayItem CONSTANT FINAL)

public:
    explicit EditorInput(QObject *parent = nullptr);

    static bool textItem();
    static bool pageItem();
    static bool journalDayItem();

    /// The exact plain text of a TextEdit's document: paragraph separators become "\n", every
    /// other character (no-break spaces, U+2028) is kept. "" for null.
    Q_INVOKABLE QString plainText(QQuickTextDocument *document) const;

    /// Commit the input method's pending composition (preedit) of `item` (a TextEdit with the
    /// keyboard) into its text: asks the platform input context, and commits the preedit itself
    /// when no input context took it (some keyboards, headless runs). Returns true when there
    /// was a composition.
    Q_INVOKABLE bool commitPreedit(QQuickItem *item) const;

    /// `root` or an item inside it that is shown and enabled takes typed text (a text field, an
    /// editable TextEdit: Qt's ItemAcceptsInputMethod) — a dialog one types in (BDialog.textEntry).
    Q_INVOKABLE bool takesText(QQuickItem *root) const;

    /// `ranges` [{ from, to }] (ascending, not overlapping) of a TextEdit's document replaced by
    /// `replacement` as one step of its undo history (source mode's Replace all).
    Q_INVOKABLE void replaceRanges(QQuickTextDocument *document, const QVariantList &ranges,
                                   const QString &replacement) const;
    /// [from, to) replaced by `replacement` the same way (the AI in the editor's change in source mode).
    Q_INVOKABLE void replaceRange(QQuickTextDocument *document, int from, int to, const QString &replacement) const;

    /// The keyboard modifiers (Qt.KeyboardModifiers) of the input event being handled — a click's
    /// Shift for handlers whose signal does not carry it (a frame's, a bullet's tap).
    Q_INVOKABLE int keyboardModifiers() const;

    /// Where `after` differs from `before` as one replaced range: [from, endAfter, endBefore] —
    /// the common start and end left out (TextDelta::between). The inline editor reads a typed
    /// text from it (a text with a line break in it splits the block).
    Q_INVOKABLE QList<int> changedRange(const QString &before, const QString &after) const;
    /// Where a block id at the end of `text` (` ^budget1` on its last line) begins — the blank
    /// before the caret —, -1 without one. The inline editor keeps the caret before it, so text
    /// typed at the block's end never lands after the id (docs/UI.md "The block editor").
    Q_INVOKABLE int trailingBlockIdFrom(const QString &text) const;

    /// The number of child items of `item` and the one at `index` in their stacking order
    /// (QQuickItem::childItems(); 0 / null for a null item or an index out of range): compiled
    /// QML cannot read an Item's `children` list.
    Q_INVOKABLE int childCount(QQuickItem *item) const;
    Q_INVOKABLE QQuickItem *childAt(QQuickItem *item, int index) const;

    // --- Drivers for tests -------------------------------------------------------------------
    /// Press and release `key` (Qt::Key) with `modifiers` (Qt::KeyboardModifiers) and `text` in
    /// the window of `item`, delivered like a real key to the window's focus item.
    Q_INVOKABLE void sendKey(QQuickItem *item, int key, int modifiers = 0, const QString &text = QString()) const;
    /// An input-method event to `item`: composing text `preedit` (caret at its end) and/or the
    /// committed text `commit`.
    Q_INVOKABLE void sendInputMethod(QQuickItem *item, const QString &preedit, const QString &commit = QString()) const;
    /// An input method's selection to `item` (Qt's Android input context after a long press, or
    /// its handles dragged: QAndroidInputContext::longPress): a Selection attribute from `start`,
    /// `length` long (negative: back from it — the caret before the anchor).
    Q_INVOKABLE void sendInputMethodSelection(QQuickItem *item, int start, int length) const;
    /// What `item` tells an input method (Qt::InputMethodQuery `query`): the self-tests' look at
    /// what the keyboard sees of an item that is no TextEdit (the page drawn by Atrament).
    Q_INVOKABLE QVariant inputMethodQuery(QQuickItem *item, int query) const;
};

} // namespace brulion::editor
