# Obsidian Help Page-by-Page Parity Checklist

Clean-room, 1:1 audit of every `en/**/*.md` page in `obsidianmd/obsidian-help` pinned to commit `470806064063320db1336cf748d74d2479edc650` (186 pages across 17 topic folders plus 2 root pages).

> **Licensing boundary:** `obsidianmd/obsidian-help` has no open-source license (all rights reserved), while Brulion is MIT-licensed (`docs/DECISIONS.md`). This document commits only upstream page paths and Brulion's own original classifications, codebase evidence, and gap notes — never verbatim upstream prose. To inspect the upstream docs locally in gitignored `.cache/obsidian-help/`, run `python3 scripts/fetch-obsidian-help.py`.

## Summary Counts

| Status | Count | Meaning |
| --- | ---: | --- |
| `implemented` | 106 | Working in Brulion today (code/test evidence cited) |
| `partial` | 27 | Core feature exists with concrete missing behavior listed |
| `missing` | 15 | Not yet implemented (rough priority & scope noted) |
| `n/a` | 38 | Proprietary paid/account/team/upstream-portal page or deliberate non-goal (`docs/DECISIONS.md`, `PRODUCT.md`) |
| **Total** | **186** | **100% 1:1 coverage of pinned `en/` vault** |

## Counts by Topic Folder

| Folder | Total | `implemented` | `partial` | `missing` | `n/a` |
| --- | ---: | ---: | ---: | ---: | ---: |
| Bases | 11 | 9 | 2 | 0 | 0 |
| Contributing to Obsidian | 4 | 0 | 0 | 0 | 4 |
| Editing and formatting | 14 | 9 | 4 | 1 | 0 |
| Extending Obsidian | 9 | 4 | 4 | 0 | 1 |
| Files and folders | 6 | 3 | 3 | 0 | 0 |
| Getting started | 11 | 8 | 3 | 0 | 0 |
| Import notes | 19 | 13 | 1 | 5 | 0 |
| Licenses and payment | 6 | 0 | 0 | 0 | 6 |
| Linking notes and files | 4 | 4 | 0 | 0 | 0 |
| Mobile | 7 | 6 | 0 | 1 | 0 |
| Obsidian | 6 | 0 | 0 | 0 | 6 |
| Obsidian Publish | 16 | 5 | 2 | 3 | 6 |
| Obsidian Sync | 15 | 5 | 3 | 0 | 7 |
| Obsidian Web Clipper | 10 | 3 | 2 | 5 | 0 |
| Plugins | 28 | 26 | 2 | 0 | 0 |
| Teams | 6 | 0 | 0 | 0 | 6 |
| User interface | 12 | 11 | 1 | 0 | 0 |
| (root) | 2 | 0 | 0 | 0 | 2 |

## Complete Page-by-Page Audit

