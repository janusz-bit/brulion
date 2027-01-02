# Brulion — Native Platform UIs & Hybrid Blood/Rust Architecture

This document records the architecture, coupling audit, language-neutral contracts (`contracts/`),
and phased rollout (`N0`–`N4`) for Brulion's **four native platform UIs** — **SwiftUI** (macOS /
iOS), **Jetpack Compose** (Android), **GTK4 / Libadwaita** (Linux), and **WinUI 3** (Windows) —
backed by the unified [Blood](https://github.com/anomalyco/blood) (`v0.0.30`) engine
(`blood/`, `libbrulion_blood`) and audited Rust cryptography/TLS/`HostEffect` executors
(`rust/crates/brulion-platform-ffi`, `blood/ffi-bridge/`), shipping side by side with Tauri v2
(`src-tauri/` + `web/`) since `v0.58.0` while keeping the browser **WebAssembly** edition
(`src-wasm/` + `web/`) intact.

Sections below preserve the original Phase N0 coupling baseline (`229` RPCs / `272` Tauri
commands) and Blood `v0.0.23` evaluation notes alongside the implemented Phases N1–N4 status at the
end of the document. **Current status (`v0.60.0+`):** the canonical contract now holds **243**
JSON-RPC methods (`231 NativeBlood + 12 RustCryptoFfi + 0 deferred`) and **285** non-`rpc` host
commands (`brulion_host`, verified 1:1 with `src-tauri/src/lib.rs`). Per `docs/DECISIONS.md`,
`src-tauri/` cutover to the native shells is **paused** (`2026-12-31`) while all four native
shells remain CI-verified, Luau (`mlua`) was **removed in Stage 2** (`#1357`), and new code follows
the **Blood-first rule** (`2027-01-02`, `.claude/rules/blood.md`).

## Principles

1. **Incremental preparation, zero GUI disruption.** The shipped Tauri v2 + React/Vite/WASM app
   stays green, tested, and unchanged in behaviour while backend host logic and platform-neutral
   contracts are extracted underneath it (the same incremental principle as `docs/RUST.md` R1).
2. **One pure-Rust core and host engine (plus pure-Blood `brulion_shell` / `brulion_host`).** Domain
   crates (`rust/crates/brulion-*`, `#![forbid(unsafe_code)]`), `brulion-app-shell` (243 typed
   JSON-RPC methods; 229 in the Phase N0 baseline below), and the Tauri-independent
   `brulion-app-host` crate remain the single source of truth for notebook data, encryption, sync,
   indexing, search, reminders, WASM plugins, AI/ACP orchestration, and design tokens. New domain
   code follows the Blood-first rule (`.claude/rules/blood.md`).
3. **One language-neutral contract directory (`contracts/`).** Native frontends never parse
   TypeScript or CSS. They consume versioned, CI-verified generated artifacts:
   * `contracts/rpc-contract.v1.json` — Draft 2020-12 JSON Schema IR for all 229 RPC methods and
     `ShellEvent` (generated alongside `web/src/rpc/protocol.generated.ts` from Rust types).
   * `contracts/brulion_ffi.h` — deterministic C11 ABI header matching `brulion-platform-ffi`.
   * `contracts/design-tokens.v1.json` — Nocny 2 / Papier 2 surfaces, WCAG-verified accents,
     semantic roles, syntax colours, typography, radii, spacing, layout metrics, responsive bands,
     touch targets, z-index layers, and motion curves derived from `brulion-app-ui::palette` and
     `DESIGN.md`.
   * `contracts/i18n/{en,pl,de}.json` — canonical, sorted trilingual UI catalogs (6,249 keys each)
     exported from `web/src/i18n/{en,pl,de}.ts`.
4. **No duplicate business logic per platform.** State coordination currently living in TypeScript
   (`web/src/store/appStore.ts`) moves down into Rust before four separate native UIs would have
   to reimplement it.
5. **Security and cryptography stay in audited Rust.** End-to-end encryption (`brulion-crypto`,
   `brulion-encryption`), vault path jailing (`brulion-app-host::paths`), OS keychain offloading
   (`brulion-app-host::keychain`), and TLS (`rustls`) remain in pure Rust regardless of UI toolkit
   or host language.

## Phase N0 Foundations (Implemented)

```
┌──── Native UIs (future) & Existing Shells ──────────────────────────────────────────────────┐
│  SwiftUI (macOS/iOS) · Jetpack Compose (Android) · GTK4 (Linux) · WinUI 3 (Windows)        │
│  Tauri v2 + web/ (current desktop/Android) · brulion-wasm + web/ (browser)                 │
├──── Language-Neutral Contracts (contracts/) ────────────────────────────────────────────────┤
│  rpc-contract.v1.json · brulion_ffi.h · design-tokens.v1.json · i18n/{en,pl,de}.json       │
├──── C11 ABI Boundary (rust/crates/brulion-platform-ffi) ────────────────────────────────────┤
│  rlib / cdylib / staticlib · fixed-width u32 status & platform · UTF-8 (ptr, len) buffers   │
│  panic-guarded extern "C" · session RPC dispatch · event polling & push callback            │
├──── Tauri-Independent Host Layer (rust/crates/brulion-app-host, #![forbid(unsafe_code)]) ───┤
│  HostRuntime · HostEventSink (Buffered / Callback / Noop) · HostDirectories                 │
│  SystemHostClock · OS Keychain · Vault Path Jail & shell-state.json · Design Token Export   │
├──── Unified Shell & Core (rust/crates/brulion-app-shell + 91 brulion-* crates) ─────────────┤
│  229 typed JSON-RPC methods & ShellEvent · pure Rust · #![forbid(unsafe_code)]              │
└─────────────────────────────────────────────────────────────────────────────────────────────┘
```

### 1. `rust/crates/brulion-app-host` (`#![forbid(unsafe_code)]`)

Extracted out of `src-tauri/src/` so both `src-tauri/` (via thin re-exports and `TauriEventSink`)
and future native shells share one implementation:

* `clock::SystemHostClock` — OS wall and monotonic clock implementing `brulion_host::Clock`
  (reused by `src-tauri/src/backend.rs`).
* `directories::HostDirectories` — `config_dir`, `data_dir`, `default_vault_dir`, resolving
  `shell-state.json` and `DeviceStateConfig` without `tauri::PathResolver`.
* `events::{HostEvent, HostEventSink, BufferedEventSink, CallbackEventSink, NoopEventSink}` —
  transport-neutral event delivery; `src-tauri/src/commands.rs` provides `TauriEventSink<R>` over
  `tauri::AppHandle`.
* `keychain` — OS credential storage (Linux Secret Service, macOS Keychain, Windows DPAPI,
  Android fallback, `0600` file fallback), re-exported by `src-tauri/src/keychain.rs`.
* `paths` — lexical/canonical vault path jail and atomic `shell-state.json` persistence,
  re-exported by `src-tauri/src/paths.rs`.
* `runtime::HostRuntime` — self-contained RPC session over `AppShell` (`StdFs` or `MemFs`) with
  `HostEventSink` routing and automatic `shell-state.json` persistence.
* `tokens` — deterministic Nocny 2 / Papier 2 token export computed from `brulion-app-ui::palette`.

### 2. `rust/crates/brulion-platform-ffi` (C11 ABI)

A dedicated `brulion-platform-*` crate (`docs/RUST.md` R11) producing `rlib`, `cdylib`, and
`staticlib` artifacts with a deterministic header committed at `contracts/brulion_ffi.h`:

* Fixed-width `typedef uint32_t BrulionStatus` and `typedef uint32_t BrulionPlatform` (avoids C
  implementation-defined enum widths across ABIs and foreign languages).
* Explicit UTF-8 `(const uint8_t *ptr, size_t len)` inputs and heap-owned
  `BrulionBytes { uint8_t *ptr; size_t len; size_t cap; }` outputs freed via
  `brulion_bytes_free(...)`.
* Opaque thread-safe `BrulionSession *` handle (`brulion_session_new`,
  `brulion_session_new_memory`, `brulion_session_free`).
* Full 229-method JSON-RPC dispatch (`brulion_session_rpc_call`) returning structured
  `{"code":"...","message":"..."}` JSON on `BRULION_STATUS_RPC_ERROR`.
* Dual event delivery: polling (`brulion_session_poll_events`) or push callback
  (`brulion_session_set_event_callback`).
* Design-token retrieval (`brulion_design_tokens_json`) and ABI/crate version queries
  (`brulion_ffi_abi_version`, `brulion_ffi_version`).
* Every `extern "C"` entrypoint validates pointers/UTF-8 and wraps execution in `catch_unwind` so
  panics never unwind across FFI (R10).

### 3. Machine-Readable Contracts (`contracts/`)

Regenerate all Rust-derived contracts from the repository root with:

```sh
(cd rust && cargo run -q -p brulion-rpc-tsgen -- --all)
node scripts/export-i18n-contracts.mjs
```

CI verifies freshness in `.github/workflows/rust.yml` (`--all --check` + `git diff --exit-code`)
and `.github/workflows/script-tests.yml` (`tests/scripts/tst_native_contracts.py`).

## Current Coupling Audit (Baseline `v0.55.0`)

Before building native frontends, the remaining coupling falls into three areas:

### A. `src-tauri/src/` — 272 Registered Tauri Commands (~120k LOC)

`src-tauri/src/lib.rs` registers **272** `#[tauri::command]` handlers across 32 modules. Only 1
(`commands::rpc`) routes through `brulion-app-shell`'s typed 229-method contract; the other **271**
live directly in `src-tauri/` and couple to `tauri::AppHandle` primarily for four things: state
lookup (`app.state::<T>()`), event emission (`app.emit(...)`), directory lookup (`app.path()`),
and blocking-pool execution (`tauri::async_runtime::spawn_blocking`).

| Category | Modules (`command count`) | Target destination |
|---|---|---|
| **Extracted in Phase N0** | `keychain`, `paths`, `SystemHostClock`, `SHELL_EVENT` (`rpc.rs`), `TauriEventSink` (`commands.rs`) | Done — now in `rust/crates/brulion-app-host` |
| **Pure host services to move into `brulion-app-host` (Phase N1)** | `acp_agents` (25), `remote_threads` (23), `automation` (21), `integrations` (20), `code_tools` (15), `code_mode` (13), `media_semantic` (13), `io_publish` (12), `cloud_import` (11), `sync` (10), `ai` (9), `extensions_vm` (9), `services` (9), `speech` (8), `code_pty` (7), `local_ai` (7), `scan_pdf` (6), `clipper` (5), `diagnostics` (5), `ipc_server` (5), `reminders` (5), `gym_photo_cache` (3), `watch` (2), `reactions` (1), `backend.rs`, `extensions_ai.rs`, `index_cache.rs`, `acp_delivery.rs`, `acp_remote_stream.rs`, `asked_once.rs`, `send_failure.rs`, `startup.rs` | Move behind `HostEventSink` + `HostDirectories` + unified typed RPC/command dispatch in `brulion-app-host`, exposing them in `contracts/rpc-contract.v1.json` and `brulion-platform-ffi` |
| **OS platform adapters (per native shell)** | `platform_desktop` (9), `tray` (8), `image_actions` (4), `shell` (2), `secret_clipboard` (1), `commands::backup_reveal_file` (1), `legacy_qt.rs`, `media_linux.rs`, `process_memory.rs`, `typed_text_macos.rs`, `src-tauri/plugins/brulion-android/` (Kotlin) | Implemented natively by each platform shell (AppKit/SwiftUI, Android Kotlin/Compose, GTK4/XDG portals, WinUI 3/WinRT) behind small host traits |
| **Tauri / WebView-only (retire after cutover)** | `notebook_windows` (1), `webview_recovery` (1), `webview_capture.rs`, `webview_memory.rs`, `webview_privacy.rs`, `vendor/wry` | Kept while Tauri ships; dropped once native UIs replace the WebView |

### B. Web Frontend Coordination (`web/src/store/` & `web/src/rpc/`)

* `web/src/rpc/nativeBridge.ts` (12,475 LOC) hand-writes TypeScript DTOs and `invoke(...)` wrappers
  for the 271 Tauri commands outside `brulion-app-shell`. Unifying those commands into the typed
  Rust schema eliminates manual per-platform DTO rewrites across Swift, Kotlin, C/GTK4, and C#.
* `web/src/store/appStore.ts` (12,521 LOC) mixes React view state with non-UI orchestration that
  should move into Rust before native UIs duplicate it:
  * Stale-response / race-order guards (`latestWins`, notebook-switch cancellation).
  * Unsaved-work protection, quit/window-leave negotiation, and session draft registries.
  * Encrypted-note unlock/relock state transitions and clipboard/draft scrubbing.
  * ACP & AI streaming session orchestration and remote-thread caching/reconciliation.
  * Reminder scheduling reconciliation (merging vault reminders with CalDAV `VALARM`s).

### C. Shared UI Assets (`DESIGN.md` & `web/src/i18n/`)

* **Design tokens:** `DESIGN.md`, `web/src/styles/tokens.css`, `brulion-app-ui::palette`, and now
  `contracts/design-tokens.v1.json` are cross-checked in CI (`tst_design_tokens.py` and
  `tst_native_contracts.py`).
* **Translations:** `web/src/i18n/{en,pl,de}.ts` (6,249 keys) now export cleanly to
  `contracts/i18n/{en,pl,de}.json`. Rust-side messages (`brulion-tr/src/catalog.rs`) and Android
  native widget/alarm strings (`strings.xml`) remain synchronized by existing CI checks.

## Native Platform Binding Strategy

| Target | UI Toolkit | FFI Mechanism | Library Artifact |
|---|---|---|---|
| **macOS & iOS** | SwiftUI (+ AppKit/UIKit bridges for rich editor / PDF / tray) | Direct Clang C11 import of `contracts/brulion_ffi.h` (`module.modulemap`) | `libbrulion_platform_ffi.a` (`staticlib` / XCFramework) |
| **Android** | Jetpack Compose + existing `brulion-android` Kotlin services/widgets | Thin JNI bridge (or JNA) calling `libbrulion_platform_ffi.so` per ABI | `libbrulion_platform_ffi.so` (`cdylib` via `cargo-ndk`) |
| **Linux** | GTK4 + Libadwaita | Direct C11 header import (`contracts/brulion_ffi.h`) or `gtk4-rs` linking `brulion-app-host` directly in Rust | `brulion-app-host` (`rlib`) or `libbrulion_platform_ffi.{a,so}` |
| **Windows** | WinUI 3 (Windows App SDK, C# or C++/WinRT) | P/Invoke (`LibraryImport`) or C++/WinRT against `contracts/brulion_ffi.h` | `brulion_platform_ffi.dll` (`cdylib`) |
| **Browser** | Existing React 19 + Vite PWA (`web/`) | Existing `src-wasm/` (`wasm-bindgen` over `brulion-app-shell`) | `brulion_wasm_bg.wasm` |

## Evaluating Optional Interoperability with Blood (`anomalyco/blood`)

The owner noted a possible future interest in [Blood](https://github.com/anomalyco/blood)
(evaluated against `anomalyco/blood` `v0.0.23`: `skills/blood/SKILL.md`, `docs/targets.md`,
`docs/guide/ui.md`, `docs/guide/ffi.md`, and `pkg/ui/AGENTS.md`).

### Why Phase N0 Already Fits Blood Cleanly

`brulion-platform-ffi` and `contracts/` were deliberately shaped so Blood can bind directly to
Brulion's Rust engine without an extra shim:

* **Explicit `(ptr, size_t)` UTF-8 slices & fixed-width `u32` codes:** Blood's `extern service`
  maps `[u8]` directly to `(ptr, size_t)`, `@repr(C)` structs match `BrulionBytes`, and opaque
  handles wrap cleanly in `@repr(transparent) struct Session { priv raw: u64 }` with `Option<Session>`
  for NULL safety.
* **JSON-RPC + schema IR:** Blood ships `std.json` (`@derive(std.Json)`) and `pkg/jsonrpc`, so a
  future codegen backend over `contracts/rpc-contract.v1.json` can emit typed Blood request/result
  structs directly alongside Swift/Kotlin/C# codegen.
* **Native platform hooks in Blood:** Blood includes `pkg/objc` (macOS/iOS) and `pkg/jni`
  (Android) in addition to its own GPU UI (`pkg/ui` + `pkg/ui/web`).

Example Blood `v0.0.23` binding sketch against `contracts/brulion_ffi.h`:

```blood
@repr(C) @derive(Copy)
pub struct BrulionBytes {
    pub ptr: Option<std.ffi.MutPtr<u8>>
    pub len: std.ffi.CSize
    pub cap: std.ffi.CSize
}

@repr(transparent)
pub struct BrulionSession { priv raw: u64 }

extern service BrulionFfi {
    fn abi_version() -> u32 = "brulion_ffi_abi_version"
    fn bytes_free(move b: BrulionBytes) = "brulion_bytes_free"
    fn session_new_memory(platform: u32, mut out: Option<BrulionSession>) -> u32 = "brulion_session_new_memory"
    fn session_free(session: Option<BrulionSession>) = "brulion_session_free"
    fn session_rpc_call(
        session: BrulionSession,
        method: [u8],
        params_json: [u8],
        mut out_response: BrulionBytes,
    ) -> u32 = "brulion_session_rpc_call"
}
```

### Documented `v0.0.23` Constraints & Adoption Gates

Before adopting Blood for any shipping Brulion component, these upstream facts from `v0.0.23` must
be respected:

| Area | Status in Blood `v0.0.23` | Implication for Brulion |
|---|---|---|
| **Language stability** | Pre-alpha; zero backwards compatibility before `1.0`. | Keep Blood out of required CI/release toolchains until stability gates are met; interact only across stable `contracts/` + C ABI. |
| **Cryptography & TLS** | `skills/blood/SKILL.md` explicitly warns that `std.crypto`, `std.hash` (BLAKE3), and `pkg/tls` / `pkg/http/tls` are **unaudited — not for production**. | Brulion's E2EE (`BRLN`, Meld Encrypt, `brulion-crypto`) and sync/AI TLS **must stay in Rust** (`RustCrypto` + `rustls`). |
| **Target outputs** | `macos-arm64`, `linux-x64/arm64`, `ios-arm64` support `staticlib`; **`android-arm64` and `windows-x64` do not support `staticlib`** (only `cdylib`/`exe`/`ir`); Windows is experimental in `0.x`; no 32-bit `armv7` Android. | Any Blood Android/Windows component must link via `cdylib` (`brulion-platform-ffi` already emits both `cdylib` and `staticlib`). |
| **GPU UI (`pkg/ui`)** | Desktop (macOS/Linux/Windows experimental) + iOS + `pkg/ui/web`; **no Android target in `pkg/ui`**; on Linux, AT-SPI accessibility is compiled off (`UI_LINUX_A11Y_ENABLED 0`), Wayland has no `text-input-unstable-v3` IME, and horizontal scroll is dropped. | For shipping native platform UIs with full accessibility and IME (including Polish diacritics), native toolkits (SwiftUI, Jetpack Compose, GTK4, WinUI 3) remain the primary target; Blood `pkg/ui` or `pkg/objc`/`pkg/jni` can be evaluated experimentally against `brulion-platform-ffi`. |

## Phased Roadmap

* **Phase N0 (Implemented — Rust foundations):** `brulion-app-host` foundation (`keychain`, `paths`,
  `SystemHostClock`, `HostEventSink`, `HostDirectories`, `HostRuntime`, `tokens`),
  `brulion-platform-ffi` C11 ABI + `contracts/brulion_ffi.h`, `contracts/rpc-contract.v1.json`,
  `contracts/design-tokens.v1.json`, `contracts/i18n/{en,pl,de}.json`, CI freshness verification,
  and architectural baseline. Zero GUI changes.
* **Phase N1 (Implemented in Blood — Unified Host Layer, `blood/packages/brulion_host/`):**
  In the Phase N1 baseline, all **272** non-`commands::rpc` host commands registered in
  `src-tauri/src/lib.rs` (501 total backend methods together with the 229 canonical JSON-RPC
  methods) were catalogued, typed, and dispatched in pure Blood (`caps: []`, zero `std.crypto`)
  over `HostServices` and typed `HostEffect` descriptors, verified 1:1 against
  `src-tauri/src/lib.rs` by `tests/scripts/tst_blood_host_parity.py`. *(Current post-`v0.60.0`
  total: **285** non-`rpc` host commands — `144` `.NativeBlood`, `51` `.HostTlsRequired`, `63`
  `.HostRuntimeRequired`, `25` `.PlatformAdapter`, `2` `.RetireWebview` — alongside **243** canonical
  RPCs.)* Operations requiring audited cryptography/TLS or external native runtimes (`wasmi`, PTY,
  Whisper STT, OS shell adapters, remote LLM calls; `mlua` Luau was removed in Stage 2 `#1357`)
  fail closed with explicit typed codes (`delegate_rust_ffi`, `host_tls_required`,
  `host_sandbox_vm_required`, `host_pty_required`, `host_stt_runtime_required`,
  `host_llm_provider_required`, `host_os_adapter_required`, `webview_retired`) — zero green stubs.
* **Phase N2 (Implemented in Blood — State & Orchestration Extraction, `blood/packages/brulion_ui_state/`):**
  Non-UI orchestration extracted into pure Blood (`caps: []`): 6-lane `RaceGuard`,
  `DirtyDraftRegistry`, `LockState` + clipboard scrubbing, `OverlayStack`, plus
  `WindowQuitCoordinator` (per-window holds & isolated draft discard), `AgentStreamController`
  (FIFO prompt queue & turn lifecycle), and `ReminderReconciler` (vault + CalDAV `VALARM` merge
  with locked-app title/body redaction), exposed additively over `libbrulion_blood` via
  `brulion_blood_session_host_call`, `brulion_blood_session_ui_action`,
  `brulion_blood_session_ui_state`, and `brulion_blood_i18n_translate` (`blood/packages/brulion_cabi/`)
  and generated into all 4 target languages (`blood/packages/brulion_codegen/` →
  `blood/native-clients/{gtk4,swift,kotlin,csharp}/`).
* **Phase N3 / N3b (21-view shells, live audited Rust `HostEffect` executors & dual-backend E2E merged):**
  * **Hybrid adapter core (`#1106`, `blood/ffi-bridge/`):** `host_effects.blood` (Theorem 40,
    9 non-Blood boundaries, vault jail, App Lock refusals) and dual-backend C11 adapter
    `brulion_hybrid_host` routing all 12 `encryption.*`/`lock.*` RPCs to audited Rust
    `libbrulion_platform_ffi.so` and everything else to `libbrulion_blood.so`.
  * **Audited Rust `HostEffect` executors (`#1112`, `rust/crates/brulion-platform-ffi/` +
    `contracts/brulion_ffi.h`):** Additive C11 symbol #11 `brulion_session_host_effect` (ABI v1
    unchanged, `#![forbid(unsafe_code)]`) executing `wasmi` (4 built-in plugins; Luau removed in
    Stage 2 `#1357`),
    `brulion-pdfoutline`/`brulion-docscan`/`image` (JPEG + PNG IHDR; honest
    `host_pdf_renderer_unavailable` for `pdf_render_page`), `ureq`+`rustls` `ring` HTTPS
    (`max_redirects(0)`, strict SSRF/DNS/plaintext rejection, webhook token masking), read-only
    `git` (`brulion-gitcli`, explicit argv), OS keychain (`brulion-app-host::keychain`), and
    vault jail (symlink escape rejection), with App Lock enforcement and honest errors for
    PTY/STT/LLM/`delegate_rust_ffi`. Temporary upstream ignore added in `rust/deny.toml` for
    `RUSTSEC-2026-0724` (`zbus 5` under `tauri-plugin-{notification,opener,single-instance}`;
    `zbus 6` copy upgraded to `6.9.0` and `field-offset` to `0.3.8`) — remove once those plugins
    upgrade or `src-tauri/` retires in Phase N4.
  * **Linux GTK4 / Libadwaita (`#1105`, `#1111`, `blood/native-shells/linux-gtk4/`):** Real GTK4 4.14
    + Libadwaita 1.5 binary (`brulion-gtk4`) covering all 21/6/20 views, Nocny 2 / Papier 2 CSS,
    EN/PL/DE CLDR i18n, Vim mode, quit-guard, AT-SPI labels, optional POSIX `dlopen`/`dlsym`
    audited Rust FFI routing (`BRULION_RUST_FFI_LIB`), and `test_gtk4_desktop_parity_e2e`
    (`G_DEBUG=fatal-criticals`, disk reopen, Polish UTF-8, live Rust E2EE, `1280×800` & `412×915`).
  * **Android Kotlin / Jetpack Compose (`#1107`, `#1113`, `mobile/` +
    `blood/native-shells/android-compose/`):** All 4 Phase N1+N2 Blood ABI symbols wired alongside
    live audited Rust `lock.*`/`encryption.*` JNI, 21/6/20 views, exclusive full-screen
    `AppLockCover`, dynamic `FLAG_SECURE`, encrypted-note line zeroing, lock redaction, EN/PL/DE
    parity, zero forbidden manifest permissions, permission-free Android service contracts
    (`BrulionAlarmScheduler`, `BrulionWidgetSnapshot`, `BrulionDocumentScannerBridge`), and
    `BrulionMobileQaParityTest` responsive renders.
  * **macOS & iOS SwiftUI (`#1103`, `#1109`, `blood/native-shells/apple-swiftui/`):** Modular
    Swift 5.10 / SwiftUI 21/6/20 views, macOS `WindowQuitCoordinator`, iOS safe-area bottom pill,
    VoiceOver identifiers, dynamic `BrulionHybridRouter.swift` (`BRULION_RUST_FFI_LIB`), behavioral
    `BrulionAppParityTests.swift`, and `check-swift-parity.py` green on `macos-15`.
  * **Windows WinUI 3 (`#1104`, `#1110`, `blood/native-shells/windows-winui3/`):** Modular C# MVVM
    layer, unsafe-free `BrulionHybridRouter.cs` (`NativeLibrary.TryLoad` / `Cdecl` delegates),
    `MainWindow.xaml`/`.cs` (21/6/20), UIA metadata, tray/quit coordinator, and live `.NET 10`
    `Brulion.Shell.Tests` (disk reopen, 11 Polish UTF-8 domains, live Rust E2EE round-trip). Note:
    `brulion_vault.resolve_in_vault` currently rejects `\` in Windows root directory paths unless
    normalized to `/` at the shell boundary (`#1110`).
  * **Phase N3b integration (`brulion_hybrid_host_effect` + live dual-backend CI):** Wires
    `brulion_session_host_effect` directly into `brulion_hybrid_host.{h,c}` with two-phase sizing
    and App Lock enforcement, expands `test_hybrid_host.c` to live-test all implemented Rust
    executors, and runs GTK4 + `.NET 10` + Compose suites with live `libbrulion_platform_ffi.so`
    in `.github/workflows/blood.yml` (`hybrid-and-mobile`).
  * **Phase N3c (full live `HostEffect` runtimes, OS hooks & 4-platform native packagers — `#1115`–`#1119`):**
    * **`rust-remaining-executors` (`#1116`):** Live `host_pty_required` (`PtyManager` + `brulion_term::Terminal`), `host_llm_provider_required` (Anthropic/OpenAI over SSRF-safe `rustls` HTTPS or explicit loopback), `host_stt_runtime_required` (`whisper-cli` or honest `whisper_binary_not_installed`), `host_pdf_codec_required` (annotations/text search + `pdftoppm`/`mutool` rendering or honest `host_pdf_renderer_unavailable`), and `host_os_adapter_required` (`watch_dir_snapshot`, `vault_list_attachments`, `os_capabilities`), verified live through `test_hybrid_host.c` (**1,185 assertions**).
    * **macOS SwiftUI (`#1115`):** Wired `brulion_session_host_effect` via `dlsym` + auto-discovery of `../Frameworks/libbrulion_platform_ffi.dylib`, added `scripts/native-macos-pack.sh` (`.app`/`.dmg`/`.tar.gz`).
    * **Linux GTK4 (`#1118`):** Fixed Windows `\` root normalization in `brulion_vault` (still rejecting `\` in relative/resolved paths), eliminated phone-width `Adwaita-WARNING` messages (`412×915`), wired `dlsym("brulion_session_host_effect")`, added `scripts/native-linux-pack.sh` (`.tar.gz`/`.deb`).
    * **Windows WinUI 3 (`#1117`):** Configured unpackaged self-contained `Brulion.WinUI.csproj` (`App.xaml`, `App.xaml.cs`, `app.manifest`), wired unsafe-free `brulion_session_host_effect` auto-discovering `brulion_platform_ffi.dll` beside the exe, added `scripts/native-windows-pack.ps1` (`.zip`).
    * **Android Jetpack Compose (`#1119`):** Wired `brulion_session_host_effect` JNI, added `BrulionAlarmReceiver`, `BrulionGlanceWidgetProvider`, and `OpenDocument` picker hook with **zero forbidden permissions**, added `scripts/native-android-build.sh` (`arm64-v8a` APK with `aapt2`/`apkanalyzer` audit).
* **Phase N4 (Native release pipeline & `v0.58.0` side-by-side cutover):** `.github/workflows/native-release.yml` builds and verifies all four platform-native packages on Linux (`x86_64`), macOS (`arm64`), Windows (`x86_64`), and Android (`arm64-v8a`), wired into `.github/workflows/tauri-release.yml` alongside the existing Tauri v2, F-Droid, browser WASM (`src-wasm/` + `web/`), `brulion-cli`, Web Clipper, and source release assets. Remaining long-tail parity checks and retiring `src-tauri/` are **paused** as of `2026-12-31` (`docs/DECISIONS.md`): Brulion stays on Tauri v2 + `web/` for now while all four native shells remain CI-verified (manual physical-device checks stay in `docs/MANUAL_CHECKS.md`).

### Nix & NixOS Packaging (Linux GTK4 / Libadwaita)

The native Linux GTK4 / Libadwaita shell is packaged as a pure, 100% offline Nix derivation
alongside the default Tauri v2 desktop package (`.#brulion` remains Tauri v2 until full
desktop/mobile E2E and F-Droid cutover completes):

* **`.#blood-toolchain`** (`nix/packages/blood-toolchain.nix`): pinned `anomalyco/blood` `v0.0.30`
  release tarball (`x86_64-linux` and `aarch64-linux`, SHA-256 verified against `SHA256SUMS.txt`),
  ELF-patched with `autoPatchelfHook` and wrapped with `BLOOD_STD_STORE`, `BLOOD_TOOLCHAIN=local`,
  and Nix's wrapped `BLOOD_CC` so `blood build` runs completely offline inside the Nix sandbox.
* **`.#brulion-gtk4`** and alias **`.#brulion-native`** (`nix/packages/native-gtk4.nix`): builds
  `libbrulion_platform_ffi.so` (`brulion-platform-ffi` from `rust/Cargo.lock`), `libbrulion_blood.so`
  (`brulion_cabi` offline via `blood-toolchain` and a `blood/package.lock`-verified cache), and the
  Meson GTK4 / Libadwaita shell, runs `gtk_controller_live_cabi` against both libraries in
  `checkPhase`, and wraps `bin/brulion` / `bin/brulion-gtk4` with `wrapGAppsHook4`
  (`BRULION_RUST_FFI_LIB`, `BRULION_GTK4_CSS_DIR`, GTK4/Libadwaita schemas, `librsvg` pixbuf
  loaders, Adwaita/hicolor icon themes, `LD_LIBRARY_PATH` / `$out/lib` RPATH, and `xdg-utils`).
* **Flake commands & NixOS usage:**

  ```sh
  nix build .#brulion-gtk4       # or .#brulion-native
  nix run .#brulion-gtk4
  ```

  With `overlays.default` (`pkgs.brulion-gtk4` / `pkgs.brulion-native`) and `nixosModules.default`:

  ```nix
  { pkgs, ... }:
  {
    programs.brulion = {
      enable = true;
      package = pkgs.brulion-gtk4;
    };
  }
  ```
