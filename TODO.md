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

- **[P1-BUG] `drawing.save` (`insertIntoPageId`) and `replace.apply`/`replace.preview` corrupt non-UTF-8 notes or leave orphan SVGs on unreadable targets** *(verified from PR #879, 2026-12-18)*
  - **Scope:** `rust/crates/brulion-app-shell/src/editor_extras.rs` (`save_drawing_scene` `:944-995`), `rust/crates/brulion-app-shell/src/workspace_tools.rs` (`preview_replace` `:1480-1550`, `apply_replace` `:1555-1620`)
  - **Problem:**
    - `save_drawing_scene` (`editor_extras.rs:964-994`) writes `assets/<name>.svg` via `vault.write_binary` before validating/reading `insert_into_page_id`, then reads the target note via lossy `vault.read_text(&page_id)` (`:979`) and writes back via `vault.write_text` (`:989`). A Windows-1250 / non-UTF-8 note is silently rewritten with `U+FFFD` while succeeding; an unreadable or encrypted/missing target returns `not_found`/`invalid_params` after already leaving an orphan `.svg` file under `assets/`.
    - `apply_replace` (`workspace_tools.rs:1593-1614`) reads notes via lossy `vault.read_text(path)` and writes back via `vault.write_text`, permanently corrupting any non-UTF-8 note that contains a match with `U+FFFD` while succeeding, and `preview_replace` (`:1505`) counts lossily decoded non-UTF-8 notes in its preview.
  - **Done when:**
    - `save_drawing_scene` validates `insert_into_page_id` and reads the target note via `crate::unwritten::read_utf8_for_edit` **before** calling `vault.write_binary`: non-UTF-8 returns `invalid_params`, unreadable returns `io_error`, missing returns `not_found`, encrypted returns `invalid_params` — in every failure case the note's raw bytes stay untouched and no orphan `.svg` is written under `assets/`. Valid UTF-8 notes (including Polish `ąćęłńóśźż`, BOM, and CRLF) continue to work and preserve line endings.
    - `apply_replace` and `preview_replace` use `crate::unwritten::read_utf8_for_edit` so non-UTF-8 and unreadable notes are skipped (never corrupted, never counted in preview) while valid UTF-8 notes (including Polish `ąćęłńóśźż`, BOM, and CRLF) are previewed and replaced identically as before.
  - **Tests:**
    - Failing-first Rust integration tests in `rust/crates/brulion-app-shell/tests/` covering `drawing.save` with `insertIntoPageId` and `replace.preview`/`replace.apply` on Windows-1250 (`Żółw`) bytes and `MemFs::set_permissions` unreadable notes, asserting exact raw bytes before/after, exact error codes, no orphan `assets/*.svg`, and valid UTF-8 Polish/BOM/CRLF preservation.
    - Command: `(cd rust && cargo test --locked -p brulion-app-shell)`.

- **[P1-BUG] Saved publish targets (`publish_save_target` / `publish_test_target`) keep and send stored Git tokens and WebDAV/Nextcloud passwords when edited to a new server** *(verified from PR #866, 2026-12-17)*
  - **Scope:** `src-tauri/src/io_publish.rs` (`publish_save_target` `:2848-2919`, `publish_test_target` `:2942-2986`)
  - **Problem:**
    - When editing an existing saved publish target by `id`, `publish_save_target` (`src-tauri/src/io_publish.rs:2866-2896`) unconditionally carries over `existing.token`, `existing.password`, and `existing.share_password` whenever the incoming field is omitted/empty, regardless of changes to `kind`, `host_kind`, `api_base`, or `dav_url`.
    - `publish_test_target` (`:2962-2981`) merges `existing.token`, `existing.password`, and `existing.share_password` by `request.id` without checking origin or target kind, transmitting the stored Git PAT or WebDAV/Nextcloud password directly to an unsaved newly entered server origin during a connection test.
  - **Done when:**
    - Stored Git tokens are bound to `(SavedPublishTargetKind::Git, host_kind, normalized HTTP(S) API origin)` (defaulting blank `api_base` per `host_kind` to its default API origin), and WebDAV/Nextcloud `password` / `share_password` are bound to `(SavedPublishTargetKind::Webdav, normalized HTTP(S) origin of dav_url)` (reusing `crate::integrations::http_origin`), fail-closed on malformed/non-HTTP(S) URLs, cleared on kind/host_kind/origin change without a replacement secret, and never sent to unsaved different origins in `publish_test_target`.
    - Editing unrelated fields (`name`, `owner`, `repo`, `branch`, `subpath`, `remote_path`, `username`, `custom_url`, `nextcloud_share`, `share_expiry`, path on same origin) preserves the stored secrets.
  - **Tests:**
    - Extract pure helpers for merging saved publish targets and resolving `publish_test_target` candidates in `src-tauri/src/io_publish.rs` and write failing-first Rust unit tests covering `Git` (`Github`, `Gitlab`, `Forgejo` default vs custom `api_base`), `Webdav` (`dav_url` scheme/host/port changes, `kind` switches `Git` <-> `Webdav` <-> `Local`, malformed/non-HTTP(S) URLs, and same-origin updates with Polish names `Publikacje żółć`).
    - Command: `(cd src-tauri && cargo test --locked io_publish)`.

- **[P2-BUG] Notification "Done"/"Snooze" matches task by stale line number without checking content, potentially completing wrong task** *(council-audit-4 Sonnet 5.5, 2026-12-17)*
  - **Scope:** `src-tauri/src/reminders.rs` (`:1747`, `:1998`), `rust/crates/brulion-app-shell/src/shell.rs` (`complete_task_at` `:1795`)
  - **Problem:**
    - Notification actions pass the line index captured when the reminder fired without checking task text; inserting a line above the task before clicking Done/Snooze mutates the neighboring task instead.
  - **Done when:**
    - Done/Snooze verify task text (re-locating the matching line if shifted) and refuse to modify any line if no match exists.
  - **Tests:**
    - Failing-first Rust test with two Polish tasks (`Zadanie ąę`, `Inne zadanie`) and a line inserted between firing and clicking Done.
    - Commands: `(cd src-tauri && cargo test --locked reminders)`, `(cd rust && cargo test -p brulion-app-shell)`.

- **[P2-BUG] Android reminder settings (Silent/Vibrate, snooze duration, missed toggle) and CalDAV event alarms do not reach native Android scheduler** *(council-audit-2 Fable 5.2, 2026-12-17)*
  - **Scope:** `web/src/views/SettingsRemindersSection.tsx` (`:517`), `web/src/store/appStore.ts` (`:1666-1690`), `src-tauri/src/reminders.rs`, `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/Receivers.kt` (`:67`), `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/ReminderSounds.kt`
  - **Problem:**
    - Silent/Vibrate selection never updates native `ReminderSounds`, snooze duration is hardcoded to 10 min in `Receivers.kt:67`, and `notifyMissed` toggle is ignored in Kotlin.
    - Android alarm collection only reads note `calendar.range`, never `collect_caldav_event_alarms`, so CalDAV `VALARM` reminders never fire on Android despite the visible toggle.
  - **Done when:**
    - Silent/Vibrate, snooze minutes (1–120, reflected on notification action label), and `notifyMissed` sync to the Android plugin, and cached CalDAV `VALARM` entries are included in the Android alarm schedule when enabled.
  - **Tests:**
    - Failing-first Vitest (settings invoke plugin), Rust test (`reminders` builds Android schedule including CalDAV `"Wizyta u dentysty ąę"` `-PT30M`), and JVM test (30 min snooze -> `now + 30 min`).
    - Commands: `npm --prefix web run check`, `(cd src-tauri && cargo test --locked reminders)`.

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

- **[TEST] Mobile overflow sweep for every view, the missing destinations, and no fixed sleeps before measuring layout** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `tests/web/wasm-app.e2e.mjs`
  - **Problem:**
    - `CORE_DESTINATIONS` (`wasm-app.e2e.mjs:67-80`) omits Bases, Agents, Code, Gym, Extensions and Backups.
    - The navigation test (`:396-409`) checks only `[object Object]` text, and horizontal overflow is asserted only after boot (`:373-383`) and in one other test (`:611-621`). An overflowing view at 412 px therefore passes.
    - Layout measurements follow fixed sleeps (`waitForTimeout(200/250/400)` at `:1062`, `:1107`, `:1161`), and `retries: 1` on CI (`wasm-app.config.mjs:16`) hides the resulting flakes.
  - **Done when:**
    - On the mobile project, every view (all destinations, including the missing ones) is checked after navigating with `documentElement.scrollWidth <= innerWidth + 1`, plus the same check for each `[data-testid$="-view"]` and its direct children.
    - Geometry checks use `expect.poll` or `toPass` instead of sleeps.
  - **Tests:** `scripts/web-test.sh -- --project=mobile --grep "overflow"`. Check that it fails by adding `min-width: 600px` to one view's root locally.

- **[TEST] Import/export round-trip E2E with Polish names (WASM + desktop)** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `tests/web/wasm-app.e2e.mjs`, `tests/desktop/import-export.test.mjs` (new), fixtures under `tests/data/`
  - **Problem:** `io.importFiles` and `io.exportPage` (`protocol.generated.ts:4738,4741`) are not called by any E2E (`grep importFiles tests/` gives nothing). The WASM "Import/Export clean load (B2)" test only opens the dialog. Nothing checks that an Obsidian/Logseq folder with `Notatki/Żółw — łąka.md`, `[[wiki-links]]`, embedded `![[zdjęcie ż.png]]`, CRLF files and front-matter survives import and comes back byte-identical on export.
  - **Done when:**
    - A fixture vault (Polish file and folder names, CRLF, attachments, nested folders) is imported through the UI in WASM (file chooser) and on desktop.
    - Pages, links, backlinks and attachments resolve.
    - Exporting a page as Markdown/HTML returns the source bytes or escaped HTML (no raw `<script>` from the note).
    - Malformed input (empty file, invalid UTF-8) gives an error toast, not a crash.
  - **Tests:** `scripts/web-test.sh -- --grep import`; `scripts/desktop-test.sh -- --test-name-pattern import`.
