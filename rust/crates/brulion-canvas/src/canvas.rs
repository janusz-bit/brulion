//! The model and the file (`canvas.h`, `canvasfile.cpp`, `canvasfile_p.h`): [`read_canvas`] /
//! [`write_canvas`] — every key the model does not know kept as written, keys in their order, a
//! node or edge Brulion did not change written back byte for byte, the file's layout (Obsidian's
//! one node per line, a pretty-printed file, a BOM) kept; limits against huge or hostile files;
//! the clipboard's fragments.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::json::{JsonError, JsonValue, json_number, json_string, parse_json};

/// Largest canvas file read (UTF-16 units, as the C++ counts them; a canvas of a thousand cards is
/// some 200 KB).
pub const MAX_CANVAS_CHARS: usize = 16 * 1024 * 1024;
/// Most nodes read.
pub const MAX_NODES: usize = 10_000;
/// Most edges read.
pub const MAX_EDGES: usize = 20_000;
/// Coordinates and sizes beyond this are no position (a broken or hostile file): drawn clamped.
pub const COORDINATE_LIMIT: f64 = 10_000_000.0;

/// The node types of the spec (any other type is kept as read and drawn as a plain card).
pub const TEXT_TYPE: &str = "text";
pub const FILE_TYPE: &str = "file";
pub const LINK_TYPE: &str = "link";
pub const GROUP_TYPE: &str = "group";

/// One member of an object as written.
#[derive(Debug, Clone)]
pub struct Member {
    /// Whitespace before the key (after `{` or `,`).
    pub lead: String,
    /// The key token, quotes included.
    pub key_text: String,
    /// Decoded.
    pub key: String,
    /// From the key token to the value (`:`, `: `).
    pub sep: String,
    /// The value as written.
    pub value: String,
}

/// A node or an edge as read.
#[derive(Debug, Clone, Default)]
pub struct Origin {
    /// The object as written.
    pub source: String,
    pub members: Vec<Member>,
    /// Whitespace before its `}`.
    pub close: String,
    /// The node as read (its origin `None`), for a node.
    pub node: Option<Node>,
    /// The edge as read, for an edge.
    pub edge: Option<Edge>,
}

/// An array of the root (`nodes`, `edges`) as written.
#[derive(Debug, Clone, Default)]
pub struct ArraySpan {
    pub present: bool,
    /// Its `[`.
    pub from: usize,
    /// After its `]`.
    pub to: usize,
    /// The whitespace before each item.
    pub leads: Vec<String>,
    /// Before `]`.
    pub close: String,
}

/// What a canvas remembers of its file.
#[derive(Debug, Clone, Default)]
pub struct Layout {
    /// The file.
    pub text: String,
    pub nodes: ArraySpan,
    pub edges: ArraySpan,
    /// The whitespace before the root's `}`.
    pub root_close_from: usize,
    pub root_has_members: bool,
    /// The root's members' leading whitespace (the last one's).
    pub member_lead: String,
    /// `:` as the root writes it.
    pub member_sep: String,
}

/// One node. The fields hold what the file says (absent optional keys are ""), the origin what
/// was read — a node whose fields equal it is written back as it was.
#[derive(Debug, Clone, Default)]
pub struct Node {
    pub id: String,
    /// "text", "file", "link", "group", or another (kept).
    pub r#type: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// "" none, "1"–"6" a preset, "#rrggbb" ([`crate::color_hex`]).
    pub color: String,
    /// Text nodes: Markdown.
    pub text: String,
    /// File nodes: the vault path.
    pub file: String,
    /// File nodes: "#Heading", "#^block" ("" none).
    pub subpath: String,
    /// Link nodes.
    pub url: String,
    /// Groups.
    pub label: String,
    /// Groups: the vault path of a picture.
    pub background: String,
    /// Groups: "cover", "ratio", "repeat" ("" the default).
    pub background_style: String,
    /// As read (`None`: made here).
    pub origin: Option<Arc<Origin>>,
}

impl Node {
    pub fn is_text(&self) -> bool {
        self.r#type == TEXT_TYPE
    }
    pub fn is_file(&self) -> bool {
        self.r#type == FILE_TYPE
    }
    pub fn is_link(&self) -> bool {
        self.r#type == LINK_TYPE
    }
    pub fn is_group(&self) -> bool {
        self.r#type == GROUP_TYPE
    }

