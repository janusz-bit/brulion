//! A drawing written back into the JSON it was read from. Only what changed since goes in, in the
//! file's own layout; every other byte stays: the order of the keys, the numbers as they were
//! typed, the fields, elements and files Brulion does not know. (`scene_object` writes the whole
//! scene anew instead: keys sorted, foreign elements last.)

use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};

use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json, value_eq};

use crate::excalidraw::{
    app_state_json, as_read, element_from_json, indices_rise, scene_root, written_elements,
};
use crate::excalidrawmd::{EMBEDDED_FILE_KEY, bury, fit_text_ids, shown_text, stringify_json};
use crate::model::{Drawing, Element, ElementType, has_points, round2};

/// A scene written back, and what of it a plugin file keeps beside the scene.
pub(crate) struct Kept {
    pub json: Vec<u8>,
    /// The texts whose entry in "## Text Elements" changes, by id; `None`: the text is gone.
    pub texts: HashMap<String, Option<String>>,
}

/// `json` with `new` in place of `read`, the drawing `json` holds. In a file of the Obsidian plugin
/// (`plugin`: the time of the edit) an erased element stays as a deleted one. `None`: no scene.
pub(crate) fn scene_with(
    json: &[u8],
    read: &Drawing,
    new: &Drawing,
    plugin: Option<i64>,
) -> Option<Kept> {
    let root = scene_root(json)?;
    let from = json.iter().position(|&c| c == b'{')?;
    let to = value_end(json, from);
    let text = &json[from..to];
    let layout = Layout::of(text);

    let raw = root.value("elements").items();
    let list = parts(text)
        .iter()
        .rfind(|p| key_of(&text[p.from..p.value]) == "elements")
        .map_or(&b"[]"[..], |p| &text[p.value..p.to]);
    let spans = parts(list);
    // The places of the elements Brulion draws: `there[k]` is the file's `drawn[k]`.
    let mut drawn: Vec<usize> = (0..raw.len())
        .filter(|&i| {
            raw[i]
                .as_object()
                .is_some_and(|e| !is_deleted(&raw[i]) && element_from_json(e).is_some())
        })
        .collect();
    if spans.len() != raw.len() || drawn.len() != read.strokes.len() {
        return None;
    }

    // After the drawn ones those deleted and drawn again: they go on where they are.
    let mut there = Cow::Borrowed(&read.strokes[..]);
    let known = new.strokes.iter().filter(|s| !s.element.is_empty());
    let mut back: HashSet<&str> = known.map(|s| s.id.as_str()).collect();
    for s in &read.strokes {
        back.remove(s.id.as_str());
    }
    for (i, v) in raw.iter().enumerate().filter(|(_, v)| is_deleted(v)) {
        if let Some(s) = v.as_object().and_then(element_from_json)
            && !s.id.is_empty()
            && back.remove(s.id.as_str())
        {
            there.to_mut().push(s);
            drawn.push(i);
        }
    }

    let partner = partners(&there, new, raw, &drawn);
    let was_deleted = |k: usize| k >= read.strokes.len();
    let changed: Vec<bool> = new.strokes.iter().map(|s| !as_read(s)).collect();
    let mut rewrite = vec![false; there.len()];
    for (k, changed) in partner.iter().zip(&changed) {
        if let Some(k) = k {
            rewrite[*k] = *changed;
        }
    }
    // The same fields written over in both, so that they differ in what was changed only.
    let mut was = written_elements(&there, &rewrite);
    let mut now = written_elements(&new.strokes, &changed);
    for (k, now) in partner.iter().zip(&now) {
        if let Some(k) = *k
            && let Some(e) = raw[drawn[k]].as_object()
        {
            if was_deleted(k) {
                was[k].insert("isDeleted", true);
            }
            place_as_in_file(there[k].r#type, e, &mut was[k], now);
        }
    }

    let mut texts = HashMap::new();
    if plugin.is_some() {
        write_raw_texts(
            new,
            &was,
            &mut now,
            &partner,
            read.strokes.len(),
            &mut texts,
        );
    }
    let mut ids: HashSet<String> = now.iter().map(|e| e.value("id").to_qstring()).collect();
    ids.remove("");
    // Drawn again since it was deleted: newer than the deletion the file has.
    let deleted: HashMap<String, i64> = raw
        .iter()
        .filter(|v| is_deleted(v))
        .map(|v| (v.get("id").to_qstring(), v.get("version").to_integer_or(1)))
        .collect();
    for (e, _) in now
        .iter_mut()
        .zip(&partner)
        .filter(|(_, k)| k.is_none_or(was_deleted))
    {
        if let Some(version) = deleted.get(&e.value("id").to_qstring()) {
            let version = version
                .saturating_add(1)
                .max(e.value("version").to_integer_or(1));
            e.insert("version", version);
        }
    }

    // The elements in the board's order, each of the others after the one it came after.
    let present: HashSet<usize> = partner.iter().flatten().map(|&k| drawn[k]).collect();
    let is_drawn: HashSet<usize> = drawn.iter().copied().collect();
    let mut after: HashMap<Option<usize>, Vec<Piece>> = HashMap::new();
    let mut last = None;
    for (i, v) in raw.iter().enumerate() {
        if present.contains(&i) {
            last = Some(i);
            continue;
        }
        let id = v.get("id").to_qstring();
        let erased = is_drawn.contains(&i);
        if (erased || is_deleted(v)) && ids.contains(&id) {
            continue;
        }
        let span = &list[spans[i].from..spans[i].to];
        let text = if erased {
            texts.insert(id.clone(), None);
            match (plugin, v.as_object()) {
                (Some(at), Some(e)) if !id.is_empty() => {
                    layout.object(span, e, &bury(e, at), None, 2)
                }
                _ => continue,
            }
        } else {
            span.to_vec()
        };
        after
            .entry(last)
            .or_default()
            .push(Piece { of: Some(i), text });
    }
    let mut order = after.remove(&None).unwrap_or_default();
    for (j, k) in partner.iter().enumerate() {
        let of = k.map(|k| drawn[k]);
        let text = match (*k, of) {
            (Some(k), Some(i)) => {
                layout.object(&list[spans[i].from..spans[i].to], &was[k], &now[j], None, 2)
            }
            _ => layout.json(&Value::Object(now[j].clone()), 2),
        };
        order.push(Piece { of, text });
        if of.is_some() {
            order.extend(after.remove(&of).unwrap_or_default());
        }
    }
    // Reordered: Excalidraw makes the fractional indices anew when they are left out.
    let index = |i: usize| raw[i].get("index").as_str();
    if indices_rise((0..raw.len()).filter_map(index))
        && !indices_rise(order.iter().filter_map(|p| index(p.of?)))
    {
        let mut indexed = Object::new();
        indexed.insert("index", Value::Null);
        for piece in &mut order {
            if piece.of.and_then(index).is_some() {
                piece.text = layout.object(&piece.text, &indexed, &Object::new(), None, 2);
            }
        }
    }
    let elements = layout.compose(list, &spans, order, 1);

    let (gone, added) = changed_files(&root, read, new, &present, &drawn, &now, plugin.is_some());
    let side = |drawing: &Drawing, files: Object| {
        let mut side = drawing.scene.clone();
        side.insert("appState", app_state_json(drawing));
        side.insert("files", files);
        side
    };
    let written = layout.object(
        text,
        &side(read, gone),
        &side(new, added),
        (elements != list).then_some(("elements", elements)),
        0,
    );
    Some(Kept {
        json: [&json[..from], &written, &json[to..]].concat(),
        texts,
    })
}

fn is_deleted(v: &Value) -> bool {
    v.get("isDeleted").to_bool()
}

/// What says where an element is and how large. Its reader takes it together.
const PLACE: [&str; 6] = ["x", "y", "width", "height", "points", "lastCommittedPoint"];

/// A file may say a place in a way Brulion never does: a negative size, points that do not start
/// at 0, 0. When such a place changed, `was` gets it as the file has it (`e`), so that all of it
/// is written anew: a new `x` beside the old width would be another place.
fn place_as_in_file(t: ElementType, e: &Object, was: &mut Object, now: &Object) {
    let start = e.value("points").at(0);
    let as_written = if has_points(t) {
        (0..2).all(|i| round2(start.at(i).to_double()) == 0.0)
    } else {
        ["width", "height"]
            .iter()
            .all(|key| e.value(key).to_double() >= 0.0)
    };
    if as_written || PLACE.iter().all(|key| same(was.value(key), now.value(key))) {
        return;
    }
    for key in PLACE {
        match e.value(key) {
            Value::Undefined => drop(was.remove(key)),
            in_file => was.insert(key, in_file.clone()),
        }
    }
}

/// Which of the file's elements `there` each of `new`'s was made from.
fn partners(
    there: &[Element],
    new: &Drawing,
    raw: &[Value],
    drawn: &[usize],
) -> Vec<Option<usize>> {
    let mut by_id: HashMap<String, VecDeque<usize>> = HashMap::new();
    for (k, s) in there.iter().enumerate() {
        by_id
            .entry(s.element.value("id").to_qstring())
            .or_default()
            .push_back(k);
    }
    new.strokes
        .iter()
        .map(|s| {
            let id = s.element.value("id").to_qstring();
            if s.element.is_empty() || !(id.is_empty() || id == s.id) {
                return None;
            }
            let those = by_id.get_mut(&id).filter(|those| !those.is_empty())?;
            // (More than one: a damaged scene, its elements told apart by all they hold.)
            let at = if those.len() == 1 {
                0
            } else {
                let as_in_file = |&k: &usize| {
                    raw[drawn[k]]
                        .as_object()
                        .is_some_and(|e| same_object(e, &s.element))
                };
                those.iter().position(as_in_file).unwrap_or(0)
            };
            those.remove(at)
        })
        .collect()
}

/// The plugin takes a text from its entry and `rawText` before the scene's: both get the new text
/// where it changed, a text the file has not yet its `rawText` and an id the entries can have. (The
/// partners from `deleted` on were deleted: their entries are gone.)
fn write_raw_texts(
    new: &Drawing,
    was: &[Object],
    now: &mut [Object],
    partner: &[Option<usize>],
    deleted: usize,
    texts: &mut HashMap<String, Option<String>>,
) {
    for (j, e) in now.iter_mut().enumerate() {
        if e.value("type").as_str() != Some("text") {
            continue;
        }
        let shown = shown_text(e);
        match partner[j].filter(|&k| k < deleted) {
            Some(k) if shown_text(&was[k]) != shown => {
                texts.insert(e.value("id").to_qstring(), Some(shown.clone()));
                e.insert("rawText", shown);
            }
            Some(_) => {}
            None => {
                let base = &new.strokes[j].element;
                if !e.value("rawText").is_string() || shown_text(base) != shown {
                    e.insert("rawText", shown);
                }
            }
        }
    }
    let mut added: Vec<&mut Object> = now
        .iter_mut()
        .zip(partner)
        .filter_map(|(e, k)| k.is_none().then_some(e))
        .collect();
    fit_text_ids(&mut added);
}

/// The pictures' data that goes with the last element showing it, and that a new one brings.
fn changed_files(
    root: &Object,
    read: &Drawing,
    new: &Drawing,
    present: &HashSet<usize>,
    drawn: &[usize],
    now: &[Object],
    plugin: bool,
) -> (Object, Object) {
    let in_file = root.value("files").to_object();
    let raw = root.value("elements").items();
    let is_drawn: HashSet<usize> = drawn.iter().copied().collect();
    let mut used: HashSet<String> = now.iter().map(|e| e.value("fileId").to_qstring()).collect();
    for (i, v) in raw.iter().enumerate() {
        if !is_drawn.contains(&i) {
            used.insert(v.get("fileId").to_qstring());
        }
    }
    let mut gone = Object::new();
    for (s, i) in read.strokes.iter().zip(drawn) {
        if !present.contains(i) && !used.contains(&s.file_id) && in_file.contains_key(&s.file_id) {
            gone.insert(s.file_id.as_str(), true);
        }
    }
    let mut added = Object::new();
    for (id, file) in new.files.iter() {
        if used.contains(id.as_str())
            && !in_file.contains_key(id.as_str())
            && !(plugin && file.get(EMBEDDED_FILE_KEY).to_bool())
        {
            added.insert(id.clone(), file.clone());
        }
    }
    (gone, added)
}

/// A part of a container as it is written: the one it was in the file (`None`: a new one).
struct Piece {
    of: Option<usize>,
    text: Vec<u8>,
}

/// A member of an object (`from`: its key) or an item of an array.
struct Part {
    from: usize,
    value: usize,
    to: usize,
}

fn skip_space(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r') {
        i += 1;
    }
    i
}

