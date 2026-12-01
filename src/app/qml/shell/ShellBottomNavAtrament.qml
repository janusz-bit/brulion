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
    /// The capsule's geometry, ShellBottomNav's (the new look's nav pill: 60 px, 12 px off the sides
    /// and above the gesture inset).
    property real navCapsuleHeight: 56
    property real navSideMargin: 14
    property real navBottomMargin: 6
    /// The capture button's size and its gap after the capsule (the new look).
    property real navCaptureSize: 56
    property real navCaptureGap: 8

    view: "bottomnav"
    viewLook: ({
        background: Theme.bg,
        elevated: Theme.newLook ? Theme.bgSunken : Theme.bgElevated, // (the nav pill on Layer 2)
        borderSubtle: Theme.borderSubtle,
        accentBg: Theme.accentBg,
        accentText: Theme.accentText,
        muted: Theme.newLook ? Theme.fgFaint : Theme.fgMuted,
        pressed: Theme.bgPressed,
        hover: Theme.bgHover,
        badge: Theme.accentSolid,
        onBadge: Theme.fgOnAccent,
        // The new look's nav pill (DESIGN.md): every item named, the current one on Layer 4 in ink.
        named: Theme.newLook,
        nameSize: 11,
        // (Layer 4: the new look's palette gives it as `border` — #26262b at night, #d8dde4 on paper,
        // DESIGN.md's layers; bgElevated2 is white on paper.)
        current: Theme.border,
        currentText: Theme.fg,
        // Its capture button (DESIGN.md "capture-button": coral, its "+" in the ink on coral).
        capture: Theme.accentSolid,
        onCapture: Theme.fgOnAccent,
        captureSize: bar.navCaptureSize,
        captureGap: bar.navCaptureGap,
        hairline: Theme.newLook ? 0 : 1,
        capsuleHeight: bar.navCapsuleHeight,
        sideMargin: bar.navSideMargin,
        bottomMargin: bar.navBottomMargin,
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
