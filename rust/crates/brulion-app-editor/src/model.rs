//! [`BlockListModel`] — the rows of the block editor (`blocklistmodel.h`): one row per block of a
//! [`BlockDocument`], in document order. Zoom and folding are model state: hidden rows stay with
//! `visible` false, so rows are always document block indices.
//!
//! Rows are identified by the document's uid while it lives: the model keeps its own row list
//! and replays an operation's [`BlockChange`]s as [`ModelEvent`]s — inserted, removed, moved and
//! changed ranges, as `QAbstractListModel` reports them (`rowsInserted`, `rowsRemoved`,
//! `rowsMoved`, `dataChanged` with its roles) — so a view keeps the rows of untouched blocks.
//! Replacing the whole content ([`BlockListModel::replace_content`]) diffs the old and new
//! blocks and keeps the rows of unchanged ones.
//!
//! The QML roles are the fields of [`RowData`] ([`BlockListModel::row`]); each also has a getter
//! of its own (a view reads only what it draws). [`Role`] names them in change events.
//!
//! # Where it matches Qt on purpose
//!
//! * The events are the C++ model's signals in the C++'s order (`beginRemoveRows` …
//!   `endRemoveRows` is one [`ModelEvent::Removed`]); a `dataChanged` over every role is
//!   [`Roles::ALL`].
//! * The caches decide which content roles an edit reports (`calcResults`, `tableData`, `html`
//!   of rows that depend on the page): calc epochs, calc-neutral edits and the typing fast path
//!   are ported as they are, so the events are the C++'s.
//!
//! # Differences
//!
//! * Positions are byte offsets (R5): `editOffset`, `renderOffset`. The renderer's `date:` /
//!   `reminder:` hrefs keep the C++'s UTF-16 ranges of the rendered text (as `brulion-markdown`
//!   does); a consumer maps them with `brulion-text-offsets`.
//! * `embeds`, `transclusions` and `chartData` stay [`ValueMap`]s (their many shapes are typed
//!   when Phase 9 draws them); `calcResults`, `tableData`, `properties`, `propertiesInfo` and
//!   `query` are typed.
//! * A local picture's pixel size comes from the host ([`EditorHost::asset_pixel_size`]): the
//!   crate reads no file (R7).
//! * The clock's time zone (a task's running clock) is a parameter ([`BlockListModel::set_time_zone`]).
//! * Not ported yet (listed in docs/RUST.md): following the index precisely (`followIndex()`
//!   re-renders everything, as the C++ does without an index), charts, spell marks. The
//!   transclusions' own differences: [`transclusions`]'s docs.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use brulion_calc::{CalcLocale, PageCalc, Scope, TableAlign, TableSortOptions};
use brulion_dates::{Date, UiLocale};
use brulion_markdown::{
    BlockChange, BlockChangeType, BlockDocument, BlockEntry, BlockKind, EditResult,
    INLINE_CALC_ERROR, InlineQueryView, InlineRenderer, LinkPartTargetKind, MacroViewState,
    Palette, RenderContext, RenderedText, SubtaskProgress, TagStyle, TaskStatus, TracedHtml, Value,
    VaultConfig,
};
use jiff::tz::TimeZone;

use crate::blocktext::{
    self, BlockShape, BlockView, Embed, QueryInfo, kind_name, only_embeds, plain_text_of, shape_of,
    task_status_name, view_name,
};
use crate::host::{EditorHost, ValueMap, map_str};
use crate::utf16;

pub mod transclusions;

/// A block's uid in its document.
pub type Uid = u64;

/// The model's roles (`BlockListModel::Role`), named in change events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Role {
    Display,
    Raw,
    Body,
    EditText,
    EditOffset,
    Html,
    Depth,
    DocDepth,
    Kind,
    View,
    HeadingLevel,
    Lang,
    HasChildren,
    Collapsed,
    Visible,
    TaskStatus,
    BlockId,
    IsEditing,
    IsSelected,
    IsZoomRoot,
    CalcResults,
    TableData,
    ChartData,
    Embeds,
    OnlyEmbeds,
    Properties,
    Query,
    CalloutType,
    CalloutFolded,
    Line,
    Uid,
    PlainText,
    Transclusions,
    ListMarker,
    PrevKind,
    NoteModeOnly,
    SelectionEdge,
    PropertiesInfo,
    TaskDated,
    Shown,
    RenderedText,
    TagTint,
    TagTintMode,
    MarginTicks,
    /// How many blocks a collapsed block hides (its descendants; 0 when it is not collapsed):
    /// the muted "· 2" after its text.
    HiddenCount,
}

impl Role {
    /// The role's QML name (`roleNames()`; `Display` is Qt's "display").
    pub fn name(self) -> &'static str {
        match self {
            Role::Display => "display",
            Role::Raw => "raw",
            Role::Body => "body",
            Role::EditText => "editText",
            Role::EditOffset => "editOffset",
            Role::Html => "html",
            Role::Depth => "depth",
            Role::DocDepth => "docDepth",
            Role::Kind => "kind",
            Role::View => "view",
            Role::HeadingLevel => "headingLevel",
            Role::Lang => "lang",
            Role::HasChildren => "hasChildren",
            Role::Collapsed => "collapsed",
            Role::Visible => "visible",
            Role::TaskStatus => "taskStatus",
            Role::BlockId => "blockId",
            Role::IsEditing => "isEditing",
            Role::IsSelected => "isSelected",
            Role::IsZoomRoot => "isZoomRoot",
            Role::CalcResults => "calcResults",
            Role::TableData => "tableData",
            Role::ChartData => "chartData",
            Role::Embeds => "embeds",
            Role::OnlyEmbeds => "onlyEmbeds",
            Role::Properties => "properties",
            Role::Query => "query",
            Role::CalloutType => "calloutType",
            Role::CalloutFolded => "calloutFolded",
            Role::Line => "line",
            Role::Uid => "uid",
            Role::PlainText => "plainText",
            Role::Transclusions => "transclusions",
            Role::ListMarker => "listMarker",
            Role::PrevKind => "prevKind",
            Role::NoteModeOnly => "noteModeOnly",
            Role::SelectionEdge => "selectionEdge",
            Role::PropertiesInfo => "propertiesInfo",
            Role::TaskDated => "taskDated",
            Role::Shown => "shown",
            Role::RenderedText => "renderedText",
            Role::TagTint => "tagTint",
            Role::TagTintMode => "tagTintMode",
            Role::MarginTicks => "marginTicks",
            Role::HiddenCount => "hiddenCount",
        }
    }
}

/// A set of [`Role`]s; empty is every role (a `dataChanged` without roles).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Roles(u64);

impl Roles {
    /// Every role.
    pub const ALL: Roles = Roles(0);

    pub const fn of(roles: &[Role]) -> Roles {
        let mut bits = 0u64;
        let mut k = 0;
        while k < roles.len() {
            bits |= 1 << roles[k] as u8;
            k += 1;
        }
        Roles(bits)
    }

    /// Whether the set names `role` (every set does when it is [`Roles::ALL`]).
    pub fn contains(self, role: Role) -> bool {
        self.0 == 0 || self.0 & (1 << role as u8) != 0
    }

    pub fn is_all(self) -> bool {
        self.0 == 0
    }

    /// The roles, in [`Role`] order (empty for [`Roles::ALL`]).
    pub fn roles(self) -> Vec<Role> {
        ALL_ROLES
            .iter()
            .copied()
            .filter(|r| self.0 & (1 << *r as u8) != 0)
            .collect()
    }
}

const ALL_ROLES: [Role; 45] = [
    Role::Display,
    Role::Raw,
    Role::Body,
    Role::EditText,
    Role::EditOffset,
    Role::Html,
    Role::Depth,
    Role::DocDepth,
    Role::Kind,
    Role::View,
    Role::HeadingLevel,
    Role::Lang,
    Role::HasChildren,
    Role::Collapsed,
    Role::Visible,
    Role::TaskStatus,
    Role::BlockId,
    Role::IsEditing,
    Role::IsSelected,
    Role::IsZoomRoot,
    Role::CalcResults,
    Role::TableData,
    Role::ChartData,
    Role::Embeds,
    Role::OnlyEmbeds,
    Role::Properties,
    Role::Query,
    Role::CalloutType,
    Role::CalloutFolded,
    Role::Line,
    Role::Uid,
    Role::PlainText,
    Role::Transclusions,
    Role::ListMarker,
    Role::PrevKind,
    Role::NoteModeOnly,
    Role::SelectionEdge,
    Role::PropertiesInfo,
    Role::TaskDated,
    Role::Shown,
    Role::RenderedText,
    Role::TagTint,
    Role::TagTintMode,
    Role::MarginTicks,
    Role::HiddenCount,
];

/// The roles structural state changes (`StructuralRoles`).
pub const STRUCTURAL_ROLES: Roles = Roles::of(&[
    Role::Depth,
    Role::HasChildren,
    Role::Collapsed,
    Role::Visible,
    Role::IsEditing,
    Role::IsSelected,
    Role::IsZoomRoot,
    Role::PrevKind,
    Role::SelectionEdge,
    Role::Shown,
    Role::HiddenCount,
]);

/// The roles an edit of a block's text in place can change (`TextRoles`).
pub const TEXT_ROLES: Roles = Roles::of(&[
    Role::Display,
    Role::Raw,
    Role::Body,
    Role::EditText,
    Role::EditOffset,
    Role::Html,
    Role::RenderedText,
    Role::DocDepth,
    Role::Kind,
    Role::View,
    Role::HeadingLevel,
    Role::Lang,
    Role::TaskStatus,
    Role::TaskDated,
    Role::BlockId,
    Role::Embeds,
    Role::OnlyEmbeds,
    Role::Properties,
    Role::PropertiesInfo,
    Role::Query,
    Role::CalloutType,
    Role::CalloutFolded,
    Role::PlainText,
    Role::Transclusions,
    Role::ListMarker,
    Role::NoteModeOnly,
    Role::TagTint,
    Role::TagTintMode,
    Role::MarginTicks,
]);

/// What `invalidateRendering()` reports for every row.
const RENDERING_ROLES: Roles = Roles::of(&[
    Role::Html,
    Role::RenderedText,
    Role::Embeds,
    Role::OnlyEmbeds,
    Role::Transclusions,
    Role::Properties,
    Role::MarginTicks,
]);

/// A change the model reports (`QAbstractItemModel`'s signals, and its own).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelEvent {
    /// `modelReset`: every row anew.
    Reset,
    /// `rowsInserted(first, last)`.
    Inserted { first: usize, last: usize },
    /// `rowsRemoved(first, last)`.
    Removed { first: usize, last: usize },
    /// `rowsMoved(first, last, destination)` (destination before the move, as Qt's).
    Moved {
        first: usize,
        last: usize,
        destination: usize,
    },
    /// `dataChanged(first, last, roles)`.
    Changed {
        first: usize,
        last: usize,
        roles: Roles,
    },
    /// `countChanged`.
    CountChanged,
    /// `visibleCountChanged`.
    VisibleCountChanged,
}

/// Where a selected row sits in the band of selected visible rows (`selectionEdge`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectionEdge {
    #[default]
    None,
    Single,
    First,
    Middle,
    Last,
}

impl SelectionEdge {
    /// "single" | "first" | "middle" | "last" | "".
    pub fn name(self) -> &'static str {
        match self {
            SelectionEdge::None => "",
            SelectionEdge::Single => "single",
            SelectionEdge::First => "first",
            SelectionEdge::Middle => "middle",
            SelectionEdge::Last => "last",
        }
    }
}

/// One line's result of a calc block (`calcResults`' `{line, value, error, assigned, label}`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CalcResult {
    pub line: usize,
    pub value: String,
    pub error: String,
    pub assigned: String,
    pub label: String,
}

/// A body cell of `tableData` (`{text, display, html, plain, error, formula}`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableCell {
    pub text: String,
    pub display: String,
    pub html: String,
    pub plain: String,
    pub error: String,
    pub formula: bool,
}

/// The `tableData` role of a table view.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableData {
    pub header: Vec<String>,
    pub header_html: Vec<String>,
    pub header_lines: usize,
    /// "left" | "center" | "right" | "" per column.
    pub aligns: Vec<String>,
    pub rows: Vec<Vec<TableCell>>,
    pub filters: Vec<String>,
    pub filtering: bool,
    pub shown: Vec<bool>,
    pub shown_count: usize,
}

/// One page property of the `properties` role (`pagePropertyMap()` + `html`, `itemsHtml`).
#[derive(Debug, Clone, PartialEq)]
pub struct PropertyRow {
    pub property: blocktext::PagePropertyMap,
    /// A text value rendered (links, tags; escaped); other types escaped.
    pub html: String,
    /// A list's items rendered.
    pub items_html: Vec<String>,
}

/// Everything a view reads of a row (the QML roles as fields).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RowData {
    pub raw: String,
    pub body: String,
    pub edit_text: String,
    pub edit_offset: usize,
    pub html: String,
    pub depth: usize,
    pub doc_depth: usize,
    pub kind: &'static str,
    pub view: &'static str,
    pub heading_level: usize,
    pub lang: String,
    pub has_children: bool,
    pub collapsed: bool,
    /// What a collapsed block hides: its descendants (0 when it is not collapsed).
    pub hidden_count: usize,
    pub visible: bool,
    pub task_status: &'static str,
    pub task_dated: bool,
    pub block_id: String,
    pub is_editing: bool,
    pub is_selected: bool,
    pub is_zoom_root: bool,
    pub calc_results: Vec<CalcResult>,
    pub table_data: Option<TableData>,
    pub chart_data: ValueMap,
    pub embeds: Vec<ValueMap>,
    pub only_embeds: bool,
    pub properties: Vec<PropertyRow>,
    pub properties_info: Option<blocktext::FrontmatterPropertiesInfo>,
    pub query: Option<QueryInfo>,
    pub callout_type: String,
    pub callout_folded: bool,
    pub line: usize,
    pub uid: Uid,
    pub plain_text: String,
    pub transclusions: Vec<ValueMap>,
    pub list_marker: String,
    pub prev_kind: &'static str,
    pub note_mode_only: bool,
    pub selection_edge: SelectionEdge,
    pub tag_tint: String,
    pub tag_tint_mode: u8,
    pub margin_ticks: Vec<crate::blockmargin::MarginTick>,
}

#[derive(Debug)]
struct RowState {
    display_depth: usize,
    has_children: bool,
    collapsed: bool,
    /// [`RowData::hidden_count`]
    hidden_count: usize,
    visible: bool,
    editing: bool,
    selected: bool,
    selection_edge: SelectionEdge,
    zoom_root: bool,
    prev_kind: &'static str,
    /// The line a view was last told (`None`: fetched with the row).
    line: Option<usize>,
    struct_known: bool,
    kind: BlockKind,
    doc_depth: usize,
    task: Option<TaskStatus>,
    shape: Option<BlockShape>,
    note_mode_only: bool,
    html: Option<String>,
    render_offset: usize,
    embeds: Option<(Vec<ValueMap>, bool)>,
    /// The `transclusions` role when built; whether they show this page (they follow its edits).
    transclusions: Option<Vec<ValueMap>>,
    transclusions_local: bool,
    /// What the transclusions read of other notes: the rendering's reads, the notes read or
    /// looked for, the blocks of other notes found by id (id → text).
    transclusion_reads: RenderReads,
    transclusion_sources: HashSet<String>,
    transclusion_blocks: HashMap<String, String>,
    calc_results: Vec<CalcResult>,
    table_data: Option<TableData>,
    table_filters: Vec<String>,
    table_filtering: bool,
    cell_html: HashMap<String, String>,
    properties: Option<(
        Vec<PropertyRow>,
        Option<blocktext::FrontmatterPropertiesInfo>,
    )>,
    depends_on_refs: bool,
    depends_on_calc: bool,
    html_progress: SubtaskProgress,
    html_calc_epoch: i64,
    results_valid: bool,
    results_use_scope: bool,
    results_use_refs: bool,
    results_epoch: i64,
    calc_text: Option<(bool, bool)>, // (inert, fences)
    scope: Option<(Rc<Scope>, i64)>,
    /// What the rendered roles read of other notes ([`BlockListModel::follow_index`]).
    html_reads: RenderReads,
    property_reads: RenderReads,
    /// Table cells keep theirs with `cell_html` (cleared together).
    table_reads: RenderReads,
}

