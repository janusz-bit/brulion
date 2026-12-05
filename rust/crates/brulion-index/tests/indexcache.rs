//! tests/core/index/tst_index_cache.cpp, the parts without a VaultIndex: parsed notes round-trip
//! exactly (the frozen corpus and the live guide notes), the records' encoding is frozen by a
//! golden digest, a record decoded for another text never points past it, values the format
//! cannot hold make no record, every identity field is checked, and hostile input — truncation,
//! flipped bytes, absurd lengths and counts, deep nesting, overlapping or copied records — is
//! refused without panicking. Plus the Writer's steps (Snapshot::take and SnapshotTaker read the
//! VaultIndex: their tests come with it).

mod common;

use std::sync::Arc;

use brulion_index::indexcache::*;
use brulion_markdown::{ParsedNote, Value, VaultConfig, parse_note_shared};
use common::*;
use sha2::{Digest, Sha256};

/// SHA-256 (first 16 bytes, hex) of the record bodies of the frozen corpus (but the notes UTF-8
/// cannot carry: lone surrogates) — the C++ module's bodies give it too: changes only with
/// the encoding — then bump FORMAT_VERSION and record the new digest. (The C++'s kCacheDigest
/// also covers the search section: the full-text index's codec checks that part.)
const RECORDS_DIGEST: &str = "71a0e9293767394c2791364b73d2dd6d";

fn parse(path: &str, content: &Arc<str>) -> ParsedNote {
    parse_note_shared(
        path,
        content,
        &VaultConfig::default(),
        &jiff::tz::TimeZone::UTC,
    )
}

/// The documentation pages of every language (guide/<language>/*.md), as "<language>/<name>".
fn guide_notes() -> Vec<(String, String)> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../src/app/shell/guide");
    let mut out = Vec::new();
    let mut languages: Vec<_> = std::fs::read_dir(root)
        .expect("guide")
        .flatten()
        .filter(|e| e.path().is_dir())
        .collect();
    languages.sort_by_key(|e| e.file_name());
    for language in languages {
        let mut pages: Vec<_> = std::fs::read_dir(language.path())
            .expect("language")
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
            .collect();
        pages.sort_by_key(|e| e.file_name());
        for page in pages {
            out.push((
                format!(
                    "{}/{}",
                    language.file_name().to_string_lossy(),
                    page.file_name().to_string_lossy()
                ),
                std::fs::read_to_string(page.path()).expect("page"),
            ));
        }
    }
    out
}

fn same_buffer(a: &Arc<str>, b: &Arc<str>) -> bool {
    Arc::ptr_eq(a, b)
}

#[test]
fn round_trip() {
    let mut notes: Vec<(String, String)> =
        corpus().into_iter().map(|n| (n.path, n.content)).collect();
    let guide = guide_notes();
    assert!(guide.len() > 30, "the guide's pages: {}", guide.len());
    notes.extend(guide);
    for (path, content) in notes {
        let content: Arc<str> = Arc::from(content.as_str());
        let parsed = parse(&path, &content);
        let body = encode_note(&parsed, &content).expect(&path);
        let decoded = decode_note(&body, &path, &content, &VaultConfig::default())
            .unwrap_or_else(|| panic!("{path} does not decode"));
        assert_eq!(dump_note(&decoded), dump_note(&parsed), "{path}");
        for (i, b) in decoded.blocks.iter().enumerate() {
            if b.raw.is_slice() {
                assert!(same_buffer(b.raw.buffer(), &content), "{path}");
            }
            // The parse's slices within the raw lines come back as the same slices.
            let p = &parsed.blocks[i];
            if p.text.is_slice()
                && b.raw.is_slice()
                && p.text.from() >= p.raw.from()
                && p.text.to() <= p.raw.to()
            {
                assert!(b.text.is_slice(), "{path} block {i}");
                assert_eq!(b.text.from(), p.text.from(), "{path} block {i}");
            }
            if b.text.is_slice() {
                assert!(same_buffer(b.text.buffer(), &content), "{path}");
            }
        }
        // Not one byte more is accepted, nor one less.
        let mut longer = body.clone();
        longer.push(0);
        assert!(decode_note(&longer, &path, &content, &VaultConfig::default()).is_none());
        if !body.is_empty() {
            assert!(
                decode_note(
                    &body[..body.len() - 1],
                    &path,
                    &content,
                    &VaultConfig::default()
                )
                .is_none(),
                "{path}"
            );
        }
    }
}

