**Brulion {{VERSION}}** — Markdown notes that work offline: block outlines and a daily journal (like Logseq) on plain `.md` files (like Obsidian), tasks, a calendar, reminders with alarms, calculations and tables. Sync through Syncthing or Nextcloud.

**What's new in {{VERSION}}**

* **Desktop Files, navigation & rich embeds** — Added Rail Files toggle, upgraded PageTree with folder CRUD (rename/move/delete), clickable breadcrumbs, Agents sidebar Files tab, show-all-file-types toggle, drag-and-drop, vault-jailed reveal/open actions, lock-safe tray quick access, persistent desktop navigation rail in Agents/Code mode, document-footer word count (eliminating toolbar jump), Wave B rich embeds (Vimeo, Spotify, SoundCloud, Loom, Bluesky, Reddit, CodePen, Figma), opt-in auto-load for X/YouTube embeds, and optional SSRF-guarded OpenGraph link preview cards.
* **UI smoothness, built-in WASM plugins & extensions** — Virtualized outliner and journal lists, lifted the Linux WebKitGTK 60 FPS cap, added viewport spell-check caching, batched spell-checking (`spell.checkBatch`), and coalesced editor refreshes; delegated Habits (`nawyki.wasm`), Gym (`silownia.wasm`), Flashcards (`fiszki.wasm`, including `flashcards.undo`), and the built-in AI Assistant (`asystent.wasm`) to WebAssembly plugins while retiring legacy embedded `.luau` built-ins; wired all 11 extension UI contribution slots, macros, view blocks, Inspector panels, and template variables.
* **Reliability, security & cross-platform hardening** — Added macOS Dock Quit/logout/shutdown unsaved-work protection, fixed Windows/desktop Discard-to-quit and split-pane/encrypted-note lock races, upgraded `zbus`/`zvariant` for recent RUSTSEC advisories, upgraded the Blood toolchain to `v0.0.28` with interactive Wave 1–3 parity across all four side-by-side native shells (while keeping Tauri v2 as the shipped desktop and Android default), introduced typed Tauri IPC (`invokeTyped`), and modularized `appStore.ts` and `shell.rs`.

