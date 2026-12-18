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

- **[P1-BUG] Desktop reminders read the CalDAV calendar store from `app_data_dir` instead of `backend.state_dir` (`app_config_dir`), so CalDAV event alarms never ring on Linux** *(verified from PR #888, 2026-12-18)*
  - **Scope:** `src-tauri/src/lib.rs` (`reminders_store_dir` `:534-538`), `src-tauri/src/reminders.rs` (`ReminderEngine::sync_state` `:537-539`), `src-tauri/src/integrations.rs` (`caldav_store_dir` `:2309-2315`, `:4420-4425`)
  - **Problem:**
    - CalDAV sync writes cached calendars under `backend.state_dir()` (`app_config_dir()` -> `~/.config/<id>/calendars/<vault_id>` on Linux; `lib.rs:461-466`, `integrations.rs:4420-4425`), whereas `ReminderEngine::sync_state` resolves `self.caldav_dir` from `self.store_dir` (`reminders_store_dir` = `app_data_dir()` -> `~/.local/share/<id>/calendars/<vault_id>` on Linux; `lib.rs:534-538`, `reminders.rs:537-539`).
    - Because those two directories differ on Linux, `collect_caldav_event_alarms` looks at an empty/missing directory and no CalDAV `VALARM` ever rings on Linux desktop.
  - **Done when:**
    - `ReminderEngine` resolves the CalDAV calendar store from the same base directory (`state_dir` / `caldav_store_dir`) that CalDAV sync writes to (while keeping its own reminder delivery store intact and supporting any shared helper across desktop/Android), so cached CalDAV `VALARM` alarms fire on Linux, macOS, and Windows.
  - **Tests:**
    - Failing-first Rust test constructing `ReminderEngine` with distinct `config_dir` (`state_dir`) and `data_dir` (`store_dir`), populating a CalDAV calendar store with a Polish event (`"Wizyta u dentysty ąę"`, `-PT30M`) where `run_caldav_sync_blocking` writes it, and asserting the engine schedules/fires the alarm.
    - Command: `(cd src-tauri && cargo test --locked reminders)`.

- **[P2-BUG] Notification "Done"/"Snooze" matches task by stale line number without checking content, potentially completing wrong task** *(council-audit-4 Sonnet 5.5, 2026-12-17)*
  - **Scope:** `src-tauri/src/reminders.rs` (`:1747`, `:1998`), `rust/crates/brulion-app-shell/src/shell.rs` (`complete_task_at` `:1795`)
  - **Problem:**
    - Notification actions pass the line index captured when the reminder fired without checking task text; inserting a line above the task before clicking Done/Snooze mutates the neighboring task instead.
  - **Done when:**
    - Done/Snooze verify task text (re-locating the matching line if shifted) and refuse to modify any line if no match exists.
  - **Tests:**
    - Failing-first Rust test with two Polish tasks (`Zadanie ąę`, `Inne zadanie`) and a line inserted between firing and clicking Done.
    - Commands: `(cd src-tauri && cargo test --locked reminders)`, `(cd rust && cargo test -p brulion-app-shell)`.

- **[P2-BUG] "Cancel" in the deletion-guard modal fails on desktop and leaves the modal open** *(audit W3-CRYPTO-SYNC-PUBLISH, 2026-12-16)*
  - **Scope:** `src-tauri/src/sync.rs` (`sync_resolve_deletion_guard`, `:2050-2060`), `web/src/store/appStore.ts` (`resolveSyncDeletionGuard`, `:5067-5072`)
  - **Problem:**
    - The frontend sends `'cancel'` (`appStore.ts:5070`, documented in `nativeBridge.ts:2087`). The Rust side accepts only `allow` and `keep`, so `other =>` returns `Err("Invalid deletion guard decision 'cancel'…")`.
    - The `await` rejects, so `set({syncDeletionGuardOpen:false})` never runs. `void handleAction('cancel')` leaves an unhandled rejection.
    - The browser path handles cancel (`browserWebdavSync.ts:1663`).
  - **Done when:**
    - Desktop `cancel` clears the vault's pending deletions and returns a not-run result.
    - The modal closes, and it also closes when the call fails.
  - **Tests:**
    - A Rust test that `"cancel"` is accepted and clears the pending deletions.
    - A Vitest test where `syncResolveDeletionGuard` rejects: the modal closes and no unhandled rejection is left.
    - Commands: `(cd src-tauri && cargo test --locked sync)`, `npm --prefix web run check`.

- **[P2-BUG] Source mode autosave silently overwrites outside edits (sync, agent, hook) that arrive while typing** *(audit W3-SHELL-EDITOR-ACP-TAURI, 2026-12-16)*
  - **Scope:** `web/src/views/PageView.tsx` (source-session effect `:876-910`, debounce `:912-933`, `persistSourceContent` `:620-664`), `web/src/store/appStore.ts` (`savePageContent`, `:4279-4292`)
  - **Problem:**
    - An outside change (Syncthing, AI agent, `page.append`, Chat Hook) causes `refreshCoreData` to replace `activePage`.
    - While the Source draft is `dirty`, `PageView.tsx:893-899` sets `session.savedContent = nextContent` (forgetting the draft's base) and keeps the draft.
    - After 450 ms, debounce calls `savePageContent(pageId, draft)`, which calls `page.write` without `baseContent` (`appStore.ts:4292`), bypassing the conflict check in `shell.rs:4831-4840`.
    - Result: outside text disappears from disk with no conflict or toast.
  - **Done when:** Source-mode saves pass `baseContent` (the content the draft is based on, prior to the outside change). On `page_conflict`, the outside edit is preserved via 3-way merge or a conflict notice/dialog showing both versions. Normal saves without outside edits work as before.
  - **Tests:**
    - Failing Vitest test first in `web/src/views/PageView.test.tsx`: type into Source draft (`Zażółć gęślą jaźń`), before debounce fires swap `activePage.content` to a version with `- Notatka z telefonu: żółw`, advance timers, assert `page.write` sends `baseContent` and the outside line is preserved (merged or surfaced as conflict).
    - Command: `npm --prefix web run check`.

- **[TEST] Import/export round-trip E2E with Polish names (WASM + desktop)** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `tests/web/wasm-app.e2e.mjs`, `tests/desktop/import-export.test.mjs` (new), fixtures under `tests/data/`
  - **Problem:** `io.importFiles` and `io.exportPage` (`protocol.generated.ts:4738,4741`) are not called by any E2E (`grep importFiles tests/` gives nothing). The WASM "Import/Export clean load (B2)" test only opens the dialog. Nothing checks that an Obsidian/Logseq folder with `Notatki/Żółw — łąka.md`, `[[wiki-links]]`, embedded `![[zdjęcie ż.png]]`, CRLF files and front-matter survives import and comes back byte-identical on export.
  - **Done when:**
    - A fixture vault (Polish file and folder names, CRLF, attachments, nested folders) is imported through the UI in WASM (file chooser) and on desktop.
    - Pages, links, backlinks and attachments resolve.
    - Exporting a page as Markdown/HTML returns the source bytes or escaped HTML (no raw `<script>` from the note).
    - Malformed input (empty file, invalid UTF-8) gives an error toast, not a crash.
  - **Tests:** `scripts/web-test.sh -- --grep import`; `scripts/desktop-test.sh -- --test-name-pattern import`.
