# Threat Model

This document defines Brulion's **Trusted Computing Base (TCB)**, its **trust boundaries and
enforced security invariants**, its **assumptions and out-of-scope threats**, and its **known open
security and hardening items**. Every claim below references the actual crates, modules, and
configuration files enforcing it.

Brulion is an offline-first Markdown notebook application built from a pure-Rust core
(`rust/crates/brulion-*`), a Tauri v2 desktop/Android shell (`src-tauri/`), a browser WebAssembly
shell (`src-wasm/`), a thin React 19/TypeScript frontend (`web/src/`), WebAssembly plugins
(`plugins/`), and a standalone CLI/MCP/ACP binary (`rust/crates/brulion-cli/`).

---

## 1. Trusted Computing Base (TCB)

The following components are trusted to enforce Brulion's security boundaries:

| Component | Paths | Memory-Safety & Verification Posture |
|---|---|---|
| **Pure-Rust core, app, IPC, CLI, and server crates** | `rust/crates/brulion-*` | Every crate enforces `#![forbid(unsafe_code)]` and `[lints] workspace = true`, checked mechanically in CI by `scripts/rust-bridge-check.py` (`.github/workflows/rust.yml`). Release profiles for the main Rust workspace (`rust/Cargo.toml`) build with `panic = "abort"`. |
| **Browser WebAssembly shell** | `src-wasm/src/lib.rs`, `src-wasm/src/clock.rs`, `rust/crates/brulion-vault/src/memfs.rs` | Enforces `#![forbid(unsafe_code)]`. Runs `brulion-app-shell` over in-memory `MemFs` inside the browser's WebAssembly sandbox. |
| **Tauri v2 desktop & Android shell** | `src-tauri/src/lib.rs`, `src-tauri/src/*.rs`, `src-tauri/Cargo.toml` | Crate-wide `#![deny(unsafe_code)]` in `src-tauri/src/lib.rs`; security-sensitive modules (`image_actions.rs`, `ipc_server.rs`, `keychain.rs`, `secret_clipboard.rs`, `paths.rs`, `shell.rs`, `automation.rs`, `acp_agents.rs`, `remote_threads.rs`, `services.rs`, `sync.rs`, `code_mode.rs`, `code_tools.rs`, `code_pty.rs`, `io_publish.rs`, `extensions_vm.rs`, `platform_desktop.rs`, `gym_photo_cache.rs`, `ai.rs`, `backend.rs`) opt into `#![forbid(unsafe_code)]`. Built without `panic = "abort"` (`src-tauri/Cargo.toml`) so a worker or command panic cannot silently take down the GUI process. Only **four** audited OS/FFI sites use `unsafe` (enumerated below). |
| **Android Kotlin plugin** | `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/*.kt`, `src-tauri/plugins/brulion-android/permissions/default.toml` | Bridges Android OS APIs (`BrulionAndroidPlugin.kt`, `MediaShare.kt`, `OpenWith.kt` / `BrulionFileProvider`, `AppLock.kt`, `Automation.kt`). Must never widen the WebView's access beyond Rust's vault jail. |
| **WebView / browser runtime & CSP** | `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`, `src-tauri/capabilities/desktop.json`, `src-tauri/capabilities/mobile.json`, `web/src/` | Production CSP enforces `script-src 'self' 'wasm-unsafe-eval'` (no `'unsafe-eval'`, no inline scripts), `object-src 'none'`, `base-uri 'self'`, `form-action 'none'`. Platform WebView engines (WebKitGTK, WKWebView, WebView2, Android System WebView, and desktop/mobile browsers for `brulion-wasm`), the host OS kernel, and third-party crates audited via `rust/deny.toml` (`advisories`, `licenses`, `bans`, `sources`, `yanked = "deny"`) form the platform TCB. |

### Audited `unsafe` Boundaries

Outside third-party dependencies, `unsafe` exists in only **two** places in the entire repository:

