//! Two versions of a drawing merged element by element (`drawing/merge.h`): the open editor's
//! changes onto another device's version, the sync center's conflict copies (no known base: a
//! union) and Nextcloud's merge of a drawing file changed on two devices. One rule: theirs (its
//! order, paper, appState, files and other keys) plus what changed here — new elements on top,
//! changed ones replacing theirs, deleted ones removed; never reorders theirs.

use std::collections::{HashMap, HashSet};

use brulion_qtjson::{JsonFormat, Object, Value, to_json};

use crate::backdrop::backdrop_index;
use crate::drawingfile::{
    DrawingFile, FileFormat, read_drawing_file, reads_back, write_drawing_file,
};
use crate::excalidraw::element_json;
use crate::excalidrawmd::ExcalidrawMarkdown;
use crate::model::*;
use brulion_qtjson::{array_contains, array_eq, object_eq};

/// What both versions had in common. `known == false`: no common ancestor is known.
#[derive(Debug, Clone, PartialEq)]
pub struct MergeBase {
    pub known: bool,
    /// merge_key → the element's version at the base.
    pub versions: HashMap<String, i32>,
    pub background: Background,
    pub theme: PaperTheme,
    pub paper: String,
}

impl Default for MergeBase {
    fn default() -> Self {
        MergeBase {
            known: false,
            versions: HashMap::new(),
            background: Background::Plain,
            theme: PaperTheme::Auto,
            paper: DEFAULT_PAPER.into(),
        }
    }
}

/// An element's content as the scene stores it, but for what a writer changes without a new
/// version (`index`, `rawText`, `updated`).
fn content_of(s: &Element) -> Object {
    let mut e = element_json(s, None);
    e.remove("index");
    e.remove("rawText");
    e.remove("updated");
    e
}

fn by_key(d: &Drawing) -> HashMap<String, &Element> {
    let mut out = HashMap::with_capacity(d.strokes.len());
    for s in &d.strokes {
        out.entry(merge_key(s)).or_insert(s);
    }
    out
}

fn keys_of(d: &Drawing) -> HashSet<String> {
    d.strokes.iter().map(merge_key).collect()
}

/// `QStringView::compare(…, Qt::CaseInsensitive) == 0`.
fn same_paper(a: &str, b: &str) -> bool {
    brulion_util::unicode::eq_ignore_case(a, b)
}

fn changed_without_version(base: &Drawing, side: &Drawing) -> bool {
    let was = by_key(base);
    side.strokes.iter().any(|s| {
        was.get(&merge_key(s)).is_some_and(|before| {
            before.version == s.version && !object_eq(&content_of(before), &content_of(s))
        })
    })
}

/// [`markdown_around_scene`] without the "## Text Elements" entries.
fn notes_of(m: &ExcalidrawMarkdown) -> Vec<u8> {
    let mut cuts: Vec<(usize, usize)> = vec![(m.scene_from, m.scene_to)];
    for e in &m.text_entries {
        cuts.push((e.from, e.end));
    }
    cuts.sort_by_key(|c| c.0);
    let mut out = Vec::new();
    let mut at = 0;
    for (from, to) in cuts {
        if from < at || to < from || to > m.bytes.len() {
            continue;
        }
        out.extend_from_slice(&m.bytes[at..from]);
        at = to;
    }
    out.extend_from_slice(&m.bytes[at..]);
    out
}

fn entry_text<'a>(bytes: &'a [u8], e: &crate::excalidrawmd::TextEntry) -> Option<&'a [u8]> {
    if e.from > e.to || e.to > bytes.len() {
        return None;
    }
    Some(&bytes[e.from..e.to])
}

fn by_id(d: &Drawing) -> HashMap<&str, &Element> {
    let mut out = HashMap::with_capacity(d.strokes.len());
    for s in &d.strokes {
        if !s.id.is_empty() {
            out.entry(s.id.as_str()).or_insert(s);
        }
    }
    out
}

fn keep_one_backdrop(strokes: &mut Vec<Element>, ours: &str, theirs: &str) {
    let (mut mine, mut other) = (None, None);
    for (i, s) in strokes.iter().enumerate() {
        if mine.is_some() && other.is_some() {
            break;
        }
        let k = merge_key(s);
        if k == ours && mine.is_none() {
            mine = Some(i);
        } else if k == theirs && other.is_none() {
            other = Some(i);
        }
    }
    let (Some(mine), Some(other)) = (mine, other) else {
        return;
    };
    let ours_wins = strokes[mine].updated > strokes[other].updated;
    let kept = strokes[if ours_wins { mine } else { other }].clone();
    strokes.remove(mine.max(other));
    strokes.remove(mine.min(other));
    strokes.insert(0, kept);
}

