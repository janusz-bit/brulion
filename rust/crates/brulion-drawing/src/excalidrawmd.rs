//! The files of the Obsidian Excalidraw plugin (`*.excalidraw.md`; `drawing/excalidrawmd.h`):
//! Markdown whose frontmatter has the key `excalidraw-plugin`, the scene in a code block under
//! "## Drawing" (` ```compressed-json ` — LZ-String base64 in lines of 256 characters — or
//! ` ```json `), the text elements' Markdown in "## Text Elements". Brulion rewrites only the
//! block and the entries of text elements whose text it changed or removed; every other byte
//! stays as it was. Elements read and gone are written as tombstones (`isDeleted: true`).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use brulion_qtjson::{JsonFormat, Object, Value, to_json};

use crate::excalidraw::{MAX_SCENE_BYTES, find, scene_from_object, scene_object, scene_root};
use crate::keep::scene_with;
use crate::lzstring;
use crate::model::*;
use brulion_qtjson::value_eq;

/// The frontmatter key of the Obsidian Excalidraw plugin.
pub const EXCALIDRAW_PLUGIN_KEY: &str = "excalidraw-plugin";
/// The mark of a scene file entry the app made of an embedded picture.
pub const EMBEDDED_FILE_KEY: &str = "brulionEmbedded";

/// Lines of the compressed block.
const COMPRESSED_LINE: usize = 256;

/// How the file keeps its scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Encoding {
    #[default]
    CompressedJson,
    Json,
    /// The plugin's oldest form: the scene as one line after "# Drawing" — read, never written.
    Legacy,
}

/// An entry of "## Text Elements": its raw text `[from, to)`, then " ^id" and its line breaks
/// up to `end`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextEntry {
    pub id: String,
    pub from: usize,
    pub to: usize,
    pub end: usize,
}

/// Where an Excalidraw plugin file keeps its scene and its text elements (byte offsets into
/// `bytes`), and what of the scene read must survive a rewrite.
#[derive(Debug, Clone, PartialEq)]
pub struct ExcalidrawMarkdown {
    pub encoding: Encoding,
    pub bytes: Vec<u8>,
    pub scene_from: usize,
    pub scene_to: usize,
    pub eol: Vec<u8>,
    pub text_entries: Vec<TextEntry>,
    /// The elements the scene marks deleted, as read.
    pub tombstones: Vec<Value>,
    /// The other elements, as read, in the scene's order.
    pub elements: Vec<Value>,
}

impl Default for ExcalidrawMarkdown {
    fn default() -> Self {
        ExcalidrawMarkdown {
            encoding: Encoding::CompressedJson,
            bytes: Vec::new(),
            scene_from: 0,
            scene_to: 0,
            eol: b"\n".to_vec(),
            text_entries: Vec::new(),
            tombstones: Vec::new(),
            elements: Vec::new(),
        }
    }
}

/// What [`read_excalidraw_markdown`] found: the file's layout and its drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct ExcalidrawMarkdownRead {
    pub layout: ExcalidrawMarkdown,
    pub drawing: Drawing,
}

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' | b'\x0b')
}

fn eol_at(b: &[u8], i: usize) -> usize {
    if i < b.len() && b[i] == b'\n' {
        return 1;
    }
    if i + 1 < b.len() && b[i] == b'\r' && b[i + 1] == b'\n' {
        return 2;
    }
    0
}

fn at_line_start(b: &[u8], i: usize) -> bool {
    i == 0 || b[i - 1] == b'\n'
}

fn line_end(b: &[u8], i: usize) -> usize {
    let mut end = find(b, b"\n", i).unwrap_or(b.len());
    if end > i && b[end - 1] == b'\r' {
        end -= 1;
    }
    end
}

fn line_is(b: &[u8], i: usize, text: &[u8]) -> bool {
    b[i..].starts_with(text) && (i + text.len() == b.len() || eol_at(b, i + text.len()) > 0)
}

