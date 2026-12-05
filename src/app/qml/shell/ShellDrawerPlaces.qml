pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Templates as T
import Brulion

// ShellDrawerPlaces — the places of the phone's drawer (DESIGN.md "Drawer (phone)", docs/UI.md
// "Sidebar"): the views the bottom bar does not hold (the new look's pill: AppSettings.navPillTabs;
// the old look's bar: bottomNavTabs), in the rail's order and groups (Settings → Appearance →
// Layout), without the ones hidden there; then Agents (the new look, unless the pill holds it) or
// Code mode (the old look) and Import notes; then the extensions' entries
// (brulion.app.contribute("sidebar", …)). One 44-px row each — a 22-px line icon in ink muted, the
// name at Body, the flashcards to study as a trailing crimson count —, the groups parted by thin
// inset dividers, the current place a selected row. The head of ShellSidebar's list in the drawer
// (`inDrawer`): it scrolls with the page tree, one column. The rows keep the rail's objectNames
// (`sidebarNav_<view>`, `railAgents`, `modeSwitch`, `drawerImportNotes`, `sidebarNav_ext_<id>`).
// `navigated()` after a place was chosen: the drawer closes.
Column {
    id: places

    signal navigated()

    readonly property string routeView: AppController.currentView
    /// The views the bottom bar holds (none of them is listed here).
    readonly property list<string> pillViews: Theme.newLook ? AppSettings.navPillTabs : AppSettings.bottomNavTabs
    /// The views (ShellRail.entries' names, in full: a row has the room).
    readonly property list<var> entries: [
        { entryView: "journals", entryAlso: "journal", entryTitle: qsTr("Journals"), entryIcon: "book-open" },
        { entryView: "calendar", entryAlso: "", entryTitle: qsTr("Calendar"), entryIcon: "calendar" },
        { entryView: "tasks", entryAlso: "", entryTitle: qsTr("Tasks"), entryIcon: "list-todo" },
        { entryView: "habits", entryAlso: "", entryTitle: qsTr("Habits"), entryIcon: "flame" },
        { entryView: "gym", entryAlso: "", entryTitle: qsTr("Gym"), entryIcon: "dumbbell" },
        { entryView: "flashcards", entryAlso: "", entryTitle: qsTr("Flashcards"), entryIcon: "layers" },
        { entryView: "allPages", entryAlso: "", entryTitle: qsTr("All pages"), entryIcon: "files" },
        { entryView: "tags", entryAlso: "tag", entryTitle: qsTr("Tags"), entryIcon: "tags" },
        { entryView: "graph", entryAlso: "", entryTitle: qsTr("Graph"), entryIcon: "waypoints" },
        { entryView: "search", entryAlso: "", entryTitle: qsTr("Search"), entryIcon: "search" }
    ]
    /// The views in the rail's order (AppSettings.railViews: the layout's #rail).
    readonly property list<string> entryViews: AppSettings.railViews
    readonly property list<var> noRows: []
    /// The extensions' entries as text: made again only when they change (as the rail's).
    readonly property string itemsKey: Workspace.extensions !== null
                                       ? Workspace.extensions.contributionsKey("sidebar", Workspace.extensions.appRevision) : ""
    /// Agents has a row: the new look's, unless the pill holds it (the old look: Code mode's row).
    readonly property bool agentsShown: !Theme.newLook || places.pillViews.indexOf("code") < 0
    /// The row's height: 52 px on touch screens (the touch target and 8 px of air: at 44 px the
    /// drawer read as "dense", UX benchmark round 7, `phone`; Material's drawer rows are 56), a
    /// control's with a mouse.
    readonly property int rowHeight: Theme.touchUi ? Theme.touchTarget + Theme.space2 : Theme.controlHeight
    /// The room from the drawer's edge to a row's icon and from the icon to the name.
    readonly property int inset: Theme.space4

    /// One field of the entry of `view` ("" none).
    function entryField(view: string, field: string): string {
        for (let j = 0; j < places.entries.length; ++j)
            if (AppController.routeText(places.entries[j], "entryView") === view)
                return AppController.routeText(places.entries[j], field)
        return ""
    }
    /// A view has a row: a view of the notebook (not Code mode's), not held by the bottom bar, not
    /// hidden in the settings, the built-in extensions' views only while switched on.
    function shows(view: string): bool {
        return places.entryField(view, "entryView") !== "" && places.pillViews.indexOf(view) < 0
                && AppSettings.sidebarHidden.indexOf(view) < 0 && (view !== "gym" || AppSettings.gymEnabled)
                && (view !== "habits" || AppSettings.habitsEnabled)
                && (view !== "flashcards" || AppSettings.flashcardsEnabled)
    }
    function groupOf(view: string): int {
        return AppSettings.railGroup(view)
    }
    /// The view at `index` is the first shown one of its group after another group's: a divider
    /// above it.
    function startsGroup(index: int): bool {
        const view = places.entryViews[index]
        if (!places.shows(view))
            return false
        const group = places.groupOf(view)
        let after = false
        for (let j = index - 1; j >= 0; --j) {
            const before = places.entryViews[j]
            if (!places.shows(before))
                continue
            if (places.groupOf(before) === group)
                return false
            after = true
        }
        return after
    }
    /// Some view has a row (the next group's divider then).
    function anyView(): bool {
        for (let j = 0; j < places.entryViews.length; ++j)
            if (places.shows(places.entryViews[j]))
                return true
        return false
    }
    function go(route: var): void {
        AppController.navigate(route)
        places.navigated()
    }

    objectName: "drawerPlaces"
    topPadding: Theme.space1
    Accessible.role: Accessible.List
    Accessible.name: qsTr("Places")

    // ---- The views the bottom bar does not hold -------------------------------------------------
    Repeater {
        model: places.entryViews
        delegate: Column {
            id: entry
            required property int index
            required property string modelData
            readonly property string entryAlso: places.entryField(entry.modelData, "entryAlso")
            width: places.width
            visible: places.shows(entry.modelData)
            Divider { shown: places.startsGroup(entry.index) }
            PlaceRow {
                objectName: "sidebarNav_" + entry.modelData
                text: places.entryField(entry.modelData, "entryTitle")
                iconName: places.entryField(entry.modelData, "entryIcon")
                count: entry.modelData === "flashcards" ? Workspace.extensions.flashcardsDue : 0
                selected: places.routeView === entry.modelData || (entry.entryAlso !== "" && places.routeView === entry.entryAlso)
                onClicked: places.go({ view: entry.modelData })
            }
        }
    }

    // ---- Agents (or the old look's Code mode) and Import ----------------------------------------
    Divider { shown: places.anyView() }
    // Agenci (the new look): Code mode's projects and threads, where they were left.
    PlaceRow {
        objectName: "railAgents"
        visible: Theme.newLook && places.agentsShown
        text: qsTr("Agents")
        iconName: "sparkles"
        selected: places.routeView === "code"
        onClicked: {
            AppSettings.appMode = "code"
            if (AppController.currentView !== "code")
                AppController.navigate(AppController.agentsHome())
            places.navigated()
        }
    }
    // The old look: Code mode is a mode of its own (its drawer the rail beside the threads).
    PlaceRow {
        objectName: "modeSwitch"
        visible: !Theme.newLook
        text: qsTr("Code mode")
        iconName: "code"
        onClicked: {
            AppSettings.appMode = "code"
            places.navigated()
        }
    }
    // Notes from other apps (docs/UI.md "Import and export").
    PlaceRow {
        objectName: "drawerImportNotes"
        text: qsTr("Import notes")
        iconName: "download"
        selected: places.routeView === "importExport"
        onClicked: places.go({ view: "importExport", tab: "import" })
    }

    // ---- The extensions' entries ----------------------------------------------------------------
    // One that opens a view is selected while that view shows.
    Repeater {
        model: places.itemsKey !== "" ? Workspace.extensions.contributions("sidebar", places.itemsKey.length) : places.noRows
        delegate: Column {
            id: extensionEntry
            required property var modelData
            required property int index
            required property string extension
            required property string tooltip
            required property string view
            readonly property string itemId: UiModels.stringField(extensionEntry.modelData, "id")
            width: places.width
            Divider { shown: extensionEntry.index === 0 }
            PlaceRow {
                objectName: "sidebarNav_ext_" + extensionEntry.itemId
                text: extensionEntry.tooltip
                iconName: UiModels.stringField(extensionEntry.modelData, "icon") !== ""
                          ? UiModels.stringField(extensionEntry.modelData, "icon") : "puzzle"
                selected: extensionEntry.view !== "" && places.routeView === "extension"
                          && AppController.routeText(AppController.currentRoute, "extension") === extensionEntry.extension
                          && AppController.routeText(AppController.currentRoute, "name") === extensionEntry.view
                onClicked: {
                    AppScripting.activate("sidebar", extensionEntry.extension, extensionEntry.itemId, "", -1)
                    places.navigated()
                }
            }
        }
    }
    // The pages below: parted from the places.
    Divider { shown: true }

    /// A thin divider between groups, inset from both sides (DESIGN.md: rows of the menu-sheet
    /// style, no cards).
    component Divider: Item {
        id: divider
        property bool shown: false
        objectName: "drawerPlacesDivider"
        width: places.width
        // (12 px of room above and below on touch screens, 8 with a mouse.)
        readonly property int room: Theme.touchUi ? Theme.space3 : Theme.space2
        height: shown ? 2 * room + 1 : 0
        visible: shown
        Rectangle {
            x: places.inset
            y: divider.room
            width: parent.width - 2 * places.inset
            height: 1
            color: Theme.borderSubtle
        }
    }

    /// One place: its line icon, its name, a trailing count; the current one selected.
    component PlaceRow: T.ItemDelegate {
        id: row
        property string iconName
        property bool selected: false
        /// A count after the name (the flashcards to study now); 0: none.
        property int count: 0
        width: places.width
        implicitHeight: places.rowHeight
        leftPadding: places.inset
        rightPadding: places.inset
        spacing: places.inset
        // The keyboard from Tab only, as the rail's buttons: a tap leaves it where it was.
        focusPolicy: Qt.TabFocus
        hoverEnabled: !Theme.touchUi
        highlighted: selected
        Accessible.role: Accessible.Button
        Accessible.name: row.text
        Accessible.description: row.count > 0 ? qsTr("%n to study now", "", row.count) : ""
        Accessible.checked: row.selected
        Keys.onReturnPressed: row.click()
        Keys.onEnterPressed: row.click()

        contentItem: Item {
            // 22 px in ink muted (UX benchmark round 6, `phone`: at 18 px in ink faint "a long dense
            // list with small row icons").
            BIcon {
                id: rowIcon
                objectName: "drawerPlaceIcon"
                anchors.verticalCenter: parent.verticalCenter
                name: row.iconName
                size: 22
                color: row.selected ? Theme.fg : Theme.fgMuted
            }
            BText {
                objectName: "drawerPlaceName"
                x: rowIcon.width + row.spacing
                width: (rowCount.visible ? rowCount.x - Theme.space2 : parent.width) - x
                anchors.verticalCenter: parent.verticalCenter
                text: row.text
                elide: Text.ElideRight
                font.weight: row.selected ? Theme.weightSemiBold : Theme.weightNormal
                Accessible.ignored: true
            }
            Text {
                id: rowCount
                objectName: "drawerPlaceCount"
                visible: row.count > 0
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                text: row.count > 99 ? "99+" : "" + row.count
                textFormat: Text.PlainText
                font.family: Theme.fontMono
                font.pixelSize: Theme.textSm
                font.weight: Theme.weightMedium
                font.features: { "tnum": 1 }
                color: Theme.dangerText
                Accessible.ignored: true
            }
        }
        background: Rectangle {
            radius: Theme.radius
            color: row.selected ? Theme.bgSelected : row.down ? Theme.bgPressed : row.hovered ? Theme.bgHover : "transparent"
            Behavior on color { ColorAnimation { duration: Theme.durationInstant } }
            BFocusRing {
                visible: row.visualFocus
                targetRadius: Theme.radius
                inset: true
            }
        }
    }
}