/// `text` filled up with 'ż' to the UTF-16 length of `like` (QString::resize).
fn pad(text: &str, like: &str) -> String {
    let mut out = text.to_owned();
    let units = brulion_util::strings::utf16_len(like);
    while brulion_util::strings::utf16_len(&out) < units {
        out.push('ż');
    }
    out
}

// A record decoded for another text of the same length (what a content-key collision —
// accidental or forged by a sync peer — would hand decode_note()): no line number it yields lies
// past the end of that text. Texts with as many lines decode (only the key tells them apart),
// texts with fewer lines are refused.
#[test]
fn record_of_another_text() {
    let note =
        "# Zażółć gęślą jaźń\n- [ ] zadanie ⏰ 2026-10-29 09:00\n- link [[Łódź]]\n  - dziecko\n";
    let task = "- a\n- b\n- [ ] c ⏰ 2026-10-29 09:00";
    let rows: Vec<(&str, &str, String, bool)> = vec![
        ("one line", note, pad("# Zażółć gęślą jaźń ", note), false),
        (
            "no line breaks at all",
            note,
            "ą".repeat(brulion_util::strings::utf16_len(note)),
            false,
        ),
        ("empty lines only", note, pad("\n\n", note), false),
        ("CR LF is one break", note, pad("a\r\nb\r\n", note), false),
        ("lone CR is a break", note, pad("a\rb\rc\rd", note), true),
        (
            "the same lines, other words",
            note,
            pad("# Ćma\n- źdźbło\n- łąka\n  - ś\n", note),
            true,
        ),
        (
            "a task on the last line",
            task,
            pad("- a\n- b ", task),
            false,
        ),
        ("a task, as many lines", task, pad("- x\n- y\n", task), true),
    ];
    let config = VaultConfig::default();
    for (name, written, other, decodes) in rows {
        assert_eq!(
            brulion_util::strings::utf16_len(&other),
            brulion_util::strings::utf16_len(written),
            "{name}"
        );
        let written: Arc<str> = Arc::from(written);
        let body = encode_note(&parse("a.md", &written), &written).expect(name);
        assert!(
            decode_note(&body, "a.md", &written, &config).is_some(),
            "{name}"
        );
        let other: Arc<str> = Arc::from(other.as_str());
        let decoded = decode_note(&body, "a.md", &other, &config);
        assert_eq!(decoded.is_some(), decodes, "{name}");
        let Some(decoded) = decoded else { continue };
        let lines = brulion_text::split_lines(&other).len();
        for b in &decoded.blocks {
            assert!(b.end_line < lines && b.own_end_line < lines, "{name}");
            if let Some(t) = &b.task {
                assert!(t.line < lines, "{name}");
            }
            for r in &b.reminders {
                assert!(r.line < lines, "{name}");
            }
        }
        for l in &decoded.links {
            assert!(l.line < lines && l.to <= other.len(), "{name}");
        }
    }
}

// A frontmatter value the format cannot hold: no record (the note is parsed on load).
#[test]
fn unsupported_values_are_not_encoded() {
    let content: Arc<str> = Arc::from("---\nx: 1\n---\n- a\n");
    let mut note = parse("a.md", &content);
    assert!(encode_note(&note, &content).is_some());
    note.frontmatter
        .insert("data".into(), Value::Date(jiff::civil::date(2026, 10, 29)));
    assert!(encode_note(&note, &content).is_none());
    let mut deep = Value::List(vec![]);
    for _ in 0..40 {
        deep = Value::List(vec![deep]);
    }
    note.frontmatter.insert("data".into(), deep);
    assert!(encode_note(&note, "").is_none());
}

