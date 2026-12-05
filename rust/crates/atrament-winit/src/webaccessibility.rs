//! The semantic tree as the page's hidden DOM (`web/webaccessibility.h`, ported): the browser's
//! screen readers (NVDA, JAWS, VoiceOver, TalkBack in Chrome, Orca) read the page's DOM, and no
//! AccessKit adapter exists for it, so every node becomes an element with its ARIA role, name,
//! states and place over the canvas, and their clicks and focus come back as accessibility
//! actions (`web.rs` keeps the elements). The pure half, compiled and tested natively: the rows the
//! page mirrors, the C++'s snapshot text of them (the oracle's format), node ids as the DOM keeps
//! them.

use atrament_ui::{AccessNodeId, AccessibilityNode, AccessibilityTree, Role};

/// The ARIA role of a node; empty for static text (the text itself) and for a node of no role.
pub fn aria_role(role: Role) -> &'static str {
    match role {
        Role::None | Role::Text => "",
        Role::Window => "application",
        Role::Group | Role::ScrollView => "group",
        Role::Button => "button",
        Role::CheckBox => "checkbox",
        Role::RadioButton => "radio",
        Role::Switch => "switch",
        Role::Link => "link",
        Role::Heading => "heading",
        Role::TextInput => "textbox",
        Role::List => "list",
        Role::ListItem => "listitem",
        Role::Image => "img",
        Role::TabList => "tablist",
        Role::Tab => "tab",
        Role::MenuItem => "menuitem",
        Role::Separator => "separator",
        Role::ProgressBar => "progressbar",
        Role::Slider => "slider",
        Role::Dialog => "dialog",
        Role::Table => "table",
        Role::Row => "row",
        Role::Cell => "cell",
        Role::ColumnHeader => "columnheader",
    }
}

/// One node as the page shows it: bounds in window px, rounded.
#[derive(Clone, Debug, PartialEq)]
pub struct DomRow {
    /// `dom_node_id`s; the root's parent empty.
    pub id: String,
    pub parent: String,
    pub role: &'static str,
    /// One letter each: f focusable, F focused, s selectable, S selected, c checkable, C checked,
    /// m mixed, d disabled, e expandable, E expanded, t editable, M multiline, p password,
    /// o offscreen, r a range.
    pub flags: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// A heading's (0: none).
    pub level: i32,
    /// A range's value, minimum and maximum.
    pub range: Option<(f32, f32, f32)>,
    pub name: String,
    pub value: String,
}

impl DomRow {
    pub fn has(&self, flag: char) -> bool {
        self.flags.contains(flag)
    }
}

fn flags_of(n: &AccessibilityNode) -> String {
    let s = &n.states;
    [
        (s.focusable, 'f'),
        (s.focused, 'F'),
        (s.selectable, 's'),
        (s.selected, 'S'),
        (s.checkable, 'c'),
        (s.checked, 'C'),
        (s.mixed, 'm'),
        (s.disabled, 'd'),
        (s.expandable, 'e'),
        (s.expanded, 'E'),
        (s.editable, 't'),
        (s.multiline, 'M'),
        (s.password, 'p'),
        (s.offscreen, 'o'),
        (n.range.is_some(), 'r'),
    ]
    .into_iter()
    .filter_map(|(on, c)| on.then_some(c))
    .collect()
}

/// The tree's nodes in pre-order (a parent before its children).
pub fn dom_rows(tree: &AccessibilityTree) -> Vec<DomRow> {
    tree.nodes()
        .iter()
        .map(|n| DomRow {
            id: dom_node_id(n.id),
            parent: tree
                .parent_of(n)
                .map(|p| dom_node_id(p.id))
                .unwrap_or_default(),
            role: aria_role(n.role),
            flags: flags_of(n),
            x: n.bounds.left().round(),
            y: n.bounds.top().round(),
            width: n.bounds.width().round(),
            height: n.bounds.height().round(),
            level: n.level,
            range: n.range.map(|r| (r.value, r.min, r.max)),
            name: n.name.clone(),
            value: n.value.clone(),
        })
        .collect()
}

/// A number as the C++'s `std::to_chars` of it rounded to hundredths ("40.5", "100", "-3").
fn number(v: f32) -> String {
    let r = (f64::from(v) * 100.0).round() / 100.0;
    if r == 0.0 {
        return "0".into();
    }
    format!("{r}")
}

