//! A small but realistic vault for index tests (`tests/core/index/fixture.h`): Polish journals and
//! pages, aliases (frontmatter and Logseq `alias::`), block ids and references, tasks with dates
//! and priorities, reminders and alarms, tags (frontmatter, inline, nested, Logseq `tags::`),
//! attachments, a duplicate page name, links to a missing page and code that must be ignored.
//!
//! "Today" for the fixture: Wednesday 2026-10-14.
//!
//! The C++ tests count `changed()` with a `QSignalSpy` and let the event loop deliver it; here the
//! host's side of that is explicit: `take_changed()` is the zero timer firing at the next turn of
//! the event loop (true when the C++ would emit), `end_batch()` returning true is the emission of
//! the outermost `endBatch()`. The full-text index's background timer is `flush_search()` /
//! `search_step()` called by the test.
#![allow(dead_code)]

pub mod compare;

use brulion_index::VaultIndex;
use jiff::civil::Date;

pub const TODAY: Date = jiff::civil::date(2026, 10, 14);

pub fn lines(l: &[&str]) -> String {
    l.join("\n")
}

pub fn vault() -> Vec<(&'static str, String)> {
    vec![
        (
            "journals/2026-10-12.md",
            lines(&[
                "- Spotkanie z [[Jan Kowalski]] w sprawie [[Projekty/Dom|domu]] #praca",
                "  - [ ] Wysłać ofertę 📅 2026-10-13",
                "  - notatka o żółwiu i zółwiach",
                "- Przeczytałem artykuł o remont w gazecie",
            ]),
        ),
        (
            "journals/2026-10-13.md",
            lines(&[
                "- [x] Zadzwonić do hydraulika 📅 2026-10-13 ✅ 2026-10-13",
                "- [ ] Kupić farbę ⏳ 2026-10-15 🔼 #zakupy",
                "- Pomysł na ((plan01))",
                "- DOING Pisanie raportu [#A] 📅 2026-10-20 #praca/raporty",
            ]),
        ),
        (
            "journals/2026-10-14.md",
            lines(&[
                "- [ ] Odebrać paczkę 📅 2026-10-14 ⏰ 2026-10-14 17:30",
                "- [/] Malowanie salonu 📅 2026-10-16 🛫 2026-10-14 #dom",
                "- Dzisiaj rozmawiałem z Jan Kowalski o dom i Dom Jana.",
                "- Kod: `Dom` oraz https://example.com/Dom i #Dom",
                "- ⏰! 2026-10-15 06:30 Pobudka na lotnisko",
                "- Wczorajsze przypomnienie ⏰ 2026-10-13 08:00",
            ]),
        ),
        (
            "Projekty/Dom.md",
            lines(&[
                "---",
                "aliases: [Remont, Dom Jana]",
                "tags: [Projekt]",
                "---",
                "# Dom",
                "",
                "Plan remontu domu w Krakowie. ^plan01",
                "",
                "- [ ] Kupić płytki 📅 2026-10-10 ⏫ #zakupy",
                "- [ ] Zamówić ekipę 📅 2026-10-18 ➕ 2026-10-01",
                "- [-] Anulowane zadanie 📅 2026-10-01",
                "- Lista: [[Budżet]] i [[Nieistniejąca strona]]",
                "- ![[salon.png]] oraz ![[plan.pdf]] i ![[brak.png]]",
                "- Sekcja #Remont/Łazienka",
                "  - [ ] Wybrać baterię 📅 2026-10-25",
            ]),
        ),
        (
            "Projekty/Budżet.md",
            lines(&[
                "# Budżet",
                "",
                "```calc",
                "farba = 120",
                "[[Dom]] #nietag",
                "```",
                "",
                "- Koszty [[Dom]] razem",
                "- Zobacz [[Projekty/Dom#^plan01]]",
                "- Farba: [lista](../Zakupy.md) ^koszty",
            ]),
        ),
        (
            "Zakupy.md",
            lines(&[
                "tags:: zakupy",
                "",
                "- [ ] Mleko",
                "- [ ] Chleb 🔽",
                "- Żółw dla dzieci",
                "- Wstęp: ((koszty))",
            ]),
        ),
        (
            "Ludzie/Jan Kowalski.md",
            lines(&[
                "alias:: Janek",
                "",
                "- Telefon: 123 456 789",
                "- Pracuje przy [[Remont|remoncie]]",
            ]),
        ),
        (
            "Archiwum/Stare/Dom.md",
            lines(&["# Stary dom", "", "- Stare notatki o domu"]),
        ),
        (
            "Notatki.md",
            lines(&[
                "- Zobacz [[dom]], [[Remont]] i [[Janek]]",
                "- Zdjęcie ![](assets/salon.png)",
                "- Kolejny link do [[Nieistniejąca strona]]",
                "- [ ] Bez daty #praca",
            ]),
        ),
    ]
}

pub const ATTACHMENTS: [&str; 2] = ["assets/salon.png", "plan.pdf"];

