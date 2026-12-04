//! [`EditorHost`] — the contract between the editor and the rest of the app (`editorhost.h` and
//! `queryhost.h`): the editor never touches the notebook, the index or the platform itself;
//! everything goes through a host. The shell implements it for the real app; the tests use the
//! in-memory [`crate::fake_host::FakeEditorHost`].
//!
//! Every method takes `&self` (a host keeps its state behind interior mutability): rendering asks
//! the host from inside the renderer's callbacks while the editor holds the host shared
//! (`Rc<dyn EditorHost>`).
//!
//! The C++ host's signals are [`HostEvent`]s: whoever owns the host and the editors hands each one
//! to the editors ([`crate::controller::PageController::handle_host_event`]).
//!
//! What modules not yet in Rust answer (`index`: links, block ids, tags, property keys, queries;
//! `notebook`: task clocks elsewhere) comes through here as plain data.
//!
//! # Differences
//!
//! * `QVariantMap`/`QVariantList` results with a fixed shape are typed structs (fields: the
//!   map's keys in snake_case); open-ended ones (the vault configuration, routes, query results)
//!   are [`ValueMap`]s, `QVariantMap`'s equivalent.
//! * "" for "none" is `None` ([`EditorHost::resolve_link`], [`EditorHost::block_text`] keep `""`
//!   where the C++ API compares strings).
//! * `writeIfUnchangedAsync`'s callback is a ticket: [`EditorHost::write_if_unchanged_async`]
//!   answers at once or later through [`EditorHost::take_write_result`], announced by
//!   [`HostEvent::WritesCompleted`].
//! * `taskIndex()` (a `VaultIndex *`) is the questions the editor asks it:
//!   [`EditorHost::task_dependency`], [`EditorHost::has_task_index`], [`EditorHost::has_task_id`],
//!   [`EditorHost::first_task_with_id`], [`EditorHost::running_clock_paths`],
//!   [`EditorHost::task_relations`], [`EditorHost::dependency_candidates`] (asked only when
//!   [`EditorHost::has_task_index`]).
//! * Files outside the notebook that the C++ editor opens itself (`QFile` for a table's CSV) and
//!   the browser's file picker and download (`platform::wasm`) are the host's (R7):
//!   [`EditorHost::write_user_file`], [`EditorHost::read_user_file`],
//!   [`EditorHost::download_file`], [`EditorHost::pick_file`] with [`HostEvent::FilesPicked`].

use std::collections::{BTreeMap, HashMap};

use brulion_markdown::{
    LinkPartTarget, MacroSpan, MacroView, MacroViewState, PageIcon, TagStyle, TaskDependencyView,
    Value,
};

use crate::inputrules::InputRule;

/// `QVariantMap`'s equivalent (ordered by key, as `QMap`).
pub type ValueMap = BTreeMap<String, Value>;

/// Result of [`EditorHost::write_if_unchanged`] (`EditorHost::WriteResult`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteResult {
    Written,
    /// The file holds another text than the one expected: nothing was written.
    Changed,
    Failed,
}

/// What [`EditorHost::write_if_unchanged_async`] did with a write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsyncWrite {
    /// Done before the call returned.
    Done(WriteResult),
    /// In flight: [`EditorHost::take_write_result`] gives its result once
    /// [`HostEvent::WritesCompleted`] said so (or after [`EditorHost::wait_for_writes`]).
    Pending(u64),
}

/// The host's signals (`EditorHost`'s `Q_SIGNALS`).
#[derive(Debug, Clone, PartialEq)]
pub enum HostEvent {
    /// A file changed outside this editor (sync, another editor or view, an import).
    FileChanged(String),
    /// Write what editors hold, now (a backup, the notebook-wide replace is about to read).
    SaveOpenEditorsRequested,
    /// A restore moves `path` (a file or a folder) to the trash on purpose: an editor showing it
    /// drops its edits and writes nothing back.
    EditsDiscarded(String),
    /// The index changed (link targets, block texts, tags may render differently).
    IndexChanged,
    /// The picture from the internet at the URL (as written) changed state; "" — all of them.
    WebPictureChanged(String),
    /// The thumbnails of the PDF at the vault path changed.
    PdfThumbnailChanged(String),
    /// What macros show changed.
    MacrosChanged,
    /// The styles of blocks by tag changed.
    TagStylesChanged,
    /// Writes of [`EditorHost::write_if_unchanged_async`] finished: their results wait in
    /// [`EditorHost::take_write_result`].
    WritesCompleted,
    /// The browser's picker of [`EditorHost::pick_file`] (`ticket`) closed: the files picked,
    /// none when cancelled (the C++: the `openFiles` callback).
    FilesPicked { ticket: u64, files: Vec<PickedFile> },
}

