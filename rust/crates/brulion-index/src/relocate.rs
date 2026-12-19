//! Moving and renaming without breaking links (docs/SYNTAX.md §2 "Rewriting on rename and move",
//! `relocate.cpp`): the shortest name that reaches a file ([`VaultIndex::link_target`],
//! [`VaultIndex::tag_target`]) and the relocation plan.
//!
//! [`VaultIndex::link_target`]: crate::VaultIndex::link_target
//! [`VaultIndex::tag_target`]: crate::VaultIndex::tag_target

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use brulion_markdown::{
    Link, LinkEdit, LinkKind, VaultConfig, find_note_tags, parse_note, retarget_links,
    retarget_tags, tag_syntax,
};
use brulion_text::fold_key;
use brulion_util::paths;
use brulion_util::strings::utf16_cmp;

use crate::canvasglue;
use crate::query::{
    QueryFilterKind, QueryNameEdit, QueryNameRef, find_query_names, format_query_name,
    retarget_query_names,
};
use crate::resolve::{
    NameTable, TargetForm, alias_link_keys, file_name_key, is_external_target, link_key,
    note_name_key, path_key,
};
use crate::smallsets::PathRc;
use crate::textutil::{is_this_page_value, lower, nfc};
use crate::vaultindex::{Entry, FileMove, NameCandidate, PathLink, VaultIndex, tag_name};

fn is_note_path(path: &str) -> bool {
    paths::is_markdown(path)
}

/// A note's path without `.md`, an attachment's path.
fn stem_of(path: &str) -> &str {
    if is_note_path(path) {
        paths::strip_markdown_extension(path)
    } else {
        path
    }
}

/// Can a wiki link hold `target` (between `[[` and `#` / `|`)?
pub(crate) fn wiki_safe(target: &str) -> bool {
    !target.is_empty()
        && target.trim() == target
        && !target.contains('#')
        && !target.contains('|')
        && !target.contains("[[")
        && !target.contains("]]")
        && !target.contains('\n')
        && !target.contains('\r')
}

/// The candidates of a link or tag target: the title, longer path suffixes, the path.
pub(crate) fn suffixes(path: &str) -> Vec<String> {
    let segments: Vec<&str> = stem_of(path).split('/').collect();
    (1..=segments.len())
        .map(|n| segments[segments.len() - n..].join("/"))
        .collect()
}

pub(crate) fn shortest_link_target(table: &NameTable, path: &str, from: &str) -> Option<String> {
    for candidate in suffixes(path) {
        if wiki_safe(&candidate)
            && table
                .resolve(&candidate, from, TargetForm::Parsed)
                .as_deref()
                == Some(path)
        {
            return Some(candidate);
        }
    }
    if is_note_path(path)
        && wiki_safe(path)
        && table.resolve(path, from, TargetForm::Parsed).as_deref() == Some(path)
    {
        return Some(path.to_owned());
    }
    None
}

pub(crate) fn shortest_tag_target(table: &NameTable, path: &str) -> Option<String> {
    if !is_note_path(path) {
        return None;
    }
    suffixes(path).into_iter().find(|c| {
        !tag_syntax(c).is_empty()
            && table.resolve_note(c, TargetForm::Parsed).as_deref() == Some(path)
    })
}

// ---- the relocation plan ------------------------------------------------------------------------

/// What names a file in a link: a note's title, an attachment's file name.
fn name_of(path: &str) -> String {
    if is_note_path(path) {
        paths::page_title(path).to_owned()
    } else {
        paths::basename(path).to_owned()
    }
}

/// Index after the last path separator of a written target (0 when there is none).
fn after_last_slash(s: &str) -> usize {
    s.rfind(['/', '\\']).map_or(0, |i| i + 1)
}

/// `file` written relative to the folder `from_dir` ("" for the vault root): "../Archiwum/Dom.md".
fn relative_path(from_dir: &str, file: &str) -> String {
    let from: Vec<&str> = if from_dir.is_empty() {
        Vec::new()
    } else {
        from_dir.split('/').collect()
    };
    let to: Vec<&str> = file.split('/').collect();
    let mut common = 0;
    while common < from.len() && common + 1 < to.len() && from[common] == to[common] {
        common += 1;
    }
    let mut parts: Vec<&str> = vec![".."; from.len() - common];
    parts.extend(&to[common..]);
    parts.join("/")
}

fn same_folder(a: &str, b: &str) -> bool {
    path_key(paths::dirname(a)) == path_key(paths::dirname(b))
}

