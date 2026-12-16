//! The objects rows are made of (objects.cpp): pages (their fields and the implicit `file`), list
//! items and tasks — each field computed when a query first reads it, once per run.

use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use brulion_index::indexcache::FileStat;
use brulion_markdown::value::Value as MValue;
use brulion_markdown::{Block, BlockKind, LinkKind, ParsedNote, TaskStatus};
use brulion_util::paths;
use jiff::civil::{Date, Time};

use crate::context::{Context, EvalError};
use crate::eval::field_of;
use crate::value::*;

type Fields = Vec<(String, Value)>;

/// Fields searched for one step.
const FIELDS_PER_STEP: i64 = 8;

fn field_in(fields: &Fields, key: &str) -> Option<Value> {
    fields
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
}

/// Gathers fields in the order first written; a key written again holds a list of every value.
#[derive(Default)]
struct FieldsBuilder {
    fields: Fields,
    at: HashMap<String, usize>,
    repeated: HashMap<usize, Vec<Value>>,
}

impl FieldsBuilder {
    fn spread(value: &Value, into: &mut Vec<Value>) {
        match value {
            Value::List(l) => into.extend(l.items.iter().cloned()),
            v => into.push(v.clone()),
        }
    }
    fn add(&mut self, key: String, value: Value) {
        match self.at.get(&key) {
            None => {
                self.at.insert(key.clone(), self.fields.len());
                self.fields.push((key, value));
            }
            Some(&i) => {
                let first = &self.fields[i].1;
                let all = self.repeated.entry(i).or_insert_with(|| {
                    let mut v = Vec::new();
                    Self::spread(first, &mut v);
                    v
                });
                Self::spread(&value, all);
            }
        }
    }
    fn take(mut self) -> Result<Fields, EvalError> {
        // (In the order the C++'s hash gives them: each a list check of its own, the first error wins.)
        let mut repeated: Vec<_> = self.repeated.into_iter().collect();
        repeated.sort_by_key(|(i, _)| *i);
        for (i, all) in repeated {
            self.fields[i].1 = Value::list(all)?;
        }
        Ok(self.fields)
    }
}

fn is_names_key(key: &str) -> bool {
    matches!(
        canonical_key(key).as_str(),
        "tags" | "tag" | "aliases" | "alias"
    )
}

/// `[[Page]]` written without quotes, which YAML reads as a list holding a list holding "Page".
fn bare_link(v: &MValue, resolve: &mut LinkResolver<'_>) -> Option<Value> {
    let MValue::List(inner) = v else { return None };
    match inner.as_slice() {
        [MValue::String(s)] => Some(Value::link(resolve(s, "", "", false))),
        _ => None,
    }
}

/// `QVariant::toString()` of a scalar frontmatter value.
fn variant_text(v: &MValue) -> String {
    match v {
        MValue::String(s) => s.clone(),
        MValue::Date(d) => format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day()),
        MValue::DateTime(dt) => format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            dt.year(),
            dt.month(),
            dt.day(),
            dt.hour(),
            dt.minute(),
            dt.second()
        ),
        _ => String::new(),
    }
}

