# Brulion WASM Plugin Kernel ABI v2 Reference

Deep wire-contract companion to the `brulion-extensions` skill. Verified against
`brulion-wasm-plugins`, `brulion-extensions`, `brulion-app-shell`, and `brulion-plugin-sdk`.

## 1. WASM ABI v2 Exports, Imports & Limits

### Guest Exports
| Export | Signature | Notes |
|---|---|---|
| `memory` | linear memory | Max default 64 MiB |
| `brulion_abi_version` | `() -> i32` | Return `2` for ABI v2 (`1` still accepted for legacy plugins) |
| `brulion_alloc` | `(len: i32) -> i32` | Allocate `len` bytes (`0 < len <= 16 MiB`) in guest memory |
| `brulion_dealloc` | `(ptr: i32, len: i32)` | Release guest buffer |
| `brulion_manifest` | `() -> i64` | Returns packed `(ptr << 32) \| len` UTF-8 JSON (`<= 64 KiB`) |
| `brulion_call` | `(req_ptr: i32, req_len: i32) -> i64` | Input: `{kind, name, action, params}`; output: `{ok: true, value}` or `{ok: false, error}` |
| `brulion_dispose` | `() -> i32` | Optional ABI v2 cooperative cleanup invoked before generation swap/unload; return `0` |

### Host Imports (strict Section-2 zero-WASI allowlist)
- `brulion.host_call(op_ptr: i32, op_len: i32, args_ptr: i32, args_len: i32) -> i64`
  Returns packed `(status << 32) | result_len` where `status == 0` (`HOST_STATUS_OK`) or `1`
  (`HOST_STATUS_ERR`).
- `brulion.host_read_result(dst_ptr: i32, dst_len: i32) -> i32`
  Copies result UTF-8 JSON (or error string on `HOST_STATUS_ERR`) into guest buffer; returns bytes
  written.

### Runtime Constants & Caps
- `MAX_IPC_BYTES`: `16 MiB` (16,777,216 bytes)
- `MAX_MANIFEST_BYTES`: `64 KiB`
- `MAX_JSON_DEPTH`: `64`
- `MAX_WRAP_DEPTH`: `4` nested `wrap` decorators
- `DEFAULT_SEAM_FUEL`: `100,000,000` instructions
- `DEFAULT_MIDDLEWARE_FUEL`: `25,000,000` instructions / `MAX_MIDDLEWARE_STEP_MS`: `250 ms`
- `MAX_MIDDLEWARE_CHAIN`: `8` plugins per stage
- `MAX_TURN_CONTINUATIONS`: `2` per user turn (`MAX_FOLLOW_UP_PROMPT_BYTES`: `2 KiB`)
- `MAX_PROMPT_SECTION_BYTES`: `8 KiB` per plugin (`MAX_TOTAL_PROMPT_SECTIONS_BYTES`: `32 KiB`/turn)
- `MAX_TOOL_OUTPUT_BYTES`: `64 KiB` (post-execute spill/truncation cap)
- `MAX_PROFILE_BYTES`: `64 KiB` · `MAX_PRESETS`: `64` (`MAX_PRESET_ID_CHARS`: `64`)

## 2. `PluginManifest` JSON Schema (ABI v2)

All fields use `camelCase`:
```json
{
  "abiVersion": 2,
  "id": "my-plugin",
  "name": "My Plugin",
  "version": "0.1.0",
  "description": "Short description.",
  "icon": "sparkles",
  "sourceLang": "blood",
  "requires": [],
  "defaultEnabled": true,
  "declaredCaps": ["write"],
  "permissions": ["write"],
  "commands": [
    { "name": "cmd", "label": "Run Cmd", "block": false, "palette": true, "key": "", "chat": false }
  ],
  "views": [
    { "name": "main", "label": "Main View", "icon": "sparkles", "panel": "", "actions": ["save"] }
  ],
  "contributions": [
    { "slot": "toolbar", "id": "btn", "label": "Run", "icon": "play", "command": "cmd" }
  ],
  "decorators": [
    { "id": "wrap-footer", "slot": "page.footer", "cardinality": "wrap", "priority": 10, "order": 100, "entryKey": "", "view": "main", "params": {} }
  ],
  "replaceViews": [{ "view": "tasks", "target": "main" }],
  "inputRules": [{ "match": "->", "replace": "→", "word": false }],
  "tagStyles": [{ "tag": "urgent", "tint": "danger", "fill": true, "bar": true }],
  "theme": { "accent": "#1f8a80", "dark": { "bg": "#101418" } },
  "hooks": ["save", "change", "task", "journal", "open", "day", "timer", "route"],
  "middleware": ["agent/pre-step", "tools/pre-execute", "tools/post-execute", "agent/turn-stopping"],
  "middlewarePriority": 0,
  "macros": [{ "name": "m", "description": "...", "args": ["page"], "example": "Home" }],
  "variables": [{ "name": "v", "description": "...", "args": [] }],
  "settings": [{ "key": "limit", "label": "Limit", "value": 20, "min": 1, "max": 200, "step": 5 }],
  "toolsets": [
    {
      "id": "tools",
      "label": "My Tools",
      "defaultEnabled": false,
      "tools": [
        { "name": "my_tool", "description": "...", "mutates": false, "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false } }
      ]
    }
  ],
  "seams": [{ "seam": "prompt-sections", "key": "ctx", "label": "Context" }],
  "docs": {
    "readme": "README.md",
    "readmeMarkdown": "# My Plugin\n...",
    "topics": ["usage"],
    "topicMarkdown": { "usage": "## Usage\n..." }
  }
}
```
Notes:
- `views[].panel`: `""`, `"true"`, `"page"`, `"journal"`, `"sidebar"`.
- `decorators[].cardinality`: `"single"`, `"list"`, `"keyed"`, `"chain"`, `"wrap"` (default `"wrap"`).
- Every effect registered by a plugin is owned by its `(plugin_id, gen_id)` lease and atomically
  reverted on unload or reload.

