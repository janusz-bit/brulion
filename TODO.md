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

### Post-UI Independent Live QA — Round 1 (`f29d3cff0`, 2026-12-21)

Deduplicated from the 4-domain independent live QA sweep (`editor + menus`, `planning + knowledge`,
`settings + ai-extensions + desktop-native`, `mobile` at `412×915`/`360×800`/`844×390`, dark &
light). After all items below land, a full 4-domain independent QA retest runs on `origin/main`
until 0 reproduced bugs remain.

- [ ] **P1: `spell.check` freezes the app on notes with unknown words**
  - **Scope:** `rust/crates/brulion-spell`, `rust/crates/brulion-app-shell/src/{spell_writing,shell,methods,protocol}.rs`, `web/src/rpc`, `web/src/shell/{SpellPopover,BlockOutliner}.tsx`, `web/src/store/appStore.ts` (spelling), `web/src/i18n/{en,pl,de}.ts`, `tests/desktop/`.
  - **Problem:** `check_text` (`spell_writing.rs:536`) computes five Hunspell suggestions for every misspelled occurrence, repeats included, while every other RPC waits, and `BlockOutliner.tsx:676-708` calls it once per visible block on each open and edit. One suggestion costs ~150 ms in the 0.52.0 release build (~0.8 s in a debug build): a paragraph with 49 copies of one unknown word blocks the app for 7.7 s (38.7 s debug). Found through `tests/desktop/source-mode-layout.test.mjs` of PR #994 (`the app did not answer within 30000 ms`, on Linux, Windows and macOS).
  - **Acceptance criteria:** `spell.check` computes no suggestions; they are computed for one word when its popover opens, with a loading state and without moving focus; a note with 49 copies of an unknown word and many different unknown words opens within the normal limits; marks, UTF-16 offsets, personal and ignored words are unchanged.
  - **Test plan:** Failing Rust test counting suggestion calls, Vitest for the popover (loading, stale answer, failure), and a desktop E2E that opens such a note and corrects a word from the popover.

- [ ] **P2: A calendar day picked while the app is still loading jumps back to today**
  - **Scope:** `web/src/store/appStore.ts` (hydration), its tests.
  - **Problem:** The last `set` of the background hydration (`appStore.ts:2991`) overwrites `selectedCalendarDate` with today unconditionally, while the earlier `calendar.range` answer (`appStore.ts:2862`) respects the user's choice. Seen as a flaky `Wave13cUi.test.tsx:372` in the web CI job of PR #996.
  - **Acceptance criteria:** A day picked before hydration ends stays selected; an untouched selection still follows the shell's today; a newly opened notebook starts on today.
  - **Test plan:** Failing Vitest test that holds one hydration RPC, picks a day, releases the RPC and checks the selection.

- [ ] **P2: Wire `editorSourceMode` setting, fix source-mode ghost highlight bleed, and prevent block `⋯` button overlap on wrapped lines**
  - **Scope:** `web/src/views/SettingsEditorSection.tsx`, `web/src/views/PageView.tsx`, `web/src/views/JournalView.tsx`, `web/src/styles/editor-outliner.css`, `web/src/styles/app.css`.
  - **Problem:** `Settings → Editor → Tryb źródłowy` (`editorSourceMode`, `SettingsEditorSection.tsx:366-372`) saves to settings but is never read by `PageView` or `JournalView` (dead control). In Source mode, `.source-editor-wrap` (`min-height: 420px`, `editor-outliner.css:1627-1659`) is taller than `.page-source-editor` (`min-height: 320px`, `app.css:2521-2531`), causing `.source-highlight` to bleed non-scrollable "ghost" text ~100 px below the textarea. On desktop text blocks, `.block-actions-btn` (`position: absolute; right: 2px`, `editor-outliner.css:274-307`) overlaps the last glyph of wrapped first lines because `.block-body` reserves `padding-right` only for `--has-rich`.
  - **Acceptance criteria:** Enabling `editorSourceMode` opens notes/journals in Source mode as described (or cleanly maps to default source editing mode with persistence); `.source-highlight` and `.page-source-editor` match heights identically including after resize; `.block-actions-btn` never overlaps text glyphs on wrapped lines; before/after screenshots verified.
  - **Test plan:** Failing Vitest tests for `editorSourceMode` effect on initial view mode and CSS height/padding alignment, plus desktop E2E verification.