    /// Same fields (the origin is not compared).
    pub fn same_as(&self, o: &Node) -> bool {
        self.id == o.id
            && self.r#type == o.r#type
            && self.x == o.x
            && self.y == o.y
            && self.width == o.width
            && self.height == o.height
            && self.color == o.color
            && self.text == o.text
            && self.file == o.file
            && self.subpath == o.subpath
            && self.url == o.url
            && self.label == o.label
            && self.background == o.background
            && self.background_style == o.background_style
    }

    /// The fields differ from what was read (true for a node made here).
    pub fn changed(&self) -> bool {
        match self.origin.as_ref().and_then(|o| o.node.as_ref()) {
            Some(was) => !self.same_as(was),
            None => true,
        }
    }

    /// The node as the file has it, when that says more than the fields here (another program's
    /// keys); [`read_node`] reads it back.
    pub fn source_beyond_model(&self) -> Option<&str> {
        source_beyond(self.origin.as_deref(), |key| {
            NODE_KEYS.iter().any(|(known, _)| *known == key)
        })
    }
}

/// The object as written, when it has keys the model does not know.
fn source_beyond(origin: Option<&Origin>, known: impl Fn(&str) -> bool) -> Option<&str> {
    let origin = origin?;
    let beyond = origin.members.iter().any(|m| !known(&m.key));
    beyond.then_some(origin.source.as_str())
}

/// One edge (a connection between two nodes).
#[derive(Debug, Clone, Default)]
pub struct Edge {
    pub id: String,
    pub from_node: String,
    pub to_node: String,
    /// "" (absent: chosen when drawn), "top", "right", "bottom", "left".
    pub from_side: String,
    pub to_side: String,
    /// "" (absent: "none"), "none", "arrow".
    pub from_end: String,
    /// "" (absent: "arrow"), "none", "arrow".
    pub to_end: String,
    pub color: String,
    pub label: String,
    pub origin: Option<Arc<Origin>>,
}

impl Edge {
    pub fn same_as(&self, o: &Edge) -> bool {
        self.id == o.id
            && self.from_node == o.from_node
            && self.to_node == o.to_node
            && self.from_side == o.from_side
            && self.to_side == o.to_side
            && self.from_end == o.from_end
            && self.to_end == o.to_end
            && self.color == o.color
            && self.label == o.label
    }

    pub fn changed(&self) -> bool {
        match self.origin.as_ref().and_then(|o| o.edge.as_ref()) {
            Some(was) => !self.same_as(was),
            None => true,
        }
    }

    /// [`Node::source_beyond_model`] of an edge; [`read_edge`] reads it back.
    pub fn source_beyond_model(&self) -> Option<&str> {
        source_beyond(self.origin.as_deref(), |key| EDGE_KEYS.contains(&key))
    }

    /// An arrow at the start only when `from_end` is "arrow".
    pub fn arrow_at_start(&self) -> bool {
        self.from_end == "arrow"
    }
    /// An arrow at the end unless `to_end` is "none".
    pub fn arrow_at_end(&self) -> bool {
        self.to_end != "none"
    }
}

/// A canvas: nodes in z-order (the first is drawn below the others) and edges.
#[derive(Debug, Clone, Default)]
pub struct Canvas {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// The file as read (its text, layout and other keys); `None` for a canvas made here.
    pub layout: Option<Arc<Layout>>,
}

impl Canvas {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.index_of_node(id).map(|i| &self.nodes[i])
    }
    pub fn node_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.index_of_node(id).map(|i| &mut self.nodes[i])
    }
    pub fn index_of_node(&self, id: &str) -> Option<usize> {
        if id.is_empty() {
            return None;
        }
        self.nodes.iter().position(|n| n.id == id)
    }
    pub fn edge(&self, id: &str) -> Option<&Edge> {
        self.index_of_edge(id).map(|i| &self.edges[i])
    }
    pub fn index_of_edge(&self, id: &str) -> Option<usize> {
        if id.is_empty() {
            return None;
        }
        self.edges.iter().position(|e| e.id == id)
    }
    /// The same nodes and edges (fields and order), whatever the files' layouts.
    pub fn same_content(&self, o: &Canvas) -> bool {
        self.nodes.len() == o.nodes.len()
            && self.edges.len() == o.edges.len()
            && self.nodes.iter().zip(&o.nodes).all(|(a, b)| a.same_as(b))
            && self.edges.iter().zip(&o.edges).all(|(a, b)| a.same_as(b))
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.edges.is_empty()
    }
}

