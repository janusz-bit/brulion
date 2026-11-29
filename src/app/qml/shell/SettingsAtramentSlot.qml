pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// SettingsAtramentSlot — where SettingsView puts a group drawn by Atrament (docs/ATRAMENT.md "The
// views in Atrament (M3)", step 9): SettingsAtramentGroup loaded by its file (it names AtramentView,
// built only where Atrament is) while `active`, its heading, note and rows bound, as tall as the
// group. A dev self-test (its editor script, `--editor-script`, and its file) is loaded once the
// group is there, given SettingsView and the group.
Item {
    id: slot

    /// SettingsView (the group's actions go to its functions).
    property Item settingsView
    property string heading
    property string note
    property list<var> rows: []
    /// The dev self-test: the editor script that starts it ("": none) and its file.
    property string selfTestScript
    property url selfTestUrl
    /// Loaded at all (Appearance's page: only while the settings are drawn by Atrament).
    property bool active: true
    /// The group drawn (null until it is loaded).
    readonly property Item group: groupLoader.item as Item
    property var selfTestValues: ({})

    implicitHeight: groupLoader.implicitHeight

    Loader {
        id: groupLoader
        width: parent.width
        active: slot.active
        source: slot.active ? "SettingsAtramentGroup.qml" : ""
        onLoaded: QmlCall.set(groupLoader.item, "settingsView", slot.settingsView)
    }
    Binding { target: groupLoader.item; property: "heading"; value: slot.heading }
    Binding { target: groupLoader.item; property: "note"; value: slot.note }
    Binding { target: groupLoader.item; property: "rows"; value: slot.rows }
    // Dev: in developer builds only (the file is there only in them).
    Loader {
        id: selfTest
        active: slot.selfTestScript !== "" && DevTools.editorScript === slot.selfTestScript && slot.group !== null
        onActiveChanged: {
            if (!selfTest.active)
                return
            slot.selfTestValues = { settingsView: slot.settingsView, group: slot.group }
            selfTest.setSource(slot.selfTestUrl, slot.selfTestValues)
        }
    }
}