/// A frontmatter value as Dataview reads it.
fn from_yaml(
    key: &str,
    v: &MValue,
    resolve: &mut LinkResolver<'_>,
    depth: i32,
) -> Result<Value, EvalError> {
    if depth > 16 {
        return Ok(Value::Null);
    }
    match v {
        MValue::Null => Ok(Value::Null),
        MValue::Bool(b) => Ok(Value::Boolean(*b)),
        MValue::Int(i) => Ok(Value::Number(*i as f64)),
        MValue::Double(d) => Ok(Value::Number(*d)),
        MValue::List(_) | MValue::StringList(_) => {
            let list: Vec<MValue> = match v {
                MValue::List(l) => l.clone(),
                MValue::StringList(l) => l.iter().cloned().map(MValue::String).collect(),
                _ => Vec::new(),
            };
            if list.len() == 1
                && let Some(link) = bare_link(&list[0], resolve)
            {
                return Ok(link);
            }
            let names = is_names_key(key);
            let mut items = Vec::new();
            for item in &list {
                if let Some(link) = bare_link(item, resolve) {
                    items.push(link);
                    continue;
                }
                let value = from_yaml(key, item, resolve, depth + 1)?;
                match value {
                    Value::List(l) if names => items.extend(l.items.iter().cloned()),
                    value => items.push(value),
                }
            }
            Value::list(items)
        }
        MValue::Map(map) => {
            let mut fields = Vec::new();
            for (name, value) in map {
                fields.push((
                    canonical_key(name),
                    from_yaml(name, value, resolve, depth + 1)?,
                ));
            }
            Value::map(fields)
        }
        _ => {
            let s = variant_text(v);
            if is_names_key(key) {
                return parse_field_value(key, &s, resolve);
            }
            if let Some(link) = parse_link_text(&s, resolve) {
                return Ok(link);
            }
            if let Some(date) = parse_date(&s) {
                return Ok(Value::Date(date));
            }
            Ok(Value::string(s))
        }
    }
}

fn skip_pcre_space(s: &str, mut i: usize) -> usize {
    let b = s.as_bytes();
    while i < b.len() && pcre_space(b[i] as char) {
        i += 1;
    }
    i
}

/// `^\s*(?:>\s*)*(?:(?:[-*+]|\d+[.)])\s+)?(?:\[[^\]]?\]\s+)?`: the line without its indentation,
/// list marker, checkbox and quote marks.
fn line_body(line: &str) -> &str {
    let b = line.as_bytes();
    let mut i = skip_pcre_space(line, 0);
    while i < b.len() && b[i] == b'>' {
        i = skip_pcre_space(line, i + 1);
    }
    // (?:(?:[-*+]|\d+[.)])\s+)?
    let mut j = i;
    if j < b.len() && matches!(b[j], b'-' | b'*' | b'+') {
        j += 1;
    } else {
        let d = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > d && j < b.len() && matches!(b[j], b'.' | b')') {
            j += 1;
        } else {
            j = i;
        }
    }
    if j > i && j < b.len() && pcre_space(b[j] as char) {
        i = skip_pcre_space(line, j);
    }
    // (?:\[[^\]]?\]\s+)?
    if i < b.len() && b[i] == b'[' {
        let mut k = i + 1;
        let close = if line[k..].starts_with(']') {
            Some(k)
        } else if let Some(c) = line[k..].chars().next() {
            k += c.len_utf8();
            line[k..].starts_with(']').then_some(k)
        } else {
            None
        };
        if let Some(close) = close
            && close + 1 < b.len()
            && pcre_space(b[close + 1] as char)
        {
            i = skip_pcre_space(line, close + 1);
        }
    }
    &line[i..]
}

/// `^([^\s:\[\]()][^:\[\]()]{0,80}?)::(?:\s+(.*))?$`: a whole-line field's key and value.
fn whole_field(body: &str) -> Option<(&str, &str)> {
    let first = body.chars().next()?;
    if pcre_space(first) || matches!(first, ':' | '[' | ']' | '(' | ')') {
        return None;
    }
    let mut count = 0;
    let mut end = None;
    for (i, c) in body.char_indices().skip(1) {
        if c == ':' {
            end = Some(i);
            break;
        }
        if matches!(c, '[' | ']' | '(' | ')') {
            return None;
        }
        count += 1;
        if count > 80 {
            return None;
        }
    }
    let end = end?;
    let rest = body[end..].strip_prefix("::")?;
    if rest.is_empty() {
        return Some((&body[..end], ""));
    }
    if !rest.chars().next().is_some_and(pcre_space) || rest.contains('\n') {
        return None;
    }
    Some((&body[..end], &rest[skip_pcre_space(rest, 0)..]))
}

