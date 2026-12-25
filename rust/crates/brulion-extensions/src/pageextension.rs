//! Extensions written in the notebook (`pageextension.h`, docs/EXTENSIONS.md "Extensions in the
//! notebook"): a page tagged `rozszerzenie` (`extension`) whose ```` ```luau ```` blocks are its code — the
//! notebook's own code, edited, synced, versioned and linked like any note (Emacs' init file and
//! TiddlyWiki's code tiddlers in one). Pure functions over a page's text and its parsed note.
//!
//! ```ignore
//! if is_extension_page(&note) {
//!     let e = read_page_extension(&path, &note, &content);
//!     engine.load(&e.extension());           // errors name the page's lines: "Licznik słów:14: …"
//! }
//! ```
//!
//! The code is every fenced block whose language is `luau` or `lua`, in order (also inside a list
//! item, as Logseq writes them). `source` keeps each code line at its own line and blanks every
//! other line, so the line numbers of errors and tracebacks are the page's. `hash` covers the code
//! and the permissions only: prose around the code changes nothing that needs approving again.
//!
//! Page properties (frontmatter or `key:: value` lines; Polish or English keys and values):
//!
//! * `tags:: rozszerzenie` (or `extension`) — makes the page an extension
//! * `uprawnienia:: zapis, ai` (`permissions:: write, ai`) — what it may do beyond reading
//! * `opis:: Liczy słowa dzisiejszej notatki` (`description::`) — shown in Settings → Extensions
//! * `zastępuje:: silownia` (`overrides::`) — the built-in extension it replaces
//!
//! The id is the title folded: lower case, no diacritics, words joined by "-" ("Licznik słów" →
//! "licznik-slow"). A page that overrides a built-in extension (`zastępuje::`, or a title naming
//! it: "Siłownia", "Gym") is that extension's source in the notebook: it runs instead of the
//! built-in code (TiddlyWiki's shadow tiddlers), with the built-in's bundled data.
//!
//! Lines are 0-based; positions are bytes (R5).

use brulion_dates::{UiLocale, ui_locale_or};
use brulion_markdown::{BlockKind, ParsedNote, find_frontmatter, stringify_frontmatter};
use brulion_sync::diff::{DIFF_BUDGET, diff_lines};

use crate::engine::{Extension, source_text};
use crate::host::{Variant, VariantMap};
use crate::text::left;

const EXTENSION_TAGS: [&str; 2] = ["rozszerzenie", "extension"];

/// The tags that make a page an extension (page-level: frontmatter `tags:` or a `tags::` line).
pub fn extension_tags() -> [&'static str; 2] {
    EXTENSION_TAGS
}

/// `splitTags`: the tags a `tags` property holds, lower case, without '#' and `[[ ]]`.
pub(crate) fn split_tags(value: Option<&Variant>) -> Vec<String> {
    let raw: Vec<String> = match value {
        Some(v @ (Variant::StringList(_) | Variant::List(_))) => v.to_string_list(),
        Some(Variant::Null) | None => Vec::new(),
        Some(v) => v
            .to_qstring()
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect(),
    };
    let mut out: Vec<String> = Vec::new();
    for tag in raw {
        let mut tag = tag.trim().trim_start_matches('#').to_string();
        if tag.starts_with("[[") && tag.ends_with("]]") && tag.len() >= 4 {
            tag = tag[2..tag.len() - 2].to_string();
        }
        let tag = brulion_util::unicode::nfc(&tag).to_lowercase();
        if !tag.is_empty() && !out.contains(&tag) {
            out.push(tag);
        }
    }
    out
}

