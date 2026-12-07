//! Part addressing, bounds recording, focus traversal, keyboard shortcuts, layout measurements,
//! and accessibility labels for extension view lines and controls.
//!
//! Ports the UI-free logic of `extensionpageview.cpp` and `extensionparts.cpp`.

use brulion_extensions::viewtree::{ButtonLook, Check, CheckState, Control, LineContent, Tone};
use brulion_tr::tr;

use crate::color::{Point, Rect};
use crate::host::ExtensionViewSource;
use crate::look::ExtensionPageLook;

/// Part id representing the whole line (`ExtensionPageView::kLine`).
pub const PART_LINE: i32 = -1;
/// Offset added to a text field's control index for its submit button (`ExtensionPageView::kSubmit`).
pub const PART_SUBMIT: i32 = 1 << 16;
/// Pager steps indexed by control: `0` previous (`-1`), `1` next (`1`), `2` reset (`0`).
pub const PAGER_STEPS: [i32; 3] = [-1, 1, 0];
/// Horizontal/vertical gap between controls in a row (`kGap`, Theme.space2).
pub const ROW_GAP: f32 = 8.0;
/// Inner padding of a row's own sunken card (`kRowPad`, Theme.space3).
pub const ROW_PAD: f32 = 12.0;

/// Resolves a part name (`"line"`, `"control<n>"`, `"submit<n>"`) to its numeric part id
/// (`ExtensionPageView::partNamed`).
pub fn part_named(name: &str) -> i32 {
    let (submit, rest) = if let Some(rest) = name.strip_prefix("submit") {
        (true, rest)
    } else if let Some(rest) = name.strip_prefix("control") {
        (false, rest)
    } else {
        return PART_LINE;
    };
    let Some(index) = brulion_qt::string_to_i32(rest) else {
        return PART_LINE;
    };
    if index < 0 {
        return PART_LINE;
    }
    if submit {
        index.checked_add(PART_SUBMIT).unwrap_or(PART_LINE)
    } else {
        index
    }
}

/// Recorded bounds of one drawn part of a row (`views::atr::PartRecorder`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct DrawnPart {
    row: usize,
    part: i32,
    bounds: Rect,
}

/// Records part bounds reported during a frame's layout/prepaint (`PartRecorder<Part>`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PartRecorder {
    drawn: Vec<DrawnPart>,
    rows: usize,
}

impl PartRecorder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.drawn.clear();
        self.rows = 0;
    }

    pub fn record(&mut self, row: usize, part: i32, bounds: Rect, whole_row: bool) {
        self.drawn.push(DrawnPart { row, part, bounds });
        if whole_row {
            self.rows += 1;
        }
    }

    pub fn bounds(&self, row: usize, part: i32) -> Option<Rect> {
        self.drawn
            .iter()
            .find(|d| d.row == row && d.part == part)
            .map(|d| d.bounds)
    }

    pub fn drawn_rows(&self) -> usize {
        self.rows
    }
}

/// One focus stop in the view (`(row, control)` where line-level stops use `control = 0` and
/// text field submit buttons use `control = index + PART_SUBMIT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FocusTarget {
    pub row: usize,
    pub control: i32,
}

impl FocusTarget {
    pub const fn new(row: usize, control: i32) -> Self {
        Self { row, control }
    }
}

/// Keyboard modifier flags (`atrament::Modifiers`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyModifiers {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub platform: bool,
    pub function: bool,
}

/// A platform-independent keystroke (`atrament::Keystroke`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Keystroke {
    pub key: String,
    pub modifiers: KeyModifiers,
}

impl Keystroke {
    pub fn plain(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            modifiers: KeyModifiers::default(),
        }
    }

    pub fn with_modifiers(key: impl Into<String>, modifiers: KeyModifiers) -> Self {
        Self {
            key: key.into(),
            modifiers,
        }
    }

    /// Parses a dash-separated keystroke spec such as `"tab"`, `"shift-tab"`, `"ctrl-enter"`,
    /// `"shift-f10"`, `"g"`.
    pub fn parse(spec: &str) -> Self {
        let mut modifiers = KeyModifiers::default();
        let mut rest = spec;
        loop {
            if let Some(next) = rest.strip_prefix("ctrl-") {
                modifiers.control = true;
                rest = next;
            } else if let Some(next) = rest.strip_prefix("alt-") {
                modifiers.alt = true;
                rest = next;
            } else if let Some(next) = rest.strip_prefix("shift-") {
                modifiers.shift = true;
                rest = next;
            } else if let Some(next) = rest.strip_prefix("super-") {
                modifiers.platform = true;
                rest = next;
            } else if let Some(next) = rest.strip_prefix("fn-") {
                modifiers.function = true;
                rest = next;
            } else {
                break;
            }
        }
        Self {
            key: rest.to_owned(),
            modifiers,
        }
    }

    /// Canonical name matching `atrament::Keystroke::toString()`.
    pub fn to_name(&self) -> String {
        let mut out = String::new();
        if self.modifiers.control {
            out.push_str("ctrl-");
        }
        if self.modifiers.alt {
            out.push_str("alt-");
        }
        if self.modifiers.shift {
            out.push_str("shift-");
        }
        if self.modifiers.platform {
            out.push_str("super-");
        }
        if self.modifiers.function {
            out.push_str("fn-");
        }
        out.push_str(&self.key);
        out
    }
}

