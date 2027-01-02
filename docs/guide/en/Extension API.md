---
tags: [documentation]
aliases: [Plugin API, WASM API, ABI v2]
brulion: document
---
# Extension API

Every host capability available to a Brulion WebAssembly [[Extensions|extension]] (Plugin Kernel ABI v2, written in **Blood `v0.0.30`** or **Rust** with `brulion-plugin-sdk`) lives under the `brulion` host namespace. This page documents every host operation, UI node, slot, reaction, capability seam, limit, and error; [[Extension recipes]] shows complete Blood and Rust plugins at work.

To try expressions interactively on desktop (with the Blood toolchain installed), open the **Plugin console** (Blood Scratch, read-only by default) or run `brulion-cli app eval 'brulion.today()'`. To test a plugin safely offline, use `brulion-cli plugin test <dir>`, `brulion-cli plugin check <dir>`, and `brulion-cli wasm run <plugin> <command>`.

## Conventions and ABI v2 contract
- A **page** is named as in a link: its title, an alias, or its path (`Projects/Home`). A day of the journal is named by its date: `2026-11-13`.
- A **date** is ISO text (`2026-11-13`); with a time, `2026-11-13 09:00` (local wall-clock time).
- Missing values serialize as JSON `null` (e.g., `brulion.read` on a nonexistent page). Invalid arguments, missing permissions, or stale refs return a structured host error (`HOST_STATUS_ERR`, mapped to `Err(String)` in the Rust SDK).
- Values returned by host calls are copies; mutating them never changes your notes until you call a write op.
- **ABI v2 exports**: `memory`, `brulion_abi_version() -> 2`, `brulion_alloc(len) -> ptr`, `brulion_dealloc(ptr, len)`, `brulion_manifest() -> (ptr, len)`, `brulion_call(req_ptr, req_len) -> (ptr, len)`, and optional `brulion_dispose() -> 0`.
- **Host imports (zero-WASI allowlist)**: only `brulion.host_call(op_ptr, op_len, args_ptr, args_len) -> (status, len)` and `brulion.host_read_result(dst_ptr, dst_len) -> i32`. Any WASI import is rejected fail-closed.

## Reading
Reading needs no permission.

| Operation | What you get |
|---|---|
| `brulion.pages(filter?)` | names of all pages (including journal days) in alphabetical order; filter by `tag`, `prop` (string or list of strings), or `paths: true` (vault paths like `Projects/Home.md`) |
| `brulion.page(name)` | `{ name, path, tags, props, date }`, or `null` when missing |
| `brulion.read(name)` | the page's full UTF-8 text, or `null` |
| `brulion.blocks(filter)` | blocks filtered by `{ page }`, `{ tag }` (optional `journal`, `from`, `to`), or `{ prop }` (each with nested `children`) |
| `brulion.search(text, limit?)` | full-text search hits, best first (default 20, max 200) |
| `brulion.query(text, limit?, offset?)` | a [[Queries]] query: `{ total, items }` (default 50, max 1000 per call; paginate with `offset`) |
| `brulion.lines(name)` | raw lines `{ text, ref }` for line-level edits, or `null` |
| `brulion.attachments()` | non-note vault files (images, PDFs, audio) as vault-relative paths |
| `brulion.links()` | resolved note-to-note links `{ source, target, count }` sorted by `source`, `target` |
| `brulion.revision()` | monotonically increasing integer bumped on every vault change (for caching derived view state) |
| `brulion.checkExtension(name, text)` | checks a legacy extension note string; legacy Luau notes return `{ ok: false, error: "luau_removed" }` |

`brulion.blocks({ tag })` finds blocks carrying the tag directly. `brulion.query("tag:project")` also matches descendants and subtags like `#project/home`.

## A block
`brulion.blocks`, `brulion.search`, `brulion.query`, and command context `params.block` describe a block consistently:

| Field | What it is |
|---|---|
| `text` | first line as written (without bullet/checkbox), keeping tags, dates, and links |
| `plain` | clean text with tags, task dates, and link syntax stripped |
| `task` | `" "` open, `"x"` done, `"/"` in progress, `"-"` cancelled, `">"` deferred, or `null` |
| `page`, `date` | page name and ISO day (if journal) |
| `tags` | lowercase tag names without `#` |
| `props` | block properties map (`key:: value`) |
| `children` | nested child blocks (`brulion.blocks` and `params.block`) |
| `ref` | compare-and-swap reference required by block write ops; rejected with `stale` if the line changed |
| `path`, `line` | vault file path and 1-based line number |
| `excerpt` | matching snippet (`brulion.search`) |
| `due`, `scheduled`, `start`, `reminder` | task dates and reminder timestamps (`brulion.query`) |

