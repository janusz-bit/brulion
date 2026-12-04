pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// BCommandPalette — Ctrl+K: run any command by typing part of its name.
//
//   BCommandPalette {
//       id: palette
//       commands: [
//           { id: "today", title: qsTr("Today's journal"), icon: "book-open", shortcut: "Ctrl+J" },
//           { id: "sync", title: qsTr("Sync now"), subtitle: qsTr("Nextcloud"), icon: "refresh-cw" }
//       ]
//       onCommandIdActivated: (id, alternate) => app.run(id)
//   }
//   Shortcut { sequence: "Ctrl+K"; onActivated: palette.open() }
//
// Each command: { id?, title, subtitle?, icon?, shortcut?, enabled?, keywords? }. Disabled commands
// (enabled: false) are hidden. `keywords` (comma-separated) find a command by other words; strong
// matches come first and a weak guess is never preselected (BPalette.strongFirst). Activating
// closes the palette, then emits commandIdActivated(id, alternate) (its `id` as text, "" without
// one; `alternate`: with Shift+Enter, the command's other way).
BPalette {
    id: control

    property list<var> commands

    signal commandIdActivated(string id, bool alternate)

    items: UiModels.enabledRows(commands)
    placeholderText: qsTr("Type a command…")
    emptyTitle: qsTr("No matching commands")
    defaultIcon: "command"
    strongFirst: true
    itemGroup: qsTr("Commands")
    scope: qsTr("Commands")

    onRowActivated: (row) => control.commandIdActivated(control.itemString(row, "id"), control.alternate)
}