/// The tags of the page itself (not of its blocks): the `tags::` property, then the frontmatter's.
pub fn page_tags(note: &ParsedNote) -> Vec<String> {
    let mut tags = split_tags(note.properties.get("tags"));
    for tag in split_tags(note.frontmatter.get("tags")) {
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    tags
}

/// Is the page tagged as an extension at page level?
pub fn is_extension_page(note: &ParsedNote) -> bool {
    // note.tags has every tag of the page (blocks too): the cheap test first.
    if !EXTENSION_TAGS
        .iter()
        .any(|t| note.tags.iter().any(|n| n == t))
    {
        return false;
    }
    let tags = page_tags(note);
    EXTENSION_TAGS.iter().any(|t| tags.iter().any(|n| n == t))
}

/// Is the page one of the notebook's own extensions, as the list of extensions shows it: a tag or a
/// property `extension` / `rozszerzenie` and a Luau block?
pub fn is_page_extension(note: &ParsedNote) -> bool {
    let tagged = note
        .tags
        .iter()
        .any(|t| t == "extension" || t == "rozszerzenie")
        || [&note.properties, &note.frontmatter].iter().any(|map| {
            map.iter().any(|(k, v)| {
                (k.eq_ignore_ascii_case("extension") || k.eq_ignore_ascii_case("rozszerzenie")) && {
                    let raw = v.to_qstring();
                    let trimmed = raw.trim();
                    !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("false") && trimmed != "0"
                }
            })
        });
    tagged
        && note
            .blocks
            .iter()
            .any(|b| b.kind == BlockKind::Code && b.lang.eq_ignore_ascii_case("luau"))
}

/// The id of an extension page titled `title`: "Licznik słów" → "licznik-slow" (a-z, 0-9 and "-",
/// at most 64 characters; "extension" when nothing is left).
pub fn extension_id(title: &str) -> String {
    let folded = brulion_text::fold_key(title);
    let mut out = String::with_capacity(folded.len());
    for c in folded.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    let mut out = left(&out, 64).to_string();
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "extension".into()
    } else {
        out
    }
}

#[derive(Debug, Clone)]
struct Fence {
    ch: char,
    length: usize,
    lang: String,
}

/// A line that opens a fenced block: indentation, an optional list marker ("- ", "* ", "+ ",
/// "1. ", "1) " — Logseq writes code blocks inside list items), then ```` ``` ```` or `~~~` (three or more).
fn opening_fence(line: &str) -> Option<Fence> {
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    let skip_blanks = |i: &mut usize| {
        while *i < chars.len() && (chars[*i] == ' ' || chars[*i] == '\t') {
            *i += 1;
        }
    };
    skip_blanks(&mut i);
    if i + 1 < chars.len() && matches!(chars[i], '-' | '*' | '+') && chars[i + 1] == ' ' {
        i += 2;
        skip_blanks(&mut i);
    } else {
        let mut d = i;
        while d < chars.len() && chars[d].is_ascii_digit() && d - i < 9 {
            d += 1;
        }
        if d > i
            && d + 1 < chars.len()
            && (chars[d] == '.' || chars[d] == ')')
            && chars[d + 1] == ' '
        {
            i = d + 2;
            skip_blanks(&mut i);
        }
    }
    if i >= chars.len() || (chars[i] != '`' && chars[i] != '~') {
        return None;
    }
    let ch = chars[i];
    let n = chars[i..].iter().take_while(|c| **c == ch).count();
    if n < 3 {
        return None;
    }
    let info_text: String = chars[i + n..].iter().collect();
    let info = info_text.trim();
    if ch == '`' && info.contains('`') {
        return None; // inline code, not a fence (CommonMark)
    }
    let word: String = info.chars().take_while(|c| !c.is_whitespace()).collect();
    let mut lang = word.to_lowercase();
    while lang.starts_with('{') || lang.starts_with('.') {
        lang.remove(0);
    }
    if lang.ends_with('}') {
        lang.pop();
    }
    Some(Fence {
        ch,
        length: n,
        lang,
    })
}

fn closes_fence(line: &str, open: &Fence) -> bool {
    let t = line.trim();
    t.chars().count() >= open.length && t.chars().all(|c| c == open.ch)
}

fn is_code_language(lang: &str) -> bool {
    lang == "luau" || lang == "lua"
}

fn lines_of(content: &str) -> Vec<String> {
    content
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect()
}

