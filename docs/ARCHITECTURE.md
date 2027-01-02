# Brulion — architecture

Brulion is an offline-first Markdown notes app: Obsidian-style plain files, a Logseq-style
block outliner with daily journals, calendar, reminders and alarms, calculations and tables,
live queries, sync through Syncthing (plain folder) or Nextcloud (WebDAV), and import/export from
other apps.

One pure-Rust core and application backend (`rust/crates/brulion-*`), a shared language-neutral
contract layer (`contracts/`), a pure-Blood (`v0.0.30`) engine with audited Rust E2EE/TLS
(`blood/` + `blood/ffi-bridge/`), and the thin React 19 / TypeScript / Vite frontend (`web/`) serve
five targets:

| Target | Shells & packaging | Vault storage | Reminders & host integration |
|---|---|---|---|
| **NixOS / Linux desktop** | Tauri v2 (`src-tauri/`, WebKitGTK; Nix flake `.#brulion`, NixOS module, `.AppImage`, `.deb`, `.rpm`) and native **GTK4 / Libadwaita** (`blood/native-shells/linux-gtk4/`, `.tar.gz`, `.deb`, `v0.58.0+`) | plain folder (e.g. Syncthing folder) | desktop notifications, system tray, recursive filesystem watcher, IPC remote-control socket (`docs/TAURI.md`, `docs/NATIVE-UI.md`) |
| **Windows** | Tauri v2 (`src-tauri/`, WebView2; NSIS/MSI installers, portable ZIP) and native **WinUI 3** (`blood/native-shells/windows-winui3/`, portable `.zip`, `v0.58.0+`) | plain folder | Windows toast notifications, system tray, recursive filesystem watcher, named-pipe remote control (`docs/WINDOWS.md`, `docs/NATIVE-UI.md`) |
| **macOS (and iOS)** | Tauri v2 (`src-tauri/`, WKWebView; `.dmg`) and native **SwiftUI** (`blood/native-shells/apple-swiftui/`, `.app`/`.dmg`/`.tar.gz`, `v0.58.0+`) | plain folder | macOS notifications, system tray, recursive filesystem watcher, IPC remote-control socket (`docs/TAURI.md`, `docs/NATIVE-UI.md`) |
| **Android** | Tauri v2 (`src-tauri/`) with the `brulion-android` Kotlin plugin (`src-tauri/plugins/brulion-android/`; APK, AAB, F-Droid repo) and native **Kotlin / Jetpack Compose** (`mobile/`, `arm64-v8a` APK, `v0.58.0+`) | shared folder, Storage Access Framework folder sync, or app storage + Nextcloud | native `AlarmManager` reminders/alarms, background sync worker, home-screen widgets, share intent (`docs/ANDROID.md`, `docs/NATIVE-UI.md`) |
| **Browser** | WebAssembly (`src-wasm/`, `brulion-wasm`, `wasm-bindgen`) + `web/` static PWA bundle (`docs/WASM.md`) | in-memory `MemFs` persisted as IndexedDB snapshots, import/export, Nextcloud/GitHub sync | browser Notification API while open (`docs/WASM.md`) |

On the desktop, `brulion-cli` (`rust/crates/brulion-cli`, binary `brulion-cli-rs`, installed as
`brulion-cli`) provides scripts and AI agents with note commands, an MCP server
(`brulion-cli mcp` / `mcp serve`), ACP agent relay (`brulion-cli acp serve` / `acp agent`), and
live desktop remote control (`brulion-cli app …`) — see `docs/CLI.md`.

## Layers

