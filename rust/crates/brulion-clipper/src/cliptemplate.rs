//! The templates of clips (`cliptemplate.h`, docs/CLIPPER.md "Templates", docs/TEMPLATES.md): the
//! built-in ones (in the style of Brulion, Obsidian's Web Clipper, Joplin, and a short link for
//! the journal) and filling a template with a clip's values. The variables of every template
//! (`{{date}}`, `{{date:FORMAT}}`, `{{time}}`, `{{weekday}}`, `{{month}}`, `{{week}}`,
//! `{{cursor}}`) work as in `brulion_markdown::apply_template`; a clip adds `{{title}}`,
//! `{{url}}`, `{{domain}}`, `{{site}}`, `{{author}}`, `{{published}}` / `{{published:FORMAT}}`,
//! `{{description}}`, `{{content}}`, `{{selection}}` (both also `:quote` and `:text`), `{{tags}}`,
//! `{{image}}` and `{{screenshot}}`. Values are put in as data, never read as a template again;
//! where they go decides their form (YAML in the frontmatter, `key:: value` properties, Markdown
//! in the text).
//!
//! The patterns are `QRegularExpression`'s without UCP: `\s` and `\d` are ASCII's, written out.

use std::sync::LazyLock;

use brulion_dates::UiLocale;
use brulion_dates::qt_format::QtLocale;
use brulion_io::htmlmarkdown::escape_markdown_text;
use brulion_markdown::{TemplateVars, apply_template, format_date_time};
use brulion_qt::{
    IsoDateTime, date_from_iso, date_time_from_iso, date_time_from_rfc2822, time_from_hh_mm,
    time_from_hh_mm_ss,
};
use brulion_util::unicode::{eq_ignore_case, to_lower};
use jiff::civil::{DateTime, date};
use regex::Regex;

use crate::request::tag_text;

/// `\s` of a `QRegularExpression` without UCP.
const WS: &str = r"[ \t\n\x0B\x0C\r]";
/// The same, to be put inside another class.
const WS_IN: &str = r" \t\n\x0B\x0C\r";

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid pattern")
}

/// A template of the built-in set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinTemplate {
    /// "brulion", "obsidian", "joplin", "link".
    pub id: &'static str,
    /// English, for the translations (`brulion::clipper`'s context in the catalogs).
    pub name: &'static str,
    pub text: &'static str,
}

const BUILTIN_TEMPLATES: [BuiltinTemplate; 4] = [
    BuiltinTemplate {
        id: "brulion",
        name: "Brulion",
        text: "---\nsource: {{url}}\nauthor: {{author}}\npublished: {{published}}\nclipped: {{date}} {{time}}\ntags: {{tags}}\n---\n\n{{content}}\n",
    },
    BuiltinTemplate {
        id: "obsidian",
        name: "Obsidian Web Clipper",
        text: "---\ntitle: \"{{title}}\"\nsource: \"{{url}}\"\nauthor:\n  - \"[[{{author}}]]\"\npublished: {{published}}\ncreated: {{date}}\ndescription: \"{{description}}\"\ntags:\n  - \"clippings\"\n  - \"{{tags}}\"\n---\n{{content}}\n",
    },
    BuiltinTemplate {
        id: "joplin",
        name: "Joplin",
        text: "---\ntitle: {{title}}\nsource: {{url}}\nauthor: {{author}}\ncreated: {{date:yyyy-MM-dd HH:mm}}\ntags: {{tags}}\n---\n\n{{content}}\n",
    },
    BuiltinTemplate {
        id: "link",
        name: "Link and selection",
        text: "[{{title}}]({{url}}) {{tags}}\n{{selection:quote}}\n",
    },
];

/// The built-in templates, the default one first.
pub fn builtin_templates() -> &'static [BuiltinTemplate] {
    &BUILTIN_TEMPLATES
}

/// The built-in template `id` (letter case aside).
pub fn builtin_template(id: &str) -> Option<&'static BuiltinTemplate> {
    BUILTIN_TEMPLATES.iter().find(|t| eq_ignore_case(id, t.id))
}