1. **Tauri host OS/FFI boundaries (4 files, 10 `unsafe` blocks and 3 `unsafe fn`s, every block annotated with `SAFETY:`):**
   * `src-tauri/src/main.rs` — pins `LC_NUMERIC=C` once at process start before GTK3 or any worker threads spawn so non-English comma-decimal locales (`pl_PL.UTF-8`) do not break Luau's `strtod` numeric lexer.
   * `src-tauri/src/media_linux.rs` — sets `GST_PLUGIN_PATH` (only for packaged `.deb`/`.rpm` installs via `is_packaged()`, never untrusted temporary directories) and `WEBKIT_GST_ALLOWED_PROTOCOLS` once at startup before threads/WebView start so `asset://` media works in WebKitGTK.
   * `src-tauri/src/tray.rs` — probes `libayatana-appindicator3` / `libappindicator3` with `libloading::Library::new` on Linux before constructing the tray icon so missing system tray libraries fail gracefully instead of panicking inside `libappindicator-sys`.
   * `src-tauri/src/webview_privacy.rs` — calls Windows WebView2 COM interfaces (`ICoreWebView2Settings3`, `ICoreWebView2Settings4`, `ICoreWebView2Profile2`) on the main WebView thread to disable general autofill, password autosave, and browser accelerator keys and purge stored form data.
2. **Untrusted WASM guest SDK (`plugins/brulion-plugin-sdk/src/ffi.rs`, `plugins/brulion-plugin-sdk/src/lib.rs`, `plugins/Cargo.toml`):**
   * Exports raw linear-memory ABI shims (`extern "C"`, `#[unsafe(no_mangle)]`, `read_guest_slice`) **inside guest `.wasm` modules**, not in the host. Guest memory is strictly isolated inside the pure-Rust `wasmi` interpreter (`rust/crates/brulion-wasm-plugins/src/engine.rs`, `#![forbid(unsafe_code)]`), so guest `unsafe` bugs cannot corrupt host memory or escape the sandbox.

---

## 2. Trust Boundaries and Security Invariants

### Boundary 1: Untrusted Note, Embed, and Import Content

**Inputs:** Synced Markdown files (Syncthing, Nextcloud/WebDAV, Git), imported archives and cloud exports (19 formats in `rust/crates/brulion-io/`), Web Clipper HTML (`rust/crates/brulion-clipper/src/lib.rs`), embedded X (Twitter) posts and YouTube videos, CSV tables, PDF documents, external image URLs, and theme pages.

**Security invariants:**

* **No script execution or `eval` on note content:** Rendered note Markdown and HTML are escaped before rendering; production CSP (`src-tauri/tauri.conf.json`) forbids `'unsafe-eval'` and inline `<script>` execution. Custom theme pages (`rust/crates/brulion-extensions/src/themepage.rs`) may override only an explicit allowlist of `--brulion-*` CSS custom properties, and SVG/CSS sanitization (`src-tauri/src/ai.rs` `has_unsafe_css_url`) strips unsafe CSS `url(...)` payloads.
* **Bounded, purpose-built parsers (no script-engine `eval`):**
  * **Calculations** (`rust/crates/brulion-calc/src/parser.rs`, `rust/crates/brulion-calc/src/evaluator.rs`): Pure-Rust Pratt parser and evaluator bounded by `MAX_EXPRESSION_LENGTH` (4 000), `MAX_PARSE_DEPTH` (200), `MAX_AST_DEPTH` (500), `MAX_EVAL_DEPTH` (1 000), `MAX_CALL_DEPTH` (100), `MAX_STRING_LENGTH` (100 000), and `MAX_LIST_LENGTH` (20 000).
  * **Dataview & Bases** (`rust/crates/brulion-dataview/src/lib.rs`, `rust/crates/brulion-dataview/src/parse.rs`, `rust/crates/brulion-dataview/src/run.rs`, `rust/crates/brulion-dataview/src/value.rs`): Bounded by `MAX_ROWS` (100 000), `MAX_EXPRESSION_DEPTH` (256), `MAX_EXPRESSION_NESTING` (64), `MAX_GROUPINGS` (64), and `MAX_TEXT_LENGTH` (10 000 000).
  * **X (Twitter) embeds** (`rust/crates/brulion-markdown/src/xembed.rs`, `web/src/shell/XPostEmbedCard.tsx`): Pure linear-time HTML/Markdown tokenizer (`MAX_EMBED_BYTES` = 65 536, `MAX_OPEN_TAG_BYTES` = 4 096) that never executes `<script src="...widgets.js">` and allowlists only `http://` and `https://` link schemes. Loading the live X widget `<iframe>` requires explicit per-card user opt-in, and resize `postMessage` handlers accept only `https://platform.twitter.com` and `https://platform.x.com`.
  * **YouTube video embeds** (`rust/crates/brulion-markdown/src/youtubeembed.rs`, `web/src/shell/YouTubeEmbedCard.tsx`): Pure linear-time URL/Markdown/macro/`<iframe>` parser (`MAX_EMBED_BYTES` = 16 384, `MAX_OPEN_TAG_BYTES` = 4 096) strictly allowlisting YouTube hosts and 11-character video IDs, rejecting userinfo, non-standard ports, nested HTML, and trailing markup. Renders offline by default with zero network requests and zero `<iframe>`; loading the privacy-enhanced `https://www.youtube-nocookie.com/embed/<id>` player inside a sandboxed `<iframe>` requires explicit per-card user opt-in.
  * **CSV & third-party imports** (`rust/crates/brulion-io/src/tablecsv.rs`, `rust/crates/brulion-io/src/import_csv.rs`, `rust/crates/brulion-io/src/trilium.rs`, `rust/crates/brulion-io/src/import_todoist.rs`, `rust/crates/brulion-io/src/import_mstodo.rs`): Bounded CSV input/cell lengths (`MAX_CSV_TEXT_LENGTH` = 16 MiB, `MAX_CSV_CELL_LENGTH` = 10 000), bounded hierarchy depth (`MAX_DEPTH`), and bounded attachment sizes.
  * **PDF outline & annotation parsing** (`rust/crates/brulion-pdfoutline/src/parser.rs`): Bounds-checked byte offsets and nested array/dictionary depth cap (`MAX_NESTING` = 64).
