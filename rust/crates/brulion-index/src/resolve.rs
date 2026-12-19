//! Link resolution (docs/SYNTAX.md §2) for the vault index: target → vault file (`resolve_p.h`).
//!
//! Order: 1) exact vault path (with or without `.md`, case-insensitive, NFC; among case variants
//! the exact spelling wins); 2) path relative to the linking file's folder; 3) base-name match
//! (case-insensitive, NFC; for targets with folders a path-suffix match) — several candidates:
//! shortest path (in UTF-16 units, as the C++ measures it), then by code units; 4) frontmatter
//! `aliases`. Explicitly relative targets (`./x`, `../x`) try the relative path first; a leading
//! `/` anchors the target at the vault root. A target with a real file extension (`photo.png`)
//! prefers attachments, anything else prefers notes.
//!
//! [`NameTable`] keeps the lookup maps incrementally. Every file a target can resolve to shares the
//! target's [`link_key`] as its note/file name key or as the link key of one of its aliases,
//! which lets the index re-resolve only the links a file change can affect.

use std::cell::OnceCell;
use std::cmp::Ordering;
use std::sync::Arc;

use brulion_util::paths;
use brulion_util::strings::{utf16_cmp, utf16_len};

use crate::smallsets::{PathRc, PathSet};
use crate::textutil::{lower, nfc};

/// Case-insensitive key of a vault path: NFC, lower-cased ("Projekty/Dom.md" → "projekty/dom.md").
pub fn path_key(path: &str) -> String {
    lower(&nfc(path))
}

/// Name key of a note: its lower-cased title ("Projekty/Dom.md" → "dom").
pub fn note_name_key(path: &str) -> String {
    let n = nfc(path);
    lower(paths::basename(paths::strip_markdown_extension(&n)))
}

/// Name key of an attachment: its lower-cased file name ("assets/Foto.PNG" → "foto.png").
pub fn file_name_key(path: &str) -> String {
    lower(paths::basename(&nfc(path)))
}

/// Key of an alias: NFC, trimmed, lower-cased.
pub fn alias_key(alias: &str) -> String {
    lower(nfc(alias).trim())
}

/// How a link target is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetForm {
    /// As typed by a user or an API caller: may carry `[[ ]]`, a `|display` part and a `#fragment`.
    Raw,
    /// `Link::target` from the Markdown parser: display text and fragment already split off, a
    /// Markdown link's target percent-decoded (`[C#](C%23.md)` → "C#.md").
    Parsed,
}

/// What is not part of the file name stripped: for Raw targets surrounding `[[ ]]`, a `|display`
/// part (also the table-escaped `\|`) and a `#fragment`; trimmed; backslashes become slashes.
pub fn clean_target(target: &str, form: TargetForm) -> String {
    let mut t: &str = target.trim();
    if form == TargetForm::Raw {
        if t.starts_with("[[") && t.ends_with("]]") && utf16_len(t) >= 4 {
            t = &t[2..t.len() - 2];
        }
        if let Some(pipe) = t.find('|') {
            t = &t[..pipe];
            if let Some(stripped) = t.strip_suffix('\\') {
                t = stripped;
            }
        }
        if let Some(hash) = t.find('#') {
            t = &t[..hash];
        }
        t = t.trim();
    }
    t.replace('\\', "/")
}

/// Invalidation key of a link target: its base name without `.md`, NFC, lower-cased.
pub fn link_key(target: &str, form: TargetForm) -> String {
    let n = paths::normalize(&clean_target(target, form));
    lower(paths::basename(paths::strip_markdown_extension(&n)))
}

/// The keys links that may resolve through `alias` are filed under (the alias as a Raw and as a
/// Parsed target).
pub fn alias_link_keys(alias: &str) -> Vec<String> {
    let raw = link_key(alias, TargetForm::Raw);
    let parsed = link_key(alias, TargetForm::Parsed);
    if raw == parsed {
        vec![raw]
    } else {
        vec![raw, parsed]
    }
}

