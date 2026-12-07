//! UI-free view model for extension views (`extensionviewmodel.{h,cpp}`; docs/EXTENSIONS.md
//! "Views drawn by Atrament"):
//!
//! * [`ExtensionControlsModel`] — controls inside one row or header (checks, steppers, inputs,
//!   selects, sliders, date fields, toggles, progress bars, buttons, links, menus) with in-place
//!   updates when control kinds match.
//! * [`ExtensionViewModel`] — lines of a rendered extension view (headings, text, empty states,
//!   Markdown with rendered HTML & plain text, stats, dividers, links, buttons, rows, month
//!   calendars, charts, tables, heatmaps, pictures, headers, tabs, timers, pagers), keyboard
//!   shortcuts, menus, actions, and picture loading.

use std::rc::Rc;

use brulion_dates::{decimal_comma, ui_locale_or};
use brulion_extensions::text::left;
use brulion_extensions::viewtree::{
    self as vt, ButtonLook, Chart, ChartKind, CheckState, Control, Line as TreeLine, LineContent,
    MAX_INPUT, Menu, Month, Pager, PagerStep, Picture, Pictures, Stats, Tabs, Target, TextSize,
    Tone, ViewAction, card_part_name, check_state_name, control_kind_name, day_state_name,
    format_number, key_of, key_of_line, line_kind_name, menu_icon, menu_of, parse_number,
    parse_view, shown_text, snapped as snap_slider, step_number, target_of, target_of_line,
    tone_name,
};
use brulion_extensions::{Variant, VariantExt, VariantMap, vmap, vtext};
use brulion_index::VaultIndex;
use brulion_markdown::{
    BlockDocument, BlockEntry, BlockKind, ChipColors, InlineRenderer, Palette, RenderContext,
    fenced_code, journal_link_title, parse_view_block, rendered_text_from_html,
};
use brulion_util::paths;

use crate::events::{ModelEvent, Roles, ViewModelEvent};
use crate::host::{PictureHost, WebPictureState};
use crate::workspace_extensions::WorkspaceExtensions;

// ---- Markdown block rendering -------------------------------------------------------------------

/// Kind of one [`MarkdownBlock`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkdownBlockKind {
    Words,
    Preformatted,
    Rule,
}

/// One rendered block inside a `brulion.ui.markdown` line (`ExtensionViewModel::MarkdownBlock`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownBlock {
    pub kind: MarkdownBlockKind,
    /// Rendered inline HTML for `Words`, raw text for `Preformatted`, empty for `Rule`.
    pub html: String,
    pub indent: usize,
    pub below: usize,
}

/// Parse a QML palette map (`BlockEditor.rendererPalette`) into a [`Palette`].
pub fn palette_of(map: &VariantMap) -> Palette {
    let mut p = Palette::default();
    let get = |key: &str, fallback: &str| -> String {
        map.get(key)
            .filter(|v| !v.is_null())
            .map(Variant::to_qstring)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback.to_string())
    };
    p.link = get("link", &p.link);
    p.unresolved = get("unresolved", &p.unresolved);
    p.muted = get("muted", &p.muted);
    p.code_background = get("codeBackground", &p.code_background);
    p.highlight_background = get("highlightBackground", &p.highlight_background);
    let chip = |name: &str, c: &mut ChipColors| {
        c.foreground = get(&format!("{name}Fg"), &c.foreground);
        c.background = get(&format!("{name}Bg"), &c.background);
    };
    chip("tag", &mut p.tag);
    chip("due", &mut p.due);
    chip("overdue", &mut p.overdue);
    chip("scheduled", &mut p.scheduled);
    chip("reminder", &mut p.reminder);
    chip("alarm", &mut p.alarm);
    chip("recurrence", &mut p.recurrence);
    chip("done", &mut p.done);
    chip("neutral", &mut p.neutral);
    p
}

/// Split `markdown` into [`MarkdownBlock`]s using `context` (`ExtensionViewModel::markdownBlocks`).
pub fn markdown_blocks(markdown: &str, context: &RenderContext<'_>) -> Vec<MarkdownBlock> {
    let doc = BlockDocument::new(markdown);
    let renderer = InlineRenderer::new(context.clone());
    let mut out = Vec::new();
    for i in 0..doc.count() {
        if let Some(block) = markdown_block(doc.at(i), &renderer) {
            out.push(block);
        }
    }
    if let Some(last) = out.last_mut() {
        last.below = 0;
    }
    out
}

/// Render a single [`BlockEntry`] into a [`MarkdownBlock`] (`ExtensionViewModel::markdownBlock`).
pub fn markdown_block(b: &BlockEntry, renderer: &InlineRenderer<'_>) -> Option<MarkdownBlock> {
    let indent = b.depth * 18;
    let below = if b.trailing.contains('\n') {
        10
    } else if b.kind == BlockKind::ListItem {
        2
    } else {
        6
    };
    if matches!(
        b.kind,
        BlockKind::Code | BlockKind::Table | BlockKind::Html | BlockKind::Frontmatter
    ) {
        return Some(MarkdownBlock {
            kind: MarkdownBlockKind::Preformatted,
            html: if b.kind == BlockKind::Code {
                fenced_code(&b.body)
            } else {
                b.body.clone()
            },
            indent,
            below,
        });
    }
    if b.kind == BlockKind::Rule {
        return Some(MarkdownBlock {
            kind: MarkdownBlockKind::Rule,
            html: String::new(),
            indent: 0,
            below: 0,
        });
    }
    let mut html = renderer.render_block(&b.body, b.kind);
    if b.kind == BlockKind::Heading {
        html = format!("<b>{html}</b>");
    }
    if b.kind == BlockKind::ListItem && b.task_status.is_none() {
        if let Some(marker) = ordered_list_marker(&b.prefix) {
            html = format!("{marker}&nbsp;{html}");
        } else {
            html = format!("•&nbsp;{html}");
        }
    }
    if html.is_empty() {
        return None;
    }
    Some(MarkdownBlock {
        kind: MarkdownBlockKind::Words,
        html,
        indent,
        below,
    })
}

fn ordered_list_marker(prefix: &str) -> Option<&str> {
    let trimmed = prefix.trim_start();
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let after = trimmed.as_bytes().get(digits)?;
    if *after == b'.' || *after == b')' {
        Some(&trimmed[..=digits])
    } else {
        None
    }
}

/// Combine [`MarkdownBlock`]s into safe rich-text HTML (`ExtensionViewModel::markdownHtml`).
pub fn markdown_html(blocks: &[MarkdownBlock]) -> String {
    let mut out = String::new();
    for b in blocks {
        match b.kind {
            MarkdownBlockKind::Preformatted => {
                out.push_str(&format!(
                    "<pre style=\"white-space:pre-wrap; margin-top:0px; margin-bottom:{}px; margin-left:{}px;\">{}</pre>",
                    b.below,
                    b.indent,
                    InlineRenderer::escape(&b.html)
                ));
            }
            MarkdownBlockKind::Rule => out.push_str("<hr/>"),
            MarkdownBlockKind::Words => {
                out.push_str(&format!(
                    "<p style=\"margin-top:0px; margin-bottom:{}px; margin-left:{}px;\">{}</p>",
                    b.below, b.indent, b.html
                ));
            }
        }
    }
    out
}

