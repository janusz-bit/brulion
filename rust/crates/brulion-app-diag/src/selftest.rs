//! UI-free browser self-test state machines and report builders (`src/app/diag/webselftest.h/.cpp`):
//!
//! * [`parse_self_test_args`] — `--selftest-*` command-line flags;
//! * [`stroke_facts`] — freehand stroke pressure & tool facts;
//! * [`WebPicturesSelfTest`] — web pictures settle + export state machine;
//! * [`PenSelfTest`] — drawing canvas snapshot report builder & deadline tracker;
//! * [`PdfSelfTest`] — PDF route/chip/link/message deduplicated report & `open_now` result;
//! * [`LinkPartsSelfTest`] & [`sample_link_boxes`] — 2-px grid link bounding boxes & deduplicated report;
//! * [`ChatSelfTest`] — AI chat sent / notified / failures tracker;
//! * [`MediaSelfTest`] & [`generate_test_tone_wav`] — 1-second 440 Hz WAV tone probe & muted playback state machine.
//!
//! Pure Qt Quick visual-tree traversal (`QQuickItem::childItems`, `QQuickText`, `DrawingCanvas`
//! Qt Quick item, `QTimer`, `QQmlApplicationEngine` wiring) stays in the host shell. Test output
//! is never translated (matching C++).

use std::collections::HashSet;
use std::f64::consts::PI;

use brulion_drawing::{Drawing, Element, ElementType, Tool};
use brulion_io::FileEntry;
use brulion_io::exporter::{ExportInput, ExportedFile, web_picture_targets};
use brulion_media::{Pcm, wav_file};
use brulion_qt::geom::Rect;
use brulion_qtjson::{Object, Value, object_eq, qt_double};
use brulion_vault::config::VaultConfig;

/// Polling step of the web pictures, PDF, and link-parts self-tests (ms).
pub const STEP_MS: i64 = 250;

/// Polling step while [`PenSelfTest`] waits for a drawing canvas (ms).
pub const PEN_STEP_MS: i64 = 200;

/// Timeout of [`MediaSelfTest`] (ms).
pub const MEDIA_TIMEOUT_MS: i64 = 20_000;

/// Self-test switches parsed from command-line arguments (`startBrowserSelfTests`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SelfTestFlags {
    pub web_pictures: bool,
    pub pen: bool,
    pub pdf: bool,
    pub pdf_auto: bool,
    pub link_parts: bool,
    pub chat: bool,
    pub media: bool,
}

impl SelfTestFlags {
    /// True when at least one self-test that waits for `AppController::status == "ready"` is enabled.
    pub fn has_ready_tests(self) -> bool {
        self.web_pictures || self.pen || self.pdf || self.link_parts
    }

    /// True when any self-test flag is enabled.
    pub fn any(self) -> bool {
        self.has_ready_tests() || self.chat || self.media
    }
}

/// Parses `--selftest-*` flags as `startBrowserSelfTests` does (`--selftest-pdfauto` implies `pdf`).
pub fn parse_self_test_args<S: AsRef<str>>(args: &[S]) -> SelfTestFlags {
    let has = |flag: &str| args.iter().any(|a| a.as_ref() == flag);
    let pdf_auto = has("--selftest-pdfauto");
    SelfTestFlags {
        web_pictures: has("--selftest-webpictures"),
        pen: has("--selftest-pen"),
        pdf: pdf_auto || has("--selftest-pdf"),
        pdf_auto,
        link_parts: has("--selftest-linkparts"),
        chat: has("--selftest-chat"),
        media: has("--selftest-media"),
    }
}

/// Event emitted by any self-test state machine.
#[derive(Debug, Clone, PartialEq)]
pub enum SelfTestEvent {
    /// Publish `result` under JavaScript global / channel `name`.
    Publish { name: &'static str, result: Object },
    /// The self-test has finished.
    Finished,
}

fn rect_json(r: Rect) -> Object {
    let mut o = Object::new();
    o.insert("x", qt_double(r.x));
    o.insert("y", qt_double(r.y));
    o.insert("width", qt_double(r.w));
    o.insert("height", qt_double(r.h));
    o
}

fn string_array(items: &[String]) -> Value {
    Value::Array(items.iter().cloned().map(Value::from).collect())
}

/// What the pen self-test checks of a freehand stroke: `{tool: "pen"|"highlighter",
/// simulatePressure, points, pressureMin, pressureMax, pressureFirst, pressureLast (null without
/// points), width}`. Pressures are reported as stored without clamping.
pub fn stroke_facts(stroke: &Element) -> Object {
    let mut facts = Object::new();
    facts.insert(
        "tool",
        if stroke.tool == Tool::Highlighter {
            "highlighter"
        } else {
            "pen"
        },
    );
    facts.insert("simulatePressure", stroke.simulate_pressure);
    facts.insert(
        "points",
        i64::try_from(stroke.points.len()).unwrap_or(i64::MAX),
    );
    facts.insert("width", qt_double(stroke.width));
    if stroke.points.is_empty() {
        for key in [
            "pressureMin",
            "pressureMax",
            "pressureFirst",
            "pressureLast",
        ] {
            facts.insert(key, Value::Null);
        }
        return facts;
    }
    let mut lo = stroke.points[0].pressure;
    let mut hi = stroke.points[0].pressure;
    for pt in &stroke.points[1..] {
        if pt.pressure < lo {
            lo = pt.pressure;
        }
        if pt.pressure > hi {
            hi = pt.pressure;
        }
    }
    facts.insert("pressureMin", qt_double(lo));
    facts.insert("pressureMax", qt_double(hi));
    facts.insert("pressureFirst", qt_double(stroke.points[0].pressure));
    facts.insert(
        "pressureLast",
        qt_double(stroke.points[stroke.points.len() - 1].pressure),
    );
    facts
}

// ---- WebPicturesSelfTest ----------------------------------------------------------------------

/// Current state of one web picture as returned by `Workspace::webPicture(url)`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WebPictureStatus {
    pub state: String,
    pub error: String,
    pub format: String,
    pub width: i32,
    pub height: i32,
}

