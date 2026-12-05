pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// BlockPartFoldCount — what a collapsed block hides, counted: a "2 hidden" pill after its text's
// last line (DESIGN.md "Folds": the fold says that something is hidden and how much — the UX
// benchmark's round 3, `outline`: "nothing says that children are hidden or how many"; round 4:
// the bare "· 2" read as small — a Layer 3 capsule at Label size, a control, not a footnote), made by a
// BlockDelegate Loader through BlockParts.part("FoldCount") only for a collapsed block shown and not
// edited. A click on it unfolds the block. Where the text's end is not known (a rich text of several
// lines) it stands after the text's column, on its first line. Its texts keep BlockDelegate's
// translation context.
Item {
    id: count
    final property BlockDelegate block: BlockViews.ancestor(count, 2) as BlockDelegate
    /// BlockDelegate's text (the Loader's `textContent`), where the count follows its end.
    property BlockText text
    /// Where the text ends (BlockText.measureEnd), measured again when the text changes size or content.
    readonly property bool known: count.text !== null && count.text.endX >= 0
    function place(): void {
        if (count.text !== null)
            count.text.measureEnd()
    }
    onTextChanged: placeLater.restart()
    Connections {
        target: count.text
        function onWidthChanged(): void { placeLater.restart() }
        function onImplicitHeightChanged(): void { placeLater.restart() }
        function onShownHtmlChanged(): void { placeLater.restart() }
        function onTextItemChanged(): void { placeLater.restart() }
        function onTintedChanged(): void { placeLater.restart() }
        function onRunsItemChanged(): void { placeLater.restart() }
        function onTintedEditChanged(): void { placeLater.restart() }
    }
    // The drawn text laid out again (its first layout may come after the count is made).
    Connections {
        target: count.text !== null ? count.text.runsItem : null
        function onLayoutChanged(): void { placeLater.restart() }
    }
    Connections {
        target: count.text !== null ? count.text.tintedEdit : null
        function onContentHeightChanged(): void { placeLater.restart() }
        function onContentWidthChanged(): void { placeLater.restart() }
    }
    // (After the text's layout: a TextEdit lays out when it is next polished.)
    Later {
        id: placeLater
        onTriggered: count.place()
    }
    readonly property string names: qsTranslate("BlockDelegate", "%n hidden block(s)", "", count.block.hiddenCount)

    // (Not known: at the end of the text's column, on its first line.)
    x: count.text === null ? 0 : count.text.x + (count.known ? count.text.endX : count.text.width) + Theme.space1
    y: count.text === null ? 0 : count.text.y + (count.known ? count.text.endY : 0)
    width: label.implicitWidth + 2 * Theme.space2 + Theme.space1
    height: count.text !== null && count.text.lineHeightPx > 0 ? count.text.lineHeightPx : label.implicitHeight + 6

    Accessible.role: Accessible.Button
    Accessible.name: count.names
    Accessible.onPressAction: count.block.controller.toggleFold(count.block.index)

    Rectangle {
        objectName: "foldCountPill"
        x: Theme.space1
        width: parent.width - Theme.space1
        height: label.implicitHeight + 4
        anchors.verticalCenter: parent.verticalCenter
        radius: height / 2
        color: countHover.hovered ? Theme.bgHover : Theme.chipNeutralBg
        border.width: 1
        border.color: Theme.borderSubtle
    }
    Text {
        id: label
        objectName: "foldCount"
        x: Theme.space1 + Theme.space2
        anchors.verticalCenter: parent.verticalCenter
        textFormat: Text.PlainText
        text: qsTranslate("BlockDelegate", "%n hidden", "", count.block.hiddenCount)
        font.family: Theme.fontUi
        font.pixelSize: Theme.textSm
        font.weight: Theme.weightMedium
        font.features: { "tnum": 1 }
        color: countHover.hovered ? Theme.fg : Theme.fgMuted
    }
    HoverHandler {
        id: countHover
        enabled: !Theme.touchUi
        cursorShape: Qt.PointingHandCursor
    }
    TapHandler {
        onTapped: count.block.controller.toggleFold(count.block.index)
    }
    BToolTip {
        visible: countHover.hovered
        text: count.names
    }
}