/// What a rendering read of other notes through the host (`RenderRead`): followIndex() asks
/// again and renders the row again only when the answer differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadKind {
    Icon,
    LinkedBlock,
    BlockText,
    TaskDependency,
    Macro,
    InlineQuery,
}

#[derive(Debug, Clone)]
struct RenderRead {
    kind: ReadKind,
    /// Read through `render_context()` (this page), else `render_context_for(from_path)`.
    own: bool,
    from_path: String,
    target: String,
    id: String,
    note: String,
    value: String,
}

/// By kind, place and target: a construct rendered again replaces its entry.
type RenderReads = HashMap<String, RenderRead>;

fn icon_value(icon: &brulion_markdown::PageIcon) -> String {
    format!("{}:{}", icon.kind as i32, icon.name)
}

fn text_value(text: &Option<String>) -> String {
    match text {
        Some(t) => format!("1{t}"),
        None => "0".into(),
    }
}

fn macro_value(view: &brulion_markdown::MacroView) -> String {
    let mut out = format!("{}\u{1f}{}", view.state as i32, view.message);
    for p in &view.pieces {
        out.push_str(&format!(
            "\u{1e}{}{}{}{}\u{1f}{}",
            p.kind as i32,
            p.tone,
            if p.bold { 'b' } else { '-' },
            p.text,
            p.page
        ));
    }
    out
}

fn inline_query_value(view: &Option<InlineQueryView>) -> String {
    match view {
        Some(v) => format!("1{}\u{1f}{}\u{1f}{}", v.markdown, v.text, v.error),
        None => "0".into(),
    }
}

fn dependency_value(dep: &Option<brulion_markdown::TaskDependencyView>) -> String {
    match dep {
        Some(d) => format!("{}{}", if d.open { "o" } else { "c" }, d.text),
        None => "0".into(),
    }
}