### Bases (11)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Bases/Bases syntax.md` | `partial` | `rust/crates/brulion-views/src/bases.rs`, `rust/crates/brulion-dataview/src/bases.rs`, `rust/crates/brulion-app-shell/src/obsidian_features.rs` | Parses `.base` YAML and inline ```base blocks (`filters` with `and`/`or`/`not`, `formulas`, `properties` display names, `summaries`, `views`); depth-capped at 64 and size-capped at 1 MiB. Missing: full upstream schema parity for edge-case view-specific YAML options and plugin view extensions. |
| `Bases/Create a base.md` | `implemented` | `rust/crates/brulion-app-shell/src/obsidian_features.rs`, `web/src/views/BasesView.tsx`, `tests/desktop/bases-overwrite-and-live-refresh.test.mjs` | Creates, lists, opens, embeds (```base / `![[File.base#View]]`), and saves `.base` files with live refresh and conflict-safe overwrite guards. |
| `Bases/Formulas.md` | `implemented` | `rust/crates/brulion-views/src/bases.rs`, `rust/crates/brulion-dataview/src/bases.rs` | Evaluates dependency-ordered `formulas:` in Bases' JS-like expression language with cycle detection and step-budget protection (`brulion-dataview`). |
| `Bases/Functions.md` | `partial` | `rust/crates/brulion-dataview/src/bases.rs` (`find_bases_builtin`), `rust/crates/brulion-dataview/src/functions.rs` | Implements 66 Bases builtins (`if`, `date`, `duration`, `file`, `link`, `list`, `max`/`min`, `now`, `today`, `number`, `random`, `escapeHTML`, `html`, `image`, `icon`, `inFolder`, `hasTag`, `hasProperty`, `hasLink`/`linksTo`, `asLink`, string/list/date/math/stat methods like `mean`/`median`/`stddev`). Verify/add any newer upstream `RegExp` or specialized date/link helper methods as needed. |
| `Bases/Introduction to Bases.md` | `implemented` | `rust/crates/brulion-views/src/bases.rs`, `web/src/views/BasesView.tsx`, `docs/OBSIDIAN-PARITY.md` | Native Bases destination (`DestinationKind::Bases`) and inline base embeds evaluating vault properties and links without plugins. |
| `Bases/Layouts/Cards view.md` | `implemented` | `rust/crates/brulion-views/src/view.rs` (`ViewKind::Gallery`), `web/src/views/BasesView.tsx` | Gallery/Cards layout with cover image extraction (`image:` property, note banner, or first picture/color swatch). |
| `Bases/Layouts/Kanban view.md` | `implemented` | `rust/crates/brulion-views/src/view.rs` (`ViewKind::Board`), `web/src/views/BasesView.tsx`, `web/src/views/BasesView.pointerDnd.test.tsx` | Kanban board layout grouped by property with pointer drag-and-drop card moves writing updated property values back to notes. |
| `Bases/Layouts/List view.md` | `implemented` | `rust/crates/brulion-views/src/view.rs` (`ViewKind::List`), `web/src/views/BasesView.tsx` | Compact list layout rendering configured properties and row navigation. |
| `Bases/Layouts/Map view.md` | `implemented` | `rust/crates/brulion-views/src/map.rs`, `web/src/views/BasesMapView.tsx`, `tests/desktop/canvas-portals-bases-map.test.mjs` | Native offline coordinate map view (`coordinates`, `lat`/`lon`, `markerIcon`, `markerColor`, `defaultZoom`, `defaultCenter`) with pan/zoom and pin selection. Missing: live external tile server layers (kept offline-first by default). |
| `Bases/Layouts/Table view.md` | `implemented` | `rust/crates/brulion-views/src/view.rs` (`ViewKind::Table`), `rust/crates/brulion-views/src/summary.rs`, `web/src/views/BasesView.tsx`, `web/src/views/basesGrid.ts` | Table layout with sorting, column order persistence back to `.base` YAML (byte-preserving outside `order:`/`sort:`), summaries, and inline cell editing. |
| `Bases/Views.md` | `implemented` | `rust/crates/brulion-views/src/bases.rs`, `web/src/views/BasesView.tsx` | Multi-view switching inside a single `.base` file covering Table, Board/Kanban, Gallery/Cards, List, Calendar, and Map layouts plus live YAML view editing. |

### Contributing to Obsidian (4)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Contributing to Obsidian/Developers.md` | `n/a` | `docs/DECISIONS.md`, `docs/ARCHITECTURE.md` | Obsidian upstream contributor portal; Brulion has its own `CLAUDE.md`, `docs/ARCHITECTURE.md`, and MIT contribution model. |
| `Contributing to Obsidian/Financial contributions.md` | `n/a` | `docs/DECISIONS.md` | Obsidian commercial sponsorship/contribution policy; not applicable to Brulion. |
| `Contributing to Obsidian/Style guide.md` | `n/a` | `docs/UI-COPY.md` | Obsidian documentation writing style guide; Brulion uses `docs/UI-COPY.md` for its own UI and guides. |
| `Contributing to Obsidian/Translations.md` | `n/a` | `web/src/i18n/en.ts`, `web/src/i18n/pl.ts`, `web/src/i18n/de.ts`, `docs/guide/` | Obsidian community translation portal; Brulion maintains EN/PL/DE translations in-repo. |

### Editing and formatting (14)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Editing and formatting/Advanced formatting syntax.md` | `implemented` | `rust/crates/brulion-markdown/src/math.rs`, `rust/crates/brulion-diagram/src/extended.rs`, `web/src/shell/MathRenderer.tsx`, `docs/SYNTAX.md` | Supports GFM tables, LaTeX math (`$` / `$$`) via pure React + KaTeX CSS, and pure-Rust Mermaid diagrams (flowchart, sequence, class, state, ER, Gantt, pie, mindmap, timeline, gitGraph, quadrantChart, journey, kanban). |
| `Editing and formatting/Attachments.md` | `implemented` | `rust/crates/brulion-vault/src/config.rs`, `rust/crates/brulion-app-shell/src/workspace_tools.rs`, `web/src/views/AttachmentsView.tsx` | Configurable `attachmentsFolder`, pasted/imported base64 attachments, attachment indexing, viewer/gallery (`AttachmentsView.tsx`), and link rewriting on rename/move. |
| `Editing and formatting/Basic formatting syntax.md` | `implemented` | `rust/crates/brulion-markdown/src/parse.rs`, `rust/crates/brulion-markdown/src/inlines.rs`, `docs/SYNTAX.md` | Full CommonMark + GFM formatting (headings, emphasis, strikethrough, lists, tasks, blockquotes, code blocks, horizontal rules, links, images) verified against `docs/SYNTAX.md`. |
| `Editing and formatting/Callouts.md` | `implemented` | `rust/crates/brulion-markdown/src/blockdocument.rs`, `web/src/shell/OfmBlocks.tsx`, `docs/OBSIDIAN-PARITY.md` | All Obsidian callout types with foldable `+`/`-` states and nested callouts. |
| `Editing and formatting/Editing shortcuts.md` | `partial` | `web/src/shell/BlockItem.tsx`, `web/src/shell/ShortcutsModal.tsx`, `rust/crates/brulion-vim/` | Strong block-outliner shortcuts, Source mode editing, custom hotkeys, and optional Vim mode (`brulion-vim`). Missing: multi-cursor editing shortcuts and some desktop CodeMirror-style line-move/select-word bindings. |
| `Editing and formatting/Embed web pages.md` | `partial` | `rust/crates/brulion-markdown/src/xembed.rs`, `rust/crates/brulion-markdown/src/youtubeembed.rs`, `web/src/shell/XPostEmbedCard.tsx`, `web/src/shell/YouTubeEmbedCard.tsx`, `docs/THREAT_MODEL.md` | Deliberately blocks arbitrary raw `<iframe>` embeds in notes (Boundary 1 in `docs/THREAT_MODEL.md`). Provides offline-first cards with opt-in sandboxed players for X posts and YouTube videos; additional providers (Vimeo/Spotify/SoundCloud/Loom/Bluesky/Reddit/CodePen/Figma) are tracked as backlog candidates. |
| `Editing and formatting/Find and replace.md` | `implemented` | `web/src/views/PageView.tsx`, `web/src/shell/AppShell.tsx`, `rust/crates/brulion-app-shell/src/workspace_tools.rs` (`preview_replace`, `apply_replace`) | In-file find & replace (`Ctrl+F` / `Ctrl+H`) plus vault-wide preview/apply find & replace. |
| `Editing and formatting/Folding.md` | `partial` | `web/src/shell/BlockItem.tsx` (`Ctrl+.`), `web/src/shell/OfmBlocks.tsx`, `web/src/views/PageView.tsx` | Outline blocks fold/unfold with persisted collapse state and callouts fold via `+`/`-`. Missing: collapsible heading/code-block gutter folding in Document/Source mode. |
| `Editing and formatting/HTML content.md` | `partial` | `rust/crates/brulion-markdown/src/highlight.rs`, `rust/crates/brulion-markdown/src/inlinerenderer.rs`, `docs/THREAT_MODEL.md` | Intentionally escapes raw untrusted HTML to prevent XSS (`CLAUDE.md` / `docs/THREAT_MODEL.md`), while supporting safe styled `<mark>` highlights and parsed embed snippets (X/YouTube). Arbitrary inline HTML/CSS/JS inside notes is a deliberate security non-goal. |
| `Editing and formatting/Multiple cursors.md` | `missing` | `web/src/shell/BlockItem.tsx`, `web/src/views/PageView.tsx` | No multi-cursor/multi-range caret editing in Source mode or Block outliner (P3, medium scope; requires moving Source mode from plain `<textarea>` to a multi-selection editor or implementing range array state). |
| `Editing and formatting/Obsidian Flavored Markdown.md` | `implemented` | `rust/crates/brulion-markdown/src/lib.rs`, `rust/crates/brulion-markdown/src/highlight.rs`, `rust/crates/brulion-markdown/src/footnotes.rs`, `docs/SYNTAX.md` | Supports wikilinks, embeds, callouts, `==highlights==` + 6-color `<mark>` swatches, `%%comments%%`, `[^id]` & `^[inline]` footnotes, tags, math, task metadata, and YAML properties. |
| `Editing and formatting/Properties.md` | `implemented` | `rust/crates/brulion-markdown/src/properties.rs`, `rust/crates/brulion-app-shell/src/obsidian_features.rs` (`list_vault_properties`, `manage_vault_properties`), `web/src/shell/PropertiesModal.tsx`, `web/src/shell/TypedPropertyRow.tsx` | Typed YAML frontmatter properties (`text`, `number`, `checkbox`, `date`, `datetime`, `list`, `tags`, `aliases`) backed by `.brulion/types.json` (with `.obsidian/types.json` fallback) and vault-wide property management. |
| `Editing and formatting/Tags.md` | `implemented` | `rust/crates/brulion-markdown/src/notetags.rs`, `web/src/views/TagsView.tsx`, `rust/crates/brulion-app-shell/src/editor_views_m6b.rs` (`rename_vault_tag`) | Hierarchical `#nested/tags`, frontmatter `tags:`, `#[[Page]]` tags-as-links, dedicated Tags view, and vault-wide tag renaming. |
| `Editing and formatting/Views and editing mode.md` | `implemented` | `rust/crates/brulion-markdown/src/notemode.rs`, `web/src/views/PageView.tsx`, `web/src/views/PageView.reading.test.tsx` | Supports Reading view, Outline/Block editing mode, Document mode, and raw Source mode per note with configured defaults (`journalMode`, `pageMode`). |

### Extending Obsidian (9)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Extending Obsidian/CSS snippets.md` | `implemented` | `rust/crates/brulion-app-shell/src/obsidian_features.rs` (`list_snippets`, `save_snippet`, `toggle_snippet`, `delete_snippet`), `web/src/shell/ObsidianSettingsPanels.tsx` | Loads and toggles live CSS snippets from `.brulion/snippets/*.css` and `.obsidian/snippets/*.css` (with `.obsidian/appearance.json` fallback). |
| `Extending Obsidian/Community directory.md` | `n/a` | `docs/EXTENSIONS.md`, `docs/WASM-PLUGINS.md`, `docs/DECISIONS.md` | Obsidian's hosted community plugin/theme marketplace directory; Brulion uses note-based Luau extensions and sandboxed WASM plugins (`Plugins/` / `Wtyczki/` / `Erweiterungen/`) without a central store. |
| `Extending Obsidian/Community plugins.md` | `partial` | `rust/crates/brulion-extensions/src/lib.rs`, `rust/crates/brulion-wasm-plugins/src/engine.rs`, `web/src/views/ExtensionsView.tsx`, `docs/EXTENSIONS.md`, `docs/WASM-PLUGINS.md` | Brulion ships its own sandboxed Luau and WebAssembly (`wasmi`) plugin ecosystems with per-device approval and Restricted Mode, NOT JavaScript/Node Obsidian community plugin runtime compatibility (note: `.obsidian/community-plugins.json` is not read by `rust/crates/`). |
| `Extending Obsidian/Connectors.md` | `partial` | `rust/crates/brulion-cli/src/commands/serve.rs`, `rust/crates/brulion-app-services/`, `docs/CLI.md` | Exposes AI/agent connectors through `brulion-cli mcp`, `brulion-cli mcp serve` (HTTPS + OAuth sign-in), `brulion-cli acp serve`, and loopback webhooks (`brulion-webhook`). Not compatible with proprietary Obsidian Connector endpoints. |
| `Extending Obsidian/Obsidian CLI.md` | `implemented` | `rust/crates/brulion-cli/src/registry/defs.rs`, `rust/crates/brulion-cli/src/commands/`, `docs/CLI.md` | Standalone pure-Rust `brulion-cli` providing JSON/text output, `--dry-run`, `--diff`, `--read-only`, `--allow-destructive`, MCP server, and live `brulion-cli app …` remote control over the desktop app. |
| `Extending Obsidian/Obsidian Headless.md` | `partial` | `rust/crates/brulion-cli/src/commands/serve.rs`, `rust/crates/brulion-cli/src/commands/serve_sync.rs`, `rust/crates/brulion-cli/src/commands/publish.rs`, `docs/CLI.md` | Headless CLI operations cover indexing, search, editing, MCP serving, `acp serve --nextcloud`, and static site publishing. Missing: headless standalone multi-provider WebDAV/E2EE sync daemon CLI subcommand matching `ob sync`. |
| `Extending Obsidian/Obsidian URI.md` | `implemented` | `rust/crates/brulion-automation/src/uri.rs`, `src-tauri/src/automation.rs`, `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/Automation.kt` | Brulion provides `brulion://` URI automation (`open`, `daily`/`journal`/`today`, `new`/`create`, `append`, `prepend`, `task`, `capture`, `search`, `view`, `run`/`command`, `pair`, `chat`) with `ask|key|off` policy and device-local key. Missing: compatibility alias handling for raw `obsidian://` URIs. |
| `Extending Obsidian/Plugin security.md` | `implemented` | `rust/crates/brulion-extensions/src/sandbox.rs`, `rust/crates/brulion-wasm-plugins/src/sandbox.rs`, `web/src/shell/ShellExtensionApproval.tsx`, `docs/THREAT_MODEL.md` | Restricted Mode, explicit per-device approval hashes, capability permissions, Luau/wasmi memory & timeout caps, and App Lock gating. |
| `Extending Obsidian/Themes.md` | `partial` | `rust/crates/brulion-app-shell/src/editor_extras.rs` (`list_theme_pages`, `load_theme_page_layer`), `web/src/shell/ThemePagesModal.tsx`, `DESIGN.md` | Supports Nocny 2 / Papier 2 palettes, accent tokens, theme pages (`themePage` in `.brulion/config.json`), and live CSS snippets. Does not import third-party Obsidian `.obsidian/themes/` packages directly. |

### Files and folders (6)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Files and folders/Accepted file formats.md` | `partial` | `rust/crates/brulion-util/src/paths.rs`, `rust/crates/brulion-vault/src/scan.rs`, `rust/crates/brulion-canvas/src/canvas.rs` | Indexes `.md`, `.mdenc`, `.canvas`, `.base`, `.pdf`, common images, 10 audio formats, and 6 video formats (`paths.rs`). Missing: non-Markdown files are currently hidden inside `PageTree` folders (shown in `AttachmentsView` only; tracked in `TODO.md` Variant A). |
| `Files and folders/Configuration folder.md` | `implemented` | `rust/crates/brulion-vault/src/config.rs`, `rust/crates/brulion-vault/src/obsidian.rs`, `rust/crates/brulion-app-shell/src/obsidian_features.rs` | Uses `.brulion/` for shared vault config/bookmarks/types/hotkeys/workspaces/snippets/graph/comments and keeps device-local state outside the vault; reads `.obsidian/*.json` (`app`, `appearance`, `bookmarks`, `core-plugins`, `daily-notes`, `graph`, `hotkeys`, `templates`, `types`, `workspaces`, `zk-prefixer`) and `snippets/` read-only as fallback. |
| `Files and folders/How Obsidian stores data.md` | `implemented` | `docs/SYNTAX.md`, `docs/NOTEBOOK-SETTINGS.md`, `rust/crates/brulion-vault/src/localstore.rs`, `PRODUCT.md` | Plain UTF-8 `.md` files in a local folder, JSON settings in `.brulion/`, device-local history/index cache in OS app-data dir, no proprietary database lock-in. |
| `Files and folders/Manage notes.md` | `partial` | `rust/crates/brulion-notebook/src/pages.rs`, `rust/crates/brulion-app-shell/src/vault_ops.rs`, `web/src/shell/PageTree.tsx` | Supports creating, renaming, moving, and trashing (`.trash/`) notes with link/tag/`canvas`/`base` reference rewriting and case-collision protection. Missing: `folder.rename`/`folder.move`/`folder.delete` RPCs and folder drag-and-drop in `PageTree` (tracked in `TODO.md`). |
| `Files and folders/Manage vaults.md` | `implemented` | `web/src/shell/VaultSwitcherModal.tsx`, `src-tauri/src/shell.rs`, `rust/crates/brulion-app-shell/src/lifecycle.rs` | Create, open, switch, list recent vaults, and remove-from-list/delete vaults across desktop and Android (single-vault MemFs + IndexedDB in browser WASM). |
| `Files and folders/Symbolic links and junctions.md` | `partial` | `rust/crates/brulion-vault/src/scan.rs`, `rust/crates/brulion-vault/src/moves.rs`, `rust/crates/brulion-vault/src/stdfs.rs`, `docs/CLI.md` | Supports opt-in `followOutsideLinks` (off by default) for folder symlinks while safely refusing file symlinks and symlinked trash/destination escapes (`docs/THREAT_MODEL.md`). Windows NTFS junction handling lacks dedicated regression tests. |

### Getting started (11)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Getting started/Back up your Obsidian files.md` | `implemented` | `rust/crates/brulion-backup/src/backup.rs`, `rust/crates/brulion-backup/src/restore.rs`, `web/src/views/BackupsView.tsx` | Built-in scheduled and on-demand ZIP backups with restore dialog and sync provider guidance (`BackupsView.tsx`). |
| `Getting started/Create a vault.md` | `implemented` | `web/src/shell/VaultSwitcherModal.tsx`, `rust/crates/brulion-app-shell/src/lifecycle.rs`, `rust/crates/brulion-cli/src/commands/meta.rs` | First-run onboarding, `vault.create` RPC, and `brulion-cli init <folder>`. |
| `Getting started/Create your first note.md` | `implemented` | `web/src/views/PageView.tsx`, `web/src/views/JournalView.tsx`, `docs/guide/en/` | Quick creation from journal, `Ctrl+N`, Quick Switcher create-on-Enter, and in-app trilingual starter guide. |
| `Getting started/Download and install Obsidian.md` | `implemented` | `docs/RELEASE_TAURI.md`, `flake.nix`, `packaging/fdroid/` | Brulion ships Linux (AppImage/deb/rpm/Nix), Windows (NSIS/MSI/ZIP), macOS (DMG), Android (APK/AAB + F-Droid repo), and browser WASM packages. |
| `Getting started/Glossary.md` | `implemented` | `docs/SYNTAX.md`, `docs/guide/en/`, `docs/guide/pl/`, `docs/guide/de/` | Equivalent concepts documented in Brulion's trilingual in-app guide notebooks (`docs/guide/{en,pl,de}/`, 35 pages each) and `docs/SYNTAX.md`. |
| `Getting started/Import notes.md` | `implemented` | `rust/crates/brulion-io/src/importers.rs`, `web/src/views/ImportWizardPanels.tsx`, `docs/IMPORT.md` | 19 built-in importers accessible via GUI wizard and `brulion-cli import` with dry-run previews. |
| `Getting started/Link notes.md` | `implemented` | `rust/crates/brulion-markdown/src/inlines.rs`, `web/src/shell/InlineMarkdown.tsx`, `docs/SYNTAX.md` | Wikilinks, autocomplete, backlinks, and automatic link rewriting on rename/move. |
| `Getting started/Mobile app.md` | `partial` | `src-tauri/plugins/brulion-android/`, `web/src/shell/MobileChrome.tsx`, `docs/ANDROID.md` | Full Android app via Tauri v2 + Kotlin plugin (plus browser PWA). iOS/iPadOS is not shipped on Tauri/web (native SwiftUI shell is tracked separately per `docs/DECISIONS.md`). |
| `Getting started/Sandbox vault.md` | `partial` | `rust/crates/brulion-app-shell/src/docs_vault.rs`, `scripts/ux-bench/lib/sample-notebook-en.json` | Ships a read-only/isolated in-app documentation notebook (`docs_vault.rs`, EN/PL/DE), though no one-click disposable scratch Sandbox Vault command matching Obsidian's Help sandbox. |
| `Getting started/Sync your notes across devices.md` | `implemented` | `rust/crates/brulion-sync/src/syncengine.rs`, `rust/crates/brulion-github/`, `src-tauri/src/sync.rs`, `docs/SYNC-ENCRYPTION.md` | Supports Nextcloud/WebDAV (with E2EE), folder sync, Syncthing (`.stignore` generator & status API), and GitHub/GitLab/Forgejo repository sync. |
| `Getting started/Update Obsidian.md` | `partial` | `rust/crates/brulion-appupdate/src/lib.rs`, `web/src/shell/ShellUpdateBanner.tsx` | Checks GitHub Releases API for newer versions and surfaces an in-app update banner linking to releases; no built-in automatic binary self-updater. |

### Import notes (19)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Import notes/Import CSV files.md` | `implemented` | `rust/crates/brulion-io/src/import_csv.rs`, `rust/crates/brulion-io/src/csvmap.rs`, `src-tauri/src/io_publish.rs` (`io_analyze_csv_file`) | CSV/TSV importer with encoding/delimiter detection, header preview, column mapping, and dry-run support. |
| `Import notes/Import HTML files.md` | `implemented` | `rust/crates/brulion-io/src/import_html.rs`, `rust/crates/brulion-io/src/htmlmarkdown.rs` | Converts HTML files/folders to Markdown notes preserving links and headings. |
| `Import notes/Import Markdown files.md` | `implemented` | `rust/crates/brulion-io/src/import_tree.rs` (`make_markdown_importer`) | Imports folders/archives of Markdown notes and attachments safely without clobbering existing files. |
| `Import notes/Import Textbundle files.md` | `partial` | `rust/crates/brulion-io/src/import_tree.rs` (`TEXT_BUNDLE_EXTENSION`) | `.textbundle` subfolder asset rewriting is handled inside tree importers (Bear/Markdown), but there is no standalone `.textbundle`/`.textpack` importer entry in `importers.rs`. |
| `Import notes/Import from Airtable.md` | `implemented` | `rust/crates/brulion-io/src/import_csv.rs` (`make_airtable_importer`), `src-tauri/src/cloud_import.rs` (`cloud_airtable_import`) | Supports both exported Airtable CSV import and live RAM-only PAT API import of bases, tables, and attachments. |
| `Import notes/Import from Apple Journal.md` | `missing` | `rust/crates/brulion-io/src/importers.rs` | No Apple Journal HTML export importer in `brulion-io` (P3, small-to-medium scope; HTML export + date/photo parsing). |
| `Import notes/Import from Apple Notes.md` | `implemented` | `rust/crates/brulion-io/src/import_applenotes.rs`, `docs/IMPORT.md` | Imports Apple Notes SQLite/protobuf exports including attachments and formatting. |
| `Import notes/Import from Bear.md` | `implemented` | `rust/crates/brulion-io/src/import_tree.rs` (`make_bear_importer`) | Imports Bear `.bear2bk` / Markdown + Textbundle exports. |
| `Import notes/Import from Craft.md` | `missing` | `rust/crates/brulion-io/src/importers.rs` | No dedicated Craft export importer in `brulion-io` (P3, small scope; Markdown/Textbundle imports work partially via generic importer). |
| `Import notes/Import from Evernote.md` | `implemented` | `rust/crates/brulion-io/src/import_evernote.rs` | Imports Evernote `.enex` XML exports including notes, tags, metadata, and embedded resources. |
| `Import notes/Import from Google Keep.md` | `implemented` | `rust/crates/brulion-io/src/import_keep.rs` | Imports Google Takeout Keep JSON exports including checklists, labels, colors, and attachments. |
| `Import notes/Import from Logseq.md` | `implemented` | `rust/crates/brulion-io/src/import_logseq.rs` | Imports Logseq graphs (journals, pages, block references, properties, tasks, assets). |
| `Import notes/Import from Microsoft OneNote.md` | `implemented` | `rust/crates/brulion-io/src/import_onenote.rs`, `src-tauri/src/cloud_import.rs` (`cloud_onenote_import`), `docs/IMPORT.md` | RAM-only OAuth 2.0 device-code import of OneNote notebooks, sections, pages, and resources. |
| `Import notes/Import from Notion.md` | `implemented` | `rust/crates/brulion-io/src/import_notion.rs` | Imports Notion Markdown/CSV ZIP exports, normalizing Notion IDs, links, and nested databases. |
| `Import notes/Import from Roam Research.md` | `implemented` | `rust/crates/brulion-io/src/import_roam.rs` | Imports Roam Research JSON exports (pages, block trees, refs, todos, dates). |
| `Import notes/Import from Samsung Notes.md` | `missing` | `rust/crates/brulion-io/src/importers.rs` | No Samsung Notes `.sdocx` importer in `brulion-io` (P3, medium scope; proprietary ZIP/XML archive format). |
| `Import notes/Import from Tomboy and Gnote.md` | `missing` | `rust/crates/brulion-io/src/importers.rs` | No Tomboy/Gnote `.note` XML importer in `brulion-io` (P3, small scope). |
| `Import notes/Importer templates.md` | `missing` | `rust/crates/brulion-io/src/import_csv.rs`, `rust/crates/brulion-io/src/csvmap.rs` | CSV import supports column mapping, but there is no Handlebars/template-file formatter matching Obsidian Importer templates (P3, small-to-medium scope). |
| `Import notes/Importer.md` | `implemented` | `rust/crates/brulion-io/src/importers.rs`, `web/src/views/ImportWizardPanels.tsx`, `src-tauri/src/io_publish.rs` | Unified import framework with 19 built-in importers (also includes Joplin, Simplenote, Trilium, Microsoft To Do, Todoist, and ICS beyond Obsidian's list). |

### Licenses and payment (6)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Licenses and payment/Catalyst license.md` | `n/a` | `docs/DECISIONS.md` | Obsidian commercial supporter license; Brulion is free MIT-licensed open source. |
| `Licenses and payment/Education and non-profit discount.md` | `n/a` | `docs/DECISIONS.md` | Obsidian commercial discount policy; Brulion is MIT-licensed and free. |
| `Licenses and payment/Introduction to licenses and payment.md` | `n/a` | `docs/DECISIONS.md` | Obsidian billing overview; Brulion has no paid license tiers. |
| `Licenses and payment/Obsidian Credit.md` | `n/a` | `docs/DECISIONS.md` | Obsidian prepaid account credit system; not applicable. |
| `Licenses and payment/Refund policy.md` | `n/a` | `docs/DECISIONS.md` | Obsidian commercial refund terms; not applicable. |
| `Licenses and payment/Sales tax.md` | `n/a` | `docs/DECISIONS.md` | Obsidian commercial sales tax documentation; not applicable. |

### Linking notes and files (4)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Linking notes and files/Aliases.md` | `implemented` | `rust/crates/brulion-markdown/src/frontmatter.rs`, `rust/crates/brulion-index/`, `docs/SYNTAX.md` | Frontmatter `aliases:` resolve in wikilinks, Quick Switcher, autocomplete, and unlinked mentions. |
| `Linking notes and files/Embed files.md` | `implemented` | `web/src/shell/OfmBlocks.tsx`, `web/src/shell/InlineMarkdown.tsx`, `rust/crates/brulion-markdown/src/inlines.rs`, `docs/SYNTAX.md` | Embeds notes, headings, block refs, images with `|width` / `|WxH` sizing and lightbox, PDF `#page=N`, audio/video `#t=`, and `.base#View`. |
| `Linking notes and files/Internal links.md` | `implemented` | `rust/crates/brulion-markdown/src/inlines.rs`, `rust/crates/brulion-vault/src/moves.rs`, `docs/SYNTAX.md` | Supports `[[Page]]`, `[[Folder/Page]]` (with clickable path parts), `[[Page|Alias]]`, `[[Page#Heading]]`, `[[Page#Parent#Heading]]`, `[[Page#^id]]`, `((id))`, and Markdown links with auto-rewriting on rename/move. |
| `Linking notes and files/PDFs.md` | `implemented` | `web/src/views/PdfTabView.tsx`, `rust/crates/brulion-pdfoutline/`, `rust/crates/brulion-app-shell/src/paper_pdf.rs` | Embedded PDF `#page=N` links, dedicated PDF viewer tab (`DestinationKind::Pdf`), outline parsing, and text extraction (`pdf_text`). |

### Mobile (7)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Mobile/Android.md` | `implemented` | `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/BrulionAndroidPlugin.kt`, `docs/ANDROID.md` | Native Kotlin plugin providing vault SAF/storage access, exact alarms, App Lock, back gesture handling, insets, quick tiles, spell check, audio encoding, and PDF printing. |
| `Mobile/Keyboard.md` | `implemented` | `web/src/shell/MobileKeyboardBar.tsx`, `web/src/shell/MobileKeyboardBar.test.tsx` | Customizable on-screen mobile formatting & action toolbar above the soft keyboard with extension slot support. |
| `Mobile/Navigation.md` | `implemented` | `web/src/shell/MobileChrome.tsx`, `web/src/shell/MobilePillOnAgents.test.tsx`, `docs/REDESIGN.md` | Floating bottom pill navigation, swipeable drawer, Android Back stack integration, and thumb-friendly 44 px targets. |
| `Mobile/Quick capture.md` | `implemented` | `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/QuickAddActivity.kt`, `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/QuickTiles.kt`, `web/src/shell/QuickCaptureWindow.tsx` | Android Quick Settings tiles, standalone Quick Add activity, launcher shortcuts, and desktop Quick Capture window. |
| `Mobile/Share sheet.md` | `implemented` | `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/ShareActivity.kt`, `web/src/shell/AndroidShareSheet.tsx` | Receives shared text, URLs, images, and files from Android apps directly into a note or today's journal. |
| `Mobile/Widgets.md` | `implemented` | `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/Widgets.kt`, `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/WidgetStore.kt` | Home screen Android widgets for Calendar, Tasks, and Notes with quick-add actions. |
| `Mobile/iOS and iPadOS.md` | `missing` | `blood/native-shells/apple-swiftui/`, `docs/DECISIONS.md` | No shipped iOS/iPadOS Tauri build; native Apple SwiftUI shell lives separately under `blood/native-shells/apple-swiftui/` and is not yet released for App Store. |

### Obsidian (6)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Obsidian/2-factor authentication.md` | `n/a` | `PRODUCT.md`, `docs/DECISIONS.md` | Obsidian cloud account 2FA; Brulion has no user accounts (uses local App Lock/PIN and E2EE recovery keys instead). |
| `Obsidian/About Obsidian.md` | `n/a` | `PRODUCT.md` | Obsidian company/product overview; Brulion's equivalent is `PRODUCT.md`. |
| `Obsidian/Community code of conduct.md` | `n/a` | `docs/DECISIONS.md` | Obsidian forum/Discord moderation policy; not applicable. |
| `Obsidian/Credits.md` | `n/a` | `THIRD_PARTY_NOTICES.md` | Obsidian team credits; Brulion tracks open-source attributions in `THIRD_PARTY_NOTICES.md`. |
| `Obsidian/Early access versions.md` | `n/a` | `docs/RELEASE_TAURI.md` | Obsidian Catalyst insider channel; Brulion publishes tagged releases openly on GitHub and F-Droid. |
| `Obsidian/Official website.md` | `n/a` | `docs/RELEASE_TAURI.md` | Obsidian domain/URL verification page; not applicable. |

### Obsidian Publish (16)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Obsidian Publish/Analytics.md` | `n/a` | `docs/PRIVACY.md`, `docs/DECISIONS.md` | Proprietary hosted analytics integration; Brulion stays offline-first with zero built-in telemetry. |
| `Obsidian Publish/Collaborate on a Publish site.md` | `n/a` | `rust/crates/brulion-publish/src/backend_github.rs` | Obsidian hosted multi-user Publish ACLs; Brulion users collaborate via shared Git repos (GitHub/GitLab/Forgejo) or Nextcloud shares. |
| `Obsidian Publish/Custom domains.md` | `n/a` | `rust/crates/brulion-publish/src/backend_github.rs`, `docs/CLI.md` | Obsidian hosted proxy domain binding; static exports to GitHub/GitLab/Forgejo Pages or WebDAV leave custom domains to the host. |
| `Obsidian Publish/Customize your site.md` | `partial` | `rust/crates/brulion-publish/src/site.rs`, `rust/crates/brulion-io/src/exporthtml.rs` | Supports custom site title, footer, `.nojekyll`, and single-document vs multi-page static site. Missing: custom `publish.css`/`publish.js`, favicon/logo upload, and configurable navigation tree ordering. |
| `Obsidian Publish/Headless Publish.md` | `implemented` | `rust/crates/brulion-cli/src/commands/publish.rs`, `docs/CLI.md` | Full headless publishing via `brulion-cli publish` (local folder, GitHub/GitLab/Forgejo Pages, WebDAV, Nextcloud OCS, optional `BRL1` password protection). |
| `Obsidian Publish/Introduction to Obsidian Publish.md` | `implemented` | `rust/crates/brulion-publish/src/publisher.rs`, `src-tauri/src/io_publish.rs`, `web/src/views/RemotePublishPanel.tsx` | Brulion ships free self-hosted static site publishing to Git Pages, WebDAV, Nextcloud OCS public shares, and local folders. |
| `Obsidian Publish/Manage sites.md` | `partial` | `src-tauri/src/io_publish.rs` (`publish_list_targets`, `publish_save_target`, `publish_delete_target`), `web/src/views/RemotePublishPanel.tsx` | Manages multiple local/remote publish targets with manifest tracking and keychain-stored credentials; proprietary Obsidian hosted billing/site-slot admin is `n/a`. |
| `Obsidian Publish/Media files.md` | `implemented` | `rust/crates/brulion-publish/src/site.rs`, `rust/crates/brulion-publish/src/selection.rs` | Includes referenced/selected attachments in static builds with incremental SHA-256 tracking and encrypted-file exclusion. |
| `Obsidian Publish/Permalinks.md` | `missing` | `rust/crates/brulion-io/src/exporthtml.rs`, `rust/crates/brulion-publish/src/site.rs` | Static exports currently mirror vault folder paths rather than honoring frontmatter `permalink:` overrides (P3, small scope). |
| `Obsidian Publish/Publish limitations.md` | `n/a` | `rust/crates/brulion-publish/src/site.rs` | Obsidian cloud hosting quotas and feature matrix; Brulion static sites have no vendor hosting limits. |
| `Obsidian Publish/Publish your content.md` | `implemented` | `rust/crates/brulion-publish/src/selection.rs`, `src-tauri/src/io_publish.rs` (`publish_preview`, `publish_run_target`, `publish_unpublish_target`) | Dry-run preview, scope selection (vault/page/tag), `publish: false` exclusion, incremental upload, and clean unpublish. |
| `Obsidian Publish/SEO.md` | `missing` | `rust/crates/brulion-io/src/exporthtml.rs` | `page_html` emits only `viewport`, `generator`, and `<title>`. Missing: `sitemap.xml`, `robots.txt`, `<meta name="description">`, and canonical URLs (P3, small scope). |
| `Obsidian Publish/Security and privacy.md` | `implemented` | `rust/crates/brulion-publish/src/protect.rs`, `rust/crates/brulion-publish/src/selection.rs`, `tests/web/publish.e2e.mjs` | Strips encrypted fragments, skips `.mdenc` and `publish: false` notes, sets `noindex, nofollow, noarchive` on protected sites, and encrypts static sites with PBKDF2-HMAC-SHA256 (600k iterations) + AES-256-GCM (`BRL1`). |
| `Obsidian Publish/Set up Obsidian Publish.md` | `n/a` | `web/src/views/RemotePublishPanel.tsx` | Obsidian paid subscription activation; Brulion configures self-hosted targets directly in Settings → Publish. |
| `Obsidian Publish/Social media link previews.md` | `missing` | `rust/crates/brulion-io/src/exporthtml.rs` | Static exports do not emit OpenGraph (`og:title`, `og:description`, `og:image`) or Twitter Card meta tags from frontmatter (P3, small scope). |
| `Obsidian Publish/Troubleshoot Obsidian Publish.md` | `n/a` | `docs/CLI.md` | Obsidian hosted CDN/support troubleshooting; not applicable. |

### Obsidian Sync (15)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Obsidian Sync/Collaborate on a shared vault.md` | `partial` | `rust/crates/brulion-app-shell/src/editor_extras.rs` (comments), `rust/crates/brulion-github/`, `rust/crates/brulion-sync/` | Shared folders, Nextcloud, Syncthing, and Git PR proposals work with page comments (`.brulion/comments/`), without Obsidian's hosted real-time team ACLs. |
| `Obsidian Sync/Frequently asked questions.md` | `n/a` | `docs/SYNC-ENCRYPTION.md` | Obsidian Sync commercial FAQ; not applicable. |
| `Obsidian Sync/Headless Sync.md` | `partial` | `rust/crates/brulion-cli/src/commands/serve_sync.rs`, `docs/CLI.md` | `brulion-cli acp serve --nextcloud` runs headless Nextcloud sync for served agents; no general-purpose standalone `brulion-cli sync` subcommand yet (P3, medium scope). |
| `Obsidian Sync/Introduction to Obsidian Sync.md` | `implemented` | `rust/crates/brulion-sync/src/syncengine.rs`, `src-tauri/src/sync.rs`, `docs/SYNC-ENCRYPTION.md` | Brulion ships free 3-way sync via Nextcloud/WebDAV (optional E2EE), local folder sync, Syncthing integration, and GitHub/GitLab/Forgejo sync. |
| `Obsidian Sync/Local and remote vaults.md` | `implemented` | `rust/crates/brulion-sync/src/syncrun.rs`, `src-tauri/src/sync.rs`, `rust/crates/brulion-github/` | Local-first vault with independent remote sync targets and mass-deletion guard (`sync_get_pending_deletions`, `sync_resolve_deletion_guard`). |
| `Obsidian Sync/Plans and storage limits.md` | `n/a` | `docs/DECISIONS.md` | Obsidian Sync paid storage tiers; Brulion uses user-owned storage with no vendor limits. |
| `Obsidian Sync/Security and privacy.md` | `implemented` | `rust/crates/brulion-sync/src/encryptingtransport.rs`, `rust/crates/brulion-sync/src/encryption.rs`, `docs/SYNC-ENCRYPTION.md` | Client-side E2EE transport with recovery keys, OS keychain storage (`src-tauri/src/keychain.rs`), and `.brulion/chats/` kept strictly device-local. |
| `Obsidian Sync/Set up Obsidian Sync.md` | `n/a` | `src-tauri/src/sync.rs` | Obsidian hosted account onboarding; Brulion configures WebDAV/Nextcloud/Syncthing/Git in Settings → Sync. |
| `Obsidian Sync/Status icon and messages.md` | `implemented` | `src-tauri/src/sync.rs`, `rust/crates/brulion-sync/src/synchistory.rs`, `web/src/shell/ConflictResolverModal.tsx` | Live sync status events, progress bar, persistent sync run history log (`sync_get_history`), and conflict resolution UI. |
| `Obsidian Sync/Switch to Obsidian Sync.md` | `n/a` | `docs/DECISIONS.md` | Migration marketing/guide for Obsidian's hosted sync subscription; not applicable. |
| `Obsidian Sync/Sync regions.md` | `n/a` | `docs/DECISIONS.md` | Obsidian-operated regional datacenter selection; Brulion connects directly to the user's chosen host. |
| `Obsidian Sync/Sync settings and selective syncing.md` | `partial` | `rust/crates/brulion-sync/src/syncengine.rs`, `rust/crates/brulion-sync/src/syncthing.rs` (`stignore_template`), `docs/NOTEBOOK-SETTINGS.md` | Excludes hidden/temp paths, device-local state, and `.brulion/chats/`, and generates `.stignore` for Syncthing. Missing: per-folder and per-file-type (images/audio/video/PDF/unsupported) selective sync toggles inside WebDAV/Folder sync (P2/P3, medium scope). |
| `Obsidian Sync/Troubleshoot Obsidian Sync.md` | `n/a` | `rust/crates/brulion-sync/src/synchistory.rs` | Obsidian hosted server troubleshooting; Brulion provides local sync history, conflict resolver, and mass-deletion guard. |
| `Obsidian Sync/Upgrade Sync encryption.md` | `n/a` | `docs/SYNC-ENCRYPTION.md` | Obsidian legacy cloud encryption migration; not applicable. |
| `Obsidian Sync/Version history.md` | `implemented` | `rust/crates/brulion-vault/src/history.rs`, `web/src/shell/PageHistoryModal.tsx`, `rust/crates/brulion-cli/src/commands/trash.rs` | Device-local per-note version history snapshots with diff/restore shared between the desktop app and `brulion-cli` (note: local to each device, not synced to a cloud history server). |

### Obsidian Web Clipper (10)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Obsidian Web Clipper/Clip web pages.md` | `implemented` | `clipper/manifest.json`, `clipper/lib/clip.js`, `rust/crates/brulion-clipper/src/article.rs`, `tests/web/clipper.e2e.mjs` | Chromium & Firefox Manifest V3 Web Clipper with native messaging host (`brulion-clipper::hostinstall`) and CLI preview/save. |
| `Obsidian Web Clipper/Filters.md` | `missing` | `rust/crates/brulion-clipper/src/cliptemplate.rs`, `clipper/lib/templates.js` | Supports only `:quote`/`:text` on content/selection and `:FORMAT` on dates — no general piped transformation filter chain (e.g., `|lowercase`, `|replace`, `|slice`, `|wikilink`) (P3, medium scope). |
| `Obsidian Web Clipper/Highlighter.md` | `missing` | `clipper/content/`, `clipper/popup.js` | No interactive in-page highlighter overlay for collecting multiple annotated highlights before clipping (P3, medium scope). |
| `Obsidian Web Clipper/Interpreter.md` | `missing` | `clipper/lib/clip.js`, `rust/crates/brulion-clipper/src/lib.rs` | No LLM prompt-variable interpreter running inside the Web Clipper extension (P3, medium scope; Brulion runs AI inside the app after clipping). |
| `Obsidian Web Clipper/Introduction to Obsidian Web Clipper.md` | `implemented` | `clipper/README.md`, `docs/CLIPPER.md`, `web/src/views/WebClipperCard.tsx` | Brulion ships its own open-source MIT Web Clipper extension integrated with Settings and `brulion-cli clip`. |
| `Obsidian Web Clipper/Logic.md` | `missing` | `rust/crates/brulion-clipper/src/cliptemplate.rs` | No `{% if %}` / `{% for %}` conditional or loop template tags inside clipper templates (P3, medium scope). |
| `Obsidian Web Clipper/Reader.md` | `missing` | `clipper/content/`, `rust/crates/brulion-clipper/src/article.rs` | Article extraction runs in Rust when clipping, but the browser extension has no live in-tab distraction-free Reader view toggle (P3, medium scope). |
| `Obsidian Web Clipper/Templates.md` | `partial` | `rust/crates/brulion-clipper/src/cliptemplate.rs`, `clipper/lib/templates.js`, `clipper/options.js` | 4 built-in templates (`brulion`, `obsidian`, `joplin`, `link`) and custom templates with YAML/body/property escaping. Missing: per-URL auto-trigger rules, JSON import/export of Obsidian Clipper template packs, filters, and logic. |
| `Obsidian Web Clipper/Troubleshoot Web Clipper.md` | `implemented` | `docs/CLIPPER.md`, `src-tauri/src/clipper.rs` (`clipper_get_status`), `web/src/views/WebClipperCard.tsx` | Native host status diagnostics (including NixOS detection), install/uninstall helpers, and troubleshooting docs in `docs/CLIPPER.md`. |
| `Obsidian Web Clipper/Variables.md` | `partial` | `rust/crates/brulion-clipper/src/cliptemplate.rs` | Supports `{{title}}`, `{{url}}`, `{{domain}}`, `{{site}}`, `{{author}}`, `{{published}}`, `{{description}}`, `{{content}}`, `{{selection}}`, `{{tags}}`, `{{image}}`, `{{screenshot}}`, and date/time vars. Missing: `{{selector:...}}`, `{{meta:...}}`, `{{schema:...}}`, and `{{highlights}}`. |

### Plugins (28)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Plugins/Audio recorder.md` | `implemented` | `web/src/shell/AudioRecorderModal.tsx`, `web/src/shell/VoiceNoteStrip.tsx`, `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/AudioEncoder.kt` | Records audio via `MediaRecorder` directly to a vault attachment and embeds it in the note (plus live dictation). |
| `Plugins/Backlinks.md` | `implemented` | `web/src/shell/Inspector.tsx`, `rust/crates/brulion-app-shell/src/obsidian_features.rs` (`link_unlinked_mention`) | Linked and unlinked backlinks in the Inspector with one-click linking of unlinked mentions. |
| `Plugins/Bookmarks.md` | `implemented` | `rust/crates/brulion-app-shell/src/obsidian_features.rs` (`list_bookmarks`, `save_bookmarks`), `web/src/shell/PageTree.tsx` | Hierarchical bookmark groups persisted in `.brulion/bookmarks.json` with `.obsidian/bookmarks.json` fallback (see open P1 overwrite-safety bug in `TODO.md`). |
| `Plugins/Canvas.md` | `implemented` | `rust/crates/brulion-canvas/src/canvas.rs`, `rust/crates/brulion-canvas/src/svg.rs`, `web/src/views/CanvasView.tsx`, `tests/desktop/canvas-saves.test.mjs` | Lossless JSON Canvas 1.0 editor (Text/File/Link/Group cards, resize, edges/labels, colors, snap-to-grid, unknown field preservation, merge, SVG export, portal cards). |
| `Plugins/Command palette.md` | `implemented` | `web/src/shell/CommandPalette.tsx`, `web/src/shell/uiPaletteActions.ts` | Fuzzy command palette (`Ctrl+K`) covering navigation, actions, extensions, and note operations. |
| `Plugins/Core plugins.md` | `partial` | `rust/crates/brulion-vault/src/obsidian.rs` (`OBSIDIAN_CORE_PLUGINS_PATH`), `web/src/views/SettingsView.tsx` | Brulion builds equivalent capabilities directly into the app and reads `.obsidian/core-plugins.json` for daily-note fallback detection, rather than exposing a per-core-plugin on/off registry for every feature. |
| `Plugins/Daily notes.md` | `implemented` | `web/src/views/JournalView.tsx`, `rust/crates/brulion-vault/src/config.rs`, `rust/crates/brulion-periodic/` | Daily journal stream plus weekly and monthly periodic notes with configurable folder, date format (incl. moment.js conversion from `.obsidian/daily-notes.json`), and template. |
| `Plugins/File explorer.md` | `partial` | `web/src/shell/PageTree.tsx`, `rust/crates/brulion-app-shell/src/vault_ops.rs` | Folder tree with collapse/expand, sort, Bookmarks, Recent, and new page/subfolder creation. Missing: inline tree filter, reveal active file, resizable width, showing non-Markdown files inside folders, drag-and-drop moves, and full folder rename/move/delete UI (tracked in `TODO.md` Variant A). |
| `Plugins/File recovery.md` | `implemented` | `rust/crates/brulion-vault/src/history.rs`, `web/src/shell/PageHistoryModal.tsx`, `rust/crates/brulion-backup/` | Automatic device-local note snapshots (`PageHistoryModal.tsx`), `.trash/` restore, and ZIP backups. |
| `Plugins/Footnotes view.md` | `implemented` | `web/src/shell/Inspector.tsx` (`inspector-footnotes`), `rust/crates/brulion-markdown/src/footnotes.rs` | Dedicated Footnotes section inside the Inspector panel listing all parsed footnotes with jump navigation. |
| `Plugins/Format converter.md` | `implemented` | `rust/crates/brulion-app-shell/src/obsidian_features.rs` (`convert_vault_format`), `web/src/views/BackupsView.tsx` | Normalizes legacy YAML frontmatter and converts Markdown ↔ Wikilink formats across the vault. |
| `Plugins/Graph view.md` | `implemented` | `web/src/views/GraphView.tsx`, `rust/crates/brulion-app-shell/src/obsidian_features.rs` (`load_graph_config`, `save_graph_config`, `build_enhanced_graph_data`) | Global and local graph with depth 1–3, incoming/outgoing/tags/attachments/orphans/arrows toggles, color groups (`.brulion/graph.json` / `.obsidian/graph.json`), force controls, and time-lapse playback. |
| `Plugins/Note composer.md` | `implemented` | `rust/crates/brulion-app-shell/src/obsidian_features.rs` (`merge_pages_in_vault`, `extract_selection_in_vault`), `web/src/shell/NoteComposerModal.tsx` | Merge notes and extract selections into new notes with automatic link updating. |
| `Plugins/Outgoing links.md` | `implemented` | `web/src/shell/Inspector.tsx` (`inspector-outgoing-links`) | Dedicated Outgoing links section in the Inspector showing both linked and unlinked outgoing references. |
| `Plugins/Outline.md` | `implemented` | `web/src/shell/Inspector.tsx`, `rust/crates/brulion-app-shell/src/shell/pages.rs` | Live heading outline in the Inspector with click-to-jump navigation. |
| `Plugins/Page preview.md` | `implemented` | `web/src/shell/LinkHoverPreview.tsx`, `web/src/shell/LinkHoverPreview.test.tsx` | Hover preview popover for internal wikilinks across editor and reading views. |
| `Plugins/Properties view.md` | `implemented` | `web/src/shell/PropertiesModal.tsx`, `web/src/shell/TypedPropertyRow.tsx`, `rust/crates/brulion-app-shell/src/obsidian_features.rs` (`list_vault_properties`, `manage_vault_properties`) | Per-note typed property editor and vault-wide All Properties management (retype, rename, delete). |
| `Plugins/Quick switcher.md` | `implemented` | `web/src/shell/QuickSwitcher.tsx` | Fuzzy page opener (`Ctrl+O`) with create-on-Enter, new-tab (`Ctrl+Enter`), and split (`Ctrl+Alt+Enter`). |
| `Plugins/Random note.md` | `implemented` | `rust/crates/brulion-app-shell/src/obsidian_features.rs` (`pick_random_page`) | Opens a random note from the vault via command palette / RPC. |
| `Plugins/Search.md` | `implemented` | `rust/crates/brulion-app-shell/src/obsidian_features.rs` (`run_obsidian_search`), `web/src/views/SearchView.tsx`, `rust/crates/brulion-app-shell/src/editor_views_m6b.rs` (`load_saved_searches`) | Supports `path:`, `file:`, `tag:`, `line:`, `block:`, `section:`, `task:`, `task-todo:`, `task-done:`, `[prop:val]`, `/regex/`, phrases, `OR`, `-NOT`, match case, sort, explain, saved searches, plus semantic search. |
| `Plugins/Slash commands.md` | `implemented` | `web/src/shell/SlashMenu.tsx`, `web/src/shell/SlashMenu.test.tsx` | Inline `/` slash command menu in the editor for blocks, templates, rich inserts, and embeds. |
| `Plugins/Slides.md` | `implemented` | `web/src/shell/SlidesModal.tsx` | Fullscreen Markdown presentation mode splitting notes on `---` dividers. |
| `Plugins/Tags view.md` | `implemented` | `web/src/views/TagsView.tsx`, `rust/crates/brulion-app-shell/src/editor_views_m6b.rs` (`list_tag_blocks`, `rename_vault_tag`) | Hierarchical tag browser with counts, block previews, and vault-wide tag rename. |
| `Plugins/Templates.md` | `implemented` | `rust/crates/brulion-markdown/src/templates.rs`, `rust/crates/brulion-app-shell/src/obsidian_features.rs` (`expand_template_text`, `expand_template_for_insert`), `web/src/shell/TemplatePickerModal.tsx` | Insert templates and create notes from templates expanding `{{title}}`, `{{date}}`, `{{time}}`, `{{weekday}}`, `{{week}}`, `{{cursor}}` (extension variables in templates tracked in `TODO.md`). |
| `Plugins/Unique note creator.md` | `implemented` | `rust/crates/brulion-app-shell/src/obsidian_features.rs` (`create_unique_note_path`, `format_moment_pattern`) | Timestamp-prefixed Zettelkasten note creation respecting `.brulion/unique-note.json` and `.obsidian/zk-prefixer.json`. |
| `Plugins/Web viewer.md` | `implemented` | `web/src/views/WebViewerView.tsx`, `web/src/views/WebViewerView.refusedUrl.test.tsx` | Dedicated Web Viewer destination (`DestinationKind::WebViewer`) with URL scheme validation (blocking `javascript:`/`data:`) and clip-to-vault action. |
| `Plugins/Word count.md` | `implemented` | `web/src/shell/StatusBar.tsx`, `web/src/shell/StatusBar.test.tsx` | Live grapheme-accurate word and character count (with and without spaces) in the status bar. |
| `Plugins/Workspaces.md` | `implemented` | `rust/crates/brulion-app-shell/src/obsidian_features.rs` (`list_workspaces`, `save_workspace`) | Save and restore named workspace layouts in `.brulion/workspaces.json` with `.obsidian/workspaces.json` fallback. |

### Teams (6)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Teams/Commercial license.md` | `n/a` | `docs/DECISIONS.md` | Obsidian commercial team licensing; Brulion is MIT-licensed and free for commercial use. |
| `Teams/Deploy Obsidian across your team.md` | `n/a` | `docs/NIXOS.md`, `docs/RELEASE_TAURI.md` | Obsidian enterprise MDM/deployment guide; Brulion provides NixOS declarative packaging and standard installers. |
| `Teams/Obsidian for teams.md` | `n/a` | `PRODUCT.md`, `docs/DECISIONS.md` | Obsidian enterprise product offering; Brulion targets individual local-first users and self-hosted sync. |
| `Teams/Publishing for teams.md` | `n/a` | `rust/crates/brulion-publish/src/backend_github.rs` | Obsidian enterprise Publish administration; not applicable. |
| `Teams/Security considerations for teams.md` | `n/a` | `docs/THREAT_MODEL.md` | Obsidian enterprise security brief; Brulion's security architecture lives in `docs/THREAT_MODEL.md`. |
| `Teams/Syncing for teams.md` | `n/a` | `docs/SYNC-ENCRYPTION.md` | Obsidian enterprise shared-vault licensing; Brulion supports self-hosted Nextcloud/Syncthing/Git instead. |

### User interface (12)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `User interface/Appearance.md` | `implemented` | `web/src/views/SettingsAppearanceLook.tsx`, `web/src/styles/tokens.css`, `DESIGN.md`, `web/src/shell/ObsidianSettingsPanels.tsx` | Nocny 2 (dark) and Papier 2 (light) themes, surface/accent choices, readable line length, zoom/scale, custom bundled fonts (Inter, Literata, JetBrains Mono), and CSS snippets. |
| `User interface/Drag and drop.md` | `partial` | `web/src/views/PageView.tsx` (`onDrop`), `web/src/views/BasesView.pointerDnd.test.tsx`, `web/src/views/CalendarView.pointerDnd.test.tsx` | Supports drag-and-drop in Source mode, Bases Kanban boards, Canvas cards, and Calendar events. Missing: dragging notes/folders between folders in `PageTree` and dropping OS files onto folders (tracked in `TODO.md` Variant A). |
| `User interface/Hotkeys.md` | `implemented` | `rust/crates/brulion-app-shell/src/obsidian_features.rs` (`list_hotkeys`, `set_hotkey`, `reset_all_hotkeys`), `web/src/shell/ShortcutsModal.tsx`, `web/src/shell/ShortcutField.tsx` | Customizable keyboard shortcuts with conflict inspection and `.obsidian/hotkeys.json` fallback. |
| `User interface/Language settings.md` | `implemented` | `web/src/i18n/en.ts`, `web/src/i18n/pl.ts`, `web/src/i18n/de.ts`, `rust/crates/brulion-tr/src/lib.rs` | Full UI localization in English, Polish, and German (plus separate written date/template language option in CLI). |
| `User interface/More options menu.md` | `implemented` | `web/src/shell/pageActions.tsx`, `web/src/views/PageView.tsx` | Note `⋯` menu offering mode toggle, export, history, encryption, compose/extract, move/rename/delete, and extension actions. |
| `User interface/Pop-out windows.md` | `implemented` | `src-tauri/src/notebook_windows.rs`, `web/src/shell/PageWindowShell.tsx`, `docs/TAURI.md` | Dedicated desktop pop-out windows per note with notebook-binding safety and unsaved-work quit guards. |
| `User interface/Ribbon.md` | `implemented` | `web/src/shell/Rail.tsx`, `web/src/shell/Rail.tabletLabels.test.tsx` | Left navigation Rail with primary destinations and extension sidebar contributions. |
| `User interface/Settings.md` | `implemented` | `web/src/views/SettingsView.tsx`, `web/src/views/SettingsEditorSection.tsx`, `web/src/shell/ObsidianSettingsPanels.tsx` | Searchable Settings hub grouped into Connections, Core, Integrations, and About across 20 sections (note: Files/Links and core-plugin toggles are merged across Vault/Editor/Layout). |
| `User interface/Sidebar.md` | `implemented` | `web/src/shell/PageTree.tsx`, `web/src/shell/Inspector.tsx`, `web/src/shell/AppShell.tsx` | Collapsible left explorer sidebar and right Inspector panel (outline, backlinks, outgoing links, footnotes, local graph, day plan). |
| `User interface/Status bar.md` | `implemented` | `web/src/shell/StatusBar.tsx`, `web/src/shell/ShellContributionItems.tsx`, `web/src/shell/VimStatusBar.tsx` | Displays word/character counts, Vim mode status, and extension statusbar contributions. |
| `User interface/Tabs.md` | `implemented` | `web/src/shell/TabStrip.tsx`, `web/src/shell/TabStrip.contextMenu.test.tsx` | Multi-tab strip, pinned tabs, stacked tabs mode, Split Right / Split Down, and tab context menu. |
| `User interface/Workspace.md` | `implemented` | `web/src/shell/AppShell.tsx`, `web/src/shell/Rail.tsx`, `web/src/shell/PageTree.tsx`, `web/src/shell/TabStrip.tsx`, `web/src/shell/Inspector.tsx`, `docs/REDESIGN.md` | Unified Nocny 2 workspace shell adapting between desktop (Rail, PageTree, tabs/splits, Inspector) and mobile (floating bottom pill, drawer, sheets). |

### (root) (2)

| Page | Status | Evidence | Notes |
| --- | --- | --- | --- |
| `Help and support.md` | `n/a` | `docs/guide/en/`, `docs/guide/pl/`, `docs/guide/de/` | Obsidian upstream support channels/community links; Brulion uses its own GitHub repo and trilingual in-app guide. |
| `Home.md` | `n/a` | `docs/OBSIDIAN-PARITY.md`, `docs/guide/en/` | Obsidian Help site landing page; Brulion's equivalent is `docs/guide/{en,pl,de}/`. |