/// The template a place starts with: "brulion" for a new page, "link" for the journal and a
/// heading's section.
pub fn default_template_for(new_page: bool) -> &'static str {
    if new_page { "brulion" } else { "link" }
}

/// A clip's values for a template. Text values are plain text (escaped for Markdown where the
/// template's text needs it); `content` and `selection` are Markdown; `image` and `screenshot`
/// Markdown of a picture (an embed), or "".
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClipValues {
    pub title: String,
    pub url: String,
    /// The URL's host without "www.".
    pub domain: String,
    /// The site's name, else `domain`.
    pub site: String,
    pub author: String,
    /// As the page gives it.
    pub published: String,
    pub description: String,
    /// Markdown.
    pub content: String,
    /// Plain text of the content.
    pub content_text: String,
    /// Markdown.
    pub selection: String,
    /// Plain text of the selection.
    pub selection_text: String,
    /// Without '#'.
    pub tags: Vec<String>,
    /// Markdown of the page's picture.
    pub image: String,
    /// Markdown of the screenshot.
    pub screenshot: String,
}

/// When and in which language a template is filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemplateFill {
    /// Local date and time of the clip.
    pub now: DateTime,
    pub locale: UiLocale,
}

/// Where a placeholder stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    Body,
    Yaml,
    Property,
}

/// A variable's value for one placeholder.
#[derive(Default)]
struct Value {
    text: String,
    /// Tags.
    list: Vec<String>,
    is_list: bool,
    /// Markdown already (content, selection, pictures): never escaped.
    markdown: bool,
    /// `{{url}}`: kept as a URL.
    url: bool,
}

impl Value {
    fn is_empty(&self) -> bool {
        if self.is_list {
            self.list.is_empty()
        } else {
            self.text.is_empty()
        }
    }

    fn plain(text: &str) -> Value {
        Value {
            text: text.to_owned(),
            ..Value::default()
        }
    }

    fn md(text: &str) -> Value {
        Value {
            text: text.to_owned(),
            markdown: true,
            ..Value::default()
        }
    }
}

fn qt_locale_of(locale: UiLocale) -> QtLocale {
    if locale == UiLocale::Polish {
        QtLocale::Polish
    } else {
        QtLocale::C
    }
}

/// The value of `{{name:arg}}`, or `None` for a variable no template knows (kept as written).
fn resolve(
    placeholder: &str,
    name: &str,
    arg: &str,
    v: &ClipValues,
    fill: &TemplateFill,
) -> Option<Value> {
    let text_form = |markdown: &str, text: &str| -> Option<Value> {
        if arg.is_empty() {
            Some(Value::md(markdown))
        } else if eq_ignore_case(arg, "quote") {
            Some(Value::md(&as_quote(markdown)))
        } else if eq_ignore_case(arg, "text") {
            Some(Value::plain(text))
        } else {
            None
        }
    };
    match name {
        "title" => return Some(Value::plain(&v.title)),
        "url" => {
            return Some(Value {
                text: v.url.clone(),
                url: true,
                ..Value::default()
            });
        }
        "domain" => return Some(Value::plain(&v.domain)),
        "site" => {
            return Some(Value::plain(if v.site.is_empty() {
                &v.domain
            } else {
                &v.site
            }));
        }
        "author" => return Some(Value::plain(&v.author)),
        "description" => return Some(Value::plain(&v.description)),
        "published" => {
            let Some(when) = parse_published(&v.published) else {
                return Some(Value::plain(&v.published));
            };
            let format = if arg.is_empty() { "yyyy-MM-dd" } else { arg };
            return Some(Value::plain(&format_date_time(
                when,
                format,
                qt_locale_of(fill.locale),
            )));
        }
        "content" => return text_form(&v.content, &v.content_text),
        "selection" => return text_form(&v.selection, &v.selection_text),
        "tags" => {
            return Some(Value {
                list: v.tags.clone(),
                is_list: true,
                ..Value::default()
            });
        }
        "image" => return Some(Value::md(&v.image)),
        "screenshot" => return Some(Value::md(&v.screenshot)),
        _ => {}
    }
    // The variables of every template: {{date}}, {{time}}, {{weekday}}, … ({{cursor}} is removed).
    let vars = TemplateVars {
        now: fill.now,
        title: &v.title,
        locale: fill.locale,
        end: None,
        variable: None,
    };
    let filled = apply_template(placeholder, &vars).text;
    if filled == placeholder {
        return None;
    }
    Some(Value::plain(&filled))
}

