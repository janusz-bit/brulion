//! Extension views' UI-free app logic — the Rust side of `src/app/extensionviews` (docs/RUST.md
//! Phase 7, docs/EXTENSIONS.md "Views drawn by Atrament").
//!
//! No Qt, no Atrament widgets, no async runtime, and no I/O of its own (R7): the view state
//! machine reads an extension's typed view tree through [`host::ExtensionViewSource`], queues
//! zero-delay model mutations as [`host::DeferredModelCall`]s, and emits host actions and redraw
//! signals as [`host::ViewEvent`]s drained via [`view::ExtensionPageController::take_events`].
//! All text positions are UTF-8 byte offsets (R5), and every interface string goes through `tr!`
//! (`brulion-tr`) matching the C++ contexts (`"ShellExtensionView"` and `"BSpinner"`).
//!
//! | Module | C++ file(s) | What |
//! |---|---|---|
//! | [`color`] | `base/color.h`, `base/geometry.h`, `renderedspans.cpp` | UI-free sRGB [`color::Color`] (source-over blending, hex, CSS parsing), [`color::Point`], [`color::Rect`] |
//! | [`look`] | `extensionpageview.h`/`.cpp`, `extensionfields.cpp`, `extensioncharts.cpp`, `extensionparts.cpp` | [`look::ExtensionPageLook`] (`from_map`), button/tone/progress/day/switch/slider/tabs colour resolution, chart theme palette |
//! | [`host`] | `extensionpageview.h`, `extensionviewmodel.h` | [`host::ExtensionViewSource`], [`host::DateFormatter`], [`host::ViewEvent`], [`host::DeferredModelCall`], [`host::MarkdownBlock`], [`host::PictureShown`], [`host::TimerState`] |
//! | [`parts`] | `extensionpageview.cpp`, `extensionparts.cpp`, `partrecorder.h` | [`parts::part_named`], [`parts::PartRecorder`], [`parts::FocusTarget`], [`parts::focus_order`], [`parts::Keystroke`], [`parts::shortcut_name`], [`parts::key_caption`], layout widths, check/button/header/timer/menu ARIA labels |
//! | [`fields`] | `extensionfields.cpp` | [`fields::FieldWords`], [`fields::FieldState`], [`fields::SlideState`], input/stepper/select/date/slider display & ARIA helpers |
//! | [`charts`] | `extensioncharts.cpp` | table column shares, [`charts::chart_from_view`], [`charts::ChartCache`], [`charts::heat_columns`], [`charts::heat_header_named`], [`charts::HeatTipState`], [`charts::month_grid`], day state labels |
//! | [`pictures`] | `extensionpictures.cpp` | [`pictures::picture_name`], [`pictures::picture_problem`], [`pictures::picture_grid_layout`], [`pictures::picture_waiting_button`], spinner tick/phase timing |
//! | [`markdown`] | `extensionpageview.cpp`, `renderedspans.cpp`, `extensionviewmodel.cpp` | [`markdown::markdown_blocks`], [`markdown::markdown_html`], [`markdown::RenderedTextCache`], [`markdown::rendered_links`], [`markdown::view_markdown_links`] |
//! | [`view`] | `extensionpageview.h`/`.cpp`, `extensionfields.cpp`, `extensioncharts.cpp`, `extensionparts.cpp`, `extensionpictures.cpp` | [`view::ExtensionPageController`] state machine and [`view::ViewSnapshot`] (ARIA tree + resolved styles) |
//! | [`fake_source`] | `extensionviewmodel.cpp` (subset), `tst_atrament_extensionview.cpp` | [`fake_source::ExtensionViewState`]: Luau-backed [`host::ExtensionViewSource`] with in-place shape diffing ([`fake_source::same_view_shape`]) |
//!
//! # What stays in the host
//!
//! * Element construction and painting (`atrament::div`, `text`, `canvas`, `img`, `slider`,
//!   `switchControl`, `segmented`, `DiagramElement`, `iconElement`, `taskBoxShape`, `keyedList`,
//!   `paintSpinner`) — or, in Phase 9, the Tauri v2 web frontend components rendering the snapshot.
//! * Window/entity handles, native focus handles, text-input widgets, and image decoding threads
//!   (`PictureCache`).
//! * `QObject` / `QAbstractListModel` shells and QML integration (`ExtensionAtramentLines.qml`,
//!   `ExtensionAtramentSelfTest.qml`).

#![forbid(unsafe_code)]

pub mod charts;
pub mod color;
pub mod fake_source;
pub mod fields;
pub mod host;
pub mod look;
pub mod markdown;
pub mod parts;
pub mod pictures;
pub mod view;

pub use color::{Color, Point, Rect};
pub use fake_source::{
    ExtensionViewState, MemoryExtensionHost, ModelRequest, UpdateKind, same_line_shape,
    same_view_shape,
};
pub use host::{
    DateFormatter, DeferredModelCall, ExtensionViewSource, MarkdownBlock, MarkdownBlockKind,
    PictureShown, TimerState, ViewEvent,
};
pub use look::{
    ButtonInk, ButtonStyle, DayInk, ExtensionPageLook, PagePalette, SliderLook, SwitchLook,
    TabsLook, TaskBoxInk,
};
pub use parts::{
    ButtonWidth, ClickOrigin, FocusTarget, KeyModifiers, Keystroke, PAGER_STEPS, PART_LINE,
    PART_SUBMIT, PartRecorder, RowPlace, SmallAction, part_named,
};
pub use view::{AriaNode, AriaRole, ExtensionPageController, ViewSnapshot};
