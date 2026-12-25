//! PageController: blocks inserted and deleted, templates, zoom and folding, inline insertions
//! (`pagecontroller.cpp`'s "Editing commands" after the tasks, "Zoom and folding", "Inline
//! insertions").

use std::collections::HashSet;

use brulion_markdown::{BlockDocument, BlockKind, TemplateVars};

use super::{ControllerEvent, Focus, PageController};
use crate::blocktext::{self, BlockView};
use crate::host::{ValueMap, map_str};

/// The weekly and monthly notes' settings of the host's vault configuration (as
/// `vaultConfigFromMap` reads them: their folders follow the journals folder).
pub(crate) fn periodic_settings_from_map(map: &ValueMap) -> brulion_periodic::PeriodicSettings {
    let mut s = brulion_periodic::PeriodicSettings::default();
    let journals = if map.contains_key("journalsFolder") {
        map_str(map, "journalsFolder")
    } else {
        "journals".into()
    };
    for (key, field) in [
        ("weeklyFileFormat", &mut s.weekly_file_format),
        ("weeklyTemplate", &mut s.weekly_template),
        ("monthlyFileFormat", &mut s.monthly_file_format),
        ("monthlyTemplate", &mut s.monthly_template),
    ] {
        if map.contains_key(key) {
            *field = map_str(map, key);
        }
    }
    s.weekly_folder = if map.contains_key("weeklyFolder") {
        map_str(map, "weeklyFolder")
    } else {
        journals.clone()
    };
    s.monthly_folder = if map.contains_key("monthlyFolder") {
        map_str(map, "monthlyFolder")
    } else {
        journals
    };
    s
}

fn line_count(s: &str) -> usize {
    brulion_text::split_lines(s).len()
}

impl PageController {
    /// Delete `row` with its children; the row that gets the caret (-1: none).
    pub fn delete_block(&mut self, row: isize) -> isize {
        if self.refuses_edit() || !self.valid_row(row) {
            return -1;
        }
        let was_zoom = row == self.zoom_block();
        let prev = self
            .model
            .previous_visible_row(row as usize)
            .map_or(-1, |p| p as isize);
        let editing_this = self.editing_row() == row;
        let had_selection = self.selected_uid != 0;
        self.begin_command();
        let r = row as usize;
        let res = self.apply_op(|d| d.remove(r, true));
        let mut focus_row = -1;
        if res.changed() {
            focus_row = if prev >= 0 {
                prev
            } else {
                match res.focus {
                    Some(f) if self.valid_row(f as isize) => f as isize,
                    _ => -1,
                }
            };
            if focus_row >= 0 && !self.is_visible(focus_row) {
                focus_row = self.model.first_visible_row().map_or(-1, |r| r as isize);
            }
        }
        let f = Focus::at(focus_row, -1);
        let after = if editing_this {
            f.clone()
        } else {
            self.current_focus()
        };
        self.end_command(after);
        if was_zoom {
            self.zoom_to(-1);
        }
        if editing_this {
            if focus_row >= 0 {
                self.set_focus(&f, true);
            } else {
                self.stop_editing();
            }
        }
        if had_selection && self.editing_row() < 0 {
            self.set_selected_row(focus_row);
        }
        self.sync_model();
        focus_row
    }

    /// A new block after `row` (-1: at the start) holding `body`; its row.
    pub fn insert_block_after(&mut self, row: isize, body: &str) -> isize {
        if self.refuses_edit() {
            return -1;
        }
        let row = if self.valid_row(row) { row } else { -1 };
        let (depth, list_item) = {
            let doc = self.model.document();
            let depth = if row >= 0 {
                doc.at(row as usize).depth
            } else {
                0
            };
            let list_item = !self.document_mode()
                || (row >= 0 && doc.at(row as usize).kind == BlockKind::ListItem);
            (depth, list_item)
        };
        self.begin_command();
        let at = if row >= 0 { Some(row as usize) } else { None };
        let res = self.apply_op(|d| d.insert_after(at, body, depth, list_item));
        let f = if res.changed() {
            self.focus_from_result(&res, row)
        } else {
            Focus::at(row, -1)
        };
        self.end_command(f.clone());
        if res.changed() {
            self.set_focus(&f, true);
        }
        self.sync_model();
        f.row
    }