fn one_line(text: &str) -> String {
    static BREAKS: LazyLock<Regex> = LazyLock::new(|| re(r"[\r\n\t]+"));
    BREAKS.replace_all(text, " ").trim().to_owned()
}

/// A double-quoted YAML (JSON) string.
fn yaml_quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Would a YAML reader (also YAML 1.1) read the plain scalar `s` as anything but this text?
fn needs_yaml_quotes(s: &str, flow_item: bool) -> bool {
    static SPECIAL: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i)^(?:true|false|yes|no|on|off|y|n|null|~)$"));
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)^(?:[-+]?(?:[0-9][0-9_]*(?:\.[0-9]*)?|\.[0-9]+)(?:e[-+]?[0-9]+)?|0x[0-9a-f_]+|0o?[0-7_]+|[-+]?\.(?:inf|nan)|[-+]?[0-9]+(?::[0-5]?[0-9])+(?:\.[0-9]*)?)$",
        )
    });
    let Some(first) = s.chars().next() else {
        return false;
    };
    if s != s.trim() {
        return true;
    }
    if "-?:,[]{}#&*!|>'\"%@`".contains(first) {
        return true;
    }
    if s.contains(": ") || s.ends_with(':') || s.contains(" #") {
        return true;
    }
    if flow_item && s.contains([',', '[', ']', '{', '}']) {
        return true;
    }
    SPECIAL.is_match(s) || NUMBER.is_match(s)
}

fn yaml_scalar(s: &str, flow_item: bool) -> String {
    if needs_yaml_quotes(s, flow_item) {
        yaml_quoted(s)
    } else {
        s.to_owned()
    }
}

/// `text` escaped for the inside of quotes of `quote` ('"' or '\'').
fn escaped_for_quotes(text: &str, quote: char) -> String {
    if quote == '\'' {
        return text.replace('\'', "''");
    }
    let quoted = yaml_quoted(text);
    quoted[1..quoted.len() - 1].to_owned()
}

/// `url` for Markdown text: what would end a link's destination or start other syntax around it
/// is percent-encoded (a URL stays the same address).
fn markdown_url(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for c in url.chars() {
        match c {
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '[' => out.push_str("%5B"),
            ']' => out.push_str("%5D"),
            '`' => out.push_str("%60"),
            '"' => out.push_str("%22"),
            '\\' => out.push_str("%5C"),
            '|' => out.push_str("%7C"),
            ' ' => out.push_str("%20"),
            c => out.push(c),
        }
    }
    out
}

/// One piece of a template line.
struct Piece {
    /// Text before the placeholder (or the rest of the line).
    literal: String,
    /// "" for the last piece.
    placeholder: String,
    name: String,
    arg: String,
}

fn split_line(line: &str) -> Vec<Piece> {
    // The same placeholders as `apply_template`.
    static PLACEHOLDER: LazyLock<Regex> =
        LazyLock::new(|| re(r"\{\{[ \t]*([A-Za-z]+)[ \t]*(?::([^}\r\n]*))?\}\}"));
    let mut pieces = Vec::new();
    let mut last = 0;
    for m in PLACEHOLDER.captures_iter(line) {
        let whole = m.get(0).expect("group 0");
        pieces.push(Piece {
            literal: line[last..whole.start()].to_owned(),
            placeholder: whole.as_str().to_owned(),
            name: to_lower(&m[1]),
            arg: m.get(2).map_or("", |a| a.as_str()).trim().to_owned(),
        });
        last = whole.end();
    }
    pieces.push(Piece {
        literal: line[last..].to_owned(),
        placeholder: String::new(),
        name: String::new(),
        arg: String::new(),
    });
    pieces
}

