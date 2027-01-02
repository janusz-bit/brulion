# Decisions

Directions the user has settled, newest first in each part. Read this before proposing anything
that touches them, and reopen one only when the user does. The details live in the linked
documents; this file is the index. When the user decides something new about the direction of the
project, add a line here in the same commit.

## Dropped

* **2026-12-31 — Luau (`mlua` / `luau0-src`) extension runtime.** Reopening and superseding the
  2025-11-11 Luau decision: Brulion standardizes on a single pure-Rust `wasmi` WebAssembly Plugin
  Kernel (ABI v2) with **Blood** (`v0.0.28+`) and **Rust** as first-class source languages. Luau is
  removed completely in Stage 2 after WASM ABI v2 reaches 100% parity and desktop E2E tests migrate
  in Stage 1 (`docs/PLUGIN-KERNEL.md`, `TODO.md`).
* **2026-12-07 — Legacy C++, Qt 6, QML, CMake, Emscripten, and `brulion-bridge` stack.** Fully
  removed in Phase 10 (PRs #167, #168) following the `v0.39.0`–`v0.39.1` Tauri v2/WASM/pure-Rust
  release cutover. See the ADR below.
* **2026-12-07 — Further transitional C++/Qt facades** (`brulion-bridge` / `src/core/*` C++ facades
  wrapping Rust crates for the retiring Qt app). With Tauri v2 chosen as the target UI layer,
  expanding transitional C++/Qt facades is no longer worth the cost; existing facades already in
  `main` stay as-is, and all further migration work goes directly into pure Rust crates (`core`,
  `brulion-cli`, `brulion-app-*`) and then the Tauri v2 + WASM frontend/shell.
* **2026-12-07 — `atrament-rs` as Brulion's target UI** (Phase 8 of docs/RUST.md). Superseded by
  Tauri v2 (below). The `rust/crates/atrament-*` crates stay in the repository as a record and
  remain available if any piece (such as text or layout) is ever reused, but receive no further
  work toward shipping Brulion's interface.
* **2026-11-27 — Training our own model for the assistant.** The user gave the idea up. Do not
  propose fine-tuning or training again. `docs/FINETUNE.md` and the published
  `janusz-bit/brulion-assistant-1.7b` stay as a record.
* **2026-11-27 — PR #55, faster compilation under Nix** (new compiler flags for the package and
  CI's Nix check). Closed unmerged: the user will not adopt it.

## Paused

* **2026-12-31 — Retiring `src-tauri/` and cutting over desktop/mobile to the native Blood UI
  shells.** Per the owner's decision to stay on Tauri v2 for now (see `Chosen` below), active
  cutover work — including the remaining Linux GTK4 parity items (OS integration / `--hidden` /
  tray / `GtkVideo`, `$XDG_RUNTIME_DIR` remote-control socket / `GtkWidgetPaintable` PNG
  screenshots, and long-tail rich blocks / multi-window tear-off) and retiring `src-tauri/` —
  is paused and removed from the active `TODO.md` backlog until the owner reopens it. The four
  native platform shells (`blood/native-shells/`, `mobile/`) remain in the repository and
  continue to build and verify cleanly in CI.
* **2026-12-27 — Unified Desktop GUI in Blood `pkg/ui` (`blood/packages/brulion_desktop_ui`).**
  Superseded by the 2026-12-27 four-platform native UI decision below (GTK4/Libadwaita on Linux,
  SwiftUI on macOS/iOS, WinUI 3 on Windows, Kotlin/Jetpack Compose on Android). The Phase 1
  `brulion_desktop_ui` package stays in the repository as a reference artifact.
* **2026-12-03 — Atrament in C++.** "Not needed in my project, and a large expense; maybe later."
  The app draws with Qt again (`AppSettings::atramentPaused()`), the switches are hidden. Its Rust
  port (`atrament-rs`) was later superseded as the target UI by Tauri v2 (2026-12-07). docs/ATRAMENT.md.

## Chosen

* **2027-01-02 — Blood-first policy for all new code.** Owner directive ("Nowy kod ma być zapisany
  w Blood chyba, że się nie da"): all new code in Brulion (domain logic, parsers, validators, codecs,
  state machines, orchestration, CLI features, and WASM plugins) MUST be written in Blood
  (`v0.0.30`, under `blood/packages/`, `caps: []` by default, zero `std.crypto` imports, `0`
  `blood lint` findings, fail-first unit/property/`pkg/verify` tests) unless technically impossible
  or covered by an explicit exception in `.claude/rules/blood.md` (audited Rust crypto/TLS TCB, thin
  UI/OS shell chrome, external native runtimes, build/CI/test harnesses, or surgical bugfixes in
  legacy non-Blood modules).
* **2026-12-31 — Pi Roam + DSH-inspired Plugin Kernel over pure-Rust `wasmi` (ABI v2), declarative
  typed UI slots (`<BuiltIn />`), Blood/Rust hot-compile, and single-user offline-first +
  Tailscale/ACP.** Settled owner choices: **1A** (strictly declarative `ExtNodeDto` + 5 typed slot
  cardinalities `single`/`list`/`keyed`/`chain`/`wrap` with `builtinSlot` decoration under CSP; no
  untrusted JS/React in WebView), **2A — remove Luau** (`mlua` / `luau0-src` retired after Stage 1
  WASM ABI v2 parity; **Blood** `v0.0.28+` and **Rust** compile to `wasmi` with local hot-compile
  `plugin apply` and optional desktop Blood Scratch/REPL using an external `blood` toolchain, never
  bundling a ~40 MB compiler), and **3A** (single-user offline-first + Tailscale/ACP, keeping
  device-local SHA-256 approval, Restricted Mode, App Lock, `.mdenc` isolation, and
  `#![forbid(unsafe_code)]`). See `docs/PLUGIN-KERNEL.md` and `TODO.md`.
* **2026-12-31 — Stay on Tauri v2 + React 19 (`web/`) as the shipped desktop and Android shell
  for now.** `src-tauri/` + `web/` remains the active, shipped desktop and Android shell; do
  not propose or schedule `src-tauri/` retirement or native-shell cutover work unless the owner
  reopens it. The four Blood native shells remain side by side in the repo without further
  cutover work for now.
* **2026-12-29 — Desktop navigation rail stays always visible in Agents / Code mode.** Overriding
  the UX benchmark round 3 "one navigation column" rule (`DESIGN.md`, `docs/REDESIGN.md`), on
  desktop the left navigation rail (`Journal`, `Calendar`, `Tasks`, `Pages`, `Agents`,
  `Settings`, etc.) remains permanently visible alongside the Agents thread sidebar whenever
  Agents / Code mode is open (hidden only in explicit Focus mode `F8`). Applies to both the
  shipped Tauri v2/`web/` desktop shell and the native desktop shells (`GTK4`, `SwiftUI`,
  `WinUI 3`). Tracked in `TODO.md` ("Desktop navigation & Agents layout").
* **2026-12-27 — Four platform-native UIs over an all-Blood unified backend engine (`blood/` +
  `libbrulion_blood` C11 ABI); `v0.58.0` ships only after 100% functional parity and green E2E.**
  The owner settled on four dedicated native platform toolkits replacing the WebView UI while
  keeping the browser edition on `web/` + WASM:
  * **Linux:** **GTK4 / Libadwaita** (`blood/native-shells/linux-gtk4/`)
  * **macOS & iOS:** **SwiftUI** (`blood/native-shells/apple-swiftui/`)
  * **Windows:** **WinUI 3** (`blood/native-shells/windows-winui3/`)
  * **Android:** **Kotlin / Jetpack Compose** (`mobile/` + `blood/native-shells/android-compose/`)
  * **Backend:** all domain logic, persistent host-service state (all 272 non-`rpc` Tauri host
    commands in `brulion_host`), UI orchestration state (`brulion_ui_state`), 4-platform contract
    codegen (`brulion_codegen`), and the additive C11 ABI (`brulion_cabi` / `libbrulion_blood`)
    live in pure Blood. Because Blood `v0.0.24` explicitly marks `std.crypto` and `pkg/tls`
    unaudited upstream, the 12 `encryption.*`/`lock.*` RPCs, remote HTTPS/TLS, and external native
    runtimes (`mlua`, `wasmi`, PTY, Whisper STT, OS shell adapters) stay behind explicit
    fail-closed boundaries (`delegate_rust_ffi`, `host_tls_required`, `host_sandbox_vm_required`,
    `host_pty_required`, `host_stt_runtime_required`, `host_llm_provider_required`,
    `host_os_adapter_required`) with typed `HostEffect` descriptors (`blood/ffi-bridge/`).
  * **Order:** Phase N1/N2 (unified host + UI state + C11 ABI + CI) land first; then per-platform
    21-view UI parity + E2E. **Tauri v2 + React 19 (`web/`)** stays untouched and shipped until
    each native platform reaches 100% parity and passes E2E.
* **2026-12-27 — Blood migration Waves 1–8 and Tauri v2 (`src-tauri/`) C11 ABI engine integration
  (PR #1095).** Delivers 36 pure-[Blood](https://github.com/anomalyco/blood) (`v0.0.24`) workspace
  packages (`33/36` `caps: []`, zero `std.crypto` imports, `0` `blood lint` findings) + isolated
  audited-E2EE C11 FFI bridge (`blood/ffi-bridge/`) + 6 isolated `wasm32-unknown` plugin packages
  (`blood/wasm-plugins/`) totaling **`155,989` `.blood` LOC** (`167,636` total LOC incl. native
  bindings/harnesses), **`312/312` passing Blood tests**, **37 formal `pkg/verify` theorems**, and
  **178 fail-first mutation gates**, covering **all 229 canonical RPCs** (**217 `NativeBlood` + 12
  `RustCryptoFfi` + 0 deferred**), auxiliary domain crates (`brulion_{viz,docs,analytics,devtools,
  publish,tsgen}` with byte-identical `151,439 B` `protocol.generated.ts` parity), standalone
  `brulion-blood` CLI (`7.69 MiB` `-Oz --lto=thin`, 50 commands, 32 benches), `libbrulion_blood.so`
  (`3.45 MiB`, `libc.so.6` only), freestanding Browser WASM (`986.4 KiB` gzip-9, `0` imports), all
  **4 built-in WASM plugins** compiled from pure Blood (`1,707,816 B`, `-1.0%` vs Rust, 0 WASI, 0
  SIMD128) and executed live inside unmodified Rust `wasmi 2.0.5`, and **11 contract-exact live
  RPCs** embedded in `src-tauri/` (`src-tauri/src/blood_engine.rs`, opt-in `--features blood-engine`
  plus Linux `libloading` via `BRULION_BLOOD_LIB`, `Active`/`Shadow`/`Off` modes, App Lock &
  `.mdenc` TCB guards, `34/34` live desktop E2E tests under `Xvfb`). All 12 audited E2EE/app-lock
  RPCs (`encryption.*`, `lock.*`) and TLS remain unconditionally pinned to audited Rust. See
  `docs/TAURI.md` and `docs/BLOOD-MIGRATION-REPORT.md`.
* **2026-12-26 — Desktop file & folder access follows Variant A (dedicated Files toggle in the left
  Rail + upgraded resizable `PageTree` explorer).** Chosen over a floating flyout overlay (Variant
  B) and pinned folder shortcuts in the Rail (Variant C): desktop keeps a single dedicated **Files**
  toggle pinned at the top of the left Rail (working even when the tab bar is hidden), backed by a
  resizable `PageTree` with **Files | Bookmarks | Recent** tabs, live inline filter, optional all
  file types, drag & drop + full folder CRUD, clickable note breadcrumbs, a **Threads | Files** tab
  in Agents, and vault-jailed OS file-manager reveal. Phone chrome stays unchanged. Tracked in
  `TODO.md` ("Desktop file & folder explorer (Variant A)").
* **2026-12-26 — Prepare Brulion incrementally for native platform UIs (SwiftUI, Jetpack Compose,
  GTK4/Libadwaita, WinUI 3) while keeping Web/WASM and leaving the shipped Tauri v2 GUI untouched
  during preparation.** Backend host foundations move out of `src-tauri/` into the Tauri-free
  `brulion-app-host` crate (`#![forbid(unsafe_code)]`), exposed across a stable C11 ABI
  (`brulion-platform-ffi` + `contracts/brulion_ffi.h`) alongside language-neutral generated
  contracts (`contracts/rpc-contract.v1.json`, `contracts/design-tokens.v1.json`,
  `contracts/i18n/{en,pl,de}.json`). The C ABI and JSON Schema IR are shaped to remain directly
  consumable from [Blood](https://github.com/anomalyco/blood) (`extern service`, `pkg/abi`,
  `pkg/jsonrpc`) if adopted later, while audited cryptography and TLS stay in Rust. See
  `docs/NATIVE-UI.md`.
* **2026-12-20 — DESIGN.md follows the shipped code where the two disagreed.** Papier 2's Layer 2 is
  `#f0f2f5` (the document's front matter and Layers prose said `#f3f5f7`; `tokens.css` and
  `palette.rs` never held it), and the day heading's token is 25 px (the front matter said 30 px;
  `--brulion-text-day-heading` has been 25 px since it was written). `tests/scripts/tst_design_tokens.py`
  fails when DESIGN.md, `web/src/styles/tokens.css` and `rust/crates/brulion-app-ui/src/palette.rs`
  disagree again (see DESIGN.md, "In code"). Stacking levels (`--brulion-z-*`) and touch targets
  (`--brulion-touch-target`, 44 px; `--brulion-touch-target-comfortable`, 48 px) are tokens, and the
  three layout bands are the only breakpoints (DESIGN.md, "Layout").
* **2026-12-20 — UI/UX quality is bound by tests and shared primitives first, by skills second.**
  The owner approved the UI/UX quality program of that day (`TODO.md`): what a test can check or a
  shared primitive can hold is bound there; a skill covers what neither can. Project skills live in
  `.agents/skills/<name>/` with a relative symlink `.claude/skills/<name>` each, so that every agent
  harness finds the same files (`tests/scripts/tst_agent_skills.py`).
* **2026-12-20 — AI chats and Code/Agent threads sync exclusively via live Tailscale/ACP (never via regular vault sync).**
  All AI conversations and Code/Agent threads (both Code and Notes chats) remain device-local on disk
  (`.brulion/chats/*.json`) and synchronize across devices exclusively over live Tailscale/ACP
  (`brulion-cli acp serve` + paired-device relay, including `GET /acp/v1/chats/page?device=<id>`
  transcript relay and `POST /acp/v1/chats/{delete,rename}`), backed by a bounded device-local
  offline cache (`remote-threads-cache.json`) when a paired host is unreachable. Regular vault sync
  (Nextcloud/WebDAV, Folder sync, Syncthing `.stignore`, GitHub) synchronizes only notes,
  attachments, `.brulion/config.json`, `.brulion/dictionary.txt`, and `.brulion/comments/` — never
  `.brulion/chats/`. Legacy pre-existing `.brulion/chats/*.conflict-*.json` files remain resolvable
  locally via `ConflictResolver`. See `docs/CODE.md` and `docs/CLI.md`.
* **2026-12-19 — Concise English-only GitHub Release notes.** `.github/release-notes.md` stays
  English-only with five parts in order: the one-line intro (`**Brulion {{VERSION}}**`),
  `**What's new in {{VERSION}}**` (current release only — no cumulative `From version …` history
  paragraph and no generic `**Highlights**` list), the `| Platform | Download |` table,
  `**Installation**`, and `SHA-256 checksums`. `.github/workflows/tauri-release.yml` keeps
  `generate_release_notes=true` so GitHub appends `## What's Changed` and `**Full Changelog**`;
  Android Fastlane `pl`/`de` changelogs take the English bullets under localized headings via
  `scripts/release.sh`; and in-app documentation changelogs (`docs/guide/{en,pl,de}/`) remain
  trilingual. See `docs/RELEASE_TAURI.md`.
* **2026-12-16 — Relicensed from AGPL-3.0-or-later to the MIT License.** Verified sole human
  copyright ownership (`janusz-bit`), zero third-party GPL/AGPL/LGPL-only Rust/npm/Gradle
  dependencies (only weak file-level `MPL-2.0` crates from crates.io, `r-efi` dual-licensed under
  MIT/Apache-2.0, and `CDLA-Permissive-2.0` for `webpki-roots`), switched the multi-licensed Polish
  Hunspell dictionary (`pl_PL`) to Apache 2.0, and kept the bundled standalone German Hunspell data
  files (`de_DE`, `igerman98`) separately under their own GPL-2.0/GPL-3.0 terms in
  `THIRD_PARTY_NOTICES.md`. Removed `AGPL-3.0-or-later` from `rust/deny.toml` (`R13`).
* **2026-12-08 — WebAssembly plugins (`wasmi`) alongside Luau, with all 4 built-in plugins ported to WASM.**
  Quick inline notebook scripts remain in Luau (`brulion-extensions`), while heavier binary
  plugins and all four built-in modules (`nawyki`, `silownia`, `fiszki`, `asystent`) run as
  sandboxed WebAssembly modules (`wasm32-unknown-unknown`) over pure-Rust `wasmi`
  (`brulion-wasm-plugins`, `plugins/brulion-plugin-sdk`). User WASM plugins live as Markdown notes
  inside a special notebook folder (`Plugins/` / `Wtyczki/` / `Erweiterungen/`) carrying either an
  embedded ```` ```wasm+gzip ```` / ```` ```wasm ```` base64 block or a companion `wasm:` file link.
  See `docs/WASM-PLUGINS.md`.
* **2026-12-07 — Completed migration to 100% pure Rust + Tauri v2 + React/Vite/WASM.** `v0.39.0`–`v0.39.1`
  cut over all release targets and Nix flake defaults to the pure-Rust stack, and Phase 10 deleted
  the retiring C++/Qt/CMake/Emscripten/`brulion-bridge` stack completely. See the ADR below.
* **2026-12-07 — Tauri v2 is the target UI layer** (superseding `atrament-rs`, docs/RUST.md). Core,
  CLI and the app's logic (Phases 0–7) move to Rust as the shared backend for **Tauri v2** (desktop
  and Android) and WebAssembly (browser); the interface and app shell move to a web frontend over
  that Rust backend, and Qt eventually leaves. The earlier TypeScript/Tauri v2 app on
  `archive/web-v1` stays as a reference for shell, packaging and Android plugin patterns, except
  all heavy logic now lives in Rust rather than TypeScript.
