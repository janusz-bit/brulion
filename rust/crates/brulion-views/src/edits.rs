//! Edits of database views (edits.h / edits.cpp), as pure functions (content in → content out): a
//! table cell writes a page property (YAML frontmatter or `key:: value` lines — only that
//! property's lines change, its type kept) or a block's `key::` line, a task's status, priority or
//! date; a card dropped on a board's column or a calendar's day is such an edit; a new row is a new
//! page (or task) with the view's tag, folder and property values; the view's columns and sort are
//! written back into the query's text.

use brulion_dataview::Translate;
use brulion_index::query::{Query, QueryColumnKind, query_key_tokens, query_property_key};
use brulion_markdown::Value;
use brulion_markdown::blockprops::{
    block_property_text, is_block_property_key, set_block_property,
};
use brulion_markdown::edit::{remove_task_marker, set_task_status};
use brulion_markdown::pageprops::{
    PropertyEditStatus, PropertySource, PropertyType, add_page_list_item, check_property_key,
    fixed_property_type, parse_number_input, parse_property_type, property_type_name,
    read_page_properties, remove_page_property, set_page_property,
};
use brulion_markdown::properties::split_top_level_commas;
use brulion_markdown::tasks::status_char;
use brulion_markdown::tokenedit::{priority_from_name, set_block_token};
use brulion_markdown::tokens::{TokenKind, priority_emoji};
use brulion_markdown::types::{Priority, TaskStatus};
use jiff::civil::Date;

use crate::cells::status_named;
use crate::messages;
use crate::queryview::date_from_iso;
use crate::summary::{is_empty_value, number_value};
use crate::view::{Row, ViewKind, ViewResult};