fn find_line(b: &[u8], text: &[u8], from: usize, to: usize) -> Option<usize> {
    let mut at = find(b, text, from);
    while let Some(i) = at {
        if i >= to {
            return None;
        }
        if at_line_start(b, i) && line_is(b, i, text) {
            return Some(i);
        }
        at = find(b, text, i + 1);
    }
    None
}

/// A "# Drawing" or "## Drawing" line from `from` on, after a line break; its start and the
/// start of the line after it.
fn find_drawing_heading(b: &[u8], from: usize) -> Option<(usize, usize)> {
    let mut at = find(b, b"# Drawing", from);
    while let Some(i) = at {
        let mut start = i;
        if start > 0 && b[start - 1] == b'#' {
            start -= 1;
        }
        if start != 0 && b[start - 1] == b'\n' {
            let after = i + b"# Drawing".len();
            let eol = eol_at(b, after);
            if eol != 0 {
                return Some((start, after + eol));
            }
        }
        at = find(b, b"# Drawing", i + 1);
    }
    None
}

fn drawing_heading_at(b: &[u8], i: usize) -> bool {
    let rest = &b[i..];
    let n = if rest.starts_with(b"## Drawing") {
        10
    } else if rest.starts_with(b"# Drawing") {
        9
    } else {
        0
    };
    n > 0 && eol_at(b, i + n) > 0
}

fn frontmatter_has_key(head: &[u8]) -> bool {
    let mut i = if head.starts_with(b"\xEF\xBB\xBF") {
        3
    } else {
        0
    };
    if !head[i..].starts_with(b"---") {
        return false;
    }
    i += 3;
    while i < head.len() && (head[i] == b' ' || head[i] == b'\t') {
        i += 1;
    }
    let first = eol_at(head, i);
    if first == 0 {
        return false;
    }
    i += first;
    let key = EXCALIDRAW_PLUGIN_KEY.as_bytes();
    while i < head.len() {
        let end = line_end(head, i);
        let mut line = &head[i..end];
        while let Some((&last, rest)) = line.split_last() {
            if last == b' ' || last == b'\t' {
                line = rest;
            } else {
                break;
            }
        }
        if line == b"---" || line == b"..." {
            return false;
        }
        let mut k = None;
        if line.starts_with(key) {
            k = Some(key.len());
        } else if (line.starts_with(b"\"") || line.starts_with(b"'"))
            && line[1..].starts_with(key)
            && line.len() > key.len() + 1
            && line[key.len() + 1] == line[0]
        {
            k = Some(key.len() + 2);
        }
        if let Some(mut k) = k {
            while k < line.len() && (line[k] == b' ' || line[k] == b'\t') {
                k += 1;
            }
            if k < line.len() && line[k] == b':' {
                return true;
            }
        }
        match find(head, b"\n", end) {
            Some(nl) => i = nl + 1,
            None => break,
        }
    }
    false
}

fn utf8_length(lead: u8) -> usize {
    if lead >= 0xF0 {
        4
    } else if lead >= 0xE0 {
        3
    } else if lead >= 0xC0 {
        2
    } else {
        1
    }
}

/// The entries of "## Text Elements" in `[from, to)`: the plugin's `\s\^(.{8})[\n]+`.
fn text_entries(b: &[u8], from: usize, to: usize) -> Vec<TextEntry> {
    let mut out = Vec::new();
    let mut start = from;
    let mut i = from;
    while i + 2 < to {
        if !is_space(b[i]) || b[i + 1] != b'^' {
            i += 1;
            continue;
        }
        let mut j = i + 2;
        let mut chars = 0;
        while chars < 8 && j < to && b[j] != b'\n' && b[j] != b'\r' {
            j += utf8_length(b[j]);
            chars += 1;
        }
        let mut eol = if j <= to { eol_at(b, j) } else { 0 };
        if chars < 8 || j > to || eol == 0 || j + eol > to {
            i += 1;
            continue;
        }
        let id = brulion_qt::from_utf8(&b[i + 2..j]);
        let mut end = j;
        loop {
            eol = eol_at(b, end);
            if eol == 0 || end + eol > to {
                break;
            }
            end += eol;
        }
        out.push(TextEntry {
            id,
            from: start,
            to: i,
            end,
        });
        start = end;
        i = end;
    }
    out
}

