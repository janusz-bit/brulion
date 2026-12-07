# Tauri v2, Browser WASM & `brulion-cli-rs` Release Packaging

This guide describes the Phase 9 release packaging pipeline for Brulion's Rust/Tauri v2 desktop and
Android shells, the standalone Rust+WASM browser edition, and the standalone `brulion-cli-rs`
command-line binary. Until cutover, these workflows live alongside the legacy Qt 6.12 release
pipeline (documented in [docs/RELEASE.md](RELEASE.md)).

## Workflow Architecture & Artifacts

Four GitHub Actions workflows form the Tauri/WASM release pipeline:

| Workflow | Role | Triggers | Artifacts Produced |
|---|---|---|---|
| `.github/workflows/tauri-desktop.yml` | Builds desktop installers and portable archives across 4 targets (`linux-x86_64` on `ubuntu-22.04`, `linux-aarch64` on `ubuntu-24.04-arm`, `windows-x86_64` on `windows-2022`, `macos-aarch64` on `macos-15`) | `workflow_call`, `workflow_dispatch`, PRs touching `tauri.conf.json` or the workflow | `brulion-tauri-linux-x86_64` (`.deb`, `.AppImage`, `.rpm`), `brulion-tauri-linux-aarch64` (`.deb`, `.AppImage`, `.rpm`), `brulion-tauri-windows-x86_64` (NSIS `.exe`, MSI `.msi`, `brulion-<ver>-windows-x86_64-tauri.zip`), `brulion-tauri-macos-aarch64` (`.dmg`) |
| `.github/workflows/tauri-android.yml` | Builds signed Android APK (universal 4-ABI or `aarch64`) + optional `.aab` via `scripts/tauri-android-build.sh`, then runs `brulion-android` Kotlin unit tests and Android lint | `workflow_call`, `workflow_dispatch`, PRs touching Android packaging/plugin files | `brulion-tauri-android` (`brulion-<ver>-tauri.apk`, optional `brulion-<ver>-tauri.aab`); outputs `version`, `signing` (`release` or `throwaway`), `artifact` |
| `.github/workflows/wasm-pages.yml` | Builds the Rust+WASM browser edition (`src-wasm/` + `wasm-bindgen` + `web/` Vite) via `scripts/wasm-web-pack.sh`, verifies it with a Node 22 ESM smoke test, and optionally deploys `site/` to GitHub Pages | `workflow_call`, `workflow_dispatch`, PRs touching WASM/bundler files | `brulion-wasm-web` (`brulion-web-wasm-<ver>.zip` and unpacked `site/`) |
| `.github/workflows/tauri-release.yml` | Unified release orchestrator: runs `preflight`, builds desktop + Android + WASM + standalone `brulion-cli-rs` (4 targets) + source tarball & Web Clipper, aggregates all release assets with `SHA256SUMS.txt`, and publishes the GitHub Release | `workflow_dispatch`, PRs touching release scripts/workflow/docs (`preflight` only) | `brulion-cli-<target>` (`brulion-cli-<ver>-<target>.tar.gz`/`.zip`), `brulion-tauri-source` (`brulion-<ver>-source.tar.gz`, `brulion-clipper-<ver>-chrome.zip`, `brulion-clipper-<ver>-firefox.xpi`), `brulion-tauri-release-bundle` (all release files + `SHA256SUMS.txt`, excluding unpacked WASM `site/`) |

### Orchestrator Modes (`tauri-release.yml`)

- **Dry-run (default, `publish=false`):** runs every platform build and uploads the complete
  combined asset bundle as the `brulion-tauri-release-bundle` workflow artifact without creating or
  modifying any GitHub Release.
  ```sh
  gh workflow run tauri-release.yml --ref main \
    -f publish=false \
    -f deploy_pages=false \
    -f desktop_targets=all \
    -f android_universal=true \
    -f android_aab=false
  ```
- **Publish (`publish=true`):** requires `tag=vX.Y.Z` (or `vX.Y.Z-rc.N`) matching the canonical
  version synchronized across all manifests. Creates or reuses a draft GitHub Release from
  `.github/release-notes.md`, uploads all assets and `SHA256SUMS.txt`, appends a bilingual warning
  if Android used a throwaway signing key, and publishes (`draft=false`).

## Cross-Manifest Version Synchronization

