//! Link and tag rewriting when a page is renamed or moved (`rename.h`, docs/SYNTAX.md §2, §3): by
//! name ([`rename_links`], [`rename_tags`]) or link by link ([`retarget_links`],
//! [`retarget_tags`] — what the index's relocation plan writes so every link keeps its target).
//!
//! Every edit is content in → content out; line endings and every byte outside the rewritten
//! links and tags are preserved. Positions are byte offsets. Paths are vault paths ("" = none:
//! the C++'s default arguments).
//!
//! # Differences from the C++
//!
//! * [`tags_to_rename`]'s frontmatter names without a place have the range
//!   `from = to = `[`NO_RANGE`] (the C++'s -1).

use jiff::tz::TimeZone;
use std::collections::BTreeMap;
use std::sync::Arc;

use brulion_util::paths::{basename, dirname, join, normalize, strip_markdown_extension};
use brulion_util::unicode::{nfc, to_lower};

use crate::frontmatter::{parse_frontmatter, set_frontmatter_value};
use crate::inlines::{has_url_scheme, parse_md_link, tag_syntax};
use crate::notetags::{FrontmatterTags, frontmatter_tag_items};
use crate::parse::{NoteTag, ParseOptions, TagForm, parse_note, parse_note_with};
use crate::properties::names_from;
use crate::types::{Link, LinkKind, VaultConfig};
use crate::value::Value;

/// The range of a [`tags_to_rename`] entry that has none (a frontmatter name the scan could not
/// place; the C++'s -1).
pub const NO_RANGE: usize = usize::MAX;

/// Which tags a rename may rewrite, asked with a tag's key (lower-case NFC, no '#'). `None`
/// accepts every tag the names match.
pub type TagFilter<'f> = Option<&'f dyn Fn(&str) -> bool>;

/// Comparison key: NFC, lower-case, '\' → '/', trimmed.
fn key(s: &str) -> String {
    to_lower(nfc(s).replace('\\', "/").trim())
}

/// What to match and what to write instead.
#[derive(Debug, Clone)]
struct RenameSpec {
    old_name: String,
    new_name: String,
    /// Empty when no old path is known.
    old_no_ext: String,
    new_no_ext: String,
    /// The page keeps its folder: path-qualified links keep their prefix.
    same_dir: bool,
}

fn make_spec(old_name: &str, new_name: &str, old_path: &str, new_path: &str) -> RenameSpec {
    let mut spec = RenameSpec {
        old_name: old_name.to_string(),
        new_name: new_name.to_string(),
        old_no_ext: String::new(),
        new_no_ext: String::new(),
        same_dir: true,
    };
    if !old_path.is_empty() {
        let old = normalize(old_path);
        spec.old_no_ext = strip_markdown_extension(&old).to_string();
        spec.new_no_ext = if !new_path.is_empty() {
            strip_markdown_extension(&normalize(new_path)).to_string()
        } else {
            join(dirname(&old), new_name)
        };
        spec.same_dir = key(dirname(&spec.old_no_ext)) == key(dirname(&spec.new_no_ext));
    }
    spec
}

/// Index after the last path separator of a written link target (0 when there is none).
fn after_last_slash(s: &str) -> usize {
    s.rfind(['/', '\\']).map_or(0, |i| i + 1)
}

/// New target for a path-qualified link to the renamed page.
fn renamed_path(written: &str, spec: &RenameSpec) -> String {
    let target = if spec.new_no_ext.is_empty() {
        &spec.new_name
    } else {
        &spec.new_no_ext
    };
    if spec.same_dir {
        return format!(
            "{}{}",
            &written[..after_last_slash(written)],
            basename(target)
        );
    }
    target.clone()
}

/// The `.md` at the end of `s` (any letter case), as written.
fn md_extension(s: &str) -> &str {
    let n = s.len();
    match s.get(n.saturating_sub(3)..) {
        Some(ext) if n >= 3 && ext.eq_ignore_ascii_case(".md") => ext,
        _ => "",
    }
}

