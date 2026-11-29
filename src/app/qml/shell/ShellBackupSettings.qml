pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Brulion

// ShellBackupSettings — the "Backups" section of SettingsView (docs/UI.md "Backups"; C++:
// Workspace.backups, shell/workspacebackups.h): when the last backup was made and any problem with
// it, the schedule, how many are kept, the folder (the browser has none: its copies live in its own
// storage, and it says so), "Create a backup now", and the backups in the folder, each with Restore,
// Delete and — per platform — Download (the browser) or Share (Android's private folder). A restore
// shows what it would do as counts first (Workspace.backups.prepareRestore → restorePlanReady).
ColumnLayout {
    id: section

    readonly property WorkspaceBackups backups: Workspace.backups
    /// What restorePlanReady delivered, shown by the confirmation.
    property var plan: ({})
    /// The backup a delete confirmation is about.
    property string deleting: ""
    /// The confirmed delete is of a foreign backup.
    property bool deletingForeign: false
    /// The foreign backup a restore would start from, waiting for its own confirmation.
    property string foreignRestore: ""

    /// The confirmation's title: a listed backup by its time, a picked file by its name.
    function restoreTitle(): string {
        if (AppController.routeText(section.plan, "source") === "file") {
            return AppController.routeFlag(section.plan, "foreign")
                    ? qsTr("Restore “%1”, a backup of another notebook?").arg(AppController.routeText(section.plan, "fileName"))
                    : qsTr("Restore from “%1”?").arg(AppController.routeText(section.plan, "fileName"))
        }
        return qsTr("Restore the backup from %1?").arg(AppController.routeText(section.plan, "when"))
    }

    /// What a picked file holds and, when it is not this notebook's, a warning: above the usual note.
    function restoreSource(): string {
        if (AppController.routeText(section.plan, "source") !== "file")
            return ""
        let text = qsTr("The file holds %n file(s), %1 in all.", "", AppController.routeInt(section.plan, "files", 0)).arg(AppController.routeText(section.plan, "sizeText")) + " "
        if (AppController.routeFlag(section.plan, "foreign"))
            text += qsTr("It was not made from this notebook as it is now: it may come from another notebook, and restoring it may replace this notebook's notes with another notebook's.") + " "
        return text
    }

    function runningText(): string {
        switch (section.backups.phase) {
        case "backup": return qsTr("Creating a backup…")
        case "check": return qsTr("Checking the backup…")
        case "sync": return qsTr("Waiting for the running sync to finish…")
        case "safety": return qsTr("Saving the notebook as it is now…")
        case "restore": return qsTr("Restoring…")
        default: return ""
        }
    }

    Layout.fillWidth: true
    spacing: Theme.space2

    Component.onCompleted: section.backups.refresh()

    /// Drawn by Atrament (SettingsView's settingsAtrament, docs/ATRAMENT.md "The views in Atrament
    /// (M3)", step 9): the settings and the saved backups as two SettingsAtramentSlots hosted by
    /// this section (groupAction, atramentSettingsAction below; a place to show goes on to
    /// SettingsView); the dialogs stay QML.
    property bool atrament: false
    property Item settingsView
    readonly property list<var> noRows: []
    readonly property list<var> intervalOptions: [{ value: "daily", text: qsTr("Every day") }, { value: "weekly", text: qsTr("Every week") }]
    readonly property list<var> keepOptions: UiModels.segmentRows(section.backups.keepChoices)
    readonly property bool exportable: section.backups.browser || section.backups.canShare
    readonly property string exportIcon: section.backups.browser ? "download" : "share"
    readonly property string exportLabel: section.backups.browser ? qsTr("Download the backup") : qsTr("Share the backup")
    // A saved backup's buttons (the same on every row: the click tells the row), Restore and
    // Delete faded while a backup or a restore runs.
    readonly property list<var> backupButtonsPlain: [
        { key: "restore", icon: "rotate-ccw", label: qsTr("Restore the backup"), disabled: section.backups.running },
        { key: "delete", icon: "trash-2", label: qsTr("Delete the backup"), disabled: section.backups.running }
    ]
    readonly property list<var> backupButtonsExport: [
        { key: "restore", icon: "rotate-ccw", label: qsTr("Restore the backup"), disabled: section.backups.running },
        { key: "export", icon: section.exportIcon, label: section.exportLabel },
        { key: "delete", icon: "trash-2", label: qsTr("Delete the backup"), disabled: section.backups.running }
    ]
    readonly property list<var> folderExtrasDefault: [{ key: "openFolder", text: qsTr("Open"), variant: "ghost" }]
    readonly property list<var> folderExtrasChosen: [
        { key: "useDefaultFolder", text: qsTr("Use the default"), variant: "ghost", disabled: section.backups.running },
        { key: "openFolder", text: qsTr("Open"), variant: "ghost" }
    ]
    readonly property list<var> folderExtrasChosenOnly: [{ key: "useDefaultFolder", text: qsTr("Use the default"), variant: "ghost", disabled: section.backups.running }]
    readonly property list<var> folderExtras: section.backups.usingDefaultFolder
                                              ? (section.backups.canOpenFolder ? section.folderExtrasDefault : section.noRows)
                                              : (section.backups.canOpenFolder ? section.folderExtrasChosen : section.folderExtrasChosenOnly)
    readonly property list<var> restoreFileRow: [{ key: "restoreFromFile", kind: "button", text: qsTr("Restore from a file…"), icon: "folder-open",
                                                   variant: "ghost", disabled: section.backups.running }]
    MapHolder { id: actionInfo }
    /// The settings' rows: the last backup and "Create a backup now", a problem, what runs (its
    /// progress under it, Stop), the schedule, how many are kept, the folder.
    function atramentRows(): list<var> {
        // (Plain values first; each row's object made at its call.)
        const running = section.backups.running
        const last = section.backups.lastBackupText !== "" ? section.backups.lastBackupText : qsTr("None yet.")
        const problem = "" + section.backups.statusText
        const failed = section.backups.status === "failed"
        const runningWords = section.runningText()
        const shown = section.backups.progress > 0 ? section.backups.progress : 0
        let rows = section.noRows
        rows = Js.appended(rows, { key: "createNow", kind: "button", title: qsTr("Last backup"), description: last,
                                   text: qsTr("Create a backup now"), icon: "hard-drive", disabled: running })
        if (problem !== "")
            rows = Js.appended(rows, { key: "problem", kind: "text", title: problem, tone: failed ? "danger" : "" })
        if (section.backups.interrupted)
            rows = Js.appended(rows, { key: "dismissInterrupted", kind: "button", text: qsTr("I have dealt with it"), variant: "ghost" })
        if (running)
            rows = Js.appended(rows, { key: "cancel", kind: "button", title: runningWords, text: qsTr("Stop"), variant: "ghost",
                                       progress: shown })
        rows = Js.appended(rows, { key: "enabled", kind: "switch", title: qsTr("Automatic backups"),
                                   description: qsTr("Checked when the notebook opens and every hour while Brulion runs. Nothing is written when nothing changed."),
                                   icon: "hard-drive", on: section.backups.enabled })
        rows = Js.appended(rows, { key: "interval", kind: "choice", title: qsTr("How often"), options: section.intervalOptions,
                                   value: section.backups.interval })
        rows = Js.appended(rows, { key: "keep", kind: "choice", title: qsTr("How many to keep"),
                                   description: qsTr("The oldest go after a new backup has been made."), options: section.keepOptions,
                                   value: section.backups.keep })
        if (!section.backups.browser)
            rows = Js.appended(rows, { key: "chooseFolder", kind: "button",
                                       title: section.backups.usingDefaultFolder ? qsTr("Folder: this device's own") : qsTr("Folder"),
                                       description: section.backups.folder, text: qsTr("Choose…"), icon: "folder-open", variant: "ghost",
                                       disabled: running, extras: section.folderExtras })
        return rows
    }
    /// A field of the saved backup `i` (functions of their own: a list's element read after a call
    /// does not compile).
    function backupText(i: int, field: string): string {
        return "" + AppController.routeText(section.backups.backups[i], field)
    }
    function backupFlag(i: int, field: string): bool {
        return AppController.routeFlag(section.backups.backups[i], field)
    }
    /// The saved backups from `i` on, each its time, size and what it is, its buttons at its end;
    /// then "Restore from a file…" — made backwards (a list held across a call does not compile).
    function backupRows(i: int): list<var> {
        if (i >= section.backups.backups.length)
            return section.restoreFileRow
        const when = section.backupText(i, "when")
        const size = section.backupText(i, "sizeText")
        const foreign = section.backupFlag(i, "foreign")
        const complete = section.backupFlag(i, "complete")
        const subtitle = size + (foreign ? (size !== "" ? " · " : "") + qsTr("not from this notebook") : "")
                         + (!foreign && !complete ? (size !== "" ? " · " : "") + qsTr("incomplete") : "")
        const rest = section.backupRows(i + 1)
        return Js.insertedAt(rest, 0, { key: "backup:" + i, kind: "text", title: when, description: subtitle,
                                        extras: section.exportable ? section.backupButtonsExport : section.backupButtonsPlain })
    }
    function atramentSettingsAction(action: string, args: var): void {
        actionInfo.map = args
        const on = AppController.routeFlag(actionInfo.map, "on")
        if (action === "toggle")
            section.backups.enabled = on
    }
    /// A choice or a button; a place to show goes on to SettingsView (its page scrolls).
    function groupAction(action: string, args: var, group: Item): void {
        if (action !== "choose" && action !== "click") {
            QmlCall.call3(section.settingsView, "groupAction", action, args, group)
            return
        }
        actionInfo.map = args
        const key = "" + AppController.routeText(actionInfo.map, "key")
        const value = "" + AppController.routeText(actionInfo.map, "value")
        const row = "" + AppController.routeText(actionInfo.map, "row")
        if (action === "choose" && key === "interval")
            section.backups.interval = value
        else if (action === "choose")
            section.backups.keep = Js.toNumber(value)
        else if (Js.startsWith(row, "backup:"))
            section.backupAction(key, Js.toNumber(Js.substringFrom(row, 7)))
        else
            section.clickSetting(key)
    }
    function clickSetting(key: string): void {
        if (key === "createNow")
            section.backups.createNow()
        else if (key === "dismissInterrupted")
            section.backups.dismissInterrupted()
        else if (key === "cancel")
            section.backups.cancel()
        else if (key === "chooseFolder")
            folderPicker.open()
        else if (key === "useDefaultFolder")
            section.backups.useDefaultFolder()
        else if (key === "openFolder")
            section.backups.openFolder()
        else if (key === "restoreFromFile" && section.backups.browser)
            section.backups.pickRestoreFile()
        else if (key === "restoreFromFile")
            filePicker.open()
    }
    /// A saved backup's button: what its QML row's does.
    function backupAction(key: string, i: int): void {
        const name = section.backupText(i, "name")
        const when = section.backupText(i, "when")
        const foreign = section.backupFlag(i, "foreign")
        if (key === "restore" && foreign) {
            section.foreignRestore = name
            foreignRestoreDialog.open()
        } else if (key === "restore") {
            section.backups.prepareRestore(name)
        } else if (key === "export") {
            section.backups.exportBackup(name)
        } else if (key === "delete") {
            section.deleting = name
            section.deletingForeign = foreign
            deleteDialog.message = foreign
                    ? qsTr("The backup from %1 was not made from this notebook: it may be the only copy of another one. It is deleted for good; it does not go to the trash.").arg(when)
                    : qsTr("The backup from %1 is deleted for good; it does not go to the trash.").arg(when)
            deleteDialog.open()
        }
    }
    SettingsAtramentSlot {
        id: settingsSlot
        visible: section.atrament && section.backups.available
        active: section.atrament && section.backups.available
        Layout.fillWidth: true
        settingsView: section
        heading: qsTr("Backups")
        note: section.backups.browser
              ? qsTr("Copies of this notebook as ZIP archives. They live in this browser: clearing its data removes them together with the notes. Download one to keep it elsewhere.")
              : qsTr("ZIP copies of this notebook. Sync does not carry them to your other devices.")
        rows: section.atramentRows()
        // (Its self-test: ctest tst_views_qml_atrament_backup_settings.)
        selfTestScript: "backup-settings-atrament-selftest"
        selfTestUrl: Qt.resolvedUrl("../dev/SettingsBackupsAtramentSelfTest.qml")
    }
    SettingsAtramentSlot {
        id: savedSlot
        visible: section.atrament && section.backups.available
        active: section.atrament && section.backups.available
        Layout.fillWidth: true
        Layout.topMargin: Theme.space6
        settingsView: section
        heading: qsTr("Saved backups")
        note: (section.backups.backups.length === 0 ? qsTr("No backups in this folder yet.") + " " : "")
              + qsTr("A backup ZIP from another device or folder, or one downloaded earlier.")
        rows: section.backupRows(0)
    }
    /// The saved backups' group drawn (the self-test's).
    readonly property Item savedGroup: savedSlot.group

    Connections {
        target: section.backups
        function onRestorePlanReady(plan: var) {
            if (!AppController.routeFlag(plan, "hasChanges")) {
                section.backups.dismissRestore()
                AppController.toast(qsTr("This notebook already holds exactly what the backup holds."), "info")
                return
            }
            section.plan = plan
            restoreDialog.open()
        }
    }

    BText {
        visible: !section.atrament || !section.backups.available
        Layout.fillWidth: true
        text: qsTr("Backups")
        variant: "heading"
        wrapMode: Text.Wrap
        Accessible.role: Accessible.Heading
    }
    BText {
        visible: !section.atrament || !section.backups.available
        Layout.fillWidth: true
        objectName: "backupsNote"
        wrapMode: Text.Wrap
        variant: "muted"
        text: !section.backups.available
              ? qsTr("The documentation needs no backups.")
              : section.backups.browser
                ? qsTr("Copies of this notebook as ZIP archives. They live in this browser: clearing its data removes them together with the notes. Download one to keep it elsewhere.")
                : qsTr("ZIP copies of this notebook. Sync does not carry them to your other devices.")
    }

    BCard {
        Layout.fillWidth: true
        Layout.topMargin: Theme.space1
        visible: section.backups.available && !section.atrament
        flat: Theme.compact
        padding: Theme.space5
        contentWidth: rows.implicitWidth
        contentHeight: rows.implicitHeight

        ColumnLayout {
            id: rows
            anchors.fill: parent
            spacing: Theme.compact ? Theme.space6 : Theme.space8

            ShellSettingRow {
                objectName: "backupsStatus"
                title: qsTr("Last backup")
                description: section.backups.lastBackupText !== "" ? section.backups.lastBackupText : qsTr("None yet.")
                BButton {
                    objectName: "backupsCreateNow"
                    text: qsTr("Create a backup now")
                    iconName: "hard-drive"
                    enabled: !section.backups.running
                    onClicked: section.backups.createNow()
                }
            }
            BText {
                objectName: "backupsProblem"
                Layout.fillWidth: true
                visible: text !== ""
                text: section.backups.statusText
                wrapMode: Text.Wrap
                color: section.backups.status === "failed" ? Theme.dangerText : Theme.fg
            }
            BButton {
                objectName: "backupsDismissInterrupted"
                visible: section.backups.interrupted
                text: qsTr("I have dealt with it")
                size: "small"
                variant: "ghost"
                onClicked: section.backups.dismissInterrupted()
            }
            ColumnLayout {
                objectName: "backupsProgress"
                visible: section.backups.running
                Layout.fillWidth: true
                spacing: Theme.space2
                RowLayout {
                    Layout.fillWidth: true
                    BText {
                        Layout.fillWidth: true
                        text: section.runningText()
                        variant: "muted"
                        wrapMode: Text.Wrap
                    }
                    BButton {
                        text: qsTr("Stop")
                        size: "small"
                        variant: "ghost"
                        onClicked: section.backups.cancel()
                    }
                }
                BProgressBar {
                    Layout.fillWidth: true
                    indeterminate: section.backups.progress <= 0
                    value: section.backups.progress
                }
            }
            BSwitch {
                objectName: "backupsEnabled"
                Layout.fillWidth: true
                text: qsTr("Automatic backups")
                description: qsTr("Checked when the notebook opens and every hour while Brulion runs. Nothing is written when nothing changed.")
                iconName: "hard-drive"
                checked: section.backups.enabled
                onToggled: section.backups.enabled = checked
            }
            ShellSettingRow {
                title: qsTr("How often")
                BSegmented {
                    objectName: "backupsInterval"
                    accessibleName: qsTr("How often")
                    model: [{ value: "daily", text: qsTr("Every day") }, { value: "weekly", text: qsTr("Every week") }]
                    currentValue: section.backups.interval
                    onActivated: (value) => section.backups.interval = value
                }
            }
            ShellSettingRow {
                title: qsTr("How many to keep")
                description: qsTr("The oldest go after a new backup has been made.")
                BSegmented {
                    objectName: "backupsKeep"
                    accessibleName: qsTr("How many to keep")
                    model: section.backups.keepChoices
                    currentValue: section.backups.keep
                    onActivated: (value) => section.backups.keep = value
                }
            }
            ShellSettingRow {
                objectName: "backupsFolderRow"
                visible: !section.backups.browser
                title: section.backups.usingDefaultFolder ? qsTr("Folder: this device's own") : qsTr("Folder")
                description: section.backups.folder
                BButton {
                    objectName: "backupsChooseFolder"
                    text: qsTr("Choose…")
                    iconName: "folder-open"
                    size: "small"
                    variant: "ghost"
                    enabled: !section.backups.running
                    onClicked: folderPicker.open()
                }
                BButton {
                    objectName: "backupsDefaultFolder"
                    visible: !section.backups.usingDefaultFolder
                    text: qsTr("Use the default")
                    size: "small"
                    variant: "ghost"
                    enabled: !section.backups.running
                    onClicked: section.backups.useDefaultFolder()
                }
                BButton {
                    objectName: "backupsOpenFolder"
                    visible: section.backups.canOpenFolder
                    text: qsTr("Open")
                    size: "small"
                    variant: "ghost"
                    onClicked: section.backups.openFolder()
                }
            }
        }
    }

    BText {
        Layout.fillWidth: true
        Layout.topMargin: Theme.space4
        visible: section.backups.available && !section.atrament
        text: qsTr("Saved backups")
        variant: "label"
        wrapMode: Text.Wrap
        Accessible.role: Accessible.Heading
    }
    BText {
        objectName: "backupsEmpty"
        Layout.fillWidth: true
        visible: section.backups.available && !section.atrament && section.backups.backups.length === 0
        text: qsTr("No backups in this folder yet.")
        variant: "muted"
        wrapMode: Text.Wrap
    }
    ColumnLayout {
        objectName: "backupsList"
        Layout.fillWidth: true
        visible: section.backups.available && !section.atrament
        spacing: 0

        Repeater {
            model: section.backups.backups

            BListItem {
                id: row
                // (WorkspaceBackups.backups' rows.)
                required property string name
                required property string when
                required property string sizeText
                required property bool foreign
                required property bool complete
                Layout.fillWidth: true
                objectName: "backupRow"
                iconName: "hard-drive"
                text: when
                subtitle: sizeText + (foreign ? (sizeText !== "" ? " · " : "") + qsTr("not from this notebook") : "")
                          + (!foreign && !complete ? (sizeText !== "" ? " · " : "") + qsTr("incomplete") : "")
                Accessible.description: name
                trailing: RowLayout {
                    spacing: 0
                    BIconButton {
                        objectName: "backupRestore"
                        size: "small"
                        variant: "ghost"
                        iconName: "rotate-ccw"
                        label: qsTr("Restore the backup from %1").arg(row.when)
                        enabled: !section.backups.running
                        onClicked: {
                            if (row.foreign) {
                                section.foreignRestore = row.name
                                foreignRestoreDialog.open()
                            } else {
                                section.backups.prepareRestore(row.name)
                            }
                        }
                    }
                    BIconButton {
                        objectName: "backupExport"
                        visible: section.backups.browser || section.backups.canShare
                        size: "small"
                        variant: "ghost"
                        iconName: section.backups.browser ? "download" : "share"
                        label: section.backups.browser ? qsTr("Download the backup from %1").arg(row.when)
                                                       : qsTr("Share the backup from %1").arg(row.when)
                        onClicked: section.backups.exportBackup(row.name)
                    }
                    BIconButton {
                        objectName: "backupDelete"
                        size: "small"
                        variant: "ghost"
                        iconName: "trash-2"
                        label: qsTr("Delete the backup from %1").arg(row.when)
                        enabled: !section.backups.running
                        onClicked: {
                            section.deleting = row.name
                            section.deletingForeign = row.foreign
                            deleteDialog.message = row.foreign
                                    ? qsTr("The backup from %1 was not made from this notebook: it may be the only copy of another one. It is deleted for good; it does not go to the trash.").arg(row.when)
                                    : qsTr("The backup from %1 is deleted for good; it does not go to the trash.").arg(row.when)
                            deleteDialog.open()
                        }
                    }
                }
            }
        }
    }

    BButton {
        objectName: "backupsRestoreFromFile"
        Layout.topMargin: Theme.space2
        visible: section.backups.available && !section.atrament
        text: qsTr("Restore from a file…")
        iconName: "folder-open"
        variant: "ghost"
        enabled: !section.backups.running
        onClicked: {
            if (section.backups.browser)
                section.backups.pickRestoreFile()
            else
                filePicker.open()
        }
    }
    BText {
        Layout.fillWidth: true
        visible: section.backups.available && !section.atrament
        text: qsTr("A backup ZIP from another device or folder, or one downloaded earlier.")
        variant: "muted"
        wrapMode: Text.Wrap
    }

    FilePicker {
        id: filePicker
        objectName: "backupsFileDialog"
        title: qsTr("Choose a backup to restore")
        fileMode: FilePicker.OpenFile
        nameFilters: AppController.isAndroid ? [] : [qsTr("ZIP archives (*.zip)")]
        dark: Theme.dark
        colors: Theme.colors
        onAccepted: section.backups.prepareRestoreFromFile(selectedFile)
    }

    FilePicker {
        id: folderPicker
        objectName: "backupsFolderDialog"
        title: qsTr("Choose a folder for backups")
        fileMode: FilePicker.OpenFolder
        dark: Theme.dark
        colors: Theme.colors
        onAccepted: section.backups.chooseFolder(selectedFolder)
    }

    BConfirmDialog {
        id: restoreDialog
        objectName: "backupsRestoreConfirm"
        parent: T.Overlay.overlay
        title: section.restoreTitle()
        message: qsTr("%n file(s) will be replaced by the backup's version.", "", AppController.routeInt(section.plan, "changed", 0))
                 + " " + qsTr("%n file(s) will come back.", "", AppController.routeInt(section.plan, "recreated", 0))
                 + " " + qsTr("%n file(s) the backup does not hold will go to the trash.", "", AppController.routeInt(section.plan, "trashed", 0))
        detail: section.restoreSource()
                + (AppController.routeFlag(section.plan, "incomplete") ? qsTr("This backup is not known to be complete, so files it does not hold stay where they are.") + " " : "")
                + (AppController.routeInt(section.plan, "tooLarge", 0) > 0
                   ? qsTr("%n file(s) are too large to restore and stay as they are.", "", AppController.routeInt(section.plan, "tooLarge", 0)) + " " : "")
                + qsTr("A safety backup of the notebook as it is now is made first. Replaced notes stay in the version history as well; other files only in the safety backup.")
        confirmText: qsTr("Restore")
        destructive: true
        onAccepted: section.backups.confirmRestore()
        onRejected: section.backups.dismissRestore()
    }

    BConfirmDialog {
        id: deleteDialog
        objectName: "backupsDeleteConfirm"
        parent: T.Overlay.overlay
        title: qsTr("Delete this backup?")
        confirmText: qsTr("Delete")
        destructive: true
        onAccepted: section.backups.remove(section.deleting, section.deletingForeign)
    }

    BConfirmDialog {
        id: foreignRestoreDialog
        objectName: "backupsForeignRestoreConfirm"
        parent: T.Overlay.overlay
        title: qsTr("Use a backup from another notebook?")
        message: qsTr("This backup was not made from this notebook as it is now: it comes from another notebook of the same name, or from this one when it lay in another folder. Restoring it may replace this notebook's notes with another notebook's.")
        confirmText: qsTr("Continue")
        destructive: true
        onAccepted: section.backups.prepareRestore(section.foreignRestore, true)
    }
}
