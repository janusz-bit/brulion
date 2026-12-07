//! Conflict resolution view model (`src/app/io/conflictresolver.{h,cpp}`).
//!
//! Pure helpers [`pick_merge_base`] and [`merge_hunks_for_view`] plus the [`ConflictResolver`]
//! state machine covering text 3-way merge, Excalidraw drawings union (including Obsidian plugin
//! `.excalidraw.md` surrounding notes), JSON Canvas merge, binary conflicts, and staleness checks.

use std::collections::HashSet;

use brulion_canvas as canvas;
use brulion_drawing::drawingfile::{read_drawing_file, reads_back, write_drawing_file};
use brulion_drawing::merge as drawing_merge;
use brulion_drawing::model::editable as drawing_editable;
use brulion_drawing::svgwrite::SvgOptions;
use brulion_qt::from_utf8;
use brulion_sync::merge::{MergeHunk, MergeResult, merge3, split_text};
use brulion_tr::tr;
use brulion_vault::types::ChangeSource;

use crate::host::{WorkspaceHost, data_size_text, format_date_time_minutes};

const MAX_BASE_CANDIDATES: usize = 30;

/// Kind of a conflicted file (`ConflictResolver::kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConflictKind {
    #[default]
    Unknown,
    Text,
    Image,
    Drawing,
    Canvas,
    Binary,
}

impl ConflictKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ConflictKind::Unknown => "",
            ConflictKind::Text => "text",
            ConflictKind::Image => "image",
            ConflictKind::Drawing => "drawing",
            ConflictKind::Canvas => "canvas",
            ConflictKind::Binary => "binary",
        }
    }

    pub fn from_str_name(name: &str) -> Self {
        match name {
            "text" => ConflictKind::Text,
            "image" => ConflictKind::Image,
            "drawing" => ConflictKind::Drawing,
            "canvas" => ConflictKind::Canvas,
            "binary" => ConflictKind::Binary,
            _ => ConflictKind::Unknown,
        }
    }
}

/// Summary row of a listed conflict copy (used for detecting external disappearance).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConflictSummary {
    pub original: String,
    pub copy: String,
    pub title: String,
    pub time: String,
    pub device: String,
    pub source: String,
}

/// Detailed conflict descriptor returned by [`ConflictSyncHost::conflict_details`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConflictDetails {
    pub original: String,
    pub copy: String,
    pub title: String,
    pub time: String,
    pub device: String,
    pub source: String,
    pub kind: ConflictKind,
    pub original_exists: Option<bool>,
    pub ours: String,
    pub theirs: String,
}

/// Narrow sync host seam used by [`ConflictResolver`].
pub trait ConflictSyncHost {
    fn conflicts(&self) -> Vec<ConflictSummary>;
    fn conflict_details(&self, copy_path: &str) -> Option<ConflictDetails>;
    fn discard_conflict_copy(&mut self, copy_path: &str) -> bool;
    fn resolve_conflict(&mut self, original: &str, copy: &str, text: &str) -> bool;
    fn resolve_conflict_bytes(
        &mut self,
        original: &str,
        copy: &str,
        bytes: &[u8],
        trash_copy: bool,
    ) -> bool;
}

/// One hunk prepared for the conflict merge UI ([`merge_hunks_for_view`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeViewHunk {
    Same { text: String, lines: usize },
    Conflict { ours: String, theirs: String },
}

/// Events emitted by [`ConflictResolver`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictEvent {
    Changed,
    Resolved(String),
    Updated(String),
    Failed(String),
}

fn non_blank_lines(text: &str) -> Vec<String> {
    split_text(text)
        .lines
        .into_iter()
        .filter(|line| !line.trim().is_empty())
        .collect()
}

fn line_set(text: &str) -> HashSet<String> {
    non_blank_lines(text).into_iter().collect()
}

/// Equal apart from line endings (`\r\n` vs `\n`).
fn same_text(a: &str, b: &str) -> bool {
    let sa = split_text(a);
    let sb = split_text(b);
    sa.lines == sb.lines && sa.final_newline == sb.final_newline
}

