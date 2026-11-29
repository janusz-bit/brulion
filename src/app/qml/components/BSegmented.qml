pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Templates as T
import Brulion

// BSegmented — a small set of mutually exclusive options with a sliding selection.
//
//   BSegmented {
//       model: [{ value: "light", text: qsTr("Light"), icon: "sun" },
//               { value: "dark", text: qsTr("Dark"), icon: "moon" }]
//       currentValue: Theme.mode
//       onActivated: (value) => Theme.mode = value
//   }
//
// model: array of { value, text, icon } (or plain strings: value = text). One tab stop;
// Left/Right/Home/End move the selection (activated(value) is emitted for user changes).
// Bind currentValue to your state and update the state in onActivated (the binding is kept).
// `fill: true` stretches segments to the control's width, as evenly as their labels allow: the
// narrow ones widen to one shared width, a wider label keeps its own (none is cut); when their
// natural widths do not fit, the icons go first (the labels stay), then the labels share and elide.
// `naturalWidth`: its width unfilled, icons included, whatever `fill` is (a settings row measures it).
// `iconOnly: true` shows icons with the text as accessible name/tooltip.
// `controlled: true`: the selection only ever follows currentValue's binding — for a segment
// that may start an action instead of changing the state ("Other…" opening a picker that can
// be cancelled), so the selection never shows a value the state does not have.
T.Control {
    id: control

    property list<var> model
    property var currentValue
    property bool fill: false
    property bool iconOnly: false
    property bool controlled: false
    property string size: "normal"   // "small" | "normal"
    property string accessibleName

    signal activated(var value)

    /// { value, text, iconName } per segment (UiModels.segmentRows: a plain value v is
    /// { value: v, text: String(v), iconName: "" }).
    readonly property list<var> items: UiModels.segmentRows(model)
    readonly property int currentIndex: UiModels.indexOfValue(items, currentValue)
    /// The natural width of segment `i` (0 before it exists).
    function _naturalWidth(i: int): real {
        const segment = repeater.itemAt(i)
        return segment ? segment.implicitWidth : 0
    }
    /// The segments' natural widths' sum (for `fill`; repeater.count: re-evaluated once they exist).
    /// The segments made so far (Repeater.itemAdded): what the sums below follow.
    property int _made: 0
    readonly property real _implicitSum: {
        if (control._made === 0)
            return 0
        let sum = 0
        for (let i = 0; i < repeater.count; ++i)
            sum += _naturalWidth(i)
        return sum
    }
    /// Filling: the width every narrower segment widens to, so that Σ max(natural, width) is the
    /// available width (water-filling: the widest labels keep theirs, the rest share the room
    /// left); -1 when the natural widths do not fit.
    readonly property real _fillWidth: {
        const n = repeater.count
        let room = availableWidth
        let left = n
        if (left === 0 || _implicitSum > room)
            return -1
        // The widest first (equal widths together): each one wider than an even share of the
        // room left keeps its own width.
        let below = Infinity
        while (left > 0) {
            let widest = -1
            let ties = 0
            for (let i = 0; i < n; ++i) {
                const w = _naturalWidth(i)
                if (w < below && w > widest) {
                    widest = w
                    ties = 1
                } else if (w === widest) {
                    ++ties
                }
            }
            if (widest < 0 || widest <= room / left)
                break
            room -= widest * ties
            left -= ties
            below = widest
        }
        return room / left
    }
    /// The same with every segment's icon (whether it is shown or not).
    readonly property real _withIconsSum: {
        if (control._made === 0)
            return 0
        let sum = 0
        for (let i = 0; i < repeater.count; ++i) {
            const segment = repeater.itemAt(i) as Segment
            if (segment)
                sum += segment.withIconWidth
        }
        return sum
    }
    /// The width it takes unfilled, with every segment's icon — independent of `fill` (and of
    /// the width it is given): what ShellSettingRow measures to put it beside its text.
    readonly property real naturalWidth: _withIconsSum + leftPadding + rightPadding
    /// The icons are shown: always, except a filling control whose segments would not fit with
    /// them (a narrow phone) — the labels say the same.
    readonly property bool iconsShown: iconOnly || !fill || _withIconsSum <= availableWidth
    readonly property int visualHeight: size === "small" ? Theme.controlHeightSm : Theme.controlHeight
    readonly property int hitHeight: Math.max(visualHeight, Theme.touchUi ? Theme.touchTarget : 0)
    readonly property int iconSize: size === "small" ? Theme.iconSizeSm : Theme.iconSize

    /// Segment `index`'s value is currentValue (===).
    function isCurrentValue(index: int): bool {
        const value = UiModels.fieldAt(items, index, "value")
        return UiModels.strictEquals(value, currentValue)
    }
    function select(index: int): void {
        if (index < 0 || index >= items.length || index === currentIndex)
            return
        // Controlled use (`currentValue: model.x; onActivated: model.x = value`): the handler
        // updates the source and the binding follows — assigning here would break that
        // binding, and later changes of the source (another conflict choice, a reopened
        // dialog) would no longer show. Uncontrolled use: keep the selection ourselves.
        activated(UiModels.fieldAt(items, index, "value"))
        // (The value read again: the handler may have changed anything.)
        if (!controlled && !control.isCurrentValue(index))
            currentValue = UiModels.fieldAt(items, index, "value")
    }

    implicitWidth: Math.max(implicitBackgroundWidth, row.implicitWidth + leftPadding + rightPadding)
    implicitHeight: hitHeight
    topInset: (hitHeight - visualHeight) / 2
    bottomInset: topInset
    padding: 3
    topPadding: topInset + 3
    bottomPadding: bottomInset + 3
    focusPolicy: Qt.StrongFocus
    hoverEnabled: !Theme.touchUi

    Accessible.role: Accessible.PageTabList
    Accessible.name: accessibleName

    Keys.onLeftPressed: control.select(Math.max(0, control.currentIndex - 1))
    Keys.onRightPressed: control.select(Math.min(control.items.length - 1, control.currentIndex + 1))
    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Home) {
            control.select(0)
            event.accepted = true
        } else if (event.key === Qt.Key_End) {
            control.select(control.items.length - 1)
            event.accepted = true
        }
    }

    // The track: a sunken well. Dark: no frame — the well reads against the card and the
    // selected thumb's outline is the control's only one; light: a quiet frame that keeps the
    // control's shape on the paper page.
    background: Rectangle {
        implicitHeight: control.visualHeight
        radius: Theme.radius
        color: Theme.bgSunken
        border.width: Theme.dark ? 0 : 1
        border.color: Theme.borderSubtle
    }

    contentItem: Item {
        implicitWidth: row.implicitWidth
        implicitHeight: row.implicitHeight

        // Sliding thumb under the selected segment.
        Rectangle {
            id: thumb
            // repeater.count: re-evaluate once the segments exist (itemAt is not notifiable).
            readonly property Item target: repeater.count > 0 && control.currentIndex >= 0
                                           ? repeater.itemAt(control.currentIndex) : null
            visible: target !== null
            x: target ? target.x : 0
            width: target ? target.width : 0
            height: parent.height
            radius: Theme.radius - 2
            // Dark: the raised surface lightened by 12 % of the text colour (slate ≈ #424858,
            // ≈ 1.9:1 against the track instead of ≈ 1.36:1), so the choice reads at a glance as
            // light's white thumb does; from tokens, so every surface and accent follows.
            color: Theme.dark ? Theme.bgElevated2.tint(Theme.fg.alpha(0.12)) : Theme.bgElevated
            border.width: 1
            // Dark: a state border too (≥ 3:1 against the track, WCAG 1.4.11).
            border.color: Theme.dark ? Theme.borderControl : Theme.border
            antialiasing: true
            Behavior on x { NumberAnimation { duration: Theme.duration; easing.type: Theme.easing } }
            Behavior on width { NumberAnimation { duration: Theme.duration; easing.type: Theme.easing } }

            BFocusRing {
                visible: control.visualFocus
                targetRadius: thumb.radius
            }
        }

        // The segments take the control's whole hit height (44 px on touch UIs: the insets and
        // the padding above and below the track belong to them), while the thumb keeps the
        // visual, padded rectangle.
        Row {
            id: row
            y: -control.topPadding
            height: control.height

            Repeater {
                id: repeater
                model: control.items
                delegate: Segment {}
                // (Made asynchronously — a view built ahead, hidden —, the count comes before the
                // segments: itemAt() is null then and says nothing when they come. The sums
                // below read `_made` to be computed again as each one is there.)
                onItemAdded: control._made += 1
                onItemRemoved: control._made -= 1
            }
        }
    }

    /// One segment (a delegate of the repeater).
    component Segment: T.AbstractButton {
        id: segment
        required property int index
        /// The segment's text and icon ("" for none).
        required text
        required property string iconName
        readonly property bool isCurrent: index === control.currentIndex

        height: row.height
        // Filling the width: every segment at least the shared width (_fillWidth), so
        // the short labels line up evenly and a long one ("Whole notebook") is not cut;
        // when they do not fit, each its own width minus an equal share of the excess.
        width: !control.fill || control.items.length === 0 ? implicitWidth
               : control._implicitSum <= 0 ? control.availableWidth / control.items.length
               : control._fillWidth >= 0 ? Math.max(implicitWidth, control._fillWidth)
               : Math.max(0, implicitWidth + (control.availableWidth - control._implicitSum) / control.items.length)
        // At least a touch target wide on touch UIs (icon-only and short labels).
        implicitWidth: Math.max(minWidth, (segmentIcon.width > 0 ? iconRoom : 0) + labelRoom)
        /// The icon and the space after it (0 without an icon), shown or not.
        readonly property real iconRoom: iconName === "" ? 0 : control.iconSize + (control.iconOnly ? 0 : segmentRow.spacing)
        /// The label and the padding around the segment's content.
        readonly property real labelRoom: (control.iconOnly ? 0 : segmentLabel.implicitWidth) + (control.iconOnly ? 16 : 24)
        readonly property real minWidth: Theme.touchUi ? Theme.touchTarget : 0
        readonly property real withIconWidth: Math.max(minWidth, iconRoom + labelRoom)
        focusPolicy: Qt.NoFocus
        hoverEnabled: !Theme.touchUi
        Accessible.role: Accessible.PageTab
        Accessible.name: text
        Accessible.checkable: true
        Accessible.checked: isCurrent
        onClicked: {
            control.forceActiveFocus(Qt.MouseFocusReason)
            control.select(segment.index)
        }

        contentItem: Item {
            Row {
                id: segmentRow
                x: Math.round(parent.width / 2) - Math.round(width / 2)
                y: Math.round(parent.height / 2) - Math.round(height / 2)
                spacing: 6
                BIcon {
                    id: segmentIcon
                    y: Math.round(parent.height / 2) - Math.round(height / 2)
                    name: control.iconsShown ? segment.iconName : ""
                    size: control.iconSize
                    color: segment.isCurrent ? Theme.fg : Theme.fgMuted
                }
                Text {
                    id: segmentLabel
                    y: Math.round(parent.height / 2) - Math.round(height / 2)
                    visible: !control.iconOnly
                    textFormat: Text.PlainText
                    text: segment.text
                    color: segment.isCurrent || segment.hovered ? Theme.fg : Theme.fgMuted
                    font.family: Theme.fontUi
                    font.pixelSize: control.size === "small" ? Theme.textSm : Theme.textControl
                    font.weight: segment.isCurrent ? Theme.weightSemiBold : Theme.weightMedium
                    elide: Text.ElideRight
                    width: Math.min(implicitWidth, Math.max(0, segment.width - 12 - (segmentIcon.width > 0 ? segmentIcon.width + 6 : 0)))
                }
            }
        }
        Loader {
            active: control.iconOnly && segment.hovered && !Theme.touchUi
            sourceComponent: BToolTip {
                parent: segment
                visible: true
                text: segment.text
            }
        }
    }

    opacity: enabled ? 1 : Theme.disabledOpacity
}
