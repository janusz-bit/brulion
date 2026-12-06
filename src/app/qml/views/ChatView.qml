pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Brulion

// ChatView — route "chat" (docs/UI.md "AI chat"): conversations with the AI, as in a messenger.
// Each conversation is a page in AI/ (Workspace.chats, core chat/chat.h): the user's messages on
// the right, the AI's on the left — rendered note text (ChatMessageModel: links open their pages),
// their charts, diagrams and formulas drawn (ChatSegments: a tap opens one large), their pictures,
// the time each was written and the day above a day's first —, under them the
// answer as the model writes it (the conversation's ChatTurn: partial; above it what the model
// thinks, collapsed — opened, all of it —; under it how fast it writes) and what the AI does now
// ("Czytam „Dom”…", turn.status; in line for the model on the device: its place) with Stop, a
// change it asks a yes for as a card with the question's options (the question of its turn —
// shown or waiting behind another conversation's, or an AI agent's: Workspace.chats.asking), a failed
// turn with Try again; at the bottom the field (Enter sends with a keyboard, Shift+Enter is a new
// line; on touch the send button), the pictures going with the message (a file, the clipboard, a
// drop, the camera), dictation, and — before a new conversation's first message — the page it is
// about as a chip that can be taken away and who answers (the built-in assistant, an extension's
// chat command, or an AI agent of this device: Workspace.chats.partners()).
//
//   {view: "chat"}                          the conversations (a wide window: beside a new one)
//   {view: "chat", path: "AI/….md"}         one conversation
//   {view: "chat", path, line}              … at its message at the page's line (a search's match)
//   {view: "chat", path, side}              … with its side chat `side` open (a side chat's own path
//                                           opens so too)
//   {view: "chat", new: true, page, prompt} a new one about `page`; `prompt` is sent at once
//   {view: "chat", new: true, fromLink, draft, partner, page, hidden, capped, pageMissing,
//    partnerMissing}                        a prompt link's (brulion://chat): `draft` in the field,
//                                           never sent; a note says what the link brought
//
// Wide windows (≥ 720 px, not in the side panel) show the list beside the conversation; narrow
// ones one of them (the list → a conversation is a step of the history, Back returns). The first
// message of a new conversation replaces the route with the conversation's (in the side panel:
// pins it there again). The list's rows have a menu (right-click, a long press): Rename…, Pin,
// Archive, Delete (to the trash; each with Undo); the pinned on top, the archived folded at the
// bottom, those that need the user (a question, a failure, an unread answer) first, a search
// field over the names and the messages (a match opens at its message: the route's `line`);
// with a keyboard ↑/↓ move in the list, Enter opens, Alt+1…9 the first nine, F2 renames.
// A message's menu (right-click, a long press) has, for the AI's, Report response…
// (ShellAiReportDialog: the report opened as a GitHub issue or an email, or the answer only
// hidden) — an answer reported or hidden is a folded line until Show opens it (its page's
// frontmatter keeps the mark: chat::setFlag).
// Side chats (`/btw <question>` in the field, or "Ask a side question"): a question answered beside
// the conversation, never in it (WorkspaceChats.askAside) — its chips under the header, the one
// open in ChatSidePane beside the messages (wide) or in their place (narrow). A message that woke
// the conversation for a sub-conversation has a "From a sub-conversation" line above it.
// Several conversations answer at once: each its own turn. Contract with the shell
// (qml/shell/ShellRouteView.qml): `route`, `title`.
FocusScope {
    id: root

    property var route: ({})
    property bool inSidePanel: false
    /// The route's view this one belongs to: "chat" (the AI chat), "code" (a thread of Code mode in
    /// CodeView: docs/CODE.md) — its navigations name it.
    property string routeView: "chat"
    /// Code mode: a new conversation is a thread of this project, working in `newWorktree` on
    /// `newBranch` ("" the project's folder); answered by an AI agent (only agents are offered).
    property string project
    property string newWorktree
    property string newBranch
    /// … on that pull request ("#123 Title", "" none): its agent is told (WorkspaceChats.startThread).
    property string newPullRequest
    /// Agenci's conversation about the notebook (CodeView's Notes, the new look): the AI chat's —
    /// any partner, the page that goes along, the notebook's pages for "@" — in Agenci's layout.
    property bool notes: false
    readonly property bool codeThread: root.routeView === "code" && !root.notes
    onCodeThreadChanged: root.refreshPartners()
    /// A new conversation's route starts a project's thread (not Notes): read from the route itself —
    /// while it changes, before the bindings that follow it (CodeView names the place in it).
    function threadRoute(): bool {
        return root.routeView === "code" && !Workspace.projects.isNotes(AppController.routeText(root.route, "project"))
    }
    /// Agenci in the new look (docs/UI.md "Code mode" → "A thread in Agenci"): a thread as T3 Code
    /// shows one — the messages and the composer in one centred column, the agent's answers as
    /// reading text without a bubble, the composer a card with who answers, its model
    /// (ChatModelPicker) and options in its foot, where the thread works under it (`contextStrip`).
    /// A conversation about the notebook there too.
    readonly property bool t3Look: root.routeView === "code" && Theme.newLook
    /// That column's width.
    readonly property real columnWidth: Theme.measureList
    /// A new conversation of Agenci on a wide window: its question and composer centred in the pane.
    readonly property bool centredStart: root.t3Look && root.path === "" && !Theme.narrow && root.conversationShown
    /// Under the composer there: where the thread works (CodeView's environment and branch).
    property Component contextStrip: null
    /// The list of conversations beside the conversation (CodeView: its sidebar lists the threads).
    property bool showList: true
    /// A new thread wants a git worktree of its own: the first Send asks for it (worktreeWanted:
    /// CodeView makes it, sets newWorktree / newBranch and sends again).
    property bool wantsWorktree: false
    signal worktreeWanted(string text)
    /// A thread's folder (CodeView: the thread's): "@" names its files and folders instead of the
    /// notebook's pages, and links of answers to its files open them (fileLinkActivated) — docs/CODE-FILES.md.
    property string filesFolder
    signal fileLinkActivated(string path, int line)
    /// The conversation shown: the route's, or the one its first message just started ("" none).
    property string path
    /// A new conversation's page (the chip; taken away before the first message: none).
    property string page
    /// A new conversation is being written (the route's `new`).
    property bool starting
    /// The route's prompt waits for the notebook to be ready: the first route (--route, the
    /// browser's ?route=) is shown before it is, and a message sent then was dropped.
    property bool sendWhenReady
    /// Who answers a new conversation ("" the built-in assistant; an extension's "id/command").
    property string newPartner
    /// The device's default partner as last seen (Workspace.chats.defaultPartner).
    property string knownDefault
    /// Who answers this one (its page's `partner:`).
    property string partnerHere
    /// The pictures going with the next message (vault paths, stored when picked).
    property list<string> attached
    readonly property string title: root.path !== "" && messages.title !== "" ? messages.title : qsTr("AI chat")

    readonly property bool wide: root.showList && !root.inSidePanel && root.width >= 720
    readonly property bool listShown: root.showList && (root.wide || (root.path === "" && !root.starting))
    readonly property bool conversationShown: !root.showList || root.wide || root.path !== "" || root.starting
    readonly property WorkspaceChats chats: Workspace.chats
    /// This conversation's turn ("" a new one's: only its failure).
    readonly property ChatTurn turn: root.chats.turn(root.path)
    readonly property bool busyHere: root.path !== "" && root.turn !== null && root.turn.running
    /// The computer whose app runs this turn ("" this device's own): followed here — its question
    /// answered, Stop and what is written go there (Workspace.chats.computerChats).
    readonly property string remoteHere: root.busyHere ? root.turn.remoteHost : ""
    /// What its agent waits for in the background after its turn ("" nothing, or while it works).
    readonly property string backgroundHere: root.path !== "" && root.turn !== null && !root.turn.running
                                             && !root.turn.queued ? root.turn.background : ""
    /// What the desktop app on the user's other computers runs (ChatComputerList's rows).
    readonly property list<var> computerRows: root.chats.computerChats(root.chats.computerSerial)
    /// A new thread the app on its project's computer starts (Workspace.chats.startThreadThere): the
    /// request on its way (0 none), its text (back in the field when it is refused) and the computer.
    property int startRequest: 0
    property string startText
    property string startHost
    Connections {
        target: root.chats
        function onThreadStartedThere(request: int, path: string, error: string) {
            if (request !== root.startRequest)
                return
            root.startRequest = 0
            if (path === "") {
                if (Js.trim(input.typedText) === "")
                    input.text = root.startText
                AppController.toast(error, "error")
                return
            }
            root.shown(path)
        }
    }
    /// It waits for the model on the device, which answers another conversation.
    readonly property bool queuedHere: root.busyHere && root.turn.queued
    /// The change the AI asks a yes for, in this conversation (shown here, or waiting behind
    /// another conversation's question).
    readonly property int questionSerial: root.chats.questionSerial
    readonly property bool asking: root.chats.asking(root.path, root.questionSerial)
    readonly property string questionText: root.asking ? root.chats.questionText(root.path, root.questionSerial) : ""
    readonly property list<string> questionOptions: root.asking ? root.chats.questionOptions(root.path, root.questionSerial) : root.noStrings
    readonly property int questionTitleEnd: Js.indexOf(root.questionText, "\n")
    /// The change of a file an AI agent asks a yes for ({path, oldText, newText}; {} none).
    readonly property var questionDiff: root.asking ? root.chats.questionDiff(root.path, root.questionSerial) : root.noDiff
    readonly property var noDiff: ({})
    readonly property bool questionHasDiff: AppController.routeText(root.questionDiff, "path") !== ""
    /// An agent's question in words when its details are the tool call's input ({action,
    /// description, command, fields}; {} else): the approval card's sentence, command and fields,
    /// the raw details behind "Details".
    readonly property var questionInput: root.asking ? root.chats.questionInput(root.path, root.questionSerial) : root.noDiff
    readonly property string questionAction: AppController.routeText(root.questionInput, "action")
    readonly property string questionCommand: AppController.routeText(root.questionInput, "command")
    readonly property string questionDescription: AppController.routeText(root.questionInput, "description")
    readonly property list<var> questionFields: AppController.routeList(root.questionInput, "fields")
    readonly property bool questionInWords: root.questionAction !== "" || root.questionCommand !== ""
                                            || root.questionDescription !== "" || root.questionFields.length > 0
    /// The card's "Details" (the raw input) is open.
    property bool questionDetailsOpen: false
    onQuestionTextChanged: root.questionDetailsOpen = false
    /// How long this conversation's turn has worked (ChatTurn.elapsedSeconds, asked every second).
    property int workingSeconds: 0
    /// The reading text of the messages: Literata, in a Code thread of Agenci Inter (DESIGN.md
    /// "Messages": an agent's transcript is work, not what the user wrote).
    readonly property string readingFont: root.t3Look ? Theme.fontUi : Theme.fontEditor
    readonly property int readingSize: root.t3Look ? Theme.textMd : Theme.textBase
    readonly property list<string> noStrings: []
    readonly property list<var> noVars: []
    readonly property var noMap: ({})
    readonly property string failure: root.turn !== null ? root.turn.failure : ""
    readonly property bool failedHere: root.failure !== ""
    /// Messages written while this conversation's turn runs: they wait for it ({id, text,
    /// pictures}); held after a stop or a failure (Resume).
    readonly property list<var> waitingHere: root.path !== "" ? root.chats.queued(root.path, root.chats.queueSerial) : root.noVars
    readonly property bool heldHere: root.path !== "" && root.chats.queueHeld(root.path, root.chats.queueSerial)
    /// A plan an AI agent asks to approve (Markdown; "" none).
    readonly property string planHere: root.asking ? root.chats.questionPlan(root.path, root.questionSerial) : ""
    /// The files the agent's last turn changed ({path, oldText, newText, existed, exists, known}).
    readonly property list<var> changesHere: root.path !== "" && !root.busyHere ? root.chats.changes(root.path, root.chats.changesSerial) : root.noVars
    /// How an agent's questions are answered here: "ask", "edits", "all".
    readonly property string approvalsHere: root.chats.approvals(root.path, root.chats.agentSerial)
    /// The conversation this one was forked from ("" none).
    property string forkSource
    /// The side chat open beside it (the route's `side`; "" none), and whether this view opened it
    /// as a step of the history (Close goes back then).
    property string sidePath
    property bool sidePushed: false
    property string pendingSide
    property bool pendingPushed: false
    readonly property bool sideOpen: root.sidePath !== "" && root.path !== ""
    /// The side chat beside the messages (a wide pane), else in their place.
    readonly property bool sideBeside: root.sideOpen && root.width - (root.listShown ? 301 : 0) >= 860
    /// The side chats of this conversation ({path, name, state, failure}).
    readonly property list<var> sideChats: root.path !== "" ? root.chats.lineage.sideChats(root.path, root.chats.lineage.serial) : root.noVars
    /// Every message waiting here is a sub-conversation's wake, held for the user.
    readonly property bool heldForWake: root.path !== "" && root.chats.heldForWake(root.path, root.chats.queueSerial)
    /// Up in an empty field: the questions asked before, newest first (recallIndex: the one
    /// shown, -1 none).
    property list<string> recallList
    property int recallIndex: -1

    /// The messages drawn by Atrament (`--atrament-chat`, where Atrament is built: docs/ATRAMENT.md
    /// step 11): ChatAtramentList in the ListView's place, without its footer yet.
    readonly property bool messagesAtrament: DeviceInfo.atrament && DevTools.atramentChat
    property var selfTestValues: ({})
    /// The list's footer as wide as a message (inside the list's side margins).
    readonly property real footerWidth: list.width - list.leftMargin - list.rightMargin
    /// The words between the "not sent" rule's lines: the model does not get the messages above.
    readonly property string notSentWords: root.chats.onDevice
                                           ? qsTr("The model on this device does not get the %n message(s) above: too long for it", "", messages.omitted)
                                           : qsTr("The AI does not get the %n message(s) above: too long", "", messages.omitted)
    /// The list follows the answer being written while it is at its end (scrolled up: it stays).
    property bool following: true
    /// The message to show once the conversation is read (the route's `line`: a search's match;
    /// -1 none) and the one shown so, tinted for a moment.
    property int seekLine: -1
    property int foundLine: -1
    /// Find in the conversation (Ctrl+F where the list of conversations is not shown — a thread of
    /// Code mode, a phone —, as T3 Code's find in thread): the matching rows, the one shown (from
    /// the newest; Enter goes to an older one, Shift+Enter back).
    property bool findOpen: false
    property list<int> findRows
    property int findIndex: -1
    property string findQuery
    readonly property list<int> noRows: []
    readonly property list<var> noHashRows: []
    function openFind(): void {
        root.findOpen = true
        findField.forceActiveFocus()
        findField.selectAll()
    }
    /// The message field takes the keyboard (a new thread picked from a menu: once it closed, as a
    /// closing menu gives the focus back to its button).
    function focusField(): void {
        input.forceActiveFocus()
    }
    function closeFind(): void {
        root.findOpen = false
        root.findRows = root.noRows
        root.findIndex = -1
        root.findQuery = ""
        root.foundLine = -1
        input.forceActiveFocus()
    }
    function runFind(query: string): void {
        if (query === root.findQuery && root.findRows.length > 0) {
            root.stepFind(-1)
            return
        }
        root.findQuery = query
        root.findRows = messages.rowsMatching(query)
        root.findIndex = root.findRows.length - 1
        root.showFound()
    }
    function stepFind(delta: int): void {
        const n = root.findRows.length
        if (n === 0)
            return
        root.findIndex = (root.findIndex + delta + n) % n
        root.showFound()
    }
    function showFound(): void {
        if (root.findIndex < 0 || root.findIndex >= root.findRows.length) {
            root.foundLine = -1
            return
        }
        const row = root.findRows[root.findIndex]
        foundTimer.stop()
        root.following = false
        root.showMessage(row)
        root.foundLine = messages.lineOf(row)
    }
    /// The message at `row` in the middle of the list (a search's match).
    function showMessage(row: int): void {
        if (atramentMessages.item !== null)
            QmlCall.call1(atramentMessages.item, "viewShowRow", row)
        else
            list.positionViewAtIndex(row, ListView.Center)
    }
    /// The answer as it is written: what the model thinks first, then its words.
    readonly property bool liveShown: root.busyHere && !root.queuedHere && !root.asking
                                      && (root.turn.partial !== "" || root.turn.thoughts !== "")
    /// The model's thoughts are opened (all of them), else one line of their end.
    property bool thoughtsOpen: false
    /// Who may answer: the assistant, the extensions' chat commands and the AI agents ({id, label,
    /// extension}).
    property list<var> partners
    readonly property bool choosesPartner: root.partners.length > 1
    /// The field waits for dictation's text (this view asked for it). (A photo from the camera goes
    /// into the draft it was taken for, whoever waits: photoTaken.)
    property bool dictating: false
    /// Dictation records or makes what it heard into text for this view (the field waits).
    readonly property bool dictationBusy: root.dictating && (root.chats.listening || root.chats.recognizing)
    /// What a prompt link brought, said above the field ("" none) — with the warning tint when it
    /// had hidden characters.
    property string linkNote
    property bool linkWarning: false

    /// The words a search found, in the list's rows (TextHelper.markMatches).
    readonly property string matchColor: Theme.accentText.toString()

    /// The conversation this view tells Workspace.chats it shows ("" none).
    property string registered
    readonly property string shownPath: root.visible && root.conversationShown ? root.path : ""
    onShownPathChanged: root.register()
    Component.onDestruction: {
        root.keepDraft() // (its pictures too: they stay with it)
        if (root.registered !== "")
            Workspace.chats.showing(root.registered, false)
        if (root.dictating)
            Workspace.chats.cancelDictation()
    }
    function register(): void {
        if (root.registered === root.shownPath)
            return
        if (root.registered !== "")
            root.chats.showing(root.registered, false)
        root.registered = root.shownPath
        if (root.registered !== "")
            root.chats.showing(root.registered, true)
    }

    function syncRoute(): void {
        // What was written and not sent stays with its conversation.
        root.keepDraft()
        const routed = AppController.routeText(root.route, "path")
        // A side chat opens beside its conversation (a toast's Open, a link to its page).
        const beside = routed !== "" ? "" + root.chats.sideOf(routed) : ""
        root.path = beside !== "" ? beside : routed
        root.sidePath = beside !== "" ? routed : AppController.routeText(root.route, "side")
        root.sidePushed = root.sidePath !== "" && root.sidePath === root.pendingSide && root.pendingPushed
        root.pendingSide = ""
        root.loadDraft()
        root.page = AppController.routeText(root.route, "page")
        root.starting = root.path === "" && AppController.routeFlag(root.route, "new")
        root.sendWhenReady = false
        root.thoughtsOpen = false
        root.linkNote = ""
        root.seekLine = root.path !== "" ? AppController.routeInt(root.route, "line", -1) : -1
        root.foundLine = -1
        root.findOpen = false
        root.findRows = root.noRows
        root.findIndex = -1
        root.findQuery = ""
        const prompt = AppController.routeText(root.route, "prompt")
        root.knownDefault = root.chats.defaultPartner
        if (root.starting && AppController.routeFlag(root.route, "fromLink")) {
            // A prompt link: its prompt in the field, never sent — the user reads it first.
            // (Typed through this file's functions: values a later call cannot change.)
            const hidden = root.routeNumber("hidden")
            const capped = root.routeBool("capped")
            const pageMissing = root.routeString("pageMissing")
            const partnerMissing = root.routeString("partnerMissing")
            const partner = root.routeString("partner")
            const draft = root.routeString("draft")
            // (Its partner, or the default: not the one an earlier draft had.)
            root.newPartner = partner
            const note = root.linkNoteText(hidden, capped, pageMissing, partnerMissing)
            input.text = draft
            input.cursorPosition = input.length
            root.linkWarning = hidden > 0
            root.linkNote = note
            focusLater.restart()
            return
        }
        // A new conversation: the device's default answers it, unless another is chosen (a thread:
        // an agent).
        if (root.path === "")
            root.newPartner = root.threadRoute() ? root.chats.threadPartner() : root.knownDefault
        if (root.starting && prompt !== "") {
            input.text = prompt
            if (Workspace.ready)
                sendLater.restart()
            else
                root.sendWhenReady = true
        } else if (root.conversationShown && (root.starting || !Theme.touchUi) && !root.sideOpen) {
            focusLater.restart() // (a side chat opened: its pane's field takes it)
        }
    }
    function routeString(key: string): string {
        return AppController.routeText(root.route, key)
    }
    function routeNumber(key: string): int {
        return AppController.routeInt(root.route, key, 0)
    }
    function routeBool(key: string): bool {
        return AppController.routeFlag(root.route, key)
    }
    onRouteChanged: root.syncRoute()
    Component.onCompleted: {
        root.syncRoute()
        root.refreshPartners()
    }
    function refreshPartners(): void {
        root.partners = root.codeThread ? root.chats.agentPartners() : root.chats.partners()
    }
    Connections {
        target: root.chats
        function onPartnersChanged() { root.refreshPartners() }
        // (Another default — chosen in the settings, or the one chosen gone —: it answers a new
        // conversation whose partner nobody changed.)
        function onDefaultPartnerChanged() {
            const now = root.chats.defaultPartner
            if (now === root.knownDefault)
                return
            if (root.path === "" && root.newPartner === root.knownDefault)
                root.newPartner = now
            root.knownDefault = now
        }
    }
    /// A list of strings of a map (a result's).
    function routeList(map: var, key: string): list<string> {
        return AppController.routeStrings(map, key)
    }
    /// `pictures` go with the message too.
    function attachAll(pictures: list<string>): void {
        root.attached = Js.uniqueStrings(Js.concatStrings(root.attached, pictures))
    }
    /// The approvals' mode in words ("ask", "edits", "all").
    function approvalsLabel(mode: string): string {
        return mode === "all" ? qsTr("Allow everything") : mode === "edits" ? qsTr("Allow note edits") : qsTr("Ask first")
    }
    /// The width of a Flow's items (its children) shown side by side, `spacing` apart: as wide as
    /// it is laid out in one row (a positioner leaves out the hidden and the empty).
    function rowWidth(items: list<Item>, spacing: real): real {
        let width = 0
        let shown = 0
        for (let i = 0; i < items.length; ++i) {
            const item = items[i]
            if (item.visible && item.width > 0 && item.height > 0) {
                width += item.width
                ++shown
            }
        }
        // (A pixel more: the Flow adds the same widths in another order.)
        return shown > 0 ? width + (shown - 1) * spacing + 1 : 0
    }
    /// A partner's name as the chat shows it (one not running: its id).
    function partnerName(id: string): string {
        const label = root.chats.partnerLabel(id)
        return label !== "" ? label : id
    }

    /// Opens the conversation `path` ("" with `fresh`: a new one).
    function open(path: string, fresh: bool): void {
        if (path === "" && !fresh)
            return
        if (root.inSidePanel)
            AppController.navigate(fresh ? { view: root.routeView, new: true, project: root.project } : { view: root.routeView, path: path }, true)
        else
            AppController.navigate(fresh ? { view: root.routeView, new: true, project: root.project } : { view: root.routeView, path: path })
    }
    /// Opens the conversation `path` at its message at the page's line `line` (a search's match;
    /// -1: as open()).
    function openAt(path: string, line: int): void {
        if (line < 0) {
            root.open(path, false)
            return
        }
        if (root.inSidePanel)
            AppController.navigate({ view: root.routeView, path: path, line: line }, true)
        else
            AppController.navigate({ view: root.routeView, path: path, line: line })
    }
    /// The list's row `row` opened (Enter, a click, Alt+1…9).
    function openRow(row: int): void {
        const path = conversations.pathAt(row)
        if (path !== "")
            root.openAt(path, conversations.query !== "" ? conversations.matchLineAt(row) : -1)
    }
    function send(): void {
        // Dictating: Enter and Send finish it (what was heard goes into the field).
        if (root.dictationBusy) {
            if (root.chats.listening)
                root.chats.stopDictation()
            return
        }
        // `/btw …`: a side question, the app's own (never sent to an agent) — also while a turn runs.
        if (root.chats.isAside(input.typedText)) {
            root.askAsideFromField()
            return
        }
        root.takeReviews()
        const text = "" + Js.trim(input.typedText) // (plain text: read again after calls)
        if (text === "" && root.attached.length === 0)
            return
        // While a turn runs (or messages wait): it waits for the answer, then goes.
        if (root.path !== "" && (root.busyHere || root.waitingHere.length > 0)) {
            if (root.chats.queue(root.path, text, root.attached))
                root.clearField()
            return
        }
        if (root.path === "" && root.codeThread && root.wantsWorktree && root.newWorktree === "") {
            root.worktreeWanted(text)
            return
        }
        // A thread of another computer's project whose app shares its conversations: that app starts
        // it (its agent, its session, on both screens) and this device follows it.
        if (root.path === "" && root.codeThread && root.newPullRequest === "" && root.attached.length === 0
                && root.startRequest === 0 && root.chats.startsThere(root.project)) {
            // (Its arguments as plain text before the call: compiled to C++.)
            const project = "" + root.project
            const partner = "" + root.newPartner
            const worktree = "" + root.newWorktree
            const branch = "" + root.newBranch
            const host = "" + AppController.routeText(Workspace.projects.project(project), "host")
            const request = root.chats.startThreadThere(project, text, root.noStrings, partner, worktree, branch)
            if (request > 0) {
                root.startRequest = request
                root.startText = text
                root.startHost = host
                root.clearField()
            }
            return
        }
        const sent = root.path === "" && root.codeThread
                     ? root.chats.startThread(root.project, text, root.attached, root.newPartner, root.newWorktree, root.newBranch,
                                              root.newPullRequest)
                     : root.chats.send(root.path, text, root.path === "" ? root.page : "", root.attached,
                                       root.path === "" ? root.newPartner : "")
        const path = "" + sent // (plain text: read again after the field is cleared)
        if (path === "")
            return
        root.clearField()
        root.shown(path)
    }
    /// `sent`'s conversation shown (a new one's route replaced), at its end.
    function shown(sent: string): void {
        root.following = true
        if (root.path === "") {
            root.path = sent
            root.starting = false
            if (root.inSidePanel)
                AppController.navigate({ view: root.routeView, path: sent }, true)
            else
                AppController.replaceRoute({ view: root.routeView, path: sent })
        }
        toEnd.restart()
    }
    function suggest(text: string): void {
        input.text = text
        root.send()
    }
    /// The field's text as the draft of the conversation shown (`draftPath`).
    property string draftPath
    property bool draftLoaded: false
    /// Its pictures with it: they stay with their conversation, and over the end of the app.
    function keepDraft(): void {
        if (root.draftLoaded)
            root.chats.setDraft(root.draftPath, input.text, root.attached)
    }
    function loadDraft(): void {
        // (A new thread of Code mode: its project's draft — CodeSidebar shows it.)
        root.draftPath = root.path !== "" || !root.threadRoute() ? root.path : "code:" + AppController.routeText(root.route, "project")
        root.draftLoaded = true
        input.text = root.chats.draft(root.draftPath)
        root.attached = root.chats.draftPictures(root.draftPath)
        input.cursorPosition = input.length
        root.recallIndex = -1
    }
    function clearField(): void {
        input.text = ""
        root.attached = root.noStrings
        root.recallIndex = -1
        root.linkNote = ""
        toEnd.restart()
    }
    /// Ctrl+Enter while a turn runs: the message now — the turn stops, it is answered first.
    function steer(): void {
        if (root.chats.isAside(input.typedText)) {
            root.send() // (a side question stops nothing)
            return
        }
        const text = Js.trim(input.typedText)
        if (text === "" && root.attached.length === 0)
            return
        if (root.chats.steer(root.path, text, root.attached))
            root.clearField()
    }
    /// The field's `/btw <question>` asked (askAside()).
    function askAsideFromField(): void {
        const question = "" + root.chats.asideQuestion(input.typedText)
        root.askAside(question)
    }
    /// `/btw <question>`: a side chat of this conversation, opened beside it.
    function askAside(question: string): void {
        if (root.path === "") {
            AppController.toast(qsTr("A side question is asked beside a conversation: send its first message first."), "info")
            return
        }
        if (question === "" && root.attached.length === 0) {
            AppController.toast(qsTr("Write the side question after /btw"), "info")
            return
        }
        const side = "" + root.chats.askAside(root.path, question, root.attached)
        if (side === "") {
            AppController.toast(qsTr("The side question could not be asked."), "error")
            return
        }
        root.clearField()
        root.openSide(side)
    }
    /// "Ask a side question": `/btw ` in the field, before what is written there.
    function startAside(): void {
        if (!root.chats.isAside(input.text))
            input.text = "/btw " + Js.trim(input.text)
        input.cursorPosition = input.length
        input.forceActiveFocus()
    }
    /// Opens the side chat `side` beside the conversation: a step of the history (Back closes it),
    /// in place of the one open.
    function openSide(side: string): void {
        if (side === "" || root.path === "")
            return
        const replacing = root.sidePath !== ""
        root.pendingSide = side
        root.pendingPushed = replacing ? root.sidePushed : !root.inSidePanel
        if (root.inSidePanel)
            AppController.navigate({ view: root.routeView, path: root.path, side: side }, true)
        else if (replacing)
            AppController.replaceRoute({ view: root.routeView, path: root.path, side: side })
        else
            AppController.navigate({ view: root.routeView, path: root.path, side: side })
    }
    function closeSide(): void {
        if (root.sidePath === "")
            return
        if (root.sidePushed && AppController.canGoBack && AppController.back(0))
            return
        if (root.inSidePanel)
            AppController.navigate({ view: root.routeView, path: root.path }, true)
        else
            AppController.replaceRoute({ view: root.routeView, path: root.path })
    }
    /// A side chat's answer as a quote in this conversation's field (the narrow pane closes for it).
    function bringIn(markdown: string): void {
        if (!root.sideBeside)
            root.closeSide()
        root.quoteMessage(markdown)
    }
    /// Up / Down in the field: the questions asked before (Up from an empty field, or from one
    /// brought back).
    function recall(older: bool): bool {
        if (root.path === "")
            return false
        const shown = root.recallIndex >= 0 && root.recallIndex < root.recallList.length
                      && input.text === root.recallList[root.recallIndex]
        if (input.text !== "" && !shown)
            return false
        if (!shown)
            root.recallList = root.chats.prompts(root.path)
        const next = older ? (shown ? root.recallIndex + 1 : 0) : root.recallIndex - 1
        if (older && next >= root.recallList.length)
            return shown // (the oldest: it stays)
        if (!older && !shown)
            return false
        root.recallIndex = next
        input.text = next >= 0 ? root.recallList[next] : ""
        input.cursorPosition = input.length
        return true
    }
    /// A "#" mention chosen (a thread's composer, WorkspaceChats.hashMentions): a thread's or a pull
    /// request's token in place of what was typed; a model: chosen for the thread, the "#…" taken out.
    function insertHash(kind: string, token: string, value: string): void {
        const caret = 0 + input.cursorPosition
        const typed = "" + input.text
        if (kind === "model")
            root.chats.setAgentOption(root.path, root.partnerHere, "model", value)
        const next = "" + CodeFiles.withHash(typed, caret, token)
        if (next === "" && kind !== "model")
            return
        input.text = next
        input.cursorPosition = CodeFiles.hashEnd(typed, caret, token)
        input.forceActiveFocus()
    }
    /// A page named at the caret: its link in place of what was typed ("@Do" → "[[Dom]] "); in a
    /// thread a file of its folder: "@src/ma" → "@src/main.cpp ".
    function insertMention(title: string): void {
        const caret = 0 + input.cursorPosition
        const typed = "" + input.text
        if (root.codeThread) {
            const withFile = "" + CodeFiles.withMention(typed, caret, title)
            if (withFile === "")
                return
            input.text = withFile
            input.cursorPosition = CodeFiles.mentionEnd(typed, caret, title)
            input.forceActiveFocus()
            return
        }
        const next = "" + root.chats.withMention(typed, caret, title)
        if (next === "")
            return
        input.text = next
        input.cursorPosition = root.chats.mentionEnd(typed, caret, title)
        input.forceActiveFocus()
    }
    /// A link of a thread's answer to a file of its folder: shown in the file viewer (true), else
    /// false (the notebook's links, web addresses).
    function openFileLink(link: string): bool {
        const folder = root.codeThread ? root.filesFolder : ""
        const href = link
        if (folder === "")
            return false
        const path = "" + CodeFiles.linkPath(folder, href)
        const line = 0 + CodeFiles.linkLine(folder, href)
        if (path === "")
            return false
        root.fileLinkActivated(path, line)
        return true
    }
    /// Code mode's review comments (a diff's or a file's lines with a comment: CodeFiles.reviewComment),
    /// shown as chips above the field until the message goes — then before its text, each once.
    property list<string> reviews
    function addReview(text: string): void {
        const added = Js.trim(text)
        if (added === "")
            return
        root.reviews = Js.uniqueStrings(Js.appendedString(root.reviews, added))
        input.forceActiveFocus()
    }
    /// The reviews into the field's text (before what is typed), the chips gone: send() sends them.
    function takeReviews(): void {
        if (root.reviews.length === 0)
            return
        const typed = "" + Js.trim("" + input.text)
        const all = Js.appendedString(root.reviews, typed)
        const joined = "" + Js.joinNonEmpty(all, "\n\n")
        root.reviews = root.noStrings
        input.text = joined
    }
    /// Text added to the field from elsewhere — Code mode's "Add to chat" of a terminal's selection
    /// or a diff's lines —, at its end after a blank line, the field focused (nothing is sent).
    function addToComposer(text: string): void {
        const added = Js.trim(text)
        if (added === "")
            return
        const typed = Js.trimEnd("" + input.text)
        input.text = typed === "" ? added + "\n" : typed + "\n\n" + added + "\n"
        input.cursorPosition = input.length
        input.forceActiveFocus()
    }
    /// A message's text as a quote at the field's start.
    function quoteMessage(markdown: string): void {
        const quote = root.chats.quote(markdown)
        if (quote === "")
            return
        input.insert(0, quote)
        input.cursorPosition = input.length
        input.forceActiveFocus()
    }
    /// "Edit from here" on the message at `line` (its number in the page `number`): in a thread whose
    /// turn of that message has a checkpoint, the dialog offers to put the project's files back too
    /// (T3 Code's "Revert files too"); else at once.
    function editFromHere(line: int, number: int): void {
        const checkpoint = root.codeThread && root.path !== ""
                           ? root.chats.checkpointOf(root.path, number, root.chats.checkpointSerial) : ""
        if (checkpoint === "") {
            root.rewindTo(line)
            return
        }
        editDialog.line = line
        editDialog.checkpoint = checkpoint
        editDialog.checked = false
        editDialog.open()
    }
    /// "Edit from here": the message and those after it out of the conversation, its text back in
    /// the field (Undo in the toast).
    function rewindTo(line: int): void {
        const text = "" + root.chats.rewind(root.path, line)
        if (text === "")
            return
        input.text = Js.trim(text)
        root.attached = root.chats.takenPictures()
        root.recallIndex = -1
        input.cursorPosition = input.length
        input.forceActiveFocus()
    }
    /// A waiting message back in the field, to change it (sent again with Enter).
    function editWaiting(id: int): void {
        const text = "" + root.chats.unqueue(root.path, id, true)
        const before = "" + Js.trim(input.text)
        input.text = before === "" ? text : before + "\n\n" + text
        root.attachAll(root.chats.takenPictures())
        input.cursorPosition = input.length
        input.forceActiveFocus()
    }
    /// The files of the agent's last turn back as they were.
    function undoChanges(): void {
        AppController.toast(root.chats.undoChanges(root.path), "info")
    }
    /// "Fork from here": a new conversation up to the message, opened.
    function forkAt(line: int): void {
        const forked = "" + root.chats.fork(root.path, line)
        if (forked === "") {
            AppController.toast(qsTr("The conversation could not be forked."), "error")
            return
        }
        AppController.toast(qsTr("Forked: the new conversation goes on by itself"), "success")
        root.open(forked, false)
    }
    /// What a prompt link brought, in sentences: its hidden characters (or that it came from a
    /// link), a prompt cut short, a page or a partner not here.
    function linkNoteText(hidden: int, capped: bool, pageMissing: string, partnerMissing: string): string {
        let note = hidden > 0
                ? qsTr("This prompt came from a link with %n hidden character(s), taken out now: they can hide instructions. Read it before you send it.", "", hidden)
                : qsTr("This prompt came from a link: read it before you send it.")
        if (capped)
            note += "\n" + qsTr("It was longer than 8,000 characters: the rest was left out.")
        if (pageMissing !== "")
            note += "\n" + qsTr("The page “%1” is not in this notebook: the conversation is about no page.").arg(pageMissing)
        if (partnerMissing !== "")
            //: %1: the partner a prompt link names, %2: the one who answers instead (the default)
            note += "\n" + qsTr("“%1” is not set up on this device: %2 answers instead.").arg(partnerMissing).arg(root.partnerName(root.newPartner))
        return note
    }
    /// The prompt link of `text` (brulion://chat: it opens a new conversation with it, never sent)
    /// to the clipboard, with who answers and the page it is about.
    function copyPromptLink(text: string, partner: string, page: string): void {
        if (Js.trim(text) === "") {
            AppController.toast(qsTr("Write the prompt first"), "info")
            return
        }
        if (tools.copyText(AppController.chatPromptLink(text, partner, page)))
            AppController.toast(qsTr("Prompt link copied: it opens a new conversation with this prompt, never sends it"), "success")
    }
    // The app leaves the front (Android may end it then without a word) and the editors are saved:
    // the field too, as its conversation's draft.
    Connections {
        target: Workspace
        function onSaveOpenEditorsRequested() { root.keepDraft() }
    }
    Connections {
        target: AppController
        // The palette's "AI: Copy prompt link": the draft being written.
        function onUiActionRequested(action: string) {
            if (action !== "chat:copyPromptLink" || !root.visible || !root.conversationShown)
                return
            root.copyPromptLink(input.text, root.path !== "" ? root.partnerHere : root.newPartner,
                                root.path === "" ? root.page : "")
        }
    }

    // ---- Pictures with the message --------------------------------------------------------------
    function attach(path: string): void {
        if (path !== "")
            root.attached = Js.uniqueStrings(Js.appendedString(root.attached, path))
    }
    function detach(path: string): void {
        root.attached = Js.withoutString(root.attached, path)
        root.chats.dropPicture(path)
    }
    function attachFiles(files: list<url>): void {
        // (A file that is no picture: picturesRefused().)
        root.attached = root.chats.addPicturesTo(root.attached, files)
    }
    /// A picture can go with a message (a file, the camera, the browser's picker).
    readonly property bool canAttach: picturePicker.available || root.chats.cameraAvailable || root.chats.browserPicker
    /// The paperclip `item` pressed: the camera's menu where there is a camera, else the file pick.
    function attachFrom(item: Item): void {
        if (root.chats.cameraAvailable)
            attachMenu.popup(item, 0, -attachMenu.implicitHeight - Theme.space1)
        else
            root.pickPictures()
    }
    /// Something to send (Stop shows with an empty field while a turn runs; written then, it waits).
    readonly property bool hasText: Js.trim(input.typedText) !== "" || root.attached.length > 0
    readonly property bool sendStops: root.busyHere && !root.hasText
    readonly property string sendLabel: root.sendStops ? qsTr("Stop (Esc)") : root.busyHere ? qsTr("Send after the answer") : qsTr("Send")
    function sendOrStop(): void {
        if (root.sendStops)
            root.chats.stop(root.path)
        else
            root.send()
    }
    /// The model picker's choice (ChatModelPicker): `agent` answers (a new conversation's partner,
    /// or this one's from now on), with `value` of its model option `option` ("" the agent only).
    function chooseModel(agent: string, option: string, value: string): void {
        if (root.path === "")
            root.newPartner = agent
        else if (agent !== root.partnerHere && root.chats.setPartner(root.path, agent))
            root.partnerHere = agent
        if (option !== "" && (root.path === "" || root.partnerHere === agent))
            root.chats.setAgentOption(root.path, agent, option, value)
        // (Back to writing, as T3 Code's picker leaves it; a touch screen keeps its keyboard down.)
        if (!Theme.touchUi)
            input.forceActiveFocus()
    }
    /// The paperclip's file pick: the browser's own picker in the browser build (its pictures
    /// come with picturesPicked), else the FilePicker.
    function pickPictures(): void {
        if (root.chats.browserPicker)
            root.picturePick = root.chats.pickPicturesInBrowser()
        else
            picturePicker.open()
    }
    /// The browser picker's pick this view waits for (0 none: another view's pick is not ours).
    property int picturePick: 0
    /// Ctrl+V: a picture on the clipboard goes with the message (text is pasted as text).
    function pastePicture(): bool {
        const stored = root.chats.addClipboardPicture()
        if (stored === "")
            return false
        root.attach(stored)
        return true
    }
    function takePhoto(): void {
        // (The field kept first: Android may end the app while the camera app is in front.)
        root.keepDraft()
        if (!root.chats.takePhoto(root.draftPath))
            AppController.toast(qsTr("No camera app on this device"), "info")
    }
    function toggleDictation(): void {
        if (root.chats.listening) {
            root.chats.stopDictation()
            return
        }
        if (root.chats.recognizing)
            return
        // The app's own recognizer without a speech model: its download first.
        if (!root.chats.dictationReady) {
            dictationSetup.open()
            return
        }
        root.dictating = root.chats.startDictation()
        if (!root.dictating)
            AppController.toast(qsTr("Dictation could not start"), "error")
    }
    /// Text while dictating (docs/UI.md "AI chat" → Dictation): the words heard so far stand in the
    /// field at the caret — [partialAt, partialAt + partialLength) — until the whole recording's
    /// text takes their place (or nothing, cancelled or failed).
    property int partialAt: -1
    property int partialLength: 0
    function dropPartial(): void {
        if (root.partialAt < 0)
            return
        const at = root.partialAt
        const end = at + root.partialLength
        root.partialAt = -1
        root.partialLength = 0
        input.remove(at, end)
        input.cursorPosition = at
    }
    function showPartial(text: string): void {
        const heard = Js.trim(text)
        if (heard === "")
            return
        root.dropPartial()
        const at = input.cursorPosition
        const before = at > 0 ? Js.charAt(input.text, at - 1) : ""
        const length = input.length
        input.insert(at, (before !== "" && before !== " " && before !== "\n" ? " " : "") + heard)
        root.partialAt = at
        const added = input.length - length
        root.partialLength = added
        input.cursorPosition = at + added
    }
    /// Esc while dictating: nothing goes into the field, the recording is thrown away.
    function cancelDictation(): void {
        if (!root.dictationBusy)
            return
        root.dropPartial()
        root.dictating = false
        root.chats.cancelDictation()
    }
    /// "1:05" of `ms`.
    function clockText(ms: int): string {
        const seconds = Math.floor(Math.max(0, ms) / 1000)
        const rest = seconds % 60
        return Math.floor(seconds / 60) + ":" + (rest < 10 ? "0" : "") + rest
    }
    Connections {
        target: root.chats
        function onPicturesRefused() {
            if (root.visible)
                AppController.toast(qsTr("Only pictures go with a message (PNG, JPEG, WebP, GIF)"), "info")
        }
        function onPicturesPicked(pick: int, paths: list<string>) {
            if (pick === 0 || pick !== root.picturePick)
                return
            const joined = Js.concatStrings(root.attached, paths)
            const unique = Js.uniqueStrings(joined)
            root.picturePick = 0
            root.attached = unique
        }
        function onPhotoTaken(draft: string, path: string) {
            if (root.draftLoaded && draft === root.draftPath)
                root.attach(path)
        }
        function onCaptureFailed(draft: string, why: string) {
            if (root.draftLoaded && draft === root.draftPath)
                AppController.toast(qsTr("No photo: %1").arg(why), "error")
        }
        function onDictationPartial(text: string) {
            if (root.dictating)
                root.showPartial(text)
        }
        function onDictated(text: string) {
            if (!root.dictating)
                return
            root.dropPartial()
            root.dictating = false
            const heard = Js.trim(text)
            if (heard === "")
                return
            // At the caret, a space between it and the words around it.
            const at = input.cursorPosition
            const before = at > 0 ? Js.charAt(input.text, at - 1) : ""
            input.insert(at, (before !== "" && before !== " " && before !== "\n" ? " " : "") + heard)
            input.forceActiveFocus()
        }
        function onDictationFailed(why: string) {
            if (!root.dictating)
                return
            root.dropPartial()
            root.dictating = false
            if (why !== "")
                AppController.toast(qsTr("Dictation: %1").arg(why), "error")
        }
    }
    FilePicker {
        id: picturePicker
        title: qsTr("Pictures for the message")
        fileMode: FilePicker.OpenFiles
        dark: Theme.dark
        colors: Theme.colors
        nameFilters: [qsTr("Pictures (*.png *.jpg *.jpeg *.webp *.gif *.bmp)")]
        onAccepted: root.attachFiles(selectedFiles)
    }

    // ---- The list's menu: rename, pin, archive, delete --------------------------------------------
    /// The conversation the list's menu is about, and its marks.
    property string menuPath
    property bool menuPinned
    property bool menuArchived
    function openRowMenu(path: string, item: Item, pinned: bool, archived: bool): void {
        root.menuPath = path
        root.menuPinned = pinned
        root.menuArchived = archived
        rowMenu.popup(item, Theme.space4, item.height)
    }
    function startRename(path: string): void {
        if (path === "")
            return
        renameField.text = root.chats.nameOf(path)
        renameDialog.path = path
        renameDialog.open()
    }
    /// Pins / unpins (`on`) the conversation, or archives / unarchives it (`archive`), with Undo.
    function mark(path: string, archive: bool, on: bool): void {
        const name = "" + root.chats.nameOf(path)
        const done = archive ? root.chats.setArchived(path, on) : root.chats.setPinned(path, on)
        if (!done) {
            AppController.toast(qsTr("The conversation could not be changed"), "error")
            return
        }
        const text = archive ? (on ? qsTr("“%1” archived").arg(name) : qsTr("“%1” back in the list").arg(name))
                             : (on ? qsTr("“%1” pinned").arg(name) : qsTr("“%1” unpinned").arg(name))
        AppController.toastUndoChatMark(text, qsTr("Undo"), path, archive ? "archived" : "pinned", on)
    }
    function rename(path: string, name: string): void {
        // (Copies, read before the rename: compiled calls take no arguments a call before may change.)
        const shown = root.path === path
        const oldTitle = "" + Workspace.pageTitle(path)
        const renamed = "" + root.chats.rename(path, name)
        if (renamed === "") {
            AppController.toast(qsTr("The conversation could not be renamed: is the name in use?"), "error")
            return
        }
        if (renamed === path)
            return
        const message = "" + qsTr("Renamed to “%1”").arg(root.chats.nameOf(renamed))
        AppController.toastUndoRename(message, qsTr("Undo"), renamed, oldTitle)
        if (shown)
            root.open(renamed, false)
    }
    function remove(path: string): void {
        const shown = root.path === path
        const trashPath = root.chats.remove(path)
        if (trashPath === "")
            return
        // (Its side chats went with it: one Undo for all.)
        AppController.toastRestore(qsTr("Conversation moved to trash"), qsTr("Undo"), root.chats.lastRemoved())
        if (shown) {
            root.path = ""
            AppController.replaceRoute({ view: root.routeView })
        }
    }
    BMenu {
        id: rowMenu
        objectName: "chatRowMenu"
        BMenuItem {
            objectName: "chatRename"
            text: qsTr("Rename…")
            iconName: "pencil"
            onTriggered: root.startRename(root.menuPath)
        }
        BMenuItem {
            objectName: "chatPin"
            visible: !root.menuArchived
            text: root.menuPinned ? qsTr("Unpin") : qsTr("Pin")
            iconName: "pin"
            onTriggered: root.mark(root.menuPath, false, !root.menuPinned)
        }
        BMenuItem {
            objectName: "chatArchive"
            text: root.menuArchived ? qsTr("Unarchive") : qsTr("Archive")
            iconName: root.menuArchived ? "inbox" : "folder-input"
            onTriggered: root.mark(root.menuPath, true, !root.menuArchived)
        }
        BMenuItem {
            objectName: "chatOpenAsPage"
            text: qsTr("Open as a page")
            iconName: "file-text"
            onTriggered: AppController.openPage(root.menuPath)
        }
        BMenuSeparator {}
        BMenuItem {
            objectName: "chatDelete"
            text: qsTr("Move to trash")
            iconName: "trash-2"
            danger: true
            onTriggered: root.remove(root.menuPath)
        }
    }
    BDialog {
        id: renameDialog
        objectName: "chatRenameDialog"
        property string path
        title: qsTr("Rename conversation")
        iconName: "pencil"
        acceptText: qsTr("Rename")
        acceptEnabled: Js.trim(renameField.typedText) !== ""
        initialFocusItem: renameField
        onAccepted: root.rename(renameDialog.path, Js.trim(renameField.typedText))
        BText {
            Layout.fillWidth: true
            text: qsTr("Its page keeps the day it began in front; links to it follow the new name.")
            variant: "muted"
            wrapMode: Text.Wrap
        }
        BTextField {
            id: renameField
            objectName: "chatRenameField"
            Layout.fillWidth: true
            placeholderText: qsTr("Name")
            onAccepted: if (renameDialog.acceptEnabled) renameDialog.accept()
        }
    }

    // Report response (a message's menu): the report of an AI's answer, or the answer only folded.
    ShellAiReportDialog {
        id: reportDialog
        onSent: (number) => root.flag(number, "reported")
        onHideChosen: (number) => root.flag(number, "hidden")
    }
    /// Report response: the dialog for the AI's message at `row` (its question offered, not added).
    function report(row: int): void {
        reportDialog.openFor("chat", messages.textAt(row), messages.questionBefore(row), root.chats.modelName(root.path),
                             row + 1, true)
    }
    /// What a message's menu chose (ChatMessageMenu.chosen) for the message at `row`: its number and
    /// line in the page, its text, the source of the drawing it was opened on.
    function messageChosen(what: string, row: int, number: int, line: int, markdown: string, source: string): void {
        if (what === "quote")
            root.quoteMessage(markdown)
        else if (what === "edit")
            root.editFromHere(line, number)
        else if (what === "fork")
            root.forkAt(line)
        else if (what === "promptLink")
            root.copyPromptLink(markdown, root.partnerHere, "")
        else if (what === "page")
            AppController.openPage(root.path, line)
        else if (what === "report")
            root.report(row)
        else if (what === "unflag")
            root.flag(row + 1, "")
        else if (what === "copy" || what === "source")
            root.copyText(what === "copy" ? markdown : source)
    }
    /// Copies `text` (a toast says so).
    function copyText(text: string): void {
        if (tools.copyText(text))
            AppController.toast(qsTr("Copied"), "success")
    }
    /// The menu of a message drawn by Atrament (ChatAtramentList's): its text read here.
    function atramentMenuChosen(what: string, row: int, number: int, line: int): void {
        const markdown = messages.textAt(row)
        root.messageChosen(what, row, number, line, markdown, "")
    }
    /// What the messages drawn by Atrament ask (views/atrament/chattranscript.h): a link followed,
    /// a flagged answer shown or folded, a sub-conversation opened, a picture opened.
    function atramentAction(action: string, args: var): void {
        // (The map through a MapHolder, every value read before any call.)
        atramentInfo.map = args
        const href = "" + AppController.routeText(atramentInfo.map, "href")
        const path = "" + AppController.routeText(atramentInfo.map, "path")
        const row = 0 + AppController.routeInt(atramentInfo.map, "row", -1)
        const revealed = AppController.routeInt(atramentInfo.map, "revealed", 0) !== 0
        if (action === "link")
            root.followLink(href)
        else if (action === "reveal")
            messages.reveal(row, revealed)
        else if (action === "open")
            root.open(path, false)
        else if (action === "picture")
            AppController.openPage(path)
    }
    MapHolder { id: atramentInfo }
    /// Opens a link of a message (a task's checkbox is no link here): a thread's link to a file of
    /// its folder in the file viewer, else the link.
    function followLink(link: string): void {
        if (Js.startsWith(link, "task:"))
            return
        if (!root.openFileLink(link))
            tools.openLink(link, root.path, false)
    }
    /// Marks the message `number` (from 1) "reported" or "hidden" ("" none) in the conversation's
    /// page; a marked one is shown folded.
    function flag(number: int, mark: string): void {
        if (!root.chats.setFlag(root.path, number, mark)) {
            AppController.toast(qsTr("The conversation could not be saved."), "error")
            return
        }
        messages.refreshNow()
        if (mark !== "")
            messages.reveal(number - 1, false)
    }
    // Dictating with the focus elsewhere (the microphone's button): Esc still throws it away.
    Shortcut {
        sequence: "Escape"
        enabled: root.dictationBusy && root.visible
        onActivated: root.cancelDictation()
    }
    // Dictation needs a speech model first: the voice notes' (Settings → AI → Speech),
    // downloaded from here.
    BDialog {
        id: dictationSetup
        objectName: "chatDictationSetup"
        title: AppController.speech.ready ? qsTr("Dictation is ready") : qsTr("Dictation needs a speech model")
        iconName: "mic"
        acceptText: AppController.speech.ready ? qsTr("Dictate") : qsTr("Close")
        showReject: AppController.speech.ready
        onAccepted: {
            if (AppController.speech.ready)
                root.toggleDictation()
        }
        BText {
            Layout.fillWidth: true
            text: AppController.speech.ready
                  ? qsTr("Press the microphone, speak, and press it again or Enter: what you said goes into the field at the caret. Esc throws it away. At most five minutes.")
                  : qsTr("Brulion makes what you say into text on this device with OpenAI's Whisper, the model voice notes use: %1 (%2) to download once, best over Wi-Fi. No sound leaves the device.").arg(AppController.speech.modelName).arg(AppController.speech.modelSize)
            variant: "muted"
            wrapMode: Text.Wrap
        }
        BText {
            objectName: "chatDictationSetupState"
            Layout.fillWidth: true
            visible: !AppController.speech.ready && text !== ""
            text: AppController.speech.checking ? qsTr("Checking the downloaded file…")
                  : AppController.speech.downloading ? qsTr("Downloading: %1").arg(AppController.speech.progressText)
                  : AppController.speech.downloadError !== "" ? qsTr("The download stopped (%1). Download again: it goes on from where it was.").arg(AppController.speech.downloadError)
                  : ""
            wrapMode: Text.Wrap
        }
        BProgressBar {
            Layout.fillWidth: true
            visible: AppController.speech.downloading
            indeterminate: AppController.speech.checking
            value: AppController.speech.progress
        }
        RowLayout {
            Layout.fillWidth: true
            visible: !AppController.speech.ready
            spacing: Theme.space2
            BButton {
                objectName: "chatDictationDownload"
                visible: !AppController.speech.downloading
                enabled: !AppController.speech.downloadingOther
                variant: "primary"
                iconName: "download"
                text: qsTr("Download")
                onClicked: AppController.speech.download()
            }
            BButton {
                visible: AppController.speech.downloading
                text: qsTr("Stop")
                onClicked: AppController.speech.cancelDownload()
            }
            BButton {
                objectName: "chatDictationSettings"
                variant: "ghost"
                iconName: "settings"
                text: qsTr("Speech settings")
                onClicked: {
                    dictationSetup.close()
                    AppController.navigate({ view: "settings", section: "ai" })
                }
            }
        }
    }

    Later {
        id: sendLater
        onTriggered: root.send()
    }
    Connections {
        target: Workspace
        enabled: root.sendWhenReady
        function onReadyChanged(): void {
            if (!Workspace.ready)
                return
            root.sendWhenReady = false
            sendLater.restart()
        }
    }
    Later {
        id: focusLater
        onTriggered: input.forceActiveFocus()
    }
    Later {
        id: toEnd
        onTriggered: {
            // A search's match: its message once it is a row, tinted a moment; else the end.
            if (root.seekLine >= 0 && messages.count === 0)
                return // (not read yet)
            const row = root.seekLine >= 0 ? messages.rowOfLine(root.seekLine) : -1
            root.seekLine = -1
            if (row >= 0) {
                root.showMessage(row)
                root.foundLine = messages.lineOf(row)
                root.following = false
                foundTimer.restart()
                return
            }
            if (!root.messagesAtrament)
                root.listToEnd() // (drawn by Atrament: its list keeps to its end itself)
        }
    }
    /// The list at its very end — its bottom margin too (positionViewAtEnd stops at the last row's
    /// end, `atYEnd` then false: the list did not count as followed).
    function listToEnd(): void {
        list.positionViewAtEnd()
        const end = list.originY + list.contentHeight + list.bottomMargin - list.height
        if (end > list.contentY)
            list.contentY = end
    }
    // "Working for 12 s": the running turn's time, asked once a second while it is shown.
    Timer {
        id: workingClock
        interval: 1000
        repeat: true
        triggeredOnStart: true
        running: root.busyHere && !root.queuedHere && root.visible
        onTriggered: root.workingSeconds = root.turn !== null ? root.turn.elapsedSeconds() : 0
        onRunningChanged: if (!workingClock.running) root.workingSeconds = root.turn !== null ? root.turn.elapsedSeconds() : 0
    }
    Timer {
        id: foundTimer
        interval: 2500
        onTriggered: root.foundLine = -1
    }

    // Alt+1…9: the list's first nine conversations; the find command's key (Ctrl+F): the search
    // field (docs/UI.md "AI chat").
    // While the AI asks (a question card): Alt+1… its options instead.
    Keys.onPressed: (event) => {
        if (event.modifiers === Qt.AltModifier && event.key >= Qt.Key_1 && event.key <= Qt.Key_9) {
            if (root.asking && event.key - Qt.Key_1 < root.questionOptions.length)
                root.answerQuestion(event.key - Qt.Key_1)
            else
                root.openRow(event.key - Qt.Key_1)
            event.accepted = true
        }
    }
    /// The question card's heading: what the agent wants, in a sentence (its first line when its
    /// details say nothing in words).
    function questionHeading(): string {
        const title = root.questionTitleEnd >= 0 ? Js.slice(root.questionText, 0, root.questionTitleEnd) : root.questionText
        if (root.questionHasDiff || root.planHere !== "" || !root.questionInWords)
            return title
        const name = root.partnerName(root.partnerHere)
        if (root.questionAction === "execute")
            return qsTr("%1 wants to run a command").arg(name)
        if (root.questionAction === "edit")
            return qsTr("%1 wants to change a file").arg(name)
        if (root.questionAction === "read")
            return qsTr("%1 wants to read a file").arg(name)
        if (root.questionAction === "fetch")
            return qsTr("%1 wants to open a web address").arg(name)
        if (root.questionAction === "search")
            return qsTr("%1 wants to search").arg(name)
        return title
    }
    /// Answers the question with its option `index`; the focus back in the field.
    function answerQuestion(index: int): void {
        if (index < 0 || index >= root.questionOptions.length)
            return
        const option = root.questionOptions[index]
        root.chats.answer(root.path, option)
        if (!Theme.touchUi)
            focusLater.restart()
    }
    Shortcut {
        sequence: ShortcutMap.sequences["page.find"] || ""
        enabled: root.visible && root.listShown && root.activeFocus
        onActivated: {
            searchField.forceActiveFocus()
            searchField.selectAll()
        }
    }
    // "Edit from here" in a thread: the files back too, if asked (editFromHere).
    BConfirmDialog {
        id: editDialog
        objectName: "chatEditFromHereDialog"
        property int line: -1
        property string checkpoint
        title: qsTr("Edit from here?")
        message: qsTr("This message and the ones after it come out of the conversation; its text comes back into the field to edit.")
        checkText: qsTr("Also put the project's files back as they were before this message")
        confirmText: qsTr("Edit from here")
        onAccepted: {
            const back = editDialog.checked
            root.rewindTo(editDialog.line)
            if (back && !root.chats.restoreCheckpoint(root.path, editDialog.checkpoint))
                AppController.toast(qsTr("The files could not be put back: the thread's folder is not on this device."), "error")
        }
    }
    Connections {
        target: root.chats
        function onCheckpointRestored(path: string, ok: bool, message: string) {
            if (path === root.path)
                AppController.toast(message, ok ? "success" : "error")
        }
    }
    // … and where the list is not shown, find in the conversation.
    Shortcut {
        sequence: ShortcutMap.sequences["page.find"] || ""
        enabled: root.visible && !root.listShown && root.path !== "" && root.activeFocus
        onActivated: root.openFind()
    }
    Connections {
        target: root.chats
        function onWritten(path: string) {
            if (path !== root.path)
                return
            // At once: the answer's message is a row before the answer being written goes.
            messages.refreshNow()
            toEnd.restart()
        }
    }
    Connections {
        target: root.turn
        function onPartialChanged() {
            if (root.liveShown && root.following)
                toEnd.restart()
        }
    }
    // A change to allow or a failure shows under the last message: in view.
    onAskingChanged: if (root.asking) toEnd.restart()
    // (A secret the agent asks for: its card, at the end.)
    readonly property bool secretHere: root.path !== "" && root.chats.secrets.pending(root.path, root.chats.secrets.serial)
    onSecretHereChanged: if (root.secretHere) toEnd.restart()
    onFailedHereChanged: if (root.failedHere) toEnd.restart()

    ChatMessageModel {
        id: messages
        workspace: Workspace
        path: root.path
        locale: DatesHelper.locale
        budget: root.chats.historyBudget
        // (A thread's answers: code spans naming its files link to them.)
        filesFolder: root.codeThread ? root.filesFolder : ""
        // (Agenci: an answer is plain reading text across the column — its tables too.)
        wideTables: root.t3Look
        palette: ({
            link: Theme.link, unresolved: Theme.linkMissing, muted: Theme.fgMuted,
            codeBackground: Theme.bgSunken, highlightBackground: Theme.mark,
            tagFg: Theme.tagFg, tagBg: Theme.tagBg,
            dueFg: Theme.chipDueFg, dueBg: Theme.chipDueBg,
            overdueFg: Theme.chipOverdueFg, overdueBg: Theme.chipOverdueBg,
            scheduledFg: Theme.chipScheduledFg, scheduledBg: Theme.chipScheduledBg,
            reminderFg: Theme.chipReminderFg, reminderBg: Theme.chipReminderBg,
            alarmFg: Theme.chipAlarmFg, alarmBg: Theme.chipAlarmBg,
            recurrenceFg: Theme.chipRecurrenceFg, recurrenceBg: Theme.chipRecurrenceBg,
            doneFg: Theme.chipDoneFg, doneBg: Theme.chipDoneBg,
            neutralFg: Theme.chipNeutralFg, neutralBg: Theme.chipNeutralBg
        })
        onCountChanged: toEnd.restart()
        onLoaded: {
            root.partnerHere = root.path !== "" ? root.chats.partnerOf(root.path) : ""
            root.forkSource = root.path !== "" ? root.chats.forkedFrom(root.path) : ""
        }
    }
    ChatListModel {
        id: conversations
        workspace: Workspace
        locale: DatesHelper.locale
    }
    PageTools {
        id: tools
        workspace: Workspace
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.bg
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0

        // ---- The conversations ---------------------------------------------------------------
        ColumnLayout {
            id: listPane
            objectName: "chatList"
            visible: root.listShown
            Layout.fillHeight: true
            Layout.fillWidth: !root.wide
            Layout.preferredWidth: root.wide ? 300 : -1
            Layout.maximumWidth: root.wide ? 300 : 100000
            spacing: 0

            RowLayout {
                Layout.fillWidth: true
                Layout.margins: Theme.space3
                spacing: Theme.space2
                BText {
                    Layout.fillWidth: true
                    text: qsTr("Conversations")
                    variant: "heading"
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
                BButton {
                    objectName: "chatNew"
                    size: "small"
                    variant: root.wide && root.path === "" ? "secondary" : "primary"
                    iconName: "plus"
                    text: qsTr("New")
                    Accessible.name: qsTr("New conversation")
                    onClicked: root.open("", true)
                }
            }

            // Search: the names and the messages (ChatListModel.query).
            BSearchField {
                id: searchField
                objectName: "chatSearch"
                Layout.fillWidth: true
                Layout.leftMargin: Theme.space3
                Layout.rightMargin: Theme.space3
                Layout.bottomMargin: Theme.space2
                visible: conversations.count > 0 || conversations.archivedCount > 0 || conversations.query !== ""
                placeholderText: qsTr("Search conversations")
                shortcut: ShortcutMap.sequences["page.find"] || ""
                onSearch: (query) => conversations.query = query
                // ↓ to the list's first row; Enter opens it.
                Keys.onDownPressed: (event) => {
                    if (conversationList.count === 0)
                        return
                    conversationList.currentIndex = 0
                    conversationList.forceActiveFocus()
                    event.accepted = true
                }
                onAccepted: if (conversations.count > 0 && conversations.query !== "") root.openRow(0)
            }

            // What the desktop app on the user's other computers is doing: followed and steered here.
            ChatComputerList {
                Layout.fillWidth: true
                Layout.bottomMargin: Theme.space2
                current: root.path
                onOpened: (path) => root.open(path, false)
            }

            ListView {
                id: conversationList
                objectName: "chatConversations"
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                model: conversations
                currentIndex: -1
                keyNavigationEnabled: true
                TouchFlick.enabled: true
                boundsBehavior: Flickable.StopAtBounds
                BRowScrollBar { list: conversationList }
                Accessible.role: Accessible.List
                Accessible.name: qsTr("Conversations")
                // F2 renames the row with the keyboard (else the conversation shown).
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_F2 && event.modifiers === Qt.NoModifier) {
                        root.startRename(conversationList.currentIndex >= 0 ? conversations.pathAt(conversationList.currentIndex) : root.path)
                        event.accepted = true
                    }
                }

                // The pinned, the others (named only under pinned ones), the archived.
                section.property: "section"
                section.criteria: ViewSection.FullString
                section.delegate: Item {
                    id: sectionItem
                    required property string section
                    readonly property bool shown: sectionItem.section !== "recent" || conversations.pinnedCount > 0
                    width: conversationList.width
                    height: sectionItem.shown ? sectionHeader.implicitHeight : 0
                    // (The list shows its section items itself: the header is what hides.)
                    BSectionHeader {
                        id: sectionHeader
                        objectName: "chatSection_" + sectionItem.section
                        visible: sectionItem.shown
                        width: parent.width
                        text: sectionItem.section === "pinned" ? qsTr("Pinned")
                            : sectionItem.section === "archived" ? qsTr("Archived") : qsTr("Recent")
                        count: sectionItem.section === "archived" ? conversations.archivedCount : -1
                        // (Found by a query: no folding.)
                        collapsible: sectionItem.section === "archived" && conversations.query === ""
                        expanded: true
                        onExpandedToggled: (open) => conversations.showArchived = open
                    }
                }
                // The archived, folded: "Archived 12" at the end opens them.
                footer: Item {
                    width: conversationList.width
                    height: archivedToggle.visible ? archivedToggle.implicitHeight + Theme.space2 : 0
                    BSectionHeader {
                        id: archivedToggle
                        objectName: "chatArchived"
                        y: Theme.space2
                        width: parent.width
                        visible: !conversations.showArchived && conversations.archivedCount > 0 && conversations.query === ""
                        text: qsTr("Archived")
                        count: conversations.archivedCount
                        collapsible: true
                        expanded: false
                        onExpandedToggled: (open) => conversations.showArchived = open
                    }
                }

                delegate: BListItem {
                    id: conversation
                    required property int index
                    required property string path
                    required property string title
                    required property string preview
                    required property string dateLabel
                    required property bool fromAi
                    required property bool running
                    required property bool queued
                    required property bool pinned
                    required property bool archived
                    required property bool asking
                    required property string question
                    required property string failure
                    required property bool unread
                    required property list<var> titleMatches
                    required property string matchText
                    required property list<var> matchMatches
                    required property int matchLine
                    /// What its second line says: a search's match, what it asks, why it failed,
                    /// else its last message.
                    readonly property string line: conversation.matchText !== "" ? conversation.matchText
                                                   : conversation.asking && conversation.question !== "" ? conversation.question
                                                   : conversation.failure !== "" ? conversation.failure
                                                   : (conversation.fromAi ? "🤖 " : "") + conversation.preview
                    objectName: "chatConversation_" + conversation.title
                    width: ListView.view.width
                    iconName: conversation.pinned && !conversation.archived ? "pin" : "message-square"
                    text: conversation.title
                    titleMarkup: conversation.titleMatches.length > 0
                                 ? TextHelper.markMatches(conversation.title, conversation.titleMatches, root.matchColor) : ""
                    subtitle: conversation.line
                    subtitleMarkup: conversation.matchText !== "" && conversation.matchMatches.length > 0
                                    ? TextHelper.markMatches(conversation.matchText, conversation.matchMatches, root.matchColor) : ""
                    subtitleColor: conversation.matchText === "" && !conversation.asking && conversation.failure !== ""
                                   ? Theme.dangerText : Theme.fgMuted
                    strong: conversation.unread
                    selected: conversation.path === root.path
                    selectionBar: true
                    trailing: Item {
                        implicitWidth: conversation.running && !conversation.asking ? runningMark.implicitWidth
                                       : Math.max(dateText.implicitWidth, badge.implicitWidth)
                        implicitHeight: Math.max(runningMark.implicitHeight, dateText.implicitHeight + badge.implicitHeight)
                        BText {
                            id: dateText
                            anchors.right: parent.right
                            anchors.top: parent.top
                            anchors.topMargin: badge.visible ? 0 : (parent.height - dateText.implicitHeight) / 2
                            visible: !conversation.running || conversation.asking
                            text: conversation.dateLabel
                            variant: "caption"
                            color: conversation.unread ? Theme.accent : Theme.fgFaint
                        }
                        // What needs the user: a question (accent), a failure (danger), an
                        // unread answer (a dot).
                        Item {
                            id: badge
                            readonly property bool marked: conversation.asking || conversation.failure !== ""
                            objectName: conversation.asking ? "chatAsking" : conversation.failure !== "" ? "chatFailed" : "chatUnread"
                            anchors.right: parent.right
                            anchors.top: dateText.bottom
                            anchors.topMargin: 2
                            visible: dateText.visible && (badge.marked || conversation.unread)
                            implicitWidth: Theme.iconSizeSm
                            implicitHeight: Theme.iconSizeSm
                            BIcon {
                                anchors.right: parent.right
                                visible: badge.marked
                                name: conversation.asking ? "circle-help" : "circle-alert"
                                size: Theme.iconSizeSm
                                color: conversation.asking ? Theme.accent : Theme.dangerText
                            }
                            Rectangle {
                                anchors.right: parent.right
                                anchors.verticalCenter: parent.verticalCenter
                                visible: !badge.marked
                                width: 8
                                height: 8
                                radius: 4
                                color: Theme.accent
                            }
                        }
                        RowLayout {
                            id: runningMark
                            anchors.verticalCenter: parent.verticalCenter
                            anchors.right: parent.right
                            visible: conversation.running && !conversation.asking
                            spacing: Theme.space1
                            BIcon {
                                visible: conversation.queued
                                name: "hourglass"
                                size: Theme.iconSizeSm
                                color: Theme.fgFaint
                            }
                            BSpinner {
                                visible: !conversation.queued
                                running: conversation.running && !conversation.queued && root.visible
                                size: Theme.iconSizeSm
                                calm: true
                            }
                        }
                    }
                    Accessible.name: conversation.title
                                     + (conversation.asking ? ", " + qsTr("needs your answer")
                                        : conversation.failure !== "" ? ", " + qsTr("failed")
                                        : conversation.running ? ", " + (conversation.queued ? qsTr("waiting for the model") : qsTr("the AI is answering"))
                                        : conversation.unread ? ", " + qsTr("unread") : "")
                                     + (conversation.line !== "" ? ", " + conversation.line : "")
                    onClicked: {
                        conversationList.currentIndex = conversation.index
                        root.openAt(conversation.path, conversation.matchLine)
                    }
                    onPressAndHold: root.openRowMenu(conversation.path, conversation, conversation.pinned, conversation.archived)
                    TapHandler {
                        // Right-click only (a finger's tap opens the conversation).
                        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad | PointerDevice.Stylus
                        acceptedButtons: Qt.RightButton
                        onTapped: root.openRowMenu(conversation.path, conversation, conversation.pinned, conversation.archived)
                    }
                }
            }

            BEmptyState {
                Layout.alignment: Qt.AlignHCenter
                Layout.bottomMargin: Theme.space8
                visible: conversations.count === 0 && conversations.archivedCount === 0 && conversations.query === ""
                         && root.computerRows.length === 0
                compact: root.wide
                iconName: "message-square"
                title: qsTr("No conversations yet")
                description: qsTr("Ask the AI about your notes, or ask it to do something in them. Each conversation is a page in the folder %1.").arg(root.chats.folder())
                actionText: root.wide ? "" : qsTr("New conversation")
                onActionTriggered: root.open("", true)
            }
            BEmptyState {
                objectName: "chatNoMatch"
                Layout.alignment: Qt.AlignHCenter
                Layout.bottomMargin: Theme.space8
                visible: conversations.count === 0 && conversations.query !== ""
                compact: true
                iconName: "search"
                title: qsTr("No conversation found")
                description: qsTr("None of the names or messages has “%1”.").arg(conversations.query)
            }
        }

        Rectangle {
            visible: root.wide
            Layout.fillHeight: true
            implicitWidth: 1
            color: Theme.borderSubtle
        }

        // ---- One conversation ----------------------------------------------------------------
        ColumnLayout {
            id: conversationPane
            objectName: "chatConversation"
            // (A narrow window: its side chat in its place.)
            visible: root.conversationShown && !(root.sideOpen && !root.sideBeside)
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0

            // What it is about, who answers, and the page it is.
            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: Theme.space3
                Layout.rightMargin: Theme.space2
                Layout.topMargin: Theme.space2
                // (Agenci: who answers and how are the composer's; only where it came from here.)
                visible: root.path !== "" && (!root.t3Look || root.forkSource !== "" || messages.page !== "")
                spacing: Theme.space2
                // The chips wrap onto another line where they do not fit (a phone), and a chip
                // wider than the whole line elides its text: chips in the row itself, at their
                // preferred widths (a layout never shrinks an item without fillWidth), pushed the
                // whole conversation — its messages, the field — past the window's right edge.
                Flow {
                    id: headerChips
                    Layout.fillWidth: true
                    Layout.alignment: Qt.AlignVCenter
                    spacing: Theme.space2
                    // (Its name is the top bar's title, the side panel's header in the panel.)
                    BChip {
                        id: partnerChip
                        objectName: "chatPartner"
                        visible: (root.choosesPartner || root.partnerHere !== "") && !root.t3Look
                        width: Math.min(implicitWidth, 200, headerChips.width)
                        iconName: "sparkles"
                        text: root.partnerName(root.partnerHere)
                        interactive: root.choosesPartner
                        outlined: false
                        Accessible.name: qsTr("Answered by %1").arg(partnerChip.text)
                        onClicked: partnerMenu.popup(partnerChip, 0, partnerChip.height)
                    }
                    // How an AI agent's questions are answered here (T3 Code's permission modes).
                    BChip {
                        id: approvalsChip
                        objectName: "chatApprovals"
                        visible: root.chats.isAgent(root.partnerHere) && !root.t3Look
                        width: Math.min(implicitWidth, headerChips.width)
                        iconName: "shield-check"
                        text: root.approvalsLabel(root.approvalsHere)
                        interactive: true
                        outlined: false
                        Accessible.name: qsTr("Approvals: %1").arg(approvalsChip.text)
                        onClicked: approvalsMenu.popup(approvalsChip, 0, approvalsChip.height)
                    }
                    BChip {
                        objectName: "chatForkSource"
                        visible: root.forkSource !== ""
                        width: Math.min(implicitWidth, 220, headerChips.width)
                        iconName: "git-branch"
                        text: qsTr("Forked from %1").arg(root.chats.nameOf(root.forkSource))
                        interactive: true
                        outlined: false
                        onClicked: root.open(root.forkSource, false)
                    }
                    BChip {
                        objectName: "chatAboutPage"
                        visible: messages.page !== ""
                        width: Math.min(implicitWidth, 220, headerChips.width)
                        iconName: "file-text"
                        text: messages.page
                        interactive: true
                        outlined: false
                        Accessible.name: qsTr("About the page %1").arg(messages.page)
                        onClicked: tools.openLink("page:" + Js.encodeURIComponent(messages.page), root.path, false)
                    }
                }
                BIconButton {
                    objectName: "chatAskAside"
                    Layout.alignment: Qt.AlignTop
                    // (Agenci: CodeView's thread menu.)
                    visible: !root.t3Look
                    label: qsTr("Ask a side question (/btw): answered beside the conversation, not in it")
                    iconName: "message-square"
                    onClicked: root.startAside()
                }
                BIconButton {
                    objectName: "chatOpenPage"
                    Layout.alignment: Qt.AlignTop
                    visible: !root.t3Look
                    label: qsTr("Open the conversation as a page")
                    iconName: "file-text"
                    onClicked: AppController.openPage(root.path)
                }
                BIconButton {
                    objectName: "chatNewHere"
                    Layout.alignment: Qt.AlignTop
                    visible: !root.listShown && !root.t3Look
                    label: qsTr("New conversation")
                    iconName: "plus"
                    onClicked: root.open("", true)
                }
            }
            // An AI agent's options (its model, mode …) and how much of its context is used.
            ChatAgentOptions {
                objectName: "chatAgentOptions"
                Layout.fillWidth: true
                Layout.leftMargin: Theme.space3
                Layout.rightMargin: Theme.space2
                Layout.topMargin: Theme.space1
                // (Agenci: in the composer's foot.)
                shown: !root.t3Look
                path: root.path
                partner: root.partnerHere
            }
            // Where it came from, and its sub-conversations: AI agents' tasks for other partners.
            ChatLineageRow {
                objectName: "chatLineage"
                Layout.fillWidth: true
                Layout.leftMargin: Theme.space3
                Layout.rightMargin: Theme.space2
                Layout.topMargin: Theme.space1
                path: root.path
                onOpened: (path) => root.open(path, false)
            }
            // Its side chats (/btw): a click opens one beside the conversation.
            Flow {
                id: sideRow
                objectName: "chatSideChats"
                Layout.fillWidth: true
                Layout.leftMargin: Theme.space3
                Layout.rightMargin: Theme.space2
                Layout.topMargin: Theme.space1
                visible: root.sideChats.length > 0
                spacing: Theme.space1
                BText {
                    height: Theme.touchUi ? Math.max(24, Theme.touchTarget) : 20
                    verticalAlignment: Text.AlignVCenter
                    text: qsTr("Side chats:")
                    variant: "faint"
                    font.pixelSize: Theme.textSm
                }
                Repeater {
                    model: root.sideChats
                    delegate: BChip {
                        id: sideChip
                        required property var modelData
                        readonly property string sidePath: AppController.routeText(sideChip.modelData, "path")
                        readonly property string sideState: AppController.routeText(sideChip.modelData, "state")
                        objectName: "chatSideChat"
                        width: Math.min(implicitWidth, 240, sideRow.width)
                        size: "small"
                        interactive: true
                        outlined: true
                        selected: sideChip.sidePath === root.sidePath
                        iconName: sideChip.sideState === "running" ? "refresh-cw" : sideChip.sideState === "queued" ? "hourglass"
                                  : sideChip.sideState === "asking" ? "circle-help" : sideChip.sideState === "failed" ? "circle-alert"
                                  : "message-square"
                        variant: sideChip.sideState === "failed" ? "overdue" : "neutral"
                        text: AppController.routeText(sideChip.modelData, "name")
                        Accessible.name: qsTr("Side chat %1").arg(sideChip.text)
                        onClicked: root.openSide(sideChip.sidePath)
                    }
                }
            }
            // Who answers and with which model (the composer's in Agenci).
            ChatModelPicker {
                id: modelPicker
                path: root.path
                partner: root.path !== "" ? root.partnerHere : root.newPartner
                partners: root.partners
                onChosen: (agent, option, value) => root.chooseModel(agent, option, value)
            }
            BMenu {
                id: approvalsMenu
                objectName: "chatApprovalsMenu"
                BMenuItem {
                    objectName: "chatApprovalsAsk"
                    text: root.approvalsLabel("ask")
                    hint: qsTr("each change and command waits for your answer")
                    iconName: root.approvalsHere === "ask" ? "check" : ""
                    onTriggered: root.chats.setApprovals(root.path, "ask")
                }
                BMenuItem {
                    objectName: "chatApprovalsEdits"
                    text: root.approvalsLabel("edits")
                    hint: qsTr("changes of notes go by themselves; commands ask")
                    iconName: root.approvalsHere === "edits" ? "check" : ""
                    onTriggered: root.chats.setApprovals(root.path, "edits")
                }
                BMenuItem {
                    objectName: "chatApprovalsAll"
                    text: root.approvalsLabel("all")
                    hint: qsTr("nothing asks but a plan and a sign-in")
                    iconName: root.approvalsHere === "all" ? "check" : ""
                    onTriggered: root.chats.setApprovals(root.path, "all")
                }
            }
            BMenu {
                id: partnerMenu
                objectName: "chatPartnerMenu"
                Instantiator {
                    model: root.partners
                    delegate: BMenuItem {
                        id: partnerItem
                        required property var modelData
                        readonly property string partnerId: AppController.routeText(partnerItem.modelData, "id")
                        objectName: "chatPartnerItem"
                        text: AppController.routeText(partnerItem.modelData, "label")
                        hint: AppController.routeText(partnerItem.modelData, "extension")
                        iconName: partnerItem.partnerId === (root.path !== "" ? root.partnerHere : root.newPartner) ? "check" : ""
                        onTriggered: {
                            if (root.path === "") {
                                root.newPartner = partnerItem.partnerId
                            } else if (root.chats.setPartner(root.path, partnerItem.partnerId)) {
                                root.partnerHere = partnerItem.partnerId
                            }
                        }
                    }
                    onObjectAdded: (index, object) => partnerMenu.insertItem(index, object as Item)
                    onObjectRemoved: (index, object) => partnerMenu.removeItem(object as Item)
                }
            }

            // Find in the conversation (Ctrl+F; root.openFind): the field, which match of how many,
            // older / newer, close.
            RowLayout {
                objectName: "chatFind"
                Layout.fillWidth: true
                Layout.leftMargin: Theme.space3
                Layout.rightMargin: Theme.space3
                Layout.topMargin: Theme.space1
                visible: root.findOpen
                spacing: Theme.space2
                BSearchField {
                    id: findField
                    objectName: "chatFindField"
                    Layout.fillWidth: true
                    Layout.maximumWidth: 420
                    placeholderText: qsTr("Find in the conversation")
                    onSearch: (query) => root.runFind(query)
                    onEscapePressed: root.closeFind()
                    Keys.onPressed: (event) => {
                        if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && (event.modifiers & Qt.ShiftModifier)) {
                            root.stepFind(1)
                            event.accepted = true
                        }
                    }
                }
                BText {
                    objectName: "chatFindCount"
                    visible: root.findQuery !== ""
                    text: root.findRows.length === 0 ? qsTr("No matches")
                                                     : qsTr("%1 of %2").arg(root.findRows.length - root.findIndex).arg(root.findRows.length)
                    variant: "caption"
                    color: Theme.fgMuted
                }
                BIconButton {
                    objectName: "chatFindOlder"
                    iconName: "chevron-up"
                    label: qsTr("Older match")
                    enabled: root.findRows.length > 0
                    onClicked: root.stepFind(-1)
                }
                BIconButton {
                    objectName: "chatFindNewer"
                    iconName: "chevron-down"
                    label: qsTr("Newer match")
                    enabled: root.findRows.length > 0
                    onClicked: root.stepFind(1)
                }
                BIconButton {
                    objectName: "chatFindClose"
                    iconName: "x"
                    label: qsTr("Close find")
                    onClicked: root.closeFind()
                }
                Item {
                    Layout.fillWidth: true
                }
            }

            Item {
                id: threadArea
                Layout.fillWidth: true
                Layout.fillHeight: true
                // (The approval card is over it: never cut by the composer under it.)
                Layout.minimumHeight: questionCard.visible ? questionCard.height + Theme.space1 : 0

                // Dev: the self-test of the messages drawn by Atrament (ctest tst_views_qml_atrament_chat),
                // loaded from its file in developer builds only.
                Loader {
                    id: atramentSelfTest
                    // (The chat view's: not Code mode's thread, made hidden beside it.)
                    active: DevTools.editorScript === "chat-atrament-selftest" && atramentMessages.item !== null && !root.codeThread
                    onActiveChanged: {
                        if (!atramentSelfTest.active)
                            return
                        root.selfTestValues = { chatView: root, model: messages, list: atramentMessages.item }
                        atramentSelfTest.setSource(Qt.resolvedUrl("../dev/ChatAtramentSelfTest.qml"), root.selfTestValues)
                    }
                }
                // Drawn by Atrament (messagesAtrament): loaded by file name — it exists only where
                // Atrament is built; it makes the list's footer itself (chatFooter, placed under the
                // messages), the ListView below stays without rows or footer.
                Loader {
                    id: atramentMessages
                    anchors.fill: parent
                    // (The approval card over the area's foot: the messages end above it.)
                    anchors.bottomMargin: questionCard.visible ? questionCard.height + Theme.space2 : 0
                    active: root.messagesAtrament
                    source: active ? "ChatAtramentList.qml" : ""
                    onLoaded: {
                        QmlCall.set(atramentMessages.item, "chatView", root)
                        QmlCall.set(atramentMessages.item, "viewModel", messages)
                        QmlCall.set(atramentMessages.item, "footerComponent", chatFooter)
                    }
                    Binding {
                        target: atramentMessages.item
                        property: "conversation"
                        value: root.path
                        when: atramentMessages.item !== null
                    }
                    Binding {
                        target: atramentMessages.item
                        property: "filesFolder"
                        value: root.codeThread ? root.filesFolder : ""
                        when: atramentMessages.item !== null
                    }
                    Binding {
                        target: atramentMessages.item
                        property: "foundLine"
                        value: root.foundLine
                        when: atramentMessages.item !== null
                    }
                    Binding {
                        target: atramentMessages.item
                        property: "notSent"
                        value: root.notSentWords
                        when: atramentMessages.item !== null
                    }
                }
                ListView {
                    id: list
                    objectName: "chatMessages"
                    anchors.fill: parent
                    visible: !atramentMessages.active
                    clip: true
                    model: root.messagesAtrament ? null : messages
                    // (Agenci: the turns apart — a user's message, the answer under it.)
                    spacing: root.t3Look ? Theme.space5 : Theme.space2
                    // (A short thread starts at the top, as T3 Code's; the approval card follows its
                    // last row — UX benchmark round 6: anchored at the foot, the judges read the top
                    // as empty, and a growing answer ran under the composer while the foot moved.)
                    topMargin: root.t3Look ? Theme.space5 : Theme.space3
                    // (Room for the approval card over the area's foot: the last row above it.)
                    bottomMargin: questionCard.visible ? questionCard.height + Theme.space1 + Theme.space2 : Theme.space3
                    // (Agenci: one centred column, as wide as the composer under it.)
                    leftMargin: root.t3Look ? Math.max(Theme.narrow ? Theme.space3 : Theme.space5, Math.floor((list.width - root.columnWidth) / 2))
                                            : Theme.narrow ? Theme.space3 : Theme.space5
                    rightMargin: list.leftMargin
                    // (A wider margin leaves the content where it was — Flickable keeps contentX in
                    // bounds only when it narrows: made wide from a narrow start the column sat off
                    // centre, left of the composer under it.)
                    onLeftMarginChanged: if (list.contentX !== -list.leftMargin) list.contentX = -list.leftMargin
                    TouchFlick.enabled: true
                    boundsBehavior: Flickable.StopAtBounds
                    BRowScrollBar { list: list }
                    Accessible.role: Accessible.List
                    Accessible.name: root.title
                    // (Shorter — the terminal opened under it, a card on the composer —: still at its
                    // end while it followed it; atYEnd is already false then. UX benchmark round 5:
                    // the terminal pushed the answer out of view.)
                    onHeightChanged: if (root.following || list.atYEnd) toEnd.restart()
                    // (Its rows laid out later than its first move to the end — their text's height
                    // known once wrapped —: still at the end while it follows.)
                    onContentHeightChanged: if (root.following && !list.moving && root.seekLine < 0) toEnd.restart()
                    onMovementEnded: root.following = list.atYEnd
                    // (The approval card came or grew over the area's foot: the end above it.)
                    onBottomMarginChanged: if (root.following && root.seekLine < 0) toEnd.restart()

                    delegate: Item {
                        id: message
                        required property int index
                        required property string sender
                        required property string messageHtml
                        required property string markdown
                        required property int line
                        required property string time
                        required property string day
                        required property list<url> pictures
                        required property list<string> picturePaths
                        required property bool sent
                        required property bool firstSent
                        required property string flag
                        required property bool revealed
                        /// Its parts when it has a drawing (ChatSegments), else [] (its rich text).
                        required property list<var> segments
                        /// It woke the conversation for this sub-conversation ("" none) — the app's message.
                        required property string wakeFrom
                        required property string wakeName
                        /// Its number in the page (from 1): its work log (WorkspaceChats.workLog).
                        required property int number
                        readonly property bool mine: message.sender === "user"
                        readonly property var workLog: message.mine || root.path === "" ? root.noMap
                                                       : root.chats.workLog(root.path, message.number, root.chats.workLogSerial)
                        readonly property list<var> workTools: AppController.routeList(message.workLog, "tools")
                        readonly property list<var> workPlan: AppController.routeList(message.workLog, "plan")
                        /// The user reported or hid it: a line in its place until it is opened.
                        readonly property bool folded: message.flag !== "" && !message.revealed
                        readonly property bool inParts: message.segments.length > 0
                        property string hoveredLink
                        property point linkPoint
                        /// The source of the drawing the menu was opened on ("" none: Copy source hidden).
                        property string menuSource
                        /// A finger selects its text ("Select text" of its menu on a touch screen):
                        /// handles at the selection's ends, a bar to copy it, the list held still.
                        property bool selecting: false
                        /// The pointer is over its text (an I-beam: it can be selected).
                        property bool overText: false
                        readonly property real maxWidth: root.t3Look ? (message.mine ? message.width * 0.85 : message.width)
                                                                     : Math.min(message.width * (message.mine ? 0.82 : 0.92), 720)
                        /// Agenci: the agent's answer is reading text without a bubble (DESIGN.md
                        /// "Messages"), flush with the column; the user's a Layer 3 bubble.
                        readonly property bool plain: root.t3Look && !message.mine
                        readonly property real padX: message.plain ? 0 : Theme.space3
                        readonly property real picturesWidth: message.pictures.length > 0 ? Math.min(message.maxWidth - 2 * Theme.space3, 280) : 0
                        width: ListView.view.width - ListView.view.leftMargin - ListView.view.rightMargin
                        height: messageColumn.height

                        /// The link at `pos` of the bubble's row (its handlers' points: under the day's
                        /// line) — "" none.
                        function linkAt(pos: point): string {
                            if (message.inParts) {
                                message.linkPoint = parts.mapFromItem(bubbleRow, pos.x, pos.y)
                                return parts.linkAt(message.linkPoint.x, message.linkPoint.y)
                            }
                            message.linkPoint = body.mapFromItem(bubbleRow, pos.x, pos.y)
                            return body.linkAt(message.linkPoint.x, message.linkPoint.y)
                        }
                        /// The menu at `pos` of the bubble's row: Copy source on a drawing.
                        function openMenu(pos: point): void {
                            const x = pos.x
                            const y = pos.y
                            message.menuSource = ""
                            if (message.inParts) {
                                message.linkPoint = parts.mapFromItem(bubbleRow, x, y)
                                message.menuSource = parts.drawingSourceAt(message.linkPoint.x, message.linkPoint.y)
                            }
                            messageMenu.popup()
                        }
                        function trackLink(pos: point): void {
                            const px = pos.x
                            const py = pos.y
                            const link = message.linkAt(pos)
                            const h = Js.startsWith(link, "task:") ? "" : link
                            if (h !== message.hoveredLink)
                                message.hoveredLink = h
                            const local = message.inParts ? parts.mapFromItem(bubbleRow, px, py)
                                                          : body.mapFromItem(bubbleRow, px, py)
                            const textWidth = message.inParts ? parts.width : body.width
                            const textHeight = message.inParts ? parts.height : body.height
                            message.overText = local.x >= 0 && local.y >= 0 && local.x < textWidth && local.y < textHeight
                        }
                        /// Opens a link of its text (ChatView's followLink).
                        function followLink(link: string): void {
                            root.followLink(link)
                        }
                        /// What its menu chose: its selection copied, a finger's selection begun here,
                        /// the rest ChatView's.
                        function menuChosen(what: string): void {
                            if (what === "copy" && body.copySelection()) {
                                AppController.toast(qsTr("Copied"), "success")
                                return
                            }
                            if (what === "select") {
                                message.selecting = true
                                body.selectAll()
                                return
                            }
                            root.messageChosen(what, message.index, message.number, message.line, message.markdown,
                                               message.menuSource)
                        }
                        /// Ends the finger's selection.
                        function endSelecting(): void {
                            body.deselect()
                            message.selecting = false
                        }

                        Column {
                            id: messageColumn
                            width: parent.width
                            spacing: Theme.space1

                            // The day, above its first message.
                            BText {
                                objectName: "chatDay"
                                width: parent.width
                                visible: message.day !== ""
                                topPadding: message.index > 0 ? Theme.space2 : 0
                                bottomPadding: Theme.space1
                                horizontalAlignment: Text.AlignHCenter
                                text: message.day
                                variant: "caption"
                                color: Theme.fgFaint
                                font.weight: Font.DemiBold
                            }
                            // The model does not get the messages above (they do not fit it).
                            RowLayout {
                                objectName: "chatNotSent"
                                width: parent.width
                                visible: message.firstSent
                                spacing: Theme.space2
                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: 1
                                    color: Theme.border
                                }
                                BText {
                                    Layout.maximumWidth: message.width * 0.8
                                    horizontalAlignment: Text.AlignHCenter
                                    text: root.notSentWords
                                    variant: "caption"
                                    color: Theme.fgMuted
                                    wrapMode: Text.Wrap
                                }
                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: 1
                                    color: Theme.border
                                }
                            }

                            // An answer the user reported or hid (Report response): a line in its
                            // place, Show opens it (Fold folds it again).
                            RowLayout {
                                objectName: "chatFlagged"
                                width: parent.width
                                visible: message.flag !== ""
                                spacing: Theme.space2
                                BIcon {
                                    Layout.leftMargin: Theme.space3
                                    name: message.flag === "reported" ? "flag" : "eye-off"
                                    size: Theme.iconSizeSm
                                    color: Theme.fgMuted
                                }
                                BText {
                                    objectName: "chatFlaggedText"
                                    text: message.flag === "reported" ? qsTr("Reported response") : qsTr("Hidden response")
                                    variant: "caption"
                                    color: Theme.fgMuted
                                }
                                BButton {
                                    objectName: "chatFlaggedToggle"
                                    text: message.revealed ? qsTr("Fold") : qsTr("Show")
                                    variant: "ghost"
                                    size: "small"
                                    onClicked: messages.reveal(message.index, !message.revealed)
                                }
                                Item {
                                    Layout.fillWidth: true
                                }
                            }

                            // A sub-conversation's end woke the conversation: from the app, not the user.
                            Item {
                                objectName: "chatWakeHeader"
                                width: parent.width
                                height: wakeLine.implicitHeight
                                visible: message.wakeFrom !== ""
                                Row {
                                    id: wakeLine
                                    anchors.right: parent.right
                                    spacing: Theme.space1
                                    BIcon {
                                        anchors.verticalCenter: parent.verticalCenter
                                        name: "corner-down-left"
                                        size: Theme.iconSizeSm
                                        color: Theme.fgMuted
                                    }
                                    BText {
                                        objectName: "chatWakeHeaderText"
                                        text: qsTr("From a sub-conversation: %1").arg(message.wakeName)
                                        variant: "caption"
                                        color: Theme.fgMuted
                                        font.weight: Font.DemiBold
                                        TapHandler {
                                            onTapped: root.open(message.wakeFrom, false)
                                        }
                                        HoverHandler {
                                            enabled: !Theme.touchUi
                                            cursorShape: Qt.PointingHandCursor
                                        }
                                    }
                                }
                            }

                            // What the AI agent did for this answer, folded (T3 Code's "Worked for …"):
                            // its tool calls and plan as they ended, kept on this device
                            // (WorkspaceChats.workLog); a tap on the line opens them.
                            Loader {
                                width: root.t3Look ? parent.width : Math.min(parent.width, 640)
                                active: message.workTools.length > 0 || message.workPlan.length > 0
                                visible: active
                                sourceComponent: ChatActivity {
                                    objectName: "chatWorkLog"
                                    tools: message.workTools
                                    plan: message.workPlan
                                    seconds: AppController.routeInt(message.workLog, "seconds", 0)
                                    finished: true
                                    // (A thread's: the files of its calls open in Code mode's viewer.)
                                    filesFolder: root.codeThread ? root.filesFolder : ""
                                    onFileActivated: (path) => root.fileLinkActivated(path, 0)
                                }
                            }

                            Item {
                                id: bubbleRow
                                width: parent.width
                                height: bubble.height
                                visible: !message.folded

                                Rectangle {
                                    id: bubble
                                    objectName: message.mine ? "chatMessageUser" : "chatMessageAi"
                                    x: message.mine ? parent.width - width : 0
                                    width: message.plain ? parent.width
                                                         : Math.min(message.maxWidth, Math.max(body.visible ? body.implicitWidth : 0, message.inParts ? parts.naturalWidth : 0,
                                                                                               message.picturesWidth, 24) + 2 * Theme.space3)
                                    height: bubbleColumn.height + 2 * Theme.space2 + 2
                                    radius: root.t3Look ? Theme.radiusLg : Theme.radiusXl
                                    // (Agenci: the user's in Layer 3 at night, coral at 10 % on paper — DESIGN.md "Messages".)
                                    color: message.plain ? "transparent" : message.mine && root.t3Look && Theme.dark ? Theme.bgElevated
                                           : message.mine ? Theme.accentBg : Theme.bgElevated
                                    // (A search's match, a moment: the accent's border.)
                                    border.color: message.line === root.foundLine ? Theme.accent
                                                  : message.mine || message.plain ? "transparent" : Theme.borderSubtle
                                    border.width: message.line === root.foundLine ? 2 : 1
                                    opacity: message.sent ? 1 : 0.6
                                    Accessible.role: Accessible.StaticText
                                    Accessible.name: (message.mine ? qsTr("You") : qsTr("AI")) + (message.time !== "" ? " " + message.time : "") + ": " + message.markdown

                                    Column {
                                        id: bubbleColumn
                                        x: message.padX
                                        y: Theme.space2 + 1
                                        width: bubble.width - 2 * message.padX
                                        spacing: Theme.space2
                                        // Its pictures (a tap opens one).
                                        Flow {
                                            width: parent.width
                                            visible: message.pictures.length > 0
                                            spacing: Theme.space1
                                            Repeater {
                                                model: message.pictures.length
                                                delegate: Image {
                                                    id: picture
                                                    required property int index
                                                    objectName: "chatPicture"
                                                    width: message.pictures.length === 1 ? message.picturesWidth : (message.picturesWidth - Theme.space1) / 2
                                                    height: Math.min(width * 0.75, picture.implicitHeight > 0 && picture.implicitWidth > 0 ? width * picture.implicitHeight / picture.implicitWidth : width * 0.75)
                                                    source: message.pictures[picture.index]
                                                    sourceSize.width: 560
                                                    fillMode: Image.PreserveAspectCrop
                                                    asynchronous: true
                                                    cache: true
                                                    smooth: true
                                                    Accessible.role: Accessible.Graphic
                                                    Accessible.name: qsTr("Picture %1").arg(message.picturePaths[picture.index])
                                                    TapHandler {
                                                        onTapped: AppController.openPage(message.picturePaths[picture.index])
                                                    }
                                                }
                                            }
                                        }
                                        BRichText {
                                            id: body
                                            objectName: "chatMessageText"
                                            measured: true // (the bubble is as wide as its text)
                                            selectable: true
                                            touchSelecting: message.selecting
                                            // (A click on a link of the text the mouse selects in.)
                                            onLinkActivated: (link) => message.followLink(link)
                                            width: parent.width
                                            visible: message.messageHtml !== "" && !message.inParts
                                            html: message.inParts ? "" : message.messageHtml
                                            hoveredLink: message.hoveredLink
                                            font.family: root.readingFont
                                            font.pixelSize: root.readingSize
                                            color: Theme.fg
                                        }
                                        // A message with a chart, a diagram or a formula: its parts.
                                        ChatSegments {
                                            id: parts
                                            objectName: "chatSegments"
                                            width: parent.width
                                            visible: message.inParts
                                            segments: message.segments
                                            hoveredLink: message.hoveredLink
                                            english: DatesHelper.locale === "en"
                                            selectable: true
                                            fontFamily: root.readingFont
                                            fontPixelSize: root.readingSize
                                            onLinkActivated: (link) => message.followLink(link)
                                        }
                                    }
                                }

                                HoverHandler {
                                    id: hover
                                    enabled: !Theme.touchUi
                                    cursorShape: message.hoveredLink !== "" ? Qt.PointingHandCursor
                                                 : message.overText ? Qt.IBeamCursor : Qt.ArrowCursor
                                    onPointChanged: message.trackLink(hover.point.position)
                                    onHoveredChanged: if (!hovered) message.hoveredLink = ""
                                }
                                TapHandler {
                                    id: leftTap
                                    acceptedButtons: Qt.LeftButton
                                    // With the mouse no grab of its own on the press: the text's
                                    // selection takes the drag, which ends the tap (its link a click
                                    // on the text follows: followLink()). Not while a finger selects.
                                    gesturePolicy: Theme.touchUi ? TapHandler.ReleaseWithinBounds : TapHandler.DragThreshold
                                    enabled: !message.selecting
                                    onTapped: (eventPoint, button) => {
                                        const at = eventPoint.position
                                        const link = message.linkAt(at)
                                        if (link !== "")
                                            message.followLink(link)
                                        else if (message.inParts)
                                            parts.openAt(message.linkPoint.x, message.linkPoint.y) // (a drawing opens large)
                                    }
                                    onLongPressed: message.openMenu(leftTap.point.position)
                                }
                                TapHandler {
                                    acceptedButtons: Qt.RightButton
                                    // (A finger has no buttons: it would open the menu on every tap.)
                                    acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad | PointerDevice.Stylus
                                    onTapped: (eventPoint, button) => message.openMenu(eventPoint.position)
                                }
                                ChatMessageMenu {
                                    id: messageMenu
                                    mine: message.mine
                                    flag: message.flag
                                    selectedText: body.selectedText
                                    canSelect: Theme.touchUi && !message.inParts && message.messageHtml !== ""
                                    source: message.menuSource
                                    onChosen: (what) => message.menuChosen(what)
                                }
                            }

                            // A finger's selection: copy it, all of it, or done.
                            Row {
                                objectName: "chatSelectionBar"
                                x: message.mine ? parent.width - width : 0
                                visible: message.selecting
                                spacing: Theme.space1
                                BButton {
                                    objectName: "chatSelectionCopy"
                                    text: qsTr("Copy")
                                    iconName: "copy"
                                    size: "small"
                                    enabled: body.selectedText !== ""
                                    onClicked: {
                                        if (body.copySelection())
                                            AppController.toast(qsTr("Copied"), "success")
                                        message.endSelecting()
                                    }
                                }
                                BButton {
                                    objectName: "chatSelectionAll"
                                    text: qsTr("Select all")
                                    variant: "ghost"
                                    size: "small"
                                    onClicked: body.selectAll()
                                }
                                BButton {
                                    objectName: "chatSelectionDone"
                                    text: qsTr("Done")
                                    variant: "ghost"
                                    size: "small"
                                    onClicked: message.endSelecting()
                                }
                            }

                            // When it was written (Agenci: in meta, shown while the pointer is
                            // over the message — its room kept, nothing moves).
                            BText {
                                objectName: "chatTime"
                                width: parent.width
                                visible: message.time !== ""
                                opacity: !root.t3Look || Theme.touchUi || hover.hovered ? 1 : 0
                                horizontalAlignment: message.mine ? Text.AlignRight : Text.AlignLeft
                                leftPadding: message.mine ? 0 : message.padX
                                rightPadding: message.mine ? Theme.space3 : 0
                                text: message.time
                                variant: "caption"
                                color: Theme.fgFaint
                                font.family: root.t3Look ? Theme.fontMono : Theme.fontUi
                            }
                        }
                    }

                    footer: root.messagesAtrament ? null : chatFooter
                }
                // The list's footer: the turn's changes, the answer being written, the status, the
                // cards, a held turn, the waiting messages — the ListView's, or put under the messages
                // drawn by Atrament (ChatAtramentList's `footer`: AtramentView places it).
                Component {
                    id: chatFooter
                    Item {
                        width: root.footerWidth
                        height: footerColumn.implicitHeight + (footerColumn.implicitHeight > 0 ? Theme.space2 : 0)
                        // (What the AI does grows the end: kept in view while the list follows it.)
                        onHeightChanged: if (root.following && root.busyHere) toEnd.restart()
                        ColumnLayout {
                            id: footerColumn
                            y: Theme.space2
                            width: parent.width
                            spacing: Theme.space2

                            // The files the agent's last turn changed, with Undo (T3 Code's turn diff).
                            ChatChanges {
                                objectName: "chatChanges"
                                Layout.fillWidth: true
                                Layout.maximumWidth: 640
                                visible: root.changesHere.length > 0
                                changes: root.changesHere
                                onOpenFile: (file) => AppController.openPage(file)
                                onUndo: root.undoChanges()
                                onDismiss: root.chats.forgetChanges(root.path)
                            }

                            // What the AI does while it works (above the answer as it is written, where
                            // its work log stays once it answered): "Working for 12 s", the plan as it
                            // goes, the calls that ended folded, the running one open.
                            ChatActivity {
                                id: activity
                                objectName: "chatActivity"
                                Layout.fillWidth: true
                                Layout.maximumWidth: root.t3Look ? footerColumn.width : 640
                                working: root.busyHere && !root.queuedHere
                                seconds: root.workingSeconds
                                status: root.busyHere ? root.turn.status : ""
                                // (No spinner's frames while the words come: they show it, and the
                                // model on the device needs the processor.)
                                animate: !live.writing
                                writing: live.writing
                                tools: root.busyHere && !root.queuedHere ? root.turn.tools : root.noVars
                                plan: root.busyHere && !root.queuedHere ? root.turn.plan : root.noVars
                                waiting: root.asking
                                filesFolder: root.codeThread ? root.filesFolder : ""
                                onFileActivated: (path) => root.fileLinkActivated(path, 0)
                            }

                            // The answer as the model writes it — above it, what the model thinks.
                            Rectangle {
                                id: live
                                objectName: "chatLive"
                                readonly property bool writing: root.liveShown && root.turn.partial !== ""
                                readonly property bool thinking: root.liveShown && root.turn.thoughts !== ""
                                readonly property real maxWidth: root.t3Look ? footerColumn.width : Math.min(footerColumn.width * 0.92, 720)
                                /// Agenci: reading text as the answers above it, no bubble.
                                readonly property real padX: root.t3Look ? 0 : Theme.space3
                                /// Its finished blocks in parts when one is a drawing (ChatSegments), else [].
                                readonly property list<var> settledParts: live.writing && root.turn.partialSettled !== ""
                                                                          ? messages.segments(root.turn.partialSettled) : root.noVars
                                visible: root.liveShown
                                Layout.preferredWidth: root.t3Look ? live.maxWidth
                                                                   : Math.min(live.maxWidth, Math.max(live.writing ? Math.max(liveSettled.implicitWidth, liveParts.visible ? liveParts.naturalWidth : 0,
                                                                                                                              liveTail.implicitWidth, liveTailAfter.implicitWidth,
                                                                                                                              liveCode.visible ? liveCode.naturalWidth : 0) : 0,
                                                                                                      live.thinking ? (root.thoughtsOpen ? liveThoughts.implicitWidth : thoughtsHeader.implicitWidth) : 0, 24) + 2 * Theme.space3)
                                implicitHeight: liveColumn.implicitHeight + 2 * Theme.space2 + 2
                                radius: Theme.radiusXl
                                color: root.t3Look ? "transparent" : Theme.bgElevated
                                border.color: root.t3Look ? "transparent" : Theme.borderSubtle
                                Accessible.role: Accessible.StaticText
                                Accessible.name: live.writing ? qsTr("AI") + ": " + root.turn.partial : qsTr("The AI thinks: %1").arg(root.liveShown ? root.turn.thoughts : "")

                                Column {
                                    id: liveColumn
                                    x: live.padX
                                    y: Theme.space2 + 1
                                    width: live.width - 2 * live.padX
                                    spacing: Theme.space2

                                    // What the model thinks, collapsed to a line of its end; a tap
                                    // opens all of it.
                                    Item {
                                        id: thoughtsHeader
                                        objectName: "chatThoughtsToggle"
                                        width: parent.width
                                        visible: live.thinking
                                        implicitWidth: thoughtsRow.implicitWidth
                                        implicitHeight: thoughtsRow.implicitHeight
                                        height: thoughtsRow.implicitHeight
                                        Accessible.role: Accessible.Button
                                        Accessible.name: root.thoughtsOpen ? qsTr("Hide the AI's thoughts") : qsTr("Show the AI's thoughts")
                                        RowLayout {
                                            id: thoughtsRow
                                            width: parent.width
                                            spacing: Theme.space1
                                            BIcon {
                                                name: root.thoughtsOpen ? "chevron-down" : "chevron-right"
                                                size: Theme.iconSizeSm
                                                color: Theme.fgMuted
                                            }
                                            BText {
                                                text: live.writing ? qsTr("Thoughts") : qsTr("Thinking…")
                                                variant: "caption"
                                                color: Theme.fgMuted
                                                font.weight: Font.DemiBold
                                                // (A step over Label size, as the turn's other meta —
                                                // UX benchmark round 7: "the 'Thoughts' line small grey".)
                                                font.pixelSize: Theme.textMargin
                                            }
                                            BText {
                                                id: thoughtsLine
                                                objectName: "chatThoughts"
                                                Layout.fillWidth: true
                                                visible: !root.thoughtsOpen
                                                // Plain text: the model's own words, never markup.
                                                text: root.liveShown ? root.turn.thoughts : ""
                                                mutabilityGroup: Item.DynamicMutabilityGroup
                                                textFormat: Text.PlainText
                                                // (Upright fgMuted at textSm — DESIGN.md "The State Label
                                                // Rule"; UX benchmark round 3: "small italic grey".)
                                                variant: "caption"
                                                font.pixelSize: Theme.textMargin
                                                // (Cut at its end, as any line: round 4 read
                                                // "…eps its units" as broken.)
                                                elide: Text.ElideRight
                                                maximumLineCount: 1
                                            }
                                        }
                                        TapHandler {
                                            onTapped: root.thoughtsOpen = !root.thoughtsOpen
                                        }
                                    }
                                    BText {
                                        id: liveThoughts
                                        objectName: "chatThoughtsAll"
                                        width: parent.width
                                        visible: live.thinking && root.thoughtsOpen
                                        text: live.thinking && root.thoughtsOpen ? root.turn.allThoughts : ""
                                        mutabilityGroup: Item.DynamicMutabilityGroup
                                        textFormat: Text.PlainText
                                        variant: "muted"
                                        wrapMode: Text.Wrap
                                    }

                                    // Its finished blocks, rendered when one is finished; the block
                                    // being written, rendered at every change — alone (the docs'
                                    // "Calculating text layouts can be a slow operation"), and kept
                                    // out of the others' batches (Item.DynamicMutabilityGroup).
                                    Column {
                                        id: liveBody
                                        objectName: "chatPartial"
                                        width: parent.width
                                        visible: live.writing
                                        spacing: 10 // (a paragraph's gap, as renderMessage's; hidden parts take none)
                                        BRichText {
                                            id: liveSettled
                                            measured: true // (the bubble is as wide as its text)
                                            objectName: "chatPartialSettled"
                                            width: parent.width
                                            visible: liveSettled.html !== ""
                                            html: live.writing && root.turn.partialSettled !== "" && live.settledParts.length === 0
                                                  ? messages.render(root.turn.partialSettled) : ""
                                            font.family: root.readingFont
                                            font.pixelSize: root.readingSize
                                            color: Theme.fg
                                        }
                                        // A finished chart, diagram or formula: drawn (not while its block is written).
                                        ChatSegments {
                                            id: liveParts
                                            objectName: "chatPartialParts"
                                            width: parent.width
                                            visible: live.settledParts.length > 0
                                            segments: live.settledParts
                                            english: DatesHelper.locale === "en"
                                            fontFamily: root.readingFont
                                            fontPixelSize: root.readingSize
                                        }
                                        // The block being written: a block of code in it shown as the
                                        // code block it will be, coloured as it grows (liveTail()).
                                        MapHolder {
                                            id: liveTailParts
                                            map: live.writing ? messages.liveTail(root.turn.partialTail) : root.noMap
                                        }
                                        BRichText {
                                            id: liveTail
                                            measured: true // (the bubble is as wide as its text)
                                            objectName: "chatPartialTail"
                                            width: parent.width
                                            visible: liveTail.html !== ""
                                            html: AppController.routeText(liveTailParts.map, "before")
                                            mutability: Item.DynamicMutabilityGroup
                                            font.family: root.readingFont
                                            font.pixelSize: root.readingSize
                                            color: Theme.fg
                                        }
                                        ChatSegment {
                                            id: liveCode
                                            objectName: "chatPartialCode"
                                            width: parent.width
                                            visible: liveCode.kind === "code"
                                            modelData: liveTailParts.map.code
                                            index: 0
                                            selectable: true
                                            fontFamily: root.readingFont
                                            fontPixelSize: root.readingSize
                                        }
                                        BRichText {
                                            id: liveTailAfter
                                            measured: true
                                            objectName: "chatPartialTailAfter"
                                            width: parent.width
                                            visible: liveTailAfter.html !== ""
                                            html: AppController.routeText(liveTailParts.map, "after")
                                            mutability: Item.DynamicMutabilityGroup
                                            font.family: root.readingFont
                                            font.pixelSize: root.readingSize
                                            color: Theme.fg
                                        }
                                    }
                                }
                            }

                            // How fast the model writes (the model on the device: it knows).
                            BText {
                                objectName: "chatSpeed"
                                Layout.leftMargin: Theme.space3
                                visible: root.liveShown && root.turn.speed !== ""
                                text: root.liveShown ? root.turn.speed : ""
                                variant: "caption"
                                color: Theme.fgFaint
                                Accessible.name: qsTr("The AI writes %1").arg(text)
                            }

                            // Its place in line for the model on the device (what it does once it
                            // runs: the activity's header above).
                            RowLayout {
                                objectName: "chatWorking"
                                Layout.fillWidth: true
                                visible: root.queuedHere && !root.asking
                                spacing: Theme.space2
                                Rectangle {
                                    Layout.maximumWidth: Math.min(parent.width, 520)
                                    Layout.fillWidth: true
                                    implicitHeight: workingRow.implicitHeight + 2 * Theme.space2
                                    radius: Theme.radiusXl
                                    color: Theme.bgElevated
                                    border.color: Theme.borderSubtle
                                    RowLayout {
                                        id: workingRow
                                        x: Theme.space3
                                        y: Theme.space2
                                        width: parent.width - 2 * Theme.space3
                                        spacing: Theme.space2
                                        BIcon {
                                            visible: root.queuedHere
                                            name: "hourglass"
                                            size: Theme.iconSizeSm
                                            color: Theme.fgMuted
                                        }
                                        BSpinner {
                                            visible: !root.queuedHere
                                            running: root.busyHere && !root.queuedHere && root.visible
                                            size: Theme.iconSizeSm
                                            calm: true
                                        }
                                        BText {
                                            objectName: "chatStatus"
                                            Layout.fillWidth: true
                                            text: root.queuedHere
                                                  ? (root.turn.place <= 1 ? qsTr("Waiting for the model on this device: it answers another conversation first.")
                                                                          : qsTr("Waiting for the model on this device: %1 conversations are answered first.").arg(root.turn.place))
                                                  : root.busyHere && root.turn.status !== ""
                                                    ? (activity.hidesStatus(root.turn.status) // ("Tool calls in chat: Hide all")
                                                       ? qsTranslate("brulion::shell::WorkspaceAgents", "%1 is working…").arg(root.partnerName(root.partnerHere))
                                                       : root.turn.status)
                                                    : qsTr("The AI is answering…")
                                            variant: "muted"
                                            wrapMode: Text.Wrap
                                        }
                                    }
                                }
                                Item { Layout.fillWidth: true }
                            }

                            // Its turn ended, its work in the background goes on: the agent
                            // goes on by itself once it ends (ChatTurn.background).
                            RowLayout {
                                objectName: "chatBackground"
                                Layout.fillWidth: true
                                visible: root.backgroundHere !== ""
                                spacing: Theme.space2
                                Rectangle {
                                    // (The whole width on a phone: its sentence is long.)
                                    Layout.maximumWidth: 520
                                    Layout.fillWidth: true
                                    implicitHeight: backgroundRow.implicitHeight + 2 * Theme.space2
                                    radius: Theme.radiusXl
                                    color: Theme.bgElevated
                                    border.color: Theme.borderSubtle
                                    RowLayout {
                                        id: backgroundRow
                                        x: Theme.space3
                                        y: Theme.space2
                                        width: parent.width - 2 * Theme.space3
                                        spacing: Theme.space2
                                        BSpinner {
                                            running: root.backgroundHere !== "" && root.visible
                                            size: Theme.iconSizeSm
                                            calm: true
                                        }
                                        BText {
                                            objectName: "chatBackgroundText"
                                            Layout.fillWidth: true
                                            text: root.backgroundHere
                                            variant: "muted"
                                            wrapMode: Text.Wrap
                                        }
                                    }
                                }
                            }

                            // A secret the agent asks for: a private card (chatsecrets.h).
                            ChatSecretCard {
                                Layout.fillWidth: true
                                Layout.maximumWidth: 640
                                path: root.path
                            }

                            // A turn that failed.
                            Rectangle {
                                objectName: "chatFailure"
                                Layout.fillWidth: true
                                Layout.maximumWidth: 640
                                visible: root.failedHere
                                implicitHeight: failureRow.implicitHeight + 2 * Theme.space2
                                radius: Theme.radiusLg
                                color: Theme.dangerBg
                                RowLayout {
                                    id: failureRow
                                    x: Theme.space3
                                    y: Theme.space2
                                    width: parent.width - 2 * Theme.space3
                                    spacing: Theme.space2
                                    BIcon {
                                        name: "circle-alert"
                                        size: Theme.iconSize
                                        color: Theme.dangerText
                                    }
                                    BText {
                                        Layout.fillWidth: true
                                        text: root.failure
                                        color: Theme.dangerText
                                        wrapMode: Text.Wrap
                                    }
                                    BButton {
                                        objectName: "chatRetry"
                                        visible: root.path !== ""
                                        size: "small"
                                        text: qsTr("Try again")
                                        iconName: "rotate-cw"
                                        enabled: !root.busyHere
                                        onClicked: root.chats.retry(root.path)
                                    }
                                    BIconButton {
                                        size: "small"
                                        label: qsTr("Dismiss")
                                        iconName: "x"
                                        onClicked: root.chats.dismissFailure(root.path)
                                    }
                                }
                            }

                            // Messages written meanwhile: they wait for the answer (held after a
                            // stop or a failure: Resume).
                            RowLayout {
                                objectName: "chatHeld"
                                Layout.fillWidth: true
                                visible: root.heldHere && !root.busyHere
                                spacing: Theme.space2
                                Item { Layout.fillWidth: true }
                                BText {
                                    text: root.heldForWake
                                          ? qsTr("%n message(s) from sub-conversations wait for you.", "", root.waitingHere.length)
                                          : qsTr("%n message(s) wait: the answer before them stopped.", "", root.waitingHere.length)
                                    variant: "muted"
                                    wrapMode: Text.Wrap
                                }
                                BButton {
                                    objectName: "chatResume"
                                    size: "small"
                                    iconName: "play"
                                    text: qsTr("Resume")
                                    onClicked: root.chats.resumeQueue(root.path)
                                }
                            }
                            Repeater {
                                model: root.waitingHere
                                delegate: Item {
                                    id: waiting
                                    required property var modelData
                                    readonly property int waitingId: AppController.routeInt(waiting.modelData, "id", -1)
                                    readonly property string text: AppController.routeText(waiting.modelData, "text")
                                    readonly property list<string> pictures: root.routeList(waiting.modelData, "pictures")
                                    readonly property int pictureCount: waiting.pictures.length
                                    /// It waits on the computer running the turn: shown, not handled from here.
                                    readonly property bool there: AppController.routeFlag(waiting.modelData, "remote")
                                    /// … that computer's name.
                                    readonly property string host: AppController.routeText(waiting.modelData, "host")
                                    objectName: "chatWaiting"
                                    Layout.fillWidth: true
                                    implicitHeight: waitingBubble.height
                                    Rectangle {
                                        id: waitingBubble
                                        readonly property real maxWidth: Math.min(parent.width * 0.82, 720)
                                        x: parent.width - width
                                        width: Math.min(waitingBubble.maxWidth, Math.max(waitingText.implicitWidth, waitingActions.implicitWidth) + 2 * Theme.space3)
                                        height: waitingColumn.implicitHeight + 2 * Theme.space2
                                        radius: Theme.radiusXl
                                        color: "transparent"
                                        border.color: Theme.accent
                                        border.width: 1
                                        opacity: 0.85
                                        ColumnLayout {
                                            id: waitingColumn
                                            x: Theme.space3
                                            y: Theme.space2
                                            width: parent.width - 2 * Theme.space3
                                            spacing: Theme.space1
                                            BText {
                                                id: waitingText
                                                Layout.fillWidth: true
                                                // Plain text: what the user wrote, as written.
                                                text: waiting.text + (waiting.pictureCount > 0 ? (waiting.text !== "" ? "  " : "") + qsTr("[%n picture(s)]", "", waiting.pictureCount) : "")
                                                textFormat: Text.PlainText
                                                wrapMode: Text.Wrap
                                                maximumLineCount: 8
                                                elide: Text.ElideRight
                                            }
                                            RowLayout {
                                                id: waitingActions
                                                Layout.alignment: Qt.AlignRight
                                                spacing: Theme.space1
                                                BIcon {
                                                    name: "clock"
                                                    size: Theme.iconSizeSm
                                                    color: Theme.fgFaint
                                                }
                                                BText {
                                                    text: waiting.there ? qsTr("waits on %1").arg(waiting.host)
                                                                        : root.heldHere ? qsTr("held") : qsTr("waits")
                                                    variant: "caption"
                                                    color: Theme.fgFaint
                                                }
                                                BIconButton {
                                                    objectName: "chatWaitingNow"
                                                    visible: !waiting.there
                                                    size: "small"
                                                    label: qsTr("Send now")
                                                    iconName: "zap"
                                                    onClicked: root.chats.sendNow(root.path, waiting.waitingId)
                                                }
                                                BIconButton {
                                                    objectName: "chatWaitingEdit"
                                                    visible: !waiting.there
                                                    size: "small"
                                                    label: qsTr("Edit")
                                                    iconName: "pencil"
                                                    onClicked: root.editWaiting(waiting.waitingId)
                                                }
                                                BIconButton {
                                                    objectName: "chatWaitingRemove"
                                                    visible: !waiting.there
                                                    size: "small"
                                                    label: qsTr("Remove")
                                                    iconName: "x"
                                                    onClicked: root.chats.unqueue(root.path, waiting.waitingId, false)
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // A new conversation: what to ask. In the messages' place, at their bottom, right
                // above the message being written; scrolled when the keyboard leaves too little
                // room — it never pushes the message field under the keyboard.
                Flickable {
                    id: emptyFlick
                    objectName: "chatEmptyFlick"
                    anchors.fill: parent
                    visible: root.path === "" && root.conversationShown
                    clip: true
                    contentWidth: width
                    contentHeight: emptyColumn.implicitHeight + Theme.space4
                    boundsBehavior: Flickable.StopAtBounds
                    interactive: contentHeight > height
                    TouchFlick.enabled: true
                    ColumnLayout {
                        id: emptyColumn
                        objectName: "chatEmpty"
                        // (Agenci: in the column, over the composer.)
                        width: root.t3Look ? Math.min(root.columnWidth, emptyFlick.width - 2 * Theme.space4) : emptyFlick.width - 2 * Theme.space4
                        x: Math.round((emptyFlick.width - emptyColumn.width) / 2)
                        y: Math.max(0, emptyFlick.height - emptyFlick.contentHeight)
                        spacing: Theme.space3
                        BEmptyState {
                            Layout.alignment: Qt.AlignHCenter
                            visible: !root.codeThread
                            iconName: "sparkles"
                            title: qsTr("Ask about your notes")
                            description: qsTr("The AI searches and reads the whole notebook, looks at its pictures and, with your yes, changes it. The conversation is kept as a page.")
                        }
                        // A new thread of Agenci: its question at Thread start size, the explanation
                        // at Transcript size (DESIGN.md "Hierarchy"; UX benchmark round 7: "the
                        // heading and its explanation are small next to the large empty canvas").
                        ColumnLayout {
                            objectName: "codeThreadStart"
                            visible: root.codeThread
                            Layout.alignment: Qt.AlignHCenter
                            Layout.maximumWidth: 600
                            spacing: Theme.space3
                            Accessible.role: Accessible.Grouping
                            Accessible.name: startTitle.text
                            Rectangle {
                                Layout.alignment: Qt.AlignHCenter
                                Layout.bottomMargin: Theme.space1
                                implicitWidth: 56
                                implicitHeight: 56
                                radius: 28
                                color: Theme.bgSunken
                                border.width: 1
                                border.color: Theme.borderSubtle
                                BIcon {
                                    anchors.centerIn: parent
                                    name: "code"
                                    size: 24
                                    color: Theme.fgMuted
                                }
                            }
                            Text {
                                id: startTitle
                                objectName: "codeThreadStartTitle"
                                Layout.fillWidth: true
                                textFormat: Text.PlainText
                                horizontalAlignment: Text.AlignHCenter
                                wrapMode: Text.Wrap
                                text: qsTr("What should the agent do?")
                                font.family: Theme.fontUi
                                font.pixelSize: Theme.textXl + 4
                                font.weight: Theme.weightSemiBold
                                font.letterSpacing: -0.2
                                color: Theme.fg
                            }
                            Text {
                                Layout.fillWidth: true
                                textFormat: Text.PlainText
                                horizontalAlignment: Text.AlignHCenter
                                wrapMode: Text.Wrap
                                text: qsTr("It works in the project's folder; what it changes shows beside the thread, to review, commit or revert.")
                                font.family: Theme.fontUi
                                font.pixelSize: Theme.textMd
                                lineHeightMode: Text.FixedHeight
                                lineHeight: Theme.lineHeightPx(font.pixelSize, Theme.lineHeight)
                                color: Theme.fgMuted
                            }
                        }
                        Flow {
                            objectName: "codeSuggestions"
                            visible: root.codeThread
                            Layout.fillWidth: true
                            Layout.maximumWidth: 560
                            Layout.alignment: Qt.AlignHCenter
                            spacing: Theme.space2
                            BChip {
                                interactive: true
                                iconName: "search"
                                text: qsTr("Explain this project")
                                onClicked: root.suggest(qsTr("Explain this project: what it does, how it is built and where to start reading."))
                            }
                            BChip {
                                interactive: true
                                iconName: "list-checks"
                                text: qsTr("Run the tests")
                                onClicked: root.suggest(qsTr("Run the project's tests and fix what fails."))
                            }
                            BChip {
                                interactive: true
                                iconName: "git-compare"
                                text: qsTr("Review my changes")
                                onClicked: root.suggest(qsTr("Review the uncommitted changes in this project: bugs, risks and what to simplify."))
                            }
                        }
                        Flow {
                            visible: !root.codeThread
                            Layout.fillWidth: true
                            Layout.maximumWidth: 560
                            Layout.alignment: Qt.AlignHCenter
                            spacing: Theme.space2
                            BChip {
                                objectName: "chatSuggestSummary"
                                visible: root.page !== ""
                                interactive: true
                                iconName: "scroll-text"
                                text: qsTr("Summarise this page")
                                onClicked: root.suggest(qsTr("Summarise this page in a few sentences and list its most important tasks."))
                            }
                            BChip {
                                interactive: true
                                iconName: "list-todo"
                                text: qsTr("What do I have to do this week?")
                                onClicked: root.suggest(qsTr("What do I have to do this week?"))
                            }
                            BChip {
                                interactive: true
                                iconName: "notebook-pen"
                                text: qsTr("What did I write yesterday?")
                                onClicked: root.suggest(qsTr("What did I write yesterday?"))
                            }
                            BChip {
                                interactive: true
                                iconName: "calendar"
                                text: qsTr("Plan my tomorrow")
                                onClicked: root.suggest(qsTr("Plan my tomorrow from my tasks and reminders."))
                            }
                        }
                    }
                }

                // Agenci: the list's top edge fades while rows go on above it — a message cut there
                // reads as going on, not as clipped (UX benchmark round 6: the terminal opened under
                // the thread kept its end, the answer's heading "cut under the top bar").
                Rectangle {
                    objectName: "chatTopFade"
                    width: threadArea.width
                    height: Theme.space8
                    visible: root.t3Look && list.visible && list.contentY > list.originY - list.topMargin + 1
                    gradient: Gradient {
                        GradientStop { position: 0; color: Theme.bg }
                        GradientStop { position: 1; color: Theme.bg.alpha(0) }
                    }
                }

                // A change to allow — right under the last message, where the plan's waiting step
                // is, and never lower than just above the field, where the keys are (UX benchmark
                // round 6: at the list's foot a short thread left the top third empty; round 4:
                // mid-column far from the composer): the question of this conversation's turn — what
                // the agent wants in a sentence (its command on one line, its other values as
                // fields), the raw input behind Details, the options as buttons with their keys (1…,
                // Enter: the first; Alt+1… from the field). Over the messages' area — as wide as the
                // composer, the list's bottom margin making room for it once the thread is long.
                Rectangle {
                    id: questionCard
                    objectName: "chatQuestion"
                    /// Where the messages end in the area (the list's end, or the area's when Atrament
                    /// draws them): the card follows them, never under the area's foot.
                    readonly property real messagesEnd: root.messagesAtrament ? threadArea.height
                                                        : list.originY + list.contentHeight - list.contentY + Theme.space2
                    x: composer.x
                    width: root.t3Look ? composer.width : Math.min(640, composer.width)
                    y: Math.max(0, Math.min(questionCard.messagesEnd, threadArea.height - questionCard.height - Theme.space1))
                    visible: root.asking
                    height: questionColumn.implicitHeight + 2 * Theme.space3
                    radius: Theme.radiusLg
                    color: Theme.bgElevated
                    border.color: questionCard.activeFocus ? Theme.focusRing : Theme.accent
                    border.width: questionCard.activeFocus ? 2 : 1
                    activeFocusOnTab: true
                    // (Shown with nothing being written: the keyboard answers it at once.)
                    onVisibleChanged: if (questionCard.visible && !Theme.touchUi && input.length === 0 && root.visible)
                        questionCard.forceActiveFocus()
                    Accessible.role: Accessible.Dialog
                    Accessible.name: questionTitle.text
                    Accessible.description: root.questionDescription !== "" ? root.questionDescription : root.questionCommand
                    // (Its keys: 1… an option, Enter the first; Esc back to the field.)
                    Keys.onPressed: (event) => {
                        const index = event.key === Qt.Key_Return || event.key === Qt.Key_Enter ? 0
                                      : event.modifiers === Qt.NoModifier && event.key >= Qt.Key_1 && event.key <= Qt.Key_9
                                        ? event.key - Qt.Key_1 : -1
                        if (index >= 0 && index < root.questionOptions.length) {
                            event.accepted = true
                            root.answerQuestion(index)
                        } else if (event.key === Qt.Key_Escape) {
                            event.accepted = true
                            input.forceActiveFocus()
                        }
                    }
                    ColumnLayout {
                        id: questionColumn
                        x: Theme.space3
                        y: Theme.space3
                        width: parent.width - 2 * Theme.space3
                        spacing: Theme.space2
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: Theme.space2
                            BIcon {
                                Layout.alignment: Qt.AlignTop
                                Layout.topMargin: 1
                                name: root.questionAction === "execute" ? "terminal"
                                      : root.questionAction === "fetch" ? "globe"
                                      : root.questionAction === "search" ? "search"
                                      : root.questionAction === "read" || root.questionAction === "edit" ? "file-text"
                                      : "shield-check"
                                size: Theme.iconSize
                                color: Theme.accentText
                            }
                            BText {
                                id: questionTitle
                                objectName: "chatQuestionTitle"
                                Layout.fillWidth: true
                                text: root.questionHeading()
                                font.weight: Font.DemiBold
                                wrapMode: Text.Wrap
                            }
                        }
                        // What it says it does, in its words.
                        BText {
                            objectName: "chatQuestionDescription"
                            Layout.fillWidth: true
                            visible: root.questionDescription !== ""
                            text: root.questionDescription
                            textFormat: Text.PlainText
                            variant: "muted"
                            wrapMode: Text.Wrap
                        }
                        // The command it would run, on one line (it wraps when long).
                        Rectangle {
                            Layout.fillWidth: true
                            visible: root.questionCommand !== ""
                            implicitHeight: questionCommandText.implicitHeight + 2 * Theme.space2
                            radius: Theme.radius
                            color: Theme.bgSunken
                            TextEdit {
                                id: questionCommandText
                                objectName: "chatQuestionCommand"
                                x: Theme.space3
                                y: Theme.space2
                                width: parent.width - 2 * Theme.space3
                                readOnly: true
                                selectByMouse: !Theme.touchUi
                                textFormat: TextEdit.PlainText
                                wrapMode: TextEdit.WrapAnywhere
                                text: "$ " + root.questionCommand
                                color: Theme.fg
                                selectionColor: Theme.selection
                                selectedTextColor: Theme.selectionFg
                                font.family: Theme.fontMono
                                font.pixelSize: Theme.textSm
                                Accessible.role: Accessible.StaticText
                                Accessible.name: root.questionCommand
                            }
                        }
                        // Its other values: one line each.
                        GridLayout {
                            Layout.fillWidth: true
                            visible: root.questionFields.length > 0 && !root.questionHasDiff
                            columns: 2
                            columnSpacing: Theme.space3
                            rowSpacing: 2
                            Repeater {
                                model: root.questionFields.length > 0 && !root.questionHasDiff ? root.questionFields.length * 2 : 0
                                delegate: BText {
                                    id: fieldCell
                                    required property int index
                                    readonly property var field: root.questionFields[Math.floor(fieldCell.index / 2)]
                                    readonly property bool isName: fieldCell.index % 2 === 0
                                    objectName: fieldCell.isName ? "chatQuestionFieldName" : "chatQuestionFieldValue"
                                    Layout.fillWidth: !fieldCell.isName
                                    Layout.alignment: Qt.AlignTop
                                    text: AppController.routeText(fieldCell.field, fieldCell.isName ? "name" : "value")
                                    textFormat: Text.PlainText
                                    variant: fieldCell.isName ? "muted" : "body"
                                    font.pixelSize: Theme.textSm
                                    font.family: fieldCell.isName ? Theme.fontUi : Theme.fontMono
                                    wrapMode: fieldCell.isName ? Text.NoWrap : Text.WrapAnywhere
                                    maximumLineCount: 3
                                    elide: Text.ElideRight
                                }
                            }
                        }
                        // A file's change: as a diff (an AI agent's question).
                        BDiffView {
                            id: questionDiffView
                            objectName: "chatQuestionDiff"
                            Layout.fillWidth: true
                            // (As tall as its lines, a few dozen at most: it scrolls.)
                            Layout.preferredHeight: Math.min(260, questionDiffView.rows.length * 24 + 8)
                            visible: root.questionHasDiff
                            mode: "unified"
                            showToolbar: false
                            oldText: root.questionHasDiff ? AppController.routeText(root.questionDiff, "oldText") : ""
                            newText: root.questionHasDiff ? AppController.routeText(root.questionDiff, "newText") : ""
                            oldLabel: AppController.routeText(root.questionDiff, "path")
                            newLabel: AppController.routeText(root.questionDiff, "path")
                        }
                        // A plan to approve: as a message, with "Save as a page".
                        Rectangle {
                            objectName: "chatQuestionPlan"
                            Layout.fillWidth: true
                            visible: root.planHere !== ""
                            implicitHeight: planText.implicitHeight + 2 * Theme.space3
                            radius: Theme.radius
                            color: Theme.bgSunken
                            BRichText {
                                id: planText
                                x: Theme.space3
                                y: Theme.space3
                                width: parent.width - 2 * Theme.space3
                                html: root.planHere !== "" ? messages.render(root.planHere) : ""
                                font.family: root.readingFont
                                font.pixelSize: root.readingSize
                                color: Theme.fg
                            }
                        }
                        BButton {
                            objectName: "chatSavePlan"
                            visible: root.planHere !== ""
                            size: "small"
                            variant: "ghost"
                            iconName: "file-output"
                            text: qsTr("Save the plan as a page")
                            onClicked: {
                                const saved = root.chats.savePlan(root.path)
                                if (saved === "")
                                    AppController.toast(qsTr("The plan could not be saved."), "error")
                                else
                                    AppController.toast(qsTr("Saved as “%1”").arg(Workspace.pageTitle(saved)), "success")
                            }
                        }
                        // The input as the agent sent it: behind Details when it is said in
                        // words above, else shown.
                        Item {
                            id: detailsToggle
                            objectName: "chatQuestionDetailsToggle"
                            Layout.fillWidth: true
                            visible: root.questionInWords && root.questionTitleEnd >= 0 && !root.questionHasDiff && root.planHere === ""
                            implicitHeight: detailsToggleRow.implicitHeight
                            Accessible.role: Accessible.Button
                            Accessible.name: root.questionDetailsOpen ? qsTr("Hide details") : qsTr("Details")
                            Row {
                                id: detailsToggleRow
                                spacing: Theme.space1
                                BIcon {
                                    anchors.verticalCenter: parent.verticalCenter
                                    name: root.questionDetailsOpen ? "chevron-down" : "chevron-right"
                                    size: Theme.iconSizeSm
                                    color: Theme.fgMuted
                                }
                                BText {
                                    text: qsTr("Details")
                                    variant: "muted"
                                    font.pixelSize: Theme.textSm
                                }
                            }
                            TapHandler {
                                onTapped: root.questionDetailsOpen = !root.questionDetailsOpen
                            }
                            HoverHandler {
                                enabled: !Theme.touchUi
                                cursorShape: Qt.PointingHandCursor
                            }
                        }
                        Rectangle {
                            Layout.fillWidth: true
                            visible: root.questionTitleEnd >= 0 && !root.questionHasDiff && root.planHere === ""
                                     && (root.questionDetailsOpen || !detailsToggle.visible)
                            implicitHeight: questionDetails.implicitHeight + 2 * Theme.space2
                            radius: Theme.radius
                            color: Theme.bgSunken
                            BText {
                                id: questionDetails
                                objectName: "chatQuestionDetails"
                                x: Theme.space2
                                y: Theme.space2
                                width: parent.width - 2 * Theme.space2
                                // Plain text: it quotes notes.
                                text: root.questionTitleEnd >= 0 ? Js.trim(Js.sliceFrom(root.questionText, root.questionTitleEnd + 1)) : ""
                                textFormat: Text.PlainText
                                font.family: Theme.fontMono
                                font.pixelSize: Theme.textSm
                                wrapMode: Text.Wrap
                                maximumLineCount: 120
                                elide: Text.ElideRight
                            }
                        }
                        // The options, each with its key cap inside (ChatQuestionOptions).
                        ChatQuestionOptions {
                            Layout.fillWidth: true
                            Layout.topMargin: 2
                            options: root.questionOptions
                            cardFocused: questionCard.activeFocus
                            onAnswered: (index) => root.answerQuestion(index)
                        }
                    }
                }

                // Pictures dropped on the conversation go with the next message.
                DropArea {
                    id: drop
                    anchors.fill: parent
                    keys: ["text/uri-list"]
                    onDropped: (event) => {
                        root.attachFiles(event.urls)
                        event.acceptProposedAction()
                    }
                }
                Rectangle {
                    objectName: "chatDropHint"
                    anchors.fill: parent
                    anchors.margins: Theme.space2
                    visible: drop.containsDrag
                    radius: Theme.radiusLg
                    color: Theme.accentBg
                    opacity: 0.92
                    border.color: Theme.accent
                    border.width: 2
                    BText {
                        anchors.centerIn: parent
                        text: qsTr("Drop pictures to send them with the message")
                        font.weight: Font.DemiBold
                    }
                }
            }

            // ---- What to send ---------------------------------------------------------------
            Rectangle {
                // (Agenci: the composer is a card of its own, under the column.)
                visible: !root.t3Look
                Layout.fillWidth: true
                implicitHeight: 1
                color: Theme.borderSubtle
            }
            ColumnLayout {
                id: composer
                readonly property real sideMargin: Theme.narrow ? Theme.space2 : Theme.space3
                // (Agenci: as wide as the messages' column — min(measure, the room there is) —, centred.
                // Filling up to the measure, not a preferred width read from the pane: a width that is
                // not filled is fixed, and the pane's least width then followed it — shown narrower
                // (the Changes panel opened beside it) the pane stayed wide, under the panel.)
                Layout.fillWidth: true
                Layout.maximumWidth: root.t3Look ? root.columnWidth : 100000
                Layout.alignment: Qt.AlignHCenter
                Layout.margins: composer.sideMargin
                Layout.topMargin: root.t3Look ? Theme.space1 : composer.sideMargin
                spacing: Theme.space2

                // What a prompt link brought: read it before sending (hidden characters taken out,
                // a page or a partner not here).
                Rectangle {
                    objectName: "chatLinkNote"
                    Layout.fillWidth: true
                    visible: root.linkNote !== "" && root.path === ""
                    implicitHeight: linkNoteRow.implicitHeight + 2 * Theme.space2
                    radius: Theme.radius
                    color: root.linkWarning ? Theme.warningBg : Theme.bgSunken
                    border.color: root.linkWarning ? Theme.warningText : Theme.borderSubtle
                    RowLayout {
                        id: linkNoteRow
                        anchors.fill: parent
                        anchors.margins: Theme.space2
                        spacing: Theme.space2
                        BIcon {
                            Layout.alignment: Qt.AlignTop
                            name: root.linkWarning ? "triangle-alert" : "link"
                            size: Theme.iconSizeSm
                            color: root.linkWarning ? Theme.warningText : Theme.fgMuted
                        }
                        BText {
                            objectName: "chatLinkNoteText"
                            Layout.fillWidth: true
                            text: root.linkNote
                            variant: "caption"
                            color: root.linkWarning ? Theme.warningText : Theme.fgMuted
                            wrapMode: Text.Wrap
                        }
                        BIconButton {
                            Layout.alignment: Qt.AlignTop
                            size: "small"
                            label: qsTr("Close")
                            iconName: "x"
                            onClicked: root.linkNote = ""
                        }
                    }
                }

                // A new conversation: the page that goes along, who answers, the agent's options.
                // On a phone one row that scrolls sideways (wrapped, they took three rows above the
                // field), else wrapped.
                Flickable {
                    id: newChipStrip
                    objectName: "chatNewChips"
                    readonly property bool oneRow: Theme.narrow
                    // (Agenci: who answers and its options are the composer card's.)
                    readonly property bool chipsShown: root.path === "" && !root.t3Look && (root.page !== "" || root.choosesPartner || root.chats.isAgent(root.newPartner))
                    readonly property bool optionsShown: root.path === "" && !root.t3Look && root.chats.isAgent(root.newPartner)
                    Layout.fillWidth: true
                    visible: newChipStrip.chipsShown || newChipStrip.optionsShown
                    implicitHeight: newChipGrid.height
                    contentWidth: newChipGrid.width
                    contentHeight: newChipGrid.height
                    flickableDirection: Flickable.HorizontalFlick
                    boundsBehavior: Flickable.StopAtBounds
                    interactive: contentWidth > width + 0.5
                    clip: interactive
                    Grid {
                        id: newChipGrid
                        columns: newChipStrip.oneRow ? 2 : 1
                        columnSpacing: Theme.space2
                        rowSpacing: Theme.space2
                        Flow {
                            id: newChips
                            readonly property list<Item> items: newChips.children
                            width: newChipStrip.oneRow ? root.rowWidth(newChips.items, newChips.spacing) : newChipStrip.width
                            visible: newChipStrip.chipsShown
                            spacing: Theme.space2
                            BChip {
                                objectName: root.t3Look ? "" : "chatPage"
                                visible: root.page !== ""
                                width: Math.min(implicitWidth, 260)
                                iconName: "file-text"
                                text: root.page
                                removable: true
                                Accessible.name: qsTr("The page %1 goes along").arg(root.page)
                                onRemoveClicked: root.page = ""
                            }
                            BText {
                                visible: root.page !== ""
                                topPadding: Theme.space1
                                text: qsTr("goes along with the question")
                                variant: "caption"
                                color: Theme.fgFaint
                            }
                            BChip {
                                id: newApprovalsChip
                                objectName: "chatNewApprovals"
                                visible: root.chats.isAgent(root.newPartner)
                                iconName: "shield-check"
                                text: root.approvalsLabel(root.approvalsHere)
                                interactive: true
                                Accessible.name: qsTr("Approvals: %1").arg(newApprovalsChip.text)
                                onClicked: approvalsMenu.popup(newApprovalsChip, 0, newApprovalsChip.height)
                            }
                            BChip {
                                id: newPartnerChip
                                objectName: "chatNewPartner"
                                visible: root.choosesPartner || (root.codeThread && root.partners.length > 0)
                                iconName: "sparkles"
                                text: qsTr("Answers: %1").arg(root.partnerName(root.newPartner))
                                interactive: true
                                Accessible.name: qsTr("Who answers: %1").arg(root.partnerName(root.newPartner))
                                onClicked: partnerMenu.popup(newPartnerChip, 0, newPartnerChip.height)
                            }
                        }
                        ChatAgentOptions {
                            id: newOptions
                            readonly property list<Item> items: newOptions.children
                            objectName: "chatNewAgentOptions"
                            width: newChipStrip.oneRow ? root.rowWidth(newOptions.items, newOptions.spacing) : newChipStrip.width
                            visible: newChipStrip.optionsShown
                            path: ""
                            partner: root.newPartner
                        }
                    }
                }

                // An AI agent's slash commands: those that match what is typed ("/", "/rev").
                Flow {
                    id: commandList
                    objectName: "chatCommands"
                    readonly property list<var> commands: root.chats.agentCommands(root.path, root.path !== "" ? root.partnerHere : root.newPartner,
                                                                                  input.text, root.chats.agentSerial)
                    Layout.fillWidth: true
                    visible: commandList.commands.length > 0
                    spacing: Theme.space1
                    Repeater {
                        model: commandList.commands
                        delegate: BChip {
                            id: commandChip
                            required property var modelData
                            readonly property string command: AppController.routeText(commandChip.modelData, "name")
                            readonly property string about: AppController.routeText(commandChip.modelData, "description")
                            objectName: "chatCommand"
                            size: "small"
                            interactive: true
                            showIcon: false
                            text: "/" + commandChip.command
                            Accessible.name: commandChip.about !== "" ? qsTr("%1: %2").arg(commandChip.text).arg(commandChip.about) : commandChip.text
                            onClicked: {
                                input.text = "/" + commandChip.command + " "
                                input.cursorPosition = input.length
                                input.forceActiveFocus()
                            }
                        }
                    }
                }

                // Review comments waiting for the message: a chip each (× takes it back).
                Flow {
                    objectName: "chatReviews"
                    Layout.fillWidth: true
                    visible: root.reviews.length > 0
                    spacing: Theme.space1
                    Repeater {
                        model: root.reviews
                        delegate: BChip {
                            id: reviewChip
                            required property string modelData
                            required property int index
                            objectName: "chatReview"
                            size: "small"
                            iconName: "message-square"
                            removable: true
                            text: CodeFiles.reviewLabel(reviewChip.modelData)
                            Accessible.name: qsTr("Review comment: %1").arg(reviewChip.text)
                            onRemoveClicked: root.reviews = Js.removedStringAt(root.reviews, reviewChip.index)
                        }
                    }
                }

                // "#" in a thread (docs/CODE.md "Mentions with #"): its project's threads, a pull
                // request's number, the agent's models; a tap writes the thread's or pull request's
                // token, or chooses the model.
                Flow {
                    id: hashList
                    objectName: "chatHashMentions"
                    readonly property list<var> rows: root.codeThread && root.path !== ""
                                                      && CodeFiles.hashStart(input.text, input.cursorPosition) >= 0
                                                      ? root.chats.hashMentions(root.path, CodeFiles.hashQuery(input.text, input.cursorPosition), 8)
                                                      : root.noHashRows
                    Layout.fillWidth: true
                    visible: hashList.rows.length > 0
                    spacing: Theme.space1
                    Repeater {
                        model: hashList.rows
                        delegate: BChip {
                            id: hashChip
                            required property var modelData
                            readonly property string kind: AppController.routeText(hashChip.modelData, "kind")
                            readonly property string token: AppController.routeText(hashChip.modelData, "token")
                            readonly property string value: AppController.routeText(hashChip.modelData, "value")
                            objectName: "chatHashMention"
                            size: "small"
                            interactive: true
                            iconName: AppController.routeText(hashChip.modelData, "iconName")
                            text: AppController.routeText(hashChip.modelData, "title")
                            Accessible.name: hashChip.kind === "model" ? qsTr("Use the model %1").arg(hashChip.text)
                                                                       : qsTr("Name %1").arg(hashChip.text)
                            onClicked: root.insertHash(hashChip.kind, hashChip.token, hashChip.value)
                        }
                    }
                }

                // A page being named ("@Dom", "[[Do"): the pages it may be; a tap (or Tab: the
                // first) writes its link — an AI agent gets the pages a message names.
                // (In a thread: the files and folders of its folder, CodeFileIndex.)
                CodeFileIndex {
                    id: threadFiles
                    folder: root.codeThread ? root.filesFolder : ""
                    active: root.codeThread && CodeFiles.mentionStart(input.text, input.cursorPosition) >= 0
                    query: threadFiles.active ? CodeFiles.mentionQuery(input.text, input.cursorPosition) : ""
                    limit: 8
                    markColor: Theme.link
                }
                Flow {
                    id: mentionList
                    objectName: "chatMentions"
                    readonly property list<var> pages: root.codeThread ? threadFiles.rows
                                                       : root.chats.mentions(root.path, input.text, input.cursorPosition, 8)
                    Layout.fillWidth: true
                    visible: mentionList.pages.length > 0
                    spacing: Theme.space1
                    Repeater {
                        model: mentionList.pages
                        delegate: BChip {
                            id: mentionChip
                            required property var modelData
                            objectName: "chatMention"
                            size: "small"
                            interactive: true
                            iconName: root.codeThread ? AppController.routeText(mentionChip.modelData, "iconName") : "file-text"
                            text: AppController.routeText(mentionChip.modelData, "title")
                            Accessible.name: root.codeThread ? qsTr("Name the file %1").arg(mentionChip.text)
                                                             : qsTr("Name the page %1").arg(mentionChip.text)
                            onClicked: root.insertMention(mentionChip.text)
                        }
                    }
                }

                // A turn the app on another computer runs: followed here; what is written waits there.
                RowLayout {
                    objectName: "chatOnComputer"
                    Layout.fillWidth: true
                    visible: root.remoteHere !== "" || root.startRequest > 0
                    spacing: Theme.space2
                    BSpinner {
                        visible: root.startRequest > 0
                        running: root.startRequest > 0 && root.visible
                        size: Theme.iconSizeSm
                        calm: true
                    }
                    BIcon {
                        visible: root.startRequest === 0
                        name: "laptop"
                        size: Theme.iconSizeSm
                        color: Theme.fgMuted
                    }
                    BText {
                        objectName: "chatOnComputerText"
                        Layout.fillWidth: true
                        text: root.startRequest > 0
                              ? qsTr("Starting the thread on %1…").arg(root.startHost)
                              : qsTr("Running on %1 — answer, stop or write from here: your messages wait there.").arg(root.remoteHere)
                        variant: "caption"
                        color: Theme.fgMuted
                        wrapMode: Text.Wrap
                    }
                }

                // The pictures going with the message.
                Flow {
                    objectName: "chatAttached"
                    Layout.fillWidth: true
                    visible: root.attached.length > 0
                    spacing: Theme.space2
                    Repeater {
                        model: root.attached
                        delegate: Rectangle {
                            id: thumb
                            required property string modelData
                            objectName: "chatAttachedPicture"
                            width: 64
                            height: 64
                            radius: Theme.radius
                            color: Theme.bgSunken
                            border.color: Theme.border
                            clip: true
                            Image {
                                anchors.fill: parent
                                anchors.margins: 1
                                source: Workspace.assetUrl(thumb.modelData)
                                sourceSize.width: 128
                                fillMode: Image.PreserveAspectCrop
                                asynchronous: true
                            }
                            BIconButton {
                                objectName: "chatDetachPicture"
                                anchors.top: parent.top
                                anchors.right: parent.right
                                size: "small"
                                variant: "secondary"
                                label: qsTr("Take the picture off")
                                iconName: "x"
                                onClicked: root.detach(thumb.modelData)
                            }
                        }
                    }
                    BText {
                        visible: !root.chats.seesPictures
                        width: Math.min(implicitWidth, 320)
                        text: qsTr("The model on this device does not see pictures: it gets only their names.")
                        variant: "caption"
                        color: Theme.warningText
                        wrapMode: Text.Wrap
                    }
                }

                // The field — in Agenci a card, as T3 Code's composer: the text on top, its foot
                // with who answers and its model (ChatModelPicker), the approvals, the agent's
                // options, then attach, dictation and the round send; where the thread works under
                // it (`contextStrip`, CodeView's).
                Rectangle {
                    id: composerCard
                    objectName: "chatComposer"
                    Layout.fillWidth: true
                    implicitHeight: cardColumn.implicitHeight + 2 * cardColumn.y
                    radius: Theme.radiusLg
                    color: root.t3Look ? Theme.bgSunken : "transparent"
                    border.width: root.t3Look ? 1 : 0
                    border.color: root.chats.listening && root.dictating ? Theme.danger
                                  : input.activeFocus ? Theme.borderStrong : Theme.border
                    ColumnLayout {
                        id: cardColumn
                        x: root.t3Look ? Theme.space2 : 0
                        y: root.t3Look ? Theme.space1 : 0
                        width: composerCard.width - 2 * cardColumn.x
                        spacing: Theme.space1

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: Theme.space2
                            // A picture: a file, or a photo from the camera.
                            BIconButton {
                                id: attachButton
                                objectName: root.t3Look ? "" : "chatAttach"
                                Layout.alignment: Qt.AlignBottom
                                // (Agenci: in the card's foot.)
                                visible: root.canAttach && !root.t3Look
                                label: qsTr("Add a picture")
                                iconName: "paperclip"
                                onClicked: root.attachFrom(attachButton)
                            }
                            BMenu {
                                id: attachMenu
                                objectName: "chatAttachMenu"
                                BMenuItem {
                                    objectName: "chatTakePhoto"
                                    text: qsTr("Take a photo")
                                    iconName: "camera"
                                    onTriggered: root.takePhoto()
                                }
                                BMenuItem {
                                    objectName: "chatPickPicture"
                                    visible: picturePicker.available || root.chats.browserPicker
                                    height: visible ? implicitHeight : 0
                                    text: qsTr("Picture from a file…")
                                    iconName: "image"
                                    onTriggered: root.pickPictures()
                                }
                            }
                            Rectangle {
                                Layout.fillWidth: true
                                Layout.alignment: Qt.AlignBottom
                                implicitHeight: Math.min(input.implicitHeight, 168) + 2
                                radius: Theme.radiusLg
                                // (Agenci: the card is the field.)
                                color: root.t3Look ? "transparent" : Theme.bgElevated
                                border.color: root.t3Look ? "transparent"
                                              : root.chats.listening && root.dictating ? Theme.danger : input.activeFocus ? Theme.accent : Theme.border
                                Flickable {
                                    id: inputFlick
                                    anchors.fill: parent
                                    anchors.margins: 1
                                    clip: true
                                    contentWidth: width
                                    contentHeight: input.implicitHeight
                                    boundsBehavior: Flickable.StopAtBounds
                                    interactive: contentHeight > height
                                    function keepCaret(): void {
                                        const r = input.cursorRectangle
                                        if (r.y < inputFlick.contentY)
                                            inputFlick.contentY = r.y
                                        else if (r.y + r.height + input.bottomPadding > inputFlick.contentY + inputFlick.height)
                                            inputFlick.contentY = r.y + r.height + input.bottomPadding - inputFlick.height
                                    }
                                    BTextArea {
                                        id: input
                                        objectName: "chatInput"
                                        width: inputFlick.width
                                        background: null
                                        wrapMode: TextEdit.Wrap
                                        // (Read-only while dictation records: its text goes in at the caret.)
                                        readOnly: root.dictationBusy
                                        placeholderText: root.chats.listening && root.dictating ? qsTr("Listening…")
                                                         : root.chats.recognizing && root.dictating ? qsTr("Making what you said into text…")
                                                         : root.queuedHere ? qsTr("Waiting for the model on this device…")
                                                         // (No Ctrl+Enter on a touch screen: not named there.)
                                                         // (UX benchmark round 3: "Write on: … (Ctrl+Enter: now)" read
                                                         // as cryptic — what happens to the message, in words.)
                                                         // (Round 5: "long and low-contrast" under the approval
                                                         // card — short, the key beside it: chatSteerHint.)
                                                         : root.busyHere ? qsTr("Your next message…")
                                                         // (Round 4: "Ask, or ask to do…" read as a typo.)
                                                         : qsTr("Ask anything, or describe a task…")
                                        accessibleName: qsTr("Message to the AI")
                                        onCursorRectangleChanged: inputFlick.keepCaret()
                                        // Enter sends (Shift+Enter: a new line); on touch the keyboard's Enter
                                        // is a new line and the button sends. Ctrl+V with a picture on the
                                        // clipboard: it goes with the message.
                                        Keys.onPressed: (event) => {
                                            const key = event.key
                                            const shift = (event.modifiers & Qt.ShiftModifier) !== 0
                                            const control = (event.modifiers & Qt.ControlModifier) !== 0
                                            // Dictating: Enter finishes, Esc throws it away.
                                            if (root.dictationBusy && (key === Qt.Key_Return || key === Qt.Key_Enter || key === Qt.Key_Escape)) {
                                                event.accepted = true
                                                if (key === Qt.Key_Escape)
                                                    root.cancelDictation()
                                                else if (root.chats.listening)
                                                    root.chats.stopDictation()
                                            } else if (key === Qt.Key_Escape && root.busyHere
                                                       && mentionList.pages.length === 0 && hashList.rows.length === 0) {
                                                // Esc stops the answer (as Stop).
                                                event.accepted = true
                                                root.chats.stop(root.path)
                                            } else if ((key === Qt.Key_Return || key === Qt.Key_Enter) && control && root.busyHere) {
                                                event.accepted = true
                                                root.steer()
                                            } else if ((key === Qt.Key_Return || key === Qt.Key_Enter) && !shift && root.codeThread
                                                       && mentionList.pages.length > 0) {
                                                // (A thread's file being named: Enter takes the first, as Tab.)
                                                event.accepted = true
                                                root.insertMention(AppController.routeText(mentionList.pages[0], "title"))
                                            } else if ((key === Qt.Key_Return || key === Qt.Key_Enter) && !shift && !Theme.touchUi) {
                                                event.accepted = true
                                                root.send()
                                            } else if (event.matches(StandardKey.Paste) && root.pastePicture()) {
                                                event.accepted = true
                                            } else if ((key === Qt.Key_Up || key === Qt.Key_Down) && !shift && !control
                                                       && root.recall(key === Qt.Key_Up)) {
                                                event.accepted = true
                                            } else if (key === Qt.Key_Tab && mentionList.pages.length > 0) {
                                                event.accepted = true
                                                root.insertMention(AppController.routeText(mentionList.pages[0], "title"))
                                            }
                                        }
                                    }
                                }
                                // A turn runs and nothing is written yet: the key that sends a message
                                // now, as a key cap at the line's end (the placeholder says it waits).
                                RowLayout {
                                    objectName: "chatSteerHint"
                                    visible: root.busyHere && !root.queuedHere && !Theme.touchUi && !root.dictationBusy
                                             && input.length === 0 && input.preeditText === ""
                                    x: parent.width - width - input.rightPadding - 1
                                    y: 1 + input.topPadding + Math.round((input.cursorRectangle.height - height) / 2)
                                    spacing: Theme.space1
                                    BKbd {
                                        sequence: "Ctrl+Enter"
                                    }
                                    BText {
                                        text: qsTr("sends it now")
                                        variant: "caption"
                                    }
                                }
                            }
                            // How long dictation has recorded (of its five minutes), then that it is heard.
                            BText {
                                id: dictationTime
                                objectName: "chatDictationTime"
                                Layout.alignment: Qt.AlignBottom
                                Layout.bottomMargin: Theme.space2
                                visible: root.dictationBusy && (root.chats.recognizing || root.chats.dictationElapsed >= 0)
                                text: root.chats.recognizing
                                      ? qsTr("Transcribing…")
                                      : root.chats.dictationLimit > 0
                                        ? qsTr("%1 / %2", "dictation: recorded / at most").arg(root.clockText(root.chats.dictationElapsed)).arg(root.clockText(root.chats.dictationLimit))
                                        : root.clockText(root.chats.dictationElapsed)
                                variant: "caption"
                                color: root.chats.recognizing ? Theme.fgMuted : Theme.dangerText
                                font.features: { "tnum": 1 }
                                Accessible.name: root.chats.recognizing ? dictationTime.text : qsTr("Recorded %1").arg(dictationTime.text)
                            }
                            // Dictation: the system's speech recognizer (or the app's own).
                            BIconButton {
                                objectName: root.t3Look ? "" : "chatDictate"
                                Layout.alignment: Qt.AlignBottom
                                visible: root.chats.dictationAvailable && !root.t3Look
                                enabled: !(root.chats.recognizing && root.dictating)
                                variant: root.chats.listening && root.dictating ? "secondary" : "ghost"
                                iconColor: root.chats.listening && root.dictating ? Theme.danger : Theme.fgMuted
                                label: root.chats.listening && root.dictating ? qsTr("Stop dictating (Enter); Esc throws it away")
                                       : root.chats.recognizing && root.dictating ? qsTr("Transcribing…")
                                       : qsTr("Dictate")
                                iconName: root.chats.listening && root.dictating ? "square" : "mic"
                                onClicked: root.toggleDictation()
                            }
                            BButton {
                                id: sendButton
                                objectName: root.t3Look ? "" : root.sendStops ? "chatStop" : root.busyHere ? "chatQueue" : "chatSend"
                                Layout.alignment: Qt.AlignBottom
                                visible: !root.t3Look
                                variant: root.sendStops ? "secondary" : "primary"
                                iconName: root.sendStops ? "square" : root.busyHere ? "clock" : "arrow-up"
                                enabled: root.sendStops || root.hasText
                                Accessible.name: root.sendLabel
                                onClicked: root.sendOrStop()
                            }
                        }

                        // Agenci: the card's foot.
                        RowLayout {
                            id: composerFoot
                            objectName: "chatComposerFoot"
                            visible: root.t3Look
                            Layout.fillWidth: true
                            Layout.bottomMargin: Theme.space1
                            spacing: Theme.space1
                            // Who answers, its model and options: one row that scrolls sideways
                            // (DESIGN.md: chip rows never wrap).
                            Flickable {
                                id: footStrip
                                Layout.fillWidth: true
                                implicitHeight: footRow.height
                                contentWidth: footRow.width
                                contentHeight: footRow.height
                                flickableDirection: Flickable.HorizontalFlick
                                boundsBehavior: Flickable.StopAtBounds
                                interactive: footStrip.contentWidth > footStrip.width + 0.5
                                clip: footStrip.interactive
                                // More of the row to the right (a phone): it fades into the card, so
                                // a cut chip reads as "scroll", not as a stray mark.
                                Rectangle {
                                    objectName: "chatComposerFootFade"
                                    z: 1
                                    x: footStrip.contentX + footStrip.width - width
                                    width: 24
                                    height: footRow.height
                                    visible: footStrip.interactive && footStrip.contentX + footStrip.width < footStrip.contentWidth - 1
                                    gradient: Gradient {
                                        orientation: Gradient.Horizontal
                                        GradientStop { position: 0; color: Theme.bgSunken.alpha(0) }
                                        GradientStop { position: 1; color: Theme.bgSunken }
                                    }
                                }
                                Row {
                                    id: footRow
                                    spacing: Theme.space1
                                    // A new conversation about the notebook: the page that goes along.
                                    BChip {
                                        objectName: root.t3Look ? "chatPage" : ""
                                        anchors.verticalCenter: parent.verticalCenter
                                        visible: root.path === "" && root.page !== ""
                                        width: Math.min(implicitWidth, 220)
                                        size: "small"
                                        iconName: "file-text"
                                        text: root.page
                                        removable: true
                                        Accessible.name: qsTr("The page %1 goes along").arg(root.page)
                                        onRemoveClicked: root.page = ""
                                    }
                                    // Who answers and its model (T3 Code's model picker).
                                    T.AbstractButton {
                                        id: modelButton
                                        objectName: "chatModelButton"
                                        readonly property string agent: root.path !== "" ? root.partnerHere : root.newPartner
                                        readonly property var model: root.chats.agentModel(root.path, modelButton.agent, root.chats.agentSerial)
                                        readonly property string modelName: AppController.routeText(modelButton.model, "name")
                                        visible: root.chats.isAgent(modelButton.agent) || root.partners.length > 0
                                        anchors.verticalCenter: parent.verticalCenter
                                        implicitWidth: modelRow.implicitWidth + 2 * Theme.space2
                                        implicitHeight: Theme.touchUi ? Theme.touchTarget : Theme.controlHeightSm
                                        hoverEnabled: true
                                        focusPolicy: Theme.touchUi ? Qt.StrongFocus : Qt.TabFocus
                                        text: modelButton.modelName !== "" ? qsTr("%1 · %2").arg(root.partnerName(modelButton.agent)).arg(modelButton.modelName)
                                                                           : root.partnerName(modelButton.agent)
                                        Accessible.role: Accessible.Button
                                        Accessible.name: qsTr("Who answers and its model: %1").arg(modelButton.text)
                                        onClicked: modelPicker.openAt(modelButton)
                                        background: Rectangle {
                                            radius: Theme.radius
                                            color: modelButton.down || modelPicker.opened ? Theme.bgPressed : modelButton.hovered ? Theme.bgHover : "transparent"
                                            BFocusRing {
                                                visible: modelButton.visualFocus
                                                targetRadius: Theme.radius
                                            }
                                        }
                                        contentItem: Item {
                                            RowLayout {
                                                id: modelRow
                                                anchors.centerIn: parent
                                                spacing: Theme.space1
                                                BIcon {
                                                    name: "sparkles"
                                                    size: Theme.iconSizeSm
                                                    color: Theme.agent
                                                }
                                                BText {
                                                    objectName: "chatModelButtonText"
                                                    text: modelButton.text
                                                    // (In ink at the controls' size — UX benchmark round 4: "the
                                                    // model/mode chips are small, low-contrast"; round 5, at
                                                    // Label size still "small and grey": a button's size.)
                                                    font.pixelSize: Theme.textControl
                                                    font.weight: Theme.weightMedium
                                                    color: Theme.fg
                                                }
                                                BIcon {
                                                    name: "chevron-down"
                                                    size: Theme.iconSizeSm
                                                    color: Theme.fgFaint
                                                }
                                            }
                                        }
                                    }
                                    // How an agent's questions are answered (T3 Code's access).
                                    T.AbstractButton {
                                        id: footApprovals
                                        objectName: "chatComposerApprovals"
                                        anchors.verticalCenter: parent.verticalCenter
                                        visible: root.chats.isAgent(modelButton.agent)
                                        implicitWidth: approvalsRow.implicitWidth + 2 * Theme.space2
                                        implicitHeight: Theme.touchUi ? Theme.touchTarget : Theme.controlHeightSm
                                        hoverEnabled: true
                                        focusPolicy: Theme.touchUi ? Qt.StrongFocus : Qt.TabFocus
                                        text: root.approvalsLabel(root.approvalsHere)
                                        Accessible.role: Accessible.Button
                                        Accessible.name: qsTr("Approvals: %1").arg(footApprovals.text)
                                        onClicked: approvalsMenu.popup(footApprovals, 0, -approvalsMenu.implicitHeight - Theme.space1)
                                        // (A filled chip as the model's button's neighbour, its words in ink at
                                        // Label size — DESIGN.md "The State Label Rule"; round 4: low contrast.)
                                        background: Rectangle {
                                            radius: Theme.radius
                                            color: footApprovals.down || approvalsMenu.opened ? Theme.bgPressed
                                                   : footApprovals.hovered ? Theme.bgHover : Theme.bgElevated
                                            BFocusRing {
                                                visible: footApprovals.visualFocus
                                                targetRadius: Theme.radius
                                            }
                                        }
                                        contentItem: Item {
                                            RowLayout {
                                                id: approvalsRow
                                                anchors.centerIn: parent
                                                spacing: Theme.space1
                                                BIcon {
                                                    name: "shield-check"
                                                    size: Theme.iconSizeSm
                                                    color: Theme.fgMuted
                                                }
                                                BText {
                                                    objectName: "chatComposerApprovalsText"
                                                    text: footApprovals.text
                                                    font.pixelSize: Theme.textControl
                                                    font.weight: Theme.weightMedium
                                                    color: Theme.fg
                                                }
                                            }
                                        }
                                    }
                                    // The agent's other options (effort, mode, fast …), its usage and limits.
                                    ChatAgentOptions {
                                        id: footOptions
                                        readonly property list<Item> items: footOptions.children
                                        objectName: "chatComposerOptions"
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: root.rowWidth(footOptions.items, footOptions.spacing)
                                        shown: root.t3Look
                                        skipModel: true
                                        flat: true
                                        path: root.path
                                        partner: modelButton.agent
                                    }
                                }
                            }
                            BIconButton {
                                id: footAttach
                                objectName: root.t3Look ? "chatAttach" : ""
                                visible: root.canAttach
                                size: "small"
                                label: qsTr("Add a picture")
                                iconName: "paperclip"
                                onClicked: root.attachFrom(footAttach)
                            }
                            BIconButton {
                                objectName: root.t3Look ? "chatDictate" : ""
                                visible: root.chats.dictationAvailable
                                size: "small"
                                enabled: !(root.chats.recognizing && root.dictating)
                                variant: root.chats.listening && root.dictating ? "secondary" : "ghost"
                                iconColor: root.chats.listening && root.dictating ? Theme.danger : Theme.fgMuted
                                label: root.chats.listening && root.dictating ? qsTr("Stop dictating (Enter); Esc throws it away")
                                       : root.chats.recognizing && root.dictating ? qsTr("Transcribing…")
                                       : qsTr("Dictate")
                                iconName: root.chats.listening && root.dictating ? "square" : "mic"
                                onClicked: root.toggleDictation()
                            }
                            BButton {
                                id: t3Send
                                objectName: root.t3Look ? (root.sendStops ? "chatStop" : root.busyHere ? "chatQueue" : "chatSend") : ""
                                size: "small"
                                round: true
                                // (UX benchmark round 4: Stop filled — it was a small grey square —; Send
                                // coral only with something to send — empty, its faded coral read as the
                                // selected thread's row —, a quiet outlined circle then.)
                                variant: root.sendStops || root.hasText ? "primary" : "secondary"
                                iconName: root.sendStops ? "square" : root.busyHere ? "clock" : "arrow-up"
                                enabled: root.sendStops || root.hasText
                                Accessible.name: root.sendLabel
                                onClicked: root.sendOrStop()
                                BToolTip {
                                    visible: t3Send.hovered && !Theme.touchUi
                                    text: root.sendStops ? qsTr("Stop the agent (Esc)")
                                          : root.busyHere ? qsTr("Send when the agent finishes (Enter; Ctrl+Enter sends it now)")
                                          : qsTr("Send (Enter)")
                                }
                            }
                        }
                    }
                }
                // Where the thread works (CodeView's: Local / New worktree, the branch).
                Loader {
                    objectName: "chatContextStrip"
                    Layout.fillWidth: true
                    active: root.t3Look && root.contextStrip !== null
                    visible: active
                    sourceComponent: root.contextStrip
                }
            }
            // Agenci, a new thread on a wide window: the question and the composer one group in the
            // middle of the pane (T3 Code's new thread; UX benchmark round 2: the composer sat low
            // under a large empty area) — this room under the composer is what centres them. Phones
            // keep the composer at the bottom, by the thumb (the keyboard takes the room anyway).
            Item {
                objectName: "chatCentreRoom"
                Layout.fillWidth: true
                Layout.preferredHeight: root.centredStart
                                        ? Math.max(0, Math.round((conversationPane.height - threadArea.y - emptyColumn.implicitHeight
                                                                  - composer.implicitHeight - composer.sideMargin - Theme.space1) / 2))
                                        : 0
            }
        }

        // ---- Its side chat (/btw) ----------------------------------------------------------------
        Rectangle {
            visible: root.sideOpen && root.sideBeside && root.conversationShown
            Layout.fillHeight: true
            implicitWidth: 1
            color: Theme.borderSubtle
        }
        ChatSidePane {
            id: sidePane
            objectName: "chatSidePane"
            visible: root.sideOpen && root.conversationShown
            Layout.fillHeight: true
            Layout.fillWidth: !root.sideBeside
            Layout.preferredWidth: root.sideBeside ? Math.min(440, Math.max(340, root.width * 0.32)) : -1
            path: root.sidePath
            conversation: root.path
            onCloseRequested: root.closeSide()
            onBroughtIn: (markdown) => root.bringIn(markdown)
        }
    }
}
