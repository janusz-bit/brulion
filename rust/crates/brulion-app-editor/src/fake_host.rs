//! [`FakeEditorHost`] — the in-memory [`EditorHost`] of the tests and the playground
//! (`fakeeditorhost.cpp`): files in a map, suggestions, link resolution and block ids computed by
//! parsing those files with `brulion-markdown`, attachments in memory, navigation recorded, the
//! host's signals queued as [`HostEvent`]s ([`FakeEditorHost::take_events`]). Its vault
//! configuration has the app's defaults except the note modes: `pageMode` is "outline" here.
//!
//! # Differences
//!
//! * The C++ fake answers link targets, link parts, page icons, property keys and values and the
//!   ```` ```query ```` results from the real `VaultIndex` (the `index` module, not in Rust yet):
//!   here a link target is the shortest suffix of the file's path (without `.md`) a wiki link
//!   can hold that reaches it among the files and attachments by name (notes by their title,
//!   attachments by their file name, the shortest path first; `VaultIndex::linkTarget`'s rule,
//!   not its whole name table), "" for a file not there; link parts are unknown (every part
//!   new), page icons are read from the target note's properties, property keys and values are
//!   counted from the files as `VaultIndex::propertyKeys()` / `propertyValues()` count them
//!   (index/properties.cpp ported: spellings and types by note, most used first, ties in
//!   `compare_names` order), the task questions of the index are answered from the files
//!   (`taskRelations` gives `isTask`, `id` and `blocked` only), a test may set link targets and
//!   parts ([`FakeEditorHost::set_link_target`], [`FakeEditorHost::set_link_part`]), and the
//!   host runs no queries ([`EditorHost::queries_available`] is false; task statuses of other
//!   files are written).
//! * `indexChanged()` once per event-loop turn is [`HostEvent::IndexChanged`] queued once until
//!   taken.
//! * Assets have no files: their URL is `asset:<path>` (the C++ writes them to a temporary
//!   folder); pictures from the internet are fetched when [`FakeEditorHost::complete_fetches`]
//!   runs (the C++: the next turn of the event loop), their URL `webcache:<n>.<format>`. What the
//!   C++ editor reads of those files (`picturesize.h`, the default `isDrawing` / `drawingSize`)
//!   the fake answers from the bytes it holds: [`EditorHost::asset_pixel_size`] (the picture's
//!   header, an SVG's root `width` / `height` / `viewBox` in pixels — not Qt's SVG reader with
//!   its units), the size of a ready picture from the internet, [`EditorHost::is_drawing`] and
//!   [`EditorHost::drawing_size`].
//! * Files of the device (drops, pickers, recordings) are a map too
//!   ([`FakeEditorHost::set_local_file`]), read through [`EditorHost::read_local_file`].
//! * `htmlToMarkdown` (QTextDocument's Markdown writer) is not ported: the conversions a test
//!   sets ([`FakeEditorHost::set_html_to_markdown`], QTextDocument's output for that HTML), ""
//!   for any other HTML.
//! * Files outside the notebook (a table's CSV saved or read; the C++ editor uses `QFile` and the
//!   tests a temporary folder) are in memory by URL: written only into folders the test made
//!   known ([`FakeEditorHost::add_user_folder`]). The browser's picker and download work after
//!   [`FakeEditorHost::set_browser`]; the test answers a pick ([`FakeEditorHost::answer_pick`]).
//! * Maps are ordered by path (the C++'s `QHash` order is arbitrary; the C++ sorts where it
//!   matters).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use brulion_markdown::{
    BlockKind, LinkPartTarget, MacroSpan, MacroView, MacroViewState, PageIcon, StatusLogOptions,
    TagStyle, TaskStatus, Value,
};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::blocktext;
use crate::host::{
    AsyncWrite, BlockSuggestion, EditorHost, EmbeddableView, HostEvent, MacroSuggestion,
    PageSuggestion, PdfThumbnail, PropertyKeyInfo, PropertyValueCount, TagSuggestion, TaskPlace,
    TemplateInfo, ValueMap, WebPicture, WriteResult,
};
use crate::inputrules::InputRule;

#[derive(Debug, Clone)]
struct PendingWrite {
    ticket: u64,
    path: String,
    content: String,
    expected: String,
}

/// The in-memory host (see the module docs).
#[derive(Debug)]
pub struct FakeEditorHost {
    files: RefCell<BTreeMap<String, String>>,
    assets: RefCell<BTreeMap<String, Vec<u8>>>,
    events: RefCell<Vec<HostEvent>>,
    index_pending: Cell<bool>,
    write_count: Cell<usize>,
    cas_refusals: Cell<usize>,
    fail_writes: Cell<bool>,
    defer_writes: Cell<bool>,
    pending_writes: RefCell<Vec<PendingWrite>>,
    write_results: RefCell<HashMap<u64, WriteResult>>,
    next_ticket: Cell<u64>,
    written: RefCell<Vec<String>>,
    last_route: RefCell<Option<(ValueMap, bool)>>,
    opened_urls: RefCell<Vec<String>>,
    now: RefCell<String>,
    page_mode: RefCell<String>,
    journal_mode: RefCell<String>,
    task_status_history: Cell<bool>,
    task_edits: Cell<usize>,
    input_rules: RefCell<Vec<InputRule>>,
    tag_styles: RefCell<HashMap<String, TagStyle>>,
    macros_on: Cell<bool>,
    macro_views: RefCell<HashMap<String, MacroView>>,
    macro_asks: Cell<usize>,
    embeddable_views: RefCell<Vec<EmbeddableView>>,
    variables: RefCell<HashMap<String, String>>,
    discarded: RefCell<Vec<String>>,
    asset_asks: RefCell<HashMap<String, usize>>,
    undecodable: RefCell<Vec<String>>,
    web_sources: RefCell<HashMap<String, Vec<u8>>>,
    web_states: RefCell<HashMap<String, String>>,
    web_files: RefCell<HashMap<String, String>>,
    web_in_flight: RefCell<Vec<(String, usize)>>,
    web_shown: Cell<bool>,
    web_fetches: Cell<usize>,
    web_data_urls: Cell<bool>,
    local_files: RefCell<BTreeMap<String, Vec<u8>>>,
    pdf_viewable: Cell<bool>,
    pdf_thumbnails: RefCell<HashMap<String, PdfThumbnail>>,
    pdf_asks: RefCell<Vec<String>>,
    opened_elsewhere: RefCell<Vec<String>>,
    open_editors: RefCell<Vec<String>>,
    render_calls: Cell<usize>,
    html_conversions: RefCell<HashMap<String, String>>,
    time_zone: TimeZone,
    user_files: RefCell<BTreeMap<String, Vec<u8>>>,
    user_folders: RefCell<BTreeSet<String>>,
    browser: Cell<bool>,
    picks: RefCell<Vec<u64>>,
    downloads: RefCell<Vec<(String, Vec<u8>)>>,
    /// The token, link and task stream's controls (navigations counted, the index's answers).
    controls: IndexControls,
    /// The index the C++ fake keeps (`currentIndex()`): what it indexed, its version and the log
    /// of what each version changed.
    index: RefCell<FakeIndex>,
}

/// What the C++ fake's real `VaultIndex` answers that the tests give as plain data, and the
/// `navigated` signal's count.
#[derive(Debug, Default)]
struct IndexControls {
    navigations: Cell<usize>,
    link_targets: RefCell<HashMap<String, String>>,
    link_parts: RefCell<HashMap<(String, usize), LinkPartTarget>>,
}

#[derive(Debug, Default)]
struct FakeIndex {
    files: BTreeMap<String, String>,
    assets: BTreeSet<String>,
    version: i64,
    /// (version, notes changed, names changed)
    log: Vec<(i64, BTreeSet<String>, bool)>,
}

impl Default for FakeEditorHost {
    fn default() -> Self {
        Self::new()
    }
}

/// The aliases a note's frontmatter gives it (`aliases`, `alias`).
fn aliases_of(content: &str) -> Vec<String> {
    let fm = brulion_markdown::parse_frontmatter(content);
    match brulion_markdown::frontmatter_get(&fm.data, &["aliases", "alias"]) {
        Some(v) => brulion_markdown::names_from(v, false),
        None => Vec::new(),
    }
}

/// How the folded name matches the query `key`: 0 starts with it, 1 contains it, -1 not at all.
fn match_rank(folded: &str, key: &str) -> i32 {
    if folded.starts_with(key) {
        0
    } else if folded.contains(key) {
        1
    } else {
        -1
    }
}

fn closed(status: TaskStatus) -> bool {
    status == TaskStatus::Done || status == TaskStatus::Cancelled
}

fn is_md(path: &str) -> bool {
    brulion_util::paths::is_markdown(path)
}

