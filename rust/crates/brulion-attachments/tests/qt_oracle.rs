//! The differential test against the C++ module: every session of `qt_oracle.txt.gz` (written by
//! `oracle/generate.py` from what `oracle/oracle.cpp` answered: records and manifests encoded and
//! decoded after damage, search filters, excerpts and the viewer's search text, searches of
//! generated notebooks, and the text of RTF, DOC and PPT files — generated, LibreOffice's, damaged
//! and cut) is run here and its dump must equal the C++'s byte for byte.
//!
//! BRULION_ATTACHMENTS_ORACLE_VERBOSE=1 prints every differing item;
//! BRULION_ATTACHMENTS_ORACLE_FILE=<path> runs another fixture.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use brulion_attachments::*;
use brulion_qt::geom::Rect;

const F: char = '\u{1f}';
const R: char = '\u{1e}';
const I: char = '\u{1d}';
const J: char = '\u{1c}';

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn num(v: f64) -> String {
    brulion_qt::number_g(v, 17)
}

fn int(s: &str) -> i64 {
    brulion_qt::string_to_i64(s).unwrap_or(0)
}

fn record_of(spec: &str) -> Record {
    let parts: Vec<&str> = spec.split(I).collect();
    let head: Vec<&str> = parts[0].split(',').collect();
    let mut r = Record {
        kind: Kind::from_u8(int(head[0]) as u8).expect("kind"),
        extractor: brulion_qt::string_to_u32(head[1], 10).unwrap_or(0),
        page_count: int(head[2]) as i32,
        locked: head[3] == "1",
        unreadable: head[4] == "1",
        pages: Vec::new(),
    };
    for page in &parts[1..] {
        let f: Vec<&str> = page.split(J).collect();
        let words = f[3]
            .split(';')
            .filter(|w| !w.is_empty())
            .map(|w| {
                let v: Vec<&str> = w.split(':').collect();
                let d = |s: &str| brulion_qt::to_double(s).unwrap_or(0.0);
                Word {
                    start: int(v[0]) as i32,
                    length: int(v[1]) as i32,
                    bounds: Rect::new(d(v[2]), d(v[3]), d(v[4]), d(v[5])),
                }
            })
            .collect();
        r.pages.push(Page {
            source: match f[0] {
                "1" => PageSource::TextLayer,
                "2" => PageSource::NeedsOcr,
                "3" => PageSource::Ocr,
                "4" => PageSource::OcrFailed,
                _ => PageSource::Unread,
            },
            text: f[1].to_owned(),
            ocr_languages: f[2].to_owned(),
            words,
        });
    }
    r
}

fn dump_page(p: &Page) -> String {
    let words: Vec<String> = p
        .words
        .iter()
        .map(|w| {
            [
                w.start.to_string(),
                w.length.to_string(),
                num(w.bounds.left()),
                num(w.bounds.top()),
                num(w.bounds.width()),
                num(w.bounds.height()),
            ]
            .join(":")
        })
        .collect();
    [
        (p.source as u8).to_string(),
        p.text.clone(),
        p.ocr_languages.clone(),
        words.join(";"),
    ]
    .join(&J.to_string())
}

fn dump_opt_page(p: Option<Page>) -> String {
    p.as_ref().map_or("-".to_owned(), dump_page)
}

fn b(v: bool) -> String {
    u8::from(v).to_string()
}

fn dump_record(r: Option<Record>) -> String {
    let Some(r) = r else { return "-".to_owned() };
    let mut out = vec![format!(
        "{},{},{},{},{}",
        r.kind as u8,
        r.extractor,
        r.page_count,
        b(r.locked),
        b(r.unreadable)
    )];
    out.extend(r.pages.iter().map(dump_page));
    out.join(&I.to_string())
}

fn dump_info(i: Option<RecordInfo>) -> String {
    let Some(i) = i else { return "-".to_owned() };
    let sources: Vec<String> = i.sources.iter().map(|s| (*s as u8).to_string()).collect();
    [
        (i.kind as u8).to_string(),
        i.extractor.to_string(),
        i.page_count.to_string(),
        b(i.locked),
        b(i.unreadable),
        sources.join(","),
    ]
    .join(&J.to_string())
}