fn string_end(b: &[u8], from: usize) -> usize {
    let mut i = from + 1;
    while i < b.len() && b[i] != b'"' {
        i += if b[i] == b'\\' { 2 } else { 1 };
    }
    (i + 1).min(b.len())
}

/// Where the value starting at `from` ends. (The text was parsed before: it is JSON.)
fn value_end(b: &[u8], from: usize) -> usize {
    match b.get(from) {
        Some(b'"') => string_end(b, from),
        Some(b'{' | b'[') => {
            let mut depth = 0usize;
            let mut i = from;
            while i < b.len() {
                match b[i] {
                    b'"' => {
                        i = string_end(b, i);
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => depth -= 1,
                    _ => {}
                }
                i += 1;
                if depth == 0 {
                    return i;
                }
            }
            b.len()
        }
        _ => b[from..]
            .iter()
            .position(|c| matches!(c, b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r'))
            .map_or(b.len(), |n| from + n),
    }
}

/// The members or items of the container `text`.
fn parts(text: &[u8]) -> Vec<Part> {
    let object = text[0] == b'{';
    let mut out = Vec::new();
    let mut i = skip_space(text, 1);
    while i < text.len() && !matches!(text[i], b'}' | b']') {
        let from = i;
        if object {
            i = skip_space(text, string_end(text, i));
            i = skip_space(text, i + 1); // (past the colon)
        }
        let value = i;
        i = value_end(text, i);
        out.push(Part { from, value, to: i });
        i = skip_space(text, i);
        if text.get(i) == Some(&b',') {
            i = skip_space(text, i + 1);
        }
    }
    out
}

/// The key a member's text starts with.
fn key_of(member: &[u8]) -> String {
    let key = &member[..string_end(member, 0)];
    parse(&[b"[", key, b"]"].concat()).map_or_else(|_| String::new(), |v| v.at(0).to_qstring())
}

/// Equal as JSON: `1` and `1.0` are one number.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y))
        }
        (Value::Object(x), Value::Object(y)) => same_object(x, y),
        _ => value_eq(a, b),
    }
}