/// One alternative of the bracket pattern at `at`: `open` key `::` value `close`.
fn bracket_at(line: &str, at: usize, open: char, close: char) -> Option<(usize, &str, &str)> {
    let rest = line.get(at..)?;
    if !rest.starts_with(open) {
        return None;
    }
    let key_start = at + 1;
    let mut i = key_start;
    let mut count = 0;
    let stops: &[char] = if open == '[' {
        &['[', ']', ':']
    } else {
        &['(', ')', '[', ']', ':']
    };
    loop {
        let c = line[i..].chars().next()?;
        if stops.contains(&c) {
            if c != ':' {
                return None;
            }
            break;
        }
        count += 1;
        if count > 80 {
            return None;
        }
        i += c.len_utf8();
    }
    if count == 0 || !line[i..].starts_with("::") {
        return None;
    }
    let key = &line[key_start..i];
    let value_start = skip_pcre_space(line, i + 2);
    let mut last_non_space = value_start;
    let mut n = 0;
    let mut j = value_start;
    loop {
        let c = line[j..].chars().next()?;
        if c == close {
            break;
        }
        if c == '\n' {
            return None;
        }
        n += 1;
        j += c.len_utf8();
        if !pcre_space(c) {
            last_non_space = j;
            if n > 500 {
                return None;
            }
        }
    }
    Some((
        j + close.len_utf8(),
        key,
        &line[value_start..last_non_space],
    ))
}

/// The `key:: value` fields of a block's own lines.
fn inline_fields(block: &Block, resolve: &mut LinkResolver<'_>) -> Result<Fields, EvalError> {
    let raw: &str = &block.raw;
    if block.kind == BlockKind::Code
        || block.kind == BlockKind::Html
        || (block.kind == BlockKind::Frontmatter && raw.trim().starts_with("---"))
    {
        return Ok(Vec::new());
    }
    if !raw.contains("::") {
        return Ok(Vec::new());
    }
    let mut out = FieldsBuilder::default();
    for line in raw.split('\n') {
        if !line.contains("::") {
            continue;
        }
        let line = line.strip_suffix('\r').unwrap_or(line);
        let body = line_body(line);
        if let Some((key, value)) = whole_field(body)
            && !body.starts_with('[')
            && !body.starts_with('(')
        {
            let key = canonical_key(key);
            if !key.is_empty() && key != "collapsed" && !(key == "id" && !block.id.is_empty()) {
                let v = parse_field_value(&key, value, resolve)?;
                out.add(key, v);
            }
            continue;
        }
        let mut at = 0;
        while at < line.len() {
            let found = bracket_at(line, at, '[', ']').or_else(|| bracket_at(line, at, '(', ')'));
            match found {
                Some((end, key, value)) => {
                    let key = canonical_key(key);
                    if !key.is_empty() {
                        let v = parse_field_value(&key, value, resolve)?;
                        out.add(key, v);
                    }
                    at = end;
                }
                None => {
                    at += line[at..].chars().next().map_or(1, char::len_utf8);
                }
            }
        }
    }
    out.take()
}

fn resolver<'c, 'a>(
    ctx: &'c Context<'a>,
    from: &'c str,
) -> impl FnMut(&str, &str, &str, bool) -> LinkValue + 'c {
    move |target, display, subpath, embed| ctx.resolve_link(target, display, subpath, embed, from)
}

fn tag_value(ctx: &mut Context<'_>, tag: &str) -> String {
    format!("#{}", ctx.tag_display(tag))
}