/// Extract simplified plain text from rendered HTML blocks (for screen readers, replacing
/// `QTextDocumentFragment::fromHtml(html).toPlainText().simplified()`).
pub fn markdown_plain(blocks: &[MarkdownBlock]) -> String {
    let mut parts = Vec::new();
    for b in blocks {
        match b.kind {
            MarkdownBlockKind::Preformatted => {
                let s = brulion_qt::simplified(&b.html);
                if !s.is_empty() {
                    parts.push(s);
                }
            }
            MarkdownBlockKind::Rule => {}
            MarkdownBlockKind::Words => {
                let rendered = rendered_text_from_html(&b.html, &[]);
                let s = brulion_qt::simplified(&rendered.text);
                if !s.is_empty() {
                    parts.push(s);
                }
            }
        }
    }
    brulion_qt::simplified(&parts.join(" "))
}

// ---- ExtensionControlsModel ---------------------------------------------------------------------

/// Role names matching `ExtensionControlsModel::roleNames()`.
pub const CONTROL_ROLES: &[&str] = &[
    "controlType",
    "controlText",
    "controlPage",
    "controlChecked",
    "controlValue",
    "controlStep",
    "controlUnit",
    "controlIndex",
    "controlMuted",
    "controlDisplay",
    "controlNumber",
    "controlState",
    "controlLabel",
    "controlIcon",
    "controlTone",
    "controlHasMenu",
    "controlKey",
    "controlPrimary",
    "controlHint",
    "controlStyled",
    "controlPlaceholder",
    "controlMultiline",
    "controlSubmit",
    "controlKeep",
    "controlMin",
    "controlMax",
];

/// Controls inside a single row or header (`ExtensionControlsModel`).
#[derive(Debug, Clone, Default)]
pub struct ExtensionControlsModel {
    controls: Vec<Control>,
    comma: bool,
    events: Vec<ModelEvent>,
}

impl ExtensionControlsModel {
    pub fn new(controls: Vec<Control>, comma: bool) -> Self {
        Self {
            controls,
            comma,
            events: Vec::new(),
        }
    }

    pub fn role_names() -> &'static [&'static str] {
        CONTROL_ROLES
    }

    pub fn row_count(&self) -> usize {
        self.controls.len()
    }

    pub fn controls(&self) -> &[Control] {
        &self.controls
    }

    pub fn control(&self, index: usize) -> Option<&Control> {
        self.controls.get(index)
    }

    pub fn same_kinds(&self, controls: &[Control]) -> bool {
        same_control_kinds(&self.controls, controls)
    }

    /// Read a control's role by index into [`CONTROL_ROLES`].
    pub fn value(&self, row: usize, role: usize) -> Variant {
        let Some(c) = self.controls.get(row) else {
            return Variant::Null;
        };
        let look = control_look(c);
        match role {
            0 => vtext(control_kind_name(c)),
            1 => vtext(shown_text(c)),
            2 => match c {
                Control::Link(l) => vtext(&l.target.page),
                _ => vtext(""),
            },
            3 => Variant::Bool(match c {
                Control::Toggle(t) => t.on,
                Control::Check(ch) => ch.state == CheckState::Done,
                _ => false,
            }),
            4 => Variant::Double(control_value(c)),
            5 => Variant::Double(control_step(c)),
            6 => vtext(control_unit(c)),
            7 => Variant::Int(row as i64),
            8 => Variant::Bool(matches!(c, Control::Text(t) if t.muted)),
            9 => {
                let unit = control_unit(c);
                let num = format_number(control_value(c), self.comma);
                vtext(if unit.is_empty() {
                    num
                } else {
                    format!("{num} {unit}")
                })
            }
            10 => vtext(format_number(control_value(c), self.comma)),
            11 => match c {
                Control::Check(ch) => vtext(check_state_name(ch.state)),
                _ => vtext(""),
            },
            12 => vtext(control_label(c)),
            13 => vtext(control_icon(c)),
            14 => vtext(tone_name(control_tone(c))),
            15 => Variant::Bool(!menu_of(c).is_empty()),
            16 => vtext(key_of(c)),
            17 => Variant::Bool(look.is_some_and(|l| l.primary)),
            18 => vtext(look.map(|l| l.hint.as_str()).unwrap_or("")),
            19 => Variant::Bool(matches!(c, Control::Open(o) if o.styled)),
            20 => match c {
                Control::Input(i) => vtext(&i.placeholder),
                _ => vtext(""),
            },
            21 => Variant::Bool(matches!(c, Control::Input(i) if i.multiline)),
            22 => match c {
                Control::Input(i) => vtext(&i.submit),
                _ => vtext(""),
            },
            23 => Variant::Bool(matches!(c, Control::Input(i) if i.keep)),
            24 => Variant::Double(match c {
                Control::Slider(s) => s.min,
                _ => 0.0,
            }),
            25 => Variant::Double(control_max(c)),
            _ => Variant::Null,
        }
    }

    /// Read a control's role by QML role name (e.g. `"controlDisplay"`).
    pub fn role_by_name(&self, row: usize, name: &str) -> Variant {
        CONTROL_ROLES
            .iter()
            .position(|&r| r == name)
            .map_or(Variant::Null, |role| self.value(row, role))
    }

    /// Update controls in place when kinds match, else emit `ModelEvent::Reset`.
    pub fn update(&mut self, controls: Vec<Control>, comma: bool) {
        if !self.same_kinds(&controls) {
            self.controls = controls;
            self.comma = comma;
            self.events.push(ModelEvent::Reset);
            return;
        }
        let before: Vec<Vec<Variant>> = (0..self.controls.len())
            .map(|i| (0..CONTROL_ROLES.len()).map(|r| self.value(i, r)).collect())
            .collect();
        self.controls = controls;
        self.comma = comma;
        for (i, prev) in before.iter().enumerate() {
            let changed: Vec<usize> = (0..CONTROL_ROLES.len())
                .filter(|&r| self.value(i, r) != prev[r])
                .collect();
            if !changed.is_empty() {
                self.events.push(ModelEvent::Changed {
                    first: i,
                    last: i,
                    roles: Roles::Some(changed),
                });
            }
        }
    }

    pub fn take_events(&mut self) -> Vec<ModelEvent> {
        std::mem::take(&mut self.events)
    }
}

// ---- ExtensionViewModel -------------------------------------------------------------------------

/// Role names matching `ExtensionViewModel::roleNames()`.
pub const VIEW_ROLES: &[&str] = &[
    "lineType",
    "lineText",
    "lineTitle",
    "lineMuted",
    "linePage",
    "lineCells",
    "lineChartData",
    "lineChartSource",
    "lineControls",
    "lineHasControls",
    "lineIcon",
    "lineTone",
    "lineCard",
    "lineMonth",
    "lineDays",
    "lineHtml",
    "lineSize",
    "lineAlign",
    "lineItems",
    "lineKey",
    "linePrimary",
    "lineHint",
    "lineStyled",
    "lineBare",
];

