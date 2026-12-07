//! Reusable UI-free extension view model (`ExtensionViewState`) over `brulion-extensions::Engine`
//! (or static lines), used by tests and pure-Rust hosts.
//!
//! Implements [`ExtensionViewSource`], in-place view tree shape diffing (`same_shape`), Markdown
//! block preparation, picture status resolution, menu dispatch, keyboard shortcuts, tabs, pagers,
//! timers, steppers, inputs, and sliders.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use brulion_extensions::viewtree::{
    Control, Line, LineContent, Menu, MenuItem, Pager, Pictures, Target, ViewAction,
    control_kind_name, format_number, key_of, key_of_line, line_kind_name, menu_of, parse_number,
    parse_view, step_number, target_of, target_of_line,
};
use brulion_extensions::{
    BlockQuery, Engine, Extension, Host, Limits, Variant, VariantExt, VariantMap,
};
use brulion_markdown::RenderContext;

use crate::host::{ExtensionViewSource, MarkdownBlock, PictureShown, TimerState};
use crate::markdown::markdown_blocks;

/// Navigation/output requests emitted by [`ExtensionViewState`] (mirroring `ExtensionViewModel`'s
/// `pageRequested`, `journalRequested`, and `viewRequested` signals).
#[derive(Debug, Clone, PartialEq)]
pub enum ModelRequest {
    Page { page: String, line: i64 },
    Journal { date: String },
    View { view: String, params: VariantMap },
}

/// Shape-diff outcome when a view re-renders (`ExtensionViewModel::sameShape`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateKind {
    /// Same view and same line/control kinds: updated in place (preserves field focus/state).
    InPlace,
    /// Line or control shape changed: model reset.
    Reset,
}

/// Checks whether two lines have the same kind (and for rows, the same control kinds in order)
/// so an update can be applied in place without losing field state (`ExtensionViewModel::sameKindAs`).
pub fn same_line_shape(a: &Line, b: &Line) -> bool {
    if line_kind_name(&a.content) != line_kind_name(&b.content) || a.card != b.card {
        return false;
    }
    match (&a.content, &b.content) {
        (LineContent::Row(ra), LineContent::Row(rb)) => {
            ra.bare == rb.bare
                && ra.controls.len() == rb.controls.len()
                && ra
                    .controls
                    .iter()
                    .zip(&rb.controls)
                    .all(|(ca, cb)| control_kind_name(ca) == control_kind_name(cb))
        }
        _ => true,
    }
}

/// Checks whether two full line lists have identical shape (`ExtensionViewModel::sameShape`).
pub fn same_view_shape(prev: &[Line], next: &[Line]) -> bool {
    prev.len() == next.len() && prev.iter().zip(next).all(|(a, b)| same_line_shape(a, b))
}

/// Minimal in-memory [`Host`] for running real Luau extension views in tests and pure-Rust callers.
#[derive(Debug, Default)]
pub struct MemoryExtensionHost {
    pub pages: BTreeMap<String, String>,
    pub today: String,
    pub language: String,
    pub ui_language: String,
    pub timers: BTreeMap<String, TimerState>,
    pub logs: Vec<String>,
}

impl MemoryExtensionHost {
    pub fn new(today: impl Into<String>) -> Self {
        Self {
            pages: BTreeMap::new(),
            today: today.into(),
            language: "pl".into(),
            ui_language: "en".into(),
            timers: BTreeMap::new(),
            logs: Vec::new(),
        }
    }
}

impl Host for MemoryExtensionHost {
    fn pages(&mut self, tag: &str) -> Vec<String> {
        self.pages
            .iter()
            .filter(|(_, text)| tag.is_empty() || text.contains(&format!("#{tag}")))
            .map(|(name, _)| name.clone())
            .collect()
    }

    fn read(&mut self, page: &str) -> Option<String> {
        self.pages.get(page).cloned()
    }

