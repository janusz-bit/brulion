pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// CodeViewsMenu — the rail folded into Agenci's thread list (DESIGN.md "Layout" → "Agents": one
// navigation column; docs/UI.md "Code mode"). On the desktop, while the thread list shows, AppShell
// hides the rail (ShellRail) and CodeSidebar's header name opens this menu instead: every place of
// the rail, each with its icon, name and shortcut — the views shown there (AppSettings.railViews, the
// ones hidden in Settings left out), Agents (checked while a thread shows), the extensions' entries,
// Sync, the theme, Settings and the notebooks (the rail's notebook switcher). Keyboard: the menu's
// own (Down, Enter); the views' shortcuts work as ever.
BMenu {
    id: menu
    objectName: "codeViewsMenu"

    readonly property string routeView: AppController.currentView
    /// The rail's views, with the same names and icons (ShellRail.entries).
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
    readonly property list<var> noRows: []
    /// The extensions' entries as text: made again only when they change (as the rail's).
    readonly property string itemsKey: Workspace.extensions !== null
                                       ? Workspace.extensions.contributionsKey("sidebar", Workspace.extensions.appRevision) : ""

    /// One field of the entry of `view` ("" none).
    function entryField(view: string, field: string): string {
        for (let j = 0; j < menu.entries.length; ++j)
            if (AppController.routeText(menu.entries[j], "entryView") === view)
                return AppController.routeText(menu.entries[j], field)
        return ""
    }
    /// The view is offered on the rail: not hidden in the settings, the built-in extensions' views only
    /// while switched on (ShellRail.shows in the new look).
    function shows(view: string): bool {
        return menu.entryField(view, "entryView") !== "" && AppSettings.sidebarHidden.indexOf(view) < 0
                && (view !== "gym" || AppSettings.gymEnabled) && (view !== "habits" || AppSettings.habitsEnabled)
                && (view !== "flashcards" || AppSettings.flashcardsEnabled)
    }
    function isCurrent(view: string): bool {
        const also = menu.entryField(view, "entryAlso")
        return menu.routeView === view || (also !== "" && menu.routeView === also)
    }

    Repeater {
        model: AppSettings.railViews
        delegate: BMenuItem {
            id: entry
            required property string modelData
            readonly property bool current: menu.isCurrent(entry.modelData)
            objectName: "codeViews_" + entry.modelData
            visible: menu.shows(entry.modelData)
            height: visible ? implicitHeight : 0
            text: menu.entryField(entry.modelData, "entryTitle")
            iconName: menu.entryField(entry.modelData, "entryIcon")
            shortcut: AppController.routeText(ShortcutMap.sequences, "go." + entry.modelData)
            hint: entry.modelData === "flashcards" && Workspace.extensions.flashcardsDue > 0
                  ? qsTr("%n to study now", "", Workspace.extensions.flashcardsDue) : ""
            // (Not `checked` alone: a checkable item has toggled it when onTriggered runs.)
            checkable: true
            Binding on checked { value: entry.current }
            onTriggered: {
                entry.checked = entry.current
                AppController.navigate({ view: entry.modelData })
            }
        }
    }
    BMenuItem {
        id: agentsItem
        objectName: "codeViews_agents"
        readonly property bool current: menu.routeView === "code"
        text: qsTr("Agents")
        iconName: "sparkles"
        shortcut: AppController.routeText(ShortcutMap.sequences, "mode.code")
        checkable: true
        Binding on checked { value: agentsItem.current }
        onTriggered: {
            agentsItem.checked = agentsItem.current
            if (AppController.currentView !== "code")
                AppController.navigate(AppController.agentsHome())
        }
    }
    // The extensions' entries (brulion.app.contribute("sidebar", …)), as on the rail.
    BMenuSeparator {
        visible: extensionsRepeater.count > 0
        height: visible ? implicitHeight : 0
    }
    Repeater {
        id: extensionsRepeater
        model: menu.itemsKey !== "" ? Workspace.extensions.contributions("sidebar", menu.itemsKey.length) : menu.noRows
        delegate: BMenuItem {
            id: extensionEntry
            required property var modelData
            required property string extension
            required property string tooltip
            required property string view
            readonly property string itemId: UiModels.stringField(extensionEntry.modelData, "id")
            objectName: "codeViews_ext_" + extensionEntry.itemId
            text: extensionEntry.tooltip
            iconName: UiModels.stringField(extensionEntry.modelData, "icon") !== ""
                      ? UiModels.stringField(extensionEntry.modelData, "icon") : "puzzle"
            onTriggered: AppScripting.activate("sidebar", extensionEntry.extension, extensionEntry.itemId, "", -1)
        }
    }
    BMenuSeparator {}
    BMenuItem {
        objectName: "codeViews_sync"
        text: qsTr("Sync")
        iconName: "refresh-cw"
        onTriggered: AppController.navigate({ view: "sync" })
    }
    BMenuItem {
        objectName: "codeViews_theme"
        text: Theme.dark ? qsTr("Switch to light theme") : qsTr("Switch to dark theme")
        iconName: Theme.dark ? "sun" : "moon"
        onTriggered: AppController.requestUiAction("toggleTheme")
    }
    BMenuItem {
        id: settingsItem
        objectName: "codeViews_settings"
        readonly property bool current: menu.routeView === "settings"
        text: qsTr("Settings")
        iconName: "settings"
        shortcut: AppController.routeText(ShortcutMap.sequences, "go.settings")
        checkable: true
        Binding on checked { value: settingsItem.current }
        onTriggered: {
            settingsItem.checked = settingsItem.current
            AppController.navigate({ view: "settings" })
        }
    }
    // The notebooks (the rail's notebook switcher): the recent ones, the documentation, another one.
    BMenu {
        id: notebooks
        objectName: "codeViews_notebooks"
        readonly property string current: AppSettings.currentVault
        readonly property string docsPath: AppController.docsVaultPath
        title: qsTr("Switch notebook")
        iconName: "notebook-pen"
        Repeater {
            model: AppSettings.recentVaults
            delegate: BMenuItem {
                id: recent
                required property string path
                required property string name
                readonly property bool isCurrent: recent.path === notebooks.current
                visible: recent.path !== notebooks.docsPath
                height: visible ? implicitHeight : 0
                text: recent.name
                iconName: "folder"
                checkable: true
                Binding on checked { value: recent.isCurrent }
                onTriggered: {
                    recent.checked = recent.isCurrent
                    if (!recent.isCurrent)
                        AppController.openRecentVault(recent.path)
                }
            }
        }
        BMenuSeparator {}
        BMenuItem {
            id: docsItem
            readonly property bool isCurrent: notebooks.docsPath === notebooks.current
            visible: notebooks.docsPath !== ""
            height: visible ? implicitHeight : 0
            text: qsTr("Brulion Documentation")
            iconName: "circle-help"
            checkable: true
            Binding on checked { value: docsItem.isCurrent }
            onTriggered: {
                docsItem.checked = docsItem.isCurrent
                if (!docsItem.isCurrent)
                    AppController.openDocsVault()
            }
        }
        BMenuItem {
            text: qsTr("Open another notebook…")
            iconName: "folder-open"
            onTriggered: AppController.closeVault()
        }
    }
}