/// A target written as renameLinks() writes one to a moved file.
fn moved_target(written: &str, named: &str, wanted: &str, name: &str, ext: &str) -> String {
    let cut = after_last_slash(written);
    if cut == 0 {
        return format!("{name}{ext}");
    }
    if same_folder(named, wanted) {
        return format!("{}{name}{ext}", &written[..cut]);
    }
    format!("{}{ext}", stem_of(wanted))
}

/// The Markdown extension a written target ends with, as written; "" when none.
fn written_extension(target: &str) -> String {
    for e in [".md", ".markdown"] {
        if target.len() >= e.len()
            && target.is_char_boundary(target.len() - e.len())
            && target[target.len() - e.len()..].eq_ignore_ascii_case(e)
        {
            return target[target.len() - e.len()..].to_owned();
        }
    }
    String::new()
}

/// Where the page's name ends in a `ref:` / `page:` value: before a `#Heading` or `|alias`.
fn name_end(value: &str) -> usize {
    value.find(['#', '|']).unwrap_or(value.len())
}

/// One note planned: where it is, where it goes, its text before and after.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RelocationFile {
    /// The note, where it is before the move.
    pub path: String,
    /// Where it is after the move.
    pub new_path: String,
    /// Its content the plan was made from…
    pub before: String,
    /// …and with the links and tags rewritten.
    pub after: String,
    pub links: usize,
    pub tags: usize,
    /// `` ```query `` filter values rewritten…
    pub queries: usize,
    /// …of them tag: / #tag values.
    pub query_tags: usize,
}

/// A note's names as `page:` matches them, folded.
#[derive(Debug, Clone)]
struct PageNames {
    path: PathRc,
    folded_path: String,
    names: Vec<NameCandidate>,
}

#[derive(Debug, Default)]
struct MovedNames {
    after: BTreeMap<String, Vec<String>>,
    any: BTreeSet<String>,
}

type KeyedPaths = Vec<(String, String)>;

/// The lookup tables of before and after the move and what the plan needs of the index (copies:
/// the plan stays valid after the index changed).
#[derive(Debug, Default)]
struct PlanData {
    before: Arc<NameTable>,
    after: NameTable,
    moved: BTreeMap<String, String>,
    moves: Vec<FileMove>,
    keys: BTreeSet<String>,
    tag_names: BTreeMap<String, String>,
    all_paths: Vec<String>,
    query_notes: BTreeSet<String>,
    tagged_notes: BTreeSet<String>,
    folded_paths: OnceLock<KeyedPaths>,
    folded_targets: OnceLock<KeyedPaths>,
    page_names: Vec<PageNames>,
    moved_page_names: Vec<PageNames>,
    pages_by_name: OnceLock<BTreeMap<String, Vec<String>>>,
    moved_names: OnceLock<MovedNames>,
}

fn prefix_range<'a>(by_key: &'a KeyedPaths, folded: &str) -> &'a [(String, String)] {
    let begin = by_key.partition_point(|e| e.0.as_str() < folded);
    let mut end = begin;
    while end < by_key.len() && by_key[end].0.starts_with(folded) {
        end += 1;
    }
    &by_key[begin..end]
}

impl PlanData {
    fn moved_or<'a>(&'a self, p: &'a str) -> &'a str {
        self.moved.get(p).map_or(p, String::as_str)
    }

    fn paths_by_folded_key(&self) -> &KeyedPaths {
        self.folded_paths.get_or_init(|| {
            let mut list: KeyedPaths = self
                .all_paths
                .iter()
                .map(|f| (fold_key(f), f.clone()))
                .collect();
            list.sort();
            list
        })
    }

    fn targets_by_folded_key(&self) -> &KeyedPaths {
        self.folded_targets.get_or_init(|| {
            let mut list: KeyedPaths = self
                .moved
                .iter()
                .map(|(from, to)| (fold_key(to), from.clone()))
                .collect();
            list.sort();
            list
        })
    }

    fn pages_by_folded_name(&self) -> &BTreeMap<String, Vec<String>> {
        self.pages_by_name.get_or_init(|| {
            let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for n in &self.page_names {
                map.entry(n.folded_path.clone())
                    .or_default()
                    .push(n.path.to_string());
                for c in &n.names {
                    map.entry(c.folded.clone())
                        .or_default()
                        .push(n.path.to_string());
                }
            }
            map
        })
    }

