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

* **Split the browser-only parity layer and the remote control's DOM bridge out of the Tauri entry
  chunk** *(proposed by Opus 5.5 while speeding up the cold start, 2026-12-14)*
  * **Problem:** The Vite entry chunk (`index-*.js`, 1.21 MB) carries
    `web/src/rpc/browserParity.ts` (~65 kB of source: WebDAV/AI/GitHub/CalDAV over `fetch`, TF-IDF
    search, PDF parsing for the browser build), re-exported by `web/src/rpc/index.ts` and imported by
    `nativeBridge.ts`, and `web/src/shell/ipcDomBridge.ts` + `ipcDomInput.ts` (~87 kB, used only when
    the desktop remote control is on), imported statically by `shell/useNativeAppEvents.ts`. A
    Tauri start (Android especially) parses them without using them. The single 774 kB stylesheet
    (`web/src/main.tsx` imports 20 CSS files) is render-blocking as well.
  * **Done when:** The browser parity layer is loaded with `import()` only on the WASM/browser path
    and the DOM bridge only when the remote control starts; the entry chunk shrinks accordingly
    (sizes before/after in docs/PERFORMANCE.md); view-specific CSS (Settings, Agents, PDF/gym,
    automation) moves to the lazy chunks that use it where the selectors allow.
  * **Tests:** Vitest: the remote-control bridge starts after its dynamic import, browser parity
    calls still work in the WASM transport tests; `npm --prefix web run build` sizes; desktop E2E
    `remote-control.test.mjs`; Playwright `scripts/web-test.sh` for the browser build.

* **Browser build: never overwrite an unread or unrestorable notebook snapshot, and guard against
  two tabs** *(proposed by Fable 5.2 audit, 2026-12-13)*
  * **Problem:** In the WASM build the whole notebook is one IndexedDB snapshot.
    `createIndexedDbStorage().load()` (`web/src/rpc/wasmPersistence.ts:288-309`) swallows IndexedDB
    open/read errors and returns `null`, which `attachWasmSnapshotPersistence` (`:456-479`) treats
    as "empty"; a snapshot that `import_snapshot_json` rejects (`src-wasm/src/bridge.rs:372-381`,
    e.g. any `SNAPSHOT_VERSION` mismatch) becomes `restoreStatus = 'corrupt'` (`:475`). In both
    cases the app boots the demo notebook, nobody reads `restoreStatus`
    (`web/src/rpc/wasmLoader.ts:189-190`), and the first edit saves the demo notebook over the
    user's stored one. `wasmPersistence.test.ts:602-618` pins this ("still persists later edits").
    There is also no cross-tab coordination (no `BroadcastChannel`, Web Locks or `storage` listener
    in `web/src`): two tabs each hold a full in-memory vault and the last one to save silently
    discards the other's edits.
  * **Done when:** A failed load or a rejected import blocks all saving until the user chooses;
    the stored snapshot is kept under a separate key and offered as a download; the shell shows a
    localized (en/pl/de) recovery dialog with "Download the stored notebook", "Retry" and "Start
    fresh"; `load()` distinguishes "nothing stored" from "could not read"; a second tab is either
    read-only with a notice or takes over through a Web Lock with the first tab reloading its
    snapshot, so no tab saves a vault older than the stored one; `docs/WASM.md` describes it.
  * **Tests:** Vitest in `wasmPersistence.test.ts` (failing IndexedDB open/read, unsupported
    version, corrupt JSON: the stored value is unchanged after later edits; the pinned test
    replaced); a `src-wasm` test that a rejected import leaves the in-memory vault untouched;
    Playwright in `tests/web/wasm-app.e2e.mjs` with two pages in one context editing different
    notes, then a reload showing both edits, and a seeded unsupported snapshot showing the dialog.

