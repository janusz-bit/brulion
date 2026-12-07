//! Sub-conversations and side chats: who started whom, cached (`src/app/shell/chatlineage.{h,cpp}`).
//!
//! Reads `parent:` and `side:` links from conversation frontmatter in the notebook's `AI/`
//! folder, caches them lazily, and invalidates on vault file changes.
//!
//! Pure single-threaded controller over [`NotebookHost`].

use std::collections::{BTreeMap, HashMap, HashSet};

use brulion_chat::{Conversation, parse as parse_chat};
use brulion_markdown::parse_frontmatter;
use brulion_util::paths::{normalize, strip_markdown_extension};
use brulion_util::unicode::to_lower;

use crate::host::NotebookHost;

/// Deepest delegation chain (root -> child -> grandchild -> great-grandchild).
pub const MAX_DEPTH: usize = 3;
/// Most sub-conversations of one parent running at once.
pub const MAX_RUNNING_CHILDREN: usize = 4;

/// A child (sub-conversation) row for UI lists.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChildRow {
    /// Vault path of the child conversation.
    pub path: String,
    /// Display title (without date prefix).
    pub name: String,
    /// Partner id (`""`, `"acp:..."`, etc.).
    pub partner: String,
    /// Human-readable partner label.
    pub partner_name: String,
    /// Live state (`"running"`, `"queued"`, `"asking"`, `"failed"`, `"idle"`).
    pub state: String,
    /// Number of messages on the page.
    pub messages: usize,
    /// Whether this child wakes its parent when its turn ends.
    pub wakes_parent: bool,
}

/// A side-chat (`/btw`) row for UI lists.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SideChatRow {
    /// Vault path of the side chat.
    pub path: String,
    /// Display title (without date prefix).
    pub name: String,
    /// Live state (`"running"`, `"queued"`, `"asking"`, `"failed"`, `"idle"`).
    pub state: String,
    /// Number of messages on the page.
    pub messages: usize,
}

/// Frontmatter links parsed from a single conversation page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageLinks {
    /// Target of `parent:` (`""` if none).
    pub parent: String,
    /// Target of `side:` (`""` if none).
    pub side: String,
}

/// Extracts a wikilink target (`[[AI/Foo]]`, `"[[AI/Foo|alias]]"`, or plain `"AI/Foo"`) from a
/// frontmatter value string.
fn extract_link_target(raw: &str) -> String {
    let mut s = raw.trim();
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s = s[1..s.len() - 1].trim();
    }
    if let Some(open) = s.find("[[")
        && let Some(rel_close) = s[open + 2..].find("]]")
    {
        s = &s[open + 2..open + 2 + rel_close];
    }
    if let Some(pipe) = s.find('|') {
        s = &s[..pipe];
    }
    if let Some(hash) = s.find('#') {
        s = &s[..hash];
    }
    s.trim().to_owned()
}

/// Reads `parent:` and `side:` targets directly from raw Markdown content.
pub fn written_links(content: &str) -> PageLinks {
    let mut links = PageLinks::default();
    let Some(fm) = parse_frontmatter(content) else {
        return links;
    };
    for (k, v) in &fm.data {
        let lower = to_lower(k);
        if lower == "parent" && links.parent.is_empty() {
            links.parent = extract_link_target(&v.to_qstring());
        } else if lower == "side" && links.side.is_empty() {
            links.side = extract_link_target(&v.to_qstring());
        }
    }
    links
}

/// Reads the `parent:` target from raw Markdown content (`""` if none).
pub fn written_parent(content: &str) -> String {
    written_links(content).parent
}

/// Reads the `side:` target from raw Markdown content (`""` if none).
pub fn written_side(content: &str) -> String {
    written_links(content).side
}

/// Whether `path` lives inside the notebook's `AI/` conversation folder and ends with `.md`.
pub fn is_conversation_path(path: &str) -> bool {
    let norm = normalize(path);
    brulion_chat::in_folder(&norm) && brulion_qt::ends_with_ignoring_case(&norm, ".md")
}

/// Resolves a link target (e.g. `"AI/2026-11-15 Plan"` or `"AI/2026-11-15 Plan.md"`) to an
/// existing vault conversation path, matching case-insensitively.
pub fn resolve_conversation_target(target: &str, host: &dyn NotebookHost) -> String {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let norm = normalize(trimmed);
    let with_md = if brulion_qt::ends_with_ignoring_case(&norm, ".md") {
        norm.clone()
    } else {
        format!("{norm}.md")
    };
    if is_conversation_path(&with_md) && host.exists(&with_md) {
        return with_md;
    }
    // Case-insensitive lookup among existing AI/ files, plus bare title lookup in AI/.
    let target_stem_lower = to_lower(strip_markdown_extension(&with_md));
    let bare_lower = if !norm.contains('/') {
        Some(to_lower(&format!(
            "{}/{}",
            brulion_chat::folder(),
            strip_markdown_extension(&norm)
        )))
    } else {
        None
    };
    for file in host.files() {
        if !is_conversation_path(&file) {
            continue;
        }
        let stem_lower = to_lower(strip_markdown_extension(&file));
        if stem_lower == target_stem_lower || bare_lower.as_deref().is_some_and(|b| b == stem_lower)
        {
            return file;
        }
    }
    String::new()
}