## 3. Host Operations (`brulion.host_call`)

### Notebook Reading (no permission)
`pages`, `page`, `read`, `blocks`, `search`, `query`, `lines`, `attachments`, `links`, `revision`,
`checkExtension` *(returns `luau_removed` for legacy Luau text)*.

### Notebook Writing (`write` permission)
`appendToJournal`, `appendToPage`, `write`, `replaceBlock`, `insertBlock`, `removeBlock`,
`setTask`, `setProperty`, `setProperties`, `replaceLine`, `insertLine`, `removeLine`.

### Dates, Text, Settings, Timers, Notifications, AI
- **Dates & locale**: `today`, `now`, `daysBetween`, `addDays`, `addMonths`, `weekday`,
  `weekStart`, `weekdayName`, `monthName`, `parseRecurrence`, `parseWeekdays`, `formatRecurrence`
  (`en|pl|de`), `formatNumber`, `toUtc`, `fromUtc`, `lang`, `uiLang`.
- **Text**: `sorted`, `fold`, `lower`, `plain`.
- **Logs & status**: `log`, `status`.
- **Settings** (device-local, 64 KiB cap): `settings`, `setting`, `setSetting`.
- **Timers & notifications**: `timer` (alias `timer.set`), `stopTimer` (alias `timer.clear`),
  `timer.list`, `notify`.
- **Interactive prompts** (commands & actions only; suspend/resume): `ask`, `choose`, `form`.
- **AI** (`ai` permission; commands & actions only): `ai`, `aiModel`.
- **Built-in datasets**: `data` (returns `null` for user plugins).

### App Control (`app.*` — read ops free, mutating ops need `app` permission)
- Read: `app.state`, `app.commands`, `app.settings`, `app.get`, `app.contributions`,
  `app.decorators`, `app.inputRules`, `app.tagStyles`, `app.replacedViews`.
- Mutate: `app.run`, `app.set`, `app.navigate`, `app.open`, `app.back`, `app.toast`, `app.theme`,
  `app.contribute`, `app.remove`, `app.decorate`, `app.inputRule`, `app.tagStyle`,
  `app.replaceView`.

### Declarative UI Node Builders (`brulion.ui.*` / `ExtNodeDto`)
`column`, `row`, `card`, `grid`, `heading`, `text`, `mutedText`, `styledText`, `markdown`,
`divider`, `link`, `open`, `run`, `button`, `menu`, `check`, `stepper`, `input`, `select`,
`slider`, `date`, `toggle`, `progress`, `stats`, `table`, `chart`, `month`, `heatmap`, `pictures`,
`empty`, `header`, `tabs`, `timerBanner`, `pager`, `builtinSlot`.

## 4. UI Slots, Decorator Targets & Caps

### 15 Contribution Slots (`brulion.app.contribute`)
| Slot | Per-plugin cap | Total cap | Notes |
|---|---|---|---|
| `toolbar`, `statusbar`, `sidebar`, `pageMenu`, `blockMenu`, `slash`, `tabMenu`, `folderMenu` | 16 | 64 | General desktop/mobile slots |
| `bottomNav` | 2 | 2 | Phone bottom pill; icon required |
| `keyboardToolbar` | 4 | 8 | Phone editing bar; icon required |
| `share` | 4 | 8 | Incoming/outgoing share actions; command only |
| `page.header`, `page.footer` | 4 | 12 | Desktop & phone page header/footer |
| `agents.composer.controls` | 2 | 6 | Agents composer control row |
| `agents.composer.below` | 2 | 4 | Below Agents composer |

### 24 Allowed Decorator Targets (`brulion.app.decorate`)
- Stage 3 declarative slots: `page.header`, `page.footer`, `agents.composer.controls`,
  `agents.composer.below`, `agents.toolCard` (cap 4/16), `note.blockRenderer` (cap 8/32; built-in
  `calc`, `dataview`, `mermaid`, `chart`, `base`, `view` protected), `agents.mentionProvider` (cap
  4/16).
