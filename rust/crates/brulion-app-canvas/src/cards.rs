//! What the canvas view's cards show (`canvascards.h`, `canvascards.cpp`, and the pure URL/sizing
//! helpers of `canvasimageprovider.h` / `canvasimageprovider.cpp`):
//!
//! * [`CanvasCards`] renders text cards' Markdown and note cards' pages/sections/blocks read-only
//!   through the block editor's [`BlockListModel`], caches up to [`CanvasCards::MAX_CACHED`]
//!   entries per cache, resolves asset/PDF/drawing/canvas URLs, and opens links, files and nodes
//!   through [`EditorHost`].
//! * [`CanvasColors`] maps canvas colours (`"1"`–`"6"`, `"#rrggbb"`) to theme hex colours.
//! * [`CanvasCardContent`] tracks one card delegate's inputs (`kind`, `text`, `file`, `subpath`,
//!   `active`, `dark`) and exposes typed [`CardRow`]s and picture/PDF state.
//! * [`canvas_image_url`], [`parse_canvas_image_request`], and [`canvas_image_layout`] port the
//!   UI-free URL encoding/decoding and SVG sizing logic of `CanvasImageProvider` (the Qt SVG
//!   rasterization to `QImage` stays host-side).

use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;
use std::sync::LazyLock;

use brulion_app_editor::controller::links::link_part_route;
use brulion_app_editor::host::{EditorHost, HostEvent, PdfThumbnail, ValueMap, map_str};
use brulion_app_editor::model::{BlockListModel, renderer_palette};
use brulion_canvas::{
    SvgOptions, color_hex, is_canvas_path, normalize_color, read_canvas, svg_size, to_svg,
};
use brulion_dates::{parse_date_spec, ui_locale_or};
use brulion_markdown::Value;
use brulion_qurl::{Url, UrlQuery};
use brulion_util::paths;
use regex::Regex;

use crate::editor::NodeData;
use crate::events::{CardContentEvent, CardsEvent};

/// Largest side (in pixels) produced by `CanvasImageProvider` (`CanvasImageProvider::MaxSide`).
pub const CANVAS_IMAGE_MAX_SIDE: u32 = 4096;

/// Parsed `image://canvas/<id>` request (`CanvasImageProvider::requestImage`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasImageRequest {
    pub path: String,
    pub dark: bool,
}

/// Pure SVG and target pixel dimensions for a canvas thumbnail (`CanvasImageProvider::picture`).
/// The host rasterizes `svg` into an image of `size` pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasImageLayout {
    pub svg: String,
    /// Fitted target dimensions `(width, height)`, bounded to [`CANVAS_IMAGE_MAX_SIDE`].
    pub size: (u32, u32),
    /// Natural SVG dimensions `(width, height)` before fitting to `requested`.
    pub natural: (u32, u32),
}

/// Build the `image://canvas/...` URL for `absolute_path` (`CanvasImageProvider::url`).
///
/// The host supplies `(mtime_ms, file_size)` (R7: this crate performs no filesystem I/O).
pub fn canvas_image_url(absolute_path: &str, dark: bool, mtime_ms: i64, file_size: u64) -> String {
    let encoded = brulion_qt::percent_encoded(absolute_path);
    let dark_flag = if dark { "1" } else { "0" };
    format!("image://canvas/{encoded}?v={mtime_ms}-{file_size}&dark={dark_flag}")
}

/// Parse the `id` segment passed to `CanvasImageProvider::requestImage` (`<encoded-path>?dark=1`).
/// Returns `None` if the decoded path is not a `.canvas` file.
pub fn parse_canvas_image_request(id: &str) -> Option<CanvasImageRequest> {
    let (raw_path, raw_query) = match id.find('?') {
        Some(q) => (&id[..q], &id[q + 1..]),
        None => (id, ""),
    };
    let path = brulion_qt::percent_decoded(raw_path);
    if !is_canvas_path(&path) {
        return None;
    }
    let query = UrlQuery::from_query(raw_query);
    let dark = query.query_item_value("dark") == "1";
    Some(CanvasImageRequest { path, dark })
}

