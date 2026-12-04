pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Brulion

// AgentsDevices — Agenci's threads of every device of the user's and the devices themselves, in the
// new look (docs/REDESIGN.md "Agents" → "Your devices"; Workspace.deviceThreads, activeThreads —
// shell/devicethreads.h): "Czeka na Ciebie" (a thread asking: a question, a plan or a change to
// approve), "Pracują" (running or queued) — of the other devices, the device named in its meta line
// (this device's threads are listed once, in their project, their state on their row) —, then
// "Urządzenia": a row per other device (its kind's icon, its name, its connection in a word and a
// dot, its running and waiting counts), opening to its threads; one the notebook
// offers that is not paired yet has "Sparuj". The section's header links to Settings → AI → Devices.
// A thread opens where it lives: the chat view (or Code mode's) follows a turn of another device
// as the remote mode does a computer's. An open device offers a new conversation there
// (AgentsDeviceStartDialog).
ColumnLayout {
    id: devices

    /// The page shown now (its row selected).
    property string current
    /// The devices opened to their threads (their ids).
    property list<string> expanded

    signal opened(string path, bool code)

    spacing: 0
    visible: Workspace.deviceThreads.elsewhereRunning + Workspace.deviceThreads.elsewhereWaiting > 0
             || Workspace.deviceThreads.otherDevices > 0

    /// The address of the computer being paired (an offer's row: "<url>#offer").
    property string pairing
    /// Settings' pairing dialog filled in with an offered computer's address (in a tailnet no code is
    /// needed; else the computer's own code).
    function pairOffer(id: string): void {
        const at = Js.indexOf(id, "#")
        devices.pairing = at > 0 ? Js.substring(id, 0, at) : id
        AppController.navigate({ view: "settings", section: "ai", pairUrl: devices.pairing })
    }

    function isExpanded(id: string): bool {
        return devices.expanded.indexOf(id) >= 0
    }
    function toggle(id: string): void {
        devices.expanded = devices.isExpanded(id) ? Js.withoutString(devices.expanded, id)
                                                  : Js.appendedString(devices.expanded, id)
    }

    // "Czeka na Ciebie": what needs the user, first.
    AgentsHeading {
        Layout.fillWidth: true
        visible: Workspace.deviceThreads.elsewhereWaiting > 0
        text: qsTr("Waiting for you")
    }
    Repeater {
        model: Workspace.activeThreads
        delegate: AgentsThreadRow {
            id: waitingRow
            Layout.fillWidth: true
            shown: waitingRow.waitingForYou && !waitingRow.thisDevice
            chip: false
            current: devices.current
            onOpenRequested: (path, code) => devices.opened(path, code)
        }
    }
    // "Pracują": running or queued on another device.
    AgentsHeading {
        Layout.fillWidth: true
        visible: Workspace.deviceThreads.elsewhereRunning > 0
        text: qsTr("Working")
    }
    Repeater {
        model: Workspace.activeThreads
        delegate: AgentsThreadRow {
            id: workingRow
            Layout.fillWidth: true
            shown: !workingRow.waitingForYou && !workingRow.thisDevice
            current: devices.current
            onOpenRequested: (path, code) => devices.opened(path, code)
        }
    }
    // "Urządzenia": every other device, opening to its threads; the settings a click away.
    AgentsHeading {
        Layout.fillWidth: true
        visible: Workspace.deviceThreads.otherDevices > 0
        text: qsTr("Devices")
        // (A phone's drawer has room for the verb alone beside the heading's words.)
        action: Theme.compact ? qsTr("Manage") : qsTr("Manage devices")
        onActionTriggered: AppController.navigate({ view: "settings", section: "ai", group: "devices" })
    }
    Repeater {
        model: Workspace.deviceThreads
        delegate: AgentsDeviceRow {
            id: deviceRow
            Layout.fillWidth: true
            open: devices.isExpanded(deviceRow.deviceId)
            current: devices.current
            onToggleRequested: devices.toggle(deviceRow.deviceId)
            // (Paired in Settings → AI agents: its pairing dialog, the address filled in.)
            onPairRequested: devices.pairOffer(deviceRow.deviceId)
            onOpenRequested: (path, code) => devices.opened(path, code)
            onStartRequested: startDialog.openFor(deviceRow.index, deviceRow.deviceName, deviceRow.agents)
        }
    }
    // A new conversation on another device: opened once its app started it, else why not.
    AgentsDeviceStartDialog {
        id: startDialog
    }
    Connections {
        target: Workspace.deviceThreads
        function onStarted(deviceId: string, path: string, error: string): void {
            if (path !== "")
                devices.opened(path, false)
            else
                AppController.toast(error !== "" ? error : qsTr("The conversation could not be started there"), "error")
        }
    }
}
