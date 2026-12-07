//! The paper documents' HTML (`paperhtml_p.h`, `paperhtml.cpp`): the single HTML export of the
//! notes adapted for paper — one note without its table of contents, each note after the first on a
//! new page, diagrams and pictures as the preparer's pictures ([`crate::paperpicture`]) fitted to
//! the page, links to the web kept and the rest as text, huge tables cut, dates and reminders in
//! words, task checkboxes as the items' first characters, highlights in colours Word and Qt read
//! alike. The DOCX writer reads it ([`crate::docx`]); the PDF's document is made of it.

use std::collections::HashMap;
use std::sync::LazyLock;

use brulion_tr::tr;
use regex::{Captures, Regex};

use crate::exporter::{ExportInput, Exporter};
use crate::exporthtml::HtmlSingleExporter;
use crate::htmlrender::HtmlRenderer;
use crate::paperpicture::{PicturePreparer, PreparedPicture};
use crate::picturefile::{picture_turn, read_picture_file_info};

/// A task's checkbox as its item's first characters (the writers make it the item's marker).
pub const UNCHECKED_MARK: &str = "☐ ";
pub const CHECKED_MARK: &str = "☑ ";

/// The most rows of one table on paper (larger tables keep their first rows: Qt lays a table out
/// across pages in time that grows with the square of its rows).
pub const MAX_TABLE_ROWS: usize = 1500;
/// The most cells of one table on paper.
pub const MAX_TABLE_CELLS: usize = 10000;
/// The deepest list level a paper document shows (deeper items stay on it).
pub const MAX_LIST_INDENT: usize = 8;

/// ASCII white space, what PCRE's `\s` is without Unicode properties.
const WS: &str = r"[ \t\n\x0B\x0C\r]";

/// A picture of the document.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Picture {
    /// PNG or JPEG, as embedded.
    pub data: Vec<u8>,
    /// "png" | "jpeg".
    pub format: String,
    /// Shown at, in CSS px: its own size fitted to the page.
    pub size: (f64, f64),
    pub alt: String,
    /// EXIF's orientation the writer turns it by (1: none; a picture embedded as it is, without a
    /// preparer — a preparer's pictures are turned already).
    pub orientation: i32,
}

/// The paper HTML of the notes of an export.
pub struct PaperHtml {
    text_area: (f64, f64),
    prepare: Option<PicturePreparer>,
    html: String,
    pictures: HashMap<String, Picture>,
    warnings: Vec<String>,
    title: String,
    notes: usize,
}

/// The character an HTML entity names (`entity`: what is between '&' and ';'); "" for one we do not
/// know.
fn entity_text(entity: &str) -> String {
    match entity {
        "amp" => return "&".to_owned(),
        "lt" => return "<".to_owned(),
        "gt" => return ">".to_owned(),
        "quot" => return "\"".to_owned(),
        "apos" => return "'".to_owned(),
        _ => {}
    }
    let Some(number) = entity.strip_prefix('#') else {
        return String::new();
    };
    let parsed = if let Some(hex) = number.strip_prefix(['x', 'X']) {
        u32::from_str_radix(hex, 16)
    } else {
        number.parse::<u32>()
    };
    match parsed.ok().filter(|&c| c != 0).and_then(char::from_u32) {
        Some(c) => c.to_string(),
        None => String::new(),
    }
}

