//! Accessibility (`ui/accessibility.h`, docs/ATRAMENT.md D13): while an assistive technology
//! listens, every frame's paint also builds a semantic tree — nodes with a role, a name, a value,
//! states, actions and bounds — that a platform bridge exposes (AccessKit, accesskit.rs). Elements
//! describe themselves:
//!
//! ```ignore
//! div().id("save").on_click(…).child("Zapisz")          // a button named "Zapisz" (its text)
//! div().role(Role::Heading).aria_level(1).child("Notatki")
//! div().id("done").checked(done).on_click(…)             // a checkbox
//! div().aria_hidden(true).child("✏")                     // decoration: nothing in the tree
//! ```
//!
//! Nodes are known across frames by the path of element ids of the element that made them (as
//! element state is), so a screen reader follows a node from frame to frame. Nothing of it is
//! built while `Window::accessibility_enabled()` is false. Actions from an assistive technology
//! (`Window::perform_accessibility_action`) reach the element's own listeners, as input does.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::Arc;

use atrament_base::{Color, Point, Rect, Size, TextRange, hash_combine};
use atrament_text::{FontCollection, FontStyle, FontWeight, LaidOutRun, NO_FACE, TextLayout};

use crate::app::App;
use crate::div::ScrollState;
use crate::platform::Selection;
use crate::style::TextPaintStyle;
use crate::window::Window;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Role {
    /// No node of its own: what is inside belongs to the nearest node around it.
    #[default]
    None,
    Window,
    Group,
    Button,
    CheckBox,
    RadioButton,
    Switch,
    Link,
    /// Static text.
    Text,
    Heading,
    TextInput,
    List,
    ListItem,
    Image,
    ScrollView,
    TabList,
    Tab,
    MenuItem,
    Separator,
    ProgressBar,
    Slider,
    Dialog,
    Table,
    Row,
    Cell,
    ColumnHeader,
}

impl Role {
    /// Roles named by the text inside them, as on the web (a button's name is its label); the
    /// text of any other node becomes static text nodes under it.
    pub fn takes_name_from_content(self) -> bool {
        matches!(
            self,
            Role::Button
                | Role::CheckBox
                | Role::RadioButton
                | Role::Switch
                | Role::Link
                | Role::Heading
                | Role::ListItem
                | Role::Tab
                | Role::MenuItem
                | Role::Cell
                | Role::ColumnHeader
        )
    }

    /// "button", "textInput", … (tests, dumps).
    pub fn name(self) -> &'static str {
        match self {
            Role::None => "none",
            Role::Window => "window",
            Role::Group => "group",
            Role::Button => "button",
            Role::CheckBox => "checkBox",
            Role::RadioButton => "radioButton",
            Role::Switch => "switch",
            Role::Link => "link",
            Role::Text => "text",
            Role::Heading => "heading",
            Role::TextInput => "textInput",
            Role::List => "list",
            Role::ListItem => "listItem",
            Role::Image => "image",
            Role::ScrollView => "scrollView",
            Role::TabList => "tabList",
            Role::Tab => "tab",
            Role::MenuItem => "menuItem",
            Role::Separator => "separator",
            Role::ProgressBar => "progressBar",
            Role::Slider => "slider",
            Role::Dialog => "dialog",
            Role::Table => "table",
            Role::Row => "row",
            Role::Cell => "cell",
            Role::ColumnHeader => "columnHeader",
        }
    }
}

/// A live region: a change of what it says is announced — politely, or at once (assertive).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Live {
    #[default]
    Off,
    Polite,
    Assertive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AccessibilityAction {
    /// Press / activate (toggles a checkbox).
    Click,
    Focus,
    /// A slider's step up.
    Increment,
    Decrement,
    /// Scrolls the containers around the node until it is visible.
    ScrollIntoView,
    /// A page further in a scrolling node.
    ScrollForward,
    ScrollBackward,
    /// A text input's whole text, a slider's number.
    SetValue,
    /// A text input's selection / caret.
    SetSelection,
    /// A range of a text input's text.
    ReplaceText,
    /// A scrolling node's content to an offset.
    ScrollTo,
}

