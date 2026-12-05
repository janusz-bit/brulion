pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// ShellNotebookMenu — quick switch between notebooks: the recent ones (the current one checked),
// the documentation, any other folder. The rail's notebook mark (ShellRail) and the phone drawer's
// notebook row (ShellSidebar `inDrawer`) open it; `navigated()` after a choice (the drawer closes).
BMenu {
    id: notebookMenu
    objectName: "notebookMenu"

    signal navigated()

    readonly property string current: AppSettings.currentVault
    readonly property string docsPath: AppController.docsVaultPath

    Repeater {
        // (The documentation is the item below: its row is not shown.)
        model: AppSettings.recentVaults
        delegate: BMenuItem {
            id: recent
            required property string path
            required property string name
            objectName: "notebookMenuRecent"
            visible: path !== notebookMenu.docsPath
            height: visible ? implicitHeight : 0
            // Not `checked`: a checkable item has already toggled it when onTriggered runs,
            // so the first click on another notebook would do nothing. (A Binding: it
            // follows isCurrent again after the toggle; onTriggered puts it back at once.)
            readonly property bool isCurrent: path === notebookMenu.current
            text: name
            iconName: "folder"
            checkable: true
            Binding on checked { value: recent.isCurrent }
            onTriggered: {
                recent.checked = recent.isCurrent
                if (!recent.isCurrent)
                    AppController.openRecentVault(recent.path)
                notebookMenu.navigated()
            }
        }
    }
    BMenuSeparator {}
    BMenuItem {
        objectName: "notebookMenuDocs"
        visible: notebookMenu.docsPath !== ""
        height: visible ? implicitHeight : 0
        text: qsTr("Brulion Documentation")
        iconName: "circle-help"
        // (Its key opens the documentation; from the documentation it goes back.)
        shortcut: docsItem.isCurrent ? "" : ShortcutMap.sequences["vault.docs"] || ""
        id: docsItem
        readonly property bool isCurrent: notebookMenu.docsPath === notebookMenu.current
        checkable: true
        Binding on checked { value: docsItem.isCurrent }
        onTriggered: {
            docsItem.checked = docsItem.isCurrent
            if (!docsItem.isCurrent)
                AppController.openDocsVault()
            notebookMenu.navigated()
        }
    }
    BMenuItem {
        text: qsTr("Open another notebook…")
        iconName: "folder-open"
        onTriggered: {
            notebookMenu.navigated()
            AppController.closeVault()
        }
    }
}
