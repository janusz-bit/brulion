**Brulion {{VERSION}}** — Markdown notes that work offline: block outlines and a daily journal (like Logseq) on plain `.md` files (like Obsidian), tasks, a calendar, reminders with alarms, calculations and tables. Sync through Syncthing or Nextcloud.

**What's new in {{VERSION}}**

* **Phase 1 unified native Desktop GUI in Blood `pkg/ui`** — Added the new cross-platform native desktop interface (`blood/packages/brulion_desktop_ui/`) running directly on `brulion_shell` (217 native Blood RPCs), `brulion_ui_state`, and audited Rust E2EE/TLS FFI, implementing Nocny 2 and Papier 2 with WCAG AA contrast, EN/PL/DE translations with Polish CLDR pluralization, Focus Mode (`F8`), dirty-draft protection, responsive tablet/narrow breakpoints, and headless GPU PNG verification.
* **Phase 1 native Mobile GUI in Kotlin / Jetpack Compose Multiplatform** — Added the dedicated native mobile and tablet interface (`mobile/`) over live `libbrulion_blood` and audited Rust `libbrulion_platform_ffi` JNI, featuring Nocny 2 / Papier 2 WCAG AA palettes, EN/PL/DE localization, Android hardware `BackHandler` with unsaved-draft protection, landscape phone layout preservation (`915×412 dp`), `1.3×` font-scale wrapping, `imePadding()`, and automated Compose screenshot verification.
* **Production Tauri v2, Android, browser WASM and CLI stability** — Adapted the repository's QA and UI-copy automation skills for the new native shells while keeping the shipped Rust + Tauri v2 desktop, Android, browser WASM and `brulion-cli` releases completely unchanged until full feature parity is reached.

