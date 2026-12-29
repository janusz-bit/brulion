# RFC: Fast UI Flow Specification & Validation

**Status:** Proposed RFC (requested by the owner on 2026-12-26; gated behind **Post-UI Independent Live QA** P0/P1 convergence in `TODO.md`).

This RFC defines a fast, deterministic, declarative UI flow testing and visual-validation layer for
Brulion, inspired by high-throughput agent-oriented interface test specs ("hundreds of flows,
thousands of UI states in seconds" with per-step assertions, performance checks, and frame-level
visual diffing), adapted to Brulion's actual Rust + WebAssembly + Tauri v2 + native-UI-preparation
architecture (`docs/ARCHITECTURE.md`, `docs/WASM.md`, `docs/TAURI.md`, `docs/NATIVE-UI.md`).

## 1. Motivation & Problem Statement

AI agents can implement UI features and refactors rapidly, but regressions hide in the cross-product
of:

* **UI configuration:** theme (`Nocny 2` / `Papier 2`), language (`en` / `pl` / `de`), density
  (`comfortable` / `compact`), `borderlessSheet`, editor mode (`outliner` / `source` / `reading`),
  `vimMode`, and viewport band (`1280×800`, `412×915`, `360×800`, `844×390`).
* **Vault & domain state:** empty notebook, rich `qa-vault` with Polish diacritics (`ąćęłńóśźż`),
  encrypted notes (locked vs unlocked), sync conflict copies, multi-year habit/gym/flashcard
  histories, malformed drawings/YAML, and active AI/ACP agent threads.
* **Step-by-step interaction invariants:** stray JS/console errors, horizontal overflow, clipped
  popups, broken focus return, touch-target violations (`DESIGN.md`), stale React state after
  notebook switch, and per-step render/latency regressions.

Brulion already settled that *"UI/UX quality is bound by tests and shared primitives first, by
skills second"* (`docs/DECISIONS.md`, 2026-12-20). Today, however, there is a wide speed and
fidelity gap between fast `jsdom` unit tests and slow full-process E2E suites.

## 2. Baseline: Current Test Pyramid & Measured Bottlenecks

| Layer | Current implementation | Strengths | Measured bottlenecks |
| --- | --- | --- | --- |
| **Rust core & shell** | `cargo test --workspace` (`rust/`, `src-wasm/`, `src-tauri/`, `plugins/`) | Fast, real logic over `MemFs` / `FakeClock` | No DOM, CSS, React state, or layout engine |
| **Frontend unit/integration** | Vitest (`jsdom`) across 440 test files using `web/src/rpc/transports/mock.ts` (11,857 lines) | Fast feedback on React components & store actions | `mock.ts` duplicates Rust backend semantics and can drift from `brulion-app-shell`; `jsdom` has no real CSS layout or paint |
| **Browser WASM E2E** | Playwright headless Chromium against `dist-wasm-web/site` (9 focused specs `tests/web/wasm-app*.e2e.mjs`, shared helpers `tests/web/lib/wasm-app-{config,helpers}.mjs`, `tests/web/wasm-app.config.mjs`) | Real Chromium layout/paint + real Rust `brulion-app-shell` over `MemFs`; sharded and parallelized via `BRULION_WEB_WORKERS` (`1` locally, `4` on CI, `fullyParallel: true`) | Tests still reload pages and rebuild state instead of resetting in memory (Phase F1) |
| **Desktop Tauri E2E & Scenes** | 113 Node 22 specs in `tests/desktop/` + `scripts/desktop-qa-sweep.mjs` + `scripts/app-control-scenes.mjs` | Real Tauri v2, WebKitGTK/WKWebView/WebView2, `StdFs`, watcher, OS tray/keychain; `app-control-scenes.mjs` reuses one persistent `Control` socket per window size | `tests/desktop/` performs 129 cold app starts (`97` `useApp(` + `32` `App.start(` calls) per run (Phase F4) |
| **Android Emulator E2E** | `tests/android/` + `scripts/mobile-qa-sweep.mjs` over adb + WebView CDP | Real Android WebView, Kotlin plugin, SAF, AlarmManager | Heavy emulator lane (nightly / `e2e-android` label) |

### Why Brulion Has an Architectural Advantage