/// Current state of an export run as read from `ExportController`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExportSnapshot {
    pub state: String,
    pub error_text: String,
    pub files: Vec<ExportedFile>,
    pub warnings: Vec<String>,
}

/// Configuration of [`WebPicturesSelfTest`] (`WebPicturesSelfTest::Options`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebPicturesOptions {
    pub page: String,
    pub ui_grace_ms: i64,
    pub settle_ms: i64,
    pub ui_settle_ms: i64,
    pub export_ms: i64,
    pub export_copies: bool,
    pub export_format: String,
    pub export_scope: String,
    pub save: bool,
}

impl Default for WebPicturesOptions {
    fn default() -> Self {
        Self {
            page: String::new(),
            ui_grace_ms: 10_000,
            settle_ms: 45_000,
            ui_settle_ms: 5_000,
            export_ms: 90_000,
            export_copies: true,
            export_format: "html-single".to_owned(),
            export_scope: "vault".to_owned(),
            save: true,
        }
    }
}

/// Narrow host interface for [`WebPicturesSelfTest`] (R7).
pub trait WebPicturesHost {
    fn web_pictures_shown(&self) -> bool;
    fn web_page_scheme(&self) -> String;
    fn read_page_bytes(&self, path: &str) -> Option<Vec<u8>>;
    fn vault_config(&self) -> VaultConfig;
    fn web_picture(&self, url: &str) -> WebPictureStatus;
    /// Visible `"webPictureText"` texts when a window exists; `None` when headless.
    fn shown_web_picture_texts(&self) -> Option<Vec<String>>;
    fn workspace_ready(&self) -> bool;
    fn start_export(&self, format: &str, scope: &str, web_pictures_mode: &str);
    /// Attempts `ExportController::saveInBrowser()`. Returns `true` if handled asynchronously /
    /// re-entrantly (transitioning state to `"saved"`), `false` off the browser.
    fn save_export_in_browser(&self) -> bool;
    fn export_snapshot(&self) -> ExportSnapshot;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WebPicturesPhase {
    Idle,
    Grace,
    Polling,
    WaitingForIndex,
    Exporting,
    Done,
}

/// State machine for `?selftest=webpictures` (`WebPicturesSelfTest`).
#[derive(Debug)]
pub struct WebPicturesSelfTest {
    options: WebPicturesOptions,
    phase: WebPicturesPhase,
    urls: Vec<String>,
    signalled: HashSet<String>,
    ui_fetched: HashSet<String>,
    started_at_ms: i64,
    phase_started_at_ms: i64,
    settled_at_ms: Option<i64>,
    pictures_report: Object,
    export_report: Object,
    events: Vec<SelfTestEvent>,
}

impl WebPicturesSelfTest {
    pub fn new(options: WebPicturesOptions) -> Self {
        Self {
            options,
            phase: WebPicturesPhase::Idle,
            urls: Vec::new(),
            signalled: HashSet::new(),
            ui_fetched: HashSet::new(),
            started_at_ms: 0,
            phase_started_at_ms: 0,
            settled_at_ms: None,
            pictures_report: Object::new(),
            export_report: Object::new(),
            events: Vec::new(),
        }
    }

    pub fn take_events(&mut self) -> Vec<SelfTestEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn pictures_report(&self) -> &Object {
        &self.pictures_report
    }

    pub fn export_report(&self) -> &Object {
        &self.export_report
    }

    pub fn is_finished(&self) -> bool {
        self.phase == WebPicturesPhase::Done
    }

