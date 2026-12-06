//! Page-level helpers for the page header and menu (`pagetools.h/.cpp`): what a rename will
//! touch, the properties summary (aliases, page tags, other page properties, folder breadcrumb),
//! the page's wiki link for "Copy link", title validation, the calendar's marks and exporting one
//! page (Markdown or a self-contained HTML document) to the clipboard or a file.
//!
//! With a `path` it also keeps that page's summary for the page header (folder parts, alias and
//! tag chips, the header tag, its sub-tags), without the word count, which the header does not
//! show. It is computed again only when the notebook changed in a way it shows: the page itself
//! (on the next event-loop turn, once for a burst of autosaves), the names (pages created,
//! deleted, renamed, aliases), the index being read, or a changed note that linked or tagged the
//! page or carried one of the tags the summary shows (its own, the one naming the page, that
//! tag's sub-tags) at the last summary, or does now. Typing in another page computes nothing.
//!
//! What stays with the host: the exporters (`export_page`), the clipboard and file writes, the
//! calendar's entries, navigation.

use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;
use std::sync::OnceLock;

use brulion_index::query::{QueryFilterKind, QueryNameRef, find_query_names};
use brulion_index::{IndexChanges, VaultIndex};
use brulion_markdown::{LinkKind, ParsedNote, Value, tag_syntax, tags_to_rename};
use brulion_notebook::page_link_target_in;
use brulion_qt::{eq_ignoring_case, percent_decoded};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::{utf16_cmp, utf16_len};
use brulion_util::unicode::{nfc, to_lower};

use crate::events::ModelEvent;
use crate::host::{CalendarItem, ContentHost, Route};
use crate::listcore::ListCore;
use crate::refs::SubTag;
use crate::util::{iso_date, one_line, page_tags, parse_iso_date};

/// What renaming a page rewrites.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RenameImpact {
    /// Other notes linking to the page by name or path, or carrying a tag that names it, or a
    /// ```` ```query ```` naming it.
    pub notes: usize,
    /// Those links, and the query filters `ref:` / `[[…]]` / `page:` / `path:` naming the page.
    pub links: usize,
    /// Those tags (`#old`, `#[[old]]`, `tags::` and frontmatter items), and `tag:` filters.
    pub tags: usize,
    /// The query filters among them.
    pub queries: usize,
}

/// A folder of a page's breadcrumb.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderPart {
    pub title: String,
    pub path: String,
}

/// A tag of the page itself: the key and its spelling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageTagChip {
    pub tag: String,
    pub display: String,
}

/// A page property besides the ones the header shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyRow {
    pub key: String,
    pub value: String,
}

/// The tag that names the page (docs/SYNTAX.md §3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagInfo {
    pub key: String,
    pub display: String,
    /// "#praca" / "#[[Jan Kowalski]]".
    pub text: String,
    /// Blocks and pages tagged with it.
    pub references: usize,
    /// `praca/…` under `praca`.
    pub sub_tags: Vec<SubTag>,
}

/// `summary()`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageSummary {
    pub exists: bool,
    pub title: String,
    pub folder: String,
    pub folder_parts: Vec<FolderPart>,
    pub journal_date: String,
    pub aliases: Vec<String>,
    pub tags: Vec<PageTagChip>,
    pub properties: Vec<PropertyRow>,
    pub words: usize,
    /// Pages linking here or tagging it.
    pub backlinks: usize,
    /// The tag that names this page, also for a page not written yet; `None` without an index.
    pub tag: Option<TagInfo>,
}

/// A chip of the page header: an alias or a tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    pub name: String,
    /// The tag's key; "" for an alias.
    pub key: String,
    pub editable: bool,
}

/// A row of the tag field's suggestions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagSuggestionRow {
    pub title: String,
    pub value: String,
    pub subtitle: String,
    pub icon: String,
}

/// An export format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportFormat {
    pub id: String,
    pub name: String,
    pub extension: String,
}

/// What the summary of a page reads beyond the note itself: the notes linking to it or carrying a
/// tag it shows, and those tags' keys (`tag_prefix`: the sub-tags of the tag naming the page).
#[derive(Debug, Clone, Default)]
struct Reads {
    notes: HashSet<String>,
    tags: HashSet<String>,
    tag_prefix: String,
}

fn without_md(title: &str) -> &str {
    match title.len().checked_sub(3).and_then(|i| title.get(i..)) {
        Some(tail) if eq_ignoring_case(tail, ".md") => &title[..title.len() - 3],
        _ => title,
    }
}

