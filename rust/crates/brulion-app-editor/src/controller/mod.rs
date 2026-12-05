//! [`PageController`] — one page in the block editor (`pagecontroller.h`): loads the file through
//! an [`EditorHost`], owns the [`BlockListModel`], runs every editing command on the
//! [`BlockDocument`] (each command one undo step storing only the changed blocks, a [`Delta`];
//! typing coalesces per block), saves debounced and at once on demand (an unresolved conflict
//! goes to a conflict copy, never over the other version), and follows changes made outside the
//! editor (reload when clean, three-way merge when dirty, a conflict otherwise). Saves are
//! compare-and-swap ([`EditorHost::write_if_unchanged`]).
//!
//! Rows are model rows (= document block indices); positions are byte offsets in the row's
//! *edit text* (`editText`: the body without the task marker and fence lines a view draws
//! itself). Rows and positions are `isize` with -1 for "none", as the C++'s `int`s (and -2 where
//! the C++ uses -2): the commands compare and step them as the C++ does.
//!
//! The C++'s signals are [`ControllerEvent`]s ([`PageController::take_events`]); its timers are
//! the owner's: [`PageController::save_timer_active`] / [`PageController::fire_save_timer`],
//! [`PageController::retry_timer`] / [`PageController::fire_retry_timer`], and a save queued
//! for the next turn of the event loop ([`PageController::run_queued`]). The host's signals come
//! in through [`PageController::handle_host_event`].
//!
//! # Where it matches Qt on purpose
//!
//! * The order of the C++'s state changes and signals within a command (events are recorded where
//!   the C++ emits).
//! * Undo steps are the C++'s `EditCommand`s on the ported `UndoStack` (redo on push, typing steps
//!   merging while the user types in one block, the step's focus before and after).
//!
//! # Differences
//!
//! * Byte offsets (R5); a common prefix of two texts (where a caret stays after normalisation,
//!   an input rule's typed range) never ends inside a character (the C++ can stop between the
//!   two UTF-16 units of a pair or the first unit of a differing character's encoding: there the
//!   Rust stands before the character).
//! * `writeIfUnchangedAsync`'s callback is a ticket the controller polls
//!   ([`PageController::poll_writes`]); writes the host completes inside its `read` are taken in
//!   right after that read, as the C++'s callback ran inside it.
//! * The clock is the host's ([`EditorHost::now`]) unless fixed ([`PageController::set_now`]);
//!   the merge function is the owner's (the C++ defaults to `sync::merge3`, not in Rust yet:
//!   without one a dirty page with another program's change is a conflict).
//! * `sourceTextWanted` is an event only: a source view hands its edits over as they happen
//!   ([`PageController::edit_source_text`]).

// (Items the streams porting the rest of the controller use: dead until their merge.)
#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use brulion_dates::{Date, UiLocale};
use brulion_markdown::{
    BlockChangeType, BlockDocument, BlockKind, Delta, EditResult, NoteMode, NoteModeSource,
    TaskStatus, Version,
};
use jiff::civil::DateTime;

use crate::blocktext::{self, BlockView, TextDelta};
use crate::host::{AsyncWrite, EditorHost, HostEvent, ValueMap, WriteResult};
use crate::model::{BlockListModel, ModelEvent, Uid};
use crate::undostack::{UndoCommand, UndoStack};

pub mod attachments;
pub mod blocks;
pub mod completion;
pub mod find;
pub mod links;
pub mod properties;
pub mod selection;
pub mod tables;
pub mod tokens;
pub mod vim;

/// A three-way merge's result (`MergeOutcome`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MergeOutcome {
    pub text: String,
    pub clean: bool,
}

/// Three-way merge of external changes while dirty: (base, local, remote).
pub type MergeFunction = Box<dyn Fn(&str, &str, &str) -> MergeOutcome>;

/// `{row, cursor}`: where an editing command leaves the caret (`caretResult`), or the reason a
/// read-only page refused it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaretResult {
    pub row: isize,
    pub cursor: isize,
    /// "readingMode" when a read-only page refused the command (`readOnlyResult()`), else "".
    pub reason: &'static str,
}

impl CaretResult {
    fn at(row: isize, cursor: isize) -> Self {
        CaretResult {
            row,
            cursor,
            reason: "",
        }
    }

    fn read_only() -> Self {
        CaretResult {
            row: -1,
            cursor: -1,
            reason: "readingMode",
        }
    }

    /// `ok` of the C++'s read-only map (only that map has it): false for a refusal.
    pub fn ok(&self) -> bool {
        self.reason.is_empty()
    }
}

/// What [`PageController::edit_source_text`] did with an edit (`SourceEditResult`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceEditResult {
    Applied,
    Unchanged,
    Refused,
    Unfit,
}

/// The controller's signals (`PageController`'s `Q_SIGNALS`).
#[derive(Debug, Clone, PartialEq)]
pub enum ControllerEvent {
    HostChanged,
    PathChanged,
    PathAboutToChange,
    DirtyChanged,
    LoadingChanged,
    ExistsChanged,
    ZoomChanged,
    SourceModeChanged,
    SourceTextChanged,
    SourceTextWanted,
    EditingRowChanged,
    CursorPositionChanged,
    SelectedRowChanged,
    SelectionChanged,
    UndoStateChanged,
    ConflictChanged,
    PaletteChanged,
    LocaleChanged,
    NowChanged,
    TodayChanged,
    SaveDelayChanged,
    FoldStateChanged,
    TitleRowChanged,
    ModeChanged,
    AllowNewBlockIdsChanged,
    ReadOnlyChanged,
    ActiveChanged,
    EditRefused,
    PagePropertiesChanged,
    LookChanged,
    NoteOptionsChanged,
    AttachmentFailed(String),
    CsvTableInserted {
        row: isize,
        truncated: bool,
    },
    CsvTableFailed(String),
    WebPicturesDownloaded {
        stored: usize,
        failed: Vec<String>,
    },
    /// The edit text of the row being edited changed by something other than typing: the view's
    /// text field follows (`editTextReset(row, text, cursor)`).
    EditTextReset {
        row: isize,
        text: String,
        cursor: isize,
    },
    Saved,
    SaveFailed,
    SaveStarted,
    ExternallyChanged(bool),
    FileRemoved,
}

/// Where the caret and the selection are (`PageController::Focus`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Focus {
    pub row: isize,
    pub cursor: isize,
    pub selection_anchor: isize,
    pub selection_focus: isize,
    pub selection_picks: Vec<isize>,
    /// [`Focus::KEEP_ZOOM`], or the zoomed row of this version.
    pub zoom: isize,
}

impl Focus {
    pub const KEEP_ZOOM: isize = -2;

    pub fn at(row: isize, cursor: isize) -> Self {
        Focus {
            row,
            cursor,
            selection_anchor: -1,
            selection_focus: -1,
            selection_picks: Vec::new(),
            zoom: Self::KEEP_ZOOM,
        }
    }
}

impl Default for Focus {
    fn default() -> Self {
        Focus::at(-1, -1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StepDirection {
    Undo,
    Redo,
}

static SERIALS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// One undo step: the change of the document plus where the caret was (`EditCommand`).
#[derive(Debug)]
pub(crate) struct EditCommand {
    serial: u64,
    delta: Delta,
    focus_before: Focus,
    focus_after: Focus,
    typing_uid: Uid,
    first: bool,
    mergeable: bool,
}

impl EditCommand {
    pub(crate) fn new(
        delta: Delta,
        focus_before: Focus,
        focus_after: Focus,
        typing_uid: Uid,
    ) -> Self {
        EditCommand {
            serial: SERIALS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1,
            delta,
            focus_before,
            focus_after,
            typing_uid,
            first: true,
            mergeable: false,
        }
    }

    pub(crate) fn delta(&self) -> &Delta {
        &self.delta
    }

    pub(crate) fn size(&self) -> usize {
        self.delta.size()
    }
}

impl UndoCommand<PageController> for EditCommand {
    fn undo(&mut self, c: &mut PageController) {
        c.apply_step(&self.delta, StepDirection::Undo, &self.focus_before);
    }

    fn redo(&mut self, c: &mut PageController) {
        if self.first {
            self.first = false;
            return;
        }
        c.apply_step(&self.delta, StepDirection::Redo, &self.focus_after);
    }

    fn id(&self) -> i32 {
        if self.typing_uid != 0 { 1 } else { -1 }
    }

    fn merge_with(&mut self, o: &Self, c: &mut PageController) -> bool {
        if self.typing_uid == 0 || o.typing_uid != self.typing_uid || !o.mergeable {
            return false;
        }
        let Some(merged) = c.model.document().composed(&self.delta, &o.delta, true) else {
            return false;
        };
        self.delta = merged;
        self.focus_after = o.focus_after.clone();
        true
    }
}

#[derive(Debug, Default, Clone)]
struct TypingSave {
    uid: Uid,
    saved: String,
    clean_possible: bool,
    clean_own: Vec<u8>,
}

/// One page in the block editor (see the module docs).
pub struct PageController {
    /// This controller's identity (the last cut's source).
    pub(crate) id: u64,
    pub(crate) host: Option<Rc<dyn EditorHost>>,
    pub(crate) path: String,
    shown: Option<(Rc<dyn EditorHost>, String)>,
    pub(crate) model: BlockListModel,
    model_seen: usize,
    pub(crate) undo: Option<UndoStack<EditCommand>>,
    pub(crate) undo_generation: u64,
    load_generation: u64,
    save_delay: u32,
    save_timer: bool,
    retry_timer: Option<u32>,
    queued_save: bool,
    saving: bool,
    write_in_flight: bool,
    write_ticket: Option<u64>,
    in_flight_text: String,
    write_generation: u64,
    edited_since_sent: bool,
    save_attempts: u32,
    failed_saves: u32,
    edits_discarded: bool,
    pub(crate) saved_text: String,
    typing_save: TypingSave,
    pub(crate) dirty: bool,
    loading: bool,
    pub(crate) loaded: bool,
    pub(crate) exists: bool,
    pub(crate) source_mode: bool,
    pub(crate) source_text: String,
    source_before: String,
    pub(crate) source_edited: bool,
    pub(crate) editing_uid: Uid,
    pub(crate) cursor: isize,
    /// The edit text `cursor` was given against (the C++ keeps a number of UTF-16 units and
    /// applies it to whatever the row holds later: [`carry_caret`]).
    pub(crate) cursor_text: String,
    pub(crate) selected_uid: Uid,
    pub(crate) anchor_uid: Uid,
    pub(crate) selection_count: usize,
    pub(crate) selection_first: isize,
    pub(crate) selection_last: isize,
    pub(crate) selection_anchor_row: isize,
    pub(crate) selection_focus_row: isize,
    pub(crate) picked_uids: Vec<Uid>,
    pub(crate) selection_contiguous: bool,
    pub(crate) selection_hold: u32,
    tracked: HashMap<i32, Uid>,
    next_track_handle: i32,
    pub(crate) conflict: bool,
    conflict_text: String,
    conflict_copy_path: String,
    conflict_copy_text: String,
    palette: ValueMap,
    pub(crate) locale: UiLocale,
    fixed_now: String,
    merge: Option<MergeFunction>,
    pub(crate) title_row: isize,
    pub(crate) mode: NoteMode,
    mode_source: i32,
    mode_key: Option<NoteMode>,
    keyless_mode: NoteMode,
    keyless_source: i32,
    allow_new_block_ids: bool,
    pub(crate) read_only: bool,
    active: bool,
    index_stale: bool,
    macros_stale: bool,
    pub(crate) props: properties::PropertiesState,
    pub(crate) tables: tables::TablesState,
    pub(crate) attachments: attachments::AttachmentsState,
    pub(crate) tokens: tokens::TokensState,
    pub(crate) selection: selection::SelectionState,
    pub(crate) command_depth: u32,
    command_before: Version,
    pub(crate) command_focus_before: Focus,
    pub(crate) typing_open: bool,
    pub(crate) typing_uid: Uid,
    /// The table cell (column, table row) of a table typing session; (-1, -2) for none.
    pub(crate) typing_cell: (i32, i32),
    pub(crate) undoing: bool,
    joining_steps: bool,
    focused_uid: Uid,
    focused_body: String,
    editor_space_uid: Uid,
    editor_space_tail: String,
    events: Vec<ControllerEvent>,
    pub(crate) time_zone: jiff::tz::TimeZone,
    pub(crate) vim: vim::VimState,
}

impl std::fmt::Debug for PageController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageController")
            .field("path", &self.path)
            .field("dirty", &self.dirty)
            .finish()
    }
}

impl Default for PageController {
    fn default() -> Self {
        Self::new()
    }
}

/// Markdown of a heading level `n` for an edit text that may already start with one.
pub(crate) fn with_heading(text: &str, level: usize) -> String {
    // ^\s{0,3}#{1,6}(\s+|$)
    let mut i = 0;
    let mut spaces = 0;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    while i < chars.len() && spaces < 3 && chars[i].1.is_whitespace() {
        i += 1;
        spaces += 1;
    }
    let mut hashes = 0;
    let mut j = i;
    while j < chars.len() && chars[j].1 == '#' && hashes < 6 {
        j += 1;
        hashes += 1;
    }
    let mut rest = text;
    if hashes > 0 {
        let mut k = j;
        while k < chars.len() && chars[k].1.is_whitespace() {
            k += 1;
        }
        if k > j || k == chars.len() {
            let end = chars.get(k).map_or(text.len(), |c| c.0);
            rest = &text[end..];
        }
    }
    format!("{} {rest}", "#".repeat(level))
}

/// `from..to` of a text block's body lies between the fence lines of code written in that block
/// (`insideOwnFence`).
pub(crate) fn inside_own_fence(body: &str, from: usize, to: usize) -> bool {
    let from = from.min(body.len());
    let to = to.clamp(from, body.len());
    blocktext::missing_closing_fence(body).is_empty()
        && (!blocktext::missing_closing_fence(&body[..from]).is_empty()
            || !blocktext::missing_closing_fence(&body[to..]).is_empty())
}

/// Two text blocks joined by a merge with a line break between them when `prev` ends with the
/// closing fence of its code (`joinedAfterFence`).
pub(crate) fn joined_after_fence(prev: &str, next: &str) -> Option<String> {
    if next.is_empty()
        || !blocktext::missing_closing_fence(prev).is_empty()
        || !blocktext::missing_closing_fence(next).is_empty()
        || blocktext::missing_closing_fence(&format!("{prev}{next}")).is_empty()
    {
        return None;
    }
    Some(format!("{prev}\n{next}"))
}

/// Where a caret at `cursor` of `before` is in `after`, the same text edited in one place
/// (`caretThroughEdit`).
pub(crate) fn caret_through_edit(before: &str, after: &str, cursor: isize) -> isize {
    let d = TextDelta::between(before, after);
    let from = d.from as isize;
    if cursor <= from {
        return cursor;
    }
    if cursor >= from + d.removed.len() as isize {
        return cursor + d.inserted.len() as isize - d.removed.len() as isize;
    }
    from + d.inserted.len() as isize
}

/// The length in bytes of the common prefix of `a` and `b`, at a character boundary of both.
pub(crate) fn common_prefix(a: &str, b: &str, limit: usize) -> usize {
    let mut same = 0;
    for ((i, ca), cb) in a.char_indices().zip(b.chars()) {
        if i >= limit || ca != cb {
            break;
        }
        same = i + ca.len_utf8();
    }
    same.min(limit)
}

impl PageController {
    pub fn new() -> Self {
        let mut c = PageController {
            id: selection::next_controller_id(),
            host: None,
            path: String::new(),
            shown: None,
            model: BlockListModel::new(),
            model_seen: 0,
            undo: Some(UndoStack::new()),
            undo_generation: 0,
            load_generation: 0,
            save_delay: 400,
            save_timer: false,
            retry_timer: None,
            queued_save: false,
            saving: false,
            write_in_flight: false,
            write_ticket: None,
            in_flight_text: String::new(),
            write_generation: 0,
            edited_since_sent: false,
            save_attempts: 0,
            failed_saves: 0,
            edits_discarded: false,
            saved_text: String::new(),
            typing_save: TypingSave::default(),
            dirty: false,
            loading: false,
            loaded: false,
            exists: false,
            source_mode: false,
            source_text: String::new(),
            source_before: String::new(),
            source_edited: false,
            editing_uid: 0,
            cursor: -1,
            cursor_text: String::new(),
            selected_uid: 0,
            anchor_uid: 0,
            selection_count: 0,
            selection_first: -1,
            selection_last: -1,
            selection_anchor_row: -1,
            selection_focus_row: -1,
            picked_uids: Vec::new(),
            selection_contiguous: true,
            selection_hold: 0,
            tracked: HashMap::new(),
            next_track_handle: 1,
            conflict: false,
            conflict_text: String::new(),
            conflict_copy_path: String::new(),
            conflict_copy_text: String::new(),
            palette: ValueMap::new(),
            locale: UiLocale::Polish,
            fixed_now: String::new(),
            merge: None,
            title_row: -1,
            mode: NoteMode::Outline,
            mode_source: -1,
            mode_key: None,
            keyless_mode: NoteMode::Outline,
            keyless_source: -1,
            allow_new_block_ids: true,
            read_only: false,
            active: true,
            index_stale: false,
            macros_stale: false,
            props: properties::PropertiesState::default(),
            tables: tables::TablesState::default(),
            attachments: attachments::AttachmentsState::default(),
            tokens: tokens::TokensState::default(),
            selection: selection::SelectionState::default(),
            command_depth: 0,
            command_before: Version::default(),
            command_focus_before: Focus::default(),
            typing_open: false,
            typing_uid: 0,
            typing_cell: (-1, -2),
            undoing: false,
            joining_steps: false,
            focused_uid: 0,
            focused_body: String::new(),
            editor_space_uid: 0,
            editor_space_tail: String::new(),
            events: Vec::new(),
            time_zone: jiff::tz::TimeZone::UTC,
            vim: vim::VimState::default(),
        };
        c.rebuild_palette();
        c.sync_model();
        c
    }