/// The line of `lines_of(content)` the page's text starts at: after the frontmatter the parser
/// finds, 0 without one. The same rule as the page's: what a reader sees as the page's properties
/// is never code that runs, and no code block they see is skipped (a byte order mark before the
/// first `---`, a `---` that is indented).
fn first_body_line(content: &str) -> usize {
    find_frontmatter(content).map_or(0, |f| content[..f.body_start].matches('\n').count())
}

/// A code block: its fence lines (close = None when it runs to the end) and its own lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct CodeBlock {
    open: usize,
    close: Option<usize>,
    lines: Vec<String>,
}

/// The code blocks of a page from its line `first` on: those of `language`, the extension's Luau
/// when it is "".
fn code_blocks(lines: &[String], first: usize, language: &str) -> Vec<CodeBlock> {
    let mut out: Vec<CodeBlock> = Vec::new();
    let mut fence: Option<Fence> = None;
    let mut code = false;
    for (i, line) in lines.iter().enumerate().skip(first) {
        let Some(open) = &fence else {
            fence = opening_fence(line);
            if let Some(f) = &fence {
                code = if language.is_empty() {
                    is_code_language(&f.lang)
                } else {
                    f.lang == language
                };
                if code {
                    out.push(CodeBlock {
                        open: i,
                        close: None,
                        lines: Vec::new(),
                    });
                }
            }
            continue;
        };
        if closes_fence(line, open) {
            if code && let Some(last) = out.last_mut() {
                last.close = Some(i);
            }
            fence = None;
            code = false;
            continue;
        }
        if code && let Some(last) = out.last_mut() {
            last.lines.push(line.clone());
        }
    }
    out
}

/// The words of a property value: a list or "a, b c", without brackets, '#' or quotes.
fn words_of(value: &Variant) -> Vec<String> {
    let raw: Vec<String> = match value {
        Variant::StringList(_) | Variant::List(_) => value.to_string_list(),
        other => vec![other.to_qstring()],
    };
    let mut out = Vec::new();
    for item in raw {
        for word in item.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
            let mut word: String = word
                .chars()
                .filter(|c| !matches!(c, '[' | ']' | '"' | '\''))
                .collect();
            while word.starts_with('#') {
                word.remove(0);
            }
            if !word.is_empty() {
                out.push(word);
            }
        }
    }
    out
}

/// A page property by any of `keys` (case-insensitive): a `key:: value` line, else the
/// frontmatter.
fn page_property(note: &ParsedNote, keys: &[&str]) -> Variant {
    let maps: [&VariantMap; 2] = [&note.properties, &note.frontmatter];
    for map in maps {
        for (k, v) in map {
            if keys.iter().any(|key| brulion_qt::eq_ignoring_case(k, key)) {
                return v.clone();
            }
        }
    }
    Variant::Null
}

fn padded(lines: &[String], blocks: &[CodeBlock]) -> String {
    let mut src = vec![String::new(); lines.len()];
    for b in blocks {
        for (k, line) in b.lines.iter().enumerate() {
            if let Some(slot) = src.get_mut(b.open + 1 + k) {
                *slot = line.clone();
            }
        }
    }
    src.join("\n")
}

/// A fenced block of a page: its fence lines (0-based; `close` is `None` when it runs to the end)
/// and the lines between them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FencedBlock {
    pub open: usize,
    pub close: Option<usize>,
    pub lines: Vec<String>,
}

/// The fenced blocks of `language` (lower case: "theme") on a page, by the rules of its ```` ```luau ````
/// blocks: after the frontmatter, also in a list item, ```` ```{theme} ```` and ```` ```.theme ```` too, none inside
/// another fence.
pub fn fenced_blocks(content: &str, language: &str) -> Vec<FencedBlock> {
    let lines = lines_of(content);
    code_blocks(&lines, first_body_line(content), &language.to_lowercase())
        .into_iter()
        .map(|b| FencedBlock {
            open: b.open,
            close: b.close,
            lines: b.lines,
        })
        .collect()
}