* **Guard whole-page writes against stale content (`page.write` compare-and-swap, AI "Apply",
  Android share)** *(proposed by Fable 5.2 audit, 2026-12-13)*
  * **Problem:** Block edits are protected by `baseText`, but `page.write` replaces the file
    unconditionally (`PageWriteParams`, `rust/crates/brulion-app-shell/src/protocol.rs:1111-1116`;
    `shell.rs:4163`). Callers write content computed from an old read: (1) AI proposals keep
    `before` (`src-tauri/src/ai.rs:1974-1991`) but `ApplyProposedChangeArgs` (`:2526-2534`) drops
    it and `apply_proposed_change_on_backend` (`:2610-2614`) overwrites the note with `after`, as
    does the browser path (`web/src/store/appStore.ts:4905-4921`), so applying a proposal after
    the note changed reverts those changes; (2) Android share to "current page" appends to
    `activePage.content` from the store (`web/src/shell/AndroidPlatformBridge.tsx:346-354`), which
    is re-read only while the page view is showing (`appStore.ts:2744-2755`); (3) share to the
    journal turns a failed `page.read` into `existingContent = ''` and then writes only the new
    bullet over an existing day (`AndroidPlatformBridge.tsx:383-399`); (4) the share toast's Undo
    writes the old full content back (`:432-437`), dropping anything typed since.
  * **Done when:** `page.write` accepts an optional `baseContent` (or content hash) and returns a
    typed `conflict` error with the current content when the note differs; `protocol.generated.ts`
    is regenerated; AI Apply sends `before` and on conflict shows a localized "the note changed"
    state with a re-diff instead of writing; share-to-page and share-to-journal append through a
    Rust-side operation (a new `page.append`, or `quick_capture`, `shell.rs:963`) that reads and
    writes under the backend lock and fails rather than writing when the read fails; Undo removes
    only the appended text; `docs/TAURI.md` documents the contract.
  * **Tests:** `brulion-app-shell` tests for `page.write` with matching, mismatching and absent
    base (Polish text, CRLF, encrypted notes); `src-tauri` tests that
    `apply_proposed_change_on_backend` refuses a changed note; Vitest for the AI conflict state and
    the Android share paths (stale store page, failing `page.read`, Undo after a later edit);
    desktop E2E: propose, edit the note, apply, expect a conflict and intact text.

* **Fix browser WebDAV sync: keep folders, list every directory, propagate deletions, resolve
  conflicts** *(proposed by Fable 5.2 audit, 2026-12-13)*
  * **Problem:** `browserRunWebdavSync` (`web/src/rpc/browserParity.ts:494-760`) is a separate
    TypeScript sync engine with data-damaging gaps: (1) a remote-only `Projekty/Plan.md` is created
    with `page.create({ title })` and no folder (`:697-717`), landing at the vault root; the next
    run uploads that root copy as a new remote file and tries to create the nested note again;
    (2) listing stops after `MAX_DIRS = 64` directories (`:377-379`), so notes beyond that count as
    "not on the server" and are uploaded without `If-Match` (`:674-676`), overwriting newer remote
    versions; (3) deletions never propagate (`deleted: 0`), so deleted notes come back from the
    other side; (4) a both-sides-changed note only increments `conflicts` (`:645`) on every run
    with no merge or conflict copy; (5) only `.md` files sync (`:335`), so attachments never
    arrive. The only test covers the E2EE refusal (`deepAuditRpcRegression.test.ts:50`).
  * **Done when:** Browser sync either drives the Rust `brulion-sync` engine through a fetch-based
    transport or the TypeScript engine is fixed so that: remote paths map to the same vault paths
    (folders and journals included, Polish names), listing has no silent cap (an explicit error
    past a limit), uploads of files believed new use `If-None-Match: *`, deletions are tracked
    with a base listing and confirmed through the existing deletion-guard dialog, conflicts
    produce a merge or a `sync-conflict` copy, and attachments sync or are reported as skipped.
    Two consecutive runs with no changes transfer nothing.
  * **Tests:** Vitest against an in-memory fake WebDAV `fetch` (nested folders, more than 64
    directories, delete on each side, both-sides edit, `412`, idempotent second run, `ąćęłńóśźż`
    names); Playwright in `tests/web/` against a small Node WebDAV fixture server, checking the
    tree after two runs and after a remote delete.

