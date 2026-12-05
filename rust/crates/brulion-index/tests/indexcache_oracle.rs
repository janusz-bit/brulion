//! The differential test against the C++ index cache codec: every input of
//! `data/qt_oracle_cache.txt.gz` (written by `oracle_cache/generate.py` from what the C++ answered:
//! generated notes' record bodies, mutated bodies decoded and encoded again — also for other
//! texts —, whole cache files of small indexes) gives the same answer here, compared by the
//! SHA-256 of the answer line.

mod common;

use std::sync::Arc;

use brulion_index::indexcache::*;
use brulion_markdown::{VaultConfig, parse_note_shared};
use common::*;
use sha2::{Digest, Sha256};

fn sha(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

fn text(h: &str) -> String {
    String::from_utf8(unhex(h)).expect("UTF-8")
}

fn identity() -> Identity {
    Identity {
        format: FORMAT_VERSION,
        parser: brulion_markdown::PARSER_VERSION as u32,
        search: 2,
        qt: "6.12.0".into(),
        app: "0.36.8".into(),
        parse: parse_fingerprint(&VaultConfig::default()),
        vault_id: "vault-żółw".into(),
    }
}

fn note_answer(path: &str, content: &str) -> String {
    let content: Arc<str> = Arc::from(content);
    let note = parse_note_shared(
        path,
        &content,
        &VaultConfig::default(),
        &jiff::tz::TimeZone::UTC,
    );
    encode_note(&note, &content).map_or("-".into(), |b| hex(&b))
}

/// How a decoded and encoded again record compares with the C++'s answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Redecode {
    /// The same bytes (or both refused).
    Same,
    /// Both decode it, and to the same note: the bytes differ in the form of null and empty
    /// strings only (Rust has one empty string; each is written in the parser's form) — the C++'s
    /// answer decodes here to what Rust's answer encodes.
    NullForms,
    /// The C++ reads a value Rust cannot hold (a position inside a surrogate pair, a date beyond
    /// jiff's years, an invalid date or time): refused here, the note is parsed instead.
    Unrepresentable,
}

fn redecode(path: &str, content: &str, body: &[u8], cpp: &str) -> Result<Redecode, String> {
    let config = VaultConfig::default();
    let content: Arc<str> = Arc::from(content);
    let ours = decode_note_checked(body, path, &content, &config)
        .map(|n| encode_note(&n, &content).map_or("-".into(), |b| hex(&b)));
    match ours {
        Ok(ours) if ours == cpp => Ok(Redecode::Same),
        Err(Refusal::Malformed) if cpp == "-" => Ok(Redecode::Same),
        Err(Refusal::Unrepresentable) if cpp == "-" => Ok(Redecode::Same),
        Err(Refusal::Unrepresentable) => Ok(Redecode::Unrepresentable),
        Err(Refusal::Malformed) => Err("refused here, the C++ decodes it".into()),
        Ok(_) if cpp == "-" => Err("decoded here, the C++ refuses it".into()),
        Ok(ours) => {
            let again = decode_note(&unhex(cpp), path, &content, &config)
                .and_then(|n| encode_note(&n, &content))
                .map_or("-".into(), |b| hex(&b));
            if again == ours {
                Ok(Redecode::NullForms)
            } else {
                Err(format!("another note: ours {ours}\n  c++ {cpp}"))
            }
        }
    }
}

