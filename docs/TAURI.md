# Brulion Tauri v2 Shell & IPC Contract

`src-tauri/` is Brulion's standalone Tauri v2 desktop (Linux, Windows, macOS) and Android shell.
It delegates the full 243-method typed JSON-RPC and `ShellEvent` contract directly to the shared
pure-Rust `brulion-app-shell` crate (`../rust/crates/brulion-app-shell`), layering native desktop
and Android host capabilities beside it (OS filesystem `StdFs`, system clock, persisted
`recentVaults` / `lastVault`, recursive filesystem watching, asset-protocol scoping, desktop tray,
and the `brulion-android` plugin).

`src-tauri/Cargo.toml` is its own Cargo workspace (with member `plugins/brulion-android`) so its
`Cargo.lock` stays isolated from `rust/Cargo.lock` and `src-wasm/Cargo.lock`.

## Native Shell Commands

| Command | Args (JS camelCase) | Returns |
|---|---|---|
| `rpc` | `{ method, params? }` | JSON value from `brulion_app_shell::AppShell::handle_rpc` (via `AppBackend`); rejects with `{ code, message }`. Automatically starts/restarts the watcher & asset scope on `vault.open`/`vault.create` and stops the watcher on `vault.close` |
| `backup_reveal_file` | `{ backupName? }` | `bool`; reveals a backup `.zip` archive (or opens the backups folder) in the host OS file manager via `tauri-plugin-opener` |
| `default_vault_dir` | – | `string` (desktop: `~/Brulion`; Android: `/storage/emulated/0/Brulion` if writable, else `<app data>/vault`) |
| `allow_vault_assets` | `{ root }` | `null`; adds `root` (recursive) to the asset-protocol scope so `convertFileSrc` can display vault images/media |
| `watch_start` | `{ root }` | `null`; starts recursive watcher, emits `brulion://fs-events` and refreshes `AppBackend` on genuine external edits (emitting `vault.changed` on `brulion:event`) |
| `watch_stop` | `{ root }` | `null` (for one root the last `watch_start`/`watch_stop` call wins, even while a start is still running) |
| `set_close_to_tray` | `{ enabled }` | `null` (desktop: closing the main window hides it to the tray; ignored without a tray; no-op on mobile) |
| `quit_app` | – | `null` (the window has saved what is typed in it: the answer to `brulion://quit-requested`; the app exits once every window with notes has; nothing happens when another one held the quit) |
| `quit_hold` | – | `null` (the other answer: the window asks the user about a text it could not save; the quit is off, the main window shown again if it was, the asking one in front) |
| `quit_request` | – | `null` (quits as the tray's "Quit" does, `brulion://quit-requested` first: the user chose to go without that text; no-op on mobile) |
| `window_hold` | – | `null` (a note's own window that was asked to close asks the user about a text it could not save: it stays until they answer; without this the shell closes it after 3 s, "When the page's process ends") |
| `notebook_window_saved` | `{ id }` | `null` (a note's window has saved what is typed in it, as far as it could: its answer to `brulion://notebook-leaving`) |
| `show_main_window` | – | `null` (shows, un-minimises and focuses the main window) |
| `desktop_get_startup_theme` | – | `{ dark, themeMode, newLook, lightSurface, darkSurface, backgroundHex }`; returns the startup appearance resolved from `shell-state.json` before the notebook finishes opening (bypasses `StartupGate`) |
| `desktop_mark_first_paint` | `{ dark? }` | `null`; called once the frontend has hydrated the startup theme and painted its first frame, updating the native window ground colour if `system` mode differed and revealing the main window (unless `--hidden`; bypasses `StartupGate`) |
| `sync_get_config` | – | `{ provider, serverUrl, remoteFolder, username, hasPassword, localFolder }` (persisted sync config; never returns the plaintext password) |
| `sync_save_config` | `{ config: { provider, serverUrl, remoteFolder, username, password?, clearPassword?, localFolder } }` | Updated `SyncConfigDto`; validates URL/folder, preserves saved password unless replaced or `clearPassword: true`, persists to `shell-state.json` (`0600` on Unix), and emits `sync.status` on `brulion:event` |
| `sync_test_connection` | `{ config? }` | `{ ok, message, resolvedUrl? }`; tests Nextcloud/WebDAV connectivity (`PROPFIND Depth 0`) or local sync folder readability/writability |
| `sync_run_now` | – | `{ ok, state, provider, lastSyncedAt, uploaded, downloaded, deleted, merged, conflicts, message, encrypted, recoveryKey?, needsConfirmation, pendingDeletions }`; runs real `brulion-sync` 3-way synchronization against the active vault, records history in `brulion-sync::synchistory`, refreshes `AppBackend`, and emits `vault.changed` + `sync.status` + `brulion:sync-progress` |
| `sync_cancel` | – | `bool`; cooperatively cancels an in-flight synchronization pass |
| `sync_get_pending_deletions` | – | `SyncDeletionItemDto[]`; lists files currently held back by the mass-deletion safety guard |
| `sync_resolve_deletion_guard` | `{ decision }` (`"allow" \| "keep"`) | `SyncRunResultDto`; resumes a paused sync either applying deletions (`confirm_deletions: true`) or keeping files and re-uploading (`start_over: true`) |
| `sync_get_history` | `{ limit? }` | `SyncHistoryRunDto[]`; returns recorded past sync runs with change paths and file errors from `brulion-sync::synchistory` |
| `sync_clear_history` | – | `bool`; clears recorded sync run history for the active vault |
| `sync_keychain_status` | – | `{ backend, available, storedKeys }`; reports the active OS credential storage backend (SecretService / macOS Keychain / Windows DPAPI / Android Keystore vs `file-0600` fallback) |
| `ai_get_config` | – | `{ provider, baseUrl, model, hasApiKey, systemPrompt, effectiveModel }` (persisted AI provider config; never returns the plaintext API key) |
| `ai_save_config` | `{ config: { provider, baseUrl, model, apiKey?, clearApiKey?, systemPrompt } }` | Updated `AiConfigDto`; validates `baseUrl` (`https://`/`http://`), preserves saved API key unless replaced or `clearApiKey: true`, and persists to `shell-state.json` (`0600` on Unix) |
| `ai_test_connection` | `{ config? }` | `{ ok, message, model? }`; validates config and sends a minimal ping request (`max_tokens: 16`, `"Reply with OK."`) via `brulion-ai` + `reqwest` to verify Anthropic / OpenAI-compatible / Ollama connectivity |
| `ai_send_message` | `{ args: { messages, activePageId?, mode? }, modelOverride? }` | `{ ok, text, model, inputTokens, outputTokens, error? }`; sends conversation history plus bounded active-note context to the configured Anthropic or OpenAI-compatible provider via `brulion-ai` + `reqwest` |
| `ai_writing_run` | `{ args: { action, preset?, targetLanguage?, instruction?, text, before?, after?, page?, inline? } }` | `{ ok, configured, result, replacement, diff, model, error?, cutOff? }` (`replacement`: the text "Replace" writes, joined in Rust) (`cutOff`: the provider stopped at its length limit); runs the in-editor AI writing assistant (`brulion-writing` + `brulion-ai`), cleans the reply, and returns word-by-word diff chunks; the preset (`translate` with its `targetLanguage`) and the user's `instruction` are all told to the model (`brulion_writing::compose_instruction`: the preset's sentence, then "The user also asks: …"), none dropped for another (for Continue and Summarize only the user's `instruction`: a preset or language is ignored) |
| `ai_local_models_status` | – | `{ runtimeAvailable, runtimePath?, serverRunning, activeModelId?, activeContextTokens, threads, modelsDir, models, customModels }`; lists curated `brulion-ai` local GGUF models (including multimodal `mmproj`), download progress, custom GGUF models, and local `llama-server` status |
| `ai_local_model_download` | `{ modelId }` | `LocalModelProgressDto`; starts or resumes a SHA-256-verified HTTP `Range` download of a curated local LLM (weights + optional `mmproj` / `lora`), emitting `brulion://local-model-progress` |
| `ai_local_model_pause` | `{ modelId }` | `bool`; pauses an active curated local LLM download preserving partial `.part` bytes on disk |
| `ai_local_model_delete` | `{ modelId }` | `bool`; deletes local LLM model files not shared with another installed model |
| `ai_local_model_add_custom` | `{ path, name?, projectorPath? }` | Updated `LocalLlmStatusDto`; inspects a user-supplied `.gguf` header via `brulion-ai::gguf` (plus optional `mmproj` projector) and persists it in `own-models.json` |
| `ai_local_model_set_projector` | `{ modelId, projectorPath? }` | Updated `LocalLlmStatusDto`; attaches or detaches a multimodal `mmproj` `.gguf` projector on a custom local model |
| `ai_local_stop_server` | – | `bool`; unloads the active local `llama-server` chat/embedding subprocess |
| `ai_send_message_stream` | `{ args: { streamId?, threadId?, messages, activePageId?, mode?, enableTools? }, modelOverride? }` | `{ ok, streamId, text, thinking, workLog, model, inputTokens, outputTokens, proposedChanges, question, drawings, stopped, error? }`; streams live SSE deltas, reasoning, and 8-round vault tool calls (`search_notes`, `read_note`, `list_notes`, `propose_note_edit`, `ask_user_question`, `create_drawing_preview`) via `brulion-ai::StreamReader`, emitting `brulion://ai-stream` |
| `ai_cancel_stream` | `{ streamId }` | `bool`; cooperatively aborts an in-flight `ai_send_message_stream` SSE request |
| `ai_apply_proposed_change` | `{ args: { pageId, title?, action?, content, baseContent? } }` | `{ ok, pageId, title, conflict?, currentContent? }`; applies a user-approved AI proposed note edit/create to the active vault (guarded by `baseContent` compare-and-swap), refreshes `AppBackend`, and emits `vault.changed` |
| `ai_build_report` | `{ args: { reason, comment?, modelName?, promptText?, responseText, includePrompt?, includeMeta? } }` | `{ markdown, githubUrl, mailtoUrl, truncated, charCount }`; builds a safe user-reviewed AI response report via `brulion-aireport` |
| `io_list_capabilities` | – | `{ importers, exporters }`; lists all 19 real `brulion-io` importers (`id`, `name`, `description`, `extensions`, `acceptsDirectory`, `acceptsFile`) and all 13 real exporters (`id`, `name`, `description`, `defaultExtension`, `producesDirectory`) including Markdown, Obsidian, Logseq, HTML, native PDF (`PaperPdfRenderer`), Paper HTML, DOCX, Pandoc, JSON, ICS, OPML, and Tasks CSV |
| `io_run_import` | `{ request: { importerId, sourcePath, targetFolder?, dryRun?, csvOptions? } }` | `{ importerId, dryRun, importedPages, importedAssets, skipped, samplePaths, warnings, targetFolder }`; reads files/folders/archives from OS disk, runs the selected `brulion-io` importer (supporting dry-run preview and CSV column mapping) safely without clobbering existing notes, refreshes `AppBackend`, and emits `vault.changed` on `brulion:event` |
| `io_analyze_csv_file` | `{ request: { sourcePath, flavor?, options? } }` | `{ files, warnings }`; analyzes CSV/TSV files on OS disk for column headers, inferred types, encoding, delimiter, and sample rows via `brulion-io::csvimport` |
| `io_run_export` | `{ request: { exporterId, destinationPath, pageIds?, paperSize?, marginMm?, includeToc?, pageNumbers?, password?, passwordHint? } }` | `{ exporterId, filesWritten, totalBytes, outputPath, warnings }`; reads active vault notes & attachments, runs the selected `brulion-io` exporter (including native vector PDF layout options and `BRL1` password protection for single-file HTML), and writes output files atomically to OS disk |
| `publish_preview` | `{ request: { scope, pageId?, tag?, siteTitle, includeAttachments } }` | `{ pageCount, assetCount, totalBytes, excludedCount, samplePaths }`; dry-run static site build via `brulion-publish` respecting privacy exclusions (`.mdenc`, `publish: false`, hidden/conflict files) |
| `publish_to_folder` | `{ request: { destinationDir, scope, pageId?, tag?, siteTitle, includeAttachments, password?, passwordHint? } }` | `{ filesWritten, totalBytes, protected, outputPath, indexPath, excludedCount }`; builds and writes a static HTML site + manifest to `destinationDir`, optionally password-protected with PBKDF2-HMAC-SHA256 (600,000 iterations) + AES-256-GCM (`BRL1`) without persisting or logging the password |
| `publish_list_targets` | – | `PublishTargetDto[]`; lists saved local and remote publish targets (GitHub/GitLab/Forgejo Pages, WebDAV, Nextcloud) with redacted credential flags |
| `publish_save_target` | `{ request: PublishTargetSaveRequest }` | `PublishTargetDto`; validates and saves a publish target in `shell-state.json` with tokens/passwords offloaded to the OS keychain |
| `publish_delete_target` | `{ targetId }` | `bool`; deletes a saved publish target and its local publish manifest |
| `publish_test_target` | `{ request: PublishTargetSaveRequest }` | `{ ok, message, isNextcloud }`; verifies remote Git Pages / WebDAV / Nextcloud or local folder reachability without publishing |
| `publish_run_target` | `{ request: PublishTargetRunRequest }` | `PublishTargetRunResult`; builds and publishes the vault/page/tag site to a saved target via `brulion-publish::Publisher` or `brulion-github` (including Nextcloud OCS public share links, passwords, and expiry dates) |
| `publish_unpublish_target` | `{ targetId, force? }` | `PublishTargetRunResult`; removes previously published remote/local site files and Nextcloud public shares tracked in the target manifest |
| `cloud_mstodo_start_auth` | `{ request: { clientId, authority?, scope? } }` | `{ sessionId, userCode, verificationUri, expiresInSeconds, intervalSeconds }`; starts RAM-only Microsoft OAuth 2.0 device-code sign-in via `brulion-mstodo::DeviceCodeLogin` (`Tasks.Read` or `Notes.Read`) |
| `cloud_mstodo_poll_auth` | `{ sessionId }` | `{ status, account?, message?, expiresInSeconds }`; checks the live state of an active RAM-only Microsoft device-code sign-in session |
| `cloud_mstodo_cancel_auth` | `{ sessionId }` | `bool`; cancels a Microsoft sign-in session and wipes any RAM-only token |
| `cloud_mstodo_import` | `{ request: { sessionId, targetFolder?, dryRun? } }` | `ImportRunResult`; downloads Microsoft To Do lists/tasks/attachments via `brulion-mstodo::TodoDownload` and imports into the active vault |
| `cloud_onenote_list_notebooks` | `{ sessionId }` | `{ id, name }[]`; lists Microsoft OneNote notebooks for an authenticated RAM-only `Notes.Read` session via `brulion-cloudimport::OneNoteDownload` |
| `cloud_onenote_import` | `{ request: { sessionId, notebookIds, targetFolder?, dryRun? } }` | `ImportRunResult`; downloads selected OneNote notebooks/sections/pages/resources via `OneNoteDownload` and imports into the active vault |
| `cloud_todoist_verify` | `{ request: { token } }` | `{ ok, message }`; verifies a RAM-only Todoist personal API token against Todoist Sync API |
| `cloud_todoist_import` | `{ request: { token, targetFolder?, dryRun? } }` | `ImportRunResult`; downloads Todoist active and archived projects, active and completed tasks (`- [x] … ✅ date`), labels, comments (including on completed tasks), and attachments via `brulion-cloudimport::TodoistDownload` and imports into the active vault |
| `cloud_airtable_list_bases` | `{ request: { token } }` | `{ id, name }[]`; lists accessible Airtable bases for a RAM-only personal access token via `brulion-cloudimport::AirtableDownload` |
| `cloud_airtable_list_tables` | `{ request: { token, baseId } }` | `{ id, name, fields }[]`; lists tables and field counts in an Airtable base |
| `cloud_airtable_import` | `{ request: { token, baseId, baseName?, tableIds?, targetFolder?, dryRun? } }` | `ImportRunResult`; downloads selected Airtable tables and attachments via `AirtableDownload` and imports into the active vault |
| `clipper_get_status` | – | `{ supported, isNixOs, programPath, browsers, config }`; inspects browser native messaging host manifests via `brulion-clipper::hostinstall` and loads persisted Web Clipper defaults |
| `clipper_install_host` | `{ request: { browsers, extraChromeIds? } }` | Updated `ClipperStatusDto`; installs browser native messaging host manifests (and Windows registry keys) for chosen or detected browsers |
| `clipper_uninstall_host` | `{ browsers }` | Updated `ClipperStatusDto`; removes Brulion's native messaging host manifests for the requested browsers |
| `clipper_save_config` | `{ config }` | Updated `PersistedClipperConfig`; validates extra Chromium extension IDs and persists default Web Clipper settings in `shell-state.json` |
| `clipper_preview_clip` | `{ request: { url, html?, title?, config? } }` | `{ ok, targetPath, title, markdown, warnings }`; fetches a URL (or uses provided HTML) and renders a dry-run Markdown clip preview via `brulion-clipper` without writing vault files |
| `github_get_config` | – | `{ hostKind, apiBaseUrl, owner, repo, branch, subdir, hasToken, autoPullOnOpen, commitAuthorName, commitAuthorEmail, lastSyncedAt, lastCommitSha }` (persisted GitHub/GitLab/Forgejo repo sync config; never returns the plaintext token) |
| `github_save_config` | `{ config: { hostKind, apiBaseUrl, owner, repo, branch, subdir, token?, clearToken?, autoPullOnOpen, commitAuthorName, commitAuthorEmail } }` | Updated `GitHubConfigDto`; validates host URL, owner/repo, branch, and subfolder, preserves saved token unless replaced or `clearToken: true`, and persists to `shell-state.json` (`0600` on Unix) |
| `github_test_connection` | `{ config? }` | `{ ok, message, defaultBranch, headSha }`; verifies repository access and branch reachability via `brulion-github` (`GitHubClient`, `GitLabClient`, or `ForgejoClient`) over `reqwest` |
| `github_sync_now` | `{ mode, commitMessage? }` (`mode`: `"pull" \| "push" \| "sync"`) | `{ ok, pulledFiles, pushedFiles, headSha, conflicts, message, proposalUrl? }`; runs real `brulion-github::RepoSync` against the active vault, updates last sync metadata, refreshes `AppBackend`, and emits `vault.changed` on `brulion:event` when vault files changed |
| `github_local_changes` | – | `{ hasPulled, headCommit, changes: [{ path, kind, proposed, diffPreview }] }`; inspects local uncommitted repository changes and diff previews without network calls |
| `github_commit_changes` | `{ args: { message, paths, propose, proposalTitle, proposalBody } }` | `GitHubSyncResultDto`; commits selected files directly or creates a Pull/Merge Request proposal via `brulion-github::RepoSync` |
| `github_clone_as_vault` | `{ args: { config, targetDir } }` | `{ ok, vaultPath, pulledFiles, headSha, message }`; clones a remote GitHub/GitLab/Forgejo repository into a new local notebook folder. The dialog opens it with `vault.open`, as any notebook |
| `caldav_get_config` | – | `{ enabled, serverUrl, username, hasPassword, emailAddresses, calendarUrl, taskListUrl, icsFeedUrls, syncTasksBidirectional, alarmsEnabled, extraAccounts, lastSyncedAt }` (persisted multi-account CalDAV & ICS config; never returns plaintext passwords) |
| `caldav_save_config` | `{ config: { enabled, serverUrl, username, password?, clearPassword?, emailAddresses?, calendarUrl, taskListUrl, icsFeedUrls, syncTasksBidirectional, alarmsEnabled?, extraAccounts? } }` | Updated `CalDavConfigDto`; validates all CalDAV account and ICS feed URLs, preserves saved passwords unless replaced or `clearPassword: true`, persists to `shell-state.json` (`0600` on Unix), updates local `CalendarStore` settings, and refreshes `VALARM` reminders |
| `caldav_test_connection` | `{ config? }` | `{ ok, message, calendars: [{ url, displayName, supportsEvents, supportsTasks }] }`; runs CalDAV discovery via `brulion_caldav::client::CalDavClient` over `reqwest` (supports testing primary or an extra account via `accountId`) |
| `caldav_sync_now` | – | `{ ok, eventsSynced, tasksPulled, tasksPushed, tasksSynced, failedSources, message }` (the interface words a finished sync from the counts — `tasksSynced` says that task sync was part of the run, even when both task counts are 0, and `failedSources` is the number of failed sources of a run with no connection error, 0 otherwise — in its own language and plural forms: `web/src/i18n/caldavSyncText.ts`; `message` is an English fallback, and the error text of a failed connection); syncs all enabled CalDAV accounts, ICS feeds, outbox event changes, and bidirectional VTODO tasks via `brulion-caldav` (`CalendarSync` + `TaskReconciler`), refreshing `AppBackend` and `VALARM` reminders |
| `caldav_list_events` | `{ fromDate, toDate }` (`"YYYY-MM-DD"`) | `{ events: [{ id, title, date, startTime?, endTime?, allDay, calendarName, location, description, calendarId, uid, instance?, endDate?, readOnly, recurring, recurrenceRule, reminderMinutes?, color, organizer?, attendees, myStatus?, isOrganizer }], calendars }`; expands cached CalDAV & ICS occurrences for `[fromDate, toDate]` via `brulion_caldav::events` |
| `caldav_create_event` | `{ event: { calendarId, title, date, endDate?, allDay?, startTime?, endTime?, location?, description?, recurrenceRule?, reminderMinutes?, invitees? } }` | `{ ok, synced, uid, calendarId, message }`; creates a new `VEVENT` via `brulion_caldav::eventchange`, queues it in `CalendarStore`, immediately pushes (`PUT`) when online, and refreshes `VALARM` reminders |
| `caldav_update_event` | `{ event: { calendarId, uid, instance?, title?, date?, endDate?, allDay?, startTime?, endTime?, location?, description?, recurrenceRule?, reminderMinutes?, invitees? } }` | `{ ok, synced, uid, calendarId, message }`; updates a `VEVENT` (entire series or single occurrence via `RECURRENCE-ID`), queues it in `CalendarStore`, pushes when online, and refreshes `VALARM` reminders |
| `caldav_delete_event` | `{ event: { calendarId, uid, instance? } }` | `{ ok, synced, uid, calendarId, message }`; deletes a `VEVENT` (`DELETE`) or excludes a single occurrence (`EXDATE` when `instance` is set), queues it in `CalendarStore`, pushes when online, and refreshes `VALARM` reminders |
| `caldav_rsvp_event` | `{ rsvp: { calendarId, uid, instance?, status } }` (`status`: `"accepted" \| "tentative" \| "declined"`) | `{ ok, synced, uid, calendarId, message }`; updates the account's `PARTSTAT` RSVP answer (whole series or single occurrence) via `brulion_caldav::eventedit` and pushes when online |
| `syncthing_get_config` | – | `{ apiUrl, folderId, hasApiKey, hasStignore }` (persisted Syncthing config with redacted API key plus whether `<vault>/.stignore` exists) |
| `syncthing_save_config` | `{ config: { apiUrl, apiKey?, clearApiKey?, folderId } }` | Updated `SyncthingConfigDto`; validates `apiUrl` (defaulting to `http://127.0.0.1:8384`), preserves saved API key unless replaced or `clearApiKey: true`, and persists to `shell-state.json` (`0600` on Unix) |
| `syncthing_status` | `{ config? }` | `{ ok, state, folderId, folderLabel, completionPercent, needFiles, globalFiles, needBytes, globalBytes, connectedDevices, errors, message }`; queries the local Syncthing REST API via `brulion_sync::syncthing::SyncthingClient` with automatic vault folder detection |
| `syncthing_write_stignore` | `{ overwrite }` | `{ written, path, alreadyExisted }`; writes Brulion's recommended `.stignore` template into `<vault>/.stignore` atomically (refusing to overwrite an existing file unless `overwrite: true`) |
| `schedule_list` | – | `{ rules, dueCount }`; lists persisted scheduled AI conversation rules with computed `nextRunAt` and `isDue` via `brulion-schedule` |
| `schedule_save` | `{ rule: { id?, name, enabled, prompt, kind, hour, minute, weekday, dayOfMonth, intervalMinutes, targetMode, targetPageTitle } }` | Saved `ScheduleRuleDto`; validates cadence via `brulion-schedule` and persists to `shell-state.json` (`0600` on Unix) |
| `schedule_delete` | `{ id }` | `{ ok }`; deletes a scheduled AI conversation rule and persists the updated state |
| `schedule_run_now` | `{ id }` | `{ ok, outputPagePath, replyPreview, message }`; invokes the configured real AI provider, writes a dated section into today's journal or the target page, refreshes `AppBackend`, and emits `vault.changed` on `brulion:event` |
| `schedule_check_due` | – | `{ dueIds, rules }`; evaluates all enabled scheduled AI rules via `brulion_schedule::Schedule::is_due` |
| `webhook_list` | – | `{ listenerEnabled, listenerRunning, listenPort, baseUrl, hooks }`; lists loopback listener status and webhook rules with masked token previews only (never returns raw tokens) |
| `webhook_save` | `{ input: { id?, name, enabled, prompt, targetMode, targetPageTitle, minIntervalSeconds, rotateToken? } }` | `{ rule, createdToken?, endpointUrl? }`; creates a webhook (`brulion_webhook::new_token`) or updates/rotates an existing one, persisting to `shell-state.json` (`0600` on Unix) and returning the raw token only on create or explicit rotation |
| `webhook_delete` | `{ id }` | `{ ok }`; deletes a webhook rule and clears its in-memory rate-limit state |
| `webhook_set_listener` | `{ enabled, port }` | Updated `WebhookListDto`; starts or stops the loopback-only (`127.0.0.1:<port>`) HTTP webhook listener (`POST /hooks/<token>`, enforcing constant-time token matching, `MAX_BODY_BYTES`, `Window`, and `RateLimit`) |
| `webhook_test_trigger` | `{ id, payload, contentType? }` | `{ ok, statusCode, outputPagePath, bodyKind, preview, message }`; runs the exact `brulion-webhook` `read_body`, `message`, `RateLimit`, and vault-write pipeline in-process, refreshing `AppBackend` and emitting `vault.changed` on success |
| `automation_rules_list` | – | `{ rules, backgroundLoopActive, lastScheduleCheckAt }`; lists reactive vault automation rules and 30s background schedule loop status |
| `automation_rules_save` | `{ rule }` | `VaultAutomationRuleDto`; creates or updates a reactive vault automation rule (note create/edit, tag add, task complete, app start) |
| `automation_rules_delete` | `{ id }` | `{ ok }`; deletes a reactive vault automation rule |
| `automation_rules_test_fire` | `{ id, sampleEvent? }` | `VaultRuleFireResultDto`; immediately evaluates and fires a reactive vault rule against a sample event |
| `automation_rules_dispatch_event` | `{ event }` | `VaultRuleFireResultDto[]`; dispatches a reactive vault lifecycle event to all matching enabled rules |
| `automation_uri_status` | – | `{ policy, hasKey, key, vaultPath }`; reports `brulion-automation` device policy (`ask \| key \| off`) and device-local notebook automation key |
| `automation_uri_set_policy` | `{ policy }` | Updated `AutomationUriStatusDto`; updates device-local `brulion://` URI policy via `brulion_automation::policy_from_name` |
| `automation_uri_key_action` | `{ action }` (`"create" \| "renew" \| "remove"`) | Updated `AutomationUriStatusDto`; manages the open notebook's device-local automation key via `brulion_automation::KeyStore` |
| `automation_uri_build` | `{ input }` | `{ uri, redactedUri }`; builds a properly encoded `brulion://` automation URI via `brulion_automation::build_uri` |
| `automation_uri_preview` | `{ uri }` | `AutomationUriPreviewDto`; parses, policy-checks, and previews a `brulion://` URI via `brulion_automation::plan` and `planned` without writing |
| `automation_uri_execute` | `{ uri, confirmed }` | `AutomationUriExecuteDto`; executes a planned `brulion://` URI via `brulion_automation::execute` and refreshes `AppBackend` |
| `ext_vm_list` | `{ locale? }` | `{ available, vmVersion, extensions: [{ id, name, description, builtin, enabled, permissions, path?, commands, views, errors, live?, ephemeral?, generation?, abiVersion?, sourceLang? }], activeVaultPath, pendingEphemeral? }`; loads or reloads compiled built-in WebAssembly plugins (`silownia`, `nawyki`, `fiszki`, `asystent`) plus special-folder WASM plugin notes (`Plugins/` / `Wtyczki/` / `Erweiterungen/`) in `brulion-wasm-plugins` (`wasmi`), and lists any staged privileged ephemeral plugins awaiting explicit UI approval. While App Lock is engaged this and every other `ext_vm_*` command runs nothing and is refused with an error that begins with `locked: ` |
| `ext_vm_render_view` | `{ extensionId, viewId?, locale?, theme?, params? }` | `{ extensionId, viewId, title, root, logs, elapsedMs, timer?, error? }`; renders a WASM plugin's live declarative view through `brulion_extensions::viewtree::parse_view` into a safe `ExtNodeDto` AST |
| `ext_vm_dispatch_action` | `{ extensionId, viewId?, actionId, payload?, formState? }` | `{ ok, view, toast?, toastTone?, mutatedPaths, openPage?, error? }`; dispatches an interactive view action inside `WasmEngine`, flushes `NotebookHost` vault writes, refreshes `AppBackend` and emits `vault.changed` when files changed, and returns the freshly re-rendered view |
| `ext_vm_run_command` | `{ extensionId, commandId, args?, page? }` | `{ ok, output, value, logs, toast?, toastTone?, openPage?, mutatedPaths, elapsedMs, question?, error? }`; executes a named WASM plugin command in the sandboxed runtime, refreshing `AppBackend` and emitting `vault.changed` if vault notes were mutated. `page` is `ctx.page`, the name of the page on screen. A `brulion.ai` of the call is answered by the provider of Settings → AI off the VM's thread (`src-tauri/src/extensions_ai.rs`), so this command, `ext_vm_dispatch_action` and `ext_vm_answer_question` come back only once the model has, up to 5 minutes an answer, while the VM serves other calls |
| `ext_vm_eval_console` | `{ code, extensionId?, allowWrite? }` | `{ ok, status, output, value, logs, elapsedMs, mutatedPaths, error? }`; compiles and evaluates a Blood Scratch / REPL snippet inside a sandboxed `wasmi` instance (`timeout_ms = 2000`, `64 MiB` memory, zero-WASI relinker gate, read-only by default; `allowWrite: true` grants `["write"]` only, never `ai`/`app`). Honestly returns `status: "blood_toolchain_unavailable"` on Android or when `blood` / `wasm-ld` is absent |
| `ext_vm_eval_macro` | `{ extensionId, macroName, arguments?, pagePath? }` | `{ ok, text, state, error? }`; evaluates an extension macro (`{{ext:id/name args}}`) inside the native WASM VM |
| `ext_vm_answer_question` | `{ callId, isWasm?, cancelled?, answer? }` | `ExtCommandResultDto`; resumes or cancels a suspended interactive extension prompt (`brulion.ask`, `choose`, `form`). One prompt waits at a time: a new one cancels the one before, and so does the main window when it loads its page again |
| `ext_vm_unload_live` | `{ id }` | `boolean`; takes an ephemeral plugin (active or pending approval) loaded for this run (`brulion-cli app load` / `plugin apply --app`) out again, unwinding its effects and timers so any shadowed page or built-in runs again. `false` when none was loaded or pending |
| `ext_vm_approve_ephemeral` | `{ id, expectedSha256 }` | `EphemeralApproveResultDto` (`{ ok, outcome: "ok" \| "changed" \| "not_found" \| "error", id, sha256?, generation?, message?, error? }`); Tauri WebView command ONLY (never exposed on IPC or any `GrantScope`, refused behind App Lock); verifies `expectedSha256` matches the in-memory staged ephemeral WASM digest fail-closed, swaps generation atomically with rollback, records `"load"` in `IpcShared`, pushes overlay, and never writes `.brulion/ext-approvals.json` |
| `ext_vm_reject_ephemeral` | `{ id }` | `boolean`; Tauri WebView command ONLY (never exposed on IPC, refused behind App Lock); discards a staged privileged ephemeral plugin without activating it |
| `ext_vm_export_ephemeral` | `{ id, outPath? }` | `EphemeralExportResultDto` (`{ ok, path, sha256, requiresApproval, error? }`); packs an active ephemeral session WASM plugin into a durable vault note under `Plugins/` (`Wtyczki/` / `Erweiterungen/` per UI language) using `pack_wasm_plugin_note`, never writing `.brulion/ext-approvals.json` (`requiresApproval: true`) |
| `ext_vm_blood_status` | – | `BloodToolchainStatusDto` (`{ available, platform, bloodPath?, bloodVersion?, wasmLdPath?, errorCode?, error? }`); probes external desktop `blood` + `wasm-ld` availability (honestly reporting `errorCode: "blood_toolchain_unavailable"` on Android or when missing) |
| `ext_vm_blood_scratch_reset` | – | `boolean`; clears accumulated Blood Scratch / REPL session definitions and removes its private owner-only (`0o700`) cache directory (refused behind App Lock) |
| `ext_vm_list_timers` | – | `{ timers: ExtRunningTimerDto[]; ended?: ExtTimerEndedDto[] }`; lists all persistent running extension timers across restarts |
| `ext_vm_stop_timer` | `{ id }` | `{ timers: ExtRunningTimerDto[]; ended?: ExtTimerEndedDto[] }`; stops a running extension timer by its UI id (`ext:<extensionId>` or `ext:<extensionId>:<timerId>`), removes persisted state, cancels any Android alarm, and emits `brulion://extension-timers` |
| `ext_vm_report_window` | `{ restricted, route? }` | a number: 0, nobody wants the view on screen, or one that asks for it. The main window says whether Restricted mode is on (at its start and when it is switched: until it has, no reaction of an extension runs) and, only while it is asked, which view it shows: `route` `{ view, path?, date?, extension?, name? }` by the names of docs/EXTENSIONS.md "Hooks" (`src-tauri/src/reactions.rs`, `web/src/shell/useExtensionReactions.ts`) |
| `ext_vm_exercises_search` | `{ query?, muscleGroup?, locale?, limit? }` | `{ total, locale, muscles, equipment, items }` when the built-in `silownia` extension is switched on (an error otherwise): the `gym.exercises` RPC's search (`brulion-app-shell`'s `search_gym_exercises`, the same as the browser build's) — offline, diacritic-folded, over the bundled Gym Log `exercises.json` catalog with localized Polish/English instructions; an absent locale is Polish; each item's `pictures` are its free-exercise-db start and end frames (`https://`, absent when none) |
| `mcp_supervisor_status` | – | `McpSupervisorStatusDto`; reports Remote MCP Server Supervisor (`brulion_app_services::mcpserver`) state, endpoint, read-only mode, failure backoff, and bounded log |
| `mcp_supervisor_configure` | `{ input }` | Updated `McpSupervisorStatusDto`; saves and applies Remote MCP Server settings (port, public URL, read-only, sign-in password) |
| `mcp_supervisor_restart` | – | Updated `McpSupervisorStatusDto`; restarts the Remote MCP Server and resets backoff |
| `mcp_supervisor_clear_log` | – | Updated `McpSupervisorStatusDto`; clears the bounded Remote MCP Server log buffer |
| `hook_server_status` | – | `HookServerStatusDto`; reports Chat Hooks Server (`brulion_app_services::hookserver`) state, listen scope (`local \| tailnet`), Tailscale DNS name, masked `BRULION_APP_HOOK_TOKEN`, and log |
| `hook_server_configure` | `{ input }` | Updated `HookServerStatusDto`; saves and applies Chat Hooks Server settings |
| `hook_server_restart` | – | Updated `HookServerStatusDto`; restarts the Chat Hooks Server |
| `hook_server_rotate_token` | – | Updated `HookServerStatusDto`; rotates `BRULION_APP_HOOK_TOKEN` and returns the fresh token once |
| `hook_server_clear_log` | – | Updated `HookServerStatusDto`; clears the bounded Chat Hooks Server log buffer |
| `code_projects_list` | – | `CodeProjectDto[]` (`{ id, name, rootPath, addedAt, isGitRepo, currentBranch, dirtyCount }`); lists persisted Code Mode local projects from `shell-state.json` with live Git branch and dirty counts |
| `code_projects_add` | `{ rootPath, name? }` | `CodeProjectDto`; validates that `rootPath` exists as a directory on disk, detects Git repository status, and persists the project entry in `shell-state.json` |
| `code_projects_remove` | `{ projectId }` | `{ ok }`; removes a project from the persisted Code Mode registry without deleting any files on disk |
| `code_git_status` | `{ projectId }` | `{ isGitRepo, branch, detached, initial, upstream, ahead, behind, staged, unstaged, untracked, branches, worktrees, recentCommits }`; runs `git` directly (never via a shell) and parses porcelain v2 status, branches, worktrees, and commit log via `brulion-gitcli` |
| `code_git_diff` | `{ projectId, filePath, staged }` | `{ filePath, staged, isBinary, hunks, rawDiff }`; runs `git diff [--cached] -- <filePath>` (or bounded 256 KiB untracked file preview) and parses unified diff hunks via `brulion_gitcli::parse_patch` |
| `code_git_stage` | `{ projectId, paths, unstage }` | Updated `GitStatusDto`; validates repository-relative paths (rejecting `..` and `.git`) and runs `git add --` or `git restore --staged --` (falling back to `git rm --cached --` on unborn HEAD) |
| `code_git_discard` | `{ projectId, paths }` | `{ ok }`; validates repository-relative paths and discards unstaged working-tree edits via `git checkout --` |
| `code_git_commit` | `{ projectId, message }` | `{ ok, commitSha, summary }`; runs `git commit -m <message>` directly and returns the resulting HEAD SHA and commit subject |
| `code_git_switch_branch` | `{ projectId, branch, create }` | `{ ok, branch }`; validates branch name with `brulion_gitcli::is_valid_branch_name` and runs `git checkout [-b] <branch>` |
| `code_git_checkpoint` | `{ projectId, action?, label?, stashRef? }` (`action`: `"create" \| "list" \| "apply"`) | `{ ok, checkpoints, message }`; creates, lists, or applies Git stash checkpoints (`git stash push --include-untracked` / `list` / `apply`) parsed via `brulion_gitcli::parse_stashes` |
| `code_files_list` | `{ projectId, query?, limit? }` | `{ files, totalCount, truncated }`; indexes workspace files via `brulion-codefiles` (`FileIndex`, skipping `.git` / `node_modules` / `target`) and ranks `@file` fuzzy autocomplete matches |
| `code_file_read` | `{ projectId, relativePath }` | `{ relativePath, content, lineCount, language, truncated }`; canonicalizes `relativePath` strictly inside the project root and reads bounded UTF-8 source text (max 512 KiB) via `brulion-codefiles` |
| `code_terminal_exec` | `{ projectId, command, cols?, rows? }` | `{ exitCode, outputLines, cwd, durationMs, truncated }`; runs a command in the registered project directory with a 30s timeout and 512 KiB output cap, decoding ANSI/VT output cleanly via `brulion_term::Terminal` |
| `acp_discover_agents` | – | `{ agents: [{ id, name, command, args, installed, resolvedPath?, protocol, note? }], activeSession? }`; probes `PATH` and standard install locations for local ACP coding agents (Claude Code, Codex, Gemini CLI, OpenCode, Antigravity, plus saved custom binaries) |
| `acp_agents_manage` | `{ action, id?, name?, command?, args? }` (`action`: `"list" \| "add" \| "remove"`) | `{ agents, customAgents: [{ id, name, command, args }], message? }`; lists, validates and persists, or removes custom ACP agent binaries in `shell-state.json` (protecting built-in agent IDs) |
| `acp_session_start` | `{ agentId, workingDir, customCommand?, customArgs?, targetDeviceId?, notesAccess?, resumeSessionId?, project?, branch? }` | `{ sessionId, agentId, workingDir, capabilities, status, notesAccess, targetDeviceId?, targetDeviceName? }`; spawns the local ACP agent subprocess over stdio (`brulion-acp::Client`) or opens a remote HTTPS stream, attaches `brulion-cli mcp --vault` strictly when `notesAccess: true`, performs `initialize` + `session/new` (or `session/resume`/`session/load`), and streams live `brulion://acp-event` events |
| `acp_session_send` | `{ sessionId, prompt, mode? }` | `{ ok, turnId }`; dispatches a live ACP user prompt turn to the active session |
| `acp_session_set_option` | `{ sessionId, optionId, value }` | `{ ok, sessionInfo? }`; applies a live ACP session configuration option (model, mode, reasoning effort, or boolean flag) and returns the latest `AcpSessionInfoDto` snapshot |
| `acp_session_queue` | `{ sessionId, prompt, steer? }` | `{ ok, queuedPrompts, queueHeld, status }`; queues a follow-up prompt (`steer: false`) or cancels the active turn and steers immediately (`steer: true`) in an active ACP session |
| `acp_session_resume_queue` | `{ sessionId }` | `{ ok, queuedPrompts, queueHeld, status }`; releases a held prompt queue and starts the next queued prompt if the session is idle |
| `acp_session_respond_permission` | `{ sessionId, requestId, approved, optionId? }` | `{ ok }`; answers a pending ACP tool-approval request (`allow` / `reject`) |
| `acp_session_cancel` | `{ sessionId }` | `{ ok }`; sends `session/cancel` to abort an in-flight ACP turn without terminating the session |
| `acp_session_stop` | `{ sessionId }` | `{ ok }`; cancels and cleanly terminates the ACP child process and discards any ephemeral secret drops owned by that session |
| `acp_session_poll` | `{ sessionId }` | `{ sessionId, acpSessionId?, agentId, agentName, workingDir, status, notesAccess, capabilities, messages, pendingApprovals, events, sessionInfo?, activity?, queuedPrompts?, queueHeld, error? }`; returns buffered turn chunks, pending tool approvals, queue/config state, and session state |
| `agent_usage_summary` | `{ days? }` | `{ days, pricesAsOf, inputTokens, outputTokens, cachedTokens, cacheReadTokens, cacheWriteTokens, reasoningTokens, totalTokens, requests, estimatedCostUsd, costKnown, providers, models, daily }`; scans local Claude Code & Codex session logs via `brulion-agentusage` and computes API-equivalent USD costs via `brulion_agentusage::prices` |
| `agent_limits_status` | – | `{ accounts: [{ provider, accountLabel, plan, signedIn, status, windows: [{ id, label, kind, usedPercent, level, resetsAt?, resetsAtMs? }] }] }`; inspects local Claude Code / Codex sign-in files and fetches subscription quota windows via `brulion-agentlimits` |
| `secret_drop_create` | `{ owner, label, secretValue, lifetimeSeconds? }` | `{ id, owner, label, filePath, createdAtMs, expiresAtMs, maskedPreview }`; writes an owner-only (`0600` on Unix) ephemeral secret file via `brulion_secretdrop::SecretDrop` capped at `MAX_LIFETIME_MS` without persisting or returning `secretValue`; the file is deleted when its time is up (a thread that lives while a secret does) and at the latest when the app ends (`RunEvent::Exit`) |
| `secret_drop_list_or_discard` | `{ action, owner? }` (`action`: `"list" \| "discard" \| "discardAll"`) | `{ drops, discardedCount }`; sweeps expired secret files via `SecretDrop::tick`, lists active metadata only, or discards drops immediately |
| `acp_devices_manage` | `{ action, offerOrUrl?, deviceId?, name? }` (`action`: `"status" \| "pair" \| "remove" \| "inspectOffer"`) | `{ ok, action, tailscale, devices, notebookOffers, inspectedOffer?, message? }`; inspects Tailscale status via `brulion-tailscale`, evaluates trust plans for `brulion://` / tailnet / `HostOffer` remote hosts via `brulion-acp`, and persists masked remote device pairings in `shell-state.json` (`0600` on Unix) |
| `acp_share_status` | `{ probeTailscale? }` | `AcpShareStatusDto`; inspects GUI Host Sharing (`acpShare`) state, LAN/Tailscale HTTP URLs, active pairing code/QR SVG, and paired clients with scopes (fresh unenabled profiles skip host `tailscaled` probing unless `probeTailscale: true` is passed on explicit user request and probing is not blocked by env) |
| `acp_share_configure` | `{ port?, useTailscale?, trustTailnet? }` | Updated `AcpShareStatusDto`; persists GUI Host Sharing (`acpShare`) preferences into `shell-state.json` without starting or stopping the sharing process |
| `acp_share_start` | `{ port?, useTailscale?, trustTailnet? }` | Updated `AcpShareStatusDto`; starts sharing local ACP agents (`brulion-cli acp serve` when present + vault `.brulion/config.json` host offer publication): every installed one, built in or the user's own, through `<app data>/agent-share/agents.json`, which `acp_agents_manage`, `acp_discover_agents` and a device's `chatPartners` write again (with the offer) when the agents changed; with a scoped `GrantScope::Share` token passed via `BRULION_APP_SOCKET` and `BRULION_APP_SHARE_TOKEN` (control Unix socket path on Unix; on Windows, `tcp://127.0.0.1:<port>` served by `LoopbackShareControl` only while a grant is held) |
| `acp_share_stop` | – | Updated `AcpShareStatusDto`; stops host sharing, deletes `<app data>/agent-share/agents.json` and removes this host's offer from the vault |
| `acp_share_create_pairing_code` | – | Updated `AcpShareStatusDto`; generates a 10-minute 8-character pairing code, `brulion://pair` URI, and QR SVG via `brulion-qr` |
| `acp_share_revoke_device` | `{ deviceId }` | Updated `AcpShareStatusDto`; revokes a paired client device's access |
| `acp_share_update_scopes` | `{ deviceId, scopes }` | Updated `AcpShareStatusDto`; updates granted scopes (`notes`, `code`, `agents`) for a paired client device |
| `acp_thread_session` | `{ threadId, project?, mode?, model?, sync? }` | `AcpThreadSessionDto` (`{ linked, sessionId?, path?, threadId?, agentId?, agentName?, status?, streamingText?, streamingThoughts?, pendingApprovals, activity?, error?, notesAccess?, workingDir?, worktreePath?, branch?, acpSessionId?, sessionInfo?, queuedPrompts?, queueHeld }`); resolves a local Agents thread's linked (or project-matching) live ACP session and optionally flushes completed turns and `acpSessionId` into the thread |
| `acp_thread_send` | `{ threadId?, prompt, project?, mode?, model?, agentId?, notesAccess?, envMode?, baseBranch?, targetDeviceId?, deliveryMode?, autoStart?, sessionOptions? }` | `AcpThreadSendResultDto` (`{ routed, sessionId?, path?, threadId?, agentId?, agentName?, status?, notesAccess?, workingDir?, worktreePath?, branch?, envMode?, acpSessionId?, queued, queuedPrompts?, sessionInfo?, needsAcpSetup, setupReason?, deliveryId? }`; `deliveryId`: the agent runs on a paired computer, ask `acp_message_delivery`); ACP-first thread auto-orchestrator that routes, queues/steers, hands off on agent/Notes-access changes, or automatically provisions worktrees/scratch/vault folders and spawns/resumes an ACP session with strict Notes MCP isolation |
| `acp_message_delivery` | `{ deliveryId }` | `AcpDeliveryDto` (`{ givenBack, reason?, order }`); waits until it is known what became of a message for an agent of a paired computer: the computer has it (or may have it: its thread says so), or it is offered back with the `reason` in the user's language; several by `order` |
| `acp_message_take_back` | `{ deliveryId }` | `boolean`; the window takes the message offered back: it leaves its thread, and the window puts it into its field. `false`: another call took it, its notebook is not open, or ten seconds have passed (the window was closed or loaded anew) — the thread keeps it, with the reason under it |
| `acp_thread_set_notes_access` | `{ threadId, notesAccess }` | `AcpThreadNotesAccessDto` (`{ ok, threadId, notesAccess, sessionId?, restarted }`); toggles vault Notes MCP access on a thread, persisting `notesAccess` and cleanly restarting any idle linked ACP session with conversation handoff context (refusing while a turn is running) |
| `acp_thread_delegate` | `{ parentThreadId, fromMessageId?, targetAgentId, prompt, notesAccess?, envMode?, baseBranch?, targetDeviceId? }` | `AcpThreadSendResultDto`; creates a linked child thread (`parentThreadId`, `forkFromMessageId`, `branchLabel`) delegated to `targetAgentId`, inheriting the parent workspace (`envMode: "same"`) or creating a fresh isolated git worktree (`envMode: "worktree"`), sends delegation context + `prompt`, and streams turns back into the child thread (`deliveryId` as `acp_thread_send`'s) |
| `acp_remote_overview` | `{ watchDeviceId?, watchPath? }` | `RemoteOverviewDto`; queries all paired remote computers in parallel (`GET /acp/v1/info`, `GET /acp/v1/chats`, `GET /acp/v1/projects`) to list their online status, live & recent threads, partners, and Code mode projects; caches live snapshots atomically (`0o600`) under `<app_data>/remote-threads-cache.json` and hydrates unreachable hosts (or closed desktop apps) with `cached: true` and `lastSyncedAt` |
| `acp_remote_thread_read` | `{ deviceId, path, since?, waitSecs?, includePage? }` | `RemoteThreadSnapshotDto`; fetches live thread detail (with optional long-poll `since`/`waitSecs`) and optionally reads & parses its full Markdown transcript (`GET /acp/v1/chats/page`, including `?device=<id>` relay for published phones) via `brulion-chat`, persisting snapshots into `<app_data>/remote-threads-cache.json` and falling back to the device-local cache (`cached: true`, `lastSyncedAt`) when offline; each message comes as `{ id, role, text, timestamp, pictures? }` — `pictures: [{ path, name }]` are the pictures sent with it (their lines taken out of `text`), shown by `acp_remote_thread_picture` |
| `acp_remote_thread_send` | `{ deviceId, path, text, mode?, pictures?, id? }` | `RemoteActionResultDto`; sends, queues (`"queue"`), or steers (`"steer"`) a message into a remote thread (`POST /acp/v1/chats/send`). `pictures`: `[{ name, data }]` (base64) — PNG, JPEG, WebP or GIF by their bytes, 8 at most, 4 MiB each, 8 MiB in all, checked before they leave as the host checks them (`brulion_acp::remote_pictures_from_json`); a message of pictures alone is one. Refused pictures — here, by the host (`bad_pictures`, 413) or for a device that publishes through a host — fail with an error that starts with `bad_pictures:`, which the composer says in the user's language. Any other error is for the user, in their language (`send_failure.rs`). `id`: the message's own (8 to 64 letters, digits, `-`, `_`); sent again under the same one, as the composer does with an unchanged message whose answer it did not get, it arrives once (docs/CLI.md, chats/send) |
| `acp_remote_thread_picture` | `{ deviceId, picturePath }` | `RemotePictureDto { path, mimeType, data }` (base64); reads a picture sent with a message of a remote thread (`GET /acp/v1/chats/picture?name=`): `picturePath` is one of the message's `pictures[].path` (`brulion_acp::is_chat_picture_path` — nothing else is asked for), and the answer is taken only when its bytes are a PNG, JPEG, WebP or GIF |
| `acp_remote_thread_start` | `{ deviceId, text, project?, partner?, worktree?, branch?, createWorktree?, id? }` | `RemoteStartResultDto`; starts a new Notes or Code project thread on a remote computer (`POST /acp/v1/chats/start`), optionally creating a git worktree first (`POST /acp/v1/projects/<id>/worktrees`). `id` and the errors as `acp_remote_thread_send`'s: started again under the same `id`, there is one thread, in one worktree |
| `acp_remote_thread_stop` | `{ deviceId, path }` | `RemoteActionResultDto`; cancels an in-flight turn on a remote thread (`POST /acp/v1/chats/stop`) |
| `acp_remote_thread_answer` | `{ deviceId, path, option }` | `RemoteActionResultDto`; answers a pending approval or question on a remote thread (`POST /acp/v1/chats/answer`) |
| `acp_remote_thread_option` | `{ deviceId, path, option, value }` | `RemoteActionResultDto`; updates a live agent option (model, mode, reasoning effort, …) on a remote thread (`POST /acp/v1/chats/option`) |
| `acp_remote_thread_resume` | `{ deviceId, path }` | `RemoteActionResultDto`; resumes held queued messages on a remote thread (`POST /acp/v1/chats/resume`) |
| `acp_remote_thread_delete` | `{ deviceId, path }` | `RemoteActionResultDto`; deletes a thread on a paired host or published device (`POST /acp/v1/chats/delete`), stopping any linked live ACP session there and removing it from the local offline cache |
| `acp_remote_thread_rename` | `{ deviceId, path, title }` | `RemoteActionResultDto`; renames a thread on a paired host or published device (`POST /acp/v1/chats/rename`) and updates the title in the local offline cache |
| `acp_remote_project_branches` | `{ deviceId, project }` | `RemoteBranchesResultDto`; lists git branches of a project on a paired remote computer (`GET /acp/v1/projects/<id>/branches`) |
| `acp_remote_project_changes` | `{ deviceId, project, worktree? }` | `RemoteProjectChangesDto`; lists uncommitted git file changes of a remote project or worktree (`GET /acp/v1/projects/<id>/changes`) |
| `acp_remote_terminal_open` | `{ deviceId, project, worktree?, thread?, cols?, rows?, title? }` | `RemoteTerminalSnapshotDto`; opens an interactive remote PTY shell on a paired host (`POST /acp/v1/projects/<id>/terminals`), feeds its long-polled output (`GET /acp/v1/terminals/<t>/output`) into `brulion-term`, and emits `brulion://remote-terminal-output` snapshots (desktop & Android) |
| `acp_remote_terminal_input` | `{ sessionId, data?, keyName?, modifiers?, isPaste? }` | `{ ok }`; encodes keystrokes (including Polish AltGr diacritics), bracketed paste, or raw UTF-8 text via `brulion-term` and sends base64 chunks in FIFO order to `POST /acp/v1/terminals/<t>/input` |
| `acp_remote_terminal_resize` | `{ sessionId, cols, rows }` | `RemoteTerminalSnapshotDto`; resizes the local `brulion-term` grid and notifies the host (`POST /acp/v1/terminals/<t>/resize`) |
| `acp_remote_terminal_snapshot` | `{ sessionId }` | `RemoteTerminalSnapshotDto`; returns the current styled screen/scrollback snapshot, connection state, and exit status of a remote PTY session |
| `acp_remote_terminal_close` | `{ sessionId }` | `{ ok }`; stops polling/writing and hangs up on the host terminal (`DELETE /acp/v1/terminals/<t>`) |
| `acp_device_publish_status` | – | `DevicePublishStatusDto` (`{ enabled, kind, links: [{ deviceId, name, state, watched, lastPublished?, error? }] }`); whether this device publishes its own threads to the hosts it is paired with — a phone always, a computer only with `BRULION_DEVICE_PUBLISH=1` — and how that goes per paired host (`state`: `connecting`, `publishing`, `oldHost`, `unpaired`, `offline`): `POST /acp/v1/devices/publish`, the long poll `GET /acp/v1/devices/inbox?wait=` and `POST /acp/v1/devices/done` run in the background for as long as the app does (`remote_threads::start_device_publisher`). The devices that publish through a host are listed by `acp_remote_overview` after that host (`GET /acp/v1/devices`, `GET /acp/v1/chats?device=<id>`; also those of this app's own `acp serve`) with `viaDeviceId`, `viaName`, `kind`, `connection`, `lastSeen`, `canSteer`, `canStart` and the `deviceId` `<host>~<device>` (`self~<device>` through this app's own server), which every `acp_remote_thread_*` command takes: the host relays the request to that device (`device=<id>`; docs/CODE.md "Threads a phone publishes") |
| `pdf_inspect` | `{ relativePath }` | `{ path, sizeBytes, outline: [{ title, level, page, top }], annotations: [{ page, index, kind, text, author, left, top, width, height }] }`; reads a path-validated vault PDF via `brulion-pdfoutline` |
| `pdf_add_annotation` | `{ relativePath, page, text, author? }` | `{ ok, annotationsCount }`; appends a real incremental PDF note annotation via `brulion-pdfoutline`, atomically writes the PDF, refreshes `AppBackend`, and emits `vault.changed` |
| `media_inspect` | `{ relativePath, fragment? }` | `{ path, kind, startSeconds?, endSeconds?, formattedTime, markdownSnippet, existingTranscript? }`; parses `#t=` time fragments via `brulion-media`, formats canonical timestamps and Markdown embeds, and locates any paired transcript in the vault |
| `media_save_transcript` | `{ relativePath, pageId, transcriptText, timestampSeconds? }` | `{ ok, pageId }`; inserts a formatted transcript block under the recording embed in `pageId` via `brulion-media::transcript`, writes through `Vault`, refreshes `AppBackend`, and emits `vault.changed` |
| `webpicture_download` | `{ url, targetName?, insertIntoPageId? }` | `{ ok, savedPath, sizeBytes, mimeType, markdownEmbed }`; validates URLs via `brulion-webpicture` (blocking private/loopback/SSRF hosts and unsafe redirects), enforces size & image signature checks, saves to `assets/`, optionally appends embed to `insertIntoPageId`, refreshes `AppBackend`, and emits `vault.changed` |
| `docscan_to_pdf` | `{ sourceImagePaths, outputName?, insertIntoPageId? }` | `{ ok, savedPath, pageCount, sizeBytes, markdownEmbed }`; reads JPEG scan pages, verifies dimensions via `brulion-docscan::jpeg_info`, builds a multi-page PDF via `brulion-docscan::scan_pdf` into `assets/`, optionally links in `insertIntoPageId`, refreshes `AppBackend`, and emits `vault.changed` |
| `semantic_status` | – | `{ indexedNotes, indexedChunks, lastIndexedAt?, vectorDim, available }`; inspects the active vault's local `brulion-semantic` vector index under the notebook's `.brulion/state/` (this host's own files, read by the notebook's path; not in the device state folder of "Device state") |
| `semantic_reindex` | – | `{ ok, indexedNotes, indexedChunks, elapsedMs }`; chunks non-encrypted Markdown notes via `brulion-semantic::chunk_note`, builds normalized local bag-of-n-grams/TF-IDF embeddings (or optional OpenAI-compatible embeddings when configured), and persists `VectorIndex` under the notebook's `.brulion/state/` |
| `semantic_search` | `{ query, limit? }` | `{ query, hits: [{ pageId, path, title, snippet, score, semanticScore, lexicalScore }], indexedChunks }`; fuses local `brulion-semantic::VectorIndex` cosine similarity hits (calibrated PL↔EN E5 GGUF or fallback) with `brulion-index` BM25+ lexical hits via `brulion-semantic::fusion::hybrid_search` |
| `semantic_models_status` | – | `SemanticModelsStatusDto`; lists `brulion-semantic` E5 GGUF models, download status, runtime availability, and PL↔EN calibration state |
| `semantic_model_download` | `{ modelId? }` | `LocalModelProgressDto`; downloads or resumes the SHA-256-verified `multilingual-e5-small-q8_0.gguf` embedding model |
| `semantic_model_pause` | `{ modelId? }` | `bool`; pauses an active semantic embedding model download |
| `semantic_model_delete` | `{ modelId? }` | `bool`; deletes a downloaded semantic embedding model |
| `speech_models_status` | – | `SpeechModelsStatusDto`; lists `brulion-speech` Whisper GGUF models (`whisper-base`, `whisper-small`, `whisper-large-v3-turbo`), supported languages, and `whisper-cli` runtime availability |
| `speech_model_download` | `{ modelId }` | `LocalModelProgressDto`; downloads or resumes a SHA-256-verified Whisper GGUF model |
| `speech_model_pause` | `{ modelId }` | `bool`; pauses an active Whisper model download |
| `speech_model_delete` | `{ modelId }` | `bool`; deletes a downloaded Whisper model |
| `speech_transcribe_file` | `{ path, language?, modelId?, saveToNote? }` | `SpeechTranscribeResultDto`; transcribes a vault audio/video attachment via `whisper-cli` + `brulion-speech::spoken_segments` (emitting `brulion://speech-progress`) and optionally saves timestamped `#t=` transcript via `brulion-media::transcript` |
| `speech_dictation_start` | `{ language?, modelId?, sampleRate? }` | `DictationSessionStartDto`; opens a live dictation session backed by `brulion-speech::LiveWindows` |
| `speech_dictation_push_pcm` | `{ sessionId, pcmF32B64 }` | `DictationUpdateDto`; feeds mono f32 PCM audio into `LiveWindows`, runs sliding-window Whisper inference when due, and emits `brulion://dictation-update` |
| `speech_dictation_stop` | `{ sessionId }` | `DictationUpdateDto`; finalizes and closes an active live dictation session |
| `reminders_status` | – | `{ backend, canShow, remindersEnabled, snoozeMinutes, alarmRingMinutes, notifyMissed, backgroundCheckMinutes, reminderSound, alarmSound, offeredSoundModes, supportsSoundFiles, themeSounds, hasSystemSoundPicker, hasSystemSoundSettings, upcomingCount, ringingCount, nextFireAt?, upcoming, missed }`; live reminder scheduler and platform notification status (`brulion-reminders` + `brulion-app-notify`) |
| `reminders_preview_sound` | `{ kind, sound? }` (`kind`: `"reminder" \| "alarm"`) | `{ ok, message }`; plays a short desktop/platform sound preview for reminders or alarms via `DesktopNotifier::preview_sound` |
| `reminders_send_test` | `{ alarm? }` | `{ ok, backend, message }`; dispatches an immediate test reminder or test alarm through the active OS notification backend (D-Bus on Linux, WinRT Toast XML on Windows, UserNotifications on macOS, or Android notification) |
| `reminders_dismiss_missed` | `{ id? }` | Updated `RemindersStatusDto`; dismisses one missed reminder by `id` or clears all missed reminders when `id` is omitted and flushes the device-local `LocalStore` |
| `reminders_android_caldav_alarms` | – | `AndroidReminder[]`; the alarms (`VALARM`) of the open notebook's cached CalDAV calendars and ICS subscriptions ringing in the next 90 days, for the Android scheduler (`path` is `calendar:<day>`); empty while reminders are off, for calendars whose alarms are off and with no notebook open. The page joins them to the notes' reminders in `schedule_reminders`; a test reminder sent on Android keeps them in the set too |
| `diag_get_logs` | `{ request?: { category?, minLevel?, search?, includeEarlier?, limit? } }` | `{ entries, problemCount, totalCount, hasEarlier, detailed, logDir, categories }`; returns filtered, secret-redacted diagnostic event log entries via `brulion-log` and `brulion-app-diag` |
| `diag_set_detailed` | `{ enabled }` | Updated `DiagLogsSnapshotDto`; toggles `Verbosity::Detailed` (3 MiB file cap) vs `Normal` (1 MiB) and persists `detailedLog` in `shell-state.json` |
| `diag_clear_logs` | – | Updated `DiagLogsSnapshotDto`; clears the ring buffer and rotating log files via `Logger::clear` |
| `diag_export_logs` | `{ request?: { destinationPath?, forClipboard? } }` | `{ ok, text, fileName, savedPath?, truncated }`; formats the full redacted event log with `brulion_app_diag::export::export_header` and optionally writes it to disk |
| `diag_log_event` | `{ request: { category, level, message } }` | `null`; records a structured frontend diagnostic entry into the redacted `brulion-log` ring and file sink |
| `desktop_get_settings` | – | `DesktopSettingsDto` (`startAtLogin`, `closeToTray`, `trayClick`, `globalCaptureShortcut`, `shortcutRegistered`, `shortcutError?`, `remoteControl`, `checkUpdates`, `dismissedUpdateVersion`, `detailedLog`, `onboardingCompleted`, `trayLanguage`, `appVersion`, `sourceUrl`, `licenseUrl`, `defaultShortcut`); `checkUpdates` is always `false` in a build compiled with `BRULION_UPDATE_CHECK=0` (see `app_check_update`), so no start of the app probes for an update |
| `desktop_save_settings` | `{ patch }` | Updated `DesktopSettingsDto`; atomically persists desktop settings and applies OS autostart, global Quick Capture shortcut, tray click action & locale, IPC remote control, and detailed logging |
| `desktop_take_pending_deep_links` | – | `DeepLinkAction[]`; drains the `brulion://` links the shell keeps. It keeps every link it emits (a page that is not listening yet, or has no notebook open, takes it later), numbered by `seq`; the page takes them when a notebook opens and after each link it acted on, and acts on a number once |
| `desktop_open_page_window` | `{ pageId, title? }` | Window label `string`; opens or focuses a dedicated OS `WebviewWindow` (`page-*`) showing `pageId` |
| `desktop_open_quick_capture` | `{ initialText? }` | `null`; opens or focuses the always-on-top floating `quick-capture` OS window on desktop |
| `desktop_open_tray_calendar` | – | `null`; opens or toggles the compact `tray-calendar` OS popup window from the desktop system tray |
| `desktop_return_to_main` | `{ pageId?, closeWindowLabel? }` | `null`; reveals the `main` window, optionally navigates to `pageId`, and closes the auxiliary OS window |
| `app_check_update` | – | `{ currentVersion, latestVersion, updateAvailable, releaseUrl, dismissedVersion, checkedAt, error? }`; checks GitHub Releases via `brulion-appupdate::UpdateChecker` without cookies or telemetry. A build compiled with `BRULION_UPDATE_CHECK=0` (also `false`, `off` or `no`, any case; read by `option_env!` in `src-tauri/src/platform_desktop.rs`, and `src-tauri/build.rs` rebuilds when it changes) has no update check: store builds set it (F-Droid and Flathub recipes, and every Google Play build — `scripts/tauri-android-build.sh` exports it whenever `BRULION_ANDROID_PLAY=1`), and the command then answers at once with no network call: `updateAvailable: false`, empty `latestVersion`, `releaseUrl` and `checkedAt`, and `error` saying the store updates the app. Unset, empty or `1` keeps the check |
| `app_dismiss_update` | `{ version }` | Updated `DesktopSettingsDto`; remembers `dismissedUpdateVersion` in `shell-state.json` |
| `ipc_get_status` | – | `{ enabled, running, startedByFlag, instanceKey, socketPath, platform, protocolVersion, error? }`; reports `brulion-ipc` GUI↔CLI server status (Unix domain control socket on Linux/macOS; on Windows, general remote control listens on named pipe `\\.\pipe\brulion-<hash>-control` via `WindowsPipeControl`, while scoped agent-sharing grants also open `tcp://127.0.0.1:<port>` via `LoopbackShareControl` while held) |
| `ipc_set_enabled` | `{ enabled }` | Updated `IpcStatusDto`; starts or stops the `brulion-ipc` remote-control server and persists `remoteControl` |
| `ipc_ui_reply` | `{ reply: { reqId, ok, result, errorCode?, errorMessage?, errorDetails? } }` | `null`; the window's answer to a `brulion://ipc-ui-request`, which the control socket's loop passes on to the waiting `brulion-cli app ...` client (the error's code, message and details are the control protocol's) |
| `ipc_report_ui_state` | `{ state: { destination, pageId, pageTitle, focused } }` | `null`; updates the live UI state snapshot served by `brulion-ipc` `state` requests |
| `ipc_take_pending_actions` | – | `IpcActionPayload[]`; drains the control socket's `open` and `navigate` the shell keeps. It keeps every one it emits on `brulion://ipc-action` (at most 32, the oldest dropped first), numbered by `seq` (1, 2, …), because an event emitted before the page listens is lost while the client was already answered `ok` (`brulion-cli app open …` right after the app started); the page takes them when a notebook opens and after each such action it acted on, and acts on a number once |
| `webview_recovery_take` | – | `{ reason: "crashed" \| "memory", times } \| null`; what the page tells the user after the shell loaded it again because the process that draws it had ended (`src-tauri/src/webview_recovery.rs`, "When the page's process ends" below); asked for by the page when it starts and given once |
| `clipboard_copy_secret` | `{ text }` | `null`; copies a secret (a recovery key, a token, a link or a code that lets somebody in) with the platform's word that it is one, so that clipboard managers do not keep it (`src-tauri/src/secret_clipboard.rs`): the `x-kde-passwordManagerHint` target on Linux (through GTK's own clipboard), the pasteboard's concealed type on macOS, `ExcludeClipboardContentFromMonitorProcessing` on Windows. Desktop only — on Android the page uses the plugin's `copy_sensitive_clipboard`; the page's `copySecret` (`web/src/shell/copySecret.ts`) picks the right one and falls back to an ordinary copy |
| `vault_copy_image` | `{ relPath, fallbackPngBase64? }` | `VaultImageCopyResult` (`{ ok, status, path, needsFallbackPng, error? }`); validates `relPath` strictly inside the active vault (rejecting `..`, symlinks escaping the vault, hidden `.brulion/`/`.git/` paths, and non-image extensions) and copies the image to the system clipboard (`src-tauri/src/image_actions.rs`): GTK3 `Pixbuf` with EXIF orientation on Linux, `arboard` RGBA8 on macOS/Windows, and `BrulionFileProvider` `ClipData` URI via `brulion-android::copy_image_clipboard` on Android; returns `needsFallbackPng: true` when a format needs WebView `<canvas>` PNG rasterization |
| `vault_share_image` | `{ relPath, title?, chooserTitle? }` | `VaultImageShareResult` (`{ ok, status, path, error? }`); validates `relPath` strictly inside the active vault and opens Android's native `ACTION_SEND` Sharesheet with thumbnail preview (`brulion-android::share_file`); returns `status: "unsupported"` on desktop |
| `vault_save_image_copy` | `{ relPath, dialogTitle? }` | `VaultImageSaveResult` (`{ ok, cancelled, savedPath?, error? }`); validates `relPath` strictly inside the active vault, opens the desktop Save As dialog (`tauri-plugin-dialog`), and writes a lossless byte-for-byte copy of the image |
| `vault_reveal_image` | `{ relPath }` | `bool`; validates `relPath` strictly inside the active vault and reveals the image file in the desktop OS file manager (`tauri-plugin-opener` `reveal_item_in_dir`) |
| `vault_reveal_path` | `{ relPath }` | `bool`; checks App Lock first (`EACCES: app is locked`), validates `relPath` strictly inside the active vault (`""` allowed for notebook root; rejects NUL, backslashes, absolute paths, raw/percent-decoded `..`, hidden `.brulion/`/`.git/`/`.trash/` paths, and symlink escapes), and reveals a file (`reveal_item_in_dir`) or opens a folder (`open_path`) in the desktop OS file manager; returns an explicit `unsupported:` error on mobile (`src-tauri/src/vault_os_actions.rs`) |
| `vault_open_external_file` | `{ relPath }` | `bool`; same App Lock and vault-jail checks as `vault_reveal_path` (disallows `""` and directories with `EISDIR:`), launching the regular file with the OS default application (`tauri_plugin_opener::open_path` on Windows, direct `open` on macOS, direct `xdg-open` on Unix — zero shell); returns an explicit `unsupported:` error on mobile |
| `code_pty_spawn` | `{ projectId, shell?, command?, cols?, rows?, title? }` | `PtySessionInfoDto`; spawns a persistent interactive PTY terminal session backed by `brulion-term` + `brulion-app-terminal::shell` |
| `code_pty_input` | `{ sessionId, data?, keyName?, modifiers?, isPaste? }` | `{ ok }`; forwards raw text, bracketed paste, or xterm-encoded keys (`brulion-term::keys::encode_key`) into a running PTY session |
| `code_pty_resize` | `{ sessionId, cols, rows }` | `PtyScreenSnapshotDto`; resizes both the `brulion-term::Terminal` grid and the OS PTY (`TIOCSWINSZ` + `SIGWINCH`) |
| `code_pty_snapshot` | `{ sessionId }` | `PtyScreenSnapshotDto`; returns current scrollback + screen ANSI styled spans, cursor state, alternate-screen flag, and detected links |
| `code_pty_search` | `{ sessionId, query, caseSensitive? }` | `PtySearchResultDto`; searches scrollback and screen rows via `brulion-term::screentext::find_text` |
| `code_pty_close` | `{ sessionId }` | `{ ok }`; terminates and removes a PTY session |
| `code_pty_list` | `{ projectId? }` | `PtySessionInfoDto[]`; lists active PTY sessions for a project or all projects |
| `code_git_remote_op` | `{ projectId, op, remote?, branch?, setUpstream? }` | `GitRemoteOpResultDto`; executes bounded `git fetch --prune`, `git pull --ff-only`, or `git push` and refreshes Git status |
| `code_git_stash` | `{ projectId, action, message?, stashRef?, includeUntracked? }` | `GitStashResultDto`; lists, pushes, applies, pops, or drops Git stashes |
| `code_git_diff_base` | `{ projectId, filePath, baseRef?, staged? }` | `GitDiffBaseDto`; computes unified diff against `baseRef` (or staged) with parsed hunks and syntax highlight token spans (`brulion-codefiles` + `brulion-app-code`) |
| `code_git_stage_hunk` | `{ projectId, patch, reverse?, cached? }` | `GitStatusDto`; stages, unstages, or reverts an individual diff hunk or line selection via `git apply` |
| `code_git_worktrees` | `{ projectId, action, path?, branch?, createBranch?, force? }` | `GitWorktreesResultDto`; lists, creates, or removes Git worktrees |
| `code_git_clone` | `{ url, destinationDir, name?, addProject? }` | `CodeProjectDto`; validates URL, clones a repository safely, and optionally registers it as a Code project |
| `code_git_pr` | `{ projectId, action, title?, body?, baseBranch?, headBranch?, draft?, visibility? }` | `GitPrResultDto`; lists/creates PRs or publishes repo via `gh`, or drafts commit & PR text via `brulion-codeai` |
| `code_repo_search` | `{ projectId, query, caseSensitive?, useRegex?, maxResults? }` | `CodeSearchResultDto`; full-text repository search skipping ignored/binary files |
| `code_file_highlight` | `{ projectId, relativePath }` | `CodeHighlightedFileDto`; reads a project file and returns per-line syntax tokens via `brulion-codefiles::lex_code_line` + `brulion-app-code::diffrows::language_of` |
| `code_threads_list` | `{ projectFilter? }` | `CodeThreadsListDto`; lists code threads classified via `brulion-codethreads` into `pinned`/`active`/`snoozed`/`settled`/`archived` |
| `code_threads_action` | `{ threadPath, action, preset?, customUntil?, never? }` | `CodeThreadItemDto`; settles, unsettles, snoozes, wakes, or toggles `auto-settle: never` on a code thread frontmatter via `brulion-codethreads` |
| `code_scripts_load` | `{ projectId }` | `CodeScriptsResultDto`; loads `.brulion/scripts.json` merged with discovered `t3.json` / `.brulion/code.json` / `package.json` / `Cargo.toml` scripts (including `previewUrl` and `autoOpenPreview`) |
| `code_scripts_save` | `{ projectId, scripts }` | `CodeScriptsResultDto`; persists editable project scripts to `.brulion/scripts.json` |
| `code_open_in_ide` | `{ projectId, ide?, relativePath?, line? }` | `CodeOpenIdeResultDto`; detects available IDEs (`code`, `cursor`, `zed`, `idea`, `system`) and opens the project or `file:line` |
| `code_open_preview_window` | `{ url, title? }` | `CodeOpenPreviewResultDto` (`{ openedInApp, fallbackToExternal, url, windowLabel? }`); validates `url` as an external `http://` or `https://` address with a non-empty non-internal host (rejecting `javascript:`, `file:`, `data:`, `tauri:`, `asset:`, control characters, and internal `*.localhost` pseudo-hosts). On desktop (`#[cfg(desktop)]`), opens or focuses and navigates an origin-scoped, IPC-isolated in-app `WebviewWindow` (`code-preview-*`, omitted from `capabilities/*.json`, blocked from all app commands by `preview_isolated_handler` in `src-tauri/src/lib.rs`, restricted to valid external `http(s)` navigations by `on_navigation`, with popups and drag-drop disabled); on mobile (`#[cfg(mobile)]`), returns `fallbackToExternal: true` so the frontend opens it externally (`docs/CODE.md` "Scripts") |
| `docscan_detect_corners` | `{ jpegDataUrl }` | `DocScanCornersDto`; the page's four corners in shares of the upright photo, or `detected: false` (`brulion_app_scan::find_corners`) |
| `docscan_process_page` | `{ jpegDataUrl, options: { corners?, look?, rotationSteps?, brightness?, contrast?, maxSide? } }` | `{ width, height, jpegDataUrl }`; the page as it is saved: straightened, in its look (`original`, `color`, `document`, `bw`), turned, its longer side at most `maxSide` (3508). The scanner's thumbnail and the PDF's page both come from it (`brulion_app_scan::render_page`); corners that outline no page and unknown looks are refused |
| `docscan_save_pages_pdf` | `{ jpegDataUrls, outputName?, insertIntoPageId? }` | `DocScanToPdfResultDto`; puts the pages `docscan_process_page` made into a multi-page scanned PDF under `assets/` via `brulion-docscan::scan_pdf` |
| `pdf_render_page` | `{ relativePath, page, scale? }` | `PdfRenderedPageDto`; renders a vault PDF page (high-res raster PNG via `pdftoppm`/`mutool` or embedded JPEG + extracted selectable text spans, outline, and annotations) |
| `pdf_search_text` | `{ relativePath, query, caseSensitive? }` | `PdfSearchResultDto`; diacritics- and case-insensitive full-PDF text search via `brulion-app-pdf::search::find_pdf_text` + `brulion-attachments::excerpt` |
| `pdf_add_visual_annotation` | `{ relativePath, page, kind, text, author?, left, top, width, height, color? }` | `PdfAddAnnotationResultDto`; persists a visual `highlight` or `note` annotation at exact normalized coordinates via `brulion-pdfoutline` |
| `gym_photo_cache_resolve` | `{ url, allowNetwork? }` | `GymPhotoCacheResolveDto` (`{ cached, filePath?, fromCache, sizeBytes, error? }`); strictly validates `url` against the pinned `free-exercise-db` commit (`https://raw.githubusercontent.com/yuhonas/free-exercise-db/f00c92c7dcf1216a928a52c3706c7ce8e2f71ed5/exercises/<folder>/<0..=7>.jpg`), serves valid cached images from `<app data>/vaults/gym-photos` via non-recursive read-only asset-protocol scoping (`convertFileSrc`), ignores/removes corrupt or symlinked cache files, and on a miss downloads (no redirects, 5 MiB cap, raster signature + trailer check), stores atomically, and enforces the 100 MiB LRU size cap |
| `gym_photo_cache_status` | – | `GymPhotoCacheStatusDto` (`{ count, totalBytes, maxBytes, cacheDir }`); reports cached exercise photo count and byte usage in `<app data>/vaults/gym-photos` for Settings → Editor |
| `gym_photo_cache_clear` | – | `GymPhotoCacheClearDto` (`{ removedFiles, freedBytes }`); removes all cached exercise photos from `<app data>/vaults/gym-photos` without recursing or following symlinks |
| `link_preview_fetch` | `{ url, allowNetwork?, isAuto?, pagePath? }` | `LinkPreviewFetchDto` (`{ ok, fromCache, url?, title?, description?, siteName?, imageUrl?, thumbnailPath?, errorCode?, error? }`); fetches sanitized OpenGraph / oEmbed metadata (ignoring oEmbed `html`) and an optional raster thumbnail (never SVG, 2 MiB cap) exclusively in Rust via `brulion_webpicture::LinkPreviewFetcher` + `verify_resolved_host_is_public` DNS checks on the initial URL, every redirect hop (up to 5), secondary oEmbed endpoints, and thumbnails. Sends zero `Cookie`, `Referer`, or `Authorization` headers (`tauri-plugin-http` without `cookies`), refuses App Lock (`locked`), locked encrypted `.mdenc` notes (`note_locked`), and disabled auto-fetches (`disabled`), caches entries in `<app data>/vaults/link-previews` (outside the synced notebook; thumbnails under `thumbs/` via non-recursive read-only asset-protocol scoping), and returns `browser_unsupported` honestly in the browser WASM shell |
| `link_preview_cache_status` | – | `LinkPreviewCacheStatusDto` (`{ count, totalBytes, maxBytes, cacheDir }`); reports cached link preview metadata and thumbnail file count and byte usage in `<app data>/vaults/link-previews` for Settings → Editor (skips symlinks) |
| `link_preview_cache_clear` | – | `LinkPreviewCacheClearDto` (`{ removedFiles, freedBytes }`); removes all cached link preview metadata and thumbnail files from `<app data>/vaults/link-previews` (and `thumbs/`) without recursing or following symlinks |
| `offline_archive_url` | `{ url, isAuto?, pagePath?, createArchivePage? }` | `OfflineArchiveResultDto` (`{ ok, kind?, canonicalUrl?, title?, author?, siteName?, markdown?, archivePageId?, archivePageTitle?, savedImages, failedImages, errorCode?, error? }`); archives a public `http(s)` URL (X, Bluesky, Reddit, YouTube, Vimeo, Spotify, SoundCloud, Loom, CodePen, Figma, or arbitrary web article) offline exclusively in Rust via `brulion_clipper::offline` + SSRF-guarded `reqwest` (`Policy::none()`, `verify_resolved_host_is_public` DNS check on every URL, redirect hop, enrichment endpoint, and image URL; zero `Cookie`/`Referer`/`Authorization` headers; strict streaming byte caps; raster-only sniffing excluding SVG). For X posts, fetches `publish.x.com/oembed` plus the enrichment fallback chain (`api.fxtwitter.com`, `api.vxtwitter.com`, tokenized `cdn.syndication.twimg.com`) with strict `https://pbs.twimg.com` image host allowlisting and `name=orig` → `name=large` retry. Saves downloaded images to `assets/` via `page.saveAttachment`, writes full web articles to `Clippings`/`Wycinki`/`Ausschnitte`, refuses App Lock (`locked`), locked encrypted `.mdenc` notes (`note_locked`), and disabled auto-archives (`disabled` when `autoSaveLinksOffline` is off), and returns `browser_unsupported` honestly in the browser WASM shell |
| `blood_engine_status` | – | `BloodEngineStatus` (`{ available, linkMode, mode, abiVersion, bloodVersion, activeVaultSynced, syncedPageCount, persistenceRev, vaultDirty, routedCalls, shadowChecks, shadowMismatches, lastTrapCode, routedMethods, rustTcbPinnedMethods }`); reports live status of the embedded Blood (`v0.0.30`) C11 ABI engine (`libbrulion_blood`) inside `src-tauri` when linked via `--features blood-engine` or loaded via `BRULION_BLOOD_LIB`. Routes **12** contract-exact RPCs (`writing.diff`, `qr.encode`, `dates.parse`, `writing.presets`, `writing.request`, `writing.finish`, `editor.inputRule`, `editor.pasteHtml`, `io.formats`, `page.qr`, `tags.list`, `editor.headings`) while keeping all 12 `encryption.*`/`lock.*` RPCs pinned to audited Rust (see `.claude/rules/blood.md`) |

### Shell Events

* `brulion:event` — typed `brulion_app_shell::ShellEvent` push notifications tagged by `type`
  (`vault.changed`, `theme.changed`, `settings.changed`, `extensions.changed`, `encryption.locked`,
  `encryption.decrypted`, `lock.changed`, `sync.status`, `reminder.upcoming`, `agent.status`,
  `navigate`, `toast`); the frontend's `ShellEvent` type is generated from the Rust enum (see [The RPC contract](#the-rpc-contract)).
* `brulion:sync-progress` — live file/byte synchronization progress `{ running, phase, done, total, path, bytesDone, changes, errors, elapsedMs }`.
* `brulion://fs-events` — debounced (~300 ms) raw filesystem batches `{ root, events, rescan? }`.
* `brulion://quit-requested` — emitted on desktop quit (no payload): flush pending edits, then call
  `quit_app` (forced exit after 3 s grace period), or `quit_hold` to ask the user first about a text
  that could not be saved or work that is in no file yet, and `quit_request` when they let go of it.
  The main window, the notes' own windows and the quick capture each answer (one that is gone
  meanwhile is not waited for); the first `quit_hold` calls the quit off for all of them. A quit asked for while one waits
  changes nothing: every window still gets to answer. A window whose question is still open answers `quit_hold` again and asks nothing
  new.

  A window whose user chose to stay tells the others with an event of its own, not the shell's:
  `brulion://quit-called-off` (no payload). The quit that went from window to window is over then. A
  question another window still asks about it closes, and a text it was told to go without, of a
  notebook that is not open, is asked about again by the next quit (`quitIsOff` in
  `web/src/store/appStore.ts`).
* `brulion://notebook-leaving` — emitted before the open notebook is left `{ id }`: a note's window
  saves what is typed in it, then calls `notebook_window_saved` with the `id`, also when it could not
  save. The other notebook waits for the answers, at most 3 s (see
  [Each window has its notebook](#each-window-has-its-notebook)).
* `brulion://deep-link` — parsed `brulion://` deep-link action `{ rawUrl, kind, path?, page?, title?, folder?, content?, text?, target?, code?, host?, destination?, seq }`. `seq` is the number of a link the shell also keeps for `desktop_take_pending_deep_links` (1, 2, …), so that the page acts once on a link it both hears and takes; 0 for an action that is only emitted (the control socket's `open`, a window handing a page back to the main one).
* `brulion://tray-action` — system tray menu action `{ action: "sync" | "open-page", pageId? }`. The desktop tray (`src-tauri/src/tray.rs`) also exposes **Open notebook folder** (disabled when locked or no vault is open) and up to 5 recent notes using opaque `recent-0`..`recent-4` menu IDs (completely omitted and cleared on `lock.changed` when App Lock is engaged; handlers re-check `AppBackend::is_locked()` before acting).
* `brulion://view-wanted` — whether an extension reacts to the view on screen (`brulion.on("route")`): the number `ext_vm_report_window` answers with, 0 for no; another number asks the main window to send its view again.
* `brulion://extension-timers` — live extension timer updates and completions (`ExtTimersEventDto`: `{ timers: ExtRunningTimerDto[], ended?: ExtTimerEndedDto[] }`).
* `brulion://extension-notify` — genuine `brulion.notify` deliveries (`ExtNotificationEventDto`: `{ id, extensionId, extensionTitle, title, text, page?, pagePath?, timestampMs, deliveredOs }`).
* `brulion://ephemeral-plugin-approval` — emitted when a privileged ephemeral WASM plugin (`write`, `ai`, or `app`) is staged in memory via IPC `load` or `pluginApply` (`PendingEphemeralApprovalDto`: `{ id, title, who, sha256, byteLen, sourceLang, abiVersion, permissions, declaredCaps, commands, views, contributions, decorators, toolsetIds, seamKeys, middleware, createdAt? }`), opening `ShellExtensionApproval` for explicit user approval (`ext_vm_approve_ephemeral` / `ext_vm_reject_ephemeral`).
* `brulion://ipc-ui-request` — a request for the window `{ reqId, method, params }`, answered via `ipc_ui_reply` by the main window's `web/src/shell/ipcDomBridge.ts` — a chunk of its own, loaded with the first request (`web/src/shell/ipcUiRequests.ts`: requests that come while it loads wait and are answered in order; a failed load is answered `failed`, not left to time out; the toasts `state` reports are noted from the start by `ipcToastLog.ts`). `method` is the control protocol's own name: one of `find`, `click`, `longPress`, `doubleClick`, `drag`, `scroll`, `type`, `paste`, `key`, `waitFor`, `inspect`, `setProperty` from a `brulion-cli app ...` client (parameters as docs/CLI.md "Remote control" lists them; a `waitFor` route arrives as a `NavigateTarget`), or one the shell asks for itself — `uiState` (what the window shows, for `state`), `settle` (wait until the page stopped changing, before a screenshot), `cancel` (`{ reqId }`: that request's client left) and `toggleDocs` (opens the documentation or leaves it, for `command open-docs`; `{ route }`, or `failed` while the open notebook was not left). Both sides read the list from `web/src/shell/ipcUiMethods.json`'s tests. `screenshot` is not passed on: the shell reads the WebView's own picture (`src-tauri/src/webview_capture.rs`: WebKitGTK's snapshot on Linux).
* `brulion://ipc-action` — remote navigation/command/chat action `{ action, ... }` dispatched from a `brulion-cli app ...` client. An `open` or `navigate` carries `seq`, the number it is kept under for `ipc_take_pending_actions`.

  The main window subscribes to `brulion://deep-link`, `brulion://tray-action`,
  `brulion://ipc-ui-request` and `brulion://ipc-action` once, for the life of the page
  (`web/src/shell/useNativeAppEvents.ts`), and acts on the app's state as it is when an event
  comes. Subscribing takes a call to the shell, and an event emitted before it is answered is
  lost: a subscription must not hang on state that changes while the app runs (the page tree,
  for one, changes with every edit).
* `brulion://acp-event` — live ACP coding-agent session updates (`AcpEventDto`: `{ sessionId, kind, turnId?, text?, delta?, thoughts?, status?, message?, stopReason?, error?, approval?, sessionInfo?, activity?, pluginEvent?, timestampMs }`, with `kind` in `"delta" | "toolApproval" | "sessionInfo" | "activity" | "status" | "done" | "error"`; the `stopReason` `"unsent"` of an `error`: its message was offered back, `acp_message_delivery`).
* `brulion://local-model-progress` — live resumable GGUF model download / SHA-256 verification progress (`LocalModelProgressDto`: `{ kind, modelId, status, receivedBytes, totalBytes, percent, fileName?, error? }`).
* `brulion://ai-stream` — live AI chat SSE delta, thinking, tool-call, proposed-change, question, drawing, and completion events (`AiStreamEventDto`: `{ streamId, kind, ok?, text?, thinking?, toolName?, toolSummary?, proposal?, question?, drawing?, error? }`).
* `brulion://speech-progress` — live Whisper audio/video transcription progress `{ path, percent, stage, error? }`.
* `brulion://dictation-update` — live `brulion-speech::LiveWindows` dictation updates `{ sessionId, active, language, committed, provisional, text, level, recordedMs, error? }`.
* `brulion://automation-rule-fired` — reactive vault automation rule firing notice `{ ruleId, ruleName, trigger, action, ok, targetPath, summary, timestampMs }`.
* `brulion://schedule-ran` — background schedule loop execution notice `{ ruleId, ok, outputPagePath, message }`.
* `brulion://mcp-status` — Remote MCP Server Supervisor live status snapshot (`McpSupervisorStatusDto`).
* `brulion://hook-server-status` — Chat Hooks Server live status snapshot (`HookServerStatusDto`).
* `brulion://terminal-output` — live interactive PTY terminal screen snapshot (`PtyScreenSnapshotDto`).
* `brulion://remote-terminal-output` — live remote PTY terminal screen snapshot and reconnect/exit state (`RemoteTerminalSnapshotDto`).

## Typed RPC Methods (`invoke('rpc', { method, params })`)

All 243 methods are served by `brulion-app-shell` (`AppShell::handle_rpc`), shared identically with
`brulion-wasm`. Every text position exchanged over this JSON-RPC contract (offsets, cursors,
columns, and ranges) is measured in **UTF-16 code units** (JavaScript string indices) of the string
the web frontend holds; `brulion-app-shell` converts to and from internal UTF-8 byte offsets at the
RPC boundary and safely clamps out-of-range or mid-surrogate inputs.

| Method | Purpose |
|---|---|
| `app.bootstrap` | Platform (`linux`/`macos`/`windows`/`android`/`ios`), language, Nocny 2 `--brulion-*` CSS variables, open vault metadata, persisted recent vaults, and `todayEncrypted` when today's journal page is encrypted (said by a locked app, too) |
| `theme.getCssVariables` / `theme.setAppearance` | Active `--brulion-*` CSS custom properties from `brulion-app-ui`; mutating emits `theme.changed` |
| `vault.open` / `vault.create` / `vault.close` / `vault.delete` / `vault.openDocs` / `vault.status` | Open/create/close/delete/inspect user vaults (list-only or permanent folder removal) persisted in `<config_dir>/shell-state.json`, and open/toggle the embedded offline Brulion Documentation notebook (`en`/`pl`/`de`) without polluting recent vaults |
| `tree.list` | Folders, pages, task/overdue counts, favorites, recent pages; includes non-hidden `.canvas`, `.base`, `.pdf`, `.excalidraw.md`, and attachments with `fileKind` when device-local `showAllFileTypes` is enabled |
| `folder.create` / `folder.rename` / `folder.move` / `folder.delete` | Folder CRUD with strict vault-jail, protected-directory (`.brulion/`, `.git/`, `.trash/`, hidden dot segments), symlink-escape, case-collision, and cycle guards; renames/moves rewrite wikilinks, `.canvas`, and `.base` references and leave `.mdenc` files untouched; `folder.delete` always moves to `.trash/` |
| `journal.list` | Daily journal notes + today's state strip (overdue count, next alarm/reminder); today is listed before it has a note, as what it starts with. A today whose page is encrypted is listed with that page's id, `encrypted: true` and no blocks, also while the page is unlocked |
| `journal.capture` | `{ text }` → `{ kind, text, date, time, when, line, path }`: quick capture into today's journal, as `brulion-cli capture` and the remote control's `app capture --text` take a line down. The first date phrase of the line ("jutro o 18", "w piątek", "tomorrow at 9"; docs/SYNTAX.md §8, the UI's language) is taken out of the text and makes it a task: with a time a `⏰` reminder (`kind: "reminder"`), without one a `📅` due date (`"due"`); a line without a date is a plain block (`"note"`). Fails with `io_error` without writing if today's journal file exists and cannot be read, with `note_locked` if today's page is encrypted and locked (see "A day whose page is encrypted"), and appends via compare-and-swap (see "Writing a whole note"). The quick capture window's journal target calls it; a new page's text and the tray's note are never read for dates |
| `journal.dayPage` | `{ date }` → `{ date, pageId, exists }`: where a day's note is (also under another name the journal folder accepts) or will be. Never writes — see "Days without a note" below |
| `page.read` / `page.write` / `page.create` / `page.rename` / `page.delete` | Note CRUD with link-preserving rename (the habit of a renamed page keeps its days and goes by the new name) and trash; `page.read` of a journal day without a note answers with what the day starts with, marked `unwritten`; `page.write` with `baseContent` writes only over that text, otherwise it fails with a `conflict` error carrying the note's current text, and with `vaultPath` only while that notebook is open (`other_vault`; see "Writing a whole note") |
| `page.append` / `page.unappend` | `{ pageId, text, separator: "blankLine" \| "line" }` → `{ page, created, undo }`: appends to the note as it is in the backend (read and written in one step), in the note's own line ending; a journal day without a note starts from its template and `created` says so; a note that cannot be read is never written. `page.unappend` takes the `undo` back and removes only that text, keeping what was typed since (see "Writing a whole note") |
| `page.followLink` | The note a clicked `[[link]]` opens: the one it resolves to (path, relative path, base name, alias), otherwise a new empty page where the unresolved link points (`newPagesFolder`). A link to a day without a note opens that day and makes nothing — docs/SYNTAX.md §2 |
| `page.backlinks` / `page.outline` / `page.richBlocks` | Incoming links, unlinked mentions, parsed Markdown headings, and live rich note blocks (calc, inline `{=}`, formula tables, Dataview queries, `bases`, `footnotes`, Mermaid SVG, charts, transclusions, X post embeds `xEmbeds`, YouTube video embeds `youtubeEmbeds`, Vimeo/Spotify/SoundCloud/Loom embeds `mediaEmbeds`, and Bluesky/Reddit/CodePen/Figma embeds `socialEmbeds`) |
| `page.toggleFavorite` / `page.setProperty` / `page.deleteProperty` | Persistent favorites and YAML/Logseq page properties; with `baseValue` (the value the change was made from) a property changed meanwhile is not written over (`conflict`) |
| `editor.open` / `editor.blocks` / `editor.command` | Outliner & document editor sessions (`appendBlock`, `insertBlockAfter` and `insertBlockBefore` — all three answer with the block they made as `focus`; `appendBlock` and `insertBlockAfter` may carry a `paste` of Markdown into it, one undo step, and `insteadOf`, the block they take out in the same step unless it reads otherwise by now —, `updateBlock` — with `baseText` it never writes over a block changed meanwhile, see "What is typed is never dropped" —, `splitBlock`, `mergeWithPrevious`, `deleteBlock` (the block alone: its children stay, one level up; a folded block takes the children it hides), `indentBlock`, `outdentBlock`, `moveBlock`, `toggleBlockTask`, `toggleBlockFold`, `setMode`, `replaceSource`, `undo`, `redo`). A command whose note cannot be written changes neither the blocks' ids nor the undo |
| `tasks.list` / `tasks.toggle` / `tasks.add` | Task listing/filtering, status toggling, and task capture into journals or pages; each `TaskItem` carries its dependency state (`dependsOn` per `⛔` id with the task it waits for, `blocked`, `blockingCount`, `dependencyMissing`, `dependencyCycle`), worked out once per list by `VaultIndex::task_dependency_overview` (docs/SYNTAX.md §5 "Dependencies") |
| `calendar.range` | Date-range items via `brulion-reminders::calendar_items` |
| `search.query` | Full-text BM25+ / prefix / fuzzy search with Polish diacritic folding over the notes and the text of the notebook's attachments: PDFs page by page (a pure-Rust reader, `brulion-app-shell`'s `pdf_text`), DOCX, PPTX, ODT, EPUB, XLSX, ODS, ODP, RTF, DOC and PPT by part, slide or sheet (`brulion-attachments`), pictures by name. A file found is a result of `kind: "attachment"` with `attachment: { path, format, page?, pageCount? }` (`page` 1-based, absent when only the name matched; `extraMatches` its other pages that match). The query's `in:` filters narrow the kinds (`in:pdf`, `in:documents`, `in:pictures`, `in:attachments`, `in:notes`, `in:pages`, `in:journals`; also `type:`, Polish `w:` / `typ:`); a query with operators, a regular expression or the case-sensitive option finds notes only. The files are read by the queries themselves, about 200 ms each (the shell starts no thread): `attachmentsPending` says how many are left, and the interface asks again until it is gone. What was read is cached by `brulion-app-attachments` in `<device state>/attachments/` (records by content hash, the notebook's manifest) — in memory on a host without a data folder (the browser build), never in the notebook |
| `tags.list` / `graph.data` | Hierarchical tag index and link graph nodes/edges |
| `commands.list` / `commands.run` | Localized command palette and execution. No command leaves the open notebook: `open-docs` is `refused`, the window opens the documentation with `vault.openDocs` |
| `tabs.state` / `tabs.open` / `tabs.close` / `tabs.select` | Workspace tab bar management |
| `sync.status` / `sync.trigger` | Local sync status and conflict detection |
| `agents.list` / `agents.send` / `agents.fork` / `agents.rename` / `agents.delete` / `agents.recordTurn` | Persistent `.brulion/chats/` AI threads, tool artifacts, approval responses, branching lineage, bound `presetId`, per-thread `switchedTools`, and `pluginEvents` audit records |
| `agents.presets.list` / `agents.presets.save` / `agents.presets.delete` | Built-in, notebook (`.brulion/profile.toml`), device, and session Agent Presets CRUD (gated behind App Lock) |
| `settings.get` / `settings.set` | Application appearance, language, and default note mode settings |
| `extensions.list` / `extensions.toggle` / `extensions.runCommand` / `runtime.inspect` / `plugin.docs.list` / `plugin.docs.read` | Built-in WASM plugins, live special-folder WASM plugin notes (`Plugins/` / `Wtyczki/` / `Erweiterungen/`), runtime kernel introspection (generations, effects, seams, middleware chains, active preset, warnings), and zero-execution embedded plugin docs |
| `plugins.profile.get` / `plugins.profile.setDeviceOverride` / `plugins.toolsets.set` | 4-layer declarative plugin profile resolution (`builtin` → `notebook` → `device` → `session`), device-local overrides, and 4-scope `switchedTools` management (`global` / `notebook` / `project` / `thread`, gated behind App Lock) |
| `backups.list` / `backups.create` | Streaming ZIP vault backups with manifest verification via `brulion-backup` |
| `io.formats` / `io.exportPlan` / `io.analyzeCsv` / `io.importFiles` / `io.exportPage` | All 19 built-in import formats plus approved plugin `importer` seams (`plugin:<id>:<key>`), CSV column mapping analysis, and 12+ export formats plus plugin `exporter` seams including native vector PDF and `BRL1` password-protected single HTML via `brulion-io` + `brulion-publish` |
| `projects.list` | Code project summaries |
| `flashcards.due` / `flashcards.review` / `flashcards.undo` | Spaced-repetition flashcards delegated to `fiszki.wasm` (or approved `overrides: fiszki` plugin notes); writes inline `<!--SR:!fsrs,…-->` / Logseq `card-*` properties, monthly review log, and `tracked_files.json` (real FSRS-6 learning steps; `fnv1a32` IDs replace legacy `shell/flashcards/card/fc-*` device-store schedules; host fallback counters are written only when the monthly log is non-UTF-8/unreadable) |
| `habits.summary` / `habits.toggle` | Habit streaks and 14-day check-in grids of the habits defined in notes (`habit::`/`nawyk::` of a block, `habit`/`nawyk` of a page's properties) and in `.brulion/habits.json`. A habit's `name` is the one it is shown with, without the tags and links of its definition where nothing else is called so: `habits.create` may answer another name than it was given, or take the definition that is shown so, and later calls go by the `id`. A tick is a check in the day's daily note (`- [x] Name #habit ✅ date`; `VaultChanged` with the reason `journal` follows), and a check changed in the note shows here; the file keeps the days no note has: ticked by older versions, in an encrypted note, or without a place for the line (docs/SYNTAX.md "Habits"). When either cannot be written, the call fails and neither is changed; a file that is damaged or cannot be read stays as it is and refuses every change (`store_unreadable`, "Damaged files in `.brulion`") (`completionRate` / legacy-named `completionRate30d` hold the overall completion rate since the habit's start, up to 3660 days) |
| `gym.exercises` | The full bundled exercise catalog (879 exercises of `brulion-extensions/builtin/exercises.json` with their Polish/English instructions and free-exercise-db `pictures`): `{ query?, muscles?, muscleGroup?, equipment?, locale?, limit? }` → `{ total, locale, muscles, equipment, items }`, case- and diacritic-folded matching of ids, names and aliases (exact, then prefix, then words), primary-muscle and equipment filters (any of each), no notebook needed; the Gym view's Catalog tab on every platform |
| `canvas.read` / `canvas.save` | JSON Canvas 1.0 `.canvas` read/write via `brulion-canvas`. `canvas.save` with `base` (the board `canvas` was made from: as read, as an earlier save answered, or as it was last sent) puts only what differs between the two into the file, merged card by card with what the file has got meanwhile (`merge_into_file`); without `base` the board there is replaced whole. With `vaultPath`, the notebook the board is of, nothing is written while another one is open (`other_vault`). The order of the cards is that of `canvas`, unless the file's changed since `base`: then it is the file's. The answer is `{ canvas, change }`: the board as the file has it now, and whether the file was `created`, `changed` (each told by one `vault.changed` with the reason `pages`, or `canvas` when a board that had a file was saved with `fromView`) or not written, because it said all of it already (`none`). What the file has beyond the model stays byte for byte either way, and a node's or edge's `source` carries what the document does not, so that a card put back after a save has all of it. A file that cannot be read as a board is never written over (`canvas_unreadable`), nor one over the limits (10 000 nodes, 20 000 edges, 16 M characters; `canvas_too_large`, also for a board that would be): `canvas.read` answers the same codes. A file that is gone or blank gets the whole board |
| `conflicts.list` / `conflicts.resolve` | Sync conflict sibling discovery and resolution (`local`, `remote`, `both`, `merged`); `both` gives a note one frontmatter with the properties of both versions (docs/SYNTAX.md "Two versions of a note kept in one") and refuses a file that is not UTF-8 (`invalid_params`). A conflict copy, or the file it is of, that is written, changed or removed is announced with the event `sync.status` after `vault.changed`, also when a call of the app's own did it |
| `replace.preview` / `replace.apply` / `replace.undo` | Global literal/regex search-and-replace across vault notes with live `VaultIndex` refresh. `replace.preview` gives each page's `hash`; `replace.apply` with `expectedHashes` (page → hash) leaves a page alone whose file holds something else by now, and answers `{ replacedCount, modifiedPages, changed, failed, undoToken }` (`changed`, `failed`: `{ pageId, pageTitle }` of the pages left alone). `replace.undo` `{ token }` → `{ restoredPages, changed, failed }` puts back the files that still hold what was written; the texts are in memory until the next replace that writes, another notebook or the app lock, then `not_found`; a replace whose texts (before and after) are over 64 MiB is written with `undoToken: null`, and the version history has the old ones. Encrypted fragments are never searched |
| `attachments.list` | Vault attachment gallery (image/PDF/audio/other) with backlinks, PDF page counts, and filters |
| `lock.status` / `lock.lock` / `lock.unlock` / `lock.configure` / `lock.activity` | Real cryptographic App Lock (`brulion-applock` + `brulion-crypto` PBKDF2-SHA512 PIN/passphrase hashing, exponential backoff, idle & background auto-lock persisted in `<device state>/applock.json`, "Device state"); a file that cannot be read: "Damaged files in `.brulion`". `lock.activity` `encryptedNotes` is about the time of the open encrypted notes alone ("Encrypted notes lock on time") |
| `encryption.status` / `encryption.unlockNote` / `encryption.lockNote` / `encryption.encryptNote` / `encryption.decryptNotePermanently` / `encryption.encryptInline` / `encryption.decryptInline` | Real Meld Encrypt `.mdenc` full-note encryption and `%%🔐...🔐%%` inline encrypted fragments with session-only wiped `Keyring` via `brulion-encryption` |
| `notifications.list` / `notifications.markAllRead` | Live notification center aggregating reminders, sync conflicts, agent threads, and backups |
| `trash.list` / `trash.restore` / `trash.deletePermanent` / `trash.empty` | Vault trash inspection, one-click restore, permanent single-item deletion, and empty trash via `brulion-vault` |
| `history.list` / `history.read` / `history.restore` | Per-page device-local version history snapshots, unified line diffs, and one-click rollback via `brulion-vault::History` |
| `cleanup.scan` / `cleanup.trash` | Unreferenced attachment and isolated orphan page detection (`brulion-notebook`'s `scan_cleanup`) with the files that could not be read (`unread`, `lockedNotes`, `withheld`, `uncertain`); the move scans again and answers with what was moved (`trashedPaths`), what stayed (`keptPaths`) and what could not be moved (`failedPaths`). While files that are still offered may be used where nothing can be read, it moves nothing and says `needsConfirmation`, until it is asked with `evenIfUncertain: true` |
| `periodic.list` / `periodic.open` | ISO weekly and monthly periodic notes with localized labels via `brulion-periodic` + `brulion-notebook::periodicnotes`; `periodic.open` gives the period's page and never writes — the note starts from its template with its first change ("Days without a note") |
| `templates.list` / `templates.createPage` / `templates.saveFromPage` | Vault templates discovery, `{{title}}`/`{{date}}`/`{{time}}`/`{{week}}`/`{{month}}` variable expansion, and save-page-as-template |
| `stats.summary` | Polish-aware page and vault word/character/reading-time statistics, task totals, and journal streaks via `brulion-stats` |
| `page.qr` / `qr.encode` / `qr.receive` | Multi-part scannable QR code matrix generation (whole page, single block, plain/markdown, or arbitrary pairing/E2EE key text) and saving scanned QR text into a new note or today's journal via `brulion-qr` |
| `dates.parse` | Natural-language Polish/English/German date, time, reminder (`⏰`), and alarm (`⏰!`) phrase parsing via `brulion-dates` |
| `vim.feed` / `vim.reset` | Stateful modal Vim keystroke engine (Normal / Insert / Replace / Visual / Command-line) backed by `brulion-vim::Engine` |
| `comments.list` / `comments.add` / `comments.resolve` / `comments.delete` | Threaded per-note comments persisted in `.brulion/comments/` via `brulion-comments::CommentStore`. A comment is on the page or on one of its blocks: `comments.add` takes an optional `blockId` (the block's `^id`, with or without the caret; anything that is no block id is refused), every `CommentItemDto` of a block's comment carries `blockId` (left out for the page's). `comments.add` writes the comment's file **once**, with its `block` and its `quote` (`CommentStore::add_with_extra`), so the notebook's history and a sync running meanwhile never hold a half-written comment |
| `themes.list` / `themes.apply` | Custom `theme::` / `#theme` vault theme page discovery and live allowlisted `--brulion-*` CSS token override application via `brulion-extensions::themepage` |
| `drawing.list` / `drawing.read` / `drawing.save` / `drawing.importExcalidraw` | Persistent interactive drawings via `brulion-drawing`. The ending of `drawing.save`'s `path` (or `name`) is the format: an `.svg` under `assets/` with lossless Excalidraw scene metadata, or a `.excalidraw` or Obsidian `*.excalidraw.md` file in any folder that is not hidden; one of these that is there keeps every byte that did not change, also what the board does not know and the note around the scene, and the plugin's oldest form is refused before anything is written (`drawing_read_only`; under another name it is saved with its note, its scene in a code block). Any other `path` is `drawing_misplaced`. A folder that is there in other letter case is taken as it is spelled, and the answer's `path` says so. A file that is there and cannot be read as a drawing is never written over: `drawing.save` answers `drawing_unreadable`. `drawing.read` gives the `pictures` of the scene's `image` elements by their `fileId`, as base64 data URLs of a PNG, JPEG, GIF, WebP or SVG: those in the file, and those a plugin file links to in the notebook; one that is missing, too large, an address or an SVG that repeats its own parts without measure (nested `<use>`: `svgcost.rs`) is left out, and the board draws a frame that says so. An element's colours and width are the file's: in the terms of a light sheet, also with `darkBacking`, where the board and the picture show them as Excalidraw's dark mode does (not a highlighter's, nor any on a slide, `onSlide`), and for a pen (`freedraw`) a sixth of the thickness that is seen (the boards turn both in one place, `web/src/views/m10a/ink/sheetInk.ts`). A point without `pressure` gets one made up, as in Excalidraw. An element's `opacity` is whole percent (the boards have it from 0 to 1: `toBoardOpacity`, `toProtocolOpacity`). `drawing.read` and `drawing.save` give the file's `hash`; `drawing.save` with `expectedHash` leaves a file alone that holds something else by now (`conflict`; one that is gone is made again), with `onlyNew` any file there (`exists`), and with `vaultPath` writes nothing while another notebook is open (`other_vault`, as `page.write` and `canvas.save` do). The boards always send one of the two; without either the drawing there is replaced. A save says the whole scene: a paper or backdrop left out is taken off. What a scene does not carry (pictures, frames, bindings, a plugin file's note) stays as the file there has it; under another name and for a file that is gone it comes from the version `expectedHash` names, which the shell keeps for the files it last read or saved (64 MiB together), and one it no longer has is refused (`drawing_base_unknown`) rather than saved without them. An element erased in an earlier save and sent again goes on as it was in the last of these versions that has it. A plugin file saved as an `.svg` or `.excalidraw`, or imported, takes the pictures it links to (`## Embedded Files`) into the new file. A drawing saved but not put into `insertIntoPageId` (that note keeps changing, or cannot be written) is a result with `insertError`. `drawing.importExcalidraw` makes an SVG of an Excalidraw file and replaces no file at all: a taken name gets a number (`plan 2.svg`), with `targetName` too, and the answer's `path` says where the drawing went. `drawing.read` says why with its code: `not_found`, `drawing_damaged`, `drawing_too_large` (over 16 MiB), `not_a_drawing` (a picture or note without a scene) or `io_error` |

### Days without a note

A journal day has a page before it has a file: the journal lists today, "Go to day" opens any
date, a link names a day. Looking at a day never makes its file
(`rust/crates/brulion-app-shell/src/unwritten.rs`). The notes of a week and of a month are the
same: `periodic.open` says where the note is or will be and makes nothing, the page reads as
the week's or month's template filled in for the period, and the first change writes the file.
For a day:

* **Its page is where the note will be** — `journal.dayPage` gives it for a date (the journal's
  own folder and file-name format; a note under another accepted name, such as Logseq's
  `2026_10_14.md`, is that day's page, and no second one is opened beside it).
* **It reads as what it starts with** — the journal template filled in for that day, or nothing.
  `page.read` (the result says `unwritten: true`), `page.backlinks`, `page.outline`,
  `page.richBlocks`, `editor.open`, `editor.blocks`, `stats.summary` and `encryption.status`
  answer for it; `journal.list` shows today that way. The text is filled in once and kept until
  the note is written — a template with the time in it does not change under a block being typed
  into — and made anew when the template or the app's language changed.
* **The first change writes the file**: `editor.command` that changes the text, `page.write`, a
  property set. That is the template with the change, as `quick capture` starts a day
  (`ensure_journal`).
* A page that is no journal day and has no file is `not_found`, as before; so is a day's file
  that is there and cannot be read (it is never taken for an empty day: a write would replace
  it).
* **A day that got an encrypted page meanwhile** (a sync brought it while the empty day was open)
  is `note_encrypted`: the change is refused, and no plain file is made beside that page.

In the window a day is opened by its date through the store's `openJournalDay` ("Go to day", the
palette's yesterday and tomorrow, the calendar's "Open journal"); the page of an unwritten day
has no favourite star, no Delete and a title that cannot be edited — there is no file yet to
keep, delete or rename. `resolve_open_ref` (the remote control's and the CLI's `open`) leads to
the journal for today and to the day's page for any other day.

### A day whose page is encrypted

`journals/2026-12-24.mdenc` is that day's page, under every name a daily note may have
(`brulion_notebook::day_note`, which answers `Plain` or `Encrypted`; a writer gets a path only from
the first). The day's folder on the disk is asked, not only the list of the notebook's files: a page
that a sync brought just now counts, and so do another letter case and another Unicode form of its
name. What is added to such a day is never written in plain text into its page or beside it. Not
covered yet: a page that is made by its name or gets it — from a link or "New page", a rename, a
move or an extract. Each makes a plain page of the day, which is the day's from then on. An import
skips such a day with a warning.

* **What the app adds to a day** — quick capture, `tasks.add`, a set, a plan, its ticks or a weigh-in of the
  gym, a scanned QR text, `page.append` (sharing on Android), the tray's note, the widgets' queue, a `brulion://`
  address — goes into the page while it is unlocked: decrypted in memory, changed and encrypted with
  the note's key, as the editor saves it (`rust/crates/brulion-app-shell/src/open_notes.rs`). The
  10 s in which a closing note takes its last saves are not for these. While it is locked the answer is `note_locked`, with a message in the app's language that names the page;
  nothing is written, and the text stays where it was typed (the widgets' entries in their queue).
* **A version that a sync brings.** Every save of an encrypted note reads the file, changes the text
  and replaces only the encrypted bytes it read (`Vault::write_text_over`), so a version that comes in
  between is not written over. What is added to a day, and an `editor.command` for a part of the note,
  then starts again with that version, three times at most, before it fails with `conflict`. A
  property, the note's mode, an inline passage and `page.unappend` fail with `conflict` at once. A
  version that was there before the call is safe with every change of a part, and with `page.write`
  that has a `baseContent`. `page.write` without it and `replaceSource` are texts for the whole note:
  they replace what is there when they come. A plain day that is encrypted meanwhile is asked for
  anew the same way by what goes through `OpenNotes` (what the app adds to a day). A habit's tick
  and every edit of the plain note itself do not see it when that happens in the
  milliseconds between their read and their write, and write the plain file again.
* **Its history** holds the encrypted file as it was before each change, never the text.
* **The draft of a quick capture for such a day** is in the memory of its window only, not in the
  WebView's storage, which is a file; so is one typed before the window knows what today's page is.
  `web/src/shell/captureDraft.ts` keeps it, with its notebook and its page: it is shown in that
  notebook alone, and neither another target, another day nor a closed dialog lets it onto the disk.
  A draft for a plain day is stored, one for each notebook. When today turns out to be encrypted, or
  the text is meant for it after all, the memory takes it over and the stored one is removed, in the
  window that the user is in: the capture's own window is hidden, never closed, and leaves what the
  dialog of the main window stored alone. (The one draft for all notebooks of the versions up to 0.54
  goes to the notebook whose capture is opened first.) What was typed while the page was open, or
  before it was opened, is hidden when the page's time is
  over, by the app's lock and by another notebook, and is there again once the page is open or was
  decrypted for good (`encryption.decrypted`); a lock by hand (`byHand`) drops it, but not a stored
  text that was only looked at there. What is typed after midnight waits in memory until the new day's
  page is known. The documentation notebook takes no capture, for whatever target: what is typed there
  is for the notebook the user comes back to. A notebook's draft goes with its files
  (`vault.changed` `deleted`, `created`); taken off the list alone (`removed`) or located at another
  place, it keeps its draft. A dictated text
  stays in its bar until the page has it.
* **What waits elsewhere**: an entry of the widgets' queue belongs to the day it was taken down on
  (`added`) while that day's page is encrypted: it goes there once that page is unlocked, also after
  midnight, and never into another day's plain page. Every other entry goes to today, whichever day
  that is when it is taken (one of a plain day that an encrypted, locked today refused, too), also one whose
  day has no encrypted page any more (decrypted, deleted, renamed) or that names no day. A
  picture or file shared on Android is copied into the notebook only when the page can take its link.
* **Who has no key refuses always**: `brulion-cli` and its MCP server (`note_encrypted`, exit 4), an
  extension's `brulion.appendToJournal`, and automations (schedules, webhooks, rules).
* **The index never has its text**, so an added task is in the page and not in Tasks, a set is not in
  the gym's statistics, and a reminder does not ring: a toast says so when one is added.
* **A habit's tick** of that day stays in `.brulion/habits.json` (docs/SYNTAX.md "Habits").
* **A day with both files** — versions up to 0.54 made a plain page beside the encrypted one — is
  its plain page: that is the one the journal, the calendar and links to the date show, so what is
  added goes there. Neither file is deleted, merged or written over. To have one page again, open
  both from the page tree, move the text into the one to keep and delete the other.

The weekly and monthly notes do not know their encrypted pages yet.

### What is typed is never dropped

A block's text is saved when the caret leaves it (`editor.command` `updateBlock`). Five things used
to take typed text away without a word, and no longer do:

* **The editor going away without a blur.** A shortcut to another view (Ctrl+, Ctrl+J, Ctrl+W,
  Ctrl+Tab), a tray action, a notification or a link from outside closes the view with the caret
  still in the block. The block's editor hands its text over when it is unmounted
  (`BlockItem`'s `onDraftOrphaned`), and the outliner saves it into the block of the page it was
  typed for; the "add a block" row's text is saved the same way (`BlockOutliner`). When that save is
  refused and no editor holds the text any more, a toast hands it over (`useSayNotSaved`, below).
* **The block changing under the typing.** `PageEditorSession::sync_from_source` keeps the ids
  of the blocks a change from outside left alone and of the ones it changed where they stand
  (`kept_blocks`), so the block edited is still that block and its editor stays open. The editor
  keeps what is typed when the block's text changes under it, and the save carries the text the
  typing began from (`updateBlock`'s `baseText`). A block that reads neither that nor what was
  typed was changed meanwhile: the shell leaves it as it is and puts what was typed into a new
  block after its subtree — the same kind of block, a task an open one — and names it in the
  result (`draftKeptAs`); the window says so in a toast and, unless the editor was being left,
  goes on editing that block. An editor that stays open after a save (a Vim key, a lock, Home)
  still holds a task as it was typed ("TODO kup"), while the block shows "kup": such a text, sent
  again or typed on from, is taken for what the block reads, marker included
  (`PageEditorSession::put_typed`), not for a change made meanwhile. A block removed under
  the typing (it has left the page, and no command of this outliner took it away): what was typed is
  added as a new block after the nearest block before it that is still there, with a toast, and
  the typing goes on in it.
* **A key pressed while a step is on its way.** Enter, Backspace at the start of a block, Tab, an
  undo are carried out by the shell, and in a long note its answer takes longer than the next
  letters. Each key does what it would have done had the person waited (`OutlineSteps`,
  `web/src/shell/outlineSteps.ts`). After a step that leaves the caret in its text (a join, a Tab, a
  task's box) typing goes on in the field, at once on the screen, and a join takes that text along
  to the block above, with the caret where it was in it. After any other step, and after a second
  one pressed during the first, the keys wait in their order and are pressed again in the field the
  caret is in then. When the block is left meanwhile (another block, another view, the lock), the
  rest is carried out and saved without taking the keyboard back, in the "add a block" row as in a
  block; a step that is refused is said, and the keys after it go into the block as it is. The keys
  pressed in that very block again wait for their end, and a text typed into another block they
  change by then (one they join) is saved with that change in it, not beside it. A word that the
  keyboard corrects while its block is cut is corrected where it is. A note opened again holds
  nothing of what another one, or its earlier visit, had on its way: the texts are kept per visit of a
  page (`BlockTexts`), whatever the blocks' ids are.
* **Android making the window anew** (the navigation mode, a new system palette) with the caret still
  in the block: the plugin has the old page send it (docs/ANDROID.md "A window made anew").
* **Android ending an app left with Home**, or for another app, with the caret still in the field
  ("Left with Home" below).

Three rules keep this simple (`web/src/shell/`):

* **One line for each page in a view** (`PageLine`). What the outliner asks of the shell for a page
  is a job in its line, and begins once the job before it is done. A step is one job, with all that is done for the
  keys behind it. A job waits for the answers to its own commands and for nothing behind it, so no two
  can wait for each other, and a page the shell does not answer about holds up no other page. A block's
  next text is made from what the last save left: the text when it landed, what that was made from
  when it was refused. It is never compared with a text the note did not have, which would put it into
  a new block.
* **A text is on its way once.** While a step is on its way its block's text is the step's
  (`OutlineSteps.ownsText`): a save asked for meanwhile (Home, a suggestion taken) is made once the
  step has landed, of what the field holds then. An edit the editor makes itself (an option of the
  slash menu, a suggestion, the Markdown of a paste, an input rule) is in the field at once, so that a
  command given with it has the text after it, and while the keys wait it is one of them.
* **Only the shell says what a command did.** Its answer names the blocks the command made, took away
  or gave another text (`changes` of `EditorStateResult`). These are kept for a block until its
  editor begins anew from what the block reads (`PageNow`; a view opened while the one before has
  something on its way goes on with that), and a text typed over an older one is sent with both
  changes in it (`mergedOver`), into the block that has the text now. A block that reads otherwise
  without being named was changed by somebody else (another program, a split pane, another window),
  and what was typed is kept beside it. An empty block that Enter made goes away when it is left; what
  is typed into it as it goes makes it anew.

A text that no field shows any more and the note does not have yet is known (`textOnItsWay`,
`draftFlush.ts`): a quit and a lock wait for it, and it is among the unsaved texts until it is
answered.

A place in a text (`splitBlock`'s `offset`, the caret) is counted in what the block reads, without a
task's mark and the blanks a list item's lines lose. The window saves the text first and carries the
place over (`placeInReading`); `pasteMarkdown` brings the text with it, as it was typed, and the shell
does the same (`place_in_reading`, `editor.rs`).

The other open fields of a page (`useTypedField`, `web/src/shell/typedField.ts`) keep what is typed
together with what they showed when the typing began, and as long as nothing is typed there is no
draft: leaving such a field writes nothing, whatever another program changed meanwhile. The typed
text belongs to its field: it is handed over as soon as that field is not shown any more (its row
was removed or filtered out, the property got another type, the view is closed), when the app quits
and before a lock, while the notes' keys are still there. A text that could not be written is in a
toast that stays until it is closed, with "Copy"; for an encrypted note the toast names the field and
the page, never the text (`useSayNotSaved`).

* **A table cell or the formula bar** sends the table it was typed in (`table.mutate`, `setCell`
  with `base`). The shell finds the table and the row by their cells, so a row or a table added
  above moves nothing into a neighbour. A cell that reads otherwise by now stays, and the row as it
  was shown, with what was typed, goes in below it (`draftKeptBeside`, a toast); so does a row that
  was removed. A table is known by a row with text that is still as it was, never by its heading
  alone. When there is none, or the cell's column is gone or has another heading, the call fails
  with `conflict` and nothing is written.
* **A property** sends the value it was made from (`page.setProperty`, `page.deleteProperty`,
  `baseValue`); one changed meanwhile stays. A rename adds the new name with `onlyNew`: a name the
  note has already is refused (`exists`), not written over.
* **The page title** is a rename of the page it was typed for, also when another page is opened
  over it.
* **The Source editors** (a page, a journal day, the properties as YAML) send the text the draft was
  made from ("Writing a whole note") and merge an outside change into it.
  The YAML is also saved when its editor goes away without "Apply"; Escape and "Revert" drop it. A
  locked note shows neither its properties nor their editor. A page or a day that cannot be saved is
  told and asked about ("A Source editor that cannot save", below).

**A Source editor that cannot save.** The Source of a page (also in the split pane and in a window of
its own) and of a journal day saves while it is typed in. A save that is refused (the file is gone or
cannot be written, the disk is full, the note was locked meanwhile) leaves the text on the screen only
(`web/src/shell/sourceSaves.ts`):

* **It is told once for each reason** (the note was locked; it is unlocked, and now the disk is full)
  and stays told, in a toast with "Try again", until a save succeeds or the text is what the note
  reads again. Closing the toast is the user's own act; a save they ask for (Ctrl+S) that is refused
  says it again. While the question below is open, that says it.
* **It is tried again by the clock**, 5 s later and then after twice the time, up to a minute, however
  much is typed meanwhile: a text that was refused always has a next try or a save on its way. Behind
  the app lock nothing is tried or told.
* **It goes into its own note only.** The text stays in the editor when its page is renamed or moved,
  and is saved under the new name (a journal day is asked about before that). Each save names the
  notebook the text was read in (`vaultPath`, "Writing a whole note"): a window that still holds a
  text of the notebook another window closed is refused with `other_vault`, says so, and saves it
  once that notebook is open again ("Each window has its notebook", below).
* **Whoever takes the editor away asks first** (`leaveSources`): another page, view or tab, back and
  forward, a new page, another view of the page or the setting turned off, the split pane, another
  notebook, quitting, closing a note's window. The text is tried once more; when that fails too,
  "Keep editing" stays with it and "Discard" goes without it. In the browser the tab asks with the
  browser's own question. Nothing is asked when no save was refused, so leaving stays as quick as it was: a text
  whose first try fails after its page was left is handed over in a toast with "Copy". So is one
  whose split pane or day goes away by itself (a narrower window, focus mode, the file gone). Behind
  the app lock the quit or the closing is held too, and the lock screen says that some work is not
  saved, naming no note: "Discard unsaved work" goes without it, and the unlock tries it once more and
  asks the question above. A text that gets saved while the question is open closes it, and the user
  goes where they were going; a quit does not go on by itself, as they may be at work in another
  window by then, nor does anything that was asked about drafts as well (below). A deleted note takes
  its text with it. The journal shows its blocks, when the setting was turned off, once the text is
  saved and no day is typed in.
* **On macOS** "Quit Brulion" of the app menu (Cmd+Q), "Quit" in the Dock, and logging out or
  shutting down all ask as the tray's "Quit" does: `app_menu` replaces the app menu's system Quit
  item with Brulion's own (`src-tauri/src/tray.rs`), and because `tao 0.37`'s
  `NSApplicationDelegate` does not implement `applicationShouldTerminate:`,
  `install_macos_terminate_handler` registers `applicationShouldTerminate:` on the delegate's class
  at startup (deferring to `RunEvent::ExitRequested` if a newer `tao` already implements it). When
  the system sends `terminate:` while windows that may hold unsaved text are open, Brulion returns
  `NSTerminateLater` and runs the `brulion://quit-requested` handshake: once every window answers
  `quit_app` (or the 3 s grace period elapses), Brulion replies `YES` via
  `replyToApplicationShouldTerminate:` so logout and shutdown proceed cleanly; if a window has an
  unsaved Source text or draft and calls `quit_hold`, Brulion replies `NO` to cancel termination and
  brings that window forward to ask the user. Desktop `RunEvent::ExitRequested` (`tray::on_exit_requested`
  in `src-tauri/src/lib.rs`) applies the same guard to external `code: None` exit requests while
  letting explicit exit codes (`code: Some(_)`) and approved exits finish without looping.
* **A composition is not cut** (an input method, a dead key, the word an Android keyboard is on;
  `useComposition`). Saves go on during one, and an outside change is merged into the file as ever,
  but neither the text nor the caret of the field is set before it ends. The Enter that ends a
  composition in the page's title does not rename the page.

**A board saves itself** (`web/src/shell/canvasSaves.ts`, `CanvasView`): 450 ms after the last change, a
card that is dragged once it is let go of, and at once when another view, board or notebook is
opened, the app locks, quits or goes to the background. The one merge is the shell's (`canvas.save`
with `base`, above), so every edition does the same:

* What is changed is a draft (`CanvasDraft` in `sessionDrafts.ts`): the board as the user has it and the
  one it was made from. A board changed again before the answer of its save is made from the board
  that was sent; the answer is shown once nothing is unsaved, so it never takes a letter or moves a card
  that is held, nor cuts a composition. A read that began before a save was answered is read once
  more.
* A board with nothing unsaved is read again when the notebook changes and after the unlock
  (`followCanvas`), but not after its own saves, one after every pause in the work: their answer has
  all of it. The event itself says so. The view sends `fromView`, and the `vault.changed` of that save
  has the reason `canvas`; every other change, a new board among them, is `pages` and is followed. The
  tree, the tags and the rest are read once the board is left.
* A field both sides changed is ours, a card deleted on either side is gone, except one that is
  typed into here: it comes back with what was typed.
* Undo puts back what the user did, not the board as it was then (`canvasHistory.ts`): a card another
  device added since stays.
* A save that is refused leaves the draft: told once for each reason, tried again by the clock as a
  Source editor's, after each change of the notebook whichever view is open, and after the unlock. It
  is there when the board is opened again, also while its file cannot be read, goes into its own
  notebook only, and is asked about as the drafts below. It ends with its notebook, and what was told
  of it, too.
* No board is tried while another notebook is open. The shell has that one open, and tells of it,
  before it answers the call that opened it: so an event about another notebook than the store's tries
  and reads no board, and every save names its notebook (`vaultPath`), which the shell refuses with
  `other_vault` when another one is open, as it does for `page.write`.

**Work that is in no file yet.** A drawing before "Save drawing", the sketch of the Canvas view before
"Save to vault" (each notebook has one, `sketchDraftId`), a comment or an answer before it is sent, a
table before it is inserted, a note being written on a PDF, a message to an agent, a new task and the
last changes of a board that could not be saved are drafts in the memory of their window
(`web/src/shell/sessionDrafts.ts`), one map of each kind over all notebooks. They wait there when
their view goes away, and nothing of them is written to the disk, where a draft of an encrypted note
would be in plain text. Whoever ends that memory asks first (`unsavedDrafts`):

* **Quitting and closing a note's window** ask about every draft with something in it, on the screen or
  not, in the same question as the texts that could not be saved: one question names all of it, and
  the notebook of a draft whose notebook is not the open one. "Keep editing" leaves the board, the
  comment and the rest as they are. "Discard" goes without them, and they stay in memory until the
  window ends: when another window is told to stay, the next quit asks about them anew, and a draft
  that changed since is asked about in any case (`letGoOfDrafts`, `keepDraftsAgain`). Closing the main
  window to the tray asks nothing: nothing is lost. A quick capture that must not be stored ("A day
  whose page is encrypted") is such a draft, too: the capture's window hides when it is closed and
  keeps it, and is shown again to ask before a quit.
* **A save that is on its way** (the button was pressed, the shell has not answered: `draftSave`) is
  waited for as the saves of typed texts are, before anything is asked. One that is refused, or takes
  longer than the quit waits, is asked about. A lock and the way to another notebook wait for it too,
  for as long as for a text, because it needs the keys.
* **Only the user's own answer** leaves once drafts were asked about. A draft that is gone from the
  question was saved, or a lock took it, and nothing tells the two apart: when none is left the
  question closes, and the app, the window or the notebook stays.
* **A message to an agent** belongs to its thread, or to the start of a new one, and a thread of
  another computer is not the one of this computer at the same path: each field shows its own text,
  also after its view, its thread or its notebook was left (`usePromptDraft`,
  `web/src/shell/useTypedDrafts.ts`), and so do the start field of another computer and the command
  line of its terminal. A start field is one per project (the list's project filter; on another
  computer, the project it was opened for). Pictures attached to a message stay with it (one still
  being read when the thread is left is not attached), and "@" paths are part of the text. A new
  thread takes what stands in the start field of its project, and in that of all projects where no
  filter is on, together with what was typed while it was being made; one that comes from elsewhere
  meanwhile, or is started for another project, takes none of it (`takeStartFieldAlong`). A thread
  deleted in this window takes its text along; one deleted elsewhere (another device, the command
  line) leaves what stood in its field in memory, where the question still names it. The question
  names a thread by its title and a device by its name.
* **A message on its way** (sent, not answered) is not gone: what waits for the agent is kept
  beside the drafts (`OutgoingLine`), so a view opened again knows of it and starts no second thread,
  and a quit waits for the answer as for a save on its way (`holdQuitFor`) and names what takes
  longer. A refused send puts the text back into its own field, under the title the thread has by
  then, never into that of a thread deleted meanwhile; what is sent after the refusal goes as any
  message. Nothing more is sent to a thread once it is deleted here, or its notebook removed: it
  would be made anew. Once the agent has the message it is no draft, also while the answer is still
  coming (`sendAgentMessage`'s `onThread`).
* **A message for an agent of a paired computer** (docs/CODE.md "A message on its way") is on its way
  until that computer has it (`acp_message_delivery`), also when its new thread is there already: the
  thread shows it, the line moves to the thread's field (`moveOutgoingLine`), and what is written next
  waits behind it. What cannot be sent comes back there with the reason in a toast; so does a message
  that waited for the agent's turn, and a task handed on in the dialog, into the field of the thread made
  for it (`giveBackPrompt`). A message written in the chat pane comes back to the pane while that
  conversation is shown there, else into the field of its thread.
* **A new task** (the Tasks view's quick add field) keeps its text, with its day and reminder, until
  it is added; it is added once, however often Enter is pressed. With nothing typed, a day or a
  reminder chosen goes with the view.
* **Opening another notebook** in the main window keeps the drafts, which are there when their notebook
  is open again. Only the drafts of encrypted notes go, with the keys, so it asks about those; not
  about a quick capture, which is hidden and waits for its page. A note's
  own window drops none and asks nothing then: it stays ("Each window has its notebook").
* **Deleting a note** takes its comments and its table with it once it is deleted. A drawing for it stays,
  as a new drawing for no note (`forgetPageDrafts`).
* **Behind a lock** nothing is named. The app's lock drops the drafts of encrypted notes, as ever, and
  its lock screen holds the quit for the others. The fields of messages and of the new task are empty
  while the app is locked and have their text again after the unlock. A draft hidden because its note's time was over still
  counts, as "a locked note".
* **Without a question:** a browser's tab asks with the browser's own (`beforeunload`). Android ends an
  app in the background without a word, and the drafts are lost with it. Deleting a notebook, or taking
  it off the list, deletes its drafts.

**Left with Home.** On Android the page saves what is typed as soon as it is hidden
(`visibilitychange` in `AndroidPlatformBridge`, `saveOpenFields` in `web/src/shell/draftFlush.ts`):
a block, the "add a block" row, a property's value, name and YAML, a table cell, the title, a cell of
a base, and the Source editors before their autosave. It is the request made when the app quits
(`flushActiveEdits`), with one difference: every field stays open (`keepOpen`).

* The field keeps its text, its caret and a composition, also when the note reads the text another
  way ("TODO kup mleko" is a task that reads "kup mleko"): the block shows that once it is left.
  A property keeps the field of the type it was typed as ("2026-12-25" of "2026-12-25 late" is a
  date for the note), and a base, a filtered or a sorted table keeps its rows as they are, until the
  field is left.
* The text is written once. What is typed next is made from the text saved, and Home again or a blur
  with nothing more typed sends nothing. What is typed on in a property, a cell or the title before
  the save has answered is sent after the answer, which says what it is made from: the text saved, or
  the one before it when the save failed (`leave` in `web/src/shell/typedField.ts`).
* The answer is that the note is written. What is read again after it (the tree, the tasks, the tags,
  the alarms) holds no field up: in a big notebook it takes longer than Android may leave the app
  after Home (`onSaved` of `runEditorCommand`, `readNotebookAgain` in `web/src/store/appStore.ts`).
* The "add a block" row stands for the block it became, which is not listed beside it: typed on, the
  row changes that block; emptied, it takes it away; moved in or out, made a task, or given a paste of
  several blocks, it is that block made anew. That is one command (`insteadOf`) and one undo step:
  when it fails, or the app ends before it, the note still has the block as it was saved.
* The next save of a block replaces the one before it with its markers: `baseText` is then the text as
  it was typed ("- [ ] kup"), which the shell remembers for the block (`PageEditorSession::put_typed`),
  so a list marker is not there twice and a task mark deleted in the editor is deleted in the note.
  Typing kept beside a block changed meanwhile goes on in that new block, while the editor stays
  where it is.
* **A half-typed name of a property renames it**, as a blur does. The value a next name gets is the
  one the property had when the renaming began: names with a type of their own on the way ("alias" of
  "alias street", "tags") make a list of it only while they last. A value another program wrote
  meanwhile is taken instead.
* **A half-typed title renames the file**, as a blur does. The title is the file's name and there is
  no other place in the note to keep it; the field stays, and the next rename starts from the new
  name. An emptied title renames nothing.
* A text that cannot be saved as it is (an unfinished YAML, a number that is not one, a name the note
  has already) stays in its field without a message; leaving the field says why, as always. After a
  save that failed the text is a draft again.
* Escape and "Revert" go back to what was saved then.
* With App Lock's "lock in the background" the text is sent before the lock is asked for.

Not covered: what was typed since the last blur or Home when the app's process ends in front of the
user (a crash, a kill; "When the page's process ends"), and what is no text of a note yet: a tag, link
or list item in the field of a list before Enter, and a form with a button of its own (a new
property; a comment is a draft, above).

### Each window has its notebook

One notebook is open at a time, for all windows, and a page's id is a path in its notebook. A window
that still showed another one would read and write the note of the same name in the open one. The
shell knows the notebook of each window (`src-tauri/src/notebook_windows.rs`):

| Window | When another notebook is opened |
|---|---|
| The main one | opens it itself, also for the command line and the remote control: they show the notebook switcher, and `app command open-docs` is the window's own command (`toggleDocs`) |
| A note's own | closes with its notebook, or stays with a text that could not be saved or a draft |
| Quick capture, the tray's calendar | start again with it (`app.bootstrap`); what is typed into the capture waits for the notebook it was typed in, and the capture shows the draft of the one that is open |

* **One guard for every call.** `rpc` refuses a call about the open notebook with `other_vault`,
  before anything is read or written, when the window is of another one, and when another one was
  opened while the call waited its turn (the main window's calls too). Which methods are not about the
  open notebook is a list in `rust/crates/brulion-app-shell/src/notebook_scope.rs`: the app's lock and
  those that choose a notebook. `tests/notebook_scope.rs` there puts every method of the table on one
  side, so a new one has to be decided; until then it counts as one about the notebook. The native
  commands of a note's window are refused the same way, all but `COMMANDS_ABOUT_THE_APP`.
* **What is typed is saved first.** Before `vault.open`, `vault.create`, `vault.close`, `vault.delete`
  and `vault.openDocs` the shell emits `brulion://notebook-leaving` and waits for the notes' windows
  of the open notebook, at most 3 s. They save as when the app goes to the background
  (`saveOpenFields`): every field stays open, because the notebook may stay too. The main window saves
  its own before it asks for another notebook (`leaveNotebook`), and asks the user about a Source text
  that cannot be saved and about the drafts of encrypted notes.
* **Then a note's window closes**, and the main window says so in a toast. One with a text that could
  not be saved stays (`useNotebookOfWindow` in `PageWindowShell.tsx`): it names its notebook, offers
  to copy the text, and takes no more typing: the field gives up the keyboard, and has it back later.
  It hears nothing of the open notebook but the lock and the theme (`isAboutThisWindow` in
  `appStore.ts`). A text counts whether a field, a dialog or a message has it (`unsavedTexts`,
  `holdsNotSavedText`), and closing the window, or quitting, asks about it first. The text of an
  encrypted note goes with its key: then the window closes, and the main one says that it was lost.
  Once its notebook is open again the text is saved and the window goes on. A note of the same name in
  the other notebook opens in a window of its own (`page_window_label`).
* **One with a draft stays too** (a table; "Work that is in no file yet"), and says so. A table typed for
  an encrypted note is not lost with the key: the window hides it as it does when the note's time is
  over, says that it has work for a locked note, without its name, and that it is there again once that
  notebook is open and the note unlocked. Nothing of it is shown, copied or written meanwhile, and
  closing the window, or quitting, asks first. The app's lock drops it, and the window then closes.
* **A dialog whose text is in no note before its button is pressed** (the table editor, the writing
  assistant, a note made of a passage) says so with `useDialogText` (`web/src/shell/dialogText.ts`).
  It is out of the way while that notebook is not open, and is back with its text afterwards.
* **What the main window could not save** (a block, a title, a property, a table cell, a Source text
  typed while the other notebook was opening) is handed over in a toast with "Copy" once that one is
  open, and goes into no note there. The text of an encrypted note is not: it goes with its key, as
  when the app is locked.
* **Quick capture** puts all of one entry into one notebook. When another is opened between two of its
  calls it stops, says so and keeps the text for the first one. Several tasks are saved one by one: those saved before
  that stay in the first notebook.

### Encrypted notes lock on time

What is open in a session — a remembered password, an open encrypted note, a revealed passage —
locks once none was used for the time set (`encryptionKeyTimeoutMinutes`; with "Ask every time" no
password is remembered and the time is 5 minutes). The shell keeps the time
(`SecurityState::expire_secrets`) and looks at it before every request, so no answer holds a text
whose time is over.

* **What is a use:** opening with a password and saving (the shell sees them), and a key, a click, a
  wheel or a touch in a window while an encrypted text is on its screen (`encryptedNotesIdleMs`).
  Every part of the window that draws such a text says so (`web/src/shell/encryptedTextOnScreen.ts`),
  so typing in another note is none. Reading a page is none either, also when a remembered password
  opens a passage in it: the window reads it by itself after a sync or another program's change.
* **Who asks:** `web/src/shell/useEncryptedNotesLock.ts`, in the main window and in a page's own.
  While something is open, in whichever window, it sends `lock.activity` `encryptedNotes` when the
  shell said to (`encryptedNotesCheckInMs` of `LockStatus`), every 30 s at the latest, and at once
  when the window comes back to the front. A use is told within 5 s and before the time is over, as
  another window may ask first. After the lock it asks once more, when the keys kept for the last
  saves go (below). The event is about the notes alone: App Lock's idle time neither starts nor ends
  with it. Sleep counts: the shell takes the longer of what the wall clock and the monotonic one say.
* **Then** every window gets `encryption.locked`: with `timeOver` when the time was over; without it
  after `encryption.lockNote` (`byHand`, with its `pageId` if it had one; after the app's lock or
  another notebook once more, though nothing is open, for the draft of a quick capture that these
  hid), after the app's lock and when the
  notebook was closed, also when the time was over before that: the windows still keep what is below.
  When the time was over, a window that shows such a text saves what is typed first (after any other
  lock the keys are gone, and the text goes at once); every window takes the
  text out of each place that shows it (`showNotesLocked` in `appStore.ts`; a component's own copies
  go with `encryptionLockRevision`, a dialog made from the text is closed) and reads the locked pages
  back. An answer still on its way then (the outline after an edit, a QR code) puts nothing back,
  and one from before the unlock locks nothing again. The desktop tells its windows at once, also
  when a request that is not the window's (an asset, the tray, the remote control) found the time
  over (`AppBackend::dispatch`).
* **The last saves:** for 10 s after the time was over the keys of the notes that were open are
  kept for writing alone (`editor.command`, `page.write`, properties), so that what was typed before
  is saved, whoever noticed the time first. The answer has `locked: true` and no text. A text for the
  whole note is taken only with the `baseContent` it was made of: made of the empty page a window has
  by then (a dictation, a template), it would replace all the note holds. So `page.write` without it
  and `replaceSource` are refused with `note_locked`. The keys open nothing, and a lock by hand, the
  app's lock or a closed notebook wipes them at once.
* **Vim:** once a key was pressed in an encrypted note, the engine's text, undo, registers, last
  searches and last change go with the next lock (`VimSession::forget_text`), with what other notes
  put there since: a register does not say where it is from. `vim.feed` names the page (`pageId`);
  a key without one counts as the note's. The mode stays: somebody may be typing in another note.
  A key of a note that is locked (the one that finds the time over, one on its way at the lock) is
  answered, and the engine forgets the text it brought at once; one without a page after the lock,
  with the keys of the last saves.
* **A paste is saved once.** While a paste with blocks is on its way, who asks for what is typed
  (`flushActiveEdits`: a lock, a quit) waits for it, and only a paste that fails is saved as the
  text it is. An answer with `locked: true` says that it is in the note.
* **So is what is typed in a block** when Enter, Backspace, Tab or another key that saves it first
  finds the time over: with `locked: true` it is in the note, the key's own step (a split, a merge) is
  not sent into the note that is closing, and the lock does not send the same text again, also when it
  is told within the request that saves (the browser's shell calls its listeners before it answers).
* **What is not in the note yet** — a comment, a drawing or a table (the table editor) being made, a
  text the shell refused — is hidden when the time is over and is there again once the note is
  unlocked: the user did nothing and was asked nothing. A lock by hand, the app's lock and another
  notebook drop it (`lockSecretDrafts`). A text that is refused only after the lock can be copied
  once the note is unlocked, whichever lock it was; the app's lock drops that too.
* **A whole text is made from the one shown.** What adds to a page (a dictated line, a template, a
  drawing from a chat) sends the text it was made from (`useSaveMadeFrom`), and over a locked page
  adds nothing: dictation keeps its text in the bar, the template picker offers a new page only.
* **What was sent to a chat is the chat's.** A passage the user gave to a chat ("Ask AI") is text of
  that chat, in its field or sent, and stays there when the note locks. One no chat has taken yet
  (`pendingAgentPrompt`) goes with the note.

### App Lock in every window

One lock is in front of the main window, a page's own, quick capture and the tray's calendar. Each is
a page with a store of its own, so the shell tells them all: `AppShell::handle_rpc` emits
`lock.changed` `{ locked }` when a request — of any window, or the shell's own — changed the lock,
and the desktop passes it on at once (`AppBackend::dispatch`).

* **A lock** is on the screen of every window with that event. Nothing behind it takes a key
  (`LockScreenOverlay.tsx`), and a page's own window drops the note's name from its title, the
  system's too.
* **An unlock** in one window opens them all. Each asks `lock.status` first and catches up once
  (`readAppLock` in `appStore.ts`): a window that was started locked loads the notebook, any other
  saves what was being typed when the lock came and reads the notebook again. A page's window whose
  note the lock kept from being read reads it then.
* **What was being typed** when another window locked the app stays in its field: a field saves its
  text when it is left, which the locked shell refuses, so the lock screen takes the focus without the
  field hearing of it, and the field is told that it was left once the app is open (`withoutBlur`,
  `tellLeft` in `LockScreenOverlay.tsx`). An encrypted note is the exception: its key and its text
  leave every window with the lock (`encryption.locked` comes with `lock.changed`), and what was typed
  into a block of it and not saved yet goes with them. The window says so in a toast ("What is typed
  is never dropped"). The Source editor's text waits, unseen, for the note's unlock, as after any lock.
* **Quick capture** made behind the lock is told so by the shell (`&locked=1` in its address,
  `open_quick_capture_window`) and has no field before its lock screen, so that a PIN typed at once is
  in no text. What is typed while the notebook loads, after the unlock too, is in the field once
  that is there; it is stored as the draft once today's page is known not to be encrypted. An earlier draft stands before it, as before a text given with a
  link; the window says so and offers to clear it.
* **The idle time** counts a key or a click in any of these windows (`useAppLockActivity.ts`).
* **The remote control** gives a script `state` without names and texts of notes, and refuses
  everything else, also a request that was waiting when the lock came (docs/CLI.md "Remote control").

### Writing a whole note

`page.write` replaces a note's text. A caller that computed the new text from an earlier read
(an AI proposal, a share, an Undo) must not write it over a note changed since, so whole-note
writes are guarded like block edits are (`baseText`, above):

* **Compare-and-swap** — `page.write`'s optional `baseContent` is the text the new `content` was
  made from, as `page.read` gave it (for an encrypted note its decrypted text, for a journal day
  without a note what it starts with). When the note no longer reads as that — line endings
  aside — nothing is written and the call fails with code `conflict`; the error carries
  `conflict: { pageId, currentContent }` (`RpcError::page_conflict`, `PageConflict`), so the
  caller can show the note as it is and diff again. Without `baseContent` the write stays
  unconditional (the editor's own saves, `table.mutate` without a `base`, bulk actions, which read
  and write in one step of the backend), but for an encrypted note that is locked: `note_locked`
  ("Encrypted notes lock on time", "The last saves"). The web client's `RpcCallError` keeps the payload
  (`error.conflict`, `rpcConflictOf`).
* **The notebook** — notes of two notebooks can have the same `pageId` (every one has today's
  journal). `page.write`'s optional `vaultPath` is the notebook the note was read from, as a
  `PageDetail` gives it: while another one is open nothing is written and the call fails with code
  `other_vault`, before any `conflict`. The Source editors send it with every save.
* **Appending** — `page.append` reads the note and writes it back with the text added, in one
  step under the backend's lock: nothing typed in the meantime is lost and no stale copy from
  the window is involved. Trailing blank lines go; `separator: "blankLine"` puts a blank line
  before the text, `"line"` one line break and fills a template's empty last bullet. A journal
  day without a note is started from its template (`created: true`); a note that is there but
  cannot be read fails (`io_error`) and nothing is written — it is never taken for an empty one.
* **Quick capture (`journal.capture`)**, as everything the app adds to a day by itself — `OpenNotes::change_day` (`rust/crates/brulion-app-shell/src/open_notes.rs`) reads the day's page and appends the block via compare-and-swap (`Vault::write_text_over`, up to 3 attempts): if another program changed the journal meanwhile, the block is appended after the newer text instead of overwriting it, and if the file keeps changing it fails with `conflict` (`PageConflict`) without writing. If today's journal file exists and cannot be read, `journal.capture` fails with `io_error` and writes nothing — an unreadable file is never treated as an empty day.
* **Undoing an append** — the result's `undo` (`PageAppendUndo`: `appended`, the exact text
  added; `replaced`, what was taken off the note's end for it; `deleteIfRestoredTo`, set for a
  note the append made) goes back to `page.unappend`, which removes the last occurrence of
  `appended` and puts `replaced` back. Text typed above or below it since stays. When the
  appended text was changed or removed, it fails with `conflict` and writes nothing. A note made
  for the appended text is deleted again when nothing else is left in it (a journal day goes back
  to having no note).

Who uses it:

* **AI "Apply"** (`ai_apply_proposed_change`, `src-tauri/src/ai.rs`; the browser build calls
  `page.write` itself) sends the proposal's `before` as `baseContent` (a new note is created with
  `page.create`, nothing to guard). On a conflict the command answers
  `{ ok: false, conflict: true, currentContent }`; the proposal's card (`ChatChanges`) then says
  the note changed and nothing was written, diffs the proposal against the note as it is now
  (lines typed since show as what applying would remove), and offers "Refresh" (reads the note
  again) and "Apply to current note" (writes with the shown text as the base, so a further change
  is a conflict again); "Reject" dismisses it.
* **Android share** (`web/src/shell/androidShareSave.ts`) appends to the current note and to
  today's journal with `page.append` (a new note is written with its fresh text as
  `baseContent`); the toast's Undo is `page.unappend`, and says so when the shared text was
  changed since and nothing was undone.

### The RPC contract

The Rust types are the contract; the frontend's TypeScript is generated from them.

* **The method table** — `rust/crates/brulion-app-shell/src/methods.rs` lists every method with
  the type its params are read into and the type its result is written from
  (`"page.read" => PageRead(PageIdParams) -> PageDetail`). Each entry makes a marker type
  (`rpc_method::PageRead`) implementing `RpcMethod`, and every arm of `AppShell::handle_rpc` reads
  its params with `parse_params::<rpc_method::X>` and writes its result with
  `reply::<rpc_method::X>`, so an entry whose types differ from what the arm does does not
  compile. `RPC_METHODS` is the table's names. `tests/rpc_contract.rs` calls every method and
  checks the rest: the dispatcher answers each name with its own marker (a debug assertion), the
  params type accepts `{}` exactly when the dispatcher does, and each result is the JSON of the
  table's result type.
* **The generated file** — `web/src/rpc/protocol.generated.ts` holds every payload type, the
  `ShellEvent` union, `RpcMethods` (method → `{ params; result }`) and `RPC_METHOD_NAMES`.
  `brulion-rpc-tsgen` writes it: with `brulion-app-shell`'s `schema` feature every payload derives
  `schemars::JsonSchema`, and a small emitter turns the JSON Schema into TypeScript. The feature is
  off in every shipped build (Tauri, WASM, CLI); only the generator enables it.
* **Two directions** — params are rendered as Rust *reads* them (`#[serde(default)]` or an `Option`
  → an optional key), results and events as Rust *writes* them (`skip_serializing_if` → an optional
  key, a plain `Option<T>` → `T | null`, everything else required). A type used both ways whose two
  renderings differ is emitted twice: `Foo` (written) and `FooInput` (read). Integers are `number`,
  maps `Record<string, T>`, `serde_json::Value` is `unknown`; doc comments become JSDoc.
* **`web/src/rpc/protocol.ts`** — what the rest of `web/` imports: it re-exports the generated
  file and adds only what cannot be generated (`RpcMethodName`, `RpcParams<M>`, `RpcResult<M>`,
  `ShellEventType`, UI-only types).
* **Changing the contract** — change the Rust types (and the table for a new method), then
  regenerate from the repository root:

  ```sh
  (cd rust && cargo run -q -p brulion-rpc-tsgen)
  ```

  `.github/workflows/rust.yml` regenerates the file and fails when it differs from the committed
  one (`git diff --exit-code`); `brulion-rpc-tsgen`'s own test (`cargo test --workspace`) checks
  the same.
* **The mock backend** — `createMockTransport` answers each method with `reply<'method'>(…)`, so
  tsc checks every mock result against the generated result type.
* **Native commands and window events** — the JSON-RPC table covers `rpc` alone; host-only
  Tauri commands and `brulion-android` plugin commands have their own generated contract below
  ("The Tauri command contract"). `tests/scripts/tst_ipc_parity.py` (`script-tests.yml`) reads
  the sources without compiling and fails when a command the frontend invokes (`invoke` or
  `invokeTyped`) is not registered (`generate_handler!`, the Android plugin's `COMMANDS` and
  default permissions), when a call site can send a key the command does not declare (Tauri drops
  it without an error) or cannot send one it requires, when `tauriCommands.generated.ts` is stale,
  when any `nativeBridge/` site falls back to `invoke<unknown>`, and when a `brulion:*` window
  event lacks a dispatcher or a listener; what it cannot read is in its allow-lists with reasons.

### The Tauri command contract

Alongside `protocol.generated.ts` (the `brulion-app-shell` JSON-RPC contract routed through the
single `rpc` command), every host-only Tauri command in `src-tauri/` and every
`brulion-android` plugin command has a generated, compiler-checked TypeScript contract.

* **Boundary between the two contracts** — `brulion-app-shell` JSON-RPC methods
  (`protocol.generated.ts`, generated by `brulion-rpc-tsgen`) are shared across desktop, Android,
  browser WASM, and `brulion-cli`. Host-only Tauri commands (`tauriCommands.generated.ts`,
  generated by `scripts/gen-tauri-commands.py`) cover OS/shell/plugin APIs registered directly
  with Tauri (`src-tauri/src/lib.rs` and `src-tauri/plugins/brulion-android/src/`).
* **The generated file** — `web/src/rpc/tauriCommands.generated.ts` holds every reachable DTO
  type (disambiguating colliding Rust struct names such as `CodeModeDiffHunkDto` and
  `CodeToolsDiffHunkDto`, and importing shared `brulion-app-shell` DTOs from
  `./protocol.generated`), `TauriEmptyArgs`, `TauriCommandMap` (286 app commands + 43
  `plugin:brulion-android|*` commands = 329 commands), `TauriCommandName`,
  `TauriCommandArgs<K>`, and `TauriCommandResult<K>`.
* **Strict failure & serde wire fidelity** — `scripts/gen-tauri-commands.py` uses only the
  Python 3 stdlib (zero new Cargo dependencies, no workspace lockfile churn) and fails loudly on
  any unparseable signature, unsupported `#[serde(...)]` attribute (e.g. `flatten`), unknown Rust
  type, or missing/ambiguous DTO definition — never silently falling back to `unknown`. `Option<T>`
  fields with `#[serde(skip_serializing_if = "Option::is_none")]` emit `field?: T;` on output and
  shared DTOs (omitted rather than `null`, matching `protocol.generated.ts`); shared input+output
  DTOs keep non-`Option` `#[serde(default)]` fields required; fixed-size arrays `[T; N]`
  (`1 <= N <= 8`) emit exact TypeScript tuples.
* **Typed call helper** — `web/src/rpc/nativeBridge/internal.ts` exports
  `invokeTyped(cmd, args?)`, which checks the command name, required vs optional argument keys
  (rejecting excess/typo keys), argument types, and return type at compile time. All in-repo
  `web/src/rpc/nativeBridge/` domain submodules (19 submodules plus `internal.ts`) call `invokeTyped`;
  only the 7 third-party plugin calls (`plugin:dialog|open`, `plugin:opener|*`, whose Rust lives
  outside this repository) stay on raw `invoke`.
* **Changing a Tauri command or DTO** — regenerate from the repository root:

  ```sh
  python3 scripts/gen-tauri-commands.py
  ```

  `tests/scripts/tst_ipc_parity.py` (`script-tests.yml`, also triggered by edits to
  `scripts/gen-tauri-commands.py`, `rust/crates/brulion-app-host/src/keychain.rs`, and
  `rust/crates/brulion-app-host/src/paths.rs`) checks byte-for-byte freshness, verifies every
  import from `./protocol.generated` exists, runs generator self-tests, and forbids loose
  `invoke<unknown>` calls in `web/src/rpc/nativeBridge/`.

## Android plugin `brulion-android`

Android-only plugin `brulion-android` (Rust crate `src-tauri/plugins/brulion-android` + Kotlin).
JS calls `invoke('plugin:brulion-android|<cmd>', args)`; on desktop the commands exist and return
neutral values (`granted: true`, `scheduled: 0`, empty activation).

| Command | Args | Returns |
|---|---|---|
| `has_all_files_access` | – | `{ granted: boolean }` |
| `request_all_files_access` | – | `null` (opens system settings; app re-checks on resume) |
| `notification_permission` | – | `{ granted: boolean }` |
| `request_notification_permission` | – | `{ granted: boolean }` (Android 13+ `POST_NOTIFICATIONS`) |
| `can_schedule_exact` | – | `{ granted: boolean }` |
| `request_exact_alarms` | – | `null` (opens settings on Android 12+) |
| `can_use_full_screen_intent` | – | `{ granted: boolean }` — may alarms open the alarm screen over the lock screen (Android 14+ `canUseFullScreenIntent()`; `true` below) |
| `request_full_screen_intent` | – | `null` (Android 14+ when not granted: opens "Full-screen notifications" settings, fallback the app's notification settings; app re-checks on resume) |
| `is_ignoring_battery_optimizations` | – | `{ granted: boolean }` — whether Android excludes Brulion from battery optimisations (`PowerManager.isIgnoringBatteryOptimizations`; `true` on desktop) |
| `open_battery_optimization_settings` | – | `null` — opens Android's system battery-optimisation list (`ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS`, fallback app details; no manifest permission; app re-checks on resume) |
| `schedule_reminders` | `{ items: AndroidReminder[]; settings?: AndroidReminderSettings }` | `{ scheduled: number; exact: boolean }` — replaces the whole set; `settings` (the app's reminder settings) are applied natively first, a field left out keeps what the phone has |
| `open_notification_channel` | `{ channel: "reminders" \| "alarms" \| "missed-alarms" }` | `null` — opens Android 8+ system notification channel settings for the chosen Brulion channel (no-op on desktop) |
| `take_activation` | – | `{ path?: string; line?: number }` — notification tap that opened the app (cleared on read) |
| `set_system_bars` | `{ light: boolean; background?: string }` | `null` — aligns Android edge-to-edge status/navigation bar icon contrast and WebView/window background with Brulion's active dark or light theme |
| `set_back_handler_enabled` | `{ enabled: boolean }` | `null` — enables/disables native Android `OnBackPressedCallback` interception so Back closes in-app overlays/history when `true` and allows native predictive-back exit on the root screen when `false` |
| `publish_widget_snapshot` | `{ json: string }` | `{ updated: boolean; tasksWidgets: number; calendarWidgets: number; notesWidgets: number }` — writes v1 widget snapshot JSON to `WidgetStore` and updates `TasksWidget`, `CalendarWidget`, and `NotesWidget` |
| `take_widget_inbox` | `{ vault?: string }` | `{ actionsJson: string; doneItems: { id: string; path: string; line: number; title: string }[]; pendingCount: number }` — reads the quick-add items (`WidgetInbox`) and task completions (`DoneQueue`) queued for the notebook `vault` (the snapshot's `vault.id`, i.e. its path; every notebook's without it). Nothing is removed: `ack_widget_inbox` does that |
| `ack_widget_inbox` | `{ ids: string[] }` | `{ removed: number }` — removes the entries with these `id`s (as `take_widget_inbox` gave them) from the queues, once `widgets.applyInbox` named them in `appliedIds` or the user discarded them |
| `widget_status` | `{ vault?: string }` | `{ tasksCount: number; calendarCount: number; notesCount: number; pendingInbox: number; lastPublishedAt?: string }` — reports placed home-screen widgets and how many inbox entries wait for the notebook `vault` |
| `take_share_payload` | – | `{ json?: string }` — reads and clears a pending Share Target payload queued by `ShareActivity` |
| `take_automation_uri` | – | `{ uri?: string }` — reads and clears a pending `brulion://` or Tasker `RUN` URI from `AutomationActivity` |
| `refresh_shortcuts` | `{ todayLabel?: string; noteLabel?: string; taskLabel?: string; searchLabel?: string }` | `{ count: number }` — updates Android long-press launcher shortcuts (`today`, `note`, `task`, `search`) |
| `set_secure_window` | `{ secure: boolean; hideRecents?: boolean }` | `null` — applies `FLAG_SECURE` and Android 13+ `setRecentsScreenshotEnabled` (`AppLock`) |
| `is_device_secure` | – | `{ granted: boolean }` — whether Android 10+ device screen lock / biometrics is enrolled |
| `authenticate_biometric` | `{ title: string; subtitle?: string; cancelLabel?: string }` | `{ ok: boolean; error?: string; code?: string }` — opens framework `BiometricPrompt` (biometrics or device credential) |
| `copy_sensitive_clipboard` | `{ text: string }` | `null` — copies text marked `ClipDescription.EXTRA_IS_SENSITIVE` on Android 13+ (the system then shows no preview of it); what the page's `copySecret` uses on Android. On the desktop this command of the plugin does nothing: there the app's own `clipboard_copy_secret` copies |
| `schedule_background_check` | `{ enabled: boolean; intervalMinutes?: number }` | `{ scheduled: boolean; lastRunAt?: string; lastResult?: string }` — schedules/cancels periodic `BackgroundCheckJob` via `JobScheduler` |
| `run_background_check_now` | – | `{ ok: boolean; ranAt: string; summary: string }` — triggers an immediate background check pass (reminders + widget refresh) |
| `set_agent_service` | `{ active: boolean; title?: string; body?: string; stop?: string; kind?: string; count?: number }` | `{ running: boolean }` — starts or stops the `AgentService` foreground service keeping AI/ACP sessions alive with screen off; `stop` is its Stop button's label (the plugin's own when left out) |
| `pick_saf_tree` | – | `{ uri?: string; displayName?: string; cancelled: boolean }` — opens Android `ACTION_OPEN_DOCUMENT_TREE` and persists read/write grant |
| `saf_list_tree` | `{ treeUri: string }` | `{ json: string }` — lists a picked SAF document tree (`Documents.kt` / `TreeFolder.kt`) |
| `saf_sync_folder` | `{ treeUri: string; localDir: string; direction?: string }` | `{ copiedToLocal: number; copiedToTree: number; deleted: number; syncedAt: string; error?: string }` — syncs a picked SAF folder with a local notebook directory (`TreeFolder.kt`) |
| `pick_ringtone` | `{ kind: "reminder" \| "alarm"; currentUri?: string }` | `{ mode: string; uri: string; title: string; cancelled: boolean }` — opens the Android system ringtone picker (`ReminderSounds.kt`) |
| `open_with_file` | `{ path: string; mime?: string }` | `{ status: "started" \| "copying" \| "no_app" \| "failed" }` — opens a file in another Android app via `FileProvider` (`OpenWith.kt`) |
| `copy_image_clipboard` | `{ path: string; mime?: string; label?: string }` | `{ ok: boolean; status: "copied" \| "failed"; error?: string }` — places an image file on Android's `ClipboardManager` via `BrulionFileProvider` `content://` URI (`MediaShare.kt`) |
| `share_file` | `{ path: string; mime?: string; title?: string; chooserTitle?: string }` | `{ status: "started" \| "no_app" \| "failed" }` — launches Android's native `ACTION_SEND` Sharesheet with thumbnail preview (`clipData`) and scoped read grant (`MediaShare.kt`) |
| `print_pdf` | `{ path: string; jobName?: string }` | `{ started: boolean }` — opens Android's native print dialog for a PDF (`PdfPrint.kt`) |
| `capture_camera_photo` | `{ destDir: string }` | `{ path?: string; cancelled: boolean }` — captures a photo with the device camera into `destDir` (`CameraPhotos.kt`) |
| `encode_wav_to_m4a` | `{ wavPath: string; m4aPath: string }` | `{ ok: boolean; error?: string }` — hardware-encodes a PCM WAV recording into M4A/AAC (`AudioEncoder.kt`) |
| `native_spell_check` | `{ language: string; text: string }` | `{ suggestionsJson: string }` — queries Android's `TextServicesManager` spell checker (`SpellCheck.kt`) |
| `is_play_build` | – | `{ granted: boolean }` — `true` on Google Play builds (SAF manifest overlay without `MANAGE_EXTERNAL_STORAGE`), `false` on Direct/desktop |

`AndroidReminder = { id: number /* int32; a uint32 is wrapped into int32 */; title: string; body: string; at: number /* epoch ms */; alarm: boolean; path: string; line: number; ringMinutes?: number /* alarms: ring time, default 10, clamped to 1–60 */ }`.

`AndroidReminderSettings = { snoozeMinutes?: number /* "Snooze" length and its button's label, clamped to 1–120 */; notifyMissed?: boolean /* show reminders that came due while the phone was off */; reminderSound?: "default" | "custom" | "vibrate" | "silent"; alarmSound?: "default" | "custom" | "vibrate" | "silent" /* silent / vibrate take the sound off the notification channel, default / custom bring the user's ringtone back */ }`.

The plugin also emits the events `notification-activated` `{ path, line }`, `share-received` `{ json }`, `automation-uri` `{ uri }`, `widget-inbox-updated` `{ pendingCount }`, and `agent-stop-requested` `{}` — Stop tapped in the `AgentService` notification (listen with
`addPluginListener('brulion-android', '<event>', cb)`).

## Typed text on macOS

macOS makes a long dash of a typed `--` and curly quotes of straight ones, in every field of a
WKWebView that does not turn spell checking off. That breaks what is syntax in Brulion: a CSS
snippet, an agent's command line, a query, a path. The app turns both off for itself before its first
window (`src-tauri/src/typed_text_macos.rs`: the user defaults `WebAutomaticDashSubstitutionEnabled`
and `WebAutomaticQuoteSubstitutionEnabled`; `defaults write` still wins). The words a user has the
system replace, and Brulion's own input rules in notes, work as before.
`tests/desktop/ui-zoom.test.mjs` types a snippet with both.

## Desktop spell-check dictionaries

Desktop packages (Linux, Windows, macOS) bundle three Hunspell `.aff`/`.dic` dictionaries in
`src-tauri/resources/dictionaries/` (`en_US`, `pl_PL`, and `de_DE`, copied into Tauri's resource
directory as `dictionaries/` via `bundle.resources` in `src-tauri/tauri.conf.json`), so spell
checking works out of the box without installing system dictionaries. On Android and iOS,
`desktop_spell_dictionary_dirs()` (`src-tauri/src/backend.rs`) returns an empty list and spelling is
handled by the WebView / `brulion-android`'s `native_spell_check`.

`brulion_spell::system_dictionary_dirs` (`rust/crates/brulion-spell/src/dictionaries.rs`) searches
directories in the following priority order (deduplicated; `:`-separated on Unix, `;`-separated on
Windows):

1. `DICPATH`
2. `BRULION_SPELL_DICTIONARY_DIRS`
3. Bundled dictionary folders relative to the running executable (`bundled_dictionary_dirs`:
   `<app_dir>/dictionaries`, `<app_dir>/resources/dictionaries`, `<app_dir>/../Resources/dictionaries`
   on macOS, `<app_dir>/../lib/{Brulion,brulion}/dictionaries` on Linux `.deb`/`.rpm`/AppImage/Nix,
   and `<app_dir>/../share/brulion/dictionaries`), followed by `<app_dir>/../share/hunspell`
4. `$XDG_DATA_HOME` (default `~/.local/share`) and `$XDG_DATA_DIRS` (`hunspell/`, `myspell/`,
   `myspell/dicts/`)
5. Platform system locations and LibreOffice `dict-*` extension folders (Linux/BSD NixOS profiles
   `/run/current-system/sw/share/{hunspell,myspell}`, `~/.nix-profile/share/…`,
   `/etc/profiles/per-user/$USER/share/…`, `/nix/var/nix/profiles/default/share/hunspell`,
   `/usr/share/{hunspell,myspell,myspell/dicts}`, `/usr/local/share/{hunspell,myspell}`,
   `/usr/lib/{Brulion,brulion}/dictionaries`, `/usr/share/brulion/dictionaries`, and LibreOffice;
   macOS `~/Library/Spelling`, `/Library/Spelling`, and LibreOffice; Windows
   `%APPDATA%`/`%LOCALAPPDATA%\hunspell` and LibreOffice).

For each primary language subtag, `find_dictionaries` chooses the best-ranked dictionary name
(`pl_PL` for `pl`; `en_US` > `en_GB` > `en_CA` > `en_AU` for `en`; `de_DE` > `de_AT` > `de_CH` for
`de`) and breaks ties by the earliest directory — so user overrides (`DICPATH` /
`BRULION_SPELL_DICTIONARY_DIRS`) win over bundled dictionaries, bundled `en_US`/`pl_PL`/`de_DE` win
over system copies of those same dictionaries, and system dictionaries for other languages are still
discovered. At startup `src-tauri/src/backend.rs` logs the discovered dictionaries (or every folder
inspected when none are found) on a `spell: …` diagnostics line.

Setting `BRULION_SPELL_BUNDLED_ONLY` to `1`, `true`, or `yes` (case-insensitive) restricts
`system_dictionary_dirs` strictly to `bundled_dictionary_dirs`, ignoring `DICPATH`,
`BRULION_SPELL_DICTIONARY_DIRS`, XDG, and system directories. `tests/desktop/spell-dictionaries.test.mjs`
uses it to verify that the packaged `en_US`/`pl_PL`/`de_DE` dictionaries alone underline
misspellings (even when the binary lives in a folder containing Polish diacritics).

`spell.check` and `spell.checkBatch` (up to 256 texts / 512 KiB per batch, sharing one `SpellChecker` and per-word lookup verdict map across all entries) only look words up — each distinct word once, against the dictionaries,
the personal dictionary and the notebook's titles and tags (normalised once per index state,
`SpellState::personal_words`, invalidated on index/dictionary/vault changes and cleared immediately on App Lock and encrypted-note locks) — and return the marks without corrections. The corrections of one
word come from `spell.suggest` when the spelling popover opens (Hunspell's search costs about
150 ms a word in a release build, 0.8 s in a debug one; computing it for every mark froze the app on
notes with many unknown words). The shell remembers the answers per word and languages (256 words,
forgotten when the dictionaries, the languages or the word lists change). The desktop app runs the
search without holding the backend (`spell_suggest_without_holding` in `src-tauri/src/backend.rs`,
over `AppShell::plan_spell_suggest` / `finish_spell_suggest`), so saving and opening pages do not
wait for it; the browser shell, the CLI and the remote control answer it in one step (`handle_rpc`).
`tests/desktop/spell-unknown-words.test.mjs` opens a note with 49 copies of one unknown word and 40
different ones and picks a correction from the popover.

## Upgrading from the Qt app

When the Tauri v2 shell starts for the first time on a profile (`shell-state.json` has no `lastVault`
and `legacyQtImported` is not set), `src-tauri/src/legacy_qt.rs` performs a one-time migration from
Brulion `<= v0.38.x` (C++/Qt):

- **Settings file (`Brulion.ini`):** locates the legacy `QSettings` INI file for the active profile
  (`Brulion` or `Brulion-<profile>`) via `brulion-qsettings` and `brulion-ipc::profile`:
  `$XDG_CONFIG_HOME/Brulion/Brulion.ini` (fallback `~/.config/Brulion/Brulion.ini`) on Linux,
  `%APPDATA%\Brulion\Brulion.ini` on Windows, `~/.config/Brulion/Brulion.ini` (plus
  `~/Library/Preferences/Brulion/Brulion.ini`) on macOS, and
  `<filesDir>/settings/Brulion/Brulion.ini` / `<filesDir>/.config/Brulion/Brulion.ini` on Android
  (where `<filesDir>` is `<app_data_dir>/files` relative to Tauri's `activity.dataDir`).
- **Notebooks:** imports `vaults/current` (when the directory exists) and `vaults/recent`
  (`@Variant(...)` list of maps, existing directories only, order preserved, capped at
  `MAX_RECENT_VAULTS`), opening the imported notebook without creating an empty default `~/Brulion`.
  On Android, if no INI notebook is found, startup falls back to the first existing folder with
  `.md` notes among `<filesDir>/Brulion`, `<filesDir>/Przykładowy brulion`,
  `<filesDir>/Sample notebook`, `<filesDir>/Beispiel-Notizbuch`, and `/storage/emulated/0/Brulion`.
- **Settings & theme:** imports matching 1:1 preferences (UI language, theme mode
  `system`/`light`/`dark`, accent & custom colour, surfaces, fonts, density, scale, editor options,
  reminders, and `closeToTray`), ignoring unknown keys. Fresh installs default to `themeMode:
  "system"` so desktop and Android automatically follow the OS light/dark theme.
- **Run-once guarantee:** records `"legacyQtImported": true` in `shell-state.json` so the migration
  never runs twice and never overrides a later user choice.

## Device state

A notebook's **device state** is what this device alone keeps of it, no part of the notes and
never sent by Brulion's sync: the version history (`history/`), the local store (`store.json`: trash metadata, sync
bookkeeping, the backups' folder, flashcard schedules, saved task queries, favourites), the App Lock's file (`applock.json`) and the index cache
(`index-cache.bin`).

* **On a computer and Android: `<app data>/vaults/<id>`.** `brulion_notebook::device_state_path`, `<id>`
  being the FNV-1a 64 of the notebook folder's canonical path (`Vault::id_for_path`).
  * On a **computer**, `<app data>` is the data folder `brulion-cli` computes for the same profile
    (`brulion_ipc::profile::app_data_dir`, not Tauri's own `app_data_dir`):
    `~/.local/share/Brulion/Brulion/vaults/<id>` on Linux,
    `%LOCALAPPDATA%\Brulion\Brulion\vaults\<id>` on Windows,
    `~/Library/Application Support/Brulion/Brulion/vaults/<id>` on macOS (`$XDG_DATA_HOME` wins
    where it is set; `Brulion-<name>` in a profile).
  * On **Android**, `<app data>` is Tauri's private `app.path().app_data_dir()`
    (`Context.getDataDir()`, backup domain `root`), keeping `applock.json`, `store.json`, version
    history, and `index-cache.bin` in private app storage instead of inside a synced notebook
    folder's `.brulion/state`. `brulion_backup_rules.xml` and
    `brulion_data_extraction_rules.xml` exclude `vaults` from Android Auto Backup and
    device-to-device transfer (docs/PRIVACY.md), keeping it on the device and out of the 25 MB
    cloud backup quota.
  * The folder is the user's alone (`0700`, `brulion_notebook::keep_device_state_private`), and it
    goes with the notebook when that is deleted with its files (`vault.delete` with `deleteFiles`):
    a notebook made at that path later inherits neither its history nor its App Lock. It follows
    the folder's path: a notebook moved or renamed outside the app starts a new one.
* **One folder with `brulion-cli` (desktop).** The app (`src-tauri/src/backend.rs`
  `device_state_config` → `ShellConfig::device_state` → `brulion-app-shell`'s `device_state.rs`)
  and the command line (docs/CLI.md "The notebook") resolve the same folder for a notebook, so a
  version saved by one is listed by the other (`history.list`, `brulion-cli history list`), the
  local store is one, the command line's write lock (`cli.lock`) is where the app's state is, and
  both read one `index-cache.bin` — whose identity names the version and the time zone the same way
  in both (`brulion_notebook::index_cache_app_identity`).
* **In the browser (and fallback): `<notebook>/.brulion/state`.** A host that names no data
  folder (`ShellConfig::device_state: None`) keeps the state in the notebook's own
  `.brulion/state/`: the browser build, whose notebook lives in memory; tests; and iOS. On desktop
  and Android the app falls back to it as well when the folder cannot be made in the app's data
  (the notebook's history must not fail with it) and for a notebook that holds the app's data
  folder. Brulion's sync engine never sends `.brulion/state/`, and the Syncthing ignore template
  lists it. This host's semantic search index (`.brulion/state/semantic-index.bin`,
  `semantic-meta.json`) is read by the notebook's path and stays there on every platform.
* **When the local store is written.** `brulion_vault::LocalStore` keeps a change in memory;
  `brulion-app-shell` writes it (`device_store.rs`) at the end of every request that changed it
  (`AppShell::handle_rpc`), before the request is answered, whichever module made the change:
  flashcard schedules (`shell/flashcards/…`, `flashcards.newPerDay`, `flashcards.desiredRetention`),
  saved task queries, favourites, the backups' settings, canvas titles, extension settings, trash
  metadata. A request that changes nothing writes nothing. So a
  change survives the app being quit, ended (SIGTERM, SIGKILL) a moment later, a switch of
  notebook (the store is written before another one opens) and Android ending the app in the
  background. The desktop and Android host also asks for a save (`AppShell::save_device_store`)
  when the app goes to the background or to the tray and when it ends, and its index cache keeper
  thread retries a failed save (`AppShell::retry_device_store`); the toasts of these saves outside
  a request are sent to the window by the thread that made them. A save that fails (a read-only
  folder, a full disk) keeps the changes, never fails the request whose Markdown was already
  written, is shown once as a toast until a save succeeds again (not at every call; "saved again"
  then), is logged, and is tried again at the first request 5 s later. `extensions.setSetting` and
  `extensions.resetSettings` save at once and answer a failed save with its error instead of a
  toast; the refused change is taken back (not saved later; the key's value is again what the
  file says), and that answer tells no one of other unsaved changes, so their failure is still
  shown. When the notebook is loaded again (its files changed under the app) or closed while its
  saves fail, the unsaved changes are not lost with its store: they are kept by the store file's
  path, given to the next store of that file (the same notebook loaded again, or opened again
  later), and written on their own at the host's saves while no store of it is open (tried again
  at most every 60 s); only an app that ends before the disk is writable again loses them (the
  user was told). A notebook deleted with its files (`vault.delete` with `deleteFiles`) drops
  them. While the notebook's folder is not there (moved away, a drive unplugged for a while)
  nothing is read or made for it; they are written once it is back. A store file that
  is not JSON is set aside as `store.json.corrupt` with a toast. The write is one atomic save of the whole file (about 1 MB
  for 5000 rated cards: about 5 ms on an NVMe disk, the request holding the shell meanwhile, as a
  note's save does). Before saving, the store reads the file again and, when another writer of the
  file changed it — `brulion-cli` on the same notebook, the WASM plugin runtime's own vault
  (`src-tauri/src/extensions_vm/session.rs`, which saves `brulion.setSetting` at once) —, applies only its
  own pending changes on top, so both sides' keys are kept. Known limits: there is no lock
  between two processes saving the file at the same moment (the later rename wins, as before —
  each re-reads the file just before writing, which makes it rare), and the save, its fsync
  included, is made while the request holds the shell. A change still pending (a failed save)
  wins over a newer value of the same key that `brulion-cli` or the WASM plugin runtime saved meanwhile. Up to version 0.53 the store was written only when the notebook was
  closed or the shell dropped, which a quit, killed or backgrounded app never did reliably.
* **Upgrading.** Earlier versions kept the state in `<notebook>/.brulion/state/` (desktop up to
  version 0.48, Android before private app-data storage). Opening a notebook on either desktop or
  Android moves it (`device_state.rs` `adopt_notebook_state`), before anything is read from it: the
  version history is merged with any existing history in app data (`History::adopt`: each page's
  versions in the order of their times), the local store's keys are added to the store there (a key
  both have keeps the value there), `applock.json` and every other file or folder moves unless one
  of its name is there already — such a file stays in the notebook, nothing in the app's data is
  ever replaced —, and the old `index-cache.bin` is dropped (it is built again). What cannot be
  moved is logged and tried again at the next open; `.brulion/state/` is removed once it is empty.
  `brulion-cli` never moves that folder: an app of an earlier version may still be using it.

### Damaged files in `.brulion`

The ticks of the habits (`.brulion/habits.json`), the user's macros (`.brulion/macros.json`) and
the approvals of extensions (`.brulion/ext-approvals.json`) are written nowhere else, so
`brulion-app-shell` reads them through one module (`store_file.rs`) that never takes a damaged file
for one that is not there:

* **No file, or an empty one**, is an empty store.
* **A file that cannot be read** — cut off, no JSON, another shape, over the size limit, refused by
  the file system — stays as it is. `habits.summary` answers with no habits and `macros.list` with
  the built-in macros alone, each with `fileProblem`: what to tell the user, in the interface's
  language. Every change of it is refused (`store_unreadable`, the same words), and so is
  `extensions.approvalReview`; nothing counts as approved. A file whose `lstat` fails as well is
  taken for a missing one only when the listing of its folder does not have it. A tick refused for
  the file writes no line into the day's note either, and a daily note with a done or skipped check
  is not encrypted meanwhile: its days would have no place in the file. One that is deleted, moved or
  renamed takes its checks along, into the trash or under its new name. The Habits view and the
  Macros window show the message in place of an empty list, with "Try again"; a macro that is open in
  the window stays there as it was last read, with what was typed into it.
* **One value that is not understood** — a hand edit, a newer Brulion on another device — costs that
  value: its habit, macro or approval has the default there (the schedule of a habit defined in a
  note is the note's), and an entry without what it needs is left out. Both are written back as they
  were until that value is changed here; days that come from the checks in the notes go beside what
  was not understood in a habit's list of days.
* **A change** replaces the file whole or not at all (a temporary file, then a rename), and only the
  file it was made to: one that another program wrote in between (a sync) is read again and the
  change made to that, once; when it changed again, the change is refused (`store_changed`).
* **What is written can be read again**: a change that would take the file past its size limit
  (4 MiB for the habits, 2 MiB for the others) is refused (`store_too_large`). Of the approvals only
  the hashes must have room: the approved code, which the next version is compared with, is kept up
  to 1 MiB in all, each version once and the newest first; an extension whose code had no room is
  shown whole when it changes, and the dialog says why (`approvedCodeGone`).

This device's `applock.json` is read through the same module, but one with nothing in it, or without
its `enabled` or `pinHash`, is a damaged one too: Brulion writes both also when there is no PIN. When
the file cannot be read the notebook opens without a PIN, as nothing could unlock it, and
`lock.status` answers with `fileProblem` — state, not an event, as the events of a start are dropped
before the interface listens — until there is a new PIN or the file can be read. The interface shows
it once each time such a notebook opens, as a toast that stays until it is closed or the App Lock
window is opened, which says the same. Only a new PIN takes the file's place: any other
`lock.configure` is refused (`store_unreadable`), and one whose file cannot be written changes
nothing of the lock. A refresh of the open notebook keeps the PIN it has. Of the other values one
that is not understood has its default and is not written back; that of `lockOnStart` is to lock.

## The cold start

`.setup(...)` (`src-tauri/src/lib.rs`) is kept short so the window and its WebView load while the
notebook opens:

1. `shell-state.json` is read and parsed once (`paths::StartupShellState`); the vault history,
   integrations, automation (with the MCP and Chat Hooks servers), Code mode and desktop sections
   each go to their runtime from that one read (it used to be read six times).
2. The hidden main window (`visible: false`, `backgroundColor: "#08080a"` in `tauri.conf.json`)
   gets the active theme's ground colour (`--brulion-bg-rail`, matching `web/src/styles/app.css`)
   applied to both the native window and WebView before reveal (`tray::prepare_main_window_at_start`),
   and is revealed once the frontend hydrates that theme and paints its first frame
   (`desktop_get_startup_theme` → `desktop_mark_first_paint`, both bypassing `StartupGate`), with
   a bounded 1.5 s safety fallback timer (`FIRST_PAINT_REVEAL_FALLBACK`) so the window never stays
   hidden if script loading fails (unless `--hidden`).
3. Opening and indexing the notebook (`AppBackend::with_persisted_and_legacy`, the legacy Qt
   import when it is due) runs on the `brulion-startup` thread. The rest of the setup — managing
   every runtime state in the order it always had, the reminders, the webhook, MCP and hook
   servers, the tray (its menu in the saved language), the remote control and the deep links —
   follows on the main thread once the notebook is open (`finish_setup`).
4. The startup gate (`src-tauri/src/startup.rs`) holds **every** IPC command that arrives before
   then: the app's invoke handler (`startup::gated_handler`) queues it and runs the queue in
   order on the main thread as the gate opens, so no command meets state that is not managed yet.
   If the setup fails, each queued command is rejected with the reason instead of waiting.
5. Opening the notebook no longer builds the full-text index (about a quarter of the open): a
   search builds what is missing on the spot, and the `brulion-search-warmup` thread builds the
   rest in 8 ms steps 1.5 s after the start (`AppShell::warm_search_index`).
6. The index of the notebook comes from its **index cache**
   (`<device state>/index-cache.bin`, `brulion-app-shell`'s `index_cache.rs` over
   `brulion-notebook`'s `IndexLoader`): only the notes that changed, appeared or were rewritten
   since the cache was written are parsed, and the full-text index is taken from the cache's
   section, so the warm-up of step 5 has only those notes left ("The index cache" below).

Each start logs its timeline to the diagnostics log (Settings → Logs) and to stderr:

```text
startup: index: 3000 notes, 3000 from the index cache, 0 parsed (cache used; full-text index from the cache) in 247 ms
startup: setup: config 0.4 ms, runtimes 0.1 ms, backend 2530.9 ms, reminders 0.2 ms, services 0.0 ms, queued-commands 0.3 ms, after-ready 55.3 ms; total 2587.1 ms (began 306.1 ms after start)
startup: 1 command(s) arrived before the notebook was open; the first waited 2324.1 ms
startup: first app.bootstrap answered 2909.8 ms after start (waited for setup 0.0 ms, dispatch 71.8 ms)
startup: full-text index built in the background in <n> steps (<ms> ms)
startup: index cache saved: 4.8 MB in 52 ms
```

The WebView adds its side once the app is interactive (`web/src/shell/startupTiming.ts`:
`startup: webview interactive … ms after navigation start (script …, runtime …)`) and leaves the
marks `brulion:boot`, `brulion:runtime` and `brulion:interactive` on the Performance timeline,
which the Android E2E lane reads and prints with its cold-start time.

### The index cache

`index-cache.bin` holds every note's parse and the full-text index (the format of
`brulion-index`'s `indexcache.rs`, docs/PERFORMANCE.md "L2 — the index cache"). It lives in the
notebook's device state folder ("Device state": outside the notebook in `<app data>/vaults/<id>` on
desktop and Android, and shared with `brulion-cli` on desktop — each reads the file the other
wrote), and can be deleted at any time: the
next start parses everything and writes it again.

**Reading** (every open of a notebook, also when it is loaded again after another program changed
its files). Each note is still read once — the cache holds a parse as offsets into the note's text
— and its record is used only when the size and the 64-bit content key of the text just read
match; any other note is parsed. The whole file is refused, and every note parsed as on a first
start, when it is missing, cut short, fails a checksum, or was written for another notebook
(vault id), another parse configuration (journals folder, journal file format, default reminder
time), another parser, full-text or app version, or another time zone (`:LOGBOOK:` clocks are
measured in local time). A refused or damaged cache never fails the open. The `startup: index:`
line says what happened: `cache used`, `cache absent`, `cache invalid: <reason>` or `cache none`
(switched off).

**Writing** never happens in an IPC command. `brulion-app-shell` only decides when the file is
due (`AppShell::index_cache_step`, on the host's clock) and takes the snapshot of the index in
slices of a few milliseconds; `src-tauri/src/index_cache.rs` supplies the rest:

- the `brulion-index-cache-keeper` thread asks the shell for its next step: a first save 5 s
  after an open that had to parse notes (it waits up to 5 s more for the full-text warm-up, so
  the cache has its full-text section), then at the latest 10 minutes after the first change not
  saved yet — never after every pause in typing; a reload of the open notebook keeps the time
  already set;
- the encoding and the atomic write (a temp file renamed into place) run on a
  `brulion-index-cache` thread, without the backend's lock;
- going to the background writes at once what changed: on Android when the activity pauses
  (`WindowEvent::Suspended`), on desktop when the window hides to the tray; the end of the app
  (`RunEvent::Exit`) writes and waits for the write; closing a notebook or opening another one
  takes the snapshot of the one left;
- the folder watcher never reports the file (`paths::INDEX_CACHE_REL`): written from a thread, no
  command's own-write echo covers it, and a report would load the notebook again;
- no file for notebooks under 200 notes (the guide, a new notebook) or above 256 MB; a failed
  write is logged (`index cache not saved: …`) and changes nothing else.

`BRULION_NO_INDEX_CACHE=1` starts the app without the cache (nothing read, nothing written), as
it does for `brulion-cli`. The browser build keeps none: its notebook lives in memory and is
stored as one snapshot (`ShellConfig::index_cache` is `None` there).

## When the page's process ends

A WebView draws its page in a process of its own. When that process crashes, or the WebView ends
it for the memory it took, the window stays up, blank and deaf, while the rest of the app (the
notebook, sync, reminders) runs on. `src-tauri/src/webview_recovery.rs` loads the page again in a
new process — on Linux, where WebKitGTK tells of it (`web-process-terminated`) and does nothing
by itself. The new page asks `webview_recovery_take` when it starts and tells the user in a toast
that the view was loaded again: what was being typed into a block at that moment is gone, the
notes on disk are as they were. Because the Rust shell (`brulion-app-shell`) outlives the WebView
page, its open tabs and `activeTabId` stay intact across the reload; `bootstrap`
(`web/src/store/appStore.ts`) restores and renders the selected tab's view (destination, page —
including paths with non-ASCII letters — or extension view) immediately in the same startup turn
without flashing the journal underneath or adding a back step to it (falling back to the journal
only if the selected tab's extension is disabled).

A page that keeps dying is not loaded forever: after three reloads within a minute the window is
left as it is and the log says so (`MAX_RELOADS`, `RELOAD_WINDOW`).

On macOS Tauri loads the page again by itself (the page does not learn of it); on Windows WebView2
shows its own error page; on Android the system ends the app together with its WebView's process
and the next start is a fresh one. `tests/desktop/recovery.test.mjs` ends the page's process of
the real app and checks all of the above on Linux.

A note's own window is not loaded again, but it can be closed. Its page listens for the closing, to
save what is typed first, so Tauri leaves the window to it; a page that has died or hangs would keep
the window for as long as the app runs. The shell therefore closes it after 3 s (`close_after_grace` in
`src-tauri/src/tray.rs`, on every desktop system), unless the page closed it or called `window_hold`
because it asks the user.

A request of the remote control for the window that arrives while the page loads — at the start
of the app, or after a reload — is lost and answered `timeout` when its time is up. `state` asks
the page only briefly and answers without `window` meanwhile: wait for `window` before asking
the page for anything else.

## Memory management on Linux and NixOS

On Linux, Brulion holds less resident memory (both active and hidden in the system tray) through
four cooperating mechanisms:

1. **glibc arena cap (`MALLOC_ARENA_MAX=2`).** `src-tauri/src/process_memory.rs` calls
   `prepare_linux_allocator_env()` at the start of `main()` (before any worker threads, GTK, or
   WebKitGTK start), setting `MALLOC_ARENA_MAX=2` only when unset or blank so child processes
   (`WebKitWebProcess`, `WebKitNetworkProcess`, `WebKitGPUProcess`) inherit it while any explicit
   user override is preserved, and calls `mallopt(M_ARENA_MAX, 2)` on glibc. Both Nix wrappers
   (`nix/packages/tauri.nix` and `nix/packages/ci-app-wrap.nix`) apply
   `--set-default MALLOC_ARENA_MAX 2` with the same override semantics.
2. **Throttled background `malloc_trim(0)`.** `process_memory::schedule_trim(reason)` runs
   `malloc_trim(0)` on a coalesced background thread (minimum 2 s cooldown, RAII in-flight guard)
   after startup indexing finishes, on vault switch/close, on `--hidden` startup when a tray is
   present, and on hide-to-tray. `process_memory::parse_smaps_rollup` /
   `read_process_memory_kb(pid)` read `Rss` and `Pss` (KiB) from `/proc/<pid>/smaps_rollup` for
   `log::debug!` diagnostics. On non-glibc targets, `trim_heap()` is a no-op returning `false`.
3. **WebKitGTK cache policy.** `src-tauri/src/webview_memory.rs` configures Brulion app windows
   (skipping isolated external `code-preview-*` windows) with `CacheModel::DocumentViewer` and
   disables the back/forward page cache (`settings.set_enable_page_cache(false)`, overriding `wry`'s
   default `true`). Hiding to the tray or starting with `--hidden` clears WebKitGTK caches
   (`WebContext::clear_cache`) without holding the `AppBackend` mutex. Note: WebKitGTK's
   `MemoryPressureSettings` (2.34+) is construct-only on `WebContext` (created inside `wry` before
   `setup` runs), so `webview_memory.rs` stays cleanly on `v2_20` APIs without changing
   `src-tauri/Cargo.toml` or `src-tauri/Cargo.lock`; recommended thresholds (with the kill
   threshold disabled to avoid premature `ExceededMemoryLimit` terminations) are defined in
   `MemoryPressurePolicy::RECOMMENDED` for future `wry` builder integration.
4. **Idle Hunspell dictionary release.** `brulion-app-shell` retains the on-disk `SpellDictionary`
   metadata inside `DictionarySlot::Loaded { source, dict }`. Disabling spell check, switching
   languages, or calling `AppShell::release_idle_memory()` reverts disk-backed dictionaries back to
   `DictionarySlot::OnDisk`, clears cached suggestions, and drops the cached notebook vocabulary
   list while keeping `has_dictionary(lang)` `true` so the next check transparently reloads them
   without touching open editor unsaved state.

## Presentation and high-refresh-rate rendering on Linux / Wayland

On Linux, `src-tauri/src/webview_presentation.rs` configures WebKitGTK's rendering features for
every Brulion application window (`main` during `.setup(...)` before the first frame paints, plus
secondary `page-*`, `quick-capture`, and `tray-calendar` windows in
`src-tauri/src/platform_desktop.rs`, skipping isolated external `code-preview-*` windows):

* **Runtime ABI-safe WebKitGTK ≥ 2.42 feature detection.** `src-tauri/Cargo.toml` intentionally
  stays on `webkit2gtk` `2.0` with `features = ["v2_20"]` (`webkit2gtk` 2.0.2 exposes features up
  to `v2_40`, and Linux x86_64 release builds target `ubuntu-22.04` for glibc 2.35 compatibility).
  Rather than linking 2.42+ symbols directly, `webview_presentation.rs` resolves the WebKitGTK 2.42
  `WebKitFeature` C symbols (`webkit_settings_get_all_features`, `webkit_feature_list_get_length`,
  `webkit_feature_list_get`, `webkit_feature_list_unref`, `webkit_feature_get_identifier`,
  `webkit_settings_set_feature_enabled`, `webkit_settings_get_feature_enabled` — intentionally
  avoiding 2.54-only `webkit_feature_list_find`) once per process via `libloading`
  (`Library::this()` first, falling back to `libwebkit2gtk-4.1.so.0` with `RTLD_NODELETE`). On
  WebKitGTK < 2.42 or when symbols are absent, configuration is a graceful no-op that never panics
  or blocks startup.
* **Applied feature toggles (WebKitGTK ≥ 2.42):**
  * `PreferPageRenderingUpdatesNear60FPS` (`STABLE`, default `true`) → **`false`**: removes
    WebKitGTK's ~60 FPS cap on CSS transitions, animations, scrolling, and `requestAnimationFrame`
    on high-refresh-rate (120–360 Hz) Wayland displays while continuing to respect
    `prefers-reduced-motion` and keeping idle wakeups/CPU near zero when no animation ticks.
  * `AcceleratedCompositingForFixedPosition` (`EMBEDDER`, default `false`) → **`true`** (skipped
    when `WEBKIT_DISABLE_COMPOSITING_MODE` is truthy): promotes `position: fixed` UI chrome to
    composited layers so scrolling notes avoids repainting fixed overlays on the main thread.
* **Intentionally unchanged flags:**
  * `ForceCompositingMode`: already `true` by default on WebKitGTK 2.54+ (where
    `WEBKIT_HARDWARE_ACCELERATION_POLICY_ALWAYS` is the default and `ON_DEMAND` is deprecated);
    not forced on 2.42–2.52 to avoid breaking software/Xvfb environments.
  * `LayerBasedSVGEngine`: explicitly marked `WEBKIT_FEATURE_STATUS_UNSTABLE` in WebKitGTK 2.54.2
    and left disabled by default so SVG icons, diagrams, drawings, and graphs stay stable.
* **Environment overrides (A/B testing and fallback):**
  * `BRULION_WEBKIT_CAP_60FPS=1` (`true`/`on`/`yes`): keeps `PreferPageRenderingUpdatesNear60FPS`
    enabled.
  * `BRULION_WEBKIT_DISABLE_PRESENTATION_TUNING=1`: skips all Brulion WebKitGTK presentation
    toggles and leaves stock WebKitGTK defaults untouched.
* **Upstream GTK3 / WebKitGTK 4.1 Wayland limits:** Auditing `src-tauri/vendor/wry/src/webkitgtk/`,
  `tao`, and `src-tauri/src/tray.rs` confirmed neither `wry` nor Brulion issues per-frame
  `xdg_toplevel` geometry updates; the full-surface `wl_surface.damage(0, 0, 2147483647, 2147483647)`
  and per-commit `xdg_toplevel.set_min_size`/`set_max_size`/`set_window_geometry` traffic on
  Wayland originate inside GTK3's `gdkwayland` backend and WebKitGTK 4.1's `WebKitWebViewBase`
  widget draw path. Eliminating those GTK3/WebKitGTK 4.1 limits completely is superseded long-term
  by the native Linux GTK4/Libadwaita shell (`docs/DECISIONS.md`, `docs/NATIVE-UI.md`).

## Embedded audio and video on Linux

A note's `![[film.mp4]]` or `![[nagranie.webm]]` is an `<audio>` or `<video>` whose address is
the file through the asset protocol (`asset://localhost/<path>`; `web/src/shell/assetUrls.ts`,
`web/src/shell/MediaEmbedTiles.tsx`). WKWebView, WebView2 and Android's WebView play it with what
the system has. WebKitGTK plays through **GStreamer**, and three things have to be there:

1. **GStreamer's plugins.** WebKitGTK links the GStreamer libraries but brings no plugins. Without
   `autoaudiosink` (gst-plugins-good) WebKit does not report an error: it aborts the page's
   process the moment a player is made (`MediaPlayerPrivateGStreamer::createAudioSink`), the app
   loads the page again ("When the page's process ends"), the page opens the same note, and so on
   until the reloads run out.
2. **A GStreamer source for `asset://`.** WebKit's own source reads `http`, `https` and `blob`
   addresses only; for `asset://` GStreamer needs Tauri's plugin `libgsttauriasset.so`
   ([tauri-gstreamer-plugin](https://github.com/tauri-apps/tauri-gstreamer-plugin)), which reads
   the file itself. Without it the player reports an error and nothing plays.
3. **`WEBKIT_GST_ALLOWED_URI_PROTOCOLS` naming `asset`**, or WebKit refuses the address before
   GStreamer is asked.

What each build has:

| Build | Plugins | `asset://` source | Result |
| --- | --- | --- | --- |
| `nix build .#brulion`, `nix run`, `programs.brulion` | `gst-plugins-base`, `-good` and `gst-libav` among the package's build inputs: `wrapGAppsHook3` puts them into the wrapper's `GST_PLUGIN_SYSTEM_PATH_1_0` (`nix/packages/tauri.nix`) | `cargo-tauri.gst-plugin`, added to the same variable by `cargo-tauri.hook` | WebM, MP4, Ogg, MP3, FLAC, WAV play |
| `nix develop` (`cargo build`, `scripts/desktop-test.sh`, `scripts/app-control.sh`) | the package's, through `inputsFrom` | `cargo-tauri.gst-plugin` as a build input of the shell (`nix/modules/default.nix`) | the same |
| `.deb`, `.rpm` | the system's: `libwebkit2gtk-4.1-0` depends on `gstreamer1.0-plugins-base` and `-good` on Debian and Ubuntu; H.264 and AAC need `gstreamer1.0-libav` (Fedora: `gstreamer1-plugin-libav`), which the packages recommend (`bundle.linux.deb.recommends`, `bundle.linux.rpm.recommends`) | `/usr/lib/Brulion/gstreamer-1.0/libgsttauriasset.so`, put there by the Tauri CLI's bundler (2.13 and later) and added to `GST_PLUGIN_PATH` by the app | plays what the installed plugins decode |
| AppImage | none of its own (`bundle.linux.appimage.bundleMediaFramework` is `false`): the bundled GStreamer library looks where the build machine's plugins were, which only a similar Debian or Ubuntu has | none | the tile says "This file cannot be played." |
| a plain `cargo build` outside Nix | the system's | none unless its folder is in `GST_PLUGIN_PATH` (the file from the plugin's releases) | error in the tile without it |

The app's part is `src-tauri/src/media_linux.rs`, run first thing in `run()`, before the WebView
and any thread exist (the page's process reads the environment it inherits): it adds `asset` to
`WEBKIT_GST_ALLOWED_URI_PROTOCOLS` and, in a binary a `.deb` or `.rpm` installed
(`tauri::utils::platform::bundle_type()`), the package's plugin folder
`<prefix>/lib/Brulion/gstreamer-1.0` to `GST_PLUGIN_PATH`. Only a packaged binary: next to any
other one `../lib` may be anybody's folder, and a GStreamer plugin is code. Tauri 2.13's own
runtime does the same; once `src-tauri` depends on it the module can go.

The page's part is the tile (`MediaEmbedTile`), which never lets a missing backend take the page
down:

- Before it makes a player it asks the WebView whether it plays PCM in a WAV file
  (`canPlayEmbeddedMedia`: `canPlayType('audio/wav')`, asked once). Asking is safe; every working
  media backend says yes, and on Linux the answer comes from gst-plugins-good — the plugin set
  whose absence is the crash. A WebView that says no gets no `<audio>` or `<video>` at all: the
  tile shows "This file cannot be played." (`data-state="unsupported"`).
- A file that is missing, or in a format the installed plugins do not decode (MP4 without
  `gst-libav`), is the player's `error` event: the same message (`data-state="error"`).
- Otherwise `data-state` follows the player: `loading`, `ready` (the file's length is known),
  `playing`, `paused`, `ended`.

`tests/desktop/video-embed.test.mjs` opens a note with a WebM and an MP4 recording in the real
app: both are read and play to their end and the page's process is never started again; and with
GStreamer pointed at an empty plugin folder (`GST_PLUGIN_SYSTEM_PATH_1_0`) both tiles say that
the file cannot be played, Play does nothing and the page stays.

Which of the two a file gets is `embeddedMediaKind` (`web/src/shell/MediaEmbedTiles.tsx`), by
its name, for a note's embeds and the Attachments view's preview alike. A `.webm` is a video: the
file holds either, and only a `<video>` shows a picture. A `.webm` without a picture becomes a
sound once its player has read it (0 × 0 at `loadedmetadata`: the tile makes an `<audio>`
instead, which goes on where the `<video>` was), and the app's own voice notes
(`recording-<date>T<time>.webm`) are sounds from the start.

The other players of the app that play a file ask the same question before they make an
`<audio>`, a `<video>` or an `Audio`, and make none in a WebView that says no: the now-playing
bar, the fullscreen player, the Attachments view's preview and a voice note played back say "This
file cannot be played." in the player's place, and the Gym view lists its exercise videos as
"This video can't be played here" (`web/src/shell/MediaPlayersGuard.test.tsx`). The camera's
picture in the scanner and the QR reader is a `<video>` of a camera's stream, not of a file, and
is made without that question.

## When a view fails to render

An error thrown while React renders makes React 19 remove the whole tree it was thrown in: with
nothing to catch it, a blank window. Error boundaries (`web/src/shell/ErrorBoundary.tsx`) keep
such a failure where it happened:

| Boundary | Around | What the user sees |
|---|---|---|
| `root` (`RootErrorBoundary`, mounted by `web/src/boot.tsx`) | the whole app, in every window | the **recovery screen**: what happened, the error's one line, "Reload", "Copy details" |
| `view:<destination>` | the destination's view in the sheet (an extension's replacement view too, with "Use built-in view" as another way out); `view:page-window`: the page of a page window | the inline error in the sheet, "Try again" |
| `split` | the split pane's page | the inline error, "Try again", "Close" (closes the pane) |
| `inspector`, `page-tree` | the side panel (also in the tablet's sheet and the phone's drawer), the page tree | the inline error in the panel's own column |
| `overlay:<name>` (`OverlayErrorBoundary`) | each dialog, sheet and popover the shell mounts (palette, switcher, shortcuts, settings dialogs, quick capture, the chat pane, …) | a small dialog saying so, "Try again" and "Close" — closing clears the overlay's open flag in the store |
| `dialog:<label>` | the content of every `Modal` (`web/src/components/Modal.tsx`) | the inline error inside the dialog's frame, which still closes |
| `extension-view:<view>` | an extension's view tree (`ExtensionViewRenderer`) | the inline error in the view's place; the next tree the extension returns is tried anew |

The rail, the tab strip, the status bar and the phone's chrome have no boundary of their own (a
failure there is the app's and shows the recovery screen), nor has the lock screen: a lock that
cannot be drawn must not be closable into the notes.

- **"Try again"** renders the failed content anew. Going elsewhere does the same (another
  destination, tab or page; a dialog opened again).
- **What was being typed is saved.** As a boundary catches an error it calls
  `flushActiveEdits()` (`web/src/shell/draftFlush.ts`, the `brulion:flush-active-edit` window
  event the app's clean shutdown uses too): every block editor on screen and the "add a block"
  row hand their text to the shell — the editors of the very content being replaced as well,
  which is saved once (their clean-up finds it handed over). The recovery screen's "Reload" waits
  for those saves, a second at most. When the reloaded page starts, `bootstrap` restores and
  renders the selected tab's view directly (destination, page, or extension view) rather than
  falling back to the journal underneath (`tests/desktop/render-errors.test.mjs`).
- **The event log** gets one line per failure through `diag_log_event`:
  `render error (caught) in view:tasks: TypeError: … || stack: … || components: …`. The root is
  created with `onCaughtError` and `onUncaughtError` (`renderErrorRootOptions`,
  `web/src/shell/renderErrors.ts`); the boundary reports the same error itself, and one line is
  written. The same failure of the same place is not written again within five seconds ("Try
  again" on a view that keeps failing), at most 50 lines per run, and a log that cannot be
  written is ignored. "Copy details" puts the error, its stack and component stack, the app's
  version, the platform and the view's name on the clipboard — nothing of the notes; where the
  clipboard refuses, the text is shown to be selected by hand.
- **An error nothing caught** (the recovery screen itself failed) leaves the root empty; the
  root's `onUncaughtError` then puts the plain card of a runtime that cannot start there (the
  error's message, "Reload").
- The recovery screen speaks the notebook's language from the loaded dictionary
  (`web/src/i18n/{en,pl,de}.ts`), and from a copy of those few texts built into it when no
  dictionary is loaded yet. It keeps answering the remote control.

**For the tests of the real app** a boundary's content can be made to fail: the remote control's
`setProperty` of the attribute `data-render-fault` on any item, with a boundary's name as its
value (`view`, `view:journal`, `inspector`, `overlay:shortcuts`, `root`), makes that boundary's
content throw while it renders until the attribute is written again (another name, `null`,
`revert`) or the page is loaded again. Nothing else arms such a fault — no setting, command,
link or global of the page: the one caller is the remote control's DOM bridge
(`web/src/shell/renderFaults.ts`; `renderFaults.test.tsx` keeps it so), which is off unless the
app was started with `--remote-control` or the setting, and never fetched before a first request.

## Engine floor

The page is drawn by the platform's own web engine, so the minimum systems Brulion advertises have
to ship an engine that understands every stylesheet and script in `web/src`. The floor of each
target:

| Target | Engine floor | Where it is declared |
|---|---|---|
| macOS (WKWebView) | Safari 16.4, i.e. **macOS 13.3** | `bundle.macOS.minimumSystemVersion` in `src-tauri/tauri.conf.json` (read by the test), the "macOS" row of `.github/release-notes.md` and of the download page `packaging/fdroid-repo/index.html`, and the Rust config test in `src-tauri/src/lib.rs` |
| Linux (WebKitGTK) | WebKitGTK 2.40 (Safari 16.4) | the system's `libwebkit2gtk-4.1`: the package cannot pin it |
| Windows (WebView2) | Chromium 117 | the evergreen runtime the installer's bootstrapper fetches |
| Android (System WebView) | Chromium 117 | the WebView is updated through the store, independently of `minSdkVersion` |
| Browser (WASM) | Safari 16.4, Chromium 117, Firefox 121 | — |

`web/src/styles/engineFloor.test.ts` (with the table and scanners in `engineFloor.ts`) keeps the
code and these numbers together. It scans every stylesheet and script for features from a table
(the first stable engine version of each, e.g. `color-mix()` Safari 16.2, `:has()` Firefox 121,
regex lookbehind Safari 16.4, `subgrid` Chromium 117) and fails when a feature that breaks an
older engine needs a newer one than a target's floor. It also fails when the macOS minimum is
*higher* than the code needs, or when the release notes, the download page or the Rust config
test say another number. A feature is accepted above the floor only when it is:

* **guarded**: CSS inside an `@supports` block that tests it; a script that tests it in the same
  file (`typeof x.name === 'function'`, `'name' in x`), or
* **progressive**: an older engine ignores it harmlessly (`scrollbar-width`, `text-wrap: balance`,
  `accent-color`, …). The table says what an older engine shows instead.

Today's floor is set by **regular expression lookbehind** (`(?<=…)`, `(?<!…)`; Safari 16.4):
a regex *literal* with one is a syntax error that fails the whole script chunk on an older engine.
`color-mix()` (Safari 16.2, 80+ uses without a fallback) and `:has()` / `dvh` (Safari 15.4) come
before it. macOS 13.3 is the first macOS that *ships* Safari 16.4; a user on an older macOS who
updated Safari separately may also run, but the advertised minimum counts only what the OS brings.
To use a newer feature, guard it or raise the floor in the test, `tauri.conf.json`, the release
notes, the download page and the Rust config test together; the test names every one that
disagrees.

## Desktop end-to-end tests

`tests/desktop/` runs the **real desktop app** — the built `brulion` binary with the real
`web/dist`, its own WebView (WebKitGTK, WKWebView, WebView2), the folder watcher and the files on
disk — and drives it the way an AI agent does: through the app's remote control (docs/CLI.md
"Remote control"). Node 22 only, no npm packages (`node:test`, `node:net`, `node:child_process`).

### What the tests check

Each file starts the app with a new profile and notebook and stops it at its end:

- `first-run.test.mjs` — a new profile is greeted with the setup (Polish chosen in its first
  step, so every machine reads the same texts) and lands in today's journal, which is a Markdown
  file from the first moment; lines typed into the window (`Zażółć gęślą jaźń 🙂`, quotes, both
  cases of every Polish letter) are in that file; Tab makes a block a child and an opened block
  is edited in place; after a restart there is no setup again and notes, language and theme are
  as they were left; started with `--size 412x915` the window has a phone's size and the app its
  phone layout.
- `profile-web-storage.test.mjs` — the driver itself: what the page stores (`localStorage`: whether
  the filters of Tasks are open) outlives a restart and does not reach another profile's app. On
  macOS the profile sets `CFFIXED_USER_HOME` for that, because WebKit does not look at `HOME`.
- `ui-zoom.test.mjs` — the root font size in the real WebView is the "UI & editor zoom" times the
  interface scale at four of each; the zoom is there after a change of theme and a restart, "Reset
  look" ends it at once, and a font size of the system (here from a CSS snippet) multiplies it.
- `notebook-files.test.mjs` — a note written by another program shows up in the page tree, opens,
  and follows the file when it changes under the open page; an edit in the app changes that very
  file and nothing else in it; quick capture lands in today's journal while another page is
  shown; a note deleted by another program is gone from the app.
- `remote-control.test.mjs` — the control protocol against the real window: `state` (route,
  popups, the focused item, the window), the palette opened with `Ctrl+K` and a command run from
  the keyboard, items found by text, name and type, a handle going stale with its item, errors
  that say why (`not_found` with the selector, `bad_params`, `timeout` with the route), an item
  160 blocks down scrolled to before it is clicked, a long `waitFor` not holding up other
  requests, a screenshot that is a real picture of the window (Linux), a setting changed, `quit`
  ending the process.
- `tasks.test.mjs` — a task ticked in the journal and in the Tasks view writes `[x]` and the done
  date into its line and nothing else, a CRLF file stays CRLF, unticking gives the file back byte
  for byte.
- `tasks-detail-dependencies.test.mjs` — at 1200×800 with the page tree and the inspector open, a
  selected task's detail card goes below the list (a container query of the workspace) and no row's
  text overlaps its actions; the status menu's "Dependencies…" shows the real blocker count and opens
  `TaskDependencyDialog` in place, adding and removing a blocker is written into the task's line
  (`🆔` / `⛔`), and closing gives the focus back to the task's checkbox.
- `wiki-links.test.mjs` — `[[a link]]` typed into a block is a link that makes and opens an empty
  page, whose side panel lists the block; a rename in the page's title renames the file and
  rewrites the links elsewhere (aliases, headings and every other byte kept).
- `finding.test.mjs` — the quick switcher finds `Żółw` by `zolw`; Search, shown from the rail,
  takes the keys at once and opens the page of a block's hit; a hit far down a page opens the
  page at that block, not at its top.
- `cold-start.test.mjs` — a restart with 120 notes in the notebook logs each phase of the setup
  and when the first `app.bootstrap` was answered (see "The cold start"), reopens the same
  notebook, and Search finds a word of any note at once although the full-text index is no
  longer built before the window shows.
- `index-cache.test.mjs` — the notebook's index cache ("The index cache"): a start with 220 notes
  and no cache parses them all and, nobody asking, writes `index-cache.bin` a few seconds later
  into the notebook's device state folder in the app's data ("Device state"; nothing of it in
  the notebook) while the app goes on; the next start takes every note and the full-text index
  from the cache (`0 parsed`) and Search finds a note's text; after another program changed one
  note, added one and deleted one while the app was closed, exactly two notes are parsed and
  Search finds both.
- `locked-start.test.mjs` — an app with a PIN (App Lock) that is started again shows its lock screen
  in the language chosen before, and a script gets nothing but `quit` and a `state` without the open
  note's name. On Linux quick capture is opened then, the PIN is typed into it with the keys of the X
  display (no script can enter one), the main window opens with it, and what is typed next is in the
  journal, the PIN not. A line typed in a note's own window when the main window locks the app is in
  the note after the unlock. The unlock is tested in the browser edition too
  (`tests/web/wasm-app.e2e.mjs`).
- `lock-covers-everything.test.mjs` — a presentation and the image viewer, each with a picture in a
  colour nothing else in the app has: the app is locked, and no point of the display has that colour
  any more (Linux, the pixels of the X display).
- `drafts-asked-about.test.mjs` — the app is asked to quit with a stroke on the drawing board, a
  comment being written, and a drawing of a notebook that was left ("Work that is in no file yet"):
  one question names them and lies over the board, "Edytuj dalej" leaves everything as it was, also
  for a second quit, and "Odrzuć" ends the app.
- `messages-over-the-board.test.mjs` — the message after a drawing was saved, in windows of four sizes
  (CI's Windows and Mac among them): nothing of the board that can be pressed lies under it, and the
  board closes while it is there; the scanner, opened under a message, has its buttons free too.
- `sketch-and-selection-bar.test.mjs` — a sketch of the Canvas view (pen, shape, highlighter) is
  there again after another view, is named in the question before a quit, and is as opaque in its file
  as it was drawn; the bar of a selection on the sketch board and on the drawing board, in windows of
  five sizes: whole on the canvas and in the window, clear of the tools, the zoom and a message (at
  360 px, and in a canvas narrowed by a scrollbar, it may cover the message, its buttons on top; where it
  would lie over the middle of the shape, the zoom, or else the tools), with a selection at each edge
  and with one as large as the canvas; and a shape in the middle of a phone's board, selected, is moved
  by its middle.
- `strokes-under-the-pointer.test.mjs` — in windows of four sizes a shape and a stroke on the drawing
  board are where the pointer drew them, a handle is taken at the corner the pointer left (Linux, the
  X display's pointer), and the file has them in the proportions of the pointer's way; a sketch of the
  Canvas view is as large after the first touch of the hand, and larger with "zoom in".
- `damaged-store-files.test.mjs` — "Damaged files in `.brulion`" in the window: a cut-off file of
  habits is told in place of the figures and the list, N opens no form, "Spróbuj ponownie" says that
  the file still cannot be read, keeps the focus and leaves the file as it is, and shows the habits
  once the file is out of the way; the Macros window tells of its file above both panes; an app
  whose `applock.json` was cut off between two starts says in a toast that it opened without a PIN,
  and then in the App Lock window, until a new PIN is set.
- `dates.test.mjs` — the app runs 14 hours from UTC (`TZ`, Linux and macOS): a reminder is on its
  day of the calendar and is the side panel's next alarm at the wall-clock time written.
- `journal-days.test.mjs` — a day gone to and written in gets its own file and no other day one;
  a day only looked at ("Przejdź do dnia", the palette's tomorrow, a link to a date, the remote
  control's `open`) is shown and leaves no file; today opens as a page before anything is written
  in it; a day without a note starts from the journal template, written with its first change;
  this week's note opens from the palette without being made, and starts from its template.
- `undo.test.mjs` — Ctrl+Z and Ctrl+Shift+Z in a block, in the window and in the file; Ctrl+Z
  right after Escape (the block left, selected) takes back its edit.
- `ai-apply-conflict.test.mjs` — an AI proposal applied after its note was changed by another
  program is not written: the proposal's card shows the conflict and diffs against the note as it
  is now, the file keeps the newer text, and "Apply to current note" then writes the proposal.
- `disk-changes.test.mjs` — a page's file changed by another program while one of its blocks is
  typed into: the change shows, the block stays open with what was typed, and both are saved;
  when the very block typed into changed, both texts are kept (the block as it was changed, the
  typing right below) and a toast says so; when it was removed, the typing is kept as a new
  block and goes on there.
- `open-field-outside-change.test.mjs` — a page's file rewritten by another program while a table
  cell, a property or the title has the focus: leaving the field writes nothing, a typed cell goes
  to its own row, and one that was changed meanwhile keeps both.
- `window-notebook.test.mjs` — a note's own window ("Each window has its notebook"), typed into with
  X11 keys, while the main window opens, makes and deletes a notebook with a note of the same name:
  the text is in its own file and the window is gone; the same when `command open-docs` opens the
  documentation; one that could not be saved stays, takes no more keys, and is saved when its notebook
  is open again; both files are read from the disk (Linux).
- `source-not-saved.test.mjs` — a note and a journal day in Source mode whose file cannot be written
  (a folder stands in its place): told once, asked about before another view, the outline and the
  end of the app, saved once the file can be written, let go of with "Odrzuć"; a note's own window
  saves what is typed before Ctrl+W closes it, and stays when it cannot; a text of that window goes
  into no note of the same name when the main window opens another notebook; that window closes though
  the process that draws it has ended; an app asked to quit twice in a row asks too, and stays when the
  text gets saved meanwhile; a locked app asked to quit stays with such a text and asks after the PIN
  (those with a note's own window or the lock on Linux, X11 keys).
- `typing-during-steps.test.mjs` — letters and keys 30 ms apart after Enter, Tab and a Backspace that
  joins two blocks, in a note of 1500 blocks; a task cut right after it was typed, an empty task
  whose line ends with its mark, and a text typed on after a save that was refused.
- `typing-is-saved.test.mjs` — what is typed reaches the file when the view is closed with the
  caret still in the block: by a shortcut (Ctrl+,), from outside (the remote control's
  `navigate`, as a tray action does), and for the "Dodaj blok…" row.
- `render-errors.test.mjs` — a view made to fail while a block is typed into ("When a view fails
  to render") shows its error in the sheet, the typing is in the file, the rail, the tabs, the
  palette and the remote control answer, the event log names the error, and "Spróbuj ponownie"
  brings the view back once the fault is over; the side panel failing leaves the edited block
  open with its caret; the app failing as a whole shows the recovery screen, whose "Odśwież"
  loads the page again directly onto the selected tab's view (including Tasks and pages with Polish
  letters) with the notes as they were.
- `recovery.test.mjs` (Linux) — ends the WebView's web process (`SIGKILL`), checks that the shell
  reloads it with the toast notice once, restores the selected tab's view rather than the journal
  underneath, and stops reloading after three crashes in 60 s while keeping the app responsive to
  `quit`.
- `video-embed.test.mjs` — a note embedding a WebM and an MP4 recording (`fixtures/`, a few kB
  each, with Polish letters in the notebook's file names): both are read through the asset
  protocol and play to their end when their timestamp is clicked (Linux; on macOS and Windows a
  WebView may refuse a format or a play nobody clicked, and only has to stay up), the page's
  process is not started again and no "the view stopped working" toast shows; started with
  GStreamer pointed at an empty plugin folder (Linux), both tiles say that the file cannot be
  played and the page stays ("Embedded audio and video on Linux").
- `spell-dictionaries.test.mjs` — copies the built app and its bundled `dictionaries/` folder into a
  path with Polish diacritics, runs with `BRULION_SPELL_BUNDLED_ONLY=1`, and checks that the bundled
  `en_US`, `pl_PL`, and `de_DE` dictionaries underline misspellings and leave valid words unmarked.
- `extension-menu-items.test.mjs` — the built-in extensions have the two menu items that do
  something and no other; "Check in habit" in a page's menu asks about the notebook's own habits
  and the one chosen is ticked in today's journal file; with the Gym taken off the sidebar, "Log
  workout set" there asks for one of the notebook's exercises and the set; a weight typed with a
  decimal comma is in today's workout as it was typed, repetitions out of bounds keep the form open.
- `code-preview.test.mjs` — exercises `code_open_preview_window` in Code mode (dedicated IPC-isolated
  desktop preview window, origin-scoped reuse, URL validation).
- `block-comments.test.mjs` — a comment file that names a block (`block: k3f9ab`, as another
  device of the notebook wrote it) puts the comment badge on that block and on no other; the
  badge opens the side panel's Comments with that block's threads alone, "Pokaż wszystkie"
  brings the page's others back, and looking changes no file; "Skomentuj zaznaczenie" in a block
  without an id leaves the note as it was until the comment is sent, then writes the block's
  `^id` at its line's end (every other byte kept) and one comment file naming the page and the
  block with the quote escaped (`"`, `\`) and Polish text whole; after a restart the badges are
  read from the files.
- `cli.test.mjs` (Linux, macOS, and Windows over the named pipe; needs a built `brulion-cli`) — `brulion-cli app …` finds the
  running app by itself, clicks, types and presses keys into a note, turns the app's errors into
  its exit codes (3, 5, 7), refuses to touch anything with `--read-only`, and says
  `app_not_running` once the app is gone.
- `app-control.test.mjs` (Linux, macOS; needs `brulion-cli`) — `scripts/app-control.sh`, the
  script agents start the app aside with ("Driving the app as an agent" below): an instance comes
  up at a phone's size with the setup done, a second one of the same name is refused, a note
  written into its notebook opens in the app, the window's picture has that size, and `down`
  leaves nothing behind.

A failed test leaves the window's picture (Linux), the app's `state` and its output in the
artifacts folder. Every test also ends with a check of `state.jsErrors`: a test whose body passed
fails if the page recorded an uncaught JS error or unhandled promise rejection meanwhile, with the
collected entries as its failure message.

### How the tests reach the app

`tests/desktop/lib/` holds the driver: `control.mjs` (the protocol's JSON lines), `app.mjs` (the
profile, starting and stopping the app, `find` / `click` / `type` / `key` / `waitFor`), `js-errors.mjs`
(validates and formats `state.jsErrors` for teardown checks), `png.mjs`
(reads a screenshot far enough to tell its size and that it is not blank).

A view is drawn in steps, and a slow machine shows it: a button that needs an answer of the backend
comes after its toolbar, and a note's word count, once counted, moves the blocks down. So a test
names what it clicks: `app.click({ text | objectName | type })` waits for the item (15 s at most) and
clicks it where it is then. `app.openBlock({ text })` clicks a block and waits until its editor has
the keyboard; use it before typing. A click beside an item, or on a part of it, takes its place from
`app.restingBox(…)`, which reads it once the page is idle, and never from a `find` before that
(`tests/desktop/driver-clicks.test.mjs`).

- **Linux, macOS** — the binary as shipped, started with `--remote-control`: the tests connect to
  its socket. The profile is a temporary folder the app is pointed at through its environment
  (`HOME`, `XDG_*`; `BRULION_APP_INSTANCE` names the socket).
- **Windows** — general remote control is served by `WindowsPipeControl`
  (`src-tauri/src/ipc_server/windows_pipe.rs`) on the Windows named pipe `\\.\pipe\brulion-<hash>-control`
  whenever remote control is enabled (`Settings` or `--remote-control`), using
  `first_pipe_instance(true)`, `reject_remote_clients(true)`, and `PipeMode::Byte` over safe Tokio
  (zero `unsafe`); `tests/desktop/cli.test.mjs` drives `brulion-cli app …` directly over that pipe.
  Scoped agent-sharing grants continue to be served by `LoopbackShareControl` on
  `tcp://127.0.0.1:<port>` (listening only while a share grant is active). A build with the Cargo
  feature `e2e` also serves the protocol on a loopback port (`src-tauri/src/e2e_control.rs`) for
  the Node test driver (`tests/desktop/lib/app.mjs`): started with `BRULION_E2E_CONTROL=<file>`,
  it listens on `127.0.0.1:<a free port>`, writes `{"port", "token", "pid"}` into the file and
  answers nothing before `hello {token}` shows the token (256 random bits; other users of a machine
  can reach a loopback port). The `e2e` feature is never part of a release build. Windows also
  resolves its folders without the environment, so the tests use the account's real profile and
  empty it first — they refuse to run there unless `CI` or `BRULION_E2E_REAL_PROFILE=1` says that
  this is wanted.

### Running them locally

```bash
npm --prefix web run build
(cd src-tauri && cargo build --locked --bin brulion --features tauri/custom-protocol)
(cd rust && cargo build --locked -p brulion-cli)    # optional: the command-line tests
scripts/desktop-test.sh                             # every file, about two and a half minutes
scripts/desktop-test.sh -- --test-name-pattern 'journal'
scripts/desktop-test.sh --tcp                       # through the e2e port (a build with `,e2e`)
scripts/desktop-test.sh --screen 1024x768           # Linux: with the windows of GitHub's Macs (below)
```

On Linux `scripts/desktop-test.sh` gives the app a display nobody sees (Xvfb) and a session bus of
its own (`dbus-run-session`), both part of `nix develop`: the app never opens on your screen, never
meets a Brulion you are running and never shows you a notification. `tests/desktop/lib/app.mjs`
refuses to start the app on Linux outside that script.

**The tests must pass on a screen of 1024×768**, the one GitHub's Apple silicon Macs (`macos-15`) have.
macOS keeps a window clear of its menu bar and the Dock, so there a window asked for as 412×915 is
412×656 and one of 1200×800 is 1024×656. A test therefore asserts no width above 1024 and no height
it asked for, and scrolls what it reads into view. `--screen 1024x768` gives the app a display and
windows of these sizes on Linux.

`video-embed.test.mjs` needs GStreamer's plugins and the `asset://` source on Linux ("Embedded
audio and video on Linux"): `nix develop` has both; elsewhere install
`gstreamer1.0-plugins-good` and `gstreamer1.0-libav` and put the folder of `libgsttauriasset.so`
into `GST_PLUGIN_PATH`.

### Driving the app as an agent

`scripts/app-control.sh` starts the same app aside for an agent (or a person) to look at: its own
profile and notebook in the user's runtime folder (without one, as on macOS, in a folder of the
user's in `/tmp`: a socket's path has to be short), on Linux its own Xvfb display and session
bus, the remote control on, the first-run setup done.

```bash
scripts/app-control.sh up                              # or: up --name phone --size 412x915
scripts/app-control.sh cli app find "Dodaj blok"       # brulion-cli with the instance's environment
scripts/app-control.sh cli app click --object-name outliner-append-trigger
scripts/app-control.sh cli app type "Notatka od agenta" && scripts/app-control.sh cli app key Return
scripts/app-control.sh shot journal.png                # the window's own picture
scripts/app-control.sh down
```

`--size <width>x<height>` is also an option of the app itself (`brulion --size 412x915` for
portrait phone or `brulion --size 844x390` for landscape phone: the main window's size for that
run, clamped to at least 360×360 while normal runs without `--size` keep the default 360×480
minimum), so a desktop shows the phone's layout. Instances are per checkout and name, so agents in
different worktrees do not meet.
`.agents/skills/app-control/SKILL.md` is the agents' recipe (finding items, waiting instead of
sleeping, notes for the picture, before/after screenshots for a pull request). The UX benchmark
(docs/UX-BENCHMARK.md, `scripts/ux-bench/`) starts its Brulion runs the same way, one instance per
scenario run.

#### Scenes, labelled pictures and a pull request's build

`scripts/app-control.sh scenes <scenes.json> --out DIR` takes the pictures of a named list of
scenes in dark and light at the sizes the list names (`scripts/app-control-scenes/core.json`:
journal, page, tasks, calendar, search, all pages, command palette at 1200×800 and 412×915,
settings at 1200×800), one window size after another (the size is fixed when the app starts, so one
instance per size, one at a time), and writes `DIR/<scene>--<theme>--<WxH>.png`, a label
`<picture>.png.json` beside each and `manifest.json`. The list is validated first (format 1, in
`tests/desktop/lib/scenes.mjs`: names, sizes, themes, steps that are `brulion-cli app …` commands;
the runner owns the theme, the picture and the instance); each theme is set with `app set theme`
and proved with `app settings`; the PNG's size must equal the requested size times the
`devicePixelRatio`, or the run fails — a label never states a size that is not true.

A label records the scene, theme and language; the requested and real size and the pixel ratio;
the **source** (`real-app` — written by `scenes` alone —, `browser-build` or `mock`, the last two by
`scripts/app-control.sh label` for pictures made some other way); the **commit** (`from: ci-build`,
with the pull request's head and the merge commit CI built, when the binary came with its
`build.json`; `from: checkout`, the checkout's `HEAD` and its dirtiness — not proven to be the
binary's, as a binary carries no build stamp —; or `null` for a binary of elsewhere); the build
(CI run, CPU, profile, the binary's SHA-256); the runtime (OS, CPU, distribution, whether Nix wrapped
the binary); whether the page had settled; and when it was taken.

`scripts/app-control.sh diff <before> <after> --out DIR` pairs two such folders **by name** and
writes `diff.json`, a `diff.md` table for a pull request and a `<key>.diff.png` per changed picture
(`tests/desktop/lib/png.mjs`'s `decodePng` and `encodePng`: no image library). It reports
`identical`, `changed` (pixels, share, bounding box), `size-changed`, `added` and `removed`, warns
when the sets differ in source, distribution, CPU, wrapping, language or day, and exits 2 when a
label is missing or contradicts its file name.

`desktop-e2e.yml` publishes the Linux build of every pull request that touches the app: the
`brulion-desktop-linux-x86_64` and `-aarch64` artifacts (`scripts/ci-build.sh pack`: `bin/brulion`,
`bin/brulion-cli-rs`, `bin/dictionaries/`, `build.json`, `SHA256SUMS` in a tarball, because an
artifact's zip loses the executable bit), the sweep's pictures of a green run (`desktop-qa-sweep-linux`)
and the scenes' pictures (`desktop-scenes-linux-x86_64`, `-aarch64`). `scripts/app-control.sh up --pr N`
(also `--run`, `--commit`, `--branch`, `--local`, `--wrap auto|yes|no`) fetches that build with `gh`
(`scripts/ci-build.sh fetch`: checksums, the CPU, the tarball's paths; exit 3 when no build exists),
and on NixOS wraps it for the nixpkgs revision `flake.lock` pins (`nix/packages/ci-app.nix`, with the
release package's list of runtime libraries, `nix/packages/desktop-runtime-inputs.nix`) — nothing is
compiled, which is how a Raspberry Pi 4 looks at a change in the real app.

For full-surface desktop QA without skipping views, Settings sections, overlays, or option
combinations (`.agents/skills/desktop-qa/SKILL.md`), `app state` exposes live `qaCoverage` and
`layoutHealth`, and `scripts/desktop-qa-sweep.mjs` drives the same shared sweep engine as
`tests/desktop/desktop-qa-sweep.test.mjs`:

```bash
node scripts/desktop-qa-sweep.mjs --plan                                  # desktop surface plan + 8-profile pairwise matrix
scripts/app-control.sh up --name qa --size 1200x800
node scripts/desktop-qa-sweep.mjs --run --name qa --out /tmp/brulion-qa   # 20 views, 19 Settings, overlays, F8, pairwise matrix
node scripts/desktop-qa-sweep.mjs --check-coverage /tmp/brulion-qa/qa-report.json --strict-auto --require-pairwise
scripts/app-control.sh down --name qa
```

#### Layout-health probe

Desktop and Android read the screen through **one probe** in the web layer,
`web/src/shell/layoutProbe.ts` (with `layoutMetrics.ts`, the pure maths, `scrollReach.ts`, what a
scroll can still bring into view, `focusReturnTracker.ts` and `domItems.ts`, the DOM vocabulary it
shares with the remote control's bridge). On the desktop it is `app state` → `layoutHealth` (the
bridge calls it; no Rust or generated-type change: the shell copies the object whole); on Android
the sweep loads it over CDP with `await window.__BRULION_QA_COVERAGE__.layoutProbe()`, so it is a
lazy chunk the start bundle does
not carry. Besides the older geometry (`overflow`, `overflowing`, `renderError`, `popups`,
`clippedPopups`) it reports `findings`, each naming the rule of DESIGN.md's "Do's and Don'ts"
(`rule`), the `theme` and `language` it was seen in, and a `detail`:

| Kind | Rule | Runs |
|---|---|---|
| `contrast` | text ≥ 4.5:1, large text (24 px, or 18.66 px bold) ≥ 3:1; the background is resolved through transparent ancestors, a gradient/image/filter is counted as `unmeasured`, never passed | always |
| `target-size` | an interactive target ≥ 44 px (`--brulion-touch-target` when the stylesheet defines it): the box it is drawn in. A smaller one passes only when a hit test finds it (padding, a `::after`) over an area of at least 44 px each way, centred on it or grown upwards from its bottom edge, to the ends of a wider control, and no other control's area reaches into it. A control is not judged only while an open window that does not hold it (what `openPopups` lists, with its scrim) lies over it: another control or its area over it is no excuse. One of which a part of that area is out of view — past the edge of a scrolling area, or under what stays put while that scrolls (a sticky bar, the phone's pill) — while the part in view is its own is judged where a scroll shows all of it: until then it is no finding and is named in `targets.cut`. It is a finding at once when no scroll can, with the bars as they stand then: at the end of a list, between bars too close to each other, in a box that does not scroll. (What only a later position shows is judged there: a sticky bar that the list holds further on or, in a scrolling area inside another, a bar of the inner one that the control comes under. And while both of those areas can scroll, a control under a sticky bar of the inner one is a finding until it is clear of it: the outer scroll takes that bar along.) A pressed control (`:active`) is judged by its layout size, without the press scale. The check has its own time budget and says `targets.truncated` when cut | phone shell (`data-mobile-shell="true"`) |
| `focus-lost` | the focus did not return when an overlay closed (a `focusin`, `animationend` + `MutationObserver` tracker started by the first remote-control request or the Android sweep; it hooks nothing in `overlayStack.ts`) | always, once tracking runs |
| `hover-only` | a control a stylesheet reveals on `:hover` alone | phone shell, or where `(hover: none)` |
| `placeholder` | visible text, `aria-label`, `title`, `placeholder` or `alt` still holding `{name}` | always |

`thresholds` and `checks` say what was measured and what was not (`targets: {skipped}`;
`targets.byArea`, the controls drawn smaller that passed by their area, and `targets.cut`, those not
judged at this scroll position, each `{objectName, text}`;
`contrast.unmeasuredReasons`, `focusReturn: {tracking, closes, unjudged}`); `probeMs` is its cost
(capped at 250 ms for the contrast scan). Popups are also judged against the fixed chrome (the
status bar, the phone's pill) drawn over them and against the scrolling ancestors that cut them off
(`coveredBy`, `clippedByAncestors`).

The sweeps (`tests/desktop/lib/sweep.mjs`, `tests/android/lib/sweep.mjs`) turn findings into issues
of the surface they were read on (so a **BUG**) unless the reviewed allow-list
`tests/android/layout-health-allow.json` excuses them: each entry names the `kind`, `platform`,
`surface` (`<bucket>/<id>`, `matrix/<destination>` or `*`), one `objectName` glob or exact `text`,
a `max` count per read, the `rule` of DESIGN.md it breaks and a `reason`
(`tests/android/lib/layout-health.mjs` validates all of it against the manifest). The list only
shrinks: on a full run (no `--domain`, matrix on) an entry nothing matched is a **stale** entry,
and `--check-coverage` fails on new findings and on stale entries. `report.layout` and the
"Layout findings (DESIGN.md)" table of `qa-report.md` carry the result, with the targets a sweep read
partly out of view under it (`unjudgedTargets`). A test of a control brings it to the middle of the
window first and asserts that it was judged (`targetFindings` in
`tests/desktop/mobile-layout-touch-targets.test.mjs`).

### In CI

`.github/workflows/desktop-e2e.yml` builds the app and runs the tests on `ubuntu-24.04`,
`macos-26-intel` and `windows-2022` (there with `--features tauri/custom-protocol,e2e`) for every pull
request and push to `main` that touches the app, the frontend or the tests, and on `main` on
`macos-15` (Apple silicon, what is released) as well: GitHub has too few of those machines for pull
requests; a failed job uploads what the tests left as `desktop-e2e-<system>`; the Linux job also uploads the build
(`brulion-desktop-linux-x86_64`), the sweep's pictures of a green run (`desktop-qa-sweep-linux`) and
the scenes' pictures (`desktop-scenes-linux-x86_64`), and a `linux-aarch64` job builds the same on a
native runner, wraps it with Nix and takes the scenes' pictures with it (the proof that the build
starts under the wrapper the Pi uses). `tauri.yml` lints and tests the `e2e` feature on
Linux (its port lets nobody in without the token). The Linux job installs
`gstreamer1.0-plugins-base`, `-good` and `gstreamer1.0-libav` and fetches `libgsttauriasset.so`
(the release and checksum the Tauri CLI pins) into `GST_PLUGIN_PATH` for `video-embed.test.mjs`.

## Android end-to-end tests

`tests/android/` drives the **real Android app** (the Rust `libbrulion_lib.so`, the system WebView
and the `brulion-android` Kotlin plugin) on an emulator, the way a person uses it: through `adb` and
the Chrome DevTools Protocol (CDP) of the app's WebView. Node 22 only, no npm packages
(`node:test`, `node:child_process`, the built-in `fetch` and `WebSocket`).

### The E2E build

A release APK's WebView cannot be inspected. `BRULION_ANDROID_E2E=1` makes
`scripts/tauri-android-build.sh` compile the library with the `tauri/devtools` feature (wry then
calls `WebView.setWebContentsDebuggingEnabled(true)`; it is compiled only under `debug_assertions`
or `devtools`), sign with the throwaway key (keystore secrets are ignored) and name the output
`dist-android-tauri/brulion-<version>-<abi>-e2e.apk`. It refuses AAB and Play builds. Release
builds stay as they were, and are checked: the rust and package stages look for the
`setWebContentsDebuggingEnabled` name in every packaged `libbrulion_lib.so`
(`tauri-android-helpers.py verify-package --webview-debugging forbid|require`, tested in
`tests/scripts/tst_tauri_android_helpers.sh`); a release APK carrying it, or an E2E APK without it,
fails the build.

```bash
BRULION_ANDROID_E2E=1 BRULION_ANDROID_TARGETS=x86_64 scripts/tauri-android-build.sh
```

### What the tests check

`tests/android/brulion.e2e.test.mjs` runs in order on one device, each test building on the state
the previous one left:

1. **First run**: `pm clear`, launch, the welcome wizard's four steps, the start screen's proposed
   folder, then today's journal with `vault.status` open on that folder.
2. **A journal entry** typed with trusted input (a touch tap on `outliner-append-trigger`,
   `Input.insertText`, Enter as `Input.dispatchKeyEvent`) shows in today's journal and is saved as
   one block in the day's file (`journal.list` + `page.read`).
3. **Persistence**: `am force-stop`, relaunch, no wizard, the same notebook and the entry. The
   relaunch is a cold start: the job log records the time from `am start` to today's journal on
   screen and the WebView's startup marks ("The cold start").
4. **Share**: `am start -a android.intent.action.SEND … ShareActivity` opens the share sheet with the
   text; Save appends it to today's journal.
5. **System Back** (`input keyevent KEYCODE_BACK`) closes an open share sheet without saving and
   keeps the app in front; on the root screen it leaves the app (the resumed activity is no longer
   Brulion's).
6. **Reminders**: a block `Zadzwonić do Łucji ⏰ <date> <time>` typed in the journal makes
   `dumpsys alarm` list an alarm of `io.github.januszbit.brulion` (none before).
7. **Rotation and sizes**: landscape (`cmd window user-rotation lock 1`), then `wm size 720x1600` and `1800x1400`:
   no horizontal overflow (`scrollWidth <= clientWidth`), the entry visible, a tap still opens a new
   block.
8. **Font size, display size, navigation mode**: with a block being typed, `settings put system
   font_scale 1.15` and `wm density` up and down leave the page as it is, with the text, the caret, the
   insets and the width of a page of that size. Another navigation mode (`cmd overlay
   enable-exclusive`) makes the window anew in the same process: the text is on the page and in the
   file, the bars' colours and Back work, the old page is gone, a permission question is answered, the
   insets equal those of a fresh start, and a text shared meanwhile opens the share sheet.
9. **Windows made anew without end**: while the page asks twelve questions at a time, Android's bold
   text (`settings put secure font_weight_adjustment`) changes again and again, two changes at a
   time, and after each pair the new page gets an answer, in the same process
   (`BRULION_E2E_WINDOW_CHANGES`: 40 changes on a pull request, 500 nightly and on demand;
   docs/ANDROID.md "The copy of wry").
10. **Font size and zoom**: with `font_scale 1.15` the root font size is 18.4 px in each of 12 cold
   starts and with the keyboard up; "UI & editor zoom" at 110 % makes it 20.24 px, also with the
   keyboard, in both themes and after `am force-stop`.
11. **Home with a field open**: a text typed into the "add a block" row is in the day's file, read
   through adb, once the app is in the background; back in the app the row has the focus, the text and
   the caret it had, and the job log says which of `blur`, `focusout` and `visibilitychange` came. It
   is typed on, and after Home and `am kill` the next start shows the text once.
12. **Private device state & adoption**: opening a shared-storage notebook seeded with legacy
   `<notebook>/.brulion/state` (Polish version history and `store.json`) adopts it into private
   `<app data>/vaults/<id>`, removes `.brulion/state`, keeps new history and App Lock out of the
   synced folder, and preserves both across `am force-stop` and relaunch.
13. **Index cache on background & cold start**: seeds 220 Polish notes (above the 200-note cache
   threshold) into a shared-storage notebook before a cold start, reads the start's `startup:
   index:` line (`cache absent`, from logcat or `diag_get_logs` through the WebView), sends the app
   to the background (`input keyevent KEYCODE_HOME`) so `WindowEvent::Suspended` saves
   `index-cache.bin` into private `<app data>/vaults/<id>` (never into `<notebook>/.brulion/state`),
   then force-stops and restarts so the next cold start logs `… from the index cache, 0 parsed
   (cache used; full-text index from the cache)` and Search answers from it — recording both
   cold-start times in the job summary (`tests/android/summary.mjs`). A follow-up edit and
   `KEYCODE_HOME` verify that `WindowEvent::Suspended` rewrites `index-cache.bin` immediately
   (without waiting for the 10-minute periodic dirty timer) and the next cold start still parses
   0 notes.
14. **Mobile QA surface & pairwise option sweep**: seeds a kitchen-sink Polish/EN/DE QA vault
    (`tests/android/lib/qa-vault.mjs`), sweeps every reachable mobile destination, all 20 Android
    Settings sections, mobile chrome surfaces/overlays, and the 9-profile 2-way pairwise option
    matrix (`theme × language × density × borderlessSheet × editorMode × viewport`) via
    `tests/android/lib/sweep.mjs`, asserting zero uncaught JS errors, zero `render-error`
    fallbacks, zero horizontal overflow, and 100% pairwise coverage, while writing `qa-report.md`
    and `qa-report.json` to `dist-android-e2e/`.

Typed and shared text is Polish with diacritics. Every step saves a screenshot (CDP
`Page.captureScreenshot`, or `adb exec-out screencap` outside the app) to `dist-android-e2e/`;
a failed test also saves `FAILED-<test>.logcat.txt` and a device screenshot, and the run ends with
the whole `logcat.txt`.

### How the driver works

`tests/android/lib/` holds the driver:

- `adb.mjs` — `adb -s <serial>` for every call. The device is `BRULION_E2E_SERIAL` (or
  `ANDROID_SERIAL`), else the only running emulator; a phone is used only when named.
- `cdp.mjs` — a small CDP client. `/json` on the forwarded port lists targets; the WebSocket opens
  **without an `Origin` header** (Node sends none), as Chromium refuses unknown origins. The page is
  the target whose `description` says `attached` and `visible`; `PageSession` looks before each
  command and follows the app to a new page when Android made its window anew (the old WebView stays
  listed for a while, detached but still "visible").
- `index-cache.mjs` — parsing `startup: index:` lines from logcat (`RustStdoutStderr`, scoped by
  PID) or `diag_get_logs`, formatting/parsing cold-start diagnostics shared with `summary.mjs`, and
  inspecting private `<app data>/vaults/<id>` files (via direct root shell, `run-as`, `su`, or
  `adb root` on AOSP `userdebug` emulators). Pure unit tests live in `tests/android/unit/`
  (`node --test tests/android/unit/*.test.mjs`).
- `app.mjs` — `BrulionApp`: `launch`, `forceStop`, `clearData`, `removeStored` (a `localStorage`
  entry, gone for the starts to come), `connect` (`pidof` →
  `adb forward tcp:<port> localabstract:webview_devtools_remote_<pid>` → `/json` →
  `webSocketDebuggerUrl` of the `http://tauri.localhost` page on the screen), `evaluate`, `waitFor`,
  `waitForSelector`, `tap` (`Input.dispatchTouchEvent` at the element's centre), `tapSlider`, `click`
  (`Input.dispatchMouseEvent`), `insertText`, `press`, `systemBack`, `screenshot`, and `rpc(method,
  params)`, which calls the app's typed RPC from inside the page as its own frontend does:
  `window.__TAURI_INTERNALS__.invoke('rpc', { method, params })` (present although
  `withGlobalTauri` is `false`). Elements are found by `data-testid` (`tid('journal-day-today')`) or
  by visible text (`{ text, within }`).
- `layout-health.mjs` and `layout-health-allow.json` — the Node side of the layout-health probe
  (see "Layout-health probe" above): the reviewed allow-list, its validation and matching, and the
  tracker both sweeps use; the sweep reads the page's probe through
  `window.__BRULION_QA_COVERAGE__.layoutProbe()`.
- `mobile-qa.mjs`, `qa-vault.mjs`, `sweep.mjs` — the partially-automated mobile QA helpers:
  canonical surface manifest (`tests/android/mobile-surface-manifest.json`, kept in 1:1 sync with
  `DestinationKind`, `SettingsSectionId`, and `AppShell.tsx` overlays by
  `tests/scripts/tst_mobile_qa_manifest.py`), deterministic 2-way pairwise option-matrix generator,
  kitchen-sink QA vault seeder, runtime coverage evaluator (`window.__BRULION_QA_COVERAGE__`), and
  the shared sweep runner used by `scripts/mobile-qa-sweep.mjs` and `.agents/skills/mobile-qa/`.

### Running it locally

An x86_64 emulator with KVM, an E2E APK and Node 22:

```bash
# 1. The APK (see "The E2E build"): dist-android-tauri/brulion-<version>-x86_64-e2e.apk
# 2. A private, headless emulator on its own port (never a shared AVD or the default device):
emulator -avd <your-avd> -port 5594 -no-window -no-audio -no-boot-anim -no-snapshot -wipe-data &
# 3. The tests (they install the APK, wipe the app's data and run the steps above):
BRULION_E2E_SERIAL=emulator-5594 \
BRULION_E2E_APK=dist-android-tauri/brulion-0.45.1-x86_64-e2e.apk \
  node --test --test-concurrency=1 'tests/android/*.test.mjs'
# 4. Stop the emulator by its serial:
adb -s emulator-5594 emu kill
```

On NixOS the SDK's emulator runs under `steam-run`, and the npm Tauri CLI that the prepare stage
uses needs `liblzma` (`LD_LIBRARY_PATH=$(nix build --print-out-paths --no-link nixpkgs#xz.out)/lib`).
Never restart the adb server (`adb kill-server`) while a phone is attached: it asks for USB debugging
consent again.

### Driving the app as an agent

The same driver serves an agent that wants to look at or operate the Android app (the desktop's
`brulion --remote-control` does not exist on Android). A short script is enough:

```js
import { Adb, resolveSerial } from './tests/android/lib/adb.mjs';
import { BrulionApp, tid } from './tests/android/lib/app.mjs';

const app = new BrulionApp({ adb: new Adb(await resolveSerial()), artifactsDir: 'shots' });
await app.launch();                                   // start or bring to front, then connect
console.log(await app.rpc('vault.status'));           // app state through its own RPC
await app.tap(`${tid('journal-day-today')} ${tid('outliner-append-trigger')}`);
await app.insertText('Notatka od agenta');
await app.press('Enter');
await app.screenshot('after-typing');                 // shots/01-after-typing.png
await app.disconnect();
```

Chrome's `chrome://inspect` on the host shows the same WebView once its port is forwarded.

For full-surface mobile QA without skipping views, settings, or option combinations, run the
partially-automated sweep CLI (`.agents/skills/mobile-qa/SKILL.md`):

```bash
node scripts/mobile-qa-sweep.mjs --plan                                  # surface plan + 9-profile pairwise matrix
node scripts/mobile-qa-sweep.mjs --seed-dir /tmp/brulion-qa-vault        # offline kitchen-sink QA vault
BRULION_E2E_SERIAL=emulator-5594 node scripts/mobile-qa-sweep.mjs --android --out /tmp/brulion-qa
node scripts/mobile-qa-sweep.mjs --check-coverage /tmp/brulion-qa/qa-report.json --strict-auto --require-pairwise
```

### In CI

`.github/workflows/android-e2e.yml` runs nightly, on `workflow_dispatch`, and on pull requests
labelled `e2e-android`. Its `build` job calls `tauri-android.yml` with `e2e: true` (one x86_64 Rust
job with its own `tauri-android-e2e-rust-*` cache falling back to the release cache, packaging
without signing secrets, no Kotlin lint; artifact `brulion-tauri-android-e2e`). The `emulator` job
enables KVM, boots an API 34 x86_64 AOSP image (no Play services, cached), runs the tests with the
spec and JUnit reporters, writes the passed/failed steps and cold-start timings (with and without
the index cache) to the job summary (`tests/android/summary.mjs`) and uploads `android-e2e-results`
(screenshots, logcat, the JUnit report, the emulator log).

## Building & CI Verification

`.github/workflows/tauri.yml` verifies that both the desktop and the Android shell build and pass
their unit tests (the running apps are tested by `desktop-e2e.yml` and `android-e2e.yml`, above):

- **Linux desktop (`tauri-linux`)** — builds the real React 19 + Vite frontend in `web/` (`web/dist/`
  with all bundled UI fonts), checks `Cargo.lock` and `rustfmt`, runs Clippy (`-D warnings`) and
  workspace tests (`cargo test --locked --workspace`), and builds the real Linux `brulion` binary
  embedding `web/dist/` (`cargo build --locked --bin brulion --features tauri/custom-protocol`).
- **Android (`tauri-android-check`)** — runs Clippy (`-D warnings`) and builds the real Android
  ARM64 shared library (`cargo build --locked --lib --target aarch64-linux-android`, producing
  `target/aarch64-linux-android/debug/libbrulion_lib.so`) using the preinstalled Android NDK.

For release packaging, cross-manifest version syncing (`scripts/sync-versions.py`), Android signing
secrets, and cutover instructions, see [docs/RELEASE_TAURI.md](RELEASE_TAURI.md).