fn mutate(mut bytes: Vec<u8>, mutations: &str, cut: &str) -> Vec<u8> {
    for m in mutations.split(',').filter(|m| !m.is_empty()) {
        if bytes.is_empty() {
            break;
        }
        let (pos, byte) = m.split_once(':').expect("mutation");
        let n = bytes.len() as i64;
        bytes[(int(pos) % n) as usize] = int(byte) as u8;
    }
    let c = int(cut);
    if c >= 0 {
        bytes.truncate((c % (bytes.len() as i64 + 1)) as usize);
    }
    bytes
}

fn dump_hits(hits: &[Hit]) -> String {
    hits.iter()
        .map(|h| {
            [
                h.path.clone(),
                (h.kind as u8).to_string(),
                h.page.to_string(),
                h.matched_pages.to_string(),
                h.page_count.to_string(),
                num(h.score),
                h.literal.to_string(),
                b(h.ocr),
                b(h.name_only),
                h.terms.join(","),
                h.excerpt.clone(),
                h.find.clone(),
            ]
            .join(&J.to_string())
        })
        .collect::<Vec<_>>()
        .join(&I.to_string())
}

fn office_file(name: &str) -> Vec<u8> {
    match name {
        "stary.doc" => include_bytes!("../../../../tests/data/office/stary.doc").to_vec(),
        "ascii.doc" => include_bytes!("../../../../tests/data/office/ascii.doc").to_vec(),
        "slajdy.ppt" => include_bytes!("../../../../tests/data/office/slajdy.ppt").to_vec(),
        _ => Vec::new(),
    }
}

fn session(script: &str) -> String {
    let mut out = Vec::new();
    for record in script.split(R) {
        let f: Vec<&str> = record.split(F).collect();
        match f[0] {
            "E" => {
                let encoded = encode_record(&record_of(f[1]));
                let bytes = mutate(encoded.clone(), f[2], f[3]);
                out.push(
                    [
                        hex(&encoded),
                        dump_record(decode_record(&bytes)),
                        dump_info(decode_record_info(&bytes)),
                        dump_opt_page(decode_record_page(&bytes, 1)),
                        dump_opt_page(decode_record_page(&bytes, 2)),
                        dump_opt_page(decode_record_page(&bytes, 3)),
                        dump_opt_page(read_record_page(&mut Cursor::new(bytes.clone()), 2)),
                    ]
                    .join(&F.to_string()),
                );
            }
            "M" => {
                let mut m = Manifest::new();
                for e in f[1].split(J).filter(|e| !e.is_empty()) {
                    let v: Vec<&str> = e.split(I).collect();
                    m.insert(
                        v[0].to_owned(),
                        ManifestEntry {
                            size: int(v[1]),
                            mtime: int(v[2]),
                            hash: unhex(v[3]),
                        },
                    );
                }
                let encoded = encode_manifest(&m);
                let back = decode_manifest(&mutate(encoded.clone(), f[2], f[3]));
                let mut entries = Vec::new();
                if let Some(back) = &back {
                    let mut paths: Vec<&String> = back.keys().collect();
                    paths.sort_by(|a, b| brulion_util::strings::utf16_cmp(a, b));
                    for p in paths {
                        let e = &back[p];
                        entries.push(format!("{p}{I}{}{I}{}{I}{}", e.size, e.mtime, hex(&e.hash)));
                    }
                }
                out.push(format!(
                    "{}{F}{}{}",
                    hex(&encoded),
                    if back.is_some() { "+" } else { "-" },
                    entries.join(&J.to_string())
                ));
            }
            "F" => {
                let s = parse_search_filters(f[1]);
                out.push(format!("{}{F}{}{F}{}", s.text, s.scopes, b(s.filtered)));
            }
            "X" => {
                let terms: Vec<String> = f[2]
                    .split(I)
                    .filter(|t| !t.is_empty())
                    .map(str::to_owned)
                    .collect();
                out.push(excerpt(f[1], &terms, int(f[3]).max(0) as usize));
            }
            "T" => {
                let terms: Vec<String> = f[3]
                    .split(I)
                    .filter(|t| !t.is_empty())
                    .map(str::to_owned)
                    .collect();
                out.push(find_text(f[1], f[2], &terms));
            }
            "S" => {
                let mut s = AttachmentSearch::new();
                let mut records: HashMap<String, Record> = HashMap::new();
                for file in f[1].split(I).filter(|x| !x.is_empty()) {
                    let (path, spec) = file.split_once(J).expect("file");
                    let r = record_of(
                        &spec
                            .replace('\u{1b}', &I.to_string())
                            .replace('\u{1a}', &J.to_string()),
                    );
                    s.set(AttachmentSearch::prepare(path, &r));
                    records.insert(path.to_owned(), r);
                }
                let page_text = |path: &str, page: usize| -> Option<Page> {
                    let r = records.get(path)?;
                    (page >= 1 && page <= r.pages.len()).then(|| r.pages[page - 1].clone())
                };
                let results: Vec<String> = f[2]
                    .split(I)
                    .filter(|q| !q.is_empty())
                    .map(|q| {
                        let v: Vec<&str> = q.split(J).collect();
                        let hits = s.search(
                            v[0],
                            int(v[1]).max(0) as usize,
                            int(v[2]) as u8,
                            Some(&page_text),
                        );
                        dump_hits(&hits)
                    })
                    .collect();
                out.push(results.join("\u{1b}"));
            }
            "D" => {
                let format = match f[1] {
                    "rtf" => DocumentFormat::Rtf,
                    "doc" => DocumentFormat::Doc,
                    _ => DocumentFormat::Ppt,
                };
                let limits = DocumentLimits {
                    max_text_chars: int(f[5]).max(0) as usize,
                    part_chars: int(f[6]).max(0) as usize,
                    max_part_bytes: int(f[7]).max(0) as u64,
                    ..DocumentLimits::default()
                };
                let bytes = match f[2].strip_prefix('@') {
                    Some(name) => office_file(name),
                    None => unhex(f[2]),
                };
                let bytes = mutate(bytes, f[3], f[4]);
                let t =
                    extract_document_text(&mut Cursor::new(bytes), format, &limits, &mut || false);
                out.push(t.map_or("-".to_owned(), |t| {
                    format!(
                        "{}{F}{}{F}{}",
                        t.status as u8,
                        b(t.truncated),
                        t.pages.join(&I.to_string())
                    )
                }));
            }
            other => panic!("unknown record {other}"),
        }
    }
    out.join(&R.to_string())
}

