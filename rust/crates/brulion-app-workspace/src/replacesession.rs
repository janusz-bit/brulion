//! `ReplaceSession` (`src/app/shell/replacesession.{h,cpp}`): find and replace in the whole
//! notebook with live preview, per-file and per-hit ticks, kept ticks across visits, sliced
//! application, and token-guarded undo.

use std::collections::{HashMap, HashSet};
use std::fmt;

use brulion_notebook::pool::{Waker, WorkerPool};
use brulion_notebook::replace::{
    ReplaceChoice, ReplaceFile, ReplaceLimits, ReplacePlan, ReplaceScan, ReplaceStatus,
    ReplacedFile, ScanStep, UndoReplaceStatus, apply_to_file, undo_replaced_file,
};
use brulion_text::FindOptions;
use brulion_util::paths;
use brulion_vault::{ChangeSource, Vault};

/// Delay after typing before scanning starts (`ScanDebounceMs`).
pub const SCAN_DEBOUNCE_MS: u64 = 350;
/// Time budget per event-loop slice (`SliceMs`).
pub const SLICE_MS: u64 = 12;

/// Kind of a row in [`ReplaceSession`]'s preview list (`KindRole`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReplaceRowKind {
    File,
    Hit,
    More,
}

impl ReplaceRowKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Hit => "hit",
            Self::More => "more",
        }
    }
}

/// Snapshot of every role of one row in [`ReplaceSession`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaceRowData {
    pub kind: ReplaceRowKind,
    pub path: String,
    pub title: String,
    pub folder: String,
    /// For `File`: total hits in file; for `More`: hidden hits not shown; for `Hit`: total hits in file.
    pub hits: usize,
    /// `0` = none, `1` = some (file only), `2` = all.
    pub tick: u8,
    /// For `Hit`: its 0-based hit index in the file; `None` otherwise.
    pub hit: Option<usize>,
    /// For `Hit`: 1-based line number; `0` otherwise.
    pub line: usize,
    pub before: String,
    pub matched: String,
    pub after: String,
    pub in_link: bool,
}