#[test]
fn records_digest() {
    let mut hash = Sha256::new();
    for n in corpus().into_iter().filter(|n| !n.lone_surrogate) {
        let content: Arc<str> = Arc::from(n.content.as_str());
        hash.update(encode_note(&parse(&n.path, &content), &content).expect("record"));
    }
    let digest = hex(&hash.finalize()[..16]);
    assert_eq!(
        digest, RECORDS_DIGEST,
        "the index cache's encoding changed: bump FORMAT_VERSION and update RECORDS_DIGEST"
    );
}

// ---- whole files ----------------------------------------------------------------------------------

fn test_identity() -> Identity {
    Identity::current(&VaultConfig::default(), "vault-żółw", 2, "6.12.0", "0.36.8")
}

/// The corpus as an index would snapshot it (paths in QString order; the C++ test's fakeStat:
/// size 1000 + the path's length in UTF-16 units, one modification time), with `search` as its
/// search section.
fn corpus_snapshot(search: Option<Arc<dyn SearchSection>>) -> SnapshotData {
    let mut notes: Vec<CorpusNote> = corpus();
    notes.sort_by(|a, b| brulion_util::strings::utf16_cmp(&a.path, &b.path));
    SnapshotData {
        identity: test_identity(),
        notes: notes
            .into_iter()
            .map(|n| {
                let content: Arc<str> = Arc::from(n.content.as_str());
                SnapshotNote {
                    stat: Some(FileStat {
                        size: 1000 + brulion_util::strings::utf16_len(&n.path) as i64,
                        mtime_ms: 1_700_000_000_000,
                    }),
                    note: Some(Arc::new(parse(&n.path, &content))),
                    content_key: content_key(&content),
                    content: Some(content),
                    path: n.path,
                }
            })
            .collect(),
        search,
        search_complete: true,
    }
}

fn fake_search() -> Arc<dyn SearchSection> {
    Arc::new(EncodedSearch(
        "żółw spotkanie zadanie".repeat(40).into_bytes(),
    ))
}

fn corpus_file() -> Vec<u8> {
    encode(Arc::new(corpus_snapshot(Some(fake_search()))))
}

/// The corpus notes of `reader` (those whose record overlaps [from, to)) decoded for their text:
/// `None` when one decodes to something else than its parse, else how many decoded.
fn check_decoded_notes(reader: &Reader, from: usize, to: usize) -> Option<usize> {
    // The corpus with the dumps of its parses (computed once).
    static DUMPS: std::sync::OnceLock<Vec<(String, Arc<str>, String)>> = std::sync::OnceLock::new();
    let dumps = DUMPS.get_or_init(|| {
        corpus()
            .into_iter()
            .map(|n| {
                let content: Arc<str> = Arc::from(n.content.as_str());
                let dump = dump_note(&parse(&n.path, &content));
                (n.path, content, dump)
            })
            .collect()
    });
    let mut decoded = 0;
    for (path, content, dump) in dumps {
        let Some(r) = reader.find(path) else {
            continue;
        };
        if (r.offset + r.length + 8) as usize <= from || r.offset as usize >= to {
            continue;
        }
        let Some(note) = reader.decode_note(r, path, content, &VaultConfig::default()) else {
            continue;
        };
        decoded += 1;
        if dump_note(&note) != *dump {
            return None;
        }
    }
    Some(decoded)
}