/// Does the target carry a URL scheme (`https:`, `mailto:`, …)? Windows drives excluded.
pub fn is_external_target(target: &str) -> bool {
    let b = target.as_bytes();
    if b.is_empty() || !b[0].is_ascii_alphabetic() {
        return false;
    }
    let mut i = 1;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'+' | b'.' | b'-')) {
        i += 1;
    }
    if i >= b.len() || b[i] != b':' {
        return false;
    }
    let drive = i == 1 && i + 1 < b.len() && (b[i + 1] == b'/' || b[i + 1] == b'\\');
    !drive
}

/// `paths::isAttachmentExtension`.
pub fn is_attachment_extension(ext: &str) -> bool {
    paths::is_attachment_extension(ext)
}

/// Is an unresolved target a page (no real extension, or `.md`) rather than a missing attachment?
pub fn is_page_target(target: &str, form: TargetForm) -> bool {
    !is_attachment_extension(&paths::extension(&clean_target(target, form)))
}

/// The C++'s `betterPath`: shorter in UTF-16 units, then smaller by code units.
pub fn better_path(a: &str, b: &str) -> bool {
    let (la, lb) = (utf16_len(a), utf16_len(b));
    la < lb || (la == lb && utf16_cmp(a, b) == Ordering::Less)
}

/// Shortest path, then smallest by code units; `None` for an empty set.
pub fn pick_best(paths: &PathSet) -> Option<PathRc> {
    paths.min_by(|a, b| better_path(a, b))
}

fn is_markdown_extension(ext: &str) -> bool {
    ext == ".md" || ext == ".markdown"
}

fn has_markdown_suffix(key: &str) -> bool {
    key.ends_with(".md") || key.ends_with(".markdown")
}

/// Does `path` equal `suffix` or end with "/" + `suffix`?
fn ends_with_segments(path: &str, suffix: &str) -> bool {
    path == suffix
        || (path.len() > suffix.len()
            && path.ends_with(suffix)
            && path.as_bytes()[path.len() - suffix.len() - 1] == b'/')
}

/// `path_key` without `.md`.
fn note_path_key(path: &str) -> String {
    paths::strip_markdown_extension(&path_key(path)).to_owned()
}

/// `pick_best` of `set`; for a `name` with folders only among the files whose `key_of(path)` ends
/// with its segments.
fn pick_by_suffix(
    set: Option<&PathSet>,
    name: &str,
    key_of: impl Fn(&str) -> String,
) -> Option<PathRc> {
    let set = set?;
    if !name.contains('/') {
        return pick_best(set);
    }
    let mut best: Option<&PathRc> = None;
    set.for_each(|p| {
        if best.is_none_or(|b| better_path(p, b)) && ends_with_segments(&key_of(p), name) {
            best = Some(p);
        }
    });
    best.cloned()
}

// ---- ResolvePlan --------------------------------------------------------------------------------

/// The linking file and its folder as a plan joins targets to it: the same for every link of a
/// note, derived once.
#[derive(Debug, Clone, Default)]
pub struct From {
    pub path: String,
    /// `paths::dirname(path)`: a bare name's folder.
    pub dir: String,
    /// `paths::dirname(paths::normalize(path))` ("" for ""): a path's.
    pub normalized_dir: String,
}

