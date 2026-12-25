//! The read-only views of a [`VaultIndex`] (`vaultindex_views.cpp`): notes, links, backlinks,
//! unlinked references, tags (as page links, docs/SYNTAX.md §3), tasks, reminders, journals,
//! search, suggestions, the graph.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use brulion_markdown::{
    BlockKind, LinkPartTarget, LinkPartTargetKind, ParsedNote, block_at_line, link_path_parts,
    tag_syntax,
};
use brulion_text::{fold_key, fold_key_with_map, split_lines};
use brulion_util::paths;
use brulion_util::strings::{utf16_cmp, utf16_len};

use crate::relocate::{shortest_link_target, shortest_tag_target};
use crate::resolve::{
    NameTable, TargetForm, clean_target, is_page_target, note_name_key, path_key,
};
use crate::smallsets::PathRc;
use crate::suggest::{NameRank, RankQuery, rank_units};
use crate::textutil::{
    EXCERPT_LENGTH, compare_names, excerpt_start, fold_query, index_of_token, index_of_word_start,
    line_excerpt, lower, nfc,
};
use crate::unlinked::{find_mentions, mention_matchers};
use crate::vaultindex::*;

/// First line after the frontmatter, else 0.
fn body_start_line(note: &ParsedNote) -> usize {
    match note.blocks.first() {
        Some(b) if b.kind == BlockKind::Frontmatter => b.end_line + 1,
        _ => 0,
    }
}

/// Can a block be offered for `((` completion?
fn suggestable(block: &brulion_markdown::Block) -> bool {
    block.kind != BlockKind::Frontmatter && !block.text.as_str().trim().is_empty()
}

/// Of `lines[from..to]`, the one containing the most of the folded `terms` as whole tokens (the
/// first of those), with an excerpt around the earliest such term.
fn find_excerpt(
    lines: &[brulion_text::Line<'_>],
    terms: &[String],
    from: usize,
    to: usize,
) -> Option<(usize, String)> {
    if terms.is_empty() {
        return None;
    }
    let mut found = None;
    let mut found_terms = 0;
    for (i, line) in lines
        .iter()
        .enumerate()
        .take(to.min(lines.len()))
        .skip(from)
    {
        let folded = fold_key_with_map(line.text);
        let mut best: Option<(usize, usize)> = None;
        let mut matched = 0;
        for t in terms {
            let Some(k) = index_of_token(&folded.text, t, 0) else {
                continue;
            };
            matched += 1;
            if best.is_none_or(|(b, _)| k < b) {
                best = Some((k, t.len()));
            }
        }
        if matched <= found_terms {
            continue;
        }
        let (k, len) = best.expect("matched");
        let start = folded.to_original(k);
        let end = folded.to_original(k + len);
        found = Some((i, line_excerpt(line.text, start, end, EXCERPT_LENGTH)));
        found_terms = matched;
        if matched == terms.len() {
            break;
        }
    }
    found
}

/// The first `count` of `entries` (by path) most recent first — seq descending, equal seqs in
/// path order.
fn most_recent(entries: &[Arc<Entry>], count: usize) -> Vec<Arc<Entry>> {
    let mut keys: Vec<(u64, usize)> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.seq, i))
        .collect();
    let newer = |a: &(u64, usize), b: &(u64, usize)| b.0.cmp(&a.0).then(a.1.cmp(&b.1));
    let count = count.min(entries.len());
    if count == entries.len() {
        keys.sort_by(newer);
    } else if count > 0 {
        keys.select_nth_unstable_by(count - 1, newer);
        keys.truncate(count);
        keys.sort_by(newer);
    } else {
        keys.clear();
    }
    keys.iter()
        .take(count)
        .map(|&(_, i)| entries[i].clone())
        .collect()
}

/// A page suggestion with what it is ordered by.
#[derive(Debug, Clone)]
struct ScoredPage {
    s: PageSuggestion,
    rank: NameRank,
    alias: bool,
    name: String,
    name_len: usize,
    seq: u64,
}

fn scored_cmp(a: &ScoredPage, b: &ScoredPage) -> Ordering {
    b.rank
        .cmp(&a.rank)
        .then_with(|| a.alias.cmp(&b.alias))
        .then_with(|| a.name_len.cmp(&b.name_len))
        .then_with(|| b.seq.cmp(&a.seq))
        .then_with(|| compare_names(&a.s.title, &b.s.title))
        .then_with(|| utf16_cmp(&a.s.path, &b.s.path))
}

fn resolves_first(a: &ScoredPage, b: &ScoredPage) -> Ordering {
    utf16_len(&a.s.path)
        .cmp(&utf16_len(&b.s.path))
        .then_with(|| compare_names(&a.s.title, &b.s.title))
        .then_with(|| utf16_cmp(&a.s.path, &b.s.path))
}

/// Orders `scored`, then puts the pages of each name among the first `count` in
/// [`resolves_first`] order into the places they got.
fn sort_suggestions(scored: &mut [ScoredPage], count: usize) {
    scored.sort_by(scored_cmp);
    let count = count.min(scored.len());
    if count == 0 {
        return;
    }
    let (rank, alias, len) = {
        let last = &scored[count - 1];
        (last.rank, last.alias, last.name_len)
    };
    let mut end = count;
    while end < scored.len()
        && scored[end].rank == rank
        && scored[end].alias == alias
        && scored[end].name_len == len
    {
        end += 1;
    }
    let mut places: BTreeMap<(bool, String), Vec<usize>> = BTreeMap::new();
    for s in scored.iter().take(count) {
        places.entry((s.alias, s.name.clone())).or_default();
    }
    for (i, s) in scored.iter().enumerate().take(end) {
        if let Some(at) = places.get_mut(&(s.alias, s.name.clone())) {
            at.push(i);
        }
    }
    for at in places.values() {
        if at.len() < 2 {
            continue;
        }
        let mut group: Vec<ScoredPage> = at.iter().map(|&i| scored[i].clone()).collect();
        group.sort_by(resolves_first);
        for (k, g) in group.into_iter().enumerate() {
            scored[at[k]] = g;
        }
    }
}