/// A note's links on lines [from, to] (all of them for None), unique, in document order.
fn links_in(
    ctx: &mut Context<'_>,
    path: &str,
    lines: Option<(usize, usize)>,
) -> Result<Vec<Value>, EvalError> {
    let links = ctx.index().outgoing_links(path);
    ctx.step(links.len() as i64)?;
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for l in &links {
        if let Some((from, to)) = lines
            && (l.link.line < from || l.link.line > to)
        {
            continue;
        }
        let resolved = l.target.is_some();
        let to_block = l.link.kind == LinkKind::BlockRef || !l.link.block_id.is_empty();
        let v = LinkValue {
            path: l
                .target
                .as_ref()
                .map_or_else(|| l.link.target.clone(), |t| t.to_string()),
            display: if l.link.kind == LinkKind::Markdown {
                String::new()
            } else {
                l.link.display.clone()
            },
            subpath: if to_block {
                format!("^{}", l.link.block_id)
            } else {
                l.link.heading.clone()
            },
            embed: matches!(l.link.kind, LinkKind::Embed | LinkKind::BlockEmbed),
            resolved,
        };
        if !seen.insert(format!("{}#{}", v.path, v.subpath)) {
            continue;
        }
        out.push(Value::link(v));
    }
    Ok(out)
}

fn date_of(y: &str, m: &str, d: &str) -> Option<Date> {
    let (y, m, d): (i16, i8, i8) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    if y == 0 {
        return None;
    }
    Date::new(y, m, d).ok()
}

/// A date in a file name: yyyy-MM-dd or yyyyMMdd (the first match of each only).
fn date_in_name(name: &str) -> Option<Date> {
    let b = name.as_bytes();
    let digits = |from: usize, n: usize| {
        from + n <= b.len() && b[from..from + n].iter().all(u8::is_ascii_digit)
    };
    // (\d{4})-(\d{2})-(\d{2})
    if let Some(i) = (0..b.len()).find(|&i| {
        digits(i, 4)
            && b.get(i + 4) == Some(&b'-')
            && digits(i + 5, 2)
            && b.get(i + 7) == Some(&b'-')
            && digits(i + 8, 2)
    }) && let Some(d) = date_of(&name[i..i + 4], &name[i + 5..i + 7], &name[i + 8..i + 10])
    {
        return Some(d);
    }
    // (?<!\d)(\d{4})(\d{2})(\d{2})(?!\d)
    let i = (0..b.len()).find(|&i| {
        digits(i, 8)
            && (i == 0 || !b[i - 1].is_ascii_digit())
            && !b.get(i + 8).is_some_and(u8::is_ascii_digit)
    })?;
    date_of(&name[i..i + 4], &name[i + 4..i + 6], &name[i + 6..i + 8])
}

fn day_of_ms(ms: i64, ctx: &Context<'_>) -> Value {
    match DateValue::instant(ms, true) {
        Some(d) => Value::day(d.date_in(ctx.tz())),
        None => Value::Null,
    }
}

// ---- file ------------------------------------------------------------------------------------------

const FILE_KEYS: [&str; 20] = [
    "name",
    "folder",
    "path",
    "ext",
    "link",
    "size",
    "ctime",
    "cday",
    "mtime",
    "mday",
    "day",
    "tags",
    "etags",
    "inlinks",
    "outlinks",
    "aliases",
    "tasks",
    "lists",
    "frontmatter",
    "starred",
];

struct FileObject {
    path: String,
    note: Arc<ParsedNote>,
    cache: RefCell<HashMap<String, Value>>,
    stat: RefCell<Option<Option<FileStat>>>,
}

impl FileObject {
    fn stat(&self, ctx: &Context<'_>) -> Option<FileStat> {
        if let Some(s) = self.stat.borrow().as_ref() {
            return *s;
        }
        let s = ctx.options().stat.as_ref().and_then(|f| f(&self.path));
        *self.stat.borrow_mut() = Some(s);
        s
    }

