pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// BlockPartFoldArrow — the fold arrow of a block that has one, made by a BlockDelegate Loader through
// BlockParts.part("FoldArrow") (blockviews.h: one component for every block of every editor, not one in
// each block). It finds its block once, when it is made: BlockViews.ancestor() (the Loader, then
// the block). Its texts keep BlockDelegate's translation context.
Item {
    id: foldArrow
    objectName: "foldArrow"
    final property BlockDelegate block: BlockViews.ancestor(foldArrow, 2) as BlockDelegate
    // Shown on every parent, not only under the pointer (UX benchmark round 5: "only appears on
    // hover, so collapsing is undiscoverable by sight"): at rest in ink faint (≥ 3:1 as a non-text
    // element on every surface, tst_themepalette), ink muted while folded or under the block's
    // pointer, ink under its own (DESIGN.md "Folds").
    Accessible.role: Accessible.Button
    Accessible.name: foldArrow.block.collapsed ? qsTranslate("BlockDelegate", "Expand") : qsTranslate("BlockDelegate", "Collapse")

    BIcon {
        anchors.centerIn: parent
        // (In the arrow column's middle: the target reaches further left than the column.)
        anchors.horizontalCenterOffset: (foldArrow.width - foldArrow.block.editor.arrowColumn) / 2
        name: "chevron-right"
        size: Theme.iconSizeSm
        color: arrowHover.hovered ? Theme.fg : foldArrow.block.collapsed || foldArrow.block.hovered ? Theme.fgMuted
                                                                                                    : Theme.fgFaint
        rotation: foldArrow.block.collapsed ? 0 : 90
        Behavior on rotation { NumberAnimation { duration: Theme.durationFast; easing.type: Theme.easing } }
    }
    // Touch: a 44 px hit area around the small arrow (the bullet, stacked above, keeps the
    // part that overlaps it).
    Item {
        anchors.centerIn: parent
        width: Theme.touchUi ? Theme.touchTarget : parent.width
        height: Theme.touchUi ? Theme.touchTarget : parent.height
        HoverHandler { id: arrowHover; cursorShape: Qt.PointingHandCursor }
        TapHandler {
            id: arrowTap
            onTapped: foldArrow.block.controller.toggleFold(foldArrow.block.index)
        }
        // Its name and key (Ctrl+.) when the mouse rests on it (created then).
        Loader {
            active: arrowHover.hovered && !Theme.touchUi
            sourceComponent: BToolTip {
                parent: foldArrow
                text: foldArrow.Accessible.name
                shortcut: "Ctrl+."
                visible: true
            }
        }
    }
}
