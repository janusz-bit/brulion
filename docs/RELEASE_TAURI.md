# CI, Packaging & Releases (Tauri v2, Browser WASM & `brulion-cli`)

This guide describes Brulion's CI workflows, release packaging pipeline, branching/versioning model,
and signing setup for the pure-Rust + Tauri v2 desktop and Android shells, the standalone
Rust+WASM browser edition, and the standalone pure-Rust `brulion-cli` (`brulion-cli-rs`) binary.
Every build in GitHub Actions can be repeated locally with the scripts under `scripts/`.

Following the `v0.39.0`–`v0.39.1` cutover and Phase 10 removal of all C++/Qt/CMake/Emscripten code,
`.github/workflows/tauri-release.yml` is the **sole release workflow** for `v*` tags.

## Workflow Architecture & Artifacts

### Release Pipeline Workflows

Six GitHub Actions workflows form the release pipeline:

| Workflow | Role | Triggers | Artifacts Produced |
|---|---|---|---|
| `.github/workflows/tauri-desktop.yml` | Builds desktop installers and portable archives across 4 targets (`linux-x86_64` on `ubuntu-22.04`, `linux-aarch64` on `ubuntu-24.04-arm`, `windows-x86_64` on `windows-2022`, `macos-aarch64` on `macos-15`); the Windows portable `.zip` carries the bundled Hunspell dictionaries (`dictionaries/` beside `brulion.exe`), and every package is checked for them with `scripts/check-desktop-dictionaries.py` before upload | `workflow_call`, `workflow_dispatch`, PRs touching `src-tauri/tauri.conf.json`, the bundled dictionaries (`src-tauri/resources/dictionaries/**`), `scripts/check-desktop-dictionaries.py`, `tests/scripts/tst_check_desktop_dictionaries.py` (which its `plan` job runs on PRs), or the workflow | `brulion-tauri-linux-x86_64` (`.deb`, `.AppImage`, `.rpm`), `brulion-tauri-linux-aarch64` (`.deb`, `.AppImage`, `.rpm`), `brulion-tauri-windows-x86_64` (NSIS `.exe`, MSI `.msi`, `brulion-<ver>-windows-x86_64-tauri.zip`), `brulion-tauri-macos-aarch64` (`.dmg`) |
| `.github/workflows/tauri-android.yml` | Builds signed per-ABI Android APKs (`arm64-v8a` + `armeabi-v7a`, or `arm64-v8a` on PRs) with compressed `.so` + optional universal 4-ABI `.aab` via `scripts/tauri-android-build.sh` in parallel (`prepare` → per-ABI `rust` matrix with dependency-keyed pruned Cargo caches → Gradle `apk` packaging, `brulion-android` Kotlin unit tests, and Android lint); also builds the `x86_64` E2E APK when `e2e: true` | `workflow_call`, `workflow_dispatch`, PRs touching Android packaging/plugin files | `brulion-tauri-android` (`brulion-<ver>-arm64-v8a.apk`, `brulion-<ver>-armeabi-v7a.apk`, optional `brulion-<ver>-tauri.aab`) or `brulion-tauri-android-e2e`; outputs `version`, `signing` (`release` or `throwaway`), `artifact` |
| `.github/workflows/native-release.yml` | Builds side-by-side platform-native UI packages over the Blood `v0.0.30` engine + audited Rust FFI across Linux GTK4, macOS SwiftUI, Windows WinUI 3, and Android Jetpack Compose (`docs/NATIVE-UI.md`) | `workflow_call` from `tauri-release.yml`, `workflow_dispatch`, PRs touching native packagers or workflow | `brulion-native-linux-x86_64` (`.deb`, `.tar.gz`), `brulion-native-macos-aarch64` (`.dmg`, `.tar.gz`), `brulion-native-windows-x86_64` (`.zip`), `brulion-native-android-arm64-v8a` (`.apk`) |
| `.github/workflows/wasm-pages.yml` | Builds the relocatable (`BRULION_BASE=./`) Rust+WASM browser edition (`src-wasm/` + `wasm-bindgen` + `web/` Vite) via `scripts/wasm-web-pack.sh` so the same bundle works at `/`, any subpath, and GitHub Pages `app/`; verifies it with a Node 22 ESM smoke test. Its `deploy` input is only for a site without the F-Droid repository (see [GitHub Pages](#github-pages-download-page-f-droid-repository-browser-edition)) | `workflow_call`, `workflow_dispatch`, PRs touching WASM/bundler files | `brulion-wasm-web` (`brulion-web-wasm-<ver>.zip` and unpacked `site/`) |
| `.github/workflows/fdroid.yml` | The only workflow that deploys GitHub Pages: `scripts/fdroid-repo.sh` builds the download page, Brulion's own F-Droid repository (`repo/`, the last three releases' `arm64-v8a` and `armeabi-v7a` APKs with per-ABI `versionCode`s — `arm64-v8a` only for releases ≤ `0.48.0`), the browser edition (`app/`, the newest release's `brulion-web-wasm-<ver>.zip` unpacked) and `privacy.html` from the **published** releases, and deploys them together | `workflow_call` from `tauri-release.yml` after publishing, `workflow_dispatch`, pushes to `main` touching the site's sources; PRs touching them run `tests/scripts/tst_fdroid_repo.sh` only | the `github-pages` deployment |
| `.github/workflows/tauri-release.yml` | Unified release orchestrator: hands `v*` tag pushes over to `main` for warm caches (`handoff`), runs `preflight` (version sync, `builtin/SOURCE_SHA256`, `release.sh` syntax, workflow YAML, `tst_pages_workflows.py`, plus `tst_sync_versions.py`, `tst_release.sh`, and `release.sh --dry-run` on PRs), builds desktop + Android + native shells + WASM + standalone `brulion-cli-rs` (4 targets) + source tarball & Web Clipper, aggregates all release assets with `SHA256SUMS.txt`, publishes the GitHub Release, and then calls `fdroid.yml` to rebuild GitHub Pages | `push` of `v*` tags (`handoff` → `workflow_dispatch`), `workflow_dispatch`, PRs touching `.github/release-notes.md`, release scripts, `builtin/SOURCE_SHA256`, release/Pages tests, workflows (`tauri-release.yml`, `native-release.yml`, `fdroid.yml`, `wasm-pages.yml`, and `rust.yml` / `tauri-desktop.yml`, whose dictionary guards `tst_pages_workflows.py` checks), or `docs/RELEASE_TAURI.md` (`preflight` only) | `brulion-cli-<target>` (`brulion-cli-<ver>-<target>.tar.gz`/`.zip`), `brulion-tauri-source` (`brulion-<ver>-source.tar.gz`, `brulion-clipper-<ver>-chrome.zip`, `brulion-clipper-<ver>-firefox.xpi`), `brulion-tauri-release-bundle` (all release files + `SHA256SUMS.txt`, excluding unpacked WASM `site/`) |

### Continuous Integration Workflows

All other workflows under `.github/workflows/` verify code, packages, metadata, and real running apps on pushes, pull requests, schedules, or `workflow_dispatch`:

| Workflow | What it checks |
|---|---|
| `.github/workflows/rust.yml` | `rust/` workspace (`Cargo.lock`, `rustfmt`, `clippy -D warnings`, `cargo test`, `cargo-deny` checking `advisories licenses bans sources` via `rust/deny.toml`, `scripts/rust-bridge-check.py` + `tests/scripts/tst_rust_bridge_check.py`, generated RPC TypeScript freshness) |
| `.github/workflows/web.yml` | `web/` frontend (`tsc --noEmit`, `oxlint --deny-warnings`, `vitest run`, Vite production build) |
| `.github/workflows/tauri.yml` | `src-tauri/` + `web/dist` (Linux `brulion` binary, workspace tests, `cargo-deny` checking `advisories licenses bans sources` via `../rust/deny.toml`, `e2e` feature Clippy/tests, Android `aarch64-linux-android` Clippy & `libbrulion_lib.so`) |
| `.github/workflows/desktop-e2e.yml` | Real Tauri desktop app on Linux (Xvfb), macOS, and Windows driven by `tests/desktop/` ([docs/TAURI.md](TAURI.md#desktop-end-to-end-tests)) |
| `.github/workflows/wasm-shell.yml` | `src-wasm/` (`Cargo.lock`, `rustfmt`, `cargo-deny` checking `advisories licenses bans sources` via `../rust/deny.toml`, native Clippy/tests, `wasm32-unknown-unknown` Clippy & cdylib) |
| `.github/workflows/plugins.yml` | `plugins/` WASM workspace (`Cargo.lock`, `rustfmt`, `cargo-deny` checking `advisories licenses bans sources` via `../rust/deny.toml`, native + `wasm32` Clippy/tests/builds, built-in `.wasm` + `SOURCE_SHA256` freshness, and `tests/scripts/tst_build_wasm_plugins.sh`) |
| `.github/workflows/web-e2e.yml` | Headless Chromium Playwright E2E suite (`tests/web/wasm-app.e2e.mjs`, Desktop + Mobile) against the built Rust+WASM bundle ([docs/WASM.md](WASM.md#headless-chromium-playwright-e2e-suite)) |
| `.github/workflows/clipper.yml` | Web Clipper browser extension (`clipper/` unit tests, `tests/scripts/tst_clipper_pack.sh`, and Chromium E2E with `brulion-cli` in English, Polish, and German via `scripts/web-test.sh --clipper`) |
| `.github/workflows/android-e2e.yml` | Real Tauri Android app on an API 34 `x86_64` emulator (`tests/android/` over adb + CDP; nightly, `workflow_dispatch`, PRs labelled `e2e-android`; [docs/TAURI.md](TAURI.md#android-end-to-end-tests)) |
| `.github/workflows/fastlane-metadata.yml` | `scripts/check-fastlane-metadata.sh`, `tests/scripts/tst_check_fastlane_metadata.sh` against `fastlane/metadata/android/`, and `tests/scripts/tst_android_new_keystore.sh` (`scripts/android-new-keystore.sh` + store doc links/paths) |
| `.github/workflows/nix-rust.yml` | Nix `pre-commit` (`nixfmt`, `statix`, `deadnix`, `gitleaks`), `nix flake check --no-build` (evaluating `.#brulion`, `.#brulion-gtk4` / `.#brulion-native`, `.#blood-toolchain`, `.#brulion-cli`), `.#blood-toolchain`, `.#brulion-cli`, `.#brulion`, and `.#checks.x86_64-linux.nixos-module` (including `programs.brulion.package = pkgs.brulion-gtk4`); the KVM NixOS VM tests `.#checks.x86_64-linux.{web-vm,acp-vm}` (also nightly) |
| `.github/workflows/blood.yml` | Blood `v0.0.30` workspace checks/lint/tests, C11 ABI (`libbrulion_blood`), Blood WASM plugins, hybrid Rust FFI bridge, and all four native UI shell test suites |
| `.github/workflows/publish-e2e.yml` | Password-protected published pages (`tests/web/publish.e2e.mjs`) in headless Chromium and Firefox against a freshly built `brulion-cli` |
| `.github/workflows/script-tests.yml` | Fast zero-build checks (`tst_ci_coverage.py`, `tst_agent_skills.py`, `tst_docs_integrity.py`, `tst_extensions_manifest.py`, `tst_design_tokens.py`, `tst_ipc_parity.py`, `tst_mobile_qa_manifest.py`, `tst_obsidian_checklist.py`, `tst_recursion_audit.py`, `tst_blood_host_parity.py`, Android unit tests, and app-control scene tests) |
| `.github/workflows/integration-sync.yml` | Real Radicale (CalDAV) and two-instance Syncthing conflict integration tests (`scripts/caldav-radicale-test.sh`, `scripts/syncthing-conflict-test.sh`) |

`ubuntu-24.04-arm` runners (used for Linux `aarch64` desktop packages and `brulion-cli`) are free for
public repositories.

### Orchestrator Modes (`tauri-release.yml`)

- **Tag push (`v*`, automatic via `handoff`):** pushing a `v*` tag runs only the lightweight
  `handoff` job, which checks whether `main` points to the tagged commit (`GITHUB_SHA`) and
  dispatches `tauri-release.yml` via `workflow_dispatch` on `main` (so Cargo and npm caches stay
  warm on `main`) or on the tag itself otherwise, with `publish=true`, `deploy_pages=true` for
  stable releases (`false` for pre-releases containing `-`), `desktop_targets=all`,
  `android_universal=true`, and `android_aab=true`. All other jobs skip `push` events; the
  dispatched run shares the `tauri-release-<tag>` concurrency group and starts once `handoff` ends.

- **Pull request preflight (`pull_request`, `preflight` job only):** runs on PRs touching
  `.github/release-notes.md`, `scripts/sync-versions.py`, `scripts/release.sh`,
  `scripts/build-wasm-plugins.sh`, `rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256`,
  `tests/scripts/tst_sync_versions.py`, `tests/scripts/tst_release.sh`,
  `.github/workflows/tauri-release.yml`, `.github/workflows/fdroid.yml`,
  `.github/workflows/wasm-pages.yml`, `tests/scripts/tst_pages_workflows.py`, or
  `docs/RELEASE_TAURI.md`. Every non-push `preflight`
  run checks `python3 scripts/sync-versions.py --check`, `sha256sum -c --quiet
  rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256` (so stale built-in WASM plugins fail
  before any release job builds), `bash -n scripts/release.sh`, YAML syntax of the six release
  workflows, and `python3 tests/scripts/tst_pages_workflows.py`; pull requests additionally run
  `python3 tests/scripts/tst_sync_versions.py`, `bash tests/scripts/tst_release.sh`, and
  `scripts/release.sh <version> --dry-run`.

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

### Caches: Why a Release Runs on `main`

GitHub Actions caches are capped at 10 GB per repository, and a workflow run only sees caches scoped
to its own ref and `main`. Building directly on a tag saves compiler caches under that tag — invisible
to future runs — while evicting `main`'s caches and forcing cold rebuilds. To prevent that:

- Pushing a `vX.Y.Z` tag triggers only `handoff`, which dispatches `tauri-release.yml` on `main`
  whenever `main` points to the tagged commit (as `scripts/release.sh --push` leaves it), or on the
  tag itself if `main` has moved on.
- Cargo caches in `tauri-android.yml`, `tauri-desktop.yml`, `wasm-pages.yml`, and `tauri-release.yml`
  are saved only by `main` runs or cold runs (`cache-matched-key == ''`), while branch and PR runs
  restore `main`'s cache without polluting or evicting it.
- In `tauri-android.yml`, Cargo cache keys hash external dependencies (`scripts/tauri-android-helpers.py deps-hash`)
  rather than local workspace versions, and local `brulion*` build outputs are pruned before saving,
  so routine version bumps reuse warm dependency caches.

### GitHub Pages: Download Page, F-Droid Repository, Browser Edition

`https://<owner>.github.io/<repo>/` is one site with four parts, and a Pages deployment replaces
the whole site, so exactly one workflow deploys it — `.github/workflows/fdroid.yml`:

| Path | What | Built from |
|---|---|---|
| `index.html` | download page: the newest stable release's files with sizes, a button for the visitor's system (Android, Linux, Windows, macOS), **Open in the browser**, how to add the F-Droid repository (QR code, fingerprint); English with a Polish section | `packaging/fdroid-repo/index.html` filled in by `scripts/fdroid-repo.sh` from `gh release view` |
| `repo/` | Brulion's own F-Droid repository (`index-v2.json` + `entry.jar`, `index-v1.jar`, `index.png`), the `brulion-<ver>-arm64-v8a.apk` and `brulion-<ver>-armeabi-v7a.apk` of the last three stable releases (`arm64-v8a` only for releases ≤ `0.48.0`) | `fdroid update` over the releases' own APKs, signed with the repository key (`FDROID_*` secrets) |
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
  `scripts/fdroid-repo.sh`, `scripts/tauri-android-helpers.py`, `scripts/markdown-page.py`,
  `docs/PRIVACY.md`, `fastlane/metadata/android/`, `assets/logo.svg`, `.github/workflows/fdroid.yml`)
  rebuilds the whole site from the published releases; a `"Release v…"` commit is skipped because
  its release is not published yet. By hand: `gh workflow run fdroid.yml`.
- **`wasm-pages.yml` never deploys this site.** `tauri-release.yml` and `web-e2e.yml` call it with
  `deploy: false`. Its `deploy` input (manual runs) puts the bare WASM site at the Pages **root**
  and is meant for a site without the F-Droid repository (a fork without `FDROID_*` secrets): the
  deploy job first asks the live site for `repo/entry.jar` and fails when it is there (or when it
  cannot tell), so a manual run cannot wipe the repository.
- All Pages deployments share the concurrency group `pages` (one at a time, a running one finishes).
- `tests/scripts/tst_pages_workflows.py` (run by `preflight`, also for PRs touching `fdroid.yml` or
  `wasm-pages.yml`) asserts all of the above; `tests/scripts/tst_fdroid_repo.sh` (run by
  `fdroid.yml` for PRs) tests the site builder, including a real `fdroid update` on fixture APKs.

## One-Time Repository Setup

1. **GitHub Pages:** Settings → Pages → Build and deployment → Source: **GitHub Actions**.
   Settings → Environments → `github-pages` → *Deployment branches and tags*: allow branch `main`
   and tag pattern `v*` (a release that is not `main`'s head runs on its tag; via CLI:
   `gh api -X POST repos/janusz-bit/brulion/environments/github-pages/deployment-branch-policies -f name='v*' -f type=tag`).
   Generate the F-Droid repository index signing key with `scripts/fdroid-new-keystore.sh` and set
   the secrets `FDROID_KEYSTORE_BASE64`, `FDROID_KEYSTORE_PASS`, and `FDROID_KEY_ALIAS`
   ([docs/ANDROID.md](ANDROID.md#brulions-own-f-droid-repository)), then run the first deployment:
   `gh workflow run fdroid.yml`.
2. **Android release signing key:** run `scripts/android-new-keystore.sh` to create a PKCS12
   keystore outside the repository and configure either `ANDROID_KEYSTORE_*` or
   `QT_ANDROID_KEYSTORE_*` repository secrets (see
   [Android Signing Secrets Precedence](#android-signing-secrets-precedence)). **Back up the
   keystore file and password:** Android requires every update to carry the same signature.
3. **Google Play upload key (optional; [docs/GOOGLE_PLAY.md](GOOGLE_PLAY.md)):** run
   `scripts/android-new-keystore.sh --play` to create a separate upload key and set
   `PLAY_UPLOAD_KEYSTORE_BASE64`, `PLAY_UPLOAD_KEYSTORE_STORE_PASS`,
   `PLAY_UPLOAD_KEYSTORE_KEY_PASS`, and `PLAY_UPLOAD_KEYSTORE_ALIAS`. CI never uploads AABs to
   Google Play automatically; upload manually in Play Console.

## Branching, Release Notes & Cross-Manifest Version Synchronization

### Branching Model & `scripts/release.sh`

Every commit lands on `main`: development, `.github/release-notes.md`, the documentation changelogs,
and the `"Release vX.Y.Z"` version commit. The `release` branch contains **only commits of `main`**
— no commits of its own and no merge commits (`git rev-list main..release` is always empty).
Releasing fast-forwards `release` onto `main`'s `"Release vX.Y.Z"` commit and creates an annotated
tag `vX.Y.Z` on that exact commit (`main` stays checked out so working-tree timestamps are
untouched). Never commit directly on `release`; fixes go on `main` followed by a new patch release.

Before tagging, update:

1. **`.github/release-notes.md`** — concise **English-only** GitHub Release description with
   exactly five parts in order: the one-line intro (`**Brulion {{VERSION}}** — …`),
   `**What's new in {{VERSION}}**` covering **only this release** (no cumulative `From version …`
   history paragraph and no generic `**Highlights**` list), the `| Platform | Download |` table,
   `**Installation**`, and `SHA-256 checksums`. Do not add `<details>` Polish or German sections;
   `tauri-release.yml` expands `{{VERSION}}`, `{{FILE_VERSION}}`, `{{TAG}}`, `{{REPO}}`, and
   `{{PAGES_URL}}` and passes `generate_release_notes=true` so GitHub appends `## What's Changed`
   and `**Full Changelog**` automatically.
2. **In-app Changelog pages** — prepend a `## X.Y.Z — <date>` section to
   `docs/guide/en/Changelog.md`, `docs/guide/pl/Lista zmian.md`, and
   `docs/guide/de/Änderungsprotokoll.md` (wrap live syntax examples like `` `⏰ …` ``, `` `#tag` ``,
   and `` `- [ ]` `` in backticks because these are live notes).

Common `scripts/release.sh` invocations:

```sh
scripts/release.sh --dry-run patch     # preview version bump, changelogs, and checks (works on any branch)
scripts/release.sh patch --push        # commit version bump on main, fast-forward release, tag, atomic push
scripts/release.sh minor --push        # bump minor version and push
scripts/release.sh 0.49.0-rc.1         # pre-release tag (manifests keep 0.49.0; no --push)
scripts/release.sh 0.49.0              # final release after -rc (no extra version commit if unchanged)
```

What a real run of `scripts/release.sh` does (on `main` with a clean working tree):

1. **Pre-flight checks:** fetches `main` and `release` from `origin` (without tags) and refuses if
   `main` is behind `origin/main`, if local and remote `release` diverged, if `release` has commits
   not on `main`, if `release` is checked out in another worktree, if the tag already exists, if
   `patch`/`minor`/`major` is used while the current version only has `-rc` pre-releases, or if
   `major >= 210` / `minor >= 1000` / `patch >= 1000` (Android `versionCode` limit). Warns if
   `.github/release-notes.md` or the documentation changelogs have not been updated.
2. **Version sync, built-in WASM plugins & Fastlane changelogs:**
   - Runs `python3 scripts/sync-versions.py --set X.Y.Z` across all 14 managed files (8 manifests,
     5 lockfiles, and the F-Droid recipe; table below).
   - Rebuilds the built-in WebAssembly plugins via `scripts/build-wasm-plugins.sh` (needs Cargo with
     `wasm32-unknown-unknown`, e.g. `nix develop`) and stages the updated `.wasm` artifacts and
     `rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256` so `brulion-wasm-plugins`'s
     `builtin_freshness` test passes for the release commit.
   - Generates `fastlane/metadata/android/<locale>/changelogs/<versionCode>.txt` (≤ 500 characters,
     under the universal `versionCode` = `(major·1000000 + minor·1000 + patch)·10`, e.g.
     `480010.txt` for `0.48.1`; releases ≤ `0.48.0` kept names without the ABI digit such as
     `48000.txt`) from `.github/release-notes.md`: reads the English **What's new in …** bullets
     (or a locale's own **Nowości w …** / **Neu in …** section if present) and writes them under
     each locale's localized heading (`What's new in`, `Nowości w`, `Neu in`) and link to the full
     release notes.
   - Commits the updated files on `main` as `"Release vX.Y.Z"`.
3. **Fast-forward `release` & tag:** moves `release` to `main`'s HEAD and creates annotated tag
   `vX.Y.Z`.
4. **Atomic push:** with `--push`, runs `git push --atomic origin main release refs/tags/vX.Y.Z`
   (without `--push`, prints the push and undo commands). On any failure, its `undo()` trap restores
   all managed files, Fastlane changelogs, `release`, and the tag cleanly. Use `--yes` to skip the
   confirmation prompt.

### Cross-Manifest Version Synchronization (`scripts/sync-versions.py`)

`scripts/sync-versions.py` (stdlib-only Python 3) keeps a single canonical SemVer (`X.Y.Z`)
synchronized across all **8 manifests, 5 lockfiles, and 1 F-Droid recipe** (14 files total), with
`rust/Cargo.toml` (`[workspace.package].version`) as the canonical source of truth:

| # | Manifest / Recipe | Paired Lockfile | Tracked Field(s) |
|---|---|---|---|
| 1 | `rust/Cargo.toml` *(canonical)* | `rust/Cargo.lock` | `[workspace.package].version` + local `brulion*` packages (without `source =`) |
| 2 | `src-tauri/Cargo.toml` | `src-tauri/Cargo.lock` | `[package].version` + local `brulion` / `brulion-*` packages (`tauri-plugin-brulion-android` stays `0.1.0`) |
| 3 | `src-tauri/tauri.conf.json` | — | top-level `"version"` |
| 4 | `src-wasm/Cargo.toml` | `src-wasm/Cargo.lock` | `[package].version` + local `brulion-wasm` / `brulion-*` packages |
| 5 | `plugins/Cargo.toml` | `plugins/Cargo.lock` | `[workspace.package].version` + workspace members inheriting `version.workspace = true` |
| 6 | `web/package.json` | `web/package-lock.json` | top-level `"version"` and `packages[""].version` |
| 7 | `blood/packages/brulion_cabi/package.blood` | — | `version:` field of `brulion_cabi` |
| 8 | `blood/packages/brulion_cabi/tokens.blood` | — | `BRULION_CABI_VERSION` constant |
| 9 | `packaging/fdroid/io.github.januszbit.brulion.yml` | — | latest `Builds` entry (`versionName`, `versionCode`, `commit`), `CurrentVersion` / `CurrentVersionCode`, plus prebuild Rust toolchain (matching `src-tauri/rust-toolchain.toml`) and Android SDK platform/build-tools (matching `src-tauri/plugins/brulion-android/android/build.gradle.kts`) |

Nix packages read their versions automatically from `src-tauri/tauri.conf.json`
(`nix/packages/tauri.nix`) and `rust/Cargo.toml` (`nix/packages/cli-rs.nix` and
`nix/packages/native-gtk4.nix`, exported as `.#brulion-gtk4` / `.#brulion-native` alongside the
default Tauri v2 `.#brulion`), and `nix/packages/tauri-npm-deps.nix` normalizes the root version
in `web/package-lock.json` to `"0.0.0"`, so routine version bumps require no manual Nix edits.

Common commands:

```sh
python3 scripts/sync-versions.py --check         # verify all 14 files match (exit 0 = synced)
python3 scripts/sync-versions.py --set 0.48.1    # update all 14 files cleanly in place
python3 scripts/sync-versions.py --from-cargo    # align all other files to rust/Cargo.toml
python3 scripts/sync-versions.py --list-files    # print all 14 managed relative paths
```

Note: because `rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256` hashes `plugins/Cargo.toml`
and `plugins/Cargo.lock`, running `--set` outside `scripts/release.sh` must be followed by
`scripts/build-wasm-plugins.sh` (which `scripts/release.sh` runs automatically).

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
and Android 15/16 devices. Each ABI package receives its own `versionCode` =
`(major·1000000 + minor·1000 + patch)·10 + abi_digit` (`0` for the universal `.aab` and multi-ABI
`-tauri.apk`, `1` for `armeabi-v7a`, `2` for `arm64-v8a`, `3` for `x86`, `4` for `x86_64`; releases
≤ `0.48.0` used `major·1000000 + minor·1000 + patch`), written by `scripts/tauri-android-helpers.py`
(`write-metadata` / `patch-version-codes`) and checked against each built APK's manifest during the
`package` stage. See [docs/ANDROID.md](ANDROID.md#building-the-apk--aab) for full details.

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

### Checking Scripts & Workflows Locally

```sh
nix shell nixpkgs#actionlint nixpkgs#shellcheck -c actionlint
nix shell nixpkgs#shellcheck -c shellcheck scripts/*.sh tests/scripts/*.sh
python3 tests/scripts/tst_sync_versions.py
python3 tests/scripts/tst_pages_workflows.py .
python3 tests/scripts/tst_check_desktop_dictionaries.py .
python3 tests/scripts/tst_rust_bridge_check.py .
bash tests/scripts/tst_release.sh
bash tests/scripts/tst_check_fastlane_metadata.sh
bash tests/scripts/tst_android_new_keystore.sh
bash tests/scripts/tst_fdroid_repo.sh
bash tests/scripts/tst_markdown_page.sh
bash tests/scripts/tst_tauri_android_helpers.sh
bash tests/scripts/tst_tauri_android_signing.sh
bash tests/scripts/tst_clipper_pack.sh
bash tests/scripts/tst_store_manifests.sh scripts/store-manifests.py
bash tests/scripts/tst_ux_bench.sh
# Rebuilds built-in WASM plugins twice in isolated checkouts (requires nix develop + crates.io):
bash tests/scripts/tst_build_wasm_plugins.sh
```

`tests/scripts/tst_pages_workflows.py` needs PyYAML (`nix shell nixpkgs#python3Packages.pyyaml`); it
also checks that `rust.yml` and `tauri-desktop.yml` guard the bundled Hunspell dictionaries.
`tests/scripts/tst_check_desktop_dictionaries.py` is stdlib-only: it tests
`scripts/check-desktop-dictionaries.py` against synthetic `.deb`, `.rpm`, `.AppImage`, `.dmg`, NSIS
`.exe`, `.msi` and Windows portable `.zip` fixtures. The checker itself runs on built packages:

```sh
python3 scripts/check-desktop-dictionaries.py --dir dist-desktop --platform linux \
  --source-dir src-tauri/resources/dictionaries
python3 scripts/check-desktop-dictionaries.py --source-dir src-tauri/resources/dictionaries \
  dist-desktop/brulion-<ver>-windows-x86_64-tauri.zip
```

It requires `en_US`, `pl_PL` and `de_DE` `.aff`/`.dic` files and their licence notices beside the
binary in every package (Windows: `dictionaries/` beside `brulion.exe`, the portable `.zip`
included), non-empty and, with `--source-dir`, of the same sizes as the sources.

On constrained ARM hosts (such as a Raspberry Pi), `shellcheck` can spin at 100% CPU: pin it to one
core with a timeout (`taskset -c 1 timeout 60 shellcheck …`), and run `actionlint -shellcheck=`.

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
   Tauri APKs upgrade existing installs seamlessly)*:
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
QML, CMake, and Emscripten code along with the legacy Qt workflows.
`.github/workflows/tauri-release.yml` is now the **sole release workflow** for `v*` tags.

What is in place:

- **Automatic tag trigger (`tauri-release.yml`):** pushing a `v*` tag runs `handoff`, which
  dispatches `tauri-release.yml` on `main` (when the tag points to `main`'s HEAD, keeping Cargo and
  npm caches warm) or on the tag itself, with `publish=true`, `deploy_pages=true` on stable tags
  (`false` on pre-releases), `desktop_targets=all`, `android_universal=true`, and
  `android_aab=true`. `preflight` skips `push` events (`if: github.event_name != 'push'`) and all
  build/publish jobs stay gated on `workflow_dispatch`, so tag pushes never duplicate runs.
- **Release notes & multilingual changelogs:** `.github/release-notes.md` (concise English-only:
  intro, `**What's new in {{VERSION}}**`, download table, `**Installation**`, `SHA-256 checksums`;
  GitHub appends `## What's Changed` and `**Full Changelog**`) and trilingual in-app changelogs
  `docs/guide/{en/Changelog.md,pl/Lista zmian.md,de/Änderungsprotokoll.md}` reference the Tauri v2
  desktop packages (`.AppImage`, `.deb`, `.rpm`, NSIS `.exe`, `.msi`, portable `.zip`, `.dmg`),
  `brulion-{{FILE_VERSION}}-arm64-v8a.apk` / `-armeabi-v7a.apk` / `-tauri.aab` (plus the F-Droid
  repository at `{{PAGES_URL}}`), `brulion-web-wasm-{{FILE_VERSION}}.zip` (plus the live browser
  edition at `{{PAGES_URL}}app/`), and `brulion-cli-{{FILE_VERSION}}-<target>.*` archives.
- **GitHub Pages after publishing:** the `fdroid` job rebuilds the download page, the F-Droid
  repository and `app/` from the published release
  ([GitHub Pages](#github-pages-download-page-f-droid-repository-browser-edition)).
- **In-app update check:** desktop and Android builds query GitHub's `releases/latest`
  (`brulion-appupdate`, `app_check_update` in `src-tauri/src/platform_desktop.rs`), ignoring drafts
  and `-rc` pre-releases so users are notified only once a stable `vX.Y.Z` release is published.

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
   To recover from a failed job, use **Re-run failed jobs** on the run (the draft release is
   reused). To publish manually for an existing tag, run from `main` while the tag is still
   `main`'s head, or select the tag itself under *Use workflow from → Tags*:
   ```sh
   gh workflow run tauri-release.yml --ref main \
     -f tag=v<X.Y.Z> -f publish=true -f deploy_pages=true \
     -f desktop_targets=all -f android_universal=true -f android_aab=true
   ```
4. **Post-publish verification:** verify the published GitHub Release assets and `SHA256SUMS.txt`,
   check that the run's `fdroid` job deployed GitHub Pages — the download page offers the new
   version, `<pages>/app/` boots the new WASM app, and `<pages>/repo/index-v2.json` lists the new
   `versionCode`s — and update downstream store manifests
   (`scripts/store-manifests.py --version X.Y.Z --sums SHA256SUMS.txt`, `packaging/STORES.md`) as
   needed.
