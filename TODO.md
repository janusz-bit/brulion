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

- [ ] **P3: UI polish & i18n parity — `CommandPalette` shortcut display, `LogsView` chip overflow, `Macros` language refresh, 820 px tablet rail labels, and CalDAV / conflict toast pluralization**
  - **Scope:** `web/src/shell/CommandPalette.tsx`, `web/src/shell/ShortcutField.tsx`, `web/src/styles/views/LogsView.css`, `web/src/store/appStore.ts`, `web/src/shell/AppShell.tsx`, `web/src/styles/app.css`, `web/src/views/SettingsCalDavCard.tsx`, `web/src/views/CalendarView.tsx`, `web/src/views/TasksView.tsx`, `web/src/i18n/{en,pl,de}.ts`, `rust/crates/brulion-app-shell/src/shell.rs`, `src-tauri/src/integrations.rs`.
  - **Problem:** (1) `CommandPalette.tsx:319-321` displays raw Tauri accelerator `CommandOrControl+Shift+Space` instead of `Ctrl+Shift+Space` / `⌘⇧Space`, truncating the description. (2) `LogsView.css:37-47` clips category chips (`io`/`system`/`app` unreachable) with a hidden scrollbar. (3) `Macros` dialog (`appStore.ts:7167-7168`, `AppShell.tsx:355`) shows built-in macros in the previous UI language on first open after switching language. (4) Tablet rail at `820 px` (`app.css:1009-1022`) breaks words mid-word (`Dokumentac/ja`, `Gewohnheit/en`). (5) Conflict toast (`shell.rs:6465-6468`) lacks plural forms (`Detected 1 conflict files` / `Wykryto 1 plików konfliktów`), and CalDAV sync toast (`integrations.rs:2876-2887`, `SettingsCalDavCard.tsx:412`, `CalendarView.tsx:600`, `TasksView.tsx:582`) shows untranslated English `Synced 1 calendar event(s)` in PL/DE interfaces.
  - **Acceptance criteria:** `CommandPalette` formats platform shortcuts cleanly; all `LogsView` category chips are reachable without hidden clipping; built-in macros refresh immediately on language change; tablet 820 px rail labels do not split words mid-word awkwardly; conflict and CalDAV sync toasts use proper `en`/`pl`/`de` pluralization with zero `(s)` strings (`docs/UI-COPY.md`).
  - **Test plan:** Failing unit tests (Vitest for `CommandPalette`, `Macros` language switch, `CalDav` pluralized toasts across `en`/`pl`/`de`; Rust test for conflict toast singular/plural) + desktop/820 px verification.
