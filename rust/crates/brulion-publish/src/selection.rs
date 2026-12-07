//! What a publishing target publishes (docs/UI.md "Publishing", docs/SYNTAX.md §4 "Publishing"):
//! its items — pages, folders, tags, the whole notebook — with the pages they link to when asked,
//! the `publish:` property deciding page by page, and what is never published. Pure functions
//! over the notebook's index (`selection.h`, `selection.cpp`).
//!
//! This is the notebook's privacy: a page marked `publish: false`, a hidden folder, a conflict
//! copy, an encrypted page, file or fragment never reaches the site, and a page reached only by a
//! link from a private one is not chosen (the linked pages follow one step from the published
//! pages only). The properties of both are tests (`tests/selection.rs`, `tests/privacy.rs`).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use brulion_index::VaultIndex;
use brulion_markdown::{ParsedNote, Value};
use brulion_markdown::{
    find_encrypted_fragments, is_encrypted_note_path, may_contain_encrypted,
    replace_encrypted_fragments,
};
use brulion_qt::{ends_with_ignoring_case, eq_ignoring_case};
use brulion_util::paths;
use brulion_util::strings::utf16_cmp;
use brulion_util::unicode::to_lower;
use brulion_vault::config::VaultConfig;
use regex::Regex;

/// A vault path ("Projekty/Plan.md").
pub type VaultPath = String;

/// What one item of a scope names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ItemKind {
    #[default]
    Page,
    Folder,
    Tag,
    Notebook,
}

/// One thing a target publishes.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct PublishItem {
    pub kind: ItemKind,
    /// A page's vault path ("Projekty/Plan.md"), a folder's path ("Blog"), a tag without '#'
    /// ("przepisy"; its sub-tags too); "" for the notebook.
    pub value: String,
}

impl PublishItem {
    pub fn new(kind: ItemKind, value: impl Into<String>) -> Self {
        PublishItem {
            kind,
            value: value.into(),
        }
    }
}

/// "page" | "folder" | "tag" | "notebook".
pub fn item_kind_name(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Page => "page",
        ItemKind::Folder => "folder",
        ItemKind::Tag => "tag",
        ItemKind::Notebook => "notebook",
    }
}

pub fn item_kind_from_name(name: &str) -> Option<ItemKind> {
    match name {
        "page" => Some(ItemKind::Page),
        "folder" => Some(ItemKind::Folder),
        "tag" => Some(ItemKind::Tag),
        "notebook" => Some(ItemKind::Notebook),
        _ => None,
    }
}

/// What a target publishes and how its pages are chosen.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PublishScope {
    pub items: Vec<PublishItem>,
    /// The pages the items' pages link to (one step) are published too.
    pub linked_pages: bool,
    /// Only pages marked `publish: true` (Obsidian Publish's way) — an item that names a page is
    /// chosen by itself; without it every page of the items is published but those marked
    /// `publish: false`.
    pub only_marked: bool,
    /// Extension pages (tagged #extension: the notebook's Luau code) — left out unless chosen.
    pub extension_pages: bool,
    /// Conversations with AI (the folder AI/) — left out unless chosen.
    pub ai_conversations: bool,
}

impl PublishScope {
    /// Add `item` unless it is there already; true when it was added. A tag is written as
    /// `clean_tag` does, a path normalised, the notebook has no value.
    pub fn add(&mut self, item: PublishItem) -> bool {
        let mut clean = item;
        match clean.kind {
            ItemKind::Tag => clean.value = clean_tag(&clean.value),
            ItemKind::Notebook => clean.value.clear(),
            ItemKind::Page | ItemKind::Folder => clean.value = paths::normalize(&clean.value),
        }
        if (clean.kind != ItemKind::Notebook && clean.value.is_empty()) || self.items.contains(&clean) {
            return false;
        }
        self.items.push(clean);
        true
    }
}

/// Why a file of the items is not published.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LeftOutReason {
    /// In a hidden folder (.trash/, .obsidian/, …) or a hidden file.
    Hidden,
    /// Marked `publish: false`.
    Private,
    /// `PublishScope::only_marked` and not marked `publish: true`.
    NotMarked,
    /// An extension page (`PublishScope::extension_pages` off).
    Extension,
    /// A conversation with AI (`PublishScope::ai_conversations` off).
    Conversation,
    /// In the templates folder.
    Template,
    /// Encrypted (the page as a whole, or an encrypted file).
    Encrypted,
    /// A sync conflict copy.
    ConflictCopy,
}

