//! Macros, template variables, panels, and embeddable views (`workspacemacros.cpp`;
//! docs/EXTENSIONS.md "Macros", "Panels", "View blocks"; docs/TEMPLATES.md "Variables of
//! extensions").

use std::collections::HashMap;
use std::time::Instant;

use brulion_dates::{decimal_comma, iso_date, ui_locale_or};
use brulion_extensions::builtin::builtin_extension;
use brulion_extensions::macros::{
    MACRO_BUDGET_MS, MACRO_TIMEOUT_MS, MAX_MACROS_PER_PAGE, MacroCache, MacroRequest,
    macro_view_from, variable_text_from,
};
use brulion_extensions::{Status, Variant, VariantMap, vmap, vtext};
use brulion_markdown::{
    MacroSpan, MacroView, MacroViewState, find_macros_in_note, journal_date_from_path,
    macro_arguments, macro_markdown, macro_source, replace_macros,
};
use brulion_text::fold_key;
use brulion_tr::tr;
use brulion_util::paths;

use crate::events::{ExtensionTimer, ExtensionsEvent};
use crate::workspace_extensions::{ExportFile, WorkspaceExtensions, first_line};

/// Macros asked for within this time are kept and computed again when stale; older ones go.
const MACRO_KEEP_MS: i64 = 10 * 60 * 1000;
/// One slice of macro calls between two frames.
const MACRO_SLICE_MS: i64 = 25;
/// Total budget for computing macros during an export (`macro_texts`).
const EXPORT_MACRO_MS: i64 = 3000;
/// Total budget for computing macros when copying blocks (`with_macro_texts`).
const CLIPBOARD_MACRO_MS: i64 = 1000;
/// Timeout for a single template variable call (`template_variable`).
const VARIABLE_TIMEOUT_MS: i64 = 1000;
/// Maximum number of cached macro entries kept after pruning (`MacroCache::prune`).
const MAX_MACRO_CACHE_ENTRIES: usize = 4000;

impl WorkspaceExtensions {
    /// Cached view of `macro_span` in note `path`, scheduling deferred evaluation if needed.
    /// Never runs Luau synchronously.
    pub fn macro_view(&mut self, macro_span: &MacroSpan, path: &str) -> MacroView {
        let mut view = MacroView::default();
        let id = &macro_span.extension;
        if !self.engine.as_ref().is_some_and(|e| e.is_loaded(id)) {
            view.state = MacroViewState::Unknown;
            for e in self.pages.values() {
                if e.run_id != *id || e.state == "duplicate" {
                    continue;
                }
                match e.state.as_str() {
                    "approval" => view.state = MacroViewState::Unapproved,
                    "off" | "builtinOff" => view.state = MacroViewState::Off,
                    "error" | "problem" => {
                        view.state = MacroViewState::Error;
                        view.message = e.message.clone();
                    }
                    "running" => view.state = MacroViewState::Pending,
                    _ => {}
                }
                break;
            }
            if view.state == MacroViewState::Unknown && !builtin_extension(id).id.is_empty() {
                view.state = if self.enabled.iter().any(|x| x == id) {
                    MacroViewState::Pending
                } else {
                    MacroViewState::Off
                };
            }
            return view;
        }
        let full_name = format!("{id}/{}", macro_span.name);
        if !self.macro_names.contains(&full_name) {
            view.state = MacroViewState::Unknown;
            return view;
        }
        let request = MacroRequest {
            extension: id.clone(),
            name: macro_span.name.clone(),
            arguments: macro_span.arguments.clone(),
            path: path.to_string(),
        };
        let key = MacroCache::key_of(&request);
        if !self.macros.ask(&key, &request, self.clock.monotonic_ms()) {
            view.state = MacroViewState::TooMany;
            view.message = tr!(
                "brulion::shell::WorkspaceExtensions",
                "more than %1 macros on this page",
                MAX_MACROS_PER_PAGE
            );
            return view;
        }
        if self.macros.needs_run(&key) {
            self.schedule_macros();
        }
        if let Some(known) = self.macros.view(&key) {
            return known;
        }
        view.state = MacroViewState::Pending;
        view
    }