Cloud-backed desktop apps must build and maintain a separate local API emulator (for example over
SQLite) to achieve fast deterministic UI flow validation. Brulion does not:

* **Real in-memory backend already exists:** `src-wasm/src/lib.rs` (`WasmAppShell`) and
  `src-wasm/src/bridge.rs` (`BrowserShell`) run the exact same 229-method pure-Rust
  `brulion-app-shell` over `MemFs` and `BrowserClock`.
* **Complete in-memory snapshots already exist:** `VaultSnapshot` v1 (`export_snapshot_json` /
  `import_snapshot_json` in `src-wasm/src/bridge.rs`, exposed via `WasmBridge` in
  `web/src/rpc/transports/wasm.ts`) serializes `files`, `extra_vaults`, `backups`, `recent_vaults`,
  `settings` (`AppSettingsSnapshot`), `spell_enabled`, `spell_languages`, and `extension_enabled`.
* **Live layout, error, and coverage probes already exist:** `web/src/shell/layoutProbe.ts`
  (`collectLayoutHealth`), `web/src/shell/jsErrorLog.ts` (`getJsErrorSnapshot`),
  `web/src/shell/qaCoverage.ts` (`window.__BRULION_QA_COVERAGE__`),
  `tests/android/mobile-surface-manifest.json` (kept 1:1 with code by
  `tests/scripts/tst_mobile_qa_manifest.py`), and `tests/android/lib/qa-vault.mjs`
  (`buildQaVaultSpec(now)`).
* **Scene diffing and scripted AI agents already exist:** `tests/desktop/lib/png.mjs` +
  `tests/desktop/lib/scenes.mjs` (`diffSets`, `renderDiffMarkdown`) and
  `scripts/ux-bench/fake-agent.mjs` (exercised in `tests/desktop/ux-bench-chat-start.test.mjs`).

## 3. Target Architecture & Principles

```
┌──── Tier 4: Real Platform Native E2E (unchanged truth for OS & WebView bugs) ───────────────┐
│  tests/desktop/ (Tauri: Linux/macOS/Windows, pooled where stateless) · tests/android/ (CDP) │
├──── Tier 3: Fast Declarative UI Flow Runner (NEW middle layer, CI PR gate) ─────────────────┤
│  Declarative JSON flow specs (flow-spec.v1) + canonical VaultSnapshot fixtures              │
│  Warm headless Chromium worker pool (N tabs) → real brulion-wasm (MemFs + fixed clock)      │
│  Per-step invariants: jsErrorLog · layoutProbe · MemFs state · perf budget · optional PNG   │
├──── Tier 2: Frontend Component & Store Tests ───────────────────────────────────────────────┤
│  Vitest (jsdom) — shrinking web/src/rpc/transports/mock.ts drift via optional Node WASM     │
├──── Tier 1: Pure Rust Core, Shell, Host & Plugin Tests ─────────────────────────────────────┤
│  cargo test --workspace (rust/, src-wasm/, src-tauri/, plugins/)                            │
└─────────────────────────────────────────────────────────────────────────────────────────────┘
```

### Core Principles

1. **Real Rust backend in memory — never an ad-hoc fake API.** Flow specs execute against compiled
   `brulion-wasm` (`brulion-app-shell` over `MemFs`), so Markdown parsing, indexing, search,
   encryption, Bases, Canvas, Dataview, calculations, and WASM plugins run real Rust code.
2. **Language-neutral declarative JSON specs — no Rune or extra scripting language.** Introducing a
   new scripting language (such as Rune) beside Rust, TypeScript/Node 22, and Luau would add VM
   maintenance, syntax learning cost, and `rust/deny.toml` audit surface with no gain. Schema-validated
   JSON specs extend `scripts/app-control-scenes/core.json`, `web/src/shell/ipcUiMethods.json`, and
   `tests/android/mobile-surface-manifest.json`, and stay directly reusable if native platform UIs
   (SwiftUI, Jetpack Compose, GTK4, WinUI 3 — `docs/NATIVE-UI.md`) adopt accessibility-tree flow
   drivers in Phase N3/N4.