```
┌──── UI Frontends ──────────────────────────────────────────────────────────────────────────┐
│  web/ (React 19, TypeScript, Vite — Tauri desktop/Android & Browser WASM; Nocny 2 tokens)  │
│  blood/native-shells/{linux-gtk4,apple-swiftui,windows-winui3} & mobile/ (Jetpack Compose) │
├──── Typed JSON-RPC, C11 ABIs & Language-Neutral Contracts (contracts/) ────────────────────┤
│  243 RPC methods & ShellEvent · protocol.generated.ts · rpc-contract.v1.json               │
│  brulion_ffi.h (brulion-platform-ffi) · libbrulion_blood C11 ABI · design-tokens.v1.json   │
│  contracts/i18n/{en,pl,de}.json · blood/native-clients/{gtk4,swift,kotlin,csharp}/         │
├──── Platform Hosts & Engines ──────────────────────────────────────────────────────────────┤
│  rust/crates/brulion-app-host (HostRuntime, HostEventSink, keychain, paths, tokens)        │
│  blood/ (38 pure-Blood packages, v0.0.30 + blood/ffi-bridge/ hybrid router to Rust E2EE)   │
│  src-tauri/ (Linux, Windows, macOS, Android + plugins/brulion-android Kotlin plugin)       │
│  src-wasm/  (brulion-wasm: MemFs + BrowserClock over wasm-bindgen)                         │
│  rust/crates/brulion-cli (standalone CLI, MCP, ACP, remote-control client)                 │
├──── Application layer (rust/crates/brulion-app-*, 16 crates) ──────────────────────────────┤
│  brulion-app-shell · host · editor · ui · io · attachments · code · widgets · terminal ... │
├──── Core crates (rust/crates/brulion-*, 93 crates total) & plugins/ ───────────────────────┤
│  markdown · dates · calc · vault · index · search · sync · reminders · crypto · encryption │
│  · drawing · canvas · dataview · views · extensions (host API) · wasm-plugins (wasmi) · .. │
│  plugins/ (wasm32-unknown-unknown guest SDK + built-in WASM plugins: nawyki, silownia, …)  │
└────────────────────────────────────────────────────────────────────────────────────────────┘
```

Five Cargo workspaces plus the Blood and Android Compose workspaces live in the repository: `rust/`
(core, application crates, `brulion-app-host`, `brulion-app-shell`, `brulion-platform-ffi`,
`brulion-cli`), `src-tauri/` (desktop and Android Tauri shell), `src-wasm/` (browser WASM shell),
`plugins/` (`wasm32-unknown-unknown` WASM plugins), `rust/atrament/` (superseded GPU UI crates kept
as a historical record, `docs/DECISIONS.md`), `blood/` (Blood `v0.0.30` engine, C11 ABI, hybrid
bridge, codegen, and desktop native shells), and `mobile/` (Kotlin Multiplatform / Jetpack Compose
Android shell).

### Principles

1. **Files are the truth.** Notes are `.md` files in a folder; indexes are rebuilt from them.
   Device-local state (sync bookkeeping, merge bases, version history, settings, caches) lives in
   platform app-data storage, never inside the synced vault.
2. **Offline first.** Everything works without network. Sync runs opportunistically in the
   background, never blocks editing, and never discards edits (3-way merge or conflict copy +
   resolver UI).
3. **Compatible with Obsidian (+Tasks plugin) and readable by Logseq** — see `docs/SYNTAX.md`.
4. **Core is GUI-free, safe Rust, and unit-tested.** Every `rust/crates/brulion-*` crate (except
   the C11 FFI boundary `brulion-platform-ffi/src/lib.rs`) enforces `#![forbid(unsafe_code)]` and
   `[lints] workspace = true` (verified by `scripts/rust-bridge-check.py`), compiles across
   desktop, Android, and `wasm32-unknown-unknown`, and is tested with `cargo test --workspace`.
5. **Trilingual interface (English, Polish, German).** Web strings live in
   `web/src/i18n/{en,pl,de}.ts` (exported to `contracts/i18n/{en,pl,de}.json`); Rust strings use
   `tr!` with translations in `rust/crates/brulion-tr/src/catalog.rs`; Android plugin strings live
   in `src-tauri/plugins/brulion-android/android/src/main/res/values*/strings.xml`. See
   `docs/UI-COPY.md` for copy rules and parity checks.
6. **Round-trip fidelity.** Editing one block preserves untouched bytes of the file (line endings,
   indentation, BOM, unknown syntax).
7. **Deterministic time.** Core logic receives timestamps from its host clock rather than reading
   global state directly; `brulion-cli --now` pins time for reproducible commands and tests.
8. **Audited security & explicit host boundaries.** End-to-end encryption (`brulion-crypto`,
   `brulion-encryption`), App Lock (`brulion-applock`), vault path jailing (`brulion-vault`,
   `brulion-app-host::paths`), and TLS (`rustls`) stay in audited Rust across every shell. Host
   capabilities unavailable in a given environment fail closed with explicit error codes rather
   than silent stubs (`docs/THREAT_MODEL.md`).
