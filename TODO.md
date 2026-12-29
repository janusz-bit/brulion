# To do

Actionable engineering backlog for Brulion (100% pure-Rust backend + Tauri v2 + React/TypeScript +
WebAssembly). Items under `## Backlog` are ordered by priority and scope for future engineering or
orchestrator runs.

## Rules for AI agents

* **Bug-hunt & convergence bar (anti-Hydra):** During this active orchestrator loop, every bug fix
  MUST start with a failing regression test that reproduces the defect before applying the fix, and
  every test item MUST add substantive, behavior-verifying autonomous tests (including Polish
  diacritics `ąćęłńóśźż`, edge cases, and malformed inputs where relevant — never trivial smoke
  padding). Once the backlog is executing, report **only** code-verified out-of-scope **P0/P1
  defects** (crash, data loss/corruption, sync/concurrency race, security/privacy flaw, or broken
  build/CI/packaging — with `**Scope:**`, `file:line`, acceptance criteria, and autonomous test
  plan) under `## Follow-up TODO Proposals` in the PR body. Do not pad with cosmetic polish,
  refactors, or speculative enhancements. Deduplicate against existing entries before adding.
* **Parallel orchestrator ownership (`maxConcurrent > 1`):** When running as a parallel worker, do
  **not** edit `TODO.md` or `docs/MANUAL_CHECKS.md` in your PR (otherwise parallel PRs conflict on
  every merge); put `Implements TODO: <exact item title>` at the top of the PR body and list any
  verified out-of-scope P0/P1 defects under `## Follow-up TODO Proposals` (or `None verified.`).
  The orchestrator updates `TODO.md` centrally in batches after PRs merge.
