pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Brulion

// ShellDrawerFoot — the foot of the phone's drawer (DESIGN.md "Drawer (phone)"), under its one
// scrolling column: one row of three labelled line icons — the sync state (a tap syncs now with a
// sync engine; without one, while it runs, or on a long press: the sync center), the theme (light
// ⇄ dark, named by what it gives) and Settings. What the desktop's rail keeps at its foot.
// `navigated()` once a view opened: the drawer closes (the theme and a sync leave it open).
Rectangle {
    id: foot

    signal navigated()

    readonly property string routeView: AppController.currentView

    function go(route: var): void {
        AppController.navigate(route)
        foot.navigated()
    }

    objectName: "drawerFoot"
    implicitHeight: footRow.implicitHeight + Theme.space1
    color: "transparent"
    Accessible.role: Accessible.ToolBar
    Accessible.name: qsTr("Sync, theme and settings")

    // The sync's state and words, as the rail's status shows them (never shown itself).
    ShellSyncFooter {
        id: syncStatus
        visible: false
        compact: true
    }

    // Parted from the scrolling column above.
    Rectangle {
        x: Theme.space4
        width: parent.width - 2 * Theme.space4
        height: 1
        color: Theme.borderSubtle
    }

    RowLayout {
        id: footRow
        x: Theme.space1
        y: Theme.space1
        width: parent.width - 2 * Theme.space1
        spacing: 0

        FootButton {
            id: syncButton
            objectName: "drawerSync"
            iconName: syncStatus.iconName
            busy: syncStatus.syncState === "syncing"
            failed: syncStatus.syncState === "error"
            text: syncStatus.shortText
            Accessible.name: qsTr("Sync: %1").arg(syncStatus.statusText)
            Accessible.description: AppController.syncAvailable && !syncButton.busy ? qsTr("Tap to sync now, hold for the sync center") : ""
            onClicked: {
                if (AppController.syncAvailable && !syncButton.busy)
                    AppController.requestSync()
                else
                    foot.go({ view: "sync" })
            }
            onPressAndHold: foot.go({ view: "sync" })
        }
        // Light ⇄ dark in one tap (the rail's sun / moon on the desktop).
        FootButton {
            objectName: "drawerTheme"
            iconName: Theme.dark ? "sun" : "moon"
            text: qsTr("Theme")
            Accessible.name: Theme.dark ? qsTr("Switch to light theme") : qsTr("Switch to dark theme")
            onClicked: AppController.requestUiAction("toggleTheme")
        }
        FootButton {
            objectName: "drawerSettings"
            iconName: "settings"
            text: qsTr("Settings")
            selected: foot.routeView === "settings"
            Accessible.name: qsTr("Settings")
            onClicked: foot.go({ view: "settings" })
        }
    }

    /// An icon over its name, a third of the row.
    component FootButton: T.AbstractButton {
        id: button
        property string iconName
        property bool selected: false
        /// The spinner in the icon's place (a sync running).
        property bool busy: false
        /// Crimson: a failure (the sync's).
        property bool failed: false
        readonly property color ink: button.failed ? Theme.dangerText : button.selected ? Theme.fg : Theme.fgMuted
        Layout.fillWidth: true
        Layout.preferredWidth: 1
        implicitHeight: Math.max(Theme.touchUi ? 56 : 48, buttonColumn.implicitHeight + 2 * Theme.space1)
        hoverEnabled: !Theme.touchUi
        focusPolicy: Qt.TabFocus
        Accessible.role: Accessible.Button
        Accessible.checked: button.selected
        Keys.onReturnPressed: button.click()
        Keys.onEnterPressed: button.click()

        contentItem: Item {
            Column {
                id: buttonColumn
                anchors.centerIn: parent
                width: parent.width
                spacing: 2
                Item {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: Theme.iconSize
                    height: Theme.iconSize
                    BIcon {
                        anchors.centerIn: parent
                        visible: !button.busy
                        name: button.iconName
                        size: Theme.iconSize
                        color: button.ink
                    }
                    BSpinner {
                        anchors.centerIn: parent
                        visible: button.busy
                        size: Theme.iconSizeSm
                    }
                }
                BText {
                    objectName: "drawerFootLabel"
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    text: button.text
                    elide: Text.ElideRight
                    font.pixelSize: Theme.textSm
                    font.weight: button.selected ? Theme.weightSemiBold : Theme.weightMedium
                    color: button.ink
                    Accessible.ignored: true
                }
            }
        }
        background: Rectangle {
            radius: Theme.radius
            color: button.selected ? Theme.bgSelected : button.down ? Theme.bgPressed : button.hovered ? Theme.bgHover : "transparent"
            Behavior on color { ColorAnimation { duration: Theme.durationInstant } }
            BFocusRing {
                visible: button.visualFocus
                targetRadius: Theme.radius
                inset: true
            }
        }
    }
}
