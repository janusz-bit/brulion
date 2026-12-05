pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// InlineEditor — the TextEdit of a block being edited: raw Markdown (the block's `editText`:
// without the task marker / fence lines the delegate draws itself), MarkdownHighlighter, the
// fixed line height of the rendered text, keys handled by BlockEditor.handleEditorKey, typing
// forwarded to PageController.setEditText (one undo step per block), autocomplete triggers.
//
// Text blocks create it while editing (BlockText); code-like blocks keep a `persistent` one that
// is read-only while the block is not edited, so nothing moves when editing starts.
// Android keyboards may commit a line break as text instead of a key press: in single-line
// blocks it splits the block like Enter.
// Vim keys (docs/UI.md "Vim mode"): in normal and visual mode the text is read-only (keys are
// BlockEditor.vimSession's commands), a block caret stands on the character, Vim's visual selection
// is the text's selection (BlockEditor.vimSelection…).
// The text is read with EditorInput.plainText(), not `text`: TextEdit.text turns no-break spaces
// and U+2028 into spaces / line feeds, and the block must keep every character it had (so do
// Ctrl+C / Ctrl+X: BlockEditor.copyEditSelection). The selection stays shown while a menu or a
// dialog has the keyboard; a right-click (mouse, touchpad, stylus) opens Cut / Copy / Paste /
// Select all (BlockEditor.openTextMenu), with the spelling's corrections at its top on a word
// marked as misspelled; on touch UIs a tap on such a word opens only those (docs/UI.md "Spell
// checking"). Spell checking (SpellCheck) runs in the edited prose of text blocks, headings and
// quotes — not in code, calculations or queries ("code" highlighting).
// A ⏰ / ⏰! reminder stays a chip while its block is edited (MarkdownHighlighter.reminderChips: a
// pill in the rendered chip's colours showing its words — "⏰ jutro 18:00" — while the text keeps
// the token as written): a click or a tap on it opens the reminder dialog — date, time, alarm,
// repeat — as on the rendered chip, without moving the caret; a right-click or a long press its
// menu (BlockEditor.openReminderMenuInText: snooze, change, remove). The caret goes over a chip as
// one unit: Left / Right step over it, Backspace / Delete remove it whole, a selection takes it
// whole, a caret put inside it (a click, Up / Down) goes to its end (chipKey(), chipSnap()).
TextEdit {
    id: edit

    final property BlockDelegate block
    final property BlockEditor editor: block ? block.editor : null
    // (final, also the bindings: BlockEditor and the popups look them up through a typed `edit`.)
    final property int row: block ? block.index : -1
    final property bool active: block !== null && block.editing
    /// Stays alive (read-only) while the block is not edited.
    final property bool persistent: false
    final property real lineHeightPx: 0
    /// Enter inserts a line break (code, quotes) instead of splitting the block.
    final property bool multiline: false
    /// Inserted after a line break (quotes: "> ").
    property string continuation: ""
    /// Autocomplete popup for links, tags, slash commands, dates.
    final property bool completions: !multiline || continuation !== ""
    /// cursorRectangle, typed for the editor (TextEdit's own cannot be looked into from there).
    final property rect caretRect: cursorRectangle
    property string highlightMode: "inline"
    /// The code's language in "code" mode (a fence's info string): "luau" / "lua" colour Luau.
    property string highlightLanguage: ""
    property string placeholderText
    /// Misspelled words are underlined while the block is edited.
    readonly property bool spellChecked: active && highlightMode !== "code" && SpellCheck.active && edit.languageChecked
    /// The note's language (its `lang` property) is one the checker has: a note in another language
    /// is not underlined word by word (docs/UI.md "Spell checking").
    readonly property bool languageChecked: editor === null || editor.controller === null
                                            || (SpellCheck.languages.length >= 0
                                                && SpellCheck.checksLanguage(editor.controller.noteLanguage))
    /// Vim's normal / visual mode (docs/UI.md "Vim mode"): keys are commands, the text takes no
    /// typing (no input method either), the caret is a block over its character.
    readonly property bool vimCommands: active && editor !== null && editor.vimCommands
    /// The block caret: the character at the caret (a space's width at a line's end); set by
    /// updateVimCaret() when the caret, the text or the mode change (a binding would read what it
    /// writes).
    property rect vimCaretBox
    property rect box
    property rect nextBox
    function updateVimCaret(): void {
        if (!vimCommands)
            return
        edit.box = positionToRectangle(cursorPosition)
        let w = tabMetrics.averageCharacterWidth
        if (cursorPosition < length) {
            edit.nextBox = positionToRectangle(cursorPosition + 1)
            if (Math.abs(edit.nextBox.y - edit.box.y) < 1 && edit.nextBox.x > edit.box.x)
                w = edit.nextBox.x - edit.box.x
        }
        vimCaretBox = Qt.rect(edit.box.x, edit.box.y, Math.max(2, w), edit.box.height)
    }
    onContentWidthChanged: updateVimCaret()
    /// Vim's visual selection here: [anchor → cursor) of the text.
    function vimSelect(): void {
        if (!editor || editor.vimSelectionRow !== row || !active)
            return
        cursorPosition = Math.min(editor.vimSelectionAnchor, length)
        moveCursorSelection(Math.min(editor.vimSelectionCursor, length), TextEdit.SelectCharacters)
    }

    // Until the initial text is in place, textChanged (TextEdit also reports formatting-only
    // changes) is ignored. lastText: the exact text last synchronised with the controller.
    property bool syncing: true
    property bool completed: false
    property string lastText: ""
    property bool softBreak: false
    readonly property color noColor: "transparent"
    /// A reminder chip's pill reaches this far beyond its text on each side.
    readonly property real chipPadding: 2
    readonly property string modelText: block ? block.rowData.editText : ""

    textFormat: TextEdit.PlainText
    wrapMode: TextEdit.Wrap
    tabStopDistance: tabMetrics.advanceWidth("    ")
    readOnly: !active || vimReadOnly
    /// vimCommands, switched with the caret kept: a TextEdit puts its caret at the end whenever
    /// readOnly changes (QQuickTextEdit::setReadOnly).
    property bool vimReadOnly: false
    onVimCommandsChanged: {
        const caret = cursorPosition
        const wasSyncing = syncing
        syncing = true
        vimReadOnly = vimCommands
        cursorPosition = Math.min(caret, length)
        syncing = wasSyncing
        updateVimCaret()
    }
    selectByMouse: active
    activeFocusOnPress: active
    // The selected text stays while a menu or dialog has the keyboard (the block is still edited;
    // editing ends deselect it, onActiveChanged).
    persistentSelection: active
    color: Theme.fg
    // While the find bar finds, the selection is its current match: the strong amber of the
    // matches' tint (Theme.markStrong), not the selection's blue (UX benchmark round 7, `search`).
    selectionColor: edit.editor && edit.editor.find !== null && edit.editor.find.appliedQuery !== ""
                    ? edit.editor.findCurrentColor : Theme.selection
    selectedTextColor: Theme.selectionFg
    Accessible.role: Accessible.EditableText
    Accessible.name: qsTr("Block text")

    FontMetrics { id: tabMetrics; font: edit.font }

    MarkdownHighlighter {
        id: highlighter
        textDocument: edit.textDocument
        palette: edit.editor ? edit.editor.highlighterPalette : ({})
        mode: edit.highlightMode
        language: edit.highlightLanguage
        monoFamily: Theme.fontMono
        lineHeight: edit.lineHeightPx
        readonly property NoteFind find: edit.editor ? edit.editor.find : null
        findQuery: find ? find.appliedQuery : ""
        findMatchCase: find ? find.matchCase : false
        findMatchDiacritics: find ? find.matchDiacritics : false
        findWholeWord: find ? find.wholeWord : false
        findColor: edit.editor ? edit.editor.findHitColor : edit.noColor
        spellCheck: edit.spellChecked ? SpellCheck : null
        spellCaret: edit.spellChecked ? edit.cursorPosition : -1
        spellColor: Theme.danger
        reminderChips: edit.active && edit.highlightMode === "inline"
        chipLocale: DatesHelper.locale
        chipToday: edit.editor && edit.editor.controller ? edit.editor.controller.todayDate : ""
    }

    // The reminder chips: their pills under the text, and over it what a click on one does.
    ReminderChipPills {
        highlighter: highlighter
        padding: edit.chipPadding
    }
    ReminderChipAreas {
        id: chips
        target: edit
        highlighter: highlighter
        padding: edit.chipPadding
        textFont: edit.font
        active: edit.active
        vimCommands: edit.vimCommands
        onActivated: (from, to) => edit.editor.editReminderInText(edit.row, from, to)
        onMenuRequested: (from, to, area, x, y) => edit.editor.openReminderMenuInText(edit, from, to, area, x, y)
    }

    /// The keys that treat a reminder chip as one unit (Keys.onPressed; ReminderChipAreas).
    function chipKey(key: int, modifiers: int): bool { return chips.chipKey(key, modifiers) }
    /// A caret inside a chip goes to its end; a selection's moving end over the whole chip.
    function chipSnap(): bool { return chips.chipSnap() }
    /// A caret at or in a block id at the block's end (` ^budget1`, shown faint) goes before it:
    /// End, a click at the end, and editing started at the end all type before the id, which stays
    /// the block's last word and keeps its links (docs/UX-BENCHMARK.md "Round 1" gap 14). A
    /// selection may still take the id; Vim's own commands keep their caret.
    function idSnap(): bool {
        // (Not while a keystroke is told — an id being typed at the end stays typed.)
        if (edit.preeditText !== "" || edit.vimCommands || edit.selectionStart !== edit.selectionEnd
                || edit.length !== edit.lastText.length)
            return false
        const from = EditorInput.trailingBlockIdFrom(edit.plain()) + 0
        if (from < 0 || edit.cursorPosition <= from)
            return false
        edit.cursorPosition = from
        return true
    }

    /// The word marked as misspelled at `position` ({from, to, word, text}; {} when none).
    function misspelledAt(position: int): var {
        return edit.spellChecked ? highlighter.misspelledAt(position) : ({})
    }
    /// Replace the misspelled word [from, to) with `text`: one undo step, the caret after it
    /// (PageController.replaceRange → editTextReset).
    function replaceWord(from: int, to: int, text: string): void {
        if (editor && editor.controller && active)
            editor.controller.replaceRange(row, from, to, text)
    }

    Text {
        visible: edit.active && edit.length === 0 && edit.preeditText === "" && edit.placeholderText !== ""
        width: edit.width
        textFormat: Text.PlainText
        text: edit.placeholderText
        font: edit.font
        lineHeightMode: Text.FixedHeight
        lineHeight: edit.lineHeightPx > 0 ? edit.lineHeightPx : 1
        color: Theme.fgFaint
        elide: Text.ElideRight
    }

    // Touch UIs: the caret a 2-px bar in the accent that breathes (full, then a third, never gone)
    // instead of Qt's 1-px blink in ink — a phone's edited block showed "no visible caret", only
    // the margin's dot (UX benchmark round 6, `phone`: the dark run's shot fell on the blink's off
    // half). Still right after it moves; "Reduce motion": no breathing. The delegate keeps it
    // off unless the text has the keyboard (Qt only hides its own caret).
    cursorDelegate: Theme.touchUi ? touchCaret : null
    Component {
        id: touchCaret
        Item {
            id: caretItem
            objectName: "touchCaret"
            width: 2
            readonly property bool shown: edit.cursorVisible && edit.activeFocus && edit.active && !edit.vimCommands
            /// The breathing's level (1 full … 0.35).
            property real level: 1
            Rectangle {
                id: caretBar
                width: 2
                height: parent.height
                radius: 1
                color: Theme.accent
                opacity: caretItem.shown ? caretItem.level : 0
            }
            SequentialAnimation {
                id: breathing
                running: caretItem.shown && Theme.durationSlow > 0
                loops: Animation.Infinite
                PauseAnimation { duration: 500 }
                NumberAnimation { target: caretItem; property: "level"; to: 0.35; duration: 450; easing.type: Easing.InOutSine }
                NumberAnimation { target: caretItem; property: "level"; to: 1; duration: 450; easing.type: Easing.InOutSine }
                onStopped: caretItem.level = 1
            }
            Connections {
                target: edit
                function onCursorPositionChanged(): void {
                    if (breathing.running) {
                        caretItem.level = 1
                        breathing.restart()
                    }
                }
            }
        }
    }

    // Vim's block caret (normal mode; visual mode shows the selection).
    Rectangle {
        objectName: "vimCaret"
        visible: edit.vimCommands && edit.activeFocus && edit.selectedText === ""
        x: edit.vimCaretBox.x
        y: edit.vimCaretBox.y
        width: edit.vimCaretBox.width
        height: edit.vimCaretBox.height
        color: Theme.accent
        opacity: 0.45
        radius: 1
    }

    /// The exact text of the document (no-break spaces kept), see EditorInput.plainText().
    function plain(): string {
        return EditorInput.plainText(edit.textDocument)
    }
    /// Show `t` exactly. TextEdit.text ignores a new text that equals its current one after
    /// normalisation (a space for a no-break space), so such a text is set from scratch.
    function setPlain(t: string): void {
        if (plain() === t)
            return
        text = t
        if (plain() !== t) {
            text = ""
            text = t
        }
    }

    /// Take the keyboard: text from the model, caret from a click, Up/Down navigation or the
    /// controller.
    function activate(): void {
        if (!editor || !editor.controller)
            return
        syncing = true
        setPlain(modelText)
        lastText = plain()
        let c = -1
        if (editor.pendingClickRow === row) {
            const click = editor.pendingClick
            c = positionAt(click.x, click.y)
            editor.pendingClickRow = -1
        } else if (editor.navigationEdge !== "") {
            // navigationX is in the editor's coordinates: blocks are indented differently.
            edit.mapped = mapToItem(editor, 0, 0)
            const x = editor.navigationX - edit.mapped.x
            c = positionAt(Math.max(0, x), editor.navigationEdge === "bottom" ? contentHeight - 2 : 2)
            editor.navigationEdge = ""
        } else {
            c = editor.controller.cursorPosition
        }
        cursorPosition = c < 0 ? length : Math.min(c, length)
        syncing = false
        if (!idSnap())
            chipSnap()
        editor.controller.cursorPosition = cursorPosition
        edit.selectFindMatch()
        edit.vimSelect()
        // The find bar keeps the keyboard while it goes from match to match.
        if (editor.findKeepsKeyboard) {
            editor.setActiveEditor(edit)
            return
        }
        forceActiveFocus()
        // A delegate created while rows are being inserted is not in the scene yet: focus again
        // once it is.
        focusLater.restart()
    }
    /// A point mapped into the editor, read (mapToItem()'s result cannot be looked into).
    property point mapped
    Later {
        id: focusLater
        onTriggered: edit.ensureFocus()
    }

    function ensureFocus(): void {
        if (active && !activeFocus && !(editor && editor.findKeepsKeyboard))
            forceActiveFocus()
    }

    /// The find bar's current match is in this block: selected, once — a click back into the block
    /// later (activate() again) must not select it again, typing would replace it.
    function selectFindMatch(): void {
        if (editor && editor.findSelectionRow >= 0 && editor.findSelectionRow === row && active) {
            select(editor.findSelectionFrom, editor.findSelectionTo)
            editor.clearFindSelection()
        }
    }

    /// The controller changed the text (undo, completion, normalisation…).
    function reset(newText: string, cursor: int): void {
        syncing = true
        setPlain(newText)
        lastText = plain()
        cursorPosition = Math.max(0, Math.min(cursor < 0 ? length : cursor, length))
        syncing = false
        chipSnap()
        if (editor)
            editor.updateCompletion(edit)
    }

    function insertLineBreak(): void {
        if (selectedText !== "")
            remove(selectionStart, selectionEnd)
        softBreak = true
        insert(cursorPosition, "\n" + continuation)
    }

    Component.onCompleted: {
        completed = true
        if (active) {
            activate()
        } else {
            setPlain(modelText)
            syncing = false
        }
    }
    onActiveChanged: {
        if (!completed)
            return // bindings are still being set up; Component.onCompleted activates
        if (active) {
            activate()
        } else {
            deselect()
            syncing = true
            setPlain(modelText)
            syncing = false
        }
    }
    onModelTextChanged: {
        if (completed && !active) {
            syncing = true
            setPlain(modelText)
            syncing = false
        }
    }

    onTextChanged: {
        if (syncing || !active || !editor || !editor.controller)
            return
        const t = plain()
        if (t === lastText)
            return
        if (!multiline && !softBreak) {
            // Text with line breaks that did not come from Shift+Enter: an input method's Enter
            // (Android commits "\n" as text) splits the block, pasted or dropped Markdown
            // becomes blocks.
            // The changed range: [start, endNew) of the new text, [start, endOld) of the old one.
            edit.changed = edit.changedRange(lastText, t)
            const start = edit.changed[0] + 0 // (typed copies: passed on after other calls)
            const endNew = edit.changed[1] + 0
            const endOld = edit.changed[2] + 0
            const inserted = Js.slice(t, start, endNew) + ""
            if (Js.indexOf(inserted, "\n") >= 0) {
                const before = lastText
                syncing = true
                setPlain(before)
                cursorPosition = start
                syncing = false
                editor.updateCompletion(edit)
                if (inserted === "\n")
                    editor.controller.split(row, start)
                else
                    editor.controller.pasteText(row, start, endOld, inserted)
                return
            }
        }
        softBreak = false
        lastText = t
        editor.controller.setEditText(row, t, cursorPosition)
        editor.updateCompletion(edit)
    }

    /// EditorInput.changedRange(before, after): [start, end in after, end in before].
    function changedRange(before: string, after: string): list<int> {
        return EditorInput.changedRange(before, after)
    }
    /// The last text change's range (onTextChanged).
    property list<int> changed

    onCursorPositionChanged: {
        if (syncing || !active || !editor || !editor.controller)
            return
        // (A caret inside a chip moves on, one after a trailing block id goes before it: this runs
        // again for its new place.)
        if (idSnap() || chipSnap())
            return
        editor.controller.cursorPosition = cursorPosition
        // A keystroke moves the caret before the text change is told (cursorPositionChanged, then
        // textChanged): onTextChanged updates the completion once for both.
        if (length !== lastText.length)
            return
        editor.updateCompletion(edit)
    }
    onCursorRectangleChanged: {
        if (activeFocus && editor)
            caretLater.restart()
        updateVimCaret()
    }
    /// editor.ensureCaretVisible(edit) once the event loop is idle (Qt.callLater merged the calls).
    Later {
        id: caretLater
        onTriggered: if (edit.editor) edit.editor.ensureCaretVisible(edit)
    }
    // Android keyboards compose every word as preedit: completions follow it while it is typed.
    onPreeditTextChanged: if (editor && active) editor.updateCompletion(edit)

    // A row the list let go of (its context goes before the object, deleteLater): the editor keeps
    // no activeEditor whose functions can no longer run ("invalid context").
    Component.onDestruction: if (editor && editor.activeEditor === edit) editor.setActiveEditor(null)
    onActiveFocusChanged: {
        if (!editor)
            return
        if (activeFocus) {
            editor.findKeepsKeyboard = false
            editor.setActiveEditor(edit)
            caretLater.restart()
        } else {
            editor.editorFocusLost()
        }
    }

    Connections {
        target: edit.editor ? edit.editor.controller : null
        function onEditTextReset(r: int, t: string, c: int) {
            if (r === edit.row && edit.active)
                edit.reset(t, c)
        }
    }

    Connections {
        target: edit.editor
        function onFindSelectionChanged() { edit.selectFindMatch() }
        function onVimSelectionChanged() {
            if (!edit.active)
                return
            if (edit.editor.vimSelectionRow === edit.row)
                edit.vimSelect()
            else if (edit.editor.vimSelectionRow < 0 && edit.vimCommands)
                edit.deselect()
        }
    }

    Keys.onShortcutOverride: (event) => {
        // Vim's own Ctrl keys in its command modes (docs/UI.md "Vim mode").
        if (edit.vimCommands && edit.editor.vimOwnsShortcut(event.key, event.modifiers)) {
            event.accepted = true
            return
        }
        // Editor shortcuts win over application-wide ones while typing.
        if (!(event.modifiers & Qt.ControlModifier))
            return
        switch (event.key) {
        case Qt.Key_E: case Qt.Key_Period: case Qt.Key_Z: case Qt.Key_Y: case Qt.Key_Return: case Qt.Key_Enter:
            event.accepted = true
        }
    }
    Keys.onPressed: (event) => {
        if (edit.active && edit.chipKey(event.key, event.modifiers)) {
            event.accepted = true
            return
        }
        if (edit.active && edit.editor && edit.editor.handleEditorKey(event, edit))
            event.accepted = true
    }

    // Touch UIs: a tap on a word marked as misspelled opens its corrections (the tap places the
    // caret there first, as on any text: this handler only watches).
    TapHandler {
        enabled: edit.active && Theme.touchUi && edit.spellChecked
        acceptedDevices: PointerDevice.TouchScreen
        onTapped: (eventPoint) => {
            const x = eventPoint.position.x
            const y = eventPoint.position.y
            const pos = edit.positionAt(x, y)
            misspelling.map = edit.misspelledAt(pos)
            if (misspelling.map.word !== undefined)
                edit.editor.openSpellingMenu(edit, pos, x, y)
        }
    }
    // The text menu: a right-click in the edited text (its press is the text's: the editor's
    // right-click on the block opens no block menu as well).
    TapHandler {
        enabled: edit.active && !Theme.touchUi
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad | PointerDevice.Stylus
        acceptedButtons: Qt.RightButton
        gesturePolicy: TapHandler.WithinBounds
        onTapped: (eventPoint) => edit.editor.openTextMenu(edit, eventPoint.position.x, eventPoint.position.y)
    }
    // Read-only (not editing) persistent editors (code, calculations): a click starts editing
    // there, Shift+click selects blocks; a finger held on it selects the block (touch UIs).
    TapHandler {
        id: persistentTap
        enabled: !edit.active && edit.persistent
        onTapped: (eventPoint) => edit.editor.editAtWith(edit.row, eventPoint.position.x, eventPoint.position.y,
                                                         persistentTap.point.modifiers)
    }
    TapHandler {
        enabled: !edit.active && edit.persistent && Theme.touchUi
        acceptedDevices: PointerDevice.TouchScreen
        onLongPressed: edit.editor.longPressText(edit.row)
    }
    HoverHandler {
        enabled: !edit.active && edit.persistent && !Theme.touchUi
        cursorShape: Qt.IBeamCursor
    }
    /// The word marked as misspelled under a tap.
    MapHolder { id: misspelling }
}