/// `pagePropertiesOf` (index/properties.cpp): a note's page properties as the index sees them —
/// the YAML frontmatter as written (without the note mode key), then the leading `key:: value`
/// lines whose keys the YAML does not have.
fn index_page_properties(
    note: &brulion_markdown::ParsedNote,
) -> Vec<(String, Value, brulion_markdown::PropertySource)> {
    use brulion_markdown::{NOTE_MODE_KEY, PropertySource};
    let mut out = Vec::new();
    let mut yaml_keys = HashSet::new();
    for (key, value) in &note.frontmatter {
        if key == NOTE_MODE_KEY || key.trim().is_empty() {
            continue;
        }
        out.push((key.clone(), value.clone(), PropertySource::Yaml));
        yaml_keys.insert(key.to_lowercase());
    }
    for (key, value) in &note.properties {
        if yaml_keys.contains(key) || key.is_empty() {
            continue;
        }
        if key == NOTE_MODE_KEY && note.frontmatter.contains_key(key) {
            continue;
        }
        out.push((key.clone(), value.clone(), PropertySource::Logseq));
    }
    out
}

/// The index's case-insensitive NFC key of a property name or value (`foldedKey`).
fn index_folded(s: &str) -> String {
    brulion_util::unicode::nfc(s).to_lowercase()
}

/// How often each of a few values was counted, in the order first counted (index/properties.cpp's
/// `Counts`).
#[derive(Debug)]
struct Counts<T> {
    counts: Vec<(T, usize)>,
    total: usize,
}

impl<T> Default for Counts<T> {
    fn default() -> Self {
        Counts {
            counts: Vec::new(),
            total: 0,
        }
    }
}

impl<T: PartialEq + Clone> Counts<T> {
    fn add(&mut self, value: T) {
        self.total += 1;
        match self.counts.iter_mut().find(|c| c.0 == value) {
            Some(c) => c.1 += 1,
            None => self.counts.push((value, 1)),
        }
    }

    /// The value counted most often (ties: the first counted).
    fn most_counted(&self) -> Option<T> {
        let mut best: Option<&(T, usize)> = None;
        for c in &self.counts {
            if best.is_none_or(|b| c.1 > b.1) {
                best = Some(c);
            }
        }
        best.map(|b| b.0.clone())
    }
}

impl FakeEditorHost {
    pub fn new() -> Self {
        FakeEditorHost {
            files: RefCell::new(BTreeMap::new()),
            assets: RefCell::new(BTreeMap::new()),
            events: RefCell::new(Vec::new()),
            index_pending: Cell::new(false),
            write_count: Cell::new(0),
            cas_refusals: Cell::new(0),
            fail_writes: Cell::new(false),
            defer_writes: Cell::new(false),
            pending_writes: RefCell::new(Vec::new()),
            write_results: RefCell::new(HashMap::new()),
            next_ticket: Cell::new(1),
            written: RefCell::new(Vec::new()),
            last_route: RefCell::new(None),
            opened_urls: RefCell::new(Vec::new()),
            now: RefCell::new(String::new()),
            page_mode: RefCell::new("outline".into()),
            journal_mode: RefCell::new("outline".into()),
            task_status_history: Cell::new(false),
            task_edits: Cell::new(0),
            input_rules: RefCell::new(Vec::new()),
            tag_styles: RefCell::new(HashMap::new()),
            macros_on: Cell::new(false),
            macro_views: RefCell::new(HashMap::new()),
            macro_asks: Cell::new(0),
            embeddable_views: RefCell::new(Vec::new()),
            variables: RefCell::new(HashMap::new()),
            discarded: RefCell::new(Vec::new()),
            asset_asks: RefCell::new(HashMap::new()),
            undecodable: RefCell::new(Vec::new()),
            web_sources: RefCell::new(HashMap::new()),
            web_states: RefCell::new(HashMap::new()),
            web_files: RefCell::new(HashMap::new()),
            web_in_flight: RefCell::new(Vec::new()),
            web_shown: Cell::new(false),
            web_fetches: Cell::new(0),
            web_data_urls: Cell::new(false),
            local_files: RefCell::new(BTreeMap::new()),
            pdf_viewable: Cell::new(false),
            pdf_thumbnails: RefCell::new(HashMap::new()),
            pdf_asks: RefCell::new(Vec::new()),
            opened_elsewhere: RefCell::new(Vec::new()),
            open_editors: RefCell::new(Vec::new()),
            render_calls: Cell::new(0),
            html_conversions: RefCell::new(HashMap::new()),
            time_zone: TimeZone::UTC,
            user_files: RefCell::new(BTreeMap::new()),
            user_folders: RefCell::new(BTreeSet::new()),
            browser: Cell::new(false),
            picks: RefCell::new(Vec::new()),
            downloads: RefCell::new(Vec::new()),
            controls: IndexControls::default(),
            index: RefCell::new(FakeIndex::default()),
        }
    }

    // --- The signals ---------------------------------------------------------------------------

    /// The host's signals since the last call (`fileChanged`, `indexChanged`, …), oldest first.
    pub fn take_events(&self) -> Vec<HostEvent> {
        self.index_pending.set(false);
        std::mem::take(&mut *self.events.borrow_mut())
    }

    fn emit(&self, e: HostEvent) {
        self.events.borrow_mut().push(e);
    }

    /// `filesChanged()`: the index is announced once until the events are taken.
    fn files_changed(&self, announce: bool) {
        if !announce || self.index_pending.get() {
            return;
        }
        self.index_pending.set(true);
        self.emit(HostEvent::IndexChanged);
    }

    // --- Test controls ----------------------------------------------------------------------------

    pub fn set_file(&self, path: &str, content: &str) {
        self.files
            .borrow_mut()
            .insert(path.to_owned(), content.to_owned());
        self.files_changed(false);
    }

    /// A text asset (a drawing's SVG, a CSV) at `path`.
    pub fn set_text_asset(&self, path: &str, content: &str) {
        self.assets
            .borrow_mut()
            .insert(path.to_owned(), content.as_bytes().to_vec());
        self.files_changed(false);
    }

    /// An asset rewritten (a drawing saved again): the editors' embeds load it again.
    pub fn overwrite_text_asset(&self, path: &str, content: &str) {
        self.assets
            .borrow_mut()
            .insert(path.to_owned(), content.as_bytes().to_vec());
        self.emit(HostEvent::FileChanged(path.to_owned()));
        self.files_changed(true);
    }

    /// Another program writes the file (after the host's own writes).
    pub fn external_write(&self, path: &str, content: &str) {
        self.complete_all_writes();
        self.files
            .borrow_mut()
            .insert(path.to_owned(), content.to_owned());
        self.emit(HostEvent::FileChanged(path.to_owned()));
        self.files_changed(true);
    }

    pub fn remove_file(&self, path: &str) {
        self.complete_all_writes();
        if self.files.borrow_mut().remove(path).is_some() {
            self.emit(HostEvent::FileChanged(path.to_owned()));
            self.files_changed(true);
        }
    }

    /// The file's text ("" when missing).
    pub fn file(&self, path: &str) -> String {
        self.files.borrow().get(path).cloned().unwrap_or_default()
    }

    pub fn has_file(&self, path: &str) -> bool {
        self.files.borrow().contains_key(path)
    }

    /// Every file's path, sorted.
    pub fn files(&self) -> Vec<String> {
        self.files.borrow().keys().cloned().collect()
    }

    pub fn set_fail_writes(&self, fail: bool) {
        self.fail_writes.set(fail);
    }

    pub fn write_count(&self) -> usize {
        self.write_count.get()
    }

    /// The paths written, in order.
    pub fn written(&self) -> Vec<String> {
        self.written.borrow().clone()
    }

    pub fn cas_refusals(&self) -> usize {
        self.cas_refusals.get()
    }

    /// Writes of `write_if_unchanged_async` wait for [`Self::complete_writes`].
    pub fn set_defer_writes(&self, defer: bool) {
        self.defer_writes.set(defer);
    }

    pub fn pending_writes(&self) -> usize {
        self.pending_writes.borrow().len()
    }

    pub fn pending_write_text(&self, index: usize) -> String {
        self.pending_writes
            .borrow()
            .get(index)
            .map(|w| w.content.clone())
            .unwrap_or_default()
    }

    /// Complete `count` deferred writes (`None`: all): their results wait for the editors
    /// ([`HostEvent::WritesCompleted`]), then `fileChanged` for each that did not fail.
    pub fn complete_writes(&self, count: Option<usize>) {
        let mut left = count.unwrap_or(usize::MAX);
        while left > 0 {
            let Some(w) = ({
                let mut p = self.pending_writes.borrow_mut();
                if p.is_empty() {
                    None
                } else {
                    Some(p.remove(0))
                }
            }) else {
                break;
            };
            left -= 1;
            let result = self.compare_and_write(&w.path, &w.content, &w.expected);
            self.write_results.borrow_mut().insert(w.ticket, result);
            self.emit(HostEvent::WritesCompleted);
            if result != WriteResult::Failed {
                self.emit(HostEvent::FileChanged(w.path.clone()));
            }
        }
    }