- [ ] **P2: `TasksView` `task-detail-card` crushes task list at 1200×800, and `TaskStatusMenu` Dependencies navigates away instead of opening `TaskDependencyDialog`**
  - **Scope:** `web/src/views/TasksView.tsx`, `web/src/styles/views-polish.css`, `web/src/styles/app.css`.
  - **Problem:** (1) `.tasks-workspace--with-detail` (`views-polish.css:130-132,273-276`) uses `@media (max-width: 860px)` on the whole window instead of a container query, so at 1200×800 with PageTree + Inspector open (~550 px center), the task list shrinks to ~196 px and `.task-row__actions` paints directly over `.task-row__text`. (2) `TasksView.tsx:1977,2004-2007` hardcodes `dependencyCount={0}` on `<TaskStatusMenu>` and wires `onOpenDependencies` to `openPage(statusMenuTask.pageId)` instead of mounting `TaskDependencyDialog`.
  - **Acceptance criteria:** `.tasks-workspace--with-detail` stacks into one column via `@container` when the center column is narrow (`< 760 px`), with zero bounding-box overlap between `.task-row__text` and `.task-row__actions`; `TaskStatusMenu` in `TasksView` shows real `dependsOn` count and clicking `Zależności…` opens `TaskDependencyDialog` directly and persists edits.
  - **Test plan:** Failing Vitest test in `TasksView.test.tsx` clicking `task-status-dependencies` and asserting `task-deps-dialog` opens with real `dependencyCount`, plus desktop E2E geometry check at 1200×800 and before/after screenshots.

- [ ] **P2: Mobile layout & remaining `< 44 px` touch targets — Calendar 360 px Sunday clip, `AllPages` bulk bar overlap, `DrawingBoardModal` mobile footer clip, and subview/modal targets**
  - **Scope:** `web/src/styles/views/CalendarView.css`, `web/src/views/AllPagesView.tsx`, `web/src/styles/rich-blocks-views.css`, `web/src/shell/DrawingBoardModal.tsx`, `web/src/views/m10a/ink/InkControls.tsx`, `web/src/views/BasesMapView.tsx`, `web/src/styles/views/BasesMapView.css`, `web/src/styles/editor-outliner.css`, `web/src/styles/views-polish.css`, `web/src/styles/android-mobile.css`.
  - **Problem:** Live mobile QA at `360×800` and `412×915` found: (1) `CalendarView.css:996-1005` (`8 × 44px = 352px > 328px`) clips Sunday (`Nd`) column on `360×800`. (2) `allpages-bulk-bar` (`rich-blocks-views.css:1840-1855,2349-2360`) lacks `flex-wrap: wrap`, causing Polish buttons (`Do ulubionych` / `Usuń`) to overlap and pushing `×` outside the bar on `360×800`/`412×915`. (3) `DrawingBoardModal.tsx:1728-1796` / `InkControls.tsx:935-942` clips `"Notatka Excalidraw"` in the footer and renders 3 controls `< 44 px` (`drawing-zoom-value`, `drawing-load-svg-0`, `drawing-insert-checkbox`). (4) Remaining subviews/modals missed by PR #968 have `< 44 px` touch targets under `:root[data-mobile-shell='true']`: `TaskStatusMenu` priority buttons (`32×32 px`), Calendar Week/Day entries & `360 px` strip-day (`43.4 px`), `BasesMapView` SVG pins (`10–11.7 px`) & chips (`28 px`), `PageView` expanded property controls (`16–24 px`), `page-arrived-from-chip` (`25.5 px`), `itable-formula-input` (`23.4 px`), `outliner-append-input` (`26.4 px`), `search-more-toggle-*` (`24 px`), `web-viewer-bar__input` (`23 px`), `QuickCapture` hint chips (`22 px`), `applock-bg-toggle` (`21 px`), and `TrayCalendarPopup` checkboxes/rows (`18–21 px`).
  - **Acceptance criteria:** On `360×800` and `412×915` (PL/EN/DE, dark & light), Calendar month shows all 7 days with `scrollWidth <= clientWidth`, `allpages-bulk-bar` wraps with zero button overlap and stays above `mobile-pill`, `DrawingBoardModal` footer shows full labels without clipping, and every listed control passes `layoutProbe` `target-size` (`>= 44 px`); Android emulator E2E (`e2e-android`) green with 0 new and 0 stale allow-list entries.
  - **Test plan:** Failing Vitest/CSS regression tests + `360×800` & `412×915` before/after screenshots + `e2e-android` CI lane.

