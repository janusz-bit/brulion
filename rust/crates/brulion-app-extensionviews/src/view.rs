//! UI-free view state machine (`ExtensionPageController`) and accessibility/presentation snapshot
//! (`ViewSnapshot`).
//!
//! Ports the interaction, focus, field synchronization, slider commit, tooltip, action dispatch,
//! and accessibility semantics of `ExtensionPageView` (`extensionpageview.h`/`.cpp`,
//! `extensionfields.cpp`, `extensioncharts.cpp`, `extensionparts.cpp`, `extensionpictures.cpp`)
//! without any Qt, Atrament, or GUI runtime dependencies.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use brulion_diagram::{Palette, Scene};
use brulion_extensions::viewtree::{
    CardPart, CheckState, Control, DayState, LineContent, TextSize, format_number, snapped,
};

use crate::charts::{
    ChartCache, ChartLayoutRequest, HeatTipState, chart_aria_description, chart_aria_label,
    chart_from_view, chart_locale, day_aria_label, day_ring_width, heat_columns,
    heat_row_aria_label, month_grid,
};
use crate::color::{Color, Point, Rect};
use crate::fields::{
    FieldState, SlideState, date_presentation, field_words, select_presentation, slider_display,
    stepper_display, stepper_less_label, stepper_more_label, submit_button_label,
};
use crate::host::{
    DateFormatter, DeferredModelCall, ExtensionViewSource, MarkdownBlockKind, PictureShown,
    ViewEvent,
};
use crate::look::{
    ButtonInk, ButtonStyle, DayInk, ExtensionPageLook, SliderLook, SwitchLook, TabsLook,
    button_colors, button_ink, chart_palette, day_ink, progress_fill, slider_look, switch_look,
    tabs_look, tone_color,
};
use crate::markdown::{RenderedLink, RenderedTextCache, markdown_font_size, view_markdown_links};
use crate::parts::{
    ClickOrigin, FocusTarget, Keystroke, PAGER_STEPS, PART_SUBMIT, PartRecorder, SmallAction,
    button_aria_label, button_shortcut_description, check_aria_label, check_menu_description,
    focus_order, header_button_shown_label, header_button_words, is_styled_button, key_caption,
    line_width, menu_button_aria_label, menu_point, progress_share, shortcut_name,
    timer_aria_label, timer_share, timer_stop_label,
};
use crate::pictures::{
    any_picture_loading, picture_aria_description, picture_grid_layout, picture_name,
    picture_waiting_button, spinner_tick_interval_ms,
};

/// Accessibility role emitted in [`ViewSnapshot`] (mirrors `atrament::Role`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AriaRole {
    List,
    ListItem,
    Heading,
    Text,
    CheckBox,
    Switch,
    Link,
    Button,
    TextInput,
    Slider,
    ProgressBar,
    Table,
    Row,
    ColumnHeader,
    Cell,
    Image,
    TabList,
    Tab,
}

/// One node in the UI-free accessibility tree built by [`ExtensionPageController::snapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AriaNode {
    pub role: AriaRole,
    pub name: String,
    pub description: String,
    pub value: String,
    pub level: Option<u8>,
    pub checked: Option<bool>,
    pub selected: bool,
    pub disabled: bool,
    pub focusable: bool,
    pub row: Option<usize>,
    pub control: Option<i32>,
}

impl AriaNode {
    fn new(role: AriaRole, name: impl Into<String>) -> Self {
        Self {
            role,
            name: name.into(),
            description: String::new(),
            value: String::new(),
            level: None,
            checked: None,
            selected: false,
            disabled: false,
            focusable: false,
            row: None,
            control: None,
        }
    }
}

/// Resolved presentation details for inspection by hosts and tests.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewSnapshot {
    pub aria: Vec<AriaNode>,
    pub rows: usize,
    pub cards: Vec<CardPart>,
    pub button_inks: BTreeMap<(usize, i32), ButtonInk>,
    pub tabs_looks: BTreeMap<usize, TabsLook>,
    pub slider_looks: BTreeMap<(usize, usize), SliderLook>,
    pub switch_looks: BTreeMap<(usize, usize), SwitchLook>,
    pub day_inks: BTreeMap<(usize, String), (DayInk, f32)>,
    pub month_week_counts: BTreeMap<usize, usize>,
    pub markdown_links: BTreeMap<usize, Vec<RenderedLink>>,
    pub picture_widths: BTreeMap<usize, (f32, f32)>,
    pub header_buttons: BTreeMap<usize, (String, String, bool)>,
    pub timer_visible: BTreeMap<usize, (bool, f32)>,
    pub progress_fills: BTreeMap<(usize, usize), (Color, f32)>,
    pub chart_heights: BTreeMap<usize, f64>,
}

impl ViewSnapshot {
    /// Finds the first ARIA node with the given role and exact name.
    pub fn find_aria(&self, role: AriaRole, name: &str) -> Option<&AriaNode> {
        self.aria.iter().find(|n| n.role == role && n.name == name)
    }

    /// Finds the first ARIA node with the given role whose name contains `needle`.
    pub fn find_aria_containing(&self, role: AriaRole, needle: &str) -> Option<&AriaNode> {
        self.aria
            .iter()
            .find(|n| n.role == role && n.name.contains(needle))
    }
}

/// Complete UI-free state machine of `ExtensionPageView`.
///
/// The host supplies an [`ExtensionViewSource`], drives pointer/keyboard/field events, calls
/// [`Self::sync_frame`] before drawing, calls [`Self::flush_deferred`] on the next tick, and
/// drains [`Self::take_events`] to open menus/date pickers/links/tooltips or adjust embedded height.
#[derive(Debug)]
pub struct ExtensionPageController {
    look: ExtensionPageLook,
    view_width: f32,
    scale: f32,
    parts: PartRecorder,
    focused: Option<FocusTarget>,
    keyboard_focus: bool,
    fields: BTreeMap<(usize, usize), FieldState>,
    editing: Option<(usize, usize)>,
    slide: Option<SlideState>,
    pointer_held: bool,
    told_height: f32,
    heat_tip: HeatTipState,
    rendered_cache: RenderedTextCache,
    chart_cache: ChartCache,
    chart_palette: Option<Palette>,
    spinner_interval: Option<u32>,
    deferred: VecDeque<DeferredModelCall>,
    events: Vec<ViewEvent>,
}