    fn complete_all_writes(&self) {
        self.complete_writes(None);
    }

    fn compare_and_write(&self, path: &str, content: &str, expected: &str) -> WriteResult {
        if let Some(current) = self.files.borrow().get(path)
            && current != expected
        {
            self.cas_refusals.set(self.cas_refusals.get() + 1);
            return WriteResult::Changed;
        }
        if self.fail_writes.get() {
            return WriteResult::Failed;
        }
        self.files
            .borrow_mut()
            .insert(path.to_owned(), content.to_owned());
        self.write_count.set(self.write_count.get() + 1);
        self.written.borrow_mut().push(path.to_owned());
        self.files_changed(true);
        WriteResult::Written
    }

    /// The last route navigated to and whether in a new pane.
    pub fn last_route(&self) -> Option<(ValueMap, bool)> {
        self.last_route.borrow().clone()
    }

    pub fn opened_urls(&self) -> Vec<String> {
        self.opened_urls.borrow().clone()
    }

    /// How many times [`EditorHost::navigate`] was called (the `navigated` signal's count).
    pub fn navigation_count(&self) -> usize {
        self.controls.navigations.get()
    }

    /// The index's shortest link target of `path` (`VaultIndex::linkTarget`, which the fake does
    /// not compute: by default the title when it resolves to the page, else the path without
    /// `.md`, and "" for a page that is not there).
    pub fn set_link_target(&self, path: &str, target: &str) {
        self.controls
            .link_targets
            .borrow_mut()
            .insert(path.to_owned(), target.to_owned());
    }

    /// What part `part` of the link target `target` opens (`VaultIndex::resolveLinkPart`, not
    /// computed by the fake: unknown parts are `None`).
    pub fn set_link_part(&self, target: &str, part: usize, opens: LinkPartTarget) {
        self.controls
            .link_parts
            .borrow_mut()
            .insert((target.to_owned(), part), opens);
    }

    /// The tasks of the notebook's notes in path order: (path, block line, task).
    fn all_tasks(&self) -> Vec<(String, usize, std::sync::Arc<brulion_markdown::Task>)> {
        let mut out = Vec::new();
        for (path, content) in self.files.borrow().iter() {
            if !is_md(path) {
                continue;
            }
            for b in self.parse(path, content).blocks {
                if let Some(t) = b.task {
                    out.push((path.clone(), b.line, t));
                }
            }
        }
        out
    }

    fn first_task(
        &self,
        id: &str,
    ) -> Option<(String, usize, std::sync::Arc<brulion_markdown::Task>)> {
        if id.is_empty() {
            return None;
        }
        self.all_tasks().into_iter().find(|(_, _, t)| t.id == id)
    }

    /// The fixed clock "YYYY-MM-DD HH:mm" ("": a fixed default, 2026-10-14 09:00).
    pub fn set_now(&self, now: &str) {
        *self.now.borrow_mut() = now.to_owned();
    }

    pub fn set_page_mode(&self, mode: &str) {
        *self.page_mode.borrow_mut() = mode.to_owned();
    }

    pub fn set_journal_mode(&self, mode: &str) {
        *self.journal_mode.borrow_mut() = mode.to_owned();
    }

    pub fn set_task_status_history(&self, on: bool) {
        self.task_status_history.set(on);
    }

    pub fn task_edits(&self) -> usize {
        self.task_edits.get()
    }

    pub fn add_input_rule(&self, from: &str, to: &str, word: bool) {
        self.input_rules.borrow_mut().push(InputRule {
            r#match: from.into(),
            replace: to.into(),
            word,
        });
    }

    pub fn clear_input_rules(&self) {
        self.input_rules.borrow_mut().clear();
    }

    pub fn set_tag_style(&self, tag: &str, tint: &str, fill: bool, bar: bool) {
        let key = brulion_util::unicode::nfc(tag).to_lowercase();
        self.tag_styles.borrow_mut().insert(
            key,
            TagStyle {
                tint: tint.into(),
                fill,
                bar,
            },
        );
        self.emit(HostEvent::TagStylesChanged);
    }

    pub fn set_macros_on(&self, on: bool) {
        self.macros_on.set(on);
    }

    /// What the macro `extension/name[ arguments]` shows; the host computes macros from now on
    /// and says so (`macrosChanged`).
    pub fn set_macro_view(&self, macro_name: &str, view: MacroView) {
        self.macros_on.set(true);
        self.macro_views
            .borrow_mut()
            .insert(macro_name.to_owned(), view);
        self.emit(HostEvent::MacrosChanged);
    }

    pub fn macro_asks(&self) -> usize {
        self.macro_asks.get()
    }

    pub fn set_embeddable_views(&self, views: Vec<EmbeddableView>) {
        *self.embeddable_views.borrow_mut() = views;
    }

    pub fn set_template_variable(&self, variable: &str, text: &str) {
        self.variables
            .borrow_mut()
            .insert(variable.to_owned(), text.to_owned());
    }

    pub fn discarded_imports(&self) -> Vec<String> {
        self.discarded.borrow().clone()
    }

    pub fn attachment_count(&self) -> usize {
        self.assets.borrow().len()
    }

    pub fn asset(&self, path: &str) -> Option<Vec<u8>> {
        self.assets.borrow().get(path).cloned()
    }

    pub fn asset_url_asks(&self, path: &str) -> usize {
        self.asset_asks.borrow().get(path).copied().unwrap_or(0)
    }

    pub fn set_undecodable_picture_formats(&self, formats: &[&str]) {
        *self.undecodable.borrow_mut() = formats.iter().map(|s| s.to_string()).collect();
    }

    pub fn set_web_picture(&self, url: &str, data: &[u8]) {
        self.web_sources
            .borrow_mut()
            .insert(url.to_owned(), data.to_vec());
    }

    /// A picture from the internet given as text (an SVG badge).
    pub fn set_web_picture_text(&self, url: &str, text: &str) {
        self.set_web_picture(url, text.as_bytes());
    }

    /// Ready pictures from the internet handed out as `data:` URLs, as the browser build does
    /// (no file name, no size to go by).
    pub fn set_web_picture_data_urls(&self, on: bool) {
        self.web_data_urls.set(on);
    }

    /// A file of the device (a dropped or picked file, a recording) at `path`.
    pub fn set_local_file(&self, path: &str, data: &[u8]) {
        self.local_files
            .borrow_mut()
            .insert(path.to_owned(), data.to_vec());
    }

    /// The file of the device at `path`, `None` when there is none (or it was removed).
    pub fn local_file(&self, path: &str) -> Option<Vec<u8>> {
        self.local_files.borrow().get(path).cloned()
    }

    pub fn set_web_pictures_shown(&self, shown: bool) {
        if self.web_shown.get() == shown {
            return;
        }
        self.web_shown.set(shown);
        self.emit(HostEvent::WebPictureChanged(String::new()));
    }

    pub fn web_fetches(&self) -> usize {
        self.web_fetches.get()
    }

    /// Finish the fetches of pictures from the internet asked for (the C++: the next turn of
    /// the event loop).
    pub fn complete_fetches(&self) {
        let fetches = std::mem::take(&mut *self.web_in_flight.borrow_mut());
        for (url, fetch) in fetches {
            let data = self
                .web_sources
                .borrow()
                .get(&url)
                .cloned()
                .unwrap_or_default();
            let format = brulion_webpicture::sniff_format(&data);
            if format.is_empty() {
                self.web_states
                    .borrow_mut()
                    .insert(url.clone(), "failed".into());
            } else {
                self.web_states
                    .borrow_mut()
                    .insert(url.clone(), "ready".into());
                self.web_files
                    .borrow_mut()
                    .insert(url.clone(), format!("webcache:{fetch}.{format}"));
            }
            self.emit(HostEvent::WebPictureChanged(url));
        }
    }

    pub fn set_pdf_viewable(&self, viewable: bool) {
        self.pdf_viewable.set(viewable);
    }

    pub fn set_pdf_thumbnail(&self, path: &str, thumbnail: PdfThumbnail) {
        self.pdf_thumbnails
            .borrow_mut()
            .insert(path.to_owned(), thumbnail);
        self.emit(HostEvent::PdfThumbnailChanged(path.to_owned()));
    }

    pub fn pdf_thumbnail_asks(&self) -> Vec<String> {
        self.pdf_asks.borrow().clone()
    }