    // --- Events and hooks --------------------------------------------------------------------

    /// The controller's events since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<ControllerEvent> {
        self.sync_model();
        std::mem::take(&mut self.events)
    }

    /// The events not taken yet.
    pub fn events(&self) -> &[ControllerEvent] {
        &self.events
    }

    pub(crate) fn emit(&mut self, e: ControllerEvent) {
        // What the C++ connected to its own signals: the title row follows the zoom and the path,
        // the page properties the zoom and source mode.
        let (title, properties) = match e {
            ControllerEvent::ZoomChanged => (true, true),
            ControllerEvent::PathChanged => (true, false),
            ControllerEvent::SourceModeChanged => (false, true),
            _ => (false, false),
        };
        self.vim.note_event(&e);
        self.events.push(e);
        if title {
            self.update_title_row();
        }
        if properties {
            self.update_page_properties();
        }
    }

    /// The model's events (rows, roles) — the view's.
    pub fn take_model_events(&mut self) -> Vec<ModelEvent> {
        self.sync_model();
        self.model_seen = 0;
        self.model.take_events()
    }

    /// Runs what the C++ connected to the model's signals (the title row, the page properties)
    /// for the model events since the last call.
    pub(crate) fn sync_model(&mut self) {
        let events = self.model.events();
        if self.model_seen >= events.len() {
            self.model_seen = events.len();
            return;
        }
        let fresh: Vec<ModelEvent> = events[self.model_seen..].to_vec();
        self.model_seen = events.len();
        // (The page a cut came from answers whether it has the cut ids again.)
        self.follow_cut_source();
        for e in fresh {
            self.vim.note_model_event(&e);
            match e {
                ModelEvent::Reset
                | ModelEvent::Inserted { .. }
                | ModelEvent::Removed { .. }
                | ModelEvent::Moved { .. } => {
                    self.update_title_row();
                    self.update_page_properties();
                }
                ModelEvent::Changed { first, .. } => {
                    if first as isize <= self.title_row.max(1) {
                        self.update_title_row();
                    }
                    if first <= 1 {
                        self.update_page_properties();
                    }
                }
                _ => {}
            }
            // (A hook may have changed the model again.)
        }
        if self.model_seen < self.model.events().len() {
            self.sync_model();
        }
    }

    /// The host's signal `event` (whoever owns the host hands each to its editors).
    pub fn handle_host_event(&mut self, event: &HostEvent) {
        match event {
            HostEvent::FileChanged(path) => self.on_file_changed(path),
            HostEvent::SaveOpenEditorsRequested => self.flush(),
            HostEvent::EditsDiscarded(path) => self.on_edits_discarded(path),
            HostEvent::IndexChanged => self.on_index_changed(),
            HostEvent::WebPictureChanged(url) => self.on_web_picture_changed(url),
            HostEvent::PdfThumbnailChanged(path) => self.model.pdf_thumbnail_changed(path),
            HostEvent::MacrosChanged => self.on_macros_changed(),
            HostEvent::TagStylesChanged => self.model.follow_tag_styles(),
            HostEvent::WritesCompleted => self.poll_writes(),
            HostEvent::FilesPicked { ticket, files } => self.on_files_picked(*ticket, files),
        }
        self.sync_model();
    }

    // --- Properties ---------------------------------------------------------------------------

    pub fn host(&self) -> Option<&Rc<dyn EditorHost>> {
        self.host.as_ref()
    }

    pub fn set_host(&mut self, host: Option<Rc<dyn EditorHost>>) {
        let same = match (&self.host, &host) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.flush();
        self.host = host.clone();
        self.model.set_host(host);
        self.show_file();
        self.emit(ControllerEvent::HostChanged);
        if self.host.is_some() && !self.path.is_empty() {
            self.load();
        }
        self.sync_model();
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn set_path(&mut self, path: &str) {
        if self.path == path {
            return;
        }
        if self.loaded {
            self.emit(ControllerEvent::PathAboutToChange);
        }
        self.flush();
        self.path = path.to_owned();
        self.load_generation += 1;
        self.model.set_path(path);
        self.show_file();
        self.emit(ControllerEvent::PathChanged);
        if self.host.is_some() && !self.path.is_empty() {
            self.load();
        }
        self.sync_model();
    }

    /// Page title (file base name without .md).
    pub fn title(&self) -> String {
        brulion_util::paths::page_title(&self.path).to_owned()
    }

    pub fn blocks(&self) -> &BlockListModel {
        &self.model
    }

    /// The model, for view-only state (table filters).
    pub fn blocks_mut(&mut self) -> &mut BlockListModel {
        &mut self.model
    }

    pub fn dirty(&self) -> bool {
        self.dirty
    }

    pub fn loading(&self) -> bool {
        self.loading
    }

    pub fn loaded(&self) -> bool {
        self.loaded
    }

    pub fn exists(&self) -> bool {
        self.exists
    }

    pub(crate) fn valid_row(&self, row: isize) -> bool {
        row >= 0 && (row as usize) < self.model.count()
    }

    pub(crate) fn row_of(&self, uid: Uid) -> isize {
        self.model.row_of_uid(uid).map_or(-1, |r| r as isize)
    }

    pub(crate) fn uid_at(&self, row: isize) -> Uid {
        if row < 0 {
            0
        } else {
            self.model.uid_at(row as usize)
        }
    }

    pub(crate) fn edit_text_at(&self, row: isize) -> String {
        if row < 0 {
            String::new()
        } else {
            self.model.edit_text_at(row as usize)
        }
    }

    pub(crate) fn is_visible(&self, row: isize) -> bool {
        row >= 0 && self.model.is_row_visible(row as usize)
    }

    pub(crate) fn is_collapsed(&self, row: isize) -> bool {
        row >= 0 && self.model.is_collapsed(row as usize)
    }

    pub(crate) fn parent_of(&self, row: isize) -> isize {
        if row < 0 {
            return -1;
        }
        self.model
            .document()
            .parent(row as usize)
            .map_or(-1, |p| p as isize)
    }

    /// Row of the zoomed block (-1: whole page).
    pub fn zoom_block(&self) -> isize {
        if self.model.zoom_uid() != 0 {
            self.row_of(self.model.zoom_uid())
        } else {
            -1
        }
    }

    /// Zoom path: (row, title) from the outermost ancestor to the zoomed block.
    pub fn breadcrumb(&self) -> Vec<(isize, String)> {
        let doc = self.model.document();
        let mut out = Vec::new();
        let mut i = self.zoom_block();
        while i >= 0 {
            out.push((i, blocktext::plain_text_of(doc.at(i as usize), 40)));
            i = self.parent_of(i);
        }
        out.reverse();
        out
    }

    pub fn source_mode(&self) -> bool {
        self.source_mode
    }

    pub fn editing_row(&self) -> isize {
        if self.editing_uid != 0 {
            self.row_of(self.editing_uid)
        } else {
            -1
        }
    }

    pub fn set_editing_row(&mut self, row: isize) {
        if row < 0 {
            self.stop_editing();
        } else {
            self.start_editing(row, self.cursor);
        }
    }

    /// The caret in the edited row's text now (bytes; -1 none).
    pub fn cursor_position(&self) -> isize {
        self.cursor_in_current()
    }

    /// The caret as the C++ counts it: UTF-16 units of the text it was given against (a facade's
    /// `cursorPosition`; it may lie past a shorter text the row holds now, as the C++'s does).
    pub fn cursor_position_utf16(&self) -> isize {
        if self.cursor < 0 {
            return self.cursor;
        }
        utf16_units_before(&self.cursor_text, self.cursor as usize) as isize
    }

    pub fn set_cursor_position(&mut self, cursor: isize) {
        if self.cursor == cursor {
            return;
        }
        self.cursor = cursor;
        self.cursor_text = self.edit_text_at(self.editing_row());
        self.emit(ControllerEvent::CursorPositionChanged);
    }

    pub fn selected_row(&self) -> isize {
        if self.selected_uid != 0 {
            self.row_of(self.selected_uid)
        } else {
            -1
        }
    }

    pub fn set_selected_row(&mut self, row: isize) {
        let uid = if self.valid_row(row) {
            self.uid_at(row)
        } else {
            0
        };
        if uid == self.selected_uid && uid == self.anchor_uid && self.picked_uids.is_empty() {
            return;
        }
        self.picked_uids.clear();
        self.selected_uid = uid;
        self.anchor_uid = uid;
        self.update_selection();
    }

    pub fn selection_anchor_row(&self) -> isize {
        if self.anchor_uid != 0 {
            self.row_of(self.anchor_uid)
        } else {
            -1
        }
    }

    pub fn selection_count(&self) -> usize {
        self.selection_count
    }

    pub fn selection_first_row(&self) -> isize {
        self.selection_first
    }

    pub fn selection_last_row(&self) -> isize {
        self.selection_last
    }

    pub fn multi_selection(&self) -> bool {
        self.selection_count > 1
    }

    pub fn selection_picked(&self) -> bool {
        !self.picked_uids.is_empty()
    }

    pub fn selection_contiguous(&self) -> bool {
        self.selection_contiguous
    }

    pub fn can_undo(&self) -> bool {
        self.undo.as_ref().is_some_and(|u| u.can_undo())
    }

    pub fn can_redo(&self) -> bool {
        self.undo.as_ref().is_some_and(|u| u.can_redo())
    }

    /// Bytes held by the undo history.
    pub fn undo_history_size(&self) -> usize {
        let Some(u) = &self.undo else { return 0 };
        (0..u.count())
            .filter_map(|i| u.command(i))
            .map(EditCommand::size)
            .sum()
    }

    pub fn conflict(&self) -> bool {
        self.conflict
    }

    pub fn conflict_text(&self) -> &str {
        &self.conflict_text
    }

    pub fn palette(&self) -> &ValueMap {
        &self.palette
    }

    pub fn set_palette(&mut self, palette: ValueMap) {
        if self.palette == palette {
            return;
        }
        self.palette = palette;
        self.rebuild_palette();
        self.emit(ControllerEvent::PaletteChanged);
        self.sync_model();
    }

    fn rebuild_palette(&mut self) {
        self.model
            .set_palette(crate::model::renderer_palette(&self.palette));
    }

    /// "pl" | "en" | "de".
    pub fn locale(&self) -> &'static str {
        brulion_dates::language_code(self.locale)
    }