/// Why a file is no canvas Brulion can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    /// Not JSON (or broken).
    NotJson,
    /// JSON, but its root is no object, `nodes` / `edges` no arrays of objects.
    NotCanvas,
    /// Beyond [`MAX_CANVAS_CHARS`], [`MAX_NODES`], [`MAX_EDGES`] or the reader's limits.
    TooLarge,
}

/// The C++'s `ReadResult`: the canvas or why there is none.
pub type ReadResult = Result<Canvas, ReadError>;

/// The Advanced Canvas plugin's look of a node (its "styleAttributes", kept in the file as written
/// and never changed here): "" for each value Brulion does not draw.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeStyle {
    /// "pill", "circle", "diamond", "parallelogram", "predefined-process", "document", "database".
    pub shape: String,
    /// "dashed", "dotted", "invisible".
    pub border: String,
    /// "center", "right".
    pub text_align: String,
}

// ---- the keys the model knows -------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum NodeKey {
    Id,
    Type,
    Text,
    File,
    Subpath,
    Url,
    X,
    Y,
    Width,
    Height,
    Color,
    Label,
    Background,
    BackgroundStyle,
}

/// In the order Obsidian writes them (a new key goes after the keys a node has, in this order).
const NODE_KEYS: [(&str, NodeKey); 14] = [
    ("id", NodeKey::Id),
    ("type", NodeKey::Type),
    ("text", NodeKey::Text),
    ("file", NodeKey::File),
    ("subpath", NodeKey::Subpath),
    ("url", NodeKey::Url),
    ("x", NodeKey::X),
    ("y", NodeKey::Y),
    ("width", NodeKey::Width),
    ("height", NodeKey::Height),
    ("color", NodeKey::Color),
    ("label", NodeKey::Label),
    ("background", NodeKey::Background),
    ("backgroundStyle", NodeKey::BackgroundStyle),
];

enum NodeValue<'a> {
    Str(&'a String),
    Num(f64),
}

fn node_value(n: &Node, k: NodeKey) -> NodeValue<'_> {
    match k {
        NodeKey::Id => NodeValue::Str(&n.id),
        NodeKey::Type => NodeValue::Str(&n.r#type),
        NodeKey::Text => NodeValue::Str(&n.text),
        NodeKey::File => NodeValue::Str(&n.file),
        NodeKey::Subpath => NodeValue::Str(&n.subpath),
        NodeKey::Url => NodeValue::Str(&n.url),
        NodeKey::X => NodeValue::Num(n.x),
        NodeKey::Y => NodeValue::Num(n.y),
        NodeKey::Width => NodeValue::Num(n.width),
        NodeKey::Height => NodeValue::Num(n.height),
        NodeKey::Color => NodeValue::Str(&n.color),
        NodeKey::Label => NodeValue::Str(&n.label),
        NodeKey::Background => NodeValue::Str(&n.background),
        NodeKey::BackgroundStyle => NodeValue::Str(&n.background_style),
    }
}

fn set_node_value(n: &mut Node, k: NodeKey, v: &JsonValue, text: &str) {
    let num = || if v.is_number() { v.number } else { 0.0 };
    match k {
        NodeKey::Id => n.id = string_of(v, text),
        NodeKey::Type => n.r#type = string_of(v, text),
        NodeKey::Text => n.text = string_of(v, text),
        NodeKey::File => n.file = string_of(v, text),
        NodeKey::Subpath => n.subpath = string_of(v, text),
        NodeKey::Url => n.url = string_of(v, text),
        NodeKey::X => n.x = num(),
        NodeKey::Y => n.y = num(),
        NodeKey::Width => n.width = num(),
        NodeKey::Height => n.height = num(),
        NodeKey::Color => n.color = string_of(v, text),
        NodeKey::Label => n.label = string_of(v, text),
        NodeKey::Background => n.background = string_of(v, text),
        NodeKey::BackgroundStyle => n.background_style = string_of(v, text),
    }
}

const EDGE_KEYS: [&str; 9] = [
    "id", "fromNode", "fromSide", "fromEnd", "toNode", "toSide", "toEnd", "color", "label",
];