9. **Blood-first for new code (`2027-01-02`).** All new domain logic, parsers, validators, codecs,
   state machines, orchestration, CLI features, and WASM plugins are written in pure Blood
   (`v0.0.30`, `blood/packages/`, `caps: []` by default, zero `std.crypto` imports) unless
   technically impossible or covered by an explicit exception in `.claude/rules/blood.md`
   (`docs/DECISIONS.md`).

Current build, test, and packaging commands live in `CLAUDE.md` ("Commands & verification") and
`docs/RELEASE_TAURI.md`; the Tauri v2 desktop/Android shell and RPC contract in `docs/TAURI.md`;
the browser WebAssembly shell in `docs/WASM.md`; the CLI/MCP/ACP and remote control in
`docs/CLI.md`; the native platform UIs and Blood engine in `docs/NATIVE-UI.md` and
`docs/BLOOD-MIGRATION-REPORT.md`; and the completed Rust migration record (R1–R13, P1–P18) in
`docs/RUST.md`.

## Core & application crates (`rust/crates/brulion-*`)

The `rust/` workspace holds 93 `brulion-*` crates (edition 2024, `#![forbid(unsafe_code)]` enforced
across every crate except `brulion-platform-ffi/src/lib.rs`). Text is UTF-8 and positions are byte
offsets. Key groups:

* **Syntax, parsing & math:** `brulion-markdown` (full Obsidian/Logseq block & inline dialect,
  X/YouTube embeds; bump the parse-cache format version whenever `parse_note` changes its output),
  `brulion-dates` (natural-language PL/EN/DE dates, recurrences, civil wall-clock times),
  `brulion-calc` (bounded Pratt calculator + table formulas), `brulion-syntax`, `brulion-text`,
  `brulion-text-offsets`, `brulion-spell`, `brulion-writing`, `brulion-vim`.
* **Vault, indexing & queries:** `brulion-vault` (`Vault`, `StdFs`, `MemFs`, `History`, `LocalStore`,
  atomic compare-and-swap writes, trash, moves), `brulion-notebook` (page lifecycle, periodic notes,
  `day_note` encrypted-day protection, clean-up, templates), `brulion-index` (`VaultIndex`, backlinks,
  tasks, tags, properties, index cache serialization), `brulion-search` (diacritic-folding full-text
  search), `brulion-semantic`, `brulion-dataview` (Dataview & Bases query engine), `brulion-views`
  (table/gallery/board cell evaluation), `brulion-stats`, `brulion-schedule`, `brulion-periodic`.
* **Sync, calendars, publishing & I/O:** `brulion-sync` (WebDAV/Nextcloud sync engine, 3-way merge,
  mass-deletion guards, E2EE `EncryptingTransport`), `brulion-caldav` (`caldav`: CalDAV accounts,
  ICS subscriptions, VEVENT/VTODO sync), `brulion-github` (GitHub REST notebook sync),
  `brulion-backup` (scheduled ZIP backups, integrity verification, staged restore),
  `brulion-io` (19 import/export formats, XSS-safe HTML & Pandoc export, clipboard HTML→Markdown),
  `brulion-cloudimport`, `brulion-mstodo`, `brulion-publish` (static & password-protected publishing),
  `brulion-clipper` (Web Clipper HTML→Markdown), `brulion-webpicture` (SSRF-guarded remote images).
* **Media, visual & study modules:** `brulion-drawing` (Excalidraw-compatible SVG/JSON/.excalidraw.md
  drawings, stroke outline, element-level merge), `brulion-canvas`, `brulion-chart`,
  `brulion-diagram` (`diagram`: pure-Rust Mermaid flowchart/sequence/pie SVG renderer, zero script
  execution), `brulion-docscan` (`docscan`: document edge detection & perspective crop),
  `brulion-pdfoutline` (bounds-checked PDF outline/annotation parser), `brulion-qr`, `brulion-media`,
  `brulion-attachments`, `brulion-comments`, `brulion-fsrsfit`, `brulion-reminders`.
* **Security, automation, AI & Code mode:** `brulion-crypto`, `brulion-encryption`,
  `brulion-applock`, `brulion-secretdrop`, `brulion-automation` (`brulion://` URI policy),
  `brulion-webhook`, `brulion-ai`, `brulion-chat`, `brulion-aireport`, `brulion-agentlimits`,
  `brulion-agentusage`, `brulion-acp`, `brulion-tailscale`, `brulion-gitcli`, `brulion-codethreads`,
  `brulion-codefiles`, `brulion-codeai`, `brulion-term`, `brulion-ipc`, `brulion-log`.