/// What an edit of a row writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditField {
    #[default]
    Property,
    Status,
    Priority,
    TaskDate,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct RowEdit {
    pub field: EditField,
    /// Property: the key to write (`Column::property`); TaskDate: "due", "scheduled" or "start".
    pub key: String,
    /// The new value as a cell editor gives it (`Cell::value`'s forms; a text for any type is
    /// read as that type: "12,5" a number, "a, [[B]]" a list); null, "" or an empty list removes
    /// the property, the date or the priority.
    pub value: Value,
    /// Property: the type to write ("text", "number", "checkbox", "date", "datetime", "list",
    /// "tags", "aliases"); "" keeps the property's type, or reads it from the value.
    pub type_name: String,
    /// A block row: its own `key::` line (else the page's property).
    pub block_row: bool,
    /// Block rows (and tasks): the block's first line (0-based).
    pub line: usize,
    /// Block rows: the last line of the block's own text.
    pub own_end_line: usize,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct EditOutcome {
    /// The new content (the input when nothing changed).
    pub content: String,
    pub changed: bool,
    /// A translated reason when the edit was refused.
    pub error: String,
}

/// `QString::sliced(n)` by UTF-16 units ("" past the end).
fn from_unit(s: &str, n: usize) -> &str {
    let cut = brulion_util::strings::cut_length(s, n);
    if brulion_util::strings::utf16_len(&s[..cut]) < n {
        // A surrogate pair split: Qt keeps the low half, which a str cannot hold.
        let mut rest = &s[cut..];
        if let Some(c) = rest.chars().next() {
            rest = &rest[c.len_utf8()..];
        }
        return rest;
    }
    &s[cut..]
}

fn list_of(v: &Value) -> Vec<String> {
    let items: Vec<String> = match v {
        Value::StringList(l) => l.clone(),
        Value::List(l) => l.iter().map(Value::to_qstring).collect(),
        _ => {
            return split_top_level_commas(&v.to_qstring())
                .iter()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
        }
    };
    items
        .iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

/// A number written plainly ("12.5", "1200"): no exponent, no trailing zeros.
fn number_text(n: f64) -> String {
    if (n - n.round()).abs() < 1e-9 && n.abs() < 1e15 {
        return (n.round() as i64).to_string();
    }
    let mut s = brulion_qt::number_f(n, 10);
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}

fn left10(s: &str) -> &str {
    brulion_qt::left(s, 10)
}

/// A value as written on a `key:: value` line (one line: line breaks become blanks).
fn block_line_value(value: &Value, kind: &str) -> Option<String> {
    if is_empty_value(value) {
        return Some(String::new());
    }
    if kind == "checkbox" {
        if let Value::Bool(b) = value {
            return Some(if *b { "true" } else { "false" }.to_owned());
        }
        let t = brulion_util::unicode::to_lower(value.to_qstring().trim());
        return (t == "true" || t == "false").then_some(t);
    }
    if kind == "number" {
        if let Some(n) = number_value(value) {
            return Some(number_text(n));
        }
        let n = parse_number_input(&value.to_qstring())?;
        return Some(number_text(number_value(&n).unwrap_or(0.0)));
    }
    if kind == "date" {
        let t = value.to_qstring();
        let t = t.trim();
        date_from_iso(left10(t))?;
        return Some(left10(t).to_owned());
    }
    if matches!(kind, "list" | "tags" | "aliases") || matches!(value, Value::StringList(_)) {
        let items: Vec<String> = list_of(value)
            .into_iter()
            .map(|item| {
                if kind == "tags" {
                    if item.starts_with('#') {
                        item
                    } else {
                        format!("#{item}")
                    }
                } else if item.starts_with("[[") || item.starts_with('#') {
                    item
                } else {
                    format!("[[{item}]]")
                }
            })
            .collect();
        return Some(items.join(", "));
    }
    Some(
        value
            .to_qstring()
            .replace(['\r', '\n'], " ")
            .trim()
            .to_owned(),
    )
}

/// A cell editor's value in the form `set_page_property` takes for `kind`.
fn page_value(value: &Value, kind: PropertyType) -> Value {
    match kind {
        PropertyType::List | PropertyType::Tags | PropertyType::Aliases => {
            Value::StringList(list_of(value))
        }
        PropertyType::Checkbox => match value {
            Value::Bool(_) => value.clone(),
            _ => Value::Bool(brulion_util::unicode::to_lower(value.to_qstring().trim()) == "true"),
        },
        _ => match value {
            Value::Double(d) if kind == PropertyType::Text => Value::String(number_text(*d)),
            _ => value.clone(),
        },
    }
}

/// The type a value written into a new property reads as.
fn type_of_value(value: &Value) -> PropertyType {
    match value {
        Value::Bool(_) => return PropertyType::Checkbox,
        Value::Double(_) | Value::Int(_) => return PropertyType::Number,
        Value::StringList(_) | Value::List(_) => return PropertyType::List,
        _ => {}
    }
    let t = value.to_qstring();
    let t = t.trim();
    if t == "true" || t == "false" {
        return PropertyType::Checkbox;
    }
    if parse_number_input(t).is_some() && !t.contains(',') {
        return PropertyType::Number;
    }
    if brulion_util::strings::utf16_len(t) == 10 && date_from_iso(t).is_some() {
        return PropertyType::Date;
    }
    PropertyType::Text
}

fn refused(content: &str, error: String) -> EditOutcome {
    EditOutcome {
        content: content.to_owned(),
        changed: false,
        error,
    }
}

fn outcome(content: &str, edited: String) -> EditOutcome {
    EditOutcome {
        changed: edited != content,
        content: edited,
        error: String::new(),
    }
}

fn page_property_edit(content: &str, edit: &RowEdit, tr: &dyn Translate) -> EditOutcome {
    let props = read_page_properties(content);
    let folded = query_property_key(&edit.key);
    let existing = props
        .items
        .iter()
        .find(|p| query_property_key(&p.key) == folded);
    if is_empty_value(&edit.value) {
        let Some(existing) = existing else {
            return outcome(content, content.to_owned());
        };
        let r = remove_page_property(content, existing.source, &existing.key);
        if r.status == PropertyEditStatus::Unsafe {
            return refused(content, messages::yaml_not_editable(tr));
        }
        return outcome(content, r.content);
    }
    if existing.is_some_and(|e| !e.editable) {
        return refused(content, messages::not_editable(tr));
    }
    let mut kind = match parse_property_type(&edit.type_name) {
        Some(t) if t != PropertyType::Unsupported => t,
        _ => match existing {
            Some(e) if !e.empty && e.kind != PropertyType::Unsupported => e.kind,
            _ => type_of_value(&edit.value),
        },
    };
    if let Some(fixed) = fixed_property_type(existing.map_or(&edit.key, |e| &e.key)) {
        kind = fixed;
    }
    let source = existing.map_or_else(|| props.add_target(), |e| e.source);
    let key = existing.map_or_else(|| edit.key.trim().to_owned(), |e| e.key.clone());
    if existing.is_none() && !check_property_key(&key, source).is_empty() {
        return refused(
            content,
            if source == PropertySource::Logseq {
                messages::block_key_not_ascii(tr, &key)
            } else {
                messages::not_editable(tr)
            },
        );
    }
    let r = set_page_property(content, source, &key, &page_value(&edit.value, kind), kind);
    match r.status {
        PropertyEditStatus::Changed | PropertyEditStatus::Unchanged => outcome(content, r.content),
        PropertyEditStatus::InvalidValue => {
            refused(content, messages::invalid_value(tr, &edit.type_name))
        }
        PropertyEditStatus::Unsafe => refused(content, messages::yaml_not_editable(tr)),
        _ => refused(content, messages::not_editable(tr)),
    }
}

fn block_property_edit(content: &str, edit: &RowEdit, tr: &dyn Translate) -> EditOutcome {
    if !is_block_property_key(&edit.key) {
        return refused(content, messages::block_key_not_ascii(tr, &edit.key));
    }
    let kind = if edit.type_name.is_empty() {
        property_type_name(type_of_value(&edit.value)).to_owned()
    } else {
        edit.type_name.clone()
    };
    let Some(value) = block_line_value(&edit.value, &kind) else {
        return refused(content, messages::invalid_value(tr, &kind));
    };
    let current = block_property_text(content, edit.line, edit.own_end_line, &edit.key);
    if current.as_deref() == Some(value.as_str()) {
        return outcome(content, content.to_owned());
    }
    if current.is_none() && value.is_empty() {
        return outcome(content, content.to_owned());
    }
    match set_block_property(content, edit.line, edit.own_end_line, &edit.key, &value) {
        Some(edited) => outcome(content, edited),
        None => refused(content, messages::not_editable(tr)),
    }
}

fn date_kind(key: &str) -> Option<TokenKind> {
    match key {
        "due" => Some(TokenKind::Due),
        "scheduled" => Some(TokenKind::Scheduled),
        "start" => Some(TokenKind::Start),
        _ => None,
    }
}

fn date_emoji(kind: TokenKind) -> &'static str {
    match kind {
        TokenKind::Scheduled => "⏳",
        TokenKind::Start => "🛫",
        _ => "📅",
    }
}

/// "YYYY-MM-DD[ HH:mm]" checked.
fn date_value(v: &Value) -> Option<String> {
    let t = v.to_qstring();
    let t = t.trim();
    if brulion_util::strings::utf16_len(t) < 10 || date_from_iso(left10(t)).is_none() {
        return None;
    }
    if brulion_util::strings::utf16_len(t) == 10 {
        return Some(t.to_owned());
    }
    let time = brulion_qt::left(from_unit(t, 11), 5);
    if brulion_qt::time_from_hh_mm(time).is_none() {
        return Some(left10(t).to_owned());
    }
    Some(format!("{} {time}", left10(t)))
}

/// A property value as written in a note from a NewRow / group value: a number, a checkbox, a
/// date stay what they read as; a text stays text.
fn written_value(value: &str) -> Value {
    let t = value.trim();
    if t == "true" || t == "false" {
        return Value::Bool(t == "true");
    }
    if let Some(n) = parse_number_input(t)
        && !t.contains(',')
    {
        return Value::Double(number_value(&n).unwrap_or(0.0));
    }
    Value::String(t.to_owned())
}

/// Apply one edit to a note's `content`. Every other byte stays (line endings too); a value that
/// reads the same is not rewritten. Refusals are translated by `tr`.
pub fn apply_row_edit(
    content: &str,
    edit: &RowEdit,
    today: Date,
    tr: &dyn Translate,
) -> EditOutcome {
    match edit.field {
        EditField::Property => {
            if edit.block_row {
                block_property_edit(content, edit, tr)
            } else {
                page_property_edit(content, edit, tr)
            }
        }
        EditField::Status => {
            let name = edit.value.to_qstring();
            let name = name.trim();
            if name.is_empty() {
                return outcome(content, remove_task_marker(content, edit.line));
            }
            let Some(status) = status_named(name) else {
                return refused(content, messages::invalid_value(tr, "status"));
            };
            outcome(content, set_task_status(content, edit.line, status, today))
        }
        EditField::Priority => {
            let name = edit.value.to_qstring();
            let name = name.trim();
            let p = if name.is_empty() {
                Priority::None
            } else {
                priority_from_name(name)
            };
            if !name.is_empty() && p == Priority::None && name != "none" {
                return refused(content, messages::invalid_value(tr, "priority"));
            }
            outcome(
                content,
                set_block_token(
                    content,
                    edit.line,
                    TokenKind::Priority,
                    priority_emoji(p),
                    false,
                ),
            )
        }
        EditField::TaskDate => {
            let Some(kind) = date_kind(&edit.key) else {
                return refused(content, messages::not_editable(tr));
            };
            let mut token = String::new();
            if !is_empty_value(&edit.value) {
                let Some(d) = date_value(&edit.value) else {
                    return refused(content, messages::invalid_value(tr, "date"));
                };
                token = format!("{} {d}", date_emoji(kind));
            }
            outcome(
                content,
                set_block_token(content, edit.line, kind, &token, false),
            )
        }
    }
}

fn bare(s: &str) -> String {
    let mut s = s.trim();
    if s.starts_with("[[") && s.ends_with("]]") && s.len() >= 4 {
        s = &s[2..s.len() - 2];
    }
    let s = s.strip_prefix('#').unwrap_or(s);
    brulion_text::fold_key(s)
}

/// The edit that moves `row` into the group `to` of a board (`from`: the group it is dragged
/// out of, `None` for none): its status, priority, date or property becomes the group's value —
/// a list property swaps the old group's value for the new one, other items kept. `None` when the
/// view's groups are nothing an edit writes or the group takes no drops.
pub fn move_edit(view: &ViewResult, row: &Row, from: Option<usize>, to: usize) -> Option<RowEdit> {
    let target = view.groups.get(to)?;
    if !target.droppable || view.group_kind.is_empty() || from == Some(to) {
        return None;
    }
    let mut e = RowEdit {
        block_row: row.block.is_some(),
        line: row.line,
        own_end_line: row.own_end_line,
        value: Value::String(target.value.clone()),
        ..RowEdit::default()
    };
    match view.group_kind.as_str() {
        "status" => e.field = EditField::Status,
        "priority" => {
            e.field = EditField::Priority;
            if target.value == "none" {
                e.value = Value::String(String::new());
            }
        }
        "taskdate" => {
            e.field = EditField::TaskDate;
            e.key = view.group_property.clone();
        }
        "property" | "date" => {
            e.field = EditField::Property;
            e.key = view.group_property.clone();
            let col = view.group_column.and_then(|c| view.columns.get(c));
            e.type_name = col.map(|c| c.type_name.clone()).unwrap_or_default();
            let list = matches!(e.type_name.as_str(), "list" | "tags" | "aliases");
            if list && col.is_some() {
                // A list: the old group's value swapped for the new one, its other items kept.
                let mut items = view
                    .group_column
                    .and_then(|c| row.cells.get(c))
                    .map(|c| list_of(&c.value))
                    .unwrap_or_default();
                let old = from
                    .and_then(|f| view.groups.get(f))
                    .map(|g| g.value.clone())
                    .unwrap_or_default();
                if !old.is_empty() {
                    let old = bare(&old);
                    items.retain(|i| bare(i) != old);
                }
                let new = bare(&target.value);
                if !target.value.is_empty() && !items.iter().any(|i| bare(i) == new) {
                    items.push(target.value.clone());
                }
                e.value = Value::StringList(items);
            } else {
                e.value = if target.value.is_empty() {
                    Value::Null
                } else {
                    written_value(&target.value)
                };
                if matches!(e.value, Value::Double(_)) && e.type_name == "text" {
                    e.value = Value::String(target.value.clone());
                }
            }
        }
        _ => return None,
    }
    Some(e)
}

/// The edit that puts `row` of a calendar on `day` (its date column's date; a time stays).
pub fn date_edit(view: &ViewResult, row: &Row, day: Date) -> Option<RowEdit> {
    if view.kind != ViewKind::Calendar || view.group_kind.is_empty() {
        return None;
    }
    let mut e = RowEdit {
        block_row: row.block.is_some(),
        line: row.line,
        own_end_line: row.own_end_line,
        ..RowEdit::default()
    };
    let mut time = String::new();
    if let Some(cell) = view.date_column.and_then(|c| row.cells.get(c)) {
        let current = cell.value.to_qstring();
        if brulion_util::strings::utf16_len(&current) > 10 {
            time = from_unit(&current, 10).to_owned(); // " 09:30" / "T09:30"
        }
    }
    let iso = brulion_dates::iso_date(day);
    e.value = Value::String(format!("{iso}{time}"));
    if view.group_kind == "taskdate" {
        e.field = EditField::TaskDate;
        e.key = view.group_property.clone();
        return Some(e);
    }
    e.field = EditField::Property;
    e.key = view.group_property.clone();
    e.type_name = if time.is_empty() { "date" } else { "datetime" }.to_owned();
    if let Some(rest) = time.strip_prefix('T').or_else(|| time.strip_prefix(' ')) {
        e.value = Value::String(format!("{iso} {rest}"));
    }
    Some(e)
}

/// The content of a new page for a view's new row: frontmatter with the view's tags and property
/// values (`NewRow`), the value of the board column `group` and, for a calendar, `day` in its
/// date property. "" when the view makes no pages.
pub fn new_page_content(view: &ViewResult, group: Option<usize>, day: Option<Date>) -> String {
    if !view.new_row.possible || view.new_row.task {
        return String::new();
    }
    let mut content = String::new();
    let set = |content: &mut String, key: &str, value: &Value, kind: PropertyType| {
        let r = set_page_property(content, PropertySource::Yaml, key, value, kind);
        if r.status == PropertyEditStatus::Changed {
            *content = r.content;
        }
    };
    for (key, value) in &view.new_row.properties {
        let v = written_value(value);
        set(&mut content, key, &v, type_of_value(&v));
    }
    if let Some(g) = group.and_then(|g| view.groups.get(g))
        && view.group_kind == "property"
        && !g.value.is_empty()
    {
        let col = view.group_column.and_then(|c| view.columns.get(c));
        let kind = col.map(|c| c.type_name.as_str()).unwrap_or("");
        if matches!(kind, "list" | "tags" | "aliases") {
            set(
                &mut content,
                &view.group_property,
                &Value::StringList(vec![g.value.clone()]),
                parse_property_type(kind).unwrap_or(PropertyType::List),
            );
        } else {
            let v = written_value(&g.value);
            set(&mut content, &view.group_property, &v, type_of_value(&v));
        }
    }
    if let Some(day) = day
        && view.group_kind == "date"
        && !view.group_property.is_empty()
    {
        set(
            &mut content,
            &view.group_property,
            &Value::String(brulion_dates::iso_date(day)),
            PropertyType::Date,
        );
    }
    for tag in &view.new_row.tags {
        let r = add_page_list_item(&content, PropertyType::Tags, tag);
        if r.status == PropertyEditStatus::Changed {
            content = r.content;
        }
    }
    content
}

/// The lines of a new task for a task view (`NewRow::task`): `- [ ] text` with the view's tags,
/// the board column's status, priority or date, the calendar's day as the due date and the view's
/// property values as `key:: value` lines under it; each line ends with `eol`.
pub fn new_task_lines(
    view: &ViewResult,
    text: &str,
    group: Option<usize>,
    day: Option<Date>,
    eol: &str,
) -> String {
    let mut status = TaskStatus::Todo;
    let mut priority = String::new();
    let mut due = String::new();
    let mut properties = view.new_row.properties.clone();
    if let Some(g) = group.and_then(|g| view.groups.get(g)) {
        match view.group_kind.as_str() {
            "status" => status = status_named(&g.value).unwrap_or(TaskStatus::Todo),
            "priority" if g.value != "none" => {
                priority = priority_emoji(priority_from_name(&g.value)).to_owned();
            }
            "taskdate" if view.group_property == "due" => due = g.value.clone(),
            "property" if !g.value.is_empty() => {
                properties.push((view.group_property.clone(), g.value.clone()));
            }
            _ => {}
        }
    }
    if let Some(day) = day
        && view.group_kind == "taskdate"
    {
        due = brulion_dates::iso_date(day);
    }
    let mut line = format!(
        "- [{}] {}",
        status_char(status),
        brulion_qt::simplified(text)
    );
    for tag in &view.new_row.tags {
        if tag.contains(' ') {
            line += &format!(" #[[{tag}]]");
        } else {
            line += &format!(" #{tag}");
        }
    }
    if !priority.is_empty() {
        line.push(' ');
        line += &priority;
    }
    if !due.is_empty() {
        line += " 📅 ";
        line += &due;
    }
    let mut out = line + eol;
    for (key, value) in &properties {
        if is_block_property_key(key) {
            out += &format!("  {key}:: {value}{eol}");
        }
    }
    out
}

/// The query `source` with its `key:` option (canonical: "columns", "sort", "group", "view",
/// "summary", "limit") set to `value`: the first token of the key gets the value (other tokens
/// of it go), a missing one is added on a line of its own at the end; an empty `value` removes
/// the option. Comments, filters and line endings stay as written.
pub fn set_query_option(source: &str, key: &str, value: &str) -> String {
    let tokens = query_key_tokens(source);
    let matching: Vec<_> = tokens
        .iter()
        .filter(|t| t.key == key && !t.negated)
        .collect();
    let mut out = source.to_owned();
    // From the last token back: earlier offsets stay valid.
    for (i, t) in matching.iter().enumerate().rev() {
        if i == 0 && !value.is_empty() {
            out.replace_range(t.value_from..t.to, value);
            continue;
        }
        // The token and one blank before it (or after it, at a line's start) go.
        let (mut from, mut to) = (t.from, t.to);
        let b = out.as_bytes();
        if from > 0 && (b[from - 1] == b' ' || b[from - 1] == b'\t') {
            from -= 1;
        } else if to < b.len() && (b[to] == b' ' || b[to] == b'\t') {
            to += 1;
        }
        out.replace_range(from..to, "");
    }
    if matching.is_empty() && !value.is_empty() {
        let eol = if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let option = format!("{key}:{value}");
        if out.trim().is_empty() {
            return option;
        }
        // A line of its own at the end, before the final line break.
        let mut body = out.clone();
        let mut tail = String::new();
        if body.ends_with('\n') {
            let cut = if body.ends_with("\r\n") { 2 } else { 1 };
            tail = body[body.len() - cut..].to_owned();
            body.truncate(body.len() - cut);
        }
        out = body + eol + &option + &tail;
    }
    out
}

/// Items written as one comma list of a query (a name with a blank, a comma or a quote in
/// quotes).
pub fn query_list(items: &[String]) -> String {
    items
        .iter()
        .map(|item| {
            let plain = !item.is_empty()
                && !item
                    .chars()
                    .any(|c| c.is_whitespace() || matches!(c, ',' | '"' | '„' | '“' | '”' | '«'));
            if plain && !item.starts_with("//") {
                item.clone()
            } else {
                format!("\"{}\"", item.replace('"', "'"))
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn builtin_name(kind: QueryColumnKind) -> &'static str {
    use QueryColumnKind as K;
    match kind {
        K::Title => "title",
        K::Path => "path",
        K::Folder => "folder",
        K::Tags => "tags",
        K::Modified => "mtime",
        K::Size => "size",
        K::Date => "date",
        K::Text => "text",
        K::Status => "status",
        K::Priority => "priority",
        K::Due => "due",
        K::Scheduled => "scheduled",
        K::Start => "start",
        K::Done => "done",
        K::Created => "created",
        K::Property | K::Formula => "",
    }
}

/// The `columns:` value of a view's columns, as the query names them (a formula as
/// `"Label = expression"`).
pub fn column_names(query: &Query, view: &ViewResult) -> Vec<String> {
    if !query.columns.is_empty() {
        return query
            .columns
            .iter()
            .map(|c| match c.kind {
                QueryColumnKind::Formula => format!("{} = {}", c.label, c.formula),
                QueryColumnKind::Property => {
                    if c.label.is_empty() {
                        c.name.clone()
                    } else {
                        format!("{} = {}", c.label, c.name)
                    }
                }
                _ => {
                    if c.label.is_empty() {
                        builtin_name(c.kind).to_owned()
                    } else {
                        format!("{} = {}", c.label, builtin_name(c.kind))
                    }
                }
            })
            .collect();
    }
    view.columns
        .iter()
        .map(|c| {
            if c.kind == QueryColumnKind::Property {
                c.property.clone()
            } else {
                builtin_name(c.kind).to_owned()
            }
        })
        .collect()
}