- Built-in views: `journals` (normalized to `journal`), `journal`, `tasks`, `calendar`, `habits`,
  `graph`, `allPages`, `tags`, `search`, `gym`, `flashcards`.
- Additional kernel slots: `inspector.panels`, `editor.inputRule`, `editor.pasteTransform`,
  `search.quickAction`, `file.viewer`, `app.view`.

### 8 Replaceable Views (`brulion.app.replaceView`)
`journals`, `tasks`, `calendar`, `habits`, `graph`, `allPages`, `tags`, `search`.

### Protected Slots (never replaceable or decoratable)
`settings`, `extensions`.

## 5. Stage 4 Capability Seam Payloads

All seam invocations run with `no_writes = true` (except `tools` where `mutates: true`, caller is
not `readOnly`, and plugin holds approved `write`) and with interactive prompts/AI disabled.

| Seam (`kind` / `name` / `action`) | Input `params` JSON | Expected Output JSON |
|---|---|---|
| `tools` (`"tool"` / `<tool_name>` / `<toolset_id>`) | `{ args, scope: { threadId, project, mode, notesAccess, readOnly } }` | Arbitrary JSON (truncated at 64 KiB) |
| `prompt-sections` (`"seam"` / `"prompt-sections"` / `<key>`) | `{ threadId, mode, project, activePage?, notesAccess, language }` | `{ title, markdown }` (sanitized, capped 8 KiB/plugin, 32 KiB/turn, untrusted-fenced) |
| `importer` (`"seam"` / `"importer"` / `<key>`) | `{ files: [{ path, contentBase64 }], targetFolder, options }` | `{ files: [{ path, text?, contentBase64?, append? }], warnings? }` (<= 16 MiB total; host writes inside vault jail) |
| `exporter` (`"seam"` / `"exporter"` / `<key>`) | `{ pageId, title, markdown, frontmatter, language, options }` | `{ fileName, mimeType, contentBase64, warnings? }` (<= 16 MiB; basename sanitized by host) |
| `webhook-trigger` (`"seam"` / `"webhook-trigger"` / `<key>`) | `{ hookId, hookName, prompt, bodyKind, bodyText, bodyBytes, cut }` | `{ markdown?, title?, prompt?, ignore? }` (runs AFTER host token auth & cooldown; untrusted-fenced) |

## 6. Bounded `waterfall` Middleware Stages

Participants sort deterministically by `(middlewarePriority DESC, plugin_id ASC)`, capped at 8
plugins per stage, 250 ms & 25M fuel per step. Every step records a sanitized audit event.

| Stage (`kind: "middleware"`, `name`) | Failure Mode | Input `params` | Output JSON |
|---|---|---|---|
| `agent/pre-step` | **Fail OPEN** | `{ threadId, turnId, mode, notesAccess, userPrompt, promptSections, annotations }` | `{ extraContext?, annotations? }` *(cannot modify `userPrompt` or elevate `notesAccess`)* |
| `tools/pre-execute` | **Fail CLOSED** | `{ threadId, turnId, toolName, toolSource, toolsetKey?, mutates, args, notesAccess, readOnly, requiresUserConfirmation }` | `{ decision: "allow"\|"deny", reason?, annotations?, modifiedArgs? }` *(cannot clear `requiresUserConfirmation`)* |
| `tools/post-execute` | **Fail OPEN** | `{ threadId, turnId, toolName, ok, output, truncated }` | `{ output?, truncated?, annotations?, redacted? }` *(64 KiB cap)* |
| `agent/turn-stopping` | **Fail OPEN** | `{ threadId, turnId, stopReason, assistantText, continuationCount, maxContinuations, cancelled, errored }` | `{ action: "stop"\|"continue", followUpPrompt?, reason? }` *(hard cap 2 continuations; 2 KiB follow-up)* |

## 7. Blood `v0.0.30` Standalone Build & Relink Notes

When compiling a standalone Blood WASM plugin directly (what `brulion-cli plugin apply` runs under
the hood):
- Build command:
  `BLOOD_CPU=-mno-simd128 blood build <pkg> --target wasm32-unknown --emit cdylib --opt=z --lto=full -o raw.wasm`
- Section-2 relink: Blood emits `env.host_call` / `env.host_read_result`; Brulion's in-process
  relinker rewrites the import module to `brulion` and verifies zero remaining non-allowlisted
  imports.
- `package.blood` must set `caps: []` and list all 6 ABI v2 FFI symbols (`brulion_abi_version`,
  `brulion_alloc`, `brulion_dealloc`, `brulion_manifest`, `brulion_call`, `brulion_dispose`) with
  `ld_flags: ["--allow-undefined", "--export-memory"]`.
