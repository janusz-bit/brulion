pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Brulion

// ContentPanelSection — one fold of the side panel's accordion (ContentSidePanel, docs/UI.md
// "Side panel"): a header row — the title in sentence case, Inter 600 at body size in ink, its count
// right after it in a capsule, the chevron at the row's end (UX benchmark round 3: "small grey text
// with counts far right" read as metadata, not as the panel's sections) — that folds and unfolds
// the content below it. The content is a Component, made while
// the section is open (nothing costs anything folded: the unlinked mentions read every note, the
// local graph runs a layout). Folded or not is no setting: every panel starts afresh.
//
//   ContentPanelSection { title: qsTr("Outline"); count: 4; content: Component { … } }
ColumnLayout {
    id: section

    property string title
    /// The count after the title (-1: none).
    property int count: -1
    property bool expanded: true
    property Component content: null
    /// The content's item while open (null folded).
    readonly property Item contentItem: loader.item as Item

    spacing: 0

    T.AbstractButton {
        id: header
        objectName: section.objectName !== "" ? section.objectName + "Header" : ""
        Layout.fillWidth: true
        implicitHeight: Theme.touchUi ? Theme.touchTarget : 34
        focusPolicy: Qt.StrongFocus
        hoverEnabled: !Theme.touchUi
        leftPadding: Theme.space2
        rightPadding: Theme.space3
        Accessible.role: Accessible.Button
        Accessible.name: section.count >= 0 ? qsTr("%1, %2").arg(section.title).arg(section.count) : section.title
        Accessible.description: section.expanded ? qsTr("Expanded") : qsTr("Collapsed")
        onClicked: section.expanded = !section.expanded

        background: Rectangle {
            color: header.pressed ? Theme.bgPressed : header.hovered ? Theme.bgHover : "transparent"
            BFocusRing {
                target: header
                visible: header.visualFocus
                inset: true
            }
        }
        contentItem: RowLayout {
            spacing: Theme.space2
            Text {
                // Its whole width while the row has the room, elided only when it has not. (Two
                // fillWidth items — the title without a count and the spacer — shared the row: a
                // folded "Outline" came out "Outli…".)
                Layout.preferredWidth: Math.min(implicitWidth, Math.max(0, header.availableWidth - Theme.iconSizeSm - 2 * Theme.space2
                                                                        - (countPill.visible ? countPill.implicitWidth + Theme.space2 : 0)))
                textFormat: Text.PlainText
                text: section.title
                // Sentence case, never tracked capitals (DESIGN.md's Sentence Case Rule).
                font.family: Theme.fontUi
                font.pixelSize: Theme.textBase
                font.weight: Theme.weightSemiBold
                color: Theme.fg
                elide: Text.ElideRight
                Accessible.ignored: true
            }
            Rectangle {
                id: countPill
                objectName: "sectionCount"
                visible: section.count >= 0
                implicitWidth: Math.max(implicitHeight, countText.implicitWidth + 2 * Theme.space2)
                implicitHeight: countText.implicitHeight + 2
                radius: height / 2
                color: Theme.chipNeutralBg
                Text {
                    id: countText
                    anchors.centerIn: parent
                    textFormat: Text.PlainText
                    text: "" + section.count
                    font.family: Theme.fontUi
                    font.pixelSize: Theme.textSm
                    font.weight: Theme.weightMedium
                    font.features: { "tnum": 1 }
                    color: Theme.fgMuted
                    Accessible.ignored: true
                }
            }
            Item { Layout.fillWidth: true }
            BIcon {
                name: section.expanded ? "chevron-down" : "chevron-right"
                size: Theme.iconSizeSm
                color: header.hovered ? Theme.fg : Theme.fgMuted
            }
        }
    }

    Loader {
        id: loader
        Layout.fillWidth: true
        Layout.leftMargin: Theme.space1
        Layout.rightMargin: Theme.space1
        Layout.bottomMargin: section.expanded ? Theme.space3 : 0
        active: section.expanded
        visible: section.expanded
        sourceComponent: section.content
        Layout.preferredHeight: section.contentItem ? section.contentItem.implicitHeight : 0
    }
}
