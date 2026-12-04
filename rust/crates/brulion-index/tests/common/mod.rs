//! Shared by the index cache's tests: the frozen corpus with the C++'s record bodies, and
//! `dump_note` (tests/common/notedump.h: every field of a ParsedNote as text).
#![allow(dead_code)]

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