impl VaultIndex {
    // ---- tags as page links ---------------------------------------------------------------------

    /// The note `tag` names; `None` when none.
    pub(crate) fn resolve_tag_path(&self, tag: &str) -> Option<PathRc> {
        let name = tag_name(tag);
        if name.is_empty() {
            return None;
        }
        let hit = self.names.resolve_note(&name, TargetForm::Parsed)?;
        self.entry(&hit).is_some().then_some(hit)
    }

    /// Notes with a ```query block (by path).
    pub(crate) fn query_notes(&self) -> Arc<Vec<SharedPath>> {
        let cached = self.cache.borrow().query_notes.clone();
        if let Some(list) = cached {
            self.cache.borrow_mut().unread_patches = 0;
            return list;
        }
        let sorted = self.sorted_entries();
        let list: Vec<SharedPath> = sorted
            .iter()
            .filter(|e| crate::query::has_query_blocks(&e.content, &e.note))
            .map(|e| e.path.clone())
            .collect();
        let list = Arc::new(list);
        self.builds.borrow_mut().query_notes += 1;
        let mut c = self.cache.borrow_mut();
        c.unread_patches = 0;
        c.query_notes = Some(list.clone());
        list
    }

    pub(crate) fn tag_targets(&self) -> Arc<TagTargets> {
        let cached = self.cache.borrow().tag_targets.clone();
        if let Some(t) = cached {
            self.cache.borrow_mut().unread_patches = 0;
            return t;
        }
        let mut t = TagTargets::default();
        for tag in self.tag_index.keys() {
            let Some(page) = self.resolve_tag_path(tag) else {
                continue;
            };
            t.by_tag.insert(tag.clone(), page.clone());
            t.by_page.entry(page).or_default().push(tag.clone());
        }
        for keys in t.by_page.values_mut() {
            keys.sort_by(|a, b| utf16_cmp(a, b));
        }
        let t = Arc::new(t);
        self.builds.borrow_mut().tag_targets += 1;
        let mut c = self.cache.borrow_mut();
        c.unread_patches = 0;
        c.tag_targets = Some(t.clone());
        t
    }

    /// The tag keys naming `path`: resolved ones for a note, for a missing page the unresolved
    /// ones that would name it.
    pub(crate) fn tag_keys_for(&self, path: &str) -> Vec<String> {
        if path.is_empty() || !paths::is_markdown(path) {
            return Vec::new();
        }
        let targets = self.tag_targets();
        if self.entry(path).is_some() {
            return targets.by_page.get(path).cloned().unwrap_or_default();
        }
        let key = path_key(paths::strip_markdown_extension(&paths::normalize(path)));
        if key.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<String> = self
            .tag_index
            .keys()
            .filter(|tag| {
                !targets.by_tag.contains_key(*tag)
                    && (key == **tag
                        || (key.len() > tag.len()
                            && key.ends_with(tag.as_str())
                            && key.as_bytes()[key.len() - tag.len() - 1] == b'/'))
            })
            .cloned()
            .collect();
        out.sort_by(|a, b| utf16_cmp(a, b));
        out
    }

    // ---- notes ----------------------------------------------------------------------------------

    /// The parsed note, or `None`.
    pub fn note(&self, path: &str) -> Option<&ParsedNote> {
        self.entry(path).map(|e| &*e.note)
    }

    /// The parsed note, shared.
    pub fn shared_note(&self, path: &str) -> Option<Arc<ParsedNote>> {
        self.entry(path).map(|e| e.note.clone())
    }

    /// Every note's path, sorted (code units).
    pub fn paths(&self) -> Arc<Vec<SharedPath>> {
        let cached = self.cache.borrow().paths.clone();
        if let Some(list) = cached {
            self.cache.borrow_mut().unread_patches = 0;
            return list;
        }
        let sorted = self.sorted_entries();
        let list = Arc::new(sorted.iter().map(|e| e.path.clone()).collect::<Vec<_>>());
        self.builds.borrow_mut().paths += 1;
        let mut c = self.cache.borrow_mut();
        c.unread_patches = 0;
        c.paths = Some(list.clone());
        list
    }

    pub fn note_count(&self) -> usize {
        self.entries.len()
    }

    pub fn journal_count(&self) -> usize {
        self.journal_notes
    }

    /// Visits every note in the order of [`Self::paths`].
    pub fn for_each_note(&self, mut visit: impl FnMut(&str, &ParsedNote)) {
        let sorted = self.sorted_entries();
        for e in sorted.iter() {
            visit(&e.path, &e.note);
        }
    }

    /// The attachments (non-Markdown files), sorted.
    pub fn attachments(&self) -> Arc<Vec<SharedPath>> {
        let cached = self.cache.borrow().attachments.clone();
        if let Some(list) = cached {
            self.cache.borrow_mut().unread_patches = 0;
            return list;
        }
        let mut list: Vec<SharedPath> = self.attachment_set.iter().cloned().collect();
        list.sort_by(|a, b| utf16_cmp(a, b));
        let list = Arc::new(list);
        self.builds.borrow_mut().attachments += 1;
        let mut c = self.cache.borrow_mut();
        c.unread_patches = 0;
        c.attachments = Some(list.clone());
        list
    }

