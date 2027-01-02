---
tags: [documentation]
aliases: [Extension, Plugin, Plugins, WASM, WebAssembly, Blood Scratch, Plugin console]
brulion: document
---
# Extensions

Brulion runs **WebAssembly (WASM) plugins** inside a sandboxed pure-Rust `wasmi` runtime across desktop, Android, `brulion-cli`, and the browser edition (Plugin Kernel ABI v2). A plugin adds commands to the palette, interactive views — on their own, embedded in a page, or in the side panel —, typed UI slot contributions and decorators, macros that compute live values inside notes, template variables, reactions to notebook events, and AI agent capability seams (toolsets, prompt sections, importers, exporters, webhook triggers, and bounded middleware).

Plugins are written in **Blood (`v0.0.30`)** (recommended) or **Rust** (`brulion-plugin-sdk`) and compiled to zero-WASI WebAssembly modules that can only reach the open notebook through the `brulion` host API — with strict fuel, memory, and IPC limits and zero access to the filesystem, network, or other programs. *(Legacy Luau scripting was retired in Plugin Kernel Stage 2.)*

Brulion's own [[Habits]], [[Gym]], [[Flashcards]], and [[AI|AI assistant]] ship as compiled built-in WebAssembly plugins over the same `brulion` API: **Settings → Extensions** switches each on or off (the assistant: **Settings → AI**), and you can override any built-in with a custom plugin note in `Plugins/` (below).

This page shows the way in. [[Extension API]] lists every host operation, UI piece, slot, seam, limit, and error message, and [[Extension recipes]] has ready-to-build Blood and Rust examples.