pub(crate) fn shown_text(e: &Object) -> String {
    match e.value("originalText").as_str() {
        Some(t) => t.to_owned(),
        None => e.value("text").to_qstring(),
    }
}

fn fnv1a(data: &[u8]) -> u32 {
    let mut h: u32 = 2166136261;
    for &c in data {
        h ^= u32::from(c);
        h = h.wrapping_mul(16777619);
    }
    h
}

/// `e` as a deleted element.
pub(crate) fn bury(e: &Object, now: i64) -> Object {
    let mut e = e.clone();
    e.insert("isDeleted", true);
    let version = e.value("version").to_integer_or(1).wrapping_add(1);
    e.insert("version", version);
    let seed = format!("{}\n{now}", e.value("id").to_qstring());
    e.insert(
        "versionNonce",
        i64::from(fnv1a(seed.as_bytes()) & 0x7fff_ffff),
    );
    e.insert("updated", now);
    e
}

/// The id of a text in a plugin file. The plugin finds the end of an entry of "## Text Elements" by
/// an id of 8 characters and gives a longer id a new one itself; a shorter one it would write as
/// it is, and read this text and the next as one.
pub fn plugin_text_id(id: &str) -> Cow<'_, str> {
    if id.encode_utf16().count() < 8 {
        Cow::Owned(format!("{:08x}", fnv1a(id.as_bytes())))
    } else {
        Cow::Borrowed(id)
    }
}

/// Gives the texts of `elements` that are new to the file (`is_new`, by their place) ids of
/// [`plugin_text_id`], also where a shape holds them or an arrow is bound to them, new or not.
pub(crate) fn fit_text_ids(elements: &mut [Object], is_new: impl Fn(usize) -> bool) {
    let mut fitted: HashMap<String, String> = HashMap::new();
    for (i, e) in elements.iter_mut().enumerate() {
        if !is_new(i) || e.value("type").as_str() != Some("text") {
            continue;
        }
        let id = e.value("id").to_qstring();
        if let Cow::Owned(fit) = plugin_text_id(&id) {
            e.insert("id", fit.as_str());
            fitted.insert(id, fit);
        }
    }
    if fitted.is_empty() {
        return;
    }
    // (In a damaged scene one that stays can have the same id: what names it goes on naming it.)
    for e in elements.iter() {
        fitted.remove(&e.value("id").to_qstring());
    }
    for e in elements.iter_mut() {
        let mut bound = e.value("boundElements").to_array();
        let mut changed = false;
        for v in &mut bound {
            if let Some(fit) = fitted.get(&v.get("id").to_qstring()) {
                let mut entry = v.to_object();
                entry.insert("id", fit.as_str());
                *v = Value::Object(entry);
                changed = true;
            }
        }
        if changed {
            e.insert("boundElements", Value::Array(bound));
        }
        for end in ["startBinding", "endBinding"] {
            let binding = e.value(end);
            if let Some(fit) = fitted.get(&binding.get("elementId").to_qstring()) {
                let mut binding = binding.to_object();
                binding.insert("elementId", fit.as_str());
                e.insert(end, binding);
            }
        }
    }
}

/// The start of a file is an Excalidraw plugin file: YAML frontmatter with the key
/// `excalidraw-plugin`.
pub fn looks_like_excalidraw_markdown(head: &[u8]) -> bool {
    frontmatter_has_key(head)
}

/// The start of a `.excalidraw` file: '{' first (a BOM and white space aside) and
/// `"excalidraw"` in it.
pub fn looks_like_excalidraw_json(head: &[u8]) -> bool {
    let mut i = if head.starts_with(b"\xEF\xBB\xBF") {
        3
    } else {
        0
    };
    while i < head.len() && is_space(head[i]) {
        i += 1;
    }
    i < head.len() && head[i] == b'{' && find(head, b"\"excalidraw\"", i).is_some()
}

