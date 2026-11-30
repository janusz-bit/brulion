pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// ShellBottomNavAtrament — the phone's bottom navigation drawn by Atrament (Settings → Editor,
// AppSettings.viewsAtrament, or `--atrament-views`; docs/ATRAMENT.md "The views in Atrament (M3)",
// step 12, the shell's first slice): ShellBottomNav's capsule as views/atrament/bottomnav.h draws
// it, its items made by ShellBottomNav (`items`), a tap going to its atramentAction(). Loaded by
// file name where Atrament is built (it names AtramentView).
AtramentView {
    id: bar

    /// ShellBottomNav (an Item: its functions are called by name).
    property Item nav
    property list<var> navItems: []
    property real navBottomInset: 0

    view: "bottomnav"
    viewLook: ({
        background: Theme.bg,
        elevated: Theme.bgElevated,
        borderSubtle: Theme.borderSubtle,
        accentBg: Theme.accentBg,
        accentText: Theme.accentText,
        muted: Theme.fgMuted,
        pressed: Theme.bgPressed,
        hover: Theme.bgHover,
        badge: Theme.accentSolid,
        onBadge: Theme.fgOnAccent,
        theme: Theme.atramentTokens,
        label: qsTranslate("ShellBottomNav", "Navigation"), // (ShellBottomNav's own name of the bar)
        bottomInset: bar.navBottomInset,
        items: bar.navItems
    })
    onViewAction: (action, args) => QmlCall.call2(bar.nav, "atramentAction", action, args)

    // Dev: the bar's self-test (ctest tst_views_qml_atrament_bottomnav), from its file in developer
    // builds only.
    Loader {
        id: selfTest
        // (Set from the start: a loaded file's item given the bar, as the gallery's self-tests.)
        active: DevTools.editorScript === "bottomnav-atrament-selftest"
        source: Qt.resolvedUrl("../dev/BottomNavAtramentSelfTest.qml")
        onLoaded: QmlCall.set(selfTest.item, "bar", bar)
    }
}