/// "hidden" | "private" | "not-marked" | "extension" | "conversation" | "template" | "encrypted" |
/// "conflict-copy".
pub fn reason_name(reason: LeftOutReason) -> &'static str {
    match reason {
        LeftOutReason::Hidden => "hidden",
        LeftOutReason::Private => "private",
        LeftOutReason::NotMarked => "not-marked",
        LeftOutReason::Extension => "extension",
        LeftOutReason::Conversation => "conversation",
        LeftOutReason::Template => "template",
        LeftOutReason::Encrypted => "encrypted",
        LeftOutReason::ConflictCopy => "conflict-copy",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    pub path: VaultPath,
    pub reason: LeftOutReason,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PublishSelection {
    /// Sorted.
    pub pages: Vec<VaultPath>,
    /// The files the pages link to and embed, sorted.
    pub attachments: Vec<VaultPath>,
    /// Sorted by path, a path once.
    pub left_out: Vec<LeftOut>,
    /// Items that name nothing: a page or folder that is gone, a tag no page has.
    pub missing_items: Vec<PublishItem>,
}

/// ASCII white space as PCRE's `\s` without UCP: space, \t, \n, \v, \f, \r.
fn is_pcre_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r')
}

/// A property's value as words: "true", "nie", "1" (lower case, trimmed).
fn flag_word(value: &Value) -> String {
    match value {
        Value::Bool(b) => if *b { "true" } else { "false" }.to_owned(),
        Value::StringList(_) | Value::List(_) => {
            let list = value.to_string_list();
            if list.len() == 1 {
                to_lower(list[0].trim())
            } else {
                String::new()
            }
        }
        other => to_lower(other.to_qstring().trim()),
    }
}

fn flag_of(word: &str) -> Option<bool> {
    const YES: [&str; 6] = ["true", "yes", "tak", "1", "on", "prawda"];
    const NO: [&str; 6] = ["false", "no", "nie", "0", "off", "fałsz"];
    if YES.contains(&word) {
        Some(true)
    } else if NO.contains(&word) {
        Some(false)
    } else {
        None
    }
}

/// A property of the page (`key::` lines or frontmatter), any letter case of `key`.
fn page_property<'a>(note: &'a ParsedNote, keys: &[&str]) -> Option<&'a Value> {
    for key in keys {
        if let Some((_, value)) = note
            .properties
            .iter()
            .find(|(k, _)| eq_ignoring_case(k, key))
        {
            return Some(value);
        }
        if let Some((_, value)) = note
            .frontmatter
            .iter()
            .find(|(k, _)| eq_ignoring_case(k, key))
        {
            return Some(value);
        }
    }
    None
}

/// A page's `publish:` property (also `publikuj:`; true / false, yes / no, tak / nie, 1 / 0 in
/// any letter case, frontmatter or a `publish::` line): its value, `None` when it has none (or
/// one that is neither).
pub fn publish_flag(note: &ParsedNote) -> Option<bool> {
    let value = page_property(note, &["publish", "publikuj"])?;
    if value.is_null() {
        return None;
    }
    flag_of(&flag_word(value))
}

/// The page-level tags of a note (frontmatter `tags:` and a `tags::` line), lower case, no '#'.
fn page_tags(note: &ParsedNote) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |value: Option<&Value>| {
        let Some(value) = value else { return };
        let words: Vec<String> = match value {
            Value::StringList(_) | Value::List(_) => value.to_string_list(),
            other => other
                .to_qstring()
                .split(|c: char| c == ',' || is_pcre_space(c))
                .filter(|w| !w.is_empty())
                .map(str::to_owned)
                .collect(),
        };
        for w in words {
            let w = w.trim().trim_start_matches('#');
            let w = to_lower(w);
            if !w.is_empty() && !out.contains(&w) {
                out.push(w);
            }
        }
    };
    add(note.properties.get("tags"));
    add(note.frontmatter.get("tags"));
    out
}

/// Is the page an extension page (tagged `extension` / `rozszerzenie` at page level)?
pub fn is_extension_page(note: &ParsedNote) -> bool {
    let tags = page_tags(note);
    tags.iter().any(|t| t == "extension" || t == "rozszerzenie")
}

/// Does a segment of `path` start with '.' (a hidden folder or file), or is it one that
/// `paths::is_ignored` keeps out of the notebook?
pub fn is_hidden_path(path: &str) -> bool {
    if paths::is_ignored(path) {
        return true;
    }
    path.split('/')
        .filter(|s| !s.is_empty())
        .any(|s| s.starts_with('.'))
}