/// The code of a page: `source` (the page's lines, everything but the code blanked), `code` (the
/// code blocks' text, each block's lines joined by "\n", blocks separated by an empty line).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionCode {
    pub source: String,
    pub code: String,
    /// The first code line (0-based), `None`: no code.
    pub first_line: Option<usize>,
    /// Number of ```` ```luau ```` blocks found.
    pub blocks: usize,
    /// The last one has no closing fence (it runs to the page's end).
    pub unclosed: bool,
}

pub fn extension_code(content: &str) -> ExtensionCode {
    let lines = lines_of(content);
    let blocks = code_blocks(&lines, first_body_line(content), "");
    let mut first_line = None;
    let mut parts = Vec::new();
    for b in &blocks {
        parts.push(b.lines.join("\n"));
        if first_line.is_none() && !b.lines.is_empty() {
            first_line = Some(b.open + 1);
        }
    }
    ExtensionCode {
        source: padded(&lines, &blocks),
        code: parts.join("\n\n"),
        first_line,
        blocks: blocks.len(),
        unclosed: blocks.last().is_some_and(|b| b.close.is_none()),
    }
}

/// The ```` ```luau ```` block that contains `line` (0-based; a fence line counts) as code padded to its own
/// lines like `source`, or "" when the line is in no such block. "Run Luau block" in the editor.
pub fn code_block_at(content: &str, line: usize) -> String {
    let lines = lines_of(content);
    for b in code_blocks(&lines, first_body_line(content), "") {
        let end = b.close.unwrap_or(lines.len() - 1);
        if line >= b.open && line <= end {
            return padded(&lines, &[b]);
        }
    }
    String::new()
}

/// Permission names as the engine knows them ("write", "ai", "app"), from a page property's words
/// in either language ("zapis", "write", "ai"); unknown words go to `unknown`.
pub fn permissions_from(words: &[String], unknown: Option<&mut Vec<String>>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut unknown = unknown;
    for word in words {
        let w = brulion_text::fold_key(word);
        let canonical = match w.as_str() {
            "write" | "zapis" | "pisanie" => "write",
            "ai" | "si" => "ai",
            "app" | "aplikacja" => "app",
            "read" | "odczyt" => continue, // reading is always allowed
            _ => "",
        };
        if canonical.is_empty() {
            if let Some(u) = unknown.as_deref_mut() {
                u.push(word.clone());
            }
        } else if !out.iter().any(|p| p == canonical) {
            out.push(canonical.to_string());
        }
    }
    out.sort();
    out
}

/// The hash of an extension's permissions and code (`PageExtension::hash`; built-in sources too).
pub fn extension_hash(permissions: &[String], code: &str) -> String {
    let mut sorted = permissions.to_vec();
    sorted.sort();
    let data = format!("brulion-extension/1\n{}\n{code}", sorted.join(","));
    brulion_crypto::sha256_hex(data.as_bytes())
}

/// An extension page as [`read_page_extension`] finds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageExtension {
    /// "licznik-slow".
    pub id: String,
    /// "Licznik słów".
    pub title: String,
    pub path: String,
    /// `ExtensionCode::source`.
    pub source: String,
    pub code: String,
    /// Canonical, sorted: "ai", "write".
    pub permissions: Vec<String>,
    pub description: String,
    /// `zastępuje::` / `overrides::`: a built-in extension's id, "" = none.
    pub overrides: String,
    /// Hex SHA-256 of the permissions and the code: what an approval covers.
    pub hash: String,
    pub first_line: Option<usize>,
    pub blocks: usize,
    /// `"unknown permission: sieć"`, ```` "no ```luau block" ````, ```` "unclosed ```luau block" ````.
    pub problems: Vec<String>,
}

impl PageExtension {
    /// For `Engine::load`: id, source, permissions, the title as the name in errors.
    pub fn extension(&self) -> Extension {
        Extension {
            id: self.id.clone(),
            source: self.source.clone(),
            permissions: self.permissions.clone(),
            name: self.title.clone(),
            ..Extension::default()
        }
    }
}

