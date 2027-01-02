# Brulion CLI & MCP Complete Reference

Companion reference for the `brulion` skill. All commands below are verified against the live
`brulion-cli` command registry.

## Global options (accepted before any subcommand)

| Flag | Purpose |
|---|---|
| `--vault <dir>` | Path to notebook folder (fallback: `BRULION_VAULT`, then last app vault) |
| `--state-dir <dir>` | Override device-local state directory (index, history, approvals) |
| `--format json\|text` | Machine JSON envelope (default) or human-readable text |
| `--now <YYYY-MM-DD[ HH:mm]>` | Override local clock for deterministic date parsing/testing |
| `--lang en\|pl\|de` | Language for natural-language dates and templates |
| `--profile <name>` | Select named desktop profile for IPC / remote control |
| `--no-history` | Skip writing a version-history snapshot for this invocation |
| `--compact` | Single-line compact JSON output |
| `--dry-run` | Compute unified diffs / planned actions without writing to disk |
| `--diff` | Include unified diff in write responses |
| `--read-only` | Refuse all mutating commands (exit `7`) |
| `--allow-destructive` | Permit overwrites, renames, moves, deletes, restores, and trash empty |
| `--stdin` | Read text argument from standard input |
| `--verbose` | Emit additional diagnostic details |

## Exit codes & error codes

| Exit | Meaning | Common `error.code` values |
|---|---|---|
| `0` | Success | — |
| `1` | Internal error | `internal_error` |
| `2` | Invalid arguments or vault jail violation | `invalid_args`, `outside_vault` |
| `3` | Resource not found | `not_found`, `page_not_found`, `block_not_found` |
| `4` | Conflict / concurrency / ambiguity | `stale_ref`, `hash_mismatch`, `ambiguous_page`, `already_exists` |
| `5` | Vault or running app unavailable | `vault_not_found`, `app_not_running`, `remote_control_off` |
| `6` | Parse, query, calc, or plugin runtime error | `invalid_date`, `invalid_query`, `calc_error`, `plugin_error`, `blood_toolchain_unavailable`, `luau_removed` |
| `7` | Policy refusal | `read_only`, `destructive_not_allowed`, `permission_denied` |

## Command groups overview

### Vault, pages, folders, blocks, journals
- **Vault**: `version`, `info`, `init <dir>`, `schema`, `help [topic] [--json]`, `completion <shell>`
- **Pages**: `page list [--folder] [--sort] [--limit]`, `page read <ref> [--blocks] [--backlinks] [--rich-blocks]`, `page create <title> [--folder] [--mode] [--content]`, `page append <ref> <text> [--under]`, `page write <ref> [--content] [--expect-hash]` *(destructive)*, `page rename <ref> <title>` *(destructive)*, `page move <ref> <folder>` *(destructive)*, `page delete <ref>` *(destructive)*
- **Folders & files**: `folder list`, `folder create <path>`, `folder move <path> <target>` *(destructive)*, `folder rename <path> <name>` *(destructive)*, `folder delete <path>` *(destructive)*, `file delete <path>` *(destructive)*
- **Blocks & links**: `block link <ref>`, `backlinks <ref>`, `links <ref>`, `unlinked <ref>`, `tags`, `tag <name>`
- **Journals & periodic notes**: `capture <text>`, `journal read [date] [--blocks]`, `journal path [date]`, `journal append <text> [--date]`, `week read|path|append`, `month read|path|append`

### Planning, habits, flashcards, gym, comments
- **Tasks**: `task list [--status] [--due] [--tag] [--page] [--limit] [--blocked] [--query]`, `task add <text> [--due] [--scheduled] [--start] [--remind] [--alarm] [--every] [--priority] [--page] [--date]`, `task set <ref> <status> [--history]`, `task done|doing|todo|cancel|defer <ref>`, `task start <ref>`, `task stop`, `task time [--by] [--from] [--to] [--query]`, `task depend <ref> --on <target> [--remove]`
- **Reminders**: `remind add <text> --at <when> [--alarm] [--every] [--task] [--page] [--date]`, `remind list [--upcoming] [--from] [--to] [--limit]`, `remind snooze <ref> [--minutes] [--to]`
- **Calendars**: `calendar [--from] [--to]`, `calendar list`, `calendar events [--from] [--to] [--calendar] [--limit]`, `calendar add <title> --start <when> [--end] [--calendar] [--all-day|--timed] [--location] [--description] [--every] [--reminder] [--invite]`, `calendar edit <uid> [--occurrence] ...`, `calendar delete <uid> [--occurrence] [--calendar]` *(destructive)*, `calendar answer <uid> <answer> [--occurrence] [--calendar]`
- **Habits**: `habit list [--date] [--days]`, `habit tick <name> [--date]`, `habit skip <name> [--date]`, `habit set <name> <state> [--date]`
- **Flashcards & review notes**: `card list|due|show|review|grade|stats [--deck] [--tags] [--new-per-day] [--retention] [--limit]`, `card notes [--review-tags] [--limit] [--due]`, `card review-note <page> <grade> [--review-tags]`, `card fit [--save] [--from-defaults]`
- **Gym**: `gym volume [--weeks] [--unit]`, `gym weights [--from] [--to] [--unit]`, `gym weigh <weight> [--fat] [--note] [--date] [--unit]`, `gym exercises <query> [--muscle] [--equipment] [--kind] [--limit]`, `gym exercise <id>`
- **Comments**: `comment list <page>`, `comment add <page> <text> [--author] [--block] [--reply-to]`, `comment resolve <id> [--reopen]`, `comment delete <id>`

