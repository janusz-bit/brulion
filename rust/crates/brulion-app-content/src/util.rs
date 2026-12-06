//! Helpers shared by the content models (`contentutil.h/.cpp`): ISO dates, the renderer palette
//! from QML colours, rendering an indexed block, readable text of inline Markdown, search-term
//! highlighting, the pure "turn a plain mention into a `[[link]]`" edit, sizes and times, tags.
//!
//! Positions the C++ gives as UTF-16 units (`matchPositions`, `mentionPositions`) are **byte
//! offsets of each matched character** here (R5): the facade expands them to the UTF-16 units of
//! the QML text. A character outside the BMP is one position (the C++ marks both its units).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::rc::Rc;

use brulion_dates::{Date, DateSpec, NameForm, UiLocale, format_human, month_name};
use brulion_index::{SharedPath, VaultIndex};
use brulion_markdown::inlinerenderer::{Callback, Palette, RenderContext};
use brulion_markdown::{
    BlockDocument, InlineRenderer, LinkKind, LinkPartTargetKind, ParsedNote, Value, extract_inline,
    find_tags, journal_link_title, mask_inline_code, page_look,
};
use brulion_text::{
    compare_names as text_compare_names, fold_key, fold_key_with_map, is_word_char, split_lines,
    unicode_regex, word_end_assertion, word_start_assertion,
};
use brulion_util::colors::{color_hex, parse_color};
use brulion_util::paths;
use brulion_util::strings::{utf16_cmp, utf16_len};
use brulion_util::unicode::{case_fold, nfc, to_lower};
use jiff::civil::{DateTime, Time};

use crate::host::ContentHost;

/// Strict "YYYY-MM-DD" → a date (`None` otherwise).
pub fn parse_iso_date(text: &str) -> Option<Date> {
    let b = text.as_bytes();
    if !text.is_ascii() || b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let digits = |r: std::ops::Range<usize>| -> Option<i32> {
        let part = &text[r];
        if part.bytes().all(|c| c.is_ascii_digit()) {
            part.parse().ok()
        } else {
            None
        }
    };
    let year = digits(0..4)?;
    let month = digits(5..7)?;
    let day = digits(8..10)?;
    if year == 0 {
        return None;
    }
    Date::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
    )
    .ok()
}

