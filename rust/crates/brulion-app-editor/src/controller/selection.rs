//! PageController: the block selection and the clipboard (`pagecontroller_selection.cpp`,
//! docs/UI.md "Selecting and copying"): its state — two ends of a range of visible rows, or blocks
//! picked one by one, all of it uids —, picking, extending, copying (Markdown with a lazily
//! rendered HTML flavour, or plain text), cutting, deleting, indenting, moving and the task
//! statuses of a selection as one undo step each, pasting (into a block: [`PageController::paste_text`],
//! over a selection: [`PageController::replace_selection`]) with the block ids a paste keeps, and
//! the page's and the selection's word counts.
//!
//! The C++'s `QVariantMap` results are typed: [`CopyResult`] (`{ok, reason, count}` and a cut's
//! `row`), [`ReplaceResult`] (`{row, count}`), [`PasteResult`] (`{row, cursor}` with
//! `pictureUrl`/`pictureFrom`/`pictureTo` as [`PastedPicture`] and `webPictures`), [`PageStats`].
//!
//! # Differences
//!
//! * The C++'s process-wide "last cut" and "last copied" are thread-local here (the editor lives
//!   on one thread). The C++ asks the page a cut came from whether it has the cut ids again (the
//!   cut undone) while it is open on that path, else reads its saved file; here that page keeps
//!   the answer up to date ([`CutSource`], followed on each change of its model) while the cut is
//!   the last one.
//! * `countPageStats()` counts on a worker thread in the C++ and delivers `pageStatsCounted` from
//!   the event loop (only the last request's, never another page's): here
//!   [`PageController::count_page_stats`] counts now and returns the counts. A host that wants
//!   them off its UI thread counts [`PageController::stats_of`] of [`PageController::text`] on
//!   its own thread.
//! * [`PageStats::length`] is the counted text's length in bytes (the C++: UTF-16 units).
//! * Positions (`copy_edit_text`, `paste_text`, the pasted picture's range) are byte offsets in the
//!   row's edit text; they are snapped to characters as the C++ snaps them to surrogate pairs.
//! * A picture address's path is checked fully decoded (`QUrl::path()` is pretty-decoded: only
//!   the extension is looked at, which decoding does not change).
//! * Pasting a picture from the clipboard (`pasteImage`, `clipboardHasImage`) belongs to the
//!   attachments' port.

// (Items the streams porting the rest of the controller use: dead until their merge.)
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::{Rc, Weak};
use std::sync::LazyLock;

use brulion_markdown::{
    BlockDocument, BlockEntry, BlockKind, EditResult, LinkKind, RowRange, TaskStatus,
};
use regex::Regex;

use super::{CaretResult, ControllerEvent, Focus, PageController};
use crate::blockmove::{self, BlockPlace, MoveStep};
use crate::blocktext::{self, BlockView};
use crate::clipboard::{self, ClipboardMode, MimeData, RenderHtml};
use crate::model::Uid;

/// The text of the last cut in this app and the block ids it took away.
#[derive(Debug, Default, Clone)]
pub(crate) struct LastCut {
    pub text: String,
    pub ids: HashSet<String>,
    pub source: u64,
    pub path: String,
    /// The page it was cut from while it is open on `path` (the C++'s pointer to it).
    pub source_page: Weak<RefCell<CutSource>>,
}

/// What the page a cut came from has of the cut ids now (the C++ asks that page at paste time):
/// kept by that page while the cut is the last one and the page shows the path it was cut from.
#[derive(Debug, Default)]
pub(crate) struct CutSource {
    path: String,
    ids: HashSet<String>,
    /// The cut ids the page has again (the cut undone, or typed again).
    present: HashSet<String>,
}

/// The selection's own state in [`PageController`].
#[derive(Debug, Default)]
pub(crate) struct SelectionState {
    /// This page's last cut while it is the app's last one.
    cut_source: Option<Rc<RefCell<CutSource>>>,
}

thread_local! {
    pub(crate) static LAST_CUT: RefCell<LastCut> = RefCell::new(LastCut::default());
    /// The text this app put on the clipboard last.
    pub(crate) static LAST_COPIED: RefCell<String> = const { RefCell::new(String::new()) };
    static NEXT_ID: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
}

/// A controller's identity for [`LastCut::source`].
pub(crate) fn next_controller_id() -> u64 {
    NEXT_ID.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    })
}

/// Pasted text as compared with a cut: LF line breaks, none at the end.
pub(crate) fn normalized_paste(text: &str) -> String {
    let mut t = text.replace("\r\n", "\n").replace('\r', "\n");
    while t.ends_with('\n') {
        t.pop();
    }
    t
}

/// Text that may carry block ids: the cheap test before looking for them.
pub(crate) fn may_have_block_ids(text: &str) -> bool {
    text.contains('^') || text.contains("::")
}

/// The rows of the page's own properties (the frontmatter at its top).
pub(crate) fn pinned_rows(doc: &BlockDocument) -> usize {
    let mut pinned = 0;
    while pinned < doc.count() && doc.at(pinned).kind == BlockKind::Frontmatter {
        pinned += 1;
    }
    pinned
}

impl PageController {
    pub(crate) fn reset_selection(&mut self) {
        self.selected_uid = 0;
        self.anchor_uid = 0;
        self.picked_uids.clear();
    }

    /// The rows from `anchor` to `focus` with the subtrees of the blocks in it.
    pub(crate) fn range_of(&self, anchor: isize, focus: isize) -> RowRange {
        if !self.valid_row(anchor) || !self.valid_row(focus) {
            return RowRange::default();
        }
        let doc = self.model.document();
        let (first, last) = (anchor.min(focus) as usize, anchor.max(focus) as usize);
        let mut end = first;
        for r in first..=last {
            if r >= end {
                let sub = doc.subtree_range(r).unwrap();
                end = end.max(sub.first + sub.count);
            }
        }
        RowRange {
            first,
            count: end - first,
        }
    }

    /// The selected run (empty for picked blocks with gaps).
    pub(crate) fn selection_range(&self) -> RowRange {
        if self.picked_uids.is_empty() {
            return self.range_of(self.selection_anchor_row(), self.selected_row());
        }
        let rows = self.selection_row_list();
        if rows.is_empty() || rows[rows.len() - 1] - rows[0] + 1 != rows.len() {
            return RowRange::default();
        }
        RowRange {
            first: rows[0],
            count: rows.len(),
        }
    }

    /// The selected blocks that are no other selected block's descendants.
    pub(crate) fn selection_tops(&self) -> Vec<usize> {
        let doc = self.model.document();
        if self.picked_uids.is_empty() {
            let range = self.range_of(self.selection_anchor_row(), self.selected_row());
            return if range.count > 0 {
                doc.range_tops(range.first, range.last())
            } else {
                Vec::new()
            };
        }
        let rows: Vec<usize> = self
            .picked_uids
            .iter()
            .filter_map(|u| self.model.row_of_uid(*u))
            .collect();
        brulion_markdown::top_rows(doc, &rows)
    }

    /// Every selected row (subtrees included), ascending.
    pub(crate) fn selection_row_list(&self) -> Vec<usize> {
        if self.picked_uids.is_empty() {
            let range = self.range_of(self.selection_anchor_row(), self.selected_row());
            return (range.first..range.first + range.count).collect();
        }
        let doc = self.model.document();
        let mut rows = Vec::new();
        for top in self.selection_tops() {
            let sub = doc.subtree_range(top).unwrap();
            rows.extend(sub.first..sub.first + sub.count);
        }
        rows
    }

