pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// BPaletteAtrament — the command palette's content drawn by Atrament (Settings → Editor,
// AppSettings.viewsAtrament, or `--atrament-views`; docs/ATRAMENT.md "The views in Atrament (M3)",
// step 12, the shell's slice 4; views/atrament/palette.h): BPalette's search row, results, empty
// state and hints in its popup's place, over its PaletteFilter. What the view asks goes to the
// palette: the query into its field (the query's store), the current row, a row activated, the
// back button closing it. As tall as its content (its height told), the popup sized by it. Loaded
// by file name where Atrament is built (it names AtramentView).
AtramentView {
    id: content

    /// BPalette (its query, its current row, activate(), close()).
    property BPalette palette
    /// The room the list may take (BPalette's limits less the search row and the hints).
    property real listRoom: 420

    view: "palette"
    viewModel: content.palette ? content.palette.filterModel : null
    focus: true
    // (The new look, DESIGN.md's palette: the matched characters in ink, not the links' blue; the
    // current row Layer 4 at night; its icon in the accent; the hints on the sunken layer.)
    viewLook: ({
        text: Theme.fg,
        muted: Theme.fgMuted,
        faint: Theme.fgFaint,
        mark: Theme.newLook ? Theme.fg : Theme.palette.link,
        selected: Theme.newLook && Theme.dark ? Theme.bgElevated2 : Theme.bgSelected,
        accent: Theme.accentText,
        sunken: Theme.bgSunken,
        hover: Theme.bgHover,
        pressed: Theme.bgPressed,
        border: Theme.border,
        caret: Theme.accent,
        selection: Theme.accent.alpha(0.25),
        keyFill: Theme.bgElevated,
        keyFrame: Theme.borderStrong,
        keyText: Theme.fgMuted,
        panelRadius: Theme.radiusLg,
        fieldHeight: Theme.touchUi ? 56 : 52,
        listRoom: content.listRoom,
        rowHeight: Theme.listItemHeight,
        rowHeightTwoLine: Theme.listItemHeightTwoLine,
        hintsHeight: 34,
        theme: Theme.atramentTokens,
        placeholder: content.palette ? content.palette.placeholderText : "",
        emptyTitle: content.palette ? content.palette.emptyTitle : "",
        emptyDescription: content.palette ? content.palette.emptyDescription : "",
        label: qsTranslate("BPalette", "Results"),
        query: content.palette ? content.palette.query : "",
        current: content.palette ? content.palette.currentIndex : 0,
        closeLabel: qsTranslate("BPalette", "Close"),
        hintNavigate: qsTranslate("BPalette", "navigate"),
        hintOpen: qsTranslate("BPalette", "open"),
        hintClose: qsTranslate("BPalette", "close"),
        fullScreen: content.palette ? content.palette.fullScreen : false,
        newLook: Theme.newLook,
        fieldAtBottom: Theme.newLook,
        group: content.palette ? content.palette.itemGroup : "",
        scope: content.palette ? content.palette.scope : "",
        scopeKeys: content.palette ? content.palette.scopeKeys : "",
        hintCommands: content.palette ? content.palette.commandsHint : ""
    })
    Accessible.role: Accessible.Pane

    MapHolder { id: args }
    onViewAction: (action, map) => {
        if (!content.palette)
            return
        args.map = map
        if (action === "query")
            content.palette.typeQuery(AppController.routeText(args.map, "text"))
        else if (action === "current")
            content.palette.currentIndex = AppController.routeInt(args.map, "row", 0)
        else if (action === "activate")
            content.palette.activate(AppController.routeInt(args.map, "row", 0))
        else if (action === "close")
            content.palette.close()
    }
    onContentHeightChanged: if (content.palette) content.palette.atramentHeight = content.contentHeight

    // Dev: the palette's self-test (ctest tst_views_qml_atrament_palette), in the shell's command
    // palette only, from its file in developer builds.
    Loader {
        id: selfTest
        active: DevTools.editorScript === "palette-atrament-selftest" && content.palette !== null
                && content.palette.objectName === "shellPalette"
        source: active ? Qt.resolvedUrl("../dev/PaletteAtramentSelfTest.qml") : ""
        onLoaded: {
            QmlCall.set(selfTest.item, "palette", content.palette)
            QmlCall.set(selfTest.item, "lines", content)
        }
    }
}