    pub fn set_locale(&mut self, locale: &str) {
        let language = brulion_dates::ui_locale_or(locale);
        if language == self.locale {
            return;
        }
        self.locale = language;
        self.model.set_locale(language);
        self.emit(ControllerEvent::LocaleChanged);
        self.sync_model();
    }

    /// The fixed clock "YYYY-MM-DD HH:mm"; "" = the host's clock.
    pub fn now(&self) -> &str {
        &self.fixed_now
    }

    pub fn set_now(&mut self, now: &str) {
        if self.fixed_now == now {
            return;
        }
        self.fixed_now = now.to_owned();
        let before = self.model.today();
        let today = self.today();
        self.model.set_today(Some(today));
        self.emit(ControllerEvent::NowChanged);
        if self.model.today() != before {
            self.emit(ControllerEvent::TodayChanged);
        }
        self.sync_model();
    }

    /// "YYYY-MM-DD" of the day rendered dates are relative to.
    pub fn today_date(&self) -> String {
        self.model
            .today()
            .map(brulion_dates::iso_date)
            .unwrap_or_default()
    }

    /// The day changed (midnight): dates render again for the new day.
    pub fn refresh_today(&mut self) {
        let day = self.today();
        if Some(day) == self.model.today() {
            return;
        }
        self.model.set_today(Some(day));
        self.emit(ControllerEvent::TodayChanged);
        self.sync_model();
    }

    /// The fixed clock, else the host's.
    pub fn current_date_time(&self) -> DateTime {
        if !self.fixed_now.is_empty()
            && let Some(spec) = brulion_dates::parse_date_spec(&self.fixed_now)
        {
            return spec
                .date
                .to_datetime(spec.time.unwrap_or(jiff::civil::Time::midnight()));
        }
        self.host
            .as_ref()
            .map_or(DateTime::constant(2000, 1, 1, 0, 0, 0, 0), |h| h.now())
    }

    pub(crate) fn today(&self) -> Date {
        self.current_date_time().date()
    }

    /// The local time zone (task clocks; the C++: the system's).
    pub fn set_time_zone(&mut self, zone: jiff::tz::TimeZone) {
        self.time_zone = zone.clone();
        self.model.set_time_zone(zone);
        self.sync_model();
    }

    pub fn save_delay(&self) -> u32 {
        self.save_delay
    }

    pub fn set_save_delay(&mut self, ms: u32) {
        if ms == self.save_delay {
            return;
        }
        self.save_delay = ms;
        self.emit(ControllerEvent::SaveDelayChanged);
    }

    /// The debounced save is due when the owner's timer of [`Self::save_delay`] ms fires.
    pub fn save_timer_active(&self) -> bool {
        self.save_timer
    }

    /// The save timer fired.
    pub fn fire_save_timer(&mut self) {
        if self.save_timer {
            self.save_timer = false;
            self.save_in_background();
            self.sync_model();
        }
    }

    /// The retry of a failed save is due after this many ms.
    pub fn retry_timer(&self) -> Option<u32> {
        self.retry_timer
    }

    /// The retry timer fired.
    pub fn fire_retry_timer(&mut self) {
        if self.retry_timer.take().is_some()
            && self.dirty
            && !self.conflict
            && !self.write_in_flight
        {
            self.save_in_background();
            self.sync_model();
        }
    }

    /// Work queued for the next turn of the event loop (a save again after another program's
    /// change); whether there was some.
    pub fn run_queued(&mut self) -> bool {
        if !std::mem::take(&mut self.queued_save) {
            return false;
        }
        self.save_in_background();
        self.sync_model();
        true
    }

    fn start_save_timer(&mut self) {
        self.save_timer = true;
    }

    fn stop_save_timer(&mut self) {
        self.save_timer = false;
    }

    /// Lines of folded blocks (for the shell to persist per device).
    pub fn fold_state(&self) -> Vec<usize> {
        let mut lines: Vec<usize> = self
            .model
            .collapsed_uids()
            .iter()
            .filter_map(|uid| self.model.row_of_uid(*uid))
            .map(|r| self.model.document().at(r).line)
            .collect();
        lines.sort_unstable();
        lines
    }

    pub fn title_row(&self) -> isize {
        self.title_row
    }

    pub fn queries_available(&self) -> bool {
        self.host.as_ref().is_some_and(|h| h.queries_available())
    }

