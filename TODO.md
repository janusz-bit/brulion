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

### UI/UX quality program (approved by the owner on 2026-12-20)

One coordinating thread works these items in order and merges them one pull request at a time; do
not pick them up in a parallel loop. Background: a study of the 110 UI fix pull requests merged
since the React frontend replaced Qt (2026-12-07) found that the two largest classes are state
shown wrong or stale (39) and dead or unwired controls (29), that 12 of 14 sampled fixes were merged
without their author running the real app, and that DESIGN.md names no CSS token, file or React
component. The program binds UI/UX quality by tests and shared code first and by agent skills
second. The last three items carry decisions the owner may still change.

- [ ] **P1: Agent guidance: skills in .agents/skills, change verification in app-control, ui-copy, routing, stale Qt docs marked**
  - **Scope:** `.claude/skills/{app-control,desktop-qa,mobile-qa}`, new `.agents/skills/`, `CLAUDE.md`, `docs/UI.md`, `docs/ARCHITECTURE.md`, `docs/REDESIGN.md`, `tests/data/goldens/newlook/`, new `docs/UI-COPY.md`, new `tests/scripts/tst_agent_skills.py`, `.github/workflows/script-tests.yml`.
  - **Problem:** Claude Code reads project skills only from `.claude/skills`; Codex, Gemini CLI and Antigravity read `.agents/skills`. No skill says how to prove a change in the running app or how to write UI text. `docs/UI.md` (10,047 lines) describes the deleted Qt interface in the present tense.
  - **Acceptance criteria:** The skills live in `.agents/skills/<name>` with per-skill symlinks in `.claude/skills/<name>`; `GEMINI.md` resolves to `CLAUDE.md`; app-control has a feature map (command, observation) and the second-observation rule; a `ui-copy` skill applies `docs/UI-COPY.md`; `CLAUDE.md` routes each kind of UI work to its skill and stays under 30,000 bytes; the Qt-era documents say what they are.
  - **Test plan:** `tests/scripts/tst_agent_skills.py` in `script-tests.yml`: skill frontmatter, symlinks, the size of `CLAUDE.md`, every path and every `brulion-cli app` command the skills name exists; self-tests on broken fixtures.

- [ ] **P1: Design-system truth: DESIGN.md names the React carriers, cross-check of DESIGN.md, tokens.css and palette.rs, scale tokens and ratchets**
  - **Scope:** `DESIGN.md:197-199,316-346`, `web/src/styles/tokens.css`, `rust/crates/brulion-app-ui/src/palette.rs`, `web/src/components/SegmentedControl.tsx:34-44,66`, the stylesheet of `m10a-banner`, new `tests/scripts/tst_design_tokens.py`, new `web/src/styles/scaleRatchet.test.ts`, new `.claude/rules/design.md`.
  - **Problem:** Token values live in three places with no cross-check and already disagree twice (`DESIGN.md:33` `#f3f5f7` against `#f0f2f5`; the day heading 30 px against 25 px). There is no token for stacking levels (132 raw `z-index` values on 42 levels) or the touch target (175 hard-coded 44/48 px). `SegmentedControl`'s arrow keys leave focus on the old option (96 uses). `m10a-banner--danger` is used and has no CSS rule.
  - **Acceptance criteria:** DESIGN.md names today's carriers and follows the shipped values; one script fails when the three sources disagree or a token appears on one side only; stacking and touch-target tokens exist; per-file ratchets stop new raw font sizes, `z-index` values, target sizes, raw `<button>` and raw dialogs; `SegmentedControl` moves focus with the value; the danger banner is styled; a path-scoped rule file states each rule with the test that enforces it.
  - **Test plan:** `tests/scripts/tst_design_tokens.py` with broken fixtures; Vitest ratchets with per-file baselines that only go down; `SegmentedControl.test.tsx` (two arrow presses, a disabled option, Home/End, both roles); a test that every `m10a-banner--*` modifier used in TSX has a rule; a test that every test named in the rule file exists.