    /// Notes with a ```query block (sorted by path).
    pub fn notes_with_queries(&self) -> Arc<Vec<SharedPath>> {
        self.query_notes()
    }

    /// Is `path` an indexed note or attachment?
    pub fn contains(&self, path: &str) -> bool {
        self.entry(path).is_some() || self.attachment_set.contains(path)
    }

    /// The text of a note as last indexed (a canvas: its cards' text); `None` when unknown.
    pub fn content(&self, path: &str) -> Option<Arc<str>> {
        self.entry(path).map(|e| e.content.clone())
    }

    /// The text of the file as last indexed: a note's, a canvas's JSON; `None` when unknown.
    pub fn file_text(&self, path: &str) -> Option<Arc<str>> {
        if crate::canvasglue::is_canvas_path(path) {
            return self.canvas_sources.get(path).cloned();
        }
        self.content(path)
    }

    // ---- links ----------------------------------------------------------------------------------

    /// Resolves a link target (docs/SYNTAX.md §2) written in note `from`; `#fragment` and
    /// `|display` are ignored. Attachments are found too.
    pub fn resolve_link(&self, target: &str, from: &str) -> Option<SharedPath> {
        let hit = self.names.resolve(target, from, TargetForm::Raw)?;
        self.contains(&hit).then_some(hit)
    }

    /// Where the names lead now, kept for later: [`NameTable::resolve`] answers from it as it is
    /// here, whatever is renamed, deleted or made after. Costs nothing until a name changes.
    pub fn names_now(&self) -> Arc<NameTable> {
        Arc::clone(&self.names)
    }

    /// The folder at `path` when a note lies in it or below, spelled as the index spells it.
    pub fn note_folder(&self, path: &str) -> Option<String> {
        let folder = paths::normalize(path);
        if folder.is_empty() {
            return None;
        }
        self.note_folders
            .get(&path_key(&folder))
            .map(|f| f.spelled.clone())
    }

    /// What parent part `part` (1 … n−1) of the page-link target `target` written in `from`
    /// opens (docs/SYNTAX.md §2 "Path parts").
    pub fn resolve_link_part(
        &self,
        target: &str,
        part: usize,
        from: &str,
    ) -> Option<LinkPartTarget> {
        let parts = link_path_parts(target);
        if part < 1 || part >= parts.len() {
            return None;
        }
        let prefix = target[..parts[part - 1].to].to_owned();
        let mut folder = String::new();
        if let Some(page) = self.resolve_link(target, from)
            && paths::is_markdown(&page)
        {
            let written: Vec<&str> = paths::strip_markdown_extension(&page).split('/').collect();
            if written.len() >= parts.len() {
                let offset = written.len() - parts.len();
                let mut same = true;
                for (k, p) in parts.iter().enumerate() {
                    let mut segment = &target[p.from..p.to];
                    if k + 1 == parts.len() {
                        segment = paths::strip_markdown_extension(segment);
                    }
                    if path_key(segment) != path_key(written[offset + k]) {
                        same = false;
                        break;
                    }
                }
                if same {
                    folder = written[..offset + part].join("/");
                }
            }
        }
        if !folder.is_empty()
            && let Some(beside) = self.names.note_path(&folder)
            && self.contains(&beside)
        {
            return Some(LinkPartTarget {
                kind: LinkPartTargetKind::Page,
                path: beside.to_string(),
                prefix,
            });
        }
        if let Some(page) = self.resolve_link(&prefix, from)
            && paths::is_markdown(&page)
        {
            return Some(LinkPartTarget {
                kind: LinkPartTargetKind::Page,
                path: page.to_string(),
                prefix,
            });
        }
        if !folder.is_empty() {
            return Some(LinkPartTarget {
                kind: LinkPartTargetKind::Folder,
                path: folder,
                prefix,
            });
        }
        if let Some(f) = self.note_folder(&prefix) {
            return Some(LinkPartTarget {
                kind: LinkPartTargetKind::Folder,
                path: f,
                prefix,
            });
        }
        let dir = paths::dirname(from);
        if !dir.is_empty()
            && let Some(f) = self.note_folder(&format!("{dir}/{prefix}"))
        {
            return Some(LinkPartTarget {
                kind: LinkPartTargetKind::Folder,
                path: f,
                prefix,
            });
        }
        Some(LinkPartTarget {
            kind: LinkPartTargetKind::New,
            path: String::new(),
            prefix,
        })
    }

    /// The links of a note with their current resolution, in document order.
    pub fn outgoing_links(&self, path: &str) -> Vec<ResolvedLink> {
        let Some(slot) = self.slot(path) else {
            return Vec::new();
        };
        let note = &slot.entry.note;
        let mut out: Vec<ResolvedLink> = slot
            .links
            .iter()
            .map(|l| ResolvedLink {
                link: note.links[l.link].clone(),
                target: l.target.clone(),
            })
            .collect();
        for &r in &slot.entry.refs {
            let link = &note.links[r];
            out.push(ResolvedLink {
                link: link.clone(),
                target: self.block_owner(&link.block_id),
            });
        }
        out.sort_by_key(|r| r.link.from);
        out
    }

