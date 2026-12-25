# Code mode — projects and AI agents' threads, as in T3 Code

Brulion has two modes (`appMode`, key `ui/mode`, a device setting):

* **Notes** (the default): the notebook — journal, pages, tasks, the AI chat about the notes.
* **Code**: projects — folders of this computer, git repositories usually — and AI agents' threads in
  them, the way [T3 Code](https://github.com/pingdotgg/t3code) works: a thread is one task given to
  Claude Code, Codex, OpenCode or any agent of the Agent Client Protocol (docs/UI.md "AI agents
  (ACP)"), working in the project's folder or in a git worktree of its own, with the project's changes
  beside the conversation, a terminal under it, commits, pushes and pull requests — and Brulion's
  notifications when an agent answers, fails, asks something or tells the user something itself.

**Where it lives.** Code mode is Rust behind the Tauri v2 shell, drawn by the React frontend:
projects, `t3.json`, worktrees, clones, "Open in…" and the threads' settling in
`brulion-app-projects` (over `brulion-gitcli`, `brulion-codethreads`, `brulion-codefiles` and
`brulion-codeai`), the threads' conversations in `brulion-app-chats`, the Agent Client Protocol in
`brulion-acp`, the user's devices in `brulion-app-ai-devices`, the terminal in
`brulion-app-terminal` over `brulion-term`; the native commands in `src-tauri/src/code_mode.rs`,
`code_tools.rs`, `code_pty.rs`, `acp_agents.rs` and `remote_threads.rs` (docs/TAURI.md); the view
in `web/src/views/CodeView.tsx`, `AgentsView.tsx` and `web/src/views/m10a/code/`. The functions
this document names in camelCase (`regenerateTitle`, `keepUndo`, …) are those crates'
snake_case functions (`regenerate_title`, `keep_undo`, …), ported from the C++/Qt app with the
same behaviour and tests; `WorkspaceChats` and `WorkspaceAgents` are `brulion-app-chats`'
`chats.rs` and `agents.rs`, `ComputerChats` is `brulion-app-ai-devices`' `computerchats.rs`.

In the new look the two meet in **Agenci**, the one place of AI (docs/UI.md "Code mode" → "Notes in
Agenci"): the AI chat's conversations are listed there as **Notes** beside the projects, and a new
conversation chooses where it goes — Notes, a helper with the notebook's tools, or a project, an agent
in its folder that never sees the notebook.

The mode switches on the rail's top button (`modeSwitch`; in the new look the rail's Agenci,
docs/UI.md), in the palette ("Code mode" `mode.code`, "Notes mode" `mode.notes`) and in Settings →
AI → Code mode. Switching navigates to the mode's home: Code mode's route `code`, Notes
mode's journal. A notebook opened in Code mode starts in route `code` (the app's first route),
unless a link or a notification asks for another.

Code mode needs a notebook of the user's open — its threads are pages of it — but shows none of the
notebook: the rail offers its threads alone, the page panel is replaced by the projects' panel, the
bottom navigation is gone. Reminders, sync, notifications and the rest of the notebook go on.

## Projects

`brulion-app-projects` (`CodeProjects`; `projects.rs` the list and settings, `config.rs` t3.json,
`worktrees.rs` git and gh, `editors.rs` "Open in…"):
this device's projects, kept in its settings (`code/projects`, JSON: `{projects: [{id, name, path,
pinned?, icon?, agent?, env?, scripts?: [{name, command, icon, shortcut?, runOnWorktreeCreate?,
wait?}]}], worktreesRoot?, clonesRoot?, editor?, preferredEditor?, branchPrefix?, semanticBranches?,
branchInstructions?, deletedWorktrees?, newThreadEnv?,
threadSort?}`) — **never in the notebook**: a path is this device's, and a synced file must never point
an agent at a folder.

* `add(folder)` (a path or a `file:` URL) gives the project's id: a slug of the folder's name
  (`slug()`: ASCII letters, digits and dashes, Polish letters without their marks — "Projekt żółwia" →
  `projekt-zolwia`), `-2`, `-3` … when taken; a folder added again gives its own id. At most 100.
* `list`: pinned projects first, each part in the user's order; `move(id, index)` moves one within its
  part (the sidebar's drag), `setPinned()`, `rename()`, `remove()` (its folder and threads stay).
* `setIcon(id, emoji)` (one grapheme; without one the sidebar shows t3.json's `iconPath` picture, else a
  folder), `setDefaults(id, agent, env)`: the agent of its new threads ("" the device's default) and
  where they work ("" the device's default, `local`, `worktree`).
* `newThreadEnv(id)` — where a new thread works unless its header chooses otherwise: the project's own
  `env`, else the device's `newThreadEnvDefault` (Settings → AI → Code mode → "New threads
  work"), else t3.json's `defaultThreadEnvMode`, else `local` (T3 Code's order: the project's override,
  the device's setting, the repository's file, the built-in default).
* `worktreesRoot` (default `~/.brulion/worktrees`; Windows `%USERPROFILE%\.brulion\worktrees`), `branchPrefix` (default `brulion/`; only what a
  branch may start with), `deletedWorktrees` (`ask` | `delete` | `keep`), `threadSort` (`activity` |
  `created`), `projectOfFolder(folder)`. On Windows a folder added in another case is the same
  project; an editor's command is split by Windows' rules (`splitWindowsCommand()`, a path's
  backslashes kept) and an editor that is a batch file — VS Code's and Cursor's `code.cmd` — runs
  through `cmd.exe /d /v:off /s /c` with every argument quoted (`batchCommandLine()`, which refuses a
  quote, `%` or a line break; `startEditor()`).
* **Projects of the user's other computers** (`remote`, `brulion-app-projects`'s `remote.rs`,
  `RemoteProjects`): listed after this device's — `{id, name, path "", exists false, scripts
  [], remote true, host, remotePath}`, read-only, `folderOf()` "" — when a computer that shares its
  agents with this device offers them ("Threads on the phone" below). `isRemote(id)`; a project id of
  this device's own hides one of a computer, and of two computers the first one's is listed.

### Cloning a repository

"Clone a repository…" (T3 Code's Add project → clone; the sidebar's add menu `codeAddProjectMenu`,
the empty states, the header's project menu, the palette's `code.cloneRepository` — route
`{view: "code", cloneRepository: true}`) makes a project of a repository that is not on the device
yet. `brulion-app-projects`'s `clones.rs` over `brulion-gitcli`:

* **What is typed** — `gitcli::parseCloneSource()`, T3 Code's rules: `owner/name` is GitHub
  (`https://github.com/owner/name.git`, `shorthand`), `github.com/owner/name`, https / http / ssh /
  git:// addresses and scp-like `git@host:owner/name.git`, a repository's **web page** cut to the
  repository (GitHub: the first two segments; elsewhere at `/-/`, `/tree/`, `/blob/`, `/src/`,
  `/pull/`, `/issues` …; the query and fragment dropped, percent escapes read), a repository on this
  computer (an absolute path, a `file:` URL). Refused: anything starting with `-` (an option to git),
  another transport (`ext::`, `fd::`, `host::…`), `.` / `..` segments, spaces or control characters,
  a host that is no host name, an owner without a name ("Type the whole owner/repository name.").
  The default folder's name is the repository's (safe on every platform, `repository` else).
* **The picker** (`CodeClonePicker`, a BPalette): the user's repositories from `gh repo list --limit
  200 --json nameWithOwner,description,url,sshUrl,isPrivate,isFork,isArchived,updatedAt` (only where
  gh is; `CodeProjects.listRepositories()` → `repositoriesListed()`, the last list shown at once while
  gh is asked again; rows `repositoryItems()`: private · fork · archived · the description, a lock on
  private ones), and `cloneOffers()`: "Clone “x”" for what is typed when it names a repository none of
  them is; `cloneProblem()` says why it is none when it looks like an address (a `/`, `:` or `@`).
* **The folder** (`CodeCloneDialog`): `cloneFolder(source, parent)` — `<clonesRoot>/<name>`
  (`clonesRoot` default `~/.brulion/projects`, Settings → AI → Code mode → "Cloned
  repositories", `codeClonesSetting`), `-2`, `-3` … while the folder is taken (not empty, a file, a
  clone running into it); a folder chosen in the picker gets `<chosen>/<name>`, unless it is an empty
  folder of the repository's name itself. A clone goes only into a missing or empty folder.
* **The clone** — `cloneRepository(source, folder)` ("" started, else why not) runs
  `git clone --progress -- <url> <folder>` (`gitcli::Client::clone()`: the parent made first, an hour's
  limit, ssh asks only through an askpass program — `SSH_ASKPASS_REQUIRE=force` unless the user set
  it —, https never: `GIT_TERMINAL_PROMPT=0`; no submodules, no hooks). Its progress
  (`gitcli::parseCloneProgress()`: counting, receiving, resolving, checkout, the percent, git's
  "12.4 MiB | 3.1 MiB/s") is a row of `clones` — `[{folder, source, url (no login), name, phase
  running | failed, stage, percent, detail, status, error}]`, `clonesChanged()` at most four times a
  second — shown by the dialog and by `CodeCloneRow` above the projects (Cancel `cancelClone()`: the
  run stopped by its tag, `Client::stop()`, what it cloned taken away). When signing in fails
  (`isAuthenticationFailure()`: publickey, host key, "could not read Username", 401 / 403) the clone is
  tried once more over the other protocol (`cloneUrlForProtocol()`: ssh ↔ https on the same host and
  path; not with a custom port). Done, the folder is added (`add()`) and `cloned(folder, project, "",
  false)` — the dialog, if still shown, opens a new thread of it; hidden, a toast says so. Failed, the
  row stays with git's message (`retryClone()` the address as typed again, `dismissClone()`); a
  folder git made is never left behind, an empty folder that was there stays. Quitting the app stops
  a running clone and takes away the folder it made.

### t3.json

A project's `t3.json` at its root (T3 Code's project file: `$schema`, `iconPath`,
`defaultThreadEnvMode`, `worktreeSubmodules`, `worktreeSparsePatternsPath`, `scripts` — the fields
Brulion does not use, `ignoreRepositories` and `worktreeLayout`, are ignored) is read when the project is added or
loaded and again when it changes (a `QFileSystemWatcher` on the project's folder and the file,
debounced — and every `ConfigPollMs`, 2 s, its size and time compared with what was read, for the
systems whose watcher misses it: Windows' runners saw no event of it), **never written**. `parseConfig()` is pure and strict: at most 256 KB, a JSON object;
`scripts` a list of objects with a non-empty `name` and `command` as text (a name cleaned of control
and format characters, at most 60 characters; a command at most 4000), `icon` one of `play` (the
default), `test`, `lint`, `configure`, `build`, `debug`, `runOnWorktreeCreate`, `async`, `stopOnSettle`,
`runOnSettle` and `autoOpenPreview` booleans (anything else their defaults: false, true, false, false,
false), `previewUrl` an http or https address with a host (`previewUrlOf()`; anything else is left out
with a warning, and its `autoOpenPreview` with it); a second script of a name (letter case aside), the 51st,
and anything malformed is left out with a warning; `iconPath` a picture (`png`, `svg`, `jpg`, `jpeg`,
`webp`, `ico`, `gif`) inside the project — no absolute path, nothing that leaves it, no link pointing
out of it; `worktreeSubmodules` `recursive`, `top-level` or `none` (anything else left out with a
warning; not said: recursive, T3 Code's default); `worktreeSparsePatternsPath` a file inside the project
(at most 64 KB; its lines that are not empty and no `#` comment are the patterns — git's non-cone
syntax —, `Config::sparsePatterns`; a path that leaves it or a missing file: none, warned). A file that does not read is said in `configError`
and nothing of it is used.

