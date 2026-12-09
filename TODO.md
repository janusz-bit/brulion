# To do

A list of ideas and known gaps in two parts: **Now** — where the work goes: the move to Rust, and
nothing else (the user, 2026-12-06) — and **Later**, everything else, for after it. Within a part the
order means nothing. An item that gets done in the repository simply disappears from the list.

## Now

### The move to Rust

* **Brulion in Rust** — the whole project, incrementally, its interface ending on **Tauri v2**
  (decided 2026-12-07, superseding `atrament-rs`): the only work for now (the user, 2026-12-06).
  The decisions, the phases and what each one has done: docs/RUST.md ("Phases", "Progress"); the
  rules while it runs: CLAUDE.md "Rust while the move runs". Work from Later only when the user
  asks for it.

### Feature parity with pre-Rust Brulion (`v0.38.3` / `1014d8706`)

Audit baseline: pre-PR-#167 C++/Qt/QML state (`1014d8706` / `v0.38.3`) compared against
`origin/main` (`db65553d6`, `v0.43.0+`, audited 2026-12-09). Delete each item once implemented and
verified.

**Architectural context (unwired Rust crates):** out of 117 crates in `rust/crates/`, 30 of 32
`brulion-app-*` crates (all except `brulion-app-shell` and `brulion-app-ui`) and all 10
`atrament-*` crates are not linked by any binary (`src-tauri`, `src-wasm`, `brulion-cli`); 9 core
crates are linked by no binary (`brulion-spell`, `brulion-speech`, `brulion-writing`,
`brulion-aireport`, `brulion-codeai`, `brulion-codethreads`, `brulion-mstodo`, `brulion-appupdate`,
`brulion-uilayout`); 6 core crates are linked only by `brulion-cli` (`brulion-attachments`,
`brulion-automation`, `brulion-clipper`, `brulion-cloudimport`, `brulion-ipc`, `brulion-qsettings`).

#### Priority summary

1. Desktop reminder notifications & alarm scheduler + full *Settings → Reminders* controls.
2. Android platform parity: home-screen widgets, Share Target (`ACTION_SEND`), Quick Settings
   Tiles, Quick Add overlay, `BiometricPrompt`, `FLAG_SECURE`, SAF folder sync (`TreeFolder`), and
   background services (`BackgroundCheckJob`, `AgentService`).
3. Outliner editor regressions: drag & drop, multi-block selection, `BlockMenu`, spellcheck &
   notebook dictionary, inline rendering of rich blocks in Outline mode, interactive table editing,
   and multi-state task workflow with clickable date/reminder chips.
4. Calendar Day & Week views, CalDAV event CRUD/RSVP, and fixing hardcoded week numbers / initial
   month in `CalendarView.tsx`.
5. Background scheduled sync & backups, interactive Deletion Guard & 3-way merge, persisting
   `TasksView` "Move to tomorrow" to disk, and habit creation/editing in `HabitsView`.
6. On-device local AI (`llama.cpp` / GGUF), real neural local semantic search, AI chat streaming &
   vault tool-calling, and on-device Whisper transcription/dictation.
7. PDF viewer (renderer, thumbnails, text layer, on-page annotations), Drawing editor (PDF/image
   backdrop, stylus pressure, selection/lasso, zoom/pan), and interactive PTY terminal + remote Git
   in Code mode.
8. GUI↔CLI IPC server (`brulion-ipc` in `src-tauri`), `brulion://` deep links, global shortcuts,
   and WASM PWA (`manifest.webmanifest` + offline `sw.js`).
9. Updating stale `packaging/` manifests (Flathub, F-Droid, AUR, Homebrew, Winget, Inno Setup) from
   C++/Qt `v0.32.0` to Tauri v2.

#### 1. Editor, Outliner, and Markdown

* **[Missing] Block Drag & Drop** — restore mouse and touch drag-and-drop for blocks/subtrees in
  `web/src/shell/BlockOutliner.tsx` and `BlockItem.tsx` (currently keyboard `Alt+↑/↓` only; legacy:
  `blockmove.cpp`, `BlockEditor.qml`).
* **[Missing] Multi-block selection and bulk operations** — restore range selection (`Shift+↑/↓`,
  pointer drag, touch selection grips) and bulk copy, cut, delete, and indent/outdent (legacy:
  `streamselection.cpp`, `BlockSelectionGrip.qml`, `BlockPartSelectionBand.qml`).
* **[Missing] Block context menu (`BlockMenu`)** — restore right-click / bullet context menu
  (copy block ref `((…))`, block link `[[…#^…]]`, heading link, embed, plain text, QR for block,
  insert image/drawing/drawing-on-PDF, AI actions, table row/column operations; legacy:
  `BlockMenu.qml`).
* **[Missing] Spellcheck and per-notebook dictionary** — wire `brulion-spell` and restore
  misspelling underlines, context-menu suggestions, spellcheck language selection, and per-vault
  dictionary (legacy: `spellcheck.cpp`, `spellmarks.cpp`, `notebookdictionary.cpp`,
  `SpellCheck.kt`).
* **[Missing] In-editor AI writing assistant (`WritingDialog`)** — wire `brulion-writing` and
  restore rewrite/continue/summarize/tone-adjustment dialog with diff preview on selected text or
  block (legacy: `WritingDialog.qml`, `writingsession.cpp`).
* **[Missing] Smart input rules (`InputRules` / `SourceInputRules`)** — restore auto-closing pairs
  (brackets/quotes), typographic replacements, and context-aware exclusions in code/math blocks
  (legacy: `inputrules.cpp`, `sourceinputrules.cpp`).
* **[Regression / Simplified] Inline rich block rendering in Outline mode** — render syntax-highlighted
  code (`CodeBlockView`), block math `$$...$$` (`MathRenderer`), collapsible callouts (`CalloutCard`),
  `ImageLightbox`, `calc`, tables, `dataview`, Mermaid diagrams, charts, `base` views, and
  transclusions in place inside `BlockItem.tsx` instead of dumping them at the bottom in
  `RichPageBlocks` (`PageView.tsx:2011`) or restricting them to Reading mode; pass `onOpenImage`,
  `resolveAssetUrl`, `footnotes`, and `refLinks` to `InlineMarkdown` in `BlockItem.tsx` (legacy:
  `BlockDelegate.qml`, `BlockPart*.qml`, `EmbedView.qml`, `TransclusionView.qml`).
* **[Regression / Simplified] Interactive tables and formulas** — restore direct in-document cell
  editing, `Tab`/`Enter` cell navigation, adding/moving/deleting rows and columns, column sorting
  and filtering, L/C/R alignment, CSV export, and formula editing on existing tables (currently
  `TableBlockCard` in `RichPageBlocks.tsx` is read-only and `TableEditorModal.tsx` only inserts new
  tables; legacy: `TableBlockView.qml`).
* **[Regression / Simplified] Embedded `view` / database and `query` / `dataview` blocks** — restore
  interactive in-note Table, Kanban/Board, Gallery, Calendar, and List views with inline cell editing,
  adding cards in columns, column picker, and interactive query editing (currently static cards at
  page bottom in `RichPageBlocks.tsx`, and `BasesView.tsx` lacks inline editing and gallery/calendar
  modes; legacy: `DatabaseView.qml`, `ViewBlockView.qml`, `QueryBlockView.qml`).
* **[Regression / Simplified] Multi-state tasks, dependencies, and clickable date/reminder chips** —
  extend `EditorCommand::ToggleBlockTask` (`rust/crates/brulion-app-shell/src/editor.rs:195`) and
  `BlockItem.tsx` with the full task status menu (`TODO`, `DOING`, `DONE`, `WAITING`, `LATER`,
  `NOW`, `CANCELLED`), priority picker (`[#A/#B/#C]`), dependency dialog (`after::`), and clickable
  menus on date/reminder chips (`📅`, `⏳`, `🛫`, `⏰`, `⏰!`; legacy: `TaskStatusMenu.qml`,
  `TaskDependencyDialog.qml`, `DateChipMenu.qml`, `QuickDateMenu.qml`, `ReminderChipPills.qml`,
  `BReminderDialog.qml`).
* **[Regression / Simplified] Editor autocomplete (`EditorAutocomplete`)** — add missing inline
  triggers beyond `[[`, `#`, `/`: `((` (block refs with auto-ID creation), `{{` (extension macros),
  `@`, inline natural-language date completion after `📅 ⏳ 🛫 ⏰ ⏰!`, "Create page" option, and
  alias/heading suggestions `[[Page#Heading]]` (legacy: `suggestionmodel.h`, `SuggestionPopup.qml`).
* **[Regression / Simplified] Cross-block Vim mode** — extend Vim mode (`web/src/shell/vimHelpers.ts`,
  `BlockItem.tsx`, `PageView.tsx`) beyond a single focused block `<textarea>`: cross-block motions
  (`j`/`k`/`gg`/`G`/`dd`/`o`/`O`), multi-block Visual Line `V`, Ex command line (`:w`, `:s/…/`),
  `/`/`n`/`N` search, and `VimStatus` bar showing operator/count buffer (legacy: `vimpagebuffer.cpp`,
  `vimsourcebuffer.cpp`, `VimStatus.qml`).
* **[Regression / Simplified] Source mode highlighting and in-page `FindBar`** — add Markdown syntax
  highlighting to `editorView === 'source'` in `PageView.tsx`, and make `FindBar` (`PageView.tsx:2500`)
  highlight matches, scroll/focus active matches across Outline/Reading/Source, and support "Previous
  (`↑`)" navigation (legacy: `SourceEditor.qml`, `markdownhighlighter.cpp`, `FindBar.qml`).
* **[Regression / Simplified] Typed properties and frontmatter view** — upgrade `PropertiesModal.tsx`
  and `PageView.tsx` from plain text `key: value` inputs to typed property editors (date/time picker,
  checkbox, number, tag/link chip lists with key/value autocomplete) plus dedicated frontmatter view
  (legacy: `PropertiesPanel.qml`, `PropertyRow.qml`, `FrontmatterView.qml`).