/// A date as "YYYY-MM-DD" (`isoDate`).
pub fn iso_date(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

/// The models' `today` property: `iso_today` when it is a valid date, else the workspace clock's.
pub fn effective_today(iso_today: &str, now: DateTime) -> Date {
    parse_iso_date(iso_today).unwrap_or_else(|| now.date())
}

// ---- rendering ---------------------------------------------------------------------------------------

/// The renderer's palette from a QML map of colours (keys as `BlockEditor.rendererPalette`:
/// `link`, `unresolved`, `muted`, `codeBackground`, `highlightBackground`, `<chip>Fg` /
/// `<chip>Bg`); missing or unreadable keys keep the light defaults.
pub fn palette_from_map(map: &BTreeMap<String, String>) -> Palette {
    let mut p = Palette::default();
    let get = |key: &str, fallback: &str| -> String {
        match map.get(key) {
            Some(text) => parse_color(text)
                .map(|c| color_hex(&c))
                .unwrap_or_else(|| fallback.to_string()),
            None => fallback.to_string(),
        }
    };
    p.link = get("link", &p.link);
    p.unresolved = get("unresolved", &p.unresolved);
    p.muted = get("muted", &p.muted);
    p.code_background = get("codeBackground", &p.code_background);
    p.highlight_background = get("highlightBackground", &p.highlight_background);
    let chip = |name: &str, c: &mut brulion_markdown::inlinerenderer::ChipColors| {
        c.foreground = get(&format!("{name}Fg"), &c.foreground);
        c.background = get(&format!("{name}Bg"), &c.background);
    };
    chip("tag", &mut p.tag);
    chip("due", &mut p.due);
    chip("overdue", &mut p.overdue);
    chip("scheduled", &mut p.scheduled);
    chip("reminder", &mut p.reminder);
    chip("alarm", &mut p.alarm);
    chip("recurrence", &mut p.recurrence);
    chip("done", &mut p.done);
    chip("neutral", &mut p.neutral);
    p
}

/// The text of the block with id `id` anywhere in the notebook.
pub fn block_text_by_id(index: &VaultIndex, id: &str) -> Option<String> {
    let r = index.block_by_id(id)?;
    let note = index.note(&r.path)?;
    note.blocks
        .get(r.block)
        .map(|b| b.text.as_str().to_string())
}

/// A render context resolving links and block references against `index`, seen from
/// `from_path`. The leading task marker is a clickable `task:toggle` glyph. `host` tells which
/// app icons exist (a page's `icon:`); without it every icon shows.
pub fn render_context<'a>(
    host: Option<&'a dyn ContentHost>,
    index: Option<&'a VaultIndex>,
    from_path: &str,
    today: Option<Date>,
    locale: UiLocale,
    palette: Palette,
) -> RenderContext<'a> {
    let mut ctx = RenderContext::default();
    if let Some(index) = index {
        let from: Rc<str> = Rc::from(from_path);
        {
            let from = from.clone();
            ctx.resolve_page = Some(Rc::new(move |target: &str| {
                index.resolve_link(target, &from).map(|p| p.to_string())
            }));
        }
        // A page's icon in front of links to it (docs/SYNTAX.md §4 "Page icon and cover").
        {
            let from = from.clone();
            ctx.page_icon = Some(Rc::new(move |target: &str| {
                let path = index.resolve_link(target, &from);
                let note = path.as_ref().and_then(|p| index.note(p));
                match note {
                    Some(n) => available_page_icon(host, page_look(&n.properties).icon),
                    None => brulion_markdown::PageIcon::default(),
                }
            }));
        }
        // [[Firma/Adam]]: every path part a link (docs/SYNTAX.md §2 "Path parts").
        {
            let from = from.clone();
            ctx.resolve_link_part = Some(Rc::new(move |target: &str, part: usize| {
                index
                    .resolve_link_part(target, part, &from)
                    .map(|p| p.kind)
                    .unwrap_or(LinkPartTargetKind::New)
            }));
        }
        ctx.block_text = Some(Rc::new(move |id: &str| block_text_by_id(index, id)));
        // [[Page#^id]]: the block of that page, else (moved) the notebook's block with the id.
        {
            let from = from.clone();
            ctx.linked_block_text = Some(Rc::new(move |target: &str, id: &str| {
                let path: Option<SharedPath> = if target.is_empty() {
                    Some(SharedPath::from(&*from))
                } else {
                    index.resolve_link(target, &from)
                };
                let note = path.as_ref().and_then(|p| index.note(p))?;
                if let Some(&i) = note.block_ids.get(id)
                    && let Some(b) = note.blocks.get(i)
                {
                    return Some(b.text.as_str().to_string());
                }
                block_text_by_id(index, id)
            }));
        }
    }
    ctx.today = today;
    ctx.locale = locale;
    ctx.palette = palette;
    ctx.task_checkbox = true;
    // [[2026-10-13]] shows as "Tue, Oct 13" (the note keeps the date as written).
    let config = index.map(|i| i.config().clone()).unwrap_or_default();
    let title: Callback<'a, Option<String>> = journal_link_title(&config, locale, today);
    ctx.link_title = Some(title);
    ctx
}

/// An app icon only when the host's build has it (`editor::availablePageIcon`).
pub fn available_page_icon(
    host: Option<&dyn ContentHost>,
    icon: brulion_markdown::PageIcon,
) -> brulion_markdown::PageIcon {
    if icon.kind == brulion_markdown::PageIconKind::App
        && host.is_some_and(|h| !h.has_app_icon(&icon.name))
    {
        return brulion_markdown::PageIcon::default();
    }
    icon
}

/// One block of an indexed note as escaped rich text (the block's own lines, not its
/// children): the body the editor shows rendered by `InlineRenderer::render_block`. "" when the
/// line holds no block.
pub fn render_block_at(content: &str, line: usize, context: &RenderContext<'_>) -> String {
    let doc = BlockDocument::new(content);
    let Some(i) = doc.index_at_line(line) else {
        return String::new();
    };
    let entry = doc.at(i);
    InlineRenderer::new(context.clone()).render_block(&entry.body, entry.kind)
}