fn same_object(a: &Object, b: &Object) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|((ka, va), (kb, vb))| ka == kb && same(va, vb))
}

/// How a file's JSON is laid out: what new parts of it follow.
struct Layout {
    /// A level's indent; `None`: all on one line.
    indent: Option<Vec<u8>>,
    eol: &'static [u8],
}

impl Layout {
    fn of(root: &[u8]) -> Layout {
        let lead = &root[1..skip_space(root, 1)];
        Layout {
            indent: lead
                .iter()
                .rposition(|&c| c == b'\n')
                .map(|i| lead[i + 1..].to_vec()),
            eol: if lead.contains(&b'\r') {
                b"\r\n"
            } else {
                b"\n"
            },
        }
    }

    fn new_line(&self, depth: usize) -> Vec<u8> {
        match &self.indent {
            Some(indent) => [self.eol, &indent.repeat(depth)].concat(),
            None => Vec::new(),
        }
    }

    /// `value`, `depth` levels deep.
    fn json(&self, value: &Value, depth: usize) -> Vec<u8> {
        let Some(indent) = &self.indent else {
            return match value {
                Value::Object(_) | Value::Array(_) => {
                    to_json(value, JsonFormat::Compact).into_bytes()
                }
                _ => stringify_json(value, b""),
            };
        };
        // (A line break inside a string is escaped: these are the layout's own.)
        stringify_json(value, indent)
            .split(|&c| c == b'\n')
            .collect::<Vec<_>>()
            .join(&self.new_line(depth)[..])
    }