* **[Regression / Simplified] Embedded images, PDF tiles, and media tiles** — restore interactive
  image resize handles (`picturesize.cpp`), picture frames and light backing for transparent images
  (`pictureFrames`, `lightPictureBacking`), web image viewer/menu (`WebPictureViewer.qml`), PDF page
  preview tile (`PdfEmbedTile.qml`), and rich inline audio/video embed tile with transcript and
  timestamps (`MediaEmbedTile.qml`).
* **[Regression / Simplified] Mobile keyboard toolbar (`MobileKeyboardBar`)** — add missing actions
  from `MobileEditToolbar.qml`: AI button (rewrite/summarize/continue), insert image, highlight
  (`==`), insert drawing, voice note, extension-contributed buttons, bullet list toggle, block
  selection mode, and "Next cell" for tables.

#### 2. Views and Navigation

* **[Missing] First-run onboarding wizard (`IntroView` / `OnboardingView`)** — restore 4-step wizard
  (Language → Look/Accent → Android permissions → Select/Create/Sync vault or demo vault; legacy:
  `IntroView.qml`, `OnboardingView.qml`, `demovault.cpp`).
* **[Missing] Diagnostics / Event Log view (`LogsView`)** — wire `brulion-app-diag` and restore log
  viewer with category (`sync`, `net`, `vault`, `index`, `reminders`, `io`, `app`, `system`) and
  severity filters plus log export (legacy: `LogsView.qml`, `logcontroller.cpp`, `logexport.cpp`).
* **[Missing] Interactive camera document scanner (`ScanView`)** — beyond `docscan_to_pdf` on picked
  files in `AttachmentsView.tsx`, restore camera capture, edge detection, 4-corner perspective
  correction, B&W/contrast filters, page rotation, and reordering (legacy: `ScanView.qml`,
  `scansession.cpp`, `scanimage.cpp`).
* **[Missing] Separate OS windows for notes (`ShellPageWindow`)** — restore opening a page in its own
  native window with navigation and return to main window.
* **[Missing] System tray calendar & tasks popup (`ShellTrayCalendar`)** — expand `src-tauri/src/tray.rs`
  beyond the 2 hardcoded Polish items ("Pokaż Brulion", "Zakończ") with calendar/tasks/reminders
  popup and quick add (legacy: `ShellTrayCalendar.qml`, `traypopup.cpp`).
* **[Missing] App update banner (`ShellUpdateBanner`) and global timer banner (`ShellTimerBanner`)** —
  wire `brulion-appupdate` for GitHub release checks and add pinned active timer countdown bar (e.g.,
  Gym rest timers).
* **[Missing] System-wide Quick Capture (`ShellQuickCapture`) with voice note and global hotkey** —
  expose capture outside the main window with voice recording (currently `NoteComposerModal.tsx` is
  in-app only without audio capture).
* **[Regression / Simplified] Journals (`JournalView`)** — restore "On this day / Year ago"
  (`ContentYearAgo`), day timeline plan (`ContentDayPlan`), day tasks list (`ContentDayTasks`),
  missed reminders banner (`ContentMissedBanner`), and date jump dialog (`JournalsJumpDialog`).
* **[Regression / Simplified] Calendar (`CalendarView`)** — add **Day view** (`CalendarDayPanel`) and
  **Week view** (`CalendarWeekGrid`), event create/edit/delete and RSVP dialogs
  (`CalendarEventDialog`, `CalendarAddDialog`), and fix hardcoded `weekNumber: 49 + Math.floor(i / 7)`
  and hardcoded initial month `{ year: 2026, month: 11 }` in `web/src/views/CalendarView.tsx:147,166`.
* **[Regression / Simplified] Tasks (`TasksView`)** — persist "Move to tomorrow"
  (`handleMoveToTomorrow` in `web/src/views/TasksView.tsx:258` currently mutates React state
  `postponedIds` only without calling RPC or writing to disk), and restore advanced filter bar
  (priority, tags, statuses, pages, grouping, sorting), saved task queries (`TasksQueryDialog`), and
  time/schedule dialog (`TasksTimeDialog`).
* **[Regression / Simplified] All Pages (`AllPagesView`) and Tags (`TagsView`)** — add search,
  column sorting (name/modified/links/words), orphan/encrypted filters, and bulk actions to
  `AllPagesView.tsx`; add hierarchical `#parent/child` tag tree, bulk tag rename across vault, and
  matching block previews to `TagsView.tsx`.
* **[Regression / Simplified] Flashcards, Habits, and Gym** —
  * `HabitsView.tsx`: add monthly calendar / annual heatmap, flexible schedules (N times/week,
    specific days, numeric values), and an actual create/edit habit form (`habits-empty-add-btn` at
    line 84 currently redirects to Journal).
  * `FlashcardsView.tsx`: expose FSRS parameter optimizer (`brulion-fsrsfit`), type-answer mode,
    separator/cloze settings, and retention statistics in UI.
  * Gym: restore dedicated sidebar view / parity (currently only accessible inside `ExtensionsView`
    in Tauri, unavailable in WASM).
* **[Regression / Simplified] Drawing / Ink (`DrawingBoard` and `DrawingBoardModal`)** — restore
  image/PDF page backdrop (`DrawingBackdropDialog`), real stylus pressure sensitivity and palm
  rejection (`pressure: 0.5` is hardcoded in `DrawingBoardModal.tsx:274-288`), highlighter tool,
  lasso/box selection with move/scale/rotate/group/z-order (`DrawingSelectionBar`), paper patterns
  (grid/dots/lines — `DrawingPaperDialog`), fill/dash/opacity style panel (`DrawingStylePanel`),
  zoom/pan beyond fixed 960×600, and vault saving in Canvas Sketch mode (`DrawingBoard.tsx`).
* **[Regression / Simplified] PDF Viewer (`PdfTabView`, `PdfVisualPreview`)** — replace `<iframe>`
  (and placeholder gray-line fallback card) with a real high-res page renderer, page thumbnail strip
  (`PdfThumbnails`), selectable text layer (`PdfTextLayer`), in-PDF text search, and visual on-page
  annotations/highlights (currently `AttachmentsView.tsx` only lists annotation metadata).
* **[Regression / Simplified] Code Mode, Git, and Terminal (`CodeView` + `src-tauri/src/code_mode.rs`)** —
  * **Interactive PTY terminal:** replace one-shot `sh -c` in `code_terminal_exec` with real PTY
    sessions, multiple tabs/splits, interactive TUI support, scrollback search, and shell config
    (legacy: `src/app/terminal/*`).
  * **Git:** add remote ops (`fetch`/`pull`/`push`), `git stash`, repo publish and PR create/review
    dialogs, diff base branch picker, hunk/line staging, and worktree/clone management
    (`CodeCloneDialog`, `codeworktrees.cpp`).
  * **Files & code tools:** add full-text repo search (`CodeSearchPanel`), quick file picker
    (`CodeFilePicker`), find-in-file (`CodeFileFindBar`), syntax highlighting (`codehighlighter.cpp`),
    code threads & snooze (`brulion-codethreads` unwired), project scripts editor, and "Open in IDE".
* **[Regression / Simplified] Canvas (`CanvasView`)** — add multi-object selection
  (`CanvasSelectionBar`), Undo/Redo, image export, and alignment tools.
* **[Regression / Simplified] Page covers and Search** — allow picking vault image files for page
  covers (currently gradients only in `PageView.tsx`; legacy: `ContentPageCoverDialog.qml`); add
  visual query builder and saved searches to `SearchView.tsx`.

#### 3. Settings, UI/UX, Themes, and Accessibility

`AppSettingsSnapshot` (`rust/crates/brulion-app-shell/src/protocol.rs:1677`) persists only 7 fields
compared to 100+ properties in legacy `appsettings.h`, and several `ObsidianSettingsPanels.tsx`
options live only in `localStorage`.

* **[Missing] Reminders settings section** — replace stub in `web/src/views/SettingsView.tsx:6086`
  with `remindersEnabled`, `snoozeMinutes`, `alarmRingMinutes`, `notifyMissed`,
  `backgroundCheckMinutes`, reminder/alarm sound picker with preview (`ReminderSoundSetting.qml`),
  "Send test notification", and Android notification channel shortcuts.
* **[Missing] Vault / Notebook structure settings** — expose editing of `journalsFolder`,
  `journalFileFormat`, `journalTemplate`, `weekly*`, `monthly*`, `templatesFolder`,
  `attachmentsFolder`, `newPagesFolder`, `defaultReminderTime`, `weekStartsOn`, separate
  `pageMode` vs `journalMode`, `saveObsidianSettings`, and `followsOutsideLinks`.
* **[Missing] Editor settings section** — restore `editorSourceMode`, `editorFont`, `editorFontSize`,
  `editorLineSpacing`, `editorWidth`, `taskStatusHistory`, `wordCountShown`, `typewriterScrolling`,
  `pictureFrames`, `lightPictureBacking`, `codeLineNumbers`, `webPicturesShown`,
  `propertiesExpanded`, and all spellcheck settings (`spellCheck`, `spellLanguages`,
  `spellWholePage`, `spellDictionary`).
* **[Missing] Attachment OCR, Semantic Search model, and Speech (Whisper) settings** — restore
  indexing/OCR settings for PDF/DOCX/PPTX/ODT/EPUB/XLSX and Tesseract languages
  (`AttachmentSettings.qml`), GGUF semantic model download/delete (`ShellSemanticSettings.qml`), and
  Whisper model/language settings (`MediaSpeechSettings.qml`).
* **[Missing] Built-in extensions and Flashcards settings** — restore ~20 Flashcards/FSRS options
  (`flashcardsNewPerDay`, `flashcardsRetention`, `flashcardsTypeAnswer`, `flashcardsTags`,
  separators, cloze, ignored tags/folders, `baseEase`, `easyBonus`, `loadBalance`, `fsrsFit` trigger),
  "Edit source" / "Restore built-in" buttons, and extension notification toggle.