    pub(crate) fn schedule_macros(&mut self) {
        if !self.macro_timer_active {
            self.macro_timer_active = true;
            self.start_timer(ExtensionTimer::MacroRun, 0, false);
        }
    }

    fn macro_context(&self, arguments: &str, path: &str) -> VariantMap {
        let args: Vec<Variant> = macro_arguments(arguments)
            .into_iter()
            .map(Variant::String)
            .collect();
        let mut ctx = VariantMap::new();
        ctx.insert("args".into(), Variant::List(args));
        ctx.insert("text".into(), vtext(arguments));
        ctx.insert("path".into(), vtext(path));
        if path.is_empty() {
            return ctx;
        }
        if let Some(index) = &self.index {
            let idx = index.borrow();
            let title = idx
                .note(path)
                .filter(|n| !n.title.is_empty())
                .map(|n| n.title.clone())
                .unwrap_or_else(|| paths::page_title(path).to_string());
            ctx.insert("page".into(), vtext(title));
            if let Some(day) = journal_date_from_path(path, idx.config()) {
                ctx.insert("date".into(), vtext(iso_date(day)));
            }
        } else {
            ctx.insert("page".into(), vtext(paths::page_title(path)));
        }
        ctx
    }

    /// Compute one time-sliced round of pending/stale macros (`runMacros`).
    pub fn run_macros(&mut self) {
        if self.engine.is_none() {
            return;
        }
        if self.is_engine_running() || self.is_waiting() {
            self.macro_timer_active = true;
            self.start_timer(ExtensionTimer::MacroRun, 200, false);
            return;
        }
        let now = self.clock.monotonic_ms();
        let keys = self.macros.pending(now - MACRO_KEEP_MS);
        let slice_start = Instant::now();
        for key in keys {
            if slice_start.elapsed().as_millis() as i64 >= MACRO_SLICE_MS {
                self.macro_timer_active = true;
                self.start_timer(ExtensionTimer::MacroRun, 16, false);
                return;
            }
            let Some(request) = self.macros.request(&key) else {
                continue;
            };
            if !self
                .engine
                .as_ref()
                .is_some_and(|e| e.is_loaded(&request.extension))
            {
                continue;
            }
            self.compute_macro(&key, &request, now);
        }
        self.macro_spent_ms.clear();
        self.macros
            .prune(now - MACRO_KEEP_MS, MAX_MACRO_CACHE_ENTRIES);
    }

    fn compute_macro(&mut self, key: &str, request: &MacroRequest, now: i64) -> MacroView {
        let comma = decimal_comma(ui_locale_or(&self.language));
        let mut view = MacroView::default();
        let mut reads = brulion_extensions::Reads::default();
        let failed: bool;
        let spent = self.macro_spent_ms.get(&request.path).copied().unwrap_or(0);
        if spent >= MACRO_BUDGET_MS {
            view.state = MacroViewState::TooMany;
            view.message = tr!(
                "brulion::shell::WorkspaceExtensions",
                "the page's macros took too long"
            );
            reads.everything = true;
            failed = true;
        } else {
            let ctx = self.macro_context(&request.arguments, &request.path);
            let call_start = Instant::now();
            let (r, recorded) = {
                let engine = self.engine.as_ref().expect("engine started");
                engine.start_recording();
                let res =
                    engine.run_macro(&request.extension, &request.name, &ctx, MACRO_TIMEOUT_MS);
                let rec = engine.stop_recording();
                (res, rec)
            };
            self.drain_bridge();
            reads = recorded;
            let elapsed = call_start.elapsed().as_millis() as i64;
            *self.macro_spent_ms.entry(request.path.clone()).or_insert(0) += elapsed;
            if r.ok() {
                view = macro_view_from(&r.value, comma);
                failed = view.state != MacroViewState::Ok;
            } else {
                failed = true;
                view.state = MacroViewState::Error;
                view.message = first_line(&r.error).to_string();
                if r.status == Status::Timeout {
                    self.macros.count_timeout(key);
                    view.message = tr!(
                        "brulion::shell::WorkspaceExtensions",
                        "took longer than %1 ms",
                        MACRO_TIMEOUT_MS
                    );
                    reads.everything = true;
                }
            }
        }
        let changed = self.macros.store(key, view.clone(), reads, failed, now);
        if changed && view.state == MacroViewState::Error {
            let macro_text = macro_source(&request.extension, &request.name, &request.arguments);
            self.console.append(
                "error",
                format!("{macro_text}: {}", view.message),
                self.title(&request.extension),
            );
            log::info!("macro {macro_text} failed: {}", view.message);
        }
        if changed {
            self.note_macros_changed();
        }
        view
    }