    /// Links from other notes to `path` (wiki links, embeds, Markdown links, `((id))` references
    /// to its blocks): journals first (newest first), then other notes by path, links in document
    /// order. For a page that does not exist yet, the links that would resolve to it.
    pub fn backlinks(&self, path: &str) -> Vec<Backlink> {
        let mut found: Vec<FoundLink<'_>> = Vec::new();
        let me = self.entry(path);
        if me.is_none() && !self.attachment_set.contains(path) && !path.is_empty() {
            let name_key = note_name_key(path);
            let key = path_key(paths::strip_markdown_extension(&paths::normalize(path)));
            if let Some(un) = self.unresolved.get(name_key.as_str()) {
                collect_links(self, path, un, &mut found, &|link, l| {
                    if l.target.is_some()
                        || *l.key != *name_key
                        || !is_page_target(&link.target, TargetForm::Parsed)
                    {
                        return false;
                    }
                    let written = path_key(paths::strip_markdown_extension(&paths::normalize(
                        &clean_target(&link.target, TargetForm::Parsed),
                    )));
                    written == key
                        || (key.len() > written.len()
                            && key.ends_with(&written)
                            && key.as_bytes()[key.len() - written.len() - 1] == b'/')
                });
            }
        }
        if let Some(inc) = self.incoming.get(path) {
            collect_links(self, path, inc, &mut found, &|_, l| l.target == Some(path));
        }
        if let Some(me) = me {
            for id in me.note.block_ids.keys() {
                if self.block_owner(id).as_deref() != Some(path) {
                    continue;
                }
                let Some(sources) = self.block_ref_sources.get(id) else {
                    continue;
                };
                for s in sources.iter() {
                    if &**s == path {
                        continue;
                    }
                    let Some(src) = self.entry(s) else {
                        continue;
                    };
                    for &r in &src.refs {
                        if src.note.links[r].block_id == *id {
                            found.push(FoundLink {
                                entry: src,
                                link: r,
                            });
                        }
                    }
                }
            }
        }
        found.sort_by(|a, b| {
            if !Arc::ptr_eq(a.entry, b.entry) {
                return relevance_cmp(a.entry, b.entry);
            }
            a.entry.note.links[a.link]
                .from
                .cmp(&b.entry.note.links[b.link].from)
        });
        found
            .iter()
            .map(|f| {
                let link = f.entry.note.links[f.link].clone();
                Backlink {
                    path: f.entry.path.clone(),
                    block: block_at_line(&f.entry.note, link.line),
                    link,
                }
            })
            .collect()
    }

    /// Notes whose path-based links resolve to `path`, sorted — the files to rewrite when it is
    /// renamed (with `path` itself only when it links to itself by name).
    pub fn links_to(&self, path: &str) -> Vec<SharedPath> {
        let Some(inc) = self.incoming.get(path) else {
            return Vec::new();
        };
        let mut out = inc.keys();
        let by_name = self.slot(path).is_some_and(|s| {
            s.links
                .iter()
                .any(|l| l.target.as_deref() == Some(path) && !l.key.is_empty())
        });
        if !by_name && let Some(at) = out.iter().position(|p| &**p == path) {
            out.remove(at);
        }
        out
    }

    /// Plain-text mentions of the page's title or aliases in other notes (see
    /// `vaultindex.h`): one per line, journals first, at most [`MAX_UNLINKED_REFERENCES`].
    pub fn unlinked_references(&self, path: &str) -> Vec<UnlinkedRef> {
        let mut out = Vec::new();
        let Some(e) = self.entry(path) else {
            return out;
        };
        let mut names = vec![e.note.title.clone()];
        names.extend(e.note.aliases.iter().cloned());
        let matchers = mention_matchers(&names);
        if matchers.is_empty() {
            return out;
        }
        let ordered = self.entries_by_relevance();
        for other in ordered.iter() {
            if *other.path == *path || crate::canvasglue::is_canvas_path(&other.path) {
                continue;
            }
            let low = other.lower_content();
            if !matchers.iter().any(|m| low.contains(m.first_word.as_str())) {
                continue;
            }
            let mentions = find_mentions(
                &other.content,
                &other.note,
                &matchers,
                MAX_UNLINKED_REFERENCES - out.len(),
            );
            for m in mentions {
                out.push(UnlinkedRef {
                    path: other.path.clone(),
                    line: m.line,
                    excerpt: m.excerpt,
                });
            }
            if out.len() >= MAX_UNLINKED_REFERENCES {
                break;
            }
        }
        out
    }

    /// Link targets that do not exist (pages only), most linked first.
    pub fn missing_pages(&self) -> Arc<Vec<MissingPage>> {
        let cached = self.cache.borrow().missing.clone();
        if let Some(list) = cached {
            self.cache.borrow_mut().unread_patches = 0;
            return list;
        }
        let mut out = Vec::new();
        for (key, counts) in &self.unresolved {
            let sources = counts.keys();
            let mut name = String::new();
            let mut page = false;
            for s in &sources {
                let Some(slot) = self.slot(s) else {
                    continue;
                };
                let Some(l) = slot
                    .links
                    .iter()
                    .find(|pl| pl.key == *key && pl.target.is_none())
                else {
                    continue;
                };
                let target = &slot.entry.note.links[l.link].target;
                page = is_page_target(target, TargetForm::Parsed);
                name = nfc(&clean_target(target, TargetForm::Parsed)).into_owned();
                break;
            }
            if page && !name.is_empty() {
                out.push(MissingPage { name, sources });
            }
        }
        out.sort_by(|a, b| {
            b.sources
                .len()
                .cmp(&a.sources.len())
                .then_with(|| compare_names(&a.name, &b.name))
        });
        let list = Arc::new(out);
        self.builds.borrow_mut().missing += 1;
        let mut c = self.cache.borrow_mut();
        c.unread_patches = 0;
        c.missing = Some(list.clone());
        list
    }