| Platform | Download |
|---|---|
| Native Linux x86_64 (GTK4 / Libadwaita) | `brulion-native-{{FILE_VERSION}}-linux-x86_64.deb`, `brulion-native-{{FILE_VERSION}}-linux-x86_64.tar.gz` |
| Native macOS 13.3+ (Apple Silicon, SwiftUI) | `Brulion-Native-{{FILE_VERSION}}-macos-aarch64.dmg`, `brulion-native-{{FILE_VERSION}}-macos-aarch64.tar.gz` |
| Native Windows 10/11 (x86_64, WinUI 3) | `brulion-native-{{FILE_VERSION}}-windows-x86_64.zip` (unpackaged self-contained) |
| Native Android 8.0+ (arm64-v8a, Jetpack Compose) | `brulion-native-{{FILE_VERSION}}-android-arm64-v8a.apk` (side-by-side package ID `io.github.januszbit.brulion.mobile`) |
| Android 7.0 or later (Tauri v2 / F-Droid) | `brulion-{{FILE_VERSION}}-arm64-v8a.apk` (64-bit phones — most Android devices; also in Brulion's own F-Droid repository: {{PAGES_URL}}), `brulion-{{FILE_VERSION}}-armeabi-v7a.apk` (older 32-bit ARM devices), and `brulion-{{FILE_VERSION}}-tauri.aab` (universal 4-ABI Google Play App Bundle) |
| Linux x86_64 (Tauri v2) | `Brulion_{{FILE_VERSION}}_amd64.AppImage`, `Brulion_{{FILE_VERSION}}_amd64.deb`, `Brulion-{{FILE_VERSION}}-1.x86_64.rpm` — Ubuntu 22.04+, Debian 12+, Fedora 36+ (glibc ≥ 2.35) |
| Linux aarch64 (Tauri v2, e.g. Raspberry Pi 4/5) | `Brulion_{{FILE_VERSION}}_aarch64.AppImage`, `Brulion_{{FILE_VERSION}}_arm64.deb`, `Brulion-{{FILE_VERSION}}-1.aarch64.rpm` — Ubuntu 24.04+, Debian 13+, Fedora 40+ (glibc ≥ 2.39) |
| Windows 10/11 (x86_64, Tauri v2) | `Brulion_{{FILE_VERSION}}_x64-setup.exe` (NSIS installer), `Brulion_{{FILE_VERSION}}_x64_en-US.msi` (MSI installer), or `brulion-{{FILE_VERSION}}-windows-x86_64-tauri.zip` (portable) |
| macOS 13.3+ (Apple Silicon, Tauri v2) | `Brulion_{{FILE_VERSION}}_aarch64.dmg` |
| NixOS | flake `github:{{REPO}}/{{TAG}}`, packages `brulion` (Tauri v2) and `brulion-cli` |
| Command line (`brulion-cli`, 203 commands) | `brulion-cli-{{FILE_VERSION}}-linux-x86_64.tar.gz`, `brulion-cli-{{FILE_VERSION}}-linux-aarch64.tar.gz`, `brulion-cli-{{FILE_VERSION}}-windows-x86_64.zip`, `brulion-cli-{{FILE_VERSION}}-macos-aarch64.tar.gz` — or via Nix: `nix run github:{{REPO}}/{{TAG}}#brulion-cli -- …` |
| Browser (Rust+WASM) | nothing to download: {{PAGES_URL}}app/ (GitHub Pages, **Open in the browser** on the download page {{PAGES_URL}}) — or `brulion-web-wasm-{{FILE_VERSION}}.zip` for your own static web server (any directory, HTTPS) |
| Web Clipper (Chrome, Chromium, Brave, Edge, Firefox) | `brulion-clipper-{{FILE_VERSION}}-chrome.zip` (unzip, then **Load unpacked** in developer mode) or `brulion-clipper-{{FILE_VERSION}}-firefox.xpi` (not signed by Mozilla yet: Firefox loads it as a temporary add-on from `about:debugging`; Developer Edition and Nightly can install it for good) — it saves through `brulion-cli` on the same computer |
| Source code | `brulion-{{FILE_VERSION}}-source.tar.gz` |

**Installation**

* **Native Linux (GTK4 / Libadwaita):** `sudo apt install ./brulion-native-{{FILE_VERSION}}-linux-x86_64.deb`, or unpack `brulion-native-{{FILE_VERSION}}-linux-x86_64.tar.gz` and run `./bin/brulion`.
* **Native macOS (SwiftUI, Apple Silicon):** open `Brulion-Native-{{FILE_VERSION}}-macos-aarch64.dmg` and drag `Brulion.app` into Applications (not notarized yet: right-click → **Open** on first launch), or unpack `brulion-native-{{FILE_VERSION}}-macos-aarch64.tar.gz`.
* **Native Windows (WinUI 3, x86_64):** unpack `brulion-native-{{FILE_VERSION}}-windows-x86_64.zip` and run `Brulion.WinUI.exe` (keep `brulion_blood.dll` and `brulion_platform_ffi.dll` in the same folder; SmartScreen: "More info" → "Run anyway").
* **Native Android (Jetpack Compose, arm64-v8a):** install `brulion-native-{{FILE_VERSION}}-android-arm64-v8a.apk` alongside or instead of the Tauri v2 app (distinct package ID `io.github.januszbit.brulion.mobile`).
* **Android (Tauri v2 / F-Droid):** download `brulion-{{FILE_VERSION}}-arm64-v8a.apk` on your phone and open it (`brulion-{{FILE_VERSION}}-armeabi-v7a.apk` on older 32-bit devices). With F-Droid (or Droid-ify, Neo Store): add Brulion's own repository from {{PAGES_URL}}. (`brulion-{{FILE_VERSION}}-tauri.aab` is the universal App Bundle for Google Play.)
* **Linux (Tauri v2):** install `Brulion_{{FILE_VERSION}}_amd64.deb` / `.rpm` (or `_arm64.deb` / `.aarch64.rpm` on aarch64), or run `Brulion_{{FILE_VERSION}}_*.AppImage` (`APPIMAGE_EXTRACT_AND_RUN=1` if FUSE is unavailable).
* **Windows (Tauri v2):** run `Brulion_{{FILE_VERSION}}_x64-setup.exe` or `Brulion_{{FILE_VERSION}}_x64_en-US.msi`, or unpack `brulion-{{FILE_VERSION}}-windows-x86_64-tauri.zip`.
* **macOS (Tauri v2, Apple Silicon):** open `Brulion_{{FILE_VERSION}}_aarch64.dmg` and drag `Brulion.app` into Applications.
* **NixOS:** `nix run github:{{REPO}}/{{TAG}}` (or `#brulion-cli`), or add the flake packages to your system configuration.
* **Command line (`brulion-cli`):** unpack the archive for your platform and place `brulion-cli` (`brulion-cli.exe` on Windows) on your `PATH`.
* **Browser (Rust+WASM):** open {{PAGES_URL}}app/ in any modern browser, or unpack `brulion-web-wasm-{{FILE_VERSION}}.zip` on your own static web server (HTTPS recommended).

SHA-256 checksums: `SHA256SUMS.txt` (`sha256sum -c SHA256SUMS.txt --ignore-missing`).
