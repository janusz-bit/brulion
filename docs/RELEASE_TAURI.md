# Tauri v2, Browser WASM & `brulion-cli-rs` Release Packaging

This guide describes Brulion's release packaging pipeline for the pure-Rust/Tauri v2 desktop and
Android shells, the standalone Rust+WASM browser edition, and the standalone pure-Rust
`brulion-cli-rs` command-line binary. Following the `v0.39.0`–`v0.39.1` cutover and Phase 10
removal of all C++/Qt/CMake code (including the legacy Qt 6.12 `release.yml` workflow),
`.github/workflows/tauri-release.yml` is the **sole release workflow** for `v*` tags.

## Workflow Architecture & Artifacts

Five GitHub Actions workflows form the Tauri/WASM release pipeline:

| Workflow | Role | Triggers | Artifacts Produced |
|---|---|---|---|
| `.github/workflows/tauri-desktop.yml` | Builds desktop installers and portable archives across 4 targets (`linux-x86_64` on `ubuntu-22.04`, `linux-aarch64` on `ubuntu-24.04-arm`, `windows-x86_64` on `windows-2022`, `macos-aarch64` on `macos-15`) | `workflow_call`, `workflow_dispatch`, PRs touching `tauri.conf.json` or the workflow | `brulion-tauri-linux-x86_64` (`.deb`, `.AppImage`, `.rpm`), `brulion-tauri-linux-aarch64` (`.deb`, `.AppImage`, `.rpm`), `brulion-tauri-windows-x86_64` (NSIS `.exe`, MSI `.msi`, `brulion-<ver>-windows-x86_64-tauri.zip`), `brulion-tauri-macos-aarch64` (`.dmg`) |
| `.github/workflows/tauri-android.yml` | Builds signed per-ABI Android APKs (`arm64-v8a` + `armeabi-v7a`, or `arm64-v8a` on PRs) with compressed `.so` + optional universal 4-ABI `.aab` via `scripts/tauri-android-build.sh` in parallel (`prepare` → per-ABI `rust` matrix with dependency-keyed pruned Cargo caches → Gradle `apk` packaging, `brulion-android` Kotlin unit tests, and Android lint) | `workflow_call`, `workflow_dispatch`, PRs touching Android packaging/plugin files | `brulion-tauri-android` (`brulion-<ver>-arm64-v8a.apk`, `brulion-<ver>-armeabi-v7a.apk`, optional `brulion-<ver>-tauri.aab`); outputs `version`, `signing` (`release` or `throwaway`), `artifact` |
| `.github/workflows/wasm-pages.yml` | Builds the relocatable (`BRULION_BASE=./`) Rust+WASM browser edition (`src-wasm/` + `wasm-bindgen` + `web/` Vite) via `scripts/wasm-web-pack.sh` so the same bundle works at `/`, any subpath, and GitHub Pages `app/`; verifies it with a Node 22 ESM smoke test. Its `deploy` input is only for a site without the F-Droid repository (see [GitHub Pages](#github-pages-download-page-f-droid-repository-browser-edition)) | `workflow_call`, `workflow_dispatch`, PRs touching WASM/bundler files | `brulion-wasm-web` (`brulion-web-wasm-<ver>.zip` and unpacked `site/`) |
| `.github/workflows/fdroid.yml` | The only workflow that deploys GitHub Pages: `scripts/fdroid-repo.sh` builds the download page, Brulion's own F-Droid repository (`repo/`, the last three releases' `arm64-v8a` APKs), the browser edition (`app/`, the newest release's `brulion-web-wasm-<ver>.zip` unpacked) and `privacy.html` from the **published** releases, and deploys them together | `workflow_call` from `tauri-release.yml` after publishing, `workflow_dispatch`, pushes to `main` touching the site's sources; PRs touching them run its tests only | the `github-pages` deployment |
| `.github/workflows/tauri-release.yml` | Unified release orchestrator: hands `v*` tag pushes over to `main` for warm caches (`handoff`), runs `preflight`, builds desktop + Android + WASM + standalone `brulion-cli-rs` (4 targets) + source tarball & Web Clipper, aggregates all release assets with `SHA256SUMS.txt`, publishes the GitHub Release, and then calls `fdroid.yml` to rebuild GitHub Pages | `push` of `v*` tags (`handoff` → `workflow_dispatch`), `workflow_dispatch`, PRs touching release scripts/workflows/docs (`preflight` only) | `brulion-cli-<target>` (`brulion-cli-<ver>-<target>.tar.gz`/`.zip`), `brulion-tauri-source` (`brulion-<ver>-source.tar.gz`, `brulion-clipper-<ver>-chrome.zip`, `brulion-clipper-<ver>-firefox.xpi`), `brulion-tauri-release-bundle` (all release files + `SHA256SUMS.txt`, excluding unpacked WASM `site/`) |

### Orchestrator Modes (`tauri-release.yml`)

- **Tag push (`v*`, automatic via `handoff`):** pushing a `v*` tag runs only the lightweight
  `handoff` job, which checks whether `main` points to the tagged commit (`GITHUB_SHA`) and
  dispatches `tauri-release.yml` via `workflow_dispatch` on `main` (so Cargo and npm caches stay
  warm on `main`) or on the tag itself otherwise, with `publish=true`, `deploy_pages=true` for
  stable releases (`false` for pre-releases containing `-`), `desktop_targets=all`,
  `android_universal=true`, and `android_aab=true`. All other jobs skip `push` events; the
  dispatched run shares the `tauri-release-<tag>` concurrency group and starts once `handoff` ends.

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
  if Android used a throwaway signing key, and publishes (`draft=false`). With `deploy_pages=true`
  the `fdroid` job then rebuilds GitHub Pages (below).

### GitHub Pages: download page, F-Droid repository, browser edition

`https://<owner>.github.io/<repo>/` is one site with four parts, and a Pages deployment replaces
the whole site, so exactly one workflow deploys it — `.github/workflows/fdroid.yml`:

| Path | What | Built from |
|---|---|---|
| `index.html` | download page: the newest stable release's files with sizes, a button for the visitor's system (Android, Linux, Windows, macOS), **Open in the browser**, how to add the F-Droid repository (QR code, fingerprint); English with a Polish section | `packaging/fdroid-repo/index.html` filled in by `scripts/fdroid-repo.sh` from `gh release view` |
| `repo/` | Brulion's own F-Droid repository (`index-v2.json` + `entry.jar`, `index-v1.jar`, `index.png`), the `brulion-<ver>-arm64-v8a.apk` of the last three stable releases | `fdroid update` over the releases' own APKs, signed with the repository key (`FDROID_*` secrets) |
| `app/` | the browser edition (Rust+WASM PWA) of the newest stable release | that release's `brulion-web-wasm-<ver>.zip`, unpacked |
| `privacy.html` | the privacy policy (the address Google Play and the app link) | `docs/PRIVACY.md` via `scripts/markdown-page.py` |

How the workflows are coordinated:

- **A release** (`tauri-release.yml`): the `wasm` job builds the bundle with `deploy: false` —
  always, whatever `deploy_pages` says. After `publish` succeeds, the `fdroid` job calls
  `fdroid.yml` (`release: true`, the release's `tag`, `secrets: inherit`) when all of these hold:
  `publish == true`, `deploy_pages == true`, the tag is not a pre-release (no `-`), and
  `needs.android.outputs.signing != 'throwaway'`. `fdroid.yml` then downloads the just-published
  assets, so `app/` and `repo/` are exactly the release's files. A pre-release or a throwaway-key
  build leaves the site as it was (the job summary says so). If the `fdroid` job fails (e.g. missing
  `FDROID_*` secrets), the release stays published and the site unchanged: fix the cause and run
  `gh workflow run fdroid.yml`.
- **Between releases**: a push to `main` that changes the site's sources (`packaging/fdroid-repo/`,
  `scripts/fdroid-repo.sh`, `scripts/markdown-page.py`, `docs/PRIVACY.md`,
  `fastlane/metadata/android/`, `assets/logo.svg`, the workflow) rebuilds the whole site from the
  published releases; the "Release v…" commit is skipped because its release is not published yet.
  By hand: `gh workflow run fdroid.yml`.
- **`wasm-pages.yml` never deploys this site.** `tauri-release.yml` and `web-e2e.yml` call it with
  `deploy: false`. Its `deploy` input (manual runs) puts the bare WASM site at the Pages **root**
  and is meant for a site without the F-Droid repository (a fork without `FDROID_*` secrets): the
  deploy job first asks the live site for `repo/entry.jar` and fails when it is there (or when it
  cannot tell), so a manual run cannot wipe the repository.
- All Pages deployments share the concurrency group `pages` (one at a time, a running one finishes).
- `tests/scripts/tst_pages_workflows.py` (run by `preflight`, also for PRs touching `fdroid.yml` or
  `wasm-pages.yml`) asserts all of the above; `tests/scripts/tst_fdroid_repo.sh` (run by
  `fdroid.yml` for PRs) tests the site builder, including a real `fdroid update` on fixture APKs.

One-time repository setup: Settings → Pages → Build and deployment → Source: **GitHub Actions**;
Settings → Environments → `github-pages` → Deployment branches and tags: `main` and the tag
pattern `v*` (a release that is not `main`'s head runs on its tag); the repository key and its
secrets `FDROID_KEYSTORE_BASE64`, `FDROID_KEYSTORE_PASS`, `FDROID_KEY_ALIAS` from
`scripts/fdroid-new-keystore.sh` (docs/ANDROID.md, "Brulion's own F-Droid repository": why only the
`arm64-v8a` APK is in the repository, the key's backup, local runs).

## Cross-Manifest Version Synchronization

`scripts/sync-versions.py` (stdlib-only Python 3) keeps a single canonical SemVer (`X.Y.Z`)
synchronized across all **5 manifests and 4 lockfiles** (9 files total), with `rust/Cargo.toml`
(`[workspace.package].version`) as the canonical source of truth:

| # | Manifest | Paired Lockfile | Tracked Version Field(s) |
|---|---|---|---|
| 1 | `rust/Cargo.toml` *(canonical)* | `rust/Cargo.lock` | `[workspace.package].version` + local `brulion*` packages (without `source =`) |
| 2 | `src-tauri/Cargo.toml` | `src-tauri/Cargo.lock` | `[package].version` + local `brulion` / `brulion-*` packages (`tauri-plugin-brulion-android` stays `0.1.0`) |
| 3 | `src-tauri/tauri.conf.json` | — | top-level `"version"` |
| 4 | `src-wasm/Cargo.toml` | `src-wasm/Cargo.lock` | `[package].version` + local `brulion-wasm` / `brulion-*` packages |
| 5 | `web/package.json` | `web/package-lock.json` | top-level `"version"` and `packages[""].version` |

Nix packages read their versions automatically from `src-tauri/tauri.conf.json` (`nix/tauri.nix`)
and `rust/Cargo.toml` (`nix/cli-rs.nix`), and `nix/tauri-npm-deps.nix` normalizes the root version
in `web/package-lock.json` to `"0.0.0"`, so routine version bumps require no manual Nix edits.

Common commands:

```sh
python3 scripts/sync-versions.py --check         # verify all 9 files match (exit 0 = synced)
python3 scripts/sync-versions.py --set 0.39.1    # update all 9 files cleanly in place
python3 scripts/sync-versions.py --from-cargo    # align all other files to rust/Cargo.toml
python3 scripts/sync-versions.py --list-files    # print all 9 managed relative paths
```

`scripts/release.sh` reads the canonical version from `rust/Cargo.toml` and integrates
`scripts/sync-versions.py` automatically whenever it is present on `main`:

- `--dry-run` checks whether any of the 9 managed files differ from the target release version on
  `main` without modifying the working tree, and verifies that `.github/release-notes.md` and
  `docs/guide/{en/Changelog.md,pl/Lista zmian.md,de/Änderungsprotokoll.md}` are updated.
- A real run calls `python3 scripts/sync-versions.py --set "$release"`, stages and commits all 9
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

# Per-ABI ARM APKs (arm64-v8a + armeabi-v7a) + universal 4-ABI Google Play AAB:
BRULION_ANDROID_AAB=1 bash scripts/tauri-android-build.sh

# Optional single multi-ABI APK (still DEFLATE-compressed):
BRULION_ANDROID_SPLIT_ABI=0 bash scripts/tauri-android-build.sh

# Run brulion-android Kotlin unit tests and Android lint (after android init/build):
(cd src-tauri/gen/android && \
  ./gradlew --no-daemon :tauri-plugin-brulion-android:testDebugUnitTest :tauri-plugin-brulion-android:lintDebug)
```

Outputs land in `dist-android-tauri/brulion-<version>-<abi>.apk` (and `brulion-<version>-tauri.aab`
when enabled; or `brulion-<version>-tauri.apk` when `BRULION_ANDROID_SPLIT_ABI=0`), verified with
`apksigner verify --print-certs`. `scripts/tauri-android-build.sh` compiles each required Rust
target once directly via Cargo (avoiding duplicate pre-Gradle + Gradle Rust builds) and invokes
Gradle with `-x rustBuild...` so AAB/APK packaging runs with full multi-core parallelism and
CI compiles all ABIs concurrently (`BRULION_ANDROID_STAGE=prepare|rust|package`). Sideloaded APKs
compress `.so` libraries via `useLegacyPackaging = true`, while `.aab` bundles keep uncompressed
page-aligned `.so` libraries (with 16 KB ELF alignment on 64-bit targets) for Google Play delivery
and Android 15/16 devices.

### Browser WASM Bundle & Node 22 Smoke Test

Prerequisites: `wasm32-unknown-unknown` target (`scripts/rust-setup.sh wasm32-unknown-unknown`),
`wasm-bindgen` CLI matching `src-wasm/Cargo.lock`, Node.js 22, Python 3 (optional `wasm-opt`).

```sh
# Check pinned wasm-bindgen version:
WBG_VER=$(bash scripts/wasm-web-pack.sh --print-wasm-bindgen-version)
cargo install --locked wasm-bindgen-cli --version "$WBG_VER"

# Build and pack relocatable static site + deterministic zip (default BRULION_BASE=./ works at '/', any subpath, and GitHub Pages):
BRULION_BASE=./ bash scripts/wasm-web-pack.sh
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

# Full headless Chromium Playwright E2E (Desktop + Mobile; see docs/WASM.md):
scripts/web-test.sh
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

## Release Workflow Status & Checklist

**Cutover is complete and legacy Qt has been removed.** Phase 10 deleted all remaining C++, Qt 6,
QML, CMake, and Emscripten code along with the legacy Qt `release.yml` workflow.
`.github/workflows/tauri-release.yml` is now the **sole release workflow** for `v*` tags.

What is in place:

- **Automatic tag trigger (`tauri-release.yml`):** pushing a `v*` tag runs `handoff`, which
  dispatches `tauri-release.yml` on `main` (when the tag points to `main`'s HEAD, keeping Cargo and
  npm caches warm) or on the tag itself, with `publish=true`, `deploy_pages=true` on stable tags
  (`false` on pre-releases), `desktop_targets=all`, `android_universal=true`, and
  `android_aab=true`. `preflight` skips `push` events (`if: github.event_name != 'push'`) and all
  build/publish jobs stay gated on `workflow_dispatch`, so tag pushes never duplicate runs.
- **Release notes & multilingual changelogs:** `.github/release-notes.md` (EN/PL) and
  `docs/guide/{en/Changelog.md,pl/Lista zmian.md,de/Änderungsprotokoll.md}` reference the Tauri v2
  desktop packages (`.AppImage`, `.deb`, `.rpm`, NSIS `.exe`, `.msi`, portable `.zip`, `.dmg`),
  `brulion-{{FILE_VERSION}}-arm64-v8a.apk` / `-armeabi-v7a.apk` / `-tauri.aab` (plus the F-Droid
  repository at `{{PAGES_URL}}`), `brulion-web-wasm-{{FILE_VERSION}}.zip` (plus the live browser
  edition at `{{PAGES_URL}}app/`), and `brulion-cli-{{FILE_VERSION}}-<target>.*` archives.
- **GitHub Pages after publishing:** the `fdroid` job rebuilds the download page, the F-Droid
  repository and `app/` from the published release ([GitHub Pages](#github-pages-download-page-f-droid-repository-browser-edition)).

### Release Checklist

1. **Optional pre-release dry-run on `main`:**
   ```sh
   python3 scripts/sync-versions.py --check
   gh workflow run tauri-release.yml --ref main \
     -f publish=false -f deploy_pages=false \
     -f desktop_targets=all -f android_universal=true -f android_aab=true
   ```
   Download `brulion-tauri-release-bundle`, verify `sha256sum -c SHA256SUMS.txt`, and smoke-test
   the `.deb`/`.AppImage`/`.rpm`, Windows `.exe`/`.msi`/`.zip`, macOS `.dmg`, Android `.apk`/`.aab`,
   browser WASM `.zip`, and `brulion-cli-*` archives.
2. **Verify Android upgrade key continuity:** confirm `apksigner verify --print-certs` on
   `brulion-<ver>-arm64-v8a.apk` reports the exact same SHA-256 certificate digest as the previous
   published release (automatic when `QT_ANDROID_KEYSTORE_*` or the same keystore in
   `ANDROID_KEYSTORE_*` is configured), and test installing the Tauri APK directly over the
   previous release on a device without uninstalling.
3. **Tag and publish a release:**
   ```sh
   git switch main && git pull --ff-only
   scripts/release.sh --dry-run <X.Y.Z>
   scripts/release.sh <X.Y.Z> --push
   ```
   Pushing the `v<X.Y.Z>` tag triggers `tauri-release.yml` (`handoff` → warm-cache run on `main`).
   To re-run or publish manually instead of via tag push:
   ```sh
   gh workflow run tauri-release.yml --ref main \
     -f tag=v<X.Y.Z> -f publish=true -f deploy_pages=true \
     -f desktop_targets=all -f android_universal=true -f android_aab=true
   ```
4. **Post-publish verification:** verify the published GitHub Release assets and `SHA256SUMS.txt`,
   check that the run's `fdroid` job deployed GitHub Pages — the download page offers the new
   version, `<pages>/app/` boots the new WASM app, and `<pages>/repo/index-v2.json` lists the new
   `versionCode` — and update downstream packaging manifests (`scripts/store-manifests.py`,
   `packaging/STORES.md`) as needed.