3. **No green stubs or production backdoors.** Test-only seams (fixed clock, in-place flow reset,
   animation suppression, scripted ACP agent adapter) MUST be opt-in test-harness hooks that are
   inactive in normal user sessions, never report fake `{ ok: true }` results in production, and
   never weaken vault path jailing, E2EE lock rules, or untrusted-note sanitization
   (`docs/THREAT_MODEL.md`).
4. **Honest speed budgets (two execution tiers).** Full per-step PNG encoding across thousands of
   steps is CPU-bound on 2–4 vCPU GitHub Actions runners. Therefore:
   * **Fast validation mode (default PR gate):** executes DOM actions, `layoutProbe`, `jsErrorLog`,
     backend `MemFs` assertions, and step latency budgets across hundreds of flows with zero PNG
     encoding overhead (target: tens of seconds on CI).
   * **Frame-capture & visual-diff mode (`--frames` / `--visual-diff` / automatic on failure):**
     captures CDP screenshots for selected checkpoints or every step in a failing/inspected flow,
     computes deterministic pixel diffs, and emits an HTML filmstrip report with per-step metadata
     overlays (`Flow / Fixture / Step NNN Action: target`).
5. **Constrained-host discipline.** Following `CLAUDE.md` ("Resource limits on constrained dev
   machines"), runner concurrency (`--workers`) defaults conservatively on low-RAM hosts (such as
   the 3.7 GB RAM Raspberry Pi 4) and scales up automatically on multi-core CI runners.

## 4. Detailed Design

### 4.1 Deterministic Runtime Seams (`src-wasm/` & `web/`)

To switch from one flow to the next in ~1–5 ms without restarting Chromium or recompiling
`brulion_wasm_bg.wasm`, four clean seams are required:

1. **Fixed clock in `brulion-wasm`:** `BrowserClock::fixed` and `BrowserClock::fixed_utc_ms`
   already exist in `src-wasm/src/clock.rs` for native tests. Expose an explicit harness method on
   `WasmAppShell` (for example `set_fixed_clock_utc_ms(Option<i64>, Option<String>)`) and mirror
   the timestamp in the browser test page (`Date` + IANA time zone) so relative dates, journal
   "today", reminders, habit streaks, and visual diffs never drift across midnight or runner time
   zones.
2. **In-place flow reset (`resetForFlow`):** Calling `bridge.importSnapshot(json)` today replaces
   `MemFs` and emits `vault.changed`, but transient React/Zustand state (open modals, unsaved
   drafts, tabs, toast history, `jsErrorLog`, `qaCoverage`, IndexedDB debounce timers in
   `web/src/rpc/wasmPersistence.ts`) persists across calls. Add an opt-in test-harness reset hook
   (active only when booted with an explicit harness flag, bypassing IndexedDB persistence) that:
   * cancels pending persistence/debounce timers and clears transient Zustand UI slices in
     `web/src/store/appStore.ts`,
   * resets `jsErrorLog` and `qaCoverage` counters for the flow,
   * imports the target `VaultSnapshot` via `bridge.importSnapshot(snapshotJson)` and awaits a
     clean `app.bootstrap` + view settle.
3. **Deterministic motion suppression:** Support an opt-in harness CSS attribute (alongside
   `prefers-reduced-motion: reduce`) that zeroes transition/veil durations (such as the 320 ms
   theme-switch veil noted in `scripts/app-control-scenes.mjs:46`), removing arbitrary
   `sleep(150)` / `sleep(400)` waits.
4. **Opt-in scripted ACP/AI transport for browser WASM flows:** On desktop,
   `scripts/ux-bench/fake-agent.mjs` drives deterministic ACP agent turns (thoughts, plans, file
   diffs, permission prompts, streamed Markdown). In `web/src/rpc/nativeBridge.ts`, `acp*`
   functions currently gate on `isTauriRuntime()`. Expose a clean, harness-only scripted ACP
   provider interface (never loaded in production builds or default user sessions) so fast browser
   flows can validate `AgentsView`, Code diff panels, permission/question cards, message queues,
   cancellation, and error handling without a live LLM or Tauri backend.

### 4.2 Canonical Fixture Snapshot Library

