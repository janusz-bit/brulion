//! The frozen corpus (tests/common/notecorpus.h) against the C++: each note's record body is the
//! C++'s byte for byte, and the C++'s bodies decode to `parse_note`'s parse.

mod common;

use std::sync::Arc;

use brulion_index::indexcache::{decode_note, encode_note};
use brulion_markdown::{VaultConfig, parse_note_shared};
use common::*;

fn first_difference(a: &[u8], b: &[u8]) -> Option<usize> {
    (0..a.len().max(b.len())).find(|&i| a.get(i) != b.get(i))
}

#[test]
fn corpus_bodies_are_the_cpps() {
    let config = VaultConfig::default();
    let mut compared = 0;
    let mut failures = Vec::new();
    for n in corpus() {
        if n.lone_surrogate {
            continue;
        }
        let content: Arc<str> = Arc::from(n.content.as_str());
        let note = parse_note_shared(&n.path, &content, &config, &jiff::tz::TimeZone::UTC);
        let ours = encode_note(&note, &content);
        compared += 1;
        if ours != n.body {
            let (a, b) = (ours.unwrap_or_default(), n.body.clone().unwrap_or_default());
            let at = first_difference(&a, &b).unwrap_or(0);
            let lo = at.saturating_sub(24);
            failures.push(format!(
                "{}: first difference at {at}\n  rust {}\n  c++  {}",
                n.path,
                hex(&a[lo.min(a.len())..(at + 24).min(a.len())]),
                hex(&b[lo.min(b.len())..(at + 24).min(b.len())])
            ));
        }
    }
    assert!(compared > 80);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn cpp_bodies_decode_to_the_parse() {
    let config = VaultConfig::default();
    let mut decoded = 0;
    for n in corpus() {
        let Some(body) = &n.body else { continue };
        if n.lone_surrogate {
            continue;
        }
        let content: Arc<str> = Arc::from(n.content.as_str());
        let parsed = parse_note_shared(&n.path, &content, &config, &jiff::tz::TimeZone::UTC);
        let note = decode_note(body, &n.path, &content, &config)
            .unwrap_or_else(|| panic!("{} does not decode", n.path));
        assert_eq!(dump_note(&note), dump_note(&parsed), "{}", n.path);
        decoded += 1;
    }
    assert!(decoded > 80);
}
