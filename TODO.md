# To do

Actionable engineering backlog for Brulion (100% pure-Rust backend + Tauri v2 + React/TypeScript +
WebAssembly). Items are processed sequentially by the hourly orchestrator loop until this file has
no open items left.

## Rules for AI agents

* **Proposing new items:** Any AI agent working on Brulion that finds a verified bug, regression,
  missing test, or concrete improvement outside its current PR scope should append a concise,
  self-contained bullet here (problem + file paths + acceptance criteria + automated test plan +
  source agent/thread).
* **Respect settled decisions:** Read `docs/DECISIONS.md` first. Never propose dropped or paused
  directions (C++/Qt/QML/CMake, `atrament-rs`, model fine-tuning, PR #55 Nix compiler flags).
* **Keep this list 100% agent-executable:** Put physical-device checks, store submissions,
  code-signing, and real third-party account checks in `docs/MANUAL_CHECKS.md` instead.
* **Done means deleted and merged:** When an item is implemented, verified, and merged to `main`,
  delete its entry from this file in the same PR.

## Backlog

* **Restore full-text search across attachments (PDF, DOCX, PPTX, ODT, EPUB)** *(proposed by Opus
  5.5)*
  * **Problem:** `search.query` (`rust/crates/brulion-app-shell/src/obsidian_features.rs:2940`) only
    returns `'page' | 'block' | 'task' | 'journal'` hits (`web/src/rpc/protocol.generated.ts:3274`);
    `brulion-app-attachments` is not wired into `brulion-app-shell`, so attachment text search is
    missing from whole-notebook search.
  * **Done when:** `search.query` indexes and searches attachment text (PDF, DOCX, PPTX, ODT, EPUB)
    with page numbers, supports `in:` filters (`brulion-attachments/src/filters.rs`), caches
    extracted text under the app cache directory, returns `kind: 'attachment'` hits (regenerating
    `protocol.generated.ts`), and clicking a PDF hit opens the PDF viewer at that page.
  * **Tests:** `brulion-app-shell` tests against `tests/data/office` and `tests/data/pdf` fixtures
    (including Polish diacritics), Vitest tests for `SearchView`, and a desktop E2E test in
    `tests/desktop/finding.test.mjs`.

* **Add touch drag-and-drop (Pointer Events) to Bases board and Calendar views** *(proposed by Opus
  5.5)*
  * **Problem:** Bases board cards use HTML5 `draggable`/`onDragStart` (`web/src/views/BasesView.tsx:1083-1096`),
    which does not work with touch in Android WebView, and Bases calendar / `CalendarView.tsx` /
    `CalendarWeekGrid.tsx` have no drag-to-reschedule interaction.
  * **Done when:** Pointer-Events drag-and-drop (with long-press activation on touch so vertical
    scrolling stays smooth) moves cards across Bases board columns and reschedules items on Bases
    calendar and `CalendarView` with Undo, while preserving existing keyboard move controls.
  * **Tests:** Vitest pointer-event tests, Playwright Mobile touch E2E (`tests/web/wasm-app.e2e.mjs`),
    and Android E2E (`e2e-android`).

* **Open Code mode `previewUrl` in an in-app Tauri webview window** *(existing TODO, verified by
  Opus 5.5 & Sonnet 5.5)*
  * **Problem:** `brulion-app-projects/src/config.rs:70-256` parses `previewUrl`, but
    `CodeScriptEntryDto` (`web/src/rpc/nativeBridge.ts:9366-9371`, `src-tauri/src/code_mode.rs`)
    does not surface it and `docs/CODE.md:823-826` still cites an obsolete Qt WebEngine blocker even
    though Tauri v2 already supports `WebviewWindowBuilder` (`src-tauri/src/platform_desktop.rs:588`).
  * **Done when:** `previewUrl` is exposed on `CodeScriptEntryDto`, validated to safe `http(s)` /
    loopback URLs, opened in a dedicated in-app Tauri webview window on desktop (with fallback to
    external opener on mobile/web), and `docs/CODE.md` is updated.
  * **Tests:** Rust unit tests for `previewUrl` config/validation, Vitest tests for Code mode script
    preview action, and a desktop E2E test verifying window/preview invocation.

* **Flashcards: support recall-fork `tracked_files.json` FSRS state and picture occlusion cards**
  *(existing TODO, verified by Opus 5.5 & Sonnet 5.5)*
  * **Problem:** Neither external FSRS state from Obsidian Spaced Repetition's recall fork
    (`tracked_files.json`) nor picture occlusion flashcards exist yet in `plugins/fiszki`,
    `brulion-app-shell/src/study.rs`, or `web/src/views/FlashcardsView.tsx`.
  * **Done when:** Brulion reads and updates `tracked_files.json` FSRS state without corrupting
    unknown fields, supports defining and reviewing picture occlusion masks over embedded images in
    Flashcards sessions, and documents both in `docs/SYNTAX.md` §15 and `docs/UI.md` + guides
    (`en`, `pl`, `de`).
  * **Tests:** Rust/WASM plugin unit tests for `tracked_files.json` round-trip and occlusion card
    parsing/scheduling, Vitest tests for occlusion mask reveal in review sessions, and screenshots.

* **Obsidian compatibility: render Advanced Canvas portals and Bases map view** *(existing TODO,
  verified by Opus 5.5)*
  * **Problem:** `CanvasView.tsx` preserves Advanced Canvas portal nodes (`brulion-canvas`) without
    rendering the target canvas preview/portal card or `interdimensionalEdges`, and Bases `map` view
    (`rust/crates/brulion-views/src/bases.rs:222`, `web/src/views/BasesView.tsx`) currently falls
    back to a plain table.
  * **Done when:** `CanvasView.tsx` renders portal cards (showing a live read-only mini preview of
    the referenced `.canvas` and clicking through to open it, plus `interdimensionalEdges`), and
    Bases `map` view renders geographic coordinates from configured latitude/longitude properties on
    an offline-safe interactive canvas/SVG map view with pin popups (no mandatory third-party
    tracking tiles).
  * **Tests:** Rust tests in `brulion-canvas` and `brulion-views` for portal/coordinate extraction,
    Vitest tests for `CanvasView` and `BasesView` map rendering, and before/after screenshots.

* **Publish phone/mobile local threads back to desktop (`POST /devices/publish` & `GET
  /devices/inbox`)** *(proposed by Gemini 4 Neon in PR #277, 2026-12-14)*
  * **Problem:** `rust/crates/brulion-cli-serve/src/acp/devices.rs` already implements
    `POST devices/publish` and `GET devices/inbox?wait=`, while `src-tauri/src/remote_threads.rs`
    and `web/src/views/AgentsView.tsx` only pull and steer desktop threads from mobile; the phone
    never publishes its own local threads back, so the desktop cannot see or follow them.
  * **Done when:** The mobile app publishes its local threads to a paired host and answers the
    relayed inbox requests (`GET devices/inbox?wait=` long-poll), and the desktop lists those
    threads and follows them live, with en/pl/de strings and docs/CODE.md updated.
  * **Tests:** Rust fake-server tests in `src-tauri` (publish, inbox long-poll, answer relay,
    unpaired/expired device refused), Vitest for the desktop list and follow, and desktop E2E
    (`tests/desktop/remote-threads.test.mjs`).

* **Add live remote PTY terminal support in `RemoteThreadCanvas`** *(proposed by Gemini 4 Neon in
  PR #277, 2026-12-14)*
  * **Problem:** `web/src/views/RemoteThreadCanvas.tsx` shows a remote project's branches and
    changed files but cannot open or stream a remote PTY terminal session over
    `src-tauri/src/remote_threads.rs` and `rust/crates/brulion-cli-serve/src/acp/host.rs`.
  * **Done when:** A remote Code project opens an interactive terminal stream from mobile and
    desktop (input, output, resize, stop and reconnect handled cleanly; the host's terminal closed
    when the viewer leaves), with en/pl/de i18n and docs/CODE-TERMINAL.md updated.
  * **Tests:** Rust host tests in `brulion-cli-serve` (open, write, resize, stop, scope checks),
    Vitest for the canvas terminal, and desktop E2E.

* **Support image attachments in remote `POST /acp/v1/chats/send`** *(proposed by Gemini 4 Neon in
  PR #277, 2026-12-14)*
  * **Problem:** `web/src/views/RemoteThreadCanvas.tsx` and `src-tauri/src/remote_threads.rs`
    (`chats/send`) send plain text prompts only, without forwarding attached images or screenshots
    to `rust/crates/brulion-cli-serve/src/acp/host.rs`.
  * **Done when:** A remote thread's composer attaches images, uploads them size- and
    type-validated (PNG/JPEG/WebP/GIF, a byte cap, refused otherwise with a localized message)
    through `chats/send`, and the remote transcript shows them.
  * **Tests:** `brulion-cli-serve` tests (accepted and refused uploads), `src-tauri` request-shape
    tests, and Vitest for the composer and the transcript.

* **Load the full exercise catalog (and its photos) in the browser build's Gym view** *(proposed by
  Opus 5.5 while adding exercise photos and videos, 2026-12-14)*
  * **Problem:** `web/src/views/GymView.tsx` enriches the Catalog tab with the 879-exercise
    `exercises.json` only through `extVmExercisesSearch` (`web/src/rpc/nativeBridge.ts`), which
    returns nothing outside Tauri, so the browser WASM build lists only the 16 built-in exercises of
    `rust/crates/brulion-app-shell/src/gym.rs` (`builtin_catalog`) — without instructions and with
    photos for just those 16.
  * **Done when:** The catalog search runs in `brulion-app-shell` (one RPC method over the bundled
    `exercises.json` and instructions, shared by Tauri and `src-wasm`), the Gym view uses it on
    every platform, `ext_vm_exercises_search` either delegates to it or goes, and
    `protocol.generated.ts` and docs/TAURI.md / docs/WASM.md follow.
  * **Tests:** `brulion-app-shell` tests (Polish diacritics, aliases, filters, `pictures`),
    Vitest for the catalog with the WASM transport, and Playwright (`tests/web/wasm-app.e2e.mjs`)
    searching the catalog in the browser build.

* **Make extension `pictures` nodes respect "Show pictures from the web"** *(proposed by Opus 5.5
  while adding exercise photos and videos, 2026-12-14)*
  * **Problem:** `web/src/shell/ExtensionViewRenderer.tsx` (`case 'pictures'`) loads every web
    picture of an extension view (the gym's free-exercise-db frames on `raw.githubusercontent.com`)
    at once, ignoring `AppSettingsSnapshot.webPicturesShown`, although Settings → Editor says
    "Loading a picture tells its server your IP address" and docs/UI.md says such pictures wait for
    **Show**. The Gym view's own gallery (`web/src/views/GymExerciseMedia.tsx`) already waits.
  * **Done when:** With the setting off, a web picture of an extension view shows its host and a
    **Show the pictures** button (once per view) instead of loading; notebook pictures are
    unaffected; en/pl/de strings.
  * **Tests:** Vitest for `ExtensionViewRenderer` (setting on/off, web and notebook pictures, a
    `javascript:` src refused).

* **Keep free-exercise-db exercise photos on the device for offline use** *(proposed by Opus 5.5
  while adding exercise photos and videos, 2026-12-14)*
  * **Problem:** The Gym view's catalog photos (`pictures` from `gym.summary` /
    `ext_vm_exercises_search`) load from `raw.githubusercontent.com` each time and rely on the
    WebView's HTTP cache; offline, a photo never seen (or evicted) shows only the "Photo
    unavailable" tile (`web/src/views/GymExerciseMedia.tsx`).
  * **Done when:** A photo, once shown, is stored in the device's state folder (not the notebook,
    not synced; bounded size with LRU eviction) and served from there through the asset protocol
    (Tauri) or Cache Storage (browser), still only `https://` frames of the pinned free-exercise-db
    commit; a setting clears it; docs/guide "Gym" says so.
  * **Tests:** Rust tests for the store (pinned-URL check, size cap, eviction, corrupt file
    ignored), Vitest for offline display from the cache, and desktop E2E with the network off.

* **Linux desktop: a note's embedded video crashes the WebView's web process** *(proposed by Opus
  5.5 while adding exercise photos and videos, 2026-12-14)*
  * **Problem:** On `origin/main` (5d88e6ef9) under `scripts/app-control.sh` (Xvfb, `nix develop`),
    opening a note with `![[clip.webm]]` or `![[clip.mp4]]` (VP9 / H.264 test clips from
    `ffmpeg -f lavfi -i testsrc2`) makes WebKitGTK's web process end (`app.log`: "the page's process
    ended (Crashed); the page is loaded again", `brulion_lib::webview_recovery`), and the app comes
    back on the journal with the toast "Widok przestał działać…". The `<video preload="metadata">`
    of `web/src/shell/MediaEmbedTiles.tsx` starts reading the file at once; the Gym view's videos
    (`preload="none"`) are only read on Play. Whether installed builds (`nix build .#brulion`, the
    AppImage) crash too, or only this environment (GStreamer plugins missing from the dev shell's
    WebKitGTK, no GPU), is not known.
  * **Done when:** The cause is found (GStreamer plugin set of `nix/packages/` and the dev shell,
    `WEBKIT_DISABLE_DMABUF_RENDERER`, media-source handling of the asset protocol) and fixed, a video
    that cannot play shows the tile's error instead of taking the web process down, and
    docs/TAURI.md lists what Linux packages need for video.
  * **Tests:** A desktop E2E test (`tests/desktop/`) opening a note with a real WebM and MP4 embed and
    pressing Play, asserting no web-process restart in the app's log and no recovery toast.

* **Open a notebook on worker threads (L1): read, decode and parse notes beside the merge**
  *(proposed by Fable 5.2 while wiring the index cache, 2026-12-14)*
  * **Problem:** `brulion-app-shell`'s `load_index` (`src/index_cache.rs`) runs
    `brulion_notebook::IndexLoader` with `WorkerPool::default()`, i.e. on the one thread that opens
    the notebook. In a release build of 3,000 notes of 20 blocks the per-note work the loader can
    hand to workers (read and hash the file, decode the cache record or parse, prepare the entry)
    is about 150 ms of a 190 ms open from the index cache and 190 ms of a 235 ms open without one
    (docs/PERFORMANCE.md "Cold start: the index cache"); every app update invalidates the cache,
    so the first start after it parses everything. `IndexLoader` already runs that work on a
    pool's threads and merges on the owner's (docs/PERFORMANCE.md L1: 2.7× with 4 workers in the
    C++), but no host lends the shell threads for it.
  * **Done when:** `ShellConfig` takes a `WorkerPool` for loading (a field beside
    `IndexCacheConfig::workers`), `src-tauri` lends `clamp(cores − 1, 1, 4)` threads on desktop and
    Android, `mount_vault` loads with them (`IndexLoader::finish` waits for the workers), the
    full-text documents the workers prepare are adopted so `warm_search_index` has nothing left,
    and the browser build (no threads) is unchanged.
  * **Tests:** `brulion-app-shell`: the same answers (`tests/index_cache.rs`' `answers`) from a
    threaded and an inline load, with and without a cache, including a note changed while it
    loads; `src-tauri`: a notebook opened with the pool; the cold and warm open measured before
    and after with `scripts/bench-notebook.py` (release build), recorded in docs/PERFORMANCE.md.

* **Apply file changes of other programs to the open notebook instead of loading it again**
  *(proposed by Fable 5.2 while wiring the index cache, 2026-12-14)*
  * **Problem:** `AppBackend::on_external_change` (`src-tauri/src/backend.rs`) answers every
    watcher batch that is not an echo of the app's own write with `AppShell::open_vault`, which
    mounts the notebook again: the folder is scanned, every note read and hashed and its index
    entry rebuilt (from the index cache where its record still matches) while the backend is
    held — one note saved by Syncthing or an editor costs a whole open (about 190 ms for 3,000
    notes in a release build, more on a phone), and every reload re-reads the cache file.
    `brulion_notebook::follow` (`follow_events`, `apply_changes`, `index_file`) already applies a
    list of changed paths to a `Vault` and its `VaultIndex`.
  * **Done when:** A watcher batch without `rescan` updates only the paths it names (created,
    changed, removed, renamed notes and attachments, `.brulion/config.json` still reloading what
    depends on it), open editor sessions keep following their files as now, and a full reload
    remains for `rescan` and for a changed configuration.
  * **Tests:** `brulion-app-shell`: after an external change of one note in a notebook of many,
    only that file is read (counted through `VaultFs`) and search, backlinks and tasks answer as
    after a full reload; rename, delete and a new folder; `tests/desktop/notebook-files.test.mjs`
    still passes; the time the backend is held measured before and after (docs/PERFORMANCE.md).

* **One device state folder for the app and `brulion-cli`, and documents that say where it is**
  *(proposed by Fable 5.2 while wiring the index cache, 2026-12-14)*
  * **Problem:** The Tauri app keeps a notebook's device state (version history, the local store,
    now `index-cache.bin`) in `<notebook>/.brulion/state` (`vault_device_state_dir`,
    `rust/crates/brulion-app-shell/src/lifecycle.rs`), while `brulion-cli` uses
    `<app data>/vaults/<vault id>` (`brulion_notebook::device_state_path`,
    `rust/crates/brulion-cli/src/context.rs`). So the two do not share history, the write lock or
    the index cache, although docs/CLI.md says they do ("shared with the app"), and
    `docs/guide/{en,pl,de}/File format.md` and docs/ANDROID.md tell users the device's working
    data "lives outside the folder".
  * **Done when:** The app and `brulion-cli` resolve the same device state folder for a notebook
    (history written by the app is listed by `brulion-cli history list`, both read one
    `index-cache.bin` — the identity of the cache then has to agree too: the app adds its time
    zone to it), an existing state folder of the other place is moved or still read once, and the
    guide (three languages), docs/CLI.md, docs/TAURI.md and docs/ANDROID.md name the real place.
  * **Tests:** `brulion-cli` and `brulion-app-shell` tests over one notebook on `MemFs`/a temp
    folder: a version saved by one is listed by the other, the upgrade path from each old
    location; a doc check that the guide's sentence matches the path the code returns.

* **Android E2E: the index cache is written when the app goes to the background and used by the
  next cold start** *(proposed by Fable 5.2 while wiring the index cache, 2026-12-14)*
  * **Problem:** On Android the notebook's index cache is saved when the activity pauses
    (`WindowEvent::Suspended` in `src-tauri/src/lib.rs` → `index_cache::save_now`), since the
    system may end a paused app at any time. Rust tests cover the shell's and the host's parts
    and `tests/desktop/index-cache.test.mjs` the desktop app, but nothing runs the Android hook:
    `tests/android/brulion.e2e.test.mjs` never has 200 notes (the cache's lower limit) and never
    reads the `startup: index:` line.
  * **Done when:** The Android lane gives the app a notebook of at least 200 notes before a
    start, reads that start's `startup: index:` line (`cache absent`; from logcat or, where the
    line does not reach it, from the app's diagnostics log through the WebView), sends the app to
    the background (`input keyevent KEYCODE_HOME`) and finds `index-cache.bin` in the notebook's
    `.brulion/state`, then force-stops and starts the app and reads
    `… from the index cache, 0 parsed (cache used` — with the cold-start time of both starts in
    the job summary (`tests/android/summary.mjs`).
  * **Tests:** The new steps in `tests/android/brulion.e2e.test.mjs`, run by the `e2e-android`
    label on the pull request; docs/TAURI.md "Android end-to-end tests" lists them.

* **Browser build: tell the user when the notebook could not be saved** *(proposed by Fable 5.2
  while guarding the stored snapshot, 2026-12-14)*
  * **Problem:** A failed save of the browser snapshot is only logged:
    `attachWasmSnapshotPersistence` (`web/src/rpc/wasmPersistence.ts`, `runSaveLoop`) calls
    `reportError('save', err)`, which is `console.warn` unless the caller passes `onError`, and
    `initWebRuntime` (`web/src/rpc/wasmLoader.ts`) passes none. A notebook that outgrows the
    storage (`QuotaExceededError` from IndexedDB, or from the 5 MB `localStorage` copy used where
    IndexedDB is missing or refuses the write) therefore stops being saved without a word, and
    the failed snapshot is not retried until the next edit (`dirty` is cleared before the write).
  * **Done when:** The persistence state (`WasmPersistenceState`) carries the last save's failure
    and clears it with the next save that works; the shell shows a localized (en/pl/de) notice
    that stays while saving fails, with "Retry" and "Export snapshot (JSON)"; a failed save stays
    pending and is retried; docs/WASM.md "Snapshot recovery and tabs" describes it.
  * **Tests:** Vitest in `wasmPersistence.test.ts` (a storage whose `write` rejects, then works:
    the state, the retry, nothing lost) and for the notice (three languages); Playwright in
    `tests/web/wasm-app.e2e.mjs` with `IDBObjectStore.prototype.put` made to fail through
    `page.addInitScript`.

* **Browser build: list, download and delete quarantined snapshots in Backups** *(proposed by
  Fable 5.2 while guarding the stored snapshot, 2026-12-14)*
  * **Problem:** "Start fresh" in the recovery dialog keeps the stored snapshot under
    `brulion:wasm:snapshot:v1:quarantine:<ISO time>` (`SnapshotStorage.quarantine`,
    `web/src/rpc/wasmPersistence.ts`), in IndexedDB or `localStorage`. Nothing in the app shows
    these copies: they are reached only with the browser's developer tools, and each one is a
    whole notebook that stays in the browser's storage for good.
  * **Done when:** `SnapshotStorage` lists, reads and removes quarantined snapshots (both
    stores); the browser build's Backups view (`web/src/views/BackupsView.tsx`) shows them with
    their date and size, "Download", "Restore" (through the existing snapshot import, which keeps
    the current notebook when the shell rejects the file) and "Delete" behind a confirmation;
    en/pl/de; docs/WASM.md names the place.
  * **Tests:** Vitest for the storage functions (IndexedDB and `localStorage`) and the view
    (`web/src/views/BackupsBrowserWasm.test.tsx`); Playwright: start fresh over a seeded
    unsupported snapshot, then find, download and delete it in Backups.

* **Sync docs after recent PRs (Todoist guide, Windows loopback IPC, `journal.capture` write guard,
  bundled Hunspell dictionaries, `brulion-markdown` lone-`\r`, per-ABI Android `versionCode`,
  backup/GitHub sync, German parity guides/store texts, and four-workspace `cargo-deny` policy)**
  *(harvested from merged PRs #287, #289, #290, #291, #292, #295, #298, #302, #303, #305, #316,
  #318, #337, 2026-12-14)*
  * **Problem:** Several docs lag behind recently merged changes: `docs/guide/{en,pl,de}/Import*.md`
    (line 54) does not mention that Todoist token import carries completed tasks (`- [x] … ✅ date`)
    and archived projects; `docs/TAURI.md` and `docs/CLI.md` ("Live changes", `BRULION_APP_SOCKET`)
    do not document Windows' `tcp://127.0.0.1:<port>` share-grant transport, and `docs/TAURI.md`
    ("Writing a whole note") does not mention that `journal.capture` fails with `io_error` on
    unreadable journal files and writes via compare-and-swap, nor does `docs/TAURI.md` document the
    bundled desktop Hunspell dictionaries (`en_US`/`pl_PL`/`de_DE`), search order, and
    `BRULION_SPELL_BUNDLED_ONLY`, or that "When the page's process ends" / "When a view fails to
    render" reloads onto the selected tab's view (`tests/desktop/{recovery,render-errors}.test.mjs`);
    `docs/RUST.md`
    ("Found while porting `markdown`", ~line 2322) still says the lone-`\r` block-property merge is
    "kept as the C++ has it", P16 (~line 240) and Phase 8's Windows row (~line 2102) still mention
    removed `.github/workflows/atrament-rs-windows.yml`, and P14/R13 (~lines 199, 239) plus
    `CLAUDE.md` still reference
    `ctest`/`rust_deny` and single-workspace `cargo deny check licenses bans sources` without
    recording `CDLA-Permissive-2.0` (`webpki-roots`), `advisories`, all four workspaces, or
    `.github/workflows/fastlane-metadata.yml`; `docs/GOOGLE_PLAY.md` (§4) and
    `docs/RELEASE_TAURI.md` (line 332 and "Cross-Manifest Version Synchronization") still state
    the old `major·1000000 + minor·1000 + patch` `versionCode` formula and 9 managed files instead
    of the per-ABI `(major·1000000 + minor·1000 + patch)·10 + abi_digit` formula and 11 managed
    files (`plugins/Cargo.{toml,lock}` + `scripts/build-wasm-plugins.sh` rebuild in `release.sh`),
    and `docs/RELEASE_TAURI.md` + `CLAUDE.md` do not mention the new `tauri-release.yml` preflight
    checks (`tst_sync_versions.py`, `tst_release.sh`, `builtin/SOURCE_SHA256`) and paths;
    `docs/SYNTAX.md:1213-1215`, `docs/guide/{en,pl,de}/Backups.md`, and
    `docs/guide/{en,pl,de}/Spell checking.md` still claim GitHub sync skips comments, backups
    only carry `.brulion/config.json` (instead of `.brulion/dictionary.txt` and
    `.brulion/comments/*.md`, never trashed on restore), and do not document the bundled desktop
    dictionaries; and `docs/guide/{en,pl}/` ("Queries") plus
    `fastlane/metadata/android/{en-US,pl}/full_description.txt:11` still claim only English and
    Polish query keywords / interface languages exist (now also German).
  * **Done when:** All seven doc groups accurately reflect the merged behavior on `main` across
    `en`/`pl`/`de` where applicable.
  * **Tests:** Verify cross-document links and that no outdated formula/claim remains in the touched
    sections.

* **Upgrade lockfiles to resolve audited `ruzstd`, `serde_json`, and yanked `serde 1.0.229` ignores
  in `rust/deny.toml`** *(proposed by Gemini 4 Neon in PR #295, 2026-12-14)*
  * **Problem:** Enabling `cargo deny check advisories` across all four workspaces uncovered
    lockfile issues currently behind temporary audited ignores in `rust/deny.toml`: `ruzstd 0.8.3`
    (`RUSTSEC-2026-0344`, pinned to `"0.8"` in `rust/Cargo.toml:77`, present in `rust/Cargo.lock`
    and `src-tauri/Cargo.lock`), `serde_json 1.0.154` in `rust/Cargo.lock` (`RUSTSEC-2026-0649`,
    `0650`, `0659`; fixed in `>=1.0.157`), and MSRV-yanked `serde`/`serde_core`/`serde_derive
    1.0.229` across all four lockfiles (`rust/`, `src-tauri/`, `src-wasm/`, `plugins/` where
    `plugins/Cargo.lock` is hashed by `rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256`).
  * **Done when:** `rust/Cargo.toml` upgrades `ruzstd` to `>=0.9.1` (updating
    `rust/crates/brulion-agentusage/src/logstream.rs` if the 0.9 API differs), `rust/Cargo.lock`
    updates `serde_json` to `>=1.0.157`, all four lockfiles update `serde*` to `>=1.0.230`,
    `scripts/build-wasm-plugins.sh` rebuilds the built-in `.wasm` blobs and refreshes
    `rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256`, and the temporary `RUSTSEC-2026-0344`,
    `RUSTSEC-2026-0649`/`0650`/`0659`, and `serde*@1.0.229` ignores are removed from
    `rust/deny.toml`.
  * **Tests:** `cargo deny --manifest-path <ws>/Cargo.toml --config rust/deny.toml --workspace
    --locked check advisories licenses bans sources` across all four workspaces, `cargo test -p
    brulion-agentusage -p brulion-wasm-plugins` (including `builtin_freshness`), and workspace
    `cargo clippy` / `cargo test` in `rust/`, `src-tauri/`, `src-wasm/`, `plugins/`.

* **Preserve `blockId` in `web/src/rpc/transports/mock.ts` (`comments.add`) and seed a block comment**
  *(proposed by Fable 5.2 in PR #294, 2026-12-14)*
  * **Problem:** `web/src/rpc/transports/mock.ts` (`case 'comments.add'`) constructs the mock
    comment without `p.blockId`, so the plain mock transport never surfaces a block's comment badge
    and `web/src/shell/BlockComments.test.tsx` has to wrap the transport to remember `blockId`.
  * **Done when:** The mock transport preserves `blockId` on `comments.add` (and seeds at least one
    block comment), and the workaround wrapper in `web/src/shell/BlockComments.test.tsx` is removed.
  * **Tests:** `npm --prefix web run check` including `web/src/shell/BlockComments.test.tsx`.

* **Keep same-second replies attached to their parent thread in `brulion-comments`** *(proposed by
  Fable 5.2 in PR #294, 2026-12-14)*
  * **Problem:** `brulion_comments::threads_of` (`rust/crates/brulion-comments/src/lib.rs`) orders
    comments with equal timestamps by filename and treats a reply referencing a comment not yet
    seen as a new root thread; when a reply filename sorts before its parent within the same second
    (e.g. `…-jan-…` replying to `…-zaneta-…`), it splits into a separate thread.
  * **Done when:** A reply whose `reply-to` names a comment with the same timestamp joins that
    comment's thread regardless of filename order.
  * **Tests:** Unit/integration tests in `rust/crates/brulion-comments/tests/comments.rs` covering
    same-second replies sorting before and after their parent (with Polish diacritics).

* **Block comments polish: reading-view selection, block menu action, scroll-to-block, and guide
  (`en`/`pl`/`de`)** *(proposed by Fable 5.2 in PR #294, 2026-12-14)*
  * **Problem:** `handleSelectionComment` in `web/src/views/PageView.tsx` passes only the quote text
    in reading/source view (creating a page comment instead of targeting the block), `BlockMenu` has
    no "Comment on block" action without selecting text, clicking a comment thread's block label
    only filters without scrolling to the block, and `docs/guide/{en,pl,de}/` has no section
    covering page/block comments.
  * **Done when:** Reading-view "Comment on selection" passes the containing block's ID (ensuring
    `^id` on send as the outliner does), `BlockMenu` includes "Comment on block", clicking the
    block label scrolls the note to that block, `web/src/i18n/{en,pl,de}.ts` and
    `docs/guide/{en,pl,de}/` are updated.
  * **Tests:** Vitest tests in `web/src/shell/BlockComments.test.tsx` / `PageView`, desktop E2E in
    `tests/desktop/block-comments.test.mjs`, and before/after desktop+mobile screenshots via
    `scripts/app-control.sh`.

* **Extend `scripts/syncthing-conflict-test.sh` with a `brulion-app-io` `ConflictResolver` live
  test (`.canvas` conflicts + `History` base auto-selection)** *(proposed by Gemini 4 Neon in PR
  #288, 2026-12-14)*
  * **Problem:** `rust/crates/brulion-app-io/tests/conflicts.rs` only runs against in-memory
    `FakeWorkspace`/`FakeConflictSync` and has no live `BRULION_SYNCTHING_CONFLICT_DIR` test
    exercising `ConflictResolver` end-to-end (including `.canvas` conflict merging,
    `pick_merge_base` against on-disk `History`, and trashing resolved conflict copies into
    `.trash/`).
  * **Done when:** Add an `#[ignore]` integration test in
    `rust/crates/brulion-app-io/tests/conflicts.rs` driven by `scripts/syncthing-conflict-test.sh`
    (with a `.canvas` fixture alongside the SVG, `.excalidraw.md`, and `.md` conflicts) verifying
    `ConflictResolver` merges drawings, canvases, and notes via real `History` base selection and
    moves resolved copies to `.trash/`.
  * **Tests:** `scripts/syncthing-conflict-test.sh` locally (verified red → green) and
    `.github/workflows/integration-sync.yml` in CI.

* **Recognize German `art:` query key and priority help in `brulion-cli`** *(proposed by Fable 5.2
  in PR #305, 2026-12-14)*
  * **Problem:** `task_query` (`rust/crates/brulion-cli/src/commands/tasks.rs:187-205`) only checks
    for `type:`/`typ:` prefixes before prepending `type:tasks`, so `brulion-cli task list --query
    'art:aufgaben …'` fails with `Filter "art:" may appear only once`. CLI help strings
    (`rust/crates/brulion-cli/src/registry/defs.rs:760,2858` and the `--priority` error message)
    also mention only Polish aliases.
  * **Done when:** `task_query` inspects `brulion_index::query::query_key_tokens` for any `type`
    key alias (EN/PL/DE) instead of hardcoded string prefixes, and CLI help/errors include German
    aliases alongside English and Polish.
  * **Tests:** Unit/CLI tests in `brulion-cli` running `task list --query 'art:aufgaben …'` and
    negated `-art:` queries (including umlauts/diacritics).

* **Support German relative date keywords in `brulion-dates` queries** *(proposed by Fable 5.2 in PR
  #305, 2026-12-14)*
  * **Problem:** `rust/crates/brulion-dates/src/expr.rs` (`keyword`, `day_word`, period and unit
    words) supports English and Polish only, so German date expressions like `due:heute`,
    `fällig:überfällig`, and `diese-woche` are rejected in queries.
  * **Done when:** `brulion-dates` parses German relative date keywords, weekday names, periods,
    and units (with umlaut and ASCII transliteration spellings), and `docs/SYNTAX.md` §10 plus
    `docs/guide/de/Abfragen.md` document them.
  * **Tests:** Table-driven unit tests in `brulion-dates` and query integration tests in
    `brulion-index` covering EN/PL/DE date keywords and umlauts.

* **Fix Web Clipper unit & Playwright E2E tests (`en`/`pl`/`de`, nativehost path, Linux locale) and
  run them in CI** *(proposed by Fable 5.2 in PR #305, 2026-12-14)*
  * **Problem:** `clipper/test/extension.test.mjs` still reads the deleted
    `src/core/clipper/nativehost.cpp` (failing on `main`; IDs moved to
    `rust/crates/brulion-clipper/src/nativehost.rs`) and checks only `en`/`pl` (omitting `de`);
    `clipper/lib/api.js:26` sets `lang` to `pl` or `en` only and `clipper/README.md:17` lists two
    locales; `tests/web/clipper.e2e.mjs` fails on Linux hosts whose `LANG` is not Polish because
    Playwright `locale: 'pl-PL'` does not set Chromium UI locale without `LANGUAGE`/`LANG` in env
    and has no German run; no CI workflow runs `node --test clipper/test` or
    `scripts/web-test.sh --clipper`.
  * **Done when:** `clipper/test/extension.test.mjs` reads `rust/crates/brulion-clipper/src/nativehost.rs`
    and verifies `en`/`pl`/`de` parity, `clipper/lib/api.js` and `clipper/README.md` support `de`,
    `tests/web/clipper.e2e.mjs` passes deterministically under non-Polish `LANG` and covers `en`,
    `pl`, and `de`, and CI runs both `node --test clipper/test` and the Web Clipper E2E lane.
  * **Tests:** `node --test clipper/test/extension.test.mjs` and
    `LANG=en_US.UTF-8 scripts/web-test.sh --clipper`.

* **Generate German release changelogs in `scripts/release.sh` and add German tagline to
  `scripts/play-feature-graphic.sh`** *(proposed by Fable 5.2 in PR #305, 2026-12-14)*
  * **Problem:** `changelog_of` in `scripts/release.sh` maps `pl*` to Polish and every other locale
    to English, so the next release will overwrite `fastlane/metadata/android/de/changelogs/<code>.txt`
    with English; `scripts/play-feature-graphic.sh` has no German tagline (`de` reuses `en-US`).
  * **Done when:** `.github/release-notes.md` supports a German `Neu in …` section,
    `scripts/release.sh` writes German release notes into `de/changelogs/<code>.txt` (tested in
    `tests/scripts/tst_release.sh`), and `scripts/play-feature-graphic.sh` supports a German
    tagline.
  * **Tests:** `tests/scripts/tst_release.sh` and `bash -n scripts/play-feature-graphic.sh`.

* **Unify remaining German "Lernkarten" wording and built-in assistant titles across web, plugins,
  and demo vault** *(proposed by Fable 5.2 in PR #305, 2026-12-14)*
  * **Problem:** Several files outside PR #305 still say "Karteikarten" instead of "Lernkarten"
    (`web/src/i18n/de.ts`, `plugins/fiszki/src/i18n.rs:354-379`,
    `rust/crates/brulion-extensions/builtin/fiszki.luau:344-369`,
    `src-tauri/src/extensions_vm.rs:1275`,
    `rust/crates/brulion-app-settings/src/demovault_content.rs:895,1208` and
    `tests/demovault.rs:239`), and `builtin_title_for` (`extensions_m9b.rs`) diverges from
    `builtin_extension_title` for the assistant ("Assistent"/"KI-Assistent",
    "Asystent"/"Asystent AI").
  * **Done when:** All German flashcard strings use "Lernkarten" consistently (rebuilding
    `plugins/fiszki` WASM blob and `builtin/SOURCE_SHA256` via `scripts/build-wasm-plugins.sh`),
    and built-in extension titles come from a single shared table.
  * **Tests:** `cargo test` in `rust/`, `src-tauri/`, and `plugins/` (including
    `brulion-wasm-plugins` `builtin_freshness`), plus `npm --prefix web run check`.

* **Add Polish and German `brulion-tr` translations for Todoist cloud import warnings** *(proposed
  by Opus 5.5 in PR #301, 2026-12-14)*
  * **Problem:** `CloudMessages` warnings for Todoist completed tasks and completed-task comments
    (`rust/crates/brulion-cloudimport/src/todoist.rs`, `rust/crates/brulion-app-io/src/tokenimport.rs`)
    have no Polish or German catalog entries in `rust/crates/brulion-tr/`.
  * **Done when:** All Todoist completed-task and comment warning strings in `CloudMessages` have
    matching Polish and German translations in `brulion-tr` (preserving placeholders and
    diacritics).
  * **Tests:** Unit tests in `brulion-tr` and `brulion-app-io` verifying English, Polish, and
    German formatting of those warnings.

* **Make Settings › Editor "Try again" retry failed spellcheck saves (or hide when not retryable)**
  *(proposed by Fable 5.2 in PR #304, 2026-12-14)*
  * **Problem:** `SettingsEditorSection.tsx` shares one "Try again" button across settings patches
    and spellcheck actions (`spell.setConfig`, `spell.addWord`, `spell.removeWord`), but only
    settings patches are stored for retry, so clicking "Try again" after a failed spellcheck call
    does nothing.
  * **Done when:** Clicking "Try again" after a failed spellcheck mutation retries the failed
    spellcheck operation (or the button is omitted for non-retryable spellcheck failures).
  * **Tests:** Vitest tests in `web/src/views/SettingsParityM7.test.tsx` covering failed spellcheck
    save and retry behavior.

* **Place editor caret at click position in `BlockItem.tsx` instead of block start** *(proposed by
  Opus 5.5 in PR #316, 2026-12-14)*
  * **Problem:** Clicking a rendered block's text in `web/src/shell/BlockItem.tsx` focuses the block
    without setting `pendingCaretOffset`, so `selectionStart` lands at `0` (the start of the block)
    instead of where the user clicked.
  * **Done when:** Clicking rendered block text computes the clicked character offset (e.g. via
    `caretPositionFromPoint` / `caretRangeFromPoint` mapped back to markdown source offset) and
    places the caret there (including Polish diacritics and inline formatting).
  * **Tests:** Vitest tests for `BlockItem` click-to-caret mapping and a desktop E2E test in
    `tests/desktop/` verifying clicking the end/middle of a block and typing inserts at that point.

* **Close wiki-link suggestion listbox after selection and support `Alt+Enter` to follow link at
  caret** *(proposed by Opus 5.5 in PR #316, 2026-12-14)*
  * **Problem:** In the block editor, typing `[[Rec` and pressing `Enter` inserts `[[Recipes]]` but
    leaves the "Link page" suggestion listbox open with the stale query until `Escape` is pressed;
    meanwhile `Alt+Enter` inside a `[[Link]]` splits the block instead of opening the linked page,
    leaving keyboard-only users with no shortcut to follow links from the editor.
  * **Done when:** Picking a wiki-link suggestion closes the suggestion listbox immediately, and
    pressing `Alt+Enter` while the caret is inside a `[[Page]]` link opens that page (preserving
    normal block-split behavior elsewhere).
  * **Tests:** Vitest editor keyboard/autocomplete tests and a desktop E2E test in `tests/desktop/`
    verifying both picking a suggestion and following a link via `Alt+Enter`.

* **Fix `brulion-cli app type` losing auto-paired brackets (`[[`) when typing in one command**
  *(proposed by Opus 5.5 in PR #316, 2026-12-14)*
  * **Problem:** `brulion-cli app type "Shopping for [[Rec"` into an editor block produces
    `"Shopping for Rec"` because the editor's `[` → `[]` auto-pairing moves the caret while
    `web/src/shell/ipcDomBridge.ts` dispatches subsequent characters in a tight burst before React
    commits the paired update.
  * **Done when:** `ipcDomBridge.ts` lets editor state/caret updates settle between typed characters
    so `app type "Shopping for [[Rec"` produces the exact expected text with brackets intact.
  * **Tests:** Desktop E2E regression case in `tests/desktop/remote-control.test.mjs` typing
    `"Shopping for [[Rec"` (and Polish text) via `app type`.

* **Honor selected language (e.g. English) when creating the first-run welcome journal** *(proposed
  by Opus 5.5 in PR #316, 2026-12-14)*
  * **Problem:** Picking English in the first-run setup (even with `LANG=en_US.UTF-8`) still writes
    the Polish welcome starter content ("Witaj w Brulionie — to Twój dzisiejszy dziennik") into
    today's journal because `welcome_starter_content(language)` in `src-tauri/src/backend.rs`
    receives the wrong language.
  * **Done when:** First-run setup passes the user's chosen language (`en`/`pl`/`de`) through to
    `welcome_starter_content` so today's starter journal is written in the selected language.
  * **Tests:** Rust test in `src-tauri` for `welcome_starter_content` across `en`/`pl`/`de` and a
    desktop E2E case in `tests/desktop/first-run.test.mjs` completing setup in English.

* **Avoid exposing host Tailscale tailnet identity in isolated/fresh profiles (`Agents → Devices`)**
  *(proposed by Opus 5.5 in PR #316, 2026-12-14)*
  * **Problem:** An isolated profile (`scripts/app-control.sh` or fresh profile where remote device
    pairing has never been enabled) probes host `tailscaled` and displays
    `"Tailscale running · <tailnet>"` in Agents → Devices, leaking host network identity into
    isolated instances and screenshots.
  * **Done when:** Host `tailscaled` probing is gated behind an explicit user opt-in / remote-device
    setting (or disabled when an isolated profile flag / env is set), without breaking normal paired
    device discovery when enabled.
  * **Tests:** Rust unit tests in `src-tauri` / `brulion-cli-serve` verifying isolated/unenabled
    profiles do not probe or surface host tailnet names, plus Vitest for `AgentsView` Devices panel.

* **Port the six UX-bench agent scenarios to the Agents view, fix `app chat start --project`, and
  wire `tst_ux_bench.sh` into CI** *(proposed by Opus 5.5 in PR #316, 2026-12-14)*
  * **Problem:** The six agent scenarios in `scripts/ux-bench/brulion.mjs` are currently skipped
    because `brulion-cli app chat start --project` returns `ok` without creating a visible thread in
    the Agents view (`chat list` stays empty), and `tests/scripts/tst_ux_bench.sh` is not yet wired
    into any GitHub Actions workflow.
  * **Done when:** `app chat start --project` creates a visible thread in the Agents view, the six
    agent scenarios run cleanly against the Tauri Agents view using a scripted ACP command, and CI
    runs `tests/scripts/tst_ux_bench.sh` on `scripts/ux-bench/**` changes.
  * **Tests:** `tests/scripts/tst_ux_bench.sh`, desktop E2E verifying `app chat start --project`
    creates a listed thread, and a UX-bench smoke run covering the agent scenarios.

* **Verify bundled Hunspell dictionary paths in desktop packages and trigger `rust.yml` on
  `src-tauri/resources/dictionaries/**`** *(proposed by Opus 5.5 in PR #298, 2026-12-14)*
  * **Problem:** `.github/workflows/rust.yml` does not trigger when only
    `src-tauri/resources/dictionaries/**` changes even though `brulion-spell`'s shipped-dictionary
    test reads those files, and `.github/workflows/tauri-desktop.yml` does not unpack built
    `.deb`/AppImage/`.dmg`/NSIS packages to assert `dictionaries/*.{aff,dic}` lands where
    `bundled_dictionary_dirs` searches.
  * **Done when:** `rust.yml` triggers on `src-tauri/resources/dictionaries/**`, and
    `tauri-desktop.yml` checks packaged desktop artifacts for `dictionaries/{en_US,pl_PL,de_DE}.{aff,dic}`
    at each platform's expected path.
  * **Tests:** `python3 tests/scripts/tst_pages_workflows.py .`, PyYAML validation of touched
    workflows, and CI run of `tauri-desktop.yml` verifying all four desktop package targets.

* **Batch multi-cell Bases writes in one `bases.saveCells` RPC and wire `onCellsSave` to embedded
  bases** *(proposed by Fable 5.2 in PR #314, 2026-12-14)*
  * **Problem:** Multi-cell paste/cut/clear/undo in Bases still issues N separate `bases.save` RPC
    calls (`rust/crates/brulion-app-shell/src/shell.rs`), each rewriting a note and emitting
    `VaultChanged`; embedded bases in `web/src/shell/RichPageBlocks.tsx` and
    `web/src/shell/InlineRichBlock.tsx` (`handleBaseCellSave`) also reload rich blocks after every
    cell because they only pass `onCellSave`.
  * **Done when:** A `bases.saveCells` RPC method (regenerating `protocol.generated.ts`) writes each
    affected note once, emits one `VaultChanged`, and returns refused cells; BasesView and both
    embedded base hosts use `onCellsSave`.
  * **Tests:** Rust batch tests in `brulion-app-shell` (multiple cells per note, refused cells,
    Polish diacritics) and Vitest call-count tests for `BasesView`, `RichPageBlocks`, and
    `InlineRichBlock`.

* **Document Bases table keyboard grid in guides (`en`/`pl`/`de`), `ShortcutsModal.tsx`, and
  `DESIGN.md`** *(proposed by Fable 5.2 in PR #314, 2026-12-14)*
  * **Problem:** The Bases pages in `docs/guide/{en,pl,de}/`, `web/src/shell/ShortcutsModal.tsx`,
    and `DESIGN.md` do not document the new Bases table keyboard grid shortcuts (`Arrow`/`Tab`/
    `Home`/`End`/`F2`/`Shift+Arrow`/`Ctrl+A`/`Ctrl+C`/`V`/`X`/`Delete`/`Ctrl+Z`) or cursor/range
    visual states.
  * **Done when:** All three guides, `ShortcutsModal.tsx` (with `en`/`pl`/`de` i18n), and
    `DESIGN.md` accurately describe the Bases table keyboard grid.
  * **Tests:** `npm --prefix web run check` and link/consistency check across `docs/guide/{en,pl,de}/`.

* **Add touch range selection and Copy/Paste/Clear bar to Bases table** *(proposed by Fable 5.2 in
  PR #314, 2026-12-14)*
  * **Problem:** On touch devices, tapping a Bases table cell moves the cursor or enters edit mode,
    while selecting a rectangular range requires a hardware `Shift` key.
  * **Done when:** Long-press / drag selection handles let touch users select a rectangular cell
    range in `BasesView.tsx` and show a compact Copy / Paste / Clear bar (en/pl/de) backed by the
    existing undoable TSV actions.
  * **Tests:** Vitest pointer-event range tests and a Mobile Playwright E2E test in
    `tests/web/wasm-app.e2e.mjs`.

* **Sync `.brulion/chats/*.json` from local vaults in `brulion-sync`** *(proposed by Gemini 4 Neon
  in PR #317, 2026-12-14)*
  * **Problem:** `is_syncable_path` (`rust/crates/brulion-sync/src/syncengine.rs`) and `is_tracked`
    (`rust/crates/brulion-vault/src/util.rs`) accept `.brulion/chats/*.json`, yet `list_local`
    (`rust/crates/brulion-sync/src/syncrun.rs`) omits them because `Vault::files()` excludes
    `.brulion/**` and `Vault::notebook_data_files()` intentionally excludes chats (matching
    `brulion-backup` and `brulion-github`).
  * **Done when:** `brulion-vault` provides a shared chat-thread listing helper (or `brulion-sync`
    lists `.brulion/chats/*.json` alongside `notebook_data_files` in `list_local`,
    `find_conflict_copy`, and `check_local_unchanged`), so WebDAV and device-folder sync propagate
    `.brulion/chats/*.json` creations, edits, and deletions between devices.
  * **Tests:** Two-device sync tests in `rust/crates/brulion-sync/tests/devices.rs` and
    `tests/folder.rs` covering `.brulion/chats/*.json` sync (including Polish content).

* **Keep tab strip and shown view aligned when selecting a tab of a disabled extension** *(proposed
  by Fable 5.2 in PR #318, 2026-12-14)*
  * **Problem:** When an extension is switched off while its tab remains open, calling `selectTab`
    (`web/src/store/appStore.ts`) runs `navigate(tab.target, { openTab: false })` whose gate falls
    back to `'journal'` while leaving the disabled extension's tab selected.
  * **Done when:** Selecting a tab whose extension is disabled either closes/retargets that tab to
    the journal (matching `bootstrap`'s behavior) or disables/closes open tabs of an extension when
    it is switched off, so the selected tab and displayed view always agree.
  * **Tests:** Vitest test in `web/src/store/` toggling an extension off and invoking `selectTab`,
    asserting selected tab and `activeDestination` match.

* **List and resolve `.brulion/comments/` conflict copies in Sync Center** *(proposed by Fable 5.2
  in PR #320, 2026-12-14)*
  * **Problem:** `conflicts.list` and `conflicts.resolve`
    (`rust/crates/brulion-app-shell/src/workspace_tools.rs`, `list_conflicts`,
    `count_conflict_copies`) walk `Vault::files()`, which excludes `.brulion/**`. After PR #320
    excluded conflict copies from `CommentStore::all`, a comment's conflict copy
    (`.brulion/comments/<id>.conflict-GitHub-<stamp>.md` or Syncthing copy) is no longer visible
    anywhere in the UI even though GitHub sync waits for its merge.
  * **Done when:** Conflict copies under `.brulion/comments/` appear in `conflicts.list` and the
    conflict count, and `conflicts.resolve` merges comment fields (or keeps either side) cleanly
    and moves the resolved conflict copy to `.trash/`.
  * **Tests:** `brulion-app-shell` RPC tests covering GitHub and Syncthing comment conflict copies
    with Polish text.

* **Route `SettingsFlashcardsCard.tsx` saves through `useAppStore.saveFlashcardsSettings` so editor
  clozes update live** *(proposed by Opus 5.5 in PR #324, 2026-12-14)*
  * **Problem:** `web/src/views/SettingsFlashcardsCard.tsx` saves via
    `client.call('flashcards.saveSettings')` without updating the Zustand store's
    `flashcardsSettings`, so toggling bold/`{{…}}` clozes in Settings only updates inline cloze
    rendering in deck notes after a reload or notebook switch.
  * **Done when:** `SettingsFlashcardsCard.tsx` updates `useAppStore` (`saveFlashcardsSettings` or
    equivalent store sync) so toggling cloze types immediately redraws open deck notes without
    reloading.
  * **Tests:** Vitest test toggling bold clozes in Settings and asserting a deck note's `**x**`
    redraws as a cloze immediately without reload.

* **Expose resolved note links (`brulion.links`) to plugins so `fiszki` PageRank avoids full-vault
  reads** *(proposed by Opus 5.5 in PR #324, 2026-12-14)*
  * **Problem:** `plugins/fiszki/src/notegraph.rs` reads every note through the plugin host on each
    notebook revision while note review is open; exposing the index's resolved links via a host
    operation (`brulion.links`) avoids re-reading every markdown file in large notebooks.
  * **Done when:** Add `brulion.links` to the plugin host API (`brulion-wasm-plugins` /
    `brulion-extensions`), update `plugins/fiszki/src/notegraph.rs` (rebuilding `fiszki.wasm` and
    `builtin/SOURCE_SHA256`), and document it in `docs/EXTENSIONS.md` and `docs/guide/{en,pl,de}/`.
  * **Tests:** Rust plugin host tests, `plugins/fiszki` PageRank tests (including Polish paths), and
    `brulion-wasm-plugins` `builtin_freshness`.

* **Render cloze answers cleanly in the Page Outline ("Konspekt") instead of raw `{{c1::…}}` /
  `1;;…`** *(proposed by Opus 5.5 in PR #324, 2026-12-14)*
  * **Problem:** The right-hand page outline ("Konspekt") still displays raw cloze syntax like
    `{{c1::gad::zwierzę}}` and `1;;Wisła;;rzeka` instead of stripping syntax to the readable cloze
    answer.
  * **Done when:** Page outline heading/block previews strip Anki/Brulion cloze wrappers to show the
    readable answer text (including Polish diacritics).
  * **Tests:** Vitest unit test covering `{{c1::…}}`, `{{c1::…::hint}}`, and `1;;…;;…` in the page
    outline.

* **Stabilize Windows restart idle wait in `tests/desktop/block-comments.test.mjs:149`** *(observed
  twice on Windows CI runners in PR #304 and PR #325, 2026-12-14)*
  * **Problem:** `after a restart the badges and the block's comments are read from the files`
    (`tests/desktop/block-comments.test.mjs:149`) intermittently fails on GitHub Actions Windows
    runners with `Error [ControlError]: waitFor: timeout: The condition did not hold within 15000 ms`
    (`details: { idle: false, route: { view: 'journal' } }`) even on unrelated PRs.
  * **Done when:** Diagnose why WebView2 stays `idle: false` past 15 s right after restart in
    `block-comments.test.mjs` (or adjust the post-restart readiness wait / idle signal cleanly) so
    Windows Desktop E2E no longer flakes on this test.
  * **Tests:** Repeated runs of `tests/desktop/block-comments.test.mjs` plus `Desktop E2E (Windows)`
    in CI.

* **Report `io_error` from `Current::read_error` in read-only `brulion-cli` commands and remove
  `readable_or_absent` workaround** *(proposed by Opus 5.5 in PR #323, 2026-12-14)*
  * **Problem:** Read-only `brulion-cli` commands (`pages.rs:370`, `clip.rs:217,1031,1912`,
    `tools.rs:236`, `app.rs:684`, `extensions.rs:1093`) still check only `Current::exists` or read
    `.text` without checking `Current::read_error`, so `brulion-cli page read` on a `chmod 200`
    note reports `page_not_found` instead of `io_error`; meanwhile `readable_or_absent` in
    `rust/crates/brulion-cli/src/commands/journal.rs:56-77` is now redundant after PR #323.
  * **Done when:** Those `brulion-cli` call sites check `Current::read_error` and return `io_error`,
    and `readable_or_absent` is removed while keeping `capture_into_an_unreadable_day_writes_nothing`.
  * **Tests:** `brulion-cli` tests with a `chmod 200` note (skipped as root) verifying `page read`
    and clip/tool reads return `io_error` and existing unreadable-day capture tests still pass.

* **Wire `BRULION_UPDATE_CHECK=0` compile-time opt-out in `src-tauri/src/platform_desktop.rs`**
  *(proposed by Gemini 4 Neon in PR #336, 2026-12-14)*
  * **Problem:** `packaging/fdroid/io.github.januszbit.brulion.yml:37` and
    `scripts/store-manifests.py:89` pass `BRULION_UPDATE_CHECK=0` at build time for F-Droid and
    Flathub store builds, but `app_check_update` (`src-tauri/src/platform_desktop.rs`) never reads
    `option_env!("BRULION_UPDATE_CHECK")` to disable GitHub release checks.
  * **Done when:** When compiled with `BRULION_UPDATE_CHECK=0`, `app_check_update` (and startup
    update probing) is disabled without network calls, and `docs/ANDROID.md` / `docs/TAURI.md` match.
  * **Tests:** Rust unit tests in `src-tauri` covering default vs compile-time-disabled update check
    helper behavior.

* **Update remaining `docs/WEB.md` references in Rust (`syncsetup.rs`, doc comments) and
  `tests/web/`** *(proposed by Gemini 4 Neon in PR #336, 2026-12-14)*
  * **Problem:** After PR #336 folded `docs/WEB.md` into `docs/WASM.md`, the user-facing error
    message in `rust/crates/brulion-app-io/src/syncsetup.rs:341` still says `See docs/WEB.md.`, and
    comments in `brulion-app-services/src/appshare.rs:2`, `brulion-backup/src/backup.rs:24`,
    `brulion-caldav/src/feed.rs:87`, `brulion-notebook/src/indexcachekeeper.rs:103`,
    `brulion-notebook/src/share.rs:2`, `tests/web/lib/idbfs.mjs:5`, and `tests/web/package.json:4`
    still reference `docs/WEB.md`.
  * **Done when:** All those user-facing strings and comments point to `docs/WASM.md` and
    `grep -rn "docs/WEB\.md" rust/ tests/` is empty.
  * **Tests:** `cargo test --locked -p brulion-app-io` and repo-wide grep check.

* **Rewrite Qt-era `docs/GOOGLE_PLAY.md`, `packaging/fdroid/README.md`,
  `scripts/android-new-keystore.sh`, and fix broken `tests/bench/` links in `docs/PERFORMANCE.md`**
  *(proposed by Gemini 4 Neon in PR #336, 2026-12-14)*
  * **Problem:** `docs/GOOGLE_PLAY.md` still references removed `BRULION_PLAY` CMake options,
    `scripts/android-build.sh`, `.github/workflows/{release,android}.yml`, and Qt/llama.cpp native
    libs; `packaging/fdroid/README.md` still describes building Qt 6.12.0 & OpenSSL 3.5;
    `scripts/android-new-keystore.sh` still prints `.github/workflows/{android,release}.yml` and
    `scripts/android-build.sh`; and `docs/PERFORMANCE.md:4941,4978` link to deleted
    `../tests/bench/{app,mobile}/README.md`.
  * **Done when:** All four files reflect the current Tauri v2/Rust build and workflow setup with
    zero broken links.
  * **Tests:** `bash -n scripts/android-new-keystore.sh`, `shellcheck -S warning`, and markdown
    link verification across the touched docs.

* **Fix `awk` version parsing under `mawk 1.3.4-20240819` in `scripts/release.sh`,
  `scripts/clipper-pack.sh`, and `tests/scripts/tst_release.sh`** *(proposed by Fable 5.2 in PR
  #337, 2026-12-14)*
  * **Problem:** `sub(/".*$/, "")` in `scripts/release.sh:149`, `scripts/clipper-pack.sh:50`, and
    `tests/scripts/tst_release.sh:60` leaves a trailing `"` under `mawk 1.3.4-20240819` (nixpkgs),
    causing `scripts/release.sh` and `tst_release.sh` to fail with `no [workspace.package] version =
    "X.Y.Z" found in rust/Cargo.toml`.
  * **Done when:** All three scripts use a portable awk form (e.g. `sub(/".*/, "")`) that produces
    identical version output under `gawk`, `mawk 1.3.4-20240123`, and `mawk 1.3.4-20240819`.
  * **Tests:** `tests/scripts/tst_release.sh` passing with both system `gawk` and `mawk
    1.3.4-20240819` (`nix shell nixpkgs#mawk`, `awk -> mawk` first on `PATH`).

* **Guard post-await copy timers in `RemotePublishPanel.tsx` and `SettingsAndroidSection.tsx` and
  adopt `useSaveStatus` in `SettingsAndroidSection.tsx`** *(proposed by Gemini 4 Neon in PR #326,
  2026-12-14)*
  * **Problem:** `RemotePublishPanel.tsx:313-321` (`copyUrl`) awaits
    `navigator.clipboard.writeText(url)` and schedules `window.setTimeout(..., 2000)` without
    storing/clearing the timer ID on unmount or checking a mounted ref;
    `SettingsAndroidSection.tsx:480-495` (`handleCopyExample`) clears `copyTimerRef` on unmount but
    lacks a mounted guard after `await navigator.clipboard.writeText(value)` (so unmounting mid-copy
    still schedules a timer), and `SettingsAndroidSection.tsx:236-247` (`savePatch`) does not use
    the shared `useSaveStatus` hook from `SettingsM7Primitives.tsx`.
  * **Done when:** Both copy handlers guard post-await state/timer updates with a StrictMode-safe
    mounted ref and clear/replace their timers on unmount and repeat clicks, and
    `SettingsAndroidSection.tsx` uses `useSaveStatus`.
  * **Tests:** Vitest fake-timer unmount-during-in-flight and repeat-click tests covering both
    components.

* **Fix cascading lone-`\r` + `\n` line merge when removing a property in
  `brulion-markdown::set_block_property`** *(observed in `Rust workspace` CI on PR #330,
  2026-12-14)*
  * **Problem:** `remove_line` (`rust/crates/brulion-markdown/src/blockprops.rs:109-121`) avoids
    merging a lone `\r` on `lines[i - 1]` with an empty `\n` line at `lines[i + 1]` by replacing
    `lines[i - 1].eol` with `lines[i].eol` (`\n`). When `lines[i - 1]` is itself an empty line
    preceded by a lone `\r` (e.g., `content = "- zadanie żółw\r\r  ilość:: 3\n\n"`, `own_end = 2`,
    `key = "ilość"`, `value = ""`), changing `lines[1].eol` from `\r` to `\n` makes `lines[0]`'s
    `\r` meet `lines[1]`'s empty `\n` line, joining them into one `\r\n` (`"- zadanie żółw\r\n\n"`,
    3 lines instead of 4) and failing `set_block_property_keeps_other_bytes`
    (`rust/crates/brulion-markdown/tests/proptests_tokens.rs:325`).
  * **Done when:** Removing a property line after a run of empty lone-`\r` lines never merges two
    surviving lines into one `\r\n` (whether removing one property or multiple duplicate lines),
    while keeping `set_block_property_keeps_other_bytes` invariants (no invented line endings,
    unchanged surrounding text/line count, idempotent writes).
  * **Tests:** Regression unit tests in `rust/crates/brulion-markdown` covering single and chained
    empty `\r` lines before a removed property (including the exact Polish reproducer above) plus
    `cargo test --locked -p brulion-markdown`.

* **Refresh personal dictionary list in open `SettingsEditorSection.tsx` on `vault.changed` (or add
  `spell.removeWord`)** *(proposed by Opus 5.5 in PR #331, 2026-12-14)*
  * **Problem:** `web/src/views/SettingsEditorSection.tsx:48` fetches `spell.getConfig` only on
    mount and ignores `vault.changed` events, while `handleRemoveDictWord` (`:184-190`) sends
    `spell.setConfig { dictionaryWords }` built from that stale client list. If another device or a
    restore/external edit adds a word while Settings → Editor stays open and the user then removes a
    different word, the newly synced word is treated as removed and dropped.
  * **Done when:** `SettingsEditorSection.tsx` re-fetches `spell.getConfig` when the vault changes
    (and/or uses a dedicated `spell.removeWord` RPC in `brulion-app-shell`, regenerating
    `protocol.generated.ts`) so removing a word from an already-open Settings view never drops words
    added externally.
  * **Tests:** Vitest test in `web/src/views/SettingsParityM7.test.tsx` (plus `brulion-app-shell`
    test if adding `spell.removeWord`) simulating an external dictionary change while
    `SettingsEditorSection` is open and removing another word (including Polish diacritics).