impl From {
    pub fn of(path: &str) -> Self {
        From {
            path: path.to_owned(),
            dir: paths::dirname(path).to_owned(),
            normalized_dir: if path.is_empty() {
                String::new()
            } else {
                paths::dirname(&paths::normalize(path)).to_owned()
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Kind {
    /// Resolves to nothing (a path that normalises to "").
    #[default]
    Nothing,
    /// An empty target (`[[#^id]]`): the linking file.
    From,
    /// A name without folders.
    Bare,
    /// A path.
    Path,
}

/// One path tried: its NFC spelling and lower-cased key.
#[derive(Debug, Clone, Default)]
struct Probe {
    spelled: String,
    key: String,
    /// The key ends with .md / .markdown: only that file.
    markdown: bool,
}

/// The base-name lookup of the lower-cased path.
#[derive(Debug, Clone, Default)]
struct Name {
    path: String,
    stem: String,
    note_base: String,
    file_base: String,
    markdown: bool,
    attachment: bool,
}

/// What [`NameTable::resolve_plan`] looks a target up by: the keys derived from the target and the
/// linking file's path alone — pure, so any thread can derive them ([`ResolvePlan::complete`]);
/// otherwise they are derived when a lookup first needs them.
#[derive(Debug, Clone, Default)]
pub struct ResolvePlan {
    kind: Kind,
    attachment_first: bool,
    explicit_relative: bool,
    probe_count: u8,
    target: String,
    from: String,
    lowered: String,
    from_dir: String,
    probes: [OnceCell<Probe>; 2],
    name: OnceCell<Name>,
    alias_key: OnceCell<String>,
}

impl ResolvePlan {
    pub fn new(target: &str, from: &str, form: TargetForm) -> Self {
        Self::init(target, from, form, None)
    }

    pub fn with_from(target: &str, from: &From, form: TargetForm) -> Self {
        Self::init(target, &from.path, form, Some(from))
    }

    fn init(target: &str, from: &str, form: TargetForm, f: Option<&From>) -> Self {
        let mut p = ResolvePlan {
            target: clean_target(target, form),
            from: from.to_owned(),
            ..Default::default()
        };
        if p.target.is_empty() {
            p.kind = Kind::From;
            return p;
        }
        if !p.target.contains('/') && !p.target.starts_with('.') {
            p.kind = Kind::Bare;
            p.lowered = lower(&nfc(&p.target));
            p.attachment_first = is_attachment_extension(&paths::extension(&p.lowered));
            p.from_dir = match f {
                Some(f) => f.dir.clone(),
                None => paths::dirname(from).to_owned(),
            };
            p.probe_count = if p.from_dir.is_empty() { 1 } else { 2 };
            return p;
        }
        p.lowered = paths::normalize(&p.target);
        if p.lowered.is_empty() {
            p.kind = Kind::Nothing;
            return p;
        }
        p.kind = Kind::Path;
        p.attachment_first = is_attachment_extension(&paths::extension(&p.lowered));
        p.explicit_relative = p.target.starts_with("./") || p.target.starts_with("../");
        p.from_dir = match f {
            Some(f) => f.normalized_dir.clone(),
            None if from.is_empty() => String::new(),
            None => paths::dirname(&paths::normalize(from)).to_owned(),
        };
        let relative_first = p.explicit_relative && !from.is_empty();
        let under_from =
            !p.from_dir.is_empty() && !p.explicit_relative && !p.target.starts_with('/');
        p.probe_count = 1 + u8::from(relative_first || under_from);
        p
    }

    /// Derives every key now.
    pub fn complete(&self) {
        if self.kind != Kind::Bare && self.kind != Kind::Path {
            return;
        }
        for i in 0..self.probe_count {
            self.probe(usize::from(i));
        }
        self.name();
        self.alias_key();
    }

    fn probe_path(&self, i: usize) -> String {
        if self.kind == Kind::Bare {
            return if i == 0 {
                self.target.clone()
            } else {
                paths::join(&self.from_dir, &self.target)
            };
        }
        let relative_first = self.explicit_relative && !self.from.is_empty();
        if i == 0 && relative_first {
            return paths::join(&self.from_dir, &self.target);
        }
        if i == usize::from(relative_first) {
            return self.lowered.clone();
        }
        paths::join(&self.from_dir, &self.target)
    }

    fn probe(&self, i: usize) -> &Probe {
        self.probes[i].get_or_init(|| {
            let spelled = nfc(&self.probe_path(i)).into_owned();
            let key = if self.kind == Kind::Bare && i == 0 {
                self.lowered.clone()
            } else {
                lower(&spelled)
            };
            let markdown = has_markdown_suffix(&key);
            Probe {
                spelled,
                key,
                markdown,
            }
        })
    }

    fn name(&self) -> &Name {
        self.name.get_or_init(|| {
            let path = if self.kind == Kind::Bare {
                self.lowered.clone()
            } else {
                lower(&self.lowered)
            };
            let ext = paths::extension(&path);
            let markdown = is_markdown_extension(&ext);
            let attachment = is_attachment_extension(&ext);
            let stem = if markdown {
                paths::strip_markdown_extension(&path).to_owned()
            } else {
                path.clone()
            };
            Name {
                note_base: paths::basename(&stem).to_owned(),
                file_base: paths::basename(&path).to_owned(),
                stem,
                path,
                markdown,
                attachment,
            }
        })
    }

    fn alias_key(&self) -> &str {
        self.alias_key.get_or_init(|| alias_key(&self.target))
    }
}

// ---- NameTable ----------------------------------------------------------------------------------

/// The keys a note is filed under: derived from its path and aliases alone.
#[derive(Debug, Clone, Default)]
pub struct NoteNames {
    pub path_key: String,
    pub name_key: String,
    pub alias_keys: Vec<String>,
}

impl NoteNames {
    pub fn of(path: &str, aliases: &[String]) -> Self {
        NoteNames {
            path_key: path_key(path),
            name_key: note_name_key(path),
            alias_keys: aliases
                .iter()
                .map(|a| alias_key(a))
                .filter(|k| !k.is_empty())
                .collect(),
        }
    }
}

#[expect(
    clippy::disallowed_types,
    reason = "O(1) inverted link-resolution lookup tables queried by key; callers sort results deterministically"
)]
type Map = std::collections::HashMap<String, PathSet>;

#[derive(Debug, Clone, Copy)]
enum Field {
    ByPath,
    NoteNames,
    FileNames,
    Aliases,
}

/// Incrementally maintained lookup tables for link resolution.
#[derive(Debug, Clone, Default)]
pub struct NameTable {
    by_path: Map,
    note_names: Map,
    file_names: Map,
    aliases: Map,
    /// An overlay's table, read where this one has no entry (an entry with no files hides it).
    base: Option<Arc<NameTable>>,
}

impl NameTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty table that reads `base` wherever it was not changed itself — the names after a
    /// move (a few names change; a changed copy of the whole table would cost O(notes)).
    pub fn overlay(base: Arc<NameTable>) -> Self {
        NameTable {
            base: Some(base),
            ..Default::default()
        }
    }

    fn map(&self, f: Field) -> &Map {
        match f {
            Field::ByPath => &self.by_path,
            Field::NoteNames => &self.note_names,
            Field::FileNames => &self.file_names,
            Field::Aliases => &self.aliases,
        }
    }

    fn map_mut(&mut self, f: Field) -> &mut Map {
        match f {
            Field::ByPath => &mut self.by_path,
            Field::NoteNames => &mut self.note_names,
            Field::FileNames => &mut self.file_names,
            Field::Aliases => &mut self.aliases,
        }
    }

    pub fn add_note(&mut self, path: &PathRc, aliases: &[String]) {
        self.add_note_names(path, &NoteNames::of(path, aliases));
    }

    pub fn add_note_names(&mut self, path: &PathRc, names: &NoteNames) {
        self.add(Field::ByPath, &names.path_key, path);
        self.add(Field::NoteNames, &names.name_key, path);
        for k in &names.alias_keys {
            self.add(Field::Aliases, k, path);
        }
    }

    pub fn remove_note(&mut self, path: &str, aliases: &[String]) {
        self.remove(Field::ByPath, &path_key(path), path);
        self.remove(Field::NoteNames, &note_name_key(path), path);
        for a in aliases {
            self.remove(Field::Aliases, &alias_key(a), path);
        }
    }

    pub fn add_attachment(&mut self, path: &PathRc) {
        self.add(Field::ByPath, &path_key(path), path);
        self.add(Field::FileNames, &file_name_key(path), path);
    }

    pub fn remove_attachment(&mut self, path: &str) {
        self.remove(Field::ByPath, &path_key(path), path);
        self.remove(Field::FileNames, &file_name_key(path), path);
    }

    pub fn clear(&mut self) {
        *self = NameTable::default();
    }

    /// Every key of every map with its files, sorted (tests: two tables hold the same names).
    pub fn describe(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (name, f) in [
            ("path", Field::ByPath),
            ("note", Field::NoteNames),
            ("file", Field::FileNames),
            ("alias", Field::Aliases),
        ] {
            for (k, set) in self.map(f) {
                let sorted = set.sorted();
                let files: Vec<&str> = sorted.iter().map(|p| &**p).collect();
                let joined = files.join("|");
                out.push(format!("{name} {k} -> {joined}"));
            }
        }
        if self.base.is_some() {
            out.push("overlay".to_owned());
        }
        out.sort_by(|a, b| utf16_cmp(a, b));
        out
    }

    fn find(&self, f: Field, key: &str) -> Option<&PathSet> {
        match self.map(f).get(key) {
            Some(set) => (!set.is_empty()).then_some(set),
            None => self.base.as_ref().and_then(|b| b.find(f, key)),
        }
    }

    fn has_any(&self, f: Field) -> bool {
        !self.map(f).is_empty() || self.base.as_ref().is_some_and(|b| b.has_any(f))
    }

    fn add(&mut self, f: Field, key: &str, path: &PathRc) {
        if !self.map(f).contains_key(key) {
            let base = self
                .base
                .as_ref()
                .and_then(|b| b.find(f, key))
                .cloned()
                .unwrap_or_default();
            self.map_mut(f).insert(key.to_owned(), base);
        }
        self.map_mut(f)
            .get_mut(key)
            .expect("inserted above")
            .insert(path);
    }

    fn remove(&mut self, f: Field, key: &str, path: &str) {
        if self.base.is_none() {
            let map = self.map_mut(f);
            if let Some(set) = map.get_mut(key) {
                set.remove(path);
                if set.is_empty() {
                    map.remove(key);
                }
            }
            return;
        }
        // An overlay keeps an emptied entry: it hides the base's files under the key.
        if !self.map(f).contains_key(key) {
            let Some(base) = self.base.as_ref().and_then(|b| b.find(f, key)) else {
                return;
            };
            if !base.contains(path) {
                return;
            }
            let copy = base.clone();
            self.map_mut(f).insert(key.to_owned(), copy);
        }
        if let Some(set) = self.map_mut(f).get_mut(key) {
            set.remove(path);
        }
    }

    /// Resolves `target` written in `from` (see the module comment). An empty target (`[[#^id]]`)
    /// resolves to `from`. `None` when nothing matches.
    pub fn resolve(&self, target: &str, from: &str, form: TargetForm) -> Option<PathRc> {
        self.resolve_plan(&ResolvePlan::new(target, from, form))
    }

    /// [`resolve`](Self::resolve) of a planned target.
    pub fn resolve_plan(&self, plan: &ResolvePlan) -> Option<PathRc> {
        match plan.kind {
            Kind::Nothing => return None,
            Kind::From => {
                return (!plan.from.is_empty()).then(|| PathRc::from(plan.from.as_str()));
            }
            Kind::Bare | Kind::Path => {}
        }
        for i in 0..usize::from(plan.probe_count) {
            if let Some(hit) = self.lookup_path(plan.probe(i), plan.attachment_first) {
                return Some(hit);
            }
        }
        self.lookup_name(plan.name())
            .or_else(|| self.lookup_alias_key(plan.alias_key()))
    }

    /// [`resolve`](Self::resolve) of `target` written at the vault root, among notes only (a tag
    /// names a note, docs/SYNTAX.md §3).
    pub fn resolve_note(&self, target: &str, form: TargetForm) -> Option<PathRc> {
        let t = clean_target(target, form);
        let spelled = nfc(&paths::normalize(&t)).into_owned();
        if spelled.is_empty() {
            return None;
        }
        let key = lower(&spelled);
        let md = has_markdown_suffix(&key);
        let hit = if md {
            self.lookup_exact(&key, &spelled, "")
        } else {
            self.lookup_note(&key, &spelled)
        };
        if hit.is_some() {
            return hit;
        }
        let stem = if md {
            paths::strip_markdown_extension(&key).to_owned()
        } else {
            key.clone()
        };
        pick_by_suffix(
            self.find(Field::NoteNames, paths::basename(&stem)),
            &stem,
            note_path_key,
        )
        .or_else(|| self.lookup_alias_target(&t))
    }

    /// The note at exactly vault path `path` with `.md` / `.markdown` added (case-insensitive,
    /// NFC; among case variants the exact spelling wins), never an attachment.
    pub fn note_path(&self, path: &str) -> Option<PathRc> {
        let spelled = nfc(path);
        if spelled.is_empty() {
            return None;
        }
        self.lookup_note(&lower(&spelled), &spelled)
    }

    fn lookup_path(&self, probe: &Probe, attachment_first: bool) -> Option<PathRc> {
        if probe.markdown {
            return self.lookup_exact(&probe.key, &probe.spelled, "");
        }
        if attachment_first {
            return self
                .lookup_exact(&probe.key, &probe.spelled, "")
                .or_else(|| self.lookup_note(&probe.key, &probe.spelled));
        }
        self.lookup_note(&probe.key, &probe.spelled)
            .or_else(|| self.lookup_exact(&probe.key, &probe.spelled, ""))
    }

    fn lookup_exact(&self, key: &str, spelled: &str, suffix: &str) -> Option<PathRc> {
        let set = if suffix.is_empty() {
            self.find(Field::ByPath, key)
        } else {
            let mut full = String::with_capacity(key.len() + suffix.len());
            full.push_str(key);
            full.push_str(suffix);
            self.find(Field::ByPath, &full)
        }?;
        let spelled_as = |a: &str| {
            let n = nfc(a);
            n.len() == spelled.len() + suffix.len()
                && n.starts_with(spelled)
                && &n[spelled.len()..] == suffix
        };
        set.min_by(|a, b| {
            let ae = spelled_as(a);
            if ae != spelled_as(b) {
                ae
            } else {
                better_path(a, b)
            }
        })
    }

    fn lookup_note(&self, key: &str, spelled: &str) -> Option<PathRc> {
        self.lookup_exact(key, spelled, ".md")
            .or_else(|| self.lookup_exact(key, spelled, ".markdown"))
    }

    fn lookup_name(&self, name: &Name) -> Option<PathRc> {
        let notes = || {
            pick_by_suffix(
                self.find(Field::NoteNames, &name.note_base),
                &name.stem,
                note_path_key,
            )
        };
        let files = || {
            if name.markdown || !self.has_any(Field::FileNames) {
                return None;
            }
            pick_by_suffix(
                self.find(Field::FileNames, &name.file_base),
                &name.path,
                path_key,
            )
        };
        if name.attachment {
            files().or_else(notes)
        } else {
            notes().or_else(files)
        }
    }

    fn lookup_alias_target(&self, target: &str) -> Option<PathRc> {
        if !self.has_any(Field::Aliases) {
            return None;
        }
        self.find(Field::Aliases, &alias_key(target))
            .and_then(pick_best)
    }

    fn lookup_alias_key(&self, key: &str) -> Option<PathRc> {
        if !self.has_any(Field::Aliases) {
            return None;
        }
        self.find(Field::Aliases, key).and_then(pick_best)
    }
}
