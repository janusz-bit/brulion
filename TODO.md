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

- [ ] **P2: Multi-line `Q :: A` flashcards merge into one card in editor, and image lightbox requires two `Esc` presses**
  - **Scope:** `web/src/shell/InlineMarkdown.tsx`, `web/src/shell/MediaEmbedTiles.tsx`, `web/src/shell/OfmBlocks.tsx`.
  - **Problem:** `InlineMarkdown.tsx:596,1671` passes the whole multi-line block text to `parseFlashcardLine`, merging consecutive single-line `Q :: A` / `Q ::: A` cards into a single garbled card in both Document and Outliner modes (while Rust & `FlashcardsView` correctly parse 3 cards per `docs/SYNTAX.md` §15). Separately, opening the image lightbox via `image-toolbar-toggle-0` → `image-open-0` leaves `.met-img__bar` open behind the lightbox with a window-capture `keydown` listener calling `stopPropagation()` on `Esc` (`MediaEmbedTiles.tsx:283-289`), forcing two `Esc` presses and reporting 6 `obscuredItems` in `layoutHealth.clippedPopups`.
  - **Acceptance criteria:** Consecutive `::` / `:::` lines render as distinct flashcard rows (including Polish diacritics); opening the image lightbox immediately closes the image toolbar so a single `Esc` closes the lightbox with `clippedPopups: []`.
  - **Test plan:** Failing Vitest tests for multi-line `::`/`:::` blocks in `InlineMarkdown` and single-`Esc` lightbox dismissal from `image-toolbar-toggle-0`; desktop E2E step.

- [ ] **P2: Wire `editorSourceMode` setting, fix source-mode ghost highlight bleed, and prevent block `⋯` button overlap on wrapped lines**
  - **Scope:** `web/src/views/SettingsEditorSection.tsx`, `web/src/views/PageView.tsx`, `web/src/views/JournalView.tsx`, `web/src/styles/editor-outliner.css`, `web/src/styles/app.css`.
  - **Problem:** `Settings → Editor → Tryb źródłowy` (`editorSourceMode`, `SettingsEditorSection.tsx:366-372`) saves to settings but is never read by `PageView` or `JournalView` (dead control). In Source mode, `.source-editor-wrap` (`min-height: 420px`, `editor-outliner.css:1627-1659`) is taller than `.page-source-editor` (`min-height: 320px`, `app.css:2521-2531`), causing `.source-highlight` to bleed non-scrollable "ghost" text ~100 px below the textarea. On desktop text blocks, `.block-actions-btn` (`position: absolute; right: 2px`, `editor-outliner.css:274-307`) overlaps the last glyph of wrapped first lines because `.block-body` reserves `padding-right` only for `--has-rich`.
  - **Acceptance criteria:** Enabling `editorSourceMode` opens notes/journals in Source mode as described (or cleanly maps to default source editing mode with persistence); `.source-highlight` and `.page-source-editor` match heights identically including after resize; `.block-actions-btn` never overlaps text glyphs on wrapped lines; before/after screenshots verified.
  - **Test plan:** Failing Vitest tests for `editorSourceMode` effect on initial view mode and CSS height/padding alignment, plus desktop E2E verification.