fn tag_key(display: &str) -> String {
    to_lower(&nfc(display))
}

/// The tag that names the page and how it is shown.
#[derive(Debug, Clone, Default)]
struct PageTag {
    key: String,
    display: String,
}

/// The tag that names the page at `path` (docs/SYNTAX.md §3): its key and how it is shown — the
/// title, or the path when the title names another page (a duplicate base name); when that tag is
/// not in use but another one naming the page is (an alias: #Janek), the most used of those. A
/// page not written yet: the tag in use that names it most exactly (#praca/raporty for
/// praca/raporty.md rather than #raporty). Nothing for an attachment: tags name notes only.
fn page_tag(idx: Option<&VaultIndex>, path: &str) -> PageTag {
    if !paths::is_markdown(path) {
        return PageTag::default();
    }
    let title = paths::page_title(path).to_string();
    let mut tag = PageTag {
        key: tag_key(&title),
        display: title,
    };
    let Some(idx) = idx else { return tag };
    if let Some(named) = idx.resolve_tag(&tag.key)
        && *named != *path
    {
        tag.display = paths::strip_markdown_extension(path).to_string();
        tag.key = tag_key(&tag.display);
    }
    let naming = idx.tags_naming(path);
    if idx.note(path).is_none() {
        // The deepest key, the longest of those (the first of equals).
        let mut exact: Option<&String> = None;
        let exactness = |k: &String| (k.matches('/').count(), utf16_len(k));
        for k in &naming {
            if exact.is_none_or(|e| exactness(k) > exactness(e)) {
                exact = Some(k);
            }
        }
        if let Some(e) = exact
            && !e.is_empty()
        {
            tag = PageTag {
                key: e.clone(),
                display: e.clone(),
            };
        }
    }
    let mut other = PageTag::default();
    for t in idx.tags().iter() {
        // most used first
        if t.tag == tag.key {
            if !t.display.is_empty() {
                tag.display = t.display.clone();
            }
            return tag;
        }
        if other.key.is_empty() && naming.contains(&t.tag) {
            other = PageTag {
                key: t.tag.clone(),
                display: if t.display.is_empty() {
                    t.tag.clone()
                } else {
                    t.display.clone()
                },
            };
        }
    }
    if other.key.is_empty() { tag } else { other }
}

fn property_text(value: &Value) -> String {
    match value {
        Value::StringList(list) => list.join(", "),
        Value::List(items) => items
            .iter()
            .map(Value::to_qstring)
            .collect::<Vec<_>>()
            .join(", "),
        other => other.to_qstring(),
    }
}

/// Whether the ```` ```query ```` filter `q` of the note `source` names the page `path` — the
/// filters `VaultIndex::plan_relocation` rewrites on a rename: its tags `keys` (`tag:`, `#tag`)
/// and the page itself (`ref:`, `[[…]]`, `page:`, `path:`).
fn query_names_page(
    idx: &VaultIndex,
    q: &QueryNameRef,
    source: &str,
    path: &str,
    keys: &[String],
) -> bool {
    let value = q.value.trim();
    match q.kind {
        QueryFilterKind::Tag => keys.contains(&tag_key(value)),
        QueryFilterKind::Ref | QueryFilterKind::Page => {
            let cut = value.find(['#', '|']).unwrap_or(value.len());
            let target = value[..cut].trim();
            !target.is_empty()
                && !target.contains('*')
                && idx.resolve_link(target, source).as_deref() == Some(path)
        }
        QueryFilterKind::Path => {
            eq_ignoring_case(value, paths::strip_markdown_extension(path))
                || eq_ignoring_case(value, path)
        }
        _ => false,
    }
}

/// Pages linking to `path` or carrying a tag that names it, and the tag references to it.
struct References {
    pages: usize,
    tagged: usize,
}

fn page_references(
    idx: &VaultIndex,
    path: &str,
    linking_out: Option<&mut HashSet<String>>,
) -> References {
    let mut linking: HashSet<String> = HashSet::new();
    for b in idx.backlinks(path) {
        linking.insert(b.path.to_string());
    }
    let tagged = idx.tag_references(path);
    for r in &tagged {
        linking.insert(r.path.to_string());
    }
    let refs = References {
        pages: linking.len(),
        tagged: tagged.len(),
    };
    if let Some(out) = linking_out {
        out.extend(linking);
    }
    refs
}

