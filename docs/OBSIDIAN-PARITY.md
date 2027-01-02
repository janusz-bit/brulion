# Obsidian Lossless Compatibility & Feature Parity

Brulion supports opening Obsidian vaults directly in place, importing Obsidian vaults losslessly into an existing Brulion notebook, and exporting back to Obsidian-compatible ZIP archives (`obsidian-zip`) without losing structure, configuration, or formatting.

For the exhaustive, clean-room **186-page audit** of `https://obsidian.md/help/` (`obsidianmd/obsidian-help` `en/` pinned to commit `470806064063320db1336cf748d74d2479edc650`), see:

- **[OBSIDIAN-CHECKLIST.md](OBSIDIAN-CHECKLIST.md)** — complete 1:1 page-by-page table across all 17 topic folders + 2 root pages with verified code/test evidence.
- **[obsidian-help-index.json](obsidian-help-index.json)** — machine-readable page index (paths, folders, statuses, counts, evidence, notes).
- **`scripts/fetch-obsidian-help.py`** — reproducible zero-dependency mirror script fetching upstream `en/**/*.md` strictly into gitignored `.cache/obsidian-help/` (upstream has no open-source license; Brulion never commits copied upstream prose).
- **`tests/scripts/tst_obsidian_checklist.py`** — CI check verifying 1:1 page coverage, valid statuses/evidence, count parity, cited repository path existence, zero stale Qt/133-RPC claims, and untracked `.cache/`.

## 1. Parity Summary (Pinned `en/` Vault: 186 Pages)

| Status | Count | Share |
| --- | ---: | ---: |
| `implemented` | 106 | 57.0% |
| `partial` | 27 | 14.5% |
| `missing` | 15 | 8.1% |
| `n/a` | 38 | 20.4% |
| **Total** | **186** | **100.0%** |

| Topic Folder | Total | `implemented` | `partial` | `missing` | `n/a` |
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

*(Note: counts above total 186 — run `python3 tests/scripts/tst_obsidian_checklist.py` to confirm exact parity with `docs/obsidian-help-index.json` and `docs/OBSIDIAN-CHECKLIST.md`.)*

## 2. Lossless Vault Import, Direct Open & Round-Trip Export

| Artifact | Direct Open (`.obsidian/`) | Import into Brulion | `obsidian-zip` Export |
| --- | --- | --- | --- |
| Markdown notes (`.md`), YAML frontmatter, wikilinks, embeds, callouts, footnotes, math, tasks | Preserved in place | Rewritten safely under target folder | Restored with relative links |
| JSON Canvas 1.0 (`.canvas`) — text, file, link, group nodes, edges, sides, ends, `styleAttributes`, unknown fields | Preserved losslessly | Kept in place; internal `file` node paths rewritten via `rust/crates/brulion-canvas/` | Included intact |
| Obsidian Bases (`.base`) — views, formulas, filters, summaries, maps | Evaluated natively (`rust/crates/brulion-views/`) | Kept in place; folder/path references rewritten | Included intact |
| Excalidraw (`.excalidraw`, `.excalidraw.md`) | Opened & importable to SVG | Kept in place without wrapping or data loss | Included intact |
| `.obsidian/app.json`, `daily-notes.json`, `templates.json`, `core-plugins.json` | Read-only fallback via `rust/crates/brulion-vault/src/obsidian.rs` | Imported into `.brulion/` settings | Restored to `.obsidian/` |
| `.obsidian/types.json`, `bookmarks.json`, `graph.json`, `hotkeys.json`, `workspaces.json`, `zk-prefixer.json`, `appearance.json` | Read directly as fallback (`rust/crates/brulion-app-shell/src/obsidian_features.rs`) | Imported to `.brulion/*.json` | Restored to `.obsidian/` |
| `.obsidian/snippets/*.css` | Loaded live in shell | Imported to `.brulion/snippets/*.css` | Restored to `.obsidian/snippets/` |
| File moves & renames (`RelocationPlan`) | Updates `.md`, `.canvas`, and `.base` | Updates `.md`, `.canvas`, and `.base` | Consistent references |

