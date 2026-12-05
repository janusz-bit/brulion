//! Property tests of the index cache's codec: a record decodes to exactly the parse it was
//! encoded from (random notes of Polish text, emoji and every construct), and no input — random
//! bytes, mutated records, mutated files — panics; what a mutated record decodes to encodes and
//! decodes again to itself.

mod common;

use std::sync::Arc;

use brulion_index::indexcache::*;
use brulion_markdown::{VaultConfig, parse_note_shared};
use common::dump_note;
use proptest::prelude::*;

const PIECES: &[&str] = &[
    "- ",
    "  - ",
    "\t- ",
    "1. ",
    "- [ ] ",
    "- [x] ",
    "- TODO ",
    "# ",
    "## ",
    "> ",
    "> [!tip] ",
    "\n",
    "\r\n",
    "\r",
    "Zażółć",
    "gęślą",
    "jaźń",
    "🦕",
    "😀",
    "𝔸",
    "é̂",
    " ",
    "  ",
    "[[Łódź]]",
    "[[a|b]]",
    "![[x.png]]",
    "((abc))",
    "[md](a%20b.md)",
    "<https://e.pl>",
    "#tag",
    "#Żółw",
    "📅 2026-10-20",
    "⏳ 2026-11-01",
    "✅ 2026-10-21",
    "🔁 every week",
    "⏫",
    "🆔 abc12",
    "⛔ abc12",
    "⏰ 2026-10-29 09:00",
    "⏰! 2026-10-30",
    "^id-1",
    "klucz:: wartość",
    "pusty::",
    "```\n",
    "```js\n",
    "$$\n",
    "%%",
    "| a | b |\n|---|---|\n",
    "---\n",
    "tags: [a, b]\n",
    "aliases: [Ćma]\n",
    ":LOGBOOK:\nCLOCK: [2026-11-10 Tue 10:00]--[2026-11-10 Tue 11:30] =>  1:30\n:END:\n",
];

fn note_text() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(PIECES), 0..40).prop_map(|p| p.concat())
}

fn path() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "a.md",
        "Łódź/Żółw.md",
        "journals/2026-10-28.md",
        "🦕 notatka.md",
        "a/b/𝔸.md",
    ])
    .prop_map(str::to_owned)
}

fn identity() -> Identity {
    Identity::current(&VaultConfig::default(), "v", 2, "6.12.0", "0.36.8")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn record_decodes_to_its_parse(path in path(), text in note_text()) {
        let config = VaultConfig::default();
        let content: Arc<str> = Arc::from(text.as_str());
        let parsed = parse_note_shared(&path, &content, &config, &jiff::tz::TimeZone::UTC);
        let body = encode_note(&parsed, &content).expect("a record");
        let decoded = decode_note(&body, &path, &content, &config).expect("decodes");
        prop_assert_eq!(dump_note(&decoded), dump_note(&parsed));
        prop_assert_eq!(encode_note(&decoded, &content).expect("again"), body);
    }

    #[test]
    fn random_bodies_never_panic(body in prop::collection::vec(any::<u8>(), 0..300), text in note_text()) {
        let content: Arc<str> = Arc::from(text.as_str());
        let _ = decode_note(&body, "a.md", &content, &VaultConfig::default());
    }

    #[test]
    fn mutated_records_decode_to_themselves(
        text in note_text(),
        flips in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..6),
        cut in any::<prop::sample::Index>(),
        cut_it in any::<bool>(),
    ) {
        let config = VaultConfig::default();
        let content: Arc<str> = Arc::from(text.as_str());
        let mut body = encode_note(&parse_note_shared("a.md", &content, &config, &jiff::tz::TimeZone::UTC), &content).expect("a record");
        for (at, v) in flips {
            let i = at.index(body.len());
            body[i] = v;
        }
        if cut_it {
            body.truncate(cut.index(body.len() + 1));
        }
        if let Some(note) = decode_note(&body, "a.md", &content, &config)
            && let Some(again) = encode_note(&note, &content)
        {
            let twice = decode_note(&again, "a.md", &content, &config).expect("its own record");
            prop_assert_eq!(dump_note(&twice), dump_note(&note));
        }
    }

    #[test]
    fn files_never_panic(
        texts in prop::collection::vec(note_text(), 0..5),
        flips in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..4),
        random in prop::collection::vec(any::<u8>(), 0..200),
    ) {
        let config = VaultConfig::default();
        let notes = texts
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let content: Arc<str> = Arc::from(t.as_str());
                SnapshotNote {
                    path: format!("n{i}.md"),
                    note: Some(Arc::new(parse_note_shared(&format!("n{i}.md"), &content, &config, &jiff::tz::TimeZone::UTC))),
                    content_key: content_key(&content),
                    content: Some(content),
                    stat: Some(FileStat { size: t.len() as i64, mtime_ms: 1 }),
                }
            })
            .collect();
        let snapshot = SnapshotData { identity: identity(), notes, search: None, search_complete: false };
        let mut file = encode(Arc::new(snapshot));
        prop_assert!(Reader::open(file.clone(), &identity()).is_ok());
        let flipped = !flips.is_empty();
        for (at, v) in flips {
            let i = at.index(file.len());
            file[i] = v;
        }
        if let Ok(reader) = Reader::open(file, &identity()) {
            for (i, t) in texts.iter().enumerate() {
                let content: Arc<str> = Arc::from(t.as_str());
                if let Some(r) = reader.find(&format!("n{i}.md")) {
                    let decoded = reader.decode_note(r, &format!("n{i}.md"), &content, &config);
                    if !flipped {
                        prop_assert!(decoded.is_some());
                    }
                }
            }
        }
        let _ = Reader::open(random, &identity());
    }
}