### Search, queries, bases, calculations, clipping, templates, import/export, publish
- **Search & queries**: `search <text> [--limit] [--attachments] [--semantic]`, `query <query> [--page] [--month]`, `base <ref> [--view] [--month]`, `calc <expr>`, `calc page <ref>`, `date parse <text>`
- **Templates**: `template list`, `template apply <template> [--title] [--folder] [--mode]`
- **Web Clipper & archiving**: `clip archive <url> [--place] [--folder] [--page] [--heading] [--no-images] [--preview]`, `clip save --url <url> [--title] [--html] [--selection] [--kind] [--place] [--folder] [--page] [--heading] [--template] [--tags] [--author] [--site] [--published] [--description] [--base-url] [--link-url] [--link-text] [--picture-url] [--no-pictures] [--journal-link] [--preview]`, `clip install|uninstall|status|manifest|host`
- **Import & export**: `import formats`, `import <path> --from <fmt> [--folder] ...`, `export formats`, `export <ref> --to <fmt> --out <path>`
- **Publish**: `publish targets`, `publish add|set|include|exclude|secret|remove|preview|run|unpublish`
- **Maintenance & URIs**: `history list|show|restore`, `conflict list|resolve`, `trash list|restore|empty`, `cleanup list|trash`, `config get|set`, `uri build|parse|run|open`

### Plugins & extensions (see `brulion-extensions` skill for full details)
- **Authoring & lifecycle**: `plugin new`, `plugin check`, `plugin test`, `plugin apply`, `plugin export`, `plugin inspect`, `plugin docs`
- **WASM management & profiles**: `wasm list`, `wasm pack`, `wasm check`, `wasm run`, `wasm toggle`, `wasm inspect`, `wasm docs`, `wasm profile`, `wasm toolset`, `wasm seams`, `wasm presets`
- **Host API docs**: `extension docs [section]` (note: `extension eval`/`extension write` legacy Luau operations return `luau_removed`)

### Live app remote control (`app …`)
- **Navigation & input**: `app open`, `app today`, `app capture`, `app state`, `app navigate`, `app commands`, `app command`, `app screenshot`, `app find`, `app click`, `app double-click`, `app long-press`, `app drag`, `app scroll`, `app type`, `app paste`, `app key`, `app wait`, `app quit`
- **Live customization & inspection**: `app eval`, `app extensions`, `app load`, `app unload`, `app reload`, `app console`, `app settings`, `app set`, `app theme`, `app contributions`, `app inspect`, `app set-property`, `app events`, `app changes`, `app revert`
- **Chat, schedules, secrets, notifications, webhooks**: `app chat partners`, `app chat list`, `app chat read`, `app chat start`, `app chat send`, `app chat option`, `app chat resume`, `app chat wait`, `app chat stop`, `app chat live`, `app chat answer`, `app chat schedule list|add|set|remove|run`, `app chat request-secret`, `app chat notify`, `app hooks serve`

## MCP & ACP server options

### Local stdio MCP (`brulion-cli mcp`)
- Tool names map 1:1 from CLI IDs (`task.add` → `brulion_task_add`, `app.screenshot` → `brulion_app_screenshot`, `wasm.inspect` → `brulion_wasm_inspect`).
- `--read-only`: exposes only non-mutating tools and rejects writes.
- `--allow-destructive`: enables destructive tools (off by default).
- `--app-control`: exposes `brulion_app_*` window control and live customization tools.
- `--app-chat`: exposes `brulion_app_chat_*` sub-conversation, secret, and notification tools.
- `--no-notes`: hides vault note tools (used when binding a code thread to chat tools only).
- `--preset <id>` / `--toolset <plugin:toolset>`: binds an Agent Preset and enables/exposes plugin toolsets.
- Note: local filesystem binary/path flags (`wasm pack`, `plugin new|check|test|apply|export`, `app load --wasm|--project`) are CLI-only (`mcp: false`) for security.

### Remote HTTP/HTTPS MCP (`brulion-cli mcp serve`)
- Uses OAuth 2.1 + PKCE + password hash stored via `brulion-cli mcp password`.
- Supports native TLS via `--tls-cert` + `--tls-key` (`rustls`), or loopback behind Caddy / nginx / Tailscale Funnel with `--public-url https://...`.
- Manage connections with `brulion-cli mcp clients` and `brulion-cli mcp revoke <id>|--all`.

### Remote ACP bridge (`brulion-cli acp serve` / `acp agent`)
- `acp serve --agent claude|codex|antigravity|opencode --tailscale` shares local desktop agents with Brulion on Android or browser (`--allowed-origin`).
- `acp pair` generates a 10-minute single-use QR/code; `acp clients`, `acp grant`, `acp revoke` manage paired devices.
- `acp agent` exposes Brulion's own built-in AI assistant over stdio ACP for editors like Zed and JetBrains IDEs.
- `acp usage --days 30` reports token and estimated API-equivalent cost breakdowns from local agent logs.