fn edge_field<'a>(e: &'a Edge, key: &str) -> Option<&'a String> {
    Some(match key {
        "id" => &e.id,
        "fromNode" => &e.from_node,
        "fromSide" => &e.from_side,
        "fromEnd" => &e.from_end,
        "toNode" => &e.to_node,
        "toSide" => &e.to_side,
        "toEnd" => &e.to_end,
        "color" => &e.color,
        "label" => &e.label,
        _ => return None,
    })
}

fn edge_field_mut<'a>(e: &'a mut Edge, key: &str) -> Option<&'a mut String> {
    Some(match key {
        "id" => &mut e.id,
        "fromNode" => &mut e.from_node,
        "fromSide" => &mut e.from_side,
        "fromEnd" => &mut e.from_end,
        "toNode" => &mut e.to_node,
        "toSide" => &mut e.to_side,
        "toEnd" => &mut e.to_end,
        "color" => &mut e.color,
        "label" => &mut e.label,
        _ => return None,
    })
}

/// A key the node must have even when empty (its type's own value).
fn required_node_key(n: &Node, key: &str) -> bool {
    match key {
        "id" | "type" | "x" | "y" | "width" | "height" => true,
        "text" => n.is_text(),
        "file" => n.is_file(),
        "url" => n.is_link(),
        _ => false,
    }
}

fn required_edge_key(key: &str) -> bool {
    matches!(key, "id" | "fromNode" | "toNode")
}

/// A string value of the JSON (a number read as its text: ids written as numbers by hand).
fn string_of(v: &JsonValue, text: &str) -> String {
    if v.is_string() {
        v.string.clone()
    } else if v.is_number() {
        text[v.from..v.to].to_owned()
    } else {
        String::new()
    }
}

fn origin_of(object: &JsonValue, text: &str) -> Origin {
    Origin {
        source: text[object.from..object.to].to_owned(),
        members: object
            .members
            .iter()
            .map(|m| Member {
                lead: text[m.lead_from..m.key_from].to_owned(),
                key_text: text[m.key_from..m.key_to].to_owned(),
                key: m.key.clone(),
                sep: text[m.key_to..m.value.from].to_owned(),
                value: text[m.value.from..m.value.to].to_owned(),
            })
            .collect(),
        close: text[object.close_from..object.to - 1].to_owned(),
        node: None,
        edge: None,
    }
}

fn node_from(object: &JsonValue, text: &str) -> Node {
    let mut n = Node::default();
    for (key, k) in NODE_KEYS {
        if let Some(m) = object.member(key) {
            set_node_value(&mut n, k, &m.value, text);
        }
    }
    n
}

fn edge_from(object: &JsonValue, text: &str) -> Edge {
    let mut e = Edge::default();
    for key in EDGE_KEYS {
        if let Some(m) = object.member(key) {
            *edge_field_mut(&mut e, key).expect("an edge key") = string_of(&m.value, text);
        }
    }
    e
}

/// An id for an item without one (or with one an earlier item has): from its position and text,
/// so reading the same file twice gives the same ids.
fn made_id(kind: &str, index: usize, source: &str, taken: &HashSet<String>) -> String {
    let mut round = 0;
    loop {
        let seed = format!("{kind}{index}:{round}:{source}");
        let id = brulion_text::fnv1a64_hex(seed.as_bytes());
        if !taken.contains(&id) {
            return id;
        }
        round += 1;
    }
}

fn span_of(array: &JsonValue, text: &str) -> ArraySpan {
    ArraySpan {
        present: true,
        from: array.from,
        to: array.to,
        leads: array
            .items
            .iter()
            .zip(&array.item_leads)
            .map(|(item, &lead)| text[lead..item.from].to_owned())
            .collect(),
        close: text[array.close_from..array.to - 1].to_owned(),
    }
}

// ---- writing ------------------------------------------------------------------------------------

/// How the items of an array are written: compact on one line (Obsidian) or one key per line.
#[derive(Debug, Clone)]
struct ItemStyle {
    /// Before each key.
    member_lead: String,
    /// Before `}`.
    close: String,
    sep: String,
}

impl Default for ItemStyle {
    fn default() -> Self {
        ItemStyle {
            member_lead: String::new(),
            close: String::new(),
            sep: ":".into(),
        }
    }
}