## Writing
To modify notes, the plugin must declare `write` in both its manifest (`declaredCaps` / `permissions`) and its `Plugins/` note frontmatter (`permissions: [write]`), and be approved on this device. The desktop **Plugin console** (Blood Scratch) is read-only by default unless `--allow-write` is explicitly enabled.

| Operation | What it does |
|---|---|
| `brulion.appendToJournal(date, text)` | appends to that day's journal (creating from template if absent); errors on locked encrypted journal days |
| `brulion.appendToPage(name, text)` | appends to any page (creating it if missing) |
| `brulion.write(name, text)` | creates or replaces a page (creating parent folders); refuses concurrent edits with `stale:` |
| `brulion.replaceBlock(ref, text, task?)` | replaces a block's first line while preserving indentation/bullet/dates; returns the new `ref` |
| `brulion.insertBlock(ref, text, where?)` | inserts lines `"after"` (default), `"before"`, or as `"child"` of the block; returns the first new `ref` |
| `brulion.removeBlock(ref)` | removes the block and its nested children |
| `brulion.setTask(ref, status)` | toggles checkbox (`"x"`, `" "`, `"/"`, `"-"`, `">"`) and updates completion dates; returns the new `ref` |
| `brulion.setProperty(ref, key, value)` | sets or removes (`null` / `""`) one `key:: value` property; returns `ref` |
| `brulion.setProperties(ref, pairs)` | sets multiple properties in one write; returns `ref` |
| `brulion.replaceLine(ref, text)` | replaces the exact raw line; returns the new `ref` |
| `brulion.insertLine(ref, text, where?)` | inserts raw lines `"after"` or `"before"`; returns the first new `ref` |
| `brulion.removeLine(ref)` | removes that single line |

## Helpers

| Operation | What you get |
|---|---|
| `brulion.today()`, `brulion.now()` | local today (`2026-11-13`) and current date-time (`2026-11-13 09:05`) |
| `brulion.daysBetween(a, b)` | day delta between two ISO dates |
| `brulion.addDays(date, n)`, `brulion.addMonths(date, n)` | calendar-safe date arithmetic |
| `brulion.weekday(date)`, `brulion.weekStart()` | weekday `1` (Mon) … `7` (Sun) and the notebook's configured week start |
| `brulion.weekdayName(n, form?)`, `brulion.monthName(n, form?)` | localized names (`"full"`, `"short"`, `"of"`) |
| `brulion.sorted(list)` | locale-aware natural sort (`Chapter 2` before `Chapter 10`, diacritics ordered properly) |
| `brulion.fold(text)`, `brulion.lower(text)` | diacritic-folded lowercase (`Żółw` → `zolw`) and Unicode-aware lowercase (`ŻÓŁW` → `żółw`) |
| `brulion.plain(text)` | strips tags and link syntax from a line |
| `brulion.parseRecurrence(text)`, `brulion.parseWeekdays(text)` | parses English/Polish/German recurrence rules and weekday lists |
| `brulion.formatRecurrence(rule, lang?)` | formats a recurrence rule in `"en"`, `"pl"`, or `"de"` |
| `brulion.formatNumber(n, decimals?)` | locale-formatted number (decimal comma in Polish/German notebooks) |
| `brulion.toUtc(datetime)`, `brulion.fromUtc(text)` | converts local `YYYY-MM-DD HH:mm` to/from ISO UTC timestamps |
| `brulion.lang()`, `brulion.uiLang()` | notebook language and interface language (`"en"`, `"pl"`, `"de"`) |
| `brulion.log(text)` | appends a line to the Plugin console log |
| `brulion.status(text)` | transient progress status during long operations (`""` clears) |
| `brulion.timer` (`timer.set`), `brulion.stopTimer` (`timer.clear`), `brulion.timer.list` | starts, stops, and lists plugin countdown timers |
| `brulion.notify(text, opts?)` | sends a notification (`{ title?, page? }`), up to 10/hour per plugin |
| `brulion.data(name, key?)` | read-only static datasets bundled for built-in plugins (`null` for user plugins) |

