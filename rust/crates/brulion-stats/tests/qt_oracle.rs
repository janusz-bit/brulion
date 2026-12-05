//! The differential test: every input of `qt_oracle.txt.gz` (written by `oracle/generate.py` from
//! what the C++ stats module answered: generated pages and selections — their readable text and
//! counts — and plain texts) gives the same answer here, compared by the SHA-256 of the answer
//! written in the format `oracle/oracle.cpp` writes. Set BRULION_STATS_DUMP to a folder to have
//! the answers that differ written there (`NNNNN.txt`).

use std::io::{BufRead, BufReader};

use brulion_stats::*;
use sha2::{Digest, Sha256};

const F: char = '\u{1f}';

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn stats_text(s: &TextStats) -> String {
    format!(
        "{},{},{},{}",
        s.words, s.characters, s.characters_no_spaces, s.reading_minutes
    )
}

fn answer(mode: &str, input: &str) -> String {
    match mode {
        "md" => {
            let (markdown, page) = input.rsplit_once(F).unwrap();
            let options = CountOptions { page: page == "1" };
            format!(
                "{}{F}{}",
                readable_text(markdown, &options),
                stats_text(&count_markdown(markdown, &options))
            )
        }
        "plain" => format!(
            "{}{F}{}",
            stats_text(&count_plain_text(input)),
            count_words(input)
        ),
        _ => "?".into(),
    }
}

#[test]
fn answers_as_the_cpp_module() {
    let file = std::fs::File::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/qt_oracle.txt.gz"
    ))
    .expect("fixture");
    let dump = std::env::var_os("BRULION_STATS_DUMP");
    let (mut rows, mut failures) = (0, Vec::new());
    for (i, line) in BufReader::new(flate2::read::GzDecoder::new(file))
        .lines()
        .enumerate()
    {
        let line = line.unwrap();
        let mut parts = line.split('\t');
        let (mode, input, expected) = (
            parts.next().unwrap(),
            parts.next().unwrap(),
            parts.next().unwrap(),
        );
        let input = String::from_utf8(unhex(input)).expect("UTF-8 input");
        let got = answer(mode, &input);
        rows += 1;
        if hex(&Sha256::digest(got.as_bytes())) != expected {
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).unwrap();
                std::fs::write(std::path::Path::new(dir).join(format!("{i:05}.txt")), &got)
                    .unwrap();
            }
            failures.push(format!("{i} {mode}"));
        }
    }
    assert!(rows > 4000, "{rows} rows");
    assert!(
        failures.is_empty(),
        "{} of {rows} differ: {:?}",
        failures.len(),
        &failures[..failures.len().min(30)]
    );
}