/// Maps a keystroke to an extension button shortcut name (`ExtensionPageView::shortcutName`).
///
/// Recognizes `"space"`, `"enter"`, `"escape"`, `"backspace"`, `"left"`, `"right"`, `"pageup"`,
/// `"pagedown"`, single letters/digits, and `"ctrl+z"`; returns `None` if Alt or Platform is held
/// or for any other key.
pub fn shortcut_name(k: &Keystroke) -> Option<String> {
    if k.modifiers.alt || k.modifiers.platform {
        return None;
    }
    if k.modifiers.control {
        return (k.key == "z").then(|| "ctrl+z".into());
    }
    if matches!(
        k.key.as_str(),
        "space" | "enter" | "escape" | "backspace" | "left" | "right" | "pageup" | "pagedown"
    ) {
        return Some(k.key.clone());
    }
    let mut chars = k.key.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && c.is_alphanumeric()
    {
        return Some(k.key.clone());
    }
    None
}

/// Localized caption shown beside a button's label for shortcut `key` (`keyCaption`), or `""` on
/// touch screens / when `key` is empty.
pub fn key_caption(key: &str, touch: bool) -> String {
    if touch || key.is_empty() {
        return String::new();
    }
    match key {
        "space" => tr!("ShellExtensionView", "Space"),
        "enter" => tr!("ShellExtensionView", "Enter"),
        "escape" => tr!("ShellExtensionView", "Esc"),
        "backspace" => tr!("ShellExtensionView", "Backspace"),
        "ctrl+z" => tr!("ShellExtensionView", "Ctrl+Z"),
        other => other.to_uppercase(),
    }
}

/// Whether a top-level line kind is directly reachable by Tab (`reachable<LineContent>`).
pub fn is_line_reachable(content: &LineContent) -> bool {
    matches!(
        content,
        LineContent::Link(_)
            | LineContent::Button(_)
            | LineContent::Open(_)
            | LineContent::Run(_)
            | LineContent::MenuButton(_)
    )
}

/// Whether a row control kind is reachable by Tab (`reachable<Control>`).
pub fn is_control_reachable(control: &Control) -> bool {
    matches!(
        control,
        Control::Link(_)
            | Control::Button(_)
            | Control::Open(_)
            | Control::Run(_)
            | Control::MenuButton(_)
            | Control::Check(_)
            | Control::Input(_)
            | Control::Stepper(_)
            | Control::Select(_)
            | Control::Slider(_)
            | Control::DateField(_)
            | Control::Toggle(_)
    )
}

/// Whether a page-part line (`Header`, `Tabs`, `Timer`, `Pictures`) has a Tab stop
/// (`ExtensionPageView::partReachable`).
pub fn is_part_reachable(
    row: usize,
    content: &LineContent,
    source: &dyn ExtensionViewSource,
) -> bool {
    match content {
        LineContent::Header(h) => h.button.is_some(),
        LineContent::Tabs(_) => true,
        LineContent::Timer(_) => source.timer().remaining > 0,
        LineContent::Pictures(_) => !source.pictures_waiting_at(row).is_empty(),
        _ => false,
    }
}

/// Computes the complete Tab traversal order across the view (`ExtensionPageView::focusOrder`).
pub fn focus_order(source: &dyn ExtensionViewSource) -> Vec<FocusTarget> {
    let mut out = Vec::new();
    for row in 0..source.row_count() {
        let Some(line) = source.typed_line(row) else {
            continue;
        };
        match &line.content {
            LineContent::Pager(pager) => {
                for (control, step) in [&pager.previous, &pager.next, &pager.reset]
                    .iter()
                    .enumerate()
                {
                    if step.is_some() {
                        out.push(FocusTarget::new(row, control as i32));
                    }
                }
            }
            LineContent::Row(r) => {
                for (i, control) in r.controls.iter().enumerate() {
                    let empty_select =
                        matches!(control, Control::Select(s) if s.options.is_empty());
                    if is_control_reachable(control) && !empty_select {
                        out.push(FocusTarget::new(row, i as i32));
                    }
                    if matches!(control, Control::Input(_)) {
                        out.push(FocusTarget::new(row, i as i32 + PART_SUBMIT));
                    }
                }
            }
            content => {
                if is_line_reachable(content) || is_part_reachable(row, content, source) {
                    out.push(FocusTarget::new(row, 0));
                }
            }
        }
    }
    out
}