    /// "outline" | "document".
    pub fn mode(&self) -> &'static str {
        brulion_markdown::note_mode_name(self.mode)
    }

    /// "frontmatter" | "journal" | "heuristic" | "default".
    pub fn mode_source(&self) -> &'static str {
        match self.mode_source {
            x if x == NoteModeSource::Frontmatter as i32 => "frontmatter",
            x if x == NoteModeSource::JournalDefault as i32 => "journal",
            x if x == NoteModeSource::Heuristic as i32 => "heuristic",
            _ => "default",
        }
    }

    pub fn document_mode(&self) -> bool {
        self.mode == NoteMode::Document
    }

    pub fn note_mode(&self) -> NoteMode {
        self.mode
    }

    pub fn allow_new_block_ids(&self) -> bool {
        self.allow_new_block_ids
    }

    pub fn set_allow_new_block_ids(&mut self, allow: bool) {
        if allow == self.allow_new_block_ids {
            return;
        }
        self.allow_new_block_ids = allow;
        self.emit(ControllerEvent::AllowNewBlockIdsChanged);
    }

    pub fn read_only(&self) -> bool {
        self.read_only
    }

    pub fn set_read_only(&mut self, on: bool) {
        if on == self.read_only {
            return;
        }
        if on {
            self.set_source_mode(false);
            self.stop_editing();
            self.typing_open = false;
        }
        self.read_only = on;
        self.emit(ControllerEvent::ReadOnlyChanged);
        self.sync_model();
    }

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn set_active(&mut self, active: bool) {
        if active == self.active {
            return;
        }
        self.active = active;
        self.follow_stale_rows();
        self.emit(ControllerEvent::ActiveChanged);
        self.sync_model();
    }

    /// An index change waits for the rows to be shown again.
    pub fn index_stale(&self) -> bool {
        self.index_stale
    }

    /// The status a checkbox click gives: todo/doing/deferred → "done", done/cancelled → "todo".
    pub fn toggled_status(status: &str) -> &'static str {
        match status {
            "done" | "cancelled" => "todo",
            "" => "",
            _ => "done",
        }
    }

    /// The status a task slash command sets; `None` for other commands.
    pub fn slash_task_status(command: &str) -> Option<&'static str> {
        Some(match command {
            "task" => "todo",
            "taskDoing" => "doing",
            "taskDone" => "done",
            "taskWaiting" => "deferred",
            "taskCancelled" => "cancelled",
            "taskNone" => "",
            _ => return None,
        })
    }

    pub fn set_merge_function(&mut self, merge: Option<MergeFunction>) {
        self.merge = merge;
    }

    /// Current document text.
    pub fn text(&self) -> String {
        self.model.text()
    }

    /// The text last read from or written to the file (merge base).
    pub fn saved_text(&self) -> &str {
        &self.saved_text
    }

    pub fn write_in_flight(&self) -> bool {
        self.write_in_flight
    }

    fn on_macros_changed(&mut self) {
        self.macros_stale = !self.active || self.source_mode;
        if !self.macros_stale {
            self.model.follow_macros();
        }
    }

    fn on_index_changed(&mut self) {
        self.props.notebook_types.take();
        self.index_stale = !self.active || self.source_mode;
        if !self.active {
            return;
        }
        if !self.source_mode {
            self.model.follow_index();
        }
        self.update_look();
    }

    fn follow_stale_rows(&mut self) {
        if !self.active {
            return;
        }
        if self.index_stale {
            self.on_index_changed();
        }
        if self.macros_stale {
            self.on_macros_changed();
        }
    }

    /// Refuses an edit of a read-only page (`editRefused`).
    pub(crate) fn refuses_edit(&mut self) -> bool {
        if !self.read_only {
            return false;
        }
        self.emit(ControllerEvent::EditRefused);
        true
    }

    // --- Loading and saving -------------------------------------------------------------------------

    fn flush(&mut self) {
        if !self.conflict {
            self.save();
        }
        if self.conflict {
            self.write_conflict_copy();
        }
    }

    /// The page goes (the C++ destructor): unsaved edits are written (or copied) first.
    pub fn close(&mut self) {
        self.flush();
        self.path.clear();
        self.show_file();
    }

    /// The app left the front (the C++: `AppActivity`'s state changed to anything but active;
    /// Android may then kill the process without running destructors): unsaved edits are written
    /// now, an unresolved conflict's local text to its conflict copy.
    pub fn suspend(&mut self) {
        self.flush();
        self.sync_model();
    }

    /// The application quits (`QCoreApplication::aboutToQuit`): as [`Self::suspend`], before the
    /// view tears the page down.
    pub fn quit(&mut self) {
        self.flush();
        self.sync_model();
    }

    /// Reads `path` through the host and takes in the results of own writes the host completed
    /// meanwhile (the C++'s callbacks ran inside the host's `read`).
    fn host_read(&mut self, path: &str) -> Option<String> {
        let host = self.host.clone()?;
        let r = host.read(path);
        self.poll_writes();
        r
    }

    /// (Re)load the page from the host (discards unsaved changes: save first).
    pub fn load(&mut self) {
        if self.host.is_none() || self.path.is_empty() {
            return;
        }
        self.wait_for_own_write();
        self.write_generation += 1;
        self.load_generation += 1;
        self.save_attempts = 0;
        self.failed_saves = 0;
        self.retry_timer = None;
        self.stop_save_timer();
        self.edits_discarded = false;
        self.loading = true;
        self.emit(ControllerEvent::LoadingChanged);
        let path = self.path.clone();
        let content = self.host_read(&path);
        let ok = content.is_some();
        let content = content.unwrap_or_default();
        let had_zoom = self.model.zoom_uid() != 0;
        let today = self.today();
        self.model.set_today(Some(today));
        self.model.reset_content(&content);
        self.sync_model();
        self.saved_text = content;
        if let Some(u) = &mut self.undo
            && u.clear().is_some()
        {
            self.events.push(ControllerEvent::UndoStateChanged);
        }
        self.undo_generation += 1;
        self.typing_open = false;
        self.editing_uid = 0;
        self.reset_selection();
        for uid in self.tracked.values_mut() {
            *uid = 0;
        }
        self.cursor = -1;
        self.set_conflict(false, "");
        self.set_dirty(false);
        if self.source_mode {
            self.source_text = self.saved_text.clone();
            self.emit(ControllerEvent::SourceTextChanged);
        }
        let mut folded = HashSet::new();
        {
            let doc = self.model.document();
            for i in 0..doc.count() {
                if doc.has_children(i) && collapsed_property(&doc.at(i).body) {
                    folded.insert(doc.at(i).uid);
                }
            }
        }
        if !folded.is_empty() {
            self.model.set_collapsed_uids(folded);
        }
        self.resolve_mode(true, None);
        self.loaded = true;
        if self.exists != ok {
            self.exists = ok;
            self.emit(ControllerEvent::ExistsChanged);
        }
        self.loading = false;
        self.emit(ControllerEvent::LoadingChanged);
        self.emit(ControllerEvent::EditingRowChanged);
        self.emit(ControllerEvent::SelectedRowChanged);
        self.update_selection();
        if had_zoom {
            self.emit(ControllerEvent::ZoomChanged);
        }
        self.emit(ControllerEvent::FoldStateChanged);
        self.sync_model();
    }

    /// The autosave: like [`Self::save`], the host's write maybe finishing later.
    pub fn save_in_background(&mut self) {
        self.stop_save_timer();
        if self.host.is_none()
            || self.path.is_empty()
            || !self.loaded
            || self.saving
            || self.write_in_flight
        {
            return;
        }
        if self.edits_discarded {
            self.set_dirty(false);
            return;
        }
        if self.conflict || !self.dirty {
            return;
        }
        if self.source_mode {
            self.emit(ControllerEvent::SourceTextWanted);
            if !self.dirty {
                return;
            }
        }
        let content = if self.source_mode {
            self.source_text.clone()
        } else {
            self.text_to_save()
        };
        if !self.exists && is_blank_page(&content) {
            self.set_dirty(false);
            return;
        }
        self.write_in_flight = true;
        self.in_flight_text = content.clone();
        self.edited_since_sent = false;
        self.write_generation += 1;
        let generation = self.write_generation;
        let host = self.host.clone().unwrap();
        let path = self.path.clone();
        match host.write_if_unchanged_async(&path, &content, &self.saved_text) {
            AsyncWrite::Done(result) => self.background_write_done(generation, &content, result),
            AsyncWrite::Pending(ticket) => self.write_ticket = Some(ticket),
        }
        if self.write_in_flight && generation == self.write_generation {
            self.emit(ControllerEvent::SaveStarted);
        }
    }

    /// Takes in the result of the write in flight when the host has it.
    pub fn poll_writes(&mut self) {
        let (Some(ticket), Some(host)) = (self.write_ticket, self.host.clone()) else {
            return;
        };
        if let Some(result) = host.take_write_result(ticket) {
            self.write_ticket = None;
            let content = self.in_flight_text.clone();
            let generation = self.write_generation;
            self.background_write_done(generation, &content, result);
        }
    }

    fn background_write_done(&mut self, generation: u64, content: &str, result: WriteResult) {
        if generation != self.write_generation || !self.write_in_flight {
            return;
        }
        self.write_in_flight = false;
        self.write_ticket = None;
        self.in_flight_text.clear();
        match result {
            WriteResult::Written => {
                self.save_attempts = 0;
                self.failed_saves = 0;
                self.saved_text = content.to_owned();
                if !self.exists {
                    self.exists = true;
                    self.emit(ControllerEvent::ExistsChanged);
                }
                if self.edits_discarded || !self.edited_since_sent {
                    self.set_dirty(false);
                } else {
                    let now = if self.source_mode {
                        self.source_text.clone()
                    } else {
                        self.text_to_save()
                    };
                    self.set_dirty(now != self.saved_text);
                }
                self.emit(ControllerEvent::Saved);
                if self.dirty && !self.conflict {
                    self.start_save_timer();
                }
                return;
            }
            WriteResult::Failed => {
                self.save_attempts = 0;
                self.emit(ControllerEvent::SaveFailed);
                if self.dirty && !self.conflict && !self.edits_discarded && self.failed_saves < 6 {
                    self.retry_timer = Some(30_000.min(2_000 << self.failed_saves));
                    self.failed_saves += 1;
                }
                return;
            }
            WriteResult::Changed => {}
        }
        let path = self.path.clone();
        self.on_file_changed(&path);
        self.stop_save_timer();
        if self.conflict || !self.dirty {
            self.save_attempts = 0;
            return;
        }
        self.save_attempts += 1;
        if self.save_attempts >= 3 {
            self.save_attempts = 0;
            self.start_save_timer();
            return;
        }
        self.queued_save = true;
    }

    /// save(), then the file line where `row`'s block starts (-1 for an invalid row).
    pub fn saved_line_at(&mut self, row: isize) -> isize {
        self.save();
        if row < 0 {
            return -1;
        }
        self.model.line_at(row as usize).map_or(-1, |l| l as isize)
    }

    fn wait_for_own_write(&mut self) {
        if self.write_in_flight
            && let Some(h) = self.host.clone()
        {
            h.wait_for_writes();
            self.poll_writes();
        }
        if self.write_in_flight {
            self.write_generation += 1;
            self.write_in_flight = false;
            self.write_ticket = None;
            self.in_flight_text.clear();
        }
    }

    /// Write now when dirty. False when the write failed or a conflict waits for the user.
    pub fn save(&mut self) -> bool {
        self.stop_save_timer();
        self.wait_for_own_write();
        self.stop_save_timer();
        if self.host.is_none() || self.path.is_empty() || !self.loaded || self.saving {
            return false;
        }
        if self.edits_discarded {
            self.set_dirty(false);
            return true;
        }
        if self.conflict {
            return false;
        }
        if !self.dirty {
            return true;
        }
        if self.source_mode {
            self.emit(ControllerEvent::SourceTextWanted);
            if !self.dirty {
                return true;
            }
        }
        let mut content;
        let mut attempt = 0;
        loop {
            content = if self.source_mode {
                self.source_text.clone()
            } else {
                self.text_to_save()
            };
            if !self.exists && is_blank_page(&content) {
                self.set_dirty(false);
                return true;
            }
            self.saving = true;
            let host = self.host.clone().unwrap();
            let path = self.path.clone();
            let result = host.write_if_unchanged(&path, &content, &self.saved_text);
            self.poll_writes();
            self.saving = false;
            if result == WriteResult::Written {
                break;
            }
            if result == WriteResult::Failed {
                self.emit(ControllerEvent::SaveFailed);
                return false;
            }
            self.on_file_changed(&path);
            self.stop_save_timer();
            if self.conflict {
                return false;
            }
            if !self.dirty {
                return true;
            }
            if attempt >= 2 {
                self.start_save_timer();
                return false;
            }
            attempt += 1;
        }
        self.saved_text = content;
        if !self.exists {
            self.exists = true;
            self.emit(ControllerEvent::ExistsChanged);
        }
        self.set_dirty(false);
        self.emit(ControllerEvent::Saved);
        true
    }

    /// The file was renamed or moved: the page follows to `new_path` keeping edits, undo and the
    /// caret.
    pub fn follow_rename(&mut self, old_path: &str, new_path: &str) {
        if old_path.is_empty()
            || old_path != self.path
            || new_path.is_empty()
            || new_path == self.path
        {
            return;
        }
        self.path = new_path.to_owned();
        self.model.set_path(new_path);
        self.conflict_copy_path.clear();
        self.show_file();
        self.emit(ControllerEvent::PathChanged);
        if self.host.is_none() || !self.loaded {
            return;
        }
        let content = self.host_read(new_path);
        if content.is_some() && !self.exists {
            self.exists = true;
            self.emit(ControllerEvent::ExistsChanged);
        }
        match content {
            Some(c) if c != self.saved_text => self.on_file_changed(new_path),
            _ => {
                if self.dirty && !self.conflict {
                    self.start_save_timer();
                }
            }
        }
        self.sync_model();
    }

    pub(crate) fn text_to_save(&self) -> String {
        self.text_to_save_line(None).0
    }

    /// The text to save and, for `line_of`, the file line its block starts on there.
    fn text_to_save_line(&self, line_of: Option<usize>) -> (String, Option<usize>) {
        let doc = self.model.document();
        let mut closed: Option<BlockDocument> = None;
        let set_body = |closed: &mut Option<BlockDocument>, row: usize, body: &str| {
            if closed.is_none() {
                *closed = Some(doc.clone());
            }
            closed.as_mut().unwrap().set_body(row, body);
        };
        for i in 0..doc.count().saturating_sub(1) {
            let body = blocktext::lone_fence_closed(doc.at(i));
            if !body.is_empty() && blocktext::lone_fence_runs_on(doc, i) {
                set_body(&mut closed, i, &body);
            }
        }
        let spaced = if self.editor_space_uid != 0 {
            self.row_of(self.editor_space_uid)
        } else {
            -1
        };
        if self.valid_row(spaced) {
            let body = self.body_without_editor_space(doc.at(spaced as usize));
            if !body.is_empty() {
                set_body(&mut closed, spaced as usize, &body);
            }
        }
        let line = line_of.filter(|&l| l < doc.count()).map(|l| match &closed {
            Some(c) => c.at(l).line,
            None => doc.at(l).line,
        });
        (closed.map_or_else(|| self.text(), |c| c.text()), line)
    }

    fn body_without_editor_space(&self, entry: &brulion_markdown::BlockEntry) -> String {
        if self.editor_space_uid == 0
            || entry.uid != self.editor_space_uid
            || !entry.body.ends_with(&self.editor_space_tail)
        {
            return String::new();
        }
        entry.body[..entry.body.len() - 1].to_owned()
    }

    /// The space a view's text field keeps at the end of the edited block (`rememberEditorSpace`).
    pub fn remember_editor_space(&mut self, row: isize, tail: &str) {
        if !self.valid_row(row) || self.editing_row() != row || !tail.ends_with(' ') {
            return;
        }
        self.editor_space_uid = self.uid_at(row);
        self.editor_space_tail = tail.to_owned();
    }

    fn drop_editor_space(&mut self, uid: Uid) {
        if uid == 0 || uid != self.editor_space_uid {
            return;
        }
        let row = self.row_of(uid);
        let body = if self.valid_row(row) {
            self.body_without_editor_space(self.model.document().at(row as usize))
        } else {
            String::new()
        };
        self.editor_space_uid = 0;
        self.editor_space_tail.clear();
        if body.is_empty() || self.undoing || self.source_mode {
            return;
        }
        let r = row as usize;
        if self.in_command() {
            self.apply_op(|d| d.set_body(r, &body));
            return;
        }
        let before = self.model.document().version();
        let focus_before = self.current_focus();
        if !self.apply_op(|d| d.set_body(r, &body)).changed() {
            return;
        }
        let delta = self.model.document().diff_from(&before);
        let amended = {
            let doc = self.model.document();
            let stack = self.undo.as_mut().unwrap();
            let last = stack.index();
            if last >= 1 && last == stack.count() {
                let step = stack.command_mut(last - 1).unwrap();
                match doc.composed(&step.delta, &delta, false) {
                    Some(d) => {
                        step.delta = d;
                        true
                    }
                    None => false,
                }
            } else {
                false
            }
        };
        if !amended {
            self.push_step(EditCommand::new(delta, focus_before, Focus::at(-1, -1), 0));
        }
        self.typing_open = false;
        self.mark_dirty(0, true);
    }

    fn close_lone_fence(&mut self, uid: Uid) {
        if self.undoing || self.source_mode || uid == 0 {
            return;
        }
        let row = self.row_of(uid);
        if !self.valid_row(row) {
            return;
        }
        let r = row as usize;
        let entry = self.model.document().at(r);
        let body = blocktext::lone_fence_closed(entry);
        if body.is_empty() {
            return;
        }
        let edited = self.focused_uid != uid || self.focused_body != entry.body;
        if !edited && !blocktext::lone_fence_runs_on(self.model.document(), r) {
            return;
        }
        if self.in_command() {
            self.apply_op(|d| d.set_body(r, &body));
            return;
        }
        let continue_typing = self.typing_open
            && self.typing_uid == uid
            && self.typing_cell.1 == -2
            && self.can_undo()
            && !self.can_redo();
        let before = self.model.document().version();
        let focus_before = self.current_focus();
        let res = self.apply_op(|d| d.set_body(r, &body));
        if !res.changed() {
            return;
        }
        let mut cmd = EditCommand::new(
            self.model.document().diff_from(&before),
            focus_before,
            Focus::at(-1, -1),
            uid,
        );
        cmd.mergeable = continue_typing;
        self.push_step(cmd);
        self.typing_open = false;
        self.mark_dirty(0, true);
    }

    pub(crate) fn mark_dirty(&mut self, typed_uid: Uid, first_row_touched: bool) {
        let typed_uid = if self.source_mode { 0 } else { typed_uid };
        let known = self.typed_still_dirty(typed_uid);
        let mut current = None;
        if known {
            self.set_dirty(true);
        } else {
            let typed_row = if typed_uid != 0 {
                self.model.row_of_uid(typed_uid)
            } else {
                None
            };
            let (text, line) = if self.source_mode {
                (self.source_text.clone(), None)
            } else {
                self.text_to_save_line(typed_row)
            };
            self.set_dirty(text != self.saved_text);
            if typed_uid != 0 {
                self.remember_typing_save(typed_uid, &text, line);
            } else {
                self.typing_save = TypingSave::default();
            }
            current = Some(text);
        }
        self.edited_since_sent = true;
        if self.dirty && !self.conflict {
            if self.save_delay == 0 && !self.saving {
                self.save();
            } else {
                self.start_save_timer();
            }
        } else if !self.dirty {
            self.stop_save_timer();
        }
        if first_row_touched || typed_uid == 0 {
            self.resolve_mode(false, current.as_deref());
        }
    }

    fn typed_still_dirty(&self, uid: Uid) -> bool {
        let t = &self.typing_save;
        if uid == 0 || t.uid != uid || t.saved != self.saved_text {
            return false;
        }
        let row = self.row_of(uid);
        if !self.valid_row(row) {
            return false;
        }
        let doc = self.model.document();
        let entry = doc.at(row as usize);
        if !blocktext::lone_fence_closed(entry).is_empty()
            || !self.body_without_editor_space(entry).is_empty()
        {
            return false;
        }
        !t.clean_possible || doc.block_source(row as usize).as_bytes() != t.clean_own.as_slice()
    }

    fn remember_typing_save(&mut self, uid: Uid, current: &str, line: Option<usize>) {
        self.typing_save = TypingSave::default();
        let row = self.row_of(uid);
        let Some(line) = line else { return };
        if !self.valid_row(row) {
            return;
        }
        let doc = self.model.document();
        let entry = doc.at(row as usize);
        if !blocktext::lone_fence_closed(entry).is_empty()
            || !self.body_without_editor_space(entry).is_empty()
        {
            return;
        }
        let all = current.as_bytes();
        let mut at = 0usize;
        let mut found = true;
        if !current.contains('\r') {
            for _ in 0..line {
                match current[at..].find('\n') {
                    Some(k) => at += k + 1,
                    None => {
                        found = false;
                        break;
                    }
                }
            }
        } else {
            let mut l = 0;
            while l < line && at < all.len() {
                if all[at] == b'\n' || all[at] == b'\r' {
                    if all[at] == b'\r' && at + 1 < all.len() && all[at + 1] == b'\n' {
                        at += 1;
                    }
                    l += 1;
                }
                at += 1;
            }
        }
        let own = doc.block_source(row as usize);
        if !found || at + own.len() > all.len() || &all[at..at + own.len()] != own.as_bytes() {
            return;
        }
        let after = all.len() - at - own.len();
        let saved = self.saved_text.as_bytes();
        let clean_possible = saved.len() >= at + after
            && saved[..at] == all[..at]
            && saved[saved.len() - after..] == all[all.len() - after..];
        self.typing_save.uid = uid;
        self.typing_save.saved = self.saved_text.clone();
        self.typing_save.clean_possible = clean_possible;
        if clean_possible {
            self.typing_save.clean_own = saved[at..saved.len() - after].to_vec();
        }
    }

    pub(crate) fn set_dirty(&mut self, dirty: bool) {
        if self.dirty == dirty {
            return;
        }
        self.dirty = dirty;
        self.emit(ControllerEvent::DirtyChanged);
    }

    fn set_conflict(&mut self, conflict: bool, remote: &str) {
        if !conflict {
            self.conflict_copy_path.clear();
            self.conflict_copy_text.clear();
        }
        let remote = if conflict { remote } else { "" };
        if self.conflict == conflict && self.conflict_text == remote {
            return;
        }
        self.conflict = conflict;
        self.conflict_text = remote.to_owned();
        self.emit(ControllerEvent::ConflictChanged);
    }

    fn write_conflict_copy(&mut self) {
        let Some(host) = self.host.clone() else {
            return;
        };
        if self.path.is_empty() || !self.conflict {
            return;
        }
        let local = if self.source_mode {
            self.source_text.clone()
        } else {
            self.text_to_save()
        };
        if !self.conflict_copy_path.is_empty() && local == self.conflict_copy_text {
            return;
        }
        if self.conflict_copy_path.is_empty() {
            let ext = brulion_util::paths::extension(&self.path);
            let now = self.current_date_time();
            self.conflict_copy_path = format!(
                "{}.conflict-local-{:04}{:02}{:02}-{:02}{:02}{:02}{}",
                brulion_util::paths::strip_markdown_extension(&self.path),
                now.year(),
                now.month(),
                now.day(),
                now.hour(),
                now.minute(),
                now.second(),
                if ext.is_empty() {
                    ".md".to_owned()
                } else {
                    ext
                }
            );
        }
        if host.write(&self.conflict_copy_path, &local) {
            self.conflict_copy_text = local;
        }
    }

    fn show_file(&mut self) {
        let wanted = match &self.host {
            Some(h) if !self.path.is_empty() => Some((h.clone(), self.path.clone())),
            _ => None,
        };
        let same = match (&self.shown, &wanted) {
            (Some((a, p)), Some((b, q))) => Rc::ptr_eq(a, b) && p == q,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        if let Some((h, p)) = &self.shown {
            h.editor_closed(p);
        }
        self.shown = wanted;
        if let Some((h, p)) = &self.shown {
            h.editor_opened(p);
        }
    }

    fn on_edits_discarded(&mut self, path: &str) {
        if self.path != path && !self.path.starts_with(&format!("{path}/")) {
            return;
        }
        self.edits_discarded = true;
        self.stop_save_timer();
        self.set_dirty(false);
    }

    pub(crate) fn on_file_changed(&mut self, path: &str) {
        if path != self.path
            && (!brulion_util::paths::is_markdown(path)
                || self.host.as_ref().is_some_and(|h| h.is_drawing(path)))
        {
            self.model.attachment_changed(path);
        }
        if path != self.path || self.host.is_none() || !self.loaded {
            return;
        }
        let host = self.host.clone().unwrap();
        if self.exists
            && !self.conflict
            && !self.write_in_flight
            && host.holds_text(path, &self.saved_text)
        {
            return;
        }
        let remote = self.host_read(path);
        if let Some(r) = &remote
            && self.write_in_flight
            && *r == self.in_flight_text
        {
            return;
        }
        let Some(remote) = remote else {
            if !self.dirty && !self.conflict && !self.edits_discarded {
                self.load();
            }
            self.emit(ControllerEvent::FileRemoved);
            return;
        };
        if !self.exists {
            self.exists = true;
            self.emit(ControllerEvent::ExistsChanged);
        }
        let local = if self.source_mode {
            self.source_text.clone()
        } else {
            self.text_to_save()
        };
        if remote == self.saved_text {
            if self.conflict {
                self.set_conflict(false, "");
                self.mark_dirty(0, true);
            }
            return;
        }
        if remote == local {
            self.set_conflict(false, "");
            self.saved_text = remote;
            self.set_dirty(false);
            self.stop_save_timer();
            return;
        }
        if !self.dirty {
            self.set_conflict(false, "");
            self.apply_remote_text(&remote);
            self.saved_text = remote;
            self.set_dirty(false);
            self.emit(ControllerEvent::ExternallyChanged(false));
            return;
        }
        if let Some(merge) = &self.merge {
            let merged = merge(&self.saved_text, &local, &remote);
            if merged.clean {
                self.set_conflict(false, "");
                self.apply_remote_text(&merged.text);
                self.saved_text = remote;
                self.mark_dirty(0, true);
                self.emit(ControllerEvent::ExternallyChanged(true));
                return;
            }
        }
        self.stop_save_timer();
        self.set_conflict(true, &remote);
    }

    fn apply_remote_text(&mut self, new_text: &str) {
        if self.source_mode {
            self.source_text = new_text.to_owned();
            self.emit(ControllerEvent::SourceTextChanged);
        }
        let row = self.editing_row();
        let mapping = self.model.replace_content(new_text);
        self.sync_model();
        self.remap_blocks(&mapping);
        if row >= 0 && self.editing_uid == 0 && self.model.count() > 0 {
            self.editing_uid = self.uid_at(row.clamp(0, self.model.count() as isize - 1));
        }
        self.model.set_editing_uid(self.editing_uid);
        self.update_selection();
        if let Some(u) = &mut self.undo
            && u.clear().is_some()
        {
            self.events.push(ControllerEvent::UndoStateChanged);
        }
        self.undo_generation += 1;
        self.typing_open = false;
        self.emit(ControllerEvent::EditingRowChanged);
        self.emit(ControllerEvent::SelectedRowChanged);
        self.emit(ControllerEvent::ZoomChanged);
        self.emit(ControllerEvent::FoldStateChanged);
        self.emit_edit_text_reset();
        self.resolve_mode(false, None);
    }

    /// Resolve a conflict with `text` (saved at once).
    pub fn resolve_conflict(&mut self, text: &str) {
        let resolved = text.to_owned();
        let remote = self.conflict_text.clone();
        let was_conflict = self.conflict;
        self.set_conflict(false, "");
        if was_conflict {
            self.saved_text = remote;
        }
        if resolved != self.text() {
            let focus = self.current_focus();
            self.apply_text(&resolved, &focus);
        }
        if self.source_mode {
            self.source_text = resolved;
            self.emit(ControllerEvent::SourceTextChanged);
        }
        self.mark_dirty(0, true);
        self.save();
        self.sync_model();
    }

    pub fn keep_local(&mut self) {
        let local = if self.source_mode {
            self.source_text.clone()
        } else {
            self.text_to_save()
        };
        self.resolve_conflict(&local);
    }

    pub fn take_remote(&mut self) {
        let remote = self.conflict_text.clone();
        self.resolve_conflict(&remote);
    }

    // --- Command machinery ------------------------------------------------------------------------

    pub(crate) fn current_focus(&self) -> Focus {
        Focus {
            row: self.editing_row(),
            cursor: self.cursor_in_current(),
            selection_anchor: self.selection_anchor_row(),
            selection_focus: self.selected_row(),
            selection_picks: self.picked_uids.iter().map(|u| self.row_of(*u)).collect(),
            zoom: Focus::KEEP_ZOOM,
        }
    }

    /// The caret as an offset of the edited row's text now (carried from the text it was given
    /// against, as the C++'s number of UTF-16 units is).
    pub(crate) fn cursor_in_current(&self) -> isize {
        let row = self.editing_row();
        if self.cursor < 0 || row < 0 {
            return self.cursor;
        }
        let edit = self.edit_text_at(row);
        if edit == self.cursor_text {
            return self.cursor;
        }
        // (Unsnapped: the C++ snaps only where it applies the number.)
        carry_units(&self.cursor_text, self.cursor as usize, &edit)
    }

    pub(crate) fn in_command(&self) -> bool {
        self.command_depth > 0
    }

    pub(crate) fn begin_command(&mut self) {
        if self.command_depth == 0 {
            self.command_before = self.model.document().version();
            self.command_focus_before = self.current_focus();
            self.typing_open = false;
        }
        self.command_depth += 1;
    }

    pub(crate) fn end_command(&mut self, after: Focus) {
        self.command_depth -= 1;
        if self.command_depth > 0 {
            return;
        }
        let delta = self.model.document().diff_from(&self.command_before);
        self.command_before = Version::default();
        if !delta.is_empty() {
            let before = self.command_focus_before.clone();
            self.push_step(EditCommand::new(delta, before, after, 0));
            self.mark_dirty(0, true);
        }
    }

    /// Pushes an undo step (the stack runs its redo, which does nothing the first time).
    pub(crate) fn push_step(&mut self, cmd: EditCommand) {
        let mut stack = self.undo.take().expect("undo stack in use");
        let changed = stack.push(cmd, self);
        self.undo = Some(stack);
        if changed.is_some() {
            self.emit(ControllerEvent::UndoStateChanged);
        }
    }

    pub(crate) fn apply_op(
        &mut self,
        op: impl FnOnce(&mut BlockDocument) -> EditResult,
    ) -> EditResult {
        let r = self.model.apply(op);
        self.sync_model();
        if self.selected_uid != 0 || self.anchor_uid != 0 {
            self.update_selection();
        }
        r
    }

    pub(crate) fn apply_step(&mut self, delta: &Delta, direction: StepDirection, focus: &Focus) {
        if self.joining_steps {
            return;
        }
        let undoing_before = std::mem::replace(&mut self.undoing, true);
        self.typing_open = false;
        let zoom_before = self.model.zoom_uid();
        let crumbs_before = self.breadcrumb();
        let folds_before = self.fold_state();
        let mut ok = true;
        self.apply_op(|d| {
            let r = match direction {
                StepDirection::Undo => d.revert(delta),
                StepDirection::Redo => d.reapply(delta),
            };
            ok = r.is_some();
            r.unwrap_or_default()
        });
        if !ok {
            self.undoing = undoing_before;
            return;
        }
        self.drop_stale_uids();
        if focus.zoom != Focus::KEEP_ZOOM {
            let uid = if self.valid_row(focus.zoom) && !self.document_mode() {
                self.uid_at(focus.zoom)
            } else {
                0
            };
            self.model.set_zoom_uid(uid);
            self.sync_model();
        }
        let selects = focus.row < 0
            && self.valid_row(focus.selection_anchor)
            && self.valid_row(focus.selection_focus);
        if self.valid_row(focus.row) {
            self.reveal(focus.row);
        } else if selects {
            self.reveal(focus.selection_focus);
            self.reveal(focus.selection_anchor);
            for &row in &focus.selection_picks {
                self.reveal(row);
            }
        } else {
            let editing = self.editing_row();
            self.reveal(editing);
        }
        if selects {
            self.anchor_uid = self.uid_at(focus.selection_anchor);
            self.selected_uid = self.uid_at(focus.selection_focus);
            self.picked_uids.clear();
            for &row in &focus.selection_picks {
                if self.valid_row(row) {
                    self.picked_uids.push(self.uid_at(row));
                }
            }
            self.editing_uid = 0;
        }
        self.update_selection();
        if self.valid_row(focus.row) {
            self.set_focus(focus, true);
        } else {
            self.model.set_editing_uid(self.editing_uid);
            self.sync_model();
            self.emit(ControllerEvent::EditingRowChanged);
            self.emit_edit_text_reset();
        }
        if self.model.zoom_uid() != zoom_before || self.breadcrumb() != crumbs_before {
            self.emit(ControllerEvent::ZoomChanged);
        }
        if self.fold_state() != folds_before {
            self.emit(ControllerEvent::FoldStateChanged);
        }
        self.mark_dirty(0, true);
        self.undoing = undoing_before;
    }

    fn drop_stale_uids(&mut self) {
        let present = |c: &Self, uid: Uid| {
            if uid != 0 && c.row_of(uid) >= 0 {
                uid
            } else {
                0
            }
        };
        self.editing_uid = present(self, self.editing_uid);
        self.selected_uid = present(self, self.selected_uid);
        self.anchor_uid = present(self, self.anchor_uid);
        self.editor_space_uid = present(self, self.editor_space_uid);
        let model = &self.model;
        self.picked_uids.retain(|u| model.row_of_uid(*u).is_some());
    }

    pub(crate) fn focus_from_result(&self, r: &EditResult, fallback_row: isize) -> Focus {
        let row = r.focus.map_or(fallback_row, |f| f as isize);
        if !self.valid_row(row) {
            return Focus::at(-1, -1);
        }
        let cursor = match r.cursor {
            Some(c) => self.to_edit_cursor(row, c as isize),
            None => self.edit_text_at(row).len() as isize,
        };
        Focus::at(row, cursor)
    }

    pub(crate) fn set_focus(&mut self, target: &Focus, reset_text: bool) {
        if !self.valid_row(target.row) {
            self.stop_editing();
            return;
        }
        let uid = self.uid_at(target.row);
        let row_changed = uid != self.editing_uid;
        let mut focus = target.clone();
        if row_changed && self.editing_uid != 0 {
            let editing = self.editing_uid;
            self.close_lone_fence(editing);
            self.drop_editor_space(editing);
            focus.row = self.row_of(uid);
            if !self.valid_row(focus.row) {
                return;
            }
        }
        if row_changed {
            self.typing_open = false;
            self.focused_uid = uid;
            self.focused_body = self.model.document().at(focus.row as usize).body.clone();
        }
        self.editing_uid = uid;
        let edit = self.edit_text_at(focus.row);
        self.cursor = if focus.cursor < 0 {
            edit.len() as isize
        } else {
            blocktext::snap_to_character(&edit, focus.cursor as usize) as isize
        };
        self.cursor_text = edit;
        self.model.set_editing_uid(uid);
        self.sync_model();
        if self.selected_uid != 0 || self.anchor_uid != 0 {
            self.reset_selection();
            self.update_selection();
        }
        self.emit(ControllerEvent::EditingRowChanged);
        self.emit(ControllerEvent::CursorPositionChanged);
        if reset_text {
            self.emit_edit_text_reset();
        }
    }

    pub(crate) fn emit_edit_text_reset(&mut self) {
        let row = self.editing_row();
        if row < 0 {
            return;
        }
        let edit = self.edit_text_at(row);
        self.cursor = if self.cursor < 0 {
            edit.len() as isize
        } else {
            carry_caret(&self.cursor_text, self.cursor as usize, &edit) as isize
        };
        self.cursor_text = edit.clone();
        let cursor = self.cursor;
        self.emit(ControllerEvent::EditTextReset {
            row,
            text: edit,
            cursor,
        });
    }

    pub(crate) fn to_body_cursor(&self, row: isize, edit_cursor: isize) -> usize {
        let s = self.model.shape_at(row as usize);
        let len = s.edit_text.len();
        s.edit_offset
            + if edit_cursor < 0 {
                len
            } else {
                (edit_cursor as usize).min(len)
            }
    }

    pub(crate) fn to_edit_cursor(&self, row: isize, body_cursor: isize) -> isize {
        let s = self.model.shape_at(row as usize);
        (body_cursor - s.edit_offset as isize).clamp(0, s.edit_text.len() as isize)
    }

    pub(crate) fn edit_body(&mut self, row: isize, body: &str, focus_cursor: isize) {
        if !self.valid_row(row) || self.model.document().at(row as usize).body == body {
            return;
        }
        let editing_this = self.editing_row() == row;
        let old_len = self.edit_text_at(row).len() as isize;
        self.begin_command();
        let r = row as usize;
        self.apply_op(|d| d.set_body(r, body));
        if editing_this {
            let new_len = self.edit_text_at(row).len() as isize;
            if focus_cursor >= -1 {
                self.cursor = focus_cursor;
                self.cursor_text = self.edit_text_at(row);
            } else if self.cursor >= old_len {
                self.cursor = new_len;
                self.cursor_text = self.edit_text_at(row);
            }
        }
        let focus = self.current_focus();
        self.end_command(focus);
        if editing_this {
            self.emit_edit_text_reset();
        }
    }

    pub(crate) fn apply_text(&mut self, new_text: &str, after: &Focus) {
        if new_text == self.text() {
            return;
        }
        // (The caret is a number of UTF-16 units in the C++: applied to whatever row `after.row`
        // is in the new text.)
        let before_edit = self.edit_text_at(after.row);
        self.begin_command();
        self.replace_text_in_command(new_text);
        self.update_selection();
        let mut f = after.clone();
        if f.cursor >= 0 && self.valid_row(f.row) {
            f.cursor =
                carry_caret(&before_edit, f.cursor as usize, &self.edit_text_at(f.row)) as isize;
        }
        self.end_command(f.clone());
        if after.row >= 0 {
            self.set_focus(&f, true);
        } else {
            self.emit(ControllerEvent::EditingRowChanged);
        }
    }

    pub(crate) fn replace_text_in_command(&mut self, new_text: &str) {
        if new_text == self.text() {
            return;
        }
        let mapping = self.model.replace_content(new_text);
        self.sync_model();
        self.remap_blocks(&mapping);
        self.model.set_editing_uid(self.editing_uid);
        self.sync_model();
    }

    pub(crate) fn remap_blocks(&mut self, mapping: &HashMap<Uid, Uid>) {
        let map = |uid: Uid| mapping.get(&uid).copied().unwrap_or(0);
        self.editing_uid = map(self.editing_uid);
        self.selected_uid = map(self.selected_uid);
        self.anchor_uid = map(self.anchor_uid);
        self.editor_space_uid = map(self.editor_space_uid);
        for uid in &mut self.picked_uids {
            *uid = map(*uid);
        }
        self.picked_uids.retain(|u| *u != 0);
        for uid in self.tracked.values_mut() {
            *uid = map(*uid);
        }
    }

    // --- Note mode ----------------------------------------------------------------------------------

    pub(crate) fn resolve_mode(&mut self, force: bool, current: Option<&str>) {
        if !force && !self.loaded {
            return;
        }
        let content = match current {
            Some(c) => c.to_owned(),
            None if self.source_mode => self.source_text.clone(),
            None => self.text(),
        };
        let key = brulion_markdown::frontmatter_note_mode(&content);
        if force {
            self.keyless_source = -1;
        } else if key == self.mode_key {
            return;
        }
        self.mode_key = key;
        if let Some(k) = key {
            self.apply_mode(k, NoteModeSource::Frontmatter as i32);
            return;
        }
        if self.keyless_source < 0 {
            let config = self.host_vault_config();
            let journal = !self.path.is_empty()
                && brulion_markdown::journal_date_from_path(&self.path, &config).is_some();
            let resolved = brulion_markdown::resolve_note_mode(&content, journal, &config);
            self.keyless_mode = resolved.mode;
            self.keyless_source = resolved.source as i32;
        }
        let (mode, source) = (self.keyless_mode, self.keyless_source);
        self.apply_mode(mode, source);
    }

    pub(crate) fn host_vault_config(&self) -> brulion_markdown::VaultConfig {
        blocktext::markdown_vault_config(&blocktext::vault_config_from_map(
            &self
                .host
                .as_ref()
                .map(|h| h.vault_config())
                .unwrap_or_default(),
        ))
    }

    fn apply_mode(&mut self, mode: NoteMode, source: i32) {
        let changed = mode != self.mode;
        if !changed && source == self.mode_source {
            return;
        }
        self.mode = mode;
        self.mode_source = source;
        self.model.set_folding_enabled(mode == NoteMode::Outline);
        self.sync_model();
        if changed {
            if mode == NoteMode::Document && self.zoom_block() >= 0 {
                self.zoom_to(-1);
            }
            let editing = self.editing_row();
            if editing >= 0 && !self.is_visible(editing) {
                self.reveal(editing);
            }
        }
        self.emit(ControllerEvent::ModeChanged);
    }

    /// The vault's journal or page mode may have changed: a page whose mode came from that
    /// default follows it.
    pub fn refresh_mode(&mut self) {
        if !self.loaded || self.keyless_source < 0 {
            return;
        }
        let source = self.keyless_source;
        if source != NoteModeSource::JournalDefault as i32
            && source != NoteModeSource::PageDefault as i32
        {
            return;
        }
        let config = self.host_vault_config();
        self.keyless_mode = if source == NoteModeSource::JournalDefault as i32 {
            config.journal_mode
        } else {
            config.page_mode
        };
        if self.mode_key.is_none() {
            self.apply_mode(self.keyless_mode, self.keyless_source);
        }
        self.sync_model();
    }

    /// Switch to "outline" or "document" (writes the `brulion` key; one undo step; saved).
    pub fn set_mode(&mut self, name: &str) -> bool {
        if self.refuses_edit() {
            return false;
        }
        let Some(mode) = brulion_markdown::parse_note_mode(name) else {
            return false;
        };
        if !self.loaded {
            return false;
        }
        let editing = self.editing_uid;
        self.close_lone_fence(editing);
        let current = if self.source_mode {
            self.source_text.clone()
        } else {
            self.text()
        };
        let updated = brulion_markdown::set_note_mode_key(&current, Some(mode));
        if brulion_markdown::frontmatter_note_mode(&updated) != Some(mode) {
            return false;
        }
        if updated != current {
            if self.source_mode {
                self.source_text = updated;
                self.source_edited = true;
                self.emit(ControllerEvent::SourceTextChanged);
                self.mark_dirty(0, true);
            } else {
                self.apply_text(&updated, &Focus::at(-1, -1));
            }
        }
        self.resolve_mode(false, None);
        self.save();
        self.sync_model();
        true
    }

    /// [`Self::set_mode`] with the other mode.
    pub fn toggle_mode(&mut self) -> bool {
        let other = if self.document_mode() {
            NoteMode::Outline
        } else {
            NoteMode::Document
        };
        self.set_mode(brulion_markdown::note_mode_name(other))
    }

    // --- Editing commands -----------------------------------------------------------------------------

    pub fn start_editing(&mut self, row: isize, cursor: isize) {
        if self.refuses_edit() || !self.valid_row(row) {
            return;
        }
        self.reveal(row);
        self.set_focus(&Focus::at(row, cursor), false);
        self.sync_model();
    }

    pub fn stop_editing(&mut self) {
        if self.editing_uid == 0 {
            return;
        }
        let editing = self.editing_uid;
        self.close_lone_fence(editing);
        if self.editing_uid == 0 {
            return;
        }
        let editing = self.editing_uid;
        self.drop_editor_space(editing);
        self.editing_uid = 0;
        self.typing_open = false;
        self.model.set_editing_uid(0);
        self.sync_model();
        self.emit(ControllerEvent::EditingRowChanged);
    }

    pub fn set_body(&mut self, row: isize, body: &str) {
        if !self.refuses_edit() {
            self.edit_body(row, body, -2);
            self.sync_model();
        }
    }

    /// Typing: `row`'s edit text is now `edit`, the caret at `cursor` (bytes; -1 unknown).
    pub fn set_edit_text(&mut self, row: isize, edit: &str, cursor: isize) {
        if self.refuses_edit() || !self.valid_row(row) {
            return;
        }
        if cursor >= 0 && self.editing_row() == row {
            self.cursor = cursor;
            self.cursor_text = edit.to_owned();
        }
        let previous = self.edit_text_at(row);
        if edit == previous {
            return;
        }
        let r = row as usize;
        let entry = self.model.document().at(r);
        let uid = entry.uid;
        let body = blocktext::body_with_edit_text(entry, edit);
        let before = self.model.document().version();
        let focus_before = self.current_focus();
        let continue_typing = self.typing_open
            && self.typing_uid == uid
            && self.typing_cell.1 == -2
            && self.can_undo()
            && !self.can_redo();
        let res = self.apply_op(|d| d.set_body(r, &body));
        if !res.changed() {
            return;
        }
        let mut cmd = EditCommand::new(
            self.model.document().diff_from(&before),
            focus_before,
            Focus::at(row, cursor),
            uid,
        );
        cmd.mergeable = continue_typing;
        self.push_step(cmd);
        self.typing_open = true;
        self.typing_uid = uid;
        self.typing_cell = (-1, -2);
        let own_text_only = res.changes.len() == 1
            && res.changes[0].kind == BlockChangeType::Changed
            && res.changes[0].first == r
            && res.changes[0].count == 1;
        self.mark_dirty(
            if own_text_only { uid } else { 0 },
            !own_text_only || row == 0,
        );
        let now = self.edit_text_at(row);
        if now != edit && self.editing_row() == row {
            let at = (if cursor >= 0 {
                cursor as usize
            } else {
                edit.len()
            })
            .min(edit.len());
            let same = common_prefix(edit, &now, at);
            let delta = edit.len() as isize - now.len() as isize;
            self.cursor = if same == at {
                at as isize
            } else {
                (at as isize - delta).clamp(0, now.len() as isize)
            };
            self.cursor_text = now.clone();
            let cursor = self.cursor;
            self.emit(ControllerEvent::EditTextReset {
                row,
                text: now,
                cursor,
            });
            self.sync_model();
            return;
        }
        self.apply_input_rule(row, &previous, &now, cursor);
        self.sync_model();
    }

    fn apply_input_rule(&mut self, row: isize, previous: &str, edit: &str, cursor: isize) {
        let Some(host) = self.host.clone() else {
            return;
        };
        if cursor < 0 || self.editing_row() != row {
            return;
        }
        let rules = host.input_rules();
        if rules.is_empty() {
            return;
        }
        let view = self.model.shape_at(row as usize).view;
        if view != BlockView::Text && view != BlockView::Heading {
            return;
        }
        let shorter = previous.len().min(edit.len());
        let same = common_prefix(previous, edit, shorter);
        let tail = common_suffix(previous, edit, shorter - same);
        let typed = edit.len() as isize - same as isize - tail as isize;
        if typed < 1 || cursor != same as isize + typed {
            return;
        }
        let Some(hit) =
            crate::inputrules::input_rule_hit(edit, cursor as usize, typed as usize, &rules)
        else {
            return;
        };
        let replaced = format!("{}{}{}", &edit[..hit.from], hit.replace, &edit[hit.to..]);
        let caret = cursor - (hit.to - hit.from) as isize + hit.replace.len() as isize;
        let r = row as usize;
        let entry = self.model.document().at(r);
        let uid = entry.uid;
        let body = blocktext::body_with_edit_text(entry, &replaced);
        let before = self.model.document().version();
        let res = self.apply_op(|d| d.set_body(r, &body));
        if !res.changed() {
            return;
        }
        self.push_step(EditCommand::new(
            self.model.document().diff_from(&before),
            Focus::at(row, cursor),
            Focus::at(row, caret),
            uid,
        ));
        self.typing_open = false;
        let own_text_only = res.changes.len() == 1
            && res.changes[0].kind == BlockChangeType::Changed
            && res.changes[0].first == r
            && res.changes[0].count == 1;
        self.mark_dirty(
            if own_text_only { uid } else { 0 },
            !own_text_only || row == 0,
        );
        let now = self.edit_text_at(row);
        self.cursor = caret.clamp(0, now.len() as isize);
        self.cursor_text = now.clone();
        let cursor = self.cursor;
        self.emit(ControllerEvent::EditTextReset {
            row,
            text: now,
            cursor,
        });
    }

    /// Enter at `cursor` of `row`.
    pub fn split(&mut self, row: isize, cursor: isize) -> CaretResult {
        if self.refuses_edit() {
            return CaretResult::read_only();
        }
        if !self.valid_row(row) {
            return CaretResult::at(-1, -1);
        }
        let shape = self.model.shape_at(row as usize);
        let r = row as usize;
        if shape.view != BlockView::Text && shape.view != BlockView::Heading {
            return CaretResult::at(row, cursor);
        }
        let len = shape.edit_text.len() as isize;
        let cursor = if cursor < 0 {
            len
        } else {
            blocktext::snap_to_character(&shape.edit_text, cursor as usize) as isize
        };
        let zoom = self.zoom_block();
        let opening = shape.edit_text.trim();
        if cursor == len
            && shape.task.is_none()
            && !opening.contains('\n')
            && let Some(fence) = blocktext::parse_fence(opening)
            && !fence.closed
        {
            let closing: String = std::iter::repeat_n(fence.marker, fence.length).collect();
            let body = blocktext::body_with_edit_text(
                self.model.document().at(r),
                &format!("{opening}\n\n{closing}"),
            );
            self.begin_command();
            self.apply_op(|d| d.set_body(r, &body));
            let f = self.finish_split(zoom, Focus::at(row, 0));
            return CaretResult::at(f.row, f.cursor);
        }
        let at = self.to_body_cursor(row, cursor);
        if inside_own_fence(&self.model.document().at(r).body, at, at) {
            let c = cursor as usize;
            let updated = blocktext::body_with_edit_text(
                self.model.document().at(r),
                &format!("{}\n{}", &shape.edit_text[..c], &shape.edit_text[c..]),
            );
            self.begin_command();
            self.apply_op(|d| d.set_body(r, &updated));
            self.finish_split(zoom, Focus::at(row, cursor + 1));
            return CaretResult::at(self.editing_row(), self.cursor);
        }
        let (kind, depth, parent) = {
            let e = self.model.document().at(r);
            (e.kind, e.depth, e.parent.map_or(-1, |p| p as isize))
        };
        if len == 0 && kind == BlockKind::ListItem && self.document_mode() {
            let left = self.leave_list(row);
            if left.row >= 0 {
                return left;
            }
        }
        if len == 0
            && shape.task.is_none()
            && kind == BlockKind::ListItem
            && depth > 0
            && (zoom < 0 || parent != zoom)
            && self.outdent(row)
        {
            return CaretResult::at(self.editing_row(), 0);
        }
        let list_root = row == zoom && kind == BlockKind::ListItem;
        self.begin_command();
        let mut res;
        if list_root && (cursor == len || cursor == 0) {
            res = self.apply_op(|d| d.insert_after(Some(r), "", depth + 1, true));
        } else {
            let collapsed = !list_root && self.is_collapsed(row);
            let body_cursor = self.to_body_cursor(row, cursor);
            res = self.apply_op(|d| d.split(r, body_cursor, collapsed));
            if list_root
                && res.changed()
                && res.focus.is_some_and(|f| f > r)
                && self.model.document().parent(res.focus.unwrap()) != Some(r)
            {
                let uid = self.model.uid_at(res.focus.unwrap());
                let at = self.model.row_of_uid(uid).unwrap();
                self.apply_op(|d| d.indent(at));
                res.focus = self.model.row_of_uid(uid);
            }
        }
        let f = if res.changed() {
            self.focus_from_result(&res, row)
        } else {
            Focus::at(row, cursor)
        };
        if zoom >= 0 && self.valid_row(f.row) && !self.is_visible(f.row) {
            self.reveal(f.row);
        }
        let done = self.finish_split(zoom, f);
        self.sync_model();
        CaretResult::at(done.row, done.cursor)
    }

    fn finish_split(&mut self, zoom: isize, mut f: Focus) -> Focus {
        if zoom >= 0 {
            if self.command_depth == 1 {
                self.command_focus_before.zoom = zoom;
            }
            f.zoom = self.zoom_block();
        }
        self.end_command(f.clone());
        self.set_focus(&f, true);
        f
    }

    /// Backspace at the start of `row`.
    pub fn merge_with_previous(&mut self, row: isize) -> CaretResult {
        if self.refuses_edit() {
            return CaretResult::read_only();
        }
        if !self.valid_row(row) || row == self.zoom_block() {
            return CaretResult::at(-1, -1);
        }
        let Some(prev) = self.model.previous_visible_row(row as usize) else {
            return CaretResult::at(-1, -1);
        };
        if prev as isize != row - 1 {
            let mut p = self.parent_of(row - 1);
            while p >= 0 {
                if self.is_collapsed(p) {
                    self.model.set_collapsed(p as usize, false);
                }
                p = self.parent_of(p);
            }
            self.sync_model();
            self.emit(ControllerEvent::FoldStateChanged);
        }
        let joined = {
            let doc = self.model.document();
            joined_after_fence(&doc.at(row as usize - 1).body, &doc.at(row as usize).body)
        };
        self.begin_command();
        let r = row as usize;
        let res = self.apply_op(|d| d.merge_with_previous(r));
        let f = if res.changed() {
            let mut f = self.focus_from_result(&res, row - 1);
            if let Some(j) = &joined {
                let fr = f.row as usize;
                self.apply_op(|d| d.set_body(fr, j));
                f.cursor += 1;
            }
            f
        } else {
            Focus::at(res.focus.map_or(row - 1, |x| x as isize), -1)
        };
        self.end_command(f.clone());
        self.set_focus(&f, true);
        self.sync_model();
        CaretResult::at(f.row, f.cursor)
    }

    /// Delete at the end of `row`.
    pub fn merge_next(&mut self, row: isize) -> CaretResult {
        if self.refuses_edit() {
            return CaretResult::read_only();
        }
        if !self.valid_row(row) {
            return CaretResult::at(-1, -1);
        }
        let next = self.model.next_visible_row(row).map_or(-1, |n| n as isize);
        if next != row + 1 {
            return CaretResult::at(-1, -1);
        }
        let next_view = self.model.shape_at(next as usize).view;
        if next_view != BlockView::Text && next_view != BlockView::Heading {
            return CaretResult::at(-1, -1);
        }
        let cursor = self.edit_text_at(row).len() as isize;
        let joined = {
            let doc = self.model.document();
            joined_after_fence(&doc.at(row as usize).body, &doc.at(next as usize).body)
        };
        self.begin_command();
        let n = next as usize;
        let res = self.apply_op(|d| d.merge_with_previous(n));
        let mut f = if res.changed() {
            self.focus_from_result(&res, row)
        } else {
            Focus::at(row, cursor)
        };
        if res.changed()
            && let Some(j) = &joined
        {
            let fr = f.row as usize;
            self.apply_op(|d| d.set_body(fr, j));
            f.cursor += 1;
        }
        self.end_command(f.clone());
        self.set_focus(&f, true);
        self.sync_model();
        CaretResult::at(f.row, f.cursor)
    }

    /// Leave the list: a nested item one level out, a top-level one a paragraph.
    pub fn leave_list(&mut self, row: isize) -> CaretResult {
        if self.refuses_edit() {
            return CaretResult::read_only();
        }
        if !self.valid_row(row) || row == self.zoom_block() {
            return CaretResult::at(-1, -1);
        }
        let (kind, depth, uid) = {
            let e = self.model.document().at(row as usize);
            (e.kind, e.depth, e.uid)
        };
        if kind != BlockKind::ListItem {
            return CaretResult::at(-1, -1);
        }
        let editing_this = self.editing_row() == row;
        if depth > 0 {
            if !self.outdent(row) {
                return CaretResult::at(-1, -1);
            }
            return CaretResult::at(
                self.row_of(uid),
                if editing_this {
                    self.cursor_in_current()
                } else {
                    0
                },
            );
        }
        self.begin_command();
        let r = row as usize;
        let res = self.apply_op(|d| d.convert_to_paragraph(r));
        let f = if res.changed() {
            self.focus_from_result(&res, row)
        } else {
            Focus::at(row, 0)
        };
        let after = if editing_this {
            f.clone()
        } else {
            self.current_focus()
        };
        self.end_command(after);
        if !res.changed() {
            return CaretResult::at(-1, -1);
        }
        if editing_this {
            self.set_focus(&f, true);
        }
        self.sync_model();
        CaretResult::at(f.row, f.cursor)
    }

    /// A paragraph becomes a list item, a list item leaves the list.
    pub fn toggle_list(&mut self, row: isize) -> CaretResult {
        if self.refuses_edit() {
            return CaretResult::read_only();
        }
        if !self.valid_row(row) {
            return CaretResult::at(-1, -1);
        }
        let kind = self.model.document().at(row as usize).kind;
        if kind == BlockKind::ListItem {
            return self.leave_list(row);
        }
        if kind != BlockKind::Paragraph {
            return CaretResult::at(-1, -1);
        }
        let editing_this = self.editing_row() == row;
        self.begin_command();
        let r = row as usize;
        let res = self.apply_op(|d| d.convert_to_list(r));
        let f = Focus::at(
            row,
            if editing_this {
                self.cursor_in_current()
            } else {
                0
            },
        );
        let after = if editing_this {
            f.clone()
        } else {
            self.current_focus()
        };
        self.end_command(after);
        if !res.changed() {
            return CaretResult::at(-1, -1);
        }
        if editing_this {
            self.set_focus(&f, true);
        }
        self.sync_model();
        CaretResult::at(row, f.cursor)
    }

    pub fn indent(&mut self, row: isize) -> bool {
        if self.refuses_edit() || !self.valid_row(row) || row == self.zoom_block() {
            return false;
        }
        if self.document_mode()
            && self.model.document().at(row as usize).kind != BlockKind::ListItem
        {
            return false;
        }
        self.begin_command();
        let r = row as usize;
        let res = self.apply_op(|d| d.indent(r));
        let parent = self.parent_of(row);
        if res.changed() && parent >= 0 && self.is_collapsed(parent) {
            self.model.set_collapsed(parent as usize, false);
            self.sync_model();
            self.emit(ControllerEvent::FoldStateChanged);
        }
        let focus = self.current_focus();
        self.end_command(focus);
        if res.changed() {
            self.emit_edit_text_reset();
        }
        self.sync_model();
        res.changed()
    }

    pub fn outdent(&mut self, row: isize) -> bool {
        if self.refuses_edit() || !self.valid_row(row) {
            return false;
        }
        let zoom = self.zoom_block();
        if row == zoom || (zoom >= 0 && self.parent_of(row) == zoom) {
            return false;
        }
        self.begin_command();
        let r = row as usize;
        let res = self.apply_op(|d| d.outdent(r));
        let focus = self.current_focus();
        self.end_command(focus);
        if res.changed() {
            self.emit_edit_text_reset();
        }
        self.sync_model();
        res.changed()
    }

    pub fn move_up(&mut self, row: isize) -> bool {
        if self.refuses_edit() || !self.valid_row(row) || row == self.zoom_block() {
            return false;
        }
        self.begin_command();
        let r = row as usize;
        let res = self.apply_op(|d| d.move_up(r));
        let focus = self.current_focus();
        self.end_command(focus);
        self.emit(ControllerEvent::EditingRowChanged);
        self.sync_model();
        res.changed()
    }

    pub fn move_down(&mut self, row: isize) -> bool {
        if self.refuses_edit() || !self.valid_row(row) || row == self.zoom_block() {
            return false;
        }
        self.begin_command();
        let r = row as usize;
        let res = self.apply_op(|d| d.move_down(r));
        let focus = self.current_focus();
        self.end_command(focus);
        self.emit(ControllerEvent::EditingRowChanged);
        self.sync_model();
        res.changed()
    }

    pub fn toggle_task(&mut self, row: isize) {
        if self.refuses_edit() || !self.valid_row(row) {
            return;
        }
        if self.host.as_ref().is_some_and(|h| h.task_status_history())
            && let Some(s) = self.model.shape_at(row as usize).task
        {
            let closed = s == TaskStatus::Done || s == TaskStatus::Cancelled;
            self.set_task_status(row, if closed { "todo" } else { "done" });
            return;
        }
        let day = self.today();
        self.begin_command();
        let r = row as usize;
        self.apply_op(|d| d.toggle_task(r, day, 0));
        let focus = self.current_focus();
        self.end_command(focus);
        self.emit(ControllerEvent::EditingRowChanged);
        self.emit_edit_text_reset();
        self.sync_model();
    }

    pub fn cycle_task(&mut self, row: isize) {
        if self.refuses_edit() || !self.valid_row(row) {
            return;
        }
        match self.model.shape_at(row as usize).task {
            None => self.set_task_status(row, "todo"),
            Some(TaskStatus::Todo) => self.set_task_status(row, "doing"),
            Some(TaskStatus::Doing) => self.set_task_status(row, "done"),
            Some(_) => self.set_task_status(row, ""),
        }
    }

    fn apply_task_status(&mut self, row: isize, status: &str) {
        let day = self.today();
        let r = row as usize;
        if status.is_empty() {
            if self.model.shape_at(r).task.is_none() {
                return;
            }
            let uid = self.uid_at(row);
            self.apply_op(|d| d.set_task_status(r, TaskStatus::Todo, day, 0));
            if let Some(now) = self.model.row_of_uid(uid) {
                let body = blocktext::without_task_marker(self.model.document().at(now));
                self.apply_op(|d| d.set_body(now, &body));
            }
        } else if let Some(s) = blocktext::task_status_from_name(status) {
            let before = self.model.shape_at(r).task;
            let uid = self.uid_at(row);
            self.apply_op(|d| d.set_task_status(r, s, day, 0));
            if let Some(b) = before
                && b != s
                && self.host.as_ref().is_some_and(|h| h.task_status_history())
            {
                self.log_task_status(uid, b, s);
            }
        }
    }

    fn log_task_status(&mut self, uid: Uid, before: TaskStatus, after: TaskStatus) {
        let r = self.row_of(uid);
        if r < 0 || self.host.is_none() {
            return;
        }
        let now = self.current_date_time();
        let line = self.model.document().at(r as usize).line;
        let mut t = self.text();
        if after == TaskStatus::Doing {
            t = crate::taskhelpers::stop_task_clocks_in(&t, now, &self.time_zone, Some(line));
            t = brulion_markdown::start_task_clock(&t, line, now, &self.time_zone);
        } else if before == TaskStatus::Doing {
            t = brulion_markdown::stop_task_clock(&t, line, now, &self.time_zone);
        }
        t = brulion_markdown::log_status_change(&t, line, before, after, now);
        self.replace_text_in_command(&t);
    }

    /// Set the task status of `row` ("" removes the marker).
    pub fn set_task_status(&mut self, row: isize, status: &str) {
        if self.refuses_edit() || !self.valid_row(row) {
            return;
        }
        let uid = self.uid_at(row);
        let editing_this = self.editing_uid == uid;
        let edit_before = if editing_this {
            self.edit_text_at(row)
        } else {
            String::new()
        };
        self.begin_command();
        self.apply_task_status(row, status);
        let r = self.row_of(uid);
        if editing_this && r >= 0 && self.cursor >= 0 {
            let before =
                carry_caret(&self.cursor_text, self.cursor as usize, &edit_before) as isize;
            let after = self.edit_text_at(r);
            self.cursor = caret_through_edit(&edit_before, &after, before);
            self.cursor_text = after;
        }
        let focus = self.current_focus();
        self.end_command(focus);
        self.emit(ControllerEvent::EditingRowChanged);
        self.emit_edit_text_reset();
        self.sync_model();
    }

    pub fn remove_task_marker(&mut self, row: isize) {
        if !self.refuses_edit()
            && self.valid_row(row)
            && self.model.shape_at(row as usize).task.is_some()
        {
            self.set_task_status(row, "");
        }
    }

    // --- Undo -----------------------------------------------------------------------------------------

    pub fn undo(&mut self) {
        if self.refuses_edit() || self.source_mode {
            return;
        }
        self.typing_open = false;
        let mut stack = self.undo.take().expect("undo stack in use");
        let changed = stack.undo(self);
        self.undo = Some(stack);
        if changed.is_some() {
            self.emit(ControllerEvent::UndoStateChanged);
        }
        self.sync_model();
    }

    pub fn redo(&mut self) {
        if self.refuses_edit() || self.source_mode {
            return;
        }
        self.typing_open = false;
        let mut stack = self.undo.take().expect("undo stack in use");
        let changed = stack.redo(self);
        self.undo = Some(stack);
        if changed.is_some() {
            self.emit(ControllerEvent::UndoStateChanged);
        }
        self.sync_model();
    }

    /// The history's generation, the position in it and the step there.
    pub fn undo_token(&self) -> String {
        let Some(stack) = &self.undo else {
            return String::new();
        };
        let index = stack.index();
        let serial = if index > 0 {
            stack.command(index - 1).map_or(0, |c| c.serial)
        } else {
            0
        };
        format!("{}:{}:{}", self.undo_generation, index, serial)
    }

    /// Join the steps since `token` (an [`Self::undo_token`]) into one.
    pub fn join_undo_steps(&mut self, token: &str) -> bool {
        if self.source_mode || token.is_empty() {
            return false;
        }
        let parts: Vec<&str> = token.split(':').collect();
        if parts.len() != 3 || parts[0].parse::<u64>().ok() != Some(self.undo_generation) {
            return false;
        }
        let Ok(start) = parts[1].parse::<usize>() else {
            return false;
        };
        let serial: u64 = parts[2].parse().unwrap_or(0);
        let stack = self.undo.as_ref().unwrap();
        let end = stack.index();
        if start > end {
            return false;
        }
        self.typing_open = false;
        let stack = self.undo.as_ref().unwrap();
        let before = if start > 0 {
            stack.command(start - 1).map_or(0, |c| c.serial)
        } else {
            0
        };
        if before != serial {
            return false;
        }
        if end - start <= 1 {
            return true;
        }
        let mut joined = Some(stack.command(end - 1).unwrap().delta.clone());
        let mut i = end as isize - 2;
        while i >= start as isize && joined.is_some() {
            joined = self.model.document().composed(
                &stack.command(i as usize).unwrap().delta,
                joined.as_ref().unwrap(),
                false,
            );
            i -= 1;
        }
        let Some(joined) = joined else { return false };
        if joined.is_empty() {
            return true;
        }
        let focus_before = stack.command(start).unwrap().focus_before.clone();
        let focus_after = stack.command(end - 1).unwrap().focus_after.clone();
        self.joining_steps = true;
        let mut stack = self.undo.take().unwrap();
        let changed = stack.set_index(start, self);
        self.undo = Some(stack);
        self.joining_steps = false;
        if changed.is_some() {
            self.emit(ControllerEvent::UndoStateChanged);
        }
        self.push_step(EditCommand::new(joined, focus_before, focus_after, 0));
        self.typing_open = false;
        true
    }

    /// Undo the step `token` names while it is the last one.
    pub fn undo_step(&mut self, token: &str) -> bool {
        if self.refuses_edit()
            || self.source_mode
            || token.is_empty()
            || token != self.undo_token()
            || !self.can_undo()
        {
            return false;
        }
        self.undo();
        true
    }

    // --- Source mode ----------------------------------------------------------------------------------

    /// The whole file (source mode edits it; outside source mode the text as it is saved).
    pub fn source_text(&self) -> String {
        if self.source_mode {
            self.source_text.clone()
        } else {
            self.text_to_save()
        }
    }

    pub fn set_source_text(&mut self, edited: &str) {
        if self.refuses_edit() {
            return;
        }
        let current = if self.source_mode {
            self.source_text.clone()
        } else {
            self.text()
        };
        let source_text = if edited.contains('\r') {
            edited.to_owned()
        } else {
            blocktext::restore_line_endings(&current, edited, self.model.document().eol().as_str())
        };
        if !self.source_mode {
            let focus = self.current_focus();
            self.apply_text(&source_text, &focus);
            self.emit(ControllerEvent::SourceTextChanged);
            self.sync_model();
            return;
        }
        if self.source_text == source_text {
            return;
        }
        self.source_text = source_text;
        self.source_edited = true;
        self.mark_dirty(0, true);
        self.emit(ControllerEvent::SourceTextChanged);
        self.sync_model();
    }

    /// Source mode: `removed` bytes at `from` of the text the source editor shows (every line
    /// break "\n") replaced by `inserted`.
    pub fn edit_source_text(
        &mut self,
        from: usize,
        removed: usize,
        inserted: &str,
    ) -> SourceEditResult {
        if !self.source_mode {
            return SourceEditResult::Unfit;
        }
        if self.refuses_edit() {
            return SourceEditResult::Refused;
        }
        let eol = self.model.document().eol().as_str();
        let Some(edit) = blocktext::source_edit_of(&self.source_text, from, removed, inserted, eol)
        else {
            return SourceEditResult::Unfit;
        };
        if self.source_text[edit.from..edit.from + edit.removed] == edit.inserted {
            return SourceEditResult::Unchanged;
        }
        self.source_text
            .replace_range(edit.from..edit.from + edit.removed, &edit.inserted);
        self.source_edited = true;
        self.mark_dirty(0, true);
        self.emit(ControllerEvent::SourceTextChanged);
        self.sync_model();
        SourceEditResult::Applied
    }

    pub fn set_source_mode(&mut self, on: bool) {
        if self.source_mode == on || (on && self.refuses_edit()) {
            return;
        }
        if on {
            self.stop_editing();
            self.source_text = self.text();
            self.source_before = self.source_text.clone();
            self.source_edited = false;
            self.source_mode = true;
        } else {
            self.emit(ControllerEvent::SourceTextWanted);
            self.source_mode = false;
            let edited = std::mem::take(&mut self.source_text);
            if self.source_edited && edited != self.text() {
                self.apply_text(&edited, &Focus::at(-1, -1));
            }
            self.follow_stale_rows();
            self.mark_dirty(0, true);
        }
        self.emit(ControllerEvent::SourceModeChanged);
        self.emit(ControllerEvent::SourceTextChanged);
        self.sync_model();
    }

    // --- Tracking -------------------------------------------------------------------------------------

    /// A handle that follows `row`'s block through edits (0 for an invalid row).
    pub fn track_block(&mut self, row: isize) -> i32 {
        if !self.valid_row(row) {
            return 0;
        }
        let handle = self.next_track_handle;
        self.next_track_handle += 1;
        self.tracked.insert(handle, self.uid_at(row));
        handle
    }

    pub fn tracked_row(&self, handle: i32) -> isize {
        match self.tracked.get(&handle) {
            Some(&uid) if uid != 0 => self.row_of(uid),
            _ => -1,
        }
    }

    pub fn untrack(&mut self, handle: i32) {
        self.tracked.remove(&handle);
    }
}

