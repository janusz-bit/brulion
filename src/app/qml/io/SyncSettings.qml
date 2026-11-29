pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Brulion

// SyncSettings — the "Sync" section of SettingsView: the state of both ways at a glance
// (Syncthing, Nextcloud with "Sync now", waiting conflicts), the way to the sync center,
// and the Nextcloud account form itself.
//
//   SyncSettings { Layout.fillWidth: true }
//
// Drawn by Atrament with the other settings (`atrament`): its first card a group it hosts.
ColumnLayout {
    id: section

    readonly property WorkspaceSync sync: Workspace.sync

    Layout.fillWidth: true
    spacing: Theme.space2

    /// Drawn by Atrament (SettingsView's settingsAtrament, docs/ATRAMENT.md "The views in Atrament
    /// (M3)", step 9): the first card as a SettingsAtramentSlot hosted by this section (groupAction
    /// below; a place to show goes on to SettingsView); the deletion guard, the Nextcloud form and
    /// the encryption card stay QML under it.
    property bool atrament: false
    property Item settingsView
    readonly property list<var> noRows: []
    readonly property list<var> syncCenterRow: [{ key: "syncCenter", kind: "button", title: qsTr("Sync center"),
                                                  description: qsTr("Status, Syncthing setup, conflicts and merging."),
                                                  text: qsTr("Open"), icon: "folder-sync", variant: "primary" }]
    MapHolder { id: actionInfo }
    function syncthingText(): string {
        const text = "" + AppController.routeText(section.sync.syncthing, "text")
        if (text !== "")
            return text
        return Workspace.syncthingFolder ? qsTr("This notebook folder is shared with Syncthing.")
                                         : qsTr("Not shared. Syncthing keeps a folder the same on all devices, without a server.")
    }
    function deviceFolderText(): string {
        if (!AppSettings.deviceFolderLinked)
            return qsTr("None. Choose the folder Syncthing-Fork syncs, and this notebook stays in sync with it.")
        return section.sync.deviceFolder && section.sync.statusText !== ""
               ? qsTr("“%1”: %2").arg(AppSettings.deviceFolderName).arg(section.sync.statusText)
               : "“" + AppSettings.deviceFolderName + "”"
    }
    function nextcloudText(): string {
        if (section.sync.deviceFolder)
            return qsTr("Off for this notebook: it syncs with a folder of the phone.")
        return section.sync.statusText !== "" ? section.sync.statusText : qsTr("Not set up. Fill in the account below.")
    }
    /// The card's rows: Syncthing (Active), the phone's folder (Android), Nextcloud and "Sync now"
    /// (turning while it syncs), conflicts, the event log, the sync center.
    function atramentRows(): list<var> {
        // (Plain values first; each row's object made at its call.)
        const syncthing = section.syncthingText()
        const folder = section.deviceFolderText()
        const nextcloud = section.nextcloudText()
        const conflicts = qsTr("%n note(s) changed on two devices at once.", "", section.sync.conflictCount)
        const log = Logs.problemCount > 0
                    ? qsTr("%n warning(s) or error(s) since the app started. Every step of the sync, to check or to send.", "", Logs.problemCount)
                    : qsTr("Every step of the sync, to check or to send.")
        const syncing = section.sync.state === "syncing"
        const phoneFolder = AppController.deviceFoldersAvailable && Workspace.isOpen && AppController.inAppStorage(Workspace.rootPath)
        let rows = section.noRows
        if (!AppController.isWasm)
            rows = Js.appended(rows, { key: "syncthing", kind: Workspace.syncthingFolder ? "badge" : "text", title: "Syncthing",
                                       description: syncthing, text: qsTr("Active"), tone: "success" })
        if (phoneFolder)
            rows = Js.appended(rows, { key: "deviceFolder", kind: "button", title: qsTr("Folder on this phone"), description: folder,
                                       text: AppSettings.deviceFolderLinked ? qsTr("Show") : qsTr("Choose…"), icon: "folder-sync" })
        if (section.sync.active && !section.sync.deviceFolder)
            rows = Js.appended(rows, { key: "syncNow", kind: "button", title: "Nextcloud", description: nextcloud,
                                       text: qsTr("Sync now"), icon: "refresh-cw", busy: syncing })
        else
            rows = Js.appended(rows, { key: "nextcloud", kind: "text", title: "Nextcloud", description: nextcloud })
        if (section.sync.conflictCount > 0)
            rows = Js.appended(rows, { key: "conflicts", kind: "button", title: qsTr("Conflicts"), description: conflicts,
                                       text: qsTr("Merge"), icon: "git-merge" })
        rows = Js.appended(rows, { key: "eventLog", kind: "button", title: qsTr("Event log"), description: log,
                                   text: qsTr("Open"), icon: "scroll-text" })
        return Js.concat(rows, section.syncCenterRow)
    }
    function atramentSettingsAction(action: string, args: var): void { }
    /// A button; a place to show goes on to SettingsView (its page scrolls).
    function groupAction(action: string, args: var, group: Item): void {
        if (action !== "click") {
            QmlCall.call3(section.settingsView, "groupAction", action, args, group)
            return
        }
        actionInfo.map = args
        section.clickSetting("" + AppController.routeText(actionInfo.map, "key"))
    }
    function clickSetting(key: string): void {
        if (key === "deviceFolder")
            AppController.navigate({ view: "sync", tab: "syncthing" })
        else if (key === "syncNow")
            section.sync.syncNow()
        else if (key === "conflicts")
            AppController.navigate({ view: "sync", tab: "conflicts" })
        else if (key === "eventLog")
            AppController.navigate({ view: "logs", group: "sync" })
        else if (key === "syncCenter")
            AppController.navigate({ view: "sync" })
    }
    SettingsAtramentSlot {
        visible: section.atrament
        active: section.atrament
        Layout.fillWidth: true
        settingsView: section
        heading: qsTr("Sync")
        note: qsTr("Keep this notebook the same on all your devices – through Syncthing or your own Nextcloud.")
        rows: section.atramentRows()
        // (Its self-test: ctest tst_views_qml_atrament_sync_settings.)
        selfTestScript: "sync-settings-atrament-selftest"
        selfTestUrl: Qt.resolvedUrl("../dev/SettingsSyncAtramentSelfTest.qml")
    }

    BText {
        visible: !section.atrament
        Layout.fillWidth: true
        text: qsTr("Sync")
        variant: "heading"
        wrapMode: Text.Wrap
        Accessible.role: Accessible.Heading
    }
    BText {
        visible: !section.atrament
        Layout.fillWidth: true
        text: qsTr("Keep this notebook the same on all your devices – through Syncthing or your own Nextcloud.")
        variant: "muted"
        wrapMode: Text.Wrap
    }

    BCard {
        visible: !section.atrament
        Layout.fillWidth: true
        Layout.topMargin: Theme.space1
        // Laid out like SettingsView's groups: rows divided by hairlines, flat on phones.
        flat: Theme.compact
        padding: Theme.space5
        contentWidth: syncRows.implicitWidth
        contentHeight: syncRows.implicitHeight
        ColumnLayout {
            id: syncRows
            anchors.fill: parent
            spacing: Theme.compact ? Theme.space6 : Theme.space8

            ShellSettingRow {
                visible: !AppController.isWasm
                title: "Syncthing"
                description: section.sync.syncthing.text ? "" + section.sync.syncthing.text
                             : Workspace.syncthingFolder ? qsTr("This notebook folder is shared with Syncthing.")
                             : qsTr("Not shared. Syncthing keeps a folder the same on all devices, without a server.")
                BBadge {
                    visible: Workspace.syncthingFolder
                    text: qsTr("Active")
                    variant: "success"
                }
            }
            // Android, a notebook in the app's storage: the folder of the phone it syncs with.
            ShellSettingRow {
                objectName: "settingsDeviceFolder"
                visible: AppController.deviceFoldersAvailable && Workspace.isOpen && AppController.inAppStorage(Workspace.rootPath)
                title: qsTr("Folder on this phone")
                description: !AppSettings.deviceFolderLinked
                             ? qsTr("None. Choose the folder Syncthing-Fork syncs, and this notebook stays in sync with it.")
                             : section.sync.deviceFolder && section.sync.statusText !== ""
                               ? qsTr("“%1”: %2").arg(AppSettings.deviceFolderName).arg(section.sync.statusText)
                               : "“" + AppSettings.deviceFolderName + "”"
                BButton {
                    text: AppSettings.deviceFolderLinked ? qsTr("Show") : qsTr("Choose…")
                    iconName: "folder-sync"
                    size: "small"
                    onClicked: AppController.navigate({ view: "sync", tab: "syncthing" })
                }
            }
            ShellSettingRow {
                title: "Nextcloud"
                description: section.sync.deviceFolder ? qsTr("Off for this notebook: it syncs with a folder of the phone.")
                             : section.sync.statusText !== "" ? section.sync.statusText
                             : qsTr("Not set up. Fill in the account below.")
                BButton {
                    visible: section.sync.active && !section.sync.deviceFolder
                    text: qsTr("Sync now")
                    iconName: "refresh-cw"
                    size: "small"
                    busy: section.sync.state === "syncing"
                    onClicked: section.sync.syncNow()
                }
            }
            ShellSettingRow {
                visible: section.sync.conflictCount > 0
                title: qsTr("Conflicts")
                description: qsTr("%n note(s) changed on two devices at once.", "", section.sync.conflictCount)
                BButton {
                    text: qsTr("Merge")
                    iconName: "git-merge"
                    size: "small"
                    onClicked: AppController.navigate({ view: "sync", tab: "conflicts" })
                }
            }
            ShellSettingRow {
                title: qsTr("Event log")
                description: Logs.problemCount > 0
                             ? qsTr("%n warning(s) or error(s) since the app started. Every step of the sync, to check or to send.", "", Logs.problemCount)
                             : qsTr("Every step of the sync, to check or to send.")
                BButton {
                    text: qsTr("Open")
                    iconName: "scroll-text"
                    size: "small"
                    onClicked: AppController.navigate({ view: "logs", group: "sync" })
                }
            }
            ShellSettingRow {
                title: qsTr("Sync center")
                description: qsTr("Status, Syncthing setup, conflicts and merging.")
                BButton {
                    text: qsTr("Open")
                    iconName: "folder-sync"
                    variant: "primary"
                    onClicked: AppController.navigate({ view: "sync" })
                }
            }
        }
        ShellSettingDividers { column: syncRows }
    }

    SyncDeletionGuard {
        Layout.topMargin: Theme.space2
    }

    NextcloudForm {
        Layout.topMargin: Theme.space2
        visible: !section.sync.deviceFolder
    }

    SyncEncryptionCard {
        Layout.fillWidth: true
        visible: !section.sync.deviceFolder && AppSettings.nextcloudEnabled
    }
}