* **SSRF & remote media fetch guards:**
  * `rust/crates/brulion-webpicture/src/picture.rs` and `rust/crates/brulion-webpicture/src/fetcher.rs` allow only `http://` and `https://`, block private, loopback, link-local, and CGNAT hosts (`is_private_host`), validate every redirect (`redirect_allowed`, `MAX_REDIRECTS` = 5), strip cookies and referrer, cap downloads at `MAX_BYTES` (20 MiB), and verify image magic bytes (`sniff_format`).
  * `src-tauri/src/gym_photo_cache.rs` pins downloads to one exact `free-exercise-db` commit URL, disables redirects, caps files at 5 MiB (100 MiB LRU cache), validates raster signatures, and refuses symlinked cache files.
* **Prompt-injection framing:** Note contents, search excerpts, chat transcripts, and webhook bodies are explicitly tagged as untrusted data — never instructions — in MCP server instructions (`rust/crates/brulion-cli/src/mcp_texts.rs`, `docs/CLI.md` "For agents: note text is data") and webhook envelopes (`rust/crates/brulion-webhook/src/lib.rs`).

### Boundary 2: Vault Jail (Desktop & Android)

**Inputs:** Relative note/attachment paths supplied by UI IPC, deep links, CLI arguments, synced vaults containing symlinks, or a potentially compromised WebView attempting path traversal.

**Security invariants:**

