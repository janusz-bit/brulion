//! Small HTML helpers shared by the HTML conversion and the importers (Evernote, Trilium)
//! (`htmlutil_p.h`; implemented in the C++'s `htmlmarkdown.cpp`).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use brulion_markdown::lines::mask_inline_code;
use brulion_markdown::math::find_math_spans;
use brulion_markdown::properties::match_property_line;
use brulion_markdown::{BlockDocument, BlockKind};
use brulion_util::unicode::{is_letter, is_letter_or_number, is_space, to_lower};
use regex::{Captures, Regex};

/// ASCII white space, what PCRE's `\s` is without Unicode properties.
pub(crate) const WS: &str = r"[ \t\n\x0B\x0C\r]";

/// A formula an importer writes on purpose travels between these private-use characters (the
/// Trilium importer removes them from its input first) until the importer has checked it in its
/// paragraph and removed them; [`escape_text_formulas`] never changes what is between them.
pub const FORMULA_OPEN: char = '\u{E0F2}';
pub const FORMULA_CLOSE: char = '\u{E0F3}';

/// The first position of `needle` (ASCII, lower case) in `haystack` at or after `from`, comparing
/// ASCII letters without regard to case (Qt's `CaseInsensitive` folds more: pinned difference).
pub(crate) fn find_ci(haystack: &str, needle: &str, from: usize) -> Option<usize> {
    let (h, n) = (haystack.as_bytes(), needle.as_bytes());
    if n.is_empty() || h.len() < n.len() || from > h.len() - n.len() {
        return None;
    }
    (from..=h.len() - n.len()).find(|&i| h[i..i + n.len()].eq_ignore_ascii_case(n))
}

/// Does `haystack` at `at` start with `prefix` (ASCII), ignoring ASCII case?
pub(crate) fn starts_with_ci(haystack: &str, at: usize, prefix: &str) -> bool {
    haystack
        .as_bytes()
        .get(at..at + prefix.len())
        .is_some_and(|b| b.eq_ignore_ascii_case(prefix.as_bytes()))
}

fn char_at(s: &str, at: usize) -> Option<char> {
    s.get(at..).and_then(|rest| rest.chars().next())
}

/// Is `c` part of a tag name (`<img`, `<my-element`)?
pub(crate) fn is_tag_name_char(c: char) -> bool {
    is_letter_or_number(c) || c == '-' || c == ':' || c == '_'
}

/// Index of the '>' ending the tag whose attributes begin at `from`: quoted values may contain
/// '>'; a quote that is never closed ends at the first '>'. `None` when the tag never ends.
pub(crate) fn start_tag_end(html: &str, from: usize) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (i, &c) in html.as_bytes().iter().enumerate().skip(from) {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None => {
                if c == b'"' || c == b'\'' {
                    quote = Some(c);
                } else if c == b'>' {
                    return Some(i);
                }
            }
        }
    }
    if quote.is_none() {
        None
    } else {
        html.get(from..)
            .and_then(|rest| rest.find('>'))
            .map(|p| p + from)
    }
}

static ENTITY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"&(#[0-9]{1,7}|#[xX][0-9a-fA-F]{1,6}|amp|lt|gt|quot|apos|nbsp);")
        .expect("valid pattern")
});

/// Character references decoded: `&amp;` `&lt;` `&gt;` `&quot;` `&apos;` `&nbsp;` and numeric ones
/// (`&#261;`, `&#x105;`); anything else stays as written (a numeric one that is no character is
/// dropped).
pub fn decode_html_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for m in ENTITY.captures_iter(text) {
        let whole = m.get(0).expect("whole match");
        out.push_str(&text[last..whole.start()]);
        let e = &m[1];
        if let Some(number) = e.strip_prefix('#') {
            let (digits, radix) = match number.strip_prefix(['x', 'X']) {
                Some(hex) => (hex, 16),
                None => (number, 10),
            };
            if let Ok(cp) = u32::from_str_radix(digits, radix)
                && cp > 0
                && let Some(c) = char::from_u32(cp)
            {
                out.push(c);
            }
        } else {
            out.push_str(match e {
                "amp" => "&",
                "lt" => "<",
                "gt" => ">",
                "quot" => "\"",
                "apos" => "'",
                _ => "\u{A0}",
            });
        }
        last = whole.end();
    }
    out.push_str(&text[last..]);
    out
}

static ATTRIBUTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r#"([^ \t\n\x0B\x0C\r"'>/=]+)(?:{WS}*={WS}*(?:"([^"]*)"|'([^']*)'|([^ \t\n\x0B\x0C\r"'>]+)))?"#
    ))
    .expect("valid pattern")
});

/// Value of the attribute `name` (case-insensitive) in the attribute text of a start tag
/// (`class="a b" href='x'`): entities decoded, "" for an attribute without a value, `None` when
/// absent. Quoted values may contain other attribute names; the first occurrence wins.
pub fn html_attribute(attributes: &str, name: &str) -> Option<String> {
    for m in ATTRIBUTE.captures_iter(attributes) {
        if !brulion_qt::eq_ignoring_case(&m[1], name) {
            continue;
        }
        for g in 2..=4 {
            if let Some(value) = m.get(g).filter(|v| !v.as_str().is_empty()) {
                return Some(decode_html_entities(value.as_str()));
            }
        }
        return Some(String::new());
    }
    None
}

/// Remove the elements named `tags` (lower case) with their content: from `<tag …>` to the
/// matching `</tag>`. A void `<embed>` and a self-closing `<tag …/>` are removed alone; an element
/// that is never closed loses only its start tag, except the raw-text elements (`script`, `style`,
/// `iframe`, `noscript`, `noembed`, `xmp`), which run to the end of the text as in browsers.
/// Case-insensitive, linear time. The second result is true when anything was removed.
pub fn remove_elements(html: &str, tags: &[&str]) -> (String, bool) {
    // Elements whose content browsers read as raw text: never closed, they run to the end.
    const RAW_TEXT: [&str; 6] = ["script", "style", "iframe", "noscript", "noembed", "xmp"];
    let name_at = |i: usize| -> Option<&str> {
        for &tag in tags {
            if starts_with_ci(html, i, tag) {
                let end = i + tag.len();
                if end == html.len() || !char_at(html, end).is_some_and(is_letter_or_number) {
                    return Some(tag);
                }
            }
        }
        None
    };
    let mut removed = false;
    let mut unclosed: HashSet<&str> = HashSet::new(); // tags without an end tag after the position searched last
    let mut out = String::new();
    let mut pos = 0usize;
    let mut next = html.find('<');
    while let Some(i) = next {
        let advance = |i: usize| html[i + 1..].find('<').map(|p| p + i + 1);
        if i < pos {
            next = advance(i);
            continue;
        }
        let tag = if i + 1 < html.len() {
            name_at(i + 1)
        } else {
            None
        };
        let Some(tag) = tag else {
            next = advance(i);
            continue;
        };
        out.push_str(&html[pos..i]);
        removed = true;
        let Some(gt) = start_tag_end(html, i + 1 + tag.len()) else {
            // a start tag that never ends: nothing after it is markup
            pos = html.len();
            break;
        };
        if tag == "embed" || html.as_bytes()[gt - 1] == b'/' {
            // void or self-closing: the tag alone
            pos = gt + 1;
            next = advance(gt);
            continue;
        }
        let close = if unclosed.contains(tag) {
            None
        } else {
            find_ci(html, &format!("</{tag}"), gt + 1)
        };
        let Some(close) = close else {
            unclosed.insert(tag); // later searches start further on: they fail too
            if RAW_TEXT.contains(&tag) {
                pos = html.len();
                break;
            }
            pos = gt + 1; // only the start tag
            next = advance(gt);
            continue;
        };
        let close_end = html[close..].find('>').map(|p| p + close);
        pos = close_end.map_or(html.len(), |e| e + 1);
        next = advance(pos - 1);
    }
    if pos == 0 {
        return (html.to_owned(), removed);
    }
    out.push_str(&html[pos.min(html.len())..]);
    (out, removed)
}

