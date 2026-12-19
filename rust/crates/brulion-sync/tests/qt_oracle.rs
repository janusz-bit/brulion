//! The differential test against the C++ module: every record of `qt_oracle.txt.gz` (written by
//! `oracle/generate.py` from what `oracle/oracle.cpp` answered, TZ=UTC: merges of generated
//! Polish notes with LF/CRLF/lone CR/no final newline and flashcards, diff3 regions, unions, card
//! states, JSON and word-set merges, conflict copies' names, multistatus documents (malformed
//! ones too), HTTP dates, status lines, ETags, URLs, sync-history and sync-state JSON, encrypted
//! names, files, request URLs, listings and key files with fixed keys and nonces) is answered
//! here and must equal the C++'s answer byte for byte.
//!
//! BRULION_SYNC_ORACLE_VERBOSE=1 prints every differing record, not only the first ones;
//! BRULION_SYNC_ORACLE_FILE=<path> runs another fixture (e.g. of another seed).

use std::io::Read;

use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_qurl::{ParsingMode, Url};
use brulion_sync::encryptingtransport::EncryptedFolder;
use brulion_sync::encryption::{self, Keys};
use brulion_sync::encryptionkeys as keyfile;
use brulion_sync::*;
use brulion_vault::types::FileStat;
use jiff::civil::DateTime;

const R: &str = "\u{1e}";
const I: &str = "\u{1d}";
const J: &str = "\u{1c}";

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn list_of(s: &str) -> Vec<String> {
    if s.is_empty() {
        Vec::new()
    } else {
        s.split(R).map(str::to_owned).collect()
    }
}

fn joined<S: AsRef<str>>(l: &[S]) -> String {
    l.iter().map(AsRef::as_ref).collect::<Vec<_>>().join(R)
}

fn opt(s: Option<String>) -> String {
    s.map_or("-".to_owned(), |s| format!("+{s}"))
}

fn notebook_key() -> Vec<u8> {
    (0..32u8).collect()
}

fn keys() -> Keys {
    Keys::from_notebook_key(&notebook_key())
}

fn counting(from: i32) -> impl FnMut(&mut [u8]) {
    let mut n = from as u8;
    move |out: &mut [u8]| {
        for b in out {
            *b = n;
            n = n.wrapping_add(1);
        }
    }
}

fn int(s: &str) -> i32 {
    brulion_qt::string_to_i32(s).unwrap_or(0)
}

fn long(s: &str) -> i64 {
    brulion_qt::string_to_i64(s).unwrap_or(0)
}

fn resource_dump(r: &DavResource) -> String {
    [
        r.href.clone(),
        i32::from(r.is_collection).to_string(),
        r.etag.clone(),
        r.mtime.to_string(),
        r.size.to_string(),
        r.file_id.clone(),
        r.version_author.clone(),
    ]
    .join(J)
}

fn compact(o: Object) -> String {
    to_json(&Value::Object(o), JsonFormat::Compact)
}