* **Stop the RPC storm and the whole-vault word count after every editor command** *(proposed by
  Fable 5.2 audit, 2026-12-13)*
  * **Problem:** One editor command on a page (Enter, Tab, a task toggle, a blur that saves a
    draft) costs about 25 RPCs through the single `Mutex<AppBackend>`: `runEditorCommand` issues 8
    derived calls (`web/src/store/appStore.ts:3635-3651`), and the `vault.changed` event the same
    command emits triggers an uncoalesced `refreshCoreData()` (`:2194-2198`) with 9 more
    (`:2680-2712`) plus 7 for the open page including a second `page.read` (`:2744-2755`). Two of
    them are `stats.summary`, whose vault half runs `count_markdown` over every Markdown file
    (`rust/crates/brulion-app-shell/src/lifecycle.rs:867-884`), so each command costs time
    proportional to the whole notebook. This is worst on Android and in the WASM build.
  * **Done when:** Vault totals are kept incrementally (per-file counts cached by content key and
    updated in `sync_vault_events`), or page stats and vault stats are split so editing asks only
    for page stats; `refreshCoreData` is coalesced (one in flight, one queued) and skips what the
    originating command already refreshed; one editor command on a page causes at most one
    `stats.summary` and no duplicate `tree.list`/`tasks.list`/`tags.list`; the frontend keeps its
    "no roll-back while typing" guarantees (`derivedRefreshSeq`, `ownCommandsRef`).
  * **Tests:** A `brulion-app-shell` test with a counting hook showing that `stats.summary` after
    one edit recounts only the changed file, with totals equal to a full recount (Polish text,
    rename, delete, external change); Vitest counting RPCs per `runEditorCommand` and per burst of
    `vault.changed` events; before/after timings on a generated 5,000-note vault in the PR.

* **Contain render errors: React error boundaries around the app and each view** *(proposed by
  Fable 5.2 audit, 2026-12-13)*
  * **Problem:** `web/src` has no error boundary (`createRoot(rootEl).render(...)` in
    `web/src/main.tsx:47`; no `componentDidCatch`, `getDerivedStateFromError` or
    `onUncaughtError`). In React 19 any exception during render unmounts the whole tree, leaving a
    blank window and losing unsaved block drafts. `src-tauri/src/webview_recovery.rs:1-16` only
    handles a terminated WebView process (Linux). No concrete trigger is known; the gap is the
    missing containment.
  * **Done when:** A root boundary shows a Nocny 2 recovery screen (localized en/pl/de: what
    happened, "Reload", "Copy details") and records the error through `diag_log_event`; each
    destination view, the Inspector, modals and extension views have their own boundary, so a
    failing view shows an inline error with "Try again" while the rail, tabs and editor keep
    working; unsaved block drafts are flushed before the tree is replaced; `createRoot` gets
    `onUncaughtError`/`onCaughtError` hooks that log.
  * **Tests:** Vitest with a component that throws on render (root and per-view boundaries, the
    draft flush, the diagnostics call, recovery after "Try again"); a desktop E2E test that
    injects a throwing view through the `e2e` remote control and checks the rest of the shell
    still answers; before/after screenshots (desktop and phone width) of the recovery screen.