/// The text of escaped HTML (what `HtmlRenderer::escape` produced, plus numeric references).
fn unescape(html: &str) -> String {
    let chars: Vec<char> = html.chars().collect();
    let mut out = String::with_capacity(html.len());
    let mut i = 0;
    while i < chars.len() {
        // An entity: '&', at most nine characters, ';'.
        let end = if chars[i] == '&' {
            let window = chars.len().min(i + 11);
            chars[i..window]
                .iter()
                .position(|&c| c == ';')
                .map(|p| p + i)
        } else {
            None
        };
        let text = match end {
            Some(end) => entity_text(&chars[i + 1..end].iter().collect::<String>()),
            None => String::new(),
        };
        match (text.is_empty(), end) {
            (false, Some(end)) => {
                out.push_str(&text);
                i = end + 1;
            }
            _ => {
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    out
}

fn esc(text: &str) -> String {
    HtmlRenderer::escape(text)
}

/// The value of attribute `name` of a tag of ours (`name="…"`, escaped), unescaped; "" if none.
fn attribute(tag: &str, name: &str) -> String {
    let key = format!(" {name}=\"");
    let Some(at) = tag.find(&key) else {
        return String::new();
    };
    let from = at + key.len();
    match tag[from..].find('"') {
        Some(to) => unescape(&tag[from..from + to]),
        None => String::new(),
    }
}

fn is_external_link(href: &str) -> bool {
    let lower = brulion_util::unicode::to_lower(href);
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}

/// `text` with the matches of `re` replaced by what `replace` makes of them; `None` keeps a match
/// as it is.
fn replace_matches(
    text: &str,
    re: &Regex,
    mut replace: impl FnMut(&Captures) -> Option<String>,
) -> String {
    let mut out = String::new();
    let mut pos = 0;
    for caps in re.captures_iter(text) {
        let m = caps.get(0).expect("the whole match");
        if m.start() == m.end() {
            continue; // (never empty ones)
        }
        let Some(replacement) = replace(&caps) else {
            continue;
        };
        out.push_str(&text[pos..m.start()]);
        out.push_str(&replacement);
        pos = m.end();
    }
    if pos == 0 {
        return text.to_owned();
    }
    out.push_str(&text[pos..]);
    out
}

/// What paper shows of a table of our renderer: the table up to the first row left out (all of it
/// when none is), the rows kept and all the rows.
fn limit_table(table: &str) -> (&str, usize, usize) {
    let mut row_starts: Vec<usize> = Vec::new();
    let mut from = 0;
    while let Some(found) = table[from..].find("<tr") {
        let i = from + found;
        if matches!(table.as_bytes().get(i + 3), Some(b'>' | b' ')) {
            row_starts.push(i);
        }
        from = i + 3;
    }
    let all = row_starts.len();
    // Columns: the widest of the first rows (a row is one line of cells).
    let mut columns = 1;
    for (r, &start) in row_starts.iter().enumerate().take(3) {
        let end = row_starts.get(r + 1).copied().unwrap_or(table.len());
        let row = &table[start..end];
        columns = columns.max(row.matches("<td").count() + row.matches("<th").count());
    }
    let rows = (MAX_TABLE_CELLS / columns).clamp(2, MAX_TABLE_ROWS);
    if all <= rows {
        return (table, all, all);
    }
    (&table[..row_starts[rows]], rows, all)
}

/// The words of a date / reminder / priority chip of the HTML ("📅 2026-10-20" → "due:
/// 2026-10-20"); "" to keep it as it is.
fn chip_words(classes: &str, text: &str) -> String {
    if classes.starts_with("priority") {
        let level = classes
            .split("priority-")
            .nth(1)
            .and_then(|s| s.split(' ').next())
            .unwrap_or("");
        let name = match level {
            "highest" => tr!("IoMessages", "highest"),
            "high" => tr!("IoMessages", "high"),
            "medium" => tr!("IoMessages", "medium"),
            "low" => tr!("IoMessages", "low"),
            "lowest" => tr!("IoMessages", "lowest"),
            _ => String::new(),
        };
        return if name.is_empty() {
            String::new()
        } else {
            tr!("IoMessages", "priority: %1", name)
        };
    }
    // A reminder's own recurrence follows it: "⏰ 2026-10-16 09:00 🔁 every week".
    let recurrence_mark = " 🔁 ";
    let mut main = text;
    let mut repeats = String::new();
    if let Some(at) = text.find(recurrence_mark)
        && at > 0
    {
        main = &text[..at];
        let rest = text[at + recurrence_mark.len()..].trim_matches(brulion_util::unicode::is_space);
        repeats = tr!("IoMessages", "repeats: %1", rest);
    }
    let after = |mark: &str| main[mark.len()..].trim_matches(brulion_util::unicode::is_space);
    let words = if main.starts_with("📅") {
        tr!("IoMessages", "due: %1", after("📅"))
    } else if main.starts_with("⏳") {
        tr!("IoMessages", "scheduled: %1", after("⏳"))
    } else if main.starts_with("🛫") {
        tr!("IoMessages", "starts: %1", after("🛫"))
    } else if main.starts_with("✅") {
        tr!("IoMessages", "done: %1", after("✅"))
    } else if main.starts_with("❌") {
        tr!("IoMessages", "cancelled: %1", after("❌"))
    } else if main.starts_with("🔁") {
        tr!("IoMessages", "repeats: %1", after("🔁"))
    } else if main.starts_with("⏰!") {
        tr!("IoMessages", "alarm: %1", after("⏰!"))
    } else if main.starts_with("⏰") {
        tr!("IoMessages", "reminder: %1", after("⏰"))
    } else {
        String::new()
    };
    if words.is_empty() {
        return String::new();
    }
    if repeats.is_empty() {
        words
    } else {
        format!("{words}, {repeats}")
    }
}

/// Qt's `QSizeF::scaled(room, Qt::KeepAspectRatio)`.
fn scaled(size: (f64, f64), room: (f64, f64)) -> (f64, f64) {
    let (w, h) = size;
    if w.abs() < 1e-12 && h.abs() < 1e-12 {
        return room;
    }
    let rw = room.1 * w / h;
    if rw <= room.0 {
        (rw, room.1)
    } else {
        (room.0, room.0 * h / w)
    }
}

/// Qt's `qRound`: halves away from zero.
fn q_round(d: f64) -> i64 {
    if d >= 0.0 {
        (d + 0.5) as i64
    } else {
        (d - 0.5) as i64
    }
}

static TITLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<h1 class="title">(.*?)</h1>"#).expect("valid"));
static HEAD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r#"(?s)^{WS}*<h1>.*?</h1>{WS}*<nav class="toc">.*?</nav>"#
    ))
    .expect("valid")
});
static REPEATED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(<h1 class="title">(.*?)</h1>\n(?:<p class="tags">.*?</p>)?)<h1 id="[^"]*">(.*?)</h1>"#,
    )
    .expect("valid")
});
static NOTE_HEADING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)<section class="note".*?<h1 class="title""#).expect("valid")
});
static FIGURE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r#"(?s)<figure class="mermaid"[^>]*>(<svg\b.*?</svg>){WS}*<details><summary>.*?</summary><pre><code class="language-mermaid">(.*?)</code></pre></details></figure>"#
    ))
    .expect("valid")
});
static SVG_TITLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<title>(.*?)</title>").expect("valid"));
static INLINE_SVG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<svg\b.*?</svg>").expect("valid"));
static MEDIA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"<img\b[^>]*>|<(audio|video)\b[^>]*></(?:audio|video)>").expect("valid")
});
static ANCHOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<a\b[^>]*>|</a>").expect("valid"));
static CHIP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<span class="chip ([^"]*)">([^<]*)</span>"#).expect("valid"));
static COLOURED_MARK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"<mark style="background: #([0-9A-Fa-f]{6})([0-9A-Fa-f]{2});">"#).expect("valid")
});

