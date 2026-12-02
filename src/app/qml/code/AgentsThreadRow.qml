import QtQuick
import Brulion

// AgentsThreadRow — a thread of Agenci's "Czeka na Ciebie" / "Pracują" in the new look (a row of
// Workspace.activeThreads or of a device opened in "Urządzenia": DeviceThreads' roles): its title, a
// meta line in the UI's font naming its device, its project, its state and the files its last turn
// changed ("laptop · sklep · zakończony · 2 pliki"), a spinner while it runs, a violet "Czeka na Ciebie" chip while it asks. A click opens
// it where it lives (the chat view, or Code mode for a thread of a project).
BListItem {
    id: row

    required property int index
    required property string deviceName
    required property bool thisDevice
    required property string path
    required property string title
    required property string threadKind
    required property string project
    required property string state
    required property bool waitingForYou
    required property string status
    required property int changedFiles
    /// Shown in its section (the list's Repeater gives every active thread to both sections).
    property bool shown: true
    /// The "Czeka na Ciebie" chip while it asks (not in that section itself: its heading says so).
    property bool chip: true
    property string current

    signal openRequested(string path, bool code)

    readonly property bool running: row.state === "running" || row.state === "queued"

    function stateText(): string {
        switch (row.state) {
        case "asking": return qsTr("asks")
        case "queued": return qsTr("waits")
        case "running": return qsTr("works")
        case "failed": return qsTr("failed")
        }
        return qsTr("ended")
    }
    function metaText(): string {
        const where = row.thisDevice ? qsTr("this device") : row.deviceName
        const what = row.project !== "" ? where + " · " + row.project + " · " + row.stateText() : where + " · " + row.stateText()
        return row.changedFiles > 0 ? what + " · " + qsTr("%n file(s)", "changed by the thread's last turn", row.changedFiles) : what
    }

    objectName: "agentsThread_" + row.title
    visible: row.shown
    text: row.title
    subtitle: row.metaText()
    subtitleColor: Theme.fgFaint
    iconName: row.waitingForYou ? "circle-help" : row.threadKind === "code" ? "code" : "message-circle"
    iconColor: row.waitingForYou || row.running ? Theme.agent : Theme.fgMuted
    strong: row.waitingForYou
    dense: true
    selected: row.path === row.current
    trailing: Row {
        BBadge {
            objectName: "agentsThreadWaiting"
            visible: row.waitingForYou && row.chip
            text: qsTr("Waiting for you")
            variant: "agent"
        }
        BSpinner {
            visible: row.running && !row.waitingForYou
            running: row.running && row.visible
            size: Theme.iconSizeSm
            calm: true
        }
    }
    onClicked: row.openRequested(row.path, row.threadKind === "code")
}