    fn page(&mut self, page: &str) -> VariantMap {
        if !self.pages.contains_key(page) {
            return VariantMap::new();
        }
        let mut m = VariantMap::new();
        m.insert("name".into(), Variant::String(page.to_owned()));
        m.insert("tags".into(), Variant::List(Vec::new()));
        m.insert("props".into(), Variant::Map(VariantMap::new()));
        m
    }

    fn blocks(&mut self, _query: &BlockQuery) -> Vec<Variant> {
        Vec::new()
    }

    fn search(&mut self, _query: &str, _limit: usize) -> Vec<Variant> {
        Vec::new()
    }

    fn query(&mut self, _source: &str, _limit: usize) -> Result<VariantMap, String> {
        Ok(VariantMap::new())
    }

    fn write(&mut self, _extension: &str, page: &str, content: &str) -> Result<(), String> {
        self.pages.insert(page.to_owned(), content.to_owned());
        Ok(())
    }

    fn append_to_journal(
        &mut self,
        _extension: &str,
        date: &str,
        markdown: &str,
    ) -> Result<(), String> {
        let entry = self.pages.entry(date.to_owned()).or_default();
        if !entry.is_empty() && !entry.ends_with('\n') {
            entry.push('\n');
        }
        entry.push_str(markdown);
        Ok(())
    }

    fn replace_block(
        &mut self,
        _extension: &str,
        reference: &str,
        _text: &str,
        _task: Option<&str>,
    ) -> Result<String, String> {
        Ok(reference.to_owned())
    }

    fn today(&mut self) -> String {
        if self.today.is_empty() {
            "2026-11-30".into()
        } else {
            self.today.clone()
        }
    }

    fn language(&mut self) -> String {
        if self.language.is_empty() {
            "pl".into()
        } else {
            self.language.clone()
        }
    }

    fn ui_language(&mut self) -> String {
        if self.ui_language.is_empty() {
            "en".into()
        } else {
            self.ui_language.clone()
        }
    }

    fn timer(&mut self, extension: &str, seconds: i64, label: &str) {
        let secs = seconds.max(0) as i32;
        let mins = secs / 60;
        let rem = secs % 60;
        self.timers.insert(
            extension.to_owned(),
            TimerState {
                remaining: secs,
                total: secs.max(1),
                label: label.to_owned(),
                text: format!("{mins}:{rem:02}"),
            },
        );
    }

    fn stop_timer(&mut self, extension: &str) {
        self.timers.remove(extension);
    }

    fn log(&mut self, _extension: &str, message: &str) {
        self.logs.push(message.to_owned());
    }
}

#[derive(Debug, Clone)]
struct PreparedLine {
    view: Line,
    blocks: Vec<MarkdownBlock>,
    pictures: Vec<PictureShown>,
    waiting: String,
}

/// Pure-Rust `ExtensionViewSource` running a real [`Engine`] view (or holding static lines).
pub struct ExtensionViewState {
    engine: Option<Engine>,
    host: Rc<RefCell<MemoryExtensionHost>>,
    extension: String,
    view: String,
    params: VariantMap,
    decimal_comma: bool,
    local_pictures: BTreeSet<String>,
    web_pictures: BTreeMap<String, PictureShown>,
    lines: Vec<PreparedLine>,
    error: String,
    last_update: Option<UpdateKind>,
    requests: Vec<ModelRequest>,
    loaded_web_urls: Vec<String>,
}

impl std::fmt::Debug for ExtensionViewState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExtensionViewState")
            .field("extension", &self.extension)
            .field("view", &self.view)
            .field("row_count", &self.lines.len())
            .field("error", &self.error)
            .field("last_update", &self.last_update)
            .finish()
    }
}