    /// Markdown's blocks after the subtree of `row`, at the depth of `depth_row`; the first new
    /// row (-1: nothing inserted).
    pub fn insert_after_block(&mut self, row: isize, markdown: &str, depth_row: isize) -> isize {
        if self.refuses_edit() || !self.valid_row(row) {
            return -1;
        }
        let depth_row = if self.valid_row(depth_row) {
            depth_row
        } else {
            row
        };
        let text = markdown.replace("\r\n", "\n").replace('\r', "\n");
        let text = self.without_taken_ids(&text, &HashSet::new(), false);
        let inserted = BlockDocument::new(text.trim());
        if inserted.is_empty() {
            return -1;
        }
        let (base_depth, into_list, mut last) = {
            let doc = self.model.document();
            let anchor = doc.at(depth_row as usize);
            (
                anchor.depth,
                !self.document_mode() || anchor.kind == BlockKind::ListItem,
                doc.subtree_range(row as usize).unwrap().last(),
            )
        };
        let first_depth = inserted.at(0).depth;
        let mut first: isize = -1;
        self.begin_command();
        for k in 0..inserted.count() {
            let e = inserted.at(k);
            let depth = base_depth + e.depth.saturating_sub(first_depth);
            let list_item = into_list || e.kind == BlockKind::ListItem;
            let body = e.body.clone();
            let res = self.apply_op(|d| d.insert_after(Some(last), &body, depth, list_item));
            if let Some(f) = res.focus {
                last = f;
                if first < 0 {
                    first = f as isize;
                }
            }
        }
        let f = Focus::at(if first >= 0 { first } else { row }, -1);
        self.end_command(f);
        self.sync_model();
        first
    }

    /// An empty block to type into at the end (of the zoom); its row.
    pub fn append_empty_block(&mut self) -> isize {
        if self.refuses_edit() {
            return -1;
        }
        let zoom = self.zoom_block();
        if zoom >= 0 {
            let (last, zoom_depth, last_is_item) = {
                let doc = self.model.document();
                let last = doc.subtree_range(zoom as usize).unwrap().last();
                (
                    last,
                    doc.at(zoom as usize).depth,
                    doc.at(last).kind == BlockKind::ListItem,
                )
            };
            if last as isize != zoom && self.edit_text_at(last as isize).is_empty() && last_is_item
            {
                self.set_focus(&Focus::at(last as isize, 0), true);
                self.sync_model();
                return last as isize;
            }
            self.begin_command();
            let res = self.apply_op(|d| d.insert_after(Some(last), "", zoom_depth + 1, true));
            let f = self.focus_from_result(&res, last as isize);
            self.end_command(f.clone());
            self.set_focus(&f, true);
            self.sync_model();
            return f.row;
        }
        let last = self.model.count() as isize - 1;
        if last >= 0 && self.is_visible(last) && self.edit_text_at(last).is_empty() {
            let entry = self.model.document().at(last as usize);
            let paragraph_or_item =
                entry.kind == BlockKind::Paragraph || entry.kind == BlockKind::ListItem;
            let usable = if self.document_mode() {
                paragraph_or_item && self.model.shape_at(last as usize).view == BlockView::Text
            } else {
                entry.kind == BlockKind::ListItem && entry.depth == 0
            };
            if usable {
                self.set_focus(&Focus::at(last, 0), true);
                self.sync_model();
                return last;
            }
        }
        let list_item = !self.document_mode();
        self.begin_command();
        let at = if last >= 0 { Some(last as usize) } else { None };
        let res = self.apply_op(|d| d.insert_after(at, "", 0, list_item));
        let f = if res.changed() {
            self.focus_from_result(&res, last)
        } else {
            Focus::at(last, -1)
        };
        self.end_command(f.clone());
        self.set_focus(&f, true);
        self.sync_model();
        f.row
    }