    /// The container `text` (its parts: `parts`) with `pieces` in place of what it held; the spaces
    /// and commas between those that stay stay too.
    fn compose(&self, text: &[u8], parts: &[Part], pieces: Vec<Piece>, depth: usize) -> Vec<u8> {
        let close = if text[0] == b'{' { b'}' } else { b']' };
        if pieces.is_empty() {
            return if parts.is_empty() {
                text.to_vec()
            } else {
                vec![text[0], close]
            };
        }
        let first = match parts.first() {
            Some(first) => text[1..first.from].to_vec(),
            None => self.new_line(depth + 1),
        };
        let between = match parts {
            [first, second, ..] => text[first.to..second.from].to_vec(),
            _ => [b",", &first[..]].concat(),
        };
        let mut out = vec![text[0]];
        for (n, piece) in pieces.iter().enumerate() {
            out.extend_from_slice(match piece.of {
                _ if n == 0 => &first[..],
                Some(i) if i > 0 => &text[parts[i - 1].to..parts[i].from],
                _ => &between[..],
            });
            out.extend_from_slice(&piece.text);
        }
        match parts.last() {
            Some(last) => out.extend_from_slice(&text[last.to..]),
            None => {
                out.extend_from_slice(&self.new_line(depth));
                out.push(close);
            }
        }
        out
    }

