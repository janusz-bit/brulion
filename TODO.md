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

- [ ] **P2: Context menus on right-click where the app has actions**
  - **Scope:** `onContextMenu` exists in `web/src/shell/BlockItem.tsx`, `InlineMarkdown.tsx`, `PageTree.tsx` and `web/src/views/TasksView.tsx` only.
  - **Problem (confirm in the running app first):** A right-click on a tab, a search result, a calendar event, an agent thread or a link does nothing, although each has actions reachable elsewhere.
  - **Acceptance criteria:** Every surface that already has a menu of actions (a "more" button or a long-press sheet) opens the same actions on right-click through the shared Menu component; no new actions are invented.
  - **Test plan:** Vitest per surface (the menu opens at the pointer with the same items as the existing trigger); the desktop QA sweep opens each.

- [ ] **P1: Phone touch targets under 44 px in 50 allow-listed families on mobile**
  - **Scope:** `web/src/styles/android-mobile.css`, `web/src/styles/components.css`, `web/src/styles/rich-blocks-views.css`, `web/src/styles/app.css`, `web/src/styles/views/*.css` (CSS scoped to `[data-mobile-shell="true"]` / phone breakpoints using `--brulion-touch-target`), and `tests/android/layout-health-allow.json` (`target-size` entries).
  - **Problem:** Harvested from PR #954's unified layout-health probe and confirmed on the API 34 Android emulator: 50 `target-size` families in `tests/android/layout-health-allow.json` (phone chrome `mobile-*`, chips, segmented controls, form fields, per-view buttons, `allpages-*`, `calendar-*`, `tasks-*`, `settings-*`, etc.) currently render under DESIGN.md's 44 px minimum touch-target threshold (`--brulion-touch-target`).
  - **Acceptance criteria:** Raise interactive touch targets across the phone shell to `>= 44 px` (`--brulion-touch-target`, rows `>= 48 px` where applicable) without causing horizontal overflow or layout collisions on 412×915 / 360×800, and delete the resolved `target-size` entries from `tests/android/layout-health-allow.json` in the same PR so the layout-health stale-entry gate proves each fix.
  - **Test plan:** Vitest CSS/layout regression tests for touch-target sizing at phone width; real-app before/after screenshots at 412×915 (`app-control.sh`); Android emulator E2E (`e2e-android` label) passing with 0 new and 0 stale allow-list entries.

- [ ] **P2: UX benchmark round 9 on the React app**
  - **Scope:** `scripts/ux-bench/`, `docs/UX-BENCHMARK.md`.
  - **Problem:** The React app has never been measured against Obsidian and T3 Code; of round 8's seven gaps three persist by reading the code.
  - **Acceptance criteria:** Round 9 is run on the current release with the blind judges and its results and ranked gaps are in `docs/UX-BENCHMARK.md`.
  - **Test plan:** The round's own manifest, votes and aggregate, as `docs/UX-BENCHMARK.md` describes.