    pub fn opened_in_other_app(&self) -> Vec<String> {
        self.opened_elsewhere.borrow().clone()
    }

    /// The paths editors show now (`editorOpened` / `editorClosed`).
    pub fn open_editors(&self) -> Vec<String> {
        self.open_editors.borrow().clone()
    }

    /// What `html_to_markdown(html)` answers (QTextDocument's Markdown of it in the C++ fake).
    pub fn set_html_to_markdown(&self, html: &str, markdown: &str) {
        self.html_conversions
            .borrow_mut()
            .insert(html.to_owned(), markdown.to_owned());
    }

    pub fn render_calls(&self) -> usize {
        self.render_calls.get()
    }

    /// The sample pages of the playground (`populateSample()`).
    /// Every file and asset there was goes first. The sample picture is a 1×1 PNG (the C++ paints
    /// a sketch with QPainter).
    pub fn populate_sample(&self) {
        self.files.borrow_mut().clear();
        self.assets.borrow_mut().clear();
        self.set_file(Self::SAMPLE_PATH, SAMPLE_NOTE);
        self.set_file(
            "Budżet domowy.md",
            "# Budżet domowy\n\n## Październik\n\n- Remont: **12 000 zł** #finanse ^bud01\n- Jedzenie: 1 800 zł\n\
             - [ ] Opłacić czynsz 📅 2026-10-20 #finanse\n\n## Listopad\n\n- Prezenty: 400 zł\n",
        );
        self.set_file(
            "Kontakty.md",
            "---\naliases: [Telefony]\n---\n- Hydraulik: pan Marek, 600 100 200 #telefon ^hydr\n- Elektryk: pani Ewa #telefon\n",
        );
        self.set_file(
            "Projekty/Ogród.md",
            "- [ ] Przyciąć żywopłot #ogród\n- Pomysły na wiosnę #pomysły\n",
        );
        self.set_file("Projekty/Remont kuchni.md", "- Zrobione w 2025 #dom\n");
        self.set_file(
            "Zakupy.md",
            "- [ ] Mleko #zakupy\n- [ ] Śrubki do półki #zakupy\n- [ ] Żarówki LED #zakupy\n",
        );
        self.set_file(
            "Praca/Spotkania.md",
            "- Spotkanie zespołu w poniedziałek #praca\n",
        );
        self.set_file(
            "journals/2026-10-15.md",
            "- Rano: przegląd zadań\n- Zadzwonić do mamy ⏰ 2026-10-15 19:00 #rodzina\n",
        );
        self.set_file("journals/2026-10-14.md", "- Odebrać paczkę #zakupy\n");
        self.set_file(
            "templates/Spotkanie.md",
            "- Spotkanie {{date}} — {{title}}\n\t- Uczestnicy:: \n\t- Ustalenia\n\t\t- {{cursor}}\n\t- [ ] Wysłać notatkę\n",
        );
        self.set_file(
            "templates/Zakupy tygodniowe.md",
            "- [ ] Pieczywo\n- [ ] Warzywa\n- [ ] Owoce\n",
        );
        self.set_file(Self::RECIPE_PATH, RECIPE_NOTE);
        self.set_file(Self::DOCUMENT_PATH, DOCUMENT_NOTE);
        self.assets
            .borrow_mut()
            .insert("assets/łazienka-szkic.png".into(), SAMPLE_PNG.to_vec());
        self.emit(HostEvent::IndexChanged);
    }

    // --- Files the user picks ---------------------------------------------------------------------

    /// A folder outside the notebook (a URL without the trailing slash) files may be written to
    /// ([`EditorHost::write_user_file`] fails anywhere else, as a folder that does not exist).
    pub fn add_user_folder(&self, url: &str) {
        self.user_folders.borrow_mut().insert(url.to_owned());
    }

    /// A file outside the notebook at `url` (its folder becomes known).
    pub fn set_user_file(&self, url: &str, data: &[u8]) {
        if let Some((folder, _)) = url.rsplit_once('/') {
            self.add_user_folder(folder);
        }
        self.user_files
            .borrow_mut()
            .insert(url.to_owned(), data.to_vec());
    }

    /// The bytes of the file outside the notebook at `url`.
    pub fn user_file(&self, url: &str) -> Option<Vec<u8>> {
        self.user_files.borrow().get(url).cloned()
    }

    /// Act as the browser build: [`EditorHost::pick_file`] and [`EditorHost::download_file`] work.
    pub fn set_browser(&self, browser: bool) {
        self.browser.set(browser);
    }

    /// The pickers open (their tickets), oldest first.
    pub fn open_picks(&self) -> Vec<u64> {
        self.picks.borrow().clone()
    }

    /// The user closes the picker `ticket` having picked `files` (none: cancelled): a
    /// [`HostEvent::FilesPicked`] is queued.
    pub fn answer_pick(&self, ticket: u64, files: Vec<crate::host::PickedFile>) {
        self.picks.borrow_mut().retain(|t| *t != ticket);
        self.emit(HostEvent::FilesPicked { ticket, files });
    }

    /// The files handed to the browser as downloads: (name, bytes).
    pub fn downloads(&self) -> Vec<(String, Vec<u8>)> {
        self.downloads.borrow().clone()
    }

    pub const SAMPLE_PATH: &'static str = "Projekty/Remont łazienki.md";
    pub const DOCUMENT_PATH: &'static str = "Podróże/Wyjazd w Tatry.md";
    /// The sample recipe (page properties, then "# Title"): [`RECIPE_NOTE`].
    pub const RECIPE_PATH: &'static str = "Przepisy/Pierogi ruskie.md";

    /// The notes the C++ fake's index holds: every `.md` file, parsed, in path order.
    fn indexed_notes(&self) -> Vec<brulion_markdown::ParsedNote> {
        let files = self.files.borrow();
        files
            .iter()
            .filter(|(path, _)| is_md(path))
            .map(|(path, content)| self.parse(path, content))
            .collect()
    }

    fn parse(&self, path: &str, content: &str) -> brulion_markdown::ParsedNote {
        brulion_markdown::parse_note(
            path,
            content,
            &brulion_markdown::VaultConfig::default(),
            &self.time_zone,
        )
    }

    /// The index brought up to date with the files (`currentIndex()`): one version for what
    /// changed since the last look.
    fn update_index(&self) {
        let files = self.files.borrow();
        let assets: BTreeSet<String> = self.assets.borrow().keys().cloned().collect();
        let mut index = self.index.borrow_mut();
        let mut notes = BTreeSet::new();
        let mut names = false;
        for (path, content) in files.iter() {
            match index.files.get(path) {
                Some(old) if old == content => {}
                Some(old) => {
                    notes.insert(path.clone());
                    names = names || (is_md(path) && aliases_of(old) != aliases_of(content));
                }
                None => {
                    notes.insert(path.clone());
                    names = true;
                }
            }
        }
        for path in index.files.keys() {
            if !files.contains_key(path) {
                notes.insert(path.clone());
                names = true;
            }
        }
        names = names || assets != index.assets;
        if notes.is_empty() && !names {
            return;
        }
        index.version += 1;
        let version = index.version;
        index.log.push((version, notes, names));
        index.files = files.clone();
        index.assets = assets;
    }

    fn clock(&self) -> DateTime {
        let now = self.now.borrow();
        if let Some(spec) = brulion_dates::parse_date_spec(&now) {
            return spec
                .date
                .to_datetime(spec.time.unwrap_or(jiff::civil::Time::midnight()));
        }
        DateTime::constant(2026, 10, 14, 9, 0, 0, 0)
    }
}

impl EditorHost for FakeEditorHost {
    fn read(&self, path: &str) -> Option<String> {
        self.complete_all_writes();
        self.files.borrow().get(path).cloned()
    }

    fn write(&self, path: &str, content: &str) -> bool {
        self.complete_all_writes();
        if self.fail_writes.get() {
            return false;
        }
        self.files
            .borrow_mut()
            .insert(path.to_owned(), content.to_owned());
        self.write_count.set(self.write_count.get() + 1);
        self.written.borrow_mut().push(path.to_owned());
        self.files_changed(true);
        true
    }

    fn write_if_unchanged(&self, path: &str, content: &str, expected: &str) -> WriteResult {
        self.complete_all_writes();
        self.compare_and_write(path, content, expected)
    }

    fn write_if_unchanged_async(&self, path: &str, content: &str, expected: &str) -> AsyncWrite {
        if !self.defer_writes.get() {
            return AsyncWrite::Done(self.write_if_unchanged(path, content, expected));
        }
        let ticket = self.next_ticket.get();
        self.next_ticket.set(ticket + 1);
        self.pending_writes.borrow_mut().push(PendingWrite {
            ticket,
            path: path.to_owned(),
            content: content.to_owned(),
            expected: expected.to_owned(),
        });
        AsyncWrite::Pending(ticket)
    }