impl std::fmt::Debug for PaperHtml {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PaperHtml")
            .field("title", &self.title)
            .field("notes", &self.notes)
            .field("pictures", &self.pictures.len())
            .field("warnings", &self.warnings)
            .finish_non_exhaustive()
    }
}

impl PaperHtml {
    /// The notes of `input` (cleaned: `run_export`) for a page whose text area is `text_area` CSS
    /// px; pictures through `prepare` (none: PNG and JPEG as they are).
    pub fn new(
        input: &ExportInput,
        text_area: (f64, f64),
        prepare: Option<PicturePreparer>,
    ) -> PaperHtml {
        let r = HtmlSingleExporter.run(input);
        let mut doc = PaperHtml {
            text_area,
            prepare,
            html: String::new(),
            pictures: HashMap::new(),
            warnings: r.warnings.clone(),
            title: String::new(),
            notes: 0,
        };
        let page = r.files.first().map_or_else(String::new, |f| {
            String::from_utf8_lossy(&f.data).into_owned()
        });
        let from = page.find("<main>");
        let to = page.rfind("</main>");
        let body = match (from, to) {
            (Some(from), Some(to)) if to > from => page[from + 6..to].to_owned(),
            _ => String::new(),
        };
        doc.notes = body.matches("<section class=\"note\"").count();
        let vault_name = input
            .vault_name
            .trim_matches(brulion_util::unicode::is_space);
        doc.title = if vault_name.is_empty() {
            "Brulion".to_owned()
        } else {
            vault_name.to_owned()
        };
        if doc.notes == 1
            && let Some(m) = TITLE.captures(&body)
        {
            doc.title = unescape(&m[1]);
        }
        let adapted = doc.adapt(body);
        doc.html = format!("<html><body>{adapted}</body></html>");
        doc
    }

