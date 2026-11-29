pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Brulion

// ShellShortcutSettings — the "Keyboard shortcuts" section of SettingsView (docs/UI.md "Custom
// shortcuts"; C++: ShortcutMap, shell/shortcutmap.h): every command of the palette with its
// shortcut, a search over titles and keys, "Change" records a new key (the next key press with
// Ctrl, Alt or a function key; Esc cancels), what cannot be a shortcut said at once, another
// command's shortcut offered with "Assign here" (that command is left without one), a
// command's own default back, no shortcut at all, everything back to the defaults. A device
// setting: every device keeps its own. Its card of commands drawn by Atrament with the other
// settings (`atrament`).
ColumnLayout {
    id: section

    /// The command whose new shortcut is being recorded ("" when none).
    property string recording: ""
    /// ShortcutMap.check() of the key pressed while recording ({} before one).
    property var verdict: ({})
    readonly property string verdictStatus: AppController.routeText(verdict, "status")
    readonly property string verdictSequence: AppController.routeText(verdict, "sequence")
    readonly property string verdictMessage: AppController.routeText(verdict, "message")
    property string query: ""
    /// ShortcutMap.entries() of the query (ShortcutMap.sequences read: they follow every change
    /// of a shortcut).
    readonly property list<var> rows: Js.stringify(ShortcutMap.sequences) !== "" && ShortcutMap.customCount >= 0
                                      ? ShortcutMap.entries(section.query) : []

    function startRecording(id: string): void {
        section.verdict = ({})
        section.recording = id
        recorder.forceActiveFocus()
    }
    function stopRecording(): void {
        section.recording = ""
        section.verdict = ({})
    }
    /// A key pressed while recording: assigned when it can be, else the reason stays shown.
    function record(sequence: string): void {
        section.verdict = ShortcutMap.check(section.recording, sequence)
        if (section.verdictStatus === "ok" || section.verdictStatus === "same") {
            const id = section.recording
            const assigned = section.verdictSequence
            ShortcutMap.assign(id, assigned)
            section.stopRecording()
            AppController.toast(qsTr("“%1” now has %2").arg(ShortcutMap.title(id)).arg(assigned), "success")
        }
    }
    /// The conflict shown: the shortcut moves here, the other command is left without one.
    function takeOver(): void {
        const id = section.recording
        const assigned = section.verdictSequence
        const conflictTitle = AppController.routeText(section.verdict, "conflictTitle")
        if (section.verdictStatus !== "conflict" || !ShortcutMap.assign(id, assigned, true))
            return
        section.stopRecording()
        AppController.toast(qsTr("“%1” now has %2; “%3” has no shortcut").arg(ShortcutMap.title(id))
                            .arg(assigned).arg(conflictTitle), "success")
    }
    function reset(id: string): void {
        const loser = ShortcutMap.reset(id)
        if (loser !== "")
            AppController.toast(qsTr("“%1” has no shortcut now").arg(ShortcutMap.title(loser)), "info")
    }

    Layout.fillWidth: true
    spacing: Theme.space2

    /// Drawn by Atrament (SettingsView's settingsAtrament, docs/ATRAMENT.md "The views in Atrament
    /// (M3)", step 9): the card of commands as a SettingsAtramentSlot hosted by this section
    /// (groupAction below; a place to show goes on to SettingsView); the Vim switch, the search, the
    /// recorder and "Restore all" stay QML above it.
    property bool atrament: false
    property Item settingsView
    readonly property list<var> noRows: []
    readonly property list<string> noKeys: []
    /// Each row's keys (BKbd's caps) at once: read by index where the rows are made.
    readonly property list<var> entryKeys: TextHelper.shortcutKeysOf(section.rows, "sequence")
    // A command's buttons (the same lists on every row: the click tells the row).
    readonly property list<var> changeOnly: [{ key: "change", text: qsTr("Change"), variant: "ghost" }]
    readonly property list<var> changeClear: [
        { key: "change", text: qsTr("Change"), variant: "ghost" },
        { key: "clear", icon: "x", label: qsTr("No shortcut") }
    ]
    readonly property list<var> changeReset: [
        { key: "change", text: qsTr("Change"), variant: "ghost" },
        { key: "reset", icon: "rotate-ccw", label: qsTr("Restore the default") }
    ]
    readonly property list<var> changeClearReset: [
        { key: "change", text: qsTr("Change"), variant: "ghost" },
        { key: "clear", icon: "x", label: qsTr("No shortcut") },
        { key: "reset", icon: "rotate-ccw", label: qsTr("Restore the default") }
    ]
    readonly property list<var> cancelButton: [{ key: "cancel", text: qsTr("Cancel") }]
    readonly property list<var> assignHereButton: [{ key: "takeOver", text: qsTr("Assign here") }]
    MapHolder { id: actionInfo }
    /// A field of the command `i` of `rows` (functions of their own: a list's element read after
    /// a call does not compile).
    function entryText(i: int, field: string): string {
        return "" + AppController.routeText(section.rows[i], field)
    }
    function entryFlag(i: int, field: string): bool {
        return AppController.routeFlag(section.rows[i], field)
    }
    /// The card's rows: every command, or the words that none matches.
    function atramentRows(): list<var> {
        if (section.rows.length > 0)
            return section.commandRows(0)
        const none = qsTr("No command matches “%1”.").arg(section.query)
        return [{ key: "none", kind: "text", title: none }]
    }
    /// The commands from `i` on: each its title, "Default: …" when changed, its keys and buttons;
    /// while recording it, why a key cannot be its shortcut after it — made backwards (a list held
    /// across a call does not compile).
    function commandRows(i: int): list<var> {
        if (i >= section.rows.length)
            return section.noRows
        const action = section.entryText(i, "action")
        const title = section.entryText(i, "title")
        const sequence = section.entryText(i, "sequence")
        const defaultSequence = section.entryText(i, "defaultSequence")
        const custom = section.entryFlag(i, "custom")
        const recording = section.recording === action
        const description = recording ? qsTr("Press the new shortcut… Esc cancels.")
                                      : !custom ? ""
                                      : defaultSequence !== "" ? qsTr("Default: %1").arg(defaultSequence) : qsTr("Default: none")
        const message = recording ? section.verdictMessage : ""
        const conflict = section.verdictStatus === "conflict"
        let rest = section.commandRows(i + 1)
        if (message !== "")
            rest = Js.insertedAt(rest, 0, { key: "verdict:" + action, kind: "text", title: message, tone: conflict ? "" : "danger",
                                            extras: conflict ? section.assignHereButton : section.noRows })
        return Js.insertedAt(rest, 0, { key: "shortcut:" + action, kind: "keys", title: title, description: description,
                                        keys: recording ? section.noKeys : section.entryKeys[i], none: recording ? "" : qsTr("No shortcut"),
                                        extras: recording ? section.cancelButton
                                                          : sequence !== "" ? (custom ? section.changeClearReset : section.changeClear)
                                                          : (custom ? section.changeReset : section.changeOnly) })
    }
    function atramentSettingsAction(action: string, args: var): void { }
    /// A command's button; a place to show goes on to SettingsView (its page scrolls).
    function groupAction(action: string, args: var, group: Item): void {
        if (action !== "click") {
            QmlCall.call3(section.settingsView, "groupAction", action, args, group)
            return
        }
        actionInfo.map = args
        const key = "" + AppController.routeText(actionInfo.map, "key")
        const row = "" + AppController.routeText(actionInfo.map, "row")
        const command = Js.startsWith(row, "shortcut:") ? Js.substringFrom(row, 9) : ""
        if (key === "change")
            section.startRecording(command)
        else if (key === "cancel")
            section.stopRecording()
        else if (key === "clear")
            ShortcutMap.clear(command)
        else if (key === "reset")
            section.reset(command)
        else if (key === "takeOver")
            section.takeOver()
    }

    BText {
        Layout.fillWidth: true
        text: qsTr("Keyboard shortcuts")
        variant: "heading"
        wrapMode: Text.Wrap
        Accessible.role: Accessible.Heading
    }
    BText {
        Layout.fillWidth: true
        text: qsTr("The shortcuts of the commands in the command palette, kept on this device. The keys of writing and editing (Enter, Tab, Ctrl+C, Ctrl+Z…) stay as they are.")
        variant: "muted"
        wrapMode: Text.Wrap
    }
    // Vim keys (docs/UI.md "Vim mode"): the same device setting as in the editor's settings.
    BSwitch {
        objectName: "shortcutsVimMode"
        Layout.fillWidth: true
        Layout.topMargin: Theme.space2
        text: qsTr("Vim keys")
        description: qsTr("Normal, insert and visual mode. Ctrl+R redoes, V selects the block; the shortcuts below keep working.")
        checked: AppSettings.vimMode
        onToggled: AppSettings.vimMode = checked
    }

    RowLayout {
        Layout.fillWidth: true
        Layout.topMargin: Theme.space2
        spacing: Theme.space2
        BSearchField {
            objectName: "shortcutSearch"
            Layout.fillWidth: true
            placeholderText: qsTr("Search commands and keys…")
            onSearch: (query) => section.query = query
        }
        BButton {
            objectName: "shortcutsResetAll"
            text: qsTr("Restore all")
            iconName: "rotate-ccw"
            size: "small"
            variant: "ghost"
            enabled: ShortcutMap.customCount > 0
            onClicked: resetAllDialog.open()
        }
    }

    // While recording, every key goes here first — the window's shortcuts do not fire.
    Item {
        id: recorder
        objectName: "shortcutRecorder"
        Accessible.role: Accessible.EditableText
        Accessible.name: qsTr("Press the new shortcut")
        Keys.onShortcutOverride: (event) => event.accepted = section.recording !== ""
        Keys.onPressed: (event) => {
            if (section.recording === "")
                return
            event.accepted = true
            if ((event.key === Qt.Key_Escape && event.modifiers === Qt.NoModifier) || event.key === Qt.Key_Back) {
                section.stopRecording()
                return
            }
            const sequence = ShortcutMap.sequenceForKey(event.key, event.modifiers)
            if (sequence !== "") // (a modifier alone: the key comes next)
                section.record(sequence)
        }
        // The keyboard went elsewhere (the search field, another control): no longer recording.
        // (The rows' Change / Cancel / Assign here never take it.)
        onActiveFocusChanged: if (!activeFocus && section.recording !== "") section.stopRecording()
    }

    SettingsAtramentSlot {
        visible: section.atrament
        active: section.atrament
        Layout.fillWidth: true
        Layout.topMargin: Theme.space1
        settingsView: section
        rows: section.atramentRows()
        // (Its self-test: ctest tst_views_qml_atrament_shortcut_settings.)
        selfTestScript: "shortcut-settings-atrament-selftest"
        selfTestUrl: Qt.resolvedUrl("../dev/SettingsShortcutsAtramentSelfTest.qml")
    }
    BCard {
        visible: !section.atrament
        Layout.fillWidth: true
        Layout.topMargin: Theme.space1
        flat: Theme.compact
        padding: Theme.space5
        contentWidth: rowsColumn.implicitWidth
        contentHeight: rowsColumn.implicitHeight

        ColumnLayout {
            id: rowsColumn
            anchors.fill: parent
            spacing: Theme.compact ? Theme.space4 : Theme.space5

            BText {
                Layout.fillWidth: true
                visible: list.count === 0
                text: qsTr("No command matches “%1”.").arg(section.query)
                variant: "muted"
                wrapMode: Text.Wrap
            }

            Repeater {
                id: list
                // (Read again whenever a shortcut changes or the language does.)
                model: section.rows
                delegate: ColumnLayout {
                    id: entry
                    // (ShortcutMap.entries: `action` is the command's id.)
                    required property string action
                    required property string title
                    required property string sequence
                    required property string defaultSequence
                    required property bool custom
                    readonly property bool recordingThis: section.recording === action
                    objectName: "shortcutRow_" + action
                    Layout.fillWidth: true
                    spacing: Theme.space2

                    ShellSettingRow {
                        Layout.fillWidth: true
                        title: entry.title
                        description: entry.recordingThis ? qsTr("Press the new shortcut… Esc cancels.")
                                     : entry.custom ? (entry.defaultSequence !== ""
                                                                 ? qsTr("Default: %1").arg(entry.defaultSequence)
                                                                 : qsTr("Default: none"))
                                     : ""
                        BKbd {
                            visible: entry.sequence !== "" && !entry.recordingThis
                            Layout.alignment: Qt.AlignVCenter
                            sequence: entry.sequence
                            alwaysVisible: true
                        }
                        BText {
                            visible: entry.sequence === "" && !entry.recordingThis
                            Layout.alignment: Qt.AlignVCenter
                            text: qsTr("No shortcut")
                            variant: "muted"
                        }
                        BButton {
                            objectName: "shortcutChange_" + entry.action
                            text: entry.recordingThis ? qsTr("Cancel") : qsTr("Change")
                            size: "small"
                            variant: entry.recordingThis ? "secondary" : "ghost"
                            focusPolicy: Qt.NoFocus
                            onClicked: {
                                if (entry.recordingThis)
                                    section.stopRecording()
                                else
                                    section.startRecording(entry.action)
                            }
                        }
                        BIconButton {
                            objectName: "shortcutClear_" + entry.action
                            visible: entry.sequence !== "" && !entry.recordingThis
                            iconName: "x"
                            size: "small"
                            label: qsTr("No shortcut for “%1”").arg(entry.title)
                            onClicked: ShortcutMap.clear(entry.action)
                        }
                        BIconButton {
                            objectName: "shortcutReset_" + entry.action
                            visible: entry.custom && !entry.recordingThis
                            iconName: "rotate-ccw"
                            size: "small"
                            label: entry.defaultSequence !== ""
                                   ? qsTr("Restore the default, %1").arg(entry.defaultSequence)
                                   : qsTr("Restore the default (no shortcut)")
                            onClicked: section.reset(entry.action)
                        }
                    }
                    // Why the key pressed cannot be this command's shortcut.
                    RowLayout {
                        Layout.fillWidth: true
                        visible: entry.recordingThis && section.verdictMessage !== ""
                        spacing: Theme.space2
                        BIcon {
                            Layout.alignment: Qt.AlignTop
                            name: "circle-alert"
                            color: section.verdictStatus === "conflict" ? Theme.warningText : Theme.dangerText
                            size: 16
                        }
                        BText {
                            objectName: "shortcutMessage"
                            Layout.fillWidth: true
                            text: section.verdictMessage
                            wrapMode: Text.Wrap
                        }
                        BButton {
                            objectName: "shortcutTakeOver"
                            visible: section.verdictStatus === "conflict"
                            text: qsTr("Assign here")
                            size: "small"
                            focusPolicy: Qt.NoFocus
                            onClicked: section.takeOver()
                        }
                    }
                }
            }
        }
    }

    BConfirmDialog {
        id: resetAllDialog
        objectName: "shortcutsResetAllConfirm"
        parent: T.Overlay.overlay
        title: qsTr("Restore every default shortcut?")
        message: qsTr("%n command(s) have a shortcut of their own now.", "", ShortcutMap.customCount)
        confirmText: qsTr("Restore all")
        onAccepted: {
            section.stopRecording()
            ShortcutMap.resetAll()
        }
    }
}
