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
  Merged so far: the per-device store (#1011). Found while they were fixed and reviewed: a note
  rewritten by another program is overwritten with its old text (P0, #1016), and the two items
  marked "found in review", whose cause is read in the code at `72f12dc6d`.
  Not tried in it, so round 3 begins with them: a calendar day picked while the notebook still
  loads, the toasts of sync conflicts, the context menu of a calendar event (needs CalDAV), the
  picture occlusion and annotation editors, a question asked by a notebook's own extension, and
  the windows of the phone's second pass at 360×800 and 844×390.
* Open question to the owner, no item: #910 made Agents answer through ACP agents only, and the chat
  pane went the same way, while Settings → AI and the user guide still promise answers of the
  provider set up there.

- [ ] **P1: the outliner drops typed or pasted text — Vim o/O/p/dd, plain-text Markdown lists, and the first letters after Ctrl+J**
  - **Scope:** `web/src/shell/{BlockOutliner,BlockItem}.tsx`, `web/src/shell/htmlPaste.ts`, `web/src/views/JournalView.tsx`.
  - **Problem:** Vim's `o`/`O`/`p` focus the hidden title block and lose what is typed, `dd` only empties the block; a list with `text/plain` alone is written as `- - …` and changes shape on the next start; `Ctrl+J` and "Start writing" after the introduction focus a button that takes no letters.
  - **Acceptance criteria:** every typed character is kept; the note on the disk reads back as it was shown; `dd` deletes the block.
  - **Test plan:** Vitest with a block list without the title; pastes from `text/plain`; `tests/desktop` reading the file before and after a restart.

- [ ] **P1: unsaved work is thrown away without a question — the drawing dialog, a new calendar event, the AI report, comments and PDF notes**
  - **Scope:** `web/src/shell/{DrawingBoardModal,ShellAiReportDialog,Inspector}.tsx`, `web/src/views/{CalendarView,PdfViewer}.tsx`, `.claude/rules/design.md`.
  - **Problem:** `Esc`, the scrim, the close button and Back drop typed or drawn work at once (`DrawingBoardModal.tsx:1376,1800` ignore `dirty`).
  - **Acceptance criteria:** a dialog with work in it asks first; a field that is part of a view keeps its draft; a form with only a one-line name closes as now.
  - **Test plan:** Vitest for each surface and each way to close it; `tests/desktop` with a drawn stroke at desktop and phone width.

- [ ] **P1: writing help — the preset buttons cannot be clicked, and the preset and target language are dropped when an instruction is given**
  - **Scope:** `web/src/shell/WritingDialog.tsx`, `.writing-dialog__*` in `web/src/styles/editor-outliner.css`, `runWritingAssistant` in `web/src/store/appStore.ts`, `src-tauri/src/ai.rs`.
  - **Problem:** (1) `.writing-dialog__presets` (`editor-outliner.css:746`) is one row that scrolls: on Linux the scrollbar lies over the 27 px buttons and takes the click, "Translate" is cut in pl and de, and at 412 px the labels run over each other. (2) `appStore.ts:9922` and `ai.rs:1262` use the instruction instead of the preset, so "Translate" to German with "use a formal tone" never mentions German. (3) After an error the focus goes to the retry button while it is still disabled and is lost (`WritingDialog.tsx:107`). (4) `Esc` throws the typed instruction away without a question.
  - **Acceptance criteria:** the presets wrap and each one can be clicked at every width in en, pl and de; preset, language and instruction all reach the model; the focus is on the retry button after an error; typed work follows the rule of the item above.
  - **Test plan:** Rust and Vitest tests of the instruction sent; `tests/desktop` against a loopback OpenAI-compatible server: a click on each preset, preset with instruction, an error, `Esc`.

- [ ] **P1: an open field writes its old text over a change made by another program — table cells, the Source editor, properties and the title**
  - **Scope:** `web/src/shell/{InteractiveTableBlock,TypedPropertyRow}.tsx`, `web/src/views/{PageView,JournalDaySource}.tsx`, `TableOp` in `rust/crates/brulion-app-shell/src/{protocol,editor_views_m6b}.rs`.
  - **Problem:** found in review of #1016, which mends the same mistake in the outliner's blocks. (1) A table cell or the formula bar that is only focused compares its draft with the live table when it is left (`InteractiveTableBlock.tsx:202`): a cell changed meanwhile by a sync is set back to the old value although nothing was typed, at any later time and without a word. A typed value goes to the row number (`TableOp::SetCell` carries no value it was made from), so after a row was added above it lands in another row. (2) The Source editor (`PageView.tsx:1374`, `JournalDaySource.tsx:174`) takes the new text as its base before the text field shows it: a key pressed in that moment saves the old text plus one letter over the new note, and the shell finds no conflict. (3) A property's value or key (`TypedPropertyRow.tsx:205,253`) and the page title (`PageView.tsx:1962`) are compared with the live value on blur, before the draft has followed it.
  - **Acceptance criteria:** a field nothing was typed into never writes; a typed value is weighed against the value it was made from, and on a difference both are kept or the user is told; a cell edit never lands in another row.
  - **Test plan:** Vitest per field: change from outside while focused, then blur, `Tab`, `Enter` and closing the view, in the first moment and later (see `BlockItemOutsideChange.test.tsx`); Rust tests of `SetCell` with a changed cell and a moved row; `tests/desktop`: focus a cell, rewrite the file, leave the cell, read the file.

- [ ] **P1: a drawing file that cannot be read opens as an empty board, and saving it overwrites the original**
  - **Scope:** `web/src/shell/DrawingBoardModal.tsx`, `readDrawing` in `web/src/store/appStore.ts`, `save_drawing_scene` in `rust/crates/brulion-app-shell/src/editor_extras.rs`, `web/src/i18n`. After #1012, which works in the same dialog.
  - **Problem:** found in review of #1012. `drawing.read` answers a damaged, cut off or too large file with an error; the board swallows it (`DrawingBoardModal.tsx:534`), stays empty and keeps the file's path, so one stroke and "Save" replace the original. `save_drawing_scene` reads the old file with `.ok()` and writes over one it could not read.
  - **Acceptance criteria:** the board says that the file cannot be read and offers no save over it (saving under another name is fine); the shell refuses to overwrite a drawing it cannot read, unless told to; the file's bytes stay.
  - **Test plan:** Rust: save over a damaged `.svg` and `.excalidraw`, the bytes unchanged; Vitest: a failed read; `tests/desktop`: a cut off drawing opened from a note.

- [ ] **P2: conflicts and replace in the whole notebook — "Keep both" puts a YAML header into the text, replace has no question and no undo, and a conflict that appears later is not announced**
  - **Scope:** `rust/crates/brulion-app-shell/src/{workspace_tools,conflict_host}.rs`, the replace payloads in `protocol.rs`, `web/src/shell/GlobalReplaceModal.tsx`, the `vault.changed` case of `web/src/store/appStore.ts`.
  - **Problem:** (1) `merge_both_versions` (`workspace_tools.rs:1189`) joins the two files with `---`, the remote one with its front matter, so its properties become text in the middle of the note. (2) `GlobalReplaceModal.tsx:117` rewrites every ticked note at one press; `docs/UI.md` ("Replace in the whole notebook": Applying, Undo) promises a question with the counts, an Undo in the toast that restores only files still holding what was written, and the refusal of files changed since the preview. (3) `vault.changed` refreshes the core data but not the conflicts (`appStore.ts:3654`): a `*.sync-conflict-*` file written by Syncthing while the app runs shows neither in the banner nor in the notifications.
  - **Acceptance criteria:** one front matter with the properties of both, then both texts, and nothing lost; replace asks, can be undone, and names the files it left alone; a new conflict copy is announced without a sync.
  - **Test plan:** Rust tests for front matter on both, one or no side, CRLF, BOM and property clashes; replace, undo and a file changed in between; `tests/desktop`: write a conflict copy, wait for the banner.

- [ ] **P2: extensions in the desktop app — commands that do not exist, `brulion.ai` refused, "Run this version" leaves it off, live extensions stale, palette without the notebook's own**
  - **Scope:** `rust/crates/brulion-app-shell/src/{views,extensions_m9b}.rs`, `src-tauri/src/{extensions_vm,ipc_server}.rs`, `web/src/views/ExtensionsView.tsx`, `web/src/shell/{ShellExtensionApproval,CommandPalette}.tsx`, the extension part of `web/src/store/appStore.ts`.
  - **Problem:** (1) `builtin_commands` (`views.rs:1609`) lists ids no plugin registers (`records`, `extract-tasks`, `check-today`, `deck-stats` …): each button answers `no command …`. (2) `resolve_suspended_call` (`extensions_vm.rs:4075`) knows `choose`, `ask` and `form` but not `ai`, which `brulion-cli` serves (`commands/extensions.rs:825`). (3) `ShellExtensionApproval.tsx:161` approves without switching on, though the button says "Run this version". (4) An open Extensions page does not see `app load` / `app unload`, and the switch of such a row answers "Extension not found". (5) Commands and labelled views of approved Luau extensions never reach the command palette (`docs/EXTENSIONS.md`). (6) Read in the code only: `loadExtensionContributions` (`appStore.ts:7334`) has no guard, so a late answer can bring one notebook's items into the next.
  - **Acceptance criteria:** every command offered runs; `brulion.ai` answers through the AI of Settings → AI, with the permission and a clean error without one; an approved version runs; the page follows live extensions; the palette offers and runs both kinds.
  - **Test plan:** a Rust test that runs every listed command; one with a loopback AI server; `tests/desktop`: approve, run from the palette, `app load` with the page open.

- [ ] **P2: Tasks — the detail card opens under the whole list, the dependency dialog loses its footer, and dependencies are not shown**
  - **Scope:** `web/src/views/TasksView.tsx`, `web/src/shell/TaskDependencyDialog.tsx`, their CSS in `views-polish.css`, `editor-outliner.css` and `app.css`, `TaskItem` in `rust/crates/brulion-app-shell/src/{protocol,planning}.rs`, `web/src/i18n`.
  - **Problem:** (1) With both side panes at 1200×800 the list column is narrower than 760 px, so the card goes below the list (`views-polish.css:282`), thousands of pixels down: a click seems to do nothing. (2) From three blockers on, "Done" lies outside the window: the plain `div` at `TaskDependencyDialog.tsx:176` breaks the flex column, so the list never scrolls. (3) `docs/SYNTAX.md` "Dependencies" promises the `⛔` chip, "Missing dependency" and "Dependency cycle" in Tasks; `TaskItem` carries none of them. (4) The dialog says "Saved in the note as after::" while it writes `🆔` / `⛔`, and "An ID will be added" stays once the ID is there. (5) The filter chips are cut at the right edge and the counter wraps into a second line (pl, de).
  - **Acceptance criteria:** after a click the card is in view at every width; the footer stays with ten blockers; blocked, missing and cyclic dependencies are shown and are right after a change; the text says what is written.
  - **Test plan:** Rust tests for blocked, missing, cycle and self reference; Vitest; `tests/desktop` with `onScreen` of the card and the footer.

- [ ] **P2: the graph's "Tags" switch shows missing pages, habits with a schedule not understood count as daily, and the clean-up offers canvases as orphan pages**
  - **Scope:** `rust/crates/brulion-app-shell/src/{obsidian_features,study,lifecycle}.rs`, `web/src/views/HabitsView.tsx`.
  - **Problem:** (1) `obsidian_features.rs:2657` passes `(include_missing, include_tags)` to `graph(include_tags, include_missing)`. (2) `parse_habit_schedule` (`study.rs:5001`) reads "every other Tuesday" as each Tuesday, "8 times a week" as 7 and anything unknown as daily; the monthly rules of `docs/SYNTAX.md` "Habits" are missing. The parser in `plugins/nawyki` has them. (3) `lifecycle.rs:415` lists an unlinked `.canvas` as an orphan page to delete, as `.base` was before #973.
  - **Acceptance criteria:** the switch adds tags and nothing else; every schedule in the table of `docs/SYNTAX.md` is read, any other is shown as a problem without statistics; no file that is not a note is offered as an orphan page.
  - **Test plan:** Rust tests: a note with a tag and an unresolved link; each row of the table in Polish and English; canvas, base and drawing files.

- [ ] **P2: flashcard and gym settings that change nothing**
  - **Scope:** `web/src/views/{FlashcardsSettingsModal,GymView}.tsx`, the gym and flashcard parts of `web/src/store/appStore.ts`, `rust/crates/brulion-app-shell/src/gym.rs`.
  - **Problem:** (1) In the flashcard settings "Type answer" and "Folders as decks" stay off whatever is clicked, and nothing is written to `.brulion/config.json`; the cause is not known, the save in `study.rs:642` looks right. (2) Unit and rest time from "Settings of Gym" are stored but `GymView` starts with `kg` and 90 s (`appStore.ts:3418`, `GymView.tsx:257`, `gym.rs:42`) and writes `60 kg` into the journal; the unit chosen in the view itself is forgotten at a restart.
  - **Acceptance criteria:** both switches take effect and survive a restart; the gym has one unit and one rest time, whichever place sets them.
  - **Test plan:** Vitest and `tests/desktop`: switch, read the configuration, restart; set `lb`, log a set, read the journal.

- [ ] **P2: menus, popovers and focus — the link preview is cut and lies under the menu, focus is lost after Esc, fields without an edge, scrollbars over overlays**
  - **Scope:** `web/src/shell/{LinkHoverPreview,InlineMarkdown,SpellPopover,BlockOutliner}.tsx`, `web/src/views/{StartView,PageView}.tsx`, `web/src/components/Popover.tsx`, `.b-field` and the scrollbar rules of `web/src/styles/app.css`, `nocny2-clean.css`.
  - **Problem:** (1) `LinkHoverPreview` is placed inside the text column, is cut in half at its right edge and opens under a link's context menu. (2) `Esc` in a block menu or a spelling popover opened by right click, and in the start screen, leaves the focus on `<body>`. (3) `.b-field` has the colour of the popover it stands in and no border (`app.css:533`; `DESIGN.md`: fields' tracks are `--brulion-bg-sunken`). (4) On Linux the page's scrollbars are drawn over the image view, menus and popovers; `app.css:564` prevents it for `Modal` only. (5) Reading mode shows an empty properties card on a page without properties (`PageView.tsx:3924`).
  - **Acceptance criteria:** the preview stays inside the window and never lies with a menu; no `focus-lost` finding; an empty field can be seen in both themes; no scrollbar over an overlay; no empty card.
  - **Test plan:** Vitest for each; pictures of both themes; `layoutHealth` in `tests/desktop`.

- [ ] **P2: phone — targets under 44 px in the windows no sweep opens**
  - **Scope:** `web/src/styles/**` under `:root[data-mobile-shell='true']`, markup only where CSS cannot do it; `scripts/mobile-qa-sweep.mjs` or `tests/desktop` for the guard.
  - **Problem:** measured by `layoutHealth` at 412×915: PDF zoom chips in the attachments drawer (22.5 px), tabs of an extension's view (30), `×` of the active task filters (20), fields of "New folder" (36), "remove" on the start screen (28), accent colours of the introduction (32), the `o3` model chip (42 wide), rows and preview of the AI report (32–36, its last button leaves the window), the query chips of Bases (15×11, squeezed), the inspector's stack (18–22), the task state badge (20), the image view's buttons (30), the Luau console's select (35), `comment-target-clear` (23×17). A one-line block of the outline can be hit on 26 px only; the gaps between the rows are dead.
  - **Acceptance criteria:** no `target-size` finding on these surfaces at 412×915 and 360×800; a tap between two blocks edits the nearer one, with no change of the look; a test opens each of these surfaces and fails on a new finding.
  - **Test plan:** the guard above, seen to fail before the change.

- [ ] **P2: phone — Enter sends in the chat, the keyboard bar stays without a field, and smaller phone defects**
  - **Scope:** `web/src/shell/{MobileKeyboardBar,MobileChrome,ChatSidePane,pageActions}.tsx`, the selection mode of `BlockOutliner.tsx`, the composers of `web/src/views/{AgentsView,RemoteThreadCanvas}.tsx`, `web/src/views/CalendarView.tsx`, `desktop-platform.css`.
  - **Problem:** (1) `Enter` sends in every chat composer, and a phone's keyboard has no `Shift+Enter`: no second line can be written. (2) When the edited field leaves the page (undo, another view) no `focusout` comes, so the keyboard bar stays and the navigation pill is gone (`MobileKeyboardBar.tsx:312`; the browser build, not Android). (3) The drawer opens by itself when the window becomes narrow again. (4) At 360 px the title of an agenda row runs over its badge. (5) "Select blocks" stays pressed after `Esc` (the bar keeps a state of its own). (6) "English" in the introduction lies under the footer at 844×390. (7) "Open in split view" does nothing on a phone and "in the side panel" gives no sign.
  - **Acceptance criteria:** in the phone shell `Enter` starts a new line and the button sends; the pill comes back whenever no field is edited; the rest as described.
  - **Test plan:** Vitest for each; `tests/desktop` at 412×915 for (1), (2) and (5), at 844×390 for (6).

- [ ] **P2: Android — after the system makes the window anew the page lies under the status and navigation bars, and the emulator tests talk to the old page**
  - **Scope:** `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/{BrulionAndroidPlugin,AndroidInsetsObserver}.kt`, `scripts/tauri-android-helpers.py`, `tests/android/lib/{app,cdp}.mjs`, `tests/android/brulion.e2e.test.mjs`.
  - **Problem:** seen once, in the emulator lane of #1012 (run 51082774209), so reproduce it first. Android made `MainActivity` anew two seconds after the start (`finishDrawing of relaunch` in the log, right after an overlay change of the fresh emulator). (1) The picture taken a minute later shows the introduction without insets: its header is under the clock and "Next" half under the navigation bar; after the next start it is right. `MainActivity` handles `configChanges` 0xfb4, so not the density, the font scale or an overlay: changing the font or display size in Android's settings with the app open should do the same. The plugin may still hold the old activity and WebView, and then more than the insets is concerned (permissions, Back, the system bars' colours). (2) `connect()` takes the first page that `/json` lists and stays with it, so 11 of 13 tests waited for a page that was gone.
  - **Acceptance criteria:** after a change of font size, display size and navigation mode with the app open, the insets, Back, the bars' colours and a permission question work as after a fresh start, and nothing typed is lost; the driver connects to the page that is attached and visible, and again when that changes.
  - **Test plan:** `tests/android`: `settings put system font_scale 1.15` and `wm density` with the app open, then the insets of the page, Back, and a typed block; the driver's choice of a page as a unit test in `tests/android/unit`.

- [ ] **P2: Code mode — the file viewer lies outside the dock, `@` offers no files, and three dialogs have no style**
  - **Scope:** `web/src/styles/views/AgentsView.css`, the composer of `web/src/views/AgentsView.tsx`, `web/src/views/m10a/code/CodeModals.tsx`.
  - **Problem:** (1) `.agents-unified-diff` narrows `.code-changes-layout` to one column but not `.code-files-layout` (`AgentsView.css:1796`): at 1200×800 an opened file starts at x = 1173. (2) `docs/CODE-FILES.md` "@-mentions" describes files and folders offered after `@`; the composer has nothing of it. (3) `CodeModals.tsx` uses `.cide-modal*` and `.b-input`, which no style sheet defines: no padding, bare inputs.
  - **Acceptance criteria:** the viewer and its buttons are on screen at 1200×800 and 820×1024; `@` works as documented, with Polish file names, and `Enter` in its list does not send; the dialogs use the shared modal and field classes.
  - **Test plan:** Vitest for the mentions; `tests/desktop` on a small git repository; pictures of the three dialogs.

- [ ] **P3: silent answers — a broken search pattern, 60 of 164 blocks of a tag, a calendar day outside the month, a refused web address, a PDF opened as text**
  - **Scope:** `web/src/views/{SearchView,TagsView,CalendarView,WebViewerView}.tsx`, `web/src/shell/useNativeAppEvents.ts`, `web/src/i18n`.
  - **Problem:** (1) A malformed regular expression answers "No results". (2) `TagsView.tsx:224` loads 60 blocks and does not say that there are more. (3) After a change of month the day panel keeps a day whose entries are not loaded and says "No entries on this day" (`CalendarView.tsx:629`). (4) The web viewer ignores `file:` and `javascript:` addresses without a word (`WebViewerView.tsx:56`; the refusal itself is right). (5) `brulion-cli app open x.pdf` opens the bytes as an editable page.
  - **Acceptance criteria:** each says what happened; the tag's list can be read to its end; the day panel is always right; an attachment opens in its viewer.
  - **Test plan:** Vitest for each; `tests/desktop` for (5).