/// Where a task is (`notebook::TaskPlace`'s path and line).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TaskPlace {
    pub path: String,
    /// The task block's first line.
    pub line: usize,
}

/// What changed in the index since a version (`IndexChanges`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IndexChanges {
    /// False when the log does not reach back to that version: every note changed.
    pub complete: bool,
    /// Notes whose parse or link resolution changed, sorted.
    pub notes: Vec<String>,
    /// A note or an attachment was added, removed or renamed, or aliases changed.
    pub names: bool,
}

/// A page completion for `[[` (`suggestPages`' rows: `{path, title, alias?, folder}`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageSuggestion {
    pub path: String,
    pub title: String,
    /// The alias that matched; `None` when the title did.
    pub alias: Option<String>,
    pub folder: String,
}

/// A block completion for `((` (`{path, line, text, blockId?}`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BlockSuggestion {
    pub path: String,
    pub line: usize,
    pub text: String,
    pub block_id: String,
}

/// A tag completion for `#` (`{tag, count, kind, path?, title?, folder?}`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TagSuggestion {
    /// The name to write, without `#`.
    pub tag: String,
    /// Tagged blocks.
    pub count: usize,
    /// "tag": in use | "page": a page no tag names yet.
    pub kind: String,
    /// The page it names (path, title, folder), when there is one.
    pub page: Option<(String, String, String)>,
}

/// A page-property key of the notebook (`propertyKeys()`: `{key, count, type}`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PropertyKeyInfo {
    pub key: String,
    /// Notes with it.
    pub count: usize,
    /// `markdown::propertyTypeName` of its most common non-empty values; "" when only empty ones.
    pub type_name: String,
}

/// A value written for a page property (`propertyValues()`: `{value, count}`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PropertyValueCount {
    pub value: String,
    pub count: usize,
}

/// A template (`templates()`: `{path, title}`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TemplateInfo {
    pub path: String,
    pub title: String,
}

/// A macro the extensions offer for `{{` (`{title, subtitle, insertText, hint, icon?}`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MacroSuggestion {
    pub title: String,
    pub subtitle: String,
    pub insert_text: String,
    pub hint: String,
    /// Lucide icon name; "": the puzzle.
    pub icon: String,
}

/// A view of an extension a ```` ```view ```` block can show (`{source, title, icon}`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EmbeddableView {
    pub source: String,
    pub title: String,
    pub icon: String,
}

/// A picture from the internet as the host has it (`webPicture()`'s map).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WebPicture {
    /// "ask" | "loading" | "ready" | "failed".
    pub state: String,
    /// Ready: a local URL of the cached picture.
    pub url: String,
    /// Ready: its picture format as the cache stores it ("png", "svg").
    pub format: String,
    /// Ready: its size when known.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Failed: a sentence for the user.
    pub error: String,
}

/// A PDF page's thumbnail (`pdfThumbnail()`'s map).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PdfThumbnail {
    /// "loading" | "ready" | "failed" | "unsupported".
    pub state: String,
    pub url: String,
    pub width: u32,
    pub height: u32,
    /// The PDF's page count, 0 unknown.
    pub pages: u32,
    pub page_width: f64,
    pub page_height: f64,
    pub error: String,
    pub locked: bool,
}

