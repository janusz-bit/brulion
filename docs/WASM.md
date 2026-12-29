# Brulion Browser WebAssembly Shell (`src-wasm/`)

`src-wasm/` builds the standalone **`brulion-wasm`** crate (`cdylib` + `rlib`), wrapping Brulion's
shared pure-Rust `brulion-app-shell` crate (all **229 typed JSON-RPC methods** and **9 `ShellEvent`
variants**, identical to `src-tauri/` and `web/src/rpc/protocol.ts`) over `wasm-bindgen` as
Brulion's sole browser runtime (without a native Tauri host), including multi-notebook
creation/deletion and the embedded offline **Brulion Documentation** (`docs/guide/{en,pl,de}`).

`src-wasm/Cargo.toml` is its own Cargo workspace (`resolver = "3"`) so its `Cargo.lock` stays
isolated from `rust/Cargo.lock` (main pure-Rust workspace & Nix CLI builds), `src-tauri/Cargo.lock`,
and `plugins/Cargo.lock`.

## Hosting & Running

After the first visit, the browser edition works **offline** as a Progressive Web App (PWA) and
keeps notes locally in the browser's **IndexedDB**.

### On GitHub Pages

The project's GitHub Pages serve the latest published stable release at
`https://janusz-bit.github.io/brulion/app/` — opened by the **Open in the browser** button on the
download page `https://janusz-bit.github.io/brulion/` (next to Brulion's own F-Droid repository in
`repo/` and `privacy.html`; see [docs/ANDROID.md](ANDROID.md#brulions-own-f-droid-repository) and
[docs/RELEASE_TAURI.md](RELEASE_TAURI.md#github-pages-download-page-f-droid-repository-browser-edition)).

- `.github/workflows/fdroid.yml` unpacks the published release's `brulion-web-wasm-<version>.zip`
  into `app/` whenever a stable release is published (or the Pages site is rebuilt). Because the
  bundle is built with relative paths (`BRULION_BASE=./`), the same zip runs unchanged at `/`, any
  subpath, and GitHub Pages `app/`.
- IndexedDB belongs to the origin (`<owner>.github.io`), not the path. Because all GitHub Pages
  projects of the same owner share one origin, host Brulion on your own domain or subdomain for
  private notebooks and integration credentials ("Storage caveats & shared origins" below).

### Self-Hosting

- **NixOS:** enable the `services.brulion-web` module ([docs/NIXOS.md](NIXOS.md), implemented in
  `nix/modules/impl/web.nix`) — configures nginx with correct MIME types, precompressed gzip/brotli
  assets, immutable caching for hashed/versioned files, and an optional same-origin Nextcloud
  WebDAV reverse proxy.
- **Any static HTTP server:** unpack `brulion-web-wasm-<version>.zip` from
  [GitHub Releases](https://github.com/janusz-bit/brulion/releases) (or `dist-wasm-web/site/` from
  `scripts/wasm-web-pack.sh`) under `/` or any subpath (for example `/brulion/`). Recommendations:
  - Serve `.wasm` as `application/wasm` (required for `WebAssembly.compileStreaming`), `.js`/`.mjs`
    as `text/javascript`, and `.webmanifest` as `application/manifest+json`.
  - Enable gzip or brotli compression (`brulion_wasm_bg.wasm` compresses substantially).
  - Cache content-hashed `assets/*` and `?v=<buildId>` URLs immutably
    (`public, max-age=31536000, immutable`), while keeping `index.html`, `sw.js`,
    `manifest.webmanifest`, and unversioned files on `Cache-Control: no-cache`.
  - Serve over **HTTPS** (required for Service Workers, Web Notifications, Web Locks, and the
    Clipboard API).

Example nginx configuration (matching `nix/modules/impl/web.nix`):

```nginx
map $arg_v $brulion_cache {
    ""      "no-cache";
    default "public, max-age=31536000, immutable";
}

server {
    # ... TLS config ...

    location ^~ /brulion/ {
        alias /srv/brulion/;
        index index.html;
        types {
            text/html html;
            text/javascript js mjs;
            application/wasm wasm;
            application/json json;
            application/manifest+json webmanifest;
            text/css css;
            image/svg+xml svg;
            image/png png;
            image/x-icon ico;
            text/plain txt;
            font/woff2 woff2;
        }
        default_type application/octet-stream;
        gzip on;
        gzip_types text/javascript application/wasm application/json application/manifest+json text/css image/svg+xml text/plain;
        add_header Cache-Control $brulion_cache always;
    }

    location ^~ /brulion/assets/ {
        alias /srv/brulion/assets/;
        add_header Cache-Control "public, max-age=31536000, immutable" always;
    }
}
```

### Running Locally

The static bundle requires an HTTP server (ES modules, `.wasm` fetches, Service Workers, and Web
Locks do not run from `file://`):

```sh
python3 -m http.server 8000 --bind 127.0.0.1 --directory dist-wasm-web/site
# Open http://127.0.0.1:8000/
```

Service Workers and secure-context APIs work on `127.0.0.1` / `localhost` as well as `https://`.
To test deployment under a subpath, copy `dist-wasm-web/site/` into `site/brulion/` and serve
`site/` (`http://127.0.0.1:8000/brulion/`).

## Architecture

- **`src-wasm/src/bridge.rs`** — Platform-neutral `BrowserShell` wrapping `brulion_app_shell::AppShell`
  over `brulion_vault::MemFs` and `BrowserClock`. Compiles and runs natively (`cargo test`) as well
  as on `wasm32-unknown-unknown`.
- **`src-wasm/src/clock.rs`** — `BrowserClock` implementing `brulion_host::Clock` using
  `js_sys::Date` on `wasm32` and `std::time::SystemTime` (or fixed injected timestamps) on native
  hosts. Its monotonic time is the longer of what `Date` and `performance.now()` say has passed
  (`LiveTime`): the first can be set back, the second may stand still while the computer sleeps. It
  is counted in steps from where the two part (`PassedTime`), so that neither hides the other later.
- **`src-wasm/src/demo.rs`** — Seeds a localized Polish or English starter notebook at
  `/brulion-web` with today's and yesterday's journals, welcome/architecture notes, frontmatter
  properties, tasks with due dates and alarms, nested `#tags`, `[[wikilinks]]`, and a daily
  template.
- **`src-wasm/src/lib.rs`** — Thin `#[cfg(target_arch = "wasm32")]` `#[wasm_bindgen]` bindings
  exposing `WasmAppShell`, `install_global_bridge`, and the compile-time build identifier
  `wasm_build_id()` / `WasmAppShell::build_id()` / `window.__BRULION_WASM__.buildId`.

### Re-entrant `Fn` Bridge (`install_global_bridge`)

`install_global_bridge` in `src-wasm/src/lib.rs` shares ownership of `WasmAppShell` behind
`Rc<RefCell<Option<WasmAppShell>>>` and exports every bridge method (`rpc`, `subscribe`, the
returned `unsubscribe` callback, `exportSnapshot`, `importSnapshot`, and `dispose`) using
`Closure<dyn Fn(...)>` (`Closure::own_assert_unwind_safe`) rather than `FnMut`:

- Inside `rpc` and `importSnapshot`, the `RefCell` mutable borrow guard is explicitly dropped
  *before* `dispatch_callbacks(events, callbacks)` invokes JavaScript listeners.
- Because `wasm-bindgen`'s `FnMut` wrapper rejects recursive calls with an abort/panic, using `Fn`
  closures with scoped `RefCell` borrows lets synchronous JS event listeners (such as a
  `vault.changed` handler triggering `refreshCoreData` → `rpc(...)` or `exportSnapshot()`) safely
  re-enter `window.__BRULION_WASM__` without triggering a recursive-use panic or borrow conflict.

## Browser Integration (`window.__BRULION_WASM__` & `wasmPersistence.ts`)

Production browser builds (`VITE_ENABLE_WASM_AUTOBOOT=true` in `scripts/wasm-web-pack.sh`, which
defaults to `BRULION_BASE=./` so the static bundle and `brulion-web-wasm-<ver>.zip` work under `/`,
any subpath such as `/notatki/`, and GitHub Pages `/brulion/app/`) use `web/src/rpc/wasmAutoBoot.ts`
to dynamically import `<base>wasm/brulion_wasm.js` at runtime (resolving relative bases against
`document.baseURI` so Vite-bundled chunks under `assets/` load `<page>/wasm/brulion_wasm.js`)
without affecting desktop/Android Vite builds. `web/src/rpc/wasmLoader.ts` (`bootstrapWasmModule`,
`initWebRuntime`) and `web/src/rpc/transports/wasm.ts` detect `window.__BRULION_WASM__` (or a lazy
`window.__BRULION_INIT_WASM__` hook) matching `WasmBridge`, then automatically wire
`web/src/rpc/wasmPersistence.ts` (`attachWasmSnapshotPersistence`, `createIndexedDbStorage`,
`createLocalStorage`):

- On startup, any saved vault snapshot is loaded from IndexedDB (database `brulion-wasm`, object
  store `vault-snapshots`, key `brulion:wasm:snapshot:v1`; `localStorage` in a browser without
  IndexedDB, memory without either) and restored via `importSnapshot`. With nothing stored, the
  localized demo vault stays. A storage that cannot be read and a snapshot the shell rejects are
  neither: saving is paused until the user chooses ("Snapshot recovery and tabs" below).
- Whenever `brulion-wasm` emits a `vault.changed` `ShellEvent` (other than `reason: "closed"`),
  `exportSnapshot()` is debounced (500 ms) and persisted automatically, with lifecycle flushes on
  `beforeunload`, `pagehide`, and `visibilitychange` (`hidden`).
- After every request whose writes moved `persistenceRevision()` the snapshot is saved the same
  way. The notebook's device store (`.brulion/state/store.json` in `MemFs`: flashcard schedules,
  saved task queries, favourites) is written by the request that changed it (docs/TAURI.md
  "Device state"), so it is in the snapshot and survives a reload; a request that changes nothing
  moves no revision.
- Only one tab of a browser saves; a second tab is paused until it takes over.

```ts
import init, { WasmAppShell, install_global_bridge } from 'brulion-wasm';

await init();
const shell = new WasmAppShell(navigator.language);

// Optional: restore a persisted vault snapshot from IndexedDB / OPFS / localStorage.
const saved = localStorage.getItem('brulion:snapshot');
if (saved) {
  shell.import_snapshot(saved);
}

// Attaches `{ rpc, subscribe, dispose, exportSnapshot, importSnapshot }` onto
// `globalThis.__BRULION_WASM__` matching `web/src/rpc/transports/wasm.ts`.
install_global_bridge(shell);
```

Alternatively, wrap `WasmAppShell` directly without `install_global_bridge`:

```ts
import init, { WasmAppShell } from 'brulion-wasm';

await init();
const shell = new WasmAppShell(navigator.language);

window.__BRULION_WASM__ = {
  rpc: (method, paramsJson) => shell.rpc(method, paramsJson),
  subscribe: (listener) => {
    const id = shell.subscribe(listener);
    return () => shell.unsubscribe(id);
  },
  dispose: () => {
    shell.dispose();
    shell.free();
  },
};
```

### PWA Build-ID Versioning, Handshake & Offline Caching

To ensure a newly deployed frontend never runs against the previous release's cached WASM backend
on the first visit after a release (while keeping offline starts fast and reliable),
`scripts/wasm-web-pack.sh` stamps a single build identifier (`<version>-<git-sha>`, or
`BRULION_WASM_BUILD_ID` when overridden) across all three artifacts of a browser release:

1. **WASM binary (`src-wasm/src/lib.rs`)** — `BRULION_WASM_BUILD_ID` is baked at compile time into
   `BUILD_ID` (falling back to `CARGO_PKG_VERSION`) and exposed via `wasm_build_id()`,
   `WasmAppShell::build_id()`, and `window.__BRULION_WASM__.buildId`.
2. **Frontend bundle (`web/vite.config.ts`, `web/src/rpc/wasmAutoBoot.ts`, `web/src/rpc/wasmLoader.ts`)** —
   `VITE_WASM_BUILD_ID` is embedded into the Vite bundle (`__BRULION_WASM_BUILD_ID__`) and emitted
   as `<meta name="brulion-build-id" content="…">` in `index.html`. At boot,
   `resolveWasmModuleSpecifiers` appends `?v=<buildId>` to `<base>wasm/brulion_wasm.js` and
   `resolveWasmBinaryUrl` forwards the matching `<base>wasm/brulion_wasm_bg.wasm?v=<buildId>` via
   `mod.default({ module_or_path })` so `wasm-bindgen`'s default `new URL(…, import.meta.url)` does
   not strip the query string.
3. **Service Worker (`web/public/sw.js`)** — `scripts/wasm-web-pack.sh` stamps
   `CACHE_VERSION = 'brulion-pwa-v<buildId>'`, `WASM_BUILD_ID = '<buildId>'`, and
   `APP_ASSETS_PRECACHE` (the build's hashed entry chunks, `browserParity`, `wasmTabs`,
   `WasmPersistenceDialog` JS/CSS, and `i18n-{en,pl,de}` chunks), and precaches
   `./wasm/brulion_wasm.js?v=<buildId>` and `./wasm/brulion_wasm_bg.wasm?v=<buildId>`.
   - Navigations remain network-first with an offline fallback to cached `./index.html`.
   - Versioned `?v=<buildId>` requests and content-hashed `assets/*` files are served cache-first
     by exact URL+query match (so a new release's `?v=<buildB>` misses the previous worker's
     `?v=<buildA>` cache and fetches fresh from the network on the very first visit, while offline
     reloads boot directly from cache with zero redundant background refetches).
   - Unversioned `wasm/brulion_wasm*.{js,wasm}` requests are served network-first (offline cache
     fallback), and explicit `?fresh=<nonce>` requests bypass cache with `{ cache: 'reload' }` and
     update the canonical `?v=<buildId>` cache entry.

**Boot-time handshake & recovery (`web/src/rpc/wasmAutoBoot.ts`):** immediately after
`mod.default(…)` initializes the WASM binary — and before `WasmAppShell` is instantiated or
attached to `window.__BRULION_WASM__` — `tryAutoBootWasm` compares `mod.wasm_build_id()` against
the frontend's expected build id and records the result on `window.__BRULION_BUILD__` and
`document.documentElement.dataset` (`brulionFrontendBuildId`, `brulionWasmBuildId`,
`brulionBuildMatched`):

- **Match (online or offline):** clears any previous reload guard and boots normally.
- **Mismatch while online:** retries once with a cache-busting `&fresh=<nonce>` query on both
  `brulion_wasm.js` and `brulion_wasm_bg.wasm`. If the mismatch persists (for example, a stale
  proxy or worker), calls `activateWaitingServiceWorker()` (`web/src/rpc/pwaRuntime.ts`, posting
  `SKIP_WAITING` and waiting briefly for `controllerchange`, or clearing `brulion-pwa-*` caches if
  no waiting worker exists) and reloads **at most once** per target build id (guarded by
  `sessionStorage` key `brulion:wasm-build-reload` so recovery can never loop).
- **Mismatch while offline or after the one-shot reload:** does not reload again and rejects with
  `WasmBuildMismatchError` so the shell shows the startup error card instead of silently running a
  mismatched backend.

## Snapshot Persistence Format

`export_snapshot()` returns a versioned JSON document containing every file under the active user
vault root (default `/brulion-web`), plus optional `extraVaults` and `recentVaults` entries for
additional user notebooks created in the browser. The embedded offline documentation notebook under
`/brulion-docs/<lang>` is intentionally excluded from `recentVaults` and from snapshot exports so
reloading the page always restores the user's own notebooks cleanly:

```json
{
  "version": 1,
  "vaultPath": "/brulion-web",
  "files": {
    "Witaj w Brulionie.md": { "encoding": "utf8", "data": "..." },
    "assets/preview.png": { "encoding": "base64", "data": "iVBORw0..." }
  },
  "extraVaults": {
    "/brulion-web-projects": {
      "Start.md": { "encoding": "utf8", "data": "..." }
    }
  },
  "recentVaults": [
    { "path": "/brulion-web", "name": "Brulion", "lastOpened": "2026-12-08T12:00:00Z" }
  ]
}
```

`import_snapshot(json)` validates schema version, path safety (rejecting path traversal and a path
that is a file in one entry and a folder in another), and base64 payloads before replacing the
in-memory vault directories, restoring `recentVaults`, and rebuilding the live `VaultIndex`,
emitting a `vault.changed` (`reason: "opened"`) `ShellEvent`. A rejected import changes nothing —
no file, no setting, no revision — and emits no event (`src-wasm/src/bridge.rs`,
`rejected_import_leaves_the_vault_untouched`).

## Snapshot recovery and tabs

The whole notebook is one stored value, so writing the wrong thing over it loses everything. Two
rules hold in `web/src/rpc/wasmPersistence.ts`, whatever else fails:

1. **A stored snapshot that was not read, or could not be restored, is never written over.**
2. **No tab saves a notebook older than the stored one.**

### Keys

Beside the snapshot (`<key>` = `brulion:wasm:snapshot:v1`) the object store — and `localStorage`,
for the copy kept there — holds:

| Key | Value |
| --- | --- |
| `<key>` | The snapshot JSON. |
| `<key>:savedAt` | When it was written (ms); of an IndexedDB copy and a `localStorage` copy the later one is the stored snapshot. |
| `<key>:revision` | A counter that grows by one with every write and is never reset (`clear()` keeps it). |
| `<key>:quarantine:<ISO time>` | A snapshot set aside by "Start fresh". Never changed by the app; listed in Backups, where the user downloads, restores or deletes it (below). |
| `<key>:unread` | `localStorage` only: the IndexedDB slot holds a snapshot nobody could read (below). |
| `<key>:tabs` | `localStorage` only: the last message between tabs, where there is no `BroadcastChannel`. |

### Reading: "nothing stored" is not "could not read"

`SnapshotStorage.load()` / `read()` resolve with `null` only when nothing is stored. When IndexedDB
cannot be opened or read they reject — unless `localStorage` holds a copy: that copy was written
after IndexedDB last failed (a successful IndexedDB write removes it), so it is the newest one. A
browser where IndexedDB never works therefore meets the dialog once, and runs on `localStorage`
from the first "Start fresh" on.

`attachWasmSnapshotPersistence` turns the outcome into `restoreStatus` and
`getState().blocked`:

| Outcome | `restoreStatus` | `blocked.kind` |
| --- | --- | --- |
| Nothing stored | `empty` | — |
| Restored | `restored` | — |
| The storage rejected the read | `load_error` | `load_error` |
| `importSnapshot` rejected the stored text (invalid JSON, another `SNAPSHOT_VERSION`, an unsafe path, invalid base64) | `corrupt` | `unrestorable` |

### While saving is blocked

With `blocked` set, nothing reaches the storage: a change only marks the tab dirty, `flush()`
returns at once, the `beforeunload` / `pagehide` / `visibilitychange` handlers do nothing, and
`persistSnapshotNow()` rejects with `SnapshotSavingPausedError`. The stored value is the same bytes
after any number of edits and reloads.

The shell shows it: `initWebRuntime()` returns the persistence, `boot.tsx` hands it to `App`, and
`WasmPersistenceGate` (`web/src/shell/`) renders `WasmPersistenceDialog` (en / pl / de) while
`blocked` is set. The dialog cannot be dismissed; its buttons are the only ways out:

- **Download the stored notebook** — `storedSnapshot()`: the stored text exactly as it is, as
  `brulion-stored-notebook-<date>.json` (for `load_error` the storage is read again; the dialog
  says so when it still fails). Chooses nothing.
- **Retry** — `retry()`: reads and imports again. When that works, the notebook in memory is the
  stored one, saving resumes and the app loads its state again (`generation` grows, the gate calls
  `bootstrap()`); otherwise the dialog stays, with the new reason.
- **Start fresh** — `startFresh()`: first copies the stored text to `<key>:quarantine:<ISO time>`
  (`SnapshotStorage.quarantine`), then lets the tab save its notebook over the active slot. When
  the copy cannot be made (quota), nothing is replaced and the dialog says why. For a storage that
  still cannot be read there is nothing to copy yet: `markUnread()` leaves `<key>:unread`, and the
  write that first reaches the IndexedDB slot moves what it finds there to a quarantine key in the
  same transaction.

### Quarantined snapshots in Backups

Each quarantined snapshot is a whole notebook that stays in the browser's storage until the user
deletes it. **Backups** shows them — Settings → Backups, and the Backups tab of the maintenance
window (`BackupsView`) — in the card "Notebooks set aside by “Start fresh”"
(`BrowserQuarantinedSnapshots` in `web/src/views/BackupsView.tsx`, rendered under the browser
snapshot card). The card is there only in the browser build and only while a snapshot is set
aside (or while a store could not be listed). The recovery dialog's hint names the place.

`SnapshotStorage` reaches them in both stores — the IndexedDB object store and `localStorage`,
which holds the copies made while IndexedDB refused:

| Function | What it does |
| --- | --- |
| `listQuarantined()` | Every `<key>:quarantine:…` entry of both stores, newest first: its key, its store (`indexedDb` / `localStorage`), the time in the key (`null` when the key names none) and the size of its text as a file (UTF-8 bytes). It never rejects: a store that could not be read is named in `error` beside what the other holds, so "nothing set aside" and "could not look" are different answers, and the card says the list may be incomplete. |
| `readQuarantined(ref)` | The stored text, `null` when it is gone (another tab deleted it). Rejects when the store cannot be read. |
| `removeQuarantined(ref)` | Deletes that one entry. Rejects, removing nothing, when the store refuses. |

`ref` is a listed entry's key and store. `readQuarantined` and `removeQuarantined` refuse every
key that is not a quarantine key of this snapshot, so the snapshot in use, its revision and another
snapshot's entries cannot be read or removed this way. The view calls them through
`listQuarantinedSnapshots()`, `readQuarantinedSnapshot()` and `removeQuarantinedSnapshot()`, which
use the storage of the attached persistence (the default storage when none is attached).

A row shows the date and the size, and three actions:

- **Download** — the stored text exactly as it is, as
  `brulion-stored-notebook-<ISO time, ":" and "." as "-">.json`. Changes nothing.
- **Restore** — after a confirmation dialog, the text goes through the same import as "Import
  snapshot (JSON)": the notebook in memory is exported first, `importSnapshot` is called, and when
  the shell rejects the text (the usual case for a snapshot of another `SNAPSHOT_VERSION`, which is
  why it was set aside) the exported notebook is put back and a toast carries the shell's reason.
  On success the snapshot is saved (`persistSnapshotNow`) and the app loads its state again. The
  quarantined copy is kept either way.
- **Delete** — after a confirmation dialog (`alertdialog`, focus on "Cancel", Escape cancels),
  `removeQuarantined`. This is the only way the app removes a quarantined snapshot.

### The revision: compare-and-swap on every write

Each tab remembers the revision of the stored snapshot its notebook comes from. `write(json,
baseRevision)` reads the stored revision and writes — snapshot, `savedAt`, revision + 1 — only when
it still equals `baseRevision`, all inside one IndexedDB `readwrite` transaction; otherwise it
rejects with `SnapshotStaleError` and the stored snapshot stays. This alone keeps rule 2, with or
without the coordination below. A refused tab is blocked as `stale`: the dialog offers this tab's
copy as a download (`currentSnapshot()`) and "Load the newer notebook" (`takeOver()`).

### One writer among the tabs

`web/src/rpc/wasmTabs.ts` (`createSnapshotTabCoordinator`, loaded on the WASM path only) makes the
refusal rare and tells the user which tab to use:

- The writer holds the Web Lock `<key>:writer` (`navigator.locks`) for as long as it lives. It is
  asked for before the stored snapshot is read, so a tab never starts from a snapshot the previous
  writer is still replacing.
- A tab that finds the lock taken waits 250 ms (a reload asks while the page it replaces still lets
  go), then is blocked as `other_tab` — the dialog says "Brulion is open in another tab" — and
  stays in the lock's queue: when the writer is closed, the lock comes to it, it loads the stored
  snapshot and resumes by itself.
- **Use it here** — `takeOver()`: the tab posts `takeover` on the `BroadcastChannel` `<key>:tabs`;
  the writer saves what is pending (`flush()`), blocks itself as `other_tab` and answers
  `released`; the tab then takes the lock (`steal`), loads the stored snapshot into its shell and
  saves from then on. A writer that does not answer within 3 s (a frozen tab) loses the lock
  anyway; a save of its that lands later is refused by the revision.
- Without `BroadcastChannel` the messages travel as `storage` events of the `localStorage` key
  `<key>:tabs`. Without Web Locks (an insecure origin such as `http://192.168.…`, an old browser,
  or a browser that refuses the request — `SecurityError` with site data blocked) the messages
  alone decide: a starting tab posts `hello`, the writer answers `owner`, and the newer of two
  writers pauses.

After a takeover two tabs that edited different notes hold both edits: the second tab's notebook
is the first tab's saved one plus its own changes.

### When saving fails

A write can still fail after a tab is already running normally — most commonly with
`QuotaExceededError` when the notebook outgrows IndexedDB (or the 5 MB `localStorage` fallback
used when IndexedDB is missing or refuses the write). When a save rejects with anything other than
`SnapshotStaleError`:

- `WasmPersistenceState.saveError` records the storage's error message (falling back to the error's
  name such as `QuotaExceededError` when the message is empty) and clears back to `null` as soon
  as a later save succeeds, the notebook is reloaded from storage, or storage is cleared.
- The unsaved state stays pending (`dirty` is preserved) rather than being dropped. Automatic
  retries run with bounded exponential backoff (2 s → 4 s → 8 s → 16 s → 30 s, up to 5 automatic
  retries) so transient storage errors recover on their own without spinning the CPU on persistent
  quota failures. Any subsequent edit, `retrySave()`, `flush()`, `visibilitychange` (`hidden`),
  `pagehide`, or `beforeunload` retries immediately.
- `WasmPersistenceGate` / `WasmPersistenceDialog` displays a localized (`en` / `pl` / `de`),
  non-blocking floating notice (`role="alert"`) that stays visible while `saveError` is set so the
  user is never left with unsaved edits silently dropped. The notice reports the error and offers
  two actions:
  - **Export snapshot (JSON)** — downloads the current in-memory notebook via `currentSnapshot()`
    as `brulion-snapshot-<date>.json` without dismissing the notice.
  - **Retry** — calls `retrySave()` to attempt saving immediately and clears the notice once the
    write succeeds.

### Storage caveats & shared origins

- **Browser eviction:** browsers may evict IndexedDB data under disk pressure, and Safari evicts
  script-writable storage after 7 days without a visit unless the site is installed to the Home
  Screen. Regular snapshot exports/downloads or WebDAV sync remain the only full backup.
- **Shared origins:** every page on one origin shares IndexedDB, `localStorage`, and
  `sessionStorage`. On GitHub Pages, `https://<owner>.github.io/brulion/app/` shares its origin
  with the download page and any other Pages project of `<owner>`. For private vaults or stored
  sync/AI credentials, self-host Brulion on its own domain or subdomain.

## Browser WebDAV / Nextcloud Sync

Standalone browser builds support bidirectional WebDAV / Nextcloud synchronization over `fetch`
(`web/src/rpc/browserWebdavSync.ts`, dynamically loaded through `web/src/rpc/browserParity.ts` so
it stays out of the Tauri entry chunk):

- **Exact 1:1 vault paths** — remote relative paths map directly to vault paths (multi-level nested
  folders, journals such as `journals/YYYY_MM_DD.md`, templates, spaces, URL-encoded segments, and
  Unicode / Polish diacritics `ąćęłńóśźż`) without flattening notes into the vault root.
- **Complete directory traversal** — `PROPFIND` (`Depth: 1`) traverses every non-ignored remote
  folder (no 64-directory truncation). A safety upper bound against redirect/symlink loops
  (10,000 directories, depth 64, 500,000 entries) and any failing subdirectory `PROPFIND` abort the
  sync with an explicit error and never proceed to upload or delete with a partial listing.
- **Conditional transfers (`If-None-Match` / `If-Match`)** — uploads of new remote files send
  `If-None-Match: *`; updates and remote deletions send `If-Match: "<etag>"` whenever an ETag is
  known. HTTP `412 Precondition Failed` triggers a fresh `GET` and reconciliation (up to 3 retries)
  instead of clobbering concurrent edits.
- **Deletion tracking & safety guard** — a versioned per-vault / per-server base listing
  (`brulion:browser-sync-state-v2`) propagates both local and remote deletions while keeping
  modifications victorious over deletions. Mass deletions (≥ 10 files and > 25% of a side) or an
  empty-side wipe (≥ 2 tracked files) pause before deleting anything and open the existing
  `SyncDeletionGuardModal` (`syncGetPendingDeletions`, `syncResolveDeletionGuard` `'allow' |
  'keep' | 'cancel'`, and `syncCancel` wired through `web/src/rpc/nativeBridge.ts`).
- **Three-way merge & conflict copies** — when both sides edit a text note since its recorded base,
  non-overlapping edits and concurrent appends (such as journal entries) merge automatically via
  line-based 3-way merge. Overlapping edits, first-sync divergences, or binary conflicts keep the
  local copy at the original path and save & upload the remote version as a deterministic
  `.sync-conflict-YYYYMMDD-HHMMSS-BROWSER.<ext>` sibling copy (recognized by `conflicts.list` /
  `conflicts.resolve`), so subsequent runs with no changes transfer nothing.
- **Scanner:** `scanFindCorners`, `scanRenderPage` and `scanPagesPdf` on `window.__BRULION_WASM__`
  are the same `brulion-app-scan` code as in the native apps (`src-wasm/src/scan.rs`). The finished
  PDF is downloaded; it does not go into the notebook, and no note gets a link.
- **Attachments** — `WasmAppShell` (`src-wasm/src/bridge.rs`, `src-wasm/src/lib.rs`) exposes
  path-validated vault-file helpers (`listVaultFiles`, `readVaultFile`, `writeVaultFile`,
  `deleteVaultFile`, `reloadVault`) on `window.__BRULION_WASM__`, enabling lossless byte-for-byte
  sync of binary attachments (images, PDFs, audio, etc.) in the browser WASM build. When running
  in an RPC-only fallback without direct vault-file access, non-Markdown attachments are explicitly
  skipped and reported in the sync result (`skipped`, `skippedPaths`, and summary message).
- **End-to-end encryption (E2EE)** — browser WebDAV sync refuses to run when E2EE is enabled so
  plaintext notes are never uploaded to an encrypted remote; E2EE sync requires the native desktop
  or Android app.
- **CORS & Nextcloud deployment options:** Nextcloud does not send CORS headers for WebDAV by
  default, so browser sync needs one of three setups (always use a Nextcloud app password from
  *Settings → Security*, not your main password):
  1. **Same origin (recommended):** host Brulion on the same server as Nextcloud (for example
     `https://cloud.example.com/brulion/`), or use the NixOS `services.brulion-web` module with
     `nextcloudUrl` to proxy `/remote.php/dav/` on the same origin (strips `Cookie` headers so
     Nextcloud does not trigger CSRF checks against Basic auth). No CORS configuration is needed,
     and IndexedDB stays isolated on your own domain.
  2. **Reverse-proxy CORS headers in front of Nextcloud:** allow only Brulion's exact origin
     (`Access-Control-Allow-Origin: https://notes.example.com`, never `*` with `Authorization`),
     allow `OPTIONS, PROPFIND, MKCOL, GET, HEAD, PUT, DELETE, MOVE, COPY`, allow headers
     `Authorization, Content-Type, Depth, Destination, If-Match, If-None-Match, Overwrite`, expose
     `ETag, OC-ETag, DAV`, and answer `OPTIONS` preflights with `204` without requiring
     authentication.
  3. **Native desktop or Android app:** not subject to browser CORS rules, supports E2EE WebDAV
     sync, and supports Syncthing.

## Browser Capabilities & Limitations

`web/src/rpc/browserParity.ts` and `web/src/rpc/pwaRuntime.ts` provide standalone browser support
for features that otherwise use native Tauri commands:

- **Notifications (reminders):** `startWebReminderWatcher` (`web/src/rpc/pwaRuntime.ts`) polls
  `calendar.range` every 30 s when Web Notifications are enabled and permission is granted, posting
  notifications through `ServiceWorkerRegistration.showNotification` (required by Chrome on
  Android) or `new Notification`. Clicking a notification focuses or opens the Brulion window
  (`web/public/sw.js`). Reminders fire **only while the tab or installed PWA is open**.
- **AI chat:** direct browser requests (`fetch`) to OpenAI-compatible endpoints (including local
  Ollama with CORS enabled) and Anthropic (`anthropic-dangerous-direct-browser-access`). On-device
  GGUF models (`llama-server`) require the native desktop app.
- **Remote AI agents (`brulion-cli acp serve`):** reachable from a browser only when the server
  allows the Brulion page's origin (`--allowed-origin https://…`, or NixOS
  `services.brulion-acp.allowedOrigins`) over HTTPS (see [docs/CLI.md](CLI.md)).