/// Compute the SVG text, natural dimensions, and requested fitted dimensions for a canvas file's
/// text (`CanvasImageProvider::picture` without Qt's `QSvgRenderer`/`QImage`).
///
/// Pass `0` for an unconstrained side in `requested`; `(0, 0)` keeps the natural size (bounded to
/// [`CANVAS_IMAGE_MAX_SIDE`]). Returns `None` if `text` is not a valid canvas.
pub fn canvas_image_layout(
    text: &str,
    dark: bool,
    requested: (u32, u32),
) -> Option<CanvasImageLayout> {
    let canvas = read_canvas(text).ok()?;
    let options = SvgOptions {
        dark,
        max_pixels: f64::from(CANVAS_IMAGE_MAX_SIDE),
        ..SvgOptions::default()
    };
    let own = svg_size(&canvas, &options);
    let natural = (
        own.width.round().max(0.0) as u32,
        own.height.round().max(0.0) as u32,
    );
    let mut size = natural;
    if (requested.0 > 0 || requested.1 > 0) && own.width > 0.0 && own.height > 0.0 {
        let sx = if requested.0 > 0 {
            f64::from(requested.0) / own.width
        } else {
            f64::INFINITY
        };
        let sy = if requested.1 > 0 {
            f64::from(requested.1) / own.height
        } else {
            f64::INFINITY
        };
        let s = sx.min(sy);
        size = (
            ((own.width * s) as i32).max(1) as u32,
            ((own.height * s) as i32).max(1) as u32,
        );
    }
    size = (
        size.0.min(CANVAS_IMAGE_MAX_SIDE),
        size.1.min(CANVAS_IMAGE_MAX_SIDE),
    );
    let svg = to_svg(&canvas, &options);
    Some(CanvasImageLayout { svg, size, natural })
}

/// One rendered block or nested embed row shown inside a card (`CanvasCardContent::rows`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardRow {
    pub kind: String,
    pub view: String,
    pub task: String,
    pub heading_level: i32,
    pub depth: i32,
    pub line: i32,
    pub title: String,
    pub html: String,
    pub raw: String,
    pub path: String,
    pub href: String,
    pub found: bool,
    pub message: String,
    /// List marker shown by the card (`"•"`, `"3."`, or `""` for non-lists, tasks and embeds).
    pub bullet: String,
}

impl Default for CardRow {
    fn default() -> Self {
        Self {
            kind: String::new(),
            view: String::new(),
            task: String::new(),
            heading_level: 0,
            depth: 0,
            line: -1,
            title: String::new(),
            html: String::new(),
            raw: String::new(),
            path: String::new(),
            href: String::new(),
            found: false,
            message: String::new(),
            bullet: String::new(),
        }
    }
}

/// Rendered preview of a text card or note card (`CanvasCards::text`, `CanvasCards::note`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CardPreview {
    pub kind: String,
    pub target: String,
    pub title: String,
    pub href: String,
    pub path: String,
    pub found: bool,
    pub message: String,
    pub more: i32,
    pub blocks: Vec<CardRow>,
}

fn map_i32(map: &ValueMap, key: &str, default: i32) -> i32 {
    match map.get(key) {
        Some(Value::Int(n)) => *n as i32,
        Some(Value::Double(d)) => *d as i32,
        Some(Value::Bool(b)) => i32::from(*b),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
        _ => default,
    }
}

fn map_bool(map: &ValueMap, key: &str) -> bool {
    match map.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Int(n)) => *n != 0,
        Some(Value::String(s)) => !s.is_empty() && s != "0" && !s.eq_ignore_ascii_case("false"),
        _ => false,
    }
}

fn list_bullet_for(raw: &str, task: &str, kind: &str) -> String {
    static ITEM_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s*([-*+]|(\d{1,9})[.)])\s").expect("valid pattern"));
    if !task.is_empty() || kind == "embed" {
        return String::new();
    }
    ITEM_RE.captures(raw).map_or_else(String::new, |c| {
        c.get(2)
            .map_or_else(|| "•".to_owned(), |num| format!("{}.", num.as_str()))
    })
}

fn card_row_from_map(m: &ValueMap) -> CardRow {
    let kind = map_str(m, "kind");
    let task = map_str(m, "task");
    let raw = map_str(m, "raw");
    let bullet = list_bullet_for(&raw, &task, &kind);
    CardRow {
        kind,
        view: map_str(m, "view"),
        task,
        heading_level: map_i32(m, "headingLevel", 0),
        depth: map_i32(m, "depth", 0),
        line: map_i32(m, "line", -1),
        title: map_str(m, "title"),
        html: map_str(m, "html"),
        raw,
        path: map_str(m, "path"),
        href: map_str(m, "href"),
        found: map_bool(m, "found"),
        message: map_str(m, "message"),
        bullet,
    }
}