    /// Markdown inserted after the top-level block of `row` (or in place of an empty `row`); the
    /// row that gets the caret.
    pub fn insert_markdown(&mut self, row: isize, markdown: &str) -> isize {
        if self.refuses_edit() {
            return -1;
        }
        let mut md = markdown.replace("\r\n", "\n");
        while md.ends_with('\n') {
            md.pop();
        }
        if md.is_empty() {
            return -1;
        }
        let editing = self.editing_uid;
        self.close_lone_fence(editing);
        let content = self.text();
        let (result, first_line) = {
            let doc = self.model.document();
            let eol = doc.eol().as_str();
            let lines = brulion_text::split_lines(&content);
            let md_eol = md.replace('\n', eol);
            let join = |from: usize, to: usize| -> String {
                let mut s = String::new();
                for line in lines.iter().take(to).skip(from) {
                    s.push_str(line.text);
                    s.push_str(line.eol.as_str());
                }
                s
            };
            if self.valid_row(row) && self.edit_text_at(row).trim().is_empty() {
                let start = doc.at(row as usize).line;
                let end = start + line_count(&doc.closed_source(row as usize));
                let last_eol = if end >= 1 && end - 1 < lines.len() {
                    lines[end - 1].eol.as_str()
                } else {
                    ""
                };
                (
                    format!(
                        "{}{}{}{}",
                        join(0, start),
                        md_eol,
                        last_eol,
                        join(end, lines.len())
                    ),
                    start,
                )
            } else {
                let mut top: isize = if self.valid_row(row) {
                    row
                } else {
                    self.model.count() as isize - 1
                };
                while top >= 0 && self.parent_of(top) >= 0 {
                    top = self.parent_of(top);
                }
                let last: isize = if top >= 0 {
                    doc.subtree_range(top as usize).unwrap().last() as isize
                } else {
                    -1
                };
                let insert_line = if ((last + 1) as usize) < doc.count() {
                    doc.at((last + 1) as usize).line
                } else {
                    lines.len()
                };
                let mut before = join(0, insert_line);
                if insert_line >= lines.len() && lines.last().is_some_and(|l| !l.text.is_empty()) {
                    before = content.clone();
                }
                if !before.is_empty() && !before.ends_with('\n') && !before.ends_with('\r') {
                    before.push_str(eol);
                }
                let list_after_list = md.starts_with("- ")
                    && last >= 0
                    && doc.at(last as usize).kind == BlockKind::ListItem;
                if !before.is_empty()
                    && !list_after_list
                    && !before.ends_with(&format!("{eol}{eol}"))
                {
                    before.push_str(eol);
                }
                let after = join(insert_line, lines.len());
                let gap = if after.is_empty() || after.starts_with(eol) || list_after_list {
                    ""
                } else {
                    eol
                };
                let first_line = line_count(&before).saturating_sub(1);
                (format!("{before}{md_eol}{eol}{gap}{after}"), first_line)
            }
        };
        let preview = BlockDocument::new(&result);
        let focus_row = preview.index_at_line(first_line).map_or(0, |r| r as isize);
        self.apply_text(&result, &Focus::at(focus_row, -1));
        self.sync_model();
        focus_row
    }

    fn template_context(&self, template_path: &str, date: brulion_dates::Date) -> ValueMap {
        use brulion_markdown::Value;
        let mut context = ValueMap::new();
        context.insert("page".into(), Value::String(self.title()));
        context.insert("path".into(), Value::String(self.path.clone()));
        context.insert("date".into(), Value::String(brulion_dates::iso_date(date)));
        context.insert("template".into(), Value::String(template_path.to_owned()));
        context
    }

    fn filled_template(
        &self,
        tpl: &str,
        template_path: &str,
        now: jiff::civil::DateTime,
        end: Option<brulion_dates::Date>,
    ) -> String {
        let host = self.host.clone();
        let context = self.template_context(template_path, now.date());
        let variable = move |extension: &str, name: &str, arguments: &str| {
            host.as_ref()
                .and_then(|h| h.template_variable(extension, name, arguments, &context))
        };
        let title = self.title();
        let vars = TemplateVars {
            now,
            title: &title,
            locale: self.locale,
            end,
            variable: Some(&variable),
        };
        brulion_markdown::apply_template(tpl, &vars).text
    }