#[test]
fn matches_the_cpp_module() {
    let bytes = match std::env::var_os("BRULION_ATTACHMENTS_ORACLE_FILE") {
        Some(path) => std::fs::read(path).expect("fixture file"),
        None => include_bytes!("qt_oracle.txt.gz").to_vec(),
    };
    let mut text = String::new();
    flate2::read::GzDecoder::new(&bytes[..])
        .read_to_string(&mut text)
        .expect("fixture");
    let verbose = std::env::var_os("BRULION_ATTACHMENTS_ORACLE_VERBOSE").is_some();
    let (mut items, mut differing, mut shown) = (0, 0, 0);
    for (n, line) in text.lines().enumerate() {
        let (input, answer) = line.split_once('\t').expect("tab");
        let script = String::from_utf8(unhex(input)).expect("utf-8");
        let expected = String::from_utf8(unhex(answer)).expect("utf-8");
        let got = session(&script);
        let asked: Vec<&str> = script.split(R).collect();
        let (e, g): (Vec<&str>, Vec<&str>) = (expected.split(R).collect(), got.split(R).collect());
        assert_eq!(e.len(), g.len(), "session {n}: items");
        for (i, (x, y)) in e.iter().zip(g.iter()).enumerate() {
            items += 1;
            if x != y {
                differing += 1;
                if verbose || shown < 4 {
                    shown += 1;
                    let at = x
                        .char_indices()
                        .zip(y.chars())
                        .find(|((_, a), b)| a != b)
                        .map_or(x.len().min(y.len()), |((k, _), _)| k);
                    let from = x[..at].char_indices().rev().nth(60).map_or(0, |(k, _)| k);
                    eprintln!(
                        "session {n} item {i}: {:?}\n  C++:  …{:?}\n  Rust: …{:?}",
                        asked
                            .get(i)
                            .map(|a| a.chars().take(200).collect::<String>()),
                        x[from..].chars().take(200).collect::<String>(),
                        y.get(from..)
                            .unwrap_or("")
                            .chars()
                            .take(200)
                            .collect::<String>()
                    );
                }
            }
        }
    }
    eprintln!("{items} items, {differing} differing");
    assert_eq!(differing, 0);
}