* **Respect settled decisions:** Read `docs/DECISIONS.md`, `docs/PRIVACY.md`, `docs/GOOGLE_PLAY.md`,
  and `CLAUDE.md` first. Never propose dropped, paused, or rejected directions (C++/Qt/QML/CMake,
  `atrament-rs`, model fine-tuning, PR #55 Nix compiler flags) and never add forbidden Android
  manifest permissions (`RECORD_AUDIO`, `MODIFY_AUDIO_SETTINGS`, `CAMERA`, `ACCESS_NETWORK_STATE`).
* **Keep this list 100% agent-executable and autonomously verified:** Verify all changes
  autonomously (Rust `cargo test`, Vitest, Playwright WASM E2E, desktop Xvfb E2E, JVM Kotlin unit
  tests, script tests) without human intervention. Put only true physical-device, real-account,
  code-signing, and store-submission checks in `docs/MANUAL_CHECKS.md`.

## Backlog

### Post-UI Independent Live QA

Independent testers go through the running app in four domains (`editor + menus`,
`planning + knowledge`, `settings + ai-extensions + desktop-native`, `mobile` at
`412×915`/`360×800`/`844×390`, dark & light); what they reproduce comes here, is fixed, and the
next round runs on the new `origin/main` until one finds 0 bugs.

* Round 1 (`f29d3cff0`, 2026-12-21): all items merged (#973–#1008).
* Round 2 (`269057add`, 2026-12-22): the items below, each reproduced twice in the running app and
  its cause read in the code unless it says otherwise. Line numbers are those of `269057add`.
  Merged so far: #1011–#1014, #1020–#1030, #1032, #1033, #1038–#1041, #1043–#1050, #1052, #1053,
  #1055–#1060 (0.54.0), #1062, #1063.
  Found while they were fixed and reviewed: a note rewritten by another program is overwritten with its old text (P0, #1016), an
  app with a PIN that cannot be opened after a restart (P0, from v0.47.0 on, #1031), and the items
  marked "found in review", whose cause is read in the code at `72f12dc6d`.
  Not tried in it, so round 3 begins with them: a calendar day picked while the notebook still
  loads, the toasts of sync conflicts, the context menu of a calendar event (needs CalDAV), the
  picture occlusion and annotation editors, a question asked by a notebook's own extension, and
  the windows of the phone's second pass at 360×800 and 844×390.
* Open questions to the owner, no items:
  * #910 made Agents answer through ACP agents only, and the chat pane went the same way, while
    Settings → AI and the user guide still promise answers of the provider set up there.
  * The ticks of a day whose journal page is encrypted stand readable in `.brulion/habits.json`
    (#1049; `docs/SYNTAX.md` and the guide say so): is that right, or should they wait for the
    unlock?
  * On a touch screen no field of an extension's form takes the focus by itself, so that the
    keyboard does not cover the form (#1055, `fieldFocusWanted` in `useViewport.ts`): keep it so?
  * Home on Android saves a half-typed title too, which renames the file (#1057): keep it so?

- [ ] **P1: bases — "New base" with the name of one that exists replaces it without a word, and an open base does not see a change from outside**
  - **Scope:** `web/src/views/BasesView.tsx` (`handleCreateBase`, `handleSaveYaml`, `loadListAndEval`), `bases.save` (`save_base_or_row_edit` in `rust/crates/brulion-app-shell/src/obsidian_features.rs`, `BasesSaveParams` in `protocol.rs`) and the generated RPC types, the bases inside a note (`web/src/shell/{InlineRichBlock,RichPageBlocks}.tsx`). After the items on blocks, which change `BasesView.tsx`, too.
  - **Problem:** both shown in the running desktop app on 2026-12-24. (1) With `Książki.base` in the notebook press "New base", type "Książki", Enter: the file has the three default views now, its filters and columns are gone, nothing was asked or said. `bases.save` writes what it is given whatever stands there (`vault.write_text`); so does "Save" of the YAML panel over a base that a sync has changed since it was opened (read in the code). (2) A base is open and another program adds a note that belongs to it: the table does not show it for 30 s and longer; opened again it does. `BasesView` reads the base when it opens and after its own actions only. (3) Read in the code (#1066): `bases.saveCells` takes the new value of a cell alone (`BaseCellEditDto`, `save_base_cells`), so a value that a sync brought while the cell was open is written over; a property and a table's cell are guarded since #1057.
  - **Acceptance criteria:** a new base never replaces a file: a name that is taken is said, and the text stays in the field. A YAML saved over a file that changed meanwhile is refused with the reason and stays in the panel; nothing of either version is lost. An open base follows a change of the notebook as the other views do, without a jump of the scroll, and a cell that is being edited keeps what is typed. A cell whose value is another one than when the typing began is not written over: what was typed is said, with "Copy"; undo and redo of the grid follow the same rule.
  - **Test plan:** Rust: `bases.save` for a new base over an existing one (another case of the letters, another spelling with diacritics, without `.base`), with an old version, for a file that is gone. Vitest: both refusals, a `vault.changed` while a cell is edited (Polish text). `tests/desktop`: both cases above, the file read from the disk.

- [ ] **P1: encrypted notes — a week or a month whose page is encrypted gets a second, plain page**
  - **Scope:** `periodic_file_for`, `existing_periodic_note` and `ensure_periodic_note` in `rust/crates/brulion-notebook/src/periodicnotes.rs`, their callers (`lifecycle.rs`: `build_periodic_list`, `periodic.open`, `periodic.append`; `unwritten.rs`; `brulion-cli/src/commands/journal.rs`). After #1064, which did it for the days (`day_note`).
  - **Problem:** reproduced by two models in throwaway tests over `MemFs` (#1064): with `journals/2026-W52.mdenc` in place `periodic.open` answers `journals/2026-W52.md`, and the first change writes it in plain text beside the encrypted one.
  - **Acceptance criteria:** as for a day: the encrypted note is the note of the week or the month; it takes what is added while it is unlocked, the answer names the lock while it is not, no plain file appears, other spellings of the name included.
  - **Test plan:** Rust over `MemFs`: `periodic.open`, `page.read`, `page.write`, `editor.command`, `week append` and `month append` with an encrypted note, locked and unlocked; `tests/desktop`: the week opened from the calendar, the folder read from the disk.

- [ ] **P1: encrypted notes — a new page with the name of an encrypted one is made beside it in plain text**
  - **Scope:** `planned_page` and `create_page` in `rust/crates/brulion-notebook/src/pages.rs` and their callers: `page.create` and `page.followLink` (`shell.rs`), `create_page_from_template` (`lifecycle.rs`), `notebookhost.rs` (`brulion.write`, `append_to_page`), `plan.rs` of the automations (`brulion://new`), `brulion-cli` (`page create`, `template apply`, `clip save`, `extensions.rs`). After #1064.
  - **Problem:** reproduced by two models over `MemFs` and with `brulion-cli` (#1064): with `Dom.mdenc` in place, following `[[Dom]]` makes an empty `Dom.md`, and later links lead there; `page.create` with the title `2026-12-24` in the journal's folder makes the day's plain page. What is written there next stands in plain text. So do (seen over `MemFs`, #1064) renaming a page to the date (`page.rename`), moving one of that name into the journal's folder (`page.move`) and extracting with the date as title (`page.extract`), and, read in the code, the browser edition's text import (`web/src/rpc/browserParity.ts`) where new pages go into the journal's folder.
  - **Acceptance criteria:** the encrypted page is the page of that name: links open it, creating it answers that it exists, nothing plain is written beside it.
  - **Test plan:** Rust over `MemFs`: each caller with an encrypted page of the name, in another case of the letters, in NFD and with the older ending `.encrypted`; `tests/desktop`: a link to an encrypted page clicked, the folder read from the disk.

- [ ] **P1: scanner — pages not saved yet are lost when Android ends the app** *(proposed by PR #1079, 2026-12-25)*
  - **Scope:** `work` state in `web/src/views/m10a/scan/ScanView.tsx:118` (and Android camera/process persistence if needed).
  - **Problem:** confirmed in `web/src/views/m10a/scan/ScanView.tsx:118` (`const [work, showWork] = useState<ScanWork>(NO_WORK);`): all unsaved scan pages live solely in component state. When Android terminates Brulion in the background while the camera app is in front, every page of the in-progress scan is lost.
  - **Acceptance criteria:** after an Android process restart during scanning, the scanner restores the unsaved pages (or explicitly informs the user if they are gone).
  - **Test plan:** `tests/android`: capture/import two pages, `am kill` in the background, relaunch and verify the unsaved pages are restored (or reported cleanly).

- [ ] **P1: habits — `brulion-cli habit list` fails with `extension_error` for a long history** *(proposed by PR #1072, 2026-12-25)*
  - **Scope:** `rust/crates/brulion-cli/src/commands/habits.rs:52` (`WasmLimits::default()`), `plugins/nawyki`, the built-in `.wasm` built anew.
  - **Problem:** found in the independent review of #1072, the same on `main` before it: ten daily habits checked for two years (7,300 checks, 740 files) use up the plugin's instruction budget, and the command answers with an error instead of the habits.
  - **Acceptance criteria:** `habit list`, `tick` and `set` answer for ten daily habits over ten years; a plugin of a notebook keeps its limits.
  - **Test plan:** a CLI test over such a generated notebook that fails with today's limits.

- [ ] **P1: agents — a quit loses what waits for an agent while another notebook is open, or the app is locked** *(proposed by PR #1073, 2026-12-25)*
  - **Scope:** `write_owed_on_exit` and `owe_the_rest` in `src-tauri/src/remote_threads.rs`, `keep_conversations_on_exit` in `src-tauri/src/acp_agents.rs`, `persist_agent_thread_without` in `rust/crates/brulion-app-shell/src/shell.rs`.
  - **Problem:** older than #1073, named there under "Known limits". The messages that wait in the line of a thread, the half of an answer that was being written and what the thread is still to be told are in memory alone; a quit writes them only into the notebook that is open and unlocked.
  - **Acceptance criteria:** after the quit they are in the thread's file of their own notebook, merged with what a sync brought; conflict copies are left alone, and nothing is written in plain text that the notebook keeps encrypted.
  - **Test plan:** `src-tauri`: a quit with a waiting message and another notebook open, and one behind the lock, then a start and the thread read; `tests/desktop`: the first of them.

- [ ] **P1: Windows — now and then the app ends by itself within seconds of its start** *(seen in CI on three branches, 2026-12-25)*
  - **Scope:** what runs in `src-tauri/src/` around the first `app.bootstrap` on Windows (`lib.rs`, `notebook_windows.rs`, `tray.rs`, `webview_privacy.rs`, the window's first frame), `.github/workflows/desktop-e2e.yml`; the cause is not known.
  - **Problem:** the desktop tests on Windows lost the app right after a start in jobs 159732493120 (#1067), 160030726272 (#1068), 160036483931 (#1064) and 160180070147 (#1086, which changes texts only), in four different test files; the branches share nothing there. Three times the exit code is known: twice 3221225477 (0xC0000005, an access violation), 1.4 and 1.7 s after the start, and once 3221226356 (0xC0000374, a corrupted heap), 1 s after it, each time just after "first app.bootstrap answered". None of the 202 complete Windows jobs from 2026-12-21 to 2026-12-24 00:52 UTC has it, three of the about sixty since then do; in between `src-tauri` changed on `main` only with #1057 (`7299c67ff`: `notebook_windows.rs`, `tray.rs`, `commands.rs`, `lib.rs`), which v0.54.0 has. That is a pointer, not a proof; the runner image is the same (windows-2022, 20261213.394). Each job starts the app over a hundred times, so it is rare, and nobody has reproduced it at will.
  - **Acceptance criteria:** a dump of the crash says where it is, the cause is named and mended (or the library's fault is reported and worked around), and at least 2,000 starts in a row on Windows end none of them this way.
  - **Test plan:** `desktop-e2e.yml` on Windows: Windows Error Reporting keeps dumps of `brulion.exe` (`LocalDumps`) and uploads them with the artifact when a test failed; a script, started by hand, that starts and ends the app many times.

- [ ] **P1: blocks — Vim `A` (or `cc`), Enter and a letter before `vim.feed` answers loses the letter** *(proposed by PR #1066, 2026-12-25)*
  - **Scope:** `readVimKeys` in `web/src/shell/BlockOutliner.tsx:4079`.
  - **Problem:** seen on `main` during #1066 (probe with answers 80 ms late) and unchanged by #1066: `A`, Enter, `X` at once on `"raz"` drops `X` without a word before `vim.feed` answers.
  - **Acceptance criteria:** `A`, Enter, `X` at once on `"raz"` yields `"raz"`, `"X"`.
  - **Test plan:** `OutlinerVimBlocks.test.tsx` with a delayed `vim.feed` response.

- [ ] **P1: blocks — Enter, then a click back into the same block before the answer puts typed text in the new block** *(proposed by PR #1066, 2026-12-25)*
  - **Scope:** `placeCaret` in `web/src/shell/outlineSteps.ts:619`.
  - **Problem:** seen on `main` during #1066 (probe with answers 80 ms late) and unchanged by #1066: `"raz"`, Enter, click behind `"r"`, `X` before the split answers puts `X` into the new block instead of `"rXaz"`.
  - **Acceptance criteria:** `"raz"`, Enter, click behind `"r"`, `X` produces `"rXaz"` and an empty block below.
  - **Test plan:** `BlockOutliner.typedOn.test.tsx` with a delayed split response.

- [ ] **P1: cleanup — offers pages and pictures that only a query, a cover or a bookmark shows** *(proposed by PR #1080, 2026-12-25)*
  - **Scope:** `rust/crates/brulion-notebook/src/cleanup.rs:51`, `cleanupscan.rs` (`find_query_names`), `rust/crates/brulion-views/src/cells.rs:453`, `rust/crates/brulion-app-shell/src/obsidian_features.rs:1105`.
  - **Problem:** verified on `main` during #1080 (items moved by clean-up go to `.trash/`): `cleanup.rs:51` and `find_query_names` only know names in ```` ```query ```` blocks. Not recognized: pages named by inline queries (`= [[Góra]].h`), dataview (`FROM "Jezioro"`), or ```` ```base ```` blocks; gallery covers (`cells.rs:453`) whose path is percent-encoded beside a Polish letter (`banner: "[](assets/Góry%201.png)"`) or uses YAML `\u` escapes; and bookmarked pages (`list_bookmarks`, `obsidian_features.rs:1105`), even though favourites are kept.
  - **Acceptance criteria:** none of these files is offered by `cleanup.scan` or `brulion-cli cleanup list`; a page whose title is only an ordinary word in a note still is (e.g. `(Linux)` does not protect `Linux.md`).
  - **Test plan:** a row for each form in `rust/crates/brulion-app-shell/tests/cleanup_unread.rs` with Polish names, each beside an unreferenced page that stays offered; the same rows through `brulion-cli cleanup list`.

- [ ] **P1: notes — a picture from the web is fetched as soon as a note is opened, with "Show pictures from the internet without asking" off** *(proposed by PR #1068, 2026-12-25)*
  - **Scope:** `web/src/shell/InlineMarkdown.tsx` (the embed `![[https://…]]` and `![](https://…)`), `webPicturesShown`.
  - **Problem:** read in the code, older than #1068. Both forms give the address straight to an `<img>`; `webPicturesShown` is read by the settings, the gym's exercises and the pages of extensions alone. `docs/SYNTAX.md` ("Pictures from the internet") and the guide promise that opening a synced or imported note contacts no server, so whoever wrote the note learns when, and from which address, it is read.
  - **Acceptance criteria:** with the setting off a note asks for no address until "Show" is pressed on that picture; a host of a private network waits for "Show" also with it on.
  - **Test plan:** Vitest: both forms with the setting off render no `<img>` with a web address, "Show" does; `tests/web`: a server of the test's own hears nothing when the note is opened.

- [ ] **P1: drawings — `drawing.save` does not name its notebook** *(proposed by PR #1068, 2026-12-25)*
  - **Scope:** `DrawingSaveParams` in `rust/crates/brulion-app-shell/src/protocol.rs`, `drawing.save` in `editor_extras.rs`, its callers in `web/src/views/DrawingBoard.tsx` and `web/src/shell/DrawingBoardModal.tsx`.
  - **Problem:** shown in review with a simulated shell, not as a race in the app; older than #1068. A new drawing that is saved while another notebook is being opened is written there. `page.write` and `canvas.save` refuse that with `other_vault`.
  - **Acceptance criteria:** a save names the notebook its drawing was begun in, and is refused in another one; the drawing stays unsaved and says so.
  - **Test plan:** Rust: `drawing.save` with another notebook's path; Vitest: a save on its way while the notebook changes.

- [ ] **P1: sync — what the app's own sync writes over is in no version history** *(found in the review of PR #1081, 2026-12-25)*
  - **Scope:** `run_sync_blocking_with_options` and `execute_sync_pass` in `src-tauri/src/sync.rs`; `History` in `rust/crates/brulion-vault/src/history.rs` is only used.
  - **Problem:** seen in the desktop app with a folder sync: a page that another device had replaced by one line came down, and the page's version history is empty; what it held is nowhere on this device. (A page deleted there is in `.trash/`.) The pass opens the notebook with `Vault::new(&vault_root_norm, "", …)`, and a vault without a device folder has no `History` (`Vault::new` in `vault.rs`), so `snapshot_cached` keeps nothing for a write with `ChangeSource::Sync`, although `history.rs` says that versions with the reason "sync" are always kept. After the pass `on_external_change` opens the notebook again and drops the old contents, so the file watcher leaves a version only when it happens to be faster.
  - **Acceptance criteria:** the text that a pass replaces or merges into is in the page's version history with the reason "sync", in the device folder the app reads, on desktop and Android, without waiting for the watcher; a pass that changes nothing adds no version; the history stays outside the notebook and is never synced.
  - **Test plan:** `src-tauri/src/sync.rs` with the folder provider: a download over a page and a merge, then the page's versions and their texts, with Polish names; the same with the app's shell open and no watcher.

- [ ] **P1: extensions — a plugin's companion `.wasm` is read again after its approval was checked** *(proposed by PR #1081, 2026-12-25)*
  - **Scope:** `wasm_note_code_state`, `discover` and `load_code` in `src-tauri/src/extensions_vm.rs`.
  - **Problem:** older than #1081, reproduced in a throwaway test. The fingerprint of the companion file is compared with the approved one, then `load_code` reads the file again and loads what is there then. A sync or another program that replaces the file between the two reads gets code run that nobody approved on this device, with the note's permissions.
  - **Acceptance criteria:** the bytes that are loaded are the bytes whose fingerprint was compared; a file replaced in between is loaded only after its own approval.
  - **Test plan:** in `extensions_vm.rs`: approve a note with `listener.wasm` (no commands), `discover`, write `example_hello.wasm` over the file, `apply_candidates`: today the plugin is loaded with the 4 commands of the other binary. A plugin with an unchanged companion loads and keeps running.

- [ ] **P3: small faults found in the independent reviews of 2026-12-23**
  - **Scope:** one line each; every point stands by itself and can be its own pull request.
  - **Problem:** each was seen in a scratch test, in the running app or in the code; most are older than the pull request they were found in.
    - Drawings (#1033): an SVG drawing with more than 500,000 points is saved although it cannot be opened again (`drawing_file` in `editor_extras.rs` reads back the Excalidraw formats only; `drawingfile::reads_back` knows the limits). An import that fails while it writes says that the file could not be read (`web/src/shell/drawingErrors.ts`). The text of a damaged `.excalidraw.md` can no longer be opened as a note.
    - Graph (#1027): the query `tag:name` hides the node of the tag itself (`node_matches_graph_query` looks for ids with `tag:`, the index writes `#name`).
    - Pages: undo and redo have no error handling (`PageView.tsx`), so one that fails says nothing.
    - Pages: the word count comes about 0.1 s after the text; in a window of 1200×800 with the side
      panel open it takes another line of the toolbar and pushes the text 41 px down. Keeping room for
      it is a choice of look: ask the owner.
    - Gym (#1039): tidying a set drops the weight of `MC+10 kg 3×60 s` and of `32 kg 40 m`; the
      steppers of "Today" have no guard against a second press while the first is on its way.
    - Agents (#1058): an approval answered from the phone or the command line stays in the thread's
      view until the turn ends: no event tells of it.
    - Agents (#1057): in a thread of another computer the text field loses the keyboard when the
      first message turns its start into the conversation (`RemoteNewThreadComposer` and
      `RemoteThreadCanvas` in `web/src/views/AgentsView.tsx`; for the threads here `ThreadCanvas`
      mended it).
    - Agents (#1057): a message sent in the moment between an answer's end and the next one of the
      queue is refused ("A turn is already in progress…") and comes back to the field; it could join
      the queue.
    - Agents (#1057): when the app ends in the moment in which a turn ends, the message just taken
      from the queue can be in neither place (`next_queued` in `src-tauri/src/acp_agents.rs`).
    - The app's lock: a reminder's notification shows its title and text while the app is locked.
    - Windows (#1057): when the process that draws a window dies while the app asks about a quit, the
      other windows keep the answer "Discard" and do not ask again (`subscribeQuitRequested` in
      `nativeBridge.ts`).
    - Windows (#1057): "Discard" given to a quit that waits for another window's answer also closes a
      window by its own button without a question (`mayLeaveWindow` and `keptTextIsLetGo` in
      `web/src/store/appStore.ts`).
    - Drawings (#1057): after drawings of the same content were opened under two names, a save under a
      third name is compared with the one read last (`DrawingBases`).
    - Drawings (#1057): "Save" pressed before a drawing from the disk is on the board says that there
      is such a file already (`handleSave` in `DrawingBoardModal.tsx`); nothing is written over.
    - Pages (#1057): Ctrl+S in Source mode while the new title that Home saves is on its way can say
      that the note is not found (`handleSaveSource` in `PageView.tsx`); the text stays in the editor.
    - Fields (#1057): what is typed on while Home's save is on its way is saved after it, and a lock
      or a quit that comes between the two does not wait for the second save (`leave` in
      `web/src/shell/typedField.ts`, "Apply" of `FrontmatterEditor` in `TypedPropertyRow.tsx`).
    - Fields (#1057): a text given up with Escape after Home, and typed anew before Home's save is
      answered, is told as changed outside (`keptOf` in `typedField.ts` compares the base by
      reference); nothing is lost.
    - Blocks (#1057): a list pasted into an "add a block" row that Home has saved, and the page left
      before the paste fails: what stood in the row is in the note twice (`flushPendingAppend` in
      `BlockOutliner.tsx`).
    - Tasks (#1059): on a phone held sideways, or with the keyboard open and the focus in the card,
      the list scrolls a little further than it has to: the room kept for the pill
      (`scroll-padding-bottom` of `.shell-sheet` in `android-mobile.css`) is more than is needed there.
    - Habits (#1049): `cleanup.trash` called by hand with a day's note does not take over the ticks
      that stand in this note only, as deleting the note does (`cleanup_trash` in `shell.rs` calls
      `sync_events`, not `sync_notes_gone`).
    - Blocks: a change of one block in a note of 5000 blocks takes about 0.3 s in a development build
      (`updateBlock`).
    - macOS (#1057): Quit in the Dock, logging out and shutting down end the app without asking about
      a text the Source editor could not save (⌘Q and the menu ask; `docs/TAURI.md`).
    - Notebooks (#1063): "Remove from list only" leaves the notebook's files and drops its drawings,
      comments, tables and PDF notes that are not saved, without a word (`deleteVault` in
      `web/src/store/appStore.ts` calls `forgetNotebookSessionDrafts` for this choice, too).
    - Habits (#1062): a definition whose name carries a tag, a link or a check (`- Bieg #zdrowie`,
      `- [[Bieg]]`, `- [ ] Bieg`, `+ Bieg`) is not known as the same habit when "Bieg" is added again:
      a second one is appended. The view also takes for a definition what stands inside `<!-- -->`, in a
      table's cell, in a sentence, in code within a list item or a quote and right below a heading;
      `brulion-cli habit list` does not.
    - Log: every start says that the previous session "ended without closing", after a proper quit too:
      nothing calls `Logger::end_session` (`rust/crates/brulion-log/src/logger.rs`; its place is
      `cleanup_on_exit` in `src-tauri/src/lib.rs`).
    - Agents: while an agent takes long to start, the field is empty and the start screen stays, and
      nothing says that the prompt is on its way (`submitComposerMessage` in
      `web/src/views/AgentsView.tsx`; a start that fails puts the text back).
    - Forms (#1063): what is typed in a form of the calendar or the habits, in the title of a quick capture
      or in another dialog that asks before it closes (`useDiscardConfirm`) is not asked about at a quit.
    - Start (read in the code, #1063): the start view closes although `openVault` answered `false`
      (`web/src/views/StartView.tsx`), so the app shows the notebook that was open before.
    - Tests (#1063): seed 62 of the random walk in `web/src/shell/UnsavedWorkProtection.test.tsx` (1–20
      are run) fails on `main`, too; why is not known yet.
    - Image viewer (seen in the desktop app, #1063): after the app was locked and unlocked over it, Escape and
      the arrows do nothing until it is clicked: it hears keys on its own element alone (`ImageLightbox` in
      `web/src/shell/OfmBlocks.tsx`, no `useOverlay`), and the lock gives the focus back to nothing.
    - Media player (read in the code, #1063): where the engine has no full screen for elements
      (`document.fullscreenEnabled` is false, Safari on an iPhone) the button "Full screen" does nothing
      (`toggleNativeFullscreen` in `web/src/shell/MediaFullscreen.tsx`): it should not be there.
    - Messages (#1063): a message closed with its button by the keyboard, or going by itself while the button
      has the focus, leaves the focus nowhere (`ToastStack.tsx`): it should go back where it came from.
    - Messages (seen in the pictures of #1067): on a phone a long message with a button is squeezed into a
      column of about 130 px beside it, up to ten lines in a capsule that looks like a blot (`.b-toast` in
      `web/src/styles/app.css`): below 600 px the button belongs under the text, and the corners of a card.
    - Guide (#1068): the page on drawings still describes what the app does not have (eleven more shapes, copy
      and paste with excalidraw.com, a background colour of one's own, buttons for the pages of a PDF).
    - Desktop tests: `agents-changes-reload.test.mjs` and `agents-thread-composer-acp.test.mjs` fail on a computer with a real `claude` on the `PATH`; they should bring a `PATH` of their own.
      `unsaved-work-question.test.mjs` presses Escape after the title is typed without waiting until it
      is saved.
  - **Acceptance criteria:** the point taken no longer happens, and its line here goes.
  - **Test plan:** for each point a test that fails before, in the suite of its own area.

- [ ] **P1: bookmarks — the side panel saves its whole list over a file it has not read** *(proposed by PR #1082, 2026-12-25)*
  - **Scope:** `PageTree` in `web/src/shell/PageTree.tsx`; `list_bookmarks` and `save_bookmarks` in `rust/crates/brulion-app-shell/src/obsidian_features.rs`.
  - **Problem:** read in the code, older than #1082. "Add", "new group" and "remove" send the whole list the panel holds (`persistBookmarks`), and `save_bookmarks` writes it as the whole `.brulion/bookmarks.json`. The panel's list is not the file's (1) between the opening of a notebook and the answer of `bookmarks.list`: it is still that of the notebook before; (2) after that call failed: the error is swallowed and the old list stays; (3) when the file is damaged, half synced or over 2 MB: `list_bookmarks` answers an empty list, as for no file, and the next "add" replaces it; (4) when a sync changed the file meanwhile: the panel reads it only when the notebook changes. Each time bookmarks are lost without a word, and there is no copy in `.trash`.
  - **Acceptance criteria:** a change of the bookmarks keeps every bookmark that is in the file at that moment, of the notebook that is open; a file that cannot be read is told and not written over, as for the habits and the macros (`store_unreadable`); until the list is read the buttons do nothing or wait.
  - **Test plan:** Rust: a damaged and a cut file refuse the save and stay byte for byte; a save made from an older list keeps what came in since. Vitest: "add" before the answer, after a refusal, and after another program added one ("Źdźbło"). `tests/desktop`: half of `bookmarks.json` on the disk, "new group", the file unchanged and the message shown.

- [ ] **P3: habits — a day of the journal and `.brulion/habits.json` still differ in rare cases**
  - **Scope:** `own_habit_days_of`, `merged_with_notes`, `HabitChecks` and `habits.toggle` in `rust/crates/brulion-app-shell/src/study.rs`, `docs/SYNTAX.md` "Habits". After #1049, whose reviews found them.
  - **Problem:** tried in scratch tests of #1049 unless it says otherwise. (1) A daily note renamed to another day leaves its ticks on the old day as well. (2) After a note goes to the trash and back, a check opened by hand stays done in the view until it is clicked there or another tick is saved. (3) A day taken back while its note is encrypted returns when the note is decrypted for good. (4) Without a habit of that name, `- [x] Bieg #nawyk` no longer counts for a habit `Bieg #sport` in the view, while the extension ignores the tag. (5) Read only: `habits.toggle` decides again on its second try, so a sync that brings the same tick in between makes it take the tick back; `habits.log` names the state and is safe. (6) Deleting a conflict copy in the app drops a tick only that copy had. (7) A repeating check grows a line with each tick after a clear. (8) Every conflict copy of a daily note is read at every look at the view: 300 of them add about 100 ms.
  - **Acceptance criteria:** the point taken gives the same day in the view, in the note and on the command line, and its number here goes; what cannot be told apart stays as `docs/SYNTAX.md` says.
  - **Test plan:** Rust, in `tests/habits_in_the_journal.rs`: one test for each point, failing before; the random runs of two devices of #1049's description again.

- [ ] **P3: gym — lines the view and the plugin still read differently**
  - **Scope:** `rust/crates/brulion-app-shell/src/gym.rs`, `plugins/silownia/src/{parser,views,commands}.rs`, `rust/crates/brulion-app-shell/tests/gym_syntax_parity.rs` (`known_view_vs_plugin_disagreements_are_pinned`), `docs/SYNTAX.md` "Gym". After #1039, whose description lists them.
  - **Problem:** found in review of #1039, tried in tests. (1) The view gives a counted group after `;` no weight (`100 kg 5×5; 3×8`), the plugin does. (2) `60 5×5, 3` and `10 3×12, 12 3×12, 14 3×10` are not read right in the view. (3) `rest:: 90` and `rest:: 3 min 30 s` give other times in the view than in the plugin. (4) `100 kg 1 3×5` and `3×8, MC` are read by one of them only. (5) `format_group` of the plugin drops the weight of a timed or distance set (`MC+10 kg 3×60 s`, `32 kg 40 m`), and "add a set" and the steppers write a line without the guard the tidy command has (`loses_explicit_weight`).
  - **Acceptance criteria:** one reading of each line, the one `docs/SYNTAX.md` gives; no command of the plugin takes a weight out of a line; the pinned disagreements are gone from the test.
  - **Test plan:** the parity table with these lines, `kg` and `lb`; the plugin's commands on a line with a weighted plank; the exact limits (9, 10, 11 repetitions).

- [ ] **P3: gym — "Start plan" loses parts of a set, and some lines are taken for the wrong workout**
  - **Scope:** `find_workout_target`, `start_gym_plan`, `format_set_fragment` and `collect_workouts` in `rust/crates/brulion-app-shell/src/gym.rs`, `GymPlanExerciseDto` in `protocol.rs`, the plan's card in `web/src/views/GymView.tsx`. After #1055.
  - **Problem:** left by #1055, read in the code. (1) "Start plan" takes the last set for all: `MC × 10, 8, 6` becomes `MC 3×6`, `3×5; 30 s` becomes `4×5`, `3×400 m` one distance; 45 min is written `2700 s`. The plugin copies every set (`next_entry`). (2) The plan's card has no field for a time or a distance and shows `3 × 8` for `3×60 s`. (3) An empty workout with a number in its name (`- Dzień 1 #trening`, "Siłownia 60 min") is read as an exercise and gets a second workout beside it. (4) A set can go into a cancelled workout nested in one that goes on. (5) After an unlinked run with `plan::` the next set goes under the run. (6) A workout in a code block counts in the view.
  - **Acceptance criteria:** a started plan has the sets the plan has, in the plan's units, on the card and in the note; a set goes into the workout a reader of the note would name; nothing in a code block counts.
  - **Test plan:** Rust: a plan of each kind started and read back, `kg` and `lb`; a day with each of the lines in (3)–(6) and a set logged; Vitest: the card of a plank and of a run.

- [ ] **P3: habits — `brulion-cli habit` and the extension do less than the view**
  - **Scope:** `scan_notebook`, `checks_on` and `set_check` in `plugins/nawyki/src/notebook.rs`, `docs/SYNTAX.md` "Habits" ("does not do yet"), the built-in `.wasm` built anew. After #1049; not needed once "habits — one implementation" is done.
  - **Problem:** left by #1049, read in the code. The plugin (1) writes a second line into a day made from a template that lists the habit, where the view ticks the template's own; (2) changes only the first check of a day for "skipped", so a second, done one still wins; (3) writes into a code block or a comment that is never closed; (4) writes a name with a task's sign (`Leki ⏫`) in a form it does not read back; (5) does not read days that stand only in `.brulion/habits.json`; (6) takes two habits that differ by tags only for one and reports the other as a duplicate.
  - **Acceptance criteria:** for one notebook the view and `brulion-cli habit set` / `list` write the same bytes and give the same days; the sentence in `docs/SYNTAX.md` goes.
  - **Test plan:** one table of notebooks written and read by both, a row for each point, with CRLF and Polish names.

- [ ] **P3: encrypted notes — small things left after #1040**
  - **Scope:** `web/src/shell/{BlockOutliner,BlockItem}.tsx`, `navigate`, `openInSplitPane` and `pushToSidebarStack` in `web/src/store/appStore.ts`, `rust/crates/brulion-app-shell/src/shell.rs`.
  - **Problem:** (1) Letters typed in the few milliseconds between Enter and an answer that finds the time over are dropped without a word (seen in a test). (2) `spell.suggest` keeps its corrections of single words over a lock, and a Vim command line half typed in an encrypted note stays after it (read in the code). (3) An encrypted note opened in the moment of the lock can be on the screen after it: the answer of `page.read` is shown without a look at the keys (`lockOrder`; read in the code).
  - **Acceptance criteria:** nothing typed is dropped without a word; nothing made of an encrypted note's text is left after the lock.
  - **Test plan:** Vitest: Enter, letters, an answer with `locked: true`; the answer of `page.read` after the lock, in the page, the split pane and the side panel; Rust: the two texts after a lock.

### NixOS / Linux (Tauri v2 / WebKitGTK) UI smoothness

Reported by the owner on 2026-12-29 and reproduced live on NixOS 27.05 (x86_64, Intel i5-13450HX,
Intel i915 `/dev/dri/renderD128` + NVIDIA PRIME offload, KDE Plasma 6.8.4 Wayland, `DP-1`
`2560×1440@360 Hz`, `webkitgtk_4_1` `2.54.3`) against the shipped Nix release binary
(`brulion-tauri-0.58.0`, code verified at `9ebc4ef77`) in isolated `kwin_wayland --virtual`
sessions (`KWIN_RENDER_NODES=/dev/igpu-render`). The shipped Tauri v2 + React 19 UI stays active
until the native Linux GTK4 shell reaches 100% parity (`docs/DECISIONS.md`), and the `web/`
optimizations below also speed up the browser WASM edition.

* **Controlled A/B results already ruled out (do not chase):** `MALLOC_ARENA_MAX=2` vs `16` showed
  no measurable difference on an idle run (`Note500Links`: `224.7 / 1902.4 ms` vs `229.1 / 1922.0 ms`,
  scroll median `30.3 ms` in both); `.shell-sheet` `border-radius: 0` gave identical scroll step
  times (`30.3 ms` vs `30.4 ms`); and `WEBKIT_DISABLE_DMABUF_RENDERER=1` significantly worsened
  scrolling (`30.5 → 105.9 ms` on 500 blocks, `60.6 → 75.7 ms` on 1,500 blocks, `open1500`
  `6.26 → 9.03 s`) even though it lowered `WebKitWebProcess` RSS (`1,963 → 1,117 MB`).

- [ ] **P2: NixOS / WebKitGTK — eliminate per-block sequential `spell.check` IPC storm and `O(links × pages)` store churn in `BlockOutliner` & `TasksView`**
  - **Scope:** `web/src/shell/BlockOutliner.tsx:1206-1237,5598-5750`, `web/src/shell/BlockItem.tsx:764,864-882,2563-2590`, `web/src/shell/InlineMarkdown.tsx:417-468,1715-1748`, `web/src/shell/LinkHoverPreview.tsx:62-99`, `web/src/views/TasksView.tsx:1515-1635`, `web/src/store/appStore.ts:7196-7228`, `rust/crates/brulion-app-shell/src/{methods,protocol,shell,spell_writing}.rs` (`SpellState::check_text:738-778`), `web/src/rpc/protocol.generated.ts`.
  - **Problem:** Measured live in `brulion-tauri-0.58.0` on NixOS Wayland (123-note vault): opening a 500-block note with links takes `1,100 ms` to first text / `2,431 ms` to idle (`Note500Plain`: `104 ms` / `1,345 ms` vs `Note500Links`: `225 ms` / `1,902 ms`), opening 1,500 blocks takes `3,766 ms` to first text / `6,264 ms` to idle, clicking a block in 1,500 blocks takes `907 ms`, typing after `Enter` takes `3,844 ms`, `Ctrl+K` open/type/close takes `5,200 ms`, and warm switches to `Tasks` (~100–200 tasks) take `368–454 ms` to route / `836–877 ms` to idle. Verified causes in code: (1) `BlockOutliner.tsx:1215-1223` sends one sequential `spell.check` Tauri IPC call per block across all `visibleEntries` on open and on every edit (spellcheck defaults on in NixOS because `en_US`/`pl_PL`/`de_DE` Hunspell dictionaries are bundled), while `SpellState::check_text` (`spell_writing.rs:738-778`) constructs a fresh `SpellChecker` and rebuilds `self.personal_words(index)` on every call under `Mutex<AppBackend>`. (2) `BlockItem` (`BlockItem.tsx:764`) and `InlineMarkdown` (`InlineMarkdown.tsx:1715`) are un-memoized, receive fresh inline closures and `?? []` arrays per row (`BlockOutliner.tsx:5598-5750`), and attach ~22 Zustand subscriptions per block — including `WikiLinkWithMenu` (`InlineMarkdown.tsx:417-468`) and `LinkHoverPreview` (`LinkHoverPreview.tsx:62-99`), which each independently subscribe to `s.tree`, flatten `tree.folders`, and linearly scan all vault pages per link (`O(links × pages)`) while mounting a closed `<Menu>` per link. (3) `BlockItem.tsx:2563-2590` lists `draft` in `useLayoutEffect`'s dependencies, tearing down and recreating a `window.resize` listener and `ResizeObserver` and forcing a synchronous `el.style.height = 'auto'; el.scrollHeight` reflow on every keystroke. (4) `runEditorCommand` (`appStore.ts:7196-7228`) dispatches 7 concurrent derived RPCs (`tree.list`, `tasks.list`, `tags.list`, `page.{backlinks,outline,richBlocks}`, `stats.summary`) through the single `Mutex<AppBackend>` on every save, replacing `tree`/`tags`/`activePage` references and triggering a second full re-render across `AppShell`, `PageTree`, `PageView`, and every `BlockItem`/`InlineMarkdown`/`WikiLinkWithMenu`.
  - **Acceptance criteria:** (1) Spellchecking batches visible/changed blocks (single batched RPC or viewport-scoped cache; `SpellState` caches `personal_words` until the vault index changes and avoids re-checking unchanged blocks on single-block edits). (2) `BlockItem` and `InlineMarkdown` are memoized with stable callbacks; wikilink resolution uses one shared `Map` derived from `tree` (O(1) lookup per link, zero per-link `s.tree` subscriptions or mounted closed `<Menu>` trees; context menus open lazily via a shared handler). (3) `BlockItem` auto-resize separates `ResizeObserver`/`resize` registration (`[editing]`) from height fitting. (4) `runEditorCommand` coalesces/debounces derived refreshes and preserves unchanged `tree`/`tags` object references. (5) On NixOS Wayland with the same 500- and 1,500-block benchmark notes, clicking a block, typing after `Enter`, `Ctrl+K`, and warm `Tasks` switches drop below `150–200 ms`, and opening 1,500 blocks settles well under `500 ms`.
  - **Test plan:** Rust (`brulion-app-shell`): unit tests for batched `spell.check` and cached `personal_words` (Polish diacritics `ąćęłńóśźż`, cache invalidation on page/tag rename); Vitest: render-count regression tests proving a single-block edit in a 500-block `BlockOutliner` does not re-render sibling `BlockItem`s and `WikiLinkWithMenu` resolves links in O(1) without mounting N closed `<Menu>` subtrees; `tests/desktop`: live timing check on a 500-block note with links confirming fast open, click, and `Enter` + typing.

- [ ] **P2: NixOS / WebKitGTK — virtualize long `BlockOutliner` / `TasksView` / `AllPagesView` lists and cut WebKitGTK scroll, DOM, and tile-memory overhead**
  - **Scope:** `web/src/shell/BlockOutliner.tsx:5598`, `web/src/views/{TasksView,AllPagesView,PageView,JournalView}.tsx`, `web/src/shell/AppShell.tsx:1135-1195`, `web/src/shell/coveredScrollbars.ts:78-107`, `web/src/styles/{app,editor-outliner,agents-unified}.css`, `web/src/styles/views/GlobalReplaceModal.css`.
  - **Problem:** Measured live in `brulion-tauri-0.58.0` on NixOS Wayland (Intel i915, DMA-BUF enabled): (1) `BlockOutliner` (`BlockOutliner.tsx:5598`), `TasksView` (`TasksView.tsx:1515`, which also renders hidden mobile swipe action buttons and SVG icons per row on desktop), and `AllPagesView` (`AllPagesView.tsx:416`) mount every item into the DOM at once with no windowing/virtualization and no CSS `contain`/`content-visibility`. With a 1,500-block note open, `WebKitWebProcess` climbs to **`1,963 MB` RSS (`1,849 MB` PSS)** (~850 MB more than with DMA-BUF off, indicating massive tile backing-store allocation for the full unvirtualized scroll height), burns `29.8 s` CPU in one short session, and scrolling degrades to **`30.3 ms`/step (~33 FPS)** on 40–500 blocks and **`60.6 ms`/step (~16.5 FPS)** on 1,500 blocks. (2) `coveredScrollbars.ts:78-107` (active only on Linux WebKitGTK via `main.tsx:34`) observes `document.body` (`childList: true, subtree: true`) and runs `node.querySelectorAll(OVERLAYS)` with a 16-branch `:is(...):not(...)` selector on every inserted DOM subtree during note loads and view switches. (3) Root and per-block `:has()` rules (`:root:not([data-mobile-shell='true']):has(.replace-modal)` in `GlobalReplaceModal.css:205`, `.app-shell:has(.agents-unified)` in `agents-unified.css:37-38`, `.block-row:has(.b-footnote-def)` and `.block-row:has(.irb)` in `editor-outliner.css:2016,2257`) add WebKitGTK style invalidation work across large DOM trees; Source mode (`PageView.tsx:5011-5055`) synchronizes `<pre className="source-highlight">` via JS `onScroll` (lagging behind WebKitGTK's `AsyncOverflowScrolling`); and `AppShell.tsx:1135-1195` unmounts heavy views on every destination switch.
  - **Acceptance criteria:** (1) Long notes (>200 blocks), `TasksView`, and `AllPagesView` virtualize off-screen rows (or combine windowing with `engineFloor.ts`-compliant containment) while preserving `Ctrl+F`, `scrollIntoView`, keyboard navigation, drag-and-drop, and `tests/desktop/` selectors; desktop `TasksView` skips hidden mobile swipe DOM per row. (2) `coveredScrollbars.ts` tracks open overlays without scanning every inserted note/view DOM subtree with a 16-branch `querySelectorAll`. (3) Root `:has()` selectors on `:root`/`.app-shell` and per-block `.block-row:has(...)` selectors are replaced with explicit classes or data attributes already known to React. (4) Scrolling a 1,500-block note on NixOS Wayland stays at single-frame latency (no `60 ms` / ~16 FPS steps) and keeps `WebKitWebProcess` RSS bounded below `600 MB`.
  - **Test plan:** Vitest: `coveredScrollbars.test.ts` (verify overlay scrollbars still hide without scanning full note subtrees), `engineFloor.test.ts`, and `BlockOutliner` / `TasksView` virtualization tests (scroll, arrow navigation, `Ctrl+F` jump, Polish text `ąćęłńóśźż`); `tests/desktop`: scroll, find, and edit on a 1,500-block note asserting bounded mounted DOM nodes and `WebKitWebProcess` RSS on Linux.

- [ ] **P2: NixOS / Wayland (Tauri v2) — lift WebKitGTK 60 FPS cap on high-refresh displays and reduce full-window Wayland damage & frame-pacing jitter**
  - **Scope:** `src-tauri/Cargo.toml:152` (`webkit2gtk` feature gate), `src-tauri/src/webview_memory.rs` (or a dedicated Linux WebView presentation helper), `src-tauri/vendor/wry/src/webkitgtk/`, `nix/packages/{tauri,ci-app-wrap}.nix`, `docs/{TAURI,PERFORMANCE,MANUAL_CHECKS}.md`.
  - **Problem:** Verified live on NixOS 27.05 (`brulion-tauri-0.58.0`, `webkitgtk_4_1` `2.54.3`, KDE Plasma 6.8.4 Wayland, `DP-1` `2560×1440@360 Hz`, Intel i915 `/dev/dri/renderD128` + NVIDIA PRIME offload): (1) Querying `webkit_settings_get_all_features()` directly against the shipped `libwebkit2gtk-4.1.so.0` confirms **`PreferPageRenderingUpdatesNear60FPS` defaults to `true`** (alongside `AcceleratedCompositingForFixedPosition = false` and `LayerBasedSVGEngine = false`). Because `src-tauri/Cargo.toml:152` pins `webkit2gtk` to `v2_20`, Brulion never disables `PreferPageRenderingUpdatesNear60FPS` (`webkit_settings_set_feature_enabled`, WebKitGTK 2.42+), capping CSS transitions, animations, and `requestAnimationFrame` near 60 FPS even on 120–360 Hz Wayland monitors while native KDE apps run at full refresh rate. (2) Tracing `WAYLAND_DEBUG=client` across 529 `wl_surface` commits under isolated `kwin_wayland --virtual` (`KWIN_RENDER_NODES=/dev/igpu-render`) shows **526 / 528 (99.6%) commits damage the entire window `wl_surface.damage(0, 0, 2147483647, 2147483647)`** plus emit redundant `xdg_toplevel.set_min_size`/`set_max_size`/`set_window_geometry` on every frame, and **22.4% (114 / 508) of active frame intervals exceed `20 ms`** (`p50 = 16.85 ms`, `p90 = 34.99 ms`, `p95 = 94.04 ms`, `p99 = 187.18 ms`, `max = 243.85 ms`; 55 frames > `33.4 ms`, 39 frames > `50 ms`).
  - **Acceptance criteria:** (1) On Linux WebKitGTK ≥ 2.42 (via a runtime-safe feature toggle compatible with the CI Ubuntu/NixOS WebKitGTK floor), disable `PreferPageRenderingUpdatesNear60FPS` so high-refresh-rate Wayland displays run above 60 FPS while respecting `prefers-reduced-motion` and keeping idle CPU/wakeups near zero. (2) Benchmark and apply safe WebKitGTK compositing settings (`ForceCompositingMode`, `AcceleratedCompositingForFixedPosition`, `LayerBasedSVGEngine` for `GraphView`) and suppress avoidable per-frame `xdg_toplevel` geometry churn if caused by `wry`/Tauri. (3) Record before/after Wayland frame-interval percentiles (`p50`/`p90`/`p95`/`p99`) in `docs/PERFORMANCE.md` and document any remaining upstream GTK3/WebKitGTK damage-tracking limits honestly (noting that the native Linux GTK4 shell supersedes WebKitGTK long-term per `docs/DECISIONS.md`).
  - **Test plan:** Rust (`src-tauri`): unit tests for the Linux WebKitGTK feature configuration helper and graceful fallback on older WebKitGTK; Linux `tauri.yml` and `desktop-e2e.yml` green; NixOS Wayland trace (`kwin_wayland --virtual` + `WAYLAND_DEBUG=client`) verifying improved frame-interval percentiles, plus a `docs/MANUAL_CHECKS.md` note for physical 360 Hz monitor confirmation.

### Extensions as modules

The owner asked on 2026-12-22 whether Brulion could be as modular as Pi Roam
(<https://github.com/earendil-works/pi/tree/main/apps/roam>: 44 built-in plugins over a base, any
named component replaced, plugins switched on and off without a restart), and had the answer
written here. In short: Brulion has the engine for it (Luau and WASM in a sandbox, approval,
permissions, views, themes); what `docs/EXTENSIONS.md` promises is only partly connected since the
move from Qt, and the built-in modules exist twice.

* **How it was found.** Seen in the running app on 2026-12-22, Linux, the CI build of #1029
  (`c0a3dc260`, run 51121076128), with an approved extension page (the timer and the notification:
  with code loaded by `app load`), the permissions `write` and `app`, Restricted Mode off; "read in
  the code" where an item says so. So #1029 does not mend these: begin after it is merged, it works
  in the same files. Line numbers are those of `17fe1d7eb`.
* **Order.** Stage 1, the P2 items: what the reference promises works. The first one is the guard the
  others add to; reactions, `brulion.app` and timers all change `extensions_vm.rs`, so they land one
  after another. Stage 2, the P3 items: one implementation of each built-in module, one module at
  a time, habits first.
* **What is there to use.** `rust/crates/brulion-app-extensions` holds the reactions (bursts,
  origins, no echo), timers, the macro cache, template variables and panels, ported from Qt with
  their tests, and no app depends on it. Take from it what an item needs, with its tests; what
  nothing uses after stage 1 is deleted.
* **What does not change.** The sandbox, the approval per device, the permissions and Restricted
  Mode (`docs/THREAT_MODEL.md`): notes come from a sync, so the way of Pi Roam, whose server code
  is trusted, is not one for Brulion.
* **Stage 3, no item:** everything a plugin as in Pi Roam, the editor and the journal among them,
  every component replaceable. It means taking apart `web/src/store/appStore.ts` (10,413 lines) and
  `AppShell.tsx` and keeping an API for each part of the screen: a great cost for little gain in a
  notes app. Begun only when the owner asks for it.

- [ ] **P2: `brulion.app` — `set`, `navigate`, `run` and `back` do nothing and report no error, and the state is made up**
  - **Scope:** `on_app` in `src-tauri/src/extensions_vm.rs` and in `rust/crates/brulion-app-shell/src/ext_overlay.rs`; what serves the same for the remote control in `src-tauri/src/ipc_server.rs`; the answer of a call in `web/src/store/appStore.ts`.
  - **Problem:** (1) An operation the host does not serve answers "nothing" as if it had worked (`extensions_vm.rs:2300`, `ext_overlay.rs:637`): `set("weekStartsOn", "sunday")` left `monday`, and after `navigate("calendar")`, `run("go.tasks")` and `back()` the same page stayed; the list `app_calls` it is put on is read by nobody. (2) `state()` is constant (`extensions_vm.rs:2240`): `view = "extensions"`, `width = 0`, `dark = false` with a page open in the dark theme; `commands()` is empty. (3) Read in the code: `settings()` and `get()` know the notebook's settings only, so `get("theme")` is an unknown setting.
  - **Acceptance criteria:** each operation does what the table in `docs/EXTENSIONS.md` "The app" says once the call has returned, with the permission `app` where it changes something; one that a platform cannot serve is an error that names it, never silence; state, commands and settings are those of the window; keys, sync accounts, the app lock and the remote control stay out of reach.
  - **Test plan:** Rust: every operation the engine knows is served or is an error; `tests/desktop`: a command that changes the theme, opens the calendar, runs a palette command and goes back, proved by `app state` and `app settings`.

- [ ] **P2: extensions — a timer shows no countdown and never ends, `brulion.notify` answers `true` and shows nothing**
  - **Scope:** `src-tauri/src/{extensions_vm,reminders}.rs`, `rust/crates/brulion-app-notify`, `web/src/shell/ShellTimerBanner.tsx`, the Android alarms of `src-tauri/plugins/brulion-android`.
  - **Problem:** (1) The timer lives as long as the answer of the call that started it (`extensions_vm.rs:2183`) and is drawn only in the preview on the Extensions page (`ExtensionsView.tsx`). Started from a command, a timer of 3 s had no banner, no end and no `"timer"` event. (2) `on_notify` (`extensions_vm.rs:2215`) keeps the text for the call's toast, which takes the first one and only when the command returned no message (`extract_action_feedback`, `:4413`): with a message nothing was shown, and the script was told `true`. The page to open, the limit of 10 an hour and the switch "turned off" of `docs/EXTENSIONS.md` "Notifications" are not looked at (read in the code).
  - **Acceptance criteria:** a timer counts in the banner in every view, can be stopped there, survives a restart, ends once with its notification, toast and event, and on Android also with the app closed; `brulion.notify` shows a notification of the system or a message in front, opens its page, and answers `false` with the reason when nothing is shown.
  - **Test plan:** Rust with a fake clock: end, stop, replacement, restart, an end while the app was closed; the limit and each reason; `tests/desktop`: banner, end and the line its reaction writes; `tests/android`: the end with the app closed.

- [ ] **P2: extensions' items of the UI — six of the eleven places show nothing, a command does not learn what it was used on, and shortcuts are ignored**
  - **Scope:** `web/src/shell/{ShellContributionItems,TabStrip,MobileChrome,BlockMenu,EditorAutocomplete,AndroidShareSheet}.tsx` and the folder tree's menu, `ExtensionActivateContributionParams` and `ExtensionCommandRef` in `rust/crates/brulion-app-shell/src/protocol.rs`, `extensions_activate_contribution_impl` in `shell.rs`. After #1045.
  - **Problem:** (1) `toolbar`, `slash`, `tabMenu` and `folderMenu` accept an item and never show it; `bottomNav` and `share` have no code that draws them either (read in the code). Drawn: `statusbar`, `sidebar`, `pageMenu`, `blockMenu` and, read in the code, `keyboardToolbar`. (2) A command chosen in a block's menu gets `ctx.block = nil`: the line is sent and dropped (`shell.rs:8043`), and there is no field for a selection, a tab, a folder's path or what is shared. (3) `slotIcon` (`ShellContributionItems.tsx:38`) knows four icons and draws a puzzle piece for any other. (4) `brulion.command(…, { key = "Ctrl+Alt+W" })` is ignored; `ExtensionCommandRef` does not carry the key.
  - **Acceptance criteria:** all eleven places of the table in `docs/EXTENSIONS.md` "Items of the UI" show their items within its limits, with the icon asked for, and nothing where no extension adds one; the command gets the context the table names; a suggested shortcut works, is listed in Settings → Keyboard shortcuts and never takes one that is in use; `DESIGN.md` and 44 px targets hold.
  - **Test plan:** Vitest for each place and its context; `tests/desktop`: an item in each place, run, the note read from the disk; phone width for the bottom bar and the keyboard's bar; before and after pictures at both widths.

- [ ] **P2: extensions inside a note — a macro shows its name instead of its value, a view block never finishes, panels and template variables do nothing**
  - **Scope:** `web/src/shell/{InlineMarkdown,InlineRichBlock,Inspector}.tsx`, `expandMacro` in `web/src/store/appStore.ts`, `rust/crates/brulion-app-shell/src/{rich_blocks,obsidian_features,lifecycle}.rs`, `src-tauri/src/extensions_vm.rs`, `rust/crates/brulion-app-extensions/src/macros.rs`.
  - **Problem:** (1) `{{ext:silownia/rekord Przysiad}}` reads "Siłownia: rekord": the chip draws the two names (`InlineMarkdown.tsx:263`) and nothing calls `expandMacro`. (2) A ```` ```view ```` block with `extension/view` is taken for an Obsidian base (`InlineRichBlock.tsx:243`), while `rich_blocks.rs:497` reads only `base`: it says "Widok bazy — Renderowanie…" for good. (3) A view with `panel` is shown nowhere, the day's checks of the habits (`plugins/nawyki`, view `dzien`) neither. (4) `{{extension/variable}}` in a template is written into the new page as it is: `expand_template_text` (`obsidian_features.rs:2087`) asks no extension.
  - **Acceptance criteria:** a macro shows its value, computed again when what it read changes, and its error or missing approval as `docs/EXTENSIONS.md` says; a view block is the view itself, its controls work; a panel is in the inspector (the drawer on a phone) and left out when empty; a variable is filled where a template is inserted, a page is made from one and a day starts from one; reading mode and the exports show the same. The limits of "Sandbox and limits" hold: 200 macros in a note do not hold up its first frame.
  - **Test plan:** Rust: values, a time limit, an unknown name, Polish arguments, a template with `ąćęłńóśźż`; Vitest for each state of the chip and the block; `tests/desktop`: one note with a macro and a view block, a tick in the block read from the file, a page made from a template.

- [ ] **P2: extensions — input rules and tag styles are collected and never used, the journal cannot be replaced, a replaced view loses its parameters**
  - **Scope:** `evaluate_input_rule` in `rust/crates/brulion-app-shell/src/spell_writing.rs`, `ext_overlay.rs`, `ExtensionViewReplacementDto` in `protocol.rs`, `overlay` in `src-tauri/src/extensions_vm.rs`, `web/src/shell/{BlockItem,destinations}.ts*`, `web/src/views/ExtensionHostView.tsx`, the exports in `rust/crates/brulion-app-io`.
  - **Problem:** (1) `inputRule({ match = "zolw", replace = "żółw", word = true })` changes nothing: `evaluate_input_rule` takes `default_input_rules()` (`spell_writing.rs:975`) alone, nine rules the reference says do not exist ("Brulion has none of its own"). (2) `tagStyle({ tag = "pilne", tint = "danger" })` tints nothing; the overlay's `tag_styles` is read nowhere. (3) `replaceView("journals", …)` is accepted and the journal stays: the app calls it `journal` (`destinations.ts:514`). (4) `replaceView("graph", "board", { x = 2 })` draws the view with `x = nil`: the parameters are left out of the DTO.
  - **Acceptance criteria:** an extension's rules work in blocks and in source mode, the longest first, with one undo, and not in code, formulas, links or a paste; the built-in rules are in the reference; a styled block is tinted while edited, in reading mode and in the exports, readable in both themes; each view the reference names can be replaced, gets its parameters and those of its route, and keeps "Built-in view"; Settings and Extensions never can be.
  - **Test plan:** Rust: rules of two extensions beside the built-in ones, a whole word with diacritics, protected places; a replacement of every name of `replaceable_views`; Vitest: the tint and the replaced journal; `tests/desktop`: type, read the file, replace the journal, go back; pictures in both themes.

- [ ] **P3: habits — one implementation: the app's screen runs the plugin, as the command line does**
  - **Scope:** the habits part of `rust/crates/brulion-app-shell/src/study.rs` and the six `habits.*` methods, `plugins/nawyki`, `web/src/views/{HabitsView,HabitFormModal}.tsx`. After #1027, #1049 and #1057.
  - **Problem:** habits are written twice: `plugins/nawyki` (4,027 lines) answers `brulion-cli habit …`, `study.rs` the app's screen. They disagree on one notebook: which schedules are read (#1027), and which checks are read and written (the P3 item on `brulion-cli habit` above). Each fix is made in one of them, and a page with `overrides: nawyki`, or a version an agent loads, changes nothing on the app's screen (read in the code).
  - **Acceptance criteria:** `habits.*` is answered by the plugin's commands (`brulion-cli`'s `commands/habits.rs` shows how), those it lacks (change, delete) are added to it, and the second parser and statistics are deleted from `study.rs`; the screen looks as before; an overriding page changes it; with the module off nothing of it runs or shows; the history in an existing `habits.json` still counts and is not lost; the browser and Android answer the same. Measured with `scripts/bench-notebook.py --notes 10000`: opening the view is no slower than before, or the pull request gives both numbers and asks. The screen drawn by the plugin's own views is another look, so the owner's choice, with pictures first.
  - **Test plan:** before the change, a table of notebooks (each row of `docs/SYNTAX.md` "Habits", in Polish and English) answered by both and compared, each difference decided by `docs/SYNTAX.md`; afterwards the same table for the RPC and the command line; `tests/desktop`: a tick in the view, `brulion-cli habit list` on the same folder, an overriding page.

- [ ] **P3: flashcards — one implementation: the app's screen runs the plugin**
  - **Scope:** the flashcards part of `rust/crates/brulion-app-shell/src/study.rs` and the seven `flashcards.*` methods, `plugins/fiszki` (11,386 lines), `web/src/views/{FlashcardsView,FlashcardsSettingsModal,FlashcardsOcclusion}.tsx`. After habits, in the same way, and after #1028.
  - **Problem:** as with habits: `brulion-cli card …` runs `plugins/fiszki`, the screen runs `study.rs`, each with its own parser of cards, FSRS state and store of Obsidian's Spaced Repetition.
  - **Acceptance criteria:** as with habits; the state written after a grade is byte for byte what the plugin writes, for FSRS and SM-2; the queue, its limits and undo stay; picture occlusion and the fitting of FSRS (`brulion-fsrsfit`) keep working.
  - **Test plan:** the formats and vectors of `rust/crates/brulion-extensions/tests/flashcards.rs` against both, the notes compared; a deck of 5,000 cards for the time of opening and of a grade; `tests/desktop`: a review with each grade and an undo, the note read from the disk.

- [ ] **P3: gym — one implementation: the app's screen runs the plugin**
  - **Scope:** `rust/crates/brulion-app-shell/src/{gym,gym_media}.rs` and the six `gym.*` methods, `plugins/silownia` (7,795 lines), `web/src/views/{GymView,GymExerciseMedia}.tsx`. Last of the three, after #1028, #1039 and #1055.
  - **Problem:** as with habits: `brulion-cli gym …` runs `plugins/silownia`, the screen runs `gym.rs`, with two readers of the same sets, plans and units.
  - **Acceptance criteria:** as with habits; `kg` and `lb`, a decimal comma and the Polish keys read alike everywhere; the pictures of the exercises and their cache stay; nothing already written in a note changes.
  - **Test plan:** one table of workouts, plans and weigh-ins for both, compared before the change; `tests/desktop`: a set, a plan started, the rest timer, the note read from the disk.

### Maintainer consolidation

Codebase audit from a maintainer perspective on 2026-12-23 at `89f82a7` (~1.91M active lines of
code and tests across five Cargo workspaces and `web/`). Core quality discipline, safety invariants,
and live QA verification are strong, while post-Qt migration debt — 18 unreachable `brulion-app-*`
crates (~193.6k lines), a second hand-wired Tauri IPC surface alongside `brulion-app-shell`, giant
single-file monoliths, Qt-shim dependencies across 70+ active crates, stale security/architecture
docs, and grandfathered UI ratchet items — now creates measurable CI, rebase, and regression drag.

* **Order & gating.**
  * Keep the current **feature freeze** until **Post-UI Independent Live QA** converges: no
    consolidation refactor jumps ahead of P0/P1 live QA defects.
  * **Wave 1 (low-conflict cleanup & docs):** reconcile `docs/THREAT_MODEL.md` Section 4 and
    `docs/ARCHITECTURE.md`. (Done: the `brulion-qt*` ratchet in #1043; the unreachable crates but
    `brulion-app-extensions` in #1048 and #1052.)
  * **Wave 2 (UI stability ratchets):** burn down the 36 hand-written `role="dialog"` sites outside
    `Modal` and the 104 raw `z-index` literals that directly feed focus and overlay-stacking bugs.
  * **Wave 3 (monolith splits & IPC boundary, after active QA and Stage 1 extension patches land):**
    split `appStore.ts`, split `nativeBridge.ts` + `mock.ts` with typed Tauri command generation,
    and split the seven largest Rust monoliths in `brulion-app-shell` and `src-tauri` one module at
    a time.
  * **Wave 4 (after Stage 2 of "Extensions as modules"):** retire the legacy embedded `.luau`
    built-ins and stale `silownia.luau` UI copy once all four built-ins run via
    `brulion-wasm-plugins`.
* **What does not change.**
  * `rust/crates/atrament-*` stays isolated in its separate `rust/atrament/` workspace as a
    historical record (`docs/DECISIONS.md`, 2026-12-07).
  * `rust/crates/brulion-app-extensions` stays untouched until Stage 1 of **Extensions as modules**
    finishes porting its reactions, timers, macro cache, template variables, and panels, and is
    deleted only afterward as noted above.
  * No "everything a plugin" rewrite (`Extensions as modules`, Stage 3), no weakening of
    `#![forbid(unsafe_code)]`, `cargo-deny`, or the existing UI/IPC ratchets.

- [ ] **P2: docs & security — reconcile `docs/THREAT_MODEL.md` Section 4 and replace the stale C++/Qt body of `docs/ARCHITECTURE.md`**
  - **Scope:** `docs/THREAT_MODEL.md` (lines 149–158), `docs/ARCHITECTURE.md` (lines 79–1103), cross-references to `ARCHITECTURE.md` across `rust/`, `src-tauri/`, and `docs/`.
  - **Problem:** (1) Four of the five items listed as open in `docs/THREAT_MODEL.md` Section 4 (claiming to be tracked in `TODO.md`) are already implemented in code and absent from `TODO.md`: Android `allow-copy-image-clipboard` / `allow-share-file` removal (`src-tauri/plugins/brulion-android/permissions/default.toml:47`), `rustls` TLS in `mcp serve` / `acp serve` (`rust/crates/brulion-cli/src/commands/serve_tls.rs`), real `brulion-cli mcp serve` supervision (`src-tauri/src/services.rs`), and static recursion audit + Unicode BiDi warnings (`scripts/recursion-audit.py`, `web/src/views/invisibleChars.ts`). Only Windows named-pipe per-SID DACL / peer-SID verification remains open. (2) Lines 79–1103 of `docs/ARCHITECTURE.md` still describe removed C++/Qt files (`src/core/…`, `QSaveFile`, `QFileSystemWatcher`, CMake targets) while 12 files in `docs/`, `rust/`, and `src-tauri/` cite section titles in it. (3) `docs/CODE.md` still says that the projects, threads, devices and commands of Code mode live in `brulion-app-projects`, `brulion-app-chats`, `brulion-app-ai-devices` and `brulion-app-navigation`, which #1048 took out. (4) `docs/EXTENSIONS.md` gives a reaction 2 s, the app 5 s; its passage on approval and `docs/guide/*/Extensions.md` do not say what the app does.
  - **Acceptance criteria:** `docs/THREAT_MODEL.md` Section 4 lists only genuinely open items, with the four completed items reflected accurately in Sections 1–2; `docs/ARCHITECTURE.md` documents today's Rust/Tauri/WASM implementation for every section heading cited elsewhere (`Logging`, `Vault threading`, `Data safety`, `Security`, `Build, test, packaging`, `Process memory`, `Sync guards`, `The model on the device`), with no stale `src/core/*.cpp` or CMake claims.
  - **Test plan:** verify with `rg` / a quick Python check that every `docs/ARCHITECTURE.md` section cited in `rust/`, `src-tauri/`, and `docs/` matches a heading in the updated file, and that every file path and symbol named in `docs/THREAT_MODEL.md` exists in the tree.

- [ ] **P2: UI stability — burn down the 36 hand-written `role="dialog"` sites and 104 raw `z-index` literals**
  - **Scope:** `web/src/components/usageRatchet.baseline.json` (36 `dialogs` across 30 files, led by `CodeModals.tsx`, `SlashMenu.tsx`, `InkControls.tsx`, `MobileChrome.tsx`), `web/src/styles/scaleRatchet.baseline.json` (104 `zIndex` values across 23 stylesheets, led by `app.css`, `rich-blocks-views.css`, `ai-speech-media.css`, `views-polish.css`, `editor-outliner.css`, `AgentsView.css`, `views-parity-m10a.css`), and shared `Modal` / `Popover` / `Menu` primitives.
  - **Problem:** Live QA rounds keep uncovering broken `Esc`/Android Back handling, lost focus return, and scrollbars or popovers stacking over overlays — directly traced to the 36 non-`Modal` dialogs and 104 hard-coded `z-index` values grandfathered into the ratchets.
  - **Acceptance criteria:** every real dialog uses `Modal` (and popovers/drawers use `Popover` or `useOverlay` + `useAndroidBackHandler` + `useFocusReturn`), driving `usageRatchet.baseline.json` `dialogs` to `0` (or only documented non-modal drawer exceptions); every stylesheet uses `--brulion-z-*` stacking tokens so `scaleRatchet.baseline.json` reaches `zIndex: 0`; no visual or stacking regressions in Nocny 2 or Papier 2 at desktop and phone widths.
  - **Test plan:** `npm --prefix web run check` (`usageRatchet.test.ts`, `scaleRatchet.test.ts`, `tokenHygiene.test.ts`, `ResponsiveAndA11y.test.tsx`), `tests/scripts/tst_design_tokens.py`, `scripts/desktop-test.sh` (`layoutHealth`), and before/after desktop + 412×915 screenshots for migrated dialogs.

- [ ] **P3: frontend — split `web/src/store/appStore.ts` (10,689 lines) into domain Zustand slices**
  - **Scope:** `web/src/store/appStore.ts` → domain slice modules under `web/src/store/` (e.g. `vaultSlice`, `editorSlice`, `planningSlice`, `agentsSlice`, `extensionsSlice`, `syncSettingsSlice`, `uiSlice`), keeping `web/src/store/appStore.ts` as a thin composition and re-export entry point. Start after active QA round 2/3 store fixes settle.
  - **Problem:** All frontend state and 237 `async` actions live in a single 10,689-line file (#1 in code churn), creating frequent merge conflicts between unrelated tasks and making cross-notebook race guards (`latestWins`, draft flush) harder to review.
  - **Acceptance criteria:** `appStore.ts` is reduced to slice composition (<500 lines) with each slice owning its state, actions, and notebook-switch cleanup; zero behavior changes and zero caller import churn (`useAppStore` and exported types stay intact).
  - **Test plan:** `npm --prefix web run check` (including all 25 store test files), `npm --prefix web run build`, `scripts/desktop-test.sh`, and `scripts/web-test.sh`.

- [ ] **P3: IPC & bridges — split `nativeBridge.ts` (12,225 lines) and `mock.ts` (11,560 lines) and type-generate the Tauri command contract**
  - **Scope:** `web/src/rpc/nativeBridge.ts`, `web/src/rpc/transports/mock.ts`, `src-tauri/src/lib.rs` (266 `#[tauri::command]` endpoints), `rust/crates/brulion-rpc-tsgen` (or sibling Tauri TS generator), `tests/scripts/tst_ipc_parity.py`, `docs/TAURI.md`.
  - **Problem:** Alongside the 229 schema-generated JSON-RPC methods in `brulion-app-shell`, `src-tauri/` exposes 266 `#[tauri::command]` endpoints wired through a hand-maintained 12,225-line `nativeBridge.ts` and an 11,560-line `mock.ts`, checked by regex (`tst_ipc_parity.py`) instead of compiler-generated types, while host-independent logic drifts between desktop and `src-wasm`.
  - **Acceptance criteria:** `nativeBridge.ts` and `mock.ts` are split into domain modules behind barrel re-exports; Tauri command argument and return types are generated from Rust (with host-independent commands folded into `brulion-app-shell` where appropriate) and guarded by a freshness check in CI matching `protocol.generated.ts`; `docs/TAURI.md` states the boundary between `brulion-app-shell` RPC and host-only Tauri commands.
  - **Test plan:** `tests/scripts/tst_ipc_parity.py`, `npm --prefix web run check` (`nativeBridge.test.ts`, `protocolParity.test.ts`), `src-tauri/` and `src-wasm/` builds/tests, `scripts/desktop-test.sh`, and `scripts/web-test.sh`.

- [ ] **P3: Rust monoliths — split the seven largest `brulion-app-shell` and `src-tauri` files into focused submodules**
  - **Scope:** `rust/crates/brulion-app-shell/src/{shell.rs (10,792 LOC), protocol.rs (8,448 LOC)}` and `src-tauri/src/{remote_threads.rs (14,973 LOC), ipc_server.rs (10,921 LOC), acp_agents.rs (10,414 LOC), integrations.rs (8,968 LOC), extensions_vm.rs (7,904 LOC)}`. Land incrementally (one monolith per PR) after active QA and Stage 1 extension patches land.
  - **Problem:** Seven Rust source files between 7.9k and 15.0k lines mix RPC/command dispatch, DTOs, state machines, I/O, and tests in single files, slowing incremental rebuilds, reviews, and parallel work.
  - **Acceptance criteria:** each target file becomes a module directory (`<name>/mod.rs` + cohesive submodules under ~1,500 lines each) with zero behavior change, `#![forbid(unsafe_code)]` preserved on every submodule, and tests colocated with their submodule.
  - **Test plan:** `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked --workspace` (`rust/` and `src-tauri/`), `python3 scripts/rust-bridge-check.py .`, and `scripts/desktop-test.sh`.

- [ ] **P3: built-in extensions — retire legacy embedded `.luau` built-ins and stale `silownia.luau` UI copy after Stage 2**
  - **Scope:** `rust/crates/brulion-extensions/{builtin/*.luau,src/builtin.rs}`, callers in `src-tauri/src/extensions_vm.rs`, `rust/crates/brulion-app-shell/src/{views,extensions_m9b,settings_parity_m7,ext_overlay}.rs`, `rust/crates/brulion-cli-serve/src/acp/agent.rs`, and `web/src/i18n/{en,pl,de}.ts` (`gymQuickSubtitle`, `gymQuickSubtitleLive`, `gymQuickMissing`, `gymQuickPaletteDesc`). Start only **after** Stage 2 of **Extensions as modules** (habits, flashcards, gym — plus `asystent`) runs exclusively on `brulion-wasm-plugins`.
  - **Problem:** Even once built-in screens run the compiled WASM plugins, `brulion-extensions/src/builtin.rs` still embeds compressed `.luau` copies of all four built-ins in the binary and UI copy in `en`, `pl`, and `de` (`web/src/i18n/en.ts:2280-2291`) still points users to `silownia.luau` (while the `*Web` variants already say "built-in Gym plugin").
  - **Acceptance criteria:** built-in extension metadata and execution come solely from `brulion-wasm-plugins` while keeping user-authored Luau notebook extensions and `.brulion/extensions/` override support working; duplicate `builtin/{nawyki,fiszki,silownia,asystent}.luau` sources are removed (preserving exercise catalog JSON in one canonical place); `en.ts`, `pl.ts`, and `de.ts` drop stale `silownia.luau` wording per `docs/UI-COPY.md`.
  - **Test plan:** `cargo test --workspace` (`rust/`, `src-tauri/`, `src-wasm/`, `plugins/`), `npm --prefix web run check` (`i18n.test.ts`), and `tests/desktop/{extension-settings,notebook-extensions,flashcards-gym-settings}.test.mjs`.

### Obsidian Help parity checklist

Requested by the owner on 2026-12-25: copy the complete `https://obsidian.md/help/` documentation
(upstream source: `https://github.com/obsidianmd/obsidian-help`, canonical `en/` vault — 186
Markdown pages across 17 topic folders plus `Home.md` and `Help and support.md` as of `3b46c809`)
to build an exhaustive, page-by-page checklist of what still needs to be implemented in Brulion.

* **Licensing boundary.** `obsidianmd/obsidian-help` has no open-source license (all rights
  reserved), whereas Brulion is MIT-licensed (`docs/DECISIONS.md`, 2026-12-16). Keep the copied
  upstream documentation strictly in a gitignored local mirror (`.cache/obsidian-help/`, already
  ignored by `/.cache/` in `.gitignore`) fetched by a reproducible script pinned to an upstream
  commit SHA, and commit **only** Brulion's own original clean-room parity checklist, page index,
  and verification checks — never verbatim upstream prose.
* **Gating.** Mirroring and compiling the checklist touches only docs, scripts, and script tests;
  any new feature implementation items discovered from the audit wait until **Post-UI Independent
  Live QA** converges and respect `docs/DECISIONS.md`.

- [ ] **P3: Obsidian parity — copy `https://obsidian.md/help/` locally and build a complete page-by-page feature checklist**
  - **Scope:** `docs/OBSIDIAN-PARITY.md`, new `docs/OBSIDIAN-CHECKLIST.md` (and/or machine-readable page index), a reproducible fetch/mirror script under `scripts/` (syncing `obsidianmd/obsidian-help`'s `en/` into gitignored `.cache/obsidian-help/`), and a script test under `tests/scripts/` wired into `.github/workflows/script-tests.yml`.
  - **Problem:** `docs/OBSIDIAN-PARITY.md` is a 37-line summary from PR #201 (still citing 133 JSON-RPC methods instead of 229) and does not systematically track every feature, setting, shortcut, syntax rule, core plugin, Bases layout/formula/function, Canvas behavior, importer, Web Clipper capability, mobile flow, CLI/URI hook, or sync/publish workflow documented at `https://obsidian.md/help/` (`obsidianmd/obsidian-help`, 186 `en/*.md` pages across 17 topic folders + 2 root pages). Without a full copy and page-by-page audit against the real codebase, parity gaps remain easy to miss.
  - **Acceptance criteria:** (1) A reproducible script fetches/updates a complete local copy of `https://obsidian.md/help/` (`obsidianmd/obsidian-help` `en/`, recording the pinned upstream commit SHA and page inventory) into gitignored `.cache/obsidian-help/` without committing copyrighted upstream prose to git. (2) Every single one of the 186 `en/` pages across all 17 topic folders (`Bases`, `Editing and formatting`, `Extending Obsidian`, `Files and folders`, `Getting started`, `Import notes`, `Linking notes and files`, `Mobile`, `Obsidian`, `Obsidian Publish`, `Obsidian Sync`, `Obsidian Web Clipper`, `Plugins`, `User interface`, plus `Contributing to Obsidian`, `Licenses and payment`, `Teams`, and root `Home.md` / `Help and support.md`) is audited against Brulion's actual Rust/Tauri/WASM/React/CLI/Clipper code (never guessed from stale docs) and recorded in `docs/OBSIDIAN-CHECKLIST.md` (linked from a refreshed `docs/OBSIDIAN-PARITY.md`), classifying each documented capability as `implemented` (with code/test proof), `partial` (exact missing behavior), `missing` (what still needs to be implemented, with priority and rough scope), or `n/a` (proprietary paid/account/team features or deliberate non-goals per `docs/DECISIONS.md` and `PRODUCT.md`, while still capturing transferable offline UX such as selective sync, version history, or static publishing options). (3) Concrete, verified missing features are summarized as ready-to-triage follow-up candidates without conflicting with `docs/DECISIONS.md` or breaking the active live-QA feature freeze.
  - **Test plan:** Add a `tests/scripts/tst_*.py` check wired into `.github/workflows/script-tests.yml` (verified by `python3 tests/scripts/tst_ci_coverage.py`) that checks 1:1 coverage of every recorded `en/` page in `docs/OBSIDIAN-CHECKLIST.md` with valid statuses and evidence/rationale, fails when a page is missing or unclassified, and verifies `.cache/obsidian-help/` is untracked/ignored; run the fetch script against a fixture repo in tests and once live against `obsidianmd/obsidian-help`.

### Fast UI flow specification & validation

Requested by the owner on 2026-12-26 (full design in `docs/UI-FLOW-SPEC.md`): add a fast,
deterministic, declarative UI flow validation layer over Brulion's real in-memory Rust backend
(`src-wasm/` / `brulion-app-shell` over `MemFs`), plus targeted warm-session speedups for
`scripts/app-control-scenes.mjs` and `tests/desktop/`.

* **Order & gating.** Respect the active **Post-UI Independent Live QA** feature freeze: none of
  these items jump ahead of P0/P1 live QA defects. Land in phase order (`F0` → `F1` → `F2` → `F3`
  / `F4` / `F5`), one small verified PR per item.
* **What does not change.**
  * No Rune or additional scripting language: flow specs are schema-validated JSON (`flow-spec.v1`),
    keeping `rust/deny.toml` clean and staying portable across Web/WASM, Tauri, and future native
    UI shells (`docs/NATIVE-UI.md`).
  * Real platform E2E (`tests/desktop/` on WebKitGTK/WKWebView/WebView2 + `StdFs` and
    `tests/android/` on Android WebView + Kotlin plugin) remains the sole truth for OS, filesystem,
    and native WebView behavior; the WASM/Chromium flow runner sits in the middle of the test
    pyramid.
  * Test-only hooks (fixed clock, `resetForFlow`, motion suppression, scripted ACP transport) are
    strictly opt-in test-harness seams — never silent production stubs and never weakening
    `docs/THREAT_MODEL.md`.
  * Concurrency (`--workers` / `BRULION_WEB_WORKERS`) defaults conservatively on constrained hosts
    (3.7 GB RAM Raspberry Pi 4) and scales up on multi-core CI runners.

- [ ] **P2: UI flow testing (F0) — reuse a persistent `Control` socket in `scripts/app-control-scenes.mjs` and parallelize `tests/web/wasm-app.e2e.mjs`**
  - **Scope:** `scripts/app-control-scenes.mjs`, `tests/scripts/tst_app_control_scenes.mjs`, `tests/web/wasm-app.config.mjs`, `tests/web/wasm-app.e2e.mjs` (6,108 lines), `.github/workflows/web-e2e.yml`, `docs/UI-FLOW-SPEC.md`.
  - **Problem:** (1) `scripts/app-control-scenes.mjs` spawns `bash scripts/app-control.sh cli …` (`spawnSync`) for every single scene step instead of reusing one persistent `Control` socket (`tests/desktop/lib/control.mjs`), adding per-step process startup overhead. (2) `tests/web/wasm-app.config.mjs` pins `workers: 1, fullyParallel: false` over a single 6,108-line `wasm-app.e2e.mjs` file, serializing all Desktop and Mobile Chromium E2E checks.
  - **Acceptance criteria:** `scripts/app-control-scenes.mjs` connects once per launched instance through `Control` (keeping identical CLI arguments, PNG labels, `manifest.json`, and `diff` outputs); `tests/web/wasm-app.e2e.mjs` is split into independent spec modules running with configurable parallel workers (`BRULION_WEB_WORKERS`, safe low default locally, parallel in `.github/workflows/web-e2e.yml`), with zero shared mutable state between workers and a measurable wall-clock speedup recorded in the PR.
  - **Test plan:** `node --test tests/scripts/tst_app_control_scenes.mjs`, `python3 tests/scripts/tst_ci_coverage.py`, `scripts/web-test.sh` (verify every test passes under both `--workers=1` and `--workers=4`), and a live `scripts/app-control.sh scenes scripts/app-control-scenes/core.json` run.

- [ ] **P2: UI flow testing (F1) — add opt-in fixed clock, in-place `resetForFlow`, motion suppression, and canonical `VaultSnapshot` fixtures for `brulion-wasm`**
  - **Scope:** `src-wasm/src/{lib,bridge,clock}.rs`, `web/src/rpc/{transports/wasm,wasmLoader,wasmPersistence}.ts`, `web/src/store/appStore.ts`, `web/src/shell/{jsErrorLog,qaCoverage}.ts`, new fixture builder module under `tests/web/lib/` reusing `tests/android/lib/qa-vault.mjs` (`buildQaVaultSpec(fixedNow)`).
  - **Problem:** Today every browser E2E test pays a full `page.goto()` reload and WASM instantiation, uses live wall-clock time (risking midnight/timezone drift), waits out CSS transitions (`sleep(400)`), and hand-seeds state via UI clicks. `BrowserClock::fixed_utc_ms` already exists in `src-wasm/src/clock.rs` for native tests and `VaultSnapshot` v1 (`import_snapshot_json`) already exists in `src-wasm/src/bridge.rs`, but neither is wired for fast in-place flow resets.
  - **Acceptance criteria:** (1) `WasmAppShell` exposes an explicit harness method to set a deterministic UTC clock + IANA time zone (defaulting to real live time when unset), mirrored on browser `Date` in harness mode. (2) An opt-in harness `resetForFlow(snapshotJson)` clears pending `wasmPersistence` timers, resets transient Zustand UI state (open modals, unsaved drafts, tabs, toasts, `jsErrorLog`, `qaCoverage`), imports the snapshot via `bridge.importSnapshot`, and settles cleanly without reloading the page or touching IndexedDB. (3) An opt-in harness motion-suppression flag zeroes CSS transitions/veils. (4) Programmatic fixture builders emit deterministic `VaultSnapshot` v1 payloads (`empty`, `qa-vault-{pl,en,de}`, `encrypted-locked`, `encrypted-unlocked`, `sync-conflicts`, `long-history-habits`, `large-vault-perf`) including Polish diacritics (`ąćęłńóśźż`). (5) Production/default browser sessions remain 100% unaffected.
  - **Test plan:** `src-wasm/` native + `wasm32-unknown-unknown` unit tests for fixed clock & `import_snapshot_json` round-trips; Vitest unit tests verifying `resetForFlow` clears stale modals/drafts/toasts/errors (and fails if stale state leaks); Playwright smoke test switching between two fixtures in one tab and asserting `<50 ms` backend reset and zero cross-flow state leakage.

- [ ] **P2: UI flow testing (F2) — implement the declarative `flow-spec.v1` parallel warm-tab runner with automatic `layoutProbe`, `jsErrorLog`, and coverage gates**
  - **Scope:** New `tests/web/flows/` (`*.flow.json` specs + JSON schema validator), warm-tab parallel runner under `tests/web/`, `tests/android/mobile-surface-manifest.json`, `web/src/shell/layoutProbe.ts`, `web/src/shell/ipcUiMethods.json`, `.github/workflows/web-e2e.yml`, `tests/scripts/tst_ci_coverage.py`. Depends on F1.
  - **Problem:** There is no single fast declarative flow suite that verifies hundreds of cross-view user flows and the 2-way pairwise option matrix (`theme × language × density × borderlessSheet × editorMode × viewport`) with automatic per-step error, layout, backend-file, and latency invariants on every UI pull request.
  - **Acceptance criteria:** (1) Schema-validated `flow-spec.v1` JSON specs execute on a warm headless Chromium worker pool (`--workers N`, respecting constrained hosts) reusing one compiled `brulion_wasm_bg.wasm` per worker tab and resetting between flows via `resetForFlow`. (2) Every step automatically asserts zero `jsErrorLog`/console/page errors, clean `collectLayoutHealth()` against `tests/android/layout-health-allow.json`, no `[object Object]` or raw placeholder leaks, step-latency / Long Task budgets, and optional `MemFs` file assertions (`readVaultFile` / `exportSnapshot`). (3) Core flows cover every browser-supported destination, Settings section, overlay, and pairwise appearance profile, reporting live `window.__BRULION_QA_COVERAGE__` against `tests/android/mobile-surface-manifest.json`. (4) Wired into `.github/workflows/web-e2e.yml` and verified by `tests/scripts/tst_ci_coverage.py`.
  - **Test plan:** Unit tests for the `flow-spec.v1` validator (rejecting bad actions/fields/missing fixtures) and deliberate negative tests proving the runner fails when a step introduces a JS error, horizontal overflow, `[object Object]` text, or wrong vault file content; full green run in `scripts/web-test.sh` and `.github/workflows/web-e2e.yml`.

- [ ] **P3: UI flow testing (F3) — add opt-in scripted ACP browser harness and `--frames` / `--visual-diff` filmstrip reporting**
  - **Scope:** `web/src/rpc/nativeBridge.ts` (opt-in test-harness ACP hook only), `scripts/ux-bench/fake-agent.mjs` (shared turn scenarios), `tests/web/` flow runner (`--frames`, `--visual-diff`, failure ring-buffer), `tests/desktop/lib/{png,scenes}.mjs`. Depends on F2.
  - **Problem:** (1) `AgentsView` streaming replies, tool-call diffs, permission prompts, question cards, and message queues cannot currently be exercised in the fast browser WASM flow runner because `acp*` calls in `nativeBridge.ts` require Tauri. (2) Failing flows or UI PRs lack an optional per-step filmstrip and deterministic pixel diff report (`Flow / Fixture / Step NNN Action: target`).
  - **Acceptance criteria:** (1) An opt-in harness-only scripted ACP provider drives deterministic agent turns (thought, plan, diff, permission allow/reject, question card, cancel, error) in `AgentsView` during flow runs without altering production browser behavior or returning fake success outside the test harness. (2) `--frames` / `--visual-diff` captures CDP screenshots on `captureFrame` steps (or all steps when requested, plus automatic last-N-step ring buffer on any failure), computes pixel diffs via `tests/desktop/lib/{png,scenes}.mjs`, and writes a self-contained HTML filmstrip report with step metadata overlays; default CI PR runs keep per-step PNG capture off so validation stays fast.
  - **Test plan:** Vitest test confirming the scripted ACP harness is unreachable in default production boot; flow specs exercising `AgentsView` approval/diff/cancel/error states (failing if broken); unit + E2E test verifying `--visual-diff` detects a deliberate 1-block UI pixel change and emits the HTML filmstrip + `diff.png`.

- [ ] **P3: UI flow testing (F4) — add opt-in warm-process vault pooling for stateless `tests/desktop/` suites**
  - **Scope:** `src-tauri/src/ipc_server.rs`, `tests/desktop/lib/{app,control}.mjs`, stateless test suites under `tests/desktop/`.
  - **Problem:** `tests/desktop/` performs 129 cold Tauri desktop app starts (`97` `useApp(` + `32` `App.start(` calls across 113 files) per OS in `.github/workflows/desktop-e2e.yml`, multiplying CI latency and startup flake exposure on Linux, macOS, and Windows.
  - **Acceptance criteria:** An opt-in pooled runner mode switches an already running Tauri instance to a fresh temporary vault directory and resets transient UI state between stateless tests while keeping cold-start, app-lock/PIN, restart persistence, profile migration, and quit-flush tests strictly on dedicated fresh processes; zero cross-test contamination (verified by running tests in reversed order) and measurable CI wall-clock reduction on Linux/macOS/Windows.
  - **Test plan:** Dedicated isolation test proving vault files, open tabs, toasts, and settings from test A never leak into test B in the same pooled process; full `scripts/desktop-test.sh` pass in normal and reversed order across Linux, macOS, and Windows CI.

- [ ] **P3: UI flow testing (F5) — add optional Node `brulion-wasm` backend harness for Vitest integration tests**
  - **Scope:** `src-wasm/`, `web/src/test/`, `web/package.json`, selected store/RPC integration tests under `web/src/`. Coordinate with `TODO.md` ("IPC & bridges — split `nativeBridge.ts` and `mock.ts`") and `docs/NATIVE-UI.md` Phase N1.
  - **Problem:** `web/src/rpc/transports/mock.ts` (11,857 lines) duplicates substantial `brulion-app-shell` behavior in TypeScript for Vitest, causing maintenance overhead and subtle divergence from real Rust vault, Bases, habits, and encryption rules.
  - **Acceptance criteria:** A documented, opt-in Node `brulion-wasm` transport helper lets Vitest integration tests run React components and `appStore` directly against compiled `brulion-app-shell` over `MemFs` (with `BrowserClock::fixed_utc_ms`), demonstrated by migrating at least one high-drift integration domain (e.g., encrypted notes or Bases) without breaking `npm --prefix web run check` on hosts without a fresh WASM build (explicitly documented skip/build step or CI lane).
  - **Test plan:** Migrated Vitest integration tests pass against real `brulion-wasm` and fail when the underlying Rust behavior is intentionally broken; `npm --prefix web run check` stays green.

### External embeds & opt-in auto-loading

Requested by the owner on 2026-12-26: add an opt-in option to automatically load embedded X posts
and YouTube videos (already rendered as offline-first cards by `XPostEmbedCard.tsx` and
`YouTubeEmbedCard.tsx`), and extend the same offline-first card + opt-in auto-loading architecture
to similar external embeds (video/audio players, social/developer embeds, and optional rich link
preview cards).

* **Order & gating.** Respect the active **Post-UI Independent Live QA** feature freeze: none of
  these items jump ahead of P0/P1 live QA defects. Web pictures already have `webPicturesShown`
  (whose enforcement in `InlineMarkdown.tsx` is tracked separately in the P1 item above). Land the
  opt-in auto-load settings and lazy-mount guard for X and YouTube first, then add new embed
  providers and optional link cards incrementally in small PRs.
* **What does not change.**
  * **Offline-first default:** every auto-load option defaults to `false` on fresh and migrated
    profiles (`#[serde(default)]`) and stays strictly device-local (`AppSettingsSnapshot`, never
    synced in `.brulion/config.json`, per `docs/NOTEBOOK-SETTINGS.md`).
  * **Zero script execution & strict host allowlists:** pure-Rust linear-time parsers in
    `brulion-markdown` (`#![forbid(unsafe_code)]`) never execute `<script>` tags, reject
    credentials/ports/malformed markup, and allowlist only exact official embed origins inside
    sandboxed `<iframe>` elements (`docs/THREAT_MODEL.md`, Boundary 1).
  * **No autoplay & lazy viewport mounting:** auto-loaded video/audio iframes never set
    `autoplay=1` and mount lazily as they approach the viewport (`IntersectionObserver` +
    `loading="lazy"`), keeping a per-card toggle back to the offline card.
  * **Privacy, App Lock, encrypted notes & static exports:** nothing auto-loads while App Lock is
    active or inside locked `.mdenc` notes; HTML/PDF exports stay static zero-script, zero-iframe
    `<figure>` cards; every new automatic network connection updates `docs/PRIVACY.md` (EN + PL),
    `docs/THREAT_MODEL.md`, `docs/SYNTAX.md`, and `docs/guide/{en,pl,de}/`.

- [ ] **P2: embeds — add opt-in device settings to auto-load embedded X posts and YouTube videos (off by default)**
  - **Scope:** `rust/crates/brulion-app-shell/src/{protocol,shell}.rs`, `web/src/rpc/protocol.generated.ts`, `web/src/rpc/transports/mock.ts`, `src-tauri/src/ipc_server.rs`, `web/src/views/{SettingsEditorSection,SettingsView}.tsx`, `web/src/shell/{XPostEmbedCard,YouTubeEmbedCard}.tsx`, `web/src/i18n/{en,pl,de}.ts`, `docs/{PRIVACY,THREAT_MODEL,SYNTAX}.md`, `docs/guide/{en,pl,de}/`.
  - **Problem:** `XPostEmbedCard` (`web/src/shell/XPostEmbedCard.tsx:79`, `useState(false)`) and `YouTubeEmbedCard` (`web/src/shell/YouTubeEmbedCard.tsx:65`, `useState(false)`) always start collapsed to offline cards and require clicking "Load X widget" / "Play video" on every individual card every time a note opens. Unlike remote images (`webPicturesShown`), there is no device-local opt-in setting for users who want embedded X posts or YouTube videos to load automatically.
  - **Acceptance criteria:** (1) `AppSettingsSnapshot` / `AppSettingsPatch` add device-local opt-in booleans (`auto_load_x_embeds` / `autoLoadXEmbeds` and `auto_load_youtube_embeds` / `autoLoadYouTubeEmbeds`, plus a reusable lazy auto-load hook ready for future embed providers), both defaulting to `false` on fresh profiles and legacy persisted profiles missing the keys (`#[serde(default)]`), never synced in `.brulion/config.json`, regenerated in `web/src/rpc/protocol.generated.ts`, and exposed in `src-tauri/src/ipc_server.rs` (`brulion-cli app settings`). (2) **Settings → Editor → Media & code** (`SettingsEditorSection.tsx`, indexed in `SettingsView.tsx` search in EN/PL/DE with copy checked against `docs/UI-COPY.md`) adds switches right alongside `webPicturesShown` with clear privacy descriptions explaining that enabling them contacts `platform.twitter.com` / `youtube-nocookie.com` and reveals the user's IP address. (3) When enabled, `XPostEmbedCard` and `YouTubeEmbedCard` (across Editor/Outline, Reading mode, side panel, split pane, desktop, Android, and browser WASM) lazily mount their sandboxed `<iframe>` (`dnt=true` for X; `youtube-nocookie.com/embed/<id>?rel=0` with no `autoplay` for YouTube) via `IntersectionObserver` + `loading="lazy"`; per-card collapse back to "Offline card" still works, toggling the setting off immediately unmounts auto-loaded iframes, and nothing auto-loads while App Lock is active, inside locked encrypted notes, or in static HTML/PDF exports. (4) `docs/PRIVACY.md` (EN + PL), `docs/THREAT_MODEL.md` (Boundary 1), `docs/SYNTAX.md`, and `docs/guide/{en,pl,de}/` document the opt-in switches accurately.
  - **Test plan:** Rust (`rust/crates/brulion-app-shell/tests/web_pictures_default.rs` or sibling test): fresh profile and legacy JSON missing the new fields default to `false`, and `settings.set` round-trips persist and clear; Vitest (`web/src/shell/XPostEmbedCard.test.tsx`, `web/src/shell/YouTubeEmbedCard.test.tsx`, `web/src/views/webPicturesDefault.test.tsx`): default-off mounts zero `<iframe>`, auto-load-on mounts sandboxed iframe lazily without `autoplay=1`, per-card offline toggle overrides cleanly, turning the setting off unmounts iframes, Polish captions (`ąćęłńóśźż`) render intact, and App Lock prevents mounting; `tests/desktop`: toggle via Settings UI and `brulion-cli app settings` on a note with X + YouTube embeds and verify `data-live` / `<iframe>` state, plus before/after desktop and 412×915 screenshots of Settings → Editor → Media & code.

- [ ] **P3: embeds — add offline-first video and audio embeds (Vimeo, Spotify, SoundCloud, Loom) with opt-in auto-loading**
  - **Scope:** New bounded parsers in `rust/crates/brulion-markdown/src/` (sibling to `xembed.rs` and `youtubeembed.rs`), `rust/crates/brulion-app-editor/src/blocktext.rs`, `rust/crates/brulion-app-shell/src/{protocol,rich_blocks,shell}.rs`, `rust/crates/brulion-io/src/htmlrender.rs`, `rust/crates/brulion-cli/src/commands/rich_blocks.rs`, `web/src/rpc/protocol.generated.ts`, `web/src/shell/{InlineRichBlock,RichPageBlocks,InlineMarkdown,SlashMenu}.tsx`, new Nocny 2 / Papier 2 embed card component(s), `web/src/views/{SettingsEditorSection,SettingsView}.tsx`, `web/src/i18n/{en,pl,de}.ts`, `docs/{SYNTAX,THREAT_MODEL,PRIVACY,CLI,TAURI}.md`. Depends on the X/YouTube auto-load settings item.
  - **Problem:** Beyond X posts and YouTube videos, notes pasted from Obsidian, Logseq, or the web commonly embed Vimeo (`vimeo.com/<id>`, `player.vimeo.com/video/<id>`, already partially recognized by `rust/crates/brulion-io/src/htmlmarkdown.rs`), Spotify tracks/albums/playlists/episodes (`open.spotify.com/...`), SoundCloud tracks/sets (`soundcloud.com/...` / `w.soundcloud.com/player`), and Loom videos (`loom.com/share/<id>`). Today these fall back to plain links or failed image embeds instead of offline-first cards with opt-in players.
  - **Acceptance criteria:** (1) Pure-Rust linear-time bounded parsers (`#![forbid(unsafe_code)]`) parse Obsidian `![](url)` / `![[url|Caption]]`, Logseq `{{video url}}` (for Vimeo/Loom), and official `<iframe>` snippets with strict host/path/ID allowlists, rejecting userinfo credentials, non-standard ports, nested HTML, and trailing markup, and excluding matched URLs from web-picture downloading (`blocktext.rs`) and page transclusions (`rich_blocks.rs`). (2) Default rendering shows a zero-network Nocny 2 / Papier 2 offline card (provider badge, caption/ID, "Load player", "Open on …") with opt-in sandboxed `<iframe>` playback (Vimeo `dnt=1`, Spotify `open.spotify.com/embed/...`, SoundCloud `w.soundcloud.com/player`, Loom `loom.com/embed/...`, never `autoplay=1`) wired into the device-local auto-load setting (off by default, lazy viewport mount). (3) Static HTML exports emit zero-script, zero-iframe `<figure>` cards; `page.richBlocks`, `brulion-cli page read --rich-blocks`, and MCP `brulion_page_read` expose typed metadata; `/` slash menu includes insertion pickers matching `/youtube` and `/x`. (4) `docs/SYNTAX.md`, `docs/THREAT_MODEL.md`, `docs/PRIVACY.md` (EN + PL), `docs/CLI.md`, and `docs/TAURI.md` are updated.
  - **Test plan:** Rust parser and hostile-input tests in `rust/crates/brulion-markdown/tests/` (valid URLs, Polish captions `ąćęłńóśźż`, disallowed hosts, userinfo/port, oversized/malformed HTML), `brulion-io` HTML export tests (zero `<iframe>`/`<script>`), `brulion-app-shell` & `brulion-cli` `--rich-blocks` tests; Vitest card, fallback-parity, and auto-load tests; `tests/desktop`: insert via `/` menu and verify offline vs auto-load card states plus desktop and 412×915 screenshots.

- [ ] **P3: embeds — add offline-first social and developer embeds (Bluesky, Reddit, CodePen, Figma) with opt-in auto-loading**
  - **Scope:** New bounded parsers in `rust/crates/brulion-markdown/src/` (and `structure.rs` atomic blockquote folding where applicable, matching `xembed`), `rust/crates/brulion-app-editor/src/blocktext.rs`, `rust/crates/brulion-app-shell/src/{protocol,rich_blocks,shell}.rs`, `rust/crates/brulion-io/src/htmlrender.rs`, `rust/crates/brulion-cli/src/commands/rich_blocks.rs`, `web/src/rpc/protocol.generated.ts`, `web/src/shell/{InlineRichBlock,RichPageBlocks,InlineMarkdown,SlashMenu}.tsx`, new Nocny 2 / Papier 2 embed card component(s), `web/src/views/{SettingsEditorSection,SettingsView}.tsx`, `web/src/i18n/{en,pl,de}.ts`, `docs/{SYNTAX,THREAT_MODEL,PRIVACY,CLI,TAURI}.md`. Depends on the X/YouTube auto-load settings item.
  - **Problem:** Social posts from Bluesky (`bsky.app/profile/<handle>/post/<rkey>`, official `<blockquote class="bluesky-embed">`) and Reddit (`reddit.com/r/<sub>/comments/<id>/...`, official `<blockquote class="reddit-embed-bq">`), as well as interactive developer/design embeds from CodePen (`codepen.io/<user>/pen/<slug>`) and Figma (`figma.com/{file,design,board,proto}/...`), have no native offline-first cards or opt-in auto-loading in Brulion (script-injected embeds such as GitHub Gists without a clean static iframe origin stay out of scope to preserve Brulion's no-script CSP).
  - **Acceptance criteria:** (1) Pure-Rust linear-time bounded parsers (`#![forbid(unsafe_code)]`) parse both official HTML snippets (`<blockquote>` / `<iframe>`, folding companion embed `<script>` tags safely without ever executing them, matching `xembed`) and Obsidian `![](url)` / `![[url|Caption]]` forms with strict allowlisted hosts and validated IDs/paths, excluding them from web-picture downloading and page transclusions. (2) Default rendering shows a zero-network offline card (extracted post text/author for `<blockquote>` forms, metadata/caption for URL forms) with per-card opt-in sandboxed `<iframe>` (`embed.bsky.app`, `embed.reddit.com`, `codepen.io/.../embed/...`, `embed.figma.com`) and strict `postMessage` origin checks where resize events are supported, wired into the device-local auto-load setting (off by default, lazy viewport mount). (3) Static HTML exports emit escaped zero-script/zero-iframe `<figure>` cards; `page.richBlocks`, `brulion-cli page read --rich-blocks`, and MCP `brulion_page_read` expose typed metadata; `/` slash menu offers insertion pickers; `docs/SYNTAX.md`, `docs/THREAT_MODEL.md`, `docs/PRIVACY.md` (EN + PL), `docs/CLI.md`, and `docs/TAURI.md` are updated.
  - **Test plan:** Rust parser, atomic block-folding, and hostile-input tests (`<script>` injection, spoofed hosts, oversized tags, Polish UTF-8 text `ąćęłńóśźż`), `brulion-io` static export tests, `brulion-app-shell` & `brulion-cli` tests; Vitest card, `postMessage` origin-rejection, and auto-load tests; `tests/desktop` check + desktop and 412×915 screenshots.

- [ ] **P3: embeds — add optional SSRF-guarded rich link preview cards (OpenGraph / oEmbed) for web bookmarks (off by default)**
  - **Scope:** `rust/crates/brulion-webpicture/src/{picture,fetcher,cache}.rs` (reusing `is_private_host`, `redirect_allowed`, `MAX_REDIRECTS`, byte caps, and device-local cache), `src-tauri/src/` (native fetch command for desktop/Android), `rust/crates/brulion-app-shell/src/{protocol,shell}.rs`, `web/src/rpc/protocol.generated.ts`, `web/src/shell/{InlineMarkdown,InlineRichBlock}.tsx`, `web/src/views/{SettingsEditorSection,SettingsView}.tsx`, `web/src/i18n/{en,pl,de}.ts`, `docs/{SYNTAX,THREAT_MODEL,PRIVACY}.md`.
  - **Problem:** Standalone web links outside dedicated embed providers (articles, documentation pages, GitHub repositories, blog posts) render only as bare URLs; users who opt in have no rich bookmark card showing page title, description, site name, and thumbnail without manually clipping the page.
  - **Acceptance criteria:** (1) Controlled by a dedicated device-local setting (off by default, never synced) alongside `webPicturesShown` and embed auto-load switches, with an explicit per-link "Load preview" action when off and lazy viewport loading when on. (2) Metadata fetches run exclusively in Rust (desktop/Android; browser WASM explicitly reports unsupported / CORS-unavailable instead of returning a fake stub) through `brulion-webpicture`'s SSRF defenses (`http://`/`https://` only, `is_private_host` blocking loopback/RFC1918/link-local/CGNAT on initial host and every redirect via `redirect_allowed` up to `MAX_REDIRECTS`, no cookies/referrer, strict HTML/image byte caps, and bounded pure-Rust `<meta>` / OpenGraph / oEmbed parsing with zero script execution). (3) Cached previews live solely in device-local cache storage outside the synced notebook folder, respect cache pruning/clearing, never fetch while App Lock is active or inside locked encrypted notes, and degrade cleanly to plain links in static exports. (4) `docs/PRIVACY.md` (EN + PL), `docs/THREAT_MODEL.md`, and `docs/SYNTAX.md` document the opt-in behavior and browser-edition limits honestly.
  - **Test plan:** Rust unit tests over mock `PictureHttp` transport testing OpenGraph parsing with Polish diacritics (`ąćęłńóśźż`), private-IP / redirect-to-loopback SSRF rejection, oversized body rejection, cookie/referrer stripping, and cache eviction; Vitest tests for default-off (zero fetches), opt-in card rendering, per-card toggle, and browser-WASM explicit unsupported fallback; `tests/desktop`: toggle via Settings UI and `brulion-cli app settings` and verify that private-network URLs (`http://127.0.0.1/…`) are still refused with auto-load enabled, plus desktop and 412×915 screenshots.

### Desktop file & folder explorer (Variant A)

Requested and chosen by the owner on 2026-12-26 (`docs/DECISIONS.md` — **Variant A** over flyout/pinned-rail alternatives): make notebook folders and note files directly accessible from the desktop left Rail and upgrade the desktop sidebar explorer, page breadcrumbs, Agents file browsing, and OS file-manager integration.

* **Order & gating.** Respect the active **Post-UI Independent Live QA** feature freeze: none of
  these items jump ahead of P0/P1 live QA defects (note that `bookmarks.save` concurrency safety
  is tracked separately in the P1 bookmarks item above). Land in order (`1` → `2` → `3` → `4`), one
  small verified PR per item.
* **What does not change.**
  * **Nocny 2 / Papier 2 visual system (`DESIGN.md`):** surfaces separate by shade (`Layer 0` Rail,
    `Layer 1` PageTree, `Ground` note sheet), no hairlines between panes, Night Coral marks the
    active place, and overlays use shared `Menu` / `Modal` / `Popover` primitives and
    `--brulion-z-*` tokens.
  * **Phone layout stays uncluttered (`docs/REDESIGN.md`):** the floating bottom pill and
    single-column left drawer below `600 px` stay unchanged; these items target desktop
    (`≥ 900 px`).
  * **Vault jail & App Lock (`docs/THREAT_MODEL.md`):** OS reveal/open commands validate paths
    strictly through `brulion_app_host::paths` (rejecting traversal, symlink escapes, `.brulion/`,
    and `.git/`) and are refused while App Lock is active; tray recent-note titles are omitted when
    locked.
  * **Agent & CLI parity (`docs/CLI.md`, `docs/TAURI.md`):** new folder RPC methods and sidebar
    controls stay generated in `web/src/rpc/protocol.generated.ts` and wired into `brulion-cli`,
    MCP, and `src-tauri/src/ipc_server.rs`.

- [ ] **P2: desktop files (Variant A) — add dedicated "Files" button to the left Rail and upgrade `PageTree` (tabs, resizable width, inline filter, reveal active file)**
  - **Scope:** `web/src/shell/{Rail,PageTree,TabStrip,AppShell}.tsx`, `web/src/styles/{tokens,app}.css`, `rust/crates/brulion-app-shell/src/{protocol,shell}.rs`, `web/src/rpc/protocol.generated.ts`, `web/src/rpc/transports/mock.ts`, `src-tauri/src/ipc_server.rs`, `web/src/i18n/{en,pl,de}.ts`, `docs/{REDESIGN,NOTEBOOK-SETTINGS}.md`.
  - **Problem:** Today the desktop left Rail (`web/src/shell/Rail.tsx`) has no button to open or hide the files/folders panel — the only `panel-left` toggle sits at the far right of `web/src/shell/TabStrip.tsx:303-317` and vanishes completely when `#tabs(-bar)` hides the tab strip. `web/src/shell/PageTree.tsx` is locked to `248 px` (`--brulion-tree-width` in `web/src/styles/tokens.css:195`), stacks Bookmarks, Favorites, and Recent above Folders (`web/src/shell/PageTree.tsx:511-590`) pushing folders down the scroll area, lacks an inline tree filter (the search button opens the `Ctrl+O` modal instead), and has no "Reveal active file in tree" button.
  - **Acceptance criteria:** (1) A dedicated **Files** (`Pliki`) button pinned at the top of the desktop `Rail` toggles the `PageTree` sidebar (`Ctrl+B`), shows the Night Coral active bar when open, and works even when the tab bar is hidden. (2) `PageTree` replaces the stacked Bookmarks/Recent/Pages sections with compact top tabs (**Files | Bookmarks | Recent**, honoring `uiLayout.sidebarSections` visibility), adds a live in-place tree filter input (supporting Polish diacritics `ąćęłńóśźż` and auto-expanding matching ancestor folders), adds a **Reveal active file** button that expands ancestor folders and scrolls the active page row into view, and adds a pointer- and keyboard-accessible `col-resize` handle (`200 px`–`420 px`, persisted per device in `AppSettingsSnapshot`, defaulting to `248 px`, never synced in `.brulion/config.json`). (3) Phone drawer layout (`< 600 px`) and `DESIGN.md` tokens/ratchets stay intact; EN/PL/DE copy follows `docs/UI-COPY.md`.
  - **Test plan:** Rust (`brulion-app-shell`): sidebar width setting default, clamp bounds, and persistence round-trip; Vitest (`web/src/shell/PageTree.folders.test.tsx`, `Rail`): Rail Files button toggle (including with `showTabBar: false`), tab switching, live filter with Polish diacritics (`Żółć`), reveal active file, and resize clamping; `tests/desktop`: toggle Files from Rail with tab bar hidden, filter and resize tree, restart to verify persisted width, plus before/after desktop and 412×915 screenshots.

- [ ] **P2: desktop files — show all vault file types in `PageTree`, add drag & drop and full folder CRUD (`folder.rename`, `folder.move`, `folder.delete`)**
  - **Scope:** `rust/crates/brulion-notebook/src/pages.rs` (`rename_folder`, `move_path`), `rust/crates/brulion-vault/src/moves.rs`, `rust/crates/brulion-app-shell/src/{methods,protocol,shell,vault_ops}.rs`, `rust/crates/brulion-cli/src/` (folder commands & MCP registry), `web/src/rpc/protocol.generated.ts`, `web/src/rpc/transports/mock.ts`, `web/src/shell/{PageTree,FolderActionModal}.tsx`, `web/src/shell/folderTree.ts`, `web/src/i18n/{en,pl,de}.ts`, `docs/{CLI,TAURI}.md`. Depends on the Variant A Rail & `PageTree` item.
  - **Problem:** `build_tree` (`rust/crates/brulion-app-shell/src/vault_ops.rs:246-251`) lists only `.md` and `.mdenc` files, hiding `.canvas`, `.base`, `.pdf`, `.excalidraw.md`, and attachments inside their folders. The folder right-click menu (`web/src/shell/PageTree.tsx:181-204`) only offers "New page in folder" and "New subfolder" — `methods.rs` exposes `folder.create` alone with no `folder.rename`, `folder.move`, or `folder.delete` RPC (even though `brulion_notebook::pages::{rename_folder,move_path}` already exist), and moving items between folders requires a modal instead of drag & drop.
  - **Acceptance criteria:** (1) `brulion-app-shell` exposes typed `folder.rename`, `folder.move`, and `folder.delete` (moves to `.trash/`, never permanent wipe, refuses protected directories `.brulion/`, `.git/`, `.trash/`, and rewrites wikilinks, `.canvas`, and `.base` references via `brulion_notebook::pages::{rename_folder,move_path}`), regenerated in `web/src/rpc/protocol.generated.ts` and exposed in `brulion-cli` & MCP (honoring `--read-only` / `--allow-destructive`). (2) `tree.list` and `PageTree` support a device-local **"Show all file types"** toggle displaying `.canvas`, `.base`, `.pdf`, `.excalidraw.md`, and attachments inside their real folders with typed icons and opening each in its native view (Canvas, Bases, PDF viewer, Attachments). (3) `PageTree` supports drag & drop for moving pages, files, and subfolders between folders (with clear drop-target highlight, self/descendant cycle guards, and link rewriting) plus dropping OS files from the desktop/file manager onto a folder to copy/import them into that folder. (4) Folder context menu adds **Rename folder**, **Move folder**, and **Delete folder** (armed confirmation, to `.trash/`).
  - **Test plan:** Rust (`brulion-app-shell` & `brulion-cli`): `folder.rename`/`move`/`delete` with Polish names (`Projekty/Żółw`), wikilink/canvas/base reference rewriting, case-collision and cycle rejection, encrypted `.mdenc` files preserved untouched across folder moves, and `tree.list` all-files mode; Vitest: all-file-types toggle, folder context menu actions, drag-and-drop move + cycle rejection; `tests/desktop`: rename and move a folder with Polish name, verify updated links on disk, and open `.canvas`/`.base`/`.pdf` directly from `PageTree`.

- [ ] **P3: desktop files — add clickable folder breadcrumbs above the note and a Files tab in Agents**
  - **Scope:** `web/src/views/{PageView,AgentsView}.tsx`, `web/src/shell/{AppShell,PageTree}.tsx`, `web/src/i18n/{en,pl,de}.ts`, `web/src/styles/app.css`. Depends on the Variant A Rail & `PageTree` item.
  - **Problem:** When the left `PageTree` sidebar is collapsed or in split pane, `web/src/views/PageView.tsx:3404` displays no folder path above the note title, so users cannot tell which folder holds the note or jump to sibling notes in one click. In **Agents** (`web/src/shell/AppShell.tsx:936-941`, `web/src/views/AgentsView.tsx`), `PageTree` is completely hidden, making it inconvenient to inspect notebook folders or `@mention` notes during an agent thread.
  - **Acceptance criteria:** (1) On desktop, `PageView` renders a quiet clickable folder breadcrumb above the page title (`Vault / Projekty / Brulion / Pomysły`, hidden in Focus mode); clicking any folder segment opens a shared `Popover` listing that folder's subfolders and notes plus a "New note here" action. (2) The desktop `AgentsView` left sidebar adds a compact **Threads | Files** segmented toggle so users can browse the notebook folder tree without leaving the active thread and click/insert a note reference (`@path`) into the composer while strictly respecting `notesAccess` isolation (`docs/THREAT_MODEL.md`, Boundary 5).
  - **Test plan:** Vitest (`PageView`, `AgentsView`): breadcrumb segments for root, nested, and Polish-named folders (`Praca/Książki`), popover sibling navigation, Focus-mode hiding, and Agents **Threads | Files** toggle with `@path` insertion respecting `notesAccess`; `tests/desktop`: jump to a sibling note via breadcrumb with the sidebar collapsed, switch to Agents → Files tab, plus before/after desktop and 412×915 screenshots.

- [ ] **P3: desktop OS integration — reveal notes & folders in the system file manager, open in default app, and tray quick access**
  - **Scope:** `src-tauri/src/{image_actions,commands,tray,lib}.rs`, `rust/crates/brulion-app-host/src/paths.rs`, `web/src/rpc/nativeBridge.ts`, `web/src/shell/{PageTree,CommandPalette}.tsx`, `web/src/views/{PageView,AllPagesView}.tsx`, `web/src/i18n/{en,pl,de}.ts`, `docs/{THREAT_MODEL,TAURI}.md`.
  - **Problem:** On desktop (Linux, macOS, Windows), revealing an item in the host OS file manager (Dolphin / Nautilus / Finder / Explorer) exists only for images (`vault_reveal_image` in `src-tauri/src/image_actions.rs:872`) and backup archives (`backup_reveal_file` in `src-tauri/src/commands.rs:445`), not for Markdown notes, folders, or the notebook root. The desktop system tray (`src-tauri/src/tray.rs:691-696`) offers no quick shortcut to open the notebook folder or recent notes.
  - **Acceptance criteria:** (1) Tauri exposes `#![forbid(unsafe_code)]` commands (`vault_reveal_path`, `vault_open_external_file`) validating `rel_path` strictly through `brulion_app_host::paths` against the active vault root (rejecting `..`, backslash/percent traversal, symlinks escaping the vault, `.brulion/`, and `.git/`, and refusing while App Lock is active); browser WASM omits desktop-only OS actions or returns an explicit unsupported error (never a fake success). (2) `PageTree` folder/file context menus, `PageView` `⋯` menu, `AllPagesView`, and `CommandPalette` (`Ctrl+K`) offer **Reveal in file manager**, **Copy relative path**, and (for attachments/non-Markdown files) **Open in default app**. (3) The desktop tray menu adds **Open notebook folder** (disabled/refused while App Lock is active) and a bounded list of recent notes (omitted while App Lock is active so note titles never leak behind the lock, matching `docs/THREAT_MODEL.md`, Boundary 3).
  - **Test plan:** Rust (`src-tauri`): unit tests for `vault_reveal_path` / `vault_open_external_file` verifying valid Polish paths (`Projekty/Żółw.md`), rejection of `..`, symlinks outside vault, `.brulion/`, `.git/`, and refusal under App Lock; tray menu unit test verifying recent-note titles are omitted when locked; Vitest: menu entries shown on desktop and hidden/honest on WASM; `tests/desktop`: verify menu items and command-palette entries in the running desktop app.

### Native Platform UI Parity (Phase N3–N4, pre-v0.58.0)

Requested and chosen by the owner on 2026-12-27 (`docs/DECISIONS.md`, `docs/NATIVE-UI.md`): replace the shipped Tauri v2 + React 19 WebView UI with **four platform-native UI toolkits** backed by the unified pure-Blood engine (`blood/` + `libbrulion_blood` C11 ABI) and audited Rust E2EE/TLS (`blood/ffi-bridge/`). Phase N1+N2 merged in **#1102**, Phase N3 in **#1103**–**#1108**, Phase N3b in **#1109**–**#1114**, and **Phase N3c** (full live `HostEffect` executors, Windows `\` vault root fix, OS hooks, and 4-platform native packagers) in **#1115**–**#1119**. **Phase N4** (`.github/workflows/native-release.yml` wired into `tauri-release.yml`) ships all four platform-native packages alongside the compatibility Tauri v2 / F-Droid / browser WASM / `brulion-cli` artifacts in `v0.58.0`.

- [x] **P1: native host adapters — wire remaining live runtimes (PTY, Whisper STT, LLM API, PDF rasterizer, OS shell hooks) behind `brulion_hybrid_host`** *(completed in #1116 & #1118; 1,185 live C11 assertions)*
  - **Follow-up:** Remove the temporary `RUSTSEC-2026-0724` upstream `zbus 5` ignore in `rust/deny.toml` once `tauri-plugin-{notification,opener,single-instance}` move to `zbus >= 6.9.0` (or when `src-tauri/` retires).

- [ ] **P1: Linux GTK4 / Libadwaita — Wayland/X11 IME, Orca AT-SPI & full desktop E2E parity**
  - **Done (#1105, #1111, #1114, #1118):** Complete GTK4 4.14 + Libadwaita 1.5 shell, `dlsym("brulion_session_host_effect")`, zero phone-width `Adwaita-WARNING` messages (`412×915`), AT-SPI labels, and `scripts/native-linux-pack.sh` (`.tar.gz`/`.deb`) live in `native-release.yml`.
  - **Remaining:** Remaining `tests/desktop/` parity flows beyond the smoke/parity suite, Wayland/X11 IME Polish diacritics verification, and D-Bus/Orca AT-SPI verification.

- [ ] **P1: Android Kotlin / Jetpack Compose — emulator E2E parity with `tests/android/` & F-Droid cutover**
  - **Done (#1107, #1113, #1119):** Wired `brulion_session_host_effect` JNI, `BrulionAlarmReceiver`, `BrulionGlanceWidgetProvider`, `OpenDocument` picker hook (zero forbidden manifest permissions), and `scripts/native-android-build.sh` (`arm64-v8a` APK with `aapt2`/`apkanalyzer` audit) live in `native-release.yml`.
  - **Remaining:** Real Android emulator E2E (`tests/android/` + `mobile-qa` coverage manifest) and F-Droid package ID cutover once parity is signed off.

- [ ] **P1: macOS & iOS SwiftUI — live Xcode/UI E2E & XCFramework static linking**
  - **Done (#1103, #1109, #1115):** Wired `brulion_session_host_effect` via `dlsym` + bundle auto-discovery, live XCTests, `check-swift-parity.py`, and `scripts/native-macos-pack.sh` (`.app`/`.dmg`/`.tar.gz`) live in `native-release.yml`.
  - **Remaining:** iOS XCFramework static linking, macOS/iOS Xcode UI E2E suites, and VoiceOver/IME polish verification.

- [ ] **P1: Windows WinUI 3 — UIA E2E parity & code signing**
  - **Done (#1104, #1110, #1114, #1117):** Unpackaged self-contained `Brulion.WinUI.csproj` (`App.xaml`, `App.xaml.cs`, `app.manifest`), unsafe-free `brulion_session_host_effect`, `brulion_vault` Windows `\` root normalization (`#1118`), and `scripts/native-windows-pack.ps1` (`.zip`) live in `native-release.yml`.
  - **Remaining:** Windows UIA E2E parity matching `tests/desktop/` and Authenticode signing.

- [ ] **P2: Release cutover (`v0.58.0+`) — ship native packages alongside Tauri v2, then retire `src-tauri/` once E2E parity completes**
  - **Done (Phase N4):** `.github/workflows/native-release.yml` builds and verifies all four native UI packages (`brulion-native-0.58.0-*`) and `tauri-release.yml` bundles them into the unified `v0.58.0` release alongside browser WASM, `brulion-cli`, Web Clipper, and F-Droid/Tauri compatibility assets.
  - **Remaining:** Full Nix packaging for GTK4 native shell and retiring `src-tauri/` once F-Droid and long-tail desktop/mobile E2E suites cut over.

#### Native Blood UI Live QA (`v0.58.0`, `3d943e61a`, 2026-12-28 — Linux GTK4 & Android Compose)

Reproduced live against the published `v0.58.0` release artifacts (`brulion-native-0.58.0-linux-x86_64.{tar.gz,deb}`, `brulion-native-0.58.0-android-arm64-v8a.apk`) and live `openDisk` JVM/JNI runs (`libbrulion_mobile_jni.so` + shipped `libbrulion_blood.so` + `libbrulion_platform_ffi.so`). Line numbers are those of `3d943e61a`.

- [ ] **P1: Linux GTK4 — sidebar page tree and domain views render raw JSON and static placeholder drawings instead of interactive UI**
  - **Scope:** `blood/native-shells/linux-gtk4/src/brulion_gtk_shell.c:187-218`, `blood/native-shells/linux-gtk4/src/views/views_notes.c:385`, `blood/native-shells/linux-gtk4/src/views/views_knowledge.c:65-133,150-309`, `blood/native-shells/linux-gtk4/src/views/views_code_ext.c:55-158`.
  - **Problem:** `brulion_shell_refresh_tree` puts the entire `tree.list` JSON string into one `GtkListBoxRow` bound only to `active_page_id`, so users cannot click to switch back to another note after creating a second one. `Journal`, `Tasks`, `Search`, `All Pages`, `Tags`, `Bases`, etc. dump raw JSON into labels (no clickable search hits, no task checkboxes), and `Graph`/`Canvas` draw hardcoded shapes (`{"Journal","Welcome","Tasks","Canvas","Tags"}`) ignoring live `graph.data`/`canvas.list`.
  - **Acceptance criteria:** Sidebar renders one clickable row per page/folder that opens the selected note; `Tasks` renders interactive checkboxes wired to `tasks.toggle`; `Search` and `All Pages` render clickable entries; `Graph` and `Canvas` render real nodes/edges from Blood RPC responses.
  - **Test plan:** Update `test_gtk4_gui_e2e` / `test_gtk4_desktop_parity_e2e` to create two notes, switch between them via sidebar rows, toggle a task via its checkbox, click a search hit, and assert graph rendering uses live node count.

- [ ] **P1: Linux GTK4 & Android/Mobile — hardcoded `"2026-12-27"` date breaks Journal capture visibility, Calendar selection, and overdue task status**
  - **Scope:** `blood/native-shells/linux-gtk4/src/views/views_notes.c:153,218,397-403`, `mobile/shared/src/sharedJvm/kotlin/io/github/januszbit/brulion/mobile/JniBrulionEngine.kt:17`, `mobile/shared/src/commonMain/kotlin/io/github/januszbit/brulion/mobile/BrulionMobileController.kt:648,991`.
  - **Problem:** Linux GTK4 hardcodes `journal.capture` and `journal.dayPage` to `"2026-12-27"` while Blood's `journal.capture` writes to the real system date (`journals/2026-12-28.md`), making newly captured entries invisible in Journal View; `on_calendar_day_selected` ignores the clicked date and always queries `2026-12-01..2027-01-31`. On Android/Mobile `JniBrulionEngine.todayIso` defaults to `"2026-12-27"` in production `openDisk`, mislabeling `"Today"` and breaking overdue task flags (`nowEpochSec` is also hardcoded to `1_766_840_500L`).
  - **Acceptance criteria:** Both shells derive today's ISO date and epoch time from the system clock by default (injectable only in tests), Journal shows entries captured for today immediately, and clicking a date in GTK4 `GtkCalendar` queries that date's range.
  - **Test plan:** Unit and live integration tests verifying non-default dates (e.g. `2026-12-28`) show captured entries in Journal, mark overdue tasks accurately, and query the clicked calendar date.

- [ ] **P1: Android/Mobile — `DrawingBoard` save always fails with `invalid_extension` (`.excalidraw` vs `.drawing.json`)**
  - **Scope:** `mobile/shared/src/commonMain/kotlin/io/github/januszbit/brulion/mobile/BrulionMobileController.kt:1042-1057`.
  - **Problem:** `saveDrawingToVault` defaults to `"Szkic.excalidraw"`, which Blood's `drawing.save` rejects with `{"code":"invalid_extension","message":"path must end with .drawing.json: ..."}`, leaving no file saved on disk.
  - **Acceptance criteria:** Saving a drawing from `DrawingBoard` uses a `.drawing.json` path, succeeds via `drawing.save`, writes the drawing file to the vault on disk, and shows a localized confirmation notice.
  - **Test plan:** Live `:shared:desktopTest` `openDisk` test adding a stroke, calling `saveDrawingToVault()` with default arguments, asserting `drawing.save` succeeds and the `.drawing.json` file exists on disk.

- [ ] **P1: Linux GTK4 — Vim mode (`vim.feed`) never applies modified text back to the note editor**
  - **Scope:** `blood/native-shells/linux-gtk4/src/views/views_notes.c:105-140`.
  - **Problem:** `on_vim_entry_activate` executes `vim.feed` and displays the JSON response in `vim_output_lbl`, but never writes the updated `lines` back into `app->editor_buffer`; running `dd` leaves the deleted line intact in the editor.
  - **Acceptance criteria:** Executing mutating Vim commands (`dd`, `i...`, etc.) updates `app->editor_buffer` with the returned buffer lines and marks the note dirty.
  - **Test plan:** `test_gtk4_gui_e2e` activates Vim mode on a multi-line note, sends `dd`, and asserts the first line is removed from `GtkTextBuffer` and `editor_dirty` becomes true.

- [ ] **P2: Linux GTK4 — stale `lock.status -> delegate_rust_ffi` error banner reveals permanently on first navigation, and hidden `host_banner` still renders an empty amber box**
  - **Scope:** `blood/native-shells/linux-gtk4/src/brulion_gtk_controller.c`, `blood/native-shells/linux-gtk4/src/brulion_gtk_shell.c:135-143,938-942`, `blood/native-shells/linux-gtk4/src/nocny2.css:167-174`.
  - **Problem:** Startup TCB verification probes raw Blood `lock.status`, leaving `last_host_error_detail = "lock.status -> delegate_rust_ffi (fail-closed, never faked)"` populated; the first view navigation calls `brulion_shell_update_host_banner` and permanently displays that alarming banner right below `"Audited Rust FFI active"`. Even while hidden (`revealed=FALSE`), `.brulion-host-banner` CSS draws an empty bordered amber strip above the editor.
  - **Acceptance criteria:** Startup TCB verification clears `last_host_error_*` on pass; when no host error is active, `host_banner` takes 0 px height and renders no border/background.
  - **Test plan:** `test_gtk4_gui_e2e` navigates to `Journal` and `Tasks` after startup with Rust FFI attached and asserts `adw_banner_get_revealed(app->host_banner)` is `FALSE` and `gtk_widget_get_visible` / allocated height is `0`.

- [ ] **P2: Linux GTK4 — Command Palette (`Ctrl+K`) lacks a search filter, ignores `Escape`, and does not activate focused rows on `Return`**
  - **Scope:** `blood/native-shells/linux-gtk4/src/brulion_gtk_shell.c:467-527`.
  - **Problem:** `brulion_shell_open_command_palette` creates a bare `GtkWindow` with a `GtkListBox` and no search entry, no `Escape` key handler, and no `Return` activation wiring, leaving the dialog stuck open over the window and blocking shortcuts like `F11`.
  - **Acceptance criteria:** Command Palette includes a focused search filter entry, filters destinations/actions live (including Polish labels), activates the selected item on `Return`, and closes cleanly on `Escape`.
  - **Test plan:** `test_gtk4_gui_e2e` opens `Ctrl+K`, verifies `Escape` destroys `active_palette_dialog`, reopens, filters by query, and verifies `Return` navigates to the matched destination.

- [ ] **P2: Linux GTK4 — `Scan & QR` (`ScanView`) expands wider than 1280 px on `Encode QR`, pushing `Close` off-screen**
  - **Scope:** `blood/native-shells/linux-gtk4/src/views/views_aux.c:222-249,406-426`, `blood/native-shells/linux-gtk4/src/views/views_notes.c:59-72`.
  - **Problem:** Clicking `Encode QR (qr.encode)` writes the long JSON + SVG response into an unscrolled `GtkLabel` with word-only wrapping, blowing the dialog width past 1280 px and pushing the `Close` button off-screen.
  - **Acceptance criteria:** `ScanView` renders the QR matrix visually on a `GtkDrawingArea` (or wraps output inside a bounded `GtkScrolledWindow` with `PANGO_WRAP_WORD_CHAR`) while keeping the dialog width within its `660×480` bounds.
  - **Test plan:** `test_gtk4_gui_e2e` opens `ScanView`, triggers `Encode QR` with `brulion://note/Żółć.md`, and asserts dialog allocated width <= 700 px and `Close` remains visible.

- [ ] **P2: Linux GTK4 — opening the right `Inspector` pane covers the header bar and window close/action buttons**
  - **Scope:** `blood/native-shells/linux-gtk4/src/brulion_gtk_shell.c:966-967`.
  - **Problem:** `AdwOverlaySplitView` wraps `content_toolbar` (which includes `AdwHeaderBar`), so opening the Inspector overlays half of `Save` and completely hides `Focus`, `Theme`, `VIM`, and window minimize/maximize/close buttons.
  - **Acceptance criteria:** `AdwOverlaySplitView` sits inside `AdwToolbarView` below `header_bar` so header controls and window buttons always remain uncovered and clickable.
  - **Test plan:** `test_gtk4_gui_e2e` toggles Inspector open and asserts `header_bar` bounds do not intersect the inspector sidebar allocation.

- [ ] **P2: Linux GTK4 — switching locale to Polish/German leaves Settings sidebar labels, header controls, and Quit-guard dialog untranslated (and Quit-guard displays raw JSON without `Save & close`)**
  - **Scope:** `blood/native-shells/linux-gtk4/src/views/views_settings.c:178-190,350-369`, `blood/native-shells/linux-gtk4/src/brulion_gtk_shell.c:366-399,615-645`.
  - **Problem:** `brulion_views_retranslate_settings` updates only detail titles/descriptions and leaves all 20 Settings sidebar row labels, header buttons (`Save`, `Workspace`), and `Ready` cards in English. The Quit-guard dialog displays raw double-escaped JSON (`{"ok":true,"action":"window_request_close","result_json":"{\"NeedsConfirmation\":...}"}`) and lacks a `Save & close` button.
  - **Acceptance criteria:** Switching EN/PL/DE retranslates all Settings sidebar rows, header controls, and dialog strings; the Quit-guard dialog displays a human-readable localized prompt naming dirty files and offers `Save & close`, `Discard & close`, and `Keep editing`.
  - **Test plan:** `test_gtk4_gui_e2e` switches locale to `pl` and `de`, asserts sidebar row labels and header buttons are translated, and triggers Quit-guard asserting readable text (no `result_json` / `{` leakage) and working `Save & close`.

- [ ] **P2: Linux GTK4 — missing symbolic icons render red placeholder icons across Adwaita and KDE/Breeze desktops**
  - **Scope:** `blood/native-shells/linux-gtk4/src/brulion_gtk_controller.c:78-310`, `blood/native-shells/linux-gtk4/src/brulion_gtk_shell.c:909`.
  - **Problem:** Six icon names (`application-pdf-symbolic`, `emblem-synchronizing-symbolic`, `globe-symbolic`, `office-calendar-symbolic`, `tag-symbolic`, `utilities-system-monitor-symbolic`) do not exist in `adwaita-icon-theme`, and additional icons (`view-paged-symbolic`, `sidebar-show-right-symbolic`, `application-x-addon-symbolic`, `web-browser-symbolic`) render as red missing-icon placeholders under KDE Plasma/Breeze.
  - **Acceptance criteria:** All rail, header, and settings icons bundle their own symbolic SVGs (or resolve strictly from verified icon names) with zero missing-icon placeholders on both GNOME/Adwaita and KDE/Breeze.
  - **Test plan:** Unit/GUI test checking `gtk_icon_theme_has_icon` for every destination, aux view, settings section, and header button against the app's bundled icon search path.

- [ ] **P2: Android/Mobile — unescaped JSON interpolation in `Pdf` and `WebViewer` allows parameter injection and malformed payloads**
  - **Scope:** `mobile/shared/src/commonMain/kotlin/io/github/januszbit/brulion/mobile/BrulionDestinationViews.kt:150-153,165`.
  - **Problem:** `state.pdfViewerPath` and `state.webViewerUrl` are interpolated directly into JSON strings without escaping, so quotes inject extra JSON keys (`{"path":"foo","page":999,...,"page":1}`) or trigger `invalid_params: Malformed JSON params payload`.
  - **Acceptance criteria:** Both host command payloads properly JSON-escape all user input (via controller helpers / `escapeJson`).
  - **Test plan:** `:shared:desktopTest` verifying paths/URLs containing `"`, `\`, and Polish diacritics produce valid single-field JSON payloads with no injected keys.

- [ ] **P2: Android APK / `MainActivity` — missing launcher icon, `OpenDocument` picker validates without importing bytes, and emptying vault re-seeds sample notes**
  - **Scope:** `mobile/androidApp/src/main/AndroidManifest.xml:7-11`, `mobile/androidApp/src/main/kotlin/io/github/januszbit/brulion/mobile/app/MainActivity.kt:80-110`.
  - **Problem:** `aapt2 dump badging` reports `icon=''` (no `android:icon` / mipmap resources); `handlePickedDocument` only sets a `"Validated ..."` status message without copying the selected document stream into `vaultDir`; `if (eng.listPages().isEmpty()) eng.seedSampleNotebook()` recreates sample notes whenever a user deletes their last note and restarts.
  - **Acceptance criteria:** APK defines `android:icon`/`android:roundIcon` using Brulion's icon; `handlePickedDocument` copies validated document streams into the vault path atomically; sample seeding runs only once on fresh install (tracked in `SharedPreferences`).
  - **Test plan:** `aapt2 dump badging` asserts non-empty `icon`; unit tests for `handlePickedDocument` import helper and one-time seed preference flag.

- [ ] **P3: Android/Mobile — Tablet rail clips Polish labels (`Ws...`, `Tagi`), `Settings -> Reminders` injects hardcoded demo reminder, and Blood core reports stale `v0.55.0` with raw debug strings**
  - **Scope:** `mobile/shared/src/commonMain/kotlin/io/github/januszbit/brulion/mobile/BrulionMobileApp.kt`, `BrulionSettingsViews.kt:150,175`, `BrulionMobileController.kt:991-996`, `blood/cabi/`.
  - **Problem:** At `1024×768` in Polish, `Wszystkie strony` clips to `Ws...` and `Tagi` clips at the bottom of the tablet rail; `Settings -> Reminders` button calls `reconcileSampleReminders()` with a hardcoded `"Spotkanie w Łodzi"` demo item; `libbrulion_blood` reports `v0.55.0` inside `v0.58.0`, and Polish UI surfaces developer strings (`FLAG_SECURE=true`, `keys=0`, `delegate_rust_ffi`).
  - **Acceptance criteria:** Tablet rail handles long Polish/German labels without clipping; Reminders reconciles real vault reminders; `libbrulion_blood` version matches release version (`0.58.0+`); end-user copy avoids raw developer flags.
  - **Test plan:** `:shared:desktopTest` verifying non-demo reminder reconciliation, version string match against `rust/Cargo.toml`, and Tablet PL/DE screenshot layout bounds.

- [ ] **P3: Linux GTK4 — `tasks.add` hardcodes `pageId: "Welcome.md"` and `on_tree_row_activated` truncates notes larger than 8192 bytes**
  - **Scope:** `blood/native-shells/linux-gtk4/src/views/views_notes.c:180`, `blood/native-shells/linux-gtk4/src/brulion_gtk_shell.c:167-170`.
  - **Problem:** Adding a task always targets `"Welcome.md"` (failing when switched to another vault or if `Welcome.md` is renamed/deleted), and reading a page copies content into a fixed `char body[8192]` buffer.
  - **Acceptance criteria:** `tasks.add` targets the active note (or today's journal when none is active), and `on_tree_row_activated` dynamically allocates the decoded content buffer so notes > 8 KB load intact.
  - **Test plan:** `test_gtk4_gui_e2e` creates a > 12 KB Polish note, opens it via the page tree asserting full length preservation, and adds a task in a vault without `Welcome.md`.

