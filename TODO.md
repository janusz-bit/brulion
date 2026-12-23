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

- [ ] **P2: extensions — the reference describes the Qt app, and no test notices what the running app lacks**
  - **Scope:** `docs/EXTENSIONS.md`, the extension pages of `docs/guide/{en,pl,de}/`, a new manifest and its check in `tests/scripts/`, `tests/desktop/`.
  - **Problem:** (1) "Layers" and "Tests" name files that are gone (`src/core/extensions/…`, `src/app/shell/…`, `qml/…`, `3rdparty/luau`, `tests/core/…`). (2) The reference and the guide show recipes that do nothing in the app (the items below), and say so nowhere. (3) The engine's tests pass without an app, so nothing failed when the move to Tauri left functions unconnected.
  - **Acceptance criteria:** both sections describe the crates of today; a manifest lists every function of `brulion`, every event of `brulion.on`, every slot and every operation of `brulion.app`, each with the test of the running app that proves it or with the gap; a function in the engine and not in the manifest fails the check; each gap is named in the reference and in the guide in all three languages, and goes with the item that closes it.
  - **Test plan:** the check in `tests/scripts/` (run by `script-tests.yml`), seen to fail for a function taken out of the manifest; `tests/desktop`: one approved extension page that uses each function already working.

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
  - **Scope:** `web/src/shell/{ShellContributionItems,TabStrip,MobileChrome,BlockMenu,EditorAutocomplete,AndroidShareSheet}.tsx` and the folder tree's menu, `ExtensionActivateContributionParams` and `ExtensionCommandRef` in `rust/crates/brulion-app-shell/src/protocol.rs`, `extensions_activate_contribution_impl` in `shell.rs`. After "the menu items of the built-in extensions are stand-ins", which the next TODO sync (`docs/todo-sync-round2c`) adds.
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
  - **Scope:** the habits part of `rust/crates/brulion-app-shell/src/study.rs` and the six `habits.*` methods, `plugins/nawyki`, `web/src/views/{HabitsView,HabitFormModal}.tsx`. After #1027 and with the habits items of `docs/todo-sync-round2c` (ticks written into the journal, damaged files).
  - **Problem:** habits are written twice: `plugins/nawyki` (4,027 lines) answers `brulion-cli habit …`, `study.rs` the app's screen. They disagree on one notebook: which schedules are read (#1027), and where a tick is kept (the journal or `.brulion/habits.json`). Each fix is made in one of them, and a page with `overrides: nawyki`, or a version an agent loads, changes nothing on the app's screen (read in the code).
  - **Acceptance criteria:** `habits.*` is answered by the plugin's commands (`brulion-cli`'s `commands/habits.rs` shows how), those it lacks (change, delete) are added to it, and the second parser and statistics are deleted from `study.rs`; the screen looks as before; an overriding page changes it; with the module off nothing of it runs or shows; the history in an existing `habits.json` still counts and is not lost; the browser and Android answer the same. Measured with `scripts/bench-notebook.py --notes 10000`: opening the view is no slower than before, or the pull request gives both numbers and asks. The screen drawn by the plugin's own views is another look, so the owner's choice, with pictures first.
  - **Test plan:** before the change, a table of notebooks (each row of `docs/SYNTAX.md` "Habits", in Polish and English) answered by both and compared, each difference decided by `docs/SYNTAX.md`; afterwards the same table for the RPC and the command line; `tests/desktop`: a tick in the view, `brulion-cli habit list` on the same folder, an overriding page.

- [ ] **P3: flashcards — one implementation: the app's screen runs the plugin**
  - **Scope:** the flashcards part of `rust/crates/brulion-app-shell/src/study.rs` and the seven `flashcards.*` methods, `plugins/fiszki` (11,386 lines), `web/src/views/{FlashcardsView,FlashcardsSettingsModal,FlashcardsOcclusion}.tsx`. After habits, in the same way, and after #1028.
  - **Problem:** as with habits: `brulion-cli card …` runs `plugins/fiszki`, the screen runs `study.rs`, each with its own parser of cards, FSRS state and store of Obsidian's Spaced Repetition.
  - **Acceptance criteria:** as with habits; the state written after a grade is byte for byte what the plugin writes, for FSRS and SM-2; the queue, its limits and undo stay; picture occlusion and the fitting of FSRS (`brulion-fsrsfit`) keep working.
  - **Test plan:** the formats and vectors of `rust/crates/brulion-extensions/tests/flashcards.rs` against both, the notes compared; a deck of 5,000 cards for the time of opening and of a grade; `tests/desktop`: a review with each grade and an undo, the note read from the disk.