    /// Active polling interval for the host's timer, or `None` when idle/done.
    pub fn timer_interval_ms(&self) -> Option<i64> {
        match self.phase {
            WebPicturesPhase::Idle | WebPicturesPhase::Done => None,
            WebPicturesPhase::Grace
            | WebPicturesPhase::Polling
            | WebPicturesPhase::WaitingForIndex
            | WebPicturesPhase::Exporting => Some(STEP_MS),
        }
    }

    /// Records a `Workspace::webPictureChanged(url)` notification. Notifications that arrive
    /// before polling begins mark the URL as fetched by the editor UI (`uiFetched`).
    pub fn on_web_picture_changed(&mut self, url: &str) {
        if matches!(self.phase, WebPicturesPhase::Idle | WebPicturesPhase::Grace) && !url.is_empty()
        {
            self.signalled.insert(url.to_owned());
        }
    }

    /// Starts the self-test at `now_ms`.
    pub fn start(&mut self, host: &dyn WebPicturesHost, now_ms: i64) {
        self.started_at_ms = now_ms;
        if !host.web_pictures_shown() {
            let mut report = Object::new();
            report.insert("page", self.options.page.clone());
            report.insert("done", true);
            report.insert("refused", true);
            report.insert(
                "error",
                "pictures from the internet are not shown without asking on this device",
            );
            report.insert("pictures", Value::Array(Vec::new()));
            self.pictures_report = report.clone();
            self.events.push(SelfTestEvent::Publish {
                name: "brulionWebPictureSelfTest",
                result: report,
            });
            self.finish();
            return;
        }
        if !self.options.page.is_empty()
            && let Some(bytes) = host.read_page_bytes(&self.options.page)
        {
            let input = ExportInput {
                files: vec![FileEntry::new(self.options.page.clone(), bytes)],
                config: host.vault_config(),
                ..ExportInput::default()
            };
            self.urls = web_picture_targets(&input);
        }
        self.enter_phase(WebPicturesPhase::Grace, now_ms);
        self.grace_step(host, now_ms);
    }

    /// Advances the active timer step at `now_ms`.
    pub fn tick(&mut self, host: &dyn WebPicturesHost, now_ms: i64) {
        match self.phase {
            WebPicturesPhase::Grace => self.grace_step(host, now_ms),
            WebPicturesPhase::Polling => self.poll_step(host, now_ms),
            WebPicturesPhase::WaitingForIndex => {
                if host.workspace_ready() {
                    self.start_export(host, now_ms);
                } else if now_ms - self.phase_started_at_ms >= self.options.export_ms {
                    self.publish_export(host, "timeout");
                }
            }
            WebPicturesPhase::Exporting => {
                if now_ms - self.phase_started_at_ms >= self.options.export_ms {
                    self.publish_export(host, "timeout");
                }
            }
            WebPicturesPhase::Idle | WebPicturesPhase::Done => {}
        }
    }

    /// Handles `ExportController::stateChanged`.
    pub fn on_export_state_changed(&mut self, host: &dyn WebPicturesHost) {
        if self.phase != WebPicturesPhase::Exporting {
            return;
        }
        let snap = host.export_snapshot();
        if snap.state == "ready" {
            if self.options.save && host.save_export_in_browser() {
                return;
            }
            self.publish_export(host, "ready");
        } else if snap.state == "saved" || snap.state == "error" {
            self.publish_export(host, &snap.state);
        }
    }

    fn enter_phase(&mut self, phase: WebPicturesPhase, now_ms: i64) {
        self.phase = phase;
        self.phase_started_at_ms = now_ms;
    }

    fn finish(&mut self) {
        self.phase = WebPicturesPhase::Done;
        self.events.push(SelfTestEvent::Finished);
    }

    fn grace_step(&mut self, host: &dyn WebPicturesHost, now_ms: i64) {
        let all_told = self.urls.iter().all(|u| self.signalled.contains(u));
        if !all_told && now_ms - self.phase_started_at_ms < self.options.ui_grace_ms {
            return;
        }
        for url in &self.urls {
            if self.signalled.contains(url) {
                self.ui_fetched.insert(url.clone());
            }
        }
        self.enter_phase(WebPicturesPhase::Polling, now_ms);
        self.poll_step(host, now_ms);
    }

    fn poll_step(&mut self, host: &dyn WebPicturesHost, now_ms: i64) {
        // Every picture is inspected on every step (starts its fetch): no early exit.
        let mut settled = true;
        for url in &self.urls {
            let status = host.web_picture(url);
            if status.state != "ready" && status.state != "failed" && status.state != "ask" {
                settled = false;
            }
        }
        if settled {
            let settled_at = *self.settled_at_ms.get_or_insert(now_ms);
            if let Some(shown) = host.shown_web_picture_texts()
                && now_ms - settled_at < self.options.ui_settle_ms
            {
                for url in &self.urls {
                    let pic = host.web_picture(url);
                    if pic.state == "failed" && !shown.contains(&pic.error) {
                        return;
                    }
                }
            }
            self.publish_pictures(host, false, now_ms);
        } else if now_ms - self.phase_started_at_ms >= self.options.settle_ms {
            self.publish_pictures(host, true, now_ms);
        }
    }

