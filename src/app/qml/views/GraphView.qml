pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Brulion

// GraphView — route "graph" ({path?}): the link graph of the vault (GraphModel over
// PlanningContext.vaultIndex, laid out by a C++ force simulation; GraphItem draws it). Pages,
// daily notes, #tags and pages that do not exist yet as coloured nodes (sized by their links),
// labels from a sufficient zoom (and for the highlighted neighbourhood).
//
// * zoom: wheel, pinch, +/−; pan: drag the background, arrows; fit: 0 / the house button;
// * drag a node to move it (the others follow); hover (mouse) or tap (touch) highlights it and
//   its neighbours; click — or a second tap — opens it (a tag opens the tag, a missing page is
//   created);
// * search ("/" or Ctrl+F) centres and selects a page; whole graph / local graph around a page
//   (route.path, or the selected node) with depth 1 or 2; toggles for tags, missing pages and
//   daily notes (remembered on this device);
// * the layout is computed on a worker thread (in slices in the browser) and unfolds over about
//   a second; it stops when it has settled and pauses while the view is hidden; with reduced
//   motion only the final layout is shown (a spinner while a fresh one is computed); phones and
//   the browser get a lower node cap, the browser a lower frame rate.
//
// Route parameters: path (local graph around that page), select (a node id to select —
// screenshots), depth (1–2).
//
// Contract with the shell (qml/shell/ShellRouteView.qml): `route`, optional `title`.
FocusScope {
    id: root

    property var route: ({})
    readonly property string title: localMode && focusTitle !== "" ? qsTr("Graph: %1").arg(focusTitle) : qsTr("Graph")

    readonly property bool lowEnd: DeviceInfo.mobile || DeviceInfo.platform === "wasm"
    property bool showTags: flag(AppSettings.value("graph/showTags", false))
    property bool showMissing: flag(AppSettings.value("graph/showMissing", false))
    property bool showJournals: flag(AppSettings.value("graph/showJournals", true))
    /// Pages of the templates folder link to everything they are used for: hidden by default.
    property bool showTemplates: flag(AppSettings.value("graph/showTemplates", false))
    property bool localMode: false
    property int depth: 1
    property string focusPath
    readonly property string focusTitle: focusPath !== "" ? Workspace.pageTitle(focusPath) : ""
    /// The graph drawn by Atrament (Settings → Editor, AppSettings.viewsAtrament, or `--atrament-views`;
    /// where Atrament is built): GraphAtramentCanvas over the GraphItem's place, the overlays the
    /// same (docs/ATRAMENT.md "Views of the notebook", Graph).
    readonly property bool usesAtrament: DeviceInfo.atrament && (AppSettings.viewsAtrament || DevTools.atramentViews)
    /// The drawing's state as either renderer has it: the selected and the hovered node, where the
    /// highlighted one is (the cards').
    property string drawnSelected: ""
    property string drawnHovered: ""
    property point drawnHighlight: Qt.point(0, 0)
    readonly property string selectedId: root.usesAtrament ? root.drawnSelected : graph.selectedId
    readonly property string hoveredId: root.usesAtrament ? root.drawnHovered : graph.hoveredId
    readonly property point highlightedPosition: root.usesAtrament ? root.drawnHighlight : graph.highlightedPosition
    /// The card shows the selected node (search, tap) with its buttons.
    readonly property string cardId: root.selectedId

    // What the view asks of the drawing, whichever draws it.
    function graphSelect(id: string): void {
        if (root.usesAtrament && atramentGraph.item !== null) {
            root.drawnSelected = id
            QmlCall.call2(atramentGraph.item, "viewCommand", "select", { id: id })
        } else {
            graph.selectedId = id
        }
    }
    function graphCommand(name: string, args: var): void {
        if (root.usesAtrament && atramentGraph.item !== null)
            QmlCall.call2(atramentGraph.item, "viewCommand", name, args)
    }
    function graphReset(): void {
        if (root.usesAtrament)
            root.graphCommand("resetView", {})
        else
            graph.resetView()
    }
    function graphZoomBy(factor: real): void {
        if (root.usesAtrament)
            root.graphCommand("zoomBy", { factor: factor })
        else
            graph.zoomBy(factor)
    }
    function graphFitAll(): void {
        if (root.usesAtrament)
            root.graphCommand("fitAll", {})
        else
            graph.fitAll()
    }
    function focusSearch(): void {
        toolbar.focusSearch()
    }
    function graphFocus(): void {
        if (root.usesAtrament && atramentGraph.item !== null)
            (atramentGraph.item as Item).forceActiveFocus()
        else
            graph.forceActiveFocus()
    }
    /// What the graph drawn by Atrament tells (views/atrament/graphview.h's actions).
    MapHolder { id: actionInfo }
    function atramentAction(action: string, args: var): void {
        actionInfo.map = args
        const id = "" + AppController.routeText(actionInfo.map, "id")
        const x = 0 + AppController.routeInt(actionInfo.map, "x", 0)
        const y = 0 + AppController.routeInt(actionInfo.map, "y", 0)
        if (action === "open") {
            root.drawnSelected = id
            root.openNode(id)
        } else if (action === "selected") {
            root.drawnSelected = id
            root.drawnHighlight = Qt.point(x, y)
        } else if (action === "hovered") {
            root.drawnHovered = id
            if (id !== "")
                root.drawnHighlight = Qt.point(x, y)
        } else if (action === "background") {
            root.drawnSelected = ""
        }
    }

    function flag(value: var): bool {
        return value === true || value === "true"
    }
    function applyRoute(): void {
        focusPath = AppController.routeText(route, "path")
        localMode = focusPath !== ""
        depth = AppController.routeText(route, "depth") === "2" ? 2 : 1
        root.graphSelect("")
        root.graphReset()
        if (AppController.routeFlag(route, "select"))
            selectTimer.restart()
    }
    // Select once the layout had a moment to unfold (screenshots of the node card).
    Timer {
        id: selectTimer
        interval: 600
        onTriggered: if (AppController.routeFlag(root.route, "select")) root.choose(AppController.routeText(root.route, "select"))
    }
    function setOption(name: string, on: bool): void {
        switch (name) {
        case "tags": showTags = on; AppSettings.setValue("graph/showTags", on); break
        case "missing": showMissing = on; AppSettings.setValue("graph/showMissing", on); break
        case "journals": showJournals = on; AppSettings.setValue("graph/showJournals", on); break
        case "templates": showTemplates = on; AppSettings.setValue("graph/showTemplates", on); break
        }
        root.graphReset()
    }
    // graphModel.nodeInfo(id): { id, kind ("page" | "journal" | "tag" | "missing"), title, path, … }.
    function setLocal(on: bool): void {
        if (on && focusPath === "" && root.selectedId !== "") {
            const path = AppController.routeText(graphModel.nodeInfo(root.selectedId), "path")
            if (path !== "")
                focusPath = path
        }
        localMode = on && focusPath !== ""
        root.graphReset()
    }
    function showLocal(id: string): void {
        const path = AppController.routeText(graphModel.nodeInfo(id), "path")
        if (path === "")
            return
        focusPath = path
        localMode = true
        root.graphSelect("")
        root.graphReset()
    }
    MapHolder { id: nodeInfo }
    function openNode(id: string): void {
        nodeInfo.map = graphModel.nodeInfo(id)
        const kind = "" + nodeInfo.map.kind
        switch (kind) {
        case "tag": AppController.openTag(Js.replaceRegExp("" + nodeInfo.map.title, "^#", "", "")); break
        case "missing": {
            // The id is the link target as written ("missing:" + name when a note has that path).
            const nodeId = "" + nodeInfo.map.id
            const name = Js.startsWith(nodeId, "missing:") ? "" + Js.sliceFrom(nodeId, 8) : nodeId
            AppController.openPage(Workspace.newPagePath(name))
            break
        }
        case "page":
        case "journal": AppController.openPage("" + nodeInfo.map.path); break
        }
    }
    function choose(id: string): void {
        root.graphSelect(id)
        if (root.usesAtrament)
            root.graphCommand("centerOn", { id: id })
        else
            graph.centerOn(id, Math.max(graph.zoom, graph.labelZoom * 1.2))
        root.graphFocus()
    }

    onRouteChanged: applyRoute()
    Component.onCompleted: {
        applyRoute()
        // Shown: the keyboard to the graph. Built ahead, hidden (ShellRouteView's preload), it
        // leaves the keyboard alone — taking it even for a moment cancelled a press elsewhere (a
        // button's focusOutEvent ungrabs); the shell gives it the keyboard when it is shown.
        if (root.visible)
            root.graphFocus()
    }
    focus: true

    GraphModel {
        id: graphModel
        // The settings before the index (Qt applies the bindings in this order): opening the view
        // builds the graph once, with them — not once per setting that differs from its default.
        showTags: root.showTags
        showMissing: root.showMissing
        showJournals: root.showJournals
        showTemplates: root.showTemplates
        focusPath: root.localMode ? root.focusPath : ""
        depth: root.depth
        locale: DatesHelper.locale
        maxNodes: root.lowEnd ? 1200 : 4000
        // Phones get 60 frames a second (the layout runs on a worker); the browser computes it on
        // the GUI thread in slices between its frames.
        frameInterval: DeviceInfo.platform === "wasm" ? 33 : 16
        reducedMotion: Theme.reducedMotion
        active: root.visible && Application.state === Qt.ApplicationActive
        vaultIndex: PlanningContext.vaultIndex
    }

    GraphItem {
        id: graph
        objectName: "graphItem"
        anchors.fill: parent
        // (The graph drawn by Atrament: this one shows nothing and takes no input.)
        visible: !root.usesAtrament
        enabled: !root.usesAtrament
        model: graphModel
        focus: true
        activeFocusOnTab: true
        touchMode: Theme.touchUi
        animationDuration: Theme.durationSlow
        labelZoom: Theme.touchUi ? 1.0 : 1.15
        // Keep the nodes clear of the toolbar (top) and the counts / zoom buttons (bottom).
        fitTopMargin: toolbar.visible ? toolbar.y + toolbar.implicitHeight + Theme.space2 : Theme.space8
        fitBottomMargin: Theme.narrow ? Theme.space12 : Theme.space10
        backgroundColor: Theme.bg
        // (The new look — docs/REDESIGN.md "Screens → Graph": the dots in ink, tags violet, the
        // links in ink faint, the highlight lit in ink, the current page coral; the legend follows.
        // GraphAtramentCanvas's look the same.)
        edgeColor: Theme.newLook ? Theme.fgFaint : Theme.fg.alpha(Theme.dark ? 0.5 : 0.42)
        highlightColor: Theme.newLook ? Theme.fg : Theme.accent
        pageColor: Theme.newLook ? Theme.fgMuted : Theme.link
        journalColor: Theme.newLook ? Theme.fgFaint : Theme.markColor("journal")
        tagColor: Theme.newLook ? Theme.tagFg : Theme.chipRecurrenceFg
        missingColor: Theme.newLook ? Theme.fgFaint : Theme.linkMissing
        focusColor: Theme.newLook ? Theme.accent : Theme.warning
        labelColor: Theme.fg
        labelBackground: Theme.bg.alpha(0.8)
        font.family: Theme.fontUi
        font.pixelSize: Theme.textXs

        Accessible.role: Accessible.Graphic
        Accessible.name: qsTr("Link graph: %n pages", "", graphModel.nodeCount)
        Accessible.description: qsTr("Use the search field to find a page.")

        onNodeActivated: (id) => root.openNode(id)
        onBackgroundTapped: selectedId = ""

        Keys.onPressed: (event) => {
            const step = 60
            switch (event.key) {
            case Qt.Key_Plus:
            case Qt.Key_Equal: graph.zoomBy(1.25); break
            case Qt.Key_Minus: graph.zoomBy(0.8); break
            case Qt.Key_0: graph.fitAll(); break
            case Qt.Key_Left: graph.panBy(step, 0); break
            case Qt.Key_Right: graph.panBy(-step, 0); break
            case Qt.Key_Up: graph.panBy(0, step); break
            case Qt.Key_Down: graph.panBy(0, -step); break
            case Qt.Key_Return:
            case Qt.Key_Enter:
                if (graph.selectedId !== "")
                    root.openNode(graph.selectedId)
                break
            case Qt.Key_Escape:
                if (graph.selectedId === "")
                    return
                graph.selectedId = ""
                break
            case Qt.Key_Slash:
                toolbar.focusSearch()
                break
            case Qt.Key_F:
                if (!(event.modifiers & Qt.ControlModifier))
                    return
                toolbar.focusSearch()
                break
            default:
                return
            }
            event.accepted = true
        }
    }

    // Drawn by Atrament (usesAtrament): loaded by file name — it exists only where Atrament is built.
    Loader {
        id: atramentGraph
        active: root.usesAtrament
        anchors.fill: parent
        source: active ? "../planning/GraphAtramentCanvas.qml" : ""
        onLoaded: {
            QmlCall.set(atramentGraph.item, "graphView", root)
            QmlCall.set(atramentGraph.item, "viewModel", graphModel)
            root.graphFocus()
        }
        Binding {
            target: atramentGraph.item
            property: "fitTop"
            value: toolbar.visible ? toolbar.y + toolbar.implicitHeight + Theme.space2 : Theme.space8
            when: atramentGraph.item !== null
        }
    }
    // Dev: the self-test of the graph drawn by Atrament (ctest tst_views_qml_atrament_graph).
    Loader {
        id: atramentSelfTest
        active: DevTools.editorScript === "graph-atrament-selftest" && atramentGraph.item !== null
        onActiveChanged: {
            if (!atramentSelfTest.active)
                return
            root.selfTestValues = { graphView: root, model: graphModel, list: atramentGraph.item }
            atramentSelfTest.setSource(Qt.resolvedUrl("../dev/GraphAtramentSelfTest.qml"), root.selfTestValues)
        }
    }
    property var selfTestValues: ({})

    // ---- Overlays ------------------------------------------------------------------------------

    GraphToolbar {
        id: toolbar
        x: Theme.narrow ? Theme.space2 : Theme.space4
        y: Theme.narrow ? Theme.space2 : Theme.space4
        width: Math.min(implicitWidth, root.width - 2 * x)
        visible: graphModel.pageCount > 0
        model: graphModel
        localMode: root.localMode
        depth: root.depth
        localAvailable: root.focusPath !== "" || root.selectedId !== ""
        showTags: root.showTags
        showMissing: root.showMissing
        showJournals: root.showJournals
        showTemplates: root.showTemplates
        onNodeChosen: (id) => root.choose(id)
        onLocalModeRequested: (on) => root.setLocal(on)
        onDepthRequested: (d) => {
            root.depth = d
            root.graphReset()
        }
        onOptionToggled: (name, on) => root.setOption(name, on)
    }

    // Hover tooltip (mouse): title and links of the node under the pointer.
    GraphNodeCard {
        visible: !Theme.touchUi && root.hoveredId !== "" && root.hoveredId !== root.selectedId
        actions: false
        info: root.hoveredId !== "" ? graphModel.nodeInfo(root.hoveredId) : ({})
        x: Math.max(Theme.space2, Math.min(root.width - width - Theme.space2, root.highlightedPosition.x + 16))
        y: Math.max(Theme.space2, Math.min(root.height - height - Theme.space2, root.highlightedPosition.y + 16))
        z: 5
    }

    // The selected node (search, tap): docked at the bottom on phones, next to the node elsewhere.
    GraphNodeCard {
        id: card
        visible: root.cardId !== "" && graphModel.indexOf(root.cardId) >= 0
        actions: true
        info: root.cardId !== "" ? graphModel.nodeInfo(root.cardId) : ({})
        // Phones: left of the zoom controls, level with their bottom (never over them).
        width: Theme.compact ? root.width - 2 * Theme.space3 - (zoomControls.visible ? zoomControls.width + Theme.space2 : 0)
                             : implicitWidth
        x: Theme.compact ? Theme.space3
                         : Math.max(Theme.space2, Math.min(root.width - width - Theme.space2, root.highlightedPosition.x + 18))
        y: Theme.compact ? Math.max(Theme.space2, (zoomControls.visible ? zoomControls.y + zoomControls.height
                                                                        : root.height - Theme.space16 - Theme.space8) - height)
                         : Math.max(Theme.space2, Math.min(root.height - height - Theme.space2, root.highlightedPosition.y + 18))
        z: 6
        onOpenRequested: root.openNode(root.cardId)
        onLocalRequested: root.showLocal(root.cardId)
        onCloseRequested: root.graphSelect("")
    }

    // Zoom controls.
    BCard {
        id: zoomControls
        visible: graphModel.nodeCount > 0
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.rightMargin: Theme.narrow ? Theme.space2 : Theme.space4
        // Phones: up from the bottom edge, within the thumb's reach and clear of the status line.
        anchors.bottomMargin: Theme.narrow ? Theme.space16 + Theme.space8 : Theme.space4
        elevation: 2
        padding: 2
        contentItem: Column {
            spacing: 0
            BIconButton {
                iconName: "plus"
                label: qsTr("Zoom in")
                shortcut: "+"
                onClicked: root.graphZoomBy(1.3)
            }
            BIconButton {
                iconName: "minus"
                label: qsTr("Zoom out")
                shortcut: "-"
                onClicked: root.graphZoomBy(1 / 1.3)
            }
            BIconButton {
                iconName: "house"
                label: qsTr("Show everything")
                shortcut: "0"
                onClicked: root.graphFitAll()
            }
            BIconButton {
                iconName: "refresh-cw"
                label: qsTr("Arrange again")
                onClicked: {
                    graphModel.relayout()
                    root.graphReset()
                }
            }
        }
    }

    // Counts (and the cap).
    Text {
        visible: graphModel.nodeCount > 0
        anchors.left: parent.left
        anchors.bottom: parent.bottom
        anchors.leftMargin: Theme.narrow ? Theme.space3 : Theme.space4
        anchors.bottomMargin: Theme.narrow ? Theme.space3 : Theme.space4
        width: Math.min(implicitWidth, root.width - zoomControls.width - 3 * Theme.space4)
        textFormat: Text.PlainText
        text: qsTr("%n nodes", "", graphModel.nodeCount) + " · " + qsTr("%n links", "", graphModel.edgeCount)
              + (graphModel.truncated ? " · " + qsTr("the %n best connected shown", "", graphModel.nodeCount) : "")
        font.family: Theme.fontUi
        font.pixelSize: Theme.textXs
        color: Theme.fgFaint
        elide: Text.ElideRight
    }

    // Legend (wide windows).
    Row {
        visible: !Theme.compact && graphModel.nodeCount > 0
        anchors.right: zoomControls.left
        anchors.rightMargin: Theme.space3
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Theme.space4 + 6
        spacing: Theme.space3
        Repeater {
            model: 4
            delegate: Row {
                id: legendItem
                required property int index
                readonly property color color: index === 0 ? graph.pageColor : index === 1 ? graph.journalColor
                                               : index === 2 ? graph.tagColor : graph.missingColor
                visible: [true, root.showJournals, root.showTags, root.showMissing][index]
                spacing: 4
                Rectangle {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 8
                    height: 8
                    radius: 4
                    color: legendItem.index === 3 ? "transparent" : legendItem.color
                    border.width: legendItem.index === 3 ? 1.5 : 0
                    border.color: legendItem.color
                }
                Text {
                    textFormat: Text.PlainText
                    text: [qsTr("Page"), qsTr("Journal"), qsTr("Tag"), qsTr("Missing page")][legendItem.index]
                    font.family: Theme.fontUi
                    font.pixelSize: Theme.textXs
                    color: Theme.fgMuted
                }
            }
        }
    }

    // ---- Empty states --------------------------------------------------------------------------
    BEmptyState {
        anchors.centerIn: parent
        width: Math.min(parent.width - 2 * Theme.space6, 420)
        visible: graphModel.pageCount === 0 && !Workspace.indexing
        iconName: "waypoints"
        title: qsTr("The graph is empty")
        description: qsTr("Pages and the [[links]] between them appear here. Link two pages to see the first connection.")
    }
    BEmptyState {
        anchors.centerIn: parent
        width: Math.min(parent.width - 2 * Theme.space6, 420)
        visible: graphModel.pageCount > 0 && graphModel.nodeCount === 0
        iconName: "filter"
        title: qsTr("Nothing to show")
        description: qsTr("All pages are hidden by the options.")
        actionText: qsTr("Show daily notes")
        onActionTriggered: root.setOption("journals", true)
    }
    BEmptyState {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: parent.top
        anchors.topMargin: Theme.space16 * 2
        width: Math.min(parent.width - 2 * Theme.space6, 420)
        visible: root.localMode && graphModel.focusMissing
        compact: true
        iconName: "file"
        title: qsTr("“%1” is not in the graph").arg(root.focusTitle)
        description: qsTr("The page was deleted or is hidden by the options. Showing the whole graph.")
    }
    BSpinner {
        anchors.centerIn: parent
        size: Theme.iconSizeLg
        visible: graphModel.pageCount === 0 && Workspace.indexing
        running: visible
    }
    // Reduced motion: a fresh layout is computed without animation; this instead of a spiral that jumps.
    BSpinner {
        objectName: "graphSettlingSpinner"
        anchors.centerIn: parent
        size: Theme.iconSizeLg
        visible: graphModel.settling && graphModel.nodeCount > 0
        running: visible
    }
}