const VIEW_ROLE_TEXT: usize = 1;
const VIEW_ROLE_CONTROLS: usize = 8;
const VIEW_ROLE_HAS_CONTROLS: usize = 9;
const VIEW_ROLE_ITEMS: usize = 18;
const VIEW_ROLE_HINT: usize = 21;

#[derive(Debug, Clone)]
struct ViewLine {
    view: TreeLine,
    controls: Option<ExtensionControlsModel>,
    blocks: Vec<MarkdownBlock>,
    html: String,
    plain: String,
    pictures: Vec<WebPictureState>,
    waiting: String,
}

/// UI-free list model for a rendered extension view (`ExtensionViewModel`).
pub struct ExtensionViewModel {
    extension: String,
    view: String,
    params: VariantMap,
    param_key: String,
    palette: VariantMap,
    source: String,
    source_problem: String,
    note_path: String,
    place: String,
    live: bool,
    stale: bool,
    refresh_pending: bool,
    updating: bool,
    shown: bool,
    shown_extension: String,
    shown_view: String,
    shown_params: VariantMap,
    extension_state: String,
    error: String,
    revision: i64,
    lines: Vec<ViewLine>,
    picture_host: Option<Rc<dyn PictureHost>>,
    events: Vec<ViewModelEvent>,
}

impl std::fmt::Debug for ExtensionViewModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExtensionViewModel")
            .field("extension", &self.extension)
            .field("view", &self.view)
            .field("rows", &self.lines.len())
            .field("live", &self.live)
            .field("stale", &self.stale)
            .field("error", &self.error)
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

impl Default for ExtensionViewModel {
    fn default() -> Self {
        Self::new()
    }
}

impl ExtensionViewModel {
    pub fn new() -> Self {
        Self {
            extension: String::new(),
            view: String::new(),
            params: VariantMap::new(),
            param_key: String::new(),
            palette: VariantMap::new(),
            source: String::new(),
            source_problem: String::new(),
            note_path: String::new(),
            place: String::new(),
            live: true,
            stale: false,
            refresh_pending: false,
            updating: false,
            shown: false,
            shown_extension: String::new(),
            shown_view: String::new(),
            shown_params: VariantMap::new(),
            extension_state: String::new(),
            error: String::new(),
            revision: 0,
            lines: Vec::new(),
            picture_host: None,
            events: Vec::new(),
        }
    }