* **Extensions & WebAssembly plugins:** `brulion-extensions` (extension host contract, pure-Rust
  types, view tree, reactions, app API, themes, macros, and built-in metadata; Luau was removed in
  Plugin Kernel Stage 2) and `brulion-wasm-plugins` (pure-Rust `wasmi` interpreter hosting
  `plugins/{nawyki,silownia,fiszki,asystent}` built against `plugins/brulion-plugin-sdk`, verified
  against `rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256`, plus pure-Blood ABI v2 SDK in
  `blood/packages/brulion_plugin_sdk/`).
* **Application & host layer (`brulion-app-*` + `brulion-platform-ffi`):** `brulion-app-shell`
  (243 typed JSON-RPC methods and `ShellEvent`, TypeScript & JSON Schema codegen via
  `brulion-rpc-tsgen`), `brulion-app-host` (Tauri-free `HostRuntime`, `HostEventSink`, OS keychain,
  vault path jail, `shell-state.json`, Nocny 2 token export), `brulion-platform-ffi` (C11 ABI
  `contracts/brulion_ffi.h`, including `brulion_session_host_effect`), plus domain app crates
  (`brulion-app-{attachments,code,diag,editor,extensions,io,notify,pdf,planning,scan,services,terminal,ui,widgets}`).
* **CLI & servers:** `brulion-cli` (standalone CLI, local/remote MCP, ACP host/agent, live remote
  control, `rustls` TLS in `commands/serve_tls.rs`) and `brulion-cli-serve` (OAuth 2.1 remote MCP,
  ACP HTTP/SSE host, webhooks).

## Platform shells (`src-tauri/`, `src-wasm/`, `blood/`, `mobile/`)

* **Tauri v2 desktop & Android (`src-tauri/`):** Connects `brulion-app-shell` and `brulion-app-host`
  to OS services: recursive watcher (`watch.rs`), sync (`sync.rs`), reminders (`reminders.rs`),
  WASM plugin runtime (`extensions_vm/`, `reactions.rs`), AI & ACP (`ai.rs`, `local_ai.rs`,
  `acp_agents.rs`, `remote_threads.rs`), Code mode (`code_mode.rs`, `code_tools.rs`, `code_pty.rs`),
  remote MCP & hook supervisors (`services.rs`), desktop tray/windows (`tray.rs`,
  `notebook_windows.rs`, `platform_desktop.rs`), local IPC remote control (`ipc_server/`), and
  optional `libbrulion_blood` bridge (`blood_engine.rs`, 12 live contract-exact RPCs).
* **Android Kotlin plugin (`src-tauri/plugins/brulion-android/`):** Native exact alarms and
  reminders (`AndroidReminder` in `Reminder.kt`), background sync/reminder worker, home-screen
  widgets, Share Target intake, Storage Access Framework folder sync, `BrulionFileProvider`
  (`OpenWith.kt`, `MediaShare.kt`), biometrics & `FLAG_SECURE` (`AppLock.kt`), and automation deep
  links (`Automation.kt`).
* **Browser WebAssembly (`src-wasm/`):** Compiles `brulion-app-shell` over `MemFs` and
  `BrowserClock` to `wasm32-unknown-unknown` via `wasm-bindgen`, exposing `window.__BRULION_WASM__`
  with IndexedDB snapshot persistence (`docs/WASM.md`).
* **Blood engine & four native platform UIs (`blood/`, `mobile/`, `contracts/`):** 38 pure-Blood
  (`v0.0.30`) packages (`34/38` `caps: []`, `253` files, `180,679` `.blood` LOC) implementing the
  243 RPCs (`231 NativeBlood + 12 RustCryptoFfi + 0 deferred`), 285 host commands (`brulion_host`),
  UI orchestration state (`brulion_ui_state`), and C11 ABI (`libbrulion_blood`), paired via
  `blood/ffi-bridge/` with audited Rust `brulion-platform-ffi` for E2EE/App Lock/TLS/`HostEffect`
  executors, driving CI-verified native shells (cutover paused `2026-12-31`, `docs/DECISIONS.md`) in
  GTK4/Libadwaita (`blood/native-shells/linux-gtk4/`), SwiftUI (`blood/native-shells/apple-swiftui/`),
  WinUI 3 (`blood/native-shells/windows-winui3/`), and Android Jetpack Compose (`mobile/`). See
  `docs/NATIVE-UI.md` and `docs/BLOOD-MIGRATION-REPORT.md`.