    fn names_of_moved_pages(&self) -> &MovedNames {
        self.moved_names.get_or_init(|| {
            let mut names = MovedNames::default();
            for n in &self.moved_page_names {
                let to = self.moved.get(&*n.path).cloned().unwrap_or_default();
                names.any.insert(n.folded_path.clone());
                names
                    .after
                    .entry(fold_key(stem_of(&to)))
                    .or_default()
                    .push(to.clone());
                names
                    .after
                    .entry(fold_key(paths::page_title(&to)))
                    .or_default()
                    .push(to.clone());
                for c in &n.names {
                    names.any.insert(c.folded.clone());
                    if !c.alias.is_empty() {
                        names
                            .after
                            .entry(c.folded.clone())
                            .or_default()
                            .push(to.clone());
                    }
                }
            }
            let keys: Vec<String> = names.after.keys().cloned().collect();
            names.any.extend(keys);
            names
        })
    }

    /// The notes `page:value` matches in a query of the note at `from`, before or after the move.
    fn pages_matching(&self, value: &str, from: &str, after_move: bool) -> BTreeSet<String> {
        let v = value.trim();
        let folded = fold_key(v);
        let mut out = BTreeSet::new();
        if let Some(list) = self.pages_by_folded_name().get(&folded) {
            for p in list {
                if !after_move || !self.moved.contains_key(p) {
                    out.insert(p.clone());
                }
            }
        }
        if after_move && let Some(list) = self.names_of_moved_pages().after.get(&folded) {
            out.extend(list.iter().cloned());
        }
        let hit = if after_move {
            self.after.resolve(v, from, TargetForm::Raw)
        } else {
            self.before.resolve(v, from, TargetForm::Raw)
        };
        if let Some(hit) = hit
            && is_note_path(&hit)
        {
            out.insert(hit.to_string());
        }
        out
    }

    fn new_page_value(
        &self,
        q: &QueryNameRef,
        path: &str,
        new_path: &str,
        moved_source: bool,
    ) -> String {
        let value = &q.value;
        if is_this_page_value(value) || value.contains('*') || self.page_names.is_empty() {
            return String::new();
        }
        let cut = name_end(value);
        let target = value[..cut].trim();
        if target.is_empty() {
            return String::new();
        }
        if !moved_source
            && !self.keys.contains(&link_key(target, TargetForm::Raw))
            && !self
                .names_of_moved_pages()
                .any
                .contains(&fold_key(value.trim()))
        {
            return String::new();
        }
        let matched = self.pages_matching(value, path, false);
        if matched.len() != 1 {
            return String::new();
        }
        let named = matched.into_iter().next().expect("one");
        let wanted = self.moved_or(&named).to_owned();
        let exactly: BTreeSet<String> = BTreeSet::from([wanted.clone()]);
        if self.pages_matching(value, new_path, true) == exactly {
            return String::new();
        }
        let mut candidates = Vec::new();
        if named != wanted {
            candidates.push(moved_target(
                target,
                &named,
                &wanted,
                paths::page_title(&wanted),
                &written_extension(target),
            ));
        }
        candidates.extend(suffixes(&wanted));
        candidates.push(wanted.clone());
        let rest = &value[cut..];
        for candidate in candidates {
            let written = format!("{candidate}{rest}");
            if written != *value
                && !is_this_page_value(&written)
                && !written.contains('*')
                && self.pages_matching(&written, new_path, true) == exactly
                && !format_query_name(q, &written).is_empty()
            {
                return written;
            }
        }
        String::new()
    }

    fn new_tag_name(&self, name: &str) -> String {
        if name.is_empty() || !self.keys.contains(&link_key(name, TargetForm::Parsed)) {
            return String::new();
        }
        let Some(named) = self.before.resolve_note(name, TargetForm::Parsed) else {
            return String::new();
        };
        let wanted = self.moved_or(&named).to_owned();
        if self.after.resolve_note(name, TargetForm::Parsed).as_deref() == Some(wanted.as_str()) {
            return String::new();
        }
        let mut target = String::new();
        if *named != *wanted {
            if !name.contains('/') {
                target = paths::page_title(&wanted).to_owned();
            } else if same_folder(&named, &wanted) {
                let segments: Vec<&str> = stem_of(&wanted).split('/').collect();
                let keep = name.matches('/').count() + 1;
                target = segments[segments.len().saturating_sub(keep)..].join("/");
            } else {
                target = stem_of(&wanted).to_owned();
            }
            if tag_syntax(&target).is_empty()
                || self
                    .after
                    .resolve_note(&target, TargetForm::Parsed)
                    .as_deref()
                    != Some(wanted.as_str())
            {
                target.clear();
            }
        }
        if target.is_empty() {
            target = shortest_tag_target(&self.after, &wanted).unwrap_or_default();
        }
        target
    }