fn card_preview_from_map(map: &ValueMap) -> CardPreview {
    let blocks = match map.get("blocks") {
        Some(Value::List(items)) => items
            .iter()
            .filter_map(|v| match v {
                Value::Map(m) => Some(card_row_from_map(m)),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    CardPreview {
        kind: map_str(map, "kind"),
        target: map_str(map, "target"),
        title: map_str(map, "title"),
        href: map_str(map, "href"),
        path: map_str(map, "path"),
        found: map_bool(map, "found"),
        message: map_str(map, "message"),
        more: map_i32(map, "more", 0),
        blocks,
    }
}

/// Callback supplying `(mtime_ms, file_size)` for an absolute local path (pure seam for
/// `CanvasImageProvider::url`).
pub type FileStampFn = Box<dyn Fn(&str) -> (i64, u64)>;

/// Cached card rendering and navigation controller (`CanvasCards`).
pub struct CanvasCards {
    host: Option<Rc<dyn EditorHost>>,
    path: String,
    palette: ValueMap,
    locale: String,
    now: String,
    revision: i32,
    model: BlockListModel,
    texts: HashMap<String, CardPreview>,
    notes: HashMap<String, CardPreview>,
    file_stamp: Option<FileStampFn>,
    events: Vec<CardsEvent>,
}

impl fmt::Debug for CanvasCards {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CanvasCards")
            .field("path", &self.path)
            .field("locale", &self.locale)
            .field("now", &self.now)
            .field("revision", &self.revision)
            .field("cached_texts", &self.texts.len())
            .field("cached_notes", &self.notes.len())
            .finish()
    }
}

impl Default for CanvasCards {
    fn default() -> Self {
        Self::new()
    }
}

impl CanvasCards {
    /// Maximum entries kept in each cache (`CanvasCards::MaxCached`).
    pub const MAX_CACHED: usize = 400;

    pub fn new() -> Self {
        Self {
            host: None,
            path: String::new(),
            palette: ValueMap::new(),
            locale: "en".into(),
            now: String::new(),
            revision: 0,
            model: BlockListModel::new(),
            texts: HashMap::new(),
            notes: HashMap::new(),
            file_stamp: None,
            events: Vec::new(),
        }
    }

    /// Provide a host callback for `(mtime_ms, file_size)` used by [`Self::canvas_url`].
    pub fn set_file_stamp(&mut self, stamp: Option<FileStampFn>) {
        self.file_stamp = stamp;
    }

    pub fn take_events(&mut self) -> Vec<CardsEvent> {
        std::mem::take(&mut self.events)
    }

    fn emit(&mut self, event: CardsEvent) {
        self.events.push(event);
    }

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
        self.host = host.clone();
        self.model.set_host(host);
        self.invalidate();
        self.emit(CardsEvent::HostChanged);
    }

    /// Deliver a [`HostEvent`] from the [`EditorHost`].
    pub fn handle_host_event(&mut self, event: &HostEvent) {
        match event {
            HostEvent::IndexChanged | HostEvent::FileChanged(_) => self.invalidate(),
            HostEvent::PdfThumbnailChanged(_) => {
                self.revision += 1;
                self.emit(CardsEvent::RevisionChanged);
            }
            _ => {}
        }
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn set_path(&mut self, path: &str) {
        if self.path == path {
            return;
        }
        self.path = path.to_owned();
        self.model.set_path(path);
        self.invalidate();
        self.emit(CardsEvent::PathChanged);
    }

    pub fn palette(&self) -> &ValueMap {
        &self.palette
    }

    pub fn set_palette(&mut self, palette: ValueMap) {
        if self.palette == palette {
            return;
        }
        self.model.set_palette(renderer_palette(&palette));
        self.palette = palette;
        self.invalidate();
        self.emit(CardsEvent::PaletteChanged);
    }

    pub fn locale(&self) -> &str {
        &self.locale
    }

    pub fn set_locale(&mut self, locale: &str) {
        if self.locale == locale {
            return;
        }
        self.locale = locale.to_owned();
        self.model.set_locale(ui_locale_or(locale));
        self.invalidate();
        self.emit(CardsEvent::LocaleChanged);
    }

    pub fn now(&self) -> &str {
        &self.now
    }

    pub fn set_now(&mut self, now: &str) {
        if self.now == now {
            return;
        }
        self.now = now.to_owned();
        self.invalidate();
        self.emit(CardsEvent::NowChanged);
    }

    pub fn revision(&self) -> i32 {
        self.revision
    }

    /// Re-render all cards (e.g. after a theme change).
    pub fn refresh(&mut self) {
        self.invalidate();
    }

    fn invalidate(&mut self) {
        self.texts.clear();
        self.notes.clear();
        self.model.invalidate_rendering();
        self.revision += 1;
        self.emit(CardsEvent::RevisionChanged);
    }

    fn prepare_model(&mut self) {
        let today = parse_date_spec(&self.now)
            .map(|spec| spec.date)
            .or_else(|| self.host.as_ref().map(|h| h.now().date()));
        self.model.set_today(today);
    }

    /// Render a text card's Markdown as read-only preview blocks (cached).
    pub fn text(&mut self, markdown: &str) -> CardPreview {
        if let Some(cached) = self.texts.get(markdown) {
            return cached.clone();
        }
        if self.texts.len() >= Self::MAX_CACHED {
            self.texts.clear();
        }
        self.prepare_model();
        let raw = self.model.text_preview(markdown, &self.path);
        let out = card_preview_from_map(&raw);
        self.texts.insert(markdown.to_owned(), out.clone());
        out
    }

    /// Render a note card's page, section or block (`subpath` `"#Heading"` / `"#^id"`) (cached).
    pub fn note(&mut self, path: &str, subpath: &str) -> CardPreview {
        let key = format!("{path}\n{subpath}");
        if let Some(cached) = self.notes.get(&key) {
            return cached.clone();
        }
        if self.notes.len() >= Self::MAX_CACHED {
            self.notes.clear();
        }
        self.prepare_model();
        let trimmed = subpath.trim();
        let fragment = trimmed.strip_prefix('#').unwrap_or(trimmed);
        let href = if fragment.is_empty() {
            format!("page:{}", brulion_qt::percent_encoded(path))
        } else {
            format!(
                "page:{}#{}",
                brulion_qt::percent_encoded(path),
                brulion_qt::percent_encoded(fragment)
            )
        };
        let raw = self.model.link_preview(&href, &self.path);
        let mut out = if raw.is_empty() {
            CardPreview {
                found: false,
                message: "missingPage".into(),
                ..CardPreview::default()
            }
        } else {
            card_preview_from_map(&raw)
        };
        out.href = href;
        self.notes.insert(key, out.clone());
        out
    }

    /// First page thumbnail info of a PDF card (`EditorHost::pdf_thumbnail`).
    pub fn pdf(&self, path: &str) -> PdfThumbnail {
        match &self.host {
            Some(host) => host.pdf_thumbnail(path, 1),
            None => PdfThumbnail {
                state: "unsupported".into(),
                ..PdfThumbnail::default()
            },
        }
    }

    /// Picture URL (`EditorHost::asset_url`).
    pub fn picture_url(&self, path: &str) -> String {
        self.host
            .as_ref()
            .map(|h| h.asset_url(path))
            .unwrap_or_default()
    }

    /// Drawing preview URL in the given theme (`EditorHost::drawing_url`).
    pub fn drawing_url(&self, path: &str, dark: bool) -> String {
        self.host
            .as_ref()
            .map(|h| h.drawing_url(path, dark))
            .unwrap_or_default()
    }

    /// Embedded canvas card image provider URL (`image://canvas/...`), or `""` if unavailable.
    pub fn canvas_url(&self, path: &str, dark: bool) -> String {
        let Some(host) = &self.host else {
            return String::new();
        };
        let file = host.asset_url(path);
        let parsed = Url::new(&file);
        if !parsed.is_local_file() {
            return String::new();
        }
        let local = parsed.to_local_file();
        let (mtime_ms, size) = match &self.file_stamp {
            Some(stamp) => stamp(&local),
            None => (0, 0),
        };
        canvas_image_url(&local, dark, mtime_ms, size)
    }

    /// Display title for a file card (`"Kuchnia"` for `Projekty/Kuchnia.md`, basename otherwise).
    pub fn file_title(path: &str) -> String {
        if paths::is_markdown(path) {
            paths::page_title(path).to_owned()
        } else {
            paths::basename(path).to_owned()
        }
    }

    /// Follow a link from rendered card text (`page:`, `block:`, `tag:`, `ext:`, `part:`).
    pub fn open_link(&self, url: &str, new_pane: bool) -> bool {
        let Some(colon) = url.find(':').filter(|&c| c > 0) else {
            return false;
        };
        let Some(host) = &self.host else {
            return false;
        };
        let scheme = &url[..colon];
        let rest = &url[colon + 1..];
        match scheme {
            "ext" => {
                host.open_url(rest);
                return true;
            }
            "tag" => {
                let mut route = ValueMap::new();
                route.insert("view".into(), Value::from("tag"));
                route.insert("tag".into(), Value::from(brulion_qt::percent_decoded(rest)));
                host.navigate(&route, new_pane);
                return true;
            }
            "block" => {
                let mut route = ValueMap::new();
                route.insert("view".into(), Value::from("page"));
                route.insert("blockId".into(), Value::from(rest));
                host.navigate(&route, new_pane);
                return true;
            }
            "part" => {
                let route = link_part_route(url, &self.path);
                if route.is_empty() {
                    return false;
                }
                host.navigate(&route, new_pane);
                return true;
            }
            "page" => {}
            _ => return false,
        }
        let (raw_target, raw_fragment) = match rest.find('#') {
            Some(hash) => (&rest[..hash], Some(&rest[hash + 1..])),
            None => (rest, None),
        };
        let target = brulion_qt::percent_decoded(raw_target);
        let fragment = raw_fragment
            .map(brulion_qt::percent_decoded)
            .unwrap_or_default();
        let mut route = ValueMap::new();
        route.insert("view".into(), Value::from("page"));
        if target.is_empty() {
            if self.path.is_empty() {
                return false;
            }
            route.insert("path".into(), Value::from(self.path.as_str()));
        } else {
            let resolved = host.resolve_link(&target, &self.path);
            if !resolved.is_empty() {
                route.insert("path".into(), Value::from(resolved));
            }
            route.insert("target".into(), Value::from(target));
        }
        if let Some(id) = fragment.strip_prefix('^') {
            route.insert("blockId".into(), Value::from(id));
        } else if !fragment.is_empty() {
            route.insert("heading".into(), Value::from(fragment));
        }
        host.navigate(&route, new_pane);
        true
    }

    /// Open a file card's target (with optional `#Heading` / `#^id` subpath for Markdown notes).
    pub fn open_file(&self, file: &str, subpath: &str) -> bool {
        let Some(host) = &self.host else {
            return false;
        };
        let path = host.resolve_link(&paths::normalize(file), &self.path);
        if path.is_empty() {
            return false;
        }
        let trimmed = subpath.trim();
        let fragment = trimmed.strip_prefix('#').unwrap_or(trimmed);
        if !fragment.is_empty() && paths::is_markdown(&path) {
            return self.open_link(
                &format!(
                    "page:{}#{}",
                    brulion_qt::percent_encoded(&path),
                    brulion_qt::percent_encoded(fragment)
                ),
                false,
            );
        }
        let mut route = ValueMap::new();
        route.insert("view".into(), Value::from("page"));
        route.insert("path".into(), Value::from(path));
        host.navigate(&route, false);
        true
    }

    /// Open a card described by [`NodeData`]: link cards open their URL, file cards open their
    /// file, other card types succeed as no-ops.
    pub fn open_node(&self, node: &NodeData) -> bool {
        if node.r#type == "link" {
            let url = node.url.trim();
            if let Some(host) = &self.host
                && !url.is_empty()
            {
                host.open_url(url);
            }
            return true;
        }
        if node.r#type == "file" {
            return self.open_file(&node.file, &node.subpath);
        }
        true
    }
}

