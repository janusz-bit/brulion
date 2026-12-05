pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Brulion

// ShellStatusBar — the thin bar along the bottom of wide windows (docs/UI.md "Status bar"; the
// "Nocny" look, IDE-like): on the left the sync status — a dot (green: synced, amber: syncing, red:
// failed, grey: only on this device) and its words, a click opens the sync center —, Vim's mode or
// command line while the view's editor has Vim's keys (ShellRouteView.viewStatusVim); on the right
// what the view reports (ShellRouteView.viewStatusPosition / viewStatusText: the edited block, the
// word count), the extensions' texts (brulion.app.contribute("statusbar", …): an icon, the label in its
// tone; one that does something is a button — hover, focus ring, Enter / Space, a click runs it:
// docs/UI.md "Extension items in the UI") and the command palette's key. Only what there is: an
// empty part leaves no gap. With Atrament's views on (Settings → Editor, AppSettings.viewsAtrament,
// or `--atrament-views`) ShellStatusBarAtrament draws them (docs/ATRAMENT.md step 12, the shell's
// slice 2), its items made here.
//
//   ShellStatusBar { routeView: shell.routeView; onPaletteRequested: shell.openPalette("") }
Rectangle {
    id: bar

    /// The focused pane's view (its texts).
    property ShellRouteView routeView: null
    signal paletteRequested()

    readonly property string position: routeView ? routeView.viewStatusPosition : ""
    readonly property string words: routeView ? routeView.viewStatusText : ""
    /// Vim's mode, the command typed or the command line (docs/UI.md "Vim mode").
    readonly property string vim: routeView ? routeView.viewStatusVim : ""
    readonly property string paletteKey: ShortcutMap.sequences["palette"] || ""
    readonly property list<var> noRows: []
    /// The extensions' status bar items as text: made again only when they change.
    readonly property string itemsKey: Workspace.extensions !== null
                                       ? Workspace.extensions.contributionsKey("statusbar", Workspace.extensions.appRevision) : ""
    /// The extensions' status bar items (their maps).
    readonly property list<var> extensionRows: bar.itemsKey !== ""
                                               ? Workspace.extensions.contributions("statusbar", bar.itemsKey.length) : bar.noRows
    /// The text colour of an extension item's `tone`: accent, success, danger, warning, info.
    function toneColor(tone: string): color {
        switch (tone) {
        case "accent": return Theme.accentText
        case "success": return Theme.successText
        case "danger": return Theme.dangerText
        case "warning": return Theme.warningText
        case "info": return Theme.infoText
        default: return Theme.fgMuted
        }
    }

    implicitHeight: Theme.newLook ? 26 : Theme.dense ? 22 : 24 // (DESIGN.md's status-bar: 26 px)
    color: Theme.bgRail // bgSunken but in the new look (Layer 0)
    Accessible.role: Accessible.StatusBar
    Accessible.name: qsTr("Status bar")

    // The sync status's words and state (the rail's button computes them).
    ShellSyncFooter {
        id: sync
        visible: false
    }
    readonly property color dotColor: sync.syncState === "idle" ? Theme.success
                                      : sync.syncState === "syncing" ? Theme.warning
                                      : sync.syncState === "error" ? Theme.dangerText
                                      : sync.syncState === "offline" ? Theme.warningText
                                      : Theme.fgFaint
    readonly property string syncText: sync.syncState === "idle" && AppController.routeText(AppController.syncStatus, "text") === ""
                                       ? qsTr("synced") : sync.statusText

    // ---- The next reminder (the new look, docs/REDESIGN.md "Status bar") -------------------------
    /// Its time (`next`'s `at`; "" none, or the old look) and words: when, and how soon — in amber,
    /// a button to its place.
    readonly property string alarmAt: Theme.newLook && Workspace.reminders !== null
                                      ? AppController.routeText(Workspace.reminders.next, "at") : ""
    readonly property bool alarmShown: bar.alarmAt !== ""
    readonly property string alarmIcon: Workspace.reminders !== null && AppController.routeFlag(Workspace.reminders.next, "alarm")
                                        ? "alarm-clock" : "bell"
    /// Half a minute's tick while it shows: the countdown follows the clock.
    property int clockTick: 0
    Timer {
        interval: 30000
        repeat: true
        running: bar.alarmShown && bar.visible
        onTriggered: bar.clockTick += 1
    }
    readonly property string alarmText: bar.alarmWords(bar.alarmAt, bar.clockTick)
    function alarmWords(at: string, tick: int): string {
        if (at === "" || tick < 0)
            return ""
        // (In the interface's language: `next`'s own `when` is the reminders' language.)
        const when = "" + DatesHelper.formatHuman(at)
        const soon = "" + Workspace.reminders.countdownTo(at)
        return soon !== "" ? when + " · " + soon : when
    }
    /// Its place: the note at its line (Workspace.reminders' own opening), an event's day in the
    /// calendar.
    function openAlarm(): void {
        const path = "" + AppController.routeText(Workspace.reminders.next, "path")
        const line = AppController.routeInt(Workspace.reminders.next, "line", -1)
        if (path !== "")
            AppController.openNotification(path, line)
        else
            AppController.navigate({ view: "calendar" })
    }

    Rectangle {
        width: parent.width
        height: 1
        color: Theme.borderSubtle
        visible: Theme.paneLines && !bar.usesAtrament
    }

    // ---- Drawn by Atrament -------------------------------------------------------------------
    readonly property bool usesAtrament: DeviceInfo.atrament && (AppSettings.viewsAtrament || DevTools.atramentViews)
    readonly property color syncWords: sync.syncState === "idle" ? Theme.successText
                                       : sync.syncState === "error" ? Theme.dangerText : Theme.fgMuted
    /// The items as StatusBarView reads them (views/atrament/statusbar.h), in this bar's order: the
    /// sync state and Vim's mode at the start; the view's position and words, the extensions'
    /// items and the palette's key at the end.
    readonly property list<var> atramentItems: bar.usesAtrament ? bar.statusItems() : bar.noRows
    function statusItems(): list<var> {
        const syncText = bar.syncText, statusText = sync.statusText, dot = bar.dotColor, syncWords = bar.syncWords
        const vim = bar.vim, position = bar.position, words = bar.words
        const accent = Theme.accentText, muted = Theme.fgMuted
        const syncName = qsTr("Sync: %1").arg(statusText)
        let items = bar.extensionItemsFrom(0)
        items = Js.insertedAt(items, 0, { id: "words", text: words, mono: true, color: muted, end: true, share: 1 / 3 })
        items = Js.insertedAt(items, 0, { id: "position", text: position, mono: true, color: muted, end: true, share: 1 })
        items = Js.insertedAt(items, 0, { id: "vim", text: vim, mono: true, bold: true, color: accent, share: 1 / 3 })
        if (bar.alarmShown) {
            const alarm = "" + bar.alarmText, alarmIcon = "" + bar.alarmIcon, amber = Theme.warningText
            const alarmName = qsTr("Next reminder: %1").arg(alarm)
            items = Js.insertedAt(items, 0, { id: "alarm", text: alarm, icon: alarmIcon, name: alarmName, color: amber,
                                              active: true, share: 0.5 })
        }
        return Js.insertedAt(items, 0, { id: "sync", text: syncText, name: syncName, dot: dot, color: syncWords, active: true, share: 0.5 })
    }
    /// The extensions' items from the `j`-th on, then the palette's key.
    function extensionItemsFrom(j: int): list<var> {
        if (j >= bar.extensionRows.length)
            return bar.paletteItems
        const id = UiModels.stringField(bar.extensionRows[j], "id")
        const label = UiModels.stringField(bar.extensionRows[j], "label")
        const tooltip = UiModels.stringField(bar.extensionRows[j], "tooltip")
        const tone = UiModels.stringField(bar.extensionRows[j], "tone")
        const glyph = UiModels.stringField(bar.extensionRows[j], "icon")
        const extension = UiModels.stringField(bar.extensionRows[j], "extension")
        const active = UiModels.stringField(bar.extensionRows[j], "command") !== "" || UiModels.stringField(bar.extensionRows[j], "view") !== ""
                       || UiModels.stringField(bar.extensionRows[j], "page") !== "" || UiModels.stringField(bar.extensionRows[j], "run") !== ""
        const rest = bar.extensionItemsFrom(j + 1)
        // (toneColor()'s, read here: a colour kept over the calls above is not compiled.)
        return Js.insertedAt(rest, 0, { id: id, text: label, tooltip: tooltip, icon: glyph, extension: extension,
                                        color: tone === "accent" ? Theme.accentText : tone === "success" ? Theme.successText
                                             : tone === "danger" ? Theme.dangerText : tone === "warning" ? Theme.warningText
                                             : tone === "info" ? Theme.infoText : Theme.fgMuted,
                                        active: active, end: true, share: 0.25 })
    }
    readonly property list<string> paletteKeys: TextHelper.shortcutKeys(bar.paletteKey)
    readonly property list<var> paletteItems: bar.paletteKey !== ""
                                              ? Js.appended(bar.noRows, { id: "palette", text: qsTr("commands"), keys: bar.paletteKeys,
                                                                          name: qsTr("Command palette"), color: Theme.fgFaint,
                                                                          active: true, end: true, share: 1 })
                                              : bar.noRows
    /// What the bar drawn by Atrament asks: the sync center, an extension's item run, the palette.
    function atramentAction(action: string, args: var): void {
        actionInfo.map = args
        const id = "" + AppController.routeText(actionInfo.map, "id")
        const extension = "" + AppController.routeText(actionInfo.map, "extension")
        if (action !== "activate")
            return
        if (extension !== "")
            AppScripting.activate("statusbar", extension, id, "", -1)
        else if (id === "sync")
            AppController.navigate({ view: "sync" })
        else if (id === "palette")
            bar.paletteRequested()
        else if (id === "alarm")
            bar.openAlarm()
    }
    MapHolder { id: actionInfo }
    Loader {
        id: atramentBar
        anchors.fill: parent
        active: bar.usesAtrament
        source: active ? "ShellStatusBarAtrament.qml" : ""
        onLoaded: QmlCall.set(atramentBar.item, "statusBar", bar)
        Binding {
            target: atramentBar.item
            property: "barItems"
            value: bar.atramentItems
            when: atramentBar.item !== null
        }
    }

    RowLayout {
        anchors.fill: parent
        visible: !bar.usesAtrament
        anchors.leftMargin: Theme.space2
        anchors.rightMargin: Theme.space3
        spacing: Theme.space3

        // ---- Sync --------------------------------------------------------------------------
        Item {
            objectName: "statusBarSync"
            Layout.fillHeight: true
            Layout.preferredWidth: syncRow.implicitWidth + 2 * Theme.space1
            Layout.maximumWidth: bar.width / 2
            Accessible.role: Accessible.Button
            Accessible.name: qsTr("Sync: %1").arg(sync.statusText)
            Accessible.onPressAction: AppController.navigate({ view: "sync" })

            Rectangle {
                anchors.fill: parent
                anchors.topMargin: 2
                anchors.bottomMargin: 1
                visible: syncHover.hovered
                radius: Theme.radiusXs
                color: Theme.bgHover
            }
            Row {
                id: syncRow
                anchors.verticalCenter: parent.verticalCenter
                x: Theme.space1
                spacing: Theme.space1 + 2
                Rectangle {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 7
                    height: 7
                    radius: 3.5
                    color: bar.dotColor
                }
                BText {
                    anchors.verticalCenter: parent.verticalCenter
                    text: bar.syncText
                    font.pixelSize: Theme.textSm
                    color: sync.syncState === "idle" ? Theme.successText
                         : sync.syncState === "error" ? Theme.dangerText : Theme.fgMuted
                    elide: Text.ElideRight
                    width: Math.min(implicitWidth, bar.width / 2 - 24)
                }
            }
            HoverHandler { id: syncHover; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: AppController.navigate({ view: "sync" }) }
        }

        // ---- Vim's mode and command line (as Vim shows them at the bottom left) ----------------
        BText {
            objectName: "statusBarVim"
            visible: bar.vim !== ""
            Layout.maximumWidth: bar.width / 3
            text: bar.vim
            font.family: Theme.fontMono
            font.pixelSize: Theme.textXs
            font.bold: true
            color: Theme.accentText
            elide: Text.ElideRight
        }

        // ---- The next reminder (the new look) -------------------------------------------------
        Item {
            objectName: "statusBarAlarm"
            visible: bar.alarmShown
            Layout.fillHeight: true
            Layout.preferredWidth: alarmRow.implicitWidth + 2 * Theme.space1
            Layout.maximumWidth: bar.width / 2
            Accessible.role: Accessible.Button
            Accessible.name: qsTr("Next reminder: %1").arg(bar.alarmText)
            Accessible.onPressAction: bar.openAlarm()

            Rectangle {
                anchors.fill: parent
                anchors.topMargin: 2
                anchors.bottomMargin: 1
                visible: alarmHover.hovered
                radius: Theme.radiusXs
                color: Theme.bgHover
            }
            Row {
                id: alarmRow
                anchors.verticalCenter: parent.verticalCenter
                x: Theme.space1
                spacing: Theme.space1
                BIcon {
                    anchors.verticalCenter: parent.verticalCenter
                    name: bar.alarmIcon
                    size: Theme.iconSizeSm
                    color: Theme.warningText
                }
                BText {
                    anchors.verticalCenter: parent.verticalCenter
                    text: bar.alarmText
                    font.pixelSize: Theme.textSm
                    color: Theme.warningText
                    elide: Text.ElideRight
                    width: Math.min(implicitWidth, bar.width / 2 - 28)
                }
            }
            HoverHandler { id: alarmHover; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: bar.openAlarm() }
        }

        Item { Layout.fillWidth: true }

        // ---- The view's texts (words in Inter at Label size with tabular figures, DESIGN.md
        // "Status bar": in 11-px mono "Block 3 of 18" and the counts read as small grey text, UX
        // benchmark round 4, `open-edit`) ------------------------------------------------------
        BText {
            objectName: "statusBarPosition"
            visible: bar.position !== ""
            text: bar.position
            font.family: Theme.fontUi
            font.features: { "tnum": 1 }
            font.pixelSize: Theme.textSm
            color: Theme.fgMuted
        }
        BText {
            objectName: "statusBarWords"
            visible: bar.words !== ""
            Layout.maximumWidth: bar.width / 3
            text: bar.words
            font.family: Theme.fontUi
            font.features: { "tnum": 1 }
            font.pixelSize: Theme.textSm
            color: Theme.fgMuted
            elide: Text.ElideRight
        }
        // ---- The extensions' texts ---------------------------------------------------------
        Repeater {
            model: bar.extensionRows
            delegate: T.AbstractButton {
                id: extensionText
                required property var modelData
                required property string extension
                required property string label
                required property string tooltip
                required property string tone
                required property string command
                required property string view
                required property string page
                required property string run
                readonly property string itemId: UiModels.stringField(extensionText.modelData, "id")
                readonly property string iconName: UiModels.stringField(extensionText.modelData, "icon")
                /// It does something when clicked (else a plain text).
                readonly property bool active: extensionText.command !== "" || extensionText.view !== ""
                                               || extensionText.page !== "" || extensionText.run !== ""
                objectName: "statusBar_" + extensionText.itemId
                Layout.fillHeight: true
                Layout.maximumWidth: bar.width / 4
                implicitWidth: extensionRow.implicitWidth + 2 * Theme.space1
                // (Enabled either way: a plain text's tooltip shows on hover too.)
                hoverEnabled: !Theme.touchUi
                // (A click leaves the keyboard focus where it was, as the top bar's extension buttons.)
                focusPolicy: extensionText.active ? Qt.TabFocus : Qt.NoFocus
                Accessible.role: extensionText.active ? Accessible.Button : Accessible.StaticText
                Accessible.name: extensionText.label
                Accessible.description: extensionText.tooltip !== extensionText.label ? extensionText.tooltip : ""
                onClicked: {
                    if (extensionText.active)
                        AppScripting.activate("statusbar", extensionText.extension, extensionText.itemId, "", -1)
                }

                background: Rectangle {
                    anchors.fill: parent
                    anchors.topMargin: 2
                    anchors.bottomMargin: 1
                    radius: Theme.radiusXs
                    color: !extensionText.active ? "transparent"
                           : extensionText.down ? Theme.bgPressed : extensionText.hovered ? Theme.bgHover : "transparent"
                    BFocusRing {
                        visible: extensionText.visualFocus
                        targetRadius: Theme.radiusXs
                        inset: true
                    }
                }
                contentItem: Item {}
                Row {
                    id: extensionRow
                    anchors.verticalCenter: parent.verticalCenter
                    x: Theme.space1
                    spacing: Theme.space1
                    BIcon {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: extensionText.iconName !== ""
                        name: extensionText.iconName
                        size: Theme.iconSizeSm - 2
                        color: extensionText.tone !== "" ? bar.toneColor(extensionText.tone) : Theme.fgMuted
                    }
                    BText {
                        anchors.verticalCenter: parent.verticalCenter
                        text: extensionText.label
                        font.pixelSize: Theme.textSm
                        color: extensionText.tone !== "" ? bar.toneColor(extensionText.tone) : Theme.fgMuted
                        elide: Text.ElideRight
                        width: Math.min(implicitWidth, bar.width / 4 - 2 * Theme.space1
                                        - (extensionText.iconName !== "" ? Theme.iconSizeSm + Theme.space1 : 0))
                    }
                }
                HoverHandler {
                    enabled: extensionText.active
                    cursorShape: Qt.PointingHandCursor
                }
                Loader {
                    active: extensionText.hovered && extensionText.tooltip !== extensionText.label
                    sourceComponent: BToolTip {
                        parent: extensionText
                        text: extensionText.tooltip
                        visible: extensionText.hovered
                    }
                }
            }
        }
        // The palette's key: a quiet way in for those who never heard of it.
        Item {
            objectName: "statusBarPalette"
            visible: bar.paletteKey !== ""
            Layout.fillHeight: true
            Layout.preferredWidth: paletteRow.implicitWidth + 2 * Theme.space1
            Accessible.role: Accessible.Button
            Accessible.name: qsTr("Command palette")
            Accessible.onPressAction: bar.paletteRequested()

            Rectangle {
                anchors.fill: parent
                anchors.topMargin: 2
                anchors.bottomMargin: 1
                visible: paletteHover.hovered
                radius: Theme.radiusXs
                color: Theme.bgHover
            }
            Row {
                id: paletteRow
                anchors.verticalCenter: parent.verticalCenter
                x: Theme.space1
                spacing: Theme.space1
                BKbd {
                    anchors.verticalCenter: parent.verticalCenter
                    sequence: bar.paletteKey
                    small: true
                }
                BText {
                    anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("commands")
                    font.pixelSize: Theme.textSm
                    color: Theme.fgMuted
                }
            }
            HoverHandler { id: paletteHover; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: bar.paletteRequested() }
        }
    }
}
