//! PageController: the block selection (`pagecontroller_selection.cpp`, docs/UI.md "Selecting and
//! copying"): its state — two ends of a range of visible rows, or blocks picked one by one, all
//! of it uids — and the ids a paste keeps.
//!
//! # Differences
//!
//! * The C++'s process-wide "last cut" and "last copied" are thread-local here (the editor lives
//!   on one thread); a cut's source page is asked for its ids again only when it is this page —
//!   another page that cut them is asked through its saved file (the C++ asks the other page
//!   while it is open).

// (Items the streams porting the rest of the controller use: dead until their merge.)
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::HashSet;

use brulion_markdown::{BlockDocument, BlockKind, RowRange};

use super::PageController;

/// The text of the last cut in this app and the block ids it took away.
#[derive(Debug, Default, Clone)]
pub(crate) struct LastCut {
    pub text: String,
    pub ids: HashSet<String>,
    pub source: u64,
    pub path: String,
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
    pub(crate) fn record_cut(&self, text: &str, ids: HashSet<String>) {
        LAST_CUT.with(|c| {
            *c.borrow_mut() = LastCut {
                text: normalized_paste(text),
                ids,
                source: self.id,
                path: self.path.clone(),
            };
        });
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