/// The scene's JSON in the file's block; of one that is not compressed all up to its last `}`.
fn block_json(layout: &ExcalidrawMarkdown) -> Option<Vec<u8>> {
    let content = &layout.bytes[layout.scene_from..layout.scene_to];
    if layout.encoding == Encoding::CompressedJson {
        if !content.is_ascii() {
            return None;
        }
        let text = std::str::from_utf8(content).ok()?;
        return lzstring::decompress_from_base64(text, MAX_SCENE_BYTES).map(String::into_bytes);
    }
    let last = content.iter().rposition(|&c| c == b'}')?;
    Some(content[..=last].to_vec())
}

/// The drawing of an Excalidraw plugin file (`Err(NoScene)`: no plugin file or too large;
/// `Err(Corrupt)`: no readable "## Drawing" block).
pub fn read_excalidraw_markdown(bytes: &[u8]) -> Result<ExcalidrawMarkdownRead, ReadError> {
    if bytes.len() > MAX_SCENE_BYTES || !frontmatter_has_key(bytes) {
        return Err(ReadError::NoScene);
    }
    let mut layout = ExcalidrawMarkdown {
        bytes: bytes.to_vec(),
        ..ExcalidrawMarkdown::default()
    };
    let b = bytes;
    let mut compressed = false;
    let mut at = find(b, b"```compressed-json", 0);
    while let Some(i) = at {
        compressed = eol_at(b, i + b"```compressed-json".len()) > 0;
        if compressed {
            break;
        }
        at = find(b, b"```compressed-json", i + 1);
    }
    let fence: &[u8] = if compressed {
        b"```compressed-json"
    } else {
        b"```json"
    };
    let mut heading = None;
    let mut first_heading: Option<(usize, usize)> = None;
    let mut found = false;
    // The first backtick after the heading's line (None: not looked for yet; Some(None): none).
    let mut tick: Option<Option<usize>> = None;
    let mut next_heading = find_drawing_heading(b, 0);
    while let Some((h, next)) = next_heading {
        next_heading = find_drawing_heading(b, next);
        if first_heading.is_none() {
            first_heading = Some((h, next));
        }
        if tick.is_none() || tick.is_some_and(|t| t.is_some_and(|t| t < next)) {
            tick = Some(find(b, b"`", next));
        }
        let Some(Some(t)) = tick else {
            break;
        };
        if !b[t..].starts_with(fence) {
            continue;
        }
        let eol = eol_at(b, t + fence.len());
        if eol == 0 {
            continue;
        }
        let from = t + fence.len() + eol;
        let mut close = None;
        let mut c = find(b, b"```", from);
        while let Some(ci) = c {
            if at_line_start(b, ci) {
                close = Some(ci);
                break;
            }
            c = find(b, b"```", ci + 1);
        }
        let Some(close) = close else {
            break;
        };
        layout.encoding = if compressed {
            Encoding::CompressedJson
        } else {
            Encoding::Json
        };
        layout.scene_from = from;
        layout.scene_to = close;
        layout.eol = if eol == 2 {
            b"\r\n".to_vec()
        } else {
            b"\n".to_vec()
        };
        heading = Some(h);
        found = true;
        break;
    }
    if !found {
        let Some((first, legacy_line)) = first_heading else {
            return Err(ReadError::Corrupt);
        };
        if legacy_line >= b.len() || b[legacy_line] != b'{' {
            return Err(ReadError::Corrupt);
        }
        layout.encoding = Encoding::Legacy;
        layout.scene_from = legacy_line;
        layout.scene_to = line_end(b, legacy_line);
        layout.eol = if eol_at(b, layout.scene_to) == 2 {
            b"\r\n".to_vec()
        } else {
            b"\n".to_vec()
        };
        heading = Some(first);
    }
    let heading = heading.unwrap_or(0);

    let json = block_json(&layout).ok_or(ReadError::Corrupt)?;
    let root = scene_root(&json).ok_or(ReadError::Corrupt)?;
    for v in root.value("elements").items() {
        if v.get("isDeleted").to_bool() {
            layout.tombstones.push(v.clone());
        } else {
            layout.elements.push(v.clone());
        }
    }
    let drawing = scene_from_object(&root).ok_or(ReadError::Corrupt)?;

    let section = find_line(b, b"## Text Elements", 0, heading)
        .or_else(|| find_line(b, b"# Text Elements", 0, heading));
    if let Some(section) = section {
        let title_end = section + if b[section + 1] == b'#' { 16 } else { 15 };
        let from = title_end + eol_at(b, title_end);
        let mut to = heading;
        for end in [
            &b"## Element Links"[..],
            b"## Embedded Files",
            b"# Element Links",
            b"# Embedded Files",
            b"# Embedded files",
        ] {
            if let Some(at) = find_line(b, end, from, to) {
                to = at;
            }
        }
        let mut at = find_line(b, b"%%", from, to);
        while let Some(a) = at {
            let eol = eol_at(b, a + 2);
            if eol > 0 && drawing_heading_at(b, a + 2 + eol) {
                to = a;
                break;
            }
            at = find_line(b, b"%%", a + 1, to);
        }
        if from <= to {
            layout.text_entries = text_entries(b, from, to);
        }
    }
    Ok(ExcalidrawMarkdownRead { layout, drawing })
}