    /// The template at `template_path` filled and inserted (see [`Self::insert_markdown`]).
    pub fn insert_template(&mut self, row: isize, template_path: &str) -> isize {
        if self.refuses_edit() {
            return -1;
        }
        let Some(host) = self.host.clone() else {
            return -1;
        };
        let Some(tpl) = host.read(template_path) else {
            return -1;
        };
        let filled = self.filled_template(&tpl, template_path, self.current_date_time(), None);
        self.insert_markdown(row, &filled)
    }

    /// A new page started from a template (no undo step, nothing to save until changed); the
    /// row to type into.
    pub fn start_new_page(&mut self, template_path: &str) -> isize {
        if self.refuses_edit() {
            return -1;
        }
        if self.host.is_none()
            || !self.loaded
            || self.exists
            || self.source_mode
            || self.conflict
            || self.model.count() > 0
            || self.dirty
            || template_path.trim().is_empty()
        {
            return self.append_empty_block();
        }
        let host = self.host.clone().unwrap();
        let normalized = brulion_util::paths::normalize(template_path);
        let Some(tpl) = host.read(&normalized) else {
            return self.append_empty_block();
        };
        let mut now = self.current_date_time();
        let mut end = None;
        let map = host.vault_config();
        let config = blocktext::markdown_vault_config(&blocktext::vault_config_from_map(&map));
        if let Some(day) = brulion_markdown::journal_date_from_path(&self.path, &config) {
            now = day.to_datetime(now.time());
        } else if let Some(period) =
            brulion_periodic::periodic_note_from_path(&self.path, &periodic_settings_from_map(&map))
        {
            now = period.start.to_datetime(now.time());
            end = brulion_periodic::period_end(period.period, period.start);
        }
        let filled = self.filled_template(&tpl, &normalized, now, end);
        if filled.trim().is_empty() {
            return self.append_empty_block();
        }
        self.model.reset_content(&filled);
        self.sync_model();
        self.resolve_mode(true, None);
        let mut row: isize = -1;
        for r in 0..self.model.count() {
            if self.model.document().at(r).kind == BlockKind::ListItem
                && self.model.shape_at(r).view == BlockView::Text
                && self.model.edit_text_at(r).trim().is_empty()
                && self.model.is_row_visible(r)
            {
                row = r as isize;
                break;
            }
        }
        if row < 0 {
            let last = self.model.count() as isize - 1;
            let list_item = !self.document_mode();
            let at = if last >= 0 { Some(last as usize) } else { None };
            let res = self.model.apply(|d| d.insert_after(at, "", 0, list_item));
            self.sync_model();
            row = if res.changed() {
                self.focus_from_result(&res, last).row
            } else {
                last
            };
        }
        self.saved_text = self.text();
        if let Some(u) = &mut self.undo
            && u.clear().is_some()
        {
            self.events.push(ControllerEvent::UndoStateChanged);
        }
        self.undo_generation += 1;
        self.typing_open = false;
        self.stop_save_timer();
        self.set_dirty(false);
        self.update_title_row();
        self.emit(ControllerEvent::FoldStateChanged);
        row
    }

    // --- Zoom and folding ---------------------------------------------------------------------

    pub fn zoom_into(&mut self, row: isize) {
        if !self.valid_row(row) || self.document_mode() {
            return;
        }
        let uid = self.uid_at(row);
        self.model.set_zoom_uid(uid);
        self.sync_model();
        let editing = self.editing_row();
        if editing >= 0 && !self.is_visible(editing) {
            self.stop_editing();
        }
        self.clear_selection();
        self.emit(ControllerEvent::ZoomChanged);
        self.sync_model();
    }

    pub fn zoom_out(&mut self) {
        let zoom = self.zoom_block();
        if zoom < 0 {
            return;
        }
        let parent = self.parent_of(zoom);
        self.zoom_to(parent);
    }