## Manifest, commands, views, and actions
`brulion_manifest()` returns a JSON object (max 64 KiB) with `abiVersion: 2`, `id`, `name`, `version`, `description`, `icon`, `sourceLang` (`"blood"` or `"rust"`), `requires` (optional plugin dependencies), `declaredCaps`, `permissions`, `commands`, `views`, `contributions`, `decorators`, `replaceViews`, `inputRules`, `tagStyles`, `theme`, `hooks`, `middleware`, `middlewarePriority`, `macros`, `variables`, `settings`, `toolsets`, `seams`, and embedded `docs` (`readme`, `readmeMarkdown`, `topics`, `topicMarkdown`).

- **Commands** (`kind: "command"`, `name`): declare `{ name, label, block?, palette?, key?, chat? }`. `params` carries `page`, `block`, `selection`, `folder`, `path`, `shared`, `messages`/`omitted` (chat partners), and caller `args`. Returning a string or `{ message, tone?, button? }` shows a toast.
- **Views** (`kind: "view"`, `name`) & **Actions** (`kind: "action"`, `name`, `action`): declare `{ name, label?, icon?, panel?, actions? }`. Views must be pure (no writes, no prompts/AI). Controls fire actions with JSON `args`, after which the view redraws automatically.

| UI piece (`brulion.ui.*`) | What it renders |
|---|---|
| `column`, `row`, `card`, `grid` | vertical stack, horizontal control row, card container, and multi-column grid |
| `heading`, `text`, `mutedText`, `styledText`, `markdown`, `divider` | headings, body/muted/toned/icon text, rendered Markdown, horizontal rule |
| `link(page, label?, line?)`, `open(label, view, params?, opts?)`, `run(label, command, opts?)` | navigation link, view opener, command runner button |
| `button(label, action, args?, opts?)`, `menu(items, label?)`, `check`, `stepper` | action buttons (with optional `primary`, `tone`, `icon`, `hint`, `key`), overflow menus, checkboxes, numeric steppers |
| `input`, `select`, `slider`, `date`, `toggle`, `progress` | single/multiline text input, dropdown select, range slider, date picker, switch, progress bar |
| `stats`, `table`, `chart`, `month`, `heatmap`, `pictures`, `empty` | metric tiles, tables, line/bar charts, habit month calendars, heatmaps, image strips, empty states |
| `header`, `tabs`, `timerBanner`, `pager` | view header, view switcher tabs, active timer countdown bar, period pager (`←`/`→`) |
| `builtinSlot(slot, fallback?)` | inside a `wrap` decorator, embeds Brulion's built-in content for `slot` (up to 4 nested layers, automatic fallback on error) |