/// A picture the plugin keeps beside the scene ("## Embedded Files": `<fileId>: [[Obraz.png]]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EmbeddedFile {
    pub file_id: String,
    pub link: String,
}

/// The heading `^#{1,2} Embedded Files[ \t]*\r?$` (multi-line) at the start of a line, or the
/// `# Embedded files` of the plugin's older versions: where the match ends.
fn embedded_files_heading(text: &str) -> Option<usize> {
    let mut start = 0;
    loop {
        let line_end = text[start..].find('\n').map_or(text.len(), |i| start + i);
        let line = &text[start..line_end];
        let rest = line
            .strip_prefix("## Embedded Files")
            .or_else(|| line.strip_prefix("# Embedded Files"))
            .or_else(|| line.strip_prefix("# Embedded files"));
        if let Some(rest) = rest {
            let body = rest.trim_start_matches([' ', '\t']);
            if body.is_empty() || body == "\r" {
                return Some(line_end);
            }
        }
        if line_end >= text.len() {
            return None;
        }
        start = line_end + 1;
    }
}

/// The entry `^([A-Za-z0-9_-]+):[ \t]*!?\[\[([^\]\n]*)\]\]` of a line: its id and link.
fn embedded_entry(line: &str) -> Option<(&str, &str)> {
    let id_len = line
        .bytes()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-')
        .count();
    if id_len == 0 {
        return None;
    }
    let rest = line[id_len..].strip_prefix(':')?;
    let rest = rest.trim_start_matches([' ', '\t']);
    let rest = rest.strip_prefix('!').unwrap_or(rest);
    let rest = rest.strip_prefix("[[")?;
    let link_len = rest.find([']', '\n']).unwrap_or(rest.len());
    rest[link_len..]
        .starts_with("]]")
        .then(|| (&line[..id_len], &rest[..link_len]))
}

/// The pictures a plugin file's "## Embedded Files" section names, in its order.
pub fn embedded_files(bytes: &[u8]) -> Vec<EmbeddedFile> {
    let mut out = Vec::new();
    if bytes.len() > MAX_SCENE_BYTES {
        return out;
    }
    let text = brulion_qt::from_utf8(bytes);
    let Some(found_end) = embedded_files_heading(&text) else {
        return out;
    };
    let Some(heading_end) = text[found_end..].find('\n').map(|i| found_end + i) else {
        return out;
    };
    let mut seen: HashSet<String> = HashSet::new();
    for part in text[heading_end + 1..].split('\n') {
        let line: String = part.chars().filter(|&c| c != '\r').collect();
        if line.starts_with('#') || line.starts_with("%%") {
            break;
        }
        let Some((id, link)) = embedded_entry(&line) else {
            continue;
        };
        if seen.contains(id) {
            continue;
        }
        let link = link.split('|').next().unwrap_or("");
        let link = qt_trimmed(link.split('#').next().unwrap_or(""));
        if link.is_empty() {
            continue;
        }
        seen.insert(id.to_owned());
        out.push(EmbeddedFile {
            file_id: id.to_owned(),
            link: link.to_owned(),
        });
    }
    out
}

