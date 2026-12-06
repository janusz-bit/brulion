//! Evernote importer: .enex exports (XML with ENML note bodies and base64 resources)
//! (`import_evernote.cpp`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::LazyLock;

use brulion_markdown::tokens;
use brulion_markdown::{Value, VariantMap};
use brulion_qt::base64::decode_lenient;
use brulion_qt::{to_html_escaped, to_latin1};
use brulion_qxml::{ErrorKind, ReadElementText, Reader, TokenType};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::case_fold;
use jiff::Timestamp;
use jiff::civil::{Date, Time};
use jiff::tz::Offset;
use regex::Regex;

use crate::files::InputFile;
use crate::htmlmarkdown::{
    HtmlImage, HtmlToMarkdownOptions, escape_markdown_text, html_to_markdown, html_to_plain_text,
};
use crate::htmlutil::{FORMULA_CLOSE, FORMULA_OPEN, remove_elements};
use crate::importer::{ImportOptions, ImportResult, Importer};
use crate::importutil::{
    ImportContext, add_title_alias, attachment_link, extension_for_mime, normalize_newlines,
    note_with_frontmatter, page_segment, tag_name, wall_clock,
};
use crate::iomsg::plural;
use crate::links::{encode_link_path, wiki_link};
use crate::md5::md5_hex;

const MEDIA_SCHEME: &str = "evernote-media:";

#[derive(Debug, Default)]
struct Resource {
    data: Vec<u8>,
    mime: String,
    file_name: String,
    /// MD5 of the data (hex), referenced by `<en-media hash="…">`.
    hash: String,
}

#[derive(Debug, Default)]
struct EnexTask {
    title: String,
    done: bool,
    due: Option<Timestamp>,
}

#[derive(Debug, Default)]
struct Note {
    title: String,
    content: String,
    created: Option<Timestamp>,
    updated: Option<Timestamp>,
    tags: Vec<String>,
    source_url: String,
    author: String,
    reminder: Option<Timestamp>,
    reminder_done: Option<Timestamp>,
    resources: Vec<Resource>,
    tasks: Vec<EnexTask>,
}

/// "20261014T101010Z" (UTC).
fn enex_time(text: &str) -> Option<Timestamp> {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([0-9]{8})T([0-9]{6})Z$").expect("valid pattern"));
    let m = RE.captures(text.trim())?;
    let (d, t) = (&m[1], &m[2]);
    let date = Date::new(
        d[..4].parse().ok()?,
        d[4..6].parse().ok()?,
        d[6..].parse().ok()?,
    )
    .ok()?;
    let time = Time::new(
        t[..2].parse().ok()?,
        t[2..4].parse().ok()?,
        t[4..].parse().ok()?,
        0,
    )
    .ok()?;
    Offset::UTC.to_timestamp(date.to_datetime(time)).ok()
}

fn child_text(r: &mut Reader) -> String {
    String::from_utf16_lossy(&r.read_element_text(ReadElementText::IncludeChildElements))
}

fn name_is(r: &Reader, name: &str) -> bool {
    r.name().iter().copied().eq(name.encode_utf16())
}

fn read_resource(r: &mut Reader) -> Resource {
    let mut res = Resource::default();
    while r.read_next_start_element() {
        if name_is(r, "data") {
            // Line breaks and spaces are skipped like every character outside the alphabet.
            res.data = decode_lenient(&to_latin1(&child_text(r)));
        } else if name_is(r, "mime") {
            res.mime = child_text(r).trim().to_owned();
        } else if name_is(r, "resource-attributes") {
            while r.read_next_start_element() {
                if name_is(r, "file-name") {
                    res.file_name = child_text(r).trim().to_owned();
                } else {
                    r.skip_current_element();
                }
            }
        } else {
            r.skip_current_element();
        }
    }
    res.hash = md5_hex(&res.data);
    res
}

