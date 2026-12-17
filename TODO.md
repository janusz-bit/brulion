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

- **[P1-CI] Flaky Desktop E2E test `remote-threads.test.mjs:419` (`the followed thread's details published: not within 20000 ms`)** *(recurring CI flake across PR #810 macOS and PR #827 Linux, 2026-12-17)*
  - **Scope:** `tests/desktop/remote-threads.test.mjs` (`startFakeHost` `devices/inbox` & `follow()` `:240-284`, `:404-424`), plus verify real host `devices/inbox` watch-change wakeup in `rust/crates/brulion-acp-serve/` and `src-tauri/src/remote_threads.rs` (`poll_host_inbox`)
  - **Problem:**
    - After `POST devices/publish` completes (`:406`), the test calls `host.follow([own.path])` (`:418`), which mutates `state.watch` and calls `flushInbox()`. If the app has not yet opened its `GET devices/inbox?wait=25` long-poll (or is between polls), `flushInbox()` wakes nobody; when the next `GET devices/inbox` arrives (`:244`), `state.queue.length === 0`, so the fake host parks the poll on a 25-second `setTimeout` (`:249-255`) instead of returning the unseen `state.watch` update immediately, causing `until(..., 20_000)` at `:422` to time out before the poll returns.
  - **Done when:**
    - Track unacknowledged `watch` changes in `startFakeHost` (and verify/fix the real `devices/inbox` long-poll handler if it has the same lost-wakeup window between `publish` and `inbox`) so `GET devices/inbox` returns immediately when `watch` changed since the device last received it, eliminating the 20s vs 25s race.
  - **Tests:**
    - Failing-first test/repro where `follow()` fires before `GET devices/inbox` connects (confirming the 25s stall vs immediate wakeup), plus repeated runs of `node --test tests/desktop/remote-threads.test.mjs` (or unit tests on `brulion-acp-serve` if changed).
    - Commands: `node --test tests/desktop/remote-threads.test.mjs` (via `scripts/desktop-test.sh` or targeted runner), `(cd rust && cargo test -p brulion-acp-serve)` if Rust touched.

- **[P1-BUG] A question whose AI answer failed with no content disappears after the next successful answer** *(verified from PR #822, 2026-12-17)*
  - **Scope:** `web/src/store/appStore.ts` (`sendAgentMessage` empty-failure branch `:6159-6183` and ACP sibling if applicable), `web/src/store/aiStreamPartialOnError.test.ts`
  - **Problem:**
    - When an AI turn fails without producing partial content (e.g., auth error, rate limit, or timeout before first token), `appStore.ts:6159-6183` appends the error message only in memory and never calls `agents.recordTurn`. The next successful turn (`appStore.ts:6071`, `:6136`) replaces the whole thread with the persisted backend copy (`rust/crates/brulion-app-shell/src/shell.rs:7029`), wiping the user's failed question and error reply (and a reload via `agents.list` drops the failed turn or entire new thread).
  - **Done when:**
    - A failed AI turn with no partial content is persisted via `agents.recordTurn` (while keeping the thread marked `failed` in memory and preserving existing error text/toast) so subsequent successful turns and `agents.list` reloads retain the user's question and error reply in order, and a failed first turn on a new thread preserves that thread.
  - **Tests:**
    - Failing-first Vitest store tests in `web/src/store/aiStreamPartialOnError.test.ts`: fail-with-no-content followed by a successful turn in the same thread retains both turns in order (with Polish diacritics `Pierwsze pytanie żółć` / `Drugie pytanie`), and a failed first turn in a new thread survives `agents.list` reload.
    - Command: `npm --prefix web run check`.

- **[P1-BUG] Browser AI `create` proposals, `WebViewerView` "Save to Vault", and `BasesView` row/card creation overwrite or mutate existing case-twin notes** *(verified from PR #821, 2026-12-17)*
  - **Scope:** `web/src/store/appStore.ts` (`applyAiProposedChange` `:6335-6341`), `web/src/views/WebViewerView.tsx` (`handleSaveToVault` `:76-82`), `web/src/views/BasesView.tsx` (`handleCreateNewRow` `:1456-1461`, `handleCreateCard` `:3340-3350`, `handleCreateRow` `:3359-3365`)
  - **Problem:**
    - In `web/src/store/appStore.ts:6335-6341`, the non-Tauri/browser `isCreate` branch calls `page.create` and immediately writes `change.after` with `baseContent: created.content` without checking `created.existing`, silently overwriting an existing case-twin note (unlike desktop `src-tauri/src/ai.rs:3026`, which refuses when `existing == Some(true)`).
    - In `web/src/views/WebViewerView.tsx:76-81`, "Save to Vault" calls `page.create` for `Clip — ${host}` and immediately overwrites `created.id` via `page.write` instead of using `createNewPage`, clobbering any prior clipping note from the same host or case-twin.
    - In `web/src/views/BasesView.tsx:1456-1461`, `:3340-3350`, and `:3359-3365`, adding a new table row or Kanban card calls `page.create` directly without `createNewPage` and immediately calls `setPageProperty(created.id, ...)`, mutating frontmatter tags/group fields on an existing case-twin note.
  - **Done when:**
    - Browser `applyAiProposedChange` (`isCreate`) refuses and marks a conflict without calling `page.write` when `created.existing === true` (matching desktop `ai.rs:3026`).
    - `WebViewerView` and `BasesView` row/card creation use `createNewPage(client, ...)` so existing case-twin notes stay byte-identical and new clippings/rows/cards get numbered titles (`2..=100`).
  - **Tests:**
    - Failing-first Vitest tests using `createCaseTwinTransport()` with Polish case-twins (`Żółć` vs `żółć`, `Clip — Źródło.pl` vs `Clip — źródło.pl`) covering browser `applyAiProposedChange` (`action: 'create'`), `WebViewerView` save, and `BasesView` row + Kanban card creation.
    - Command: `npm --prefix web run check`.

- **[P1-BUG] Browser edition sends stored GitHub token and CalDAV password to a newly entered server origin** *(verified from PR #795, 2026-12-17)*
  - **Scope:** `web/src/rpc/browserParity.ts` (`saveBrowserGithubConfig`, `browserTestGithubConnection` `:455`, `saveBrowserCaldavConfig` `:537-581`, `browserTestCaldavConnection` `:583-605`), `web/src/rpc/browserParity.overwrite.test.ts`
  - **Problem:**
    - `saveBrowserGithubConfig` and `saveBrowserCaldavConfig` (including `extraAccounts`) keep the stored secret when `apiBaseUrl`/`hostKind` or `serverUrl` changes origin without a new secret; `browserTestGithubConnection` and `browserTestCaldavConnection` send the stored token/password to an unsaved different origin.
  - **Done when:**
    - Stored GitHub tokens and CalDAV passwords (primary and extra accounts) are bound to their origin (and `hostKind` for Git), cleared on origin/host change without a replacement secret, and never sent to an unsaved different origin during connection tests; changing unrelated fields keeps the secret.
  - **Tests:**
    - Failing-first Vitest tests in `web/src/rpc/browserParity.overwrite.test.ts` mirroring the AI-key origin-scoping tests for GitHub/GitLab/Forgejo and CalDAV (primary + extra accounts, including Polish labels).
    - Command: `npm --prefix web run check`.

- **[P1-BUG] Secret Drop files left by a crash are never removed on Windows and macOS** *(verified from PR #815, 2026-12-17)*
  - **Scope:** `src-tauri/src/acp_agents.rs` (`OsSecretFs::lock_pid_is_stale` `:718-737`, `try_lock`, start-up sweep), `rust/crates/brulion-secretdrop/src/lib.rs` (`:330`)
  - **Problem:**
    - `OsSecretFs::lock_pid_is_stale` returns `false` on all platforms other than Linux and Android (`acp_agents.rs:732-736`), so after a crash/kill/power cut on Windows or macOS, `try_lock` fails on the dead run's lock file and startup `sweep` skips its folder, leaving `0600` plaintext secret files on disk indefinitely.
  - **Done when:**
    - On every desktop OS (Linux, Windows, macOS), startup sweep detects stale/unheld locks (e.g., via OS file lock `std::fs::File::try_lock` or equivalent non-PID-reuse-prone mechanism), removes abandoned `run-*` folders and lock files, and preserves active lock folders held by live processes.
  - **Tests:**
    - Failing-first Rust tests in `src-tauri/src/acp_agents.rs` (and `brulion-secretdrop` if changed): a leftover `run-*` folder with a Polish secret (`Zażółć gęślą jaźń`) and unheld/dead lock is swept on `AcpAgentsRuntime` init, while a lock held by a live child/file handle is kept.
    - Commands: `(cd src-tauri && cargo test --locked secret_drop)`, `(cd rust && cargo test -p brulion-secretdrop)`.

- **[P1-BUG] Android widget inbox loses failed entries on dismiss/error, drains across wrong notebooks, and checks off wrong task when snapshot line shifted** *(verified from PR #816, 2026-12-17)*
  - **Scope:** `web/src/shell/AndroidPlatformBridge.tsx` (`drainWidgetInbox` `:417-459`, `:843`), `web/src/views/SettingsAndroidSection.tsx` (`:470`), `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/BrulionAndroidPlugin.kt` (`takeWidgetInbox` `:638-658`), `WidgetInbox.kt`, `DoneQueue.kt`, `rust/crates/brulion-app-shell/src/widgets_bridge.rs` (`apply_widget_inbox`)
  - **Problem:**
    - `takeWidgetInbox` calls `WidgetInbox.take` / `DoneQueue.take`, deleting entries from native preferences before `widgets.applyInbox` runs; failed entries (e.g. deferred CP1250 quick add) only live in memory `failedRetryRef` and are permanently lost when closing the summary sheet or on RPC error.
    - Both `AndroidPlatformBridge.tsx:421` and `SettingsAndroidSection.tsx:470` call `takeAndroidWidgetInbox()` without passing the active notebook id, so entries queued for notebook A get drained into notebook B.
    - `BrulionAndroidPlugin.kt:647` formats `doneKeys` as `${item.path}:${item.line}`, dropping `DoneRequest.title`, so if sync inserts a line above the task before drain, `widgets_bridge.rs` checks off the neighboring task instead.
  - **Done when:**
    - Entries remain durably in native `WidgetInbox`/`DoneQueue` until explicitly acknowledged as applied (or explicitly discarded by the user), surviving sheet close / app restart / RPC errors.
    - Both JS callers pass the active notebook id so entries for other notebooks stay queued.
    - `DoneRequest.title` travels with each done key and `widgets_bridge.rs` verifies/relocates the matching task line before marking it done (failing safely without mutating neighbors if not found).
  - **Tests:**
    - Failing-first Vitest (`AndroidParityM8.test.tsx`: failed `applyInbox` / RPC rejection retains queued entries across remount; vault id is passed), Rust (`widgets_bridge.rs`: Polish task shifted by an inserted line checks off only the matching task), and Kotlin JVM tests (selective ack keeps failed ids).
    - Commands: `npm --prefix web run check`, `(cd rust && cargo test -p brulion-app-shell widgets)`.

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

- **[P2-BUG] Android foreground `AgentService` misses remote paired-device running threads and lacks working "Stop" button** *(council-audit-2 Fable 5.2, 2026-12-17)*
  - **Scope:** `web/src/shell/AndroidPlatformBridge.tsx` (`:264-273`), `web/src/views/AgentsView.tsx`, `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/BrulionAndroidPlugin.kt`, `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/AgentService.kt`
  - **Problem:**
    - `AndroidPlatformBridge` only counts `agentThreads`, ignoring remote paired-device threads in `AgentsView` so Android can freeze the WebView mid-turn when the screen turns off.
    - `BrulionAndroidPlugin.setAgentService` always passes `stop = ""` (omitting the Stop action promised in `docs/ANDROID.md`), and `stopRequested` does not cancel the active turn.
  - **Done when:**
    - Active remote running threads keep `AgentService` alive; the notification displays the localized Stop button which cancels the active turn cleanly.
  - **Tests:**
    - Failing-first Vitest with remote `running` thread + JVM test verifying Stop action label on notification.
    - Command: `npm --prefix web run check`.

- **[P2-BUG] `MobileKeyboardBar` reminder, bullet, and image buttons insert invalid reminder syntax, double bullets (`- -`), or drop image insertion** *(council-audit-2 Fable 5.2, 2026-12-17)*
  - **Scope:** `web/src/shell/MobileKeyboardBar.tsx` (`:571`)
  - **Problem:**
    - Reminder button inserts `⏰ 09:00` without a date (parser requires a date, so it never rings); bullet button prepends `- `/`1. ` inside block content producing `- - text` in Markdown; image button dispatches an unhandled event and navigates to Attachments without inserting anything.
  - **Done when:**
    - Reminder inserts full `YYYY-MM-DD HH:MM` (nearest future time); bullet toggles block list style cleanly without double prefixes; image button inserts the chosen/created image into the active block.
  - **Tests:**
    - Failing-first Vitest tests in `web/src/shell/` covering all three toolbar actions with Polish text.
    - Command: `npm --prefix web run check`.

- **[P2-BUG] Android system Back exits the whole view instead of closing open panels in Bases, Search, Tasks, Agents, and PDF viewer** *(council-audit-2 Fable 5.2, 2026-12-17)*
  - **Scope:** `web/src/views/BasesView.tsx` (`:2009`), `web/src/views/SearchView.tsx` (`:898`), `web/src/views/TasksView.tsx`, `web/src/views/AgentsView.tsx`, `web/src/views/m10a/pdf/PdfViewer.tsx`
  - **Problem:**
    - Open popovers/panels (Bases columns, Search filters, Tasks date popover, Agents Projects/Code mode, PDF menu) do not register `useAndroidBackHandler`, so pressing Android Back leaves the entire view back to Journal.
  - **Done when:**
    - First system Back closes the active panel/popover; second Back navigates away.
  - **Tests:**
    - Failing-first Vitest / Playwright mobile tests triggering `__BRULION_HANDLE_ANDROID_BACK__()` on each open panel.
    - Commands: `npm --prefix web run check`, `scripts/web-test.sh -- --project=mobile`.

- **[P2-BUG] Default Android resources (`values/strings.xml`, `widget_strings.xml`) are Polish instead of English and ignore in-app language** *(council-audit-2 Fable 5.2, 2026-12-17)*
  - **Scope:** `src-tauri/plugins/brulion-android/android/src/main/res/`, `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/`
  - **Problem:**
    - Default `res/values/` contains Polish strings (violating `docs/DECISIONS.md` "English first"), so non-PL/EN/DE phones show Polish alarm/notification labels, and notifications ignore the in-app language choice.
  - **Done when:**
    - `res/values/` is English, Polish lives in `res/values-pl/`, German in `res/values-de/`, key sets match across all three, and notifications/alarms respect the in-app language.
  - **Tests:**
    - Failing-first script/unit test verifying identical key sets across `values`, `values-pl`, `values-de` and zero Polish strings in default `values/`.
    - Command: `python3` / `node --test` resource parity check + CI `script-tests.yml`.

- **[P2-BUG] `appStore` state bugs: CalDAV mutations reload wrong month, `loadAttachments` ignores sequence counter, Back/Forward drops PDF/WebViewer target, and `openGymShortcut` hijacks `ExtensionsView`** *(council-audit-3 Gemini 4 Neon, 2026-12-17)*
  - **Scope:** `web/src/store/appStore.ts` (`currentTargetFromState` `:1313-1333`, `navigate` `:3516-3525`, CalDAV `:4705-4782`, `openGymShortcut` `:5205-5208`, `loadAttachments` `:7437-7458`)
  - **Problem:**
    - `syncCaldavNow`, `createCaldavEvent`, `updateCaldavEvent`, `deleteCaldavEvent`, `rsvpCaldavEvent` reload `monthRangeForIsoDate(selectedCalendarDate)` instead of visible `calendarRange`, making events in another visible month disappear.
    - `loadAttachments` increments `attachmentsLoadSeq` without capturing/checking it after `await`, letting stale filter responses overwrite newer ones.
    - `currentTargetFromState` and `sameSpot` omit `filePath` and `url`, breaking Back/Forward for PDF and WebViewer tabs.
    - `openGymShortcut` sets stale `preferredExtensionId: 'gym'` which `GymView` never clears, hijacking the next visit to `ExtensionsView`.
  - **Done when:**
    - All five CalDAV actions reload `get().calendarRange`; `loadAttachments` drops stale sequence/vault responses; Back/Forward preserves and compares PDF `filePath` and WebViewer `url`; `openGymShortcut` navigates to `'gym'` without setting `preferredExtensionId`.
  - **Tests:**
    - Failing-first Vitest tests in `CalendarView.test.tsx`, `AttachmentsView.test.tsx`, `appStore` navigation history test, and `ExtensionsVmUi.test.tsx` with Polish paths/titles (`Załączniki/umowa-źródłowa.pdf#page=3`, `Spotkanie żółw`).
    - Command: `npm --prefix web run check`.

- **[P2-BUG] `VaultRulesCard` allows saving empty-target rules, German `captureDestJournal` is untranslated, and `IntroView` leaves background nav accessible & accent swatches unlabeled** *(council-audit-5 Gemini 4 Hydrogen + live-QA Android, 2026-12-17)*
  - **Scope:** `web/src/views/SettingsAutomationM9b.tsx` (`:330-341`, `:507-513`), `web/src/i18n/de.ts` (`:3198`), `web/src/views/IntroView.tsx`
  - **Problem:**
    - `VaultRulesCard`'s `targetEmpty` (`:511-512`) checks `actionTarget` AND `actionPayload` (which defaults non-empty), allowing empty-target `append_to_page`/`add_tag`/`run_extension_command` saves.
    - `de.ts:3198` has `'→ Journal · {date}'` instead of `'→ Tagebuch · {date}'`.
    - Live Android accessibility snapshot showed `IntroView` wizard leaving underlying shell nav buttons exposed in the accessibility tree and rendering 7 unlabeled accent color toggle buttons.
  - **Done when:**
    - `targetEmpty` validates `draft.actionTarget.trim().length === 0`; `de.captureDestJournal` uses `Tagebuch`; `IntroView` labels every accent swatch (`aria-label`) and hides background shell content (`aria-hidden`/`inert`) while the wizard is open.
  - **Tests:**
    - Failing-first Vitest tests in `AutomationUi.test.tsx`, `i18n.test.ts`, and `IntroView` accessibility check.
    - Command: `npm --prefix web run check`.

- **[P2-BUG] Browser WebDAV sync overwrites or hard-deletes notes edited while the sync runs (no local recheck)** *(audit W3-CRYPTO-SYNC-PUBLISH, 2026-12-16)*
  - **Scope:** `web/src/rpc/browserWebdavSync.ts` (download `:2108`, merge `~:1927`, delete-local `:2189`, delete-remote 412 fallback `:2217`)
  - **Problem:**
    - Local files are read once (`vault.listFiles()`, `:1848`). After many network awaits, the code calls `vault.writeFile` or deletes with no re-check.
    - The bridge writes and deletes directly on `MemFs` (`src-wasm/src/bridge.rs:343-385`), with no trash and no history.
    - The Rust engine calls `check_local_unchanged` before each of these steps (`syncrun.rs:1537`).
    - Trigger: `Projekty/Spotkanie ąćęłńóśźż.md` is planned for download, and the user keeps typing during the GET. The autosave is overwritten by the server version. For delete-local, the fresh edit is hard-deleted.
  - **Done when:** before each write or delete, the file is re-read with `bridge.readVaultFile` and compared with the listed hash. If it differs, the path is skipped without updating its state, so the next run uploads or merges it.
  - **Tests:**
    - First a failing Vitest case in `browserWebdavSync.test.ts`: the fake `fetch` for the GET writes new bytes into the mock vault before answering.
    - Assert that the edit survives and the next run uploads it. Repeat for merge and delete-local.
    - Command: `npm --prefix web run check`.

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

- **[P2-BUG] Protected publish draws a new random salt every run, so incremental publish re-uploads and re-deletes the whole site** *(audit W3-CRYPTO-SYNC-PUBLISH, 2026-12-16)*
  - **Scope:** `src-tauri/src/io_publish.rs` (`salt: Vec::new()` at `:1557`, `:1629`, `:2300`), `rust/crates/brulion-publish/src/target.rs` (`ensure_protect_salt`, `:420`), `site.rs:233-239`
  - **Problem:**
    - With an empty salt, `protect_site` draws a random one (`protect.rs:418-429`).
    - The crate already has a persistent `PublishTarget::protect_salt` and `ensure_protect_salt`, but `src-tauri` never calls them.
    - File names are `HMAC(K(password, salt), path)`, so every `p/*.html` and `f/*` changes on every publish. WebDAV, GitHub and folder targets upload and delete everything; on GitHub that is a full-site commit each time.
    - The reader's remembered key (`brulion-key:<salt>`) stops matching, so readers must type the password again.
  - **Done when:**
    - A protected saved target gets its salt once through `ensure_protect_salt` and persists it in its settings.
    - A second publish with no changes reports 0 uploaded and 0 deleted.
    - A password change gives new names.
  - **Tests:**
    - First a failing test: build a protected site twice with the same target and password `zażółć`. Assert identical paths and sha256.
    - Assert that a different password gives different paths.
    - Command: `(cd src-tauri && cargo test --locked io_publish)`.

- **[P2-BUG] After a partly failed publish or unpublish, Tauri discards the updated manifest, so already-uploaded files stay online for good** *(audit W3-CRYPTO-SYNC-PUBLISH, 2026-12-16)*
  - **Scope:** `src-tauri/src/io_publish.rs` (`if res.ok { save_target_manifest(...) }` at `:2959` for publish and `:3057` for unpublish)
  - **Problem:**
    - Backends fill `report.manifest` with what was really written, even on failure, and set `manifest_changed` (`backend_folder.rs:276-283`, `backend_webdav.rs:144,753`).
    - The CLI (`brulion-cli/src/commands/publish.rs:949`) and `brulion-app-io/src/publishcontroller.rs:1750` save whenever `manifest_changed` is set. Tauri saves only when `ok`.
    - Trigger:
      1. WebDAV returns 507 partway through, after `Szkic ąę.html` was uploaded.
      2. Mark that page private and publish again, or use Unpublish.
      3. The file is in neither the manifest nor the new build, so `plan_publish` never deletes it. A private page stays published.
  - **Done when:**
    - The manifest is saved whenever `manifest_changed` is set, regardless of `ok`. This applies to publish, unpublish and the git paths.
    - After the trigger, the next publish deletes `Szkic ąę.html`.
  - **Tests:**
    - First a failing test with a folder target where one path is blocked by a symlink, so the report has `ok=false`.
    - Assert that the saved manifest lists the files that were written, then that a republish after marking the page private deletes it.
    - Command: `(cd src-tauri && cargo test --locked io_publish)`.

- **[P2-BUG] "Encrypt selection" leaves the selected plaintext in the page's local version history** *(audit W3-CRYPTO-SYNC-PUBLISH, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-app-shell/src/shell.rs` (`encryption_encrypt_inline`, `:8500-8557`; the write at `:8789-8790`), `brulion-vault/src/vault.rs:1490-1499`
  - **Problem:**
    - The inline write goes through `set_history_reason("edit")` + `write_text`. `write_text` calls `snapshot_cached` with the old content first (`vault.rs:1499`), and nothing purges it.
    - Whole-page encryption does purge the history (`shell.rs:8357`, `docs/SYNC-ENCRYPTION.md`). The guide (`docs/guide/en/Privacy and encryption.md:39`) names only backups, other devices and the server as keeping old text, not this device's history.
    - Trigger:
      1. `Finanse.md` holds `Hasło do banku: Zażółć-1234`, and the last snapshot is more than 300 s old (`history.rs:768-775`).
      2. Encrypt that selection.
      3. `history.read` of the new snapshot returns the password in plain text.
  - **Done when:**
    - After `encryptInline` over a range, no snapshot of that page contains the encrypted fragment: the snapshots are purged or rewritten.
    - Other pages' histories are untouched.
    - Encrypting without a range (the text is appended from the dialog) is unaffected.
  - **Tests:**
    - First a failing test next to `tests/encrypt_inline.rs`, with the `DeviceStateConfig` harness and `FixedClock` moved forward more than 5 minutes.
    - Assert that neither `history.read` nor any file under `history/` contains `Zażółć-1234`.
    - Assert that `ąćęłńóśźż` is still in the page.
    - Command: `(cd rust && cargo test -p brulion-app-shell --test encrypt_inline)`.

- **[P2-BUG] Logging a gym set rewrites a CRLF daily note as LF** *(audit W3-SHELL-EDITOR-ACP-TAURI, 2026-12-16; Android widget half fixed in #816)*
  - **Scope:** `rust/crates/brulion-app-shell/src/gym.rs` (`log_gym_set`, `:174-220`)
  - **Problem:**
    - `gym.rs:175` splits the whole daily note with `existing.lines()`, which strips `\r\n`. When the day already has a `#trening`/`#workout` block, `gym.rs:216` joins it back with `lines.join("\n")`, converting the whole CRLF journal (from Windows, Obsidian, or Syncthing) to LF.
    - This violates the `CLAUDE.md` invariant ("Content edits… preserving line endings and untouched bytes byte-for-byte") and causes full-file sync churn across devices.
  - **Done when:** `log_gym_set` modifies only the affected line or inserts the new line using the note's own line ending (`detect_eol`, `split_lines` from `brulion-notebook`, as `append_block` does). Every untouched byte, including `\r\n` endings and trailing-newline presence, stays byte-identical.
  - **Tests:**
    - Failing regression test first in `gym.rs`: a journal `"- Trening #trening\r\n  - [ ] [[Przysiad]] 60 kg 5×5\r\n- Zażółć gęślą jaźń\r\n"`, then two `log_gym_set` calls for `Przysiad`. Assert every line ends in `\r\n` and `Zażółć gęślą jaźń` is byte-identical.
    - Command: `(cd rust && cargo test -p brulion-app-shell gym)`.

- **[P2-BUG] Automation and Chat Hook output into the journal: a failed read wipes the note, the write is blind and mixes in LF** *(audit W3-SHELL-EDITOR-ACP-TAURI, 2026-12-16)*
  - **Scope:** `src-tauri/src/automation.rs` (`write_automation_output_to_vault`, `:1343-1413`), callers in `automation.rs` and `src-tauri/src/services.rs:1501`
  - **Problem:**
    - `automation.rs:1394` uses `vault.read_text(&target_path).unwrap_or_default()`. If reading an existing note fails (I/O error, Windows lock, >1 GiB `MAX_READ_BYTES`), `existing` silently becomes `""` and `:1405` overwrites today's whole journal with only the new section (unlike `add_tag_to_note` at `:2821`).
    - `:1405` is a blind `write_text` from a separate `Vault` instance with no compare-and-swap, losing concurrent user edits (`write_text_if_unchanged` is already used at `:2867`).
    - `:1402` uses `format!("{}\n\n{section}\n", existing.trim_end())`, mixing LF into CRLF journals and stripping trailing whitespace.
  - **Done when:** A failed read of an existing file returns `Err` and writes nothing; appending uses `brulion_notebook::append_block` (preserving EOL and BOM); writing uses `write_text_if_unchanged` and retries or returns `Err` on `Changed`; creating a new note works as before.
  - **Tests:**
    - Failing Rust tests first in `src-tauri/src/automation.rs`:
      - CRLF journal `"- Zażółć gęślą jaźń\r\n"` + output produces only `\r\n` endings.
      - Existing unreadable journal (Unix `chmod 000`) returns `Err` and leaves file bytes unchanged.
      - Concurrent modification between read and write is not blindly overwritten.
    - Command: `(cd src-tauri && cargo test --locked automation)`.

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

- **[P2-BUG] CalDAV event alarms of an event that starts inside the repeated hour use the first offset** *(verified from PR #757, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-caldav/src/events.rs` (`Occurrence::start`/`end` are `NaiveDateTime`, `:396-399`), `rust/crates/brulion-caldav/src/eventalarms.rs` (`in_zone`, `:50-55`)
  - **Problem:**
    - `Occurrence` stores only naive local wall-clock `start`/`end` (`NaiveDateTime`), and `eventalarms.rs:50` converts them via `in_zone` (`to_zoned_datetime`), which picks the earlier offset on autumn DST fall-back ambiguity.
    - An event whose UTC or TZID `DTSTART` falls inside the second (standard-time) occurrence of the repeated hour loses its offset before the alarm trigger is subtracted: e.g. `DTSTART:20261025T014500Z` (`02:45 CET` in `Europe/Warsaw`) with `TRIGGER:-PT30M` rings at `2026-10-25T00:15:00Z` instead of `2026-10-25T01:15:00Z` (one hour early).
  - **Done when:**
    - The occurrence retains its exact instant/offset when `DTSTART` is UTC or carries a TZID whose instant falls in the second repeated hour, so `-PT30M` before `20261025T014500Z` rings at `2026-10-25T01:15:00Z`.
    - Events in the first repeated hour, all existing `tests/alarms.rs` cases, and calendar wall-clock display remain unchanged.
  - **Tests:**
    - Failing regression test first in `rust/crates/brulion-caldav/tests/alarms.rs` with Polish summaries (`ąćęłńóśźż`) covering UTC `DTSTART:20261025T014500Z` (`-PT30M` -> `01:15Z`) and `DTSTART:20261025T004500Z` (`-PT30M` -> `00:15Z`).
    - Commands: `(cd rust && cargo test -p brulion-caldav -p brulion-app-calendars)` and `(cd src-tauri && cargo test --locked integrations)`.

- **[P2-BUG] `brulion-cli` cannot publish to remote targets or import from cloud APIs (`Context::new()` has no default HTTP driver)** *(verified from PR #762, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-cli/src/main.rs` (`:29`), `rust/crates/brulion-cli/src/context.rs`, `scripts/webdav-publish-test.sh`
  - **Problem:**
    - `rust/crates/brulion-cli/src/main.rs:29` builds `Context::new()` without `.with_http(...)`, so `publish run` to WebDAV/Nextcloud/GitHub (`src/commands/publish.rs:895`) and `import --from todoist|airtable` (`src/commands/import.rs:304`) always fail with `network` in the shipped binary, even though `docs/CLI.md:487-506` documents remote publishing as working (and `brulion-cli` already has pure-Rust `ureq` + `rustls` from PR #772).
  - **Done when:**
    - `brulion-cli` wires a `brulion_host::Http` implementation backed by `ureq` + `rustls` into `Context` by default (respecting `deny.toml`, `#![forbid(unsafe_code)]`, and same-server/redirect safety).
    - `scripts/webdav-publish-test.sh` runs `publish run` through the shipped `brulion-cli-rs` binary directly instead of the `publish_live` test shim.
  - **Tests:**
    - Failing test first executing `brulion-cli-rs publish run` against loopback WebDAV without `publish_live` shim; `scripts/webdav-publish-test.sh` passes end-to-end; `(cd rust && cargo test -p brulion-cli)`.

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