fn escaped(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
}

/// The C++'s snapshot (`domSnapshot`): one line per row (`\n` after each), its fields separated
/// by tabs, a field's own tab, newline and backslash written as `\t`, `\n`, `\\`:
///
///   id  parent  role  flags  x  y  width  height  level  value-now  min  max  name  value
pub fn dom_snapshot(tree: &AccessibilityTree) -> String {
    let mut out = String::new();
    for r in dom_rows(tree) {
        let (now, min, max) = match r.range {
            Some((v, a, b)) => (number(v), number(a), number(b)),
            None => Default::default(),
        };
        let fields = [
            r.id,
            r.parent,
            r.role.to_string(),
            r.flags,
            number(r.x),
            number(r.y),
            number(r.width),
            number(r.height),
            number(r.level as f32),
            now,
            min,
            max,
        ];
        out.push_str(&fields.join("\t"));
        out.push('\t');
        escaped(&mut out, &r.name);
        out.push('\t');
        escaped(&mut out, &r.value);
        out.push('\n');
    }
    out
}

/// A node's id as the DOM keeps it: hexadecimal (a JavaScript number has 53 bits).
pub fn dom_node_id(id: AccessNodeId) -> String {
    format!("{id:x}")
}

/// The id back; none for anything else (not ASCII hexadecimal, longer than 16 digits, 0).
pub fn node_id_from_dom(text: &str) -> Option<AccessNodeId> {
    if text.is_empty() || text.len() > 16 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    AccessNodeId::from_str_radix(text, 16)
        .ok()
        .filter(|&id| id != 0)
}

/// Where each row's element goes: the elements are absolutely placed inside their parent's
/// element (the root's inside the page's layer at 0, 0), so a row's left and top are relative to
/// its parent row's (`x`, `y` of the row before it with that id).
pub fn relative_origin(rows: &[DomRow], index: usize) -> (f32, f32) {
    let r = &rows[index];
    if r.parent.is_empty() {
        return (0.0, 0.0);
    }
    rows[..index]
        .iter()
        .rev()
        .find(|p| p.id == r.parent)
        .map_or((0.0, 0.0), |p| (p.x, p.y))
}

/// The ARIA attributes of a row's element (name, value: none removes the attribute), as the
/// C++'s page script sets them: static text is its text (`None` for "aria-label" then: the
/// element's text content is the name), any other node is named by its label; a field's text is
/// `data-value` (a screen reader reads it from the textarea that takes its text).
pub fn aria_attributes(r: &DomRow) -> Vec<(&'static str, Option<String>)> {
    let has = |c| r.has(c);
    let s = |v: &str| (!v.is_empty()).then(|| v.to_string());
    let textbox = r.role == "textbox";
    let range = r.range;
    vec![
        ("role", s(r.role)),
        (
            "aria-label",
            if r.role.is_empty() { None } else { s(&r.name) },
        ),
        ("aria-level", (r.level != 0).then(|| r.level.to_string())),
        (
            "aria-checked",
            has('c').then(|| {
                if has('m') {
                    "mixed"
                } else if has('C') {
                    "true"
                } else {
                    "false"
                }
                .to_string()
            }),
        ),
        (
            "aria-selected",
            has('s').then(|| if has('S') { "true" } else { "false" }.to_string()),
        ),
        ("aria-disabled", has('d').then(|| "true".to_string())),
        (
            "aria-expanded",
            has('e').then(|| if has('E') { "true" } else { "false" }.to_string()),
        ),
        ("aria-multiline", has('M').then(|| "true".to_string())),
        (
            "aria-readonly",
            (textbox && !has('t')).then(|| "true".to_string()),
        ),
        ("aria-valuenow", range.map(|(v, _, _)| number(v))),
        ("aria-valuemin", range.map(|(_, a, _)| number(a))),
        ("aria-valuemax", range.map(|(_, _, b)| number(b))),
        ("aria-valuetext", if textbox { None } else { s(&r.value) }),
        ("data-value", if textbox { s(&r.value) } else { None }),
        ("tabindex", has('f').then(|| "-1".to_string())),
    ]
}
