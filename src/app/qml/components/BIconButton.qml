pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Templates as T
import Brulion

// BIconButton — square icon-only button. `label` is required: it is the accessible name and
// the tooltip text (with `shortcut` shown as key caps); `toolTip`, when set, is the tooltip
// instead (an extension's button: its own tooltip, the label its name).
//
//   BIconButton { iconName: "search"; label: qsTr("Search"); shortcut: "Ctrl+Shift+F" }
//   BIconButton { iconName: "pin"; label: qsTr("Pin"); checkable: true }
//
// variant: "ghost" (default) | "secondary" (outlined) | "primary" | "danger"
// size:    "small" | "normal" (default) | "large"
// A checked (toggle) button gets a tinted background and the link colour — in ink with
// `checkedInk` (a toolbar's chosen tool in the new look: DESIGN.md "The One Job Rule", blue is the
// links'; the selected layer says it is chosen).
// `unavailable`: shown but not possible now — drawn disabled, the reason as its tooltip and
// description; it still clicks, so the click can say why with a toast (as BMenuItem).
// On touch UIs the hit area is at least Theme.touchTarget (44 px) square.
T.Button {
    id: control

    required property string label
    property string iconName
    property string variant: "ghost"
    property string size: "normal"
    property string shortcut
    property bool showToolTip: true
    property bool toolTipBelow: false
    property bool toolTipBeside: false
    /// How close to the window's edges its tooltip may go (BToolTip.edgeMargin), and the room
    /// beside its text (BToolTip.sidePadding).
    property real toolTipEdge: 6
    property int toolTipPadding: 8
    /// Its tooltip's text size (BToolTip's font; the rail's keyboard tooltip: Label size).
    property int toolTipTextSize: Theme.textSm
    /// The tooltip shows the shortcut's key caps after the name.
    property bool toolTipKeys: true
    property string unavailable: ""
    /// Checked in ink, not the link's colour (see the header).
    property bool checkedInk: false
    /// The tooltip when it says more than the label ("" = the label).
    property string toolTip: ""
    /// What the tooltip says: the label (or `toolTip`), or why the button does nothing now.
    readonly property string toolTipText: unavailable !== "" ? unavailable : toolTip !== "" ? toolTip : label
    property color iconColor: {
        if (!enabled)
            return Theme.fgMuted
        switch (variant) {
        case "primary": return Theme.buttonPrimaryFg
        case "danger": return Theme.dangerFg
        default: return control.checked ? (control.checkedInk ? Theme.fg : Theme.link) : control.hovered || control.down ? Theme.fg : Theme.fgMuted
        }
    }

    readonly property int visualSize: size === "small" ? Theme.controlHeightSm
                                    : size === "large" ? Theme.controlHeightLg
                                    : Theme.controlHeight
    readonly property int hitSize: Math.max(visualSize, Theme.touchUi ? Theme.touchTarget : 0)

    implicitWidth: hitSize
    implicitHeight: hitSize
    topInset: (hitSize - visualSize) / 2
    bottomInset: topInset
    leftInset: topInset
    rightInset: topInset
    padding: 0

    // With a mouse a toolbar's button (Qt Widgets' QToolButton): the keyboard from Tab only. A click
    // leaves it where it was (the page's editor), and no focus taken elsewhere while it is pressed
    // can cancel the press (QQuickAbstractButton::focusOutEvent ungrabs: a view built ahead, the AI
    // chat's field took it in tst_remote_control_qml findAndClick under load). On touch it takes the
    // focus as before — at the release (QStyleHints::setFocusOnTouchRelease), so nothing cancels the
    // tap — and what was typed (an input method's word being composed too) is committed before the
    // tap acts. A button whose action needs a field's typed text committed first with a mouse too (a
    // stepper's −/+ by a number field that commits on focus loss) takes Qt.StrongFocus, saying so.
    focusPolicy: Theme.touchUi ? Qt.StrongFocus : Qt.TabFocus
    hoverEnabled: !Theme.touchUi

    Accessible.role: Accessible.Button
    Accessible.name: label
    Accessible.description: unavailable !== "" ? unavailable : shortcut

    contentItem: Item {
        BIcon {
            x: Math.round(parent.width / 2) - Math.round(width / 2)
            y: Math.round(parent.height / 2) - Math.round(height / 2)
            name: control.iconName
            size: control.size === "small" ? Theme.iconSizeSm : control.size === "large" ? Theme.iconSizeLg : Theme.iconSize
            color: control.iconColor
            Behavior on color { ColorAnimation { duration: Theme.durationFast } }
        }
    }

    background: Rectangle {
        radius: Theme.radius
        antialiasing: true
        color: {
            switch (control.variant) {
            case "primary":
                return control.down ? Theme.buttonPrimaryPressed : control.hovered ? Theme.buttonPrimaryHover : Theme.buttonPrimary
            case "danger":
                return control.hovered || control.down ? Theme.dangerHover : Theme.danger
            case "secondary":
                return Theme.bgElevated
            default:
                return control.checked ? Theme.bgSelected
                     : control.down ? Theme.bgPressed
                     : control.hovered ? Theme.bgHover : "transparent"
            }
        }
        border.width: control.variant === "secondary" ? 1 : 0
        border.color: control.hovered ? Theme.borderControl : Theme.borderStrong
        Behavior on color { ColorAnimation { duration: Theme.durationFast } }

        // The state tint of an outlined button (its own colour is the fixed elevated one).
        Rectangle {
            // (Its size bound, not anchored: no QQuickAnchors object for each of hundreds.)
            width: parent.width
            height: parent.height
            radius: Theme.radius
            visible: control.variant === "secondary" && (control.checked || control.down || control.hovered)
            color: control.checked ? Theme.bgSelected : control.down ? Theme.bgPressed : Theme.bgHover
        }

        BFocusRing {
            visible: control.visualFocus
            targetRadius: Theme.radius
        }
    }

    opacity: enabled && unavailable === "" ? 1 : Theme.disabledOpacity

    // Touch: a long press shows the label (there is no hover).
    property bool _touchTip: false
    onPressAndHold: if (Theme.touchUi) _touchTip = true

    // Created on demand: lists may hold hundreds of icon buttons.
    Loader {
        active: control.showToolTip && control.label !== ""
                && (control.hovered || control.visualFocus || control._touchTip)
        sourceComponent: BToolTip {
            parent: control
            text: control.toolTipText
            shortcut: control.unavailable === "" && control.toolTipKeys ? control.shortcut : ""
            below: control.toolTipBelow
            beside: control.toolTipBeside
            edgeMargin: control.toolTipEdge
            sidePadding: control.toolTipPadding
            font.pixelSize: control.toolTipTextSize
            visible: ((control.hovered && !control.down) || control.visualFocus) && !Theme.touchUi || control._touchTip
            onClosed: control._touchTip = false
        }
    }
}