impl AccessibilityAction {
    pub const ALL: [AccessibilityAction; 11] = [
        AccessibilityAction::Click,
        AccessibilityAction::Focus,
        AccessibilityAction::Increment,
        AccessibilityAction::Decrement,
        AccessibilityAction::ScrollIntoView,
        AccessibilityAction::ScrollForward,
        AccessibilityAction::ScrollBackward,
        AccessibilityAction::SetValue,
        AccessibilityAction::SetSelection,
        AccessibilityAction::ReplaceText,
        AccessibilityAction::ScrollTo,
    ];
    pub const fn bit(self) -> u16 {
        1 << self as u16
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AccessibilityStates {
    pub focusable: bool,
    pub focused: bool,
    pub selectable: bool,
    pub selected: bool,
    pub checkable: bool,
    pub checked: bool,
    /// A checkbox neither checked nor unchecked.
    pub mixed: bool,
    pub disabled: bool,
    pub expandable: bool,
    pub expanded: bool,
    pub editable: bool,
    pub multiline: bool,
    pub password: bool,
    /// Outside the visible part (scrolled away).
    pub offscreen: bool,
}

/// A number (sliders, progress bars).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AccessibilityRange {
    pub value: f32,
    pub min: f32,
    pub max: f32,
    /// 0: none.
    pub step: f32,
}

/// What an assistive technology asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct AccessibilityActionRequest {
    pub action: AccessibilityAction,
    /// SetValue, ReplaceText.
    pub text: String,
    /// ReplaceText: the range replaced; SetSelection: anchor = start, focus = end (UTF-8 bytes).
    pub range: TextRange,
    /// SetValue of a range.
    pub number: f32,
    /// ScrollTo: the content's offset.
    pub offset: Point,
}

impl AccessibilityActionRequest {
    pub fn new(action: AccessibilityAction) -> Self {
        AccessibilityActionRequest {
            action,
            text: String::new(),
            range: TextRange::default(),
            number: 0.0,
            offset: Point::default(),
        }
    }
}

/// 0: none.
pub type AccessNodeId = u64;

pub type AccessibilityHandler =
    Rc<dyn Fn(&AccessibilityActionRequest, &mut Window, &mut App) -> bool>;

#[derive(Clone, Default)]
pub struct AccessibilityNode {
    pub id: AccessNodeId,
    pub role: Role,
    pub states: AccessibilityStates,
    /// `AccessibilityAction::bit()`s.
    pub actions: u16,
    pub name: String,
    pub description: String,
    /// A text input's text, a slider's value as text.
    pub value: String,
    /// A value's words as a screen reader says them (a slider's "100 %").
    pub value_text: String,
    /// A pane's title: announced when it appears or changes.
    pub pane_title: String,
    pub live: Live,
    /// Window logical px.
    pub bounds: Rect,
    /// A heading's 1–6.
    pub level: i32,
    /// A list's row: its index; a list: the number of its rows (-1: none).
    pub row_index: i64,
    pub row_count: i64,
    pub range: Option<AccessibilityRange>,
    /// A text input's selection; the caret is its focus.
    pub selection: Selection,
    /// Text laid out in this frame (character rectangles, hit tests), at `text_origin`.
    pub text_layout: Option<Arc<TextLayout>>,
    /// How its runs are painted, by `LaidOutRun::style_index`.
    pub text_styles: Vec<TextPaintStyle>,
    pub text_origin: Point,
    pub scrolls: bool,
    pub scroll_x: bool,
    pub scroll_y: bool,
    pub scroll_offset: Point,
    pub scroll_content: Size,
    pub scroll_viewport: Rect,
    // --- the tree (set by the builder)
    pub tree_index: usize,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub index_in_parent: usize,
    pub scroll_ancestor: Option<usize>,
    // --- the element's
    /// Runs the element's listeners for an action; whether it did.
    pub handler: Option<AccessibilityHandler>,
    pub scroll_state: Option<Rc<RefCell<ScrollState>>>,
    /// Text inside is appended to the name.
    pub name_from_content: bool,
    /// A list's row: the row's root element describes it.
    pub adoptable: bool,
}