#[test]
fn identity() {
    let file = corpus_file();
    assert!(Reader::open(file.clone(), &test_identity()).is_ok());
    for field in [
        "format",
        "parser",
        "search",
        "qt",
        "app",
        "journalsFolder",
        "journalFileFormat",
        "defaultReminderTime",
        "vault",
    ] {
        let mut other = test_identity();
        let mut config = VaultConfig::default();
        match field {
            "format" => other.format += 1,
            "parser" => other.parser += 1,
            "search" => other.search += 1,
            "qt" => other.qt.push_str(".1"),
            "app" => other.app = "9.9.9".into(),
            "vault" => other.vault_id = "inny".into(),
            _ => {
                match field {
                    "journalsFolder" => config.journals_folder = "Dziennik".into(),
                    "journalFileFormat" => config.journal_file_format = "dd.MM.yyyy".into(),
                    _ => config.default_reminder_time = jiff::civil::time(7, 30, 0, 0),
                }
                other =
                    Identity::current(&config, &test_identity().vault_id, 2, "6.12.0", "0.36.8");
            }
        }
        let why = Reader::open(file.clone(), &other).expect_err(field);
        assert!(!why.is_empty(), "{field}");
    }
    // Byte order mark swapped.
    let mut swapped = file.clone();
    swapped.swap(8, 11);
    assert_eq!(
        Reader::open(swapped, &test_identity()).expect_err("byte order"),
        "byte order"
    );
}

/// A small deterministic generator (the C++ test's QRandomGenerator(2026) stands for any).
struct Rng(u64);

impl Rng {
    fn bounded(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % n.max(1)
    }
}

/// Only the records the change touched can decode differently (the others are intact): a reader
/// of `bytes` (when it opens) decodes no note to something else than its parse.
fn check(bytes: &[u8], from: usize, to: usize) -> bool {
    let Ok(reader) = Reader::open(bytes.to_vec(), &test_identity()) else {
        return true;
    };
    if check_decoded_notes(&reader, from, to).is_none() {
        return false;
    }
    let _ = reader.search_body();
    true
}

#[test]
fn corruption_empty() {
    assert!(Reader::open(Vec::new(), &test_identity()).is_err());
    assert!(Reader::open(b"BRULIDX1".to_vec(), &test_identity()).is_err());
}

#[test]
fn corruption_truncated() {
    let file = corpus_file();
    let good = Reader::open(file.clone(), &test_identity()).expect("opens");
    assert!(check_decoded_notes(&good, 0, usize::MAX).expect("the parses") > 80);
    for n in (0..file.len()).step_by(97) {
        assert!(check(&file[..n], n, n), "{n}");
    }
}

#[test]
fn corruption_flipped_bytes() {
    let file = corpus_file();
    let mut rng = Rng(2026);
    for i in 0..2000 {
        let mut bytes = file.clone();
        let flips = 1 + rng.bounded(4);
        let (mut from, mut to) = (bytes.len(), 0);
        for _ in 0..flips {
            let at = rng.bounded(bytes.len());
            bytes[at] ^= 1 << rng.bounded(8);
            from = from.min(at);
            to = to.max(at + 1);
        }
        assert!(check(&bytes, from, to), "{i}");
    }
}

#[test]
fn corruption_random_ranges() {
    let file = corpus_file();
    let mut rng = Rng(2027);
    for i in 0..300 {
        let mut bytes = file.clone();
        let at = rng.bounded(bytes.len());
        let n = (bytes.len() - at).min(1 + rng.bounded(64));
        for k in 0..n {
            bytes[at + k] = rng.bounded(256) as u8;
        }
        assert!(check(&bytes, at, at + n), "{i}");
    }
}

#[test]
fn corruption_huge_lengths() {
    // Varints of 0xFFFFFFFF / 2^31 / ten 0xFF bytes written over every 211th byte.
    let file = corpus_file();
    let values: [&[u8]; 3] = [
        b"\xff\xff\xff\xff\x0f",
        b"\x80\x80\x80\x80\x08",
        &[0xff; 10],
    ];
    for at in (0..file.len()).step_by(211) {
        for v in values {
            let mut bytes = file.clone();
            let n = v.len().min(bytes.len() - at);
            bytes[at..at + n].copy_from_slice(&v[..n]);
            assert!(check(&bytes, at, at + v.len()), "{at}");
        }
    }
}