impl ExtensionViewState {
    /// Creates an engine-backed view state from an extension's Luau source code.
    pub fn from_luau(
        extension_id: &str,
        luau_source: &str,
        view_name: &str,
        today: &str,
    ) -> Result<Self, String> {
        let host = Rc::new(RefCell::new(MemoryExtensionHost::new(today)));
        let engine = Engine::new();
        let host_trait: Rc<RefCell<dyn Host>> = Rc::clone(&host) as Rc<RefCell<dyn Host>>;
        engine.start(host_trait, Limits::default())?;
        let ext = Extension::new(extension_id, luau_source);
        let load = engine.load(&ext);
        if !load.ok() {
            return Err(load.error);
        }
        let mut state = Self {
            engine: Some(engine),
            host,
            extension: extension_id.to_owned(),
            view: view_name.to_owned(),
            params: VariantMap::new(),
            decimal_comma: true,
            local_pictures: BTreeSet::new(),
            web_pictures: BTreeMap::new(),
            lines: Vec::new(),
            error: String::new(),
            last_update: None,
            requests: Vec::new(),
            loaded_web_urls: Vec::new(),
        };
        state.refresh();
        Ok(state)
    }

    /// Creates a static (non-Luau) view state directly from parsed [`Line`]s.
    pub fn from_lines(lines: Vec<Line>, decimal_comma: bool) -> Self {
        let host = Rc::new(RefCell::new(MemoryExtensionHost::new("2026-11-30")));
        let mut state = Self {
            engine: None,
            host,
            extension: String::new(),
            view: String::new(),
            params: VariantMap::new(),
            decimal_comma,
            local_pictures: BTreeSet::new(),
            web_pictures: BTreeMap::new(),
            lines: Vec::new(),
            error: String::new(),
            last_update: None,
            requests: Vec::new(),
            loaded_web_urls: Vec::new(),
        };
        state.apply_lines(lines);
        state
    }

    pub fn set_decimal_comma(&mut self, comma: bool) {
        self.decimal_comma = comma;
    }

    pub fn add_local_picture(&mut self, path: impl Into<String>) {
        self.local_pictures.insert(path.into());
    }

    pub fn set_web_picture(&mut self, url: impl Into<String>, shown: PictureShown) {
        self.web_pictures.insert(url.into(), shown);
    }