fn answer(f: &[&str]) -> String {
    let v = |i: usize| f.get(i).copied().unwrap_or("");
    match v(0) {
        "M" => {
            let r = merge3(v(1), v(2), v(3));
            let hunks: Vec<String> = r
                .hunks
                .iter()
                .map(|h| match h {
                    MergeHunk::Ok(lines) => format!("O{}", joined(lines)),
                    MergeHunk::Conflict {
                        base,
                        local,
                        remote,
                    } => format!("C{}{J}{}{J}{}", joined(base), joined(local), joined(remote)),
                })
                .collect();
            format!("{}{I}{}{I}{}", i32::from(r.clean), r.text, hunks.join(I))
        }
        "D" => diff3_regions(&list_of(v(1)), &list_of(v(2)), &list_of(v(3)), DIFF_BUDGET)
            .iter()
            .map(|r| {
                if r.conflict {
                    format!("C{}{J}{}{J}{}", joined(&r.a), joined(&r.o), joined(&r.b))
                } else {
                    format!("O{}", joined(&r.ok))
                }
            })
            .collect::<Vec<_>>()
            .join(I),
        "U" => joined(&union_lines(&list_of(v(1)), &list_of(v(2)))),
        "C" => {
            let side = match int(v(4)) {
                1 => CardSide::Local,
                2 => CardSide::Remote,
                _ => CardSide::Unknown,
            };
            merge_card_state(&list_of(v(1)), &list_of(v(2)), &list_of(v(3)), side)
                .map_or("-".to_owned(), |l| format!("+{}", joined(&l)))
        }
        "K" => format!(
            "{}{I}{}",
            card_state_key(v(1)),
            i32::from(is_card_property(v(1)))
        ),
        "J" => opt(merge_json3(v(1), v(2), v(3))),
        "W" => merge_word_set3(v(1), v(2), v(3)),
        "N" => {
            let s = v(3);
            let n = |a: usize, b: usize| s[a..b].parse::<i32>().unwrap();
            let t = DateTime::new(
                n(0, 4) as i16,
                n(4, 6) as i8,
                n(6, 8) as i8,
                n(8, 10) as i8,
                n(10, 12) as i8,
                n(12, 14) as i8,
                0,
            )
            .unwrap();
            format!(
                "{}{I}{}",
                conflict_copy_path(v(1), v(2), t),
                sanitize_device_name(v(2))
            )
        }
        "B" => parse_brulion_conflict(v(1)).map_or("-".to_owned(), |c| {
            format!("+{}{J}{}{J}{}", c.original, c.time, c.device)
        }),
        "F" => {
            let files: Vec<FileStat> = list_of(v(1))
                .into_iter()
                .map(|p| match p.strip_suffix('/') {
                    Some(d) => FileStat::new(d, true, 1, 0),
                    None => FileStat::new(p, false, 1, 0),
                })
                .collect();
            find_conflicts(&files)
                .iter()
                .map(|c| {
                    let source = match c.source {
                        ConflictSource::Syncthing => "0",
                        ConflictSource::Brulion => "1",
                    };
                    [c.original.as_str(), &c.copy, &c.time, &c.device, source].join(J)
                })
                .collect::<Vec<_>>()
                .join(I)
        }
        "X" => {
            let r = parse_multistatus(v(1).as_bytes());
            let mut out = vec![i32::from(r.ok()).to_string()];
            out.extend(r.resources.iter().map(resource_dump));
            out.push(String::from_utf8(write_multistatus(&r.resources)).unwrap());
            out.join(I)
        }
        "H" => parse_http_date(v(1)).to_string(),
        "S" => parse_status_line(v(1)).map_or("-".to_owned(), |s| s.to_string()),
        "E" => format!("{}{I}{}", normalize_etag(v(1)), quote_etag(v(1))),
        "R" => opt(relative_to(v(1), v(2))),
        "P" => url_pathname(v(1)),
        "Q" => href_pathname(v(1), v(2)),
        "V" => nextcloud_dav_url(v(1), v(2), v(3)),
        "G" => format!(
            "{}{I}{}{I}{}{I}{}",
            decode_segment(v(1)),
            encode_path(v(1)),
            trim_trailing_slashes(v(1)),
            join_url("https://h/dav/", v(1), true)
        ),
        "T" => http_date(long(v(1))),
        "Y" => {
            let o = match parse(v(1).as_bytes()) {
                Ok(Value::Object(o)) => o,
                _ => Object::new(),
            };
            let r = SyncRunRecord::from_json(&o).map(|r| compact(r.to_json()));
            let s = SyncFileState::from_json(&o).map(|s| compact(s.to_json()));
            format!("{}{I}{}", opt(r), opt(s))
        }
        "Z" => {
            let k = keys();
            let name = v(1);
            [
                opt(encryption::encrypt_name(&k, name)),
                opt(encryption::decrypt_name(&k, name)),
                opt(encryption::encrypt_path(&k, name)),
                opt(encryption::decrypt_path(&k, name)),
            ]
            .join(I)
        }
        "L" => {
            let k = keys();
            let mut source = counting(int(v(2)));
            let sealed = encryption::seal(&k, &unhex(v(1)), Some(&mut source));
            let opened = encryption::open(&k, &unhex(v(3)));
            let size = long(v(4));
            format!(
                "{}{I}{}{I}{}{I}{}",
                hex(&sealed),
                opened.map_or("-".to_owned(), |o| format!("+{}", hex(o.as_slice()))),
                encryption::plain_size(size).map_or("-".to_owned(), |p| p.to_string()),
                encryption::encrypted_size(size)
            )
        }
        "O" => {
            let folder = EncryptedFolder::new(v(1), keys());
            match folder.server_url(v(2)) {
                Ok(url) => format!("+{}", Url::parse(&url, ParsingMode::Strict).to_encoded()),
                Err(r) => format!("-{}", r.status),
            }
        }
        "I" => {
            let folder = EncryptedFolder::new(v(1), keys());
            let body = folder
                .decrypted_listing(v(2).as_bytes())
                .unwrap_or_else(|| v(2).as_bytes().to_vec());
            format!("207{I}{}", String::from_utf8(body).unwrap())
        }
        "A" => {
            let password = v(1);
            let iterations = int(v(2)) as u32;
            let start = int(v(3));
            let mut source = counting(start);
            let Some(made) = keyfile::create_key_file(password, Some(&mut source), iterations)
            else {
                return "-".to_owned();
            };
            let by_password = keyfile::unlock_with_password(&made.key_file, password);
            let by_recovery = keyfile::unlock_with_recovery_key(&made.key_file, &made.recovery_key);
            let mut source = counting(start + 7);
            let changed = keyfile::change_password(
                &made.key_file,
                &made.notebook_key,
                &format!("{password}!"),
                Some(&mut source),
                iterations,
            );
            let code = |e: keyfile::UnlockError| (e as i32).to_string();
            [
                String::from_utf8(made.key_file.clone()).unwrap(),
                made.recovery_key.clone(),
                hex(made.notebook_key.as_slice()),
                code(by_password.error),
                code(by_recovery.error),
                keyfile::key_id_of(&made.key_file),
                changed.map_or("-".to_owned(), |c| String::from_utf8(c).unwrap()),
            ]
            .join(I)
        }
        "SP" => format!(
            "{}{}",
            i32::from(is_syncable_path(v(1))),
            i32::from(is_sync_text_path(v(1)))
        ),
        "DT" => opt(decode_sync_text(&unhex(v(1)))),
        "EP" => {
            let mut facts: std::collections::BTreeMap<String, SyncFacts> = Default::default();
            let mut paths: Vec<String> = Vec::new();
            for e in list_of(v(1)) {
                let (path, flags) = e.split_once(I).expect("entry");
                let bit = |i: usize| flags.as_bytes()[i] == b'1';
                let sf = SyncFacts {
                    local: bit(0),
                    remote: bit(1),
                    known: bit(2),
                    local_changed: bit(3),
                    remote_changed: bit(4),
                };
                if facts.insert(path.to_owned(), sf).is_none() {
                    paths.push(path.to_owned());
                }
            }
            paths.sort_by(|a, b| brulion_util::strings::utf16_cmp(a, b));
            let fact = |p: &str| facts.get(p).copied().unwrap_or_default();
            let groups = group_by_case(&paths, &|p| fact(p).local, &|p| fact(p).remote);
            let out: Vec<String> = groups
                .iter()
                .map(|g| {
                    g.iter()
                        .map(|p| format!("{p}{J}{}", plan_sync(&fact(p)) as i32))
                        .collect::<Vec<_>>()
                        .join(I)
                })
                .collect();
            joined(&out)
        }
        _ => "?".to_owned(),
    }
}