### The model on the device

On-device inference (local LLM, semantic embeddings, and Whisper speech recognition) is managed in
`src-tauri/src/local_ai.rs`, `src-tauri/src/speech.rs`, `src-tauri/src/media_semantic.rs`, and
`rust/crates/brulion-ai/` (`ModelKind::{Llm, Semantic, Speech}`). Models are stored outside the
synced notebook in platform app data (`<app data>/models/<kind>/`), downloaded only on explicit user
request, and executed without sending note content over the network. Builds without a local runtime
binary (such as the browser edition or hosts without `whisper-cli`/GGUF runtime) report explicit
unavailability errors (`whisper_binary_not_installed` / runtime-unavailable) rather than silent
fallbacks. Fine-tuning a custom Brulion model was dropped (`docs/DECISIONS.md`, 2026-11-27).

### Process memory

Memory hygiene on Linux/WebKitGTK is enforced by `src-tauri/src/process_memory.rs` and
`src-tauri/src/webview_memory.rs`:

* `prepare_linux_allocator_env()` sets `MALLOC_ARENA_MAX=2` (unless the user supplied a non-empty
  override, so `WebKitWebProcess`, `WebKitNetworkProcess`, and `WebKitGPUProcess` inherit it) and
  calls `mallopt(M_ARENA_MAX, 2)` on glibc at startup before worker threads spawn.
* `trim_heap()` / `schedule_trim()` coalesces and rate-limits (`MIN_TRIM_COOLDOWN = 2 s`) glibc
  `malloc_trim(0)` calls off the UI thread after heavy loads, index rebuilds, or notebook switches.
* `read_process_memory_kb()` parses Linux `/proc/<pid>/smaps_rollup` (`Rss` and `Pss` in KiB) for
  diagnostic reporting.

## Logging (the event log)

Users see it as **"Event log"** (route `logs`; in Polish "Rejestr zdarzeń" — not "Dziennik",
which is the journal). The pure-Rust logging engine lives in `rust/crates/brulion-log/`
(`Logger`, `LogFiles`, `entry.rs`, `redact.rs`) and is wired to platform files and diagnostics in
`src-tauri/src/diagnostics.rs` and `rust/crates/brulion-app-diag/`:

* **Structured entries & capture:** Messages carry severity (`debug`, `info`, `warning`, `error`)
  and subsystem category (`app`, `sync`, `net`, `vault`, `index`, `reminders`, `io`, `platform`).
  `Logger` redacts every message, truncates overlong lines, collapses identical consecutive repeats
  (`×N`), rate-limits debug/info bursts per category, retains recent entries in a bounded ring, and
  appends to rotating owner-only log files (`brulion.log` → `brulion.log.1`) in the platform state
  directory (in-memory only in the browser edition).
* **Secret redaction (`rust/crates/brulion-log/src/redact.rs`):** Idempotent, thread-safe redaction
  applied before lines reach the ring, disk files, exports, stderr, or sync history. Strips
  registered live secrets (`ScopedSecret`, in plain, percent-encoded, and Base64 forms),
  `Authorization`/`Cookie`/API-key headers, `Basic`/`Bearer` tokens, `user:password@` URL
  credentials, secret query/JSON key-value pairs, Nextcloud app passwords, and JWTs. Passwords,
  tokens, cookies, and note contents are never logged.
* **Sync history:** Stored in device-local app data (`<device state>/sync-history.json`, never in
  the synced vault) recording recent runs with trigger, outcome, error code, phase timings, and
  redacted per-file errors.

## Vault threading

Core vault operations (`rust/crates/brulion-vault/`) are deterministic and thread-safe at their
boundaries without spawning hidden threads inside core crates:

* **Backend serialization & blocking pool (`src-tauri/src/backend.rs`, `src-tauri/src/shell.rs`):**
  `AppBackend` protects the open `AppShell` (`Vault`, `VaultIndex`, `OpenNotes`) behind synchronized
  state and runs filesystem/network I/O on blocking worker threads so the GUI/WebView thread never
  stalls on disk or network latency.