/// Pick the best common ancestor for `ours` and `theirs` from `candidates` (newest first).
///
/// Rejects candidates that are empty or lose more than half their non-blank lines on either side,
/// and picks the highest `common - missing_ours - missing_theirs` score (ties favour the newer
/// candidate, i.e. earlier index).
pub fn pick_merge_base(candidates: &[String], ours: &str, theirs: &str) -> Option<usize> {
    let mine = line_set(ours);
    let other = line_set(theirs);
    let mut best: Option<usize> = None;
    let mut best_score: isize = 0;

    for (i, candidate) in candidates.iter().enumerate() {
        let lines = non_blank_lines(candidate);
        if lines.is_empty() {
            continue;
        }
        let mut common: isize = 0;
        let mut missing_mine: isize = 0;
        let mut missing_other: isize = 0;
        for line in &lines {
            let in_mine = mine.contains(line);
            let in_other = other.contains(line);
            if in_mine && in_other {
                common += 1;
            }
            if !in_mine {
                missing_mine += 1;
            }
            if !in_other {
                missing_other += 1;
            }
        }
        let n = lines.len() as isize;
        if common == 0 || 2 * missing_mine > n || 2 * missing_other > n {
            continue;
        }
        let score = common - missing_mine - missing_other;
        if best.is_none() || score > best_score {
            best = Some(i);
            best_score = score;
        }
    }
    best
}

/// Turn `merge3` hunks into view blocks whose concatenation equals the chosen text.
pub fn merge_hunks_for_view(result: &MergeResult, ours: &str, theirs: &str) -> Vec<MergeViewHunk> {
    let mine = split_text(ours);
    let other = split_text(theirs);
    let merged = split_text(&result.text);
    let eol = if !mine.eol.is_empty() {
        mine.eol
    } else if !other.eol.is_empty() {
        other.eol
    } else {
        "\n"
    };
    let join = |lines: &[String], final_newline: bool| -> String {
        let mut text = lines.join(eol);
        if final_newline && !lines.is_empty() {
            text.push_str(eol);
        }
        text
    };

    let mut last: Option<usize> = None;
    for (i, hunk) in result.hunks.iter().enumerate() {
        let keeps = match hunk {
            MergeHunk::Conflict { .. } => true,
            MergeHunk::Ok(lines) => !lines.is_empty(),
        };
        if keeps {
            last = Some(i);
        }
    }

    let mut out = Vec::new();
    for (i, hunk) in result.hunks.iter().enumerate() {
        let newline = Some(i) != last || merged.final_newline;
        match hunk {
            MergeHunk::Conflict { local, remote, .. } => {
                out.push(MergeViewHunk::Conflict {
                    ours: join(local, newline),
                    theirs: join(remote, newline),
                });
            }
            MergeHunk::Ok(lines) if !lines.is_empty() => {
                out.push(MergeViewHunk::Same {
                    text: join(lines, newline),
                    lines: lines.len(),
                });
            }
            MergeHunk::Ok(_) => {}
        }
    }
    out
}

#[derive(Debug, Clone, Default)]
struct LoadedConflict {
    conflict: Option<ConflictDetails>,
    original_exists: bool,
    ours: String,
    theirs: String,
    ours_bytes: Vec<u8>,
    theirs_bytes: Vec<u8>,
    ours_size: i64,
    theirs_size: i64,
    ours_size_text: String,
    theirs_size_text: String,
    identical: bool,
    copy_is_older: bool,
    has_base: bool,
    base: String,
    base_when: String,
    clean: bool,
    collisions: usize,
    merged: String,
    hunks: Vec<MergeViewHunk>,
    can_merge_drawings: bool,
    merged_bytes: Vec<u8>,
    drawing_counts: Option<drawing_merge::MergeCounts>,
    notes_differ: bool,
    notes_only: bool,
    ours_notes: String,
    theirs_notes: String,
    can_merge_canvases: bool,
    canvas_counts: Option<canvas::MergeCounts>,
}

/// View model for resolving one sync conflict copy (`ConflictResolver`).
#[derive(Debug, Default)]
pub struct ConflictResolver {
    copy: String,
    loaded: LoadedConflict,
    events: Vec<ConflictEvent>,
}