    pub(crate) fn update_selection(&mut self) {
        if self.selection_hold > 0 {
            return;
        }
        if !self.picked_uids.is_empty() {
            let model = &self.model;
            self.picked_uids.retain(|u| model.row_of_uid(*u).is_some());
            if self.picked_uids.len() <= 1 {
                let only = self.picked_uids.first().copied().unwrap_or(0);
                self.anchor_uid = only;
                self.selected_uid = only;
                self.picked_uids.clear();
            } else if !self.picked_uids.contains(&self.selected_uid) {
                let last = *self.picked_uids.last().unwrap();
                self.anchor_uid = last;
                self.selected_uid = last;
            }
        }
        if self.selected_uid != 0 && self.row_of(self.selected_uid) < 0 {
            self.selected_uid = 0;
        }
        if self.anchor_uid != 0 && self.row_of(self.anchor_uid) < 0 {
            self.anchor_uid = 0;
        }
        if self.anchor_uid == 0 {
            self.anchor_uid = self.selected_uid;
        }
        if self.selected_uid == 0 {
            self.selected_uid = self.anchor_uid;
        }
        let rows = self.selection_row_list();
        let mut uids = HashSet::new();
        let mut count = 0;
        let mut first: isize = -1;
        let mut last: isize = -1;
        for &r in &rows {
            uids.insert(self.model.uid_at(r));
            if self.model.is_row_visible(r) {
                count += 1;
                if first < 0 {
                    first = r as isize;
                }
                last = r as isize;
            }
        }
        let uids_changed = &uids != self.model.selected_uids();
        self.model.set_selected_uids(uids);
        self.sync_model();
        if rows.len() == 1 && count == 0 && self.model.is_row_visible(rows[0]) {
            count = 1;
            first = rows[0] as isize;
            last = first;
        }
        let contiguous = rows.is_empty() || rows[rows.len() - 1] - rows[0] + 1 == rows.len();
        let anchor_row = self.selection_anchor_row();
        let focus_row = self.selected_row();
        if !uids_changed
            && count == self.selection_count
            && first == self.selection_first
            && last == self.selection_last
            && anchor_row == self.selection_anchor_row
            && focus_row == self.selection_focus_row
            && contiguous == self.selection_contiguous
        {
            return;
        }
        self.selection_count = count;
        self.selection_first = first;
        self.selection_last = last;
        self.selection_anchor_row = anchor_row;
        self.selection_focus_row = focus_row;
        self.selection_contiguous = contiguous;
        self.emit(super::ControllerEvent::SelectedRowChanged);
        self.emit(super::ControllerEvent::SelectionChanged);
    }

    /// Select the rows from `anchor` to `focus` (with their subtrees).
    pub fn select_range(&mut self, anchor: isize, focus: isize) {
        let (mut anchor, mut focus) = (anchor, focus);
        if anchor != focus && self.valid_row(anchor) && self.valid_row(focus) {
            let pinned = pinned_rows(self.model.document()) as isize;
            anchor = anchor.max(pinned);
            focus = focus.max(pinned);
        }
        if !self.valid_row(anchor) || !self.valid_row(focus) {
            self.clear_selection();
            return;
        }
        if self.editing_uid != 0 {
            self.stop_editing();
        }
        self.picked_uids.clear();
        self.anchor_uid = self.uid_at(anchor);
        self.selected_uid = self.uid_at(focus);
        self.update_selection();
        self.sync_model();
    }

    pub fn clear_selection(&mut self) {
        if self.selected_uid == 0 && self.anchor_uid == 0 && self.selection_count == 0 {
            return;
        }
        self.reset_selection();
        self.update_selection();
    }

    /// Every selected row, ascending.
    pub fn selected_rows(&self) -> Vec<usize> {
        self.selection_row_list()
    }

    /// This page has a block with `id`.
    pub(crate) fn has_block_id(&self, id: &str) -> bool {
        let doc = self.model.document();
        (0..doc.count()).any(|i| doc.at(i).block_id == id)
    }

    /// The ids the last cut took away when `text` is its text (a paste of it is a move).
    pub(crate) fn cut_ids_for(&self, text: &str) -> HashSet<String> {
        let cut = LAST_CUT.with(|c| c.borrow().clone());
        if cut.text.is_empty() || cut.ids.is_empty() || normalized_paste(text) != cut.text {
            return HashSet::new();
        }
        let mut freed = cut.ids;
        if cut.source == self.id && self.path == cut.path {
            freed.retain(|id| !self.has_block_id(id));
        } else if let Some(source) = cut.source_page.upgrade() {
            let source = source.borrow();
            freed.retain(|id| !source.present.contains(id));
        } else if let Some(host) = &self.host
            && !cut.path.is_empty()
            && let Some(saved) = host.read(&cut.path)
        {
            for id in brulion_markdown::block_ids_of(&saved) {
                freed.remove(&id);
            }
        }
        freed
    }

    /// Remember a cut of `text` that took `ids` away.
    pub(crate) fn record_cut(&mut self, text: &str, ids: HashSet<String>) {
        let source = Rc::new(RefCell::new(CutSource {
            path: self.path.clone(),
            ids: ids.clone(),
            present: HashSet::new(),
        }));
        self.selection.cut_source = Some(source.clone());
        LAST_CUT.with(|c| {
            *c.borrow_mut() = LastCut {
                text: normalized_paste(text),
                ids,
                source: self.id,
                path: self.path.clone(),
                source_page: Rc::downgrade(&source),
            };
        });
        self.follow_cut_source();
    }

    /// Keeps [`CutSource`] up to date after a change of the model (an edit, an undo, a reload,
    /// another path): dropped once the cut is no longer the last one or the page shows another
    /// path (then the cut page is asked through its file, as the C++ does).
    pub(crate) fn follow_cut_source(&mut self) {
        let Some(source) = &self.selection.cut_source else {
            return;
        };
        if Rc::weak_count(source) == 0 || source.borrow().path != self.path {
            self.selection.cut_source = None;
            return;
        }
        let mut source = source.borrow_mut();
        let doc = self.model.document();
        let present: HashSet<String> = (0..doc.count())
            .map(|i| &doc.at(i).block_id)
            .filter(|id| source.ids.contains(*id))
            .cloned()
            .collect();
        source.present = present;
    }

    /// `text` is what this app put on the clipboard last.
    pub(crate) fn is_own_copy(&self, text: &str) -> bool {
        LAST_COPIED.with(|c| {
            let c = c.borrow();
            !c.is_empty() && normalized_paste(text) == normalized_paste(&c)
        })
    }

    /// `text` without the block ids that already resolve elsewhere (`((id))` is vault-wide),
    /// except those in `freed` (a cut's: a move).
    pub(crate) fn without_taken_ids(
        &mut self,
        text: &str,
        freed: &HashSet<String>,
        indexed: bool,
    ) -> String {
        if !may_have_block_ids(text) || brulion_markdown::block_ids_of(text).is_empty() {
            return text.to_owned();
        }
        let doc = self.model.document();
        let here: HashSet<String> = (0..doc.count())
            .map(|i| doc.at(i).block_id.clone())
            .filter(|id| !id.is_empty())
            .collect();
        let host = self.host.clone();
        if let Some(h) = &host
            && !indexed
        {
            h.finish_indexing();
        }
        let out = brulion_markdown::without_block_ids(text, &|id: &str| {
            if here.contains(id) {
                return true;
            }
            if freed.contains(id) {
                return false;
            }
            host.as_ref().is_some_and(|h| h.block_id_taken(id))
        });
        if !freed.is_empty() {
            LAST_CUT.with(|c| {
                if normalized_paste(text) == c.borrow().text {
                    *c.borrow_mut() = LastCut::default();
                }
            });
        }
        out
    }
}

// --- Results ---------------------------------------------------------------------------------------

/// What a copy did (`copySelection`'s and `writeClipboard`'s `{ok, reason, count}`; a cut adds
/// `row`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyResult {
    pub ok: bool,
    /// "" on success; "empty", "tooLarge", "noClipboard", or "readingMode" (a read-only page).
    pub reason: &'static str,
    /// Visible blocks copied (1 for a copy of text).
    pub count: usize,
    /// A cut: the row selected afterwards (-1: none); `None` where the C++ map has no `row`.
    pub row: Option<isize>,
}