    fn publish_pictures(&mut self, host: &dyn WebPicturesHost, timed_out: bool, now_ms: i64) {
        let mut pictures = Vec::with_capacity(self.urls.len());
        for url in &self.urls {
            let p = host.web_picture(url);
            let mut item = Object::new();
            item.insert("url", url.clone());
            item.insert("state", p.state);
            item.insert("error", p.error);
            item.insert("format", p.format);
            item.insert("width", p.width);
            item.insert("height", p.height);
            item.insert("uiFetched", self.ui_fetched.contains(url));
            pictures.push(Value::Object(item));
        }
        let mut report = Object::new();
        report.insert("page", self.options.page.clone());
        report.insert("pageScheme", host.web_page_scheme());
        report.insert("done", true);
        report.insert("refused", false);
        report.insert("timedOut", timed_out);
        report.insert("elapsedMs", qt_double((now_ms - self.started_at_ms) as f64));
        report.insert("pictures", Value::Array(pictures));
        if let Some(shown) = host.shown_web_picture_texts() {
            report.insert("shownTexts", string_array(&shown));
        }
        self.pictures_report = report.clone();
        self.events.push(SelfTestEvent::Publish {
            name: "brulionWebPictureSelfTest",
            result: report,
        });
        if !self.options.export_copies {
            self.finish();
            return;
        }
        self.enter_phase(WebPicturesPhase::WaitingForIndex, now_ms);
    }

    fn start_export(&mut self, host: &dyn WebPicturesHost, now_ms: i64) {
        self.enter_phase(WebPicturesPhase::Exporting, now_ms);
        host.start_export(
            &self.options.export_format,
            &self.options.export_scope,
            "include",
        );
    }

    fn publish_export(&mut self, host: &dyn WebPicturesHost, state: &str) {
        if self.phase == WebPicturesPhase::Done {
            return;
        }
        self.phase = WebPicturesPhase::Done;
        let snap = host.export_snapshot();
        let (file_name, data) = match snap.files.first() {
            Some(first) => (first.name.clone(), first.data.as_slice()),
            None => (String::new(), &[][..]),
        };
        let data_pictures = count_subslice(data, b"src=\"data:image/");
        let mut report = Object::new();
        report.insert("state", state);
        report.insert("errorText", snap.error_text);
        report.insert("format", self.options.export_format.clone());
        report.insert("scope", self.options.export_scope.clone());
        report.insert("fileName", file_name);
        report.insert("bytes", qt_double(data.len() as f64));
        report.insert(
            "dataPictures",
            i64::try_from(data_pictures).unwrap_or(i64::MAX),
        );
        report.insert("warnings", string_array(&snap.warnings));
        report.insert("saved", state == "saved");
        self.export_report = report.clone();
        self.events.push(SelfTestEvent::Publish {
            name: "brulionExportSelfTest",
            result: report,
        });
        self.events.push(SelfTestEvent::Finished);
    }
}

fn count_subslice(haystack: &[u8], needle: &[u8]) -> usize {
    if needle.is_empty() || haystack.len() < needle.len() {
        return 0;
    }
    let mut count = 0;
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            count += 1;
            i += needle.len();
        } else {
            i += 1;
        }
    }
    count
}

// ---- PenSelfTest ------------------------------------------------------------------------------

/// Snapshot of an interactive drawing canvas as observed by [`PenSelfTest`].
#[derive(Debug, Clone)]
pub struct PenCanvasSnapshot {
    pub editable: bool,
    pub modified: bool,
    pub stylus_seen: bool,
    pub zoom: f64,
    /// Canvas rectangle in window coordinates.
    pub canvas_rect: Rect,
    pub drawing: Drawing,
    /// Bounding box in window coordinates for each freedraw stroke in `drawing.strokes` (same
    /// order as `drawing.strokes`, `None` when the stroke has no points).
    pub stroke_screen_bounds: Vec<Option<Rect>>,
}

/// State machine & report builder for `?selftest=pen` (`PenSelfTest`).
#[derive(Debug)]
pub struct PenSelfTest {
    deadline_ms: i64,
    started_at_ms: i64,
    waiting: bool,
    found: bool,
    changes: i32,
    last_report: Object,
    events: Vec<SelfTestEvent>,
}

impl Default for PenSelfTest {
    fn default() -> Self {
        Self::new()
    }
}

impl PenSelfTest {
    pub fn new() -> Self {
        Self {
            deadline_ms: 30_000,
            started_at_ms: 0,
            waiting: false,
            found: false,
            changes: 0,
            last_report: Self::not_found_report(),
            events: Vec::new(),
        }
    }

    pub fn set_deadline_ms(&mut self, ms: i64) {
        self.deadline_ms = ms;
    }

    pub fn timer_interval_ms(&self) -> Option<i64> {
        self.waiting.then_some(PEN_STEP_MS)
    }