fn has_placeholder(pieces: &[Piece]) -> bool {
    pieces.len() > 1
}

/// The literal text of a line apart from its placeholders.
fn literals_of(pieces: &[Piece]) -> String {
    pieces.iter().map(|p| p.literal.as_str()).collect()
}

#[derive(Default)]
struct LineOut {
    /// What the template line became (several for a multi-line value or tags).
    lines: Vec<String>,
    removed: bool,
}

fn tags_text(tags: &[String], separator: &str) -> String {
    tags.iter()
        .map(|t| tag_text(t))
        .collect::<Vec<_>>()
        .join(separator)
}

// ---- the text (Markdown) -----------------------------------------------------------------------

fn fill_body(pieces: &[Piece], v: &ClipValues, fill: &TemplateFill) -> LineOut {
    let mut out = LineOut::default();
    let mut line = String::new();
    let mut any_value = false;
    let mut all_empty = true;
    // The line's last variable gave nothing.
    let mut last_empty = false;
    for p in pieces {
        line.push_str(&p.literal);
        if p.placeholder.is_empty() {
            break;
        }
        let Some(value) = resolve(&p.placeholder, &p.name, &p.arg, v, fill) else {
            line.push_str(&p.placeholder);
            all_empty = false;
            last_empty = false;
            continue;
        };
        any_value = true;
        if !value.is_empty() {
            all_empty = false;
        }
        last_empty = value.is_empty();
        let at_line_start = line.trim().is_empty();
        let mut text = if value.is_list {
            tags_text(&value.list, " ")
        } else if value.url {
            markdown_url(&value.text)
        } else if value.markdown {
            value.text.clone()
        } else {
            escape_markdown_text(&value.text, at_line_start, true)
        };
        // A value of several lines continues with the indentation its line has.
        if text.contains('\n') {
            let indent = if at_line_start { line.as_str() } else { "" };
            let parts: Vec<String> = text
                .split('\n')
                .enumerate()
                .map(|(i, part)| {
                    if i > 0 && !part.is_empty() {
                        format!("{indent}{part}")
                    } else {
                        part.to_owned()
                    }
                })
                .collect();
            text = parts.join("\n");
        }
        line.push_str(&text);
    }
    if any_value && all_empty && literals_of(pieces).trim().is_empty() {
        out.removed = true;
        return out;
    }
    // "[{{title}}]({{url}}) {{tags}}" without tags: no blank at the end.
    if last_empty && pieces.last().is_some_and(|p| p.literal.trim().is_empty()) {
        while line.ends_with([' ', '\t']) {
            line.pop();
        }
    }
    out.lines = line.split('\n').map(str::to_owned).collect();
    out
}

// ---- `key:: value` lines -----------------------------------------------------------------------

fn fill_property(pieces: &[Piece], v: &ClipValues, fill: &TemplateFill) -> LineOut {
    static KEY_ONLY: LazyLock<Regex> =
        LazyLock::new(|| re(&format!(r"^{WS}*[A-Za-z0-9_-]+::{WS}*$")));
    let mut out = LineOut::default();
    let mut line = String::new();
    let mut all_empty = true;
    for p in pieces {
        line.push_str(&p.literal);
        if p.placeholder.is_empty() {
            break;
        }
        let Some(value) = resolve(&p.placeholder, &p.name, &p.arg, v, fill) else {
            line.push_str(&p.placeholder);
            all_empty = false;
            continue;
        };
        if !value.is_empty() {
            all_empty = false;
        }
        if value.is_list {
            line.push_str(&tags_text(&value.list, ", "));
        } else {
            line.push_str(&one_line(&value.text));
        }
    }
    // "source:: {{url}}" without a URL: no property at all.
    if all_empty && KEY_ONLY.is_match(&line) {
        out.removed = true;
        return out;
    }
    out.lines.push(line);
    out
}