impl Default for RowState {
    fn default() -> Self {
        RowState {
            display_depth: 0,
            has_children: false,
            collapsed: false,
            hidden_count: 0,
            visible: true,
            editing: false,
            selected: false,
            selection_edge: SelectionEdge::None,
            zoom_root: false,
            prev_kind: "",
            line: None,
            struct_known: false,
            kind: BlockKind::Paragraph,
            doc_depth: 0,
            task: None,
            shape: None,
            note_mode_only: false,
            html: None,
            render_offset: 0,
            embeds: None,
            transclusions: None,
            transclusions_local: false,
            calc_results: Vec::new(),
            table_data: None,
            table_filters: Vec::new(),
            table_filtering: false,
            cell_html: HashMap::new(),
            properties: None,
            depends_on_refs: false,
            depends_on_calc: false,
            html_progress: SubtaskProgress::default(),
            html_calc_epoch: -1,
            results_valid: false,
            results_use_scope: false,
            results_use_refs: false,
            results_epoch: -1,
            calc_text: None,
            scope: None,
            html_reads: RenderReads::new(),
            transclusion_reads: RenderReads::new(),
            transclusion_sources: HashSet::new(),
            transclusion_blocks: HashMap::new(),
            property_reads: RenderReads::new(),
            table_reads: RenderReads::new(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct CalcFlags {
    sensitive: bool,
    open_after: bool,
}

#[derive(Default)]
struct ContentChanges {
    calc_rows: Vec<usize>,
    table_rows: Vec<usize>,
    chart_rows: Vec<usize>,
    html_rows: Vec<usize>,
    transclusion_rows: Vec<usize>,
    calc_consumers: bool,
}

/// The rows of the block editor (see the module docs).
pub struct BlockListModel {
    doc: BlockDocument,
    text: RefCell<Option<String>>,
    page_calc: RefCell<Option<Rc<PageCalc>>>,
    calc_epoch: i64,
    calc_flags: HashMap<Uid, CalcFlags>,
    calc_flags_valid: bool,
    has_calc_consumers: Cell<bool>,
    rows: Vec<Uid>,
    doc_index: HashMap<Uid, usize>,
    state: RefCell<HashMap<Uid, RowState>>,
    dependents: RefCell<HashSet<Uid>>,
    typing_fast_path: bool,
    zoom_uid: Uid,
    collapsed: HashSet<Uid>,
    folding_enabled: bool,
    visible_count: usize,
    visible_rows: Vec<usize>,
    resetting: bool,
    editing_uid: Uid,
    selected_uids: HashSet<Uid>,
    host: Option<Rc<dyn EditorHost>>,
    path: String,
    palette: Palette,
    locale: UiLocale,
    today: Option<Date>,
    time_zone: TimeZone,
    config: RefCell<Option<(VaultConfig, ValueMap)>>,
    events: Vec<ModelEvent>,
    translate: crate::blockmargin::Translate<'static>,
    /// Where rendering records what it reads of other notes (the innermost recording last).
    recording: RefCell<Vec<RenderReads>>,
    /// The index version everything rendered is current with, of the index with that serial.
    index_serial: u64,
    index_version: i64,
}

impl std::fmt::Debug for BlockListModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlockListModel")
            .field("rows", &self.rows.len())
            .field("path", &self.path)
            .finish()
    }
}

impl Default for BlockListModel {
    fn default() -> Self {
        Self::new()
    }
}

/// The text may hold an inline calculation (`` `= expr` ``), whitespace (and a quote's `>` after
/// a line break) between the backtick and `=` (`hasInlineCalc`).
pub(crate) fn has_inline_calc(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut search = 0;
    while let Some(off) = text[search..].find('`') {
        let i = search + off;
        let mut j = i + 1;
        let mut line_break = false;
        while j < bytes.len() {
            let c = text[j..].chars().next().unwrap();
            if c.is_whitespace() || (line_break && c == '>') {
                line_break = line_break || c == '\n';
                j += c.len_utf8();
            } else {
                break;
            }
        }
        if j < bytes.len() && bytes[j] == b'=' {
            return true;
        }
        search = i + 1;
    }
    false
}

/// `((id))` or `[[…#^id]]` (`hasBlockRef`).
pub(crate) fn has_block_ref(text: &str) -> bool {
    text.contains("((") || text.contains("#^")
}

fn line_end(s: &str, mut from: usize) -> usize {
    let b = s.as_bytes();
    while from < b.len() && b[from] != b'\n' && b[from] != b'\r' {
        from += 1;
    }
    from
}

fn next_line(s: &str, end: usize) -> usize {
    let b = s.as_bytes();
    end + if end + 1 < b.len() && b[end] == b'\r' && b[end + 1] == b'\n' {
        2
    } else {
        1
    }
}

fn has_fence(s: &str) -> bool {
    s.contains("```") || s.contains("~~~")
}

/// `calcInert`: no fence characters, no `::`, no line that could open or close frontmatter.
fn calc_inert(s: &str) -> bool {
    if has_fence(s) || s.contains("::") {
        return false;
    }
    let mut start = 0;
    while start <= s.len() {
        let end = line_end(s, start);
        let line = s[start..end].trim();
        if line.starts_with("---") || line.starts_with("...") {
            return false;
        }
        start = next_line(s, end);
    }
    true
}

fn align_name(a: TableAlign) -> &'static str {
    match a {
        TableAlign::Left => "left",
        TableAlign::Center => "center",
        TableAlign::Right => "right",
        TableAlign::None => "",
    }
}

/// `html` (rendered from text starting `by` UTF-16 units into the text the ranges name) with the
/// ranges of its token and day links moved by `by` (`shiftRangeLinks`).
pub(crate) fn shift_range_links(html: &str, by: usize) -> String {
    const SCHEMES: [&str; 6] = ["date", "reminder", "recur", "prio", "day", "macro"];
    let mut out = String::with_capacity(html.len());
    let mut last = 0;
    let mut search = 0;
    while let Some(off) = html[search..].find("href=\"") {
        let at = search + off;
        let rest = &html[at + 6..];
        search = at + 6;
        let Some(colon) = rest.find(':') else {
            continue;
        };
        let scheme = &rest[..colon];
        if !SCHEMES.contains(&scheme) {
            continue;
        }
        let nums = &rest[colon + 1..];
        let d1 = nums.bytes().take_while(u8::is_ascii_digit).count();
        if d1 == 0 || nums.as_bytes().get(d1) != Some(&b'-') {
            continue;
        }
        let d2 = nums[d1 + 1..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        if d2 == 0 || nums.as_bytes().get(d1 + 1 + d2) != Some(&b'"') {
            continue;
        }
        let a: i64 = nums[..d1].parse().unwrap_or(0);
        let b: i64 = nums[d1 + 1..d1 + 1 + d2].parse().unwrap_or(0);
        let end = at + 6 + colon + 1 + d1 + 1 + d2 + 1;
        out.push_str(&html[last..at]);
        out.push_str(&format!(
            "href=\"{scheme}:{}-{}\"",
            a + by as i64,
            b + by as i64
        ));
        last = end;
        search = end;
    }
    out.push_str(&html[last..]);
    out
}

/// The visible text of renderer output (`detail::richTextToPlain`).
pub fn rich_text_to_plain(html: &str) -> String {
    const ENTITIES: [(&str, char); 6] = [
        ("nbsp", '\u{a0}'),
        ("amp", '&'),
        ("lt", '<'),
        ("gt", '>'),
        ("quot", '"'),
        ("#39", '\''),
    ];
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    let mut i = 0;
    while i < html.len() {
        let c = html[i..].chars().next().unwrap();
        let n = c.len_utf8();
        if in_tag {
            in_tag = c != '>';
            i += n;
            continue;
        }
        if c == '<' {
            in_tag = true;
            if html[i..].starts_with("<br") {
                out.push(' ');
            }
            i += n;
            continue;
        }
        if c == '&'
            && let Some(rel) = html[i..].find(';')
        {
            let semi = i + rel;
            // (Within 6 UTF-16 units: the entities are ASCII.)
            if semi > i && utf16::len(&html[i..semi]) <= 6 {
                let entity = &html[i + 1..semi];
                if let Some((_, decoded)) = ENTITIES.iter().find(|(name, _)| *name == entity) {
                    out.push(*decoded);
                    i = semi + 1;
                    continue;
                }
            }
        }
        out.push(c);
        i += n;
    }
    out
}

/// Longest common subsequence of two lists as matched index pairs, common prefix and suffix
/// first; a middle part over 4 000 000 cells is treated as replaced (`matchBlocks`).
pub fn match_blocks(a: &[String], b: &[String]) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    let mut start = 0;
    while start < a.len() && start < b.len() && a[start] == b[start] {
        pairs.push((start, start));
        start += 1;
    }
    let mut end_a = a.len();
    let mut end_b = b.len();
    let mut suffix = Vec::new();
    while end_a > start && end_b > start && a[end_a - 1] == b[end_b - 1] {
        end_a -= 1;
        end_b -= 1;
        suffix.push((end_a, end_b));
    }
    suffix.reverse();
    let n = end_a - start;
    let m = end_b - start;
    if n > 0 && m > 0 && (n as u64) * (m as u64) <= 4_000_000 {
        let w = m + 1;
        let mut dp = vec![0u32; (n + 1) * w];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                dp[i * w + j] = if a[start + i] == b[start + j] {
                    dp[(i + 1) * w + j + 1] + 1
                } else {
                    dp[(i + 1) * w + j].max(dp[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if a[start + i] == b[start + j] {
                pairs.push((start + i, start + j));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * w + j] >= dp[i * w + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    pairs.extend(suffix);
    pairs
}

/// Each block of `doc` as the text [`match_blocks`] compares: kind, prefix, body and depth.
pub fn block_sources(doc: &BlockDocument) -> Vec<String> {
    (0..doc.count())
        .map(|i| {
            let e = doc.at(i);
            format!("{}|{}{}|{}", e.kind as i32, e.prefix, e.body, e.depth)
        })
        .collect()
}

fn uids_of(doc: &BlockDocument) -> Vec<Uid> {
    (0..doc.count()).map(|i| doc.at(i).uid).collect()
}

impl BlockListModel {
    pub fn new() -> Self {
        BlockListModel {
            doc: BlockDocument::default(),
            text: RefCell::new(Some(String::new())),
            page_calc: RefCell::new(None),
            calc_epoch: 0,
            calc_flags: HashMap::new(),
            calc_flags_valid: false,
            has_calc_consumers: Cell::new(false),
            rows: Vec::new(),
            doc_index: HashMap::new(),
            state: RefCell::new(HashMap::new()),
            dependents: RefCell::new(HashSet::new()),
            typing_fast_path: true,
            zoom_uid: 0,
            collapsed: HashSet::new(),
            folding_enabled: true,
            visible_count: 0,
            visible_rows: Vec::new(),
            resetting: false,
            editing_uid: 0,
            selected_uids: HashSet::new(),
            host: None,
            path: String::new(),
            palette: Palette::default(),
            locale: UiLocale::Polish,
            today: None,
            time_zone: TimeZone::UTC,
            config: RefCell::new(None),
            events: Vec::new(),
            translate: &crate::blockmargin::english,
            recording: RefCell::new(Vec::new()),
            index_serial: 0,
            index_version: -1,
        }
    }

    // --- Events ---------------------------------------------------------------------------

    /// The events since the last call (the view's signals), oldest first.
    pub fn take_events(&mut self) -> Vec<ModelEvent> {
        std::mem::take(&mut self.events)
    }

    /// The events not taken yet.
    pub fn events(&self) -> &[ModelEvent] {
        &self.events
    }

    fn emit(&mut self, event: ModelEvent) {
        self.events.push(event);
    }

    fn emit_rows_changed(&mut self, rows: &[usize], roles: Roles) {
        if rows.is_empty() || self.resetting {
            return;
        }
        let mut start = rows[0];
        let mut prev = start;
        for k in 1..=rows.len() {
            if k < rows.len() && rows[k] == prev + 1 {
                prev = rows[k];
                continue;
            }
            self.emit(ModelEvent::Changed {
                first: start,
                last: prev,
                roles,
            });
            if k < rows.len() {
                start = rows[k];
                prev = start;
            }
        }
    }

    // --- Rows -----------------------------------------------------------------------------

    pub fn count(&self) -> usize {
        self.rows.len()
    }

    pub fn visible_count(&self) -> usize {
        self.visible_count
    }

    /// The shown rows before `row`.
    pub fn visible_rows_before(&self, row: usize) -> usize {
        self.visible_rows.partition_point(|&r| r < row)
    }

    /// The row of the `n`-th shown row.
    pub fn visible_row_at(&self, n: usize) -> Option<usize> {
        self.visible_rows.get(n).copied()
    }

    pub fn document(&self) -> &BlockDocument {
        &self.doc
    }

    /// The document text (cached).
    pub fn text(&self) -> String {
        if let Some(t) = &*self.text.borrow() {
            return t.clone();
        }
        let t = self.doc.text();
        *self.text.borrow_mut() = Some(t.clone());
        t
    }

    fn doc_index_of_row(&self, row: usize) -> Option<usize> {
        self.rows
            .get(row)
            .and_then(|uid| self.doc_index.get(uid).copied())
    }

    /// Row of the block with `uid`.
    pub fn row_of_uid(&self, uid: Uid) -> Option<usize> {
        self.doc_index.get(&uid).copied()
    }

    /// The uid of `row`; 0 for none.
    pub fn uid_at(&self, row: usize) -> Uid {
        self.rows.get(row).copied().unwrap_or(0)
    }

    fn with_state<R>(&self, uid: Uid, f: impl FnOnce(&mut RowState) -> R) -> R {
        let mut map = self.state.borrow_mut();
        f(map.entry(uid).or_default())
    }

    fn cached_shape(&self, row: usize) -> BlockShape {
        let Some(i) = self.doc_index_of_row(row) else {
            return BlockShape::default();
        };
        let e = self.doc.at(i);
        self.with_state(e.uid, |st| {
            if st.shape.is_none() {
                let shape = shape_of(e);
                st.note_mode_only =
                    shape.view == BlockView::Frontmatter && blocktext::only_note_mode_key(&e.body);
                st.shape = Some(shape);
            }
            st.shape.clone().unwrap()
        })
    }

    /// The shape (view, edit mapping) of `row`.
    pub fn shape_at(&self, row: usize) -> BlockShape {
        self.cached_shape(row)
    }

    pub fn edit_text_at(&self, row: usize) -> String {
        self.cached_shape(row).edit_text
    }

    /// Offset (bytes) in the body of the text given to the renderer.
    pub fn render_offset_at(&self, row: usize) -> usize {
        let Some(i) = self.doc_index_of_row(row) else {
            return 0;
        };
        let _ = self.render_html(i);
        self.with_state(self.rows[row], |st| st.render_offset)
    }

    fn rebuild_index(&mut self) {
        self.doc_index.clear();
        for i in 0..self.doc.count() {
            self.doc_index.insert(self.doc.at(i).uid, i);
        }
    }

    // --- Content --------------------------------------------------------------------------

    /// Replace the content with a model reset (a page was loaded).
    pub fn reset_content(&mut self, content: &str) {
        self.doc.set_content(content);
        *self.text.borrow_mut() = Some(content.to_owned());
        self.state.borrow_mut().clear();
        self.rows = uids_of(&self.doc);
        self.rebuild_index();
        self.zoom_uid = 0;
        self.collapsed.clear();
        self.editing_uid = 0;
        self.selected_uids.clear();
        self.calc_content_changed();
        self.resetting = true;
        self.refresh(true);
        self.resetting = false;
        self.emit(ModelEvent::Reset);
        self.emit(ModelEvent::CountChanged);
    }

    /// Replace the content keeping the rows of unchanged blocks; uid → uid of the blocks kept
    /// (not a leading frontmatter row kept with another text).
    pub fn replace_content(&mut self, content: &str) -> HashMap<Uid, Uid> {
        let mut fresh = BlockDocument::with_reuse(content, &self.doc);
        let mut pairs = match_blocks(&block_sources(&self.doc), &block_sources(&fresh));
        let mut changed_in_place: Vec<usize> = Vec::new();
        let mut k = 0;
        while k < 2 && k < self.doc.count() && k < fresh.count() {
            let o = self.doc.at(k);
            let n = fresh.at(k);
            if o.kind != BlockKind::Frontmatter || n.kind != BlockKind::Frontmatter {
                break;
            }
            let yaml = |body: &str| body.trim().starts_with("---");
            if yaml(&o.body) != yaml(&n.body) {
                k += 1;
                continue;
            }
            if pairs.iter().any(|p| p.0 == k || p.1 == k) {
                k += 1;
                continue;
            }
            let mut paired = pairs.clone();
            paired.push((k, k));
            paired.sort();
            let ordered = paired.windows(2).all(|w| w[1].1 > w[0].1);
            if ordered {
                pairs = paired;
                changed_in_place.push(k);
            }
            k += 1;
        }
        let old_count = self.rows.len();
        let new_count = fresh.count();
        let mut adopted = Vec::with_capacity(pairs.len());
        let mut kept_old = vec![false; old_count];
        let mut kept_new = vec![false; new_count];
        let mut mapping = HashMap::new();
        for &(o, n) in &pairs {
            let uid = self.rows[o];
            kept_old[o] = true;
            kept_new[n] = true;
            adopted.push((n, uid));
            mapping.insert(uid, uid);
        }
        fresh.adopt_uids(&adopted);

        let mut r = old_count as isize - 1;
        while r >= 0 {
            if kept_old[r as usize] {
                r -= 1;
                continue;
            }
            let mut first = r as usize;
            while first > 0 && !kept_old[first - 1] {
                first -= 1;
            }
            {
                let mut map = self.state.borrow_mut();
                for row in &self.rows[first..=r as usize] {
                    map.remove(row);
                }
            }
            self.rows.drain(first..=r as usize);
            self.emit(ModelEvent::Removed {
                first,
                last: r as usize,
            });
            r = first as isize - 1;
        }
        for st in self.state.borrow_mut().values_mut() {
            st.calc_text = None;
        }
        for &k in &changed_in_place {
            self.invalidate_content(fresh.at(k).uid);
        }
        self.doc = fresh;
        *self.text.borrow_mut() = Some(content.to_owned());
        self.calc_content_changed();
        self.rebuild_index();
        if self.zoom_uid != 0 && !self.doc_index.contains_key(&self.zoom_uid) {
            self.zoom_uid = 0;
        }
        let index = &self.doc_index;
        self.collapsed.retain(|u| index.contains_key(u));
        if self.editing_uid != 0 && !self.doc_index.contains_key(&self.editing_uid) {
            self.editing_uid = 0;
        }
        let index = &self.doc_index;
        self.selected_uids.retain(|u| index.contains_key(u));
        let mut r = 0;
        while r < new_count {
            if kept_new[r] {
                r += 1;
                continue;
            }
            let mut last = r;
            while last + 1 < new_count && !kept_new[last + 1] {
                last += 1;
            }
            for k in r..=last {
                self.rows.insert(k, self.doc.at(k).uid);
            }
            self.emit(ModelEvent::Inserted { first: r, last });
            r = last + 1;
        }
        debug_assert_eq!(self.rows.len(), self.doc.count());
        if old_count != self.rows.len() {
            self.emit(ModelEvent::CountChanged);
        }
        self.refresh(true);
        for &k in &changed_in_place {
            self.emit(ModelEvent::Changed {
                first: k,
                last: k,
                roles: Roles::ALL,
            });
            mapping.remove(&self.rows[k]);
        }
        mapping
    }

    /// Run a document operation and replay its row changes.
    pub fn apply(&mut self, op: impl FnOnce(&mut BlockDocument) -> EditResult) -> EditResult {
        let old_count = self.rows.len();
        if self.has_calc_consumers.get() && !self.calc_flags_valid {
            self.analyse_calc();
        }
        let r = op(&mut self.doc);
        if !r.changed() {
            if self.doc.is_empty() {
                *self.text.borrow_mut() = None;
            }
            return r;
        }
        *self.text.borrow_mut() = None;
        *self.page_calc.borrow_mut() = None;
        if self.typing_fast_path && self.is_typing_edit(&r) {
            let rows = self.rows.clone();
            if !self.replay(&r.changes, &rows) {
                self.calc_content_changed();
            }
            if !self.refresh_typing(&r.changes) {
                self.refresh(true);
            }
            return r;
        }
        self.rebuild_index();
        let final_uids = uids_of(&self.doc);
        let mut calc_neutral = self.replay(&r.changes, &final_uids);
        if self.rows != final_uids {
            self.rows = final_uids;
            self.emit(ModelEvent::Reset);
            calc_neutral = false;
        }
        if !calc_neutral {
            self.calc_content_changed();
        }
        if old_count != self.rows.len() {
            self.emit(ModelEvent::CountChanged);
        }
        self.refresh(true);
        r
    }

    fn replay(&mut self, changes: &[BlockChange], final_uids: &[Uid]) -> bool {
        let mut neutral = self.calc_flags_valid;
        for c in changes {
            if c.count == 0 {
                continue;
            }
            match c.kind {
                BlockChangeType::Removed => {
                    if c.first + c.count > self.rows.len() {
                        return false;
                    }
                    neutral = neutral && c.first > 0;
                    for k in 0..c.count {
                        let uid = self.rows[c.first + k];
                        neutral =
                            neutral && self.calc_flags.get(&uid).is_some_and(|f| !f.sensitive);
                        self.calc_flags.remove(&uid);
                        self.state.borrow_mut().remove(&uid);
                    }
                    self.rows.drain(c.first..c.first + c.count);
                    self.emit(ModelEvent::Removed {
                        first: c.first,
                        last: c.first + c.count - 1,
                    });
                }
                BlockChangeType::Inserted => {
                    if c.first > self.rows.len() || c.first + c.count > final_uids.len() {
                        return false;
                    }
                    if neutral {
                        neutral = c.first > 0
                            && self
                                .calc_flags
                                .get(&self.rows[c.first - 1])
                                .is_some_and(|f| !f.open_after);
                    }
                    for k in 0..c.count {
                        let uid = final_uids[c.first + k];
                        self.rows.insert(c.first + k, uid);
                        self.state.borrow_mut().remove(&uid);
                        neutral = neutral && self.inert_now(uid);
                        if neutral {
                            self.calc_flags.insert(
                                uid,
                                CalcFlags {
                                    sensitive: false,
                                    open_after: false,
                                },
                            );
                        }
                    }
                    self.emit(ModelEvent::Inserted {
                        first: c.first,
                        last: c.first + c.count - 1,
                    });
                }
                BlockChangeType::Moved => {
                    neutral = false;
                    let Some(dest) = c.destination else {
                        return false;
                    };
                    if c.first + c.count > self.rows.len()
                        || dest > self.rows.len()
                        || (dest >= c.first && dest <= c.first + c.count)
                    {
                        return false;
                    }
                    let part: Vec<Uid> = self.rows.drain(c.first..c.first + c.count).collect();
                    let at = if dest > c.first { dest - c.count } else { dest };
                    for (k, uid) in part.into_iter().enumerate() {
                        self.rows.insert(at + k, uid);
                    }
                    self.emit(ModelEvent::Moved {
                        first: c.first,
                        last: c.first + c.count - 1,
                        destination: dest,
                    });
                }
                BlockChangeType::Changed => {
                    if c.first + c.count > self.rows.len() {
                        return false;
                    }
                    neutral = neutral && c.first > 0;
                    for k in 0..c.count {
                        let uid = self.rows[c.first + k];
                        neutral = neutral
                            && self.calc_flags.get(&uid).is_some_and(|f| !f.sensitive)
                            && self.inert_now(uid);
                        self.invalidate_content(uid);
                    }
                    self.emit(ModelEvent::Changed {
                        first: c.first,
                        last: c.first + c.count - 1,
                        roles: TEXT_ROLES,
                    });
                }
            }
        }
        neutral
    }

    fn inert_now(&self, uid: Uid) -> bool {
        self.doc_index.get(&uid).is_some_and(|&i| {
            calc_inert(self.doc.block_source(i)) && calc_inert(&self.doc.at(i).trailing)
        })
    }

    fn invalidate_content(&self, uid: Uid) {
        if let Some(st) = self.state.borrow_mut().get_mut(&uid) {
            st.shape = None;
            st.html = None;
            st.embeds = None;
            st.transclusions = None;
            st.properties = None;
            st.results_valid = false;
            st.calc_text = None;
        }
    }

    #[allow(clippy::needless_range_loop)]
    fn refresh(&mut self, content_changed: bool) {
        let n = self.rows.len();
        let mut zoom_row = if self.zoom_uid != 0 {
            self.row_of_uid(self.zoom_uid)
        } else {
            None
        };
        if self.zoom_uid != 0 && zoom_row.is_none() {
            self.zoom_uid = 0;
            zoom_row = None;
        }
        let (zoom_first, zoom_last, zoom_depth) = match zoom_row {
            Some(z) => {
                let range = self.doc.subtree_range(z).unwrap();
                (range.first, range.last(), self.doc.at(z).depth)
            }
            None => (0, n.saturating_sub(1), 0),
        };
        let index = &self.doc_index;
        self.collapsed.retain(|u| index.contains_key(u));
        let mut dirty = vec![false; n];
        let mut visible_rows = Vec::new();
        let mut line_rows = Vec::new();
        let mut content = ContentChanges::default();
        if content_changed {
            self.dependents.borrow_mut().clear();
        }
        let mut prev_kind: &'static str = "";
        let mut visible_count = 0;
        for row in 0..n {
            let Some(i) = self.doc_index_of_row(row) else {
                continue;
            };
            let e = self.doc.at(i);
            let mut note_mode_only = false;
            if e.kind == BlockKind::Frontmatter {
                let _ = self.cached_shape(row);
                note_mode_only = self.with_state(e.uid, |st| st.note_mode_only);
            }
            let has_children = self.doc.has_children(i);
            let collapsed = self.folding_enabled && has_children && self.collapsed.contains(&e.uid);
            let hidden_count = if collapsed {
                self.doc
                    .subtree_range(i)
                    .map_or(0, |r| r.count.saturating_sub(1))
            } else {
                0
            };
            let editing = self.editing_uid != 0 && e.uid == self.editing_uid;
            let selected = self.selected_uids.contains(&e.uid);
            let mut visible = zoom_row.is_none() || (i >= zoom_first && i <= zoom_last);
            if visible && self.folding_enabled && !self.collapsed.is_empty() {
                let mut p = e.parent;
                while let Some(pi) = p {
                    if Some(pi) == zoom_row {
                        break;
                    }
                    if self.collapsed.contains(&self.doc.at(pi).uid) {
                        visible = false;
                        break;
                    }
                    p = self.doc.at(pi).parent;
                }
            }
            if note_mode_only && !editing && !selected {
                visible = false;
            }
            let display_depth = e.depth.saturating_sub(zoom_depth);
            let zoom_root = Some(row) == zoom_row;
            let kind = e.kind;
            let depth = e.depth;
            let task = e.task_status;
            let line = e.line;
            let uid = e.uid;
            let mut line_changed = false;
            self.with_state(uid, |st| {
                if has_children != st.has_children
                    || collapsed != st.collapsed
                    || hidden_count != st.hidden_count
                    || visible != st.visible
                    || display_depth != st.display_depth
                    || editing != st.editing
                    || selected != st.selected
                    || zoom_root != st.zoom_root
                    || prev_kind != st.prev_kind
                {
                    st.has_children = has_children;
                    st.collapsed = collapsed;
                    st.hidden_count = hidden_count;
                    st.visible = visible;
                    st.display_depth = display_depth;
                    st.editing = editing;
                    st.selected = selected;
                    st.zoom_root = zoom_root;
                    st.prev_kind = prev_kind;
                    dirty[row] = true;
                }
                st.struct_known = true;
                st.kind = kind;
                st.doc_depth = depth;
                st.task = task;
                if Some(line) != st.line {
                    if st.line.is_some() {
                        line_changed = true;
                    }
                    st.line = Some(line);
                }
                if !visible && st.selection_edge != SelectionEdge::None {
                    st.selection_edge = SelectionEdge::None;
                    dirty[row] = true;
                }
            });
            if line_changed {
                line_rows.push(row);
            }
            if visible {
                prev_kind = kind_name(kind);
                visible_count += 1;
                visible_rows.push(row);
            }
            if content_changed && self.refresh_content(row, i, &mut content) {
                self.dependents.borrow_mut().insert(uid);
            }
        }
        if content_changed {
            self.has_calc_consumers.set(content.calc_consumers);
        }
        {
            let mut map = self.state.borrow_mut();
            let selected: Vec<bool> = visible_rows
                .iter()
                .map(|r| map.get(&self.rows[*r]).is_some_and(|s| s.selected))
                .collect();
            for (k, &row) in visible_rows.iter().enumerate() {
                let st = map.get_mut(&self.rows[row]).unwrap();
                let mut edge = SelectionEdge::None;
                if st.selected {
                    let before = k > 0 && selected[k - 1];
                    let after = k + 1 < selected.len() && selected[k + 1];
                    edge = match (before, after) {
                        (true, true) => SelectionEdge::Middle,
                        (true, false) => SelectionEdge::Last,
                        (false, true) => SelectionEdge::First,
                        (false, false) => SelectionEdge::Single,
                    };
                }
                if edge != st.selection_edge {
                    st.selection_edge = edge;
                    dirty[row] = true;
                }
            }
        }
        let structural: Vec<usize> = (0..n).filter(|&r| dirty[r]).collect();
        self.emit_rows_changed(&structural, STRUCTURAL_ROLES);
        self.visible_rows = visible_rows;
        if visible_count != self.visible_count {
            self.visible_count = visible_count;
            self.emit(ModelEvent::VisibleCountChanged);
        }
        self.emit_content(&content);
        self.emit_rows_changed(&line_rows, Roles::of(&[Role::Line]));
    }

    fn emit_content(&mut self, c: &ContentChanges) {
        self.emit_rows_changed(&c.calc_rows, Roles::of(&[Role::CalcResults]));
        self.emit_rows_changed(&c.table_rows, Roles::of(&[Role::TableData]));
        self.emit_rows_changed(&c.chart_rows, Roles::of(&[Role::ChartData]));
        self.emit_rows_changed(&c.html_rows, Roles::of(&[Role::Html, Role::RenderedText]));
        self.emit_rows_changed(&c.transclusion_rows, Roles::of(&[Role::Transclusions]));
    }

    fn refresh_content(&self, row: usize, i: usize, out: &mut ContentChanges) -> bool {
        let shape = self.cached_shape(row);
        let e = self.doc.at(i);
        let uid = e.uid;
        self.with_state(uid, |st| {
            if shape.view != BlockView::Calc && !st.calc_results.is_empty() {
                st.calc_results.clear();
                out.calc_rows.push(row);
            }
            if shape.view != BlockView::Table && st.table_data.is_some() {
                st.table_data = None;
                out.table_rows.push(row);
            }
        });
        if shape.view == BlockView::Calc || shape.view == BlockView::Table {
            let (valid, use_scope, epoch, use_refs) = self.with_state(uid, |st| {
                (
                    st.results_valid,
                    st.results_use_scope,
                    st.results_epoch,
                    st.results_use_refs,
                )
            });
            if !valid
                || (use_scope && epoch != self.calc_epoch)
                || (shape.view == BlockView::Table && use_refs)
            {
                if shape.view == BlockView::Table {
                    if self.update_table(i) {
                        out.table_rows.push(row);
                    }
                } else {
                    let results = self.compute_calc_results(i);
                    let changed = self.with_state(uid, |st| {
                        st.results_valid = true;
                        st.results_epoch = self.calc_epoch;
                        st.results_use_scope = true;
                        if results != st.calc_results {
                            st.calc_results = results;
                            true
                        } else {
                            false
                        }
                    });
                    if changed {
                        out.calc_rows.push(row);
                    }
                }
            }
            out.calc_consumers =
                out.calc_consumers || self.with_state(uid, |st| st.results_use_scope);
        }
        let (html_valid, depends_calc, depends_refs, html_epoch, progress, has_children) = self
            .with_state(uid, |st| {
                (
                    st.html.is_some(),
                    st.depends_on_calc,
                    st.depends_on_refs,
                    st.html_calc_epoch,
                    st.html_progress,
                    st.has_children,
                )
            });
        if html_valid && depends_calc {
            out.calc_consumers = true;
        }
        let progress_changed = html_valid
            && e.task_status.is_some()
            && (has_children || progress.total > 0)
            && self.subtask_progress_at(i) != progress;
        if html_valid
            && (progress_changed || depends_refs || (depends_calc && html_epoch != self.calc_epoch))
        {
            let before = self
                .with_state(uid, |st| st.html.take())
                .unwrap_or_default();
            if self.render_html(i) != before {
                out.html_rows.push(row);
            }
        }
        // Embeds of this page show its current text.
        let before = self.with_state(uid, |st| {
            if st.transclusions_local {
                st.transclusions.take()
            } else {
                None
            }
        });
        if let Some(before) = before
            && self.ensure_transclusions(row) != before
        {
            out.transclusion_rows.push(row);
        }
        let (html_valid, depends_calc, depends_refs, local) = self.with_state(uid, |st| {
            (
                st.html.is_some(),
                st.depends_on_calc,
                st.depends_on_refs,
                st.transclusions.is_some() && st.transclusions_local,
            )
        });
        matches!(
            shape.view,
            BlockView::Calc | BlockView::Table | BlockView::Chart
        ) || (html_valid && (depends_refs || depends_calc))
            || local
    }

    fn is_typing_edit(&self, r: &EditResult) -> bool {
        if self.doc.count() != self.rows.len() || self.resetting {
            return false;
        }
        let map = self.state.borrow();
        for c in &r.changes {
            if c.kind != BlockChangeType::Changed
                || c.count == 0
                || c.first + c.count > self.rows.len()
            {
                return false;
            }
            for k in c.first..c.first + c.count {
                let uid = self.rows[k];
                if self.doc.at(k).uid != uid || !map.get(&uid).is_some_and(|s| s.struct_known) {
                    return false;
                }
            }
        }
        true
    }

    fn refresh_typing(&mut self, changes: &[BlockChange]) -> bool {
        let n = self.rows.len();
        let mut rows = Vec::new();
        for c in changes {
            rows.extend(c.first..c.first + c.count);
        }
        let mut ancestors_of = Vec::new();
        {
            let map = self.state.borrow();
            for &row in &rows {
                let e = self.doc.at(row);
                let Some(st) = map.get(&e.uid) else {
                    return false;
                };
                if e.kind != st.kind
                    || e.kind == BlockKind::Frontmatter
                    || e.depth != st.doc_depth
                    || self.doc.has_children(row) != st.has_children
                {
                    return false;
                }
                let task_changed = e.task_status != st.task;
                if row + 1 < n {
                    match map.get(&self.rows[row + 1]) {
                        Some(next) if Some(self.doc.at(row + 1).line) == next.line => {}
                        _ => return false,
                    }
                }
                if task_changed {
                    ancestors_of.push(row);
                }
            }
        }
        let mut visit = rows.clone();
        {
            let mut deps = self.dependents.borrow_mut();
            deps.retain(|uid| match self.doc_index.get(uid) {
                Some(&row) => {
                    visit.push(row);
                    true
                }
                None => false,
            });
        }
        for &row in &ancestors_of {
            let mut p = self.doc.at(row).parent;
            while let Some(pi) = p {
                visit.push(pi);
                p = self.doc.at(pi).parent;
            }
        }
        visit.sort_unstable();
        visit.dedup();
        let mut content = ContentChanges::default();
        for &row in &visit {
            let uid = self.rows[row];
            let task = self.doc.at(row).task_status;
            self.with_state(uid, |st| st.task = task);
            if self.refresh_content(row, row, &mut content) {
                self.dependents.borrow_mut().insert(uid);
            } else {
                self.dependents.borrow_mut().remove(&uid);
            }
        }
        self.has_calc_consumers.set(content.calc_consumers);
        self.emit_content(&content);
        true
    }

    // --- Calculations ---------------------------------------------------------------------

    fn calc_locale(&self) -> CalcLocale {
        self.locale
    }

    fn scope_for(&self, i: usize) -> Rc<Scope> {
        let e = self.doc.at(i);
        if let Some(st) = self.state.borrow().get(&e.uid)
            && let Some((scope, epoch)) = &st.scope
            && *epoch == self.calc_epoch
        {
            return scope.clone();
        }
        let calc = {
            let mut pc = self.page_calc.borrow_mut();
            if pc.is_none() {
                *pc = Some(Rc::new(PageCalc::new(&self.text(), self.calc_locale())));
            }
            pc.clone().unwrap()
        };
        let scope = Rc::new(calc.scope_at(Some(e.line)));
        if let Some(st) = self.state.borrow_mut().get_mut(&e.uid) {
            st.scope = Some((scope.clone(), self.calc_epoch));
        }
        scope
    }

    fn calc_content_changed(&mut self) {
        self.calc_epoch += 1;
        *self.page_calc.borrow_mut() = None;
        self.calc_flags.clear();
        self.calc_flags_valid = false;
    }

    fn analyse_calc(&mut self) {
        self.calc_flags.clear();
        self.calc_flags_valid = true;
        let content = self.text();
        let all = content.as_str();
        let count = self.doc.count();
        let mut any_fences = false;
        for i in 0..count {
            let uid = self.doc.at(i).uid;
            let own = self.doc.closed_source(i);
            let trailing = self.doc.at(i).trailing.clone();
            let fences = self.with_state(uid, |st| {
                if st.calc_text.is_none() {
                    let inert = calc_inert(&own) && calc_inert(&trailing);
                    st.calc_text = Some((inert, has_fence(&own)));
                }
                st.calc_text.unwrap().1
            });
            any_fences = any_fences || fences;
        }
        const END: usize = usize::MAX;
        let mut regions: Vec<(usize, usize)> = Vec::new();
        let mut body_start = 0;
        let first_end = line_end(all, 0);
        let first_line = &all[..first_end];
        if first_line.trim() == "---" {
            let mut at = next_line(all, first_end);
            let mut n = 1;
            while at <= all.len() {
                let end = line_end(all, at);
                let l = &all[at..end];
                if (l.starts_with("---") || l.starts_with("...")) && l[3..].trim().is_empty() {
                    regions.push((0, n));
                    body_start = n + 1;
                    break;
                }
                at = next_line(all, end);
                n += 1;
            }
        }
        if any_fences {
            let mut fence_text = String::new();
            let mut fence_lines: Vec<usize> = Vec::new();
            for i in 0..count {
                let uid = self.doc.at(i).uid;
                if !self.with_state(uid, |st| st.calc_text.is_some_and(|c| c.1)) {
                    continue;
                }
                let own = self.doc.closed_source(i);
                let mut n = self.doc.at(i).line;
                let mut at = 0;
                while at <= own.len() {
                    let end = line_end(&own, at);
                    let l = if n == 0 { first_line } else { &own[at..end] };
                    if n >= body_start && has_fence(l) {
                        if !fence_lines.is_empty() {
                            fence_text.push('\n');
                        }
                        fence_text.push_str(l);
                        fence_lines.push(n);
                    }
                    at = next_line(&own, end);
                    n += 1;
                }
            }
            for b in brulion_calc::find_calc_blocks(&fence_text) {
                regions.push((
                    fence_lines[b.start_line],
                    if b.closed {
                        fence_lines[b.end_line]
                    } else {
                        END
                    },
                ));
            }
        }
        let mut r = 0;
        for i in 0..count {
            let e = self.doc.at(i);
            let first = e.line;
            let last = if i + 1 < count {
                self.doc.at(i + 1).line - 1
            } else {
                END - 1
            };
            while r < regions.len() && regions[r].1 < first {
                r += 1;
            }
            let mut k = r;
            while k + 1 < regions.len() && regions[k + 1].0 <= last {
                k += 1;
            }
            let in_region = r < regions.len() && regions[r].0 <= last;
            let inert = self.with_state(e.uid, |st| st.calc_text.is_some_and(|c| c.0));
            let flags = CalcFlags {
                sensitive: in_region || !inert,
                open_after: k < regions.len() && regions[k].0 <= last && regions[k].1 > last,
            };
            self.calc_flags.insert(e.uid, flags);
        }
    }

    fn compute_calc_results(&self, i: usize) -> Vec<CalcResult> {
        let s = shape_of(self.doc.at(i));
        let mut scope = (*self.scope_for(i)).clone();
        brulion_calc::evaluate_calc(&s.edit_text, &mut scope, self.calc_locale())
            .into_iter()
            .map(|r| CalcResult {
                line: r.line,
                value: r.value,
                error: r.error,
                assigned: r.assigned,
                label: r.label,
            })
            .collect()
    }

    fn update_table(&self, i: usize) -> bool {
        let table = self.compute_table_data(i);
        let uid = self.doc.at(i).uid;
        self.with_state(uid, |st| {
            st.results_valid = true;
            st.results_epoch = self.calc_epoch;
            if table == st.table_data {
                false
            } else {
                st.table_data = table;
                true
            }
        })
    }

    fn compute_table_data(&self, i: usize) -> Option<TableData> {
        let e = self.doc.at(i);
        let uid = e.uid;
        let Some(model) = brulion_calc::parse_table(&e.body) else {
            self.with_state(uid, |st| {
                st.results_use_scope = false;
                st.results_use_refs = false;
            });
            return None;
        };
        let is_formula = |cell: &str| cell.trim().starts_with('=');
        let formulas = model
            .rows
            .iter()
            .any(|row| row.iter().any(|c| is_formula(c)));
        let eval = if formulas {
            brulion_calc::evaluate_table(&model, self.calc_locale(), &self.scope_for(i))
        } else {
            brulion_calc::evaluate_table(&model, self.calc_locale(), &Scope::default())
        };
        self.with_state(uid, |st| {
            st.results_use_scope = formulas || has_inline_calc(&e.body);
            st.results_use_refs = has_block_ref(&e.body);
        });
        let kept = self.with_state(uid, |st| std::mem::take(&mut st.table_reads));
        self.recording.borrow_mut().push(kept);
        let renderer: RefCell<Option<InlineRenderer<'_>>> = RefCell::new(None);
        let cell_html = |cell: &str| -> String {
            if cell.trim().is_empty() {
                return String::new();
            }
            let live = has_inline_calc(cell) || has_block_ref(cell);
            if !live && let Some(h) = self.with_state(uid, |st| st.cell_html.get(cell).cloned()) {
                return h;
            }
            let mut r = renderer.borrow_mut();
            if r.is_none() {
                let mut ctx = self.render_context(i);
                ctx.hide_transclusions = false;
                ctx.date_links = true;
                ctx.day_links = false;
                *r = Some(InlineRenderer::new(ctx));
            }
            let html = r.as_ref().unwrap().render_block(cell, BlockKind::Paragraph);
            if !live {
                self.with_state(uid, |st| st.cell_html.insert(cell.to_owned(), html.clone()));
            }
            html
        };
        let aligns = model
            .aligns
            .iter()
            .map(|a| align_name(*a).to_owned())
            .collect();
        let lines_html = |lines: &[String], sep: &str| -> String {
            lines
                .iter()
                .map(|l| cell_html(l))
                .collect::<Vec<_>>()
                .join(sep)
        };
        let mut header_html = Vec::new();
        let mut header_lines = 1;
        for h in &model.header {
            let lines = blocktext::table_cell_lines(h);
            header_lines = header_lines.max(lines.len().min(3));
            header_html.push(if lines.len() > 1 {
                lines_html(&lines, "<br/>")
            } else {
                cell_html(h)
            });
        }
        let mut rows = Vec::with_capacity(model.rows.len());
        for (r, row) in model.rows.iter().enumerate() {
            let mut cells = Vec::with_capacity(model.header.len());
            for c in 0..model.header.len() {
                let cell = row.get(c).cloned().unwrap_or_default();
                let formula = is_formula(&cell);
                let value = eval.values.get(r).and_then(|v| v.get(c)).cloned().flatten();
                let display = if formula {
                    value.unwrap_or_else(|| cell.clone())
                } else {
                    cell.clone()
                };
                let error = eval
                    .errors
                    .get(r)
                    .and_then(|v| v.get(c))
                    .cloned()
                    .flatten()
                    .unwrap_or_default();
                let lines = if formula || !error.is_empty() {
                    Vec::new()
                } else {
                    blocktext::table_cell_lines(&cell)
                };
                let html = if formula || !error.is_empty() {
                    InlineRenderer::escape(&display)
                } else if lines.len() > 1 {
                    lines_html(&lines, " ")
                } else {
                    cell_html(&cell)
                };
                let plain = if formula {
                    display.clone()
                } else {
                    rich_text_to_plain(&html)
                };
                cells.push(TableCell {
                    text: cell,
                    display,
                    html,
                    plain,
                    error,
                    formula,
                });
            }
            rows.push(cells);
        }
        drop(renderer);
        let reads = self.recording.borrow_mut().pop().unwrap_or_default();
        self.with_state(uid, |st| st.table_reads = reads);
        let (mut filters, filtering) =
            self.with_state(uid, |st| (st.table_filters.clone(), st.table_filtering));
        filters.resize(model.header.len(), String::new());
        let options = TableSortOptions {
            locale: self.calc_locale(),
            today: self.today,
        };
        let shown = brulion_calc::table_rows_shown(&model, &eval, &filters, options);
        let shown_count = shown.iter().filter(|s| **s).count();
        Some(TableData {
            header: model.header.clone(),
            header_html,
            header_lines,
            aligns,
            rows,
            filters,
            filtering,
            shown,
            shown_count,
        })
    }

    /// The table of `row` computed again (its filters changed).
    fn refresh_table(&mut self, row: usize) {
        if let Some(i) = self.doc_index_of_row(row)
            && self.cached_shape(row).view == BlockView::Table
            && self.update_table(i)
        {
            self.emit_rows_changed(&[row], Roles::of(&[Role::TableData]));
        }
    }

    /// The filter of column `column` of the table in `row` (view state, nothing written).
    pub fn set_table_filter(&mut self, row: usize, column: usize, text: &str) {
        if row >= self.rows.len() || column > 1000 {
            return;
        }
        let unchanged = self.with_state(self.rows[row], |st| {
            if st.table_filters.len() <= column {
                st.table_filters.resize(column + 1, String::new());
            }
            if st.table_filters[column] == text && st.table_filtering {
                return true;
            }
            st.table_filters[column] = text.to_owned();
            st.table_filtering = true;
            false
        });
        if !unchanged {
            self.refresh_table(row);
        }
    }

    /// A cell of the table in `row` as styled runs (`tableCellText`: the renderer `tableData`'s
    /// cells use); empty for a blank cell or no such row.
    pub fn table_cell_text(&self, row: usize, cell: &str) -> RenderedText {
        let Some(i) = self.doc_index_of_row(row) else {
            return RenderedText::default();
        };
        if cell.trim().is_empty() {
            return RenderedText::default();
        }
        // (compute_table_data()'s renderer of cells.)
        let mut ctx = self.render_context(i);
        ctx.hide_transclusions = false;
        ctx.date_links = true;
        ctx.day_links = false;
        InlineRenderer::new(ctx).render_block_runs(cell, BlockKind::Paragraph)
    }

    /// Show or hide the table's filter row; hiding it clears the filters.
    pub fn set_table_filter_open(&mut self, row: usize, open: bool) {
        if row >= self.rows.len() {
            return;
        }
        let unchanged = self.with_state(self.rows[row], |st| {
            if st.table_filtering == open && (open || st.table_filters.is_empty()) {
                return true;
            }
            st.table_filtering = open;
            if !open {
                st.table_filters.clear();
            }
            false
        });
        if !unchanged {
            self.refresh_table(row);
        }
    }

    // --- Rendering --------------------------------------------------------------------------

    /// The host's vault configuration (cached until the rendering is invalidated).
    pub fn vault_config(&self) -> VaultConfig {
        if let Some((c, _)) = &*self.config.borrow() {
            return c.clone();
        }
        let source = self
            .host
            .as_ref()
            .map(|h| h.vault_config())
            .unwrap_or_default();
        let config = blocktext::markdown_vault_config(&blocktext::vault_config_from_map(&source));
        *self.config.borrow_mut() = Some((config.clone(), source));
        config
    }

    fn base_render_context(&self, path: &str) -> RenderContext<'_> {
        let mut ctx = RenderContext {
            today: self.today,
            locale: self.locale,
            palette: self.palette.clone(),
            ..RenderContext::default()
        };
        ctx.link_title = Some(brulion_markdown::journal_link_title(
            &self.vault_config(),
            ctx.locale,
            self.today,
        ));
        ctx.task_checkbox = false;
        ctx.hide_transclusions = true;
        ctx.date_links = true;
        let path = path.to_owned();
        if let Some(host) = self.host.clone() {
            let h = host.clone();
            let p = path.clone();
            ctx.resolve_page = Some(Rc::new(move |target: &str| {
                let resolved = h.resolve_link(target, &p);
                if resolved.is_empty() {
                    None
                } else {
                    Some(resolved)
                }
            }));
            let h = host.clone();
            let p = path.clone();
            ctx.resolve_link_part = Some(Rc::new(move |target: &str, part: usize| {
                h.link_part(target, part, &p)
                    .map_or(LinkPartTargetKind::New, |t| t.kind)
            }));
            let h = host.clone();
            let p = path.clone();
            ctx.page_icon = Some(Rc::new(move |target: &str| {
                let resolved = h.resolve_link(target, &p);
                if resolved.is_empty() {
                    Default::default()
                } else {
                    h.page_icon(&resolved)
                }
            }));
            if host.has_task_index() {
                let h = host.clone();
                ctx.task_dependency = Some(Rc::new(move |id: &str| h.task_dependency(id)));
            }
        } else {
            ctx.resolve_link_part = Some(Rc::new(|_: &str, _: usize| LinkPartTargetKind::New));
            ctx.page_icon = Some(Rc::new(|_: &str| Default::default()));
        }
        ctx
    }

    fn inline_query_of(
        host: &Option<Rc<dyn EditorHost>>,
        path: &str,
        expr: &str,
    ) -> Option<InlineQueryView> {
        let host = host.as_ref()?;
        if !host.queries_available() {
            return None;
        }
        let value = host.evaluate_dataview(expr, path);
        let kind = map_str(&value, "kind");
        if kind == "error" {
            return Some(InlineQueryView {
                markdown: String::new(),
                text: String::new(),
                error: map_str(&value, "text"),
            });
        }
        if kind != "value" {
            return None;
        }
        Some(InlineQueryView {
            markdown: map_str(&value, "markdown"),
            text: map_str(&value, "text"),
            error: String::new(),
        })
    }

    /// The render context of block `doc_index` of this page (`renderContext()`).
    pub fn render_context(&self, doc_index: usize) -> RenderContext<'_> {
        let mut ctx = self.base_render_context(&self.path);
        ctx.day_links = true;
        ctx.journal_config = self.vault_config();
        let host = self.host.clone();
        ctx.block_text = Some(Rc::new(move |id: &str| {
            for k in 0..self.doc.count() {
                if self.doc.at(k).block_id == id {
                    return Some(plain_text_of(self.doc.at(k), 120));
                }
            }
            if let Some(h) = &host {
                let t = h.block_text(id);
                if !t.is_empty() {
                    return Some(t);
                }
            }
            None
        }));
        let host = self.host.clone();
        let path = self.path.clone();
        ctx.linked_block_text = Some(Rc::new(move |target: &str, id: &str| {
            let resolved = match &host {
                Some(h) if !target.is_empty() => h.resolve_link(target, &path),
                _ => String::new(),
            };
            let t = if target.is_empty() || (!path.is_empty() && resolved == path) {
                for k in 0..self.doc.count() {
                    if self.doc.at(k).block_id == id {
                        return Some(plain_text_of(self.doc.at(k), 120));
                    }
                }
                host.as_ref().map(|h| h.block_text(id)).unwrap_or_default()
            } else if !resolved.is_empty() {
                host.as_ref().unwrap().linked_block_text(&resolved, id)
            } else {
                String::new()
            };
            if t.is_empty() { None } else { Some(t) }
        }));
        let locale = self.calc_locale();
        let scope: RefCell<Option<Rc<Scope>>> = RefCell::new(None);
        ctx.inline_calc = Some(Rc::new(move |expr: &str| {
            let s = {
                let mut slot = scope.borrow_mut();
                if slot.is_none() {
                    *slot = Some(self.scope_for(doc_index));
                }
                slot.clone().unwrap()
            };
            let r = brulion_calc::evaluate_inline(expr, &s, locale);
            if r.has_value() {
                r.value
            } else if r.has_error() {
                INLINE_CALC_ERROR.to_owned()
            } else {
                String::new()
            }
        }));
        let host = self.host.clone();
        let path = self.path.clone();
        ctx.inline_query = Some(Rc::new(move |expr: &str| {
            Self::inline_query_of(&host, &path, expr)
        }));
        if let Some(h) = self.host.clone()
            && h.renders_macros()
        {
            let path = self.path.clone();
            ctx.macro_view = Some(Rc::new(move |m| h.macro_view(m, &path)));
        }
        self.record_reads(&mut ctx, &self.path, true);
        ctx
    }

    /// The render context for text of another file (query results, embeds): links resolve from
    /// `path`, inline calculations see the variables of `content` above `line`.
    pub fn render_context_for(&self, path: &str, content: &str, line: usize) -> RenderContext<'_> {
        let mut ctx = self.base_render_context(path);
        if let Some(host) = self.host.clone() {
            let h = host.clone();
            ctx.block_text = Some(Rc::new(move |id: &str| {
                let t = h.block_text(id);
                if t.is_empty() {
                    None
                } else {
                    Some(brulion_qt::simplified(&t))
                }
            }));
            let h = host.clone();
            let p = path.to_owned();
            ctx.linked_block_text = Some(Rc::new(move |target: &str, id: &str| {
                let resolved = if target.is_empty() {
                    p.clone()
                } else {
                    h.resolve_link(target, &p)
                };
                let t = if resolved.is_empty() {
                    String::new()
                } else {
                    h.linked_block_text(&resolved, id)
                };
                if t.is_empty() {
                    None
                } else {
                    Some(brulion_qt::simplified(&t))
                }
            }));
        }
        let locale = self.calc_locale();
        let content = content.to_owned();
        let scope: RefCell<Option<Scope>> = RefCell::new(None);
        ctx.inline_calc = Some(Rc::new(move |expr: &str| {
            let mut slot = scope.borrow_mut();
            if slot.is_none() {
                *slot = Some(brulion_calc::page_scope(&content, Some(line), locale));
            }
            let r = brulion_calc::evaluate_inline(expr, slot.as_ref().unwrap(), locale);
            if r.has_value() {
                r.value
            } else if r.has_error() {
                INLINE_CALC_ERROR.to_owned()
            } else {
                String::new()
            }
        }));
        let host = self.host.clone();
        let p = path.to_owned();
        ctx.inline_query = Some(Rc::new(move |expr: &str| {
            Self::inline_query_of(&host, &p, expr)
        }));
        if let Some(h) = self.host.clone()
            && h.renders_macros()
        {
            let p = path.to_owned();
            ctx.macro_view = Some(Rc::new(move |m| h.macro_view(m, &p)));
        }
        self.record_reads(&mut ctx, path, false);
        ctx
    }

    /// Records what `read` gave into the innermost recording, when one is on.
    #[allow(clippy::too_many_arguments)]
    fn record(
        &self,
        kind: ReadKind,
        own: bool,
        path: &str,
        target: &str,
        id: &str,
        note: &str,
        value: String,
    ) {
        let mut stack = self.recording.borrow_mut();
        let Some(reads) = stack.last_mut() else {
            return;
        };
        let key = format!(
            "{}{}{}\n{}\n{}",
            kind as i32,
            if own { "o" } else { "f" },
            path,
            target,
            id
        );
        reads.insert(
            key,
            RenderRead {
                kind,
                own,
                from_path: path.to_owned(),
                target: target.to_owned(),
                id: id.to_owned(),
                note: note.to_owned(),
                value,
            },
        );
    }

    /// The callbacks of `ctx` (for text written on `path`; `own`: [`Self::render_context`]) also
    /// record what they read (`recordReads`).
    fn record_reads<'a>(&'a self, ctx: &mut RenderContext<'a>, path: &str, own: bool) {
        let path = path.to_owned();
        if let Some(inner) = ctx.page_icon.take() {
            let host = self.host.clone();
            let p = path.clone();
            ctx.page_icon = Some(Rc::new(move |target: &str| {
                let icon = inner(target);
                if !self.recording.borrow().is_empty()
                    && let Some(h) = &host
                {
                    let note = h.resolve_link(target, &p);
                    if !note.is_empty() {
                        self.record(
                            ReadKind::Icon,
                            own,
                            &p,
                            target,
                            "",
                            &note,
                            icon_value(&icon),
                        );
                    }
                }
                icon
            }));
        }
        if let Some(inner) = ctx.linked_block_text.take() {
            let p = path.clone();
            ctx.linked_block_text = Some(Rc::new(move |target: &str, id: &str| {
                let text = inner(target, id);
                self.record(
                    ReadKind::LinkedBlock,
                    own,
                    &p,
                    target,
                    id,
                    "",
                    text_value(&text),
                );
                text
            }));
        }
        if let Some(inner) = ctx.block_text.take() {
            let p = path.clone();
            ctx.block_text = Some(Rc::new(move |id: &str| {
                let text = inner(id);
                self.record(ReadKind::BlockText, own, &p, id, "", "", text_value(&text));
                text
            }));
        }
        if let Some(inner) = ctx.macro_view.take() {
            let p = path.clone();
            ctx.macro_view = Some(Rc::new(move |m: &brulion_markdown::MacroSpan| {
                let view = inner(m);
                let target = format!("{}/{}", m.extension, m.name);
                self.record(
                    ReadKind::Macro,
                    own,
                    &p,
                    &target,
                    &m.arguments,
                    "",
                    macro_value(&view),
                );
                view
            }));
        }
        if let Some(inner) = ctx.inline_query.take() {
            let p = path.clone();
            ctx.inline_query = Some(Rc::new(move |expr: &str| {
                let view = inner(expr);
                self.record(
                    ReadKind::InlineQuery,
                    own,
                    &p,
                    expr,
                    "",
                    "",
                    inline_query_value(&view),
                );
                view
            }));
        }
        if let Some(inner) = ctx.task_dependency.take() {
            let p = path;
            ctx.task_dependency = Some(Rc::new(move |id: &str| {
                let dep = inner(id);
                self.record(
                    ReadKind::TaskDependency,
                    own,
                    &p,
                    id,
                    "",
                    "",
                    dependency_value(&dep),
                );
                dep
            }));
        }
    }

    /// Some read of `reads` gives something else now (`readsChanged`); `notes`: the notes changed
    /// (an icon is asked again only when its note changed); `macros_only`: only the macros.
    fn reads_changed<'a>(
        &'a self,
        reads: &RenderReads,
        notes: &HashSet<String>,
        contexts: &mut HashMap<(bool, String), RenderContext<'a>>,
        macros_only: bool,
    ) -> bool {
        for read in reads.values() {
            if macros_only && read.kind != ReadKind::Macro {
                continue;
            }
            if read.kind == ReadKind::Icon && !notes.contains(&read.note) {
                continue;
            }
            let key = (
                read.own,
                if read.own {
                    String::new()
                } else {
                    read.from_path.clone()
                },
            );
            let ctx = contexts.entry(key).or_insert_with(|| {
                if read.own {
                    self.render_context(0)
                } else {
                    self.render_context_for(&read.from_path, "", 0)
                }
            });
            let now = match read.kind {
                ReadKind::Icon => icon_value(
                    &ctx.page_icon
                        .as_ref()
                        .map(|f| f(&read.target))
                        .unwrap_or_default(),
                ),
                ReadKind::LinkedBlock => text_value(
                    &ctx.linked_block_text
                        .as_ref()
                        .and_then(|f| f(&read.target, &read.id)),
                ),
                ReadKind::BlockText => {
                    text_value(&ctx.block_text.as_ref().and_then(|f| f(&read.target)))
                }
                ReadKind::TaskDependency => {
                    dependency_value(&ctx.task_dependency.as_ref().and_then(|f| f(&read.target)))
                }
                ReadKind::InlineQuery => {
                    inline_query_value(&ctx.inline_query.as_ref().and_then(|f| f(&read.target)))
                }
                ReadKind::Macro => {
                    let (extension, name) = read
                        .target
                        .split_once('/')
                        .unwrap_or((read.target.as_str(), ""));
                    let span = brulion_markdown::MacroSpan {
                        extension: extension.to_owned(),
                        name: name.to_owned(),
                        arguments: read.id.clone(),
                        ..brulion_markdown::MacroSpan::default()
                    };
                    ctx.macro_view
                        .as_ref()
                        .map(|f| macro_value(&f(&span)))
                        .unwrap_or_default()
                }
            };
            if now != read.value {
                return true;
            }
        }
        false
    }

    /// The URL a click at `position` (bytes) of `text` follows, read with `row`'s context.
    pub fn link_url_at(&self, row: usize, text: &str, position: usize) -> String {
        let Some(i) = self.doc_index_of_row(row) else {
            return String::new();
        };
        InlineRenderer::new(self.render_context(i)).link_url_at(text, position)
    }

    /// `renderBodyHtml`: the rich text of a body as the editor shows it unfocused.
    pub(crate) fn render_body_html(
        e: &BlockEntry,
        s: &BlockShape,
        renderer: &InlineRenderer<'_>,
    ) -> (String, usize) {
        let mut offset = 0;
        let html = match s.view {
            BlockView::Text => {
                if only_embeds(&e.body, true) {
                    String::new()
                } else if e.kind == BlockKind::Paragraph {
                    renderer.render_block(&e.body, BlockKind::Paragraph)
                } else {
                    renderer.render(&e.body)
                }
            }
            BlockView::Heading => {
                if e.kind == BlockKind::Heading {
                    renderer.render_block(&e.body, BlockKind::Heading)
                } else {
                    let rest = &e.body[s.edit_offset.min(e.body.len())..];
                    offset = s.edit_offset;
                    match rest.find('\n') {
                        None => renderer.render_block(rest, BlockKind::Heading),
                        Some(nl) => {
                            let mut html = renderer.render_block(&rest[..nl], BlockKind::Heading);
                            html.push_str("<br/>");
                            html.push_str(&shift_range_links(
                                &renderer.render_block(&rest[nl + 1..], BlockKind::Paragraph),
                                utf16::len(&rest[..nl + 1]),
                            ));
                            html
                        }
                    }
                }
            }
            BlockView::Quote => renderer.render_block(&e.body, BlockKind::Quote),
            BlockView::Callout => renderer.render_block(&e.body, BlockKind::Callout),
            BlockView::Html => InlineRenderer::escape(&e.body),
            BlockView::Math => brulion_markdown::render_math(&s.edit_text, true),
            _ => String::new(),
        };
        (html, offset)
    }

    /// `renderBodyTraced`: [`Self::render_body_html`] with the source anchors (positions in the
    /// body).
    pub(crate) fn render_body_traced(
        e: &BlockEntry,
        s: &BlockShape,
        renderer: &InlineRenderer<'_>,
    ) -> TracedHtml {
        let mut traced = TracedHtml::default();
        match s.view {
            BlockView::Text => {
                if !only_embeds(&e.body, true) {
                    traced = if e.kind == BlockKind::Paragraph {
                        renderer.render_block_traced(&e.body, BlockKind::Paragraph)
                    } else {
                        renderer.render_traced(&e.body)
                    };
                }
            }
            BlockView::Heading => {
                if e.kind == BlockKind::Heading {
                    traced = renderer.render_block_traced(&e.body, BlockKind::Heading);
                } else {
                    let rest = &e.body[s.edit_offset.min(e.body.len())..];
                    let offset = s.edit_offset;
                    match rest.find('\n') {
                        None => traced.append(
                            &renderer.render_block_traced(rest, BlockKind::Heading),
                            offset,
                        ),
                        Some(nl) => {
                            traced.append(
                                &renderer.render_block_traced(&rest[..nl], BlockKind::Heading),
                                offset,
                            );
                            let mut more =
                                renderer.render_block_traced(&rest[nl + 1..], BlockKind::Paragraph);
                            more.html = shift_range_links(&more.html, utf16::len(&rest[..nl + 1]));
                            traced.append_markup("<br/>");
                            traced.append(&more, offset + nl + 1);
                        }
                    }
                }
            }
            BlockView::Quote => traced = renderer.render_block_traced(&e.body, BlockKind::Quote),
            BlockView::Callout => {
                traced = renderer.render_block_traced(&e.body, BlockKind::Callout)
            }
            BlockView::Html => traced = renderer.render_block_traced(&e.body, BlockKind::Html),
            BlockView::Math => traced.html = brulion_markdown::render_math(&s.edit_text, true),
            _ => {}
        }
        traced
    }

    fn task_chips(&self, i: usize) -> (SubtaskProgress, String) {
        let e = self.doc.at(i);
        let progress = self.subtask_progress_at(i);
        let book = brulion_markdown::read_logbook_in(&e.body, &self.time_zone);
        let running = book.running().map(|c| c.start);
        let chips = brulion_markdown::task_chips_html(
            progress.done as i64,
            progress.total as i64,
            brulion_markdown::clocked_seconds(&book.clocks, &self.time_zone),
            running,
            &self.palette,
            self.locale,
        );
        (progress, chips)
    }

    fn render_html(&self, i: usize) -> String {
        let e = self.doc.at(i);
        if let Some(h) = self
            .state
            .borrow()
            .get(&e.uid)
            .and_then(|st| st.html.clone())
        {
            return h;
        }
        let s = shape_of(e);
        self.recording.borrow_mut().push(RenderReads::new());
        let renderer = InlineRenderer::new(self.render_context(i));
        let (mut html, offset) = Self::render_body_html(e, &s, &renderer);
        drop(renderer);
        let reads = self.recording.borrow_mut().pop().unwrap_or_default();
        let mut progress = None;
        if e.task_status.is_some() {
            let (p, chips) = self.task_chips(i);
            progress = Some(p);
            if !chips.is_empty() {
                html.push(' ');
                html.push_str(&chips);
            }
        }
        let refs = has_block_ref(&e.body);
        let calc = has_inline_calc(&e.body);
        self.with_state(e.uid, |st| {
            if let Some(p) = progress {
                st.html_progress = p;
            }
            st.html = Some(html.clone());
            st.html_reads = reads;
            st.render_offset = offset;
            st.depends_on_refs = refs;
            st.depends_on_calc = calc;
            st.html_calc_epoch = self.calc_epoch;
        });
        if calc {
            self.has_calc_consumers.set(true);
        }
        if refs || calc {
            self.dependents.borrow_mut().insert(e.uid);
        }
        html
    }

    /// The `renderedText` role: the html with its source map.
    pub fn rendered_text_at(&self, row: usize) -> RenderedText {
        let Some(i) = self.doc_index_of_row(row) else {
            return RenderedText::default();
        };
        let html = self.render_html(i);
        let e = self.doc.at(i);
        let s = shape_of(e);
        let renderer = InlineRenderer::new(self.render_context(i));
        let mut traced = Self::render_body_traced(e, &s, &renderer);
        if e.task_status.is_some() {
            let (_, chips) = self.task_chips(i);
            if !chips.is_empty() {
                traced.append_markup(&format!(" {chips}"));
            }
        }
        debug_assert_eq!(traced.html, html);
        brulion_markdown::rendered_text_from_html(&html, &traced.anchors)
    }

    /// The subtask progress of the list item at `i` (its descendants' tasks).
    fn subtask_progress_at(&self, i: usize) -> SubtaskProgress {
        let mut out = SubtaskProgress::default();
        let depth = self.doc.at(i).depth;
        if self.doc.at(i).kind != BlockKind::ListItem {
            return out;
        }
        for k in i + 1..self.doc.count() {
            let c = self.doc.at(k);
            if c.kind != BlockKind::ListItem || c.depth <= depth {
                break;
            }
            let Some(status) = c.task_status else {
                continue;
            };
            if status == TaskStatus::Done {
                out.done += 1;
            }
            if status != TaskStatus::Cancelled {
                out.total += 1;
            }
        }
        out
    }

    /// The `html` role of `row`.
    pub fn html_at(&self, row: usize) -> String {
        self.doc_index_of_row(row)
            .map(|i| self.render_html(i))
            .unwrap_or_default()
    }

    // --- Embeds and properties -----------------------------------------------------------------

    fn ensure_embeds(&self, row: usize) -> (Vec<ValueMap>, bool) {
        let Some(i) = self.doc_index_of_row(row) else {
            return (Vec::new(), false);
        };
        let uid = self.rows[row];
        if let Some(e) = self
            .state
            .borrow()
            .get(&uid)
            .and_then(|st| st.embeds.clone())
        {
            return e;
        }
        let computed = self.compute_embeds(row, i);
        self.with_state(uid, |st| st.embeds = Some(computed.clone()));
        computed
    }

    fn compute_embeds(&self, row: usize, i: usize) -> (Vec<ValueMap>, bool) {
        let e = self.doc.at(i);
        let view = self.cached_shape(row).view;
        if !blocktext::shows_embeds(view) {
            return (Vec::new(), false);
        }
        let only = view == BlockView::Text
            && (e.body.contains("![") || e.body.contains("!(("))
            && only_embeds(&e.body, true);
        let mut embeds = blocktext::embeds_of(&e.body);
        let mut page_drawings = HashSet::new();
        if self.host.is_some() && e.body.contains("![[") {
            for t in blocktext::transclusions_of(&e.body) {
                if !self.drawing_page_of(&t).is_empty() {
                    page_drawings.insert(embeds.len());
                    embeds.push(Embed {
                        target: t.target.clone(),
                        alt: t.display.clone(),
                        image: false,
                        web: false,
                        fragment: String::new(),
                    });
                }
            }
        }
        if embeds.is_empty() {
            return (Vec::new(), only);
        }
        let mut attachments = "assets".to_owned();
        if let Some(h) = &self.host {
            let folder = map_str(&h.vault_config(), "attachmentsFolder");
            if !folder.is_empty() {
                attachments = folder;
            }
        }
        let mut out = Vec::with_capacity(embeds.len());
        for (k, em) in embeds.iter().enumerate() {
            if em.web {
                out.push(self.web_embed(em));
                continue;
            }
            let mut url = String::new();
            let mut size: Option<(u32, u32)> = None;
            let mut decodable = em.image;
            let mut path = String::new();
            let mut drawing = false;
            if let Some(h) = &self.host {
                path = h.resolve_link(&em.target, &self.path);
                let found = !path.is_empty();
                if path.is_empty() {
                    let decoded = brulion_qurl::from_percent_encoding(&em.target);
                    path = if decoded.contains('/') {
                        brulion_util::paths::normalize(&decoded)
                    } else {
                        brulion_util::paths::join(&attachments, &decoded)
                    };
                }
                if brulion_util::paths::is_pdf_path(&path) && !em.image {
                    out.push(self.pdf_embed(em, &path));
                    continue;
                }
                if found && path.to_lowercase().ends_with(".base") && !em.image {
                    let mut m = ValueMap::new();
                    m.insert("target".into(), Value::String(em.target.clone()));
                    m.insert("alt".into(), Value::String(em.alt.clone()));
                    m.insert("image".into(), Value::Bool(false));
                    m.insert("base".into(), Value::Bool(true));
                    m.insert("view".into(), Value::String(em.fragment.clone()));
                    m.insert(
                        "name".into(),
                        Value::String(brulion_util::paths::basename(&path).to_owned()),
                    );
                    m.insert("path".into(), Value::String(path.clone()));
                    m.insert("drawing".into(), Value::Bool(false));
                    out.push(m);
                    continue;
                }
                if brulion_util::paths::is_media_path(&path) && !em.image {
                    out.push(Self::media_embed(em, &path));
                    continue;
                }
                drawing = (em.image
                    || blocktext::is_drawing_target(&em.target)
                    || page_drawings.contains(&k))
                    && h.is_drawing(&path);
                if !drawing || path.to_lowercase().ends_with(".svg") {
                    url = h.asset_url(&path);
                    if em.image {
                        decodable = h.can_decode_picture(&path);
                        if decodable {
                            size = h.asset_pixel_size(&path);
                        }
                    }
                }
            }
            let mut dark_url = String::new();
            if drawing {
                let h = self.host.as_ref().unwrap();
                url = h.drawing_url(&path, false);
                dark_url = h.drawing_url(&path, true);
                decodable = true;
                if !path.to_lowercase().ends_with(".svg") {
                    size = h.drawing_size(&path);
                }
            }
            let (w, hgt) = size.unwrap_or((0, 0));
            let mut m = ValueMap::new();
            m.insert("target".into(), Value::String(em.target.clone()));
            m.insert("alt".into(), Value::String(em.alt.clone()));
            m.insert("image".into(), Value::Bool(em.image || drawing));
            m.insert("decodable".into(), Value::Bool(decodable));
            m.insert(
                "format".into(),
                Value::String(if em.image {
                    crate::picture::picture_format_name(&em.target)
                } else {
                    String::new()
                }),
            );
            m.insert("url".into(), Value::String(url));
            m.insert(
                "name".into(),
                Value::String(brulion_util::paths::basename(&em.target).to_owned()),
            );
            m.insert("path".into(), Value::String(path));
            m.insert("drawing".into(), Value::Bool(drawing));
            m.insert("darkUrl".into(), Value::String(dark_url));
            m.insert("width".into(), Value::Int(i64::from(w)));
            m.insert("height".into(), Value::Int(i64::from(hgt)));
            out.push(m);
        }
        (out, only)
    }

    fn media_embed(em: &Embed, path: &str) -> ValueMap {
        let at = brulion_media::parse_time_fragment(&em.fragment);
        let mut m = ValueMap::new();
        m.insert("target".into(), Value::String(em.target.clone()));
        m.insert("alt".into(), Value::String(em.alt.clone()));
        m.insert("image".into(), Value::Bool(false));
        m.insert("media".into(), Value::Bool(true));
        m.insert(
            "kind".into(),
            Value::String(
                if brulion_util::paths::is_video_path(path) {
                    "video"
                } else {
                    "audio"
                }
                .into(),
            ),
        );
        m.insert(
            "start".into(),
            Value::Double(at.start_ms.map_or(-1.0, |v| v as f64)),
        );
        m.insert(
            "end".into(),
            Value::Double(at.end_ms.map_or(-1.0, |v| v as f64)),
        );
        let name_of = if path.is_empty() {
            em.target.as_str()
        } else {
            path
        };
        m.insert(
            "name".into(),
            Value::String(brulion_util::paths::basename(name_of).to_owned()),
        );
        m.insert("path".into(), Value::String(path.to_owned()));
        m.insert("drawing".into(), Value::Bool(false));
        m
    }

    fn pdf_embed(&self, em: &Embed, path: &str) -> ValueMap {
        let h = self.host.as_ref().unwrap();
        let asked = brulion_markdown::pdf_fragment_page(&em.fragment);
        let page = asked.max(1) as u32;
        let thumb = h.pdf_thumbnail(path, page);
        let state = if thumb.state.is_empty() {
            "unsupported".to_owned()
        } else {
            thumb.state.clone()
        };
        let mut m = ValueMap::new();
        m.insert("target".into(), Value::String(em.target.clone()));
        m.insert("alt".into(), Value::String(em.alt.clone()));
        m.insert("image".into(), Value::Bool(false));
        m.insert("pdf".into(), Value::Bool(true));
        m.insert("page".into(), Value::Int(i64::from(page)));
        m.insert("viewable".into(), Value::Bool(h.pdf_viewable()));
        m.insert(
            "url".into(),
            Value::String(if state == "ready" {
                thumb.url.clone()
            } else {
                String::new()
            }),
        );
        m.insert("state".into(), Value::String(state));
        m.insert("width".into(), Value::Int(i64::from(thumb.width)));
        m.insert("height".into(), Value::Int(i64::from(thumb.height)));
        m.insert("pages".into(), Value::Int(i64::from(thumb.pages)));
        m.insert("pageWidth".into(), Value::Double(thumb.page_width));
        m.insert("pageHeight".into(), Value::Double(thumb.page_height));
        m.insert("error".into(), Value::String(thumb.error));
        m.insert("locked".into(), Value::Bool(thumb.locked));
        let name_of = if path.is_empty() {
            em.target.as_str()
        } else {
            path
        };
        m.insert(
            "name".into(),
            Value::String(brulion_util::paths::basename(name_of).to_owned()),
        );
        m.insert("path".into(), Value::String(path.to_owned()));
        m.insert("drawing".into(), Value::Bool(false));
        m
    }

    fn web_embed(&self, em: &Embed) -> ValueMap {
        let picture = match &self.host {
            Some(h) => h.web_picture(&em.target),
            None => crate::host::WebPicture {
                state: "ask".into(),
                ..Default::default()
            },
        };
        let state = if picture.state.is_empty() {
            "ask".to_owned()
        } else {
            picture.state.clone()
        };
        let url = if state == "ready" {
            picture.url.clone()
        } else {
            String::new()
        };
        let web = brulion_webpicture::web_url(&em.target);
        let (mut w, mut h) = (picture.width.unwrap_or(0), picture.height.unwrap_or(0));
        let format = picture.format.clone();
        let format_file = format!("picture.{format}");
        let decodable = url.is_empty()
            || (!format.is_empty()
                && self
                    .host
                    .as_ref()
                    .is_none_or(|h| h.can_decode_format(&format_file)));
        if w == 0 || h == 0 {
            w = 0;
            h = 0;
        }
        let mut m = ValueMap::new();
        m.insert("target".into(), Value::String(em.target.clone()));
        m.insert("alt".into(), Value::String(em.alt.clone()));
        m.insert("image".into(), Value::Bool(true));
        m.insert("web".into(), Value::Bool(true));
        m.insert("state".into(), Value::String(state));
        m.insert("error".into(), Value::String(picture.error.clone()));
        m.insert(
            "host".into(),
            Value::String(web.as_ref().map(|u| u.host()).unwrap_or_default()),
        );
        m.insert("decodable".into(), Value::Bool(decodable));
        m.insert(
            "format".into(),
            Value::String(if url.is_empty() {
                String::new()
            } else {
                crate::picture::picture_format_name(&format_file)
            }),
        );
        m.insert("url".into(), Value::String(url));
        m.insert(
            "name".into(),
            Value::String(
                web.as_ref()
                    .map(brulion_webpicture::display_name)
                    .unwrap_or_default(),
            ),
        );
        m.insert("width".into(), Value::Int(i64::from(w)));
        m.insert("height".into(), Value::Int(i64::from(h)));
        m
    }

    fn drawing_page_of(&self, t: &blocktext::Transclusion) -> String {
        let Some(h) = &self.host else {
            return String::new();
        };
        if t.kind != blocktext::TransclusionKind::Page || t.block_ref || t.target.is_empty() {
            return String::new();
        }
        let path = h.resolve_link(&t.target, &self.path);
        if !path.is_empty()
            && path != self.path
            && brulion_util::paths::is_markdown(&path)
            && h.is_drawing(&path)
        {
            path
        } else {
            String::new()
        }
    }

    /// The `embeds` role of `row`.
    pub fn embeds_at(&self, row: usize) -> Vec<ValueMap> {
        self.ensure_embeds(row).0
    }

    /// The `onlyEmbeds` role of `row`.
    pub fn only_embeds_at(&self, row: usize) -> bool {
        self.ensure_embeds(row).1
    }

    fn invalidate_embeds(&mut self, shows: impl Fn(&ValueMap) -> bool) {
        let mut rows = Vec::new();
        {
            let mut map = self.state.borrow_mut();
            for (row, uid) in self.rows.iter().enumerate() {
                if let Some(st) = map.get_mut(uid)
                    && st
                        .embeds
                        .as_ref()
                        .is_some_and(|(e, _)| e.iter().any(&shows))
                {
                    st.embeds = None;
                    rows.push(row);
                }
            }
        }
        self.emit_rows_changed(&rows, Roles::of(&[Role::Embeds]));
    }

    /// The attachment at `path` changed: the embeds showing it are computed again.
    pub fn attachment_changed(&mut self, path: &str) {
        self.invalidate_embeds(|e| map_str(e, "path") == path);
    }

    /// The thumbnail of the PDF at `path` changed.
    pub fn pdf_thumbnail_changed(&mut self, path: &str) {
        self.attachment_changed(path);
    }

    /// The host's picture from the internet at `url` changed state ("" — all of them).
    pub fn web_picture_changed(&mut self, url: &str) {
        self.invalidate_embeds(|e| {
            matches!(e.get("web"), Some(Value::Bool(true)))
                && (url.is_empty() || map_str(e, "target") == url)
        });
    }

    fn ensure_properties(
        &self,
        row: usize,
    ) -> (
        Vec<PropertyRow>,
        Option<blocktext::FrontmatterPropertiesInfo>,
    ) {
        let Some(i) = self.doc_index_of_row(row) else {
            return (Vec::new(), None);
        };
        let uid = self.rows[row];
        if let Some(p) = self
            .state
            .borrow()
            .get(&uid)
            .and_then(|st| st.properties.clone())
        {
            return p;
        }
        let e = self.doc.at(i);
        let computed = if self.cached_shape(row).view != BlockView::Frontmatter {
            (Vec::new(), None)
        } else {
            let info = blocktext::frontmatter_properties_info(&e.body);
            self.recording.borrow_mut().push(RenderReads::new());
            let renderer: RefCell<Option<InlineRenderer<'_>>> = RefCell::new(None);
            let render = |text: &str| -> String {
                if text.trim().is_empty() {
                    return String::new();
                }
                let mut r = renderer.borrow_mut();
                if r.is_none() {
                    let mut ctx = self.render_context(i);
                    ctx.hide_transclusions = false;
                    ctx.date_links = false;
                    ctx.day_links = false;
                    *r = Some(InlineRenderer::new(ctx));
                }
                r.as_ref().unwrap().render_block(text, BlockKind::Paragraph)
            };
            let rows = blocktext::frontmatter_properties(&e.body)
                .into_iter()
                .map(|p| {
                    let html = if p.kind == "text" {
                        render(&p.value)
                    } else {
                        InlineRenderer::escape(&p.value)
                    };
                    let items_html = if p.kind == "list" {
                        p.items.iter().map(|it| render(it)).collect()
                    } else {
                        Vec::new()
                    };
                    PropertyRow {
                        property: p,
                        html,
                        items_html,
                    }
                })
                .collect();
            drop(renderer);
            let reads = self.recording.borrow_mut().pop().unwrap_or_default();
            self.with_state(uid, |st| st.property_reads = reads);
            (rows, info)
        };
        self.with_state(uid, |st| st.properties = Some(computed.clone()));
        computed
    }

    /// The `properties` role of `row`.
    pub fn properties_at(&self, row: usize) -> Vec<PropertyRow> {
        self.ensure_properties(row).0
    }

    /// The `propertiesInfo` role of `row` (`None`: no frontmatter).
    pub fn properties_info_at(&self, row: usize) -> Option<blocktext::FrontmatterPropertiesInfo> {
        self.ensure_properties(row).1
    }

    /// The `query` role of `row` (`None`: no query view).
    pub fn query_at(&self, row: usize) -> Option<QueryInfo> {
        let shape = self.cached_shape(row);
        if shape.view != BlockView::Query {
            return None;
        }
        if shape.lang == "dataview" {
            let calendar = self
                .host
                .as_ref()
                .is_some_and(|h| h.is_calendar_query(&shape.edit_text));
            return Some(QueryInfo {
                view: if calendar {
                    "dataview".into()
                } else {
                    String::new()
                },
                ..QueryInfo::default()
            });
        }
        if shape.lang == "base" {
            return Some(QueryInfo {
                view: "base".into(),
                ..QueryInfo::default()
            });
        }
        let host = self.host.clone();
        Some(blocktext::query_info(&shape.edit_text, |s| {
            host.as_ref().is_some_and(|h| h.query_has_view(s))
        }))
    }

    /// The `calcResults` role of `row`.
    pub fn calc_results_at(&self, row: usize) -> Vec<CalcResult> {
        self.rows
            .get(row)
            .map(|uid| self.with_state(*uid, |st| st.calc_results.clone()))
            .unwrap_or_default()
    }

    /// The `tableData` role of `row` (`None`: no table).
    pub fn table_data_at(&self, row: usize) -> Option<TableData> {
        self.rows
            .get(row)
            .and_then(|uid| self.with_state(*uid, |st| st.table_data.clone()))
    }

    /// The style of blocks by tag that draws `e`.
    fn tag_style_of(&self, e: &BlockEntry) -> TagStyle {
        match &self.host {
            Some(h) => {
                brulion_markdown::tag_style_of(e.kind, &e.body, &h.tag_styles()).unwrap_or_default()
            }
            None => TagStyle::default(),
        }
    }

    // --- Row data -----------------------------------------------------------------------------

    /// Every role of `row`; `None` for an invalid row.
    pub fn row(&self, row: usize) -> Option<RowData> {
        let i = self.doc_index_of_row(row)?;
        let e = self.doc.at(i);
        let shape = self.cached_shape(row);
        let (
            display_depth,
            has_children,
            collapsed,
            visible,
            editing,
            selected,
            zoom_root,
            prev_kind,
            edge,
            nmo,
        ) = self.with_state(e.uid, |st| {
            (
                st.display_depth,
                st.has_children,
                st.collapsed,
                st.visible,
                st.editing,
                st.selected,
                st.zoom_root,
                st.prev_kind,
                st.selection_edge,
                st.note_mode_only,
            )
        });
        let (embeds, only) = self.ensure_embeds(row);
        let (properties, properties_info) = self.ensure_properties(row);
        let style = self.tag_style_of(e);
        let tint_mode = if style.tint.is_empty() {
            0
        } else {
            u8::from(style.fill) | (u8::from(style.bar) << 1)
        };
        Some(RowData {
            raw: self.doc.block_source(i).to_owned(),
            body: e.body.clone(),
            edit_text: shape.edit_text.clone(),
            edit_offset: shape.edit_offset,
            html: self.render_html(i),
            depth: display_depth,
            doc_depth: e.depth,
            kind: kind_name(e.kind),
            view: view_name(shape.view),
            heading_level: shape.heading_level,
            lang: shape.lang.clone(),
            has_children,
            collapsed,
            hidden_count: self.with_state(e.uid, |st| st.hidden_count),
            visible,
            task_status: task_status_name(shape.task),
            task_dated: shape.task.is_some() && blocktext::has_filing_date(&e.body),
            block_id: e.block_id.clone(),
            is_editing: editing,
            is_selected: selected,
            is_zoom_root: zoom_root,
            calc_results: self.calc_results_at(row),
            table_data: self.table_data_at(row),
            chart_data: ValueMap::new(),
            embeds,
            only_embeds: only,
            properties,
            properties_info,
            query: self.query_at(row),
            callout_type: shape.callout_type.clone(),
            callout_folded: shape.callout_folded,
            line: e.line,
            uid: e.uid,
            plain_text: plain_text_of(e, 80),
            transclusions: self.ensure_transclusions(row),
            list_marker: if e.kind == BlockKind::ListItem {
                e.prefix.trim().to_owned()
            } else {
                String::new()
            },
            prev_kind,
            note_mode_only: nmo,
            selection_edge: edge,
            tag_tint: style.tint.clone(),
            tag_tint_mode: tint_mode,
            margin_ticks: crate::blockmargin::margin_ticks_of(
                e,
                &shape,
                self.today,
                self.locale,
                self.translate,
            ),
        })
    }

    /// The file line where `row`'s block starts.
    pub fn line_at(&self, row: usize) -> Option<usize> {
        self.doc_index_of_row(row).map(|i| self.doc.at(i).line)
    }

    pub fn view_at(&self, row: usize) -> &'static str {
        if self.doc_index_of_row(row).is_none() {
            ""
        } else {
            view_name(self.cached_shape(row).view)
        }
    }