Views can also be embedded inside notes via fenced ```` ```view ```` blocks (`<plugin-id>/<view-name>`) or mounted into the side panel (`panel: "page" | "journal" | "sidebar" | "true"`).

## Macros and template variables
- **Macros** (`kind: "macro"`, `name`): invoked for `{{ext:<plugin>/<macro> args}}` (`params`: `args`, `text`, `page`, `path`, `date`). Read-only, 250 ms budget, max 400 characters rendered; returns text, number, or inline UI nodes (`text`, `link`, `heading`).
- **Template variables** (`kind: "variable"`, `name`): invoked for `{{<plugin>/<variable>}}` when applying a template (`params.date`). Read-only, 1 s budget; returns Markdown inserted once.

## Reactions (hooks)
Declare event names in manifest `hooks` and handle `kind: "hook"`, `name: "<event>"`:

| Event | When | Payload (`params`) |
|---|---|---|
| `"save"` | right after this device saved a page | `page`, `path` |
| `"change"` | after notes changed anywhere (debounced) | `pages`, `paths`, `by`, `sources` (`"app"`, `"extension"`, `"sync"`, `"other"`) |
| `"task"` | task checkbox changed | block fields plus `task`, `previous`, `source`, `by` |
| `"journal"` | a new daily journal file was created | `date`, `page`, `path`, `source`, `by` |
| `"open"` | notebook opened | `date` |
| `"day"` | midnight rollover while Brulion runs | `date`, `previous` |
| `"timer"` | plugin timer finished (including `late: true` on reopen) | `label`, `seconds`, `late` |
| `"route"` | active view or page changed | `view`, `page`, `path`, `date`, `previous`, `extension`, `name` |

Hooks never hear their own writes (preventing self-loops), cap cross-plugin cascades at 4 rounds, cannot ask interactive questions, and enforce hourly write/AI/notification quotas. The browser edition runs no hooks.

## Questions, settings, timers, notifications, and AI
- **Interactive prompts** (commands & actions only; transparent WASM suspend/resume): `brulion.ask(question)`, `brulion.choose(question, options)` (up to 500), `brulion.form(title, fields)` (up to 50).
- **Settings**: declare `settings` in the manifest (or `brulion.settings`); read/write device-local values with `brulion.setting(key)` and `brulion.setSetting(key, value)` (64 KiB cap, never synced).
- **Timers & notifications**: `brulion.timer(seconds, { label?, message? })` (alias `timer.set`), `brulion.stopTimer()` (`timer.clear`), `brulion.timer.list()`, and `brulion.notify(text, { title?, page? })` (max 10/hour, 1000 chars).
- **AI** (needs `permissions: [ai]`): `brulion.ai(promptOrOpts)` (supports `prompt`, `system`, `model`, `maxTokens`, `effort`, `thoughts`, `messages`, `tools`; 5 min timeout; `images` currently returns an error; browser edition disabled) and `brulion.aiModel()`.

## The app
`brulion.app.*` inspects and customizes Brulion itself. Reading needs no permission; mutating requires `permissions: [app]`. Everything a plugin registers is tracked by generation lease and cleanly removed on unload or reload.

| Operation | What it does |
|---|---|
| `brulion.app.state()` | active `view`, `page`, `date`, `dark`, `touch`, `narrow`, `width`, `height`, `platform`, `language` |
| `brulion.app.commands()`, `brulion.app.run(id)` | lists or runs command-palette actions (`"go.calendar"`, `"theme.toggle"`) |
| `brulion.app.settings()`, `brulion.app.get(key)`, `brulion.app.set(key, value)` | reads/writes allowed device and notebook settings |
| `brulion.app.navigate(view)`, `brulion.app.open(page, opts?)`, `brulion.app.back()` | navigates views and opens pages (side panel or line) |
| `brulion.app.toast(text, opts?)` | shows a toast with optional tone and action button |
| `brulion.app.theme(tokens)` | overrides design tokens (`bg`, `fg`, `accent`, `radius`, `space`, fonts, `light`/`dark`) |
| `brulion.app.contribute(slot, item)`, `brulion.app.remove(slot, id)`, `brulion.app.contributions()` | manages UI contributions across 15 slots (`toolbar`, `statusbar`, `sidebar`, `pageMenu`, `blockMenu`, `slash`, `tabMenu`, `folderMenu`, `bottomNav`, `keyboardToolbar`, `share`, `page.header`, `page.footer`, `agents.composer.controls`, `agents.composer.below`) |
| `brulion.app.decorate(spec)`, `brulion.app.decorators(slot?)` | registers/lists typed slot decorators across 5 cardinalities (`single`, `list`, `keyed`, `chain`, `wrap`) including `agents.toolCard`, `note.blockRenderer` (cannot override built-in `calc`, `dataview`, `mermaid`, `chart`, `base`, `view`), and `agents.mentionProvider`; `settings` and `extensions` are protected |
| `brulion.app.inputRule(rule)`, `brulion.app.inputRules()` | adds/lists typing replacements alongside Brulion's 9 built-in typography rules (`->`, `<-`, `--`, `...`, etc.) |
| `brulion.app.tagStyle(style)`, `brulion.app.tagStyles()` | styles tagged blocks with theme tints or `#rrggbb` |
| `brulion.app.replaceView(view, target)`, `brulion.app.replacedViews()` | replaces one of `"journals"`, `"tasks"`, `"calendar"`, `"habits"`, `"graph"`, `"allPages"`, `"tags"`, `"search"` with a plugin view |

## Capability seams, middleware, and shared packages
- **Capability seams** (manifest `seams` + `toolsets`):
  - `tools` (`kind: "tool"`, `action: toolset_id`, `name: tool_name`) — switchable agent tools (64 KiB output cap).
  - `prompt-sections` (`kind: "seam"`, `name: "prompt-sections"`) — returns `{ title, markdown }` (8 KiB/plugin, 32 KiB/turn, untrusted-fenced).
  - `importer`, `exporter`, `webhook-trigger` (`kind: "seam"`) — pure transformations; host enforces vault jail, base64/size caps, and filename sanitization.
- **Bounded middleware** (manifest `middleware` + `middlewarePriority`, `kind: "middleware"`): ordered `waterfall` chain (max 8 plugins, 250 ms & 25M fuel per step): `agent/pre-step` (fail-open), `tools/pre-execute` (fail-closed; can never auto-approve user prompts), `tools/post-execute` (fail-open redaction/truncation), and `agent/turn-stopping` (max 2 continuations).
- **Sharing code**: share logic at compile time via Blood packages or Rust crates, and declare runtime ordering dependencies with manifest `requires` (`max` depth checked for cycles; there is no runtime `brulion.require`).

