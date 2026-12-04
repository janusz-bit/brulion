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
//       onCommandIdActivated: (id, alternate, argument) => app.run(id)
//   }
//   Shortcut { sequence: "Ctrl+K"; onActivated: palette.open() }
//
// Each command: { id?, title, subtitle?, icon?, shortcut?, enabled?, keywords? }. Disabled commands
// (enabled: false) are hidden. `keywords` (comma-separated) find a command by other words; strong
// matches come first and a weak guess is never preselected (BPalette.strongFirst). Activating
// closes the palette, then emits commandIdActivated(id, alternate, argument) (its `id` as text, ""
// without one; `alternate`: with Shift+Enter, the command's other way; `argument`: the row's
// `argument`, "" without one). `argumentRows`: rows of a command typed with its argument ("new page
// Ideas": CommandModel.argumentRows(query)), listed first and preselected. Before anything is typed
// it lists startGroups: the commands run from it last (AppSettings.recentCommands, the shell's
// runPaletteCommand notes them), then a few likely ones by what they do.
BPalette {
    id: control

    property list<var> commands

    /// Rows of a command typed with its argument ({ id, title, subtitle?, icon?, argument }).
    property list<var> argumentRows

    signal commandIdActivated(string id, bool alternate, string argument)

    items: UiModels.enabledRows(commands)
    placeholderText: qsTr("Type a command…")
    emptyTitle: qsTr("No matching commands")
    defaultIcon: "command"
    strongFirst: true
    itemGroup: qsTr("Commands")
    scope: qsTr("Commands")
    extraResults: control.argumentRows
    extrasFirst: true
    // Before anything is typed it lists `startGroups` (the shell's: CommandModel.startGroups), the
    // footer saying the rest is a word away.
    startHint: qsTr("Type to search every command")

    onRowActivated: (row) => control.commandIdActivated(control.itemString(row, "id"), control.alternate,
                                                        control.itemString(row, "argument"))
}