    pub fn role_names() -> &'static [&'static str] {
        VIEW_ROLES
    }

    pub fn set_picture_host(&mut self, host: Option<Rc<dyn PictureHost>>) {
        self.picture_host = host;
    }

    pub fn row_count(&self) -> usize {
        self.lines.len()
    }

    pub fn extension(&self) -> &str {
        &self.extension
    }

    pub fn view(&self) -> &str {
        &self.view
    }

    pub fn params(&self) -> &VariantMap {
        &self.params
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn source_problem(&self) -> &str {
        &self.source_problem
    }

    pub fn note_path(&self) -> &str {
        &self.note_path
    }

    pub fn place(&self) -> &str {
        &self.place
    }

    pub fn live(&self) -> bool {
        self.live
    }

    pub fn stale(&self) -> bool {
        self.stale
    }

    pub fn refresh_pending(&self) -> bool {
        self.refresh_pending
    }

    pub fn extension_state(&self) -> &str {
        &self.extension_state
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    pub fn revision(&self) -> i64 {
        self.revision
    }

    /// Whether the view begins with a `brulion.ui.header` line (`hasHeader`).
    pub fn has_header(&self) -> bool {
        self.lines
            .iter()
            .any(|l| matches!(l.view.content, LineContent::Header(_)))
    }

    /// Access the controls sub-model of `row` (if the line is a `Row` or `Header` with a button).
    pub fn controls(&self, row: usize) -> Option<&ExtensionControlsModel> {
        self.lines.get(row).and_then(|l| l.controls.as_ref())
    }

    pub fn controls_mut(&mut self, row: usize) -> Option<&mut ExtensionControlsModel> {
        self.lines.get_mut(row).and_then(|l| l.controls.as_mut())
    }

    /// Access the parsed Markdown blocks of `row`.
    pub fn line_markdown_blocks(&self, row: usize) -> &[MarkdownBlock] {
        self.lines.get(row).map_or(&[], |l| &l.blocks)
    }

    /// Read a line's role by index into [`VIEW_ROLES`].
    pub fn role_value(&self, row: usize, role: usize) -> Variant {
        let Some(l) = self.lines.get(row) else {
            return Variant::Null;
        };
        self.role_of(l, role)
    }

    /// Read a line's role by QML role name (e.g. `"lineType"`, `"lineHtml"`, `"lineItems"`).
    pub fn role_by_name(&self, row: usize, name: &str) -> Variant {
        VIEW_ROLES
            .iter()
            .position(|&r| r == name)
            .map_or(Variant::Null, |role| self.role_value(row, role))
    }

    pub fn take_events(&mut self) -> Vec<ViewModelEvent> {
        std::mem::take(&mut self.events)
    }

    // ---- property setters -----------------------------------------------------------------------

    pub fn set_extension(&mut self, extension: impl Into<String>) {
        let extension = extension.into();
        if self.extension == extension {
            return;
        }
        self.extension = extension;
        self.events.push(ViewModelEvent::ViewChanged);
        self.schedule_refresh();
    }

    pub fn set_view(&mut self, view: impl Into<String>) {
        let view = view.into();
        if self.view == view {
            return;
        }
        self.view = view;
        self.events.push(ViewModelEvent::ViewChanged);
        self.schedule_refresh();
    }

    pub fn set_params(&mut self, params: VariantMap) {
        if self.params == params {
            return;
        }
        self.params = params;
        self.events.push(ViewModelEvent::ViewChanged);
        self.schedule_refresh();
    }

    pub fn set_palette(&mut self, palette: VariantMap) {
        if self.palette == palette {
            return;
        }
        self.palette = palette;
        self.events.push(ViewModelEvent::ViewChanged);
        self.schedule_refresh();
    }

    pub fn set_source(&mut self, source: impl Into<String>) {
        let source = source.into();
        if self.source == source {
            return;
        }
        self.source = source.clone();
        let block = parse_view_block(&source);
        self.source_problem = block.problem;
        self.events.push(ViewModelEvent::ViewChanged);
        self.set_extension(block.extension);
        self.set_view(block.view);
        self.set_params(block.params);
    }

    pub fn set_note_path(&mut self, path: impl Into<String>) {
        let path = path.into();
        if self.note_path == path {
            return;
        }
        self.note_path = path;
        self.events.push(ViewModelEvent::ViewChanged);
        self.schedule_refresh();
    }

    pub fn set_place(&mut self, place: impl Into<String>) {
        let place = place.into();
        if self.place == place {
            return;
        }
        self.place = place;
        self.events.push(ViewModelEvent::ViewChanged);
        self.schedule_refresh();
    }

    pub fn set_live(&mut self, live: bool) {
        if self.live == live {
            return;
        }
        self.live = live;
        self.events.push(ViewModelEvent::LiveChanged);
        if self.live && self.stale {
            self.schedule_refresh();
        }
    }

    pub fn set_param_key(&mut self, key: impl Into<String>) {
        let key = key.into();
        if self.param_key == key {
            return;
        }
        self.param_key = key;
        self.events.push(ViewModelEvent::ViewChanged);
    }

    pub fn set_param_value(&mut self, value: &str) {
        if !self.param_key.is_empty() {
            let key = self.param_key.clone();
            self.set_param(&key, value);
        }
    }

    pub fn set_param(&mut self, key: &str, value: &str) {
        let mut params = self.params.clone();
        if value.is_empty() {
            params.remove(key);
        } else {
            params.insert(key.to_string(), vtext(value));
        }
        self.set_params(params);
    }

    pub fn set_route_params(&mut self, route: &VariantMap) {
        let mut params = route.clone();
        for key in ["view", "extension", "name", "title"] {
            params.remove(key);
        }
        self.set_params(params);
    }

    pub fn route_for(
        &self,
        extensions: Option<&WorkspaceExtensions>,
        view: &str,
        params: &VariantMap,
    ) -> VariantMap {
        let mut route = params.clone();
        route.insert("view".into(), vtext("extension"));
        route.insert("extension".into(), vtext(&self.extension));
        route.insert("name".into(), vtext(view));
        let title = extensions
            .map(|e| e.view_title(&self.extension, view))
            .unwrap_or_else(|| view.to_string());
        route.insert("title".into(), vtext(title));
        route
    }

    pub fn tab_route(&self, route_view: &str, view: &str, params: &VariantMap) -> VariantMap {
        let mut route = VariantMap::new();
        for (k, v) in params {
            let text = v.to_qstring();
            if !text.is_empty() {
                route.insert(k.clone(), vtext(text));
            }
        }
        route.insert("view".into(), vtext(route_view));
        route.insert("tab".into(), vtext(view));
        route
    }

    pub fn schedule_refresh(&mut self) {
        self.refresh_pending = true;
    }

    // ---- rendering ------------------------------------------------------------------------------

    pub fn refresh(&mut self, extensions: &mut WorkspaceExtensions) {
        self.render(extensions, true);
    }

    fn ready_to_draw(&mut self, extensions: &WorkspaceExtensions) -> bool {
        if self.updating {
            self.schedule_refresh();
            return false;
        }
        self.refresh_pending = false;
        if !self.live {
            if !self.stale {
                self.stale = true;
                self.events.push(ViewModelEvent::StaleChanged);
            }
            return false;
        }
        if self.stale {
            self.stale = false;
            self.events.push(ViewModelEvent::StaleChanged);
        }
        !extensions.is_waiting()
    }

    fn why_nothing(&self, extensions: &WorkspaceExtensions, root: &VariantMap) -> String {
        if !root.is_empty() || self.extension.is_empty() {
            return String::new();
        }
        let state = extensions
            .macro_extension(&self.extension)
            .get("state")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        if state == "running" {
            String::new()
        } else {
            state
        }
    }

    pub fn render(&mut self, extensions: &mut WorkspaceExtensions, reshape: bool) {
        if !self.ready_to_draw(extensions) {
            return;
        }
        let mut error = String::new();
        let root = if !self.extension.is_empty() && !self.view.is_empty() {
            let params = self.render_params(extensions);
            match extensions.render(&self.extension, &self.view, &params) {
                Ok(map) => map,
                Err(e) => {
                    error = e;
                    VariantMap::new()
                }
            }
        } else {
            VariantMap::new()
        };
        self.extension_state = self.why_nothing(extensions, &root);
        let lines = self.lines_of(extensions, &root);
        let in_place = self.same_shape(&lines, reshape);
        if !in_place && !reshape {
            self.schedule_refresh();
            return;
        }
        let comma = decimal_comma(ui_locale_or(extensions.language()));
        self.updating = true;
        if in_place {
            self.change_in_place(lines, comma);
        } else {
            self.replace_lines(lines, comma);
        }
        self.updating = false;
        if self.error != error {
            self.error = error;
            self.events.push(ViewModelEvent::ErrorChanged);
        }
        self.revision += 1;
        self.events.push(ViewModelEvent::ViewChanged);
    }

    fn render_params(&self, extensions: &WorkspaceExtensions) -> VariantMap {
        let mut params = self.params.clone();
        if !self.place.is_empty() && !params.contains_key("shown") {
            params.insert("shown".into(), vtext(&self.place));
        }
        if self.note_path.is_empty() {
            return params;
        }
        let note = extensions.note_params(&self.note_path);
        for (k, v) in note {
            params.entry(k).or_insert(v);
        }
        params
    }

    fn markdown_context(&self, extensions: &WorkspaceExtensions) -> RenderContext<'static> {
        let locale = ui_locale_or(extensions.language());
        let today = extensions.today();
        let mut context = RenderContext {
            today: Some(today),
            locale,
            palette: palette_of(&self.palette),
            ..RenderContext::default()
        };
        if let Some(index_rc) = extensions.index_rc() {
            let cfg = index_rc.borrow().config().clone();
            let idx_for_resolve = index_rc.clone();
            context.resolve_page = Some(Rc::new(move |target: &str| {
                idx_for_resolve
                    .borrow()
                    .resolve_link(target, "")
                    .map(|p| p.to_string())
            }));
            context.link_title = Some(journal_link_title(&cfg, locale, Some(today)));
        }
        context
    }

    fn lines_of(&self, extensions: &WorkspaceExtensions, root: &VariantMap) -> Vec<ViewLine> {
        let mut lines = Vec::new();
        let mut context: Option<RenderContext<'static>> = None;
        let index_rc = extensions.index_rc();
        for view in parse_view(root) {
            let mut l = ViewLine {
                view,
                controls: None,
                blocks: Vec::new(),
                html: String::new(),
                plain: String::new(),
                pictures: Vec::new(),
                waiting: String::new(),
            };
            match &l.view.content {
                LineContent::Markdown(md) => {
                    let ctx = context.get_or_insert_with(|| self.markdown_context(extensions));
                    l.blocks = markdown_blocks(&md.text, ctx);
                    l.html = markdown_html(&l.blocks);
                    l.plain = markdown_plain(&l.blocks);
                }
                LineContent::Pictures(pics) => {
                    let idx_guard = index_rc.as_ref().map(|r| r.borrow());
                    l.pictures = self.resolve_pictures(&pics.items, idx_guard.as_deref());
                    l.waiting = pictures_waiting(&pics.items, &l.pictures);
                }
                _ => {}
            }
            lines.push(l);
        }
        lines
    }

    fn same_shape(&self, lines: &[ViewLine], reshape: bool) -> bool {
        if !self.shown
            || self.shown_extension != self.extension
            || self.shown_view != self.view
            || self.shown_params != self.params
            || lines.len() != self.lines.len()
        {
            return false;
        }
        for (shown, next) in self.lines.iter().zip(lines.iter()) {
            if std::mem::discriminant(&shown.view.content)
                != std::mem::discriminant(&next.view.content)
            {
                return false;
            }
            if !reshape
                && let Some(ctrl) = &shown.controls
                && !ctrl.same_kinds(&controls_of(&next.view.content))
            {
                return false;
            }
        }
        true
    }

    fn change_in_place(&mut self, lines: Vec<ViewLine>, comma: bool) {
        for (i, mut next) in lines.into_iter().enumerate() {
            let roles = self.changed_roles(&self.lines[i], &next);
            let mut ctrl = self.lines[i].controls.take();
            if let Some(ref mut c) = ctrl {
                c.update(controls_of(&next.view.content), comma);
                if !c.events.is_empty() {
                    self.events.push(ViewModelEvent::ControlsChanged(i));
                }
            }
            next.controls = ctrl;
            self.lines[i] = next;
            if !roles.is_empty() {
                self.events.push(ViewModelEvent::Model(ModelEvent::Changed {
                    first: i,
                    last: i,
                    roles: Roles::Some(roles),
                }));
            }
        }
    }

    fn replace_lines(&mut self, mut lines: Vec<ViewLine>, comma: bool) {
        for l in &mut lines {
            if has_controls(&l.view.content) {
                l.controls = Some(ExtensionControlsModel::new(
                    controls_of(&l.view.content),
                    comma,
                ));
            }
        }
        self.lines = lines;
        self.shown = true;
        self.shown_extension = self.extension.clone();
        self.shown_view = self.view.clone();
        self.shown_params = self.params.clone();
        self.events.push(ViewModelEvent::Model(ModelEvent::Reset));
    }

    fn changed_roles(&self, before: &ViewLine, after: &ViewLine) -> Vec<usize> {
        let mut roles = Vec::new();
        for role in 0..VIEW_ROLES.len() {
            if role == VIEW_ROLE_CONTROLS || role == VIEW_ROLE_HAS_CONTROLS {
                continue;
            }
            if self.role_of(before, role) != self.role_of(after, role) {
                roles.push(role);
            }
        }
        roles
    }

    fn role_of(&self, l: &ViewLine, role: usize) -> Variant {
        let content = &l.view.content;
        let look = line_look(content);
        match role {
            0 => vtext(line_kind_name(content)),
            1 => vtext(line_text(content)),
            2 => match content {
                LineContent::Markdown(_) => vtext(&l.plain),
                _ => vtext(line_title(content)),
            },
            3 => Variant::Bool(line_muted(content)),
            4 => match content {
                LineContent::Link(link) => vtext(&link.target.page),
                _ => vtext(""),
            },
            5 => Variant::StringList(line_cells(content)),
            6 => match content {
                LineContent::Chart(c) => Variant::Map(chart_data_for(c)),
                _ => Variant::Map(VariantMap::new()),
            },
            7 => match content {
                LineContent::Chart(c) => vtext(chart_source_for(c)),
                _ => vtext(""),
            },
            8 => Variant::Int(l.controls.as_ref().map_or(0, |c| c.row_count() as i64)),
            9 => Variant::Bool(l.controls.is_some()),
            10 => vtext(line_icon(content)),
            11 => vtext(tone_name(line_tone(content))),
            12 => vtext(card_part_name(l.view.card)),
            13 => match content {
                LineContent::Month(m) => vtext(&m.month),
                _ => vtext(""),
            },
            14 => match content {
                LineContent::Month(m) => Variant::List(days_for(m)),
                _ => Variant::List(Vec::new()),
            },
            15 => vtext(&l.html),
            16 => vtext(line_size(content)),
            17 => match content {
                LineContent::Markdown(md) if md.center => vtext("center"),
                _ => vtext(""),
            },
            18 => match content {
                LineContent::Stats(s) => Variant::List(stats_for(s)),
                LineContent::HeatmapRow(r) => Variant::List(heat_cells_for(r)),
                LineContent::Tabs(t) => {
                    let sel = raised_tab(t, &self.view);
                    Variant::List(tabs_for(t, sel))
                }
                LineContent::Pager(p) => Variant::List(pager_steps_for(p)),
                LineContent::Pictures(pics) => {
                    let items = pics
                        .items
                        .iter()
                        .enumerate()
                        .map(|(i, p)| {
                            let shown = l.pictures.get(i).cloned().unwrap_or_default();
                            vmap([
                                ("src", vtext(&p.src)),
                                ("alt", vtext(&p.alt)),
                                ("caption", vtext(&p.caption)),
                                ("web", Variant::Bool(p.web)),
                                ("host", vtext(&p.host)),
                                ("state", vtext(shown.state)),
                                ("url", vtext(shown.url)),
                                ("error", vtext(shown.error)),
                            ])
                        })
                        .collect();
                    Variant::List(items)
                }
                _ => Variant::List(Vec::new()),
            },
            19 => vtext(key_of_line(content)),
            20 => Variant::Bool(look.is_some_and(|b| b.primary)),
            21 => match content {
                LineContent::HeatmapRow(r) => vtext(&r.note),
                LineContent::Header(h) => vtext(&h.text),
                LineContent::Pictures(_) => vtext(&l.waiting),
                _ => vtext(look.map(|b| b.hint.as_str()).unwrap_or("")),
            },
            22 => Variant::Bool(matches!(content, LineContent::Open(o) if o.styled)),
            23 => Variant::Bool(matches!(content, LineContent::Row(r) if r.bare)),
            _ => Variant::Null,
        }
    }

    // ---- pictures -------------------------------------------------------------------------------

    fn resolve_pictures(
        &self,
        items: &[Picture],
        index: Option<&VaultIndex>,
    ) -> Vec<WebPictureState> {
        items
            .iter()
            .map(|item| {
                if !item.web {
                    self.notebook_picture(&item.src, index)
                } else if let Some(host) = &self.picture_host {
                    host.web_picture(&item.src)
                } else {
                    WebPictureState::ask()
                }
            })
            .collect()
    }

    fn notebook_picture(&self, src: &str, index: Option<&VaultIndex>) -> WebPictureState {
        let path = paths::normalize(src);
        let url = match (&self.picture_host, index) {
            (Some(host), Some(idx)) if paths::is_picture_path(&path) && idx.contains(&path) => {
                host.asset_url(&path)
            }
            _ => String::new(),
        };
        if url.is_empty() {
            WebPictureState {
                state: "missing".into(),
                url: String::new(),
                error: String::new(),
            }
        } else {
            WebPictureState::ready(url)
        }
    }

    /// Re-resolve web pictures after the host reports a download finished or changed.
    pub fn web_picture_changed(&mut self, extensions: Option<&WorkspaceExtensions>, url: &str) {
        if self.updating {
            return;
        }
        let index_rc = extensions.and_then(WorkspaceExtensions::index_rc);
        let idx_guard = index_rc.as_ref().map(|r| r.borrow());
        for i in 0..self.lines.len() {
            let items = match &self.lines[i].view.content {
                LineContent::Pictures(p) => p.items.clone(),
                _ => continue,
            };
            if !url.is_empty() && !items.iter().any(|p| p.src == url) {
                continue;
            }
            let shown = self.resolve_pictures(&items, idx_guard.as_deref());
            if shown == self.lines[i].pictures {
                continue;
            }
            self.lines[i].pictures = shown;
            let waiting = pictures_waiting(&items, &self.lines[i].pictures);
            let mut roles = vec![VIEW_ROLE_ITEMS];
            if waiting != self.lines[i].waiting {
                self.lines[i].waiting = waiting;
                roles.push(VIEW_ROLE_HINT);
            }
            self.events.push(ViewModelEvent::Model(ModelEvent::Changed {
                first: i,
                last: i,
                roles: Roles::Some(roles),
            }));
        }
    }

    /// Ask the host to download waiting/failed remote pictures in `row`; returns how many URLs
    /// were requested.
    pub fn show_pictures(&mut self, extensions: Option<&WorkspaceExtensions>, row: usize) -> usize {
        let Some(host) = self.picture_host.clone() else {
            return 0;
        };
        let Some(l) = self.lines.get(row) else {
            return 0;
        };
        let LineContent::Pictures(pics) = &l.view.content else {
            return 0;
        };
        let urls = waiting_pictures(pics, &l.pictures);
        for url in &urls {
            host.load_web_picture(url);
        }
        if !urls.is_empty() {
            self.web_picture_changed(extensions, "");
            self.events.push(ViewModelEvent::ShowPicturesChanged);
        }
        urls.len()
    }

    // ---- interactions, menus, tabs, pagers, timers, keyboard shortcuts --------------------------

    fn control_at(&self, row: usize, control: usize) -> Option<&Control> {
        self.lines
            .get(row)
            .and_then(|l| l.controls.as_ref())
            .and_then(|c| c.control(control))
    }

    fn menu_items(&self, row: usize, control: Option<usize>, date: &str) -> Menu {
        let Some(l) = self.lines.get(row) else {
            return Vec::new();
        };
        if let Some(c_idx) = control {
            return self.control_at(row, c_idx).map(menu_of).unwrap_or_default();
        }
        if !date.is_empty() {
            if let LineContent::Month(m) = &l.view.content {
                return m
                    .days
                    .iter()
                    .find(|d| d.date == date)
                    .map(|d| d.menu.clone())
                    .unwrap_or_default();
            }
            return Vec::new();
        }
        if let LineContent::MenuButton(m) = &l.view.content {
            return m.items.clone();
        }
        Vec::new()
    }

    pub fn menu_labels(&self, row: usize, control: Option<usize>, date: &str) -> Vec<String> {
        self.menu_items(row, control, date)
            .into_iter()
            .map(|item| item.label)
            .collect()
    }

    pub fn menu_icons(&self, row: usize, control: Option<usize>, date: &str) -> Vec<String> {
        self.menu_items(row, control, date)
            .iter()
            .map(menu_icon)
            .collect()
    }

    pub fn activate_menu_item(
        &mut self,
        extensions: &mut WorkspaceExtensions,
        row: usize,
        control: Option<usize>,
        date: &str,
        item: usize,
    ) {
        if self.updating {
            return;
        }
        let menu = self.menu_items(row, control, date);
        if let Some(entry) = menu.get(item) {
            self.go(extensions, &entry.target);
        }
    }

    pub fn activate_tab(
        &mut self,
        extensions: &mut WorkspaceExtensions,
        row: usize,
        tab_index: usize,
    ) {
        if self.updating {
            return;
        }
        let target = self.lines.get(row).and_then(|l| match &l.view.content {
            LineContent::Tabs(t) => t.items.get(tab_index).map(|item| item.target.clone()),
            _ => None,
        });
        if let Some(open) = target {
            self.go(extensions, &Target::View(open));
        }
    }

    pub fn selected_tab(&self, row: usize) -> Option<usize> {
        let l = self.lines.get(row)?;
        let LineContent::Tabs(t) = &l.view.content else {
            return None;
        };
        raised_tab(t, &self.view)
    }

    pub fn timer(&self, extensions: &WorkspaceExtensions) -> VariantMap {
        for t in extensions.timers() {
            let map = t.to_map();
            if map.get("extension").map(Variant::to_qstring).as_deref()
                == Some(self.extension.as_str())
            {
                return map;
            }
        }
        VariantMap::new()
    }

    pub fn stop_timer(&self, extensions: &mut WorkspaceExtensions) {
        if !self.extension.is_empty() {
            extensions.stop_timer(&self.extension);
        }
    }

    /// Notify that extension timers ticked (`timerTicked`).
    pub fn timer_ticked(&mut self) {
        for (i, line) in self.lines.iter().enumerate() {
            if matches!(line.view.content, LineContent::Timer(_)) {
                self.events.push(ViewModelEvent::Model(ModelEvent::Changed {
                    first: i,
                    last: i,
                    roles: Roles::Some(vec![VIEW_ROLE_TEXT]),
                }));
            }
        }
        self.events.push(ViewModelEvent::TimerChanged);
    }

    pub fn turn_page(&mut self, extensions: &mut WorkspaceExtensions, row: usize, step: i32) {
        if self.updating {
            return;
        }
        let target = self.lines.get(row).and_then(|l| match &l.view.content {
            LineContent::Pager(p) => pager_step(p, step).map(|s| s.target.clone()),
            _ => None,
        });
        if let Some(open) = target {
            self.go(extensions, &Target::View(open));
        }
    }

    pub fn activate_day(&mut self, extensions: &mut WorkspaceExtensions, row: usize, date: &str) {
        if self.updating {
            return;
        }
        let action = self.lines.get(row).and_then(|l| match &l.view.content {
            LineContent::Month(m) => m
                .days
                .iter()
                .find(|d| d.date == date)
                .and_then(|d| d.action.clone()),
            _ => None,
        });
        if let Some(a) = action {
            self.run_action(extensions, &a.name, &a.args);
        }
    }

    pub fn activate_key(&mut self, extensions: &mut WorkspaceExtensions, key: &str) -> bool {
        let wanted = key.trim().to_lowercase();
        if self.updating || wanted.is_empty() {
            return false;
        }
        let turn = pager_turn_of(&wanted);
        for i in 0..self.lines.len() {
            if let LineContent::Pager(p) = &self.lines[i].view.content
                && turn != 0
                && let Some(step) = pager_step(p, turn)
            {
                let target = Target::View(step.target.clone());
                return self.go(extensions, &target);
            }
            if let Some(ctrl) = &self.lines[i].controls {
                let matched = ctrl
                    .controls()
                    .iter()
                    .find(|c| key_of(c) == wanted)
                    .cloned();
                if let Some(c) = matched {
                    return self.run_control(extensions, &c, 0.0);
                }
                continue;
            }
            if key_of_line(&self.lines[i].view.content) == wanted {
                if let Some(target) = target_of_line(&self.lines[i].view.content) {
                    return self.go(extensions, &target);
                }
                return false;
            }
        }
        false
    }

    pub fn activate(&mut self, extensions: &mut WorkspaceExtensions, row: usize) {
        if self.updating {
            return;
        }
        let target = self
            .lines
            .get(row)
            .and_then(|l| target_of_line(&l.view.content));
        if let Some(target) = target {
            self.go(extensions, &target);
        }
    }

    pub fn activate_control(
        &mut self,
        extensions: &mut WorkspaceExtensions,
        row: usize,
        control: usize,
        value: f64,
    ) {
        if self.updating {
            return;
        }
        let Some(c) = self.control_at(row, control).cloned() else {
            return;
        };
        self.run_control(extensions, &c, value);
    }

    pub fn stepped(&self, row: usize, control: usize, direction: i32) -> f64 {
        match self.control_at(row, control) {
            Some(Control::Stepper(s)) => step_number(s.value, s.step, direction),
            _ => 0.0,
        }
    }

    pub fn enter_value(
        &mut self,
        extensions: &mut WorkspaceExtensions,
        row: usize,
        control: usize,
        text: &str,
    ) -> bool {
        if self.updating {
            return false;
        }
        let Some(Control::Stepper(stepper)) = self.control_at(row, control).cloned() else {
            return false;
        };
        let Some(value) = parse_number(text, &stepper.unit) else {
            return false;
        };
        if format_number(value, false) == format_number(stepper.value, false) {
            return false;
        }
        self.run_control(extensions, &Control::Stepper(stepper), value)
    }

    pub fn submit_text(
        &mut self,
        extensions: &mut WorkspaceExtensions,
        row: usize,
        control: usize,
        text: &str,
    ) -> bool {
        if self.updating {
            return false;
        }
        let Some(c) = self.control_at(row, control).cloned() else {
            return false;
        };
        let mut action: ViewAction;
        match c {
            Control::DateField(d) => {
                if !text.is_empty() && brulion_qt::date_from_iso(text).is_none() {
                    return false;
                }
                action = d.action;
                action.args.insert("value".into(), vtext(text));
            }
            Control::Input(i) => {
                action = i.action;
                action
                    .args
                    .insert("value".into(), vtext(left(text, MAX_INPUT)));
            }
            _ => return false,
        }
        self.run_action(extensions, &action.name, &action.args)
    }

    pub fn snapped(&self, row: usize, control: usize, value: f64) -> f64 {
        match self.control_at(row, control) {
            Some(Control::Slider(s)) => snap_slider(s, value),
            _ => value,
        }
    }

    pub fn format_number(&self, extensions: Option<&WorkspaceExtensions>, value: f64) -> String {
        let comma = extensions.is_some_and(|e| decimal_comma(ui_locale_or(e.language())));
        format_number(value, comma)
    }

    fn run_control(
        &mut self,
        extensions: &mut WorkspaceExtensions,
        control: &Control,
        value: f64,
    ) -> bool {
        let mut action: ViewAction;
        match control {
            Control::Stepper(s) => {
                action = s.action.clone();
                action.args.insert("value".into(), Variant::Double(value));
            }
            Control::Slider(s) => {
                action = s.action.clone();
                action
                    .args
                    .insert("value".into(), Variant::Double(snap_slider(s, value)));
            }
            Control::Toggle(t) => {
                action = t.action.clone();
                action
                    .args
                    .insert("value".into(), Variant::Bool(value != 0.0));
            }
            _ => {
                let Some(target) = target_of(control) else {
                    return false;
                };
                return self.go(extensions, &target);
            }
        }
        self.run_action(extensions, &action.name, &action.args)
    }

    fn go(&mut self, extensions: &mut WorkspaceExtensions, target: &Target) -> bool {
        match target {
            Target::Action(a) => self.run_action(extensions, &a.name, &a.args),
            Target::View(open) => {
                let view = if open.view.is_empty() {
                    self.view.clone()
                } else {
                    open.view.clone()
                };
                self.events.push(ViewModelEvent::OpenView {
                    extension: self.extension.clone(),
                    view,
                    params: open.params.clone(),
                });
                true
            }
            Target::Command(cmd) => {
                extensions.run_command(&self.extension, &cmd.command);
                true
            }
            Target::Page(page) => {
                self.events.push(ViewModelEvent::OpenPage {
                    page: page.page.clone(),
                    line: usize::try_from(page.line).ok(),
                });
                true
            }
            Target::Journal(j) => {
                self.events
                    .push(ViewModelEvent::OpenJournal(j.date.clone()));
                true
            }
        }
    }

    fn run_action(
        &mut self,
        extensions: &mut WorkspaceExtensions,
        action: &str,
        args: &VariantMap,
    ) -> bool {
        if action.is_empty() {
            return false;
        }
        extensions.act(&self.extension, &self.view, action, args);
        self.render(extensions, false);
        true
    }
}