impl std::fmt::Debug for AccessibilityNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccessibilityNode")
            .field("id", &self.id)
            .field("role", &self.role)
            .field("name", &self.name)
            .field("bounds", &self.bounds)
            .finish()
    }
}

impl AccessibilityNode {
    pub fn new(role: Role) -> Self {
        AccessibilityNode {
            role,
            row_index: -1,
            row_count: -1,
            ..Default::default()
        }
    }
    pub fn has_action(&self, a: AccessibilityAction) -> bool {
        self.actions & a.bit() != 0
    }
}

/// What a screen reader is told of a node's text at one offset: the font as the run's face names
/// it, its size, and the paint's colour, underline and strike-through; `range` is the text around
/// the offset with the same attributes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextAttributes {
    pub range: TextRange,
    pub family: String,
    pub font_size: f32,
    pub weight: FontWeight,
    pub style: FontStyle,
    pub color: Color,
    pub underline: bool,
    pub strikethrough: bool,
}

fn attributes_of(
    node: &AccessibilityNode,
    fonts: &FontCollection,
    run: &LaidOutRun,
) -> TextAttributes {
    let mut a = TextAttributes {
        range: TextRange::new(run.start, run.end),
        font_size: run.font_size,
        ..Default::default()
    };
    if run.face != NO_FACE {
        let face = fonts.face_info(run.face);
        a.family.clone_from(&face.family);
        a.weight = face.weight;
        a.style = face.style;
    }
    let paint = node
        .text_styles
        .get((run.style_index as usize).min(node.text_styles.len().saturating_sub(1)))
        .copied()
        .unwrap_or_default();
    a.color = paint.color;
    a.underline = paint.underline.is_some();
    a.strikethrough = paint.strikethrough;
    a
}

fn same_look(a: &TextAttributes, b: &TextAttributes) -> bool {
    a.family == b.family
        && a.font_size == b.font_size
        && a.weight == b.weight
        && a.style == b.style
        && a.color == b.color
        && a.underline == b.underline
        && a.strikethrough == b.strikethrough
}

/// The attributes of `node`'s text at `offset` (clamped into its text).
pub fn text_attributes_at(
    node: &AccessibilityNode,
    fonts: &FontCollection,
    offset: usize,
) -> TextAttributes {
    let Some(layout) = &node.text_layout else {
        return TextAttributes::default();
    };
    let runs = layout.runs();
    let Some(last) = runs.last() else {
        return TextAttributes::default();
    };
    let at = offset.min(last.end.saturating_sub(1));
    let index = runs.partition_point(|r| r.end <= at).min(runs.len() - 1);
    let mut a = attributes_of(node, fonts, &runs[index]);
    let mut k = index;
    while k > 0 && same_look(&a, &attributes_of(node, fonts, &runs[k - 1])) {
        a.range.start = runs[k - 1].start;
        k -= 1;
    }
    for r in &runs[index + 1..] {
        if !same_look(&a, &attributes_of(node, fonts, r)) {
            break;
        }
        a.range.end = r.end;
    }
    a
}

/// The tree of one frame, its nodes in pre-order.
#[derive(Default)]
pub struct AccessibilityTree {
    nodes: Vec<AccessibilityNode>,
    /// (id, index), sorted.
    by_id: Vec<(AccessNodeId, usize)>,
    focused: Option<usize>,
}

impl std::fmt::Debug for AccessibilityTree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.dump())
    }
}