/// `^[\s\-*+]*$`: nothing but white space and list markers (a new page's empty content).
fn is_blank_page(content: &str) -> bool {
    content
        .chars()
        .all(|c| c.is_whitespace() || c == '-' || c == '*' || c == '+')
}

/// Logseq's `collapsed:: true` line (`(^|\n)\s*collapsed::\s*true\s*($|\n)`, case-insensitive).
fn collapsed_property(body: &str) -> bool {
    body.split('\n').any(|line| {
        let t = line.trim_matches(|c: char| c.is_whitespace());
        let lower = t.to_lowercase();
        let Some(rest) = lower.strip_prefix("collapsed::") else {
            return false;
        };
        rest.trim() == "true"
    })
}

/// The length in bytes of the common suffix of `a` and `b` (at most `limit`), at character
/// boundaries.
pub(crate) fn common_suffix(a: &str, b: &str, limit: usize) -> usize {
    let mut same = 0;
    for (ca, cb) in a.chars().rev().zip(b.chars().rev()) {
        if ca != cb || same + ca.len_utf8() > limit {
            break;
        }
        same += ca.len_utf8();
    }
    same
}

/// A caret given against `old` (bytes) applied to `new` as the C++ applies its number of UTF-16
/// units: clamped to the text, a position inside a character (the middle of a surrogate pair in
/// the C++) moved after it (`snapToCharacter`).
pub(crate) fn carry_caret(old: &str, cursor: usize, new: &str) -> usize {
    let units = utf16_units_before(old, cursor);
    let mut acc = 0usize;
    for (i, c) in new.char_indices() {
        if acc >= units {
            return i;
        }
        acc += c.len_utf16();
        if acc > units {
            return i + c.len_utf8();
        }
    }
    new.len()
}

/// [`carry_caret`] without the snap: a position inside a character stays a position of `new`'s
/// UTF-16 count past it, expressed as the character's end (bytes cannot stand inside it). For a
/// caret the C++ records unsnapped (an undo step's focus): it is snapped where applied.
fn carry_units(old: &str, cursor: usize, new: &str) -> isize {
    carry_caret(old, cursor, new) as isize
}

/// UTF-16 units of `text` before byte `at` (clamped; inside a character: up to its start).
fn utf16_units_before(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    brulion_util::strings::utf16_len(&text[..at])
}