    pub fn zoom_to(&mut self, row: isize) {
        self.set_zoom_row(row);
        let editing = self.editing_row();
        let mut unfolded = false;
        if editing >= 0 && !self.is_visible(editing) {
            let zoom = self.zoom_block();
            let (first, last) = if zoom >= 0 {
                let r = self.model.document().subtree_range(zoom as usize).unwrap();
                (r.first as isize, r.last() as isize)
            } else {
                (0, self.model.count() as isize - 1)
            };
            if editing >= first && editing <= last {
                let mut p = self.parent_of(editing);
                while p >= 0 && p != zoom {
                    if self.is_collapsed(p) {
                        self.model.set_collapsed(p as usize, false);
                        unfolded = true;
                    }
                    p = self.parent_of(p);
                }
                self.sync_model();
            }
            if !self.is_visible(editing) {
                self.stop_editing();
            }
        }
        self.emit(ControllerEvent::ZoomChanged);
        if unfolded {
            self.update_selection();
            self.emit(ControllerEvent::FoldStateChanged);
        }
        self.sync_model();
    }

    /// The zoom breadcrumb's entries (`breadcrumbItems`, ZoomBreadcrumb): the page `page_title`,
    /// then each of `crumbs`' titles ([`PageController::breadcrumb`]), "…" for one without a title.
    pub fn breadcrumb_items(&self, page_title: &str, crumbs: &[(isize, String)]) -> Vec<String> {
        let mut out = vec![page_title.to_owned()];
        out.extend(crumbs.iter().map(|(_, title)| {
            if title.is_empty() {
                "…".to_owned()
            } else {
                title.clone()
            }
        }));
        out
    }

    /// The row of [`PageController::breadcrumb`]'s entry `i` (-1 out of range; `breadcrumbRow`).
    pub fn breadcrumb_row(&self, i: isize) -> isize {
        let crumbs = self.breadcrumb();
        if i >= 0 && (i as usize) < crumbs.len() {
            crumbs[i as usize].0
        } else {
            -1
        }
    }

    pub(crate) fn set_zoom_row(&mut self, row: isize) {
        let uid = if self.valid_row(row) {
            self.uid_at(row)
        } else {
            0
        };
        if uid != self.model.zoom_uid() {
            self.clear_selection();
        }
        self.model.set_zoom_uid(uid);
        self.sync_model();
    }

    pub fn toggle_fold(&mut self, row: isize) {
        if !self.valid_row(row) || self.document_mode() {
            return;
        }
        let folded = !self.is_collapsed(row);
        self.set_folded(row, folded);
    }

    pub fn set_folded(&mut self, row: isize, folded: bool) {
        if !self.valid_row(row)
            || self.document_mode()
            || !self.model.document().has_children(row as usize)
            || self.is_collapsed(row) == folded
        {
            return;
        }
        self.model.set_collapsed(row as usize, folded);
        self.sync_model();
        let editing = self.editing_row();
        if folded && editing >= 0 && !self.is_visible(editing) {
            self.set_focus(&Focus::at(row, -1), true);
        }
        self.update_selection();
        self.emit(ControllerEvent::FoldStateChanged);
        self.sync_model();
    }

    pub fn fold_all(&mut self, folded: bool) {
        if self.document_mode() {
            return;
        }
        let mut uids = HashSet::new();
        if folded {
            let doc = self.model.document();
            for i in 0..doc.count() {
                if doc.has_children(i) {
                    uids.insert(doc.at(i).uid);
                }
            }
        }
        self.model.set_collapsed_uids(uids);
        self.sync_model();
        let editing = self.editing_row();
        if editing >= 0 && !self.is_visible(editing) {
            self.stop_editing();
        }
        self.update_selection();
        self.emit(ControllerEvent::FoldStateChanged);
        self.sync_model();
    }

    /// Fold the blocks starting on `lines` (the shell's stored fold state).
    pub fn set_fold_state(&mut self, lines: &[usize]) {
        let mut uids = HashSet::new();
        {
            let doc = self.model.document();
            for &line in lines {
                if let Some(i) = doc.index_at_line(line)
                    && doc.at(i).line == line
                    && doc.has_children(i)
                {
                    uids.insert(doc.at(i).uid);
                }
            }
        }
        self.model.set_collapsed_uids(uids);
        self.sync_model();
        self.update_selection();
        self.emit(ControllerEvent::FoldStateChanged);
        self.sync_model();
    }