/// `s` without its last `n` bytes (ASCII ones).
fn chopped(s: &str, n: usize) -> &str {
    s.get(..s.len().saturating_sub(n)).unwrap_or("")
}

/// New wiki target for `target`, or `None` when it does not point at the page.
fn new_wiki_target(target: &str, spec: &RenameSpec) -> Option<String> {
    let t = key(target);
    if t.is_empty() {
        return None;
    }
    let trimmed = target.trim();
    let ext = md_extension(trimmed);
    let bare = if ext.is_empty() {
        t.as_str()
    } else {
        chopped(&t, 3)
    };
    if bare == key(&spec.old_name) {
        return Some(format!("{}{}", spec.new_name, ext));
    }
    if !spec.old_no_ext.is_empty() && bare.contains('/') {
        let old = key(&spec.old_no_ext);
        if bare == old || old.ends_with(&format!("/{bare}")) {
            let written = if ext.is_empty() {
                trimmed
            } else {
                chopped(trimmed, 3)
            };
            return Some(format!("{}{}", renamed_path(written, spec), ext));
        }
    }
    None
}

/// How a written Markdown link destination spells its path, beyond what it must escape.
#[derive(Debug, Clone, Copy, Default)]
struct DestStyle {
    /// `<dest>`
    angle: bool,
    /// Spaces as %20 (always in a plain `(dest)`).
    spaces: bool,
    /// Letters beyond ASCII as UTF-8 %XX ("%C5%BC": GitHub, some editors).
    non_ascii: bool,
    /// "%c5%bc"
    lower_hex: bool,
}

/// The style of `written` (a destination's path part as written).
fn dest_style(written: &str, angle: bool) -> DestStyle {
    // %[89a-fA-F][0-9a-fA-F]
    let b = written.as_bytes();
    let high = (0..b.len().saturating_sub(2)).find(|&i| {
        b[i] == b'%'
            && matches!(b[i + 1], b'8' | b'9' | b'a'..=b'f' | b'A'..=b'F')
            && b[i + 2].is_ascii_hexdigit()
    });
    DestStyle {
        angle,
        spaces: !angle || written.contains("%20"),
        non_ascii: high.is_some(),
        lower_hex: high.is_some_and(|i| b[i + 1..i + 3].iter().any(u8::is_ascii_lowercase)),
    }
}

