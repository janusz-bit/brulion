pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Brulion

// ShellExtensionSettings — an extension's own settings (brulion.settings, docs/EXTENSIONS.md "Settings"):
// the fields it declared (ShellExtensionSettingRow: numbers, texts, switches, choices, its buttons
// and headings) with their values on this device; each change is kept at once and the extension
// reads it with brulion.setting. "Defaults" puts every one back. An extension page's state line
// opens it (AppShell.openExtensionSettings(extension)); Settings → Extensions shows the same rows
// under the extension's own.
BDialog {
    id: dialog
    objectName: "extensionSettings"

    property string extension
    readonly property list<var> noRows: []
    readonly property list<var> rows: Workspace.extensions.revision >= 0 && dialog.extension !== ""
                                      ? Workspace.extensions.settingsOf(dialog.extension) : dialog.noRows

    title: qsTr("Settings of “%1”").arg(Workspace.extensions.title(dialog.extension))
    subtitle: qsTr("Kept on this device")
    iconName: "settings"
    acceptText: qsTr("Done")
    showReject: false

    function show(extensionId: string): void {
        dialog.extension = extensionId
        dialog.open()
    }

    footerLeading: BButton {
        objectName: "extensionSettingsReset"
        variant: "ghost"
        text: qsTr("Defaults")
        onClicked: Workspace.extensions.resetSettings(dialog.extension)
    }

    BEmptyState {
        Layout.fillWidth: true
        visible: dialog.rows.length === 0
        compact: true
        iconName: "settings"
        title: qsTr("No settings")
        description: qsTr("This extension declares none (brulion.settings), or it does not run now.")
    }

    Repeater {
        model: dialog.rows
        delegate: ShellExtensionSettingRow {
            extension: dialog.extension
        }
    }
}