// ---- viewtree helper accessors ------------------------------------------------------------------

fn days_for(month: &Month) -> Vec<Variant> {
    month
        .days
        .iter()
        .map(|d| {
            vmap([
                ("date", vtext(&d.date)),
                ("day", Variant::Int(d.day)),
                ("state", vtext(day_state_name(d.state))),
                ("tappable", Variant::Bool(d.action.is_some())),
                ("menu", Variant::Bool(!d.menu.is_empty())),
            ])
        })
        .collect()
}

fn chart_data_for(chart: &Chart) -> VariantMap {
    let series: Vec<Variant> = chart
        .series
        .iter()
        .map(|s| {
            let values: Vec<Variant> = s
                .values
                .iter()
                .map(|v| v.map_or(Variant::Null, Variant::Double))
                .collect();
            vmap([("name", vtext(&s.name)), ("values", Variant::List(values))])
        })
        .collect();
    let mut out = VariantMap::new();
    out.insert("ok".into(), Variant::Bool(true));
    out.insert("labels".into(), Variant::StringList(chart.labels.clone()));
    out.insert("labelsName".into(), vtext(""));
    out.insert("series".into(), Variant::List(series));
    out
}

fn chart_source_for(chart: &Chart) -> String {
    let kind = match chart.kind {
        ChartKind::Bar => "bar",
        ChartKind::Line => "line",
    };
    if chart.title.is_empty() {
        format!("type: {kind}")
    } else {
        format!("type: {kind}\ntitle: {}", chart.title)
    }
}