/// A file encrypted as a whole, by its name: `.mdenc` (Meld Encrypt), `.encrypted`, `.enc`,
/// `.age`, `.gpg`, `.pgp`, `.asc`, `.aes`.
pub fn is_encrypted_file(path: &str) -> bool {
    if is_encrypted_note_path(path) {
        return true;
    }
    const EXTENSIONS: [&str; 8] = [
        ".mdenc",
        ".encrypted",
        ".enc",
        ".age",
        ".gpg",
        ".pgp",
        ".asc",
        ".aes",
    ];
    EXTENSIONS
        .iter()
        .any(|e| ends_with_ignoring_case(path, e))
}

fn in_folder(path: &str, folder: &str) -> bool {
    folder.is_empty()
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn is_tag_or_sub_tag(tag: &str, wanted: &str) -> bool {
    tag == wanted
        || tag
            .strip_prefix(wanted)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn clean_tag(tag: &str) -> String {
    to_lower(tag.trim().trim_start_matches('#'))
}

/// The end of a fenced code block opened at `lines[start]` (index of its closing line, or the
/// last line when it is not closed).
fn fence_end(lines: &[&str], start: usize, fence: &str) -> usize {
    let first = fence.chars().next().unwrap_or('`');
    for (i, line) in lines.iter().enumerate().skip(start + 1) {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix(fence)
            && rest.trim().is_empty()
            && !rest.contains(first)
        {
            return i;
        }
    }
    lines.len() - 1
}

/// Does the frontmatter say the page is encrypted (`encrypted: true`, `zaszyfrowane: tak`)?
fn frontmatter_says_encrypted(content: &str) -> bool {
    static KEY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?im)^[ \t\n\x0B\x0C\r]*(?:encrypted|zaszyfrowan[aey])[ \t\n\x0B\x0C\r]*:[ \t\n\x0B\x0C\r]*([^ \t\n\x0B\x0C\r]+)",
        )
        .expect("a valid pattern")
    });
    if !content.starts_with("---") {
        return false;
    }
    let end = content[3..].find("\n---").map(|at| at + 3);
    let head = &content[..end.unwrap_or(content.len())];
    KEY.captures(head)
        .and_then(|m| m.get(1))
        .and_then(|word| flag_of(&to_lower(word.as_str())))
        .unwrap_or(false)
}

/// A note's text without its encrypted fragments (never published); see [`strip_encrypted`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StrippedText {
    pub text: String,
    /// Fragments removed.
    pub removed: usize,
    /// Nothing but frontmatter and blank lines is left of a note that had fragments: the page is
    /// encrypted as a whole (left out). Also a page whose frontmatter says `encrypted: true`.
    pub whole_page: bool,
}