#[test]
fn corruption_overlapping_and_copied_records() {
    let file = corpus_file();
    let good = Reader::open(file, &test_identity()).expect("opens");
    let corpus = corpus();
    let a = good.find(&corpus[3].path).expect("a").clone();
    let b = good.find(&corpus[4].path).expect("b").clone();
    assert!(a.length > 0 && b.length > 0);
    let content: Arc<str> = Arc::from(corpus[4].content.as_str());
    // A forged record: b's starting inside a's.
    let mut forged = b.clone();
    forged.offset = a.offset + 1;
    assert!(
        good.decode_note(
            &forged,
            &forged.path.clone(),
            &content,
            &VaultConfig::default()
        )
        .is_none()
    );
    // a's record under b's path: the record checks out, but it is a's note.
    let mut forged = a.clone();
    forged.path = b.path.clone();
    assert!(
        good.decode_note(&forged, &b.path, &content, &VaultConfig::default())
            .is_none()
    );
}

#[test]
fn corruption_deep_nesting() {
    // A record body of a frontmatter value nested 10 000 lists deep.
    let mut body = vec![1u8, 3, b'x'];
    for _ in 0..10_000 {
        body.extend_from_slice(&[6, 1]);
    }
    body.push(0);
    let empty: Arc<str> = Arc::from("");
    assert!(decode_note(&body, "a.md", &empty, &VaultConfig::default()).is_none());
}

// ---- the Writer -------------------------------------------------------------------------------------

#[test]
fn writer_in_steps_or_at_once() {
    let snapshot = Arc::new(corpus_snapshot(Some(fake_search())));
    let whole = encode(Arc::clone(&snapshot));
    let mut writer = Writer::new(Arc::clone(&snapshot));
    assert!(writer.has_search());
    let mut out = Vec::new();
    let mut steps = 0;
    while writer.step(&mut || true, &mut out) == WriterState::More {
        steps += 1;
    }
    assert!(
        steps >= snapshot.notes.len() - 1,
        "a note per step at least"
    );
    assert_eq!(out, whole);
    // Done: nothing appended.
    assert_eq!(writer.step(&mut || false, &mut out), WriterState::Done);
    assert_eq!(out, whole);
    assert_eq!(writer.notes_written(), snapshot.notes.len());
    let reader = Reader::open(out, &test_identity()).expect("opens");
    assert!(reader.has_search());
    assert_eq!(
        reader.search_body(),
        Some("żółw spotkanie zadanie".repeat(40).as_bytes())
    );
    assert_eq!(reader.note_count(), snapshot.notes.len());
}

#[test]
fn a_note_without_a_stat_gets_no_record() {
    let mut snapshot = corpus_snapshot(None);
    let path = snapshot.notes[7].path.clone();
    snapshot.notes[7].stat = None;
    let file = encode(Arc::new(snapshot));
    let reader = Reader::open(file, &test_identity()).expect("opens");
    assert!(!reader.has_search());
    assert_eq!(reader.search_body(), None);
    assert_eq!(reader.find(&path).expect("listed").length, 0);
}

#[test]
fn content_key_and_fingerprint() {
    // FNV-1a 64 over UTF-16 code units, little-endian (empty: the offset basis).
    assert_eq!(content_key(""), 0xcbf2_9ce4_8422_2325);
    for text in [
        "a",
        "Zażółć gęślą jaźń",
        "🦕 i 𝔸",
        "\r\n\t",
        "x".repeat(1000).as_str(),
    ] {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for u in text.encode_utf16() {
            for byte in u.to_le_bytes() {
                h ^= u64::from(byte);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        assert_eq!(content_key(text), h, "{text}");
    }
    assert_eq!(
        parse_fingerprint(&VaultConfig::default()),
        "journals\u{1f}yyyy-MM-dd\u{1f}09:00:00.000"
    );
}