    pub fn report(&self) -> &Object {
        &self.last_report
    }

    pub fn take_events(&mut self) -> Vec<SelfTestEvent> {
        std::mem::take(&mut self.events)
    }

    /// Starts looking for a canvas at `now_ms`.
    pub fn start(&mut self, snapshot: Option<&PenCanvasSnapshot>, now_ms: i64) {
        self.started_at_ms = now_ms;
        self.waiting = true;
        self.look(snapshot, now_ms);
    }

    /// Polling step while waiting for a canvas.
    pub fn look(&mut self, snapshot: Option<&PenCanvasSnapshot>, now_ms: i64) {
        if self.found {
            return;
        }
        let Some(snap) = snapshot else {
            if now_ms - self.started_at_ms >= self.deadline_ms {
                self.waiting = false;
                self.last_report = Self::not_found_report();
                self.events.push(SelfTestEvent::Publish {
                    name: "brulionPenSelfTest",
                    result: self.last_report.clone(),
                });
            }
            return;
        };
        self.waiting = false;
        self.found = true;
        self.publish_snapshot(snap);
    }

    /// Handles `DrawingCanvas::contentChanged`: increments `changes` and publishes.
    pub fn on_content_changed(&mut self, snap: &PenCanvasSnapshot) {
        self.changes += 1;
        self.publish_snapshot(snap);
    }

    /// Handles `stylusSeenChanged` / `loadedChanged` / `viewChanged` / `modifiedChanged`.
    pub fn on_state_changed(&mut self, snap: &PenCanvasSnapshot) {
        self.publish_snapshot(snap);
    }

    /// Handles `DrawingCanvas::destroyed`: resumes looking for a canvas.
    pub fn on_canvas_destroyed(&mut self, now_ms: i64) {
        self.found = false;
        self.started_at_ms = now_ms;
        self.waiting = true;
        self.last_report = Self::not_found_report();
    }

    fn publish_snapshot(&mut self, snap: &PenCanvasSnapshot) {
        let report = Self::build_report(snap, self.changes);
        self.last_report = report.clone();
        self.events.push(SelfTestEvent::Publish {
            name: "brulionPenSelfTest",
            result: report,
        });
    }

    fn not_found_report() -> Object {
        let mut o = Object::new();
        o.insert("found", false);
        o.insert("error", "no drawing canvas on screen");
        o
    }

    /// Builds the `brulionPenSelfTest` JSON object from a canvas snapshot and change count.
    pub fn build_report(snap: &PenCanvasSnapshot, changes: i32) -> Object {
        let mut strokes = Vec::new();
        for (idx, element) in snap.drawing.strokes.iter().enumerate() {
            if element.r#type != ElementType::Freedraw {
                continue;
            }
            let mut facts = stroke_facts(element);
            if !element.points.is_empty()
                && let Some(bounds) = snap.stroke_screen_bounds.get(idx).copied().flatten()
            {
                facts.insert("bounds", rect_json(bounds));
            }
            strokes.push(Value::Object(facts));
        }
        let mut o = Object::new();
        o.insert("found", true);
        o.insert("editable", snap.editable);
        o.insert("modified", snap.modified);
        o.insert("stylusSeen", snap.stylus_seen);
        o.insert("zoom", qt_double(snap.zoom));
        o.insert(
            "strokeCount",
            i64::try_from(strokes.len()).unwrap_or(i64::MAX),
        );
        o.insert(
            "elements",
            i64::try_from(snap.drawing.strokes.len()).unwrap_or(i64::MAX),
        );
        o.insert("changes", changes);
        o.insert("canvas", rect_json(snap.canvas_rect));
        o.insert("strokes", Value::Array(strokes));
        o
    }
}

// ---- PdfSelfTest ------------------------------------------------------------------------------

/// Scene rectangle using `{x, y, w, h}` keys (as `PdfSelfTest` emits).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PdfRectSnapshot {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl PdfRectSnapshot {
    fn to_json(self) -> Object {
        let mut o = Object::new();
        o.insert("x", qt_double(self.x));
        o.insert("y", qt_double(self.y));
        o.insert("w", qt_double(self.w));
        o.insert("h", qt_double(self.h));
        o
    }
}

/// Snapshot of the first visible `"pdfEmbedChip"` on screen.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PdfChipSnapshot {
    pub rect: PdfRectSnapshot,
    pub icon: String,
    pub text: String,
}

/// Visual + route snapshot fed to [`PdfSelfTest`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PdfSnapshot {
    pub route_view: String,
    pub route_path: String,
    pub chip: Option<PdfChipSnapshot>,
    pub link: Option<PdfRectSnapshot>,
    pub message: String,
    pub button: String,
}

/// Result of calling `Workspace::openInOtherApp(path)` synchronously.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PdfOpenResult {
    pub opened: bool,
    pub notices: Vec<String>,
    pub errors: Vec<String>,
}

