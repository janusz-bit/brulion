# Brulion Markdown dialect (developer spec)

Brulion stores every note as a plain UTF-8 `.md` file. The dialect is CommonMark + GFM
plus a small set of extensions chosen to be **compatible with Obsidian (incl. the Tasks
plugin) and readable by Logseq**. Anything Brulion writes must stay readable as plain
Markdown in any other editor.

This file is the single source of truth for parsers, renderers, importers and exporters.
Contributors: a change of what `markdown::parseNote()` returns for any input needs a bump of
`markdown::ParserVersion` (`src/core/markdown/parse.h`) — devices keep parsed notes in their index
cache (docs/ARCHITECTURE.md); `tst_markdown_model`'s golden digest fails until you do.

---

## 1. Vault layout

```
<vault>/
  journals/2026-10-14.md     daily notes (folder + file-name format configurable)
  journals/2026-W45.md       weekly notes (ISO week; own folder, format, template)
  journals/2026-11.md        monthly notes (likewise)
  <any>/<folders>/Page.md    pages; folders act as namespaces ("Projekty/Dom")
  <any>/Secret.mdenc         a page encrypted with a password (§11 "Encrypted text")
  assets/                    attachments (images, pdf, ...)
  templates/                 templates (journal.md / weekly.md / monthly.md = templates for new
                             daily / weekly / monthly notes)
  .brulion/config.json       vault settings shared between devices (synced, backed up)
  .brulion/dictionary.txt    notebook personal spell-check dictionary (synced, backed up)
  .brulion/comments/         a shared notebook's comments, one file each (§4 "Comments"; synced, backed up)
  .trash/                    deleted files (restorable)
```

* **Page title** = file base name without `.md` (`Projekty/Dom.md` → title `Dom`,
  full name `Projekty/Dom`). Frontmatter `aliases:` adds extra link names.
* **Letter case**: names that differ only in case (`dom.md` / `Dom.md`, `projekty/` /
  `Projekty/`) are one page / folder — on case-insensitive storage (Android shared storage, FAT,
  macOS) they are one file, and links do not tell them apart. Brulion never creates such a twin:
  a new page with that name opens the existing one, a rename to it is refused, an imported page
  gets ` 2`, and new files go into the folder as it is spelled.
* **Length**: a page or folder Brulion names (a new page, a rename, a new folder) gets at most
  180 characters and 200 bytes of UTF-8 — a longer title is cut at a whole character: file
  systems take 255 bytes a name, and the rest is room for `.md`, the ` 2` of a taken name and a
  sync conflict's marker (180 Polish or Cyrillic letters would be 360 bytes, CJK ones 540).
* **Folders** are created with their names sanitised like page titles (`a:b?` → `a b`, per
  segment) and as the vault spells existing ones (`projekty/Nowy` goes into `Projekty/`) —
  "New folder", and a folder typed where something is moved or created (brulion-cli's
  `page move`, `folder move`, `--folder`; `brulion://new?folder=`); a folder that is there is
  used as it is named, and one a setting names (`newPagesFolder` …) is made as the setting spells
  it; a name
  the vault would hide — a leading `.` or one of the ignored folders below (`logseq`,
  `node_modules`, …), also once sanitised (`logseq?`) — is refused ("A folder named “…” would be
  hidden"). Nothing is ever moved into an ignored folder.
* **Moving and renaming** (pages — daily notes too: they are files —, attachments, folders —
  "Move to…", drag and drop, a `/` in
  a name typed in the Rename dialog is a path from the vault root; in a page title edited in place
  it is sanitised like the other characters a file name cannot have, `TCP/IP` → `TCP IP.md`):
  refused onto a name that exists (also in another letter case) and into the item itself, and a
  folder name the vault would hide (also once sanitised: `logseq?`); every link and tag keeps its
  target (§2 "Rewriting on rename and move"). Renaming or moving a special folder of
  `.brulion/config.json` (`journalsFolder`, `templatesFolder`, `attachmentsFolder`,
  `newPagesFolder`, `weeklyFolder`, `monthlyFolder`), a folder holding one, or the
  `journalTemplate` / `weeklyTemplate` / `monthlyTemplate` file updates those keys in the same
  operation.
* Device-local state (sync bookkeeping, merge bases, history snapshots, caches) is **never**
  stored inside the vault — it lives in the app data directory on the device (`QStandardPaths::AppDataLocation`). This keeps Syncthing /
  Nextcloud from syncing machine-specific data.
* Ignored when indexing: `.brulion/`, `.brulion-backups/` (the app's own backup archives: no
  files of the notebook, so a backup never holds the backups before it and they are neither
  listed as attachments nor synced), `.trash/`, `.git/`, `.obsidian/`, `logseq/`,
  `.stfolder`, `.stversions/`, `node_modules/`, temp files (`~syncthing~*.tmp`,
  `.syncthing.*.tmp`, `.~lock.*#`, `*.part`). Syncthing conflict copies
  (`Name.sync-conflict-20261014-101010-ABCDEF.md`) are **not** indexed as pages but are
  surfaced in the Sync Center as conflicts to merge (conflict copies of drawings,
  `Rysunek.sync-conflict-….svg`, element by element: §2 "Two versions"). So are the conflict
  copies of the notebook's settings (`.brulion/config.conflict-<device>-<stamp>.json`,
  `.brulion/config.sync-conflict-….json`: kept on the device — never synced, backed up or
  published — until resolved; "both" merges them key by key and is refused when one key has two
  values) and of the agents' threads (`.brulion/chats/<id>.conflict-<device>-<stamp>.json`: a
  thread's own file always wins over its copy when the threads are read; "both" keeps every
  message either version has).

### `.brulion/config.json`

(The same keys can live in a note, `Notebook settings.md`, edited like any page — the design and
what is built of it: docs/NOTEBOOK-SETTINGS.md.)

```json
{
  "version": 1,
  "journalsFolder": "journals",
  "journalFileFormat": "yyyy-MM-dd",
  "newPagesFolder": "",
  "attachmentsFolder": "assets",
  "templatesFolder": "templates",
  "journalTemplate": "templates/journal.md",
  "defaultReminderTime": "09:00",
  "weekStartsOn": 1,
  "journalMode": "outline",
  "pageMode": "document",
  "weeklyFolder": "journals",
  "weeklyFileFormat": "yyyy-'W'ww",
  "weeklyTemplate": "templates/weekly.md",
  "monthlyFolder": "journals",
  "monthlyFileFormat": "yyyy-MM",
  "monthlyTemplate": "templates/monthly.md"
}
```
`journalFileFormat` uses Qt `QDate` format strings (`yyyy-MM-dd`, `dd.MM.yyyy`, …).
`journalMode` / `pageMode` (`"outline"` | `"document"`) are the note modes of daily notes and of
pages the content does not decide (§4 "Note mode"). Missing keys and invalid values fall back
to these defaults; unknown keys are kept when Brulion saves the file. When the file is missing
and the folder is an Obsidian vault (`.obsidian/`), `journalsFolder`, `journalFileFormat`
(converted from moment.js), `journalTemplate`, `templatesFolder` and `attachmentsFolder` default
to Obsidian's settings (`daily-notes.json`, `templates.json`, `app.json`; docs/IMPORT.md "Obsidian folder without importing") — in memory, until the settings are saved. `weeklyFolder` /
`monthlyFolder` missing from the file follow `journalsFolder` (also one taken from Obsidian).

A daily note encrypted as a whole (`journals/2026-10-14.mdenc`, §11 "Encrypted text") is that day's
note: what is added to the day is never written in plain text into it or beside it (docs/TAURI.md "A
day whose page is encrypted", which also names what still makes a plain page of that name). When a
day has a plain file too, the plain one is the day's.

`flashcards` (Settings → Extensions → Flashcards; §15 "Settings of the cards"): the Spaced Repetition
plugin's card settings and the tags of decks, kept in the notebook so that every device reads the
cards alike — `{"tags": ["flashcards", "fiszki"], "singleLineSeparator": "::",
"singleLineReversedSeparator": ":::", "multilineSeparator": "?", "multilineReversedSeparator": "??",
"multilineEndMarker": "", "clozeHighlights": true, "clozeBold": false, "clozeCurly": false,
"foldersAsDecks": false, "reviewTags": ["review"]}`. Only the values that differ from these (the plugin's defaults) are
written, the object is missing from a notebook that never changed one, and keys this version does
not know stay. A separator is a text of at most 40 characters without a line break (the two
multi-line ones and the end marker are trimmed; an empty one is switched off, for the end marker
"none"); `tags` is a list (or a text "a, b") that without any falls back to the tags set on the
device (Settings of the device, "flashcards/tags"); `reviewTags`, the tags of the notes reviewed as
a whole (§15 "Notes to review"), is a list or a text the same way and without any is `review`. An invalid value is a warning and its default.

`themePage` (Settings → Appearance → Themes; §13 "Theme pages"): the notebook's theme page, its path
from the notebook's root (`"Motywy/Sepia.md"`) — written only while one is picked; a page renamed or
moved in the app takes the setting along. A device may keep its own instead (docs/UI.md "Look &
feel"). A path that is no Markdown file, or one in a hidden folder, is a warning and none.

`agentHosts` (written by the desktop app while it shares its AI agents in a tailnet, docs/CLI.md
"A phone finds the computer"): `[{"url": "http://nixos.tail1ea20e.ts.net:8790", "host": "nixos",
"agents": [{"id": "claude", "name": "Claude Code"}]}]` — where a computer of the user's offers its
agents to the notebook's other devices, which list them in Settings → AI agents. Never a secret
(no token, code or command). Read defensively (`acp/hostoffer.h`): only an http(s) address of a
tailnet, at most 8 computers and 16 agents each, names cut to one line of 80 characters; nothing
pairs by itself.

### Weekly and monthly notes

Periodic pages next to the daily ones (`src/core/periodic/periodic.h`, creating them:
`notebook/periodicnotes.h`): one note per **ISO week** and one per **month**, each with its own
folder, file name format and template. They are ordinary pages (the page's note mode rules,
`pageMode` by default), not journal pages: the journal stream, `journalDate` and `date:` queries
do not list them; cleaning up never proposes them or their templates.

* **ISO weeks**: Monday to Sunday; week 1 holds the year's first Thursday, so the week-year can
  differ from the calendar year at both ends — 2027-01-01 is in `2026-W53`, 2024-12-30 in
  `2025-W01`; a year has 52 or 53 weeks (53 when it starts on a Thursday, or a leap year on a
  Wednesday). `weekStartsOn` does not change them (the calendar's week numbers name the ISO week of
  each row's middle day).
* **`weeklyFileFormat`** (default `yyyy-'W'ww` → `2026-W45`, Obsidian Periodic Notes' ISO
  `GGGG-[W]WW`): Brulion's own small format, as Qt has no week tokens — `yyyy` the ISO week-year,
  `yy` its last two digits, `ww` the week with a leading zero, `w` without, text in single quotes
  literal (`''` a quote), other non-letters literal, `/` a subfolder (`yyyy/'W'ww` →
  `2026/W45.md`). A letter outside quotes that is no token, no year or no week, an unclosed quote,
  a name that would hide itself (`.`) or leave the folder: unusable (a warning; the default is used).
* **`monthlyFileFormat`** (default `yyyy-MM` → `2026-11`): a Qt `QDate` format of the month's 1st
  that names the month alone — no day (`yyyy-MM-dd` is refused: it would name a daily note). Month
  names are written in English (`MMMM yyyy` → `November 2026`) and read in English or Polish, also
  in the nominative (`listopad 2026`, `listopada 2026`).
* **Reading names back**: a Markdown file inside the period's folder (letter case aside, not in a
  subfolder unless the format has one) whose name formats back to itself, letter case aside —
  `2026-W54`, `2027-W53` (2027 has 52 weeks), `2026-W5` with `ww`, `2026-13` are no periodic notes.
  An existing note under another spelling of the folder (`Journals/`) is used, never a second one.
* **Creating**: opening a week or month never writes; the editor creates the note with its first
  change from `weeklyTemplate` / `monthlyTemplate` (§12: `{{date}}` the period's first day,
  `{{end}}` its last), like a day without a note. `brulion-cli week append` / `month append`
  create it from the template too.
* **Phrases** (`periodic::parsePeriodPhrase`, the command line, the app): "ten tydzień",
  "przyszły / następny tydzień", "zeszły / poprzedni tydzień", "w przyszłym miesiącu", "this week",
  "next month", "last week"; `2026-W45`, `W45`, `tydzień 45 [2026]`, `week 45`; `2026-11`,
  `11.2026`, `listopad [2026]`, `Nov 2026`; the vault's own file name; else any date the natural
  date parser (§8) reads as a whole — its week or month ("jutro", "15 października", "za 2 tygodnie").

---

## 2. Links and references

| Syntax | Meaning |
|---|---|
| `[[Page]]` | link to page |
| `[[Folder/Page]]` | link to a page in a folder; each path part is a link of its own (below, "Path parts") |
| `[[Page\|Alias]]` | link with display text |
| `[[Page#Heading]]` | link to heading |
| `[[Page#Parent#Heading]]` | Obsidian heading path: the heading under that parent (below) |
| `[[Page#^abc123]]` | link to block with id `abc123` in Page |
| `[[#^abc123]]` / `[[#Heading]]` | same-page link |
| `![[Page]]`, `![[Page#Heading]]`, `![[Page#^id]]` | embed (transclusion) |
| `![[photo.png]]`, `![[doc.pdf]]` | attachment embed |
| `![[doc.pdf#page=3]]`, `[[doc.pdf#page=3]]` | a PDF's page: its thumbnail / the PDF viewer at that page (Obsidian) |
| `![[nagranie.m4a]]`, `![[film.mp4#t=83]]`, `[[wykład.mp3#t=1:23]]` | a sound or a video: a player (from that moment) / the player view at that moment (below, "Audio and video") |
| `((abc123))` | Logseq-style block reference — resolves the id **vault-wide** |
| `!((abc123))` | block embed |
| `[text](url)`, `[text](relative/path.md)`, `<https://..>`, bare `https://...` | standard links (http, https, mailto and `brulion://` addresses are clickable — a `brulion://` link is checked as any link to Brulion, docs/UI.md "Automation"; other schemes stay text) |
| `#tag`, `#[[Strona]]`, `#Projekty/Dom` | a tag — also a link to the page it names (§3 "Tags as page links") |

**Link resolution** (`target` → file): 1) exact vault path (with or without `.md`,
case-insensitive); 2) path relative to the linking file's folder; 3) unique base-name
match (case-insensitive, Unicode NFC); if several, the one with the shortest path, then
alphabetical; 4) frontmatter `aliases`. Unresolved links point to a page that will be
created on click (in `newPagesFolder`).

**Path parts** (rendering only; the Markdown and the file never change). Folders
act as namespaces, as in Logseq: in rendered text a wiki link without display text whose target
is a path — `[[Firma/Adam Nowak]]`, `[[Projekty/Dom/Kuchnia]]` — shows each path part as a link of
its own, the parts separated by the `/` as written (spaces kept) in a muted colour; the separator
is no link (a click on it edits the block). The last part (with its `› Heading` / `› block text`)
is the link itself and opens the page as before (`page:` URL). Part *k* of *n* (1 ≤ *k* < *n*)
names the first *k* parts as written (`Projekty/Dom` in `[[Projekty/Dom/Kuchnia]]`) and opens, in
this order (`VaultIndex::resolveLinkPart()`, the same resolver for the part's colour and its click):
1. the page beside the folder that holds the link's own page at that depth — when the whole link
   resolves to a note whose path ends with the link's parts (a path suffix or a relative path:
   `[[Firma/Adam]]` → `Klienci/Firma/Adam.md` gives the folder `Klienci/Firma` and its page
   `Klienci/Firma.md`);
2. the page the prefix names as a link written in that note (path, relative path, title, alias;
   an attachment does not count) — `[[Firma]]`;
3. a folder: the one of step 1, else the prefix from the vault root, else relative to the note's
   folder. A folder counts when a note lies in it or below (an empty folder or one with only
   attachments does not); it opens in **All pages** with its path (the folder browser);
4. nothing yet: a click creates the page as an unresolved `[[prefix]]` would (in `newPagesFolder`),
   and the part has the unresolved colour.

Not split (one link as before): a link with display text (`[[Firma/Adam|Adam]]`), a single name,
a target starting with `/`, `./` or `../`, with a `.` / `..` or an empty or blank part
(`[[A//B]]`, `[[A/ /B]]`), a trailing `/`, a backslash, a URL or a Windows drive, an attachment
(the last part with a real file extension: `[[assets/plan.png]]`; `[[Raporty/2026.10]]` and
`[[Firma/Adam.md]]` split), more than 16 parts, a link shown by another name (a day of the
journal by its date), embeds, Markdown links and tags (`#Projekty/Dom` keeps its sub-tags).
Exports (HTML, Pandoc, the clipboard's HTML) and `brulion-cli` keep one link. In the app a parent
part is a `part:<k>:<target>` URL (`markdown::linkPartUrl()`); copying it ("Copy link") gives
`[[Page]]` by its shortest target, a folder's path with a trailing `/` (what a `path:` query
filter takes: quoted when it is not one token — a space, a comma, a quote —, `"Projekty/Zażółć
gęślą/"`, `«…»` when it holds a `"`) or `[[prefix]]` of a page not written yet.

**Rewriting on rename and move** (`VaultIndex::planRelocation()`): before files move, every link
that the move can affect — wiki links, embeds and Markdown links to the moved files or to files of
the same name, the links of the moved notes themselves — is resolved as it is and as it will be
with the files at their new paths. A link whose file would change is rewritten so that it keeps
naming the same file; only its target changes (`|alias`, `#Heading`, `#^id`, `!` stay):
* a link to a moved file as before: a bare name keeps the bare new name (`[[Old]]` →
  `[[New]]`), a path-qualified link gets the new path (`[[Projekty/Dom]]` → `[[Archiwum/Dom]]`;
  a rename in place keeps the written folder prefix, `[[../b/Old]]` → `[[../b/New]]`), a
  Markdown link the new vault path (`[x](Projekty/Mój%20dom.md)`);
* **Markdown links and pictures** (`[x](…)`, `![x](…)`) whose written path names the file
  exactly — relative to the linking note's folder or from the vault root, read in the order links
  resolve (an explicit `./` / `../` path relative to the note; one starting with `/` from the
  root; any other first from the root, then from the note's folder; in a note at the vault root
  the two readings are one: relative) — keep naming it exactly, as Obsidian, GitHub and any
  Markdown viewer read them, even where Brulion would still find the file by a path suffix or its
  name: a relative path stays relative, also when the linking note itself moves
  (`[x](../Zakupy.md)` in `Projekty/Plan.md` → `[x](../../Zakupy.md)` once Projekty is
  `Archiwum/Projekty`), a vault path stays a vault path (with its leading `/`):
  `[x](Projekty/Remont%20mieszkania.md)` → `[x](Archiwum/Projekty/Remont%20mieszkania.md)` when
  the folder Projekty moves to Archiwum/Projekty. `./` (unless the path climbs with `../`), the
  extension as written (also none), `#fragment`, the title and `<…>` stay, and so does the
  percent-encoding as written (spaces as `%20`, letters beyond ASCII as `%C5%BC` when the link
  had them so, in lower case when it did). A relative path that Brulion would read from the vault
  root as another file gets `./`. Links that named their file otherwise (a path suffix
  `[x](Stare/Dom.md)`, a base name, an alias) and wiki links follow the rules above;
* when that name would reach another file — or a link to a file that did not move would now
  reach a moved one (a page moved to a shallower folder takes `[[Dom]]` over) — the **shortest
  unique path**: `[[Projekty/Dom]]` (the title, then longer path suffixes, then the vault path;
  `VaultIndex::linkTarget()`, also what `[[` completion inserts for a duplicate name);
* tags the same way (they resolve like links at the vault root): `#dom` → `#Projekty/Dom`,
  `#Projekty/Dom` → `#Archiwum/Dom`, `#[[…]]`, `tags::` and frontmatter items in their form.
* the filters of ```` ```query ```` blocks (§10) that name a moved file or a renamed tag, in every
  note (`findQueryNames()` / `retargetQueryNames()`: any spelling of the key, negated, each value
  of a comma list, never in comments, phrases or outside the fence): `tag:` / `#tag` exactly that
  tag as tags are (sub-tags stay); `ref:` / `[[…]]` like a link written in the query's note;
  `page:` (no `*`, not `this`) when it would no longer match exactly the page it matched (it
  matches a title, alias, path or link target): a value naming the moved page is written as a
  link to it would be or, when another page answers to that name too, as the shortest form naming
  only the moved page (the title, longer path suffixes, the path without, then with `.md`:
  `page:Dom` → `page:Mieszkanie.md` when Dom.md becomes Mieszkanie.md next to
  Archiwum/Mieszkanie.md), and a value naming a page that stays is qualified the same way when a
  moved page would answer to it too (`page:Mieszkanie` → `page:Archiwum/Mieszkanie`); a value that
  matched several pages (two pages titled Dom) or none stays as written; `path:` (no
  `*`) when every file it matched moved by one folder change (`path:Projekty/` →
  `path:Archiwum/Projekty/`; a prefix that also matches a file that stays is left, and so is one
  whose new prefix would match other files too — a page moved into a folder with other pages
  keeps `path:Skrzynka/`). The new value
  keeps the written form (`[[…]]`, quotes) or goes into `[[…]]` when it holds a blank or a comma
  (`tag:[[Mój dom]]`). They count as links (`ref:`, `page:`, `path:`) and tags (`tag:`) in the
  rename and move dialogs.
Links that were unresolved stay so. Each rewritten note is written once (one history step).
Attachments inside a moved folder are covered too (`![[Projekty/plan.png]]`,
`![](Projekty/plan.png)`). A note that is not UTF-8 (a file an old editor saved as windows-1250, a
broken byte) is never rewritten — its text is read with U+FFFD for every byte of a broken
character, and writing that back would lose them: the move happens, every other note follows, and
that note keeps every byte, links as written (`Relocation::not_utf8`; the previews do not count
it).

**Pictures:** an attachment whose extension is `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.svg`,
`.bmp`, `.avif` or `.ico` (any case; `paths::pictureExtensions()`, the one list the editor, the
picture view, the file dialog and the HTML export share) is embedded as a picture; any other
attachment as a file. Whether the app can draw it depends on the device's image decoders (WebP
and AVIF are often missing): the picture view then names the format instead of a load error.

**PDFs:** an attachment named `.pdf` (any case; `paths::isPdfPath`) is embedded as the thumbnail of
its first page — `![[wykład.pdf#page=3]]` (Obsidian's syntax; also `![](assets/wyk%C5%82ad.pdf#page=3)`)
the third page's; `#height=400` (Obsidian's embed height) and other `key=value` pairs, joined with
`&`, are accepted and ignored; a page that is no number, 0 or beyond the end shows page 1
(`markdown::pdfFragmentPage`). A click on it, or a link `[[wykład.pdf]]` / `[[wykład.pdf#page=3]]`,
opens the PDF viewer at that page (docs/UI.md "PDF viewer"); where no PDF renderer is built in (the
browser) the PDF opens in a new browser tab. PDFs are ordinary attachments otherwise: moves and
renames rewrite their links like any other file's. A drawing made on a page of a PDF ("Draw on this
page") is embedded as a block of its own right after the block embedding the PDF.

**Audio and video:** an attachment named `.mp3`, `.wav`, `.m4a`, `.ogg`, `.3gp`, `.flac`, `.opus`,
`.oga`, `.aac` or `.weba` is a sound, `.mp4`, `.webm`, `.ogv`, `.mov`, `.mkv` or `.m4v` a video
(any case; Obsidian's audio and video formats and a few more — `paths::isAudioPath`,
`isVideoPath`, the one list the editor, the player view and the HTML export share; `.webm` is a
video, as in Obsidian, and a video without a picture shows as a sound). Embedded — `![[Nagranie
2026-11-20 18.30.m4a]]`, `![](assets/film.mp4)` — it is a player in the block (docs/UI.md "Audio
and video"); a link `[[wykład.mp3]]` and a click on the file open it in the player view, never as
text. **Time fragments** (W3C Media Fragments URI 1.0's `t`, as browsers and Obsidian's media
plugins read them; `media::parseTimeFragment`): `#t=83` or `#t=83.5` (seconds), `#t=1:23`,
`#t=01:02:03.5` (`[hh:]mm:ss`, minutes and seconds below 60 after a colon), `#t=npt:83`, a span
`#t=10,20` or `#t=,20`, and YouTube's `#t=1m23s`, `#t=90s`; other `&` pairs are ignored, the last
valid `t=` counts, a span whose end is not after its start, SMPTE or clock times, more than 24 hours
are no time. An embed with a fragment starts there and, with an end, pauses at the end; a link
opens the player view there. "Copy link to 1:23" in a player's menu writes `[[name#t=83]]` (whole
seconds — every player reads them). Like PDFs, they are ordinary attachments otherwise: moves and
renames rewrite their links.

**Voice notes and transcripts:** a voice note recorded in the app is an ordinary attachment named
`Recording <yyyy-MM-dd HH.mm>.<ext>` — in a Polish UI `Nagranie <yyyy-MM-dd HH.mm>.<ext>`, a free
name `… 2.m4a` when taken (`media::recordingName`) — in `attachmentsFolder`, AAC in MPEG-4 (`.m4a`)
where the device encodes it, else Opus in Ogg (`.ogg`), else 16-bit WAV (`.wav`), embedded at the
caret (or in a new block at the end of today's journal). Its transcript (speech recognition on the
device: docs/UI.md "Voice notes") is plain note text right under the block that embeds the
recording (`media::placeTranscript`): a list item's first child (one level deeper, before its other
children), after a paragraph a paragraph of its own; the note's indentation and line endings kept.
It is what Whisper heard, its segments joined into sentences, its notes for no speech left out
(`[BLANK_AUDIO]`, `(music)`, subtitle credits), with Markdown at the start of each paragraph escaped
(`\#`, `\-`, `1\.`) and `[[`, `((`, `{{` and `#` before a letter escaped inside: a word heard is
never a link, an embed, a template or a tag. A short recording is one paragraph of text, as
before. A longer one is paragraphs of whole sentences (`media::transcriptParagraphs`: a new one
after a pause of 2 s or once one is 30 s or 600 characters long; a run without punctuation cut at
60 s), each starting with a **moment link** to where it starts in the recording, written the way
the embed above names it (`media::momentLink`): under `![[Nagranie 2026-11-20 18.30.m4a]]`

```markdown
- ![[Nagranie 2026-11-20 18.30.m4a]]
    - [[Nagranie 2026-11-20 18.30.m4a#t=0|0:00]] Dzień dobry. Dzisiaj opowiem o tym, jak działa…
    - [[Nagranie 2026-11-20 18.30.m4a#t=34|0:34]] Zdania łączone są w akapity…
```

and under `![](assets/Nagranie%201.m4a)` `[0:34](assets/Nagranie%201.m4a#t=34)` — whole seconds
(every player reads them), the first `#t=0`, hours from a recording of an hour on (`1:02:03`).
They are ordinary links with a time fragment (above), which any Markdown app follows; in Brulion a
click on one plays the embed on that page from there. Transcripts written before (one paragraph,
no links) stay as they are.

**Drawings:** a drawing is an ordinary SVG attachment, embedded like any picture
(`![[Drawing 2026-10-27 14.32.svg]]`; "/Drawing" creates `Drawing <yyyy-MM-dd HH.mm>.svg` — in a
Polish UI `Rysunek <yyyy-MM-dd HH.mm>.svg` — in `attachmentsFolder`, a free name `… 2.svg` when taken), that carries its editable data inside: an
**Excalidraw scene embedded the way excalidraw.com's "Export → SVG → Embed scene" writes it** (core
module `drawing`, `drawing/excalidraw.h`):

```
<svg version="1.1" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 W H" width="W" height="H">
<!-- svg-source:excalidraw -->
<metadata><!-- payload-type:application/vnd.excalidraw+json --><!-- payload-version:2 --><!-- payload-start -->BASE64<!-- payload-end --></metadata>
<style>@media (prefers-color-scheme: dark){.p{fill:#121212}.r{stroke:#323a45}.k0{fill:#caced8}.h0{fill-opacity:0.5}}</style>
<rect … fill="#ffffff" class="p"/> <path …lines or grid… class="r"/> <path d="…" fill="#1f2430" class="k0"/> …
</svg>
```

