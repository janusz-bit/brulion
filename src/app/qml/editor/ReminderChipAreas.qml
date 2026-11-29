pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// ReminderChipAreas — over a text's ⏰ / ⏰! reminder chips (MarkdownHighlighter's `chipShapes`; the
// pills under the text are ReminderChipPills): each chip's words ("⏰ jutro 18:00"; the text keeps
// the token as written) and what a click, a tap, a right-click or a long press on it does —
// `activated(from, to)`, `menuRequested(from, to, area, x, y)` with the token's range in the text —,
// and the keys and the caret's snap that treat a chip as one unit (chipKey(), chipSnap()).
// InlineEditor (an edited block) and SourceEditor (source mode) say what the signals do.
Item {
    id: areas

    required property TextEdit target
    required property MarkdownHighlighter highlighter
    /// A chip takes clicks (InlineEditor: while its block is edited).
    property bool active: true
    /// Vim's command modes: the keys are Vim's, not the chips'.
    property bool vimCommands: false
    /// A pill reaches this far beyond its text on each side (as ReminderChipPills).
    property real padding: 2
    /// The text's font (the chips' words are drawn in it).
    required property font textFont

    // Over the whole text: a pointer reaches only what is inside its parent's bounds. Inside the
    // TextEdit, or a sibling over it (SourceEditor: `anchors.fill` the TextEdit, above the touch
    // UIs' tap handler) — its coordinates are the text's either way.
    anchors.fill: parent

    signal activated(int from, int to)
    signal menuRequested(int from, int to, Item area, real x, real y)

    FontMetrics { id: metrics; font: areas.textFont }

    Repeater {
        model: areas.highlighter.chipShapes
        delegate: MouseArea {
            id: chipArea
            required property richTextPill modelData
            objectName: "reminderChipArea"
            x: modelData.x - areas.padding
            y: modelData.y
            width: modelData.width + 2 * areas.padding
            height: modelData.height
            enabled: areas.active
            hoverEnabled: !Theme.touchUi
            cursorShape: Qt.PointingHandCursor
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            Accessible.role: Accessible.Button
            Accessible.name: qsTr("Change reminder")
            Accessible.description: modelData.label
            /// The chip's words ("⏰ jutro 18:00"; the text keeps the token as written).
            readonly property string label: modelData.label
            onClicked: (mouse) => {
                if (mouse.button === Qt.RightButton)
                    areas.menuRequested(modelData.from, modelData.to, chipArea, mouse.x, mouse.y)
                else
                    areas.activated(modelData.from, modelData.to)
            }
            // A finger held on it: its menu (no click follows).
            onPressAndHold: (mouse) => {
                if (Theme.touchUi)
                    areas.menuRequested(modelData.from, modelData.to, chipArea, mouse.x, mouse.y)
                else
                    mouse.accepted = false
            }
            Text {
                objectName: "reminderChipLabel"
                x: areas.padding
                y: chipArea.modelData.baseline - chipArea.modelData.y - metrics.ascent
                textFormat: Text.PlainText
                text: chipArea.modelData.label
                font: areas.textFont
                color: chipArea.modelData.textColor
            }
        }
    }

    /// The keys that treat a reminder chip as one unit (the TextEdit's Keys.onPressed): Left /
    /// Right over it, with Shift its whole text selected, Backspace / Delete remove it. False: not
    /// at a chip.
    function chipKey(key: int, modifiers: int): bool {
        if (!highlighter.reminderChips || vimCommands || target.preeditText !== ""
                || (modifiers & (Qt.AltModifier | Qt.MetaModifier)) !== 0)
            return false
        const shift = (modifiers & Qt.ShiftModifier) !== 0
        // (Typed copies: the TextEdit's own, read through a reference, cannot be compared or kept.)
        const pos = 0 + target.cursorPosition
        const selected = 0 + target.selectionStart !== 0 + target.selectionEnd
        let other = -1
        switch (key) {
        case Qt.Key_Left:
            other = highlighter.chipEndingAt(pos)
            break
        case Qt.Key_Right:
            other = highlighter.chipStartingAt(pos)
            break
        case Qt.Key_Backspace:
            if (!selected && !shift)
                other = highlighter.chipEndingAt(pos)
            if (other >= 0)
                target.remove(other, pos)
            return other >= 0
        case Qt.Key_Delete:
            if (!selected && !shift)
                other = highlighter.chipStartingAt(pos)
            if (other >= 0)
                target.remove(pos, other)
            return other >= 0
        default:
            return false
        }
        if (other < 0 || (selected && !shift))
            return false
        if (shift)
            target.moveCursorSelection(other, TextEdit.SelectCharacters)
        else
            target.cursorPosition = other
        return true
    }
    /// A caret inside a chip goes to its end (where it is drawn); a selection's moving end goes
    /// over the whole chip. True when it moved.
    function chipSnap(): bool {
        if (!highlighter.reminderChips || target.preeditText !== "")
            return false
        const pos = 0 + target.cursorPosition
        const to = highlighter.chipToAround(pos)
        if (to < 0)
            return false
        const start = 0 + target.selectionStart
        const end = 0 + target.selectionEnd
        if (start === end) {
            target.cursorPosition = to
            return true
        }
        const anchor = pos === end ? start : end
        target.moveCursorSelection(anchor < pos ? to : highlighter.chipFromAround(pos), TextEdit.SelectCharacters)
        return true
    }
}
