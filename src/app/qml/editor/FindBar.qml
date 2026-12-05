pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Brulion

// FindBar — find and replace in the open note (docs/UI.md "Find and replace"): at the top of a page
// or of the journal stream (`stream`: StreamFind over its days — the count, next / previous and
// Replace all span them, "3 of 12 · 4 days"; the current match is `find`'s, in the day written in).
// The query field, "3 of 12", previous and
// next (Enter, Shift+Enter, F3), what a match must fit (letter case, Polish letters, whole word) and a
// row for replacing that opens with Ctrl+H or the arrow. Esc closes it (closeRequested(): the owner
// gives the keyboard back). The logic is NoteFind's; its buttons never take the keyboard from the
// field (Enter goes on to the next match; on a phone the keyboard stays up).
Rectangle {
    id: bar
    objectName: "findBar"

    required property NoteFind find
    required property BlockEditor editor
    /// The journal stream's search over its days (null: one note).
    property StreamFind stream: null
    /// What is searched when it is not plain.
    property string scopeLabel: ""
    /// The field's placeholder when not the default one.
    property string placeholder: ""
    property bool replaceOpen: false
    /// Reading mode (BlockEditor.readOnly): finding only — no replace row (Ctrl+H opens the bar
    /// without it).
    readonly property bool readOnly: editor !== null && editor.readOnly
    /// The replace row is shown.
    readonly property bool replacing: replaceOpen && !readOnly
    /// The match NoteFind asked to show last.
    property var target

    readonly property int matchCount: stream ? stream.count : find.count
    readonly property int currentMatch: stream ? stream.current : find.current
    function goNext(): void {
        if (bar.stream)
            bar.stream.next()
        else
            bar.find.next()
    }
    function goPrevious(): void {
        if (bar.stream)
            bar.stream.previous()
        else
            bar.find.previous()
    }
    function replaceOne(text: string): void {
        if (bar.stream)
            bar.stream.replaceCurrent(text)
        else
            bar.find.replaceCurrent(text)
    }

    signal closeRequested()

    function focusField(): void {
        field.forceActiveFocus()
        field.selectAll()
    }
    function focusReplacement(): void {
        replacement.forceActiveFocus()
        replacement.selectAll()
    }
    function openReplace(): void {
        bar.replaceOpen = true
        if (bar.readOnly)
            focusField() // (no replace row: the query field has the keys)
        else
            replacementLater.restart()
    }
    Later {
        id: replacementLater
        onTriggered: bar.focusReplacement()
    }
    function hasKeyboard(): bool {
        return field.activeFocus || replacement.activeFocus
    }
    function replaceAll(): void {
        if (bar.stream) {
            replaced.map = bar.stream.replaceAll(replacement.text)
            const count = replaced.number("count")
            const changed = replaced.changed().length
            const failed = replaced.failed().length
            if (count <= 0 && changed === 0 && failed === 0)
                return
            const token = replaced.number("token")
            const days = replaced.number("days")
            let message = qsTr("%n occurrence(s) replaced", "", count)
            if (days > 1)
                message += " " + qsTr("in %n day(s)", "", days)
            const skipped = changed + failed
            if (skipped > 0)
                message += ". " + qsTr("%n day(s) left as they were: they changed meanwhile or could not be written.", "", skipped)
            bar.editor.notice(message, skipped > 0 ? "warning" : "success",
                              token > 0 ? bar.editor.streamUndoAction(bar.stream, token) : null)
            return
        }
        const ctl = bar.find.controller
        if (!ctl)
            return
        const sourceMode = ctl.sourceMode
        const before = sourceMode ? "" : ctl.undoToken() + "" // (a typed copy: passed on after other calls)
        const count = bar.find.replaceAll(replacement.text) + 0 // (a typed copy: passed on after other calls)
        if (count > 0)
            bar.editor.notice(qsTr("%n occurrence(s) replaced", "", count), "success",
                              !sourceMode ? bar.editor.undoAction(before) : null)
    }
    /// StreamFind.replaceAll's result.
    MapHolder {
        id: replaced
        function number(key: string): int {
            switch (key) {
            case "count": return replaced.map.count === undefined ? 0 : replaced.map.count
            case "token": return replaced.map.token === undefined ? 0 : replaced.map.token
            case "days": return replaced.map.days === undefined ? 0 : replaced.map.days
            }
            return 0
        }
        function changed(): list<string> { return replaced.map.changed }
        function failed(): list<string> { return replaced.map.failed }
    }

    /// Keys of both fields: Esc, F3, Ctrl+H; Android's Back closes the bar first.
    function commonKey(event: KeyEvent): void {
        if (event.key === Qt.Key_Escape) {
            bar.closeRequested()
        } else if (event.key === Qt.Key_F3) {
            if (event.modifiers & Qt.ShiftModifier)
                bar.goPrevious()
            else
                bar.goNext()
        } else {
            return
        }
        event.accepted = true
    }

    function closeOnBack(event: KeyEvent): void {
        if (event.key === Qt.Key_Back) {
            bar.closeRequested()
            event.accepted = true
        }
    }

    implicitHeight: column.implicitHeight + Theme.space2 * 2
    color: Theme.bg
    z: 2

    Accessible.role: Accessible.ToolBar
    Accessible.name: qsTr("Find in note")

    Rectangle {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        height: 1
        color: Theme.borderSubtle
    }

    Connections {
        target: bar.find
        function onTargetRequested(target: var) {
            bar.target = target // (compiled code passes no `var` argument on after other calls)
            const keepKeyboard = bar.hasKeyboard()
            bar.editor.showFindTarget(bar.target, keepKeyboard)
        }
        function onSourceReplaceRequested(ranges: list<var>, text: string) { bar.editor.replaceInSource(ranges, text) }
    }

    // A find option: a labelled filter chip (BChip, outlined; filled in ink while on) with its
    // icon, its name and a tooltip — round 3 of the UX benchmark read "Aa", "ąa", "Word" as
    // unlabelled text toggles, round 5 the icon toggles that replaced them as "tiny unlabelled
    // glyphs" with no visible on state (DESIGN.md "Find bar").
    component OptionButton: BChip {
        id: option
        property string toolTip
        interactive: true
        // (A click leaves the keyboard in the field.)
        focusPolicy: Qt.NoFocus
        Accessible.checkable: true
        Accessible.description: option.toolTip
        BToolTip {
            parent: option
            text: option.toolTip
            below: true
            visible: option.hovered && !option.down && !Theme.touchUi
        }
    }

    ColumnLayout {
        id: column
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        anchors.leftMargin: Theme.space3
        anchors.rightMargin: Theme.space2
        spacing: Theme.space1

        RowLayout {
            Layout.fillWidth: true
            spacing: Theme.space1

            BIconButton {
                objectName: "findReplaceToggle"
                visible: !bar.readOnly
                size: "small"
                iconName: bar.replaceOpen ? "chevron-down" : "chevron-right"
                label: bar.replaceOpen ? qsTr("Hide replace") : qsTr("Replace")
                shortcut: ShortcutMap.sequences["page.replace"] || ""
                focusPolicy: Qt.NoFocus
                onClicked: {
                    if (bar.replaceOpen)
                        bar.replaceOpen = false
                    else
                        bar.openReplace()
                }
            }
            BSearchField {
                id: field
                objectName: "findField"
                Layout.fillWidth: true
                Layout.minimumWidth: 80
                size: "small"
                debounce: 0 // (NoteFind waits itself)
                // Esc closes the bar (below), never only clears its text.
                clearable: false
                placeholderText: bar.placeholder !== "" ? bar.placeholder
                               : bar.scopeLabel !== "" ? qsTr("Find in %1").arg(bar.scopeLabel) : qsTr("Find in note")
                text: bar.find.query
                onTextEdited: bar.find.query = text
                onAccepted: {
                    if (field.lastModifiers & Qt.ShiftModifier)
                        bar.goPrevious()
                    else
                        bar.goNext()
                }
                property int lastModifiers: 0
                Keys.priority: Keys.BeforeItem
                Keys.onPressed: (event) => {
                    field.lastModifiers = event.modifiers
                    bar.commonKey(event)
                }
                Keys.onReleased: (event) => bar.closeOnBack(event)
            }
            // The count in its own slot, apart from the field (DESIGN.md "Find bar"; UX benchmark
            // round 6: "the '1 of 4' counter squeezed against the field and small"): Body size,
            // tabular figures, a Layer-3 capsule a step away from the field, as wide as "88 of 88"
            // at least so it does not jump while stepping through the matches.
            Rectangle {
                objectName: "findStatusSlot"
                visible: findStatus.text !== ""
                Layout.alignment: Qt.AlignVCenter
                Layout.leftMargin: Theme.space2
                Layout.rightMargin: Theme.space1
                Layout.maximumWidth: bar.width * 0.3
                Layout.preferredWidth: Math.max(findStatus.implicitWidth, statusWidest.implicitWidth) + 2 * Theme.space3
                implicitHeight: findStatus.implicitHeight + 2 * Theme.space1
                radius: height / 2
                color: Theme.chipNeutralBg
                // (The widest usual count: the slot's least width.)
                Text {
                    id: statusWidest
                    visible: false
                    textFormat: Text.PlainText
                    text: qsTr("%1 of %2").arg(88).arg(88)
                    font: findStatus.font
                }
                Text {
                    id: findStatus
                    objectName: "findStatus"
                    anchors.fill: parent
                    leftPadding: Theme.space3
                    rightPadding: Theme.space3
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                    elide: Text.ElideRight
                    textFormat: Text.PlainText
                    font.family: Theme.fontUi
                    font.pixelSize: Theme.textBase
                    font.features: { "tnum": 1 }
                    color: bar.find.appliedQuery !== "" && bar.matchCount === 0 ? Theme.fgMuted : Theme.fg
                    Accessible.role: Accessible.StaticText
                    Accessible.name: text
                    text: {
                        if (bar.find.appliedQuery === "")
                            return ""
                        if (bar.matchCount === 0)
                            return qsTr("No results")
                        let counted = qsTr("%n result(s)", "", bar.matchCount)
                        if (bar.currentMatch >= 0)
                            //: Matches in the note: "3 of 12"
                            counted = qsTr("%1 of %2").arg(bar.currentMatch + 1).arg(bar.matchCount)
                        // The journal stream: in how many days.
                        return bar.stream && bar.stream.dayCount > 1
                                ? counted + " · " + qsTr("%n day(s)", "", bar.stream.dayCount) : counted
                    }
                }
            }
            BIconButton {
                objectName: "findPrevious"
                size: "small"
                iconName: "chevron-up"
                label: qsTr("Previous result")
                shortcut: "Shift+F3"
                enabled: bar.matchCount > 0
                focusPolicy: Qt.NoFocus
                onClicked: bar.goPrevious()
            }
            BIconButton {
                objectName: "findNext"
                size: "small"
                iconName: "chevron-down"
                label: qsTr("Next result")
                shortcut: "F3"
                enabled: bar.matchCount > 0
                focusPolicy: Qt.NoFocus
                onClicked: bar.goNext()
            }
            BIconButton {
                objectName: "findClose"
                size: "small"
                iconName: "x"
                label: qsTr("Close find")
                shortcut: "Esc"
                focusPolicy: Qt.NoFocus
                onClicked: bar.closeRequested()
            }
        }

        Flow {
            Layout.fillWidth: true
            spacing: Theme.space1

            OptionButton {
                objectName: "findMatchCase"
                iconName: "case-sensitive"
                text: qsTr("Match case")
                toolTip: qsTr("Match case: A finds only A, not a")
                selected: bar.find.matchCase
                onClicked: bar.find.matchCase = !bar.find.matchCase
            }
            OptionButton {
                objectName: "findMatchDiacritics"
                iconName: "diacritics"
                text: qsTr("Match diacritics")
                toolTip: qsTr("Match diacritics: ą finds only ą, not a")
                selected: bar.find.matchDiacritics
                onClicked: bar.find.matchDiacritics = !bar.find.matchDiacritics
            }
            OptionButton {
                objectName: "findWholeWord"
                iconName: "whole-word"
                text: qsTr("Whole word")
                toolTip: qsTr("Whole word: cat does not find catalog")
                selected: bar.find.wholeWord
                onClicked: bar.find.wholeWord = !bar.find.wholeWord
            }
            BButton {
                objectName: "findInNotebook"
                size: "small"
                variant: "ghost"
                text: qsTr("In the whole notebook…")
                focusPolicy: Qt.NoFocus
                visible: !AppController.inDocsVault
                onClicked: AppController.navigate({ view: "replace", query: bar.find.query, replacement: replacement.text })
            }
        }

        // What Replace all would also change: the bar says so before it does.
        BText {
            objectName: "findReplaceNote"
            visible: bar.replacing && text !== ""
            Layout.fillWidth: true
            variant: "muted"
            wrapMode: Text.Wrap
            text: {
                const links = bar.stream ? bar.stream.linkMatches : bar.find.linkMatches
                const properties = bar.stream ? bar.stream.frontmatterMatches : bar.find.frontmatterMatches
                const inLinks = links > 0 ? qsTr("%n match(es) inside links: they will point elsewhere.", "", links) : ""
                const inProperties = properties > 0 ? qsTr("%n match(es) in the page's properties.", "", properties) : ""
                return inLinks !== "" && inProperties !== "" ? inLinks + " " + inProperties : inLinks + inProperties
            }
        }
        // The journal stream searched only its latest days (StreamFind.dayLimit, its text limit).
        BText {
            objectName: "findLimitNote"
            visible: bar.stream !== null && bar.stream.limited && bar.find.appliedQuery !== ""
            Layout.fillWidth: true
            variant: "muted"
            wrapMode: Text.Wrap
            text: bar.stream ? qsTr("Searched the latest %n day(s). Older ones: In the whole notebook…", "", bar.stream.searchedDays) : ""
        }
        RowLayout {
            visible: bar.replacing
            Layout.fillWidth: true
            spacing: Theme.space1

            BTextField {
                id: replacement
                objectName: "findReplacement"
                Layout.fillWidth: true
                Layout.minimumWidth: 80
                size: "small"
                placeholderText: qsTr("Replace with")
                onAccepted: bar.replaceOne(text)
                Keys.priority: Keys.BeforeItem
                Keys.onPressed: (event) => bar.commonKey(event)
                Keys.onReleased: (event) => bar.closeOnBack(event)
            }
            BButton {
                objectName: "findReplaceOne"
                size: "small"
                text: qsTr("Replace")
                enabled: bar.matchCount > 0
                focusPolicy: Qt.NoFocus
                onClicked: bar.replaceOne(replacement.text)
            }
            BButton {
                objectName: "findReplaceAll"
                size: "small"
                text: qsTr("Replace all")
                enabled: bar.matchCount > 0
                focusPolicy: Qt.NoFocus
                onClicked: bar.replaceAll()
            }
        }
    }
}