/// State machine for `?selftest=pdf` and `?selftest=pdfauto` (`PdfSelfTest`).
#[derive(Debug)]
pub struct PdfSelfTest {
    duration_ms: i64,
    started_at_ms: i64,
    running: bool,
    last: Option<Object>,
    events: Vec<SelfTestEvent>,
}

impl Default for PdfSelfTest {
    fn default() -> Self {
        Self::new()
    }
}

impl PdfSelfTest {
    pub fn new() -> Self {
        Self {
            duration_ms: 120_000,
            started_at_ms: 0,
            running: false,
            last: None,
            events: Vec::new(),
        }
    }

    pub fn set_duration_ms(&mut self, ms: i64) {
        self.duration_ms = ms;
    }

    pub fn timer_interval_ms(&self) -> Option<i64> {
        self.running.then_some(STEP_MS)
    }

    pub fn take_events(&mut self) -> Vec<SelfTestEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn start(&mut self, snapshot: &PdfSnapshot, now_ms: i64) {
        self.started_at_ms = now_ms;
        self.running = true;
        self.look(snapshot, now_ms);
    }

    /// Builds `brulionPdfSelfTest` JSON from `snapshot`.
    pub fn build_report(snapshot: &PdfSnapshot) -> Object {
        let mut route = Object::new();
        route.insert("view", snapshot.route_view.clone());
        route.insert("path", snapshot.route_path.clone());

        let mut out = Object::new();
        out.insert("route", route);
        match &snapshot.chip {
            Some(chip) => {
                let mut c = chip.rect.to_json();
                c.insert("icon", chip.icon.clone());
                c.insert("text", chip.text.clone());
                out.insert("chip", c);
            }
            None => out.insert("chip", Value::Null),
        }
        match snapshot.link {
            Some(link) => out.insert("link", link.to_json()),
            None => out.insert("link", Value::Null),
        }
        out.insert("message", snapshot.message.clone());
        out.insert("button", snapshot.button.clone());
        out
    }

    /// Checks `snapshot` at `now_ms`, publishing only when the report changes.
    pub fn look(&mut self, snapshot: &PdfSnapshot, now_ms: i64) {
        if now_ms - self.started_at_ms >= self.duration_ms {
            self.running = false;
        }
        let now = Self::build_report(snapshot);
        if self.last.as_ref().is_some_and(|prev| object_eq(prev, &now)) {
            return;
        }
        self.last = Some(now.clone());
        self.events.push(SelfTestEvent::Publish {
            name: "brulionPdfSelfTest",
            result: now,
        });
    }

    /// Publishes `"brulionPdfOpenSelfTest"` for `openNow(path)`.
    pub fn publish_open_result(&mut self, path: &str, result: &PdfOpenResult) {
        let mut out = Object::new();
        out.insert("path", path);
        out.insert("opened", result.opened);
        out.insert("notices", string_array(&result.notices));
        out.insert("errors", string_array(&result.errors));
        self.events.push(SelfTestEvent::Publish {
            name: "brulionPdfOpenSelfTest",
            result: out,
        });
    }
}

// ---- LinkPartsSelfTest ------------------------------------------------------------------------

/// One sampled link bounding box in window coordinates (`LinkPartsSelfTest::linkBoxes`).
#[derive(Debug, Clone, PartialEq)]
pub struct LinkBox {
    pub href: String,
    pub rect: Rect,
}

/// Samples `link_at(x, y)` on a 2-px grid `(1, 3, 5, …)` across `(width, height)`, merging points
/// per `href` in order of first sight, and offsets each box by `(origin_x, origin_y)`.
pub fn sample_link_boxes(
    width: f64,
    height: f64,
    origin_x: f64,
    origin_y: f64,
    mut link_at: impl FnMut(f64, f64) -> String,
) -> Vec<LinkBox> {
    struct RawBox {
        href: String,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
    }
    let mut boxes: Vec<RawBox> = Vec::new();
    let mut y = 1i32;
    while f64::from(y) < height {
        let mut x = 1i32;
        while f64::from(x) < width {
            let href = link_at(f64::from(x), f64::from(y));
            if !href.is_empty() {
                if let Some(existing) = boxes.iter_mut().find(|b| b.href == href) {
                    existing.x1 = existing.x1.min(x);
                    existing.y1 = existing.y1.min(y);
                    existing.x2 = existing.x2.max(x);
                    existing.y2 = existing.y2.max(y);
                } else {
                    boxes.push(RawBox {
                        href,
                        x1: x,
                        y1: y,
                        x2: x,
                        y2: y,
                    });
                }
            }
            x += 2;
        }
        y += 2;
    }
    boxes
        .into_iter()
        .map(|b| LinkBox {
            href: b.href,
            rect: Rect {
                x: origin_x + f64::from(b.x1),
                y: origin_y + f64::from(b.y1),
                w: f64::from(b.x2 - b.x1),
                h: f64::from(b.y2 - b.y1),
            },
        })
        .collect()
}