> **Honest note on `.obsidian/community-plugins.json`:** Brulion does **not** load Obsidian JavaScript community plugins or read `.obsidian/community-plugins.json`. Brulion runs its own pure-WebAssembly Plugin Kernel (`rust/crates/brulion-wasm-plugins/`, ABI v2, Blood/Rust guests) over language-neutral host contracts (`rust/crates/brulion-extensions/`) with explicit per-device approval and Restricted Mode (`docs/PLUGIN-KERNEL.md`, `docs/THREAT_MODEL.md`). Legacy Luau scripting was retired in `v0.60.0`.

## 3. Obsidian Flavored Markdown (OFM) & Rich Blocks

- **Links & Embeds:** `[[Page]]`, `[[Folder/Page]]` (clickable path parts), `[[Page|Alias]]`, `[[Page#Heading]]`, `[[Page#Parent#Heading]]`, `[[Page#^block]]`, `![[Note]]`, `![[Image.png|300]]`, `![[Image.png|300x200]]`, `![[Doc.pdf#page=3]]`, audio/video embeds (`#t=`), interactive image lightbox.
- **Syntax & Callouts:** All Obsidian callout families with foldable `+`/`-` states and nested callouts, `==highlights==` + 6-color `<mark class="hltr-*">` swatches, `%%comments%%`, `[^id]` & `^[inline]` footnotes, GFM tables, per-note `cssclasses`.
- **Math & Diagrams:** LaTeX math (`$...$` and `$$...$$`) via pure React + KaTeX CSS (`web/src/shell/MathRenderer.tsx`, zero `dangerouslySetInnerHTML`), plus pure-Rust Mermaid rendering (`rust/crates/brulion-diagram/src/extended.rs`) covering flowchart, sequence, class, state, ER, Gantt, pie, mindmap, timeline, gitGraph, quadrantChart, journey, and kanban diagrams.
- **Web Embeds:** Deliberately blocks arbitrary raw `<iframe>` / `<script>` tags in untrusted note content (`docs/THREAT_MODEL.md`, Boundary 1); provides offline-first cards with opt-in sandboxed players for X posts (`xembed.rs`), YouTube (`youtubeembed.rs`), Vimeo/Spotify/SoundCloud/Loom (`mediaembed.rs`), and Bluesky/Reddit/CodePen/Figma (`socialembed.rs`), plus opt-in OpenGraph link preview cards and offline link archiving.

## 4. Core Plugins, Views & Workspace Parity