    fn new_query_value(
        &self,
        q: &QueryNameRef,
        path: &str,
        new_path: &str,
        moved_source: bool,
    ) -> String {
        match q.kind {
            QueryFilterKind::Tag => {
                let key = lower(&nfc(&q.value));
                if let Some(n) = self.tag_names.get(&key) {
                    return n.clone();
                }
                self.new_tag_name(&tag_name(&key))
            }
            QueryFilterKind::Page => self.new_page_value(q, path, new_path, moved_source),
            QueryFilterKind::Ref => {
                let value = &q.value;
                if is_this_page_value(value) {
                    return String::new();
                }
                let cut = name_end(value);
                let target = value[..cut].trim();
                if target.is_empty()
                    || (!moved_source && !self.keys.contains(&link_key(target, TargetForm::Raw)))
                {
                    return String::new();
                }
                let Some(named) = self.before.resolve(target, path, TargetForm::Raw) else {
                    return String::new();
                };
                let wanted = self.moved_or(&named).to_owned();
                if self
                    .after
                    .resolve(target, new_path, TargetForm::Raw)
                    .as_deref()
                    == Some(wanted.as_str())
                {
                    return String::new();
                }
                let written = self.new_target(target, LinkKind::Wiki, &named, &wanted, new_path);
                if written.is_empty() {
                    String::new()
                } else {
                    format!("{written}{}", &value[cut..])
                }
            }
            QueryFilterKind::Path => self.new_path_value(&q.value),
            _ => String::new(),
        }
    }

    fn new_path_value(&self, value: &str) -> String {
        let mut skip = 0;
        while value[skip..].starts_with("./") {
            skip += 2;
        }
        while value[skip..].starts_with('/') {
            skip += 1;
        }
        let prefix = nfc(&value[skip..]).into_owned();
        if prefix.is_empty() || prefix.contains('*') {
            return String::new();
        }
        let mut new_prefix = String::new();
        let mut matched: BTreeSet<&str> = BTreeSet::new();
        let prefix_chars = prefix.chars().count();
        for (_, file) in prefix_range(self.paths_by_folded_key(), &fold_key(&prefix)) {
            let Some(to) = self.moved.get(file) else {
                return String::new();
            };
            if !brulion_qt::starts_with_ignoring_case(file, &prefix) {
                return String::new();
            }
            let cut = file
                .char_indices()
                .nth(prefix_chars)
                .map_or(file.len(), |(i, _)| i);
            let rest = &file[cut..];
            if !to.ends_with(rest) {
                return String::new();
            }
            let candidate = &to[..to.len() - rest.len()];
            if !matched.is_empty() && candidate != new_prefix {
                return String::new();
            }
            new_prefix = candidate.to_owned();
            matched.insert(file);
        }
        if matched.is_empty() || new_prefix.is_empty() || new_prefix == prefix {
            return String::new();
        }
        let new_folded = fold_key(&new_prefix);
        if prefix_range(self.paths_by_folded_key(), &new_folded)
            .iter()
            .any(|e| !self.moved.contains_key(&e.1))
            || prefix_range(self.targets_by_folded_key(), &new_folded)
                .iter()
                .any(|e| !matched.contains(e.1.as_str()))
        {
            return String::new();
        }
        format!("{}{new_prefix}", &value[..skip])
    }

    fn exact_markdown_target(
        &self,
        link_target: &str,
        path: &str,
        named: &str,
        wanted: &str,
        new_from: &str,
    ) -> Option<String> {
        let written = link_target.trim().replace('\\', "/");
        if written.is_empty() {
            return None;
        }
        let note = is_note_path(named);
        let named_key = path_key(named);
        let names = |candidate: &str| {
            if candidate.is_empty() {
                return false;
            }
            let key = path_key(candidate);
            key == named_key
                || (note
                    && (format!("{key}.md") == named_key || format!("{key}.markdown") == named_key))
        };
        let dot_slash = written.starts_with("./");
        let rooted = written.starts_with('/');
        let from_dir = paths::dirname(path);
        let relative = if dot_slash || written.starts_with("../") {
            if !names(&paths::join(from_dir, &written)) {
                return None;
            }
            true
        } else if rooted {
            if !names(&paths::normalize(&written)) {
                return None;
            }
            false
        } else if names(&paths::normalize(&written)) {
            from_dir.is_empty()
        } else if !from_dir.is_empty() && names(&paths::join(from_dir, &written)) {
            true
        } else {
            return None;
        };
        let file = if note && is_note_path(wanted) {
            format!(
                "{}{}",
                paths::strip_markdown_extension(wanted),
                written_extension(&written)
            )
        } else {
            wanted.to_owned()
        };
        let mut candidates = Vec::new();
        if relative {
            let rel = relative_path(paths::dirname(new_from), &file);
            let up = rel.starts_with("../");
            if !dot_slash || up {
                candidates.push(rel.clone());
            }
            if !up {
                candidates.push(format!("./{rel}"));
            }
        } else {
            candidates.push(format!("{}{file}", if rooted { "/" } else { "" }));
        }
        for candidate in candidates {
            if self
                .after
                .resolve(&candidate, new_from, TargetForm::Parsed)
                .as_deref()
                == Some(wanted)
            {
                return Some(if path_key(&candidate) == path_key(&written) {
                    String::new()
                } else {
                    candidate
                });
            }
        }
        None
    }

