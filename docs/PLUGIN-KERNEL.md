# Plugin Kernel (ABI v2) — Specification & Luau Retirement

Status: **Stages 1–5 implemented** — owner decisions settled on **2026-12-31** (`docs/DECISIONS.md`).

This document specifies Brulion's unified, pure-WebAssembly **Plugin Kernel** inspired by the
strongest extensibility mechanisms of [Pi Roam](https://github.com/earendil-works/pi/tree/main/apps/roam)
(manifests, contract-level composability, `<BuiltIn />` decoration, `switchedTools`, atomic
hot-`apply` with rollback, and agent self-extension) and
[DeepSeek Harness (DSH)](https://github.com/deepseek-ai/deepseek-harness) (Cordis reversible
effects, capability seams, `waterfall` middleware, typed slot cardinalities, runtime
introspection, and layered declarative profiles), together with the **complete retirement of Luau
(`mlua` / `luau0-src`)**.

---

## 1. Goals, Non-Goals & Settled Decisions

### Settled Decisions (2026-12-31)

| Area | Decision | Summary |
| --- | --- | --- |
| **UI extensibility** | **1A** | Strictly declarative `ExtNodeDto` (`web/src/shell/ExtensionViewRenderer.tsx`) + 5 typed slot cardinalities (`single`, `list`, `keyed`, `chain`, `wrap` with `<BuiltIn />` decoration) under production CSP (`script-src 'self' 'wasm-unsafe-eval'`). Zero untrusted JS/HTML in WebView; identical behavior on Desktop, Android, and Browser WASM. |
| **Runtime & languages** | **2A (remove Luau)** | Retire Luau (`mlua` / `luau0-src`) completely after WASM ABI v2 achieves 100% parity (Stage 1 → Stage 2). Standardize on pure-Rust `wasmi` executing ABI v2 `.wasm` modules compiled from **Blood** (`v0.0.30`, following the Blood-first rule in `.claude/rules/blood.md` and `.agents/skills/blood-dev/SKILL.md`) or **Rust** (`plugins/brulion-plugin-sdk`). Add local hot-compile `plugin apply` and an optional desktop **Blood Scratch / REPL** backed by an external `blood` toolchain (never bundling a ~40 MB compiler binary). |
| **Trust & scope** | **3A** | Single-user offline-first + Tailscale/ACP (no multi-user RBAC spaces or server-hosted multi-tenant workspaces from Pi Roam). Preserve every invariant in `docs/THREAT_MODEL.md`: device-local SHA-256 approval for vault plugins, Restricted Mode, `is_restricted_app_setting`, App Lock, `.mdenc` isolation, and `#![forbid(unsafe_code)]`. |
| **Active shell** | Unchanged | Tauri v2 + pure-Rust backend (`brulion-app-shell`) + React 19 (`web/`) remains the active shipped shell (`docs/DECISIONS.md`, 2026-12-31). |

### Goals

1. **One plugin runtime everywhere.** Every built-in (`nawyki`, `silownia`, `fiszki`, `asystent`) and user plugin executes inside pure-Rust `wasmi` over one contract (ABI v2) on Desktop, Android, `brulion-cli`, and Browser WASM.
2. **Reversible, crash-safe hot-reload.** Every registration (command, view, slot item, decorator, input rule, tag style, theme layer, hook, middleware, timer, macro, template variable, toolset, seam provider) belongs to a `(plugin_id, gen_id)` lease and unwinds cleanly on disable, unload, or rollback.
3. **Composable AI agent harness.** Plugins can contribute scoped agent tools (`switchedTools`), prompt sections, and bounded `waterfall` middleware around agent turns and tool execution without weakening `notesAccess`, secret redaction, or approval gates.
4. **Live introspection & agent self-extension.** AI agents can inspect the running Plugin Kernel, read plugin docs by section, scaffold new Blood/Rust plugins, prototype ephemeral session plugins, and hot-apply durable plugins cleanly.
5. **Zero C++ scripting engine in `rust/`.** Removing `mlua` / `luau0-src` eliminates the last C++ dependency in the core Rust workspace and removes the `unsafe` `LC_NUMERIC=C` startup workaround in `src-tauri/src/main.rs`.

### Non-Goals

* No arbitrary JavaScript/TypeScript plugin execution or custom React component loading inside the Tauri WebView or browser bundle (decision `1A`).
* No multi-user collaborative spaces, server-side invites, or `Viewer`/`Participant`/`Editor`/`Admin` RBAC hierarchies (decision `3A`).
* No embedded Blood compiler (~40 MB) or unverified experimental Blood interpreter inside Brulion's TCB (decision `2A`).
* No "everything in the core editor/journal is a plugin" rewrite of core `PageView` / `BlockOutliner` internals (`TODO.md` Stage 3 remains out of scope unless explicitly reopened).
* No weakening of `docs/THREAT_MODEL.md`, `rust/deny.toml`, `#![forbid(unsafe_code)]`, or `DESIGN.md` token hygiene.

---

## 2. Pure-WASM Runtime & Retirement of Luau

### Why Retire Luau

Previously, Brulion carried two overlapping plugin runtimes:

* **Luau** (`mlua` + `luau0-src` C++ amalgamation), used for `#extension` pages, the Luau console, and legacy `app load`.
* **WebAssembly** (`rust/crates/brulion-wasm-plugins`, pure-Rust `wasmi`), powering all 4 built-in plugins (`nawyki`, `silownia`, `fiszki`, `asystent`), special-folder plugin notes (`Plugins/`, `Wtyczki/`, `Erweiterungen/`), and Browser WASM / CLI execution identically.

Maintaining both runtimes split documentation, manifests, `app load`, UI views, E2E suites, and host glue in two. Stage 2 (#1357) completed the removal of Luau after all 4 built-in plugins migrated to `wasmi` (#1332, #1344).

### What Stays vs What Is Removed (Stage 2)

| Component | Disposition |
| --- | --- |
| `mlua` / `luau0-src` dependencies (`rust/Cargo.toml`, `rust/Cargo.lock`, `rust/crates/brulion-extensions/Cargo.toml`, `src-tauri/Cargo.lock`, `src-wasm/Cargo.lock`) | **Removed** |
| Luau VM engine (`rust/crates/brulion-extensions/src/engine/*`, `convert.rs`, `sandbox.rs`, `selftest.rs`, `typecheck.rs`, `builtin/brulion.d.luau`) | **Removed** |
| Luau syntax lexer (`rust/crates/brulion-syntax/src/luau.rs`) | **Removed** (keep Blood / Rust / Markdown highlighting) |
| `LC_NUMERIC=C` `unsafe` startup pin (`src-tauri/src/main.rs`) | **Removed** (auditing `src-tauri/` down from 7 to 6 `unsafe` files in `docs/THREAT_MODEL.md`) |
| Language-neutral core types (`Host`, `NotebookHost`, `Variant`, `viewtree`, `appapi`, `themepage`, `events`, `reactions`, `macros`, `text`, `blockedit`) | **Retained** in pure-Rust `rust/crates/brulion-extensions/` with zero `mlua` dependency |
| `#extension` Luau pages, `brulion-cli extension eval`, Luau console, Luau `app load` | **Replaced** by WASM ABI v2 plugins (`Plugins/` / `Wtyczki/` / `Erweiterungen/`), `app load --wasm`, and optional desktop **Blood Scratch / REPL** |
| Legacy `docs/EXTENSIONS.md` and `docs/guide/{en,pl,de}/` Luau references | **Updated / archived** to document the pure-WASM Plugin Kernel, Blood SDK, and Rust SDK |

### First-Class Source Languages: Blood & Rust

Both guest SDKs compile to standalone `wasm32-unknown` modules with **zero WASI imports** and **zero SIMD128 requirement**, executed inside unmodified pure-Rust `wasmi`:

1. **Blood (`v0.0.30`, default per `.claude/rules/blood.md` & `.agents/skills/blood-dev/SKILL.md`)** — `blood/packages/brulion_plugin_sdk/` now implements full ABI v2 (`PluginManifestV2`, `builtin_slot`, 5-cardinality `slot_resolver.blood`, `host.blood`, `types.blood`, `ui.blood`, `wasm_relink.blood`) alongside `blood/wasm-plugins/`. In `blood/packages/brulion_shell/`, all 9 Plugin Kernel RPCs are implemented natively (`231 NativeBlood + 12 RustCryptoFfi + 0 deferred` = `243` total RPCs):
   * Compiles via `blood build --target wasm32-unknown --emit cdylib --opt=z --lto=full` with `BLOOD_CPU=-mno-simd128` and Section-2 import relinking (`env.{host_call,host_read_result}` → `brulion.*`).
   * Blood's static effect declarations (`caps: [...]`) provide an extra compile-time check aligned with Brulion's runtime `permissions` (`write`, `ai`, `app`): a pure read-only/UI plugin declares `caps: []`, and `plugin check` warns or fails if declared host capabilities exceed the plugin's approved permissions.
2. **Rust (`edition 2024`)** — `plugins/brulion-plugin-sdk/` (`src/{lib,ffi,brulion,ui}.rs`):
   * Compiles via `cargo build --target wasm32-unknown-unknown --release`.
   * Guest `unsafe` stays strictly isolated inside guest linear memory (`docs/THREAT_MODEL.md`, Boundary 6); the host `wasmi` runtime enforces `#![forbid(unsafe_code)]`.

### Optional Desktop Blood Scratch / REPL

Blood is a compiled language without an official embedded interpreter. Experimental community interpreters and the ~40 MB browser-compiled `blood-repl` are unsuitable for Brulion's binary budget and TCB.

Instead, on desktop when an external `blood` toolchain is installed on `PATH` (or configured per device):

* **Blood Scratch / REPL** compiles a snippet (plus accumulated session definitions) into a temporary `wasm32-unknown` module in a private owner-only cache directory, relinks `env` → `brulion`, validates imports (only `brulion.{host_call,host_read_result}` allowed — zero WASI), and executes it inside `wasmi` against the active notebook with tight console limits (`timeout_ms = 2000`, `memory_bytes = 64 MiB`, read-only by default unless `write` is explicitly toggled).
* When `blood` is not installed (or on Android / Browser WASM), the UI and CLI honestly report `blood_toolchain_unavailable` rather than pretending a REPL works or shipping a stub.

---

## 3. Plugin Kernel Core & WASM ABI v2

### ABI Versioning & Exports

`brulion_wasm_plugins` negotiates ABI version at load time:

* **ABI v1 (`brulion_abi_version() -> 1`)**: remains supported throughout Stage 1 for seamless migration of all 4 built-in plugins and existing user plugin notes.
* **ABI v2 (`brulion_abi_version() -> 2`)**: required for typed slot trees, `<BuiltIn />` decorators, `requires`, embedded docs, `toolsets`, `seams`, and `waterfall` middleware.

Required guest exports (all memory transfers bounded by `MAX_IPC_BYTES = 16 MiB`, nesting by `MAX_JSON_DEPTH = 64`):

| Export | Signature | Purpose |
| --- | --- | --- |
| `memory` | WASM linear memory | Guest heap/data buffer |
| `brulion_alloc` | `(len: i32) -> i32` | Allocate guest buffer for host writes |
| `brulion_dealloc` | `(ptr: i32, len: i32)` | Free guest buffer |
| `brulion_abi_version` | `() -> i32` | Returns `1` or `2` |
| `brulion_manifest` | `() -> i64` | Returns packed `(ptr, len)` to UTF-8 `PluginManifestV2` JSON |
| `brulion_call` | `(req_ptr: i32, req_len: i32) -> i64` | Executes command/view/action/hook/macro/variable/middleware/tool/seam/doc call |
| `brulion_dispose` *(optional, v2)* | `() -> i32` | Cooperative cleanup hook invoked when a generation unwinds before instance drop |

Host imports (module `"brulion"`, strict allowlist — any other import fails instantiation closed):

* `host_call(op_ptr, op_len, args_ptr, args_len) -> i64`
* `host_read_result(dst_ptr, dst_len) -> i32`

### `PluginManifestV2`

`PluginManifest` (`rust/crates/brulion-wasm-plugins/src/abi.rs`) supports both ABI v1 (`id`, `name`, `description`, `permissions`, `commands`, `views`, `hooks`, `macros`, `variables`, `settings`) and ABI v2 (all new fields `#[serde(default)]` for clean v1 upgrade):

```json
{
  "abiVersion": 2,
  "id": "acme.reading-list",
  "name": "Reading list",
  "version": "1.2.0",
  "description": "Tracks saved articles and adds an agent summarization tool.",
  "icon": "book-open",
  "requires": ["nawyki"],
  "defaultEnabled": true,
  "sourceLang": "blood",
  "declaredCaps": [],
  "permissions": ["write", "app"],
  "commands": [],
  "views": [],
  "contributions": [
    {
      "id": "status-badge",
      "slot": "statusbar",
      "cardinality": "list",
      "order": 100,
      "label": "Reading queue"
    }
  ],
  "decorators": [
    {
      "id": "page-footer-summary",
      "slot": "page.footer",
      "cardinality": "wrap",
      "priority": 10,
      "view": "footer_wrap"
    }
  ],
  "replaceViews": [],
  "inputRules": [],
  "tagStyles": [],
  "theme": null,
  "hooks": ["save"],
  "middleware": ["tools/pre-execute"],
  "macros": [],
  "variables": [],
  "settings": [],
  "toolsets": [
    {
      "id": "reading",
      "label": "Reading list tools",
      "defaultEnabled": false,
      "tools": [
        {
          "name": "list_unread",
          "description": "Lists unread reading-list items.",
          "inputSchema": { "type": "object", "properties": {} },
          "mutates": false
        }
      ]
    }
  ],
  "seams": [
    { "seam": "importer", "key": "pocket-json", "label": "Pocket JSON" }
  ],
  "docs": {
    "readme": "README.md",
    "topics": ["configuration", "tools"]
  }
}
```

Manifest validation rules (performed **before** instantiating guest code or granting effects):

* Maximum manifest size: `64 KiB` UTF-8 JSON; unknown fields emit warnings (never silently crash or grant permissions).
* `id`: kebab-case / dot-separated (`[a-z0-9][a-z0-9._-]{0,63}`); built-in IDs (`nawyki`, `silownia`, `fiszki`, `asystent`) are reserved unless explicitly overridden via `overrides:` on an approved plugin note.
* `requires`: topological dependency check with cycle detection; missing dependencies report an explicit degraded state (`missing_dependency`) without crashing the host.
* `docs`: readable by agents via `plugin.docs.list` / `plugin.docs.read` (including heading outlines and single-section reads) directly from the plugin manifest/bundle **without** executing guest code.

### Host Dispatch Parity (`brulion.app.*`)

Stage 1 completed full host dispatch parity in `rust/crates/brulion-wasm-plugins/src/host_dispatch.rs` (`themes`, `contributions`, `input_rules`, `tag_styles`, `view_replacements`, and all operations previously exclusive to Luau):

* `app.state`, `app.commands`, `app.settings`, `app.get`, `app.set` (enforcing `is_restricted_app_setting` from `rust/crates/brulion-app-shell/src/ext_overlay.rs`).
* `app.navigate`, `app.open`, `app.back`, `app.run`, `app.toast`.
* `notify` (routed through `brulion://extension-notify` with per-plugin rate limits).
* `timer.set`, `timer.clear`, `timer.list` (backed by persistent device-local extension timers and unwound when a plugin is unloaded).
* `app.contribute`, `app.remove`, `app.inputRule`, `app.tagStyle`, `app.replaceView`, `app.decorate`, `app.theme`.

### Reversible Effect Graph & Generations (`gen_id`)

Borrowing Cordis's reversible `effect()` model and Pi Roam's generational `apply`:

1. **Ownership lease.** Every active plugin instance carries a strictly increasing `gen_id: u64`. Every registration added to the kernel (`PluginEffect`) records `(plugin_id, gen_id, kind, key, rollback_data)`.
2. **Unified `PluginKernelState`.** Lives in `brulion-app-shell` (remaining `Send + 'static` via pre-compiled `wasmi::Module` + immutable snapshot DTOs) so Desktop, Android, CLI, and Browser WASM share the exact same kernel semantics.
3. **Atomic stage-and-swap on `apply`.**
   * Compile/validate the candidate `.wasm` bytes and `PluginManifestV2` in a **staging** context with zero live side effects.
   * Run `brulion_manifest` + permission/caps check + optional `plugin check` dry-run against a disposable snapshot.
   * On success: swap `(plugin_id, old_gen)` → `(plugin_id, new_gen)` in one lock acquisition; unwind all effects owned by `old_gen` in reverse order (cancelling timers, removing slots, unregistering tools/seams/middleware, calling optional `brulion_dispose`).
   * On any failure (compile error, invalid import, manifest error, trap during init, missing permission, hash mismatch): drop the staged instance and keep `old_gen` running untouched, returning structured diagnostics.
4. **No leaked state across reloads.** Persistent plugin data always lives in the notebook (notes/frontmatter) or scoped device storage (`extensions/settings/<id>`), never in dangling registrations.

---

## 4. Typed UI Slot Tree & `<BuiltIn />` Decoration

Decision **1A** combines DSH's typed slot tree (`ctx.slots`) with Pi Roam's `<BuiltIn />` decoration pattern, rendered **exclusively** through Brulion's declarative `ExtNodeDto` tree (`web/src/shell/ExtensionViewRenderer.tsx`) and Nocny 2 / Papier 2 design tokens (`DESIGN.md`).

### 5 Slot Cardinalities

| Cardinality | Resolution Rule | Typical Brulion Use Cases |
| --- | --- | --- |
| `single` | Highest `priority` (then deterministic `plugin_id`) wins. | Active theme override, primary replacement view (`replaceView`). |
| `list` | Ordered by `order` ascending (then `plugin_id`), bounded per-plugin and total limits. | `sidebar`, `toolbar`, `statusbar`, `pageMenu`, `blockMenu`, `slash`, `tabMenu`, `folderMenu`, `bottomNav`, `keyboardToolbar`, `share`, `page.header`, `page.footer`, `agents.composer.controls`, `agents.composer.below`, `inspector.panels`. |
| `keyed` | Dispatched by `entryKey` (e.g., tool name, embed type, mention trigger, view ID). | `agents.toolCard`, `note.blockRenderer`, `agents.mentionProvider`, `file.viewer`, `app.view`. |
| `chain` | First matching provider returning non-null wins (ordered by `priority`). | `editor.inputRule`, `editor.pasteTransform`, `search.quickAction`. |
| `wrap` | Nested outer-to-inner composition; each decorator receives a declarative `builtinSlot` child node representing the wrapped `<BuiltIn />` output. | Adding a summary header/banner around `page.footer`, wrapping a built-in view (`journals`, `tasks`, `calendar`, `habits`, `gym`, `flashcards`), decorating `agents.toolCard` without reimplementing it. |

### The `builtinSlot` Node (Declarative `<BuiltIn />`)

To support Pi Roam-style decoration safely without exposing React component trees to plugins:

* `ExtNodeDto` includes the declarative node `{ "type": "builtinSlot", "slot": "<slot-id>", "fallback": "<optional-label>" }` (constructed via `brulion_plugin_sdk::ui::builtin_slot`).
* When `ExtensionViewRenderer` encounters `builtinSlot` inside a `wrap` decorator (`web/src/shell/ExtensionSlotHost.tsx`), it renders the host's real wrapped React subtree (with `(extension, view)` cycle protection and a hard maximum wrap depth of `MAX_WRAP_DEPTH = 4` enforced in both `rust/crates/brulion-app-shell/src/slot_resolver.rs` and `web/src/shell/slotResolver.ts`).
* If a decorator traps, times out (`DECORATOR_RENDER_TIMEOUT_MS = 5000`), returns an error, or throws during React rendering, the host logs the error via `diagLogEvent` and falls back cleanly to rendering the unwrapped `<BuiltIn />` subtree so a faulty plugin can never blank out the user's editor or notes.
* Protected views (`settings`, `extensions`) can never be wrapped or replaced by plugins, and Restricted Mode suppresses all non-built-in slot entries and decorators across all 5 cardinalities.

### CSS & Visual Isolation

* Every rendered slot wrapper emits `data-slot="<slot-id>"` and every plugin subtree emits `data-plugin="<plugin-id>"` with `data-plugin-gen="<gen_id>"` (and `data-wrap-depth` on nested `wrap` decorators), scoped with `[data-plugin] { contain: layout style; isolation: isolate; }`.
* Plugins cannot inject raw `<style>`, `<script>`, or arbitrary CSS `url(...)` values under CSP (`script-src 'self' 'wasm-unsafe-eval'`); visual customization goes strictly through allowlisted `--brulion-*` theme tokens (`rust/crates/brulion-extensions/src/appapi.rs`) and `DESIGN.md` component primitives (`Button`, `Badge`, `Menu`, `EmptyState`, etc.).
* Per-plugin and total slot caps (`SLOT_LIMITS` in `web/src/shell/slotResolver.ts` and `contribution_limits()` in `rust/crates/brulion-extensions/src/appapi.rs`) and Restricted Mode filtering are enforced across all 5 cardinalities and all 7 Stage 3 slots (`page.header`, `page.footer` mounted unconditionally including at phone width `412×915`, `agents.composer.controls`, `agents.composer.below`, `agents.toolCard`, `note.blockRenderer`, `agents.mentionProvider`).

---

## 5. Capability Seams, Waterfall Middleware & Scoped Agent Tools

### Three-Role Capability Seams

Every extensible capability follows DSH's three-role seam contract so providers can be swapped or composed without patching callers:

1. **Definition** — typed request/response JSON schema owned by `brulion-app-shell` (e.g., `tools`, `prompt-sections`, `importer`, `exporter`, `webhook-trigger`, `macro`, `view`).
2. **Provider** — a built-in Rust implementation or an approved WASM plugin declaring the seam in `PluginManifestV2.seams` / `toolsets`.
3. **Consumer** — UI surface, CLI command, MCP server, or agent turn runner invoking the seam through the kernel registry.

Initial seams standardized in Stage 4:

| Seam | Purpose | Security Guard |
| --- | --- | --- |
| `tools` (`switchedTools`) | Model-facing tools exposed to AI agents in Notes or Code mode | Disabled unless enabled for the active scope; honors `notesAccess` and `--read-only` / `--allow-destructive`. |
| `prompt-sections` | Optional structured context sections injected into agent prompts | Size-capped per plugin (`<= 8 KiB`); wrapped as untrusted plugin data; logged in session transcript. |
| `importer` / `exporter` | Custom note/archive import & export formats | Runs over in-memory bytes via host API; never gains raw host filesystem access. |
| `webhook-trigger` | Transforms verified webhook payloads into structured actions/notes | Still gated behind `brulion-webhook` auth, cooldown, and untrusted-data framing. |

### Bounded Waterfall Middleware

In addition to post-hoc reactive hooks (`save`, `change`, `task`, `journal`, `open`, `day`, `timer`, `route` — `HOOK_EVENTS` in `rust/crates/brulion-extensions/src/types.rs`), Stage 4 adds ordered `waterfall` hooks around agent execution:

* `agent/pre-step` — inspect, enrich, or annotate incoming step context (cannot silently drop user messages or bypass `notesAccess`).
* `tools/pre-execute` — inspect tool call arguments; may **deny** or annotate a call (can **never** auto-approve a prompt that requires user confirmation or bypass `GrantScope` / App Lock).
* `tools/post-execute` — inspect, truncate, summarize, or redact tool output (e.g., spill-policy for large outputs).
* `agent/turn-stopping` — serial observer/continuation check (bounded retry/continuation budget so a plugin cannot create an infinite LLM billing loop).

Execution bounds:

* Each middleware step runs inside `wasmi` with a strict fuel/time budget (`<= 250 ms` per step, max `8` middleware plugins chained per event).
* Timeouts or traps fail **closed** for security-relevant hooks (`tools/pre-execute` returns explicit denial if the policy plugin errors) and fail **open with warning** for advisory observers.
* Every model-visible mutation produced by a plugin hook is logged in the session transcript (*"Model-visible means logged"*).

### `switchedTools`, Agent Presets & Live Introspection

* **Scoped toolsets (`switchedTools`).** Plugins never inject tools globally into every session. Each `toolset` declared in `PluginManifestV2` can be switched on/off per scope: global default → notebook profile → Code Mode project → individual agent thread (most specific wins; an explicit disable always beats an inherited enable).
* **Agent Presets.** Named, declarative bundles combining a model/mode preference, active `toolsets`, `prompt-sections`, and `middleware` list (e.g., `notes-writer`, `researcher`, `gym-coach`).
* **Runtime Introspection (`runtime.inspect`) & Code Mode.**
  * Exposes active plugins, `gen_id`, `abiVersion`, `sourceLang`, `declaredCaps`, approved `permissions`, load errors, registered slot entries (grouped by slot & cardinality), active seams, `toolsets`, and `middleware` chains.
  * Exposed across JSON-RPC (`runtime.inspect`), desktop remote-control IPC (`runtimeInspect`), CLI (`brulion-cli wasm inspect [--app]` / `brulion-cli plugin inspect [--app]`), and MCP (`brulion_wasm_inspect`). (`brulion-cli app inspect` inspects the desktop window's UI tree, not the Plugin Kernel.)
  * `plugin.docs.list` and `plugin.docs.read { id, topic?, outline?, section? }` (CLI `brulion-cli wasm docs` / `plugin docs`, MCP `brulion_wasm_docs`) let agents discover plugin APIs on demand instead of bloating system prompts. AI agents creating or debugging plugins can also load the shipped `packaging/agent/brulion-extensions/SKILL.md` skill.

---

## 6. Dual-Track Agent Self-Extension & Declarative Profiles

### Track 1: Ephemeral Session Track (`app load --wasm`)

For quick one-off views, dashboards, analyses, or prototyping inside a chat session (analogous to DSH's `dynamicCordisRunner`, but strictly inside `wasmi` rather than `node:vm`):

* Agent compiles or submits a `.wasm` binary (or Blood/Rust source on desktop with local toolchain) via `app load --wasm` (JSON-RPC / `brulion-cli`).
* Runs as an **ephemeral** generation (`ephemeral: true`, never written into the synced notebook or `ext-approvals.json`, automatically dropped on app restart or `app unload`).
* Any permission beyond read-only (`write`, `ai`, `app`) requires **explicit user approval in the UI** (showing plugin ID, permissions, `declaredCaps`, and tool/slot summary) before activation.
* Every ephemeral plugin supports one-click **Revert / Unload** and can be promoted to a durable plugin note via `plugin export`.

### Track 2: Durable Track (`plugin new` → `check`/`test` → `apply`)

For permanent extensions developed by the user or an AI agent (analogous to Pi Roam's `plugins__new` + `plugins__apply`):

1. **`brulion-cli plugin new <name> --lang blood|rust [--dir <path>]`**: scaffolds a complete plugin package with manifest, starter command/view/toolset, unit tests, and `README.md`.
2. **`brulion-cli plugin check <path>` / `plugin test <path>`**: validates `PluginManifestV2`, checks `declaredCaps` vs `permissions`, verifies zero WASI imports, runs guest tests, and dry-runs `brulion_manifest` inside `wasmi`.
3. **`brulion-cli plugin apply <path>`** (and desktop remote-control IPC `pluginApply` via `--app`):
   * If given a Blood or Rust source project on desktop with the required toolchain installed, compiles to `wasm32-unknown` (relinking `env` → `brulion` for Blood), verifies the SHA-256 and import table, and stages the binary.
   * For synced vault plugin notes (`Plugins/`, `Wtyczki/`, `Erweiterungen/`), packs the compressed ```` ```wasm+gzip ```` note (preserving surrounding prose and links) and **still requires device-local SHA-256 approval** before running any new hash or widened permissions.
   * Performs atomic generation swap (`old_gen` → `new_gen`) with automatic rollback on failure.

### Layered Declarative Profiles

Extending Brulion's text-first configuration design (`docs/NOTEBOOK-SETTINGS.md`), plugin activation, bundle composition, and agent presets resolve through four deterministic layers (later layer overrides per plugin/preset `id`, explicit disable always wins):

1. **Built-in defaults** (`nawyki`, `silownia`, `fiszki`, `asystent`, default presets).
2. **Notebook profile** (optional ` ```brulion-plugins ` block in `Notebook settings.md` / `Ustawienia notatnika.md` or `.brulion/profile.toml`, synced as *data only* — never auto-approving executable hashes!).
3. **Device overrides** (device-local settings, never synced: approvals, disabled plugins, external `blood` toolchain path, local dev plugin folders).
4. **Session / CLI overrides** (ephemeral `app load --wasm`, `--preset`, thread-level `switchedTools`).

---

## 7. Security & Verification Invariants (`docs/THREAT_MODEL.md`)

1. **No bypass of device-local approval.** A synced notebook profile or `plugin apply` against a vault note can **never** auto-approve a new `.wasm` SHA-256 hash or escalated permission set (`write`, `ai`, `app`).
2. **Strict WASM import sandbox.** Only `brulion.{host_call,host_read_result}` are linked; any WASI, filesystem, network, clock, or arbitrary host import fails instantiation closed.
3. **Fuel, memory, and IPC caps.** Default `timeout_ms = 5000` (`2000` console / `250` middleware), `memory_bytes = 64 MiB`, `MAX_IPC_BYTES = 16 MiB`, `MAX_JSON_DEPTH = 64`, `MAX_WRAP_DEPTH = 4`, and existing reaction write/AI rate limits (`MAX_REACTION_WRITES`, `MAX_REACTION_ASKS`).
4. **Unchanged privacy & lock boundaries.** `is_restricted_app_setting`, App Lock refusal, `.mdenc` plaintext isolation, `notesAccess` isolation for Code mode agents, secret redaction in `extensions_ai.rs` and `brulion-log`, and CSP (`script-src 'self' 'wasm-unsafe-eval'`) remain strictly enforced.
5. **Reproducible built-in blobs & fail-first tests.** Built-in plugins continue to be guarded by `SOURCE_SHA256` freshness tests in `.github/workflows/plugins.yml` and pure-Blood plugin checks in `.github/workflows/blood.yml`. Every new kernel invariant ships with a regression test verified to fail when the invariant is broken.
6. **Complete Rust/CLI/MCP/RPC parity.** Every new kernel RPC method is defined in `brulion-app-shell`, regenerated into `web/src/rpc/protocol.generated.ts`, and exposed in `brulion-cli` and MCP (respecting `--read-only`, `--allow-destructive`, and `mcp: false` policy gates).

---

## 8. Phased Implementation Plan

All six stages (Stages 0–5) have landed as independently verified PRs (with `TODO.md` tracking any future follow-ups):

| Stage | Priority | Summary | Key Crates / Files |
| --- | :---: | --- | --- |
| **Stage 0** *(done)* | — | Specification RFC, settled decisions, and phased backlog. | `docs/PLUGIN-KERNEL.md`, `docs/DECISIONS.md`, `TODO.md`, `CLAUDE.md` |
| **Stage 1** *(done)* | **P2** | Unified Plugin Kernel & WASM ABI v2 parity (`PluginManifestV2`, full `brulion.app.*`, timers, `notify`, `requires`, `docs`), reversible `(plugin_id, gen_id)` effect graph with atomic rollback, `app load --wasm`, and `runtime.inspect` / `plugin.docs.*` (RPC/CLI/MCP). | `rust/crates/brulion-wasm-plugins/`, `rust/crates/brulion-app-shell/src/ext_overlay.rs`, `src-tauri/src/extensions_vm/`, `rust/crates/brulion-cli/src/commands/wasm.rs`, `plugins/brulion-plugin-sdk/`, `blood/packages/brulion_plugin_sdk/` |
| **Stage 2** *(done)* | **P2** | Complete Luau removal (`mlua` / `luau0-src`) after Stage 1 reaches 100% parity & desktop E2E tests migrate to WASM. Refactor language-neutral core out of `brulion-extensions`, delete `brulion-syntax/src/luau.rs`, remove `unsafe` `LC_NUMERIC=C` in `src-tauri/src/main.rs`, update docs/guides (`en`/`pl`/`de`) and `tst_extensions_manifest.py`. | `rust/Cargo.toml`, `rust/crates/brulion-extensions/`, `src-tauri/`, `src-wasm/`, `web/src/`, `tests/`, `docs/` |
| **Stage 3** *(done)* | **P2** | Typed UI slot tree (5 cardinalities: `single`, `list`, `keyed`, `chain`, `wrap` with `builtinSlot` `<BuiltIn />` decorator), `data-slot`/`data-plugin`/`data-plugin-gen` boundaries, and new Page/Agents/Composer extension points inside CSP-safe `ExtNodeDto`. | `rust/crates/brulion-app-shell/src/slot_resolver.rs`, `web/src/shell/{slotResolver.ts,ExtensionSlotHost.tsx,ShellContributionItems.tsx,ExtensionViewRenderer.tsx}`, `web/src/views/{PageView,AgentsView,ChatRichCards}.tsx`, `tests/desktop/extension-slot-tree.test.mjs` |
| **Stage 4** *(done)* | **P2** | Capability Seams (`tools`, `prompt-sections`, `importer`/`exporter`, `webhook-trigger`), bounded `waterfall` middleware (`agent/pre-step`, `tools/pre-execute`, `tools/post-execute`, `agent/turn-stopping`), `switchedTools`, `Agent Presets`, and layered declarative plugin profiles. | `rust/crates/brulion-wasm-plugins/src/{seams,middleware}.rs`, `rust/crates/brulion-app-shell/src/{plugin_profiles,plugin_seams}.rs`, `src-tauri/src/acp_agents/`, `rust/crates/brulion-cli/`, `web/src/views/ExtensionsView.tsx`, `docs/NOTEBOOK-SETTINGS.md` |
| **Stage 5** *(done)* | **P3** | Dual-track agent self-extension: `plugin new` (Blood/Rust scaffolds), `plugin check`/`test`/`apply`/`export`, pure-Rust Section-2 relinker & zero-WASI gate, ephemeral session WASM with WebView-only UI approval & one-click revert/export, durable `plugin apply` hot-compile (`blood build --target wasm32-unknown` + relink into `wasmi`), and optional desktop Blood Scratch / REPL via external `blood` toolchain. | `rust/crates/brulion-wasm-plugins/src/{relink,toolchain,page}.rs`, `rust/crates/brulion-cli/src/commands/{plugin,plugin_scaffolds}.rs`, `src-tauri/src/extensions_vm/{blood_scratch,ephemeral_approval,plugin_apply}.rs`, `src-tauri/src/ipc_server/dispatch_extensions.rs`, `web/src/shell/ShellExtensionApproval.tsx`, `web/src/views/{ExtensionsView,SettingsView}.tsx` |

### Verification Baseline per Stage

* Rust / Tauri / WASM / Plugins: `cargo fmt`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, `cargo deny`, `python3 scripts/rust-bridge-check.py .`.
* RPC & docs sync: `brulion-rpc-tsgen` (`web/src/rpc/protocol.generated.ts`), `tst_docs_integrity.py`, `tst_extensions_manifest.py` (tracks the live WASM Plugin Kernel), `tst_agent_skills.py`.
* Frontend & real app: `npm --prefix web run check && npm --prefix web run build`, `scripts/desktop-test.sh`, `scripts/web-test.sh`, and desktop + phone-width screenshots via `app-control` for UI stages (Stage 3, Stage 5).