    /// The shortest wiki-link target that resolves to `path` when written in `from` (docs/SYNTAX.md
    /// §2); `None` when `path` is not indexed or no wiki link can name it.
    pub fn link_target(&self, path: &str, from: &str) -> Option<String> {
        let path = paths::normalize(path);
        if path.is_empty() || !self.contains(&path) {
            return None;
        }
        shortest_link_target(&self.names, &path, &paths::normalize(from))
    }

    /// The shortest tag name that names note `path`; `None` for an attachment, an unknown path or
    /// a name no tag can hold.
    pub fn tag_target(&self, path: &str) -> Option<String> {
        let path = paths::normalize(path);
        if path.is_empty() || self.entry(&path).is_none() {
            return None;
        }
        shortest_tag_target(&self.names, &path)
    }

    // ---- blocks, tags, tasks, reminders, journals -----------------------------------------------

    /// The block with explicit id `id` anywhere in the vault (a leading `^` or surrounding `((…))`
    /// accepted; duplicated ids: the smallest path wins).
    pub fn block_by_id(&self, id: &str) -> Option<BlockRef> {
        let mut clean = id.trim();
        if clean.starts_with("((") && clean.ends_with("))") && clean.len() >= 4 {
            clean = clean[2..clean.len() - 2].trim();
        }
        if let Some(rest) = clean.strip_prefix('^') {
            clean = rest;
        }
        if clean.is_empty() {
            return None;
        }
        let owner = self.block_owner(clean)?;
        let e = self.entry(&owner)?;
        let index = *e.note.block_ids.get(clean)?;
        Some(BlockRef {
            path: owner,
            block: index,
        })
    }