impl AccessibilityTree {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    pub fn root(&self) -> Option<&AccessibilityNode> {
        self.nodes.first()
    }
    pub fn node(&self, index: usize) -> Option<&AccessibilityNode> {
        self.nodes.get(index)
    }
    pub fn node_mut(&mut self, index: usize) -> Option<&mut AccessibilityNode> {
        self.nodes.get_mut(index)
    }
    pub fn nodes(&self) -> &[AccessibilityNode] {
        &self.nodes
    }
    pub fn find(&self, id: AccessNodeId) -> Option<&AccessibilityNode> {
        let i = self.by_id.binary_search_by(|e| e.0.cmp(&id)).ok()?;
        self.nodes.get(self.by_id[i].1)
    }
    pub fn parent_of(&self, n: &AccessibilityNode) -> Option<&AccessibilityNode> {
        n.parent.and_then(|p| self.nodes.get(p))
    }
    pub fn child(&self, n: &AccessibilityNode, i: usize) -> Option<&AccessibilityNode> {
        n.children.get(i).and_then(|&c| self.nodes.get(c))
    }
    pub fn focused(&self) -> Option<&AccessibilityNode> {
        self.focused.and_then(|i| self.nodes.get(i))
    }
    /// The first node with `role` and `name` (tests).
    pub fn find_by(&self, role: Role, name: &str) -> Option<&AccessibilityNode> {
        self.nodes.iter().find(|n| n.role == role && n.name == name)
    }

    /// The deepest node whose bounds hold the point (window px), topmost first.
    pub fn hit_test(&self, p: Point) -> Option<&AccessibilityNode> {
        let mut at = self.root()?;
        if !at.bounds.contains(p) {
            return None;
        }
        loop {
            let next = at
                .children
                .iter()
                .rev()
                .map(|&c| &self.nodes[c])
                .find(|n| n.bounds.contains(p) && !n.states.offscreen);
            match next {
                Some(n) => at = n,
                None => return Some(at),
            }
        }
    }

    // --- building (the window, during paint)

    pub fn clear(&mut self) {
        self.nodes.clear();
        self.by_id.clear();
        self.focused = None;
    }

    pub fn add(&mut self, mut node: AccessibilityNode, parent: Option<usize>) -> usize {
        let index = self.nodes.len();
        node.tree_index = index;
        node.parent = parent;
        if let Some(p) = parent.and_then(|p| self.nodes.get_mut(p)) {
            node.index_in_parent = p.children.len();
            p.children.push(index);
            node.scroll_ancestor = if p.scrolls {
                Some(p.tree_index)
            } else {
                p.scroll_ancestor
            };
        }
        self.nodes.push(node);
        index
    }

    pub fn finish(&mut self) {
        // Ids are unique: a second node with an id (an element painted twice) gets one made from
        // it and its rank, so it still stays the same across frames.
        self.by_id = self.nodes.iter().map(|n| (n.id, n.tree_index)).collect();
        self.by_id.sort_unstable();
        let mut renamed = false;
        let mut i = 0;
        while i < self.by_id.len() {
            let mut j = i + 1;
            while j < self.by_id.len() && self.by_id[j].0 == self.by_id[i].0 {
                let n = &mut self.nodes[self.by_id[j].1];
                n.id = hash_combine(n.id, (j - i) as u64) | 1;
                self.by_id[j].0 = n.id;
                renamed = true;
                j += 1;
            }
            i = j;
        }
        if renamed {
            self.by_id.sort_unstable();
        }
        // The deepest: an inner element tracking the same focus.
        self.focused = self.nodes.iter().rposition(|n| n.states.focused);
    }

    /// An indented outline, one node per line: `button "Zapisz" [focusable]`.
    pub fn dump(&self) -> String {
        let mut out = String::new();
        for n in &self.nodes {
            let mut depth = 0;
            let mut p = n.parent;
            while let Some(i) = p {
                depth += 1;
                p = self.nodes[i].parent;
            }
            out.push_str(&"  ".repeat(depth));
            out.push_str(n.role.name());
            append_texts(&mut out, n);
            append_place(&mut out, n);
            append_states(&mut out, &n.states);
            out.push('\n');
        }
        out
    }
}

fn escaped(s: &str) -> String {
    s.replace('\n', "\\n")
}

