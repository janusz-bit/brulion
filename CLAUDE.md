# Brulion — notes for contributors and coding agents

Offline-first Markdown notes app (Obsidian-style files + Logseq-style block outliner and
journals, calendar, reminders/alarms, calculations, Syncthing/Nextcloud sync) built with a
**100% pure-Rust backend + Tauri v2 + React 19/TypeScript/Vite + WebAssembly** for
NixOS/Linux, Windows, macOS, Android, and the browser.

## Core standards

* This is professional-grade software that needs to be stable, fully-tested, and real-world
  deployable. No hacks, no shortcuts — solid as a rock.
* **No green stubs, fake handlers, or weakened contracts:** Never ship deceptive placeholders
  (fake `{ ok: true }` handlers, no-op endpoints, silent fallback lies such as reporting TLS/HTTPS
  while serving plaintext), and never weaken test assertions, lints, schemas, or permission/security
  checks just to make tests or CI pass. If a capability, platform feature, or invariant cannot be
  genuinely implemented or verified, return an explicit error and document the gap honestly (in the
  relevant doc and `TODO.md`) rather than pretending it works.
* Testing is of the utmost importance — use lots of unit tests.
* **IMPORTANT:** do a code review before committing, and make sure all changes comply with code
  style, production-grade quality standards, and have been properly tested/have unit tests that
  have passed where necessary.
* Brulion needs to be fully controllable by AI agents (keep `brulion-cli`, the MCP server, the
  typed RPC contract, and the live app remote-control surface complete and up to date whenever
  adding or changing capabilities — see `docs/CLI.md`, `docs/TAURI.md`, and
  `.agents/skills/app-control/`).
* **Blood-first rule:** All new code must be written in Blood (`blood/`, `v0.0.30`) unless
  technically impossible or covered by an explicit exception in `.claude/rules/blood.md` (audited
  Rust crypto/TLS TCB, thin UI/OS shell chrome, external native runtimes, build/CI glue).

Read before changing code:

* `docs/SYNTAX.md` — the Markdown dialect (single source of truth for parsing/rendering).
* `docs/THREAT_MODEL.md` — Brulion's Trusted Computing Base (TCB), trust boundaries (untrusted note
  content, desktop/Android vault jail, E2EE & secrets, IPC remote control, MCP/ACP & preview
  isolation, WASM plugin sandbox), assumptions, and known open security hardening items.
* `docs/TAURI.md` — the Tauri v2 desktop and Android shell (`src-tauri/`), native commands, the
  `brulion-android` Kotlin plugin, and the 229-method typed JSON-RPC & `ShellEvent` contract served
  by `brulion-app-shell` (its TypeScript generated from the Rust types).
* `docs/CLI.md` — `brulion-cli`, the MCP server, webhooks, and the live app remote-control
  protocol for scripts and AI agents.
* `docs/WASM.md` — the standalone browser WebAssembly shell (`src-wasm/`, `brulion-wasm`),
  `window.__BRULION_WASM__`, and IndexedDB snapshot persistence.
* `docs/ARCHITECTURE.md` — layers, modules, platform strategy.
* `docs/NATIVE-UI.md` — four platform-native UIs (GTK4, SwiftUI, WinUI 3, Android Compose) over
  `blood/` (`libbrulion_blood`) + audited Rust `brulion-app-host`/`brulion-platform-ffi` &
  `contracts/` (Phases N0–N4 shipped side by side in `v0.58.0`; see `docs/BLOOD-MIGRATION-REPORT.md`).
* `DESIGN.md` (the design system "Nocny 2": tokens, type, layout, components and their states;
  normative for every value), `PRODUCT.md` (who Brulion is for, its principles) and
  `docs/REDESIGN.md` (screens and flows).
* `.claude/rules/design.md` — which component, token and layout band to use, with each rule's test.
* `.claude/rules/blood.md` — the Blood-first rule for all new code, explicit exceptions, and required verification commands.
* `docs/UX-BENCHMARK.md` — the task-based UX benchmark against Obsidian and T3 Code
  (`scripts/ux-bench/run-round.sh`), its rubric, each round's scores and Brulion's ranked gaps.