* **[Missing] Interface layout customization** — restore sidebar visibility/ordering
  (`sidebarHidden`, `sidebarSections`, `railOrder`, `railExpands`), mobile bottom navigation tabs
  (`bottomNavTabs`, `moreHidden`), tab bar toggle (`tabBar`), and `layoutFollowsNotebook`.
* **[Missing] App / System settings** — restore `startAtLogin`, `trayClick`, `saveMemory`,
  `eventLog`/`detailedLog`, `checkUpdates`, `licence`/`sourceCode`, Web Clipper browser connect/disconnect
  controls, `remoteControl` (IPC) toggle, and re-running onboarding (`intro`).
* **[Regression / Simplified] Themes, colors, and fonts** — restore `themeMode: "system"` OS theme
  tracking, custom hex accent picker (`BAccentDialog` / `customAccent`), surface variants
  (`lightSurface`, `darkSurface`), `interfaceScale`, `density`, `resetLook`, and graphical system
  font picker (`BFontPickerDialog`).
* **[Regression / Simplified] App Lock and Privacy** — add biometrics / OS screen lock
  (`BiometricPrompt`), `FLAG_SECURE` (`whileLocked`/`always`), background lock delay options
  (`0/1/5/15/60 min`), encrypted-note keychain timeout (`encryptionOptions`), and privacy policy view.
* **[Regression / Simplified] Keyboard shortcuts configurator** — restore full shortcut screen
  (`ShellShortcutSettings.qml`) with command search, conflict detection with "Assign here",
  "Restore all", and Vim toggle.

#### 4. Sync, Backups, I/O, and Integrations

* **[Missing] Automatic background sync schedule** — `src-tauri/src/sync.rs` only runs manually via
  `sync_run_now`; add `syncIntervalMinutes` to `PersistedSyncConfig`, desktop background timer, and
  Android `BackgroundCheckJob`.
* **[Partial / Backend-only] Interactive Mass Deletion Guard** — `src-tauri/src/sync.rs:1347` sets
  `report.needs_confirmation` and halts sync with an error, but lacks RPC + UI (`SyncDeletionGuard`)
  to review files and choose "Allow deletion" or "Keep & re-upload".
* **[Missing] Sync run history and live progress** — restore past run list with change/error details
  (`SyncHistoryList`, `SyncRunDetails`) and live file/byte progress stream (`SyncLiveProgress`).
* **[Regression / Simplified] 3-way conflict merge (`ConflictResolverModal`)** — add interactive
  line-by-line / hunk-by-hunk 3-way merge view (`BMergeView`) beyond whole-file local/remote/both.
* **[Regression / Simplified] Credential storage** — move WebDAV/Nextcloud passwords, E2EE passphrase,
  AI API keys, GitHub/GitLab/Forgejo tokens, CalDAV passwords, and ACP tokens from plaintext
  `shell-state.json` (`chmod 0600` in `src-tauri/src/paths.rs`) back into OS keychains
  (SecretService / macOS Keychain / Windows Credential Manager / Android Keystore).
* **[Regression / Simplified] CalDAV and ICS (`src-tauri/src/integrations.rs`)** — add event
  create/edit/delete (`PUT`/`DELETE`), invitations & RSVP, multiple CalDAV accounts, two-way `VTODO`
  task sync, and `VALARM` alarm scheduling.
* **[Regression / Simplified] GitHub / GitLab / Forgejo sync** — restore remote repo clone wizard as
  a new notebook (`GitHubOpenDialog`) and pre-commit diff review dialog (`GitHubCommitDialog`).
* **[Regression / Simplified] Backups (`BackupsView`)** — add scheduled backups (daily/weekly,
  skip-if-unchanged), retention count (`keep`), custom backup folder, restore from arbitrary external
  `.zip` (`restoreFromFile` with foreign-vault verification and pre-restore safety backup), and
  delete/share actions.
* **[Partial / Backend-only] Cloud importers and import wizard** — all 19 file importers work in
  Tauri, but restore OAuth/API-token cloud import in UI (Microsoft To Do OAuth via unwired
  `brulion-mstodo`, API-token cloud import via CLI-only `brulion-cloudimport`), interactive CSV
  column mapping (`ImportCsvMapping`), dry-run preview (`ImportPreview`), and WASM support.
* **[Regression / Simplified] Exporters, Printing, and Static Publishing (`io_publish.rs`)** —
  * Add native PDF export / Paper print engine (A4/Letter, margins, TOC, PDF generation instead of
    HTML-only `paper-html` and raw `window.print()`).
  * Add password protection (`BRL1`) to `ExportRunRequest` for single-file HTML (`html-single`) and
    single-page export dialog from the page menu (`ContentExportDialog`).
  * Add remote publish targets in Tauri/UI (GitHub/GitLab/Forgejo Pages, WebDAV — currently local
    folder only in GUI, remote targets exist in `brulion-cli publish.*`).
* **[Regression / Simplified] QR Codes (`PageQrModal`)** — add single-block QR, device pairing / E2EE
  key QR, and camera QR scanner for receiving data.
* **[Partial / Backend-only] Web Clipper GUI integration** — wire `brulion-clipper` into `src-tauri`
  and restore browser connect/disconnect setup wizard in Settings (`webclippersetup.cpp`).

#### 5. AI, Agents, Automation, Scripts, Macros, Plugins, Media/Speech, IPC/MCP/ACP

* **[Missing] On-device local LLM (`llama.cpp` / GGUF)** — restore embedded `llama.cpp` engine in
  `src-tauri/src/ai.rs` (currently HTTP API / external Ollama only), in-app GGUF download/pause/delete,
  multimodal image projector (`modelProjector`), and custom GGUF file support.
* **[Regression / Simplified] AI Chat and agent tools (`ai.rs`, `AgentsView.tsx`, `brulion-app-shell`)** —
  * Add SSE response streaming (`ai.rs:716` currently passes `false` for streaming).
  * Add vault tool-calling loop (search/read arbitrary notes, proposed edits with diff & approval in
    `ChatChanges`, multi-choice question cards `ChatQuestionOptions`, drawing previews in chat, and
    chat side pane `ChatSidePane`).
  * Persist agent threads and branching lineage to `.brulion/chats/` (`agent_threads` in
    `brulion-app-shell/src/shell.rs:2960` is RAM-only).
  * Wire `brulion-aireport` and restore AI Report generator (`ShellAiReportDialog`).
* **[Partial / Backend-only] Remote ACP agents and linked devices (`acp_agents.rs`)** — extend
  `acp_session_start` (`src-tauri/src/acp_agents.rs:2740`) to target a linked remote device
  (`targetDeviceId` instead of local `PATH` binaries only) and restore GUI host sharing (`acpShare`,
  `devicepublisher.cpp`, `agentshare.cpp` — currently CLI `brulion-cli acp serve` only).
* **[Regression / Simplified] Local neural semantic search (`media_semantic.rs`)** — replace
  deterministic n-gram TF-IDF hashing (`local-ngram-tfidf-v1` at `media_semantic.rs:84,1382`) with
  real on-device GGUF multilingual embeddings (e.g. multilingual E5 via `llama.cpp`) for cross-lingual
  PL↔EN semantic retrieval without remote APIs.
* **[Missing] On-device Whisper transcription, live dictation, and media player** — wire
  `brulion-speech` for automatic voice-note transcription (`transcriber.cpp`) and live editor
  dictation (`dictation.cpp`, `livetranscript.cpp`) instead of manual text entry in
  `media_save_transcript`, plus global playback bar (`MediaNowPlaying`) and fullscreen video player
  (`MediaFullscreen`).
* **[Partial / Backend-only] Reactive vault automations and background schedule loop (`automation.rs`)** —
  wire `brulion-automation` into `src-tauri` for reactive vault event rules (note create/edit, tag
  add, task complete, app start) and add a Rust background timer loop calling `schedule_check_due`
  in `src-tauri/src/lib.rs`.
* **[Missing] User macros (`ShellMacroDialog`, `{{macro}}`)** — restore macro creation, editing,
  autocomplete, and expansion in notes (`workspacemacros.cpp`).
* **[Regression / Simplified] Plugin / Extension UX (`extensions_vm.rs`, `brulion-wasm-plugins`)** —
  restore interactive extension views & Luau console in WASM, extension permission approval dialog
  (`ShellExtensionApproval`), interactive extension prompts (`ShellExtensionQuestion`), declarative
  extension settings panels (`ShellExtensionSettings`), and UI contribution slots (sidebar, editor,
  mobile bar — `ShellContributionItems`).
* **[Missing] `brulion://` deep links, GUI IPC server, MCP supervisor, and Chat Hooks server** — add
  `tauri-plugin-deep-link` (`brulion://open`, `new`, `capture`, `pair`), expose `brulion-ipc` server
  in `src-tauri`, and restore built-in MCP server supervisor UI (`mcpserversupervisor.cpp`) and Chat
  Hooks server (`hookserver.cpp`).

#### 6. CLI (`brulion-cli`)

* **[Partial / Backend-only] ~45 `app.*` IPC commands** — CLI client exists in
  `rust/crates/brulion-cli/src/commands/app.rs`, but `src-tauri` lacks the `brulion-ipc` server to
  answer them.
* **[Partial / Backend-only] Windows IPC transport in CLI** — replace the non-Unix stub at
  `rust/crates/brulion-cli/src/commands/app.rs:39` with Windows named pipes (matching legacy
  `QLocalSocket`).
* **[Regression / Simplified] Release CLI binary name** — `.github/workflows/tauri-release.yml:398`
  packages the binary as `brulion-cli-rs` instead of `brulion-cli`.

#### 7. Platforms and Packaging