fn number(v: f64) -> String {
    // printf's %g for the numbers dumps show (levels, rows, slider values).
    if v == v.trunc() && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn append_field(out: &mut String, before: &str, text: &str, after: &str) {
    if !text.is_empty() {
        out.push_str(before);
        out.push_str(&escaped(text));
        out.push_str(after);
    }
}

fn append_texts(out: &mut String, n: &AccessibilityNode) {
    if n.level > 0 {
        let _ = write!(out, " {}", n.level);
    }
    append_field(out, " \"", &n.name, "\"");
    append_field(out, " = \"", &n.value, "\"");
    if let Some(r) = n.range {
        let _ = write!(out, " = {}", number(r.value as f64));
    }
    append_field(out, " valueText=\"", &n.value_text, "\"");
    append_field(out, " (", &n.description, ")");
    append_field(out, " paneTitle=\"", &n.pane_title, "\"");
}

fn append_place(out: &mut String, n: &AccessibilityNode) {
    if n.row_index >= 0 {
        let _ = write!(out, " #{}", n.row_index);
    }
    if n.row_count >= 0 {
        let _ = write!(out, " of {}", n.row_count);
    }
    if n.live != Live::Off {
        out.push_str(if n.live == Live::Assertive {
            " live=assertive"
        } else {
            " live=polite"
        });
    }
}

fn append_states(out: &mut String, s: &AccessibilityStates) {
    let flags = [
        (s.focusable, "focusable"),
        (s.focused, "focused"),
        (s.selected, "selected"),
        (s.checkable && !s.checked && !s.mixed, "unchecked"),
        (s.checked, "checked"),
        (s.mixed, "mixed"),
        (s.disabled, "disabled"),
        (s.expandable && s.expanded, "expanded"),
        (s.expandable && !s.expanded, "collapsed"),
        (s.editable, "editable"),
        (s.multiline, "multiline"),
        (s.password, "password"),
        (s.offscreen, "offscreen"),
    ];
    let on: Vec<&str> = flags.iter().filter(|f| f.0).map(|f| f.1).collect();
    if !on.is_empty() {
        let _ = write!(out, " [{}]", on.join(", "));
    }
}

fn append_spoken(out: &mut String, s: &str) {
    if s.is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push(' ');
    }
    out.push_str(s);
}

fn append_spoken_tree(tree: &AccessibilityTree, n: &AccessibilityNode, out: &mut String) {
    append_spoken(out, &n.name);
    append_spoken(
        out,
        if n.value_text.is_empty() {
            &n.value
        } else {
            &n.value_text
        },
    );
    for &c in &n.children {
        append_spoken_tree(tree, &tree.nodes[c], out);
    }
}