/// The key elements are matched by: the id; an element without one by "~" + the FNV-1a hash of
/// its element JSON.
pub fn merge_key(s: &Element) -> String {
    if !s.id.is_empty() {
        return s.id.clone();
    }
    let element = if s.element.is_empty() {
        element_json(s, None)
    } else {
        s.element.clone()
    };
    let json = to_json(&Value::Object(element), JsonFormat::Compact);
    let mut h: u64 = 0xcbf29ce484222325;
    for &c in json.as_bytes() {
        h ^= u64::from(c);
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("~{h:x}")
}

/// The base of a drawing (known = true).
pub fn merge_base(base: &Drawing) -> MergeBase {
    let mut b = MergeBase {
        known: true,
        versions: HashMap::with_capacity(base.strokes.len()),
        background: base.background,
        theme: base.theme,
        paper: base.paper.clone(),
    };
    for s in &base.strokes {
        b.versions.insert(merge_key(s), s.version);
    }
    b
}

/// `theirs` with the changes `ours` made since `base` applied onto it (see the C++ header).
pub fn merge(base: &MergeBase, ours: &Drawing, mut theirs: Drawing) -> Drawing {
    let backdrop_key = |d: &Drawing| {
        if backdrop_index(d) == Some(0) {
            merge_key(&d.strokes[0])
        } else {
            String::new()
        }
    };
    let our_backdrop = backdrop_key(ours);
    let their_backdrop = backdrop_key(&theirs);
    let mut ours_index: HashMap<String, usize> = HashMap::with_capacity(ours.strokes.len());
    let mut ours_keys = Vec::with_capacity(ours.strokes.len());
    for (i, s) in ours.strokes.iter().enumerate() {
        let k = merge_key(s);
        ours_index.entry(k.clone()).or_insert(i);
        ours_keys.push(k);
    }
    let mut their_keys: HashSet<String> = HashSet::with_capacity(theirs.strokes.len());
    let mut merged = Vec::with_capacity(theirs.strokes.len() + ours.strokes.len());
    for t in std::mem::take(&mut theirs.strokes) {
        let k = merge_key(&t);
        let o = ours_index.get(&k).copied();
        let was = if base.known {
            base.versions.get(&k).copied()
        } else {
            None
        };
        their_keys.insert(k);
        if was.is_some() && o.is_none() {
            continue; // deleted here
        }
        if let Some(o) = o {
            let mine = &ours.strokes[o];
            let take_mine = match was {
                Some(v) => mine.version != v,
                None => mine.version > t.version,
            };
            if take_mine {
                merged.push(mine.clone());
                continue;
            }
        }
        merged.push(t);
    }
    let mut bottom = Vec::new();
    let mut leading = true;
    for (i, mine) in ours.strokes.iter().enumerate() {
        leading = leading && mine.locked;
        let k = &ours_keys[i];
        if their_keys.contains(k) || ours_index.get(k) != Some(&i) {
            continue;
        }
        if base.known && base.versions.contains_key(k) {
            continue; // deleted there
        }
        if leading {
            bottom.push(mine.clone());
        } else {
            merged.push(mine.clone());
        }
    }
    if !bottom.is_empty() {
        bottom.extend(merged);
        merged = bottom;
    }
    if !our_backdrop.is_empty() && !their_backdrop.is_empty() && our_backdrop != their_backdrop {
        keep_one_backdrop(&mut merged, &our_backdrop, &their_backdrop);
    }
    theirs.strokes = merged;
    if base.known && ours.background != base.background {
        theirs.background = ours.background;
    }
    if base.known && ours.theme != base.theme {
        theirs.theme = ours.theme;
    }
    if base.known && !same_paper(&ours.paper, &base.paper) {
        theirs.paper = ours.paper.clone();
    }
    for (key, value) in ours.files.iter() {
        if !theirs.files.contains_key(key.as_str()) {
            theirs.files.insert(key.clone(), value.clone());
        }
    }
    theirs
}

/// How two versions of a drawing and their merge relate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MergeCounts {
    pub ours: usize,
    pub theirs: usize,
    pub common: usize,
    pub only_ours: usize,
    pub only_theirs: usize,
    pub merged: usize,
}

pub fn merge_counts(ours: &Drawing, theirs: &Drawing, merged: &Drawing) -> MergeCounts {
    let mine = keys_of(ours);
    let other = keys_of(theirs);
    let common = mine.iter().filter(|k| other.contains(*k)).count();
    MergeCounts {
        ours: ours.strokes.len(),
        theirs: theirs.strokes.len(),
        common,
        only_ours: mine.len() - common,
        only_theirs: other.len() - common,
        merged: merged.strokes.len(),
    }
}