    fn new_target(
        &self,
        link_target: &str,
        kind: LinkKind,
        named: &str,
        wanted: &str,
        from: &str,
    ) -> String {
        let written = link_target.trim();
        let wiki = kind != LinkKind::Markdown;
        let note = is_note_path(wanted);
        let reaches = |target: &str| {
            !target.is_empty()
                && self
                    .after
                    .resolve(target, from, TargetForm::Parsed)
                    .as_deref()
                    == Some(wanted)
        };
        let ext = if note {
            written_extension(written)
        } else {
            String::new()
        };
        let mut target = String::new();
        if named != wanted {
            target = moved_target(written, named, wanted, &name_of(wanted), &ext);
            if !reaches(&target) {
                target.clear();
            }
        }
        if target.is_empty() {
            if wiki {
                target = shortest_link_target(&self.after, wanted, from).unwrap_or_default();
            } else {
                target = format!(
                    "{}{}",
                    stem_of(wanted),
                    if note && !ext.is_empty() { ".md" } else { "" }
                );
                if !reaches(&target) {
                    target = wanted.to_owned();
                }
                if !reaches(&target) {
                    target.clear();
                }
            }
        }
        if wiki && !wiki_safe(&target) {
            return String::new();
        }
        if target == written {
            String::new()
        } else {
            target
        }
    }

    fn plan_canvas(&self, path: &str, json: &str) -> RelocationFile {
        let mut file = RelocationFile {
            path: path.to_owned(),
            new_path: self.moved_or(path).to_owned(),
            before: json.to_owned(),
            ..Default::default()
        };
        let mut moved_sorted: Vec<(&String, &String)> = self.moved.iter().collect();
        moved_sorted.sort();
        let mut moved_path = |written: &str| -> String {
            let p = paths::normalize(written);
            if let Some(to) = self.moved.get(&p) {
                return to.clone();
            }
            for (from, to) in &moved_sorted {
                if brulion_qt::eq_ignoring_case(from, &p) {
                    return (*to).clone();
                }
            }
            written.to_owned()
        };
        let (mut links, mut tags, mut queries, mut query_tags) = (0, 0, 0, 0);
        let mut plan_text = |text: &str| -> String {
            let f = self.plan_file(path, text, None);
            links += f.links;
            tags += f.tags;
            queries += f.queries;
            query_tags += f.query_tags;
            f.after
        };
        let out = canvasglue::rewrite_canvas(json, &mut plan_text, &mut moved_path);
        let (after, path_links) = out.unwrap_or_else(|| (json.to_owned(), 0));
        file.links = links + path_links;
        file.tags = tags;
        file.queries = queries;
        file.query_tags = query_tags;
        file.after = after;
        file
    }