Its content is data: a command of it runs only when the user clicks its button, runs it from the
palette or its shortcut, or makes a worktree with it set to run there.

### Scripts

T3 Code's actions: buttons over the thread that run a command in a new tab of the thread's terminal
(`CodeView.runProjectScript(script)` → `runScript(command, name)` → `TerminalPanel.run`). In the
Tauri shell (`src-tauri/src/code_tools.rs`), `code_scripts_load` / `code_scripts_save` expose
`previewUrl` and `autoOpenPreview` on `CodeScriptEntryDto`, merging editable project scripts from
`.brulion/scripts.json` (highest priority) with read-only `t3.json`, `.brulion/code.json`,
`package.json`, and `Cargo.toml` entries. A script with a `previewUrl` is surfaced as a one-click
"Open preview: Dev" action in the Code workspace header and Scripts modal, and with
`autoOpenPreview` that address opens automatically when the script runs.

* **In-app preview window (desktop) & fallback (mobile/web)**: On desktop (`#[cfg(desktop)]`),
  `code_open_preview_window` opens (or focuses and navigates an existing origin-scoped) dedicated
  in-app Tauri `WebviewWindow` (`WebviewWindowBuilder::new(..., WebviewUrl::External(url))`, label
  `code-preview-<hash>`). On mobile/Android (`#[cfg(mobile)]`) and in the browser WASM edition, it
  falls back gracefully to the external URL opener (`tauri-plugin-opener` / `window.open(...,
  '_blank', 'noopener,noreferrer')`).
* **URL validation & IPC isolation**: Every `previewUrl` is strictly validated to `http://` or
  `https://` URLs with a non-empty host — rejecting `javascript:`, `file:`, `data:`, `tauri:`,
  `asset:`, control characters, empty hosts (`http:///...`), and reserved Tauri internal
  pseudo-hosts (`tauri.localhost`, `ipc.localhost`, `asset.localhost`). Preview windows run under an
  isolated `code-preview-*` label that is intentionally absent from
  `src-tauri/capabilities/{default,desktop,mobile}.json` (no plugin permissions and no `remote`
  capability), are further blocked from invoking any Brulion app command by
  `preview_isolated_handler` in `src-tauri/src/lib.rs` (covering `tauri dev` too), restrict
  subsequent top-level navigations to valid external `http(s)` URLs via `on_navigation`, deny
  unsolicited `window.open` popups, and disable the native drag-drop handler.

