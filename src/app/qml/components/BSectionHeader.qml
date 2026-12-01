pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Templates as T
import Brulion

// BSectionHeader — small heading above a group (sidebar "Favorites", settings sections),
// optionally collapsible, with a count and an action button.
//
//   BSectionHeader { text: qsTr("Favorites"); count: 4; collapsible: true; expanded: favOpen
//                    onExpandedToggled: (open) => favOpen = open
//                    actionIcon: "plus"; actionLabel: qsTr("Add"); onActionClicked: add() }
T.AbstractButton {
    id: control

    property int count: -1
    property bool collapsible: false
    property bool expanded: true
    property string actionIcon
    property string actionLabel
    /// The title as written, a Label (DESIGN.md "Sentence Case": Inter 500, the count in mono) in
    /// place of the small capitals: every header in the new look.
    property bool sentenceCase: Theme.newLook
    /// The title as shown.
    readonly property string shownText: sentenceCase ? text : Js.toUpperCase(text)

    signal actionClicked()
    /// The user expanded/collapsed the section (click, Space). Bind `expanded` to your state
    /// and update it here: the binding is kept. Without a binding the header keeps the state.
    signal expandedToggled(bool expanded)

    implicitWidth: Math.max(160, implicitContentWidth + leftPadding + rightPadding)
    // A touch target on touch UIs, collapsible or not (it is a button either way).
    implicitHeight: Math.max(Theme.touchUi ? Theme.touchTarget : 28,
                             implicitContentHeight + topPadding + bottomPadding)
    leftPadding: Theme.touchUi ? 14 : 10
    rightPadding: 4
    focusPolicy: collapsible ? Qt.StrongFocus : Qt.NoFocus
    hoverEnabled: collapsible && !Theme.touchUi

    Accessible.role: collapsible ? Accessible.Button : Accessible.Heading
    Accessible.name: text
    // (Accessible has no expanded state in Qt 6.11: say it in the description.)
    Accessible.description: collapsible ? (expanded ? qsTr("expanded") : qsTr("collapsed")) : ""

    onClicked: {
        if (!collapsible)
            return
        const next = !expanded
        control.expandedToggled(next)
        if (expanded !== next)
            expanded = next
    }

    contentItem: Item {
        implicitHeight: Math.max(title.implicitHeight, actionButton.visible ? actionButton.implicitHeight : 0)
        implicitWidth: row.implicitWidth + (actionButton.visible ? actionButton.implicitWidth : 0)

        Row {
            id: row
            y: Math.round(parent.height / 2) - Math.round(height / 2)
            spacing: 6
            Text {
                id: title
                y: Math.round(parent.height / 2) - Math.round(height / 2)
                textFormat: Text.PlainText
                text: control.shownText
                font.family: Theme.fontUi
                font.pixelSize: control.sentenceCase ? Theme.textSm : Theme.textXs
                font.weight: control.sentenceCase ? Theme.weightMedium : Theme.weightSemiBold
                font.letterSpacing: control.sentenceCase ? 0 : 0.6
                color: control.hovered ? Theme.fg : Theme.fgMuted
            }
            Text {
                y: Math.round(parent.height / 2) - Math.round(height / 2)
                visible: control.count >= 0
                textFormat: Text.PlainText
                text: control.count
                font.family: control.sentenceCase ? Theme.fontMono : Theme.fontUi
                font.pixelSize: Theme.textXs
                color: Theme.fgFaint
            }
            BIcon {
                y: Math.round(parent.height / 2) - Math.round(height / 2)
                name: control.collapsible ? "chevron-down" : ""
                size: 12
                color: Theme.fgFaint
                rotation: control.expanded ? 0 : -90
                Behavior on rotation { NumberAnimation { duration: Theme.durationFast } }
            }
        }

        BIconButton {
            id: actionButton
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            visible: control.actionIcon !== ""
            iconName: control.actionIcon
            label: control.actionLabel
            size: "small"
            onClicked: control.actionClicked()
        }
    }

    background: Rectangle {
        radius: Theme.radiusSm
        color: control.collapsible && control.hovered ? Theme.bgHover : "transparent"
        BFocusRing {
            visible: control.visualFocus
            targetRadius: Theme.radiusSm
            inset: true
        }
    }
}