pub fn read_page_extension(path: &str, note: &ParsedNote, content: &str) -> PageExtension {
    let code = extension_code(content);
    let mut unknown = Vec::new();
    let permissions = permissions_from(
        &words_of(&page_property(note, &["permissions", "uprawnienia"])),
        Some(&mut unknown),
    );
    let overrides = words_of(&page_property(
        note,
        &["overrides", "zastępuje", "zastepuje"],
    ));
    let mut problems = Vec::new();
    if code.blocks == 0 {
        problems.push("no ```luau block".to_string());
    }
    if code.unclosed {
        problems.push("unclosed ```luau block".to_string());
    }
    for word in &unknown {
        problems.push(format!("unknown permission: {word}"));
    }
    let hash = extension_hash(&permissions, &code.code);
    PageExtension {
        id: extension_id(&note.title),
        title: note.title.clone(),
        path: path.to_string(),
        source: code.source,
        code: code.code,
        permissions,
        description: page_property(note, &["description", "opis"])
            .to_qstring()
            .trim()
            .to_string(),
        overrides: overrides
            .first()
            .map(|o| extension_id(o))
            .unwrap_or_default(),
        hash,
        first_line: code.first_line,
        blocks: code.blocks,
        problems,
    }
}

/// The words an extension page is written with: Polish keys and permission names in Polish,
/// English in every other language (no other language's keys are read).
struct PageKeys {
    tag: &'static str,
    description: &'static str,
    overrides: &'static str,
    permissions: &'static str,
    polish_permissions: bool,
}

fn page_keys(language: &str) -> PageKeys {
    if ui_locale_or(language) == UiLocale::Polish {
        PageKeys {
            tag: "rozszerzenie",
            description: "opis",
            overrides: "zastępuje",
            permissions: "uprawnienia",
            polish_permissions: true,
        }
    } else {
        PageKeys {
            tag: "extension",
            description: "description",
            overrides: "overrides",
            permissions: "permissions",
            polish_permissions: false,
        }
    }
}

/// A permission as `keys` write it: "zapis" and "aplikacja" in Polish.
fn permission_word(permission: &str, keys: &PageKeys) -> String {
    if !keys.polish_permissions {
        return permission.to_string();
    }
    match permission {
        "write" => "zapis".into(),
        "app" => "aplikacja".into(),
        other => other.to_string(),
    }
}

fn permission_words(permissions: &[String], keys: &PageKeys) -> Vec<String> {
    permissions
        .iter()
        .map(|p| permission_word(p, keys))
        .collect()
}

/// A fence longer than every run of backticks starting a line of `code`: the code stays whole.
fn fence_for(code: &str) -> String {
    let longest = code
        .split('\n')
        .map(|line| line.trim().chars().take_while(|c| *c == '`').count())
        .max()
        .unwrap_or(0);
    "`".repeat(std::cmp::max(3, longest + 1))
}

/// The text of an extension page holding `code` (the Luau source, one ```` ```luau ```` block) in
/// `language` ("pl" | "en"): the tag, the description and the permissions ("write", "ai") as
/// frontmatter in that language, the code under it. `brulion-cli extension write`.
pub fn extension_page_text(
    language: &str,
    description: &str,
    permissions: &[String],
    code: &str,
) -> String {
    let keys = page_keys(language);
    let mut properties = VariantMap::new();
    properties.insert("tags".into(), Variant::StringList(vec![keys.tag.into()]));
    if !description.trim().is_empty() {
        properties.insert(
            keys.description.into(),
            Variant::String(brulion_qt::simplified(description)),
        );
    }
    let words = permission_words(&permissions_from(permissions, None), &keys);
    if !words.is_empty() {
        properties.insert(keys.permissions.into(), Variant::StringList(words));
    }
    let order = vec![
        "tags".to_string(),
        keys.description.to_string(),
        keys.permissions.to_string(),
    ];
    let mut frontmatter = stringify_frontmatter(&properties, &order);
    frontmatter.pop(); // (chopped(1): the last line break)
    let body = code.replace("\r\n", "\n");
    let body = body.trim_end_matches('\n');
    let fence = fence_for(body);
    let lines = [frontmatter, format!("{fence}luau"), body.to_string(), fence];
    format!("{}\n", lines.join("\n"))
}

