pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// ShellSidebarAtramentTree — ShellSidebar's page tree drawn by Atrament (`--atrament-views` until its
// menu and its drag are in; docs/ATRAMENT.md "the shell's slice 5"): the rows of
// its FolderTreeModel as views/atrament/pagetree.h draws them, in the place of the ListView's rows
// (ShellSidebar loads it by file name where Atrament is built). What a row asks goes to
// ShellSidebar's atramentAction(), which does what its BListItem rows do.
AtramentView {
    id: tree

    /// ShellSidebar (an Item: its function is called by name).
    property Item sidebar
    /// The current route's page (selected, made the current row and shown).
    property string currentPath

    view: "pagetree"
    focus: true
    textColor: Theme.fg
    mutedColor: Theme.fgMuted
    linkColor: Theme.link
    backgroundColor: Theme.bgPane
    viewLook: ({
        background: Theme.bgPane,
        text: Theme.fg,
        muted: Theme.fgMuted,
        faint: Theme.fgFaint,
        accent: Theme.accent,
        guide: Theme.guideOnSunken,
        hover: Theme.bgHover,
        pressed: Theme.bgPressed,
        selected: Theme.bgSelected,
        rowHeight: Theme.touchUi ? Theme.touchTarget : Theme.listItemHeightDense,
        rowHeightTwoLine: Theme.listItemHeightTwoLine,
        inset: Theme.touchUi ? 14 : 10,
        endPadding: Theme.touchUi ? 12 : 8,
        step: Theme.touchUi ? 18 : 14,
        deepStep: 8,
        gap: Theme.touchUi ? 14 : 10,
        sideMargin: 0, // (the ListView's margins place it)
        iconSize: Theme.iconSize,
        textSize: Theme.textBase,
        smallSize: Theme.textSm,
        radius: Theme.radius,
        current: tree.currentPath,
        uiFamily: Theme.fontUi
    })
    Accessible.role: Accessible.List
    Accessible.name: qsTranslate("ShellSidebar", "Pages")
    onViewAction: (action, args) => QmlCall.call2(tree.sidebar, "atramentAction", action, args)

    // Dev: the tree's self-test (ctest tst_views_qml_atrament_pagetree), from its file in developer
    // builds only.
    Loader {
        id: selfTest
        active: DevTools.editorScript === "sidebar-tree-atrament-selftest"
        source: Qt.resolvedUrl("../dev/SidebarTreeAtramentSelfTest.qml")
        onLoaded: QmlCall.set(selfTest.item, "view", tree)
        Binding {
            target: selfTest.item
            property: "model"
            value: tree.viewModel
            when: selfTest.item !== null
        }
    }
}