- **GitHub / GitLab / Forgejo & CalDAV:** GitHub's `api.github.com` allows browser CORS out of the
  box; self-hosted GitLab/Forgejo and CalDAV servers require CORS headers for the page's origin (or
  a same-origin reverse proxy). Most public `.ics` calendar feeds do not send CORS headers and
  cannot be fetched directly from a browser.
- **Import, export, publishing, semantic search, automations & PDFs:** browser-side Markdown /
  Obsidian / Logseq / CSV import, export, static HTML and password-protected `BRL1` Web Crypto
  publishing, pure-TypeScript hybrid TF-IDF + trigram semantic search, `localStorage`-persisted
  vault automations, and PDF metadata/outline inspection with persistent annotations.
- **Gym exercise catalog:** the Gym view's Catalog tab searches the full bundled catalog (879
  exercises, Polish/English instructions, free-exercise-db photos) through `gym.exercises`, which
  `brulion-app-shell` answers inside `brulion_wasm.wasm` exactly as in the native apps; the catalog
  was already compiled in (the built-in `silownia` extension's deflated data), so the bundle grows
  only by the search code. The photos themselves load from `raw.githubusercontent.com` (CORS-free
  `<img>`), subject to the "Pictures from the internet" setting.
- **WebAssembly plugins (`wasmi`):** pure-Rust `wasmi` runs inside `brulion_wasm.wasm`, so
  built-in and notebook-folder WASM plugins (`Plugins/`, `Wtyczki/`, `Erweiterungen/`) run directly
  in the browser over `MemFs` ([docs/WASM-PLUGINS.md](WASM-PLUGINS.md)). Luau scripting
  (`brulion-extensions`) is native-only.
- **Pictures from the internet, clipboard & mobile keyboard:**
  - External images and fetches follow browser CORS and mixed-content rules (an `https://` page
    blocks `http://` subresources).
  - Clipboard copies use the browser Clipboard API (requires a secure context and a user gesture;
    pasting arrives via browser `paste` events; there is no X11 primary selection).
  - On mobile browsers, `web/index.html` requests
    `viewport-fit=cover, interactive-widget=resizes-content` so Chrome, Edge, Brave, and Firefox
    132+ resize the layout viewport cleanly above the on-screen keyboard; browsers that ignore
    `interactive-widget` (such as iOS Safari) resize only `visualViewport`.
- **PWA manifest & icons (`web/public/`):** `manifest.webmanifest` defines standalone display,
  icons (`web/public/icons/`), shortcuts, and a GET `share_target`. Note that unlike the native
  Android app ([docs/ANDROID.md](ANDROID.md#share--brulion)), browser share-target query handling
  and `web+brulion:` protocol registration are not currently wired in the React/WASM runtime.
- **Summary of limitations compared with native apps:**
  - No reminders while the tab/PWA is closed.
  - No direct local-folder access or Syncthing (use snapshot export/import or WebDAV sync).
  - No E2EE WebDAV sync (native apps only).
  - No `brulion-cli`, remote-control socket, Code Mode PTY/terminal, local ACP spawning, Luau VM,
    or on-device `llama-server` / Whisper binaries.
  - Integration credentials entered in the browser (AI keys, GitHub tokens, CalDAV/WebDAV
    passwords) live in browser storage (`sessionStorage` / `localStorage`) of the page's origin.
  - No single-file `file://` HTML build: the Qt/Emscripten single-file pipeline was removed with Qt;
    the browser edition ships as a static site (`brulion-web-wasm-<version>.zip`) served over
    HTTP(S).

## `wasm32-unknown-unknown` Target Configuration

- **`getrandom 0.3`**: Enabled with `features = ["wasm_js"]` under
  `[target.'cfg(target_arch = "wasm32")'.dependencies]` together with
  `rustflags = ['--cfg', 'getrandom_backend="wasm_js"']` in `src-wasm/.cargo/config.toml`.
- **`jiff 1.1`**: Enabled with `features = ["std", "alloc", "js"]` on `wasm32` so browser clock
  and timezone APIs never panic. The core crates' `tzdb-bundle-platform` feature bundles the
  whole IANA database (`jiff-tzdb`) into `brulion_wasm.wasm`; the browser clock looks its zone up
  there ("Local time zone" below). The native tests add `tzdb-bundle-always` as a dev-dependency
  so `TimeZone::get("Europe/Warsaw")` works on a host without `/usr/share/zoneinfo`.
- **`mlua-sys 0.14`**: Enabled with `features = ["external"]` on `wasm32` to skip the `luau0-src`
  C++ build script; `brulion-app-shell` never instantiates the Luau VM in the browser.
- **`wasmi 2.0` (`brulion-wasm-plugins`)**: Compiled natively into `brulion_wasm.wasm` (100% pure
  Rust, zero C/C++ dependencies), enabling live discovery and sandboxed execution of WebAssembly
  plugins stored as special-folder Markdown notes (`Plugins/`, `Wtyczki/`, `Erweiterungen/`) via
  `extensions.list` and `extensions.runCommand` directly inside the browser over `MemFs` (see
  [docs/WASM-PLUGINS.md](WASM-PLUGINS.md)). The built-ins' commands run the same way. A command
  that asks (`ask`, `choose`, `form`) comes back with its `question`; `extensions.answerQuestion`
  runs it again with the answers so far, and only a command that has ended writes into the
  notebook (`rust/crates/brulion-app-shell/src/ext_command.rs`). An answer to a question that no
  command waits on is an error. Luau of the notebook does not run
  here: such an extension offers no commands or views, its row and its approval dialog say so, and
  `brulion.ai` of a plugin is an error, since the browser edition asks no model for extensions.
  A plugin's reactions (`hooks`) are not called in the browser
  ([docs/EXTENSIONS.md](EXTENSIONS.md) "Hooks").

### Local time zone

The shell reads reminders, journal days and `:LOGBOOK:` clocks in local wall-clock time, so it
needs the browser's real time-zone *rules*, not one offset: a clock `2026-10-25 01:30–03:30` in
`Europe/Warsaw` (the night the clocks go back) lasted 3 hours, and `2026-03-29 01:30–03:30` 1 hour;
a fixed UTC+1 offset counts 2 hours for both, as the browser edition did before.

`BrowserClock::time_zone()` (`src-wasm/src/clock.rs`) asks the browser on every call for
`Intl.DateTimeFormat().resolvedOptions().timeZone` and `new Date().getTimezoneOffset()` (a
`ZoneProbe`) and resolves them with `resolve_time_zone`:

1. A name that is non-empty after trimming, ASCII, at most 64 bytes and known to the bundled
   database (`jiff::tz::TimeZone::get`) gives that IANA zone with its daylight-saving rules.
2. Anything else — no `Intl`, an empty or blank name, an unknown or malformed one
   (`"Invalid/Zone"`, `"Europa/Żółw"`) — falls back to the fixed offset of `getTimezoneOffset()`,
   and an offset that is not finite or not one jiff accepts to UTC. Nothing panics.

The last probe and its zone are kept, so an unchanged answer is not looked up again.

**Why the bundled database.** The alternatives were (a) the offset per instant from JavaScript
(`new Date(ms).getTimezoneOffset()` for every conversion): exact, but the shell's index and
`brulion-index`'s `tasktime` take a `jiff::tz::TimeZone`, which cannot call back into JavaScript,
so it would need changes across `rust/crates/`; and (b) a POSIX `TZ` string, which the browser
does not expose. The `jiff-tzdb` database is already in the binary — the core crates enable
`tzdb-bundle-platform`, which bundles it on `wasm32` — so looking the name up costs no download.
Measured on the release cdylib (`cargo build --release --target wasm32-unknown-unknown --lib`,
`opt-level = "s"`, thin LTO) at 0.50.1 the module went from 22,958,322 to 22,957,657 bytes (−665 B): the database was already there, and the new code is smaller than the noise of a rebuild. A zone newer than the bundled database (or a browser
that reports a non-IANA name) gets the offset fallback until the next release updates `jiff-tzdb`.

**Following changes while the page is open.** `BrowserShell` asks the clock before every request
(`rpc_json_structured`, `reload_active_vault`, `import_snapshot_json`) and hands a changed zone to
`AppShell::set_time_zone` — the same path the desktop takes when the system zone changes: the
shell, the open notebook's index and the vault's clock take the new zone, reminders and journal
days follow at once, and a note's `:LOGBOOK:` totals are re-read in the new zone when the note is
next indexed. A tab left open across an OS time-zone switch therefore takes the new zone with the
next request; on the offset fallback, so does a daylight-saving change (the offset changed). With
an IANA zone a daylight-saving change needs nothing: the rules already cover it.

Tests: the `clock::tests` unit tests (valid names, blank / malformed / Polish unknown names,
offsets jiff cannot hold, a probe that changes) and the `time_zone` module of
`src-wasm/tests/browser_shell.rs` (both Warsaw nights counted 3 h / 1 h through
`tasks.timeSummary`, the fallback, a running shell following its browser's changes). A
`wasm32`-only test that the live clock is not a fixed offset when `Intl` names a zone is built by
`cargo check --target wasm32-unknown-unknown --all-targets`; this workspace has no wasm test runner.

## Building & Verifying

Four GitHub Actions workflows verify and ship the Rust+WASM browser edition (the sole browser
runtime following Phase 10 removal of legacy Qt/Emscripten):

- **`.github/workflows/wasm-shell.yml`** — validates `src-wasm/Cargo.lock`, formatting, `cargo-deny`,
  native Clippy + integration tests (covering the RPC contract, multi-vault deletion, offline
  documentation, and snapshot round-trips), `wasm32-unknown-unknown` Clippy, and the linked
  `brulion_wasm.wasm` cdylib artifact on every push/PR touching `src-wasm/` or `brulion-app-shell`.
- **`.github/workflows/wasm-pages.yml`** — builds the relocatable production browser bundle
  (`BRULION_BASE=./`) via `scripts/wasm-web-pack.sh` (`dist-wasm-web/site/` and
  `dist-wasm-web/brulion-web-wasm-<ver>.zip`) and runs a Node 22 ESM runtime smoke test against the
  staged WASM module. It does not deploy Brulion's GitHub Pages site (below).
- **`.github/workflows/fdroid.yml`** — deploys GitHub Pages after each stable release: the
  published `brulion-web-wasm-<ver>.zip` is unpacked into **`app/`**
  (`https://janusz-bit.github.io/brulion/app/`), next to the download page and Brulion's own
  F-Droid repository in `repo/`. Because the bundle is built with relative addresses, the same zip
  runs under `app/` unchanged; `scripts/fdroid-repo.sh` checks that it holds `index.html`,
  `404.html`, `sw.js`, `manifest.webmanifest`, `wasm/brulion_wasm.js` and
  `wasm/brulion_wasm_bg.wasm` before the site goes up.
- **`.github/workflows/web-e2e.yml`** — runs the headless Chromium Playwright E2E suite across
  Desktop and Mobile viewports against the production bundle (below).

Local Rust/WASM verification:

```sh
cd src-wasm
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo clippy --locked --target wasm32-unknown-unknown --lib -- -D warnings
cargo build --locked --target wasm32-unknown-unknown --lib
# Produces target/wasm32-unknown-unknown/debug/brulion_wasm.wasm
```

To generate the browser JS/TS wrapper bundle for `web/` via `wasm-pack`, or build the full static
site and release zip:

```sh
npm --prefix web run wasm:build               # quick wasm-pack build into web/src/wasm/
npm --prefix web run wasm:build:node          # debug Node/Vitest build into dist-wasm/node/
BRULION_BASE=./ bash scripts/wasm-web-pack.sh # relocatable site/ + brulion-web-wasm-<ver>.zip (default base)
```

### Node Vitest Backend Harness (Phase F5)

`web/src/test/wasmNodeTransport.ts` lets Vitest integration tests run React components and
`appStore` directly against compiled `brulion-wasm` (`brulion-app-shell` over `MemFs` with
`BrowserClock::set_fixed_utc_ms` and snapshot resets), reducing drift from
`web/src/rpc/transports/mock.ts`.

Build the local module (defaults to fast unoptimized `--dev` output in `dist-wasm/node/`, covered
by `.gitignore`; pass `--release` for much faster PBKDF2-SHA512 encryption tests or `--out-dir DIR`
to customize):

```sh
bash scripts/wasm-node-build.sh
# or via npm script:
npm --prefix web run wasm:build:node
```

`scripts/wasm-node-build.sh` uses `wasm-bindgen --target web` because `web/package.json` is
`"type": "module"`; the helper loads the ES module via Node 22's `createRequire` (`require(esm)`)
so Vitest's `node:vm` runner never fails on missing dynamic `import()` callbacks, initializes the
compiled `WebAssembly.Module` synchronously via `initSync({ module })`, and calls
`install_global_bridge` (saving and restoring `globalThis.__BRULION_WASM__` unless
`installGlobal: true` is requested) so synchronous `appStore` event listeners (`vault.changed`) can
re-enter `rpc()` safely without hitting `wasm-bindgen`'s `FnMut` recursion guard.

Artifact lookup order:

1. `BRULION_WASM_NODE_DIR` (explicit override — no silent fallback to other paths)
2. `dist-wasm/node/` (`npm --prefix web run wasm:build:node`)
3. `web/src/wasm/` (`npm --prefix web run wasm:build`)
4. `dist-wasm-web/site/wasm/` (`scripts/wasm-web-pack.sh`)

Skip vs. fail-loud behavior:

- During normal `npm --prefix web run check`, suites using `describeWithNodeWasm(...)` stay green
  on hosts without a local WASM build by printing an explicit `[brulion-wasm-vitest] SKIPPED ...`
  notice (with searched paths and the build command) and calling `describe.skip`.
- Setting `BRULION_REQUIRE_WASM_VITEST=1` makes missing or incomplete artifacts **fail loudly**
  instead of skipping, so explicit runs and CI lanes never silently pass without running:

```sh
npm --prefix web run test:wasm
# equivalent to:
BRULION_REQUIRE_WASM_VITEST=1 npm --prefix web test -- \
  src/rpc/wasmNodeBases.test.ts src/store/wasmNodeEncryption.test.ts
```

Current integration suites wired to the harness:

- `web/src/rpc/wasmNodeBases.test.ts` — real `bases.evaluate`, YAML validation, `onlyNew`
  (case-insensitive and NFC/NFD Polish diacritics), `expectedHash` CAS, and `bases.saveCells` batch
  CAS edits over `MemFs` with `Europe/Warsaw` fixed clock and `resetSnapshot`.
- `web/src/store/wasmNodeEncryption.test.ts` — real `appStore` encrypted-note lifecycle
  (`encryptNote` → `lockEncryptedNote` → wrong-password rejection & `note_locked` guard →
  `unlockEncryptedNote` → `decryptNotePermanently`) with Polish diacritics (`ąćęłńóśźż`).

Minimal example:

```ts
import { afterEach, beforeEach, expect, it } from 'vitest';
import {
  buildMinimalSnapshot,
  createNodeWasmHarness,
  describeWithNodeWasm,
  type NodeWasmHarness,
} from '@/test/wasmNodeTransport';

describeWithNodeWasm('real brulion-wasm integration', () => {
  let harness: NodeWasmHarness;

  beforeEach(async () => {
    harness = await createNodeWasmHarness({
      language: 'pl',
      fixedClockUtcMs: Date.UTC(2026, 11, 22, 12, 0, 0),
      fixedClockTz: 'Europe/Warsaw',
      snapshot: buildMinimalSnapshot({ files: { 'Notatka.md': '# Zażółć\n' } }),
    });
  });

  afterEach(() => harness.dispose());

  it('reads note from MemFs', async () => {
    const page = await harness.client.call('page.read', { pageId: 'Notatka.md' });
    expect(page.content).toContain('Zażółć');
  });
});
```

## Headless Chromium Playwright E2E Suite

`tests/web/wasm-app.e2e.mjs` (configured by `tests/web/wasm-app.config.mjs`) verifies the real
production React/Vite + `brulion_wasm` site in headless Chromium across two viewport projects:
**`desktop`** (`1280×800`) and **`mobile`** (`390×844`, `hasTouch: true`, `isMobile: true`).

The suite starts an ephemeral local HTTP server (`127.0.0.1:0`) serving `$BRULION_WASM_SITE`
(default `dist-wasm-web/site`) and checks:

1. **Real WASM auto-boot & layout hygiene** — confirms `window.__BRULION_WASM__` is live (not the
   mock fallback), seeded starter journal notes (`Witaj w Brulionie`, `Architektura WASM`) render,
   zero `[object Object]`, boot, `pageerror`, or `console.error` regressions occur, and the mobile
   viewport has zero horizontal overflow.
2. **Full core navigation** — exercises all 12 core views (`Tasks`, `Calendar`, `Search`, `Habits`,
   `Flashcards`, `Canvas`, `All Pages`, `Tags`, `Graph`, `Attachments`, `Settings`, `Journal`) via
   the Desktop Rail and Mobile Pill/Drawer.
3. **Interactive mutations & IndexedDB reload persistence** — quick-captures a journal note, adds
   and completes a task, switches live Dark (`Nocny 2`) → Light (`Papier 2`) theme and Polish →
   English language, verifies the debounced IndexedDB snapshot (`brulion-wasm` / `vault-snapshots`
   / `brulion:wasm:snapshot:v1`) is written, and confirms both captured content and completed task
   state survive a full `page.reload()`.
4. **The stored snapshot is never written over** — a snapshot of an unknown version and a damaged
   one, put into IndexedDB before the start, open the recovery dialog; edits, `pagehide` and a
   reload leave the stored bytes as they are; the download is those bytes; "Retry" restores the
   notebook once the stored value is good; "Start fresh" leaves the old snapshot under a
   `…:quarantine:…` key; Settings → Backups then lists it with its date and size, downloads those
   bytes, keeps the notebook in use when "Restore" is refused, and deletes it only after the
   confirmation dialog.
5. **Two tabs** — a second page of the same browser context is paused with the notice, takes over,
   and edits another note; both notes are in the stored snapshot and on screen after a reload, and
   the paused tab's own changes never reach the storage.
6. **Save failure notice, export & retry** — makes `IDBObjectStore.prototype.put` (and the
   snapshot `localStorage` fallback) fail with `QuotaExceededError`, edits a note, verifies the
   non-blocking localized notice appears without blocking the app, exports a valid JSON snapshot
   containing the unsaved note, and verifies clicking **Retry** after unblocking storage saves the
   pending edit to IndexedDB, clears the notice, and survives a reload.
7. **PWA build-id upgrade, mismatch handshake & offline reload** — serves Build A until its Service
   Worker activates, swaps the served directory to Build B with a different build id, reloads once,
   and verifies matching Build B frontend/WASM build ids and working RPC; verifies offline reloads
   still boot both before and after Build B's Service Worker takes over and prunes Build A's cache;
   and verifies stale WASM responses recover via `?fresh=…` or at most one reload with no loop.

Running locally via `scripts/web-test.sh` (which also handles NixOS `nix-ld` browser libraries
automatically):

```sh
BRULION_BASE=./ bash scripts/wasm-web-pack.sh
scripts/web-test.sh --install            # first run: npm ci + Playwright Chromium
scripts/web-test.sh                      # Desktop + Mobile Chromium E2E
scripts/web-test.sh -- --project=mobile  # single viewport project
scripts/web-test.sh --clipper            # Web Clipper extension E2E (Chromium + brulion-cli)
scripts/web-test.sh --publish            # password-protected published pages (Chromium + Firefox + brulion-cli)
```

HTML reports and failure traces are written to `tests/web/playwright-report-{wasm-app,clipper,publish}/`
and `tests/web/test-results-{wasm-app,clipper,publish}/`. In CI, `.github/workflows/web-e2e.yml`
runs on pull requests touching `web/**`, `src-wasm/**`, `scripts/wasm-web-pack.sh`, or the
Playwright config/spec (and on `workflow_dispatch`), reusing `.github/workflows/wasm-pages.yml`
(`deploy: false`) to build the `brulion-wasm-web` artifact before running
`npx playwright test -c wasm-app.config.mjs` and uploading `web-wasm-e2e-report`.

For browser release bundling (`scripts/wasm-web-pack.sh`), the GitHub Pages layout and who deploys
it (`.github/workflows/fdroid.yml`: download page, `repo/`, `app/`; `wasm-pages.yml`'s own `deploy`
input is refused on a site that holds the F-Droid repository), and unified release orchestration,
see [docs/RELEASE_TAURI.md](RELEASE_TAURI.md#github-pages-download-page-f-droid-repository-browser-edition).

## Writing help in the browser

The editor's writing help (rewrite, continue, summarize; docs/UI.md "The dialog in the Tauri/web
app") asks the AI provider chosen in Settings → AI from the page (`browserWritingRun` in
`web/src/rpc/browserParity.ts`, over `fetch`, with the same CORS limits as the chat). The prompt is
built in Rust, not written again in TypeScript: `writing.request` returns the system text, the one
user message and the token budget for a run (preset, target language, the user's words, the text and
its context), and `writing.finish` cleans the provider's answer for the note, diffs it and returns the text that "Replace" writes (`replacement`). Every
failure — no provider, a provider error, an unreachable endpoint, a refusal, an empty answer — comes
back as an error; nothing is made up. The request ends with the window's "Stop", Esc, closing or
another block (an `AbortSignal` reaches `fetch`) and has a time limit of five minutes (the desktop
app's); an answer the provider stopped at its length limit (`max_tokens`, `length`) is returned with
`cutOff`, which the dialog shows as a note. `writing.finish` refuses an answer or a text over
`brulion_writing::MAX_ANSWER` (100 000 characters), and `writing.request` builds no prompt for a
request that cannot be sent.