/// Cached parent/child and side-chat lineage for conversations in the notebook.
#[derive(Debug, Default)]
pub struct ChatLineage {
    built: bool,
    /// lower(child_path) -> canonical parent_path
    parents: HashMap<String, String>,
    /// lower(parent_path) -> sorted child_paths
    children: HashMap<String, Vec<String>>,
    /// lower(side_path) -> canonical host_path
    sides_of_host: HashMap<String, String>,
    /// lower(host_path) -> sorted side_paths
    sides: HashMap<String, Vec<String>>,
    /// Cached canonical paths by lower key.
    canonical: HashMap<String, String>,
    /// Monotonic revision bumped whenever the cache invalidates or changes.
    revision: u64,
}

impl ChatLineage {
    /// Creates an empty lineage cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Current revision (bumped on every invalidation).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Drops the cache so the next query rebuilds from `host`.
    pub fn invalidate(&mut self) {
        self.built = false;
        self.parents.clear();
        self.children.clear();
        self.sides_of_host.clear();
        self.sides.clear();
        self.canonical.clear();
        self.revision = self.revision.wrapping_add(1);
    }

    /// Invalidates the cache if any path in `paths` is a conversation page (or `paths` is empty).
    pub fn on_files_changed(&mut self, paths: &[String]) {
        if paths.is_empty() || paths.iter().any(|p| is_conversation_path(p)) {
            self.invalidate();
        }
    }

    fn ensure_built(&mut self, host: &dyn NotebookHost) {
        if self.built {
            return;
        }
        self.built = true;
        self.parents.clear();
        self.children.clear();
        self.sides_of_host.clear();
        self.sides.clear();
        self.canonical.clear();

        // First collect all conversation pages and build a fast case-insensitive lookup map.
        let mut pages: Vec<String> = host
            .files()
            .into_iter()
            .filter(|f| is_conversation_path(f))
            .collect();
        pages.sort();

        let mut by_stem: BTreeMap<String, String> = BTreeMap::new();
        for path in &pages {
            let lower_path = to_lower(path);
            self.canonical.insert(lower_path, path.clone());
            let stem = to_lower(strip_markdown_extension(path));
            by_stem.entry(stem).or_insert_with(|| path.clone());
        }

        let resolve = |target: &str| -> String {
            let trimmed = target.trim();
            if trimmed.is_empty() {
                return String::new();
            }
            let norm = normalize(trimmed);
            let stem = to_lower(strip_markdown_extension(&norm));
            if let Some(found) = by_stem.get(&stem) {
                return found.clone();
            }
            if !norm.contains('/') {
                let in_ai = to_lower(&format!(
                    "{}/{}",
                    brulion_chat::folder(),
                    strip_markdown_extension(&norm)
                ));
                if let Some(found) = by_stem.get(&in_ai) {
                    return found.clone();
                }
            }
            String::new()
        };

        for path in &pages {
            let Some(content) = host.read(path) else {
                continue;
            };
            let links = written_links(&content);
            let path_key = to_lower(path);

            if !links.parent.is_empty() {
                let parent = resolve(&links.parent);
                if !parent.is_empty() && to_lower(&parent) != path_key {
                    let parent_key = to_lower(&parent);
                    self.parents.insert(path_key.clone(), parent);
                    self.children
                        .entry(parent_key)
                        .or_default()
                        .push(path.clone());
                }
            }
            if !links.side.is_empty() {
                let side_host = resolve(&links.side);
                if !side_host.is_empty() && to_lower(&side_host) != path_key {
                    let host_key = to_lower(&side_host);
                    self.sides_of_host.insert(path_key, side_host);
                    self.sides.entry(host_key).or_default().push(path.clone());
                }
            }
        }
    }

    /// Resolves `path`'s parent conversation path (`""` if root or missing).
    pub fn parent_of(&mut self, path: &str, host: &dyn NotebookHost) -> String {
        if path.is_empty() {
            return String::new();
        }
        self.ensure_built(host);
        self.parents
            .get(&to_lower(path))
            .cloned()
            .unwrap_or_default()
    }