`scripts/sync-versions.py` (stdlib-only Python 3) keeps a single canonical SemVer (`X.Y.Z`)
synchronized across all **7 manifests and 4 lockfiles** (11 files total):

| # | Manifest | Paired Lockfile | Tracked Version Field(s) |
|---|---|---|---|
| 1 | `CMakeLists.txt` | — | `project(Brulion ... VERSION X.Y.Z)` |
| 2 | `nix/package.nix` | — | first `version = "X.Y.Z";` |
| 3 | `rust/Cargo.toml` | `rust/Cargo.lock` | `[workspace.package].version` + local `brulion-*` packages (without `source =`) |
| 4 | `src-tauri/Cargo.toml` | `src-tauri/Cargo.lock` | `[package].version` + local `brulion` / `brulion-*` packages (`tauri-plugin-brulion-android` stays `0.1.0`) |
| 5 | `src-tauri/tauri.conf.json` | — | top-level `"version"` |
| 6 | `src-wasm/Cargo.toml` | `src-wasm/Cargo.lock` | `[package].version` + local `brulion-wasm` / `brulion-*` packages |
| 7 | `web/package.json` | `web/package-lock.json` | top-level `"version"` and `packages[""].version` |

Common commands:

```sh
python3 scripts/sync-versions.py --check         # verify all 11 files match (exit 0 = synced)
python3 scripts/sync-versions.py --set 0.39.0    # update all 11 files cleanly in place
python3 scripts/sync-versions.py --from-cmake    # align all other files to CMakeLists.txt
python3 scripts/sync-versions.py --list-files    # print all 11 managed relative paths
```

`scripts/release.sh` integrates `scripts/sync-versions.py` automatically whenever it is present on
`main`:

- `--dry-run` checks whether any of the 11 managed files differ from the target release version on
  `main` without modifying the working tree.
- A real run calls `python3 scripts/sync-versions.py --set "$release"`, stages and commits all
  managed files alongside any updated Fastlane changelogs in `"Release vX.Y.Z"`, and restores every
  managed file cleanly via its `undo()` trap if any subsequent step fails.

```sh
scripts/release.sh --dry-run patch   # preview version bump, changelogs, and checks
scripts/release.sh patch             # commit version bump on main, fast-forward release, tag
```

## Local Build & Verification Commands

### Web Frontend (`web/`)

```sh
cd web
npm ci
npm run check   # TypeScript typecheck + oxlint + Vitest suite
npm run build   # production Vite bundle into web/dist/
```

### Desktop Tauri v2 (`src-tauri/`)