/// The style of a file's items: that of its first node or edge (compact when none).
fn style_of(c: &Canvas) -> ItemStyle {
    let from = |o: &Origin| {
        let mut s = ItemStyle::default();
        let Some(first) = o.members.first() else {
            return s;
        };
        s.sep = first.sep.clone();
        if o.source.contains('\n') || !first.lead.is_empty() {
            // Pretty (a key per line), or `{ "id": …, "x": … }`.
            s.member_lead = first.lead.clone();
            s.close = o.close.clone();
        }
        s
    };
    let first = c
        .nodes
        .iter()
        .find_map(|n| n.origin.as_deref())
        .or_else(|| c.edges.iter().find_map(|e| e.origin.as_deref()));
    first.map(from).unwrap_or_default()
}

struct Written<'a> {
    lead: &'a str,
    key_text: String,
    sep: &'a str,
    value: String,
}

fn join_object(members: &[Written<'_>], close: &str) -> String {
    let mut out = String::from("{");
    for (i, m) in members.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(m.lead);
        out.push_str(&m.key_text);
        out.push_str(m.sep);
        out.push_str(&m.value);
    }
    out.push_str(close);
    out.push('}');
    out
}

/// The members of a changed item: those as read with the changed values in place (removed
/// optional ones left out), the new ones after them in the fields' order. `value(key)` gives the
/// item's value of a known key (`None`: absent), `same(key)` whether it equals what was read.
fn write_item(
    origin: Option<&Origin>,
    style: &ItemStyle,
    keys: &[&str],
    value: &dyn Fn(&str) -> Option<String>,
    same: &dyn Fn(&str) -> bool,
) -> String {
    let mut out: Vec<Written<'_>> = Vec::new();
    let mut written: HashSet<&str> = HashSet::new();
    if let Some(origin) = origin {
        // The last occurrence of a key is the one JSON.parse keeps: the one rewritten.
        let mut last: HashMap<&str, usize> = HashMap::new();
        for (i, m) in origin.members.iter().enumerate() {
            last.insert(&m.key, i);
        }
        for (i, m) in origin.members.iter().enumerate() {
            let known = keys.contains(&m.key.as_str());
            if !known || last.get(m.key.as_str()) != Some(&i) || same(&m.key) {
                out.push(Written {
                    lead: &m.lead,
                    key_text: m.key_text.clone(),
                    sep: &m.sep,
                    value: m.value.clone(),
                });
                if known {
                    written.insert(&m.key);
                }
                continue;
            }
            written.insert(&m.key);
            if let Some(v) = value(&m.key) {
                out.push(Written {
                    lead: &m.lead,
                    key_text: m.key_text.clone(),
                    sep: &m.sep,
                    value: v,
                });
            }
        }
    }
    let lead: String = out
        .last()
        .map_or_else(|| style.member_lead.clone(), |w| w.lead.to_owned());
    let sep: String = match origin.and_then(|o| o.members.first()) {
        Some(first) => first.sep.clone(),
        None => style.sep.clone(),
    };
    let mut added: Vec<(String, String)> = Vec::new();
    for &key in keys {
        if written.contains(key) {
            continue;
        }
        if let Some(v) = value(key) {
            added.push((json_string(key), v));
        }
    }
    for (key_text, v) in added {
        out.push(Written {
            lead: &lead,
            key_text,
            sep: &sep,
            value: v,
        });
    }
    let close = origin.map_or(style.close.as_str(), |o| o.close.as_str());
    join_object(&out, close)
}

fn node_text(n: &Node, style: &ItemStyle) -> String {
    if let Some(origin) = &n.origin
        && !n.changed()
    {
        return origin.source.clone();
    }
    let keys: Vec<&str> = NODE_KEYS.iter().map(|(k, _)| *k).collect();
    let key_of = |key: &str| NODE_KEYS.iter().find(|(k, _)| *k == key).map(|(_, k)| *k);
    let value = |key: &str| -> Option<String> {
        match node_value(n, key_of(key)?) {
            NodeValue::Num(v) => Some(json_number(v)),
            NodeValue::Str(s) => {
                if s.is_empty() && !required_node_key(n, key) {
                    None
                } else {
                    Some(json_string(s))
                }
            }
        }
    };
    let same = |key: &str| -> bool {
        let k = key_of(key).expect("a node key");
        let was = n
            .origin
            .as_ref()
            .and_then(|o| o.node.as_ref())
            .expect("a node read");
        match (node_value(n, k), node_value(was, k)) {
            (NodeValue::Num(a), NodeValue::Num(b)) => a == b,
            (NodeValue::Str(a), NodeValue::Str(b)) => a == b,
            _ => false,
        }
    };
    write_item(n.origin.as_deref(), style, &keys, &value, &same)
}