- **Bases (`.base`)**: Dedicated `Bases` view (`web/src/views/BasesView.tsx`) and inline `` ```base `` / `![[File.base#View]]` blocks supporting **Table** (sorting, summaries, inline cell editing, byte-preserving YAML updates), **Kanban Board**, **Cards/Gallery**, **List**, **Calendar**, **Map** (`rust/crates/brulion-views/src/map.rs`, `web/src/views/BasesMapView.tsx`), and live YAML editing.
- **JSON Canvas 1.0**: Multi-canvas selector, Text/File/Link/Group cards, resize handles, edge creation/labeling/deletion, card colors, snap-to-grid, portal cards, lossless merge, and SVG export (`web/src/views/CanvasView.tsx`, `rust/crates/brulion-canvas/`).
- **Properties & All Properties**: Typed YAML properties (`text`, `number`, `checkbox`, `date`, `datetime`, `list`, `tags`, `aliases`) persisted with `.brulion/types.json`, plus vault-wide management (`web/src/shell/PropertiesModal.tsx`, `web/src/shell/TypedPropertyRow.tsx`).
- **Search Operators**: Full Obsidian search syntax (`path:`, `file:`, `tag:`, `line:`, `block:`, `section:`, `task:`, `task-todo:`, `task-done:`, `[prop:val]`, `/regex/`, `"phrase"`, `OR`, `-NOT`), Match Case, Regex, Sort, Explain Search, saved searches, semantic search, and In-File/Vault-wide Find & Replace (`web/src/views/SearchView.tsx`).
- **Graph & Local Graph**: Global and Inspector Local Graph with depth control (1–3), incoming/outgoing/tags/attachments/orphans/arrows toggles, persistent Color Groups (`.brulion/graph.json`), force controls, and time-lapse playback (`web/src/views/GraphView.tsx`).
- **Navigation & Workspace**: Hierarchical Bookmarks (`.brulion/bookmarks.json`), upgraded resizable File Explorer (`web/src/shell/PageTree.tsx` with **Files | Bookmarks | Recent** tabs, live inline filter, optional all file types, drag-and-drop moves, folder CRUD `folder.{rename,move,delete}`, and vault-jailed reveal), Quick Switcher (`web/src/shell/QuickSwitcher.tsx`), Pinned Tabs, Stacked Tabs, Split Right / Split Down, Pop-out note windows (`src-tauri/src/notebook_windows.rs`), live Word & Character count in document footer, and Workspaces layout manager.
- **Authoring & Utilities**: Note Composer (`web/src/shell/NoteComposerModal.tsx`), Unique Note Creator, Random Note, Template Insert, Fullscreen Markdown Slides (`web/src/shell/SlidesModal.tsx`), Audio Recorder (`web/src/shell/AudioRecorderModal.tsx`), PDF Viewer Tab (`web/src/views/PdfTabView.tsx`), Web Viewer Tab (`web/src/views/WebViewerView.tsx`), Footnotes & Outgoing links Inspector views (`web/src/shell/Inspector.tsx`), ZIP Backup Restore (`web/src/views/BackupsView.tsx`), and Format Converter.
- **Import / Export**: **19 built-in importers** (`rust/crates/brulion-io/src/importers.rs`) and **11 built-in `brulion-io` exporters** (`rust/crates/brulion-io/src/exporters.rs`, plus 2 shell-registered PDF/Paper HTML exporters = 13 total).
- **Customization & Security**: Live CSS Snippets manager (`.brulion/snippets/` + `.obsidian/snippets/`), Custom Hotkeys editor (`.brulion/hotkeys.json`), Theme pages, Readable Line Length, UI/Editor Zoom, bundled fonts (Inter, Literata, JetBrains Mono), and Restricted Mode confirmation for untrusted vault scripts.

## 5. Ready-to-Triage Parity Gaps (Backlog Candidates)

All items below respect `docs/DECISIONS.md` (File Explorer Variant A — inline filter, resizable sidebar, drag-and-drop moves, non-Markdown toggle, and `folder.{rename,move,delete}` — shipped in `v0.59.0`):

- **Editor Editing Parity (`missing` / `partial`, P3):** multi-cursor editing in Source mode / Block outliner; collapsible heading/code-block folding in Document/Source mode.
- **Selective Sync Toggles (`partial`, P2/P3):** per-folder and per-file-type (images, audio, video, PDF, unsupported) selective sync toggles inside WebDAV/Folder sync (complementing existing `.stignore` generation).
- **Standalone Headless Sync CLI (`partial`, P3):** general-purpose `brulion-cli sync` subcommand matching `ob sync` (beyond existing `brulion-cli acp serve --nextcloud`).
- **Static Publish SEO & Permalinks (`missing`, P3):** frontmatter `permalink:` overrides, `sitemap.xml`/`robots.txt`/canonical URLs, OpenGraph & Twitter Card meta tags, and custom `publish.css` / navigation order in `rust/crates/brulion-io/src/exporthtml.rs` and `rust/crates/brulion-publish/src/site.rs`.
- **Web Clipper Template Power Features (`missing` / `partial`, P3):** piped filter chains, `{% if %}`/`{% for %}` logic tags, `{{selector:...}}`/`{{meta:...}}`/`{{schema:...}}` variables, per-URL auto-trigger rules, in-tab Reader view, interactive Highlighter overlay, and optional LLM Interpreter inside `clipper/` & `rust/crates/brulion-clipper/`.
- **Additional Importers (`missing` / `partial`, P3):** Apple Journal, Craft, Samsung Notes (`.sdocx`), Tomboy/Gnote, standalone `.textbundle`/`.textpack` importer entry, and Importer templates in `rust/crates/brulion-io/`.
- **Cross-cutting UX (`partial`, P3):** one-click disposable Sandbox Vault, `obsidian://` URI compatibility alias, and Windows NTFS junction regression tests.
- **Apple Platforms (`missing`, tracked separately):** iOS/iPadOS is not shipped on Tauri/web; the native SwiftUI shell lives under `blood/native-shells/apple-swiftui/` per `docs/DECISIONS.md`.

## 6. RPC Contract Summary

All backend capabilities live in the shared pure-Rust `brulion-app-shell` crate (**243 JSON-RPC methods** in `rust/crates/brulion-app-shell/src/methods.rs`, **21 navigation destinations** in `DestinationKind` in `rust/crates/brulion-app-shell/src/protocol/core.rs`) and work identically across Desktop Tauri (`src-tauri/`), Android, and Browser WASM (`src-wasm/`).