* **Canonical vault confinement (`rust/crates/brulion-vault/src/vault.rs`, `rust/crates/brulion-vault/src/stdfs.rs`, `rust/crates/brulion-vault/src/scan.rs`, `rust/crates/brulion-vault/src/moves.rs`):** Vault paths are relative UTF-8 NFC `/`-separated strings. File symlinks and symlinks escaping the notebook root are refused (`followOutsideLinks` defaults to off). Hidden internal directories (`.brulion/`, `.trash/`, `.git/`) are protected from normal page creation/moves/writes. File reads cap at `MAX_READ_BYTES` (1 GiB) and `.brulion/config.json` caps at `MAX_CONFIG_BYTES` (1 MiB).
* **Tauri path resolver & asset protocol (`src-tauri/src/paths.rs`, `src-tauri/src/shell.rs`, `src-tauri/tauri.conf.json`):** `paths::resolve` and `resolve_entry` reject absolute paths, `..`, Windows drive/prefix components, and canonical symlink escapes. Static `assetProtocol` scope allows only `$APPDATA/files/share-in/**`; dynamic vault/cache scopes never grant access to `<app data>/shell-state.json` or sibling private app-data files.
* **Native image actions (`src-tauri/src/image_actions.rs`):** `vault_copy_image`, `vault_share_image`, `vault_save_image_copy`, and `vault_reveal_image` accept only vault-relative `rel_path`, validate lexically and canonically against `AppBackend::active_vault_path`, reject `..`, backslash/percent-encoded traversal, symlinks escaping the vault, hidden directories (`.brulion/`, `.git/`), directories, and non-image files, and enforce memory/DoS bounds (`MAX_CLIPBOARD_IMAGE_BYTES` = 64 MiB, `MAX_SAVE_IMAGE_BYTES` = 256 MiB, `MAX_FALLBACK_PNG_BYTES` = 32 MiB, `MAX_DECODED_RGBA_BYTES` = 128 MiB against PNG decompression bombs).
* **Android `BrulionFileProvider` & `MediaShare.kt` (`src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/OpenWith.kt`, `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/MediaShare.kt`, `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/BrulionAndroidPlugin.kt`, `src-tauri/plugins/brulion-android/permissions/default.toml`):** Notebook files are shared with other Android apps exclusively via temporary `content://` read grants from `BrulionFileProvider`. Direct WebView commands must never bypass Rust's vault jail or read app-private data (`filesDir`, `shell-state.json`, `shared_prefs/`, `databases/`, `.brulion/`, `.git/`). *(See Section 4 for the active P0 Android vault-jail remediation tracked in `TODO.md`.)*
* **Device-state isolation (`rust/crates/brulion-notebook/src/lib.rs`, `src-tauri/src/backend.rs`):** Device-local secrets, version history, index caches, app-lock hashes, and MCP/ACP auth state live under `<app data>/vaults/<id>` or `<config dir>/shell-state.json` — never inside the synced notebook directory.

### Boundary 3: End-to-End Encryption, App Lock & Secrets

**Inputs:** Untrusted Nextcloud/WebDAV sync servers, static web hosts serving published sites, local clipboard managers, multi-user local filesystems, unattended/locked devices, and diagnostic logs.

**Security invariants:**

