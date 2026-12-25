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
* Begun, not finished: `feat/extension-reactions`.
* Open questions to the owner, no items:
  * #910 made Agents answer through ACP agents only, and the chat pane went the same way, while
    Settings → AI and the user guide still promise answers of the provider set up there.
  * The ticks of a day whose journal page is encrypted stand readable in `.brulion/habits.json`
    (#1049; `docs/SYNTAX.md` and the guide say so): is that right, or should they wait for the
    unlock?
  * On a touch screen no field of an extension's form takes the focus by itself, so that the
    keyboard does not cover the form (#1055, `fieldFocusWanted` in `useViewport.ts`): keep it so?
  * Home on Android saves a half-typed title too, which renames the file (#1057): keep it so?

- [ ] **P1: canvas — a change of a board is lost without a word, and a save deletes what another device added**
  - **Scope:** `web/src/views/CanvasView.tsx`, `loadCanvas` and `saveCanvas` in `web/src/store/appStore.ts`, `canvas.read` and `canvas.save` (`read_canvas_document`, `save_canvas_document`) in `rust/crates/brulion-app-shell/src/workspace_tools.rs`, `protocol.rs`, `shell.rs` and the generated RPC types, `docs/guide/{en,pl,de}/` on boards. After #1063.
  - **Problem:** (1) Shown in the running desktop app (0.54.0): add a card, open the journal, open the board again: the card is gone, the file was never touched, nothing was asked. Quitting, another board and another notebook lose it the same way. The board lives in the `history` state of the view (`CanvasView.tsx:446`) until "Save" is pressed. The guide promises the opposite: "the board is saved by itself a moment after each change; when another device or Obsidian changes it while it is open, both versions are merged card by card". (2) Read in the code: `canvas.save` says nothing of the version it was read from, and `save_canvas_document` keeps only the cards it is given, so a board that was open while a sync or Obsidian added a card deletes that card with the next save. Nothing reads an open board again after `vault.changed`. (3) A file that does not parse at the moment of the save (half synced, conflict marks) counts as an empty one (`read_canvas(&raw).ok()`) and is replaced.
  - **Acceptance criteria:** what the guide promises: a change is in the file a moment later, and at once when another view, board, notebook, the lock or a quit comes; a save that is refused is said and keeps the board, and leaving asks (`unsavedDrafts` of #1063). A board changed outside is merged card by card with what is open (`brulion_canvas::merge`, base = what was read), while a card is being typed too, and undo still works; a file that cannot be parsed is not overwritten and the board says why. Untouched parts of the file stay byte for byte. The desktop app, the phone and the browser edition alike.
  - **Test plan:** Rust: a save with an old base (a card added, moved, deleted, edited on each side), a file cut in half, CRLF and unknown fields. Vitest: a change and each way of leaving, a refused save, an outside change while a card is typed (Polish text), undo after a merge. `tests/desktop`: a card added, the journal, back; a quit and a start; a card added to the file by another program while the board is open.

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
  - **Problem:** reproduced by two models over `MemFs` and with `brulion-cli` (#1064): with `Dom.mdenc` in place, following `[[Dom]]` makes an empty `Dom.md`, and later links lead there; `page.create` with the title `2026-12-24` in the journal's folder makes the day's plain page. What is written there next stands in plain text.
  - **Acceptance criteria:** the encrypted page is the page of that name: links open it, creating it answers that it exists, nothing plain is written beside it.
  - **Test plan:** Rust over `MemFs`: each caller with an encrypted page of the name, in another case of the letters, in NFD and with the older ending `.encrypted`; `tests/desktop`: a link to an encrypted page clicked, the folder read from the disk.

- [ ] **P1: scanner — the saved PDF is neither straightened nor in the chosen look** *(proposed by PR #1071, 2026-12-24)*
  - **Scope:** `handleSavePdf` and `renderPageClientCanvas` in `web/src/views/m10a/scan/ScanView.tsx`.
  - **Problem:** `handleSavePdf` (`web/src/views/m10a/scan/ScanView.tsx:711`) saves `renderPageClientCanvas(pg, true)` (line `718`), which crops only to the axis-aligned bounding box of `quad` (lines `198-203`) and applies `ctx.filter = lookFilter(page)` (line `222`) instead of calling `docscanProcessPage` (line `257`, used only for thumbnails). Verified in the real desktop app during #1071: a skewed sheet saved in **Black and white** produced a colour JPEG with desk corners visible.
  - **Acceptance criteria:** the PDF's page is perspective-corrected and in the chosen look, brightness, and contrast on desktop and Android; the browser edition does the same or states honestly what it cannot.
  - **Test plan:** a desktop test (`tests/desktop/scanner-photo.test.mjs`) that saves a skewed, coloured sheet in **Black and white** and checks the saved PDF's JPEG: paper at all four corners and grey pixels only.

- [ ] **P1: agents — a message being written in the chat side pane is lost when the pane is closed**
  - **Scope:** `draft` in `web/src/shell/ChatSidePane.tsx`, `renderLazyModal` for it in `web/src/shell/AppShell.tsx`. After #1065, which has the place for such texts (`useTypedDrafts.ts`).
  - **Problem:** read in the code by two models (#1065): the pane is there only while it is open and its text is its own state, so closing it drops what was typed without a question; one field serves all the threads of the pane.
  - **Acceptance criteria:** each thread's unsent text stays over closing and opening the pane, is the same text as in Agents, and a quit names it once.
  - **Test plan:** Vitest: type, close, open; two threads; the question before a quit. `tests/desktop`: a Polish message, Esc, opened again.

- [ ] **P1: agents — the dialog that hands a task to another agent throws the typed task away without asking**
  - **Scope:** `handleClose` in `web/src/views/AcpDelegateModal.tsx`, `/delegate` in `web/src/views/AgentsView.tsx`. After #1065.
  - **Problem:** read in the code by two models (#1065): Esc, Android's Back, "Close" and "Cancel" drop the typed task at once; `/delegate …` has emptied the composer by then, so a long task written there is gone with the dialog.
  - **Acceptance criteria:** the dialog asks before it lets go of a typed task (`useDiscardConfirm`), or the task goes back to its composer; an empty one closes at once.
  - **Test plan:** Vitest: Escape and Back with a typed task, with an empty one, and after `/delegate`; `tests/desktop`: `/delegate` with a Polish task, Esc.

- [ ] **P1: drawings — on the drawing board a stroke lands elsewhere than the pointer, and is saved squashed**
  - **Scope:** `toCanvasPoint`, the pan in `handlePointerMove`, `startScaleHandle` and `startRotateHandle` in `web/src/shell/DrawingBoardModal.tsx`; `toLocalPoint` in `web/src/views/DrawingBoard.tsx` once it is zoomed or panned. After #1068.
  - **Problem:** found in the running app while #1068 was made; older than it. The pointer is counted as if the drawing were stretched over the whole canvas, but its `viewBox` is fitted into it and centred. Measured twice: what is drawn goes into the file with 85 % of its height at 1200×800, 82 % at 1028×749 and 43 % at 412×915, and lies up to 25 and 89 px off the pointer, and the handles of a selection cannot be taken where they are drawn.
  - **Acceptance criteria:** at every window size, zoom and pan a stroke, a drag of a selection and of its handles stay under the pointer, and what is saved has the proportions of what was drawn; the paper and the backdrop cover the canvas as before. Drawings that are there already do not change.
  - **Test plan:** Vitest on the mapping with a canvas taller and one wider than the drawing (`getScreenCTM` given); `tests/desktop`: strokes at 412×915 and 1024×656, their points in the file against the pointer's, a handle dragged; before and after pictures at both widths.

- [ ] **P1: drawings — a sketch made in a Canvas is saved nearly invisible, and the board hides its selection bar and what it cannot draw**
  - **Scope:** `web/src/views/DrawingBoard.tsx`, `web/src/shell/DrawingBoardModal.tsx`, `web/src/views/m10a/ink/InkControls.tsx`, `docs/guide/{en,pl,de}/` on drawings. After #1033, #1057 and #1063.
  - **Problem:** read in the code unless it says otherwise. (1) The sketch (Canvas → Sketch) keeps an opacity from 0 to 1 and sends it as it is (`handleSaveToVault`); `drawing.save` takes whole percent (`opacity: Option<i32>`) and holds it at 5 at least (`editor_extras.rs`). So a plain stroke, `1`, is saved at 5%, and one of the highlighter, `0.4`, makes the save fail. The big board converts (`toProtocolOpacity`). (2) Seen in the app: at desktop width the bar over a selection (group, order, duplicate, delete) lies above the canvas, cut off and out of reach; `.ink-selbar` is absolute and never gets a place (`InkControls.tsx:616`). (3) The board has no case for a diamond and a picture (`DrawingBoardModal.tsx:328`): they stay in the file and nothing says that they are there. (4) The guide promises a picture view with "Edit drawing" and "Show as text"; the app has neither and opens the board.
  - **Acceptance criteria:** a sketch looks after saving and opening again as it was drawn, the highlighter too; the selection bar is whole inside the window at desktop and phone width; a diamond is drawn, a picture is drawn or has a frame that says what it is; the guide says what the app does.
  - **Test plan:** Vitest: what the sketch sends for a pen, a shape and a highlighter; the bar's place at the edges; an element of each kind. `tests/desktop`: a sketch in a Canvas, the file's opacity read, opened again; `layoutHealth` with a selection.

- [ ] **P2: a day whose journal page is encrypted gets a second, plain page**
  - **Scope:** `ensure_journal` and `journal_file_for` in `rust/crates/brulion-notebook/src/journals.rs` and their callers (`planning.rs:1114`, `gym.rs:272`, `shell.rs:1759`, `notebookhost.rs:988`, quick capture). After #1040.
  - **Problem:** found in review of #1045, seen in the desktop app: with `journals/2026-12-23.mdenc` in place, a set logged from the sidebar makes `journals/2026-12-23.md` beside it and says that all went well. `ensure_journal` looks for the plain file only, so every writer of the journal does the same, and what the user adds to a day they encrypted stands in plain text.
  - **Acceptance criteria:** a day that is encrypted takes what is added when it is unlocked, and the answer names the lock when it is not; no plain page appears beside it; nothing typed is lost.
  - **Test plan:** Rust over `MemFs`: each writer with an encrypted day, locked and unlocked; `tests/desktop`: quick capture into such a day, the folder read from the disk.

- [ ] **P2: habits — a habit of a page's properties is not in the view, and a later edit of the note is not always followed**
  - **Scope:** the habits part of `rust/crates/brulion-app-shell/src/study.rs` (`discover_markdown_habits`, `load_merged_habits`, `schedule_chosen_in_form`), `docs/SYNTAX.md` "Habits". After #1049 and #1062.
  - **Problem:** found in the independent review of #1027, read again in the code of #1049. (1) A habit of the frontmatter (`habit:`) is not found by the view (`discover_markdown_habits` begins after `skip_frontmatter`); `brulion-cli habit list` has it. (2) Where a schedule comes from is worked out at every look and written at a tick or a change in the view only. A note edited twice between two of them can look like a choice made in the form, and is then not followed until the same schedule is chosen there.
  - **Acceptance criteria:** the view and `brulion-cli habit list` give the same names, checks and rates for the notes of `docs/SYNTAX.md` and the guide in three languages, page habits among them; an edit of `habit::` in the note is followed whenever no other schedule was chosen in the form since.
  - **Test plan:** Rust: the examples of the reference and the guide answered by both; two edits of the note without a tick between them, after an update and after a choice in the form.

- [ ] **P3: small faults found in the independent reviews of 2026-12-23**
  - **Scope:** one line each; every point stands by itself and can be its own pull request.
  - **Problem:** each was seen in a scratch test, in the running app or in the code; most are older than the pull request they were found in.
    - Drawings (#1033): an SVG drawing with more than 500,000 points is saved although it cannot be opened again (`drawing_file` in `editor_extras.rs` reads back the Excalidraw formats only; `drawingfile::reads_back` knows the limits). An import that fails while it writes says that the file could not be read (`web/src/shell/drawingErrors.ts`). The text of a damaged `.excalidraw.md` can no longer be opened as a note.
    - Outline (#1046): Tab below `10. A` that is itself indented by spaces gives a child other Markdown readers do not see as one (`child_indent` in `blockdocument.rs`); renumbering `10.` to `1.` leaves the item's wrapped lines a column further in; a code fence that is never closed inside an item takes in the blocks moved behind it.
    - Graph (#1027): the query `tag:name` hides the node of the tag itself (`node_matches_graph_query` looks for ids with `tag:`, the index writes `#name`).
    - Pages: undo and redo have no error handling (`PageView.tsx`), so one that fails says nothing.
    - Pages: the word count comes about 0.1 s after the text; in a window of 1200×800 with the side
      panel open it takes another line of the toolbar and pushes the text 41 px down. Keeping room for
      it is a choice of look: ask the owner.
    - Gym (#1039): tidying a set drops the weight of `MC+10 kg 3×60 s` and of `32 kg 40 m`; the
      steppers of "Today" have no guard against a second press while the first is on its way.
    - Agents (#1058): an approval answered from the phone or the command line stays in the thread's
      view until the turn ends: no event tells of it.
    - Agents (#1057): an agent stopped while another notebook is open leaves its last words out of
      its thread, with a line in the log only (`keep_ended_acp_session` in `remote_threads.rs`,
      `AcpMirror::Pending`).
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

- [ ] **P2: blocks — a task being typed with its marker is cut in the wrong place, and an empty task without a blank loses its marker**
  - **Scope:** `SplitBlock`, `paste_markdown` and `put_typed` in `rust/crates/brulion-app-shell/src/editor.rs`, `handleSplitBlock` and `runVimKey` in `web/src/shell/BlockOutliner.tsx`. After #1057.
  - **Problem:** found in the review of #1040 with tests of the shell and of the window; older than it. (1) Type "TODO kup mleko", put the caret after "kup" and press Enter: the window saves the text and sends the place counted in what was typed, the shell counts from after the marker, so the note gets `- TODO kup mlek` and `- TODO o`. A paste there lands the same number of letters too far. (2) An empty task whose line has no blank at its end (`- [ ]`, trimmed by another editor, or "TODO" and Esc in Vim mode) turns into plain text once something is typed into it: `- [ ]kup mleko`. (3) A text typed as list source ("- [ ] kup" in a paragraph) that is saved again once the shell no longer knows the first save (the note opened anew) is still doubled in a note with CRLF when it has several lines, and when the shell changed its number.
  - **Acceptance criteria:** Enter and a paste cut the text where the caret is, with every marker; an empty task stays a task; a text saved twice is in the note once in these cases too.
  - **Test plan:** Rust: the split and the paste at each place of "TODO kup mleko" and "[ ] kup mleko", an empty task of every marker without a blank, the CRLF and the numbered case; Vitest: what the window sends; `tests/desktop`: Enter in the middle of a task just typed, and a click into `- [ ]`.

- [ ] **P2: blocks — after a refused save a block's text can land in a new block, with a message that is not true**
  - **Scope:** the base text of an open block in `web/src/shell/BlockOutliner.tsx` (`draftBasesRef`, set before the save is answered), compared with `web/src/shell/typedField.ts`; the cells of `web/src/views/BasesView.tsx`, `web/src/shell/InlineRichBlock.tsx`, `web/src/shell/RichPageBlocks.tsx`. After #1057, which mended it for the typed fields. Older than it.
  - **Problem:** reproduced in the last check of #1057. A block takes a text for saved as soon as it is sent. Leave the app with Home, let that save fail, type on and leave again: the second save is compared with a text the note never had, so what was typed goes into a new block below, and a message says that the block was changed in the file. Nothing is lost, but the note has a block nobody made. In a table's cell and in the two rich views the second save waits instead until the first is answered.
  - **Acceptance criteria:** after a save that fails, the next one carries the whole text and lands in the same block; a change from outside between the two is still told and nothing of it is written over.
  - **Test plan:** Vitest: two saves, the first refused or never answered, with and without a change of the note between them, for the block, the cell and both rich views; `tests/desktop`: the file made read-only for the first save.

- [ ] **P2: blocks — letters typed right after a Backspace that joins two blocks are lost**
  - **Scope:** `handleMergePrevious` in `web/src/shell/BlockOutliner.tsx`, the draft of `web/src/shell/BlockItem.tsx`. After #1057.
  - **Problem:** found in the review of #1040 in the desktop app, in builds with and without it, and again in 3 of 3 runs of a build with #1057. In a note of about 1500 blocks: End, Enter, type "kot", Home, Backspace, then "quw" 30 ms apart: the note has `- pierwszykot` or `- pierwszyuwkot` instead of `- pierwszyquwkot`. What is typed before the answer to the join goes into the block that the join takes away. Letters typed slowly are kept. Nothing tells of the loss. (The same after Tab is mended by #1057: 4 of 4 runs kept every letter; it has no test in the running app.)
  - **Acceptance criteria:** what is typed while a save, an indent or a join is under way is in the note, once and in its place.
  - **Test plan:** Vitest: a transport that answers late, letters typed before the answer, for Tab and for the join, with and without a marker; `tests/desktop`: both cases in a note of 1500 blocks.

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

- [ ] **P3: the clean-up offers the files of a canvas it cannot read**
  - **Scope:** `index_text_of_file` in `rust/crates/brulion-canvas/src/indextext.rs`, `scan_vault_cleanup` in `rust/crates/brulion-app-shell/src/lifecycle.rs`, `docs/UI.md` "Cleaning up". After #1053.
  - **Problem:** left by #1053, read in the code. (1) A canvas that does not read as one (half synced, with conflict marks, over 10,000 nodes) gives the index an empty text (`unwrap_or_default`), and the scan does not say so: pictures and notes that only this canvas uses are offered for the trash. (2) A group's label goes into that text as it is, so a label of three backticks opens a code block that hides the links of the cards after it.
  - **Acceptance criteria:** while a canvas cannot be read, what its text names is not offered and the clean-up says which file it could not read; a label changes no other card's links; a real orphan is still offered.
  - **Test plan:** Rust: a canvas cut in the middle, one with conflict marks, one over the limit, a group named with three backticks before a card with a link; the scan and the backlinks of each.

- [ ] **P3: encrypted notes — small things left after #1040**
  - **Scope:** `web/src/shell/{BlockOutliner,BlockItem}.tsx`, `navigate`, `openInSplitPane` and `pushToSidebarStack` in `web/src/store/appStore.ts`, `rust/crates/brulion-app-shell/src/shell.rs`.
  - **Problem:** (1) Letters typed in the few milliseconds between Enter and an answer that finds the time over are dropped without a word (seen in a test). (2) `spell.suggest` keeps its corrections of single words over a lock, and a Vim command line half typed in an encrypted note stays after it (read in the code). (3) An encrypted note opened in the moment of the lock can be on the screen after it: the answer of `page.read` is shown without a look at the keys (`lockOrder`; read in the code).
  - **Acceptance criteria:** nothing typed is dropped without a word; nothing made of an encrypted note's text is left after the lock.
  - **Test plan:** Vitest: Enter, letters, an answer with `locked: true`; the answer of `page.read` after the lock, in the page, the split pane and the side panel; Rust: the two texts after a lock.

- [ ] **P2: memory — reduce Linux and NixOS RAM usage to match Windows (glibc arenas & trim, WebKitGTK cache/pressure, idle dictionary release)**
  - **Scope:** `src-tauri/src/{process_memory,webview_memory,main,lib,tray,backend}.rs`, `rust/crates/brulion-app-shell/src/{spell_writing,shell}.rs`, `nix/packages/{tauri,ci-app-wrap}.nix`, `docs/{TAURI,PERFORMANCE}.md`.
  - **Problem:** On Linux and NixOS Brulion holds far more resident memory than on Windows for the same notebook, both while active and while hidden in the system tray (`--hidden` autostart). Four causes verified in the code: (1) glibc's default `8 × nproc` arenas fragment RSS across Rust, Tokio, GTK, WebKitGTK and GStreamer threads, and neither `main.rs` nor `nix/packages/{tauri,ci-app-wrap}.nix` sets a default `MALLOC_ARENA_MAX`; (2) `malloc_trim(0)` (`docs/ARCHITECTURE.md` "Process memory") was never ported to `src-tauri/`, so glibc retains freed heap pages after startup indexing, notebook switches and hiding to the tray; (3) `src-tauri` leaves WebKitGTK on its default `CacheModel::WebBrowser` with back/forward page cache enabled, no memory-pressure policy, and never clears WebKitGTK caches when hiding to the tray; (4) `DictionarySlot::Loaded` in `rust/crates/brulion-app-shell/src/spell_writing.rs:50-57` drops its `SpellDictionary` path on load, so parsed Hunspell dictionaries (`pl_PL`, `de_DE`, `en_US`) stay pinned in RAM forever even when disabled, switched away from, or hidden in the tray.
  - **Acceptance criteria:** Linux/NixOS builds default `MALLOC_ARENA_MAX=2` (respecting any user override) and run throttled background `malloc_trim(0)` after indexing, vault switches and tray hide; WebKitGTK uses `CacheModel::DocumentViewer`, disables the back/forward page cache, configures safe memory-pressure release (without premature `ExceededMemoryLimit` kills), and clears caches on hide-to-tray/vault switch; Hunspell dictionaries unload back to `OnDisk` when disabled/unused or during idle/tray memory release and reload seamlessly on the next check (including Polish diacritics `ąćęłńóśźż`); no forbidden Nix compiler flags (`docs/DECISIONS.md` PR #55) and no regression in audio/video, spellcheck, or `webview_recovery`.
  - **Test plan:** Rust unit tests (failing before fix) for `process_memory` (env default + override, `malloc_trim` wrapper, `/proc` `smaps_rollup` parser), `webview_memory` policy/settings, and `SpellState::release_memory` / `AppShell::release_idle_memory` (unload + transparent reload with Polish text, language switch/disable eviction); `src-tauri/` & `rust/` fmt/clippy/test; Nix syntax/format check; document Linux RSS/PSS diagnostics and behavior in `docs/TAURI.md` and `docs/PERFORMANCE.md`.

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

- [ ] **P2: extensions — reactions (`brulion.on`) never run**
  - **Scope:** `src-tauri/src/{extensions_vm,backend}.rs`, `rust/crates/brulion-app-shell/src/ext_overlay.rs` for the browser, `rust/crates/brulion-extensions/src/events.rs`, the reactions in `rust/crates/brulion-app-extensions/src/workspace_extensions.rs`.
  - **Problem:** the app registers and counts them (`extensions_vm.rs:3845`) and calls none: `run_hook` has no caller in `src-tauri`, `src-wasm` and `brulion-app-shell`, only in `brulion-cli extension run --hook`. A page that listens to all eight events heard nothing after a block typed (`"save"`, `"change"`), a task ticked (`"task"`), a change by another program, several changes of view (`"route"`) and the end of a timer. `"journal"`, `"open"` and `"day"`: read in the code. So the examples of "Hooks" (an index page kept in step, a line in the journal for each task done) do nothing.
  - **Acceptance criteria:** every event of the table in `docs/EXTENSIONS.md` "Hooks" comes with its fields and origin; an extension never hears its own write, a chain ends after four rounds, a reaction that fails three times is taken off and the console says so; none runs in a locked app, in Restricted Mode, or for an extension that is off or not approved; typing never waits for one, and a notebook without reactions costs nothing more. In the browser WASM plugins get them too, or the reference says that they do not.
  - **Test plan:** Rust over `MemFs`: each event, no echo, two extensions answering each other, a failing one, a burst of 200 tasks; `tests/desktop`: an approved page writes a line for each event, read from the file.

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