- [ ] **P1: Runtime truth: uncaught JS errors in app state, a shared latest-wins guard, IPC and event parity checks**
  - **Scope:** `web/src/shell/ipcDomBridge.ts:1535-1559` (`app state`), `web/src/main.tsx`, the 18 files with hand-rolled request counters, `web/src/rpc/nativeBridge.ts`, `src-tauri/src/lib.rs:191` (`generate_handler!`), `tests/desktop/lib/`, new `tests/scripts/tst_ipc_parity.py`, `docs/TAURI.md`, `docs/CLI.md`, `docs/PRIVACY.md`.
  - **Problem:** Nothing sees an uncaught exception or unhandled rejection in the real desktop WebView. Stale state comes from races guarded by 45 hand-written sequence counters. Web and Rust can disagree on a command's name or arguments without any check (#888: an argument Tauri dropped silently). 272 empty `.catch` handlers and 200 empty `catch` blocks.
  - **Acceptance criteria:** `app state` carries `jsErrors` (bounded, in memory only, never sent); every desktop end-to-end test fails when an uncaught error occurred; one guard replaces the hand-written counters; a script fails on an unregistered command, an undeclared argument, or a `brulion:*` event without a listener; the number of swallowed errors per file can only fall.
  - **Test plan:** Vitest for the log (real `ErrorEvent` and `PromiseRejectionEvent`), the guard (out-of-order resolution, unmount) and the ratchet; a desktop test that the channel is live; `tests/scripts/tst_ipc_parity.py` with broken fixtures in `script-tests.yml`.

- [ ] **P1: Overlay primitives (Popover, Menu, Tooltip, Switch, Field) with a component gallery and usage ratchets**
  - **Scope:** `web/src/components/`, `web/src/shell/overlayStack.ts:102` (`useOverlay`), `useAndroidBackHandler`, `useViewportClampedPopover`, the hand-written overlays in `web/src/shell` and `web/src/views`, `tests/android/mobile-surface-manifest.json`.
  - **Problem:** Ten shared components exist and none is a popover, menu, tooltip, switch or field, so the code holds 32 hand-written dialogs, 21 menus, 20 listboxes, 47 switches and about 480 native `title` tooltips; the fix classes focus and keyboard (19 of 110), desktop and phone differences (19), overflow (16) and popups (13) recur per feature.
  - **Acceptance criteria:** The five components exist on `useOverlay` with Escape, focus trap and return, Android back and viewport clamping, and look like today's hand-written ones; a gallery page shows every shared component in every state in both themes and is reachable through the remote control and in the browser build; the first hand-written instances are replaced with no visible change; per-file ratchets stop new hand-written ones.
  - **Test plan:** Vitest per component (keyboard, focus return, roles, phone width); before/after pictures of every replaced instance from the real app; the gallery in the desktop and Android QA sweeps.

- [ ] **P1: app-control scenes, both themes, by-name picture diff and source labels; CI publishes the desktop binary for UI pull requests**
  - **Scope:** `scripts/app-control.sh`, `tests/desktop/lib/png.mjs`, `.agents/skills/app-control/`, `.github/workflows/desktop-e2e.yml:205-212`, `.github/workflows/tauri-desktop.yml`, `nix/packages/`.
  - **Problem:** 10 of 38 CSS pull requests of 2026-12-14..20 had no pictures and four fixes skipped the real app for lack of WebKitGTK: no workflow publishes a desktop binary for an ordinary pull request, and the recipe that runs a CI build without compiling exists only in an agent's notes. Pictures do not say which build produced them.
  - **Acceptance criteria:** `app-control.sh` takes a named list of scenes in both themes at the desktop and the phone size, writes a label beside every picture (real app, browser build or mock; commit; size; theme), and compares two sets by name; a pull request that touches `web/src` or `src-tauri` gets a downloadable Linux binary (x86_64 and aarch64) and keeps its sweep pictures on green runs; one command fetches such a build and runs it on a host without a compiler.
  - **Test plan:** Script tests for the scene list, the label and the diff on fixture pictures; the workflow change proved by its own run on the pull request; the fetch command proved on the Raspberry Pi with that run's artifact.

