# To do

Actionable engineering backlog for Brulion (100% pure-Rust backend + Tauri v2 + React/TypeScript +
WebAssembly). Currently running in **bug-fix-only mode**: the parallel hourly orchestrator works
through `## Backlog` (bug fixes only) and stops automatically once `## Backlog` is empty and all
open PRs merge. Feature and enhancement items are preserved under `## Deferred Features`.

## Rules for AI agents

* **Bug-fix-only mode (active):** Only dispatch or add verified bugs, regressions, crashes,
  data-loss/sync/concurrency races, security/privacy flaws, or broken packaging/CI defects under
  `## Backlog`. Do not add new features or speculative enhancements while bug-fix-only mode is
  active.
* **Parallel orchestrator ownership:** When running as a parallel worker (`maxConcurrent > 1`), do
  **not** edit `TODO.md` or `docs/MANUAL_CHECKS.md` in your PR; put
  `Implements TODO: <exact item title>` at the top of the PR body and list any verified out-of-scope
  bug follow-ups under `## Follow-up TODO Proposals`. The orchestrator updates `TODO.md` centrally
  after PRs merge.
* **Respect settled decisions:** Read `docs/DECISIONS.md` first. Never propose dropped or paused
  directions (C++/Qt/QML/CMake, `atrament-rs`, model fine-tuning, PR #55 Nix compiler flags).
* **Keep this list 100% agent-executable:** Put physical-device checks, store submissions,
  code-signing, and real third-party account checks in `docs/MANUAL_CHECKS.md` instead.

## Backlog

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

* **Wire `BRULION_UPDATE_CHECK=0` compile-time opt-out in `src-tauri/src/platform_desktop.rs` (and
  disable update checks in Play builds)** *(proposed by Gemini 4 Neon in PR #336, extended by Fable
  5.2 in PR #391, 2026-12-14)*
  * **Problem:** `packaging/fdroid/io.github.januszbit.brulion.yml:37` and
    `scripts/store-manifests.py:89` pass `BRULION_UPDATE_CHECK=0` at build time for F-Droid and
    Flathub store builds, and `docs/PRIVACY.md` states Google Play builds do not check GitHub for
    updates, but `app_check_update` (`src-tauri/src/platform_desktop.rs`) never reads
    `option_env!("BRULION_UPDATE_CHECK")` and `scripts/tauri-android-build.sh` (`BRULION_ANDROID_PLAY=1`)
    does not set it.
  * **Done when:** When compiled with `BRULION_UPDATE_CHECK=0` (including Play builds),
    `app_check_update` (and startup update probing) is disabled without network calls, and
    `docs/ANDROID.md` / `docs/TAURI.md` match.
  * **Tests:** Rust unit tests in `src-tauri` covering default vs compile-time-disabled update check
    helper behavior.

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

* **Include German date and recurrence hints in `brulion-cli` help and error messages** *(proposed
  by Opus 5.5 in PR #340, 2026-12-14)*
  * **Problem:** `rust/crates/brulion-cli/src/registry/defs.rs` still says `(Polish or English)`
    for `capture`'s `text` argument (`:581`) and `date`'s summary (`:3138`), and `--every` help
    texts (`:904`, `:1815`, `:1959`) plus `recurrence_not_understood` examples in
    `rust/crates/brulion-cli/src/commands/tasks.rs:154-175` list only Polish/English examples
    (`co tydzień, every weekday`) even though date and recurrence parsing already accept German
    (`jede Woche`, `morgen`, etc.).
  * **Done when:** All those `brulion-cli` help strings and recurrence error examples mention
    German alongside English and Polish.
  * **Tests:** CLI help and error tests in `rust/crates/brulion-cli/tests/args.rs` and
    `tests/commands.rs` covering `capture`, `date`, `--every`, and invalid recurrence errors.

* **Accept German habit state words in `nawyki` (WASM + Luau) and `brulion-cli habit set`**
  *(proposed by Opus 5.5 in PR #340, verified 2026-12-14)*
  * **Problem:** `plugins/nawyki/src/model.rs:45-47` and
    `rust/crates/brulion-extensions/builtin/nawyki.luau:1174-1176` only parse English and Polish
    habit state words (`done`/`zrobione`, `skipped`/`pominięte`, `open`/`brak`), and
    `plugins/nawyki/src/i18n.rs:303`, `rust/crates/brulion-cli/src/registry/defs.rs:1480`, and
    `rust/crates/brulion-cli/src/commands/habits.rs:284` list no German habit state words.
  * **Done when:** Both the WASM `nawyki` plugin and Luau `nawyki.luau` accept German habit state
    words (e.g. `erledigt`, `ja`, `übersprungen`/`uebersprungen`/`abgebrochen`, `offen`/`keine`),
    the German/CLI help and error messages list them, and `nawyki.wasm` + `builtin/SOURCE_SHA256`
    are rebuilt via `scripts/build-wasm-plugins.sh`.
  * **Tests:** `plugins/nawyki` unit tests, `brulion-wasm-plugins` `builtin_freshness`, and
    `brulion-cli` `habit set` integration tests with German words (including umlauts).

* **Validate `X.Y.Z` semver format in `scripts/clipper-pack.sh`** *(proposed by Fable 5.2 in PR
  #355, 2026-12-14)*
  * **Problem:** `scripts/clipper-pack.sh:53` only checks `[[ -n $version ]]`, so a malformed
    version extracted from `rust/Cargo.toml` (such as `0.48.0"` under a broken `awk`) passes
    silently into the zip filename and `manifest.json` instead of failing like `scripts/release.sh`.
  * **Done when:** `scripts/clipper-pack.sh` rejects any `$version` that does not match
    `^[0-9]+\.[0-9]+\.[0-9]+$` with a clear non-zero error.
  * **Tests:** Shell regression test (in `tests/scripts/`) passing a bad version string and
    verifying non-zero exit plus `bash -n` and `shellcheck -S warning scripts/clipper-pack.sh`.

* **Support German checkbox property values (`ja`/`nein`, `wahr`/`falsch`) in `brulion-index`
  queries** *(proposed by Gemini 4 Neon in PR #346, verified 2026-12-14)*
  * **Problem:** `rust/crates/brulion-index/src/queryrun.rs:1007-1010` only parses English and
    Polish checkbox literals (`"true" | "yes" | "tak"` and `"false" | "no" | "nie"`), so German
    property queries like `dringend::ja` or `dringend::nein` compare as text rather than booleans.
  * **Done when:** `queryrun.rs` also recognizes German boolean aliases (`ja`, `wahr` → `true`;
    `nein`, `falsch` → `false`), and `docs/SYNTAX.md` §10 plus `docs/guide/de/Abfragen.md` document
    them.
  * **Tests:** Query execution tests in `rust/crates/brulion-index/tests/propquery_run.rs` covering
    German checkbox literals (`ja`, `wahr`, `nein`, `falsch`, case-insensitive).

* **Wire `brulion_tr::set_translator` to the active UI language across `brulion-app-shell`,
  `src-tauri`, and `src-wasm`** *(proposed by Opus 5.5 in PR #357, 2026-12-14)*
  * **Problem:** No production host calls `brulion_tr::set_translator(brulion_tr::catalog_translator(lang))`
    yet, so Rust `tr!` catalogs (including the Polish/German Todoist import warnings added in PR
    #357) remain English at runtime; `src-tauri/src/cloud_import.rs` also returns hard-coded
    English errors (`"Enter the Todoist API token first."`, etc.), and `docs/RUST.md` (R12/P5) plus
    `rust/crates/brulion-tr/Cargo.toml` still describe Qt's removed `.ts` catalogs.
  * **Done when:** Startup and language-change paths in `brulion-app-shell`, `src-tauri`, and
    `src-wasm` install `brulion_tr::catalog_translator(lang)`, `src-tauri/src/cloud_import.rs`
    uses `brulion-tr` for user-facing messages (with Polish/German entries in `brulion-tr`), and
    `docs/RUST.md` R12/P5 plus `rust/crates/brulion-tr/Cargo.toml` describe the built-in Rust
    catalog.
  * **Tests:** Rust integration tests in `brulion-app-shell`, `src-tauri`, and `brulion-tr`
    verifying switching UI language to `pl`/`de`/`en` updates `tr!` output live (including Todoist
    import warnings/errors).

* **Trigger `tauri-release.yml` `preflight` on `.github/workflows/rust.yml` and
  `.github/workflows/tauri-desktop.yml`, and document `check-desktop-dictionaries.py` in
  `docs/RELEASE_TAURI.md`** *(proposed by Gemini 4 Neon in PR #360, 2026-12-14)*
  * **Problem:** `.github/workflows/tauri-release.yml` `on.pull_request.paths` does not include
    `.github/workflows/rust.yml` or `.github/workflows/tauri-desktop.yml`, so PRs touching only
    those workflows do not automatically run `tests/scripts/tst_pages_workflows.py`; also
    `docs/RELEASE_TAURI.md` does not yet list `scripts/check-desktop-dictionaries.py`, the
    expanded `tauri-desktop.yml` PR triggers, the Windows portable `.zip` dictionaries, or
    `tests/scripts/tst_check_desktop_dictionaries.py` under "Checking Scripts & Workflows Locally".
  * **Done when:** Both workflows are added to `tauri-release.yml` `on.pull_request.paths` (and
    asserted in `tests/scripts/tst_pages_workflows.py`), and `docs/RELEASE_TAURI.md` documents the
    desktop dictionary verification script and test.
  * **Tests:** `python3 tests/scripts/tst_pages_workflows.py .` and PyYAML validation of
    `.github/workflows/tauri-release.yml`.

* **Match Rust `tabs.open` target identity and `tabs.close` pinned/localized semantics in
  `web/src/rpc/transports/mock.ts`** *(proposed by Gemini 4 Neon in PR #366, 2026-12-14)*
  * **Problem:** `tabs.open` (`web/src/rpc/transports/mock.ts:6072-6076`) deduplicates tabs only by
    `destination` and `pageId`, ignoring `extensionId`, `viewId`, `baseId`, `canvasId`, `filePath`,
    and `url` (unlike Rust `same_target` in `rust/crates/brulion-app-shell/src/shell.rs`), so
    opening two distinct custom extension views or PDFs in mock transport collapses them into one
    tab; `tabs.close` (`:6112-6125`) does not refuse closing pinned tabs and hardcodes `'Dziennik'`
    as the last-tab fallback title regardless of `settings.language`.
  * **Done when:** `mock.ts`'s `tabs.open` matches Rust `same_target` target identity and
    `tabs.close` refuses closing pinned tabs and localizes the fallback journal tab title across
    `en`/`pl`/`de`.
  * **Tests:** Unit tests in `web/src/rpc/client.test.ts` covering distinct extension/PDF tabs,
    pinned tab close refusal, and localized fallback journal titles (`en`/`pl`/`de`).

* **Reload agent threads after in-app sync updates `.brulion/chats/*.json` and guard
  `persist_agent_thread` against clobbering newer disk state** *(proposed by Opus 5.5 in PR #359,
  2026-12-14)*
  * **Problem:** `merge_refreshed_agent_threads` in `rust/crates/brulion-app-shell/src/shell.rs`
    only runs on vault mount/refresh and external file-watcher batches — not after in-app sync
    writes `.brulion/chats/*.json` through the vault — and `persist_agent_thread` unconditionally
    rewrites the whole file from memory, so a synced thread can remain hidden until reload or be
    overwritten by stale in-memory state.
  * **Done when:** Sync-driven vault changes under `.brulion/chats/` merge into `agent_threads` via
    `merge_refreshed_agent_threads`, and `persist_agent_thread` avoids clobbering a newer disk
    version.
  * **Tests:** `brulion-app-shell` tests writing a `.brulion/chats/*.json` thread (including Polish
    diacritics), triggering sync-source change application, checking `agents.list`, and verifying
    persist does not clobber a newer on-disk revision.

* **Handle `.brulion/chats/*.conflict-*.json` conflict copies in `brulion-app-shell`** *(proposed
  by Opus 5.5 in PR #359, 2026-12-14)*
  * **Problem:** `load_persisted_agent_threads` (`rust/crates/brulion-app-shell/src/shell.rs:6026`)
    deduplicates `.brulion/chats/*.json` by `thread.id` in arbitrary `read_dir` order, so a
    `<id>.conflict-<device>-<stamp>.json` copy carrying the same `thread.id` can either hide the
    original thread or disappear silently.
  * **Done when:** Original chat files deterministically win over `.conflict-*.json` copies, and
    chat conflict copies are preserved/surfaced (as separate entries and/or counted in conflict
    status) so neither version is lost.
  * **Tests:** `brulion-app-shell` tests with both `x.json` and
    `x.conflict-telefon-20261214-101010.json` (with Polish content) verifying deterministic primary
    selection and visibility of both versions.

* **Apply editor input rules (`->` → `→`, `--`, `...`) reliably during fast typing and
  `brulion-cli app type`** *(proposed by Fable 5.2 in PR #369, 2026-12-14)*
  * **Problem:** `handleDraftChange` (`web/src/shell/BlockItem.tsx:1131-1135`) evaluates input rules
    asynchronously (`evaluateInputRule`) and drops the replacement whenever `cur !== val`, so
    typing `a -> b` rapidly or via `brulion-cli app type "a -> b"` misses the replacement once the
    following character arrives before the RPC resolves.
  * **Done when:** `BlockItem.tsx` applies a resolved input rule at its original range even when
    only trailing text was typed after the trigger (adjusting the caret cleanly without corrupting
    edits made at or before the matched span).
  * **Tests:** Vitest tests in `web/src/shell/` simulating fast typing during an in-flight
    `evaluateInputRule` promise and a desktop E2E case typing `a -> b`, `--`, and `...` via
    `app type`.

* **Preserve keystrokes typed immediately after `Enter` while a block split focuses the new block**
  *(proposed by Fable 5.2 in PR #369, 2026-12-14)*
  * **Problem:** Pressing `Enter` in a block (`BlockOutliner.tsx` `handleSplitBlock` /
    `BlockItem.tsx` focus effect) leaves the old block mounted for ~40–55 ms until `editor.command`
    and refresh complete and the passive effect focuses the new block, causing fast real typing
    (≤30 ms between keys) right after `Enter` to lose leading characters of the new block.
  * **Done when:** Keystrokes typed between `Enter` and the new block's focus are preserved and
    land in the new block cleanly (including Polish diacritics).
  * **Tests:** Vitest tests in `web/src/shell/` typing characters into `BlockOutliner` while
    `splitBlock` is still pending and verifying all characters appear in the newly created block.

* **Wire `brulion-app-io`'s `ConflictResolver` into `brulion-app-shell`'s `conflicts.resolve`**
  *(proposed by Fable 5.2 in PR #373, verified 2026-12-14)*
  * **Problem:** `ConflictResolver` (`rust/crates/brulion-app-io/src/conflictresolver.rs`) is not
    called by `brulion-app-shell`; `conflicts.resolve` in
    `rust/crates/brulion-app-shell/src/workspace_tools.rs:410-545` treats every conflict as plain
    text and deletes resolved conflict copies via `vault.remove_permanently` instead of supporting
    drawing (`.svg`/`.excalidraw.md`) and `.canvas` merges with `History` base selection and moving
    resolved copies to `.trash/`.
  * **Done when:** `conflicts.list` and `conflicts.resolve` in `brulion-app-shell` delegate
    drawing, canvas, and text conflict merging to `ConflictResolver` (or share its merge + `.trash/`
    preservation behavior) without regressing comment conflict handling.
  * **Tests:** `brulion-app-shell` RPC tests covering drawing, `.canvas`, and Markdown conflicts
    (with Polish filenames/content), asserting merged output and `.trash/` preservation of the
    conflict copy.

* **Close autocomplete listbox cleanly and support `Alt+Enter` wiki-link follow in `BlockOutliner`'s
  append ghost row** *(proposed by Gemini 4 Neon in PR #376, verified 2026-12-14)*
  * **Problem:** `outliner-append-input` (`web/src/shell/BlockOutliner.tsx:2317-2450, 3045-3056`)
    still uses `requestAnimationFrame` + `onKeyUp` `setAppendCaret` (same stale-query listbox race
    fixed in `BlockItem.tsx` by PR #376), only strips trailing `]]` for `wikilink` (not
    `heading`/`blockref`/`macro`), and lacks `Alt+Enter` wiki-link navigation.
  * **Done when:** `applyAppendAutocompleteOption` updates caret synchronously without stale
    `keyup`/`select` races, strips closing delimiters cleanly across trigger kinds, and supports
    `Alt+Enter` to commit and follow a `[[Link]]` at the caret.
  * **Tests:** Vitest tests in `web/src/shell/` covering `outliner-append-input` autocomplete
    selection (`Enter`/`Tab`/click) and `Alt+Enter` link following (including Polish page titles).

* **Add deduplicated `onClick` fallback to `SlashMenu` option buttons** *(proposed by Gemini 4 Neon
  in PR #376, verified 2026-12-14)*
  * **Problem:** `web/src/shell/SlashMenu.tsx:298-301` handles option selection only on
    `onMouseDown` with no `onClick` fallback, so programmatic or accessibility `click` activations
    do not trigger `onSelect`.
  * **Done when:** `SlashMenu` option buttons accept both mouse-down and `click` activations while
    deduplicating a single pointer interaction so `onSelect` fires once.
  * **Tests:** Vitest test in `web/src/shell/` verifying both `mouseDown` + `click` (fires once)
    and bare `click` (fires once) on `SlashMenu` options.

* **List and resolve `.brulion/config.conflict-*.json` (and `.brulion/chats/*.conflict-*.json`)
  conflict copies in Sync Center and sync conflict detectors** *(proposed by Gemini 4 Neon in PR
  #378, verified 2026-12-14)*
  * **Problem:** When `.brulion/config.json` has a conflicting edit on the same JSON key,
    `brulion-github` (`reposync.rs`) and `brulion-sync` (`syncrun.rs`) write
    `.brulion/config.conflict-<device>-<stamp>.json` (and Syncthing writes
    `.brulion/config.sync-conflict-*.json`). Because `Vault::files()` excludes `.brulion/**` and
    `Vault::notebook_data_files()` (`rust/crates/brulion-vault/src/vault.rs:2089`) only lists
    exact paths in `NOTEBOOK_SETTINGS_FILES` plus `.brulion/comments/*.md`, conflict copies of
    `.brulion/config.json` (and `.brulion/chats/*.json`) remain invisible to `conflicts.list`,
    `count_conflict_copies`, `brulion-github`'s `has_conflict_copy`/`conflicts_pending`, and
    `brulion-sync`'s `find_conflict_copy`.
  * **Done when:** `brulion-vault` surfaces conflict copies of `.brulion/config.json` and
    `.brulion/chats/*.json` so `conflicts.list`, `conflicts.resolve` (reloading vault config/chat
    threads cleanly after resolution and trashing the resolved copy), `brulion-github`, and
    `brulion-sync` all detect and resolve them without duplicate copies.
  * **Tests:** `brulion-vault`, `brulion-github`, `brulion-sync`, and `brulion-app-shell` tests
    covering `.brulion/config.conflict-GitHub-*.json` and `.brulion/chats/*.conflict-*.json`
    detection and resolution (including Polish text).

* **Catch async rejections from Tauri `unlisten()` teardown wrappers in `web/src/rpc/nativeBridge.ts`**
  *(observed in CI `Web frontend` on PR #392, verified 2026-12-14)*
  * **Problem:** Tauri's `listen(...)` returns an async `UnlistenFn` (`_unlisten` in
    `@tauri-apps/api/event.js:100` reads `window.__TAURI_EVENT_PLUGIN_INTERNALS__.unregisterListener`),
    so `try { unlisten?.(); } catch {}` in `web/src/rpc/nativeBridge.ts:4908` (and any sibling
    `unlisten` wrappers) fails to catch async Promise rejections when internals are absent during
    teardown, causing flaky `Unhandled Rejection: Cannot read properties of undefined (reading
    'unregisterListener')` failures in Vitest (`Wave2WorkerBRegressions.test.tsx`).
  * **Done when:** Every Tauri `unlisten` cleanup wrapper in `web/src/rpc/nativeBridge.ts` safely
    handles Promise rejections (`void Promise.resolve(unlisten?.()).catch(() => {})` or equivalent).
  * **Tests:** Vitest test in `web/src/rpc/` invoking the returned unsubscribe callback when
    `window.__TAURI_EVENT_PLUGIN_INTERNALS__` is undefined and asserting zero unhandled rejections.

* **Fix Google Play package ID, manifest guard, and sticky `applicationIdSuffix` in
  `scripts/tauri-android-build.sh` and `tauri-android.yml`** *(proposed by Fable 5.2 in PR #391,
  verified 2026-12-14)*
  * **Problem:** `BRULION_ANDROID_PLAY=1` (`scripts/tauri-android-build.sh:762`) copies
    `android/play/AndroidManifest.xml` without applying `io.github.januszbit.brulion.play` (nor does
    `.github/workflows/tauri-android.yml` expose an `id_suffix` / `.play` default on `play=true`),
    and `scripts/tauri-android-build.sh:777` injects `applicationIdSuffix` only when absent, leaving
    a sticky suffix in a reused `src-tauri/gen/android` directory when switching flavors.
  * **Done when:** Play builds produce `io.github.januszbit.brulion.play` (label `"Brulion"`)
    locally and in CI, `tauri-android-build.sh` replaces/removes `applicationIdSuffix` and label
    cleanly on every run (`.dev` → none → `.play`), and Play packaging refuses bundles containing
    `MANAGE_EXTERNAL_STORAGE`/`USE_EXACT_ALARM` or the wrong package ID.
  * **Tests:** `tests/scripts/tst_tauri_android_helpers.sh` covering Gradle suffix transitions and
    Play manifest/package validation.

* **Fix dead "Full policy" link in `web/src/views/SettingsM7Dialogs.tsx:798`** *(proposed by Fable
  5.2 in PR #391, verified 2026-12-14)*
  * **Problem:** `web/src/views/SettingsM7Dialogs.tsx:798` opens
    `https://github.com/janusz-bit/brulion/blob/main/PRIVACY.md` (404), whereas the file lives at
    `docs/PRIVACY.md` (and is published at `https://janusz-bit.github.io/brulion/privacy.html`).
  * **Done when:** The button opens the live privacy policy URL (`docs/PRIVACY.md` or
    `https://janusz-bit.github.io/brulion/privacy.html`, matching `docs/GOOGLE_PLAY.md` /
    `docs/PRIVACY.md`).
  * **Tests:** Vitest test for the privacy dialog verifying the opened URL.

* **Update Qt-era `nix/packages/android-sign.nix` to Tauri v2 signing env vars and docs** *(proposed
  by Fable 5.2 in PR #391, verified 2026-12-14)*
  * **Problem:** `nix/packages/android-sign.nix` still references removed `nix build
    .#brulion-android` / `scripts/android-build.sh` and reads the keystore password only from
    `QT_ANDROID_KEYSTORE_STORE_PASS` instead of `ANDROID_KEYSTORE_PASSWORD` /
    `PLAY_UPLOAD_KEYSTORE_STORE_PASS`.
  * **Done when:** `nix/packages/android-sign.nix` supports `ANDROID_KEYSTORE_PASSWORD` and
    `PLAY_UPLOAD_KEYSTORE_STORE_PASS` (keeping optional fallback if helpful), updates its header and
    usage text to Tauri v2, and passes `nix flake check --no-build` and `pre-commit` (`nixfmt`,
    `statix`, `deadnix`).
  * **Tests:** Shell/Nix test checking `nix build .#brulion-android-sign` and verifying `--help` /
    env var resolution.

* **Exclude Android keychain secrets from Android cloud backup and align `docs/PRIVACY.md` with
  actual Android permissions** *(proposed by Fable 5.2 in PR #391, verified 2026-12-14)*
  * **Problem:** `docs/PRIVACY.md` claims secrets are excluded from Android's automatic backup and
    lists `RECORD_AUDIO` / `MODIFY_AUDIO_SETTINGS` + on-device models, whereas the shipped Android
    manifest omits `android:allowBackup`/`dataExtractionRules`/`fullBackupContent` (leaving
    `src-tauri/src/keychain.rs`'s secrets file eligible for default Android backup) and neither
    requests audio recording permissions nor ships on-device models on Android.
  * **Done when:** Android manifest/backup rules exclude secrets from cloud/device backup, and
    `docs/PRIVACY.md` accurately matches the real Android manifest permissions and capabilities (or
    adds the needed manifest declarations consistently).
  * **Tests:** Android manifest/backup-rules check test in `tests/scripts/` (or `src-tauri` test)
    verifying secrets exclusion and permission alignment with `docs/PRIVACY.md`.

* **Keep `packaging/fdroid/io.github.januszbit.brulion.yml`, `targetSdkVersion` docs, and script
  test inventories in sync** *(proposed by Fable 5.2 in PR #391, verified 2026-12-14)*
  * **Problem:** `packaging/fdroid/io.github.januszbit.brulion.yml` is still pinned to `0.43.0` /
    Rust `1.99.0` (while `src-tauri/rust-toolchain.toml` pins `1.100.0`), `docs/ANDROID.md` and
    `src-tauri/plugins/brulion-android/build.gradle.kts` say API 36 while v0.48.0 packages report
    `targetSdkVersion` 37, and `CLAUDE.md` / `docs/ANDROID.md` / `docs/RELEASE_TAURI.md` do not yet
    list `tests/scripts/tst_android_new_keystore.sh`.
  * **Done when:** `packaging/fdroid/io.github.januszbit.brulion.yml` is synchronized (with version
    and toolchain checks in `scripts/sync-versions.py` or a script test), `compileSdk`/`targetSdk`
    is consistent across Gradle config and `docs/ANDROID.md`, and `CLAUDE.md` / `docs/ANDROID.md` /
    `docs/RELEASE_TAURI.md` list `tests/scripts/tst_android_new_keystore.sh`.
  * **Tests:** `scripts/sync-versions.py --check`, `tests/scripts/tst_sync_versions.py`, and
    `tests/scripts/tst_android_new_keystore.sh`.

* **Render cloze answers in deck note headings/callout titles/footnote definitions and avoid
  splitting inline Markdown in `outline_headings`** *(proposed by Fable 5.2 in PR #384, verified
  2026-12-14)*
  * **Problem:** In a flashcard deck note (`#fiszki`), `web/src/shell/BlockItem.tsx` only passes
    `flashcardDeck` to `<InlineMarkdown>` on plain blocks (`:2324`), omitting it on headings
    (`:2173`), footnote definitions (`:2204`), and callout titles (`:2263`), and reading-mode
    headings in `web/src/views/PageView.tsx` also omit it; additionally,
    `EditorSession::outline_headings` (`rust/crates/brulion-app-shell/src/editor.rs:1010`)
    truncates raw fallback lines at 64 chars (`truncate_chars(clean, 64)`), which can cut through
    `{{c1::…}}` / `[[…]]` syntax mid-token.
  * **Done when:** Headings, footnote definitions, and callout titles in both the outliner and
    reading view render cloze answers cleanly when in a deck note (respecting `foldersAsDecks` if
    available), and `outline_headings` does not slice inline Markdown tokens in half.
  * **Tests:** Vitest tests for deck-note heading/callout/footnote cloze rendering in outliner and
    reading view, plus Rust unit tests in `brulion-app-shell` for long Polish cloze lines in
    `outline_headings`.

* **Queue shell `open`/`navigate` IPC actions received before `store.ready` in
  `web/src/shell/useNativeAppEvents.ts`** *(proposed by Fable 5.2 in PR #390, verified 2026-12-14)*
  * **Problem:** `handleIpcAction` (`web/src/shell/useNativeAppEvents.ts:147-149`) returns early
    when `!store.ready`, while the shell has already answered `ok`, so `brulion-cli app open <page>`
    or `navigate` sent right after app startup is silently dropped.
  * **Done when:** Pre-ready IPC `open`/`navigate` actions are queued and replayed once the store
    becomes ready (matching how `handleDeepLink`/`takeKeptLinks` already keep early deep links).
  * **Tests:** Vitest test in `AppShellNativeEvents.test.tsx` (action emitted before `ready` is
    applied once `ready`), plus a desktop E2E check sending `navigate` right after socket startup.

## Deferred Features (paused — bug-fix-only mode)

Feature, enhancement, performance-optimization, and non-bug polish items intentionally paused
while the orchestrator finishes bug fixes under `## Backlog` and terminates.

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

* **Extend `documented_events_and_commands_match_the_code` in `src-tauri/src/lib.rs` to cover all
  registered Tauri commands and events** *(proposed by Gemini 4 Neon in PR #361, verified
  2026-12-14)*
  * **Problem:** `documented_events_and_commands_match_the_code` (`src-tauri/src/lib.rs:968`) only
    checks an older subset of Tauri commands and events against `docs/TAURI.md`, omitting newer
    registered commands (`code_pty_*`, `code_git_remote_op`..`code_open_preview_window`,
    `docscan_*`, `pdf_render_page`/`pdf_search_text`/`pdf_add_visual_annotation`, etc.) and events
    (`brulion:sync-progress`, `brulion://terminal-output`, automation/supervisor events).
  * **Done when:** `documented_events_and_commands_match_the_code` asserts every command in
    `tauri::generate_handler![...]` and every emitted event constant is documented in
    `docs/TAURI.md` (and documents any currently undocumented command/event in `docs/TAURI.md`).
  * **Tests:** `cargo test --manifest-path src-tauri/Cargo.toml --locked documented_events_and_commands_match_the_code`
    (verified failing when a command or event name is removed from `docs/TAURI.md`).

* **Report the focused editor's selection in the remote control's item description** *(proposed by
  Fable 5.2 in PR #341, 2026-12-14)*
  * **Problem:** `describe()` in `web/src/shell/ipcDomBridge.ts` reports an item's text and
    geometry but omits `selectionStart`/`selectionEnd`, so `tests/desktop/` can only infer the
    editor caret position indirectly by typing a marker character.
  * **Done when:** `app state`'s `focusedItem` (and `find` items) for `<textarea>` / `<input>`
    elements include `selection: { start, end }`, and `docs/CLI.md` ("Remote control") documents
    both `selection` and `app type` waiting after keys handled by the page (from PR #369).
  * **Tests:** Vitest tests in `web/src/shell/ipcDomBridge.test.tsx` and a desktop E2E test in
    `tests/desktop/` reading `focusedItem.selection`.

* **Share one inline token regex between `InlineMarkdown.tsx` and `clickCaretOffset.ts`** *(proposed
  by Fable 5.2 in PR #341, 2026-12-14)*
  * **Problem:** `web/src/shell/clickCaretOffset.ts` duplicates `InlineMarkdown.tsx`'s inline token
    regex (`INLINE_TOKEN_RE`) with a source-text comparison test keeping them in sync.
  * **Done when:** `InlineMarkdown.tsx` exports the shared inline token expression (or source
    offset metadata) used directly by `clickCaretOffset.ts`, removing the duplicated regex and
    text-comparison test.
  * **Tests:** `npm --prefix web run check` with `web/src/shell/clickCaretOffset.test.tsx` and
    `web/src/shell/BlockItemCaret.test.tsx` green.

* **Document `--remap-path-prefix` for user-built WASM plugins in `docs/WASM-PLUGINS.md`**
  *(proposed by Opus 5.5 in PR #381, verified 2026-12-14)*
  * **Problem:** The user plugin build step in `docs/WASM-PLUGINS.md:208` runs plain
    `cargo build --release --target wasm32-unknown-unknown` without `--remap-path-prefix`, so a
    plugin shared with others embeds the author's local home/checkout/Cargo paths in panic strings.
  * **Done when:** `docs/WASM-PLUGINS.md` (and `plugins/example-hello` `.cargo/config.toml` if
    appropriate) documents `--remap-path-prefix` so user-built `.wasm` plugins avoid leaking local
    paths.
  * **Tests:** Build `plugins/example-hello` with the documented command and verify no `$HOME` or
    checkout path strings remain in the resulting `.wasm`.

* **Teach `brulion-sync`'s `syncthing_live_conflict_merge_drawings_and_notes` about `.canvas`
  conflicts** *(proposed by Fable 5.2 in PR #373, verified 2026-12-14)*
  * **Problem:** `syncthing_live_conflict_merge_drawings_and_notes`
    (`rust/crates/brulion-sync/tests/syncthing_live.rs:516`) asserts exactly three conflicts and
    treats every non-drawing conflict as a Markdown note, forcing `scripts/syncthing-conflict-test.sh:495`
    to strip `Tablice/` into a temporary `sync-view` copy before running it.
  * **Done when:** `syncthing_live_conflict_merge_drawings_and_notes` accepts the `.canvas`
    conflict (merging it with `brulion_canvas::merge_canvas_files`) and
    `scripts/syncthing-conflict-test.sh` passes the device's vault folder directly without
    stripping `Tablice/`.
  * **Tests:** `scripts/syncthing-conflict-test.sh` locally and `.github/workflows/integration-sync.yml`
    in CI.