- [ ] **P2: Focus management & Intro polish — `useFocusReturn` `autoFocus` race, `Ctrl+J` & Intro journal focus, `brulion.choose` focus, `BlockMenu` focus return, Intro light `kbd` contrast, and `.tg-rename__pages` bullet clip**
  - **Scope:** `web/src/components/useFocusReturn.ts`, `web/src/shell/ShellExtensionQuestion.tsx`, `web/src/shell/BlockMenu.tsx`, `web/src/shell/AppShell.tsx`, `web/src/views/IntroView.tsx`, `web/src/views/JournalView.tsx`, `web/src/views/TagsView.tsx`, `web/src/styles/desktop-platform.css`, `web/src/styles/rich-blocks-views.css`, `tests/android/layout-health-allow.json`.
  - **Problem:** (1) `useFocusReturn.ts:22-31` captures `document.activeElement` in `useLayoutEffect`, which runs *after* React's `commitMount` focuses `<input autoFocus />` (e.g. `TagsView.tsx:621`), so `returnRef.current` becomes `null` and closing `<Modal>` triggers `focus-lost`. Also `.tg-rename__pages` (`rich-blocks-views.css:1973-1978`) clips `<ul>` bullets on the left (`padding-left: var(--brulion-space-3)` with `overflow-y: auto`). (2) `ShellExtensionQuestion.tsx:67-90` does not focus the dialog/options for `brulion.choose`, so `1–9`, `↑/↓`, `Enter` fail until `Tab`. (3) `BlockMenu.tsx` lacks `useFocusReturn` (`focus-lost` on `Esc`, currently allow-listed). (4) `Ctrl+J` (`AppShell.tsx:689`) and Intro `"Start writing"` (`IntroView.tsx:273-302`) navigate to `journal` leaving `focusedItem: null`. (5) In light theme Intro (`IntroView.tsx:1336`), `.intro-primary-kbd` (`desktop-platform.css:734-738`) loses specificity to `:root[data-theme='light'] .b-kbd` (`app.css:426-429`), yielding `1.24:1` contrast (white on light grey).
  - **Acceptance criteria:** Closing any `<Modal>` with an `autoFocus` child returns focus to the opener (`0` `focus-lost`); `.tg-rename__pages` bullets are unclipped; `brulion.choose` accepts `1–9`/`↑`/`↓`/`Enter` immediately on open; `BlockMenu` returns focus on `Esc` and its stale allow-list entry is removed; `Ctrl+J` and Intro `"Start writing"` focus today's journal input/last block; Intro `Ctrl ↵` `<kbd>` has `>= 4.5:1` contrast in both themes.
  - **Test plan:** Failing Vitest tests for `useFocusReturn` + `<input autoFocus />`, `ShellExtensionQuestion` `choose` keys, `BlockMenu` `Esc` focus return, and `Ctrl+J`/Intro focus; desktop E2E + before/after screenshots.

- [ ] **P2: `TypedPropertyRow` type menu & `InteractiveTableBlock` column popover viewport clipping, keyboard nav, mobile sheet scrim, and CSV toolbar clipping**
  - **Scope:** `web/src/shell/TypedPropertyRow.tsx`, `web/src/shell/InteractiveTableBlock.tsx`, `web/src/styles/rich-blocks-views.css`.
  - **Problem:** (1) `TypedPropertyRow.tsx:407-440` renders a raw `role="menu"` without flip/clamp positioning, `Esc` close, arrow navigation, or focus return — opening the last property row clips below an 800 px viewport (`bottom: 837`, `layoutHealth.clippedPopups`). (2) On phone width, both `typed-prop-type-menu` and `itable-sort-filter-popover` (`InteractiveTableBlock.tsx:1012-1033`) inherit `.eo-popover` (`max-width: 340px`, no scrim), leaving `mobile-pill` partially exposed alongside the sheet. (3) At 1200×800 with Inspector open, `InteractiveTableBlock` toolbar (`rich-blocks-views.css:317-327`, `InteractiveTableBlock.tsx:716-725`) clips `"Eksportuj CSV"` to `"E…"` with a hidden scrollbar.
  - **Acceptance criteria:** `typed-prop-type-menu` uses shared `<Menu>` (viewport flip/clamp, `Esc`, arrows, focus return, full-width mobile sheet with scrim); `itable-sort-filter-popover` uses full-width mobile sheet with scrim and focus return; table toolbar wraps or compacts cleanly without clipping `"Eksportuj CSV"`; `clippedPopups: []` on desktop and phone.
  - **Test plan:** Failing Vitest tests for `TypedPropertyRow` `Esc`/arrows/focus return and `InteractiveTableBlock` popover/toolbar, plus desktop & `412×915` E2E + before/after screenshots.