    /// Resolve macro texts for exported files within a 3 s budget (`macroTexts`).
    pub fn macro_texts(
        &mut self,
        files: &[ExportFile],
    ) -> HashMap<String, HashMap<String, String>> {
        let mut out: HashMap<String, HashMap<String, String>> = HashMap::new();
        if self.engine.is_none() || self.is_engine_running() {
            return out;
        }
        let budget = Instant::now();
        let now = self.clock.monotonic_ms();
        for file in files {
            if !paths::is_markdown(&file.path) {
                continue;
            }
            let content = String::from_utf8_lossy(&file.data);
            if !content.contains("{{") {
                continue;
            }
            for m in find_macros_in_note(&content) {
                let compute = (budget.elapsed().as_millis() as i64) < EXPORT_MACRO_MS;
                if let Some(view) = self.document_macro(&m, &file.path, now, compute)
                    && view.state == MacroViewState::Ok
                {
                    let raw = content[m.from..m.to].to_string();
                    out.entry(file.path.clone())
                        .or_default()
                        .insert(raw, macro_markdown(&view));
                }
            }
        }
        out
    }

    /// Replace resolved macros inside copied Markdown blocks within a 1 s budget (`withMacroTexts`).
    pub fn with_macro_texts(&mut self, markdown: &str, path: &str) -> String {
        if self.engine.is_none() || self.is_engine_running() || !markdown.contains("{{") {
            return markdown.to_string();
        }
        let budget = Instant::now();
        let now = self.clock.monotonic_ms();
        replace_macros(markdown, |m| {
            let compute = (budget.elapsed().as_millis() as i64) < CLIPBOARD_MACRO_MS;
            let view = self.document_macro(m, path, now, compute)?;
            (view.state == MacroViewState::Ok).then(|| macro_markdown(&view))
        })
    }

    fn document_macro(
        &mut self,
        macro_span: &MacroSpan,
        path: &str,
        now: i64,
        compute: bool,
    ) -> Option<MacroView> {
        let full_name = format!("{}/{}", macro_span.extension, macro_span.name);
        if !self
            .engine
            .as_ref()
            .is_some_and(|e| e.is_loaded(&macro_span.extension))
            || !self.macro_names.contains(&full_name)
        {
            return None;
        }
        let request = MacroRequest {
            extension: macro_span.extension.clone(),
            name: macro_span.name.clone(),
            arguments: macro_span.arguments.clone(),
            path: path.to_string(),
        };
        let key = MacroCache::key_of(&request);
        if !self.macros.ask(&key, &request, now) {
            return None;
        }
        let mut view = self.macros.view(&key);
        if (view.is_none() || self.macros.is_stale(&key)) && compute {
            view = Some(self.compute_macro(&key, &request, now));
        }
        view
    }

    fn note_macros_changed(&mut self) {
        if !self.macros_changed_timer_active {
            self.macros_changed_timer_active = true;
            self.start_timer(ExtensionTimer::MacrosChanged, 30, false);
        }
    }

    pub(crate) fn macros_reset(&mut self) {
        let mut signature: Vec<String> = Vec::new();
        for (id, key) in &self.loaded_keys {
            let mark = if self.load_errors.contains_key(id) {
                "!"
            } else {
                ""
            };
            signature.push(format!("{id}={key}{mark}"));
        }
        for e in self.pages.values() {
            signature.push(format!("{}:{}", e.run_id, e.state));
        }
        signature.sort();
        let joined = signature.join("\n");
        if joined == self.macro_signature {
            return;
        }
        self.macro_signature = joined;
        self.macro_names.clear();
        if let Some(engine) = &self.engine {
            for m in engine.macros() {
                self.macro_names
                    .insert(format!("{}/{}", m.extension, m.name));
            }
        }
        self.macros.mark_all_stale();
        self.macro_spent_ms.clear();
        self.note_macros_changed();
        self.schedule_macros();
    }