/// A note's text without its encrypted fragments (never published): Meld Encrypt's markers
/// (`%%🔐α …🔐%%`, `🔐β …🔐` — the closed lock with a key — any variant), fenced blocks whose
/// language is `encrypted`, `encrypt`, `crypt`, `secret`, `age` or `pgp`, and PGP / age armoured
/// messages. Text around them stays byte for byte.
pub fn strip_encrypted(content: &str) -> StrippedText {
    static OPENING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^[ \t\n\x0B\x0C\r]*(?:[-*+][ \t\n\x0B\x0C\r]+|[0-9]+[.)][ \t\n\x0B\x0C\r]+)?(`{3,}|~{3,})[ \t\n\x0B\x0C\r]*([A-Za-z0-9_-]*)",
        )
        .expect("a valid pattern")
    });
    static MELD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            "(?s)(?:%%)?\u{1F510}[^ \\t\\n\\x0B\\x0C\\r]*[ \\t\\n\\x0B\\x0C\\r].*?\u{1F510}(?:%%)?",
        )
        .expect("a valid pattern")
    });
    static ARMOURED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            "(?s)-----BEGIN (?:PGP MESSAGE|AGE ENCRYPTED FILE)-----.*?-----END (?:PGP MESSAGE|AGE ENCRYPTED FILE)-----",
        )
        .expect("a valid pattern")
    });
    const LANGUAGES: [&str; 7] = [
        "encrypted",
        "encrypt",
        "crypt",
        "secret",
        "age",
        "pgp",
        "brulion-encrypted",
    ];
    let mut out = StrippedText {
        whole_page: frontmatter_says_encrypted(content),
        ..StrippedText::default()
    };
    // 1. Fenced blocks of encrypted text, whole lines (their fences included).
    let mut text = content.to_owned();
    if text.contains("```") || text.contains("~~~") {
        let lines: Vec<&str> = text.split('\n').collect();
        let mut kept: Vec<&str> = Vec::with_capacity(lines.len());
        let mut i = 0;
        while i < lines.len() {
            let Some(m) = OPENING.captures(lines[i]) else {
                kept.push(lines[i]);
                i += 1;
                continue;
            };
            let fence = m.get(1).map_or("", |g| g.as_str());
            let language = m.get(2).map_or("", |g| g.as_str());
            let end = fence_end(&lines, i, fence);
            if LANGUAGES.contains(&to_lower(language).as_str()) {
                out.removed += 1;
            } else {
                kept.extend_from_slice(&lines[i..=end]);
            }
            i = end + 1;
        }
        if out.removed > 0 {
            text = kept.join("\n");
        }
    }
    // 2. Meld Encrypt's in-place fragments as the encrypted notes read them (every version,
    //    hidden or visible), then — for anything that only looks like one, and for armoured PGP /
    //    age messages — the patterns above.
    if may_contain_encrypted(&text) {
        let fragments = find_encrypted_fragments(&text).len();
        if fragments > 0 {
            text = replace_encrypted_fragments(&text, "");
            out.removed += fragments;
        }
    }
    for (re, marker) in [(&*MELD, "\u{1F510}"), (&*ARMOURED, "-----BEGIN ")] {
        if !text.contains(marker) {
            continue;
        }
        let mut result = String::with_capacity(text.len());
        let mut from = 0;
        for m in re.find_iter(&text) {
            result.push_str(&text[from..m.start()]);
            from = m.end();
            out.removed += 1;
        }
        if from > 0 {
            result.push_str(&text[from..]);
            text = result;
        }
    }
    if out.removed > 0 && !out.whole_page {
        // Nothing but frontmatter and blank lines (or empty list markers) left: the whole page.
        let mut rest: &str = &text;
        if rest.starts_with("---") {
            rest = match rest[3..].find("\n---") {
                Some(at) => &rest[at + 3 + 4..],
                None => "",
            };
        }
        out.whole_page = rest
            .chars()
            .all(|c| is_pcre_space(c) || matches!(c, '-' | '*' | '+' | '>'));
    }
    out.text = text;
    out
}

