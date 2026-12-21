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

- [ ] **P1: One layout-health probe for desktop and Android with contrast, target size, focus return, hover-only controls and unresolved placeholders**
  - **Scope:** `web/src/shell/ipcDomBridge.ts:1535-1559` (`layoutHealth`), `tests/android/lib/sweep.mjs:28-64`, `scripts/desktop-qa-sweep.mjs`, `scripts/mobile-qa-sweep.mjs`, `.agents/skills/{desktop-qa,mobile-qa}/`.
  - **Problem:** Desktop and Android measure layout health with two separate probes, and neither measures what the Qt-era lint did (contrast, target size; removed on 2026-12-07 with no successor). The nightly Android sweep visits 46 of 81 surfaces.
  - **Acceptance criteria:** One probe in the web layer serves both transports and reports text contrast against DESIGN.md's thresholds, interactive targets under the touch-target token at phone width, focus that does not return after an overlay closes, controls reachable only by hover at phone width, and text with an unresolved `{placeholder}`; the sweeps fail on new findings against a reviewed allow-list with reasons; the QA skills judge by DESIGN.md's rules, named.
  - **Test plan:** Vitest for each measurement on fixture DOM (a failing and a passing case each); the desktop sweep in `desktop-e2e.yml` on three systems and the Android sweep under the `e2e-android` label.

- [ ] **P2: Context menus on right-click where the app has actions**
  - **Scope:** `onContextMenu` exists in `web/src/shell/BlockItem.tsx`, `InlineMarkdown.tsx`, `PageTree.tsx` and `web/src/views/TasksView.tsx` only.
  - **Problem (confirm in the running app first):** A right-click on a tab, a search result, a calendar event, an agent thread or a link does nothing, although each has actions reachable elsewhere.
  - **Acceptance criteria:** Every surface that already has a menu of actions (a "more" button or a long-press sheet) opens the same actions on right-click through the shared Menu component; no new actions are invented.
  - **Test plan:** Vitest per surface (the menu opens at the pointer with the same items as the existing trigger); the desktop QA sweep opens each.

- [ ] **P2: Sentence case for every English label**
  - **Scope:** `web/src/i18n/en.ts` (about 80 to 130 Title-Case labels), tests that pin them, `docs/UI-COPY.md`.
  - **Problem:** DESIGN.md rules sentence case for section names and about 1,700 labels follow it, the rest do not.
  - **Acceptance criteria:** Every English label is in sentence case except proper nouns and product names; the pull request lists every changed string; a dictionary test keeps it so.
  - **Test plan:** A dictionary test with an explicit list of allowed capitalised words; the end-to-end suites that select by text still pass.

- [ ] **P2: UX benchmark round 9 on the React app**
  - **Scope:** `scripts/ux-bench/`, `docs/UX-BENCHMARK.md`.
  - **Problem:** The React app has never been measured against Obsidian and T3 Code; of round 8's seven gaps three persist by reading the code.
  - **Acceptance criteria:** Round 9 is run on the current release with the blind judges and its results and ranked gaps are in `docs/UX-BENCHMARK.md`.
  - **Test plan:** The round's own manifest, votes and aggregate, as `docs/UX-BENCHMARK.md` describes.