Instead of each test hand-authoring notes through the UI, generate deterministic `VaultSnapshot`
JSON fixtures once per run (or cache in memory per worker) from pure JS/Rust builders built on top
of `tests/android/lib/qa-vault.mjs` (`buildQaVaultSpec(fixedNow)`):

| Fixture ID | Contents & purpose |
| --- | --- |
| `empty` | Fresh empty notebook for onboarding, empty states, and first-note creation flows |
| `qa-vault-{pl,en,de}` | Full kitchen-sink vault (journal, pages, Polish diacritics `ąćęłńóśźż`, tasks, reminders, Bases, Canvas, flashcards, habits, gym, attachments, PDF, templates, extensions) in each UI language |
| `encrypted-locked` / `encrypted-unlocked` | Encrypted daily/periodic/regular pages (`.mdenc`) covering lock/unlock, scrub-on-lock, and no-plaintext-twin invariants |
| `sync-conflicts` | Conflict copies (`.conflict-*.md`) and external-edit scenarios for `ConflictResolver` and toast flows |
| `long-history-habits` | Multi-year daily notes and habit/gym history for performance and plugin budget regressions |
| `large-vault-perf` | Scaled synthetic notebook (hundreds/thousands of notes and links) for search, graph, All Pages, and typing latency budgets |
| `code-agent-session` | Seeded Code project + scripted ACP agent turns (diffs, approvals, question cards, queued prompts) |

### 4.3 Declarative Flow Specification Schema (`flow-spec.v1`)

Flow specs live as schema-validated JSON files (for example under `tests/web/flows/*.flow.json`),
aligned with the semantic selector vocabulary already shared by `web/src/shell/ipcUiMethods.json`,
`scripts/app-control-scenes/core.json`, and `tests/android/mobile-surface-manifest.json`:

```json
{
  "schema": 1,
  "id": "tasks-create-and-filter-pl",
  "domain": "planning",
  "fixture": "qa-vault-pl",
  "clockUtcMs": 1797933600000,
  "viewport": "1280x800",
  "appearance": { "theme": "dark", "language": "pl", "density": "comfortable" },
  "budgets": { "maxStepMs": 500, "maxLongTaskMs": 150 },
  "steps": [
    { "action": "navigate", "to": "tasks" },
    { "action": "assertVisible", "objectName": "tasks-view" },
    { "action": "click", "type": "textbox" },
    { "action": "type", "text": "Sprawdź żółty plik #pilne" },
    { "action": "key", "sequence": "Enter" },
    { "action": "click", "objectName": "tasks-filter-toggle" },
    { "action": "click", "objectName": "tasks-filter-search" },
    { "action": "type", "text": "żółty" },
    { "action": "assertText", "objectName": "tasks-view", "contains": "Sprawdź żółty plik" },
    { "action": "assertVaultFile", "path": "journals/2026-12-22.md", "contains": "Sprawdź żółty plik" },
    { "action": "captureFrame", "label": "task-added-and-filtered" }
  ]
}
```

Every step automatically evaluates **universal invariants** unless a step explicitly opts into
testing an error state (`expectError`):

1. **Zero runtime errors:** `getJsErrorSnapshot()` count unchanged (zero), zero uncaught browser
   `pageerror` / `console.error`.
2. **Layout health:** `collectLayoutHealth()` reports `renderError === null`, `overflow === false`,
   `clippedPopups.length === 0`, and zero unallowlisted `DESIGN.md` findings compared against
   `tests/android/layout-health-allow.json`.
3. **No broken formatting:** visible text contains no `[object Object]` or uninterpolated
   `{{placeholder}}` leaks.
4. **Performance budget:** step duration (action → DOM/RPC settle) and browser Long Tasks stay
   within declared budgets (with generous CI safety margins to avoid noisy flakes, logging actual
   p50/p95 timings to the run report).
5. **Coverage ledger:** visited destinations, Settings sections, overlays, menus, and pairwise
   appearance profiles accumulate in `window.__BRULION_QA_COVERAGE__` and are checked against
   `tests/android/mobile-surface-manifest.json`.

### 4.4 Parallel Runner, Frame Capture & Visual Diffing