fn read_task(r: &mut Reader) -> EnexTask {
    let mut t = EnexTask::default();
    while r.read_next_start_element() {
        if name_is(r, "title") {
            t.title = child_text(r).trim().to_owned();
        } else if name_is(r, "taskStatus") {
            t.done = brulion_qt::eq_ignoring_case(child_text(r).trim(), "completed");
        } else if name_is(r, "dueDate") {
            t.due = enex_time(&child_text(r));
        } else {
            r.skip_current_element();
        }
    }
    t
}

fn read_note(r: &mut Reader) -> Note {
    let mut n = Note::default();
    while r.read_next_start_element() {
        if name_is(r, "title") {
            n.title = brulion_qt::simplified(&child_text(r));
        } else if name_is(r, "content") {
            n.content = child_text(r);
        } else if name_is(r, "created") {
            n.created = enex_time(&child_text(r));
        } else if name_is(r, "updated") {
            n.updated = enex_time(&child_text(r));
        } else if name_is(r, "tag") {
            n.tags.push(child_text(r).trim().to_owned());
        } else if name_is(r, "note-attributes") {
            while r.read_next_start_element() {
                if name_is(r, "source-url") {
                    n.source_url = child_text(r).trim().to_owned();
                } else if name_is(r, "author") {
                    n.author = child_text(r).trim().to_owned();
                } else if name_is(r, "reminder-time") {
                    n.reminder = enex_time(&child_text(r));
                } else if name_is(r, "reminder-done-time") {
                    n.reminder_done = enex_time(&child_text(r));
                } else {
                    r.skip_current_element();
                }
            }
        } else if name_is(r, "resource") {
            n.resources.push(read_resource(r));
        } else if name_is(r, "task") {
            n.tasks.push(read_task(r));
        } else {
            r.skip_current_element();
        }
    }
    n
}

/// Qt's text for the kind of error (the reader keeps the kind only).
fn error_text(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::None => "No error occurred",
        ErrorKind::NotWellFormed => "The document is not well-formed.",
        ErrorKind::PrematureEnd => "Premature end of document.",
        ErrorKind::UnexpectedElement => "Unexpected element.",
    }
}

fn parse_enex(xml: &[u8], file_name: &str, ctx: &mut ImportContext) -> Vec<Note> {
    let mut notes: Vec<Note> = Vec::new();
    let mut r = Reader::from_bytes(xml);
    while !r.at_end() {
        r.read_next();
        if r.token_type() == TokenType::StartElement && name_is(&r, "note") {
            notes.push(read_note(&mut r));
        }
    }
    if r.has_error() && r.error() != ErrorKind::PrematureEnd {
        // One arg() call: a "%2" in the file name must stay as it is. The line is counted from the
        // characters read (the reader keeps no line numbers).
        let text = String::from_utf8_lossy(xml);
        let units: Vec<u16> = text.encode_utf16().collect();
        let read = r.character_offset().min(units.len());
        let line = 1 + units[..read]
            .iter()
            .filter(|&&u| u == u16::from(b'\n'))
            .count();
        ctx.warn(&brulion_tr::arg(
            &plural(
                "“%1” is damaged (line %2: %3); %n note(s) were read.",
                notes.len() as i64,
            ),
            &[&file_name, &line, &error_text(r.error())],
        ));
    } else if r.has_error() {
        ctx.warn(&brulion_tr::arg(
            &plural(
                "“%1” is incomplete; %n note(s) were read.",
                notes.len() as i64,
            ),
            &[&file_name],
        ));
    }
    notes
}

/// End of the element starting at `from` (balanced `<div` / `</div>`), or `None`.
fn div_end(html: &str, from: usize) -> Option<usize> {
    static TAG: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)<(/?)div\b[^>]*>").expect("valid pattern"));
    let mut depth: i32 = 0;
    for m in TAG.captures_iter(&html[from..]) {
        depth += if m[1].is_empty() { 1 } else { -1 };
        if depth == 0 {
            return Some(from + m.get(0)?.end());
        }
    }
    None
}