- [ ] **P2: `TasksView` `task-detail-card` crushes task list at 1200×800, and `TaskStatusMenu` Dependencies navigates away instead of opening `TaskDependencyDialog`**
  - **Scope:** `web/src/views/TasksView.tsx`, `web/src/styles/views-polish.css`, `web/src/styles/app.css`.
  - **Problem:** (1) `.tasks-workspace--with-detail` (`views-polish.css:130-132,273-276`) uses `@media (max-width: 860px)` on the whole window instead of a container query, so at 1200×800 with PageTree + Inspector open (~550 px center), the task list shrinks to ~196 px and `.task-row__actions` paints directly over `.task-row__text`. (2) `TasksView.tsx:1977,2004-2007` hardcodes `dependencyCount={0}` on `<TaskStatusMenu>` and wires `onOpenDependencies` to `openPage(statusMenuTask.pageId)` instead of mounting `TaskDependencyDialog`.
  - **Acceptance criteria:** `.tasks-workspace--with-detail` stacks into one column via `@container` when the center column is narrow (`< 760 px`), with zero bounding-box overlap between `.task-row__text` and `.task-row__actions`; `TaskStatusMenu` in `TasksView` shows real `dependsOn` count and clicking `Zależności…` opens `TaskDependencyDialog` directly and persists edits.
  - **Test plan:** Failing Vitest test in `TasksView.test.tsx` clicking `task-status-dependencies` and asserting `task-deps-dialog` opens with real `dependencyCount`, plus desktop E2E geometry check at 1200×800 and before/after screenshots.

- [ ] **P2: `AgentsView` — `+ New project thread` without projects creates pseudo-project without composer focus, thread rename misses `select()`, and mobile threads sheet has `< 44 px` targets + `focus-lost`**
  - **Scope:** `web/src/views/AgentsView.tsx`, `web/src/styles/views/AgentsView.css`, `web/src/styles/agents-unified.css`.
  - **Problem:** (1) `AgentsView.tsx:2378-2402` falls back to pseudo-project `"Notes"` when clicking `+ New project thread` with no projects, creating repeated empty `"New thread"` entries under `"Projects / Notes"` while Changes/Terminal say `"Select a project…"`, and never focuses `chat-composer-input`. (2) Thread rename (`AgentsView.tsx:2911-2919`) uses `autoFocus` without `select()`, placing the caret at the end so typing produces `"New threadZażółć…"`. (3) On phone width, `agents-mobile-threads-sheet` (`AgentsView.tsx:5859-5870`, `agents-unified.css:264-278`) has 5 controls `< 44 px` (`agents-mobile-search` 20.8 px, 4 `.agents-unified-new-row` buttons 30.8 px) and triggers `focus-lost` on close.
  - **Acceptance criteria:** Opening a new thread focuses `chat-composer-input`; clicking `+ New project thread` with no projects guides to Add Project (or keeps project/panel state consistent without creating phantom empty threads); Rename thread selects existing text; on phone width all 5 controls in `agents-mobile-threads-sheet` are `>= 44 px` and closing returns focus to `agents-mobile-threads-btn`.
  - **Test plan:** Failing Vitest tests in `AgentsView.t3code.test.tsx` for composer focus, no-project behavior, rename selection, and sheet focus return; desktop & `412×915` E2E + before/after screenshots.