/// The page's line (0-based) an engine error names — "Licznik słów:14: attempt to index nil" is
/// line 13 of the page titled "Licznik słów" — or `None` when it names none.
pub fn error_line(title: &str, error: &str) -> Option<usize> {
    let first = error.split('\n').next().unwrap_or("");
    let rest = first.strip_prefix(&format!("{title}:"))?;
    let digits: String = rest
        .chars()
        .take_while(char::is_ascii_digit)
        .take(8)
        .collect();
    let after = &rest[digits.len()..];
    if digits.is_empty() || !after.starts_with(':') {
        return None;
    }
    let line: usize = digits.parse().ok()?;
    if line < 1 {
        return None;
    }
    Some(line - 1)
}

const NEW_PAGE_DE: &str = include_str!("prelude/newpage-de.md");
const NEW_PAGE_EN: &str = include_str!("prelude/newpage-en.md");
const NEW_PAGE_PL: &str = include_str!("prelude/newpage-pl.md");

/// The text of a new extension page in `language` ("pl", "de", anything else English): the tag, a
/// description and a small example (a command, a view, a hook), every line explained.
pub fn new_extension_page(language: &str) -> String {
    if ui_locale_or(language) == UiLocale::German {
        // German text, English keys and tag (no German ones are read).
        return NEW_PAGE_DE.to_string();
    }
    if language != "pl" {
        return NEW_PAGE_EN.to_string();
    }
    NEW_PAGE_PL.to_string()
}

/// The keys of the extensions' state in the notebook's device state (never synced), written by the
/// app only: `approved` the SHA-256 hashes approved on this device, oldest first.
pub fn approved_store_key() -> &'static str {
    "extensions/approved"
}

/// `off`: the ids of the extensions switched off here.
pub fn off_store_key() -> &'static str {
    "extensions/off"
}

/// `approvedCode/<id>`: the code last approved of each extension (`{hash, code, permissions,
/// title}`: what a new version is compared with before it is approved).
pub fn approved_code_store_key(id: &str) -> String {
    format!("extensions/approvedCode/{id}")
}

/// The code an approval keeps to compare with: longer code keeps its hash only.
pub const MAX_APPROVED_CODE: usize = 512 * 1024;

/// What a line of a code diff is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    Same,
    Added,
    Removed,
    Skipped,
}

/// One line of what an approval shows: the code as it is now against the code approved before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeDiffLine {
    pub kind: DiffKind,
    /// The line (Skipped: empty).
    pub text: String,
    /// The line in the new code (Same, Added) or in the old (Removed), from 1.
    pub line: usize,
    /// Skipped: how many unchanged lines are left out.
    pub count: usize,
}