- [ ] **P1: One layout-health probe for desktop and Android with contrast, target size, focus return, hover-only controls and unresolved placeholders**
  - **Scope:** `web/src/shell/ipcDomBridge.ts:1535-1559` (`layoutHealth`), `tests/android/lib/sweep.mjs:28-64`, `scripts/desktop-qa-sweep.mjs`, `scripts/mobile-qa-sweep.mjs`, `.agents/skills/{desktop-qa,mobile-qa}/`.
  - **Problem:** Desktop and Android measure layout health with two separate probes, and neither measures what the Qt-era lint did (contrast, target size; removed on 2026-12-07 with no successor). The nightly Android sweep visits 46 of 81 surfaces.
  - **Acceptance criteria:** One probe in the web layer serves both transports and reports text contrast against DESIGN.md's thresholds, interactive targets under the touch-target token at phone width, focus that does not return after an overlay closes, controls reachable only by hover at phone width, and text with an unresolved `{placeholder}`; the sweeps fail on new findings against a reviewed allow-list with reasons; the QA skills judge by DESIGN.md's rules, named.
  - **Test plan:** Vitest for each measurement on fixture DOM (a failing and a passing case each); the desktop sweep in `desktop-e2e.yml` on three systems and the Android sweep under the `e2e-android` label.

- [ ] **P2: UI copy bound by checks: plural forms, hard-coded strings, accessibility lint**
  - **Scope:** `web/src/i18n/{en,pl,de}.ts`, `web/src/i18n/index.ts:130-175` (`translatePlural`), `web/src/i18n/i18n.test.ts:224`, non-test TSX with literals in `aria-label`, `placeholder` and `title`, `web/package.json` (`lint`), a new oxlint configuration.
  - **Problem:** 191 of 212 strings with `{count}` have no plural forms and in about 30 the noun stands in one fixed form; a test pins "Zamieniono 4 wystąpień"; at least 10 English literals are hard-coded; oxlint runs with its accessibility rules off.
  - **Acceptance criteria:** Every string whose noun depends on `{count}` has One/Few/Many forms in the three languages; no user-visible literal outside the dictionaries; oxlint's `jsx-a11y` rules are on and the code passes them without blanket disables.
  - **Test plan:** A dictionary test that flags a `{count}` followed by a noun outside a plural triple (reviewed allow-list); Vitest of the corrected strings with Polish counts 1, 2, 5, 22; the lint in `web.yml`.

- [ ] **P2: UX benchmark driver plays against the React app, with a real-app smoke check**
  - **Scope:** `scripts/ux-bench/brulion.mjs:477,672`, `scripts/ux-bench/run-round.sh`, `tests/scripts/tst_ux_bench.sh`, `tests/desktop/`, `docs/UX-BENCHMARK.md`.
  - **Problem:** All eight rounds scored the deleted Qt app. On `main` the driver clicks the retired tab "ACP Agents" and waits for the removed test id `agents-tabs-bar`, and no check runs it against the real app.
  - **Acceptance criteria:** Every scenario of the driver completes against the current desktop app; a smoke run of the driver is part of the desktop end-to-end tests.
  - **Test plan:** `run-round.sh --round 0 --apps brulion` against the built binary in `desktop-e2e.yml`.

- [ ] **P2: WebView2 browser accelerator keys off on Windows**
  - **Scope:** `src-tauri/src/webview_privacy.rs` (`harden`).
  - **Problem (confirm in code first):** WebView2 keeps its browser accelerators (F5 and Ctrl+R reload, Ctrl+P print, Ctrl+F find, F12) while the app's own shortcuts expect to own the keyboard.
  - **Acceptance criteria:** `AreBrowserAcceleratorKeysEnabled` is off on the live WebView2 settings; clipboard, undo and caret keys keep working; the app's own shortcuts for search, print and zoom still work.
  - **Test plan:** A Windows unit test of the settings call beside the existing ones; the key presses themselves go to `docs/MANUAL_CHECKS.md` (synthetic DOM events do not reach browser accelerators).

- [ ] **P2: Rich-text paste (text/html) into the editor as Markdown**
  - **Scope:** `web/src/shell/BlockItem.tsx:2518`, `web/src/shell/BlockOutliner.tsx:4179` (`handleAppendPaste`), the HTML-to-Markdown converter of the Web Clipper in `rust/crates/`.
  - **Problem (confirm in code first):** Paste handles image files and plain text only: text copied from a browser or an office document loses its links, lists and emphasis.
  - **Acceptance criteria:** Pasting `text/html` inserts Markdown converted by the Rust converter (never raw HTML), with a plain-text paste shortcut that skips conversion; plain-text and image paste behave as before.
  - **Test plan:** Rust tests of the conversion on malicious and malformed HTML and Polish text; Vitest of the paste paths; a Playwright test in the browser build with a real clipboard event.