/// Nothing to merge: the same elements (keys, versions and content, in order), pattern, theme
/// and paper.
pub fn same_drawing(a: &Drawing, b: &Drawing) -> bool {
    a.strokes.len() == b.strokes.len()
        && a.background == b.background
        && a.theme == b.theme
        && same_paper(&a.paper, &b.paper)
        && array_eq(&a.foreign, &b.foreign)
        && a.strokes.iter().zip(&b.strokes).all(|(x, y)| {
            x.version == y.version
                && merge_key(x) == merge_key(y)
                && object_eq(&content_of(x), &content_of(y))
        })
}

/// `inner` adds nothing to `outer`.
pub fn contains_drawing(outer: &Drawing, inner: &Drawing) -> bool {
    if (inner.background != outer.background && inner.background != Background::Plain)
        || (inner.theme != outer.theme && inner.theme != PaperTheme::Auto)
        || (!same_paper(&inner.paper, &outer.paper) && !same_paper(&inner.paper, DEFAULT_PAPER))
        || !inner
            .foreign
            .iter()
            .all(|v| array_contains(&outer.foreign, v))
    {
        return false;
    }
    let at = by_key(outer);
    !inner.strokes.iter().any(|s| match at.get(&merge_key(s)) {
        None => true,
        Some(there) => {
            there.version < s.version
                || (there.version == s.version && !object_eq(&content_of(there), &content_of(s)))
        }
    })
}

/// The Markdown around an Excalidraw plugin file's scene (the scene block emptied); "" for the
/// other formats.
pub fn markdown_around_scene(file: &DrawingFile) -> Vec<u8> {
    let Some(m) = &file.markdown else {
        return Vec::new();
    };
    let mut out = m.bytes[..m.scene_from].to_vec();
    out.extend_from_slice(&m.bytes[m.scene_to..]);
    out
}

/// Writing a merge of `other`'s drawing into `into`'s file keeps everything of `other`'s
/// Markdown around its scene (see the C++ header).
pub fn keeps_markdown_of(into: &DrawingFile, other: &DrawingFile) -> bool {
    let Some(other_md) = &other.markdown else {
        return true;
    };
    let Some(into_md) = &into.markdown else {
        return false;
    };
    if notes_of(into_md) != notes_of(other_md) {
        return false;
    }
    let mut entries: HashMap<&str, &[u8]> = HashMap::new();
    for e in &into_md.text_entries {
        if let Some(text) = entry_text(&into_md.bytes, e) {
            entries.entry(e.id.as_str()).or_insert(text);
        }
    }
    let here = by_id(&into.drawing);
    let there = by_id(&other.drawing);
    for e in &other_md.text_entries {
        let Some(text) = entry_text(&other_md.bytes, e) else {
            continue;
        };
        if entries.get(e.id.as_str()).is_some_and(|t| *t == text) {
            continue;
        }
        let (Some(m), Some(t)) = (here.get(e.id.as_str()), there.get(e.id.as_str())) else {
            continue;
        };
        if m.version > t.version {
            continue;
        }
        if t.version > m.version && (t.text != m.text || t.original_text != m.original_text) {
            continue;
        }
        return false;
    }
    true
}

/// Nextcloud's merge of a drawing file changed on both devices (see the C++ header). `None`:
/// the caller keeps both versions.
pub fn merge_drawing_files(base: &[u8], local: &[u8], remote: &[u8], now: i64) -> Option<Vec<u8>> {
    let was = read_drawing_file(base).ok()?;
    let here = read_drawing_file(local).ok()?;
    let there = read_drawing_file(remote).ok()?;
    if here.format != there.format || was.format != there.format {
        return None;
    }
    if !here.writable || !there.writable || !editable(&here.drawing) || !editable(&there.drawing) {
        return None;
    }
    if changed_without_version(&was.drawing, &here.drawing)
        || changed_without_version(&was.drawing, &there.drawing)
    {
        return None;
    }
    let mut into = &there;
    if there.format == FileFormat::ExcalidrawMarkdown {
        let before = markdown_around_scene(&was);
        let mine = markdown_around_scene(&here);
        let theirs = markdown_around_scene(&there);
        if mine != before && theirs != before && mine != theirs {
            return None;
        }
        if theirs == before && mine != before {
            into = &here;
        }
    }
    let merged = merge(
        &merge_base(&was.drawing),
        &here.drawing,
        there.drawing.clone(),
    );
    if !reads_back(into, &merged, now) {
        return None;
    }
    let out = write_drawing_file(into, &merged, now, &Default::default());
    (!out.is_empty()).then_some(out)
}