    pub fn loaded_web_urls(&self) -> &[String] {
        &self.loaded_web_urls
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    pub fn last_update(&self) -> Option<UpdateKind> {
        self.last_update
    }

    pub fn take_requests(&mut self) -> Vec<ModelRequest> {
        std::mem::take(&mut self.requests)
    }

    pub fn requests(&self) -> &[ModelRequest] {
        &self.requests
    }

    pub fn set_timer(&mut self, timer: TimerState) {
        self.host
            .borrow_mut()
            .timers
            .insert(self.extension.clone(), timer);
    }

    /// Re-renders the active Luau view and diffs the resulting line tree against the previous one.
    pub fn refresh(&mut self) {
        let Some(engine) = &self.engine else {
            return;
        };
        let result = engine.render(&self.extension, &self.view, &self.params);
        if !result.ok() {
            self.error = result.error;
            self.apply_lines(Vec::new());
            return;
        }
        self.error.clear();
        let parsed = parse_view(&result.value.to_map());
        self.apply_lines(parsed);
    }

    fn apply_lines(&mut self, next: Vec<Line>) {
        let prev_views: Vec<Line> = self.lines.iter().map(|l| l.view.clone()).collect();
        let kind = if same_view_shape(&prev_views, &next) && !prev_views.is_empty() {
            UpdateKind::InPlace
        } else {
            UpdateKind::Reset
        };
        self.last_update = Some(kind);
        self.lines = next.into_iter().map(|l| self.prepare_line(l)).collect();
    }

    fn prepare_line(&self, view: Line) -> PreparedLine {
        let mut blocks = Vec::new();
        let mut pictures = Vec::new();
        let mut waiting = String::new();
        match &view.content {
            LineContent::Markdown(m) => {
                blocks = markdown_blocks(&m.text, RenderContext::default());
            }
            LineContent::Pictures(p) => {
                let (shown, wait) = self.resolve_pictures(p);
                pictures = shown;
                waiting = wait;
            }
            _ => {}
        }
        PreparedLine {
            view,
            blocks,
            pictures,
            waiting,
        }
    }

    fn resolve_pictures(&self, pictures: &Pictures) -> (Vec<PictureShown>, String) {
        let mut out = Vec::with_capacity(pictures.items.len());
        let mut has_ask = false;
        let mut has_failed = false;
        for pic in &pictures.items {
            if pic.web {
                let s = self
                    .web_pictures
                    .get(&pic.src)
                    .cloned()
                    .unwrap_or_else(|| PictureShown {
                        state: "ask".into(),
                        url: String::new(),
                        error: String::new(),
                    });
                if s.state == "ask" {
                    has_ask = true;
                } else if s.state == "failed" {
                    has_failed = true;
                }
                out.push(s);
            } else if self.local_pictures.contains(&pic.src) {
                out.push(PictureShown {
                    state: "ready".into(),
                    url: format!("file:///{}", pic.src),
                    error: String::new(),
                });
            } else {
                out.push(PictureShown {
                    state: "missing".into(),
                    url: String::new(),
                    error: String::new(),
                });
            }
        }
        let waiting = if has_ask {
            "ask".into()
        } else if has_failed {
            "failed".into()
        } else {
            String::new()
        };
        (out, waiting)
    }

    /// Reads the text of a `LineContent::Text` row (convenience for tests).
    pub fn line_text(&self, row: usize) -> Option<&str> {
        match &self.lines.get(row)?.view.content {
            LineContent::Text(t) => Some(&t.text),
            _ => None,
        }
    }

    /// Activates menu item `item` of the menu at `(row, control, date)`
    /// (`ExtensionViewModel::activateMenuItem`).
    pub fn activate_menu_item(&mut self, row: usize, control: i32, date: &str, item: usize) {
        let menu = self.menu_at(row, control, date);
        if let Some(entry) = menu.get(item) {
            self.dispatch_target(&entry.target, None);
        }
    }

    fn menu_at(&self, row: usize, control: i32, date: &str) -> Menu {
        let Some(line) = self.lines.get(row) else {
            return Vec::new();
        };
        match &line.view.content {
            LineContent::Row(r) if control >= 0 => r
                .controls
                .get(control as usize)
                .map(menu_of)
                .unwrap_or_default(),
            LineContent::Month(m) if !date.is_empty() => m
                .days
                .iter()
                .find(|d| d.date == date)
                .map(|d| d.menu.clone())
                .unwrap_or_default(),
            LineContent::MenuButton(m) => m.items.clone(),
            _ => Vec::new(),
        }
    }

    fn dispatch_target(&mut self, target: &Target, value: Option<Variant>) {
        match target {
            Target::Action(action) => self.run_action(action, value),
            Target::View(open) => {
                let view = if open.view.is_empty() {
                    self.view.clone()
                } else {
                    open.view.clone()
                };
                self.requests.push(ModelRequest::View {
                    view,
                    params: open.params.clone(),
                });
            }
            Target::Command(cmd) => {
                let ran = if let Some(engine) = &self.engine {
                    let _ = engine.run_command(&self.extension, &cmd.command, &VariantMap::new());
                    true
                } else {
                    false
                };
                if ran {
                    self.refresh();
                }
            }
            Target::Page(page) => {
                self.requests.push(ModelRequest::Page {
                    page: page.page.clone(),
                    line: page.line,
                });
            }
            Target::Journal(j) => {
                self.requests.push(ModelRequest::Journal {
                    date: j.date.clone(),
                });
            }
        }
    }

    fn run_action(&mut self, action: &ViewAction, value: Option<Variant>) {
        if action.name.is_empty() {
            return;
        }
        let ran = if let Some(engine) = &self.engine {
            let mut args = action.args.clone();
            if let Some(v) = value {
                args.insert("value".into(), v);
            }
            let _ = engine.act(&self.extension, &self.view, &action.name, &args);
            true
        } else {
            false
        };
        if ran {
            self.refresh();
        }
    }

    fn control_at(&self, row: usize, control: usize) -> Option<&Control> {
        match &self.lines.get(row)?.view.content {
            LineContent::Row(r) => r.controls.get(control),
            _ => None,
        }
    }

    fn activate_pager_key(&mut self, key: &str) -> bool {
        let step = match key {
            "left" | "pageup" => -1,
            "right" | "pagedown" => 1,
            _ => return false,
        };
        let row = self.lines.iter().enumerate().find_map(|(row, line)| {
            let LineContent::Pager(p) = &line.view.content else {
                return None;
            };
            pager_step_for(p, step).map(|_| row)
        });
        if let Some(row) = row {
            self.turn_page(row, step);
            return true;
        }
        false
    }
}

fn pager_step_for(pager: &Pager, step: i32) -> Option<&brulion_extensions::viewtree::PagerStep> {
    match step {
        -1 => pager.previous.as_ref(),
        1 => pager.next.as_ref(),
        0 => pager.reset.as_ref(),
        _ => None,
    }
}

impl ExtensionViewSource for ExtensionViewState {
    fn row_count(&self) -> usize {
        self.lines.len()
    }

