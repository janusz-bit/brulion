pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// BToastHostAtrament — BToastHost's toasts drawn by Atrament (Settings → Editor, AppSettings.
// viewsAtrament, or `--atrament-views`; docs/ATRAMENT.md "The views in Atrament (M3)", step 12, the
// shell's slice 3): views/atrament/toasts.h over the toasts BToastHost gives (`hostToasts`), what
// they ask going to its atramentAction(). As tall as its stack (`contentHeight`: the host places
// it); a press leaves the keyboard where it was (a toast never takes it). Loaded by file name
// where Atrament is built (it names AtramentView).
AtramentView {
    id: atramentToasts

    /// BToastHost (an Item: its functions are called by name).
    property Item host
    property list<var> hostToasts: []
    property bool hostAtTop: false

    view: "toasts"
    focusOnPress: false
    activeFocusOnTab: false
    viewLook: ({
        surface: Theme.bgInverse,
        text: Theme.fgInverse,
        action: Theme.dark ? "#285f93" : "#9fc3e6", // BToast's actionColor
        hover: Theme.fgInverse.alpha(0.10),
        pressed: Theme.fgInverse.alpha(0.16),
        info: Theme.dark ? "#2c6aa3" : "#9fc3e6", // BToast's iconColor per kind
        success: Theme.dark ? "#2a6e44" : "#7fcb98",
        warning: Theme.dark ? "#835500" : "#f2b33d",
        error: Theme.dark ? "#b23c31" : "#ef7a6f",
        gap: Theme.space2,
        minHeight: Theme.touchUi ? 52 : 44,
        buttonHeight: Theme.touchUi ? Theme.touchTarget : 32,
        lineHeight: Theme.lineHeightPx(Theme.textBase, 1.4),
        compact: Theme.compact,
        atTop: atramentToasts.hostAtTop,
        theme: Theme.atramentTokens,
        dismiss: qsTranslate("BToast", "Dismiss"), // (BToast's own name of its close button)
        toasts: atramentToasts.hostToasts
    })
    onViewAction: (action, args) => QmlCall.call2(atramentToasts.host, "atramentAction", action, args)

    // Dev: the toasts' self-test (ctest tst_views_qml_atrament_toasts), from its file in developer
    // builds only.
    Loader {
        id: selfTest
        // (The main window's host: the views' own hosts are not tested twice.)
        active: DevTools.editorScript === "toasts-atrament-selftest" && atramentToasts.host !== null
                && atramentToasts.host.objectName === "toastHost"
        source: Qt.resolvedUrl("../dev/ToastsAtramentSelfTest.qml")
        onLoaded: QmlCall.set(selfTest.item, "view", atramentToasts)
        Binding {
            target: selfTest.item
            property: "host"
            value: atramentToasts.host
            when: selfTest.item !== null
        }
    }
}