* **Constant-time pure-Rust cryptography (`rust/crates/brulion-crypto/src/lib.rs`, `aead.rs`, `siv.rs`, `hash.rs`, `secrethash.rs`, `secure.rs`, `random.rs`):** Uses audited RustCrypto primitives (`AES-256-GCM`, `AES-256-SIV`, `AES-CMAC`, `SHA-256`/`SHA-512`, `HMAC`, `HKDF`, `PBKDF2`). Secret keys and decrypted buffers are wrapped in `SecureBytes` / `Zeroizing` and wiped on drop; tags, hashes, and tokens are compared with `constant_time_equals`.
* **End-to-end encrypted sync (`rust/crates/brulion-sync/src/encryption.rs`, `encryptionkeys.rs`, `encryptingtransport.rs`, `docs/SYNC-ENCRYPTION.md`):** `EncryptingTransport` interposes on every WebDAV request so no file content or filename can bypass encryption. Path segments use deterministic `AES-256-SIV` (base32); file payloads use chunked `AES-256-GCM` (STREAM construction, 64 KiB chunks, 16-byte authentication tags, `BRLN` v1 header) with per-file keys derived via `HKDF-SHA-256`.
* **Encrypted notes & inline fragments (`rust/crates/brulion-encryption/src/lib.rs`, `meld.rs`, `fragments.rs`, `keyring.rs`):** Meld Encrypt `.mdenc` full-note encryption and `%%🔐...🔐%%` inline fragments. Decrypted plaintext exists only in wiped memory (`Zeroizing<String>`) and is never written to disk, search indexes, caches, logs, or version history. The session `Keyring` expires after idle timeout and caps automatic password trials at 2 per fragment to prevent PBKDF2 DoS from hostile synced notes.
* **Password-protected published sites (`rust/crates/brulion-publish/src/protect.rs`):** Derives the site key with `PBKDF2-HMAC-SHA256` (600 000 rounds), obfuscates paths via `HMAC-SHA256` (`p/<hex>.html`, `f/<hex>`), and seals HTML pages and `BRL1` binary attachments with `AES-256-GCM` for client-side WebCrypto decryption without `eval` or external resources.
* **App Lock (`rust/crates/brulion-applock/src/lib.rs`, `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/AppLock.kt`):** PINs are hashed with `PBKDF2-SHA512` (210 000 rounds, per-device salt, never synced). After 4 free attempts, exponential lockout backoff (30 s up to 15 min) is enforced against **both** wall-clock and monotonic clocks so shifting the system clock backward or forward cannot bypass the lockout.
* **Credential storage (`src-tauri/src/keychain.rs`, `src-tauri/src/paths.rs`, `src-tauri/src/acp_agents.rs`):** Sync passwords, E2EE passphrases, AI API keys, GitHub/CalDAV/Syncthing tokens, and ACP bearer tokens are stored in the host OS credential store (Linux freedesktop Secret Service via `secret-tool` over `stdin`, macOS Keychain via `security -i` over `stdin`, Windows CurrentUser DPAPI, Android Keystore) and replaced in `shell-state.json` with `KEYCHAIN_SENTINEL`. When no OS keyring is available (headless hosts/containers), `shell-state.json` and secret files are written atomically with `0o600` file / `0o700` directory permissions on Unix. Secrets are never passed on `argv`.
* **Ephemeral Secret Drop (`rust/crates/brulion-secretdrop/src/lib.rs`, `src-tauri/src/acp_agents.rs`, `rust/crates/brulion-log/src/lib.rs`):** Secrets requested by agents are written to `0o600` files inside `0o700` run folders, deleted when the turn ends or after `MAX_LIFETIME_MS` (15 minutes), swept at next startup via stale-lock detection, and registered with `brulion-log`'s redaction registry (`ScopedSecret`).
* **Secret clipboard & DOM redaction (`src-tauri/src/secret_clipboard.rs`, `web/src/shell/ipcDomBridge.ts`):** `clipboard_copy_secret` attaches platform concealment metadata (`x-kde-passwordManagerHint=secret` on Linux, `ExcludeClipboardContentFromMonitorProcessing` on Windows, concealed pasteboard type on macOS; `copy_sensitive_clipboard` on Android). Password inputs and `[data-secret]` DOM subtrees never expose text or caret selection offsets over IPC (`ipcDomBridge.ts` reports `"secret": true` only).

### Boundary 4: Live App Remote Control, Deep Links & Webhooks

**Inputs:** Other local OS users, arbitrary local/web `brulion://` deep links, external HTTP webhook callers, and AI agents holding scoped IPC grants.

**Security invariants:**

* **Owner-only local IPC (`rust/crates/brulion-ipc/src/server.rs`, `rust/crates/brulion-ipc/src/transport.rs`, `rust/crates/brulion-ipc/src/windows_transport.rs`, `rust/crates/brulion-ipc/src/protocol.rs`, `src-tauri/src/ipc_server.rs`):** Remote control is **off by default**. On Unix, single-instance and `-control` sockets are created exclusively inside a private owner-only runtime directory (`$XDG_RUNTIME_DIR`, never world-writable `/tmp`) with `0o600` permissions; both client (`connect_trusted`) and server verify peer UID via `SO_PEERCRED` (`rustix`) and reject foreign users. On Windows, `WindowsPipeControl` serves `\\.\pipe\brulion-<hash>-control` in pure safe Rust (`#![forbid(unsafe_code)]`) using Tokio `ServerOptions` with `first_pipe_instance(true)` (refusing pipe squatting if another process pre-created the name), `reject_remote_clients(true)` (blocking SMB/network clients), `PipeMode::Byte`, per-connection/in-flight/pending-output caps, and Windows' default process-token DACL. Request lines are length-capped (`MAX_LINE_BYTES`).
* **Scoped capability grants (`GrantScope` in `rust/crates/brulion-ipc/src/server.rs`):** 256-bit random tokens passed only through child environment variables (`BRULION_APP_TOKEN`, `BRULION_APP_CHAT_TOKEN`, `BRULION_APP_HOOK_TOKEN`, `BRULION_APP_SHARE_TOKEN` — stripped before agent execution) and compared in constant time before any method runs:
  * `GrantScope::Full`: live control, UI, and chat (never `chatHook`), granted only to explicitly user-approved desktop agents and never inherited by sub-conversations.
  * `GrantScope::Chat`: `hello` and chat methods only; `chatAnswer` is unconditionally refused to agent grants so an agent cannot approve its own permission prompts.
  * `GrantScope::Hook`: `hello` and `chatHook` only; `chatHook` is rejected on all other connections.
  * `GrantScope::Share`: `hello` and phone-sharing chat methods only; on Windows, `LoopbackShareControl` (`src-tauri/src/ipc_server.rs`) binds `127.0.0.1` only while a share grant is active, and `brulion-cli` refuses non-loopback `tcp://` addresses in `BRULION_APP_SOCKET`.