* **2026-12-06 — The move to Rust is the only "Now".** AI, Atrament, the new look and every
  other item wait in TODO.md's Later until the user asks for them.
* **2026-12-04 — The whole project moves to Rust**, incrementally (docs/RUST.md; originally with
  `atrament-rs` as the target interface, superseded by Tauri v2 on 2026-12-07). Asked before on
  2026-11-05 and 2026-11-19. Runs together with the UX loop against Obsidian and T3 Code
  (docs/UX-BENCHMARK.md).
* **2026-12-04 — One "Agents" window.** No separate assistant and agent views; each conversation
  chooses whether it may use the notes.
* **2026-12-04 — The extension API is the global `brulion`** (not `b`). docs/EXTENSIONS.md.
* **2026-11-30 — The new look "Nocny 2".** DESIGN.md, docs/REDESIGN.md. The user's taste: chat
  apps (Discord, FluffyChat, Instagram — the floating pill bar), flat menu lists with line icons and
  thin dividers, not dense IDE-like screens.
* **2026-11-25 — Brulion replaces T3 Code for the user:** Code mode (docs/CODE.md) and
  notifications from AI agents.
* **2026-11-19 — Clang for local and shipped Linux builds; Nix for all tooling** (no apt, Docker
  or Podman; Ubuntu-only steps are checked in CI).