impl Default for ExtensionPageController {
    fn default() -> Self {
        Self::new()
    }
}

impl ExtensionPageController {
    pub fn new() -> Self {
        Self {
            look: ExtensionPageLook::default(),
            view_width: 0.0,
            scale: 1.0,
            parts: PartRecorder::new(),
            focused: None,
            keyboard_focus: false,
            fields: BTreeMap::new(),
            editing: None,
            slide: None,
            pointer_held: false,
            told_height: -1.0,
            heat_tip: HeatTipState::new(),
            rendered_cache: RenderedTextCache::new(),
            chart_cache: ChartCache::new(),
            chart_palette: None,
            spinner_interval: None,
            deferred: VecDeque::new(),
            events: Vec::new(),
        }
    }

    pub fn look(&self) -> &ExtensionPageLook {
        &self.look
    }

    /// Replaces the look, invalidating cached chart scenes and palette (`ExtensionPageView::setLook`).
    pub fn set_look(&mut self, look: ExtensionPageLook) {
        self.chart_palette = None;
        self.chart_cache.clear();
        self.look = look;
        self.events.push(ViewEvent::RedrawRequested);
    }

    pub fn view_width(&self) -> f32 {
        self.view_width
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn focused(&self) -> Option<FocusTarget> {
        self.focused
    }

    /// Whether the keyboard focus ring should be drawn (`m_keyboardFocus`).
    pub fn keyboard_focus_visible(&self) -> bool {
        self.keyboard_focus && self.focused.is_some()
    }

    pub fn pointer_held(&self) -> bool {
        self.pointer_held
    }

    pub fn active_slide(&self) -> Option<SlideState> {
        self.slide
    }

    pub fn active_heat_tip(&self) -> Option<(usize, usize)> {
        self.heat_tip.active()
    }

    pub fn parts(&self) -> &PartRecorder {
        &self.parts
    }

    pub fn parts_mut(&mut self) -> &mut PartRecorder {
        &mut self.parts
    }

    pub fn part_bounds(&self, row: usize, part: i32) -> Option<Rect> {
        self.parts.bounds(row, part)
    }

    pub fn drawn_rows(&self) -> usize {
        self.parts.drawn_rows()
    }

    pub fn pending_deferred_count(&self) -> usize {
        self.deferred.len()
    }

    /// Drains all emitted [`ViewEvent`]s since the last call.
    pub fn take_events(&mut self) -> Vec<ViewEvent> {
        std::mem::take(&mut self.events)
    }

    /// Requests scrolling `row` into view (`ExtensionPageView::revealRow`).
    pub fn reveal_row(&mut self, row: usize) {
        self.events.push(ViewEvent::RevealRow(row));
        self.events.push(ViewEvent::RedrawRequested);
    }

    /// Reports the embedded view's measured content height (`ExtensionPageView::tellHeight`).
    pub fn tell_height(&mut self, height: f32) {
        if (height - self.told_height).abs() < 0.5 {
            return;
        }
        self.told_height = height;
        self.events.push(ViewEvent::ContentHeightChanged(height));
    }

    /// Returns the themed chart palette, computing and caching it from `self.look` on first use.
    pub fn chart_palette(&mut self) -> &Palette {
        if self.chart_palette.is_none() {
            self.chart_palette = Some(chart_palette(&self.look));
        }
        self.chart_palette
            .as_ref()
            .expect("palette was just initialized")
    }

    /// Synchronizes field state, spinner cadence, and viewport dimensions at the start of a frame
    /// (`ExtensionPageView::render` prologue: `keepFields`, `keepTurning`).
    ///
    /// Passing `source = None` models a deleted/detached model (`theModelGoneMidway`): zero drawn
    /// rows and no pending spinner timer.
    pub fn sync_frame(
        &mut self,
        source: Option<&dyn ExtensionViewSource>,
        view_width: f32,
        scale: f32,
    ) {
        self.parts.clear();
        self.view_width = view_width;
        self.scale = scale;

        let mut focused_field: Option<(usize, usize)> = None;
        if let Some(src) = source {
            for row in 0..src.row_count() {
                if let Some(line) = src.typed_line(row)
                    && let LineContent::Row(r) = &line.content
                {
                    for (i, control) in r.controls.iter().enumerate() {
                        if let Some(words) = field_words(control, &|v| src.format_number(v)) {
                            let editing = self.focused == Some(FocusTarget::new(row, i as i32));
                            let entry = self.fields.entry((row, i)).or_default();
                            entry.sync(&words, editing);
                            if editing {
                                focused_field = Some((row, i));
                            }
                        }
                    }
                }
            }
        }
        if self.editing != focused_field
            && let Some((er, ec)) = self.editing
        {
            self.enter_later(er, ec);
        }
        self.editing = focused_field;

        let loading = source.is_some_and(any_picture_loading);
        let next_interval = spinner_tick_interval_ms(loading, self.look.reduced_motion);
        if next_interval != self.spinner_interval {
            self.spinner_interval = next_interval;
            self.events
                .push(ViewEvent::SpinnerTickInterval(next_interval));
        }
    }

    /// Whether a text field or stepper number input currently holds focus (`typingInField`).
    pub fn typing_in_field(&self) -> bool {
        let Some(target) = self.focused else {
            return false;
        };
        usize::try_from(target.control)
            .ok()
            .is_some_and(|c| self.fields.contains_key(&(target.row, c)))
    }

    /// Current text inside the text input or stepper at `(row, control)` (`fieldText`).
    pub fn field_text(&self, row: usize, control: usize) -> &str {
        self.fields
            .get(&(row, control))
            .map_or("", |f| f.text.as_str())
    }

    /// Replaces the text inside the field at `(row, control)` (`setFieldText`).
    pub fn set_field_text(&mut self, row: usize, control: usize, text: &str) {
        if let Some(field) = self.fields.get_mut(&(row, control)) {
            field.text = text.to_owned();
        }
    }

    /// Appends typed text into the field at `(row, control)` (or sets it if replacing).
    pub fn type_in_field(&mut self, row: usize, control: usize, text: &str, replace: bool) {
        let field = self.fields.entry((row, control)).or_default();
        if replace {
            field.text = text.to_owned();
        } else {
            field.text.push_str(text);
        }
    }

    /// Moves focus explicitly (e.g. from a pointer click on a field or control).
    /// When `from_keyboard` is `false`, hides the keyboard focus ring.
    pub fn set_focus(&mut self, target: Option<FocusTarget>, from_keyboard: bool) {
        let prev_focus = self.focused;
        let prev_kb = self.keyboard_focus;
        self.focused = target;
        self.keyboard_focus = from_keyboard && target.is_some();
        if self.focused != prev_focus {
            self.events.push(ViewEvent::FocusChanged(self.focused));
        }
        if self.focused != prev_focus || self.keyboard_focus != prev_kb {
            self.events.push(ViewEvent::RedrawRequested);
        }
    }

    /// Handles a left pointer press anywhere in the view: hides the keyboard focus ring and holds
    /// slider commits until release (`onMouseDown`).
    pub fn pointer_down(&mut self) {
        self.pointer_held = true;
        if std::mem::replace(&mut self.keyboard_focus, false) {
            self.events.push(ViewEvent::RedrawRequested);
        }
    }

    /// Handles a left pointer release anywhere in the view: commits any active slider drag
    /// (`onMouseUp`).
    pub fn pointer_up(&mut self, source: Option<&dyn ExtensionViewSource>) {
        self.pointer_held = false;
        self.commit_slide(source);
    }

    /// Handles a key press while the view has focus (`ExtensionPageView::keyDown` + per-control
    /// key handlers). Returns `true` when consumed.
    pub fn key_down(
        &mut self,
        keystroke: &Keystroke,
        mut source: Option<&mut dyn ExtensionViewSource>,
    ) -> bool {
        let name = keystroke.to_name();
        if name == "tab" || name == "shift-tab" {
            let Some(src) = source.as_deref() else {
                return false;
            };
            return self.handle_tab(if name == "tab" { 1 } else { -1 }, src);
        }

        if let Some(target) = self.focused
            && let Some(src) = source.as_deref_mut()
            && self.handle_focused_key(target, &name, src)
        {
            return true;
        }

        if self.typing_in_field() {
            return false;
        }
        let Some(src) = source else {
            return false;
        };
        let Some(shortcut) = shortcut_name(keystroke) else {
            return false;
        };
        src.activate_key(&shortcut)
    }

    fn handle_tab(&mut self, direction: isize, source: &dyn ExtensionViewSource) -> bool {
        let order = focus_order(source);
        if order.is_empty() {
            return false;
        }
        let next_index = match self
            .focused
            .and_then(|f| order.iter().position(|&t| t == f))
        {
            Some(i) => i as isize + direction,
            None => {
                if direction > 0 {
                    0
                } else {
                    order.len() as isize - 1
                }
            }
        };
        if next_index < 0 || next_index >= order.len() as isize {
            return false;
        }
        let target = order[next_index as usize];
        self.set_focus(Some(target), true);
        self.reveal_row(target.row);
        true
    }

    fn handle_focused_key(
        &mut self,
        target: FocusTarget,
        key_name: &str,
        source: &mut dyn ExtensionViewSource,
    ) -> bool {
        if let Ok(control_idx) = usize::try_from(target.control)
            && let Some(control) = control_at(source, target.row, control_idx).cloned()
        {
            match control {
                Control::Input(in_ctrl) => {
                    if (!in_ctrl.multiline && key_name == "enter")
                        || (in_ctrl.multiline && key_name == "ctrl-enter")
                    {
                        self.submit_field(target.row, control_idx, Some(&*source));
                        return true;
                    }
                    return false;
                }
                Control::Stepper(_) => {
                    if key_name == "enter" {
                        self.submit_field(target.row, control_idx, Some(&*source));
                        return true;
                    }
                    if key_name == "up" {
                        self.step_field(target.row, control_idx, 1);
                        return true;
                    }
                    if key_name == "down" {
                        self.step_field(target.row, control_idx, -1);
                        return true;
                    }
                    return false;
                }
                Control::Slider(slider) => {
                    if key_name == "right" || key_name == "up" {
                        self.slide_to(target.row, control_idx, slider.value + slider.step, true);
                        return true;
                    }
                    if key_name == "left" || key_name == "down" {
                        self.slide_to(target.row, control_idx, slider.value - slider.step, true);
                        return true;
                    }
                }
                Control::Check(chk)
                    if !chk.menu.is_empty() && (key_name == "menu" || key_name == "shift-f10") =>
                {
                    let pt = menu_point(
                        ClickOrigin::Keyboard,
                        self.parts.bounds(target.row, target.control),
                    );
                    self.ask_menu(target.row, target.control, "", pt, &*source);
                    return true;
                }
                _ => {}
            }
        }
        if !self.typing_in_field() && (key_name == "space" || key_name == "enter") {
            self.activate_focused(target, source);
            return true;
        }
        false
    }

    fn activate_focused(&mut self, target: FocusTarget, source: &mut dyn ExtensionViewSource) {
        if target.control >= PART_SUBMIT {
            let field_idx = (target.control - PART_SUBMIT) as usize;
            self.submit_field(target.row, field_idx, Some(&*source));
            return;
        }
        let Some(line) = source.typed_line(target.row).cloned() else {
            return;
        };
        match line.content {
            LineContent::Pager(_) => {
                self.click_small_button(
                    target.row,
                    target.control,
                    SmallAction::Turn,
                    ClickOrigin::Keyboard,
                    source,
                );
            }
            LineContent::Header(_) => {
                self.click_small_button(
                    target.row,
                    0,
                    SmallAction::Tap,
                    ClickOrigin::Keyboard,
                    source,
                );
            }
            LineContent::Timer(_) => {
                self.click_small_button(
                    target.row,
                    0,
                    SmallAction::StopTimer,
                    ClickOrigin::Keyboard,
                    source,
                );
            }
            LineContent::Pictures(_) => {
                self.click_small_button(
                    target.row,
                    0,
                    SmallAction::Pictures,
                    ClickOrigin::Keyboard,
                    source,
                );
            }
            LineContent::MenuButton(_) => {
                let pt = menu_point(ClickOrigin::Keyboard, self.parts.bounds(target.row, 0));
                self.ask_menu(target.row, -1, "", pt, &*source);
            }
            LineContent::Link(_)
            | LineContent::Button(_)
            | LineContent::Open(_)
            | LineContent::Run(_) => {
                source.activate(target.row);
            }
            LineContent::Row(r) => {
                let Ok(idx) = usize::try_from(target.control) else {
                    return;
                };
                let Some(control) = r.controls.get(idx) else {
                    return;
                };
                match control {
                    Control::MenuButton(_) => {
                        let pt = menu_point(
                            ClickOrigin::Keyboard,
                            self.parts.bounds(target.row, target.control),
                        );
                        self.ask_menu(target.row, target.control, "", pt, &*source);
                    }
                    Control::Select(s) => {
                        if !s.options.is_empty() && !s.action.name.is_empty() {
                            self.click_small_button(
                                target.row,
                                target.control,
                                SmallAction::Menu,
                                ClickOrigin::Keyboard,
                                source,
                            );
                        }
                    }
                    Control::DateField(_) => {
                        self.click_small_button(
                            target.row,
                            target.control,
                            SmallAction::Date,
                            ClickOrigin::Keyboard,
                            source,
                        );
                    }
                    Control::Toggle(t) => {
                        source.activate_control(target.row, idx, if t.on { 0.0 } else { 1.0 });
                    }
                    Control::Check(_)
                    | Control::Link(_)
                    | Control::Button(_)
                    | Control::Open(_)
                    | Control::Run(_) => {
                        source.activate_control(target.row, idx, 0.0);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// Taps a line (`control < 0`) or a row's control (`ExtensionPageView::tap`).
    pub fn tap(
        &mut self,
        row: usize,
        control: i32,
        value: f64,
        source: &mut dyn ExtensionViewSource,
    ) {
        if control < 0 {
            source.activate(row);
        } else {
            source.activate_control(row, control as usize, value);
        }
    }

    /// Dispatches a small button action (`ExtensionPageView::smallTap`).
    pub fn click_small_button(
        &mut self,
        row: usize,
        control: i32,
        action: SmallAction,
        origin: ClickOrigin,
        source: &mut dyn ExtensionViewSource,
    ) {
        match action {
            SmallAction::Tap => self.tap(row, control, 0.0, source),
            SmallAction::Menu => {
                let pt = menu_point(origin, self.parts.bounds(row, control));
                self.ask_menu(row, control, "", pt, &*source);
            }
            SmallAction::Date => {
                if let Ok(idx) = usize::try_from(control) {
                    self.ask_date(row, idx, &*source);
                }
            }
            SmallAction::StopTimer => source.stop_timer(),
            SmallAction::Pictures => {
                source.show_pictures(row);
            }
            SmallAction::Turn => {
                let step = PAGER_STEPS[control.clamp(0, 2) as usize];
                source.turn_page(row, step);
            }
            SmallAction::Submit => {
                if control >= PART_SUBMIT {
                    self.submit_field(row, (control - PART_SUBMIT) as usize, Some(&*source));
                }
            }
            SmallAction::None => {}
        }
    }

    /// Opens a popup menu through the host if the model lists at least one menu item
    /// (`ExtensionPageView::askMenu`).
    pub fn ask_menu(
        &mut self,
        row: usize,
        control: i32,
        date: &str,
        at: Point,
        source: &dyn ExtensionViewSource,
    ) {
        if !source.menu_labels(row, control, date).is_empty() {
            self.events.push(ViewEvent::Menu {
                row,
                control,
                date: date.to_owned(),
                at,
            });
        }
    }

    /// Opens the host's calendar picker for a date control (`ExtensionPageView::askDate`).
    pub fn ask_date(&mut self, row: usize, control: usize, source: &dyn ExtensionViewSource) {
        let date = match control_at(source, row, control) {
            Some(Control::DateField(d)) => d.value.clone(),
            _ => String::new(),
        };
        self.events
            .push(ViewEvent::OpenDatePicker { row, control, date });
    }

    /// Activates a Markdown link (`extensionpageview.cpp:710-715`). Ignores `"task:"` links.
    pub fn click_markdown_link(&mut self, url: &str) {
        if url.starts_with("task:") {
            return;
        }
        self.events.push(ViewEvent::OpenLink {
            url: url.to_owned(),
        });
    }

    /// Activates a month day cell (`extensioncharts.cpp:388-393`).
    pub fn click_day(&mut self, row: usize, date: &str, source: &mut dyn ExtensionViewSource) {
        source.activate_day(row, date);
    }

    /// Opens a month day cell's context menu (`extensioncharts.cpp:398-405`).
    pub fn context_menu_day(
        &mut self,
        row: usize,
        date: &str,
        at: Point,
        source: &dyn ExtensionViewSource,
    ) {
        self.ask_menu(row, -1, date, at, source);
    }

    /// Activates a tab in a `Tabs` line (`extensionparts.cpp:97-100`).
    pub fn click_tab(&mut self, row: usize, index: usize, source: &mut dyn ExtensionViewSource) {
        source.activate_tab(row, index);
    }

    /// Queues submission of a text input or stepper field (`ExtensionPageView::submitField`).
    pub fn submit_field(
        &mut self,
        row: usize,
        control: usize,
        source: Option<&dyn ExtensionViewSource>,
    ) {
        let Some(src) = source else {
            return;
        };
        let Some(ctrl) = control_at(src, row, control) else {
            return;
        };
        if matches!(ctrl, Control::Stepper(_)) {
            self.enter_later(row, control);
            return;
        }
        let Control::Input(input) = ctrl else {
            return;
        };
        let text = self.field_text(row, control).to_owned();
        if text.trim().is_empty() {
            return;
        }
        self.deferred.push_back(DeferredModelCall::SubmitText {
            row,
            control,
            text,
            keep: input.keep,
        });
    }

    fn enter_later(&mut self, row: usize, control: usize) {
        let text = self.field_text(row, control).to_owned();
        self.deferred
            .push_back(DeferredModelCall::EnterValue { row, control, text });
    }

    /// Queues a stepper `−`/`+` (or ↑/↓) step (`ExtensionPageView::step`).
    pub fn step_field(&mut self, row: usize, control: usize, direction: i32) {
        let text = self.field_text(row, control).to_owned();
        self.deferred.push_back(DeferredModelCall::Step {
            row,
            control,
            direction,
            text,
        });
    }

    /// Updates a slider's value during drag or keyboard/accessibility step (`ExtensionPageView::slideTo`).
    ///
    /// When `has_source` is `true`, queues a deferred commit that fires immediately on
    /// [`Self::flush_deferred`] unless a pointer drag is currently held (`pointer_held`).
    pub fn slide_to(&mut self, row: usize, control: usize, value: f64, has_source: bool) {
        self.slide = Some(SlideState {
            row,
            control,
            value,
        });
        self.events.push(ViewEvent::RedrawRequested);
        if has_source {
            self.deferred
                .push_back(DeferredModelCall::CommitSliderIfReleased);
        }
    }

    /// Commits an active slider value snapped onto its step grid if it differs from the control's
    /// current value (`ExtensionPageView::commitSlide`).
    pub fn commit_slide(&mut self, source: Option<&dyn ExtensionViewSource>) {
        let Some(s) = self.slide.take() else {
            return;
        };
        let Some(src) = source else {
            return;
        };
        let Some(Control::Slider(slider)) = control_at(src, s.row, s.control) else {
            return;
        };
        let value = snapped(slider, s.value);
        if value != slider.value {
            self.deferred.push_back(DeferredModelCall::ActivateSlider {
                row: s.row,
                control: s.control,
                value,
            });
        }
    }

    /// Executes all queued zero-delay [`DeferredModelCall`]s against `source`.
    pub fn flush_deferred(&mut self, source: &mut dyn ExtensionViewSource) {
        while let Some(call) = self.deferred.pop_front() {
            match call {
                DeferredModelCall::SubmitText {
                    row,
                    control,
                    text,
                    keep,
                } => {
                    if source.submit_text(row, control, &text) && !keep {
                        self.set_field_text(row, control, "");
                    }
                }
                DeferredModelCall::EnterValue { row, control, text } => {
                    source.enter_value(row, control, &text);
                }
                DeferredModelCall::Step {
                    row,
                    control,
                    direction,
                    text,
                } => {
                    source.enter_value(row, control, &text);
                    let next = source.stepped(row, control, direction);
                    source.activate_control(row, control, next);
                    let formatted = source.format_number(next);
                    self.set_field_text(row, control, &formatted);
                }
                DeferredModelCall::CommitSliderIfReleased => {
                    if !self.pointer_held {
                        self.commit_slide(Some(&*source));
                    }
                }
                DeferredModelCall::ActivateSlider {
                    row,
                    control,
                    value,
                } => {
                    source.activate_control(row, control, value);
                }
            }
        }
    }

    /// Updates heat-map hover state (`ExtensionPageView::hoverHeat`).
    pub fn hover_heat(
        &mut self,
        row: usize,
        column: usize,
        on: bool,
        source: Option<&dyn ExtensionViewSource>,
    ) {
        if let Some(tip) = self.heat_tip.hover(row, column, on) {
            self.emit_heat_tip(tip, source);
        }
    }

    /// Toggles heat-map tapped tooltip lock (`ExtensionPageView::tapHeat`).
    pub fn tap_heat(
        &mut self,
        row: usize,
        column: usize,
        source: Option<&dyn ExtensionViewSource>,
    ) {
        if let Some(tip) = self.heat_tip.tap(row, column) {
            self.emit_heat_tip(tip, source);
        }
    }

    fn emit_heat_tip(
        &mut self,
        tip: Option<(usize, usize)>,
        source: Option<&dyn ExtensionViewSource>,
    ) {
        self.events.push(ViewEvent::RedrawRequested);
        let Some((row, col)) = tip else {
            self.events.push(ViewEvent::Tooltip {
                text: String::new(),
                bounds: None,
            });
            return;
        };
        let heat = source
            .and_then(|s| s.typed_line(row))
            .and_then(|l| match &l.content {
                LineContent::HeatmapRow(h) => Some(h),
                _ => None,
            });
        let bounds = heat.and_then(|_| self.parts.bounds(row, col as i32));
        if let (Some(h), Some(rect)) = (heat, bounds)
            && let Some(cell) = h.cells.get(col)
        {
            self.events.push(ViewEvent::Tooltip {
                text: cell.text.clone(),
                bounds: Some(rect),
            });
            return;
        }
        self.events.push(ViewEvent::Tooltip {
            text: String::new(),
            bounds: None,
        });
    }

    /// Layouts and caches a chart scene for `row` using `self.look` and `self.view_width`.
    pub fn layout_chart_row(
        &mut self,
        row: usize,
        in_card: bool,
        source: &dyn ExtensionViewSource,
    ) -> Option<Arc<Scene>> {
        let line = source.typed_line(row)?;
        let LineContent::Chart(chart) = &line.content else {
            return None;
        };
        let lw = line_width(self.view_width, &self.look, in_card);
        let locale = chart_locale(&|v| source.format_number(v));
        let req = ChartLayoutRequest {
            width: lw,
            line_width: lw,
            font_size: self.look.small_size,
            locale,
            metrics: None,
        };
        Some(self.chart_cache.scene_for(row, chart, req))
    }

    /// Builds a complete UI-free accessibility and style snapshot of the current view state.
    pub fn snapshot(
        &mut self,
        source: Option<&dyn ExtensionViewSource>,
        date_formatter: Option<&dyn DateFormatter>,
    ) -> ViewSnapshot {
        let mut snap = ViewSnapshot {
            aria: Vec::new(),
            rows: 0,
            cards: Vec::new(),
            button_inks: BTreeMap::new(),
            tabs_looks: BTreeMap::new(),
            slider_looks: BTreeMap::new(),
            switch_looks: BTreeMap::new(),
            day_inks: BTreeMap::new(),
            month_week_counts: BTreeMap::new(),
            markdown_links: BTreeMap::new(),
            picture_widths: BTreeMap::new(),
            header_buttons: BTreeMap::new(),
            timer_visible: BTreeMap::new(),
            progress_fills: BTreeMap::new(),
            chart_heights: BTreeMap::new(),
        };
        snap.aria
            .push(AriaNode::new(AriaRole::List, &self.look.label));

        let Some(src) = source else {
            return snap;
        };
        snap.rows = src.row_count();
        let fmt_date_fn = date_formatter.map(|df| {
            let f: Box<dyn Fn(&str) -> String + '_> = Box::new(move |s| df.format_short(s));
            f
        });
        let fmt_date_ref: Option<&dyn Fn(&str) -> String> = fmt_date_fn.as_deref();

        for row in 0..src.row_count() {
            let Some(line) = src.typed_line(row) else {
                continue;
            };
            snap.cards.push(line.card);
            let in_card = line.card != CardPart::None;
            self.snapshot_line(row, in_card, &line.content, src, fmt_date_ref, &mut snap);
        }
        snap
    }

    fn snapshot_line(
        &mut self,
        row: usize,
        in_card: bool,
        content: &LineContent,
        source: &dyn ExtensionViewSource,
        format_date: Option<&dyn Fn(&str) -> String>,
        snap: &mut ViewSnapshot,
    ) {
        match content {
            LineContent::Heading(h) => {
                let mut n = AriaNode::new(AriaRole::Heading, &h.text);
                n.level = Some(2);
                n.row = Some(row);
                snap.aria.push(n);
            }
            LineContent::Text(t) => {
                let _ = tone_color(&self.look, t.tone, t.muted);
                let mut n = AriaNode::new(AriaRole::ListItem, &t.text);
                n.row = Some(row);
                snap.aria.push(n);
            }
            LineContent::Empty(e) => {
                let mut n = AriaNode::new(AriaRole::Heading, &e.title);
                n.level = Some(2);
                n.row = Some(row);
                snap.aria.push(n);
                if !e.text.is_empty() {
                    let mut desc = AriaNode::new(AriaRole::Text, &e.text);
                    desc.row = Some(row);
                    snap.aria.push(desc);
                }
            }
            LineContent::Markdown(m) => {
                let _ = markdown_font_size(m.size, &self.look);
                let mut links_out = Vec::new();
                if let Some(blocks) = source.markdown_at(row) {
                    for b in blocks {
                        match b.kind {
                            MarkdownBlockKind::Rule => {}
                            MarkdownBlockKind::Preformatted => {
                                let mut n = AriaNode::new(AriaRole::Text, &b.html);
                                n.row = Some(row);
                                snap.aria.push(n);
                            }
                            MarkdownBlockKind::Words => {
                                let rt = self.rendered_cache.get_or_parse(&b.html);
                                let text = rt.text.clone();
                                let links = view_markdown_links(rt);
                                let mut t = AriaNode::new(AriaRole::Text, &text);
                                t.row = Some(row);
                                snap.aria.push(t);
                                for link in links {
                                    let slice = text.get(link.from..link.to).unwrap_or("");
                                    let mut ln = AriaNode::new(AriaRole::Link, slice);
                                    ln.row = Some(row);
                                    ln.focusable = true;
                                    snap.aria.push(ln);
                                    links_out.push(link);
                                }
                            }
                        }
                    }
                }
                snap.markdown_links.insert(row, links_out);
            }
            LineContent::Stats(s) => {
                for stat in &s.items {
                    let mut n =
                        AriaNode::new(AriaRole::Text, format!("{}: {}", stat.label, stat.value));
                    n.row = Some(row);
                    snap.aria.push(n);
                }
            }
            LineContent::Divider(_) => {}
            LineContent::Link(l) => {
                let label = if l.label.is_empty() {
                    &l.target.page
                } else {
                    &l.label
                };
                let mut n = AriaNode::new(AriaRole::Link, label);
                n.row = Some(row);
                n.control = Some(0);
                n.focusable = true;
                snap.aria.push(n);
            }
            LineContent::Button(b) => {
                let ink = button_ink(&self.look, &b.look);
                snap.button_inks.insert((row, 0), ink);
                let caption = key_caption(&b.look.key, self.look.touch);
                let mut n =
                    AriaNode::new(AriaRole::Button, button_aria_label(&b.label, &b.look.hint));
                n.description = button_shortcut_description(&caption);
                n.row = Some(row);
                n.control = Some(0);
                n.focusable = true;
                snap.aria.push(n);
            }
            LineContent::Open(o) => {
                if o.styled {
                    let ink = button_ink(&self.look, &o.look);
                    snap.button_inks.insert((row, 0), ink);
                    let caption = key_caption(&o.look.key, self.look.touch);
                    let mut n =
                        AriaNode::new(AriaRole::Button, button_aria_label(&o.label, &o.look.hint));
                    n.description = button_shortcut_description(&caption);
                    n.row = Some(row);
                    n.control = Some(0);
                    n.focusable = true;
                    snap.aria.push(n);
                } else {
                    let mut n = AriaNode::new(AriaRole::Link, &o.label);
                    n.row = Some(row);
                    n.control = Some(0);
                    n.focusable = true;
                    snap.aria.push(n);
                }
            }
            LineContent::Run(r) => {
                let _ = button_colors(&self.look, ButtonStyle::Primary);
                let mut n = AriaNode::new(AriaRole::Button, &r.label);
                n.row = Some(row);
                n.control = Some(0);
                n.focusable = true;
                snap.aria.push(n);
            }
            LineContent::MenuButton(m) => {
                let mut n = AriaNode::new(AriaRole::Button, menu_button_aria_label(&m.label));
                n.row = Some(row);
                n.control = Some(0);
                n.focusable = true;
                snap.aria.push(n);
            }
            LineContent::Row(r) => {
                for (i, control) in r.controls.iter().enumerate() {
                    self.snapshot_control(row, i, control, source, format_date, snap);
                }
            }
            LineContent::TableHead(h) => {
                let mut row_node = AriaNode::new(AriaRole::Row, "");
                row_node.row = Some(row);
                snap.aria.push(row_node);
                for cell in &h.cells {
                    let mut n = AriaNode::new(AriaRole::ColumnHeader, cell);
                    n.row = Some(row);
                    snap.aria.push(n);
                }
            }
            LineContent::TableRow(r) => {
                let mut row_node = AriaNode::new(AriaRole::Row, "");
                row_node.row = Some(row);
                snap.aria.push(row_node);
                for cell in &r.cells {
                    let mut n = AriaNode::new(AriaRole::Cell, cell);
                    n.row = Some(row);
                    snap.aria.push(n);
                }
            }
            LineContent::Chart(c) => {
                let (spec, data) = chart_from_view(c);
                let locale = chart_locale(&|v| source.format_number(v));
                let mut n = AriaNode::new(AriaRole::Image, chart_aria_label(&spec));
                n.description = chart_aria_description(&spec, &data, locale);
                n.row = Some(row);
                snap.aria.push(n);
                let lw = line_width(self.view_width, &self.look, in_card);
                let scene = self.chart_cache.scene_for(
                    row,
                    c,
                    ChartLayoutRequest {
                        width: lw,
                        line_width: lw,
                        font_size: self.look.small_size,
                        locale,
                        metrics: None,
                    },
                );
                snap.chart_heights.insert(row, scene.size.height);
            }
            LineContent::HeatmapHead(h) => {
                let _ = heat_columns(
                    line_width(self.view_width, &self.look, in_card),
                    h.columns.len(),
                    h.notes,
                    self.look.touch,
                );
                let mut n = AriaNode::new(AriaRole::Text, &h.label);
                n.row = Some(row);
                snap.aria.push(n);
            }
            LineContent::HeatmapRow(r) => {
                let mut row_node = AriaNode::new(AriaRole::Row, heat_row_aria_label(r));
                row_node.row = Some(row);
                snap.aria.push(row_node);
                for (col, cell) in r.cells.iter().enumerate() {
                    let mut cn = AriaNode::new(AriaRole::Cell, &cell.text);
                    cn.row = Some(row);
                    cn.control = Some(col as i32);
                    snap.aria.push(cn);
                }
            }
            LineContent::Month(m) => {
                let grid = month_grid(m, &self.look);
                snap.month_week_counts.insert(row, grid.weeks.len());
                let mut table = AriaNode::new(AriaRole::Table, &grid.aria_label);
                table.row = Some(row);
                snap.aria.push(table);
                for week in &grid.weeks {
                    let mut wnode = AriaNode::new(AriaRole::Row, "");
                    wnode.row = Some(row);
                    snap.aria.push(wnode);
                    for slot in week.iter().flatten() {
                        let day = &m.days[*slot];
                        let today = day.date == self.look.today;
                        let ink = day_ink(&self.look, day.state, today);
                        let ring = day_ring_width(day.state, today);
                        snap.day_inks.insert((row, day.date.clone()), (ink, ring));
                        let role = if day.action.is_some() {
                            AriaRole::Button
                        } else {
                            AriaRole::Cell
                        };
                        let mut dn = AriaNode::new(role, day_aria_label(day));
                        dn.row = Some(row);
                        snap.aria.push(dn);
                    }
                }
            }
            LineContent::Pictures(p) => {
                let lw = line_width(self.view_width, &self.look, in_card);
                let grid = picture_grid_layout(lw, p.items.len(), self.look.touch);
                snap.picture_widths.insert(row, (grid.width, grid.height));
                let shown = source.pictures_shown_at(row);
                let empty_shown = PictureShown::default();
                for (i, pic) in p.items.iter().enumerate() {
                    let s = shown.and_then(|list| list.get(i)).unwrap_or(&empty_shown);
                    let mut img = AriaNode::new(AriaRole::Image, picture_name(pic));
                    img.description = picture_aria_description(pic, s);
                    img.row = Some(row);
                    snap.aria.push(img);
                }
                if let Some(btn) = picture_waiting_button(source.pictures_waiting_at(row)) {
                    let mut b = AriaNode::new(AriaRole::Button, btn.label);
                    b.row = Some(row);
                    b.control = Some(0);
                    b.focusable = true;
                    snap.aria.push(b);
                }
            }
            LineContent::Header(h) => {
                let mut heading = AriaNode::new(AriaRole::Heading, &h.title);
                heading.level = Some(1);
                heading.row = Some(row);
                snap.aria.push(heading);
                if let Some(btn_ctrl) = &h.button {
                    let (label, icon) = header_button_words(btn_ctrl);
                    let shown = header_button_shown_label(&label, &icon, self.look.touch);
                    let icon_only = shown.is_empty() && !icon.is_empty();
                    snap.header_buttons.insert(row, (shown, icon, icon_only));
                    let mut b = AriaNode::new(AriaRole::Button, label);
                    b.row = Some(row);
                    b.control = Some(0);
                    b.focusable = true;
                    snap.aria.push(b);
                }
            }
            LineContent::Tabs(t) => {
                snap.tabs_looks.insert(row, tabs_look(&self.look));
                let selected = source.selected_tab(row);
                let mut list = AriaNode::new(AriaRole::TabList, &t.label);
                list.row = Some(row);
                list.control = Some(0);
                list.focusable = true;
                snap.aria.push(list);
                for (i, tab) in t.items.iter().enumerate() {
                    let mut tn = AriaNode::new(AriaRole::Tab, &tab.label);
                    tn.selected = selected == Some(i);
                    tn.row = Some(row);
                    snap.aria.push(tn);
                }
            }
            LineContent::Timer(t) => {
                let timer = source.timer();
                if timer.remaining <= 0 {
                    snap.timer_visible.insert(row, (false, 0.0));
                } else {
                    let share = timer_share(timer.remaining, timer.total);
                    snap.timer_visible.insert(row, (true, share));
                    let mut banner =
                        AriaNode::new(AriaRole::Text, timer_aria_label(&timer.label, &timer.text));
                    banner.row = Some(row);
                    snap.aria.push(banner);
                    let mut stop = AriaNode::new(AriaRole::Button, timer_stop_label(&t.stop));
                    stop.row = Some(row);
                    stop.control = Some(0);
                    stop.focusable = true;
                    snap.aria.push(stop);
                }
            }
            LineContent::Pager(p) => {
                let mut title = AriaNode::new(AriaRole::Heading, &p.title);
                title.level = Some(2);
                title.row = Some(row);
                snap.aria.push(title);
                for (control, step) in [&p.previous, &p.next, &p.reset].iter().enumerate() {
                    if let Some(s) = step {
                        let mut btn = AriaNode::new(AriaRole::Button, &s.label);
                        btn.row = Some(row);
                        btn.control = Some(control as i32);
                        btn.focusable = true;
                        snap.aria.push(btn);
                    }
                }
            }
        }
    }

    fn snapshot_control(
        &self,
        row: usize,
        index: usize,
        control: &Control,
        source: &dyn ExtensionViewSource,
        format_date: Option<&dyn Fn(&str) -> String>,
        snap: &mut ViewSnapshot,
    ) {
        let fmt_num = |v: f64| source.format_number(v);
        match control {
            Control::Check(c) => {
                let mut n = AriaNode::new(AriaRole::CheckBox, check_aria_label(c));
                n.checked = Some(c.state == CheckState::Done);
                if !c.menu.is_empty() {
                    n.description = check_menu_description();
                }
                n.row = Some(row);
                n.control = Some(index as i32);
                n.focusable = true;
                snap.aria.push(n);
            }
            Control::Text(t) => {
                let mut n = AriaNode::new(AriaRole::Text, &t.text);
                n.row = Some(row);
                n.control = Some(index as i32);
                snap.aria.push(n);
            }
            Control::Link(l) => {
                let label = if l.label.is_empty() {
                    &l.target.page
                } else {
                    &l.label
                };
                let mut n = AriaNode::new(AriaRole::Link, label);
                n.row = Some(row);
                n.control = Some(index as i32);
                n.focusable = true;
                snap.aria.push(n);
            }
            Control::Button(b) => {
                let styled = is_styled_button(&b.look);
                if styled {
                    let ink = button_ink(&self.look, &b.look);
                    snap.button_inks.insert((row, index as i32), ink);
                    let caption = key_caption(&b.look.key, self.look.touch);
                    let mut n =
                        AriaNode::new(AriaRole::Button, button_aria_label(&b.label, &b.look.hint));
                    n.description = button_shortcut_description(&caption);
                    n.row = Some(row);
                    n.control = Some(index as i32);
                    n.focusable = true;
                    snap.aria.push(n);
                } else {
                    let mut n = AriaNode::new(AriaRole::Button, &b.label);
                    n.row = Some(row);
                    n.control = Some(index as i32);
                    n.focusable = true;
                    snap.aria.push(n);
                }
            }
            Control::Open(o) => {
                if o.styled {
                    let ink = button_ink(&self.look, &o.look);
                    snap.button_inks.insert((row, index as i32), ink);
                    let caption = key_caption(&o.look.key, self.look.touch);
                    let mut n =
                        AriaNode::new(AriaRole::Button, button_aria_label(&o.label, &o.look.hint));
                    n.description = button_shortcut_description(&caption);
                    n.row = Some(row);
                    n.control = Some(index as i32);
                    n.focusable = true;
                    snap.aria.push(n);
                } else {
                    let mut n = AriaNode::new(AriaRole::Link, &o.label);
                    n.row = Some(row);
                    n.control = Some(index as i32);
                    n.focusable = true;
                    snap.aria.push(n);
                }
            }
            Control::Run(r) => {
                let mut n = AriaNode::new(AriaRole::Button, &r.label);
                n.row = Some(row);
                n.control = Some(index as i32);
                n.focusable = true;
                snap.aria.push(n);
            }
            Control::MenuButton(m) => {
                let mut n = AriaNode::new(AriaRole::Button, menu_button_aria_label(&m.label));
                n.row = Some(row);
                n.control = Some(index as i32);
                n.focusable = true;
                snap.aria.push(n);
            }
            Control::Progress(p) => {
                let fill = progress_fill(&self.look, p.tone);
                let share = progress_share(p.value, p.max);
                snap.progress_fills.insert((row, index), (fill, share));
                let mut n = AriaNode::new(AriaRole::ProgressBar, &p.label);
                n.value = format_number(p.value, false);
                n.row = Some(row);
                n.control = Some(index as i32);
                snap.aria.push(n);
            }
            Control::Input(in_ctrl) => {
                let label = if in_ctrl.label.is_empty() {
                    &in_ctrl.placeholder
                } else {
                    &in_ctrl.label
                };
                let mut field = AriaNode::new(AriaRole::TextInput, label);
                field.value = self.field_text(row, index).to_owned();
                field.row = Some(row);
                field.control = Some(index as i32);
                field.focusable = true;
                snap.aria.push(field);

                let mut btn = AriaNode::new(AriaRole::Button, submit_button_label(&in_ctrl.submit));
                btn.row = Some(row);
                btn.control = Some(index as i32 + PART_SUBMIT);
                btn.focusable = true;
                snap.aria.push(btn);
            }
            Control::Stepper(s) => {
                let display = stepper_display(s.value, &s.unit, &fmt_num);
                let mut less = AriaNode::new(AriaRole::Button, stepper_less_label(&display));
                less.row = Some(row);
                snap.aria.push(less);

                let label = field_words(control, &fmt_num)
                    .map(|w| w.label)
                    .unwrap_or_default();
                let mut input = AriaNode::new(AriaRole::TextInput, label);
                input.value = self.field_text(row, index).to_owned();
                input.row = Some(row);
                input.control = Some(index as i32);
                input.focusable = true;
                snap.aria.push(input);

                let mut more = AriaNode::new(AriaRole::Button, stepper_more_label(&display));
                more.row = Some(row);
                snap.aria.push(more);
            }
            Control::Select(s) => {
                let pres = select_presentation(s);
                let mut n = AriaNode::new(AriaRole::Button, pres.aria_label);
                n.disabled = !pres.enabled;
                n.focusable = pres.enabled;
                n.row = Some(row);
                n.control = Some(index as i32);
                snap.aria.push(n);
            }
            Control::DateField(d) => {
                let pres = date_presentation(d, format_date);
                let mut n = AriaNode::new(AriaRole::Button, pres.aria_label);
                n.row = Some(row);
                n.control = Some(index as i32);
                n.focusable = true;
                snap.aria.push(n);
            }
            Control::Toggle(t) => {
                snap.switch_looks
                    .insert((row, index), switch_look(&self.look, t.on));
                let mut n = AriaNode::new(AriaRole::Switch, &t.label);
                n.checked = Some(t.on);
                n.row = Some(row);
                n.control = Some(index as i32);
                n.focusable = true;
                snap.aria.push(n);
            }
            Control::Slider(s) => {
                snap.slider_looks
                    .insert((row, index), slider_look(&self.look));
                let active = match self.slide {
                    Some(sl) if sl.row == row && sl.control == index => sl.value,
                    _ => s.value,
                };
                let mut n = AriaNode::new(AriaRole::Slider, &s.label);
                n.value = slider_display(s, active, &fmt_num);
                n.row = Some(row);
                n.control = Some(index as i32);
                n.focusable = true;
                snap.aria.push(n);
            }
        }
    }
}

fn control_at<'a>(
    source: &'a dyn ExtensionViewSource,
    row: usize,
    control: usize,
) -> Option<&'a Control> {
    let line = source.typed_line(row)?;
    match &line.content {
        LineContent::Row(r) => r.controls.get(control),
        _ => None,
    }
}

/// Checks whether a day state renders with strikethrough (`DayState::Skipped`).
pub const fn day_is_struck(state: DayState) -> bool {
    matches!(state, DayState::Skipped)
}

/// Checks whether a Markdown line uses centred alignment.
pub const fn markdown_is_centered(size: TextSize, center: bool) -> (TextSize, bool) {
    (size, center)
}
