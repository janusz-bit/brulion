# Obsidian Lossless Compatibility & Feature Parity

Brulion supports opening Obsidian vaults directly in place, importing Obsidian vaults losslessly into an existing Brulion notebook, and exporting back to Obsidian-compatible ZIP archives (`obsidian-zip`) without losing structure, configuration, or formatting.

## 1. Lossless Vault Import, Direct Open & Round-Trip Export

| Artifact | Direct Open (`.obsidian/`) | Import into Brulion | `obsidian-zip` Export |
| --- | --- | --- | --- |
| Markdown notes (`.md`), YAML frontmatter, wikilinks, embeds, callouts, footnotes, math, tasks | Preserved in place | Rewritten safely under target folder | Restored with relative links |
| JSON Canvas 1.0 (`.canvas`) — text, file, link, group nodes, edges, sides, ends, `styleAttributes`, unknown fields | Preserved losslessly | Kept in place; internal `file` node paths rewritten via `brulion_canvas::rewrite_canvas` | Included intact |
| Obsidian Bases (`.base`) — views, formulas, filters, summaries | Evaluated natively (`brulion-views`) | Kept in place; `file.inFolder`, `file.folder`, `file.path` rewritten | Included intact |
| Excalidraw (`.excalidraw`, `.excalidraw.md`) | Opened & importable to SVG | Kept in place without wrapping or data loss | Included intact |
| `.obsidian/app.json`, `daily-notes.json`, `templates.json`, `community-plugins.json` | Adopted via `brulion-vault` | Imported to `.brulion/obsidian-compat.json` | Restored to `.obsidian/` |
| `.obsidian/types.json`, `bookmarks.json`, `graph.json`, `hotkeys.json`, `workspaces.json`, `zk-prefixer.json`, `appearance.json` | Read directly as fallback | Imported to `.brulion/*.json` | Restored to `.obsidian/` |
| `.obsidian/snippets/*.css` | Loaded live in shell | Imported to `.brulion/snippets/*.css` | Restored to `.obsidian/snippets/` |
| File moves & renames (`RelocationPlan`) | Updates `.md`, `.canvas`, and `.base` | Updates `.md`, `.canvas`, and `.base` | Consistent references |

## 2. Obsidian Flavored Markdown (OFM) & Rich Blocks

- **Links & Embeds:** `[[Page]]`, `[[Page|Alias]]`, `[[Page#Heading]]`, `[[Page#^block]]`, `![[Note]]`, `![[Image.png|300]]`, `![[Image.png|300x200]]`, `![[Doc.pdf#page=3]]`, audio/video embeds (`#t=`), interactive image lightbox.
- **Syntax & Callouts:** All 13 Obsidian callout families (`note`, `abstract`, `info`, `todo`, `tip`, `success`, `question`, `warning`, `failure`, `danger`, `bug`, `example`, `quote`) with foldable `+`/`-` states (`<details>`), nested callouts, `==highlights==` + 6-color `<mark class="hltr-*">` swatches, `%%comments%%`, `[^id]` & `^[inline]` footnotes, GFM tables, per-note `cssclasses`.
- **Math & Diagrams:** LaTeX math (`$...$` and `$$...$$`) via pure React + KaTeX CSS (zero `dangerouslySetInnerHTML`), plus pure-Rust Mermaid rendering covering flowcharts, sequence, class, state, ER, Gantt, pie, mindmap, timeline, gitGraph, quadrantChart, journey, kanban, sankey, and requirement diagrams (`brulion-diagram`).

## 3. Core Plugins, Views & Workspace Parity

- **Bases (`.base`)**: Dedicated `Bases` view and inline `` ```base `` / `![[File.base#View]]` blocks supporting Table (sorting, summaries, inline cell editing), Kanban Board (moving cards across columns), Cards/Gallery, List, Calendar, and live YAML editing.
- **JSON Canvas 1.0**: Multi-canvas selector, Text/File/Link/Group cards, drag & corner resize handles, interactive edge creation/labeling/deletion, 6 Obsidian card colors, snap-to-grid, and SVG export.
- **Properties & All Properties**: Typed YAML properties (`text`, `number`, `checkbox`, `date`, `datetime`, `list`, `tags`, `aliases`) persisted with `.brulion/types.json`, plus vault-wide All Properties modal (change type, rename, or delete keys across the vault).
- **Search Operators**: Full Obsidian search syntax (`path:`, `file:`, `tag:`, `line:`, `block:`, `section:`, `task:`, `task-todo:`, `task-done:`, `[prop:val]`, `/regex/`, `"phrase"`, `OR`, `-NOT`), Match Case, Regex, Sort, Explain Search, plus In-File Find & Replace (`Ctrl+F` / `Ctrl+H`).
- **Graph & Local Graph**: Global and Inspector Local Graph with depth control (1–3), incoming/outgoing toggles, Tags/Attachments/Orphans/Arrows toggles, persistent Color Groups (`.brulion/graph.json`), force physics relaxation, and mtime Time-lapse playback.
- **Navigation & Workspace**: Hierarchical Bookmarks (`.brulion/bookmarks.json`), File Explorer sort/collapse-all/nested folder indentation, Quick Switcher with create-on-Enter + new-tab (`Ctrl+Enter`) + split (`Ctrl+Alt+Enter`), Pinned Tabs, Stacked Tabs, Split Right / Split Down, live Word & Character count in Status Bar, Workspaces layout manager.
- **Authoring & Utilities**: Note Composer (Merge & Extract with automatic link updates), Unique Note Creator (Zettelkasten timestamps), Random Note, Template Insert into current note (`{{title}}`, `{{date}}`, `{{time}}`), Fullscreen Markdown Slides, Audio Recorder (`MediaRecorder` → vault attachment), Visual GFM Table Editor, PDF Viewer Tab (`#page=N`), Web Viewer Tab with Vault Clipper, Print/PDF stylesheet, ZIP Backup Restore, and Format Converter (YAML legacy normalization & Markdown ↔ Wikilink conversion).
- **Customization & Security**: Live CSS Snippets manager (`.brulion/snippets/` + `.obsidian/snippets/`), Custom Hotkeys editor (`.brulion/hotkeys.json`), Readable Line Length, Strict Line Breaks, UI/Editor Zoom, Custom Fonts, and Restricted Mode confirmation for untrusted vault scripts.

## 4. RPC Contract Summary

All backend capabilities live in the shared pure-Rust `brulion-app-shell` crate (133 JSON-RPC methods, 19 navigation destinations) and work identically across Desktop Tauri (`src-tauri`), Android, and Browser WASM (`src-wasm`).