/// Colour helpers exposed as the `CanvasColors` QML singleton (`canvascards.h`).
#[derive(Debug, Clone, Copy, Default)]
pub struct CanvasColors;

impl CanvasColors {
    /// Resolve `"1"`–`"6"` (Obsidian presets, lighter in dark mode) or `"#rrggbb"` to hex; `""`
    /// for none or invalid values.
    pub fn hex(canvas_color: &str, dark: bool) -> String {
        color_hex(canvas_color, dark)
    }

    /// Normalise a colour string to `"1"`–`"6"`, `"#rrggbb"`, or `""`.
    pub fn normalize(color: &str) -> String {
        normalize_color(color)
    }
}

/// Presentation state for one card delegate (`CanvasCardContent`).
#[derive(Debug, Clone)]
pub struct CanvasCardContent {
    kind: String,
    text: String,
    file: String,
    subpath: String,
    active: bool,
    dark: bool,
    picture_url: String,
    pdf_state: String,
    pdf_pages: u32,
    rows: Vec<CardRow>,
    title: String,
    found: bool,
    message: String,
    more: i32,
    events: Vec<CardContentEvent>,
}

impl Default for CanvasCardContent {
    fn default() -> Self {
        Self::new()
    }
}

impl CanvasCardContent {
    pub fn new() -> Self {
        Self {
            kind: String::new(),
            text: String::new(),
            file: String::new(),
            subpath: String::new(),
            active: true,
            dark: false,
            picture_url: String::new(),
            pdf_state: String::new(),
            pdf_pages: 0,
            rows: Vec::new(),
            title: String::new(),
            found: false,
            message: String::new(),
            more: 0,
            events: Vec::new(),
        }
    }