impl ConflictResolver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn copy(&self) -> &str {
        &self.copy
    }

    pub fn set_copy(
        &mut self,
        copy: &str,
        workspace: Option<&dyn WorkspaceHost>,
        sync: Option<&dyn ConflictSyncHost>,
    ) {
        if self.copy == copy {
            return;
        }
        self.copy = copy.to_owned();
        self.reload(workspace, sync);
    }

    /// React to `conflictsChanged` from sync: clears the active copy if it disappeared.
    pub fn on_conflicts_changed(
        &mut self,
        workspace: Option<&dyn WorkspaceHost>,
        sync: Option<&dyn ConflictSyncHost>,
    ) {
        if self.copy.is_empty() {
            return;
        }
        let Some(sync_host) = sync else {
            return;
        };
        let listed = sync_host.conflicts().iter().any(|c| c.copy == self.copy);
        if !listed {
            self.set_copy("", workspace, sync);
        }
    }

    pub fn reload(
        &mut self,
        workspace: Option<&dyn WorkspaceHost>,
        sync: Option<&dyn ConflictSyncHost>,
    ) {
        self.loaded = LoadedConflict::default();
        self.load(workspace, sync);
        self.events.push(ConflictEvent::Changed);
    }

    pub fn loaded(&self) -> bool {
        self.loaded.conflict.is_some()
    }

    pub fn conflict(&self) -> Option<&ConflictDetails> {
        self.loaded.conflict.as_ref()
    }

    pub fn kind(&self) -> ConflictKind {
        self.loaded
            .conflict
            .as_ref()
            .map_or(ConflictKind::Unknown, |c| c.kind)
    }

    pub fn is_text(&self) -> bool {
        self.kind() == ConflictKind::Text
    }

    pub fn is_image(&self) -> bool {
        self.kind() == ConflictKind::Image
    }

    pub fn is_drawing(&self) -> bool {
        self.kind() == ConflictKind::Drawing
    }

    pub fn is_canvas(&self) -> bool {
        self.kind() == ConflictKind::Canvas
    }

    pub fn original_exists(&self) -> bool {
        self.loaded.original_exists
    }

    pub fn ours(&self) -> &str {
        &self.loaded.ours
    }

    pub fn theirs(&self) -> &str {
        &self.loaded.theirs
    }

    pub fn ours_bytes(&self) -> &[u8] {
        &self.loaded.ours_bytes
    }

    pub fn theirs_bytes(&self) -> &[u8] {
        &self.loaded.theirs_bytes
    }

    pub fn merged_bytes(&self) -> &[u8] {
        &self.loaded.merged_bytes
    }

    pub fn ours_size(&self) -> i64 {
        self.loaded.ours_size
    }

    pub fn theirs_size(&self) -> i64 {
        self.loaded.theirs_size
    }

    pub fn ours_size_text(&self) -> &str {
        if self.loaded() {
            &self.loaded.ours_size_text
        } else {
            ""
        }
    }

    pub fn theirs_size_text(&self) -> &str {
        if self.loaded() {
            &self.loaded.theirs_size_text
        } else {
            ""
        }
    }

    pub fn identical(&self) -> bool {
        self.loaded.identical
    }

    pub fn copy_is_older(&self) -> bool {
        self.loaded.copy_is_older
    }

    pub fn has_base(&self) -> bool {
        self.loaded.has_base
    }

    pub fn base(&self) -> &str {
        &self.loaded.base
    }

    pub fn base_when(&self) -> &str {
        &self.loaded.base_when
    }

    pub fn clean(&self) -> bool {
        self.loaded.clean
    }

    pub fn collisions(&self) -> usize {
        self.loaded.collisions
    }

    pub fn merged(&self) -> &str {
        &self.loaded.merged
    }

    pub fn hunks(&self) -> &[MergeViewHunk] {
        &self.loaded.hunks
    }

    pub fn can_merge_drawings(&self) -> bool {
        self.loaded.can_merge_drawings
    }

    pub fn drawing_counts(&self) -> Option<drawing_merge::MergeCounts> {
        self.loaded.drawing_counts
    }

    pub fn notes_differ(&self) -> bool {
        self.loaded.notes_differ
    }

    pub fn notes_only(&self) -> bool {
        self.loaded.notes_only
    }

    pub fn ours_notes(&self) -> &str {
        &self.loaded.ours_notes
    }

    pub fn theirs_notes(&self) -> &str {
        &self.loaded.theirs_notes
    }

    pub fn can_merge_canvases(&self) -> bool {
        self.loaded.can_merge_canvases
    }

    pub fn canvas_counts(&self) -> Option<canvas::MergeCounts> {
        self.loaded.canvas_counts
    }

    pub fn take_events(&mut self) -> Vec<ConflictEvent> {
        std::mem::take(&mut self.events)
    }

    // ---- loading -------------------------------------------------------------------------------

    fn load(&mut self, workspace: Option<&dyn WorkspaceHost>, sync: Option<&dyn ConflictSyncHost>) {
        let (Some(ws), Some(sync_host)) = (workspace, sync) else {
            return;
        };
        if !ws.is_open() || self.copy.is_empty() {
            return;
        }
        let Some(mut details) = sync_host.conflict_details(&self.copy) else {
            return;
        };
        let original = details.original.clone();
        let copy = details.copy.clone();
        let original_exists = details
            .original_exists
            .unwrap_or_else(|| ws.exists(&original));
        details.original_exists = Some(original_exists);
        self.loaded.original_exists = original_exists;

        if let Some(size) = ws.file_size(&original) {
            self.loaded.ours_size = size;
        }
        if let Some(size) = ws.file_size(&copy) {
            self.loaded.theirs_size = size;
        }
        let locale = ws.ui_locale();
        self.loaded.ours_size_text = data_size_text(self.loaded.ours_size, locale);
        self.loaded.theirs_size_text = data_size_text(self.loaded.theirs_size, locale);

        let ours = std::mem::take(&mut details.ours);
        let theirs = std::mem::take(&mut details.theirs);
        self.loaded.conflict = Some(details);

        if self.is_drawing() {
            self.load_drawings(ws, &original, &copy, original_exists);
            return;
        }
        if self.is_canvas() {
            self.loaded.ours = ours;
            self.loaded.theirs = theirs;
            if original_exists {
                self.load_canvases(ws, &original);
            }
            return;
        }
        if !self.is_text() {
            if self.loaded.ours_size == self.loaded.theirs_size && original_exists {
                self.loaded.identical = ws.read_binary(&original) == ws.read_binary(&copy);
            }
            return;
        }

        self.loaded.ours = ours.clone();
        self.loaded.theirs = theirs.clone();
        self.loaded.identical = same_text(&ours, &theirs);
        if self.loaded.identical {
            return;
        }

        let mut candidates: Vec<String> = Vec::new();
        let mut times: Vec<i64> = Vec::new();
        for entry in ws.list_history(&original) {
            if candidates.len() >= MAX_BASE_CANDIDATES {
                break;
            }
            let Some(text) = ws.read_history(&entry.id) else {
                continue;
            };
            if same_text(&text, &ours) {
                continue;
            }
            if same_text(&text, &theirs) {
                self.loaded.copy_is_older = true;
                continue;
            }
            candidates.push(text);
            times.push(entry.time_ms);
        }
        let Some(index) = pick_merge_base(&candidates, &ours, &theirs) else {
            return;
        };
        self.loaded.has_base = true;
        self.loaded.base = candidates[index].clone();
        self.loaded.base_when = format_date_time_minutes(ws.local_time_from_ms(times[index]));
        let merged = merge3(&self.loaded.base, &ours, &theirs);
        self.loaded.hunks = merge_hunks_for_view(&merged, &ours, &theirs);
        self.loaded.clean = merged.clean;
        self.loaded.merged = merged.text;
        self.loaded.collisions = merged
            .hunks
            .iter()
            .filter(|h| matches!(h, MergeHunk::Conflict { .. }))
            .count();
    }

    fn load_drawings(
        &mut self,
        ws: &dyn WorkspaceHost,
        original: &str,
        copy: &str,
        original_exists: bool,
    ) {
        self.loaded.theirs_bytes = ws.read_binary(copy).unwrap_or_default();
        if !original_exists {
            return;
        }
        self.loaded.ours_bytes = ws.read_binary(original).unwrap_or_default();
        self.loaded.identical = self.loaded.ours_bytes == self.loaded.theirs_bytes;

        let Ok(mine) = read_drawing_file(&self.loaded.ours_bytes) else {
            return;
        };
        let Ok(other) = read_drawing_file(&self.loaded.theirs_bytes) else {
            return;
        };
        let keeps_notes = drawing_merge::keeps_markdown_of(&mine, &other);
        if !self.loaded.identical {
            self.loaded.identical = drawing_merge::same_drawing(&mine.drawing, &other.drawing)
                && keeps_notes
                && drawing_merge::keeps_markdown_of(&other, &mine);
        }
        let contained = !self.loaded.identical
            && drawing_merge::contains_drawing(&mine.drawing, &other.drawing);
        self.loaded.copy_is_older = contained && keeps_notes;
        self.loaded.notes_differ = !self.loaded.identical && !keeps_notes;
        if self.loaded.notes_differ {
            self.loaded.ours_notes = from_utf8(&drawing_merge::markdown_around_scene(&mine));
            self.loaded.theirs_notes = from_utf8(&drawing_merge::markdown_around_scene(&other));
        }

        let mergeable = mine.format == other.format
            && mine.writable
            && drawing_editable(&mine.drawing)
            && drawing_editable(&other.drawing);
        let merged = if mergeable {
            drawing_merge::merge(
                &drawing_merge::MergeBase::default(),
                &other.drawing,
                mine.drawing.clone(),
            )
        } else {
            brulion_drawing::Drawing::default()
        };
        self.loaded.notes_only = self.loaded.notes_differ
            && (contained || (mergeable && drawing_merge::same_drawing(&merged, &mine.drawing)));
        if self.loaded.notes_only || !mergeable {
            return;
        }
        let now = ws.now_utc_ms();
        if !reads_back(&mine, &merged, now) {
            return;
        }
        let bytes = write_drawing_file(&mine, &merged, now, &SvgOptions::default());
        if bytes.is_empty() {
            return;
        }
        self.loaded.merged_bytes = bytes;
        self.loaded.can_merge_drawings = true;
        self.loaded.drawing_counts = Some(drawing_merge::merge_counts(
            &mine.drawing,
            &other.drawing,
            &merged,
        ));
    }

    fn load_canvases(&mut self, ws: &dyn WorkspaceHost, original: &str) {
        let Ok(mine) = canvas::read_canvas(&self.loaded.ours) else {
            self.loaded.identical = same_text(&self.loaded.ours, &self.loaded.theirs);
            return;
        };
        let Ok(other) = canvas::read_canvas(&self.loaded.theirs) else {
            self.loaded.identical = same_text(&self.loaded.ours, &self.loaded.theirs);
            return;
        };
        self.loaded.identical = mine.same_content(&other);
        if self.loaded.identical {
            return;
        }

        let mut candidates: Vec<String> = Vec::new();
        let mut times: Vec<i64> = Vec::new();
        for entry in ws.list_history(original) {
            if candidates.len() >= MAX_BASE_CANDIDATES {
                break;
            }
            let Some(text) = ws.read_history(&entry.id) else {
                continue;
            };
            if same_text(&text, &self.loaded.ours) || canvas::read_canvas(&text).is_err() {
                continue;
            }
            candidates.push(text);
            times.push(entry.time_ms);
        }
        let mut base: Option<canvas::Canvas> = None;
        if let Some(index) = pick_merge_base(&candidates, &self.loaded.ours, &self.loaded.theirs)
            && let Ok(parsed_base) = canvas::read_canvas(&candidates[index])
        {
            self.loaded.has_base = true;
            self.loaded.base = candidates[index].clone();
            self.loaded.base_when = format_date_time_minutes(ws.local_time_from_ms(times[index]));
            base = Some(parsed_base);
        }

        let merged = canvas::merge(base.as_ref(), &other, &mine);
        self.loaded.copy_is_older = merged.same_content(&mine);
        self.loaded.merged = canvas::write_canvas(&merged);
        self.loaded.can_merge_canvases =
            !self.loaded.copy_is_older && canvas::read_canvas(&self.loaded.merged).is_ok();
        self.loaded.canvas_counts = Some(canvas::merge_counts(&mine, &other, &merged));
    }

    // ---- actions -------------------------------------------------------------------------------

    fn finish(
        &mut self,
        ok: bool,
        message: String,
        workspace: Option<&dyn WorkspaceHost>,
        sync: Option<&dyn ConflictSyncHost>,
    ) -> bool {
        if !ok {
            self.events.push(ConflictEvent::Failed(message));
            return false;
        }
        self.copy.clear();
        self.reload(workspace, sync);
        self.events.push(ConflictEvent::Resolved(message));
        true
    }

    fn unchanged_since_loaded(
        &mut self,
        workspace: &dyn WorkspaceHost,
        sync: &dyn ConflictSyncHost,
    ) -> bool {
        let Some(conflict) = self.loaded.conflict.clone() else {
            return false;
        };
        let unchanged = if !self.is_drawing() {
            sync.conflict_details(&self.copy)
                .is_some_and(|cur| cur.ours == self.loaded.ours && cur.theirs == self.loaded.theirs)
        } else {
            let existed = self.loaded.original_exists;
            let ours = workspace.read_binary(&conflict.original);
            let theirs = workspace.read_binary(&self.copy);
            theirs.as_deref() == Some(self.loaded.theirs_bytes.as_slice())
                && ours.is_some() == existed
                && (!existed || ours.as_deref() == Some(self.loaded.ours_bytes.as_slice()))
        };
        if unchanged {
            return true;
        }
        let title = conflict.title;
        self.reload(Some(workspace), Some(sync));
        self.events.push(ConflictEvent::Failed(tr!(
            "brulion::ioviews::ConflictResolver",
            "“%1” has changed in the meantime. Look at both versions again before deciding.",
            title
        )));
        false
    }

    pub fn keep_mine(
        &mut self,
        workspace: &dyn WorkspaceHost,
        sync: &mut dyn ConflictSyncHost,
    ) -> bool {
        let Some(conflict) = self.loaded.conflict.clone() else {
            return false;
        };
        let ok = sync.discard_conflict_copy(&self.copy);
        let msg = if ok {
            tr!(
                "brulion::ioviews::ConflictResolver",
                "Kept your version of “%1”. The copy is in the trash.",
                conflict.title
            )
        } else {
            tr!(
                "brulion::ioviews::ConflictResolver",
                "The conflict copy could not be removed."
            )
        };
        self.finish(ok, msg, Some(workspace), Some(&*sync))
    }

    pub fn merge_drawings(
        &mut self,
        workspace: &dyn WorkspaceHost,
        sync: &mut dyn ConflictSyncHost,
    ) -> bool {
        if !self.loaded() || !self.is_drawing() || !self.loaded.can_merge_drawings {
            return false;
        }
        if !self.unchanged_since_loaded(workspace, sync) {
            return false;
        }
        let Some(conflict) = self.loaded.conflict.clone() else {
            return false;
        };
        if self.loaded.notes_differ {
            if !sync.resolve_conflict_bytes(
                &conflict.original,
                &self.copy,
                &self.loaded.merged_bytes,
                false,
            ) {
                let msg = tr!(
                    "brulion::ioviews::ConflictResolver",
                    "The merged drawing could not be saved."
                );
                return self.finish(false, msg, Some(workspace), Some(&*sync));
            }
            self.reload(Some(workspace), Some(&*sync));
            self.events.push(ConflictEvent::Updated(tr!(
                "brulion::ioviews::ConflictResolver",
                "Merged the drawing “%1”. The copy stays: its notes differ from yours.",
                conflict.title
            )));
            return true;
        }
        let ok = sync.resolve_conflict_bytes(
            &conflict.original,
            &self.copy,
            &self.loaded.merged_bytes,
            true,
        );
        let msg = if ok {
            tr!(
                "brulion::ioviews::ConflictResolver",
                "Merged the drawing “%1”. Your previous version is in the history, the copy in the trash.",
                conflict.title
            )
        } else {
            tr!(
                "brulion::ioviews::ConflictResolver",
                "The merged drawing could not be saved."
            )
        };
        self.finish(ok, msg, Some(workspace), Some(&*sync))
    }

    pub fn merge_canvases(
        &mut self,
        workspace: &dyn WorkspaceHost,
        sync: &mut dyn ConflictSyncHost,
    ) -> bool {
        if !self.loaded() || !self.is_canvas() || !self.loaded.can_merge_canvases {
            return false;
        }
        if !self.unchanged_since_loaded(workspace, sync) {
            return false;
        }
        let Some(conflict) = self.loaded.conflict.clone() else {
            return false;
        };
        let ok = sync.resolve_conflict(&conflict.original, &self.copy, &self.loaded.merged);
        let msg = if ok {
            tr!(
                "brulion::ioviews::ConflictResolver",
                "Merged the canvas “%1”. Your previous version is in the history, the copy in the trash.",
                conflict.title
            )
        } else {
            tr!(
                "brulion::ioviews::ConflictResolver",
                "The merged canvas could not be saved."
            )
        };
        self.finish(ok, msg, Some(workspace), Some(&*sync))
    }

    pub fn keep_copy(
        &mut self,
        workspace: &mut dyn WorkspaceHost,
        sync: &mut dyn ConflictSyncHost,
    ) -> bool {
        let Some(conflict) = self.loaded.conflict.clone() else {
            return false;
        };
        if self.is_drawing() || self.is_text() || self.is_canvas() {
            if !self.unchanged_since_loaded(workspace, sync) {
                return false;
            }
            let ok = if self.is_drawing() {
                sync.resolve_conflict_bytes(
                    &conflict.original,
                    &self.copy,
                    &self.loaded.theirs_bytes,
                    true,
                )
            } else {
                sync.resolve_conflict(&conflict.original, &self.copy, &self.loaded.theirs)
            };
            let msg = if ok {
                tr!(
                    "brulion::ioviews::ConflictResolver",
                    "“%1” now has the copy's content. Your previous version is in the history.",
                    conflict.title
                )
            } else {
                tr!(
                    "brulion::ioviews::ConflictResolver",
                    "The copy could not be applied."
                )
            };
            return self.finish(ok, msg, Some(&*workspace), Some(&*sync));
        }

        let had_original = workspace.exists(&conflict.original);
        let mut error = String::new();
        let mut ok = true;
        if had_original && let Err(e) = workspace.remove(&conflict.original, ChangeSource::User) {
            error = e;
            ok = false;
        }
        if ok && let Err(e) = workspace.rename(&self.copy, &conflict.original, ChangeSource::User) {
            error = e;
            ok = false;
        }
        let msg = if ok {
            tr!(
                "brulion::ioviews::ConflictResolver",
                "“%1” now has the copy's content. Your previous version is in the trash.",
                conflict.title
            )
        } else {
            tr!(
                "brulion::ioviews::ConflictResolver",
                "The copy could not be applied: %1",
                error
            )
        };
        self.finish(ok, msg, Some(&*workspace), Some(&*sync))
    }

    pub fn apply_merged(
        &mut self,
        text: &str,
        workspace: &dyn WorkspaceHost,
        sync: &mut dyn ConflictSyncHost,
    ) -> bool {
        if !self.loaded() || !self.is_text() {
            return false;
        }
        if !self.unchanged_since_loaded(workspace, sync) {
            return false;
        }
        let Some(conflict) = self.loaded.conflict.clone() else {
            return false;
        };
        let ok = sync.resolve_conflict(&conflict.original, &self.copy, text);
        let msg = if ok {
            tr!(
                "brulion::ioviews::ConflictResolver",
                "Merged “%1”. Your previous version is in the history.",
                conflict.title
            )
        } else {
            tr!(
                "brulion::ioviews::ConflictResolver",
                "The merged text could not be saved."
            )
        };
        self.finish(ok, msg, Some(workspace), Some(&*sync))
    }
}