fn stats_for(stats: &Stats) -> Vec<Variant> {
    stats
        .items
        .iter()
        .map(|s| {
            vmap([
                ("label", vtext(&s.label)),
                ("value", vtext(&s.value)),
                ("tone", vtext(tone_name(s.tone))),
            ])
        })
        .collect()
}

fn heat_cells_for(row: &vt::HeatmapRow) -> Vec<Variant> {
    row.cells
        .iter()
        .map(|c| {
            vmap([
                ("level", vtext(c.level.to_string())),
                ("text", vtext(&c.text)),
            ])
        })
        .collect()
}

fn raised_tab(tabs: &Tabs, view: &str) -> Option<usize> {
    if let Some(pos) = tabs.items.iter().position(|t| t.selected) {
        return Some(pos);
    }
    let selected = if tabs.selected.is_empty() {
        view
    } else {
        tabs.selected.as_str()
    };
    tabs.items.iter().position(|t| t.target.view == selected)
}

fn tabs_for(tabs: &Tabs, selected: Option<usize>) -> Vec<Variant> {
    tabs.items
        .iter()
        .enumerate()
        .map(|(i, t)| {
            vmap([
                ("value", Variant::Int(i as i64)),
                ("text", vtext(&t.label)),
                ("view", vtext(&t.target.view)),
                ("icon", vtext(&t.icon)),
                ("selected", Variant::Bool(selected == Some(i))),
            ])
        })
        .collect()
}