    fn take_write_result(&self, ticket: u64) -> Option<WriteResult> {
        self.write_results.borrow_mut().remove(&ticket)
    }

    fn wait_for_writes(&self) {
        self.complete_all_writes();
    }

    fn request_save_open_editors(&self) {
        self.emit(HostEvent::SaveOpenEditorsRequested);
    }

    fn editor_opened(&self, path: &str) {
        self.open_editors.borrow_mut().push(path.to_owned());
    }

    fn editor_closed(&self, path: &str) {
        let mut open = self.open_editors.borrow_mut();
        if let Some(i) = open.iter().position(|p| p == path) {
            open.remove(i);
        }
    }

    fn suggest_pages(&self, prefix: &str, limit: usize) -> Vec<PageSuggestion> {
        let key = brulion_text::fold_key(&brulion_qt::simplified(prefix));
        let mut hits: Vec<(i32, PageSuggestion)> = Vec::new();
        let files = self.files.borrow();
        for (path, content) in files.iter() {
            if !is_md(path) || path.starts_with("templates/") {
                continue;
            }
            let title = brulion_util::paths::page_title(path).to_owned();
            let folder = brulion_util::paths::dirname(path).to_owned();
            let name = if key.contains('/') {
                brulion_util::paths::strip_markdown_extension(path)
            } else {
                &title
            };
            let folded = brulion_text::fold_key(name);
            let rank = if key.is_empty() {
                1
            } else {
                match_rank(&folded, &key)
            };
            if rank >= 0 {
                hits.push((
                    rank,
                    PageSuggestion {
                        path: path.clone(),
                        title: title.clone(),
                        alias: None,
                        folder: folder.clone(),
                    },
                ));
            }
            if key.is_empty() {
                continue;
            }
            for alias in aliases_of(content) {
                let rank = match_rank(&brulion_text::fold_key(&alias), &key);
                if rank >= 0 {
                    hits.push((
                        rank,
                        PageSuggestion {
                            path: path.clone(),
                            title: title.clone(),
                            alias: Some(alias),
                            folder: folder.clone(),
                        },
                    ));
                }
            }
        }
        hits.sort_by_key(|h| h.0);
        hits.into_iter().take(limit).map(|h| h.1).collect()
    }

    fn suggest_blocks(&self, query: &str, limit: usize) -> Vec<BlockSuggestion> {
        let key = brulion_text::fold_key(query.trim());
        let mut out = Vec::new();
        let files = self.files.borrow();
        for (path, content) in files.iter() {
            if !is_md(path) {
                continue;
            }
            let note = self.parse(path, content);
            for b in &note.blocks {
                let text = b.text.as_str();
                if b.kind == BlockKind::Frontmatter
                    || text.trim().is_empty()
                    || b.kind == BlockKind::Code
                {
                    continue;
                }
                if !key.is_empty() && !brulion_text::fold_key(text).contains(&key) {
                    continue;
                }
                out.push(BlockSuggestion {
                    path: path.clone(),
                    line: b.line,
                    text: brulion_qt::simplified(text),
                    block_id: b.id.clone(),
                });
                if out.len() >= limit {
                    return out;
                }
            }
        }
        out
    }