/// Readable one-line text of inline Markdown (lists, accessibility): wiki links and embeds show
/// their display text or target ("Page › Heading" for a heading link), Markdown links their
/// text, block references the referenced text (via `index`, else "((id))"), emphasis and code
/// markers are dropped, whitespace collapsed. Tags stay ("#praca").
pub fn plain_text(markdown: &str, index: Option<&VaultIndex>) -> String {
    let scan = extract_inline(markdown, 0, 0);
    let mut out = String::new();
    let mut last = 0usize;
    for link in &scan.links {
        if link.from < last
            || link.to > markdown.len()
            || !markdown.is_char_boundary(link.from)
            || !markdown.is_char_boundary(link.to)
        {
            continue;
        }
        let shown: String = match link.kind {
            LinkKind::Wiki | LinkKind::Embed | LinkKind::Markdown => {
                let mut shown = link.display.trim().to_string();
                if shown.is_empty() {
                    shown = link.target.clone();
                    if link.kind != LinkKind::Markdown && !link.heading.is_empty() {
                        if !shown.is_empty() {
                            shown.push_str(" › ");
                        }
                        shown.push_str(&link.heading);
                    }
                }
                shown
            }
            LinkKind::BlockRef | LinkKind::BlockEmbed => {
                let id = if link.block_id.is_empty() {
                    &link.target
                } else {
                    &link.block_id
                };
                let mut shown = String::new();
                if let Some(index) = index
                    && let Some(text) = block_text_by_id(index, id)
                {
                    shown = brulion_qt::simplified(&text);
                }
                if shown.is_empty() {
                    shown = format!("(({id}))");
                }
                shown
            }
            LinkKind::Url => continue, // shown as written
        };
        out.push_str(&markdown[last..link.from]);
        out.push_str(&shown);
        last = link.to;
    }
    out.push_str(&markdown[last..]);
    static EMPHASIS: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let emphasis =
        EMPHASIS.get_or_init(|| regex::Regex::new(r"(\*\*|__|~~|==|`)").expect("a fixed pattern"));
    brulion_qt::simplified(&emphasis.replace_all(&out, ""))
}

/// Whitespace collapsed to single spaces, cut at `max` UTF-16 units with "…".
pub fn one_line(text: &str, max: usize) -> String {
    let mut out = brulion_qt::simplified(text);
    if max > 1 && utf16_len(&out) > max {
        out = format!("{}…", brulion_qt::left(&out, max - 1).trim());
    }
    out
}

// ---- search terms and highlighting -------------------------------------------------------------------

fn is_ascii_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r')
}

/// Words of a search query for highlighting: split on whitespace, quotes and search operators
/// removed, folded (lower case, no diacritics), empty and duplicate terms dropped, the longer
/// first.
pub fn search_terms(query: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let q = query.replace('"', " ");
    for part in q.split(is_ascii_space).filter(|p| !p.is_empty()) {
        // Search operators ("-wyklucz", "tag:") are not highlighted as typed.
        if part.starts_with('-') && part.len() > 1 {
            continue;
        }
        let colon = part.find(':');
        let word = match colon {
            Some(c) if c > 0 && c + 1 < part.len() => &part[c + 1..],
            _ => part,
        };
        let folded = fold_key(word);
        if !folded.chars().any(is_word_char) || out.contains(&folded) {
            continue;
        }
        out.push(folded);
    }
    // Longer terms first: "dom" must not hide the end of "domek".
    out.sort_by(|a, b| utf16_len(b).cmp(&utf16_len(a)));
    out
}

fn mark_chars(marks: &mut BTreeSet<usize>, text: &str, from: usize, to: usize) {
    if from >= to || to > text.len() || !text.is_char_boundary(from) || !text.is_char_boundary(to) {
        return;
    }
    for (i, _) in text[from..to].char_indices() {
        marks.insert(from + i);
    }
}

/// The positions (ascending byte offsets of the characters) of `text` that match `terms` (from
/// [`search_terms`]) at the start of a word, case- and diacritic-insensitively ("zol" marks
/// "Żół" in "Żółw"); with `word_start` false anywhere in a word (list filters).
pub fn match_positions(text: &str, terms: &[String], word_start: bool) -> Vec<usize> {
    if text.is_empty() || terms.is_empty() {
        return Vec::new();
    }
    let folded = fold_key_with_map(text);
    let f = &folded.text;
    let mut marks = BTreeSet::new();
    for term in terms {
        if term.is_empty() {
            continue;
        }
        let first = term.chars().next().unwrap_or(' ');
        let mut at = 0usize;
        while let Some(found) = f[at..].find(term.as_str()) {
            let pos = at + found;
            let before = f[..pos].chars().next_back();
            let at_word_start =
                !word_start || before.is_none_or(|c| !is_word_char(c)) || !is_word_char(first);
            if at_word_start {
                let from = folded.to_original(pos);
                let to = folded.to_original(pos + term.len());
                mark_chars(&mut marks, text, from, to);
            }
            // (One character on: a term may overlap itself.)
            at = pos + f[pos..].chars().next().map_or(1, char::len_utf8);
        }
    }
    marks.into_iter().collect()
}