    /// `known`: the index's record of the note when `content` is its content.
    fn plan_file(
        &self,
        path: &str,
        content: &str,
        known: Option<(&Entry, &[PathLink])>,
    ) -> RelocationFile {
        let mut file = RelocationFile {
            path: path.to_owned(),
            new_path: self.moved_or(path).to_owned(),
            before: content.to_owned(),
            ..Default::default()
        };
        let moved_source = self.moved.contains_key(path);
        let mut edits: Vec<LinkEdit> = Vec::new();
        let new_path = file.new_path.clone();
        let mut plan_link = |link: &Link, named: Option<&str>| {
            let Some(named) = named else {
                return;
            };
            let wanted = self.moved_or(named);
            if link.kind == LinkKind::Markdown
                && let Some(exact) =
                    self.exact_markdown_target(&link.target, path, named, wanted, &new_path)
            {
                if !exact.is_empty() {
                    edits.push(LinkEdit {
                        from: link.from,
                        to: link.to,
                        new_target: exact,
                    });
                }
                return;
            }
            if self
                .after
                .resolve(&link.target, &new_path, TargetForm::Parsed)
                .as_deref()
                == Some(wanted)
            {
                return;
            }
            let target = self.new_target(&link.target, link.kind, named, wanted, &new_path);
            if !target.is_empty() {
                edits.push(LinkEdit {
                    from: link.from,
                    to: link.to,
                    new_target: target,
                });
            }
        };
        let parsed;
        match known {
            Some((entry, links)) => {
                for l in links {
                    if !l.key.is_empty() && (moved_source || self.keys.contains(&*l.key)) {
                        plan_link(&entry.note.links[l.link], l.target.as_deref());
                    }
                }
            }
            None => {
                // Only the links are read: the zone task clocks are measured in cannot matter.
                parsed = parse_note(
                    "",
                    content,
                    &VaultConfig::default(),
                    &jiff::tz::TimeZone::UTC,
                );
                for link in &parsed.links {
                    let path_link = link.kind == LinkKind::Wiki
                        || link.kind == LinkKind::Embed
                        || (link.kind == LinkKind::Markdown && !is_external_target(&link.target));
                    if path_link
                        && !link.target.trim().is_empty()
                        && (moved_source
                            || self
                                .keys
                                .contains(&link_key(&link.target, TargetForm::Parsed)))
                    {
                        let named = self.before.resolve(&link.target, path, TargetForm::Parsed);
                        plan_link(link, named.as_deref());
                    }
                }
            }
        }
        let mut text = retarget_links(content, &edits, known.map(|(e, _)| e.note.links.as_slice()));
        if text != content {
            file.links = edits.len();
        }
        if !self.tag_names.is_empty() && (known.is_none() || self.tagged_notes.contains(path)) {
            let tagged = retarget_tags(&text, &self.tag_names);
            if tagged != text {
                let tags = find_note_tags(&text);
                let renamed = tags
                    .iter()
                    .filter(|t| self.tag_names.contains_key(&lower(&t.name)))
                    .count();
                file.tags = renamed.max(1);
                text = tagged;
            }
        }
        let query_names = match known {
            None => find_query_names(&text, None),
            Some((entry, _)) if self.query_notes.contains(path) => {
                find_query_names(&text, (text == content).then_some(&*entry.note))
            }
            Some(_) => Vec::new(),
        };
        let mut query_edits = Vec::new();
        let mut query_tags = 0;
        for q in &query_names {
            let value = self.new_query_value(q, path, &file.new_path, moved_source);
            if value.is_empty() || value == q.value || format_query_name(q, &value).is_empty() {
                continue;
            }
            query_edits.push(QueryNameEdit {
                from: q.from,
                to: q.to,
                value,
            });
            if q.kind == QueryFilterKind::Tag {
                query_tags += 1;
            }
        }
        if !query_edits.is_empty() {
            let (out, applied) = retarget_query_names(&text, &query_edits);
            text = out;
            file.queries = applied;
            file.query_tags = query_tags.min(applied);
        }
        file.after = text;
        file
    }
}

/// What moving or renaming files changes in the notes, planned before the move (see
/// `vaultindex.h`'s `RelocationPlan`): the notes to rewrite so every link and tag keeps naming the
/// file it named. A plan stays valid after the index changed: it keeps the lookup tables of
/// before and after the move.
#[derive(Debug, Clone, Default)]
pub struct RelocationPlan {
    d: Option<Arc<PlanData>>,
    files: Vec<RelocationFile>,
}

impl RelocationPlan {
    /// The moves planned (files the index knows; no-ops dropped).
    pub fn moves(&self) -> Vec<FileMove> {
        self.d.as_ref().map(|d| d.moves.clone()).unwrap_or_default()
    }

    /// The notes to rewrite, by path.
    pub fn files(&self) -> &[RelocationFile] {
        &self.files
    }

    /// Links rewritten in all notes, the ```query filters naming a moved page or folder counted
    /// as links.
    pub fn links(&self) -> usize {
        self.files
            .iter()
            .map(|f| f.links + f.queries - f.query_tags)
            .sum()
    }

    /// Tag occurrences rewritten, the ```query tag filters among them.
    pub fn tags(&self) -> usize {
        self.files.iter().map(|f| f.tags + f.query_tags).sum()
    }

    /// The ```query filter values among them.
    pub fn queries(&self) -> usize {
        self.files.iter().map(|f| f.queries).sum()
    }