/// Visual + route snapshot fed to [`LinkPartsSelfTest`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LinkPartsSnapshot {
    pub ready: bool,
    pub parts: Vec<LinkBox>,
    pub route_view: String,
    pub route_path: String,
}

/// State machine for `?selftest=linkparts` (`LinkPartsSelfTest`).
#[derive(Debug, Default)]
pub struct LinkPartsSelfTest {
    running: bool,
    last: Option<Object>,
    events: Vec<SelfTestEvent>,
}

impl LinkPartsSelfTest {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn timer_interval_ms(&self) -> Option<i64> {
        self.running.then_some(STEP_MS)
    }

    pub fn take_events(&mut self) -> Vec<SelfTestEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn build_report(snapshot: &LinkPartsSnapshot) -> Object {
        let parts: Vec<Value> = snapshot
            .parts
            .iter()
            .map(|p| {
                let mut o = rect_json(p.rect);
                o.insert("href", p.href.clone());
                Value::Object(o)
            })
            .collect();
        let mut route = Object::new();
        route.insert("view", snapshot.route_view.clone());
        route.insert("path", snapshot.route_path.clone());
        let mut out = Object::new();
        out.insert("ready", snapshot.ready);
        out.insert("parts", Value::Array(parts));
        out.insert("route", route);
        out
    }

    pub fn start(&mut self, snapshot: &LinkPartsSnapshot) {
        self.running = true;
        self.look(snapshot);
    }

    pub fn look(&mut self, snapshot: &LinkPartsSnapshot) {
        let now = Self::build_report(snapshot);
        if self.last.as_ref().is_some_and(|prev| object_eq(prev, &now)) {
            return;
        }
        self.last = Some(now.clone());
        self.events.push(SelfTestEvent::Publish {
            name: "brulionLinkPartsSelfTest",
            result: now,
        });
    }
}

// ---- ChatSelfTest -----------------------------------------------------------------------------

/// Notification recorded by [`ChatSelfTest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatNotification {
    pub path: String,
    pub title: String,
    pub text: String,
    pub question: bool,
}

/// State machine for `?selftest=chat` (`ChatSelfTest`).
#[derive(Debug, Default)]
pub struct ChatSelfTest {
    sent: Vec<String>,
    notified: Vec<ChatNotification>,
    failures: Vec<String>,
    report: Object,
    events: Vec<SelfTestEvent>,
}

impl ChatSelfTest {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn start(&mut self) {
        self.publish();
    }

    pub fn report(&self) -> &Object {
        &self.report
    }

    pub fn take_events(&mut self) -> Vec<SelfTestEvent> {
        std::mem::take(&mut self.events)
    }

    /// Conversation paths currently tracked (empty string for a new conversation, plus `sent`).
    pub fn watched_paths(&self) -> Vec<String> {
        let mut paths = Vec::with_capacity(1 + self.sent.len());
        paths.push(String::new());
        paths.extend(self.sent.iter().cloned());
        paths
    }

    /// Records `WorkspaceChats::written(path)` (deduplicated).
    pub fn on_written(&mut self, path: &str) {
        if self.sent.iter().any(|s| s == path) {
            return;
        }
        self.sent.push(path.to_owned());
        self.publish();
    }

    /// Records `WorkspaceChats::notificationWanted`.
    pub fn on_notification_wanted(&mut self, notification: ChatNotification) {
        self.notified.push(notification);
        self.publish();
    }

    /// Records `WorkspaceChats::stateChanged`: queries `failure_for(path)` for `""` and every sent
    /// path, appending each non-empty unseen failure once.
    pub fn on_state_changed(&mut self, mut failure_for: impl FnMut(&str) -> String) {
        let paths = self.watched_paths();
        let mut changed = false;
        for path in &paths {
            let failure = failure_for(path);
            if !failure.is_empty() && !self.failures.contains(&failure) {
                self.failures.push(failure);
                changed = true;
            }
        }
        if changed {
            self.publish();
        }
    }

    fn publish(&mut self) {
        let notified: Vec<Value> = self
            .notified
            .iter()
            .map(|n| {
                let mut o = Object::new();
                o.insert("path", n.path.clone());
                o.insert("title", n.title.clone());
                o.insert("text", n.text.clone());
                o.insert("question", n.question);
                Value::Object(o)
            })
            .collect();
        let mut report = Object::new();
        report.insert("ready", true);
        report.insert("sent", string_array(&self.sent));
        report.insert("notified", Value::Array(notified));
        report.insert("failures", string_array(&self.failures));
        self.report = report.clone();
        self.events.push(SelfTestEvent::Publish {
            name: "brulionChatSelfTest",
            result: report,
        });
    }
}

// ---- MediaSelfTest ----------------------------------------------------------------------------

/// Result of probing the generated WAV file (`media::MediaInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MediaProbeInfo {
    pub ok: bool,
    pub duration_ms: i64,
    pub has_video: bool,
    pub error: String,
}