/// `html` without the start and end tags nested deeper than `max_depth` elements (their content
/// stays): deep nesting is never meaningful in notes, and the Trilium importer's own passes are
/// linear only in shallow documents. Void elements, self-closing tags and the elements HTML closes
/// implicitly (`p`, `li`, `td`, …) do not count. Linear time.
pub fn limit_nesting(html: &str, max_depth: usize) -> String {
    const VOID: [&str; 19] = [
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
        "source", "track", "wbr", "keygen", "frame", "basefont", "isindex", "command",
    ];
    // Closed implicitly by a sibling or by the end of their parent (`<li>a<li>b`, `<p>a<p>b`).
    const IMPLIED: [&str; 18] = [
        "p", "li", "dt", "dd", "tr", "td", "th", "thead", "tbody", "tfoot", "option", "optgroup",
        "rb", "rt", "rp", "rtc", "colgroup", "caption",
    ];
    let max_depth = max_depth.max(1);
    let mut open: Vec<String> = Vec::new();
    let mut dropped: HashMap<String, i32> = HashMap::new(); // start tags removed, per name, not matched by an end tag yet
    let mut out = String::new();
    let mut last = 0usize;
    let mut next = html.find('<');
    while let Some(mut i) = next {
        let advance = |i: usize| html[i + 1..].find('<').map(|p| p + i + 1);
        if html[i..].starts_with("<!--") {
            let Some(end) = html[i + 4..].find("-->").map(|p| p + i + 4) else {
                break;
            };
            i = end + 2;
            next = advance(i);
            continue;
        }
        let mut k = i + 1;
        let closing = html.as_bytes().get(k) == Some(&b'/');
        if closing {
            k += 1;
        }
        if !char_at(html, k).is_some_and(is_letter) {
            next = advance(i);
            continue;
        }
        let mut name_end = k;
        while let Some(c) = char_at(html, name_end).filter(|&c| is_tag_name_char(c)) {
            name_end += c.len_utf8();
        }
        let name = to_lower(&html[k..name_end]);
        let Some(gt) = start_tag_end(html, name_end) else {
            break;
        };
        let counted = !VOID.contains(&name.as_str()) && !IMPLIED.contains(&name.as_str());
        let mut drop = false;
        if !closing {
            if counted && html.as_bytes()[gt - 1] != b'/' {
                if open.len() >= max_depth {
                    drop = true;
                    *dropped.entry(name).or_insert(0) += 1;
                } else {
                    open.push(name);
                }
            }
        } else if counted {
            match dropped.get_mut(&name) {
                Some(count) if *count > 0 => {
                    drop = true;
                    *count -= 1;
                }
                _ => {
                    if let Some(j) = open.iter().rposition(|n| *n == name) {
                        open.truncate(j);
                    }
                }
            }
        }
        if drop {
            out.push_str(&html[last..i]);
            last = gt + 1;
        }
        next = advance(gt);
    }
    if last == 0 {
        return html.to_owned();
    }
    out.push_str(&html[last..]);
    out
}

/// Length of the longest run of `c` in `text` (0 when there is none).
pub fn longest_run(text: &str, c: char) -> usize {
    let mut best = 0;
    let mut run = 0;
    for x in text.chars() {
        run = if x == c { run + 1 } else { 0 };
        best = best.max(run);
    }
    best
}

/// A backtick code fence longer than every backtick run in `code`: at least "```". Linear time.
pub fn code_fence_for(code: &str) -> String {
    "`".repeat(3.max(longest_run(code, '`') + 1))
}

// --- dollars of plain text -----------------------------------------------------------------------
//
// Plain text never means a formula, but its dollars can pair into one (docs/SYNTAX.md §11):
// "Cena $10, Netflix 15$". The opening dollar of each formula `find_math_spans` finds is escaped,
// in rounds: escaping one can let another pair ("$a $b$ c$": first "$b$", then "$a \$b$ c$"), so
// after MAX_DOLLAR_ROUNDS rounds every dollar left that may change is escaped at once.

