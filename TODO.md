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

- **[P1-BUG] Browser WASM edition never draws vault images (`attachments.list` leaves `previewUrl` empty and `resolveNoteAssetUrl` falls back to 404 `/<path>`)** *(verified from PR #889, 2026-12-18)*
  - **Scope:** `web/src/rpc/wasmBridge.ts` (or `web/src/rpc/client.ts`), `web/src/shell/assetUrls.ts`, `tests/web/wasm-app.e2e.mjs` (plus `rust/crates/brulion-app-shell/src/workspace_tools.rs` only if backend support is needed)
  - **Problem:**
    - `attachments.list` always returns `preview_url: None` (`rust/crates/brulion-app-shell/src/workspace_tools.rs:1864`), and in the browser WASM edition nothing synthesizes a `blob:`/`data:` URL from `window.__BRULION_WASM__.readVaultFile`.
    - `resolveNoteAssetUrl` (`web/src/shell/assetUrls.ts:80`) therefore falls back to `/<relPath>` on the static web origin, which returns 404 for every embedded vault image (e.g. `![[zdjęcie ż.png]]`) and shows "Nie udało się wczytać obrazu".
  - **Done when:**
    - In the browser WASM edition, embedded vault images (including Polish filenames like `Załączniki/zdjęcie ż.png` and newly imported/pasted images) resolve to working `blob:` or `data:` URLs (managing blob URL lifecycle cleanly without leaking) and render their real pixels with zero 404 console errors.
    - Remove `test.fail` from `"import: a picture of an imported vault is drawn in the browser edition"` in `tests/web/wasm-app.e2e.mjs` (and tighten any 404 tolerance in the import round-trip test if no longer needed).
  - **Tests:**
    - Failing-first check: dropping `test.fail` from `tests/web/wasm-app.e2e.mjs` fails on `main` (`404` / `"Nie udało się wczytać obrazu"`), plus Vitest unit tests for `assetUrls.ts` / WASM `blob:`/`data:` URL resolution with Polish paths.
    - Commands: `npm --prefix web run check`, `scripts/web-test.sh -- --grep import`.

- **[P2-BUG] Notification "Done"/"Snooze" matches task by stale line number without checking content, potentially completing wrong task** *(council-audit-4 Sonnet 5.5, 2026-12-17)*
  - **Scope:** `src-tauri/src/reminders.rs` (`:1747`, `:1998`), `rust/crates/brulion-app-shell/src/shell.rs` (`complete_task_at` `:1795`)
  - **Problem:**
    - Notification actions pass the line index captured when the reminder fired without checking task text; inserting a line above the task before clicking Done/Snooze mutates the neighboring task instead.
  - **Done when:**
    - Done/Snooze verify task text (re-locating the matching line if shifted) and refuse to modify any line if no match exists.
  - **Tests:**
    - Failing-first Rust test with two Polish tasks (`Zadanie ąę`, `Inne zadanie`) and a line inserted between firing and clicking Done.
    - Commands: `(cd src-tauri && cargo test --locked reminders)`, `(cd rust && cargo test -p brulion-app-shell)`.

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