* **PWA: stop serving the previous release's WASM to the new frontend** *(proposed by Fable 5.2
  audit, 2026-12-13)*
  * **Problem:** The service worker serves navigations network-first but everything else
    cache-first (`web/public/sw.js:81-94`), and the WASM pair has fixed names
    (`./wasm/brulion_wasm.js`, `./wasm/brulion_wasm_bg.wasm`, `sw.js:12-15`;
    `web/src/rpc/wasmAutoBoot.ts:84-93`, no version in the URL). On the first visit after a
    release the user gets the new `index.html` and hashed JS bundle with the old cached WASM
    backend until the new worker takes over. Nothing checks that the two match, so RPC methods
    added in the release fail and changed payloads render wrongly.
  * **Done when:** The WASM URLs carry the build id (content hash or `?v=<version+commit>` stamped
    by `scripts/wasm-web-pack.sh`, as it already stamps `CACHE_VERSION` at `:273-275`), or the
    frontend compares its build id with one reported by the WASM shell at boot and on mismatch
    fetches fresh, activates the waiting worker and reloads once (no loop); offline start still
    works from cache; `docs/WASM.md` describes it.
  * **Tests:** Vitest for the specifier and handshake logic (match, mismatch, offline); Playwright
    in `tests/web/`: serve build A, load it, swap the served directory to build B with a different
    build id, reload once and assert the page reports matching ids and a working RPC; offline
    reload still boots.

* **Fix `brulion-markdown` lone-`\r` block property removal joining two lines** *(existing TODO,
  verified by Opus 5.5 & Sonnet 5.5)*
  * **Problem:** `set_block_property` (`rust/crates/brulion-markdown/src/blockprops.rs:161-168`)
    removes a property line sitting between a line ending in a lone `\r` and an empty line ending
    in `\n` by writing `\r\n`, merging the two lines on re-read. `tests/proptests_tokens.rs:294-302`
    currently skips this case with `prop_assume!(!merges)` and `:375-384`
    (`removed_line_between_cr_and_empty_line_joins_them`) pins the buggy output with stale C++
    parity comments.
  * **Done when:** Removing a property line next to a lone `\r` preserves the line boundary and line
    count under `split_lines`, `prop_assume!(!merges)` and the stale C++ comments are removed, and
    the pinned test asserts the non-merging output.
  * **Tests:** `cargo test -p brulion-markdown` including the unrestricted
    `set_block_property_keeps_other_bytes` proptest plus unit tests for `\r`, `\r\n`, `\n`, and
    last-line removal.

* **Include `.brulion/dictionary.txt` and `.brulion/comments/*.md` in backups and GitHub sync**
  *(existing TODO, expanded by Sonnet 5.5 & Opus 5.5)*
  * **Problem:** Because `.brulion` is in `IGNORED_DIRS` (`brulion-util/src/paths.rs:149-150`),
    `brulion-backup` (`backup.rs:530-536`, `archive.rs:795`, `restore.rs:170,261,504`) and
    `brulion-github` (`reposync.rs:127-139,620,885-889`) allowlist only `.brulion/config.json`,
    dropping `.brulion/dictionary.txt` and `.brulion/comments/*.md` (unlike `brulion-sync`, which
    already includes `NOTEBOOK_SETTINGS_FILES` and comment paths).
  * **Done when:** Backup creation, archive validation, restore, and GitHub repo sync carry
    `NOTEBOOK_SETTINGS_FILES` (including `.brulion/dictionary.txt`) and `.brulion/comments/*.md`
    without weakening zip-slip or ignored-path protections; GitHub sync merges
    `.brulion/dictionary.txt` as a sorted line union rather than a plain 3-way text merge.
  * **Tests:** Round-trip backup/restore tests in `brulion-backup`, concurrent two-sided dictionary
    & comment sync tests in `brulion-github`, and a desktop E2E test verifying restored dictionary
    words.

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

