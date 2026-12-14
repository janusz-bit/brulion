//! Properties: a comment written and read back is the same comment; the keys Brulion does not
//! know survive a write; any text parses without a panic; threads hold every comment once.

use brulion_comments::*;
use jiff::tz::TimeZone;
use proptest::prelude::*;

/// Values YAML keeps as Brulion writes them: no quote or backslash (written escaped, read back
/// with the escapes — see the crate's "Found while porting"), no line break, no white space but
/// spaces at either end (others are trimmed away unquoted).
fn value() -> impl Strategy<Value = String> {
    "[a-zA-Ząćęłńóśźż0-9 :#,.!?&*@%'-]{0,14}"
}

fn note() -> impl Strategy<Value = String> {
    "(Projekty|Dziennik|Żółw)/[a-zA-Ząćęłńóśźż0-9 ]{1,10}\\.md"
}

fn created() -> impl Strategy<Value = Option<jiff::civil::DateTime>> {
    prop::option::of(
        (1i16..=9999, 1i8..=12, 1i8..=28, 0i8..24, 0i8..60, 0i8..60)
            .prop_map(|(y, mo, d, h, mi, s)| jiff::civil::date(y, mo, d).at(h, mi, s, 0)),
    )
}

fn comment() -> impl Strategy<Value = Comment> {
    (
        note(),
        "[a-z0-9]{0,6}",
        value(),
        created(),
        value(),
        any::<bool>(),
        "([^\r]{0,30}\n)?",
    )
        .prop_map(
            |(note, block, author, created, reply_to, resolved, text)| Comment {
                id: "20261129-101200-ania-k3f9".into(),
                note,
                block,
                author,
                created,
                created_offset: None,
                reply_to,
                resolved,
                text,
            },
        )
}

proptest! {
    #[test]
    fn written_and_read_back(c in comment()) {
        let file = serialize_comment(&c, "");
        let back = parse_comment(&c.id, &file).expect("a comment");
        prop_assert_eq!(back, c);
    }

    #[test]
    fn unknown_keys_are_kept(c in comment(), keys in prop::collection::vec("[a-ząż][a-ząż_]{0,8}: [a-z0-9 ]{0,8}", 0..4)) {
        let keys: Vec<String> = keys.into_iter().filter(|k| {
            !["note", "block", "author", "created", "reply-to", "resolved"].contains(&k.split(':').next().unwrap())
        }).map(|k| k.trim().to_string()).collect();
        let previous = format!("---\nnote: a.md\n{}---\nstare\n", keys.iter().map(|k| format!("{k}\n")).collect::<String>());
        let file = serialize_comment(&c, &previous);
        for k in &keys {
            let line = format!("{k}\n");
            prop_assert!(file.contains(&line), "{} lost in {}", k, file);
        }
        // And again: written over the new file, nothing is lost or doubled.
        prop_assert_eq!(serialize_comment(&c, &file), file);
    }

    #[test]
    fn any_text_parses_without_a_panic(id in "[a-z0-9-]{0,10}", text in "(---\r?\n)?[^\u{0}]{0,80}(\n---\n)?[^\u{0}]{0,20}") {
        if let Some(c) = parse_comment(&id, &text) {
            prop_assert!(!c.note.is_empty());
            prop_assert!(!c.note.split('/').any(|s| s == ".."));
            let again = serialize_comment(&c, &text);
            prop_assert!(parse_comment(&id, &again).is_some());
        }
    }

    #[test]
    fn threads_hold_every_comment_once(list in prop::collection::vec(("[a-f]", created(), prop::option::of("[a-g]")), 0..12)) {
        let comments: Vec<Comment> = list.iter().map(|(id, created, reply)| Comment {
            id: id.clone(),
            created: *created,
            reply_to: reply.clone().unwrap_or_default(),
            ..Default::default()
        }).collect();
        let threads = threads_of(comments.clone(), &TimeZone::UTC);
        let total: usize = threads.iter().map(|t| 1 + t.replies.len()).sum();
        prop_assert_eq!(total, comments.len());
        // A thread's answers each follow a comment of the id they answer in that thread (the
        // first, or an answer before them); a thread starts with a comment answering nobody in
        // the list unless it closes a circle of answers.
        for t in &threads {
            for (k, r) in t.replies.iter().enumerate() {
                prop_assert!(!r.reply_to.is_empty());
                prop_assert!(
                    t.first.id == r.reply_to || t.replies[..k].iter().any(|p| p.id == r.reply_to),
                    "{} answers {} out of its thread", r.id, r.reply_to
                );
            }
        }
        // Ids are unique in a store: there, an answer to a comment in the list never starts a
        // thread, but where answers go round in a circle.
        let mut ids: Vec<&str> = comments.iter().map(|c| c.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() == comments.len() {
            for t in &threads {
                let answered = t.first.reply_to.as_str();
                if !comments.iter().any(|c| c.id == answered) {
                    continue;
                }
                // On a circle: following "reply-to" from it comes back to it.
                let mut next = answered;
                for _ in 0..comments.len() {
                    if next == t.first.id {
                        break;
                    }
                    match comments.iter().find(|c| c.id == next) {
                        Some(c) => next = &c.reply_to,
                        None => break,
                    }
                }
                prop_assert_eq!(next, t.first.id.as_str(), "{} starts a thread", &t.first.id);
            }
        }
        if !comments.is_empty() {
            prop_assert!(!threads.is_empty());
        }
    }

    #[test]
    fn ids_name_comment_files(author in "\\PC{0,40}", random in any::<u32>()) {
        let when = jiff::civil::date(2026, 11, 29).at(10, 12, 5, 0);
        let id = new_comment_id(&when, &author, random);
        prop_assert!(is_comment_path(&comment_file(&id)));
        prop_assert!(id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
        prop_assert!(id.len() <= 15 + 1 + 32 + 1 + 4);
    }
}