/// ENML → HTML understood by `html_to_markdown`: en-todo → checkbox, en-media → `<img>` with a
/// media URL, code blocks → `<pre>`, encrypted parts and the formula marks (htmlutil: only
/// importers write them) removed.
fn enml_to_html(enml: &str, encrypted: &mut bool) -> String {
    static PROLOG: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)<\?xml[^>]*\?>|<!DOCTYPE[^>]*>").expect("valid"));
    static NOTE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)<(/?)en-note\b[^>]*>").expect("valid"));
    static TODO: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)<en-todo\b([^>]*?)/?>(?:[ \t\n\x0B\x0C\r]*</en-todo>)?").expect("valid")
    });
    static CHECKED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)\bchecked[ \t\n\x0B\x0C\r]*=[ \t\n\x0B\x0C\r]*["']?true"#).expect("valid")
    });
    static MEDIA: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)<en-media\b([^>]*?)/?>(?:[ \t\n\x0B\x0C\r]*</en-media>)?").expect("valid")
    });
    static HASH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"\bhash[ \t\n\x0B\x0C\r]*=[ \t\n\x0B\x0C\r]*["']([0-9a-fA-F]+)["']"#)
            .expect("valid")
    });
    static CODE_BLOCK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)<div\b[^>]*-en-codeblock[ \t\n\x0B\x0C\r]*:[ \t\n\x0B\x0C\r]*true[^>]*>")
            .expect("valid")
    });

    let mut enml: String = enml
        .chars()
        .filter(|&c| c != FORMULA_OPEN && c != FORMULA_CLOSE)
        .collect();
    enml = PROLOG.replace_all(&enml, "").into_owned();
    enml = NOTE.replace_all(&enml, "<${1}div>").into_owned();
    let (removed, was_encrypted) = remove_elements(&enml, &["en-crypt"]);
    enml = removed;
    if was_encrypted {
        *encrypted = true;
    }
    let mut out = String::new();
    let mut last = 0;
    for m in TODO.captures_iter(&enml) {
        let whole = m.get(0).expect("group 0");
        out.push_str(&enml[last..whole.start()]);
        out.push_str(if CHECKED.is_match(m.get(1).map_or("", |g| g.as_str())) {
            "<input type=\"checkbox\" checked>"
        } else {
            "<input type=\"checkbox\">"
        });
        last = whole.end();
    }
    out.push_str(&enml[last..]);
    enml = std::mem::take(&mut out);
    last = 0;
    for m in MEDIA.captures_iter(&enml) {
        let whole = m.get(0).expect("group 0");
        out.push_str(&enml[last..whole.start()]);
        if let Some(h) = HASH.captures(m.get(1).map_or("", |g| g.as_str())) {
            out.push_str(&format!(
                "<img src=\"{MEDIA_SCHEME}{}\">",
                brulion_util::unicode::to_lower(&h[1])
            ));
        }
        last = whole.end();
    }
    out.push_str(&enml[last..]);
    enml = std::mem::take(&mut out);
    // Code blocks: the text of the whole <div> subtree in a <pre>. One pass that copies the text
    // between them (the search goes on after the subtree; the <pre> holds no tags).
    last = 0;
    loop {
        let Some(m) = CODE_BLOCK.find(&enml[last..]) else {
            break;
        };
        let start = last + m.start();
        let Some(end) = div_end(&enml, start) else {
            break;
        };
        let code = html_to_plain_text(&enml[start..end]);
        out.push_str(&enml[last..start]);
        out.push_str(&format!("<pre>{}</pre>", to_html_escaped(&code)));
        last = end;
    }
    if last == 0 {
        return enml;
    }
    out.push_str(&enml[last..]);
    out
}

fn resource_file_name(res: &Resource) -> String {
    let mut name = res.file_name.clone();
    let ext = extension_for_mime(&res.mime);
    if name.is_empty() {
        name = format!(
            "{}{}{ext}",
            if res.mime.starts_with("image/") {
                "image-"
            } else {
                "attachment-"
            },
            &res.hash[..8]
        );
    } else if !ext.is_empty() && paths::extension(&name).is_empty() {
        name.push_str(&ext);
    }
    name
}

fn is_enex(path: &str) -> bool {
    paths::extension(path) == ".enex"
}

struct EvernoteImporter;