* **Expose block-level comments in RPC and show inline block comment indicators** *(existing TODO,
  verified by Sonnet 5.5 & Opus 5.5)*
  * **Problem:** `brulion-comments` supports `block:` targets (`lib.rs:86-87`), but
    `brulion-app-shell/src/editor_extras.rs:572` hardcodes `""` for `block`, `CommentsAddParams`
    (`protocol.rs:4809-4818`) and `CommentItemDto` (`protocol.rs:4775-4786`) omit `block`, and the
    two-step quote write (`editor_extras.rs:574-582`) is non-atomic. `web/` shows no comment
    indicator on the block itself.
  * **Done when:** `CommentsAddParams` and `CommentItemDto` include optional `blockId`, block and
    quote are written in a single `CommentStore` write, `protocol.generated.ts` is regenerated,
    "Comment on selection" passes the block ID, `BlockItem.tsx` displays a compact comment badge
    (respecting Nocny 2 tokens in `DESIGN.md`) opening Inspector → Comments filtered to that block,
    and `CommentsPanel.tsx` shows the block label.
  * **Tests:** Rust round-trip tests in `brulion-app-shell/tests/editor_extras.rs` (including Polish
    text and quotes containing `"` and `\`), Vitest tests for `BlockOutliner`/`CommentsPanel`,
    desktop E2E, and before/after desktop+mobile screenshots via `scripts/app-control.sh`.

* **Add CI workflow for `plugins/` and WASM blob source-hash verification** *(proposed by Sonnet
  5.5)*
  * **Problem:** No workflow in `.github/workflows/` builds, lints, or tests the `plugins/` Cargo
    workspace, and nothing verifies that the committed built-in `.wasm` blobs in
    `rust/crates/brulion-wasm-plugins/builtin/` match current `plugins/**` sources.
  * **Done when:** `scripts/build-wasm-plugins.sh` writes a deterministic `builtin/SOURCE_SHA256`
    manifest, a Rust test in `brulion-wasm-plugins` verifies the manifest against `plugins/**`, and
    a GitHub Actions workflow triggered on `plugins/**` and `rust/crates/brulion-wasm-plugins/builtin/**`
    runs `cargo fmt --check`, `cargo clippy --target wasm32-unknown-unknown -- -D warnings`,
    `cargo test`, and the freshness check.
  * **Tests:** Verify the freshness test fails when a source file is modified without rebuilding the
    blobs, then passes cleanly with rebuilt blobs.

* **Run `cargo-deny` (including advisories) across all four Cargo workspaces and wire
  `check-fastlane-metadata.sh` into CI** *(proposed by Sonnet 5.5)*
  * **Problem:** `rust.yml:106-110` runs `cargo deny check licenses bans sources` only on `rust/`
    (omitting `src-tauri/`, `src-wasm/`, `plugins/`), never runs `advisories` despite `rust/deny.toml`
    claiming it does, and `scripts/check-fastlane-metadata.sh` is not run by any workflow.
  * **Done when:** All four workspaces (`rust/`, `src-tauri/`, `src-wasm/`, `plugins/`) are checked
    by `cargo deny check advisories licenses bans sources` in CI (with clean, non-stale `deny.toml`
    config and `scripts/rust-bridge-check.py` verifying coverage), and `scripts/check-fastlane-metadata.sh`
    runs in CI on metadata changes.
  * **Tests:** Local `cargo deny` runs across all four workspaces plus `scripts/rust-bridge-check.py`
    and `tests/scripts/tst_check_fastlane_metadata.sh`.

* **Complete German parity in query keywords, automation priorities, Web Clipper, and Fastlane store
  metadata** *(existing TODO, verified by Opus 5.5 & Sonnet 5.5)*
  * **Problem:** Query status/priority/type/sort/group/view aliases (`brulion-index/src/query.rs:540-620`,
    `brulion-notebook/src/json.rs:65-75`, used by `brulion-automation/src/edits.rs:26,493`) are
    EN/PL only; `fastlane/metadata/android/de/` and `clipper/_locales/de/messages.json` are missing;
    German flashcards naming is inconsistent ("Lernkarten" vs "Karteikarten" across
    `ext_registry.rs:256` and `extensions_m9b.rs:85`).
  * **Done when:** German aliases work in queries and automation edits (documented in `docs/SYNTAX.md`
    §10 and `docs/guide/de/`), German flashcards naming is unified, `clipper/_locales/de/messages.json`
    and `fastlane/metadata/android/de/{title,short_description,full_description}.txt` + current
    changelog are added, and `scripts/check-fastlane-metadata.sh` checks `en-US pl de`.
  * **Tests:** Table-driven Rust tests in `brulion-index`, `brulion-notebook`, and
    `brulion-automation` (including umlauts), `scripts/check-fastlane-metadata.sh -l "en-US pl de"`,
    and Web Clipper Playwright test (`scripts/web-test.sh --clipper`).

* **Add full keyboard grid navigation, range selection, and TSV copy/paste/Delete to Bases table**
  *(existing TODO, expanded by Opus 5.5)*
  * **Problem:** `web/src/views/BasesView.tsx:1398-1520` only handles `Enter`/`Escape` while editing
    a cell — there is no non-editing cell cursor, `Tab`/arrow navigation, multi-cell `Shift+Arrow`
    selection, `Ctrl+C` TSV copy, `Ctrl+V` multi-cell paste with single Undo, or `Delete`.
  * **Done when:** Bases table implements `role="grid"` with cell cursor, arrow/`Tab` navigation,
    `Enter`/`F2` edit mode, `Shift+Arrow` range selection, `Ctrl+C` TSV copy, `Ctrl+V` TSV paste
    applying as a single undoable batch, and `Delete` clearing selected cells.
  * **Tests:** Vitest keyboard/clipboard/undo suite for `BasesView` and Playwright Desktop E2E in
    `tests/web/wasm-app.e2e.mjs`.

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

* **Import completed tasks in Todoist cloud import** *(existing TODO, verified by Sonnet 5.5)*
  * **Problem:** `rust/crates/brulion-cloudimport/src/todoist.rs:56-136` calls only the Sync API
    active resources and omits completed/archived tasks.
  * **Done when:** Todoist import fetches paginated completed tasks via Todoist's completed-tasks
    endpoint within the existing `core.fits` memory budget, maps them to `- [x]` tasks with
    completion dates in `brulion-app-io/src/tokenimport.rs`, degrades to a non-fatal warning if the
    completed endpoint fails, and updates `docs/IMPORT.md`.
  * **Tests:** Fake-server unit/integration tests in `brulion-cloudimport` and `brulion-app-io`
    covering pagination, Polish text, completion dates, and graceful warning on endpoint failure.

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

* **Flashcards: render bold and `{{…}}` clozes in the editor and add PageRank link-weighted ease for
  note reviews** *(existing TODO, verified by Opus 5.5 & Sonnet 5.5)*
  * **Problem:** `plugins/fiszki` already parses bold and `{…}` clozes, but
    `web/src/shell/InlineMarkdown.tsx:423` does not render them visually as cloze cards in the
    editor; whole-note reviews (`rust/crates/brulion-app-shell/src/study.rs:1410-1451`,
    `docs/SYNTAX.md:3131`) order by path and lack the Spaced Repetition plugin's link-weighted
    PageRank ease formula (`ease = (1 - c) * baseEase + c * sum(links * pagerank * ease) /
    sum(links * pagerank)`).
  * **Done when:** Editor inline rendering highlights bold and `{{…}}` clozes clearly using Nocny 2
    tokens, and new note-review ease computes link-graph PageRank weighting matching
    `srs-algorithm-osr.ts` (averaged with the note's card ease when present), updating
    `docs/SYNTAX.md` §15 and `docs/UI.md`.
  * **Tests:** Rust unit tests for PageRank ease calculation on cyclic/disconnected/Polish note
    graphs; Vitest tests for `InlineMarkdown` cloze rendering; before/after screenshots via
    `scripts/app-control.sh`.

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

* **Restore real Radicale (CalDAV) and two-instance Syncthing conflict-merge integration tests in CI**
  *(proposed by Opus 5.5)*
  * **Problem:** After Phase 10 cleanup, `scripts/caldav-radicale-test.sh` and
    `tests/app/io/syncthing-conflict.sh` are gone and CalDAV tests only hit an in-memory fake server
    (`brulion-caldav/tests/tasks.rs`).
  * **Done when:** Self-contained scripts under `scripts/` run via `nix shell nixpkgs#radicale
    nixpkgs#syncthing` (ephemeral temp dirs/ports, zero host side effects) to test bidirectional
    CalDAV events/tasks via `brulion-cli` against real Radicale and real two-instance Syncthing
    `*.sync-conflict-*` drawing/note merging, wired into a CI job.
  * **Tests:** Run both scripts end-to-end locally (verifying failure when merge logic is broken)
    and pass in CI.

* **Bundle Hunspell spellcheck dictionaries (`en`, `pl`, `de`) in desktop packages** *(existing
  TODO, verified by Opus 5.5)*
  * **Problem:** `src-tauri/tauri.conf.json` ships no Hunspell dictionaries and
    `rust/crates/brulion-spell/src/dictionaries.rs:200-243` searches only system folders, leaving
    Windows (and minimal Linux/AppImage/macOS) desktop installs with no built-in spellcheck
    dictionaries.
  * **Done when:** Freely licensed `en_US`, `pl_PL`, and `de_DE` Hunspell `.dic`/`.aff` files (with
    attribution in `LICENSE`/notices) are bundled as Tauri desktop resources, `brulion-spell`
    discovers them next to the executable/resource directory (including paths containing Polish
    diacritics), and Nix/packaging builds include them cleanly.
  * **Tests:** Rust tests in `brulion-spell` for bundled resource discovery on Unicode/Polish paths
    and desktop E2E verification on Linux/Windows/macOS in `desktop-e2e.yml`.

* **Update UX-bench harness, `PRODUCT.md`, `docs/CODE.md`, and `docs/TAURI.md` for Tauri v2 and
  remove stale `atrament-rs-windows.yml`** *(proposed by Opus 5.5 & Sonnet 5.5)*
  * **Problem:** `scripts/ux-bench/run-round.sh:44,81` still invokes deleted `build-clang` and
    `scripts/dev-build.sh`, `PRODUCT.md` still describes Qt Quick and Atrament, `docs/CODE.md:823`
    still references Qt WebEngine, `docs/TAURI.md:579` still lists two already-fixed desktop E2E
    gaps as `todo`, and `.github/workflows/atrament-rs-windows.yml` still sits in `.github/workflows/`
    for the superseded `atrament-rs` crate.
  * **Done when:** `scripts/ux-bench/` drives the Tauri desktop binary via `scripts/app-control.sh`
    and `brulion-cli app …`, `PRODUCT.md` / `docs/CODE.md` / `docs/TAURI.md` accurately reflect the
    pure-Rust + Tauri v2 + React + WASM stack, and `.github/workflows/atrament-rs-windows.yml` is
    removed.
  * **Tests:** `node --check` and `bash -n` on all `scripts/ux-bench/*` files, plus a smoke run of
    `scripts/ux-bench/run-round.sh` against the built Tauri app.

* **Give each Android ABI its own `versionCode` so the F-Droid repository can carry the 32-bit APK**
  *(proposed by Fable 5.2 while restoring the F-Droid repository, 2026-12-14)*
  * **Problem:** `scripts/tauri-android-helpers.py` (`compute_version_code`) gives
    `brulion-<ver>-arm64-v8a.apk` and `brulion-<ver>-armeabi-v7a.apk` the same `versionCode`
    (verified on v0.48.0: both 48000). `fdroid update` lists two such APKs under one `versionCode`
    without complaint, so `scripts/fdroid-repo.sh` keeps only `arm64-v8a` in Brulion's own F-Droid
    repository and 32-bit phones get no updates through F-Droid (the APK is only linked from the
    download page).
  * **Done when:** Per-ABI APKs get distinct `versionCode`s that never lower an installed
    `arm64-v8a` or Google Play `.aab` install's code (e.g. an ABI digit appended, with the upgrade
    path from today's codes checked), `scripts/release.sh` / `scripts/check-fastlane-metadata.sh`
    and the `changelogs/<versionCode>.txt` naming follow, `scripts/fdroid-repo.sh` puts both ABIs
    of each release into `repo/` (a `Builds:` entry and changelog each) and its index check accepts
    exactly one APK per `versionCode`, and `docs/ANDROID.md` / `packaging/fdroid-repo/index.html`
    say so.
  * **Tests:** `tests/scripts/tst_tauri_android_helpers.sh` for the new codes,
    `tests/scripts/tst_fdroid_repo.sh` (stand-ins and the real `fdroid update` on fixture APKs of
    both ABIs: two versions per release in `index-v2.json`, each with its `nativecode` and
    "what's new"), `tests/scripts/tst_release.sh`, and the `e2e-android` lane for an upgrade
    install over the previous release.

* **Rewrite the Qt-era `docs/ANDROID.md`, `docs/WEB.md` and `docs/RELEASE.md` for Tauri v2**
  *(proposed by Fable 5.2 while restoring the F-Droid repository, 2026-12-14)*
  * **Problem:** Outside its "Brulion's own F-Droid repository" section, `docs/ANDROID.md` still
    describes the removed C++/Qt app (`android/src/…`, JNI bridge, `scripts/android-build.sh`,
    CMake options, Qt 6.12 build instructions); `docs/WEB.md` describes the removed Qt for
    WebAssembly build (single HTML file, `brulion-web-<version>.zip`, `qtloader.js`) and
    `docs/RELEASE.md` the removed `release.yml` / `ci.yml` / `wasm.yml` workflows, while
    `README.md`, `docs/ARCHITECTURE.md`, `docs/CLI.md` and other documents still link them.
  * **Done when:** `docs/ANDROID.md` documents the Tauri v2 Android shell (`src-tauri/`,
    `plugins/brulion-android`, `scripts/tauri-android-build.sh`) with every user-facing section
    checked against the current app, `docs/WEB.md` and `docs/RELEASE.md` are folded into
    `docs/WASM.md` / `docs/RELEASE_TAURI.md` and deleted, and no document, script comment or
    workflow links a removed file (`grep -rn "docs/WEB.md\|docs/RELEASE.md"` is empty).
  * **Tests:** A link check over `docs/`, `README.md`, `CLAUDE.md`, `scripts/` and
    `.github/workflows/` for references to deleted paths.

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

* **Add Windows local IPC transport for `IpcRuntime::issue_share_grant`** *(proposed by Gemini 4
  Neon in PR #277, 2026-12-14)*
  * **Problem:** `src-tauri/src/ipc_server.rs:405` and `src-tauri/src/acp_agents.rs:5724` pass
    `BRULION_APP_SOCKET` + a scoped `BRULION_APP_SHARE_TOKEN` to `brulion-cli acp serve` over Unix
    domain sockets on Linux/macOS only (`#[cfg(all(unix, …))]`), leaving Windows without the
    equivalent local named-pipe or loopback IPC bridge for live desktop thread sharing.
  * **Done when:** Windows `acp_share_start` issues a scoped loopback or named-pipe grant that
    `brulion-cli acp serve` (`rust/crates/brulion-cli/src/commands/serve_runtime.rs`) understands,
    with the same scope and expiry rules as the Unix socket.
  * **Tests:** Cross-platform unit tests for the grant and its transport, verified in the Windows
    CI job (`desktop-e2e.yml` on Windows).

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
