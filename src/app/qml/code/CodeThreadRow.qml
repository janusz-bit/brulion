pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Brulion

// CodeThreadRow — a thread in CodeSidebar (docs/UI.md "Code mode"), a row of its project's
// ChatListModel: its state by priority as T3 Code shows it — a plan to approve, an approval asked
// for, working, failed, an unread answer — its title (semibold while unread or shown), a pin, the
// branch of a worktree of its own, when it last changed. A click opens it; a right click, a long
// press or "⋯" its menu: rename, regenerate its title (T3 Code's: the AI names it anew from its
// messages, when the AI is set up — WorkspaceChats.regenerateTitle), pin, mark unread, copy its path,
// branch or link, a new thread in this worktree (or in the project's folder), open in the editor,
// settle (T3 Code's "done for now": the Settled section), snooze until a time (presets, or one typed:
// snoozeRequested), wake, never settle by itself, archive, move to the trash (docs/CODE.md "Settling
// and snoozing"). A settled thread shows a check, a snoozed one the time it wakes.
Item {
    id: thread

    required property string path
    required property string title
    /// How long ago it changed, short ("5 min", "3 h": ChatListModel's ageLabel).
    required property string ageLabel
    required property bool running
    required property bool queued
    required property bool asking
    required property string failure
    required property bool unread
    required property bool archived
    required property bool pinned
    required property string branch
    required property string worktree
    /// When it was settled / until when it is snoozed ("" not).
    required property string settled
    required property string snoozedUntil
    /// Its project (the section's): its folder is the thread's without a worktree.
    property string projectId
    property string projectPath
    /// A conversation about the notebook (CodeSidebar's Notes): no folder, worktree or editor.
    property bool notes: false
    property string routePath
    readonly property bool current: thread.path === thread.routePath
    readonly property string folder: thread.worktree !== "" ? thread.worktree : thread.projectPath
    /// The question it asks is a plan to approve.
    readonly property bool plan: thread.asking && Workspace.chats.questionPlan(thread.path, Workspace.chats.questionSerial) !== ""
    /// Its state in a word, by priority: "plan", "approval", "working", "failed", "unread", "".
    readonly property string kind: thread.plan ? "plan" : thread.asking ? "approval"
                                    : thread.running || thread.queued ? "working"
                                    : thread.failure !== "" ? "failed" : thread.unread ? "unread" : ""
    /// A question waits for the user (an approval or a plan): the row's status chip.
    readonly property bool needsYou: thread.kind === "plan" || thread.kind === "approval"
    readonly property string stateText: thread.kind === "plan" ? qsTr("Plan ready")
                                        : thread.kind === "approval" ? qsTr("Waiting for approval")
                                        : thread.kind === "working" ? qsTr("Working")
                                        : thread.kind === "failed" ? qsTr("Failed")
                                        : thread.kind === "unread" ? qsTr("Finished, unread") : ""

    signal navigate(var route)
    signal renameRequested(string path, string title)
    signal deleteRequested(string path, string title, string worktree, string branch)
    signal copyRequested(string text, string what)
    /// "Snooze → Until…": a time typed in a dialog of the sidebar's.
    signal snoozeRequested(string path, string title)

    /// Settles it (or takes it out of Settled), with Undo.
    function toggleSettled(): void {
        const on = thread.settled === ""
        const done = on ? Workspace.codeThreads.settle(thread.path) : Workspace.codeThreads.unsettle(thread.path)
        if (done)
            AppController.toastUndoChatMark(on ? qsTr("Thread settled") : qsTr("Thread back among the active ones"),
                                            qsTr("Undo"), thread.path, "settled", on)
    }
    /// Snoozes it until `preset` ends (CodeThreads.snooze), with Undo.
    function snooze(preset: string): void {
        const why = Workspace.codeThreads.snooze(thread.path, preset)
        if (why !== "")
            AppController.toast(why, "error")
        else
            AppController.toastUndoChatMark(qsTr("Thread snoozed"), qsTr("Undo"), thread.path, "snoozed", true)
    }

    objectName: "codeThread"
    Layout.fillWidth: true
    // A long title takes a second line before it is cut (DESIGN.md "Agent row"; UX benchmark round 3:
    // "Add tablespoons to th…" though the panel had room).
    Layout.preferredHeight: titleText.lineCount > 1 || thread.needsYou ? Theme.listItemHeightTwoLine : Theme.listItemHeight
    Accessible.role: Accessible.Button
    Accessible.name: thread.title
    Accessible.description: thread.stateText

    Rectangle {
        objectName: "codeThreadFill"
        anchors.fill: parent
        anchors.leftMargin: Theme.space1
        anchors.rightMargin: Theme.space1
        radius: Theme.radius
        // The thread on screen: a coral-tinted fill (UX benchmark round 3: the faint selection with
        // its thin bar still marked it "mostly by a thin coral bar").
        color: thread.current ? Theme.accentBg : threadHover.hovered ? Theme.bgHover : "transparent"
        // … and a coral bar at the row's left edge (DESIGN.md "Rows"; UX benchmark round 2: the fill
        // alone was too faint to find the selected thread).
        Rectangle {
            objectName: "codeThreadCurrentBar"
            visible: thread.current
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            width: 3
            height: parent.height - 2 * Theme.space2
            radius: 1.5
            color: Theme.accent
        }
    }
    HoverHandler { id: threadHover; enabled: !Theme.touchUi }
    // Files dropped on it (T3 Code's "Drop files onto a thread"): it opens, they go into its message.
    DropArea {
        id: fileDrop
        objectName: "codeThreadDrop"
        anchors.fill: parent
        enabled: !thread.notes
        keys: ["text/uri-list"]
        onDropped: (event) => {
            Workspace.projects.dropOnThread(thread.path, thread.folder, event.urls)
            event.acceptProposedAction()
            thread.navigate({ view: "code", path: thread.path })
        }
    }
    Rectangle {
        anchors.fill: parent
        anchors.leftMargin: Theme.space1
        anchors.rightMargin: Theme.space1
        visible: fileDrop.containsDrag
        radius: Theme.radius
        color: "transparent"
        border.color: Theme.accent
        border.width: 2
    }
    TapHandler {
        acceptedButtons: Qt.LeftButton
        onTapped: thread.navigate({ view: "code", path: thread.path })
        onLongPressed: threadMenu.popup(thread, thread.width / 2, thread.height)
    }
    TapHandler {
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        acceptedButtons: Qt.RightButton
        onTapped: (point) => threadMenu.popup(thread, point.position.x, point.position.y)
    }
    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.space8
        anchors.rightMargin: Theme.space2
        spacing: Theme.space2
        // Its state: a spinner while it works, the question mark or the plan's icon while it asks,
        // the alert after a failure, a dot while unread — else nothing.
        Item {
            objectName: "codeThreadState"
            Layout.preferredWidth: Theme.iconSizeSm
            Layout.preferredHeight: Theme.iconSizeSm
            BSpinner {
                anchors.centerIn: parent
                visible: thread.kind === "working"
                size: Theme.iconSizeSm
                calm: true
            }
            BIcon {
                anchors.centerIn: parent
                visible: thread.kind === "plan" || thread.kind === "approval" || thread.kind === "failed"
                name: thread.kind === "plan" ? "list-checks" : thread.kind === "approval" ? "circle-help" : "circle-alert"
                size: Theme.iconSizeSm
                color: thread.kind === "failed" ? Theme.danger : Theme.accent
            }
            Rectangle {
                anchors.centerIn: parent
                visible: thread.kind === "unread"
                width: 8
                height: 8
                radius: 4
                color: Theme.accent
            }
        }
        // The title first, on two lines when one would cut it: the corner keeps to a short age, the
        // whole title on hover when two lines still cut it.
        ColumnLayout {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            spacing: 2
            BText {
                id: titleText
                objectName: "codeThreadTitle"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                text: thread.title
                color: thread.archived || thread.settled !== "" || thread.snoozedUntil !== "" ? Theme.fgMuted : Theme.fg
                font.weight: thread.unread || thread.current ? Theme.weightSemiBold : Theme.weightNormal
                wrapMode: Text.Wrap
                // (A question waiting: one line, its chip the second.)
                maximumLineCount: thread.needsYou ? 1 : 2
                lineHeight: Theme.lineHeightPx(font.pixelSize, Theme.lineHeightTight)
                elide: Text.ElideRight
                BToolTip { visible: threadHover.hovered && titleText.truncated; text: thread.title }
            }
            // A question waits: a status chip under the title — not a word in coral at the row's end
            // that read as a button beside the card's own "Allow once" (UX benchmark round 4) —, in the
            // agents' violet (DESIGN.md "Agent row").
            Rectangle {
                objectName: "codeThreadStatusChip"
                visible: thread.needsYou
                implicitWidth: statusText.implicitWidth + 2 * Theme.space2
                implicitHeight: statusText.implicitHeight + 2
                radius: height / 2
                color: Theme.agentBg
                BText {
                    id: statusText
                    objectName: "codeThreadStatusText"
                    anchors.centerIn: parent
                    text: thread.kind === "plan" ? qsTr("Plan ready") : qsTr("Needs approval")
                    font.pixelSize: Theme.textSm
                    font.weight: Theme.weightMedium
                    color: Theme.fg
                }
            }
        }
        BIcon {
            objectName: "codeThreadSettled"
            visible: thread.settled !== ""
            name: "circle-check"
            size: Theme.iconSizeSm
            color: Theme.fgFaint
            BToolTip { visible: settledHover.hovered; text: qsTr("Settled %1").arg(thread.settled) }
            HoverHandler { id: settledHover; enabled: !Theme.touchUi }
        }
        BIcon {
            objectName: "codeThreadSnoozed"
            visible: thread.snoozedUntil !== ""
            name: "alarm-clock"
            size: Theme.iconSizeSm
            color: Theme.fgFaint
            BToolTip { visible: snoozedHover.hovered; text: qsTr("Snoozed until %1").arg(thread.snoozedUntil) }
            HoverHandler { id: snoozedHover; enabled: !Theme.touchUi }
        }
        BIcon {
            visible: thread.pinned
            name: "pin"
            size: Theme.iconSizeSm
            color: Theme.fgFaint
        }
        // A program runs in its terminal (T3 Code's "Terminal process running"): a dev server, the tests.
        BIcon {
            objectName: "codeThreadTerminalBusy"
            visible: TerminalRegistry.busyKeys.length > 0 && TerminalRegistry.isBusy(thread.path)
            name: "terminal"
            size: Theme.iconSizeSm
            color: Theme.fgFaint
            BToolTip { visible: busyHover.hovered; text: qsTr("A program runs in its terminal") }
            HoverHandler { id: busyHover; enabled: !Theme.touchUi }
        }
        BIcon {
            visible: thread.worktree !== ""
            name: "git-branch"
            size: Theme.iconSizeSm
            color: Theme.fgFaint
            BToolTip { visible: branchHover.hovered; text: thread.branch }
            HoverHandler { id: branchHover; enabled: !Theme.touchUi }
        }
        // What needs the user in a word (in the state's colour), else how long ago it changed, muted
        // and short ("5 min") — and "⋯" on hover.
        BText {
            objectName: "codeThreadAge"
            visible: !threadHover.hovered || Theme.touchUi
            text: thread.kind === "failed" ? qsTr("Failed") : thread.ageLabel
            variant: "small"
            color: thread.kind === "failed" ? Theme.dangerText
                   : thread.kind === "unread" ? Theme.accentText
                   : Theme.fgFaint
        }
        BIconButton {
            id: more
            objectName: "codeThreadMore"
            visible: threadHover.hovered && !Theme.touchUi
            size: "small"
            iconName: "ellipsis"
            label: qsTr("More: %1").arg(thread.title)
            onClicked: threadMenu.popup(more, 0, more.height)
        }
    }

    BMenu {
        id: threadMenu
        objectName: "codeThreadMenu"
        BMenuItem {
            objectName: "codeThreadRename"
            text: qsTr("Rename…")
            iconName: "pencil"
            shortcut: thread.current ? ShortcutMap.sequence("code.renameThread") : ""
            onTriggered: thread.renameRequested(thread.path, thread.title)
        }
        BMenuItem {
            objectName: "codeThreadRegenerateTitle"
            readonly property bool regenerating: Workspace.chats.regeneratingTitle(thread.path, Workspace.chats.titleSerial)
            visible: Workspace.chats.canRegenerateTitles
            enabled: !regenerating
            text: regenerating ? qsTr("Regenerating…") : qsTr("Regenerate title")
            iconName: "sparkles"
            onTriggered: Workspace.chats.regenerateTitle(thread.path)
        }
        BMenuItem {
            objectName: "codeThreadPin"
            text: thread.pinned ? qsTr("Unpin") : qsTr("Pin")
            iconName: "pin"
            onTriggered: Workspace.chats.setPinned(thread.path, !thread.pinned)
        }
        BMenuItem {
            objectName: "codeThreadMarkUnread"
            visible: !thread.unread
            text: qsTr("Mark unread")
            iconName: "circle"
            onTriggered: Workspace.chats.markUnread(thread.path)
        }
        BMenuSeparator {}
        BMenuItem {
            objectName: "codeThreadNewHere"
            visible: !thread.notes
            height: visible ? implicitHeight : 0
            text: thread.worktree !== "" ? qsTr("New thread in this worktree") : qsTr("New thread in the project's folder")
            iconName: "plus"
            onTriggered: {
                if (thread.worktree !== "")
                    thread.navigate({ view: "code", new: true, project: thread.projectId, worktree: thread.worktree, branch: thread.branch })
                else
                    thread.navigate({ view: "code", new: true, project: thread.projectId, env: "local" })
            }
        }
        BMenuItem {
            objectName: "codeThreadEditor"
            visible: !thread.notes
            height: visible ? implicitHeight : 0
            text: qsTr("Open in editor")
            iconName: "code"
            onTriggered: {
                if (!Workspace.projects.openInEditor(thread.folder, -1))
                    AppController.toast(qsTr("The editor could not be started: choose one in Settings → AI → Code mode."), "error")
            }
        }
        BMenuItem {
            objectName: "codeThreadCopyPath"
            visible: !thread.notes
            height: visible ? implicitHeight : 0
            text: qsTr("Copy path")
            iconName: "copy"
            onTriggered: thread.copyRequested(thread.folder, qsTr("Path copied"))
        }
        BMenuItem {
            objectName: "codeThreadCopyBranch"
            visible: thread.branch !== ""
            text: qsTr("Copy branch")
            iconName: "git-branch"
            onTriggered: thread.copyRequested(thread.branch, qsTr("Branch copied"))
        }
        BMenuItem {
            objectName: "codeThreadCopyLink"
            text: qsTr("Copy link")
            iconName: "link"
            onTriggered: thread.copyRequested(AppController.pageAutomationLink(thread.path, "", ""), qsTr("Link copied"))
        }
        BMenuSeparator {}
        // A thread without a project: its folder made one (T3 Code's "Turn into project").
        BMenuItem {
            objectName: "codeThreadIntoProject"
            visible: Workspace.projects.isScratch(thread.projectId)
            text: qsTr("Turn into project")
            iconName: "folder"
            onTriggered: {
                const id = Workspace.codeThreads.turnIntoProject(thread.path)
                if (id === "")
                    AppController.toast(qsTr("Its folder is not on this device — gone, or on the computer whose agent worked in it: the thread stays without a project. There, add that folder as a project."), "error")
                else
                    AppController.toast(qsTr("Now a project: %1").arg(Workspace.projects.nameOf(id)), "success")
            }
        }
        BMenuItem {
            objectName: "codeThreadSettle"
            text: thread.settled !== "" ? qsTr("Unsettle") : qsTr("Settle")
            iconName: "circle-check"
            onTriggered: thread.toggleSettled()
        }
        CodeSnoozeMenu {
            onPicked: (preset) => thread.snooze(preset)
            onCustom: thread.snoozeRequested(thread.path, thread.title)
        }
        BMenuItem {
            objectName: "codeThreadWake"
            visible: thread.snoozedUntil !== ""
            text: qsTr("Wake")
            iconName: "sun"
            onTriggered: Workspace.codeThreads.wake(thread.path)
        }
        BMenuItem {
            objectName: "codeThreadNeverSettle"
            readonly property bool never: threadMenu.opened && AppController.routeFlag(Workspace.codeThreads.state(thread.path), "never")
            text: qsTr("Never settle by itself")
            iconName: never ? "check" : "circle"
            onTriggered: Workspace.codeThreads.setNeverAutoSettle(thread.path, !never)
        }
        BMenuSeparator {}
        BMenuItem {
            objectName: "codeThreadArchive"
            text: thread.archived ? qsTr("Unarchive") : qsTr("Archive")
            iconName: "inbox"
            onTriggered: Workspace.chats.setArchived(thread.path, !thread.archived)
        }
        BMenuSeparator {}
        BMenuItem {
            objectName: "codeThreadDelete"
            text: qsTr("Move to trash")
            iconName: "trash-2"
            danger: true
            onTriggered: thread.deleteRequested(thread.path, thread.title, thread.worktree, thread.branch)
        }
    }
}