Prerequisites: Rust toolchain from `src-tauri/rust-toolchain.toml` (`scripts/rust-setup.sh`),
Node.js 22, and platform WebView/bundler dependencies (on Ubuntu/Debian: `libwebkit2gtk-4.1-dev`,
`libsoup-3.0-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `libssl-dev`, `patchelf`,
`file`, `xdg-utils`).

```sh
cargo metadata --manifest-path src-tauri/Cargo.toml --format-version 1 --locked > /dev/null
npm --prefix web ci

# Linux (.deb, .AppImage, .rpm) — NO_STRIP=true avoids linuxdeploy stripping issues on newer glibc
NO_STRIP=true APPIMAGE_EXTRACT_AND_RUN=1 \
  node web/node_modules/@tauri-apps/cli/tauri.js build \
    --ci --ignore-version-mismatches --bundles deb,appimage,rpm -- --locked

# Windows (NSIS + MSI)
node web/node_modules/@tauri-apps/cli/tauri.js build \
  --ci --ignore-version-mismatches --bundles nsis,msi -- --locked

# macOS (.dmg)
node web/node_modules/@tauri-apps/cli/tauri.js build \
  --ci --ignore-version-mismatches --bundles dmg -- --locked
```

### Android Tauri v2 APK / AAB & Kotlin Plugin Tests

Prerequisites: JDK 17+, Android SDK (`ANDROID_HOME`), Android NDK `27.2.12479018` (`NDK_HOME`),
Node.js 22, Python 3, and Android Rust targets (`scripts/rust-setup.sh aarch64-linux-android ...`).

```sh
# Fast single-ABI APK (aarch64 only):
BRULION_ANDROID_TARGETS=aarch64 bash scripts/tauri-android-build.sh

# Full universal 4-ABI APK + Google Play AAB:
BRULION_ANDROID_AAB=1 bash scripts/tauri-android-build.sh

# Run brulion-android Kotlin unit tests and Android lint (after android init/build):
(cd src-tauri/gen/android && \
  ./gradlew --no-daemon :tauri-plugin-brulion-android:testDebugUnitTest :tauri-plugin-brulion-android:lintDebug)
```

Outputs land in `dist-android-tauri/brulion-<version>-tauri.apk` (and `.aab` when enabled),
verified with `apksigner verify --print-certs`.

### Browser WASM Bundle & Node 22 Smoke Test

Prerequisites: `wasm32-unknown-unknown` target (`scripts/rust-setup.sh wasm32-unknown-unknown`),
`wasm-bindgen` CLI matching `src-wasm/Cargo.lock`, Node.js 22, Python 3 (optional `wasm-opt`).

```sh
# Check pinned wasm-bindgen version:
WBG_VER=$(bash scripts/wasm-web-pack.sh --print-wasm-bindgen-version)
cargo install --locked wasm-bindgen-cli --version "$WBG_VER"

# Build and pack static site + deterministic zip:
BRULION_BASE=/ bash scripts/wasm-web-pack.sh
# Outputs: dist-wasm-web/site/ and dist-wasm-web/brulion-web-wasm-<version>.zip

# Node 22 ESM smoke test against the staged WASM module:
node --input-type=module -e '
  import assert from "node:assert/strict";
  import { readFileSync } from "node:fs";
  import { resolve } from "node:path";
  import { pathToFileURL } from "node:url";

  const mod = await import(pathToFileURL(resolve("dist-wasm-web/site/wasm/brulion_wasm.js")).href);
  const wasm = await WebAssembly.compile(readFileSync(resolve("dist-wasm-web/site/wasm/brulion_wasm_bg.wasm")));
  mod.initSync({ module: wasm });
  const shell = new mod.WasmAppShell("en");
  const boot = JSON.parse(shell.rpc("app.bootstrap", "{}"));
  assert.equal(boot.platform, "web");
  const snap = shell.export_snapshot();
  shell.import_snapshot(snap);
  shell.dispose();
  console.log("WASM smoke OK:", boot.platform, boot.vaultPath);
'
```

### Standalone `brulion-cli-rs`

```sh
cargo metadata --manifest-path rust/Cargo.toml --format-version 1 --locked > /dev/null
cargo build --manifest-path rust/Cargo.toml --locked --release --package brulion-cli --bin brulion-cli-rs
./rust/target/release/brulion-cli-rs --version
```

## Android Signing Secrets Precedence

`scripts/tauri-android-build.sh` (invoked by `tauri-android.yml`) resolves Android release signing
credentials in strict precedence order:

1. **`PLAY_UPLOAD_KEYSTORE_*`** *(only when `BRULION_ANDROID_PLAY=1` / workflow input `play: true`)*:
   - `PLAY_UPLOAD_KEYSTORE_BASE64` (or local `PLAY_UPLOAD_KEYSTORE_PATH` / `PLAY_UPLOAD_KEYSTORE_FILE`)
   - `PLAY_UPLOAD_KEYSTORE_STORE_PASS`
   - `PLAY_UPLOAD_KEYSTORE_ALIAS`
   - `PLAY_UPLOAD_KEYSTORE_KEY_PASS` *(optional; defaults to store password)*
2. **`ANDROID_KEYSTORE_*`** *(primary Tauri Android release keystore)*:
   - `ANDROID_KEYSTORE_BASE64` (or local `ANDROID_KEYSTORE_FILE`)
   - `ANDROID_KEYSTORE_PASSWORD`
   - `ANDROID_KEY_ALIAS`
   - `ANDROID_KEY_PASSWORD` *(optional; defaults to store password)*
3. **`QT_ANDROID_KEYSTORE_*`** *(automatic fallback to existing repository release keystore so
   Tauri APKs upgrade existing Qt installs seamlessly)*:
   - `QT_ANDROID_KEYSTORE_BASE64` (or local `QT_ANDROID_KEYSTORE_PATH` / `QT_ANDROID_KEYSTORE_FILE`)
   - `QT_ANDROID_KEYSTORE_STORE_PASS`
   - `QT_ANDROID_KEYSTORE_ALIAS`
   - `QT_ANDROID_KEYSTORE_KEY_PASS` *(optional; defaults to store password)*
4. **Local reuse / throwaway fallback:** if none of the above environment variables are set, an
   existing `src-tauri/gen/android/keystore.properties` is reused; otherwise a random throwaway
   PKCS12 keystore (`brulion-throwaway.jks`, alias `brulion-throwaway`) is generated. In that case
   `tauri-android.yml` outputs `signing=throwaway`, logs a warning in the job summary, and
   `tauri-release.yml` appends a bilingual English/Polish warning banner to the GitHub Release notes
   noting that the APK cannot update installs signed with a different key.

Use `scripts/android-new-keystore.sh` to create and back up a release or Play upload keystore.

## Cutover Plan: Legacy Qt `release.yml` → `tauri-release.yml`

Until the first Tauri v2 release is tagged, `v*` tag pushes still trigger legacy
`.github/workflows/release.yml`, while `.github/workflows/tauri-release.yml` runs on-demand via
`workflow_dispatch`. Follow these steps when cutting over:

1. **Run a full dry-run on `main`:**
   ```sh
   python3 scripts/sync-versions.py --check
   gh workflow run tauri-release.yml --ref main \
     -f publish=false -f deploy_pages=false \
     -f desktop_targets=all -f android_universal=true -f android_aab=true
   ```
   Download `brulion-tauri-release-bundle`, verify `sha256sum -c SHA256SUMS.txt`, and smoke-test
   the `.deb`/`.AppImage`/`.rpm`, Windows `.exe`/`.msi`/`.zip`, macOS `.dmg`, Android `.apk`,
   browser WASM `.zip`, and `brulion-cli-*` archives.
2. **Verify Android upgrade key continuity:** confirm `apksigner verify --print-certs` on
   `brulion-<ver>-tauri.apk` reports the exact same SHA-256 certificate digest as the previous
   published Qt APK (automatic when `QT_ANDROID_KEYSTORE_*` or the same keystore in
   `ANDROID_KEYSTORE_*` is configured), and test installing the Tauri APK directly over the
   previous release on a device without uninstalling.
3. **Update `.github/release-notes.md`:** update the English and Polish download tables and
   installation notes to reference the Tauri v2 desktop installers (`.deb`, `.AppImage`, `.rpm`,
   `.exe`, `.msi`, `.dmg`), `brulion-{{FILE_VERSION}}-tauri.apk`, `brulion-web-wasm-{{FILE_VERSION}}.zip`,
   and `brulion-cli-{{FILE_VERSION}}-<target>.*` archives, plus changelog entries in
   `src/app/shell/guide/{en/Changelog.md,pl/Lista zmian.md,de/Änderungsprotokoll.md}`.
4. **Move the `v*` tag trigger:**
   - Remove `on.push.tags: ['v*']` from `.github/workflows/release.yml` (keeping it manual-only or
     archiving legacy Qt workflows `release.yml`, `appimage.yml`, `windows.yml`, `android.yml`,
     `wasm.yml`).
   - Optionally add `on.push.tags: ['v*']` (with the `handoff` job onto `main` so Cargo caches stay
     warm on `main`) to `.github/workflows/tauri-release.yml`, or trigger `tauri-release.yml` via
     `workflow_dispatch` with `publish=true` immediately after tagging.
   - Update `.github/workflows/fdroid.yml` (if keeping the self-hosted F-Droid repository on GitHub
     Pages) to pull `brulion-<ver>-tauri.apk` and `brulion-web-wasm-<ver>.zip`, or let
     `wasm-pages.yml` (`deploy_pages=true`) own GitHub Pages directly.
5. **Tag and publish the first Tauri v2 release:**
   ```sh
   git switch main && git pull --ff-only
   scripts/release.sh --dry-run <X.Y.Z>
   scripts/release.sh <X.Y.Z> --push
   # If triggering manually instead of via tag push:
   gh workflow run tauri-release.yml --ref main \
     -f tag=v<X.Y.Z> -f publish=true -f deploy_pages=true
   ```
6. **Post-publish verification:** verify the published GitHub Release assets and `SHA256SUMS.txt`,
   confirm the live GitHub Pages WASM app boots cleanly, and update downstream packaging manifests
   (`scripts/store-manifests.py`, `packaging/STORES.md`) as needed.