* **Worker pool implementation:** Start with a zero-new-Rust-dependency Node 22 + Playwright/CDP
  runner in `tests/web/` so `.github/workflows/web-e2e.yml` reuses the already cached headless
  Chromium binary and NixOS `scripts/web-test.sh` runtime wrapper. Each worker boots one warm page
  with compiled `brulion_wasm_bg.wasm` and executes assigned flows sequentially via `resetForFlow`
  (with configurable `--workers N`). Because the flow spec is JSON, a compiled Rust CDP driver
  (e.g. if profiling later shows Node dispatch overhead across 1,000+ flows) can be swapped in
  without changing a single flow file.
* **Frame capture & visual diffing:**
  * On `--frames` (all steps or `captureFrame` checkpoints) or automatically for the last N steps
    of a failed flow, the worker captures PNG bytes via CDP `Page.captureScreenshot`.
  * Visual comparison reuses the exact PNG decoding and pixel-diff algorithm already battle-tested
    in `tests/desktop/lib/png.mjs` and `tests/desktop/lib/scenes.mjs` (`diffSets`, tolerance,
    `diff.png`, `diff.json`, `diff.md`).
  * Output includes a self-contained HTML filmstrip report (`Flow / Fixture / Step NNN Action:
    target`, timing, layoutHealth summary, and side-by-side before/after diff) for human and agent
    PR review.

### 4.5 Accelerating Real Desktop E2E & Scenes (`tests/desktop/`, `scripts/app-control-scenes.mjs`)

The fast WASM runner complements — never replaces — real Tauri testing. Two targeted improvements
apply the same warm-session principle directly to the real desktop app:

1. **Persistent `Control` socket in `scripts/app-control-scenes.mjs` (shipped in Phase F0):**
   `scripts/app-control-scenes.mjs` resolves the instance's control socket via
   `scripts/app-control.sh env --name <name>`, connects once per launched window size via
   `Control.connect(...)` (`tests/desktop/lib/control.mjs`, the exact pattern used by
   `scripts/desktop-qa-sweep.mjs`), translates `app …` steps via `translateAppStep`, and reuses
   that persistent connection across seeding, theme switches, popup dismissal, scene steps, idle
   waits, and screenshots while keeping the same CLI flags, scene schema, PNG labels, and diff
   reports.
2. **Opt-in shared-process vault reset for stateless `tests/desktop/` suites:** Today 113 desktop
   test files launch Tauri 129 times. Introducing a clean test-only/remote-control vault reset flow
   (switching to a fresh temporary vault directory and clearing transient UI state while reusing
   one warm Tauri process across a shard of stateless tests) can cut CI runtime substantially.
   Tests that verify cold start, app lock, PIN/restart persistence, profile migration, or exit
   flush stay strictly on isolated single-test processes (`useApp` / `App.start`).

### 4.6 Optional Synergy: Real `brulion-wasm` in Vitest

Alongside the planned `nativeBridge.ts` / `mock.ts` split in `TODO.md` and `docs/NATIVE-UI.md`
Phase N1, exposing a lightweight Node-compatible `brulion-wasm` helper (`wasm-pack --target nodejs`)
allows high-value React/store integration tests to execute against real `brulion-app-shell` over
`MemFs` rather than duplicating Rust vault/encryption/Bases logic inside the 11,857-line
`web/src/rpc/transports/mock.ts`.

### 4.7 Future Native UI Parity (`docs/NATIVE-UI.md`)

Because `flow-spec.v1` expresses actions in semantic terms (`navigate`, `objectName`, `type`,
`route`, `VaultSnapshot` fixture) rather than CSS selectors or Playwright-only APIs, and
`brulion-app-host::runtime::HostRuntime` already runs `AppShell` over `MemFs`, the same flow
catalog can serve as a cross-platform parity suite for future SwiftUI, Jetpack Compose, GTK4, and
WinUI 3 shells once Phase N3/N4 prototypes begin.

## 5. Honest Scope Boundary: What This Covers vs. What Stays Native