/// How much of a file's start [`picture_mime`] looks at.
pub const PICTURE_HEAD_BYTES: usize = 1024;

/// The type of the picture whose file starts with `head`; `None` for anything but a PNG, JPEG,
/// GIF, WebP or SVG.
pub fn picture_mime(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if head.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if head.len() >= 12 && head.starts_with(b"RIFF") && &head[8..12] == b"WEBP" {
        Some("image/webp")
    } else if find(&head[..head.len().min(PICTURE_HEAD_BYTES)], b"<svg", 0).is_some() {
        Some("image/svg+xml")
    } else {
        None
    }
}

/// The scene file entry showing an embedded picture's bytes (`None` for anything but a picture of
/// [`picture_mime`], or beyond the scene limit).
pub fn embedded_file_entry(file_id: &str, bytes: &[u8]) -> Option<Object> {
    if file_id.is_empty() || bytes.is_empty() || bytes.len() > MAX_SCENE_BYTES {
        return None;
    }
    let mime = picture_mime(bytes)?;
    let mut o = Object::new();
    o.insert("id", file_id);
    o.insert("mimeType", mime);
    o.insert(
        "dataURL",
        format!("data:{mime};base64,{}", crate::base64::encode(bytes)),
    );
    o.insert(EMBEDDED_FILE_KEY, true);
    Some(o)
}

fn replace_bytes(data: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if data[i..].starts_with(from) {
            out.extend_from_slice(to);
            i += from.len();
        } else {
            out.push(data[i]);
            i += 1;
        }
    }
    out
}

// (`i` indexes the scene's elements and the drawing's strokes alike.)
#[allow(clippy::needless_range_loop)]
/// The file with `drawing` as its scene (see the C++ header). Precondition: the layout's
/// encoding is not Legacy.
pub fn write_excalidraw_markdown(
    layout: &ExcalidrawMarkdown,
    drawing: &Drawing,
    now: i64,
) -> Vec<u8> {
    let mut scene = scene_object(drawing);
    let mut elements = scene.value("elements").to_array();
    let mut files = scene.value("files").to_object();
    if !files.is_empty() {
        let ids: Vec<String> = files.keys().map(str::to_owned).collect();
        for id in ids {
            if files.value(&id).get(EMBEDDED_FILE_KEY).to_bool() {
                files.remove(&id);
            }
        }
        scene.insert("files", files);
    }

    let mut read: HashMap<String, Object> = HashMap::with_capacity(layout.elements.len());
    for v in &layout.elements {
        let e = v.to_object();
        let id = e.value("id").to_qstring();
        if !id.is_empty() {
            read.insert(id, e);
        }
    }
    let mut present: HashSet<String> = HashSet::with_capacity(elements.len());
    let mut texts: HashMap<String, Option<String>> = HashMap::new();
    for i in 0..elements.len() {
        let mut e = elements[i].to_object();
        let id = e.value("id").to_qstring();
        present.insert(id.clone());
        if e.value("type").as_str() != Some("text") {
            continue;
        }
        let shown = shown_text(&e);
        let it = read.get(&id);
        let as_in_file = it.is_some_and(|r| shown_text(r) == shown);
        if as_in_file && !it.is_some_and(|r| r.value("rawText").is_string()) {
            continue;
        }
        let mut raw = if as_in_file {
            it.map_or(Value::Undefined, |r| r.value("rawText").clone())
        } else {
            Value::Undefined
        };
        if !raw.is_string() && i < drawing.strokes.len() && drawing.strokes[i].id == id {
            let base = &drawing.strokes[i].element;
            if !base.is_empty() && shown_text(base) == shown {
                raw = base.value("rawText").clone();
            }
        }
        if !raw.is_string() {
            raw = Value::from(shown.as_str());
        }
        if !value_eq(e.value("rawText"), &raw) {
            e.insert("rawText", raw.clone());
            elements[i] = Value::Object(e);
        }
        if it.is_some() && !as_in_file {
            texts.insert(id, Some(raw.to_qstring()));
        }
    }
    let mut buried: HashSet<String> = HashSet::new();
    for v in &layout.tombstones {
        let id = v.get("id").to_qstring();
        if !id.is_empty() && present.contains(&id) {
            continue;
        }
        elements.push(v.clone());
        buried.insert(id);
    }
    for v in &layout.elements {
        let e = v.to_object();
        let id = e.value("id").to_qstring();
        if id.is_empty() || present.contains(&id) || buried.contains(&id) {
            continue;
        }
        buried.insert(id);
        elements.push(Value::Object(bury(&e, now)));
    }
    scene.insert("elements", Value::Array(elements));

    let json = stringify_json(&Value::Object(scene), b"\t");
    let block = if layout.encoding == Encoding::Json {
        let mut block = replace_bytes(&json, b"\n", &layout.eol);
        block.extend_from_slice(&layout.eol);
        block
    } else {
        compressed_block(&json, &layout.eol)
    };
    for id in read.into_keys().filter(|id| !present.contains(id)) {
        texts.insert(id, None);
    }
    with_block(layout, block, &texts)
}