* `docs/UI-FLOW-SPEC.md` — RFC for fast declarative UI flow specs (`flow-spec.v1`), deterministic
  `brulion-wasm` snapshot resets, frame-level visual diffing, and desktop E2E/scenes acceleration.
* `docs/CODE.md` — Code mode (projects and AI agents' threads, as in T3 Code), with
  `docs/CODE-GIT.md` (git, checkpoints, the Changes panel), `docs/CODE-TERMINAL.md` (the terminal)
  and `docs/CODE-FILES.md` (the project's files: picker, viewer, search, @-mentions).
* `docs/RUST.md` — Rust architecture decisions (R1–R13, P1–P18) and the history of the completed
  migration to Rust (all legacy C++/Qt/QML/CMake/`brulion-bridge` code has been removed).
* `docs/SYNC-ENCRYPTION.md` — end-to-end encrypted sync: formats, keys, decisions.
* `docs/EXTENSIONS.md` — Extension host API (WASM-only after Stage 2): the `brulion` API, extension pages, the
  sandbox. Any change to the `brulion` API goes into `docs/EXTENSIONS.md` and the documentation
  notebook's "Extension API" page in every language (`docs/guide/{en,pl,de}/`).
* `docs/WASM-PLUGINS.md` — WebAssembly plugins (`brulion-wasm-plugins` over pure-Rust `wasmi`):
  compiled built-in plugins (`plugins/{nawyki,silownia,fiszki,asystent}`), guest Rust SDK
  (`plugins/brulion-plugin-sdk`), special-folder Markdown plugin notes (`Plugins/`, `Wtyczki/`,
  `Erweiterungen/`), ABI v1, and `brulion-cli wasm` commands.
* `docs/PLUGIN-KERNEL.md` — RFC for pure-WASM Plugin Kernel (ABI v2), typed UI slots, Blood/Rust hot-compile, and Luau removal.
* `docs/NOTEBOOK-SETTINGS.md` — the notebook's settings in a note and the interface layout as text.
* `docs/RELEASE_TAURI.md` — unified Tauri v2 desktop, Android, browser WASM, and `brulion-cli`
  release packaging, cross-manifest version syncing (`scripts/sync-versions.py`: 6 manifests,
  5 lockfiles, and `packaging/fdroid/io.github.januszbit.brulion.yml` — `rust/`, `src-tauri/`,
  `src-wasm/`, `plugins/`, `web/`, `packaging/fdroid/`; a version commit by `scripts/release.sh`
  also rebuilds the built-in WASM plugins and their `builtin/SOURCE_SHA256`), and signing.
* `TODO.md` — the live, agent-executable engineering backlog worked through by the recurring
  orchestrator loop until `## Backlog` is empty. Read `TODO.md` ("Rules for AI agents") for the
  active mode (sequential vs parallel, full backlog vs bug-fix-only) and ownership rules. During
  active loops, only report verified out-of-scope **P0/P1 defects** (with `**Scope:**`, `file:line`,
  acceptance criteria, and test plan; always respect `docs/DECISIONS.md`) — never edit `TODO.md`
  from a parallel worker PR.
* `docs/MANUAL_CHECKS.md` — physical-device, real-account, code-signing, and store-submission
  checks that cannot be verified by an automated agent loop. Put manual-only checks here instead of
  `TODO.md`.
* `docs/DECISIONS.md` — directions the user has already settled (dropped, paused, chosen). Read it
  before proposing a rewrite, a framework, model training, a distribution channel or any other
  direction; reopen one only when the user does.
* Branch `archive/web-v1` holds an earlier TypeScript/Tauri v2 prototype kept as a historical
  reference.

## Skills

Skills live in `.agents/skills/<name>/` (`.claude/skills/<name>` links there). Load one before the
work it covers:

* When running, driving, checking or screenshotting the app, load `app-control`.
* When doing a desktop QA pass, load `desktop-qa`.
* When doing a mobile QA pass, load `mobile-qa`.
* When adding or changing user-visible text, load `ui-copy` (`docs/UI-COPY.md`).

## Repository layout

* `rust/` — main pure-Rust Cargo workspace (`rust/Cargo.toml`, edition 2024):
  * `rust/crates/brulion-*` — UI-free core crates (Markdown, dates, calc, vault, index, search,
    sync, reminders, encryption, drawing, canvas, WASM extension host types, import/export, publishing,
    Web Clipper, MCP/ACP), application-layer crates (`brulion-app-*`), `brulion-app-shell` (the
    shared 229-method typed JSON-RPC & `ShellEvent` engine), and `brulion-cli` (standalone CLI
    binary `brulion-cli-rs`, installed as `brulion-cli` in Nix and releases).
  * `rust/crates/atrament-*` — superseded GPU UI crates kept in their separate `rust/atrament`
    workspace as a record (`docs/DECISIONS.md`).
* `plugins/` — separate Cargo workspace (`wasm32-unknown-unknown`) containing the guest Rust
  plugin SDK (`plugins/brulion-plugin-sdk`), example plugin (`plugins/example-hello`), and all 4
  built-in WebAssembly plugins (`nawyki`, `silownia`, `fiszki`, `asystent`), compiled and staged
  into `rust/crates/brulion-wasm-plugins/builtin/` via `scripts/build-wasm-plugins.sh`.
* `src-tauri/` — Tauri v2 desktop (Linux, Windows, macOS) and Android shell (own Cargo workspace
  with `plugins/brulion-android` Kotlin plugin), wiring `brulion-app-shell` to `StdFs`, system
  clock, recursive filesystem watcher, asset-protocol scoping, system tray, and Android native
  reminders/alarms. `vendor/wry` is wry with one patch (docs/ANDROID.md "The copy of wry").
* `src-wasm/` — standalone `brulion-wasm` WebAssembly shell (own Cargo workspace), exposing
  `brulion-app-shell` over `MemFs` and `BrowserClock` via `wasm-bindgen`.
* `web/` — thin React 19 + TypeScript + Vite frontend implementing Nocny 2 (`web/src/components`,
  `views`, `shell`, `rpc`, `store`, `styles`, `i18n/{en,pl,de}.ts`), shared across Tauri desktop,
  Android WebView, and the browser WASM bundle.
* `blood/`, `mobile/`, `contracts/` — Blood `v0.0.30` engine, hybrid C11 FFI bridge to audited Rust
  E2EE/TLS (`blood/ffi-bridge/`), generated language-neutral contracts (`contracts/`), and four
  native platform shells (`blood/native-shells/{linux-gtk4,apple-swiftui,windows-winui3}`, `mobile/`).
* `nix/` & `flake.nix` — `flake-parts` + `import-tree ./nix/modules` flake: skeleton
  (`nix/modules/default.nix`), pure NixOS option declarations (`nix/modules/options.nix`) and
  implementations (`nix/modules/impl/{desktop,web,mcp,acp}.nix`: `programs.brulion`,
  `services.brulion-web`, `services.brulion-mcp`, `services.brulion-acp`), packages
  (`nix/packages/`: `.#brulion` / `.#brulion-tauri`, `.#brulion-cli`, `.#brulion-android-sign`),
  pre-commit hooks (`gitleaks`, `nixfmt`, `statix`, `deadnix` via `git-hooks-nix`), and Nix checks
  (`nix/tests/{fake-web-build,module-eval,web-vm,acp-vm}.nix`).
* `scripts/` — build, packaging, and check helpers (`wasm-web-pack.sh`, `tauri-android-build.sh`,
  `web-test.sh`, `desktop-test.sh`, `app-control.sh`, `bench-notebook.py`, `ci-build.sh`, `rust-setup.sh`, `rust-bridge-check.py`, `sync-versions.py`,
  `update-nix-npm-hash.sh`, `release.sh`, `clipper-pack.sh`, `fdroid-repo.sh`).
* `tests/android/` — Android E2E lane: a zero-dependency Node 22 driver (adb + the WebView's Chrome
  DevTools Protocol) and tests of the real Tauri Android app (docs/TAURI.md "Android end-to-end
  tests").
* `tests/desktop/` — desktop E2E: zero-dependency Node 22 tests that start the real Tauri desktop
  app with its own profile and drive it through its remote control, and `brulion-cli app …`
  against it (docs/TAURI.md "Desktop end-to-end tests").
* `tests/web/` — Playwright E2E suites: `wasm-app.e2e.mjs` (Rust WASM web app, Desktop + Mobile
  in headless Chromium), `clipper.e2e.mjs` (Web Clipper + `brulion-cli`), and `publish.e2e.mjs`
  (password-protected published pages).
* `docs/guide/{en,pl,de}/` — in-app documentation notebook in English, Polish, and German.
* `.agents/skills/app-control/` — the skill for coding agents: start the real desktop app aside
  with `scripts/app-control.sh`, drive it with `brulion-cli app …`, take its pictures.
* `.agents/skills/desktop-qa/` — the partially-automated desktop QA skill for coding agents:
  desktop surface plan, kitchen-sink QA vault, 8-profile 2-way pairwise option matrix, live
  `qaCoverage` / `layoutHealth` in `app state`, and `scripts/desktop-qa-sweep.mjs` (also run on
  Linux, macOS, and Windows by `tests/desktop/desktop-qa-sweep.test.mjs`).
* `.agents/skills/mobile-qa/` — the partially-automated mobile QA skill for coding agents:
  canonical surface manifest (`tests/android/mobile-surface-manifest.json`), kitchen-sink QA vault
  seeder, 2-way pairwise option matrix, runtime coverage tracker (`window.__BRULION_QA_COVERAGE__`),
  and automated Android sweep (`scripts/mobile-qa-sweep.mjs`).
* `clipper/` — Web Clipper browser extension (Chromium & Firefox).

## Working with the user

* **Talk to the user in Polish** — replies, questions, summaries, PR comments addressed to them.
  The repository itself stays English (Conventions). Answer questions directly; no tutoring.
* **Done means merged.** Finish a task on its own branch: commit, open a PR, merge it into `main`
  once the checks of the touched area pass, delete the branch. Leave no PR open unless the user
  asked to see it first. A release only when the user asks for one (`docs/RELEASE_TAURI.md`).
* **A choice of look is the user's.** A UI change comes with screenshots of the desktop and the
  phone width, before and after, in the PR. When there is more than one reasonable look, show 2–3
  variants as images first, labelled A/B/C, and build the one picked.
* **One thread, one worktree, one branch, one PR.** Before starting, check open PRs and branches
  for the same area (`gh pr list`) and build on them rather than beside them. Never commit in the
  shared main checkout — other sessions' changes live there — and never use `git stash`: the stash
  list is shared by every worktree.
* **Pausing and resuming.** When the user stops the work or moves it to another machine, commit
  the work in progress, push the branch and write the state into the PR description (done, next,
  open questions), so "kontynuuj" works after a compaction or from another environment.
* **Report without being asked.** In a long task, after each finished step: two lines — what is
  done, what comes next.
* **Clean up after a merge.** Delete worktree build directories (`rust/target`, `src-tauri/target`,
  `src-wasm/target`, `web/dist`, `dist-*`): separate worktree target directories quickly fill disk.

## Before a change is done

"Done means merged" needs these first, and the pull request's description says how each was met.

* **A code review before committing.** Review the full diff against code style, production-grade
  quality standards (no hacks, no shortcuts), and unit/integration test coverage before committing.
* **A test that fails without the change.** Put the old behaviour back once (or break what the
  test checks) and see the new test fail; name in the PR what you checked this way. A test that
  passes either way is no test of the change.
* **The checks of every area touched** ("Commands & verification"). What you did not run is
  listed as "not run" with the reason, never left out.
* **What the running app does is checked in the running app**, not concluded from unit tests:
  `scripts/desktop-test.sh` (the desktop app's own end-to-end tests), a look of your own with the
  app-control skill (`.agents/skills/app-control/`, `scripts/app-control.sh`), and for Android the
  `e2e-android` label, which runs the emulator lane on the pull request.
  A fix of a dead control or of stale state adds, or names, the `tests/desktop` or
  `tests/android` step that exercises it in the real app.
* **A UI change** has its before/after pictures (desktop and phone width) taken from the real app
  with the app-control skill.
* **Generated files are regenerated and committed** with the change: the RPC types
  (`web/src/rpc/protocol.generated.ts`), the `Cargo.lock` of every workspace a dependency reaches
  (`rust/`, `src-tauri/`, `src-wasm/`), `nix/packages/tauri-npm-deps.nix`.
* **Merge the head you checked**, after the pull request's checks passed on that commit
  (`gh pr merge --squash --match-head-commit <sha>`).

## Commands & verification

* **Dev shell**: `nix develop` provides the pinned Rust toolchain (Linux, Android, Windows, and
  `wasm32-unknown-unknown` targets), `cargo-deny`, `nodejs_22`, `pkg-config`, Linux
  Tauri/WebKitGTK libraries, and pre-commit hooks (`gitleaks`, `nixfmt`, `statix`, `deadnix` via
  `git-hooks-nix`). Outside Nix, `scripts/rust-setup.sh [targets…]` installs the pinned Rust
  toolchain via `rustup`.
* **Rust workspace (`rust/`)**:
  * `cargo metadata --format-version 1 --locked > /dev/null` (check `rust/Cargo.lock`; drop
    `--locked` to update it without compiling)
  * `cargo fmt --all --check`
  * `cargo clippy --workspace --all-targets -- -D warnings`
  * `cargo test --workspace`
  * `cargo deny --config deny.toml --workspace check advisories licenses bans sources` (shared policy
    in `rust/deny.toml` across all four workspaces: `rust/`, `src-tauri/`, `src-wasm/`, `plugins/`,
    with `yanked = "deny"` and `CDLA-Permissive-2.0` allowed for `webpki-roots`)
  * `python3 scripts/rust-bridge-check.py .` (verifies `#![forbid(unsafe_code)]` and
    `[lints] workspace = true` on all `rust/crates/brulion-*` crates)
* **RPC contract types**: `(cd rust && cargo run -q -p brulion-rpc-tsgen)` regenerates
  `web/src/rpc/protocol.generated.ts` from `brulion-app-shell`'s Rust types after any change to an
  RPC payload, `ShellEvent` or the method table (`src/methods.rs`); never edit the file by hand.
  CI fails when it is stale (docs/TAURI.md, "The RPC contract").
* **Web frontend (`web/`)**:
  * `npm --prefix web ci`
  * `npm --prefix web run check` (`tsc --noEmit` + `oxlint --deny-warnings src` + `vitest run`)
  * `npm --prefix web run build` (production Vite bundle into `web/dist/`)
  * `npm --prefix web run dev` (local Vite dev server on port 1420)
  * Whenever `web/package-lock.json` changes, refresh `nix/packages/tauri-npm-deps.nix` with
    `scripts/update-nix-npm-hash.sh`.
* **Tauri v2 desktop & Android (`src-tauri/`)**:
  * `(cd src-tauri && cargo fmt --all --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked --workspace && cargo deny --config ../rust/deny.toml --workspace --locked check advisories licenses bans sources)`
  * Linux desktop binary: `npm --prefix web run build` then
    `(cd src-tauri && cargo build --locked --bin brulion --features tauri/custom-protocol)` (or
    `npm --prefix web run tauri -- dev` / `build`).
  * Android APK / AAB: `scripts/tauri-android-build.sh` (see `docs/RELEASE_TAURI.md`).
  * Desktop E2E of the built binary: `scripts/desktop-test.sh` (Linux: on Xvfb with a session bus
    of its own, both in `nix develop`; `--tcp` for a build with the `e2e` feature; see
    docs/TAURI.md "Desktop end-to-end tests").
  * The app to look at and drive: `scripts/app-control.sh up [--size 412x915]`, then
    `scripts/app-control.sh cli app …` and `shot <file.png>`, `down` (its own profile, notebook and
    display; the app-control skill has the recipes).
* **Browser WebAssembly (`src-wasm/`) & Playwright E2E (`tests/web/`)**:
  * `(cd src-wasm && cargo fmt --all --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked && cargo deny --config ../rust/deny.toml --workspace --locked check advisories licenses bans sources)`
  * `(cd src-wasm && cargo clippy --locked --target wasm32-unknown-unknown --lib -- -D warnings && cargo build --locked --target wasm32-unknown-unknown --lib)`
  * Full static site & zip archive: `scripts/wasm-web-pack.sh` → `dist-wasm-web/site/` and
    `dist-wasm-web/brulion-web-wasm-<version>.zip`.
  * Headless Chromium E2E (Desktop + Mobile): `scripts/web-test.sh` (add `--install` on first run;
    `--clipper` and `--publish` test the Web Clipper and encrypted publishing against `brulion-cli`).
* **Nix (`flake.nix`, `nix/`)**:
  * Lint / hooks: `nix fmt` / `nix build -L --no-link .#checks.x86_64-linux.pre-commit` (`nixfmt`,
    `statix`, `deadnix`, `gitleaks`)
  * Flake evaluation: `nix flake check -L --no-build`
  * Packages: `nix build .#brulion` (Tauri v2 desktop app), `nix build .#brulion-cli` (CLI)
  * Module check: `nix build -L .#checks.x86_64-linux.nixos-module`
  * NixOS VM tests (x86_64 KVM): `nix build -L .#checks.x86_64-linux.web-vm` and
    `nix build -L .#checks.x86_64-linux.acp-vm` (`services.brulion-acp`)

## Resource limits on constrained dev machines (important)

The Raspberry Pi 4 dev machine (aarch64, 3.7 GB RAM) has crashed from memory exhaustion before.
**Never run heavy local Rust, Tauri, WASM, Android, or Nix builds on a constrained host.** Stick to
lightweight non-compiling checks locally (`nixfmt --check`, `cargo fmt`, `cargo metadata`,
`bash -n`, `node --check`, `npm --prefix web run typecheck`, `oxlint`) and let GitHub Actions (or
a full x86_64 workstation) run compilations and test suites.

## CI workflows (`.github/workflows/`)

* `rust.yml` — `rust/` workspace (`Cargo.lock`, `rustfmt`, `clippy -D warnings`, `cargo test`,
  `cargo-deny` checking `advisories licenses bans sources` via `rust/deny.toml`,
  `scripts/rust-bridge-check.py`, `tests/scripts/tst_rust_bridge_check.py`).
* `web.yml` — `web/` frontend (`typecheck`, `oxlint`, `vitest`, Vite `build`).
* `tauri.yml` — `src-tauri/` + `web/dist` (Linux `brulion` binary, workspace tests, `cargo-deny`
  checking `advisories licenses bans sources` via `../rust/deny.toml`, the `e2e` feature's Clippy &
  tests, Android `aarch64-linux-android` `libbrulion_lib.so` & Clippy).
* `desktop-e2e.yml` — the real desktop app on Linux (Xvfb), macOS and Windows: builds the binary
  with `web/dist` and runs `tests/desktop/` against it through the remote control (Windows: the
  `e2e` feature's loopback port). Linux also publishes the build (`brulion-desktop-linux-{x86_64,aarch64}`),
  its sweep pictures and the `app-control.sh scenes` pictures for UI pull requests (`up --pr N`).
* `wasm-shell.yml` — `src-wasm/` (`cargo-deny` checking `advisories licenses bans sources` via
  `../rust/deny.toml`, native Clippy & tests, `wasm32-unknown-unknown` Clippy & cdylib).
* `plugins.yml` — the `plugins/` workspace (`Cargo.lock`, `rustfmt`, `cargo-deny` checking
  `advisories licenses bans sources` via `../rust/deny.toml`, native and `wasm32-unknown-unknown`
  `clippy -D warnings`, `cargo test`, release `wasm32` builds of the built-in plugins),
  reproducibility (`tests/scripts/tst_build_wasm_plugins.sh`), and the freshness of the committed
  `.wasm` blobs and `builtin/SOURCE_SHA256` against `plugins/**`
  (`cargo test -p brulion-wasm-plugins --test builtin_freshness`).
* `fastlane-metadata.yml` — Android store metadata in `fastlane/metadata/android/` (syntax check,
  `scripts/check-fastlane-metadata.sh`, `tests/scripts/tst_check_fastlane_metadata.sh`) and
  Android keystore/store-doc checks (`scripts/android-new-keystore.sh`,
  `tests/scripts/tst_android_new_keystore.sh`).
* `wasm-pages.yml` — `scripts/wasm-web-pack.sh` and a Node 22 WASM runtime smoke test (its `deploy`
  input is refused on a Pages site that holds the F-Droid repository).
* `fdroid.yml` — the only deployer of GitHub Pages: `scripts/fdroid-repo.sh` builds the download
  page, Brulion's own F-Droid repository (`repo/`), the browser edition (`app/`) and `privacy.html`
  from the published releases (called by `tauri-release.yml` after publishing, on pushes to `main`
  touching the site's sources, by hand); for PRs it runs `tests/scripts/tst_fdroid_repo.sh`
  (docs/RELEASE_TAURI.md "GitHub Pages", docs/ANDROID.md "Brulion's own F-Droid repository").
* `web-e2e.yml` — headless Chromium Playwright E2E suite (Desktop + Mobile) against the built
  Rust+WASM bundle.
* `clipper.yml` — the Web Clipper (`clipper/`): its unit tests (`node --test clipper/test/*.test.mjs`),
  packaging script tests (`tests/scripts/tst_clipper_pack.sh`), and the extension in Chromium with
  `brulion-cli` as its host, in English, Polish and German (`scripts/web-test.sh --clipper`).
* `android-e2e.yml` — the real Android app on an API 34 x86_64 emulator: `tauri-android.yml` with
  `e2e: true` builds the WebView-debuggable APK, `tests/android/` drives it over adb + CDP (nightly,
  `workflow_dispatch`, PRs labelled `e2e-android`).
* `publish-e2e.yml` — password-protected published pages (`tests/web/publish.e2e.mjs` via
  `scripts/web-test.sh --publish`) in headless Chromium and Firefox against a freshly built
  `brulion-cli` (PRs and pushes to `main` touching `brulion-publish`, `brulion-crypto`,
  `brulion-cli`, the `rust/` workspace files or the test's harness).
* `script-tests.yml` — quick tests with no build: `tests/scripts/tst_ci_coverage.py` (every
  `tests/**/*.{test,e2e}.mjs` and `tests/scripts/tst_*` suite is run by some workflow; starts on any
  workflow or suite change), `tests/scripts/tst_markdown_page.sh` (`scripts/markdown-page.py`),
  `tests/scripts/tst_store_manifests.sh` (`scripts/store-manifests.py`),
  `tests/scripts/tst_mobile_qa_manifest.py` (keeps `tests/android/mobile-surface-manifest.json` in
  1:1 sync with `DestinationKind`, `SettingsSectionId`, and `AppShell.tsx` overlays),
  `tests/scripts/tst_agent_skills.py` (the skills' frontmatter, links, commands and paths), and the Android
  E2E helpers' unit tests (`node --test tests/android/unit/*.test.mjs`) on every PR touching
  `tests/android/**`.
* `nix-rust.yml` — `pre-commit` (`nixfmt`, `statix`, `deadnix`, `gitleaks`),
  `nix flake check --no-build`, `.#brulion-cli`, `.#checks.x86_64-linux.brulion`, and
  `.#checks.x86_64-linux.nixos-module`; its `nixos-vm` job (also nightly) runs the NixOS VM tests
  `.#checks.x86_64-linux.web-vm` and `.#checks.x86_64-linux.acp-vm` under KVM.
* `blood.yml` & `native-release.yml` — Blood `v0.0.30` backend/bridge tests, four native UI shells
  (GTK4, SwiftUI, WinUI 3, Android Compose), and side-by-side native release packages.
* `tauri-desktop.yml`, `tauri-android.yml`, `tauri-release.yml` — multi-platform desktop packages
  (Linux `.AppImage`/`.deb`/`.rpm`, Windows NSIS/MSI/ZIP, macOS `.dmg`, verified with
  `tests/scripts/tst_check_desktop_dictionaries.py`), Android APK/AAB (with
  `tests/scripts/tst_tauri_android_helpers.sh` and `tests/scripts/tst_tauri_android_signing.sh`),
  and unified release publishing (`tauri-release.yml`'s `preflight` checks `scripts/sync-versions.py --check`,
  `sha256sum -c --quiet rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256`, `bash -n scripts/release.sh`,
  workflow YAML syntax, and `tests/scripts/tst_pages_workflows.py`, plus on PRs touching
  `.github/release-notes.md`/release scripts/tests/workflows/`builtin/SOURCE_SHA256`/`docs/RELEASE_TAURI.md`:
  `tests/scripts/tst_sync_versions.py`, `tests/scripts/tst_release.sh`, and
  `scripts/release.sh <ver> --dry-run`).

## Conventions

* **Rust**: Edition 2024, clean `cargo clippy -- -D warnings` and `cargo fmt`. Every core/app crate
  under `rust/crates/brulion-*` enforces `#![forbid(unsafe_code)]` and `[lints] workspace = true`
  (verified by `scripts/rust-bridge-check.py`, R11). Shared dependency versions live in
  `rust/Cargo.toml`'s `[workspace.dependencies]`, and all four active Cargo workspaces (`rust/`,
  `src-tauri/`, `src-wasm/`, `plugins/`) must pass `rust/deny.toml` (`advisories`, `licenses`
  including `CDLA-Permissive-2.0` for `webpki-roots`, `bans`, `sources`; R13). Text is UTF-8 and
  positions are byte offsets.
* **Web / React / TypeScript (`web/`)**: Keep `web/` a thin UI layer following `DESIGN.md`
  ("Nocny 2" tokens `--brulion-*`). Put domain/vault/parser/sync logic in Rust (`rust/crates/`) and
  expose it via `brulion-app-shell` (the generated `web/src/rpc/protocol.generated.ts`, re-exported
  by `web/src/rpc/protocol.ts`). Keep `npm --prefix web run check`
  warning-free.
* **Tests**: Unit and integration tests in Rust (`cargo test`), React/RPC tests in `web/` (Vitest),
  Playwright E2E in `tests/web/` (the WASM build), and E2E of the real apps in `tests/desktop/`
  and `tests/android/`. Include Polish text with diacritics (`ąćęłńóśźż`), edge cases, and
  malformed input.
* **Dates**: Reminders are local wall-clock time (`jiff::civil` / `DateSpec`); never convert
  reminders through UTC.
* **Content edits**: Pure functions (content in → content out) preserving line endings and
  untouched bytes byte-for-byte.
* **Security**: Notes come from untrusted sources (imports, sync). Escape rendered note content —
  never inject raw unsanitized note HTML. Calculations and Dataview queries use our own parsers (no
  script engine `eval` on note content).
* **Languages & i18n**: English is the project's main language: code, comments, identifiers, docs
  (`docs/`, `TODO.md`), release notes, store/F-Droid texts, and the default UI. Polish is the second
  user-facing language and German is the third: keep `web/src/i18n/{en,pl,de}.ts`, Rust `tr!`
  strings (`brulion-tr`), `docs/guide/{en,pl,de}/`, `README.md` (English + Polish), and
  `fastlane/metadata/android/` in sync when adding user-visible text. Polish stays as data: parser
  keywords, examples, and test text.
* **Release notes (`.github/release-notes.md`)**: Keep GitHub Release notes **concise and
  English-only**, with exactly five parts in order:
  1. One-line intro (`**Brulion {{VERSION}}** — …`),
  2. `**What's new in {{VERSION}}**` with bullets covering **only this release** (never add a
     cumulative `From version …` history paragraph and never include a generic `**Highlights**`
     feature list),
  3. The `| Platform | Download |` table,
  4. `**Installation**`,
  5. `SHA-256 checksums: \`SHA256SUMS.txt\` (\`sha256sum -c SHA256SUMS.txt --ignore-missing\`).`
  Do **not** add `<details>` Polish or German sections (`Po polsku` / `Auf Deutsch`) to
  `.github/release-notes.md`. `.github/workflows/tauri-release.yml` keeps
  `generate_release_notes=true` so GitHub appends `## What's Changed` and `**Full Changelog**`
  automatically; `scripts/release.sh` populates Android Fastlane `en-US`/`pl`/`de` changelogs from
  the English `**What's new in {{VERSION}}**` bullets under each locale's own heading; and in-app
  documentation changelogs (`docs/guide/{en,pl,de}/`) remain trilingual.