fn pager_step(p: &Pager, step: i32) -> Option<&PagerStep> {
    if step < 0 {
        p.previous.as_ref()
    } else if step > 0 {
        p.next.as_ref()
    } else {
        p.reset.as_ref()
    }
}

fn pager_steps_for(p: &Pager) -> Vec<Variant> {
    [-1, 1, 0]
        .into_iter()
        .map(|step| {
            let s = pager_step(p, step);
            vmap([
                ("label", vtext(s.map(|x| x.label.as_str()).unwrap_or(""))),
                ("shown", Variant::Bool(s.is_some())),
            ])
        })
        .collect()
}

fn pager_turn_of(key: &str) -> i32 {
    match key {
        "left" | "pageup" => -1,
        "right" | "pagedown" => 1,
        _ => 0,
    }
}

fn line_look(content: &LineContent) -> Option<&ButtonLook> {
    match content {
        LineContent::Button(b) => Some(&b.look),
        LineContent::Open(o) => Some(&o.look),
        _ => None,
    }
}

fn line_icon(content: &LineContent) -> &str {
    match content {
        LineContent::Text(t) => &t.icon,
        LineContent::Empty(e) => &e.icon,
        LineContent::Run(r) => &r.icon,
        LineContent::Button(b) => &b.look.icon,
        LineContent::Open(o) => &o.look.icon,
        _ => "",
    }
}