/// Events emitted by [`ReplaceSession`] (replacing Qt signals and timers).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplaceEvent {
    ParametersChanged,
    StateChanged,
    ProgressChanged,
    ResultsChanged,
    ModelReset,
    DataChanged {
        first: usize,
        last: usize,
    },
    StartDebounce(u64),
    StopDebounce,
    StartSlices,
    StopSlices,
    /// Open editors must save before scanning or applying.
    SaveOpenEditorsRequested,
    Applied {
        token: i32,
        hits: usize,
        files: usize,
        changed: Vec<String>,
        failed: Vec<String>,
    },
    Undone {
        restored: usize,
        left: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ApplyMode {
    None,
    Applying,
    Undoing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Row {
    file: usize,
    hit: Option<usize>,
    more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Ticks {
    file: bool,
    excluded: HashSet<usize>,
}

impl Default for Ticks {
    fn default() -> Self {
        Self {
            file: true,
            excluded: HashSet::new(),
        }
    }
}

#[derive(Debug, Clone)]
struct KeptFile {
    hash: String,
    ticks: Ticks,
}

#[derive(Debug, Clone, Default)]
struct KeptTicks {
    valid: bool,
    query: String,
    options: FindOptions,
    default_ticked: bool,
    files: HashMap<String, KeptFile>,
}

/// A query or replacement is one line: CR and LF become spaces.
fn one_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

fn file_index(plan: &ReplacePlan, path: &str) -> Option<usize> {
    plan.files.iter().position(|f| f.path == path)
}

/// Notebook-wide find-and-replace session (`Workspace.replacing`).
pub struct ReplaceSession {
    query: String,
    replacement: String,
    options: FindOptions,
    debounce_active: bool,
    slices_active: bool,
    scan: Option<ReplaceScan>,
    plan: ReplacePlan,
    rows: Vec<Row>,
    ticks: HashMap<String, Ticks>,
    default_ticked: bool,
    kept: KeptTicks,

    apply_mode: ApplyMode,
    apply_at: usize,
    choices: Vec<ReplaceChoice>,
    apply_plan: ReplacePlan,
    apply_replacement: String,
    written: Vec<ReplacedFile>,
    changed: Vec<String>,
    failed: Vec<String>,
    applied_hits: usize,
    undo_restored: usize,
    token: i32,
    events: Vec<ReplaceEvent>,
}

impl Default for ReplaceSession {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for ReplaceSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReplaceSession")
            .field("query", &self.query)
            .field("replacement", &self.replacement)
            .field("options", &self.options)
            .field("scanning", &self.scan.is_some())
            .field("apply_mode", &self.apply_mode)
            .field("file_count", &self.plan.files.len())
            .field("hit_count", &self.plan.total_hits)
            .field("token", &self.token)
            .finish()
    }
}

impl ReplaceSession {
    pub fn new() -> Self {
        Self {
            query: String::new(),
            replacement: String::new(),
            options: FindOptions::default(),
            debounce_active: false,
            slices_active: false,
            scan: None,
            plan: ReplacePlan::default(),
            rows: Vec::new(),
            ticks: HashMap::new(),
            default_ticked: true,
            kept: KeptTicks::default(),
            apply_mode: ApplyMode::None,
            apply_at: 0,
            choices: Vec::new(),
            apply_plan: ReplacePlan::default(),
            apply_replacement: String::new(),
            written: Vec::new(),
            changed: Vec::new(),
            failed: Vec::new(),
            applied_hits: 0,
            undo_restored: 0,
            token: 0,
            events: Vec::new(),
        }
    }

    pub fn take_events(&mut self) -> Vec<ReplaceEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn set_query(&mut self, query: &str) {
        let next = one_line(query);
        if self.query == next {
            return;
        }
        self.query = next;
        self.events.push(ReplaceEvent::ParametersChanged);
        self.schedule_scan();
    }

    pub fn replacement(&self) -> &str {
        &self.replacement
    }

    pub fn set_replacement(&mut self, replacement: &str) {
        let next = one_line(replacement);
        if self.replacement == next {
            return;
        }
        self.replacement = next;
        self.events.push(ReplaceEvent::ParametersChanged);
    }

    pub fn match_case(&self) -> bool {
        self.options.match_case
    }

    pub fn set_match_case(&mut self, on: bool) {
        if self.options.match_case == on {
            return;
        }
        self.options.match_case = on;
        self.events.push(ReplaceEvent::ParametersChanged);
        self.schedule_scan();
    }

    pub fn match_diacritics(&self) -> bool {
        self.options.match_diacritics
    }

    pub fn set_match_diacritics(&mut self, on: bool) {
        if self.options.match_diacritics == on {
            return;
        }
        self.options.match_diacritics = on;
        self.events.push(ReplaceEvent::ParametersChanged);
        self.schedule_scan();
    }

    pub fn whole_word(&self) -> bool {
        self.options.whole_word
    }

    pub fn set_whole_word(&mut self, on: bool) {
        if self.options.whole_word == on {
            return;
        }
        self.options.whole_word = on;
        self.events.push(ReplaceEvent::ParametersChanged);
        self.schedule_scan();
    }

    pub fn scanning(&self) -> bool {
        self.scan.is_some()
    }

    pub fn scan_progress(&self) -> f64 {
        match &self.scan {
            Some(scan) if scan.total() > 0 => scan.done() as f64 / scan.total() as f64,
            _ => 0.0,
        }
    }

    pub fn applying(&self) -> bool {
        self.apply_mode != ApplyMode::None
    }

    pub fn apply_progress(&self) -> f64 {
        let total = if self.apply_mode == ApplyMode::Applying {
            self.choices.len()
        } else {
            self.written.len()
        };
        if total > 0 {
            self.apply_at as f64 / total as f64
        } else {
            0.0
        }
    }

    pub fn debounce_active(&self) -> bool {
        self.debounce_active
    }

    pub fn slices_active(&self) -> bool {
        self.slices_active
    }

    pub fn file_count(&self) -> usize {
        self.plan.files.len()
    }

    pub fn hit_count(&self) -> usize {
        self.plan.total_hits
    }

    pub fn hidden_hits(&self) -> usize {
        self.plan.total_hits.saturating_sub(self.plan.preview_hits)
    }

    pub fn skipped_notes(&self) -> usize {
        self.plan.skipped.len()
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    pub fn row_data(&self, index: usize) -> Option<ReplaceRowData> {
        let row = *self.rows.get(index)?;
        let file = self.plan.files.get(row.file)?;
        let hit = row.hit.and_then(|h| file.hits.get(h));
        let kind = if row.more {
            ReplaceRowKind::More
        } else if hit.is_some() {
            ReplaceRowKind::Hit
        } else {
            ReplaceRowKind::File
        };
        let name = paths::basename(&file.path);
        let title = match name.rfind('.') {
            Some(dot) if dot > 0 => name[..dot].to_owned(),
            _ => name.to_owned(),
        };
        let hits = if row.more {
            file.hit_count.saturating_sub(file.hits.len())
        } else {
            file.hit_count
        };
        let tick = if let Some(h) = hit {
            let ticks = self.ticks_of(&file.path);
            if ticks.file && !ticks.excluded.contains(&h.index) {
                2
            } else {
                0
            }
        } else {
            let ticked = self.ticked_in_file(file);
            if ticked == 0 {
                0
            } else if ticked == file.hit_count {
                2
            } else {
                1
            }
        };
        Some(ReplaceRowData {
            kind,
            path: file.path.clone(),
            title,
            folder: paths::dirname(&file.path).to_owned(),
            hits,
            tick,
            hit: hit.map(|h| h.index),
            line: hit.map_or(0, |h| h.line + 1),
            before: hit.map_or_else(String::new, |h| h.before.clone()),
            matched: hit.map_or_else(String::new, |h| h.matched.clone()),
            after: hit.map_or_else(String::new, |h| h.after.clone()),
            in_link: hit.is_some_and(|h| h.in_link),
        })
    }

    pub fn ticked_files(&self) -> usize {
        self.plan
            .files
            .iter()
            .filter(|f| self.ticked_in_file(f) > 0)
            .count()
    }

    pub fn ticked_hits(&self) -> usize {
        self.plan.files.iter().map(|f| self.ticked_in_file(f)).sum()
    }

    /// Another notebook was opened or closed: forget results, stop apply/undo, invalidate undo token.
    pub fn on_open_changed(&mut self) {
        self.reset();
        self.stop_slices();
        self.apply_mode = ApplyMode::None;
        self.written.clear();
        self.token = self.token.wrapping_add(1);
        self.events.push(ReplaceEvent::StateChanged);
    }

    /// Start scanning immediately (skipping debounce).
    pub fn scan_now(
        &mut self,
        vault: Option<&Vault>,
        pool: WorkerPool,
        waker: Option<Waker>,
        out_of_time: &mut dyn FnMut() -> bool,
    ) {
        self.reset();
        self.start_scan(vault, pool, waker, out_of_time);
    }

    /// Fire the debounce timer to begin scanning.
    pub fn fire_debounce(
        &mut self,
        vault: Option<&Vault>,
        pool: WorkerPool,
        waker: Option<Waker>,
        out_of_time: &mut dyn FnMut() -> bool,
    ) {
        self.debounce_active = false;
        self.start_scan(vault, pool, waker, out_of_time);
    }

    /// Advance the active slice (applying, undoing, or scanning).
    pub fn fire_slice(&mut self, vault: Option<&mut Vault>, out_of_time: &mut dyn FnMut() -> bool) {
        match self.apply_mode {
            ApplyMode::Applying => self.apply_step(vault, out_of_time),
            ApplyMode::Undoing => self.undo_step(vault, out_of_time),
            ApplyMode::None => {
                if self.scan.is_some() {
                    self.scan_step(out_of_time);
                }
            }
        }
    }

    /// The view closed: stop any running scan and forget preview results; keep undo state.
    pub fn reset(&mut self) {
        self.stop_debounce();
        self.stop_scan();
        self.forget_results();
    }

    pub fn set_file_ticked(&mut self, path: &str, ticked: bool) {
        let Some(f) = file_index(&self.plan, path) else {
            return;
        };
        self.ticks.insert(
            path.to_owned(),
            Ticks {
                file: ticked,
                excluded: HashSet::new(),
            },
        );
        self.file_tick_changed(f);
    }

    pub fn set_hit_ticked(&mut self, path: &str, hit: usize, ticked: bool) {
        let Some(f) = file_index(&self.plan, path) else {
            return;
        };
        let hit_count = self.plan.files[f].hit_count;
        if hit >= hit_count {
            return;
        }
        let initial = self.ticks_of(path);
        let ticks = self.ticks.entry(path.to_owned()).or_insert(initial);
        if ticked && !ticks.file {
            ticks.file = true;
            ticks.excluded.clear();
            for i in 0..hit_count {
                if i != hit {
                    ticks.excluded.insert(i);
                }
            }
        } else if ticked {
            ticks.excluded.remove(&hit);
        } else {
            ticks.excluded.insert(hit);
        }
        self.file_tick_changed(f);
    }

    pub fn tick_all(&mut self, ticked: bool) {
        self.ticks.clear();
        self.default_ticked = ticked;
        self.kept = KeptTicks::default();
        if !self.rows.is_empty() {
            self.events.push(ReplaceEvent::DataChanged {
                first: 0,
                last: self.rows.len() - 1,
            });
        }
        self.events.push(ReplaceEvent::ResultsChanged);
    }

    /// Keep the current ticks across a temporary view departure while a hit is opened.
    pub fn keep_ticks(&mut self) {
        if self.plan.files.is_empty() {
            return;
        }
        if self.scan.is_none()
            || !self.kept.valid
            || self.kept.query != self.query
            || self.kept.options != self.options
        {
            self.kept = KeptTicks::default();
        }
        self.kept.valid = true;
        self.kept.query = self.query.clone();
        self.kept.options = self.options;
        self.kept.default_ticked = self.default_ticked;
        for file in &self.plan.files {
            if let Some(t) = self.ticks.get(&file.path) {
                self.kept.files.insert(
                    file.path.clone(),
                    KeptFile {
                        hash: file.hash.clone(),
                        ticks: t.clone(),
                    },
                );
            }
        }
    }

    /// Discard any kept ticks (fresh visit starts with everything ticked).
    pub fn drop_kept_ticks(&mut self) {
        self.kept = KeptTicks::default();
    }

    /// Apply all ticked replacements in slices. Returns `false` if nothing is ticked, busy, or no vault.
    pub fn apply(
        &mut self,
        vault: Option<&mut Vault>,
        out_of_time: &mut dyn FnMut() -> bool,
    ) -> bool {
        if self.applying() || self.scan.is_some() || self.ticked_hits() == 0 || vault.is_none() {
            return false;
        }
        self.events.push(ReplaceEvent::SaveOpenEditorsRequested);
        self.choices.clear();
        for file in &self.plan.files {
            if self.ticked_in_file(file) > 0 {
                let excluded = self
                    .ticks
                    .get(&file.path)
                    .map(|t| t.excluded.clone())
                    .unwrap_or_default();
                self.choices.push(ReplaceChoice {
                    path: file.path.clone(),
                    excluded,
                });
            }
        }
        self.apply_plan = self.plan.clone();
        self.apply_replacement = self.replacement.clone();
        self.written.clear();
        self.changed.clear();
        self.failed.clear();
        self.applied_hits = 0;
        self.apply_at = 0;
        self.token = self.token.wrapping_add(1);
        self.apply_mode = ApplyMode::Applying;
        self.events.push(ReplaceEvent::StateChanged);
        self.events.push(ReplaceEvent::ProgressChanged);
        self.apply_step(vault, out_of_time);
        true
    }

    pub fn can_undo(&self, token: i32, has_vault: bool) -> bool {
        token == self.token && !self.written.is_empty() && !self.applying() && has_vault
    }

    /// Undo the replace identified by `token`, in slices.
    pub fn undo(
        &mut self,
        token: i32,
        vault: Option<&mut Vault>,
        out_of_time: &mut dyn FnMut() -> bool,
    ) -> bool {
        if !self.can_undo(token, vault.is_some()) {
            return false;
        }
        self.stop_debounce();
        self.stop_scan();
        self.changed.clear();
        self.undo_restored = 0;
        self.apply_at = 0;
        self.apply_mode = ApplyMode::Undoing;
        self.events.push(ReplaceEvent::StateChanged);
        self.undo_step(vault, out_of_time);
        true
    }

    /// Advance a running scan once worker results arrive.
    pub fn on_scan_results_ready(&mut self, out_of_time: &mut dyn FnMut() -> bool) {
        self.scan_step(out_of_time);
    }

    fn ticks_of(&self, path: &str) -> Ticks {
        self.ticks.get(path).cloned().unwrap_or(Ticks {
            file: self.default_ticked,
            excluded: HashSet::new(),
        })
    }

    fn ticked_in_file(&self, file: &ReplaceFile) -> usize {
        let ticks = self.ticks_of(&file.path);
        if ticks.file {
            file.hit_count.saturating_sub(ticks.excluded.len())
        } else {
            0
        }
    }

    fn forget_results(&mut self) {
        self.plan = ReplacePlan::default();
        self.rows.clear();
        self.ticks.clear();
        self.default_ticked = true;
        self.events.push(ReplaceEvent::ModelReset);
        self.events.push(ReplaceEvent::ResultsChanged);
    }

    fn adopt_kept_ticks(&mut self) {
        if !self.kept.valid {
            return;
        }
        for file in &self.plan.files {
            if let Some(kept) = self.kept.files.get(&file.path)
                && kept.hash == file.hash
                && !self.ticks.contains_key(&file.path)
            {
                self.ticks.insert(file.path.clone(), kept.ticks.clone());
            }
        }
        if self.scan.is_none() {
            self.kept = KeptTicks::default();
        }
    }

    fn schedule_scan(&mut self) {
        self.reset();
        if !self.query.is_empty() {
            self.debounce_active = true;
            self.events
                .push(ReplaceEvent::StartDebounce(SCAN_DEBOUNCE_MS));
        }
    }

    fn stop_debounce(&mut self) {
        if self.debounce_active {
            self.debounce_active = false;
            self.events.push(ReplaceEvent::StopDebounce);
        }
    }

    fn start_slices(&mut self) {
        if !self.slices_active {
            self.slices_active = true;
            self.events.push(ReplaceEvent::StartSlices);
        }
    }

    fn stop_slices(&mut self) {
        if self.slices_active {
            self.slices_active = false;
            self.events.push(ReplaceEvent::StopSlices);
        }
    }

    fn stop_scan(&mut self) {
        if self.scan.is_none() {
            return;
        }
        self.scan = None;
        if self.apply_mode == ApplyMode::None {
            self.stop_slices();
        }
        self.events.push(ReplaceEvent::StateChanged);
    }

    fn start_scan(
        &mut self,
        vault: Option<&Vault>,
        pool: WorkerPool,
        waker: Option<Waker>,
        out_of_time: &mut dyn FnMut() -> bool,
    ) {
        let Some(vault) = vault else {
            return;
        };
        if self.query.is_empty() || self.applying() {
            return;
        }
        if self.kept.valid && (self.kept.query != self.query || self.kept.options != self.options) {
            self.kept = KeptTicks::default();
        }
        if self.kept.valid {
            self.default_ticked = self.kept.default_ticked;
        }
        self.events.push(ReplaceEvent::SaveOpenEditorsRequested);
        self.scan = Some(ReplaceScan::new(
            vault,
            pool,
            &self.query,
            self.options,
            ReplaceLimits::default(),
            waker,
        ));
        self.events.push(ReplaceEvent::StateChanged);
        self.events.push(ReplaceEvent::ProgressChanged);
        self.scan_step(out_of_time);
    }

    fn scan_step(&mut self, out_of_time: &mut dyn FnMut() -> bool) {
        let Some(scan) = self.scan.as_mut() else {
            return;
        };
        let step = scan.step(out_of_time);
        let merged = !scan.take_merged().is_empty();
        if merged {
            let plan = scan.plan().clone();
            self.show_plan(plan);
        } else {
            self.plan.skipped = scan.plan().skipped.clone();
        }
        self.events.push(ReplaceEvent::ProgressChanged);
        match step {
            ScanStep::Done => {
                let plan = self
                    .scan
                    .take()
                    .map(|s| s.plan().clone())
                    .unwrap_or_default();
                if self.apply_mode == ApplyMode::None {
                    self.stop_slices();
                }
                self.show_plan(plan);
                self.events.push(ReplaceEvent::StateChanged);
            }
            ScanStep::More => {
                self.start_slices();
            }
            ScanStep::Waiting => {
                if self.apply_mode == ApplyMode::None {
                    self.stop_slices();
                }
            }
        }
    }

    fn show_plan(&mut self, plan: ReplacePlan) {
        let mut rows = Vec::with_capacity(2 * plan.files.len() + plan.preview_hits);
        for (f, file) in plan.files.iter().enumerate() {
            rows.push(Row {
                file: f,
                hit: None,
                more: false,
            });
            for h in 0..file.hits.len() {
                rows.push(Row {
                    file: f,
                    hit: Some(h),
                    more: false,
                });
            }
            if file.hit_count > file.hits.len() {
                rows.push(Row {
                    file: f,
                    hit: None,
                    more: true,
                });
            }
        }
        self.plan = plan;
        self.adopt_kept_ticks();
        self.rows = rows;
        self.events.push(ReplaceEvent::ModelReset);
        self.events.push(ReplaceEvent::ResultsChanged);
    }

    fn file_tick_changed(&mut self, file: usize) {
        let first = self.rows.partition_point(|r| r.file < file);
        let end = self.rows.partition_point(|r| r.file <= file);
        if first < end {
            self.events.push(ReplaceEvent::DataChanged {
                first,
                last: end - 1,
            });
            self.events.push(ReplaceEvent::ResultsChanged);
        }
    }

    fn apply_step(&mut self, mut vault: Option<&mut Vault>, out_of_time: &mut dyn FnMut() -> bool) {
        if let Some(vault) = vault.as_deref_mut() {
            while self.apply_at < self.choices.len() {
                let choice = &self.choices[self.apply_at];
                self.apply_at += 1;
                if let Some(file_idx) = file_index(&self.apply_plan, &choice.path) {
                    let done = apply_to_file(
                        vault,
                        &self.apply_plan.files[file_idx],
                        &self.apply_plan,
                        &self.apply_replacement,
                        &choice.excluded,
                        ChangeSource::User,
                    );
                    match done.status {
                        ReplaceStatus::Written => {
                            self.applied_hits += done.replaced;
                            if !done.after.is_empty() || !done.before.is_empty() {
                                self.written.push(done);
                            }
                        }
                        ReplaceStatus::Changed => {
                            self.changed.push(choice.path.clone());
                        }
                        ReplaceStatus::Failed => {
                            self.failed.push(choice.path.clone());
                        }
                    }
                }
                if self.apply_at < self.choices.len() && out_of_time() {
                    break;
                }
            }
        }
        self.events.push(ReplaceEvent::ProgressChanged);
        if vault.is_some() && self.apply_at < self.choices.len() {
            self.start_slices();
            return;
        }
        self.stop_slices();
        self.apply_mode = ApplyMode::None;
        self.choices.clear();
        self.apply_plan = ReplacePlan::default();
        let files = self.written.len();
        let changed = self.changed.clone();
        let failed = self.failed.clone();
        self.events.push(ReplaceEvent::StateChanged);
        self.events.push(ReplaceEvent::Applied {
            token: self.token,
            hits: self.applied_hits,
            files,
            changed,
            failed,
        });
    }

    fn undo_step(&mut self, mut vault: Option<&mut Vault>, out_of_time: &mut dyn FnMut() -> bool) {
        if let Some(vault) = vault.as_deref_mut() {
            while self.apply_at < self.written.len() {
                let file = &self.written[self.apply_at];
                self.apply_at += 1;
                if undo_replaced_file(vault, file, ChangeSource::User)
                    == UndoReplaceStatus::Restored
                {
                    self.undo_restored += 1;
                } else {
                    self.changed.push(file.path.clone());
                }
                if self.apply_at < self.written.len() && out_of_time() {
                    break;
                }
            }
        }
        self.events.push(ReplaceEvent::ProgressChanged);
        if vault.is_some() && self.apply_at < self.written.len() {
            self.start_slices();
            return;
        }
        self.stop_slices();
        self.apply_mode = ApplyMode::None;
        self.written.clear();
        let left = self.changed.clone();
        self.events.push(ReplaceEvent::StateChanged);
        self.events.push(ReplaceEvent::Undone {
            restored: self.undo_restored,
            left,
        });
    }
}