`scripts(id)` merges this device's
scripts (`setScripts()`, at most 50) and the file's: the device's in their order, then the file's that
no script of the device's of the same name (letter case aside) overrides — a device's one of a file's
name replaces it ("overrides t3.json"). Each has an `id` (a unique slug of its name), its icon in
Brulion's set (`iconName`: play, circle-check, list-checks, sliders-horizontal, layers, eye), a Code
mode `shortcut`, `runOnWorktreeCreate` and `wait` (T3 Code's `async: false`), `stopOnSettle`,
`runOnSettle`, `previewUrl`, `autoOpenPreview` ("Settling and snoozing" below), its `source` (`device` |
`t3json`); `scriptFromMap()` / `scriptToMap()` the fields as kept and as the UI gives them. `setupScripts(id)` / `setupList(id, field, waited)`: those that run when a worktree is made.

The project dialog edits them (`brulion-app-projects`'s `scriptsmodel.rs`, docs/UI.md "Code mode"); the palette lists the shown
project's as "Run: Testy — kalkulator" (`code.script.<project>.<id>`), with their shortcuts
("Shortcuts" below).

### Worktrees, branches, pull requests

Everything through `gitcli::Client` (QProcess argument lists, never a shell; docs/CODE-GIT.md
"Security"), asynchronous, each run ending with a signal:

* `worktreeFor(id, title)`: `{folder: <worktreesRoot>/<id>/<slug of title>, branch:
  <branchPrefix><slug>}`; `createWorktree(id, title, base)`: a free name — no file of that folder name,
  no branch of that name (`git for-each-ref refs/heads/`) — then `git worktree add -b <branch> -- <folder>
  <base or HEAD>`; a remote-tracking base (`origin/main`) is fetched first (`git fetch -- origin main`;
  offline, what is known of it). With sparse patterns the worktree is made without a checkout
  (`--no-checkout`), then `git sparse-checkout set --no-cone --stdin` (the patterns on standard
  input) and `git checkout` bring only what they name (`checkOutSparse()`; a failure is the
  worktree's). A worktree with a `.gitmodules` then gets its submodules
  (`checkOutSubmodules()`: `git submodule update --init [--recursive]` as t3.json's
  `worktreeSubmodules` says — recursive by default, `top-level` without `--recursive`, `none` nothing);
  `worktreeCreated(project, folder, branch, error)` follows only then, so a thread's first message
  waits for them; one that cannot be fetched keeps the worktree and says so (`submodulesFailed(folder,
  message)`: CodeView's toast).
* **The AI names the branch** (T3 Code's AI-made branch name), when the AI of Settings → AI
  is set up: before the worktree is made, the thread's first message (`title`) goes to it
  (`setBranchNamer()`; Workspace's asks `codeai::branchName()`: a few lowercase words joined by hyphens,
  no prefix), and `worktreeName(answer, title, prefix)` makes the name of the answer — its first line
  or JSON's `branch`, a fence, quotes, a label and a prefix (`feature/…`) taken off
  (`codeai::readBranchName()`; more than 64 characters is a sentence, no name), then `slug()` — when
  `branchPrefix` + it is a valid branch name (`gitcli::isValidBranchName`). Anything else — no AI, a
  failure, no answer within 20 seconds (`BranchNameTimeoutMs`; the question is stopped then), an answer
  that is no name — gives today's name, the message's slug. T3 Code's naming modes (Settings →
  AI → Code mode, device settings): `semanticBranches` — the AI starts the name with one of
  `codeai::SemanticTypes` (`fix/cart-total`: kept by `readBranchName(answer, true)`, each part a slug,
  the branch `brulion/fix/cart-total`, its folder `fix-cart-total`) — and `branchInstructions` — the
  user's own rules for names, in the question as data (`codeai::BranchNaming`, at most 2000
  characters). The folder takes the same name; a name
  taken gets `-2`, `-3` … as before. The message waits meanwhile (the header's spinner), as T3 Code's
  agent waits for its name; the name is known before the worktree exists, so the thread's page names
  its branch from the start and no branch is renamed under a running agent (T3 Code makes a temporary
  branch and renames it). Another computer's project: that computer names it (below).
* `listWorktrees(id)` → `worktreesListed(project, [{folder, branch, detached, exists}])` (not the
  project's own folder); `listBranches(folder)` → `branchesListed(folder, [{name, remote, current,
  isDefault (origin's HEAD, else main / master / trunk), worktree (the folder that has it checked out),
  upstream, ahead, behind}], error)` — local ones first, remote ones a local branch tracks left out;
  `branchItems()` / `branchOffers(query, branches, canCreate)` the branch picker's rows and offers.
* `switchBranch(folder, name)` (`git switch`, a remote-tracking one `--track`), `createBranch(folder,
  name)` → `branchSwitched(folder, branch, ok, message)`. The view refuses while an agent's turn of a
  thread of that folder runs (`WorkspaceChats.runningIn(folder)`).
* `pullRequestNumber(text)`: `#123`, `123`, a URL ending in `/pull/123` (`/files`, a query, a fragment
  after it). `checkoutPullRequest(id, number, inWorktree)`: **Local** — refused while the project's
  folder has uncommitted changes (untracked files aside); `gh pr checkout <n>` there, else `git fetch --
  <remote> pull/<n>/head:<branchPrefix>pr-<n>` (origin, else the first remote) and `git switch`. **New
  worktree** — with gh a detached worktree (`git worktree add --detach`) where `gh pr checkout <n>` runs
  (removed again when gh fails), without it the fetch into a free `<branchPrefix>pr-<n>` and `git
  worktree add` of that branch. `gh pr view <n> --json title` gives the title. →
  `pullRequestCheckedOut(project, number, folder ("" the project's), branch, title, error)`.
* `checkWorktree(folder)` → `worktreeChecked(folder, changes (files with uncommitted changes, untracked
  ones too), branch, error)`; `removeWorktree(id, folder, force)` (`git worktree remove [--force]`; never
  the project's own folder; its branch stays) → `worktreeRemoved`; `restoreWorktree(id, folder,
  branch)` (`git worktree prune`, then `git worktree add -- <folder> <branch>`) → `worktreeRestored`.
* A deleted thread's Undo: `keepUndo(toast, trashPaths, id, folder, branch, removed)` — the app's
  toast with an action, pressed (`toastActionTriggered` → `undo()`) brings the pages back from the
  trash (`setRestorer`: `Workspace::restoreAll`) and makes the worktree again from its branch when it
  was removed; the toast gone (`toastRemoved`) forgets it.

### Open in an editor

`editors`: the editors found on PATH (`knownEditors()`, in this order: VS Code `code`, `code-insiders`,
VSCodium `codium`, Cursor, Windsurf, Zed `zed` / `zeditor`, Sublime Text `subl`, IntelliJ IDEA, PyCharm,
WebStorm, CLion, GoLand, RustRover, PhpStorm, Rider, Kate, GNOME Text Editor, gedit, Notepad++ — Windows
finds their `.exe` / `.cmd` by itself), then the custom command (`editorCommand`, split as a shell
would — `splitCommand()` — with the path as its last argument) when set, then the file manager.
`preferredEditor` (a device setting) — else the custom command, else the first found, else the file
manager: `effectiveEditor`. `openInEditor(path, line = -1)` / `openWith(editor, path, line)` open a
folder or a file (started detached, no shell); a file at a line where the editor takes one
(`editorArguments()`: `--goto file:line` for VS Code, VSCodium, Cursor, Windsurf; `file:line` for Zed
and Sublime Text; `--line N file` for the JetBrains IDEs and Kate; `+N file` for gedit; `-nN` for
Notepad++). The other streams' panels (a file of the Changes panel, a path in the terminal, the file
viewer) call `openInEditor(file, line)`.

### Shortcuts

Code mode's commands (`brulion-app-navigation`'s `CommandModel`, the shortcut scope `code`: their
shortcuts work in Code mode only, may be keys of commands that are everywhere — they win there, the
shell turns the other off — and
keys reserved for what Code mode never shows: drawings, the PDF viewer, the canvas, the tabs' Ctrl+1–9,
the AI chat's list):

| Command | Default | |
|---|---|---|
| `code.newThread` New thread | Ctrl+Shift+O | the project shown, its defaults |
| `code.newLocalThread` New local thread | Ctrl+Shift+N | (Notes mode: quick capture) |
| `code.previousThread` / `code.nextThread` | Ctrl+Shift+[ / Ctrl+Shift+] | in the sidebar's order |
| (fixed) the n-th thread listed | Ctrl+1 … Ctrl+9 | (Notes mode: the tabs) |
| `code.renameThread` Rename thread | F2 | (Notes mode: rename page) |
| `code.branches` Branches… | Ctrl+Shift+G | switch, create, a pull request |
| `code.environment` Where the new thread works… | Ctrl+Shift+X | |
| `code.openInEditor` Open in editor | Ctrl+O | (Notes mode: go to page) |
| `code.toggleChanges` Show or hide the changes | Ctrl+D | |
| `mode.code` Code mode (Agents) | Ctrl+Shift+L | from Notes mode: Agenci where it was left (the rail's Agents, its tooltip) |
| `code.script.<project>.<id>` Run: … | the script's own | the shown project's scripts |

Those that need the view come back to it as uiActions `code:<what>` (`code:branches`,
`code:script:<id>` …: CodeView, CodeSidebar). A script's shortcut is its default in Settings → Keyboard
shortcuts (a custom one there wins); one a Code mode command has already loses it, and the project
dialog checks it (`ShortcutMap.checkIn("code", …)`). The scripts are actions only while their project
is shown: two projects' scripts may share a key.

## Threads

A thread is a conversation of the AI chat (docs/SYNTAX.md §14) whose frontmatter names its project:

```markdown
---
tasks: ignore
partner: acp:claude
project: sklep
worktree: "/home/ala/.brulion/worktrees/sklep/dodaj-rabat-10"
branch: brulion/dodaj-rabat-10
---
- 🧑 Dodaj rabat 10% do koszyka
  time:: 2026-11-25 23:18
- 🤖 …
```

`project:` is the id of a project of this device; `worktree:` and `branch:` say where it works when it
has a worktree of its own (`chat::Conversation::project / worktree / branch`, `chat::setField()`).
Everything the AI chat does works for a thread: the queue and Send now, approvals, plans, the agent's
options (model, mode, effort), its subscription's limits and usage, tool calls, side chats,
sub-conversations, scheduled conversations, notifications, unread marks, search.

* `WorkspaceChats.startThread(project, text, pictures, partner, worktree, branch, pullRequest)`: a new thread —
  answered by an **AI agent** only (`partner`, else `threadPartner()`: the default partner when it is
  an agent, else the first agent set up; none: the turn's failure says to add one), **no line in the
  journal** (a thread is no event of the day). `threadPlace(path)`: `{project, projectName, worktree,
  branch, folder, known, exists}`; `threadFolder(path)`; `setThreadWorktree(path, worktree, branch)`.
  `agentPartners()` lists the agents. `pullRequest` ("#123 Title") is its page's `pr:` and the
  agent's first context names it ("The branch checked out there is that of the pull request …").
* **"Regenerate title"** (T3 Code's; the sidebar's thread menu — docs/UI.md "Code mode"):
  `regenerateTitle(path)` (`brulion-app-chats`'s `titles.rs`) asks the AI of Settings → AI
  (`canRegenerateTitles`) for a title from the thread's messages and its name now —
  `codeai::titleContext()`: "USER:" / "ASSISTANT:" sections, its first question, then the newest
  questions, then the newest answers, each at most 2,000 characters (a longer one keeps its start and
  end), 8,000 in all, pictures left out; `codeai::threadTitle()`: the lasting subject and outcome in the
  language of the user's messages, 3 to 8 words, without the project's name, the name kept when it
  fits. The answer read (`codeai::readTitle()`: its first line or JSON's `title`, a fence, a heading's
  `#`, a label, quotes and trailing punctuation taken off, at most 60 characters cut at a word) renames
  the page with its date kept (`rename()`): `titleRegenerated(path, newPath, "renamed" | "unchanged" |
  "failed", message)` — the same name is kept, a page renamed or gone meanwhile, a name another
  conversation has and the AI's failure say why. One question of a thread at a time
  (`regeneratingTitle(path, titleSerial)`); closing the notebook stops them. **A new thread** is
  named so by itself (T3 Code's): `startThread()` asks right after its first message, when the AI is
  set up — the message's words name the page meanwhile, and its running turn, queue and checkpoint
  follow the rename.
* **Files dropped on a thread's row** (T3 Code's "Drop files onto a thread"; CodeThreadRow's
  `codeThreadDrop`): the thread opens and they go into its message — `CodeProjects::dropOnThread(path,
  folder, urls)` keeps them (`codefiles::droppedFiles()`: pictures apart, the others named — `@path`
  inside the thread's folder, quoted with a space, `@./` the folder itself, a path in a code span
  outside it —, local files only, each once) and tells `threadDropped(path)`; CodeView takes them when
  it shows that thread (`takeDropPictures()` → the composer's attachments, `takeDropText()` → the
  composer's text). Nothing is sent.
* `threadsIn(folder)`: the threads that work in a folder (a deleted thread's worktree: does another one
  use it?); `runningIn(folder)`: a turn of one of them runs (no branch switch under it);
  `markUnread(path)`: the sidebar's "Mark unread"; `draftSerial`: drafts changed — a new thread's draft
  is kept per project (`draft("code:<project>")`, the composer) and shown in the sidebar.
* The AI chat's list (`ChatListModel.project` "") leaves threads out; `ChatListModel.project` = an id
  lists a project's threads, `"*"` all of them.
* **Its agent's session** (`WorkspaceAgents::codePlace()`): the session's `cwd` is the thread's folder
  (its worktree's, else its project's); Brulion's MCP server is started with `--no-notes` (docs/CLI.md
  "MCP server": the app's chat tools — notify, delegate, secrets — and with "Let it change the app" the
  live tools, never the notebook's) and none when it would have no tool; the first prompt is
  `codeContext()` — the project, its folder, the worktree's branch, the tools, nothing of the notebook.
  `fs/read_text_file` and `fs/write_text_file` read and write the thread's files directly (absolute
  paths, or relative to its folder; the agent runs with the user's rights anyway, its own permissions
  decide); a terminal's default folder is the thread's. A thread's turn is not tracked by the chat's
  "What a turn changed" card: git shows its changes (the Changes panel below).
* A project that is not on this device, a worktree that is gone: the turn fails with what to do. **The
  agent follows the project**: a thread of this device's project is answered by an agent of this device
  — the partner when it is one, else the agent of the same id (a partner paired from a computer,
  `<computer>-claude`, finds `claude`), else the first one —, a thread of another computer's project by
  that computer's agents the same way (below).
* **Tauri shell ACP-first auto-orchestrator (`src-tauri/src/remote_threads.rs`, `acp_agents.rs`)**:
  `acp_thread_send` automatically manages the full thread lifecycle so users simply start threads and
  write messages — resolving target agents (`agentId` → `model` → persisted `acpAgentId` → priority
  auto-selection across `claude`, `codex`, `opencode`, `antigravity`, `gemini`, and custom agents via
  `acp_agents_manage`, surfacing `needsAcpSetup` if none is installed), provisioning isolated git
  worktrees (`~/.brulion/worktrees/<project>/<slug>`, branch `brulion/<slug>`, Polish diacritics folded)
  or scratch folders (`~/.brulion/scratch/<yyyy-MM-dd>-<slug>`), enforcing strict Notes MCP isolation
  (`notesAccess: false` by default in `build`/`plan` mode, `true` in `notes` mode or when explicitly
  enabled on a project thread), resuming persisted `acpSessionId`s or handing off recent transcript
  context on agent/policy switches, and supporting live `queue` / `steer` (`acp_session_queue`,
  `acp_session_resume_queue`) and live config options (`acp_session_set_option`). Mid-thread Notes
  access toggling (`acp_thread_set_notes_access`) persists `notesAccess` and cleanly restarts an idle
  linked session with handoff context, while `acp_thread_delegate` spawns a linked child thread
  (`parentThreadId`, `forkFromMessageId`, `branchLabel`) delegated to another ACP agent in either the
  parent workspace (`envMode: "same"`) or a fresh isolated worktree (`envMode: "worktree"`).
  Before a session ends — stopped, replaced on an agent or policy switch, its agent gone, the app
  closed —, the answer it was writing and the messages still waiting in its queue are written into the
  thread (`keep_ended_acp_session`).

## Projects of two computers with one id

Each device lists another computer's project by its id there, unless this device's own project or
an earlier computer's has it: then `<id>~<computer>` (RemoteProjects; `setTakenHere()` asks
CodeProjects — a computer's project is never hidden behind one of this device). A thread's
page names the project by its id on the computer it belongs to and that computer:
`startThread()` of this device's own project writes `computer: "<WorkspaceAgents::deviceName()>"`.
Reading a page (`WorkspaceChats::projectHere()`): no `computer:` — a page written before — or this
device's name: the id as it is; another computer's: the id listed here for its project of that id
(`RemoteProjects::idOn(host, id)`), else the project is unknown here (`threadPlace()`'s `known` false,
`host` that computer) — never this device's own project that happens to have the same id.
`threadPlace()`, `threadFolder()`, `threadsIn()` and the `#` mentions' threads go by it. (This
device's name is `WorkspaceAgents::deviceName()`, the host's, or `BRULION_DEVICE_NAME` when set: two apps
of one machine told apart, as the remote-thread tests do with a real `acp serve`.)

## Threads without a project

T3 Code's scratch threads: a thread that needs no project. The projects' list ends with **No project**
(`CodeProjects::ScratchId`, `scratch`; `isScratch()`; never kept with the device's projects, not counted
in `count`, its `list()` entry `{id: "scratch", name, path: scratchRoot(), scratch: true}` — a folder
named so becomes `scratch-2`). A new thread of it always works in a folder of its own
(`newThreadEnv()` "worktree", no environment or base-branch chip): `createWorktree("scratch", title)`
makes `<scratchRoot>/<yyyy-MM-dd>-<its first words>` (`-2`, `-3` … while taken; `scratchRoot()` default
`~/.brulion/scratch`), no git, and the thread's page names it as its `worktree:` — the agent, the
terminal and the files work there as in any thread. Deleting such a thread leaves its folder (no
worktree to take away). **Turn into project** (its menu; `CodeThreads::turnIntoProject(path)`) adds the
folder as a project and makes the page name it (`project:` the new id, no `worktree:`); "Initialize
git" in its Changes panel then makes it a repository.

**On another computer.** A device whose own agents do not run (a phone), or a thread whose agent is
another computer's, has that computer's agent answer it (`threadAgent()`: any agent for a thread
without a project, this device's first where they run): its session goes with `brulion/code`
`{project: "scratch", thread: "<the page's date and name as a slug>"}` (acp::CodeSession,
`ScratchProject`), and `acp serve` makes and uses `~/.brulion/scratch/<thread>` there
(`acp::defaultScratchRoot()`), with or without `--projects`. A host says it can (`scratch` among its
`features`, a stream's answer when asked); an older one — v0.33.0 and before — does not, and the
thread says so: update Brulion there, or start the thread in one of its projects. **Turn into project**
needs the folder on this device: for one on another computer it says to add it as a project there.
No checkpoint of a folder of this device's is taken for such a turn (`WorkspaceAgents::runsHere()`):
the agent changes nothing here.

**A message on its way.** A message to an agent of a paired computer (`brulion-cli acp serve`, whether
or not the app runs there) reaches it once, or it goes back into its field with the reason; the thread
never waits for ever. The session's thread in `src-tauri/src/acp_agents.rs` talks to the computer
through `RemoteLink` (`acp_remote_stream.rs`) over `brulion_acp::remote::RemoteStream`, which numbers the
lines from 0 as the host does, sends a batch again after a lost answer and never delivers one twice.

* The computer **has** a message when it confirmed the line of its `session/prompt`. The saved
  thread holds a message once its turn has begun; one that is given back leaves it
  (`agents.recordTurn`'s `withdrawMessageId`) when its window takes it (`acp_message_take_back`). A
  window that was closed or loaded anew takes nothing: after ten seconds the thread says why it was not
  sent. A message that **waits in the line** for the turn before it is in the app's memory alone: an app
  that quits writes it into its thread while that notebook is open and unlocked; one that is killed,
  crashes, or quits while another notebook is open or behind the lock loses it, and so the half of an
  answer that was still being written.
* It is **given back** when nobody answers at the computer's address for a minute; when the computer
  answers and its agent says nothing for four (one started for the first time may be downloaded there);
  and at once when the computer refuses: the pairing was taken back, no such agent, too many of them, the
  agent cannot be started, wants a sign-in or makes no session, another version of the API. The words are
  `LinkFailure::text`'s, in the user's language, with the computer's name and never an address or a
  token; what the computer says itself is cut to a line of 300 characters, and left out when it
  repeats the token or the address.
* One that **may have arrived** — it left this device, and the connection was lost before the computer
  said that it has it — is not given back: sent again, its work could be done twice. While the computer
  can be asked, it is (`GET sessions/<id>/turn`, by the turn's id): it has the turn, and its answer is
  waited for there, or it has not, and the message goes again. If it cannot be asked, or was started
  again and does not remember, the thread keeps the message and says that it may be there already.
* A turn whose **stream was taken away** goes on there: `acp serve` runs one stream of an agent for a
  device, so a second thread here with the same agent takes it. The first asks for its turn, gets the
  whole answer and then sends what waits in its line. A question the agent asks meanwhile is not
  answered from here: the thread says that the answer did not come back.
* A computer that was **started again**, or gave the stream up while nothing was said in it, is found out by
  the next message: that goes through a second stream into the same session of the agent
  (`session/load`; without it the conversation so far goes along), or starts a session anew.
* Messages **waiting for the agent's turn** go back too when the agent is gone, and so does one whose turn
  was stopped, or taken over by the next message, before it left this device.
* A message **no window waits for** (sent from the command line, or from a phone into a thread here) has
  no field: it stays in its thread, with the reason under it. So does one on its way when the app is
  quit all the same, without a reason.
* **Another notebook** is open, or the app is locked, when a message is given up: one that was not in its
  thread yet goes back into its field, which keeps it for that notebook; one that was stays there. What
  the thread is still to be told (the reason, what waited, the rest of an answer) is kept in memory
  (`AcpThreadLinks`' `owed`) and written once that notebook is open and unlocked. It is written nowhere
  else, as that notebook may be encrypted or locked: an app that quits before loses it, and the message
  then stands in its thread without a reason.
* A turn that **failed** leaves its session and the line behind it, held, until the user lets it go or
  stops the session.
* A computer whose agent **has ended** refuses a batch with a message of the user (404 `no_stream`), so
  that it goes through a new stream. An older `acp serve` confirms it, and the message is lost there.

## Mentions with #

In a thread's composer "#" (at the start or after a space or "(", `codefiles::hashAt()`) offers, as
the words after it are typed (`brulion-app-chats`' `hashMentions(path, query, 8)`, the
composer's mention chips): a **pull request** when they are a number (`#42` written — the agent reads
it as the repository's), the project's **other threads** whose title has them (`#[Title]` written;
the project of each thread page read once a modification), and the agent's **models** (its `model`
option's choices: a tap chooses it for the thread, the "#…" is taken out). A message's `#[Title]`s
(`codefiles::threadsNamed()`) also go to the agent as links to those threads' pages (at most 5,
`WorkspaceChats::threadTitled()`), as a message's @-files do.

## Settling and snoozing

T3 Code's sidebar sections: **Settle** ("the task is done for now"), **Snooze** ("defer until later").
`brulion-app-projects`'s `threads.rs` over `brulion-codethreads` (pure: a page's
frontmatter in, its state out, edits as content in → content out). The thread's page says it —
synced with the notebook, so every device shows the thread where another put it; the keys the same in
every language (as `project:`), the times local wall-clock time:

```markdown
---
project: sklep
settled: 2026-11-28 10:15
snoozed: 2026-11-28 18:00
auto-settle: never
---
```

* `settle(path)` / `unsettle(path)` (`settled:` written with Workspace::now(), a snooze taken away) →
  `settledChanged(path, on)`; `snooze(path, preset)` ("" done, else why not) / `wake(path)` →
  `snoozedChanged(path)`; `setNeverAutoSettle(path, never)`; `state(path)`: {settled, snoozedUntil,
  snoozed (still ahead), never}. A page without `project:` is no thread: refused.
* **Presets** (`codethreads::snoozeEnd()`): `1h`, `3h`, `evening` (18:00 today, else tomorrow),
  `tomorrow` (9:00), `monday` (9:00 next Monday); anything else is read as a date in words or digits,
  Polish or English (`dates::parseNaturalDate`: "jutro o 18", "in 2 hours", "2026-12-01 9:00"; a day
  without a time is 9:00 of it); a time not ahead is refused. `snoozeLabel(preset)` the end in words
  for the menu ("18:00", "tomorrow 9:00").
* **A new message reactivates it** (T3 Code's "any new message reactivates it"): WorkspaceChats writes
  the user's message and the agent's answer through `codethreads::reactivated()`, which takes
  `settled:` and `snoozed:` away. A snooze whose time passed is no snooze (its line stays until the
  next message); a thread whose turn asks the user or failed is listed as active even while snoozed or
  settled (`codethreads::sectionOf()`: archived, then needing the user, snoozed, settled, pinned,
  active).
* **The list** (`ChatListModel`): sections `pinned`, `recent`, `snoozed`, `settled`, `archived`, in that
  order; `settled` / `snoozedUntil` roles; Settled and Snoozed folded unless `showSettled`, counted in
  `settledCount` / `snoozedCount` (a query lists them anyway); a timer rebuilds the list when the next
  snooze ends. CodeProjectSection shows one row "3 settled · 1 snoozed" under a project's threads that
  unfolds them; a settled row has a check, a snoozed one an alarm clock with its time.
* **By itself**: every hour and when the notebook gets ready (`settleUntouched()`), a thread whose last
  message (its time, else the page's last change) is `autoSettleDays` old settles — Settings →
  AI → Code mode → "Settle threads untouched for" (`AppSettings.codeAutoSettle`, key
  `code/autoSettle`: 1, 3, 7 — the default, T3 Code's —, 30 days or never; a device setting), never in
  the documentation notebook — unless `WorkspaceChats::heldBack()` holds it (its turn runs, asks or
  failed, it is unread, on screen, has queued messages, a draft, a sub-conversation that will wake it)
  or its page says `auto-settle: never`. `autoSettled(paths, days)`: the app's toast with Undo.
  The AI chat's "Archive conversations untouched for" leaves threads alone.
* **Its pull request, its worktree** (`tidy()`, with `settleUntouched()`): every thread with a worktree
  of its own on this device has its branch's pull request asked of gh (`CodeProjects::pullRequestState()`
  → `gh pr view <branch> --json …`); merged or closed, the thread settles (T3 Code's second auto-settle
  rule; `codethreads::settlesFromPullRequest()`: not held, not `auto-settle: never`) — `autoSettled(paths,
  0)`. Then, settled, its worktree is removed (`git worktree remove`, never `--force`: the branch and its
  commits stay) when Settings → AI → Code mode → "Remove the worktrees of settled threads"
  (`AppSettings.codeWorktreeCleanup`, key `code/worktreeCleanup`: never — the default —, merged — its
  pull request merged —, 7 or 30 days after it settled, or merged) says so, it has no uncommitted change
  (`CodeProjects::worktreeChanges()`, untracked files counted) and no other thread that is not settled
  works there (`codethreads::removesWorktree()`) — `worktreeCleaned(path, folder)`: the app's toast,
  whose Undo makes the worktree again from its branch (`restoreWorktree()`). `tidied()` when every
  thread was looked at.
* **What settling does** (`brulion-app-terminal`'s `TerminalRegistry::settle()`, docs/CODE-TERMINAL.md
  "Settling"): the thread's terminals running a script with `stopOnSettle` end, its idle ones too, and
  its scripts with `runOnSettle` run in its worktree (none for a thread in the project's own folder, as
  T3 Code skips main checkouts) — one at a time across every thread, a tab that ended with 0 closed, a
  failed one kept open.
* **The thread's menu** (the sidebar's thread row): Settle / Unsettle, Snooze ▸ (the presets with
  their times, "Until…" — a time typed, its end shown as it is typed),
  Wake, "Never settle by itself"; settling and snoozing show a toast whose Undo puts it back
  (the thread's mark set back: `"settled"` | `"snoozed"`).

**Worktrees untouched for long** (Settings → AI → Code mode → *Remove worktrees untouched for*:
never — the default —, 30 or 90 days; AppSettings `code/worktreeIdle`, `CodeThreads.worktreeIdleDays`)
go whatever their threads, settled or not, at the same hourly tidy (`codethreads::removesIdleWorktree()`):
no uncommitted change, no turn running in it, and the newest message of the threads that work in it
that old; its branch stays, the toast's Undo makes it again.

## Threads on the phone

A thread runs on the computer that has its project — also when the user writes on the phone (or
another computer of theirs): as in T3 Code, a phone continues the threads that run on the computer,
and starts new ones there.

* **The computer** shares its agents (`brulion-cli acp serve`, the desktop app's "Share agents with
  the phone", docs/CLI.md "AI agents for other devices") with its projects: the desktop app writes
  them to `<app data>/agent-share/projects.json` (`--projects`, written again whenever they change; the
  server reads it again by itself), a server of its own takes the same file.
* **The phone** (any device paired with that computer) asks it for them (`GET projects`: id, name,
  folder there — `RemoteProjects`, again whenever Code mode's panel is shown and when the agents change;
  two computers with a project of the same id are both listed: the second's id here is
  "<id>~<its computer's name>" (`Project.remoteId` the id it has there, what every request there and
  a thread's session name);
  the last lists kept in the notebook's device state, `code/remoteProjects`, so they show while the
  computer is not reached) and lists them in Code mode with the computer's name. Their threads are the
  notebook's pages as any thread's (`project:`, `worktree:`, `branch:` — the folders there), so a thread
  started on the desktop is continued on the phone and the other way round: the agent follows the
  project (above).
* **A turn** goes to that computer's agent with the project in its session's request
  (`_meta["brulion/code"]: {project, worktree, branch}`, `brulion-acp`'s `codehost.rs`): the computer takes it
  only for a project of its own and a worktree of that project (under its worktrees' root, or one
  `git worktree list` names), sets the session's `cwd` there, gives it Brulion's tools without the
  notebook's (`mcp --no-notes`), answers its files and terminals in that folder only — and refuses
  anything else, so the turn fails with why. The first prompt is `codeContext()` with that computer's
  folder. A thread's folder changed (its worktree set or gone): the next turn makes its session anew
  there.
* **A new thread**: Local, or New worktree — made by the computer (`POST projects/<id>/worktrees`,
  the same naming as `worktreeFor()`, without the phone's AI), whose folder and branch the thread's page
  then names.
* **Checkpoints** are taken there, before the prompt reaches the agent; the computer tells the device
  (`_brulion/checkpoint`, also in the turn it keeps for a device that lost the stream), which records
  it as its own (`WorkspaceAgents::checkpointMade` → the thread's checkpoints).
* **Changes, git and the terminal are that computer's**: on the phone `CodeRemoteChanges` shows what
  the last turn changed there (the files since its checkpoint, or every change not committed) and a
  file's diff (`GET projects/<id>/changes`, `…/diff`), and asks that computer's git
  (`RemoteProjects.commit / push / createPullRequest / revertTurn` → `gitDone`): **Commit…**
  (`CodeRemoteGitDialog`: a message — never empty, no AI writes it there —, every change or only
  this turn's files, then pushed or pushed with a pull request), **Push**, **Create PR…** (a title, a
  description, a base; the branch pushed first, `gh` of that computer opens it) and **Revert this
  turn…** (confirmed: the files back as the turn's checkpoint has them) — `POST projects/<id>/commit`,
  `…/push`, `…/pr`, `…/revert` (docs/CLI.md "Code mode's projects"). One request at a time, none
  while the thread's turn runs (the computer refuses a commit or a revert itself while a turn runs in
  that folder: 409 `busy`); what happened (or why not: a hook, nothing to commit, gh signed out)
  comes as a toast, a pull request's address with it, and the list is read again. The terminal is
  at that computer.

## The computer's own turns on the phone

A turn the **desktop app** runs — a thread started there, any conversation with an agent there — is
followed on the phone **live** and steered from it, as T3 Code's phone continues what its computer
runs (`brulion-acp`'s `appchats.rs`, `brulion-app-ai-devices`' `computerchats.rs`,
`src-tauri/src/remote_threads.rs`; the computer's side: docs/CLI.md "AI agents for
other devices" → "The app's own conversations").

* **How it reaches the phone**: the desktop app's agent sharing (`acp serve`, "Share agents with the
  phone") gets a grant of the app's own chat (`BRULION_APP_SHARE_TOKEN`, ipc `GrantScope::Share`) and
  hands the app's conversations on while the app runs (GET info's feature `chats`). The phone
  (`ComputerChats`, owned by WorkspaceAgents, the computers of its paired agents) asks each computer
  `GET chats` in a long poll — while the app is in front, or while a turn of a computer runs here
  (`setActive`; a question that comes while the phone is in a pocket is a notification): the
  conversations whose turn runs, waits or asks there and those that ended there in the last 10
  minutes (`acp::RemoteChat` — also a turn that ended before the app shared its conversations or
  started again: `WorkspaceChats::endedSince()`, the notebook's device state `chat/ended`), and the
  one shown here in full (`watch()`, the conversation a chat
  view showed last: its answer as it is written, tool calls, plan, the question with its options, its
  plan to approve, the file change it asks for, the messages waiting and whether they are held, its
  agent's options — `acp::RemoteChatDetail`).
  A computer whose app does not run answers 503 (asked again every 20 s), an older computer has no
  such endpoint (every 10 minutes), a network gone keeps the last state for two minutes, a device
  unpaired there asks no more.
* **Mirrored into the turn** (`WorkspaceChats::mirror`): the conversation's `ChatTurn` runs here with
  `remoteHost` the computer's name — its status, answer, thoughts, tool calls and plan as the
  computer says them —, so everything that shows a turn shows it: the chat view (with "Running on
  nixos — answer, stop or write from here: your messages wait there." above the field:
  `chatOnComputer`), the list's states, Code mode's sidebar, the top bar's count. `asking()`,
  `questionText()`, `questionOptions()`, `questionDiff()`, `questionPlan()` are the computer's, and
  `answer()` goes there (POST chats/answer); Stop goes there (chats/stop); a message written while it
  runs waits **there** (chats/send `mode: queue`; `steer()` sends it ahead, `mode: steer`) — the
  waiting messages are the computer's (`queued()` gives them with `remote: true`: shown, not taken
  back nor sent ahead from here). **Pictures** go along: each prepared as this device's own turn
  would send it to the model (`Workspace::aiPicture`: JPEG, 1568 pixels a side at most;
  `picturesForComputer()`), sent with the text (`pictures` of chats/send and chats/start), stored in
  the computer's notebook there and named by its page; once that computer took them this device's
  copies are deleted (`sentThere()`: the computer's come with the notebook's sync) — refused there,
  the turn runs from here with them as before. `stopAll()` and a
  page deleted here stop none of the computer's turns. A turn of this device's own is never taken
  over by a computer that lists the same conversation.
* **Its agent's options and held messages** (`computerDetail()`, `mirrorExtras()`): for a
  conversation that computer's app runs or ended lately, the options picker above the field shows
  that app's agent's options (`agentOptions()`: its model, mode, effort … as they are there) and a
  choice goes there (`setAgentOption()` → POST chats/option, for its next turn); the messages it
  holds after its turn was stopped or failed there are the conversation's held queue here
  (`queued()` with `remote: true`, `queueHeld()`), and Resume lets them go on there
  (`resumeQueue()` → POST chats/resume).
* **Its end**: the turn here ends with it; the answer is in the computer's page, which the phone reads
  (GET chats/page) whenever the computer's copy has more messages than this device's — the
  notebook's sync is slower — and shows until its own copy catches up (`computerPage()`,
  `ChatMessageModel`, `threadPlace()`); the answer's first line is a notification (as one of this
  device's would be), the conversation is unread when not shown, a failure there is the turn's
  failure here ("On nixos: …").
* **"On your other devices"** (`ComputerChats`, the remote threads of `src-tauri/src/remote_threads.rs`):
  what the desktop app is doing — each conversation running, waiting, asking or lately ended there,
  also on a phone or in the browser a paired computer relays ("The user's devices and their
  threads") — with the device's name and what it does or asks — above the chat's list of conversations and in
  Code mode's sidebar; a row opens it (also one this device has no page of yet: the computer's is
  shown).
* **Pictures in a remote thread** (`web/src/views/RemoteThreadCanvas.tsx`, `remotePictures.ts`,
  `RemoteThreadPictures.tsx`; `remote_threads.rs`): the canvas's composer attaches pictures — the
  picture button, a pasted screenshot, files dropped on it — as thumbnails with a button that takes
  each off again, and sends them with the message (`acp_remote_thread_send`'s `pictures`, POST
  chats/send), also a message of pictures alone. PNG, JPEG, WebP and GIF by their bytes, 8 at most,
  4 MiB each, 8 MiB in all: checked when attached (the refusal said at once, in English, Polish or
  German), again in Rust before the message leaves, and by the host, whose own refusal
  (`bad_pictures`) the composer says in the user's language. The app that runs the conversation
  keeps each picture among its notebook's attachments as `chat-<16 random hex digits>-<name>`
  (`keep_chat_pictures`, `page.saveAttachment`) and names it in the message, a line each
  (`brulion_acp::with_chat_pictures`): an AI agent gets the pictures with the prompt (ACP image
  blocks, also for a message that waited in the queue; a link to the file for an agent that takes
  none), the built-in assistant the text that names them. The transcript reads the lines back as
  the message's pictures (`split_chat_pictures`) and shows each from the host (`GET chats/picture`,
  `acp_remote_thread_picture`); the app's own Agents view shows them from the notebook. A device
  that publishes through a host takes no pictures (its inbox carries a few kilobytes a request):
  its canvas offers none.
* **One agent, both screens**: a thread of a project of a computer whose app shares its
  conversations — and any conversation that app runs or ended lately — runs its next turn **in that
  app** (`computerFor()`; POST chats/send) — its agent, its session, seen on both screens — instead of
  a session of this device through the shared agent (its partner here is this device's agent of that
  computer: `partnerOf()`); refused there (its copy of the notebook lacks the page yet, the app quit meanwhile), the turn
  runs from here as before. A new thread of such a project starts there too (`startThreadThere()`:
  POST chats/start with this device's agent's id there and the worktree that computer made;
  "Starting the thread on nixos…", `threadStartedThere`), and the view follows it from the
  computer's page until the notebook's sync brings it.

## The user's devices and their threads (design, 2026-11-30)

The two sections above work one way: a device follows and steers what **a computer** runs. This
design makes it any device toward any other of the user's: a computer follows and steers another
computer's threads and a phone's, and the browser build does too. What it adds, in pieces, each
tested before the next:

**Terms.** A **device** is one Brulion app of the user: a computer, a phone, the browser build. A
**host** is a device that serves (`brulion-cli acp serve`, which only a computer runs: docs/CLI.md "AI
agents for other devices"). A device that cannot serve — a phone, the browser — **publishes**: it
reaches out to the hosts it is paired with. Every device is a **client** of the hosts it is paired
with, its own computer's host included (the app asks its own `acp serve` as any other — built:
`AgentShare::ownHost()`, a token of the app's own in the server's environment, docs/CLI.md).
One list is made of what the hosts say, so a phone's threads reach a second computer through the
first, and nothing needs a phone to accept a connection.

1. **The list of devices** (`brulion-acp`'s `devices.rs`, the contract of `appchats.rs` extended; GET info's
   feature `devices`):
   * `GET devices` on a host: itself (`kind` computer, its app's state) and every device that
     publishes through it — `RemoteDevice {id, name, kind (computer | phone | browser), online,
     lastSeen, lastActive, features, scopes}`; `scopes` is what the asking device may do there
     (below), and `you` names the asking device (a phone publishing there leaves itself out).
     The client keeps the last answer per host in the notebook's device state (`devices/known`),
     so a host not reached still lists its devices with their last state — built
     (`DeviceDirectory::setStorage`: each device's last conversations with it, by when it was last
     heard of; a host unpaired meanwhile not listed).
   * The app's list (`brulion-app-ai-devices`' `devicethreads.rs`, `DeviceThreads`): this device first, then each other
     device once — by its id, whichever host lists it, the one that reached it last winning —, a
     device known only from the notebook's offers (`agentHosts`, `brulion-acp`'s `hostoffer.rs`) or seen in the
     tailnet (tailscaled's peers, `tailscale::Status` extended past Self, probed at `GET
     /acp/v1/info` on the default port) listed as **not paired** with a Pair action — built:
     `tailscale::Status::peers`, `AgentShare::tailnetComputers()` (the user's own, online, not a
     phone), `DeviceDirectory::setTailnetPeers()` (one that wants a token for GET info is Brulion;
     asked once), as the app comes to the front at most every 5 minutes; Pair opens Settings'
     pairing dialog with the address filled in.
   * An older host (v0.35.0: no feature `devices`) is one device, its threads from `GET chats` as
     today; nothing else is asked of it.
2. **Each device's threads and agents.** Its AI chat's conversations and Code mode's threads (a
   `RemoteChat` with its `project`, `worktree`, `branch` — a thread with a project is Code mode's —
   and `changed`, the files its last turn changed there, as its change card lists them: built,
   `WorkspaceChats::changedFiles`, the thread row's meta line "… · 2 pliki"; when a thread was last
   updated is its device's `lastSeen` while it runs, its `ended` after), and its agents: `GET
   chats`' `agents` — the app's partners (chatPartners: the assistant, its AI agents, extensions'
   partners) with how many of its conversations each has at work there (`running`), 16 at most —
   built (`acp::RemoteChatPartner`, ChatControl::liveAnswer, so a phone publishes them too;
   `ComputerChats::agentsOf`, DeviceThreads' `agents`). Whether an agent is signed out there is not
   told. A device's threads come from its host (`GET chats?device=<id>`; for the host itself the
   parameter is left out, as v0.35.0's).
3. **Publishing** (a phone, the browser): while the app runs, the device sends its conversations
   to each host it is paired with (`POST devices/publish {revision, chats, details?, active,
   lastActive}` — the same `RemoteChats` shape a host's app gives, the publisher's own
   `WorkspaceChats` in the role of `ChatControl::chatLive`; `details` the full state of the
   conversations someone follows — the host's `watch`, given with its answers and the inbox's, the
   inbox answered at once when another device opens one —, so a question's options, a plan or a
   change to approve, the answer being written reach them), again whenever they change (at most
   twice a second) and every 60 s; going to the background it says so (`active: false`); Android
   keeps publishing while a turn runs (the foreground service that runs the model). The host keeps
   the last publication in memory and on disk (its device state), so a device asleep still shows
   its threads, marked by `lastSeen`.
4. **Acting on another device's thread.** Answer a question, approve a plan or a file change, stop,
   send (now, queued or steered), change the agent's options, resume held messages, start a thread
   on one of its agents in its notebook or in one of its projects — the `chats/…` requests of
   today with `device=<id>`. For the host itself they go to its app as today. For a publishing
   device the host queues the request and the device takes it through a **reverse channel**: its
   own long poll `GET devices/inbox?wait=25` (the request, an id), done by the device's
   `WorkspaceChats` as if it were its own user's, acknowledged by `POST devices/done {id, ok,
   error, result?}` — `result` what its app answered (a new conversation's row: its `path`; 16 KiB
   at most), which the asking device gets with `done`; the asking device's request waits for that
   (25 s, then 504 `device_asleep`, which the app says: "Pixel did not answer: it may be asleep."; a
   message sent then runs from the asking device instead, as when a computer's app refuses one —
   built, `ComputerChats::errorText`). A new conversation on another device is started from Agenci:
   an open device this one may start threads on (its scope **start**, online or asleep) offers
   "Nowa rozmowa…" (AgentsDeviceStartDialog: one of its partners, the first message), sent as
   `chats/start` with no project (`DeviceThreads::start` → `ComputerChats::start` at the device's
   address), and the conversation opens once its app started it — built; a thread of one of its
   projects is started in Code mode as before.
5. **Access per device and scope.** A paired device's record on a host (`PairedDevice` in
   `acp-remote.json`) gets `scopes`: **see** (its devices and threads), **steer** (answer, approve,
   stop, send, options, resume), **start** (new threads on its agents). A device paired before has
   all three (what it could do already). A publishing device's own threads have its own rules:
   it publishes, with its threads, which devices may see, steer or start there (`allow`, its
   Settings), and the host relays only what both allow. Settings → AI → Devices lists every device
   with its three switches, Unpair per device (today only all at once), and the pairing of a new
   one (code or tailnet) — built (`brulion-app-ai-devices`' `deviceaccess.rs`; Settings' "Devices"
   group: a row per device, its kind and connection, "Sees threads",
   "Steers them", "Starts threads" as check boxes, Unpair asked first; a phone's allow kept in the
   notebook's device state, each host given its own). `brulion-cli acp clients` / `acp grant <device> see,steer` /
   `acp revoke <device> --scope steer` do the same on a host. On a host every endpoint of a paired
   device is checked (403 `scope` naming the one it needs, docs/CLI.md "Scopes" has the table):
   **see** reads — `GET streams/<s>/receive`, `GET sessions/<s>/turn`, `GET projects` and a
   project's `changes`, `diff`, `branches`, a terminal's `output`, the chats; **steer** acts on what
   runs — `POST streams/<s>/send`, `POST`/`DELETE sessions/<s>/turn`, a project's `commit`, `push`,
   `pr`, `revert`, a terminal's `input`/`resize`; **start** makes something new — `POST streams`,
   a project's `worktrees` and `terminals`, `chats/start`. Stopping its own stream or terminal needs
   none.
6. **Notifications on the device in use.** A question, a failure or an answer of another device's
   thread is notified by the device the user used last (`lastActive`, published by each device and
   given by its host; the app in front counts as in use), not by all of them; a device in the
   background with no other device more recently used notifies as today.
7. **Asleep and offline.** A device whose last publication or answer is under two minutes old is
   **online**; one that said `active: false`, or whose host lost it in the last 24 hours, is
   **asleep** — its threads as they were then, "last seen 14:02", a request to it waits as in 4.;
   older, or a host not reached, is **offline** — its last threads greyed, nothing sent to it
   (actions disabled with why). A host whose app does not run (503 today) is online without its
   app's threads: "Brulion is not open on nixos".
8. **No echoes.** A turn this device mirrors from another (`ChatTurn::remoteHost` set) is never
   served onward as its own (`ChatControl::noteTurns`, `chats`), so two computers following each
   other do not list each other's turns twice.

**The app's model** (`DeviceThreads`, `brulion-app-ai-devices`' `devicethreads.rs`, tested without a
UI; drawn in "Agents" —
docs/REDESIGN.md "Agents" → "Your devices", the place the lead's —, built behind the new look:
`AgentsDevices` in Code mode's sidebar, "Czeka na Ciebie" and "Pracują" from `ActiveThreads` with the
device in a thread's meta line, "Urządzenia" a row per other device — its kind's icon, its
connection in a word and a dot, its `running` and `waiting` counts — opening to its threads, "Sparuj"
for one offered, the header's "Zarządzaj urządzeniami" opening Settings → AI → Devices; the old
look keeps "On your other devices"): one list, a row per device and a row per thread
under it — this device first, the others by when they were last used, those not paired last; a
device's threads running, queued and asking first, then the ended, newest first; a device offline
without threads one row. Its roles are raw (the view formats dates and words): `rowKind` (device |
thread), `deviceId`, `deviceName`, `deviceKind` (computer | phone | browser), `thisDevice`,
`connection` (online | asleep | offline | notPaired | appClosed), `lastSeen`, and per thread `path`,
`title`, `threadKind` (chat | code), `project`, `branch`, `state` (running | queued | asking | failed |
ended), `waitingForYou` (a question, a plan or a file change to approve), `status` (what it asks, why
it failed or what it does: one line), `changedFiles`, `updated`, `agentName`, `canSteer`, `canStart`;
`runningCount` and `waitingCount` over every device (the rail's and the pill's violet dot and count),
a device's own `running` and `waiting`, and `otherDevices` (how many besides this one).
`ActiveThreads`, a proxy over the same model, has the running, queued and asking threads of every
device without device rows (the tree's Agents section; one source, so its connections once). A
thread row opens the chat view as a remote turn does today (`open()` → `openRequested`, `watch()`,
`ComputerChats` generalised from computers to devices); a device not paired asks to be (`pair()`).

**Tests**: `brulion-acp` (`tests/devices.rs`: the JSON of devices, scopes, publications and the
inbox, bounds and malformed input), `acp serve` (`brulion-cli-serve`'s `tests/acp_host.rs`: devices listed, a publication
relayed, the inbox round trip, a request to a device asleep, scopes refused, an older client), the
app's model (`brulion-app-ai-devices`' `tests/devicethreads.rs` over a fake transport: the merged
list, a v0.35.0 host, asleep and offline, notifications on the device in use, no echoes), and end
to end the desktop app's live threads (`tests/desktop/remote-threads.test.mjs`), then the Android
emulator.

## Threads a phone publishes

Points 3. and 4. of the design above as the app has them (`src-tauri/src/remote_threads.rs`,
`web/src/views/AgentsView.tsx`): a phone's own threads reach the computer, which lists them, follows
them live and steers them — the other direction of "The computer's own turns on the phone".

```text
phone                         host (acp serve of a paired computer)        desktop app / another device
  POST devices/publish  ───▶  keeps the last publication (memory, disk)
                        ◀───  {watch: [paths others follow]}
  GET devices/inbox?wait=25 ─▶ (waits)                                ◀──  GET devices
                                                                      ◀──  GET chats?device=<id>&since=&wait=&path=
                        ◀───  {requests: [{id, endpoint, body}], watch} ◀── POST chats/send {device: <id>, …}
  runs the request as its own user's
  POST devices/done {id, ok, result | code, message} ─▶  the asker's request answered (504 `device_asleep` after 25 s)
```

* **The phone publishes** (`start_device_publisher`, while the app runs): to every host it is
  paired with (`acp_devices_manage`'s devices), `POST devices/publish` with what `chatLive` lists of
  its own app (`host_chat_live`: its saved threads and the turns that run, `revision`, `chats`,
  `agents`), `kind: "phone"`, `active: true`, `allow: {"*": [see, steer, start]}` — every device
  paired with that host, within what the host lets each do (its `scopes` there) — and `details`:
  the full state (`RemoteChatDetail`: the answer as it is written, tool calls, plan, the question
  with its options) of the threads another device follows now, the `watch` of the host's last
  answer. Again whenever its conversations change (the revision `chatLive` long-polls on, looked at
  twice a second; two publications at least 500 ms apart) or what is followed does, and every 60 s
  (the host's `lastSeen`: under two minutes old is online, then asleep for a day, then offline).
  A computer publishes only with `BRULION_DEVICE_PUBLISH=1` in its environment (it serves
  instead; the switch is for the desktop app's end-to-end test and a computer that does not serve).
* **Its inbox** (`GET devices/inbox?wait=25`, one long poll after another once a publication was
  taken): the `chats/…` requests other devices send with `device=<its id>` — `chats/send`, `start`,
  `stop`, `answer`, `option`, `resume` — run by the same handlers `acp serve` reaches in the desktop
  app (`host_chat_send` …), without the asker's `from` (a message with an `id` keeps it, after the
  host's: whose id it is), and each answered with `POST devices/done`:
  `ok` with the thread's `path` and the request's flag (`stopped`, `answered`, `resumed` — never the
  whole thread: 16 KiB at most pass), or `ok: false` with the handler's `code` and `message`
  (`busy`, `not_found`, `no_question` …; an endpoint this version does not know: `not_found`),
  which the asker gets as 409. What the request did is published at once.
* **Refused**: a host that answers 401 — the phone was unpaired there, or its pairing ran out — is
  asked nothing more (no publication, no inbox) until the phone is paired with it again (another
  token); a host without the endpoints (404, an older one) is tried again every 10 minutes; one not
  reached every 15 s. The paired hosts are read again every 10 s, so a computer paired now gets
  its first publication within that. `acp_device_publish_status` tells it per host (`publishing`,
  `oldHost`, `unpaired`, `offline`), shown under each paired computer in Agents → Secrets and
  devices.
* **The host** (`brulion-cli-serve`'s `acp/devices.rs`) keeps the last publication, lists the device
  in `GET devices`, answers `GET chats?device=` from it and queues what is asked of it. A request
  whose 25 s ran out is answered 504 `device_asleep` **and leaves the device's inbox**: a phone
  that wakes up hours later is not handed a message its sender was told did not arrive.
* **The computer lists them** (`acp_remote_overview`): after each paired host that names the
  feature `devices`, and for the app's own `acp serve` while it shares agents (its loopback address
  with the app's own token, `AcpAgentsRuntime::own_share_host`), the devices of `GET devices` — not
  the host itself, not the asking device (`you`), not one it may not see — each with `GET
  chats?device=<id>`: a `RemoteHostStateDto` whose `deviceId` is `<host>~<device>` (`self~<device>`
  through the app's own server), with `viaDeviceId`, `viaName`, `kind`, `connection` (online |
  asleep | offline, the host's `lastSeen` and the device's `active`), `lastSeen`, `canSteer`,
  `canStart`. Agents → Devices shows such a device as a row of its own — its kind's icon, "online",
  "asleep" or "offline", "Publishes its threads through nixos · last seen 14:02" — with its threads
  under it (running, "Needs answer", failed) and "New thread on …" when it may start one there;
  the list is read again every 8 s while the view is open, also when no computer is paired here.
* **Followed live and steered**: a thread's row opens `RemoteThreadCanvas` as a computer's does.
  Every `acp_remote_thread_*` command takes the `<host>~<device>` id and names the device to the
  host (`device=` in the query of `GET chats` and `GET chats/page`, `device` in the body of
  `chats/…`), so the canvas long-polls `GET chats?device=…&since=&wait=&path=` (which also makes
  the phone publish that thread's details), fetches its transcript via
  `GET chats/page?device=<id>&path=<p>` (relayed through the device's inbox under scope `see`,
  with a dedicated payload limit of `MAX_REMOTE_PAGE_BYTES + 4096`), and sends composer messages,
  Stop, answers, options, delete, and rename (`chats/delete`, `chats/rename` under scope `steer`)
  to the phone's inbox (text only: a published device takes no pictures, "Pictures in a remote
  thread"). A phone asleep answers nothing: the host's "The device did not answer: it may be
  asleep" is shown.
  The open canvas starts from the thread's row as it was when opened and keeps itself current
  from then on: the list's own look every 8 s does not restart it (its transcript was cleared and
  read again with each look before).
  Regular vault sync (WebDAV/Nextcloud, Folder, Syncthing `.stignore`) never synchronizes
  `.brulion/chats/`: all AI chats and Code/Agent threads sync exclusively via live Tailscale/ACP,
  backed by a bounded device-local offline cache (`<app_data>/remote-threads-cache.json`) so
  previously synced host overviews and transcripts remain readable when a paired host is offline
  (`cached: true`, `lastSyncedAt`).
* **Not there**: `active: false` when the phone's app goes to the background and `lastActive` (the
  host tells asleep from `lastSeen`); a switch per device for what others may do (`allow` is every
  paired device, the host's scopes the limit); publishing from the browser build; Android keeping
  the publisher alive in the background while a turn runs.
* **Tests**: `src-tauri` (`remote_threads.rs`, a fake host over TCP: the publication and its
  details, the inbox's long poll and each request's answer, a host that unpaired the phone or let
  its pairing run out, an older host; the devices a host lists and a published thread followed and
  steered through it), `brulion-cli-serve` (`tests/acp_devices.rs`: a request that timed out never
  reaches the device later), Vitest (`AgentsView.publishedDevices.test.tsx`: the list, the look
  every 8 s, a thread followed and steered, asleep, the phone's own status) and the desktop app end
  to end (`tests/desktop/remote-threads.test.mjs`: the real app publishes to a fake host, answers
  its inbox and lists a phone that host relays).

## The view

`web/src/views/CodeView.tsx` (route `code`: the project's workspace, its Changes panel
`CodeChangesPanel` and its terminal) with `web/src/views/m10a/code/` (`CodeProjectHeader`, the
search panel, the file picker, `CodeCloneDialog`, `CodePrDialog`, `CodeScriptsModal`,
`CodeThreadsDrawer`, `EnhancedCodeTerminalPanel`), and `web/src/views/AgentsView.tsx` (Agenci: the
projects and their threads, the conversations, the ACP sessions); docs/UI.md "Code mode". On a
phone Code mode has no bottom navigation: the shell keeps the content above the system's navigation
bar itself (the WebView's safe-area insets), and a new thread's chips — who answers, the
approvals, the agent's options — are one row that scrolls sideways. A thread's messages are the AI
chat's (docs/UI.md "AI chat"): their text is selected with the mouse and copied with Ctrl+C, on
the phone through the message menu's "Select text".

**Agenci opens where it was left** (the new look's rail button, Code mode chosen in any way):
the app's Agents home — the thread shown in Code mode last (`code/lastThread`, written by every
route to a thread) while its page is there, else a new thread of the last project used
(`code/lastProject`), else of the first project, Notes only when there is no project. The UX
benchmark's round 1 (of the Qt app) found the rail's Agents landing on "Ask about your notes", the
way to a project's thread a 16-px "+" (T3 Code opens "What should we build in pantry?"). The sidebar's main action says
where a new thread goes: "New thread in pantry" (`CommandModel.newThreadProject()`), "New
conversation" in Notes.

**Setup scripts** (T3 Code's `runOnWorktreeCreate`): once a new thread's worktree is made
(`createWorktree`, before its first message is sent), the project's scripts that run then start in
the thread's terminal, in the worktree — those not waited for at once, those to wait for (`async:
false`, "Wait for it before the agent starts") one after another while `CodeSetupBanner` says "Setting
up the worktree…"; when they all ended with code 0 the message goes, when one failed (its exit code,
or it did not start) the banner says which and the user sends anyway or not (the message stays in
the field, the worktree stays: the next Send goes there without setting it up again). Without a
terminal on the device the scripts are skipped, said in a toast, and the message goes.

## Changes, checkpoints, commits

The Changes panel (`GitChangesPanel`, `CodeGit`: `src/app/gitpanel`; core `src/core/gitcli`) is
described in **docs/CODE-GIT.md**: T3 Code's diff sources (Latest turn / Turn N — what one turn
changed —, Uncommitted, the branch against a base, one of the newest 100 commits) with a diff per
file (side by side or stacked, wrapped, whitespace hidden, find, a tree of files; hunks staged,
unstaged or thrown away; lines commented into the chat's composer), a file's actions (open, copy the
path, stage, unstage, discard, take a side of a conflict), the branch (switch, create, stash), its pull
request's badge, ahead / behind, one quick action from the state (Commit… with a checklist of files
and a new branch, Push, Pull, Create PR… into a chosen base and from forks, Publish…, Initialize git;
pushing to the default branch asks first), a banner for a merge / rebase / cherry-pick with its
conflicts, and a turn's **Revert this turn…** / **Revert to before turn N…**.

**Checkpoints of threads**: before each turn of a thread's agent, `WorkspaceChats` takes a snapshot of
the thread's folder (`gitcli::Client::checkpoint`: a temporary index, `refs/brulion/checkpoints/<id>`;
the user's index, HEAD and stash never move) and starts the agent once it is made — the turn's status
says "Saving a checkpoint…" meanwhile; a folder that is no git repository, or git missing, starts the
turn without one; Stop meanwhile starts nothing. `WorkspaceChats.checkpoints(path)` lists them ({id,
at, message}: kept in the notebook's device state `code/checkpoints`, at most 30 a thread, the older
refs dropped), `lastCheckpoint(path)` the newest — CodeView gives the list to the panel as its
`checkpoints` (turn N's own changes: checkpoint N against checkpoint N + 1, the newest against the
working tree; "Revert this turn…" takes that turn out, "Revert to before turn N…" puts checkpoint N
back). While the agent works the panel polls git every 2 s and looks again at once when one of the
turn's tool calls ends (an edit, a command — the UX benchmark's round 1 saw "No
changes in this turn" beside "edited 1 file"); the latest turn with no change yet says "Turn in
progress…", not that the turn changed nothing; each answer written
refreshes it. The
panel's review comments go into the thread's composer; its Open in editor uses the project's
`openInEditor` (`brulion-app-projects`' `editors.rs`) for the file. "Edit from here" on a message of a thread
offers to put the files back to the checkpoint of that message's turn (`checkpointOf(path, number)`: the page's message number → the
turn, `restoreCheckpoint(path, id)` → `checkpointRestored(path, ok, message)`; docs/UI.md "AI chat").

**Where a thread's checkpoints live**: the list is this device's (device state, above: when, which
message, which folder — what the device ran or heard of), and **the newest turn's id is also in the
thread's page**, `checkpoint: <id>` in its frontmatter, written by whichever device ran the turn — the
desktop for its own turns, the phone for a turn the computer of the project ran for it
(`checkpointMade`). The page is what every device of the notebook shares (synced as the notebook is):
the desktop that has the project shows a turn the phone started ("This turn", "Revert this turn…": the
ref is in its repository — that computer took it), and the phone asks the computer for the changes
since the desktop's last turn. `lastCheckpoint()` takes the page's first; `checkpoints()` lists the
page's last when this device has not got it (its time unknown). A checkpoint id is no secret (a git
ref's name), and a page that names one of another repository shows nothing of it.

## Terminal

The Terminal panel (`EnhancedCodeTerminalPanel` in `web/src/views/m10a/code/`; `TerminalRegistry`,
`TerminalSession` and `TerminalView` in `brulion-app-terminal`; the xterm emulator in
`brulion-term`; the pseudo-terminal in `src-tauri/src/code_pty.rs`) is described in
**docs/CODE-TERMINAL.md**: each thread's terminals, kept — running, with their scrollback — while
another thread is shown (`TerminalRegistry`, keyed by the thread's page; a new thread's by its folder
until its first message), ended when the thread is deleted, their idle ones when it is archived,
their layout (tabs, splits, folders, commands typed, not run) back after a restart;
tabs of up to four terminals side by side or stacked, the project's scripts in new tabs; a find bar
over the scrollback, a context menu with Add to chat (the selection or the screen into the
thread's field), URLs and file paths (`path:line:column`) opened with Ctrl+click, marks on tabs
(new output, a bell, the exit code), shortcuts (Ctrl+J shows or hides it); a real pseudo-terminal
and an xterm emulator (colours, the alternate screen, mouse reporting, bracketed paste, OSC 8 links,
OSC 52 ignored). POSIX desktops and Windows 10 1809+ (ConPTY: PowerShell 7, Windows PowerShell or
cmd.exe); Android and the browser say there is no terminal.

## Files

The project's files beside the thread are described in **docs/CODE-FILES.md** (core
`src/core/codefiles`, area `src/app/codefiles`): the right panel's tabs Changes | **Files** |
**Search**, the file picker (Ctrl+P in Code mode: a fuzzy match over the folder's index from `git
ls-files` or a walk of the folder), the file viewer (syntax colours, line numbers, pictures, a line
marked; lines selected → a review comment in the composer), the project search (Ctrl+Shift+F:
ripgrep, git grep or Brulion's own), a thread's **@-mentions** of its files and folders (each named
file also sent to the agent as a `resource_link`) and links of answers and tool calls to the
thread's files opening the viewer at their line (`CodeView.openFileInViewer(path, line)`).

## What is not there yet

* Windows: Code mode's tests run there (CI: the terminal on ConPTY, git and gh with Windows paths,
  the Changes panel), not yet a session by hand with a real agent; a worktree of a repository whose
  paths pass 260 characters needs git's `core.longpaths`; a terminal before Windows 10 1809.
* The rest of docs/CODE-GIT.md "Not done (yet)".
* Threads on the phone: the branch picker and "Revert to before turn N" of a project of another
  computer (the phone commits, pushes, opens pull requests, reverts the last turn and opens its
  terminal there), the commit message and pull request written by AI there; a waiting message of a
  turn the computer's app runs taken back there.
* The user's devices: whether a device's agent is signed out there; a new thread of one of a
  phone's projects (a phone has none) or the assistant chosen on a device whose default partner is
  another (chats/start names no partner for it); tried on a real phone in a real tailnet and with
  the browser build ("The user's devices and their threads" above); what "Threads a phone
  publishes" lists under "Not there".
* Multi-repository projects and custom worktree layouts: T3 Code 0.1.10 (its t3.json schema:
  `$schema`, `iconPath`, `defaultThreadEnvMode`, `worktreeSubmodules`, `scripts`; nothing in its
  settings either) has no such fields to follow — left until it has.
* Cloning: other hosts' repository lists (GitLab, Forgejo, Bitbucket — their addresses clone, their
  lists are not shown), T3 Code's "Clone into host folders" (`<host>/<owner>/<repo>`), a new project
  made from nothing (`git init` with a README, a GitHub repository published for it), copying a
  project's ignored files (`.env`) to a clone on another computer, cloning on a computer that shares
  its agents from the phone.
* T3 Code's in-app browser for `previewUrl` (the system's browser opens it): the desktop app is a
  Tauri v2 WebView, so a preview could be a second webview window of the app's own (WebKitGTK,
  WebView2, WKWebView; Android's WebView), which is not built yet; the browser build can only open
  the address in a new tab.
* Zoom and search in a PDF of the viewer (docs/CODE-FILES.md "Not done").
