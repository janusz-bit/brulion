//! The differential test: every input of `qt_oracle.txt` (written by `oracle/generate.py` from
//! what the C++ log module answered in Europe/Warsaw: the C++ tests' inputs, generated log
//! files, time stamps, texts with secrets, sizes, categories) gives the same answer here —
//! compared by the SHA-256 of the answer, written in the format `oracle/oracle.cpp` writes. Set
//! BRULION_LOG_DUMP to a folder to have the answers that differ written there (`NNNN.txt`, as
//! the generator's dump names them).

use brulion_log::*;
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

/// `QString::fromUtf8()` of the oracle's input: a leading byte order mark dropped.
fn text_of(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    String::from_utf8(bytes.to_vec()).expect("the corpus is UTF-8")
}

fn entry_text(e: &Entry) -> String {
    [
        e.seq.to_string(),
        e.time.to_string(),
        e.level.letter().to_string(),
        e.category.clone(),
        e.message.clone(),
        e.repeat.to_string(),
        e.last_time.to_string(),
    ]
    .join(&F.to_string())
}

fn answer(mode: &str, input: &str, zone: &TimeZone) -> String {
    let f: Vec<&str> = input.split(F).collect();
    let field = |i: usize| f.get(i).copied().unwrap_or("");
    match mode {
        "lines" => {
            let mut out = "lines".to_owned();
            for e in parse_lines(input, zone) {
                out.push(R);
                out += &entry_text(&e);
                out.push(F);
                out += &format_line(&e, zone);
            }
            out
        }
        "format" => {
            let e = Entry {
                time: field(0).parse().unwrap_or(0),
                level: field(1)
                    .chars()
                    .next()
                    .and_then(Level::from_letter)
                    .unwrap_or(Level::Info),
                category: field(2).into(),
                message: field(3).into(),
                repeat: field(4).parse().unwrap_or(0),
                last_time: field(5).parse().unwrap_or(0),
                ..Entry::default()
            };
            format!(
                "{}{R}{}",
                format_line(&e, zone),
                format_repeat_line(&e, zone)
            )
        }
        "time" => parse_time(input, zone)
            .map(|ms| format!("{ms}{F}{}", format_time(ms, zone)))
            .unwrap_or_default(),
        "ms" => format_time(input.parse().expect("a number"), zone),
        "redact" => redact_patterns(input),
        "redact-repeat" => {
            redact_patterns(&(field(0).repeat(field(1).parse().expect("count")) + field(2)))
        }
        "secrets" => {
            let registry = SecretRegistry::new();
            for s in &f[..f.len() - 1] {
                registry.add(s);
            }
            format!("{}{F}{}", registry.count(), registry.redact(f[f.len() - 1]))
        }
        "size" => {
            let v: i64 = input.parse().expect("a number");
            format!("{}{F}{}", format_bytes(v), format_ms(v))
        }
        "group" => category_group(input).to_owned(),
        "truncate" => {
            truncate_message(&(field(0).repeat(field(1).parse().expect("count")) + field(2)))
        }
        "level" => Level::from_name(input).map_or("-", Level::name).to_owned(),
        _ => panic!("mode {mode}"),
    }
}

#[test]
fn every_input_as_the_cs() {
    let zone = TimeZone::get("Europe/Warsaw").expect("the zone database");
    let dump = std::env::var("BRULION_LOG_DUMP").ok();
    let mut differ = Vec::new();
    let mut count = 0;
    for (i, line) in include_str!("qt_oracle.txt").lines().enumerate() {
        let mut parts = line.split('\t');
        let (Some(mode), Some(input), Some(expected)) = (parts.next(), parts.next(), parts.next())
        else {
            panic!("line {i}: {line}");
        };
        let input = text_of(&unhex(input));
        let got = answer(mode, &input, &zone);
        count += 1;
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
    }
    assert_eq!(count, 3225);
    assert!(
        differ.is_empty(),
        "{} of {count} differ:\n{}",
        differ.len(),
        differ
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
