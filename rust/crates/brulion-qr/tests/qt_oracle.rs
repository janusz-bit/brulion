//! The differential test: every input of `qt_oracle.txt.gz` (written by `oracle/generate.py` from
//! what the C++ qr module answered: codes of texts and bytes of every length — every module —,
//! notes' texts in Markdown and plain text, texts cut into codes) gives the same answer here,
//! compared by the SHA-256 of the answer written in the format `oracle/oracle.cpp` writes. Set
//! BRULION_QR_DUMP to a folder to have the answers that differ written there (`NNNNN.txt`).

use std::io::{BufRead, BufReader};

use brulion_qr::*;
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

fn code_text(code: Option<Code>) -> String {
    let c = code.unwrap_or(Code {
        mask: -1,
        ..Code::default()
    });
    let bits: String = c
        .modules
        .iter()
        .map(|&m| if m { '1' } else { '0' })
        .collect();
    format!(
        "{}{F}{}{F}{}{F}{}{F}{bits}",
        c.version, c.size, c.ecc as i32, c.mask
    )
}

fn answer(mode: &str, input: &str) -> String {
    let f: Vec<&str> = input.split(F).collect();
    let at = |i: usize| f.get(i).copied().unwrap_or("");
    match mode {
        "enc" => code_text(encode(input)),
        "bytes" => code_text(encode_bytes(&unhex(input))),
        "note" => {
            let block_text = |id: &str| {
                if id == "abc123" {
                    "tekst bloku".to_owned()
                } else {
                    String::new()
                }
            };
            let options = NoteTextOptions {
                format: if at(1) == "1" {
                    TextFormat::PlainText
                } else {
                    TextFormat::Markdown
                },
                title: at(2).to_owned(),
                block_text: Some(&block_text),
            };
            format!(
                "{}{F}{}",
                note_text(at(0), &options),
                if has_own_title(at(0)) { "1" } else { "0" }
            )
        }
        "split" => split_text(at(0), at(1).parse().unwrap()).join(&R.to_string()),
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
    let dump = std::env::var_os("BRULION_QR_DUMP");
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
    assert!(rows > 2000, "{rows} rows");
    assert!(
        failures.is_empty(),
        "{} of {rows} differ: {:?}",
        failures.len(),
        &failures[..failures.len().min(30)]
    );
}
