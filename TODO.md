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

- [x] **P3: small faults found in the independent reviews of 2026-12-23** *(completed: Notebooks #1063 fixed in #1064; Windows #1057 `subscribeQuitRequested` reset fixed in #1294; Forms #1063 fixed in #1298; Habits #1049 `cleanup.trash` fixed in #1303; Windows #1057 Discard window-close fixed in #1304; macOS #1057 Dock Quit/logout/shutdown fixed in #1289; Pages word count moved out of the desktop toolbar into `page-footer-bar` per owner decision 2026-12-30)*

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
* **Done (Stage 2 so far):** **habits** (#1238 Wave A, #1318 Wave B: `habits.*` delegated in `study.rs` to `nawyki.wasm` with approved `overrides: nawyki` WASM notes and disabled-module gating; honest gaps: live Luau overrides remain in `src-tauri/src/extensions_vm/session_live.rs`, and `.brulion/habits.json` persistence, unindexed `*.sync-conflict-*.md`, and `.mdenc` guards remain in `study.rs`); **gym** (#1301 Wave A, #1323 Wave B: 5/6 `gym.*` methods delegated in `gym.rs` to `silownia.wasm`, deleting ~3,215 net lines including ~5,073 lines of duplicate parser; honest gaps: `gym.exercises` in `shell.rs:3336-3343` still calls `gym_catalog::search_gym_exercises` directly without passing `Vault`/`VaultIndex`, `set_host_extension_overlay` stores metadata only, and `gym.rs` builds a fresh `VaultIndex` per call until `shell.rs` passes a shared handle); **extensions inside a note** (#1329: `extMacroCache.ts` + `InlineMacroChip`, removed fake `eval_builtin_extension_macro` stub, ```` ```view ```` `InlineExtensionViewBlock.tsx`, Inspector `panel` views `InspectorExtensionPanels.tsx` / `nawyki/dzien`, `{{extension/variable}}` template expansion, regenerated `contracts/rpc-contract.v1.json`, `contracts/i18n/{en,pl,de}.json`, and `tauriCommands.generated.ts`); **flashcards** (#1327 Wave A, #1335 Wave B: flashcards RPCs delegated to `fiszki.wasm`, `flashcards.undo` wired across shell/Blood/native clients bringing total contract to `231` RPC + `276` host = `507`, and `brulion-wasm-plugins = { opt-level = 2 }` added in dev profiles to avoid `wasmi#2061` Windows MSVC crashes).

- [x] **P3: flashcards — one implementation: the app's screen runs the plugin** *(Wave A completed in #1327; Wave B `study.rs` delegation, `flashcards.undo`, `FlashcardsView`, CLI `trackedFiles`, and `wasmi#2061` Windows dev-profile workaround completed in #1335)*
  - **Done (Wave A, #1327):** added `due` (`decks`, `intervalPreviews`/`Minutes`/`Text` in EN/PL/DE, `reviewedToday`, `occlusionImages`, `uncapped`/`allNew`, `trackedFiles`) and strict stateless `undo` commands, extended `grade` (`steps`, `nextIntervalDays`/`Minutes`, `remaining`), `stats` (14d 4-grade `dailyReviews`, `streakDays`, `retention30dPct`, `totalReviews30d`), and `occlusion` (0-based `imageLine` + conflict rejection), rebuilt `fiszki.wasm` + 6 `SOURCE_SHA256` entries (`72/72` `fiszki`, `10/10` `builtin_freshness`, `16/16` `fiszki_wasm` green).
  - **Scope (Wave B remaining):** the flashcards part of `rust/crates/brulion-app-shell/src/study.rs` and the seven `flashcards.*` methods (plus `flashcards.undo`), `rust/crates/brulion-cli/src/commands/cards.rs`, `web/src/views/{FlashcardsView,FlashcardsSettingsModal,FlashcardsOcclusion}.tsx`. After habits (`#1318`) and Wave A (`#1327`).
  - **Problem:** as with habits: `brulion-cli card …` runs `plugins/fiszki`, the screen runs `study.rs`, each with its own parser of cards, FSRS state and store of Obsidian's Spaced Repetition.
  - **Acceptance criteria:** as with habits; the state written after a grade is byte for byte what the plugin writes, for FSRS and SM-2; the queue, its limits and undo stay; picture occlusion and the fitting of FSRS (`brulion-fsrsfit`) keep working.
  - **Test plan:** the formats and vectors of `rust/crates/brulion-extensions/tests/flashcards.rs` against both, the notes compared; a deck of 5,000 cards for the time of opening and of a grade; `tests/desktop`: a review with each grade and an undo, the note read from the disk.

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

- [x] **P3: frontend — split `web/src/store/appStore.ts` (10,689 lines) into domain Zustand slices** *(completed in #1348; `13,671 → 189` line barrel + 20 slices/helpers under `web/src/store/slices/`, 0 runtime import cycles, unified race guards, removed `"store/appStore.ts": [27, 109]` from `swallowedErrors.baseline.ts`, 21/21 value & 18/18 type exports preserved)*
  - **Scope:** `web/src/store/appStore.ts` → domain slice modules under `web/src/store/` (e.g. `vaultSlice`, `editorSlice`, `planningSlice`, `agentsSlice`, `extensionsSlice`, `syncSettingsSlice`, `uiSlice`), keeping `web/src/store/appStore.ts` as a thin composition and re-export entry point. Start after active QA round 2/3 store fixes settle.
  - **Problem:** All frontend state and 237 `async` actions live in a single 10,689-line file (#1 in code churn), creating frequent merge conflicts between unrelated tasks and making cross-notebook race guards (`latestWins`, draft flush) harder to review.
  - **Acceptance criteria:** `appStore.ts` is reduced to slice composition (<500 lines) with each slice owning its state, actions, and notebook-switch cleanup; zero behavior changes and zero caller import churn (`useAppStore` and exported types stay intact).
  - **Test plan:** `npm --prefix web run check` (including all 25 store test files), `npm --prefix web run build`, `scripts/desktop-test.sh`, and `scripts/web-test.sh`.

- [x] **P3: Rust monoliths — split the seven largest `brulion-app-shell` and `src-tauri` files into focused submodules** *(all 7/7 completed: `acp_agents.rs` #1240, `remote_threads.rs` #1239, `integrations.rs` #1276, `extensions_vm.rs` #1285, `protocol.rs` #1310, `ipc_server.rs` #1290, and `shell.rs` split into 17 submodules `< 1,450` lines under `rust/crates/brulion-app-shell/src/shell/` in #1349 with `#![forbid(unsafe_code)]`, 1,192/1,192 tests & zero contract drift)*
  - **Done (#1240, #1239, #1276, #1285, #1310, #1290):** `src-tauri/src/acp_agents.rs` split into focused submodules under `src-tauri/src/acp_agents/`, `src-tauri/src/remote_threads.rs` split into focused submodules under `src-tauri/src/remote_threads/`, `src-tauri/src/integrations.rs` split into focused submodules under `src-tauri/src/integrations/`, `src-tauri/src/extensions_vm.rs` split into 22 focused submodules under `src-tauri/src/extensions_vm/`, `rust/crates/brulion-app-shell/src/protocol.rs` split into 18 focused submodules under `rust/crates/brulion-app-shell/src/protocol/`, and `src-tauri/src/ipc_server.rs` split into focused submodules under `src-tauri/src/ipc_server/`.
  - **Scope (remaining):** `rust/crates/brulion-app-shell/src/shell.rs` (10,792 LOC). Land after active QA and Stage 1 extension patches land.
  - **Problem:** Seven Rust source files between 7.9k and 15.0k lines mix RPC/command dispatch, DTOs, state machines, I/O, and tests in single files, slowing incremental rebuilds, reviews, and parallel work.
  - **Acceptance criteria:** each target file becomes a module directory (`<name>/mod.rs` + cohesive submodules under ~1,500 lines each) with zero behavior change, `#![forbid(unsafe_code)]` preserved on every submodule, and tests colocated with their submodule.
  - **Test plan:** `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked --workspace` (`rust/` and `src-tauri/`), `python3 scripts/rust-bridge-check.py .`, and `scripts/desktop-test.sh`.

- [x] **P3: built-in extensions — retire legacy embedded `.luau` built-ins and stale `silownia.luau` UI copy after Stage 2** *(ACP `asystent.wasm` cutover in #1332; retired 4 embedded `.luau` built-ins, stale `silownia.luau` copy & obsolete tests in #1344, `-23,978` lines while keeping user `.brulion/extensions/` override/approval)*
  - **Done (#1332):** migrated `rust/crates/brulion-cli-serve/src/acp/agent.rs` from embedded `asystent.luau` (`brulion_extensions::Engine`) to compiled `asystent.wasm` (`brulion_wasm_plugins::WasmEngine`), preserving remote tool suite, `data("reference")` (`docs/EXTENSIONS.md`), and explicit fuel/load error handling.
  - **Scope:** `rust/crates/brulion-extensions/{builtin/*.luau,src/builtin.rs}`, callers in `src-tauri/src/extensions_vm/`, `rust/crates/brulion-app-shell/src/{views,extensions_m9b,settings_parity_m7,ext_overlay}.rs`, `rust/crates/brulion-cli/src/commands/extensions.rs`, and `web/src/i18n/{en,pl,de}.ts` (`gymQuickSubtitle`, `gymQuickSubtitleLive`, `gymQuickMissing`, `gymQuickPaletteDesc`). Start only **after** Stage 2 of **Extensions as modules** (habits, flashcards, gym — plus `asystent`) runs exclusively on `brulion-wasm-plugins`.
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

* **Done (#1312, #1313, #1316, #1317):** lean `web/` verification (`#1313`: pruned brittle CSS/mock tests `-1,298 LOC`, `470 → 461` files, `-125.3s` / `-19.4%` Vitest wall time, migrated 6 stateful RPC/store suites to real `brulion-wasm` Node harness, wired fail-loud `wasm-vitest` CI job in `.github/workflows/web-e2e.yml`), formal model checking (`#1312`: `stateright = "0.31"` MIT dev-dependency, 3 exhaustive bounded BFS suites across `brulion-sync` and `brulion-app-shell` verifying 6,767 unique states in ~4.53s with 9 planted-defect counterexample tests and `#![forbid(unsafe_code)]`), `fast-check@5.0.1` property-based testing (`#1316`: 4 deterministic seeded suites / 25 tests across `appStore` races, Markdown/outliner, folders/links, and RPC error normalization, fixing throwing-getter crash in `web/src/rpc/client.ts` and syncing `nix/packages/tauri-npm-deps.nix`), and fast verification loop (`#1317`: expanded `AppPool` from `6 → 45 / 128` pooled desktop suites, tightened `FRESH_ONLY` in `pool.mjs`, scoped `pool-entry.mjs` hooks per suite, enabled `--pool` in `desktop-e2e.yml`, and expanded `web.yml` to 4 shards; verified `Desktop E2E Linux` `28m7s` / `Run the desktop tests` `24m09s`, `Windows` `1h8m53s` / `Run the desktop tests` `61m48s` vs `63m51s` baseline with zero crash dumps, and `Web` 4 shards `4m22s / 4m13s / 2m48s / 4m25s`).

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

- [x] **P3: embeds — add offline-first video and audio embeds (Vimeo, Spotify, SoundCloud, Loom) with opt-in auto-loading** *(Wave A completed in #1274; Wave B shell/CLI/web UI completed in #1338)*
  - **Done (Wave A, #1274):** pure-Rust linear-time bounded parsers in `rust/crates/brulion-markdown/src/mediaembed.rs` (`#![forbid(unsafe_code)]`, Vimeo `dnt=1`, Spotify, SoundCloud, Loom, strict allowlists, Polish UTF-8 captions), web-picture exclusion in `rust/crates/brulion-app-editor/src/blocktext.rs`, static zero-`<script>`/zero-`<iframe>` `<figure>` cards in `rust/crates/brulion-io/src/{rendercommon,htmlrender,sitetext}.rs`, and `docs/SYNTAX.md` documentation (`1,849` Rust tests + `recursion-audit.py` + Desktop E2E green).
  - **Scope (Wave B remaining):** `rust/crates/brulion-app-shell/src/{protocol,rich_blocks,shell}.rs`, `rust/crates/brulion-cli/src/commands/rich_blocks.rs`, `web/src/rpc/protocol.generated.ts`, `web/src/shell/{InlineRichBlock,RichPageBlocks,InlineMarkdown,SlashMenu}.tsx`, new Nocny 2 / Papier 2 embed card component(s), `web/src/views/{SettingsEditorSection,SettingsView}.tsx`, `web/src/i18n/{en,pl,de}.ts`, `docs/{THREAT_MODEL,PRIVACY,CLI,TAURI}.md`. Depends on the X/YouTube auto-load settings item.
  - **Problem:** Beyond X posts and YouTube videos, notes pasted from Obsidian, Logseq, or the web commonly embed Vimeo (`vimeo.com/<id>`, `player.vimeo.com/video/<id>`, already partially recognized by `rust/crates/brulion-io/src/htmlmarkdown.rs`), Spotify tracks/albums/playlists/episodes (`open.spotify.com/...`), SoundCloud tracks/sets (`soundcloud.com/...` / `w.soundcloud.com/player`), and Loom videos (`loom.com/share/<id>`). Today these fall back to plain links or failed image embeds instead of offline-first cards with opt-in players.
  - **Acceptance criteria:** (1) Pure-Rust linear-time bounded parsers (`#![forbid(unsafe_code)]`) parse Obsidian `![](url)` / `![[url|Caption]]`, Logseq `{{video url}}` (for Vimeo/Loom), and official `<iframe>` snippets with strict host/path/ID allowlists, rejecting userinfo credentials, non-standard ports, nested HTML, and trailing markup, and excluding matched URLs from web-picture downloading (`blocktext.rs`) and page transclusions (`rich_blocks.rs`). (2) Default rendering shows a zero-network Nocny 2 / Papier 2 offline card (provider badge, caption/ID, "Load player", "Open on …") with opt-in sandboxed `<iframe>` playback (Vimeo `dnt=1`, Spotify `open.spotify.com/embed/...`, SoundCloud `w.soundcloud.com/player`, Loom `loom.com/embed/...`, never `autoplay=1`) wired into the device-local auto-load setting (off by default, lazy viewport mount). (3) Static HTML exports emit zero-script, zero-iframe `<figure>` cards; `page.richBlocks`, `brulion-cli page read --rich-blocks`, and MCP `brulion_page_read` expose typed metadata; `/` slash menu includes insertion pickers matching `/youtube` and `/x`. (4) `docs/SYNTAX.md`, `docs/THREAT_MODEL.md`, `docs/PRIVACY.md` (EN + PL), `docs/CLI.md`, and `docs/TAURI.md` are updated.
  - **Test plan:** Rust parser and hostile-input tests in `rust/crates/brulion-markdown/tests/` (valid URLs, Polish captions `ąćęłńóśźż`, disallowed hosts, userinfo/port, oversized/malformed HTML), `brulion-io` HTML export tests (zero `<iframe>`/`<script>`), `brulion-app-shell` & `brulion-cli` `--rich-blocks` tests; Vitest card, fallback-parity, and auto-load tests; `tests/desktop`: insert via `/` menu and verify offline vs auto-load card states plus desktop and 412×915 screenshots.

- [x] **P3: embeds — add offline-first social and developer embeds (Bluesky, Reddit, CodePen, Figma) with opt-in auto-loading** *(Wave A completed in #1284; Wave B shell/CLI/web UI, `autoLoadSocialEmbeds` default-off, sandboxed `EmbedFrame`, `postMessage` origin/`event.source` guards & atomic blockquote folding completed in #1340)*
  - **Done (Wave A, #1284):** pure-Rust linear-time bounded parsers in `rust/crates/brulion-markdown/src/socialembed.rs` (`#![forbid(unsafe_code)]`, Bluesky, Reddit, CodePen, Figma, strict host/path/ID allowlists, Polish UTF-8 preservation), atomic blockquote + companion `<script>` folding in `rust/crates/brulion-markdown/src/structure.rs`, web-picture exclusion in `rust/crates/brulion-app-editor/src/blocktext.rs`, static zero-`<script>`/zero-`<iframe>` `<figure>` cards in `rust/crates/brulion-io/src/{rendercommon,htmlrender,sitetext}.rs`, and `docs/SYNTAX.md` documentation (`1,859` Rust tests + `recursion-audit.py` + Desktop E2E green).
  - **Scope (Wave B remaining):** `rust/crates/brulion-app-shell/src/{protocol,rich_blocks,shell}.rs`, `rust/crates/brulion-cli/src/commands/rich_blocks.rs`, `web/src/rpc/protocol.generated.ts`, `web/src/shell/{InlineRichBlock,RichPageBlocks,InlineMarkdown,SlashMenu}.tsx`, new Nocny 2 / Papier 2 embed card component(s), `web/src/views/{SettingsEditorSection,SettingsView}.tsx`, `web/src/i18n/{en,pl,de}.ts`, `docs/{THREAT_MODEL,PRIVACY,CLI,TAURI}.md`. Depends on the X/YouTube auto-load settings item.
  - **Problem:** Social posts from Bluesky (`bsky.app/profile/<handle>/post/<rkey>`, official `<blockquote class="bluesky-embed">`) and Reddit (`reddit.com/r/<sub>/comments/<id>/...`, official `<blockquote class="reddit-embed-bq">`), as well as interactive developer/design embeds from CodePen (`codepen.io/<user>/pen/<slug>`) and Figma (`figma.com/{file,design,board,proto}/...`), have no native offline-first cards or opt-in auto-loading in Brulion (script-injected embeds such as GitHub Gists without a clean static iframe origin stay out of scope to preserve Brulion's no-script CSP).
  - **Acceptance criteria:** (1) Pure-Rust linear-time bounded parsers (`#![forbid(unsafe_code)]`) parse both official HTML snippets (`<blockquote>` / `<iframe>`, folding companion embed `<script>` tags safely without ever executing them, matching `xembed`) and Obsidian `![](url)` / `![[url|Caption]]` forms with strict allowlisted hosts and validated IDs/paths, excluding them from web-picture downloading and page transclusions. (2) Default rendering shows a zero-network offline card (extracted post text/author for `<blockquote>` forms, metadata/caption for URL forms) with per-card opt-in sandboxed `<iframe>` (`embed.bsky.app`, `embed.reddit.com`, `codepen.io/.../embed/...`, `embed.figma.com`) and strict `postMessage` origin checks where resize events are supported, wired into the device-local auto-load setting (off by default, lazy viewport mount). (3) Static HTML exports emit escaped zero-script/zero-iframe `<figure>` cards; `page.richBlocks`, `brulion-cli page read --rich-blocks`, and MCP `brulion_page_read` expose typed metadata; `/` slash menu offers insertion pickers; `docs/SYNTAX.md`, `docs/THREAT_MODEL.md`, `docs/PRIVACY.md` (EN + PL), `docs/CLI.md`, and `docs/TAURI.md` are updated.
  - **Test plan:** Rust parser, atomic block-folding, and hostile-input tests (`<script>` injection, spoofed hosts, oversized tags, Polish UTF-8 text `ąćęłńóśźż`), `brulion-io` static export tests, `brulion-app-shell` & `brulion-cli` tests; Vitest card, `postMessage` origin-rejection, and auto-load tests; `tests/desktop` check + desktop and 412×915 screenshots.

- [x] **P3: embeds — add optional SSRF-guarded rich link preview cards (OpenGraph / oEmbed) for web bookmarks (off by default)** *(Wave A completed in #1283; Wave B `src-tauri/src/link_preview.rs`, `autoLoadLinkPreviews` default-off, App Lock / `.mdenc` refusal, honest `browser_unsupported` WASM fallback, Blood host parity `276→279` / `510` total & `tests/desktop/link-previews.test.mjs` completed in #1345)*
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
    MCP, and `src-tauri/src/ipc_server/`.

- [x] **P2: desktop files (Variant A) — add dedicated "Files" button to the left Rail and upgrade `PageTree` (tabs, resizable width, inline filter, reveal active file)** *(completed in #1337)*
  - **Scope:** `web/src/shell/{Rail,PageTree,TabStrip,AppShell}.tsx`, `web/src/styles/{tokens,app}.css`, `rust/crates/brulion-app-shell/src/{protocol/,shell.rs}`, `web/src/rpc/protocol.generated.ts`, `web/src/rpc/transports/mock/`, `src-tauri/src/ipc_server/`, `web/src/i18n/{en,pl,de}.ts`, `docs/{REDESIGN,NOTEBOOK-SETTINGS}.md`.
  - **Problem:** Today the desktop left Rail (`web/src/shell/Rail.tsx`) has no button to open or hide the files/folders panel — the only `panel-left` toggle sits at the far right of `web/src/shell/TabStrip.tsx:303-317` and vanishes completely when `#tabs(-bar)` hides the tab strip. `web/src/shell/PageTree.tsx` is locked to `248 px` (`--brulion-tree-width` in `web/src/styles/tokens.css:195`), stacks Bookmarks, Favorites, and Recent above Folders (`web/src/shell/PageTree.tsx:511-590`) pushing folders down the scroll area, lacks an inline tree filter (the search button opens the `Ctrl+O` modal instead), and has no "Reveal active file in tree" button.
  - **Acceptance criteria:** (1) A dedicated **Files** (`Pliki`) button pinned at the top of the desktop `Rail` toggles the `PageTree` sidebar (`Ctrl+B`), shows the Night Coral active bar when open, and works even when the tab bar is hidden. (2) `PageTree` replaces the stacked Bookmarks/Recent/Pages sections with compact top tabs (**Files | Bookmarks | Recent**, honoring `uiLayout.sidebarSections` visibility), adds a live in-place tree filter input (supporting Polish diacritics `ąćęłńóśźż` and auto-expanding matching ancestor folders), adds a **Reveal active file** button that expands ancestor folders and scrolls the active page row into view, and adds a pointer- and keyboard-accessible `col-resize` handle (`200 px`–`420 px`, persisted per device in `AppSettingsSnapshot`, defaulting to `248 px`, never synced in `.brulion/config.json`). (3) Phone drawer layout (`< 600 px`) and `DESIGN.md` tokens/ratchets stay intact; EN/PL/DE copy follows `docs/UI-COPY.md`.
  - **Test plan:** Rust (`brulion-app-shell`): sidebar width setting default, clamp bounds, and persistence round-trip; Vitest (`web/src/shell/PageTree.folders.test.tsx`, `Rail`): Rail Files button toggle (including with `showTabBar: false`), tab switching, live filter with Polish diacritics (`Żółć`), reveal active file, and resize clamping; `tests/desktop`: toggle Files from Rail with tab bar hidden, filter and resize tree, restart to verify persisted width, plus before/after desktop and 412×915 screenshots.

- [x] **P2: desktop files — show all vault file types in `PageTree`, add drag & drop and full folder CRUD (`folder.rename`, `folder.move`, `folder.delete`)** *(completed in #1347; `231 → 234` RPCs / `510 → 513` total on Blood `v0.0.28`, explicit `from` protected-folder/symlink guards, `.trash/`-only delete, `.base` `file.inFolder(...)` relocation fix, `showAllFileTypes` toggle, `folder_id` on attachment drop, HTML5 DnD + `FolderActionModal`, `tests/desktop/desktop-files-wave-2.test.mjs`)*
  - **Scope:** `rust/crates/brulion-notebook/src/pages.rs` (`rename_folder`, `move_path`), `rust/crates/brulion-vault/src/moves.rs`, `rust/crates/brulion-app-shell/src/{methods.rs,protocol/,shell.rs,vault_ops.rs}`, `rust/crates/brulion-cli/src/` (folder commands & MCP registry), `web/src/rpc/protocol.generated.ts`, `web/src/rpc/transports/mock/`, `web/src/shell/{PageTree,FolderActionModal}.tsx`, `web/src/shell/folderTree.ts`, `web/src/i18n/{en,pl,de}.ts`, `docs/{CLI,TAURI}.md`. Depends on the Variant A Rail & `PageTree` item.
  - **Problem:** `build_tree` (`rust/crates/brulion-app-shell/src/vault_ops.rs:246-251`) lists only `.md` and `.mdenc` files, hiding `.canvas`, `.base`, `.pdf`, `.excalidraw.md`, and attachments inside their folders. The folder right-click menu (`web/src/shell/PageTree.tsx:181-204`) only offers "New page in folder" and "New subfolder" — `methods.rs` exposes `folder.create` alone with no `folder.rename`, `folder.move`, or `folder.delete` RPC (even though `brulion_notebook::pages::{rename_folder,move_path}` already exist), and moving items between folders requires a modal instead of drag & drop.
  - **Acceptance criteria:** (1) `brulion-app-shell` exposes typed `folder.rename`, `folder.move`, and `folder.delete` (moves to `.trash/`, never permanent wipe, refuses protected directories `.brulion/`, `.git/`, `.trash/`, and rewrites wikilinks, `.canvas`, and `.base` references via `brulion_notebook::pages::{rename_folder,move_path}`), regenerated in `web/src/rpc/protocol.generated.ts` and exposed in `brulion-cli` & MCP (honoring `--read-only` / `--allow-destructive`). (2) `tree.list` and `PageTree` support a device-local **"Show all file types"** toggle displaying `.canvas`, `.base`, `.pdf`, `.excalidraw.md`, and attachments inside their real folders with typed icons and opening each in its native view (Canvas, Bases, PDF viewer, Attachments). (3) `PageTree` supports drag & drop for moving pages, files, and subfolders between folders (with clear drop-target highlight, self/descendant cycle guards, and link rewriting) plus dropping OS files from the desktop/file manager onto a folder to copy/import them into that folder. (4) Folder context menu adds **Rename folder**, **Move folder**, and **Delete folder** (armed confirmation, to `.trash/`).
  - **Test plan:** Rust (`brulion-app-shell` & `brulion-cli`): `folder.rename`/`move`/`delete` with Polish names (`Projekty/Żółw`), wikilink/canvas/base reference rewriting, case-collision and cycle rejection, encrypted `.mdenc` files preserved untouched across folder moves, and `tree.list` all-files mode; Vitest: all-file-types toggle, folder context menu actions, drag-and-drop move + cycle rejection; `tests/desktop`: rename and move a folder with Polish name, verify updated links on disk, and open `.canvas`/`.base`/`.pdf` directly from `PageTree`.

- [x] **P3: desktop files — add clickable folder breadcrumbs above the note and a Files tab in Agents** *(completed in #1341)*
  - **Scope:** `web/src/views/{PageView,AgentsView}.tsx`, `web/src/shell/{AppShell,PageTree}.tsx`, `web/src/i18n/{en,pl,de}.ts`, `web/src/styles/app.css`. Depends on the Variant A Rail & `PageTree` item.
  - **Problem:** When the left `PageTree` sidebar is collapsed or in split pane, `web/src/views/PageView.tsx:3404` displays no folder path above the note title, so users cannot tell which folder holds the note or jump to sibling notes in one click. In **Agents** (`web/src/shell/AppShell.tsx:936-941`, `web/src/views/AgentsView.tsx`), `PageTree` is completely hidden, making it inconvenient to inspect notebook folders or `@mention` notes during an agent thread.
  - **Acceptance criteria:** (1) On desktop, `PageView` renders a quiet clickable folder breadcrumb above the page title (`Vault / Projekty / Brulion / Pomysły`, hidden in Focus mode); clicking any folder segment opens a shared `Popover` listing that folder's subfolders and notes plus a "New note here" action. (2) The desktop `AgentsView` left sidebar adds a compact **Threads | Files** segmented toggle so users can browse the notebook folder tree without leaving the active thread and click/insert a note reference (`@path`) into the composer while strictly respecting `notesAccess` isolation (`docs/THREAT_MODEL.md`, Boundary 5).
  - **Test plan:** Vitest (`PageView`, `AgentsView`): breadcrumb segments for root, nested, and Polish-named folders (`Praca/Książki`), popover sibling navigation, Focus-mode hiding, and Agents **Threads | Files** toggle with `@path` insertion respecting `notesAccess`; `tests/desktop`: jump to a sibling note via breadcrumb with the sidebar collapsed, switch to Agents → Files tab, plus before/after desktop and 412×915 screenshots.

- [x] **P3: desktop OS integration — reveal notes & folders in the system file manager, open in default app, and tray quick access** *(completed in #1333)*
  - **Scope:** `src-tauri/src/{image_actions,commands,tray,lib}.rs`, `rust/crates/brulion-app-host/src/paths.rs`, `web/src/rpc/nativeBridge/`, `web/src/shell/{PageTree,CommandPalette}.tsx`, `web/src/views/{PageView,AllPagesView}.tsx`, `web/src/i18n/{en,pl,de}.ts`, `docs/{THREAT_MODEL,TAURI}.md`.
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

- [ ] **P2: Release cutover (`v0.58.0+`) — ship native packages alongside Tauri v2, then retire `src-tauri/` once E2E parity completes** *(paused per `docs/DECISIONS.md`, 2026-12-31: stay on Tauri v2 + `web/` for now; do not schedule cutover or Linux GTK4 parity work until the owner reopens it)*
  - **Done (Phase N4, #1237, #1243–#1275, #1293):** `.github/workflows/native-release.yml` builds and verifies all four native UI packages (`brulion-native-0.58.0-*`), `tauri-release.yml` bundles them into the unified `v0.58.0` release alongside browser WASM, `brulion-cli`, Web Clipper, and F-Droid/Tauri compatibility assets, pure offline Nix packaging for the Linux GTK4 native shell landed in `#1237`, and all four platform-native shells (Linux GTK4, Windows WinUI 3, Android Jetpack Compose, Apple SwiftUI) reached 100% interactive Wave 1/2/3 & live Rust FFI PTY parity (`#1255`–`#1275`, `#1293`).
  - **Paused remaining work:** Retiring `src-tauri/` and closing the remaining Linux GTK4 parity items remain documented in `docs/LINUX-WEBVIEW-EVALUATION.md` and `docs/MANUAL_CHECKS.md` until the owner reopens the cutover.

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

### Blood toolchain

Requested by the owner on 2026-12-30: upstream `anomalyco/blood` has released `v0.0.25`–`v0.0.28` (`v0.0.28` at `c3b7430d145ebedb7248e0b92a86780d14c8c211`, published 2026-12-30) past Brulion's currently pinned `v0.0.24` (`41b020de0f8213cccfbd1d538d937ca0eb4b9c1a`).

* **What does not change.**
  * Keep Brulion's audited Rust E2EE/TLS TCB boundary (`blood/ffi-bridge/`, `rust/crates/brulion-platform-ffi/`, `docs/THREAT_MODEL.md`) intact unless explicitly re-audited and approved by the owner (even though `v0.0.28` introduces `crypto.awslc` / `tls.awslc`).
  * Keep pure offline Nix builds (`nix/packages/blood-toolchain.nix` verified against official `SHA256SUMS.txt` and `packagesSrc`) and C11 ABI (`brulion_blood_*`) compatibility across all four native shells.

- [x] **P2: Blood toolchain — upgrade pinned Blood compiler & packages from `v0.0.24` to `v0.0.28`** *(completed in #1343; Blood `v0.0.28` `c3b7430d`, verified Nix SHA-256/NAR SRI hashes, `Blood` 4/4, `Native UI Release` 4/4, `Nix` 2/2, `Desktop E2E Linux & Windows` green; fixed pre-existing GTK4 `views_notes.c` `-Werror=format-truncation` and WinUI 3 `AutomationLiveSetting` import)*
  - **Scope:** `blood/workspace.blood`, `blood/package.lock`, `blood/ffi-bridge/{package.blood,package.lock}`, `blood/packages/**` (including engine version strings in `brulion_cli/{main,rpc}.blood`, `brulion_devtools/types.blood`, `brulion_mcp/mcp_server.blood`, `brulion_shell/handlers_vault.blood`), `blood/wasm-plugins/**`, `blood/scripts/build-blood-plugins.sh`, `scripts/{native-android-build.sh,bench-linux-webview.mjs}`, `nix/packages/{blood-toolchain,default,native-gtk4}.nix`, `nix/modules/default.nix`, `.github/workflows/{blood,native-android-e2e,native-release}.yml`, `blood/README.md`, `docs/{NATIVE-UI,BLOOD-MIGRATION-REPORT,ARCHITECTURE,TAURI,THREAT_MODEL,DECISIONS,MANUAL_CHECKS}.md`, `AGENTS.md`, `CLAUDE.md`, `GEMINI.md` (leave historical release changelogs in `docs/guide/{en,pl,de}/` untouched).
  - **Problem:** Brulion pins Blood `v0.0.24` (`41b020de0f8213cccfbd1d538d937ca0eb4b9c1a`, 2026-12-26), while upstream `anomalyco/blood` has shipped `v0.0.25` (2026-12-27), `v0.0.26` (2026-12-28), `v0.0.27` (2026-12-30), and `v0.0.28` (`c3b7430d145ebedb7248e0b92a86780d14c8c211`, 2026-12-30). Upgrading crosses breaking compiler, stdlib, and package changes in `v0.0.26`–`v0.0.28` (`CACHE_FORMAT` `43 → 47`, `bytes.Writer` removal, `std.Storable` / `std.Clone` constraints, `bsqlite` `.Random` cap & `sql.sqlite` `export_bytes`, `mcp` protocol `2026-07-28` & `Tool.Result.structured`, `crypto.awslc`/`tls.awslc` replacing `openssl`, `ui.Input.Wheel` changes, and stricter ownership/FFI/capability checks).
  - **Acceptance criteria:** (1) Pin Blood `v0.0.28` (`c3b7430d145ebedb7248e0b92a86780d14c8c211`) across Blood manifests/lockfiles, `nix/packages/blood-toolchain.nix` (verified `linux-x86_64` / `linux-arm64` SHA-256 hashes from upstream `SHA256SUMS.txt` plus refreshed `packagesSrc` hash), CI workflows, scripts, and runtime `blood-0.0.28` version strings. (2) Migrate `blood/packages/`, `blood/ffi-bridge/`, and `blood/wasm-plugins/` through `v0.0.24 → v0.0.28` breaking changes (`blood rewrite` + manual updates) without weakening capability/ownership checks, `docs/THREAT_MODEL.md` Rust crypto/TLS TCB boundaries, or C11 ABI (`brulion_blood_*`) contracts. (3) Update active documentation references (`blood/README.md`, `docs/*.md`, `AGENTS.md`, `CLAUDE.md`, `GEMINI.md`) to `v0.0.28`. (4) All four native shells (Linux GTK4, Android Compose, Apple SwiftUI, Windows WinUI 3), hybrid Rust FFI adapter, and offline Nix `.#brulion-gtk4` build pass on `v0.0.28`.
  - **Test plan:** `blood check`, `blood lint`, and `blood test` across `blood/` and `blood/ffi-bridge/` on `v0.0.28` (including Polish UTF-8 `ąćęłńóśźż` fixtures and `blood/ffi-bridge/scripts/test-hybrid-adapter.sh`); full `.github/workflows/blood.yml` matrix (Linux GTK4 GUI E2E, Android Compose JNI/Skiko, macOS SwiftUI XCTest + `check-swift-parity.py`, Windows WinUI 3 `.NET 10`); `python3 tests/scripts/tst_blood_host_parity.py`; `nix flake check -L --no-build` and `nix build .#brulion-gtk4`; and verify `rg -n '0\.0\.24' blood/ nix/ .github/ scripts/` returns zero stale toolchain pins.

### Plugin Kernel (Pi Roam + DSH extensibility & Luau removal)

Requested and settled by the owner on 2026-12-31 (`docs/PLUGIN-KERNEL.md`, `docs/DECISIONS.md`):
combine Pi Roam's generational hot-`apply`, `<BuiltIn />` decoration, `switchedTools`, and agent
self-extension with DSH/Cordis's reversible effects, typed UI slot cardinalities, capability seams,
`waterfall` middleware, runtime introspection, and layered profiles — **100% over pure-Rust `wasmi`
(ABI v2) with Blood and Rust as first-class source languages, removing Luau completely**.

* **Settled choices:** **1A** (strictly declarative `ExtNodeDto` + 5 slot cardinalities under CSP;
  zero untrusted JS/DOM), **2A — remove Luau** (`mlua` / `luau0-src` retired in Stage 2 strictly
  after Stage 1 WASM ABI v2 parity; optional desktop Blood Scratch/REPL via external `blood`
  toolchain, never bundling a ~40 MB compiler), **3A** (single-user offline-first + Tailscale/ACP;
  device-local SHA-256 approval, Restricted Mode, App Lock, `.mdenc` isolation, and
  `#![forbid(unsafe_code)]` stay intact).
* **Order & gating.** Land in strict stage order (`Stage 1` → `Stage 2` → `Stage 3` → `Stage 4` →
  `Stage 5`), one verified PR per item; never remove Luau before Stage 1 passes parity and E2E.

- [x] **P2: Plugin Kernel Stage 1 — unified WASM ABI v2 parity, reversible `(plugin_id, gen_id)` effect graph, `app load --wasm`, and `runtime.inspect`**
  - **Scope:** `rust/crates/brulion-wasm-plugins/src/{abi,engine,host_dispatch,page,builtin}.rs`, `rust/crates/brulion-app-shell/src/{ext_overlay,ext_registry,extensions_m9b,methods,protocol/}.rs`, `src-tauri/src/extensions_vm/`, `src-tauri/src/ipc_server/`, `rust/crates/brulion-cli/src/commands/wasm.rs`, `plugins/brulion-plugin-sdk/`, `blood/packages/brulion_plugin_sdk/`, `web/src/rpc/protocol.generated.ts`, `docs/{PLUGIN-KERNEL,WASM-PLUGINS,CLI,TAURI}.md`.
  - **Problem:** Today `PluginManifest` in `rust/crates/brulion-wasm-plugins/src/abi.rs` lacks `version`, `icon`, `requires`, `defaultEnabled`, `sourceLang`, `declaredCaps`, `contributions`, `decorators`, `replaceViews`, `inputRules`, `tagStyles`, `theme`, `middleware`, `toolsets`, `seams`, and `docs`; `app load` in `src-tauri/src/extensions_vm/session_live.rs` is Luau-only; plugin registrations are not leased to reversible `(plugin_id, gen_id)` generations with atomic rollback; and agents have no `runtime.inspect` or `plugin.docs.*` introspection endpoint.
  - **Acceptance criteria:** (1) Negotiate `brulion_abi_version() -> 2` alongside ABI v1 backwards compatibility, with full `PluginManifestV2` validation (64 KiB cap, dependency cycle detection, `declaredCaps` vs `permissions` check, docs readable without running guest code) and optional `brulion_dispose`. (2) Complete `brulion.app.*` (`state`, `commands`, `settings`, `get`, `set`, `navigate`, `open`, `back`, `run`, `toast`, `notify`, `timer.*`) host dispatch parity honoring `is_restricted_app_setting`, App Lock, and Restricted Mode. (3) Implement `PluginKernelState` with `(plugin_id, gen_id)` reversible effects and atomic stage-and-swap rollback so a failing reload leaves `old_gen` untouched and unloading unwinds every timer/hook/slot/view. (4) Expose `app load --wasm`, `runtime.inspect`, and `plugin.docs.{list,read}` across `brulion-app-shell`, regenerated `protocol.generated.ts`, `brulion-cli`, and MCP (`--read-only` / `--allow-destructive` respected).
  - **Test plan:** Fail-first unit tests in `brulion-wasm-plugins` and `brulion-app-shell` verifying atomic rollback preserves `old_gen`, unloading unwinds timers/slots, restricted settings and WASI imports fail closed, `requires` cycles are rejected, and Polish UTF-8 (`ąćęłńóśźż`) survives ABI v2 manifest/docs/RPC round-trips; desktop E2E exercising `app load --wasm`, `runtime.inspect`, `plugin.docs.read`, and hot-swap rollback in the running app.

- [x] **P2: Plugin Kernel Stage 2 — remove Luau (`mlua` / `luau0-src`) completely after Stage 1 WASM ABI v2 parity**
  - **Scope:** `rust/Cargo.toml`, `rust/Cargo.lock`, `rust/crates/brulion-extensions/`, `rust/crates/brulion-syntax/src/{lib,luau}.rs`, `src-tauri/src/{main,extensions_vm/,ipc_server/}.rs`, `src-tauri/Cargo.lock`, `src-wasm/Cargo.toml`, `src-wasm/Cargo.lock`, `web/src/{views,shell,rpc,i18n}/`, `tests/desktop/`, `tests/web/`, `tests/scripts/tst_extensions_manifest.py`, `docs/{EXTENSIONS,THREAT_MODEL,WASM-PLUGINS,CLI,TAURI,PLUGIN-KERNEL}.md`, `docs/guide/{en,pl,de}/`, `CLAUDE.md`. Depends on Stage 1.
  - **Problem:** Once WASM ABI v2 covers every plugin capability, keeping `mlua` / `luau0-src` maintains a duplicate C++ scripting runtime, forces the `unsafe` `LC_NUMERIC=C` startup pin in `src-tauri/src/main.rs`, splits tests/docs/UI across `#extension` Luau pages and `Plugins/` WASM notes, and enlarges release binaries.
  - **Acceptance criteria:** (1) Migrate remaining Luau-only desktop E2E suites (`tests/desktop/{notebook-extensions,extensions-api-smoke,extensions-brulion-app,extension-ui-slots,extension-input-rules-tag-styles-replace,extension-timers-notify,extension-reactions,extension-hooks-examples}.test.mjs`) to ABI v2 WASM fixtures first and verify parity. (2) Remove `mlua` / `luau0-src` from all Cargo manifests/lockfiles, delete the Luau VM engine (`engine/*`, `convert.rs`, `sandbox.rs`, `selftest.rs`, `typecheck.rs`, `brulion.d.luau`), delete `rust/crates/brulion-syntax/src/luau.rs`, and remove the `unsafe` `LC_NUMERIC=C` pin in `src-tauri/src/main.rs` (updating `docs/THREAT_MODEL.md` `src-tauri/` `unsafe` file count from 7 to 6). (3) Keep language-neutral `Host`/`NotebookHost`/`Variant`/`viewtree`/`appapi`/`themepage`/`events`/`reactions`/`macros` pure Rust with zero `mlua` dependency. (4) Replace Luau console / `#extension` creation UI and `docs/guide/{en,pl,de}/` copy honestly (pointing to WASM plugins / Blood & Rust SDKs per `docs/UI-COPY.md`), and replace `tst_extensions_manifest.py` with a WASM Plugin Kernel manifest drift check.
  - **Test plan:** Verify `rg -n 'mlua|luau0-src' rust/ src-tauri/ src-wasm/` returns zero matches; run `cargo metadata --locked`, `cargo fmt`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, `cargo deny`, and `scripts/rust-bridge-check.py` across `rust/`, `src-tauri/`, `src-wasm/`, `plugins/`; `npm --prefix web run check && npm --prefix web run build`; `scripts/desktop-test.sh`; `scripts/web-test.sh`; and `tst_docs_integrity.py` + `tst_agent_skills.py` + `tst_ci_coverage.py`.

- [ ] **P2: Plugin Kernel Stage 3 — typed UI slot tree (5 cardinalities), `builtinSlot` `<BuiltIn />` decorators, and CSS boundaries**
  - **Scope:** `rust/crates/brulion-extensions/src/viewtree.rs` (or refactored plugin-core), `rust/crates/brulion-app-shell/src/{ext_overlay,protocol/}.rs`, `web/src/rpc/protocol.generated.ts`, `web/src/shell/{ShellContributionItems,ExtensionViewRenderer,AppShell}.tsx`, `web/src/views/{PageView,AgentsView,ExtensionHostView}.tsx`, `web/src/styles/app.css`, `docs/{PLUGIN-KERNEL,DESIGN}.md`. Depends on Stage 1.
  - **Problem:** `ShellContributionItems.tsx` currently supports only flat `list` button/menu items across 11 slots, and `replaceView` replaces built-in views all-or-nothing without allowing plugins to wrap/decorate built-in views or register keyed tool cards / page header & footer / Agents composer extensions.
  - **Acceptance criteria:** (1) Implement all 5 slot cardinalities (`single`, `list`, `keyed`, `chain`, `wrap`) in the kernel resolver and frontend slot host while preserving `SLOT_LIMITS`, Restricted Mode, and `DESIGN.md` token hygiene. (2) Add declarative `builtinSlot` node to `ExtNodeDto` / `ExtensionViewRenderer.tsx` (`MAX_WRAP_DEPTH = 4`, cycle guard, automatic fallback to unwrapped `<BuiltIn />` if a decorator traps or times out). (3) Emit `data-slot`, `data-plugin`, and `data-plugin-gen` attributes on every plugin boundary with zero raw `<style>` / `<script>` / arbitrary CSS `url(...)` injection under CSP. (4) Add new declarative slot points: `page.header`, `page.footer`, `agents.composer.controls`, `agents.composer.below`, `agents.toolCard` (`keyed`), `note.blockRenderer` (`keyed`), and `agents.mentionProvider` (`keyed`).
  - **Test plan:** Rust resolver tests covering priority ordering, `chain` first-match, `wrap` nesting + cycle/`MAX_WRAP_DEPTH` cutoff, and Polish UTF-8 labels (`ąćęłńóśźż`); Vitest tests covering all 5 cardinalities, `builtinSlot` decorator trap fallback, and CSP-safe DOM attributes; `tests/desktop` check rendering a `wrap` decorator on `page.footer` and a `keyed` `agents.toolCard` plus before/after desktop and `412×915` screenshots via `app-control`.

- [ ] **P2: Plugin Kernel Stage 4 — Capability Seams, bounded `waterfall` middleware, `switchedTools`, Agent Presets, and layered profiles**
  - **Scope:** `rust/crates/brulion-app-shell/src/`, `src-tauri/src/{acp_agents/,extensions_vm/}.rs`, `rust/crates/brulion-cli/src/`, `web/src/views/{ExtensionsView,AgentsView}.tsx`, `web/src/i18n/{en,pl,de}.ts`, `docs/{PLUGIN-KERNEL,NOTEBOOK-SETTINGS,THREAT_MODEL,CLI}.md`. Depends on Stage 1.
  - **Problem:** Plugins currently only react post-hoc to vault events and cannot contribute scoped, switchable AI agent toolsets (`switchedTools`), structured `prompt-sections`, bounded `waterfall` hooks around turns/tools, swappable importer/exporter/webhook-trigger providers, or composable layered profiles.
  - **Acceptance criteria:** (1) Implement three-role seams (`tools`, `prompt-sections`, `importer`, `exporter`, `webhook-trigger`) with strict size/time caps (`<= 8 KiB` prompt section, `<= 250 ms` per middleware step, max `8` chained middleware plugins). (2) Implement bounded `waterfall` middleware (`agent/pre-step`, `tools/pre-execute`, `tools/post-execute`, `agent/turn-stopping`): `tools/pre-execute` fails closed on plugin error/trap and can deny but never auto-approve confirmation prompts or bypass `notesAccess` / `GrantScope` / App Lock; model-visible mutations are logged in the session transcript. (3) Add `switchedTools` resolution (global → notebook profile → project → thread; explicit disable wins) and declarative `Agent Presets`. (4) Support four-layer declarative profiles (`built-in` → notebook ` ```brulion-plugins ` block / `.brulion/profile.toml` as data only, never auto-approving hashes → device overrides → session/CLI overrides).
  - **Test plan:** Fail-first Rust tests proving `tools/pre-execute` fails closed, cannot bypass `notesAccess`/approval gates, enforces chain/time bounds, and honors explicit disable in layered profiles; CLI/MCP parity tests; desktop E2E toggling a plugin `toolset` per thread and verifying tool visibility and Polish error reporting.

- [ ] **P3: Plugin Kernel Stage 5 — dual-track agent self-extension (`plugin new`, ephemeral approval, Blood/Rust hot-compile `plugin apply`, optional desktop Blood Scratch / REPL)**
  - **Scope:** `rust/crates/brulion-cli/src/commands/wasm.rs`, `src-tauri/src/{extensions_vm/,ipc_server/}.rs`, `web/src/views/ExtensionsView.tsx`, `web/src/shell/ShellExtensionApproval.tsx`, `web/src/i18n/{en,pl,de}.ts`, `blood/wasm-plugins/`, `plugins/`, `docs/{PLUGIN-KERNEL,WASM-PLUGINS,CLI,UI-COPY}.md`. Depends on Stages 1–4.
  - **Problem:** Agents and users need a smooth loop to scaffold, test, prototype, and hot-apply Blood and Rust WASM plugins without restarting Brulion or bundling a ~40 MB compiler binary.
  - **Acceptance criteria:** (1) `brulion-cli plugin new <name> --lang blood|rust` scaffolds a ready-to-build plugin with ABI v2 manifest, view/command/toolset, unit tests, and `README.md`. (2) Ephemeral session plugins (`app load --wasm`) run in memory only, require explicit UI approval for `write`/`ai`/`app`, support one-click revert/unload, clear on restart, and can be exported to a vault plugin note via `plugin export`. (3) Durable `plugin apply <path>` compiles Blood (`blood build --target wasm32-unknown` + Section-2 relink `env -> brulion`) or Rust (`wasm32-unknown-unknown`) on desktop when the toolchain is present, verifies zero WASI imports and `declaredCaps` vs `permissions`, atomically swaps generations (keeping SHA-256 approval mandatory for synced vault notes), and rolls back on failure. (4) Optional desktop **Blood Scratch / REPL** compiles snippets via the external `blood` binary into `wasmi` (`timeout_ms = 2000`, read-only by default) and honestly returns `blood_toolchain_unavailable` when absent or on Android / Browser WASM.
  - **Test plan:** CLI scaffold/check/test integration tests for both `--lang blood` and `--lang rust` (including Polish strings `ąćęłńóśźż`); fail-first tests verifying `plugin apply` refuses WASI imports, keeps device-local SHA-256 approval mandatory on vault notes, rolls back failed compiles, and returns `blood_toolchain_unavailable` when `blood` is missing; desktop E2E covering ephemeral UI approval/revert and durable hot-swap + before/after desktop and `412×915` screenshots via `app-control`.