| Failure class | Fast WASM Flow Runner (Chromium) | Real Desktop E2E (`tests/desktop/`) | Real Android E2E (`tests/android/`) |
| --- | --- | --- | --- |
| React state races, stale tabs/drafts, broken buttons, i18n leaks (`en`/`pl`/`de`) | **Primary (fast, high coverage)** | Secondary | Secondary |
| `brulion-app-shell` RPC + UI integration (Bases, Canvas, Tasks, Habits, Encryption, Search, Plugins) | **Primary (real Rust over `MemFs`)** | Secondary | Secondary |
| `DESIGN.md` layout health, overflow, clipped popups, focus return, visual diffs (Desktop & Phone widths) | **Primary (deterministic)** | Real WebKitGTK/WKWebView/WebView2 confirmation | Real Android WebView confirmation |
| Streaming AI/ACP chat UI, tool diffs, permission & question cards | **Deterministic scripted harness** | Real child process (`fake-agent.mjs`) & Tailscale/ACP relay | Real Android remote thread UI |
| `StdFs` disk atomicity, file watcher, external edits, OS tray, keychain, native menus, Windows startup crashes | **Out of scope** | **Required (sole truth)** | N/A |
| WebKitGTK / WKWebView / WebView2 engine-specific rendering & IME quirks | **Out of scope** | **Required** | N/A |
| Android SAF, AlarmManager, ShareActivity, App Lock lifecycle, `am kill` restoration | **Out of scope** | N/A | **Required (sole truth)** |

## 6. Phased Delivery Plan & Gating

All implementation work waits behind **Post-UI Independent Live QA** P0/P1 convergence in `TODO.md`
(matching the active feature freeze for **Maintainer consolidation** and **Obsidian Help parity
checklist**). Each phase lands as its own small, independently verified PR:

* **Phase F0 — Zero-architecture quick wins (shipped):**
  1. Replaced per-step `spawnSync` CLI calls in `scripts/app-control-scenes.mjs` with a persistent
     `Control` socket session (`tests/desktop/lib/control.mjs`) per launched instance.
  2. Sharded `tests/web/wasm-app.e2e.mjs` into 9 independent `tests/web/wasm-app*.e2e.mjs` spec
     files with shared helpers in `tests/web/lib/wasm-app-{config,helpers}.mjs` and enabled
     parallel workers (`fullyParallel: true`, `BRULION_WEB_WORKERS` defaulting to `1` locally and
     `4` on CI in `tests/web/wasm-app.config.mjs` and `.github/workflows/web-e2e.yml`).
* **Phase F1 — Deterministic WASM reset, fixed clock & fixture library:**
  1. Add opt-in fixed-clock control to `WasmAppShell` (`src-wasm/src/{lib,bridge,clock}.rs`) and
     browser harness `Date` + motion-suppression hooks.
  2. Add opt-in harness `resetForFlow(snapshotJson)` clearing transient Zustand UI state and
     re-hydrating from `bridge.importSnapshot` in milliseconds without page reload.
  3. Build the canonical `VaultSnapshot` fixture library on top of `tests/android/lib/qa-vault.mjs`.
* **Phase F2 — Declarative `flow-spec.v1` runner & coverage gate:**
  1. Define the `flow-spec.v1` JSON schema, validator, and parallel warm-tab runner with automatic
     `jsErrorLog`, `layoutProbe`, backend `MemFs`, and step-latency invariants.
  2. Port core user flows and the 2-way pairwise option matrix into `flow-spec.v1` specs and wire
     coverage reporting against `tests/android/mobile-surface-manifest.json` into
     `.github/workflows/web-e2e.yml` (registered in `tests/scripts/tst_ci_coverage.py`).
* **Phase F3 — Scripted ACP browser harness & frame-by-frame visual diffing:**
  1. Add the opt-in test-harness scripted ACP adapter for browser WASM flows covering `AgentsView`
     streaming, diffs, permissions, and question cards.
  2. Add `--frames` / `--visual-diff` mode reusing `tests/desktop/lib/{png,scenes}.mjs` with HTML
     filmstrip output and on-failure ring-buffer capture.
* **Phase F4 — Real desktop E2E warm-process pooling:**
  1. Add an opt-in vault-switch/reset fixture for stateless `tests/desktop/` suites to reduce cold
     Tauri launches per CI run while keeping cold-start/lock/restart/crash tests isolated.
* **Phase F5 — Optional Node WASM harness for Vitest:**
  1. Provide a real `brulion-wasm` transport helper for Vitest integration tests alongside the
     `mock.ts` split in `TODO.md`.