fn edge_text(e: &Edge, style: &ItemStyle) -> String {
    if let Some(origin) = &e.origin
        && !e.changed()
    {
        return origin.source.clone();
    }
    let value = |key: &str| -> Option<String> {
        let s = edge_field(e, key)?;
        if s.is_empty() && !required_edge_key(key) {
            None
        } else {
            Some(json_string(s))
        }
    };
    let same = |key: &str| -> bool {
        let was = e
            .origin
            .as_ref()
            .and_then(|o| o.edge.as_ref())
            .expect("an edge read");
        edge_field(e, key) == edge_field(was, key)
    };
    write_item(e.origin.as_deref(), style, &EDGE_KEYS, &value, &same)
}

/// The whitespace a new array's items get, from the root's members' lead ("\n\t" → items at
/// "\n\t\t", closed at "\n\t"; a compact file: none).
fn default_leads(member_lead: &str) -> (String, String) {
    let Some(nl) = member_lead.rfind('\n') else {
        return (String::new(), String::new());
    };
    let rest = &member_lead[nl + 1..];
    let unit = if rest.is_empty() { "\t" } else { rest };
    (format!("{member_lead}{unit}"), member_lead.to_owned())
}

/// An array of item texts with the whitespace of `span` (a new array: the defaults).
fn write_array(items: &[String], span: Option<&ArraySpan>, member_lead: &str) -> String {
    let (item_lead, item_close) = default_leads(member_lead);
    let mut out = String::from("[");
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        match span {
            Some(s) if i < s.leads.len() => out.push_str(&s.leads[i]),
            Some(s) if !s.leads.is_empty() => out.push_str(s.leads.last().expect("a lead")),
            _ => out.push_str(&item_lead),
        }
        out.push_str(item);
    }
    if !items.is_empty() {
        match span {
            Some(s) if !s.leads.is_empty() => out.push_str(&s.close),
            _ => out.push_str(&item_close),
        }
    }
    out.push(']');
    out
}

fn node_texts(c: &Canvas, style: &ItemStyle) -> Vec<String> {
    c.nodes.iter().map(|n| node_text(n, style)).collect()
}

fn edge_texts(c: &Canvas, style: &ItemStyle) -> Vec<String> {
    c.edges.iter().map(|e| edge_text(e, style)).collect()
}

fn write_new(c: &Canvas) -> String {
    let style = style_of(c);
    let lead = "\n\t";
    format!(
        "{{{lead}\"nodes\":{},{lead}\"edges\":{}\n}}",
        write_array(&node_texts(c, &style), None, lead),
        write_array(&edge_texts(c, &style), None, lead)
    )
}

// ---- reading ------------------------------------------------------------------------------------

/// Is `text` longer than `max` UTF-16 units?
fn longer_than_utf16(text: &str, max: usize) -> bool {
    text.len() > max && brulion_util::strings::utf16_len(text) > max
}