    /// The plan for note `path` (its path before the move) applied to `content` — the note as read
    /// after the move, when it no longer equals its planned `before`. Notes outside the plan get
    /// their links checked too. Returns `content` when nothing changes.
    pub fn rewrite(&self, path: &str, content: &str) -> String {
        let Some(d) = &self.d else {
            return content.to_owned();
        };
        let p = paths::normalize(path);
        for f in &self.files {
            if f.path == p && f.before == content {
                return f.after.clone();
            }
        }
        if canvasglue::is_canvas_path(&p) {
            d.plan_canvas(&p, content).after
        } else if p.to_ascii_lowercase().ends_with(".base") {
            rewrite_base_for_moves(content, &d.moves)
        } else {
            d.plan_file(&p, content, None).after
        }
    }
}

/// Update `file.path`, `file.folder`, and `file.inFolder(...)` string literals inside an Obsidian
/// `.base` YAML file when referenced files or folders are moved or renamed.
fn rewrite_base_for_moves(content: &str, moves: &[FileMove]) -> String {
    if moves.is_empty() {
        return content.to_owned();
    }
    let mut out = content.to_owned();
    // Exact file path moves (`file.path == "Old.md"` / `!=`).
    for m in moves {
        for q in ['"', '\''] {
            let from_lit = format!("{q}{}{q}", m.from);
            let to_lit = format!("{q}{}{q}", m.to);
            if out.contains(&from_lit) {
                out = out.replace(&from_lit, &to_lit);
            }
        }
    }
    // Folder moves detected when all moved files share a renamed parent directory.
    let mut folder_pairs: Vec<(String, String)> = Vec::new();
    for m in moves {
        let from_dir = paths::dirname(&m.from);
        let to_dir = paths::dirname(&m.to);
        if !from_dir.is_empty()
            && !to_dir.is_empty()
            && from_dir != to_dir
            && paths::basename(&m.from) == paths::basename(&m.to)
        {
            let pair = (from_dir.to_owned(), to_dir.to_owned());
            if !folder_pairs.contains(&pair) {
                folder_pairs.push(pair);
            }
        }
    }
    for (from_dir, to_dir) in &folder_pairs {
        for q in ['"', '\''] {
            let from_call = format!("file.inFolder({q}{from_dir}{q})");
            let to_call = format!("file.inFolder({q}{to_dir}{q})");
            if out.contains(&from_call) {
                out = out.replace(&from_call, &to_call);
            }
            let from_eq = format!("file.folder == {q}{from_dir}{q}");
            let to_eq = format!("file.folder == {q}{to_dir}{q}");
            if out.contains(&from_eq) {
                out = out.replace(&from_eq, &to_eq);
            }
        }
    }
    out
}

/// [`VaultIndex::plan_relocation`] a few notes at a time, for a caller that must stay responsive:
/// the lookup tables and the notes to look at are prepared at once, [`Self::step`] plans notes
/// until its time is up. Holds only while the index does not change ([`Self::valid`]).
#[derive(Debug)]
pub struct RelocationPlanner {
    version: i64,
    serial: u64,
    plan: RelocationPlan,
    sources: Vec<String>,
    next: usize,
}