BASE64 (one line) is base64 of the Latin-1 bytes of `{"version":"1","encoding":"bstring",
"compressed":true,"encoded":"…"}`, whose `encoded` holds the zlib-compressed scene JSON, one
character per byte; the scene is `{"type":"excalidraw","version":2,"source","elements","appState",
"files"}`, every stroke a `freedraw` element (`x`, `y`, `points` relative to them, `pressures`,
`simulatePressure`, `strokeColor`, `strokeWidth`, `opacity`; a highlighter stroke has
`customData.brulionTool: "highlighter"`), shapes, lines, arrows, text and pictures Excalidraw's
`rectangle`, `ellipse`, `diamond`, `line`, `arrow`, `text` and `image` elements (below), the paper
`appState.viewBackgroundColor`, the pattern
`appState.brulionBackground` (`lines`, `grid`; none: plain — Excalidraw ignores it) and the light
or dark paper `appState.brulionTheme` (`light`, `dark`; none: as the app's theme, the default —
Excalidraw ignores it too, its own `appState.theme` is never exported). The picture
covers the elements plus a 16 px margin at one scene unit a pixel (an empty drawing: 320 × 180), on
the paper — freehand lines as filled outlines (perfect-freehand's, as Excalidraw draws them),
shapes, lines and arrows as paths, text as `<text>` (one per line, `xml:space="preserve"`, the
text escaped), pictures as `<image>` (only base64 PNG, JPEG, GIF, WebP and SVG data URLs from the
scene's `files`; anything else a grey placeholder), rotated ones in `<g transform="rotate(…)">`:
every program shows the file as a picture (Obsidian, Logseq, browsers, file managers),
excalidraw.com opens it as a drawing again, Brulion's editor (docs/UI.md "Drawing editor") edits
it. Brulion reads payload versions 1 and 2, compressed or not, and `.excalidraw` JSON. An SVG is a
drawing when its first 4 KB name the payload type (`looksLikeExcalidrawSvg`); one without the scene
is a picture only. The picture may also be another program's: excalidraw.com's own "Embed scene"
export, and an imported Trilium canvas — Trilium's picture of it, byte for byte, with the scene
(and the pictures pasted into the canvas, in its `files`) inserted right after the root's start
tag (`drawing::svgWithScene`); Brulion shows and edits such a drawing as its own and writes its
own picture (`toSvg`) when it saves an edit.

*Elements (Elementy rysunku; `drawing.h` Stroke, `geometry.h`, `edit.h`):* Brulion draws and edits
freehand lines (also rotated or filled), rectangles, ellipses, diamonds, lines (also curved or
closed), arrows (with their heads: arrow, triangle, bar, dot/circle, diamond and their outlines;
elbow arrows too), text (free, and labels of shapes and arrows: `containerId`, the shape's
`boundElements`) and pictures (`image` with its `files` entry; a missing file shows a placeholder,
still movable and deletable; mirrored by its `scale`: `[-1, 1]`, `[1, -1]`, as Excalidraw flips one).
The editor's polygons (triangle, star, heart, cloud…: `drawing::PolygonKind`) are no kind of their
own but closed lines: `type: "line"`, `polygon: true`, `roundness: null`, the last point equal to the
first (Excalidraw's own condition for a polygon), and curved outlines are many short sides, so every
program that reads Excalidraw shows and edits them as drawn. A closed line with roundness curves
through each corner once.

*Labels in polygons (`excalidraw.h` polygonLabelGroup, `edit.h` holdsLabel):*
Excalidraw binds text only to rectangles, ellipses, diamonds and arrows — a text whose `containerId`
names a line, or a line listing a text in its `boundElements`, is turned into that line's bound text
there, which it cannot lay out. So a polygon's label (a closed line of three corners or more) is
stored as a **free text grouped with its polygon**: `containerId: null`, `customData:
{"brulionLabel": true}`, centred (`textAlign: "center"`, `verticalAlign: "middle"`, the polygon's
`angle`), and the innermost group `brulion-label-<polygon id>` shared by the two alone (their other
`groupIds` the same), the polygon's `boundElements` not naming the text:

```json
{"id":"P","type":"line","polygon":true,"groupIds":["brulion-label-P"],"boundElements":null,…}
{"id":"T","type":"text","containerId":null,"groupIds":["brulion-label-P"],
 "customData":{"brulionLabel":true},"text":"Gwiazdka","textAlign":"center",…}
```

excalidraw.com shows the text where Brulion put it and moves, copies and deletes it with the
polygon (a group); Brulion reads such a pair — a marked text and one closed line, alone in their
innermost group — as the polygon and its label (the group is no group in the editor: "Ungroup"
does not see it) and writes it back so; a copy made in excalidraw.com (new ids, a new group) is
recognised too and its group renamed to `brulion-label-<id>`. A marked text in a group of more
elements, or ungrouped, is a free text (the mark is dropped when Brulion next writes it). The label
is wrapped to the polygon's room: the widest band across it, 40 % of its height, between 30 % and
70 % of the way down (a triangle's lower half, a callout's body), less 2 × 5 — centred there; a
label that does not fit stretches the polygon from its top left, as a shape grows. Any other
element — a frame, a magic frame, an embedded web page (`embeddable`, `iframe`), a kind Brulion
does not know, an element with a coordinate farther than 10⁶ scene units from the origin on either
axis (`drawing::CoordinateLimit`) or with broken numbers — is not on the drawing board and stays in
the file as it is. Everything is drawn clean: Excalidraw's `roughness` (hand-drawn look) is kept
in the file but not drawn; hachure, cross-hatch and zigzag fills are drawn as clean parallel lines
(−41°, 4 × the stroke's width apart; cross-hatch also at +49°) — at most 2000 of them a shape
(a bigger one gets them further apart) and 200 000 a drawing (the hatched fills beyond them are
drawn solid: `drawing::MaxHatchLines`, `DrawingHatchLines`), so a small file of huge hatched shapes
never turns into millions of lines; dashed and dotted outlines as
Excalidraw's dash patterns; rounded corners as Excalidraw rounds them. Text is drawn in the app's
fonts — Excalidraw's monospace families (3 Cascadia, 8 Comic Shanns) in the monospace one, all
others in the UI font, at the element's `fontSize` and `lineHeight` — so text from excalidraw.com
may run slightly past its box; Brulion never re-wraps text it did not edit (a text opened in the
editor and closed unchanged stays as it is). In the dark theme
pictures keep their colours.

*Writing elements:* an element Brulion did not change is written back exactly as it was read
(`version` unchanged); a changed one gets `version + 1`, a new `versionNonce` and `updated` (as
Excalidraw does) and its modelled fields written over what was read — fields Brulion does not model
(`customData`, `link`, `frameId`, `seed`, `roughness`, …) stay. New elements are written as
excalidraw.com writes them, with `roughness: 0` (clean in excalidraw.com too): rectangles with
`roundness {type: 3}` (adaptive), other shapes sharp, lines and arrows with `roundness {type: 2}`,
arrows with `endArrowhead: "arrow"`, never bound to shapes (`startBinding`/`endBinding` null), text
in `fontFamily: 2` (Helvetica: sans in both apps) with `lineHeight: 1.15`, labels centred
(`textAlign: "center"`, `verticalAlign: "middle"`, wrapped as Excalidraw wraps them —
getBoundTextMaxWidth: a rectangle's width, an ellipse's `round(width / 2 · √2)`, a diamond's
`round(width / 2)`, less 2 × 5 —, the shape grown to hold them as Excalidraw grows it,
computeContainerDimensionForBoundText),
`groupIds: []`, no `index`. Elements are written in their drawing order; Excalidraw's fractional
`index` values are kept while they still rise in that order, and left out of every element once
Brulion reordered elements (Excalidraw makes new ones when it opens the scene). `files` keeps only
the pictures that image elements use. Moving an element moves its label and the ends of arrows
bound to it (an elbow arrow keeps its right angles; Brulion does not re-route it); deleting one
removes its label and unbinds its arrows; groups (`groupIds`) are selected, copied and reordered
as a whole; locked elements — and the labels of locked shapes — are never selected, moved, erased
or edited. Elements and fields Brulion does
not model are written back as they were; deleted elements are dropped (as Excalidraw's own export
does). That is the scene of an SVG, and of a file in another format than the drawing had. In an
Excalidraw file that is there (below) the board writes only what changed, in the file's own layout
(`brulion-drawing`'s `keep.rs`).
A scene beyond 32 MB (decompressed) or with more than 500 000 JSON arrays and objects (every point
of a stroke is one — some thirty pages of dense handwriting) is not read (`drawing::MaxSceneBytes`,
`MaxSceneContainers`): a small synced file must never inflate into gigabytes; it shows as a drawing
that cannot be read.

*Two versions (Dwie wersje rysunku; `drawing/merge.h`):* a drawing is never merged line by line
(the payload is one line both devices change; glued halves are a broken file). Two versions are
merged element by element, by the element's `id` (one without an id by its content) and `version`
(every editor raises it with each change): against the version both had — the merge base
Nextcloud's sync keeps — elements new on either side are kept (this device's on top), changed ones
take the changed side, erased ones go; with no common version — a conflict copy Syncthing or
Nextcloud left, merged in the sync center ("Merge drawings") — a union: every element of both, the higher `version` of one both have,
the original's order, paper, pattern and theme (elements erased on one device only come back);
an Obsidian plugin file there keeps the original's Markdown around the scene, so a copy whose
notes (frontmatter, the back of the card, links, embedded files, a text entry edited by hand)
would be lost stays next to the merged drawing until the user removes it.
The drawing board merges nothing: a file changed since the board opened it is not replaced, and the
board's work is saved under another name, with the pictures and frames of the version it was made
from (docs/TAURI.md, `drawing.save`).
Nextcloud keeps both versions (a conflict copy) of a drawing it cannot merge: an element Brulion
does not edit, a scene that cannot be read, no common version (two drawings made apart under one
name), an element whose content changed with the same `version` (an edit by hand).

*The paper's colour (Background colour…):* any `appState.viewBackgroundColor`; Brulion writes the chosen one
as `#rrggbb`, in light-theme terms. On it the lines and the grid are `#c9d3e0` multiplied into the
colour, channel by channel (`c × rule / 255`; white paper keeps `#c9d3e0`), on a dark colour the
mirror image (`255 − (255 − c) × rule / 255`). A merge treats it as it treats the pattern and the
theme: ours when the base is known and ours changed it, else theirs.

*Light and dark (Light background / Dark background):* colours are stored as drawn, in light-theme terms, whatever
the paper (as Excalidraw does). The dark paper shows them through **Excalidraw's dark mode
mapping** (`drawing/palette.h`, a port of `applyDarkModeFilter`: the CSS filter `invert(93%)
hue-rotate(180deg)` applied to each colour, channels rounded as JavaScript's `Math.round`, the
alpha kept): white paper `#ffffff` → `#121212`, the ink `#1f2430` → `#caced8`, the lines `#c9d3e0`
→ `#323a45`, blue `#2f6fdd` → `#6198f7`. Highlighter strokes keep their colour (mapped, a pastel
would sink into the dark paper: `#ffd43b` → `#5f3a00`, 1.9:1) at 1.25 × their opacity (40 % → 50 %,
at most 100 %). The picture in the file follows the choice: `light` — the colours as drawn; `dark`
— the dark colours in the attributes (every program shows it dark); none (as the app) — the light
attributes plus one `<style>` right after `</metadata>` holding nothing but an `@media
(prefers-color-scheme: dark)` block with the dark colours by class (`p` the paper, `r` the rules,
`k<n>` one per colour filled with ink — pen strokes, text, filled arrowheads — in first-use order,
`s<n>` one per colour stroked — outlines, hatch lines —, `f<n>` one per shape fill colour, `h<n>`
one per highlighter opacity), so a browser
shows it dark when its viewer prefers dark — or, in an `<img>`, when the page's own colour scheme
is dark (Chromium applies the `color-scheme` the `<img>` uses: Obsidian 1.14 on the desktop shows
it dark in its dark theme even on a light system, light in its light theme). Only hex colours and
numbers of Brulion's own formatting go into the CSS, never text from a scene; Qt's SVG renderer
ignores such a style sheet (it applies media rules only for a medium it is given and drops a style
sheet with a media feature query), so it draws the light picture.

*Clipboard (`drawing/clipboard.h`):* the drawing editor copies elements as Excalidraw does
— text on the clipboard, the JSON `{"type":"excalidraw/clipboard","elements":[…],"files":{…}}` (the
elements as a scene stores them, bindings to elements not copied dropped, a polygon's label as
above; `files` the pictures they show) —, so excalidraw.com pastes a selection copied in Brulion and
Brulion pastes one copied there. It pastes that, Excalidraw's `excalidraw-api/clipboard` and a whole
scene (`{"type":"excalidraw",…}`, a `.excalidraw` file's text): the elements it draws get new ids,
seeds and groups (bindings and labels kept among them), lose a locked state and a frame membership,
and are placed with their middle at the mouse pointer (else the middle of the view); elements it
does not draw (frames, embedded pages, unknown kinds, beyond the coordinate limit, broken) are left
out — the editor says how many —, as deleted ones; 20 000 elements at most. Plain text is pasted as
a new text (at most 20 000 characters). A clipboard's JSON is read within the scene's limits.

*Backdrop (`drawing/backdrop.h`):* a drawing may lie on a picture, an exported slide or a
PDF page — lecture notes on slides. The backdrop is an ordinary Excalidraw **`image` element at
index 0, `locked: true`**, marked by `customData.brulionBackdrop`, with its raster in `files`:

```
{"id":"…","type":"image","x":0,"y":0,"width":1200,"height":675,"locked":true,"fileId":"<sha1>",
 "status":"saved","scale":[1,1],"crop":null,"strokeColor":"transparent",…,
 "customData":{"brulionBackdrop":{"path":"Załączniki/Fizyka – wykład 3.pdf","page":3}}}
files: {"<sha1>": {"mimeType":"image/png","id":"<sha1>","dataURL":"data:image/png;base64,…",…}}
```

`path` is the source file's vault path (relative, `/`; one that is absolute or leaves the vault
reads as none) and `page` its PDF page (1-based; `0` a picture) — provenance and "Another PDF
page…", never needed to show the drawing: the raster travels in the file (`fileId` the SHA-1 of its
bytes, as Excalidraw's own), so every device and every other program shows the slide, also where
no PDF renderer exists. It is a PNG or a JPEG (the smaller; PNG when see-through) of at most
2400 px a side (2 px a scene unit) and 4 MB, its long side 1200 scene units, at (0, 0). Only the
element at index 0 counts: the same marker anywhere else, or an unlocked one, is an ordinary
picture (an excalidraw.com user who unlocked and moved it up) — consistent and lossless. Brulion
never selects, moves or erases it; reordering keeps it at the bottom; a merge puts a backdrop new
on one side at the bottom (the leading locked elements), and of two backdrops each side set of its
own keeps the one set last (`updated`; a tie: theirs) — never one hidden under the other. Adding
one never makes a file Brulion cannot read again (`drawingfile.h readsBack()`: a scene full of
pictures is refused one more, a merge beyond the limits is left to a conflict copy). The picture has the raster too (an
`<image>` under the ink: the file is self-contained, as excalidraw.com's "Embed scene" export, so
the raster is in the file twice, the scene's copy deflated and base64-encoded twice more: a slide
of 150–500 KB makes a drawing of about 0.5–1.7 MB, the largest backdrop one of about 15 MB). In the
dark the
backdrop is shown **"document dark"**, through Excalidraw's dark filter per pixel (as a PDF
reader's night mode), so the ink mapped light stays readable on it; ordinary pictures keep their
colours. In the file: none (as the app) — no `<style>` at all (a browser that turned only the ink
light would lose it on the light slide); `dark` — the dark raster the app made in the picture
(the scene keeps the original); a writer without that raster (Nextcloud's merge, an import,
`brulion-cli`) writes the light picture, the scene still says `dark`, and Brulion's next save
writes it dark. A drawing made on a picture starts `light`, one on a PDF page as the app.

*Other drawing files (`drawing/drawingfile.h`):* Brulion's drawing editor
also edits **`.excalidraw` scene files** (excalidraw.com's "Save to disk", the Obsidian plugin's
compatibility mode, Logseq's Excalidraw plugin: the scene's JSON, `{` first, `"excalidraw"` within
its first 4 KB) — a new one is written as Excalidraw's serializeAsJSON writes them, JSON with two
spaces, `type`, `version`, `source`, `elements`, `appState`, `files` in that order (so `"type":
"excalidraw"` opens the file however large the scene) and a line break at the end; in one that is
there every byte that did not change stays: the order of the keys, the numbers as they are typed,
elements, `appState` keys and files Brulion does not know, deleted elements; elements erased in
Brulion simply leave the file (the plugin reloads a changed `.excalidraw` file whole) — and **drawings of the
Obsidian Excalidraw plugin** (`Szkic.excalidraw.md`, `drawing/excalidrawmd.h`): Markdown whose
frontmatter has the key `excalidraw-plugin` (`parsed` or `raw`; any file name — the plugin's
setting without `.excalidraw` in the name too), with the scene in a code block under `## Drawing`:

````
---
excalidraw-plugin: parsed
tags: [excalidraw]
---
==⚠  Switch to EXCALIDRAW VIEW … ⚠== …
(the back of the card: any Markdown)
# Excalidraw Data
## Text Elements
Zażółć gęślą jaźń ^Zt8xQw1a

## Element Links
Rr5Kd9mq: [[Plan ogrodu]]

## Embedded Files
a1b2c3d4e5f60718: [[Pasted Image 20261028143205.png]]

%%
## Drawing
```compressed-json
N4KAkARALgngDgUwgLgAQQQDwMYEMA2AlgCYBOuA7hADTgQBuCpAzoQPYB2KqATLZMzYBXUtiRoIACyhQ4zZAHoFAc…
```
%%
````

`compressed-json`: the scene (`JSON.stringify(scene, null, "\t")`) as **LZ-String**'s
`compressToBase64` (`drawing/lzstring.h`, our own port of lz-string 1.5, MIT, tested against its
own vectors) in lines of 256 characters with an empty line between; `json`: the scene itself,
tab-indented; the plugin's oldest form — the scene's JSON on one line under `# Drawing`, no code
block — is shown, and never written in place; saved under another name it is the same file with its
scene in a `compressed-json` block. The block is found as the plugin finds it (the first `# Drawing` /
`## Drawing` heading whose first backtick opens the block; compressed when a
"```compressed-json" block is anywhere), CRLF files too. The plugin reads a text element's text
from its `## Text Elements` entry (`raw text ^id`, its Markdown with links) before the scene's.
Brulion rewrites **only** the block — in the file's own encoding and line breaks — and the
entries of text elements whose text it changed (their new text, also the element's `rawText`; a
link in such a text becomes plain text) or removed (the entry goes); a text only moved,
recoloured, reordered or carried by its shape keeps its entry and `rawText` — its links and
transclusions — as the file has them (compared by the text it shows, `originalText`, never by
`version`); a new text element gets no entry (the plugin adds it), and an id of eight characters or
more, which is what the plugin looks for at the end of an entry. Every other byte stays as it was: frontmatter, the warning line,
the back of the card, `## Element Links`, `## Embedded Files`, `%%` markers, `# Markdown Images`, and
in the scene's JSON all that did not change, as in a `.excalidraw` file.
Elements read from the file and erased in Brulion are written as deleted ones (`isDeleted: true`,
`version + 1`, `updated`: the plugin showing the drawing while the file changes removes only such
elements); the file's deleted elements are kept, and one drawn again by an undo goes on as it was,
with its link, bindings and `customData`. Pictures the plugin keeps in their own files
(`## Embedded Files`: `<fileId>: [[Obraz.png]]`, also with `|alias` or an SVG's colour map after it;
`files` in its scene is usually `{}`; `drawing::embeddedFiles`) are shown — their links resolved as
the file's own links, the picture (PNG, JPEG, GIF, WebP, SVG) put into the drawing only to show it
(marked `brulionEmbedded`), never written into the scene: the plugin keeps reading it from its file
(only a drawing saved from such a file as an SVG or `.excalidraw` gets the pictures' data into its
own `files`);
the section's LaTeX, web addresses and Mermaid stay placeholders, as a picture that is missing. The
HTML and Pandoc exports show such a drawing — embedded, linked as `![[Szkic.excalidraw]]`, and as its
own page — as a picture: the plugin's export beside it when there is one (`Szkic.excalidraw.svg` /
`.png`), else the SVG Brulion makes of it, its embedded pictures in it (`Szkic.excalidraw.svg` in the
export; never the plugin's Markdown). Frames and embedded pages
stay in the file, as in any scene (its preview: the plugin's export beside it —
`Szkic.excalidraw.svg` / `.png`, also `Szkic.svg` / `.png` — when there is one, else its elements
with a dashed grey box for each of those). A `.md` file is such a drawing only by the key (a note
quoting a `## Drawing` block is a note). The index keeps such a file a page (its text entries
searchable, the tag `excalidraw` lists the drawings); opened as a page it shows its drawing on the
drawing board, never the block editor. A new drawing is an SVG, or
such a file when the board's "Excalidraw note" is chosen (or a name with `.excalidraw`): the
plugin's own frontmatter, warning line and an empty `## Text Elements`, with a `compressed-json`
block. An SVG is saved inside `assets/`; an Excalidraw file in any folder of the notebook that is
not hidden, a bare name in `assets/`. Sync (Nextcloud) never merges such a file line by line: changed on both
devices, it is merged element by element as any drawing ("Two versions" above) — the Markdown
around the scene (frontmatter, the back of the card, text entries) the server's, or this device's
when only this device changed it; changed on both sides, both versions are kept (a conflict copy);
a side whose text is still the last synced one (a new ETag only: a client uploaded the same bytes
again) is no change there — the other side's version wins. (`.excalidraw` files sync as binary
files: a conflict copy, merged in the sync center.)

*Embeds of drawings:* `![[Szkic.excalidraw]]` (the link resolves to `Szkic.excalidraw` or, when
there is none, the note `Szkic.excalidraw.md`), `![[Szkic.excalidraw.md]]` and a page embed
`![[Plan]]` that resolves to a plugin drawing are shown as the drawing (its preview in the app's
theme; a click opens the drawing editor) — not as a transclusion of the plugin's Markdown. (Not done
in `web/`: a note there shows a card with that Markdown, so the drawing board embeds a drawing of
this format only when that is ticked.)
`![[x.excalidraw.md]]` naming a note that is no drawing is a file chip. Exports (HTML, Pandoc,
Logseq ZIP) still embed such a drawing as a page.

**Pictures from the internet:** a Markdown picture whose destination is an `http:` / `https:` URL
with a host — `![alt](https://example.com/kot.jpg)`, `![](<https://example.com/mój kot.png>)`,
also the embed `![[https://example.com/kot.jpg]]` (`webpicture::isWebUrl`) — is a picture whatever
its URL ends with (`![…](…)` says so). Other schemes (`![x](ftp://…)`, `data:`) stay text. The file
keeps the URL; nothing is written for showing it. The editor shows such a picture only from the
device's cache, fetched when the user allows it — "Show" on that picture, or the device setting
"Show pictures from the internet without asking" (off by default: opening a synced or imported
note contacts no server). Without asking, a picture is fetched only from a host of the internet:
loopback, private-use, shared (100.64.0.0/10: carrier NAT, Tailscale), link-local, site-local and
unspecified IP addresses, and the names of a home network by their form — one label (`localhost`,
`nas`) or a suffix such as `.local`, `.lan`, `.home.arpa`, `.internal`, `.fritz.box`
(`webpicture::isPrivateHost`; other names are not resolved) — wait for "Show", as does a picture fetched
so already this session and dropped from the cache since; turning the setting off cancels the
fetches it started. The fetch: http(s) only, every redirect checked (`webpicture::redirectAllowed`:
never https → http, never from a host of the internet to a private one), no cookies, a generic
`User-Agent: Mozilla/5.0` and `Accept-Language: *` (in the browser neither: the browser sends its
own, and a page may send other sites only such "simple" requests without a CORS preflight; the
browser follows redirects itself), at most 20 MB, a 30 s stall limit, and the
bytes must be a picture by their signature (PNG, JPEG, GIF, WebP, BMP, ICO, AVIF, SVG —
`webpicture::sniffFormat`); the cache keeps up to 200 MB, the least recently used dropped first
(a file shown is marked used by its modification time, at most once an hour). In the browser the
cache is in the tab's memory: up to 50 MB, gone with the tab (docs/WASM.md). Its format is the one
found in the bytes (an SVG served from a URL without `.svg` is drawn as one).
**"Save to notebook"** stores the picture as an attachment (`attachmentsFolder`, named after the URL's last path segment with the extension of its real
format: `kot.png` for a PNG served as `kot.jpg`) and points every picture of that URL on the page
at it (`retargetWebPicture`, one undo step): `![alt](assets/kot.png)` — exactly the destination the
parser read is replaced (`markdown::markdownDestination`; one written with backslash escapes as a
whole), the alt text, a title (also one naming the URL or holding `](`) and `<…>` stay, blanks,
parentheses, `%`, `#`, `<` and `>` of the path percent-encoded (`assets/Mój%20kot.png`, letters as
they are); `![[https://…|alias]]` → `![[assets/kot.png|alias]]`. A picture is counted as stored only
when a note changed (nothing is left in the attachments folder otherwise). Links
`[x](https://…)`, bare URLs, code and blocks that show no pictures (code fences, formulas, tables,
HTML) are never fetched or touched. A pasted picture address alone (`https://…/kot.jpg`, by its
form: an http(s) URL whose path ends with a picture extension) stays the bare URL it is until the
user chooses "Save to notebook" (docs/UI.md). Exports: the HTML (`html-site`, `html-single`) and
Pandoc ones show every such picture — `![alt](url)` and `![[url|alt]]` alike — as `<img>` /
`![alt](url)` with the URL as written ("Keep addresses", the default) or, with "Include copies", a copy
the app takes from the device's cache, fetching the missing ones first: `assets/web/<name>` in the
site's and Pandoc's ZIP (a free name: `kot 2.jpg`), a `data:` URI in the single HTML file; a picture
that cannot be fetched keeps its URL (named in the export's warnings), and so does one of this
device or its private network not in the cache (the export never asks those hosts) and every one
past 256 MB of copies in all. The other exports keep the
notes' text, URLs included, as written.

**Display:** a link naming a daily note — `[[2026-10-13]]` or the vault's `journalFileFormat`,
without an alias — is shown as a readable date in the UI language (`wt 13 paź`, `Tue, Oct 13`;
with the year when it is not the current one). The file keeps `[[2026-10-13]]`. A
`[[Page#^id]]` without an alias shows "Page › " and the first 60 characters of the block's text,
like `((id))` does: the block with that id on that page (Obsidian ids are the page's own: another
page may have the same one), else, moved away, the block the link now leads to (below); the id
itself while the block is unknown. Both show the block's current text, in table cells too: an edit
of a block on the same page shows at once.

### Canvases (JSON Canvas)

A **canvas** is a whiteboard file `*.canvas` in the [JSON Canvas](https://jsoncanvas.org) format
(version 1.0, the format of Obsidian Canvas): cards laid out on an endless surface and connected
by edges. Brulion opens it in the canvas view (docs/UI.md "Canvas view") from the file tree,
links (`[[Plan remontu.canvas]]`), search and the quick switcher; "New canvas" creates
`Untitled canvas.canvas` (Polish UI: `Tablica bez tytułu.canvas`) in `newPagesFolder`. Core
module `canvas` (`src/core/canvas/canvas.h`).

```json
{
	"nodes":[
		{"id":"5b4c2f0e9a1d3c7e","type":"group","x":-420,"y":-320,"width":1380,"height":660,"label":"Remont kuchni"},
		{"id":"a1b2c3d4e5f60718","type":"text","text":"# Plan\n\n- [ ] zamówić płytki\n\nZobacz [[Budżet domowy]]","x":-400,"y":-280,"width":320,"height":240,"color":"4"},
		{"id":"0f1e2d3c4b5a6978","type":"file","file":"Projekty/Kuchnia.md","subpath":"#Szafki","x":-40,"y":-280,"width":400,"height":400},
		{"id":"abcdefabcdefabcd","type":"link","url":"https://example.com","x":520,"y":-280,"width":400,"height":200}
	],
	"edges":[
		{"id":"e1e1e1e1e1e1e1e1","fromNode":"a1b2c3d4e5f60718","fromSide":"right","toNode":"0f1e2d3c4b5a6978","toSide":"left","label":"szczegóły"}
	]
}
```

**Nodes** (in z-order: the first lies below): `id`, `type`, `x`, `y`, `width`, `height` (canvas
units: Obsidian's pixels at 100 %), optional `color`. Types: `text` (`text`: Markdown, rendered as
in an embed — §2 links, tags, tasks shown with their status, headings, lists, code), `file` (`file`:
the vault path of a note, a picture, a PDF, a drawing, another canvas or any file; `subpath`:
`#Heading` or `#^block-id` of a note — the card shows that section or block), `link` (`url`: a web
address; Brulion shows the address as a card and never fetches the page), `group` (a labelled
frame: `label`, `background` — a picture's vault path —, `backgroundStyle` `cover` | `ratio` |
`repeat`). A node of another type (a plugin's) is kept as written and drawn as a plain card with
its text. An Advanced Canvas **portal** is a `file` node of another canvas with `"portal": true`
(the plugin's portals-canvas-extension: the other canvas's nodes are shown inside it and never
saved; edges from them to this canvas's cards are kept in the node as `interdimensionalEdges`):
Brulion draws it as that canvas's card — its picture — and keeps `portal` and
`interdimensionalEdges` as written; the other canvas's cards cannot be moved or linked in it. The Advanced Canvas plugin's `styleAttributes` of a node are kept as
written and read for drawing it (`canvas::nodeStyle`): `shape` (`pill`, `circle`, `diamond`,
`parallelogram`, `predefined-process`, `document`, `database`), `border` (`dashed`, `dotted`,
`invisible`) and `textAlign` (`center`, `right`) — the canvas's picture (exports, an embed's
preview) draws them all; the board draws them too (`canvas::outlinePath`, a Shape under the card)
— and lines its text up as the plugin does: a shaped card's centred both ways, `textAlign`
`center` / `right` as said (`CanvasNodeModel` "cardTextAlign"). A node lies in a group when its rectangle lies inside the group's:
moving a group moves them.

**Edges:** `id`, `fromNode`, `toNode`, optional `fromSide` / `toSide` (`top`, `right`, `bottom`,
`left`; without one the sides facing each other are used), `fromEnd` / `toEnd` (`none` | `arrow`;
the defaults: no arrow at the start, an arrow at the end), `color`, `label`. An edge to a node that
does not exist is kept and not drawn.

**Colours** (`canvasColor`): `"1"` red, `"2"` orange, `"3"` yellow, `"4"` green, `"5"` cyan, `"6"`
purple — drawn in Obsidian's colours, lighter in the dark theme — or `"#rrggbb"` / `"#rgb"`
(validated: anything else is no colour, never CSS).

**What Brulion writes** (`canvas::writeCanvas`): the file keeps its layout. A node or edge Brulion
did not change is written back byte for byte; a changed one keeps its keys in their order (a
changed value in its place, a removed optional key left out, a new key after the others), every
key Brulion does not know (`styleAttributes`, `zIndex`, the root's `metadata` …) as written, the
file's whitespace (Obsidian's tabs and one compact node per line, a pretty-printed file's
indentation and spaces after colons, CRLF, a BOM, a final newline) and everything outside the
`nodes` and `edges` arrays. New nodes and edges are written as Obsidian writes them, in the
indentation of the file; positions and sizes Brulion sets are whole numbers (a coordinate it does
not move keeps its fraction). A new canvas is `{` + tab-indented `"nodes":[]` and `"edges":[]` +
`}`, as Obsidian makes them; an empty file is an empty canvas. Ids are 16 hex digits; a node
without an id, or with one an earlier node has, gets one of its own (written once the file is
saved).

**Reading** (`canvas::readCanvas`) is strict JSON (a file that is not — or whose `nodes` / `edges`
are no arrays of objects — is shown with why and never written), bounded: at most 16 Mi characters,
10 000 nodes, 20 000 edges, 400 000 JSON values and a nesting depth of 64; coordinates beyond
±10 000 000 are drawn clamped.

**In the notebook** (`canvas::indexText`, `VaultIndex`): the index reads a canvas as a note of its
cards' Markdown — each text node's text, each file node as a link to its file
(`[[Projekty/Kuchnia.md#Szafki]]`), a link node's address, a group's label and its
background picture as a link (`[[assets/tło.png]]`), an edge's label, in the canvas's order, a blank
line between them. So a canvas's file nodes and the links of its text
cards are its links: they show in the linked page's backlinks (the card's text as the context; a
click opens the canvas at that card), in the graph and in "unreferenced files"; its words are found
by search (a hit opens the canvas zoomed to its card); its text cards' `#tags` list it under the
tag. Each card and label is read as a text of its own: what one leaves open (code, a comment, a
formula) changes no other. Nothing else of a note applies: a card's tasks, reminders, dates, properties, aliases and
block ids are its text only — never in the tasks view, never armed, never written by anything but
the canvas view. Unlinked mentions in canvases are not offered. A canvas is named by its file name
like an attachment: `[[Plan.canvas]]` (Obsidian's form), never `[[Plan]]`.

**Rename and move** (`RelocationPlan`, the rules above): a canvas whose file nodes name a moved
file (or a group's background) gets the new path — file nodes hold exact vault paths —, and the
links in its text cards follow as a note's do; the file is rewritten as above (only the changed
nodes differ). A moved canvas's own paths stay (they are vault paths), the notes linking to it
follow it.

**Sync** (`canvas::mergeCanvasFiles`): a canvas changed on two devices is merged node by node and
field by field against the version both had last — a card moved on one device and edited on the
other keeps both changes; cards new on either side are kept (this device's on top), deleted ones
stay deleted, a field both changed takes this device's; edges to removed nodes go — in the
server's layout; never line by line. A canvas that cannot be read keeps both versions (a conflict
copy); the sync center merges such a copy with the original ("Merge canvases": a union).

**A canvas that is open** (`merge_into_file`) is saved into its file by the same rule, against the
version the board was made from. Because somebody is at work in it, a card typed into here and
deleted there comes back with what was typed, and an edge that led to no node before (a plugin's)
stays. The order is the board's; when the file's changed meanwhile, it is the file's, and a deletion
undone goes back to its place in it.

### Headings and blocks in links

**Heading fragments** (`markdown::headingFragment`, `src/core/markdown/linkformat.h`): what
`[[Page#…]]` names a heading by — its line as shown: inline markup removed (`**`, `*`, `~~`,
`==`, backticks; a wiki link by its alias, else its target; a Markdown link by its label; `#tag`
and `#[[tag]]` by their name), a trailing ` ^id` dropped, the characters that split or end a wiki
link or that Obsidian drops from heading links replaced by a space (`#`, `|`, `^`, `:`, `[`, `]`,
`\`, `%%` — a comment's text stays), whitespace (tabs, no-break spaces) collapsed, NFC. Letters,
Polish ones too, digits, emoji and other punctuation stay: "Plan: **wrzesień** #praca" →
`Plan wrzesień praca`, "C# i C++" → `C i C++`, "Q&A: test" → `Q&A test`. Obsidian writes the same
fragment for headings without inline markup or links; for those it keeps the markup in its own
links, so a fragment Brulion copied from such a heading may not scroll in Obsidian (the page
opens).

**Matching** (`markdown::findHeading` — one matcher for following links, `![[Page#Heading]]`
embeds and copying): the fragment and every heading are compared by key — headingFragment, then
case and diacritics folded (`[[Page#zazolc gesla]]` finds "Zażółć **gęślą**"):
1. the first heading whose key is the whole fragment's (a fragment written by hand with a `#` of
   the heading's own text: `[[Page#C# i C++]]`);
2. an Obsidian heading path `[[Page#A#B#C]]`: the first heading `C` whose enclosing headings
   (earlier headings of a lower level, Logseq "- ## …" items included) contain `A` and `B` in that
   order — levels may be skipped;
3. else the first heading matching the last segment.

**Following** a link to a block or heading scrolls to it, selects it and flashes it, also when it
is on the page already shown (`[[#Heading]]`, `[[#^id]]`, a link naming the current page — again
on every click; in the journal stream the stream scrolls to it). In a query result a same-page
link names the result's own page. A `[[Page#^id]]` whose block is no longer on that page opens the
page holding the id now (vault-wide block ids, like `((id))`). A heading or block that is nowhere:
the page opens at its top and the editor says so. "Nowhere" is decided on the complete index
(right after opening a notebook it is still being built: it is completed first). The HTML export
finds headings by the same matcher (sections of `![[Page#Heading]]`, anchors of links).

**Copied links** — the block menu's "Copy link", the command palette, Ctrl+Shift+C,
the side panel's outline (docs/UI.md "The block editor"; `PageController::copyLink`,
`markdown::formatReference`):

| Command | Writes |
|---|---|
| Block reference (Ctrl+Shift+C) | `((id))` |
| Link to block | `[[Page#^id]]` |
| Link to heading | `[[Page#Heading]]`; a heading name the page has twice: the shortest unique heading path `[[Page#Parent#Heading]]`, else `[[Page#^id]]` |
| Embed | `!((id))`; on a heading its section `![[Page#Heading]]` (same fallbacks, `![[Page#^id]]`) |
| Copy link to page | `[[Page]]` |

* `Page` is the same in every copied link — the editor's, the page menu's and the folder tree's
  "Copy link", `brulion-cli block link` (`notebook::pageLinkTarget`): the page's title, or, when
  the title leads to another page (the same name in another folder), the shortest unique path
  `VaultIndex::linkTarget()` gives (`[[Projekty/Dom]]`, not `[[Archiwum/2025/Projekty/Dom]]`; what
  `[[` completion and moves write too); a daily note is named by its file name
  (`[[2026-10-22#^abc123]]`), also when a page elsewhere has that name.
* The block kinds use the block's `^id` or its Logseq `id::` (a UUID, as it is); a block without
  one gets a generated id (§4 "Block id": placement, 6 characters `[a-z0-9]`, never one any block
  of the vault has, also a block without text) as one undoable edit. Heading and page links change
  nothing. A heading link breaks when the heading's text changes (as in Obsidian); `((id))`
  survives that and moving the block to another page.
* The documentation notebook gets no new ids (its pages are brought up to date by new versions
  only while unchanged); its heading and page links, and blocks with an id, are copied.

## 3. Tags

`#tag`, `#nested/tag`, `#[[tag with spaces]]`. Tag body: Unicode letters/digits, `_`,
`-`, `/`; must contain at least one non-digit (`#1` is not a tag); must be preceded by
start of line, whitespace or `(`. Never recognised inside code spans, fenced code,
formulas (§11), URLs or link targets. A heading `# Title` is not a tag. Frontmatter
`tags: [a, b]` or `tags: a, b` also tags the page. Tags compare case-insensitively; display
keeps the first-seen casing.

### Tags as page links

A tag names a page, as in Logseq: `#praca` is a link to the page "praca" and every tag feature
keeps working (counts, the tag list and overview, `tag:` queries with sub-tags, colours). This
covers `#tag`, `#[[multi word]]`, `#a/b`, the items of `tags::` / `tag::` properties and of the
frontmatter's `tags:`.

* **Resolution** — like `[[tag]]` written at the vault root, so one tag always means one page
  wherever it is written: 1) exact vault path (± `.md`): `#Projekty/Dom` is `Projekty/Dom.md`,
  Logseq's namespace tag `#a/b` is `a/b.md`; 2) base name (also a path suffix: `#Stare/Dom`),
  shortest path, then alphabetical; 3) frontmatter / Logseq aliases (`#Janek` opens "Jan
  Kowalski"). Notes only: a tag never names an attachment, and a file that is no note does not
  hide one (with a `TODO` file at the root `#todo` names `Projekty/TODO.md`). Case-insensitive
  and NFC, **not** diacritic-insensitive (`#zolw` ≠ `Żółw`) — exactly like links. Unlike
  `[[dom]]` there is no "relative to the linking file" step: with duplicate base names `#dom`
  names the shortest path everywhere, `#Archiwum/Dom` the other one.
* **Click** — a tag opens its page. A page that does not exist yet opens empty and is created by
  its first content, where a link's would be (`newPagesFolder`; `#praca/raporty` →
  `praca/raporty.md`, a folder; a date-like tag `#2026-10-13` opens that day's journal), named as
  the tag was first written. The tag overview (the pages and blocks carrying the tag, sub-tags,
  "Tasks with this tag") stays one tap away. In Tasks a click on a tag filters the list;
  Ctrl+click opens the page; a long press or right-click opens the tag's menu (Filter by tag,
  Open tag page, Tag overview, Open in side panel, Copy tag — `#tag`, or `#[[tag with
  spaces]]`), as in the editor, where the tag's menu has "Tasks with this tag" instead.
* **Nested tags** (rendering only; the Markdown never changes) — every path part of a nested tag
  is a link of its own inside one chip: in `#praca/raporty` a click on `#praca` opens the tag
  `praca` (as a tag written `#praca` would, also in Tasks' filter and the tag's menu), on `raporty`
  the whole tag `praca/raporty`; in `#a/b/c` the middle part opens `a/b`. The `/` is no link (a
  click on it edits the block). A tag splits by the rules of a link's path parts (§2 "Path parts":
  `#[[Projekty/Dom/plan.png]]` or a blank part stay one link); Alt+Enter on the edited text
  follows the part under the caret.
* **References** — a page's "Linked references" list the blocks that link to it *and* the blocks tagged
  with a tag naming it (one row per block), and pages tagged as a whole (frontmatter `tags:`,
  leading `tags::`) as a group marked "whole page"; self-references are excluded. Exactly the
  tag: sub-tags (`#praca/raporty` under "praca") are pages of their own (chips in the page
  header). A page that exists only as a tag still lists them, and the unresolved `[[links]]` with
  its name.
* **Rename** — renaming a page rewrites the tags that name it (counted in the confirmation):
  `#old` → `#New` or `#[[New name]]`, `#[[old]]` keeps the bracket form, `tags:: old` and
  frontmatter items in place (byte-preserving; a YAML value that would read differently is
  rewritten as a list). Only tags that name this page change (with a duplicate name, `#dom` or
  `#Stare/Dom` naming the other page stays). Sub-tags are not renamed; an alias tag (`#Janek`)
  still names the page. A folder rename rewrites path-qualified tags (`#Projekty/Dom` →
  `#Archiwum/Dom`); a move keeps `#Dom` while it still names the page and writes the shortest path
  that does (`#Projekty/Dom`) when it would not (§2 "Rewriting on rename and move"). The `tag:`
  filters of ```` ```query ```` blocks follow the same way — exactly the tag, `tag:old/x` stays
  (§2).
* **Queries** — `tag:` stays tags-only; `ref:` also matches tags naming the page (§10).
* **Graph** — a tag naming a page is an edge to it; "#tag" nodes remain only for tags that name
  no page. Unresolved tags are never "missing pages" (hex colours, issue numbers…).
* **Writing** — `#` completion offers tags and pages; a name that is no simple tag body is
  written `#[[C++]]`, `#[[Jan Kowalski]]` (`markdown::tagSyntax`).
* **Other apps** — Logseq reads tags the same way (the Logseq export writes
  `#[[Projekty/Dom]]` when the page has another name there); Obsidian keeps tags and pages
  separate (its export leaves tags unchanged). The HTML and Pandoc exports link a tag to the
  page it names when that page is exported.

## 4. Blocks and outline

* Every **list item** is a block. Nesting by indentation (tab = one level; for spaces the child must
  be indented past the parent's marker). A note can mix the two: a tab goes on to the next multiple
  of 4 columns, and the column of the marker counts. There too, every block keeps the parent the
  outline shows when one is indented, outdented or moved. An indented top-level list comes out to
  the item before it when the block there becomes a list item (with Tab, or turned into one) and,
  when the list is 4 columns in or more, which is code to other editors, when an item indented less
  is moved there. Markers: `-`, `*`, `+`, `1.`, `1)`. The outline keeps any depth; the HTML, Pandoc,
  OPML and Logseq exports and the clipboard's HTML nest lists up to 100 levels, and an item deeper
  down is listed on the 100th level after its ancestor there, in document order (nothing is left
  out; a hostile note's thousands of levels cannot exhaust a thread's stack).
* Other Markdown readers see a **child** only where its parent's text begins or up to 3 columns
  further in (under `10. ` that is 4 to 7 columns in). The first child that Tab, a move or a new
  item puts under an item stands there. (The children of a deleted item take its place; those of one
  joined to the item above it, and the items after one that Shift+Tab took out from among them, keep
  their column.) An item whose number gets a digit more or less when its list is counted anew takes
  its lines along, and its children where they would no longer stand there.
* Outside lists, each paragraph, heading, fenced code, table, blockquote/callout, `---`
  rule is a top-level block (depth 0). A display formula between two lines that are only `$$`
  stays in one block whatever its lines start with (§11).
* **Fenced code**: three or more backticks or tildes at any indentation (also as the text of a
  list item); a backtick fence's info string has no backtick. The block ends at the first line
  with the same character, at least as many of them and nothing else but spaces and tabs (a
  no-break space makes it a code line). Without one it runs to the end of its container: the
  page, a quote, or a list item up to the next line indented no deeper than its marker. A longer
  outer fence (````` ```` `````) holds ```` ``` ```` lines as code. A code block's id is a standalone
  `^id` line after its closing fence (in a list item also `id::`). The indentation of its lines
  counts from the line that opens it: the editor shows a list item's code so, wherever that line
  stands, and an edit of the item keeps it (where tabs and spaces are mixed in the indentation of
  the code, as far as the tabs' width allows). In a list item the editor writes a missing closing
  fence when the blocks after the item would become its code: while the note stays open the line
  is not part of the item's text, and it goes when an edit leaves nothing that needs it. In the
  file it is a closing fence like any other, also to Brulion when it opens the note again. Outside
  lists the editor writes one for a block left with nothing but an opening line, for Enter after
  an opening line, and for pasted code that has none.
* **Tables** (GFM): a line with `|` and a delimiter row of as many cells (`|---|:-:|`), then the
  rows up to a blank line or a line without `|`. Every row is as wide as the header: a short one
  reads as if its missing cells were empty, a longer one is cut. So that a few short `|` lines
  cannot stand for millions of empty cells, a table holds at most as many cells (columns × rows,
  the header not counted) as its lines have characters, or 65 536 when that is more: the row that
  would take it past both ends the table and is read as text with the lines after it — in the
  editor, the exports and the calculator alike. A table whose rows have their cells written out
  never reaches it; one of 20 columns does only with over 3000 rows that leave out nearly all
  their cells.
  **A pipe in a cell** is written `\|`. Every reader — the block structure, the renderer, the
  editor, the exports, the calculator — follows markdown-it's rule: a `|` directly after a `\` is
  escaped, whatever precedes that backslash, and the reader drops that one backslash. So the cell
  `a | b` is written `a \| b`, the cell `\|` is written `\\|` (a backslash and an escaped pipe),
  and a cell that ends in a backslash (`a\`) needs nothing: the writer always puts a blank
  before the next `|`.
* **Block id**: ` ^abc-123` (caret + `[A-Za-z0-9-]+`) at the end of a block's first or last
  line (Obsidian style; Brulion writes it at the end of the first line for list items and
  at the end of the last line for paragraphs). Generated ids are 6 chars `[a-z0-9]`.
* **Block properties** (Logseq/Dataview style): lines `key:: value` directly in the block
  (continuation lines of a list item, or lines of a paragraph). Keys `[A-Za-z0-9_-]+`
  (lower-cased). Values: raw string; comma-separated values that are all `[[links]]` or
  `#tags` are parsed as lists. Logseq's `id:: <uuid>` property is treated as the block id.
* **Page properties**: YAML frontmatter at the very start (`---` … `---`), or `key:: value`
  lines at the very top of the file before any other block (Logseq style).

### Editing page properties

The properties panel and the page header edit page properties as typed fields
(`markdown/pageprops.h`); every edit changes only the lines of the one property and is one undo
step. Obsidian and Logseq read the result as they read hand-written properties.

**Types** are never stored — they are read from the value: `true`/`false` → *checkbox*; a number
→ *number*; `YYYY-MM-DD` (a valid date) → *date*; `YYYY-MM-DD[T ]HH:mm[:ss]` → *date and time*; a
list (also `[]`, also unquoted `[[Page]]` items) → *list*; `tags`/`tag` → *tags*, `aliases`/`alias`
→ *aliases* (any case); a map or a list of maps / longer nested lists → *other* (read-only); any
other string (also a quoted `"12"`) → *text*. In `key:: value` lines the same, but strictly: `3,5`
or `1 200` stay text, `[[2026-10-28]]` is a date, comma lists of `[[links]]` / `#tags` are lists.
An empty value takes the type its key has most often elsewhere in the notebook. What a person
types into a number field may use a decimal comma and spaces between thousands (`3,5`, `1 200`);
it is written in the plain form (`3.5`, `1200`).

**Written forms** (YAML): a text is quoted when another YAML reader could read it differently
(`"yes"`, `"12"`, `"[[Dom]]"`, `"a: b"`, `"#x"`); a text of several lines becomes a `|-` block
scalar; numbers plain; checkboxes `true`/`false`; dates `2026-10-28`; new date-and-time values
`2026-10-28T09:30` (an existing one keeps its separator — `T` or a space — and its seconds); an
empty value `key:`, an empty list `key: []`; tags are written without `#`.

**Rules for YAML frontmatter** (each edit is verified by parsing the result — the body after the
block byte-identical, every other key unchanged, the edited key reads back as intended — and
refused otherwise, nothing written):

* the first entry of the key is replaced in place, later duplicates are dropped (a duplicate is
  never added); the **key part** of the line (`"klucz: z dwukropkiem":`, `key :`) and a trailing
  `# comment` of a one-line value stay as written, and so do indented `# comment` lines under a
  value written on its key line (unless the new value is a block scalar, which would read them as
  its text); new lines take the entry's line ending;
* a value committed as it was is not rewritten: a text equal to the stored one once its ends are
  trimmed (as a field trims what is typed) keeps its form — a `|` block scalar its last line
  break, a quoted `" a "` its quotes;
* **lists keep their style**: a block list keeps its indentation and dash spacing, and items that
  did not change keep their lines verbatim (quotes, comments); a flow list `[a, b]` stays one flow
  line (items with `,[]{}` quoted); a scalar list (`tags: a, b`) or a new key becomes a block list
  in the frontmatter's own indentation (two spaces when it has none);
* a new key goes before the closing delimiter (the line ending of the line above it); a page
  without frontmatter gets `---` / the key / `---` in front (after a BOM, the note's line ending);
* removing the last key removes the block (unless the body would then start a frontmatter of its
  own); renaming changes only the key part of the entry's first line;
* `brulion` (the note mode) is never added, renamed to or listed — the header's mode toggle
  stands for it; a key equal to another one (case-insensitive) is refused, and adding a key the
  page has already (in either block, in any case) is refused too — adding never overwrites a
  value;
* frontmatter that is not a mapping (plain text between `---` lines), whose keys are not at the
  start of their lines (an indented mapping) or that does not parse back is shown read-only.

**Rules for `key:: value` lines**: only the value (or the key) of the line changes; new keys go
after the last property line; removing the last one also removes the blank lines after the block
— unless the page would then start with a frontmatter of its own (a `---` line, as a rule, right
after them): then the blank lines stay, or one empty line stands in for the block. A value that
reads the same is not rewritten (`ilosc:: 1.50` set to 1.5, `done:: TRUE` set to true). Keys must
be `[A-Za-z0-9_-]+` (a `źródło::` line would be no property). A list is links and tags: its items
stay as written (`[[A]]`, `#b`), any other item becomes `[[item]]` (a text `a, b` made a list is
`[[a]], [[b]]`); tags and aliases keep `#` when the line used it, an item with a comma is written
`[[a, b]]`; a date written `[[2026-10-28]]` stays a link.

**Page header**: adding a tag or an alias puts it into the property holding them (YAML `tags` /
`tag` resp. `aliases` / `alias`, else the `key::` lines), creating `tags` / `aliases` where new
properties go; removing one takes it out of every property holding it and removes a property
whose list becomes empty.

### Two versions of a note kept in one

"Keep both" of a sync conflict (the app's conflict window, `brulion-cli conflict resolve --choice
both`; `brulion-markdown`'s `versions`) merges the two files over their common version from the
history when that leaves nothing open. Otherwise the note gets **one frontmatter with the
properties of both**, then both texts, this device's first, with a `---` rule between them:

````markdown
---
tags: [dom, remont]
status: otwarte
termin: 2027-01-10
---

The text of this device.

---

```yaml
status: w toku
```

The text of the other device.
````

* Keys are one property in any letter case. This device's frontmatter keeps its lines, comments and
  order; a key only the other version has is added below them with its lines and the comments right
  above it as written.
* **One key with two values:** this device's value stays, and the other version's lines stand in a
  ` ```yaml ` block at the head of its text — code, so it is no property, tag or task of the note.
  Its comments that found no place in the frontmatter stand there too. No block: nothing was set
  aside.
* **Lists of texts, `tags` and `aliases`** get the items of both, this device's first, in the style
  this device's list is written in. An empty value (`key:`, `[]`) gives way to one that is not.
* Only one version has a frontmatter: it stands at the top, over both texts. Two texts that say the
  same are kept once.
* Each text keeps its bytes and line endings; what is written between them ends as this device's
  lines do. A byte order mark stands only at the start of the file.
* A frontmatter that is no plain mapping — an unclosed quote or bracket, a key twice, an anchor or
  tag, `a: b: c`, text between two rules — is not taken apart: both files stand whole, byte for
  byte, with the rule between them. When this device's text starts with a `---` rule that nothing
  closed, one empty line stands before it, so that the rule makes no frontmatter of it.
* A file that is not a Markdown note (`.txt`, `.csv`, …) has no frontmatter: the two texts are
  joined. A file that is not UTF-8 is not joined at all ("Keep local" and "Keep remote" take its
  bytes as they are); canvases, drawings, the settings and agents' threads have merges of their own.

### Page icon and cover

A page's icon and cover are page properties (`markdown/pagelook.h`), in the keys that Obsidian's
Iconize and Banners plugins and Logseq read, so they travel with the file and show in those apps:

```yaml
---
icon: 🚀                       # or an app icon: LiBookOpen
banner: "![[assets/góry.jpg]]" # or https://example.com/góry.jpg
banner_y: 0.3                  # 0 top … 1 bottom (default 0.5)
---
```

or in Logseq style `icon:: 🚀`, `banner:: ![[assets/góry.jpg]]`.

* **Icon** — `icon`, else `banner_icon` (the Banners plugin's; a key whose value is no icon is
  skipped): an **emoji** — at most two grapheme clusters, at most 32 UTF-16 units, no letters, no
  blanks or control characters, at least one character from U+2000 on (`🚀`, `❤️`, `👨‍👩‍👧`,
  `🇵🇱`, `1️⃣`, `★`; not `1`, `-`, `dom`) — or **one of the app's icons** written as Iconize writes
  Lucide icons: `Li` + the name in Pascal case (`LiBookOpen` = `book-open`; a run of digits is a word
  of its own: `LiHeading1` = `heading-1`). Other icon packs (`FasHome`, `RiHome…`), words and links
  are no icon: shown nowhere, kept as written; so is a Lucide icon this build has no picture for.
  Quotes around a Logseq value are dropped.
* **Cover** — `banner`: `![[file]]` (Banners' own form), `[[file]]`, `[[file|alias]]` (alias and a
  fragment dropped), `![alt](file)` / `![](<file with spaces>)` (percent-encoding decoded), a bare
  path (`assets/a.png`) — resolved like any link to a file of the notebook — or an `http:` /
  `https:` URL with a host (also inside `![](…)`): a picture from the internet, shown only through
  the web-picture path of §2 ("Pictures from the internet": from the device's cache, fetched when
  the user allows it, never by QML). An unquoted YAML `[[file]]` (a nested list) is read by its first
  item. Other schemes (`javascript:`, `data:`, `file:`), several links, text around the picture or a
  line break are no cover. **`banner_y`**: a number 0 … 1 (also text, a decimal comma allowed) — the
  part of the picture shown when it is taller than the cover's band; anything else is ½.
* **Writing** (the page menu's "Add icon…" / "Change icon…" and "Add cover…" / "Change cover…", the header): through the page-property
  edits above, so only the edited key's line changes (a new key goes where new properties go: the
  frontmatter, or the `key::` lines of a Logseq page). An emoji is written as it is, an app icon as
  `LiBookOpen`; a cover as `"![[link]]"` (YAML quotes it: a `!` would start a tag) with the shortest
  link to the file, as `[[` completion writes one, or as the URL; the position with two decimals.
  Removing the icon removes `icon` and `banner_icon`; removing the cover `banner` and `banner_y`. A
  file whose name no wiki link can hold (`]]`, `|`, `#`) is refused.
* **Where it shows** (docs/UI.md "Page icon and cover"): the icon before the page's title, in the
  sidebar's tree, favourites and recent pages, All pages, the quick switcher, and in front of links
  to the page in rendered text (`InlineRenderer`: an emoji as text; an app icon as an anchor named
  `brulion-icon:<name>` over three no-break spaces, drawn by the app — the exports and the clipboard's HTML do
  not show it); the cover as a band at the top of the page. Block properties `icon::` are no page
  icon.

### Note mode

Every note is shown in one of two modes; the Markdown is the same in both:

* **outline** (*konspekt*, Logseq-like) — the block editor: a bullet per block, Tab indents,
  folding, zoom, guide lines;
* **document** (*dokument*, Obsidian-like live preview) — a continuous formatted document:
  paragraphs and headings without bullets, lists drawn as ordinary Markdown lists; clicking a
  block edits its Markdown in place.

An explicit choice is stored in the note itself — portable and synced — as the frontmatter key
`brulion`, following the Obsidian plugin convention (like Kanban's `kanban-plugin: board`):

```yaml
---
brulion: document   # or: outline
---
```

**Resolution** (`markdown::resolveNoteMode`, first match wins):

1. the frontmatter key `brulion` (lower-case key) with the value `document` or `outline`
   (case-insensitive, may be quoted); any other value is ignored;
2. daily notes → `journalMode` of `.brulion/config.json` (default `outline`);
3. other pages → their content: the note's top-level blocks as defined above (YAML
   frontmatter and Logseq page properties do not count; headings, code, tables, quotes… count
   as non-list blocks; nested list items are part of their top-level item). With **at least
   two** such blocks: **≥ 70 %** list items → outline, **≤ 30 %** → document;
4. otherwise (empty, a single block, more than 30 % but less than 70 % list items) →
   `pageMode` (default `document`).

So imported Logseq pages (bullets only) open as outlines and Obsidian notes (headings and
paragraphs) as documents without anything being written.

**Writing.** The key is written only on an explicit choice: by the new-page dialog when the chosen
mode differs from what the resolution gives for the initial content (template), and by every
mode switch (`markdown::setNoteModeKey`). A switch changes nothing but that one entry: an
existing `brulion:` entry is replaced in place (keeping its line ending; duplicates are dropped),
a missing one is appended before the closing `---`, and a note without frontmatter gets
`---` / `brulion: …` / `---` in front (after a BOM, with the note's line ending). Other keys,
comments, their order, line endings and the body stay byte-for-byte. Removing the key (no UI
offers it) also removes a frontmatter block that holds nothing else afterwards. Frontmatter that
cannot be edited safely (malformed YAML, a `brulion` key that is not on a line of its own at
the start of the line, e.g. in an indented mapping, or YAML that is no mapping at all — a list,
a single value, or plain text between a first `---` and a later one used as horizontal rules) is
left unchanged — a second `brulion` entry is never added, because other YAML readers refuse
duplicate keys. Obsidian and Logseq show `brulion` as an ordinary page property.

### Note options

A note can set how it is shown where it should differ from the device's settings (Settings →
Editor) — on every device it syncs to — with page properties (`markdown/noteoptions.h`; YAML
frontmatter or the leading `key:: value` lines, keys in any case):

```yaml
---
line-numbers: true     # numery-linii — line numbers beside the code blocks
picture-frames: false  # ramki — a hairline frame around the pictures
picture-backing: true  # jasne-tlo — a light background under the pictures in a dark theme
text-width: wide       # szerokosc-tekstu — narrow | normal | wide | full (wąska | normalna | szeroka | pełna)
tasks: ignore          # zadania: ignoruj — §5 "Ignoring a page's tasks"
---
```

* **Flags** (`line-numbers`, `picture-frames`, `picture-backing`): `true` / `yes` / `tak` / `on` / `1` or `false` /
  `no` / `nie` / `off` / `0` (any case; a list's first item); **a width**: `narrow`, `normal`,
  `wide`, `full` or `wąska`, `normalna`, `szeroka`, `pełna` (any case, diacritics optional) — the
  device setting's choices (600, 680, 960 px, the full width). Any other value is no option.
* Each option is read from the first of its keys the note has, the English one before the Polish
  one (`tasks` / `zadania`: either, as §5 reads them); a note without it — or with a value that is
  none — follows the device's setting. Block properties are no note options.
* **Writing** (the page menu's "Note options…", docs/UI.md "Note options"): through the page-property
  edits above, so only the option's line changes and each change is one undo step. A key the note
  has keeps its place, spelling and language (a width written in it in that language); a new one
  is the interface's (`numery-linii` with a Polish interface, else `line-numbers`), where new
  properties go. Flags are written `true` / `false` (a checkbox in the properties panel). "As in
  Settings" removes every spelling of the option, in both blocks.
* What the options change is only how the app shows the note: the file, copies, exports and
  published pages are the same with any of them.

### Publishing

Publishing (docs/UI.md "Publishing") reads one page property: **`publish`** (also `publikuj`, any
letter case; frontmatter `publish: false` or a `publish:: false` line) — `true` / `yes` / `tak` /
`1` / `on` or `false` / `no` / `nie` / `0` / `off`; anything else is no mark
(`publish::publishFlag`). `publish: false` keeps a page off every target, also when it is named by
itself; a target set to "Only pages marked publish: true" publishes only pages marked `true` (and
pages added by themselves). Obsidian Publish reads the same key.

Encrypted text is never published: a page whose frontmatter says `encrypted: true` (or
`zaszyfrowana: tak`), files named `*.mdenc`, `*.encrypted`, `*.enc`, `*.age`, `*.gpg`, `*.pgp`,
`*.asc`, `*.aes`, and inside a published page every encrypted fragment is cut out
(`publish::stripEncrypted`; the text around stays byte for byte): the encrypted fragments of §11
"Encrypted text" as the encrypted notes read them (every Meld Encrypt version, hidden in `%%…%%` or
not), then anything that only looks like one (the lock-with-key emoji U+1F510, text, the emoji
again), fenced blocks whose language is `encrypted`, `encrypt`, `crypt`, `secret`, `age`, `pgp` or
`brulion-encrypted` (also inside a list item), and armoured `-----BEGIN PGP MESSAGE-----` /
`-----BEGIN AGE ENCRYPTED FILE-----` blocks. A page with nothing but such fragments (and its
frontmatter) is left out as a whole.

### Comments

Notes of a shared notebook take comments: a remark on a page, or on one of its blocks, that is not
part of the note's text. Each comment is **a file of its own** in `.brulion/comments/`, so two
people commenting at once never write the same file (no sync conflict, no merge):

```
.brulion/comments/20261129-101200-ania-k3f9.md
```

The file name is the comment's id: the time it was written (`yyyyMMdd-HHmmss`, the writer's local
time), the author's name as a file name keeps it (`a`–`z`, `0`–`9`, `-`, diacritics folded; at most
32; `anon` for none) and four random letters; it sorts by time. The file is Markdown with a
frontmatter:

```markdown
---
note: Projekty/Dom.md
block: k3f9ab
author: Ania
created: 2026-11-29T10:12:00
reply-to: 20261129-100500-jan-p2x1
resolved: true
---
Czy **parter** zostaje na wiosnę?
```

* `note` (required): the page's path in the notebook (refused: none, or a path above the notebook).
  `block`: the block's id (`^k3f9ab` of §4; a leading `^` is read too) when the comment is on a
  block; none: the page. `author`: a name as the writer typed it; `created`: local time, ISO without
  a zone (as reminders, §6). `reply-to`: the id of the comment answered (an answer to an answer joins
  the same thread; an answer to a comment that is gone starts a thread of its own).
  `resolved: true` closes a thread (on its first comment; none: open). Keys Brulion does not know
  stay as they are when it writes the file again.
* The body is the comment's text (Markdown). A comment is never a page: never indexed, never in
  search, links, tasks or views.
* Renaming or moving a page rewrites its comments' `note` (one file each); deleting a page leaves
  them (restoring it brings them back).
* Synced and backed up like `.brulion/config.json` and `.brulion/dictionary.txt`
  (`is_notebook_data_file` / `Vault::notebook_data_files()`): Nextcloud (WebDAV), a device folder,
  Syncthing, GitHub/GitLab/Forgejo repository sync, and ZIP backups all carry `.brulion/comments/`
  (its `.md` files directly inside the folder, excluding dotfiles and deeper subfolders; other hidden
  files in a Git repository, such as `.gitignore` and `.github/…`, stay untouched). On backup
  restore, `.brulion/config.json`, `.brulion/dictionary.txt`, and `.brulion/comments/*.md` are
  restored when present and never moved to the trash when absent from an older backup.

## 5. Tasks (Obsidian Tasks compatible)

A list item starting with a checkbox:

| Checkbox | Status |
|---|---|
| `- [ ]` | `todo` |
| `- [/]` | `doing` |
| `- [x]` / `- [X]` | `done` |
| `- [-]` | `cancelled` |
| `- [>]` | `deferred` |

Logseq markers are also tasks: `- TODO`/`- LATER` → todo, `- DOING`/`- NOW` → doing,
`- DONE` → done, `- CANCELED`/`- CANCELLED` → cancelled, `- WAITING` → deferred.
Logseq priorities `[#A]`/`[#B]`/`[#C]` map to high/medium/low.

Metadata tokens anywhere on the task's first line, outside code spans and formulas (Obsidian
Tasks signifiers); dates are `YYYY-MM-DD`, Brulion additionally allows an optional ` HH:mm`
after due/scheduled/start:

| Token | Field |
|---|---|
| `📅 2026-10-15` | due (deadline) |
| `⏳ 2026-10-15` | scheduled |
| `🛫 2026-10-15` | start |
| `➕ 2026-10-14` | created |
| `✅ 2026-10-14` | done date |
| `❌ 2026-10-14` | cancelled date |
| `🔁 every week` | recurrence (see §7) |
| `🔺` `⏫` `🔼` `🔽` `⏬` | priority highest / high / medium / low / lowest |

Logseq planning lines inside the block are understood too:
`SCHEDULED: <2026-10-15 Thu 10:00 .+1w>` and `DEADLINE: <2026-10-20 Tue>` (repeaters
`+1d`, `++1w`, `.+1m`, `+1y` → recurrence).

**Completing a recurring task** inserts the next occurrence as a new task line directly
above the completed one (dates shifted by the rule), exactly like Obsidian Tasks, and the
completed line gets `✅ <today>`. The new line is a task of its own: `➕` is today, and the
completed one's `✅` / `❌`, block id and `🆔` are not copied — the id stays with the completed
task, so what waited for it (`⛔`, "Dependencies" below) is released.

### Ignoring a page's tasks

A page whose checkboxes are no tasks of yours — a checklist to copy, a packing list, a book's
notes — keeps them out of the task lists with the page property `zadania:: ignoruj`
(`tasks:: ignore`; in a frontmatter `zadania: ignoruj`; keys and values in any case). Its tasks
are then left out of the Tasks view, the calendar, `type:tasks` queries (§10), the widgets and the
command line's task lists — unless a query names pages or folders (`page:`, `path:`), which asks
for those pages' tasks, these too. The checkboxes stay checkboxes on the page (checked off,
completed, recurring as ever), blocks queries still find their lines, and their reminders still
ring. The page menu's "Ignore tasks on this page" writes the property ("Show this page's tasks in
Tasks" removes it), and so does the switch "Tasks in Tasks and the calendar" of "Note options…"
(§4 "Note options"): `markdown::tasksIgnored`.

### Habits

Recurring points of the day (the built-in WebAssembly plugin `plugins/nawyki/`, compiled into
`rust/crates/brulion-wasm-plugins/builtin/nawyki.wasm`, with pure-Blood equivalent in
`blood/wasm-plugins/nawyki/`; `docs/EXTENSIONS.md`; reading, counting and writing a check all there), kept as plain Markdown that Obsidian and Logseq read as ordinary blocks and tasks: a habit is **defined**
once, and each day's **check** is a task in that day's daily note — so it syncs and merges like any
note, and a tick in the journal itself counts.

**Definition** — a block (list item or paragraph) with the property `habit::` (or `nawyk::`); its
text is the habit's name. Of several in one block the last counts, `habit::` before `nawyk::`. A page
whose page properties (YAML frontmatter or leading `key:: value` lines) have `habit` is a habit named
by its title. A page's own definition is read as §4 reads page properties (the YAML and the
leading lines together): `habit`, else `nawyk`, is the schedule, `start`, else `od`, the start, and
the name is the page's title (its file name, not `title:`). A `habit:` with nothing behind it in
YAML is no property; `habit: ""` is one. Of one page its own definition goes before those of its
blocks. Anywhere in the notebook; Brulion's "Add habit" appends `- Name` and
`  habit:: schedule` (`codziennie` / `every day` when none was given) to the page holding the first
habit a block defines, else to `Nawyki.md` (`Habits.md` in English), made where new pages go — or to
`Lista nawyków.md` (`Habit list.md`) when that name is occupied by a plugin override page (§13). When a deleted habit is added again and its definition
still stands in a note, or one of its very name has been written since (a page counts too), the
Habits view changes that one instead of adding a second: the value of
`habit::` / `nawyk::` becomes the schedule chosen, and the block's own `start::` / `od::` line goes
(a block id at its end moves to the block's last line). Every other byte stays. Of a YAML
frontmatter only the value changes, where it stands on the line of its key, plain or in quotes
(which stay): a list, a value over several lines, a key written twice, an anchor, an alias or a tag
(`&a`, `*a`, `!!str`), a line with a comment, or a
`start:` that would have to go leave the page as it is. Text that only looks like a definition is
never changed: a cell of a table, a sentence with `habit::` in it, code, a formula, `habit::` right
below a heading, or a line that has a comment or stands in one. The view shows such text as a habit
where nothing else defines the name, except for `habit::` between backticks, which is no habit; a
real definition goes before it.

```markdown
- Medytacja
  habit:: codziennie
- Bieganie #zdrowie
  habit:: pn, śr, pt
  start:: 2026-10-05
- Czytanie
  habit:: 3 razy w tygodniu
```

* **Name**: the block's first line with tags dropped and `[[links]]` as their labels (alias, else
  the target's last part); compared case-insensitively (NFC, case folded, spaces collapsed — not
  diacritic-insensitive). A name defined twice: the first definition (by path, then document
  order) counts, the other is shown as a problem. A block without a name defines nothing. The
  Habits view shows a block's name the same way, unless only the tags tell a habit apart from
  another one (see below); such a habit, and the file and the checks, keep the whole name. A habit
  added under a shown name, where one definition alone is shown so and no habit follows it, is that
  definition's: it takes its whole name, and the days checked under it count again (not where a
  habit of the typed name itself was deleted or renamed: that one is added again).
* **Schedule** (the property's value; Polish, English or German, diacritics optional; the recurrence parser
  of §7 where it fits):

  | Written | Due |
  |---|---|
  | empty, `codziennie`, `daily`, `every day`, `co 2 dni`, `every 3 days`, `täglich`, `alle 3 Tage` | every (n-th) day from the start |
  | `pn, śr, pt`, `poniedziałek i czwartek`, `mon, fri`, `w dni robocze`, `every weekday`, `co tydzień w poniedziałek, piątek`, `every 2 weeks on Monday`, `Mo, Mi, Fr`, `werktags` | those weekdays (of every n-th week, counted from the start's week) |
  | `co miesiąc 15.`, `every month on the 15th`, `co miesiąc ostatniego` | that day of the month (31 → the month's last day) |
  | `3 razy w tygodniu`, `3x w tygodniu`, `3/tydz`, `3 dni w tygodniu`, `raz w miesiącu`, `dwa razy w miesiącu`, `5 razy na 2 tygodnie`, `3 times a week`, `twice a month`, `3x/week`, `3-mal pro Woche`, `einmal im Monat`, `5-mal in 2 Wochen`; also `co tydzień` / `every week` / `co miesiąc` / `every year` (= once per period, any day) | at least N days in every week (by `weekStartsOn`), month or year — or block of n periods counted from the start's |

  Not understood (`co drugi wtorek`, `8 razy w tygodniu`, `every month on the 2nd Tuesday`): the
  habit is listed with a problem and has no statistics. `when done` / `po wykonaniu` is ignored.
* `start::` (or `od::`): the first day counted (`2026-10-05`, `[[2026-10-05]]`, a YAML date);
  without it, the habit's earliest recorded day up to today — a check of any state in a daily note
  (`[x]`, `[-]`, `[ ]`, `[/]`, `[>]`, `TODO`…), or a day kept in `.brulion/habits.json` (also one
  with a number below the target) —, else today. Taking the earliest tick back in the view does not
  move the start: the check in the note is `[ ]` then, and a day no note has a check for stays in
  `.brulion/habits.json` as open (`clearedDates`). Taking the check out of the note, or deleting the
  note, does: an open check goes with it.
* A habit's definition in a note is the source of truth for its schedule and `start::`, unless
  another schedule was chosen in the habit form: that one counts until both are the same again.
  A habit renamed in the view goes on following its definition under the old name, also when a page
  is called as it is now. A page renamed in the app takes its habit along, with its days, unless
  another habit has the new name: that one then has the checks that link to the page. A habit that
  was given another name in the view keeps that name, and its days. One that was never saved (no
  tick or change in the view) is new under the new name: of its checks those that link to the page
  count. A page renamed by `brulion-cli rename` or another program brings a new habit, and the old
  one keeps the other days. The choice is
  kept in `.brulion/habits.json`, also when a synced device with Brulion 0.53.0
  writes that file. 0.53.0 did not say there where a schedule came from, so one that is not what
  it read in the note counts as chosen. The schedule the definition writes, chosen again in the
  form, is no other one. The file is written at a tick or a change in the Habits view, not by
  looking at it: a note edited between two of them is compared with what the last one left. So one
  order cannot be told from a choice that still holds: the note edited to say what was chosen in the
  form and then edited again, with no tick or change in the view between — the chosen schedule goes
  on counting until the note says it again or the note's own is chosen there.
* Brulion 0.54.0 and older did not show a habit of a YAML frontmatter. A habit that
  `.brulion/habits.json` holds under that name by then (a tick or a change in the view writes all of
  them there) keeps its schedule and days, and there is no second one beside it, also where its name
  has a tag or a link: a page brings no habit while another one, also one a block defines, is called
  so but for a tag or a link, and takes no place of that one when it is deleted or renamed. Such a
  page is not changed by a habit added under its name; one added with the page's own schedule is the
  page's. The page stays held back until then, but a block of its very name defines a habit as ever.
  Where another note defines the name too (the one "Add habit" wrote, say), it goes on following
  that definition until it and the page say the same, schedule and start: from the next tick or
  change on it then follows the page. That is reached by editing either note, or by choosing the
  page's schedule in the form where the two starts are the same; or remove the other definition.
  `brulion-cli habit list` takes the first by path meanwhile. Without another definition its
  schedule counts as chosen in the form, and it takes the page's `start:`.
* Deleting a habit in the view leaves its definition in the note and hides it there. Added again, the
  habit follows the note from the moment its definition was brought in line with what was chosen;
  where that is not done (the note could not be written, had just been changed or is not UTF-8, the
  text only looks like a definition, or the notes were not to be written, also while that note is not
  here yet), it follows no note and keeps the schedule and start it has. So does a habit that was
  added again in 0.54.0 or older, and a new one with the old name of a renamed habit: that one keeps
  the definition, and no second one is written. Of two habits of one name the first follows the
  definition; when it is deleted, the other one takes its place only if it has the same schedule and
  start. In short: adding, renaming or deleting a habit never changes the schedule or `start::`
  another one counts by. Days that only `.brulion/habits.json` has go with a deleted habit; days
  checked in the notes come back with a habit of that name.

**Check** — in a daily note, a task tagged `#nawyk` or `#habit` (the block's own tags) whose name
(the same rule as above) is the habit's; a Logseq keyword task counts too:

```markdown
- [x] Medytacja #nawyk ✅ 2026-11-03
- [-] Bieganie #nawyk ❌ 2026-11-03
- DONE Czytanie #habit
```

| Task | The day |
|---|---|
| `[x]`, `DONE` | done |
| `[-]`, `CANCELLED` | skipped — excused: neither done nor missed, the streak goes on |
| `[ ]`, `[/]`, `[>]`, `TODO` … | not done (open) |

Several checks of one habit on one day (also in two notes of one day): done wins over skipped over
open. Checks on other pages, untagged tasks and blocks that define a habit are no checks. A journal
template may list the habits as `- [ ] Medytacja #nawyk` lines: each day starts with them open.
Two habits may differ in their tags alone (`Leki #rano`, `Leki #wieczór`, or `Bieg` beside
`Bieg #sport`): a check belongs to the habit with its very tags, else to the first of them — in
the Habits view, one with the name and tags of a habit deleted or renamed there belongs to none of
the others. This holds when an untagged habit (`Bieg`) is deleted or renamed beside a tagged one
(`Bieg #sport`): in the Habits view `- [x] Bieg #nawyk` belongs to none of the others, because past
checks of the deleted habit cannot be told from new untagged checks (the extension `nawyki` and
`brulion-cli habit` do not read `.brulion/habits.json`, so they know only the definitions in the
notes).

**Days in `.brulion/habits.json`** (the Habits view; the extension `nawyki` and `brulion-cli habit`
read the daily notes alone). The file has days of its own: those ticked in the view of an older
version, which wrote no notes, those with no place in a note (below), and those of a note that was
deleted, moved, renamed or merged into another one in Brulion. They count until they are changed in
the view. An **open** check of that day takes nothing from them, as a journal template puts one into
every day, nor does a **skipped** one from a day that is done in the file: to skip such a day, set it
in the view. A done check makes the day the note's.

Of the days ticked in the notes the file has copies (`journalDates`): for older versions, which read
this file alone, and for a day whose note is encrypted, not synced yet or deleted by another program.
Where the day's note can be read, it says what the day is. A check opened or deleted there is gone
from the view, too, whoever changed the note: the person, another program, or a sync that brings an
older version of it. So is a day whose note another program deleted, once it has a new note without
the check. Of open checks the file has copies of their own (`openDates`), which count only while the
day's note is there and cannot be read, as when it is encrypted: they keep the habit's start.

The file is plain text: encrypting a note does not hide which habits were ticked that day. A habit
defined in that note alone is not written there by it, but one that an earlier change of any habit
wrote there stays. A file that is damaged, over 4 MiB or cannot be read is never written over: every
change of a habit, and encrypting a daily note with ticks, is refused until it is restored or
renamed.

**What Brulion writes** (the Habits view, `brulion-cli habit set`, the `nawyki` extension): it
looks at the day's checks in every daily note of that day (two notes of one day, files named both
ways, are one day here too). "Skipped" with a done check on that day sets every done check to `[-]`
(as done would win), leaving open checks untouched; "Not done" sets every done and skipped check
back to `[ ]` across the day's notes and writes nothing when there is none. Otherwise, if a check
already has the status asked for, nothing is written; else the day's first check of the habit gets
the status (§5 `setTaskStatus`: `✅ today` / `❌ today`, a Logseq keyword stays one). Without one,
a new line — one line, `- [x] Name #nawyk ✅ today` (`- [-] Name #nawyk ❌ today` for a skipped
day; `#habit` when notes are written in English; a page habit as `[[Name]]`) — goes right after the
last check of any habit in the first of those notes that has one, with that line's indentation,
else as the day's note's last block (a template's empty last bullet is filled). The daily note is
created from the journal template only then, and a template that already lists the habit has its
own line ticked rather than a second line added (or a new line inserted after the template's other
habit checks). No note is changed or created when a new line would not be read back as a check — at
the end of an unclosed code block or comment, for a name containing a task sign or comment
(`Leki ⏫` is a task "Leki" of high priority), or for a page whose title a link cannot say
(`Bieg #sport`, `C# nauka`, `A|B`) — nor beside an encrypted daily note (a check already standing
in a plain note of that day is still set). Every other byte stays.

Two further capabilities are specific to the Habits view because the sandboxed plugin host API
exposes only indexed Markdown notes (not `.brulion/habits.json` or unindexed conflict copies):

* A conflict copy that a sync left of the day's note (`….sync-conflict-….md`) counts like a second
  note of that day until the two are put into one, as the tick may be in the copy alone. Its checks
  are taken back or skipped with the others; a new line goes into the day's note, never into the
  copy.
* When a day has no place for its check in a note (encrypted day, unclosed code block or comment,
  or a name that cannot be read back as a check), the Habits view records the day in
  `.brulion/habits.json` without changing or creating a note, whereas `brulion-cli habit set` and
  the `nawyki` extension refuse the write (`bad_name` / error toast) without modifying any note.

**Counting** (local calendar days — no times, no time zones, so DST and year boundaries change
nothing; at most the last 3660 days):

* Days, weekdays, month days: each due day from the start to today is done, skipped, missed (a
  due day before today without a done or skipped check — also a day **without a daily note**) or,
  today, pending (not done yet: it does not break the streak). The current streak counts the due
  days done in a row up to today, skipped ones passed over; extra days done off the schedule are
  shown but not counted. Completion rate = due days done / (done + missed).
* N times per period: a period is met with N days done (each skipped day needs one fewer; all
  skipped: excused), missed when it ended with fewer, and today's period is pending until met.
  The start's period, when the habit starts inside it, counts only when met. Streaks count
  periods met in a row; the rate is periods met / (met + missed).

### Gym

Workouts written in daily notes, read by the built-in gym WebAssembly plugin (`plugins/silownia/`,
compiled into `rust/crates/brulion-wasm-plugins/builtin/silownia.wasm`, with pure-Blood equivalent
in `blood/wasm-plugins/silownia/`; `docs/EXTENSIONS.md`; on in Settings → Extensions) and by any app as an ordinary
outline. A **workout** is a block tagged `#trening` (`#workout`) in a daily note; its child blocks
are **exercise lines**. A tagged line without children is a workout of one exercise.

```markdown
- Trening A #trening
  plan:: [[Trening A]]
  - [x] [[Przysiad]] 100 kg 5×5
  - [x] [[Wyciskanie leżąc]] 60 kg × 10; 80 kg × 5, 5, 4 @9
  - [x] [[Podciąganie]] MC × 10, 8, 6
  - [ ] [[Dipy]] MC+10 kg 3×8
  - [[Deska]] 3×60 s
- [[Bieg]] 5 km 27:30 #trening
```

* **Exercise**: a `[[link]]` at the start (`[[Target|alias]]` too; the page need not exist), else the
  words before the first number, `MC`/`BW` or `@`. Names compare case- and diacritic-insensitively.
* **Sets** (Brulion writes the first form of each row, reads all; `×` may be typed `x`, `X` or `*`):

  | Written | Means |
  |---|---|
  | `100 kg 5×5`, `5x5 100 kg`, `5 x 5 x 100 kg` | 5 sets of 5 reps at 100 kg |
  | `80 kg × 5, 5, 4`, `80 kg × 5,5,4` | sets of 5, 5 and 4 reps at 80 kg |
  | `60 kg × 10; 80 kg × 5, 5, 4` (also `,` before a new weight) | groups at different weights |
  | `42,5 kg`, `42.5 kg`, `225 lb` | decimal comma or point; kg or lb |
  | `3×8` | sets with the load not written (a plan's line; bodyweight written without MC); with no weight in force yet, a bare integer `60 × 5` is still 60 sets of 5, while `72,5 × 5`, `60 5×5`, `5×5 60`, and `60 × 5, 5` (when the first integer is 10 or more and exceeds every rep) read it as a weight in the gym's unit; after `;` following a weight, `a × b` is a weight when `a` is at least the previous weight (or at least half of it, above `b`, and ≥ 20), except a whole number below 10 stays a count when the sets at the previous weight were written with a count (`4 kg 3×12; 4×10`, `100 kg 5×5; 3×8`, vs `2,5 × 15; 5 × 12; 7,5 × 10` and `72,5 × 5; 75 × 5`) |
  | `MC × 10, 8, 6`, `MC 3×8`, `MC+10 kg 3×8`, `MC-20 kg × 5` | bodyweight (`MC` masa ciała, `BW`), weighted or assisted |
  | `3×60 s`, `45 s`, `10 min`, `3×2 min` | timed sets |
  | `5 km 27:30`, `42,2 km 1:35:10` | distance and time |
  | `@8`, `@7,5` | RPE of the sets since the last weight |
  | `(…)`, `— …`, `// …`, other words, `#tags` | kept as written after the sets |

  An Obsidian Tasks date (`✅ 2026-11-04`…) and a block id stay where they are. A count is capped at
  100 sets; a line over 2000 bytes is no exercise.
* **Status**: a plain bullet or a done task (`[x]`, Logseq `DONE`) is history; an open task (`[ ]`)
  is planned, a cancelled one (`[-]`) does not count. These checkboxes are the sets' status, not
  tasks: the blocks under a workout block (`#trening` / `#workout` in a daily note, any depth) are
  left out of `type:tasks` — the Tasks view, task queries (§10), the widgets — unless the query
  asks for the tag (`tag:trening`). The tagged line itself stays a task (`- [ ] Siłownia #trening`).
  The first set logged as done to an open line (`gym.logSet`, "Log workout set") ticks it; the sets
  it planned, which that does not count as done, stay behind as a comment, and further sets go
  before it: `- [x] [[Przysiad]] 80 kg × 5; 80 kg × 5 (plan: 80 kg 3×5)`.
* **More than one workout in a day**: a set logged in the app goes into the last workout that has or
  plans its exercise, else under the last one that is not an exercise itself (as
  `- [[Bieg]] 5 km 27:30 #trening` is), else into a new workout. A cancelled workout and one in a
  code block are passed over.
* **Plans**: a page tagged `plan-treningowy` (`workout-plan`: `tags:: plan-treningowy`) whose top-level
  blocks are exercise lines, usually without weights (`[[Przysiad]] 3×5`); `progresja:: +5 kg`
  (`progression::`) under a line sets its step (default 2,5 kg, 5 lb), `przerwa:: 3 min` (`rest::`)
  on the plan page or the workout the rest timer (else the gym's **Rest between sets** setting, 2 min
  by default). "Start a workout" appends to today's
  note `- <plan> #trening`, `plan:: [[<plan>]]` and the plan's lines as open tasks, each at the last
  session's top weight — one step heavier when every planned set was done there with the planned
  reps.
* **Numbers**: the estimated one-rep max is Epley's (1–12 reps, kg; lb converted), volume Σ weight ×
  reps; a bodyweight set's volume is the logged body weight (below) of its day — the last weigh-in
  on or before it, else the first after it — plus or minus its added weight, none without
  weigh-ins; it has no one-rep max. Shown in the gym's **Weight unit** setting (kg or lb, per
  device; the Gym view's kg / lb switch is the same setting); a line without a unit is in it too.
* **Muscles** (the weekly volume): an exercise's page's `miesnie::` (`muscles::`: the primary
  muscles) and `miesnie-pomocnicze::` (`secondary-muscles::`), names in either language or the
  catalog's (`klatka piersiowa`, `chest`, `przednie aktony barków` → shoulders); else the catalog's
  exercise the page's `katalog::` (`catalog::`, its id) or the exercise's name or alias means
  ("Przysiad" is `back-squat`). A name the catalog does not know is a muscle group of its own.
  (Property keys are ASCII, §4: an older page's `mięśnie::` line is read as well.) Every primary
  muscle gets the set's whole volume and the set, every secondary muscle half of both; a timed set
  or a distance is a set without volume. Weeks start on the notebook's first day of the week.
* **The catalog**: Brulion's 51 exercises (their ids stay) and free-exercise-db's (the Unlicense,
  `scripts/gym-catalog.py`), with Polish names for the common ones — 879 exercises, about 220
  translated. Its data are resources of the app: `exercises.json` (239 KB, 33 KB compressed) and
  `exercise-instructions.json` (607 KB, 130 KB compressed; read one exercise at a time; the
  English instructions) and `exercise-instructions-pl.json` (569 KB, 131 KB compressed: the Polish
  translation of every exercise's instructions, written by hand in metric units —
  `scripts/gym-catalog.py` does not touch it: the same ids, the same number of steps, every exercise
  with English instructions, no inches, feet or pounds, verified in `rust/crates/brulion-wasm-plugins`
  tests), so the bundled gzipped catalog adds about 270 KB across the desktop, Android, and browser
  builds. The exercises' pictures (two of 873 exercises each — where the movement starts and where it ends —,
  about 70 MB) are not bundled: an exercise says how many it has (`pictures`) and the catalog's
  `source.pictures` is the address they are under at the pinned commit
  (`https://raw.githubusercontent.com/yuhonas/free-exercise-db/<commit>/exercises/<source>/0.jpg`);
  the exercise view shows them as pictures from the internet (§2: from the device's cache, fetched
  once allowed), and nothing writes them into notes. "Exercise from the catalog" writes a page:

  ```markdown
  katalog:: back-squat
  miesnie:: czworogłowe uda
  miesnie-pomocnicze:: łydki, pośladki, dwugłowe uda, dolna część pleców
  sprzet:: sztanga
  kategoria:: siłowe
  poziom:: początkujący

  ## Wykonanie

  1. This exercise is best performed inside a squat rack …
  ```

  (In English `catalog::`, `muscles::`, `secondary-muscles::`, `equipment::`, `category::`,
  `level::`, `## Instructions`; the instructions are free-exercise-db's English. In Polish — the
  notebook's language for the page, the app's language for the exercise view — they are the Polish
  translation.)
* **Weigh-ins** (the body weight log): a block tagged `#waga` (`#weight`) in a daily note — its
  weight with `kg`, `lb` or `lbs` (a number alone: the setting's unit), optionally the body fat
  `18 %`, any other words and tags as notes, in any order:

  | Written | Read |
  |---|---|
  | `- 82,5 kg #waga` | 82,5 kg |
  | `- 82,5 kg 18 % rano #waga` | 82,5 kg, 18 % body fat, the note "rano" |
  | `- Waga: 82.5kg 18,5% #Waga` | 82,5 kg, 18,5 %, the note "Waga:" |
  | `- 181 lb #weight` | 181 lb (82,1 kg) |
  | `- #waga 80` | 80 in the setting's unit |
  | `- 18 % #waga`, `- 0 kg #waga` | no weigh-in |

  Brulion writes `- 82,5 kg 18 % rano #waga` (`- 82.5 kg 18% morning #weight` in English) at the end
  of the day's note; a day's last weigh-in counts for that day. The **trend** is an average smoothed
  by 10 % a day (the Hacker's Diet's): over a gap of n days the next weigh-in moves it by 1 − 0,9ⁿ
  of the difference. A line over 2000 bytes is no weigh-in.

### Dependencies (Obsidian Tasks `🆔` / `⛔`)

| Token | Meaning |
|---|---|
| `🆔 abc123` | the task's id: one or more of `[A-Za-z0-9_-]` (case-sensitive; the first `🆔` of the line counts) |
| `⛔ abc123` / `⛔ abc123,def456` | the task waits for the tasks with those ids (blanks around commas allowed; several `⛔` tokens add up) |

* A task is **blocked** while it is not done or cancelled and one of the tasks it depends on —
  every task in the notebook carrying that `🆔` (an id written twice: all of them) — is not done
  or cancelled (todo, doing and deferred tasks block). The task itself is left out (`🆔 a ⛔ a`
  blocks nothing).
* A task is **blocking** while it has a `🆔`, is not done or cancelled, and a task that is not done
  or cancelled waits for it.
* An id no task carries does not block; it is flagged (the `⛔` chip shows `⛔ id?`, the Tasks view
  "Missing dependency"). A **cycle** (`A ⛔ b`, `B ⛔ a`, or longer, through tasks that are not done or
  cancelled) is flagged too ("Dependency cycle"); both tasks stay blocked until one of them is
  done or cancelled. Only direct dependencies decide blocking, so a cycle never loops. In the Tasks
  view a task that is done or cancelled is never blocked and flags no cycle or missing id (nothing
  is left to fix); its `⛔` chips still show what it waited for.
* An id stops at the first other character: `🆔 zadanie-ąę` is the id `zadanie-` followed by text.
* Brulion writes them in Obsidian Tasks' order: description, `🆔`, `⛔`, priority, `🔁`, dates — a
  new `🆔` before the first metadata token of the line (at its end, before a block id, when it has
  none), a new `⛔ id` right after the `🆔` (or where it would go), a further id appended to an
  existing `⛔` as `,id`. Generated ids are 6 characters `[a-z0-9]` unused in the notebook.
* The editor, query results and Tasks show `⛔` as a chip per id with the text of the task it waits
  for (red while it is open, green once it is done or cancelled), a link to that task: in Tasks a
  click selects it in the list, or opens its note when the list does not show it. A missing id is
  the red chip `id?`, and the task's card in Tasks says "Missing dependency"; a task on a cycle
  carries a "Dependency cycle" chip and the card shows how many open tasks it blocks. A task's own
  id that no other task carries has no chip (the cycle flag says it). The state of every task
  is worked out once per list (`tasks.list`: linear in the tasks and their ids, no recursion, so a chain
  of thousands is one pass; `brulion-cli task list` reads the same answer for an open task), also after a change made on disk.
  Queries filter with `is:blocked` / `is:blocking` (§10).

### Subtasks

A task's **progress** "3/5" counts the tasks among its descendants (child list items at any depth,
also below a child that is no task): done ones over all but the cancelled ones — a cancelled
subtask is neither done nor waiting. Without subtasks (or only cancelled ones) no counter is shown.
The counter follows the parent's own page (no index needed) and is shown after its text in the
editor, query results and Tasks.

The Tasks view lists a task's subtasks under it (indented, in the note's order, also the done ones)
in the task's section; a subtask nested deeper follows its nearest task. A subtask that belongs to
an earlier section than the one its task is shown in (overdue under a task for next week, open under
a done one) is listed on its own in its section, so it is never hidden below a later date. Filters
apply to subtasks as to any task: a subtask that does not match is not shown, and a matching one
whose task does not match is listed on its own. A task's subtasks fold in the list (a view state:
nothing is written into the note, unlike a folded block's `collapsed:: true`).

### Tasks synced with CalDAV

A CalDAV calendar whose tasks the user syncs with the notebook (docs/UI.md "Calendars") keeps
each of its tasks (VTODO) as an ordinary task line — nothing new to learn, every task feature
works on it — and the line keeps its task by its **block id**:

```markdown
- [ ] Kupić mleko #zakupy ⏫ 📅 2026-11-21 ⏰ 2026-11-21 17:30 ^c8ox0d31vdpib
  Pełnotłuste, dwa kartony
	- [ ] Chleb ^cbofyt3gl0b4t
- [ ] Nowe zadanie z Brulionu 📅 2026-11-25 ^k3x9a2b4c6d8
```

* **The id.** A task made on the server gets `^c` and 12 characters of its UID's hash (base 36):
  every device reaches the same id from the same UID. A line written in Brulion is sent with the
  UID `brulion-<its block id>` — a line without an id gets a 12-character one when it is sent.
  Block ids are hidden in Brulion's editor and in Obsidian's reading view; Obsidian Tasks keeps
  them at the end of the line. A line moved to another page (the journal) stays the same task: it
  is found by its id anywhere in the notebook.
* **Where new tasks go.** The server's new tasks are appended to the calendar's page (chosen per
  calendar; by default `Kalendarze/<calendar>.md`, `Calendars/<calendar>.md` in English), a subtask
  (RELATED-TO) under its parent's line. New open task lines **of that page** go to the server; done
  or cancelled ones written there by hand stay notes, and tasks elsewhere in the notebook are never
  sent unless they were synced before.
* **What maps to what** (each field compared on its own, so a change on one side never undoes a
  change of another field on the other):

  | Task line | VTODO |
  |---|---|
  | the text (without the trailing tags) | SUMMARY |
  | `[ ]` `[/]` `[x]` `[-]` (`[>]` counts as to do) | STATUS NEEDS-ACTION, IN-PROCESS, COMPLETED, CANCELLED |
  | `📅` | DUE |
  | `⏳` (or `🛫` when the line has it instead) | DTSTART |
  | `🔺` / `⏫` · `🔼` · `🔽` / `⏬` | PRIORITY 1 · 5 · 9 (read: 1–4 high, 5 medium, 6–9 low) |
  | `✅` | COMPLETED (UTC; the local date) |
  | `🔁` | RRULE (§7; a rule Brulion cannot write — "every second Tuesday" — shows no 🔁 and stays on the server as it is) |
  | `⏰` / `⏰!` | VALARM DISPLAY / AUDIO, an absolute trigger (a done task's alarms are not sent) |
  | the trailing `#tags` of the text | CATEGORIES (a category with spaces becomes `#Dom-i-ogród`) |
  | the continuation lines (not properties or drawers) | DESCRIPTION (a line that would start a list or a heading gets a `\`) |
  | nesting under a synced task | RELATED-TO;RELTYPE=PARENT (sent when a task is created, and again when the line is moved under another synced task or out to the top level; the server's own move moves the line) |

  Dates without a time are DATE values; times are wall-clock times written with the device's zone
  (TZID and a VTIMEZONE) and read in it. Everything else of the server's VTODO (X- properties,
  attachments, e-mail alarms, SEQUENCE + 1) is kept: Brulion patches the fields that changed.
* **Moving a subtask.** The nesting is a field like the others: a synced line moved under another
  synced task (or out to the top level) changes its VTODO's PARENT relation on the next sync —
  RELATED-TO with another RELTYPE (CHILD, SIBLING) stays as the server has it — and it is one of
  the fields merged when both sides changed. The parent is the synced task of the same calendar
  the line is nested under, so a line moved under a line that was written a moment ago (not sent
  yet) gets it on the sync after. A task the *server* moved under another (another app changed its
  RELATED-TO) moves in the notes too: its line, with the blocks nested in it, becomes the last
  child of its new parent's line; moved out to the top level, it follows the top-level item it was
  nested in. It stays where it is when the new parent's line is in another note or is nested in
  the line itself. Where both sides moved it, the line's place wins (and is sent).
* **Recurring tasks.** Completing one in Brulion writes its next occurrence above it (§5); the
  sync moves the id to that new line and sends the series on with its next date (as task apps keep
  a series), the done line staying the note's record. A task completed on the server is done here.
* **Both sides changed.** Different fields are merged. The same field changed differently: the
  account's choice — *keep the newer* (the server's LAST-MODIFIED against the note's modification
  time) or *keep both* (the line keeps its text and the server's version becomes a second line
  right under it, sent as a task of its own). Each conflict is logged in the sync center.
* **Deletions.** A task deleted on the server removes its unchanged line (its nested blocks move
  up); a line deleted here deletes the unchanged task on the server. A change beats a deletion: a
  task changed on one side and deleted on the other comes back. When a run would delete more than
  half of a calendar's synced tasks (and more than 5), nothing is deleted until the user confirms
  it in the sync center; a calendar that is suddenly empty on the server deletes nothing at all.

### Time tracking and status history (Logseq `:LOGBOOK:`)

A task's time is kept in a Logseq `:LOGBOOK:` drawer — continuation lines of its list item, read
and written exactly as Logseq does:

```
- DOING Napisać raport
  :LOGBOOK:
  CLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:25:00] =>  00:25:00
  CLOCK: [2026-11-03 Tue 11:00:00]
  State "DOING"      from "TODO"       [2026-11-03 Tue 11:00]
  :END:
```

* `CLOCK: [start]` alone is a **running** clock; `--[end] =>  HH:MM:SS` closes it. Times are local
  wall-clock time (never converted through UTC; no time zone stored); the day name is written in
  English and ignored when read (org mode's `[2026-11-03 wt. 10:00]` and a time without seconds
  read too). The elapsed time is measured between the two local times, so a clock across a
  daylight-saving change counts the hours that really passed; the written `=>` duration is read
  only when the timestamps give none (the end before the start: an hour repeated when the clocks
  go back). A line that does not read (bad date, end before start without `=>`, a clock of more
  than 366 days by its timestamps or its `=>` duration) is ignored; only the last clock without an
  end runs.
* Totals: overlapping entries of one task count once; a running clock counts up to now in views
  that show live totals (the summaries), and its chip names its start ("⏱ 25 min + from 10:00").
  Summaries split entries at local midnight (a day of 23 or 25 hours on a daylight-saving change).
  No stretch of work lasts a year: a clock running for more than 366 days counts nothing either —
  so the per-day split of a hostile note's clocks over centuries stays at a year per line.
* One clock runs at a time: starting one (the task menu, the palette, `brulion-cli task start`)
  stops the running one first. The clock is in the file, so it survives a restart and syncs.
* A new drawer goes after the task's first line and the planning / `key:: value` lines right after
  it, indented like its continuation lines (Logseq: a tab outline keeps its tab). Drawer lines are
  not part of the block's text (they are hidden when rendered).
* **Status history** (the setting "Log task status changes", default off; `brulion-cli task
  set --history`): every status change of a task adds `State "NEW" from "OLD" [YYYY-MM-DD Ddd
  HH:mm]` (org mode's padding, Logseq keywords — `TODO`, `DOING`, `DONE`, `CANCELED`, `WAITING`,
  `LATER`/`NOW` kept) to its `:LOGBOOK:`, and — as Logseq does — becoming doing starts its clock,
  leaving doing stops it. Brulion writes the line without org's leading `- `, which Markdown would
  read as a child list item; it reads both.
* The Logseq import keeps the drawers byte for byte (only the task's first line and its
  planning, `id::` and `collapsed::` lines are converted); the Obsidian export leaves them out.

## 6. Reminders and alarms

| Syntax | Meaning |
|---|---|
| `⏰ 2026-10-15 09:00` | reminder notification at local date-time |
| `⏰ 2026-10-15` | reminder at `defaultReminderTime` |
| `⏰! 2026-10-15 06:30` | **alarm**: loud, high-priority, stays until dismissed |
| `(@2026-10-15 09:00)` | obsidian-reminder plugin syntax, read-only compatibility |

Reminders may appear in any block (not only tasks), outside code spans and formulas. A block
may carry several. A `🔁` rule in the same block makes the reminder recur. A reminder on a
task whose status is `done` or `cancelled` never fires. Times are **local wall-clock time**
(no time zone stored). The notification title is the block text with all tokens stripped;
tapping it opens the note at that block. The reminders of a CalDAV calendar's events (their
VALARMs, docs/UI.md "Calendars") ring the same way, but are no part of a note.

## 7. Recurrence rules

Canonical (written by Brulion, compatible with Obsidian Tasks): `every day`,
`every 3 days`, `every weekday`, `every week`, `every 2 weeks`,
`every week on Monday, Friday`, `every month`, `every month on the 15th`,
`every month on the last`, `every year`, `every 2 years`; optional suffix `when done`
(next date computed from completion date instead of the original date).

Polish input is accepted and normalised to canonical form when Brulion rewrites the line:
`codziennie`, `co 3 dni`, `w dni robocze`, `co tydzień`, `co 2 tygodnie`,
`co tydzień w poniedziałek, piątek`, `co miesiąc`, `co miesiąc 15.`,
`co miesiąc ostatniego`, `co rok`, `co 2 lata`, suffix `po wykonaniu`.

The token menus (a right-click or long press on a chip, docs/UI.md "Token and link menus")
rewrite only the token they act on: a 🔁 rule gets the canonical text (only the rule's words —
in `🔁 co tydzień kupić mleko` the rule is `co tydzień`, the rest stays text), a priority gets
its emoji (a Logseq `[#A]`/`[#B]`/`[#C]` stays Logseq: highest and high → `[#A]`, medium →
`[#B]`, low and lowest → `[#C]`), a date or reminder only its `YYYY-MM-DD[ HH:mm]` value (`⏰` /
`⏰!` for an alarm; `(@…)` is written as `⏰` then), a link to a day only the date part of its
target, in the format it was written in. A token removed takes one adjacent space with it. A
rule set to the rule it already is (in any phrasing: the reminder dialog with only the time
changed) stays as written. In a table cell only the cell's text changes — the other cells, the
padding and the pipes stay. Everything else in the file — other tokens, indentation, line
endings — stays byte for byte. Logseq planning lines (`SCHEDULED:` / `DEADLINE:`) have no
token menu.

## 8. Natural-language dates (editor input only)

The date picker / slash commands accept Polish and English phrases and insert canonical
tokens: `dziś`, `jutro`, `pojutrze`, `w piątek`, `w przyszły poniedziałek`, `za 2 dni`,
`za 3 godziny`, `za tydzień`, `15 października`, `15.10`, `15.10.2026 18:30`, `o 9`,
`jutro o 7:30`, `today`, `tomorrow`, `next friday`, `in 2 hours`, `Oct 15 6pm`. `24:00`
(`jutro o 24:00`, `24 Uhr`) is the midnight that ends the day, as `o północy` is. An abbreviated
weekday or month may carry its dot — `w pon. o 9`, `15 paź. o 10`, `Fri. at 5pm`, `am Do. um 9` —:
the dot is part of the phrase, so the time after it still belongs to that day. A day and a
month in a street's name are no date: `ul. 3 Maja 12`, `na placu 1 Maja`, `rondo 11 Listopada`
(right after a word for a street or a square; `al.`, `pl.` and `os.` with their dot), German
`Straße des 17. Juni`, English `12 May Street` (the street's word capitalised) — with a date's
preposition or a year it is a date again (`plac od 1 maja zamknięty`). Likewise `koniec roku
szkolnego` (a school, academic, tax, financial or working period: not the calendar's) and the
number of a version, a chapter or a point right after its word (`wersji 2.11`, `rozdział 3.10`,
`chapter 3.10`, `Kapitel 3.10`, `pkt. 3.10`) are no dates; `wersję do 15.11` and
`wersja 15.10.2026` are. With the
German UI German and English ones (not Polish: German's "Do", "am", "um" would collide with
Polish "do 18" and English "6 am"): `heute`, `morgen`, `übermorgen`, `am Freitag`,
`nächsten Montag` (next week's, as "next Monday"), `kommenden Freitag`, `letzten Dienstag`,
`in 2 Tagen`, `in einer halben Stunde`, `vor 3 Tagen`, `nächste Woche`, `Ende des Monats`,
`am Wochenende`, `15. Oktober`, `15.10.`, `am 20.`, `um 18 Uhr`, `um halb 8` (7:30),
`morgen früh`, `heute Abend`, `8 Uhr abends`; "Guten Morgen" and "jeden Morgen" are no
tomorrow, "so um 18 Uhr" no Sunday ("So." with its dot is). Recurrence rules (§7) are read in
all three languages with any UI (`jede Woche am Montag`, `alle 2 Wochen`, `montags`,
`monatlich am 15.`, `werktags`, `nach Erledigung`); a weekday abbreviation alone right after a
rule is a word of the sentence, not a day — `🔁 co tydzień do mamy` is weekly ("do" is German
Thursday) — unless a preposition, its dot or a second day says it is one (`am Do`, `Do.`,
`Mo, Do`).
Files never contain natural-language dates — only `YYYY-MM-DD[ HH:mm]`.

## 9. Calculations

Brulion's own expression engine (`src/core/calc`, no script evaluation): numbers, variables,
percentages, units, currencies and functions. Results are formatted in the UI language
(Polish and German `42,5`, English `42.5`) and shown next to the input; the file keeps only the
inputs. Words are read in every language: German `summe`, `gesamt`, `durchschnitt`, `mittelwert`,
`anzahl`, `runden`, `wurzel`, `potenz`, `wenn`, `fakultät`, `wahr`/`falsch`, `20% von x`, units
`Stunden`, `Minuten`, `Wochen`, `Liter`… beside the Polish and English ones below.

### Calc blocks
````
```calc
cena = 12.50          → 12,5
ilość = 4             → 4
cena * ilość          → 50
rabat = 15%           → 15%
ans - rabat           → 42,5
5 km to mi            → 3,11 mi
20% of 150            → 30
sum                   → 139
```
````
* The `→ …` column is what Brulion shows next to each line, not part of the file.
* Each line is evaluated top-to-bottom with a shared scope (one expression, or several
  separated by `;`).
* `name = expr` assigns a variable (Unicode names allowed, e.g. `ilość`); `f(x) = x^2`
  defines a function. `ans` = the previous result (percentages don't replace it).
* `sum`/`total`/`suma`/`razem` alone on a line = the sum of the results above up to the
  previous blank line; `avg`/`average`/`mean`/`średnia` = their average. Percentages,
  aggregate lines and errors don't count; when the results don't add up (a length and plain
  numbers) only the plain numbers are summed — in the example `3,11 mi` is left out:
  12,5 + 4 + 50 + 42,5 + 30 = 139.
* Percent sugar: `x + 10%`, `x - 10%`, `20% of x` / `20% z x` / `20% od x`,
  `x as % of y` / `x jako % z y`; a percentage variable keeps its meaning (`cena - rabat`).
* Units and conversions: `5 km`, `3 h + 20 min`, `100 km / 2 h` → `50 km/h`,
  `5 km to mi` (also `in`, `na`, `w`), `20°C to °F`. Currencies are tags that survive
  arithmetic: `12 zł + 5 zł` → `17 zł`, `€10`, `$5`, `5 PLN`; different currencies are never
  converted.
* Functions (case-insensitive, `,` or `;` between arguments): `sum`/`suma`, `avg`/`średnia`,
  `min`, `max`, `count`, `median`, `round(x[, n])`/`zaokr`, `floor`, `ceil`, `abs`, `sqrt`,
  `pow`, `exp`, `ln`, `log`, trigonometry, `if(cond, a[, b])`/`jeżeli`/`jeśli`, …
* `#` or `//` start a comment (a whole line or after an expression); text before `:` is a
  label (`Czynsz: 1800` → 1800).
* Decimal comma is accepted (`12,5`) outside function arguments, and everywhere in a call that
  uses `;` between its arguments (`round(2,345; 2)`, `max(1,5; 2)`). In a call without `;` a
  comma written between digits without spaces (`2,5`) is read the way the builtin function
  allows: a decimal comma when only that gives a valid number of arguments (`sqrt(2,25)` = 1,5,
  `floor(1,5)` = 1), a separator when only that does (`pow(2,5)` = 32); when both fit
  (`round(2,5)`, `zaokr(netto * 1,23)`, `max(1,5)`) the line is an error ("Niejednoznaczny
  przecinek…") instead of a guess. `round(2, 5)` with a space, runs like `sum(1,2,3)` and calls
  of the notebook's own functions take the commas as separators. Also `1 000 000`, `1e3`,
  English `1,000.5`.
* Display rounding — only the display, values keep full precision (`5 km to mi to km` is
  `5 km` again): plain numbers up to 10 significant digits; **quantities with a unit at most
  2 decimals** (`3,11 mi`, `3,33 h`; magnitudes below 1 keep two significant digits:
  `0,0042 km`); money exactly 2 decimals when not whole (`12,50 zł`, `17 zł`).
* Halves: `round(x[, n])` and the cents of money round half away from zero on the number's
  decimal digits (its 15 significant ones), not on the binary value behind them — so
  `20,70 zł * 5%` (1,035 zł) shows `1,04 zł`, `-1,035 zł` shows `-1,04 zł`, and
  `round(0,75 * 0,3; 2)` is `0,23` as the `0,225` shown rounds. A quantity with a unit is still
  cut on its binary value (`2,005 kg` shows `2 kg`); `round(…; 2)` rounds it as written.

### Inline calculations
Inline code starting with `=`: `` `= cena * 2` `` renders as the result — in any block text,
table cells included (spaces or a line break may come before the `=`). Variables from calc
blocks earlier on the same page are in scope, as are numeric page properties (frontmatter and
`key:: value`; `due-date` becomes `due_date`); the result follows them when they change.

The same code span is also Dataview's inline query (§10 "Inline queries"). **The calculator comes
first**: an expression it has a value for shows that value, as it always did (`` `= 2 + 2` ``,
`` `= cena * 2` ``, `` `= 5 km to mi` ``); only one it cannot evaluate is read as a Dataview
expression (`` `= this.file.name` ``, `` `= date(today) + dur(1 week)` ``). One that neither reads
(or whose Dataview value is empty, `null` — a typo like `` `= cnea * 2` ``) shows the calculator's
`#ERR`. The HTML, PDF, DOCX and Pandoc exports (and published pages) write the values of both in
place of the code span (an inline expression on one line; one without a value stays code); the
file keeps the code byte for byte.

### Table formulas
Any GFM table body cell whose content starts with `=` is a formula, rendered as its result:

| Ref | Meaning |
|---|---|
| `A1`, `C3` | cell by column letter / data-row number (row 1 = first row under the header) |
| `A1:A5`, `B2:C4`, `B:B` | range, whole column |
| `[Cena]` | cell in the **current row** of the column whose header is `Cena` (case-insensitive) |
| `above`, `below`, `left`, `right` (`powyżej`, `poniżej`) | all numeric cells above / below (same column), left / right (same row) |
| `sum avg min max count round abs if …` | the calc functions |

Example: `| Suma | =sum(above) |`, `| | =[Cena]*[Ilość] |`. Plain cells are read like
people write them (`12,50 zł`, `23%`); empty cells count as 0, ranges skip text. Formulas
are evaluated in dependency order and may use the page's calc variables. Errors render as
`#ERR` with a tooltip; cycles render `#CYCLE`.

Editing a table's rows and columns in the app (docs/UI.md "The block editor") rewrites the `A1`
references and ranges so that they name the same cells, as a spreadsheet does; nothing else in a
formula changes, and a formula naming nothing affected stays as written. Inserting inside a
range grows it, deleting inside shrinks it. A reference whose row or column was deleted becomes
`REF!`, which always renders `#ERR` (`REF` without the `!` is an ordinary variable). A moved row or
column takes the references to it along, also ranges within it (`B1:B3`, `B:B` when column B moves);
a range over several rows or columns keeps its place. `[Header]`, `above` and the other relative
references need no rewriting. Editing the file by hand rewrites nothing.

### Sorting and filtering tables

A table is sorted by a column from the menu of one of its cells (docs/UI.md "The block editor":
Column ▸ Sort ascending / Sort descending). Sorting rewrites the table's rows in the file — one undo step,
nothing else on the page changes:
* A column compares by what all its non-empty cells are: **numbers** as people write them
  (`12,50 zł`, `23%`, `1 200`; `12.50` in English), else **dates** in the forms Brulion reads
  elsewhere (`2026-10-15`, `2026-10-15 09:30`, `15.10.2026`, `15 października 2026`, `[[2026-10-15]]`;
  a date without a year — `15 paź` — is its next occurrence, as in §8), else **text** in Polish
  alphabetical order: case-insensitive, `ą` after `a`, `ł` after `l`, `ż` after `ź`, digit runs by
  value (`Pokój 2` before `Pokój 10`) — the same order on every platform (Brulion's own collation,
  not the system's, which the browser does not have). Text is compared as shown: `[[Strona|alias]]`
  by `alias`, `**x**` by `x`. A formula cell compares by its result.
* Empty cells go last in both directions; rows that compare equal keep their order (stable).
* **Summary rows stay where they are**: rows at the end of the table whose formulas add up the
  column — `above` / `powyżej`, a range of several rows (`B1:B4`), a whole column (`B:B`) — and rows
  at its start reading `below` / `poniżej`.
* Each row keeps its line byte for byte (its padding, escaped pipes `\|`, the delimiter row with
  the alignment colons, the line endings). Only when a formula names a moved row by its `A1`
  address are the references rewritten to follow their rows (as when a row is moved, above) and the
  table written anew in the pretty form.
* A table of more than 20 000 rows is not sorted.

**Filters** only hide rows in the editor — nothing is written, and they last while the page is
open (they are view state, like a fold, and not synced: a filter that hid rows on one device only
would be confusing in a shared file). The menu's "Filter rows" shows a field under each column
header; a row shows when every non-empty field matches its cell (as shown — a formula's result):
* `text` — contains it, case- and diacritic-insensitive (`zolw` finds `Żółw`); `!text` — does not;
* `> 100`, `>= 2026-01-01`, `< 5`, `<=`, `=`, `!=` (also `<>`, `≥`, `≤`, `≠`) — numbers and dates
  compare by value (both the cell and the value must be one), `=` / `!=` compare text
  case- and diacritic-insensitively, `<` / `>` text alphabetically;
* `=` alone — empty cells; `!=` alone — cells with text.
Summary rows (above) always show. A row being edited stays shown until it is left.

### CSV

One table as CSV: the block menu's "Copy as CSV" and "Save as CSV…" (the browser:
a download). RFC 4180 with `,`, CRLF line ends, the header first, a UTF-8 BOM in a saved file (the
clipboard has none) so that spreadsheets read Polish letters; formula cells are their results,
other cells their text as written (`<br>` a line break, `\|` a pipe); a value a spreadsheet would
run as a formula (`=`, `+`, `-`, `@` first, not a number) gets an apostrophe.

`/Tabela z CSV…` reads a CSV file into a new table block (in place of the empty block the command
was typed in): the separator is detected (`,`, `;` or tab — the one that splits the first records
most consistently; Excel's `sep=;` first line too), quotes, doubled quotes and line breaks in quotes,
CRLF / LF / CR, a UTF-8 BOM (files that are no UTF-8 are read as windows-1250/1252); the first
record is the header; records without text are left out, short rows padded. Every value is text:
one starting with `=` is written `\=` (no formula), pipes are escaped and line breaks become
`<br>`. At most 2000 rows, 64 columns and 10 000 characters a cell are read (the editor says when
more was left out); a file over 16 MB is not read.

### Charts

A fenced block with the language `chart` draws a chart of numbers on the page — a table (with
formulas: their results), a ```calc block or a query's results. Brulion draws it with its own
code (core module `chart`): no script engine, no web view, nothing from the note is executed. The
file keeps plain `key: value` lines that read well anywhere (other apps show a code block).

````
| Miesiąc | Przychód | Koszt |
|---|--:|--:|
| Styczeń | 1 200 zł | 900 |
| Luty | 1 500 zł | =B1+300 |
| Razem | =sum(above) | =sum(above) |

```chart
type: bar               // bar | line | pie
title: Budżet 2026
```
````

| Key (Polish) | Value |
|---|---|
| `type:` (`typ:`) | `bar` (`słupkowy`), `line` (`liniowy`), `pie` (`kołowy`); default `bar` |
| `table:` (`tabela:`) | the data: `above` (`powyżej`, the default) — the nearest table above the chart; `2` — the page's second table (also one below) |
| `calc:` (`obliczenia:`) | the data: a ```calc block, `above` or its number on the page |
| `query:` (`zapytanie:`) | the data: a query on one line (§10), e.g. `query: type:tasks tag:praca group:status` |
| `x:` (`etykiety:`) | the labels' column: its header (case- and diacritic-insensitive) or letter `A`; default: the first column (row numbers for a table of one column) |
| `y:` (`wartości:`) | the values' columns, separated by `,` or `;` (a name with a comma in quotes: `"Cena, brutto"`); default: every other column whose filled cells are mostly numbers (at most 12) |
| `title:` (`tytuł:`) | the title drawn above the chart |

Keys are case- and diacritic-insensitive; `//` starts a comment (after a blank), `#` a comment
line; blank lines are skipped; only one of `table:`, `calc:`, `query:`.

* **Tables**: one point per row except the summary rows (as for sorting); cells are read as numbers
  like formula cells (`12,50 zł`, `23%`); text, `#ERR`, non-finite values and magnitudes above 10¹⁵
  are gaps (a missing bar, a break in the line). Formulas see the page's calc variables. Labels
  and series names read as the table shows them, as "Copy as plain text" does: links become
  their text, emphasis and code marks go, `#tags` and dates stay (`**Płytki** z [[Castorama]]` →
  "Płytki z Castorama").
* **Calc blocks**: one point per line with a numeric result — an assignment by its name
  (`czynsz = 1800` → „czynsz”), a `Label: expr` line by its label, other lines by their text;
  `sum` / `avg` lines and errors are left out.
* **Queries**: one point per group of `group:` with its number of items; without `group:` one per
  page. The count is of the items the query returns (its `limit:`; the HTML export counts up to
  10 000).
* **Bar** charts start at zero, several columns are grouped bars with a legend; **line** charts fit
  their range, with dots on each point when there are up to 60; a **pie** draws the first column's
  values above zero (at most 64 slices) with their shares, legend beside or under it.
* Colours follow the theme (light and dark): series in a fixed set of colours, grid and labels in
  the muted text colour. The chart is as wide as the column; labels that do not fit are thinned out
  and cut with "…".
* Bounds (notes come from sync and imports): 10 kB of source, 400 points, 12 series, labels of
  200 characters; more is reported instead of drawn. A chart that cannot be drawn shows its source
  with the reason and its line.
* A text alternative (the type, the title and every value) is given to screen readers and, in the
  HTML export, folded under the chart with its source.

The HTML exports draw a chart as inline SVG like a Mermaid diagram (§11: light colours, dark ones
in a `@media (prefers-color-scheme: dark)` rule, nothing active) with its values in words and its
source folded under it (`<details>`); a chart that cannot be drawn — and a query chart in an export
without a date — stays a code block. The clipboard, the Markdown, Obsidian, Logseq and Pandoc
exports keep the source. Embedded pages and blocks show a chart's source.

## 10. Queries

A fenced block with language `query` renders live results in the editor (tasks can be checked
off right there). Without `limit:` it shows at most 500 items (the total is still reported).

````
```query
# Work for the coming week
type:tasks status:open tag:praca due:<=+7d   // open tasks tagged #praca
sort:due,-priority limit:20
```
````

**Syntax.**
* Tokens are separated by spaces or line breaks. All filters are **ANDed**; the
  comma-separated values of one filter are **ORed** (`status:todo,doing`, `due:today,+7d`).
* `-` before a filter negates it (`-tag:prywatne`, `-path:journals/`); before a word or phrase
  it excludes it (`-kupić`, `-"bez daty"`). `sort`, `group`, `limit` and `type` cannot be
  negated.
* Comments: `//` up to the end of the line; a line starting with `#` followed by a space (or a
  lone `#`) is a comment line (`# Moje zadania`). `#praca` is a tag filter; a `#` in the middle
  of a line is plain text.
* Quotes `"…"`, `„…”`, `“…”`, `«…»` group a phrase; `[[…]]` may contain spaces.
* Shorthands: bare words and quoted phrases = `text:`, `#tag` = `tag:tag`,
  `[[Strona]]` = `ref:Strona`. A value with `//` right after the colon is text (URLs). Since a tag
  names a page (§3), `ref:` matches the page's tags too, while `tag:` stays tags-only (with
  sub-tags).
* Renaming or moving a page, a folder or a tag's page rewrites the `tag:`, `#tag`, `ref:`,
  `[[…]]`, `page:` and `path:` values that name it, and the `[[Page]]` values of property filters
  (`projekt::[[Dom]]`), so that they keep matching what they matched (§2 "Rewriting on rename and
  move").
* `key::value` (two colons) filters by a property — see "Properties" below.
* Keys and keyword values are case- and diacritic-insensitive (`ścieżka:` = `sciezka:`,
  `STATUS:Zrobione`, `Fällig:` = `fallig:`) and have Polish and German spellings, which mix freely
  in one query (`stan:offen priorität:wysoki`). A German umlaut may be written out (`faellig:` =
  `fällig:`, `prioritaet:hoechste`), `ß` as `ss` (`grösse` = `größe`). `Tag` is the tag in German
  too; the day is `datum:`. An unknown key or value shows a helpful error (in the UI language)
  instead of results.

| Key (aliases) | Values |
|---|---|
| `type:` (`typ:`, `art:`) | `tasks` (`zadania`, `aufgaben`), `blocks` (`bloki`, `blöcke`), `pages` (`strony`, `notes`, `notatki`, `seiten`, `notizen`), `reminders` (`przypomnienia`, `erinnerungen`). Default: `tasks` when a task filter, sort or group is used (status, priority, due, scheduled, start, done, created, is), `reminders` when `remind:` is, else `blocks`. `tasks` leaves out a workout's exercise lines (§5 "Gym") unless `tag:trening` / `tag:workout` is asked for. |
| `status:` (`stan:`, `zustand:`) | `todo` (`do-zrobienia`, `zu-erledigen`), `doing` (`in-progress`, `w-toku`, `in-arbeit`), `done` (`zrobione`, `wykonane`, `erledigt`, `fertig`), `cancelled` (`canceled`, `anulowane`, `abgebrochen`, `storniert`), `deferred` (`waiting`, `odłożone`, `zurückgestellt`, `verschoben`, `wartet`), `open` (`otwarte`, `offen`) = todo + doing, `closed` (`zamknięte`, `geschlossen`, `abgeschlossen`) = done + cancelled, `all` (`any`, `wszystkie`, `alle`). A blank is a `-` (`status:"in Arbeit"` = `in-arbeit`, `"do zrobienia"`). |
| `priority:` (`priorytet:`, `prio:`, `priorität:`) | `highest` (`najwyższy`, `höchste`), `high` (`wysoki`, `hoch`), `medium` (`średni`, `mittel`), `low` (`niski`, `niedrig`), `lowest` (`najniższy`, `niedrigste`), `none` (`normal`, `brak`, `normalny`, `keine`) = no priority set |
| `tag:` (`tags:`, `tagi:`), `#tag` | tag with or without `#`; `projekt` also matches nested `projekt/dom`. A block has its own tags, its ancestors' and the page's tags. |
| `page:` (`strona:`, `seite:`) | page title, path, alias or link target; `*` wildcards (`page:*akup*`); `this` (`current`, `ta`, `ten`, `bieżąca`, `tutaj`, `diese`, `dieser`, `aktuelle`, `hier`) = the page containing the query |
| `path:` (`ścieżka:`, `folder:`, `pfad:`, `ordner:`) | path prefix (`Projekty/`, `journals/2026-10`); with `*` a wildcard pattern matched from the start (`journals/*-13`) |
| `ref:` (`link:`, `links:`, `linki:`, `odnośnik:`, `verweis:`, `verweise:`), `[[Strona]]` | items linking to a page (`ref:[[Jan Kowalski]]`, `ref:this`); a block counts when it or an ancestor holds the link **or a tag naming the page** (`ref:Dom` matches `#dom`, `#[[Dom]]`, `#Remont` for an alias; exactly the tag, no sub-tags; a page that does not exist: the tag of that name); a page counts with any of its tags |
| `text:` (`tekst:`), words, `"phrase"` | contains, case- and diacritic-insensitive (`zolw` finds `żółw`) |
| `due:` (`termin:`, `deadline:`, `fällig:`, `frist:`), `scheduled:` (`zaplanowane:`, `plan:`, `geplant:`), `start:` (`początek:`, `beginn:`, `anfang:`), `done:` (`zrobione:`, `wykonane:`, `erledigt:`), `created:` (`utworzone:`, `erstellt:`) | date condition on the task's 📅 ⏳ 🛫 ✅ ➕ date |
| `remind:` (`reminder:`, `przypomnienie:`, `erinnerung:`) | date condition on ⏰ reminders |
| `date:` (`data:`, `dzień:`, `datum:`) | date condition on the journal date of the page |
| `is:` (`jest:`, `ist:`) | `blocked` (`zablokowane`, `blockiert`) — waits for an open task (§5 "Dependencies"); `blocking` (`blokujące`, `blockierend`) — an open task waits for it; `running` (`mierzone`, `läuft`, `laufend`) — its clock runs; `tracked` (`z-czasem`, `erfasst`, `mit-zeit`) — it has clocked time. `-is:blocked` = not blocked. A task filter (makes the query `type:tasks`). |
| `sort:` (`sortuj:`, `sortieren:`, `sortierung:`) | comma list of `due` (`termin`, `fällig`, `frist`), `scheduled` (`zaplanowane`, `geplant`), `start` (`beginn`), `done` (`zrobione`, `erledigt`), `created` (`utworzone`, `erstellt`), `remind` (`przypomnienie`, `erinnerung`), `date` (`data`, `datum`), `priority` (`priorytet`, `priorität`), `status`, `page` (`title`, `strona`, `tytuł`, `seite`, `titel`), `path` (`ścieżka`, `pfad`), or a property (`sort:koszt`, `sort:-termin-oddania`); `-key` descending. Missing values sort last. Default order: tasks and blocks by path then line, reminders by time, pages by title. |
| `group:` (`grupuj:`, `gruppieren:`, `gruppierung:`) | `page` (`strona`, `seite`), `due` (`termin`, `fällig`, `frist`), `scheduled` (`zaplanowane`, `geplant`), `date` (`data`, `datum`), `tag` (one group per tag), `status`, `priority` (`priorytet`, `priorität`), or a property (`group:etap`) |
| `limit:` | 1 … 10000 |
| `view:` (`widok:`, `ansicht:`) | `list` (`lista`, `liste`), `table` (`tabela`, `tabelle`), `board` (`kanban`, `tablica`), `gallery` (`cards`, `galeria`, `karty`, `galerie`, `karten`), `calendar` (`kalendarz`, `kalender`) — see "Views" |
| `columns:` (`kolumny:`, `cols:`, `spalten:`) | comma list of built-ins, properties and `"Label = expression"` formulas — see "Views" |
| `summary:` (`podsumowanie:`, `zusammenfassung:`) | comma list of `column=function` — see "Views" |

**Date conditions.** An optional operator `<`, `<=`, `>`, `>=` (or `=`) followed by an
expression; dates compare by day, and an item without that date matches only `none`:
* days: `today` (`dziś`, `dzisiaj`, `heute`), `tomorrow` (`jutro`, `morgen`), `yesterday`
  (`wczoraj`, `gestern`), `pojutrze` (`übermorgen`), `przedwczoraj` (`vorgestern`), `2026-10-15`;
* weekdays (full singular names): `monday`…`sunday`, `poniedziałek`…`niedziela`,
  `montag`…`sonntag` (`sonnabend`), optionally with `this`/`next`/`last`
  (`ten`/`przyszły`/`zeszły`, `diese*`/`nächste*`/`letzte*`/`kommende*`): bare is the next
  occurrence after today, `this`/`diese*`/`kommende*` today or upcoming, `next`/`nächste*`/
  `przyszły` that day in next week, `last`/`letzte*`/`zeszły` the previous one;
* offsets from today: `+7d`, `-2w`, `+1m`, `+1y`, `7d`, `+7` (days); Polish units `+2t`,
  `+1r`, `+3dni`, `+2tyg`; German units `+3tage` (`+1tag`, `-2tagen`), `-2wochen`, `+1monat`,
  `+1j` (`+2jahre`) — `+2t` stays Polish weeks;
* periods: `this-week`, `next-week`, `last-week`, `this-month`, `next-month`, `last-month`,
  `this-year`, `next-year`, `last-year` (`week` = `this-week`, …), Polish `ten-tydzień`,
  `przyszły-tydzień`, `zeszły-tydzień`, `ten-miesiąc`, `przyszły-miesiąc`, `ten-rok`, …, and
  German `diese-woche`, `nächste-woche`, `letzte-woche`, `dieser-monat` / `nächsten-monat` /
  `letzter-monat`, `dieses-jahr` / `nächstes-jahr` / `letztes-jahr`, `woche`/`monat`/`jahr`,
  `vorwoche`, `vormonat`, `vorjahr`, … (weeks start on the vault's `weekStartsOn`);
* ranges `A..B`: `today..+7d`, `heute..nächste-woche`, `2026-10-13..2026-10-16`;
* keywords (no operator): `overdue` (`zaległe`, `überfällig`, `verspätet`) — an open task's date
  before today, for `remind:` before now; `none` (`brak`, `bez`, `keine`, `kein`, `ohne`) — no
  such date; `any` (`dowolna`, `beliebig`, `vorhanden`) — has one.

Date expressions work in English, Polish and German and mix freely; German umlauts may also be
written out (`ueberfaellig`, `naechste-woche`, `uebermorgen`), and `_` or spaces in quotes
replace `-` (`fällig:"diese Woche"`, `erinnerung:nächste-woche`).

Without an operator the date must lie inside the expression's day or period; `<` means before
its start, `<=` up to its end, `>` after its end, `>=` from its start (`due:<=+7d` = due
within a week, overdue included).

**Properties.** `key::value` — the key, two colons, the value — filters by a property. Pages
read their page properties (YAML frontmatter and the leading `key:: value` lines, §4); blocks,
tasks and reminders the block's own `key:: value` lines, else its nearest ancestor's, else its
page's (`type:tasks projekt::Dom` finds the tasks on pages with `projekt: Dom`; a task can
override it with a line of its own). Keys are case- and diacritic-insensitive and read blanks and
`_` as `-` (`budzet::` = `Budżet::`, `termin-oddania::` = `Termin oddania:`); a key with blanks can
also be quoted (`"termin oddania"::2026-11-01`). A comma list ORs its values; `-key::value` negates.

| Value | Matches |
|---|---|
| `status::zrobione`, `status::"w toku"` | the text, case- and diacritic-insensitively (`"W TOKU"`); a list (`tags: [a, b]`, `etykiety:: [[a]], [[b]]`) when one of its items does; a link when it names that page |
| `koszt::100`, `koszt::>100`, `koszt::<=1200`, `koszt::>=1e3` | numbers compare as numbers (`3,5` and `1 200` read as numbers; write `3.5` in the query — a comma separates values) |
| `koszt::100..200` | a range, both ends included: numbers, dates (`termin::today..+7d`, `2026-10-01..2026-10-31`) or texts |
| `termin::2026-10-15`, `termin::this-week`, `termin::<today`, `termin::>=+7d` | a date (`YYYY-MM-DD`, with a time too, or `[[2026-10-15]]`) by the date conditions above: the day or period, before / after it; `termin::overdue` before today |
| `właściciel::[[Jan Kowalski]]` | a link to that page (also through an alias, `[[Janek]]`); a bare name too (`właściciel::anna`) |
| `pilne::true`, `pilne::tak`, `pilne::nie`, `dringend::ja`, `dringend::nein` | a checkbox (`true` / `false`, `yes` / `no`, `tak` / `nie`, `ja` / `nein`, `wahr` / `falsch`; letter case does not matter); a text property compares these words as text |
| `nazwa::*dom*` | a `*` pattern of the text |
| `termin::none` (`brak`, `empty`, `puste`, `keine`, `leer`), `ocena::any` (`dowolna`, `exists`, `beliebig`, `vorhanden`) | the property is missing or empty / has a value; `-termin::none` = has one |
| `status::"none"`, `koszt::">5"` | in quotes: always the text itself, never a keyword, operator, number or pattern |

A value is typed by the property it meets: a number condition matches only numbers, a date only
dates; a text compares with `<`, `>` as text (folded). Property filters work with every `type:`
and do not make a query `type:tasks`. `sort:` and `group:` take a property where the name is no
built-in key of the query's type — in any of its spellings: with a property called `datum`,
`termin` or `titel`, `sort:datum` is the built-in date —; on `type:pages` the task keys (`status`,
`due`, `priority`, …) name properties; `name::` — the name with two colons — is always the
property (`sort:status::`, `group:date::`, `sortieren:datum::`). Sorting by a property: numbers by value, then dates, checkboxes, then texts (as
names compare), missing values last. Grouping by a property: one group per value — a list per
item, a link per page (labelled by its title) —, numbers by value, dates in order, texts by name,
"No value" last.

**Results.** `type:blocks` hides blocks whose ancestor also matched (they are shown inside
it), frontmatter and `query` blocks. `type:pages` accepts only `tag`, `page`, `path`, `ref`,
`text`, `date` and property filters, sorting by `page`, `path`, `date` and properties, and
grouping by `page`, `tag`, `date` and properties.

More examples:

````
```query
// This week's reminders (type:reminders, in order)
remind:this-week
```
```query
type:pages tag:projekt sort:page        // project pages
```
```query
ref:this                                // blocks linking to this page (or carrying its tag)
```
```query
type:tasks ref:this status:open group:page
```
```query
status:open -is:blocked sort:due        // what can be done right now
```
```query
type:pages tag:projekt status::"w toku",planowany koszt::>100 sort:-koszt
```
````

### Views

`view:` shows the results as a database (docs/UI.md "Database views"): `table` (columns of
fields, cells edited in place), `board` (a column per group, cards dragged between them),
`gallery` (cards with each page's cover), `calendar` (a month's grid) or `list`. A query without
`view:` keeps its plain list.

````
```query
type:pages tag:projekt view:table sort:-koszt
columns:title,status,Budżet,koszt,termin,"Brutto = koszt * 1.23"
summary:koszt=sum,Brutto=average
```
```query
type:tasks tag:praca view:board          // columns: to do, in progress, done
```
```query
type:pages tag:projekt view:board group:etap
```
```query
type:pages tag:podróż view:gallery
```
```query
type:tasks view:calendar                 // tasks on their due date
```
````

**Columns** (`columns:`, `kolumny:`, `spalten:`): a comma list. Built-ins: `title` (`tytuł`, `page`,
`strona`, `name`, `nazwa`, `file`, `titel`, `seite`, `datei`) the page as a link; `text` (`tekst`,
`task`, `zadanie`, `block`, `aufgabe`) a block's or task's text; `path` (`ścieżka`, `pfad`),
`folder` (`katalog`, `ordner`), `tags` (`tagi`), `mtime` (`modified`, `zmieniono`, `geändert`,
`änderung`) the file's modification time, `size` (`rozmiar`, `größe`), `date` (`data`, `datum`)
the journal date; for tasks `status` (`stan`, `zustand`), `priority` (`priorytet`, `priorität`),
`due` (`termin`, `fällig`, `frist`), `scheduled` (`zaplanowane`, `geplant`), `start` (`początek`,
`beginn`, `anfang`), `done` (`zrobione`, `erledigt`), `created` (`utworzone`, `erstellt`). Any
other name is a property (read as the filters read it: a block's own line, its ancestors', its page's); on
`type:pages` the task names are properties too, and `name::` always is. `"Label = name"` shows a
property under a label of its own (`"Koszt (zł) = koszt"`); `"Label = expression"` is a formula —
an expression of Dataview's language (§10 "Dataview queries": `koszt * 1.23`, `round(koszt / 3,
2)`, `dateformat(termin, "MMMM")`, `length(file.tasks)`, `upper(status)`), evaluated for each row
shown (a page row: the page's fields; a task row: the task's, then its page's). Formulas keep the
limits of Dataview queries: a formula too costly or too large shows its message in its cell, the
rest of the view stays. Without `columns:` a view shows the page's title and the five page
properties most results have (tasks: text, status, due, priority, page; blocks: text, page); a
board or calendar adds the property it groups by.

**Summaries** (`summary:`, `podsumowanie:`, `zusammenfassung:`): `column=function`, the column by
its name or label, the function one of `sum` (`suma`, `summe`), `average` (`avg`, `mean`,
`średnia`, `durchschnitt`, `mittelwert`), `median` (`mediana`), `min`, `max` (`maks`), `range`
(`zakres`, `spanne`, `spannweite`), `stddev` (`odchylenie`, `standardabweichung`), `count`
(`liczba`, `anzahl`), `empty` (`puste`, `leer`), `filled` (`wypełnione`, `gefüllt`, `ausgefüllt`),
`unique` (`unikalne`, `eindeutig`, `verschieden`), `checked` (`zaznaczone`, `angehakt`),
`unchecked` (`niezaznaczone`, `nicht-angehakt`), `earliest` (`najwcześniej`, `früheste`), `latest`
(`najpóźniej`, `späteste`) — over the rows shown (a
grouped table and a board: also per group). Numbers with at most two decimals, dates ISO, a date
range in days. A summary of a column the view does not show is an error.

**Board.** The columns are the groups of `group:` — tasks by `status` without one (to do, in
progress and done always; deferred and cancelled when they hold cards), a property's values
(and, when the notebook has at most twelve, its other values, empty, so a card can go there;
"No value" last). Dragging a card to another column writes the column's value: a task's status,
priority or due / scheduled date, or the property (a page's page property; a block's own
`key::` line — the key must then be `[A-Za-z0-9_-]+`); a list property swaps the old column's
item for the new one; "No value" removes it. A board by page, tag or journal date shows its columns
without drops. Cards are in the query's sort order; each shows its cover (below), the first
column and up to three others.

**Gallery.** A card per row with its cover: a note's `banner` (§4 "Page icon and cover"), else
the first picture embedded in it (in the block, for a block row).

**Calendar.** A month's grid (weeks start on `weekStartsOn`); each row on the day of its date:
`group:` names the date (`due`, `scheduled`, `date` — the journal date —, or a property), else a
task's due date, else the first date column, else the journal date. Dragging an entry to another
day writes that date (a time stays). The month is the view's state (arrows in its header), not
written.

**Editing.** An editable cell — a property, a task's status, priority or date — changes its file
with a pure edit (§4 "Editing page properties": only that property's lines, its type kept —
`koszt:: 12,5` typed in a number cell is written `12.5`; `markdown/blockprops.h` for a block's
`key::` line). An edit on the page holding the query is one undo step of the page; in another file
the toast's Undo puts it back while the file holds what was written. A row's page name is no
cell (rename the page). Formulas and built-ins other than the task fields are read-only.

**New rows** ("+"): `type:pages` — a page named as typed, in the folder of the query's `path:`
filter (else the notebook's folder for new pages), with the tag of its `tag:` filter and the
values of its equality property filters (`status::planowany`), plus a board column's value or a
calendar day's date; `type:tasks` — a task (`- [ ] …`) at the end of the page holding the query,
with the tags, the column's status, priority or due date, the day as its due date and the
property values as `key::` lines.

**Changing the view in place.** Sorting by a column, hiding, adding or moving columns in the
view's header rewrites the query's own `sort:` / `columns:` (a token of its own, the rest of the
query as written) — one undo step.

### Obsidian Bases

A `.base` file — Obsidian's Bases, YAML that shares a vault's notes as views — opens in Brulion as
a page of its views, a ```` ```base ```` block shows its YAML's views in place, and a note embedding
the file (`![[Books.base]]`, `![[Books.base#Reading]]` that view) shows its view there (docs/UI.md
"Database views"). Brulion reads it with its own YAML subset (§4) and its own parser of the Bases
expression language: nothing runs as a script.

````yaml
filters:
  and:
    - file.hasTag("książka")
    - file.inFolder("Książki")
formulas:
  cena_brutto: "cena * 1.23"
  opis: 'if(cena, cena.toFixed(2) + " zł", "")'
properties:
  autor:
    displayName: Autor
summaries:
  sredniaZaokr: 'values.mean().round(1)'
views:
  - type: table
    name: Wszystkie
    order: [file.name, autor, cena, formula.cena_brutto, strony]
    sort:
      - property: cena
        direction: DESC
    summaries:
      cena: Sum
      strony: sredniaZaokr
  - type: cards
    name: Okładki
    image: note.okladka
  - type: kanban
    name: Stan
    groupBy: {property: note.stan, direction: ASC}
    groupOrder: [do przeczytania, czytam, przeczytana]
````

* **Rows**: every file of the notebook, attachments too (with their file properties only), that the
  base's `filters` and the view's `filters` keep (both, ANDed). A filter is a statement — an
  expression whose value is truthy — or `and:` / `or:` / `not:` (none of them true) of a list of
  filters, nested at most 64 levels.
* **Expressions** (Obsidian's syntax): `note.x` or `x` a note property (`note["Due date"]` for a
  name with blanks), `file.x` a file property — `name` (with its extension), `basename`, `path`,
  `folder`, `ext`, `size`, `ctime` / `mtime` (the file's modification time: the files do not say
  when they were created), `tags` (with `#`), `links`, `backlinks`, `embeds`, `properties` — and
  `file.hasTag(…)` (any of the tags, sub-tags too), `file.inFolder(f)` (sub-folders too),
  `file.hasLink(page)`, `file.hasProperty(name)`, `file.asLink()`; `formula.x` another formula;
  `this` the page showing the base (the embedding note, or the .base file itself: `this.file.folder`).
  Operators `+ - * / %`, `== != < <= > >=`, `&& || !`, parentheses; dates with duration texts
  (`today() + "7d"`, `file.mtime > now() - "1 week"`, units `y`, `M`, `w`, `d`, `h`, `m`, `s` and
  their words). Global functions `if`, `date`, `duration`, `file`, `link`, `list`, `max`, `min`,
  `now`, `today`, `number`, `random`, `escapeHTML`, `html` (its text, never markup), `image`, `icon`
  (its name). Methods of any value (`isTruthy`, `isType`, `toString`), strings (`contains`,
  `containsAll`, `containsAny`, `startsWith`, `endsWith`, `isEmpty`, `lower`, `upper`, `title`,
  `trim`, `reverse`, `repeat`, `slice`, `split`, `replace` — of a text —, `length`), numbers (`abs`,
  `ceil`, `floor`, `round(digits)`, `toFixed`), dates (`date`, `format` with Moment.js tokens —
  `YYYY-MM-DD HH:mm`, `dddd D MMMM`, `[text]`; English names —, `time`, `relative`, `year` … `millisecond`),
  lists (`contains…`, `filter`, `map` and `reduce` with `value`, `index`, `acc`, `flat`, `join`,
  `sort`, `unique`, `reverse`, `slice`, `isEmpty`, `length`, and `mean`, `sum`, `min`, `max`,
  `median`, `stddev`), links (`asFile`, `linksTo`) and objects (`isEmpty`, `keys`, `values`). Links
  equal links, files and pages naming the same file. Regular expressions (`/…/`, `matches`) are
  refused — a note from anywhere could make one run for minutes —; so are plugins' functions: a
  statement that does not parse matches nothing, a formula that does not parse is left out, and
  the view says why.
* **Formulas** are computed for each row in an order where every formula comes after those it
  reads; one reading itself (through others) is left out with a message. Their names are read as
  Dataview's field names (lower-case, blanks as `-`, `_` dropped: `formula.cena_brutto` and
  `formula.cenaBrutto` are one).
* **Views**: `type` `table`, `cards` (a gallery: `image` the cover property — a link to a
  picture, a URL or a colour `#rrggbb`; else the note's banner or first picture), `list`,
  `kanban` (a board by `groupBy`; dragging a card writes that note property; by a file property or
  a formula without drops) — `map` and any plugin's type are shown as a table with a note saying so;
  `name`; `order` (the columns: property ids, labels from `properties.<id>.displayName`); `sort`
  (`property`, `direction` ASC / DESC; then by file name); `groupBy` (`property`, `direction`) with
  `groupOrder` (only those groups, in that order; `null` the files without a value); `limit`;
  `summaries` (property → `Average`, `Min`, `Max`, `Sum`, `Range`, `Median`, `Stddev`, `Earliest`,
  `Latest`, `Checked`, `Unchecked`, `Empty`, `Filled`, `Unique`, or a name of the top-level
  `summaries` — a formula over `values`). Other keys of a view (a plugin's state) are kept as
  written. `[[Books.base#Reading]]` opens the view of that name, `![[Books.base#Reading]]` shows it
  in the note (without a name: the first view).
* **Editing**: a note property's cell writes the note as a query view's cell does; a card dropped
  on another column writes the `groupBy` property. Sorting by a column and hiding, adding or moving
  columns in the app write that view's `sort:` / `order:` back — a block list at the view's
  indentation, those lines only, every other byte (comments, other views, unknown keys) as it was,
  and only when the result reads back as intended (a flow-style view `- {type: table}` is not
  edited). New rows go into the folder of a plain `file.inFolder("…")` filter, with the tags of
  `file.hasTag("…")` and the values of `prop == "value"` statements.

**Limits** — a base comes from anywhere (sync, a vault shared with Obsidian): at most 1 MiB of YAML,
filters nested 64 levels deep, and its expressions keep the limits of Dataview queries (depth and
nesting of an expression, the size of the values it builds, a budget of steps shared by every
expression of one run): a base too costly shows its message instead of freezing the app.

### Dataview queries

A fenced block with language `dataview` — a query of Obsidian's Dataview plugin, as vaults shared
with Obsidian have them — renders its live results in the editor like a `query` block
(`dataview/dataview.h`). Brulion reads the Dataview Query Language with its own parser and
evaluates it against its index: the results are read-only (tasks can be checked off), nothing
from a note runs as a script — ```` ```dataviewjs ```` blocks and inline `` `$= …` `` queries stay
code (they are JavaScript: Brulion has no script engine for notes, and will not run a note's code).
Inline `` `= …` `` queries show their value (below, "Inline queries"). Without `LIMIT` at most 500
rows are shown (the total is still reported; a `CALENDAR` shows every page with a date).

````
```dataview
TABLE status, budżet AS "Budżet", file.mtime AS "Zmieniono"
FROM #projekt AND -"Archiwum"
WHERE status != "zrobione" AND (termin <= date(today) + dur(7 days) OR !termin)
SORT termin ASC, file.name
```
```dataview
TASK FROM "Projekty" WHERE !completed AND due <= date(today)
```
```dataview
LIST rows.file.link FROM #spotkanie GROUP BY dateformat(file.day, "yyyy-MM") AS Miesiąc
```
````

**Query types.** `LIST [WITHOUT ID] [expression]` — the pages, each with the value after it
(`[[Page]]: value`; `WITHOUT ID` the value alone); `TABLE [WITHOUT ID] expression [AS name], …` —
a table whose first column is the page (`File`) unless `WITHOUT ID`; a header is the expression
as written or its `AS` name (`"…"` for one with spaces); `TASK` — the tasks of the pages,
grouped by page, checked off and given a status (right-click / long press) in their own file.
`CALENDAR expression` — a month's calendar with a dot for each page on the day of its date
(`CALENDAR file.day`, `CALENDAR termin`, `CALENDAR file.mtime`; a time keeps its local day,
never shifted through UTC); pages whose expression is no date are left out, and so are the rows of
a `GROUP BY` (groups are no pages). Arrows move to the previous and next month, the month's name
back to this one; a tap on a day opens its page, or a menu of its pages when it has several. It
takes `FROM`, `WHERE`, `SORT`, `FLATTEN` and `LIMIT` like the other types, has no `WITHOUT ID`
(an error says so) and is read-only.

````
```dataview
CALENDAR termin
FROM #projekt WHERE status != "zrobione"
```
````

**Data commands**, written after the type in any order and as often as needed, are applied one
after another: `FROM` (once, right after the type), `WHERE expr` (keeps rows where it is true),
`SORT expr [ASC|DESC], …` (missing values first ascending), `GROUP BY expr [AS name]` (one row
per value, in order of the values: `key` and `rows` — `rows.file.link` lists the rows' links; a
grouped `TABLE` names its first column after the group, a grouped `LIST` without a value lists the
rows under each key), `FLATTEN expr [AS name]` (a row per element of a list), `LIMIT n`. Keywords
are case-insensitive; a line starting with `//` is a comment.

**Sources of `FROM`:** `#tag` (pages with the tag or a sub-tag anywhere, case-insensitive),
`"Folder"` (the folder and its subfolders) or `"Folder/Page"` (that page, with or without `.md`),
`[[Page]]` (pages linking to it), `[[]]` (pages linking to this page), `outgoing([[Page]])` (pages
it links to), combined with `AND`, `OR`, `-` / `!` (not) and parentheses. Without `FROM`: every page.
Renaming or moving a page does not rewrite Dataview queries (Obsidian does not either).

**Fields.** A page's fields are its frontmatter keys and every `key:: value` in the note — on a
line of its own (also in a list item) or `[key:: value]` / `(key:: value)` inside a line; a key
written twice holds a list. Keys are read in a canonical form: lower-case, blanks as `-`
(`Termin Oddania` = `termin-oddania`); `row["termin oddania"]` reads one with a blank. Values are
typed as Dataview types them: `[[links]]`, dates (`2026-10-15`, `2026-10-15T09:30`), numbers,
`true` / `false`, durations (`3 days`, `1h 30m`, also Polish units: `2 dni`, `3 godziny`), lists of
links (`[[A]], [[B]]`), text otherwise. Every page also has `file`: `name`, `path`, `folder`,
`ext`, `link`, `size`, `mtime` / `mday` (the file's modification time; `ctime` / `cday` the same —
the files do not say when they were created), `day` (a daily note's date, a date in the name or the
`date` field), `tags` (with `#`, each parent of a nested tag too), `etags` (the tags as written),
`inlinks`, `outlinks`, `aliases`, `tasks`, `lists`, `frontmatter`. A task (TASK rows,
`file.tasks`) has `status` (the checkbox mark: `" "`, `"x"`, `"/"`), `checked`, `completed`,
`fullyCompleted`, `text`, `line`, `lineCount`, `path`, `section`, `link`, `tags`, `outlinks`,
`children`, `parent`, `blockId`, `due`, `scheduled`, `start`, `created`, `completion` (from 📅 ⏳ 🛫 ➕
✅, or its own `[due:: …]` fields), its own fields, and — for any other name — its page's fields
(`file.name`). `this` is the page holding the query; a field of a link reads the linked page
(`[[Jan Kowalski]].telefon`), a field of a list maps over it (`file.tasks.text`).

**Expressions:** numbers, `"strings"`, `true`, `false`, `null`, `[[links]]`, lists `[1, 2]`;
`+ - * / %` (`+` joins text; dates ± durations: `date(today) + dur(1 week)`; date − date is a
duration), `= != < <= > >=` (values of different types in a fixed order, `null` first), `and`,
`or`, `!`; `list[0]`, `object["key"]`; lambdas `(t) => !t.completed`. Dates: `date(today)`,
`date(now)`, `date(tomorrow)`, `date(yesterday)`, `date(sow)` / `date(eow)` (the week, as the
notebook's first day of the week says), `date(som)`, `date(eom)`, `date(soy)`, `date(eoy)`,
`date(2026-10-15)`, `date("2026-10-15 09:30")`, `date("15.10.2026", "dd.MM.yyyy")`; parts
`.year .month .day .hour .minute .weekday .week`; durations `dur(3 days)` with `.days`, `.hours`, ….
**Functions** (Dataview's names and behaviour): `contains`, `icontains`, `econtains`,
`containsword`, `length`, `lower`, `upper`, `startswith`, `endswith`, `replace` and `split` (plain
text, not patterns), `join`, `substring`, `padleft`, `padright`, `truncate`, `date`, `dur`,
`number`, `string`, `link`, `embed`, `elink`, `typeof`, `default`, `ldefault`, `choice`, `round`,
`trunc`, `floor`, `ceil`, `min`, `max`, `sum`, `product`, `average`, `minby`, `maxby`, `reduce`,
`sort`, `reverse`, `unique`, `flat`, `slice`, `filter`, `map`, `any`, `all`, `none`, `nonnull`,
`firstvalue`, `extract`, `list` / `array`, `object`, `meta`, `dateformat` (Luxon tokens:
`yyyy-MM-dd`, `EEEE`, `MMMM`, …; English names), `striptime`, `localtime`, `display`. The
regular-expression functions (`regextest`, `regexmatch`, `regexreplace`) and `csv()` sources are
not supported: a note synced from anywhere could make a pattern run for minutes. An unknown
function, a syntax error or a query too costly to evaluate (the index's notes times a heavy
expression) shows a helpful message (in the UI language) with its line instead of results.

**Limits** — a query from any note can neither freeze nor crash the app; past them it shows its
error: an expression or a `FROM` source is at most 256 levels deep (each operator of a chain like
`a OR b OR c` is a level, so is a call, list, lambda, field or `-` / `!`) and nests parentheses,
calls, lists and lambdas at most 64 levels; lambdas calling lambdas go at most 64 levels of their
bodies deep; a value a query builds (`reduce()`, `map()`, `+` of lists, …) nests lists, objects
and lambdas at most 64 levels and holds at most 1 000 000 values and 10 000 000 characters of text
in all — so do a text made by `+`, `join()` or `string()` and what a step keeps while it works (the
values `map()` makes, the keys of `sort()`, `SORT` and `GROUP BY`); a query makes at most 100 000
rows and does a bounded amount of work, copying and building lists and texts included (a step per
value and per 64 characters: copying a large list again and again stops as too costly); the rows
shown — only they are evaluated for their columns — hold at most 1 000 000 cells, labels and tasks
with 10 000 000 characters in all. A value shown whole stops 64 levels down (`…` below): a task
object's children go as deep as the note's outline.

**Results** show values as the editor renders text: links as links, lists joined with `, `,
dates as `2026-10-15` (`2026-10-15 09:30` with a time), durations in words, a missing value as
`–`. The HTML export, the clipboard and the other exports keep the block's source.

### Inline queries

Dataview's inline query — a code span starting with `=` (Dataview's default prefix) — shows the
value of one expression of the language above, evaluated for the page it is on: `this` is the
page, and its fields and `file` can also be named bare (`file.name` = `this.file.name`). Links,
fields of other pages, dates, durations and every function above work; the source stays in the
file byte for byte.

```markdown
Strona: `= this.file.name`, termin za tydzień: `= date(today) + dur(1 week)`.
Telefon: `= [[Jan Kowalski]].telefon`, otwarte zadania: `= length(filter(this.file.tasks, (t) => !t.completed))`.
```

* **Precedence** — the same span is Brulion's inline calculation (§9 "Inline calculations"); the
  calculator comes first and Dataview reads only what the calculator cannot evaluate. An empty
  Dataview value (a missing field, `null`) or an expression neither reads shows the calculator's
  `#ERR`; a Dataview expression that cannot be evaluated (too costly, a value too large) shows a
  muted error chip with its message. A plain value (text, a number, a date) is a chip like a
  calculation's result; a value with links or tags is rendered as the editor renders text.
* **Where** — the editor's rendered blocks (also in table cells, embeds and transclusions); it
  follows the index (a field changed on another page shows on the next save). The HTML, PDF, DOCX
  and Pandoc exports and published pages put the value's Markdown in place of the span (over the
  exported notes); the Markdown exports, the clipboard and query results keep the span as written.
* **Limits** — those of queries (above), with a smaller budget of steps: an inline query is
  evaluated while its text is drawn, so one too costly stops with its message at once. No network,
  no script engine; `` `$= …` `` (DataviewJS) stays code.

## 11. Other rendering extensions (Obsidian compatible)

`==highlight==`, coloured highlights (below), `%%hidden comment%%`, encrypted text (below: Meld
Encrypt's `%%🔐γ … 🔐%%`), callouts `> [!note] Title`
(`note`, `tip`, `warning`, `danger`, `info`, `todo`, `quote`), footnotes `[^1]`, GFM tables, task
lists, strikethrough, autolinks, math formulas, Mermaid diagrams and embedded X posts (below). Raw
HTML in notes is rendered as escaped text (never executed) — apart from the `<mark>` tags of
coloured highlights, which are read, never passed on, `<br>` (`<br/>`, `<br />`, any case) in a
table cell: GFM's line break in a cell, as Obsidian draws it and the CSV import writes it (§9
"CSV") — the editor shows a header's lines one under the other and a body cell's one after another;
the file keeps the tag — and official X post embeds (`<blockquote class="twitter-tweet">`, parsed
offline into a card, never executed).

### Coloured highlights

Obsidian has no syntax of its own for a coloured highlight; its Highlightr plugin writes HTML that
Obsidian, GitHub, Pandoc and browsers show without any plugin. Brulion reads and writes that
(`markdown/highlight.h`):

```markdown
To jest ==zwykłe zakreślenie==, a to <mark style="background: #FF5582A6;">czerwone</mark>.
<mark class="hltr-blue">niebieskie</mark> · <mark>bez koloru</mark>
```

* **Palette** — Highlightr's default colours, written exactly so: red `#FF5582A6`, orange
  `#FFB86CA6`, yellow `#FFF3A3A6`, green `#BBFABBA6`, cyan `#ABF7F7A6`, blue `#ADCCFFA6`, purple
  `#D2B3FFA6`, pink `#FFB8EBA6`, grey `#CACFD9A6`; `==…==` (and a `<mark>` without a colour) is the
  default highlight (the theme's).
* **Reading** — a `<mark …>` tag as CommonMark reads an HTML tag (tag name in any case, attributes
  quoted or not, on one line, at most 512 characters; `<marker>`, `<mark/>` are not), closed by
  `</mark>`; each `</mark>` closes the nearest open one (nesting allowed), unpaired tags stay text,
  and so do tags in code spans and comments. The text between is inline Markdown (`**bold**`,
  links, `==…==`). The colour comes from the `style`'s `background-color` / `background`
  declaration (the last one; its first colour: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`,
  `rgba()`, a CSS colour name, also inside `linear-gradient(…)` as Highlightr's "lowlight" writes
  it), else from Highlightr's class `hltr-<colour>`; Highlightr's colours are matched exactly
  (with or without their alpha), any other colour goes to the nearest palette colour by hue (grey
  when barely coloured or nearly black or white), anything else (no colour, `url(…)`, an
  expression) is the default highlight. **Safety**: the note's CSS and other attributes are never
  passed on — the renderer, the editor's syntax colours and the exports show only palette colours
  (`InlineRenderer`: a span tinted with the palette's translucent colour, readable on light and
  dark paper).
* **Writing** (the editor's "Highlight", docs/UI.md "Coloured highlights";
  `markdown::setHighlight`) — the default colour as `==text==` (or `<mark>text</mark>` where `==`
  could not pair, "a==(b)==c"), the others as `<mark style="background: #FF5582A6;">text</mark>`.
  A selection inside a highlight (or covering one exactly, markers included) recolours or removes
  that highlight; otherwise the selection, without blanks at its ends, is wrapped and highlights
  wholly inside it lose their markers. A selection over several lines or one cutting a highlight's
  marker is refused. Nothing else of the text changes.
* **Exports** — HTML: `<mark style="background: #FF5582A6;">` (the palette's colour; `<mark>`
  for the default); Pandoc: `[text]{.mark .hltr-red}` (`[text]{.mark}` for the default); the
  Markdown, Obsidian and Logseq exports keep the source.

### Math formulas

Formulas are written as LaTeX and drawn by Brulion as Unicode rich text (no KaTeX, no web
view, nothing is executed); the note keeps the LaTeX source. Inline: `$E = mc^2$`. Display,
also over several lines: `$$\frac{a}{b}$$`. A fenced block:

````
```math
\sum_{i=1}^{n} i = \frac{n(n+1)}{2}
```
````

The fence languages are `math`, `latex` and `tex`; such a block is edited in place (the
LaTeX source while editing, the formula otherwise), and Enter starts a new formula line.
Supported: Greek letters, common operators, arrows and set symbols; big operators (`\sum`,
`\int`, `\bigcup`, `\bigoplus`…; `\limits`, `\nolimits` and the styles `\displaystyle`…
are accepted and show nothing); `^` and `_` (also `^{…}`, `_{…}`); `\frac`/`\dfrac`/`\tfrac`
(vulgar fractions where one exists), `\sqrt[n]{…}`; `\text` (with `\&`, `\%`, `\$`, `\#`,
`\_`, `\{`, `\}`), `\operatorname`, `\mathbf`, `\mathbb`, `\boldsymbol`/`\bm`, `\vec`,
`\hat`, `\bar`, accents; `\left…\right`, `\middle` and the sizes `\big`, `\Big`, `\bigg`,
`\Bigg` (also with `l`, `r`, `m`) before a delimiter: a character (`<` and `>` are ⟨ ⟩, `.` is
none), an escaped one (`\{`, `\}`, `\|` is ‖) or a command (`\langle`); matrices (`pmatrix`,
`bmatrix`, `Bmatrix`, `vmatrix`, `Vmatrix`), `cases`, `aligned` and `array`, also nested (only
an environment's own `&` and `\\` separate its cells and rows, not those in braces or escaped).
Unknown commands stay as written; a part nested deeper than 48 levels (braces, arguments,
environments) is shown as its source. Spaces between atoms are ignored as in LaTeX (`\ `,
`\,`, `\quad` are explicit spaces); lowercase Greek is italic, uppercase upright. The HTML
export shows the formula (display formulas are centred), also a ```` ```math ```` block that is a
list item of its own (what `/Math formula` writes in an outline or a journal); other fenced
list items are exported as code blocks.

Where a formula is (in a block's inline text, after code spans and comments are masked):

* `$$…$$` runs to the next `$$`, also over several lines; content of spaces only is no formula.
* For the block structure (§4), a line that is only `$$` (any indentation, also inside a list
  item or a quote) opens a display formula that runs to the next line that is only `$$`, like a
  fence: the lines between belong to the formula and its block even when they look like block
  syntax (`+ b`, `- c`, `> d`, `1. e`, `# f`, `---`). A blank line before that closing line ends
  it (TeX allows none in a formula): the `$$` line is then ordinary text and the following lines
  are blocks as usual. A `$$` that shares its line with the formula does not hold the lines
  together (`$$a` / `+ b$$` breaks at `+ b`) — write such formulas between `$$` lines or in a
  ```` ```math ```` block. The editor writes a blank line after a block whose `$$` line it leaves
  unclosed when a later `$$` line would close it (the blocks between stay blocks), and never
  makes a line that is only `$$` a task (`- [ ] $$` opens no formula).
* Inline `$…$` follows pandoc's `tex_math_dollars`, tightened for prices and variables: the
  opening `$` has a non-space character right after it and does not directly follow a letter
  or digit; the closing `$` has a non-space character right before it and is not followed by
  a letter or digit. A `$` with a space before it never closes a formula: the attempt ends
  there, and that `$` may open a formula itself (`$5 a wzór $x$`: only `$x$`). An inline
  formula may go on to the next line of the same block but never crosses a blank line. Text,
  not formulas: `$5 i $10`, `15$, 10$`, `10$/h … 15$/h`, `$PATH:$HOME`, `Niech$x$`.
* A `$` or `$$` without a partner is text and hides no later formula.
* What starts inside a formula belongs to it — in the editor, the HTML export and the index
  (tags, backlinks, tasks, reminders) alike, as with a code span: a `#tag`, `[[link]]`, URL,
  task date (`📅 …`), reminder (`⏰ …`) or `key:: value` there is part of the formula. A
  block's id (`^id`, `id::`) and `collapsed::` stay the block's even there, so references to it
  keep working. Whatever starts first wins: a formula in a link label (`[$x^2$](Wykres.md)`)
  leaves the link a link.
  The formula is found in the block's text as the editor shows it: a list item's blank lines
  and code lines end an inline formula like a blank line.
* `\$` is a literal dollar: importers that write plain text (HTML, Evernote, Google Keep, Notion
  databases, Trilium, iCalendar) escape the opening `$` of whatever would be a formula by these
  rules, block by block and table cell by table cell (`Cena \$10, Netflix 15$`, `\$x$`); dollars
  that pair with nothing stay as written, code, link targets, bare URLs and property values are
  never changed (when the opening `$` is in one of them, the closing one is escaped). `\(`, `\)`,
  `\[` and `\]` are ordinary escapes (literal brackets, as the importers write them), not math
  delimiters — as in Obsidian. (Brulion 0.3.3–0.3.5 read `\(…\)` and `\[…\]` as formulas; such
  notes now show the brackets and should use `$…$` / `$$…$$`.)

Polish typography (display only, the file is unchanged): a one-letter word (`a`, `i`, `o`, `u`,
`w`, `z`) never ends a line — the space after it is shown as a no-break space.

### Mermaid diagrams

A fenced block with the language `mermaid` (as in Obsidian, GitHub and GitLab; the language is
read in lower case) is a diagram. Brulion draws it with its own parser and layout (core module
`diagram`, docs/ARCHITECTURE.md) — no Mermaid.js, no web view, nothing from a note is executed:
`click`, `href` and `callback` lines are ignored entirely and styles take nothing but colours,
widths and dashes. The note keeps the source; the editor shows the diagram and edits the source
in place (docs/UI.md "The block editor"), `/Diagram` inserts a small flowchart.

````
```mermaid
flowchart LR
    A[Pomysł] --> B{Czy warto?}
    B -->|Tak| C[Zrób to]
    B -->|Nie| D([Odłóż])
```
````

Every type: `%%` comment lines, `%%{init: …}%%` directives (also over several lines) and the
front matter's configuration are ignored; its `title:` is drawn above the diagram. Labels: text
in quotes may hold any character (brackets, `|`, `;`); `` "`Markdown`" `` strings are shown as
their plain text (`**`, `*` dropped, `\n` a line break); `<br>` (`<br/>`, `<br />`) breaks a line;
`<b>`, `<i>`, `<span>` and other simple formatting tags show their text, any other markup is
text; Mermaid's entity codes `#quot;`, `#35;`, `#x41;` and HTML's `&amp;` are characters (never
controls or surrogates). Long labels wrap at about 15 em and are cut at 1000 characters
(40 lines).

* **Flowcharts** — `graph` or `flowchart`, then `TB`/`TD` (default), `BT`, `LR` or `RL`;
  statements on lines or separated by `;`. Nodes: `id` (letters of any script, digits, `_`, `-`
  and `.` inside), `id[text]`, `(rounded)`, `([stadium])`, `[[subroutine]]`, `[(cylinder)]`,
  `((circle))`, `(((double circle)))`, `>asymmetric]`, `{rhombus}`, `{{hexagon}}`,
  `[/parallelogram/]`, `[\alternative\]`, `[/trapezoid\]`, `[\inverted trapezoid/]`, and
  Mermaid 11's `id@{ shape: diam, label: "…" }` (the names of the shapes above: `rect`,
  `rounded`, `stadium`, `subproc`, `cyl`/`db`, `circle`, `dbl-circ`, `odd`, `diam`/`decision`,
  `hex`, `lean-r`, `lean-l`, `trap-b`, `trap-t`, …). A node's last shape and text win; a node
  only named keeps its id as its text. Links: `-->`, `---`, `-.->`, `-.-`, `==>`, `===`, `~~~`
  (invisible: laid out, not drawn), ends `--o` (circle), `--x` (cross), `<-->`, `o--o`, `x--x`;
  longer forms span more ranks (`--->`, `-..->`, `====>`); labels `-->|text|` and
  `-- text -->` (`-. text .->`, `== text ==>`); chains `A --> B --> C` and groups
  `A & B --> C & D` (a link from each to each). `subgraph id [Title]`, `subgraph "Title"`,
  `subgraph Title words` … `end`, nested up to 16 levels; a node belongs to the subgraph it is
  first named in (named later in a deeper one, it moves there); `direction LR` inside a
  subgraph lays it out in that direction; a link may end at a subgraph (`A --> sub`; one to its
  own member is not drawn). Styles: `classDef name,other fill:#f9f,stroke:#333,…`,
  `classDef default …` (every node), `class a,b name`, `A:::name`, `style id …` (nodes and
  subgraphs), `linkStyle 0,2 …` / `linkStyle default …` (by the order links are written, each
  pair of a chain or group counting). Properties: `fill`, `stroke`, `color`, `stroke-width`,
  `stroke-dasharray`, `font-weight`; colours `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`,
  `rgb()`/`rgba()`, CSS names and `transparent` — anything else is dropped. A node with a
  fill and no `color` gets dark or light text by contrast. `accTitle:` is the title when there
  is none; `accDescr` is ignored.
* **Sequence diagrams** — `sequenceDiagram`. `participant A`, `participant A as Alicja`, `actor B`
  (a stick figure), `create participant …` (drawn like the others), participants named by
  their first message too; `destroy` is ignored. Messages `A->>B: text` with `->` (line),
  `-->` (dotted), `->>` / `-->>` (arrow), `<<->>` / `<<-->>` (both ways), `-x` / `--x`
  (cross), `-)` / `--)` (open arrow); `->>+B` activates the receiver, `->>-B` deactivates the
  sender; `activate A` / `deactivate A`; `A->>A` a message to itself. `Note left of A: …`,
  `Note right of A: …`, `Note over A: …`, `Note over A,B: …`. Blocks `loop`, `alt` … `else`,
  `opt`, `par` … `and`, `critical` … `option`, `break`, `rect <colour>` … `end` (nested up to
  16 levels); `box [colour] [Title]` … `end` around participants; `autonumber [start [step]]`,
  `autonumber off`; `title …`. Participants are drawn at the top and again at the bottom.
  `link`/`links` menus, `properties` and `details` are ignored.
* **Pie charts** — `pie`, optionally `showData` and `title …` on the same line or `title …`
  on its own; slices `"Label" : 42.5` (a number with `.`). Zero and negative values are left
  out; slices go clockwise from the top in the written order, with their share on slices of
  14° or more and in the legend (with the value too under `showData`). A chart of the numbers of
  a table, a calc block or a query is a ```chart block (§9 "Charts").

Other Mermaid types (`classDiagram`, `stateDiagram`, `erDiagram`, `gantt`, `journey`, `mindmap`,
`timeline`, `gitGraph`, `C4…`, `quadrantChart`, `requirementDiagram`, `sankey`, `xychart`,
`block`, `packet`, `kanban`, `architecture`, `radar`, `treemap`, `zenuml`) are recognised: the
editor shows their source with a note that Brulion does not draw them yet. A source Brulion
cannot read shows the source with the reason and its line (the line in the block, the opening
fence excluded).

Colours follow the theme, as in Obsidian: nodes, actors and activations tinted with the accent
colour on the block's background, lines in the muted text colour, notes amber, pie slices from
a fixed set (light pastels in the light theme, deep tones in the dark one); colours a diagram
sets itself are kept in both themes. Bounds (sources come from sync and imports): 100 kB of
source, 1000 nodes, 3000 links, 200 subgraphs, 300 participants, 500 messages and notes
(2000 statements of a sequence diagram in all), 64 slices, 16 levels of nesting, a drawing of
at most 50 000 px on either side; more is reported as too large instead of being drawn. The
layout is a layered one like Mermaid's (dagre) but not the same pixel for pixel: subgraphs are
laid out from the inside out, so a link into one runs from its frame to the node.

The HTML exports draw a diagram as inline SVG — the light colours in its attributes, the dark
ones in a `@media (prefers-color-scheme: dark)` rule, nothing active — with the source folded
under it (`<details>`); a diagram Brulion cannot draw stays a code block. The clipboard's HTML,
the Markdown, Obsidian, Logseq and Pandoc exports keep the source (pandoc filters such as
`mermaid-filter` can draw it). Embedded pages and blocks (`![[Page]]`, `!((id))`) show a
diagram's source.

### Embedded X posts

An X (formerly Twitter) post can be embedded in two formats, both kept untouched in the Markdown
file and parsed offline in pure Rust (`brulion-markdown::xembed`):

1. **Official X HTML embed** — pasted verbatim from X's "Embed post" dialog
   (`<blockquote class="twitter-tweet">` or `twitter-video`, optionally followed by X's
   `<script async src="https://platform.x.com/widgets.js" …></script>` or `platform.twitter.com`):

   ```markdown
   <blockquote class="twitter-tweet" data-theme="dark"><p lang="en" dir="ltr">First paragraph.

   Second paragraph with a link https://t.co/example</p>&mdash; Author (@handle) <a href="https://x.com/handle/status/1234567890123456789">December 19, 2026</a></blockquote>
   <script async src="https://platform.x.com/widgets.js" charset="utf-8"></script>
   ```

   Internal blank lines inside `<p>…</p>` and the companion `widgets.js` script line (even after a
   single blank line) are folded into one atomic HTML block (`BlockKind::Html`), so the post stays
   a single block in the outline, document view, reading mode, and exports. Scripts from any other
   origin are never folded and never executed.

2. **Obsidian-compatible URL embeds** — `![](https://x.com/<handle>/status/<id>)`,
   `![Caption](https://twitter.com/<handle>/status/<id>)`, `![](<https://x.com/…>)`,
   `![[https://x.com/<handle>/status/<id>]]`, or `![[https://x.com/<handle>/status/<id>|Caption]]`
   (hosts `x.com`, `twitter.com`, `mobile.*`, `fxtwitter.com`, `vxtwitter.com`, `fixupx.com`, plus
   `/i/status/<id>` and `/i/web/status/<id>`). X status URLs are excluded from web-picture
   downloading and page transclusions.

**Offline-first rendering and privacy:** by default, Brulion renders a native card parsed locally
from the note (author, `@handle`, decoded text paragraphs, safe `http://`/`https://` links, date,
and "Open on X"), making zero network requests and never executing raw HTML or `<script>` tags.
Each card offers a **Load X widget** toggle that loads X's official embed (`dnt=true`) inside an
isolated sandboxed `<iframe>` (`platform.twitter.com/embed/Tweet.html`) for attached photos,
videos, cards, or polls, and switches back to the offline card on click. You can also opt in to
**Auto-load embedded X posts** under **Settings → Editor → Media & code** (`autoLoadXEmbeds`,
device-local, off by default, never synced in `.brulion/config.json`): when enabled, cards lazily
mount their sandboxed `<iframe>` via `IntersectionObserver` + `loading="lazy"`, per-card collapse
back to **Offline card** still works, disabling the setting unmounts auto-loaded iframes
immediately, and nothing auto-loads under App Lock or inside locked encrypted notes.

The HTML exports render embedded X posts as static, HTML-escaped `<figure class="x-embed">` cards
with zero `<script>` tags (inline X embeds inside a paragraph become plain external links).
Markdown, Obsidian, and Logseq exports preserve the source verbatim.

### Embedded YouTube videos

A YouTube video can be embedded in three formats, all kept untouched in the Markdown file and
parsed offline in pure Rust (`brulion-markdown::youtubeembed`):

1. **Obsidian-compatible URL embeds** — `![](https://www.youtube.com/watch?v=<id>)`,
   `![Caption](https://youtu.be/<id>?t=1m23s)`, `![](<https://www.youtube.com/…>)`,
   `![[https://www.youtube.com/watch?v=<id>]]`, or `![[https://youtu.be/<id>|Caption]]`.
2. **Logseq-compatible video macro** — `{{video https://www.youtube.com/watch?v=<id>}}`.
3. **Official YouTube `<iframe>` snippet** — pasted verbatim from YouTube's "Share → Embed" dialog
   (`<iframe … src="https://www.youtube.com/embed/<id>" …></iframe>` or `youtube-nocookie.com`).
   Unclosed `<iframe>` tags, nested tags inside `<iframe>`, or trailing content are rejected.

Supported hosts are `youtube.com`, `www.youtube.com`, `m.youtube.com`, `music.youtube.com`,
`youtu.be`, `www.youtu.be`, `youtube-nocookie.com`, and `www.youtube-nocookie.com`; supported paths
are `/watch?v=<id>`, `/<id>` (on `youtu.be`), `/embed/<id>`, `/shorts/<id>`, `/live/<id>`, and
`/v/<id>`, with strict 11-character YouTube video IDs (`[A-Za-z0-9_-]{11}`), optional start
timestamps (`t`, `start`, `time_continue`, or `#t=`, up to 86 400 s), and optional `list=`
playlists. YouTube URLs are excluded from web-picture downloading and page transclusions.

**Offline-first rendering and privacy:** by default, Brulion renders a native offline card (title
or caption, video ID, optional start-time and Shorts badges, **Play video**, and **Open on
YouTube**) making zero network requests and mounting zero `<iframe>` elements. Clicking **Play
video** loads YouTube's privacy-enhanced player (`https://www.youtube-nocookie.com/embed/<id>?rel=0`,
never `autoplay=1`) inside a sandboxed `<iframe>` with `referrerPolicy="strict-origin-when-cross-origin"`
(required by YouTube's embed player to avoid Error 153), and switches back to the offline card on
click. You can also opt in to **Auto-load embedded YouTube videos** under **Settings → Editor →
Media & code** (`autoLoadYouTubeEmbeds`, device-local, off by default, never synced in
`.brulion/config.json`): when enabled, cards lazily mount their sandboxed `<iframe>` via
`IntersectionObserver` + `loading="lazy"` without auto-playing, per-card collapse back to **Offline
card** still works, disabling the setting unmounts auto-loaded iframes immediately, and nothing
auto-loads under App Lock or inside locked encrypted notes.

The HTML exports render embedded YouTube videos as static, HTML-escaped `<figure class="youtube-embed">`
cards with zero `<script>` or `<iframe>` tags (inline YouTube embeds inside a paragraph become plain
external links). Markdown, Obsidian, and Logseq exports preserve the source verbatim.

### Embedded Vimeo, Spotify, SoundCloud, and Loom media

Vimeo, Spotify, SoundCloud, and Loom embeds are kept untouched in the Markdown file and parsed
offline in pure Rust (`brulion-markdown::mediaembed`, `#![forbid(unsafe_code)]`, linear-time,
zero regex, zero new dependencies):

1. **Obsidian-compatible URL embeds** — `![](<url>)`, `![Caption](<url>)`, `![](<<url>>)`,
   `![[<url>]]`, or `![[<url>|Caption]]` (UTF-8 captions including Polish diacritics `ąćęłńóśźż`
   are preserved verbatim).
2. **Logseq-compatible video macro** — `{{video <url>}}` for video providers (**Vimeo** and
   **Loom** only; rejected for audio-only Spotify and SoundCloud).
3. **Official `<iframe>` snippets** — `<iframe … src="<url>" …></iframe>` (including
   protocol-relative `//…` sources and self-closing `<iframe … />`). Duplicate `src` attributes,
   unclosed `<iframe>` tags, nested tags inside `<iframe>`, trailing markup after `</iframe>`, and
   oversized snippets (`> 8 192` bytes for HTML, `> 4 096` bytes for URL/Markdown/macro forms) are
   rejected.

Supported hosts, paths, and canonical privacy-safe embed URLs:

* **Vimeo** — hosts `vimeo.com`, `www.vimeo.com`, and `player.vimeo.com`; paths `/<id>`,
  `/<id>/<hash>`, `/video/<id>`, and `/manage/videos/<id>[/<hash>]` (numeric non-zero IDs up to
  20 digits; optional 6–32 hex privacy hash; optional `#t=` / `?t=` start timestamp up to
  86 400 s). Canonical watch URL: `https://vimeo.com/<id>[/<hash>][#t=<n>s]`. Canonical embed URL:
  `https://player.vimeo.com/video/<id>?[h=<hash>&]dnt=1[#t=<n>s]` (always `dnt=1`, never
  `autoplay=1`).
* **Spotify** — host `open.spotify.com` only; paths `/{track,album,playlist,episode,show}/<id>`,
  `/intl-<locale>/<kind>/<id>`, `/embed/<kind>/<id>`, and `/embed-podcast/{episode,show}/<id>`
  (exact 22-character alphanumeric IDs; optional `?t=` start timestamp). Canonical URL:
  `https://open.spotify.com/<kind>/<id>[?t=<n>]`. Canonical embed URL:
  `https://open.spotify.com/embed/<kind>/<id>[?t=<n>]` (never `autoplay=1`).
* **SoundCloud** — web hosts `soundcloud.com`, `www.soundcloud.com`, `m.soundcloud.com` with
  `/<user>/<track>` or `/<user>/sets/<set>` (ASCII slugs `[A-Za-z0-9_-]{1,128}` excluding reserved
  routes/tabs), and player host `w.soundcloud.com/player/?url=<encoded>` (strict single-pass
  percent-decoding validating inner `soundcloud.com` web paths or
  `api.soundcloud.com/{tracks,playlists}/<id>`). Canonical embed URL:
  `https://w.soundcloud.com/player/?url=<percent-encoded-target>&auto_play=false` (never
  `auto_play=true`).
* **Loom** — hosts `loom.com` and `www.loom.com`; paths `/share/<id>` and `/embed/<id>` (exact
  32-character hex IDs lowercased; optional `?t=` / `#t=` start timestamp). Canonical share URL:
  `https://www.loom.com/share/<id>[?t=<n>]`. Canonical embed URL:
  `https://www.loom.com/embed/<id>[?t=<n>]` (never `autoplay=1`).

All four parsers enforce `http://`/`https://` schemes only and reject userinfo credentials
(`user@host`), explicit or non-standard ports, backslashes, control/whitespace characters, and
disallowed or spoofed hosts (including inside SoundCloud's percent-encoded `url=` parameter).
Matched Vimeo, Spotify, SoundCloud, and Loom URLs are excluded from web-picture downloading
(`brulion-app-editor`, `brulion-io`) and page transclusions.

Static HTML exports render standalone Vimeo, Spotify, SoundCloud, and Loom embeds as escaped,
zero-`<script>`, zero-`<iframe>` `<figure class="media-embed media-embed-<provider>">` offline
cards showing the provider badge, caption or ID, optional start timestamp, and canonical link to
the original URL (inline embeds inside a paragraph become plain external links). Markdown, Obsidian,
and Logseq exports preserve the source verbatim.

### Embedded Bluesky, Reddit, CodePen, and Figma content

Bluesky, Reddit, CodePen, and Figma embeds are kept untouched in the Markdown file and parsed
offline in pure Rust (`brulion-markdown::socialembed`, `#![forbid(unsafe_code)]`, linear-time,
zero regex, zero recursion, zero new dependencies):

1. **Obsidian-compatible URL embeds** — `![](<url>)`, `![Caption](<url>)`, `![](<<url>>)`,
   `![[<url>]]`, or `![[<url>|Caption]]` (UTF-8 captions including Polish diacritics `ąćęłńóśźż`
   are preserved verbatim).
2. **Official `<blockquote>` snippets (Bluesky and Reddit)** — `<blockquote class="bluesky-embed">`
   with optional companion `<script async src="https://embed.bsky.app/static/embed.js" …></script>`
   and `<blockquote class="reddit-embed-bq">` with optional companion
   `<script async src="https://embed.reddit.com/widgets.js" …></script>`. Like X embeds, the
   structural parser (`brulion-markdown::structure`) folds internal blank lines inside a closed
   blockquote and its matching companion `<script>` tag (same line, next line, or after one blank
   line) into a single atomic `Html` block without ever executing the script; unclosed blockquotes
   and untrusted or cross-provider `<script>` tags are never folded. Post text, links (`http://`
   and `https://` only), author name/handle, subreddit, title, and date label are extracted cleanly
   with `<script>`/`<style>` bodies stripped.
3. **Official `<iframe>` snippets (CodePen, Figma, Bluesky, and Reddit)** —
   `<iframe … src="<url>" …></iframe>` (including protocol-relative `//…` sources and self-closing
   `<iframe … />`). Duplicate `src` attributes, `<script>` markers inside attributes, unclosed
   `<iframe>` tags, nested tags inside `<iframe>`, trailing markup after `</iframe>`, and oversized
   snippets (`> 65 536` bytes for `<blockquote>`, `> 8 192` bytes for `<iframe>`, `> 4 096` bytes
   for URL/Markdown/script lines) are rejected.

Supported hosts, paths, and canonical iframe embed URLs:

* **Bluesky** — hosts `bsky.app` and `www.bsky.app` with `/profile/<handle-or-did>/post/<rkey>`,
  and `embed.bsky.app` with `/embed/<handle-or-did>/app.bsky.feed.post/<rkey>` (validated ATProto
  domain handle or `did:plc:`/`did:web:` DID, ASCII record key `[A-Za-z0-9_-]{1,64}`). Official
  `<blockquote>` embeds also validate `data-bluesky-uri="at://<actor>/app.bsky.feed.post/<rkey>"`
  and verify its record key against any post anchor. Canonical URL:
  `https://bsky.app/profile/<actor>/post/<rkey>`. Canonical iframe URL:
  `https://embed.bsky.app/embed/<actor>/app.bsky.feed.post/<rkey>`.
* **Reddit** — hosts `reddit.com`, `www.reddit.com`, `old.reddit.com`, and `embed.reddit.com` with
  `/r/<sub>/comments/<id>[/<slug>[/<comment_id>]]` (subreddit `[A-Za-z0-9][A-Za-z0-9_]{1,31}`,
  base36 alphanumeric post/comment IDs `1..=16`, optional clean ASCII or percent-encoded UTF-8
  slug excluding dots/paths). Canonical URL:
  `https://www.reddit.com/r/<sub>/comments/<id>/[<slug>/]` (or `/comment/<comment_id>/`).
  Canonical iframe URL: `https://embed.reddit.com/r/<sub>/comments/<id>/…`.
* **CodePen** — hosts `codepen.io` and `www.codepen.io` with `/<user>/pen/<slug>`,
  `/<user>/embed/<slug>`, or `/<user>/embed/preview/<slug>` (ASCII `[A-Za-z0-9_-]` user and slug
  excluding reserved non-user routes). Canonical URL: `https://codepen.io/<user>/pen/<slug>`.
  Canonical iframe URL: `https://codepen.io/<user>/embed/<slug>?default-tab=result`.
* **Figma** — hosts `figma.com`, `www.figma.com`, and `embed.figma.com` with
  `/{file,design,board,proto}/<key>[/<slug>]`, plus legacy wrapper URLs
  `{www.,}figma.com/embed?embed_host=share&url=<encoded>` (strict single-pass percent-decoding
  validating an inner `figma.com` URL, never recursive; optional sanitized `node-id`). Canonical
  URL: `https://www.figma.com/<kind>/<key>[?node-id=<id>]`. Canonical iframe URL:
  `https://embed.figma.com/<kind>/<key>?embed-host=share[&node-id=<id>]`.

All four parsers enforce `http://`/`https://` schemes only (plus `at://` solely inside Bluesky's
`data-bluesky-uri` attribute) and reject userinfo credentials (`user@host`), explicit or
non-standard ports, backslashes, control/whitespace characters, and spoofed or disallowed hosts.
Matched Bluesky, Reddit, CodePen, and Figma URLs are excluded from web-picture downloading
(`brulion-app-editor`, `brulion-io`) and page transclusions.

Static HTML exports render standalone Bluesky, Reddit, CodePen, and Figma embeds as escaped,
zero-`<script>`, zero-`<iframe>` `<figure class="social-embed social-embed-<provider>">` offline
cards showing the provider badge, author/community metadata, extracted text or caption, and
canonical link to the source URL (inline embeds inside a paragraph become plain external links).
Markdown, Obsidian, and Logseq exports preserve the source verbatim.

### Rich link preview cards (OpenGraph / oEmbed)

A standalone external `http://` or `https://` web bookmark on its own line (`https://example.com`,
`<https://example.com>`, or `[Title](https://example.com)`) outside the dedicated embed providers
above and direct media/image/PDF file URLs renders as an offline bookmark card with zero automatic
network requests by default (`autoLoadLinkPreviews`, device-local, off by default, never synced).

* **Opt-in loading** — click **Load preview** on an individual card, or turn on automatic lazy
  loading (`IntersectionObserver`) in Settings → Editor.
* **Privacy & SSRF protection** — on desktop and Android, metadata (`og:*`, `twitter:*`,
  `<title>`, and optional `application/json+oembed`) and optional raster thumbnails (never SVG) are
  fetched exclusively in Rust without cookies, referrers, or authorization headers. Private,
  loopback, RFC1918, link-local, CGNAT, ULA, and local-DNS addresses are rejected on the initial
  URL, every redirect hop (up to 5), DNS resolution, secondary oEmbed endpoints, and thumbnails.
  Cached entries live only in the device-local cache directory outside the synced notebook folder
  and can be cleared in Settings → Editor.
* **Encryption & App Lock** — previews are refused while App Lock is active and never auto-fetch
  inside locked encrypted (`.mdenc`) notes.
* **Browser edition & exports** — in the standalone browser WASM edition, preview fetching is
  unavailable due to browser CORS/SSRF restrictions and reports an explicit unsupported message.
  Static HTML exports emit plain external links; Markdown exports preserve the source verbatim.

### Offline link archiving

Standalone public `http://` or `https://` links and URL-form embed cards (X, Bluesky, Reddit,
YouTube, Vimeo, Spotify, SoundCloud, Loom, CodePen, Figma, and arbitrary web articles) can be saved
permanently offline via the **Save offline** button on any card, or automatically when pasted,
slash-inserted, or shared on Android if **Save links offline automatically** (`autoSaveLinksOffline`,
device-local, default `false`, never synced) is enabled in Settings → Editor.

* **Social posts (X, Bluesky, Reddit)** — replaced in place with a canonical zero-`<script>`
  `<blockquote>` (parsed strictly via pure-Rust oEmbed/API extractors; raw network HTML is never
  written) plus downloaded raster images saved into `assets/` and linked as `![[assets/...]]`.
* **Web pages and articles** — saves the full readable article as a note in the localized clippings
  folder (`Clippings/`, `Wycinki/`, or `Ausschnitte/`) with cover image in `assets/`, and replaces
  the link in the current note with a compact `> [!summary]` callout linking to the archived note.
* **Video, audio, and developer embeds** — keeps the embed block alongside archived metadata and
  downloaded raster thumbnail in `assets/` when available.
* **Safety & privacy** — unauthenticated SSRF-guarded Rust fetches (no cookies, referrers, or auth
  headers; private/loopback/local-DNS hosts and redirects refused; streaming byte caps; raster-only
  image sniffing). Refused while App Lock is active or inside locked `.mdenc` notes. Unavailable in
  the standalone browser WASM edition.

### Encrypted text

Text under a password, in the format of Obsidian's **Meld Encrypt** plugin, so one notebook opens
in both apps with the same passwords (`markdown/encrypted.h` finds the markers; the core modules
`encryption` and `crypto` read and write the formats; docs/UI.md "Encrypted notes"):

```markdown
- Bank: %%🔐γ 💡dog's name💡AQNbYAWeS1Nspelbi7JOIG57XRSQf2Bct+v9VEmf…== 🔐%%
- Gate: 🔐γ AQNbYMvZAzQYxzMUrFbx/ceXQJ4WLfzjtoGrwD22RnZA9Jvry… 🔐
```

* **A fragment** is a prefix, an optional public hint between two `💡`, a payload of standard
  Base64 and a suffix, all on one line, with no `🔐` between them. Hidden (`%%🔐γ ` … ` 🔐%%`): an
  Obsidian comment, which Obsidian's reading view does not show; visible (`🔐γ ` … ` 🔐`): Obsidian
  shows a 🔐 to click. A hidden prefix needs the hidden suffix, a visible one the visible suffix. The
  prefix names the version: `γ` (v3, the current one), `β` (v2), `α` (v1), a bare `🔐 ` (the first,
  "obsolete" one); read in that order (`%%🔐γ ` before `🔐γ `). A payload shorter than its version's
  smallest ciphertext is no fragment (`🔐 hello 🔐` is text), nor is one with a character outside
  Base64 or a hint without its closing `💡`. A hint never holds `🔐`, `💡` or a line break.
* **Payloads** (the GCM tag of 16 bytes always ends the ciphertext): v3 — suite `1`, the PBKDF2
  rounds (3 bytes big-endian, 220 000 … 2 000 000), a 16-byte salt, a 12-byte IV, the ciphertext;
  AES-256-GCM with the key from PBKDF2-HMAC-SHA512 and, as associated data, the compact JSON
  `{"version":"3.0","kdf":{"name":"PBKDF2","hash":"SHA-512","iterations":…,"salt":"…"},
  "cipher":{"name":"AES-GCM","keyLength":256,"iv":"…","tagLength":128}}` (so the parameters are
  authenticated; strict, canonical Base64). v2 — a 16-byte IV, a 16-byte salt, the ciphertext;
  PBKDF2-SHA512, 210 000 rounds. v1 — a 16-byte IV, the ciphertext; PBKDF2-SHA256, 1000 rounds of
  the fixed salt `XHWnDAT6ehMVY2zD`. v0 — the ciphertext; the key SHA-256(password), the plugin's
  fixed 12-byte IV. Passwords and text are UTF-8 (the browser's TextEncoder / TextDecoder: a
  leading BOM of the text is dropped, invalid bytes become U+FFFD).
* **Writing**: always v3 (220 000 rounds, fresh salt and IV each time). An older fragment is read
  and becomes v3 when its text is saved again; its hint and look (hidden / visible) are kept.
  v0 and v1 are never written: a fixed IV or salt is too weak.
* **What the rest of Brulion sees**: the renderer shows a fragment as a locked chip — 🔒 with its
  hint, else "Encrypted" — an `encrypted:<from>-<to>` link at the top level, a plain chip in a
  link's label; plain text (copied plain text, notifications, link previews) shows `🔒`; the HTML,
  Pandoc and PDF exports show `🔒` for a visible fragment and nothing for a hidden one (a comment);
  the Markdown, Obsidian and Logseq exports keep it as written. The full-text index leaves
  fragments out (no word of their Base64; `SearchIndex::FormatVersion` 2). A fragment inside a
  code span stays code. **Links, tags, tasks and reminders inside encrypted text are never
  indexed** — the index never sees the plaintext: they are no backlinks, no tags, no tasks of
  Tasks and never ring.

**Encrypted pages** — a whole note as `Name.mdenc` (also Meld Encrypt's older `.encrypted`), JSON
as the plugin writes it (`JSON.stringify(…, null, 2)`, no final line break):

```json
{
  "version": "3.0",
  "hint": "public hint",
  "encodedData": "<ciphertext and tag, Base64>",
  "kdf": { "name": "PBKDF2", "hash": "SHA-512", "iterations": 220000, "salt": "<16 bytes>" },
  "cipher": { "name": "AES-GCM", "keyLength": 256, "iv": "<12 bytes>", "tagLength": 128 }
}
```

(the plugin writes `kdf` and `cipher` indented like the rest). Version `3.0` is read as the plugin's
validateEnvelopeV3 reads it — no other keys, exactly these names and lengths, rounds 220 000 …
2 000 000, the associated data rebuilt from the values in that order (a reordered file reads the
same) —; `2.0` and `1.0` (`{"version", "hint", "encodedData"}` with a v2 / v1 payload) are read;
`hint` is required; an empty file is a blank encrypted page (its password chosen on first unlock).
The hint is not authenticated (the plugin's design): changing it keeps the page readable. Saves
write `3.0`; an open page keeps its salt and rounds (only the IV is new each time), so a save costs
AES-GCM only. To the index an encrypted page is a file of its path only (an attachment): `[[Name.mdenc]]`
links to it, the sidebar and the quick switcher list it with a lock, nothing of its text is indexed.
The Workspace never writes anything but such JSON into a `.mdenc` file (an editor that does not
decrypt it cannot save plaintext there).

**Sync** merges encrypted text like any other text: a fragment is one line, so edits elsewhere on
the page merge and two devices that changed the same fragment get a conflict copy (both versions
kept). An encrypted page syncs as a binary file (`sync::isSyncTextPath`: `.mdenc` is no text
extension): changed on both sides, both versions are kept as a conflict copy — never merged line
by line, which could mix one save's IV with another's ciphertext. Syncthing makes its own conflict
copies the same way.

## 12. Templates

User guide: [TEMPLATES.md](TEMPLATES.md).

Files in `templatesFolder`. Variables: `{{date}}` (yyyy-MM-dd), `{{date:FORMAT}}` and
`{{time:FORMAT}}` (Qt date-time format), `{{time}}` (HH:mm), `{{title}}`, `{{weekday}}` (localised),
`{{month}}` (the month's name in the nominative, localised: "listopad" — Qt's `MMMM` writes the
genitive "listopada"), `{{week}}` (the ISO week number of the date), `{{end}}` / `{{end:FORMAT}}`
(the last day of a weekly or monthly note's period; elsewhere the date itself), `{{cursor}}`
(removed; `applyTemplate` returns its offset, the editor does not place the caret there yet),
`{{<extension>/<name> arguments}}` — a variable an extension offers (`brulion.variable`, docs/EXTENSIONS.md
"Template variables"; an id of letters, digits, `-` and `_`, a name as a macro's, arguments up to
the `}}` of the line), filled when the app's editor inserts the template or starts a page or a day
from it, left as written where no extension runs (`brulion-cli`, quick capture, the widgets) and
when its extension has none or it fails. A macro (`{{ext:…}}`, §13) is no template variable: it
stays as written, and the note made from the template shows it.
`weeklyTemplate` / `monthlyTemplate` are applied to new weekly / monthly notes as the journal
template to days, `{{date}}` being the period's first day (§1 "Weekly and monthly notes").
`journalTemplate` is applied to new daily notes:
a day without a note shows the template as its starting text, and the note is created — with
the template, filled for that day — by the first change; looking at a day never creates it.
Entries appended to today's note (quick capture, shares, the Android widgets' quick add, which
writes the same task line — `- [ ] text 📅 YYYY-MM-DD` or `⏰`/`⏰! YYYY-MM-DD HH:mm` — even with
the app closed) fill the template's empty last bullet (`- `) instead of adding below it, and
keep the note's line endings and BOM. A daily note that is not UTF-8 text is never appended to
(rewriting it would replace its other characters); the entry is refused (the widgets' one waits
in their queue).

## 13. WebAssembly plugin notes (Plugin Kernel ABI v2)

User extensions live as ordinary Markdown notes inside the notebook's special plugin folder —
`Plugins/` (English), `Wtyczki/` (Polish), or `Erweiterungen/` (German, case-insensitive) — carrying
a compiled WebAssembly binary (`wasm32-unknown`, zero WASI imports, compiled from **Blood v0.0.30**
or **Rust**; `docs/PLUGIN-KERNEL.md`, `docs/WASM-PLUGINS.md`, `docs/EXTENSIONS.md`). Everything
outside the payload block (headings, notes, links) is ordinary Markdown documentation preserved across
updates (`brulion-cli plugin apply --vault-note`).

````markdown
---
tags: [plugin, wasm]
permissions: [write]
description: Counts words in today's journal.
sha256: <64-hex sha256 digest of decoded .wasm bytes + sorted permissions>
---
# Word counter

Palette command: "Count words".

```wasm+gzip
H4sIAAAAAAAAA...
```
````

* **Special folder & payload** (`rust/crates/brulion-wasm-plugins/src/page.rs`): Only notes inside
  `Plugins/`, `Wtyczki/`, or `Erweiterungen/` are loaded as WASM plugin notes. The payload is either:
  1. **Embedded** in the first fenced block with language `wasm` / `wasm-base64` / `wasm+base64`
     (raw base64), `wasm+gzip` / `wasm-gzip` / `wasm.gz` (gzip + base64, default of `wasm pack`), or
     `wasm+deflate` / `wasm-deflate` (raw DEFLATE + base64; decompressed cap `16 MiB`), or
  2. **Linked** as a companion binary in the same folder via `wasm: my-plugin.wasm` (`plik:: my-plugin.wasm`).
* **Properties** (English or Polish keys, frontmatter or leading `key:: value`):
  * `tags:` — typically `[plugin, wasm]` (recognised tags: `plugin`, `wtyczka`, `wasm`, `wasm-plugin`).
  * `permissions:` / `uprawnienia:` — comma- or space-separated list (`write`/`zapis`, `ai`,
    `app`/`aplikacja`; reading is always allowed). Unknown permission words are reported, not granted.
  * `description:` / `opis:` — shown in Settings → Extensions.
  * `overrides:` / `zastępuje:` — built-in plugin id replaced by this note (`silownia`, `nawyki`,
    `fiszki`, `asystent`). A matching title (`Siłownia`, `Gym`, `Nawyki`, `Habits`, `Fiszki`,
    `Flashcards`, `Asystent AI`, `AI assistant`) also overrides it.
  * `sha256:` — optional integrity digest verified against the decoded `.wasm` bytes (either raw
    SHA-256 or canonical `wasm_plugin_hash` over decoded bytes + sorted permissions).
* **Id & approval**: the plugin id comes from `PluginManifestV2.id` (or the folded page title, max
  64 chars `[a-z0-9][a-z0-9._-]{0,63}`). Approval is device-local (`ext-approvals.json`, never
  synced) and covers the decoded `.wasm` bytes and sorted permissions, so editing prose around the
  block never invalidates approval.
* **Legacy `#extension` / ```` ```luau ```` pages**: Luau execution was completely removed in Plugin
  Kernel Stage 2 (`v0.60.0`); legacy `#extension` / `#rozszerzenie` pages remain readable as plain
  Markdown notes and are never executed (`luau_removed`).
* Full ABI v2 contract, host API (`brulion.*`), slots, seams, middleware, and sandbox limits:
  `docs/PLUGIN-KERNEL.md`, `docs/WASM-PLUGINS.md`, and `docs/EXTENSIONS.md`.

### Macros

`{{ext:<extension>/<macro> arguments}}` anywhere in a note's text shows what an extension's macro
computes (`brulion.macro`, docs/EXTENSIONS.md "Macros"); the file keeps the macro as written, and every
other app shows it as text.

```markdown
- Przysiad: {{ext:silownia/rekord Przysiad}} ({{ext:silownia/sesje Przysiad, 30}} w miesiąc)
- Czytanie: {{ext:nawyki/seria Czytanie}}
```

* **The form**: `{{`, optional blanks, `ext:` (any case), the extension's id (ASCII letters,
  digits, `-`, `_`; read in lower case: a page's title folded, "Licznik słów" → `licznik-slow`),
  `/`, the macro's name (letters of any script, digits, `-`, `_`, `.`), then `}}` — or blanks and
  the arguments up to the first `}}` of the same line; at most 2000 characters. The arguments are
  split at commas outside double quotes (`{{ext:a/b x, "y, z"}}`: `x` and `y, z`), each trimmed.
* **Not a macro**: across lines; with `{{` among its arguments (the inner one may be a macro); a
  name followed by anything but a blank or `}}`; inside a code span, fenced code, a comment or a
  formula; after a backslash (`\{{ext:a/b}}` is text). Logseq's macros (`{{query …}}`,
  `{{embed …}}`, `{{cloze …}}`, `{{renderer …}}`), a template's variables (`{{date}}`,
  `{{silownia/plan}}`) and Obsidian's Templater (`<% … %>`) are none: they stay text.
* **What the text shows**: the macro's value, pieces of plain text, bold text, links to pages and
  code, escaped as any text of a note; "…" while it is computed; a chip naming it when its
  extension waits for approval on this device (`🔒 silownia/rekord · run?`), is off, unknown or
  failed — a click on it offers what can be done. The index reads a macro's arguments as text: a
  `[[link]]` or a `#tag` there links and tags the note.
* **Elsewhere in the app**: the Tasks view, the linked references, query results and database
  views show the value as the editor does (for the note the macro is in).
* **Exports**: HTML, PDF, DOCX and Pandoc, and the HTML of copied blocks, show the value the app
  computed; Markdown, Obsidian, Logseq and the data exports and the copied Markdown keep the macro.

### View blocks

A fenced block with the language `view` draws an extension's view in the page (docs/EXTENSIONS.md
"View blocks and panels"): its first line names it, `<extension>/<view>` (`view:` may come
before), the following lines are its params, `key: value` (a key of letters, digits, `-`, `_`; the
value as written, trimmed; the last of a key wins); blank lines and lines starting with `#` or `//`
are skipped. The view also gets the page's `page`, `path` and `date` unless the block sets them.
Every other app shows the block as code.

````markdown
- Dzisiejszy trening:
  ```view
  silownia/today
  ```
- ```view
  nawyki/month
  month: 2026-11
  ```
````

### Theme pages

A page tagged `motyw` or `theme` at page level is a **theme**: its ```` ```theme ```` blocks
declare tokens of the app's look — the tokens of `brulion.app.theme` (docs/EXTENSIONS.md "Theme"), as
data: nothing on the page runs. Settings → Appearance → Themes lists the notebook's theme pages and
applies the one picked, in the light and the dark mode, over the appearance settings (docs/UI.md
"Look & feel"); the choice is the notebook's (`themePage` in `.brulion/config.json`, §1), so every
device that follows the notebook shows it, unless a device keeps its own. A theme travels as the
page's file: copy it into another notebook (or send it) and it is there. Every other app shows the
block as code.

````markdown
---
tags: [motyw]
opis: Papier za dnia, morska zieleń zawsze.
---
```theme
// akcent w obu trybach
accent: #1f8a80
radius: 9
space: 5
fontUi: Inter
jasny:
  bg: #f4ecd8
  fg: #3b2f20
dark:
  bg: #14110c
```
````

* **The lines**: `token: value` — blanks around the colon allowed, the value may be quoted (`"…"`
  or `'…'`), ` // …` after it is a comment; `light:` or `dark:` (Polish `jasny:`, `ciemny:`) alone
  start that mode's tokens: the lines after it indented deeper than it, up to the first line that
  is not; blank lines and lines starting with `//` or `#` are skipped. A token named outside a mode
  is for both modes; a mode's own wins in that mode. Of a token set twice in one mode the last
  wins; several blocks on a page add up in order.
* **Tokens** (any letter case: `BG` is `bg`): the colours of `brulion.app.theme` — `"#rgb"`, `"#rrggbb"`
  or `"#aarrggbb"` (alpha first) —, the radii `radiusXs` … `radiusXl` and `focusRingWidth`, the
  spacing unit `space` (3 … 6 px, 4 by default: every gap of the app is a multiple of it), each a
  number in its range (`9` or `9px`), and the fonts `fontUi`, `fontSans`, `fontSerif`, `fontMono`
  (a family installed on the device; empty: the app's own). `accent` brings its readable shades
  (`accentText`, `accentSolid` …) unless they are set too.
* **What is ignored**: a line that is no `token: value`, an unknown token (the nearest name is
  suggested), a value of the wrong kind or out of its range, a font this device does not have, a
  mode inside a mode, more than 200 tokens. The rest of the theme applies; the page shows a muted
  chip at its bottom with the number of ignored lines, the first one's reason and a button to its
  line. A page with the tag but no block applies nothing; a `#motyw` inside a block makes no page a
  theme.
* **Fences**: as for extension pages above — after the frontmatter, also in a list item,
  ```` ```{theme} ```` and ```` ```.theme ````, none inside another fence; a block without its closing fence
  runs to the end of the page.

## 14. Conversations with AI

The AI chat (docs/UI.md "AI chat") keeps each conversation with the AI as a page in the folder `AI/`
(the same name in every language), named after its first question:
`AI/2026-11-15 Co mam jutro do zrobienia.md` — the day it began and the question's first words (at
most 60 characters, cut at a word; links, code and what a file name cannot hold left out;
"Rozmowa" / "Conversation" when nothing is left, " 2" and on for a name in use). The day's journal
gets one line that links to it, `- 🤖 [[AI/2026-11-15 Co mam jutro do zrobienia]]`. The page is an
ordinary outline — any app reads it, it syncs, it can be edited, and the chat goes on from what it
says:

```markdown
---
zadania: ignoruj
---
- 🧑 Co mam jutro do zrobienia? ([[Dom]])
  czas:: 2026-11-15 09:12
- 🤖 Jutro masz trzy zadania:
  czas:: 2026-11-15 09:12

  - zapłacić czynsz — [[Dom]]
  - oddać raport — [[Praca]]

  ✏️ Zmienione: [[Dom]]
- 🧑 Co to za roślina?
  czas:: 2026-11-16 18:40
  ![[Pasted image 20261116184012.png]]
```

* **A message** is a top-level list item (`- `, `* ` or `+ ` at the start of a line) whose text
  starts with 🧑 (the user's) or 🤖 (the AI's) and a space or the line's end, and every line after it
  up to the next one: its text is the rest of its first line, then the lines under it without the
  indentation they share (two spaces as Brulion writes them, a tab in a Logseq outline). Blank
  lines and fenced code inside stay; a `- 🧑` inside fenced code, in the frontmatter or indented is
  no message. A message that begins with a list, a heading, a table, a quote or code has its marker
  alone on its first line and all of it under it.
* **Its time**: a block property right under its first line (§4 "Block properties"),
  `czas:: 2026-11-15 09:12` (`time::` in an English notebook; a page goes on with the key it has) —
  the day and the minute it was written, local wall-clock time (as reminders, never through UTC).
  It is no part of the message's text: the model does not get it, the chat shows it under the
  message. A page without it — written before times were kept, or by hand — reads as before: its
  messages have no time; a key with no valid date and time (`czas:: wczoraj`, `2026-02-30`), one not
  right under the first line, or at the line's start is text of the message.
* **Pictures** sent with a message are embeds of attachments of the notebook in it,
  `![[Pasted image 20261116184012.png]]` (or `![](assets/foto.png)`; png, jpg, jpeg, gif, webp, bmp —
  not an address on the internet, not inside code), on lines of their own under its text; any app
  shows them. The model gets the pictures of the conversation's newest messages as pictures (at most
  8; older ones stay embeds in the text, which the assistant may look at with its tool), not the
  embeds' text; a model that does not see gets them as text.
* What comes before the first message (the frontmatter, a title, a line of text) belongs to no
  message; another top-level line between messages — one typed into the page — belongs to the
  message before it.
* **The page it is about**: a link in parentheses at the end of the first message's first line,
  `([[Dom]])` — its text goes to the AI with every turn.
* **Who answers**: the frontmatter's `partner:` — an extension and its chat command,
  `partner: pirat/rozmowa` (`pirat` alone: its first chat command; docs/EXTENSIONS.md "Chat
  partners"); `partner: acp:claude` an AI agent set up on the device (docs/UI.md "AI agents
  (ACP)"); without it the built-in AI assistant. The chat writes it when another partner is
  chosen and takes it out for the assistant.
* **A thread of Code mode** (docs/CODE.md "Threads"): `project:` — the id of a project of the device
  that runs its turns (`sklep`); `worktree:` — the absolute folder of a git worktree of its own, with
  `branch:` its branch (none: the project's folder); `pr:` — the pull request it was started on
  (`#123`, told to its agent); `checkpoint:` — the id of the git checkpoint taken before its newest
  turn, written by whichever device ran it (docs/CODE.md "Where a thread's checkpoints live"). All
  plain text values; another app shows them as page properties, and a conversation without
  `project:` is the notebook's.
* **Answers reported or hidden** (docs/UI.md "AI chat": Report response): the frontmatter lists them
  by number — the page's messages counted from 1, the user's too —, `zgłoszone: [2]` and `ukryte:
  [4, 6]` (`reported:` / `hidden:` in an English notebook). Either key is read in any case and in
  either language, its list also as `2, 4` or a block list of `- 2` lines; a word, `0`, `-3`, `2.5`
  or a number with no message counts for nothing, and a number in both lists is reported. The chat
  shows such an answer folded. It writes a list as a flow list in order, a new key in the page's
  language (its time's key, its `zadania:` / `tasks:`, else the notebook's) at the frontmatter's
  end, and takes a key out with its last number (a frontmatter made for it stays); the rest byte
  for byte. Another app, and an older Brulion, reads them as page properties and shows every
  message; the model gets a marked answer with the conversation as any other. Messages are
  appended, so a number stays its message's — one deleted by hand above a marked one moves the mark
  to the next; "Edit from here" and "Fork from here" (below) take out the marks of the messages
  they leave out.
* **A fork**: the frontmatter's `fork: "[[AI/2026-11-15 Co mam jutro do zrobienia]]"` — the
  conversation it was forked from ("Fork from here" on a message: docs/UI.md "AI chat"). The fork
  is a copy of that page up to the message chosen (its frontmatter but `parent:`, the list's marks and a side chat's
  `side:` / `side-from:`, `partner:`, times and pictures as they were) and goes on by itself; its view links back to
  the source.
* **Where it came from**: a conversation an AI agent started from another one — a task for another
  partner, docs/UI.md "Agents delegate" — names it in its frontmatter as a link,
  `parent: "[[AI/2026-11-22 Plan wyjazdu]]"` (the same key in every language, like `partner:`;
  quoted, as YAML needs a link to be; an alias, heading or block part is left out when read). A
  rename of that conversation rewrites the link, as any; the chat lists the sub-conversations under
  it. A conversation deeper than three such levels starts no more.
* **A side chat** (`/btw`, docs/UI.md "AI chat"): a question asked beside a conversation without adding it to
  it, a page of its own in `AI/` named after the question (no journal line) — a copy of that conversation as it
  was (as a fork of its last message: its frontmatter but `parent:`, `fork:` and the list's marks), the
  question after it, the answers after that. Its frontmatter names the conversation,
  `side: "[[AI/2026-11-15 Plan wyjazdu]]"`, and where its own messages begin, `side-from: 3` (the page's
  messages counted from 1, as the marks count them) — both keys the same in every language, read in any
  letter case, quoted or not (`side-from:` without `side:` means nothing):

  ```markdown
  ---
  zadania: ignoruj
  side: "[[AI/2026-11-15 Plan wyjazdu]]"
  side-from: 3
  ---
  - 🧑 Plan wyjazdu ([[Zakopane]])
    czas:: 2026-11-15 09:12
  - 🤖 Pociąg o 7:15.
    czas:: 2026-11-15 09:13
  - 🧑 Ile kosztuje bilet ulgowy?
    czas:: 2026-11-16 08:05
  ```

  The model gets the whole page (the copy is what it knows), the chat shows only its own messages, in a pane
  of the conversation's view, and never lists it among the conversations — unless the conversation it names is
  no page of the notebook any more: then it is a conversation as any. A rename of the conversation rewrites
  the link; deleted from the chat, its side chats go to the trash with it. Another app reads the keys as page
  properties and the page as a conversation.
* **A wake message**: a sub-conversation an AI agent started with "wake" (docs/UI.md "Agents delegate")
  tells the conversation it came from when its turn ends — the chat appends a user's message there that
  starts with `↩ ` and links to it, then its answer quoted, the reason it failed, or the question it waits on
  (`↩ Podrozmowa [[AI/…]] odpowiedziała:` / `nie powiodła się:` / `czeka na odpowiedź użytkownika w
  aplikacji:` / `została zatrzymana przez użytkownika.`; `↩ Sub-conversation [[AI/…]] answered:` / `failed:`
  / `waits for the user's answer in the app:` / `was stopped by the user.` in an English notebook), at most
  4 000 characters of it ("(Ucięte po 4000 z 9999 znaków: całość jest w [[AI/…]].)"), and, when it waits for
  the user instead of waking the conversation (too many wakes in an hour, an archived conversation), a last
  line saying why:

  ```markdown
  - 🧑 ↩ Podrozmowa [[AI/2026-11-22 Druga opinia]] odpowiedziała:
    czas:: 2026-11-22 10:15

    > Plan ma sens, ale pociąg o 7:15 jest pełny w soboty.
  ```

  It is an ordinary message of the user's side, plain Markdown (the model reads it as it is; the link follows a
  rename): a message whose first line starts with "↩" and a space and whose first link on that line names a
  page in `AI/` is read as one (`chat::wakeSource`) — the chat shows "From a sub-conversation" above it.
* **Pinned, archived**: the frontmatter's `przypięta: tak` (`pinned: true`) puts the conversation
  among the pinned on top of the chat's list, `zarchiwizowana: tak` (`archived: true`) out of it
  into its folded "Archived" (docs/UI.md "AI chat"). Either language's key is read, in any letter
  case, at a line's start (not indented), with `true` / `yes` / `tak` / `1` / `on` (quoted or not)
  — anything else is no mark, the last line of a key says it; a page that says so by itself is
  harmless: they only sort. The list's menu writes them (`chat::setMark`): in the page's language
  (its times' key, else its frontmatter's word for the tasks), else the notebook's, in place of
  the mark's line where there is one (another one goes), else at the frontmatter's end (with its
  first line's line ending), else in a frontmatter made for it; taken out, every line of it goes.
  The rest byte for byte.
* **Written by the chat**: the frontmatter `zadania: ignoruj` (`tasks: ignore` in an English
  notebook: the checkboxes of answers stay out of the task lists, §5 "Ignoring a page's tasks"),
  messages appended at the end of the page with their time (its line ending kept, everything
  before byte for byte), the AI's answer as the model wrote it. A reminder in a message
  (`⏰ 2026-11-16 09:00`, `⏰! …`, `(@…)`) is written inside a code span — `` `⏰ 2026-11-16 09:00` ``
  — so a conversation never rings; fenced code is left as it is, and code left open at the end of
  an answer is closed.
* The model gets the conversation as its messages: the user's and the AI's turns, messages of one
  side in a row joined, the AI's lines before the user's first left out. A conversation too long for
  the model (a small one on the device holds some 16 000 characters of it, a picture counting
  3 000) goes from a later turn on: whole turns — a user's message and the answers after it — from
  the oldest left out, the latest always sent; the chat says so above the first message the model
  gets.
* Pure functions: `rust/crates/brulion-chat/` (`parse`, `append_message`, `format_message`,
  `new_conversation`, `set_partner`, `set_frontmatter_value`, `set_mark`, `set_flag`, `flag_key`,
  `pictures_in`, `with_pictures`, `without_pictures`, `page_title`, `split_title`, `journal_entry`,
  `history`, `first_sent`, `preview`, `truncated`, `forked`, `side_chat`, `wake_message`,
  `wake_source`, `prompts`, `quoted`).

## 15. Flashcards

Cards for spaced repetition, written in notes as the Obsidian **Spaced Repetition** plugin
(st3v3nmw/obsidian-spaced-repetition, read at 1.15.4) and **Logseq** write them, read and reviewed by
the built-in WebAssembly plugin `plugins/fiszki/` (compiled into
`rust/crates/brulion-wasm-plugins/builtin/fiszki.wasm`, with pure-Blood equivalent in
`blood/wasm-plugins/fiszki/`; `docs/EXTENSIONS.md`; on by default). The text of a card is never changed by a review: its state goes into
a comment or properties next to it, in those apps' own formats, so the plugin and Logseq go on
from where Brulion left — and the other way round. The plugin's **whole-note reviews** (notes
tagged `#review`, their state in the frontmatter) are read the same way ("Notes to review").

### Which notes, which decks

* **A deck note** has one of the **flashcard tags** — `#flashcards` and `#fiszki` (Settings →
  Extensions → Flashcards: "Tags of decks"), or a tag under one, `#flashcards/hiszpański` — anywhere:
  the frontmatter's `tags`, a `tags::` line, a block (the `type:pages tag:…` query of §10, sub-tags
  included). Tags compare in any letter case (the plugin's are case-sensitive). Only in a deck note
  are its lines cards: `key:: value` elsewhere is never one.
* **A card's deck** is the plugin's: a flashcard tag at the start of the card's text is its own
  (`#flashcards/liczby uno::jeden`, the tag left out of the question); else every flashcard tag of
  the last line above the card that holds such tags outside any card (`#flashcards/czasowniki` on a
  line of its own); else the frontmatter's; else the note's first. A deck's cards include its
  sub-decks'. A Logseq card's decks are `card` and the other tags of its block.
* Decks are also listed **by page** and **by folder** (the folder's sub-folders included).
* With **folders as decks** (below) a card's deck is its note's folder instead.

### Card formats (deck notes)

The plugin's parser: a **paragraph** is a run of lines up to a blank line; a fenced code block
(```` ``` ```` or `~~~` at the line's start) is skipped whole; a line starting with `<!--` (not
`<!--SR:`) is skipped to its `-->`; the frontmatter is none of them.

| Written | Cards |
|---|---|
| `Stolica Peru::Lima` | one: the question before the first `::`, the answer after it (a single-line card is its line alone: lines above it in its paragraph are no part of it) |
| `żółw:::turtle` | two, both ways (`:::` looked for first: `a::b:::c` is `a::b` both ways with `c`) |
| `Jaka rzeka płynie przez Kraków?` / `?` / `Wisła` | one: the paragraph's lines before a line that is `?` alone (trimmed) are the question, the lines after it up to a blank line the answer |
| … / `??` / … | two, both ways |
| `Najwyższe są ==Rysy== w ==Tatrach==.` | one per deletion (`==…==`), the paragraph as its text: the asked deletion shown as `[…]`, the others as their words |
| `==1;;Kopernik;;astronom== … ==2;;Toruń==` | numbered deletions: one card per number, the deletions of one number asked together; `;;hint` shows instead of `[…]` |
| `{{c1::żółw::zwierzę}}`, `{{1::żółw}}` | Anki's numbered clozes (the plugin reads them with the pattern `{{c[123::]answer[::hint]}}` added to its settings); their `::` is no card separator |
| `![[Serce.png]]` / `%%occlusion 1 10 10 20 10;;Aorta%%` | a picture occlusion card: one card per group of masks over the picture (below, "Picture occlusion cards") |

* `::` counts where its first occurrence is not in inline code (the plugin's test: an odd number of
  backticks before it and after it). A list item, a quote or a task is a card as any line
  (`- dom::house`: the marker is left out of the question shown).
* **A property line is no card** (unlike the plugin): a line `key:: value` with a one-word key that
  is not a list item — `Stolica:: Warszawa`, `id:: 64a1`, `tags:: fiszki` — is a property as Brulion
  and Logseq read it, and it ends a paragraph like a blank line. `Stolica :: Warszawa` and
  `- Stolica:: Warszawa` are cards.
* A paragraph that numbers some deletions asks only those: `==plain==` deletions then stay text
  (the plugin's rule). A card with an empty question, an unclosed `==`, a `?` line without a question
  above it are no cards.
* Shown: the question and the answer as Markdown, without the scheduling comment, a block id at the
  end (`^abc123`) and the flashcard tags; a breadcrumb of the page and the headings above the card.

### Settings of the cards

The plugin's settings (st3v3nmw/obsidian-spaced-repetition 1.15.4, its `parser.ts`,
`note-question-parser.ts` and `topic-path.ts`; its defaults), kept per **notebook** in
`.brulion/config.json` (§1 "`flashcards`") — Settings → Extensions → Flashcards, `brulion-cli
info` — and given to the extension by the app and by `brulion-cli card …` (the options of a
command still win). The device's setting for the tags remains the fallback of a notebook that sets
none; new cards a day and the desired retention stay device settings (a way of studying, not a
property of the notes).

| Setting (config key) | Default | Means |
|---|---|---|
| Single-line separators (`singleLineSeparator`, `singleLineReversedSeparator`) | `::` · `:::` | a line with the first one is a card (question before, answer after), with the second both ways. Both are looked for as the plugin does: the longer first (`<=>` before `=>`; the basic one first when they are as long), the first occurrence of one decides and counts only outside inline code, `a::b:::c` with the defaults is `a::b` both ways |
| Multi-line separators (`multilineSeparator`, `multilineReversedSeparator`) | `?` · `??` | a line that is only this text (spaces around it ignored) splits a card of several lines into the question above and the answer below, the second both ways |
| End of a multi-line card (`multilineEndMarker`) | none | a line that is only this text ends a multi-line or a cloze card, which then **goes on through blank lines** (a blank line ends a card without one): `Pytanie` / `?` / `Odpowiedź` / (blank) / `ciąg dalszy` / `---`. The marker is no part of the card, nor are the blank lines before it; the card's state goes to its last line of text. A card still open at the end of the note ends there; a blank line outside a card, as ever, only separates paragraphs |
| Cloze kinds (`clozeHighlights`, `clozeBold`, `clozeCurly`) | on · off · off | which text makes a line a cloze: `==answer==`, `**answer**` and `{{answer}}`, each also numbered with a hint, `==1;;answer;;hint==` (the same for the other two). Anki's `{{c1::answer::hint}}` always do. Code spans, an unclosed or empty one are text; `{{cloze …}}` (Logseq's) and Anki's are no curly cloze. Numbered and not numbered ones follow one rule (a paragraph that numbers some asks only those) |
| Folders as decks (`foldersAsDecks`) | off | as the plugin's "Convert folders to decks and subdecks": **every** note in a folder (not the notebook's root) is read for cards — tagged or not — and each of its cards is in the deck of the note's folder, `Nauka/Hiszpański` → `#nauka/hiszpański` (lower case, as tags; its sub-folders are sub-decks), **whatever its tags say** (the plugin's rule: the folder replaces the tags, a tag at the start of a card is only left out of its text). A note outside any folder keeps its tags' decks (unlike the plugin, which would give it none). The decks "by tag" are then the folders, drawn without a `#`; the review log's pages (`Fiszki/Powtórki …`, `Flashcards/Reviews …`) are no cards |
| Clozes as inputs (`clozesAsInputs`) | off | the plugin's `convertClozePatternsToInputs`: a cloze card asks for its hidden words in a field before its answer is shown, and says whether they were right (as Settings → Flashcards "Type the answer" does for every card on this device) |
| Cloze patterns (`clozePatterns`) | none | the plugin's `clozePatterns` of one's own, each the text before `[123;;]answer[;;hint]` and the text after (`<<[123;;]answer[;;hint]>>`: `<<answer>>`, `<<1;;answer;;hint>>`), on top of the three kinds above; one without `answer`, or with nothing before or after it, is none (a text: one a line) |
| Tags to ignore (`tagsToIgnore`) | none | the plugin's `flashcardTagsToIgnore`: a note with one of them (in its frontmatter or its text) or a tag under one gives no cards, whatever its deck tags |
| Tags of notes not to review (`noteTagsToIgnore`) | none | the plugin's `noteTagsToIgnore`: a note to review with one of them is left out of the notes' reviews |
| Folders to ignore (`foldersToIgnore`) | none | the plugin's `noteFoldersToIgnore`: a path starting with one, or matching it as a glob (`**` any text, `*` any text within a folder, `?` one character), gives no cards and is not reviewed (a text: separated by commas) |
| Notes in random order (`openRandomNote`) | off | the plugin's `openRandomNote`: the next note to review is drawn from the due ones (then the new ones) — the same one however often the view is drawn, by the day and the session's steps — instead of the earliest first. (Its `autoNextNote` is how Brulion's notes' review always goes: a graded note gives way to the next.) |
| Tags of notes to review (`reviewTags`) | `review` | the notes with one of them are reviewed as a whole (below, "Notes to review"); the plugin's "Note review tags" |
| Base ease of notes (`baseEase`) | 250 | a new note's ease, a whole number 130–1000 (below, "Notes to review": Scheduling) |
| Easy bonus (`easyBonus`) | 1.3 | Easy's extra factor of a note's interval, 1–5 |
| Interval after Hard (`lapsesIntervalChange`) | 0.5 | Hard's factor of a note's interval, 0.1–1 |
| Longest interval of notes (`maxNoteInterval`) | 36525 | days, a whole number 1–36525 |
| Load balancing of notes (`loadBalance`) | on | a note's next review moves to the quietest day near it (and its interval keeps no decimal) |

A property line (`key:: value`) is no card whatever the separators are.

**Clozes in the editor.** In a deck note (or a block carrying a flashcard tag) the editor draws each
cloze the card parser would read on that line as a blank to fill: the answer (its Markdown drawn) on
a sunken well over a dashed coral rule, its number before it as a small coral `c2` and its hint after
it muted in brackets, `[Wawel]` — as the card's front will show it. Anki's `{{c1::answer::hint}}`
(also `{{1::…}}`, `{{C12::…}}`) always is one; `==answer==`, `**answer**` and `{{answer}}` are when
the notebook's cloze kinds above make them clozes (the defaults: highlights yes, bold and curly no),
each also numbered with a hint (`==1;;Wisła;;rzeka==`, `{{2;;Kraków;;Wawel}}`). Elsewhere the same
text stays what it is: bold prose bold, a highlight a highlight, `{{…}}` a macro chip (§13 "Macros").
Never a cloze: text in a code span, a cloze with an empty answer, Logseq's `{{cloze …}}`, the line of
a `question::answer` card (its bold is the question's) and a property line. The note's text is drawn
as text — a cloze's answer or hint is never HTML. The kinds come from the notebook's settings
(`flashcards.getSettings`, loaded once when a deck note is drawn; the defaults until then).

### Logseq cards

A block (list item) tagged `#card` (`#[[card]]`, any letter case; the tags ending its first line are
its decks, not words of the question) in any note: the block's own lines are the question, its
children the answer (a lone child without its bullet). `{{cloze answer}}` in the block is hidden on
the question's side — every cloze of the block at once (one card), `{{cloze answer \\ cue}}` showing
`(cue)` — and highlighted on the answer's. Its `key:: value` properties are no part of either side.
The lines of a `#card` block are never also read as cards of a deck note.

### Picture occlusion cards

A picture with parts of it hidden: each **mask** — a rectangle over the picture — hides a part,
and a card asks what is under the masks of one **group**. In a deck note, a paragraph whose first
picture line is a picture of the notebook embedded alone on its line — `![[Serce.png]]`,
`![[Serce.png|300]]`, `![serce](Obrazy/Serce.png)`, `![serce](<Obrazy/Żółw morski.png>)`, a picture
file (`png`, `jpg`, `jpeg`, `gif`, `webp`, `svg`, `bmp`, `avif`) in the notebook, never a web address
or a `data:` one — followed in its paragraph by **mask lines** is a picture occlusion card:

```markdown
#fiszki

Serce — budowa
![[Serce.png]]
%%occlusion 1 10 10 20 10;;Aorta;;tętnica%%
%%occlusion 2 50 50 10 10;;Lewa komora%%
%%occlusion 2 60 50 5 5;;Lewa komora%%
```

* **A mask line** is `%%occlusion <group> <x> <y> <width> <height>[;;<label>[;;<hint>]]%%` alone on its
  line (spaces around it; a scheduling comment may follow it): the group a whole number 1–100, the
  four numbers **per cent** of the picture's width and height (0–100, a dot and up to two decimals:
  `12.5`; a rectangle past the picture's edge is cut at it), the label the answer (plain text) and
  the hint shown on the hidden mask. It is an Obsidian comment (`%%…%%`), so Obsidian, the Spaced
  Repetition plugin and any Markdown viewer show the picture alone. A line that is not one exactly
  (a group 0, a fifth number missing, `1,5`, a list marker before it, text after it) is a line of
  text.
* **The cards**: one per group, the groups in ascending order (the scheduling comment's segments in
  that order, as a cloze's deletions); the question is the picture with the group's masks opaque (its
  hint on them, else `?`) and the other groups' masks outlined only ("hide one, guess one"), the
  answer the same masks open with their labels (the labels of the group joined by `, `). The
  paragraph's other lines are the caption above the picture (a flashcard tag at its start is the
  card's deck, as for any card). A picture without masks, masks without a picture before them: no
  card. In the Flashcards view a card's id is its note, its picture and its group — not the masks'
  places, so moving a mask keeps its card's statistics (its state is in the comment either way).
* **The state** is the plugin's scheduling comment at the end of the paragraph's last line (§15 "The
  state, next to each card"): `%%occlusion 2 60 50 5 5;;Lewa komora%% <!--SR:!2000-01-01,1,250!fsrs,…-->`.
* **Drawn masks are written back** (the Flashcards view's editor, `flashcards.saveOcclusion`; the
  plugin's command `occlusion`): the picture's mask lines are replaced by the new ones where the first
  one was (else after the picture), a mask that equals the one in its place keeping its line as
  written (`10.50` stays), the scheduling comment moving to the new last mask line (and going with the
  last mask); every other byte of the note — its other lines, CRLF line endings, a BOM, a missing last
  line break — stays. A label or a hint is kept on one line, `;;` and `%%` in it written as `;` and
  `%`. The picture must still be on the line it was read from, else nothing is written ("The picture is
  no longer on that line of the note").
* **Safe**: the masks are numbers and the labels text; the picture is drawn as a picture
  (`<img>`, an SVG's scripts never run), nothing of the note is HTML.

### Notes to review

The plugin's note reviews (its `note-scheduling.ts`, `srs-algorithm-osr.ts`, `note-file.ts`; read at
1.15.4): a note tagged with a **review tag** — `#review`, the notebook's setting `reviewTags`
(Settings → Extensions → Flashcards: "Tags of notes to review"; a tag under one counts, in any letter
case) — anywhere in the note (the frontmatter's `tags`, a `tags::` line, a block) is reviewed as a
whole: read, then graded **Hard**, **Good** or **Easy**. Its state is three frontmatter keys, the
plugin's own:

```markdown
---
tags: [review]
sr-due: 2026-11-23
sr-interval: 3
sr-ease: 250
---
```

* **Read**: a state needs all three keys: `sr-due` a day — `YYYY-MM-DD`, also the plugin's other formats
  `DD-MM-YYYY` and `Mon Nov 23 2026`, a quote or a comment after it ignored —, `sr-interval` and
  `sr-ease` numbers that are not 0 (a unit after a number is ignored, as JavaScript's `parseFloat`
  does). Anything else — a key missing, a date that is none (`jutro`, `2026-02-30`), `0` — makes the
  note **new**, as the plugin's own test (`!(srInterval && srEase && srDue)`) does; the next review writes a
  state over it.
* **The queue**: the notes due today or earlier, the earliest day first, a day's notes by their
  **PageRank** (below), highest first, then the new notes the same way — ties by path, as the plugin's
  `NoteReviewDeck.sortNotes` (which leaves ties in the vault's order); a note graded is due later and
  leaves it. There is no daily limit for notes. The review log (`Fiszki/Powtórki …`) is not written
  for them.
* **The notes' link graph** (the plugin's `OsrNoteGraph`): every note of the notebook — outside the
  folders to ignore and the review log's pages, at most 5000 — is read for its links to other notes:
  wiki links and embeds (`[[Łódź]]`, `[[Łódź|miasto]]`, `![[Kraków#Wawel]]`, `[[Gdańsk^blok]]`: the
  part before `|`, `#`, `^`) and Markdown links to a `.md` note (`[tu](Notatki/Żółw%20morski.md)`,
  URL-decoded), each counted as often as written, outside code fences and inline code; a link
  resolves as the app resolves it, one to a missing note or an attachment counts not. Its **PageRank**
  is `pagerank.js`'s, as the plugin calls it (damping 0.85, stop at a change of 10⁻⁶): an edge's weight
  is its links over its note's outgoing links, a note linking nowhere spreads its rank over every
  note. Computed in path order, so two devices rank alike; built only for the notes' review (not for
  the counts) and kept until the notebook changes.
* **Scheduling** (`osrSchedule`, ported with its tests; defaults of the plugin: base ease 250, easy
  bonus 1.3, hard factor 0.5, at most 36525 days, load balancing on; the extension takes them as the
  options `baseEase`, `easyBonus`, `lapsesIntervalChange`, `maxNoteInterval` and `loadBalance`, kept
  per notebook in `.brulion/config.json` "flashcards" — "Settings of the cards" above). The last
  interval and ease are the note's own — a new note starts from interval 1 and its link-weighted
  ease (below the table) —, *late* is the whole days since its due day (0 when not yet due):

  | Grade | Ease | Interval |
  |---|---|---|
  | Easy | + 20 | (interval + late) × ease / 100 × 1.3 |
  | Good | unchanged | (interval + late / 2) × ease / 100 |
  | Hard | − 20, at least 130 | at least 1: (interval + late / 4) × 0.5 |

  **A new note's ease** (`noteCalcNewSchedule`) is not simply the base ease: with *L* the links
  between the note and the notes that have an ease — those it links to and those linking to it,
  each counted as written —, *c* = min(1, ln(*L* + 0.5) / ln 64) (the plugin's "maximum link
  contribution" 1.0) and *r* a note's PageRank, it is (1 − *c*) × base + *c* × Σ(links × *r* × ease) /
  Σ(links × *r*) (just the base without such links), then averaged with the note's own ease when it
  has one, and rounded. A note's ease is its `sr-ease` when reviewed and its reviewed cards' average
  when it holds cards (both: their mean, as the plugin's `NoteEaseList`); a card's ease is the
  SM-2 one its FSRS difficulty *D* gives, 130 + (10 − *D*) / 9 × 170 — what Brulion writes to
  Logseq's `card-ease-factor`. So a note linked to notes that come easily starts easier (`[[Łatwa]]`
  ×3, Łatwa's ease 300: 0.70 × 250 + 0.30 × 300 ≈ 265). The note's own grade then changes it as below.

  An interval below a day counts as one. **Load balancing**: the interval is rounded; an interval
  of more than 7 days is moved to the least used day within 1 day of it (up to 21 days), 3 days (up
  to 180, at most 5 %) or 7 days (beyond, at most 2.5 %) — counted by the notes' due days, the note's
  own included — and an unused day is taken at once. Then the cap, then the interval is rounded to one
  decimal; the due day is today plus the interval rounded to whole days.
* **Written**: `sr-due: 2026-11-23`, `sr-interval: 3`, `sr-ease: 250` — one line each, the others of
  the note untouched byte for byte. A key that is there changes only its value (the key's spelling,
  the spaces, the quotes and a `# comment` after the value stay, the three keep their order and
  places); a missing one is added after the last of the three, else before the closing `---` (or `...`)
  of the frontmatter; a note without a frontmatter gets one at its top: `---`, the three lines, `---`.
  The line endings are the note's (CRLF stays), so is a BOM and a missing final line break. One line
  a key, so that two devices' reviews merge as line changes. A frontmatter that is never closed is
  none (`---` at the top is a rule).
* The state is for **the whole note**: a note can also be a deck (§15 "Which notes, which decks"), its
  cards and its review being independent.

### The state, next to each card

**The plugin's scheduling comment** — `<!--SR:!segment!segment…-->`, one segment per card of the
line or paragraph in their order (the two sides of `:::`, a cloze's deletions):

| Segment | Means |
|---|---|
| `fsrs,2026-11-23T08:00:00.000Z,3,3.1704,5.28,2,4,0,0,2026-11-20T08:00:00.000Z` | the plugin's FSRS card (1.14.2+, ts-fsrs's fields): due (UTC), interval (days), stability, difficulty, state (0 new, 1 learning, 2 review, 3 relearning), reps, lapses, learning step, last review (UTC, or `-`) — **what Brulion writes** |
| `2026-11-25,10,250` | an SM-2 card (the plugin's default algorithm): due (a local day), interval in days, ease × 100 (a legacy comment without `!` too). Read as FSRS memory by fsrs-rs's `memory_state_from_sm2` (the stability that gives 90 % at the interval, the difficulty that makes a Good there multiply it by the ease), reviewed on its due minus its interval |
| `2000-01-01,1,250` | a card never reviewed, keeping its place |

* **Where**: Brulion writes a new comment at the end of the card's last line, one space before it
  — before a block id that ends the line — as the plugin's "Save scheduling comment on the same
  line" does (a list stays a list, and a review changes one line: two devices' reviews merge line
  by line). A comment already there — on that line or on a line of its own after the card, the
  plugin's default — is updated in place. A card ending with a code fence gets its comment on a new
  line after it. Only the card's own segment changes; segments beyond the card's siblings go (as
  the plugin drops them); a card started over writes the placeholder, and a line whose segments are
  all placeholders loses its comment.
* The plugin set to FSRS goes on from Brulion's segments; set to SM-2, it reads an FSRS segment's
  interval and an ease from its difficulty (its own conversion). Brulion reads both.

**Logseq's properties** (a `#card` block): Brulion reads `card-last-interval`, `card-repeats`,
`card-ease-factor`, `card-next-schedule`, `card-last-reviewed` (UTC, `…Z`) and `card-fsrs` — the
plugin's FSRS fields without `fsrs,` — and writes all seven after each review, in one write and
Logseq's order (`card-fsrs` last): the interval, reps, an ease from the difficulty (1.3 … 3.0), the
next schedule, now, a score (Again 1, Hard 3, Good and Easy 5). When `card-last-reviewed` is later
than `card-fsrs`'s last review, Logseq reviewed the card since: it goes on from Logseq's interval and
ease (as an SM-2 segment), else from `card-fsrs`.

**Merging** (Nextcloud's three-way merge, Syncthing conflict copies merged in the sync center:
`sync/cardmerge.h`): a region in which both devices changed only cards' state — lines equal but for
their comment, `card-*::` lines equal but for their values — merges by itself, line by line: one
side's change taken, a card both reviewed keeping the later review — segment by segment (a cloze's
deletions reviewed on different devices both stay; an SM-2 segment's review is its due minus its
interval), Logseq's properties as a whole run (the side of the later `card-last-reviewed`). The
same new card reviewed on both devices — two comments or property runs added at one place — keeps
the later one.

### The recall fork's `tracked_files.json`

Obsidian Spaced Repetition's **recall fork** (open-spaced-repetition/obsidian-spaced-repetition-recall)
can keep its state in a file instead of the notes: `tracked_files.json`. Brulion reads it and
updates it, so a notebook reviewed in Obsidian with that fork and in Brulion goes on from either.

* **Where**: as the fork's `getStorePath` says — its `data.json` (`.obsidian/plugins/obsidian-spaced-repetition-recall/data.json`,
  then `.obsidian/plugins/obsidian-spaced-repetition/data.json`), `settings.dataLocation`: "In Vault
  Folder" → `tracked_files.json` at the notebook's root; "In the folder specified below" →
  `customFolder` (a `.json` path as it is, else `<folder>/tracked_files.json`; a path with `..` is
  none); else (in the plugin's folder, the fork's default "Save On Note File" too) the plugin's
  folder's `tracked_files.json`. The first of those that is the fork's store is read; then
  `tracked_files.json` at the root. A file that is no JSON, or no object with the arrays `items` and
  `trackedFiles`, is none (the cards then are as their notes say; nothing is written to it).
* **A card's entry**: the `trackedFiles` entry whose `path` is the note's path (exactly, letter case
  and diacritics as written), then in its `cardItems` the one with the card's block id (`blockID`),
  else whose `cardTextHash` holds the card's text hash — the fork's `BlockUtils.getTxtHash`: cyrb53 of
  the card's lines without `<!--SR:…-->` and trailing white space, its first 6 hex digits —, else
  whose `lineNo` is the card's first line (0-based). Its `itemIds` are the card's sides in order (a
  `:::` card's two, a cloze's deletions, an occlusion card's groups); each names an `items` entry by
  its `ID`.
* **Read**: an item whose `data` has `state` is FSRS (ts-fsrs's card: `stability`, `difficulty`,
  `state` — 0 new —, `reps`, `scheduledDays` and the dates `dueAt`, `lastReviewAt`; its earlier
  spelling `scheduled_days`, `due`, `last_review` too; else `nextReview`, ms since 1970 UTC); another
  is SM-2 (`ease` — 2.5 or 250 —, `lastInterval` in days, `iteration`) read as FSRS memory as an SM-2
  comment is. The state taken is the latest of the app's, the note's comment and the store's (by the
  day of the last review).
* **Written** after a review in the Flashcards view (`flashcards.review`) of a card the store
  tracks: only the values of the item's own keys that are there change — `nextReview` (the due time in ms),
  `timesReviewed` + 1, `timesCorrect` + 1 and `errorStreak` 0 (Again: `errorStreak` + 1), and in
  `data` `stability`, `difficulty`, `state` (2, or 1 / 3 after Again), `reps` + 1, `lapses` + 1 after
  Again on a review card, `scheduledDays` / `scheduled_days`, `elapsedDays` / `elapsed_days`,
  `learningStep` / `learning_steps` 0, `dueAt` / `due`, `lastReviewAt` / `last_review` (JavaScript's
  `toISOString`, UTC) and `scheduleStatus`; an SM-2 item's `lastInterval`, `iteration` + 1 and `ease`
  (in its own scale). The file is not written anew: those values' bytes are replaced and every other
  byte — unknown keys and entries, their order, number spellings (`1.50`), escapes (`\u017c`), the
  indentation — stays. It is written through a temporary file replaced at once. A card the fork does
  not track gets no entry (the fork adds its own when it next sees the card).
* **The built-in plugin** (`brulion-cli card …`) reads notes only: it is given the file's text as the
  option `trackedFiles`, schedules with it the same way, and `card grade` gives the updated text back
  as `trackedFiles`.

### Scheduling (FSRS-6)

FSRS-6 with its published default parameters (21 weights; py-fsrs 6.3.3's scheduler, ported and
tested against py-fsrs's, ts-fsrs's and fsrs-rs's vectors) — or the notebook's own, fitted to its
review log (below, "Fitting the parameters"): grades **Again, Hard, Good, Easy**;
learning steps 1 and 10 minutes, a relearning step of 10 minutes; the desired retention 90 %
(Settings: 80–95 %); intervals of at least a day, at most 36 500, rounded half to even; a review on
the same day by FSRS-6's short-term formula. The **fuzz** (intervals from 2,5 days on, ±5–15 %)
is drawn from FNV-1a and Mulberry32 seeded with the card's id and its review count, so two devices
schedule a review alike. Time is local wall-clock time to the minute; due dates of review cards
count by day.

A session asks: learning cards whose step is over, review cards due today (most overdue first),
then new cards in their notes' order up to the day's limit (Settings: 20; the new cards started
today counted from the log, both devices'), and, when nothing else is left, a learning card due
within 20 minutes. "Study ahead" adds the reviews of the next days, "more new cards" ten beyond the
limit.

### The review log

Every grade is a line of a page per month, `Fiszki/Powtórki 2026-11` (`Flashcards/Reviews 2026-11`
in an English notebook), appended at its end (two devices' lines merge as additions):

```markdown
- 2026-11-20 18:30 dobrze · nowa · Stolica Peru <!--3fa2b1c0-->
- 2026-11-20 18:31 again · review · żółw <!--9d04e7aa-->
```

The date and time, the grade (`znowu`, `trudne`, `dobrze`, `łatwe` or `again`, `hard`, `good`,
`easy`), the card's state before it (`nowa`, `nauka`, `powtórka`, `ponowna` / `new`, `learning`,
`review`, `relearning`), its question's first 80 characters and, hidden in a comment, the card's id
(`card list`'s; a hash of its text, so it changes when the card's text does). Read for the
statistics (reviews per day, the retention of review cards over 30 days), the day's new cards and
fitting FSRS; a line that is none is skipped, and a line written before the ids (without one) names
its card by its words. The page can be deleted: only those numbers start again.

### Fitting the parameters

**Settings → Extensions → Flashcards → Fit to my reviews** (`brulion-cli card fit --save`) fits FSRS-6's 21
parameters to the notebook's own review log (`fsrsfit/fsrsfit.h`): each card's reviews, grouped by
its id, are replayed through the same FSRS-6 as the scheduler, and the parameters move to predict
the recalls (Hard, Good, Easy) and lapses (Again) of every review a day or more after the one
before better — the mean log loss of the predicted recall, minimised by Adam with exact gradients,
within fsrs-rs's bounds, with a weak pull towards where they started (a short log moves them
little). Only cards whose first line in the log is a new card's count (a card reviewed before the
log began has a state the log does not tell); reviews on the card's first day move its memory
(FSRS's short-term formula) and are not scored. At least 64 scored reviews are needed; parameters
that predict no better than those in use are not saved. Saved, they are the notebook's setting
`"flashcards": {"fsrsWeights": [21 numbers]}` in `.brulion/config.json` — synced, so every device
schedules with them —, clipped to FSRS's bounds when read, and the next fit starts from them
(`--from-defaults`: from FSRS's defaults); **Use the defaults** (an empty `fsrsWeights`) goes back.
The extension takes them as the option `fsrsWeights` (a list of 21 numbers or a text of them;
anything else, or a first stability or a decay that is not above 0, is the defaults).

### In the editor

A cloze's answer is shown highlighted without its braces, number and hint (`markdown/cloze.h`: the
renderer and the editor's syntax colours); a block that holds only HTML comments — a scheduling
comment on its own line — shows nothing, as a comment inside a line does.
