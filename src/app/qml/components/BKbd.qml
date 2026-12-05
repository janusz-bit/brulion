pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// BKbd — keyboard shortcut hint drawn as key caps: BKbd { sequence: "Ctrl+Shift+F" }.
// Keys are split on "+" ("Ctrl++" works). `inverse` for use on dark tooltips/toasts.
// Hidden automatically on touch-only UIs unless `alwaysVisible`. `small`: 16-px caps (a dense row);
// `large`: caps of the Body line's height (20 px, the letter at Label size) — the palette's rows and
// its footer, read beside 14-px text (UX benchmark round 5: 16-px caps read as "tiny").
Row {
    id: kbd

    property string sequence
    property bool inverse: false
    property bool alwaysVisible: false
    property bool small: false
    property bool large: false

    readonly property list<string> keys: TextHelper.shortcutKeys(sequence)

    spacing: 3
    visible: keys.length > 0 && (alwaysVisible || !Theme.touchUi)

    Accessible.role: Accessible.StaticText
    Accessible.name: sequence

    Repeater {
        model: kbd.keys
        delegate: Rectangle {
            id: cap
            required property string modelData
            implicitHeight: kbd.large ? 20 : kbd.small ? 16 : 18
            implicitWidth: Math.max(implicitHeight, keyLabel.implicitWidth + (kbd.small ? 8 : kbd.large ? 12 : 10))
            radius: Theme.radiusXs + 1
            color: kbd.inverse ? Theme.fgInverse.alpha(0.14) : Theme.bgElevated
            border.width: kbd.inverse ? 0 : 1
            border.color: Theme.borderStrong

            // A slightly heavier bottom edge reads as a key cap.
            Rectangle {
                visible: !kbd.inverse
                x: 1
                y: cap.height - 1
                width: cap.width - 2
                height: 1
                color: Theme.borderStrong
            }

            Text {
                id: keyLabel
                x: Math.round(parent.width / 2) - Math.round(width / 2)
                y: Math.round(parent.height / 2) - Math.round(height / 2) + (kbd.inverse ? 0 : -0.5)
                textFormat: Text.PlainText
                text: cap.modelData
                color: kbd.inverse ? Theme.fgInverse : Theme.fgMuted
                font.family: Theme.fontUi
                font.pixelSize: kbd.large ? Theme.textSm : kbd.small ? Theme.textXs - 1 : Theme.textXs
                font.weight: Theme.weightMedium
            }
        }
    }
}
