pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// BThemePreview — a miniature of Brulion's page in a theme (DESIGN.md "Theme cards"): the rail
// with the current place lit, a title, a few outline rows, the margin's coral tick beside one of
// them and an amber reminder chip — in the theme's real colours, the user's accent and surfaces
// (ThemeColors, the same palette the app takes), so the card shows what the choice gives, not a
// generic light/dark tile. `mode` "light" or "dark"; "system" splits it — light on the left, dark
// on the right. `detail` false draws only the surfaces and the coral tick (an icon-sized
// miniature: the command palette's "Switch to light theme").
//
//   BThemePreview { mode: "light"; width: 160; height: 100 }
Item {
    id: preview

    property string mode: "light"
    /// The rows, title and chip (off at icon size, where they would be noise).
    property bool detail: true
    property real radius: Theme.radiusSm

    ThemeColors {
        id: lightColors
        dark: false
        lightSurface: Theme.lightSurface
        darkSurface: Theme.darkSurface
        accentName: Theme.accentName
        customAccent: Theme.customAccent
        newLook: Theme.newLook
    }
    ThemeColors {
        id: darkColors
        dark: true
        lightSurface: Theme.lightSurface
        darkSurface: Theme.darkSurface
        accentName: Theme.accentName
        customAccent: Theme.customAccent
        newLook: Theme.newLook
    }

    Accessible.ignored: true

    // The page, once per half: the left one's colours ("system": light), the right one's (dark).
    component Page: Item {
        id: page
        required property ThemeColors colors
        readonly property real unit: Math.max(1, Math.round(height / 22))
        // (Rounded where the card's corners are: no clip to a rounded shape needed.)
        Rectangle {
            anchors.fill: parent
            radius: preview.radius
            color: page.colors.bg
        }
        // The rail, the current place on a coral-tinted square.
        Rectangle {
            id: rail
            width: Math.round(page.width * 0.13)
            height: page.height
            radius: preview.radius
            color: page.colors.bgRail
            // Its right side square.
            Rectangle {
                x: Math.round(rail.width / 2)
                width: rail.width - x
                height: rail.height
                color: rail.color
            }
            Column {
                visible: preview.detail
                x: Math.round((parent.width - width) / 2)
                y: Math.round(page.height * 0.12)
                spacing: Math.round(page.height * 0.07)
                Repeater {
                    model: 4
                    delegate: Rectangle {
                        required property int index
                        width: Math.max(3, Math.round(page.width * 0.055))
                        height: width
                        radius: Math.round(width / 3)
                        color: index === 0 ? page.colors.accent : page.colors.fgFaint
                        opacity: index === 0 ? 1 : 0.7
                    }
                }
            }
        }
        // The text column: a title, rows with their bullets, a reminder chip.
        Item {
            id: column
            x: Math.round(page.width * 0.24)
            y: Math.round(page.height * 0.14)
            width: page.width - x - Math.round(page.width * 0.08)
            height: page.height - y
            Rectangle {
                visible: preview.detail
                width: Math.round(column.width * 0.62)
                height: Math.max(2, Math.round(page.unit * 2.2))
                radius: height / 2
                color: page.colors.fg
            }
            Repeater {
                model: preview.detail ? 4 : 0
                delegate: Item {
                    id: line
                    required property int index
                    readonly property list<real> widths: [0.92, 0.7, 0.84, 0.48]
                    y: Math.round(page.height * (0.2 + 0.14 * index))
                    width: column.width
                    height: Math.max(2, Math.round(page.unit * 1.3))
                    Rectangle {
                        width: line.height
                        height: width
                        radius: width / 2
                        color: page.colors.fgMuted
                    }
                    Rectangle {
                        x: line.height * 2.2
                        width: Math.round((line.width - x) * line.widths[line.index])
                        height: line.height
                        radius: height / 2
                        color: page.colors.fgMuted
                        opacity: 0.75
                    }
                    // The reminder's amber chip at the second row's end.
                    Rectangle {
                        visible: line.index === 1
                        x: Math.round(line.height * 2.2 + (line.width - line.height * 2.2) * 0.74)
                        y: -Math.round(line.height * 0.4)
                        width: Math.round(line.width * 0.24)
                        height: Math.round(line.height * 1.8)
                        radius: height / 2
                        color: page.colors.chipReminderFg
                        opacity: 0.85
                    }
                }
            }
        }
        // The margin's coral tick beside the second row (the signature: DESIGN.md "The margin").
        Rectangle {
            x: column.x - Math.round(page.width * 0.07)
            y: preview.detail ? column.y + Math.round(page.height * 0.34) : Math.round(page.height * 0.42)
            width: Math.max(3, Math.round(page.width * 0.05))
            height: Math.max(2, Math.round(page.unit * 1.3))
            radius: height / 2
            color: page.colors.marginTickReminder
        }
    }

    Item {
        id: frame
        anchors.fill: parent
        // "system": the light page's left half beside the dark page's right half (each page draws
        // its own rounded corners, the halves only cut it straight down the middle).
        Item {
            id: leftHalf
            width: preview.mode === "system" ? Math.round(frame.width / 2) : frame.width
            height: frame.height
            clip: preview.mode === "system"
            Page {
                width: frame.width
                height: frame.height
                colors: preview.mode === "dark" ? darkColors : lightColors
            }
        }
        Item {
            visible: preview.mode === "system"
            x: leftHalf.width
            width: frame.width - leftHalf.width
            height: frame.height
            clip: true
            Page {
                x: -leftHalf.width
                width: frame.width
                height: frame.height
                colors: darkColors
            }
        }
        // A hairline round it: the dark page on a dark card, the light one on paper.
        Rectangle {
            anchors.fill: parent
            radius: preview.radius
            color: "transparent"
            border.width: 1
            border.color: Theme.fg.alpha(0.16)
        }
    }
}