- [ ] **P3: gym — one implementation: the app's screen runs the plugin**
  - **Scope:** `rust/crates/brulion-app-shell/src/{gym,gym_media}.rs` and the six `gym.*` methods, `plugins/silownia` (7,795 lines), `web/src/views/{GymView,GymExerciseMedia}.tsx`. Last of the three, after #1028 and with the gym item of `docs/todo-sync-round2c` (weights without a unit, a plan's rest time and step).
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
  * **Wave 1 (low-conflict cleanup & docs):** remove the 16 unreferenced orphan `brulion-app-*`
    crates, decouple and remove `brulion-app-settings`, reconcile `docs/THREAT_MODEL.md` Section 4
    and `docs/ARCHITECTURE.md`, and add the `brulion-qt*` dependency ratchet in
    `scripts/rust-bridge-check.py`.
  * **Wave 2 (UI stability ratchets):** burn down the 36 hand-written `role="dialog"` sites outside
    `Modal` and the 112 raw `z-index` literals that directly feed focus and overlay-stacking bugs.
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

- [ ] **P2: workspace — remove the 16 unreferenced orphan `brulion-app-*` crates (163k lines of dead Rust)**
  - **Scope:** `rust/crates/brulion-app-{ai-devices,background,calendars,canvas,chats,content,drawing,entry,extensionviews,media,navigation,projects,qr,sync,workspace,workspace-ops}`, `rust/Cargo.toml`, `rust/Cargo.lock` (and `src-tauri/Cargo.lock` / `src-wasm/Cargo.lock` if touched), doc comments at `src-tauri/src/ipc_server.rs:2016` and `src-tauri/src/platform_desktop.rs:969`, crate totals in `docs/ARCHITECTURE.md`. Excludes `brulion-app-extensions` (Stage 1 above) and `brulion-app-settings` (item below).
  - **Problem:** None of these 16 Qt-era application crates (163,135 lines of Rust) are reachable from any shipping target (`src-tauri`, `src-wasm`, `brulion-cli`, `brulion-rpc-tsgen`), yet `rust/Cargo.toml` (`members = ["crates/brulion-*"]`) builds, lints, and tests all of them on every workspace run and misleads contributors into editing unlinked code. Outside `rust/` and `docs/`, only two doc comments mention them.
  - **Acceptance criteria:** all 16 crate directories and their `[workspace.dependencies]` entries are removed; lockfiles are refreshed and `--locked` checks pass; zero references to the removed crates remain in active code, scripts, Nix files, or CI workflows; all shipping binaries and CLI commands build and pass unchanged.
  - **Test plan:** in `rust/`: `cargo metadata --format-version 1 --locked`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo deny --config deny.toml --workspace check advisories licenses bans sources`, `python3 scripts/rust-bridge-check.py .`; plus locked Clippy/test checks in `src-tauri/` and `src-wasm/`.

- [ ] **P2: workspace — decouple `scripts/ux-bench` and `tst_design_tokens.py` from `brulion-app-settings` and remove the crate**
  - **Scope:** `rust/crates/brulion-app-settings` (14,214 lines), `scripts/ux-bench/lib/sample-notebook.mjs`, `tests/scripts/{tst_design_tokens,tst_ci_coverage}.py`, `DESIGN.md` (lines 328, 358), `.github/workflows/{ux-bench,script-tests}.yml`, `rust/crates/brulion-app-shell/src/docs_vault.rs:19`, `rust/Cargo.{toml,lock}`.
  - **Problem:** `brulion-app-settings` is not linked by any Rust binary, but remains in the workspace solely because `scripts/ux-bench/lib/sample-notebook.mjs:17` parses `demovault_content.rs` and `tests/scripts/tst_design_tokens.py:352-355` checks legacy Qt keys (`ui/newLook`, `ui/outlineStyle`) in `appsettings.rs`.
  - **Acceptance criteria:** the English UX-benchmark sample notebook source lives in a canonical non-orphan location (`scripts/ux-bench/` or an active crate) and `sample-notebook.mjs` writes byte-identical files; `DESIGN.md` and `tst_design_tokens.py` cite the live Tauri/shell setting carriers (leaving `legacy_qt.rs` for Qt-migration notes only); `brulion-app-settings` is deleted along with its workspace entry and stale workflow path filters.
  - **Test plan:** `tests/scripts/tst_ux_bench.sh`, `tests/scripts/tst_design_tokens.py`, `tests/scripts/tst_ci_coverage.py`, `tests/scripts/tst_workflow_paths.py`, plus `rust/` locked workspace checks.

- [ ] **P2: docs & security — reconcile `docs/THREAT_MODEL.md` Section 4 and replace the stale C++/Qt body of `docs/ARCHITECTURE.md`**
  - **Scope:** `docs/THREAT_MODEL.md` (lines 149–158), `docs/ARCHITECTURE.md` (lines 79–1103), cross-references to `ARCHITECTURE.md` across `rust/`, `src-tauri/`, and `docs/`.
  - **Problem:** (1) Four of the five items listed as open in `docs/THREAT_MODEL.md` Section 4 (claiming to be tracked in `TODO.md`) are already implemented in code and absent from `TODO.md`: Android `allow-copy-image-clipboard` / `allow-share-file` removal (`src-tauri/plugins/brulion-android/permissions/default.toml:47`), `rustls` TLS in `mcp serve` / `acp serve` (`rust/crates/brulion-cli/src/commands/serve_tls.rs`), real `brulion-cli mcp serve` supervision (`src-tauri/src/services.rs`), and static recursion audit + Unicode BiDi warnings (`scripts/recursion-audit.py`, `web/src/views/invisibleChars.ts`). Only Windows named-pipe per-SID DACL / peer-SID verification remains open. (2) Lines 79–1103 of `docs/ARCHITECTURE.md` still describe removed C++/Qt files (`src/core/…`, `QSaveFile`, `QFileSystemWatcher`, CMake targets) while 12 files in `docs/`, `rust/`, and `src-tauri/` cite section titles in it.
  - **Acceptance criteria:** `docs/THREAT_MODEL.md` Section 4 lists only genuinely open items, with the four completed items reflected accurately in Sections 1–2; `docs/ARCHITECTURE.md` documents today's Rust/Tauri/WASM implementation for every section heading cited elsewhere (`Logging`, `Vault threading`, `Data safety`, `Security`, `Build, test, packaging`, `Process memory`, `Sync guards`, `The model on the device`), with no stale `src/core/*.cpp` or CMake claims.
  - **Test plan:** verify with `rg` / a quick Python check that every `docs/ARCHITECTURE.md` section cited in `rust/`, `src-tauri/`, and `docs/` matches a heading in the updated file, and that every file path and symbol named in `docs/THREAT_MODEL.md` exists in the tree.

- [ ] **P2: UI stability — burn down the 36 hand-written `role="dialog"` sites and 112 raw `z-index` literals**
  - **Scope:** `web/src/components/usageRatchet.baseline.json` (36 `dialogs` across 30 files, led by `CodeModals.tsx`, `SlashMenu.tsx`, `InkControls.tsx`, `MobileChrome.tsx`), `web/src/styles/scaleRatchet.baseline.json` (112 `zIndex` values across 24 stylesheets, led by `app.css`, `views-polish.css`, `rich-blocks-views.css`, `ai-speech-media.css`, `AgentsView.css`, `views-parity-m10a.css`, `editor-outliner.css`), and shared `Modal` / `Popover` / `Menu` primitives.
  - **Problem:** Live QA rounds keep uncovering broken `Esc`/Android Back handling, lost focus return, and scrollbars or popovers stacking over overlays — directly traced to the 36 non-`Modal` dialogs and 112 hard-coded `z-index` values grandfathered into the ratchets.
  - **Acceptance criteria:** every real dialog uses `Modal` (and popovers/drawers use `Popover` or `useOverlay` + `useAndroidBackHandler` + `useFocusReturn`), driving `usageRatchet.baseline.json` `dialogs` to `0` (or only documented non-modal drawer exceptions); every stylesheet uses `--brulion-z-*` stacking tokens so `scaleRatchet.baseline.json` reaches `zIndex: 0`; no visual or stacking regressions in Nocny 2 or Papier 2 at desktop and phone widths.
  - **Test plan:** `npm --prefix web run check` (`usageRatchet.test.ts`, `scaleRatchet.test.ts`, `tokenHygiene.test.ts`, `ResponsiveAndA11y.test.tsx`), `tests/scripts/tst_design_tokens.py`, `scripts/desktop-test.sh` (`layoutHealth`), and before/after desktop + 412×915 screenshots for migrated dialogs.

- [ ] **P3: Qt-era core shims — ratchet `brulion-qt*` dependencies so no new crate depends on them**
  - **Scope:** `scripts/rust-bridge-check.py`, `tests/scripts/tst_rust_bridge_check.py`, `rust/crates/brulion-{qt,qtjson,qurl,qxml,qsettings}` (currently 70 / 42 / 27 / 6 / 4 active reverse dependencies after excluding orphan crates).
  - **Problem:** After C++/Qt removal, `brulion-qt`, `brulion-qtjson`, and `brulion-qurl` remain foundational dependencies across most of `rust/crates/`, preserving Qt string/JSON/URL quirks. Without a guard, new crates continue pulling in Qt-compatibility shims instead of standard Rust primitives (`serde_json`, `jiff`, standard UTF-8 `str` helpers).
  - **Acceptance criteria:** `scripts/rust-bridge-check.py` enforces a monotonic per-shim allowlist (ratchet) for `brulion-qt`, `brulion-qtjson`, `brulion-qurl`, `brulion-qxml`, and `brulion-qsettings` across `rust/crates/brulion-*`, `src-tauri/`, and `src-wasm/`: adding a new dependent fails CI, and removing an existing dependent requires shrinking the allowlist so entries cannot go stale. `brulion-qsettings` stays restricted to legacy Qt `.ini` migration (`legacy_qt.rs`, `brulion-cli`, `brulion-ipc`).
  - **Test plan:** `tests/scripts/tst_rust_bridge_check.py` with fixtures proving a new `brulion-qt` dependency fails, a stale allowlist entry fails, and the real repository passes.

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
