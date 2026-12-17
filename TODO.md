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

- **[P0-BUG] `page.extract` overwrites existing notes, swaps folder/content args, and corrupts `.mdenc` encrypted notes (+ `page.createUnique` writes folder name as note body)** *(council-audit-4 Sonnet 5.5, 2026-12-17)*
  - **Scope:** `rust/crates/brulion-app-shell/src/obsidian_features.rs` (`extract_selection_in_vault` `:1292-1342`, `create_unique_note` `:1424`), `rust/crates/brulion-notebook/src/pages.rs` (`:270-305`), `web/src/views/PageView.tsx` (hide extract action for `.mdenc`)
  - **Problem:**
    - When `Zakupy.md` exists and the user extracts a selection titled `zakupy`, `planned_page` (`pages.rs:270-305`) returns the existing page; `obsidian_features.rs:1317` overwrites the entire `Zakupy.md` with the selection. On exact-case collision, `Zakupy 2.md` is created while the source note gets `[[Zakupy]]` pointing at the old page.
    - `obsidian_features.rs:1310` and `:1424` pass `folder` in the `content` parameter slot of `create_page(vault, title, folder, mode, content, source)`, ignoring `folderId` and writing the folder name as the new note's body.
    - Unlike `merge_pages_in_vault` (`:1163-1170`), `extract_selection_in_vault` does not reject `.mdenc` encrypted notes: it reads ciphertext, fails to match selection, appends `[[title]]` onto ciphertext (permanently corrupting decryption), and writes decrypted plaintext to an unencrypted `.md` file.
  - **Done when:**
    - `page.extract` rejects `.mdenc` with `invalid_params` before any read/write, and `PageView` hides extract on encrypted pages.
    - Existing pages (including case-insensitive collisions) are never overwritten; the inserted `[[wiki-link]]` points to the actual created page title.
    - Both `page.extract` and `page.createUnique` pass `folder` in the `folder` argument slot so notes land in the requested folder with expected content.
  - **Tests:**
    - Failing-first Rust tests in `rust/crates/brulion-app-shell/tests/obsidian_parity.rs` covering case-insensitive collision (`Zakupy.md` vs `zakupy`), exact collision, Polish `folderId` (`Zapiski/Żółte`), `page.createUnique`, and `.mdenc` rejection with password `zażółć`.
    - Vitest check that extract action is hidden on encrypted notes.
    - Commands: `(cd rust && cargo test -p brulion-app-shell --test obsidian_parity)`, `npm --prefix web run check`.

- **[P1-BUG] SettingsView AI & Sync discoverability, search-triggered config wipe, mobile segmented-control crush, and Android dead-end local/MCP cards** *(live-QA Linux+Android + council-audit-1 Opus 5.5 + council-audit-3 Gemini 4 Neon + council-audit-5 Gemini 4 Hydrogen, 2026-12-17)*
  - **Scope:** `web/src/views/SettingsView.tsx`, `web/src/views/SettingsAiLocalSection.tsx`, `web/src/views/SettingsMcpSupervisorCard.tsx`, `web/src/styles/views/SettingsView.css`, `web/src/rpc/nativeBridge.ts` (`getAiConfig`), `web/src/shell/CommandPalette.tsx`
  - **Problem:**
    - **Config wipe on Search (`SettingsView.tsx:775-806`, `:867-913`, `:1848-1860`, `:3396-3399`):** typing `"openai"`/`"claude"`/`"nextcloud"` in Settings search switches `effectiveSection` while `section` remains `'appearance'`. Config loaders depend on `section`, so forms render unhydrated defaults (`provider: 'none'`, empty model/URL); clicking Save overwrites saved AI/Sync config. Furthermore `getAiConfig` (`nativeBridge.ts:2291-2296`) swallows errors returning `DEFAULT_AI_CONFIG` and `openSettingsSection('ai')` (`SettingsView.tsx:808-816`) does not clear `searchQuery`.
    - **Discoverability & IA (`SettingsView.tsx:2676-2735`, `:2433-2447`, `CommandPalette.tsx:1091-1097`):** `"About"` (`O aplikacji`) sits at the bottom of group 2 *above* `"Integrations & Tools"`, pushing `"AI Assistant"` below the fold (`y=807` on `1200x800` desktop and off-screen on phone). `openSettingsSection` does not scroll the active nav item into view. Unsaved `aiProvider` draft leaks into the sidebar status pill (`:2433`). `CommandPalette` has no "AI Settings" command, and `searchableSettings` (`:2970-2976`, `:3259-3272`) omits Local AI/GGUF, ACP Share/Tailscale, MCP Server, Vault Rules, URI Automation, and Chat Hooks.
    - **Duplicated Automation cards (`SettingsView.tsx:5176`):** `automation-section-stack` (Schedules, Webhooks, Automation M9b) lacks `effectiveSection === 'automation'` guard, rendering 5 extra cards inside `'ai'`.
    - **Mobile provider selector crushed (`SettingsView.css:2223-2225`):** `@media (max-width: 560px)` applies `display: grid; grid-template-columns: repeat(2, minmax(0, 1fr))` to `.ai-provider-seg` (which has 1 child `.b-segmented`) instead of `.ai-provider-seg .b-segmented`, crushing the pill box to 50% width while Anthropic/OpenAI spill out on Android & 412px phone.
    - **Android dead-end local LLM & MCP cards + unhandled rejections (`SettingsAiLocalSection.tsx:121-160`, `SettingsMcpSupervisorCard.tsx:40-141`):** Android ships neither `llama-server` nor `brulion-cli`, yet allows multi-GB GGUF downloads/binary picking and toggles MCP server; RPC errors leave unhandled rejections and stuck downloading/loading states.
  - **Done when:**
    - All section-gated config loaders depend on `effectiveSection`; `openSettingsSection` clears `searchQuery` and calls `scrollIntoView({ block: 'nearest' })` on the active nav item; `getAiConfig` propagates errors and blocks AI Save with an inline retry banner until loaded.
    - `"About"` moves to the bottom of Settings navigation (after `"Integrations & Tools"`); sidebar AI pill reflects saved `aiConfigStore.provider`; `"AI Settings"` is in Command Palette; `searchableSettings` covers Local AI/GGUF, ACP/Tailscale, MCP, Vault Rules, URI Automation, Chat Hooks.
    - `automation-section-stack` renders only when `effectiveSection === 'automation'`.
    - `.ai-provider-seg .b-segmented` forms a clean 2-col grid at `<= 560px` with zero horizontal overflow at `412px`.
    - On Android (`isAndroid`), `local` provider hides/disables GGUF download & binary picker with clear unavailability copy and `SettingsMcpSupervisorCard` shows unavailable notice; all RPC handlers in both cards catch errors cleanly and reset loading/downloading state.
  - **Tests:**
    - Failing-first Vitest tests in `SettingsView.configLoad.test.tsx`, `SettingsParityM7.test.tsx`, `MobileViewsPolishWave4.test.tsx`, and `AutomationUi.test.tsx` (updating `:447-450` to expect `settings-automation-section` and asserting `settings-ai-section` excludes `settings-schedules-card`).
    - Command: `npm --prefix web run check`.

