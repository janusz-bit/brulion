//! What the shell reads of the view a route pane shows (`src/app/shell/viewtraits.h/.cpp`,
//! docs/UI.md "Navigation": the view contract).
//!
//! In C++/QML, `ViewTraits` introspects an arbitrary `QObject*` through `QMetaObject`. Here the
//! view is behind the narrow [`ViewObject`] trait so the contract works identically under Qt and
//! Tauri v2 with zero Qt dependencies (R7). Signals become [`ViewTraitsEvent`]s taken with
//! [`ViewTraits::take_events`].

use std::cell::RefCell;
use std::fmt;
use std::rc::Weak;

use crate::navigation::Route;

/// Opaque handle to a view-supplied UI component (`sidePanel` or `topBar`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ComponentId(pub u64);

/// Dynamically-typed property value returned by [`ViewObject::read_property`].
///
/// Mirrors `ViewTraits`'s strict type checking: a string trait reads non-`String` values as `""`,
/// a boolean trait reads only `Bool(true)` as `true`, and a component trait reads only
/// `Component(id)` as `Some(id)`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ViewProperty {
    #[default]
    None,
    String(String),
    Bool(bool),
    Component(ComponentId),
    /// Any value of another type (e.g. an integer for `title`, or `"true"` for `editing`).
    Other,
}

/// Optional properties and lifecycle methods of a route view.
pub trait ViewObject {
    /// Read one optional property by its contract name (`"title"`, `"editing"`, `"sidePanel"`, …).
    fn read_property(&self, name: &str) -> ViewProperty;

    /// The view's `viewState()` (`None` when the view does not implement it or returns no map).
    fn view_state(&self) -> Option<Route> {
        None
    }

    /// Hand a saved view state to the view (`restoreViewState(state)`). Returns `true` if the
    /// view implements it.
    fn restore_view_state(&mut self, _state: &Route) -> bool {
        false
    }

    /// End active editing in the view (`endEditing()`).
    fn end_editing(&mut self) {}

    /// Take the view's own back step (`stepBack()`, e.g. zooming out of a zoomed block).
    fn step_back(&mut self) {}

    /// Give keyboard focus to the view's primary item (`takeFocus()`).
    fn take_focus(&mut self) {}
}

/// Events emitted by [`ViewTraits`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewTraitsEvent {
    ViewChanged,
    TraitsChanged,
}

const FLAG_EDITING: u32 = 1 << 0;
const FLAG_TOOLBAR_DOCKED: u32 = 1 << 1;
const FLAG_REPLACES_BOTTOM_NAV: u32 = 1 << 2;
const FLAG_PICTURE_ROUTE: u32 = 1 << 3;
const FLAG_PICTURE_AS_TEXT: u32 = 1 << 4;
const FLAG_PDF_ROUTE: u32 = 1 << 5;
const FLAG_FILE_ROUTE: u32 = 1 << 6;
const FLAG_SOURCE_MODE: u32 = 1 << 7;
const FLAG_EDGE_SWIPE: u32 = 1 << 8;
const FLAG_CAN_STEP_BACK: u32 = 1 << 9;

const BOOL_TRAITS: &[(&str, u32)] = &[
    ("editing", FLAG_EDITING),
    ("toolbarDocked", FLAG_TOOLBAR_DOCKED),
    ("replacesBottomNav", FLAG_REPLACES_BOTTOM_NAV),
    ("pictureRoute", FLAG_PICTURE_ROUTE),
    ("pictureAsText", FLAG_PICTURE_AS_TEXT),
    ("pdfRoute", FLAG_PDF_ROUTE),
    ("fileRoute", FLAG_FILE_ROUTE),
    ("sourceMode", FLAG_SOURCE_MODE),
    ("edgeSwipe", FLAG_EDGE_SWIPE),
    ("canStepBack", FLAG_CAN_STEP_BACK),
];

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct TraitValues {
    title: String,
    side_panel: Option<ComponentId>,
    top_bar: Option<ComponentId>,
    note_mode: String,
    status_text: String,
    status_position: String,
    status_vim: String,
    flags: u32,
}

type ViewRef = Weak<RefCell<dyn ViewObject>>;

/// Typed snapshot and lifecycle bridge for the currently shown route view.
#[derive(Default)]
pub struct ViewTraits {
    view: Option<ViewRef>,
    values: TraitValues,
    pending: Route,
    events: Vec<ViewTraitsEvent>,
}

impl fmt::Debug for ViewTraits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ViewTraits")
            .field("has_view", &self.has_view())
            .field("values", &self.values)
            .field("has_pending", &!self.pending.is_empty())
            .finish()
    }
}

impl ViewTraits {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn take_events(&mut self) -> Vec<ViewTraitsEvent> {
        std::mem::take(&mut self.events)
    }

    /// True while a live view is attached.
    pub fn has_view(&self) -> bool {
        self.view.as_ref().is_some_and(|w| w.strong_count() > 0)
    }

    /// Attach `view` (`None` to detach). Refreshes traits and emits
    /// [`ViewTraitsEvent::TraitsChanged`] (if values changed) followed by
    /// [`ViewTraitsEvent::ViewChanged`].
    pub fn set_view(&mut self, view: Option<ViewRef>) {
        let same = match (&self.view, &view) {
            (None, None) => true,
            (Some(a), Some(b)) => Weak::ptr_eq(a, b),
            _ => false,
        };
        if same {
            return;
        }
        self.view = view;
        self.refresh();
        self.events.push(ViewTraitsEvent::ViewChanged);
    }