- [ ] **P2: Text typed into the command palette right after it first appears is erased, and Enter runs the last used command**
  - **Scope:** `web/src/shell/{CommandPalette,QuickSwitcher,TaskDependencyDialog,TemplatePickerModal}.tsx`, `web/src/views/{HabitFormModal,SettingsM7Dialogs}.tsx` and their tests.
  - **Problem:** `CommandPalette.tsx:124-130` clears `query` in a `useEffect` on `open`. The palette is loaded lazily (`AppShell.tsx:1439`), so on its first opening React commits it outside the key event and runs that effect later: what was typed in between is erased, the list shows the recent commands again, and Enter runs the first of them (for example "Go to tasks") instead of the command that was typed. Seen in CI as `Views.test.tsx` "captures a new note directly into today's journal" (PR #999, job 157159560877: the app had gone to Tasks). `QuickSwitcher.tsx:32`, `TaskDependencyDialog.tsx:70`, `TemplatePickerModal.tsx:97`, `HabitFormModal.tsx:80` and `SettingsM7Dialogs.tsx:84,314` reset their fields the same way.
  - **Acceptance criteria:** Text typed at any moment after such a window appears stays, on the first opening too; a window opened again still starts empty.
  - **Test plan:** Failing Vitest test that renders the lazy palette in `Suspense` outside `act` (`IS_REACT_ACT_ENVIRONMENT = false`), types from a `MutationObserver` the moment the field appears and expects the text to stay (with `useEffect` it is `''`, with `useLayoutEffect` it stays); the same check for each other window whose reset is changed.

- [ ] **P3: UI polish & i18n parity — `CommandPalette` shortcut display, `LogsView` chip overflow, `Macros` language refresh, 820 px tablet rail labels, and CalDAV / conflict toast pluralization**
  - **Scope:** `web/src/shell/CommandPalette.tsx`, `web/src/shell/ShortcutField.tsx`, `web/src/styles/views/LogsView.css`, `web/src/store/appStore.ts`, `web/src/shell/AppShell.tsx`, `web/src/styles/app.css`, `web/src/views/SettingsCalDavCard.tsx`, `web/src/views/CalendarView.tsx`, `web/src/views/TasksView.tsx`, `web/src/i18n/{en,pl,de}.ts`, `rust/crates/brulion-app-shell/src/shell.rs`, `src-tauri/src/integrations.rs`.
  - **Problem:** (1) `CommandPalette.tsx:319-321` displays raw Tauri accelerator `CommandOrControl+Shift+Space` instead of `Ctrl+Shift+Space` / `⌘⇧Space`, truncating the description. (2) `LogsView.css:37-47` clips category chips (`io`/`system`/`app` unreachable) with a hidden scrollbar. (3) `Macros` dialog (`appStore.ts:7167-7168`, `AppShell.tsx:355`) shows built-in macros in the previous UI language on first open after switching language. (4) Tablet rail at `820 px` (`app.css:1009-1022`) breaks words mid-word (`Dokumentac/ja`, `Gewohnheit/en`). (5) Conflict toast (`shell.rs:6465-6468`) lacks plural forms (`Detected 1 conflict files` / `Wykryto 1 plików konfliktów`), and CalDAV sync toast (`integrations.rs:2876-2887`, `SettingsCalDavCard.tsx:412`, `CalendarView.tsx:600`, `TasksView.tsx:582`) shows untranslated English `Synced 1 calendar event(s)` in PL/DE interfaces.
  - **Acceptance criteria:** `CommandPalette` formats platform shortcuts cleanly; all `LogsView` category chips are reachable without hidden clipping; built-in macros refresh immediately on language change; tablet 820 px rail labels do not split words mid-word awkwardly; conflict and CalDAV sync toasts use proper `en`/`pl`/`de` pluralization with zero `(s)` strings (`docs/UI-COPY.md`).
  - **Test plan:** Failing unit tests (Vitest for `CommandPalette`, `Macros` language switch, `CalDav` pluralized toasts across `en`/`pl`/`de`; Rust test for conflict toast singular/plural) + desktop/820 px verification.
