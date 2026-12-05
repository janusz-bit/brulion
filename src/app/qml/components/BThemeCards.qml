pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Brulion

// BThemeCards — the theme as three preview cards (DESIGN.md "Theme cards", Settings → Appearance):
// System, Light and Dark, each a miniature of the page in that theme (BThemePreview: the real
// palette with the user's accent), its name with its icon under it. The chosen card is outlined in
// the accent (2 px) with a check on its corner; "System" says what the system gives now ("Dark
// now"). A radio group: one Tab stop, arrows move the choice, the focus ring on the card. The
// cards share the width (at most `maxCardWidth` each), so three fit a 412-px phone.
//
//   BThemeCards { value: AppSettings.themeMode; onActivated: (mode) => AppSettings.themeMode = mode }
Item {
    id: cards

    property string value: "system"
    property int maxCardWidth: 200
    readonly property list<var> modes: [
        { value: "system", text: qsTr("System"), icon: "monitor" },
        { value: "light", text: qsTr("Light"), icon: "sun" },
        { value: "dark", text: qsTr("Dark"), icon: "moon" }
    ]
    readonly property int gap: Theme.space3
    readonly property real cardWidth: Math.floor(Math.min(cards.maxCardWidth, (cards.width - 2 * cards.gap) / 3))

    signal activated(string value)

    /// The choice `step` cards away (arrows), taken at once as a radio group's.
    function move(step: int): void {
        let at = 0
        for (let i = 0; i < cards.modes.length; ++i)
            if (AppController.routeText(cards.modes[i], "value") === cards.value)
                at = i
        const next = Math.max(0, Math.min(cards.modes.length - 1, at + step))
        if (next !== at)
            cards.activated(AppController.routeText(cards.modes[next], "value"))
        const card = repeater.itemAt(next)
        if (card)
            card.forceActiveFocus(Qt.TabFocusReason)
    }

    implicitWidth: 3 * cards.maxCardWidth + 2 * cards.gap
    implicitHeight: row.implicitHeight
    Accessible.role: Accessible.Grouping
    Accessible.name: qsTr("Theme")

    Row {
        id: row
        spacing: cards.gap
        Repeater {
            id: repeater
            model: cards.modes
            delegate: T.AbstractButton {
                id: card
                required property var modelData
                required property int index
                readonly property string mode: AppController.routeText(card.modelData, "value")
                readonly property bool chosen: cards.value === card.mode
                objectName: "themeCard_" + card.mode
                width: cards.cardWidth
                implicitHeight: preview.height + Theme.space2 + nameRow.implicitHeight + 2
                // One Tab stop: the chosen card (arrows move between them).
                focusPolicy: card.chosen ? Qt.StrongFocus : Qt.NoFocus
                hoverEnabled: !Theme.touchUi
                Accessible.role: Accessible.RadioButton
                Accessible.name: AppController.routeText(card.modelData, "text")
                Accessible.description: card.mode === "system" ? card.systemNow : ""
                Accessible.checked: card.chosen
                readonly property string systemNow: Application.styleHints.colorScheme === Qt.ColorScheme.Light
                                                    ? qsTr("Light now") : qsTr("Dark now")
                onClicked: cards.activated(card.mode)
                Keys.onLeftPressed: cards.move(Application.layoutDirection === Qt.RightToLeft ? 1 : -1)
                Keys.onRightPressed: cards.move(Application.layoutDirection === Qt.RightToLeft ? -1 : 1)
                Keys.onUpPressed: cards.move(-1)
                Keys.onDownPressed: cards.move(1)

                contentItem: Item {}
                background: Item {
                    implicitWidth: cards.cardWidth
                    // The miniature, framed: the accent's 2-px outline when chosen, a hover one.
                    Rectangle {
                        id: outline
                        width: card.width
                        height: preview.height + 8
                        radius: Theme.radius + 2
                        color: "transparent"
                        border.width: card.chosen ? 2 : 1
                        border.color: card.chosen ? Theme.accent
                                    : card.hovered ? Theme.borderStrong : Theme.borderSubtle
                        Behavior on border.color { ColorAnimation { duration: Theme.durationFast } }
                        BThemePreview {
                            id: preview
                            x: 4
                            y: 4
                            width: card.width - 8
                            height: Math.round(width * 0.6)
                            radius: Theme.radius - 1
                            mode: card.mode
                            scale: card.pressed ? 0.98 : 1
                            Behavior on scale { NumberAnimation { duration: Theme.durationInstant } }
                        }
                        // The chosen one's check on the miniature's corner.
                        Rectangle {
                            visible: card.chosen
                            x: parent.width - width - 8
                            y: 8
                            width: Theme.touchUi ? 22 : 20
                            height: width
                            radius: width / 2
                            color: Theme.accentSolid
                            BIcon {
                                anchors.centerIn: parent
                                name: "check"
                                size: Theme.iconSizeSm
                                color: Theme.fgOnAccent
                            }
                        }
                        BFocusRing {
                            visible: card.visualFocus
                            targetRadius: outline.radius
                        }
                    }
                    // The name with its icon; "System" with what it gives now.
                    Row {
                        id: nameRow
                        y: outline.height + Theme.space2
                        width: card.width
                        spacing: Theme.space1 + 2
                        BIcon {
                            anchors.verticalCenter: parent.verticalCenter
                            name: AppController.routeText(card.modelData, "icon")
                            size: Theme.iconSizeSm
                            color: card.chosen ? Theme.fg : Theme.fgMuted
                        }
                        BText {
                            anchors.verticalCenter: parent.verticalCenter
                            text: AppController.routeText(card.modelData, "text")
                            font.weight: card.chosen ? Theme.weightSemiBold : Theme.weightMedium
                            color: card.chosen ? Theme.fg : Theme.fgMuted
                        }
                        BText {
                            objectName: "themeCardNow"
                            anchors.verticalCenter: parent.verticalCenter
                            visible: card.mode === "system" && cards.cardWidth >= 150
                            text: "· " + card.systemNow
                            variant: "muted"
                            font.pixelSize: Theme.textSm
                        }
                    }
                }
            }
        }
    }
}