* **Desktop (Linux / Windows / macOS):**
  * **[Missing] Native desktop reminder notifications & alarms** — wire `brulion-app-notify` and a
    background reminder scheduler into `src-tauri`, with D-Bus action buttons (Snooze / Done / Open),
    Windows Toast XML with actions & AppUserModelID, and custom reminder sounds (`tauri-plugin-notification`
    is registered in `lib.rs` but unused for reminders).
  * **[Missing] System-wide global shortcuts** — add `tauri-plugin-global-shortcut` (e.g., Quick Capture).
  * **[Missing] In-app autostart setting** — XDG autostart / Windows Registry / macOS LaunchAgent
    controlled from Settings (currently NixOS module only).
  * **[Regression / Simplified] System tray (`src-tauri/src/tray.rs:181`)** — localize menu items
    (EN/PL/DE) and restore Quick Capture, tray calendar/tasks popup, and Sync action.
* **Android (`src-tauri/plugins/brulion-android`):**
  * **[Missing] Home-screen widgets (all 3)** — `TasksWidget`, `CalendarWidget`, `NotesWidget` with
    `WidgetListService`, `WidgetReceiver`, `WidgetStore`, `WidgetSnapshot`, `WidgetInbox`
    (`brulion-app-widgets` unwired).
  * **[Missing] Share Target (`ShareActivity.kt`)** — `ACTION_SEND` / `ACTION_SEND_MULTIPLE` for text,
    links, images, and PDFs.
  * **[Missing] Quick Settings Tiles and Launcher App Shortcuts** — `QuickNoteTileService`,
    `QuickTaskTileService`, and long-press launcher shortcuts (`note`, `task`, `search`, `today`).
  * **[Missing] Floating Quick Add overlay (`QuickAddActivity`)** — lightweight dialog without launching
    the full WebView.
  * **[Missing] Android automation / Deep Links / Tasker intents** — `ACTION_VIEW` (`brulion://`) and
    `io.github.januszbit.brulion.action.RUN`.
  * **[Missing] Background services** — `BackgroundCheckJob`/`BackgroundCheckService` (periodic sync,
    CalDAV, reminders) and `AgentService` foreground service (keep AI/ACP sessions alive with screen off).
  * **[Missing] Biometrics (`BiometricPrompt`) and `FLAG_SECURE`** (`AppLock.kt`).
  * **[Missing] SAF folder sync (`TreeFolder.kt`, `Documents.kt`)** and split `android/play/` vs
    `android/beside/` manifests for Google Play compatibility.
  * **[Missing] Native camera, audio encoder, PDF printing, Open-With, native SpellCheck, ringtone
    picker, and slide-to-dismiss alarm slider (`AlarmSlider.kt`)** — new `AlarmActivity.kt` uses plain
    buttons instead of an accidental-dismiss-proof slider.
* **Web / WASM / PWA (`src-wasm/`, `web/`):**
  * **[Missing] PWA manifest, offline Service Worker, and install icons** — restore `manifest.webmanifest`,
    offline `sw.js`, and PWA icons in `web/index.html` and `scripts/wasm-web-pack.sh`.
  * **[Regression / Simplified] Tauri-only features unavailable in WASM** — WebDAV/Nextcloud sync,
    AI Chat, Import/Export/Publish, GitHub/CalDAV/Syncthing, Automations, interactive extension views
    and Luau console, Code mode, ACP agents, PDF inspect/annotations, semantic search, and Web
    Notifications (`wasmnotifiersink.cpp`).
* **Packaging (`packaging/`):**
  * **[Regression / Simplified] Update stale `v0.32.0` C++/Qt manifests to Tauri v2** —
    `packaging/flathub/io.github.januszbit.brulion.yml`,
    `packaging/fdroid/io.github.januszbit.brulion.yml`,
    `packaging/homebrew/brulion.rb`,
    `packaging/aur/brulion-bin/PKGBUILD`,
    `packaging/winget/manifests/j/janusz-bit/Brulion/0.32.0/`, and
    `packaging/windows/brulion.iss`.


## Later

### AI

* **Code mode: what is still missing** — projects, AI agents' threads in a project's folder or a
  worktree of their own, the Changes panel with turn checkpoints, commits, pushes and pull requests,
  the terminal and the project's files — picker, viewer, search, @-mentions — are there
  (docs/CODE.md; tried with a real Claude Code and Codex: tst_shell_agents realAgentThread; its tests
  run on Windows too: the ConPTY terminal, git, gh). Missing: Code mode tried by hand on Windows and on
  macOS at all; a terminal on Windows before 10 1809; T3 Code's in-app browser for `previewUrl` (the
  system's opens it: it needs a web engine, docs/CODE.md "Not done"),
  multi-repository projects and custom worktree layouts (T3 Code 0.1.10 has no t3.json fields for them
  yet: docs/CODE.md "Not done").

* **AI: what is still missing** — extensions can ask a model (`brulion.ai` with tools and pictures,
  Claude, any OpenAI-compatible API, a server of one's own, or a model on the device itself) and
  the built-in AI assistant is an agent over the whole notebook — full-text search, queries,
  reading, pictures, changes the user confirms (docs/EXTENSIONS.md "AI"); missing: a try of the
  remote MCP server (`brulion-cli mcp serve`, docs/CLI.md "Remote MCP server") from claude.ai and
  ChatGPT themselves (it passes the official MCP Python SDK and reads their published client
  documents) — also as the desktop app runs it (Settings → AI → claude.ai and ChatGPT) —.
* **T3 Code's features in the AI chat: what is still missing** — the queue and Send now, Edit from
  here, forks, quotes, @-named pages, drafts, approvals, plans to approve, a turn's changed files
  with Undo, delegation between partners, scheduled conversations and their webhooks, a secret the
  agent asks for in a private card, subscription limits, the usage history with API-equivalent costs
  from the agents' own session logs, dictation on the desktop, prompt links, drawings in answers,
  tool calls in words, the list's pins, archive, search, badges and notifications, side chats
  (`/btw`), sub-conversations that wake their parent, conversations archived by themselves, a turn's
  work log ("Worked for …") and find in a thread are there (docs/UI.md "AI chat", "AI agents
  (ACP)", "Agents delegate"). Tried with a real Claude Code and Codex: a thread's turns
  (tst_shell_agents realAgentThread), a sub-conversation that wakes its parent, either way between
  the two (realAgentWakesParent), the queue, steer, a side chat, a fork, Edit from here and a turn's
  changed files with Undo — its editing tool and a shell command (realAgentChatFeatures,
  realAgentUndoesItsChanges, 2026-11-28), a plan to approve in Claude Code's plan mode
  (realAgentPlanApproved), a secret Claude Code asks for in a private card and reads from its file
  (realAgentAsksForASecret), a scheduled conversation and a webhook's run
  (realAgentScheduledAndHooked), the usage read from Claude Code's own session logs
  (realAgentUsageCounted). Not yet with them: the subscription limits (read over the network with
  the agent's own sign-in token: not something an automatic test should do on its own).
* **AI agents (ACP): what is still missing** — an agent the user runs answers in the AI chat over
  the Agent Client Protocol (docs/UI.md "AI agents (ACP)"; tried with Claude Code, Codex and
  OpenCode), on the computer or, through `brulion-cli acp serve` on a computer of the user's — the
  desktop app's "Share agents with the phone", found in the notebook and paired without a code in a
  tailnet —, on the phone and in the browser (docs/CLI.md "AI agents for other devices",
  services.brulion-acp). Missing: a try from a real phone in a real tailnet (the offer in the
  notebook, the pairing by tailnet identity, the firewall's port; Tailscale Serve's header only
  against the fake tailscaled), tailscaled's LocalAPI against a real tailscaled on Windows (its
  named pipe under its own name: Windows CI's tst_tailscale windowsPipe) and macOS (the
  `tailscale` program answers there: untried), a try with a real agent from a real phone (its
  foreground service with the screen off included; a question while the phone is in a pocket
  comes as the chat's notification, and rings as an alarm with "Ring like an alarm when the AI
  asks": the emulator's `--remote-agent`), a try with Gemini CLI (it needs a Google sign-in), a real
  Node.js' `npx.cmd` on Windows (a batch file like it through `cmd.exe /c`: Windows CI's
  tst_shell_agents npxPresetThroughCmdExe) and macOS; and a try of the other direction, Brulion's assistant as an ACP agent
  (`brulion-cli acp agent`, docs/CLI.md "The assistant in Zed and JetBrains"), in a real Zed and a
  JetBrains IDE.
* **AI agents on another computer changing the app live: on a real phone** — the tunnel is there
  (`acp serve` hands the session's `brulion_app_*` calls to the device's stream, the app answers
  them in process: docs/CLI.md "The app's live tools"), tested between two processes of a desktop
  and with Android's app on the emulator (`scripts/android-emulator-test.sh --remote-agent`: in
  front, behind the home screen and with the screen off — a screenshot then refused as not on
  screen); untried on a real phone (asleep for long, a screenshot over a mobile network) and with
  `services.brulion-acp`.
* **The AI threads and agents of the user's other Brulions: what is still missing** — every device
  lists the others with their threads (the AI chat and Code mode), follows and steers them —
  answers, approvals, Stop, messages now, queued or steered —, a phone and the browser publishing
  theirs through the hosts they are paired with, per device and scope (see, steer, start), the
  device in use notifying, asleep and offline shown, the tailnet's computers offered (docs/CODE.md
  "The user's devices and their threads"; end to end with a real `acp serve`: tst_shell_agents
  devicesEndToEnd), each device's partners with their conversations at work, and a new
  conversation started on another device from its row in Agenci. Missing: whether a device's agent
  is signed out there; a try with real devices — a phone in a real tailnet steered from a laptop and
  the other way round, the browser build publishing, the Android emulator
  (`scripts/android-emulator-test.sh`).
