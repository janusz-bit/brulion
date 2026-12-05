pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Templates as T
import Brulion

// SuggestionPopup — the editor's autocomplete list (pages after `[[`, blocks after `((`, tags
// after `#`, slash commands after `/`, natural-language dates after ⏰/📅/@), placed under the
// caret (above it only when the window has no room below: at a journal day's end it stays under the
// caret, over the next day's divider and heading, and never hides the lines above). It never takes the keyboard: the inline editor keeps
// typing and BlockEditor forwards Up/Down/Enter/Tab/Esc (move, move, accept, accept, close).
// Mouse/touch: a click on an item accepts it. The highlighted row starts at the model's
// defaultIndex: after `[[` the best existing page leads the list, highlighted, so Enter links it;
// the "Create page" row ends the list (Up from the first row wraps to it).
T.Popup {
    id: popup

    /// The editor as an Item, for the editor itself to pass (a file cannot give its own root to a
    /// property of its own type in compiled code); `editor` follows it unless set directly.
    property Item editorItem
    final property BlockEditor editor: editorItem as BlockEditor
    property SuggestionModel model
    /// SuggestionModel.detect()'s trigger ({ mode, token, … }).
    property var trigger: ({})
    property int row: -1
    final property InlineEditor target: null
    /// Instead of an InlineEditor: an item and the caret's box in it — the page drawn by Atrament
    /// (EditorAtramentPage), whose field is no TextEdit.
    property Item caretItem: null
    property rect caretBox
    property int currentIndex: 0
    signal activated(int index)

    /// The trigger's keys (typed).
    MapHolder {
        id: triggerInfo
        map: popup.trigger
        function mode(): string { return triggerInfo.map.mode }
        function token(): string { return triggerInfo.map.token ? triggerInfo.map.token : "" }
    }
    readonly property string mode: triggerInfo.mode()
    readonly property bool slash: mode === "slash"
    readonly property real headerHeight: headerText.visible ? headerText.height : 0
    readonly property real rowHeight: Theme.touchUi ? 48 : (slash ? 36 : 40) // two lines (title + folder) need 40

    parent: editor
    focus: false
    closePolicy: T.Popup.CloseOnEscape | T.Popup.CloseOnPressOutsideParent
    padding: Theme.space1
    implicitWidth: Math.min(editor.width - 2 * Theme.space2, slash ? 300 : 360)
    implicitHeight: Math.min(list.contentHeight, rowHeight * (Theme.touchUi ? 5 : 8)) + topPadding + bottomPadding + headerHeight

    function show(): void {
        if (!target && !caretItem)
            return
        place()
        if (!visible)
            currentIndex = model.defaultIndex
        currentIndex = Math.min(currentIndex, Math.max(0, model.count - 1))
        open()
    }
    /// Under the caret, above it when there is no room below; always inside the editor's visible
    /// part (above the touch toolbar docked on the keyboard: editor.visibleBottom()). Called again
    /// while open: the list scrolls under the caret (the toolbar appearing, the caret kept
    /// visible, the keyboard sliding in) and the list of items grows.
    function place(): void {
        if ((!target && !caretItem) || !editor)
            return
        if (target)
            editor.mapPoint(target, editor, target.caretRect.x, target.caretRect.y)
        else
            editor.mapPoint(caretItem, editor, caretBox.x, caretBox.y)
        const caretX = editor.mapped.x
        const caretY = editor.mapped.y
        // (Fresh numbers, not the shadowable results themselves: passed on to placeY() below —
        // docs/UI.md "Compiled QML", side effects.)
        const h = implicitHeight + 0
        const bottomLimit = editor.visibleBottom() + 0
        const below = caretY + (target ? target.caretRect.height : caretBox.height) + 4
        const above = caretY - h - 4
        x = Math.max(Theme.space2, Math.min(caretX - Theme.space3, editor.width - width - Theme.space2))
        const placed = placeY(below, above, h, bottomLimit)
        y = placed
    }
    /// The list's top in the editor: under the caret (`below`) when it fits in the visible part
    /// (`bottomLimit`: the window's, or the dock host's, bottom — not the editor's own end, so at a
    /// journal day's last block it goes over the next day's divider and heading), else above the
    /// caret (`above`) when that fits under the editor's top, else under it — and always inside the
    /// visible part. (UX benchmark round 7, `link-backlinks`: flipped at a day's end "the suggestion
    /// popup opens above the line and covers the text of the items above it" — the lines being
    /// read; round 6 had named only the divider it covered under the caret.)
    function placeY(below: real, above: real, h: real, bottomLimit: real): real {
        const y0 = below + h <= bottomLimit - Theme.space1 ? below
                 : above >= Theme.space1 ? above : below
        return Math.max(Theme.space1, Math.min(y0, bottomLimit - h - Theme.space1))
    }
    onImplicitHeightChanged: if (visible) place()

    Connections {
        target: popup.visible ? popup.editor.listView : null
        function onContentYChanged() { popup.place() }
        function onHeightChanged() { popup.place() }
    }
    Connections {
        target: popup.visible ? popup.target : null
        function onCursorRectangleChanged() { popup.place() }
    }
    Connections {
        target: popup.visible ? popup.editor : null
        function onToolbarVisibleChanged() { popup.place() }
        function onHeightChanged() { popup.place() }
    }
    // The dock host (the page's editor; the journal stream's frame) shrinks and grows with the
    // keyboard, and the journal list moves the day under it.
    Connections {
        target: popup.visible ? popup.editor.dockHost : null
        function onHeightChanged() { popup.place() }
    }
    Connections {
        target: popup.visible && popup.editor.scroller ? popup.editor.scroller : null
        ignoreUnknownSignals: true
        function onContentYChanged() { popup.place() }
    }
    function move(delta: int): void {
        if (model.count === 0)
            return
        currentIndex = (currentIndex + delta + model.count) % model.count
        list.positionViewAtIndex(currentIndex, ListView.Contain)
    }

    Connections {
        target: popup.model
        function onModelReset() { popup.currentIndex = popup.model.defaultIndex }
    }

    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Theme.durationFast } }
    exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Theme.durationInstant } }

    background: Item {
        BShadow { target: bg; level: 2 }
        Rectangle {
            id: bg
            anchors.fill: parent
            radius: Theme.radiusLg
            color: Theme.bgElevated2
            border.width: 1
            border.color: Theme.border
        }
    }

    contentItem: Column {
        Text {
            id: headerText
            visible: popup.mode === "date" && popup.model.count > 0
            width: parent.width
            leftPadding: Theme.space3
            topPadding: Theme.space1
            bottomPadding: Theme.space1
            textFormat: Text.PlainText
            text: Js.indexOf(triggerInfo.token(), "⏰") === 0 ? qsTr("Reminder at") : qsTr("Date")
            font.family: Theme.fontUi
            font.pixelSize: Theme.textXs
            font.weight: Theme.weightMedium
            color: Theme.fgFaint
        }
        ListView {
            id: list
            objectName: "suggestionList"
            width: parent.width
            height: popup.availableHeight - popup.headerHeight
            clip: true
            // No rows built ahead of the viewport: a ListView makes those asynchronously, and a
            // keystroke that resets the model while one is still being made (a slow phone) has
            // Qt cancel it by its old row ("DelegateModel::cancel: index out range 6 5"); removing
            // rows instead leaves the view waiting for it. At most `limit` (12) light rows.
            cacheBuffer: 0
            model: popup.model
            currentIndex: popup.currentIndex
            boundsBehavior: Flickable.StopAtBounds
            Accessible.role: Accessible.List
            Accessible.name: qsTr("Suggestions")

            delegate: Rectangle {
                id: item
                required property int index
                required property string title
                required property string subtitle
                required property string icon
                required property string hint
                required property string kind
                readonly property bool current: index === popup.currentIndex
                // Slash commands: the syntax line ("⏰ date time") under the name of the row in
                // focus (always on touch screens); the short syntax at the right otherwise.
                readonly property bool showSubtitle: subtitle !== "" && (!popup.slash || Theme.touchUi || current)
                width: list.width
                height: popup.rowHeight
                radius: Theme.radius
                color: current ? Theme.bgSelected : itemHover.hovered ? Theme.bgHover : "transparent"
                Accessible.role: Accessible.ListItem
                Accessible.name: title
                Accessible.description: subtitle
                Accessible.selected: current

                Row {
                    anchors.fill: parent
                    anchors.leftMargin: Theme.space2
                    anchors.rightMargin: Theme.space3
                    spacing: Theme.space2

                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        width: popup.slash ? 26 : 20
                        height: width
                        radius: Theme.radiusSm
                        color: popup.slash ? Theme.bgSunken : "transparent"
                        border.width: popup.slash ? 1 : 0
                        border.color: Theme.borderSubtle
                        BIcon {
                            anchors.centerIn: parent
                            name: item.icon
                            size: Theme.iconSizeSm
                            color: item.kind === "create" ? Theme.link : item.kind === "tag" ? Theme.tagFg : Theme.fgMuted
                        }
                    }
                    Column {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width - x - (hintText.visible ? hintText.width + Theme.space2 : 0)
                        Text {
                            width: parent.width
                            text: item.kind === "create" ? qsTr("Create page “%1”").arg(item.title) : item.title
                            textFormat: Text.PlainText
                            font.family: item.kind === "date" || item.kind === "reminder" ? Theme.fontMono : Theme.fontUi
                            font.pixelSize: Theme.textBase
                            font.weight: item.current ? Theme.weightMedium : Theme.weightNormal
                            color: item.kind === "create" ? Theme.link : Theme.fg
                            elide: Text.ElideRight
                        }
                        Text {
                            width: parent.width
                            visible: item.showSubtitle
                            text: item.subtitle
                            textFormat: Text.PlainText
                            font.family: Theme.fontUi
                            // Label size in ink muted (UX benchmark round 5: the create row's "New
                            // page" at 11 px in ink faint was "very small and low contrast").
                            font.pixelSize: Theme.textSm
                            color: Theme.fgMuted
                            elide: Text.ElideRight
                        }
                    }
                }
                Text {
                    id: hintText
                    visible: item.hint !== "" && popup.slash && !item.showSubtitle
                    anchors.right: parent.right
                    anchors.rightMargin: Theme.space3
                    anchors.verticalCenter: parent.verticalCenter
                    text: item.hint
                    textFormat: Text.PlainText
                    font.family: Theme.fontMono
                    font.pixelSize: Theme.textSm
                    color: Theme.fgMuted
                }
                HoverHandler { id: itemHover; enabled: !Theme.touchUi }
                TapHandler { onTapped: popup.activated(item.index) }
            }
        }
    }
}
