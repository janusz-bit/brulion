pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Brulion

// ChatActivity — what an AI agent's turn does, under its answer as it is written (docs/UI.md "AI
// agents (ACP)"; ChatView): its plan, a step a line with its state, and its tool calls — a summary
// line in words ("Read 3 files · ran 2 commands", WorkspaceChats.toolSummary) that opens and closes
// their list: the newest few (a tap on "N earlier" shows them all), each its title with an icon of
// its state, and a command's output (a terminal) or a result under it: its last lines, plain
// monospace text (it quotes files and programs). Closed, the calls that run and those that failed
// stay. "Tool calls in chat" (AppSettings.chatToolCalls, `shown`): "folded" — the default: the
// summary line alone, the calls, their output and the plan behind it —, "all" — the list open —,
// "hideFinished" — closed —, "hideAll" — no summary, only failed calls. The turn's ChatTurn.tools /
// ChatTurn.plan. While the turn runs (`working`, above the answer as it is written — docs/UI.md "A
// thread in Agenci"): a header "Working for 12 s" (and what it does, when that is no call's title),
// the plan as a checklist that changes as it goes ("Plan: 1 of 3 done", the step being done in
// bold), the calls that ended folded into the summary line, the running call open under it (its
// title, its files, the last lines of its output) — in every setting but "Hide all". Once the turn
// answered (`finished`, its work log above the answer — WorkspaceChats.workLog): one quiet line
// "Worked for 25 s · Ran 2 commands", no card, that opens the plan and the calls as they ended.
Rectangle {
    id: card

    property list<var> tools
    property list<var> plan
    /// A turn that ended (its work log under its answer, WorkspaceChats.workLog): folded to one line
    /// "Worked for 25 s · Ran 2 commands" (as T3 Code's) that opens its plan and calls; `seconds` how
    /// long it took (-1 not known).
    property bool finished: false
    property int seconds: -1
    /// The turn runs: the header "Working for `seconds`" (ChatView counts them, ChatTurn.elapsedSeconds),
    /// `status` after it (ChatTurn.status, left out when it is a call's title: the call shows it),
    /// a spinner while `animate` (ChatView: not while the answer's words come).
    property bool working: false
    property string status
    property bool animate: true
    /// The answer is being written (ChatView's live text): said in the header when the turn says
    /// nothing else — UX benchmark round 5: "three green checks under 'Working'" told nothing of now.
    property bool writing: false
    /// The turn waits for the user's answer (an approval card): the step being done is marked
    /// waiting — a neutral hourglass and "waiting for you", not the coral ring that read as failed
    /// (UX benchmark round 4).
    property bool waiting: false
    /// A thread's folder (docs/CODE-FILES.md): the files a call works on are listed under it, a tap
    /// opens one (fileActivated: its path relative to the folder).
    property string filesFolder
    signal fileActivated(string path)
    /// AppSettings.chatToolCalls: "folded" | "all" | "hideFinished" | "hideAll".
    property string shown: AppSettings.chatToolCalls
    /// "Folded": one small line until it is opened — no call, output or plan under it (a failure
    /// is counted in the line).
    readonly property bool folded: card.shown === "folded"
    /// The list of calls is open (else only the running and the failed ones); a tap on the summary.
    property bool listOpen: card.shown === "all" && !card.finished
    /// Every call is shown (else the newest `maxShown`).
    property bool expanded: false
    readonly property int maxShown: 4
    readonly property int hiddenCount: Math.max(0, card.tools.length - card.maxShown)
    readonly property int failedCount: card.countFailed()
    /// While it runs, the calls that ended (the summary counts them; the running one is open).
    readonly property list<var> endedTools: card.working ? Workspace.chats.endedTools(card.tools) : card.tools
    /// The calls in words ("" none); a finished turn's with how long it worked.
    readonly property string calls: card.endedTools.length > 0 ? Workspace.chats.toolSummary(card.endedTools) : ""
    readonly property string summary: card.calls === "" && card.seconds < 0 && card.plan.length > 0 ? card.planText()
                                      : !card.finished ? card.calls
                                      : card.seconds >= 0 ? (card.calls !== "" ? qsTr("Worked for %1 · %2").arg(card.durationText(card.seconds)).arg(card.calls)
                                                                               : qsTr("Worked for %1").arg(card.durationText(card.seconds)))
                                      : card.calls
    readonly property bool summaryShown: (card.endedTools.length > 0 || (card.finished && card.plan.length > 0)
                                          || (!card.working && card.folded && card.plan.length > 0)) && card.shown !== "hideAll"
    /// The plan shows: while the turn runs (as it goes, in every setting), once it ended only with
    /// its list open.
    readonly property bool planShown: card.plan.length > 0 && ((!card.finished && (card.working || !card.folded)) || card.listOpen)
    /// The header of a running turn, and what it does ("" nothing to add to the calls).
    readonly property string statusShown: card.working && card.status !== "" && !card.isCallTitle(card.status) ? card.status
                                          : card.working && card.writing ? qsTr("Writing the answer…") : ""
    /// A turn that ended, closed: one quiet line, no card.
    readonly property bool flat: card.finished && !card.listOpen

    /// `text` is the title of one of the calls.
    function isCallTitle(text: string): bool {
        for (let i = 0; i < card.tools.length; ++i) {
            if (AppController.routeText(card.tools[i], "title") === text)
                return true
        }
        return false
    }
    /// "Plan: 2 of 5 done" — the plan's header, the summary of a turn with a plan and no calls yet.
    function planText(): string {
        let done = 0
        for (let i = 0; i < card.plan.length; ++i) {
            if (AppController.routeText(card.plan[i], "status") === "completed")
                ++done
        }
        return qsTr("Plan: %1 of %2 done").arg(done).arg(card.plan.length)
    }

    visible: card.working || card.planShown || card.summaryShown || (card.failedCount > 0 && !card.folded)

    /// "25 s", "4 min 5 s", "1 h 2 min".
    function durationText(total: int): string {
        if (total < 60)
            return qsTr("%1 s", "a duration in seconds").arg(total)
        if (total < 3600)
            return total % 60 === 0 ? qsTr("%1 min", "a duration in minutes").arg(Math.floor(total / 60))
                                    : qsTr("%1 min %2 s", "a duration").arg(Math.floor(total / 60)).arg(total % 60)
        return qsTr("%1 h %2 min", "a duration").arg(Math.floor(total / 3600)).arg(Math.floor((total % 3600) / 60))
    }
    // A new turn: as the setting says again.
    onToolsChanged: if (card.tools.length === 0) {
        card.listOpen = card.shown === "all" && !card.finished
        card.expanded = false
    }
    onShownChanged: card.listOpen = card.shown === "all" && !card.finished
    readonly property list<var> noSteps: []
    implicitHeight: column.implicitHeight + (card.flat ? 0 : 2 * Theme.space2)
    radius: Theme.radiusLg
    color: card.flat ? "transparent" : Theme.bgSunken

    readonly property list<string> noFiles: []
    function stateIcon(status: string): string {
        return status === "completed" ? "check" : status === "failed" ? "circle-x" : status === "in_progress" ? "terminal" : "circle"
    }
    function countFailed(): int {
        let n = 0
        for (let i = 0; i < card.tools.length; ++i) {
            if (AppController.routeText(card.tools[i], "status") === "failed")
                ++n
        }
        return n
    }
    /// The call `index` (its `status`) is shown.
    function callShown(status: string, index: int): bool {
        const running = !card.finished && (status === "in_progress" || status === "pending")
        if (card.folded && !card.listOpen)
            return running && card.shown !== "hideAll"
        if (status === "failed")
            return true
        if (card.shown === "hideAll")
            return false
        if (!card.listOpen)
            return running
        return card.expanded || index >= card.tools.length - card.maxShown
    }
    /// `text` (ChatTurn.status) is the title of one of the calls: with "Hide all", ChatView says
    /// only that the agent works.
    function hidesStatus(text: string): bool {
        if (card.shown !== "hideAll" || text === "")
            return false
        for (let i = 0; i < card.tools.length; ++i) {
            if (AppController.routeText(card.tools[i], "title") === text)
                return true
        }
        return false
    }

    ColumnLayout {
        id: column
        x: card.flat ? 0 : Theme.space3
        y: card.flat ? 0 : Theme.space2
        width: parent.width - 2 * column.x
        spacing: Theme.space1

        // A running turn: how long it has worked, what it does.
        RowLayout {
            objectName: "chatWorkingHeader"
            Layout.fillWidth: true
            Layout.bottomMargin: card.planShown || card.summaryShown ? 2 : 0
            visible: card.working
            spacing: Theme.space2
            Accessible.role: Accessible.StaticText
            Accessible.name: workingText.text + (card.statusShown !== "" ? ": " + card.statusShown : "")
            Item {
                implicitWidth: 14
                implicitHeight: 14
                BSpinner {
                    anchors.centerIn: parent
                    visible: card.animate
                    running: card.working && card.animate && card.visible
                    size: 14
                    calm: true
                }
                Rectangle {
                    anchors.centerIn: parent
                    visible: !card.animate
                    width: 6
                    height: 6
                    radius: 3
                    color: Theme.accent
                }
            }
            BText {
                id: workingText
                objectName: "chatWorkingText"
                text: qsTr("Working for %1").arg(card.durationText(Math.max(0, card.seconds)))
                textFormat: Text.PlainText
                // (A step over Label size — the meta beside reading text, as the margin's; UX
                // benchmark round 5: "small grey metadata (… the 'Worked for…' summary)".)
                font.pixelSize: Theme.textMargin
                font.weight: Font.DemiBold
                color: Theme.fg
            }
            BText {
                objectName: "chatWorkingStatus"
                Layout.fillWidth: true
                visible: card.statusShown !== ""
                text: card.statusShown
                textFormat: Text.PlainText
                variant: "muted"
                font.pixelSize: Theme.textMargin
                elide: Text.ElideRight
            }
            Item {
                Layout.fillWidth: true
                visible: card.statusShown === ""
            }
        }

        // The plan: how far it is, then its steps.
        BText {
            objectName: "chatPlanHeader"
            Layout.fillWidth: true
            visible: card.planShown
            text: card.planText()
            textFormat: Text.PlainText
            variant: "muted"
            font.pixelSize: Theme.textMargin
            font.weight: Font.DemiBold
        }
        Repeater {
            model: card.planShown ? card.plan : card.noSteps
            delegate: RowLayout {
                id: step
                required property var modelData
                readonly property string status: AppController.routeText(step.modelData, "status")
                objectName: "chatPlanEntry"
                Layout.fillWidth: true
                spacing: Theme.space2
                Accessible.role: Accessible.CheckBox
                Accessible.name: AppController.routeText(step.modelData, "content")
                Accessible.checked: step.status === "completed"
                readonly property bool waitsForYou: step.status === "in_progress" && card.waiting && card.working
                BIcon {
                    objectName: "chatPlanMark"
                    Layout.alignment: Qt.AlignTop
                    Layout.topMargin: 2
                    name: step.waitsForYou ? "hourglass"
                          : step.status === "completed" ? "circle-check" : step.status === "in_progress" ? "circle"
                          : step.status === "failed" ? "circle-x" : "circle"
                    size: Theme.iconSize
                    color: step.waitsForYou ? Theme.fgMuted
                           : step.status === "completed" ? Theme.success : step.status === "failed" ? Theme.danger
                           : step.status === "in_progress" ? Theme.accent : Theme.fgFaint
                }
                // (The steps at reading size in ink — UX benchmark round 4: "plan rows small grey
                // text"; done ones keep their green tick, a step not begun its faint ring.)
                BText {
                    id: planText
                    objectName: "chatPlanText"
                    Layout.fillWidth: true
                    Layout.maximumWidth: planText.implicitWidth + 1
                    text: AppController.routeText(step.modelData, "content")
                    textFormat: Text.PlainText
                    variant: "body"
                    color: Theme.fg
                    font.pixelSize: Theme.textBase
                    font.weight: step.status === "in_progress" ? Font.DemiBold : Font.Normal
                    font.strikeout: step.status === "completed" && card.finished
                    wrapMode: Text.Wrap
                }
                Item {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 1
                }
                // (The step behind an approval: a status chip at the row's end, the thread row's
                // "Needs approval" kind — UX round 5: the waiting step and the card that answers it
                // read as one state; the agent's violet tint, ink at Label size.)
                Rectangle {
                    objectName: "chatPlanWaiting"
                    Layout.alignment: Qt.AlignTop
                    visible: step.waitsForYou
                    implicitWidth: waitingText.implicitWidth + 2 * Theme.space2
                    implicitHeight: waitingText.implicitHeight + 4
                    radius: height / 2
                    color: Theme.agentBg
                    BText {
                        id: waitingText
                        objectName: "chatPlanWaitingText"
                        anchors.centerIn: parent
                        text: qsTr("Waiting for you")
                        font.pixelSize: Theme.textSm
                        font.weight: Theme.weightMedium
                        color: Theme.fg
                    }
                }
            }
        }

        // The calls in words; a tap opens or closes their list.
        Item {
            id: summaryRow
            objectName: "chatToolsSummary"
            Layout.fillWidth: true
            visible: card.summaryShown
            implicitHeight: summaryLine.implicitHeight
            Accessible.role: Accessible.Button
            Accessible.name: card.summary
            Accessible.description: card.listOpen ? qsTr("Hide the steps") : qsTr("Show the steps")
            RowLayout {
                id: summaryLine
                width: parent.width
                spacing: Theme.space2
                BIcon {
                    name: card.listOpen ? "chevron-down" : "chevron-right"
                    size: 14
                    color: Theme.fgMuted
                }
                BText {
                    objectName: "chatToolsSummaryText"
                    Layout.fillWidth: true
                    text: card.summary
                    textFormat: Text.PlainText
                    variant: "muted"
                    font.pixelSize: Theme.textMargin
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
            }
            TapHandler {
                onTapped: card.listOpen = !card.listOpen
            }
            HoverHandler {
                enabled: !Theme.touchUi
                cursorShape: Qt.PointingHandCursor
            }
        }

        BText {
            objectName: "chatToolsEarlier"
            visible: card.listOpen && card.shown !== "hideAll" && card.hiddenCount > 0 && !card.expanded
            text: qsTr("%n earlier step(s)", "", card.hiddenCount)
            variant: "faint"
            font.pixelSize: Theme.textSm
            TapHandler {
                onTapped: card.expanded = true
            }
        }

        // The tool calls, the newest last.
        Repeater {
            model: card.tools
            delegate: ColumnLayout {
                id: call
                required property var modelData
                required property int index
                readonly property string status: AppController.routeText(call.modelData, "status")
                readonly property string output: AppController.routeText(call.modelData, "output")
                readonly property bool hasDiff: AppController.routeText(call.modelData, "diffPath") !== ""
                /// The files it works on inside the thread's folder, relative to it.
                readonly property list<string> files: card.filesFolder !== ""
                                                      ? CodeFiles.relativePaths(card.filesFolder, AppController.routeStrings(call.modelData, "paths"))
                                                      : card.noFiles
                /// Its change is shown (a tap on "Show the change").
                property bool diffOpen: false
                objectName: "chatToolCall"
                Layout.fillWidth: true
                visible: card.callShown(call.status, call.index)
                spacing: 2
                RowLayout {
                    Layout.fillWidth: true
                    spacing: Theme.space2
                    BIcon {
                        name: card.stateIcon(call.status)
                        size: 14
                        color: call.status === "completed" ? Theme.success : call.status === "failed" ? Theme.danger : Theme.fgMuted
                    }
                    BText {
                        Layout.fillWidth: true
                        text: AppController.routeText(call.modelData, "title")
                        textFormat: Text.PlainText
                        font.family: Theme.fontMono
                        font.pixelSize: Theme.textSm
                        elide: Text.ElideRight
                        maximumLineCount: 2
                        wrapMode: Text.Wrap
                    }
                }
                // (A thread's files the call works on: a tap opens one in the file viewer.)
                Flow {
                    Layout.fillWidth: true
                    Layout.leftMargin: 14 + Theme.space2
                    visible: card.filesFolder !== "" && call.files.length > 0
                    spacing: Theme.space2
                    Repeater {
                        model: card.filesFolder !== "" ? call.files : card.noFiles
                        delegate: BText {
                            id: callFile
                            required property string modelData
                            objectName: "chatToolFile"
                            text: callFile.modelData
                            textFormat: Text.PlainText
                            color: Theme.link
                            font.family: Theme.fontMono
                            font.pixelSize: Theme.textXs
                            Accessible.role: Accessible.Link
                            TapHandler {
                                onTapped: card.fileActivated(callFile.modelData)
                            }
                            HoverHandler {
                                cursorShape: Qt.PointingHandCursor
                            }
                        }
                    }
                }
                BText {
                    objectName: "chatToolDiffToggle"
                    Layout.leftMargin: 14 + Theme.space2
                    visible: call.hasDiff
                    text: call.diffOpen ? qsTr("Hide the change") : qsTr("Show the change")
                    color: Theme.accentText
                    font.pixelSize: Theme.textSm
                    TapHandler {
                        onTapped: call.diffOpen = !call.diffOpen
                    }
                }
                BDiffView {
                    id: toolDiff
                    objectName: "chatToolDiff"
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.min(220, toolDiff.rows.length * 24 + 8)
                    visible: call.hasDiff && call.diffOpen
                    mode: "unified"
                    showToolbar: false
                    oldText: call.diffOpen ? AppController.routeText(call.modelData, "diffOld") : ""
                    newText: call.diffOpen ? AppController.routeText(call.modelData, "diffNew") : ""
                    oldLabel: AppController.routeText(call.modelData, "diffPath")
                    newLabel: AppController.routeText(call.modelData, "diffPath")
                }
                BText {
                    objectName: "chatToolOutput"
                    Layout.fillWidth: true
                    Layout.leftMargin: 14 + Theme.space2
                    // The last lines only: the chat is no terminal.
                    visible: call.output !== "" && (call.status === "in_progress" || call.status === "pending"
                                                    || call.index === card.tools.length - 1)
                    text: call.output
                    textFormat: Text.PlainText
                    variant: "muted"
                    font.family: Theme.fontMono
                    font.pixelSize: Theme.textSm
                    wrapMode: Text.WrapAnywhere
                    maximumLineCount: 6
                    elide: Text.ElideLeft
                }
            }
        }
    }
}