* **The AI chat and the writing assistant: what is still to check** — on a real phone: a photo
  from the phone's camera app for a message (the emulator's camera and the app's process ended
  while it is in front are checked: `scripts/android-emulator-test.sh --camera`) and dictation with
  Google's recognizer and with none (GrapheneOS: docs/ANDROID.md "Camera and dictation"); Claude's
  summarised thinking with a real key (`thoughts = true`, `ai::showsThinking`); the desktop's
  dictation (`media::Dictation`) with a real microphone on Windows; the browser's picture picker
  for a message in a real browser (CI's headless Chrome cannot open a file picker); the chat's
  notifications (an answer, a failure, a question while the app is behind another, an AI agent's
  own — `brulion_app_chat_notify`: docs/UI.md "AI chat") on a real phone — Android shows them as a
  timer's end (`AndroidNotifier::showMessage`; an answer behind the home screen is checked on the
  emulator: `scripts/android-emulator-test.sh --chat`) — and in a real browser with a real tab
  in front (tests/web's `chat.spec.mjs` tells the page it is hidden, as headless browsers keep both
  tabs shown; the browser's notification itself is `scripts/wasm-smoke.mjs --notify --headed`); and
  a side chat's pane (`/btw`) on a real phone (the emulator's `--chat` has it in place of the
  conversation, Back closing it).
* **The model on the device: what is still missing** — LFM3-VL 2B, LFM3 1.7B and Brulion
  Assistant 1.7B (LFM3 1.7B with the adapter trained for the assistant: docs/FINETUNE.md) run in
  the app through llama.cpp on Linux (the Nix package, the AppImage), Windows and Android
  (docs/EXTENSIONS.md "AI", docs/ARCHITECTURE.md "The model on the device"). Missing:
  * a try on real Windows hardware: CI loads the plugins from the packages without a model; a
    model answering there (MSVC's processor plugins, their speed against the Linux build's Clang),
    a transcript and search by meaning, and a user folder with Polish letters in its path;
  * measurements on a mid-range phone with other cores (the Pixel 9 Pro is measured:
    docs/PERFORMANCE.md "The model on the device"), of the system text and tools read back from
    the disk on a phone, and an Adreno GPU through llama.cpp's OpenCL backend (Mali's Vulkan was
    measured: it writes as fast as the processor and reads four times slower — not worth its
    35 MB);
  * a hot phone (one that charges heats up within minutes of answering): Android caps the big
    core below the middle ones (the Pixel's X4 at 0.7–1.4 GHz against the A720s' 1.8) and the
    model writes at a third of its speed; leaving the capped core out was no clear gain in one
    measurement (docs/PERFORMANCE.md "The model on the device");
  * Android with the foreground service (a model answering, downloaded or copied: docs/ANDROID.md
    "A model on the phone"): not run on a phone yet — how fast an answer is written behind another
    app and with the screen off, a running service switching between dataSync and specialUse, the
    copy of a picked model file of one's own from a document provider, and whether Google Play
    accepts specialUse for it (docs/GOOGLE_PLAY.md);
  * the shorter tool results (4 000 characters) of the models on the device that were not trained
    on the assistant: on the bench's long pages LFM3 1.7B did 7.9 of 8 with 12 000 against 6.6,
    LFM3-VL 2B 7.1 against 2.6 (with 4 000 it goes round in circles: 10.4 requests a task against
    4.7, twice the tokens), and the same within the noise on the 88 + 245 tasks
    (docs/PERFORMANCE.md "The tool sets and the results' length") — the opposite of the phone's
    observation they came from; try 12 000 on the Pixel (its speed, a long page) before making it
    the one rule in `serving()` (asystent.luau);
  * stores: F-Droid's and Google Play's rules for an app that downloads model weights under a
    licence that is not free software (a store build without it: `BRULION_LOCAL_AI=OFF`).

### Atrament

