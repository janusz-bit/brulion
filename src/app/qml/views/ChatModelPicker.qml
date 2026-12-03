pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Brulion

// ChatModelPicker — who answers and with which model, as T3 Code's model picker (docs/UI.md "AI
// agents (ACP)" → "The model picker"; ChatView's composer in Agenci): the AI agents on the left
// (with more than one), the models of the one picked on the right with a search field — an agent
// that serves many providers' models (OpenCode: OpenCode Zen, OpenCode Go, Ollama Cloud, Google …)
// lists them under their providers' headings, folded but for the one holding the model chosen now
// (WorkspaceChats.agentModelRows, core acp/models.h); a search lists every match. A model of
// another agent chooses that agent too (`chosen`). Keys: typing searches, ↑/↓ move, Enter picks
// (on a heading: folds or opens it), Esc closes.
T.Popup {
    id: picker

    /// The conversation ("" a new one) and the agent answering it.
    property string path
    property string partner
    /// The AI agents that may answer ({id, label}).
    property list<var> partners
    /// The agent whose models are listed.
    property string browsed
    property string query
    /// The providers' headings clicked (folded ↔ open).
    property list<string> toggled

    /// A model was chosen: `agent` answers with `value` of its option `option` ("" none: the agent
    /// only — one that names no models yet).
    signal chosen(string agent, string option, string value)

    readonly property WorkspaceChats chats: Workspace.chats
    readonly property var model: picker.browsed !== "" ? picker.chats.agentModel(picker.path, picker.browsed, picker.chats.agentSerial) : picker.noMap
    readonly property string optionId: AppController.routeText(picker.model, "id")
    readonly property list<var> rows: picker.optionId !== ""
                                      ? picker.chats.agentModelRows(picker.path, picker.browsed, picker.query, picker.toggled, picker.chats.agentSerial)
                                      : picker.noRows
    readonly property var noMap: ({})
    readonly property list<var> noRows: []
    readonly property list<string> noStrings: []
    /// The rows have providers' headings (else one list: a model's provider is its second line).
    readonly property bool hasHeadings: {
        for (let i = 0; i < picker.rows.length; ++i) {
            if (AppController.routeFlag(picker.rows[i], "heading"))
                return true
        }
        return false
    }
    readonly property bool showAgents: picker.partners.length > 1

    function labelOf(id: string): string {
        for (let i = 0; i < picker.partners.length; ++i) {
            if (AppController.routeText(picker.partners[i], "id") === id)
                return AppController.routeText(picker.partners[i], "label")
        }
        return id
    }
    /// Opens it at `item` (above it when there is no room below: the composer's foot).
    function openAt(item: Item): void {
        picker.browsed = picker.partner
        picker.query = ""
        picker.toggled = picker.noStrings
        searchField.text = ""
        picker.parent = item
        // (Below the item where there is room, else above it.)
        const overlay = T.Overlay.overlay
        if (overlay !== null)
            picker._at = item.mapToItem(overlay, 0, item.height)
        const below = overlay !== null ? overlay.height - picker._at.y : 0
        picker.y = below > picker.implicitHeight + Theme.space2 ? item.height + Theme.space1
                                                                : -picker.implicitHeight - Theme.space1
        picker.x = 0
        picker.open()
        searchField.forceActiveFocus()
        picker.highlightCurrent()
    }
    /// The model chosen now highlighted (else the first row).
    function highlightCurrent(): void {
        for (let i = 0; i < picker.rows.length; ++i) {
            if (!AppController.routeFlag(picker.rows[i], "heading") && AppController.routeFlag(picker.rows[i], "current")) {
                list.currentIndex = i
                list.positionViewAtIndex(i, ListView.Center)
                return
            }
        }
        list.currentIndex = picker.rows.length > 0 ? 0 : -1
    }
    /// The first model highlighted (a search's best match: Enter picks it).
    function highlightFirstModel(): void {
        for (let i = 0; i < picker.rows.length; ++i) {
            if (!AppController.routeFlag(picker.rows[i], "heading")) {
                list.currentIndex = i
                list.positionViewAtIndex(i, ListView.Contain)
                return
            }
        }
        list.currentIndex = picker.rows.length > 0 ? 0 : -1
    }
    function browse(id: string): void {
        picker.browsed = id
        picker.toggled = picker.noStrings
        picker.highlightCurrent()
    }
    /// A heading folded or opened.
    function toggle(provider: string): void {
        picker._without = Js.withoutString(picker.toggled, provider)
        if (picker._without.length !== picker.toggled.length)
            picker.toggled = picker._without
        else
            picker.toggled = Js.appendedString(picker.toggled, provider)
    }
    function rowText(index: int, key: string): string {
        return AppController.routeText(picker.rows[index], key)
    }
    function rowFlag(index: int, key: string): bool {
        return AppController.routeFlag(picker.rows[index], key)
    }
    function activate(index: int): void {
        if (index < 0 || index >= picker.rows.length)
            return
        // (Everything read before the first call: docs/UI.md "Compiled QML", side effects.)
        // (Typed through this file's functions: values a later call cannot change.)
        const heading = picker.rowFlag(index, "heading")
        const provider = picker.rowText(index, "provider")
        const value = picker.rowText(index, "value")
        const agent = picker.browsed
        const option = picker.optionId
        if (heading) {
            picker.toggle(provider)
            return
        }
        picker.chosen(agent, option, value)
        picker.close()
    }
    /// (openAt()'s point and toggle()'s list: a method's QPointF / QStringList only through a typed
    /// property, docs/UI.md "Compiled QML".)
    property point _at
    property list<string> _without

    implicitWidth: Math.min(picker.showAgents ? 480 : 340, (T.Overlay.overlay !== null ? T.Overlay.overlay.width : 480) - 2 * Theme.space2)
    implicitHeight: 380
    padding: 0
    margins: Theme.space2
    focus: true
    modal: Theme.touchUi
    closePolicy: T.Popup.CloseOnEscape | T.Popup.CloseOnPressOutside

    background: Item {
        BShadow {
            target: pickerBg
            level: 2
        }
        Rectangle {
            id: pickerBg
            anchors.fill: parent
            radius: Theme.radiusLg
            color: Theme.dark ? Theme.bgElevated2 : Theme.bgElevated
            border.width: 1
            border.color: Theme.border
        }
    }

    contentItem: RowLayout {
        objectName: "chatModelPicker"
        spacing: 0

        // The agents (T3 Code's providers' column).
        ColumnLayout {
            objectName: "chatModelAgents"
            visible: picker.showAgents
            Layout.preferredWidth: 168
            Layout.fillHeight: true
            Layout.margins: Theme.space1
            spacing: 2
            Repeater {
                model: picker.partners
                delegate: T.AbstractButton {
                    id: agentRow
                    required property var modelData
                    readonly property string agentId: AppController.routeText(agentRow.modelData, "id")
                    readonly property bool browsedHere: agentRow.agentId === picker.browsed
                    objectName: "chatModelAgent"
                    Layout.fillWidth: true
                    implicitHeight: Theme.touchUi ? Theme.touchTarget : 32
                    hoverEnabled: true
                    focusPolicy: Qt.NoFocus
                    Accessible.role: Accessible.Button
                    Accessible.name: agentRow.text
                    text: AppController.routeText(agentRow.modelData, "label")
                    onClicked: picker.browse(agentRow.agentId)
                    background: Rectangle {
                        radius: Theme.radiusSm
                        color: agentRow.browsedHere ? Theme.bgSelected : agentRow.down ? Theme.bgPressed : agentRow.hovered ? Theme.bgHover : "transparent"
                    }
                    contentItem: RowLayout {
                        spacing: Theme.space2
                        BIcon {
                            Layout.leftMargin: Theme.space2
                            name: "sparkles"
                            size: Theme.iconSizeSm
                            color: agentRow.browsedHere ? Theme.fg : Theme.fgFaint
                        }
                        BText {
                            Layout.fillWidth: true
                            text: agentRow.text
                            elide: Text.ElideRight
                            color: agentRow.browsedHere ? Theme.fg : Theme.fgMuted
                            variant: agentRow.browsedHere ? "label" : "body"
                        }
                        // The one answering now.
                        Rectangle {
                            Layout.rightMargin: Theme.space2
                            visible: agentRow.agentId === picker.partner
                            implicitWidth: 6
                            implicitHeight: 6
                            radius: 3
                            color: Theme.accent
                        }
                    }
                }
            }
            Item {
                Layout.fillHeight: true
            }
        }
        Rectangle {
            visible: picker.showAgents
            Layout.fillHeight: true
            implicitWidth: 1
            color: Theme.borderSubtle
        }

        // The models of the agent picked.
        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0
            BSearchField {
                id: searchField
                objectName: "chatModelSearch"
                Layout.fillWidth: true
                Layout.margins: Theme.space2
                size: "small"
                debounce: 0
                placeholderText: qsTr("Search models…")
                accessibleName: qsTr("Search the models of %1").arg(picker.labelOf(picker.browsed))
                onSearch: (text) => {
                    picker.query = text
                    picker.highlightFirstModel()
                }
                onEscapePressed: picker.close()
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Down) {
                        list.currentIndex = Math.min(list.currentIndex + 1, picker.rows.length - 1)
                        event.accepted = true
                    } else if (event.key === Qt.Key_Up) {
                        list.currentIndex = Math.max(list.currentIndex - 1, 0)
                        event.accepted = true
                    } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                        picker.activate(list.currentIndex)
                        event.accepted = true
                    } else if (event.key === Qt.Key_Escape) {
                        picker.close()
                        event.accepted = true
                    }
                }
            }
            ListView {
                id: list
                objectName: "chatModelList"
                visible: picker.rows.length > 0
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.leftMargin: Theme.space1
                Layout.rightMargin: Theme.space1
                Layout.bottomMargin: Theme.space1
                clip: true
                model: picker.rows
                boundsBehavior: Flickable.StopAtBounds
                highlightMoveDuration: 0
                T.ScrollBar.vertical: BScrollBar {}
                delegate: T.ItemDelegate {
                    id: row
                    required property var modelData
                    required property int index
                    readonly property bool heading: AppController.routeFlag(row.modelData, "heading")
                    readonly property bool current: AppController.routeFlag(row.modelData, "current")
                    readonly property bool open: AppController.routeFlag(row.modelData, "open")
                    readonly property string about: AppController.routeText(row.modelData, "description")
                    readonly property string provider: AppController.routeText(row.modelData, "provider")
                    objectName: row.heading ? "chatModelHeading" : "chatModel"
                    width: ListView.view.width
                    implicitHeight: row.heading ? (Theme.touchUi ? Theme.touchTarget : 30)
                                                : Math.max(Theme.touchUi ? Theme.touchTarget : 30, rowColumn.implicitHeight + Theme.space2)
                    hoverEnabled: true
                    focusPolicy: Qt.NoFocus
                    text: AppController.routeText(row.modelData, "name")
                    Accessible.role: row.heading ? Accessible.Button : Accessible.ListItem
                    Accessible.name: row.heading ? qsTr("%1 (%n model(s))", "", AppController.routeInt(row.modelData, "count", 0)).arg(row.text)
                                                 : row.current ? qsTr("%1, chosen").arg(row.text) : row.text
                    Accessible.description: row.about
                    onClicked: picker.activate(row.index)
                    onHoveredChanged: if (row.hovered) list.currentIndex = row.index
                    background: Rectangle {
                        radius: Theme.radiusSm
                        color: row.ListView.isCurrentItem ? Theme.bgHover : "transparent"
                    }
                    contentItem: RowLayout {
                        spacing: Theme.space2
                        BIcon {
                            visible: row.heading
                            Layout.leftMargin: Theme.space1
                            name: row.open ? "chevron-down" : "chevron-right"
                            size: Theme.iconSizeSm
                            color: Theme.fgFaint
                        }
                        ColumnLayout {
                            id: rowColumn
                            Layout.fillWidth: true
                            // (A model under a heading: indented as the heading's name.)
                            Layout.leftMargin: row.heading ? 0 : picker.hasHeadings && row.provider !== "" ? Theme.space2 + Theme.iconSizeSm + Theme.space1 : Theme.space2
                            spacing: 0
                            BText {
                                Layout.fillWidth: true
                                text: row.text
                                elide: Text.ElideRight
                                variant: row.heading || row.current ? "label" : "body"
                                color: row.heading ? Theme.fgMuted : Theme.fg
                            }
                            // What it is for (the agent's words), else — one list of many
                            // providers' models — its provider.
                            BText {
                                id: aboutLine
                                readonly property string line: row.about !== "" ? row.about : !picker.hasHeadings ? row.provider : ""
                                Layout.fillWidth: true
                                visible: !row.heading && aboutLine.line !== ""
                                text: aboutLine.line
                                elide: Text.ElideRight
                                variant: "caption"
                                color: Theme.fgFaint
                            }
                        }
                        BText {
                            visible: row.heading
                            Layout.rightMargin: Theme.space2
                            text: "" + AppController.routeInt(row.modelData, "count", 0)
                            variant: "mono"
                            color: Theme.fgFaint
                        }
                        BIcon {
                            visible: !row.heading && row.current
                            Layout.rightMargin: Theme.space2
                            name: "check"
                            size: Theme.iconSizeSm
                            color: Theme.accentText
                        }
                    }
                }
            }
            // No models: none match, or the agent names none yet.
            ColumnLayout {
                objectName: "chatModelEmpty"
                visible: picker.rows.length === 0
                Layout.fillWidth: true
                Layout.margins: Theme.space3
                spacing: Theme.space2
                BText {
                    Layout.fillWidth: true
                    text: picker.optionId === ""
                          ? qsTr("%1 names its models when its first conversation starts (or Check it in Settings → AI agents).").arg(picker.labelOf(picker.browsed))
                          : qsTr("No model matches “%1”.").arg(picker.query)
                    variant: "caption"
                    color: Theme.fgMuted
                    wrapMode: Text.Wrap
                }
                BButton {
                    objectName: "chatModelUseAgent"
                    visible: picker.optionId === "" && picker.browsed !== picker.partner
                    size: "small"
                    variant: "secondary"
                    text: qsTr("Answer with %1").arg(picker.labelOf(picker.browsed))
                    onClicked: {
                        picker.chosen(picker.browsed, "", "")
                        picker.close()
                    }
                }
            }
            Item {
                visible: picker.rows.length === 0
                Layout.fillHeight: true
            }
        }
    }

    enter: Transition {
        ParallelAnimation {
            NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Theme.durationFast; easing.type: Theme.easing }
            NumberAnimation { property: "scale"; from: 0.96; to: 1; duration: Theme.durationFast; easing.type: Theme.easingEnter }
        }
    }
    exit: Transition {
        NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Theme.durationInstant }
    }
}