/// The canvas in a file's text (a BOM allowed). An empty file (or only whitespace) is an empty
/// canvas, as Obsidian makes them. Nodes without an id or with an id another node has get one of
/// their own (deterministic: from their position and text), so edits and merges can name them; an
/// edge to a node that does not exist is kept (and not drawn).
pub fn read_canvas(text: &str) -> ReadResult {
    if longer_than_utf16(text, MAX_CANVAS_CHARS) {
        return Err(ReadError::TooLarge);
    }
    let body = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    if body.trim().is_empty() {
        return Ok(Canvas::default());
    }
    let doc = parse_json(text).map_err(|e| match e {
        JsonError::Syntax => ReadError::NotJson,
        _ => ReadError::TooLarge,
    })?;
    let root = &doc.root;
    if !root.is_object() {
        return Err(ReadError::NotCanvas);
    }
    let nodes_member = root.member("nodes");
    let edges_member = root.member("edges");
    if nodes_member.is_some_and(|m| !m.value.is_array())
        || edges_member.is_some_and(|m| !m.value.is_array())
    {
        return Err(ReadError::NotCanvas);
    }
    if nodes_member.is_some_and(|m| m.value.items.len() > MAX_NODES)
        || edges_member.is_some_and(|m| m.value.items.len() > MAX_EDGES)
    {
        return Err(ReadError::TooLarge);
    }
    let mut layout = Layout {
        text: text.to_owned(),
        root_close_from: root.close_from,
        root_has_members: !root.members.is_empty(),
        ..Layout::default()
    };
    match root.members.last() {
        Some(last) => {
            layout.member_lead = text[last.lead_from..last.key_from].to_owned();
            layout.member_sep = text[last.key_to..last.value.from].to_owned();
        }
        None => layout.member_sep = ":".into(),
    }
    let mut c = Canvas::default();
    if let Some(m) = nodes_member {
        let array = &m.value;
        layout.nodes = span_of(array, text);
        c.nodes.reserve(array.items.len());
        let mut ids: HashSet<String> = HashSet::new();
        for (i, item) in array.items.iter().enumerate() {
            if !item.is_object() {
                return Err(ReadError::NotCanvas);
            }
            let mut origin = origin_of(item, text);
            let mut n = node_from(item, text);
            origin.node = Some(n.clone());
            if n.id.is_empty() || ids.contains(&n.id) {
                n.id = made_id("node", i, &origin.source, &ids);
            }
            ids.insert(n.id.clone());
            n.origin = Some(Arc::new(origin));
            c.nodes.push(n);
        }
    }
    if let Some(m) = edges_member {
        let array = &m.value;
        layout.edges = span_of(array, text);
        c.edges.reserve(array.items.len());
        let mut ids: HashSet<String> = HashSet::new();
        for (i, item) in array.items.iter().enumerate() {
            if !item.is_object() {
                return Err(ReadError::NotCanvas);
            }
            let mut origin = origin_of(item, text);
            let mut e = edge_from(item, text);
            origin.edge = Some(e.clone());
            if e.id.is_empty() || ids.contains(&e.id) {
                e.id = made_id("edge", i, &origin.source, &ids);
            }
            ids.insert(e.id.clone());
            e.origin = Some(Arc::new(origin));
            c.edges.push(e);
        }
    }
    c.layout = Some(Arc::new(layout));
    Ok(c)
}

/// One node as a file has it ([`Node::source_beyond_model`]); `None` when the text is no node.
pub fn read_node(source: &str) -> Option<Node> {
    let mut read = read_canvas(&format!("{{\"nodes\":[{source}]}}")).ok()?;
    (read.nodes.len() == 1).then(|| read.nodes.remove(0))
}

/// One edge as a file has it ([`Edge::source_beyond_model`]); `None` when the text is no edge.
pub fn read_edge(source: &str) -> Option<Edge> {
    let mut read = read_canvas(&format!("{{\"edges\":[{source}]}}")).ok()?;
    (read.edges.len() == 1).then(|| read.edges.remove(0))
}

/// The canvas as a file. A canvas read from a file keeps its layout: what lies outside the `nodes`
/// and `edges` arrays byte for byte, each node and edge that did not change as read, a changed one
/// with its keys in their order (unknown keys as written, a changed value in its place, a removed
/// optional key left out, a new key after the others) and the file's whitespace. A canvas made here
/// is written as Obsidian writes one: tab indentation, one compact node per line, no newline at the
/// end.
pub fn write_canvas(c: &Canvas) -> String {
    let Some(l) = c.layout.as_deref() else {
        return write_new(c);
    };
    let style = style_of(c);
    let mut pieces: Vec<(usize, usize, String)> = Vec::new();
    let mut inserted = String::new(); // members added before the root's `}`
    let mut place = |span: &ArraySpan, items: Vec<String>, key: &str| {
        if span.present {
            pieces.push((
                span.from,
                span.to,
                write_array(&items, Some(span), &l.member_lead),
            ));
        } else if !items.is_empty() {
            let comma = l.root_has_members || !inserted.is_empty();
            let lead = if l.root_has_members {
                l.member_lead.as_str()
            } else {
                "\n\t"
            };
            if comma {
                inserted.push(',');
            }
            inserted.push_str(lead);
            inserted.push_str(&json_string(key));
            inserted.push_str(&l.member_sep);
            inserted.push_str(&write_array(&items, None, lead));
        }
    };
    place(&l.nodes, node_texts(c, &style), "nodes");
    place(&l.edges, edge_texts(c, &style), "edges");
    pieces.sort_by_key(|p| p.0);
    let mut out = String::with_capacity(l.text.len() + 64);
    let mut at = 0;
    for (from, to, text) in &pieces {
        out.push_str(&l.text[at..*from]);
        out.push_str(text);
        at = *to;
    }
    if !inserted.is_empty() {
        out.push_str(&l.text[at..l.root_close_from]);
        out.push_str(&inserted);
        // (A root that had no members gets its closing line from the inserted lead.)
        if !l.root_has_members {
            out.push('\n');
        }
        at = l.root_close_from;
    }
    out.push_str(&l.text[at..]);
    out
}