/// The editor's host (`EditorHost` + `QueryHost`). Defaults are the C++ defaults.
pub trait EditorHost {
    // --- Files -----------------------------------------------------------------------------
    /// Current content of a notebook file; `None` when missing.
    fn read(&self, path: &str) -> Option<String>;
    /// Save content (the host makes it atomic, records history, updates the index).
    fn write(&self, path: &str, content: &str) -> bool;
    /// Save `content` only when the file still holds `expected` or does not exist.
    fn write_if_unchanged(&self, path: &str, content: &str, expected: &str) -> WriteResult {
        if let Some(current) = self.read(path)
            && current != expected
        {
            return WriteResult::Changed;
        }
        if self.write(path, content) {
            WriteResult::Written
        } else {
            WriteResult::Failed
        }
    }
    /// `writeIfUnchanged()` whose work may run elsewhere. Default: at once.
    fn write_if_unchanged_async(&self, path: &str, content: &str, expected: &str) -> AsyncWrite {
        AsyncWrite::Done(self.write_if_unchanged(path, content, expected))
    }
    /// The result of the pending write `ticket`, once it finished (taken: asked once).
    fn take_write_result(&self, _ticket: u64) -> Option<WriteResult> {
        None
    }
    /// Wait for the writes `write_if_unchanged_async` started: their results are there after it.
    fn wait_for_writes(&self) {}
    /// True when the file is known to hold `text` without reading it.
    fn holds_text(&self, _path: &str, _text: &str) -> bool {
        false
    }
    /// `saveOpenEditorsRequested()`: editors elsewhere write what they hold now (a notebook-wide
    /// or stream-wide replace is about to read the files). Default: nothing to tell.
    fn request_save_open_editors(&self) {}
    /// An editor shows `path` now / no longer.
    fn editor_opened(&self, _path: &str) {}
    fn editor_closed(&self, _path: &str) {}

    // --- Index-backed helpers --------------------------------------------------------------
    fn suggest_pages(&self, prefix: &str, limit: usize) -> Vec<PageSuggestion>;
    fn suggest_blocks(&self, text: &str, limit: usize) -> Vec<BlockSuggestion>;
    fn suggest_tags(&self, prefix: &str, limit: usize) -> Vec<TagSuggestion>;
    fn property_keys(&self) -> Vec<PropertyKeyInfo> {
        Vec::new()
    }
    fn property_values(&self, _key: &str, _prefix: &str, _limit: usize) -> Vec<PropertyValueCount> {
        Vec::new()
    }
    /// Resolve a wiki-link target seen from `from_path`; "" when unresolved.
    fn resolve_link(&self, target: &str, from_path: &str) -> String;
    /// The icon of the note at `path`.
    fn page_icon(&self, _path: &str) -> PageIcon {
        PageIcon::default()
    }
    /// The shortest wiki-link target that reaches `path` from `from_path`. Default: the title
    /// when `resolve_link` takes it to `path`, else the path without .md.
    fn link_target(&self, path: &str, from_path: &str) -> String {
        let stem = if path.len() >= 3 && path[path.len() - 3..].eq_ignore_ascii_case(".md") {
            &path[..path.len() - 3]
        } else {
            path
        };
        let title = match stem.rfind('/') {
            Some(slash) => &stem[slash + 1..],
            None => stem,
        };
        if self.resolve_link(title, from_path) == path {
            title.to_owned()
        } else {
            stem.to_owned()
        }
    }
    /// What parent part `part` (1-based) of the page-link target opens; `None` when the target
    /// does not split (or the host does not know parts).
    fn link_part(&self, _target: &str, _part: usize, _from_path: &str) -> Option<LinkPartTarget> {
        None
    }
    /// Text of the block with this id; "" when unknown.
    fn block_text(&self, block_id: &str) -> String;
    /// A block somewhere in the notebook has this id. Default: `block_text` is not "".
    fn block_id_taken(&self, block_id: &str) -> bool {
        !self.block_text(block_id).is_empty()
    }
    /// Text of the block a `[[Page#^id]]` link to the page at `path` leads to.
    fn linked_block_text(&self, _path: &str, block_id: &str) -> String {
        self.block_text(block_id)
    }
    /// Complete the index now.
    fn finish_indexing(&self) {}
    /// Id of the block at `line` of `path`, writing ` ^id` into that file when missing.
    fn ensure_block_id(&self, path: &str, line: usize) -> String;
    fn templates(&self) -> Vec<TemplateInfo>;