/// The pages and attachments of `scope` among the notes and files `index` knows, with what is
/// left out and why. The rules, in order: hidden paths and conflict copies never; encrypted pages
/// and files never; `publish: false` never; then the templates folder, extension pages and the
/// AI/ folder unless an item names the page itself (or the scope chooses them); `only_marked`. The
/// linked pages follow the same rules. Attachments: every non-page file a published page links to
/// or embeds (hidden and encrypted ones left out), and an Excalidraw drawing's picture beside it.
///
/// `config` is the notebook's full configuration (the index holds only the fields the dialect
/// reads): its templates folder.
pub fn select_files(
    index: &VaultIndex,
    config: &VaultConfig,
    scope: &PublishScope,
) -> PublishSelection {
    let mut out = PublishSelection::default();
    let templates = paths::normalize(&config.templates_folder);
    let conversations = brulion_chat::folder();
    let mut left_out: HashMap<VaultPath, LeftOutReason> = HashMap::new();
    let mut explicit_pages: HashSet<VaultPath> = HashSet::new();
    let mut candidates: HashSet<VaultPath> = HashSet::new();
    let all = index.paths();

    // The pages the items name.
    for item in &scope.items {
        let mut found = 0usize;
        match item.kind {
            ItemKind::Page => {
                let path = paths::normalize(&item.value);
                if index.note(&path).is_some() {
                    explicit_pages.insert(path.clone());
                    candidates.insert(path);
                    found = 1;
                }
            }
            ItemKind::Folder => {
                let folder = paths::normalize(&item.value);
                for p in all.iter() {
                    if !folder.is_empty() && in_folder(p, &folder) {
                        candidates.insert(p.to_string());
                        found += 1;
                    }
                }
            }
            ItemKind::Tag => {
                let wanted = clean_tag(&item.value);
                for t in index.tags().iter() {
                    if wanted.is_empty() || !is_tag_or_sub_tag(&t.tag, &wanted) {
                        continue;
                    }
                    for p in &t.paths {
                        candidates.insert(p.to_string());
                        found += 1;
                    }
                }
            }
            ItemKind::Notebook => {
                for p in all.iter() {
                    candidates.insert(p.to_string());
                }
                found = all.len();
            }
        }
        if found == 0 {
            out.missing_items.push(item.clone());
        }
    }

    // A page's verdict: published (`None`), or left out with the reason.
    let verdict = |path: &str, chosen: bool| -> Option<LeftOutReason> {
        if is_hidden_path(path) {
            return Some(LeftOutReason::Hidden);
        }
        if paths::is_conflict_copy(path) {
            return Some(LeftOutReason::ConflictCopy);
        }
        let Some(note) = index.note(path) else {
            return Some(LeftOutReason::Hidden);
        };
        if is_encrypted_file(path)
            || index
                .content(path)
                .is_some_and(|text| strip_encrypted(&text).whole_page)
        {
            return Some(LeftOutReason::Encrypted);
        }
        let flag = publish_flag(note);
        if flag == Some(false) {
            return Some(LeftOutReason::Private);
        }
        if !chosen {
            if !templates.is_empty() && in_folder(path, &templates) {
                return Some(LeftOutReason::Template);
            }
            if !scope.extension_pages && is_extension_page(note) {
                return Some(LeftOutReason::Extension);
            }
            if !scope.ai_conversations && in_folder(path, conversations) {
                return Some(LeftOutReason::Conversation);
            }
            if scope.only_marked && flag != Some(true) {
                return Some(LeftOutReason::NotMarked);
            }
        } else if !scope.extension_pages && is_extension_page(note) && flag != Some(true) {
            // An extension page is code: chosen by itself it still needs the option (or a mark).
            return Some(LeftOutReason::Extension);
        }
        None
    };

    let mut pages: HashSet<VaultPath> = HashSet::new();
    for p in &candidates {
        match verdict(p, explicit_pages.contains(p)) {
            Some(reason) => {
                left_out.insert(p.clone(), reason);
            }
            None => {
                pages.insert(p.clone());
            }
        }
    }
    // One step of links from the items' pages.
    if scope.linked_pages {
        let first: Vec<VaultPath> = pages.iter().cloned().collect();
        for p in &first {
            for l in index.outgoing_links(p) {
                let Some(target) = l.target.as_deref() else {
                    continue;
                };
                if target.is_empty()
                    || pages.contains(target)
                    || left_out.contains_key(target)
                    || index.note(target).is_none()
                {
                    continue;
                }
                match verdict(target, false) {
                    Some(reason) => {
                        left_out.insert(target.to_owned(), reason);
                    }
                    None => {
                        pages.insert(target.to_owned());
                    }
                }
            }
        }
    }
    // The attachments of the published pages.
    let mut attachments: HashSet<VaultPath> = HashSet::new();
    let mut add_attachment = |target: &str, left_out: &mut HashMap<VaultPath, LeftOutReason>| {
        if target.is_empty()
            || index.note(target).is_some()
            || attachments.contains(target)
            || left_out.contains_key(target)
        {
            return;
        }
        if !index.contains(target) {
            return;
        }
        if is_hidden_path(target) {
            left_out.insert(target.to_owned(), LeftOutReason::Hidden);
        } else if paths::is_conflict_copy(target) {
            left_out.insert(target.to_owned(), LeftOutReason::ConflictCopy);
        } else if is_encrypted_file(target) {
            left_out.insert(target.to_owned(), LeftOutReason::Encrypted);
        } else {
            attachments.insert(target.to_owned());
        }
    };
    for p in &pages {
        for l in index.outgoing_links(p) {
            if let Some(target) = l.target.as_deref() {
                add_attachment(target, &mut left_out);
            }
        }
        // An Excalidraw drawing's picture beside it (the plugin's export).
        if ends_with_ignoring_case(p, ".excalidraw.md") {
            let base = &p[..p.len() - 3];
            for ext in [".svg", ".png"] {
                add_attachment(&format!("{base}{ext}"), &mut left_out);
            }
        }
    }
    out.pages = pages.into_iter().collect();
    out.pages.sort_by(|a, b| utf16_cmp(a, b));
    out.attachments = attachments.into_iter().collect();
    out.attachments.sort_by(|a, b| utf16_cmp(a, b));
    out.left_out = left_out
        .into_iter()
        .map(|(path, reason)| LeftOut { path, reason })
        .collect();
    out.left_out.sort_by(|a, b| utf16_cmp(&a.path, &b.path));
    out
}