/// A file of an empty canvas as Brulion creates one ("New canvas").
pub fn empty_canvas_text() -> String {
    write_canvas(&Canvas::default())
}

/// The selected nodes and the edges between them (or named) as a JSON Canvas text of their own
/// (what Copy puts on the clipboard; another canvas, Brulion's or Obsidian's, reads it).
pub fn fragment_text(
    canvas: &Canvas,
    node_ids: &HashSet<String>,
    edge_ids: &HashSet<String>,
) -> String {
    let out = Canvas {
        nodes: canvas
            .nodes
            .iter()
            .filter(|n| node_ids.contains(&n.id))
            .cloned()
            .collect(),
        edges: canvas
            .edges
            .iter()
            .filter(|e| {
                edge_ids.contains(&e.id)
                    || (node_ids.contains(&e.from_node) && node_ids.contains(&e.to_node))
            })
            .cloned()
            .collect(),
        layout: None,
    };
    // Compact, without the file's layout (the items as read stay as they were written).
    write_canvas(&out)
}

/// A clipboard text that is a canvas fragment (a JSON object with a `nodes` array of nodes, as
/// [`fragment_text`] writes and Obsidian copies): its nodes and edges; `None` for any other text.
pub fn parse_fragment(text: &str) -> Option<Canvas> {
    let t = text.trim();
    if !t.starts_with('{') || !t.ends_with('}') || longer_than_utf16(t, MAX_CANVAS_CHARS) {
        return None;
    }
    let c = read_canvas(t).ok()?;
    if c.nodes.is_empty() {
        return None;
    }
    // Only a text that names nodes as a canvas does (a JSON object with `nodes`).
    if !t.contains("\"nodes\"") {
        return None;
    }
    Some(c)
}

/// The file name of `path` without ".canvas" when it ends with it (letter case aside, as Qt's
/// `endsWith(…, Qt::CaseInsensitive)`: "ſ" is an "s") and has a name before it.
fn canvas_stem(path: &str) -> Option<&str> {
    let name = path.rsplit('/').next().unwrap_or(path);
    brulion_qt::strip_suffix_ignoring_case(name, ".canvas").filter(|stem| !stem.is_empty())
}

/// Is `path` a canvas file by its name (".canvas", any case)?
pub fn is_canvas_path(path: &str) -> bool {
    canvas_stem(path).is_some()
}

/// "Plany/Tablica.canvas" -> "Tablica".
pub fn canvas_title(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    canvas_stem(path).unwrap_or(name).to_owned()
}

/// The node's "styleAttributes" (Advanced Canvas) as Brulion draws them.
pub fn node_style(node: &Node) -> NodeStyle {
    let mut out = NodeStyle::default();
    let Some(origin) = &node.origin else {
        return out;
    };
    let Some(member) = origin.members.iter().find(|m| m.key == "styleAttributes") else {
        return out;
    };
    let style = brulion_qtjson::parse(member.value.as_bytes())
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let known = |key: &str, values: &[&str]| -> String {
        let v = style
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned();
        if values.contains(&v.as_str()) {
            v
        } else {
            String::new()
        }
    };
    out.shape = known(
        "shape",
        &[
            "pill",
            "circle",
            "diamond",
            "parallelogram",
            "predefined-process",
            "document",
            "database",
        ],
    );
    out.border = known("border", &["dashed", "dotted", "invisible"]);
    out.text_align = known("textAlign", &["center", "right"]);
    out
}