    // --- Tasks -----------------------------------------------------------------------------
    /// The host has an index for what tasks show of other notes (`taskIndex() != nullptr`).
    fn has_task_index(&self) -> bool {
        false
    }
    /// The task carrying `🆔 id` (`taskDependencyResolver(taskIndex())`).
    fn task_dependency(&self, _id: &str) -> Option<TaskDependencyView> {
        None
    }
    /// The index's identity and version (`taskIndex()`'s `serial()`, `version()`); `None`: the
    /// host has no index (every index change renders everything again).
    fn index_state(&self) -> Option<(u64, i64)> {
        None
    }
    /// What changed in the index since `version` (`VaultIndex::changesSince`).
    fn index_changes_since(&self, _version: i64) -> IndexChanges {
        IndexChanges::default()
    }
    /// The "Log task status changes" setting.
    fn task_status_history(&self) -> bool {
        false
    }
    /// The index knows a task carrying `🆔 id` (`VaultIndex::hasTaskId`).
    fn has_task_id(&self, _id: &str) -> bool {
        false
    }
    /// The first task carrying `🆔 id` (`notebook::firstTaskWithId`): where it is.
    fn first_task_with_id(&self, _id: &str) -> Option<TaskPlace> {
        None
    }
    /// The notes with a running task clock (`notebook::runningClockPlaces`' paths).
    fn running_clock_paths(&self) -> Vec<String> {
        Vec::new()
    }
    /// What a task's menu shows of its relations (`notebook::taskRelations(index, path, line)`:
    /// `{isTask, id, blocked, blocking, cycle, missing, dependsOn, dependents, clockRunning, …}`).
    fn task_relations(&self, _path: &str, _line: usize) -> ValueMap {
        ValueMap::new()
    }
    /// The dependency picker's tasks (`notebook::dependencyCandidates`): open tasks whose text
    /// holds every word of `text`, the task at `exclude_path`:`exclude_line` and those it waits
    /// for left out; `[{path, line, text, title, id, status, open}]`, at most `limit`.
    fn dependency_candidates(
        &self,
        _text: &str,
        _exclude_path: &str,
        _exclude_line: Option<usize>,
        _limit: usize,
    ) -> Vec<ValueMap> {
        Vec::new()
    }

    // --- Assets ----------------------------------------------------------------------------
    /// URL the UI can load an attachment from; "" when there is none.
    fn asset_url(&self, path: &str) -> String;
    fn drawing_url(&self, path: &str, _dark: bool) -> String {
        self.asset_url(path)
    }
    fn asset_pixel_size(&self, _path: &str) -> Option<(u32, u32)> {
        None
    }
    /// This device can decode the picture at `path` (by its format).
    fn can_decode_picture(&self, path: &str) -> bool {
        self.can_decode_format(path)
    }
    /// This device has a decoder for the picture format the file name `file_name` names
    /// (`canDecodePictureFormat`: Qt's image plugins). Default: the formats every build of the
    /// app reads.
    fn can_decode_format(&self, file_name: &str) -> bool {
        matches!(
            crate::picture::picture_format_name(file_name)
                .to_lowercase()
                .as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "svg" | "webp" | "ico"
        )
    }
    /// The build has the app icon `name` (`:/icons/<name>.svg`): page icons of other apps'
    /// sets show nowhere otherwise. Default: yes.
    fn has_app_icon(&self, _name: &str) -> bool {
        true
    }
    fn is_drawing(&self, _path: &str) -> bool {
        false
    }
    fn drawing_size(&self, _path: &str) -> Option<(u32, u32)> {
        None
    }
    /// Store pasted or dropped bytes in the attachments folder; returns the new vault path.
    fn save_attachment(&self, file_name: &str, data: &[u8]) -> String;
    fn import_attachment(&self, file_name: &str, data: &[u8]) -> String {
        self.save_attachment(file_name, data)
    }
    fn discard_import(&self, _path: &str) {}