    fn typed_line(&self, row: usize) -> Option<&Line> {
        self.lines.get(row).map(|l| &l.view)
    }

    fn markdown_at(&self, row: usize) -> Option<&[MarkdownBlock]> {
        let line = self.lines.get(row)?;
        matches!(line.view.content, LineContent::Markdown(_)).then_some(line.blocks.as_slice())
    }

    fn pictures_shown_at(&self, row: usize) -> Option<&[PictureShown]> {
        let line = self.lines.get(row)?;
        matches!(line.view.content, LineContent::Pictures(_)).then_some(line.pictures.as_slice())
    }

    fn pictures_waiting_at(&self, row: usize) -> &str {
        self.lines.get(row).map_or("", |l| l.waiting.as_str())
    }

    fn timer(&self) -> TimerState {
        self.host
            .borrow()
            .timers
            .get(&self.extension)
            .cloned()
            .unwrap_or_default()
    }

    fn selected_tab(&self, row: usize) -> Option<usize> {
        let LineContent::Tabs(tabs) = &self.lines.get(row)?.view.content else {
            return None;
        };
        if let Some(idx) = tabs.items.iter().position(|t| t.selected) {
            return Some(idx);
        }
        let target_view = if tabs.selected.is_empty() {
            &self.view
        } else {
            &tabs.selected
        };
        tabs.items
            .iter()
            .position(|t| t.target.view == *target_view)
    }

    fn menu_labels(&self, row: usize, control: i32, date: &str) -> Vec<String> {
        self.menu_at(row, control, date)
            .into_iter()
            .map(|m: MenuItem| m.label)
            .collect()
    }

    fn format_number(&self, value: f64) -> String {
        format_number(value, self.decimal_comma)
    }

    fn stepped(&self, row: usize, control: usize, direction: i32) -> f64 {
        let Some(Control::Stepper(s)) = self.control_at(row, control) else {
            return 0.0;
        };
        step_number(s.value, s.step, direction)
    }

    fn activate(&mut self, row: usize) {
        let Some(line) = self.lines.get(row) else {
            return;
        };
        let target = target_of_line(&line.view.content);
        if let Some(t) = target {
            self.dispatch_target(&t, None);
        }
    }

    fn activate_control(&mut self, row: usize, control: usize, value: f64) {
        let Some(line) = self.lines.get(row) else {
            return;
        };
        // Header button is dispatched via control 0.
        if let LineContent::Header(h) = &line.view.content {
            let target = if control == 0 {
                h.button.as_ref().and_then(target_of)
            } else {
                None
            };
            if let Some(t) = target {
                self.dispatch_target(&t, None);
            }
            return;
        }
        let Some(ctrl) = self.control_at(row, control).cloned() else {
            return;
        };
        let Some(target) = target_of(&ctrl) else {
            return;
        };
        let payload = match ctrl {
            Control::Toggle(_) => Some(Variant::Bool(value != 0.0)),
            Control::Stepper(_) | Control::Slider(_) => Some(Variant::Double(value)),
            _ => None,
        };
        self.dispatch_target(&target, payload);
    }

