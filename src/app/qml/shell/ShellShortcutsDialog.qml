pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Brulion

// ShellShortcutsDialog — the keyboard's sheet (Ctrl+/, the palette's "Show keyboard shortcuts";
// docs/UI.md "Keyboard shortcuts (desktop)"): every command that has a shortcut now (ShortcutMap:
// custom or default) with its title, then the block editor's own keys, which are no commands. A
// field filters both (case and diacritics ignored); "Change shortcuts…" opens Settings → Keyboard
// shortcuts. Read-only: what it lists is what the keys do, so nothing here can be out of date.
BDialog {
    id: dialog

    title: qsTr("Keyboard shortcuts")
    iconName: "keyboard"
    showReject: false
    acceptText: qsTr("Close")
    preferredWidth: Theme.dialogWidth
    initialFocusItem: filterField

    /// The editor's own keys (no commands: ShortcutMap does not list them).
    readonly property list<var> editorKeys: [
        { title: qsTr("New block below"), shortcut: "Enter" },
        { title: qsTr("Line break inside the block"), shortcut: "Shift+Enter" },
        { title: qsTr("Indent / outdent the block"), shortcut: "Tab" },
        { title: qsTr("Outdent the block"), shortcut: "Shift+Tab" },
        { title: qsTr("Move the block up / down"), shortcut: "Alt+Up" },
        { title: qsTr("Tick or untick a task"), shortcut: "Ctrl+Enter" },
        { title: qsTr("Select the block (then arrows, Enter to edit)"), shortcut: "Esc" },
        { title: qsTr("Link to a page: type [[ and its name"), shortcut: "[" },
        { title: qsTr("Follow the link at the caret"), shortcut: "Alt+Enter" },
        { title: qsTr("Undo / redo"), shortcut: "Ctrl+Z" },
        { title: qsTr("Redo"), shortcut: "Ctrl+Shift+Z" }
    ]
    readonly property string query: Js.trim(filterField.text)
    /// The commands with a shortcut now, filtered.
    readonly property list<var> commandRows: dialog.visible ? ShortcutMap.entries(dialog.query, true) : []
    /// The editor's keys whose words or keys are typed (strong matches only).
    readonly property list<var> editorRows: editorFilter.rows
    PaletteFilter {
        id: editorFilter
        items: dialog.editorKeys
        query: dialog.query
        strongFirst: true
    }

    onAboutToShow: filterField.text = ""

    BTextField {
        id: filterField
        objectName: "shortcutsFilter"
        Layout.fillWidth: true
        placeholderText: qsTr("Filter shortcuts…")
        leadingIcon: "search"
        clearable: true
    }

    T.ScrollView {
        id: scroller
        Layout.fillWidth: true
        Layout.preferredHeight: Math.min(sheetColumn.implicitHeight, Math.max(160, dialog.overlayHeight * 0.55))
        contentWidth: availableWidth
        clip: true
        T.ScrollBar.vertical: BScrollBar {}

        ColumnLayout {
            id: sheetColumn
            width: scroller.availableWidth
            spacing: 0

            BText {
                visible: dialog.commandRows.length > 0
                Layout.topMargin: Theme.space1
                Layout.bottomMargin: Theme.space1
                text: qsTr("Commands")
                variant: "muted"
                font.weight: Theme.weightMedium
            }
            Repeater {
                model: dialog.commandRows
                delegate: KeyRow { keysKey: "sequence" }
            }
            BText {
                visible: dialog.editorRows.length > 0
                Layout.topMargin: Theme.space3
                Layout.bottomMargin: Theme.space1
                text: qsTr("In the editor")
                variant: "muted"
                font.weight: Theme.weightMedium
            }
            Repeater {
                model: dialog.editorRows
                delegate: KeyRow { titleKey: "text" }
            }
            BText {
                visible: dialog.commandRows.length === 0 && dialog.editorRows.length === 0
                Layout.fillWidth: true
                Layout.topMargin: Theme.space3
                text: qsTr("No shortcut matches “%1”.").arg(dialog.query)
                variant: "muted"
                wrapMode: Text.Wrap
            }
        }
    }

    footerLeading: BButton {
        objectName: "shortcutsChange"
        variant: "ghost"
        iconName: "settings"
        text: qsTr("Change shortcuts…")
        onClicked: {
            dialog.close()
            AppController.navigate({ view: "settings", section: "shortcuts" }, false)
        }
    }

    /// A row: its words and its keys as key caps (`titleKey` / `keysKey`: the row's fields).
    component KeyRow: RowLayout {
        id: keyRow
        required property var modelData
        property string titleKey: "title"
        property string keysKey: "shortcut"
        readonly property string words: AppController.routeText(keyRow.modelData, keyRow.titleKey)
        readonly property string keys: AppController.routeText(keyRow.modelData, keyRow.keysKey)
        Layout.fillWidth: true
        Layout.minimumHeight: Theme.listItemHeight
        spacing: Theme.space3
        Accessible.role: Accessible.StaticText
        Accessible.name: keyRow.words + ": " + keyRow.keys
        BText {
            Layout.fillWidth: true
            text: keyRow.words
            elide: Text.ElideRight
            Accessible.ignored: true
        }
        BKbd {
            sequence: keyRow.keys
            alwaysVisible: true
            Accessible.ignored: true
        }
    }
}
