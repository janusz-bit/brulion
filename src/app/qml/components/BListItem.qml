pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Templates as T
import Brulion

// BListItem — row for sidebars, lists and pickers: icon, title, subtitle, trailing content.
//
//   BListItem { iconName: "book-open"; text: qsTr("Journal"); selected: true; count: 3 }
//   BListItem { iconName: "file-text"; text: page.title; subtitle: page.folder
//               trailing: BKbd { sequence: "Ctrl+1" } }
//
// iconName "theme:light" / "theme:dark" / "theme:system": a miniature of the page in that theme
//              (BThemePreview) in the icon's place — the command palette's theme commands
// iconEmoji:   an emoji in the icon's place instead of iconName (a page's icon, docs/UI.md "Page
//              icon and cover"; plain text)
// text:        the title (also the accessible name)
// titleMarkup: optional escaped rich text for the title (e.g. TextHelper.markMatches) —
//              never raw note content
// subtitle:    second line (muted, plain text: a file name is never markup); the row grows to
//              the two-line height
// subtitleMarkup: optional escaped rich text for the subtitle (TextHelper.markMatches: a
//              search's match) — never raw note content; `subtitle` still says it to
//              accessibility and decides the height
// subtitleColor: the subtitle's colour (default fgMuted; a failure's danger)
// subtitleInline: the subtitle after the title on the same line instead (textSm, fgMuted,
//              Theme.space2 apart, on the title's baseline): the row keeps the one-line height.
//              The title keeps its width first; the subtitle elides and is dropped under 48 px
//              (the accessible name still says it). The floating command palette's rows.
// count:       badge on the right (≥ 0 shows); `trailing`: any item on the right
// selected:    current item (tinted background, bold title, accent bar on the left when
//              `selectionBar`); hover/press/keyboard focus states built in
// strong:      the title semibold also when not selected (an unread conversation)
// dense:       a navigation list's row (sidebar, drawer, tree): listItemHeightDense with a
//              mouse, exactly the touch target (44 px) on touch UIs; a two-line row keeps
//              listItemHeightTwoLine
T.ItemDelegate {
    id: control

    property string iconName
    property string iconEmoji
    property color iconColor: selected ? Theme.fg : Theme.fgMuted
    property string titleMarkup
    property string subtitle
    property string subtitleMarkup
    property color subtitleColor: Theme.fgMuted
    property bool subtitleInline: false
    /// The subtitle's size (default Label, `Theme.textSm`; the floating palette's descriptions at
    /// `Theme.textMargin`, DESIGN.md "Palette").
    property int subtitlePixelSize: Theme.textSm
    property int count: -1
    property bool selected: false
    property bool strong: false
    property bool selectionBar: false
    property Item trailing: null
    property bool dense: false

    implicitWidth: Math.max(implicitBackgroundWidth + leftInset + rightInset,
                            implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: Math.max(subtitle !== "" && !subtitleInline ? Theme.listItemHeightTwoLine
                             : dense ? (Theme.touchUi ? Theme.touchTarget : Theme.listItemHeightDense)
                             : Theme.listItemHeight,
                             implicitContentHeight + topPadding + bottomPadding)
    leftPadding: Theme.touchUi ? 14 : 10
    rightPadding: Theme.touchUi ? 12 : 8
    topPadding: 4
    bottomPadding: 4
    spacing: Theme.touchUi ? 14 : 10
    focusPolicy: Qt.StrongFocus
    hoverEnabled: !Theme.touchUi
    highlighted: selected

    font.family: Theme.fontUi
    font.pixelSize: Theme.textBase

    Keys.onReturnPressed: control.click()
    Keys.onEnterPressed: control.click()

    Accessible.role: Accessible.ListItem
    Accessible.name: subtitle !== "" ? text + ", " + subtitle : text
    Accessible.selected: selected

    onTrailingChanged: {
        if (trailing) {
            trailing.parent = trailingSlot
            trailing.anchors.verticalCenter = trailingSlot.verticalCenter
            trailing.anchors.right = trailingSlot.right
        }
    }

    contentItem: Item {
        implicitHeight: Math.max(textColumn.implicitHeight, icon.height)
        implicitWidth: textColumn.x
                       + (textColumn.inline ? titleLabel.implicitWidth + Theme.space2 + subtitleLabel.implicitWidth
                                            : Math.max(titleLabel.implicitWidth, subtitleLabel.implicitWidth))
                       + trailingSlot.room

        BIcon {
            id: icon
            y: Math.round(parent.height / 2) - Math.round(height / 2)
            readonly property string themePreview: Js.startsWith(control.iconName, "theme:")
                                                   ? Js.sliceFrom(control.iconName, 6) : ""
            name: control.iconEmoji !== "" || themePreview !== "" ? "" : control.iconName
            collapseWhenEmpty: control.iconEmoji === "" && themePreview === ""
            size: Theme.iconSize
            color: control.iconColor
            // The theme a command gives, as a miniature of the page (made only for those rows).
            Loader {
                x: Math.round(parent.width / 2) - Math.round(width / 2)
                y: Math.round(parent.height / 2) - Math.round(height / 2)
                active: icon.themePreview !== ""
                sourceComponent: BThemePreview {
                    objectName: "listItemThemePreview"
                    // Wider than the icon's place (UX benchmark round 6: "the miniature is
                    // small"), centred on it: the row's left padding takes the overhang.
                    width: Theme.iconSize + 10
                    height: Theme.iconSize
                    radius: 4
                    detail: false
                    mode: icon.themePreview
                }
            }
            // A page's emoji (made only where there is one).
            Loader {
                x: Math.round(parent.width / 2) - Math.round(width / 2)
                y: Math.round(parent.height / 2) - Math.round(height / 2)
                active: control.iconEmoji !== ""
                sourceComponent: Text {
                    text: control.iconEmoji
                    textFormat: Text.PlainText
                    font.pixelSize: Math.round(Theme.iconSize * 0.85)
                    color: Theme.fg
                    Accessible.ignored: true
                }
            }
        }

        // The title, and the subtitle under it (or after it: subtitleInline).
        Item {
            id: textColumn
            /// The subtitle sits on the title's line.
            readonly property bool inline: control.subtitleInline && control.subtitle !== ""
            anchors.verticalCenter: parent.verticalCenter
            x: icon.width > 0 ? icon.width + control.spacing : 0
            width: parent.width - x - trailingSlot.room
            implicitHeight: titleLabel.implicitHeight
                            + (subtitleLabel.visible && !inline ? 1 + subtitleLabel.implicitHeight : 0)
            height: implicitHeight

            Text {
                id: titleLabel
                // Inline: its own width first (the subtitle takes what is left).
                width: textColumn.inline ? Math.min(implicitWidth, parent.width) : parent.width
                text: control.titleMarkup !== "" ? control.titleMarkup : control.text
                textFormat: control.titleMarkup !== "" ? Text.StyledText : Text.PlainText
                font.family: control.font.family
                font.pixelSize: control.font.pixelSize
                font.weight: control.selected || control.strong ? Theme.weightSemiBold : Theme.weightNormal
                color: Theme.fg
                elide: Text.ElideRight
                maximumLineCount: 1
            }
            Text {
                id: subtitleLabel
                readonly property real room: textColumn.inline ? textColumn.width - titleLabel.width - Theme.space2
                                                               : textColumn.width
                x: textColumn.inline ? titleLabel.width + Theme.space2 : 0
                // Inline: on the title's baseline.
                y: textColumn.inline ? titleLabel.baselineOffset - baselineOffset : titleLabel.height + 1
                width: Math.max(0, room)
                visible: control.subtitle !== "" && (!textColumn.inline || room >= 48)
                text: control.subtitleMarkup !== "" ? control.subtitleMarkup : control.subtitle
                textFormat: control.subtitleMarkup !== "" ? Text.StyledText : Text.PlainText
                font.family: Theme.fontUi
                font.pixelSize: control.subtitlePixelSize
                color: control.subtitleColor
                // (A match is near the excerpt's start: its end goes.)
                elide: control.subtitleMarkup !== "" ? Text.ElideRight : Text.ElideMiddle
                maximumLineCount: 1
            }
        }

        Item {
            id: trailingSlot
            anchors.right: parent.right
            height: parent.height
            width: control.trailing && control.trailing.visible ? control.trailing.implicitWidth
                 : countBadge.visible ? countBadge.width : 0
            /// What the slot takes of the row (with the gap before it).
            readonly property real room: width > 0 ? width + 8 : 0

            // (Made for an item with a count only.)
            Loader {
                id: countBadge
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                active: control.count > 0 && !control.trailing
                visible: active
                sourceComponent: BBadge {
                    count: control.count
                    variant: control.selected ? "accent" : "neutral"
                }
            }
        }
    }

    background: Rectangle {
        radius: Theme.radius
        color: control.selected ? Theme.bgSelected
             : control.down ? Theme.bgPressed
             : control.hovered || control.visualFocus ? Theme.bgHover
             : "transparent"
        Behavior on color { ColorAnimation { duration: Theme.durationInstant } }

        Rectangle {
            visible: control.selected && control.selectionBar
            y: 6
            width: 3
            height: parent.height - 12
            radius: 1.5
            color: Theme.accent
        }

        BFocusRing {
            visible: control.visualFocus
            targetRadius: Theme.radius
            inset: true
        }
    }

    opacity: enabled ? 1 : Theme.disabledOpacity
}