// ---- YAML frontmatter --------------------------------------------------------------------------

/// The quote ('"', '\'' or none) each placeholder of a YAML line stands in.
fn quotes_of(pieces: &[Piece]) -> Vec<Option<char>> {
    let mut quotes = Vec::new();
    let mut open: Option<char> = None;
    for p in pieces {
        let chars: Vec<char> = p.literal.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            match open {
                None => {
                    if c == '"' || c == '\'' {
                        open = Some(c);
                    }
                }
                Some('"') if c == '\\' => i += 1,
                Some(q) if c == q => {
                    if q == '\'' && chars.get(i + 1) == Some(&'\'') {
                        i += 1;
                    } else {
                        open = None;
                    }
                }
                Some(_) => {}
            }
            i += 1;
        }
        if !p.placeholder.is_empty() {
            quotes.push(open);
        }
    }
    quotes
}

/// The byte offset of the `units`-th UTF-16 unit of `s` (inside a surrogate pair: its start),
/// at most `s.len()`.
fn byte_at_unit(s: &str, units: usize) -> usize {
    let mut seen = 0;
    for (byte, c) in s.char_indices() {
        if seen + c.len_utf16() > units {
            return byte;
        }
        seen += c.len_utf16();
    }
    s.len()
}

fn fill_yaml(pieces: &[Piece], v: &ClipValues, fill: &TemplateFill) -> LineOut {
    static ITEM_START: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^({WS}*-{WS}+)")));
    static KEY_START: LazyLock<Regex> = LazyLock::new(|| {
        re(&format!(
            r#"^({WS}*[^ \t\n\x0B\x0C\r#:"'\-][^:]*:)(?:{WS}+|\z)"#
        ))
    });
    static ONLY_QUOTES: LazyLock<Regex> = LazyLock::new(|| re(&format!(r#"^["'{WS_IN}]*$"#)));
    static EMPTY_VALUE: LazyLock<Regex> = LazyLock::new(|| re(&format!(r#"^[{WS_IN}"'\[\]#-]*$"#)));
    let mut out = LineOut::default();
    let quotes = quotes_of(pieces);
    let literals = literals_of(pieces);

    // A `- {{tags}}` item (quoted or not): one item per tag.
    let placeholders = pieces.len() - 1;
    if placeholders == 1
        && pieces[0].name == "tags"
        && let Some(start) = ITEM_START.captures(&pieces[0].literal)
    {
        let before = &pieces[0].literal;
        let after = &pieces[pieces.len() - 1].literal;
        let rest = format!("{}{after}", &before[start[1].len()..]);
        if ONLY_QUOTES.is_match(&rest) {
            let quote = quotes[0];
            for tag in &v.tags {
                out.lines.push(match quote {
                    None => format!("{before}{}{after}", yaml_scalar(tag, false)),
                    Some(q) => format!("{before}{}{after}", escaped_for_quotes(tag, q)),
                });
            }
            out.removed = out.lines.is_empty();
            return out;
        }
    }

    let mut line = String::new();
    let mut any_bare = false;
    let mut all_empty = true;
    let mut any_value = false;
    for (i, p) in pieces.iter().enumerate() {
        line.push_str(&p.literal);
        if p.placeholder.is_empty() {
            break;
        }
        let Some(value) = resolve(&p.placeholder, &p.name, &p.arg, v, fill) else {
            line.push_str(&p.placeholder);
            all_empty = false;
            continue;
        };
        any_value = true;
        if !value.is_empty() {
            all_empty = false;
        }
        let quote = quotes[i];
        if value.is_list {
            match quote {
                None => {
                    // `tags: {{tags}}`: a flow list (already YAML: never quoted as a whole).
                    let items: Vec<String> =
                        value.list.iter().map(|t| yaml_scalar(t, true)).collect();
                    line.push_str(&format!("[{}]", items.join(", ")));
                }
                Some(q) => line.push_str(&escaped_for_quotes(&value.list.join(", "), q)),
            }
            continue;
        }
        let text = one_line(&value.text);
        match quote {
            None => {
                any_bare = true;
                line.push_str(&text);
            }
            Some(q) => line.push_str(&escaped_for_quotes(&text, q)),
        }
    }

    // What the line's value is: after "key:" or "- ".
    let value_start: Option<usize> = if let Some(m) = ITEM_START.captures(&line) {
        Some(m[1].len())
    } else {
        KEY_START.find(&line).map(|m| m.end())
    };

    if any_value && all_empty {
        // "author: {{author}}", `- "[[{{author}}]]"` without an author: no entry at all. (The
        // C++ cuts the literals at the value's start counted in the filled line.)
        let literal_value = match value_start {
            Some(start) => {
                let units = brulion_util::strings::utf16_len(&line[..start]);
                &literals[byte_at_unit(&literals, units)..]
            }
            None => literals.as_str(),
        };
        if value_start.is_some() && EMPTY_VALUE.is_match(literal_value) {
            out.removed = true;
            return out;
        }
    }
    // A bare value that YAML would read as something else is quoted as a whole — when the
    // template wrote no quotes of its own there.
    let literal_quotes = literals.contains(['"', '\'']);
    if any_bare
        && !literal_quotes
        && let Some(start) = value_start
    {
        let value = line[start..].trim();
        if (!value.starts_with('[') || !value.ends_with(']')) && needs_yaml_quotes(value, false) {
            line = format!("{}{}", &line[..start], yaml_quoted(value));
        }
    }
    out.lines.push(line);
    out
}

fn is_delimiter(line: &str, closing: bool) -> bool {
    let t = line.trim();
    t == "---" || (closing && t == "...")
}

/// `markdown` as a quote: "> " before every line (">" alone for a blank one).
pub fn as_quote(markdown: &str) -> String {
    if markdown.is_empty() {
        return String::new();
    }
    let mut lines: Vec<&str> = markdown.split('\n').collect();
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    lines
        .iter()
        .map(|l| {
            if l.is_empty() {
                ">".to_owned()
            } else {
                format!("> {l}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn civil(d: IsoDateTime) -> Option<DateTime> {
    let year = i16::try_from(d.year).ok()?;
    DateTime::new(
        year,
        d.month as i8,
        d.day as i8,
        d.hour as i8,
        d.minute as i8,
        d.second as i8,
        i32::from(d.msec) * 1_000_000,
    )
    .ok()
}

/// The date a page gives as its publication date ("2026-11-19", "2026-11-19T08:00:00+01:00", RFC
/// 2822 "Thu, 19 Nov 2026 08:00:00 GMT"): the date and time as written on the page (never moved
/// through UTC), or `None`.
pub fn parse_published(raw: &str) -> Option<DateTime> {
    static ISO_START: LazyLock<Regex> = LazyLock::new(|| {
        re(r"^([0-9]{4}-[0-9]{2}-[0-9]{2})(?:[T ]([0-9]{2}:[0-9]{2}(?::[0-9]{2})?))?")
    });
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    // (`Qt::ISODateWithMs` reads what `Qt::ISODate` does.)
    if let Some(dt) = date_time_from_iso(text)
        .and_then(civil)
        .or_else(|| date_time_from_rfc2822(text).and_then(civil))
    {
        return Some(dt); // in its own offset: the time as the page wrote it
    }
    // "2026-11-19 08:00", "2026-11-19T08:00:00.000+0100" (no colon in the offset), a date alone.
    let m = ISO_START.captures(text)?;
    let (year, month, day) = date_from_iso(&m[1])?;
    let day_start = date(year as i16, month as i8, day as i8);
    let (hour, minute, second) = match m.get(2).map(|t| t.as_str()) {
        None => (0, 0, 0),
        Some(t) => time_from_hh_mm_ss(t)
            .or_else(|| time_from_hh_mm(t).map(|(h, mi)| (h, mi, 0)))
            .unwrap_or((0, 0, 0)),
    };
    Some(day_start.at(hour as i8, minute as i8, second as i8, 0))
}

/// Fill `tpl` with `values`. Rules (docs/CLIPPER.md "Templates"):
///
/// * in a YAML frontmatter at the template's start a value inside quotes is escaped for them, a
///   bare value is quoted when YAML would read it differently (a URL, "a: b", "yes", "12"), line
///   breaks become spaces, `{{tags}}` alone is a flow list `[a, "b c"]` and a `- {{tags}}` item
///   one item per tag; a key or item whose variables are all empty (and nothing else written) is
///   left out;
/// * in `key:: value` lines values are one line, `{{tags}}` is `#a, #[[b c]]`, and an empty one
///   is left out;
/// * elsewhere plain-text values are escaped for Markdown, `{{url}}` keeps link syntax intact,
///   `{{tags}}` is `#a #[[b c]]`, a multi-line value continues with its line's indentation, and a
///   line holding only variables that are all empty is left out (with one blank line of two
///   around it);
/// * unknown variables stay as written; nothing a value holds is filled again.
pub fn fill_clip_template(tpl: &str, values: &ClipValues, fill: &TemplateFill) -> String {
    static PROPERTY: LazyLock<Regex> =
        LazyLock::new(|| re(&format!(r"^{WS}*[A-Za-z0-9_-]+::(?:{WS}|\z)")));
    static KEY_NO_VALUE: LazyLock<Regex> =
        LazyLock::new(|| re(&format!(r#"^([^ \t\n\x0B\x0C\r#:"'\-][^:]*):{WS}*$"#)));
    let mut tpl = tpl.replace('\r', "");
    if tpl.starts_with('\u{feff}') {
        tpl.remove(0);
    }
    let lines: Vec<&str> = tpl.split('\n').collect();
    // The frontmatter: "---" on the first line to the next "---" (or "...").
    let mut fm_end: Option<usize> = None;
    if is_delimiter(lines[0], false) {
        fm_end = (1..lines.len()).find(|&i| is_delimiter(lines[i], true));
    }

    let mut out: Vec<String> = Vec::new();
    // Per output line in the frontmatter: items under it were removed.
    let mut removed_items: Vec<bool> = Vec::new();
    let mut last_was_blank = false;
    let mut skip_blank = false;
    for (i, line) in lines.iter().enumerate() {
        let in_frontmatter = fm_end.is_some_and(|end| i > 0 && i < end);
        let pieces = split_line(line);
        if !has_placeholder(&pieces) {
            if line.trim().is_empty() && skip_blank {
                skip_blank = false;
                continue;
            }
            skip_blank = false;
            out.push((*line).to_owned());
            removed_items.push(false);
            last_was_blank = line.trim().is_empty();
            continue;
        }
        skip_blank = false;
        let context = if in_frontmatter {
            Context::Yaml
        } else if PROPERTY.is_match(line) {
            Context::Property
        } else {
            Context::Body
        };
        let filled = match context {
            Context::Yaml => fill_yaml(&pieces, values, fill),
            Context::Property => fill_property(&pieces, values, fill),
            Context::Body => fill_body(&pieces, values, fill),
        };
        if filled.removed {
            if in_frontmatter && let Some(last) = removed_items.last_mut() {
                *last = true;
            }
            // One blank line of the two around a line left out.
            if last_was_blank || out.is_empty() {
                skip_blank = true;
            }
            continue;
        }
        for l in filled.lines {
            out.push(l);
            removed_items.push(false);
        }
        last_was_blank = out.last().is_some_and(|l| l.trim().is_empty());
    }

    // A frontmatter key whose items were all left out ("author:" without an author) goes too.
    if fm_end.is_some()
        && let Some(mut end) = (1..out.len()).find(|&i| is_delimiter(&out[i], true))
    {
        for i in (1..end).rev() {
            if !KEY_NO_VALUE.is_match(&out[i]) {
                continue;
            }
            let has_items = i + 1 < end && out[i + 1].starts_with(' ');
            // Removed items were recorded on the key line or on items before them.
            let mut lost_items = removed_items[i];
            let mut j = i + 1;
            while j < end && !lost_items && out[j].starts_with(' ') {
                lost_items = removed_items[j];
                j += 1;
            }
            if !has_items && lost_items {
                out.remove(i);
                removed_items.remove(i);
                end -= 1;
            }
        }
    }
    while out.first().is_some_and(|l| l.trim().is_empty()) {
        out.remove(0);
    }
    let mut result = out.join("\n");
    while result.ends_with(['\n', ' ']) {
        result.pop();
    }
    if result.is_empty() {
        result
    } else {
        result + "\n"
    }
}

/// `markdown` (a filled template) as the text of one block for a journal or a heading's section:
/// a YAML frontmatter at its start becomes `key:: value` properties after the first line of the
/// rest (lists joined with ", ", tags as `#tag`). Text without frontmatter stays as it is.
pub fn frontmatter_as_block_properties(markdown: &str) -> String {
    static KEY_LINE: LazyLock<Regex> =
        LazyLock::new(|| re(&format!(r"^([A-Za-z0-9_-]+){WS}*:(?:{WS}+(.*))?$")));
    static ITEM_LINE: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^{WS}+-{WS}+(.*)$")));
    let lines: Vec<&str> = markdown.split('\n').collect();
    if !is_delimiter(lines[0], false) {
        return markdown.to_owned();
    }
    let Some(end) = (1..lines.len()).find(|&i| is_delimiter(lines[i], true)) else {
        return markdown.to_owned();
    };
    let unquote = |s: &str| -> String {
        let s = s.trim();
        if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
            s[1..s.len() - 1]
                .replace("\\\"", "\"")
                .replace("\\\\", "\\")
        } else if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
            s[1..s.len() - 1].replace("''", "'")
        } else {
            s.to_owned()
        }
    };
    let mut properties: Vec<String> = Vec::new();
    let mut key = String::new();
    let mut items: Vec<String> = Vec::new();
    let flush = |key: &mut String, items: &mut Vec<String>, properties: &mut Vec<String>| {
        if key.is_empty() {
            return;
        }
        let tags = eq_ignore_case(key, "tags") || eq_ignore_case(key, "tag");
        let mut values = Vec::new();
        for item in items.iter() {
            let value = one_line(&unquote(item));
            if !value.is_empty() {
                values.push(if tags { tag_text(&value) } else { value });
            }
        }
        if !values.is_empty() {
            properties.push(format!("{}:: {}", to_lower(key), values.join(", ")));
        }
        key.clear();
        items.clear();
    };
    for line in &lines[1..end] {
        if !key.is_empty()
            && let Some(item) = ITEM_LINE.captures(line)
        {
            items.push(item[1].to_owned());
            continue;
        }
        flush(&mut key, &mut items, &mut properties);
        let Some(m) = KEY_LINE.captures(line) else {
            continue;
        };
        key = m[1].to_owned();
        let value = m.get(2).map_or("", |v| v.as_str()).trim();
        if value.starts_with('[') && value.ends_with(']') && !value.starts_with("[[") {
            // A flow list: [a, "b c"] (items never hold a comma: yaml_scalar() quotes those).
            for part in value[1..value.len() - 1].split(',') {
                items.push(part.to_owned());
            }
        } else if !value.is_empty() {
            items.push(value.to_owned());
        }
    }
    flush(&mut key, &mut items, &mut properties);
    let mut body: Vec<&str> = lines[end + 1..].to_vec();
    while body.first().is_some_and(|l| l.trim().is_empty()) {
        body.remove(0);
    }
    if properties.is_empty() {
        return body.join("\n");
    }
    if body.is_empty() {
        return properties.join("\n") + "\n";
    }
    let mut result: Vec<String> = vec![body[0].to_owned()];
    result.extend(properties);
    result.extend(body[1..].iter().map(|l| (*l).to_owned()));
    result.join("\n")
}
