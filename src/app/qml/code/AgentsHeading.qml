import QtQuick
import QtQuick.Layouts
import Brulion

// AgentsHeading — a section's heading of Agenci in the new look ("Czeka na Ciebie", "Pracują",
// "Urządzenia"): a caption in ink faint, a link at its end ("Zarządzaj urządzeniami").
RowLayout {
    id: heading

    property string text
    /// The link's words ("": none).
    property string action

    signal actionTriggered()

    spacing: Theme.space2
    Layout.leftMargin: Theme.space3
    Layout.rightMargin: Theme.space3
    Layout.topMargin: Theme.space3
    Layout.bottomMargin: Theme.space1

    BText {
        Layout.fillWidth: true
        text: heading.text
        variant: "caption"
        color: Theme.fgFaint
        font.weight: Font.DemiBold
        elide: Text.ElideRight
        Accessible.role: Accessible.Heading
    }
    BButton {
        objectName: "agentsHeadingAction"
        visible: heading.action !== ""
        size: "small"
        variant: "ghost"
        textColor: Theme.link
        text: heading.action
        onClicked: heading.actionTriggered()
    }
}