    fn compute(&self, key: &str, ctx: &mut Context<'_>) -> Result<Option<Value>, EvalError> {
        let path = self.path.as_str();
        let note = &self.note;
        Ok(Some(match key {
            "name" => Value::string(if note.title.is_empty() {
                paths::page_title(path).to_owned()
            } else {
                note.title.clone()
            }),
            "path" => Value::string(path),
            "folder" => Value::string(paths::dirname(path)),
            "ext" => {
                let ext = paths::extension(path);
                Value::string(ext.strip_prefix('.').unwrap_or(&ext))
            }
            "link" => Value::link(LinkValue {
                path: path.to_owned(),
                resolved: true,
                ..LinkValue::default()
            }),
            "size" => match self.stat(ctx) {
                Some(s) => Value::Number(s.size as f64),
                None => Value::Number(ctx.index().content(path).map_or(0, |c| c.len()) as f64),
            },
            "mtime" | "ctime" | "mday" | "cday" => match self.stat(ctx) {
                Some(s) if s.mtime_ms > 0 => {
                    if key.ends_with("day") {
                        day_of_ms(s.mtime_ms, ctx)
                    } else {
                        DateValue::instant(s.mtime_ms, true).map_or(Value::Null, Value::Date)
                    }
                }
                _ => Value::Null,
            },
            "day" => {
                if let Some(d) = note.journal_date {
                    Value::day(d)
                } else if let Some(d) = date_in_name(&note.title) {
                    Value::day(d)
                } else {
                    let page = ctx.page(path)?;
                    match field_of(&page, "date", ctx)? {
                        Value::Date(d) => Value::day(d.date_in(ctx.tz())),
                        _ => Value::Null,
                    }
                }
            }
            "tags" | "etags" => {
                let mut out = Vec::new();
                let mut seen = HashSet::new();
                let mut add = |form: &str, ctx: &mut Context<'_>, out: &mut Vec<Value>| {
                    if seen.insert(form.to_owned()) {
                        out.push(Value::string(tag_value(ctx, form)));
                    }
                };
                for tag in &note.tags {
                    if key == "tags" {
                        for (i, _) in tag.match_indices('/') {
                            add(&tag[..i], ctx, &mut out);
                        }
                    }
                    add(tag, ctx, &mut out);
                }
                Value::list(out)?
            }
            "inlinks" => {
                let mut out = Vec::new();
                let mut seen = HashSet::new();
                for b in ctx.index().backlinks(path) {
                    if seen.insert(b.path.clone()) {
                        out.push(Value::link(LinkValue {
                            path: b.path.to_string(),
                            resolved: true,
                            ..LinkValue::default()
                        }));
                    }
                }
                Value::list(out)?
            }
            "outlinks" => Value::list(links_in(ctx, path, None)?)?,
            "aliases" => Value::list(
                note.aliases
                    .iter()
                    .map(|a| Value::string(a.clone()))
                    .collect(),
            )?,
            "tasks" => Value::list(ctx.tasks_of(path)?)?,
            "lists" => Value::list(ctx.lists_of(path)?)?,
            "frontmatter" => {
                let fm = MValue::Map(note.frontmatter.clone());
                let mut resolve = resolver(ctx, path);
                from_yaml("frontmatter", &fm, &mut resolve, 0)?
            }
            "starred" => Value::Boolean(false),
            _ => return Ok(None),
        }))
    }
}