    /// Tags with their use, most used first (ties by name).
    pub fn tags(&self) -> Arc<Vec<TagCount>> {
        let cached = self.cache.borrow().tags.clone();
        if let Some(list) = cached {
            self.cache.borrow_mut().unread_patches = 0;
            return list;
        }
        let mut out = Vec::with_capacity(self.tag_index.len());
        for (tag, counts) in &self.tag_index {
            let paths = counts.keys();
            let mut count = 0usize;
            counts.for_each(|_, c| count += c.max(0) as usize);
            let mut display = String::new();
            for p in &paths {
                if let Some(s) = self.entry(p).and_then(|e| e.tag_spellings().get(tag))
                    && !s.is_empty()
                {
                    display = s.clone();
                    break;
                }
            }
            if display.is_empty() {
                display = tag.clone();
            }
            out.push(TagCount {
                tag: tag.clone(),
                count,
                paths,
                display,
            });
        }
        out.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| compare_names(&a.tag, &b.tag))
        });
        let list = Arc::new(out);
        self.builds.borrow_mut().tags += 1;
        let mut c = self.cache.borrow_mut();
        c.unread_patches = 0;
        c.tags = Some(list.clone());
        list
    }

    /// The note a tag names (docs/SYNTAX.md §3 "Tags as page links").
    pub fn resolve_tag(&self, tag: &str) -> Option<SharedPath> {
        self.resolve_tag_path(tag)
    }

    /// The tags in use that name `path` (keys), sorted; for a missing page those that would.
    pub fn tags_naming(&self, path: &str) -> Vec<String> {
        self.tag_keys_for(path)
    }

    /// The blocks and pages of other notes carrying a tag that names `path`.
    pub fn tag_references(&self, path: &str) -> Vec<TagReference> {
        let keys = self.tag_keys_for(path);
        // The places found per note (block −1 for the page, the key's index), in the order found:
        // the notes are put in order once, then each note's places by block (stably: the first
        // key found for a block is the one listed) — what the C++'s stable sort of all of them by
        // (note, block) gives, with fewer comparisons of paths.
        #[expect(
            clippy::disallowed_types,
            reason = "pointer-keyed per-note grouping map whose values are immediately sorted by relevance_cmp before returning"
        )]
        let mut groups: std::collections::HashMap<*const Entry, NotePlaces<'_>> =
            std::collections::HashMap::new();
        for (k, key) in keys.iter().enumerate() {
            let Some(notes) = self.tag_index.get(key) else {
                continue;
            };
            notes.for_each(|p, _| {
                if &**p == path {
                    return;
                }
                let Some(e) = self.entry(p) else {
                    return;
                };
                let places = &mut groups.entry(Arc::as_ptr(e)).or_insert((e, Vec::new())).1;
                if e.page_tags().contains(key) {
                    places.push((-1, k));
                }
                for (i, b) in e.note.blocks.iter().enumerate() {
                    if b.kind != BlockKind::Frontmatter && b.tags.contains(key) {
                        places.push((i as i64, k));
                    }
                }
            });
        }
        let mut notes: Vec<NotePlaces<'_>> = groups.into_values().collect();
        notes.sort_by(|a, b| relevance_cmp(a.0, b.0));
        let mut out: Vec<TagReference> = Vec::new();
        for (e, mut places) in notes {
            places.sort_by_key(|p| p.0);
            let mut last: Option<i64> = None;
            for (block, k) in places {
                if last == Some(block) {
                    continue;
                }
                last = Some(block);
                out.push(TagReference {
                    path: e.path.clone(),
                    block: usize::try_from(block).ok(),
                    tag: keys[k].clone(),
                });
            }
        }
        out
    }

    /// Notes with a tag that names `path`, sorted.
    pub fn tags_to(&self, path: &str) -> Vec<SharedPath> {
        let mut files: BTreeSet<PathRc> = BTreeSet::new();
        for key in self.tag_keys_for(path) {
            if let Some(notes) = self.tag_index.get(&key) {
                notes.for_each(|p, _| {
                    files.insert(p.clone());
                });
            }
        }
        let mut out: Vec<SharedPath> = files.into_iter().collect();
        out.sort_by(|a, b| utf16_cmp(a, b));
        out
    }

    /// Every task (notes by path, tasks in document order).
    pub fn tasks(&self) -> Arc<Vec<TaskRef>> {
        let cached = self.cache.borrow().tasks.clone();
        if let Some(list) = cached {
            self.cache.borrow_mut().unread_patches = 0;
            return list;
        }
        let sorted = self.sorted_entries();
        let mut out = Vec::new();
        for e in sorted.iter() {
            append_tasks(e, &mut out);
        }
        let list = Arc::new(out);
        self.builds.borrow_mut().tasks += 1;
        let mut c = self.cache.borrow_mut();
        c.unread_patches = 0;
        c.tasks = Some(list.clone());
        list
    }

    /// Every reminder (notes by path, document order), with the task when the block is one.
    pub fn reminders(&self) -> Arc<Vec<ReminderRef>> {
        let cached = self.cache.borrow().reminders.clone();
        if let Some(list) = cached {
            self.cache.borrow_mut().unread_patches = 0;
            return list;
        }
        let sorted = self.sorted_entries();
        let mut out = Vec::new();
        for e in sorted.iter() {
            append_reminders(e, &mut out);
        }
        let list = Arc::new(out);
        self.builds.borrow_mut().reminders += 1;
        let mut c = self.cache.borrow_mut();
        c.unread_patches = 0;
        c.reminders = Some(list.clone());
        list
    }

    /// One note's tasks as [`Self::tasks`] lists them.
    pub fn tasks_of(&self, path: &str) -> Vec<TaskRef> {
        let mut out = Vec::new();
        if let Some(e) = self.entry(path) {
            append_tasks(e, &mut out);
        }
        out
    }

    /// One note's reminders as [`Self::reminders`] lists them.
    pub fn reminders_of(&self, path: &str) -> Vec<ReminderRef> {
        let mut out = Vec::new();
        if let Some(e) = self.entry(path) {
            append_reminders(e, &mut out);
        }
        out
    }

    /// Daily notes, newest first (ties by path).
    pub fn journals(&self) -> Arc<Vec<JournalRef>> {
        let cached = self.cache.borrow().journals.clone();
        if let Some(list) = cached {
            self.cache.borrow_mut().unread_patches = 0;
            return list;
        }
        let mut out: Vec<JournalRef> = self
            .entries
            .values()
            .filter_map(|s| {
                s.entry.note.journal_date.map(|date| JournalRef {
                    date,
                    path: s.entry.path.clone(),
                })
            })
            .collect();
        out.sort_by(journal_cmp);
        let list = Arc::new(out);
        self.builds.borrow_mut().journals += 1;
        let mut c = self.cache.borrow_mut();
        c.unread_patches = 0;
        c.journals = Some(list.clone());
        list
    }

    // ---- search and suggestions -----------------------------------------------------------------

    /// Full-text search: each hit with the best matching body line and an excerpt around it. An
    /// empty query gives no hits. Builds the documents still pending first.
    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchHit> {
        let mut out = Vec::new();
        if limit == 0 || query.trim().is_empty() {
            return out;
        }
        self.flush_search_shared();
        let hits = self.search.borrow().index.search(query, limit);
        for raw in hits {
            let Some(e) = self.entry(&raw.id) else {
                continue;
            };
            let mut hit = SearchHit {
                path: e.path.clone(),
                title: e.note.title.clone(),
                score: raw.score,
                line: None,
                excerpt: String::new(),
                literal: raw.literal,
            };
            let lines = split_lines(&e.content);
            let body = body_start_line(&e.note);
            let found = find_excerpt(&lines, &raw.terms, body, lines.len())
                .or_else(|| find_excerpt(&lines, &raw.terms, 0, body));
            if let Some((line, text)) = found {
                hit.line = Some(line);
                hit.excerpt = text;
            } else if let Some(first) = e.note.blocks.iter().find(|b| suggestable(b)) {
                hit.excerpt = excerpt_start(first.text.as_str(), EXCERPT_LENGTH);
            }
            out.push(hit);
        }
        out
    }

    /// Pages for `[[` completion and the quick switcher (see `vaultindex.h`).
    pub fn suggest_pages(&self, prefix: &str, limit: usize) -> Vec<PageSuggestion> {
        let mut out = Vec::new();
        if limit == 0 {
            return out;
        }
        let q = fold_query(prefix);
        if q.is_empty() {
            let sorted = self.sorted_entries();
            for e in most_recent(&sorted, limit) {
                out.push(PageSuggestion {
                    path: e.path.clone(),
                    title: e.note.title.clone(),
                    alias: String::new(),
                });
            }
            return out;
        }
        let with_path = q.contains('/');
        let query = RankQuery::new(&q);
        let mut scored: Vec<ScoredPage> = Vec::new();
        for slot in self.entries.values() {
            let e = &slot.entry;
            let mut best = NameRank::None;
            let mut best_name: Option<&str> = None;
            let mut best_alias: &str = "";
            let units = e.name_units();
            for (k, c) in e.names.iter().enumerate() {
                let r = rank_units(&units[k], &query);
                if r > best {
                    best = r;
                    best_name = Some(&c.folded);
                    best_alias = &c.alias;
                }
            }
            if with_path {
                let r = rank_units(&units[e.names.len()], &query);
                if r > best {
                    best = r;
                    best_name = Some(&e.folded_path);
                    best_alias = "";
                }
            }
            let Some(name) = best_name else {
                continue;
            };
            if best == NameRank::None {
                continue;
            }
            scored.push(ScoredPage {
                s: PageSuggestion {
                    path: e.path.clone(),
                    title: e.note.title.clone(),
                    alias: best_alias.to_owned(),
                },
                rank: best,
                alias: !best_alias.is_empty(),
                name: name.to_owned(),
                name_len: utf16_len(name),
                seq: e.seq,
            });
        }
        sort_suggestions(&mut scored, limit);
        out.extend(scored.into_iter().take(limit).map(|s| s.s));
        out
    }

    /// Completions for `#` (see `vaultindex.h`).
    pub fn suggest_tags(&self, prefix: &str, limit: usize) -> Vec<TagSuggestion> {
        let mut out: Vec<TagSuggestion> = Vec::new();
        if limit == 0 {
            return out;
        }
        let typed = prefix.strip_prefix('#').unwrap_or(prefix);
        let key = fold_key(typed);
        let tag_key = |name: &str| lower(&nfc(name));
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let all = self.tags();
        let tag_item = |t: &TagCount, seen: &mut BTreeSet<String>| {
            seen.insert(t.tag.clone());
            TagSuggestion {
                tag: if t.display.is_empty() {
                    t.tag.clone()
                } else {
                    t.display.clone()
                },
                count: t.count,
                page: false,
                path: self.resolve_tag(&t.tag),
            }
        };
        let mut contains: BTreeMap<&str, &TagCount> = BTreeMap::new();
        let mut contains_order: Vec<&TagCount> = Vec::new();
        for t in all.iter() {
            let folded = fold_key(&t.tag);
            if key.is_empty() || folded.starts_with(&key) {
                out.push(tag_item(t, &mut seen));
            } else if folded.contains(&key) {
                contains.insert(&t.tag, t);
                contains_order.push(t);
            }
            if out.len() >= limit {
                return out;
            }
        }
        for s in self.suggest_pages(typed, limit) {
            let shown = if s.alias.is_empty() {
                &s.title
            } else {
                &s.alias
            };
            if !key.is_empty()
                && !fold_key(shown).contains(&key)
                && !fold_key(&s.path).contains(&key)
            {
                continue;
            }
            let mut name = shown.clone();
            if self.resolve_tag(&name).as_deref() != Some(&*s.path) {
                name = self.tag_target(&s.path).unwrap_or_default();
            }
            let k = tag_key(&name);
            if name.is_empty() || seen.contains(&k) || tag_syntax(&name).is_empty() {
                continue;
            }
            if let Some(in_use) = contains.get(k.as_str()) {
                out.push(tag_item(in_use, &mut seen));
            } else {
                seen.insert(k);
                out.push(TagSuggestion {
                    tag: name,
                    count: 0,
                    page: true,
                    path: Some(s.path.clone()),
                });
            }
            if out.len() >= limit {
                return out;
            }
        }
        for t in contains_order {
            if out.len() >= limit {
                break;
            }
            if !seen.contains(&t.tag) {
                out.push(tag_item(t, &mut seen));
            }
        }
        out
    }

    /// Blocks for `((` completion (see `vaultindex.h`).
    pub fn suggest_blocks(&self, text: &str, limit: usize) -> Vec<BlockRef> {
        let mut out = Vec::new();
        if limit == 0 {
            return out;
        }
        let folded_query = fold_query(text);
        let words: Vec<&str> = folded_query.split(' ').filter(|w| !w.is_empty()).collect();
        let sorted = self.sorted_entries();
        if words.is_empty() {
            let mut rest = Vec::new();
            let mut done = 0;
            let mut wanted = limit.max(16);
            while done < sorted.len() {
                let recent = most_recent(&sorted, wanted);
                for e in recent.iter().skip(done) {
                    if out.len() >= limit {
                        break;
                    }
                    for (i, b) in e.note.blocks.iter().enumerate() {
                        if !suggestable(b) {
                            continue;
                        }
                        if !b.id.is_empty() {
                            out.push(BlockRef {
                                path: e.path.clone(),
                                block: i,
                            });
                        } else if rest.len() < limit {
                            rest.push(BlockRef {
                                path: e.path.clone(),
                                block: i,
                            });
                        }
                    }
                }
                if out.len() >= limit {
                    break;
                }
                done = recent.len();
                wanted = wanted.saturating_mul(4);
            }
            out.extend(rest);
            out.truncate(limit);
            return out;
        }
        let by_recency = most_recent(&sorted, sorted.len());
        struct Scored {
            r: BlockRef,
            score: i32,
            rank: usize,
            line: usize,
        }
        let mut scored = Vec::new();
        let first = words[0];
        for (rank, e) in by_recency.iter().enumerate() {
            let folded = e.folded_block_texts();
            for (i, b) in e.note.blocks.iter().enumerate() {
                let f = &folded[i];
                if !words.iter().all(|w| f.contains(w)) || !suggestable(b) {
                    continue;
                }
                let quality = if f.starts_with(first) {
                    2
                } else if index_of_word_start(f, first).is_some() {
                    1
                } else {
                    0
                };
                let score = if b.id.is_empty() { 0 } else { 4 } + quality;
                scored.push(Scored {
                    r: BlockRef {
                        path: e.path.clone(),
                        block: i,
                    },
                    score,
                    rank,
                    line: b.line,
                });
            }
        }
        scored.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then(a.rank.cmp(&b.rank))
                .then(a.line.cmp(&b.line))
        });
        out.extend(scored.into_iter().take(limit).map(|s| s.r));
        out
    }

    // ---- graph ----------------------------------------------------------------------------------

    /// The note graph (see `vaultindex.h`).
    pub fn graph(&self, include_tags: bool, include_missing: bool) -> GraphData {
        let mut out = GraphData::default();
        let mut node_index: BTreeMap<String, usize> = BTreeMap::new();
        let mut edge_set: BTreeSet<(String, String)> = BTreeSet::new();
        let mut missing_ids: BTreeMap<String, String> = BTreeMap::new();
        let add_node =
            |out: &mut GraphData, node_index: &mut BTreeMap<String, usize>, n: GraphNode| {
                node_index.insert(n.id.clone(), out.nodes.len());
                out.nodes.push(n);
            };
        let add_edge = |out: &mut GraphData,
                        node_index: &BTreeMap<String, usize>,
                        edge_set: &mut BTreeSet<(String, String)>,
                        source: &str,
                        target: &str| {
            if source == target {
                return;
            }
            if !edge_set.insert((source.to_owned(), target.to_owned())) {
                return;
            }
            out.edges.push(GraphEdge {
                source: source.to_owned(),
                target: target.to_owned(),
            });
            let s = node_index.get(source).copied().unwrap_or(0);
            out.nodes[s].degree += 1;
            let t = node_index.get(target).copied().unwrap_or(0);
            out.nodes[t].degree += 1;
        };
        let sorted = self.sorted_entries();
        let tag_targets = self.tag_targets();
        for e in sorted.iter() {
            add_node(
                &mut out,
                &mut node_index,
                GraphNode {
                    id: e.path.to_string(),
                    title: e.note.title.clone(),
                    degree: 0,
                    is_tag: false,
                    is_missing: false,
                },
            );
        }
        for e in sorted.iter() {
            let slot = &self.entries[&e.path];
            for l in &slot.links {
                if let Some(t) = &l.target {
                    if self.entry(t).is_some() {
                        add_edge(&mut out, &node_index, &mut edge_set, &e.path, t);
                    }
                    continue;
                }
                let target = &e.note.links[l.link].target;
                if !include_missing
                    || l.key.is_empty()
                    || !is_page_target(target, TargetForm::Parsed)
                {
                    continue;
                }
                let name = nfc(&clean_target(target, TargetForm::Parsed)).into_owned();
                let low = lower(&name);
                let id = match missing_ids.get(&low) {
                    Some(id) if !id.is_empty() => id.clone(),
                    _ => {
                        let id = if node_index.contains_key(&name) {
                            format!("missing:{name}")
                        } else {
                            name.clone()
                        };
                        missing_ids.insert(low, id.clone());
                        add_node(
                            &mut out,
                            &mut node_index,
                            GraphNode {
                                id: id.clone(),
                                title: paths::page_title(&name).to_owned(),
                                degree: 0,
                                is_tag: false,
                                is_missing: true,
                            },
                        );
                        id
                    }
                };
                add_edge(&mut out, &node_index, &mut edge_set, &e.path, &id);
            }
            for &r in &e.refs {
                if let Some(owner) = self.block_owner(&e.note.links[r].block_id) {
                    add_edge(&mut out, &node_index, &mut edge_set, &e.path, &owner);
                }
            }
            for t in &e.note.tags {
                if let Some(page) = tag_targets.by_tag.get(t) {
                    add_edge(&mut out, &node_index, &mut edge_set, &e.path, page);
                    continue;
                }
                if !include_tags {
                    continue;
                }
                let id = format!("#{t}");
                if !node_index.contains_key(&id) {
                    add_node(
                        &mut out,
                        &mut node_index,
                        GraphNode {
                            id: id.clone(),
                            title: id.clone(),
                            degree: 0,
                            is_tag: true,
                            is_missing: false,
                        },
                    );
                }
                add_edge(&mut out, &node_index, &mut edge_set, &e.path, &id);
            }
        }
        out
    }
}