    fn suggest_tags(&self, prefix: &str, limit: usize) -> Vec<TagSuggestion> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut spelling: HashMap<String, String> = HashMap::new();
        {
            let files = self.files.borrow();
            for (path, content) in files.iter() {
                if !is_md(path) {
                    continue;
                }
                let note = self.parse(path, content);
                for b in &note.blocks {
                    for t in &b.tags {
                        let lower = t.to_lowercase();
                        *counts.entry(lower.clone()).or_insert(0) += 1;
                        spelling.insert(lower, t.clone());
                    }
                }
                for t in &note.tags {
                    let lower = t.to_lowercase();
                    if !counts.contains_key(&lower) {
                        counts.insert(lower.clone(), 1);
                        spelling.insert(lower, t.clone());
                    }
                }
            }
        }
        let key = brulion_text::fold_key(prefix.trim());
        let mut tags: Vec<(String, usize)> = counts
            .iter()
            .filter(|(lower, _)| key.is_empty() || brulion_text::fold_key(lower).contains(&key))
            .map(|(lower, count)| (spelling[lower].clone(), *count))
            .collect();
        tags.sort_by(|a, b| {
            let pa = brulion_text::fold_key(&a.0).starts_with(&key);
            let pb = brulion_text::fold_key(&b.0).starts_with(&key);
            pb.cmp(&pa)
                .then(b.1.cmp(&a.1))
                .then_with(|| brulion_util::strings::utf16_cmp(&a.0, &b.0))
        });
        let tag_key = |name: &str| brulion_util::unicode::nfc(name).to_lowercase();
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        for (tag, count) in tags {
            if out.len() >= limit {
                break;
            }
            let page = self.resolve_link(&tag, "");
            let page = is_md(&page).then(|| {
                (
                    page.clone(),
                    brulion_util::paths::page_title(&page).to_owned(),
                    brulion_util::paths::dirname(&page).to_owned(),
                )
            });
            seen.insert(tag_key(&tag));
            out.push(TagSuggestion {
                tag,
                count,
                kind: "tag".into(),
                page,
            });
        }
        for p in self.suggest_pages(prefix, limit) {
            if out.len() >= limit {
                break;
            }
            let name = p.alias.clone().unwrap_or_else(|| p.title.clone());
            let name_key = tag_key(&name);
            if seen.contains(&name_key) || brulion_markdown::tag_syntax(&name).is_empty() {
                continue;
            }
            seen.insert(name_key);
            out.push(TagSuggestion {
                tag: name,
                count: 0,
                kind: "page".into(),
                page: Some((p.path, p.title, p.folder)),
            });
        }
        out
    }

    fn property_keys(&self) -> Vec<PropertyKeyInfo> {
        // `VaultIndex::propertyKeys()` (index/properties.cpp).
        let mut acc: HashMap<String, (Counts<String>, Counts<brulion_markdown::PropertyType>)> =
            HashMap::new();
        let mut order: Vec<String> = Vec::new(); // folded keys as first seen
        for note in self.indexed_notes() {
            let mut seen = HashSet::new(); // a key written twice in one note (YAML and Logseq) counts once
            for (key, value, source) in index_page_properties(&note) {
                let k = index_folded(&key);
                if !seen.insert(k.clone()) {
                    continue;
                }
                let entry = acc.entry(k.clone()).or_insert_with(|| {
                    order.push(k);
                    (Counts::default(), Counts::default())
                });
                entry.0.add(key.clone());
                let kind = brulion_markdown::infer_property_type(
                    &key,
                    &value,
                    source,
                    brulion_markdown::PropertyType::Unsupported,
                );
                if kind != brulion_markdown::PropertyType::Unsupported
                    && !brulion_markdown::property_value_texts(&key, &value, source).is_empty()
                {
                    entry.1.add(kind);
                }
            }
        }
        let mut out: Vec<PropertyKeyInfo> = order
            .iter()
            .map(|k| {
                let (spellings, types) = &acc[k];
                PropertyKeyInfo {
                    key: spellings.most_counted().unwrap_or_default(),
                    count: spellings.total,
                    type_name: types.most_counted().map_or_else(String::new, |t| {
                        brulion_markdown::property_type_name(t).to_owned()
                    }),
                }
            })
            .collect();
        out.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| brulion_text::compare_names(&a.key, &b.key))
        });
        out
    }

    fn property_values(&self, key: &str, prefix: &str, limit: usize) -> Vec<PropertyValueCount> {
        // `VaultIndex::propertyValues()` (index/properties.cpp).
        let k = index_folded(key.trim());
        if limit == 0 || k.is_empty() {
            return Vec::new();
        }
        let mut spellings: HashMap<String, Counts<String>> = HashMap::new(); // folded value -> its spellings
        let mut order: Vec<String> = Vec::new(); // folded values as first seen
        for note in self.indexed_notes() {
            let mut seen = HashSet::new(); // a value counts once per note
            for (pkey, value, source) in index_page_properties(&note) {
                if index_folded(&pkey) != k {
                    continue;
                }
                for v in brulion_markdown::property_value_texts(&pkey, &value, source) {
                    let vk = index_folded(&v);
                    if v.is_empty() || !seen.insert(vk.clone()) {
                        continue;
                    }
                    spellings
                        .entry(vk.clone())
                        .or_insert_with(|| {
                            order.push(vk);
                            Counts::default()
                        })
                        .add(v);
                }
            }
        }
        let mut all: Vec<PropertyValueCount> = order
            .iter()
            .map(|vk| {
                let s = &spellings[vk];
                PropertyValueCount {
                    value: s.most_counted().unwrap_or_default(),
                    count: s.total,
                }
            })
            .collect();
        all.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| brulion_text::compare_names(&a.value, &b.value))
        });
        let typed = brulion_text::fold_key(prefix.trim());
        if typed.is_empty() {
            all.truncate(limit);
            return all;
        }
        let mut out = Vec::new();
        let mut contains = Vec::new();
        for v in all {
            let folded = brulion_text::fold_key(&v.value);
            if folded.starts_with(&typed) {
                out.push(v);
                if out.len() >= limit {
                    return out;
                }
            } else if folded.contains(&typed) {
                contains.push(v);
            }
        }
        let rest = limit - out.len();
        out.extend(contains.into_iter().take(rest));
        out
    }

    fn link_target(&self, path: &str, _from_path: &str) -> String {
        // (A test's answer first: what the real index would say of folders the fake's rule
        // does not know.)
        if let Some(target) = self.controls.link_targets.borrow().get(path) {
            return target.clone();
        }
        let path = brulion_util::paths::normalize(path);
        let mut indexed: Vec<String> = self.files.borrow().keys().cloned().collect();
        indexed.extend(self.assets.borrow().keys().cloned());
        if path.is_empty() || !indexed.contains(&path) {
            return String::new();
        }
        let stem_of = |p: &str| {
            if is_md(p) {
                brulion_util::paths::strip_markdown_extension(p).to_owned()
            } else {
                p.to_owned()
            }
        };
        // The file a written target names: a note by its title (or path), an attachment by its
        // name (or path), the shortest path first.
        let resolve = |target: &str| -> Option<String> {
            let suffix = format!("/{target}");
            let mut hits: Vec<&String> = indexed
                .iter()
                .filter(|p| {
                    let stem = stem_of(p);
                    brulion_qt::eq_ignoring_case(&stem, target)
                        || brulion_qt::ends_with_ignoring_case(&stem, &suffix)
                        || (is_md(p) && brulion_qt::eq_ignoring_case(p, target))
                })
                .collect();
            hits.sort_by(|a, b| {
                brulion_util::strings::utf16_len(a)
                    .cmp(&brulion_util::strings::utf16_len(b))
                    .then_with(|| brulion_util::strings::utf16_cmp(a, b))
            });
            hits.first().map(|p| (*p).clone())
        };
        // Can a wiki link hold `target` (between `[[` and `#` / `|`)?
        let wiki_safe = |t: &str| {
            !t.is_empty()
                && t.trim() == t
                && !t.contains(['#', '|', '\n', '\r'])
                && !t.contains("[[")
                && !t.contains("]]")
        };
        let stem = stem_of(&path);
        let segments: Vec<&str> = stem.split('/').collect();
        for n in 1..=segments.len() {
            let candidate = segments[segments.len() - n..].join("/");
            if wiki_safe(&candidate) && resolve(&candidate).as_deref() == Some(path.as_str()) {
                return candidate;
            }
        }
        if is_md(&path) && wiki_safe(&path) && resolve(&path).as_deref() == Some(path.as_str()) {
            return path; // with ".md" (an attachment "Dom" without extension next to it)
        }
        String::new()
    }

    fn resolve_link(&self, target: &str, _from_path: &str) -> String {
        let t = brulion_util::paths::normalize(target);
        if t.is_empty() {
            return String::new();
        }
        let named = |name: &str| brulion_qt::eq_ignoring_case(name, &t);
        let note = format!("{t}.md");
        let files = self.files.borrow();
        for path in files.keys() {
            if named(path) || brulion_qt::eq_ignoring_case(path, &note) {
                return path.clone();
            }
        }
        for path in self.assets.borrow().keys() {
            if named(path) || named(brulion_util::paths::basename(path)) {
                return path.clone();
            }
        }
        let mut keys: Vec<&String> = files.keys().collect();
        keys.sort_by(|a, b| {
            brulion_util::strings::utf16_len(a)
                .cmp(&brulion_util::strings::utf16_len(b))
                .then_with(|| brulion_util::strings::utf16_cmp(a, b))
        });
        for path in &keys {
            if is_md(path) && named(brulion_util::paths::page_title(path)) {
                return (*path).clone();
            }
        }
        for path in &keys {
            if is_md(path) && aliases_of(&files[*path]).iter().any(|a| named(a)) {
                return (*path).clone();
            }
        }
        String::new()
    }

    fn link_part(&self, target: &str, part: usize, _from_path: &str) -> Option<LinkPartTarget> {
        self.controls
            .link_parts
            .borrow()
            .get(&(target.to_owned(), part))
            .cloned()
    }

    fn page_icon(&self, path: &str) -> PageIcon {
        if !is_md(path) {
            return PageIcon::default();
        }
        let Some(content) = self.files.borrow().get(path).cloned() else {
            return PageIcon::default();
        };
        brulion_markdown::page_look(&self.parse(path, &content).properties).icon
    }

    fn block_text(&self, block_id: &str) -> String {
        for (path, content) in self.files.borrow().iter() {
            if !is_md(path) || !content.contains(block_id) {
                continue;
            }
            let note = self.parse(path, content);
            if let Some(&i) = note.block_ids.get(block_id) {
                return brulion_qt::simplified(note.blocks[i].text.as_str());
            }
        }
        String::new()
    }

    fn linked_block_text(&self, path: &str, block_id: &str) -> String {
        let Some(content) = self.files.borrow().get(path).cloned() else {
            return String::new();
        };
        if !is_md(path) {
            return String::new();
        }
        let note = self.parse(path, &content);
        if let Some(&i) = note.block_ids.get(block_id) {
            return brulion_qt::simplified(note.blocks[i].text.as_str());
        }
        self.block_text(block_id)
    }

    fn block_id_taken(&self, block_id: &str) -> bool {
        if block_id.is_empty() {
            return false;
        }
        self.files.borrow().iter().any(|(path, content)| {
            is_md(path)
                && content.contains(block_id)
                && self.parse(path, content).block_ids.contains_key(block_id)
        })
    }

    fn ensure_block_id(&self, path: &str, line: usize) -> String {
        let Some(content) = self.files.borrow().get(path).cloned() else {
            return String::new();
        };
        let res =
            brulion_markdown::ensure_block_id_with(&content, line, |id| self.block_id_taken(id));
        if !res.id.is_empty() && res.content != content {
            self.files.borrow_mut().insert(path.to_owned(), res.content);
            self.emit(HostEvent::FileChanged(path.to_owned()));
            self.emit(HostEvent::IndexChanged);
        }
        res.id
    }

    fn templates(&self) -> Vec<TemplateInfo> {
        self.files
            .borrow()
            .keys()
            .filter(|p| p.starts_with("templates/") && is_md(p))
            .map(|p| TemplateInfo {
                path: p.clone(),
                title: brulion_util::paths::page_title(p).to_owned(),
            })
            .collect()
    }

    fn task_status_history(&self) -> bool {
        self.task_status_history.get()
    }

    fn has_task_id(&self, id: &str) -> bool {
        self.first_task(id).is_some()
    }

    fn first_task_with_id(&self, id: &str) -> Option<TaskPlace> {
        self.first_task(id)
            .map(|(path, line, _)| TaskPlace { path, line })
    }

    fn running_clock_paths(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .all_tasks()
            .into_iter()
            .filter(|(_, _, t)| t.clock_start.is_some())
            .map(|(p, _, _)| p)
            .collect();
        out.dedup();
        out
    }

    /// Only `isTask`, `id` and `blocked` (a task it waits for is open) of the C++'s map.
    fn task_relations(&self, path: &str, line: usize) -> ValueMap {
        let mut m = ValueMap::new();
        let Some(content) = self.files.borrow().get(path).cloned() else {
            return m;
        };
        let note = self.parse(path, &content);
        let Some(task) =
            brulion_markdown::block_at_line(&note, line).and_then(|b| note.blocks[b].task.clone())
        else {
            m.insert("isTask".into(), Value::Bool(false));
            return m;
        };
        let blocked = task.depends_on.iter().any(|id| {
            self.first_task(id)
                .is_some_and(|(_, _, t)| !closed(t.status))
        });
        m.insert("isTask".into(), Value::Bool(true));
        m.insert("id".into(), Value::String(task.id.clone()));
        m.insert("blocked".into(), Value::Bool(blocked));
        m
    }

    /// `notebook::dependencyCandidates` over the files (sorted by path, then line).
    fn dependency_candidates(
        &self,
        text: &str,
        exclude_path: &str,
        exclude_line: Option<usize>,
        limit: usize,
    ) -> Vec<ValueMap> {
        let query = brulion_text::fold_key(&brulion_qt::simplified(text));
        let words: Vec<&str> = query.split(' ').filter(|w| !w.is_empty()).collect();
        let tasks = self.all_tasks();
        let waits_for: Vec<String> = tasks
            .iter()
            .find(|(p, l, _)| p == exclude_path && Some(*l) == exclude_line)
            .map(|(_, _, t)| t.depends_on.clone())
            .unwrap_or_default();
        let mut found: Vec<(bool, ValueMap)> = Vec::new();
        for (path, line, t) in tasks {
            if closed(t.status) || (path == exclude_path && Some(line) == exclude_line) {
                continue;
            }
            if !t.id.is_empty() && waits_for.contains(&t.id) {
                continue;
            }
            let folded = brulion_text::fold_key(&t.text);
            if !words.iter().all(|w| folded.contains(w)) {
                continue;
            }
            let mut m = ValueMap::new();
            m.insert("path".into(), Value::String(path.clone()));
            m.insert("line".into(), Value::Int(line as i64));
            m.insert("text".into(), Value::String(t.text.clone()));
            m.insert(
                "title".into(),
                Value::String(brulion_util::paths::page_title(&path).to_owned()),
            );
            m.insert("id".into(), Value::String(t.id.clone()));
            m.insert(
                "status".into(),
                Value::String(blocktext::task_status_name(Some(t.status)).to_owned()),
            );
            m.insert("open".into(), Value::Bool(true));
            found.push((!query.is_empty() && folded.starts_with(&query), m));
        }
        found.sort_by_key(|f| !f.0);
        found.into_iter().take(limit).map(|f| f.1).collect()
    }

    fn has_task_index(&self) -> bool {
        true
    }

    fn task_dependency(&self, id: &str) -> Option<brulion_markdown::TaskDependencyView> {
        for (path, content) in self.files.borrow().iter() {
            if !is_md(path) || !content.contains(id) {
                continue;
            }
            let note = self.parse(path, content);
            if let Some(t) = note.tasks.iter().find(|t| t.id == id) {
                return Some(brulion_markdown::TaskDependencyView {
                    text: t.text.clone(),
                    open: t.status != brulion_markdown::TaskStatus::Done
                        && t.status != brulion_markdown::TaskStatus::Cancelled,
                });
            }
        }
        None
    }

    fn index_state(&self) -> Option<(u64, i64)> {
        self.update_index();
        Some((1, self.index.borrow().version))
    }

    fn index_changes_since(&self, version: i64) -> crate::host::IndexChanges {
        self.update_index();
        let index = self.index.borrow();
        if version > index.version || version < 0 {
            return crate::host::IndexChanges::default();
        }
        let mut notes = BTreeSet::new();
        let mut names = false;
        for (v, n, nm) in index.log.iter().rev() {
            if *v <= version {
                break;
            }
            notes.extend(n.iter().cloned());
            names = names || *nm;
        }
        crate::host::IndexChanges {
            complete: true,
            notes: notes.into_iter().collect(),
            names,
        }
    }

    fn asset_url(&self, path: &str) -> String {
        *self
            .asset_asks
            .borrow_mut()
            .entry(path.to_owned())
            .or_insert(0) += 1;
        if self.assets.borrow().contains_key(path) {
            format!("asset:{path}")
        } else {
            String::new()
        }
    }

    fn asset_pixel_size(&self, path: &str) -> Option<(u32, u32)> {
        let assets = self.assets.borrow();
        picture_size_of(path, assets.get(path)?)
    }

    fn is_drawing(&self, path: &str) -> bool {
        let assets = self.assets.borrow();
        let Some(data) = assets.get(path) else {
            return false;
        };
        brulion_drawing::drawingfile::looks_like_drawing_file(
            path,
            &data[..data.len().min(brulion_drawing::excalidraw::HEAD_BYTES)],
        )
    }

    fn drawing_size(&self, path: &str) -> Option<(u32, u32)> {
        let assets = self.assets.borrow();
        let file = brulion_drawing::drawingfile::read_drawing_file(assets.get(path)?).ok()?;
        if file.format == brulion_drawing::drawingfile::FileFormat::Svg {
            return None;
        }
        let rect = brulion_drawing::svgwrite::picture_rect(
            &brulion_drawing::drawingfile::preview_drawing(&file.drawing),
        );
        Some((rect.w.ceil() as u32, rect.h.ceil() as u32))
    }

    fn read_local_file(&self, file: &str, max_bytes: u64) -> Option<Vec<u8>> {
        self.local_files
            .borrow()
            .get(file)
            .filter(|d| d.len() as u64 <= max_bytes)
            .cloned()
    }

    fn local_file_exists(&self, file: &str) -> bool {
        self.local_files.borrow().contains_key(file)
    }

    fn remove_local_file(&self, file: &str) {
        self.local_files.borrow_mut().remove(file);
    }

    fn can_decode_picture(&self, path: &str) -> bool {
        let format = crate::picture::picture_format_name(path);
        !self
            .undecodable
            .borrow()
            .iter()
            .any(|f| f.eq_ignore_ascii_case(&format))
            && self.can_decode_format(path)
    }

    fn save_attachment(&self, file_name: &str, data: &[u8]) -> String {
        let assets = self
            .assets
            .borrow()
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>();
        let path = brulion_util::paths::unique_path(
            &format!(
                "assets/{}",
                brulion_util::paths::sanitize_file_name(file_name)
            ),
            |p| assets.contains(p),
        );
        self.assets.borrow_mut().insert(path.clone(), data.to_vec());
        self.files_changed(false);
        path
    }

    fn discard_import(&self, path: &str) {
        self.discarded.borrow_mut().push(path.to_owned());
    }

    fn web_picture(&self, url: &str) -> WebPicture {
        let state = self
            .web_states
            .borrow()
            .get(url)
            .cloned()
            .unwrap_or_default();
        if state.is_empty() && self.web_shown.get() {
            self.load_web_picture(url, false);
            return WebPicture {
                state: "loading".into(),
                ..WebPicture::default()
            };
        }
        match state.as_str() {
            "ready" => {
                let file = self
                    .web_files
                    .borrow()
                    .get(url)
                    .cloned()
                    .unwrap_or_default();
                let format = file.rsplit('.').next().unwrap_or("").to_owned();
                if self.web_data_urls.get() {
                    // As the browser build hands them out (Workspace::webPicture): no file name
                    // to go by, nor a size.
                    let mime = if format == "svg" {
                        "image/svg+xml".to_owned()
                    } else {
                        format!("image/{format}")
                    };
                    let data = self
                        .web_sources
                        .borrow()
                        .get(url)
                        .cloned()
                        .unwrap_or_default();
                    let url = format!("data:{mime};base64,{}", brulion_qt::base64::encode(&data));
                    return WebPicture {
                        state,
                        url,
                        format,
                        ..WebPicture::default()
                    };
                }
                // (The C++ editor reads the cached file's size: picturesize.h.)
                let data = self
                    .web_sources
                    .borrow()
                    .get(url)
                    .cloned()
                    .unwrap_or_default();
                let size = picture_size_of(&format!("picture.{format}"), &data);
                WebPicture {
                    state,
                    url: file,
                    format,
                    width: size.map(|s| s.0),
                    height: size.map(|s| s.1),
                    ..WebPicture::default()
                }
            }
            "failed" => WebPicture {
                state,
                error: "Could not load the picture.".into(),
                ..WebPicture::default()
            },
            "" => WebPicture {
                state: "ask".into(),
                ..WebPicture::default()
            },
            _ => WebPicture {
                state,
                ..WebPicture::default()
            },
        }
    }

    fn load_web_picture(&self, url: &str, _for_download: bool) {
        if self
            .web_states
            .borrow()
            .get(url)
            .is_some_and(|s| s == "ready")
            || self.web_in_flight.borrow().iter().any(|(u, _)| u == url)
        {
            return;
        }
        self.web_states
            .borrow_mut()
            .insert(url.to_owned(), "loading".into());
        let fetch = self.web_fetches.get() + 1;
        self.web_fetches.set(fetch);
        self.web_in_flight
            .borrow_mut()
            .push((url.to_owned(), fetch));
        self.emit(HostEvent::WebPictureChanged(url.to_owned()));
    }

    fn web_picture_data(&self, url: &str) -> Option<(Vec<u8>, String)> {
        if self
            .web_states
            .borrow()
            .get(url)
            .is_none_or(|s| s != "ready")
        {
            return None;
        }
        let data = self
            .web_sources
            .borrow()
            .get(url)
            .cloned()
            .unwrap_or_default();
        let format = brulion_webpicture::sniff_format(&data).to_owned();
        Some((data, format))
    }

    fn pdf_thumbnail(&self, path: &str, page: u32) -> PdfThumbnail {
        self.pdf_asks.borrow_mut().push(format!("{path}#{page}"));
        self.pdf_thumbnails
            .borrow()
            .get(path)
            .cloned()
            .unwrap_or_else(|| PdfThumbnail {
                state: "loading".into(),
                ..PdfThumbnail::default()
            })
    }

    fn pdf_viewable(&self) -> bool {
        self.pdf_viewable.get()
    }

    fn open_in_other_app(&self, path: &str) -> bool {
        self.opened_elsewhere.borrow_mut().push(path.to_owned());
        true
    }

    fn now(&self) -> DateTime {
        self.clock()
    }

    fn vault_config(&self) -> ValueMap {
        let mut m = ValueMap::new();
        m.insert("journalsFolder".into(), Value::String("journals".into()));
        m.insert(
            "journalFileFormat".into(),
            Value::String("yyyy-MM-dd".into()),
        );
        m.insert("attachmentsFolder".into(), Value::String("assets".into()));
        m.insert("templatesFolder".into(), Value::String("templates".into()));
        m.insert("defaultReminderTime".into(), Value::String("09:00".into()));
        m.insert("weekStartsOn".into(), Value::Int(1));
        m.insert(
            "journalMode".into(),
            Value::String(self.journal_mode.borrow().clone()),
        );
        m.insert(
            "pageMode".into(),
            Value::String(self.page_mode.borrow().clone()),
        );
        m
    }

    fn render_html(&self, markdown: &str, _from_path: &str) -> String {
        self.render_calls.set(self.render_calls.get() + 1);
        format!("<pre>{}</pre>", brulion_qt::to_html_escaped(markdown))
    }

    fn html_to_markdown(&self, html: &str) -> String {
        self.html_conversions
            .borrow()
            .get(html)
            .cloned()
            .unwrap_or_default()
    }

    fn renders_macros(&self) -> bool {
        self.macros_on.get()
    }

    fn macro_view(&self, span: &MacroSpan, _path: &str) -> MacroView {
        self.macro_asks.set(self.macro_asks.get() + 1);
        // By "extension/name arguments", as the C++ fake keys them; one not set is pending.
        let mut name = format!("{}/{}", span.extension, span.name);
        if !span.arguments.is_empty() {
            name.push(' ');
            name.push_str(&span.arguments);
        }
        self.macro_views
            .borrow()
            .get(&name)
            .cloned()
            .unwrap_or(MacroView {
                state: MacroViewState::Pending,
                ..MacroView::default()
            })
    }

    fn suggest_macros(&self, prefix: &str, limit: usize) -> Vec<MacroSuggestion> {
        // The macros with a view set, by name (the C++'s QHash order is arbitrary: sorted here).
        let views = self.macro_views.borrow();
        let mut keys: Vec<&String> = views.keys().collect();
        keys.sort();
        let mut out = Vec::new();
        for key in keys {
            if out.len() >= limit {
                break;
            }
            let name = key.split(' ').next().unwrap_or_default();
            if brulion_qt::starts_with_ignoring_case(name, prefix) {
                out.push(MacroSuggestion {
                    title: name.to_owned(),
                    subtitle: "Makro".into(),
                    insert_text: format!("ext:{key}"),
                    hint: String::new(),
                    icon: "puzzle".into(),
                });
            }
        }
        out
    }

    fn embeddable_views(&self) -> Vec<EmbeddableView> {
        self.embeddable_views.borrow().clone()
    }

    /// The text set for the variable, `{args}` and `{date}` (the context's) filled in.
    fn template_variable(
        &self,
        extension: &str,
        name: &str,
        arguments: &str,
        context: &ValueMap,
    ) -> Option<String> {
        let text = self
            .variables
            .borrow()
            .get(&format!("{extension}/{name}"))
            .cloned()?;
        Some(
            text.replace("{args}", arguments)
                .replace("{date}", &crate::host::map_str(context, "date")),
        )
    }

    fn input_rules(&self) -> Vec<InputRule> {
        self.input_rules.borrow().clone()
    }

    fn tag_styles(&self) -> HashMap<String, TagStyle> {
        self.tag_styles.borrow().clone()
    }

    fn navigate(&self, route: &ValueMap, new_pane: bool) {
        self.controls
            .navigations
            .set(self.controls.navigations.get() + 1);
        *self.last_route.borrow_mut() = Some((route.clone(), new_pane));
    }

    fn open_url(&self, url: &str) {
        self.opened_urls.borrow_mut().push(url.to_owned());
    }

    fn set_task_status(&self, path: &str, line: usize, status: &str) -> bool {
        let wanted = blocktext::task_status_from_name(status);
        let Some(content) = self.files.borrow().get(path).cloned() else {
            return false;
        };
        if wanted.is_none() && !status.is_empty() {
            return false;
        }
        let edited = match wanted {
            Some(s) => brulion_markdown::set_task_status_logged(
                &content,
                line,
                s,
                &StatusLogOptions {
                    history: self.task_status_history.get(),
                    now: self.clock(),
                },
                &self.time_zone,
            ),
            None => brulion_markdown::remove_task_marker(&content, line),
        };
        if edited == content {
            return false;
        }
        self.files.borrow_mut().insert(path.to_owned(), edited);
        self.task_edits.set(self.task_edits.get() + 1);
        self.emit(HostEvent::FileChanged(path.to_owned()));
        self.files_changed(true);
        true
    }

    fn write_user_file(&self, url: &str, data: &[u8]) -> bool {
        let Some((folder, name)) = url.rsplit_once('/') else {
            return false;
        };
        if name.is_empty() || !self.user_folders.borrow().contains(folder) {
            return false;
        }
        self.user_files
            .borrow_mut()
            .insert(url.to_owned(), data.to_vec());
        true
    }

    fn read_user_file(&self, url: &str, max_bytes: u64) -> Option<Vec<u8>> {
        self.user_files
            .borrow()
            .get(url)
            .filter(|d| d.len() as u64 <= max_bytes)
            .cloned()
    }

    fn download_file(&self, data: &[u8], file_name: &str) -> bool {
        if !self.browser.get() {
            return false;
        }
        self.downloads
            .borrow_mut()
            .push((file_name.to_owned(), data.to_vec()));
        true
    }

    fn pick_file(&self, _filter: &str, _max_bytes: u64) -> Option<u64> {
        if !self.browser.get() {
            return None;
        }
        let ticket = self.next_ticket.get();
        self.next_ticket.set(ticket + 1);
        self.picks.borrow_mut().push(ticket);
        Some(ticket)
    }
}

