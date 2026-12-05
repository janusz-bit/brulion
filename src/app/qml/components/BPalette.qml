pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Brulion

// BPalette — searchable popup list, the base of BCommandPalette and BQuickSwitcher.
//
//   BPalette {
//       items: [{ title: "Journal", subtitle: "", icon: "book-open", shortcut: "Ctrl+J" }, …]
//       placeholderText: qsTr("Search…")
//       onItemActivated: (item) => …
//   }
//
// items: array of { title, subtitle?, icon?, emoji? (in the icon's place), shortcut?, … } (the
// object itself is passed back: itemActivated(item); compiled callers read its fields with
// itemString(row, key) / itemBool(row, key) in rowActivated(row)).
// Filtering is fuzzy and diacritic-insensitive (TextHelper.fuzzyRank: "zolw" finds "Żółw";
// subtitles match at half weight); matched characters are highlighted. `extraResults` are
// appended after the matches (e.g. "Create page …"). Keyboard: Up/Down (wrapping),
// PageUp/PageDown, Home/End with Ctrl, Enter activates, Escape closes. Wide windows: a
// floating panel in the upper third whose list ends on a whole row (never half a row cut off),
// its rows one line high (a subtitle after the title: BListItem.subtitleInline), over a scrim that
// makes the page recede (Theme.scrimModal); compact: full screen with a back button, two-line rows
// and the dimming Theme.scrim. A list that scrolls shows its scroll bar from the start.
//
// Drawn by Atrament (Settings → Editor, AppSettings.viewsAtrament, or `--atrament-views`;
// docs/ATRAMENT.md, the shell's slice 4): the popup stays (its scrim, place, transitions, Escape),
// its content is BPaletteAtrament's — loaded by file name where Atrament is built —, the field
// below kept hidden as the query's store (disabled: neither the keyboard nor an input method ever
// reaches it, Atrament's own field takes them).
T.Popup {
    id: control

    property list<var> items
    property list<var> extraResults
    /// What the palette lists before anything is typed (PaletteFilter.startGroups): [{ title, ids }],
    /// the items with those ids under each group's title; empty: every item.
    property list<var> startGroups
    /// Said at the footer's end while the start's groups are shown ("" none).
    property string startHint
    property string placeholderText: qsTr("Search…")
    property string emptyTitle: qsTr("No results")
    property string emptyDescription
    property string defaultIcon
    // "Nowy wygląd" (drawn by Atrament; docs/REDESIGN.md "Search and the palette"): the group of an
    // item without its own `group` (the rows under their groups' heads), what the field searches
    // and the keys that open it at its end, the footer's ">" hint ("" without one).
    property string itemGroup
    property string scope
    property string scopeKeys
    property string commandsHint
    property int maxResults: 60
    property bool closeOnActivate: true
    property alias query: field.text
    property int currentIndex: 0
    /// PaletteFilter.strongFirst: strong matches (words, keywords) first, weak guesses only
    /// without them and not preselected (the command palette).
    property bool strongFirst: false
    /// PaletteFilter.extrasFirst: extraResults lead the list, the first preselected.
    property bool extrasFirst: false
    /// The rows shown: the matches, then extraResults.
    readonly property int resultCount: filter.count
    /// The filter (BPaletteAtrament's model).
    readonly property PaletteFilter filterModel: filter
    /// Atrament draws the content (its height told: atramentHeight) — only when asked for with
    /// `--atrament-views` while Atrament's work is paused (TODO.md "Now → Atrament"): Settings'
    /// viewsAtrament, on by default, keeps today's palette until the palette's review on a phone.
    readonly property bool usesAtrament: DeviceInfo.atrament && DevTools.atramentViews
    property real atramentHeight: 0

    signal itemActivated(var item)
    /// Row `row` was activated (just before itemActivated): read its item's fields with
    /// itemString() / itemBool().
    signal rowActivated(int row)

    /// The item (or extra result) shown in row `row`, as it was given; undefined out of range.
    function itemAt(row: int): var {
        const source = filter.sourceIndex(row)
        if (source >= 0)
            return items[source]
        if (-1 - source < extraResults.length)
            return extraResults[-1 - source]
        return undefined
    }
    /// The field `key` of row `row`'s item as text ("" when it has none).
    function itemString(row: int, key: string): string {
        return filter.itemString(row, key)
    }
    /// `!!item[key]` of row `row`'s item.
    function itemBool(row: int, key: string): bool {
        return filter.itemBool(row, key)
    }
    /// Row `row` shows one of extraResults.
    function isExtra(row: int): bool {
        return filter.isExtra(row)
    }
    /// Some item's title is `title`, case and diacritics ignored (TextHelper.fold).
    function hasTitle(title: string): bool {
        return filter.hasTitle(title)
    }

    // Fuzzy, diacritic-insensitive (C++: titles extracted once per `items` change, not on every
    // keystroke: a notebook can have thousands of pages).
    PaletteFilter {
        id: filter
        items: control.items
        extras: control.extraResults
        query: field.text
        maxResults: control.maxResults
        markColor: Theme.palette.link
        defaultIcon: control.defaultIcon
        strongFirst: control.strongFirst
        extrasFirst: control.extrasFirst
        startGroups: control.startGroups
        // A weak guess is shown, not selected: Enter never runs it (Down picks it).
        onRowsChanged: control.currentIndex = filter.firstStrong ? 0 : -1
    }

    /// The row was activated with Shift+Enter (its other way, e.g. New page's dialog): read in
    /// rowActivated / itemActivated.
    property bool alternate: false
    function activateAlternate(index: int): void {
        control.alternate = true
        control.activate(index)
        control.alternate = false
    }
    function activate(index: int): void {
        if (index < 0 || index >= filter.count)
            return
        if (closeOnActivate)
            close()
        rowActivated(index)
        itemActivated(itemAt(index))
    }
    /// `text` in the field as if typed: the caret after it (a field that is not focused yet puts
    /// its caret at the start of a text set from outside).
    function typeQuery(text: string): void {
        field.text = text
        field.cursorPosition = field.text.length
    }
    function move(delta: int): void {
        const n = filter.count
        if (n === 0)
            return
        // (Nothing selected: Down starts at the first row, Up at the last.)
        if (currentIndex < 0)
            currentIndex = delta > 0 ? 0 : n - 1
        else
            currentIndex = (currentIndex + delta + n) % n
        list.positionViewAtIndex(currentIndex, ListView.Contain)
    }

    readonly property real overlayWidth: parent ? parent.width : Theme.windowWidth
    readonly property real overlayHeight: parent ? parent.height : Theme.windowHeight
    readonly property bool fullScreen: Theme.compact

    parent: T.Overlay.overlay
    modal: true
    dim: true
    focus: true
    closePolicy: T.Popup.CloseOnEscape | T.Popup.CloseOnPressOutside
    width: fullScreen ? overlayWidth : Math.min(640, overlayWidth - 2 * Theme.space6)
    // Its results end above the on-screen keyboard.
    height: fullScreen ? overlayHeight - KeyboardInsets.overlap
                       : Math.max(0, Math.min(implicitHeight, overlayHeight * 0.72,
                                              overlayHeight - KeyboardInsets.overlap - topEdge - Theme.space2))
    x: Math.round((overlayWidth - width) / 2)
    y: topEdge
    /// Its top edge (not `y`, which the popup keeps inside the window by its height).
    readonly property real topEdge: fullScreen ? 0 : Math.round(overlayHeight * 0.12)
    padding: 0

    implicitHeight: usesAtrament ? atramentHeight
                                 : searchRow.implicitHeight + 1 + _listHeight + themeStrip.implicitHeight
                                   + (filter.count === 0 ? 150 : 0) + (hints.visible ? hints.implicitHeight : 0)

    /// Floating: the most the list may take — 420 px, and what the popup's own limits (72 % of
    /// the window, above the on-screen keyboard) leave under the search row and the key hints.
    readonly property real _listRoom: Math.min(420, overlayHeight * 0.72 - _chromeHeight,
                                               overlayHeight - KeyboardInsets.overlap - topEdge - Theme.space2 - _chromeHeight)
    readonly property real _chromeHeight: searchRow.implicitHeight + 1 + themeStrip.implicitHeight
                                          + (hints.visible ? hints.implicitHeight : 0)
    /// Atrament's search row, its hairline and its hints (BPaletteAtrament's listRoom).
    readonly property real _atramentChrome: (Theme.touchUi ? 56 : 52) + 1 + (Theme.touchUi ? 0 : 34)
    /// The list's height (with its 6 + 6 px margins): all of it when it fits, else as many whole
    /// rows as fit in _listRoom — the rows' real heights (larger text, two-line rows), at least
    /// one. Each row created measures again (_rowsCreated: itemAtIndex() is not notifiable, and
    /// rows of one height never change contentHeight, so the list once stayed one row high). A row
    /// the view has released (scrolled past its buffer: the first ones, once the list scrolls)
    /// counts with the height of a row that exists — the list once shrank to its margins there,
    /// and a list that small creates no rows to measure it again.
    readonly property real _listHeight: {
        const all = list.contentHeight + 12
        if (fullScreen || all <= _listRoom || list.count === 0)
            return Math.min(all, 420)
        if (_rowsCreated <= 0)
            return 12
        let known = 0
        for (let i = 0; i < list.count && known <= 0; ++i) {
            const row = list.itemAtIndex(i)
            if (row)
                known = row.height
        }
        if (known <= 0)
            return 12
        let h = 12
        for (let i = 0; i < list.count; ++i) {
            const row = list.itemAtIndex(i)
            const rowHeight = row ? row.height : known
            if (i > 0 && h + rowHeight > _listRoom)
                break
            h += rowHeight
        }
        return h
    }

    readonly property list<var> _hints: [
        { keys: "↑+↓", text: qsTr("navigate") },
        { keys: "Enter", text: qsTr("open") },
        { keys: "Esc", text: qsTr("close") }
    ]

    /// Rows the list has created so far (each one re-measures _listHeight).
    property int _rowsCreated: 0
    /// The theme the current row gives ("light", "dark", "system" — a theme command's icon
    /// "theme:light" …; "" none): the theme preview under the list, floating only. (`filter.count`
    /// read for its notification: the rows changed.)
    readonly property string _previewTheme: {
        if (fullScreen || filter.count <= 0 || currentIndex < 0)
            return ""
        const icon = filter.itemString(currentIndex, "icon")
        return Js.startsWith(icon, "theme:") ? Js.sliceFrom(icon, 6) : ""
    }

    onAboutToShow: {
        field.text = ""
        currentIndex = 0
    }
    onOpened: control.takeKeyboard()
    /// The keyboard to the field (Atrament's content when it draws it).
    function takeKeyboard(): void {
        const drawn = atramentContent.item as Item
        if (drawn)
            drawn.forceActiveFocus(Qt.PopupFocusReason)
        else
            field.forceActiveFocus(Qt.PopupFocusReason)
    }
    // Open, the field keeps the keyboard: a view finishing its making under the palette (the
    // journal's day, just after start) takes it otherwise, and what is typed goes there.
    Connections {
        target: atramentContent.item as Item
        enabled: control.usesAtrament
        function onActiveFocusChanged(): void {
            const drawn = atramentContent.item as Item
            if (control.opened && drawn !== null && !drawn.activeFocus)
                keyboardBack.restart()
        }
    }
    Later {
        id: keyboardBack
        onTriggered: if (control.opened) control.takeKeyboard()
    }

    contentItem: Item {
        implicitHeight: qmlContent.implicitHeight
        // Atrament's content (BPaletteAtrament), over the hidden QML one.
        Loader {
            id: atramentContent
            anchors.fill: parent
            active: control.usesAtrament
            source: active ? "BPaletteAtrament.qml" : ""
            onLoaded: {
                QmlCall.set(atramentContent.item, "palette", control)
                const drawn = atramentContent.item as Item
                if (control.opened && drawn)
                    drawn.forceActiveFocus(Qt.PopupFocusReason)
            }
            Binding {
                target: atramentContent.item
                property: "listRoom"
                value: Math.min(420, control.overlayHeight * 0.72 - control._atramentChrome,
                                control.overlayHeight - KeyboardInsets.overlap - control.topEdge - Theme.space2 - control._atramentChrome)
                when: atramentContent.item !== null
            }
        }
        ColumnLayout {
            id: qmlContent
            anchors.fill: parent
            visible: !control.usesAtrament
            spacing: 0

            RowLayout {
                id: searchRow
                Layout.fillWidth: true
                Layout.leftMargin: control.fullScreen ? 4 : Theme.space3
                Layout.rightMargin: Theme.space2
                Layout.topMargin: control.fullScreen ? (control.parent && control.parent.SafeArea ? control.parent.SafeArea.margins.top : 0) : 0
                spacing: 4

                BIconButton {
                    visible: control.fullScreen
                    iconName: "arrow-left"
                    label: qsTr("Close")
                    onClicked: control.close()
                }
                BIcon {
                    visible: !control.fullScreen
                    name: "search"
                    size: Theme.iconSizeLg
                    color: Theme.fgFaint
                }
                BTextField {
                    id: field
                    enabled: !control.usesAtrament
                    Layout.fillWidth: true
                    implicitHeight: Theme.touchUi ? 56 : 52
                    placeholderText: control.placeholderText
                    font.pixelSize: Theme.textMd
                    clearable: true
                    inputMethodHints: Qt.ImhNoPredictiveText
                    background: Item {}
                    Accessible.role: Accessible.EditableText
                    Keys.onUpPressed: control.move(-1)
                    Keys.onDownPressed: control.move(1)
                    Keys.onPressed: (event) => {
                        const key = event.key
                        const ctrl = (event.modifiers & Qt.ControlModifier) !== 0
                        const page = Math.max(1, Math.floor(list.height / 44))
                        if (key === Qt.Key_PageDown)
                            control.move(page)
                        else if (key === Qt.Key_PageUp)
                            control.move(-page)
                        else if (ctrl && (key === Qt.Key_N || key === Qt.Key_J))
                            control.move(1)
                        else if (ctrl && (key === Qt.Key_P || key === Qt.Key_K))
                            control.move(-1)
                        else if ((key === Qt.Key_Return || key === Qt.Key_Enter)
                                 && (event.modifiers & Qt.ShiftModifier) !== 0)
                            control.activateAlternate(control.currentIndex)
                        else
                            return
                        event.accepted = true
                    }
                    onAccepted: control.activate(control.currentIndex)
                }
            }

            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 1
                color: Theme.border
            }

            ListView {
                id: list
                objectName: "paletteList"
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredHeight: control._listHeight
                visible: filter.count > 0
                clip: true
                topMargin: 6
                bottomMargin: 6
                leftMargin: 6
                rightMargin: 6
                model: filter.rows
                currentIndex: control.currentIndex
                boundsBehavior: Flickable.StopAtBounds
                highlightMoveDuration: 0
                // A list that scrolls says so from the start (its last row may sit at the edge).
                T.ScrollBar.vertical: BScrollBar {
                    policy: list.contentHeight + list.topMargin + list.bottomMargin > list.height + 1
                            ? T.ScrollBar.AlwaysOn : T.ScrollBar.AsNeeded
                }

                // A row; the first of a start group has the group's title above it (Label size,
                // ink muted, sentence case: DESIGN.md "Rows").
                delegate: Column {
                    id: row
                    required property int index
                    required property string text
                    required property string titleMarkup
                    required property string subtitle
                    required property string iconName
                    required property string iconEmoji
                    required property string shortcut
                    required property string header
                    width: list.width - 12
                    Text {
                        objectName: "paletteGroupHead"
                        visible: row.header !== ""
                        width: parent.width
                        leftPadding: Theme.space3
                        topPadding: row.index > 0 ? Theme.space3 : Theme.space1
                        bottomPadding: Theme.space1
                        textFormat: Text.PlainText
                        text: row.header
                        elide: Text.ElideRight
                        font.family: Theme.fontUi
                        font.pixelSize: Theme.textSm
                        font.weight: Theme.weightMedium
                        color: Theme.fgMuted
                        Accessible.role: Accessible.Heading
                        Accessible.name: row.header
                    }
                    BListItem {
                        id: rowItem
                        width: parent.width
                        text: row.text
                        titleMarkup: row.titleMarkup
                        subtitle: row.subtitle
                        iconName: row.iconName
                        iconEmoji: row.iconEmoji
                        selected: row.index === control.currentIndex
                        // Floating: one-line rows, the subtitle after the title (an even rhythm);
                        // full screen (phones): two lines.
                        subtitleInline: !control.fullScreen
                        // Floating: the description a step over Label, the keys as caps of the
                        // Body line's height (DESIGN.md "Palette"; UX benchmark round 5: "tiny").
                        subtitlePixelSize: control.fullScreen ? Theme.textSm : Theme.textMargin
                        focusPolicy: Qt.NoFocus
                        trailing: BKbd {
                            sequence: row.shortcut
                            large: true
                        }
                        onHoveredChanged: if (rowItem.hovered) control.currentIndex = row.index
                        onClicked: control.activate(row.index)
                    }
                    Component.onCompleted: ++control._rowsCreated
                }
            }

            BEmptyState {
                Layout.alignment: Qt.AlignHCenter
                Layout.fillHeight: control.fullScreen
                Layout.topMargin: Theme.space5
                Layout.bottomMargin: Theme.space5
                visible: filter.count === 0
                compact: true
                iconName: "search"
                title: control.emptyTitle
                description: control.emptyDescription
            }

            Item {
                Layout.fillHeight: true
                visible: control.fullScreen && filter.count > 0
            }

            // A theme command under the keyboard shows what it gives: the page now → the page
            // after, as Settings' theme cards draw it (DESIGN.md "Palette and switcher"; UX
            // benchmark round 6: `theme` level with T3 Code, whose Appearance page wins on its
            // preview cards — here they come at the shortest path, before Enter).
            Item {
                id: themeStrip
                objectName: "paletteThemePreview"
                Layout.fillWidth: true
                visible: control._previewTheme !== ""
                implicitHeight: visible ? stripRow.implicitHeight + 2 * Theme.space3 + 1 : 0
                Accessible.ignored: true
                Rectangle { width: parent.width; height: 1; color: Theme.border }
                Row {
                    id: stripRow
                    // Centred under the list: the two pages side by side, the arrow between.
                    x: Math.round((themeStrip.width - width) / 2)
                    y: Theme.space3 + 1
                    spacing: Theme.space3
                    ThemeShot {
                        objectName: "paletteThemePreviewNow"
                        mode: Theme.dark ? "dark" : "light"
                        caption: Theme.dark ? qsTr("Dark now") : qsTr("Light now")
                    }
                    BIcon {
                        y: Math.round((control._shotHeight - height) / 2)
                        name: "arrow-right"
                        size: Theme.iconSize
                        color: Theme.fgMuted
                    }
                    ThemeShot {
                        objectName: "paletteThemePreviewNext"
                        mode: control._previewTheme
                        caption: control._previewTheme === "light" ? qsTr("Light")
                                 : control._previewTheme === "dark" ? qsTr("Dark")
                                 : qsTr("As the system")
                        strong: true
                    }
                }
            }

            // The key hints on the panel's own surface, under a hairline: Body-size words beside
            // caps of the Body line's height (DESIGN.md "Palette"; round 5: "tiny and faint").
            Item {
                id: hints
                objectName: "paletteHints"
                Layout.fillWidth: true
                visible: !Theme.touchUi
                implicitHeight: 40
                Rectangle { width: parent.width; height: 1; color: Theme.border }

                Row {
                    anchors.verticalCenter: parent.verticalCenter
                    x: Theme.space4
                    spacing: Theme.space4
                    Repeater {
                        model: control._hints
                        delegate: Row {
                            id: hint
                            required property string keys
                            required property string text
                            spacing: 6
                            BKbd {
                                objectName: "paletteHintKeys"
                                anchors.verticalCenter: parent.verticalCenter
                                sequence: hint.keys
                                large: true
                            }
                            Text {
                                objectName: "paletteHintText"
                                anchors.verticalCenter: parent.verticalCenter
                                textFormat: Text.PlainText
                                text: hint.text
                                font.family: Theme.fontUi
                                font.pixelSize: Theme.textBase
                                color: Theme.fgMuted
                            }
                        }
                    }
                }
                // Before anything is typed, under the start's groups: the rest is a word away.
                Text {
                    objectName: "paletteTypeHint"
                    visible: control.startHint !== "" && control.startGroups.length > 0 && field.text === ""
                             && filter.count > 0
                    anchors.verticalCenter: parent.verticalCenter
                    anchors.right: parent.right
                    anchors.rightMargin: Theme.space4
                    textFormat: Text.PlainText
                    text: control.startHint
                    font.family: Theme.fontUi
                    font.pixelSize: Theme.textBase
                    color: Theme.fgMuted
                }
            }
        }
    }

    /// The theme preview's miniatures (16:10).
    readonly property int _shotWidth: 168
    readonly property int _shotHeight: 105

    /// One miniature of the page in a theme with its caption under it (the theme preview).
    component ThemeShot: Column {
        id: shot
        property string mode
        property string caption
        /// The theme it gives (ink, 600) rather than the one shown now (ink muted).
        property bool strong: false
        spacing: Theme.space2
        BThemePreview {
            width: control._shotWidth
            height: control._shotHeight
            mode: shot.mode
            radius: Theme.radius
            // A hairline keeps the miniature's edge on a panel of its own colour.
            Rectangle {
                anchors.fill: parent
                radius: Theme.radius
                color: "transparent"
                border.width: shot.strong ? 2 : 1
                border.color: shot.strong ? Theme.accent : Theme.border
            }
        }
        Text {
            width: control._shotWidth
            horizontalAlignment: Text.AlignHCenter
            textFormat: Text.PlainText
            text: shot.caption
            elide: Text.ElideRight
            font.family: Theme.fontUi
            font.pixelSize: Theme.textMargin
            font.weight: shot.strong ? Theme.weightSemiBold : Theme.weightNormal
            color: shot.strong ? Theme.fg : Theme.fgMuted
        }
    }

    background: Item {
        BShadow {
            target: panel
            level: 3
        }
        Rectangle {
            id: panel
            anchors.fill: parent
            radius: control.fullScreen ? 0 : Theme.radiusLg
            color: Theme.bgElevated
            border.width: control.fullScreen ? 0 : 1
            // Dark: a clear edge against the dimmed page.
            border.color: Theme.dark ? Theme.borderStrong : Theme.border
        }
    }

    // Floating: the page recedes (scrimModal); full screen covers it anyway.
    T.Overlay.modal: Rectangle {
        color: control.fullScreen ? Theme.scrim : Theme.scrimModal
        Behavior on opacity { NumberAnimation { duration: Theme.durationFast } }
    }

    enter: Transition {
        ParallelAnimation {
            NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Theme.durationFast; easing.type: Theme.easing }
            NumberAnimation { property: "scale"; from: control.fullScreen ? 1 : 0.98; to: 1; duration: Theme.duration; easing.type: Theme.easingEnter }
        }
    }
    exit: Transition {
        NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Theme.durationInstant }
    }
}