    pub fn take_events(&mut self) -> Vec<CardContentEvent> {
        std::mem::take(&mut self.events)
    }

    fn emit(&mut self, event: CardContentEvent) {
        self.events.push(event);
    }

    pub fn kind(&self) -> &str {
        &self.kind
    }

    pub fn set_kind(&mut self, kind: &str) -> bool {
        if self.kind == kind {
            return false;
        }
        self.kind = kind.to_owned();
        self.emit(CardContentEvent::InputChanged);
        true
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set_text(&mut self, text: &str) -> bool {
        if self.text == text {
            return false;
        }
        self.text = text.to_owned();
        self.emit(CardContentEvent::InputChanged);
        true
    }

    pub fn file(&self) -> &str {
        &self.file
    }

    pub fn set_file(&mut self, file: &str) -> bool {
        if self.file == file {
            return false;
        }
        self.file = file.to_owned();
        self.emit(CardContentEvent::InputChanged);
        true
    }

    pub fn subpath(&self) -> &str {
        &self.subpath
    }

    pub fn set_subpath(&mut self, subpath: &str) -> bool {
        if self.subpath == subpath {
            return false;
        }
        self.subpath = subpath.to_owned();
        self.emit(CardContentEvent::InputChanged);
        true
    }

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn set_active(&mut self, active: bool) -> bool {
        if self.active == active {
            return false;
        }
        self.active = active;
        self.emit(CardContentEvent::InputChanged);
        true
    }

    pub fn dark(&self) -> bool {
        self.dark
    }

    pub fn set_dark(&mut self, dark: bool) -> bool {
        if self.dark == dark {
            return false;
        }
        self.dark = dark;
        self.emit(CardContentEvent::InputChanged);
        true
    }

    pub fn picture_url(&self) -> &str {
        &self.picture_url
    }

    pub fn pdf_state(&self) -> &str {
        &self.pdf_state
    }

    pub fn pdf_pages(&self) -> u32 {
        self.pdf_pages
    }

    pub fn rows(&self) -> &[CardRow] {
        &self.rows
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn found(&self) -> bool {
        self.found
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn more(&self) -> i32 {
        self.more
    }

    /// Recompute rendered rows and picture/PDF fields from `cards` (`CanvasCardContent::update`).
    /// Emits [`CardContentEvent::ContentChanged`] only when any output field changed.
    pub fn update(&mut self, cards: Option<&mut CanvasCards>) {
        let mut out = CardPreview::default();
        let mut picture = String::new();
        let mut pdf_state = String::new();
        let mut pdf_pages = 0;

        if let Some(cards) = cards
            && self.active
        {
            match self.kind.as_str() {
                "text" => out = cards.text(&self.text),
                "note" if !self.file.is_empty() => out = cards.note(&self.file, &self.subpath),
                "picture" => picture = cards.picture_url(&self.file),
                "drawing" => picture = cards.drawing_url(&self.file, self.dark),
                "canvas" => picture = cards.canvas_url(&self.file, self.dark),
                "pdf" => {
                    let thumb = cards.pdf(&self.file);
                    pdf_state = if thumb.state.is_empty() {
                        "unsupported".into()
                    } else {
                        thumb.state
                    };
                    pdf_pages = thumb.pages;
                    if pdf_state == "ready" {
                        picture = thumb.url;
                    }
                }
                _ => {}
            }
        }

        let picture_changed = picture != self.picture_url
            || pdf_state != self.pdf_state
            || pdf_pages != self.pdf_pages;
        self.picture_url = picture;
        self.pdf_state = pdf_state;
        self.pdf_pages = pdf_pages;

        if !picture_changed
            && out.blocks == self.rows
            && out.title == self.title
            && out.found == self.found
            && out.message == self.message
            && out.more == self.more
        {
            return;
        }
        self.rows = out.blocks;
        self.title = out.title;
        self.found = out.found;
        self.message = out.message;
        self.more = out.more;
        self.emit(CardContentEvent::ContentChanged);
    }
}