/// Every folded term of `terms` occurs in `text` (case- and diacritic-insensitive substring).
pub fn contains_all(text: &str, terms: &[String]) -> bool {
    if terms.is_empty() {
        return true;
    }
    let folded = fold_key(text);
    terms.iter().all(|t| folded.contains(t.as_str()))
}

// ---- mentions ----------------------------------------------------------------------------------------

/// A case-insensitive, Unicode whole-word regex for a page name; whitespace inside the name
/// matches any run of whitespace (a mention may wrap or use a no-break space).
fn name_regex(name: &str) -> fancy_regex::Regex {
    let simple = brulion_qt::simplified(name);
    let escaped: Vec<String> = simple
        .split(' ')
        .filter(|w| !w.is_empty())
        .map(fancy_regex::escape)
        .map(|c| c.into_owned())
        .collect();
    unicode_regex(&format!(
        "(?i){}{}{}",
        word_start_assertion(),
        escaped.join("\\s+"),
        word_end_assertion()
    ))
}

/// Names longest first (ties by code units), trimmed, NFC, deduplicated case-insensitively;
/// names shorter than two characters are dropped (as the index does).
fn clean_names(names: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for raw in names {
        let n = brulion_qt::simplified(&nfc(raw));
        if utf16_len(&n) < 2 {
            continue;
        }
        let key = case_fold(&n);
        if !seen.insert(key) {
            continue;
        }
        out.push(n);
    }
    out.sort_by(|a, b| {
        let (la, lb) = (utf16_len(a), utf16_len(b));
        if la != lb {
            lb.cmp(&la)
        } else {
            utf16_cmp(a, b)
        }
    });
    out
}

/// Calls `found(from, to)` for the whole-word occurrences of `names` in `text`, longest name
/// first; `false` from it skips the rest of that name's occurrences.
fn for_each_mention(text: &str, names: &[String], mut found: impl FnMut(usize, usize) -> bool) {
    for name in clean_names(names) {
        let re = name_regex(&name);
        for m in re.find_iter(text) {
            let Ok(m) = m else { break };
            if !found(m.start(), m.end()) {
                break;
            }
        }
    }
}

/// The positions (byte offsets of the characters) of the whole-word, case-insensitive
/// occurrences of `names` (a page's title and aliases) — the mention in an unlinked reference's
/// excerpt.
pub fn mention_positions(text: &str, names: &[String]) -> Vec<usize> {
    let mut marks = BTreeSet::new();
    for_each_mention(text, names, |from, to| {
        mark_chars(&mut marks, text, from, to);
        true
    });
    marks.into_iter().collect()
}

/// A plain-text mention turned into a wiki link ([`link_mention`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MentionEdit {
    /// The new content (unchanged when nothing was found).
    pub content: String,
    /// The replaced range in the old content; `None` when nothing was found.
    pub from: Option<usize>,
    pub to: Option<usize>,
    /// The text that was linked, as written.
    pub mention: String,
    /// What replaced it ("[[Dom]]", "[[Projekty/Dom|dom]]").
    pub replacement: String,
}

impl MentionEdit {
    pub fn ok(&self) -> bool {
        self.from.is_some()
    }
}

