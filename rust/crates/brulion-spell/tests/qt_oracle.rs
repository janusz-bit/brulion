//! The differential test: every input of `qt_oracle.txt.gz` (written by `oracle/generate.py` from
//! what the C++ spell module answered: the words of generated lines of Markdown — with their dots,
//! what a backend is asked, the word at every position —, normalised words, words checked and
//! corrected against word lists, edit distances, language settings, dictionary encodings) gives
//! the same answer here, compared by the SHA-256 of the answer written in the format
//! `oracle/oracle.cpp` writes. Set BRULION_SPELL_DUMP to a folder to have the answers that differ
//! written there (`NNNNN.txt`).

use std::io::{BufRead, BufReader};

use brulion_spell::*;
use sha2::{Digest, Sha256};

const F: char = '\u{1f}';
const R: char = '\u{1e}';

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn b(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}

fn list(s: &str) -> Vec<&str> {
    if s.is_empty() {
        Vec::new()
    } else {
        s.split(R).collect()
    }
}

fn join(parts: &[String]) -> String {
    parts.join(&R.to_string())
}

fn answer(mode: &str, input: &str) -> String {
    let f: Vec<&str> = input.split(F).collect();
    let at = |i: usize| f.get(i).copied().unwrap_or("");
    match mode {
        "words" => {
            let text = at(0);
            let line_start = at(1) == "1";
            let words: Vec<String> = find_words(text, line_start)
                .iter()
                .map(|w| {
                    format!(
                        "{}|{}|{}",
                        &text[w.from..w.to],
                        b(w.dot),
                        checked_text(text, w)
                    )
                })
                .collect();
            let positions = text
                .char_indices()
                .map(|(i, _)| i)
                .chain(std::iter::once(text.len()));
            let at_each: Vec<String> = positions
                .map(|i| {
                    word_at(text, i, line_start)
                        .map_or_else(|| "-".to_owned(), |w| text[w.from..w.to].to_owned())
                })
                .collect();
            format!("{}{F}{}", join(&words), join(&at_each))
        }
        "norm" => format!(
            "{}{F}{}",
            normalized_word(input),
            join(&hyphen_parts(input))
        ),
        "check" => {
            let mut backends: Vec<Box<dyn SpellBackend>> = Vec::new();
            if !at(3).is_empty() {
                backends.push(Box::new(WordListBackend::new("pl", &list(at(3)))));
            }
            if !at(4).is_empty() {
                backends.push(Box::new(WordListBackend::new("en", &list(at(4)))));
            }
            let mut checker = SpellChecker::new();
            checker.set_backends(backends);
            checker.set_personal_words(&list(at(1)));
            checker.set_ignored_words(&list(at(2)));
            let words = list(at(0));
            let max: i64 = at(5).parse().unwrap();
            let out: Vec<String> = words
                .iter()
                .map(|w| {
                    format!(
                        "{}|{}|{}",
                        b(checker.is_correct(w)),
                        checker.suggestions(w, max.max(0) as usize).join(","),
                        checker.languages().join(",")
                    )
                })
                .collect();
            let all: String = checker.check_all(&words).into_iter().map(b).collect();
            format!("{}{F}{all}", join(&out))
        }
        "edit" => edit_distance(at(0), at(1), at(2).parse().unwrap()).to_string(),
        "lang" => {
            let available = list(at(3));
            let primaries: Vec<String> = available.iter().map(|a| primary_language(a)).collect();
            format!(
                "{}{F}{}{F}{}",
                join(&resolve_languages(at(0), at(1), at(2), &available)),
                join(&primaries),
                primary_language(at(0))
            )
        }
        "enc" => {
            let bytes = encode_dictionary_text(at(1), at(0).as_bytes());
            format!(
                "{}{F}{}",
                b(is_known_dictionary_encoding(at(0).as_bytes())),
                bytes.map_or_else(|| "-".to_owned(), |b| hex(&b))
            )
        }
        "dec" => decode_dictionary_text(&unhex(at(1)), at(0).as_bytes()),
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
    let dump = std::env::var_os("BRULION_SPELL_DUMP");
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