    // --- Files of the device (dropped, pasted or picked; a voice note's recording) ---------------
    /// The bytes of a file of the device: a local path, or an Android `content://` document's
    /// URL as text (what `QFile` opens: `fileSystemPath`); `None` when it cannot be read or is
    /// larger than `max_bytes`. Default: none (the crate reads no file, R7).
    fn read_local_file(&self, _file: &str, _max_bytes: u64) -> Option<Vec<u8>> {
        None
    }
    /// The file of the device exists (`QFileInfo::isFile`). Default: no.
    fn local_file_exists(&self, _file: &str) -> bool {
        false
    }
    /// Remove a file of the device (a recording once it is stored in the notebook). Default:
    /// nothing.
    fn remove_local_file(&self, _file: &str) {}
    /// `importAttachment(QUrl, maxBytes)`: a picked local file (`file://`) or Android document
    /// (`content://`) by its URL; a file inside the notebook is used where it is (its vault path,
    /// no copy), others are read (at most `max_bytes`) and imported as
    /// [`EditorHost::import_attachment`]. "" when it cannot be read or stored. Default: read
    /// ([`EditorHost::read_local_file`]) and imported by its name.
    fn import_attachment_file(&self, url: &str, max_bytes: u64) -> String {
        let parsed = brulion_qurl::Url::new(url);
        let fs_path = if parsed.is_local_file() {
            parsed.to_local_file()
        } else {
            url.to_owned()
        };
        if fs_path.is_empty() {
            return String::new();
        }
        let Some(data) = self.read_local_file(&fs_path, max_bytes) else {
            return String::new();
        };
        let mut name = brulion_util::paths::basename(&fs_path).to_owned();
        if name.is_empty() {
            name = brulion_util::paths::basename(&parsed.path_decoded()).to_owned();
        }
        if data.is_empty() {
            String::new()
        } else {
            self.import_attachment(&name, &data)
        }
    }
    /// The browser's file picker (WebAssembly; `platform::wasm::openFiles`): several files at
    /// once, `name_filters` as a file dialog's ("Pictures (*.png …)"; none: any file), files above
    /// `max_file_bytes` and those past `max_total_bytes` in all skipped. The host answers later
    /// with [`crate::controller::PageController::browser_files_picked`]. False where there is no
    /// such picker (everywhere but the browser). Default: false.
    fn open_files_in_browser(
        &self,
        _name_filters: &[String],
        _max_file_bytes: u64,
        _max_total_bytes: u64,
    ) -> bool {
        false
    }

    // --- Pictures from the internet ----------------------------------------------------------
    fn web_picture(&self, _url: &str) -> WebPicture {
        WebPicture {
            state: "ask".into(),
            ..WebPicture::default()
        }
    }
    fn load_web_picture(&self, _url: &str, _for_download: bool) {}
    /// The cached bytes of a ready picture and its format.
    fn web_picture_data(&self, _url: &str) -> Option<(Vec<u8>, String)> {
        None
    }

    // --- PDFs -------------------------------------------------------------------------------
    fn pdf_thumbnail(&self, _path: &str, _page: u32) -> PdfThumbnail {
        PdfThumbnail {
            state: "unsupported".into(),
            ..PdfThumbnail::default()
        }
    }
    fn pdf_viewable(&self) -> bool {
        false
    }
    fn open_in_other_app(&self, _path: &str) -> bool {
        false
    }

    // --- Context ---------------------------------------------------------------------------
    /// The local wall-clock time now (the C++: `QDateTime::currentDateTime()`; R7: the crate
    /// reads no clock).
    fn now(&self) -> jiff::civil::DateTime;

    /// Vault configuration (journalsFolder, journalFileFormat, attachmentsFolder,
    /// templatesFolder, defaultReminderTime "HH:mm", weekStartsOn 1..7, journalMode / pageMode).
    fn vault_config(&self) -> ValueMap;

    // --- Clipboard -------------------------------------------------------------------------
    /// The text/html flavour of copied blocks; "" when the host cannot render it.
    fn render_html(&self, _markdown: &str, _from_path: &str) -> String {
        String::new()
    }
    /// Pasted HTML as Markdown; "" when the host cannot convert it.
    fn html_to_markdown(&self, _html: &str) -> String {
        String::new()
    }

    // --- Macros and template variables of extensions ----------------------------------------
    fn renders_macros(&self) -> bool {
        false
    }
    fn macro_view(&self, _macro_span: &MacroSpan, _path: &str) -> MacroView {
        MacroView {
            state: MacroViewState::Unknown,
            ..MacroView::default()
        }
    }
    fn suggest_macros(&self, _prefix: &str, _limit: usize) -> Vec<MacroSuggestion> {
        Vec::new()
    }
    fn embeddable_views(&self) -> Vec<EmbeddableView> {
        Vec::new()
    }
    fn template_variable(
        &self,
        _extension: &str,
        _name: &str,
        _arguments: &str,
        _context: &ValueMap,
    ) -> Option<String> {
        None
    }

