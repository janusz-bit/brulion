pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Templates as T
import Brulion

// Main — Brulion's window. Shows, by AppController.status: the splash (boot, loading), the
// intro (IntroView, first start) and the onboarding (no vault yet), an error screen (the vault could not be opened) or the AppShell
// (docs/UI.md). Applies the user's settings to the design system (theme, fonts, motion) and
// the window size to Theme (narrow/compact layouts), hosts the toasts and handles window
// requests: show/raise (tray, second launch, notification tap), close to the tray, quit, the
// tray calendar (ShellTrayCalendar, created on first use).
//
// Edge-to-edge (Android): the window draws behind the status and navigation bars — its top and
// bottom padding is 0 and the shell's bars pad themselves with the SafeArea margins. The on-screen
// keyboard: AppShell lifts its content above it (KeyboardInsets), toasts stay above it, the
// focused form field is scrolled above it (BKeyboardFocusKeeper); a simulated keyboard
// (--keyboard <px>, tests) is drawn as a grey block.
ApplicationWindow {
    id: window

    width: 1180
    height: 780
    minimumWidth: 320
    minimumHeight: 420
    visible: !AppController.startHidden
    title: Workspace.isOpen ? Workspace.name + " — Brulion" : "Brulion"
    color: Theme.bg
    font.family: Theme.fontUi
    font.pixelSize: Theme.textBase
    topPadding: 0
    bottomPadding: 0

    // ---- Settings → design system ---------------------------------------------------------
    Binding { target: Theme; property: "windowWidth"; value: window.width }
    Binding { target: Theme; property: "windowHeight"; value: window.height }
    // --theme (screenshots) wins over the setting.
    Binding { target: Theme; property: "mode"; value: AppSettings.themeMode; when: DevTools.theme === "" }
    // --accent / --surface / --density (screenshots) win over the settings too.
    Binding { target: Theme; property: "accentName"; value: AppSettings.accentColor; when: DevTools.accentName === "" }
    Binding { target: Theme; property: "customAccent"; value: AppSettings.customAccent; when: DevTools.accentName === "" }
    Binding { target: Theme; property: "lightSurface"; value: AppSettings.lightSurface; when: DevTools.lightSurface === "" }
    Binding { target: Theme; property: "darkSurface"; value: AppSettings.darkSurface; when: DevTools.darkSurface === "" }
    Binding { target: Theme; property: "density"; value: AppSettings.density; when: DevTools.density === "" }
    // The new look and its outline style (--new-look, --outline-style win).
    Binding { target: Theme; property: "newLook"; value: AppSettings.newLook || DevTools.newLook }
    Binding { target: Theme; property: "outlineStyle"; value: AppSettings.outlineStyle; when: DevTools.outlineStyle === "" }
    // Font families: not in the browser (Qt there knows only its bundled DejaVu fonts).
    Binding { target: Theme; property: "uiFontFamily"; value: DeviceInfo.platform === "wasm" ? "" : AppSettings.uiFontFamily }
    Binding { target: Theme; property: "editorFontFamily"; value: DeviceInfo.platform === "wasm" ? "" : AppSettings.editorFontFamily }
    Binding { target: Theme; property: "monoFontFamily"; value: DeviceInfo.platform === "wasm" ? "" : AppSettings.editorMonoFamily }
    Binding { target: Theme; property: "lineSpacing"; value: AppSettings.editorLineSpacing }
    // (--new-look: serif as the new look's default when the device never chose a font, as
    // AppSettings.editorFont gives with the setting on.)
    Binding {
        target: Theme; property: "editorFont"
        value: DevTools.newLook && "" + AppSettings.value("editor/font", "") === "" ? "serif" : AppSettings.editorFont
    }
    Binding { target: Theme; property: "fontScale"; value: AppSettings.fontScale }
    Binding { target: Theme; property: "editorFontSize"; value: AppSettings.editorFontSize }
    Binding { target: Theme; property: "reducedMotion"; value: AppSettings.reducedMotion || DevTools.reducedMotion }
    Binding { target: DatesHelper; property: "locale"; value: DevTools.language }
    Binding { target: DatesHelper; property: "weekStart"; value: Workspace.config.weekStartsOn !== undefined ? Workspace.config.weekStartsOn : 1 }
    Binding { target: AppController; property: "sidePanelAllowed"; value: !Theme.narrow }

    // The keyboard focus above the screen (docs/UI.md "Keyboard shortcuts (desktop)"): keys go
    // from the focused item up to its parents, so on the window's content item, its content
    // control or the root item no key (Tab, Escape, the Android back key) reaches the shell any
    // more. A closing popup leaves it there: it hands the focus back to what had it when it
    // opened — the content item when it opened at start-up (quick capture from a launcher or the
    // tray, while the window was not active yet) — and holds it on the root item during its exit
    // transition, after which Qt gives it to the next popup that takes the focus (a submenu's
    // menu) or to the content item, though not always (some sequences of closing dialogs and
    // menus left it on the root item until a click). Give the focus back to the screen then —
    // at once, or, while a popup that takes the focus is shown (closing too), once its
    // transitions are over (asked again while such a popup stays and the focus above).
    onActiveFocusItemChanged: {
        if (window.focusAboveStage())
            focusBack.restart()
    }
    function focusAboveStage(): bool {
        const focused = window.activeFocusItem
        if (focused === null)
            return false
        for (let p = stage.parent; p !== null; p = p.parent) {
            if (p === focused)
                return true
        }
        return false
    }
    function giveFocusBack(): void {
        if (!window.focusAboveStage())
            return
        if (DeviceInfo.focusPopupShown(stage))
            focusBackLater.restart()
        else
            stage.forceActiveFocus()
    }
    Later {
        id: focusBack
        onTriggered: window.giveFocusBack()
    }
    Timer {
        id: focusBackLater
        interval: Theme.durationSlow + 120
        onTriggered: window.giveFocusBack()
    }

    // Back from a page's own window (docs/UI.md "Tabs, split view and windows"): navigation goes to
    // this window's focused tab again.
    onActiveChanged: if (active && AppController.status === "ready") AppController.mainWindowActivated()

    function showAndRaise(): void {
        if (window.visibility === Window.Minimized || !window.visible)
            window.showNormal()
        window.raise()
        window.requestActivate()
    }

    // ---- Content by status ---------------------------------------------------------------
    // The intro and the onboarding are loaded from their files (showStage()), not named here: a QML
    // file named in another one is loaded with it, and they are shown only without a notebook
    // (docs/PERFORMANCE.md "QML files loaded when first used").
    Loader {
        id: stage
        anchors.fill: parent
        focus: true
        // The app lock (docs/UI.md "App lock"): nothing of the notebook is drawn, read by a screen
        // reader or reached with the keyboard while it is locked.
        visible: !AppLock.locked
    }
    // ---- Light ⇄ dark: a fade, not a jump (docs/UI.md "Theme") -----------------------------------
    // The new theme shows at once under a veil of the old background that fades out
    // (Theme.durationSlow; at once with reduced motion), whatever switched it — the palette, the
    // rail's button, Settings → Appearance, the system. The colours themselves switch at once, so
    // nothing reads a half-switched theme.
    property color _settledBg
    property bool _settledDark
    function themeChanged(): void {
        if (Theme.dark !== window._settledDark && Theme.durationSlow > 0 && window.visible && !themeVeilFade.running) {
            themeVeil.color = window._settledBg
            themeVeilFade.restart()
        }
        settleTheme.restart()
    }
    Connections {
        target: Theme
        function onDarkChanged(): void { window.themeChanged() }
        function onBgChanged(): void { window.themeChanged() }
    }
    // (One turn later: the change's own notifications may come in any order.)
    Later {
        id: settleTheme
        onTriggered: {
            window._settledBg = Theme.bg
            window._settledDark = Theme.dark
        }
    }
    Rectangle {
        id: themeVeil
        objectName: "themeVeil"
        anchors.fill: parent
        z: 1000
        visible: opacity > 0
        opacity: 0
        Accessible.ignored: true
    }
    NumberAnimation {
        id: themeVeilFade
        target: themeVeil
        property: "opacity"
        from: 1
        to: 0
        duration: Theme.durationSlow
        easing.type: Theme.easing
    }

    /// The file the stage shows ("": a component of this file).
    property url _stageSource
    /// The stage shows what AppController.status asks for. (Imperative: a Loader with both its
    /// source and its sourceComponent bound clears what the other one just loaded.)
    function showStage(): void {
        switch (AppController.status) {
        case "ready": stage.sourceComponent = shellComponent; return
        case "error": stage.sourceComponent = errorComponent; return
        case "onboarding":
            window._stageSource = AppController.introPending ? Qt.resolvedUrl("views/IntroView.qml")
                                                             : Qt.resolvedUrl("views/OnboardingView.qml")
            stage.source = window._stageSource
            return
        default: stage.sourceComponent = splashComponent
        }
    }
    Component.onCompleted: {
        window._settledBg = Theme.bg
        window._settledDark = Theme.dark
        window.showStage()
    }
    Connections {
        target: AppController
        function onStatusChanged(): void { window.showStage() }
        function onIntroPendingChanged(): void { window.showStage() }
    }
    /// The intro is shown (Android's back key takes its steps first).
    readonly property bool introShown: AppController.status === "onboarding" && AppController.introPending
                                       && stage.item !== null

    Component { id: shellComponent; AppShell { toasts: toastHost } }
    Component { id: splashComponent; ShellSplash {} }
    Component {
        id: errorComponent
        Item {
            BEmptyState {
                anchors.centerIn: parent
                maximumWidth: 460
                iconName: "triangle-alert"
                title: qsTr("The notebook could not be opened")
                description: AppController.errorString
                actionText: qsTr("Choose another notebook")
                actionIcon: "folder-open"
                secondaryActionText: AppController.failedVaultPath !== "" ? qsTr("Try again") : ""
                onActionTriggered: AppController.showOnboarding()
                onSecondaryActionTriggered: AppController.retryOpenVault()
            }
        }
    }

    readonly property AppShell shell: stage.item as AppShell

    // The tray calendar (desktop): its own window, loaded from its file on first use; never on
    // Android or in the browser (no tray asks for it there).
    Loader {
        id: trayCalendar
        active: false
    }
    /// The calendar's window (an ApplicationWindow; null until first used).
    readonly property Window trayCalendarWindow: trayCalendar.item as Window

    function hideTrayCalendar(): void {
        if (window.trayCalendarWindow && window.trayCalendarWindow.visible)
            window.trayCalendarWindow.hide()
    }
    /// "trayCalendar" (the tray menu) opens it; "toggleTrayCalendar" (a click on the icon)
    /// closes an open one, and keeps it closed when it has just hidden itself because that very
    /// click took its activation (AppController.trayPopupShouldReopen, asked on every tray action
    /// so that an old hide never swallows a later click).
    function showTrayCalendar(toggle: bool): void {
        // Locked: the window with its lock screen instead (the calendar shows the notes' tasks).
        if (AppLock.locked) {
            window.showAndRaise()
            return
        }
        if (!trayCalendar.active) {
            trayCalendar.source = Qt.resolvedUrl("shell/ShellTrayCalendar.qml")
            trayCalendar.active = true
        }
        const popup = window.trayCalendarWindow
        if (!popup)
            return
        const reopen = AppController.trayPopupShouldReopen()
        if (popup.visible && toggle)
            popup.hide()
        else if (popup.visible || !toggle || reopen)
            QmlCall.call(popup, "open")
    }

    // The app lock's screen (ShellLockScreen: a modal popup above every other one and the toasts),
    // made once the lock is on.
    Loader {
        id: lockScreen
        active: AppLock.enabled || AppLock.locked
        source: active ? Qt.resolvedUrl("shell/ShellLockScreen.qml") : ""
    }
    Binding { target: lockScreen.item; property: "visible"; value: AppLock.locked }

    // The focused form field (settings, onboarding, dialogs) above the on-screen keyboard.
    BKeyboardFocusKeeper { window: window }

    BToastHost {
        id: toastHost
        objectName: "toastHost" // the remote control reads the toasts shown (remotecontrol.h)
        parent: T.Overlay.overlay
        anchors.fill: parent
        z: 1000
        // Above the bottom navigation and the Android navigation bar: an error toast stays
        // until closed and must not hide them.
        // While typing above the keyboard and the editing toolbar docked on it (AppShell).
        bottomMargin: Theme.space4 + (window.shell ? window.shell.toastClearance
                                                    : (parent ? parent.SafeArea.margins.bottom : 0) + KeyboardInsets.overlap)
        // While typing on a touch screen: at the top, below the status bar (at the bottom it
        // covered the line being written — the caret is kept right above the keyboard and its
        // toolbar).
        atTop: window.shell !== null && window.shell.toastsAtTop
        topMargin: Theme.space2 + (parent ? parent.SafeArea.margins.top : 0)
    }

    // A simulated on-screen keyboard (--keyboard <px>, the self-tests): a grey block with rows of
    // keys where a real one would be, above everything (screenshots show the toolbar on it).
    Loader {
        parent: T.Overlay.overlay
        z: 2000
        active: KeyboardInsets.source === "simulated" && KeyboardInsets.overlap > 0
        // (At the overlay's bottom, as wide as it.)
        y: parent ? parent.height - height : 0
        width: parent ? parent.width : 0
        height: KeyboardInsets.overlap
        sourceComponent: BKeyboardPlaceholder {}
    }

    // Toasts with a button (AppController.toastWithAction, toastRestore, toastAction): shown
    // here (onToastWithActionRequested below), their button reported back by id (no function in
    // QML: compiled).
    Connections {
        target: toastHost
        function onActionTriggered(toastId: int) {
            AppController.hostToastActionTriggered(toastId)
        }
        function onToastRemoved(toastId: int) {
            AppController.hostToastRemoved(toastId)
        }
    }

    Connections {
        target: AppController

        function onToastWithActionRequested(id: int, text: string, kind: string, actionText: string) {
            AppController.setToastHostId(id, toastHost.showToast(text, kind, actionText, -1))
        }
        function onToastRequested(text: string, kind: string) {
            // Errors (a note could not be saved, storage is missing) stay until closed.
            toastHost.showToast(text, kind, "", kind === "error" ? 0 : -1)
        }
        function onShowWindowRequested() {
            window.hideTrayCalendar()
            window.showAndRaise()
        }
        function onUiActionRequested(action: string) {
            switch (action) {
            case "toggleTheme":
                AppSettings.themeMode = Theme.dark ? "light" : "dark"
                return
            case "toggleWindow":
                window.hideTrayCalendar()
                if (window.visible && window.active)
                    window.hide()
                else
                    window.showAndRaise()
                return
            case "trayCalendar":
            case "toggleTrayCalendar":
                window.showTrayCalendar(action === "toggleTrayCalendar")
                return
            }
            // The other actions open the shell's popups (AppShell); without a vault there is none.
            if (AppController.status !== "ready" && (action === "capture" || action === "newPage"))
                toastHost.showToast(qsTr("Open a notebook first."), "warning", "", -1)
        }
    }

    // Close to the system tray (desktop): reminders keep firing while the window is hidden.
    // Android: an unhandled back key closes the window. That is a back step too (AppShell
    // handles it when it has the focus; this catches it when nothing focused took it); at home
    // the app goes to the background like any Android 12+ app instead of ending its process.
    onClosing: (close) => {
        // A shown tray calendar would keep a really closed window's app running.
        window.hideTrayCalendar()
        if (AppController.isAndroid && !AppController.quitting) {
            close.accepted = false
            // The intro: a step back first; the shell's view: its own step (a zoomed block).
            if (window.introShown && QmlCall.callFlag(stage.item, "backStep"))
                return
            if (window.shell && window.shell.viewStepBack())
                return
            if (AppController.status !== "ready" || !AppController.handleBackKey())
                AppController.moveToBackground()
            return
        }
        if (AppController.trayAvailable && AppSettings.closeToTray && !AppController.quitting) {
            close.accepted = false
            window.hide()
            AppController.hiddenToTray()
        }
    }
}
