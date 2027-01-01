//! The typed tree of an extension's view (`viewtree.h`, docs/EXTENSIONS.md "Views drawn by
//! Atrament"): what a view's render function returned — `brulion.ui`'s nodes, as the engine hands
//! them over ([`Variant`] maps from Luau tables) — parsed once, where it comes in, into the lines
//! a view shows. Each line is one kind with its own fields, each control of a row one kind, each
//! tap a typed target; whatever is none of them is left out here and only here (a node of a kind
//! no one knows, a menu item without a target, a month that names no month, a picture without a
//! source, the limits below).
//!
//! A column's children are lines one under another (a column in a column goes on as the outer
//! one); a card's lines stay lines, each with its part of the card; a table and a heat map are a
//! head line and a line per row; a row's controls are its own (a row or a column inside a row
//! gives its children to it); an input, a select, a slider, a date, a toggle or a progress bar on
//! a line of its own is a row of one without a card (`bare`).

use crate::host::{Variant, VariantExt, VariantMap};
use crate::text::parse_day;

/// A view showing more is cut (notes come from sync).
pub const MAX_LINES: usize = 2000;
/// A row's.
pub const MAX_CONTROLS: usize = 24;
/// A heat map's columns (two years of weeks).
pub const MAX_HEAT_COLUMNS: usize = 104;
/// A pictures line's.
pub const MAX_PICTURES: usize = 8;
/// A stats line's numbers.
pub const MAX_STATS: usize = 8;
/// A select's.
pub const MAX_OPTIONS: usize = 200;
/// The characters an input gives its action.
pub const MAX_INPUT: usize = 20000;
/// Columns and cards inside each other.
pub const MAX_DEPTH: usize = 32;
/// Tabs of one line.
pub const MAX_TABS: usize = 8;
/// Nested `wrap` decorator layers around a built-in UI slot.
pub const MAX_WRAP_DEPTH: usize = 4;

/// A text's, a button's, a stat's, a progress bar's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    None,
    Success,
    Danger,
    Accent,
    Warning,
    Info,
}

const TONES: [&str; 6] = ["", "success", "danger", "accent", "warning", "info"];
const CARD_PARTS: [&str; 5] = ["", "first", "middle", "last", "only"];
const CHECK_STATES: [&str; 3] = ["open", "done", "skipped"];
const DAY_STATES: [&str; 7] = [
    "rest", "outside", "future", "due", "done", "skipped", "missed",
];

fn index_of(word: &str, words: &[&str]) -> Option<usize> {
    if word.is_empty() {
        return None;
    }
    words.iter().position(|w| *w == word)
}

/// "success", "danger", "accent", "warning", "info"; anything else: None.
pub fn tone_named(name: &str) -> Tone {
    match index_of(name, &TONES) {
        Some(1) => Tone::Success,
        Some(2) => Tone::Danger,
        Some(3) => Tone::Accent,
        Some(4) => Tone::Warning,
        Some(5) => Tone::Info,
        _ => Tone::None,
    }
}

/// The word of a tone ("" for None).
pub fn tone_name(tone: Tone) -> &'static str {
    TONES[tone as usize]
}

/// A line's part of the card around it (None: in no card).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CardPart {
    #[default]
    None,
    First,
    Middle,
    Last,
    Only,
}

/// "" | "first" | "middle" | "last" | "only".
pub fn card_part_name(part: CardPart) -> &'static str {
    CARD_PARTS[part as usize]
}

// ---- What a tap does ---------------------------------------------------------------------------

/// One of the view's actions with its args (plain data stored with the drawn view).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ViewAction {
    pub name: String,
    pub args: VariantMap,
}

/// Another view of the extension with its params ("" for the view drawn).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OpenView {
    pub view: String,
    pub params: VariantMap,
}

/// One of the extension's commands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunCommand {
    pub command: String,
}

/// A page of the notebook (made when it does not exist), at its 0-based line (-1: its top).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPage {
    pub page: String,
    pub line: i64,
}

impl Default for OpenPage {
    fn default() -> Self {
        OpenPage {
            page: String::new(),
            line: -1,
        }
    }
}

/// A day's daily note ("YYYY-MM-DD").
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenJournal {
    pub date: String,
}

/// What a tap does.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Action(ViewAction),
    View(OpenView),
    Command(RunCommand),
    Page(OpenPage),
    Journal(OpenJournal),
}

/// An item of a menu: what a "⋯", a check's or a day's menu lists, a select's options.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuItem {
    pub label: String,
    /// Its own ("" none).
    pub icon: String,
    pub target: Target,
}

pub type Menu = Vec<MenuItem>;

/// The icon an item is shown with: its own, else a day's journal's "book-open", a page's
/// "file-text".
pub fn menu_icon(item: &MenuItem) -> String {
    if !item.icon.is_empty() {
        return item.icon.clone();
    }
    match item.target {
        Target::Journal(_) => "book-open".into(),
        Target::Page(_) => "file-text".into(),
        _ => String::new(),
    }
}

/// How a button is drawn (`brulion.ui.button`'s options, `brulion.ui.open`'s).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ButtonLook {
    pub icon: String,
    /// Its keyboard shortcut, lower case ("space", "1", "ctrl+z"); "" none.
    pub key: String,
    /// A second line under its label.
    pub hint: String,
    pub tone: Tone,
    pub primary: bool,
}

// ---- Lines and controls --------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Heading {
    pub text: String,
}

