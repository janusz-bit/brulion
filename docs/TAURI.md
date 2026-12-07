# Brulion Tauri v2 Shell & IPC Contract

`src-tauri/` is Brulion's standalone Tauri v2 desktop (Linux, Windows, macOS) and Android shell.
It links directly to the pure-Rust `rust/crates/brulion-*` workspace crates and exposes a typed
JSON-RPC backend alongside essential native shell and Android capabilities.

`src-tauri/Cargo.toml` is its own Cargo workspace (with member `plugins/brulion-android`) so its
`Cargo.lock` stays isolated from `rust/Cargo.lock` and C++ Qt CMake builds.

## Native Shell Commands

| Command | Args (JS camelCase) | Returns |
|---|---|---|
| `rpc` | `{ method, params? }` | JSON value from `AppBackend::dispatch`; rejects with `{ code, message, details? }` |
| `default_vault_dir` | – | `string` (desktop: `~/Brulion`; Android: `/storage/emulated/0/Brulion` if writable, else `<app data>/vault`) |
| `allow_vault_assets` | `{ root }` | `null`; adds `root` (recursive) to the asset-protocol scope so `convertFileSrc` can display vault images/media |
| `watch_start` | `{ root }` | `null`; starts recursive watcher, emits `brulion://fs-events` and refreshes `AppBackend` (emitting `vault.changed` on `brulion:event`) |
| `watch_stop` | `{ root }` | `null` (for one root the last `watch_start`/`watch_stop` call wins, even while a start is still running) |
| `set_close_to_tray` | `{ enabled }` | `null` (desktop: closing the main window hides it to the tray; ignored without a tray; no-op on mobile) |
| `quit_app` | – | `null` (exits the app at once; the answer to `brulion://quit-requested`) |
| `show_main_window` | – | `null` (shows, un-minimises and focuses the main window) |

### Shell Events

* `brulion:event` — push notifications from `AppBackend` with `{ event, payload }` (e.g.
  `theme.changed`, `vault.changed`, `page.changed`, `tasks.changed`, `tabs.changed`,
  `settings.changed`).
* `brulion://fs-events` — debounced (~300 ms) raw filesystem batches `{ root, events, rescan? }`.
* `brulion://quit-requested` — emitted on desktop quit (no payload): flush pending edits, then call
  `quit_app` (forced exit after 3 s grace period).

## Typed RPC Methods (`invoke('rpc', { method, params })`)

| Method | Purpose |
|---|---|
| `app.bootstrap` | Platform, language, Nocny 2 `--brulion-*` CSS variables, open vault metadata, recent vaults |
| `theme.getCssVariables` | Active `--brulion-*` CSS custom properties from `brulion-app-ui` |
| `theme.setAppearance` | Update `dark`, `newLook`, `accent`, `customAccent`, surfaces; emits `theme.changed` |
| `vault.open` / `vault.create` / `vault.close` / `vault.status` | Open/create/close/inspect a real vault folder via `brulion-vault` + `brulion-index` |
| `tree.list` | Folders, pages, task/overdue counts, favorites, recent pages |
| `journal.list` | Daily journal notes + today's state strip (overdue count, next alarm/reminder) |
| `page.read` / `page.write` / `page.create` / `page.rename` / `page.delete` | Note CRUD with compare-and-swap `expectHash`, link-preserving rename, and trash |
| `page.backlinks` / `page.outline` | Incoming links, unlinked mentions, and parsed Markdown headings |
| `tasks.list` / `tasks.toggle` / `tasks.add` | Task listing/filtering, status toggling, and natural-language capture into journals or pages |
| `calendar.range` | Date-range items via `brulion-reminders::calendar_items` |
| `search.query` | Full-text BM25+ search and quick-switcher page suggestions |
| `tags.list` / `graph.data` | Tag index and link graph nodes/edges |
| `commands.list` / `tabs.state` / `tabs.navigate` | Command palette ranking and `TabSet` navigation state |
| `settings.get` / `settings.set` | Shell settings and open vault config |
| `sync.status` / `agents.list` | Sync status and ACP agent presets |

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
| `schedule_reminders` | `{ items: AndroidReminder[] }` | `{ scheduled: number; exact: boolean }` — replaces the whole set |
| `take_activation` | – | `{ path?: string; line?: number }` — notification tap that opened the app (cleared on read) |

`AndroidReminder = { id: number /* int32; a uint32 is wrapped into int32 */; title: string; body: string; at: number /* epoch ms */; alarm: boolean; path: string; line: number; ringMinutes?: number /* alarms: ring time, default 10, clamped to 1–60 */ }`.

The plugin also emits the event `notification-activated` `{ path, line }` (listen with
`addPluginListener('brulion-android', 'notification-activated', cb)`).