/// Turns the first plain mention of one of `names` (title, aliases; whole words,
/// case-insensitive, longest name first at the same position) on line `line` (0-based; one out
/// of range finds nothing) of `content` into a wiki link. Never inside inline code, links,
/// URLs or tags. `link_for(mention)` gives the link text for the mention as written (default
/// `[[<mention>]]`). Everything else — other lines, line endings, the rest of the line — is kept
/// byte for byte.
pub fn link_mention(
    content: &str,
    line: i64,
    names: &[String],
    link_for: Option<&dyn Fn(&str) -> String>,
) -> MentionEdit {
    let mut edit = MentionEdit {
        content: content.to_string(),
        ..MentionEdit::default()
    };
    let lines = split_lines(content);
    let Ok(line) = usize::try_from(line) else {
        return edit;
    };
    let Some(l) = lines.get(line) else {
        return edit;
    };
    let line_text = l.text;

    // Where a mention may not be: inline code (and comments), links, URLs, tags.
    let mut masked = vec![false; line_text.len()];
    let code = mask_inline_code(line_text);
    for (i, (a, b)) in line_text.bytes().zip(code.bytes()).enumerate() {
        masked[i] = a != b;
    }
    let mut mask = |from: usize, to: usize| {
        let end = to.min(masked.len());
        for m in masked.iter_mut().take(end).skip(from) {
            *m = true;
        }
    };
    let scan = extract_inline(line_text, 0, 0);
    for link in &scan.links {
        mask(link.from, link.to);
    }
    for tag in find_tags(line_text) {
        mask(tag.from, tag.to);
    }
    let free = |from: usize, to: usize| masked[from..to].iter().all(|m| !m);

    let mut best: Option<(usize, usize)> = None;
    for_each_mention(line_text, names, |from, to| {
        if !free(from, to) {
            return true; // the name's next occurrence
        }
        // Earliest wins; names come longest first, so a later name at the same start is shorter.
        if best.is_none_or(|(b, _)| from < b) {
            best = Some((from, to));
        }
        false // a name's first free occurrence is its earliest
    });
    let Some((best_from, best_to)) = best else {
        return edit;
    };
    edit.mention = line_text[best_from..best_to].to_string();
    edit.replacement = match link_for {
        Some(f) => f(&edit.mention),
        None => format!("[[{}]]", edit.mention),
    };
    if edit.replacement.is_empty() {
        return edit;
    }
    let from = l.start + best_from;
    let to = l.start + best_to;
    edit.from = Some(from);
    edit.to = Some(to);
    edit.content = format!("{}{}{}", &content[..from], edit.replacement, &content[to..]);
    edit
}

/// The link a mention should become so that it resolves to `target` from `from_path`:
/// `[[<mention>]]` when that already resolves there, else `[[<target without .md>|<mention>]]`.
pub fn mention_link(
    index: Option<&VaultIndex>,
    mention: &str,
    target: &str,
    from_path: &str,
) -> String {
    if let Some(index) = index
        && index.resolve_link(mention, from_path).as_deref() == Some(target)
    {
        return format!("[[{mention}]]");
    }
    let name = paths::strip_markdown_extension(target);
    if name == mention {
        return format!("[[{mention}]]");
    }
    format!("[[{name}|{mention}]]")
}

// ---- sizes and times ---------------------------------------------------------------------------------

/// A number with `QLocale`'s group separator (English ",", Polish a no-break space) from 1000 on
/// and its decimal separator.
fn locale_number(value: f64, precision: usize, comma: bool) -> String {
    let text = brulion_qt::number_f(value, precision);
    let (int_part, frac) = match text.split_once('.') {
        Some((i, f)) => (i.to_string(), Some(f.to_string())),
        None => (text.clone(), None),
    };
    let (sign, digits) = match int_part.strip_prefix('-') {
        Some(d) => ("-", d.to_string()),
        None => ("", int_part.clone()),
    };
    let group = if comma { "\u{a0}" } else { "," };
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push_str(group);
        }
        grouped.push(c);
    }
    let mut out = format!("{sign}{grouped}");
    if let Some(f) = frac {
        out.push(if comma { ',' } else { '.' });
        out.push_str(&f);
    }
    out
}

/// "512 B", "1,2 kB", "3,4 MB" (a decimal comma in every language but English).
pub fn human_size(bytes: i64, locale: UiLocale) -> String {
    let comma = locale != UiLocale::English;
    if bytes < 1024 {
        return format!("{} B", bytes.max(0));
    }
    if bytes < 1024 * 1024 {
        let precision = if bytes < 10 * 1024 { 1 } else { 0 };
        return format!(
            "{} kB",
            locale_number(bytes as f64 / 1024.0, precision, comma)
        );
    }
    format!(
        "{} MB",
        locale_number(bytes as f64 / (1024.0 * 1024.0), 1, comma)
    )
}

