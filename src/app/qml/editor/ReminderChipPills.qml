pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// ReminderChipPills — the pills of a text's ⏰ / ⏰! reminder chips (MarkdownHighlighter's
// `chipShapes`), under the text: put it inside the TextEdit (z -1), with ReminderChipAreas over the
// text for what a click on one does. InlineEditor (an edited block) and SourceEditor (source mode).
Item {
    id: pills

    required property MarkdownHighlighter highlighter
    /// A pill reaches this far beyond its text on each side.
    property real padding: 2

    // (over the whole text: a chip's place is the text's)
    anchors.fill: parent
    z: -1
    Repeater {
        model: pills.highlighter.chipShapes
        delegate: Rectangle {
            required property richTextPill modelData
            x: modelData.x - pills.padding
            y: modelData.y
            width: modelData.width + 2 * pills.padding
            height: modelData.height
            radius: height / 2
            antialiasing: true
            color: modelData.color
        }
    }
}