fn line_tone(content: &LineContent) -> Tone {
    match content {
        LineContent::Text(t) => t.tone,
        LineContent::Button(b) => b.look.tone,
        LineContent::Open(o) => o.look.tone,
        _ => Tone::None,
    }
}

fn line_muted(content: &LineContent) -> bool {
    match content {
        LineContent::Text(t) => t.muted,
        LineContent::Markdown(m) => m.muted,
        _ => false,
    }
}

fn line_text(content: &LineContent) -> String {
    match content {
        LineContent::Header(h) => h.title.clone(),
        LineContent::Pager(p) => p.title.clone(),
        LineContent::Timer(t) => t.stop.clone(),
        LineContent::Link(l) => {
            if l.label.is_empty() {
                l.target.page.clone()
            } else {
                l.label.clone()
            }
        }
        LineContent::Button(b) => b.label.clone(),
        LineContent::Open(o) => o.label.clone(),
        LineContent::Run(r) => r.label.clone(),
        LineContent::MenuButton(m) => m.label.clone(),
        LineContent::Heading(h) => h.text.clone(),
        LineContent::Text(t) => t.text.clone(),
        LineContent::Empty(e) => e.text.clone(),
        LineContent::Markdown(m) => m.text.clone(),
        _ => String::new(),
    }
}

fn line_title(content: &LineContent) -> String {
    match content {
        LineContent::Empty(e) => e.title.clone(),
        LineContent::Month(m) => m.label.clone(),
        LineContent::Chart(c) => c.title.clone(),
        LineContent::HeatmapHead(h) => h.label.clone(),
        LineContent::HeatmapRow(r) => r.label.clone(),
        LineContent::Pictures(p) => p.label.clone(),
        LineContent::Tabs(t) => t.label.clone(),
        _ => String::new(),
    }
}

fn line_cells(content: &LineContent) -> Vec<String> {
    match content {
        LineContent::TableHead(h) => h.cells.clone(),
        LineContent::TableRow(r) => r.cells.clone(),
        LineContent::HeatmapHead(h) => h.columns.clone(),
        _ => Vec::new(),
    }
}

fn controls_of(content: &LineContent) -> Vec<Control> {
    match content {
        LineContent::Row(r) => r.controls.clone(),
        LineContent::Header(h) => h.button.iter().cloned().collect(),
        _ => Vec::new(),
    }
}

fn has_controls(content: &LineContent) -> bool {
    match content {
        LineContent::Row(_) => true,
        LineContent::Header(h) => h.button.is_some(),
        _ => false,
    }
}

fn line_size(content: &LineContent) -> &'static str {
    match content {
        LineContent::Markdown(m) => match m.size {
            TextSize::Large => "large",
            TextSize::Small => "small",
            TextSize::Normal => "",
        },
        LineContent::HeatmapHead(h) => {
            if h.notes {
                "note"
            } else {
                ""
            }
        }
        LineContent::HeatmapRow(r) => {
            if r.notes {
                "note"
            } else {
                ""
            }
        }
        _ => "",
    }
}

fn control_look(c: &Control) -> Option<&ButtonLook> {
    match c {
        Control::Button(b) => Some(&b.look),
        Control::Open(o) => Some(&o.look),
        _ => None,
    }
}

fn control_icon(c: &Control) -> &str {
    match c {
        Control::Text(t) => &t.icon,
        Control::Run(r) => &r.icon,
        Control::Button(b) => &b.look.icon,
        Control::Open(o) => &o.look.icon,
        _ => "",
    }
}

fn control_tone(c: &Control) -> Tone {
    match c {
        Control::Text(t) => t.tone,
        Control::Progress(p) => p.tone,
        Control::Button(b) => b.look.tone,
        Control::Open(o) => o.look.tone,
        _ => Tone::None,
    }
}

fn control_label(c: &Control) -> &str {
    match c {
        Control::Link(l) => &l.label,
        Control::Button(b) => &b.label,
        Control::Open(o) => &o.label,
        Control::Run(r) => &r.label,
        Control::MenuButton(m) => &m.label,
        Control::Check(ch) => &ch.label,
        Control::Input(i) => &i.label,
        Control::Select(s) => &s.label,
        Control::Slider(s) => &s.label,
        Control::DateField(d) => &d.label,
        Control::Toggle(t) => &t.label,
        Control::Progress(p) => &p.label,
        _ => "",
    }
}

fn control_value(c: &Control) -> f64 {
    match c {
        Control::Stepper(s) => s.value,
        Control::Slider(s) => s.value,
        Control::Progress(p) => p.value,
        _ => 0.0,
    }
}

fn control_unit(c: &Control) -> &str {
    match c {
        Control::Stepper(s) => &s.unit,
        Control::Slider(s) => &s.unit,
        _ => "",
    }
}

fn control_max(c: &Control) -> f64 {
    match c {
        Control::Progress(p) => p.max,
        Control::Slider(s) => s.max,
        _ => 10.0,
    }
}

fn control_step(c: &Control) -> f64 {
    match c {
        Control::Stepper(s) => s.step,
        Control::Slider(s) => s.step,
        _ => 1.0,
    }
}

fn same_control_kinds(a: &[Control], b: &[Control]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(x, y)| std::mem::discriminant(x) == std::mem::discriminant(y))
}

fn waiting_pictures(pictures: &Pictures, shown: &[WebPictureState]) -> Vec<String> {
    let mut urls = Vec::new();
    for (i, item) in pictures.items.iter().enumerate() {
        let state = shown.get(i).map(|s| s.state.as_str()).unwrap_or("");
        if item.web && (state == "ask" || state == "failed") {
            urls.push(item.src.clone());
        }
    }
    urls
}

fn pictures_waiting(items: &[Picture], shown: &[WebPictureState]) -> String {
    let mut failed = false;
    for (i, item) in items.iter().enumerate() {
        if !item.web {
            continue;
        }
        let state = shown.get(i).map(|s| s.state.as_str()).unwrap_or("");
        if state == "ask" {
            return "ask".into();
        }
        if state == "failed" {
            failed = true;
        }
    }
    if failed {
        "failed".into()
    } else {
        String::new()
    }
}