/// The cache file of an index of `notes` as VaultIndex holds them (paths in `QString` order), with
/// no search section; also checks that the file reads back and every record decodes to the parse.
fn file_answer(notes: &[(String, String, i64, i64)]) -> String {
    let config = VaultConfig::default();
    let mut sorted: Vec<&(String, String, i64, i64)> = notes.iter().collect();
    sorted.sort_by(|a, b| brulion_util::strings::utf16_cmp(&a.0, &b.0));
    let snapshot = SnapshotData {
        identity: identity(),
        notes: sorted
            .iter()
            .map(|(path, content, size, mtime)| {
                let content: Arc<str> = Arc::from(content.as_str());
                SnapshotNote {
                    path: path.clone(),
                    note: Some(Arc::new(parse_note_shared(
                        path,
                        &content,
                        &config,
                        &jiff::tz::TimeZone::UTC,
                    ))),
                    content_key: content_key(&content),
                    content: Some(content),
                    stat: (*size >= 0).then_some(FileStat {
                        size: *size,
                        mtime_ms: *mtime,
                    }),
                }
            })
            .collect(),
        search: None,
        search_complete: false,
    };
    let snapshot = Arc::new(snapshot);
    let file = encode(Arc::clone(&snapshot));
    let reader = Reader::open(file.clone(), &identity()).expect("opens");
    assert_eq!(reader.note_count(), snapshot.notes.len());
    assert!(!reader.has_search());
    for n in &snapshot.notes {
        let record = reader.find(&n.path).expect("record");
        assert_eq!(record.content_key, n.content_key);
        if n.stat.is_none() {
            assert_eq!(record.length, 0);
            continue;
        }
        let content = n.content.as_ref().expect("content");
        if let Some(decoded) = reader.decode_note(record, &n.path, content, &config) {
            assert_eq!(
                dump_note(&decoded),
                dump_note(n.note.as_ref().expect("note"))
            );
        } else {
            assert_eq!(record.length, 0, "{} does not decode", n.path);
        }
    }
    hex(&file)
}

#[test]
fn the_cpp_answers() {
    let fixture = read_gz(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/qt_oracle_cache.txt.gz"
    ));
    let dump = std::env::var("BRULION_CACHE_DUMP").ok();
    let mut counts = std::collections::BTreeMap::<&str, (usize, usize)>::new();
    let mut redecodes = std::collections::BTreeMap::<Redecode, usize>::new();
    let mut failures = Vec::new();
    for (row, line) in fixture.lines().enumerate() {
        let f: Vec<&str> = line.split('\t').collect();
        let mode = f[0];
        let expected = f[f.len() - 1];
        let failure = match mode {
            "redecode" => match redecode(&text(f[1]), &text(f[2]), &unhex(f[3]), expected) {
                Ok(outcome) => {
                    *redecodes.entry(outcome).or_default() += 1;
                    None
                }
                Err(why) => Some(why),
            },
            _ => {
                let answer = match mode {
                    "note" => note_answer(&text(f[1]), &text(f[2])),
                    "file" => {
                        let n: usize = f[1].parse().expect("count");
                        let notes: Vec<(String, String, i64, i64)> = (0..n)
                            .map(|i| {
                                (
                                    text(f[2 + 4 * i]),
                                    text(f[3 + 4 * i]),
                                    f[4 + 4 * i].parse().expect("size"),
                                    f[5 + 4 * i].parse().expect("mtime"),
                                )
                            })
                            .collect();
                        file_answer(&notes)
                    }
                    "fingerprint" => hex(parse_fingerprint(&VaultConfig::default()).as_bytes()),
                    _ => panic!("mode {mode}"),
                };
                (sha(&answer) != expected).then_some(answer)
            }
        };
        let c = counts.entry(mode).or_default();
        c.0 += 1;
        if let Some(why) = failure {
            c.1 += 1;
            if failures.len() < 10 {
                failures.push(format!(
                    "row {row} ({mode}): {}",
                    &why[..why.len().min(400)]
                ));
            }
            if let Some(dir) = &dump {
                std::fs::write(format!("{dir}/{row:05}.txt"), format!("{line}\n{why}\n")).ok();
            }
        }
    }
    eprintln!("{counts:?} {redecodes:?}");
    assert!(counts["note"].0 >= 4000 && counts["redecode"].0 >= 6000 && counts["file"].0 >= 150);
    assert!(
        failures.is_empty(),
        "{counts:?}
{}",
        failures.join(
            "
"
        )
    );
    // Most mutated records decode to the C++'s bytes.
    assert!(redecodes[&Redecode::Same] > 5000, "{redecodes:?}");
}