/// The pixel size of the picture `bytes` named `file_name` (`picturesize.h`'s `pictureSize`, as
/// far as the fake needs it): the header of a PNG, JPEG, GIF, BMP or WebP; an SVG's root element's
/// `width` and `height` (numbers in pixels), else its `viewBox`'s. `None` when unknown.
pub fn picture_size_of(file_name: &str, bytes: &[u8]) -> Option<(u32, u32)> {
    if file_name.to_lowercase().ends_with(".svg") {
        let text: Vec<u16> = String::from_utf8_lossy(bytes).encode_utf16().collect();
        let tag = brulion_drawing::xml::first_start_tag(&text)?;
        if tag.name != "svg" {
            return None;
        }
        let attribute = |name: &str| {
            tag.attributes
                .iter()
                .find(|a| a.0 == name)
                .map(|a| a.1.trim().to_owned())
        };
        let number = |v: &str| {
            v.strip_suffix("px")
                .unwrap_or(v)
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|n| *n > 0.0)
        };
        if let (Some(w), Some(h)) = (attribute("width"), attribute("height"))
            && let (Some(w), Some(h)) = (number(&w), number(&h))
        {
            return Some((w.round() as u32, h.round() as u32));
        }
        let view_box = attribute("viewBox")?;
        let parts: Vec<f64> = view_box
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse().ok())
            .collect();
        return (parts.len() == 4 && parts[2] > 0.0 && parts[3] > 0.0)
            .then(|| (parts[2].round() as u32, parts[3].round() as u32));
    }
    let header = brulion_util::pictureheader::read_picture_header(bytes);
    header
        .is_valid()
        .then(|| (header.shown_width(), header.shown_height()))
}

/// The playground's sample page (`FakeEditorHost::sampleNote()`).
pub const SAMPLE_NOTE: &str = include_str!("fake_host/sample.md");
/// The playground's document-mode page (`FakeEditorHost::documentNote()`).
pub const DOCUMENT_NOTE: &str = include_str!("fake_host/document.md");
/// The sample recipe (`FakeEditorHost::recipeNote()`).
pub const RECIPE_NOTE: &str = include_str!("fake_host/recipe.md");

/// A transparent 1×1 PNG: the sample picture's bytes.
const SAMPLE_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae,
    0x42, 0x60, 0x82,
];