#[test]
fn matches_the_cpp_module() {
    let path = std::env::var("BRULION_SYNC_ORACLE_FILE")
        .unwrap_or_else(|_| format!("{}/tests/qt_oracle.txt.gz", env!("CARGO_MANIFEST_DIR")));
    let verbose = std::env::var("BRULION_SYNC_ORACLE_VERBOSE").is_ok();
    let file = std::fs::File::open(&path).expect("fixture");
    let mut text = String::new();
    flate2::read::GzDecoder::new(file)
        .read_to_string(&mut text)
        .expect("gzip");
    let (mut total, mut differ) = (0, 0);
    let mut by_kind: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
    for line in text.lines() {
        let (record, expected) = line.split_once('\t').expect("tab");
        let record = String::from_utf8(unhex(record)).expect("utf-8");
        let expected = String::from_utf8(unhex(expected)).expect("utf-8");
        let fields: Vec<&str> = record.split('\u{1f}').collect();
        let got = answer(&fields);
        total += 1;
        let e = by_kind.entry(fields[0].to_owned()).or_default();
        e.0 += 1;
        if got != expected {
            differ += 1;
            e.1 += 1;
            if verbose || differ <= 5 {
                eprintln!("record {record:?}\n  C++:  {expected:?}\n  Rust: {got:?}");
            }
        }
    }
    eprintln!("{total} records, {differ} differ; by kind (records, differing): {by_kind:?}");
    assert_eq!(differ, 0, "{differ} of {total} records differ");
    assert!(total > 10_000);
}