/// Action kind executed when a small button is tapped (`ExtensionPageView::SmallAction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SmallAction {
    #[default]
    Tap,
    Menu,
    Date,
    Pictures,
    StopTimer,
    Submit,
    Turn,
    None,
}

/// Origin of a click/activation for menu positioning (`ExtensionPageView::menuPoint`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ClickOrigin {
    Pointer(Point),
    Keyboard,
    Accessibility,
}

/// Computes where a popup menu should open: at the pointer for mouse/touch clicks, or at the
/// element's bottom-left corner for keyboard/screen-reader activation (`menuPoint`).
pub fn menu_point(origin: ClickOrigin, bounds: Option<Rect>) -> Point {
    match origin {
        ClickOrigin::Pointer(p) => p,
        ClickOrigin::Keyboard | ClickOrigin::Accessibility => {
            bounds.map_or_else(Point::default, |r| Point::new(r.left(), r.bottom()))
        }
    }
}

/// Layout placement of a control inside its row (`RowPlace`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RowPlace {
    /// Control of a bare row (lone field on its own line: fills full line width).
    pub alone: bool,
    /// Only control in its row.
    pub only: bool,
    /// Available horizontal room in the row.
    pub room: f32,
}

/// Width sizing for a styled button in a row (`ButtonWidth`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ButtonWidth {
    pub least: f32,
    pub fill: bool,
}

/// Content width of a line inside the view (`ExtensionPageView::lineWidth`).
pub fn line_width(view_width: f32, look: &ExtensionPageLook, in_card: bool) -> f32 {
    let line = (view_width - 2.0 * look.inset).min(look.maximum_width);
    let card_deduction = if in_card {
        2.0 * look.card_pad + 2.0
    } else {
        0.0
    };
    (line - card_deduction).max(0.0)
}

/// Available horizontal room inside a row (`ExtensionPageView::row`).
pub fn row_room(view_width: f32, look: &ExtensionPageLook, bare: bool, in_card: bool) -> f32 {
    let own = !bare && !in_card;
    let base = line_width(view_width, look, in_card);
    if own {
        base - (2.0 * ROW_PAD + 2.0)
    } else {
        base
    }
}

/// Width rule for a styled button in a row (`ExtensionPageView::buttonWidth`).
pub fn button_width(look: &ButtonLook, place: RowPlace) -> ButtonWidth {
    if look.primary && place.only {
        return ButtonWidth {
            least: 0.0,
            fill: true,
        };
    }
    if !look.hint.is_empty() {
        return ButtonWidth {
            least: ((place.room - 3.0 * ROW_GAP) / 4.0).floor(),
            fill: false,
        };
    }
    ButtonWidth::default()
}

/// Whether a row's button uses the styled (`ViewButton`) appearance vs small `BButton`
/// (`extensionpageview.cpp:1156-1157`).
pub fn is_styled_button(look: &ButtonLook) -> bool {
    look.primary || look.tone != Tone::None || !look.hint.is_empty() || !look.key.is_empty()
}

/// Number of stat tiles per row (`ExtensionPageView::stats`).
pub const fn stats_per_line(touch: bool) -> usize {
    if touch { 2 } else { 4 }
}

/// Whether a small button needs an expanded touch hit target (`ExtensionPageView::touchTarget`).
pub fn touch_target_needed(look: &ExtensionPageLook, height: f32, action: SmallAction) -> bool {
    let h = if height > 0.0 {
        height
    } else {
        look.small_button_height
    };
    look.touch && (look.control_height - h) > 0.0 && action != SmallAction::None
}

/// Clamped `0.0..=1.0` fill fraction for a progress bar (`ExtensionPageView::progress`).
pub fn progress_share(value: f64, max: f64) -> f32 {
    if max > 0.0 {
        (value / max).clamp(0.0, 1.0) as f32
    } else {
        0.0
    }
}

/// Screen-reader state words for a check control (`checkStateWords`).
pub fn check_state_words(state: CheckState) -> String {
    match state {
        CheckState::Open => tr!("ShellExtensionView", "not done"),
        CheckState::Done => tr!("ShellExtensionView", "done"),
        CheckState::Skipped => tr!("ShellExtensionView", "skipped"),
    }
}

/// TaskBox status token for a check control (`boxStatus`).
pub const fn check_box_status(state: CheckState) -> &'static str {
    match state {
        CheckState::Open => "todo",
        CheckState::Done => "done",
        CheckState::Skipped => "cancelled",
    }
}