impl Importer for EvernoteImporter {
    fn id(&self) -> &str {
        "evernote"
    }
    fn name(&self) -> String {
        "Evernote".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        vec!["*.enex".to_owned()]
    }

    fn detect(&self, files: &[InputFile]) -> i32 {
        // Only .enex files: certain. An .enex among notes (a backup inside a vault) loses against
        // the importers of the notes.
        if !files.iter().any(|f| is_enex(&f.path)) {
            return 0;
        }
        if files.iter().all(|f| is_enex(&f.path)) {
            100
        } else {
            15
        }
    }

    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let ctx = Rc::new(RefCell::new(ImportContext::new(options, &self.name())));
        let enex: Vec<&InputFile> = files.iter().filter(|f| is_enex(&f.path)).collect();
        struct Parsed {
            notebook: String,
            notes: Vec<Note>,
        }
        let mut parsed: Vec<Parsed> = Vec::new();
        let mut titles: HashSet<String> = HashSet::new();
        for f in &enex {
            // Several notebooks: one folder per .enex file.
            let base = paths::basename(&f.path);
            let notebook = if enex.len() > 1 {
                page_segment(&base[..base.len() - 5])
            } else {
                String::new()
            };
            let notes = parse_enex(&f.data, base, &mut ctx.borrow_mut());
            for n in &notes {
                titles.insert(case_fold(&n.title));
            }
            parsed.push(Parsed { notebook, notes });
        }
        let titles = Rc::new(titles);
        for p in parsed {
            for n in p.notes {
                let title = if n.title.is_empty() {
                    tr!("IoMessages", "Untitled")
                } else {
                    n.title.clone()
                };
                let relative = if p.notebook.is_empty() {
                    page_segment(&title)
                } else {
                    format!("{}/{}", p.notebook, page_segment(&title))
                };
                let path = ctx.borrow_mut().claim_page(&relative);
                let content = note_content(n, &title, &titles, &ctx);
                ctx.borrow_mut().add_page(&path, &content);
            }
        }
        ctx.borrow_mut().take()
    }
}