/// A paragraph (a line of its own, or a row's text).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Text {
    pub text: String,
    pub icon: String,
    pub tone: Tone,
    pub muted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Empty {
    pub title: String,
    pub text: String,
    pub icon: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextSize {
    #[default]
    Normal,
    Large,
    Small,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Markdown {
    pub text: String,
    pub size: TextSize,
    pub center: bool,
    pub muted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stat {
    pub label: String,
    /// As shown: a number with at most two decimals.
    pub value: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    /// 1 … [`MAX_STATS`].
    pub items: Vec<Stat>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Divider;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Link {
    /// The node's own ("": the page's name is shown).
    pub label: String,
    pub target: OpenPage,
}

/// `brulion.ui.button`: one of the view's actions (an action without a name does nothing).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Button {
    pub label: String,
    pub action: ViewAction,
    pub look: ButtonLook,
}

/// `brulion.ui.open`: another view; with options (`styled`) drawn as a button.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Open {
    pub label: String,
    pub target: OpenView,
    pub look: ButtonLook,
    pub styled: bool,
}

/// `brulion.ui.run`: one of the extension's commands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Run {
    pub label: String,
    pub target: RunCommand,
    /// Beside its label ("": none — a page's header gives it "play").
    pub icon: String,
}

/// `brulion.ui.menu`: a "⋯" whose menu lists `items`; `label` names it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MenuButton {
    pub label: String,
    pub items: Menu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CheckState {
    #[default]
    Open,
    Done,
    Skipped,
}

/// "open" | "done" | "skipped".
pub fn check_state_name(state: CheckState) -> &'static str {
    CHECK_STATES[state as usize]
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Check {
    pub state: CheckState,
    pub label: String,
    pub action: ViewAction,
    pub menu: Menu,
}

/// − value +: the action gets the new value.
#[derive(Debug, Clone, PartialEq)]
pub struct Stepper {
    pub value: f64,
    /// > 0.
    pub step: f64,
    pub unit: String,
    pub action: ViewAction,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Input {
    pub value: String,
    pub placeholder: String,
    pub label: String,
    pub submit: String,
    pub multiline: bool,
    pub keep: bool,
    pub action: ViewAction,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SelectOption {
    pub label: String,
    /// What the action gets (the label when the option has none).
    pub value: Variant,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Select {
    /// 0 … [`MAX_OPTIONS`].
    pub options: Vec<SelectOption>,
    /// The option whose value is the node's (-1: none).
    pub selected: i64,
    pub label: String,
    pub action: ViewAction,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Slider {
    /// As the node says ([`snapped`] puts a new one on the grid).
    pub value: f64,
    pub min: f64,
    /// ≥ min.
    pub max: f64,
    /// > 0.
    pub step: f64,
    pub unit: String,
    pub label: String,
    pub action: ViewAction,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DateField {
    /// "YYYY-MM-DD" or "" (none).
    pub value: String,
    pub label: String,
    pub action: ViewAction,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Toggle {
    pub on: bool,
    pub label: String,
    pub action: ViewAction,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    /// Within 0 … max.
    pub value: f64,
    /// > 0.
    pub max: f64,
    pub label: String,
    pub tone: Tone,
}

/// What a row shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Check(Check),
    Stepper(Stepper),
    Text(Text),
    Link(Link),
    Button(Button),
    Open(Open),
    Run(Run),
    MenuButton(MenuButton),
    Input(Input),
    Select(Select),
    Slider(Slider),
    DateField(DateField),
    Toggle(Toggle),
    Progress(Progress),
}

/// A card of controls side by side, wrapping (bare: one control on a line of its own, no card).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    /// 0 … [`MAX_CONTROLS`] (a row's of no kind are left out).
    pub controls: Vec<Control>,
    pub bare: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DayState {
    #[default]
    Rest,
    Outside,
    Future,
    Due,
    Done,
    Skipped,
    Missed,
}

/// "rest" | "outside" | "future" | "due" | "done" | "skipped" | "missed".
pub fn day_state_name(state: DayState) -> &'static str {
    DAY_STATES[state as usize]
}

fn day_state_named(name: &str) -> DayState {
    match index_of(name, &DAY_STATES) {
        Some(1) => DayState::Outside,
        Some(2) => DayState::Future,
        Some(3) => DayState::Due,
        Some(4) => DayState::Done,
        Some(5) => DayState::Skipped,
        Some(6) => DayState::Missed,
        _ => DayState::Rest,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Day {
    /// "YYYY-MM-DD".
    pub date: String,
    pub day: i64,
    pub state: DayState,
    /// A tap's (none: not a button).
    pub action: Option<ViewAction>,
    pub menu: Menu,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Month {
    /// "YYYY-MM".
    pub month: String,
    pub label: String,
    /// Every day of the month in order.
    pub days: Vec<Day>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChartKind {
    #[default]
    Line,
    Bar,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Series {
    pub name: String,
    /// One per label (none: a gap).
    pub values: Vec<Option<f64>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chart {
    pub kind: ChartKind,
    pub title: String,
    pub labels: Vec<String>,
    pub series: Vec<Series>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableHead {
    pub cells: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableRow {
    pub cells: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeatCell {
    /// 0 (nothing) … 4 (the most), against its row's largest value or the map's.
    pub level: i64,
    /// What it says (a tooltip, a screen reader's): its own, else its number.
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeatmapHead {
    /// 1 … [`MAX_HEAT_COLUMNS`].
    pub columns: Vec<String>,
    pub label: String,
    /// A row has a note: every line keeps its column.
    pub notes: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeatmapRow {
    pub label: String,
    pub note: String,
    /// One per column.
    pub cells: Vec<HeatCell>,
    pub notes: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Picture {
    /// A path of the notebook or an http(s) address.
    pub src: String,
    pub alt: String,
    pub caption: String,
    /// From the internet.
    pub web: bool,
    /// Its host (web).
    pub host: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pictures {
    pub label: String,
    /// 1 … [`MAX_PICTURES`].
    pub items: Vec<Picture>,
}

/// A page's header: its title, a muted line under it, a button at its end (a button, a run or an
/// open).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Header {
    pub title: String,
    pub text: String,
    pub button: Option<Control>,
}

/// A tab: one of the extension's views (with its params) under a label and an icon; `selected`:
/// raised whatever view it opens (tabs of one view with other params: the flashcards' groups).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tab {
    pub label: String,
    pub icon: String,
    pub target: OpenView,
    pub selected: bool,
}

/// Views of the extension as tabs; `selected` names the raised one's view ("": the view drawn) —
/// unless a tab says it is the raised one itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tabs {
    /// 1 … [`MAX_TABS`].
    pub items: Vec<Tab>,
    pub selected: String,
    pub label: String,
}

/// The extension's running timer (`brulion.timer`), with a button that stops it (`stop`: its
/// words).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Timer {
    pub stop: String,
}

/// One way of a pager: its words and the view drawn again with these params.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PagerStep {
    pub label: String,
    /// Its view "" (the view drawn).
    pub target: OpenView,
}

/// A period's pager (the habits' month): its title between ‹ and ›, a button back to the present.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pager {
    pub title: String,
    pub previous: Option<PagerStep>,
    pub next: Option<PagerStep>,
    pub reset: Option<PagerStep>,
}

/// Placeholder inside a `wrap` decorator view where the wrapped built-in UI mounts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuiltinSlot {
    pub slot: String,
    pub fallback: String,
}

/// What a line holds.
#[derive(Debug, Clone, PartialEq)]
pub enum LineContent {
    Heading(Heading),
    Text(Text),
    Empty(Empty),
    Markdown(Markdown),
    Stats(Stats),
    Divider(Divider),
    Link(Link),
    Button(Button),
    Open(Open),
    Run(Run),
    MenuButton(MenuButton),
    Row(Row),
    Month(Month),
    Chart(Chart),
    TableHead(TableHead),
    TableRow(TableRow),
    HeatmapHead(HeatmapHead),
    HeatmapRow(HeatmapRow),
    Pictures(Pictures),
    Header(Header),
    Tabs(Tabs),
    Timer(Timer),
    Pager(Pager),
    BuiltinSlot(BuiltinSlot),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub content: LineContent,
    pub card: CardPart,
}

// ---- Reading the nodes -----------------------------------------------------------------------------

fn text_at(node: &VariantMap, key: &str) -> String {
    node.get(key).map(Variant::to_qstring).unwrap_or_default()
}

fn flag(node: &VariantMap, key: &str) -> bool {
    node.get(key).is_some_and(VariantExt::to_bool)
}

fn map_at(node: &VariantMap, key: &str) -> VariantMap {
    node.get(key).map(VariantExt::to_map).unwrap_or_default()
}

fn list_at(node: &VariantMap, key: &str) -> Vec<Variant> {
    node.get(key).map(VariantExt::to_list).unwrap_or_default()
}

/// `QVariant::toDouble(&ok)`.
fn double_of(v: &Variant) -> Option<f64> {
    match v {
        Variant::Bool(b) => Some(f64::from(u8::from(*b))),
        Variant::Int(n) => Some(*n as f64),
        Variant::Double(d) => Some(*d),
        Variant::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

/// A number of a node, `fallback` when it has none (or it is not finite).
fn number_of(node: &VariantMap, key: &str, fallback: f64) -> f64 {
    match node.get(key).and_then(double_of) {
        Some(v) if v.is_finite() => v,
        _ => fallback,
    }
}

/// A step: the node's when above 0, else 1.
fn step_of(node: &VariantMap) -> f64 {
    let step = number_of(node, "step", 1.0);
    if step > 0.0 { step } else { 1.0 }
}

/// A list from the script: a sequence, or a table with holes (nil values) as numbered keys,
/// those in order.
fn items_of_list(value: &Variant) -> Vec<Variant> {
    if let Variant::List(items) = value {
        return items.clone();
    }
    let map = value.to_map();
    let mut keys: Vec<i64> = map
        .keys()
        .filter_map(|k| k.parse::<i32>().ok())
        .filter(|k| *k >= 1)
        .map(i64::from)
        .collect();
    keys.sort_unstable();
    keys.iter()
        .map(|k| map.get(&k.to_string()).cloned().unwrap_or(Variant::Null))
        .collect()
}

/// A list of `size` values from the script: a sequence, or a table with holes as numbered keys.
fn list_of(value: &Variant, size: usize) -> Vec<Variant> {
    if let Variant::List(items) = value {
        return items.clone();
    }
    let map = value.to_map();
    (1..=size)
        .map(|i| map.get(&i.to_string()).cloned().unwrap_or(Variant::Null))
        .collect()
}

fn action_of(node: &VariantMap) -> ViewAction {
    ViewAction {
        name: text_at(node, "action"),
        args: map_at(node, "args"),
    }
}

fn key_named(node: &VariantMap) -> String {
    text_at(node, "key").trim().to_lowercase()
}

fn look_of(node: &VariantMap) -> ButtonLook {
    ButtonLook {
        icon: text_at(node, "icon"),
        key: key_named(node),
        hint: text_at(node, "hint"),
        tone: tone_named(&text_at(node, "tone")),
        primary: flag(node, "primary"),
    }
}

/// A page's line as a node writes it, from 1 (none or below 1: -1, the page's top).
fn line_of(node: &VariantMap) -> i64 {
    let line = node.get("line").map_or(0, VariantExt::to_i64);
    if line > 0 { line - 1 } else { -1 }
}

/// An item of a menu that can be chosen: a label and a target — the view's action first, then
/// another view, a page, a day's journal.
fn menu_item_of(item: &VariantMap) -> Option<MenuItem> {
    let label = text_at(item, "label");
    if label.is_empty() {
        return None;
    }
    let icon = text_at(item, "icon");
    let target = if !text_at(item, "action").is_empty() {
        Target::Action(action_of(item))
    } else if !text_at(item, "view").is_empty() {
        Target::View(OpenView {
            view: text_at(item, "view"),
            params: map_at(item, "params"),
        })
    } else if !text_at(item, "page").is_empty() {
        Target::Page(OpenPage {
            page: text_at(item, "page"),
            line: line_of(item),
        })
    } else {
        let day = parse_day(&text_at(item, "journal"))?;
        Target::Journal(OpenJournal {
            date: brulion_dates::iso_date(day),
        })
    };
    Some(MenuItem {
        label,
        icon,
        target,
    })
}

fn menu_named(value: &Variant) -> Menu {
    items_of_list(value)
        .iter()
        .filter_map(|v| menu_item_of(&v.to_map()))
        .collect()
}

/// A select's options as { label, value } (texts, or tables with a label and a value).
fn options_of(node: &VariantMap) -> Vec<SelectOption> {
    let mut out = Vec::new();
    for v in list_at(node, "options") {
        if out.len() >= MAX_OPTIONS {
            break;
        }
        if let Variant::Map(option) = &v {
            let value = option
                .get("value")
                .or_else(|| option.get("label"))
                .cloned()
                .unwrap_or(Variant::Null);
            let label = option
                .get("label")
                .map_or_else(|| value.to_qstring(), Variant::to_qstring);
            if !label.is_empty() {
                out.push(SelectOption { label, value });
            }
        } else if !v.to_qstring().is_empty() {
            out.push(SelectOption {
                label: v.to_qstring(),
                value: v,
            });
        }
    }
    out
}

fn text_node(node: &VariantMap) -> Text {
    Text {
        text: text_at(node, "text"),
        icon: text_at(node, "icon"),
        tone: tone_named(&text_at(node, "tone")),
        muted: flag(node, "muted"),
    }
}

fn link_node(node: &VariantMap) -> Link {
    Link {
        label: text_at(node, "label"),
        target: OpenPage {
            page: text_at(node, "page"),
            line: line_of(node),
        },
    }
}

fn open_node(node: &VariantMap) -> Open {
    Open {
        label: text_at(node, "label"),
        target: OpenView {
            view: text_at(node, "view"),
            params: map_at(node, "params"),
        },
        look: look_of(node),
        styled: flag(node, "button"),
    }
}

fn check_state_of(node: &VariantMap) -> CheckState {
    // brulion.ui.check writes its state; a node without one is done when it is checked.
    let fallback = if flag(node, "checked") {
        CheckState::Done
    } else {
        CheckState::Open
    };
    match index_of(&text_at(node, "state"), &CHECK_STATES) {
        Some(0) => CheckState::Open,
        Some(1) => CheckState::Done,
        Some(2) => CheckState::Skipped,
        _ => fallback,
    }
}

fn select_node(node: &VariantMap) -> Select {
    let options = options_of(node);
    let value = text_at(node, "value");
    let selected = options
        .iter()
        .position(|o| o.value.to_qstring() == value)
        .map_or(-1, |i| i as i64);
    Select {
        options,
        selected,
        label: text_at(node, "label"),
        action: action_of(node),
    }
}

fn slider_node(node: &VariantMap) -> Slider {
    let min = number_of(node, "min", 0.0);
    Slider {
        value: number_of(node, "value", 0.0),
        min,
        max: number_of(node, "max", 10.0).max(min),
        step: step_of(node),
        unit: text_at(node, "unit"),
        label: text_at(node, "label"),
        action: action_of(node),
    }
}

fn progress_node(node: &VariantMap) -> Progress {
    let max = number_of(node, "max", 1.0);
    let max = if max > 0.0 { max } else { 1.0 };
    Progress {
        value: number_of(node, "value", 0.0).clamp(0.0, max),
        max,
        label: text_at(node, "label"),
        tone: tone_named(&text_at(node, "tone")),
    }
}

/// A node as a control of a row (none: no kind a row shows).
fn control_of(node: &VariantMap) -> Option<Control> {
    Some(match text_at(node, "type").as_str() {
        "check" => Control::Check(Check {
            state: check_state_of(node),
            label: text_at(node, "label"),
            action: action_of(node),
            menu: node.get("menu").map(menu_named).unwrap_or_default(),
        }),
        "stepper" => Control::Stepper(Stepper {
            value: number_of(node, "value", 0.0),
            step: step_of(node),
            unit: text_at(node, "unit"),
            action: action_of(node),
        }),
        "text" => Control::Text(text_node(node)),
        "link" => Control::Link(link_node(node)),
        "button" => Control::Button(Button {
            label: text_at(node, "label"),
            action: action_of(node),
            look: look_of(node),
        }),
        "open" => Control::Open(open_node(node)),
        "run" => Control::Run(Run {
            label: text_at(node, "label"),
            target: RunCommand {
                command: text_at(node, "command"),
            },
            icon: text_at(node, "icon"),
        }),
        "menu" => Control::MenuButton(MenuButton {
            label: text_at(node, "label"),
            items: node.get("items").map(menu_named).unwrap_or_default(),
        }),
        "input" => Control::Input(Input {
            value: text_at(node, "value"),
            placeholder: text_at(node, "placeholder"),
            label: text_at(node, "label"),
            submit: text_at(node, "submit"),
            multiline: flag(node, "multiline"),
            keep: flag(node, "keep"),
            action: action_of(node),
        }),
        "select" => Control::Select(select_node(node)),
        "slider" => Control::Slider(slider_node(node)),
        "date" => Control::DateField(DateField {
            value: text_at(node, "value"),
            label: text_at(node, "label"),
            action: action_of(node),
        }),
        "toggle" => Control::Toggle(Toggle {
            on: flag(node, "on"),
            label: text_at(node, "label"),
            action: action_of(node),
        }),
        "progress" => Control::Progress(progress_node(node)),
        _ => return None,
    })
}

/// A control of a kind a line shows as well (a text, a link, a button …) as that line.
fn as_line(control: Control) -> Option<LineContent> {
    match control {
        Control::Text(c) => Some(LineContent::Text(c)),
        Control::Link(c) => Some(LineContent::Link(c)),
        Control::Button(c) => Some(LineContent::Button(c)),
        Control::Open(c) => Some(LineContent::Open(c)),
        Control::Run(c) => Some(LineContent::Run(c)),
        Control::MenuButton(c) => Some(LineContent::MenuButton(c)),
        _ => None,
    }
}

fn is_lone_control(kind: &str) -> bool {
    matches!(
        kind,
        "input" | "select" | "slider" | "date" | "toggle" | "progress"
    )
}

/// A row's controls: its children, a row's or a column's inside it giving theirs.
fn row_node(node: &VariantMap) -> Row {
    let mut row = Row::default();
    let mut add = |child: &Variant| {
        if row.controls.len() >= MAX_CONTROLS {
            return;
        }
        if let Some(c) = control_of(&child.to_map()) {
            row.controls.push(c);
        }
    };
    for c in list_at(node, "children") {
        let map = c.to_map();
        let inner = text_at(&map, "type");
        if inner == "row" || inner == "column" || inner == "grid" {
            for child in list_at(&map, "children") {
                add(&child);
            }
        } else {
            add(&c);
        }
    }
    row
}

fn month_node(node: &VariantMap) -> Option<Month> {
    let first = parse_day(&format!("{}-01", text_at(node, "month")))?; // no month to draw
    let days = map_at(node, "days");
    let mut month = Month {
        month: format!("{:04}-{:02}", first.year(), first.month()),
        label: text_at(node, "label"),
        days: Vec::new(),
    };
    for d in 1..=i64::from(first.days_in_month()) {
        let date = brulion_dates::iso_date(brulion_dates::make_date(
            i64::from(first.year()),
            i64::from(first.month()),
            d,
        )?);
        let day = days.get(&date).map(VariantExt::to_map).unwrap_or_default();
        let action = if text_at(&day, "action").is_empty() {
            None
        } else {
            Some(action_of(&day))
        };
        month.days.push(Day {
            date,
            day: d,
            state: day_state_named(&text_at(&day, "state")),
            action,
            menu: day.get("menu").map(menu_named).unwrap_or_default(),
        });
    }
    Some(month)
}

fn chart_node(node: &VariantMap) -> Chart {
    let labels = node
        .get("labels")
        .map(Variant::to_string_list)
        .unwrap_or_default();
    let mut chart = Chart {
        kind: if text_at(node, "kind") == "bar" {
            ChartKind::Bar
        } else {
            ChartKind::Line
        },
        title: text_at(node, "title"),
        labels,
        series: Vec::new(),
    };
    for s in list_at(node, "series") {
        let map = s.to_map();
        let mut series = Series {
            name: text_at(&map, "name"),
            values: Vec::new(),
        };
        let values = map.get("values").cloned().unwrap_or(Variant::Null);
        for v in list_of(&values, chart.labels.len()) {
            series.values.push(if matches!(v, Variant::Null) {
                None
            } else {
                Some(v.to_f64())
            });
        }
        while series.values.len() < chart.labels.len() {
            series.values.push(None);
        }
        chart.series.push(series);
    }
    chart
}

fn pictures_node(node: &VariantMap) -> Option<Pictures> {
    let mut p = Pictures {
        label: text_at(node, "label"),
        items: Vec::new(),
    };
    let items = node.get("items").cloned().unwrap_or(Variant::Null);
    for v in items_of_list(&items) {
        let item = if let Variant::Map(m) = &v {
            m.clone()
        } else {
            let mut m = VariantMap::new();
            m.insert("src".into(), Variant::String(v.to_qstring()));
            m
        };
        let src = text_at(&item, "src").trim().to_string();
        if src.is_empty() {
            continue;
        }
        let web = brulion_webpicture::is_web_url(&src);
        let host = if web {
            brulion_webpicture::web_url(&src)
                .map(|u| u.host())
                .unwrap_or_default()
        } else {
            String::new()
        };
        p.items.push(Picture {
            src,
            alt: text_at(&item, "alt"),
            caption: text_at(&item, "caption"),
            web,
            host,
        });
        if p.items.len() >= MAX_PICTURES {
            break;
        }
    }
    if p.items.is_empty() { None } else { Some(p) }
}

fn stats_node(node: &VariantMap) -> Option<Stats> {
    let mut s = Stats::default();
    let items = node.get("items").cloned().unwrap_or(Variant::Null);
    for v in items_of_list(&items) {
        let item = v.to_map();
        let value = item.get("value").cloned().unwrap_or(Variant::Null);
        let shown = match &value {
            Variant::Double(d) => format_number(*d, false),
            other => other.to_qstring(),
        };
        if text_at(&item, "label").is_empty() && shown.is_empty() {
            continue;
        }
        s.items.push(Stat {
            label: text_at(&item, "label"),
            value: shown,
            tone: tone_named(&text_at(&item, "tone")),
        });
        if s.items.len() >= MAX_STATS {
            break;
        }
    }
    if s.items.is_empty() { None } else { Some(s) }
}

fn markdown_node(node: &VariantMap) -> Markdown {
    let size = text_at(node, "size");
    Markdown {
        text: text_at(node, "text"),
        size: match size.as_str() {
            "large" => TextSize::Large,
            "small" => TextSize::Small,
            _ => TextSize::Normal,
        },
        center: text_at(node, "align") == "center",
        muted: flag(node, "muted"),
    }
}

/// A heat map row's numbers (0: none) and what each cell says, as the script wrote them.
struct HeatValues {
    label: String,
    note: String,
    values: Vec<f64>,
    texts: Vec<String>,
}

impl HeatValues {
    fn largest(&self) -> f64 {
        self.values.iter().copied().fold(0.0, f64::max)
    }
}

/// The rows of a heat map of `columns` columns, at most `room` of them: a value that is no number
/// above 0 is none; a cell's text is its own, else its number.
fn heat_values_of(node: &VariantMap, columns: usize, room: usize) -> Vec<HeatValues> {
    let mut rows = Vec::new();
    let all = node.get("rows").cloned().unwrap_or(Variant::Null);
    for r in items_of_list(&all) {
        if rows.len() + 1 >= room {
            break; // the head's line too
        }
        let map = r.to_map();
        let mut row = HeatValues {
            label: text_at(&map, "label"),
            note: text_at(&map, "note"),
            values: Vec::new(),
            texts: Vec::new(),
        };
        let values = list_of(
            &map.get("values").cloned().unwrap_or(Variant::Null),
            columns,
        );
        let texts = list_of(&map.get("texts").cloned().unwrap_or(Variant::Null), columns);
        for i in 0..columns {
            let d = values.get(i).and_then(double_of);
            let value = match d {
                Some(d) if d.is_finite() && d > 0.0 => d,
                _ => 0.0,
            };
            row.values.push(value);
            let text = texts.get(i).map(Variant::to_qstring).unwrap_or_default();
            row.texts.push(if text.is_empty() && value > 0.0 {
                format_number(value, false)
            } else {
                text
            });
        }
        rows.push(row);
    }
    rows
}

/// A cell's level: 0 (nothing) … 4 (the most) of `top`.
fn heat_level(value: f64, top: f64) -> i64 {
    if value > 0.0 && top > 0.0 {
        (1 + (3.999 * value / top).floor() as i64).clamp(1, 4)
    } else {
        0
    }
}

/// A header: its title and line, its button when it is a button, a run or an open.
fn header_node(node: &VariantMap) -> Header {
    let mut h = Header {
        title: text_at(node, "title"),
        text: text_at(node, "text"),
        button: None,
    };
    let button = map_at(node, "button");
    let kind = text_at(&button, "type");
    if kind == "button" || kind == "run" || kind == "open" {
        h.button = control_of(&button);
    }
    h
}

/// Tabs: each a label and a view (none without either), at most [`MAX_TABS`].
fn tabs_node(node: &VariantMap) -> Option<Tabs> {
    let mut tabs = Tabs {
        items: Vec::new(),
        selected: text_at(node, "selected"),
        label: text_at(node, "label"),
    };
    let items = node.get("items").cloned().unwrap_or(Variant::Null);
    for v in items_of_list(&items) {
        let item = v.to_map();
        if text_at(&item, "label").is_empty() || text_at(&item, "view").is_empty() {
            continue;
        }
        tabs.items.push(Tab {
            label: text_at(&item, "label"),
            icon: text_at(&item, "icon"),
            target: OpenView {
                view: text_at(&item, "view"),
                params: map_at(&item, "params"),
            },
            selected: flag(&item, "selected"),
        });
        if tabs.items.len() >= MAX_TABS {
            break;
        }
    }
    if tabs.items.is_empty() {
        None
    } else {
        Some(tabs)
    }
}

/// One way of a pager (none: not given, or without params).
fn pager_step(value: Option<&Variant>) -> Option<PagerStep> {
    let step = value.map(VariantExt::to_map).unwrap_or_default();
    if !step.contains_key("params") {
        return None;
    }
    Some(PagerStep {
        label: text_at(&step, "label"),
        target: OpenView {
            view: text_at(&step, "view"),
            params: map_at(&step, "params"),
        },
    })
}

fn pager_node(node: &VariantMap) -> Pager {
    Pager {
        title: text_at(node, "title"),
        previous: pager_step(node.get("previous")),
        next: pager_step(node.get("next")),
        reset: pager_step(node.get("reset")),
    }
}

/// A `builtinSlot` placeholder node inside a `wrap` decorator view: requires a non-empty `slot`
/// matching `[A-Za-z0-9._-]{1,128}` and normalizes `fallback` to one line (<= 200 UTF-16 units).
fn builtin_slot_node(node: &VariantMap) -> Option<BuiltinSlot> {
    let slot = text_at(node, "slot").trim().to_string();
    if slot.is_empty()
        || slot.len() > 128
        || !slot
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return None;
    }
    let fallback_raw = brulion_qt::simplified(&text_at(node, "fallback"));
    let fallback = crate::text::left(&fallback_raw, 200).to_string();
    Some(BuiltinSlot { slot, fallback })
}

/// What a lines list is being parsed into: the lines so far, cut at [`MAX_LINES`].
#[derive(Default)]
struct Lines {
    out: Vec<Line>,
}

impl Lines {
    fn full(&self) -> bool {
        self.out.len() >= MAX_LINES
    }

    fn add(&mut self, content: LineContent) {
        if !self.full() {
            self.out.push(Line {
                content,
                card: CardPart::None,
            });
        }
    }

    fn node(&mut self, node: &VariantMap, depth: usize) {
        if node.is_empty() || depth > MAX_DEPTH || self.full() {
            return;
        }
        match text_at(node, "type").as_str() {
            "column" => {
                for child in list_at(node, "children") {
                    self.node(&child.to_map(), depth + 1);
                }
            }
            "grid" => self.grid(node, depth),
            "card" => self.card(node, depth),
            _ => self.leaf(node),
        }
    }

    fn grid(&mut self, node: &VariantMap, depth: usize) {
        let cols = number_of(node, "columns", 1.0)
            .floor()
            .clamp(1.0, MAX_CONTROLS as f64) as usize;
        if cols <= 1 {
            for child in list_at(node, "children") {
                self.node(&child.to_map(), depth + 1);
            }
            return;
        }
        // Multi-column grid: group consecutive controls into bare rows of `cols` controls;
        // container/block children flush any pending row and recurse so nothing is ever dropped.
        let mut pending: Vec<Control> = Vec::new();
        for child in list_at(node, "children") {
            if self.full() {
                break;
            }
            let map = child.to_map();
            if map.is_empty() {
                continue;
            }
            if let Some(ctrl) = control_of(&map) {
                pending.push(ctrl);
                if pending.len() >= cols {
                    let controls = std::mem::take(&mut pending);
                    self.add(LineContent::Row(Row {
                        controls,
                        bare: true,
                    }));
                }
            } else {
                if !pending.is_empty() {
                    let controls = std::mem::take(&mut pending);
                    self.add(LineContent::Row(Row {
                        controls,
                        bare: true,
                    }));
                }
                self.node(&map, depth + 1);
            }
        }
        if !pending.is_empty() {
            self.add(LineContent::Row(Row {
                controls: pending,
                bare: true,
            }));
        }
    }

    fn card(&mut self, node: &VariantMap, depth: usize) {
        // Its lines stay lines of the list; each knows its part of the card (a card in a card
        // goes on as the outer one).
        let start = self.out.len();
        for child in list_at(node, "children") {
            self.node(&child.to_map(), depth + 1);
        }
        let end = self.out.len();
        for (n, line) in self.out[start..end].iter_mut().enumerate() {
            line.card = if end - start == 1 {
                CardPart::Only
            } else if n == 0 {
                CardPart::First
            } else if n == end - start - 1 {
                CardPart::Last
            } else {
                CardPart::Middle
            };
        }
    }

    fn table(&mut self, node: &VariantMap) {
        let columns = node
            .get("columns")
            .map(Variant::to_string_list)
            .unwrap_or_default();
        self.add(LineContent::TableHead(TableHead { cells: columns }));
        for row in list_at(node, "rows") {
            self.add(LineContent::TableRow(TableRow {
                cells: row.to_string_list(),
            }));
        }
    }

    fn heatmap(&mut self, node: &VariantMap) {
        // A head line (the columns, the label) and a line per row, each cell a level against its
        // row's largest value or the whole map's (scale "all"), and its text.
        let columns: Vec<String> = node
            .get("columns")
            .map(Variant::to_string_list)
            .unwrap_or_default()
            .into_iter()
            .take(MAX_HEAT_COLUMNS)
            .collect();
        if columns.is_empty() {
            return;
        }
        let rows = heat_values_of(
            node,
            columns.len(),
            MAX_LINES.saturating_sub(self.out.len()),
        );
        let notes = rows.iter().any(|r| !r.note.is_empty());
        let largest = rows.iter().map(HeatValues::largest).fold(0.0, f64::max);
        let per_row = text_at(node, "scale") != "all";
        self.add(LineContent::HeatmapHead(HeatmapHead {
            columns,
            label: text_at(node, "label"),
            notes,
        }));
        for row in &rows {
            let top = if per_row { row.largest() } else { largest };
            let cells = row
                .values
                .iter()
                .zip(&row.texts)
                .map(|(v, t)| HeatCell {
                    level: heat_level(*v, top),
                    text: t.clone(),
                })
                .collect();
            self.add(LineContent::HeatmapRow(HeatmapRow {
                label: row.label.clone(),
                note: row.note.clone(),
                cells,
                notes,
            }));
        }
    }

    fn leaf(&mut self, node: &VariantMap) {
        let kind = text_at(node, "type");
        match kind.as_str() {
            "heading" => self.add(LineContent::Heading(Heading {
                text: text_at(node, "text"),
            })),
            "empty" => self.add(LineContent::Empty(Empty {
                title: text_at(node, "title"),
                text: text_at(node, "text"),
                icon: text_at(node, "icon"),
            })),
            "markdown" => self.add(LineContent::Markdown(markdown_node(node))),
            "divider" => self.add(LineContent::Divider(Divider)),
            "row" => self.add(LineContent::Row(row_node(node))),
            "chart" => self.add(LineContent::Chart(chart_node(node))),
            "month" => {
                if let Some(m) = month_node(node) {
                    self.add(LineContent::Month(m));
                }
            }
            "pictures" => {
                if let Some(p) = pictures_node(node) {
                    self.add(LineContent::Pictures(p));
                }
            }
            "stats" => {
                if let Some(s) = stats_node(node) {
                    self.add(LineContent::Stats(s));
                }
            }
            "table" => self.table(node),
            "heatmap" => self.heatmap(node),
            "header" => self.add(LineContent::Header(header_node(node))),
            "tabs" => {
                if let Some(t) = tabs_node(node) {
                    self.add(LineContent::Tabs(t));
                }
            }
            "timer" => self.add(LineContent::Timer(Timer {
                stop: text_at(node, "stop"),
            })),
            "pager" => self.add(LineContent::Pager(pager_node(node))),
            "builtinSlot" => {
                if let Some(b) = builtin_slot_node(node) {
                    self.add(LineContent::BuiltinSlot(b));
                }
            }
            _ => {
                let Some(control) = control_of(node) else {
                    return; // any other kind is left out
                };
                if is_lone_control(&kind) {
                    // On a line of its own: a row of one control, no card.
                    self.add(LineContent::Row(Row {
                        controls: vec![control],
                        bare: true,
                    }));
                } else if let Some(line) = as_line(control) {
                    self.add(line);
                }
            }
        }
    }
}

/// The lines of a view's node tree (empty for an empty map or a node of no known kind).
pub fn parse_view(root: &VariantMap) -> Vec<Line> {
    let mut lines = Lines::default();
    lines.node(root, 0);
    lines.out
}

/// The kind's word as the QML list names it ("heading", "row", "tableHead" …).
pub fn line_kind_name(content: &LineContent) -> &'static str {
    match content {
        LineContent::Heading(_) => "heading",
        LineContent::Text(_) => "text",
        LineContent::Empty(_) => "empty",
        LineContent::Markdown(_) => "markdown",
        LineContent::Stats(_) => "stats",
        LineContent::Divider(_) => "divider",
        LineContent::Link(_) => "link",
        LineContent::Button(_) => "button",
        LineContent::Open(_) => "open",
        LineContent::Run(_) => "run",
        LineContent::MenuButton(_) => "menu",
        LineContent::Row(_) => "row",
        LineContent::Month(_) => "month",
        LineContent::Chart(_) => "chart",
        LineContent::TableHead(_) => "tableHead",
        LineContent::TableRow(_) => "tableRow",
        LineContent::HeatmapHead(_) => "heatmapHead",
        LineContent::HeatmapRow(_) => "heatmapRow",
        LineContent::Pictures(_) => "pictures",
        LineContent::Header(_) => "header",
        LineContent::Tabs(_) => "tabs",
        LineContent::Timer(_) => "timer",
        LineContent::Pager(_) => "pager",
        LineContent::BuiltinSlot(_) => "builtinSlot",
    }
}

/// A control's kind word ("check", "stepper" …).
pub fn control_kind_name(control: &Control) -> &'static str {
    match control {
        Control::Check(_) => "check",
        Control::Stepper(_) => "stepper",
        Control::Text(_) => "text",
        Control::Link(_) => "link",
        Control::Button(_) => "button",
        Control::Open(_) => "open",
        Control::Run(_) => "run",
        Control::MenuButton(_) => "menu",
        Control::Input(_) => "input",
        Control::Select(_) => "select",
        Control::Slider(_) => "slider",
        Control::DateField(_) => "date",
        Control::Toggle(_) => "toggle",
        Control::Progress(_) => "progress",
    }
}

// The target of what a tap on a button-like thing does (none for an action without a name).
fn action_target(action: &ViewAction) -> Option<Target> {
    if action.name.is_empty() {
        None
    } else {
        Some(Target::Action(action.clone()))
    }
}

/// What a line's tap does (none: it does nothing — a heading, a field, a button whose action has
/// no name).
pub fn target_of_line(content: &LineContent) -> Option<Target> {
    match content {
        LineContent::Link(l) => Some(Target::Page(l.target.clone())),
        LineContent::Button(b) => action_target(&b.action),
        LineContent::Open(o) => Some(Target::View(o.target.clone())),
        LineContent::Run(r) => Some(Target::Command(r.target.clone())),
        _ => None,
    }
}

/// What a control's tap does. A field's action is its [`ViewAction`]; what it gets as `value` is
/// added by the caller.
pub fn target_of(control: &Control) -> Option<Target> {
    match control {
        Control::Link(l) => Some(Target::Page(l.target.clone())),
        Control::Button(b) => action_target(&b.action),
        Control::Open(o) => Some(Target::View(o.target.clone())),
        Control::Run(r) => Some(Target::Command(r.target.clone())),
        Control::Check(c) => action_target(&c.action),
        Control::Stepper(s) => action_target(&s.action),
        Control::Slider(s) => action_target(&s.action),
        Control::Toggle(t) => action_target(&t.action),
        _ => None,
    }
}

/// A line's keyboard shortcut ("" none).
pub fn key_of_line(content: &LineContent) -> String {
    match content {
        LineContent::Button(b) => b.look.key.clone(),
        LineContent::Open(o) => o.look.key.clone(),
        _ => String::new(),
    }
}

/// A control's keyboard shortcut ("" none).
pub fn key_of(control: &Control) -> String {
    match control {
        Control::Button(b) => b.look.key.clone(),
        Control::Open(o) => o.look.key.clone(),
        _ => String::new(),
    }
}

/// The words a control shows: an input's or a date's value, a select's chosen option, a link's
/// label or page, a button's, a check's or a menu's label, a text's text.
pub fn shown_text(control: &Control) -> String {
    match control {
        Control::Input(i) => i.value.clone(),
        Control::DateField(d) => d.value.clone(),
        Control::Select(s) => usize::try_from(s.selected)
            .ok()
            .and_then(|i| s.options.get(i))
            .map(|o| o.label.clone())
            .unwrap_or_default(),
        Control::Link(l) => {
            if l.label.is_empty() {
                l.target.page.clone()
            } else {
                l.label.clone()
            }
        }
        Control::Button(b) => b.label.clone(),
        Control::Open(o) => o.label.clone(),
        Control::Run(r) => r.label.clone(),
        Control::MenuButton(m) => m.label.clone(),
        Control::Check(c) => c.label.clone(),
        Control::Text(t) => t.text.clone(),
        _ => String::new(),
    }
}

/// The menu a control opens: a check's, a "⋯"'s items, a select's options (each the action with
/// the option's value; the chosen one ticked: "check").
pub fn menu_of(control: &Control) -> Menu {
    match control {
        Control::Check(c) => c.menu.clone(),
        Control::MenuButton(m) => m.items.clone(),
        Control::Select(select) if !select.action.name.is_empty() => {
            // A select's options are its menu: each calls the action with the option's value.
            select
                .options
                .iter()
                .enumerate()
                .map(|(i, option)| {
                    let mut action = select.action.clone();
                    action.args.insert("value".into(), option.value.clone());
                    MenuItem {
                        label: option.label.clone(),
                        icon: if i as i64 == select.selected {
                            "check".into()
                        } else {
                            String::new()
                        },
                        target: Target::Action(action),
                    }
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// A slider's value on its step's grid from its min, within min and max.
pub fn snapped(slider: &Slider, value: f64) -> f64 {
    let value = if value.is_finite() { value } else { slider.min };
    let on_grid = slider.min
        + ((value.clamp(slider.min, slider.max) - slider.min) / slider.step).round() * slider.step;
    on_grid.clamp(slider.min, slider.max)
}

// ---- Numbers -----------------------------------------------------------------------------------------

/// A number as a view shows it: at most two decimals, a decimal comma when `comma` ("82,5").
pub fn format_number(value: f64, comma: bool) -> String {
    if !value.is_finite() {
        return String::new();
    }
    let mut s = brulion_qt::number_f(value, 2);
    while s.contains('.') && (s.ends_with('0') || s.ends_with('.')) {
        s.pop();
    }
    if s == "-0" {
        s = "0".into();
    }
    if comma { s.replace('.', ",") } else { s }
}

fn without_spaces(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// ASCII digits with at most one '.' among them, at least one digit.
fn is_decimal(t: &str) -> bool {
    let (mut digits, mut points) = (0, 0);
    for c in t.chars() {
        if c == '.' {
            points += 1;
        } else if c.is_ascii_digit() {
            digits += 1;
        } else {
            return false;
        }
    }
    digits > 0 && points <= 1
}

/// A number typed into a stepper or a form's field: digits with one decimal comma or point
/// ("82,5", "82.5", ",5", "100."), spaces anywhere, the field's own `unit` after it ("82,5 kg",
/// "82,5KG"). `None` for anything else: empty text, a sign, an exponent, "inf", other words.
pub fn parse_number(text: &str, unit: &str) -> Option<f64> {
    // Spaces go (a keyboard's "82, 5", a thousands' space), then the unit the field shows anyway.
    let mut t = without_spaces(text);
    let u = without_spaces(unit);
    if !u.is_empty()
        && brulion_util::strings::utf16_len(&t) > brulion_util::strings::utf16_len(&u)
        && brulion_qt::ends_with_ignoring_case(&t, &u)
    {
        let keep = t.chars().count() - u.chars().count();
        t = t.chars().take(keep).collect();
    }
    // Digits and one decimal separator, nothing else: no sign (a stepper never goes below 0), no
    // exponent, no "inf" — what toDouble() would take as well.
    t = t.replace(',', ".");
    if !is_decimal(&t) {
        return None;
    }
    if t.starts_with('.') {
        t.insert(0, '0');
    }
    if t.ends_with('.') {
        t.pop();
    }
    let value: f64 = t.parse().ok()?;
    value.is_finite().then_some(value)
}

/// One step up (`direction > 0`) or down from `value` onto the step's grid, never below 0: 31
/// with a step of 2,5 goes to 32,5 or 30, 30 to 32,5 or 27,5. A step of 0 or less (or not
/// finite) is 1.
pub fn step_number(value: f64, step: f64, direction: i32) -> f64 {
    let step = if step.is_finite() && step > 0.0 {
        step
    } else {
        1.0
    };
    let value = if value.is_finite() { value } else { 0.0 };
    // The value's place on the step's grid; one on it — up to the rounding of binary fractions
    // (0,1 × 3) — is a whole number of steps, one between two grid values goes to the next of
    // them.
    let mut steps = value / step;
    let nearest = steps.round();
    if (steps - nearest).abs() < 1e-6 {
        steps = nearest;
    }
    let next = if direction < 0 {
        (steps.ceil() - 1.0) * step
    } else {
        (steps.floor() + 1.0) * step
    };
    next.max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{vmap, vtext};

    #[test]
    fn numbers_as_a_view_shows_them() {
        assert_eq!(format_number(82.5, true), "82,5");
        assert_eq!(format_number(3.0, false), "3");
        assert_eq!(format_number(-0.001, false), "0");
        assert_eq!(format_number(f64::NAN, false), "");
        assert_eq!(parse_number("82,5 kg", "kg"), Some(82.5));
        assert_eq!(parse_number(",5", ""), Some(0.5));
        assert_eq!(parse_number("100.", ""), Some(100.0));
        assert_eq!(parse_number("-1", ""), None);
        assert_eq!(parse_number("1e3", ""), None);
        assert_eq!(step_number(31.0, 2.5, 1), 32.5);
        assert_eq!(step_number(30.0, 2.5, -1), 27.5);
    }

    #[test]
    fn a_column_of_cards_and_rows() {
        let node = vmap([
            ("type", vtext("column")),
            (
                "children",
                Variant::List(vec![
                    vmap([("type", vtext("heading")), ("text", vtext("Dziś"))]),
                    vmap([
                        ("type", vtext("card")),
                        (
                            "children",
                            Variant::List(vec![
                                vmap([("type", vtext("text")), ("text", vtext("a"))]),
                                vmap([("type", vtext("text")), ("text", vtext("b"))]),
                            ]),
                        ),
                    ]),
                    vmap([("type", vtext("zupełnie nieznany"))]),
                ]),
            ),
        ]);
        let lines = parse_view(&node.to_map());
        assert_eq!(lines.len(), 3);
        assert_eq!(line_kind_name(&lines[0].content), "heading");
        assert_eq!(lines[1].card, CardPart::First);
        assert_eq!(lines[2].card, CardPart::Last);
    }

    #[test]
    fn builtin_slot_parsing_and_validation() {
        assert_eq!(MAX_WRAP_DEPTH, 4);
        let long_fallback = format!("Zażółć gęślą jaźń {}", "ą".repeat(250));
        let node = vmap([
            ("type", vtext("column")),
            (
                "children",
                Variant::List(vec![
                    vmap([
                        ("type", vtext("builtinSlot")),
                        ("slot", vtext("page.footer")),
                        ("fallback", vtext("  Stopka\nnotatki\tąćęłńóśźż  ")),
                    ]),
                    vmap([
                        ("type", vtext("builtinSlot")),
                        ("slot", vtext("agents.toolCard")),
                        ("fallback", vtext(&long_fallback)),
                    ]),
                    // Empty slot rejected
                    vmap([("type", vtext("builtinSlot")), ("slot", vtext("   "))]),
                    // Invalid characters rejected (no spaces, slashes, HTML)
                    vmap([
                        ("type", vtext("builtinSlot")),
                        ("slot", vtext("page/footer<script>")),
                    ]),
                    // Over 128 chars rejected
                    vmap([
                        ("type", vtext("builtinSlot")),
                        ("slot", vtext("a".repeat(129))),
                    ]),
                ]),
            ),
        ]);
        let lines = parse_view(&node.to_map());
        assert_eq!(lines.len(), 2);
        assert_eq!(line_kind_name(&lines[0].content), "builtinSlot");
        assert_eq!(
            lines[0].content,
            LineContent::BuiltinSlot(BuiltinSlot {
                slot: "page.footer".into(),
                fallback: "Stopka notatki ąćęłńóśźż".into(),
            })
        );
        match &lines[1].content {
            LineContent::BuiltinSlot(b) => {
                assert_eq!(b.slot, "agents.toolCard");
                assert_eq!(brulion_util::strings::utf16_len(&b.fallback), 200);
                assert!(b.fallback.starts_with("Zażółć gęślą jaźń"));
            }
            other => panic!("expected BuiltinSlot, got {other:?}"),
        }
    }
}
