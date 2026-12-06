//! Roam Research importer: the JSON export (pages with nested blocks). Daily pages become journal
//! pages, blocks become an outline, referenced blocks get their uid as block id
//! (`import_roam.cpp`).

use std::collections::HashSet;
use std::sync::LazyLock;

use brulion_dates::Date;
use brulion_markdown::lines::mask_inline_code;
use brulion_markdown::{LinkKind, Value, VariantMap};
use brulion_qtjson::{Object, Value as Json};
use brulion_tr::tr;
use brulion_util::paths;
use fancy_regex::Regex;

use crate::files::InputFile;
use crate::importer::{ImportOptions, ImportResult, Importer};
use crate::importutil::{ImportContext, map_lines_outside_code, note_with_frontmatter};
use crate::links::{replace_links, wiki_link};
use crate::logseq::{JournalTitleFormat, parse_journal_title};

const MAX_DEPTH: usize = 64;

/// `\s` and `\S` of PCRE without Unicode properties.
const WS: &str = r"[ \t\n\x0B\x0C\r]";
const NOT_WS: &str = r"[^ \t\n\x0B\x0C\r]";

fn is_roam_page(v: &Json) -> bool {
    let Some(o) = v.as_object() else {
        return false;
    };
    o.contains_key("title")
        && (o.contains_key("children")
            || o.contains_key("create-time")
            || o.contains_key("edit-time")
            || o.contains_key("uid"))
}

fn is_roam_export(doc: &Json) -> bool {
    // Empty unless the document is an array.
    doc.items().first().is_some_and(is_roam_page)
}

/// Roam uids may contain '_' (not allowed in block ids): mapped to '-'.
fn block_id(uid: &str) -> String {
    uid.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

/// Replace matches of `re` (found in `masked`, the line with code blanked) by `f(match, line)`.
fn replace_in_line(
    line: &str,
    re: &Regex,
    f: &dyn Fn(&fancy_regex::Captures<'_, str>, &str) -> String,
) -> String {
    let masked = mask_inline_code(line);
    let mut out = String::new();
    let mut last = 0;
    for m in re.captures_iter(masked.as_str()).flatten() {
        let whole = m.get(0).expect("group 0");
        out.push_str(&line[last..whole.start()]);
        out.push_str(&f(&m, line));
        last = whole.end();
    }
    if last == 0 {
        return line.to_owned();
    }
    out.push_str(&line[last..]);
    out
}

fn group<'a>(m: &fancy_regex::Captures<'_, str>, line: &'a str, n: usize) -> &'a str {
    m.get(n).map_or("", |g| &line[g.start()..g.end()])
}

/// Roam inline syntax → Brulion (outside code).
fn convert_roam_text(text: &str) -> String {
    static HIGHLIGHT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\^\^(.+?)\^\^").expect("valid pattern"));
    static ITALIC: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"(?<![_A-Za-z0-9])__(?={NOT_WS})(.+?)(?<={NOT_WS})__(?![_A-Za-z0-9])"
        ))
        .expect("valid pattern")
    });
    static BLOCK_EMBED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"\{{\{{{WS}*(?:\[\[)?embed(?:\]\])?{WS}*:{WS}*\(\({WS}*([^() \t\n\x0B\x0C\r]+){WS}*\)\){WS}*\}}\}}"
        ))
        .expect("valid pattern")
    });
    static PAGE_EMBED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"\{{\{{{WS}*(?:\[\[)?embed(?:\]\])?{WS}*:{WS}*\[\[(.+?)\]\]{WS}*\}}\}}"
        ))
        .expect("valid pattern")
    });
    static BLOCK_REF: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?<![!(])\(\(([A-Za-z0-9_-]{4,})\)\)").expect("valid pattern")
    });
    static ALIAS_LINK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\[([^\]\[]+)\]\(\[\[([^\]]+)\]\]\)").expect("valid pattern"));
    static TODO: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"\{{\{{{WS}*(?:\[\[)?(TODO|DONE)(?:\]\])?{WS}*\}}\}}{WS}?"
        ))
        .expect("valid pattern")
    });
    map_lines_outside_code(text, &|input: &str, _masked: &str| -> String {
        let mut line = input.to_owned();
        line = replace_in_line(&line, &BLOCK_EMBED, &|m, l| {
            format!("!(({}))", block_id(group(m, l, 1)))
        });
        line = replace_in_line(&line, &PAGE_EMBED, &|m, l| {
            format!("![[{}]]", group(m, l, 1))
        });
        line = replace_in_line(&line, &BLOCK_REF, &|m, l| {
            format!("(({}))", block_id(group(m, l, 1)))
        });
        line = replace_in_line(&line, &ALIAS_LINK, &|m, l| {
            format!("[[{}|{}]]", group(m, l, 2), group(m, l, 1))
        });
        line = replace_in_line(&line, &TODO, &|m, l| {
            if group(m, l, 1) == "DONE" {
                "[x] "
            } else {
                "[ ] "
            }
            .to_owned()
        });
        line = replace_in_line(&line, &HIGHLIGHT, &|m, l| format!("=={}==", group(m, l, 1)));
        line = replace_in_line(&line, &ITALIC, &|m, l| format!("*{}*", group(m, l, 1)));
        line
    })
}