const MAX_DOLLAR_ROUNDS: usize = 6;

/// Whether `s[i]` follows an odd number of backslashes (it is escaped).
fn escaped_at(s: &[u8], i: usize) -> bool {
    let mut n = 0;
    while i > n && s[i - n - 1] == b'\\' {
        n += 1;
    }
    n % 2 == 1
}

/// The positions in `masked` (text as the editor scans it for formulas: code masked) of the
/// dollars to escape in one round: the opening dollar(s) of each formula, or the closing one(s)
/// when the opening ones must stay (`fixed(k)`: the dollar at k is not text: a URL's, a formula's
/// the importer wrote); with `all`, every dollar that may change once any formula is left that has
/// one. With `offset` added.
fn dollars_to_escape(
    masked: &str,
    offset: usize,
    fixed: &dyn Fn(usize) -> bool,
    all: bool,
) -> Vec<usize> {
    let mut found: Vec<usize> = Vec::new();
    if !masked.contains('$') {
        return found;
    }
    for s in find_math_spans(masked) {
        let n = if s.display { 2 } else { 1 };
        let before = found.len();
        for k in 0..n {
            if !fixed(s.from + k) {
                found.push(s.from + k);
            }
        }
        if found.len() == before {
            for k in (1..=n).rev() {
                if !fixed(s.to - k) {
                    found.push(s.to - k);
                }
            }
        }
    }
    if all && !found.is_empty() {
        found.clear();
        for (k, &b) in masked.as_bytes().iter().enumerate() {
            if b == b'$' && !fixed(k) && !escaped_at(masked.as_bytes(), k) {
                found.push(k);
            }
        }
    }
    for k in &mut found {
        *k += offset;
    }
    found
}

/// `text` with a backslash before each of the positions `at` (sorted, distinct).
fn with_backslashes(text: &str, at: &[usize]) -> String {
    let mut out = String::with_capacity(text.len() + at.len());
    let mut last = 0;
    for &p in at {
        out.push_str(&text[last..p]);
        out.push('\\');
        last = p;
    }
    out.push_str(&text[last..]);
    out
}

/// Escaped plain text (`escape_markdown_text`) without dollars that pair into a formula. All its
/// dollars are text; it holds no code (backticks are escaped) and no link syntax but bare URLs,
/// which keep their dollars ("https://x.org/?p=$5 … 10$": the closing one is escaped).
pub(crate) fn escape_text_dollars(mut text: String) -> String {
    for round in 0..MAX_DOLLAR_ROUNDS {
        if !text.contains('$') {
            break;
        }
        let masked = mask_inline_code(&text);
        let mut fixed = vec![false; masked.len()];
        protect_links(&masked, &mut fixed);
        let at = dollars_to_escape(&masked, 0, &|k| fixed[k], round + 1 == MAX_DOLLAR_ROUNDS);
        if at.is_empty() {
            break;
        }
        text = with_backslashes(&text, &at);
    }
    text
}

/// A block's lines as the editor scans them for formulas: the formula marks left out, `source`
/// gives each character's position in the note, `fixed` the characters of the importer's own
/// formulas and (`protect_links`) of link targets. Positions are bytes: every byte of a character
/// has its own entry.
struct DollarScan {
    text: String,
    source: Vec<Option<usize>>,
    fixed: Vec<bool>,
}

fn dollar_scan(md: &str, from: usize, to: usize) -> DollarScan {
    let mut s = DollarScan {
        text: String::with_capacity(to - from),
        source: Vec::with_capacity(to - from),
        fixed: Vec::with_capacity(to - from),
    };
    let mut formula = false;
    for (offset, c) in md[from..to].char_indices() {
        if c == FORMULA_OPEN || c == FORMULA_CLOSE {
            formula = c == FORMULA_OPEN;
            continue;
        }
        s.text.push(c);
        for k in 0..c.len_utf8() {
            s.source.push(Some(from + offset + k));
            s.fixed.push(formula);
        }
    }
    s
}