* **Async compare-and-swap writes (`rust/crates/brulion-vault/src/vault.rs`):**
  `Vault::write_text_if_unchanged` and `Vault::write_text_if_unchanged_async` compare expected text
  and `ReadMark` stamps before committing an atomic temp-file + `fsync` + rename, snapshotting
  overwritten bytes into the mutex-protected `History` (`rust/crates/brulion-vault/src/history.rs`)
  before replacement. If another program modified the file in flight, the write reports `Changed`
  instead of clobbering external edits.
* **Recursive filesystem watcher (`src-tauri/src/watch.rs`):** One `notify` watcher per open vault
  root batches raw events over a 300 ms window (`BATCH_WINDOW`, bounded by `MAX_DRAIN = 10_000`),
  filters ignored folders (`.git`, `node_modules`) and temp files (`.brulion-tmp-*`, Syncthing
  `.tmp`), pairs rename cookies, collapses net per-path effects, refreshes the open backend vault,
  and emits `brulion://fs-events` and `vault.changed` notifications.

## Data safety

Notes arrive from untrusted or concurrent sources (sync, imports, external editors) and storage can
disappear underneath the app. Core crates enforce the following guards:

* **Vault storage & atomic writes (`rust/crates/brulion-vault/`):** Missing or remounted vault
  roots are never interpreted as deletions; writes refuse unavailable storage. Every note/file
  replacement writes a sibling `.brulion-tmp-*` file, flushes/syncs, verifies the target has not
  changed (`ReadMark` / `still_as_read` in `rust/crates/brulion-vault/src/util.rs`), snapshots the
  old bytes into device-local `History`, and renames atomically. Interrupted leftover temp files
  are ignored everywhere and pruned on open once stale.
* **Folder clock probing & own-write echoes (`rust/crates/brulion-vault/`):** Coarse or tick-stamped
  filesystems (FAT/exFAT, NTFS, older Linux/Android mounts) never assume equal timestamps mean equal
  bytes; unsettled files compare exact content, and folder clock probing determines whether an
  own-save directory timestamp can safely skip a relisting.
* **Symlinks & bounded reads (`rust/crates/brulion-vault/src/{vault,stdfs,scan,moves}.rs`):** File
  symlinks are never followed (blocking planted links such as `x.md → ~/.ssh/id_rsa`). Folder
  symlinks leaving the vault are refused by default (`follows_outside_links`, device-local only,
  never in `.brulion/config.json`). Reads are strictly bounded (`MAX_READ_BYTES` = 1 GiB; config
  files 1 MiB; scan limits for text files).
* **Ignored & protected paths (`rust/crates/brulion-vault/src/paths.rs`):** `.git`, `.obsidian`,
  `.brulion`, `.trash`, and their case-folded, trailing-dot/space, NTFS stream, 8.3 short-name, and
  invisible-character variants are excluded from sync, GitHub, backups, indexing, and normal page
  creation.
* **Editor & unsaved-work protection (`rust/crates/brulion-app-shell/`, `web/src/shell/`):**
  External modifications merge around the active block; if the edited block itself changed or was
  deleted externally, neither version overwrites the other (typed text is preserved below with a
  toast, `docs/TAURI.md`). Deleting pages or folders moves them to `.trash/`.
* **Publishing (`rust/crates/brulion-publish/`):** Publishes only explicitly selected items through
  escaping HTML rendering (no note script execution; search builds text nodes only). Hidden folders,
  conflicts, encrypted `.mdenc` pages, inline encrypted fragments, and `publish: false` pages are
  never published. Targets live in device state, never in the synced vault.
* **GitHub sync (`rust/crates/brulion-github/`):** Verifies downloaded blob hashes, sends remote
  deletions to `.trash/`, refuses `remote-empty` wipes, merges or keeps conflict copies on
  concurrent edits, fast-forwards branches only, and never touches hidden repo folders.
* **Backups (`rust/crates/brulion-backup/`):** Device-local backup schedules write atomic ZIP
  archives with vault-ID manifests, skip unchanged fingerprints, stream large files in 64 KiB
  chunks, validate every archive entry before restore (rejecting traversal, symlinks, non-NFC,
  decompression bombs, and case collisions), hold sync during restore, and create a safety backup
  first.
