pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Brulion

// AgentsDeviceStartDialog — a new conversation on another device of the user's (Agenci's
// "Urządzenia", a device opened: "New conversation…"; docs/CODE.md "The user's devices and their
// threads", 4.): one of that device's partners as it named them (DeviceThreads' `agents`, each with
// its conversations at work there) and the first message. Sent, the device's app starts it
// (Workspace.deviceThreads.start → chats/start there, through its host for a phone or the
// browser); the answer comes as deviceThreads.started — the conversation opened, or why not.
BDialog {
    id: dialog

    /// The device's row in Workspace.deviceThreads, its name and partners.
    property int row: -1
    property string deviceName
    property list<var> agents
    property string partner

    function openFor(row: int, deviceName: string, agents: list<var>): void {
        // (The first partner read before anything is set: a compiled read of the list.)
        const first = agents.length > 0 ? AppController.routeText(agents[0], "id") : ""
        dialog.row = row
        dialog.deviceName = deviceName
        dialog.agents = agents
        dialog.partner = first
        messageField.text = ""
        dialog.open()
    }
    function nameOf(id: string): string {
        for (let i = 0; i < dialog.agents.length; ++i) {
            if (AppController.routeText(dialog.agents[i], "id") === id)
                return AppController.routeText(dialog.agents[i], "name")
        }
        return id
    }

    objectName: "agentsDeviceStartDialog"
    title: qsTr("New conversation on %1").arg(dialog.deviceName)
    subtitle: qsTr("It runs there: its agent, its notebook.")
    iconName: "message-circle"
    acceptText: qsTr("Send")
    acceptEnabled: Js.trim(messageField.text) !== "" && dialog.agents.length > 0
    textEntry: true
    initialFocusItem: messageField
    onAccepted: Workspace.deviceThreads.start(dialog.row, dialog.partner, messageField.text)

    BButton {
        id: partnerButton
        objectName: "agentsDeviceStartPartner"
        size: "small"
        variant: "secondary"
        iconName: "sparkles"
        iconRight: false
        text: dialog.nameOf(dialog.partner)
        Accessible.name: qsTr("Who answers there: %1").arg(partnerButton.text)
        onClicked: partnerMenu.popup(partnerButton, 0, partnerButton.height)
    }
    BTextArea {
        id: messageField
        objectName: "agentsDeviceStartMessage"
        Layout.fillWidth: true
        Layout.preferredHeight: 120
        placeholderText: qsTr("Message")
        accessibleName: qsTr("The first message")
    }
    BMenu {
        id: partnerMenu
        Instantiator {
            model: dialog.agents
            delegate: BMenuItem {
                id: partnerItem
                required property var modelData
                readonly property string agentId: AppController.routeText(partnerItem.modelData, "id")
                readonly property int running: AppController.routeInt(partnerItem.modelData, "running", 0)
                text: partnerItem.running > 0
                      ? qsTr("%1 · %n working", "", partnerItem.running).arg(AppController.routeText(partnerItem.modelData, "name"))
                      : AppController.routeText(partnerItem.modelData, "name")
                checkable: true
                checked: dialog.partner === partnerItem.agentId
                onTriggered: dialog.partner = partnerItem.agentId
            }
            onObjectAdded: (index, object) => partnerMenu.insertItem(index, object as Item)
            onObjectRemoved: (index, object) => partnerMenu.removeItem(object as Item)
        }
    }
}