- [ ] **P2: Mobile layout & remaining `< 44 px` touch targets — Calendar 360 px Sunday clip, `AllPages` bulk bar overlap, `DrawingBoardModal` mobile footer clip, and subview/modal targets**
  - **Scope:** `web/src/styles/views/CalendarView.css`, `web/src/views/AllPagesView.tsx`, `web/src/styles/rich-blocks-views.css`, `web/src/shell/DrawingBoardModal.tsx`, `web/src/views/m10a/ink/InkControls.tsx`, `web/src/views/BasesMapView.tsx`, `web/src/styles/views/BasesMapView.css`, `web/src/styles/editor-outliner.css`, `web/src/styles/views-polish.css`, `web/src/styles/android-mobile.css`.
  - **Problem:** Live mobile QA at `360×800` and `412×915` found: (1) `CalendarView.css:996-1005` (`8 × 44px = 352px > 328px`) clips Sunday (`Nd`) column on `360×800`. (2) `allpages-bulk-bar` (`rich-blocks-views.css:1840-1855,2349-2360`) lacks `flex-wrap: wrap`, causing Polish buttons (`Do ulubionych` / `Usuń`) to overlap and pushing `×` outside the bar on `360×800`/`412×915`. (3) `DrawingBoardModal.tsx:1728-1796` / `InkControls.tsx:935-942` clips `"Notatka Excalidraw"` in the footer and renders 3 controls `< 44 px` (`drawing-zoom-value`, `drawing-load-svg-0`, `drawing-insert-checkbox`). (4) Remaining subviews/modals missed by PR #968 have `< 44 px` touch targets under `:root[data-mobile-shell='true']`: `TaskStatusMenu` priority buttons (`32×32 px`), Calendar Week/Day entries & `360 px` strip-day (`43.4 px`), `BasesMapView` SVG pins (`10–11.7 px`) & chips (`28 px`), `PageView` expanded property controls (`16–24 px`), `page-arrived-from-chip` (`25.5 px`), `itable-formula-input` (`23.4 px`), `outliner-append-input` (`26.4 px`), `search-more-toggle-*` (`24 px`), `web-viewer-bar__input` (`23 px`), `QuickCapture` hint chips (`22 px`), `applock-bg-toggle` (`21 px`), and `TrayCalendarPopup` checkboxes/rows (`18–21 px`).
  - **Acceptance criteria:** On `360×800` and `412×915` (PL/EN/DE, dark & light), Calendar month shows all 7 days with `scrollWidth <= clientWidth`, `allpages-bulk-bar` wraps with zero button overlap and stays above `mobile-pill`, `DrawingBoardModal` footer shows full labels without clipping, and every listed control passes `layoutProbe` `target-size` (`>= 44 px`); Android emulator E2E (`e2e-android`) green with 0 new and 0 stale allow-list entries.
  - **Test plan:** Failing Vitest/CSS regression tests + `360×800` & `412×915` before/after screenshots + `e2e-android` CI lane.

- [ ] **P2: Light-theme WCAG AA contrast on tag chips & Calendar Agenda time badges + `layoutProbe` `.sr-only` and inline gallery preview fixes**
  - **Scope:** `web/src/styles/tokens.css`, `web/src/rpc/transports/mock.ts`, `web/src/shell/layoutProbe.ts`, `web/src/shell/domItems.ts`, `web/src/styles/components.css`, `tests/android/layout-health-allow.json`.
  - **Problem:** (1) In light theme, `--brulion-tag-fg: #6a4bd6` on sunken `.page-props` yields `4.17:1 < 4.5:1` (`typed-prop-chip-tags-*`), and `--brulion-chip-reminder-fg: #8a5900` on `.calendar-agenda-list` yields `4.38:1 < 4.5:1` (`calendar-merged-agenda-entry > span.voice-meta`). (2) `layoutProbe.ts:401` (`isShown`) fails to skip `.sr-only` (1×1 `clip`) elements, causing false contrast findings on Intro step dots. (3) `ComponentGallery` static `data-placement="inline"` previews trigger false `clippedPopups` in `domItems.ts` (`POPUP_HEALTH_SELECTOR`) and render `.m10a-menu__item` at `32 px` on `data-mobile-shell="true"` without `pointer: coarse`.
  - **Acceptance criteria:** Light-theme tag chips and reminder/agenda time badges achieve `>= 4.5:1` on both `--brulion-bg` and sunken/elevated cards (deleting any obsolete allow-list entries); `layoutProbe` ignores visually-hidden `.sr-only` elements; `ComponentGallery` reports `clippedPopups: []` and `.m10a-menu__item` is `>= 44 px` under `data-mobile-shell="true"`.
  - **Test plan:** Failing Vitest tests for `layoutProbe` `.sr-only` skipping, `domItems` inline preview exclusion, and contrast math; desktop + `412×915` verification + `e2e-android` if `layout-health-allow.json` changes.