/// Narrow host interface for [`MediaSelfTest`] (R7).
pub trait MediaSelfTestHost {
    /// Returns the path where `brulion-media-selftest.wav` should be written.
    fn temp_wav_path(&self) -> String;
    /// Writes `bytes` to `path` (creating parent directories as needed).
    fn write_file(&self, path: &str, bytes: &[u8]) -> Result<(), String>;
    /// Removes `path` (harmless if missing).
    fn remove_file(&self, path: &str);
    /// Starts probing `path`.
    fn probe(&self, path: &str);
    /// Whether this build has an audio player engine available.
    fn engine_available(&self) -> bool;
    /// Starts muted playback of `path`.
    fn play_muted(&self, path: &str);
    /// Reported duration of the active player engine (`-1` when unavailable).
    fn engine_duration_ms(&self) -> i64;
}

/// Generates the 1-second 440 Hz 16 kHz mono WAV tone used by [`MediaSelfTest`].
pub fn generate_test_tone_wav() -> Vec<u8> {
    let mut samples = Vec::with_capacity(16_000);
    for i in 0..16_000 {
        let sample = (0.3 * (2.0 * PI * 440.0 * f64::from(i) / 16_000.0).sin()) as f32;
        samples.push(sample);
    }
    let tone = Pcm {
        sample_rate: 16_000,
        channels: 1,
        samples,
    };
    wav_file(&tone)
}

/// State machine for `?selftest=media` (`MediaSelfTest`).
#[derive(Debug, Default)]
pub struct MediaSelfTest {
    file: String,
    report: Object,
    reached_ms: i64,
    done: bool,
    timeout_armed: bool,
    events: Vec<SelfTestEvent>,
}

impl MediaSelfTest {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn report(&self) -> &Object {
        &self.report
    }

    pub fn is_done(&self) -> bool {
        self.done
    }

    pub fn file_path(&self) -> &str {
        &self.file
    }

    pub fn timeout_ms(&self) -> Option<i64> {
        (self.timeout_armed && !self.done).then_some(MEDIA_TIMEOUT_MS)
    }

    pub fn take_events(&mut self) -> Vec<SelfTestEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn start(&mut self, host: &dyn MediaSelfTestHost) {
        let wav = generate_test_tone_wav();
        self.file = host.temp_wav_path();
        if host.write_file(&self.file, &wav).is_err() {
            let msg = format!("cannot write {}", self.file);
            self.finish(host, &msg);
            return;
        }
        self.timeout_armed = true;
        host.probe(&self.file);
    }

    pub fn on_probed(&mut self, host: &dyn MediaSelfTestHost, info: &MediaProbeInfo) {
        if self.done {
            return;
        }
        let mut probed = Object::new();
        probed.insert("ok", info.ok);
        probed.insert("durationMs", qt_double(info.duration_ms as f64));
        probed.insert("hasVideo", info.has_video);
        probed.insert("error", info.error.clone());
        self.report.insert("probed", probed);

        if !host.engine_available() {
            self.finish(host, "no player in this build");
            return;
        }
        host.play_muted(&self.file);
    }

    pub fn on_position(&mut self, position_ms: i64) {
        if !self.done {
            self.reached_ms = self.reached_ms.max(position_ms);
        }
    }

    pub fn on_ended(&mut self, host: &dyn MediaSelfTestHost) {
        self.finish(host, "");
    }

    pub fn on_error(&mut self, host: &dyn MediaSelfTestHost, error: &str) {
        if !error.is_empty() {
            self.finish(host, error);
        }
    }

    pub fn on_timeout(&mut self, host: &dyn MediaSelfTestHost) {
        self.finish(host, "no end in time");
    }

    /// Removes the temporary WAV file (matching `~MediaSelfTest`).
    pub fn cleanup(&mut self, host: &dyn MediaSelfTestHost) {
        if !self.file.is_empty() {
            host.remove_file(&self.file);
            self.file.clear();
        }
    }

    fn finish(&mut self, host: &dyn MediaSelfTestHost, why: &str) {
        if self.done {
            return;
        }
        self.done = true;
        self.timeout_armed = false;
        let duration_ms = if host.engine_available() {
            host.engine_duration_ms()
        } else {
            -1
        };
        let mut played = Object::new();
        played.insert("durationMs", qt_double(duration_ms as f64));
        played.insert("reachedMs", qt_double(self.reached_ms as f64));
        played.insert("ended", why.is_empty());
        played.insert("error", why);
        self.report.insert("played", played);
        let probed_ok = self.report.value("probed").get("ok").to_bool();
        self.report.insert("ok", why.is_empty() && probed_ok);
        self.events.push(SelfTestEvent::Publish {
            name: "brulionMediaSelfTest",
            result: self.report.clone(),
        });
        self.events.push(SelfTestEvent::Finished);
    }
}