/// summary()'s journal date, aliases, tags, properties and (`words`) words of the indexed note.
/// The page's own tags go to `tags_out`, the notes carrying them (whose spelling may be shown) to
/// `notes_out`.
fn note_summary(
    out: &mut PageSummary,
    note: &ParsedNote,
    idx: &VaultIndex,
    notes_out: Option<&mut HashSet<String>>,
    tags_out: Option<&mut HashSet<String>>,
    words: bool,
) {
    if let Some(d) = note.journal_date {
        out.journal_date = iso_date(d);
    }
    out.aliases = note.aliases.clone();

    let own = page_tags(note);
    if let Some(t) = tags_out {
        t.extend(own.iter().cloned());
    }
    // How the page's own tags are spelled (not a table of the notebook's every tag).
    let mut display: BTreeMap<String, String> = BTreeMap::new();
    let mut notes_read: Vec<String> = Vec::new();
    for t in idx.tags().iter() {
        if !own.contains(&t.tag) {
            continue;
        }
        display.insert(
            t.tag.clone(),
            if t.display.is_empty() {
                t.tag.clone()
            } else {
                t.display.clone()
            },
        );
        notes_read.extend(t.paths.iter().map(|p| p.to_string()));
    }
    if let Some(n) = notes_out {
        n.extend(notes_read);
    }
    out.tags = own
        .iter()
        .map(|t| PageTagChip {
            tag: t.clone(),
            display: display.get(t).cloned().unwrap_or_else(|| t.clone()),
        })
        .collect();

    const SHOWN: [&str; 9] = [
        "tags",
        "tag",
        "aliases",
        "alias",
        "title",
        "id",
        "collapsed",
        "public",
        "filters",
    ];
    let mut keys: Vec<&String> = note
        .properties
        .keys()
        .chain(note.frontmatter.keys())
        .collect();
    keys.sort_by(|a, b| utf16_cmp(a, b));
    keys.dedup();
    out.properties = Vec::new();
    for k in keys {
        if SHOWN.contains(&to_lower(k).as_str()) {
            continue;
        }
        let v = note
            .properties
            .get(k)
            .or_else(|| note.frontmatter.get(k))
            .cloned()
            .unwrap_or_default();
        let text = property_text(&v).trim().to_string();
        if !text.is_empty() {
            out.properties.push(PropertyRow {
                key: k.clone(),
                value: one_line(&text, 80),
            });
        }
    }

    if !words {
        return;
    }
    static WORD: OnceLock<regex::Regex> = OnceLock::new();
    let re = WORD.get_or_init(|| regex::Regex::new(r"[\p{L}\p{N}]+").expect("a fixed pattern"));
    out.words = note
        .blocks
        .iter()
        .map(|b| re.find_iter(b.text.as_str()).count())
        .sum();
}

/// `summary()`'s `tag` of `path`; `reads` (when given) gets the tags it shows and their notes.
fn tag_info(
    idx: &VaultIndex,
    path: &str,
    references: usize,
    mut reads: Option<&mut Reads>,
) -> TagInfo {
    let tag = page_tag(Some(idx), path);
    let mut sub_tags: Vec<SubTag> = Vec::new();
    let prefix = format!("{}/", tag.key);
    if !tag.key.is_empty() {
        // The tags that may name the page (page_tag() picks among them by their use).
        let mut naming = idx.tags_naming(path);
        naming.push(tag.key.clone());
        if let Some(r) = reads.as_deref_mut() {
            r.tags.extend(naming.iter().cloned());
            r.tag_prefix = prefix.clone();
        }
        for t in idx.tags().iter() {
            let sub = t.tag.starts_with(&prefix);
            if sub {
                sub_tags.push(SubTag {
                    tag: t.tag.clone(),
                    display: if t.display.is_empty() {
                        t.tag.clone()
                    } else {
                        t.display.clone()
                    },
                    count: t.count,
                });
            }
            if let Some(r) = reads.as_deref_mut()
                && (sub || naming.contains(&t.tag))
            {
                r.notes.extend(t.paths.iter().map(|p| p.to_string()));
            }
        }
    }
    TagInfo {
        text: if tag.key.is_empty() {
            String::new()
        } else {
            tag_syntax(&tag.display)
        },
        key: tag.key,
        display: tag.display,
        references,
        sub_tags,
    }
}

/// What the index's changes since the last summary mean for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Affected {
    No,
    PageOnly,
    Yes,
}