* **2026-11-12 — Fonts:** Inter for the interface, JetBrains Mono for code.
* **2026-11-11 — Luau for extensions**, chosen over an own language with Typst-like or Nix-like
  syntax and over V.
* **2026-11-05 — English first** (code, docs, store texts, the default UI), Polish second.
* **2026-11-05 — Distribution:** an own F-Droid repository on the project's site; the web version
  also as a single HTML file; the `brulion-web` zip stays in releases.

## ADR — Completed Migration to 100% Pure Rust + Tauri v2 + React/Vite/WASM (2026-12-07)

* **Status:** Accepted and completed (`v0.39.0`–`v0.39.1` release cutover; Phase 10 cleanup in PRs
  #167 and #168).
* **Context:** Brulion originally shipped as a C++/Qt 6/QML/CMake application (with Emscripten for
  the browser) and incrementally migrated its core, CLI, and application logic to Rust across
  Phases 0–9 (`docs/RUST.md`), using `rust/crates/brulion-bridge` (`cxx`) only as a temporary FFI
  bridge during transition.
* **Decision & Outcome:**
  * **Release cutover (`v0.39.0`–`v0.39.1`):** Switched `v*` tag releases to
    `.github/workflows/tauri-release.yml` (Tauri v2 desktop installers for Linux/Windows/macOS,
    signed Tauri Android APK/AAB with `brulion-android` Kotlin plugin, `brulion-web-wasm-<ver>.zip`
    + GitHub Pages, standalone pure-Rust `brulion-cli-rs` across 4 targets, and Web Clipper
    archives); switched Nix flake defaults (`flake.nix`, `nix/module.nix`) to Tauri v2
    (`nix/tauri.nix`) and pure-Rust `brulion-cli` (`nix/cli-rs.nix`); and added headless Chromium
    Playwright E2E tests (`tests/web/wasm-app.e2e.mjs`, `.github/workflows/web-e2e.yml`) backed by
    a re-entrant `Fn` WASM bridge in `src-wasm/src/lib.rs`.
  * **Phase 10 full removal (PRs #167, #168):** Deleted all remaining C++, Qt 6, QML, CMake
    (`CMakeLists.txt`), `3rdparty/`, Qt Android, Emscripten Qt WASM (`scripts/wasm-build.sh`,
    legacy `wasm.yml`), Qt Linguist translations, legacy `release.yml`, `nix/package.nix`,
    `brulion-cli-qt`, and `rust/crates/brulion-bridge` (`cxx`). Relocated shared non-C++ assets
    out of removed trees (including `src/app/shell/guide` → `docs/guide`, built-in Luau extensions
    → `rust/crates/brulion-extensions/builtin`, and test fixtures → `tests/data/`).
  * **Canonical versioning:** `rust/Cargo.toml` (`[workspace.package].version`) is the single
    source of truth synchronized across all 9 Rust/Tauri/WASM/Web manifests and lockfiles by
    `scripts/sync-versions.py`.
* **Consequences:** Brulion now runs a single pure-Rust backend (`rust/crates/brulion-*` +
  `brulion-app-shell`, `#![forbid(unsafe_code)]`) across desktop, Android, browser WASM, and CLI
  with a thin React 19 + TypeScript + Vite frontend (`web/`), zero Qt/C++/CMake dependencies in Nix
  or CI, and unified testing/release pipelines (`docs/TAURI.md`, `docs/WASM.md`,
  `docs/RELEASE_TAURI.md`, `docs/NIXOS.md`). The superseded `atrament-*` crates remain isolated in
  `rust/atrament` as a historical record only.