    /// Show `row`: the zoom ends when it is outside, the folds over it open.
    pub fn reveal(&mut self, row: isize) {
        if !self.valid_row(row) || self.is_visible(row) {
            return;
        }
        let zoom = self.zoom_block();
        if zoom >= 0 {
            let range = self.model.document().subtree_range(zoom as usize).unwrap();
            if (row as usize) < range.first || row as usize > range.last() {
                self.set_zoom_row(-1);
                self.emit(ControllerEvent::ZoomChanged);
            }
        }
        let mut p = self.parent_of(row);
        while p >= 0 {
            if self.is_collapsed(p) {
                self.model.set_collapsed(p as usize, false);
            }
            p = self.parent_of(p);
        }
        self.sync_model();
        self.update_selection();
        self.emit(ControllerEvent::FoldStateChanged);
    }

    /// The row of the block starting at or covering `line`.
    pub fn row_of_line(&self, line: usize) -> isize {
        self.model
            .document()
            .index_at_line(line)
            .map_or(-1, |r| r as isize)
    }

    pub fn row_of_block_id(&self, block_id: &str) -> isize {
        if block_id.is_empty() {
            return -1;
        }
        let doc = self.model.document();
        (0..doc.count())
            .find(|&i| doc.at(i).block_id == block_id)
            .map_or(-1, |i| i as isize)
    }

    pub fn next_visible_row(&self, row: isize) -> isize {
        self.model.next_visible_row(row).map_or(-1, |r| r as isize)
    }

    pub fn previous_visible_row(&self, row: isize) -> isize {
        if row < 0 {
            return -1;
        }
        self.model
            .previous_visible_row(row as usize)
            .map_or(-1, |r| r as isize)
    }

    pub fn last_visible_row(&self) -> isize {
        self.model.last_visible_row().map_or(-1, |r| r as isize)
    }

    // --- Inline insertions ---------------------------------------------------------------------

    /// `token` inserted at `cursor` of `row`'s edit text with spaces around it as needed; the
    /// caret after it.
    pub fn insert_token(&mut self, row: isize, cursor: isize, token: &str) -> isize {
        if self.refuses_edit() {
            return -1;
        }
        if !self.valid_row(row) {
            return cursor;
        }
        let edit = self.edit_text_at(row);
        let at = if cursor < 0 {
            edit.len()
        } else {
            blocktext::snap_to_character(&edit, cursor as usize)
        };
        let (updated, new_cursor) = blocktext::insert_token_at(&edit, at, token);
        let body = blocktext::body_with_edit_text(self.model.document().at(row as usize), &updated);
        self.edit_body(row, &body, new_cursor as isize);
        self.sync_model();
        new_cursor as isize
    }

    /// `from..to` of `row`'s edit text replaced by `replacement`; the caret after it.
    pub fn replace_range(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        replacement: &str,
    ) -> isize {
        if self.refuses_edit() {
            return -1;
        }
        if !self.valid_row(row) {
            return from;
        }
        let edit = self.edit_text_at(row);
        let from = blocktext::snap_to_character(&edit, from.max(0) as usize);
        let to = from.max(blocktext::snap_to_character(&edit, to.max(0) as usize));
        let updated = format!("{}{}{}", &edit[..from], replacement, &edit[to..]);
        let cursor = (from + replacement.len()) as isize;
        let body = blocktext::body_with_edit_text(self.model.document().at(row as usize), &updated);
        self.edit_body(row, &body, cursor);
        self.sync_model();
        cursor
    }

    /// `fragment` at `from..to` of `row`'s body (or wherever it is now) replaced by `text`.
    pub fn replace_encrypted_fragment(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        fragment: &str,
        text: &str,
    ) -> bool {
        if self.refuses_edit() || !self.valid_row(row) || fragment.is_empty() {
            return false;
        }
        let body = self.model.document().at(row as usize).body.clone();
        let fits = from >= 0
            && to as usize <= body.len()
            && from <= to
            && body.get(from as usize..to as usize) == Some(fragment);
        let at = if fits {
            from as usize
        } else {
            match body.find(fragment) {
                Some(a) => a,
                None => return false,
            }
        };
        let updated = format!("{}{}{}", &body[..at], text, &body[at + fragment.len()..]);
        self.edit_body(row, &updated, -2);
        self.sync_model();
        true
    }
}