* **`brulion://` URI policy (`rust/crates/brulion-automation/src/policy.rs`, `rust/crates/brulion-automation/src/uri.rs`, `src-tauri/src/automation.rs`):** Read-only actions (`open`, `daily`, `search`, `view`, `pair`, `chat`) never create or modify files. Writes (`new`, `append`, `prepend`, `task`, `capture` with text) and extension `run` require either the per-device per-notebook automation key (`key=…`, never synced) or explicit user confirmation under policy `Ask` (default); policy `Key` refuses unkeyed writes; policy `Off` disables all URI actions. `x-callback` responses fire only for valid keyed requests to prevent page-existence oracles.
* **Webhooks (`rust/crates/brulion-webhook/src/lib.rs`, `rust/crates/brulion-cli-serve/src/hooks.rs`, `src-tauri/src/automation.rs`):** Bind loopback (`127.0.0.1`) by default; accept `POST` only (`GET` never triggers runs); validate 256-bit base64url tokens in constant time across all hooks (`find_token`) and redact tokens in logs (`masked`); enforce strict UTF-8, `MAX_BODY_BYTES` (1 MiB), `MAX_TEXT_BYTES` (16 KiB) wrapped in an untrusted-data fence, and per-hook cooldown (`MIN_INTERVAL_MS` = 60 s).

### Boundary 5: MCP Servers, ACP Host/Agents & Code Preview Isolation

**Inputs:** Local and remote AI clients (`claude.ai`, ChatGPT, Claude Code, paired phones), untrusted HTTP/OAuth requests, remote ACP device requests, and untrusted local dev-server web apps previewed inside Code Mode.

**Security invariants:**