* **Remote images & rendering (`rust/crates/brulion-webpicture/`, `src-tauri/tauri.conf.json`):**
  Production CSP forbids `'unsafe-eval'` and inline scripts; note Markdown is escaped before render.
  Remote web pictures are fetched only with user consent through SSRF checks (`http`/`https` only,
  `is_private_host` blocking loopback/RFC1918/link-local/CGNAT on initial host and every redirect
  up to `MAX_REDIRECTS = 5`, no cookies/referrer, 20 MiB cap, magic-byte validation).
* **Device-local state & linear-time Unicode (`rust/crates/brulion-notebook/`, `rust/crates/brulion-util/`):**
  Device state (`<app data>/vaults/<id>`) and secrets are created owner-only (`0o700`/`0o600` on
  Unix). NFC normalization runs in bounded linear time (capping pathological combining-mark runs).
* **Browser persistence (`src-wasm/`, `web/src/rpc/wasmPersistence.ts`):** IndexedDB write-back
  never starts until initial snapshot load succeeds; blocked/private storage is reported explicitly.

### Sync guards

`rust/crates/brulion-sync/` enforces multi-layer guards on every WebDAV/Nextcloud sync pass:

* **Mass-deletion & empty-side guards:** Any pass that would delete more than 25% and at least 10
  files on either side pauses for explicit user confirmation (`expected_deletions` re-verified
  before applying; if the set changed, deletions stay held). A side where every previously synced
  file vanished (`LocalEmpty` / `RemoteEmpty`) is never mirrored automatically.
* **Move/rename preservation:** Local folder and page renames recorded by the rename journal (or
  matched by content/identity) execute via WebDAV `MOVE` (`Overwrite: F`) so moves do not trigger
  mass-deletion prompts; remote folder/file moves identified by `oc:fileid` (or unique ETag + size)
  rename locally so version history, favorites, and folds follow.
* **Empty-folder & conflict safety:** Folders are deleted only when genuinely empty on disk / fresh
  Depth-1 listing. Concurrent edits run three-way merge (element-by-element for drawings);
  unmergeable edits produce conflict copies for the Sync Center conflict resolver and preserve prior
  versions in `History`.
* **HTTP & redirect bounds:** Response bodies are capped per request class, recursive directory
  listings bound depth and entry counts, and redirects follow only the same server without
  downgrading HTTPS to HTTP (preventing `Authorization` header leakage).
* **Chat isolation (`docs/DECISIONS.md`, 2026-12-20):** Regular vault sync never syncs
  `.brulion/chats/`; AI and Code/Agent threads stay device-local and relay live over Tailscale/ACP.

## Security (encrypted notes and the app lock)

Full threat model, trust boundaries, and audited `unsafe` inventory live in `docs/THREAT_MODEL.md`.
Core cryptographic guarantees:

* **Pure-Rust audited primitives (`rust/crates/brulion-crypto/`):** Uses audited RustCrypto crates
  (`AES-256-GCM`, `AES-256-SIV`, `AES-CMAC`, `SHA-256`/`SHA-512`, `HMAC`, `HKDF`, `PBKDF2`). Keys,
  passphrases, and decrypted buffers live in `SecureBytes`/`Zeroizing` and are compared in constant
  time (`constant_time_equals`).
* **Encrypted notes & inline fragments (`rust/crates/brulion-encryption/`):** Compatible with
  Obsidian Meld Encrypt (`.mdenc` full-note files and `%%🔐…🔐%%` inline fragments; `AES-256-GCM`,
  `PBKDF2-HMAC-SHA512`). Decrypted plaintext stays in wiped memory only and is never written to
  disk, search indexes, index caches, logs, exports, or version history. Session passphrases and
  open encrypted notes auto-lock on wall-clock and monotonic idle timers (`SecurityState`), capping
  automatic password trials per fragment to prevent PBKDF2 DoS.
* **Encrypted journal days (`rust/crates/brulion-notebook/` `day_note`):** When a day's note is
  encrypted (`.mdenc`), writers never create a parallel plaintext `.md` page beside it; writes wait
  for unlock or fail closed while locked (`docs/TAURI.md`).