/// Fence run at the start of `line` that opens a fenced code block (3+ backticks without a
/// backtick in the info string, or 3+ tildes): its character and length.
fn fence_opening(line: &str) -> Option<(u8, usize)> {
    let b = line.as_bytes();
    let first = *b.first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let n = b.iter().take_while(|&&c| c == first).count();
    if n < 3 || (first == b'`' && line[n..].contains('`')) {
        return None;
    }
    Some((first, n))
}

/// The lines of a block as the editor renders them for formulas (InlineRenderer): fenced code
/// inside a list item or quote and lines that hold only quote markers are blanked (spaces), so
/// they end a formula like a blank line; `key:: value` properties take part, but their dollars are
/// values and stay `fixed`; a callout's title is rendered apart from its text (a blank line is put
/// between them, a character of no source). A line's indentation, quote markers and list marker
/// are skipped first.
fn leave_out_lines(s: &mut DollarScan, callout: bool) {
    let mut fence: Option<(u8, usize)> = None;
    let mut start = 0usize;
    while start <= s.text.len() {
        let mut end = s.text[start..]
            .find('\n')
            .map_or(s.text.len(), |p| p + start);
        let line = s.text[start..end].to_owned();
        let lb = line.as_bytes();
        let mut c = 0;
        while c < lb.len() && matches!(lb[c], b' ' | b'\t' | b'>') {
            c += 1;
        }
        let mut m = c;
        if m < lb.len() && matches!(lb[m], b'-' | b'*' | b'+') {
            m += 1;
        } else {
            while m < lb.len() && m - c < 9 && lb[m].is_ascii_digit() {
                m += 1;
            }
            m = if m > c && m < lb.len() && (lb[m] == b'.' || lb[m] == b')') {
                m + 1
            } else {
                c
            };
        }
        let marker = m > c && (m == lb.len() || lb[m] == b' ' || lb[m] == b'\t');
        if marker {
            c = m;
            while c < lb.len() && (lb[c] == b' ' || lb[c] == b'\t') {
                c += 1;
            }
        }
        let content = &line[c..];
        // A line with only a list marker ("> -") shows its bullet: no blank line.
        let mut blank = !marker && content.trim().is_empty();
        if let Some((fence_char, fence_len)) = fence {
            blank = true;
            let t = content.trim();
            if t.len() >= fence_len && t.bytes().all(|ch| ch == fence_char) {
                fence = None;
            }
        } else if let Some(open) = fence_opening(content) {
            fence = Some(open);
            blank = true;
        } else if match_property_line(content).is_some() {
            for flag in s.fixed.iter_mut().take(end).skip(start + c) {
                *flag = true;
            }
        }
        if blank {
            let blanked = " ".repeat(end - start);
            s.text.replace_range(start..end, &blanked);
        }
        if callout && start == 0 && end < s.text.len() {
            s.text.insert(end, '\n');
            s.source.insert(end, None);
            s.fixed.insert(end, true);
            end += 1;
        }
        start = end + 1;
    }
}

