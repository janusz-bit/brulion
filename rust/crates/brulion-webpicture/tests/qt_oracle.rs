//! The differential test: every input of `qt_oracle.txt` (written by `oracle/generate.py` from
//! what the C++ webpicture module and the QUrl under it answered: the C++ tests' URLs, generated
//! URLs and mutations of them, hosts, redirects, bytes) gives the same answer here — compared by
//! the SHA-256 of the answer, written in the format `oracle/oracle.cpp` writes. Set
//! BRULION_WEBPICTURE_DUMP to a folder to have the answers that differ written there.

use brulion_webpicture::*;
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

fn b(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}

fn url_text(u: Option<&Url>) -> String {
    let Some(u) = u.filter(|u| u.is_valid()) else {
        return "invalid".into();
    };
    [
        u.scheme().to_owned(),
        u.host(),
        u.port().to_string(),
        u.path_decoded(),
        u.to_encoded(),
        key_of(u),
        display_name(u),
        attachment_name(u, "png"),
        attachment_name(u, "jpg"),
        b(is_private_host(&u.host())).to_owned(),
    ]
    .join(&F.to_string())
}

fn answer(mode: &str, bytes: &[u8]) -> String {
    if mode == "sniff" {
        return sniff_format(bytes).to_owned();
    }
    let input = String::from_utf8(bytes.to_vec()).expect("UTF-8");
    match mode {
        "web" => format!(
            "{}{R}{}",
            b(is_web_url(&input)),
            url_text(web_url(&input).as_ref())
        ),
        "url" => {
            let u = Url::new(&input);
            format!(
                "{}{F}{}{F}{}{F}{}{R}{}",
                b(u.is_valid()),
                u.scheme(),
                u.host(),
                b(u.host().is_empty()),
                if u.is_valid() {
                    url_text(Some(&u))
                } else {
                    "-".into()
                }
            )
        }
        "host" => b(is_private_host(&input)).to_owned(),
        "redirect" => {
            let (from, to) = input.split_once(F).expect("two URLs");
            let (from, to) = (Url::new(from), Url::new(to));
            format!(
                "{}{F}{}{F}{}",
                b(redirect_allowed(&from, &to, &is_private_host)),
                b(redirect_allowed(&from, &to, &|_| false)),
                to.to_display_string()
            )
        }
        _ => panic!("mode {mode}"),
    }
}

#[test]
fn every_input_as_the_cs() {
    let dump = std::env::var("BRULION_WEBPICTURE_DUMP").ok();
    let mut differ = Vec::new();
    let mut count = 0;
    for (i, line) in include_str!("qt_oracle.txt").lines().enumerate() {
        let mut parts = line.split('\t');
        let (Some(mode), Some(input), Some(expected)) = (parts.next(), parts.next(), parts.next())
        else {
            panic!("{line}");
        };
        let bytes = unhex(input);
        let got = answer(mode, &bytes);
        count += 1;
        if sha256_hex(got.as_bytes()) != expected {
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).expect("dump folder");
                std::fs::write(format!("{dir}/{i:04}.txt"), got.as_bytes()).expect("dump");
            }
            differ.push(format!(
                "{i:04} {mode} {:?}",
                String::from_utf8_lossy(&bytes)
            ));
        }
    }
    assert_eq!(count, 5619);
    assert!(
        differ.is_empty(),
        "{} of {count} differ:\n{}",
        differ.len(),
        differ
            .iter()
            .take(60)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