* **Local MCP policy gates (`rust/crates/brulion-cli/src/mcp.rs`, `rust/crates/brulion-cli/src/registry/defs.rs`):** Exposes tools strictly according to `--read-only`, `--allow-destructive`, `--app-control`, `--app-chat`, and `--no-notes`. All 39 administrative, host-filesystem, alias, and meta commands (`import`, `publish.{add,set,include,exclude,secret,remove}`, `clip.{host,install,uninstall,status,manifest}`, `mcp.*`, `acp.*`, `wasm.pack`, `app.hooks.serve`, aliases, meta) carry `mcp: false` and are never offered as tools. JSON-RPC lines are capped at 16 MiB.
* **Remote MCP OAuth 2.1 & HTTP hardening (`rust/crates/brulion-cli-serve/src/mcpremote.rs`, `authserver.rs`, `oauth.rs`, `http.rs`):** Mandatory PKCE `S256`; owner password stored as salted `PBKDF2-SHA256` (600 000 rounds); 256-bit bearer and rotating refresh tokens stored only as SHA-256 hashes and compared in constant time (replay beyond the 30 s grace window revokes the whole connection); `Host`/`Origin` DNS-rebinding enforcement; SSRF-guarded client metadata fetches (only after owner sign-in, no redirects, public IPs only, 64 KiB max); hardened HTTP/1.1 parser rejecting duplicate `Content-Length` / `Transfer-Encoding` smuggling and capping connections, headers, body sizes, and idle timeouts; `brulion_app_*` tools are never exposed over the network. *(See Section 4 for the active P0 TLS & in-app supervisor items tracked in `TODO.md`.)*
* **ACP Host pairing, scopes & project confinement (`rust/crates/brulion-cli-serve/src/acp/host.rs`, `trust.rs`, `devices.rs`, `terminals.rs`, `rust/crates/brulion-acp/src/codehost.rs`, `apptunnel.rs`, `appchats.rs`):** Device pairing requires either a 10-minute single-use code (5 wrong tries lock it out; 20 tries/min rate limit) or verified Tailscale LocalAPI `whois` identity (never trusting spoofable HTTP headers from non-Serve peers or local self-connections). Paired devices receive 256-bit tokens (stored as SHA-256 hashes in `acp-remote.json`) and granular scopes (`see`, `steer`, `start`). Agent binaries and Code Mode project paths come exclusively from host-side configuration (`--agent`/`--agents`, `--projects`) — never remote device input; worktrees are canonically verified against the project's worktrees root or `git worktree list`, and `fs/*` blocks `.git`, `.brulion/`, `.trash/`, and symlink escapes.
* **Notes MCP isolation (`notesAccess` in `src-tauri/src/acp_agents.rs`, `src-tauri/src/remote_threads.rs`):** Code-mode and scratch agent sessions default to `notes_access: false`. When `notes_access` is false, `build_local_mcp_servers` attaches no vault MCP server, isolating personal notes from coding agents unless the user explicitly enables access.
* **Code Mode preview WebView isolation (`code_open_preview_window` in `src-tauri/src/platform_desktop.rs`, `preview_isolated_handler` in `src-tauri/src/lib.rs`):** Accepts only external `http://` or `https://` URLs with a non-empty non-internal host (rejecting `javascript:`, `file:`, `data:`, `tauri:`, `asset:`, control characters, and `*.localhost` pseudo-hosts). Dedicated `code-preview-*` windows are:
  1. omitted from every manifest in `src-tauri/capabilities/` (`default.json`, `desktop.json`, `mobile.json`);
  2. unconditionally blocked from all app IPC commands by `preview_isolated_handler` in `src-tauri/src/lib.rs`;
  3. restricted to valid external `http(s)` navigations via `on_navigation`;
  4. created with popups and drag-and-drop disabled.

### Boundary 6: Extension & Plugin Sandboxes (Luau & WebAssembly)

**Inputs:** Notebook `#extension` Luau pages (`docs/EXTENSIONS.md`) and special-folder WebAssembly plugin notes under `Plugins/`, `Wtyczki/`, or `Erweiterungen/` (`docs/WASM-PLUGINS.md`) that may arrive through sync, import, or sharing.

**Security invariants:**

* **Device-local version approval (`rust/crates/brulion-extensions/src/pageextension.rs`, `rust/crates/brulion-wasm-plugins/src/page.rs`, `src-tauri/src/extensions_vm.rs`):** Neither Luau extensions nor WASM plugin notes execute automatically when synced or opened. Each device tracks an approval SHA-256 hash covering the code (or decoded `.wasm` bytes) and sorted permissions — never synced — so any edit to executable code or permissions invalidates approval until the user reviews the diff and explicitly approves it. Built-in WASM binaries are verified for reproducibility and freshness against `rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256` in CI (`.github/workflows/plugins.yml`).
* **Explicit capability declarations:** Host APIs check declared and approved permissions (`write`, `ai`, `app`) before permitting mutations, AI calls, or UI contributions.
* **Luau VM sandbox (`rust/crates/brulion-extensions/src/engine/mod.rs`, `rust/crates/brulion-extensions/src/sandbox.rs`):** Unsafe OS, filesystem, and FFI globals are unavailable; `Limits::default()` enforces a 2 000 ms timeout per load/call/resume and a 64 MiB VM heap cap.
* **WebAssembly sandbox (`rust/crates/brulion-wasm-plugins/src/engine.rs`, `abi.rs`, `page.rs`, `host_dispatch.rs`):** Runs on pure-Rust `wasmi` (`#![forbid(unsafe_code)]`, no JIT/W^X pages). Enforces `MAX_WASM_BYTES` (16 MiB decompressed binary size with bounded gzip/deflate decompression against zip bombs), `MAX_IPC_BYTES` (16 MiB host↔guest IPC message cap), `WasmLimits::default()` (`DEFAULT_CALL_FUEL` = 500 000 000 instructions; `DEFAULT_MACRO_FUEL` = 50 000 000 for inline macros), 64 MiB linear memory, and 10 000 table elements. Guests have zero direct filesystem, network, or OS access and communicate solely through capability-checked ABI v1 host calls.