## Limits
Per-call defaults: 64 MiB linear memory, 16 MiB IPC payload, 64 KiB manifest, 500M instruction fuel (~5 s command/view budget; 250 ms macros, 1 s template variables, 100M seam fuel, 25M / 250 ms middleware step), max JSON nesting depth 64. Views render up to 2000 rows and 24 controls per row; `brulion.blocks` returns up to 20 000 blocks; `brulion.ai` accepts up to 200 000 characters; `brulion.choose` up to 500 options; `brulion.form` up to 50 fields; timers 100-char labels; notifications 1000 chars and 10/hour; plugin settings 64 KiB.

## Errors

| Error | What it means |
|---|---|
| `permission denied: write` / `ai` / `app` | the plugin note or manifest lacks the required permission or awaits device approval |
| `stale: the block changed since it was read` | the target block/line changed since read; re-read before retrying |
| `not a block reference` | pass a `ref` returned by `blocks`, `query`, `search`, or `params.block` |
| `the task status must be one character` | pass `" "`, `"x"`, `"/"`, `"-"`, or `">"` |
| `invalid date` | date must be valid ISO `YYYY-MM-DD` |
| `out of fuel` / `timeout` | execution exceeded the fuel or time limit |
| `zero-WASI violation` / `forbidden import` | the `.wasm` imports functions outside `brulion.host_call` / `brulion.host_read_result` |
| `luau_removed` | legacy Luau code is no longer supported; build a Blood or Rust WASM plugin |
| `blood_toolchain_unavailable` | desktop Blood Scratch or Blood build requires the external `blood` toolchain |
| `A view cannot wait for a question or for AI` | call `ask`/`choose`/`form`/`ai` only from commands or view actions, never view renders or hooks |
| `a macro or a template variable cannot change notes` | macros and template variables are strictly read-only |

## Current app status and known gaps

Some features described above are not yet connected in the current desktop app (they work in the extension engine or the command line and are planned for future updates):

* **A new day** — the `"day"` reaction runs, but no automated check of the app covers it yet.
* **Timers and notifications** — `brulion.timer`, `brulion.stopTimer`, and `brulion.notify` work in the desktop app (countdown banner under the top bar across views, stop button, persistence across restarts, completion notification and `"timer"` reaction, rate limit, and page links). `brulion.timer.list`, `brulion.ui.timerBanner`, `brulion.ui.grid`, `brulion.ui.mutedText`, and `brulion.ui.styledText` do not yet have dedicated automated desktop checks.
* **Places in the interface: context, phone, and share** — all fifteen contribution places and typed slot decorators (`brulion.app.decorate`, `brulion.app.decorators`, and `brulion.ui.builtinSlot` across `single`, `list`, `keyed`, `chain`, and `wrap` slots including `page.header`, `page.footer`, `agents.composer.controls`, `agents.composer.below`, `agents.toolCard`, `note.blockRenderer`, and `agents.mentionProvider`) work in the desktop app, an item with `run` runs that palette command, and a suggested `key` works while nothing else has it and is listed in Settings → Keyboard shortcuts. In the desktop and Android app a command run from an item still learns only the page it was used on (`ctx.page`): `ctx.block`, `ctx.selection`, `ctx.path`, `ctx.folder`, and `ctx.shared` reach only the commands the browser edition runs. `bottomNav` and `keyboardToolbar` are not yet covered by an automated app check at phone width, nor `share` on Android; a share of files passes only its text (no `ctx.shared.files`), and the browser's share target and "Open with" show no share actions.
* **Macros, template variables, view blocks, and side-panel views** — plugin macros show evaluated values (and errors or missing approval), template variables expand in templates, fenced view blocks for extensions render their views, and side-panel views appear in the Inspector. No automated check of the desktop app covers them yet.
* **Typing rules, tag colors, and replaced views** — `brulion.app.inputRule` (alongside the 9 built-in typing rules), `brulion.app.tagStyle` (in editor, reading view, and single-page exports), `brulion.app.replaceView("journals", ...)`, and replacement parameters all work in the desktop app.
* **Other missing app features** — Luau scripting has been removed; plugins run as WebAssembly modules (Blood or Rust). Creating a new plugin from the command palette, copying a plugin to another notebook, chat partners (`chat = true`), and settings for user-created plugins are not available in the desktop app yet. `brulion.checkExtension` does not yet have a dedicated automated desktop check.
* **Status line (`brulion.status`)** — status text sent by an extension is currently ignored in the desktop app.
