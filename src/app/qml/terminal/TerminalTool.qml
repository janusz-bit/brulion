pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Brulion

// TerminalTool — a tool of TerminalPanel's tab strip (docs/CODE-TERMINAL.md "The panel"): its icon
// and, with `labelled` (a wide panel), its name beside it at Label size — as the thread bar's
// toggles (DESIGN.md "Components" → "Terminal strip") —, the tooltip with its key, the name its
// accessible name. UX benchmark round 7, `agent-terminal`: "the tab strip's split/layout icons small
// and unlabelled" (j03, j09). Icon only when narrow or on touch; at least 28 px high either way.
//
//   TerminalTool { iconName: "columns-2"; label: qsTr("Split right"); shortcut: …; labelled: true }
T.AbstractButton {
    id: tool

    required property string label
    /// The name shown beside the icon ("" = `label`): a shorter word where the tooltip says more.
    property string shortText: ""
    property string iconName
    property string shortcut
    /// The name beside the icon.
    property bool labelled: false

    implicitWidth: Math.max(implicitHeight, toolRow.implicitWidth + 2 * Theme.space2)
    implicitHeight: Theme.touchUi ? Theme.touchTarget : Theme.controlHeightSm
    focusPolicy: Theme.touchUi ? Qt.StrongFocus : Qt.TabFocus
    hoverEnabled: !Theme.touchUi
    opacity: tool.enabled ? 1 : Theme.disabledOpacity

    Accessible.role: Accessible.Button
    Accessible.name: tool.label
    Accessible.description: tool.shortcut
    Accessible.checkable: tool.checkable
    Accessible.checked: tool.checked

    background: Rectangle {
        radius: Theme.radius
        color: tool.down ? Theme.bgPressed : tool.checked ? Theme.accentBg : tool.hovered ? Theme.bgHover : "transparent"
        Behavior on color { ColorAnimation { duration: Theme.durationFast } }
        BFocusRing {
            visible: tool.visualFocus
            targetRadius: Theme.radius
        }
    }
    contentItem: Item {
        RowLayout {
            id: toolRow
            anchors.centerIn: parent
            spacing: Theme.space1 + 2
            BIcon {
                name: tool.iconName
                size: Theme.iconSize
                color: tool.checked ? Theme.accent : tool.hovered || tool.down ? Theme.fg : Theme.fgMuted
            }
            BText {
                objectName: "terminalToolText"
                visible: tool.labelled
                text: tool.shortText !== "" ? tool.shortText : tool.label
                font.pixelSize: Theme.textSm
                font.weight: tool.checked ? Font.DemiBold : Font.Medium
                color: tool.checked || tool.hovered || tool.down ? Theme.fg : Theme.fgMuted
            }
        }
    }

    // Touch: a long press shows the name (there is no hover).
    property bool _touchTip: false
    onPressAndHold: if (Theme.touchUi) tool._touchTip = true

    Loader {
        active: tool.hovered || tool.visualFocus || tool._touchTip
        sourceComponent: BToolTip {
            parent: tool
            text: tool.label
            shortcut: tool.shortcut
            visible: ((tool.hovered && !tool.down) || tool.visualFocus) && !Theme.touchUi || tool._touchTip
            onClosed: tool._touchTip = false
        }
    }
}
