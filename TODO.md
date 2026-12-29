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
  #1055–#1060 (0.54.0), #1062, #1063, #1211.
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

- [ ] **P1: Windows — now and then the app ends by itself within seconds of its start** *(seen in CI on three branches, 2026-12-25; WER `LocalDumps` + soak harness landed in #1169)*
  - **Scope:** what runs in `src-tauri/src/` around the first `app.bootstrap` (`lib.rs`, `notebook_windows.rs`, `tray.rs`, `webview_privacy.rs`, the window's first frame), `.github/workflows/desktop-e2e.yml`; the root cause is still open pending a captured crash dump.
  - **Done (#1169):** Static forensic audit of `7299c67ff` (#1057) and `src-tauri/` Windows startup paths confirmed all Windows-active changes in `#1057` are `#![forbid(unsafe_code)]` with tray/menu/window mutations dispatched onto the Win32 main thread; wired Windows Error Reporting (`LocalDumps\brulion.exe`, `DumpType = 2`) + `cdb.exe` triage + artifact upload into `.github/workflows/desktop-e2e.yml` and added `scripts/windows-startup-soak.mjs` (`--runs 2000`, NTSTATUS decoding, `.dmp` detection) with 7 tests in `tests/scripts/tst_windows_startup_soak.mjs`.
  - **Problem:** the desktop tests on Windows lost the app right after a start in jobs 159732493120 (#1067), 160030726272 (#1068), 160036483931 (#1064) and 160180070147 (#1086, which changes texts only), in four different test files; the branches share nothing there. Three times the exit code is known: twice 3221225477 (0xC0000005, an access violation), 1.4 and 1.7 s after the start, and once 3221226356 (0xC0000374, a corrupted heap), 1 s after it, each time just after "first app.bootstrap answered". On 2026-12-29, a matching post-bootstrap heap corruption also appeared once on **Linux** CI (`52490125908/job/162385951144`, `conflicts-and-replace.test.mjs:122`: `SIGABRT`, `malloc_consolidate(): unaligned fastbin chunk detected` right after `first app.bootstrap answered 556.8 ms after start`), suggesting a cross-platform native/FFI/WebView heap race rather than a Windows-only bug.
  - **Acceptance criteria:** a captured crash dump / backtrace identifies the faulty stack frame, the root cause is named and fixed (or the upstream library fault is reported and worked around), and at least 2,000 consecutive starts on Windows (`scripts/windows-startup-soak.mjs`) pass with zero crashes or `.dmp` files.
  - **Test plan:** triage the first captured `desktop-e2e-Windows` / `desktop-e2e-Windows-crash-dumps` minidump (or Linux core/ASAN reproducer), add a regression test for the root cause, and run `node scripts/windows-startup-soak.mjs --runs 2000` on Windows.

- [ ] **P3: small faults found in the independent reviews of 2026-12-23**
  - **Scope:** one line each; every point stands by itself and can be its own pull request.
  - **Problem:** each was seen in a scratch test, in the running app or in the code; most are older than the pull request they were found in.
    - Pages: the word count comes about 0.1 s after the text; in a window of 1200×800 with the side
      panel open it takes another line of the toolbar and pushes the text 41 px down. Keeping room for
      it is a choice of look: ask the owner.
    - Windows (#1057): when the process that draws a window dies while the app asks about a quit, the
      other windows keep the answer "Discard" and do not ask again (`subscribeQuitRequested` in
      `nativeBridge.ts`).
    - Windows (#1057): "Discard" given to a quit that waits for another window's answer also closes a
      window by its own button without a question (`mayLeaveWindow` and `keptTextIsLetGo` in
      `web/src/store/appStore.ts`).
    - Habits (#1049): `cleanup.trash` called by hand with a day's note does not take over the ticks
      that stand in this note only, as deleting the note does (`cleanup_trash` in `shell.rs` calls
      `sync_events`, not `sync_notes_gone`).
    - macOS (#1057): Quit in the Dock, logging out and shutting down end the app without asking about
      a text the Source editor could not save (⌘Q and the menu ask; `docs/TAURI.md`).
    - Notebooks (#1063): "Remove from list only" leaves the notebook's files and drops its drawings,
      comments, tables and PDF notes that are not saved, without a word (`deleteVault` in
      `web/src/store/appStore.ts` calls `forgetNotebookSessionDrafts` for this choice, too).
    - Forms (#1063): what is typed in a form of the calendar or the habits, in the title of a quick capture
      or in another dialog that asks before it closes (`useDiscardConfirm`) is not asked about at a quit.
  - **Acceptance criteria:** the point taken no longer happens, and its line here goes.
  - **Test plan:** for each point a test that fails before, in the suite of its own area.

- [ ] **P3: habits — a day of the journal and `.brulion/habits.json` still differ in rare cases** *(partial in #1193; `shell.rs` callers remain)*
  - **Scope:** `trash_restore`, `encryption_decrypt_note_permanently`, `conflicts_resolve` and encrypted daily-note rename in `rust/crates/brulion-app-shell/src/shell.rs` plus `resolve_conflict` in `rust/crates/brulion-app-shell/src/workspace_tools.rs` (after #1193 resolved `study.rs` and `docs/SYNTAX.md` items).
  - **Done (#1193):** (1) plain daily note rename, (4) tag-distinct habit resolution clarified in `docs/SYNTAX.md` and pinned, (5) `habits.toggle` retry idempotency, (6) app conflict-copy delete/move, (7) repeating check in-place update, and (8) bounded `CONFLICT_COPY_CACHE`.
  - **Problem:** remaining `shell.rs` / `workspace_tools.rs` gaps: (1) narrow `.mdenc -> .mdenc` daily note rename; (2) after a note goes to the trash and back (`trash_restore`), a check opened by hand stays done in the view until clicked there or another tick is saved; (3) a day taken back while its note is encrypted returns when the note is decrypted permanently (`encryption_decrypt_note_permanently`); (6) Sync Center conflict resolution (`conflicts_resolve` / `resolve_conflict`) dropping a tick only the discarded conflict copy had.
  - **Acceptance criteria:** each remaining `shell.rs` / `workspace_tools.rs` path gives the same day in the view, in the note, and on the command line, and its number here goes.
  - **Test plan:** Rust, in `tests/habits_in_the_journal.rs`: one fail-first test for each remaining point (2), (3), (6 Sync Center), and (1 `.mdenc -> .mdenc` rename).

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

- [ ] **P2: NixOS / WebKitGTK — eliminate per-block sequential `spell.check` IPC storm and `O(links × pages)` store churn in `BlockOutliner` & `TasksView`** *(Wave A frontend outliner/wikilink/spellCache/ResizeObserver completed in #1213; Wave B Rust batched `spell.check` & `runEditorCommand` coalescing remain)*
  - **Scope (Wave B remaining):** `web/src/store/appStore.ts:7196-7228`, `web/src/shell/BlockOutliner.tsx` (wire batched `spell.check` RPC), `rust/crates/brulion-app-shell/src/{methods,protocol,shell,spell_writing}.rs` (`SpellState::check_text:738-778`), `web/src/rpc/protocol.generated.ts`.
  - **Done (Wave A, #1213):** Viewport-scoped bounded LRU `spell.check` cache (`spellCache.ts`, wiped on App Lock / `encryptionLockRevision` / vault/language/dictionary change / `secret` unmount), `React.memo` on `BlockItem` and `InlineMarkdown` with visit-stable callbacks and shared frozen empty arrays, shared `WeakMap` O(1) wikilink lookup (`pageLookup.ts`) with lazy `<Menu>` / `<LinkHoverPreviewCard>` mounting across `BlockOutliner` and `TasksView`, and separated `BlockItem` `ResizeObserver` registration (`[editing]`) from height fitting.
  - **Problem:** Measured live in `brulion-tauri-0.58.0` on NixOS Wayland (123-note vault): opening a 500-block note with links takes `1,100 ms` to first text / `2,431 ms` to idle (`Note500Plain`: `104 ms` / `1,345 ms` vs `Note500Links`: `225 ms` / `1,902 ms`), opening 1,500 blocks takes `3,766 ms` to first text / `6,264 ms` to idle, clicking a block in 1,500 blocks takes `907 ms`, typing after `Enter` takes `3,844 ms`, `Ctrl+K` open/type/close takes `5,200 ms`, and warm switches to `Tasks` (~100–200 tasks) take `368–454 ms` to route / `836–877 ms` to idle. Verified causes in code: (1) `BlockOutliner.tsx:1215-1223` sends one sequential `spell.check` Tauri IPC call per block across all `visibleEntries` on open and on every edit (spellcheck defaults on in NixOS because `en_US`/`pl_PL`/`de_DE` Hunspell dictionaries are bundled), while `SpellState::check_text` (`spell_writing.rs:738-778`) constructs a fresh `SpellChecker` and rebuilds `self.personal_words(index)` on every call under `Mutex<AppBackend>`. (2) `BlockItem` (`BlockItem.tsx:764`) and `InlineMarkdown` (`InlineMarkdown.tsx:1715`) are un-memoized, receive fresh inline closures and `?? []` arrays per row (`BlockOutliner.tsx:5598-5750`), and attach ~22 Zustand subscriptions per block — including `WikiLinkWithMenu` (`InlineMarkdown.tsx:417-468`) and `LinkHoverPreview` (`LinkHoverPreview.tsx:62-99`), which each independently subscribe to `s.tree`, flatten `tree.folders`, and linearly scan all vault pages per link (`O(links × pages)`) while mounting a closed `<Menu>` per link. (3) `BlockItem.tsx:2563-2590` lists `draft` in `useLayoutEffect`'s dependencies, tearing down and recreating a `window.resize` listener and `ResizeObserver` and forcing a synchronous `el.style.height = 'auto'; el.scrollHeight` reflow on every keystroke. (4) `runEditorCommand` (`appStore.ts:7196-7228`) dispatches 7 concurrent derived RPCs (`tree.list`, `tasks.list`, `tags.list`, `page.{backlinks,outline,richBlocks}`, `stats.summary`) through the single `Mutex<AppBackend>` on every save, replacing `tree`/`tags`/`activePage` references and triggering a second full re-render across `AppShell`, `PageTree`, `PageView`, and every `BlockItem`/`InlineMarkdown`/`WikiLinkWithMenu`.
  - **Acceptance criteria:** (1) Spellchecking batches visible/changed blocks (single batched RPC or viewport-scoped cache; `SpellState` caches `personal_words` until the vault index changes and avoids re-checking unchanged blocks on single-block edits). (2) `BlockItem` and `InlineMarkdown` are memoized with stable callbacks; wikilink resolution uses one shared `Map` derived from `tree` (O(1) lookup per link, zero per-link `s.tree` subscriptions or mounted closed `<Menu>` trees; context menus open lazily via a shared handler). (3) `BlockItem` auto-resize separates `ResizeObserver`/`resize` registration (`[editing]`) from height fitting. (4) `runEditorCommand` coalesces/debounces derived refreshes and preserves unchanged `tree`/`tags` object references. (5) On NixOS Wayland with the same 500- and 1,500-block benchmark notes, clicking a block, typing after `Enter`, `Ctrl+K`, and warm `Tasks` switches drop below `150–200 ms`, and opening 1,500 blocks settles well under `500 ms`.
  - **Test plan:** Rust (`brulion-app-shell`): unit tests for batched `spell.check` and cached `personal_words` (Polish diacritics `ąćęłńóśźż`, cache invalidation on page/tag rename); Vitest: render-count regression tests proving a single-block edit in a 500-block `BlockOutliner` does not re-render sibling `BlockItem`s and `WikiLinkWithMenu` resolves links in O(1) without mounting N closed `<Menu>` subtrees; `tests/desktop`: live timing check on a 500-block note with links confirming fast open, click, and `Enter` + typing.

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
* **Done (Stage 1 so far):** live `brulion.app` state, commands, settings, and actions (#1223).

- [ ] **P2: extensions — a timer shows no countdown and never ends, `brulion.notify` answers `true` and shows nothing** *(Wave A Rust/Tauri/Android timer engine, persistence, rate limiting, notify, live events & `nativeBridge.ts` wrappers completed in #1242; Wave B `appStore.ts` & `ShellTimerBanner.tsx` wiring remain)*
  - **Done (Wave A, #1242):** clock-injectable `ExtensionTimerManager` in `src-tauri/src/extension_timers.rs` with persistence (`extensions/timers`), `reactions.rs` deduplication and Restricted Mode filtering, `extensions_vm.rs` re-arm/single-fire/`ext_vm_list_timers`/`ext_vm_stop_timer` and `reset_call()` leak fix, OK-only desktop timer actions in `brulion-app-notify`, isolated Android `TimerAlarms.kt` + Rust-only commands, 10/hr sliding-window `ExtensionNotifyLimiter` + vault-jailed `resolve_notify_page_path`, honest OS delivery reporting in `reminders.rs`, live `brulion://extension-timers` / `brulion://extension-notify` events, and typed `nativeBridge.ts` wrappers/subscriptions.
  - **Scope (Wave B remaining):** `web/src/store/appStore.ts`, `web/src/shell/ShellTimerBanner.tsx` (and `AppShell.tsx` / `ExtensionsView.tsx` wiring as needed), Vitest tests under `web/src/`, `tests/desktop/` E2E test.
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

- [ ] **P3: habits — one implementation: the app's screen runs the plugin, as the command line does** *(Wave A `plugins/nawyki` non-interactive `add`/`update`/`delete` commands completed in #1238; Wave B `study.rs` delegation & `HabitsView` remain)*
  - **Done (Wave A, #1238):** non-interactive structured `add`, `update`, and `delete` commands in `plugins/nawyki` (preserving surrounding Markdown, Polish diacritics `ąćęłńóśźż`, tag-distinct disambiguation, archive/pause, encrypted/read-only guards, canonical `hab-<16 hex>` IDs, locale-aware short weekdays, rebuilt `nawyki.wasm` + `SOURCE_SHA256`).
  - **Scope (Wave B remaining):** the habits part of `rust/crates/brulion-app-shell/src/study.rs` and the six `habits.*` methods, `web/src/views/{HabitsView,HabitFormModal}.tsx`. After #1027, #1049, #1057, and #1238.
  - **Problem:** habits are written twice: `plugins/nawyki` (4,027 lines) answers `brulion-cli habit …`, `study.rs` the app's screen. While #1201 aligned template ticking, `skipped` lowering, unclosed code/comment/bad-name guards, and tag-distinct habits between the two, `.brulion/habits.json` file-only days and sync-conflict copies still stay view-only due to the sandboxed plugin Host ABI, each fix still lands in one side only, and a page with `overrides: nawyki`, or a version an agent loads, changes nothing on the app's screen (read in the code).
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
  * **Wave 1 (low-conflict cleanup & docs):** Done — `brulion-qt*` ratchet (#1043), unreachable
    crates except `brulion-app-extensions` (#1048, #1052), and `docs/THREAT_MODEL.md` /
    `docs/ARCHITECTURE.md` / `docs/CODE.md` / `docs/EXTENSIONS.md` / user guides reconciliation.
  * **Wave 2 (UI stability ratchets):** Done — all 103 raw `z-index` literals replaced with
    `--brulion-z-*` tokens (#1198, `scaleRatchet` `zIndex = 0`) and all 36 hand-written
    `role="dialog"` sites migrated to `Modal` / semantic regions (#1214, #1228, `usageRatchet`
    `dialogs = 0`).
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

- [ ] **P3: Rust monoliths — split the seven largest `brulion-app-shell` and `src-tauri` files into focused submodules** *(partial: `acp_agents.rs` split completed in #1240; 6 monoliths remain)*
  - **Done (#1240):** `src-tauri/src/acp_agents.rs` split into focused submodules under `src-tauri/src/acp_agents/`.
  - **Scope (remaining):** `rust/crates/brulion-app-shell/src/{shell.rs (10,792 LOC), protocol.rs (8,448 LOC)}` and `src-tauri/src/{remote_threads.rs (14,973 LOC), ipc_server.rs (10,921 LOC), integrations.rs (8,968 LOC), extensions_vm.rs (7,904 LOC)}`. Land incrementally (one monolith per PR) after active QA and Stage 1 extension patches land.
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
* **Done (#1188):** `scripts/fetch-obsidian-help.py`, `docs/obsidian-help-index.json`,
  `docs/OBSIDIAN-CHECKLIST.md`, refreshed `docs/OBSIDIAN-PARITY.md`, and
  `tests/scripts/tst_obsidian_checklist.py` (186/186 `en/` pages audited clean-room).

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
* **Done (#1197):** F0 — persistent `Control` socket in `scripts/app-control-scenes.mjs` and
  9-file parallel `tests/web/wasm-app*.e2e.mjs` (`BRULION_WEB_WORKERS`, 3.80× speedup).

- [ ] **P2: UI flow testing (F1) — add opt-in fixed clock, in-place `resetForFlow`, motion suppression, and canonical `VaultSnapshot` fixtures for `brulion-wasm`** *(Wave A `src-wasm` fixed clock, atomic snapshot isolation, harness reset hooks & 9 canonical fixtures completed in #1224; Wave B `appStore.ts` `resetForFlow`, CSS motion suppression & Playwright warm-tab smoke test remain)*
  - **Scope (Wave B remaining):** `web/src/store/appStore.ts` (top-level `resetForFlow`), `web/src/styles/` (opt-in harness motion suppression), browser `Date` mirror hook in harness mode, and Playwright warm-tab smoke test under `tests/web/`.
  - **Done (Wave A, #1224):** `BrowserClock::set_fixed_utc_ms` / `WasmAppShell::set_fixed_clock_utc_ms` / `globalThis.__BRULION_WASM__.setFixedClock`, atomic `BrowserShell::import_snapshot_json` backend isolation (`src-wasm`), `setWasmFixedClock` / `wasmPersistence` harness bypass & timer cancellation / `resetJsErrorLog()` / `resetQaCoverage()` hooks, and all 9 timezone-deterministic `VaultSnapshot` v1 canonical fixtures in `tests/web/lib/flow-fixtures.mjs` (covered by `tests/scripts/tst_flow_fixtures.mjs`).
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

- [x] **P1: Linux GTK4 / Libadwaita — Wayland/X11 IME, Orca AT-SPI & full desktop E2E parity** *(completed in #1105, #1111, #1114, #1118, #1215; live physical IBus/fcitx5 IME & Orca speech output moved to `docs/MANUAL_CHECKS.md`)*
  - **Done (#1105, #1111, #1114, #1118, #1215):** Complete GTK4 4.14 + Libadwaita 1.5 shell, `dlsym("brulion_session_host_effect")`, zero phone-width `Adwaita-WARNING` messages (`412×915`), Wayland/X11 IME `GtkInputPurpose`/`GtkInputHints` + preedit reload protection, full Orca / D-Bus AT-SPI metadata/relations/states/`gtk_accessible_announce()` (109 interactive widgets audited, 0 unlabelled, verified under live `dbus-run-session` + `GTK_A11Y=atspi`), full desktop parity E2E (`test_gtk4_desktop_parity_e2e.c` + `test_gtk4_ime_atspi_e2e.c` in standalone Blood and hybrid Rust FFI modes), and `scripts/native-linux-pack.sh` (`.tar.gz`/`.deb`) live in `native-release.yml`.

- [x] **P1: Android Kotlin / Jetpack Compose — emulator E2E parity with `tests/android/` & F-Droid cutover** *(completed in #1107, #1113, #1119, #1227; physical-device TalkBack/Gboard IME QA and owner F-Droid recipe cutover sign-off moved to `docs/MANUAL_CHECKS.md`)*
  - **Done (#1107, #1113, #1119, #1227):** Wired `brulion_session_host_effect` JNI, `BrulionAlarmReceiver`, `BrulionGlanceWidgetProvider`, `OpenDocument` picker hook (zero forbidden manifest permissions), canonical `mobile-surface-manifest.json` `testTag` & localized EN/PL/DE TalkBack semantics across all 21 destinations / 20 Settings sections / 6 auxiliary views, `SessionViewModel` + non-secret `onSaveInstanceState` + synchronous `FLAG_SECURE`, live Skiko Compose + JNI `BrulionMobileManifestParityTest` (10/10 classes + 2-way pairwise option matrix), `androidx.compose.ui:ui-test-junit4` `BrulionMainActivityComposeTest`, hardened `scripts/native-android-build.sh` (`arm64-v8a`, matching Blood `v0.0.24`'s `android-arm64`-only target, canonical per-ABI `versionCode`, fail-closed APK permission audit) live in `native-release.yml`, and `.github/workflows/native-android-e2e.yml` (`macos-15` `arm64-v8a` emulator on `e2e-native-android` / `workflow_dispatch`). Production `packaging/fdroid/io.github.januszbit.brulion.yml` cutover waits on owner sign-off under `P2: Release cutover (v0.58.0+)`.

- [x] **P1: macOS & iOS SwiftUI — live Xcode/UI E2E & XCFramework static linking** *(completed in #1103, #1109, #1115, #1226; physical macOS/iOS XCFramework Xcode build, live VoiceOver speech & XCUITest moved to `docs/MANUAL_CHECKS.md`)*
  - **Done (#1103, #1109, #1115, #1226):** Wired `brulion_session_host_effect` via macOS `dlsym` + bundle auto-discovery and iOS `#if os(iOS)` static-linked `RTLD_DEFAULT` resolution (`scripts/build-ios-xcframework.sh`, opt-in `BRULION_XCFRAMEWORK_PATH` `.binaryTarget` in `Package.swift`), exhaustive 170-key EN/PL/DE VoiceOver accessibility catalog (`BrulionAccessibility.swift`, secret-redacted `BrulionVoiceOverAnnouncer`, Escape dismissal across all overlays), Polish IME & dirty-buffer protection, 8 new parity XCTest suites live on `macos-15` (`apple-swiftui-macos`), 10-check `check-swift-parity.py` + C11 header verification, and `scripts/native-macos-pack.sh` (`.app`/`.dmg`/`.tar.gz`) live in `native-release.yml`.

- [x] **P1: Windows WinUI 3 — UIA E2E parity & code signing** *(completed in #1104, #1110, #1114, #1117, #1220; live Windows Narrator/UIA inspection & Authenticode signing moved to `docs/MANUAL_CHECKS.md`)*
  - **Done (#1104, #1110, #1114, #1117, #1220):** Unpackaged self-contained `Brulion.WinUI.csproj` (`App.xaml`, `App.xaml.cs`, `app.manifest`), unsafe-free `brulion_session_host_effect`, `brulion_vault` Windows `\` root normalization (`#1118`), `scripts/native-windows-pack.ps1` (`.zip`) live in `native-release.yml`, complete Windows UIA metadata (`AutomationId`, localized EN/PL/DE `Name`/`HelpText`/`LabeledBy`, `LiveSetting` banners, `AppLockCoverOverlay`, `Escape` + 5 core accelerators), dirty-buffer quit/navigation guard, full desktop parity operations (`BrulionViewModel`), and `XDocument` XAML UIA audit + standalone/hybrid live `.NET 10` tests (`Brulion.Shell.Tests`).

- [ ] **P2: Release cutover (`v0.58.0+`) — ship native packages alongside Tauri v2, then retire `src-tauri/` once E2E parity completes**
  - **Done (Phase N4 & #1237):** `.github/workflows/native-release.yml` builds and verifies all four native UI packages (`brulion-native-0.58.0-*`), `tauri-release.yml` bundles them into the unified `v0.58.0` release alongside browser WASM, `brulion-cli`, Web Clipper, and F-Droid/Tauri compatibility assets, and pure offline Nix packaging for the Linux GTK4 native shell landed in `#1237`.
  - **Remaining:** All native interactive UI & Blood/Rust parity items below, and retiring `src-tauri/` once F-Droid and long-tail desktop/mobile E2E suites cut over.

#### Native Blood UI Live QA (`v0.58.0`, `3d943e61a`, 2026-12-28 — Linux GTK4 & Android Compose)

All items from this QA round are merged (`#1184`, `#1186`, `#1194`, `#1204`).

#### Native UI Interactive Parity & Dual-Backend Drift Audit (`e423b721e`, 2026-12-29)

Code audit of all four native platform shells (`blood/native-shells/*`, `mobile/`) and the Blood
backend (`blood/packages/brulion_shell/`) against the shipped Tauri v2 + React (`web/`) app on
`2026-12-29`. While the Phase N3–N4 accessibility, packaging, and smoke/E2E gates above landed,
major interactive UI and backend-parity gaps remain before `src-tauri/` can retire. (Tauri/WebKitGTK
smoothness Wave B and the intermittent Windows startup crash are tracked separately above;
virtualization `#1182`, WebKitGTK 60 FPS cap `#1196`, and outliner/wikilink memoization `#1213` are
already merged.)

- [ ] **P1: Apple SwiftUI — replace raw JSON dumps across sidebar tree, 18 domain views, and auxiliary dialogs with interactive SwiftUI UI**
  - **Scope:** `blood/native-shells/apple-swiftui/Sources/BrulionApp/{BrulionApp,BrulionViewModel}.swift`, `blood/native-shells/apple-swiftui/Sources/BrulionApp/Views/{CoreWorkspaceViews,PlanningAndKnowledgeViews,CodeAndToolsViews,AuxiliaryViews,SettingsViews}.swift`, `blood/native-shells/apple-swiftui/Tests/BrulionAppTests/BrulionAppParityTests.swift`, `blood/native-shells/apple-swiftui/scripts/check-swift-parity.py`.
  - **Problem:** Verified in code at `e423b721e`: 26 end-user UI surfaces render raw JSON strings via `Text(viewModel.*Json)` instead of interactive native controls: the workspace sidebar page tree (`BrulionApp.swift:92-97`, `sidebar.treeJson` — users cannot click a note in the tree to open it), `AllPagesView`/`SearchView`/`TagsView` (`CoreWorkspaceViews.swift:289,324,356`), `CalendarView`/`TasksView`/`FlashcardsView`/`HabitsView`/`GymView`/`CanvasView`/`BasesView`/`GraphView` (`PlanningAndKnowledgeViews.swift:21,60,92,124,156,195,227,293` — `TasksView` only offers a `"Toggle Sample"` button above raw `tasksJson`), `AttachmentsView`/`AgentsView`/`ProjectsView`/`ExtensionsView`/`ExtensionDetailView`/`PdfViewerView`/`WebViewerView` (`CodeAndToolsViews.swift:21,86,98,131,170,202,244,279`), `StartView`/`BackupsView`/`LogsView` (`AuxiliaryViews.swift:51,352,397`), and Settings outputs (`SettingsViews.swift:90,226,288`).
  - **Acceptance criteria:** (1) `BrulionViewModel` decodes Blood RPC/host JSON into typed Swift models (folders/pages, tasks, calendar items, due flashcards, habits, gym summaries, search hits, tags, bases, canvas/graph nodes & edges, attachments, agent threads, projects, extensions, backups, logs). (2) Sidebar renders a clickable folder/page tree opening any selected note; every domain view and auxiliary dialog renders interactive SwiftUI lists/controls (task checkboxes wired to `tasks.toggle`, clickable search/all-pages/tags rows, interactive calendar/flashcards/habits/gym/bases/agents/extensions/backups/logs UI, and live Canvas/Graph rendering) with zero raw `*Json` strings displayed in user-facing `Text(...)` views. (3) Preserves Nocny 2 / Papier 2 tokens, EN/PL/DE localization, Polish diacritics (`ąćęłńóśźż`), and VoiceOver accessibility identifiers.
  - **Test plan:** `check-swift-parity.py` adds a fail-first check rejecting raw `*Json` `Text(...)` bindings in production SwiftUI views; `BrulionAppParityTests.swift` exercises decoded typed models, sidebar note selection, task toggling, search hit opening, and Polish UTF-8 round-trips on `macos-15` (`apple-swiftui-macos`).

- [ ] **P1: Windows WinUI 3 — replace raw JSON page tree, single-payload panel, and dialogs with dedicated interactive WinUI 3 views**
  - **Scope:** `blood/native-shells/windows-winui3/{MainWindow.xaml,MainWindow.xaml.cs,BrulionViewModel.cs,BrulionDomainViewModels.cs}`, `blood/native-shells/windows-winui3/tests/Program.cs`.
  - **Problem:** Verified in code at `e423b721e`: the left sidebar renders `Text="{x:Bind ViewModel.TreeJson, Mode=OneWay}"` in a monospace `TextBlock` (`MainWindow.xaml:91`) instead of a clickable tree; all 20 non-editor destinations share a single 6-line raw JSON `TextBlock` (`ActiveViewPayloadJson` at `MainWindow.xaml:205`) beneath the editor with no dedicated interactive domain views; Settings and Inspector dump raw JSON (`ActiveSectionJson`, `TasksJson`, `EventsJson` at `MainWindow.xaml:264,275,283`); and `AuxiliaryButton_Click` (`MainWindow.xaml.cs:317`) opens `ContentDialog` with raw `Content = $"{desc.Description}\n\n{resp.Json}"` for `StartView`, `IntroView`, `ScanView`, `BackupsView`, and `LogsView`.
  - **Acceptance criteria:** (1) `BrulionViewModel` / `BrulionDomainViewModels` decode RPC/host responses into typed C# observable collections/models. (2) Left sidebar displays a clickable page/folder tree opening selected notes; switching destinations displays dedicated interactive WinUI 3 views (clickable All Pages / Search / Tags / Calendar rows, interactive Task checkboxes wired to `tasks.toggle`, Flashcards / Habits / Gym / Bases / Canvas / Graph / Attachments / Agents / Projects / Extensions UI); Settings sections and Auxiliary dialogs (`StartView`, `IntroView`, `ScanView`, `BackupsView`, `LogsView`) display structured localized controls with zero raw JSON shown in user-facing `TextBlock`s or `ContentDialog`s. (3) Preserves Nocny 2 / Papier 2 theme, EN/PL/DE localization, Polish UTF-8 (`ąćęłńóśźż`), and full UIA metadata.
  - **Test plan:** `Brulion.Shell.Tests` (`tests/Program.cs`, `.NET 10`) adds a fail-first XAML/C# audit rejecting raw `*Json` display bindings and `resp.Json` dialog dumps plus live tests verifying typed tree/task/search/domain view-model actions with Polish diacritics in standalone Blood and hybrid Rust FFI modes.

- [ ] **P1: Android Jetpack Compose — replace truncated raw JSON payloads across 10 domain views, Agents queue, Backups, and Logs with interactive Compose UI**
  - **Scope:** `mobile/shared/src/commonMain/kotlin/io/github/januszbit/brulion/mobile/{BrulionDestinationViews,BrulionAuxiliaryViews,BrulionCanonicalModels,BrulionMobileController,BrulionMobileI18n}.kt`, `mobile/shared/src/desktopTest/kotlin/io/github/januszbit/brulion/mobile/`.
  - **Problem:** Verified in code at `e423b721e`: `CanonicalDomainDestinationView` (`BrulionDestinationViews.kt:67,222`) dumps truncated raw JSON (`payload.ifBlank { "[]" }.take(1200)`) for 10 destinations (`Habits`, `Flashcards`, `Gym`, `Canvas`, `Bases`, `Attachments`, `Projects`, `Extensions`, `Extension`, `Pdf`); `AgentStreamQueueCard` (`BrulionDestinationViews.kt:286-288`) prints raw `state.agentThreadSnapshotJson.take(400)`; and `BackupsViewBody` / `LogsViewBody` (`BrulionAuxiliaryViews.kt:403,441-444`) render truncated raw JSON (`state.backupSummaryJson.take(1200)` and `state.diagnosticLogsJson.take(1500)`).
  - **Acceptance criteria:** (1) `BrulionMobileController` / `BrulionCanonicalModels` decode `habits`, `flashcards`, `gym`, `canvas`, `bases`, `attachments`, `projects`, `extensions`, `extension`, `pdf`, `agents`, `backups`, and `logs` responses into typed Kotlin models. (2) Each screen renders interactive Nocny 2 / Papier 2 Compose UI (habit toggle & streak cards, flashcard flip + FSRS grade controls, gym workout/set logging, interactive Bases/Canvas/Attachments/PDF lists, Agents thread & turn cards, Extension enable/run cards, Backups list with create/restore, filterable Logs list) with zero raw JSON dumped to end-user `Text(...)` composables. (3) Preserves `>= 44 dp` touch targets, EN/PL/DE TalkBack semantics, Polish diacritics (`ąćęłńóśźż`), and zero forbidden Android manifest permissions.
  - **Test plan:** `:shared:desktopTest` Skiko Compose tests exercising typed interactive controls on every replaced view (including Polish UTF-8 notes/habits/cards/backups) and asserting no raw JSON payloads leak into rendered semantics text trees; `verify-mobile-compose.sh` green.

- [ ] **P1: Blood vs Rust dual-backend drift — port missing data-safety/persistence invariants to `blood/packages/brulion_shell/` and expand automated Rust↔Blood differential parity**
  - **Scope:** `blood/packages/brulion_shell/{handlers_vault,handlers_domain,handlers_session,canonical_rpc,shell_tests}.blood`, `src-tauri/src/blood_engine.rs:71` (`BLOOD_ROUTED_METHODS`), `blood/ffi-bridge/` or dedicated Rust↔Blood differential test harness.
  - **Problem:** Verified in code at `e423b721e`: while all four native platform shells execute against `libbrulion_blood` (217 `NativeBlood` RPCs), only 11 RPCs (`BLOOD_ROUTED_METHODS` in `src-tauri/src/blood_engine.rs:71`) are differentially verified against Rust `brulion-app-shell` in `Shadow` mode. Concrete data-safety and persistence fixes already shipped in Rust are missing in Blood: (1) `page.create` (`handlers_vault.blood:969-1000`) checks only `s.index.pages.contains(key)` and does not prevent creating a plaintext `.md` sibling beside an encrypted `.mdenc`/`.encrypted` note (fixed in Rust `#1211`); (2) `bases.save` (`handlers_domain.blood:1495-1535`) unconditionally overwrites existing `.base` files via `std.sys.write_text` with no duplicate-create or compare-and-swap conflict guard; (3) `bookmarks.save` (`handlers_session.blood:252-269`) writes only to in-memory `s.bookmarks` without persisting `.brulion/bookmarks.json` to disk, 3-way merging concurrent edits, or rejecting corrupted files (`store_unreadable`, fixed in Rust `#1190`).
  - **Acceptance criteria:** (1) `blood/packages/brulion_shell/` refuses plaintext sibling creation/rename/move over existing `.mdenc`/`.encrypted` notes (case-insensitive & NFC/NFD), guards `bases.save` against silent overwrites and stale edits, and persists `.brulion/bookmarks.json` atomically with `store_unreadable` / 3-way merge safety matching Rust `brulion-app-shell`. (2) A differential Rust↔Blood test suite runs identical vault fixtures (including Polish diacritics `ąćęłńóśźż`, encrypted siblings, corrupted stores, habits, gym, and bases) through both `brulion-app-shell` and `libbrulion_blood` and fails CI on behavioral divergence across core mutating RPCs.
  - **Test plan:** Fail-first tests in `blood/packages/brulion_shell/shell_tests.blood` reproducing all three defects (`Dom.mdenc` + `page.create("Dom.md")`, `bases.save` overwrite, `bookmarks.save` disk reopen & corrupt JSON), plus a Rust↔Blood differential parity test running in `.github/workflows/blood.yml`.

- [ ] **P2: Linux GTK4 — replace plain `GtkTextView` and read-only domain lists with block outliner, inline Markdown, interactive workflows, and host-wired PDF/Extensions/Code views**
  - **Scope:** `blood/native-shells/linux-gtk4/src/views/{views_notes,views_knowledge,views_code_ext,views_aux}.c`, `blood/native-shells/linux-gtk4/src/{brulion_gtk_shell,brulion_gtk_controller}.{c,h}`, `blood/native-shells/linux-gtk4/tests/`.
  - **Problem:** Verified in code at `e423b721e`: even after `#1143`/`#1215`, the GTK4 shell remains far behind Tauri/`web/` in core interactive capabilities: (1) `build_page_editor_view` (`views_notes.c:663`) uses a plain `GtkTextView` with no block outliner, inline Markdown styling, clickable `[[wikilinks]]`/tags, callouts, tables, math, or inline rich blocks; (2) `flashcards`, `habits`, and `gym` (`views_notes.c:1177-1360`) are read-only summary lists with no FSRS card flip/rating controls, no habit day-check toggle, and no gym set logger; (3) `bases`, `canvas`, and `graph` (`views_knowledge.c:985-1050`) are read-only text/static previews, and `pdf` (`views_knowledge.c:1080-1096`) shows a static metadata-only banner instead of calling the already-wired `brulion_session_host_effect` `pdf_render_page` runtime; (4) `agents`, `projects`, `extensions`, and `extension` (`views_code_ext.c:74-260`) render non-activatable rows with no Code mode git-diff/PTY view and no declarative extension ViewTree renderer; (5) `DrawingBoard` (`views_aux.c:970`) is a minimal 3-color freehand stroke canvas rather than an Excalidraw-compatible vector editor.
  - **Acceptance criteria:** Delivered cleanly in scoped waves without regressions to AT-SPI/IME/Nocny 2: (1) interactive block outliner / Markdown editor with clickable `[[wikilinks]]`, inline formatting, block indent/outdent/reorder, and task checkboxes; (2) interactive `Flashcards` (flip + FSRS grade), `Habits` (today/history toggle), `Gym` (set logging & plan start), and editable `Bases` table; (3) `Pdf` view rendering pages via `brulion_session_host_effect` (failing closed cleanly only when no renderer binary exists), interactive `Canvas`/`Graph` pan/zoom/node activation, declarative extension ViewTree renderer, Code mode git-diff/PTY panel, and Excalidraw shape/selection tools in `DrawingBoard`.
  - **Test plan:** Incremental GTK4 E2E tests (`test_gtk4_desktop_parity_e2e.c` / `test_gtk4_gui_e2e.c` under `Xvfb` with `G_DEBUG=fatal-criticals`) verifying Polish UTF-8 (`ąćęłńóśźż`) block editing, wikilink navigation, flashcard grading, habit toggling, gym set logging, Bases editing, PDF render invocation, and extension view actions persisted to disk.

- [ ] **P2: Android Compose, Apple SwiftUI & Windows WinUI 3 — reach rich editor, PDF, Excalidraw, Bases, Canvas, Extensions & Code mode parity with Tauri/`web/`**
  - **Scope:** `mobile/shared/src/commonMain/kotlin/io/github/januszbit/brulion/mobile/{BrulionMobileApp,BrulionAuxiliaryViews,BrulionDestinationViews}.kt`, `blood/native-shells/apple-swiftui/Sources/BrulionApp/Views/{CoreWorkspaceViews,PlanningAndKnowledgeViews,CodeAndToolsViews,AuxiliaryViews}.swift`, `blood/native-shells/windows-winui3/{MainWindow.xaml,MainWindow.xaml.cs,BrulionViewModel.cs}`. Depends on the three P1 raw-JSON replacement items above.
  - **Problem:** Verified in code at `e423b721e`: note editing across the remaining three native shells is still plain-text or minimal line editing (`BrulionMobileApp.kt:2092-2205` basic line `BasicTextField`, `CoreWorkspaceViews.swift:187-255` plain `TextEditor`, `MainWindow.xaml:185-198` plain `<TextBox>`) without block-outliner folding/reordering, inline Markdown formatting, clickable `[[wikilinks]]`, tables, callouts, math, or inline rich blocks; and all three platforms lack interactive PDF page rendering (wired to `brulion_session_host_effect`), Excalidraw shape/selection/stylus tools, editable Bases grids, interactive Canvas/Graph manipulation, declarative extension ViewTree rendering, and Code mode PTY/git-diff views required for 100% parity before retiring `src-tauri/` (`docs/DECISIONS.md`, 2026-12-27).
  - **Acceptance criteria:** In per-platform incremental waves (Android Compose, Apple SwiftUI, Windows WinUI 3), reach functional parity with `web/` across: (1) block outliner with inline Markdown, clickable `[[wikilinks]]`, and rich blocks; (2) interactive `PDF` page rendering via `brulion_session_host_effect` (honest fail-closed when unavailable); (3) Excalidraw-compatible vector drawing tools, editable `Bases` tables, interactive `Canvas`/`Graph`, declarative extension ViewTree renderer, and Code mode git-diff/PTY panels; preserving Nocny 2 / Papier 2 tokens, EN/PL/DE localization, and platform accessibility.
  - **Test plan:** Per-platform automated parity suites (`:shared:desktopTest` + `BrulionMainActivityComposeTest` on Android, `BrulionAppParityTests.swift` on `macos-15`, `Brulion.Shell.Tests` on `.NET 10`) exercising each wave's interactive workflows with Polish UTF-8 (`ąćęłńóśźż`) data and disk persistence.