| Platform | Download |
|---|---|
| Android 7.0 or later | `brulion-{{FILE_VERSION}}-arm64-v8a.apk` (64-bit phones — most Android devices; also in Brulion's own F-Droid repository: {{PAGES_URL}}), `brulion-{{FILE_VERSION}}-armeabi-v7a.apk` (older 32-bit ARM devices), and `brulion-{{FILE_VERSION}}-tauri.aab` (universal 4-ABI Google Play App Bundle) |
| Linux x86_64 | `Brulion_{{FILE_VERSION}}_amd64.AppImage`, `Brulion_{{FILE_VERSION}}_amd64.deb`, `Brulion-{{FILE_VERSION}}-1.x86_64.rpm` — Ubuntu 22.04+, Debian 12+, Fedora 36+ (glibc ≥ 2.35) |
| Linux aarch64 (e.g. Raspberry Pi 4/5 with a 64-bit system) | `Brulion_{{FILE_VERSION}}_aarch64.AppImage`, `Brulion_{{FILE_VERSION}}_arm64.deb`, `Brulion-{{FILE_VERSION}}-1.aarch64.rpm` — Ubuntu 24.04+, Debian 13+, Fedora 40+ (glibc ≥ 2.39) |
| Windows 10/11 (x86_64) | `Brulion_{{FILE_VERSION}}_x64-setup.exe` (NSIS installer), `Brulion_{{FILE_VERSION}}_x64_en-US.msi` (MSI installer), or `brulion-{{FILE_VERSION}}-windows-x86_64-tauri.zip` (portable) |
| macOS 13.3+ (Apple Silicon, arm64) | `Brulion_{{FILE_VERSION}}_aarch64.dmg` |
| NixOS | flake `github:{{REPO}}/{{TAG}}`, packages `brulion` (Tauri v2) and `brulion-cli` |
| Command line (`brulion-cli`, 203 commands) | `brulion-cli-{{FILE_VERSION}}-linux-x86_64.tar.gz`, `brulion-cli-{{FILE_VERSION}}-linux-aarch64.tar.gz`, `brulion-cli-{{FILE_VERSION}}-windows-x86_64.zip`, `brulion-cli-{{FILE_VERSION}}-macos-aarch64.tar.gz` — or via Nix: `nix run github:{{REPO}}/{{TAG}}#brulion-cli -- …` |
| Browser (Rust+WASM) | nothing to download: {{PAGES_URL}}app/ (GitHub Pages, **Open in the browser** on the download page {{PAGES_URL}}) — or `brulion-web-wasm-{{FILE_VERSION}}.zip` for your own static web server (any directory, HTTPS) |
| Web Clipper (Chrome, Chromium, Brave, Edge, Firefox) | `brulion-clipper-{{FILE_VERSION}}-chrome.zip` (unzip, then **Load unpacked** in developer mode) or `brulion-clipper-{{FILE_VERSION}}-firefox.xpi` (not signed by Mozilla yet: Firefox loads it as a temporary add-on from `about:debugging`; Developer Edition and Nightly can install it for good) — it saves through `brulion-cli` on the same computer |
| Source code | `brulion-{{FILE_VERSION}}-source.tar.gz` |

**Installation**

* **Android:** download `brulion-{{FILE_VERSION}}-arm64-v8a.apk` on your phone and open it (use `brulion-{{FILE_VERSION}}-armeabi-v7a.apk` on older 32-bit devices; the first time, the system asks you to allow installing apps from that source). A new version installs over the previous one without losing your notes. With F-Droid (or Droid-ify, Neo Store): add Brulion's own repository from {{PAGES_URL}} (button or QR code) — the same APK with the same signature, updated by the client. (`brulion-{{FILE_VERSION}}-tauri.aab` is the universal App Bundle for Google Play.)
* **Linux:** install the native package for your distribution (`sudo apt install ./Brulion_{{FILE_VERSION}}_amd64.deb` or `sudo dnf install ./Brulion-{{FILE_VERSION}}-1.x86_64.rpm`; use `_arm64.deb` / `.aarch64.rpm` on aarch64), or run the AppImage: `chmod +x Brulion_{{FILE_VERSION}}_*.AppImage`, then `./Brulion_{{FILE_VERSION}}_amd64.AppImage` (or `…_aarch64.AppImage`). When the system reports a FUSE error (e.g. in a container): `APPIMAGE_EXTRACT_AND_RUN=1 ./Brulion_{{FILE_VERSION}}_amd64.AppImage`.
* **Windows:** run `Brulion_{{FILE_VERSION}}_x64-setup.exe` (NSIS, installs for the current user without administrator rights) or `Brulion_{{FILE_VERSION}}_x64_en-US.msi` — uninstalling keeps your notes and settings. The app is not signed, so SmartScreen warns: "More info" → "Run anyway". Portable version: unpack `brulion-{{FILE_VERSION}}-windows-x86_64-tauri.zip` and run `brulion.exe`.
* **macOS (Apple Silicon):** open `Brulion_{{FILE_VERSION}}_aarch64.dmg` and drag `Brulion.app` into Applications. Since the app is not notarized yet, on first launch right-click → **Open** (or allow it in **System Settings → Privacy & Security**).
* **NixOS:** `nix run github:{{REPO}}/{{TAG}}` (or `#brulion-cli`), or add the flake packages to your system configuration.
* **Command line (`brulion-cli`):** unpack the archive for your platform (`tar -xzf brulion-cli-{{FILE_VERSION}}-linux-x86_64.tar.gz`, or unzip on Windows) and place `brulion-cli` (`brulion-cli.exe` on Windows) on your `PATH`.
* **Browser (Rust+WASM):** open {{PAGES_URL}}app/ in any modern browser — nothing to download or install; your notes persist locally in IndexedDB/localStorage. On your own static web server, unpack `brulion-web-wasm-{{FILE_VERSION}}.zip` (HTTPS recommended).

SHA-256 checksums: `SHA256SUMS.txt` (`sha256sum -c SHA256SUMS.txt --ignore-missing`).