* **App Lock (`rust/crates/brulion-applock/`, `src-tauri/plugins/brulion-android/.../AppLock.kt`):**
  Protects the running app on a device (not raw filesystem access) with per-device salted
  `PBKDF2-SHA512` (210 000 rounds, never synced) and dual-clock exponential lockout backoff across
  restarts. Locking hides every window behind the lock overlay, drops note titles from detached
  window titles, clears decrypted notes, enables `FLAG_SECURE` / recents hiding on Android, redacts
  notifications/widgets, and restricts remote control to `hello`, `state` (redacted allowlist), and
  `quit`.
* **End-to-end encrypted sync (`rust/crates/brulion-sync/`, `docs/SYNC-ENCRYPTION.md`):**
  `EncryptingTransport` encrypts path segments (`AES-256-SIV`) and chunked payloads (`AES-256-GCM`,
  64 KiB chunks, `BRLN` v1 header, HKDF per-file keys) before anything leaves the device for an
  untrusted WebDAV/Nextcloud server.

## Build, test, packaging

Authoritative commands live in `CLAUDE.md` ("Commands & verification") and `docs/RELEASE_TAURI.md`:

* **Workspaces & toolchains:**
  * `nix develop` (from `flake.nix` + `nix/`) provides the pinned Rust toolchain (`rust/rust-toolchain.toml`,
    Linux/Android/Windows/`wasm32-unknown-unknown` targets), `cargo-deny`, Node.js 22, WebKitGTK
    libraries, and pre-commit hooks (`gitleaks`, `nixfmt`, `statix`, `deadnix`). Outside Nix,
    `scripts/rust-setup.sh` installs the pinned Rust toolchain.
  * `rust/` (`cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test`,
    `cargo deny --config deny.toml`, `scripts/rust-bridge-check.py`).
  * `web/` (`npm --prefix web ci && npm --prefix web run check && npm --prefix web run build` —
    `tsc --noEmit`, `oxlint --deny-warnings`, Vitest, Vite production bundle).
  * `src-tauri/` (Tauri v2 desktop & Android shell; Linux desktop E2E via `scripts/desktop-test.sh`
    and `tests/desktop/`; Android E2E via `tests/android/`).
  * `src-wasm/` (browser WebAssembly shell; `scripts/wasm-web-pack.sh` + headless Chromium
    Playwright E2E via `scripts/web-test.sh` and `tests/web/`).
  * `plugins/` (`wasm32-unknown-unknown` built-in WASM plugins built reproducibly by
    `scripts/build-wasm-plugins.sh` and verified by `builtin_freshness`).
  * `blood/` and `mobile/` (Blood `v0.0.30` backend, hybrid C11 bridge, GTK4/SwiftUI/WinUI 3/Android
    Compose native shells; CI in `.github/workflows/blood.yml` and `.github/workflows/native-release.yml`).
* **Hardening & verification posture:** Pure-Rust memory safety (`#![forbid(unsafe_code)]`),
  `panic = "abort"` in `rust/` release builds, static recursion auditing
  (`scripts/recursion-audit.py`), `rust/deny.toml` (`advisories`, `licenses`, `bans`, `sources`,
  `yanked = "deny"`), CI coverage enforcement (`tests/scripts/tst_ci_coverage.py`), IPC parity
  (`tests/scripts/tst_ipc_parity.py`), design-token parity (`tests/scripts/tst_design_tokens.py`),
  and contract freshness (`tests/scripts/tst_native_contracts.py`).
* **Packaging & releases:**
  * **NixOS:** `nix build .#brulion` (Tauri desktop), `nix build .#brulion-cli`, NixOS modules
    `programs.brulion`, `services.brulion-web`, `services.brulion-mcp`, `services.brulion-acp`
    (`docs/NIXOS.md`), verified by NixOS KVM VM tests (`web-vm`, `acp-vm`).
  * **Unified releases (`.github/workflows/tauri-release.yml` + `native-release.yml`):** Synchronized
    versions via `scripts/sync-versions.py`, producing Tauri v2 desktop packages (Linux
    `.AppImage`/`.deb`/`.rpm`, Windows NSIS/MSI/ZIP, macOS `.dmg`), signed Android APK/AAB + F-Droid
    repository (`fdroid.yml`), browser WASM ZIP + GitHub Pages (`app/`), standalone `brulion-cli`,
    Web Clipper archives (`clipper/`), and side-by-side native platform UI packages
    (`brulion-native-<version>-{linux-x86_64,macos-arm64,windows-x86_64,android-arm64-v8a}`).