**Paused in C++** (since 2026-12-03, the user: "not needed in my project, and a large expense; maybe
later"); **`atrament-rs` superseded as target UI by Tauri v2** (2026-12-07, docs/DECISIONS.md,
docs/RUST.md Phase 8): neither the C++ framework nor `atrament-rs` is pursued toward shipping the
interface. Qt draws the editor, the views and the terminals (`AppSettings::atramentPaused`) while
the Qt app ships, and Settings hides the three switches; the items below wait where they stand. The
cut-3 work not on main (the picture cache and the editor's picture sizes on the codec) is parked on
the branch `t3/atrament-e5-pictures`.

* **Atrament to the end of its plan** — M3 (no QML in the default journey), M4 (the app on its own
  platforms: no QtGui or QtQuick loaded on Linux and Android) and M5 (Qt Quick, QML, Controls, Svg
  and Pdf out of the build); each milestone's gate, the steps and what each step has not done yet
  are in docs/ATRAMENT.md ("Roadmap").
* **The palette's self-test under the sanitizers** — `tst_views_qml_atrament_palette` and its
  `_phone` failed on CI's sanitizers' job in every run from 2026-12-03 (b5398865c, v0.36.6's tag):
  the field drawn by Atrament held something other than the "zadania" typed into it, while both
  pass locally with and without the sanitizers (nixpkgs' Clang and Qt) and passed on CI at
  25fdedb9b. Disabled under the sanitizers (tests/atrament/views/CMakeLists.txt) until the cause —
  between 25fdedb9b and b5398865c, or CI's Clang 18 / aqt's Qt — is found.
* **The Android job builds the APK without Qt Quick** (scripts/atrament-android-app.sh) — then
  `tst_scripts_atrament_android_keep` and R8's keep rules are checked against the libraries CI
  packs, and the size and memory of M5 are measured there, not only on a desktop's emulator
  (docs/ATRAMENT.md's M5 Android row).

* **Clock job blocking** — ci.yml's `clock` job (the suite on a clock moved +3 and +40 days) is
  non-blocking; its runs count from 2026-12-03 (before, the runner's libfaketime 0.9.10 failed the
  job's own self-check: no statx). After a week of main's runs with no false alarm, drop its
  `continue-on-error` so a test that holds today's date fails the series, not a release.

### The new look

* **"Nowy wygląd" on every screen** — the design system in DESIGN.md, the screens, flows and the
  order of work in docs/REDESIGN.md ("The setting and the order of work", "Screens"); behind
  Settings → Wygląd → "Nowy wygląd" until every screen has it, then the default.

### Features

* **Extensibility as in Emacs and TiddlyWiki: what is still missing** — extension pages, approval
  per device (of the version read), live reload, hooks (`save`, `change`, `task`, `journal`,
  `open`, `day`, `timer`), shared code, settings, timers, copies between notebooks, the type check
  on save, the Luau console and its syntax colours, macros in the text (`{{ext:…}}`, computed
  wherever a note's text shows), template variables, ```` ```view ```` blocks, side panel
  sections and the views' input controls are there (docs/EXTENSIONS.md). What remains: checks on
  real devices — a view block in a page drawn by `PageItem` (`BRULION_PAGE_ITEM=1`) and the new
  view controls (date dialog, slider, text area) on a phone,
  the type checker on an Android phone (built in, measured; run on the emulator —
  `scripts/android-emulator-test.sh --remote-agent`: `brulion.checkExtension` through an agent's
  `brulion_app_eval` —, not on a real phone yet), the browser's
  hostile-extension self-test in Safari itself, on macOS or an iPhone (Chromium's and Firefox's
  windows and WebKit's Playwright build pass it: docs/WEB.md).
* **The app as code (`brulion.app`, live code): what is next** — the app's settings, theme tokens and
  eleven slots of the UI are scriptable, its built-in views replaceable, and agents change the running app live (docs/EXTENSIONS.md
  "The app (`brulion.app`)", "Live code"). Still open: the bottom navigation's and the keyboard toolbar's
  extension buttons tapped on a real phone (the self-test's phone run has them, and the emulator taps
  them: `scripts/android-emulator-test.sh --remote-agent`, a live extension an agent loaded).
* **Gym: next steps** — the exercises' pictures checked on a real phone; the rest timer's notification with the
  app closed checked on a real phone (the emulator's test passes) and on a desktop that quit (nothing can show it there: a scheduled notification of the system?).
* **Pictures from the internet — check on a real phone.** The Android emulator
  (`scripts/android-emulator-test.sh --web-pictures`) and the Chromium and Firefox browsers
  (`tests/web`, GitHub Actions) check this automatically; a real phone remains
  (docs/ANDROID.md "Pictures from the internet"): panning a zoomed picture with a finger and the Back
  gesture from the edge, pasting an address copied in Chrome via "Paste" from the text menu, export
  with "Include copies".
* **Drawings — further ideas and checks on devices.** The drawing editor (`/Drawing`, docs/UI.md
  "Drawing editor") has handwriting, a highlighter, an eraser, paper, shapes, arrows, text, lasso
  and rectangle selection, resize and rotation handles, selection style, flips, groups, backdrops
  (picture, slide, PDF page) with moving to neighbouring PDF pages, a dark background and a custom
  background colour, alignment and distribution, labels in polygons, a clipboard compatible with
  excalidraw.com, pictures from "Embedded Files" of Obsidian drawings and their export as pictures.
  What remains:
  * check "Merge drawings" by hand on real devices: a drawing changed offline on the phone and on
    the laptop, Syncthing leaves a `*.sync-conflict-….svg` copy (or `*.excalidraw.sync-conflict-….md`
    for an Obsidian drawing) → "Merge drawings" in the sync center on one of them; the same with a
    real Nextcloud (a drawing changed on two devices merges by itself, without a copy). Copies
    from a real Syncthing (two instances on one computer) are merged by
    `tests/app/io/syncthing-conflict.sh`; Nextcloud was checked only on a fake WebDAV server
    (`tst_sync_devices`);
  * on a real tablet with a stylus (Android, Natalia — in the app and in the browser) and a phone:
    whether the line gets thicker with stronger pressure, whether the other end of the stylus and
    the side button erase, lasso selection with the stylus, Polish characters from the on-screen
    keyboard in text on a drawing; insert pages of a lecture PDF ("/Drawing on a picture or PDF…";
    a PDF picked in the system file chooser from the notebook folder should stay where it is,
    without a copy in the attachments), write with the stylus on a slide, check the dark backdrop
    and whether a rotated PDF page looks right (checked automatically: Chromium and Firefox —
    `tests/web`, the Android emulator — `--stylus`, `--drawing`, a PDF page through PdfRenderer —
    the bridge self-test, compatibility with excalidraw.com both ways —
    `tests/app/drawing/excalidraw-roundtrip.sh`, needs the internet);
  * check by hand the resize and rotation handles and the "Style" panel with a stylus and a finger
    on a real tablet and phone;
  * check by hand in the real excalidraw.com (needs the internet): pasting elements copied in
    Brulion (`Ctrl+C`) and the other way round, and a label in a triangle or a star saved by Brulion
    (text grouped with the shape) — whether it stands in the same place and moves together with the
    shape; in Obsidian: a picture from "Embedded Files" still loads after the drawing was edited in
    Brulion;
  * check by hand Obsidian drawings on a real vault (the tests rely on files written according to
    the plugin's code; Brulion reads and writes 22 files from public vaults correctly, but they
    were not opened in Obsidian afterwards): open a `*.excalidraw.md` in Brulion, draw something
    and move a text with a `[[…]]` link, open it in Obsidian (the drawing loads, the link in the
    text works, the notes on the back are untouched); erase a stroke in Brulion while Obsidian has
    that drawing open (it should disappear there too); open in Obsidian a drawing on a slide (the
    backdrop is visible under the writing).
* **Sharing outside Android — check on real devices.** Checked automatically (tests, CI): reading
  a share, the window, handing over to a running instance, the `.desktop` entry, the Windows
  registry (installation, update, uninstallation), the web version in headless Chromium
  (`wasm-smoke.mjs --share`). Left to do by hand: Chrome or Edge on Android (the web version
  installed as an app → Share → Brulion from a page and from selected text, with Brulion closed
  and open); Windows Explorer ("Open with → Brulion" on `.md` and `.txt`, several files at once,
  the window on top, the default program unchanged); the file manager on Linux (GNOME Files,
  Dolphin: "Open With → Other Application", the window comes to the front under Wayland,
  double-clicking a `.md` still opens the previous program; Cinnamon/Xfce under X11: the cursor
  does not keep spinning after opening a file in a running Brulion); an AppImage integrated through
  Gear Lever or AppImageLauncher.
* **PDF viewer — check on devices and further ideas.** PDF thumbnails in notes and the PDF viewer
  (docs/UI.md "PDF viewer") are checked automatically: tests with Qt PDF and poppler, the shell
  self-test (`tst_shell_qml`), the Android emulator (`--pdf`: pinching, searching on API 36, no
  search on API 30, "Open in another app", "Draw on this page", memory), Chromium and Firefox
  (`tests/web/pdf.spec.mjs`: a new tab; Playwright's Firefox has pdf.js turned off, so the
  download is checked there). What remains:
  * by hand on a real phone and tablet: smoothness of pinching and scrolling, the Back gesture from
    the edge, search on Android 15+, "Open in another app" with real PDF apps (Android, the Windows
    default app, GNOME and KDE), Safari on iOS (a new tab or a download), ordinary Firefox with
    pdf.js (a new tab), large lecture scans (100+ MB) — memory on the phone (docs/PERFORMANCE.md,
    L19);
  * by hand on a real phone, tablet and computer: text selection (dragging with the mouse, holding
    a finger and moving), the table of contents, links, entering a password, two pages side by
    side, annotations from real PDFs (highlights, notes), "Open in another app" for DOCX / XLSX /
    MP3 with real apps;
  * on Android 15+ (API 35) connect text selection (`selectContent`), links (`getLinkContents`,
    `getGotoLinks`) and opening password-protected PDFs (`LoadParams.setPassword`) to
    PdfRenderer — needs checking on an emulator or a phone; PdfRenderer does not give the table of
    contents at all;
  * the PDF table of contents of the builds with Qt PDF (Windows, AppImage), now read by core
    `pdfoutline` from the file: checked by its tests and on CI's Qt PDF builds, not yet by hand
    with real PDFs there (an encrypted PDF has none);
  * annotations of one's own (highlight, note, edit a note, remove; a finger's long press and
    **Note** at a selection): checked with qpdf and Brulion's reader and the offscreen tests only —
    by hand in other PDF apps (Acrobat, Okular, pdf.js) and with a finger on a real phone.
* **Spell checking — check on devices and further ideas.** Underlining errors in the edited
  block, in source mode and in the rendered blocks, suggestions, the user dictionary and "Ignore"
  (docs/UI.md "Spell checking") are checked automatically on a computer (Hunspell, tests and the
  editor self-test). What remains:
  * on a real Android phone: the system spell checker (Gboard, Polish and English) — underlines,
    tapping a word and suggestions, spell checking turned off in Android's settings (Brulion's
    spelling settings disappear); the Kotlin/JNI code (`SpellCheck.kt`) has not run on a device;
  * AppImage and Windows: build in CI and check that the dictionaries from the package load
    (Windows: a program folder with Polish characters in its path);
  * the notebook's dictionary (`.brulion/dictionary.txt`, synced by Nextcloud and Syncthing) in
    backups and in the GitHub sync: both carry only `config.json` of `.brulion/` (backup/archive.cpp,
    github/reposync.cpp), so a backup restores no dictionary and GitHub would merge it line by line;
  * the underlines outside the edited block and in source mode (docs/UI.md "Spell checking") on
    a real Android phone with "Underline in the whole page" on (every word on screen to the system's
    checker: how long it takes, battery) and a source-mode page of 0.5 MB in a Release build on
    the phone (the slices were measured on a computer's Debug build only);
  * the rendered blocks underline no word inside a link's label with emphasis (a plain label is
    traced apart and underlined) and nothing in transclusions, query results or the RenderedTextItem.
* **Vim mode: check with a hardware keyboard** (docs/UI.md "Vim mode") — the engine is tested over
  blocks and over source text (tst_vim's rows checked against Vim 9.2 by `scripts/vim-oracle.py`,
  offscreen and the shell self-test); still to check by hand with a hardware keyboard on an Android
  phone and in the browser build: the keys reaching Vim (Ctrl+O, Ctrl+I and Ctrl+V taking over the
  app's in normal mode, AltGr letters as arguments), H M L (they read the view of BlockEditor and
  SourceEditor, which only a real window shows) and the visual block drawn in source mode.
* **Start screen on real devices** — the redesigned start screen (docs/UI.md "The start screen")
  was checked offscreen only: on an Android phone, a recent notebook on shared storage without
  "All files access" (shown as available, opening it asks) and the rows' × as touch targets; in
  the browser build, the one notebook without the folder field.

* **A block property removed beside a lone "\r" joins two lines** — `setBlockProperty` (C++
  `markdown/blockprops.cpp`, Rust `brulion-markdown`) removing a property line that sits between a
  line ending in a lone "\r" (old Mac line endings) and an empty line ending in "\n" writes
  "\r\n", so the two lines read back as one. Found by brulion-markdown's proptest
  `set_block_property_keeps_other_bytes` (which leaves the case out until both change; pinned by
  `removed_line_between_cr_and_empty_line_joins_them`).

### Views and data

* **Database views: what remains** — dragging cards on a board and a calendar (the QML view's and,
  with `editorAtrament`, Atrament's own) was tested with the mouse and the offscreen self-tests, not
  yet with a finger on a real phone nor in the browser build; Bases' map view (Obsidian's Maps plugin) is a table; in the QML view (without
  `editorAtrament`, and on a base's own page) a database view's table has keys between cells only
  while one is edited (Tab, the arrows: docs/UI.md "Database views") — no cell cursor without
  editing, no multi-cell selection or copy; the editor drawn by Atrament has them (the cell cursor,
  its rectangle, Ctrl+C as TSV), and neither has paste or Delete over several cells (several rows
  are several edits, some of other files, which one toast's Undo cannot take back); a
  Markdown table's keys between cells and its cell selection (docs/UI.md "Special block
  delegates") were checked in the offscreen self-test only — with a hardware keyboard on a real
  computer, a tablet and in the browser build — and touch UIs have no range selection, only the
  cell toolbar's "Next cell".
* **Obsidian compatibility: what remains** — an Advanced Canvas portal is drawn as the other
  canvas's picture: its cards cannot be moved or linked inside it, and the edges into it
  (`interdimensionalEdges`) are kept, not drawn; Dataview's `dataviewjs` blocks and inline
  `$= …` queries stay code (JavaScript: no script engine for notes; docs/SYNTAX.md §10 "Dataview
  queries"); a Dataview `CALENDAR` was tested with the mouse and the offscreen self-test, not yet
  with a finger on a real phone.
* **Flashcards: what is still missing** — cards of the Spaced Repetition plugin and of Logseq, FSRS-6,
  the state next to each card, decks, sessions, statistics and FSRS fitted to one's own reviews are
  there (docs/SYNTAX.md §15,
  docs/UI.md "Flashcards"); missing: the plugin's remaining settings (a bold or curly
  cloze drawn as one in the editor), the recall fork's FSRS state
  kept outside the notes (`tracked_files.json`), SiYuan's cards (their state is no Markdown), picture
  occlusion, and a session checked by hand on a real phone and tablet. The
  plugin's whole-note reviews (`#review`, `sr-due:` …) are there (docs/SYNTAX.md §15 "Notes to
  review"); missing from them: the plugin's link weighting of a new note's ease (srs-algorithm-osr.ts: ease = (1 − c)·baseEase
  + c·Σ(links·pagerank·ease)/Σ(links·pagerank) over the notes linking to it and linked from it that have
  an ease, c = maxLinkFactor·min(1, ln(links + 0.5)/ln 64), then averaged with the note's cards' ease —
  needs the notebook's link graph's PageRank in the extension), and the
  notes' review checked on a real phone.

### Tasks and calendar

* **CalDAV calendars: what is still missing** — ICS subscriptions and CalDAV accounts (events shown,
  created and edited in the calendar, their VALARMs ringing, tasks synced both ways with task lines:
  docs/UI.md "Calendars", docs/SYNTAX.md §5 "Tasks synced with CalDAV") are tested against an
  in-memory server and a real Radicale (`scripts/caldav-radicale-test.sh`). Missing: checks against
  real Nextcloud, Fastmail, iCloud and Baïkal (Digest), with Thunderbird and DAVx⁵ / Tasks.org on the
  other side and on a real phone (Android's background check, which also arms the events' alarms);
  invitations beyond answering and sending them (replies on a server without RFC 6638 scheduling
  are kept but never sent — the dialog and brulion-cli say so —; an account whose principal names
  no e-mail address, as Radicale's, can neither answer nor invite), free/busy checked against real servers (the event dialog's **Who is free?** asks
  the calendar's and the invitees' through the outbox: tested with the in-memory server only); Google's own CalDAV (it needs an OAuth sign-in — its secret iCal
  address works as a subscription).
* **Reminder chips on a real phone** — an edited ⏰ is a chip with its words, its menu and the caret
  over it as one unit in a block, in Markdown source mode and in a table cell (both editors;
  docs/UI.md); untried on a real phone: the long press on an edited chip with Android's and
  GrapheneOS's own text selection handles.

### Capture

* **Web Clipper in the stores** — the extension (clipper/, docs/CLIPPER.md) is loaded by hand today
  (a release attaches its Chromium ZIP and its unsigned Firefox XPI): publishing it in the Chrome
  Web Store, Edge Add-ons and on addons.mozilla.org (Firefox needs it signed; a store's Chromium id
  joins the host manifest's allowed origins), a test of the extension in Firefox (Playwright cannot
  load it there; web-ext lint only) and checks on real systems (Brave's system folder, macOS,
  Windows' registry, Flatpak browsers).
* **Audio, video and voice notes: what is still missing** — players in notes, the player view, voice
  notes and their transcripts on the device are done (docs/UI.md "Audio and video", "Voice notes").
  Missing: checks on a real phone of Qt's Android backend (playback, a video's picture and poster,
  the system's MediaRecorder writing a voice note, the microphone's permission) and of the
  AppImage's and Windows' packages with Qt Multimedia (built by CI only); checks in real browsers
  of the browser version's players and recorder (the page's own media elements and MediaRecorder:
  docs/UI.md "Audio and video" → In the browser) — Safari's MP4 recording, a video over the canvas
  while scrolling, the microphone's permission; text while recording on a real Android phone (the app's own WAV over
  QAudioSource, then `AudioEncoder.kt`'s M4A: a long note's encoding time, the file playing in
  Android's players and Obsidian; docs/UI.md "Voice notes" → Text while recording); ggml's barrier between two
  steps of a computation still spins — Whisper now computes with fewer threads on a busy processor
  (docs/PERFORMANCE.md "Speech recognition on a busy processor"), a barrier that sleeps would need a
  change to ggml itself.
* **Photo and scan from the camera: checks on a real phone** — `/Photo` and `/Scan document` are
  done (docs/UI.md "Photo and scan") and tested with a camera played; to check on a real Android
  phone: the camera app's photo for a note and a scan's pages, also when Android ends Brulion while
  the camera is in front (the photo at the end of its note, the scan opened again with its pages),
  dragging the corners with a finger (a magnifier under the finger if it hides the corner), how long
  Done takes on a slower phone (it straightens on the GUI thread), and finding the page on real
  photos (paper on a light desk, glare, a curved page of a book).
* **On-device automation: checks on real devices** — brulion:// links, Tasker's intents, the Quick
  Settings tiles and the launcher's shortcuts are there (docs/UI.md "Automation", docs/ANDROID.md
  "Automation"; the emulator: `scripts/android-emulator-test.sh --automation`); to be checked by
  hand: Tasker, Automate and MacroDroid on a real phone (the result broadcast in Tasker's "Intent
  Received", the provisional reminder ringing), the tiles and shortcuts in a real launcher, a
  brulion:// link from Firefox and Chrome on Linux (the desktop entry's handler) and on Windows (the
  installer's URL protocol), `registerProtocolHandler` in Chrome, Edge and Firefox.
* **New import sources: checks with real accounts and data** — OneNote, Todoist and Airtable are
  tested against fake servers and Apple Notes against a database built after Obsidian Importer's
  schema (docs/IMPORT.md); to check with real ones: OneNote's throttling of a large notebook and the
  HTML of real pages (ink, math, positioned outlines), Todoist's completed tasks (the Sync API leaves
  them out: the archive endpoint could add them), Airtable's tokens and attachment links, and
  NoteStore.sqlite of recent macOS versions (other columns, newer attachment types).

### Search

* **Searching attachments — check on devices and further ideas.** The text of PDFs, documents
  (DOCX, PPTX, ODT, EPUB) and pictures in the whole-notebook search, OCR with Tesseract and the
  jump to the hit on the page (docs/UI.md "Searching attachments") are checked automatically: the
  core's and the indexer's tests, Tesseract in the Nix dev shell and `nix flake check`, the shell
  self-test. What remains:
  * by hand: Windows with UB Mannheim's Tesseract installer (its MinGW DLL loaded into the MSVC
    program), the AppImage on Ubuntu / Fedora with the system's `tesseract-ocr` packages, PDFs'
    text on a real Android 15+ phone, a semester of real lecture scans (hundreds of MB) on a slower
    laptop — time, memory, the cache's size;
  * OCR on the phone (decided against for now: +25 MB per ABI, docs/ANDROID.md) — reconsider with an
    on-demand download of the engine and models;
  * by hand: **Make searchable** on real scans (the invisible words' places over the picture,
    selecting and searching them in other PDF apps — checked with pdftotext and qpdf only);
    handwriting in drawings;
  * by hand: DOCX, PPTX, ODT and EPUB files made by real programs (Word, LibreOffice, Calibre, Google
    Docs exports) on a phone and the AppImage — the extractor is tested on files built from the
    formats' XML, not on files of every producer.

### Privacy and security

* **End-to-end encryption of sync: what is left** (docs/SYNC-ENCRYPTION.md; done: the design, the
  core, the setting with the password and the recovery key in the sync settings, unlocking on
  another device, a device without the key locked, a plain setting that never syncs an encrypted
  folder, changing the password, the note left in the old plain folder, turning it off, the
  guide) — a check on
  real devices: a phone opening a notebook a laptop encrypted, the key derivation's time there
  (PBKDF2, 600 000 rounds).
* **App lock and encrypted notes — check on real devices.** Checked automatically: the crypto
  against NIST/RFC vectors, Meld Encrypt's formats against fixtures made with the plugin's code
  (and Brulion's output decrypted by it), no plaintext on disk, the lock's state machine, the
  shell's self-test, the emulator (`scripts/android-emulator-test.sh --lock`: the lock screen,
  FLAG_SECURE, the widgets' snapshot, the phone's PIN through BiometricPrompt). By hand remain: a
  fingerprint and face unlock on a real phone (the emulator types the screen lock's PIN only), the
  recent apps' preview and the widgets' placeholder in a real launcher, the sensitive copy in
  Gboard's clipboard, an encrypted page edited on two devices over Syncthing and Nextcloud, and the
  same notes opened in Obsidian with Meld Encrypt itself.
* **Backups: what is left** — an Android folder chosen through a cloud document (a backup is
  written file by file into its folder, which a cloud provider's document tree does not take: it
  needs a real phone to try), and a check on real devices of "Restore from a file…": an Android
  document that is no file on the phone's storage is copied into the app's cache first, the
  browser's pick is written into its work folder — both are only exercised on the desktop (the
  browser's pick through `prepareRestoreFromBytes`, the document's copy as far as a `content://`
  URI that cannot be read).
* **Sync and import in bounded memory: what is left** — the memory of a large sync or import on a
  real phone is not measured yet, and the copy a picked folder's write falls back to where its
  document provider cannot rename (`TreeFolder.finishWrite`) has not met such a provider (every
  provider of the emulator renames) (docs/PERFORMANCE.md "Sync and import in bounded memory").

### Sharing and collaboration

* **Publishing: what remains** — publishing (docs/UI.md "Publishing", core `publish`,
  `brulion-cli publish`) is tested against in-memory servers. What remains: checking by hand against
  github.com (Pages turned on, a custom domain, the secondary rate limit of a first publish with
  hundreds of pictures; a password-protected site there), a real Nextcloud (its password policy,
  older servers' OCS answers) and WebDAV servers (Apache, nginx; a protected site's lock pages and
  sealed files served from them), on the desktop, Android and in the browser (CORS); protected
  pages in Safari and on phones' browsers (only Chromium and Firefox are tested).
* **Shared notebooks** — a notebook shared with another person: who changed what is shown for a
  Nextcloud folder (the server's versions with their authors in a page's history) and comments are
  files of their own (docs/SYNTAX.md §4 "Comments"); both checked against in-memory servers and one
  device only — to try with two people on a real Nextcloud 28+ (an older one names no author) and
  Syncthing; comments on a block shown at the block itself (today: in the page's dialog, marked "on
  a block"); to be decided whether live editing is needed (Logseq RTC, AFFiNE, Obsidian:
  "Multiplayer" planned).
* **Notebooks from GitHub — check against the real GitHub and further ideas.** The GitHub notebook
  (docs/UI.md "Notebooks from GitHub", core `github`) is tested against an in-memory GitHub
  (`tests/core/github/fakegithub.h`). What remains:
  * by hand against github.com, on the desktop, Android and in the browser (the site and the
    single HTML file): a fork made a moment ago taking the new branch and the pull request at once,
    text sent inline in a tree coming back with the same blob id (CRLF, Polish letters), the
    anonymous rate limit with the raw.githubusercontent.com downloads, a fine-grained token, a
    repository with thousands of files and a folder deep inside it, an empty repository's first
    commit, the CORS answers of api.github.com with a token;
  * other Git servers (Codeberg/Forgejo, GitLab, one's own; tested against in-memory servers
    only): checks by hand against codeberg.org and gitlab.com (CORS of each in the browser, a
    GitLab subgroup's project, a listing of thousands of files, an empty project's first commit);
    plain Git on Android (the desktop syncs a Git work tree through the git program: Workspace.git;
    a phone has no git — a Git library would be needed; none in the browser);
  * a sign-in without pasting a token (GitHub's device flow needs a registered OAuth app and is
    refused by browsers' CORS).

### Platforms and distribution

* **iOS, iPadOS and macOS** — today only the browser version; Obsidian, Joplin, Anytype and others
  have apps there. On iOS alarms, access to the notebook folder and Syncthing would need solving.
* **Stores and repositories** — Flathub, winget, AUR and Homebrew: the manifests are ready in
  `packaging/` (`scripts/store-manifests.py` per release, packaging/STORES.md); left is the owner's
  part — submitting them (Flathub once the KDE runtime 6.12 is stable there, and the app id's
  question with Flathub; a winget PR; the AUR account; an own Homebrew tap), and trying them on
  real Windows, Arch and Homebrew. Google Play: the app for it is
  ready in the repository (docs/GOOGLE_PLAY.md); left is the owner's part in Play Console — the
  developer account, the closed test (12 testers, 14 days), the declarations (the foreground
  service's video), the first upload — and registering the GitHub/F-Droid app for Android's
  developer verification.
* **More interface languages** — beyond English, Polish and German, each the same way
  (i18n/README.md "A new language": the list in `src/core/dates/languages.h`, the catalogue, dates
  and calculator words, the documentation and sample notebooks).
* **German: what is still English** — the Android widgets, alarm screen and notification channels
  (`android/res/values-de`, `WidgetDates.kt`, `WidgetSnapshot.localeOf`); German words in the
  query language and in automation's priority words; a German spelling dictionary and OCR data in
  the builds; the store texts (`fastlane/metadata/android/de/`); built-in folder names
  (Extensions, Flashcards, AI) and properties' keys stay English under a German interface.

### Windows

* **Signed files** — the installer and programs signed with a certificate, without the SmartScreen
  warning; then remove the "(test version)" label (docs/WINDOWS.md).
* **Feedback on the desktop version** — collect it from the tester (who will look at it later).
* **A page renamed into a folder refused once on a Windows runner** (`tst_sync_folders`
  `manyPagesMovedAtOnce`; asked again a few times there now, a lasting refusal skips with the vault's
  reason, which the Windows job prints as a "test note" in its log). Likely the cause of the mass
  move that "changed nothing", found 2026-11-28: a settling sync of 1 500 files outlasted the test
  helper's 20 s wait on a stalled runner and was still renaming when the test went on (synctest.h
  `runSync` now waits for it); a refusal that went away is noted too now ("a rename refused N
  time(s), then done"): once Windows runs show none, drop the retry.

### Performance

Details in docs/PERFORMANCE.md, "Next steps":
* **Ready at once: what is left** (docs/PERFORMANCE.md "Ready at once") — a PDF and an encrypted page
  are not kept as pages left (the password and the text go with the view): kept, they would need a
  "locked again when left" state of their own;
  the desktop's low-memory check (`platform::systemMemoryLow()`,
  asked every 30 s) tried under real memory pressure; the start's GUI stalls timed on a quiet
  machine, and the same on a real phone;
* measuring the bottom navigation's views built in the background after the notebook opens
  (docs/PERFORMANCE.md "Built ahead"; the desktop's stalls while they are built in "Measured on
  the desktop", 2026-11-28): start-up time, frame times while they are built and memory on a phone
  and a Raspberry Pi;
* the browser's first load without a ready index (11–16 % longer
  than before wave 5; 2026-11-28 on the desktop: "index ready" 2.6–2.7 s for 1 000 notes, the
  Journal's change no part of it — docs/PERFORMANCE.md "L1c, first part") and measuring indexing on a Raspberry Pi and a phone (L1c; the Journal and
  the vault's bookkeeping left the loading on 2026-11-28, docs/PERFORMANCE.md "L1c, first part");
* measuring the refresh of lists after saving (tasks, calendar, reminders, queries) on a Raspberry
  Pi (before the change 0.95 s, target < 0.2 s) and lowering its baseline row in
  tests/bench/baselines/pi.csv (L3b);
* measuring the faster undo on a Raspberry Pi (before the change 214 ms, target < 50 ms) and
  recording its baseline row in tests/bench/baselines/pi.csv — until then the performance check
  on the Pi skips it (L5b);
* measuring the sync that reads no unchanged note on a Raspberry Pi (before the change 1.35 s for
  5000 files) and lowering the `syncNoChanges` and `blockDocOps … keystroke` baseline rows in
  tests/bench/baselines (laptop.csv, pi.csv) in a quiet window (L4, L12 done on 2026-11-15);
* measuring typing in source mode (Ctrl+E) on a long page in the app on a phone and a Raspberry
  Pi (`tests/bench/app` scenario `source-typing`; docs/PERFORMANCE.md "Source mode: one edit, not
  the page": on the laptop a keystroke's handling went from 6 to 1.6 ms at 500 KB, Enter from 20
  to 1.8 ms);
* precompiled headers in the Windows build (cmake/BrulionPch.cmake: on for Clang on Linux, Android
  and the browser since 2026-11-28, "Build times" in docs/PERFORMANCE.md): build and measure them
  in CI with the job's ccache (MSVC's `/Yc` / `/Yu` from ccache 4.10 on) — a cold build of 86
  minutes whose cache must not push main's out before a release;
* measuring the QML code compiled for size (`-Oz`) on a real phone against a build with
  `-DBRULION_QML_CODE_FOR_SIZE=OFF`: journal scrolling, opening a long page, the views — on the
  desktop no slowdown was measurable (L20b);
* **Pictures and memory: what is left** (docs/PERFORMANCE.md "Pictures and memory") — measuring a
  page of photos on a real phone (PSS, and whether one screen of reach around the view is more
  than a phone needs); the copy of every shown picture Qt Quick keeps in main memory beside its
  texture (half of what a shown picture takes where textures are main memory too: phones,
  integrated graphics) — needed to make textures again (docs/PERFORMANCE.md "The decoded copy
  beside the texture"): a provider that decodes again in `createTexture()` would drop it, at the
  price of decoding every shown picture on each rebuild; measure its share on a phone first; canvas cards and extension pages hold their pictures as before (they are
  small or few); the journal's kept days hold theirs for 30 s after the view is left; `NearView`
  looks at every picture frame of a scrolling list once per frame (one `mapRectToScene` each: 6 %
  of the GUI thread's instructions while a page of forty photos scrolls; frames that move nothing
  look at none since 2026-11-28) — for pages of hundreds of pictures, only the frames within the
  list's reach (rows in order: a binary search by their place);
* **Memory: what is left** (docs/PERFORMANCE.md "Memory: only what is in use") — a real phone:
  PSS in use and in the background, the kept views and the away rules there, and whether a hidden
  window's graphics can be released on Android (`MemoryPolicy.setReleasesGraphics`, Linux only so
  far); the program's own pages let go of on a real phone (`platform::releaseProgramPages()`: on the
  emulator 33 MB, docs/PERFORMANCE.md "Memory: only what is in use"; the system trims cached apps
  by itself on recent versions — what is left of ours there); how much of a start the functions' order keeps from being resident on Android (laid out by
  `cmake/startup-order.txt` since 2026-11-28 — it takes the Linux file, 92 % of whose names its
  libbrulion has, the others carry the NDK's `std::__ndk1`; the AppImage, linked by lld since then:
  the program's resident code −31 %, docs/PERFORMANCE.md); the
  order file is written by hand (`scripts/startup-order.py` before a release; the AppImage jobs warn
  when under 90 % of its names are left, not when the start runs new functions); every image plugin
  still loaded by Atrament's picture cache, a drawing's backdrop and render, and Paper's import
  (they guess the format or ask `supportedImageFormats()`: picturesize.h `canReadImageFormat`
  instead, docs/PERFORMANCE.md "One image plugin for a picture"); poppler and
  what it brings are linked, not loaded with the first PDF (measured 2026-11-28 on the desktop's
  Release build after a start of the sample notebook: poppler, poppler-qt6, NSS, NSPR, curl,
  OpenJPEG, lcms2 and libtiff map 1.2 MB, 0.6 MB of it private — a plugin loaded with the first
  PDF needs its own place in the Nix package, the AppImage and the tests' builds); Qt Wayland keeps a picture of the whole window for its own title bar
  where the compositor draws none (GNOME: 4 MB at 1280 × 800, 33 MB on a 4K screen); fewer
  allocator arenas on the Raspberry Pi (the desktop, 2026-11-28: −10 to −21 MB, +5.6 % CPU while
  indexing, no later `ready`; docs/PERFORMANCE.md "Measured on the desktop") — then
  `mallopt(M_ARENA_MAX, 2)` on Linux, or not;
* **File dialogs — check by hand**: Windows (Open/Save in import, export, "Image…" and the event
  log), AppImage in a real GNOME and KDE session (the portal dialog; without a desktop session
  checked only with xdg-desktop-portal-gtk under Xvfb), Android with Google Drive (import and
  "Save…"), the browser on a phone (several files at once);
* **Graph — check by hand and measure on a phone** (layout on a worker thread and drawing through
  the graphics card done, L16b): on a real phone with a large notebook panning, zooming and
  dragging pages while the layout runs; Windows with a graphics card (Direct3D 11) and the browser
  on a phone; measuring on a Raspberry Pi (software rendering) and in the Android emulator.