fn diff_input(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect();
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

/// The lines of `code` against `approved` (both as `PageExtension::code`): what was added and
/// removed, with `context` unchanged lines around each change and the rest skipped. `approved`
/// empty: every line is added. Bounded work (sync's diff budget): a huge, completely different
/// code is shown as all of it removed and added.
pub fn code_diff(approved: &str, code: &str, context: usize) -> Vec<CodeDiffLine> {
    let a = diff_input(approved);
    let b = diff_input(code);
    let mut all: Vec<CodeDiffLine> = Vec::new();
    let mut ib = 0;
    let same = |all: &mut Vec<CodeDiffLine>, ib: &mut usize, until: usize| {
        while *ib < until {
            all.push(CodeDiffLine {
                kind: DiffKind::Same,
                text: b[*ib].clone(),
                line: *ib + 1,
                count: 1,
            });
            *ib += 1;
        }
    };
    for h in diff_lines(&a, &b, DIFF_BUDGET) {
        same(&mut all, &mut ib, h.b_start);
        for i in 0..h.a_length {
            all.push(CodeDiffLine {
                kind: DiffKind::Removed,
                text: a[h.a_start + i].clone(),
                line: h.a_start + i + 1,
                count: 1,
            });
        }
        for i in 0..h.b_length {
            all.push(CodeDiffLine {
                kind: DiffKind::Added,
                text: b[h.b_start + i].clone(),
                line: h.b_start + i + 1,
                count: 1,
            });
        }
        ib = h.b_start + h.b_length;
    }
    same(&mut all, &mut ib, b.len());
    // Only the changes with their context: a run of unchanged lines longer than that is one line
    // saying how many there are.
    let mut out: Vec<CodeDiffLine> = Vec::new();
    let mut i = 0;
    while i < all.len() {
        if all[i].kind != DiffKind::Same {
            out.push(all[i].clone());
            i += 1;
            continue;
        }
        let mut end = i;
        while end < all.len() && all[end].kind == DiffKind::Same {
            end += 1;
        }
        let keep_before = if i == 0 { 0 } else { context };
        let keep_after = if end == all.len() { 0 } else { context };
        if end - i <= keep_before + keep_after + 1 {
            out.extend(all[i..end].iter().cloned());
            i = end;
            continue;
        }
        out.extend(all[i..i + keep_before].iter().cloned());
        out.push(CodeDiffLine {
            kind: DiffKind::Skipped,
            text: String::new(),
            line: all[i + keep_before].line,
            count: end - i - keep_before - keep_after,
        });
        out.extend(all[end - keep_after..end].iter().cloned());
        i = end;
    }
    out
}

/// What a built-in's source page says of itself, in the UI language (English for any other).
struct SourcePageWords {
    description: &'static str,
    intro: &'static str,
    start: &'static str,
}

fn source_page_words(language: &str) -> SourcePageWords {
    match ui_locale_or(language) {
        UiLocale::Polish => SourcePageWords {
            description: "Kod wbudowanego rozszerzenia, uruchamiany z tej strony.",
            intro: "Ta strona to **kod wbudowanego rozszerzenia**. Dopóki istnieje i jest zatwierdzona na tym urządzeniu, rozszerzenie działa z tego kodu zamiast z wbudowanego: zmień go i zapisz, a zmiana zadziała od razu. Usuń stronę, żeby wrócić do wersji wbudowanej (Ustawienia → Rozszerzenia).",
            start: "Początek",
        },
        UiLocale::German => SourcePageWords {
            description: "Der Code einer eingebauten Erweiterung, von dieser Seite ausgeführt.",
            intro: "Diese Seite ist der **Code einer eingebauten Erweiterung**. Solange es sie gibt und sie auf diesem Gerät freigegeben ist, läuft die Erweiterung mit diesem Code statt mit dem eingebauten: Ändere ihn und speichere, und die Änderung wirkt sofort. Lösche die Seite, um zur eingebauten Version zurückzukehren (Einstellungen → Erweiterungen).",
            start: "Anfang",
        },
        UiLocale::English => SourcePageWords {
            description: "The source of a built-in extension, run from this page.",
            intro: "This page is the **source of a built-in extension**. While it exists and is approved on this device, the extension runs from this code instead of the built-in one: change it and save, and the change works at once. Delete the page to go back to the built-in version (Settings → Extensions).",
            start: "Start",
        },
    }
}

/// A section line: "-- Parsing ------------": a title, then at least eight dashes to the margin.
fn section_title(line: &str) -> Option<String> {
    let rest = line.strip_prefix("-- ")?;
    if rest.starts_with('-') {
        return None;
    }
    let trimmed = rest.trim_end();
    let dashes = trimmed.chars().rev().take_while(|c| *c == '-').count();
    if dashes < 8 {
        return None;
    }
    let before = &trimmed[..trimmed.len() - dashes];
    // (the title, a space, the dashes: ` -{8,}` after a non-empty title)
    let title = before.strip_suffix(' ')?;
    if title.is_empty() {
        return None;
    }
    Some(title.trim().to_string())
}

/// `source` cut at its section lines, each part a ```` ```luau ```` block under its title; the part before
/// the first under `first`.
fn source_sections(source: &str, first: &str) -> String {
    let fence = if source.contains("```") {
        "~~~~"
    } else {
        "```"
    };
    let mut lines = lines_of(source);
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    let mut out = String::new();
    let mut title = first.to_string();
    let mut chunk: Vec<String> = Vec::new();
    let flush = |out: &mut String, title: &str, chunk: &mut Vec<String>| {
        while chunk.last().is_some_and(|l| l.trim().is_empty()) {
            chunk.pop();
        }
        if chunk.is_empty() {
            return;
        }
        out.push_str(&format!(
            "\n## {title}\n\n{fence}luau\n{}\n{fence}\n",
            chunk.join("\n")
        ));
        chunk.clear();
    };
    for line in &lines {
        if let Some(t) = section_title(line) {
            flush(&mut out, &title, &mut chunk);
            title = t;
        } else if !chunk.is_empty() || !line.trim().is_empty() {
            chunk.push(line.clone());
        }
    }
    flush(&mut out, &title, &mut chunk);
    out
}

/// A built-in extension's source as a page of the notebook (its override: `zastępuje:: <id>`): the
/// properties, a few words on what the page is, then the code in ```` ```luau ```` blocks, one per section
/// of the source ("-- Parsing ----" comment lines start a section, each under its own heading).
pub fn builtin_source_page(builtin: &Extension, language: &str) -> String {
    let keys = page_keys(language);
    let words = source_page_words(language);
    let perms = permission_words(&builtin.permissions, &keys);
    let mut out = String::from("---\n");
    out.push_str(&format!("tags: [{}]\n", keys.tag));
    out.push_str(&format!("{}: {}\n", keys.overrides, builtin.id));
    if !perms.is_empty() {
        out.push_str(&format!("{}: [{}]\n", keys.permissions, perms.join(", ")));
    }
    out.push_str(&format!("{}: {}\n", keys.description, words.description));
    out.push_str("---\n");
    out.push_str(words.intro);
    out.push('\n');
    out.push_str(&source_sections(&source_text(builtin), words.start));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_folded_titles() {
        assert_eq!(extension_id("Licznik słów"), "licznik-slow");
        assert_eq!(extension_id("  ---  "), "extension");
        assert_eq!(extension_id("Siłownia"), "silownia");
        assert_eq!(extension_id(&"a".repeat(100)).len(), 64);
    }

    #[test]
    fn the_code_of_a_page_keeps_its_lines() {
        let content = "---\ntags: [rozszerzenie]\n---\nOpis\n\n```luau\nlocal a = 1\n```\n\nPo\n\n```lua\nprint(a)\n```\n";
        let code = extension_code(content);
        assert_eq!(code.blocks, 2);
        assert_eq!(code.code, "local a = 1\n\nprint(a)");
        assert_eq!(code.first_line, Some(6));
        assert!(!code.unclosed);
        assert_eq!(code.source.split('\n').nth(6), Some("local a = 1"));
        assert_eq!(code.source.split('\n').nth(12), Some("print(a)"));
    }

    #[test]
    fn permissions_in_either_language() {
        let words = [
            "zapis".to_string(),
            "AI".into(),
            "sieć".into(),
            "odczyt".into(),
        ];
        let mut unknown = Vec::new();
        assert_eq!(
            permissions_from(&words, Some(&mut unknown)),
            vec!["ai", "write"]
        );
        assert_eq!(unknown, vec!["sieć"]);
    }

    #[test]
    fn error_lines() {
        assert_eq!(
            error_line("Licznik słów", "Licznik słów:14: attempt to index nil"),
            Some(13)
        );
        assert_eq!(error_line("Licznik słów", "inne:3: x"), None);
        assert_eq!(error_line("a", "a:0: x"), None);
    }

    #[test]
    fn a_diff_shows_changes_with_context() {
        let old = "a\nb\nc\nd\ne\nf\ng\nh";
        let new = "a\nb\nc\nd\nX\nf\ng\nh";
        let diff = code_diff(old, new, 1);
        let kinds: Vec<DiffKind> = diff.iter().map(|l| l.kind).collect();
        assert_eq!(
            kinds,
            vec![
                DiffKind::Skipped,
                DiffKind::Same,
                DiffKind::Removed,
                DiffKind::Added,
                DiffKind::Same,
                DiffKind::Skipped
            ]
        );
    }
}