    /// Autocomplete suggestions for `{{ext:...}}` macros (`macroSuggestions`).
    pub fn macro_suggestions(&self, filter: &str, limit: usize) -> Vec<Variant> {
        let Some(engine) = &self.engine else {
            return Vec::new();
        };
        let wanted = brulion_qt::simplified(&fold_key(filter));
        let mut found: Vec<(i32, VariantMap)> = Vec::new();
        for m in engine.macros() {
            let name = format!("{}/{}", m.extension, m.name);
            let folded = fold_key(&name);
            let rank = if wanted.is_empty()
                || fold_key(&m.name).starts_with(&wanted)
                || folded.starts_with(&wanted)
            {
                0
            } else if folded.contains(&wanted) {
                1
            } else if fold_key(&m.description).contains(&wanted)
                || fold_key(&self.title(&m.extension)).contains(&wanted)
            {
                2
            } else {
                continue;
            };
            let ext_title = self.title(&m.extension);
            let subtitle = if m.description.is_empty() {
                ext_title
            } else {
                format!("{} · {ext_title}", m.description)
            };
            let insert_text = if m.example.is_empty() {
                format!("ext:{name}")
            } else {
                format!("ext:{name} {}", m.example)
            };
            let mut row = VariantMap::new();
            row.insert("title".into(), vtext(name));
            row.insert("subtitle".into(), vtext(subtitle));
            row.insert("insertText".into(), vtext(insert_text));
            row.insert("hint".into(), vtext(m.arguments.join(", ")));
            row.insert("icon".into(), vtext("puzzle"));
            found.push((rank, row));
        }
        found.sort_by_key(|(rank, _)| *rank);
        found
            .into_iter()
            .take(limit)
            .map(|(_, row)| Variant::Map(row))
            .collect()
    }

    /// Evaluate a template variable `{{ext/name args}}` (`templateVariable`).
    pub fn template_variable(
        &mut self,
        extension: &str,
        name: &str,
        arguments: &str,
        context: &VariantMap,
    ) -> Option<String> {
        if !self.engine.as_ref().is_some_and(|e| e.is_loaded(extension)) || self.is_engine_running()
        {
            return None;
        }
        let path = context
            .get("path")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        let mut ctx = self.macro_context(arguments, &path);
        for key in ["page", "date", "template"] {
            if let Some(val) = context.get(key) {
                let s = val.to_qstring();
                if !s.is_empty() {
                    ctx.insert(key.into(), vtext(s));
                }
            }
        }
        let r = {
            let engine = self.engine.as_ref().expect("engine started");
            engine.run_variable(extension, name, &ctx, VARIABLE_TIMEOUT_MS)
        };
        self.drain_bridge();
        let variable = if arguments.is_empty() {
            format!("{{{{{extension}/{name}}}}}")
        } else {
            format!("{{{{{extension}/{name} {arguments}}}}}")
        };
        if r.status == Status::NotFound {
            return None;
        }
        if !r.ok() {
            let err = first_line(&r.error);
            self.console
                .append("error", format!("{variable}: {err}"), self.title(extension));
            self.emit_message(
                tr!(
                    "brulion::shell::WorkspaceExtensions",
                    "The template variable %1 failed: %2",
                    variable,
                    err
                ),
                "error",
            );
            return None;
        }
        let comma = decimal_comma(ui_locale_or(&self.language));
        let text = variable_text_from(&r.value, comma);
        if text.is_none() {
            let why = tr!(
                "brulion::shell::WorkspaceExtensions",
                "a template variable returns a text"
            );
            self.console
                .append("error", format!("{variable}: {why}"), self.title(extension));
            self.emit_message(
                tr!(
                    "brulion::shell::WorkspaceExtensions",
                    "The template variable %1 failed: %2",
                    variable,
                    why
                ),
                "error",
            );
        }
        text
    }