impl CopyResult {
    pub(crate) fn failure(reason: &'static str) -> Self {
        CopyResult {
            ok: false,
            reason,
            count: 0,
            row: None,
        }
    }

    fn read_only() -> Self {
        CopyResult {
            ok: false,
            reason: "readingMode",
            count: 0,
            row: Some(-1),
        }
    }
}

/// What a paste over a selection did (`replaceSelection`'s `{row, count}`; `pasteOverSelection`
/// adds `webPictures`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReplaceResult {
    /// The row selected afterwards (the pasted blocks' focus end); -1: nothing pasted.
    pub row: isize,
    /// Visible blocks selected afterwards.
    pub count: usize,
    /// "readingMode" when a read-only page refused it, else "".
    pub reason: &'static str,
    /// Pictures from the internet the paste brought to the page (`webPictures`; empty: none).
    pub web_pictures: Vec<String>,
}

impl ReplaceResult {
    fn at(row: isize, count: usize) -> Self {
        ReplaceResult {
            row,
            count,
            ..ReplaceResult::default()
        }
    }

    fn read_only() -> Self {
        ReplaceResult {
            row: -1,
            reason: "readingMode",
            ..ReplaceResult::default()
        }
    }

    /// `ok` of the C++'s read-only map: false for a refusal.
    pub fn ok(&self) -> bool {
        self.reason.is_empty()
    }
}

/// A browser's "Copy image address" pasted as a bare address (`pictureUrl`, `pictureFrom`,
/// `pictureTo`): where it is in the row's edit text (bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastedPicture {
    pub url: String,
    pub from: usize,
    pub to: usize,
}

/// What an in-block paste did (`pasteClipboard`'s map).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteResult {
    pub row: isize,
    pub cursor: isize,
    /// "readingMode" when a read-only page refused it, else "".
    pub reason: &'static str,
    pub picture: Option<PastedPicture>,
    /// Pictures from the internet new on the page (`webPictures`; empty: none).
    pub web_pictures: Vec<String>,
}

impl From<CaretResult> for PasteResult {
    fn from(c: CaretResult) -> Self {
        PasteResult {
            row: c.row,
            cursor: c.cursor,
            reason: c.reason,
            picture: None,
            web_pictures: Vec::new(),
        }
    }
}

/// Word and character counts of the page or a selection (`statsMap`: `{words, characters,
/// charactersNoSpaces, readingMinutes, length}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageStats {
    pub words: usize,
    pub characters: usize,
    pub characters_no_spaces: usize,
    pub reading_minutes: usize,
    /// The counted text's length in bytes (the C++: UTF-16 units) — for a caller that waits longer
    /// after typing in a long page.
    pub length: usize,
}

impl PageStats {
    fn of(s: brulion_stats::TextStats, length: usize) -> Self {
        PageStats {
            words: s.words,
            characters: s.characters,
            characters_no_spaces: s.characters_no_spaces,
            reading_minutes: s.reading_minutes,
            length,
        }
    }
}

// --- Helpers ---------------------------------------------------------------------------------------

/// Append `range` to the ascending `runs`, joined to the last run when it goes on from it.
fn add_run(runs: &mut Vec<RowRange>, range: RowRange) {
    if let Some(last) = runs.last_mut()
        && last.first + last.count == range.first
    {
        last.count += range.count;
    } else {
        runs.push(range);
    }
}