    // --- Input rules and styles of blocks by tag ---------------------------------------------
    fn input_rules(&self) -> Vec<InputRule> {
        Vec::new()
    }
    /// By the tag in lower case (NFC, without '#').
    fn tag_styles(&self) -> HashMap<String, TagStyle> {
        HashMap::new()
    }

    // --- Navigation ------------------------------------------------------------------------
    /// Open a route ({view: "page", path, line?, blockId?} …); `new_pane`: side panel / tab.
    fn navigate(&self, route: &ValueMap, new_pane: bool);
    /// Open an external http(s)/mailto link with the platform handler.
    fn open_url(&self, url: &str);

    // --- QueryHost -------------------------------------------------------------------------
    /// The host runs queries and changes tasks in other files (an `EditorHost` that is a
    /// `QueryHost`).
    fn queries_available(&self) -> bool {
        false
    }
    /// A ```` ```query ```` source with a `view:` (`parseQuery(source).view != None`: the
    /// index module's parser).
    fn query_has_view(&self, _source: &str) -> bool {
        false
    }
    /// A ```` ```dataview ```` source that is a CALENDAR (`dataview::isCalendarQuery`).
    fn is_calendar_query(&self, _source: &str) -> bool {
        false
    }
    fn run_query(&self, _source: &str, _current_path: &str) -> ValueMap {
        ValueMap::new()
    }
    fn run_dataview(&self, _source: &str, _current_path: &str) -> ValueMap {
        ValueMap::new()
    }
    fn evaluate_dataview(&self, _expression: &str, _current_path: &str) -> ValueMap {
        ValueMap::new()
    }
    fn run_view(
        &self,
        _language: &str,
        _source: &str,
        _current_path: &str,
        _state: &ValueMap,
    ) -> ValueMap {
        ValueMap::new()
    }
    /// Write a task's new status into another file; whether it changed.
    fn set_task_status(&self, _path: &str, _line: usize, _status: &str) -> bool {
        false
    }

    // --- Files the user picks (outside the notebook) -----------------------------------------
    /// Write `data` to a file the user chose (a local file's URL, or a `content://` document on
    /// Android: the C++ opens `QFile` on the local path or the URL itself): the table's "Save as
    /// CSV…". False when it could not be written whole.
    fn write_user_file(&self, _url: &str, _data: &[u8]) -> bool {
        false
    }
    /// The bytes of a file the user chose (as above): the editor's "/Table from CSV…". `None` when
    /// it cannot be opened or holds more than `max_bytes`.
    fn read_user_file(&self, _url: &str, _max_bytes: u64) -> Option<Vec<u8>> {
        None
    }
    /// The browser only: `data` to the user as a file named `file_name` (its save picker or a
    /// download: `platform::wasm::saveFile`). False elsewhere.
    fn download_file(&self, _data: &[u8], _file_name: &str) -> bool {
        false
    }
    /// The browser only: its file picker for one file (`filter`: Qt's "Name (*.a *.b)"), a file
    /// above `max_bytes` not read (`platform::wasm::openFiles`). A ticket the answer names
    /// ([`HostEvent::FilesPicked`], once the user picked or cancelled); `None` elsewhere.
    fn pick_file(&self, _filter: &str, _max_bytes: u64) -> Option<u64> {
        None
    }
}

/// A file the browser's picker gave (`platform::PickedFile`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PickedFile {
    /// As the browser reports it.
    pub name: String,
    /// Its bytes; `None` when it was not read (too large: `tooLarge` / `overTotal`).
    pub data: Option<Vec<u8>>,
}

/// The file name, without ".svg", of a new drawing on page `page` of the PDF `name` ("Lecture 3
/// p. 4"), or on the picture `name` when `page` is 0 ("Plan (drawing)"): the editor's "Drawing on
/// a picture or PDF…" and the PDF viewer's "Draw on this page" name them alike
/// (`EditorHost::drawingFileNameOn`; the English source text of its translations).
pub fn drawing_file_name_on(name: &str, page: i32) -> String {
    // (Both at once in the C++'s `arg`: a name with "%1" in it keeps it.)
    if page > 0 {
        format!("{name} p. {page}")
    } else {
        format!("{name} (drawing)")
    }
}

/// A string value of a [`ValueMap`] ("" when missing or not text: `QVariant::toString()`).
pub fn map_str(map: &ValueMap, key: &str) -> String {
    map.get(key).map(Value::to_qstring).unwrap_or_default()
}