    /// Resolves a raw `parent:` target directly against `host`.
    pub fn resolve_parent(&self, target: &str, host: &dyn NotebookHost) -> String {
        resolve_conversation_target(target, host)
    }

    /// Lists direct sub-conversations of `path` (sorted by path).
    pub fn children_of(&mut self, path: &str, host: &dyn NotebookHost) -> Vec<String> {
        if path.is_empty() {
            return Vec::new();
        }
        self.ensure_built(host);
        self.children
            .get(&to_lower(path))
            .cloned()
            .unwrap_or_default()
    }

    /// Depth of `path` in the delegation tree: `0` for a root conversation, `1` for a child,
    /// up to `MAX_DEPTH + 1` (breaks cycles safely).
    pub fn depth(&mut self, path: &str, host: &dyn NotebookHost) -> usize {
        if path.is_empty() {
            return 0;
        }
        self.ensure_built(host);
        let mut seen = HashSet::new();
        let mut cur = to_lower(path);
        let mut depth = 0usize;
        while seen.insert(cur.clone()) {
            let Some(parent) = self.parents.get(&cur) else {
                break;
            };
            depth += 1;
            if depth > MAX_DEPTH + 1 {
                break;
            }
            cur = to_lower(parent);
        }
        depth
    }

    /// True if `candidate` is a descendant of `ancestor` (child, grandchild, …; not equal).
    pub fn is_descendant(
        &mut self,
        candidate: &str,
        ancestor: &str,
        host: &dyn NotebookHost,
    ) -> bool {
        if candidate.is_empty() || ancestor.is_empty() {
            return false;
        }
        let target = to_lower(ancestor);
        let mut cur = to_lower(candidate);
        if cur == target {
            return false;
        }
        self.ensure_built(host);
        let mut seen = HashSet::new();
        while seen.insert(cur.clone()) {
            let Some(parent) = self.parents.get(&cur) else {
                return false;
            };
            let parent_key = to_lower(parent);
            if parent_key == target {
                return true;
            }
            cur = parent_key;
        }
        false
    }

    /// Counts how many direct children of `parent` are currently running according to `is_running`.
    pub fn running_children(
        &mut self,
        parent: &str,
        host: &dyn NotebookHost,
        mut is_running: impl FnMut(&str) -> bool,
    ) -> usize {
        let kids = self.children_of(parent, host);
        kids.iter().filter(|child| is_running(child)).count()
    }

    /// Host conversation of a side chat (`""` if `path` is not a side chat).
    pub fn side_of(&mut self, path: &str, host: &dyn NotebookHost) -> String {
        if path.is_empty() {
            return String::new();
        }
        self.ensure_built(host);
        self.sides_of_host
            .get(&to_lower(path))
            .cloned()
            .unwrap_or_default()
    }

    /// Lists side chats (`/btw`) belonging to `path`.
    pub fn sides_of(&mut self, path: &str, host: &dyn NotebookHost) -> Vec<String> {
        if path.is_empty() {
            return Vec::new();
        }
        self.ensure_built(host);
        self.sides.get(&to_lower(path)).cloned().unwrap_or_default()
    }

    /// Builds [`ChildRow`]s for UI presentation of `path`'s sub-conversations.
    pub fn children_rows(
        &mut self,
        path: &str,
        host: &dyn NotebookHost,
        mut describe: impl FnMut(&str, &Conversation) -> (String, String, String, String, bool),
    ) -> Vec<ChildRow> {
        let kids = self.children_of(path, host);
        let mut rows = Vec::with_capacity(kids.len());
        for child in kids {
            let content = host.read(&child).unwrap_or_default();
            let conv = parse_chat(&content);
            let (name, partner, partner_name, state, wakes_parent) = describe(&child, &conv);
            rows.push(ChildRow {
                path: child,
                name,
                partner,
                partner_name,
                state,
                messages: conv.messages.len(),
                wakes_parent,
            });
        }
        rows
    }

    /// Builds [`SideChatRow`]s for UI presentation of `path`'s side chats.
    pub fn side_chat_rows(
        &mut self,
        path: &str,
        host: &dyn NotebookHost,
        mut describe: impl FnMut(&str, &Conversation) -> (String, String),
    ) -> Vec<SideChatRow> {
        let sides = self.sides_of(path, host);
        let mut rows = Vec::with_capacity(sides.len());
        for side in sides {
            let content = host.read(&side).unwrap_or_default();
            let conv = parse_chat(&content);
            let (name, state) = describe(&side, &conv);
            rows.push(SideChatRow {
                path: side,
                name,
                state,
                messages: conv.messages.len(),
            });
        }
        rows
    }
}