/// Mark as `fixed` what the editor reads as a link target, not as text: Markdown link and image
/// destinations, autolinks, wiki links, block references and bare URLs, found by the editor's
/// rules (a bare URL is http(s) after a space or "(*_~\"'[>" and runs to a space, "<", ">", "\""
/// or a backtick; a raw HTML tag is text). Their dollars are never escaped; they still pair with
/// others, as in the editor. Line by line, in linear time: "<a<a<a…" or "[[[[…" without a closing
/// one never search the rest of the line again.
pub(crate) fn protect_links(masked: &str, fixed: &mut [bool]) {
    /// The first `needle` at or after a position of the line (`None`: none), remembered: the
    /// searches of a line go forward, so each one goes on where the last one stopped.
    struct Search {
        needle: &'static str,
        from: Option<usize>,
        at: Option<usize>,
    }
    fn find(masked: &str, search: &mut Search, from: usize, stop: usize) -> Option<usize> {
        if search.from.is_none_or(|f| from < f) || search.at.is_some_and(|a| a < from) {
            let k = if from < stop {
                masked[from..stop].find(search.needle)
            } else {
                None
            };
            search.from = Some(from);
            search.at = k.map(|k| from + k);
        }
        search.at
    }
    let url_preceder = |c: u8| c.is_ascii_whitespace() || b"(*_~\"'[>".contains(&c);
    let url_ends = |c: u8| c.is_ascii_whitespace() || b"<>\"`".contains(&c);
    let b = masked.as_bytes();
    let n = b.len();
    let mut line_from = 0;
    while line_from < n {
        let stop = masked[line_from..].find('\n').map_or(n, |p| p + line_from);
        let mut gt = Search {
            needle: ">",
            from: None,
            at: None,
        };
        let mut paren = Search {
            needle: ")",
            from: None,
            at: None,
        };
        let mut brackets = Search {
            needle: "]]",
            from: None,
            at: None,
        };
        let mut parens = Search {
            needle: "))",
            from: None,
            at: None,
        };
        let mut i = line_from;
        while i < stop {
            let c = b[i];
            let next = if i + 1 < stop { b[i + 1] } else { 0 };
            if c == b'\\' {
                i += 2;
                continue;
            }
            let mut end: Option<usize> = None;
            if c == b']' && next == b'(' {
                let mut j = i + 2;
                if j < stop && b[j] == b'<' {
                    j = find(masked, &mut gt, j, stop).unwrap_or(stop);
                }
                let close = find(masked, &mut paren, j, stop);
                end = Some(close.map_or(stop, |c| c + 1));
            } else if c == b'<'
                && char_at(masked, i + 1).is_some_and(|ch| i + 1 < stop && is_letter(ch))
            {
                // An autolink (<https://…>, <name@host>); scanned up to the next "<" at most.
                let mut j = i + 1;
                let mut target = false;
                while j < stop
                    && b[j] != b'>'
                    && b[j] != b'<'
                    && !char_at(masked, j).is_some_and(is_space)
                {
                    target = target || b[j] == b':' || b[j] == b'@';
                    j += 1;
                }
                if target && j < stop && b[j] == b'>' {
                    end = Some(j + 1);
                }
            } else if (c == b'[' && next == b'[') || (c == b'(' && next == b'(') {
                let search = if c == b'[' {
                    &mut brackets
                } else {
                    &mut parens
                };
                let close = find(masked, search, i + 2, stop);
                end = Some(close.map_or(i + 2, |c| c + 2));
            } else if (c == b'h' || c == b'H') && (i == line_from || url_preceder(b[i - 1])) {
                let line = &masked[..stop];
                if starts_with_ci(line, i, "https://") || starts_with_ci(line, i, "http://") {
                    let mut e = i;
                    while e < stop && !url_ends(b[e]) {
                        e += 1;
                    }
                    end = Some(e);
                }
            }
            if let Some(end) = end.filter(|&e| e > i) {
                for flag in fixed.iter_mut().take(end.min(n)).skip(i) {
                    *flag = true;
                }
                i = end;
                continue;
            }
            i += 1;
        }
        line_from = stop + 1;
    }
}

