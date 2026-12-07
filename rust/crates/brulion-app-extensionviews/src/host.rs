//! Narrow host traits, model data contracts, and emitted events (docs/RUST.md R7).
//!
//! `ExtensionPageController` never touches Qt, timers, or an async runtime: it reads view state
//! through [`ExtensionViewSource`], queues zero-delay model mutations as [`DeferredModelCall`]s,
//! and reports host actions/notifications through [`ViewEvent`]s drained via `take_events()`.

use brulion_extensions::viewtree::Line;

use crate::color::{Point, Rect};
use crate::parts::FocusTarget;

/// Kind of a block inside a `brulion.ui.markdown` line (`ExtensionViewModel::MarkdownBlock::Kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MarkdownBlockKind {
    #[default]
    Words,
    Preformatted,
    Rule,
}

/// One rendered block of a `brulion.ui.markdown` line (`ExtensionViewModel::MarkdownBlock`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MarkdownBlock {
    pub kind: MarkdownBlockKind,
    /// Words: `InlineRenderer`'s escaped rich text; Preformatted: plain text.
    pub html: String,
    pub indent: i32,
    pub below: i32,
}

/// Current display status of one picture in a `brulion.ui.pictures` line
/// (`ExtensionViewModel::PictureShown`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PictureShown {
    /// `"ready"` | `"loading"` | `"ask"` | `"failed"` | `"missing"`.
    pub state: String,
    pub url: String,
    pub error: String,
}

/// Snapshot of the view extension's running timer (`ExtensionViewModel::timer`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TimerState {
    /// Seconds remaining (`0` when no timer is running).
    pub remaining: i32,
    /// Total duration in seconds.
    pub total: i32,
    pub label: String,
    /// Formatted time left (e.g. `"1:00"`).
    pub text: String,
}

/// Narrow UI-free contract implemented by the view model backing an extension page
/// (`shell::ExtensionViewModel` in C++, or [`crate::fake_source::ExtensionViewState`] in tests and
/// pure-Rust hosts).
pub trait ExtensionViewSource {
    fn row_count(&self) -> usize;
    fn typed_line(&self, row: usize) -> Option<&Line>;
    fn markdown_at(&self, row: usize) -> Option<&[MarkdownBlock]>;
    fn pictures_shown_at(&self, row: usize) -> Option<&[PictureShown]>;
    fn pictures_waiting_at(&self, row: usize) -> &str;
    fn timer(&self) -> TimerState;
    fn selected_tab(&self, row: usize) -> Option<usize>;
    fn menu_labels(&self, row: usize, control: i32, date: &str) -> Vec<String>;
    fn format_number(&self, value: f64) -> String;
    fn stepped(&self, row: usize, control: usize, direction: i32) -> f64;

    fn activate(&mut self, row: usize);
    fn activate_control(&mut self, row: usize, control: usize, value: f64);
    fn activate_key(&mut self, key: &str) -> bool;
    fn submit_text(&mut self, row: usize, control: usize, text: &str) -> bool;
    fn enter_value(&mut self, row: usize, control: usize, text: &str) -> bool;
    fn activate_tab(&mut self, row: usize, index: usize);
    fn turn_page(&mut self, row: usize, step: i32);
    fn stop_timer(&mut self);
    fn activate_day(&mut self, row: usize, date: &str);
    fn show_pictures(&mut self, row: usize) -> usize;
}

/// Optional host formatter for ISO dates (`"YYYY-MM-DD"` → short display words, e.g. `"Sat, Nov 21"`).
pub trait DateFormatter {
    fn format_short(&self, iso_date: &str) -> String;
}

/// Events emitted by [`crate::view::ExtensionPageController`] in place of C++ callbacks and signals
/// (`onAction`, `onContentHeight`, `revealRow`, `cx.notify()`, and spinner refresh timers).
#[derive(Debug, Clone, PartialEq)]
pub enum ViewEvent {
    /// Host action `"menu"` (`{row, control, date, x, y}`).
    Menu {
        row: usize,
        /// Control index within a row, or `-1` for a line-level menu or day menu.
        control: i32,
        date: String,
        at: Point,
    },
    /// Host action `"link"` (`{url}`).
    OpenLink { url: String },
    /// Host action `"date"` (`{row, control, date}`).
    OpenDatePicker {
        row: usize,
        control: usize,
        date: String,
    },
    /// Host action `"tip"` (`{text, x, y, width, height}`; empty `text` and `bounds: None` clears).
    Tooltip { text: String, bounds: Option<Rect> },
    /// Embedded view height reported when `|height - told_height| >= 0.5` (`onContentHeight`).
    ContentHeightChanged(f32),
    /// Scroll request to bring `row` into view (`revealRow`).
    RevealRow(usize),
    /// Focus moved to `target` (`None` if cleared).
    FocusChanged(Option<FocusTarget>),
    /// View state changed and needs repainting (`cx.notify()`).
    RedrawRequested,
    /// Desired spinner repaint interval in milliseconds while pictures load (`Some(33)` or
    /// `Some(100)` with reduced motion, `None` when idle).
    SpinnerTickInterval(Option<u32>),
}

/// Deferred model mutations corresponding to `ExtensionPageView::later(...)` (`QTimer::singleShot(0)`).
///
/// The host drains them on the next event-loop tick via
/// [`crate::view::ExtensionPageController::flush_deferred`].
#[derive(Debug, Clone, PartialEq)]
pub enum DeferredModelCall {
    SubmitText {
        row: usize,
        control: usize,
        text: String,
        keep: bool,
    },
    EnterValue {
        row: usize,
        control: usize,
        text: String,
    },
    Step {
        row: usize,
        control: usize,
        direction: i32,
        text: String,
    },
    CommitSliderIfReleased,
    ActivateSlider {
        row: usize,
        control: usize,
        value: f64,
    },
}