/// The lines of a `compressed-json` block.
fn compressed_block(json: &[u8], eol: &[u8]) -> Vec<u8> {
    let b64 = lzstring::compress_to_base64(&String::from_utf8_lossy(json));
    let b64 = b64.as_bytes();
    let mut block = Vec::with_capacity(b64.len() + b64.len() / COMPRESSED_LINE * 2 * eol.len() + 4);
    for (i, line) in b64.chunks(COMPRESSED_LINE).enumerate() {
        if i > 0 {
            block.extend_from_slice(eol);
            block.extend_from_slice(eol);
        }
        block.extend_from_slice(line);
    }
    block.extend_from_slice(eol);
    block
}

/// The file with `block` for its scene and the entries `texts` names (by the element's id) with
/// their new text; those with none go.
fn with_block(
    layout: &ExcalidrawMarkdown,
    block: Vec<u8>,
    texts: &HashMap<String, Option<String>>,
) -> Vec<u8> {
    let mut edits: Vec<(usize, usize, Vec<u8>)> = Vec::new();
    for entry in &layout.text_entries {
        match texts.get(&entry.id) {
            Some(Some(text)) => {
                let mut raw = text.as_bytes().to_vec();
                if layout.eol != b"\n" {
                    raw = replace_bytes(&replace_bytes(&raw, b"\r\n", b"\n"), b"\n", &layout.eol);
                }
                edits.push((entry.from, entry.to, raw));
            }
            Some(None) => edits.push((entry.from, entry.end, Vec::new())),
            None => {}
        }
    }
    edits.push((layout.scene_from, layout.scene_to, block));
    edits.sort_by_key(|e| e.0);
    let mut out = Vec::with_capacity(layout.bytes.len() + 64);
    let mut at = 0;
    for (from, to, with) in &edits {
        if *from < at || to < from || *to > layout.bytes.len() {
            continue;
        }
        out.extend_from_slice(&layout.bytes[at..*from]);
        out.extend_from_slice(with);
        at = *to;
    }
    out.extend_from_slice(&layout.bytes[at..]);
    out
}

/// `layout`'s file with `drawing` in place of `read`, the drawing it holds: what did not change
/// stays byte for byte, also inside the scene. `None`: the plugin's oldest form, never written.
pub fn keep_excalidraw_markdown(
    layout: &ExcalidrawMarkdown,
    read: &Drawing,
    drawing: &Drawing,
    now: i64,
) -> Option<Vec<u8>> {
    if layout.encoding == Encoding::Legacy {
        return None;
    }
    let content = &layout.bytes[layout.scene_from..layout.scene_to];
    let json = block_json(layout)?;
    let kept = scene_with(&json, read, drawing, Some(now))?;
    let block = if kept.json == json {
        content.to_vec()
    } else if layout.encoding == Encoding::Json {
        [&kept.json, &content[json.len()..]].concat()
    } else {
        compressed_block(&kept.json, &layout.eol)
    };
    Some(with_block(layout, block, &kept.texts))
}