/// Collect the uids of all `((uid))` references.
fn collect_refs(blocks: &[Json], refs: &mut HashSet<String>, depth: usize) {
    static REF: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\(\(([A-Za-z0-9_-]{4,})\)\)").expect("valid pattern"));
    if depth > MAX_DEPTH {
        return;
    }
    for b in blocks {
        let text = b.get("string").to_qstring();
        for m in REF.captures_iter(text.as_str()).flatten() {
            refs.insert(m[1].to_owned());
        }
        collect_refs(b.get("children").items(), refs, depth + 1);
    }
}

fn write_blocks(blocks: &[Json], depth: usize, refs: &HashSet<String>, out: &mut Vec<String>) {
    if depth > MAX_DEPTH {
        return;
    }
    let indent = "\t".repeat(depth);
    for b in blocks {
        let mut text = convert_roam_text(&b.get("string").to_qstring());
        text = text.replace("\r\n", "\n");
        let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
        let heading = b.get("heading").to_int();
        if (1..=6).contains(&heading)
            && !lines[0].starts_with("[ ] ")
            && !lines[0].starts_with("[x] ")
        {
            lines[0] = format!("{} {}", "#".repeat(heading as usize), lines[0]);
        }
        let uid = b.get("uid").to_qstring();
        let mut id_line = String::new();
        if !uid.is_empty() && refs.contains(&uid) {
            if lines[0].trim().starts_with("```") {
                id_line = format!("id:: {}", block_id(&uid));
            } else {
                lines[0].push_str(&format!(" ^{}", block_id(&uid)));
            }
        }
        out.push(format!("{indent}- {}", lines[0]));
        for line in &lines[1..] {
            out.push(if line.is_empty() {
                String::new()
            } else {
                format!("{indent}  {line}")
            });
        }
        if !id_line.is_empty() {
            out.push(format!("{indent}  {id_line}"));
        }
        write_blocks(b.get("children").items(), depth + 1, refs, out);
    }
}

struct RoamImporter;

impl Importer for RoamImporter {
    fn id(&self) -> &str {
        "roam"
    }
    fn name(&self) -> String {
        "Roam Research".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        ["*.json", "*.zip"].map(String::from).to_vec()
    }

    fn detect(&self, files: &[InputFile]) -> i32 {
        for f in files {
            if paths::extension(&f.path) == ".json"
                && brulion_qtjson::parse(&f.data).is_ok_and(|d| is_roam_export(&d))
            {
                return 90;
            }
        }
        0
    }

    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        static DAILY_UID: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(r"^([0-9]{2})-([0-9]{2})-([0-9]{4})$").expect("valid pattern")
        });
        let mut ctx = ImportContext::new(options, &self.name());
        let mut pages: Vec<Object> = Vec::new();
        for f in files {
            if paths::extension(&f.path) != ".json" {
                continue;
            }
            let Ok(doc) = brulion_qtjson::parse(&f.data) else {
                ctx.warn(&tr!(
                    "IoMessages",
                    "“%1” is not valid JSON and was skipped.",
                    f.path
                ));
                continue;
            };
            if !is_roam_export(&doc) {
                continue;
            }
            for v in doc.items() {
                let page = v.to_object();
                if page.contains_key("title") {
                    pages.push(page);
                }
            }
        }
        let mut refs: HashSet<String> = HashSet::new();
        for p in &pages {
            collect_refs(p.value("children").items(), &mut refs, 0);
        }

        let daily = [JournalTitleFormat::new("MMMM do, yyyy")];
        for p in &pages {
            let title = p.value("title").to_qstring().trim().to_owned();
            let mut date: Option<Date> = None;
            if let Some(m) = DAILY_UID.captures(&p.value("uid").to_qstring()) {
                let numbers: Vec<i32> = (1..=3)
                    .map(|i| brulion_qt::string_to_i32(&m[i]).unwrap_or(0))
                    .collect();
                date = i16::try_from(numbers[2])
                    .ok()
                    .zip(i8::try_from(numbers[0]).ok())
                    .zip(i8::try_from(numbers[1]).ok())
                    .and_then(|((y, mo), d)| Date::new(y, mo, d).ok());
            }
            if date.is_none() {
                date = daily[0].parse(&title);
            }
            let mut lines: Vec<String> = Vec::new();
            write_blocks(p.value("children").items(), 0, &refs, &mut lines);
            let body = convert_journal_links(&lines.join("\n"), &daily, &ctx);
            if let Some(date) = date {
                if !lines.is_empty() {
                    ctx.add_journal(date, &format!("{body}\n"));
                }
                continue;
            }
            let name = if title.is_empty() {
                tr!("IoMessages", "Untitled")
            } else {
                title
            };
            let path = ctx.claim_page(&name);
            let mut fm = VariantMap::new();
            if !brulion_qt::eq_ignoring_case(paths::page_title(&path), paths::basename(&name)) {
                fm.insert("aliases".to_owned(), Value::StringList(vec![name.clone()]));
            }
            ctx.add_page(&path, &note_with_frontmatter(&fm, &[], &body));
        }
        ctx.take()
    }
}

fn convert_journal_links(
    body: &str,
    formats: &[JournalTitleFormat],
    ctx: &ImportContext,
) -> String {
    replace_links(body, &|l| {
        if l.kind != LinkKind::Wiki && l.kind != LinkKind::Embed {
            return None;
        }
        let date = parse_journal_title(&l.target, formats)?;
        Some(wiki_link(
            &ctx.journal_link_target(date),
            &l.heading,
            &l.block_id,
            &l.display,
            l.kind == LinkKind::Embed,
        ))
    })
}

pub fn make_roam_importer() -> Box<dyn Importer> {
    Box::new(RoamImporter)
}