    /// The object `text` with what `now` has otherwise than `was`, and `set` in place of a member.
    fn object(
        &self,
        text: &[u8],
        was: &Object,
        now: &Object,
        set: Option<(&str, Vec<u8>)>,
        depth: usize,
    ) -> Vec<u8> {
        if set.is_none() && same_object(was, now) {
            return text.to_vec();
        }
        let parts = parts(text);
        let keys: Vec<String> = parts
            .iter()
            .map(|p| key_of(&text[p.from..p.value]))
            .collect();
        // (Of a key written twice the last one counts.)
        let counts: HashMap<&str, usize> = keys
            .iter()
            .enumerate()
            .map(|(i, k)| (k.as_str(), i))
            .collect();
        let mut pieces = Vec::with_capacity(parts.len());
        for (i, part) in parts.iter().enumerate() {
            let key = keys[i].as_str();
            let (old, new) = (was.value(key), now.value(key));
            let value = &text[part.value..part.to];
            let value = match &set {
                _ if counts[key] != i => value.to_vec(),
                Some((name, value)) if *name == key => value.clone(),
                _ if same(old, new) => value.to_vec(),
                _ if new.is_undefined() => continue,
                _ => self.changed(key, value, old, new, depth + 1),
            };
            pieces.push(Piece {
                of: Some(i),
                text: [&text[part.from..part.value], &value].concat(),
            });
        }
        let colon: &[u8] = if self.indent.is_some() { b": " } else { b":" };
        let mut add = |key: &Value, value: &[u8]| {
            pieces.push(Piece {
                of: None,
                text: [&stringify_json(key, b""), colon, value].concat(),
            });
        };
        for (key, value) in now.iter() {
            if !counts.contains_key(key.as_str()) && !same(was.value(key.as_str()), value) {
                let value = self.json(value, depth + 1);
                add(&Value::String(key.clone()), &value);
            }
        }
        if let Some((key, value)) = set.filter(|(key, _)| !counts.contains_key(key)) {
            add(&Value::from(key), &value);
        }
        self.compose(text, &parts, pieces, depth)
    }

    /// The member `key`, whose value the file has as `text`, where `was` became `now`.
    fn changed(&self, key: &str, text: &[u8], was: &Value, now: &Value, depth: usize) -> Vec<u8> {
        match (was, now, text.first()) {
            (Value::Object(was), Value::Object(now), Some(b'{')) => {
                self.object(text, was, now, None, depth)
            }
            _ if key == "boundElements" => self.bound(text, was, now, depth),
            (Value::Array(was), Value::Array(now), Some(b'[')) if was.len() == now.len() => {
                let parts = parts(text);
                if parts.len() != now.len() {
                    return self.json(&Value::Array(now.clone()), depth);
                }
                let pieces = (0..parts.len())
                    .map(|i| {
                        let text = &text[parts[i].value..parts[i].to];
                        Piece {
                            of: Some(i),
                            text: if same(&was[i], &now[i]) {
                                text.to_vec()
                            } else {
                                self.changed("", text, &was[i], &now[i], depth + 1)
                            },
                        }
                    })
                    .collect();
                self.compose(text, &parts, pieces, depth)
            }
            _ => self.json(now, depth),
        }
    }

    /// An element's `boundElements`: also what it is bound to that Brulion does not draw stays, and
    /// an element that is there again is not listed twice.
    fn bound(&self, text: &[u8], was: &Value, now: &Value, depth: usize) -> Vec<u8> {
        let has = |list: &[Value], v: &Value| {
            let id = v.get("id").to_qstring();
            list.iter().any(|x| x.get("id").to_qstring() == id)
        };
        let (was, now) = (was.items(), now.items());
        let text = if text.first() == Some(&b'[') {
            text
        } else {
            &b"[]"[..]
        };
        let in_file = parse(text).map(|v| v.to_array()).unwrap_or_default();
        let parts = parts(text);
        let mut pieces: Vec<Piece> = parts
            .iter()
            .zip(&in_file)
            .enumerate()
            .filter(|(_, (_, v))| !has(was, v) || has(now, v))
            .map(|(i, (part, _))| Piece {
                of: Some(i),
                text: text[part.from..part.to].to_vec(),
            })
            .collect();
        for v in now.iter().filter(|v| !has(was, v) && !has(&in_file, v)) {
            pieces.push(Piece {
                of: None,
                text: self.json(v, depth + 1),
            });
        }
        if pieces.is_empty() {
            return b"null".to_vec();
        }
        self.compose(text, &parts, pieces, depth)
    }
}