/// A note and the places of a tag in it (block −1 for the page, the key's index).
type NotePlaces<'a> = (&'a Arc<Entry>, Vec<(i64, usize)>);

/// A link found by `backlinks`.
struct FoundLink<'a> {
    entry: &'a Arc<Entry>,
    link: usize,
}

/// The path-based links of the notes in `sources` (but `path` itself) that `matches` accepts.
fn collect_links<'a>(
    index: &'a VaultIndex,
    path: &str,
    sources: &'a crate::smallsets::PathCounts,
    found: &mut Vec<FoundLink<'a>>,
    matches: &dyn Fn(&brulion_markdown::Link, &PathLinkView<'_>) -> bool,
) {
    sources.for_each(|source, _| {
        if &**source == path {
            return;
        }
        let Some(src) = index.slot(source) else {
            return;
        };
        for l in &src.links {
            let link = &src.entry.note.links[l.link];
            let view = PathLinkView {
                key: &l.key,
                target: l.target.as_deref(),
            };
            if matches(link, &view) {
                found.push(FoundLink {
                    entry: &src.entry,
                    link: l.link,
                });
            }
        }
    });
}

/// A path link as a backlink matcher sees it.
struct PathLinkView<'a> {
    key: &'a str,
    target: Option<&'a str>,
}