/// Fills `index` with the whole fixture vault (in the order above, attachments last).
pub fn build(index: &mut VaultIndex) {
    for (path, content) in vault() {
        index.update(path, &content);
    }
    for p in ATTACHMENTS {
        index.update(p, "");
    }
}

/// A fresh index of the fixture.
pub fn built() -> VaultIndex {
    let mut index = VaultIndex::default();
    build(&mut index);
    index
}

/// The text of the block an item points at.
pub fn block_text(index: &VaultIndex, path: &str, block: usize) -> String {
    index
        .note(path)
        .and_then(|n| n.blocks.get(block))
        .map(|b| b.text.as_str().to_owned())
        .unwrap_or_default()
}

/// Paths as plain strings.
pub fn strs<T: AsRef<str>>(paths: &[T]) -> Vec<String> {
    paths.iter().map(|p| p.as_ref().to_owned()).collect()
}

pub fn date(y: i16, m: i8, d: i8) -> Date {
    jiff::civil::date(y, m, d)
}

/// The content of a note as a String ("" when unknown).
pub fn content(index: &VaultIndex, path: &str) -> String {
    index
        .content(path)
        .map(|c| c.to_string())
        .unwrap_or_default()
}

// ---- the index cache's tests ----------------------------------------------------------------
// Shared by the index cache's tests: the frozen corpus with the C++'s record bodies, and
// `dump_note` (tests/common/notedump.h: every field of a ParsedNote as text).

use std::io::Read;

use brulion_markdown::{ParsedNote, Value};

pub fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn read_gz(path: &str) -> String {
    let file = std::fs::read(path).expect(path);
    let mut out = String::new();
    flate2::read::GzDecoder::new(&file[..])
        .read_to_string(&mut out)
        .expect("gzip");
    out
}

/// A note of the frozen corpus (tests/common/notecorpus.h) and the C++'s record body of it.
#[derive(Debug, Clone)]
pub struct CorpusNote {
    pub path: String,
    pub content: String,
    /// `None`: the C++ wrote no record.
    pub body: Option<Vec<u8>>,
    /// The C++ text holds a lone surrogate (Rust has U+FFFD in its place: other bytes).
    pub lone_surrogate: bool,
}

pub fn corpus() -> Vec<CorpusNote> {
    let text = read_gz(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/cache_corpus.txt.gz"
    ));
    let mut out = Vec::new();
    for line in text.lines() {
        if line == "end" {
            break;
        }
        let f: Vec<&str> = line.split('\t').collect();
        let content_bytes = unhex(f[1]);
        out.push(CorpusNote {
            path: String::from_utf8(unhex(f[0])).expect("path"),
            lone_surrogate: f.get(3) == Some(&"1"),
            content: String::from_utf8_lossy(&content_bytes).into_owned(),
            body: (f[2] != "-").then(|| unhex(f[2])),
        });
    }
    out
}

fn value(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => format!("bool:{b}"),
        Value::Int(n) => format!("int:{n}"),
        Value::Double(d) => format!("double:{:?}", d.to_bits()),
        Value::String(s) => format!("str:{s:?}"),
        Value::StringList(l) => format!("strs:{l:?}"),
        Value::List(l) => format!("[{}]", l.iter().map(value).collect::<Vec<_>>().join(",")),
        Value::Map(m) => format!(
            "{{{}}}",
            m.iter()
                .map(|(k, v)| format!("{k:?}={}", value(v)))
                .collect::<Vec<_>>()
                .join(",")
        ),
        Value::Date(d) => format!("date:{d}"),
        Value::DateTime(d) => format!("datetime:{d}"),
    }
}

fn map(m: &std::collections::BTreeMap<String, Value>) -> String {
    value(&Value::Map(m.clone()))
}

/// Every field of `note`, one line per item.
pub fn dump_note(note: &ParsedNote) -> String {
    let mut out = vec![
        format!("path {:?}", note.path),
        format!("title {:?}", note.title),
        format!("frontmatter {}", map(&note.frontmatter)),
        format!("properties {}", map(&note.properties)),
        format!("aliases {:?}", note.aliases),
        format!("tags {:?}", note.tags),
        format!("journal {:?}", note.journal_date),
    ];
    for (i, b) in note.blocks.iter().enumerate() {
        out.push(format!(
            "block {i} id={:?} kind={:?} L{}-{} own={} depth={} h={} lang={:?} raw={:?} text={:?} \
             props={} task={:?} reminders={:?} tags={:?} children={:?} parent={:?}",
            b.id,
            b.kind,
            b.line,
            b.end_line,
            b.own_end_line,
            b.depth,
            b.heading_level,
            b.lang,
            b.raw.as_str(),
            b.text.as_str(),
            map(&b.properties),
            b.task,
            b.reminders,
            b.tags,
            b.children,
            b.parent
        ));
    }
    for l in &note.links {
        out.push(format!("{l:?}"));
    }
    for h in &note.headings {
        out.push(format!("{h:?}"));
    }
    for t in &note.tasks {
        out.push(format!("{t:?}"));
    }
    for r in &note.reminders {
        out.push(format!("{r:?}"));
    }
    out.push(format!("blockIds {:?}", note.block_ids));
    out.join("\n")
}