/// The file of the plugin's oldest form `layout` describes with its scene in a code block, as the
/// plugin's later versions write it: the text around it and the scene's JSON are as they were.
pub(crate) fn with_code_block(layout: &ExcalidrawMarkdown) -> Option<Vec<u8>> {
    let json = block_json(layout)?;
    let (head, rest) = layout.bytes.split_at(layout.scene_from);
    let rest = &rest[json.len()..];
    let eol = &layout.eol[..];
    let block = compressed_block(&json, eol);
    let after = if eol_at(rest, 0) > 0 || rest.is_empty() {
        &b""[..]
    } else {
        eol
    };
    Some(
        [
            head,
            b"```compressed-json",
            eol,
            &block,
            b"```",
            after,
            rest,
        ]
        .concat(),
    )
}

/// What the plugin writes around the scene of a new drawing.
const NEW_FILE: [&str; 2] = [
    "---\n\nexcalidraw-plugin: parsed\ntags: [excalidraw]\n\n---\n\
     ==⚠  Switch to EXCALIDRAW VIEW in the MORE OPTIONS menu of this document. ⚠== You can \
     decompress Drawing data with the command palette: 'Decompress current Excalidraw file'. For \
     more info check in plugin settings under 'Saving'\n\n\n# Excalidraw Data\n\n\
     ## Text Elements\n%%\n## Drawing\n```compressed-json\n",
    "```\n%%",
];

/// A new file of the plugin with `drawing`. (Its texts get no entries: the plugin adds the entry
/// of a text that has none.)
pub fn new_excalidraw_markdown(drawing: &Drawing) -> Vec<u8> {
    let mut scene = scene_object(drawing);
    let mut elements: Vec<Object> = scene
        .value("elements")
        .items()
        .iter()
        .map(Value::to_object)
        .collect();
    for e in &mut elements {
        if e.value("type").as_str() == Some("text") && !e.value("rawText").is_string() {
            let shown = shown_text(e);
            e.insert("rawText", shown);
        }
    }
    fit_text_ids(&mut elements, |_| true);
    scene.insert(
        "elements",
        Value::Array(elements.into_iter().map(Value::Object).collect()),
    );
    let json = stringify_json(&Value::Object(scene), b"\t");
    [
        NEW_FILE[0].as_bytes(),
        &compressed_block(&json, b"\n"),
        NEW_FILE[1].as_bytes(),
    ]
    .concat()
}

/// JSON.stringify(value, null, indent)'s layout: one member or item a line, `"key": value`,
/// "{}" and "[]" when empty; scalars as `QJsonDocument` writes them, keys in Qt's order.
pub fn stringify_json(value: &Value, indent: &[u8]) -> Vec<u8> {
    let compact = match value {
        Value::Object(_) | Value::Array(_) => to_json(value, JsonFormat::Compact).into_bytes(),
        _ => {
            let c = to_json(&Value::Array(vec![value.clone()]), JsonFormat::Compact).into_bytes();
            return c[1..c.len() - 1].to_vec();
        }
    };
    let mut out = Vec::with_capacity(compact.len() * 2);
    let mut depth = 0usize;
    let new_line = |out: &mut Vec<u8>, depth: usize| {
        out.push(b'\n');
        for _ in 0..depth {
            out.extend_from_slice(indent);
        }
    };
    let n = compact.len();
    let mut i = 0;
    while i < n {
        let c = compact[i];
        match c {
            b'"' => {
                let start = i;
                i += 1;
                while i < n && compact[i] != b'"' {
                    if compact[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                out.extend_from_slice(&compact[start..=i.min(n - 1)]);
            }
            b'{' | b'[' => {
                let close = if c == b'{' { b'}' } else { b']' };
                out.push(c);
                if i + 1 < n && compact[i + 1] == close {
                    out.push(close);
                    i += 1;
                } else {
                    depth += 1;
                    new_line(&mut out, depth);
                }
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                new_line(&mut out, depth);
                out.push(c);
            }
            b',' => {
                out.push(b',');
                new_line(&mut out, depth);
            }
            b':' => out.extend_from_slice(b": "),
            _ => out.push(c),
        }
        i += 1;
    }
    out
}
