//! The differential test: every input of `qt_oracle.txt.gz` (written by `oracle/generate.py` from
//! what the C++ encryption module answered: `.mdenc` files read, opened with keys and passwords,
//! written; payloads of every version and their rounds; fragments decrypted and re-keyed) gives
//! the same answer here — compared by the SHA-256 of the answer, written in the format
//! `oracle/oracle.cpp` writes. Set BRULION_ENCRYPTION_DUMP to a folder to have the answers that
//! differ written there (`NNNNN.txt`).

use std::io::{BufRead, BufReader};

use brulion_crypto::SecureBytes;
use brulion_encryption::*;
use brulion_markdown::{EncryptedVersion, find_encrypted_fragments};
use sha2::{Digest, Sha256};

const F: &str = "\u{1f}";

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

fn failure_number(f: Option<Failure>) -> u8 {
    match f {
        None => 0,
        Some(Failure::WrongPassword) => 1,
        Some(Failure::Malformed) => 2,
        Some(Failure::Unsupported) => 3,
        Some(Failure::TooLarge) => 4,
    }
}

fn pw(s: &str) -> SecureBytes {
    SecureBytes::from_utf8(s)
}

fn counting(seed: &str) -> impl FnMut(&mut [u8]) {
    let mut n = seed.parse::<i64>().unwrap() as u8;
    move |out: &mut [u8]| {
        for b in out {
            *b = n;
            n = n.wrapping_add(1);
        }
    }
}

fn version(s: &str) -> EncryptedVersion {
    match s {
        "0" => EncryptedVersion::Obsolete,
        "1" => EncryptedVersion::Alpha,
        "2" => EncryptedVersion::Beta,
        _ => EncryptedVersion::Gamma,
    }
}

fn key_of(key: &str, salt: &str, iterations: &str) -> NoteKey {
    NoteKey {
        key: SecureBytes::from_vec(unhex(key)),
        salt: unhex(salt),
        iterations: iterations.parse().unwrap(),
    }
}

fn decrypted(d: &Decrypted) -> String {
    match d {
        Ok(text) => format!("0{F}{}", text.as_str()),
        Err(f) => format!("{}{F}", failure_number(Some(*f))),
    }
}

fn opened(o: &OpenedNote) -> String {
    [
        failure_number(o.failure).to_string(),
        o.text.to_string(),
        o.hint.clone(),
        hex(o.key.key.as_slice()),
        hex(&o.key.salt),
        o.key.iterations.to_string(),
    ]
    .join(F)
}

fn answer(mode: &str, input: &str) -> String {
    let f: Vec<&str> = input.split(F).collect();
    let at = |i: usize| f.get(i).copied().unwrap_or("");
    match mode {
        "read" => match read_note_file(input) {
            Err(why) => format!("-{F}{}", failure_number(Some(why))),
            Ok(r) => [
                r.version,
                r.hint,
                b(r.blank).into(),
                r.iterations.to_string(),
            ]
            .join(F),
        },
        "iter" => payload_iterations(version(at(0)), at(1)).to_string(),
        "dec" => decrypted(&decrypt_payload(version(at(0)), at(1), &pw(at(2)))),
        "note" => decrypted(&decrypt_note(at(0), &pw(at(1)))),
        "wkey" => {
            let mut random = counting(at(5));
            write_note_file_with_key(
                at(0),
                &key_of(at(2), at(3), at(4)),
                at(1),
                Some(&mut random),
            )
            .unwrap_or_default()
        }
        "okey" => opened(&open_note_with_key(at(0), &key_of(at(1), at(2), at(3)))),
        "open" => {
            let mut random = counting(at(2));
            opened(&open_note(at(0), &pw(at(1)), Some(&mut random)))
        }
        "encp" => {
            let mut random = counting(at(2));
            encrypt_payload(at(0), &pw(at(1)), Some(&mut random), at(3).parse().unwrap())
        }
        "wpw" => {
            let mut random = counting(at(3));
            write_note_file(
                at(0),
                &pw(at(1)),
                at(2),
                Some(&mut random),
                at(4).parse().unwrap(),
            )
        }
        "fenc" => {
            let mut random = counting(at(4));
            encrypt_fragment(at(0), &pw(at(1)), at(2), at(3) == "1", Some(&mut random))
                .unwrap_or_default()
        }
        "frag" => {
            let spans = find_encrypted_fragments(at(0));
            let i: usize = at(1).parse().unwrap();
            let Some(span) = spans.get(i) else {
                return "none".into();
            };
            let d = decrypt_fragment(at(0), span, &pw(at(2)));
            let (in_failure, in_text) = match decrypt_in_place(at(0), span, &pw(at(2))) {
                Ok(t) => (None, t),
                Err(f) => (Some(f), "-".into()),
            };
            let mut random = counting(at(5));
            let (ch_failure, ch_text) = match change_fragment_password(
                at(0),
                span,
                &pw(at(2)),
                &pw(at(3)),
                at(4),
                Some(&mut random),
            ) {
                Ok(t) => (None, t),
                Err(f) => (Some(f), "-".into()),
            };
            [
                decrypted(&d),
                failure_number(in_failure).to_string(),
                in_text,
                failure_number(ch_failure).to_string(),
                ch_text,
            ]
            .join(F)
        }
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
    let lines: Vec<String> = BufReader::new(flate2::read::GzDecoder::new(file))
        .lines()
        .map(Result::unwrap)
        .collect();
    let dump = std::env::var_os("BRULION_ENCRYPTION_DUMP");
    // The rows with a key derivation cost most: spread over the cores.
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let failures: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|t| {
                let (lines, dump) = (&lines, &dump);
                scope.spawn(move || {
                    let mut failures = Vec::new();
                    for (i, line) in lines.iter().enumerate().skip(t).step_by(threads) {
                        let mut parts = line.split('\t');
                        let (mode, input, expected) = (
                            parts.next().unwrap(),
                            parts.next().unwrap(),
                            parts.next().unwrap(),
                        );
                        let input = String::from_utf8(unhex(input)).expect("UTF-8 input");
                        let got = answer(mode, &input);
                        if hex(&Sha256::digest(got.as_bytes())) != expected {
                            if let Some(dir) = dump {
                                std::fs::create_dir_all(dir).unwrap();
                                let path = std::path::Path::new(dir).join(format!("{i:05}.txt"));
                                std::fs::write(path, &got).unwrap();
                            }
                            failures.push(format!("{i} {mode}"));
                        }
                    }
                    failures
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    assert!(lines.len() > 5000, "{} rows", lines.len());
    assert!(
        failures.is_empty(),
        "{} of {} differ: {:?}",
        failures.len(),
        lines.len(),
        &failures[..failures.len().min(30)]
    );
}