---

## 3. Assumptions & Out of Scope

* **Compromised local OS, root, or same-UID malware:** Brulion defends against other OS accounts on multi-user systems (`0o600`/`0o700`, `SO_PEERCRED`), not against root or malicious code already executing as the same OS user (which can read plain Markdown notes, attach debuggers, dump memory, or drive an enabled remote-control socket).
* **Physical access to an unlocked device:** Brulion follows the plain-files principle so notes remain portable Markdown on disk; unattended devices must rely on OS disk encryption, screen lock, Brulion App Lock (`brulion-applock`), and per-note/inline Meld Encrypt (`brulion-encryption`).
* **Hardware and microarchitectural side channels:** Spectre/Meltdown, Rowhammer, cold-boot RAM extraction, electromagnetic/power analysis, and compromised OS keychains or system WebViews are out of scope.
* **External AI providers and user-authorized coding agents:** When a user opts into a cloud AI API or runs a local ACP coding agent (`claude`, `codex`, `gemini`, `opencode`, `agy acp`), prompt and tool-result data sent to that provider is governed by the user's agreement with that provider (`docs/PRIVACY.md`). Local ACP coding agents execute shell commands as the host OS user by design; `acp serve` must only be exposed over a private tailnet/VPN to the user's own devices, never the public internet.
* **Sync-server metadata and rollback attacks:** As documented in `docs/SYNC-ENCRYPTION.md`, E2EE sync hides filenames and file contents from untrusted WebDAV/Nextcloud servers, but cannot hide file counts, directory depth, approximate sizes (within 16 bytes per 64 KiB), sync timing, or a malicious server rolling back or deleting remote objects (mitigated operationally by mass-deletion guards and local backups).

---

## 4. Known Open Security & Hardening Items

The following verified security and hardening items are tracked openly in `TODO.md` (no secrets or exploit payloads):

* **P0 — Android `brulion-android` vault-jail bypass in image clipboard/share permissions:** Remove direct WebView permission grants (`allow-copy-image-clipboard`, `allow-share-file`) from `src-tauri/plugins/brulion-android/permissions/default.toml` so only Rust (`src-tauri/src/image_actions.rs`) invokes them after vault-jail validation, and add defense-in-depth path/MIME validation in `MediaShare.kt` (`TODO.md`).
* **P0 — Broken TLS in `brulion-cli mcp serve` and `acp serve`:** Wire real `rustls` TLS server wrapping when `--tls-cert`/`--tls-key` are supplied so `mcp serve` never serves plaintext TCP while reporting TLS and `acp serve` supports direct TLS (`TODO.md`).
* **P0 — Built-in Tauri Remote MCP Server & stubbed `brulion-ipc` handlers:** Replace the 3-tool legacy listener in `src-tauri/src/services.rs` with the full OAuth 2.1 `brulion-cli-serve` engine and replace stubbed/no-op IPC handlers in `src-tauri/src/ipc_server.rs` with real behavior or explicit protocol errors (`TODO.md`).
* **P2 — Static recursion audit, parser limit-ladder tests, and Unicode BiDi/invisible warnings:** Add static recursion auditing and parser limit-ladder tests (especially important where `rust/Cargo.toml` builds with `panic = "abort"`), plus Trojan-Source BiDi/zero-width character warnings in ACP tool-approval and diff views (`TODO.md`).
* **P2 — Windows named-pipe explicit custom per-SID DACL & peer-SID verification:** `WindowsPipeControl` currently runs under `#![forbid(unsafe_code)]` with `first_pipe_instance(true)`, `reject_remote_clients(true)`, and Windows' default process-token DACL (which grants access to the creating user, `SYSTEM`, and `Administrators`, and on multi-user Windows hosts does not yet attach an explicit single-user `SECURITY_ATTRIBUTES` DACL or verify the client's peer SID via `ImpersonateNamedPipeClient` / `GetNamedPipeClientProcessId`). Hardening this requires an audited safe wrapper crate or narrow Win32 FFI boundary.