    /// `<html><body>…</body></html>`: pictures as `brulion-picture:N` with their width and height.
    pub fn html(&self) -> &str {
        &self.html
    }

    /// The pictures by their names ("brulion-picture:1"…), in the order they were made.
    pub fn pictures(&self) -> &HashMap<String, Picture> {
        &self.pictures
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// The note's title (one note), else the notebook's name.
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn note_count(&self) -> usize {
        self.notes
    }

    pub fn text_width(&self) -> f64 {
        self.text_area.0
    }

    fn add_picture(&mut self, picture: &PreparedPicture, alt: &str, orientation: i32) -> String {
        // Shown at its own size in CSS pixels, at most the text's width and most of a page's height.
        let mut size = picture.size;
        let room = (self.text_area.0, self.text_area.1 * 0.85);
        if size.0 > room.0 || size.1 > room.1 {
            size = scaled(size, room);
        }
        let name = format!("brulion-picture:{}", self.pictures.len() + 1);
        let html = format!(
            "<img src=\"{name}\" width=\"{}\" height=\"{}\">",
            q_round(size.0).max(1),
            q_round(size.1).max(1)
        );
        self.pictures.insert(
            name,
            Picture {
                data: picture.data.clone(),
                format: picture.format.clone(),
                size,
                alt: alt.to_owned(),
                orientation,
            },
        );
        html
    }

    fn svg_picture(&mut self, svg: &str, alt: &str) -> String {
        let prepared = self
            .prepare
            .clone()
            .and_then(|prepare| prepare(svg.as_bytes(), "image/svg+xml"));
        match prepared {
            Some(p) => self.add_picture(&p, alt, 1),
            None => String::new(),
        }
    }

    fn picture_html(&mut self, src: &str, alt: &str) -> String {
        if let Some(rest) = src.strip_prefix("data:") {
            let comma = rest.find(',');
            let header = comma.map_or("", |c| &rest[..c]);
            let mime = header.split(';').next().unwrap_or("").to_lowercase();
            if let Some(comma) = comma
                && header.ends_with(";base64")
                && mime.starts_with("image/")
            {
                let bytes = brulion_qt::base64::decode_lenient(&rest.as_bytes()[comma + 1..]);
                // (The preparer decodes, scales, turns and re-encodes; an SVG it rasterizes.)
                if let Some(prepare) = self.prepare.clone() {
                    if let Some(p) = prepare(&bytes, &mime) {
                        return self.add_picture(&p, alt, 1);
                    }
                } else if let Some(file) = read_picture_file_info(&bytes) {
                    // None: a PNG or a JPEG as it is, its size from its headers, turned by the
                    // writer.
                    let (w, h) = file.pixels;
                    let shown = if picture_turn(file.orientation).sideways() {
                        (h, w)
                    } else {
                        (w, h)
                    };
                    let prepared = PreparedPicture {
                        data: bytes,
                        format: file.format.to_owned(),
                        size: (shown.0 as f64, shown.1 as f64),
                    };
                    return self.add_picture(&prepared, alt, file.orientation);
                }
            }
            let what = if alt.is_empty() { mime } else { alt.to_owned() };
            self.warnings.push(tr!(
                "IoMessages",
                "The picture “%1” could not be shown in the document.",
                what
            ));
            return format!(
                "<span class=\"missing\">{}</span>",
                esc(&tr!("IoMessages", "Picture: %1", what))
            );
        }
        // A picture from the internet without a copy in the export: its address.
        let label = tr!(
            "IoMessages",
            "Picture: %1",
            if alt.is_empty() { src } else { alt }
        );
        if is_external_link(src) {
            return format!("<a href=\"{}\">{}</a>", esc(src), esc(&label));
        }
        format!("<span class=\"missing\">{}</span>", esc(&label))
    }

    fn adapt(&mut self, mut body: String) -> String {
        // One note: no table of contents, no notebook heading.
        if self.notes <= 1 {
            body = HEAD.replace(&body, "").into_owned();
        }
        // A first heading that repeats the title: the title alone.
        body = replace_matches(&body, &REPEATED, |m| {
            let title = unescape(&m[2]);
            let heading = unescape(&m[3]);
            if !brulion_util::unicode::eq_ignore_case(
                title.trim_matches(brulion_util::unicode::is_space),
                heading.trim_matches(brulion_util::unicode::is_space),
            ) {
                return None;
            }
            Some(m[1].to_owned())
        });
        // Each note after the first on a new page.
        let mut first = true;
        body = replace_matches(&body, &NOTE_HEADING, |m| {
            if std::mem::replace(&mut first, false) {
                return None;
            }
            Some(format!("{} style=\"page-break-before:always\"", &m[0]))
        });
        // Mermaid diagrams: the SVG as a picture, else the source.
        body = replace_matches(&body, &FIGURE, |m| {
            let svg = m[1].to_owned();
            let alt = match SVG_TITLE.captures(&svg) {
                Some(t) => unescape(&t[1]),
                None => tr!("IoMessages", "Diagram"),
            };
            let picture = self.svg_picture(&svg, &alt);
            if !picture.is_empty() {
                return Some(format!(
                    "<p class=\"picture\" align=\"center\">{picture}</p>"
                ));
            }
            self.warnings.push(tr!(
                "IoMessages",
                "A diagram could not be drawn in the document – its source is shown instead."
            ));
            Some(format!("<pre>{}</pre>", &m[2]))
        });
        // Other inline SVG (charts…).
        body = replace_matches(&body, &INLINE_SVG, |m| {
            let picture = self.svg_picture(&m[0], &tr!("IoMessages", "Picture"));
            if picture.is_empty() {
                self.warnings.push(tr!(
                    "IoMessages",
                    "A picture could not be shown in the document."
                ));
            }
            Some(picture)
        });
        // Pictures, audio and video.
        body = replace_matches(&body, &MEDIA, |m| {
            if let Some(kind) = m.get(1) {
                let what = if kind.as_str() == "audio" {
                    tr!("IoMessages", "[Audio recording]")
                } else {
                    tr!("IoMessages", "[Video]")
                };
                return Some(format!("<span class=\"missing\">{}</span>", esc(&what)));
            }
            let src = attribute(&m[0], "src");
            if src.starts_with("brulion-picture:") {
                return None; // a diagram's, made above
            }
            Some(self.picture_html(&src, &attribute(&m[0], "alt")))
        });
        // Links: to the web and mail stay links; inside the document (#…), to embedded attachments
        // (data:) and anything else become text in the link colour.
        let mut open: Vec<bool> = Vec::new(); // per <a> not closed yet: whether it stays a link
        body = replace_matches(&body, &ANCHOR, |m| {
            if &m[0] == "</a>" {
                return Some(if open.pop() == Some(false) {
                    "</span>".to_owned()
                } else {
                    "</a>".to_owned()
                });
            }
            let href = attribute(&m[0], "href");
            let keep = is_external_link(&href);
            open.push(keep);
            Some(if keep {
                format!("<a href=\"{}\">", esc(&href))
            } else {
                "<span class=\"link\">".to_owned()
            })
        });
        // Tables: borders; a huge one keeps its first rows.
        {
            let mut out = String::new();
            let mut pos = 0;
            let mut search = 0;
            while let Some(found) = body[search..].find("<table") {
                let at = search + found;
                let Some(end_found) = body[at..].find("</table>") else {
                    break;
                };
                let end = at + end_found;
                let close = at + body[at..].find('>').expect("the table's tag ends");
                let (rows, kept, all) = limit_table(&body[close + 1..end + 8]);
                out.push_str(&body[pos..at]);
                out.push_str(
                    "<table border=\"1\" cellspacing=\"0\" cellpadding=\"4\" style=\"border-collapse:collapse; border-style:solid; border-color:#bdb6a6\"",
                );
                out.push_str(&body[at + 6..close]);
                out.push('>');
                out.push_str(rows);
                if kept < all {
                    out.push_str(&format!(
                        "</tbody></table><p class=\"missing\">{}</p>",
                        esc(&tr!(
                            "IoMessages",
                            "(%1 more rows are left out)",
                            all - kept
                        ))
                    ));
                    self.warnings.push(tr!(
                        "IoMessages",
                        "A table is too large for paper: only its first %1 rows are shown.",
                        kept
                    ));
                }
                pos = end + 8;
                search = pos;
            }
            if pos > 0 {
                out.push_str(&body[pos..]);
                body = out;
            }
        }
        // Dates, reminders and priorities in words (as the Pandoc export writes them): emoji fonts
        // are colour bitmaps that a PDF does not show.
        body = replace_matches(&body, &CHIP, |m| {
            let words = chip_words(&m[1], &unescape(&m[2]));
            if words.is_empty() {
                return None;
            }
            Some(format!(
                "<span class=\"chip {}\">{}</span>",
                &m[1],
                esc(&words)
            ))
        });
        body = body.replace("<input type=\"checkbox\" disabled checked> ", CHECKED_MARK);
        body = body.replace("<input type=\"checkbox\" disabled> ", UNCHECKED_MARK);
        // A coloured highlight's CSS colour is #RRGGBBAA; QTextDocument would read eight digits as
        // Qt's #AARRGGBB (the red `#FF5582A6` became blue `#5582A6`): rgba() is the same in both.
        body = replace_matches(&body, &COLOURED_MARK, |m| {
            let hex = &m[1];
            let channel = |k: usize| i64::from_str_radix(&hex[k * 2..k * 2 + 2], 16).unwrap_or(0);
            let alpha = i64::from_str_radix(&m[2], 16).unwrap_or(0);
            // (rounded: Qt truncates alpha × 255)
            let opacity = format!("{:.3}", alpha as f64 / 255.0);
            Some(format!(
                "<span style=\"background-color:rgba({},{},{},{opacity})\">",
                channel(0),
                channel(1),
                channel(2),
            ))
        });
        body = body
            .replace("<mark>", "<span style=\"background-color:#f9e2a6\">")
            .replace("</mark>", "</span>");
        body.replace("<del>", "<s>").replace("</del>", "</s>")
    }
}