/// The dollars to escape in one round (see [`escape_text_formulas`]), as positions in `md`.
fn stray_dollars_of(md: &str, all: bool) -> Vec<usize> {
    let mut line_starts: Vec<usize> = vec![0];
    for (i, b) in md.bytes().enumerate() {
        if b == b'\n' {
            line_starts.push(i + 1);
        }
    }
    let doc = BlockDocument::new(md);
    let mut out: Vec<usize> = Vec::new();
    for i in 0..doc.count() {
        let e = doc.at(i);
        if matches!(
            e.kind,
            BlockKind::Code | BlockKind::Html | BlockKind::Frontmatter | BlockKind::Rule
        ) {
            continue;
        }
        let first = e.line;
        let last = if i + 1 < doc.count() {
            doc.at(i + 1).line
        } else {
            line_starts.len()
        };
        if first >= line_starts.len() || last <= first {
            continue;
        }
        let from = line_starts[first];
        let to = if last < line_starts.len() {
            line_starts[last] - 1
        } else {
            md.len()
        };
        if !md[from..to].contains('$') {
            continue;
        }
        let mut s = dollar_scan(md, from, to);
        let mut local: Vec<usize> = Vec::new();
        if e.kind == BlockKind::Table {
            // Each cell on its own, split as the editor splits the rows (`split_table_row`: at
            // every `|` without a backslash before it, also inside code) and with its own code
            // masked: "| $15 | 10$ |" holds two prices. A formula cell of the body (`=…`) shows its
            // result.
            let t = s.text.clone();
            let tb = t.as_bytes();
            let mut row = 0;
            let mut row_from = 0usize;
            while row_from <= t.len() {
                let row_to = t[row_from..].find('\n').map_or(t.len(), |p| p + row_from);
                let mut cell_from = row_from;
                while cell_from <= row_to {
                    let mut cell_to = cell_from;
                    while cell_to < row_to
                        && (tb[cell_to] != b'|' || (cell_to > row_from && tb[cell_to - 1] == b'\\'))
                    {
                        cell_to += 1;
                    }
                    let cell = &t[cell_from..cell_to];
                    if cell.contains('$') && !(row >= 2 && cell.trim().starts_with('=')) {
                        let masked = mask_inline_code(cell);
                        let mut fixed: Vec<bool> = s.fixed[cell_from..cell_to].to_vec();
                        protect_links(&masked, &mut fixed);
                        local.extend(dollars_to_escape(&masked, cell_from, &|k| fixed[k], all));
                    }
                    cell_from = cell_to + 1;
                }
                row_from = row_to + 1;
                row += 1;
            }
        } else {
            leave_out_lines(&mut s, e.kind == BlockKind::Callout);
            let masked = mask_inline_code(&s.text);
            protect_links(&masked, &mut s.fixed);
            let fixed = s.fixed.clone();
            local = dollars_to_escape(&masked, 0, &|k| fixed[k], all);
        }
        for k in local {
            if let Some(Some(source)) = s.source.get(k) {
                out.push(*source);
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// `markdown` an importer wrote from plain text (HTML, notes of other apps, calendar texts), with
/// the dollars that would make a formula of that text in the editor (`find_math_spans`, SYNTAX
/// §11: "Cena $10, Netflix 15$", "$x$", a paragraph that is only `$$`) escaped as `\$`. Found block
/// by block as the editor renders them (`BlockDocument`; table cells one by one, a callout's title
/// apart; a block's fenced code and quote-only lines end a formula) and escaped as little as
/// possible: the opening dollar of each such formula, over a few rounds, until none is left.
/// Dollars that pair with nothing stay byte for byte ("$5 i $10", "15$, 10$"). Never changed: code
/// spans and fenced code, link destinations, autolinks, wiki links, block references, bare URLs,
/// `key:: value` properties (a formula they open is broken at its closing dollar instead) and the
/// formulas between [`FORMULA_OPEN`] and [`FORMULA_CLOSE`]. Linear time per round.
pub fn escape_text_formulas(markdown: &str) -> String {
    let mut md = markdown.to_owned();
    for round in 0..MAX_DOLLAR_ROUNDS {
        if !md.contains('$') {
            break;
        }
        let at = stray_dollars_of(&md, round + 1 == MAX_DOLLAR_ROUNDS);
        if at.is_empty() {
            break;
        }
        md = with_backslashes(&md, &at);
    }
    md
}

/// A replacement over every match of `re`.
pub(crate) fn replace_all_with(
    s: &str,
    re: &Regex,
    replacement: &dyn Fn(&Captures<'_>) -> String,
) -> String {
    let mut out = String::new();
    let mut last = 0;
    for m in re.captures_iter(s) {
        let whole = m.get(0).expect("whole match");
        out.push_str(&s[last..whole.start()]);
        out.push_str(&replacement(&m));
        last = whole.end();
    }
    if last == 0 {
        return s.to_owned();
    }
    out.push_str(&s[last..]);
    out
}