/// Screen-reader name for a check control (`ExtensionPageView::check`).
pub fn check_aria_label(c: &Check) -> String {
    let base = if c.label.is_empty() {
        tr!("ShellExtensionView", "Done")
    } else {
        c.label.clone()
    };
    format!("{base}: {}", check_state_words(c.state))
}

/// Screen-reader hint for a check control that has a context menu.
pub fn check_menu_description() -> String {
    tr!(
        "ShellExtensionView",
        "Right-click or press and hold for more"
    )
}

/// Screen-reader name for a styled button (`label` or `label, hint`).
pub fn button_aria_label(label: &str, hint: &str) -> String {
    if hint.is_empty() {
        label.to_owned()
    } else {
        format!("{label}, {hint}")
    }
}

/// Screen-reader description for a button shortcut caption (`"Shortcut: G"`).
pub fn button_shortcut_description(caption: &str) -> String {
    if caption.is_empty() {
        String::new()
    } else {
        tr!("ShellExtensionView", "Shortcut: %1", caption)
    }
}

/// Screen-reader name for a `"⋯"` menu button (`ExtensionPageView::menuButton`).
pub fn menu_button_aria_label(label: &str) -> String {
    if label.is_empty() {
        tr!("ShellExtensionView", "More")
    } else {
        label.to_owned()
    }
}

/// Label and icon for a page header's trailing button (`extensionparts.cpp` `buttonWordsOf`).
pub fn header_button_words(control: &Control) -> (String, String) {
    match control {
        Control::Button(b) => (b.label.clone(), b.look.icon.clone()),
        Control::Open(o) => (o.label.clone(), o.look.icon.clone()),
        Control::Run(r) => (
            r.label.clone(),
            if r.icon.is_empty() {
                "play".into()
            } else {
                r.icon.clone()
            },
        ),
        _ => (String::new(), String::new()),
    }
}

/// Visible text on a header button: omitted on touch when an icon is present (square icon button).
pub fn header_button_shown_label(label: &str, icon: &str, touch: bool) -> String {
    if touch && !icon.is_empty() {
        String::new()
    } else {
        label.to_owned()
    }
}

/// Screen-reader label for a running timer banner (`"%1: %2 left"`).
pub fn timer_aria_label(label: &str, left: &str) -> String {
    tr!("ShellExtensionView", "%1: %2 left", label, left)
}

/// Visible label on a timer's stop button (`"Skip"` when empty).
pub fn timer_stop_label(stop: &str) -> String {
    if stop.is_empty() {
        tr!("ShellExtensionView", "Skip")
    } else {
        stop.to_owned()
    }
}

/// Clamped `0.0..=1.0` fill fraction for a running timer bar (`extensionparts.cpp:123-124`).
pub fn timer_share(remaining: i32, total: i32) -> f32 {
    let denom = total.max(1) as f32;
    (remaining as f32 / denom).clamp(0.0, 1.0)
}

/// Placeholder text shown for an unsupported line or control kind (`ExtensionPageView::notYet`).
pub fn not_yet_label(kind: &str) -> String {
    format!("⟨{kind}⟩")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_named_matches_cpp_rows() {
        let rows = [
            ("line", PART_LINE),
            ("control3", 3),
            ("control0", 0),
            ("controlx", PART_LINE),
            ("control-1", PART_LINE),
            ("box", PART_LINE),
            ("submit2", PART_SUBMIT + 2),
            ("submit", PART_LINE),
        ];
        for (name, expected) in rows {
            assert_eq!(part_named(name), expected, "name={name}");
        }
    }

    #[test]
    fn shortcut_names_and_captions() {
        assert_eq!(shortcut_name(&Keystroke::plain("g")), Some("g".into()));
        assert_eq!(shortcut_name(&Keystroke::plain("ą")), Some("ą".into()));
        assert_eq!(shortcut_name(&Keystroke::plain("3")), Some("3".into()));
        assert_eq!(
            shortcut_name(&Keystroke::plain("space")),
            Some("space".into())
        );
        assert_eq!(
            shortcut_name(&Keystroke::plain("pagedown")),
            Some("pagedown".into())
        );
        assert_eq!(
            shortcut_name(&Keystroke::parse("ctrl-z")),
            Some("ctrl+z".into())
        );
        assert_eq!(shortcut_name(&Keystroke::parse("ctrl-a")), None);
        assert_eq!(shortcut_name(&Keystroke::parse("alt-g")), None);
        assert_eq!(shortcut_name(&Keystroke::parse("super-g")), None);
        assert_eq!(shortcut_name(&Keystroke::plain("f10")), None);

        assert_eq!(key_caption("space", false), "Space");
        assert_eq!(key_caption("escape", false), "Esc");
        assert_eq!(key_caption("ctrl+z", false), "Ctrl+Z");
        assert_eq!(key_caption("g", false), "G");
        assert_eq!(key_caption("g", true), "");
        assert_eq!(key_caption("", false), "");
    }
}