/// Percent-encode what a Markdown link destination would read differently: '%' (escapes are
/// decoded) and '#' (fragment) always; spaces and parentheses in a plain `(dest)`; '<' / '>' in
/// an angle-bracket `<dest>`; spaces and letters beyond ASCII also where `style` says the
/// destination was written so.
fn encode_dest(path: &str, style: DestStyle) -> String {
    let mut out = String::with_capacity(path.len() + 8);
    for c in path.chars() {
        match c {
            '%' => out.push_str("%25"),
            '#' => out.push_str("%23"),
            '<' if style.angle => out.push_str("%3C"),
            '>' if style.angle => out.push_str("%3E"),
            '(' if !style.angle => out.push_str("%28"),
            ')' if !style.angle => out.push_str("%29"),
            ' ' if style.spaces => out.push_str("%20"),
            c if !c.is_ascii() && style.non_ascii => {
                let mut buf = [0u8; 4];
                for byte in c.encode_utf8(&mut buf).bytes() {
                    if style.lower_hex {
                        out.push_str(&format!("%{byte:02x}"));
                    } else {
                        out.push_str(&format!("%{byte:02X}"));
                    }
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// `\.[a-z0-9]{1,5}$` (PCRE2 caseless in UTF mode: 'ſ' and the Kelvin sign are letters too).
fn has_other_extension(t: &str) -> bool {
    let is_class = |c: char| c.is_ascii_alphanumeric() || c == '\u{17f}' || c == '\u{212a}';
    let mut run = 0;
    for c in t.chars().rev() {
        if is_class(c) {
            run += 1;
            if run > 5 {
                return false;
            }
        } else {
            return run >= 1 && c == '.';
        }
    }
    false
}

/// New Markdown link path for a decoded relative `target`, or `None`.
fn new_md_target(target: &str, spec: &RenameSpec) -> Option<String> {
    let mut t = key(target);
    if t.starts_with("./") {
        t.drain(..2);
    }
    if t.is_empty() {
        return None;
    }
    let ext = md_extension(target.trim());
    if ext.is_empty() && has_other_extension(&t) {
        return None; // another file type
    }
    let bare = chopped(&t, ext.len());
    if !bare.contains('/') {
        return (bare == key(&spec.old_name)).then(|| format!("{}{}", spec.new_name, ext));
    }
    if !spec.old_no_ext.is_empty() {
        let norm = key(&normalize(bare));
        let old = key(&spec.old_no_ext);
        if norm == old || old.ends_with(&format!("/{norm}")) {
            return Some(format!("{}{}", spec.new_no_ext, ext));
        }
    }
    None
}

/// Rewrite one wiki link / embed source (`[[…]]`, `![[…]]`): its target, the part before `#` or
/// `|` (a `\|` escaped in a table cell ends it too), becomes `new_target(written target)`; `None`
/// leaves the link as it is. The blanks around the written target stay.
fn rewrite_wiki(src: &str, new_target: impl FnOnce(&str) -> Option<String>) -> Option<String> {
    let open = if src.starts_with('!') { 3 } else { 2 };
    let inner = src.get(open..src.len().checked_sub(2)?)?;
    let mut end = inner.len();
    let hash = inner.find('#');
    let pipe = inner.find('|');
    if let Some(h) = hash {
        end = h;
    }
    if let Some(p) = pipe
        && p < end
    {
        end = if p > 0 && inner.as_bytes()[p - 1] == b'\\' {
            p - 1
        } else {
            p
        };
    }
    let written = &inner[..end];
    let target = new_target(written)?;
    let lead = written.len() - written.trim_start().len();
    let trail = written[lead..].len() - written[lead..].trim_end().len();
    Some(format!(
        "{}{}{}]]",
        &src[..open + lead],
        target,
        &inner[end - trail..]
    ))
}

/// Rewrite one Markdown link source (`[x](dest)` / `![x](dest)`): the path of its destination
/// becomes `new_path(written path, its style)`, a `#fragment` stays. `None` when `src` is no
/// link.
fn rewrite_markdown(src: &str, new_path: impl FnOnce(&str, DestStyle) -> String) -> Option<String> {
    let parts = parse_md_link(src, usize::from(src.starts_with('!')))?;
    let dest = &src[parts.dest_from..parts.dest_to];
    let path = dest.find('#').map_or(dest, |h| &dest[..h]);
    Some(format!(
        "{}{}{}",
        &src[..parts.dest_from],
        new_path(path, dest_style(path, parts.angle)),
        &src[parts.dest_from + path.len()..]
    ))
}

/// Rewrite one Markdown link to the renamed page (`[x](Old.md)`), or `None`.
fn rename_markdown(src: &str, link: &Link, spec: &RenameSpec) -> Option<String> {
    if has_url_scheme(&link.target) {
        return None;
    }
    let target = new_md_target(&link.target, spec)?;
    rewrite_markdown(src, |written, style| {
        // A plain rename (or a bare-name link) keeps the written folder prefix, e.g. "../x/".
        let prefix = after_last_slash(written);
        if spec.same_dir || prefix == 0 {
            format!(
                "{}{}",
                &written[..prefix],
                encode_dest(basename(&target), style)
            )
        } else {
            encode_dest(&target, style)
        }
    })
}

/// Whether a wiki link can be written with the target `t`.
fn is_wiki_target(t: &str) -> bool {
    !t.trim().is_empty()
        && !t.contains("[[")
        && !t.contains("]]")
        && !t.contains(['|', '#', '\n', '\r'])
}

/// `content` with links rewritten: `rewrite(link, source)` gives a link's new source, `None` (or
/// the source itself) keeps it. A link that starts inside a rewritten one stays too.
fn splice_links(
    content: &str,
    links: &[Link],
    mut rewrite: impl FnMut(&Link, &str) -> Option<String>,
) -> String {
    let mut out = String::new();
    let mut last = 0;
    let mut changed = false;
    for link in links {
        if link.from < last || link.to < link.from {
            continue;
        }
        let Some(src) = content.get(link.from..link.to) else {
            continue;
        };
        let Some(rewritten) = rewrite(link, src) else {
            continue;
        };
        if rewritten == src {
            continue;
        }
        out.push_str(&content[last..link.from]);
        out.push_str(&rewritten);
        last = link.to;
        changed = true;
    }
    if !changed {
        return content.to_string();
    }
    out.push_str(&content[last..]);
    out
}

// ---- Tags ---------------------------------------------------------------------------------------

/// A planned tag rewrite.
#[derive(Debug, Clone)]
struct TagEdit {
    tag: NoteTag,
    replacement: String,
}

/// What a tag naming the renamed page is renamed to (the written name), or `None`.
fn renamed_tag_name(
    written: &str,
    spec: &RenameSpec,
    old_key: &str,
    naming: TagFilter<'_>,
) -> Option<String> {
    let k = key(written);
    if k.is_empty() || naming.is_some_and(|f| !f(&k)) {
        return None;
    }
    if !old_key.is_empty() && k == old_key {
        // A move keeps #Dom.
        return (spec.new_name != spec.old_name).then(|| spec.new_name.clone());
    }
    if !spec.old_no_ext.is_empty() && k.contains('/') {
        let old = key(&spec.old_no_ext);
        if k == old || old.ends_with(&format!("/{k}")) {
            return Some(renamed_path(written, spec));
        }
    }
    None
}

/// The text replacing tag `t` when it is renamed to `name`; `None` when it cannot be written.
fn tag_replacement(t: &NoteTag, name: &str, content: &str) -> Option<String> {
    let out = match t.form {
        TagForm::Hash => tag_syntax(name),
        TagForm::Bracketed => {
            let tag = tag_syntax(name);
            if tag.is_empty() || tag.starts_with("#[[") {
                tag
            } else {
                format!("#[[{}]]", &tag[1..])
            }
        }
        TagForm::Property => {
            let n = nfc(name).into_owned();
            if tag_syntax(&n).is_empty() {
                return None; // no tag can hold it
            }
            let before = content.get(..t.from).and_then(|s| s.chars().next_back());
            if let Some(q @ ('"' | '\'')) = before {
                return (!n.contains(q)).then_some(n);
            }
            let plain =
                !n.contains(',') && !n.starts_with(['"', '\'', '#', '[']) && !n.contains("]]");
            if plain { n } else { format!("[[{n}]]") }
        }
        TagForm::Frontmatter => {
            if tag_syntax(name).is_empty() {
                return None;
            }
            nfc(name).into_owned()
        }
    };
    (!out.is_empty()).then_some(out)
}

/// The rename of tags, planned: the edits of placed occurrences and the frontmatter's tag names
/// as they must read afterwards.
#[derive(Debug, Clone, Default)]
struct TagRenamePlan {
    edits: Vec<TagEdit>,
    frontmatter: FrontmatterTags,
    /// `names_from()` of the key before…
    frontmatter_before: Vec<String>,
    /// … and as it must read after the rename.
    frontmatter_after: Vec<String>,
    /// Matching names the scan could not place.
    unplaced_frontmatter: usize,
}

/// Plan the rename of the tags `rename` (the written name: NFC, without '#') gives a new name.
fn plan_tags(content: &str, rename: impl Fn(&str) -> Option<String>) -> TagRenamePlan {
    let mut plan = TagRenamePlan::default();
    // Plans the edit renaming tag `t`; false when it keeps its name or cannot be written so.
    let plan_edit = |edits: &mut Vec<TagEdit>, t: &NoteTag| -> bool {
        let Some(name) = rename(&t.name) else {
            return false;
        };
        if name == t.name {
            return false;
        }
        let Some(replacement) = tag_replacement(t, &name, content) else {
            return false;
        };
        if content.get(t.from..t.to) == Some(replacement.as_str()) {
            return false;
        }
        edits.push(TagEdit {
            tag: t.clone(),
            replacement,
        });
        true
    };
    let mut tags = Vec::new();
    parse_note_with(
        "",
        &Arc::from(content),
        &VaultConfig::default(),
        &ParseOptions::in_zone(TimeZone::UTC),
        Some(&mut tags),
    );
    tags.sort_by_key(|t| t.from);
    for t in &tags {
        plan_edit(&mut plan.edits, t);
    }
    plan.frontmatter = frontmatter_tag_items(content);
    if plan.frontmatter.key.is_empty() {
        return plan;
    }
    let value = parse_frontmatter(content)
        .data
        .get(&plan.frontmatter.key)
        .cloned()
        .unwrap_or_default();
    plan.frontmatter_before = names_from(&value, true);
    plan.frontmatter_after = plan.frontmatter_before.clone();
    if plan.frontmatter.complete {
        // The items are names_from()'s names one to one.
        for (i, item) in plan.frontmatter.items.iter().enumerate() {
            if !item.link && plan_edit(&mut plan.edits, &item.tag) {
                let replacement = plan.edits.last().map(|e| e.replacement.clone());
                if let (Some(slot), Some(r)) = (plan.frontmatter_after.get_mut(i), replacement) {
                    *slot = r;
                }
            }
        }
    } else {
        for n in &mut plan.frontmatter_after {
            if let Some(name) = rename(&nfc(n))
                && name != *n
                && !tag_syntax(&name).is_empty()
            {
                *n = name;
                plan.unplaced_frontmatter += 1;
            }
        }
    }
    plan.edits.sort_by_key(|e| e.tag.from);
    plan
}

fn plan_tag_rename(
    content: &str,
    old_name: &str,
    new_name: &str,
    old_path: &str,
    new_path: &str,
    naming: TagFilter<'_>,
) -> TagRenamePlan {
    let old_trimmed = old_name.trim();
    let new_trimmed = new_name.trim();
    if new_trimmed.is_empty() || (old_trimmed.is_empty() && old_path.is_empty()) {
        return TagRenamePlan::default();
    }
    let mut spec = make_spec(old_trimmed, new_trimmed, old_path, new_path);
    if old_trimmed.is_empty() {
        spec.old_name = new_trimmed.to_string(); // only path-qualified tags (no base-name match)
    }
    let old_key = if old_trimmed.is_empty() {
        String::new()
    } else {
        key(old_trimmed)
    };
    plan_tags(content, |written| {
        renamed_tag_name(written, &spec, &old_key, naming)
    })
}

/// The text of the planned tag edits applied to `content` (and the frontmatter key rewritten
/// when its items cannot say the new names).
fn apply_tag_plan(content: &str, plan: &TagRenamePlan) -> String {
    let mut out = String::with_capacity(content.len() + 16);
    let mut last = 0;
    for e in &plan.edits {
        if e.tag.from < last || e.tag.to < e.tag.from || e.tag.to > content.len() {
            continue;
        }
        out.push_str(&content[last..e.tag.from]);
        out.push_str(&e.replacement);
        last = e.tag.to;
    }
    out.push_str(&content[last..]);
    if plan.frontmatter_after != plan.frontmatter_before {
        // The YAML must read the new names; when the edited items do not (a name with a comma or
        // a space in a plain scalar list, …), the key is written anew.
        let value = parse_frontmatter(&out)
            .data
            .get(&plan.frontmatter.key)
            .cloned()
            .unwrap_or_default();
        if names_from(&value, true) != plan.frontmatter_after {
            out = set_frontmatter_value(
                &out,
                &plan.frontmatter.key,
                &Value::StringList(plan.frontmatter_after.clone()),
            );
        }
    }
    out
}

/// Rewrite the tags that name a renamed page (content in → content out; SYNTAX §3 "Tags as
/// page links"), the companion of [`rename_links`] (run both; a `[[link]]` in a tag list is the
/// links' part). Rewritten are exactly the occurrences of [`crate::find_note_tags`]:
///   * `#old` (any letter case) → [`tag_syntax`]`(new_name)`: `#Nowa`, or `#[[Nowa nazwa]]` when
///     the name is no simple tag; `#[[old]]` keeps the bracket form (`#[[Nowa]]`);
///   * the items of `tags::` / `tag::` properties (`tags:: old, praca`): the item's text
///     (`[[New, name]]` when a comma or a leading quote / '#' / '[' would change the list);
///   * the items of the frontmatter's `tags:` / `tag:` (flow `[a, b]`, block `- a`, quoted
///     items): the item's text; when the YAML would then read differently, that key's lines are
///     rewritten by [`set_frontmatter_value`] instead.
///
/// `old_name` matches case-insensitively (NFC, not diacritic-insensitive); an empty `old_name`
/// rewrites path-qualified tags only. With `old_path` (and `new_path`) path-qualified tags
/// (`#Projekty/Dom`, also a path suffix `#Stare/Dom`) are rewritten too: a rename in place keeps
/// the written folder prefix, a move writes the new vault path without `.md`. A base-name tag is
/// rewritten only when the name changes (a move keeps `#Dom`). Sub-tags (`#old/x`), longer tags
/// (`#oldx`), code, comments and formulas are never touched. A new name no tag can hold (`[`,
/// `]`, `|`) leaves the tags as they are. With `naming`, only the tags it accepts are rewritten.
pub fn rename_tags(
    content: &str,
    old_name: &str,
    new_name: &str,
    old_path: &str,
    new_path: &str,
    naming: TagFilter<'_>,
) -> String {
    apply_tag_plan(
        content,
        &plan_tag_rename(content, old_name, new_name, old_path, new_path, naming),
    )
}

/// Rename tags by key (content in → content out): every occurrence of
/// [`crate::find_note_tags`] whose key (lower-case NFC, without '#'; trailing '/' ignored) `names`
/// maps is written as the mapped name (trimmed), in its own form as [`rename_tags`] writes a new
/// name. Names no tag can hold leave their tags as they are.
pub fn retarget_tags(content: &str, names: &BTreeMap<String, String>) -> String {
    if names.is_empty() {
        return content.to_string();
    }
    apply_tag_plan(
        content,
        &plan_tags(content, |written| {
            let k = key(written);
            let k = k.trim_end_matches('/');
            names.get(k).map(|n| n.trim().to_string())
        }),
    )
}

/// The occurrences [`rename_tags`] would rewrite with the same arguments, in document order (e.g.
/// to count them before asking). Frontmatter names in a YAML form the scan cannot place come
/// last, without a range (`from = to = `[`NO_RANGE`]).
pub fn tags_to_rename(
    content: &str,
    old_name: &str,
    new_name: &str,
    old_path: &str,
    new_path: &str,
    naming: TagFilter<'_>,
) -> Vec<NoteTag> {
    let plan = plan_tag_rename(content, old_name, new_name, old_path, new_path, naming);
    let mut out: Vec<NoteTag> = plan.edits.into_iter().map(|e| e.tag).collect();
    out.extend((0..plan.unplaced_frontmatter).map(|_| NoteTag {
        name: String::new(),
        from: NO_RANGE,
        to: NO_RANGE,
        line: 0,
        form: TagForm::Frontmatter,
    }));
    out
}

/// Rewrite links to a renamed page (content in → content out). The links rewritten are exactly
/// those [`parse_note`] reports (never inside code, comments or HTML blocks): wiki links and
/// embeds (`[[Old]]`, `[[Old|alias]]`, `[[Old#Heading]]`, `![[Old#^id]]`, `[[folder/Old]]`, also
/// in frontmatter values) and relative Markdown links (`[x](Old.md)`,
/// `[x](folder/Old%20Name.md#Heading)`). `old_name` / `new_name` are page names (file base names
/// without .md) matched case-insensitively (NFC). With `old_path` (and `new_path`)
/// path-qualified links are rewritten too: a rename in place keeps the written folder prefix
/// (`../b/Old`), a move writes the full new vault path. Alias, heading and block parts are kept.
/// Empty names never produce empty link targets, and a new name no wiki link can hold (`#`, `|`,
/// `[[`, `]]`) leaves wiki links and embeds as they are (Markdown links are rewritten, encoded).
pub fn rename_links(
    content: &str,
    old_name: &str,
    new_name: &str,
    old_path: &str,
    new_path: &str,
) -> String {
    if old_name.trim().is_empty() || new_name.trim().is_empty() {
        return content.to_string(); // never write empty link targets
    }
    if old_name == new_name && (old_path.is_empty() || new_path.is_empty() || old_path == new_path)
    {
        return content.to_string();
    }
    let spec = make_spec(old_name, new_name, old_path, new_path);
    let note = parse_note("", content, &VaultConfig::default(), &TimeZone::UTC);
    splice_links(content, &note.links, |link, src| match link.kind {
        LinkKind::Wiki | LinkKind::Embed => {
            // A name no wiki link can hold ("A#B" reads as a heading link) leaves it as it is.
            rewrite_wiki(src, |written| {
                new_wiki_target(written, &spec).filter(|t| is_wiki_target(t))
            })
        }
        LinkKind::Markdown => rename_markdown(src, link, &spec),
        _ => None,
    })
}

/// One link to point at another target ([`retarget_links`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LinkEdit {
    /// The link's document range as [`parse_note`] reports it ([`Link::from`], [`Link::to`]).
    pub from: usize,
    pub to: usize,
    /// The target to write: for wiki links and embeds as written between `[[` and `#` / `|`
    /// ("Projekty/Dom", "plan.png"); for Markdown links the destination's path, decoded
    /// ("Projekty/Mój dom.md") — it is percent-encoded here.
    pub new_target: String,
}

/// Point links at other targets (content in → content out). Each edit names a link by its range
/// — a wiki link, an embed or a Markdown link to a file that [`parse_note`] reports at exactly
/// that range — and only the link's target is replaced: `|alias`, `#Heading`, `#^id`, the `!` of
/// embeds, blanks inside `[[ ]]`, a Markdown link's text, fragment and angle brackets stay.
/// Markdown destinations are percent-encoded ('%' and '#' always; spaces and parentheses in a
/// plain destination, '<' and '>' in an angle one). Edits that match no link, overlap an earlier
/// one or have a target no link can hold (empty, a line break, `[[`, `]]`, '|' or '#' in a wiki
/// target) are ignored; of several edits for one link the last counts. `links`: the links of
/// [`parse_note`] of `content` when the caller has them (else it is parsed).
pub fn retarget_links(content: &str, edits: &[LinkEdit], links: Option<&[Link]>) -> String {
    if edits.is_empty() {
        return content.to_string();
    }
    // The edits by range; only ranges of links the parser reports are rewritten.
    let mut by_start: BTreeMap<usize, &LinkEdit> = BTreeMap::new();
    for e in edits {
        if e.to > e.from && e.to <= content.len() {
            by_start.insert(e.from, e);
        }
    }
    let parsed;
    let links = match links {
        Some(l) => l,
        None => {
            parsed = parse_note("", content, &VaultConfig::default(), &TimeZone::UTC);
            &parsed.links
        }
    };
    splice_links(content, links, |link, src| {
        let edit = by_start.get(&link.from)?;
        if edit.to != link.to {
            return None;
        }
        if matches!(link.kind, LinkKind::Wiki | LinkKind::Embed) {
            if !is_wiki_target(&edit.new_target) {
                return None;
            }
            return rewrite_wiki(src, |_| Some(edit.new_target.clone()));
        }
        let target = edit.new_target.trim();
        if link.kind != LinkKind::Markdown
            || target.is_empty()
            || target.contains(['\n', '\r'])
            || has_url_scheme(&link.target)
        {
            return None;
        }
        rewrite_markdown(src, |_, style| encode_dest(target, style))
    })
}