impl RelocationPlanner {
    pub fn new(index: &VaultIndex, moves: &[FileMove]) -> Self {
        let mut planner = RelocationPlanner {
            version: index.version(),
            serial: index.serial(),
            plan: RelocationPlan::default(),
            sources: Vec::new(),
            next: 0,
        };
        let mut p = PlanData::default();
        struct Known {
            from: String,
            to: String,
            aliases: Vec<String>,
            note: bool,
        }
        let mut known: Vec<Known> = Vec::new();
        for m in moves {
            let from = paths::normalize(&m.from);
            let to = paths::normalize(&m.to);
            if from.is_empty() || to.is_empty() || from == to || p.moved.contains_key(&from) {
                continue;
            }
            if let Some(e) = index.entry(&from) {
                known.push(Known {
                    from: from.clone(),
                    to: to.clone(),
                    aliases: e.note.aliases.clone(),
                    note: true,
                });
            } else if index.attachment_set.contains(from.as_str()) {
                known.push(Known {
                    from: from.clone(),
                    to: to.clone(),
                    aliases: Vec::new(),
                    note: false,
                });
            } else {
                continue;
            }
            p.moved.insert(from.clone(), to.clone());
            p.moves.push(FileMove { from, to });
        }
        if known.is_empty() {
            return planner;
        }
        p.before = index.names.clone();
        p.after = NameTable::overlay(p.before.clone());
        let mut sources: BTreeSet<String> = BTreeSet::new();
        for k in &known {
            if k.note {
                p.after.remove_note(&k.from, &k.aliases);
                p.keys.insert(note_name_key(&k.from));
                p.keys.insert(note_name_key(&k.to));
                for a in &k.aliases {
                    p.keys.extend(alias_link_keys(a));
                }
                sources.insert(k.from.clone());
            } else {
                p.after.remove_attachment(&k.from);
                p.keys.insert(file_name_key(&k.from));
                p.keys.insert(file_name_key(&k.to));
            }
        }
        for k in &known {
            let to = PathRc::from(k.to.as_str());
            if k.note {
                p.after.add_note(&to, &k.aliases);
            } else {
                p.after.add_attachment(&to);
            }
        }
        for (key, notes) in &index.tag_index {
            let target = p.new_tag_name(&tag_name(key));
            if target.is_empty() {
                continue;
            }
            p.tag_names.insert(key.clone(), target);
            notes.for_each(|n, _| {
                sources.insert(n.to_string());
            });
        }
        if !p.tag_names.is_empty() {
            for (key, notes) in &index.tag_index {
                let mut k = key.replace('\\', "/");
                while k.ends_with('/') {
                    k.pop();
                }
                if !p.tag_names.contains_key(&k) {
                    continue;
                }
                notes.for_each(|n, _| {
                    p.tagged_notes.insert(n.to_string());
                });
            }
        }
        let query_notes = index.query_notes();
        if !query_notes.is_empty() {
            p.all_paths = index.paths().iter().map(|s| s.to_string()).collect();
            p.all_paths
                .extend(index.attachments().iter().map(|s| s.to_string()));
            for slot in index.entries.values() {
                let e = &slot.entry;
                p.page_names.push(PageNames {
                    path: e.path.clone(),
                    folded_path: e.folded_path.clone(),
                    names: e.names.clone(),
                });
            }
            for k in &known {
                if k.note
                    && let Some(e) = index.entry(&k.from)
                {
                    p.moved_page_names.push(PageNames {
                        path: e.path.clone(),
                        folded_path: e.folded_path.clone(),
                        names: e.names.clone(),
                    });
                }
            }
            p.query_notes = query_notes.iter().map(|s| s.to_string()).collect();
            sources.extend(p.query_notes.iter().cloned());
        }
        for key in &p.keys {
            if let Some(set) = index.sources_by_key.get(key.as_str()) {
                set.for_each(|s| {
                    sources.insert(s.to_string());
                });
            }
        }
        planner.sources = sources.into_iter().collect();
        planner.sources.sort_by(|a, b| utf16_cmp(a, b));
        planner.plan.d = Some(Arc::new(p));
        planner
    }

    /// Plans notes until `out_of_time()` (at least one while there are any); true once every note
    /// is planned. Does nothing when the index changed (`index` must be the planner's).
    pub fn step(&mut self, index: &VaultIndex, out_of_time: &mut dyn FnMut() -> bool) -> bool {
        if self.done() {
            return true;
        }
        if !self.valid(index) {
            return false;
        }
        let d = self.plan.d.clone().expect("planned");
        loop {
            let source = &self.sources[self.next];
            self.next += 1;
            if let Some(slot) = index.slot(source) {
                let f = if canvasglue::is_canvas_path(source) {
                    let json = index
                        .canvas_sources
                        .get(source.as_str())
                        .map_or(String::new(), |s| s.to_string());
                    d.plan_canvas(source, &json)
                } else {
                    d.plan_file(
                        source,
                        &slot.entry.content,
                        Some((&slot.entry, &slot.links)),
                    )
                };
                if f.after != f.before {
                    self.plan.files.push(f);
                }
            }
            if self.done() || out_of_time() {
                break;
            }
        }
        self.done()
    }

    pub fn done(&self) -> bool {
        self.next >= self.sources.len()
    }

    /// The index has not changed since the planner was made.
    pub fn valid(&self, index: &VaultIndex) -> bool {
        index.serial() == self.serial && index.version() == self.version
    }

    /// The plan (complete once [`Self::done`]).
    pub fn plan(&self) -> RelocationPlan {
        self.plan.clone()
    }
}

impl VaultIndex {
    /// Plans moving or renaming files so that links and tags keep their targets (see
    /// [`RelocationPlan`]). Nothing is changed: apply the plan after the files moved.
    pub fn plan_relocation(&self, moves: &[FileMove]) -> RelocationPlan {
        let mut planner = RelocationPlanner::new(self, moves);
        while !planner.step(self, &mut || false) {}
        planner.plan()
    }
}
