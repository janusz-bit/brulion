pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Brulion

// AgentsDeviceRow — a row of Workspace.deviceThreads in Agenci's "Urządzenia" (the new look,
// docs/REDESIGN.md "Agents" → "Your devices"): a device other than this one — its kind's icon, its
// name, its connection's dot beside its word in the meta line (green online, ink faint asleep,
// offline or its app closed), its running and waiting counts; a click opens it to its threads, one the notebook offers
// that is not paired yet has "Sparuj" — or one of its threads while it is open (AgentsThreadRow). Open, a
// device this one may start threads on (its scope "start", reached or asleep, with partners named)
// offers "New conversation…" first (startRequested: AgentsDeviceStartDialog).
// This device's rows are not shown here: its threads are in "Czeka na Ciebie" / "Pracują".
ColumnLayout {
    id: row

    required property int index
    required property string rowKind
    required property string deviceId
    required property string deviceName
    required property string deviceKind
    required property bool thisDevice
    required property string connection
    required property string path
    required property string title
    required property string threadKind
    required property string project
    required property string state
    required property bool waitingForYou
    required property string status
    required property int changedFiles
    required property int running
    required property int waiting
    required property bool canStart
    required property list<var> agents
    /// Its device opened to its threads.
    property bool open: false
    property string current

    signal toggleRequested()
    signal pairRequested()
    signal startRequested()
    signal openRequested(string path, bool code)

    readonly property bool isDevice: row.rowKind === "device"

    function connectionText(): string {
        switch (row.connection) {
        case "online": return qsTr("online")
        case "asleep": return qsTr("asleep")
        case "appClosed": return qsTr("Brulion closed")
        case "notPaired": return qsTr("not paired")
        }
        return qsTr("offline")
    }
    function countsText(): string {
        if (row.waiting > 0 && row.running > 0)
            return qsTr("%1 · %2 working · %3 waiting").arg(row.connectionText()).arg(row.running).arg(row.waiting)
        if (row.waiting > 0)
            return qsTr("%1 · %2 waiting").arg(row.connectionText()).arg(row.waiting)
        if (row.running > 0)
            return qsTr("%1 · %2 working").arg(row.connectionText()).arg(row.running)
        return row.connectionText()
    }

    visible: !row.thisDevice && (row.isDevice || row.open)
    spacing: 0

    BListItem {
        objectName: "agentsDevice_" + row.deviceName
        visible: row.isDevice
        Layout.fillWidth: true
        text: row.deviceName
        // (The connection's dot beside its word: green online, ink faint else; `subtitle` says it to
        // a screen reader.)
        subtitle: row.countsText()
        subtitleMarkup: "<font color=\"" + (row.connection === "online" ? Theme.success : Theme.fgFaint).toString()
                        + "\">●</font> " + TextHelper.escapeHtml(row.countsText())
        subtitleColor: Theme.fgFaint
        iconName: row.deviceKind === "phone" ? "smartphone" : row.deviceKind === "browser" ? "globe" : "laptop"
        dense: true
        Accessible.description: row.connectionText()
        trailing: Row {
            BButton {
                objectName: "agentsDevicePair"
                visible: row.connection === "notPaired"
                size: "small"
                text: qsTr("Pair")
                onClicked: row.pairRequested()
            }
        }
        onClicked: {
            if (row.connection === "notPaired")
                row.pairRequested()
            else
                row.toggleRequested()
        }
    }
    BListItem {
        objectName: "agentsDeviceStart_" + row.deviceName
        visible: row.isDevice && row.open && row.canStart && row.agents.length > 0
                 && (row.connection === "online" || row.connection === "asleep")
        Layout.fillWidth: true
        Layout.leftMargin: Theme.space4
        text: qsTr("New conversation…")
        iconName: "plus"
        iconColor: Theme.agent
        dense: true
        onClicked: row.startRequested()
    }
    AgentsThreadRow {
        visible: !row.isDevice
        Layout.fillWidth: true
        Layout.leftMargin: Theme.space4
        index: row.index
        deviceName: row.deviceName
        thisDevice: false
        path: row.path
        title: row.title
        threadKind: row.threadKind
        project: row.project
        state: row.state
        waitingForYou: row.waitingForYou
        status: row.status
        changedFiles: row.changedFiles
        current: row.current
        onOpenRequested: (path, code) => row.openRequested(path, code)
    }
}