impl Object for FileObject {
    fn field(&self, key: &str, ctx: &mut Context<'_>) -> Result<Option<Value>, EvalError> {
        if let Some(v) = self.cache.borrow().get(key) {
            return Ok(Some(v.clone()));
        }
        let v = self.compute(key, ctx)?;
        if let Some(v) = &v {
            self.cache.borrow_mut().insert(key.to_owned(), v.clone());
        }
        Ok(v)
    }
    fn keys(&self, _: &mut Context<'_>) -> Result<Vec<String>, EvalError> {
        Ok(FILE_KEYS.iter().map(|k| (*k).to_owned()).collect())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

// ---- a file that is no note ------------------------------------------------------------------------

const ATTACHMENT_KEYS: [&str; 18] = [
    "name",
    "folder",
    "path",
    "ext",
    "link",
    "size",
    "ctime",
    "cday",
    "mtime",
    "mday",
    "tags",
    "etags",
    "inlinks",
    "outlinks",
    "aliases",
    "tasks",
    "lists",
    "frontmatter",
];

struct AttachmentObject {
    path: String,
}

impl Object for AttachmentObject {
    fn field(&self, key: &str, ctx: &mut Context<'_>) -> Result<Option<Value>, EvalError> {
        let path = self.path.as_str();
        let ext = paths::extension(path);
        Ok(Some(match key {
            "name" => {
                // Cut at the original name's last dot: `ext` is lower-cased, and lower-casing can
                // change a letter's byte length ("\u{212A}" → "k", "\u{130}" → "i\u{307}").
                let base = paths::basename(path);
                Value::string(match base.rfind('.') {
                    Some(i) if i > 0 => &base[..i],
                    _ => base,
                })
            }
            "path" => Value::string(path),
            "folder" => Value::string(paths::dirname(path)),
            "ext" => Value::string(ext.strip_prefix('.').unwrap_or(&ext)),
            "link" => Value::link(LinkValue {
                path: path.to_owned(),
                resolved: ctx.index().contains(path),
                ..LinkValue::default()
            }),
            "size" | "mtime" | "ctime" | "mday" | "cday" => {
                let Some(s) = ctx.options().stat.as_ref().and_then(|f| f(path)) else {
                    return Ok(Some(Value::Null));
                };
                if key == "size" {
                    Value::Number(s.size as f64)
                } else if s.mtime_ms <= 0 {
                    Value::Null
                } else if key.ends_with("day") {
                    day_of_ms(s.mtime_ms, ctx)
                } else {
                    DateValue::instant(s.mtime_ms, true).map_or(Value::Null, Value::Date)
                }
            }
            "inlinks" => {
                let mut out = Vec::new();
                let mut seen = HashSet::new();
                for b in ctx.index().backlinks(path) {
                    if seen.insert(b.path.clone()) {
                        out.push(Value::link(LinkValue {
                            path: b.path.to_string(),
                            resolved: true,
                            ..LinkValue::default()
                        }));
                    }
                }
                Value::list(out)?
            }
            "frontmatter" => Value::map(Vec::new())?,
            k if ATTACHMENT_KEYS.contains(&k) => Value::list(Vec::new())?,
            _ => return Ok(None),
        }))
    }
    fn keys(&self, _: &mut Context<'_>) -> Result<Vec<String>, EvalError> {
        Ok(ATTACHMENT_KEYS.iter().map(|k| (*k).to_owned()).collect())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The object of a file that is no note (`AttachmentObject`).
pub(crate) fn attachment_object(path: &str) -> Result<Value, EvalError> {
    Value::object(Rc::new(AttachmentObject {
        path: path.to_owned(),
    }))
}

/// Is `v` a file object (FileObject, AttachmentObject)?
pub(crate) fn is_file_object_ptr(o: &dyn Object) -> bool {
    o.as_any().is::<FileObject>() || o.as_any().is::<AttachmentObject>()
}

// ---- page ------------------------------------------------------------------------------------------

struct PageObject {
    path: String,
    note: Arc<ParsedNote>,
    fields: RefCell<Option<Rc<Fields>>>,
    file: RefCell<Option<Value>>,
}

impl PageObject {
    fn fields(&self, ctx: &mut Context<'_>) -> Result<Rc<Fields>, EvalError> {
        if let Some(f) = self.fields.borrow().as_ref() {
            return Ok(f.clone());
        }
        let mut out = FieldsBuilder::default();
        {
            let mut resolve = resolver(ctx, &self.path);
            for (name, value) in &self.note.frontmatter {
                let key = canonical_key(name);
                if !key.is_empty() {
                    let v = from_yaml(name, value, &mut resolve, 0)?;
                    out.add(key, v);
                }
            }
        }
        for b in &self.note.blocks {
            ctx.step(1)?;
            let own = {
                let mut resolve = resolver(ctx, &self.path);
                inline_fields(b, &mut resolve)?
            };
            for (k, v) in own {
                out.add(k, v);
            }
        }
        let fields = Rc::new(out.take()?);
        *self.fields.borrow_mut() = Some(fields.clone());
        Ok(fields)
    }
}

impl Object for PageObject {
    fn field(&self, key: &str, ctx: &mut Context<'_>) -> Result<Option<Value>, EvalError> {
        if key == "file" {
            if let Some(f) = self.file.borrow().as_ref() {
                return Ok(Some(f.clone()));
            }
            let f = Value::object(Rc::new(FileObject {
                path: self.path.clone(),
                note: self.note.clone(),
                cache: RefCell::default(),
                stat: RefCell::default(),
            }))?;
            *self.file.borrow_mut() = Some(f.clone());
            return Ok(Some(f));
        }
        let fields = self.fields(ctx)?;
        ctx.step(fields.len() as i64 / FIELDS_PER_STEP)?;
        Ok(field_in(&fields, key))
    }
    fn keys(&self, ctx: &mut Context<'_>) -> Result<Vec<String>, EvalError> {
        let mut out = vec!["file".to_owned()];
        out.extend(self.fields(ctx)?.iter().map(|(k, _)| k.clone()));
        Ok(out)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The page object of a note.
pub(crate) fn page_object(path: &str, note: Arc<ParsedNote>) -> Result<Value, EvalError> {
    Value::object(Rc::new(PageObject {
        path: path.to_owned(),
        note,
        fields: RefCell::default(),
        file: RefCell::default(),
    }))
}

// ---- list items and tasks --------------------------------------------------------------------------

const ITEM_KEYS: [&str; 23] = [
    "status",
    "checked",
    "completed",
    "fullycompleted",
    "text",
    "visual",
    "line",
    "linecount",
    "path",
    "section",
    "link",
    "tags",
    "outlinks",
    "children",
    "task",
    "annotated",
    "parent",
    "blockid",
    "created",
    "due",
    "start",
    "scheduled",
    "completion",
];

struct ItemObject {
    path: String,
    note: Arc<ParsedNote>,
    index: usize,
    own: RefCell<Option<Rc<Fields>>>,
}

impl ItemObject {
    fn block(&self) -> &Block {
        &self.note.blocks[self.index]
    }
    fn own(&self, ctx: &mut Context<'_>) -> Result<Rc<Fields>, EvalError> {
        if let Some(f) = self.own.borrow().as_ref() {
            return Ok(f.clone());
        }
        let mut resolve = resolver(ctx, &self.path);
        let f = Rc::new(inline_fields(self.block(), &mut resolve)?);
        *self.own.borrow_mut() = Some(f.clone());
        Ok(f)
    }
    fn fully_completed(&self, ctx: &mut Context<'_>) -> Result<bool, EvalError> {
        let mut pending = vec![self.index];
        while let Some(i) = pending.pop() {
            let Some(b) = self.note.blocks.get(i) else {
                continue;
            };
            ctx.step(1)?;
            let open = match &b.task {
                Some(t) => t.status != TaskStatus::Done,
                None => i == self.index,
            };
            if open {
                return Ok(false);
            }
            pending.extend_from_slice(&b.children);
        }
        Ok(true)
    }
    fn section(&self, ctx: &mut Context<'_>) -> Result<LinkValue, EvalError> {
        let line = self.block().line;
        let mut heading = String::new();
        for h in &self.note.headings {
            if h.line > line {
                break;
            }
            ctx.step(1)?;
            heading = h.text.clone();
        }
        Ok(LinkValue {
            path: self.path.clone(),
            subpath: heading,
            resolved: true,
            ..LinkValue::default()
        })
    }
}

fn spec_value(d: &Option<brulion_dates::DateSpec>) -> Value {
    match d {
        Some(s) => Value::Date(DateValue::civil(
            s.date.to_datetime(s.time.unwrap_or(Time::midnight())),
            s.time.is_some(),
        )),
        None => Value::Null,
    }
}

impl Object for ItemObject {
    fn field(&self, key: &str, ctx: &mut Context<'_>) -> Result<Option<Value>, EvalError> {
        let own = self.own(ctx)?;
        ctx.step(own.len() as i64 / FIELDS_PER_STEP)?;
        if let Some(v) = field_in(&own, key) {
            return Ok(Some(v));
        }
        let b = self.block();
        let t = b.task.as_deref();
        let day = |d: Option<Date>| d.map_or(Value::Null, Value::day);
        Ok(Some(match key {
            "status" => t.map_or(Value::Null, |t| Value::string(t.marker.clone())),
            "checked" => Value::Boolean(t.is_some_and(|t| t.status != TaskStatus::Todo)),
            "completed" => Value::Boolean(t.is_some_and(|t| t.status == TaskStatus::Done)),
            "fullycompleted" => Value::Boolean(self.fully_completed(ctx)?),
            "text" | "visual" => {
                Value::string(t.map_or_else(|| b.text.to_string(), |t| t.text.clone()))
            }
            "line" => Value::Number(b.line as f64),
            "linecount" => Value::Number(b.own_end_line as f64 - b.line as f64 + 1.0),
            "path" => Value::string(self.path.clone()),
            "section" => Value::link(self.section(ctx)?),
            "link" => {
                if !b.id.is_empty() {
                    Value::link(LinkValue {
                        path: self.path.clone(),
                        subpath: format!("^{}", b.id),
                        resolved: true,
                        ..LinkValue::default()
                    })
                } else {
                    Value::link(self.section(ctx)?)
                }
            }
            "tags" => {
                let mut out = Vec::new();
                for tag in &b.tags {
                    out.push(Value::string(tag_value(ctx, tag)));
                }
                Value::list(out)?
            }
            "outlinks" => Value::list(links_in(ctx, &self.path, Some((b.line, b.own_end_line)))?)?,
            "children" | "subtasks" => {
                let mut out = Vec::new();
                for &c in &b.children {
                    if self
                        .note
                        .blocks
                        .get(c)
                        .is_some_and(|c| c.kind == BlockKind::ListItem)
                    {
                        out.push(ctx.item(&self.path, c)?);
                    }
                }
                ctx.list(out)?
            }
            "task" => Value::Boolean(t.is_some()),
            "annotated" => Value::Boolean(!own.is_empty()),
            "parent" => match b.parent.and_then(|p| self.note.blocks.get(p)) {
                Some(p) if p.kind == BlockKind::ListItem => Value::Number(p.line as f64),
                _ => Value::Null,
            },
            "blockid" => {
                if b.id.is_empty() {
                    Value::Null
                } else {
                    Value::string(b.id.clone())
                }
            }
            "created" => t.map_or(Value::Null, |t| day(t.created)),
            "due" => t.map_or(Value::Null, |t| spec_value(&t.due)),
            "start" => t.map_or(Value::Null, |t| spec_value(&t.start)),
            "scheduled" => t.map_or(Value::Null, |t| spec_value(&t.scheduled)),
            "completion" => t.map_or(Value::Null, |t| day(t.done_date)),
            _ => {
                let page = ctx.page(&self.path)?;
                if let Value::Object(o) = &page {
                    return o.field(key, ctx);
                }
                return Ok(None);
            }
        }))
    }
    fn keys(&self, ctx: &mut Context<'_>) -> Result<Vec<String>, EvalError> {
        let mut out: Vec<String> = ITEM_KEYS.iter().map(|k| (*k).to_owned()).collect();
        out.extend(self.own(ctx)?.iter().map(|(k, _)| k.clone()));
        Ok(out)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The object of a list item or task.
pub(crate) fn item_object(
    path: &str,
    note: Arc<ParsedNote>,
    index: usize,
) -> Result<Value, EvalError> {
    Value::object(Rc::new(ItemObject {
        path: path.to_owned(),
        note,
        index,
        own: RefCell::default(),
    }))
}
