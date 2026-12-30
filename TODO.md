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

- [ ] **P1: Windows — `split_acp_command` strips backslashes from custom ACP agent paths and `pooled-vault-isolation.test.mjs` mismatches `/` vs `\` vault paths** *(verified in Desktop E2E Windows CI job `162914377992` on #1289)*
  - **Scope:** `src-tauri/src/acp_agents/discovery.rs` (`split_acp_command` lines 167–230), `src-tauri/src/acp_agents/tests/discovery_protocol.rs`, `tests/desktop/pooled-vault-isolation.test.mjs` (line 166).
  - **Problem:** Two Windows defects break `Desktop E2E (Windows)` on `main` (370/372 passing): (1) `split_acp_command` in `src-tauri/src/acp_agents/discovery.rs:188-221` treats every unquoted `\` as a POSIX shell escape character even for Windows paths (`C:\hostedtoolcache\windows\node\22.24.0\x64\node.exe` becomes `C:hostedtoolcachewindowsnode22.24.0x64node.exe`), causing custom ACP agents with Windows absolute paths to fail with `is not installed on PATH` (`tests/desktop/agents-quit-other-notebook.test.mjs:92`); (2) `tests/desktop/pooled-vault-isolation.test.mjs:166` asserts strict string equality between `await app.vault()` (normalized `/` separators: `C:/Users/.../pool/notebook-1`) and `lease.profile.vault` (native `\` separators: `C:\Users\...\pool\notebook-1`).
  - **Acceptance criteria:** (1) `split_acp_command` preserves Windows drive/UNC/directory backslashes (both unquoted and quoted, including paths with spaces and Polish diacritics `ąćęłńóśźż`) without regressing POSIX quote/escape behavior, so custom ACP agents configured with Windows paths resolve and launch cleanly on Windows (`agents-quit-other-notebook.test.mjs` passes). (2) `pooled-vault-isolation.test.mjs:166` compares canonicalized / separator-normalized vault paths so it passes on Linux, macOS, and Windows.
  - **Test plan:** Rust fail-first unit tests in `src-tauri/src/acp_agents/tests/discovery_protocol.rs` covering Windows paths (`C:\hostedtoolcache\...\node.exe`, quoted `"C:\Program Files\Żółć\agent.exe"`, UNC `\\server\share\agent.exe`) alongside existing POSIX quoting cases; Node unit/syntax check on `tests/desktop/pooled-vault-isolation.test.mjs`; CI `Desktop E2E (Windows)` green.

- [ ] **P1: Windows — now and then the app ends by itself within seconds of its start** *(seen in CI on three branches, 2026-12-25; WER `LocalDumps` + soak harness landed in #1169)*
  - **Scope:** what runs in `src-tauri/src/` around the first `app.bootstrap` (`lib.rs`, `notebook_windows.rs`, `tray.rs`, `webview_privacy.rs`, the window's first frame), `.github/workflows/desktop-e2e.yml`; the root cause is still open pending a captured crash dump.
  - **Done (#1169):** Static forensic audit of `7299c67ff` (#1057) and `src-tauri/` Windows startup paths confirmed all Windows-active changes in `#1057` are `#![forbid(unsafe_code)]` with tray/menu/window mutations dispatched onto the Win32 main thread; wired Windows Error Reporting (`LocalDumps\brulion.exe`, `DumpType = 2`) + `cdb.exe` triage + artifact upload into `.github/workflows/desktop-e2e.yml` and added `scripts/windows-startup-soak.mjs` (`--runs 2000`, NTSTATUS decoding, `.dmp` detection) with 7 tests in `tests/scripts/tst_windows_startup_soak.mjs`.
  - **Problem:** the desktop tests on Windows lost the app right after a start in jobs 159732493120 (#1067), 160030726272 (#1068), 160036483931 (#1064) and 160180070147 (#1086, which changes texts only), in four different test files; the branches share nothing there. Three times the exit code is known: twice 3221225477 (0xC0000005, an access violation), 1.4 and 1.7 s after the start, and once 3221226356 (0xC0000374, a corrupted heap), 1 s after it, each time just after "first app.bootstrap answered". On 2026-12-29, a matching post-bootstrap heap corruption also appeared once on **Linux** CI (`52490125908/job/162385951144`, `conflicts-and-replace.test.mjs:122`: `SIGABRT`, `malloc_consolidate(): unaligned fastbin chunk detected` right after `first app.bootstrap answered 556.8 ms after start`), suggesting a cross-platform native/FFI/WebView heap race rather than a Windows-only bug.
  - **Acceptance criteria:** a captured crash dump / backtrace identifies the faulty stack frame, the root cause is named and fixed (or the upstream library fault is reported and worked around), and at least 2,000 consecutive starts on Windows (`scripts/windows-startup-soak.mjs`) pass with zero crashes or `.dmp` files.
  - **Test plan:** triage the first captured `desktop-e2e-Windows` / `desktop-e2e-Windows-crash-dumps` minidump (or Linux core/ASAN reproducer), add a regression test for the root cause, and run `node scripts/windows-startup-soak.mjs --runs 2000` on Windows.

- [ ] **P3: small faults found in the independent reviews of 2026-12-23** *(partial: Notebooks #1063 fixed in #1064; Windows #1057 `subscribeQuitRequested` reset fixed in #1294; Forms #1063 fixed in #1298)*
  - **Scope:** one line each; every point stands by itself and can be its own pull request.
  - **Problem:** each was seen in a scratch test, in the running app or in the code; most are older than the pull request they were found in.
    - Pages: the word count comes about 0.1 s after the text; in a window of 1200×800 with the side
      panel open it takes another line of the toolbar and pushes the text 41 px down. Keeping room for
      it is a choice of look: ask the owner.
    - Windows (#1057): "Discard" given to a quit that waits for another window's answer also closes a
      window by its own button without a question (`mayLeaveWindow` and `keptTextIsLetGo` in
      `web/src/store/appStore.ts`).
    - Habits (#1049): `cleanup.trash` called by hand with a day's note does not take over the ticks
      that stand in this note only, as deleting the note does (`cleanup_trash` in `shell.rs` calls
      `sync_events`, not `sync_notes_gone`).
    - macOS (#1057): Quit in the Dock, logging out and shutting down end the app without asking about
      a text the Source editor could not save (⌘Q and the menu ask; `docs/TAURI.md`).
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

* **Done (#1182, #1196, #1213, #1241):** virtualization (`#1182`), WebKitGTK 60 FPS cap (`#1196`), Wave A viewport-scoped `spellCache.ts`, `React.memo` on `BlockItem`/`InlineMarkdown`, shared `WeakMap` O(1) wikilink lookup (`pageLookup.ts`), and separated `ResizeObserver` (`#1213`), plus Wave B batched `spell.checkBatch` RPC and `appStore.ts` `runEditorCommand` refresh coalescing (including `navigate()` `derivedRefreshGuard` fix, `#1241`).

- [ ] **P2: NixOS / Linux Tauri — evaluate and switch to a more performant rendering engine than WebKitGTK** *(Wave A benchmark harness & evaluation report completed in #1286; Wave B awaits owner sign-off on Option A/B/C/D in `docs/LINUX-WEBVIEW-EVALUATION.md`)*
  - **Done (Wave A, #1286):** added reproducible Node benchmark harness `scripts/bench-linux-webview.mjs` (7 unit tests in `tests/scripts/tst_bench_linux_webview.mjs`, wired into `script-tests.yml`) and live 3-trial Xvfb + Wayland (`/dev/igpu-render`) evaluation report `docs/LINUX-WEBVIEW-EVALUATION.md` across `brulion-tauri-0.58.0`, `webkitgtk_4_1`, `webkitgtk_6_0`, `ungoogled-chromium 159`, and `brulion-gtk4-0.58.0` (ruling out Option B `webkitgtk_6_0` and Option C Servo/Verso/Blitz/WPE/Electron, detailing Option A `tauri-runtime-cef` Tauri 3.0-alpha / binary-blob / codec / RSS costs, and recommending Option D — accelerating the native Linux GTK4 `.#brulion-gtk4` cutover at `239.65 MiB` Wayland RSS and `1,009.90 MiB` Nix closure).
  - **Scope (Wave B, awaiting owner sign-off):** `src-tauri/Cargo.toml`, `src-tauri/src/{lib,webview_presentation,webview_capture,webview_recovery,media_linux}.rs`, `nix/packages/{tauri,desktop-runtime-inputs,ci-app-wrap}.nix`, `nix/modules/impl/desktop.nix`, `docs/{TAURI,NIXOS,DECISIONS}.md`.
  - **Problem:** Even after list virtualization (`#1182`), lifting the WebKitGTK 60 FPS cap (`#1196`), outliner/wikilink memoization (`#1213`), and batched `spell.checkBatch` / refresh coalescing (`#1241`), the shipped NixOS/Linux Tauri v2 desktop binary still runs on `webkitgtk_4_1` (GTK3 + WebKitGTK via `wry`), which remains a performance and smoothness bottleneck for scrolling, compositing, high-refresh-rate Wayland displays, and memory usage compared to alternative rendering engines (while controlled A/B tweaks like `MALLOC_ARENA_MAX`, `.shell-sheet` `border-radius`, and `WEBKIT_DISABLE_DMABUF_RENDERER=1` did not solve it).
  - **Acceptance criteria:** (1) Benchmark and compare viable higher-performance rendering engines for the NixOS/Linux Tauri v2 build (e.g., Chromium Embedded Framework via Tauri v2 CEF runtime `tauri-runtime-cef`, WebKitGTK 6.0 / GTK4 / alternative `wry` backend if supported, or NixOS-packaged accelerated engine variants) against the current `webkitgtk_4_1` baseline on reproducible metrics: scroll/frame latency on 500- and 1,500-block notes, cold start, RSS, Wayland HiDPI/high-refresh smoothness, Nix closure size, MIT / `rust/deny.toml` license compliance, and `docs/THREAT_MODEL.md` isolation/custom-protocol security. (2) Present the benchmark table and trade-offs (including effort vs the parallel native Linux GTK4 shell cutover in `docs/DECISIONS.md`) for owner sign-off, and once an engine is chosen, wire it cleanly into `src-tauri/` and `nix/packages/tauri.nix` while preserving `asset://` media playback, remote-control screenshot capture (`webview_capture.rs`), renderer crash recovery (`webview_recovery.rs`), Polish IME/diacritics (`ąćęłńóśźż`), and pure offline Nix builds. (3) Document the benchmark results and final runtime choice in `docs/TAURI.md`, `docs/NIXOS.md`, and `docs/DECISIONS.md`.
  - **Test plan:** Reproducible before/after benchmark comparing `webkitgtk_4_1` vs candidate engine(s) (500- and 1,500-block open/scroll latency and RSS); `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked --workspace`, and `cargo deny` in `src-tauri/`; `nix flake check -L --no-build` and `nix build .#brulion`; full `scripts/desktop-test.sh` pass on Linux (including screenshots, Polish text `ąćęłńóśźż`, and embedded media).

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
* **Done (Stage 1 so far):** live `brulion.app` state, commands, settings, and actions (#1223), persistent extension timers and `brulion.notify` (#1242, #1247), extension input rules, tag styles, `replaceView("journals", …)`, and replacement parameters (#1249), and all 11 extension UI contribution slots, rich `CommandContext`, full `BRULION_ICONS` lookup, and suggested command shortcuts (#1281).

- [ ] **P2: extensions inside a note — a macro shows its name instead of its value, a view block never finishes, panels and template variables do nothing**
  - **Scope:** `web/src/shell/{InlineMarkdown,InlineRichBlock,Inspector}.tsx`, `expandMacro` in `web/src/store/appStore.ts`, `rust/crates/brulion-app-shell/src/{rich_blocks,obsidian_features,lifecycle}.rs`, `src-tauri/src/extensions_vm.rs`, `rust/crates/brulion-app-extensions/src/macros.rs`.
  - **Problem:** (1) `{{ext:silownia/rekord Przysiad}}` reads "Siłownia: rekord": the chip draws the two names (`InlineMarkdown.tsx:263`) and nothing calls `expandMacro`. (2) A ```` ```view ```` block with `extension/view` is taken for an Obsidian base (`InlineRichBlock.tsx:243`), while `rich_blocks.rs:497` reads only `base`: it says "Widok bazy — Renderowanie…" for good. (3) A view with `panel` is shown nowhere, the day's checks of the habits (`plugins/nawyki`, view `dzien`) neither. (4) `{{extension/variable}}` in a template is written into the new page as it is: `expand_template_text` (`obsidian_features.rs:2087`) asks no extension.
  - **Acceptance criteria:** a macro shows its value, computed again when what it read changes, and its error or missing approval as `docs/EXTENSIONS.md` says; a view block is the view itself, its controls work; a panel is in the inspector (the drawer on a phone) and left out when empty; a variable is filled where a template is inserted, a page is made from one and a day starts from one; reading mode and the exports show the same. The limits of "Sandbox and limits" hold: 200 macros in a note do not hold up its first frame.
  - **Test plan:** Rust: values, a time limit, an unknown name, Polish arguments, a template with `ąćęłńóśźż`; Vitest for each state of the chip and the block; `tests/desktop`: one note with a macro and a view block, a tick in the block read from the file, a page made from a template.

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

- [ ] **P3: gym — one implementation: the app's screen runs the plugin** *(Wave A `plugins/silownia` non-interactive `summary`/`log-set`/`start-plan`/`toggle-exercise`/`exercises` + hardened `weight` commands completed in #1301; Wave B `gym.rs` delegation & `GymView` remain)*
  - **Done (Wave A, #1301):** non-interactive structured `summary`, `log-set`, `start-plan`, `toggle-exercise`, and `exercises` commands plus hardened `weight` in `plugins/silownia` (preserving CRLF/LF, surrounding Markdown, Polish keys/diacritics `ąćęłńóśźż`, decimal comma, `kg`/`lb`, `loses_explicit_weight` guard, rebuilt `silownia.wasm` + `SOURCE_SHA256`, 20/20 checks green).
  - **Scope (Wave B remaining):** `rust/crates/brulion-app-shell/src/{gym,gym_media}.rs` and the six `gym.*` methods, `web/src/views/{GymView,GymExerciseMedia}.tsx`. Last of the three, after #1028, #1039, #1055, and #1301.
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

- [ ] **P3: IPC & bridges — split `nativeBridge.ts` (12,225 lines) and `mock.ts` (11,560 lines) and type-generate the Tauri command contract** *(partial: Slice 1 `mock.ts` split completed in #1292; Slice 2 `nativeBridge.ts` split completed in #1302; Slice 3 typed Tauri command contract remains)*
  - **Done (Slice 1, #1292):** split `web/src/rpc/transports/mock.ts` (12,018 lines → 64-line composition entry point) into 17 cohesive acyclic domain submodules under `web/src/rpc/transports/mock/` (all <1,500 lines) with compile-time-exhaustive `MockHandlerMap`, 7/7 exact exported symbol parity, and updated `web/src/styles/tokenHygiene.test.ts` allowlist (`npm --prefix web run check`, `build`, `tst_ipc_parity.py`, Chromium & Desktop E2E green).
  - **Done (Slice 2, #1302):** split `web/src/rpc/nativeBridge.ts` (13,164 lines → 22-line barrel re-export entry point) into 18 cohesive acyclic domain submodules under `web/src/rpc/nativeBridge/` (17 public + `internal.ts`, all <1,500 lines) with exact 779/779 exported symbol parity, updated `tests/scripts/tst_ipc_parity.py` & `tst_ci_coverage.py` (275 app commands, 43 Android commands, 313 `invoke()` sites), and remapped `web/src/test/swallowedErrors.baseline.ts` (`[20, 24]` unchanged; all 13 CI checks including Chromium & Desktop E2E green).
  - **Scope (remaining, Slice 3):** `web/src/rpc/nativeBridge/`, `src-tauri/src/lib.rs` (275 `#[tauri::command]` endpoints), `rust/crates/brulion-rpc-tsgen` (or sibling Tauri TS generator), `tests/scripts/tst_ipc_parity.py`, `docs/TAURI.md`.
  - **Problem:** Alongside the 229 schema-generated JSON-RPC methods in `brulion-app-shell`, `src-tauri/` exposes 266 `#[tauri::command]` endpoints wired through a hand-maintained 12,225-line `nativeBridge.ts` and an 11,560-line `mock.ts`, checked by regex (`tst_ipc_parity.py`) instead of compiler-generated types, while host-independent logic drifts between desktop and `src-wasm`.
  - **Acceptance criteria:** `nativeBridge.ts` and `mock.ts` are split into domain modules behind barrel re-exports; Tauri command argument and return types are generated from Rust (with host-independent commands folded into `brulion-app-shell` where appropriate) and guarded by a freshness check in CI matching `protocol.generated.ts`; `docs/TAURI.md` states the boundary between `brulion-app-shell` RPC and host-only Tauri commands.
  - **Test plan:** `tests/scripts/tst_ipc_parity.py`, `npm --prefix web run check` (`nativeBridge.test.ts`, `protocolParity.test.ts`), `src-tauri/` and `src-wasm/` builds/tests, `scripts/desktop-test.sh`, and `scripts/web-test.sh`.

- [ ] **P3: Rust monoliths — split the seven largest `brulion-app-shell` and `src-tauri` files into focused submodules** *(partial: `acp_agents.rs` split in #1240, `remote_threads.rs` split in #1239, `integrations.rs` split in #1276, `extensions_vm.rs` split in #1285; 3 monoliths remain)*
  - **Done (#1240, #1239, #1276, #1285):** `src-tauri/src/acp_agents.rs` split into focused submodules under `src-tauri/src/acp_agents/`, `src-tauri/src/remote_threads.rs` split into focused submodules under `src-tauri/src/remote_threads/`, `src-tauri/src/integrations.rs` split into focused submodules under `src-tauri/src/integrations/`, and `src-tauri/src/extensions_vm.rs` split into 22 focused submodules under `src-tauri/src/extensions_vm/`.
  - **Scope (remaining):** `rust/crates/brulion-app-shell/src/{shell.rs (10,792 LOC), protocol.rs (8,448 LOC)}` and `src-tauri/src/ipc_server.rs (10,921 LOC)`. Land incrementally (one monolith per PR) after active QA and Stage 1 extension patches land.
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
* **Done (#1197, #1224, #1252, #1253, #1263, #1277, #1282):** F0 — persistent `Control` socket in `scripts/app-control-scenes.mjs` and 9-file parallel `tests/web/wasm-app*.e2e.mjs` (`BRULION_WEB_WORKERS`, 3.80× speedup). F1 — `BrowserClock::set_fixed_utc_ms`, atomic `BrowserShell::import_snapshot_json` isolation, 9 canonical `VaultSnapshot` v1 fixtures (`#1224`), opt-in `?flowHarness=1` / `flowHarness.ts` synchronized `Date` mirror, `resetForFlow(snapshotJson, opts?)` + `flowResetEpoch` in `appStore.ts`, `:root[data-flow-no-motion='true']`, fail-first `flowHarness.test.tsx`, and Playwright warm-tab `tests/web/wasm-app-flow-reset.e2e.mjs` (`#1252`). F2 — declarative `flow-spec.v1` schema, warm-tab parallel runner (`tests/web/flow-runner.mjs`), `flow-gates.mjs`, 22 core flows covering 100% browser destinations/settings/overlays and 92/92 2-way pairwise matrix, `tst_flow_runner.mjs` (23/23), and CI integration in `web-e2e.yml` / `script-tests.yml` (`#1253`). F3 — opt-in scripted ACP browser harness (`web/src/rpc/scriptedAcpHarness.ts`), `--frames` / `--visual-diff` filmstrip reporting, `code-agent-session` fixture, and 3 `AgentsView` declarative flow specs (`#1263`). F4 — opt-in `BRULION_E2E_POOL=1` `command test-pool-reset <folder>` in `src-tauri/src/ipc_server.rs` (7 unit tests), `AppPool` + `FRESH_ONLY` policy guardrails (`tests/desktop/lib/{pool,pool-run,pool-entry}.mjs`, 15 unit tests in `pool-policy.test.mjs`), `scripts/desktop-test.sh --pool` / `--reverse`, 6 opted-in stateless suites, and live A→B→B→A / reversed B→A→A→B isolation suite `pooled-vault-isolation.test.mjs` (`#1282`). F5 — opt-in Node 22 `brulion-wasm` Vitest transport (`scripts/wasm-node-build.sh`, `web/src/test/wasmNodeTransport.ts`, `wasm:build:node` / `test:wasm`, `docs/WASM.md`), fail-loud `BRULION_REQUIRE_WASM_VITEST=1`, and real `brulion-wasm` integration suites `wasmNodeBases.test.ts` and `wasmNodeEncryption.test.ts` (`#1277`).

### Agent verification loop hardening (lean, fast & formal)

Requested by the owner on 2026-12-30 (building on the completed `Fast UI flow specification &
validation` F0–F5 foundation): keep Brulion's agent verification loop lean, fast, and robust by
pruning mock-heavy/brittle frontend tests in favor of the real `brulion-wasm` Node harness, adding
exhaustive bounded state-space model checking for critical Rust state machines, adding
property-based testing to `web/`, and profiling/expanding warm-pool speedups across `web/`,
`tests/desktop/`, and CI.

* **Order & gating.** Respect the active **Post-UI Independent Live QA** feature freeze: none of
  these items jump ahead of P0/P1 live QA defects. Land one focused, independently verified PR per
  item.
* **What does not change.**
  * No weakening of `#![forbid(unsafe_code)]`, `rust/deny.toml` MIT-compatible license checks,
    design-token / accessibility ratchets (`DESIGN.md`), or `docs/THREAT_MODEL.md` invariants.
  * No green stubs or silently skipped suites: new WASM-backed Vitest suites run fail-loud under
    `BRULION_REQUIRE_WASM_VITEST=1` in CI, and every formal/property suite keeps deterministic
    bounds safe for constrained hosts (3.7 GB RAM Raspberry Pi 4).

- [ ] **P2: verification (lean) — prune implementation-coupled `web/` tests and migrate high-value RPC/store suites off `mock/` onto `wasmNodeTransport`**
  - **Scope:** `web/src/**/*.test.{ts,tsx}` (470 test files), `web/src/rpc/transports/mock/` (12,816 lines across 17 submodules + `web/src/rpc/transports/mock.ts`), `web/src/test/wasmNodeTransport.ts`, `web/package.json` (`test:wasm`), `.github/workflows/{web,web-e2e}.yml`, `tests/web/flows/`.
  - **Problem:** `web/` has grown to 470 test files backed by a 12,816-line hand-maintained mock backend (`web/src/rpc/transports/mock/`) that duplicates Rust `brulion-app-shell` semantics and can drift from production behavior, while the real in-memory `brulion-wasm` Node harness (`web/src/test/wasmNodeTransport.ts`, shipped in F5 #1277) is exercised by only 2 integration suites (`wasmNodeBases.test.ts`, `wasmNodeEncryption.test.ts`) and `npm --prefix web run test:wasm` is not yet run in CI. Brittle tests coupled to DOM/CSS internals or mock-only quirks slow every agent iteration without catching real backend/UI regressions.
  - **Acceptance criteria:** (1) Audit `web/src/**/*.test.{ts,tsx}` and prune or consolidate brittle implementation-coupled tests (asserting internal markup/CSS implementation details or mock-only quirks without verifying user-visible contracts) while preserving every behavioral, regression, design-token, and accessibility invariant. (2) Migrate high-drift stateful RPC/store suites (journal, habits, tasks, search, sync conflicts, notebook switching, encryption) onto `wasmNodeTransport.ts` (or declarative `tests/web/flows/*.flow.json` where real layout matters), removing dead mock code from `web/src/rpc/transports/mock/`. (3) Wire `BRULION_REQUIRE_WASM_VITEST=1 npm --prefix web run test:wasm` into `.github/workflows/web-e2e.yml` so real-backend Vitest suites execute on every PR. (4) Report before/after test-file count, `mock/` LOC, and `vitest run` wall time in the PR description.
  - **Test plan:** `npm --prefix web run check`, `npm --prefix web run wasm:build:node && npm --prefix web run test:wasm`, `npm --prefix web run build`, `scripts/web-test.sh`, and fail-first verification confirming that a deliberately broken Rust/store invariant fails the migrated `wasmNodeTransport` suite.

- [ ] **P2: verification (formal) — add exhaustive bounded state-space model checking (Rust `stateright` / TLA+) for sync, habits consistency, and encrypted-note lock races**
  - **Scope:** `rust/Cargo.toml`, `rust/deny.toml`, `rust/crates/brulion-sync/{Cargo.toml,src/{syncengine,conflicts,merge,encryptingtransport}.rs,tests/}`, `rust/crates/brulion-app-shell/{Cargo.toml,src/{shell,study,security,workspace_tools}.rs,tests/}`, `docs/ARCHITECTURE.md`, `.github/workflows/rust.yml`.
  - **Problem:** `proptest` (`rust/crates/brulion-sync/tests/engine_props.rs`, etc.) uses random sampling, which can still miss specific multi-step interleavings in small-scope concurrency state spaces — the exact failure class behind multi-device sync conflict loss, `habits.json` ↔ daily-note ↔ trash/restore ↔ permanent-decrypt ↔ Sync Center divergence, and encrypted-note lock/unlock vs in-flight `page.read` / `lockOrder` / quit-flush races.
  - **Acceptance criteria:** (1) Add a MIT/Apache-2.0 `cargo-deny`-clean exhaustive model checker to `rust/` (preferring `stateright` as a `dev-dependency` so models verify real Rust state-machine logic directly with zero `.tla` specification drift; if a standalone TLA+ spec is added for an external protocol boundary, keep its invariants mechanically tied to Rust trace tests) while preserving `#![forbid(unsafe_code)]`. (2) Exhaustively verify bounded small-scope models (2–3 clients/devices or concurrent operations) for: (a) `brulion-sync` (offline `Edit`, `SyncRead`, `SyncWrite`, `Delete`, conflict-copy creation, mass-delete guard, encrypted `.mdenc` files — invariants: no unseen edit is silently overwritten without preservation or conflict copy, eventual convergence); (b) `habits.json` ↔ daily journal notes ↔ `trash_restore` ↔ `encryption_decrypt_note_permanently` ↔ `conflicts_resolve` consistency; (c) encrypted-note App Lock / `.mdenc` lock transitions racing with `page.read` / `lockOrder` / pending saves (invariants: locked plaintext never survives or renders after lock, typed edits are never silently dropped). (3) Every model includes a fail-first planted-defect sanity test proving the checker emits a minimal counterexample trace when an invariant is broken, and runs deterministically within CI budgets on `rust.yml`.
  - **Test plan:** `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (including the new model-checker suites and their planted-defect counterexample tests), `cargo deny --config deny.toml --workspace check advisories licenses bans sources`, and `python3 scripts/rust-bridge-check.py .`.

- [ ] **P3: verification (property) — add `fast-check` property-based testing to `web/` for `appStore` async races, outliner/Markdown transforms, and Polish UTF-8 invariants**
  - **Scope:** `web/package.json`, `web/package-lock.json`, `nix/packages/tauri-npm-deps.nix`, `web/src/store/` (async `navigate`, `openInSplitPane`, `pushToSidebarStack`, `lockOrder`, draft flush), `web/src/shell/` (`BlockOutliner`, `InlineMarkdown`, `folderTree`, Vim command/selection helpers), `web/src/rpc/`.
  - **Problem:** While `rust/` runs `proptest` across 70+ crates, `web/` has no property-based testing library (`web/package.json` includes Vitest and Testing Library only). Frontend state machines (out-of-order async RPC completions racing across notebook switches and encryption locks, outliner block edits/indents/splits, inline formatting/link escaping with Polish diacritics `ąćęłńóśźż` and Markdown punctuation) are currently checked only by hand-picked examples.
  - **Acceptance criteria:** (1) Add MIT-licensed `fast-check` to `web/package.json` `devDependencies` and sync `web/package-lock.json` and `nix/packages/tauri-npm-deps.nix` via `scripts/update-nix-npm-hash.sh`. (2) Add deterministic seeded `fast-check` property suites (bounded `numRuns` for fast local/CI runs, scalable via env var) covering: (a) `appStore` out-of-order async RPC interleavings (`navigate`, `openInSplitPane`, `pushToSidebarStack`, notebook switches, and `lockOrder` — invariant: stale responses from an earlier notebook or pre-lock epoch never populate active/split/sidebar state); (b) outliner/inline-Markdown and link/path transforms over arbitrary Markdown syntax punctuation (`#`, `*`, `_`, `` ` ``, `[`, `]`, `[[`, `]]`, `\`, CRLF) and Polish diacritics (`ąćęłńóśźż`). (3) Fix any genuine counterexamples discovered during adoption and pin each as a regression seed/case.
  - **Test plan:** `npm --prefix web ci`, `npm --prefix web run check`, `npm --prefix web run build`, `nix flake check -L --no-build` (and `nix-lock-drift.yml`), and fail-first verification showing a broken `latestWins` / `lockOrder` guard fails with a shrunk `fast-check` counterexample.

- [ ] **P3: verification (fast) — profile and speed up the agent verification loop across `web/`, `tests/desktop/` (`AppPool` expansion), and CI**
  - **Scope:** `tests/desktop/*.test.mjs` (128 suites; only 6 currently opt into `pooled: true`), `tests/desktop/lib/{pool,pool-run}.mjs`, `scripts/desktop-test.sh`, `.github/workflows/{desktop-e2e,web,rust}.yml`, `web/vitest.config.ts`.
  - **Problem:** Agents re-run verification checks on every iteration, yet only 6 of 128 `tests/desktop/` suites currently opt into warm-process pooling (`pooled: true` in `tests/desktop/lib/pool.mjs`), `.github/workflows/desktop-e2e.yml` does not pass `--pool`, and `web/` executes 470 Vitest files across 3 CI shards without a tracked slowest-suite budget. Slow local and CI loops directly increase agent turnaround time and cost.
  - **Acceptance criteria:** (1) Capture a reproducible baseline and after-optimization timing report (top 20 slowest suites in `web/` Vitest, `tests/desktop/`, and `rust/` crates, plus CI wall times). (2) Audit all 128 `tests/desktop/*.test.mjs` suites against `FRESH_ONLY` in `tests/desktop/lib/pool.mjs`, opt every eligible stateless suite into `pooled: true`, prove zero cross-suite state bleed with `scripts/desktop-test.sh --pool` and `--pool --reverse`, and enable `--pool` in `.github/workflows/desktop-e2e.yml` (keeping `FRESH_ONLY` suites on dedicated fresh processes). (3) Optimize the top Vitest / CI bottlenecks (redundant full-`<App />` mounts, setup overhead, shard balance) while keeping constrained-host defaults (3.7 GB RAM Raspberry Pi 4) safe and never weakening assertions, lints, or coverage.
  - **Test plan:** `node --test tests/desktop/pool-policy.test.mjs`, `scripts/desktop-test.sh --pool`, `scripts/desktop-test.sh --pool --reverse`, `npm --prefix web run check`, and CI `Desktop E2E` (Linux/macOS/Windows) + `Web frontend` green with before/after timing numbers in the PR description.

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
* **Done (#1256):** added device-local opt-in `auto_load_x_embeds` / `auto_load_youtube_embeds`
  settings (off by default, `#[serde(default)]`, never synced in `.brulion/config.json`) wired
  through `brulion-app-shell`, `protocol.generated.ts`, `contracts/i18n/{en,pl,de}.json`,
  `Settings → Editor → Media & code`, and lazy viewport `IntersectionObserver` mounting in
  `XPostEmbedCard` / `YouTubeEmbedCard` (no autoplay, App Lock / encrypted-note guarded, per-card
  offline toggle, static exports unchanged); also resolved raw Git conflict markers in
  `docs/THREAT_MODEL.md:28-32`.

- [ ] **P3: embeds — add offline-first video and audio embeds (Vimeo, Spotify, SoundCloud, Loom) with opt-in auto-loading** *(Wave A pure-Rust parsers, web-picture exclusion & static HTML cards completed in #1274; Wave B shell/CLI/web UI remains)*
  - **Done (Wave A, #1274):** pure-Rust linear-time bounded parsers in `rust/crates/brulion-markdown/src/mediaembed.rs` (`#![forbid(unsafe_code)]`, Vimeo `dnt=1`, Spotify, SoundCloud, Loom, strict allowlists, Polish UTF-8 captions), web-picture exclusion in `rust/crates/brulion-app-editor/src/blocktext.rs`, static zero-`<script>`/zero-`<iframe>` `<figure>` cards in `rust/crates/brulion-io/src/{rendercommon,htmlrender,sitetext}.rs`, and `docs/SYNTAX.md` documentation (`1,849` Rust tests + `recursion-audit.py` + Desktop E2E green).
  - **Scope (Wave B remaining):** `rust/crates/brulion-app-shell/src/{protocol,rich_blocks,shell}.rs`, `rust/crates/brulion-cli/src/commands/rich_blocks.rs`, `web/src/rpc/protocol.generated.ts`, `web/src/shell/{InlineRichBlock,RichPageBlocks,InlineMarkdown,SlashMenu}.tsx`, new Nocny 2 / Papier 2 embed card component(s), `web/src/views/{SettingsEditorSection,SettingsView}.tsx`, `web/src/i18n/{en,pl,de}.ts`, `docs/{THREAT_MODEL,PRIVACY,CLI,TAURI}.md`. Depends on the X/YouTube auto-load settings item.
  - **Problem:** Beyond X posts and YouTube videos, notes pasted from Obsidian, Logseq, or the web commonly embed Vimeo (`vimeo.com/<id>`, `player.vimeo.com/video/<id>`, already partially recognized by `rust/crates/brulion-io/src/htmlmarkdown.rs`), Spotify tracks/albums/playlists/episodes (`open.spotify.com/...`), SoundCloud tracks/sets (`soundcloud.com/...` / `w.soundcloud.com/player`), and Loom videos (`loom.com/share/<id>`). Today these fall back to plain links or failed image embeds instead of offline-first cards with opt-in players.
  - **Acceptance criteria:** (1) Pure-Rust linear-time bounded parsers (`#![forbid(unsafe_code)]`) parse Obsidian `![](url)` / `![[url|Caption]]`, Logseq `{{video url}}` (for Vimeo/Loom), and official `<iframe>` snippets with strict host/path/ID allowlists, rejecting userinfo credentials, non-standard ports, nested HTML, and trailing markup, and excluding matched URLs from web-picture downloading (`blocktext.rs`) and page transclusions (`rich_blocks.rs`). (2) Default rendering shows a zero-network Nocny 2 / Papier 2 offline card (provider badge, caption/ID, "Load player", "Open on …") with opt-in sandboxed `<iframe>` playback (Vimeo `dnt=1`, Spotify `open.spotify.com/embed/...`, SoundCloud `w.soundcloud.com/player`, Loom `loom.com/embed/...`, never `autoplay=1`) wired into the device-local auto-load setting (off by default, lazy viewport mount). (3) Static HTML exports emit zero-script, zero-iframe `<figure>` cards; `page.richBlocks`, `brulion-cli page read --rich-blocks`, and MCP `brulion_page_read` expose typed metadata; `/` slash menu includes insertion pickers matching `/youtube` and `/x`. (4) `docs/SYNTAX.md`, `docs/THREAT_MODEL.md`, `docs/PRIVACY.md` (EN + PL), `docs/CLI.md`, and `docs/TAURI.md` are updated.
  - **Test plan:** Rust parser and hostile-input tests in `rust/crates/brulion-markdown/tests/` (valid URLs, Polish captions `ąćęłńóśźż`, disallowed hosts, userinfo/port, oversized/malformed HTML), `brulion-io` HTML export tests (zero `<iframe>`/`<script>`), `brulion-app-shell` & `brulion-cli` `--rich-blocks` tests; Vitest card, fallback-parity, and auto-load tests; `tests/desktop`: insert via `/` menu and verify offline vs auto-load card states plus desktop and 412×915 screenshots.

- [ ] **P3: embeds — add offline-first social and developer embeds (Bluesky, Reddit, CodePen, Figma) with opt-in auto-loading** *(Wave A pure-Rust parsers, atomic blockquote folding, web-picture exclusion & static HTML cards completed in #1284; Wave B shell/CLI/web UI remains)*
  - **Done (Wave A, #1284):** pure-Rust linear-time bounded parsers in `rust/crates/brulion-markdown/src/socialembed.rs` (`#![forbid(unsafe_code)]`, Bluesky, Reddit, CodePen, Figma, strict host/path/ID allowlists, Polish UTF-8 preservation), atomic blockquote + companion `<script>` folding in `rust/crates/brulion-markdown/src/structure.rs`, web-picture exclusion in `rust/crates/brulion-app-editor/src/blocktext.rs`, static zero-`<script>`/zero-`<iframe>` `<figure>` cards in `rust/crates/brulion-io/src/{rendercommon,htmlrender,sitetext}.rs`, and `docs/SYNTAX.md` documentation (`1,859` Rust tests + `recursion-audit.py` + Desktop E2E green).
  - **Scope (Wave B remaining):** `rust/crates/brulion-app-shell/src/{protocol,rich_blocks,shell}.rs`, `rust/crates/brulion-cli/src/commands/rich_blocks.rs`, `web/src/rpc/protocol.generated.ts`, `web/src/shell/{InlineRichBlock,RichPageBlocks,InlineMarkdown,SlashMenu}.tsx`, new Nocny 2 / Papier 2 embed card component(s), `web/src/views/{SettingsEditorSection,SettingsView}.tsx`, `web/src/i18n/{en,pl,de}.ts`, `docs/{THREAT_MODEL,PRIVACY,CLI,TAURI}.md`. Depends on the X/YouTube auto-load settings item.
  - **Problem:** Social posts from Bluesky (`bsky.app/profile/<handle>/post/<rkey>`, official `<blockquote class="bluesky-embed">`) and Reddit (`reddit.com/r/<sub>/comments/<id>/...`, official `<blockquote class="reddit-embed-bq">`), as well as interactive developer/design embeds from CodePen (`codepen.io/<user>/pen/<slug>`) and Figma (`figma.com/{file,design,board,proto}/...`), have no native offline-first cards or opt-in auto-loading in Brulion (script-injected embeds such as GitHub Gists without a clean static iframe origin stay out of scope to preserve Brulion's no-script CSP).
  - **Acceptance criteria:** (1) Pure-Rust linear-time bounded parsers (`#![forbid(unsafe_code)]`) parse both official HTML snippets (`<blockquote>` / `<iframe>`, folding companion embed `<script>` tags safely without ever executing them, matching `xembed`) and Obsidian `![](url)` / `![[url|Caption]]` forms with strict allowlisted hosts and validated IDs/paths, excluding them from web-picture downloading and page transclusions. (2) Default rendering shows a zero-network offline card (extracted post text/author for `<blockquote>` forms, metadata/caption for URL forms) with per-card opt-in sandboxed `<iframe>` (`embed.bsky.app`, `embed.reddit.com`, `codepen.io/.../embed/...`, `embed.figma.com`) and strict `postMessage` origin checks where resize events are supported, wired into the device-local auto-load setting (off by default, lazy viewport mount). (3) Static HTML exports emit escaped zero-script/zero-iframe `<figure>` cards; `page.richBlocks`, `brulion-cli page read --rich-blocks`, and MCP `brulion_page_read` expose typed metadata; `/` slash menu offers insertion pickers; `docs/SYNTAX.md`, `docs/THREAT_MODEL.md`, `docs/PRIVACY.md` (EN + PL), `docs/CLI.md`, and `docs/TAURI.md` are updated.
  - **Test plan:** Rust parser, atomic block-folding, and hostile-input tests (`<script>` injection, spoofed hosts, oversized tags, Polish UTF-8 text `ąćęłńóśźż`), `brulion-io` static export tests, `brulion-app-shell` & `brulion-cli` tests; Vitest card, `postMessage` origin-rejection, and auto-load tests; `tests/desktop` check + desktop and 412×915 screenshots.

- [ ] **P3: embeds — add optional SSRF-guarded rich link preview cards (OpenGraph / oEmbed) for web bookmarks (off by default)** *(Wave A pure-Rust parser, SSRF-guarded fetcher & device-local cache completed in #1283; Wave B Tauri/shell/web UI remains)*
  - **Done (Wave A, #1283):** pure-Rust `#![forbid(unsafe_code)]`, zero-new-dependency `brulion-webpicture::link_preview` subsystem (`src/link_preview/{parser,json,fetcher,cache,sha256,mod}.rs` + 20 integration tests in `tests/link_preview.rs`, 45/45 crate tests & `recursion-audit.py` green): linear-time bounded HTML `<head>` & oEmbed JSON parser preserving Polish UTF-8 diacritics, SSRF-guarded `LinkPreviewFetcher` (reusing `is_private_host`, `redirect_allowed`, `MAX_REDIRECTS`, zero cookies/referrer/auth, strict byte & `Content-Type` caps), and atomic `0o600` SHA-256 device-local `LinkPreviewCache`.
  - **Scope (Wave B remaining):** `src-tauri/src/` (native fetch command for desktop/Android), `rust/crates/brulion-app-shell/src/{protocol,shell}.rs`, `web/src/rpc/protocol.generated.ts`, `web/src/shell/{InlineMarkdown,InlineRichBlock}.tsx`, `web/src/views/{SettingsEditorSection,SettingsView}.tsx`, `web/src/i18n/{en,pl,de}.ts`, `docs/{SYNTAX,THREAT_MODEL,PRIVACY}.md`.
  - **Problem:** Standalone web links outside dedicated embed providers (articles, documentation pages, GitHub repositories, blog posts) render only as bare URLs; users who opt in have no rich bookmark card showing page title, description, site name, and thumbnail without manually clipping the page.
  - **Acceptance criteria:** (1) Controlled by a dedicated device-local setting (off by default, never synced) alongside `webPicturesShown` and embed auto-load switches, with an explicit per-link "Load preview" action when off and lazy viewport loading when on. (2) Metadata fetches run exclusively in Rust (desktop/Android; browser WASM explicitly reports unsupported / CORS-unavailable instead of returning a fake stub) through `brulion-webpicture`'s SSRF defenses (`http://`/`https://` only, `is_private_host` blocking loopback/RFC1918/link-local/CGNAT on initial host and every redirect via `redirect_allowed` up to `MAX_REDIRECTS`, no cookies/referrer, strict HTML/image byte caps, and bounded pure-Rust `<meta>` / OpenGraph / oEmbed parsing with zero script execution). (3) Cached previews live solely in device-local cache storage outside the synced notebook folder, respect cache pruning/clearing, never fetch while App Lock is active or inside locked encrypted notes, and degrade cleanly to plain links in static exports. (4) `docs/PRIVACY.md` (EN + PL), `docs/THREAT_MODEL.md`, and `docs/SYNTAX.md` document the opt-in behavior and browser-edition limits honestly.
  - **Test plan:** Rust unit tests over mock `PictureHttp` transport testing OpenGraph parsing with Polish diacritics (`ąćęłńóśźż`), private-IP / redirect-to-loopback SSRF rejection, oversized body rejection, cookie/referrer stripping, and cache eviction; Vitest tests for default-off (zero fetches), opt-in card rendering, per-card toggle, and browser-WASM explicit unsupported fallback; `tests/desktop`: toggle via Settings UI and `brulion-cli app settings` and verify that private-network URLs (`http://127.0.0.1/…`) are still refused with auto-load enabled, plus desktop and 412×915 screenshots.

### Desktop navigation & Agents layout

Requested by the owner on 2026-12-29 (`docs/DECISIONS.md`): override the round-3 "one navigation column" rule so the desktop left navigation rail (`Journal`, `Calendar`, `Tasks`, `Pages`, `Agents`, `Settings`, etc.) stays always visible alongside the Agents thread sidebar in Agents / Code mode.

* **Order & gating.** Respect the active **Post-UI Independent Live QA** feature freeze: do not jump ahead of P0/P1 live QA defects. Update `DESIGN.md` and `docs/REDESIGN.md` in the implementation PR alongside the code and tests.
* **Done (#1264):** kept desktop left navigation `Rail` permanently visible alongside `agents-unified-sidebar` in `agents` and `projects` (`data-folded="false"`), updated `DESIGN.md` and `docs/REDESIGN.md`, audited GTK4/SwiftUI/WinUI 3 rails, and added `Wave13bUi.test.tsx` + `tests/desktop/desktop-agents-rail-visible.test.mjs` coverage.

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
  - **Follow-up (done in #1278):** removed the temporary `RUSTSEC-2026-0724` upstream `zbus 5` ignore from `rust/deny.toml` alongside upgrading `zbus` (`5.19.2` / `6.11.0`) and `zvariant` (`5.15.2`) in `src-tauri/Cargo.lock` for `RUSTSEC-2026-0740` & `RUSTSEC-2026-0741`.

- [x] **P1: Linux GTK4 / Libadwaita — Wayland/X11 IME, Orca AT-SPI & full desktop E2E parity** *(completed in #1105, #1111, #1114, #1118, #1215; live physical IBus/fcitx5 IME & Orca speech output moved to `docs/MANUAL_CHECKS.md`)*
  - **Done (#1105, #1111, #1114, #1118, #1215):** Complete GTK4 4.14 + Libadwaita 1.5 shell, `dlsym("brulion_session_host_effect")`, zero phone-width `Adwaita-WARNING` messages (`412×915`), Wayland/X11 IME `GtkInputPurpose`/`GtkInputHints` + preedit reload protection, full Orca / D-Bus AT-SPI metadata/relations/states/`gtk_accessible_announce()` (109 interactive widgets audited, 0 unlabelled, verified under live `dbus-run-session` + `GTK_A11Y=atspi`), full desktop parity E2E (`test_gtk4_desktop_parity_e2e.c` + `test_gtk4_ime_atspi_e2e.c` in standalone Blood and hybrid Rust FFI modes), and `scripts/native-linux-pack.sh` (`.tar.gz`/`.deb`) live in `native-release.yml`.

- [x] **P1: Android Kotlin / Jetpack Compose — emulator E2E parity with `tests/android/` & F-Droid cutover** *(completed in #1107, #1113, #1119, #1227; physical-device TalkBack/Gboard IME QA and owner F-Droid recipe cutover sign-off moved to `docs/MANUAL_CHECKS.md`)*
  - **Done (#1107, #1113, #1119, #1227):** Wired `brulion_session_host_effect` JNI, `BrulionAlarmReceiver`, `BrulionGlanceWidgetProvider`, `OpenDocument` picker hook (zero forbidden manifest permissions), canonical `mobile-surface-manifest.json` `testTag` & localized EN/PL/DE TalkBack semantics across all 21 destinations / 20 Settings sections / 6 auxiliary views, `SessionViewModel` + non-secret `onSaveInstanceState` + synchronous `FLAG_SECURE`, live Skiko Compose + JNI `BrulionMobileManifestParityTest` (10/10 classes + 2-way pairwise option matrix), `androidx.compose.ui:ui-test-junit4` `BrulionMainActivityComposeTest`, hardened `scripts/native-android-build.sh` (`arm64-v8a`, matching Blood `v0.0.24`'s `android-arm64`-only target, canonical per-ABI `versionCode`, fail-closed APK permission audit) live in `native-release.yml`, and `.github/workflows/native-android-e2e.yml` (`macos-15` `arm64-v8a` emulator on `e2e-native-android` / `workflow_dispatch`). Production `packaging/fdroid/io.github.januszbit.brulion.yml` cutover waits on owner sign-off under `P2: Release cutover (v0.58.0+)`.

- [x] **P1: macOS & iOS SwiftUI — live Xcode/UI E2E & XCFramework static linking** *(completed in #1103, #1109, #1115, #1226; physical macOS/iOS XCFramework Xcode build, live VoiceOver speech & XCUITest moved to `docs/MANUAL_CHECKS.md`)*
  - **Done (#1103, #1109, #1115, #1226):** Wired `brulion_session_host_effect` via macOS `dlsym` + bundle auto-discovery and iOS `#if os(iOS)` static-linked `RTLD_DEFAULT` resolution (`scripts/build-ios-xcframework.sh`, opt-in `BRULION_XCFRAMEWORK_PATH` `.binaryTarget` in `Package.swift`), exhaustive 170-key EN/PL/DE VoiceOver accessibility catalog (`BrulionAccessibility.swift`, secret-redacted `BrulionVoiceOverAnnouncer`, Escape dismissal across all overlays), Polish IME & dirty-buffer protection, 8 new parity XCTest suites live on `macos-15` (`apple-swiftui-macos`), 10-check `check-swift-parity.py` + C11 header verification, and `scripts/native-macos-pack.sh` (`.app`/`.dmg`/`.tar.gz`) live in `native-release.yml`.

- [x] **P1: Windows WinUI 3 — UIA E2E parity & code signing** *(completed in #1104, #1110, #1114, #1117, #1220; live Windows Narrator/UIA inspection & Authenticode signing moved to `docs/MANUAL_CHECKS.md`)*
  - **Done (#1104, #1110, #1114, #1117, #1220):** Unpackaged self-contained `Brulion.WinUI.csproj` (`App.xaml`, `App.xaml.cs`, `app.manifest`), unsafe-free `brulion_session_host_effect`, `brulion_vault` Windows `\` root normalization (`#1118`), `scripts/native-windows-pack.ps1` (`.zip`) live in `native-release.yml`, complete Windows UIA metadata (`AutomationId`, localized EN/PL/DE `Name`/`HelpText`/`LabeledBy`, `LiveSetting` banners, `AppLockCoverOverlay`, `Escape` + 5 core accelerators), dirty-buffer quit/navigation guard, full desktop parity operations (`BrulionViewModel`), and `XDocument` XAML UIA audit + standalone/hybrid live `.NET 10` tests (`Brulion.Shell.Tests`).

- [ ] **P2: Release cutover (`v0.58.0+`) — ship native packages alongside Tauri v2, then retire `src-tauri/` once E2E parity completes**
  - **Done (Phase N4, #1237, #1243–#1275, #1293):** `.github/workflows/native-release.yml` builds and verifies all four native UI packages (`brulion-native-0.58.0-*`), `tauri-release.yml` bundles them into the unified `v0.58.0` release alongside browser WASM, `brulion-cli`, Web Clipper, and F-Droid/Tauri compatibility assets, pure offline Nix packaging for the Linux GTK4 native shell landed in `#1237`, and all four platform-native shells (Linux GTK4, Windows WinUI 3, Android Jetpack Compose, Apple SwiftUI) reached 100% interactive Wave 1/2/3 & live Rust FFI PTY parity (`#1255`–`#1275`, `#1293`).
  - **Remaining:** Owner sign-off and retiring `src-tauri/` once F-Droid and long-tail desktop/mobile E2E suites cut over (`docs/MANUAL_CHECKS.md`).

#### Native Blood UI Live QA (`v0.58.0`, `3d943e61a`, 2026-12-28 — Linux GTK4 & Android Compose)

All items from this QA round are merged (`#1184`, `#1186`, `#1194`, `#1204`).

#### Native UI Interactive Parity & Dual-Backend Drift Audit (`e423b721e`, 2026-12-29)

All items from this audit are merged across all four native platform shells (`#1243`, `#1245`,
`#1246`, `#1248`, `#1255`, `#1257`, `#1258`, `#1259`, `#1261`, `#1265`, `#1266`, `#1267`, `#1269`,
`#1273`, `#1275`, and live Rust FFI PTY ops fix `#1293`). (The intermittent Windows startup crash
is tracked separately above; virtualization `#1182`, WebKitGTK 60 FPS cap `#1196`, outliner/wikilink
memoization `#1213`, and batched `spell.checkBatch` / refresh coalescing `#1241` are already
merged.)

- [x] **P2: Android Compose, Apple SwiftUI & Windows WinUI 3 — reach rich editor, PDF, Excalidraw, Bases, Canvas, Extensions & Code mode parity with Tauri/`web/`** *(completed across Wave 1 `#1255`/`#1258`/`#1261`, Wave 2 `#1266`/`#1269`/`#1273`, and live Rust FFI PTY ops alignment `#1293`)*
  - **Done (Wave 1, `#1255`, `#1258`, `#1261`):** Windows WinUI 3 (`#1255`), Android Jetpack Compose (`#1258`), and Apple SwiftUI (`#1261`, 35/35 XCTest on `macos-15`) interactive block outliner with inline Markdown, clickable `[[wikilinks]]`/`#tags`, task toggles, indent/outdent/reorder/fold, Outliner/Source mode sync, editable `Bases` table (`bases.saveCells`/`bases.save` conflict guards), and host-wired `Pdf` page rendering (`brulion_session_host_effect`, 8-byte PNG signature validation, honest fail-closed errors, App Lock clear).
  - **Done (Wave 2 & PTY FFI alignment, `#1266`, `#1269`, `#1273`, `#1293`):** Windows WinUI 3 (`#1266`), Android Jetpack Compose (`#1269`), and Apple SwiftUI (`#1273`, 7/7 checks + `Apple SwiftUI build & XCTest (macOS arm64)` green) interactive `Canvas`/`Graph` pan/zoom/reset/hit-test/activation/CRUD with live `canvas.save` conflict/dirty guards, bounded declarative Extension `ViewTree` renderer (`extensions.sandboxRenderView` + `extensions.runCommand`), Excalidraw-compatible vector `DrawingBoard` tools (`.drawing.json` v1 + Excalidraw v2 round-trip preserving Polish UTF-8 `ąćęłńóśźż`), structured unified git-diff viewer, and host-wired PTY panel (`host_pty_required` fail-closed EN/PL/DE errors, full App Lock scrubbing, and live `pty_spawn`/`pty_write`/`pty_read`/`pty_resize`/`pty_kill` Rust FFI alignment on WinUI 3 & Compose verified in `#1293`).