- [ ] **P2: Allow Tauri `--size WxH` landscape phone heights down to `360 px` (e.g. `844×390`)**
  - **Scope:** `src-tauri/src/tray.rs`.
  - **Problem:** `MIN_WINDOW_SIZE` in `tray.rs:44` is `(360.0, 480.0)` and `tauri.conf.json:27-28` sets `"minHeight": 480`, so launching `scripts/app-control.sh up --size 844x390` clamps the window to `844×480`, preventing true landscape phone-height QA.
  - **Acceptance criteria:** Explicit `--size WxH` allows heights down to `360 px` and calls `window.set_min_size` before `window.set_size` so `app state` and screenshots genuinely report `844×390`.
  - **Test plan:** Failing Rust unit test in `src-tauri/src/tray.rs` for `844x390` plus `tests/desktop/` E2E check confirming `window.height === 390`.

- [ ] **P3: UI polish & i18n parity — `CommandPalette` shortcut display, `LogsView` chip overflow, `Macros` language refresh, 820 px tablet rail labels, and CalDAV / conflict toast pluralization**
  - **Scope:** `web/src/shell/CommandPalette.tsx`, `web/src/shell/ShortcutField.tsx`, `web/src/styles/views/LogsView.css`, `web/src/store/appStore.ts`, `web/src/shell/AppShell.tsx`, `web/src/styles/app.css`, `web/src/views/SettingsCalDavCard.tsx`, `web/src/views/CalendarView.tsx`, `web/src/views/TasksView.tsx`, `web/src/i18n/{en,pl,de}.ts`, `rust/crates/brulion-app-shell/src/shell.rs`, `src-tauri/src/integrations.rs`.
  - **Problem:** (1) `CommandPalette.tsx:319-321` displays raw Tauri accelerator `CommandOrControl+Shift+Space` instead of `Ctrl+Shift+Space` / `⌘⇧Space`, truncating the description. (2) `LogsView.css:37-47` clips category chips (`io`/`system`/`app` unreachable) with a hidden scrollbar. (3) `Macros` dialog (`appStore.ts:7167-7168`, `AppShell.tsx:355`) shows built-in macros in the previous UI language on first open after switching language. (4) Tablet rail at `820 px` (`app.css:1009-1022`) breaks words mid-word (`Dokumentac/ja`, `Gewohnheit/en`). (5) Conflict toast (`shell.rs:6465-6468`) lacks plural forms (`Detected 1 conflict files` / `Wykryto 1 plików konfliktów`), and CalDAV sync toast (`integrations.rs:2876-2887`, `SettingsCalDavCard.tsx:412`, `CalendarView.tsx:600`, `TasksView.tsx:582`) shows untranslated English `Synced 1 calendar event(s)` in PL/DE interfaces.
  - **Acceptance criteria:** `CommandPalette` formats platform shortcuts cleanly; all `LogsView` category chips are reachable without hidden clipping; built-in macros refresh immediately on language change; tablet 820 px rail labels do not split words mid-word awkwardly; conflict and CalDAV sync toasts use proper `en`/`pl`/`de` pluralization with zero `(s)` strings (`docs/UI-COPY.md`).
  - **Test plan:** Failing unit tests (Vitest for `CommandPalette`, `Macros` language switch, `CalDav` pluralized toasts across `en`/`pl`/`de`; Rust test for conflict toast singular/plural) + desktop/820 px verification.
