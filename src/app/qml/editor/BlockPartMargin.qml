pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// BlockPartMargin — a block's place on the margin of the new look (DESIGN.md "The margin", docs/UI.md
// "The margin"), made by a BlockDelegate Loader through BlockParts.part("Margin") only for a block
// with a tick or being edited. Its tick lies on the margin's axis (BlockEditor.marginRuleX), level with the
// block's first line: amber a reminder or alarm, crimson an overdue task, violet an agent's change,
// blue a sync conflict — the most urgent of the block's states (BlockListModel's marginTicks); the
// desktop shows its meta label beside it ("17:30", "−1 d"). The edited block shows the coral dot
// ringed in the page's colour instead. A click on the tick (its label on the desktop) opens what it
// marks (BlockEditor.openMarginTick: the due date's menu, the reminder's dialog); on touch a long
// press names it — every state of the block, as its accessible name does —, on the desktop the
// pointer resting on it. A tick that appears on a block already shown lands: it slides
// BlockEditor.marginSlide px in from the left and fades in over Theme.duration (at once with
// Theme.reducedMotion). Its texts keep BlockDelegate's translation context.
Item {
    id: margin
    final property BlockDelegate block: BlockViews.ancestor(margin, 2) as BlockDelegate
    readonly property BlockEditor editor: margin.block.editor
    readonly property list<var> ticks: margin.block.marginTicks
    readonly property string kind: margin.block.marginKind
    readonly property bool hasTick: kind !== "" && ticks.length > 0
    readonly property string label: hasTick ? BlockViews.textAt(ticks[0], "label") : ""
    readonly property string link: hasTick ? BlockViews.textAt(ticks[0], "link") : ""
    /// Every state of the block, the most urgent first.
    readonly property string names: margin.editor.marginNames(margin.ticks)
    readonly property real ruleX: margin.editor.marginRuleX
    readonly property real lineY: margin.block.firstLineCenter
    readonly property color tickColor: kind === "overdue" ? Theme.marginTickOverdue
                                       : kind === "agent" ? Theme.marginTickAgent
                                       : kind === "conflict" ? Theme.marginTickConflict : Theme.marginTickReminder
    readonly property color labelColor: kind === "overdue" ? Theme.dangerText
                                        : kind === "agent" ? Theme.agent
                                        : kind === "conflict" ? Theme.marginTickConflict : Theme.warningText

    // ---- A tick lands (0 → 1) ---------------------------------------------------------------------
    property real landed: 1
    NumberAnimation {
        id: landing
        target: margin
        property: "landed"
        from: 0
        to: 1
        duration: Theme.duration
        easing.type: Theme.easingEnter
    }
    function land(): void {
        if (Theme.duration <= 0 || !margin.hasTick) {
            margin.landed = 1
            return
        }
        landing.restart()
    }
    onKindChanged: if (margin.kind !== "") margin.land()
    Component.onCompleted: {
        if (margin.block.marginLands) {
            margin.block.marginLands = false
            margin.land()
        }
    }

    Text {
        id: labelText
        objectName: "marginLabel"
        readonly property real rightEdge: margin.ruleX - margin.editor.marginTickWidth / 2 - margin.editor.marginLabelGap
        visible: margin.editor.marginLabels && margin.hasTick && x >= 0
        x: Math.round(rightEdge - implicitWidth)
        y: Math.round(margin.lineY - height / 2)
        text: margin.label
        textFormat: Text.PlainText
        font.family: Theme.fontMono
        font.pixelSize: Theme.textXs
        color: margin.labelColor
        opacity: margin.landed
        Accessible.ignored: true
    }
    Rectangle {
        objectName: "marginTick"
        visible: margin.hasTick && !margin.block.editing
        x: margin.ruleX - width / 2 - margin.editor.marginSlide * (1 - margin.landed)
        y: Math.round(margin.lineY - height / 2)
        width: margin.editor.marginTickWidth
        height: margin.editor.marginTickHeight
        radius: margin.editor.marginTickRadius
        color: margin.tickColor
        opacity: margin.landed
    }
    // The edited block: the coral dot, ringed in the page's colour (over the rule).
    Rectangle {
        objectName: "marginDot"
        readonly property real size: margin.editor.marginDotSize + 2 * margin.editor.marginDotRing
        visible: margin.block.editing
        x: margin.ruleX - size / 2
        y: Math.round(margin.lineY - size / 2)
        width: size
        height: size
        radius: size / 2
        color: Theme.bg
        Rectangle {
            anchors.centerIn: parent
            width: margin.editor.marginDotSize
            height: width
            radius: width / 2
            color: Theme.marginTickEdit
        }
    }

    // What a click, a tap, a screen reader opens: the tick, with its label on the desktop.
    Item {
        id: target
        objectName: "marginTarget"
        readonly property real size: Theme.touchUi ? Theme.touchTarget : 24
        readonly property real tickLeft: margin.ruleX - Math.max(size, margin.editor.marginTickWidth) / 2
        visible: margin.hasTick
        // (Touch: from the editor's edge, left of the fold arrow and the bullet.)
        x: Theme.touchUi ? 0 : Math.max(0, labelText.visible ? Math.min(labelText.x - 2, tickLeft) : tickLeft)
        width: (Theme.touchUi ? margin.ruleX + margin.editor.marginTickWidth : tickLeft + size) - x
        y: margin.lineY - height / 2
        height: size
        Accessible.role: Accessible.Button
        Accessible.name: margin.names
        Accessible.onPressAction: margin.open()
        // (A MouseArea, not a TapHandler: it takes the press, so the bullet's wide hit area of a
        // phone under it does not zoom into the block too.)
        MouseArea {
            anchors.fill: parent
            hoverEnabled: !Theme.touchUi
            cursorShape: Qt.PointingHandCursor
            onEntered: tip.open()
            onExited: tip.close()
            onClicked: {
                // (The touch selection mode: a tap moves the selection's end here.)
                if (!margin.editor.blockTapped(margin.block.index))
                    margin.open()
            }
            onPressAndHold: tip.open()
        }
        BToolTip {
            id: tip
            text: margin.names
        }
    }
    function open(): void {
        tip.close()
        margin.editor.openMarginTick(margin.block.index, margin.kind, margin.link, target, target.width / 2, target.height)
    }
}
