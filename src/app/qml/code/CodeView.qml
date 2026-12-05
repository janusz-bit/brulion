pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic as C
import QtQuick.Layouts
import QtQuick.Templates as T
import Brulion

// CodeView — route "code", Code mode's main view (docs/CODE.md, docs/UI.md "Code mode"), as T3 Code:
// an AI agent's thread of a project — the conversation (ChatView as a thread: routeView "code", no
// list; CodeSidebar lists the threads) with, beside it, the Changes panel (GitChangesPanel: the
// project's working tree against git, a turn's changes, commit / push / pull request; a diff open in
// it widens it, `diffWide`) and under both the Terminal panel (TerminalPanel: the thread's terminals — TerminalRegistry keeps them, running,
// while another thread is shown —; the project's script buttons run there).
//
//   {view: "code"}                                   a new thread of the last project used (or the first)
//   {view: "code", new: true, project, env?}         a new thread of `project` (env "local" / "worktree")
//   {view: "code", new: true, project, worktree, branch, pr?}   … in that worktree (on that pull request)
//   {view: "code", path: "AI/….md"}                  a thread
//   {view: "code", addProject: true}                 … and the folder picker (the palette's "Add a project…")
//   {view: "code", cloneRepository: true}            … and "Clone a repository…" (CodeCloneDialog)
//
// The header: the project (for a new thread a menu of them), the thread's name (editable: a double
// click, F2), where it works — a thread: its branch (the branch picker, Ctrl+Shift+G: switch, create,
// check out a pull request); a new thread: Local / New worktree (from a base branch) / an existing
// worktree (Ctrl+Shift+X), the project's default from CodeProjects.newThreadEnv — the project's
// script buttons, "Open in…" (CodeOpenIn, Ctrl+O) and the panels' toggles (kept per device:
// "code/changesOpen" Ctrl+D, "code/terminalOpen"). A new worktree is made before the first message
// is sent; the project's scripts that run then run in its terminal, and those to wait for hold the
// message (CodeSetupBanner) until they ended well — or the user sends it anyway.
// The right panel has tabs (CodePanelTabs, kept in "code/rightTab"): Changes, Files (CodeFilesPanel:
// the file viewer — openFileInViewer(path, line) opens a file there: the picker's, a search result's,
// a link of the agent's answer, the other panels'), Search (CodeSearchPanel); docs/CODE-FILES.md.
// In Agenci (the new look, `newLook`; docs/UI.md "Code mode" → "A thread in Agenci") as T3 Code: the
// header is the breadcrumb "project / thread" with the actions on its right (a thread's own in its
// "⋯" menu), and where the thread works sits under the composer (ChatView's `contextStrip`: Local /
// New worktree / a worktree, and the branch).
// Agenci is the new look's one place of AI (docs/UI.md "Code mode" → "Notes in Agenci"): besides a
// project's threads it shows the conversations about the notebook — "Notes" (CodeProjects.notesId) in
// a project's place: a conversation of the AI chat (no `project:` in its page), answered by the
// assistant or an agent with the notebook's tools, about a page that goes along —, no changes,
// terminal, scripts or worktree with it. A new conversation's "Where" (the breadcrumb's first part)
// chooses: Notes (a helper with the notebook) or a project (an agent in its folder, without it).
//   {view: "code", new: true, project: ":notes", page?, prompt?, fromLink …}   the AI chat's new one
//   {view: "code", path: "AI/….md"}                  … a conversation about the notebook too
// A project of another computer (its threads run there, docs/CODE.md "Threads on the phone"): the
// computer's name in the header, no terminal, editor or scripts here, and CodeRemoteChanges — that
// computer's changes of the thread, its commit, push, pull request and the turn's revert asked there
// — in place of the Changes panel (under the thread when narrow, opened with the changes' toggle).
FocusScope {
    id: root

    property var route: ({})
    readonly property string path: AppController.routeText(root.route, "path")
    readonly property string routeProject: AppController.routeText(root.route, "project")
    /// Where the thread works ({project, projectName, worktree, branch, folder, known, exists}).
    property var place: ({})
    readonly property string lastProject: "" + AppSettings.value("code/lastProject", "")
    /// Agenci in the new look: conversations about the notebook are its too (Notes).
    readonly property bool notesShown: Theme.newLook
    /// The thread's project, else the new thread's: the route's, the last one used, the first. (The
    /// new look: a conversation without one is about the notebook — Notes —, as a new one is when no
    /// project is.)
    readonly property string project: root.path !== "" ? (AppController.routeText(root.place, "project") !== ""
                                                           ? AppController.routeText(root.place, "project")
                                                           : root.notesShown ? Workspace.projects.notesId : "")
                                      : root.routeProject !== "" && root.knownPlace(root.routeProject) ? root.routeProject
                                      : root.lastProject !== "" && root.knownPlace(root.lastProject) ? root.lastProject
                                      : root.firstProject()
    /// A conversation about the notebook (Notes): no project, folder or git.
    readonly property bool notes: Workspace.projects.isNotes(root.project)
    readonly property string projectName: root.notes ? qsTr("Notes")
                                          : root.path !== "" ? AppController.routeText(root.place, "projectName")
                                          : Workspace.projects.nameOf(root.project)
    readonly property string projectFolder: Workspace.projects.folderOf(root.project)
    /// Where it works: a thread's folder; a new thread's — the worktree it will work in (an existing
    /// one chosen, or the one just made for it), else the project's.
    readonly property string folder: root.path !== "" ? AppController.routeText(root.place, "folder")
                                     : root.envMode === "existing" && root.envWorktree !== "" ? root.envWorktree
                                     : root.envMode === "worktree" && root.madeWorktree !== "" ? root.madeWorktree
                                     : root.projectFolder
    readonly property string branch: AppController.routeText(root.place, "branch")
    readonly property bool worktree: AppController.routeText(root.place, "worktree") !== ""
    /// The project is another computer's: its name, the thread's worktree there.
    readonly property bool remote: root.path !== "" ? AppController.routeFlag(root.place, "remote")
                                                    : Workspace.projects.isRemote(root.project)
    /// … its folder there (a new worktree's base is picked among its branches there).
    readonly property string remotePath: AppController.routeText(Workspace.projects.project(root.project), "remotePath")
    readonly property string host: root.path !== "" ? AppController.routeText(root.place, "host")
                                                    : AppController.routeText(Workspace.projects.project(root.project), "host")
    /// Narrow (a phone): the other computer's changes under the thread — or this device's right
    /// panel in the thread's place —, only when asked for (not kept).
    property bool remoteChangesShown: false
    /// The branch checked out in the folder now (the Changes panel's git).
    readonly property string currentBranch: changes.git.branch
    readonly property list<var> scripts: AppController.routeList(Workspace.projects.project(root.project), "scripts")
    property bool changesOpen: AppSettings.value("code/changesOpen", true) !== false
    property bool terminalOpen: AppSettings.value("code/terminalOpen", false) === true
    /// A worktree is being made for the new thread's first message.
    property bool makingWorktree: false
    readonly property string title: root.path !== "" ? chat.title : root.notes ? qsTr("New conversation")
                                    : root.projectName !== "" ? qsTr("New thread") : qsTr("Code")
    readonly property bool wide: root.width >= 900
    /// A phone or a narrow window: the header keeps the project, where the thread works and the
    /// toggles (the scripts in their menu, no title — the top bar has it); the right panel, when
    /// shown, takes the thread's place (its toggle goes back).
    readonly property bool narrow: root.width < 640
    /// A file's diff shows in the Changes panel on a wide window: the panel widens to 45 % of the room
    /// (at least 560 px, the thread keeping 480 — DESIGN.md "Layout" → "Agents").
    readonly property bool diffWide: root.wide && root.rightTab === "changes" && changes.showDiff && !changes.diffAuto
    readonly property real diffPanelWidth: Math.max(420, Math.min(Math.max(560, Math.round(split.width * 0.45)), split.width - 480))
    /// Agenci in the new look: T3 Code's layout (see the header).
    readonly property bool newLook: Theme.newLook
    /// Agenci on a wide window: the header's toggles with their names — "Changes 2", "Terminal" — and
    /// the rest under "⋯" (UX benchmark round 4: eight small unlabelled icons beside the breadcrumb).
    readonly property bool labelledToggles: root.newLook && root.headerHosted && !root.narrow
    /// The Changes toggle's state: the right panel shown (narrow and another computer's: in the thread's place).
    readonly property bool changesToggleShown: (root.remote && !root.wide) || root.narrow ? root.remoteChangesShown : root.changesShown
    /// The strip's environment button (Ctrl+Shift+X opens its menu there).
    property Item envAnchor: null
    /// The header's parts the view's actions reach (headerContent sets them where it is made).
    property CodeThreadTitle titleRef: null
    property BChip envChipRef: null
    property CodeOpenIn openInRef: null
    property Item threadMoreRef: null
    /// The header is in the top bar (`topBar`, made there): the view's own row is not.
    property bool headerHosted: false
    /// Agenci on a wide window: the header in the top bar's title place (ShellTopBar.viewBar).
    readonly property Component topBar: root.newLook && !Theme.narrow && (Workspace.projects.count > 0 || root.notesShown)
                                        ? topBarHeader : null
    function editTitle(): void {
        if (root.titleRef !== null)
            root.titleRef.edit()
    }

    // ---- where a new thread works (T3 Code's environment) -------------------------------------------
    /// "local" (the project's folder), "worktree" (a new one, made before the first message) or
    /// "existing" (`envWorktree`, on `envBranch`).
    property string envMode: "local"
    property string envWorktree
    property string envBranch
    /// The branch a new worktree starts from ("" the project's HEAD).
    property string baseBranch
    /// The pull request a new thread works on ("#123 Title", "" none): its agent is told.
    property string pullRequest
    /// The project's worktrees (listWorktrees, for the environment menu).
    property list<var> worktrees
    /// A new thread's base branch (a new worktree's) or branch (a Local one's) is shown and picked.
    readonly property bool baseShown: root.path === "" && root.project !== "" && root.envMode !== "existing" && root.madeWorktree === ""
                                      && (!root.remote || root.envMode === "worktree") && !Workspace.projects.isScratch(root.project)
    readonly property string baseText: root.envMode === "worktree"
                                       ? qsTr("From %1").arg(root.baseBranch !== "" ? root.baseBranch : root.currentBranch !== "" ? root.currentBranch : "HEAD")
                                       : root.currentBranch !== "" ? root.currentBranch : qsTr("Branch")
    /// A thread's branch, as its folder has it now.
    readonly property string whereText: root.currentBranch !== "" ? root.currentBranch : root.worktree ? root.branch : qsTr("Local")
    /// The worktree made for the new thread (its setup may still run: the message waits).
    property string madeWorktree
    property string madeBranch

    function firstProject(): string {
        const all = Workspace.projects.list
        // (The new look: Agenci opens on a project's new thread while there is a project — an agent's
        // work is what it is for —, else on Notes; "No project", the scratch place — last in the list,
        // so first only without another —, is no project.)
        const first = all.length > 0 ? AppController.routeText(all[0], "id") : ""
        if (first !== "" && !(root.notesShown && Workspace.projects.isScratch(first)))
            return first
        return root.notesShown ? Workspace.projects.notesId : ""
    }
    /// A new thread can start in `id`: a project of the list, or Notes (the new look).
    function knownPlace(id: string): bool {
        return Workspace.projects.contains(id) || (root.notesShown && Workspace.projects.isNotes(id))
    }
    function refreshPlace(): void {
        root.place = root.path !== "" ? Workspace.chats.threadPlace(root.path) : root.noPlace
    }
    readonly property var noPlace: ({})
    function refreshRemoteChanges(): void {
        const wide = remoteWide.item as CodeRemoteChanges
        if (wide !== null)
            wide.refresh()
        const narrow = remoteNarrow.item as CodeRemoteChanges
        if (narrow !== null)
            narrow.refresh()
    }
    readonly property list<string> noStrings: []
    function setChangesOpen(on: bool): void {
        root.changesOpen = on
        AppSettings.setValue("code/changesOpen", on)
    }
    /// The Changes panel waits for something to show (docs/UI.md "Code mode" → "A thread in Agenci";
    /// UX benchmark round 2: an empty panel took a third of a new thread's width): while the folder
    /// has no change and the thread's latest turn changed nothing — a new thread, a question —, it
    /// stays closed, and the first change (the agent's edit, seen as the turn runs) opens it by
    /// itself. The toggle (Ctrl+D) shows it anyway; once shown it stays for the thread.
    property bool changesAsked: false
    readonly property bool changesEmpty: !changes.git.loaded
                                         || (changes.git.changeCount === 0
                                             && !(changes.turnMode && changes.git.compareChanges.length > 0))
    /// A turn of the thread runs: a change it makes waits for its end to open the panel by itself
    /// (UX benchmark round 5, `agent-stream`: the diff opened beside the stream narrowed it to "three
    /// columns of small text") — the Changes toggle counts the files meanwhile. (Not readonly: the
    /// self-test binds it.)
    property bool turnHolds: root.path !== "" && chat.busyHere
    /// The right panel shown (wide windows): open (the user's, kept) and something in it or asked for
    /// — what a running turn changed once it ended.
    readonly property bool changesShown: root.changesOpen && (root.changesAsked || (!root.changesEmpty && !root.turnHolds))
                                         && !root.changesFolded && !(root.turnQuiet && !root.changesAskedHere)
    /// The thread's latest turn changed no file (its changes read; not while a turn runs): the panel,
    /// on its Changes tab, would only say "No changes in this turn" — it folds to its toggle, whose
    /// count still names the uncommitted files from before (UX benchmark round 7, `agent-switch`: "a
    /// third of the width just to say 'No changes in this turn' on a question-only thread"). Set when
    /// the turn's changes are read, kept while they load (a switch of threads changes it once).
    property bool turnQuiet: false
    /// The toggle (or a tab of the panel) asked for the panel on this thread: shown even when quiet.
    property bool changesAskedHere: false
    function updateTurnQuiet(): void {
        const git = changes.git
        if (!changes.turnMode) {
            root.turnQuiet = false
        } else if (git.compareLoaded) {
            root.turnQuiet = root.rightTab === "changes" && changes.latestTurn && !changes.turnRunning
                             && git.compareError === "" && git.compareChanges.length === 0
        }
    }
    Connections {
        target: changes.git
        function onCompareChanged(): void { root.updateTurnQuiet() }
    }
    Connections {
        target: changes
        function onTurnModeChanged(): void { root.updateTurnQuiet() }
        function onLatestTurnChanged(): void { root.updateTurnQuiet() }
        function onTurnRunningChanged(): void { root.updateTurnQuiet() }
    }
    onRightTabChanged: root.updateTurnQuiet()
    /// The terminal open on a short window (less than `foldBelow` px over it for the thread): the
    /// Changes panel folds to its toggle, so the thread keeps the room (UX benchmark round 6,
    /// `agent-terminal`: "three panes plus the terminal", the answer cut under the bar). The toggle
    /// shows it beside the terminal anyway (`changesBesideTerminal`, until the terminal closes).
    readonly property int foldBelow: 640
    readonly property bool terminalFolds: root.terminalOpen && root.folder !== "" && !root.narrow && !root.terminalMaximized
                                          && rows.height - root.terminalHeight < root.foldBelow
    property bool changesBesideTerminal: false
    readonly property bool changesFolded: root.terminalFolds && !root.changesBesideTerminal
    // (Kept shown: after the change is handled — set from its own handler the binding would loop.)
    onChangesShownChanged: changesLatch.restart()
    Later {
        id: changesLatch
        onTriggered: {
            if (root.changesShown)
                root.changesAsked = true
        }
    }
    /// Ctrl+D, the header's toggle: the right panel shown or hidden (narrow: in the thread's place).
    function toggleChanges(): void {
        if ((root.remote && !root.wide) || root.narrow) {
            root.remoteChangesShown = !root.remoteChangesShown
        } else if (root.changesShown) {
            // (Folded again beside the terminal; the panel stays open for the window without it.)
            if (root.terminalFolds)
                root.changesBesideTerminal = false
            else
                root.setChangesOpen(false)
        } else {
            root.changesAsked = true
            root.changesAskedHere = true
            root.changesBesideTerminal = root.terminalFolds
            root.setChangesOpen(true)
        }
    }
    function setTerminalOpen(on: bool): void {
        root.terminalOpen = on
        AppSettings.setValue("code/terminalOpen", on)
        if (!on) {
            root.terminalMaximized = false
            root.changesBesideTerminal = false
        }
    }
    /// The terminal's height (kept in `code/terminalHeight`; the user's drag of its edge sets it).
    readonly property int savedTerminalHeight: AppSettings.value("code/terminalHeight", 260)
    readonly property real terminalHeight: Math.max(120, root.savedTerminalHeight)
    function setTerminalHeight(height: real): void {
        AppSettings.setValue("code/terminalHeight", Math.round(height))
    }
    /// The terminal over the thread and its Changes panel (its bar's maximize toggle; not kept).
    property bool terminalMaximized: false
    // ---- The right panel's tabs, the file viewer, the picker, the search (docs/CODE-FILES.md) ----
    /// "changes" | "files" | "search".
    property string rightTab: "" + AppSettings.value("code/rightTab", "changes")
    /// The Files and Search tabs are made once first shown.
    property bool filesWanted: root.rightTab === "files"
    property bool searchWanted: root.rightTab === "search"
    /// A file to show once the Files tab is there.
    property string pendingFile
    property int pendingFileLine: 0
    function showRightTab(tab: string): void {
        root.rightTab = tab
        AppSettings.setValue("code/rightTab", tab)
        if (tab === "files")
            root.filesWanted = true
        else if (tab === "search")
            root.searchWanted = true
        if (root.narrow) {
            root.remoteChangesShown = true
        } else if (!root.changesShown) {
            root.changesAsked = true
            root.changesAskedHere = true
            root.changesBesideTerminal = root.terminalFolds
            root.setChangesOpen(true)
        }
    }
    /// Open `path` (relative to the thread's folder, or absolute inside it) in the Files tab, at
    /// `line` (0: the top) — the Changes panel's, the terminal's and the chat's links come here.
    function openFileInViewer(path: string, line: int): void {
        const relative = CodeFiles.relativePath(root.folder, path)
        if (relative === "") {
            AppController.toast(qsTr("That file is not in the thread's folder."), "warning")
            return
        }
        root.pendingFile = relative
        root.pendingFileLine = line
        root.showRightTab("files")
        root.applyPendingFile()
    }
    /// The thread's files may have changed (an answer was written): the index and the file shown
    /// read again.
    function filesChanged(): void {
        CodeFiles.refresh(root.folder)
        const panel = filesLoader.item as CodeFilesPanel
        if (panel !== null)
            panel.reload()
    }
    function applyPendingFile(): void {
        const panel = filesLoader.item as CodeFilesPanel
        if (panel === null || root.pendingFile === "")
            return
        panel.open(root.pendingFile, root.pendingFileLine)
        root.pendingFile = ""
    }
    /// The file picker (Ctrl+P), `query` typed in it.
    function openFilePicker(query: string): void {
        if (root.folder === "")
            return
        pickerLoader.active = true
        const picker = pickerLoader.item as CodeFilePicker
        if (picker === null)
            return
        picker.recent = Js.nonEmptyStrings(Js.split("" + AppSettings.value(CodeFiles.recentKey(root.folder), ""), "\n"))
        picker.openWith(query)
    }
    function openInEditorAt(path: string): void {
        const abs = CodeFiles.absolutePath(root.folder, path)
        if (abs === "" || !Workspace.projects.openInEditor(abs))
            AppController.toast(qsTr("The editor could not be started: set its command in Settings → AI → Code mode."), "error")
    }
    /// The project search (Ctrl+Shift+F), its field focused.
    function openSearch(): void {
        if (root.folder === "")
            return
        root.showRightTab("search")
        searchFocus.restart()
    }
    Later {
        id: searchFocus
        onTriggered: {
            const panel = searchLoader.item as CodeSearchPanel
            if (panel !== null)
                panel.focusField("")
        }
    }
    Connections {
        target: AppController
        // (The palette's and the keys' "Go to file…" and "Search in the project", AppShell.runShortcut;
        // not while the terminal has the keyboard.)
        function onUiActionRequested(action: string) {
            if (!root.visible || terminalLoader.activeFocus)
                return
            if (action === "code:findFile")
                root.openFilePicker("")
            else if (action === "code:search")
                root.openSearch()
        }
    }
    /// The route's choice of where a new thread works, else the project's default (newThreadEnv).
    function resetEnvironment(): void {
        const env = AppController.routeText(root.route, "env")
        root.envWorktree = AppController.routeText(root.route, "worktree")
        root.envBranch = AppController.routeText(root.route, "branch")
        root.envMode = root.envWorktree !== "" ? "existing"
                     : env === "local" || env === "worktree" ? env
                     : Workspace.projects.newThreadEnv(root.project)
        root.baseBranch = ""
        root.madeWorktree = ""
        root.madeBranch = ""
        root.pullRequest = AppController.routeText(root.route, "pr")
        root.settingUp = ""
        root.setupSession = null
        root.setupCommands = root.noStrings
        root.setupNames = root.noStrings
    }
    function setEnvironment(mode: string, worktree: string, branch: string): void {
        if (mode !== "worktree") {
            root.madeWorktree = ""
            root.madeBranch = ""
        }
        root.envMode = mode
        root.envWorktree = worktree
        root.envBranch = branch
        root.applyEnvironment()
    }
    /// ChatView's new thread works where the environment says (an existing worktree: there; a new
    /// one: once made).
    function applyEnvironment(): void {
        if (root.path !== "")
            return
        chat.newWorktree = root.envMode === "existing" ? root.envWorktree : ""
        chat.newBranch = root.envMode === "existing" ? root.envBranch : ""
        chat.newPullRequest = root.pullRequest
    }
    /// The project's defaults for a new thread: its agent (when it is one set up here).
    function applyDefaults(): void {
        if (root.path === "")
            root.applyEnvironment()
        const agent = AppController.routeText(Workspace.projects.project(root.project), "agent")
        if (root.path === "" && agent !== "" && Workspace.chats.partnerLabel(agent) !== "")
            chat.newPartner = agent
    }
    /// The first message goes: in the worktree made for it, told of its pull request.
    function sendNow(): void {
        if (root.envMode === "worktree") {
            chat.newWorktree = root.madeWorktree
            chat.newBranch = root.madeBranch
        }
        chat.newPullRequest = root.pullRequest
        chat.send()
    }
    function envLabel(): string {
        if (root.envMode === "worktree")
            return qsTr("New worktree")
        if (root.envMode === "existing")
            return qsTr("Worktree: %1").arg(root.envBranch !== "" ? root.envBranch : root.envWorktree)
        return qsTr("Local")
    }

    // ---- scripts in the terminal ----------------------------------------------------------------------
    /// Runs `command` in a new tab of the thread's terminal (opened when hidden).
    function runScript(command: string, name: string): void {
        root.setTerminalOpen(true)
        root.pendingCommands = Js.appendedString(root.pendingCommands, command)
        root.pendingNames = Js.appendedString(root.pendingNames, name)
        root.runPending()
    }
    /// A script of the project run (its button, the menu, its shortcut), with its preview opened when
    /// it says so (T3 Code's autoOpenPreview — in the system's browser: Brulion has none of its own).
    function runScriptById(id: string): void {
        const preview = root.scriptField(id, "autoOpenPreview") === "true" ? root.scriptField(id, "previewUrl") : ""
        root.runProjectScript(root.scriptField(id, "command"), root.scriptField(id, "name"), preview)
    }
    /// A script of the project serves a preview (its address in the scripts' menu).
    function hasPreview(): bool {
        for (let i = 0; i < root.scripts.length; ++i)
            if (AppController.routeText(root.scripts[i], "previewUrl") !== "")
                return true
        return false
    }
    /// A script of root.scripts run (its button, the menu, its shortcut): `preview` (previewOf()) opened
    /// too when it says so (T3 Code's autoOpenPreview — in the system's browser: Brulion has none of its
    /// own).
    function runProjectScript(command: string, name: string, preview: string): void {
        if (command === "")
            return
        root.runScript(command, name)
        if (preview !== "")
            Qt.openUrlExternally(preview)
    }
    function scriptField(id: string, field: string): string {
        return Workspace.projects.scriptField(root.project, id, field)
    }
    /// One field of the project's setup scripts waited for or not (CodeProjects.setupList).
    function setupOf(field: string, waited: bool): list<string> {
        return Workspace.projects.setupList(root.project, field, waited)
    }
    /// The scripts asked for, run once the thread's terminal panel is there.
    property list<string> pendingCommands
    property list<string> pendingNames
    function runPending(): void {
        const panel = terminalLoader.item as TerminalPanel
        if (panel === null || panel.threadKey !== root.terminalKey)
            return
        if (!panel.available) {
            root.pendingCommands = root.noStrings
            root.pendingNames = root.noStrings
            if (root.settingUp === "running") {
                AppController.toast(qsTr("No terminal on this device: the worktree's setup scripts did not run."), "warning")
                root.finishSetup()
            }
            return
        }
        while (root.pendingCommands.length > 0) {
            const command = root.pendingCommands[0]
            const name = root.pendingNames.length > 0 ? root.pendingNames[0] : ""
            root.pendingCommands = Js.removedStringAt(root.pendingCommands, 0)
            root.pendingNames = Js.removedStringAt(root.pendingNames, 0)
            panel.run(command, name)
        }
        root.runNextSetup()
    }
    /// Whose terminals the panel shows (TerminalRegistry: a thread's stay, running, while another
    /// thread is shown): the thread's page, a new thread's folder until its first message.
    readonly property string terminalKey: root.path !== "" ? root.path : root.folder
    /// The panel is made the first time it is shown, then kept.
    property bool terminalWanted: false
    onTerminalOpenChanged: root.followFolder()
    function followFolder(): void {
        if (root.terminalOpen)
            root.terminalWanted = true
    }
    /// A terminal command of the palette or its shortcut (CommandModel's "terminal.*", uiAction
    /// "terminal:…"): the panel shown (made) first; `terminal:toggle` shows or hides it.
    property string pendingTerminalAction
    function terminalAction(action: string): void {
        if (!Js.startsWith(action, "terminal:") || !root.visible)
            return
        if (action === "terminal:toggle" && root.terminalOpen) {
            root.setTerminalOpen(false)
            chat.forceActiveFocus()
            return
        }
        root.setTerminalOpen(true)
        root.pendingTerminalAction = action
        root.runTerminalAction()
    }
    function runTerminalAction(): void {
        const panel = terminalLoader.item as TerminalPanel
        const action = root.pendingTerminalAction
        if (action === "" || panel === null)
            return
        root.pendingTerminalAction = ""
        switch (action) {
        case "terminal:new": panel.newTerminal(); break
        case "terminal:splitRight": panel.split(Qt.Horizontal); break
        case "terminal:splitDown": panel.split(Qt.Vertical); break
        case "terminal:close": panel.closeCurrent(); break
        case "terminal:next": panel.focusNext(1); break
        case "terminal:previous": panel.focusNext(-1); break
        default: panel.focusTerminal(); break
        }
    }
    Connections {
        target: AppController
        function onUiActionRequested(action: string) { root.terminalAction(action) }
    }
    Connections {
        target: chat
        // A new thread's first message made its page (the route follows a moment later): its
        // terminals — keyed by its folder until now — are the thread's.
        function onPathChanged() {
            if (root.path === "" && chat.path !== "" && root.folder !== "")
                TerminalRegistry.rekey(root.folder, chat.path)
        }
    }

    // ---- a new worktree's setup (T3 Code's runOnWorktreeCreate) -----------------------------------------
    /// "" none, "running" (the message waits for the scripts), "failed" (the user decides).
    property string settingUp
    property string setupDetail
    /// The scripts to wait for not started yet, and the one that runs now.
    property list<string> setupCommands
    property list<string> setupNames
    property TerminalSession setupSession: null
    property string setupName
    /// The worktree is made: its setup scripts start (those not waited for at once, the others one
    /// after another), and the message goes now or once the waited ones ended.
    function startSetup(): void {
        if (Workspace.projects.setupCount(root.project) === 0) {
            root.sendNow()
            return
        }
        const commands = root.setupOf("command", false)
        root.pendingCommands = Js.concatStrings(root.pendingCommands, commands)
        const names = root.setupOf("name", false)
        root.pendingNames = Js.concatStrings(root.pendingNames, names)
        root.setupCommands = root.setupOf("command", true)
        root.setupNames = root.setupOf("name", true)
        root.setTerminalOpen(true)
        if (root.setupCommands.length === 0) {
            root.runPending()
            root.sendNow()
            return
        }
        root.setupDetail = root.setupNames.join(", ")
        root.settingUp = "running"
        root.runPending()
    }
    function runNextSetup(): void {
        const panel = terminalLoader.item as TerminalPanel
        if (root.settingUp !== "running" || root.setupSession !== null || panel === null || panel.threadKey !== root.terminalKey)
            return
        if (root.setupCommands.length === 0) {
            root.finishSetup()
            return
        }
        const command = root.setupCommands[0]
        root.setupName = root.setupNames.length > 0 ? root.setupNames[0] : command
        root.setupCommands = Js.removedStringAt(root.setupCommands, 0)
        root.setupNames = Js.removedStringAt(root.setupNames, 0)
        panel.run(command, root.setupName)
        root.setupSession = panel.currentSession
        if (root.setupSession === null)
            root.setupFailed(qsTr("%1: it did not start").arg(root.setupName))
    }
    function setupFailed(why: string): void {
        root.setupSession = null
        root.setupDetail = why
        root.settingUp = "failed"
    }
    /// The setup is over (or skipped): the message goes.
    function finishSetup(): void {
        root.settingUp = ""
        root.setupSession = null
        root.setupCommands = root.noStrings
        root.setupNames = root.noStrings
        root.sendNow()
    }
    Connections {
        target: root.setupSession
        function onExited(exitCode: int) {
            if (exitCode !== 0) {
                root.setupFailed(qsTr("%1: exit code %2").arg(root.setupName).arg(exitCode))
                return
            }
            root.setupSession = null
            root.runNextSetup()
        }
        function onErrorStringChanged() {
            const session = root.setupSession
            if (session !== null && session.errorString !== "")
                root.setupFailed(root.setupName + ": " + session.errorString)
        }
    }

    // ---- branches and pull requests -----------------------------------------------------------------
    /// Why the folder's branch cannot be switched now ("" it can): never under an agent at work.
    function switchBlocked(): string {
        if (!Workspace.projects.gitAvailable)
            return qsTr("git is not on this computer.")
        if (root.path !== "" && chat.busyHere)
            return qsTr("The agent works in this thread: switch the branch once its turn ended.")
        if (Workspace.chats.runningIn(root.folder))
            return qsTr("Another thread works in this folder: switch the branch once its turn ended.")
        return ""
    }
    function openBranches(): void {
        // (Another computer's project: a new worktree's base among its branches there.)
        if (root.remote && root.path === "" && root.envMode === "worktree") {
            branchPicker.openFor(root.remotePath, "base", "")
            return
        }
        if (root.folder === "")
            return
        if (root.path === "" && root.envMode === "worktree")
            branchPicker.openFor(root.projectFolder, "base", "")
        else
            branchPicker.openFor(root.folder, "switch", root.switchBlocked())
    }
    function branchPicked(name: string, remote: bool, worktree: string): void {
        if (branchPicker.mode === "base") {
            root.baseBranch = name
            return
        }
        // A branch checked out in another worktree: the thread works there.
        if (worktree !== "" && worktree !== root.folder) {
            const own = worktree === root.projectFolder
            if (root.path !== "") {
                Workspace.chats.setThreadWorktree(root.path, own ? "" : worktree, own ? "" : name)
                root.refreshPlace()
            } else {
                root.setEnvironment(own ? "local" : "existing", own ? "" : worktree, own ? "" : name)
            }
            return
        }
        if (worktree === root.folder && !remote)
            return // (the branch checked out here)
        const blocked = root.switchBlocked()
        if (blocked !== "") {
            AppController.toast(blocked, "warning")
            return
        }
        root.switching = Workspace.projects.switchBranch(root.folder, name)
    }
    property bool switching: false
    Connections {
        target: Workspace.projects
        function onBranchSwitched(folder: string, branch: string, ok: bool, message: string) {
            if (!root.switching || folder !== root.folder)
                return
            root.switching = false
            AppController.toast(ok ? qsTr("Now on %1").arg(branch) : message, ok ? "success" : "error")
            // (A thread with a worktree of its own: its page names the branch.)
            if (ok && root.path !== "" && root.worktree)
                Workspace.chats.setThreadWorktree(root.path, root.folder, branch)
            changes.git.refresh()
            root.refreshPlace()
        }
        function onWorktreesListed(project: string, worktrees: list<var>, error: string) {
            if (project === root.project)
                root.worktrees = worktrees
        }
    }
    function pullRequestReady(number: int, folder: string, branch: string, prTitle: string): void {
        const what = prTitle !== "" ? "#" + number + " " + prTitle : "#" + number
        if (folder !== "") {
            // In a worktree of its own: a new thread there, told which pull request it is.
            if (root.path === "") {
                root.pullRequest = what
                root.setEnvironment("existing", folder, branch)
            } else {
                AppController.navigate({ view: "code", new: true, project: root.project, worktree: folder, branch: branch, pr: what })
            }
            return
        }
        AppController.toast(qsTr("Pull request %1 checked out in the project's folder (%2)").arg(what).arg(branch), "success")
        if (root.path === "") {
            root.pullRequest = what
            root.setEnvironment("local", "", "")
        }
        changes.git.refresh()
    }

    // A tool call of the running turn ended (an edit, a command): the Changes panel looks now, not
    // at its next poll (the UX benchmark's round 1: "No changes in this turn" beside "edited 1 file").
    property int toolsSeen: 0
    Connections {
        target: chat.turn
        function onActivityChanged(): void {
            const turn = chat.turn
            const done = turn !== null ? turn.toolsDone : 0
            if (done > root.toolsSeen && chat.busyHere) {
                changes.git.refresh()
                root.refreshRemoteChanges()
            }
            root.toolsSeen = done
        }
    }

    onPathChanged: {
        // (A new thread: calm again; another thread keeps the panel as it was — the layout stays.)
        root.changesAsked = root.path !== "" && root.changesShown
        root.changesAskedHere = false
        root.refreshPlace()
        root.takeDrop()
    }
    /// Files dropped on this thread's row in the sidebar (CodeProjects.dropOnThread): its pictures go
    /// with the message, the other files are named in it.
    function takeDrop(): void {
        if (root.path === "" || !Workspace.projects.hasThreadDrop(root.path))
            return
        chat.attachFiles(Workspace.projects.takeDropPictures(root.path))
        chat.addToComposer(Workspace.projects.takeDropText(root.path))
    }
    Connections {
        target: Workspace.projects
        function onThreadDropped(path: string) {
            if (path === root.path)
                root.takeDrop()
        }
    }
    onProjectChanged: {
        if (root.path === "" && root.project !== "")
            AppSettings.setValue("code/lastProject", root.project)
    }
    onRouteChanged: {
        root.refreshPlace()
        // A new thread's route: where it works from the route or the project's default. A thread's
        // (its first message just sent): the new thread's worktree stays this view's folder until
        // `path` follows the route — `root.path` may still be the one before here — so its
        // terminal, with the setup scripts in it, stays.
        if (AppController.routeText(root.route, "path") === "") {
            chat.newWorktree = ""
            chat.newBranch = ""
            chat.newPullRequest = ""
            root.resetEnvironment()
            defaultsLater.restart()
        } else {
            root.settingUp = ""
            root.setupSession = null
        }
        if (AppController.routeFlag(root.route, "addProject"))
            folderPicker.open()
        if (AppController.routeFlag(root.route, "cloneRepository"))
            cloner.start()
    }
    // (After ChatView took the route too: its new thread's partner and place.)
    Later {
        id: defaultsLater
        onTriggered: root.applyDefaults()
    }
    Component.onCompleted: {
        root.refreshPlace()
        root.resetEnvironment()
        defaultsLater.restart()
        root.followFolder()
        if (AppController.routeFlag(root.route, "addProject"))
            folderPicker.open()
        if (AppController.routeFlag(root.route, "cloneRepository"))
            cloner.start()
    }
    // The palette's and the shortcuts' Code mode commands (CommandModel: "code:<what>").
    Connections {
        target: AppController
        function onUiActionRequested(action: string) {
            if (!root.visible || (Workspace.projects.count === 0 && !root.notesShown))
                return
            if (Js.startsWith(action, "code:script:")) {
                root.runScriptById(Js.sliceFrom(action, 12))
                return
            }
            switch (action) {
            case "code:renameThread": root.editTitle(); break
            case "code:branches": root.openBranches(); break
            case "code:environment":
                if (root.path === "")
                    envMenu.openBelow(root.newLook && root.envAnchor !== null ? root.envAnchor : root.envChipRef)
                break
            case "code:openInEditor":
                if (!root.notes && root.openInRef !== null)
                    root.openInRef.open(root.openInRef.current)
                break
            case "code:toggleChanges":
                root.toggleChanges()
                break
            }
        }
    }
    Connections {
        target: Workspace.chats
        // (A thread's worktree set or its page changed: where it works again; its answer written:
        // the changes again.)
        function onWritten(path: string) {
            if (path !== root.path)
                return
            root.refreshPlace()
            changes.git.refresh()
            root.refreshRemoteChanges()
            root.filesChanged()
        }
        // (A thread another computer's app runs: its page from there — where it works, what changed.)
        function onComputerPageChanged(path: string) {
            if (path !== root.path)
                return
            root.refreshPlace()
            root.refreshRemoteChanges()
        }
    }
    Connections {
        target: Workspace
        // (Shown before the notebook was ready: where the thread works once it is.)
        function onReadyChanged() { root.refreshPlace() }
    }
    Connections {
        target: Workspace.projects
        function onChanged() { root.refreshPlace() }
        function onSubmodulesFailed(folder: string, message: string) {
            if (folder === root.folder || folder === root.envWorktree)
                AppController.toast(qsTr("The worktree's submodules could not be checked out: %1").arg(message), "warning")
        }
        function onWorktreeCreated(project: string, folder: string, branch: string, error: string) {
            if (!root.makingWorktree || project !== root.project)
                return
            root.makingWorktree = false
            if (error !== "") {
                AppController.toast(qsTr("The worktree could not be made: %1").arg(error), "error")
                return
            }
            root.madeWorktree = folder
            root.madeBranch = branch
            root.startSetup()
        }
    }


    Rectangle {
        anchors.fill: parent
        color: Theme.bg
    }

    // ---- No project yet ------------------------------------------------------------------------
    ColumnLayout {
        anchors.centerIn: parent
        width: Math.min(parent.width - 2 * Theme.space6, 480)
        // (Agenci: Notes are there without a project.)
        visible: Workspace.projects.count === 0 && !root.notesShown
        spacing: Theme.space4
        BEmptyState {
            objectName: "codeEmpty"
            Layout.alignment: Qt.AlignHCenter
            iconName: "code"
            title: qsTr("Code mode")
            description: qsTr("Add the folder of a project. AI agents of yours — Claude Code, Codex, OpenCode — work in it with your subscription, each thread on its own (in a git worktree if you like); you see their changes, run the project's scripts in a terminal, commit and open pull requests here. Brulion notifies you when they answer or need you.")
        }
        BButton {
            objectName: "codeEmptyAddProject"
            Layout.alignment: Qt.AlignHCenter
            iconName: "folder-plus"
            text: qsTr("Add a project…")
            onClicked: folderPicker.open()
        }
        BButton {
            objectName: "codeEmptyClone"
            Layout.alignment: Qt.AlignHCenter
            visible: Workspace.projects.gitAvailable
            variant: "ghost"
            iconName: "download"
            text: qsTr("Clone a repository…")
            onClicked: cloner.start()
        }
        BButton {
            Layout.alignment: Qt.AlignHCenter
            variant: "ghost"
            visible: !Workspace.chats.agentsAvailable || AppSettings.acpAgents.length === 0
            iconName: "sparkles"
            text: qsTr("Set up an AI agent")
            onClicked: AppController.navigate({ view: "settings", section: "ai" })
        }
    }

    ColumnLayout {
        anchors.fill: parent
        visible: Workspace.projects.count > 0 || root.notesShown
        spacing: 0

        // ---- The thread's header: project, name, where it works, scripts, editor, panels --------------
        Loader {
            id: header
            Layout.fillWidth: true
            // (Never wider than the view: on a phone it would push the thread out of the window.)
            Layout.maximumWidth: root.width - 2 * Theme.space3
            Layout.leftMargin: Theme.space3
            Layout.rightMargin: Theme.space3
            Layout.topMargin: Theme.space2
            Layout.bottomMargin: Theme.space2
            visible: header.active
            active: !root.headerHosted
            sourceComponent: headerContent
        }
        Rectangle {
            visible: header.active
            Layout.fillWidth: true
            Layout.preferredHeight: 1
            color: Theme.borderSubtle
        }
        // A new worktree being set up before the first message goes (or its setup failed).
        CodeSetupBanner {
            Layout.fillWidth: true
            visible: root.settingUp !== ""
            phase: root.settingUp === "failed" ? "failed" : "running"
            detail: root.settingUp === "failed" ? root.setupDetail : root.setupName !== "" ? root.setupName : root.setupDetail
            onSendAnyway: root.finishSetup()
            onDontSend: {
                // (The message stays in the field; the worktree stays: the next Send goes there.)
                root.settingUp = ""
                root.setupSession = null
                root.setupCommands = root.noStrings
                root.setupNames = root.noStrings
            }
        }

        // ---- The thread, its changes beside it, the terminal under both ---------------------------
        // (The terminal spans the thread and the Changes panel: under the thread alone it squeezed the
        // chat column to a strip — UX benchmark round 3; DESIGN.md "Layout" → "Agents".)
        C.SplitView {
            id: rows
            Layout.fillWidth: true
            Layout.fillHeight: true
            orientation: Qt.Vertical
            // (Its own orientation: a handle left horizontal was 0 px high, the terminal's edge could
            // hardly be dragged.)
            handle: BSplitHandle { orientation: Qt.Vertical }
            // (The terminal's height as the user dragged it: kept — UX benchmark round 4.)
            onResizingChanged: {
                if (!rows.resizing && terminalLoader.visible && !root.terminalMaximized)
                    root.setTerminalHeight(terminalLoader.height)
            }

            C.SplitView {
                id: split
                // (A maximized terminal takes the thread's and the panel's room.)
                visible: !root.terminalMaximized
                C.SplitView.fillHeight: !root.terminalMaximized
                C.SplitView.minimumHeight: 200
                orientation: Qt.Horizontal
                handle: BSplitHandle {}

                C.SplitView {
                    id: column
                    visible: !(root.narrow && rightPanel.visible)
                    C.SplitView.fillWidth: true
                    C.SplitView.minimumWidth: 320
                    orientation: Qt.Vertical
                    handle: BSplitHandle { orientation: Qt.Vertical }

                    ChatView {
                        id: chat
                        objectName: "codeChat"
                        C.SplitView.fillHeight: true
                        C.SplitView.minimumHeight: 200
                        // (Notes: the route as it is — the page that goes along, a prompt, a link's draft —,
                        // naming Notes: ChatView reads where a new one goes from it.)
                        route: root.path !== "" ? root.route
                               : root.notes ? AppController.routeWith(root.route, { new: true, project: root.project }, root.newKeys)
                               : { view: "code", new: true, project: root.project }
                        routeView: "code"
                        notes: root.notes
                        showList: false
                        project: root.project
                        // (Agenci: where the thread works, under the composer — Notes: nowhere.)
                        contextStrip: root.newLook && !root.notes ? contextStrip : null
                        // (A thread's @-mentions are the folder's files; its file links open the viewer.)
                        filesFolder: root.folder
                        onFileLinkActivated: (path, line) => root.openFileInViewer(path, line)
                        wantsWorktree: root.envMode === "worktree" && !root.notes
                        onWorktreeWanted: (text) => {
                            // (While it is made or set up the message waits; made already — its setup
                            // failed and was not sent —: it goes there now.)
                            if (root.makingWorktree || root.settingUp !== "")
                                return
                            if (root.madeWorktree !== "") {
                                root.sendNow()
                                return
                            }
                            root.makingWorktree = Workspace.projects.createWorktree(root.project, text, root.baseBranch)
                            if (!root.makingWorktree)
                                AppController.toast(qsTr("No git here: the thread works in the project's folder."), "warning")
                        }
                    }
                    // Another computer's project, narrow: its changes under the thread.
                    Loader {
                        id: remoteNarrow
                        visible: active
                        active: root.remote && !root.wide && root.remoteChangesShown && root.project !== ""
                        C.SplitView.preferredHeight: 320
                        C.SplitView.minimumHeight: 160
                        sourceComponent: CodeRemoteChanges {
                            project: root.project
                            worktree: AppController.routeText(root.place, "worktree")
                            checkpoint: root.path !== "" ? Workspace.chats.lastCheckpoint(root.path, Workspace.chats.checkpointSerial) : ""
                            host: root.host
                            working: chat.busyHere
                        }
                    }
                }
                // … wide: beside it, as the Changes panel.
                Loader {
                    id: remoteWide
                    visible: active
                    active: root.remote && root.wide && root.changesOpen && root.project !== ""
                    C.SplitView.preferredWidth: 420
                    C.SplitView.minimumWidth: 260
                    sourceComponent: CodeRemoteChanges {
                        project: root.project
                        worktree: AppController.routeText(root.place, "worktree")
                        checkpoint: root.path !== "" ? Workspace.chats.lastCheckpoint(root.path, Workspace.chats.checkpointSerial) : ""
                        host: root.host
                        working: chat.busyHere
                    }
                }
                // The right panel: Changes | Files | Search.
                ColumnLayout {
                    id: rightPanel
                    objectName: "codeRightPanel"
                    visible: (root.narrow ? root.remoteChangesShown : root.changesShown) && root.folder !== "" && !root.remote
                    // (A diff open in it widens it: UX benchmark round 3, "the diff panel is narrow while half its
                // height is blank".)
                C.SplitView.preferredWidth: root.narrow ? root.width : root.diffWide ? root.diffPanelWidth : root.wide ? 420 : 320
                    C.SplitView.minimumWidth: root.narrow ? 0 : 260
                    spacing: 0
                    CodePanelTabs {
                        objectName: "codePanelTabs"
                        Layout.fillWidth: true
                        current: root.rightTab
                        onChosen: (tab) => root.showRightTab(tab)
                    }
                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 1
                        color: Theme.borderSubtle
                    }
                    Item {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        GitChangesPanel {
                            id: changes
                            objectName: "codeChanges"
                            anchors.fill: parent
                            visible: root.rightTab === "changes"
                            folder: root.folder
                            // The thread's turns' snapshots (WorkspaceChats.checkpoints): "Latest turn" / "Turn N"
                            // and their reverts.
                            checkpoints: root.path !== "" ? Workspace.chats.checkpoints(root.path, Workspace.chats.checkpointSerial)
                                                          : changes.noRows
                            // (While the agent works: its changes as they come — at each tool call that
                            // ended too, `toolsSeen` —, the latest turn "in progress" until then.)
                            pollInterval: chat.busyHere ? 2000 : 0
                            turnRunning: chat.busyHere
                            // (The thread's messages for the AI's pull request text: why it was done.)
                            onConversationWanted: changes.conversation = root.path !== "" ? Workspace.chats.threadContext(root.path) : ""
                            onActionFinished: (action, ok, message, url) => {
                                if (message !== "")
                                    AppController.toast(url !== "" ? message + "\n" + url : message, ok ? "success" : "error")
                            }
                            onOpenFile: (path, line) => Workspace.projects.openInEditor(path, line)
                            onAddToChat: (text) => chat.addReview(text)
                            onCopyText: (text) => {
                                if (pageTools.copyText(text))
                                    AppController.toast(qsTr("Copied: %1").arg(text), "success")
                            }
                            onOpenUrl: (url) => Workspace.openUrl(url)
                            // (T3 Code's AI-written commit message and pull request: the AI of the user's settings.)
                            aiAvailable: commitWriter.available
                            onWriteWithAi: (system, prompt) => {
                                if (!commitWriter.ask(system, prompt))
                                    changes.aiWritten(false, qsTr("Set up the AI first (Settings → AI)."))
                            }
                        }
                        Loader {
                            id: filesLoader
                            anchors.fill: parent
                            visible: root.rightTab === "files"
                            active: root.filesWanted
                            onLoaded: root.applyPendingFile()
                            sourceComponent: CodeFilesPanel {
                                objectName: "codeFiles"
                                folder: root.folder
                                onAddToChat: (text) => chat.addReview(text)
                                onPickRequested: (query) => root.openFilePicker(query)
                            }
                        }
                        Loader {
                            id: searchLoader
                            anchors.fill: parent
                            visible: root.rightTab === "search"
                            active: root.searchWanted
                            sourceComponent: CodeSearchPanel {
                                objectName: "codeSearchPanel"
                                folder: root.folder
                                onOpenFile: (path, line) => root.openFileInViewer(path, line)
                            }
                        }
                    }
                }
            }
            // The thread's terminals (TerminalRegistry's: kept while another thread is shown), under
            // the thread and the Changes panel; the panel made once first shown.
            Loader {
                id: terminalLoader
                visible: root.terminalOpen && root.folder !== ""
                active: root.terminalWanted
                C.SplitView.preferredHeight: root.terminalHeight
                C.SplitView.minimumHeight: 120
                C.SplitView.fillHeight: root.terminalMaximized
                onLoaded: {
                    root.runPending()
                    root.runTerminalAction()
                }
                sourceComponent: TerminalPanel {
                    objectName: "codeTerminal"
                    threadKey: root.terminalKey
                    folder: root.folder
                    shown: root.terminalOpen && root.folder !== ""
                    dark: Theme.dark
                    canMaximize: !root.narrow
                    maximized: root.terminalMaximized
                    onMaximizeToggled: root.terminalMaximized = !root.terminalMaximized
                    // (A link a program printed, Ctrl+click: opened as a note's link would be.)
                    onLinkActivated: (url) => pageTools.openLink(url, "")
                    // (A file path: the thread's own in the file viewer, another one in the editor.)
                    onFileActivated: (path, line, column) => {
                        if (CodeFiles.relativePath(root.folder, path) !== "")
                            root.openFileInViewer(path, line)
                        else if (!Workspace.projects.openInEditor(path, line))
                            AppController.toast(qsTr("The editor could not be started: set its command in Settings → AI → Code mode."), "error")
                    }
                    onAddToChat: (text) => chat.addToComposer(text)
                }
            }
        }
    }

    // The thread's header: project, name, where it works, scripts, editor, panels — in the view's own
    // row (`header`), or in Agenci on a wide window in the top bar's title place (`topBar`): one row
    // where the bar's title and the breadcrumb under it named the thread twice (UX benchmark round 2).
    Component {
        id: headerContent
        RowLayout {
            objectName: "codeHeader"
            spacing: Theme.space2
            // (CodeView's actions reach its parts: F2's rename, Ctrl+Shift+X's menu, Ctrl+O.)
            Component.onCompleted: {
                root.titleRef = titleItem
                root.envChipRef = envChip
                root.openInRef = openIn
                root.threadMoreRef = threadMore
            }

            BChip {
                id: projectChip
                objectName: root.newLook ? "" : "codeProjectChip"
                visible: !root.newLook
                // (Another computer's project: that computer's name with it.)
                iconName: root.notes ? "notebook-pen" : root.remote ? "laptop" : "folder"
                text: root.projectName === "" ? qsTr("No project")
                      : root.remote && root.host !== "" && root.path !== "" ? root.projectName + " · " + root.host
                      : root.projectName
                interactive: root.path === ""
                Accessible.name: qsTr("Project: %1").arg(projectChip.text)
                onClicked: projectMenu.popup(projectChip, 0, projectChip.height)
            }
            // Agenci: the project as the breadcrumb's first part (T3 Code's header) — a click starts a
            // new thread of it (a new thread: the projects' menu).
            T.AbstractButton {
                id: projectCrumb
                objectName: root.newLook ? "codeProjectChip" : ""
                visible: root.newLook
                Layout.maximumWidth: Math.max(80, root.width / 4)
                implicitWidth: crumbRow.implicitWidth + 2 * Theme.space1
                implicitHeight: Theme.touchUi ? Theme.touchTarget : Theme.controlHeightSm
                hoverEnabled: true
                text: root.projectName === "" ? qsTr("No project")
                      : root.remote && root.host !== "" && root.path !== "" ? root.projectName + " · " + root.host
                      : root.projectName
                Accessible.role: Accessible.Button
                Accessible.name: root.path === "" ? qsTr("Where: %1").arg(projectCrumb.text)
                                 : root.notes ? qsTr("New conversation about your notes")
                                 : qsTr("New thread in %1").arg(projectCrumb.text)
                C.ToolTip.visible: projectCrumb.hovered
                C.ToolTip.text: root.path === "" ? (root.notes ? qsTr("A helper with your notes: change to a project for an agent in its folder")
                                                               : qsTr("An agent in the project's folder, without your notes: change to Notes for a helper with them"))
                                : root.notes ? qsTr("New conversation about your notes")
                                : qsTr("New thread in %1").arg(projectCrumb.text)
                onClicked: {
                    if (root.path === "")
                        projectMenu.popup(projectCrumb, 0, projectCrumb.height)
                    else
                        AppController.navigate({ view: "code", new: true, project: root.project })
                }
                background: Rectangle {
                    radius: Theme.radiusSm
                    color: projectCrumb.down ? Theme.bgPressed : projectCrumb.hovered ? Theme.bgHover : "transparent"
                }
                contentItem: Item {
                    RowLayout {
                        id: crumbRow
                        anchors.verticalCenter: parent.verticalCenter
                        x: Theme.space1
                        width: Math.min(implicitWidth, parent.width - 2 * Theme.space1)
                        spacing: Theme.space1
                        BIcon {
                            name: root.notes ? "notebook-pen" : root.remote ? "laptop" : "folder"
                            size: Theme.iconSizeSm
                            color: Theme.fgFaint
                        }
                        BText {
                            Layout.fillWidth: true
                            text: projectCrumb.text
                            elide: Text.ElideMiddle
                            color: projectCrumb.hovered ? Theme.fg : Theme.fgMuted
                        }
                        BIcon {
                            visible: root.path === ""
                            name: "chevron-down"
                            size: Theme.iconSizeSm
                            color: Theme.fgFaint
                        }
                    }
                }
            }
            BText {
                visible: root.newLook && !root.narrow
                text: "/"
                color: Theme.fgFaint
            }
            CodeThreadTitle {
                id: titleItem
                visible: !root.narrow
                Layout.fillWidth: true
                Layout.minimumWidth: 60
                path: root.path
                text: root.title
            }
            // A thread: where it works — its folder's branch (the branch picker).
            BChip {
                id: whereChip
                objectName: root.newLook ? "" : "codeWhere"
                // (Agenci: under the composer.)
                visible: root.path !== "" && !root.newLook
                iconName: root.worktree ? "git-branch" : "hard-drive"
                text: root.whereText
                interactive: root.folder !== "" && !root.remote
                Accessible.name: qsTr("Branch: %1").arg(whereChip.text)
                C.ToolTip.visible: hovered
                C.ToolTip.text: root.worktree ? qsTr("A worktree of its own: %1").arg(root.folder)
                                              : qsTr("The project's folder: %1").arg(root.folder)
                onClicked: root.openBranches()
            }
            // A new thread: in the project's folder, in a new worktree, or in an existing one.
            BChip {
                id: envChip
                objectName: root.newLook ? "" : "codeEnvironment"
                // (A thread without a project: always a folder of its own.)
                visible: root.path === "" && root.project !== "" && !Workspace.projects.isScratch(root.project) && !root.newLook
                iconName: root.envMode === "local" ? "hard-drive" : "folder-tree"
                text: root.envLabel()
                interactive: !root.makingWorktree && root.settingUp === ""
                Accessible.name: qsTr("Where the thread works: %1").arg(envChip.text)
                onClicked: envMenu.openBelow(envChip)
            }
            // … a new worktree's base branch / a Local one's branch.
            BChip {
                id: baseChip
                objectName: root.newLook ? "" : "codeBaseBranch"
                visible: root.baseShown && !root.newLook
                iconName: "git-branch"
                text: root.baseText
                interactive: !root.makingWorktree && root.settingUp === ""
                Accessible.name: root.envMode === "worktree" ? qsTr("The new worktree's base branch: %1").arg(baseChip.text)
                                                             : qsTr("Branch: %1").arg(baseChip.text)
                onClicked: root.openBranches()
            }
            BChip {
                objectName: root.newLook ? "" : "codePullRequestChip"
                visible: root.path === "" && root.pullRequest !== "" && !root.newLook
                size: "small"
                iconName: "git-pull-request"
                text: root.pullRequest
            }
            BSpinner {
                visible: root.makingWorktree && !root.newLook
                size: Theme.iconSize
            }
            Item {
                Layout.fillWidth: true
                Layout.preferredHeight: 1
            }
            RowLayout {
                id: tools
                spacing: Theme.space1
                // The project's first scripts as buttons, all of them in the menu beside.
                Repeater {
                    model: root.remote || root.narrow ? 0 : root.scripts.length > 3 ? 2 : root.scripts.length
                    delegate: BButton {
                        id: scriptButton
                        required property int index
                        readonly property var script: root.scripts[scriptButton.index]
                        readonly property string scriptCommand: AppController.routeText(scriptButton.script, "command")
                        readonly property string scriptName: AppController.routeText(scriptButton.script, "name")
                        readonly property string scriptId: AppController.routeText(scriptButton.script, "id")
                        objectName: "codeScript_" + scriptButton.index
                        size: "small"
                        variant: "secondary"
                        iconName: AppController.routeText(scriptButton.script, "iconName")
                        text: scriptButton.scriptName
                        enabled: root.folder !== ""
                        Accessible.description: scriptButton.scriptCommand
                        onClicked: root.runScriptById(scriptButton.scriptId)
                    }
                }
                BIconButton {
                    id: scriptsMore
                    objectName: "codeScriptsMenuButton"
                    visible: (root.scripts.length > 3 || (root.narrow && root.scripts.length > 0) || root.hasPreview()) && !root.remote
                    size: "small"
                    iconName: "play"
                    label: qsTr("Scripts")
                    enabled: root.folder !== ""
                    onClicked: scriptsMenu.popup(scriptsMore, 0, scriptsMore.height)
                }
                // (Agenci: in "⋯" — the bar keeps the breadcrumb and two labelled toggles; UX benchmark
                // round 4: eight unlabelled icons competed with the breadcrumb. Made there too: Ctrl+O.)
                CodeOpenIn {
                    id: openIn
                    visible: !root.remote && !root.narrow && !root.notes && !root.newLook
                    folder: root.folder
                }
                // The old look and a phone: icon toggles; Agenci on a wide window: labelled ones.
                BIconButton {
                    objectName: root.labelledToggles ? "" : "codeTerminalToggle"
                    visible: !root.remote && !root.notes && !root.labelledToggles
                    iconName: "terminal"
                    label: root.terminalOpen ? qsTr("Hide the terminal") : qsTr("Show the terminal")
                    checked: root.terminalOpen
                    // (As Ctrl+J: shown, it has the keyboard.)
                    onClicked: root.terminalAction("terminal:toggle")
                }
                BIconButton {
                    objectName: root.labelledToggles ? "" : "codeChangesToggle"
                    visible: !root.notes && !root.labelledToggles
                    iconName: "git-compare"
                    id: changesToggle
                    label: root.changesToggleShown ? qsTr("Hide the changes") : qsTr("Show the changes")
                    shortcut: ShortcutMap.sequence("code.toggleChanges")
                    checked: root.changesToggleShown
                    onClicked: root.toggleChanges()
                    // (The panel waits closed for the first change, or was closed: how many files changed.)
                    BBadge {
                        objectName: root.labelledToggles ? "" : "codeChangesBadge"
                        visible: !root.changesToggleShown && !root.remote && changes.git.changeCount > 0
                        x: parent.width - width + 2
                        y: -2
                        count: changes.git.changeCount
                        max: 9
                        variant: "accent"
                        Accessible.ignored: true
                    }
                }
                BarToggle {
                    objectName: root.labelledToggles ? "codeChangesToggle" : ""
                    visible: !root.notes && root.labelledToggles
                    iconName: "git-compare"
                    text: qsTr("Changes")
                    count: root.remote ? 0 : changes.git.changeCount
                    // (What the count counts — the working tree, not the turn the panel shows; UX
                    // benchmark round 6: "'Changes 1' next to 'No changes in this turn' is contradictory".)
                    countName: qsTr("%n uncommitted file(s)", "", count)
                    checked: root.changesToggleShown
                    tip: count > 0 ? countName + " · " + (root.changesToggleShown ? qsTr("Hide the changes") : qsTr("Show the changes"))
                                   : root.changesToggleShown ? qsTr("Hide the changes") : qsTr("Show the changes")
                    shortcut: ShortcutMap.sequence("code.toggleChanges")
                    onClicked: root.toggleChanges()
                }
                BarToggle {
                    objectName: root.labelledToggles ? "codeTerminalToggle" : ""
                    visible: !root.remote && !root.notes && root.labelledToggles
                    iconName: "terminal"
                    text: qsTr("Terminal")
                    checked: root.terminalOpen
                    tip: root.terminalOpen ? qsTr("Hide the terminal") : qsTr("Show the terminal")
                    shortcut: ShortcutMap.sequence("terminal.toggle")
                    onClicked: root.terminalAction("terminal:toggle")
                }
                // Agenci: the thread's own actions (the old header's buttons by the conversation).
                BIconButton {
                    id: threadMore
                    objectName: "codeThreadMenuButton"
                    visible: root.newLook && (root.path !== "" || (!root.notes && !root.remote && root.folder !== ""))
                    // (A thread's speech bubble with dots, not a second "⋯" beside the top bar's More —
                    // UX benchmark round 6: "two identical '…' overflow buttons in the top bar".)
                    iconName: "message-square-more"
                    label: qsTr("Thread actions")
                    onClicked: threadMenu.popup(threadMore, threadMore.width - threadMenu.implicitWidth, threadMore.height)
                }
            }
        }
    }
    Component {
        id: topBarHeader
        Item {
            Component.onCompleted: root.headerHosted = true
            Component.onDestruction: root.headerHosted = false
            Loader {
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width
                sourceComponent: headerContent
            }
        }
    }

    // Agenci: where the thread works, under the composer (T3 Code's branch toolbar) — a thread: its
    // folder (Local / Worktree) and branch (the branch picker); a new thread: Local / New worktree / a
    // worktree of the project (Ctrl+Shift+X), and the branch or a new worktree's base.
    Component {
        id: contextStrip
        RowLayout {
            spacing: Theme.space1
            StripButton {
                id: stripEnv
                objectName: "codeEnvironment"
                visible: root.path === "" && root.project !== "" && !Workspace.projects.isScratch(root.project)
                iconName: root.envMode === "local" ? "hard-drive" : "folder-tree"
                text: root.envLabel()
                menu: true
                enabled: !root.makingWorktree && root.settingUp === ""
                Accessible.name: qsTr("Where the thread works: %1").arg(stripEnv.text)
                Component.onCompleted: root.envAnchor = stripEnv
                Component.onDestruction: if (root.envAnchor === stripEnv) root.envAnchor = null
                onClicked: envMenu.openBelow(stripEnv)
            }
            // A thread: in the project's folder or a worktree of its own.
            StripButton {
                id: stripKind
                objectName: "codeWhereKind"
                visible: root.path !== "" && root.folder !== ""
                iconName: root.worktree ? "folder-tree" : "hard-drive"
                text: root.worktree ? qsTr("Worktree") : qsTr("Local")
                tip: root.worktree ? qsTr("A worktree of its own: %1").arg(root.folder) : qsTr("The project's folder: %1").arg(root.folder)
            }
            StripButton {
                objectName: "codePullRequestChip"
                visible: root.path === "" && root.pullRequest !== ""
                iconName: "git-pull-request"
                text: root.pullRequest
            }
            BSpinner {
                visible: root.makingWorktree
                size: Theme.iconSizeSm
            }
            Item {
                Layout.fillWidth: true
                Layout.preferredHeight: 1
            }
            // The branch: a thread's (switch, create, a pull request), a new thread's base.
            StripButton {
                id: stripBranch
                objectName: root.path !== "" ? "codeWhere" : "codeBaseBranch"
                visible: root.path !== "" ? root.folder !== "" || root.remote : root.baseShown
                iconName: "git-branch"
                text: root.path !== "" ? root.whereText : root.baseText
                menu: root.path !== "" ? root.folder !== "" && !root.remote : !root.makingWorktree && root.settingUp === ""
                Accessible.name: root.path === "" && root.envMode === "worktree" ? qsTr("The new worktree's base branch: %1").arg(stripBranch.text)
                                                                                 : qsTr("Branch: %1").arg(stripBranch.text)
                onClicked: if (stripBranch.menu) root.openBranches()
            }
        }
    }
    /// A flat button of the strip: an icon, its text, a chevron when it opens a menu (`menu`), a
    /// tooltip (`tip`).
    component StripButton: T.AbstractButton {
        id: strip
        property string iconName
        property bool menu: false
        property string tip
        implicitWidth: stripRow.implicitWidth + 2 * Theme.space2
        implicitHeight: Theme.touchUi ? Theme.touchTarget : 26
        hoverEnabled: true
        focusPolicy: strip.menu ? Qt.TabFocus : Qt.NoFocus
        Accessible.role: Accessible.Button
        Accessible.name: strip.text
        Accessible.description: strip.tip
        C.ToolTip.visible: strip.tip !== "" && strip.hovered
        C.ToolTip.text: strip.tip
        background: Rectangle {
            radius: Theme.radiusSm
            color: !strip.menu ? "transparent" : strip.down ? Theme.bgPressed : strip.hovered ? Theme.bgHover : "transparent"
            BFocusRing {
                visible: strip.visualFocus
                targetRadius: Theme.radiusSm
            }
        }
        contentItem: Item {
            RowLayout {
                id: stripRow
                anchors.centerIn: parent
                spacing: Theme.space1
                BIcon {
                    name: strip.iconName
                    size: Theme.iconSizeSm
                    color: Theme.fgFaint
                }
                BText {
                    objectName: "codeStripText"
                    text: strip.text
                    // (The turn's meta size, a step over Label: UX benchmark round 6, "'Local', 'main'
                    // small and dim" at 12 px.)
                    font.pixelSize: Theme.textMargin
                    color: strip.menu && strip.hovered ? Theme.fg : Theme.fgMuted
                }
                BIcon {
                    visible: strip.menu
                    name: "chevron-down"
                    size: Theme.iconSizeSm
                    color: Theme.fgFaint
                }
            }
        }
    }
    /// A toggle of the thread's bar in Agenci (DESIGN.md "Components" → "Thread bar"): an icon and
    /// its name in ink muted, a count pill (`count` > 0: "Changes 2"), Layer-3 fill while on (ink),
    /// the tooltip with its key.
    component BarToggle: T.AbstractButton {
        id: toggle
        property string iconName
        property int count: 0
        /// The count in words for its accessible name ("1 uncommitted file"); "" the number alone.
        property string countName
        property string tip
        property string shortcut
        implicitWidth: toggleRow.implicitWidth + 2 * Theme.space2
        implicitHeight: Theme.touchUi ? Theme.touchTarget : Theme.controlHeightSm
        hoverEnabled: true
        focusPolicy: Theme.touchUi ? Qt.StrongFocus : Qt.TabFocus
        Accessible.role: Accessible.Button
        Accessible.checkable: true
        Accessible.checked: toggle.checked
        Accessible.name: toggle.count > 0 ? toggle.text + ", " + (toggle.countName !== "" ? toggle.countName : "" + toggle.count)
                                          : toggle.text
        Accessible.description: toggle.tip
        C.ToolTip.visible: toggle.hovered && toggle.tip !== ""
        C.ToolTip.text: toggle.shortcut !== "" ? toggle.tip + "  (" + toggle.shortcut + ")" : toggle.tip
        background: Rectangle {
            objectName: "codeBarToggleFill"
            radius: Theme.radius
            // (On: the accent's tint and the icon in coral — the ≥ 3:1 mark; UX benchmark round 5:
            // the open Terminal marked by a 1.18:1 pill only. No coral edge: round 7 read the
            // outlined pill "like an error state".)
            color: toggle.down ? Theme.bgPressed : toggle.checked ? Theme.accentBg : toggle.hovered ? Theme.bgHover : "transparent"
            Behavior on color { ColorAnimation { duration: Theme.durationFast } }
            BFocusRing {
                visible: toggle.visualFocus
                targetRadius: Theme.radius
            }
        }
        contentItem: Item {
            RowLayout {
                id: toggleRow
                anchors.centerIn: parent
                spacing: Theme.space1 + 2
                BIcon {
                    objectName: "codeBarToggleIcon"
                    name: toggle.iconName
                    size: Theme.iconSizeSm
                    color: toggle.checked ? Theme.accent : toggle.hovered ? Theme.fg : Theme.fgMuted
                }
                BText {
                    text: toggle.text
                    font.pixelSize: Theme.textSm
                    font.weight: toggle.checked ? Font.DemiBold : Font.Medium
                    color: toggle.checked || toggle.hovered ? Theme.fg : Theme.fgMuted
                }
                BBadge {
                    objectName: "codeBarToggleCount"
                    visible: toggle.count > 0
                    count: toggle.count
                    max: 99
                    variant: "neutral"
                    Accessible.ignored: true
                }
            }
        }
    }
    // Agenci: the thread's own actions (the header's "⋯") — and the folder's editor (Open in…), out of
    // the bar since round 4.
    BMenu {
        id: threadMenu
        objectName: "codeThreadMenu"
        BMenuItem {
            objectName: "codeThreadMenuOpenEditor"
            visible: root.openInRef !== null && !root.remote && !root.notes && root.folder !== ""
            text: root.openInRef !== null ? qsTr("Open in %1").arg(root.openInRef.nameOf(root.openInRef.current)) : ""
            iconName: root.openInRef !== null && root.openInRef.current === "files" ? "folder-open" : "code"
            shortcut: ShortcutMap.sequence("code.openInEditor")
            onTriggered: if (root.openInRef !== null) root.openInRef.open(root.openInRef.current)
        }
        BMenuItem {
            objectName: "codeThreadMenuOpenIn"
            visible: root.openInRef !== null && !root.remote && !root.notes && root.folder !== ""
            text: qsTr("Open in…")
            hint: qsTr("another editor or the file manager")
            iconName: "app-window"
            onTriggered: if (root.openInRef !== null) root.openInRef.choose(root.threadMoreRef)
        }
        BMenuSeparator {
            visible: root.path !== "" && root.folder !== "" && !root.remote && !root.notes
        }
        BMenuItem {
            objectName: "codeThreadMenuRename"
            visible: root.path !== ""
            text: qsTr("Rename…")
            iconName: "pencil"
            shortcut: "F2"
            onTriggered: root.editTitle()
        }
        BMenuItem {
            objectName: "codeThreadMenuFind"
            visible: root.path !== ""
            text: qsTr("Find in the conversation")
            iconName: "search"
            shortcut: ShortcutMap.sequences["page.find"] || ""
            onTriggered: chat.openFind()
        }
        BMenuItem {
            objectName: "codeThreadMenuAside"
            visible: root.path !== ""
            text: qsTr("Ask a side question")
            hint: qsTr("answered beside the thread, not in it")
            iconName: "message-square"
            onTriggered: chat.startAside()
        }
        BMenuItem {
            objectName: "codeThreadMenuPage"
            visible: root.path !== ""
            text: qsTr("Open the conversation as a page")
            iconName: "file-text"
            onTriggered: AppController.openPage(root.path)
        }
    }

    // The file picker (Ctrl+P), made when first asked for.
    Loader {
        id: pickerLoader
        active: false
        sourceComponent: CodeFilePicker {
            objectName: "codeFilePicker"
            folder: root.folder
            onFileChosen: (path) => root.openFileInViewer(path, 0)
            onEditorChosen: (path) => root.openInEditorAt(path)
        }
    }

    PageTools {
        id: pageTools
        workspace: Workspace
    }
    // One question to the AI: the commit and pull request dialogs' "Write with AI".
    AiAsk {
        id: commitWriter
        workspace: Workspace
        onAnswered: (ok, text) => changes.aiWritten(ok, text)
    }

    // Where a new conversation goes — and so what it may reach: Notes (a helper with the notebook's
    // tools) or a project (an agent in its folder, never the notebook: docs/CODE.md "Threads").
    BMenu {
        id: projectMenu
        objectName: "codeProjectPick"
        /// A new thread was picked: its field takes the keyboard once the menu closed (a closing
        /// menu gives the focus back to its button — the phone's keyboard stayed down).
        property bool picked
        onClosed: {
            if (projectMenu.picked)
                chat.focusField()
            projectMenu.picked = false
        }
        BMenuItem {
            objectName: "codeProjectPickNotes"
            visible: root.notesShown
            height: visible ? implicitHeight : 0
            text: qsTr("Notes")
            hint: qsTr("a helper with your notes")
            iconName: root.notes ? "check" : "notebook-pen"
            onTriggered: {
                projectMenu.picked = true
                AppController.replaceRoute({ view: "code", new: true, project: Workspace.projects.notesId })
            }
        }
        BMenuSeparator {
            visible: root.notesShown
            height: visible ? implicitHeight : 0
        }
        Instantiator {
            model: Workspace.projects.list
            delegate: BMenuItem {
                id: pickItem
                required property var modelData
                readonly property string projectId: AppController.routeText(pickItem.modelData, "id")
                text: AppController.routeText(pickItem.modelData, "name")
                // (Beside Notes: what a project's agent may reach.)
                hint: root.notesShown ? qsTr("an agent, without your notes") : ""
                iconName: pickItem.projectId === root.project ? "check" : "folder"
                onTriggered: {
                    projectMenu.picked = true
                    AppController.replaceRoute({ view: "code", new: true, project: pickItem.projectId })
                }
            }
            onObjectAdded: (index, object) => projectMenu.insertItem(index + 2, object as Item)
            onObjectRemoved: (index, object) => projectMenu.removeItem(object as Item)
        }
        BMenuSeparator {}
        BMenuItem {
            text: qsTr("Add a project…")
            iconName: "folder-plus"
            onTriggered: folderPicker.open()
        }
        BMenuItem {
            text: qsTr("Clone a repository…")
            iconName: "download"
            enabled: Workspace.projects.gitAvailable
            onTriggered: cloner.start()
        }
    }

    CodeCloneDialog {
        id: cloner
        onAdded: (project) => AppController.replaceRoute({ view: "code", new: true, project: project })
    }

    // Where a new thread works: Local, a new worktree, or one of the project's worktrees.
    BMenu {
        id: envMenu
        objectName: "codeEnvironmentMenu"
        function openBelow(item: Item): void {
            root.worktrees = root.noVars
            Workspace.projects.listWorktrees(root.project)
            envMenu.popup(item, 0, item.height)
        }
        BMenuItem {
            objectName: "codeEnvLocal"
            text: qsTr("Local")
            hint: qsTr("the project's folder")
            iconName: "hard-drive"
            checkable: true
            checked: root.envMode === "local"
            onTriggered: root.setEnvironment("local", "", "")
        }
        BMenuItem {
            objectName: "codeEnvWorktree"
            text: qsTr("New worktree")
            hint: qsTr("a branch and folder of its own")
            iconName: "folder-tree"
            checkable: true
            checked: root.envMode === "worktree"
            enabled: Workspace.projects.gitAvailable
            onTriggered: root.setEnvironment("worktree", "", "")
        }
        BMenuSeparator { visible: root.worktrees.length > 0 }
        Instantiator {
            model: root.worktrees
            delegate: BMenuItem {
                id: treeItem
                required property var modelData
                required property int index
                readonly property string treeFolder: AppController.routeText(treeItem.modelData, "folder")
                readonly property string treeBranch: AppController.routeText(treeItem.modelData, "branch")
                objectName: "codeEnvExisting_" + treeItem.index
                text: treeItem.treeBranch !== "" ? qsTr("Worktree: %1").arg(treeItem.treeBranch) : treeItem.treeFolder
                hint: Js.sliceFrom(treeItem.treeFolder, Js.lastIndexOf(treeItem.treeFolder, "/") + 1)
                iconName: "git-branch"
                checkable: true
                checked: root.envMode === "existing" && root.envWorktree === treeItem.treeFolder
                onTriggered: root.setEnvironment("existing", treeItem.treeFolder, treeItem.treeBranch)
            }
            onObjectAdded: (index, object) => envMenu.insertItem(index + 3, object as Item)
            onObjectRemoved: (index, object) => envMenu.removeItem(object as Item)
        }
    }
    readonly property list<var> noVars: []
    /// What a new conversation's route of Notes gets for ChatView (routeWith()).
    readonly property list<string> newKeys: ["new", "project"]

    BMenu {
        id: scriptsMenu
        objectName: "codeScriptsMenu"
        Instantiator {
            model: root.scripts
            delegate: BMenuItem {
                id: scriptItem
                required property var modelData
                text: AppController.routeText(scriptItem.modelData, "name")
                hint: AppController.routeText(scriptItem.modelData, "shortcut")
                iconName: AppController.routeText(scriptItem.modelData, "iconName")
                readonly property string scriptId: AppController.routeText(scriptItem.modelData, "id")
                onTriggered: root.runScriptById(scriptItem.scriptId)
            }
            onObjectAdded: (index, object) => scriptsMenu.insertItem(index, object as Item)
            onObjectRemoved: (index, object) => scriptsMenu.removeItem(object as Item)
        }
        // T3 Code's previewUrl: the address a script serves, opened in the system's browser.
        Instantiator {
            model: root.scripts
            delegate: BMenuItem {
                id: previewItem
                required property var modelData
                readonly property string url: AppController.routeText(previewItem.modelData, "previewUrl")
                objectName: "codeScriptPreview"
                visible: previewItem.url !== ""
                text: qsTr("Open preview: %1").arg(AppController.routeText(previewItem.modelData, "name"))
                hint: previewItem.url
                iconName: "globe"
                onTriggered: Qt.openUrlExternally(previewItem.url)
            }
            onObjectAdded: (index, object) => scriptsMenu.addItem(object as Item)
            onObjectRemoved: (index, object) => scriptsMenu.removeItem(object as Item)
        }
    }

    CodeBranchPicker {
        id: branchPicker
        projectFolder: root.projectFolder
        onBranchPicked: (name, remote, worktree) => root.branchPicked(name, remote, worktree)
        onCreateRequested: (name) => {
            const blocked = root.switchBlocked()
            if (blocked !== "") {
                AppController.toast(blocked, "warning")
                return
            }
            root.switching = Workspace.projects.createBranch(branchPicker.folder, name)
        }
        onPullRequestRequested: (number) => prDialog.openFor(root.project, number, root.path !== "" || root.envMode !== "local")
    }

    CodePullRequestDialog {
        id: prDialog
        parent: T.Overlay.overlay
        onCheckedOut: (number, folder, branch, prTitle) => root.pullRequestReady(number, folder, branch, prTitle)
    }

    FilePicker {
        id: folderPicker
        objectName: "codeViewFolderDialog"
        title: qsTr("Choose the folder of a project")
        fileMode: FilePicker.OpenFolder
        dark: Theme.dark
        colors: Theme.colors
        onAccepted: {
            const id = Workspace.projects.add("" + folderPicker.selectedFolder)
            if (id === "")
                AppController.toast(qsTr("That folder could not be added."), "error")
            else
                AppController.replaceRoute({ view: "code", new: true, project: id })
        }
    }
}