    pub fn kind_at(&self, row: usize) -> &'static str {
        self.doc_index_of_row(row)
            .map_or("", |i| kind_name(self.doc.at(i).kind))
    }

    pub fn task_status_at(&self, row: usize) -> &'static str {
        if self.doc_index_of_row(row).is_none() {
            ""
        } else {
            task_status_name(self.cached_shape(row).task)
        }
    }

    // --- View state -------------------------------------------------------------------------

    pub fn zoom_uid(&self) -> Uid {
        self.zoom_uid
    }

    pub fn set_zoom_uid(&mut self, uid: Uid) {
        if self.zoom_uid == uid {
            return;
        }
        self.zoom_uid = uid;
        self.refresh(false);
    }

    pub fn is_collapsed(&self, row: usize) -> bool {
        self.rows
            .get(row)
            .is_some_and(|uid| self.state.borrow().get(uid).is_some_and(|s| s.collapsed))
    }

    pub fn set_collapsed(&mut self, row: usize, collapsed: bool) {
        let uid = self.uid_at(row);
        if uid == 0 {
            return;
        }
        if collapsed {
            self.collapsed.insert(uid);
        } else {
            self.collapsed.remove(&uid);
        }
        self.refresh(false);
    }

    pub fn collapsed_uids(&self) -> &HashSet<Uid> {
        &self.collapsed
    }

    pub fn set_collapsed_uids(&mut self, uids: HashSet<Uid>) {
        self.collapsed = uids;
        self.refresh(false);
    }

    pub fn folding_enabled(&self) -> bool {
        self.folding_enabled
    }

    pub fn set_folding_enabled(&mut self, enabled: bool) {
        if self.folding_enabled == enabled {
            return;
        }
        self.folding_enabled = enabled;
        self.refresh(false);
    }

    pub fn set_editing_uid(&mut self, uid: Uid) {
        if self.editing_uid == uid {
            return;
        }
        self.editing_uid = uid;
        self.refresh(false);
    }

    pub fn set_selected_uids(&mut self, uids: HashSet<Uid>) {
        if self.selected_uids == uids {
            return;
        }
        self.selected_uids = uids;
        self.refresh(false);
    }

    pub fn selected_uids(&self) -> &HashSet<Uid> {
        &self.selected_uids
    }

    pub fn is_row_selected(&self, row: usize) -> bool {
        self.rows
            .get(row)
            .is_some_and(|uid| self.state.borrow().get(uid).is_some_and(|s| s.selected))
    }

    pub fn is_row_visible(&self, row: usize) -> bool {
        self.rows
            .get(row)
            .is_some_and(|uid| self.state.borrow().get(uid).is_some_and(|s| s.visible))
    }

    /// Next visible row after `row` (`row` may be -1).
    pub fn next_visible_row(&self, row: isize) -> Option<usize> {
        ((row + 1).max(0) as usize..self.rows.len()).find(|&r| self.is_row_visible(r))
    }

    /// Previous visible row before `row`.
    pub fn previous_visible_row(&self, row: usize) -> Option<usize> {
        (0..row.min(self.rows.len()))
            .rev()
            .find(|&r| self.is_row_visible(r))
    }

    pub fn first_visible_row(&self) -> Option<usize> {
        self.next_visible_row(-1)
    }

    pub fn last_visible_row(&self) -> Option<usize> {
        self.previous_visible_row(self.rows.len())
    }

    // --- Rendering context ------------------------------------------------------------------------

    pub fn set_host(&mut self, host: Option<Rc<dyn EditorHost>>) {
        self.host = host;
        self.invalidate_rendering();
    }

    pub fn host(&self) -> Option<&Rc<dyn EditorHost>> {
        self.host.as_ref()
    }

    pub fn set_path(&mut self, path: &str) {
        self.path = path.to_owned();
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn set_palette(&mut self, palette: Palette) {
        self.palette = palette;
        self.invalidate_rendering();
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    pub fn set_locale(&mut self, locale: UiLocale) {
        if self.locale == locale {
            return;
        }
        self.locale = locale;
        self.calc_content_changed();
        for st in self.state.borrow_mut().values_mut() {
            st.calc_results.clear();
            st.table_data = None;
        }
        self.invalidate_rendering();
        self.refresh(true);
    }

    pub fn locale(&self) -> UiLocale {
        self.locale
    }

    pub fn set_today(&mut self, today: Option<Date>) {
        if self.today == today {
            return;
        }
        self.today = today;
        self.invalidate_rendering();
    }

    pub fn today(&self) -> Option<Date> {
        self.today
    }

    /// The time zone running task clocks are measured in (the C++: the system's).
    pub fn set_time_zone(&mut self, zone: TimeZone) {
        self.time_zone = zone;
        self.invalidate_rendering();
    }

    /// Everything rendered may look different: every row renders again.
    pub fn invalidate_rendering(&mut self) {
        *self.config.borrow_mut() = None;
        self.sync_index_version();
        for st in self.state.borrow_mut().values_mut() {
            st.html = None;
            st.embeds = None;
            st.transclusions = None;
            st.properties = None;
            st.cell_html.clear();
            st.table_reads.clear();
        }
        let mut table_rows = Vec::new();
        for row in 0..self.rows.len() {
            let Some(i) = self.doc_index_of_row(row) else {
                continue;
            };
            if self.cached_shape(row).view == BlockView::Table && self.update_table(i) {
                table_rows.push(row);
            }
        }
        if !self.rows.is_empty() {
            let last = self.rows.len() - 1;
            self.emit(ModelEvent::Changed {
                first: 0,
                last,
                roles: RENDERING_ROLES,
            });
        }
        self.emit_rows_changed(&table_rows, Roles::of(&[Role::TableData]));
    }

    /// Follow the host's index from its current version on.
    fn sync_index_version(&mut self) {
        match self.host.as_ref().and_then(|h| h.index_state()) {
            Some((serial, version)) => {
                self.index_serial = serial;
                self.index_version = version;
            }
            None => {
                self.index_serial = 0;
                self.index_version = -1;
            }
        }
    }

    /// The host's index changed (docs/UI.md "What an index change renders again"): only what read
    /// a changed note renders again; a change of names, a log that does not reach back, another
    /// index or vault configuration: [`Self::invalidate_rendering`].
    pub fn follow_index(&mut self) {
        let state = self.host.as_ref().and_then(|h| h.index_state());
        let config_changed = match (&*self.config.borrow(), &self.host) {
            (Some((_, source)), Some(h)) => &h.vault_config() != source,
            _ => false,
        };
        let Some((serial, version)) = state else {
            self.invalidate_rendering();
            return;
        };
        if serial != self.index_serial || config_changed {
            self.invalidate_rendering();
            return;
        }
        if version == self.index_version {
            return;
        }
        let changes = self
            .host
            .as_ref()
            .unwrap()
            .index_changes_since(self.index_version);
        if !changes.complete || changes.names {
            self.invalidate_rendering();
            return;
        }
        self.index_version = version;
        if changes.notes.is_empty() {
            return;
        }
        let notes: HashSet<String> = changes.notes.into_iter().collect();
        let mut html_rows = Vec::new();
        let mut embed_rows = Vec::new();
        let mut transclusion_rows = Vec::new();
        let mut property_rows = Vec::new();
        let mut table_rows = Vec::new();
        {
            let mut contexts: HashMap<(bool, String), RenderContext<'_>> = HashMap::new();
            for row in 0..self.rows.len() {
                let uid = self.rows[row];
                let Some(i) = self.doc_index_of_row(row) else {
                    continue;
                };
                if !self.state.borrow().contains_key(&uid) {
                    continue;
                }
                let (html_reads, embeds, transclusions, property_reads, table_reads) = {
                    let map = self.state.borrow();
                    let st = &map[&uid];
                    (
                        st.html.as_ref().map(|_| st.html_reads.clone()),
                        st.embeds.clone(),
                        st.transclusions.as_ref().map(|t| {
                            (
                                t.clone(),
                                st.transclusion_reads.clone(),
                                st.transclusion_sources.clone(),
                                st.transclusion_blocks.clone(),
                            )
                        }),
                        st.properties.as_ref().map(|_| st.property_reads.clone()),
                        st.table_reads.clone(),
                    )
                };
                if let Some(reads) = html_reads
                    && self.reads_changed(&reads, &notes, &mut contexts, false)
                {
                    let before = self
                        .with_state(uid, |st| st.html.take())
                        .unwrap_or_default();
                    if self.render_html(i) != before {
                        html_rows.push(row);
                    }
                }
                // A drawing of a note (`![[Plan]]`, an Obsidian Excalidraw plugin file) changed —
                // or a transcluded note became one (its transclusion goes, a drawing embed comes
                // instead).
                let sources_changed = transclusions
                    .as_ref()
                    .is_some_and(|t| t.2.iter().any(|s| notes.contains(s)));
                if let Some(before) = embeds
                    && (before.0.iter().any(|e| notes.contains(&map_str(e, "path")))
                        || sources_changed)
                {
                    self.with_state(uid, |st| st.embeds = None);
                    if self.ensure_embeds(row) != before {
                        embed_rows.push(row);
                    }
                }
                if let Some((before, reads, _, blocks)) = transclusions
                    && (sources_changed
                        || self.reads_changed(&reads, &notes, &mut contexts, false)
                        || self.found_blocks_changed(&blocks))
                {
                    self.with_state(uid, |st| st.transclusions = None);
                    if self.ensure_transclusions(row) != before {
                        transclusion_rows.push(row);
                    }
                }
                if let Some(reads) = property_reads
                    && self.reads_changed(&reads, &notes, &mut contexts, false)
                {
                    let before = self
                        .with_state(uid, |st| st.properties.take())
                        .unwrap_or_default();
                    if self.ensure_properties(row).0 != before.0 {
                        property_rows.push(row);
                    }
                }
                if !table_reads.is_empty()
                    && self.reads_changed(&table_reads, &notes, &mut contexts, false)
                {
                    self.with_state(uid, |st| {
                        st.cell_html.clear();
                        st.table_reads.clear();
                    });
                    if self.cached_shape(row).view == BlockView::Table && self.update_table(i) {
                        table_rows.push(row);
                    }
                }
            }
        }
        self.emit_rows_changed(&html_rows, Roles::of(&[Role::Html, Role::RenderedText]));
        self.emit_rows_changed(&embed_rows, Roles::of(&[Role::Embeds, Role::OnlyEmbeds]));
        self.emit_rows_changed(&transclusion_rows, Roles::of(&[Role::Transclusions]));
        self.emit_rows_changed(&property_rows, Roles::of(&[Role::Properties]));
        self.emit_rows_changed(&table_rows, Roles::of(&[Role::TableData]));
    }

    /// What macros show changed: the rows whose rendering showed a macro ask the host again and
    /// render again when it shows something else.
    pub fn follow_macros(&mut self) {
        let mut rows = Vec::new();
        let mut transclusion_rows = Vec::new();
        {
            let mut contexts: HashMap<(bool, String), RenderContext<'_>> = HashMap::new();
            for row in 0..self.rows.len() {
                let uid = self.rows[row];
                let Some(i) = self.doc_index_of_row(row) else {
                    continue;
                };
                let (reads, transclusions) = {
                    let map = self.state.borrow();
                    match map.get(&uid) {
                        Some(st) => (
                            st.html.as_ref().map(|_| st.html_reads.clone()),
                            st.transclusions
                                .as_ref()
                                .map(|t| (t.clone(), st.transclusion_reads.clone())),
                        ),
                        None => continue,
                    }
                };
                let shows_macro =
                    |reads: &RenderReads| reads.values().any(|r| r.kind == ReadKind::Macro);
                if let Some(reads) = reads
                    && shows_macro(&reads)
                    && self.reads_changed(&reads, &HashSet::new(), &mut contexts, true)
                {
                    let before = self
                        .with_state(uid, |st| st.html.take())
                        .unwrap_or_default();
                    if self.render_html(i) != before {
                        rows.push(row);
                    }
                }
                if let Some((before, reads)) = transclusions
                    && shows_macro(&reads)
                    && self.reads_changed(&reads, &HashSet::new(), &mut contexts, true)
                {
                    self.with_state(uid, |st| st.transclusions = None);
                    if self.ensure_transclusions(row) != before {
                        transclusion_rows.push(row);
                    }
                }
            }
        }
        self.emit_rows_changed(&rows, Roles::of(&[Role::Html, Role::RenderedText]));
        self.emit_rows_changed(&transclusion_rows, Roles::of(&[Role::Transclusions]));
    }

    /// The styles of blocks by tag changed: every row's tint again.
    pub fn follow_tag_styles(&mut self) {
        if !self.rows.is_empty() {
            let last = self.rows.len() - 1;
            self.emit(ModelEvent::Changed {
                first: 0,
                last,
                roles: Roles::of(&[Role::TagTint, Role::TagTintMode]),
            });
        }
    }

    /// The typing fast path of [`Self::apply`] (on by default).
    pub fn set_typing_fast_path(&mut self, on: bool) {
        self.typing_fast_path = on;
    }

    pub fn typing_fast_path(&self) -> bool {
        self.typing_fast_path
    }

    /// The translator of the texts the model makes (the margin's ticks; the C++'s `tr()`):
    /// English source text by default.
    pub fn set_translate(&mut self, translate: crate::blockmargin::Translate<'static>) {
        self.translate = translate;
    }

    /// Whether `MacroViewState` is a value (re-exported for views).
    pub fn macro_state_is_ok(state: MacroViewState) -> bool {
        state == MacroViewState::Ok
    }
}

/// The renderer's colours from a view's map (`detail::rendererPalette`: link, unresolved, muted,
/// codeBackground, highlightBackground, `<chip>Fg` / `<chip>Bg`; a missing or invalid colour
/// keeps the default).
pub fn renderer_palette(map: &ValueMap) -> Palette {
    let mut p = Palette::default();
    let set = |colour: &mut String, key: &str| {
        if let Some(c) = brulion_util::colors::parse_color(&map_str(map, key)) {
            *colour = brulion_util::colors::color_hex(&c);
        }
    };
    set(&mut p.link, "link");
    set(&mut p.unresolved, "unresolved");
    set(&mut p.muted, "muted");
    set(&mut p.code_background, "codeBackground");
    set(&mut p.highlight_background, "highlightBackground");
    for (chip, name) in [
        (&mut p.tag, "tag"),
        (&mut p.due, "due"),
        (&mut p.overdue, "overdue"),
        (&mut p.scheduled, "scheduled"),
        (&mut p.reminder, "reminder"),
        (&mut p.alarm, "alarm"),
        (&mut p.recurrence, "recurrence"),
        (&mut p.done, "done"),
        (&mut p.neutral, "neutral"),
    ] {
        set(&mut chip.foreground, &format!("{name}Fg"));
        set(&mut chip.background, &format!("{name}Bg"));
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Such a calculation ends with its item, by the line that the note has after it: an edit
    /// further down counts nothing anew.
    #[test]
    fn a_calculation_left_open_in_an_item_does_not_reach_the_rows_after_it() {
        let mut model = BlockListModel::new();
        model.reset_content("- Kot\n\t- Ryba\n- Pies\n");
        model.apply(|doc| doc.set_body(0, "```calc\nż = 2"));
        assert_eq!(
            model.text().as_str(),
            "- ```calc\n  ż = 2\n  ```\n\t- Ryba\n- Pies\n"
        );
        model.analyse_calc();
        let sensitive: Vec<bool> = model
            .rows
            .iter()
            .map(|uid| model.calc_flags[uid].sensitive)
            .collect();
        assert_eq!(sensitive, [true, false, false]);
    }
}