- **[P1-BUG] AgentsView & RemoteThreadCanvas regressions (#781): buried Configure AI button, fake model label when AI off, off-screen/clipped model picker, mobile composer & terminal-dock overlap, and raw `{device}`** *(live-QA Linux+Android + council-audit-1 Opus 5.5 + council-audit-2 Fable 5.2 + council-audit-5 Gemini 4 Hydrogen, 2026-12-17)*
  - **Scope:** `web/src/views/AgentsView.tsx`, `web/src/views/RemoteThreadCanvas.tsx`, `web/src/views/ChatRichCards.tsx`, `web/src/styles/views/AgentsView.css`, `web/src/styles/views/RemoteThreadCanvas.css`, `web/src/styles/agents-unified.css`
  - **Problem:**
    - **Configure AI & fake model (`AgentsView.tsx:2057-2059`, `:2976-2998`, `:3722`):** "Configure AI" is only a faint 12px text button (24px tall on phone) under the chat composer, missing in ACP/Usage/Security/Code/Remote tabs and hidden in WASM. When `provider === 'none'` and no ACP agent is active, the picker displays `"Claude Sonnet · Myślenie"`. `agents-manage-automations-btn` (`:3722`) opens `'ai'` instead of `'automation'`.
    - **Model & mode picker positioning (`AgentsView.css:1175-1187`, `:1865`):** desktop centered draft composer clips the top of the upward model popover (`Szukaj modelu...`) under the header; mobile `:1865` sets `position: relative` without resetting `bottom: auto`, pushing the entire sheet to `y = -548..-8` (completely off-screen, showing only a dark scrim!); mode menu overflows right at `360px`.
    - **Mobile composer & docks (`AgentsView.css:1710-1719`, `RemoteThreadCanvas.css:892-894`, `:1397-1403`, `:1903-1913`, `agents-unified.css:738-745`):** `.t3-composer__controls` forces `flex-wrap: nowrap` at `<= 640px`, colliding `Notatki` with mic and overflowing with target-device chip; `.rtc-terminal-dock`, `.rtc-changes-panel__body`, and `.agents-unified-terminal` lack bottom-pill clearance on mobile (`z-index: 45` covers terminal input/controls).
    - **Raw `{device}` & worklog CSS (`RemoteThreadCanvas.tsx:2171`, `AgentsView.css:807`):** empty Changes panel calls `t('agentsRemoteChangesEmpty')` without `{ device: host.name }`; `.t3-worklog > summary` misses `<div className="t3-worklog__summary t3-worklog__summary--static">`.
  - **Done when:**
    - Prominent "Configure AI" button (`>= 44px` tall on mobile, visible in header and across tabs + WASM) appears when `provider === 'none'`; model picker does not claim "Claude Sonnet" when unconfigured; `agents-manage-automations-btn` opens `'automation'`.
    - Model and mode popovers fit cleanly inside the viewport on desktop (`1200x800`) and mobile (`360px`, `412px`, `700px`) with `bottom: auto` on mobile sheets.
    - Mobile composer controls wrap/truncate cleanly within `412px`; mobile terminal dock & changes panel clear `.mobile-pill-wrap` without dead gap above them.
    - Empty Changes panel renders `{device}` properly and `.t3-worklog__summary` is styled consistently.
  - **Tests:**
    - Failing-first Vitest tests in `AgentsView.t3code.test.tsx` and `RemoteThreadCanvas.test.tsx` (with Polish host `"Biurko Żółć"`), plus Playwright mobile check (`scripts/web-test.sh -- --project=mobile`) and desktop `app-control` before/after screenshots.
    - Commands: `npm --prefix web run check`, `scripts/web-test.sh -- --project=mobile`.

- **[P1-BUG] Built-in AI backend: `search_notes` always returns 0 hits, `propose_note_edit` silently truncates >8000-char notes, 5-min total timeout kills active streams, and API key leaks across providers/base URLs** *(council-audit-4 Sonnet 5.5 + council-audit-1 Opus 5.5, 2026-12-17)*
  - **Scope:** `src-tauri/src/ai.rs` (`merge_ai_config` `:508-516`, `search_notes` `:2059`, `read_note` `:2110` / `:316`, streaming reqwest timeout `:2394`)
  - **Problem:**
    - `ai.rs:2059` reads JSON keys `hits` and `title` from `search.query`, whereas `SearchQueryResult` (`protocol.rs:2052`) returns `results` and `pageTitle`, so the assistant's `search_notes` tool always returns `[]`.
    - `read_note` (`:2110`) and active-page context truncate notes at 8000 chars (`:316`), while `propose_note_edit` expects full file content and passes the full original `baseContent`, silently deleting the tail of long notes upon Apply.
    - `ai.rs:2394` sets a total-request reqwest timeout (5 min) instead of an idle/chunk timeout, aborting active slow/local streams and discarding partial text.
    - `merge_ai_config` (`:508-516`) preserves `existing.api_key` even when `provider` or `base_url` origin changes, leaking an Anthropic key to an OpenAI/custom `http://` endpoint.
  - **Done when:**
    - `search_notes` reads `results`/`pageTitle` and returns real matches (including Polish diacritics).
    - `propose_note_edit` refuses full-file replacement of truncated notes (or supports chunked/range reading & patching) so unseen tails can never be silently deleted.
    - Active SSE streams use idle-read timeout (not whole-request timeout) and preserve partial output on mid-stream error.
    - Changing `provider` or `base_url` origin without supplying a new `api_key` clears the old key (while changing only `model` keeps it).
  - **Tests:**
    - Failing-first Rust unit/integration tests in `src-tauri/src/ai.rs` covering `search_notes` on `Żółć.md`, >8000-char note edit safety, loopback SSE stream exceeding total `timeout_ms` while staying active, and `merge_ai_config` provider/origin change clearing `api_key`.
    - Command: `(cd src-tauri && cargo test --locked ai)`.

- **[P1-BUG] `aiConfig` never loads on startup; `WritingDialog` is unreachable from Journal view and rejects Local GGUF provider** *(council-audit-1 Opus 5.5 + council-audit-2 Fable 5.2 + council-audit-3 Gemini 4 Neon, 2026-12-17)*
  - **Scope:** `web/src/store/appStore.ts` (`:2598`, `:8935-8938`, bootstrap), `web/src/shell/AppShell.tsx`, `web/src/shell/PageWindowShell.tsx`, `web/src/shell/WritingDialog.tsx` (`:45-48`), `web/src/shell/ChatSidePane.tsx` (`:301`), `web/src/views/PageView.tsx` (`:4368`)
  - **Problem:**
    - `loadAiConfig()` is only called when `AgentsView` mounts (and only on native Tauri), so `WritingDialog` and `ChatSidePane` report "AI not configured" right after startup (and always in WASM).
    - `isAiConfigured` (`WritingDialog.tsx:45-48`, `appStore.ts:8935-8938`) requires `hasApiKey || baseUrl`, rejecting `provider === 'local'` even though `ai.rs:1365` supports Local AI without key/URL.
    - `<WritingDialog />` is mounted only inside `PageView.tsx:4368` (`!isSplitPane`), so triggering AI rewrite from `JournalView` (`BlockOutliner` / `MobileKeyboardBar`) or a split pane sets `writingDialog.open = true` with nothing rendered, then pops up stale on the next opened page.
  - **Done when:**
    - `loadAiConfig()` runs during app startup on both Tauri and WASM (and shows loading state before hydrated).
    - `provider === 'local'` counts as configured when local model is selected/defaulted.
    - `<WritingDialog />` mounts once at shell level (`AppShell.tsx` and `PageWindowShell.tsx`), opens immediately from Journal/Page/split panes, and closes on `navigate(...)`.
  - **Tests:**
    - Failing-first Vitest tests in `AppShell.test.tsx` and `EditorOutlinerM6A.test.tsx` covering startup hydration, `local` provider, and opening `WritingDialog` directly in `JournalView` with `Zażółć gęślą jaźń`.
    - Command: `npm --prefix web run check`.

- **[P1-BUG] Android shared images/PDFs drop file content and save only filename (asset-protocol denies `share-in/`) + "Save immediately" drops failed shares** *(council-audit-2 Fable 5.2, 2026-12-17)*
  - **Scope:** `web/src/shell/AndroidPlatformBridge.tsx` (`:121-150`, `:444-462`), `src-tauri/src/shell.rs` (`:88`), `src-tauri/tauri.conf.json`
  - **Problem:**
    - `AndroidPlatformBridge.tsx:121` fetches shared files via `convertFileSrc('<dataDir>/files/share-in/...')`, which Tauri rejects because `assetProtocol.scope.allow` is `[]` and `shell.rs` only allows the vault and gym photo cache; the catch falls back to `"- <filename>"` with a green success toast, losing the attachment.
    - When "Save immediately" fails (`{ ok: false }` at `:444-462`), `finally` clears the pending queue anyway and silently discards the shared item.
  - **Done when:**
    - `src-tauri/src/shell.rs` scopes `assetProtocol` narrowly to `<dataDir>/files/share-in` (or reads shared bytes through a scoped Tauri command), saving shared images/PDFs into `assets/` and embedding them.
    - Failed import or failed `page.append` displays an error and keeps the share visible in the share sheet instead of clearing it.
  - **Tests:**
    - Failing-first Vitest test (`fetch` 403 and `page.append` rejection leave share open with error) and Rust scope test confirming only `share-in` is allowed.
    - Commands: `npm --prefix web run check`, `(cd src-tauri && cargo test --locked --workspace)`.

- **[P1-BUG] Android late reminders disappear permanently on app open (`AlarmScheduler.replaceAll` cancels `at <= now` without firing missed)** *(council-audit-2 Fable 5.2, 2026-12-17)*
  - **Scope:** `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/AlarmScheduler.kt` (`replaceAll` `:70-92`, `AlarmSetPlan.merge`)
  - **Problem:**
    - When exact-alarm permission is absent (default on Android 14+ Play builds) or the app was force-stopped, opening the app invokes `schedule_reminders` -> `replaceAll`, which cancels every stored entry with `at <= now` without posting a missed notification (`rearmFromStore` at `:98` does, `replaceAll` does not).
  - **Done when:**
    - Undelivered entries up to 24 h past due in `replaceAll` are surfaced once as missed reminders and never re-fired after already being shown.
  - **Tests:**
    - Failing-first JVM unit test in `AlarmSetPlanTest`: entry in `previous` with `at = now - 5 min` lands in the immediate-show/missed bucket, while already-delivered entries do not repeat.
    - Command: `(cd src-tauri/gen/android && ./gradlew :tauri-plugin-brulion-android:testDebugUnitTest)` (or JVM test runner per `docs/ANDROID.md:805`).

- **[P1-BUG] Opening Docs vault on Android wipes all user alarms and redirects Quick Add widget to Docs; widgets stay stale after in-app edits** *(council-audit-2 Fable 5.2, 2026-12-17)*
  - **Scope:** `web/src/store/appStore.ts` (`openDocsVault` `:7343`, `syncAndroidRemindersFromBackend` `:1666`), `web/src/shell/AndroidPlatformBridge.tsx` (`publishWidgets` `:276-291`)
  - **Problem:**
    - `openDocsVault` calls `refreshCoreData`, which replaces native Android alarms with the Docs vault's empty set and publishes a widget snapshot pointing `QuickAdd` at the Docs folder.
    - `publishWidgets` only re-runs when `client`/`vaultPath`/lock changes, leaving home-screen widgets stale after in-app task/page edits until next cold start.
  - **Done when:**
    - While `isDocsVault` is true, Android alarms and widget snapshots remain pinned to the user's vault (never overwritten by Docs).
    - Task, page, or setting edits trigger a debounced `publish_widget_snapshot` (plus on app background/suspend).
  - **Tests:**
    - Failing-first Vitest tests in `AndroidParityM8.test.tsx`: `openDocsVault` emits zero `schedule_reminders` / `publish_widget_snapshot` calls with Docs data; editing tasks/pages coalesces into one `publish_widget_snapshot`.
    - Command: `npm --prefix web run check`.

- **[P1-BUG] `page.create` silently returns existing case-insensitive note and AI proposal / Android share / browser import overwrite its contents (+ browserParity API key leak)** *(council-audit-4 Sonnet 5.5, 2026-12-17)*
  - **Scope:** `rust/crates/brulion-app-shell/src/shell.rs` (`page_create` `:5004`), `src-tauri/src/ai.rs` (`:2833-2858`), `web/src/shell/androidShareSave.ts` (`:76-81`), `web/src/rpc/browserParity.ts` (`:204`, `:692-693`)
  - **Problem:**
    - `page_create` returns an existing case-insensitive match without signaling `created: false` / already-existed, so AI proposal approval (`create`), Android share as new note, and browser import silently replace the existing note's entire text.
    - `browserParity.ts:204` also preserves the previous API key when switching AI provider or `baseUrl` origin.
  - **Done when:**
    - Callers distinguish existing vs newly created pages and never clobber an existing note's content (disambiguating title or refusing/appending safely).
    - `browserParity.ts` clears stored API key when `provider` or `baseUrl` origin changes without a new key.
  - **Tests:**
    - Failing-first Rust & Vitest tests where `Zakupy.md` exists and `zakupy` is created via AI proposal, Android share, or browser import (asserting original bytes survive), plus Vitest for `browserParity` API key clearing.
    - Commands: `(cd rust && cargo test -p brulion-app-shell)`, `(cd src-tauri && cargo test --locked ai)`, `npm --prefix web run check`.

- **[P1-BUG] Code mode git discard/stage/unstage treat filenames as globs, and hunk staging corrupts CRLF and `-- `/`++ ` lines** *(council-audit-4 Sonnet 5.5, 2026-12-17)*
  - **Scope:** `src-tauri/src/code_mode.rs` (`:1290-1320`, `:1393`), `src-tauri/src/code_tools.rs` (`:763-766`)
  - **Problem:**
    - `git checkout -- 'pages/[id].tsx'` (`code_mode.rs:1393`) and `add`/`restore`/`rm` use glob pathspecs, reverting/staging unrelated files like `pages/i.tsx`.
    - `code_tools.rs:763` uses `.lines()` (stripping `\r` so CRLF hunk `git apply` fails) and `:766` treats removed `-- comment` (SQL/Lua/Haskell) or added `++ ...` inside hunks as `--- `/`+++ ` diff headers, dropping lines from diff & patch.
  - **Done when:**
    - Git path operations pass `--literal-pathspecs`.
    - Hunk parser preserves original `\r\n` bytes and recognizes `--- `/`+++ ` headers only before the first `@@`.
  - **Tests:**
    - Failing-first Rust tests in `code_mode.rs` (`pages/[id].tsx` + `pages/i.tsx`) and `code_tools.rs` (CRLF Polish diff + SQL `-- komentarz` line).
    - Command: `(cd src-tauri && cargo test --locked code_)`.

- **[P1-BUG] Command Palette "Sync now" bypasses remote sync, `F2`/Rename page is a dead no-op, and live dictation in Journal silently discards text** *(council-audit-3 Gemini 4 Neon, 2026-12-17)*
  - **Scope:** `web/src/store/appStore.ts` (`runCommand` `:4821-4951`), `web/src/shell/AppShell.tsx` (`:659-663`), `web/src/shell/CommandPalette.tsx` (`:1026-1028`), `web/src/shell/LiveDictationBar.tsx` (`:257-272`), `web/src/views/JournalView.tsx`, `web/src/views/PageView.tsx` (`:1162`, `:1188-1202`)
  - **Problem:**
    - `runCommand('sync-now')` falls through to the Rust local-only stub instead of calling `get().triggerSync()`, so Nextcloud/WebDAV/GitHub/Syncthing sync never runs from `Ctrl+K` and falsely reports no remote server.
    - `F2` and `page-rename` dispatch `brulion:focus-page-title` without setting `pendingTitleFocusPageId`, so `PageView.tsx:1189` immediately returns and never focuses the title input.
    - `LiveDictationBar.handleInsert` dispatches `brulion:dictation-insert` (`target: 'editor'`), clears the buffer, and toasts success, but `JournalView` has no listener (and `:258` uses `(committed || interim)` instead of `fullText`, dropping provisional tail text).
  - **Done when:**
    - `runCommand('sync-now')` delegates to `get().triggerSync()`.
    - `F2` and Command Palette "Rename page" focus and select the page title input (exiting Reading mode if needed).
    - Dictation insert in Journal appends `fullText` to today's journal note (and never clears buffer on unhandled target).
  - **Tests:**
    - Failing-first Vitest tests in `CommandPalette.behaviour.test.tsx`, `AppShell.shortcuts.test.tsx`, and a dictation-in-Journal Vitest test using `"Zażółć gęślą jaźń"`.
    - Command: `npm --prefix web run check`.

- **[P1-BUG] Graph View loses saved color groups/settings on re-entry (wiping `.brulion/graph.json` on add) and mobile preview hint clips behind bottom pill** *(council-audit-3 Gemini 4 Neon + live-QA Android, 2026-12-17)*
  - **Scope:** `web/src/views/GraphView.tsx` (`:260-276`, `:334-360`), `web/src/styles/views/GraphView.css`
  - **Problem:**
    - `GraphView` reads `storeGraph.config` only once on mount (while `graph.data` is still in flight or stale) and never updates `storeGraph` on save; adding a new color group overwrites `.brulion/graph.json` with only the new group, deleting prior saved groups. Display toggles (`showTags`, `showAttachments`, `showOrphans`, `showArrows`) ignore `storeGraph.config`.
    - On Android (`Pixel_API_36`), the bottom preview hint (`"Kliknij dowolny węzeł..."`) is overlapped/clipped behind `.mobile-pill-wrap`.
  - **Done when:**
    - `GraphView` hydrates color groups and display toggles whenever fresh `graph.config` arrives (without clobbering in-progress edits) and syncs saved config back into `storeGraph`.
    - Mobile Graph view clears `.mobile-pill-wrap` cleanly.
  - **Tests:**
    - Failing-first Vitest test in `GraphView.pointer.test.tsx` (mount with empty `storeGraph`, resolve `graph.data` with `tag:#ważne`, add `path:Projekty`, assert both groups are sent to `graph.saveConfig`).
    - Command: `npm --prefix web run check`.

- **[P1-BUG] `CodeView` workspace shortcuts hijack `Ctrl+P`, `Ctrl+Shift+F`, `Alt+T`, and `Alt+1..4` from the live PTY terminal** *(council-audit-3 Gemini 4 Neon, 2026-12-17)*
  - **Scope:** `web/src/views/CodeView.tsx` (`handleWorkspaceKeyDown` `:1912-1931`), `web/src/views/m10a/code/CodeTerminalPanel.tsx` (`:508-520`)
  - **Problem:**
    - `CodeTerminalPanel` calls `e.preventDefault()` without `e.stopPropagation()`, and `CodeView.handleWorkspaceKeyDown` ignores neither `e.isDefaultPrevented()` nor `.cide-term__screen`/`[data-keys-owner="terminal"]`, hijacking bash/vim/tmux shortcuts (`Ctrl+P` pops File Picker, `Alt+1..3` switches away from Terminal).
  - **Done when:**
    - PTY-consumed keys stop propagation and `handleWorkspaceKeyDown` ignores `e.isDefaultPrevented()` and terminal-owned targets.
  - **Tests:**
    - Failing-first Vitest test in `web/src/shell/CodeModeUi.test.tsx` focusing `.cide-term__screen` and dispatching `Ctrl+P`, `Ctrl+Shift+F`, `Alt+1`, `Alt+T`.
    - Command: `npm --prefix web run check`.

- **[P1-BUG] Android UI exposes live mic/camera WebView controls that always fail with Permission Denied (`RECORD_AUDIO`/`CAMERA` intentionally absent per `docs/PRIVACY.md`)** *(council-audit-2 Fable 5.2, 2026-12-17)*
  - **Scope:** `web/src/shell/VoiceNoteStrip.tsx` (`:135`), `web/src/shell/LiveDictationBar.tsx` (`:169`), `web/src/views/PageQrModal.tsx` (`:400`), `web/src/views/AgentsView.tsx` (dictate button on Android)
  - **Problem:**
    - Per `docs/PRIVACY.md` and `docs/GOOGLE_PLAY.md:382` (enforced by `brulion-android/src/lib.rs:597-607`), the Android manifest intentionally omits `RECORD_AUDIO`, `MODIFY_AUDIO_SETTINGS`, and `CAMERA`, so WebView `getUserMedia` is always rejected without prompt. Yet the Android UI displays live mic/dictation/camera QR buttons that always end in "Permission denied".
  - **Done when:**
    - Without adding forbidden manifest permissions, Android hides or gracefully replaces unsupported WebView `getUserMedia` mic/camera controls (e.g., QR code scan via file/image upload or system share/camera intent where applicable, and clear platform gating for WebView mic capture).
  - **Tests:**
    - Failing-first Vitest tests with `platform: 'android'` verifying no dead `getUserMedia`-only mic/camera buttons fail silently, while desktop/browser behavior stays intact.
    - Commands: `npm --prefix web run check`, `(cd src-tauri && cargo test --locked --workspace privacy)`.

- **[P2-BUG] Local LLM: picked `llama-server` path isn't reflected before/after Save, `llama-server` survives app exit as orphan, and concurrent start hits 503** *(council-audit-1 Opus 5.5 + council-audit-4 Sonnet 5.5, 2026-12-17)*
  - **Scope:** `src-tauri/src/local_ai.rs` (`:1006`, `:1046-1062`, `:1339-1354`), `src-tauri/src/lib.rs` (`RunEvent::Exit` `:604-611`), `web/src/views/SettingsAiLocalSection.tsx` (`:73-76`)
  - **Problem:**
    - `ai_local_models_status` only checks persisted `cfg.local_runtime_path`, ignoring the newly picked draft path before and after Save.
    - `RunEvent::Exit` never calls `local_ai.stop_all()`, leaving `llama-server` running with GBs of RAM after closing Brulion.
    - `ensure_chat_server` (`:1046-1062`) returns the endpoint while the process is still loading without waiting for `/health`, causing concurrent callers to fail with 503.
  - **Done when:**
    - `ai_local_models_status` accepts an optional draft runtime path override; `RunEvent::Exit` calls `stop_all()`; concurrent `ensure_chat_server` callers await the same readiness gate.
  - **Tests:**
    - Failing-first Rust tests in `src-tauri/src/local_ai.rs` (explicit runtime path status, concurrent `ensure_chat_server` with delayed `/health`) + desktop test checking child cleanup on exit.
    - Commands: `(cd src-tauri && cargo test --locked local_ai)`, `npm --prefix web run check`.

- **[P2-BUG] `AcpSharePanel` Error Retry toggles sharing ON/OFF, address row overflows mobile, and Secret Drop files outlive TTL and app exit** *(council-audit-1 Opus 5.5 + council-audit-4 Sonnet 5.5 + council-audit-5 Gemini 4 Hydrogen, 2026-12-17)*
  - **Scope:** `web/src/views/AcpSharePanel.tsx` (`:580-594`, `:687-703`), `web/src/styles/settings-parity.css` (`:62-67`), `src-tauri/src/acp_agents.rs` (`:921`), `src-tauri/src/lib.rs`
  - **Problem:**
    - Clicking "Retry" in `acp-share-error` calls `handleToggleSharing()`, stopping active sharing or unexpectedly starting LAN sharing when stopped.
    - Long Tailscale addresses inside `.sp-row__control` (`flex-shrink: 0`) overflow narrow mobile cards; secondary buttons/port inputs in `.sp-card` lack clear control borders.
    - Secret Drop files (`0600` plaintext secrets) are only purged lazily on create/list calls and survive past TTL and app exit.
  - **Done when:**
    - Retry refreshes status/retries safely without toggling `running`; address row shrinks/wraps cleanly at `412px`.
    - Backend sweeps expired Secret Drop files on a timer without UI involvement and wipes all active drops on `RunEvent::Exit`.
  - **Tests:**
    - Failing-first Vitest in `AcpSharePanel.test.tsx` (`running: true` + revoke error + Retry does not call `acpShareStop`) and Rust test in `acp_agents.rs` (1s TTL expires without list call).
    - Commands: `npm --prefix web run check`, `(cd src-tauri && cargo test --locked secret_drop)`.

- **[P2-BUG] Notification "Done"/"Snooze" matches task by stale line number without checking content, potentially completing wrong task** *(council-audit-4 Sonnet 5.5, 2026-12-17)*
  - **Scope:** `src-tauri/src/reminders.rs` (`:1747`, `:1998`), `rust/crates/brulion-app-shell/src/shell.rs` (`complete_task_at` `:1795`)
  - **Problem:**
    - Notification actions pass the line index captured when the reminder fired without checking task text; inserting a line above the task before clicking Done/Snooze mutates the neighboring task instead.
  - **Done when:**
    - Done/Snooze verify task text (re-locating the matching line if shifted) and refuse to modify any line if no match exists.
  - **Tests:**
    - Failing-first Rust test with two Polish tasks (`Zadanie ąę`, `Inne zadanie`) and a line inserted between firing and clicking Done.
    - Commands: `(cd src-tauri && cargo test --locked reminders)`, `(cd rust && cargo test -p brulion-app-shell)`.

- **[P2-BUG] Image, DocScan, and transcription note insertion uses `unwrap_or_default` and mixes LF into CRLF without compare-and-swap** *(council-audit-4 Sonnet 5.5, 2026-12-17)*
  - **Scope:** `src-tauri/src/media_semantic.rs` (`:461-503`, `:900-915`)
  - **Problem:**
    - `:488` uses `unwrap_or_default()` when reading an existing note (wiping the note on read error), and both `:488` and transcription `:900-915` use `trim_end()` + `\n` + blind `write_text`, corrupting CRLF and losing concurrent edits.
  - **Done when:**
    - Both paths return `Err` on unreadable existing files, append via `brulion_notebook::append_block` preserving EOL/BOM, and write via `write_text_if_unchanged`.
  - **Tests:**
    - Failing-first Rust tests in `src-tauri/src/media_semantic.rs` covering CRLF preservation with Polish text, `chmod 000` unreadable file, and concurrent modification.
    - Command: `(cd src-tauri && cargo test --locked media_semantic)`.

- **[P2-BUG] Android Tasker/`brulion://` links bypass `uriPolicy` & drop params while app is running, and `brulion://pair` drops code & URL** *(council-audit-2 Fable 5.2, 2026-12-17)*
  - **Scope:** `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/AutomationReceiver.kt` (`:38-51`), `web/src/shell/AndroidPlatformBridge.tsx` (`handleAutomationUri` `:475`, `:549`)
  - **Problem:**
    - While the app runs, `AutomationReceiver` returns `ok: true` immediately and `handleAutomationUri` bypasses `uriPolicy`/key checks while dropping `due`, `remind`, `time`, `alarm`, `priority`, and `heading`.
    - `brulion://pair` at `:549` only navigates to `agents` without calling `setPendingPairOffer`, leaving QR-scanned pairing offers empty.
  - **Done when:**
    - Automation URIs route through `automation_uri_execute` respecting `uriPolicy` and all task/note parameters, returning truthful results.
    - `brulion://pair` populates `pendingPairOffer` and opens the pairing panel pre-filled.
  - **Tests:**
    - Failing-first Vitest tests in `AndroidParityM8.test.tsx` for `task?text=Żółw&remind=2027-01-02 09:00&alarm=true`, `uriPolicy: 'off'`, and `brulion://pair?url=...&code=ABCD-EFGH`.
    - Command: `npm --prefix web run check`.

- **[P2-BUG] Android widget Quick Add corrupts non-UTF-8/unreadable journal and Tasks widget cannot check off tasks (missing `DoneQueue` wiring + line off-by-one)** *(council-audit-2 Fable 5.2, 2026-12-17)*
  - **Scope:** `rust/crates/brulion-app-shell/src/widgets_bridge.rs` (`:261-285`, `:318`), `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/WidgetListService.kt`, `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/DoneQueue.kt`
  - **Problem:**
    - When Kotlin defers a non-UTF-8 (CP1250) journal append to the inbox, `widgets_bridge.rs:261-285` reads it lossily via `read_text` (turning Polish bytes into `U+FFFD`) or overwrites an unreadable file with a template via `unwrap_or_else`.
    - In `WidgetListService.kt`, the task checkbox `○` is plain text and never calls `DoneQueue.add`; furthermore Kotlin emits 0-based line indices while `widgets_bridge.rs:318` subtracts 1 (off-by-one completing the line above).
  - **Done when:**
    - Non-UTF-8 and unreadable journals stay byte-identical and queue into `failed_ids`.
    - Tapping `○` in Tasks widget enqueues `DoneQueue.add` with a consistent 1-based (or aligned) index and checks off the exact intended task.
  - **Tests:**
    - Failing-first Rust tests in `widgets_bridge.rs` (CP1250 file, `chmod 000` file, two adjacent tasks checking off the second) and JVM test for `DoneQueue` key formatting.
    - Command: `(cd rust && cargo test -p brulion-app-shell widgets)`.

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

- **[P2-BUG] `BasesView` Kanban card creation kicks user out to `PageView`, and view-kind tabs clip `Lista`/`Mapa` on narrow screens** *(council-audit-3 Gemini 4 Neon + live-QA Linux+Android, 2026-12-17)*
  - **Scope:** `web/src/views/BasesView.tsx` (`handleCreateCard` `:3320-3330`, `:1925`), `web/src/styles/views/BasesView.css`
  - **Problem:**
    - `handleCreateCard` calls `appStore.createPage(title)` which immediately navigates away to `PageView` and unmounts `BasesView` (unlike `handleCreateRow` at `:3332`).
    - `.base-card__tabs.b-segmented` clips `Lista` and `Mapa` on narrow/Android viewports (`412px`) and slightly clips `Mapa` on desktop `1200x800`.
  - **Done when:**
    - `handleCreateCard` uses `client.call('page.create', { title })`, sets `groupProperty = groupValue`, and stays on `BasesView` with the new card visible.
    - All 6 view tabs (`Tabela`, `Tablica`, `Galeria`, `Kalendarz`, `Lista`, `Mapa`) are reachable without broken clipping on desktop and mobile.
  - **Tests:**
    - Failing-first Vitest test in `RichBlocksViewsM6B.test.tsx` creating Kanban card `"Zadanie żółć"` in `"W toku"` and asserting `activeDestination === 'bases'`.
    - Command: `npm --prefix web run check`.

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

- **[P2-BUG] Logging a gym set and checking tasks off in the Android widget rewrite a CRLF note as LF** *(audit W3-SHELL-EDITOR-ACP-TAURI, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-app-shell/src/gym.rs` (`log_gym_set`, `:174-220`), `rust/crates/brulion-app-shell/src/widgets_bridge.rs` (`apply_widget_inbox`, `:322-335`)
  - **Problem:**
    - `gym.rs:175` splits the whole daily note with `existing.lines()`, which strips `\r\n`. When the day already has a `#trening`/`#workout` block, `gym.rs:216` joins it back with `lines.join("\n")`, converting the whole CRLF journal (from Windows, Obsidian, or Syncthing) to LF.
    - `widgets_bridge.rs:322-335` does the same for every `done_keys` entry from the Android widget (`text.lines()` then `lines.join("\n")`).
    - This violates the `CLAUDE.md` invariant ("Content edits… preserving line endings and untouched bytes byte-for-byte") and causes full-file sync churn across devices.
  - **Done when:** Both paths modify only the affected line or insert the new line using the note's own line ending (`detect_eol`, `split_lines` from `brulion-notebook`, as `append_block` does). Every untouched byte, including `\r\n` endings and trailing-newline presence, stays byte-identical.
  - **Tests:**
    - Failing regression tests first:
      - In `gym.rs`: a journal `"- Trening #trening\r\n  - [ ] [[Przysiad]] 60 kg 5×5\r\n- Zażółć gęślą jaźń\r\n"`, then two `log_gym_set` calls for `Przysiad`. Assert every line ends in `\r\n` and `Zażółć gęślą jaźń` is byte-identical.
      - In `widgets_bridge.rs`: a CRLF note with `- [ ] Kupić żółty ser` plus a done key `path:1`. Assert only that line changed and all line endings remain `\r\n`.
    - Command: `(cd rust && cargo test -p brulion-app-shell gym widgets)`.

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
