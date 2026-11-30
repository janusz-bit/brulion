pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// ShellStatusBarAtrament — the status bar drawn by Atrament (Settings → Editor,
// AppSettings.viewsAtrament, or `--atrament-views`; docs/ATRAMENT.md "The views in Atrament (M3)",
// step 12, the shell's slice 2): ShellStatusBar's items as views/atrament/statusbar.h draws them,
// made by ShellStatusBar (`barItems`), a click going to its atramentAction(). A press leaves the
// keyboard where it was (the editor keeps it), as ShellStatusBar's own items do. Loaded by file
// name where Atrament is built (it names AtramentView).
AtramentView {
    id: atramentBar

    /// ShellStatusBar (an Item: its functions are called by name).
    property Item statusBar
    property list<var> barItems: []

    view: "statusbar"
    focusOnPress: false
    activeFocusOnTab: false // (its items are no Tab stops yet: docs/ATRAMENT.md slice 2's "Not yet")
    viewLook: ({
        background: Theme.bgSunken,
        line: Theme.paneLines ? Theme.borderSubtle : "transparent",
        hover: Theme.bgHover,
        pressed: Theme.bgPressed,
        keyFill: Theme.bgElevated,
        keyFrame: Theme.borderStrong,
        keyText: Theme.fgMuted,
        paddingStart: Theme.space2,
        paddingEnd: Theme.space3,
        gap: Theme.space3,
        itemPaddingX: Theme.space1,
        dotGap: Theme.space1 + 2,
        iconGap: Theme.space1,
        theme: Theme.atramentTokens,
        label: qsTranslate("ShellStatusBar", "Status bar"), // (ShellStatusBar's own name of the bar)
        items: atramentBar.barItems
    })
    onViewAction: (action, args) => QmlCall.call2(atramentBar.statusBar, "atramentAction", action, args)

    // Dev: the bar's self-test (ctest tst_views_qml_atrament_statusbar), from its file in developer
    // builds only.
    Loader {
        id: selfTest
        // (Set from the start: a loaded file's item given the bar, as the gallery's self-tests.)
        active: DevTools.editorScript === "statusbar-atrament-selftest"
        source: Qt.resolvedUrl("../dev/StatusBarAtramentSelfTest.qml")
        onLoaded: QmlCall.set(selfTest.item, "bar", atramentBar)
        // (ShellStatusBar gives itself once this bar is made: after the self-test is.)
        Binding {
            target: selfTest.item
            property: "statusBar"
            value: atramentBar.statusBar
            when: selfTest.item !== null
        }
    }
}