- [ ] **P2: No unpainted first frame on desktop start**
  - **Scope:** `src-tauri/tauri.conf.json` (`app.windows[0]`: `visible: false`, no `backgroundColor`), `src-tauri/src/platform_desktop.rs:1166` (`win.show()`).
  - **Problem (confirm in the running app first):** The window may show before the interface has painted, with the WebView's default background instead of the theme's.
  - **Acceptance criteria:** The window appears only after the first paint, or with the active theme's background colour, in both themes on Linux, Windows and macOS.
  - **Test plan:** A desktop end-to-end test that reads the first screenshot after the window maps and fails on a frame without the theme's background; what cannot be observed by a test goes to `docs/MANUAL_CHECKS.md`.

- [ ] **P2: Context menus on right-click where the app has actions**
  - **Scope:** `onContextMenu` exists in `web/src/shell/BlockItem.tsx`, `InlineMarkdown.tsx`, `PageTree.tsx` and `web/src/views/TasksView.tsx` only.
  - **Problem (confirm in the running app first):** A right-click on a tab, a search result, a calendar event, an agent thread or a link does nothing, although each has actions reachable elsewhere.
  - **Acceptance criteria:** Every surface that already has a menu of actions (a "more" button or a long-press sheet) opens the same actions on right-click through the shared Menu component; no new actions are invented.
  - **Test plan:** Vitest per surface (the menu opens at the pointer with the same items as the existing trigger); the desktop QA sweep opens each.

- [ ] **P2: Android settings row for battery optimisation and late reminders**
  - **Scope:** `src-tauri/plugins/brulion-android/android/src/main/`, `web/src/views/` (Settings, reminders), `web/src/i18n/{en,pl,de}.ts:androidSetBgHint`, `docs/ANDROID.md:269-276`.
  - **Problem (confirm in code first):** When Android's battery optimisation delays reminders, the app only shows a hint; the user cannot see whether Brulion is exempt or reach the system screen from the app.
  - **Acceptance criteria:** Settings shows whether battery optimisation applies to Brulion (`PowerManager.isIgnoringBatteryOptimizations`) and opens the system's battery-optimisation list (`ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS`); no new manifest permission (`docs/GOOGLE_PLAY.md`).
  - **Test plan:** Kotlin unit tests of the plugin command; Vitest of the row in both states; the Android end-to-end lane reads the row on the emulator.

- [ ] **P2: Sentence case for every English label**
  - **Scope:** `web/src/i18n/en.ts` (about 80 to 130 Title-Case labels), tests that pin them, `docs/UI-COPY.md`.
  - **Problem:** DESIGN.md rules sentence case for section names and about 1,700 labels follow it, the rest do not.
  - **Acceptance criteria:** Every English label is in sentence case except proper nouns and product names; the pull request lists every changed string; a dictionary test keeps it so.
  - **Test plan:** A dictionary test with an explicit list of allowed capitalised words; the end-to-end suites that select by text still pass.

- [ ] **P2: Engine floor: a test of the web features the frontend uses, and the macOS minimum that follows**
  - **Scope:** `web/src/styles/*.css` (`color-mix()` 86 uses, `scrollbar-width` 60), `src-tauri/tauri.conf.json` (`minimumSystemVersion` 11.0), `.github/release-notes.md:13-16`.
  - **Problem:** The advertised minimum systems ship engines that lack features the stylesheets use without a fallback (macOS 11 to 13.0 has no `color-mix()`); nothing ties the advertised floor to the code.
  - **Acceptance criteria:** A test lists the CSS and JS features in use against a table of the engine version each needs and fails when one exceeds the declared floor; the macOS minimum and the release notes state the floor the code really needs.
  - **Test plan:** The feature test in Vitest with fixtures for a too-new feature; `scripts/sync-versions.py --check` and the release-notes checks unchanged.

- [ ] **P2: UX benchmark round 9 on the React app**
  - **Scope:** `scripts/ux-bench/`, `docs/UX-BENCHMARK.md`.
  - **Problem:** The React app has never been measured against Obsidian and T3 Code; of round 8's seven gaps three persist by reading the code.
  - **Acceptance criteria:** Round 9 is run on the current release with the blind judges and its results and ranked gaps are in `docs/UX-BENCHMARK.md`.
  - **Test plan:** The round's own manifest, votes and aggregate, as `docs/UX-BENCHMARK.md` describes.