/// Does clipboard text look like Markdown (then its HTML is not converted: the text is what the
/// other app — Obsidian, a code editor, this app — meant)? Also what only this dialect writes and
/// an HTML rendering loses: block ids, `key:: value` properties, task and reminder signifiers,
/// display formulas, footnotes. (PCRE2's `\d` and `\s` were ASCII: written out here.)
pub(crate) fn looks_like_markdown(text: &str) -> bool {
    static BLOCK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(^|\n)[ \t]*([-*+][ \t]|[0-9]{1,9}[.)][ \t]|#{1,6}[ \t]|>|```|~~~|\||[A-Za-z0-9_-]+::)").unwrap()
    });
    static INLINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\[\[|\]\(|\*\*|__|~~|==|\(\(|`|\$\$|\[\^|(^|[\t\n\x0B\x0C\r ])\^[A-Za-z0-9-]+($|\n)|[📅📆🗓⏳⌛🛫➕✅❌🔁⏰🔺⏫🔼🔽⏬]",
        )
        .unwrap()
    });
    BLOCK.is_match(text) || INLINE.is_match(text)
}

/// HTML this app put on the clipboard (io::clipboardHtml marks it with its generator): its text
/// is the Markdown it was made from — also after a restart, when the last copy is not known.
pub(crate) fn is_own_html(html: &str) -> bool {
    html.contains("<meta name=\"generator\" content=\"Brulion\">")
}

fn opt_row(row: isize) -> Option<usize> {
    (row >= 0).then_some(row as usize)
}

fn row_or_none(row: Option<usize>) -> isize {
    row.map_or(-1, |r| r as isize)
}

/// The body with its closing fence when a fence in it is not closed.
fn with_closed_fence(body: &str) -> String {
    let closing = blocktext::missing_closing_fence(body);
    if closing.is_empty() {
        body.to_owned()
    } else {
        format!("{body}\n{closing}")
    }
}

fn is_plain_text(e: &BlockEntry) -> bool {
    blocktext::shape_of(e).view == BlockView::Text
}

/// A pasted note's YAML frontmatter (Logseq page properties are text).
fn is_yaml(e: &BlockEntry) -> bool {
    e.kind == BlockKind::Frontmatter && e.body.starts_with("---")
}

impl PageController {
    /// The most a copy puts on the clipboard (UTF-8 bytes): Android's clipboard takes about 1 MB
    /// per transaction. A larger copy is refused ("tooLarge"), never cut short.
    pub const CLIPBOARD_LIMIT: usize = 800 * 1024;

    // --- Picking and extending -----------------------------------------------------------------

    /// Ctrl+click (a tap with the touch tools' "One by one"): `row` with its subtree into the
    /// selection or out of it (see `pagecontroller.h`). "added", "removed", "inParent" (nothing
    /// changed) or "" (not a row, the page's properties).
    pub fn toggle_selected(&mut self, row: isize) -> &'static str {
        if !self.valid_row(row)
            || self.model.document().at(row as usize).kind == BlockKind::Frontmatter
        {
            return "";
        }
        let uid = self.uid_at(row);
        // The block being edited joins the selection (as Shift+click starts from it).
        let edited = self.editing_uid;
        if self.editing_uid != 0 {
            self.stop_editing(); // (may close a lone fence: rows are read again below)
        }
        let mut picks = self.picked_uids.clone();
        if picks.is_empty() {
            for top in self.selection_tops() {
                if self.model.document().at(top).kind != BlockKind::Frontmatter {
                    picks.push(self.model.uid_at(top));
                }
            }
            if picks.is_empty() && edited != 0 && self.row_of(edited) >= 0 && edited != uid {
                picks.push(edited);
            }
        }
        let clicked = self.row_of(uid);
        if clicked < 0 {
            return ""; // (the C++ reads row -1 on: the clicked block went with a closed fence)
        }
        let result;
        if let Some(at) = picks.iter().position(|&u| u == uid) {
            picks.remove(at);
            result = "removed";
        } else {
            // Inside a picked block's subtree: selected with that block, it cannot leave alone.
            let mut p = self.parent_of(clicked);
            while p >= 0 {
                if picks.contains(&self.uid_at(p)) {
                    if self.selected_uid == 0 && picks.len() == 1 {
                        self.anchor_uid = picks[0];
                        self.selected_uid = picks[0];
                        self.update_selection();
                    }
                    return "inParent";
                }
                p = self.parent_of(p);
            }
            // Picked blocks inside its subtree now come with it.
            let sub = self
                .model
                .document()
                .subtree_range(clicked as usize)
                .unwrap();
            let end = (sub.first + sub.count) as isize;
            picks.retain(|&u| {
                let r = self.row_of(u);
                !(r > clicked && r < end)
            });
            picks.push(uid);
            result = "added";
        }
        if picks.len() <= 1 {
            self.picked_uids.clear();
            let only = picks.first().copied().unwrap_or(0);
            self.anchor_uid = only;
            self.selected_uid = only;
        } else {
            let end = if result == "added" {
                uid
            } else {
                *picks.last().unwrap()
            };
            self.picked_uids = picks;
            self.anchor_uid = end;
            self.selected_uid = end;
        }
        self.update_selection();
        result
    }

    /// Move the focus end to `row` (Shift+click, a drag): from the anchor, or from the block being
    /// edited, else `row` alone.
    pub fn extend_selection_to(&mut self, row: isize) {
        if !self.valid_row(row) {
            return;
        }
        let mut anchor = self.selection_anchor_row();
        if anchor < 0 {
            let editing = self.editing_row();
            anchor = if editing >= 0 { editing } else { row };
        }
        self.select_range(anchor, row);
    }

    /// Shift+↓ (`step` > 0) / Shift+↑: the focus end to the next / previous visible row that
    /// changes the selection; false when nothing changed.
    pub fn extend_selection(&mut self, step: i32) -> bool {
        let mut anchor = self.selection_anchor_row();
        let mut focus = self.selected_row();
        if focus < 0 || anchor < 0 {
            let editing = self.editing_row();
            if editing < 0 {
                return false;
            }
            anchor = editing;
            focus = editing;
        }
        let current = self.range_of(anchor, focus);
        let selectable = |c: &Self, r: isize| {
            r >= 0 && c.model.document().at(r as usize).kind != BlockKind::Frontmatter
        };
        let target = if step > 0 {
            // Down past what is selected (the selected subtrees, folded children too), or the top
            // end comes down.
            self.next_visible_row(if focus >= anchor {
                current.last() as isize
            } else {
                focus
            })
        } else if focus <= anchor {
            self.previous_visible_row(focus.min(current.first as isize))
        } else {
            // The bottom end goes up until the selection changes; past the anchor it extends
            // above it.
            let mut t = focus;
            loop {
                t = self.previous_visible_row(t);
                if !(selectable(self, t) && self.range_of(anchor, t) == current) {
                    break t;
                }
            }
        };
        // Up never onto the page's properties.
        if target < 0 || (step <= 0 && !selectable(self, target)) {
            return false;
        }
        self.select_range(anchor, target);
        true
    }

    /// Ctrl+A: every visible block (no frontmatter), in a zoom the zoomed block's subtree.
    pub fn select_all(&mut self) {
        let mut first = self.zoom_block();
        if first < 0 {
            first = self.next_visible_row(-1);
            while first >= 0
                && self.model.document().at(first as usize).kind == BlockKind::Frontmatter
            {
                first = self.next_visible_row(first);
            }
        }
        let last = self.last_visible_row();
        if first < 0 || last < first {
            return;
        }
        self.select_range(first, last);
    }

    /// The uids of the blocks a selection's task status changes: the rows from one end to the
    /// other (the picked blocks of a selection with gaps), visible list items and paragraphs.
    pub(crate) fn selected_task_uids(&self) -> Vec<Uid> {
        let mut out = Vec::new();
        let take = |out: &mut Vec<Uid>, r: usize| {
            let kind = self.model.document().at(r).kind;
            if self.model.is_row_visible(r)
                && (kind == BlockKind::ListItem || kind == BlockKind::Paragraph)
            {
                out.push(self.model.uid_at(r));
            }
        };
        if !self.picked_uids.is_empty() {
            // The picked blocks themselves, not the children they bring along.
            for top in self.selection_tops() {
                take(&mut out, top);
            }
            return out;
        }
        let anchor = self.selection_anchor_row();
        let focus = self.selected_row();
        if anchor < 0 || focus < 0 {
            return out;
        }
        // From one end to the other: not the children the last block brings along.
        for r in anchor.min(focus)..=anchor.max(focus) {
            take(&mut out, r as usize);
        }
        out
    }

    // --- Copying -------------------------------------------------------------------------------

    /// The selection as Markdown (`blocks_markdown`): its top blocks in document order, each with
    /// its subtree.
    pub fn selection_markdown(&self) -> String {
        let tops = self.selection_tops();
        if tops.is_empty() {
            return String::new();
        }
        brulion_markdown::blocks_markdown(self.model.document(), &tops)
    }

    /// The counts of a page's text (`stats::countMarkdown` of a whole note): what
    /// [`Self::page_stats`] gives, for a host counting on a thread of its own.
    pub fn stats_of(content: &str) -> PageStats {
        PageStats::of(
            brulion_stats::count_markdown(content, &brulion_stats::CountOptions::default()),
            content.len(),
        )
    }

    /// The page's counts as it is now (its source in source mode); `None` before it is loaded.
    pub fn page_stats(&self) -> Option<PageStats> {
        if !self.loaded {
            return None;
        }
        let content = if self.source_mode {
            self.source_text()
        } else {
            self.text()
        };
        Some(Self::stats_of(&content))
    }

    /// `countPageStats()`: counted now and returned (the C++ counts on a worker thread and signals
    /// `pageStatsCounted`; see the module's differences).
    pub fn count_page_stats(&mut self) -> Option<PageStats> {
        self.page_stats()
    }

    /// The counts of `edit_selection` (the Markdown selected in the block being edited) when it
    /// is not empty, else of the selected blocks; `None` when nothing is selected.
    pub fn selection_stats(&self, edit_selection: &str) -> Option<PageStats> {
        let selected = if edit_selection.is_empty() {
            self.selection_markdown()
        } else {
            edit_selection.to_owned()
        };
        if selected.is_empty() {
            return None;
        }
        let s =
            brulion_stats::count_markdown(&selected, &brulion_stats::CountOptions { page: false });
        Some(PageStats::of(s, selected.len()))
    }

    /// The selection as plain text (`blocks_plain_text`; `((id))` as its block's text).
    pub fn selection_plain_text(&self) -> String {
        let tops = self.selection_tops();
        if tops.is_empty() {
            return String::new();
        }
        let host = self.host.clone();
        let block_text =
            move |id: &str| host.as_ref().map(|h| h.block_text(id)).unwrap_or_default();
        let options = brulion_markdown::PlainTextOptions {
            block_text: Some(&block_text),
        };
        brulion_markdown::blocks_plain_text(self.model.document(), &tops, &options)
    }

    /// Put `text` on the clipboard (refused over [`Self::CLIPBOARD_LIMIT`]; the primary selection
    /// too where there is one; read back) with a text/html flavour `html` renders when an
    /// application asks for it ([`MimeData::lazy_html`]). A clipboard that takes every flavour at
    /// once gets the HTML now, only while both flavours fit the limit. Also the journal stream's
    /// copy.
    pub fn write_clipboard(text: &str, html: Option<RenderHtml>) -> CopyResult {
        let bytes = text.len();
        if bytes > Self::CLIPBOARD_LIMIT {
            return CopyResult::failure("tooLarge");
        }
        let Some(clipboard) = clipboard::clipboard() else {
            return CopyResult::failure("noClipboard");
        };
        let mime = match html {
            // Linux desktops: rendered when an application asks for it; no limit of its own.
            Some(render) if !clipboard.reads_at_once() => MimeData::lazy_html(text, render),
            html => {
                // Android, the browser, Windows: every flavour now, the formatted one only while
                // both fit (the Markdown alone is never cut short).
                let rendered = html.map(|render| render()).unwrap_or_default();
                if !rendered.is_empty() && bytes + rendered.len() <= Self::CLIPBOARD_LIMIT {
                    MimeData::with_html(text, rendered)
                } else {
                    MimeData::text(text)
                }
            }
        };
        clipboard.set_mime_data(mime, ClipboardMode::Clipboard);
        // X11 / Wayland: the primary selection too (a middle click pastes it).
        if clipboard.supports_selection() {
            clipboard.set_text(text, ClipboardMode::Selection);
        }
        // Read back: a platform without a clipboard (or one that refused) is not told "copied".
        if clipboard.text(ClipboardMode::Clipboard) != text {
            return CopyResult::failure("noClipboard");
        }
        LAST_COPIED.with(|c| *c.borrow_mut() = text.to_owned());
        CopyResult {
            ok: true,
            reason: "",
            count: 1,
            row: None,
        }
    }

    /// Copy the selection: Markdown with the host's HTML (rendered when asked for), or
    /// `plain_text`. `count` is the visible blocks copied.
    pub fn copy_selection(&mut self, plain_text: bool) -> CopyResult {
        let text = if plain_text {
            self.selection_plain_text()
        } else {
            self.selection_markdown()
        };
        if text.is_empty() {
            return CopyResult::failure("empty");
        }
        let html: Option<RenderHtml> = match (&self.host, plain_text) {
            (Some(host), false) => {
                // A snapshot of the Markdown; the host may be gone when another app asks.
                let host = Rc::downgrade(host);
                let (markdown, path) = (text.clone(), self.path.clone());
                Some(Rc::new(move || {
                    host.upgrade()
                        .map(|h| h.render_html(&markdown, &path))
                        .unwrap_or_default()
                }))
            }
            _ => None,
        };
        let mut result = Self::write_clipboard(&text, html);
        if result.ok {
            result.count = self.selection_count.max(1);
        }
        result
    }

    /// Copy, then delete the selection (one undo step); a paste of this text is a move (the cut
    /// blocks' ids kept). `row`: the row selected afterwards.
    pub fn cut_selection(&mut self) -> CopyResult {
        if self.refuses_edit() {
            return CopyResult::read_only();
        }
        let count = self.selection_count;
        let mut result = self.copy_selection(false);
        if !result.ok {
            return result;
        }
        let ids: HashSet<String> = self
            .selection_row_list()
            .into_iter()
            .map(|r| self.model.document().at(r).block_id.clone())
            .filter(|id| !id.is_empty())
            .collect();
        let markdown = self.selection_markdown();
        self.record_cut(&markdown, ids);
        result.row = Some(self.delete_selection());
        result.count = count.max(1);
        result
    }

    /// Copy `from..to` (bytes) of a row's edit text exactly (in-block Ctrl+C / Ctrl+X); `cut`: its
    /// block id goes with it (a move).
    pub fn copy_edit_text(&mut self, row: isize, from: isize, to: isize, cut: bool) -> CopyResult {
        if !self.valid_row(row) {
            return CopyResult::failure("empty");
        }
        let edit = self.edit_text_at(row);
        let len = edit.len() as isize;
        let mut from = blocktext::snap_to_character(&edit, from.clamp(0, len) as usize);
        let mut to = blocktext::snap_to_character(&edit, to.clamp(0, len) as usize);
        if to < from {
            std::mem::swap(&mut from, &mut to);
        }
        if from == to {
            return CopyResult::failure("empty");
        }
        let text = &edit[from..to];
        let result = Self::write_clipboard(text, None);
        if cut && result.ok {
            // The block's id cut with its text (`… ^abc`) is moved, not copied, by its next paste.
            let mut ids = HashSet::new();
            let own = self.model.document().at(row as usize).block_id.clone();
            if !own.is_empty()
                && text.contains(&own)
                && brulion_markdown::block_ids_of(text).contains(&own)
            {
                ids.insert(own);
            }
            self.record_cut(text, ids);
        }
        result
    }

    // --- Editing the selection -----------------------------------------------------------------

    /// Delete the selection with its subtrees (one undo step, which restores the selection); the
    /// block before it is selected. Its row (-1: none).
    pub fn delete_selection(&mut self) -> isize {
        if self.refuses_edit() {
            return -1;
        }
        let tops = self.selection_tops();
        if tops.is_empty() {
            return -1;
        }
        let zoom = self.zoom_block();
        let removes_zoom = zoom >= 0 && self.selection_row_list().contains(&(zoom as usize));
        let prev = self.previous_visible_row(tops[0] as isize);
        // The runs of selected rows, removed the last one first (the rows before it keep their places).
        let mut runs = Vec::new();
        for &top in &tops {
            add_run(&mut runs, self.model.document().subtree_range(top).unwrap());
        }
        self.begin_command();
        self.selection_hold += 1; // from the deleted blocks to the one before them, nothing empty between
        let mut r = EditResult::default();
        let mut changed = false;
        for run in runs.iter().rev() {
            let (first, last) = (run.first, run.last());
            r = self.apply_op(|d| d.remove_range(first, last));
            changed = changed || r.changed();
        }
        let mut focus_row = -1;
        if changed {
            focus_row = if prev >= 0 {
                prev
            } else {
                match r.focus {
                    Some(f) if self.valid_row(f as isize) => f as isize,
                    _ => -1,
                }
            };
            if focus_row >= 0 && !self.is_visible(focus_row) {
                focus_row = self.next_visible_row(-1);
            }
            if focus_row >= 0
                && self.model.document().at(focus_row as usize).kind == BlockKind::Frontmatter
            {
                focus_row = -1; // not the page's properties: nothing selected then
            }
        }
        // The block before the range is selected (the undo step brings the deleted ones back selected).
        self.picked_uids.clear();
        let uid = if focus_row >= 0 {
            self.uid_at(focus_row)
        } else {
            0
        };
        self.anchor_uid = uid;
        self.selected_uid = uid;
        self.selection_hold -= 1;
        self.update_selection();
        let focus = self.current_focus();
        self.end_command(focus);
        if removes_zoom {
            self.zoom_to(-1);
        }
        self.selected_row()
    }

    /// The selection could be indented / outdented at all: not the zoomed block, and in the
    /// document mode only list items.
    pub fn can_indent_selection(&self) -> bool {
        let tops = self.selection_tops();
        let doc = self.model.document();
        let zoom = self.zoom_block();
        !tops.is_empty()
            && !tops.iter().any(|&t| {
                t as isize == zoom
                    || (self.document_mode() && doc.at(t).kind != BlockKind::ListItem)
            })
    }

    /// Tab on the selection (all or nothing); new parents that were folded show their children.
    pub fn indent_selection(&mut self) -> bool {
        if self.refuses_edit() {
            return false;
        }
        let range = self.selection_range();
        if range.count == 0 || !self.can_indent_selection() {
            return false;
        }
        let tops = self.model.document().range_tops(range.first, range.last());
        let top_uids: Vec<Uid> = tops.iter().map(|&t| self.model.uid_at(t)).collect();
        self.begin_command();
        let r = self.apply_op(|d| d.indent_range(range.first, range.last()));
        // The new parents must show their new children.
        let mut unfolded = false;
        for uid in top_uids {
            let parent = self.parent_of(self.row_of(uid));
            if r.changed() && parent >= 0 && self.is_collapsed(parent) {
                self.model.set_collapsed(parent as usize, false);
                self.sync_model();
                unfolded = true;
            }
        }
        if unfolded {
            self.update_selection();
            self.emit(ControllerEvent::FoldStateChanged);
        }
        let focus = self.current_focus();
        self.end_command(focus);
        r.changed()
    }

    /// Shift+Tab on the selection; not out of the zoomed subtree, not the zoomed block.
    pub fn outdent_selection(&mut self) -> bool {
        if self.refuses_edit() {
            return false;
        }
        let range = self.selection_range();
        if range.count == 0 {
            return false;
        }
        let zoom = self.zoom_block();
        let tops = self.model.document().range_tops(range.first, range.last());
        if tops
            .iter()
            .any(|&t| t as isize == zoom || (zoom >= 0 && self.parent_of(t as isize) == zoom))
        {
            return false;
        }
        self.begin_command();
        let r = self.apply_op(|d| d.outdent_range(range.first, range.last()));
        let focus = self.current_focus();
        self.end_command(focus);
        r.changed()
    }

    fn move_selection(&mut self, down: bool) -> bool {
        if self.refuses_edit() {
            return false;
        }
        let range = self.selection_range();
        let zoom = self.zoom_block();
        if range.count == 0 || (zoom >= range.first as isize && zoom <= range.last() as isize) {
            return false;
        }
        self.begin_command();
        let r = self.apply_op(|d| {
            if down {
                d.move_range_down(range.first, range.last())
            } else {
                d.move_range_up(range.first, range.last())
            }
        });
        let focus = self.current_focus();
        self.end_command(focus);
        r.changed()
    }

    /// Alt+↑: the selected sibling blocks move together.
    pub fn move_selection_up(&mut self) -> bool {
        self.move_selection(false)
    }

    /// Alt+↓.
    pub fn move_selection_down(&mut self) -> bool {
        self.move_selection(true)
    }

    /// `place` is inside the zoomed block (below it, deeper than it); any place without a zoom.
    pub(crate) fn place_in_zoom(&self, place: BlockPlace) -> bool {
        let zoom = self.zoom_block();
        if zoom < 0 {
            return true;
        }
        let doc = self.model.document();
        let z = zoom as usize;
        place.gap > z
            && place.gap <= doc.subtree_range(z).unwrap().last() + 1
            && place.depth > doc.at(z).depth
    }

    /// The steps that move the selection to `place`; `None` when it cannot go there.
    pub(crate) fn selection_move_plan(&self, place: BlockPlace) -> Option<Vec<MoveStep>> {
        // (No selection: no blocks to plan. The zoomed block in it: every place inside the zoom
        // is inside the blocks moved, which the plan refuses.)
        let range = self.selection_range();
        if self.read_only
            || !self.selection_contiguous
            || !self.place_in_zoom(place)
            || range.count == 0
        {
            return None;
        }
        blockmove::plan_block_move(self.model.document(), range.first, range.last(), place)
    }

    pub fn can_move_selection_to(&self, place: BlockPlace) -> bool {
        self.selection_move_plan(place).is_some()
    }

    /// Drag to move: the selected blocks to `place` as one undo step, a folded new parent opened;
    /// they stay selected. False when nothing moved.
    pub fn move_selection_to(&mut self, place: BlockPlace) -> bool {
        if self.refuses_edit() {
            return false;
        }
        let Some(steps) = self.selection_move_plan(place) else {
            return false;
        };
        let range = self.selection_range();
        let tops = self.model.document().range_tops(range.first, range.last());
        let first = self.model.uid_at(tops[0]);
        let last = self.model.uid_at(*tops.last().unwrap());
        self.begin_command();
        for step in steps {
            self.apply_op(|d| blockmove::apply_move_step(d, first, last, step));
        }
        // Their new parent shows them.
        let parent = self.parent_of(self.row_of(first));
        if parent >= 0 && self.is_collapsed(parent) {
            self.model.set_collapsed(parent as usize, false);
            self.sync_model();
            self.update_selection();
            self.emit(ControllerEvent::FoldStateChanged);
        }
        let focus = self.current_focus();
        self.end_command(focus);
        true
    }

    /// Blocks from another page could go to `place`.
    pub fn can_insert_blocks_at(&self, place: BlockPlace) -> bool {
        !self.read_only
            && self.place_in_zoom(place)
            && blockmove::place_target(self.model.document(), place, None).is_some()
    }

    /// `insert_blocks_at()`'s blocks: `markdown` parsed, its block ids kept (a move; one this page
    /// has already is left out); `None` when a block that is no list item would go below the top
    /// level.
    pub(crate) fn moved_blocks(&mut self, markdown: &str, depth: usize) -> Option<BlockDocument> {
        let ids: HashSet<String> = brulion_markdown::block_ids_of(markdown)
            .into_iter()
            .collect();
        let kept = self.without_taken_ids(markdown, &ids, false);
        let blocks = BlockDocument::new(kept.trim());
        // (A paragraph, a heading, a table… only at the top level.)
        if depth > 0 && (0..blocks.count()).any(|k| blocks.at(k).kind != BlockKind::ListItem) {
            return None;
        }
        Some(blocks)
    }

    /// Block `k` of `blocks` inserted after row `after` (-1: at the start), `depth` deeper than it
    /// is there; its row (-1: none).
    pub(crate) fn insert_moved_block(
        &mut self,
        after: isize,
        blocks: &BlockDocument,
        k: usize,
        depth: usize,
    ) -> isize {
        let e = blocks.at(k);
        let list_item = e.kind == BlockKind::ListItem;
        let body = if list_item {
            e.body.clone()
        } else {
            blocks.block_source(k).to_owned()
        };
        let at_depth = depth + e.depth;
        row_or_none(
            self.apply_op(|d| d.insert_after(opt_row(after), &body, at_depth, list_item))
                .focus,
        )
    }

    /// Blocks moved here from another page (the journal stream's days): `markdown`'s blocks at
    /// `place`, their nesting kept below its depth, their ids kept; one undo step. The rows
    /// inserted (count 0: none).
    pub fn insert_blocks_at(&mut self, place: BlockPlace, markdown: &str) -> RowRange {
        if self.refuses_edit() || !self.can_insert_blocks_at(place) {
            return RowRange::default();
        }
        let Some(blocks) = self.moved_blocks(markdown, place.depth) else {
            return RowRange::default();
        };
        // Each block after the one before it — the first one after the row before the place.
        let mut last = place.gap as isize - 1;
        let mut first = -1;
        self.begin_command();
        for k in 0..blocks.count() {
            let row = self.insert_moved_block(last, &blocks, k, place.depth);
            last = if row >= 0 { row } else { last };
            first = if first < 0 { row } else { first };
        }
        let rows = if first >= 0 {
            RowRange {
                first: first as usize,
                count: (last - first + 1) as usize,
            }
        } else {
            RowRange::default()
        };
        // (Redone, they are selected.)
        let focus = Focus {
            selection_anchor: first,
            selection_focus: first,
            ..Focus::default()
        };
        self.end_command(focus);
        rows
    }

    /// Set the task status of the selection's blocks ("" removes it); one undo step.
    pub fn set_selection_task_status(&mut self, status: &str) {
        if self.refuses_edit() {
            return;
        }
        let uids = self.selected_task_uids();
        if uids.is_empty() {
            return;
        }
        self.begin_command();
        for uid in uids {
            let row = self.row_of(uid);
            if row < 0 {
                continue;
            }
            let now = self.model.shape_at(row as usize).task;
            // Only what changes (a recurring task completed again would get another occurrence).
            if (status.is_empty() && now.is_none())
                || (now.is_some() && blocktext::task_status_from_name(status) == now)
            {
                continue;
            }
            self.apply_task_status(row, status);
        }
        let focus = self.current_focus();
        self.end_command(focus);
    }

    /// Ctrl+Enter: the status after the first block's (none → todo → doing → done → none).
    pub fn cycle_selection_tasks(&mut self) {
        if self.refuses_edit() {
            return;
        }
        let uids = self.selected_task_uids();
        let Some(&first) = uids.first() else { return };
        let next = match self.model.shape_at(self.row_of(first) as usize).task {
            None => "todo",
            Some(TaskStatus::Todo) => "doing",
            Some(TaskStatus::Doing) => "done",
            Some(_) => "",
        };
        self.set_selection_task_status(next);
    }

    // --- Pasting -------------------------------------------------------------------------------

    /// Ctrl+V with blocks selected: the selection replaced by `pasted` (see `pagecontroller.h`);
    /// one undo step, the pasted blocks selected.
    pub fn replace_selection(&mut self, pasted: &str) -> ReplaceResult {
        if self.refuses_edit() {
            return ReplaceResult::read_only();
        }
        let selected = self.selection_row_list();
        let mut text = normalized_paste(pasted);
        if selected.is_empty() || text.trim().is_empty() {
            return ReplaceResult::at(-1, 0);
        }
        let zoom = self.zoom_block();
        if zoom >= 0 && selected.contains(&(zoom as usize)) {
            return ReplaceResult::at(-1, 0); // the zoomed block stays (paste into it instead)
        }
        // A pasted note's YAML frontmatter cannot go into the middle of a page (Logseq page
        // properties can); nothing else: nothing changes.
        let probe = BlockDocument::new(&text);
        if (0..probe.count()).all(|k| is_yaml(probe.at(k))) {
            return ReplaceResult::at(-1, 0);
        }
        // The page's own properties are never replaced: selected, the paste goes in below them.
        let pinned = pinned_rows(self.model.document());
        // The runs of replaced rows (a selection with gaps has several: the paste goes where the
        // first one was).
        let mut runs = Vec::new();
        for &r in &selected {
            if r >= pinned {
                add_run(&mut runs, RowRange { first: r, count: 1 });
            }
        }
        let removes = !runs.is_empty();
        let first = if removes {
            runs[0].first
        } else {
            selected[0].max(pinned)
        };
        // The replaced blocks' ids may go on in the pasted text (pasting a block over itself).
        let mut freed = self.cut_ids_for(&text);
        let doc = self.model.document();
        for run in &runs {
            for r in run.first..=run.last() {
                if !doc.at(r).block_id.is_empty() {
                    freed.insert(doc.at(r).block_id.clone());
                }
            }
        }
        let has_next = first < doc.count();
        let base_depth = if removes { doc.at(first).depth } else { 0 };
        let into_list = has_next && doc.at(first).kind == BlockKind::ListItem;
        let prev = first as isize - 1;
        // Every id of the vault known before the command (completing the index signals).
        if let Some(host) = &self.host
            && may_have_block_ids(&text)
        {
            host.finish_indexing();
        }
        self.begin_command();
        self.selection_hold += 1; // from the replaced blocks to the pasted ones, nothing empty between
        for run in runs.iter().rev() {
            let (a, b) = (run.first, run.last());
            self.apply_op(|d| d.remove_range(a, b));
        }
        text = self.without_taken_ids(&text, &freed, true);
        let paste_doc = BlockDocument::new(&text);
        let mut after = prev;
        let mut first_uid: Uid = 0;
        let mut last_uid: Uid = 0;
        let first_depth = if paste_doc.is_empty() {
            0
        } else {
            paste_doc.at(0).depth
        };
        for k in 0..paste_doc.count() {
            let e = paste_doc.at(k);
            if is_yaml(e) {
                continue;
            }
            let depth = base_depth + e.depth.saturating_sub(first_depth);
            let body = with_closed_fence(&e.body);
            let list_item = into_list || e.kind == BlockKind::ListItem;
            let r = self.apply_op(|d| d.insert_after(opt_row(after), &body, depth, list_item));
            if let Some(f) = r.focus {
                after = f as isize;
                last_uid = self.uid_at(after);
                if first_uid == 0 {
                    first_uid = last_uid;
                }
            }
        }
        self.picked_uids.clear();
        self.anchor_uid = first_uid;
        self.selected_uid = last_uid;
        self.selection_hold -= 1;
        self.update_selection();
        let focus = self.current_focus();
        self.end_command(focus);
        ReplaceResult::at(self.selected_row(), self.selection_count)
    }

    /// What a paste inserts: the clipboard's text, or — when it has HTML from another app whose
    /// text does not look like Markdown — that HTML as Markdown (the host's `html_to_markdown`).
    /// This app's own copies are their text. "" without text.
    pub fn clipboard_text(&self) -> String {
        let Some(mime) = clipboard::clipboard().and_then(|c| c.mime_data(ClipboardMode::Clipboard))
        else {
            return String::new();
        };
        let text = mime.text.clone().unwrap_or_default();
        // HTML from another app whose text is not Markdown: its structure as Markdown. Not this
        // app's own copy (compared as pasted: line breaks may have changed on the way). The HTML
        // is read once: on X11 every read is a transfer from the application that owns it.
        if mime.has_html()
            && let Some(host) = &self.host
            && !self.is_own_copy(&text)
            && !looks_like_markdown(&text)
        {
            let html = mime.html().unwrap_or_default();
            if !is_own_html(&html) {
                let converted = host.html_to_markdown(&html);
                if !converted.trim().is_empty() {
                    return converted;
                }
            }
        }
        text
    }

    /// `text` is an http(s) address without blanks whose path names a picture file: a picture's
    /// address by its form alone.
    pub fn is_picture_address(text: &str) -> bool {
        if text.is_empty() || text.chars().any(char::is_whitespace) {
            return false;
        }
        brulion_webpicture::web_url(text)
            .is_some_and(|url| brulion_util::paths::is_picture_path(&url.path_decoded()))
    }

    /// The pictures from the internet the page shows (`![](https://…)` in blocks showing
    /// pictures), each once, in page order.
    pub fn web_picture_urls(&self) -> Vec<String> {
        let mut urls: Vec<String> = Vec::new();
        let doc = self.model.document();
        for i in 0..doc.count() {
            let body = &doc.at(i).body;
            if !body.contains("![") || !blocktext::shows_embeds(blocktext::shape_of(doc.at(i)).view)
            {
                continue;
            }
            for em in blocktext::embeds_of(body) {
                if em.web && !urls.contains(&em.target) {
                    urls.push(em.target);
                }
            }
        }
        urls
    }

    /// `webPictures` of a paste of `pasted`: the pictures from the internet it brought (only what
    /// the paste wrote: the page's pictures may change for other reasons meanwhile).
    fn note_pasted_pictures(&self, out: &mut Vec<String>, before: &[String], pasted: &str) {
        if self.is_own_copy(pasted) {
            return; // moved or copied in this app: nothing new to offer
        }
        *out = blocktext::pasted_web_pictures(pasted, before, &self.web_picture_urls());
    }

    /// In-block Ctrl+V: [`Self::paste_text`] of [`Self::clipboard_text`] into `from..to`; row -1
    /// when the clipboard has no text. A picture's address pasted alone as a bare URL into a block
    /// showing pictures adds [`PasteResult::picture`]; else pictures from the internet new on the
    /// page fill [`PasteResult::web_pictures`].
    pub fn paste_clipboard(&mut self, row: isize, from: isize, to: isize) -> PasteResult {
        if self.refuses_edit() {
            return CaretResult::read_only().into();
        }
        let text = self.clipboard_text();
        if text.is_empty() || !self.valid_row(row) {
            return CaretResult::at(-1, -1).into();
        }
        let before = self.web_picture_urls();
        let shows_pictures = blocktext::shows_embeds(self.model.shape_at(row as usize).view);
        let mut out: PasteResult = self.paste_text(row, from, to, &text).into();
        let pasted_row = out.row;
        if pasted_row < 0 {
            return out;
        }
        // A browser's "Copy image address": the address alone, as a bare URL in the text. The
        // editor offers it as a picture; the address stays what was pasted until then.
        let address = text.trim();
        let markdown = text.trim_end_matches(['\n', '\r']);
        if shows_pictures
            && pasted_row == row
            && !markdown.contains('\n')
            && Self::is_picture_address(address)
        {
            let tail = markdown.len() - (markdown.rfind(address).unwrap_or(0) + address.len());
            let url_to = out.cursor - tail as isize;
            let url_from = url_to - address.len() as isize;
            let edit = self.edit_text_at(row);
            // Only where the text reads it as a bare address of its own: not in a link, an
            // autolink, inline code, a comment or a formula.
            let mut bare = false;
            if url_from >= 0 && edit.get(url_from as usize..url_to as usize) == Some(address) {
                let (from, to) = (url_from as usize, url_to as usize);
                for link in brulion_markdown::extract_inline(&edit, 0, 0).links {
                    if link.kind == LinkKind::Url && link.from == from && link.to == to {
                        bare = true;
                    } else if link.from < to && link.to > from {
                        bare = false;
                        break;
                    }
                }
            }
            if bare {
                out.picture = Some(PastedPicture {
                    url: address.to_owned(),
                    from: url_from as usize,
                    to: url_to as usize,
                });
                return out;
            }
        }
        self.note_pasted_pictures(&mut out.web_pictures, &before, &text);
        out
    }

    /// [`Self::replace_selection`] with the clipboard's text; pictures from the internet new on
    /// the page in [`ReplaceResult::web_pictures`].
    pub fn paste_over_selection(&mut self) -> ReplaceResult {
        if self.refuses_edit() {
            return ReplaceResult::read_only();
        }
        let text = self.clipboard_text();
        let before = self.web_picture_urls();
        let mut out = self.replace_selection(&text);
        if out.row >= 0 {
            self.note_pasted_pictures(&mut out.web_pictures, &before, &text);
        }
        out
    }

    /// Text with line breaks pasted / dropped / committed into `from..to` (bytes) of a row's edit
    /// text: several Markdown blocks become blocks after this one (the first joins the text before
    /// the caret, relative nesting kept, the text after the caret goes to the end of the last
    /// one); a single block goes in as text. One undo step; the caret after it.
    pub fn paste_text(&mut self, row: isize, from: isize, to: isize, pasted: &str) -> CaretResult {
        if self.refuses_edit() {
            return CaretResult::read_only();
        }
        if !self.valid_row(row) {
            return CaretResult::at(-1, -1);
        }
        let mut text = pasted.replace("\r\n", "\n").replace('\r', "\n");
        // Block ids that resolve elsewhere would be duplicated (`((id))` is vault-wide): dropped,
        // unless this is the text of the last cut (a move).
        let freed = self.cut_ids_for(&text);
        text = self.without_taken_ids(&text, &freed, false);
        let r = row as usize;
        let shape = self.model.shape_at(r);
        let edit = shape.edit_text.clone();
        let from = blocktext::snap_to_character(&edit, from.max(0) as usize);
        let to = from.max(blocktext::snap_to_character(&edit, to.max(0) as usize));
        // Between the fence lines of code written in a text block the text goes in as code, as in
        // a code block (blank lines in it would split it into blocks otherwise).
        let text_block = (shape.view == BlockView::Text || shape.view == BlockView::Heading)
            && !super::inside_own_fence(
                &self.model.document().at(r).body,
                self.to_body_cursor(row, from as isize),
                self.to_body_cursor(row, to as isize),
            );
        let mut markdown = text.trim_end_matches('\n').to_owned();
        // One list item pasted into a text block brings its text, not its marker ("- - one").
        // Pasted over the whole text of a list item, a task or a code, table… item becomes that
        // block; over the whole text of a paragraph, the paragraph becomes that list item. A
        // numbered item only when it is this app's own copy: elsewhere "2025. rok" is more often
        // text than a list. (A marker's digits are ASCII: QChar::isDigit is the same there.)
        if text_block {
            let probe = BlockDocument::new(&markdown);
            let numbered =
                |e: &BlockEntry| e.prefix.trim().starts_with(|c: char| c.is_ascii_digit());
            if probe.count() == 1
                && probe.at(0).kind == BlockKind::ListItem
                && (!numbered(probe.at(0)) || self.is_own_copy(pasted))
            {
                let item = probe.at(0);
                let target_kind = self.model.document().at(r).kind;
                let whole = from == 0 && to == edit.len();
                let item_text = is_plain_text(item);
                if whole
                    && target_kind == BlockKind::ListItem
                    && (item.task_status.is_some() || !item_text)
                {
                    self.edit_body(row, &with_closed_fence(&item.body), -1);
                    let cursor = self.edit_text_at(row).len() as isize;
                    if self.editing_row() == row {
                        self.set_focus(&Focus::at(row, cursor), true);
                    }
                    return CaretResult::at(row, cursor);
                }
                let becomes_item =
                    whole && target_kind == BlockKind::Paragraph && shape.view == BlockView::Text;
                if !becomes_item && (item_text || !markdown.contains('\n')) {
                    markdown = blocktext::without_task_marker(item);
                    text = markdown.clone();
                }
            }
        }
        let paste_doc = BlockDocument::new(&markdown);
        // One block goes in as text — unless it is a code block, table… pasted between other text.
        let one_text_block = paste_doc.count() < 2
            && (paste_doc.is_empty()
                || is_plain_text(paste_doc.at(0))
                || (from == 0 && to == edit.len()));
        if !markdown.contains('\n') || !text_block || one_text_block {
            if text_block {
                text = markdown; // no trailing line breaks inside a text block
            }
            let cursor = self.replace_range(row, from as isize, to as isize, &text);
            // The caret counts in the text with the paste in it; the row's text may be another
            // now (a marker taken in, a fence closed): carried there as the C++'s number of
            // UTF-16 units is.
            let pasted = format!("{}{text}{}", &edit[..from], &edit[to..]);
            let cursor =
                super::carry_caret(&pasted, cursor.max(0) as usize, &self.edit_text_at(row))
                    as isize;
            if self.editing_row() == row {
                self.set_focus(&Focus::at(row, cursor), true);
            }
            return CaretResult::at(row, cursor);
        }
        let prefix = &edit[..from];
        let suffix = &edit[to..];
        let uid = self.uid_at(row);
        // Only plain text joins the text around the caret: a code block, table, quote… glued to it
        // ("a```js", "```bc") would no longer be one.
        let join_first = prefix.is_empty() || is_plain_text(paste_doc.at(0));
        let first_text = if join_first {
            format!("{prefix}{}", paste_doc.at(0).body)
        } else {
            prefix.to_owned()
        };
        self.begin_command();
        self.apply_op(|d| {
            let body = blocktext::body_with_edit_text(d.at(r), &first_text);
            d.set_body(r, &body)
        });
        let current = self.row_of(uid);
        let anchor = self.model.document().at(current as usize);
        let base_depth = anchor.depth;
        let into_list = anchor.kind == BlockKind::ListItem;
        let first_depth = paste_doc.at(0).depth;
        let mut last = current;
        for k in (if join_first { 1 } else { 0 })..paste_doc.count() {
            let e = paste_doc.at(k);
            let depth = base_depth + e.depth.saturating_sub(first_depth);
            let list_item = into_list || e.kind == BlockKind::ListItem;
            let body = with_closed_fence(&e.body);
            let res = self.apply_op(|d| d.insert_after(opt_row(last), &body, depth, list_item));
            if let Some(f) = res.focus {
                last = f as isize;
            }
        }
        let mut cursor = self.edit_text_at(last).len() as isize;
        if !suffix.is_empty() {
            let target = last as usize;
            if is_plain_text(self.model.document().at(target)) {
                let joined = format!("{}{suffix}", self.edit_text_at(last));
                self.apply_op(|d| {
                    let body = blocktext::body_with_edit_text(d.at(target), &joined);
                    d.set_body(target, &body)
                });
            } else {
                let depth = self.model.document().at(target).depth;
                let res = self.apply_op(|d| d.insert_after(Some(target), suffix, depth, into_list));
                if let Some(f) = res.focus {
                    last = f as isize;
                    cursor = 0;
                }
            }
        }
        let f = Focus::at(last, cursor);
        self.end_command(f.clone());
        self.set_focus(&f, true);
        CaretResult::at(f.row, f.cursor)
    }

    /// [`Self::paste_text`] of the AI in the editor's change, then editing at its end. The row
    /// edited (-1: nothing changed).
    pub fn paste_and_edit(&mut self, row: isize, from: isize, to: isize, text: &str) -> isize {
        let caret = self.paste_text(row, from, to, text);
        if caret.row >= 0 {
            self.start_editing(caret.row, caret.cursor);
        }
        caret.row
    }
}