/// A file time (`ms` since the epoch; `local` its local wall-clock time) for lists: "today
/// 09:12", "yesterday 18:00", "Fri, Oct 17", "Oct 17, 2025" — `format_human` relative to `today`.
/// "" for 0.
pub fn human_time(
    ms: i64,
    local: Option<DateTime>,
    today: Option<Date>,
    locale: UiLocale,
) -> String {
    if ms <= 0 {
        return String::new();
    }
    let Some(t) = local else {
        return String::new();
    };
    let time = Time::new(t.hour(), t.minute(), 0, 0).ok();
    format_human(&DateSpec::new(t.date(), time), locale, today)
}

/// How long ago, as short as a list row's corner allows: "now" (under a minute), "5 min",
/// "3 h", "2 d" (under a week), "Oct 17" (this year), "Oct 17, 2025" — Polish "teraz", "5 min",
/// "3 godz.", "2 dni", "17 paź"; German "jetzt", "5 Min.", "3 Std.", "2 T.", "17. Okt.". A time
/// after `now` (another device's clock) is "now". "" for 0.
pub fn short_age(
    ms: i64,
    now_ms: i64,
    now: DateTime,
    local_of: &dyn Fn(i64) -> Option<DateTime>,
    locale: UiLocale,
) -> String {
    if ms <= 0 {
        return String::new();
    }
    let minutes = ((now_ms - ms) / 60_000).max(0);
    if minutes < 1 {
        return match locale {
            UiLocale::Polish => "teraz",
            UiLocale::German => "jetzt",
            UiLocale::English => "now",
        }
        .to_string();
    }
    if minutes < 60 {
        return if locale == UiLocale::German {
            format!("{minutes} Min.")
        } else {
            format!("{minutes} min")
        };
    }
    let hours = minutes / 60;
    if hours < 24 {
        return match locale {
            UiLocale::Polish => format!("{hours} godz."),
            UiLocale::German => format!("{hours} Std."),
            UiLocale::English => format!("{hours} h"),
        };
    }
    let days = hours / 24;
    if days < 7 {
        return match locale {
            UiLocale::Polish if days == 1 => "1 dzień".to_string(),
            UiLocale::Polish => format!("{days} dni"),
            UiLocale::German => format!("{days} T."),
            UiLocale::English => format!("{days} d"),
        };
    }
    let Some(d) = local_of(ms).map(|t| t.date()) else {
        return String::new();
    };
    let month = month_name(i64::from(d.month()), locale, NameForm::Short);
    let day = d.day();
    let mut text = match locale {
        UiLocale::English => format!("{month} {day}"),
        UiLocale::German => format!("{day}. {month}"),
        UiLocale::Polish => format!("{day} {month}"),
    };
    if d.year() != now.date().year() {
        let year = d.year();
        text.push_str(&if locale == UiLocale::English {
            format!(", {year}")
        } else {
            format!(" {year}")
        });
    }
    text
}

// ---- tags and names ----------------------------------------------------------------------------------

/// The canonical tag key: trimmed, without a leading '#' (or "#[[…]]" brackets), NFC, lower
/// case ("#Praca" → "praca").
pub fn normalize_tag(tag: &str) -> String {
    let mut t = tag.trim();
    t = t.strip_prefix('#').unwrap_or(t);
    if t.starts_with("[[") && t.ends_with("]]") && t.len() >= 4 {
        t = &t[2..t.len() - 2];
    }
    to_lower(&nfc(t.trim()))
}

/// Tags given to the page itself (frontmatter `tags:` / `tag:`, Logseq `tags::` page
/// properties), as canonical keys in the order written — not the tags of its blocks.
pub fn page_tags(note: &ParsedNote) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |value: Option<&Value>| {
        let Some(value) = value else { return };
        let names: Vec<String> = match value {
            Value::StringList(list) => list.clone(),
            Value::List(items) => items.iter().map(Value::to_qstring).collect(),
            Value::Null => return,
            other => other.to_qstring().split(',').map(str::to_string).collect(),
        };
        for n in names {
            let key = normalize_tag(&n);
            if !key.is_empty() && !out.contains(&key) {
                out.push(key);
            }
        }
    };
    for k in ["tags", "tag"] {
        add(note.frontmatter.get(k));
        add(note.properties.get(k));
    }
    out
}

/// A case-insensitive comparison of names in Polish alphabetical order with digit runs by
/// value, then code units so the order is total (`text::compareNames`).
pub fn compare_names(a: &str, b: &str) -> Ordering {
    text_compare_names(a, b)
}
