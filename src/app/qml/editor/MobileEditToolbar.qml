pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// MobileEditToolbar — the editing toolbar of touch UIs, docked on the virtual keyboard: BlockEditor
// places it on the bottom edge of its dock host (the editor on a page, the journal stream's frame
// for its days), which the shell keeps on the keyboard's top (KeyboardInsets, docs/UI.md
// "On-screen keyboard"); when the system hides the keyboard while editing goes on it goes with it
// (BlockEditor.keyboardDismissed) — unless a menu took the keys: then it stays, right above the
// phone's bottom navigation, which comes back.
// The tools follow `mode` (BlockEditor.toolbarMode):
//   "block"   outdent, indent, move up/down, task (a tap cycles the status, a long press opens the
//             status menu), [[, #, /, date, reminder, picture, the extensions' buttons
//             (brulion.app.contribute("keyboardToolbar", …): a command on the edited block, ctx.block
//             and ctx.selection; docs/UI.md "Extension items in the UI"), undo, redo, "More" (the block
//             menu above the bar: copying a link to the block or heading, …), hide keyboard. In the
//             document mode the writing tools come first — a list button (paragraph ↔ list
//             item), task, [[, #, / — then outdent / indent (list items only) and move up/down, so
//             a phone's first screen of buttons holds no outline tools that are disabled in a
//             paragraph;
//   "cell"    a table cell: undo, redo, next cell, "More" (the table's block menu: the cell's
//             editing ends, the table is selected), hide keyboard;
//   "source"  source mode: [[, #, /, undo, redo (the source's own), hide keyboard;
//   "selection" the touch selection mode (docs/UI.md "Selecting and copying"): SelectionToolbar —
//             "%n block(s) selected", copy, cut, delete, select all, "More", "Done".
// The block tools have "Select": the edited block becomes the selection (the keyboard goes).
// "Hide keyboard" ends the editing (the toolbar goes with it). Buttons never take focus, so the
// caret stays where it is; a tap beside them stays on the bar. Scrolls sideways when the window is
// narrower than the buttons. Each tool set is made the first time its mode is used and kept (the
// bar is hidden, not rebuilt, between two edits: the scroll position stays).
// Extending it: a new button goes into its mode's row; another tool set is a new mode of
// BlockEditor.toolbarMode with its own row here, docked in the same slot (as the selection's).
Rectangle {
    id: bar

    /// The editor as an Item, for the editor itself to pass (a file cannot give its own root to a
    /// property of its own type in compiled code); `editor` follows it unless set directly.
    property Item editorItem
    final property BlockEditor editor: editorItem as BlockEditor
    /// "block" | "cell" | "source" | "selection" (see above).
    readonly property string mode: editor ? editor.toolbarMode : ""
    /// The tools shown: `mode`, kept while the bar is hidden between two edits.
    property string shownMode: ""
    readonly property PageController controller: editor ? editor.controller : null
    readonly property int row: controller ? controller.editingRow : -1
    readonly property InlineEditor edit: editor ? editor.activeEditor : null
    /// The page drawn by Atrament (EditorAtramentPage) while it edits the block: no InlineEditor —
    /// the composition, insertions and the caret go through it.
    readonly property Item atramentPage: editor && edit === null ? editor.atramentPage : null
    /// The caret in the edited block (-1: not known).
    readonly property int caret: edit ? edit.cursorPosition
                                      : atramentPage && controller ? controller.cursorPosition : -1
    /// Source mode: its text editor (insertions, its own undo).
    readonly property TextEdit sourceEdit: editor && mode === "source" ? editor.sourceTextEdit : null
    /// The table whose cell is being edited.
    /// The table whose cell is edited (TableBlockView, its members reached by name: it is loaded
    /// from its file for a page with a table — docs/PERFORMANCE.md "QML files loaded when first used").
    readonly property Item table: editor && mode === "cell" ? editor.editingTable : null
    readonly property bool documentMode: editor !== null && editor.documentMode
    /// The edited block is a list item (the document mode indents only those).
    readonly property bool listItem: controller !== null && row >= 0 && controller.blocks.kindAt(row) === "listItem"
    readonly property list<var> noRows: []
    /// The extensions' buttons as text: made again only when they change.
    readonly property string extensionsKey: Workspace.extensions !== null
                                            ? Workspace.extensions.contributionsKey("keyboardToolbar", Workspace.extensions.appRevision) : ""
    readonly property list<var> extensionItems: bar.extensionsKey !== ""
                                                ? Workspace.extensions.contributions("keyboardToolbar", bar.extensionsKey.length) : bar.noRows

    // Cyan in the browser's keyboard self-test (KeyboardInsets.marked): found on a screenshot.
    color: KeyboardInsets.marked ? "#00ffff" : Theme.bgElevated

    Accessible.role: Accessible.ToolBar
    Accessible.name: qsTr("Editing tools")

    Rectangle {
        width: parent.width
        height: 1
        color: Theme.border
    }

    onModeChanged: showMode()
    Component.onCompleted: showMode()
    // A tool set is made when its mode first comes (latched here: a Loader loads synchronously
    // inside its `active` binding) and then kept.
    function showMode(): void {
        if (mode === "")
            return
        // Another tool set starts at its beginning, not where the last one was scrolled to: the
        // block's "Select", at the end of its tools, left the selection's (wider than a phone with
        // the AI's button) scrolled by as much, its first tool, Done, out of sight.
        if (mode !== shownMode) {
            flick.cancelFlick()
            flick.contentX = 0
        }
        shownMode = mode
        if (mode === "block")
            blockLoader.active = true
        else if (mode === "cell")
            cellLoader.active = true
        else if (mode === "source")
            sourceLoader.active = true
        else if (mode === "selection")
            selectionLoader.active = true
    }

    /// Commit the word the keyboard is composing before a button acts on the block: otherwise
    /// it is dropped when the controller resets the block's text.
    function commitComposition(): void {
        if (edit)
            EditorInput.commitPreedit(edit)
        else if (atramentPage)
            QmlCall.call(atramentPage, "commitComposition")
    }

    /// Insert `s` at the caret of the block (or of the source in source mode).
    function insertText(s: string): void {
        if (bar.mode !== "source" && !bar.edit && bar.atramentPage) {
            // ("#" and "/" a word of their own, as below.)
            QmlCall.call2(bar.atramentPage, "insertAtCaret", s, s === "#" || s === "/")
            return
        }
        const target = bar.mode === "source" ? bar.sourceEdit : bar.edit
        if (!target || target.readOnly)
            return
        if (target === bar.edit)
            commitComposition()
        else
            EditorInput.commitPreedit(target)
        if (target.selectedText !== "")
            target.remove(target.selectionStart, target.selectionEnd)
        const before = target.cursorPosition > 0 ? target.getText(target.cursorPosition - 1, target.cursorPosition) : ""
        const lead = (s === "#" || s === "/") && before !== "" && before !== " " && before !== "\n" ? " " : ""
        target.insert(target.cursorPosition, lead + s)
    }
    /// Close the keyboard and end the editing (the toolbar goes with it).
    function hideKeyboard(): void {
        if (bar.mode === "block") {
            bar.commitComposition()
            DeviceInfo.hideInputMethod()
            bar.editor.stopEditing(false)
        } else if (bar.mode === "cell") {
            // The composed word first: hiding the keyboard may drop it.
            const cell = bar.table ? QmlCall.object(bar.table, "cellInput") as Item : null
            if (cell)
                EditorInput.commitPreedit(cell)
            DeviceInfo.hideInputMethod()
            if (bar.table)
                QmlCall.call(bar.table, "closeCell")
        } else if (bar.mode === "source") {
            if (bar.sourceEdit)
                EditorInput.commitPreedit(bar.sourceEdit)
            DeviceInfo.hideInputMethod()
            bar.editor.releaseSourceKeyboard()
        }
    }

    component ToolButton: BIconButton {
        // (Centred in the row; a binding to `undefined` anchors is not compiled.)
        y: parent ? (parent.height - height) / 2 : 0
        focusPolicy: Qt.NoFocus
        size: "small"
        enabled: bar.row >= 0
    }
    component Separator: Rectangle {
        // (Centred in the row; a binding to `undefined` anchors is not compiled.)
        y: parent ? (parent.height - height) / 2 : 0
        width: 1
        height: bar.height * 0.5
        color: Theme.border
    }
    /// Indent, outdent, move: the outline's first tools; in a document after the writing tools.
    component StructureTools: Row {
        // (Centred in the row; a binding to `undefined` anchors is not compiled.)
        y: parent ? (parent.height - height) / 2 : 0
        ToolButton {
            iconName: "list-indent-decrease"
            label: qsTr("Outdent")
            enabled: bar.row >= 0 && (!bar.documentMode || bar.listItem)
            onClicked: { bar.commitComposition(); bar.controller.outdent(bar.row) }
        }
        ToolButton {
            iconName: "list-indent-increase"
            label: qsTr("Indent")
            enabled: bar.row >= 0 && (!bar.documentMode || bar.listItem)
            onClicked: { bar.commitComposition(); bar.controller.indent(bar.row) }
        }
        ToolButton {
            iconName: "move-up"
            label: qsTr("Move up")
            onClicked: { bar.commitComposition(); bar.controller.moveUp(bar.row) }
        }
        ToolButton {
            iconName: "move-down"
            label: qsTr("Move down")
            onClicked: { bar.commitComposition(); bar.controller.moveDown(bar.row) }
        }
    }
    /// One tool set's Loader (made when its mode first comes, see showMode()).
    component ToolSet: Loader {
        height: parent.height
        active: false
    }
    /// Task, [[, #, /.
    component WritingTools: Row {
        // (Centred in the row; a binding to `undefined` anchors is not compiled.)
        y: parent ? (parent.height - height) / 2 : 0
        ToolButton {
            id: taskButton
            objectName: "toolbarTask"
            iconName: "square-check-big"
            label: qsTr("Task")
            // A tap: the next status (Ctrl+Enter); held down: the status menu (instead of the
            // label's tooltip).
            showToolTip: false
            onClicked: { bar.commitComposition(); bar.controller.cycleTask(bar.row) }
            onPressAndHold: { bar.commitComposition(); bar.editor.openTaskStatusMenuAbove(bar.row, taskButton) }
        }
        ToolButton {
            iconName: "link"
            label: qsTr("Link to page")
            onClicked: bar.insertText("[[")
        }
        ToolButton {
            iconName: "hash"
            label: qsTr("Tag")
            onClicked: bar.insertText("#")
        }
        ToolButton {
            iconName: "slash"
            label: qsTr("Commands")
            onClicked: bar.insertText("/")
        }
    }

    // Taps between and beside the buttons stay on the bar (the Flickable takes them only while
    // the buttons are wider than the bar): they went through to what the bar covers — a block
    // started being edited, the source's caret moved under the bar.
    MouseArea {
        objectName: "editToolbarBackground"
        anchors.fill: parent
        acceptedButtons: Qt.AllButtons
    }

    Flickable {
        id: flick
        objectName: "editToolbarFlick"
        anchors.fill: parent
        anchors.topMargin: 1
        contentWidth: buttons.width
        contentHeight: height
        flickableDirection: Flickable.HorizontalFlick
        boundsBehavior: Flickable.StopAtBounds
        interactive: contentWidth > width
        clip: true

        Row {
            id: buttons
            height: parent.height
            leftPadding: Theme.space1
            rightPadding: Theme.space1
            spacing: 0

            // One tool set at a time (the Loaders take their Row's width; hidden ones take no
            // room). Made when first needed (showMode()), then kept.
            ToolSet {
                id: blockLoader
                visible: bar.shownMode === "block"
                sourceComponent: blockTools
            }
            ToolSet {
                id: cellLoader
                visible: bar.shownMode === "cell"
                sourceComponent: cellTools
            }
            ToolSet {
                id: sourceLoader
                visible: bar.shownMode === "source"
                sourceComponent: sourceTools
            }
            ToolSet {
                id: selectionLoader
                visible: bar.shownMode === "selection"
                sourceComponent: SelectionToolbar {
                    objectName: "toolbarSelectionTools"
                    height: parent ? parent.height : 0
                    editor: bar.editor
                    docked: true
                }
            }
        }
    }

    // ---- A block being edited ------------------------------------------------------------------
    Component {
        id: blockTools
        Row {
            objectName: "toolbarBlockTools"

            // Document: list, task, [[, #, / | outdent, indent, up, down | …
            // Outline:  outdent, indent, up, down | task, [[, #, / …
            ToolButton {
                objectName: "toolbarList"
                visible: bar.documentMode
                iconName: "list"
                label: qsTr("Bulleted list")
                checked: bar.listItem // not checkable: the block's kind says it
                onClicked: { bar.commitComposition(); bar.controller.toggleList(bar.row) }
            }
            WritingTools { objectName: "toolbarWritingDocument"; visible: bar.documentMode }
            Separator { visible: bar.documentMode }
            StructureTools { objectName: "toolbarStructure" }
            Separator {}
            WritingTools { objectName: "toolbarWriting"; visible: !bar.documentMode }
            // The AI in the editor: the selected text, else the block's (docs/UI.md "AI in the editor").
            ToolButton {
                id: aiButton
                objectName: "toolbarAi"
                visible: bar.editor.writingAvailable
                iconName: "sparkles"
                label: qsTr("AI: rewrite, continue, summarize")
                onClicked: { bar.commitComposition(); bar.editor.openWritingMenu(aiButton, true) }
            }
            ToolButton {
                iconName: "calendar"
                label: qsTr("Due date")
                onClicked: { bar.commitComposition(); QmlCall.call2(bar.editor.dialogsNow(), "pickDate", bar.row, "due") }
            }
            ToolButton {
                iconName: "bell"
                label: qsTr("Reminder")
                onClicked: { bar.commitComposition(); QmlCall.call2(bar.editor.dialogsNow(), "createReminder", bar.row, false) }
            }
            ToolButton {
                iconName: "image"
                label: qsTr("Insert picture")
                onClicked: {
                    bar.commitComposition()
                    QmlCall.call2(bar.editor.dialogsNow(), "pickImage", bar.row, bar.caret)
                }
            }
            ToolButton {
                id: highlightButton
                objectName: "toolbarHighlight"
                iconName: "highlighter"
                label: qsTr("Highlight")
                // (The page drawn by Atrament: its caret and selection, EditorAtramentPage.applyHighlight.)
                enabled: bar.row >= 0 && (bar.edit !== null || bar.atramentPage !== null)
                onClicked: { bar.commitComposition(); bar.editor.openHighlightMenuAbove(bar.edit, highlightButton) }
            }
            ToolButton {
                objectName: "toolbarDrawing"
                iconName: "pen-tool"
                label: qsTr("Drawing")
                onClicked: {
                    bar.commitComposition()
                    bar.editor.insertDrawing(bar.row, bar.caret)
                }
            }
            ToolButton {
                objectName: "toolbarVoiceNote"
                visible: MediaPlayback.available
                iconName: "mic"
                label: qsTr("Voice note")
                onClicked: {
                    bar.commitComposition()
                    bar.editor.recordVoiceNote(bar.row, bar.caret)
                }
            }
            // The extensions' buttons: their commands on the edited block (ctx.block, ctx.selection).
            Separator { visible: bar.extensionItems.length > 0 }
            Repeater {
                model: bar.extensionItems
                delegate: ToolButton {
                    id: extensionButton
                    // (A row of WorkspaceExtensions.contributions(): its `id` and `icon` read
                    // through modelData — a delegate's property cannot have those names.)
                    required property var modelData
                    required property string extension
                    readonly property string itemId: UiModels.stringField(extensionButton.modelData, "id")
                    objectName: "contribution_keyboardToolbar_" + extensionButton.itemId
                    iconName: UiModels.stringField(extensionButton.modelData, "icon")
                    label: UiModels.stringField(extensionButton.modelData, "label")
                    toolTip: UiModels.stringField(extensionButton.modelData, "tooltip")
                    onClicked: {
                        bar.commitComposition()
                        bar.editor.runToolbarItem(extensionButton.extension, extensionButton.itemId)
                    }
                }
            }
            Separator {}
            ToolButton {
                iconName: "undo-2"
                label: qsTr("Undo")
                enabled: bar.controller !== null && bar.controller.canUndo
                onClicked: { bar.commitComposition(); bar.editor.undoStep(false) }
            }
            ToolButton {
                iconName: "redo-2"
                label: qsTr("Redo")
                enabled: bar.controller !== null && bar.controller.canRedo
                onClicked: { bar.commitComposition(); bar.editor.undoStep(true) }
            }
            ToolButton {
                objectName: "toolbarSelect"
                iconName: "square-dashed"
                // The edited block becomes the block selection (the touch selection mode).
                label: qsTr("Select")
                onClicked: { bar.commitComposition(); bar.editor.selectBlock(bar.row) }
            }
            ToolButton {
                id: moreButton
                objectName: "toolbarMore"
                iconName: "ellipsis"
                // The block menu of the block being edited (BlockMenu: "Copy link", …), above
                // the bar — what a bullet's long press opens, for every block in both note modes.
                label: qsTr("More")
                onClicked: { bar.commitComposition(); bar.editor.openBlockMenuAbove(bar.row, moreButton) }
            }
            ToolButton {
                objectName: "toolbarHideKeyboard"
                iconName: "keyboard-off"
                label: qsTr("Hide keyboard")
                onClicked: bar.hideKeyboard()
            }
        }
    }

    // ---- A table cell being edited -------------------------------------------------------------
    Component {
        id: cellTools
        Row {
            objectName: "toolbarCellTools"
            ToolButton {
                objectName: "toolbarCellUndo"
                iconName: "undo-2"
                label: qsTr("Undo")
                enabled: bar.table !== null && bar.controller !== null && bar.controller.canUndo
                onClicked: QmlCall.call(bar.table, "undoInCell")
            }
            ToolButton {
                objectName: "toolbarCellRedo"
                iconName: "redo-2"
                label: qsTr("Redo")
                enabled: bar.table !== null && bar.controller !== null && bar.controller.canRedo
                onClicked: QmlCall.call(bar.table, "redoInCell")
            }
            Separator {}
            ToolButton {
                objectName: "toolbarNextCell"
                iconName: "arrow-right"
                label: qsTr("Next cell")
                enabled: bar.table !== null
                onClicked: QmlCall.call(bar.table, "nextCell")
            }
            Separator {}
            ToolButton {
                objectName: "toolbarCellMore"
                iconName: "ellipsis"
                // The table's block menu ("Copy link", …): the cell's editing ends first.
                label: qsTr("More")
                enabled: bar.table !== null
                onClicked: bar.editor.openTableBlockMenu(bar.table)
            }
            ToolButton {
                objectName: "toolbarHideKeyboard"
                iconName: "keyboard-off"
                label: qsTr("Hide keyboard")
                enabled: bar.table !== null
                onClicked: bar.hideKeyboard()
            }
        }
    }

    // ---- Source mode ---------------------------------------------------------------------------
    Component {
        id: sourceTools
        Row {
            objectName: "toolbarSourceTools"
            ToolButton {
                objectName: "toolbarSourceLink"
                iconName: "link"
                label: qsTr("Link to page")
                enabled: bar.sourceEdit !== null
                onClicked: bar.insertText("[[")
            }
            ToolButton {
                objectName: "toolbarSourceTag"
                iconName: "hash"
                label: qsTr("Tag")
                enabled: bar.sourceEdit !== null
                onClicked: bar.insertText("#")
            }
            ToolButton {
                objectName: "toolbarSourceCommands"
                iconName: "slash"
                label: qsTr("Commands")
                enabled: bar.sourceEdit !== null
                onClicked: bar.insertText("/")
            }
            ToolButton {
                id: sourceAiButton
                objectName: "toolbarSourceAi"
                visible: bar.editor.writingAvailable
                iconName: "sparkles"
                label: qsTr("AI: rewrite, continue, summarize")
                enabled: bar.sourceEdit !== null
                onClicked: bar.editor.openWritingMenu(sourceAiButton, true)
            }
            Separator {}
            ToolButton {
                objectName: "toolbarSourceUndo"
                iconName: "undo-2"
                label: qsTr("Undo")
                enabled: bar.sourceEdit !== null && bar.sourceEdit.canUndo
                onClicked: bar.sourceEdit.undo()
            }
            ToolButton {
                objectName: "toolbarSourceRedo"
                iconName: "redo-2"
                label: qsTr("Redo")
                enabled: bar.sourceEdit !== null && bar.sourceEdit.canRedo
                onClicked: bar.sourceEdit.redo()
            }
            Separator {}
            ToolButton {
                objectName: "toolbarHideKeyboard"
                iconName: "keyboard-off"
                label: qsTr("Hide keyboard")
                enabled: bar.sourceEdit !== null
                onClicked: bar.hideKeyboard()
            }
        }
    }

    // More buttons beyond the edge (a phone shows about nine of the fourteen): a chevron over a
    // fade says so, and tapping it scrolls there — the row otherwise ended at a random button with
    // no hint that reminder, undo or "hide keyboard" exist.
    component EdgeMore: Rectangle {
        id: more
        property bool atEnd: true
        signal activated()
        width: Theme.touchUi ? Theme.touchTarget : 32
        gradient: Gradient {
            orientation: Gradient.Horizontal
            GradientStop { position: 0; color: Theme.bgElevated.alpha(more.atEnd ? 0 : 1) }
            GradientStop { position: 0.45; color: Theme.bgElevated }
            GradientStop { position: 1; color: Theme.bgElevated.alpha(more.atEnd ? 1 : 0) }
        }
        BIcon {
            anchors.verticalCenter: parent.verticalCenter
            // At the right edge (atEnd) or the left one, 4 px in.
            x: more.atEnd ? parent.width - width - 4 : 4
            name: more.atEnd ? "chevron-right" : "chevron-left"
            size: Theme.iconSizeSm
            color: Theme.fgMuted
        }
        TapHandler { onTapped: more.activated() }
        Accessible.role: Accessible.Button
        Accessible.name: more.atEnd ? qsTr("More editing tools") : qsTr("First editing tools")
    }
    EdgeMore {
        anchors.top: flick.top
        anchors.bottom: flick.bottom
        anchors.right: flick.right
        visible: flick.interactive && flick.contentX + flick.width < flick.contentWidth - 1
        onActivated: flick.contentX = flick.contentWidth - flick.width
    }
    EdgeMore {
        anchors.top: flick.top
        anchors.bottom: flick.bottom
        anchors.left: flick.left
        atEnd: false
        visible: flick.interactive && flick.contentX > 1
        onActivated: flick.contentX = 0
    }
}