    /// Status summary for an extension referenced by a macro or view block (`macroExtension`).
    pub fn macro_extension(&self, extension: &str) -> VariantMap {
        let mut out = VariantMap::new();
        out.insert("state".into(), vtext("unknown"));
        out.insert("title".into(), vtext(extension));
        out.insert("path".into(), vtext(""));
        out.insert("line".into(), Variant::Int(-1));
        out.insert("message".into(), vtext(""));
        out.insert("builtin".into(), Variant::Bool(false));
        for e in self.pages.values() {
            if e.run_id != extension || e.state == "duplicate" {
                continue;
            }
            out.insert("title".into(), vtext(&e.page.title));
            out.insert("path".into(), vtext(&e.page.path));
            out.insert(
                "line".into(),
                Variant::Int(e.error_line.map_or(-1, |l| l as i64)),
            );
            out.insert("message".into(), vtext(&e.message));
            let state = match e.state.as_str() {
                "approval" => "approval",
                "off" | "builtinOff" => "off",
                "error" | "problem" => "error",
                _ => "running",
            };
            out.insert("state".into(), vtext(state));
            return out;
        }
        if !builtin_extension(extension).id.is_empty() {
            out.insert("title".into(), vtext(self.title(extension)));
            out.insert("builtin".into(), Variant::Bool(true));
            out.insert(
                "state".into(),
                vtext(if self.enabled.iter().any(|x| x == extension) {
                    "running"
                } else {
                    "off"
                }),
            );
        }
        out
    }

    pub fn approval_page_of(&self, extension: &str) -> String {
        let info = self.macro_extension(extension);
        if info.get("state").map(Variant::to_qstring).as_deref() == Some("approval") {
            info.get("path")
                .map(Variant::to_qstring)
                .unwrap_or_default()
        } else {
            String::new()
        }
    }

    /// Context params (`{path, page, date?}`) passed to an embedded view block or panel.
    pub fn note_params(&self, path: &str) -> VariantMap {
        let mut params = self.macro_context("", path);
        params.remove("args");
        params.remove("text");
        params
    }

    pub fn show_macro(&mut self, extension: &str, name: &str, arguments: &str) {
        self.events.push(ExtensionsEvent::MacroHelpRequested {
            extension: extension.to_string(),
            source: macro_source(extension, name, arguments),
        });
    }

    pub fn show_view(&mut self, extension: &str, view: &str) {
        self.events.push(ExtensionsEvent::MacroHelpRequested {
            extension: extension.to_string(),
            source: format!("{extension}/{view}"),
        });
    }

    /// Panel views declared for `kind` (`"page"`, `"journal"`, `"sidebar"`).
    pub fn panels(&self, kind: &str) -> Vec<Variant> {
        let Some(engine) = &self.engine else {
            return Vec::new();
        };
        let mut found: Vec<(String, Variant)> = Vec::new();
        for v in engine.views() {
            if v.panel.is_empty() || (v.panel != kind && (v.panel != "all" || kind == "sidebar")) {
                continue;
            }
            let shown = if v.label.is_empty() {
                self.title(&v.extension)
            } else {
                v.label.clone()
            };
            let icon = if v.icon.is_empty() {
                "puzzle".to_string()
            } else {
                v.icon.clone()
            };
            found.push((
                shown.to_lowercase(),
                vmap([
                    ("extension", vtext(v.extension)),
                    ("view", vtext(v.name)),
                    ("title", vtext(shown)),
                    ("icon", vtext(icon)),
                ]),
            ));
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found.into_iter().map(|(_, v)| v).collect()
    }

    /// Embeddable views (every view with a non-empty label, sorted case-insensitively).
    pub fn embeddable_views(&self) -> Vec<Variant> {
        let Some(engine) = &self.engine else {
            return Vec::new();
        };
        let mut found: Vec<(String, Variant)> = Vec::new();
        for v in engine.views() {
            if v.label.is_empty() {
                continue;
            }
            let icon = if v.icon.is_empty() {
                "puzzle".to_string()
            } else {
                v.icon.clone()
            };
            let source = format!("{}/{}", v.extension, v.name);
            found.push((
                v.label.to_lowercase(),
                vmap([
                    ("extension", vtext(v.extension)),
                    ("view", vtext(v.name)),
                    ("title", vtext(v.label)),
                    ("icon", vtext(icon)),
                    ("source", vtext(source)),
                ]),
            ));
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found.into_iter().map(|(_, v)| v).collect()
    }
}
