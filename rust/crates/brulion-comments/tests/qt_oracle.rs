//! The differential test: every input of `qt_oracle.txt.gz` (written by `oracle/generate.py` from
//! what the C++ comments module answered: generated comment files and their mutations,
//! serialisations over previous files, ids, threads) gives the same answer here — compared by the
//! SHA-256 of the answer, written in the format `oracle/oracle.cpp` writes. Set
//! BRULION_COMMENTS_DUMP to a folder to have the answers that differ written there (`NNNN.txt`).

use brulion_comments::*;
use jiff::tz::TimeZone;
use sha2::{Digest, Sha256};

const F: char = '\u{1f}';
const R: char = '\u{1e}';

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `oracle.cpp`'s `timeText`: "yyyy-MM-ddTHH:mm:ss.zzz <L|U|O<offset>>" or "-".
fn time_text(c: &Comment) -> String {
    let Some(t) = c.created else {
        return "-".to_owned();
    };
    let zone = match c.created_offset {
        None => "L".to_owned(),
        Some(0) => "U".to_owned(),
        Some(s) => format!("O{s}"),
    };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03} {zone}",
        t.year(),
        t.month(),
        t.day(),
        t.hour(),
        t.minute(),
        t.second(),
        t.subsec_nanosecond() / 1_000_000
    )
}

fn answer(mode: &str, input: &str) -> String {
    let f: Vec<&str> = input.split(F).collect();
    let at = |i: usize| f.get(i).copied().unwrap_or("");
    match mode {
        "parse" => match parse_comment(at(0), at(1)) {
            None => "0".to_owned(),
            Some(c) => [
                "1".to_owned(),
                c.id.clone(),
                c.note.clone(),
                c.block.clone(),
                c.author.clone(),
                time_text(&c),
                c.reply_to.clone(),
                if c.resolved { "1" } else { "0" }.to_owned(),
                c.text.clone(),
            ]
            .join(&F.to_string()),
        },
        "ser" => {
            let (created, created_offset) = parse_created(at(3));
            let c = Comment {
                id: "x".into(),
                note: at(0).into(),
                block: at(1).into(),
                author: at(2).into(),
                created,
                created_offset,
                reply_to: at(4).into(),
                resolved: at(5) == "1",
                text: at(6).into(),
            };
            serialize_comment(&c, at(7))
        }
        "id" => {
            let d: Vec<i32> = at(0)
                .split(['-', ' ', ':'])
                .map(|p| p.parse().expect("number"))
                .collect();
            let when = jiff::civil::date(d[0] as i16, d[1] as i8, d[2] as i8)
                .at(d[3] as i8, d[4] as i8, d[5] as i8, 0);
            new_comment_id(&when, at(1), at(2).parse().expect("random"))
        }
        "threads" => {
            let list = input
                .split(R)
                .map(|record| {
                    let r: Vec<&str> = record.split(F).collect();
                    let (created, created_offset) = parse_created(r.get(1).copied().unwrap_or(""));
                    Comment {
                        id: r[0].into(),
                        created,
                        created_offset,
                        reply_to: r.get(2).copied().unwrap_or("").into(),
                        ..Default::default()
                    }
                })
                .collect();
            threads_of(list, &TimeZone::UTC)
                .iter()
                .map(|t| {
                    let replies: Vec<&str> = t.replies.iter().map(|c| c.id.as_str()).collect();
                    format!("{}:{}", t.first.id, replies.join(","))
                })
                .collect::<Vec<_>>()
                .join("|")
        }
        _ => panic!("unknown mode {mode}"),
    }
}

#[test]
fn every_input_as_the_cpp_module_answers_it() {
    let dump = std::env::var("BRULION_COMMENTS_DUMP").ok();
    let mut differ = Vec::new();
    let mut rows = 0;
    let mut fixture = String::new();
    std::io::Read::read_to_string(
        &mut flate2::read::GzDecoder::new(&include_bytes!("qt_oracle.txt.gz")[..]),
        &mut fixture,
    )
    .expect("gzip");
    for (i, line) in fixture.lines().enumerate() {
        let mut parts = line.split('\t');
        let (Some(mode), Some(input), Some(expected)) = (parts.next(), parts.next(), parts.next())
        else {
            panic!("{line}");
        };
        let input = String::from_utf8(unhex(input)).expect("UTF-8");
        let got = answer(mode, &input);
        if sha256_hex(got.as_bytes()) != expected {
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).expect("dump folder");
                std::fs::write(format!("{dir}/{i:04}.txt"), got.as_bytes()).expect("dump");
            }
            differ.push(format!(
                "{i:04} {mode} {:?}",
                input.chars().take(120).collect::<String>()
            ));
        }
        rows += 1;
    }
    assert_eq!(rows, 11975);
    assert!(
        differ.is_empty(),
        "{} of {rows} differ:\n{}",
        differ.len(),
        differ
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