    /// Notify that the attached view was destroyed. Clears the handle, resets traits, and emits
    /// [`ViewTraitsEvent::ViewChanged`].
    pub fn on_view_destroyed(&mut self) {
        if self.view.is_none() {
            return;
        }
        self.view = None;
        self.refresh();
        self.events.push(ViewTraitsEvent::ViewChanged);
    }

    /// Re-read all traits from the attached view; emits [`ViewTraitsEvent::TraitsChanged`] when
    /// any value changed.
    pub fn refresh(&mut self) {
        let next = match self.view.as_ref().and_then(Weak::upgrade) {
            None => TraitValues::default(),
            Some(view_rc) => {
                let view = view_rc.borrow();
                let text = |name: &str| match view.read_property(name) {
                    ViewProperty::String(s) => s,
                    _ => String::new(),
                };
                let component = |name: &str| match view.read_property(name) {
                    ViewProperty::Component(id) => Some(id),
                    _ => None,
                };
                let mut flags = 0_u32;
                for &(name, bit) in BOOL_TRAITS {
                    if matches!(view.read_property(name), ViewProperty::Bool(true)) {
                        flags |= bit;
                    }
                }
                TraitValues {
                    title: text("title"),
                    side_panel: component("sidePanel"),
                    top_bar: component("topBar"),
                    note_mode: text("noteMode"),
                    status_text: text("statusText"),
                    status_position: text("statusPosition"),
                    status_vim: text("statusVim"),
                    flags,
                }
            }
        };
        if next != self.values {
            self.values = next;
            self.events.push(ViewTraitsEvent::TraitsChanged);
        }
    }

    pub fn title(&self) -> &str {
        &self.values.title
    }

    pub fn side_panel(&self) -> Option<ComponentId> {
        self.values.side_panel
    }

    pub fn top_bar(&self) -> Option<ComponentId> {
        self.values.top_bar
    }

    pub fn note_mode(&self) -> &str {
        &self.values.note_mode
    }

    pub fn status_text(&self) -> &str {
        &self.values.status_text
    }

    pub fn status_position(&self) -> &str {
        &self.values.status_position
    }

    pub fn status_vim(&self) -> &str {
        &self.values.status_vim
    }

    pub fn editing(&self) -> bool {
        self.values.flags & FLAG_EDITING != 0
    }

    pub fn toolbar_docked(&self) -> bool {
        self.values.flags & FLAG_TOOLBAR_DOCKED != 0
    }

    pub fn replaces_bottom_nav(&self) -> bool {
        self.values.flags & FLAG_REPLACES_BOTTOM_NAV != 0
    }

    pub fn picture_route(&self) -> bool {
        self.values.flags & FLAG_PICTURE_ROUTE != 0
    }

    pub fn picture_as_text(&self) -> bool {
        self.values.flags & FLAG_PICTURE_AS_TEXT != 0
    }

    pub fn pdf_route(&self) -> bool {
        self.values.flags & FLAG_PDF_ROUTE != 0
    }

    pub fn file_route(&self) -> bool {
        self.values.flags & FLAG_FILE_ROUTE != 0
    }

    pub fn source_mode(&self) -> bool {
        self.values.flags & FLAG_SOURCE_MODE != 0
    }

    pub fn edge_swipe(&self) -> bool {
        self.values.flags & FLAG_EDGE_SWIPE != 0
    }

    pub fn can_step_back(&self) -> bool {
        self.values.flags & FLAG_CAN_STEP_BACK != 0
    }

    /// Read the attached view's `viewState()` (empty map when unset or unsupported).
    pub fn view_state(&self) -> Route {
        self.view
            .as_ref()
            .and_then(Weak::upgrade)
            .and_then(|v| v.borrow().view_state())
            .unwrap_or_default()
    }

    /// Keep `state` for the view (empty clears pending) and hand it over immediately if a view is
    /// attached; a view attached later receives it on [`Self::apply_pending_state`]. A view
    /// without `restoreViewState()` drops it.
    pub fn restore_view_state(&mut self, state: Route) {
        self.pending = state;
        self.apply_pending_state();
    }

    /// Hand any pending state from [`Self::restore_view_state`] to the attached view.
    pub fn apply_pending_state(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let Some(view_rc) = self.view.as_ref().and_then(Weak::upgrade) else {
            return;
        };
        // Taken first so a state set during the call is kept.
        let state = std::mem::take(&mut self.pending);
        let _ = view_rc.borrow_mut().restore_view_state(&state);
    }

    /// Call `endEditing()` on the attached view, if any.
    pub fn end_editing(&mut self) {
        if let Some(view_rc) = self.view.as_ref().and_then(Weak::upgrade) {
            view_rc.borrow_mut().end_editing();
        }
    }

    /// Call `stepBack()` on the attached view, if any, and refresh traits afterwards.
    pub fn step_back(&mut self) {
        if let Some(view_rc) = self.view.as_ref().and_then(Weak::upgrade) {
            view_rc.borrow_mut().step_back();
            self.refresh();
        }
    }

    /// Call `takeFocus()` on the attached view, if any.
    pub fn take_focus(&mut self) {
        if let Some(view_rc) = self.view.as_ref().and_then(Weak::upgrade) {
            view_rc.borrow_mut().take_focus();
        }
    }
}