fn note_content(
    n: Note,
    title: &str,
    titles: &Rc<HashSet<String>>,
    ctx: &Rc<RefCell<ImportContext>>,
) -> String {
    let zone = ctx.borrow().options().time_zone.clone();
    let resources = Rc::new(n.resources);
    let by_hash: Rc<HashMap<String, usize>> = Rc::new(
        resources
            .iter()
            .enumerate()
            .map(|(i, r)| (r.hash.clone(), i))
            .collect(),
    );
    let used: Rc<RefCell<HashSet<String>>> = Rc::default();
    let attachment = {
        let (ctx, resources) = (Rc::clone(ctx), Rc::clone(&resources));
        Rc::new(move |index: usize| -> String {
            let r = &resources[index];
            ctx.borrow_mut()
                .add_attachment(paths::basename(&resource_file_name(r)), &r.data)
        })
    };

    let image = {
        let (ctx, resources, by_hash, used, attachment) = (
            Rc::clone(ctx),
            Rc::clone(&resources),
            Rc::clone(&by_hash),
            Rc::clone(&used),
            Rc::clone(&attachment),
        );
        Rc::new(move |img: &HtmlImage| -> String {
            let Some(hash) = img.src.strip_prefix(MEDIA_SCHEME) else {
                let scheme = img
                    .src
                    .split(':')
                    .next()
                    .map(brulion_util::unicode::to_lower)
                    .unwrap_or_default();
                return if scheme == "http" || scheme == "https" {
                    format!(
                        "![{}]({})",
                        escape_markdown_text(&img.alt, false, true),
                        encode_link_path(&img.src)
                    )
                } else {
                    String::new()
                };
            };
            let Some(&index) = by_hash.get(hash) else {
                ctx.borrow_mut().warn(&tr!(
                    "IoMessages",
                    "Some attachments referenced by notes are missing in the export."
                ));
                return String::new();
            };
            let r = &resources[index];
            used.borrow_mut().insert(r.hash.clone());
            attachment_link(&attachment(index), &resource_file_name(r))
        })
    };
    let link = {
        let titles = Rc::clone(titles);
        Rc::new(move |href: &str, label: &str| -> Option<String> {
            // Links between notes ("evernote:///view/…") point to notes of the export by title.
            if !brulion_qt::starts_with_ignoring_case(href, "evernote:") {
                return None;
            }
            let plain = label.replace('\\', "").trim().to_owned();
            if !titles.contains(&case_fold(&plain)) {
                return Some(label.to_owned());
            }
            Some(wiki_link(&page_segment(&plain), "", "", "", false))
        })
    };
    let o = HtmlToMarkdownOptions {
        image: Some(image),
        link: Some(link),
        ..HtmlToMarkdownOptions::default()
    };

    let mut encrypted = false;
    let mut body = html_to_markdown(&enml_to_html(&n.content, &mut encrypted), &o).markdown;
    if encrypted {
        // warned once (ImportContext::warn())
        ctx.borrow_mut().warn(&tr!(
            "IoMessages",
            "Encrypted parts of notes cannot be imported and were left out."
        ));
    }
    let mut extra: Vec<String> = Vec::new();
    for (i, r) in resources.iter().enumerate() {
        if !used.borrow().contains(&r.hash) && !r.data.is_empty() {
            extra.push(attachment_link(&attachment(i), &resource_file_name(r)));
        }
    }
    if !extra.is_empty() {
        body = format!("{}\n\n{}", normalize_newlines(&body), extra.join("\n"));
    }

    // The reminder as a task above the text, the note's tasks below it.
    let mut text = String::new();
    if let Some(reminder) = &n.reminder {
        let done = n.reminder_done.is_some();
        text = format!(
            "{}{} {} {}",
            if done { "- [x] " } else { "- [ ] " },
            escape_markdown_text(title, false, false),
            tokens::REMINDER,
            wall_clock(reminder, &zone)
        );
        if let Some(done_at) = &n.reminder_done {
            text.push_str(&format!(
                " {} {}",
                tokens::DONE,
                brulion_dates::iso_date(done_at.to_zoned_datetime(zone.clone()).date())
            ));
        }
        text.push_str("\n\n");
    }
    text.push_str(&normalize_newlines(&body));
    let mut tasks: Vec<String> = Vec::new();
    for t in &n.tasks {
        let mut line = format!(
            "{}{}",
            if t.done { "- [x] " } else { "- [ ] " },
            escape_markdown_text(&t.title, false, false)
        );
        if let Some(due) = &t.due {
            line.push_str(&format!(" {} {}", tokens::DUE, wall_clock(due, &zone)));
        }
        tasks.push(line);
    }
    if !tasks.is_empty() {
        text.push_str(&format!("\n\n{}", tasks.join("\n")));
    }

    let mut fm = VariantMap::new();
    if let Some(created) = &n.created {
        fm.insert(
            "created".to_owned(),
            Value::String(wall_clock(created, &zone)),
        );
    }
    if let Some(updated) = &n.updated {
        fm.insert(
            "updated".to_owned(),
            Value::String(wall_clock(updated, &zone)),
        );
    }
    let tags: Vec<String> = n
        .tags
        .iter()
        .map(|t| tag_name(t))
        .filter(|t| !t.is_empty())
        .collect();
    if !tags.is_empty() {
        fm.insert("tags".to_owned(), Value::StringList(tags));
    }
    if !n.source_url.is_empty() {
        fm.insert("source".to_owned(), Value::String(n.source_url.clone()));
    }
    if !n.author.is_empty() {
        fm.insert("author".to_owned(), Value::String(n.author.clone()));
    }
    add_title_alias(&mut fm, &n.title);
    note_with_frontmatter(
        &fm,
        &[
            "aliases".to_owned(),
            "created".to_owned(),
            "updated".to_owned(),
            "tags".to_owned(),
            "source".to_owned(),
            "author".to_owned(),
        ],
        &text,
    )
}

pub fn make_evernote_importer() -> Box<dyn Importer> {
    Box::new(EvernoteImporter)
}