/// What a node says: its name, its value's words (else its value) and what the nodes inside say,
/// in order, with spaces between (a live region's announcement).
pub fn spoken_text(tree: &AccessibilityTree, node: &AccessibilityNode) -> String {
    let mut out = String::new();
    append_spoken_tree(tree, node, &mut out);
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessibilityEventType {
    /// A node whose parent was there before (the root of what was inserted).
    Added,
    /// A node whose parent is still there (the root of what went).
    Removed,
    ChildrenChanged,
    /// `node` has the focus now (0: nothing in the window has).
    Focus,
    NameChanged,
    DescriptionChanged,
    /// `old_text` → the node's value.
    ValueChanged,
    SelectionChanged,
    /// `changed` says which.
    StateChanged,
    RoleChanged,
    /// Only for the focused node.
    BoundsChanged,
    ScrollChanged,
    /// A tree after none (accessibility was just turned on): read everything again.
    TreeReset,
    /// A live region says something else.
    LiveChanged,
    /// A pane's title appeared or is another one.
    PaneChanged,
}

/// A change between two frames' trees, for the platform's bridge.
#[derive(Clone, Debug, PartialEq)]
pub struct AccessibilityEvent {
    pub kind: AccessibilityEventType,
    pub node: AccessNodeId,
    /// Added, Removed.
    pub parent: AccessNodeId,
    /// StateChanged: the states that differ.
    pub changed: AccessibilityStates,
    /// ValueChanged.
    pub old_text: String,
}

fn event(
    kind: AccessibilityEventType,
    node: AccessNodeId,
    parent: AccessNodeId,
) -> AccessibilityEvent {
    AccessibilityEvent {
        kind,
        node,
        parent,
        changed: AccessibilityStates::default(),
        old_text: String::new(),
    }
}

fn changed_states(a: &AccessibilityStates, b: &AccessibilityStates) -> AccessibilityStates {
    AccessibilityStates {
        focusable: a.focusable != b.focusable,
        focused: false, // reported as its own event
        selectable: a.selectable != b.selectable,
        selected: a.selected != b.selected,
        checkable: a.checkable != b.checkable,
        checked: a.checked != b.checked,
        mixed: a.mixed != b.mixed,
        disabled: a.disabled != b.disabled,
        expandable: a.expandable != b.expandable,
        expanded: a.expanded != b.expanded,
        editable: a.editable != b.editable,
        multiline: a.multiline != b.multiline,
        password: a.password != b.password,
        offscreen: a.offscreen != b.offscreen,
    }
}

fn same_children(
    before: &AccessibilityTree,
    a: &AccessibilityNode,
    after: &AccessibilityTree,
    b: &AccessibilityNode,
) -> bool {
    a.children.len() == b.children.len()
        && a.children
            .iter()
            .zip(&b.children)
            .all(|(&x, &y)| before.nodes[x].id == after.nodes[y].id)
}

/// The events that turn `before` into `after`.
pub fn diff_accessibility_trees(
    before: &AccessibilityTree,
    after: &AccessibilityTree,
    events: &mut Vec<AccessibilityEvent>,
) {
    use AccessibilityEventType as T;
    events.clear();
    let Some(root) = after.root() else {
        return;
    };
    if before.is_empty() {
        events.push(event(T::TreeReset, root.id, 0));
        if let Some(f) = after.focused() {
            events.push(event(T::Focus, f.id, 0));
        }
        return;
    }
    for a in &before.nodes {
        if after.find(a.id).is_some() {
            continue;
        }
        if let Some(p) = before.parent_of(a)
            && after.find(p.id).is_some()
        {
            events.push(event(T::Removed, a.id, p.id));
        }
    }
    for b in &after.nodes {
        let a = before.find(b.id);
        if let Some(a) = a {
            if a.role != b.role {
                events.push(event(T::RoleChanged, b.id, 0));
            }
            if a.name != b.name {
                events.push(event(T::NameChanged, b.id, 0));
            }
            if a.description != b.description {
                events.push(event(T::DescriptionChanged, b.id, 0));
            }
            if a.value != b.value || a.value_text != b.value_text || a.range != b.range {
                let mut e = event(T::ValueChanged, b.id, 0);
                e.old_text.clone_from(&a.value);
                events.push(e);
            }
            if b.role == Role::TextInput && a.selection != b.selection {
                events.push(event(T::SelectionChanged, b.id, 0));
            }
            let changed = changed_states(&a.states, &b.states);
            if changed != AccessibilityStates::default() {
                let mut e = event(T::StateChanged, b.id, 0);
                e.changed = changed;
                events.push(e);
            }
            if b.scrolls && a.scroll_offset != b.scroll_offset {
                events.push(event(T::ScrollChanged, b.id, 0));
            }
            if b.states.focused && a.bounds != b.bounds {
                events.push(event(T::BoundsChanged, b.id, 0));
            }
            if !same_children(before, a, after, b) {
                events.push(event(T::ChildrenChanged, b.id, 0));
            }
        } else if let Some(p) = after.parent_of(b)
            && before.find(p.id).is_some()
        {
            events.push(event(T::Added, b.id, p.id));
        }
        if !b.pane_title.is_empty() && a.is_none_or(|a| a.pane_title != b.pane_title) {
            events.push(event(T::PaneChanged, b.id, 0));
        }
        if let Some(a) = a
            && b.live != Live::Off
            && a.live != Live::Off
        {
            let now = spoken_text(after, b);
            if !now.is_empty() && now != spoken_text(before, a) {
                events.push(event(T::LiveChanged, b.id, 0));
            }
        }
    }
    let from = before.focused().map_or(0, |n| n.id);
    let to = after.focused().map_or(0, |n| n.id);
    if from != to {
        events.push(event(T::Focus, to, 0));
    }
}
