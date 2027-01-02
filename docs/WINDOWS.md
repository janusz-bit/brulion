# Brulion on Windows

Brulion ships for **Windows 10 and 11 (`x86_64`)** as a **pure-Rust + Tauri v2 (WebView2) + React 19**
desktop application (`src-tauri/` + `web/`), accompanied by standalone `brulion-cli.exe` and a
side-by-side native **WinUI 3** build (`blood/native-shells/windows-winui3/`, `docs/NATIVE-UI.md`).

Every release attaches the following Windows packages (built by `.github/workflows/tauri-desktop.yml`,
`.github/workflows/native-release.yml`, and `.github/workflows/tauri-release.yml`):

| File | What it is |
|---|---|
| `Brulion_<version>_x64-setup.exe` | NSIS installer (Tauri v2) — installs for the current user without administrator rights |
| `Brulion_<version>_x64_en-US.msi` | Windows Installer `.msi` package (Tauri v2) |
| `brulion-<version>-windows-x86_64-tauri.zip` | portable Tauri v2 archive (`brulion.exe` + bundled Hunspell `dictionaries/` beside it) |
| `brulion-cli-<version>-windows-x86_64.zip` | standalone pure-Rust command line (`brulion-cli.exe`: CLI, MCP, ACP, Web Clipper host) |
| `brulion-native-<version>-windows-x86_64.zip` | side-by-side unpackaged self-contained native **WinUI 3** shell (`Brulion.WinUI.exe` + `brulion_blood.dll` + `brulion_platform_ffi.dll`; `docs/NATIVE-UI.md`) |

