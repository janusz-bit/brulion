**Brulion {{VERSION}}** — Markdown notes that work offline: block outlines and a daily journal (like Logseq) on plain `.md` files (like Obsidian), tasks, a calendar, reminders with alarms, calculations and tables. Sync through Syncthing or Nextcloud.

**What's new in {{VERSION}}**

* **Pure-WASM Plugin Kernel (ABI v2) & Luau retirement** — Unified all built-in and user plugins on pure-Rust `wasmi` ABI v2 with reversible `(plugin_id, gen_id)` effect graphs and atomic rollback, full `brulion.app.*` parity, `runtime.inspect`, and `plugin.docs.{list,read}`; completely retired Luau (`mlua` / `luau0-src`) and restored `#![forbid(unsafe_code)]` in `src-tauri/src/main.rs`.
* **Typed UI slots, agent seams & self-extension** — Added 5 UI slot cardinalities (`single`, `list`, `keyed`, `chain`, `wrap`), declarative `builtinSlot` `<BuiltIn />` decorators (`MAX_WRAP_DEPTH = 4`, cycle guard, trap fallback), CSP-safe `data-slot`/`data-plugin` CSS boundaries, and 7 new Page/Agents slots; added 5 capability seams, bounded `waterfall` middleware (fail-closed `tools/pre-execute`), 4-scope `switchedTools`, `Agent Presets`, and 4-layer declarative profiles; added `brulion-cli plugin new|check|test|apply|export`, pure-Rust Section-2 zero-WASI relinking, non-bypassable UI approval for privileged ephemeral WASM plugins, and optional desktop Blood Scratch / REPL.
* **Offline archiving & WebKitGTK scroll performance** — Added opt-in offline link and post archiving, eliminated Linux/WebKitGTK `RenderLayer` scroll lag in Journal and outliner with zero-layout-read virtual scrolling (`useVirtualList`) and memoized day sections, and upgraded `zbus` for `RUSTSEC-2026-0752`.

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
| Command line (`brulion-cli`, 219 commands) | `brulion-cli-{{FILE_VERSION}}-linux-x86_64.tar.gz`, `brulion-cli-{{FILE_VERSION}}-linux-aarch64.tar.gz`, `brulion-cli-{{FILE_VERSION}}-windows-x86_64.zip`, `brulion-cli-{{FILE_VERSION}}-macos-aarch64.tar.gz` — or via Nix: `nix run github:{{REPO}}/{{TAG}}#brulion-cli -- …` |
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