## Your first plugin
Use `brulion-cli` (or ask an AI coding agent with Brulion's `brulion-extensions` skill) to scaffold, test, audit, and package a standalone ABI v2 plugin:

```sh
# 1. Scaffold a Blood (or --lang rust) ABI v2 plugin
brulion-cli plugin new hello-plugin --lang blood

# 2. Run unit tests, zero-WASI audit, and dry-run wasmi smoke checks
brulion-cli plugin test ./hello-plugin
brulion-cli plugin check ./hello-plugin

# 3. Pack into your notebook's Plugins/ folder (never auto-approves)
brulion-cli --vault ~/Notes plugin apply ./hello-plugin --vault-note
```

This creates a Markdown plugin note in your notebook's special folder (`Plugins/`, `Wtyczki/`, or `Erweiterungen/`) containing YAML frontmatter (`tags: [plugin, wasm]`, `permissions`, `sha256`), your documentation prose, and an embedded base64 ```` ```wasm+gzip ```` block (or `--raw` for uncompressed ```` ```wasm ````, or `--link` for a sibling `wasm: file.wasm`):

````markdown
---
tags: [plugin, wasm]
description: Minimal hello plugin.
permissions: []
sha256: <hex-digest>
---
# Hello Plugin

```wasm+gzip
<base64-encoded gzipped .wasm binary>
```
````

Open the note in Brulion (or open **Settings → Extensions**), review its declared permissions and SHA-256 digest, and click **Read and run** to approve it on this device. Then open the command palette (`Ctrl+K`) and run **Hello (hello-plugin)**. Everything around the ```` ```wasm+gzip ```` block is ordinary Markdown documentation preserved across `plugin apply --vault-note` updates.

## How it works
Every plugin exports a tiny ABI v2 contract (`brulion_abi_version() -> 2`, `brulion_alloc`, `brulion_dealloc`, `brulion_manifest`, `brulion_call`, and optional `brulion_dispose`) and imports only two host functions (`brulion.host_call` and `brulion.host_read_result` — zero WASI imports).

1. When Brulion loads the plugin, it calls `brulion_manifest()` once to discover its declared `commands`, `views`, `contributions`, `decorators`, `replaceViews`, `inputRules`, `tagStyles`, `theme`, `hooks`, `middleware`, `macros`, `variables`, `settings`, `toolsets`, `seams`, and embedded `docs`.
2. When you run a command, open a view, click a view control, or trigger a hook or seam, Brulion calls `brulion_call(req)` with `{ kind, name, action, params }`.
3. Inside `brulion_call`, the plugin talks to the notebook through the `brulion.*` host API (`today`, `pages`, `read`, `query`, `appendToJournal`, `replaceBlock`, `ui.*`, `app.*`, and more in [[Extension API]]).

In-memory plugin state lives only until the plugin reloads or Brulion closes. Anything durable belongs in your notes.

## Permissions and device-local approval
Notes arrive from everywhere: sync, imports, shared folders, and AI agents. A vault plugin note never runs on a device until you explicitly **approve** its exact SHA-256 digest and permissions on that device:

```markdown
---
tags: [plugin, wasm]
permissions: [write]
sha256: <hex-digest>
---
```

- **Read-only** (`permissions: []`): reads notes, queries, links, and attachments; cannot modify notes or settings.
- **`write`** (`zapis`): lets the plugin create or modify notes, blocks, tasks, and properties (every block/line edit uses compare-and-swap `ref`s so concurrent sync edits are never silently overwritten).
- **`ai`**: lets the plugin call `brulion.ai` using the provider configured in **Settings → AI** (see [[AI]]).
- **`app`** (`aplikacja`): lets the plugin customize Brulion's theme tokens, settings, UI contributions, typed slot decorators, input rules, tag styles, and replaced views (see [[Extension API#The app]]).

When a plugin note is new or changed elsewhere, Brulion marks it **waiting for approval** with **Read and run** showing its SHA-256 digest, metadata, and any newly requested permissions. Approving records the digest locally on this device only (never synced in the notebook, and never written by `brulion-cli`). Any change to the binary or permissions requires fresh approval. Turning on **Restricted mode** in **Settings → Extensions** pauses all non-built-in plugins (and any overridden built-in) at once.

## Ephemeral testing and the Plugin console (Blood Scratch)
During development on desktop, you can test plugins without touching your vault yet:

- **Live ephemeral load**: `brulion-cli app load my-plugin --project ./my-plugin` (or `--wasm file.wasm`) loads the plugin into memory for the current session only (cleared on quit). Read-only plugins activate immediately; privileged permissions (`write`, `ai`, `app`) stage for explicit UI approval. Every live change appears in the top bar's **Live** menu where you can undo it in one click. To keep a session plugin permanently, run `brulion-cli plugin export my-plugin`.
- **Plugin console / Blood Scratch**: open **Plugin console** from the palette (or run `brulion-cli app eval 'brulion.today()'` on desktop with the Blood toolchain installed) to evaluate one-off Blood expressions against the open notebook. It is **read-only by default** (`--allow-write` opts into writes) and collects `brulion.log` output and plugin errors (`brulion-cli app console`).

## Views, slots, decorators, and reactions
- **Views**: a view returns a declarative UI tree (`column`, `card`, `heading`, `text`, `link`, `button`, `check`, `stepper`, `menu`, `month`, `table`, `chart`, `heatmap`, `input`, `select`, `slider`, `date`, `toggle`, `progress`, `header`, `tabs`, `timerBanner`, `pager`, `builtinSlot`). Buttons and controls fire named **actions**, and the view redraws automatically whenever notes change.
- **Typed UI slots & decorators**: plugins can contribute items to 15 UI places (`toolbar`, `statusbar`, `sidebar`, `pageMenu`, `blockMenu`, `slash`, `tabMenu`, `folderMenu`, `bottomNav`, `keyboardToolbar`, `share`, `page.header`, `page.footer`, `agents.composer.controls`, `agents.composer.below`) and register typed decorators (`single`, `list`, `keyed`, `chain`, `wrap`) — including `agents.toolCard`, `note.blockRenderer`, and `agents.mentionProvider`. Wrap decorators embed Brulion's original UI with `brulion.ui.builtinSlot` (up to 4 layers deep, with automatic fallback if a plugin traps); **Settings** and **Extensions** are protected and can never be replaced or wrapped.
- **Reactions**: declare `hooks` (`save`, `change`, `task`, `journal`, `open`, `day`, `timer`, `route`) in the manifest so Brulion invokes your plugin when notes or tasks change. A hook that fails repeatedly is automatically suspended until reload.

## In your notes: macros, views, and panels
- **Macros**: `{{ext:silownia/rekord Squat}}` or `{{ext:nawyki/seria Reading}}` renders live values inline in any note (type `{{` to pick one). Unapproved plugins show a lock until approved.
- **Embedded views**: a `view` code block whose first line names `<plugin-id>/<view-name>` (e.g. `nawyki/month`, `silownia/today`) renders the interactive view right inside a page.
- **Side panels**: set `panel: "page"`, `"journal"`, `"sidebar"`, or `"true"` on a manifest view to show it beside pages, beside daily journals, or in the left sidebar.
- **Template variables**: `{{<plugin-id>/<variable>}}` expands Markdown once when a template is applied.

## Seams, toolsets, profiles, and presets
ABI v2 plugins can extend Brulion's AI workflows and import/export pipelines cleanly:
- **Capability seams**: `tools` (switchable agent toolsets via `toolsets`), `prompt-sections` (sanitized, untrusted-fenced context blocks), `importer`, `exporter`, and `webhook-trigger`.
- **Bounded middleware**: ordered `waterfall` hooks (`agent/pre-step`, fail-closed `tools/pre-execute`, `tools/post-execute`, and `agent/turn-stopping` capped at 2 continuations).
- **4-layer declarative profiles & Agent Presets**: control which toolsets and presets apply per built-in default, notebook (`.brulion/profile.toml` or a ```` ```brulion-plugins ```` block — pure data, never auto-approves code), device/project, or thread (`brulion-cli wasm profile`, `wasm toolset`, `wasm presets`, `wasm seams`).

## Built-in plugins: Gym, Habits, Flashcards and Assistant
[[Gym]] (`silownia`), [[Habits]] (`nawyki`), [[Flashcards]] (`fiszki`), and [[AI|AI assistant]] (`asystent`) ship as compiled WebAssembly plugins inside Brulion. Switch each on or off in **Settings → Extensions** (or `brulion-cli wasm toggle <id> --enable|--disable`).

To customize or replace a built-in plugin, pack your own compiled `.wasm` note into `Plugins/` with `overrides: <id>` in frontmatter (for example `brulion-cli wasm pack my_gym.wasm --overrides silownia --permissions write`) and approve it on your device. Removing or disabling your override note restores the built-in plugin immediately.

## Built with an AI agent
Any AI coding agent (Claude Code, Codex, Antigravity, or an ACP agent) can read Brulion's API and embedded plugin docs (`brulion-cli extension docs`, `brulion-cli plugin docs`, `brulion-cli wasm inspect --app`), scaffold a Blood or Rust plugin (`plugin new`), verify unit tests and sandbox compliance (`plugin test`, `plugin check`), dry-run it without touching notes (`wasm run`), and package it into `Plugins/` (`plugin apply --vault-note`). Brulion also ships a dedicated **`brulion-extensions`** agent skill alongside `brulion-cli`. Every plugin written or updated by an agent still waits for your explicit approval in Brulion before running.

## Learn more
- [[Extension API]] — every `brulion.*`, `brulion.app.*`, and `brulion.ui.*` operation, manifest fields, seams, limits, and errors.
- [[Extension recipes]] — ready-to-build Blood and Rust ABI v2 plugin examples.
- [[AI]] — `brulion.ai` and plugin toolsets for AI agents.
- [[Command line and AI agents]] — `brulion-cli plugin …` and `wasm …` commands.
- For contributors: `docs/EXTENSIONS.md`, `docs/WASM-PLUGINS.md`, `docs/PLUGIN-KERNEL.md`, and `docs/SYNTAX.md` §13 in the repository.