Report Windows issues in [GitHub Issues](https://github.com/janusz-bit/brulion/issues) together with
the event log (*Settings → System → Event log*).

## Installation

* **NSIS / MSI installer:** run `Brulion_<version>_x64-setup.exe` or
  `Brulion_<version>_x64_en-US.msi`. WebView2 Runtime is built into Windows 11 and modern
  Windows 10 installations (or downloaded automatically by the installer if absent).
* **SmartScreen:** release binaries are not yet Authenticode-signed, so Windows may show *"Windows
  protected your PC"* → **More info** → **Run anyway**. Checksums live in `SHA256SUMS.txt`.
* **Portable ZIP:** unpack `brulion-<version>-windows-x86_64-tauri.zip` anywhere and run
  `brulion.exe` (keep the bundled `dictionaries/` folder beside `brulion.exe` for offline
  English/Polish/German spell checking). Notes and settings remain in the standard user profile
  directories below rather than the unpack directory.
* **Standalone CLI:** unpack `brulion-cli-<version>-windows-x86_64.zip` and place `brulion-cli.exe`
  on your `PATH`.

## Where the data lives

Paths resolved by `brulion-app-host::directories::HostDirectories` (`rust/crates/brulion-app-host/src/directories.rs`)
and Tauri (`src-tauri/src/paths.rs`):

| What | Where |
|---|---|
| Notes (default new notebook) | `%USERPROFILE%\Documents\Brulion` — or any chosen folder (e.g. a Syncthing folder) |
| Tauri desktop config (`shell-state.json`) | `%APPDATA%\io.github.januszbit.brulion\` |
| App data & WebView2 profile | `%LOCALAPPDATA%\io.github.januszbit.brulion\` |
| Per-notebook device state (version history, index cache, App Lock, MCP/ACP auth) | `%LOCALAPPDATA%\Brulion\Brulion\vaults\<id>\` |
| Event log (`brulion.log`) | `%LOCALAPPDATA%\Brulion\Brulion\logs\` |
| Credentials | Windows CurrentUser DPAPI (`src-tauri/src/keychain.rs`, `brulion-app-host::keychain`) |
| General remote control (CLI / IPC) | Named pipe `\\.\pipe\brulion-<hash>-control` (`WindowsPipeControl` in `src-tauri/src/ipc_server/windows_pipe.rs`) |
| Scoped agent-sharing IPC grant | Loopback `tcp://127.0.0.1:<port>` while a share grant is held (`LoopbackShareControl`) |
| Autostart | Registry `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (`tauri-plugin-autostart`) |

**Separate profile:** setting `BRULION_PROFILE=<name>` (letters, digits, `-`, `_`, up to 32
characters) or passing `--profile <name>` isolates settings, device state, logs, and the control
named pipe for testing or parallel setups (`docs/CLI.md` "Profiles").

## Platform integration & privacy

* **WebView2 privacy hardening (`src-tauri/src/webview_privacy.rs`):** On startup, Brulion calls
  `ICoreWebView2Settings3`, `ICoreWebView2Settings4`, and `ICoreWebView2Profile2` on the main
  WebView thread to disable general autofill, password autosave, and browser accelerator keys and
  to purge stored form data.
* **Secret clipboard (`src-tauri/src/secret_clipboard.rs`):** Copies recovery keys, tokens, and
  deep-link keys with `ExcludeClipboardContentFromMonitorProcessing` so Windows clipboard history
  does not retain them.
* **System tray & notifications (`src-tauri/src/tray.rs`, `src-tauri/src/reminders.rs`):** Closing
  the window can minimize to the tray so reminders fire; while App Lock is engaged, recent notes
  and "Open notebook folder" are omitted from the tray menu (`docs/THREAT_MODEL.md`).
* **Bundled Hunspell dictionaries (`src-tauri/resources/dictionaries/`):** English (`en_US`),
  Polish (`pl_PL`), and German (`de_DE`) dictionaries are bundled inside the installers and
  portable ZIP and verified on every build by `scripts/check-desktop-dictionaries.py`.
* **Filesystem & NTFS notes:** NTFS is case-insensitive and uses `\` path separators; vault-relative
  paths are normalized to `/` across `brulion-vault` and `brulion-app-host::paths`, and
  `src-tauri/src/code_mode.rs` strips Windows verbatim `\\?\` prefixes before passing paths to
  `git` and coding agents.

## Single instance and remote control

* **Single instance:** Handled via `tauri-plugin-single-instance` (`src-tauri/src/lib.rs`),
  forwarding `--open` file paths and `brulion://` deep links to the running window.
* **Remote control (`Settings → System → Remote control (CLI / IPC)` or `brulion.exe --remote-control`):**
  Off by default. When enabled, `WindowsPipeControl` (`src-tauri/src/ipc_server/windows_pipe.rs`,
  `#![forbid(unsafe_code)]`) serves `\\.\pipe\brulion-<hash>-control` with `first_pipe_instance(true)`
  (preventing pipe squatting) and `reject_remote_clients(true)` (blocking SMB/network clients).
  `brulion-cli.exe app …` connects via `rust/crates/brulion-ipc/src/windows_transport.rs`.
  See `docs/THREAT_MODEL.md` Section 4 for the remaining multi-user custom per-SID DACL hardening item.

## Building & testing

### In CI

* **`.github/workflows/tauri-desktop.yml`** (`windows-2022` runner): builds `web/dist`, compiles
  `src-tauri` with `tauri-action` to produce the NSIS `.exe`, `.msi`, and portable `-tauri.zip`
  with bundled `dictionaries/`, and verifies dictionary presence via
  `scripts/check-desktop-dictionaries.py`.
* **`.github/workflows/desktop-e2e.yml`** (`windows-2022` runner): builds `brulion.exe` (with the
  `e2e` feature) and `brulion-cli-rs.exe` and runs `tests/desktop/` against the real app (including
  `tests/desktop/cli.test.mjs` over the Windows named pipe and `scripts/windows-startup-soak.mjs`).
* **`.github/workflows/native-release.yml`** & **`.github/workflows/blood.yml`**: builds and tests
  the side-by-side native WinUI 3 shell (`blood/native-shells/windows-winui3/`,
  `scripts/native-windows-pack.ps1`, `.NET 10` `Brulion.Shell.Tests`).

### Locally on Windows

Prerequisites: Rust toolchain matching `rust/rust-toolchain.toml` (`scripts/rust-setup.sh`),
Node.js 22, and Visual Studio Build Tools with MSVC C++ workload (for the Rust `msvc` linker).
Keep LF line endings via `.gitattributes` (`* -text`).

```powershell
# 1. Build the React frontend
npm --prefix web ci
npm --prefix web run build

# 2. Run Rust & Tauri tests
cargo test --manifest-path rust/Cargo.toml --locked --workspace
cargo test --manifest-path src-tauri/Cargo.toml --locked --workspace

# 3. Build Tauri desktop binary or installers
cargo build --manifest-path src-tauri/Cargo.toml --locked --release --bin brulion --features tauri/custom-protocol
# Or NSIS/MSI bundles via Tauri CLI:
npm --prefix web run tauri -- build

# 4. Build standalone brulion-cli.exe
cargo build --manifest-path rust/Cargo.toml --locked --release -p brulion-cli --bin brulion-cli-rs
```

To run the desktop E2E suite against a local Windows build (`--features tauri/custom-protocol,e2e`):

```powershell
node tests/desktop/run.mjs --tcp --app src-tauri\target\debug\brulion.exe
```