/// The page tools: the header's summary of one page and the page-level commands.
#[derive(Debug)]
pub struct PageTools {
    host: Option<Rc<dyn ContentHost>>,
    core: ListCore,
    path: String,
    summary: PageSummary,
    /// What the last summary read, and of which state of which index.
    reads: Reads,
    index_serial: u64,
    index_version: i64,
    refresh_posted: bool,
    summaries_computed: usize,
}

impl Default for PageTools {
    fn default() -> Self {
        PageTools::new()
    }
}

impl PageTools {
    pub fn new() -> Self {
        PageTools {
            host: None,
            core: ListCore::default(),
            path: String::new(),
            summary: PageSummary::default(),
            reads: Reads::default(),
            index_serial: 0,
            index_version: -1,
            refresh_posted: false,
            summaries_computed: 0,
        }
    }

    /// Every signal since the last call (`workspaceChanged`, `pathChanged`, `summaryChanged`).
    pub fn take_events(&mut self) -> Vec<ModelEvent> {
        self.core.take_events()
    }

    pub fn events(&self) -> &[ModelEvent] {
        self.core.events()
    }

    pub fn set_host(&mut self, host: Option<Rc<dyn ContentHost>>) {
        self.host = host;
        self.core.signal("workspaceChanged");
        self.refresh_summary();
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// The page whose summary the properties below hold ("" none: they are empty).
    pub fn set_path(&mut self, path: &str) {
        if self.path == path {
            return;
        }
        self.path = path.to_string();
        self.core.signal("pathChanged");
        self.refresh_summary();
    }

    /// How many times the summary was computed for a path (tests: what an edit elsewhere costs).
    pub fn summaries_computed(&self) -> usize {
        self.summaries_computed
    }

    /// The summary the header holds (empty for no path).
    pub fn header_summary(&self) -> &PageSummary {
        &self.summary
    }

    /// The folders of the page, outermost first.
    pub fn folder_parts(&self) -> &[FolderPart] {
        &self.summary.folder_parts
    }

    /// The page's aliases from the index as chips.
    pub fn alias_chips(&self) -> Vec<Chip> {
        self.summary
            .aliases
            .iter()
            .map(|a| Chip {
                name: a.clone(),
                key: String::new(),
                editable: false,
            })
            .collect()
    }

    /// The page's own tags from the index as chips.
    pub fn tag_chips(&self) -> Vec<Chip> {
        self.summary
            .tags
            .iter()
            .map(|t| Chip {
                name: t.display.clone(),
                key: t.tag.clone(),
                editable: false,
            })
            .collect()
    }

    /// The tag that names the page; `None` when there is none.
    pub fn header_tag(&self) -> Option<&TagInfo> {
        self.summary.tag.as_ref()
    }

    /// That tag's sub-tags.
    pub fn sub_tags(&self) -> &[SubTag] {
        self.summary
            .tag
            .as_ref()
            .map_or(&[][..], |t| t.sub_tags.as_slice())
    }

    // ---- following the notebook -----------------------------------------------------------------

    /// The index is being read (`indexingChanged`): the summary again.
    pub fn on_indexing_changed(&mut self) {
        self.refresh_summary();
    }

    /// `revisionChanged` / `namesRevisionChanged`: the notebook changed — the summary computed
    /// again when it changed what the summary shows, at once, but for an edit of the page alone
    /// (every autosave while it is typed in), which waits for the next event-loop turn.
    pub fn notebook_changed(&mut self) {
        if self.path.is_empty() {
            return; // (the summary is empty already)
        }
        let host = self.host.clone();
        let verdict = {
            let idx = host.as_ref().and_then(|h| h.index());
            match idx.as_deref() {
                None => None,
                Some(idx) if idx.serial() != self.index_serial => None,
                Some(idx) if idx.version() == self.index_version => {
                    return; // (names after the revision: seen already)
                }
                Some(idx) => {
                    let changes = idx.changes_since(self.index_version);
                    if !changes.complete || changes.names {
                        None
                    } else {
                        Some((self.summary_affected(idx, &changes), idx.version()))
                    }
                }
            }
        };
        match verdict {
            None => self.refresh_summary(), // another notebook, or none, or names changed
            Some((Affected::No, version)) => self.index_version = version,
            Some((Affected::PageOnly, _)) => self.refresh_later(),
            Some((Affected::Yes, _)) => self.refresh_summary(),
        }
    }

    fn refresh_later(&mut self) {
        self.refresh_posted = true;
    }

    /// The next turn is pending (an edit of the page alone waits for it).
    pub fn refresh_pending(&self) -> bool {
        self.refresh_posted
    }

    /// The next event-loop turn: the posted refresh runs.
    pub fn run_posted(&mut self) {
        if !self.refresh_posted {
            return;
        }
        self.refresh_posted = false;
        let host = self.host.clone();
        let idx = host.as_ref().and_then(|h| h.index());
        // (Computed meanwhile for another change: nothing left.)
        if !self.path.is_empty()
            && idx.as_deref().is_some_and(|i| {
                i.serial() == self.index_serial && i.version() == self.index_version
            })
        {
            return;
        }
        drop(idx);
        self.refresh_summary();
    }

    fn refresh_summary(&mut self) {
        let mut reads = Reads::default();
        let summary = if self.path.is_empty() {
            PageSummary::default()
        } else {
            self.summary_of(&self.path.clone(), Some(&mut reads))
        };
        if !self.path.is_empty() {
            self.summaries_computed += 1;
        }
        self.reads = reads;
        let host = self.host.clone();
        let idx = host.as_ref().and_then(|h| h.index());
        self.index_serial = idx.as_deref().map_or(0, |i| i.serial());
        self.index_version = idx.as_deref().map_or(-1, |i| i.version());
        drop(idx);
        if summary == self.summary {
            return;
        }
        self.summary = summary;
        self.core.signal("summaryChanged");
    }

    fn summary_affected(&self, index: &VaultIndex, changes: &IndexChanges) -> Affected {
        let path = paths::normalize(&self.path);
        // A page not written yet: what names it is unresolved links and tags, cheap to read again.
        if index.note(&path).is_none() {
            return Affected::Yes;
        }
        let mut page = false;
        for changed in &changes.notes {
            if **changed == *path {
                page = true;
                continue;
            }
            // A note it read: a referrer (it may have stopped linking), a carrier of a tag shown
            // (its count, its spelling).
            if self.reads.notes.contains(&**changed) {
                return Affected::Yes;
            }
            let Some(note) = index.note(changed) else {
                continue; // removed: it read nothing of it (else it were above)
            };
            // A note that carries such a tag now, or links here now.
            for tag in &note.tags {
                if self.reads.tags.contains(tag)
                    || (!self.reads.tag_prefix.is_empty()
                        && tag.starts_with(&self.reads.tag_prefix))
                {
                    return Affected::Yes;
                }
                // A spelling the notebook did not use before (`#projekty/dom`, an alias as a tag).
                if index.resolve_tag(tag).as_deref() == Some(path.as_str()) {
                    return Affected::Yes;
                }
            }
            if index
                .outgoing_links(changed)
                .iter()
                .any(|l| l.target.as_deref() == Some(path.as_str()))
            {
                return Affected::Yes;
            }
        }
        if page {
            Affected::PageOnly
        } else {
            Affected::No
        }
    }

    // ---- commands -------------------------------------------------------------------------------

    /// What renaming `raw_path` rewrites.
    pub fn rename_impact(&self, raw_path: &str) -> RenameImpact {
        let mut links = 0usize;
        let mut tags = 0usize;
        let mut queries = 0usize;
        let mut notes: HashSet<String> = HashSet::new();
        let Some(host) = self.host.clone() else {
            return RenameImpact::default();
        };
        let path = paths::normalize(raw_path);
        host.finish_indexing(); // every linking file must be known
        if let Some(idx) = host.index() {
            for source in idx.links_to(&path) {
                if *source == *path {
                    continue;
                }
                let here = idx
                    .outgoing_links(&source)
                    .iter()
                    .filter(|l| {
                        l.target.as_deref() == Some(path.as_str())
                            && l.link.kind != LinkKind::BlockRef
                            && l.link.kind != LinkKind::BlockEmbed
                    })
                    .count();
                if here > 0 {
                    notes.insert(source.to_string());
                    links += here;
                }
            }
            // The tags that name the page (docs/SYNTAX.md §3) are renamed with it, as the
            // workspace's rename does: only those (not another page's of the same name).
            let title = paths::page_title(&path).to_string();
            let keys = idx.tags_naming(&path);
            let naming = |key: &str| keys.iter().any(|k| k == key);
            // any other name: what changes is the same
            let placeholder = format!("{title} (2)");
            for source in idx.tags_to(&path) {
                if *source == *path {
                    continue;
                }
                let content = idx.content(&source).unwrap_or_default();
                let here =
                    tags_to_rename(&content, &title, &placeholder, &path, "", Some(&naming)).len();
                if here > 0 {
                    notes.insert(source.to_string());
                    tags += here;
                }
            }
            // The ```query filters that name the page follow it too (`plan_relocation`).
            for source in idx.notes_with_queries().iter() {
                let content = idx.content(source).unwrap_or_default();
                let mut here = 0usize;
                for q in find_query_names(&content, None) {
                    if !query_names_page(&idx, &q, source, &path, &keys) {
                        continue;
                    }
                    here += 1;
                    if q.kind == QueryFilterKind::Tag {
                        tags += 1;
                    } else {
                        links += 1;
                    }
                }
                if here > 0 {
                    notes.insert(source.to_string());
                    queries += here;
                }
            }
        }
        RenameImpact {
            notes: notes.len(),
            links,
            tags,
            queries,
        }
    }

    /// The tag that names the page ("#praca", "#[[Jan Kowalski]]", "#Projekty/Dom" for a
    /// duplicate base name); "" when no tag can name it (an attachment).
    pub fn tag_for(&self, raw_path: &str) -> String {
        let host = self.host.clone();
        let idx = host.as_ref().and_then(|h| h.index());
        let tag = page_tag(idx.as_deref(), &paths::normalize(raw_path));
        if tag.key.is_empty() {
            String::new()
        } else {
            tag_syntax(&tag.display)
        }
    }

    /// "" when `raw_title` is a good new title for `raw_path`, else a translated reason (empty,
    /// invalid characters, a page with that title exists in the folder).
    pub fn validate_title(&self, raw_path: &str, raw_title: &str) -> String {
        let title = without_md(raw_title).trim();
        if title.is_empty() {
            return tr!("brulion::content::PageTools", "Enter a title.");
        }
        let name = paths::sanitize_file_name(title);
        if name.trim().is_empty() {
            return tr!(
                "brulion::content::PageTools",
                "The title has no characters a file name can use."
            );
        }
        let Some(host) = self.host.clone() else {
            return String::new();
        };
        let path = paths::normalize(raw_path);
        let folder = paths::dirname(&path).to_string();
        let target = if folder.is_empty() {
            format!("{name}.md")
        } else {
            paths::join(&folder, &format!("{name}.md"))
        };
        if !eq_ignoring_case(&target, &path) && host.exists(&target) {
            return tr!(
                "brulion::content::PageTools",
                "A page named “%1” already exists in this folder.",
                name
            );
        }
        // Names differing only in case ("Dom" next to "dom") are one file on Android's shared
        // storage and in other case-insensitive folders a synced vault may land in; links do not
        // tell them apart either.
        if let Some(idx) = host.index() {
            for other in idx.paths().iter() {
                if !eq_ignoring_case(other, &path) && eq_ignoring_case(other, &target) {
                    return tr!(
                        "brulion::content::PageTools",
                        "A page named “%1” already exists in this folder.",
                        paths::page_title(other)
                    );
                }
            }
        }
        String::new()
    }

    /// A page's summary (see [`PageSummary`]).
    pub fn summary(&self, raw_path: &str) -> PageSummary {
        self.summary_of(raw_path, None)
    }

    fn summary_of(&self, raw_path: &str, mut reads: Option<&mut Reads>) -> PageSummary {
        let path = paths::normalize(raw_path);
        let folder = paths::dirname(&path).to_string();
        let mut out = PageSummary {
            exists: false,
            title: paths::page_title(&path).to_string(),
            folder: folder.clone(),
            ..PageSummary::default()
        };
        if !folder.is_empty() {
            let segments: Vec<&str> = folder.split('/').collect();
            for (i, s) in segments.iter().enumerate() {
                out.folder_parts.push(FolderPart {
                    title: (*s).to_string(),
                    path: segments[..=i].join("/"),
                });
            }
        }
        let Some(host) = self.host.clone() else {
            return out;
        };
        out.exists = host.exists(&path);
        let Some(idx) = host.index() else {
            return out;
        };
        let note = idx.note(&path);
        // The header's summary (`reads`) shows no word count: a regex over every block of the
        // page, again after each of its autosaves.
        if let Some(note) = note {
            let words = reads.is_none();
            let (notes, tags) = match reads.as_deref_mut() {
                Some(r) => (Some(&mut r.notes), Some(&mut r.tags)),
                None => (None, None),
            };
            note_summary(&mut out, note, &idx, notes, tags, words);
        }
        // Pages linking here or carrying a tag that names this page — also for a page not
        // written yet (a link's or a tag's): what already names it.
        if note.is_some() || !path.is_empty() {
            let refs = page_references(&idx, &path, reads.as_deref_mut().map(|r| &mut r.notes));
            out.backlinks = refs.pages;
            out.tag = Some(tag_info(&idx, &path, refs.tagged, reads));
        }
        out
    }

    /// The page menu's and the folder tree's "Copy link": `[[Dom]]`, `[[Projekty/Dom]]` when the
    /// title alone names another page (the shortest path that tells them apart), a daily note by
    /// its file name; an attachment by the shortest name that reaches it (`[[plan.png]]`).
    pub fn wiki_link(&self, raw_path: &str) -> String {
        let path = paths::normalize(raw_path);
        let host = self.host.clone();
        let idx = host.as_ref().and_then(|h| h.index());
        // A note: the page part of every copied link (the editor's and the command line's too);
        // an attachment: the shortest name that reaches it.
        if paths::is_markdown(&path) {
            let config = idx
                .as_deref()
                .map(|i| i.config().clone())
                .unwrap_or_default();
            return format!(
                "[[{}]]",
                page_link_target_in(&path, &config, idx.as_deref())
            );
        }
        let target = idx.as_deref().and_then(|i| i.link_target(&path, ""));
        format!(
            "[[{}]]",
            target.unwrap_or_else(|| paths::basename(&path).to_string())
        )
    }

    /// Follows a link of rendered note text (`page:`, `tag:`, `block:`, `ext:`, `part:`) found in
    /// the note `from_path` — like the editor does: links resolve from that note, a link to a
    /// missing page opens it ready to be written. False for links it does not handle
    /// (`task:toggle`, `reminder:…`), which the caller acts on.
    pub fn open_link(&self, url: &str, from_path: &str, new_pane: bool) -> bool {
        let Some(colon) = url.find(':').filter(|c| *c > 0) else {
            return false;
        };
        let Some(host) = self.host.clone() else {
            return false;
        };
        let scheme = &url[..colon];
        let rest = &url[colon + 1..];
        match scheme {
            "ext" => {
                host.open_url(rest);
                return true;
            }
            "tag" => {
                host.navigate(
                    &Route {
                        view: "tag".into(),
                        tag: percent_decoded(rest),
                        ..Route::default()
                    },
                    new_pane,
                );
                return true;
            }
            "block" => {
                host.navigate(
                    &Route {
                        view: "page".into(),
                        block_id: rest.to_string(),
                        ..Route::default()
                    },
                    new_pane,
                );
                return true;
            }
            "part" => {
                // A path part of a link (the workspace opens the page, the folder or a new page).
                return match host.link_part_route(url, &paths::normalize(from_path)) {
                    Some(route) => {
                        host.navigate(&route, new_pane);
                        true
                    }
                    None => false,
                };
            }
            "page" => {}
            _ => return false,
        }
        let mut target = rest.to_string();
        let mut fragment = String::new();
        if let Some(hash) = rest.find('#') {
            target = rest[..hash].to_string();
            fragment = percent_decoded(&rest[hash + 1..]);
        }
        let target = percent_decoded(&target);
        let mut route = Route {
            view: "page".into(),
            ..Route::default()
        };
        if target.is_empty() {
            route.path = paths::normalize(from_path);
        } else {
            let resolved = host.resolve_link(&target, &paths::normalize(from_path));
            if !resolved.is_empty() {
                route.path = resolved;
            }
            route.target = target;
        }
        if let Some(id) = fragment.strip_prefix('^') {
            route.block_id = id.to_string();
        } else if !fragment.is_empty() {
            route.heading = fragment;
        }
        host.navigate(&route, new_pane);
        true
    }

    /// The daily note of "YYYY-MM-DD": the existing one (any file name the journal folder
    /// accepts, e.g. Logseq's "2026_10_14.md"; the configured name preferred), else the path it
    /// will get. Never creates a file. "" for an invalid date.
    pub fn journal_path_for(&self, date: &str) -> String {
        let (Some(d), Some(host)) = (parse_iso_date(date), self.host.clone()) else {
            return String::new();
        };
        let preferred = host.journal_path(date);
        if host.exists(&preferred) {
            return preferred;
        }
        if let Some(idx) = host.index()
            && let Some(j) = idx.journals().iter().find(|j| j.date == d)
        {
            return j.path.to_string();
        }
        preferred
    }

    /// Puts plain text on the clipboard.
    pub fn copy_text(&self, text: &str) -> bool {
        self.host.as_ref().is_some_and(|h| h.copy_text(text))
    }

    /// The side panel's calendar marks for the days `from` … `to`: "journal" for a day with a
    /// journal, then the kinds of its other calendar entries in their order, each once, at most
    /// three kinds a day: "overdue" (a due task before `today` that is not done), "alarm" /
    /// "reminder", else the entry's kind.
    pub fn calendar_marks(
        &self,
        from: &str,
        to: &str,
        today: &str,
    ) -> BTreeMap<String, Vec<String>> {
        let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let Some(host) = self.host.clone() else {
            return out;
        };
        for day in host.journal_dates(from, to) {
            out.insert(day, vec!["journal".to_string()]);
        }
        for item in host.calendar_items(from, to) {
            if item.kind == "journal" {
                continue;
            }
            let mark = if item.kind == "due" && item.date.as_str() < today && item.status != "done"
            {
                "overdue".to_string()
            } else if item.kind == "reminder" {
                String::from(if item.alarm { "alarm" } else { "reminder" })
            } else {
                item.kind.clone()
            };
            let list = out.entry(item.date.clone()).or_default();
            if !list.contains(&mark) && list.len() < 3 {
                list.push(mark);
            }
        }
        out
    }

    /// The calendar entries of the day `date` but its journal.
    pub fn calendar_entries(&self, date: &str) -> Vec<CalendarItem> {
        let Some(host) = self.host.clone() else {
            return Vec::new();
        };
        host.calendar_items(date, date)
            .into_iter()
            .filter(|i| i.kind != "journal")
            .collect()
    }

    /// The page header's tag field (rows `{ value, count }` of the property values) as suggestion
    /// rows: `#value`, the count ("" for 0).
    pub fn tag_suggestions(&self, values: &[(String, i64)]) -> Vec<TagSuggestionRow> {
        values
            .iter()
            .map(|(value, count)| TagSuggestionRow {
                title: format!("#{value}"),
                value: value.clone(),
                subtitle: if *count > 0 {
                    count.to_string()
                } else {
                    String::new()
                },
                icon: String::new(),
            })
            .collect()
    }

    pub fn export_formats(&self) -> Vec<ExportFormat> {
        vec![
            ExportFormat {
                id: "markdown".into(),
                name: tr!("brulion::content::PageTools", "Markdown"),
                extension: ".md".into(),
            },
            ExportFormat {
                id: "html".into(),
                name: tr!("brulion::content::PageTools", "HTML document"),
                extension: ".html".into(),
            },
        ]
    }

    /// The suggested file name ("Dom.md", "Dom.html").
    pub fn export_file_name(&self, path: &str, format: &str) -> String {
        let base = paths::sanitize_file_name(paths::page_title(path));
        format!("{base}{}", if format == "html" { ".html" } else { ".md" })
    }

    /// The exported page as text ("" when the page cannot be read).
    pub fn export_text(&self, path: &str, format: &str) -> String {
        brulion_qt::from_utf8(&self.export_data(path, format))
    }

    fn export_data(&self, path: &str, format: &str) -> Vec<u8> {
        let Some(host) = self.host.clone() else {
            return Vec::new();
        };
        host.export_page(&paths::normalize(path), format)
    }

    /// Copies the export to the clipboard (HTML also as rich text, with the Markdown as plain
    /// text).
    pub fn copy_export(&self, path: &str, format: &str) -> bool {
        let Some(host) = self.host.clone() else {
            return false;
        };
        let data = self.export_data(path, format);
        if data.is_empty() && !host.exists(path) {
            return false;
        }
        if format == "html" {
            host.copy_html(&brulion_qt::from_utf8(&data), &host.read_file(path))
        } else {
            host.copy_text(&brulion_qt::from_utf8(&data))
        }
    }

    /// Writes the export to a file chosen in a file dialog.
    pub fn save_export(&self, path: &str, format: &str, target: &str) -> bool {
        let Some(host) = self.host.clone() else {
            return false;
        };
        if target.is_empty() {
            return false;
        }
        let data = self.export_data(path, format);
        if data.is_empty() && !host.exists(path) {
            return false;
        }
        host.save_file(target, &data)
    }
}