    fn activate_key(&mut self, key: &str) -> bool {
        if key.is_empty() {
            return false;
        }
        let found = self.lines.iter().enumerate().find_map(|(row, line)| {
            if key_of_line(&line.view.content) == key {
                return Some((row, None));
            }
            if let LineContent::Row(r) = &line.view.content {
                for (i, c) in r.controls.iter().enumerate() {
                    if key_of(c) == key {
                        return Some((row, Some(i)));
                    }
                }
            }
            None
        });
        if let Some((row, control)) = found {
            match control {
                Some(i) => self.activate_control(row, i, 0.0),
                None => self.activate(row),
            }
            return true;
        }
        self.activate_pager_key(key)
    }

    fn submit_text(&mut self, row: usize, control: usize, text: &str) -> bool {
        let Some(ctrl) = self.control_at(row, control).cloned() else {
            return false;
        };
        let action = match ctrl {
            Control::Input(i) => i.action,
            Control::DateField(d) => d.action,
            _ => return false,
        };
        if action.name.is_empty() {
            return false;
        }
        self.run_action(&action, Some(Variant::String(text.to_owned())));
        true
    }

    fn enter_value(&mut self, row: usize, control: usize, text: &str) -> bool {
        let Some(Control::Stepper(s)) = self.control_at(row, control).cloned() else {
            return false;
        };
        let Some(parsed) = parse_number(text, &s.unit) else {
            return false;
        };
        if format_number(parsed, false) == format_number(s.value, false) {
            return false;
        }
        self.run_action(&s.action, Some(Variant::Double(parsed)));
        true
    }

    fn activate_tab(&mut self, row: usize, index: usize) {
        let target = match self.lines.get(row).map(|l| &l.view.content) {
            Some(LineContent::Tabs(tabs)) => tabs.items.get(index).map(|t| t.target.clone()),
            _ => None,
        };
        if let Some(target) = target {
            self.dispatch_target(&Target::View(target), None);
        }
    }

    fn turn_page(&mut self, row: usize, step: i32) {
        let target = match self.lines.get(row).map(|l| &l.view.content) {
            Some(LineContent::Pager(pager)) => {
                pager_step_for(pager, step).map(|s| s.target.clone())
            }
            _ => None,
        };
        if let Some(target) = target {
            self.dispatch_target(&Target::View(target), None);
        }
    }

    fn stop_timer(&mut self) {
        self.host.borrow_mut().timers.remove(&self.extension);
    }

    fn activate_day(&mut self, row: usize, date: &str) {
        let action = match self.lines.get(row).map(|l| &l.view.content) {
            Some(LineContent::Month(m)) => m
                .days
                .iter()
                .find(|d| d.date == date)
                .and_then(|d| d.action.clone()),
            _ => None,
        };
        if let Some(action) = action {
            self.run_action(&action, None);
        }
    }

    fn show_pictures(&mut self, row: usize) -> usize {
        let Some(LineContent::Pictures(p)) = self.lines.get(row).map(|l| l.view.content.clone())
        else {
            return 0;
        };
        let mut count = 0;
        for pic in &p.items {
            if !pic.web {
                continue;
            }
            let state = self
                .web_pictures
                .get(&pic.src)
                .map_or("ask", |s| s.state.as_str());
            if state == "ask" || state == "failed" {
                self.web_pictures.insert(
                    pic.src.clone(),
                    PictureShown {
                        state: "loading".into(),
                        url: String::new(),
                        error: String::new(),
                    },
                );
                self.loaded_web_urls.push(pic.src.clone());
                count += 1;
            }
        }
        if count > 0 {
            let (shown, wait) = self.resolve_pictures(&p);
            if let Some(line) = self.lines.get_mut(row) {
                line.pictures = shown;
                line.waiting = wait;
            }
        }
        count
    }
}
