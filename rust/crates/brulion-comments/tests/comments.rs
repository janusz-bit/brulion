//! `tst_comments.cpp`, function by function: one file each, read and written with the keys Brulion
//! does not know kept, ids that sort by time and never collide, threads (an answer to an answer
//! joins the thread), and the store over a notebook — written, listed per page, resolved, removed,
//! following a page's rename. The store runs over an in-memory notebook (`common::MemFiles`).

mod common;

use brulion_comments::*;
use common::MemFiles;
use jiff::civil::{DateTime, date};
use jiff::tz::TimeZone;

fn at(y: i16, mo: i8, d: i8, h: i8, mi: i8, s: i8) -> DateTime {
    date(y, mo, d).at(h, mi, s, 0)
}

/// `Comment{id, note, block, author, created, replyTo, resolved, text}` as the C++ tests write it.
#[allow(clippy::too_many_arguments)]
fn comment(
    id: &str,
    note: &str,
    block: &str,
    author: &str,
    created: Option<DateTime>,
    reply_to: &str,
    resolved: bool,
    text: &str,
) -> Comment {
    Comment {
        id: id.into(),
        note: note.into(),
        block: block.into(),
        author: author.into(),
        created,
        created_offset: None,
        reply_to: reply_to.into(),
        resolved,
        text: text.into(),
    }
}

#[test]
fn parses_a_file() {
    let file = "---\n\
                note: Projekty/Dom.md\n\
                block: k3f9ab\n\
                author: Ania Żółwińska\n\
                created: 2026-11-29T10:12:00\n\
                reply-to: 20261129-100500-jan-p2x1\n\
                resolved: true\n\
                kolor: zielony\n\
                ---\n\
                Czy **parter** zostaje?\n\
                Druga linia.\n";
    let c = parse_comment("20261129-101200-ania-k3f9", file).expect("a comment");
    assert_eq!(c.id, "20261129-101200-ania-k3f9");
    assert_eq!(c.note, "Projekty/Dom.md");
    assert_eq!(c.block, "k3f9ab");
    assert_eq!(c.author, "Ania Żółwińska");
    assert_eq!(c.created, Some(at(2026, 11, 29, 10, 12, 0)));
    assert_eq!(c.created_offset, None);
    assert_eq!(c.reply_to, "20261129-100500-jan-p2x1");
    assert!(c.resolved);
    assert_eq!(c.text, "Czy **parter** zostaje?\nDruga linia.\n");

    // Written again: the known keys in their order, the unknown one kept, the text as it is.
    let mut changed = c.clone();
    changed.resolved = false;
    let again = serialize_comment(&changed, file);
    assert!(again.contains("kolor: zielony\n"), "{again}");
    assert!(!again.contains("resolved"));
    assert_eq!(parse_comment(&c.id, &again).unwrap().text, c.text);
    assert_eq!(parse_comment(&c.id, &again).unwrap().author, c.author);
    // A block's "^" and quotes as YAML writes them are read too.
    let quoted = parse_comment(
        "a",
        "---\nnote: \"Dziennik/2026-11-29.md\"\nblock: ^abc\n---\nx\n",
    )
    .expect("quoted");
    assert_eq!(quoted.note, "Dziennik/2026-11-29.md");
    assert_eq!(quoted.block, "abc");
}

#[test]
fn keys_as_people_write_them() {
    // "tak" / "yes" resolve; a quote on one side is part of the value; a value YAML would read
    // otherwise is quoted when written, and read back the same.
    let c = parse_comment(
        "a",
        "---\nnote: Plan.md\nauthor: \"Ania\nresolved: tak\n---\nx\n",
    )
    .expect("c");
    assert_eq!(c.author, "\"Ania");
    assert!(c.resolved);
    assert!(
        parse_comment("a", "---\nnote: Plan.md\nresolved: yes\n---\nx\n")
            .unwrap()
            .resolved
    );
    assert!(
        !parse_comment("a", "---\nnote: Plan.md\nresolved: może\n---\nx\n")
            .unwrap()
            .resolved
    );
    for author in ["Ania: szefowa", "#ania", "-Jan", " Ola"] {
        let w = comment("a", "Plan.md", "", author, None, "", false, "x\n");
        let file = serialize_comment(&w, "");
        assert!(file.contains("author: \""), "{file}");
        assert_eq!(parse_comment("a", &file).unwrap().author, author); // read back as written
    }
    let plain = comment("a", "Plan.md", "", "Ania Żółwińska", None, "", false, "x\n");
    assert!(serialize_comment(&plain, "").contains("author: Ania Żółwińska\n"));
}

#[test]
fn refuses_what_is_no_comment() {
    for (row, text) in [
        ("no frontmatter", "Czy parter?\n"),
        ("no note", "---\nauthor: Ania\n---\nx\n"),
        ("an unfinished frontmatter", "---\nnote: a.md\nx\n"),
        (
            "a note outside the notebook",
            "---\nnote: ../a.md\n---\nx\n",
        ),
    ] {
        assert!(parse_comment("id", text).is_none(), "{row}");
    }
}

#[test]
fn ids() {
    let when = at(2026, 11, 29, 10, 12, 5);
    assert_eq!(
        new_comment_id(&when, "Ania Żółwińska", 0),
        "20261129-101205-ania-zolwinska-aaaa"
    );
    assert_eq!(new_comment_id(&when, "", 1), "20261129-101205-anon-aaab");
    let long_name = new_comment_id(&when, &"x".repeat(60), 7);
    assert!(long_name.len() <= 15 + 1 + 32 + 1 + 4);
    assert_ne!(new_comment_id(&when, "a", 1), new_comment_id(&when, "a", 2));
    assert!(new_comment_id(&when, "a", 5 * 26 * 26 * 26).ends_with("-faaa")); // every letter of the random
    assert!(is_comment_path(&comment_file(&new_comment_id(
        &when, "Ania", 9
    ))));
}

#[test]
fn threads() {
    let t = |minute| Some(at(2026, 11, 29, 10, minute, 0));
    let list = vec![
        comment(
            "c",
            "a.md",
            "",
            "Jan",
            t(3),
            "b",
            false,
            "odpowiedź na odpowiedź",
        ),
        comment("a", "a.md", "", "Ania", t(1), "", true, "pierwszy"),
        comment("b", "a.md", "", "Jan", t(2), "a", false, "odpowiedź"),
        comment("d", "a.md", "blk", "Ania", t(4), "", false, "drugi wątek"),
        comment("e", "a.md", "", "Jan", t(5), "zgubiony", false, "bez wątku"),
    ];
    let threads = threads_of(list, &TimeZone::UTC);
    assert_eq!(threads.len(), 3);
    assert_eq!(threads[0].first.id, "a");
    assert!(threads[0].first.resolved);
    assert_eq!(threads[0].replies.len(), 2);
    assert_eq!(threads[0].replies[0].id, "b");
    assert_eq!(threads[0].replies[1].id, "c");
    assert_eq!(threads[1].first.id, "d");
    // An answer to a comment that is gone: a thread of its own.
    assert_eq!(threads[2].first.id, "e");
}

#[test]
fn store_over_a_vault() {
    let mut files = MemFiles::default();
    files.write_text("Projekty/Dom.md", "- parter ^k3f9ab\n");
    let mut store = CommentStore::new(files, TimeZone::UTC);
    let mut n = 0u32;
    store.set_random(move || {
        n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        n
    });
    let now = at(2026, 11, 29, 10, 12, 0);
    let first = store
        .add(
            "Projekty/Dom.md",
            "k3f9ab",
            "Ania",
            "Czy parter zostaje?",
            "",
            now,
        )
        .expect("first");
    assert!(store.files_mut().exists(&comment_file(&first.id)));
    let answer = store
        .add(
            "Projekty/Dom.md",
            "",
            "Jan",
            "Tak.",
            &first.id,
            now + jiff::Span::new().seconds(60),
        )
        .expect("answer");
    assert!(store.add("Inna.md", "", "Jan", "Obok.", "", now).is_some());
    assert!(
        store
            .add("Projekty/Dom.md", "", "Jan", "  ", "", now)
            .is_none()
    ); // nothing said

    let threads = store.threads("Projekty/Dom.md");
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].first.text, "Czy parter zostaje?\n");
    assert_eq!(threads[0].replies[0].author, "Jan");
    assert_eq!(store.count("Projekty/Dom.md"), 2);
    assert_eq!(store.open_threads("Projekty/Dom.md"), 1);

    assert!(store.set_resolved(&first.id, true));
    assert_eq!(store.open_threads("Projekty/Dom.md"), 0);
    assert!(store.threads("Projekty/Dom.md")[0].first.resolved);

    // A page renamed: its comments follow (each file's note rewritten), others stay.
    assert_eq!(
        store.follow_rename("Projekty/Dom.md", "Projekty/Dom nad jeziorem.md"),
        2
    );
    assert_eq!(store.count("Projekty/Dom.md"), 0);
    assert_eq!(store.count("Projekty/Dom nad jeziorem.md"), 2);
    assert_eq!(store.count("Inna.md"), 1);

    assert!(store.remove(&answer.id));
    assert_eq!(store.count("Projekty/Dom nad jeziorem.md"), 1);
    assert!(!store.remove("nie-ma"));
    // A file there that is no comment is left alone.
    store
        .files_mut()
        .write_text(".brulion/comments/zepsuty.md", "bez frontmatteru\n");
    assert_eq!(store.all().len(), 2);
}

// --- Beyond the C++ tests: the store's edges over the in-memory notebook.

#[test]
fn a_taken_id_is_never_written_over() {
    let mut store = CommentStore::new(MemFiles::default(), TimeZone::UTC);
    let randoms = std::sync::Mutex::new(vec![7u32, 7, 7, 8]);
    store.set_random(move || randoms.lock().unwrap().remove(0));
    let now = at(2026, 11, 29, 10, 12, 0);
    let a = store
        .add("a.md", "", "Żaneta", "pierwsza", "", now)
        .unwrap();
    let b = store.add("a.md", "", "Żaneta", "druga", "", now).unwrap();
    assert_eq!(a.id, "20261129-101200-zaneta-aaah");
    assert_eq!(b.id, "20261129-101200-zaneta-aaai"); // 7 taken twice, then 8
    assert_eq!(store.count("a.md"), 2);
}

#[test]
fn a_failed_write_adds_nothing() {
    let files = MemFiles {
        fail_writes: true,
        ..Default::default()
    };
    let mut store = CommentStore::new(files, TimeZone::UTC);
    assert!(
        store
            .add("a.md", "", "Ola", "x", "", at(2026, 1, 1, 0, 0, 0))
            .is_none()
    );
    assert!(!store.set_resolved("nie-ma", true));
}

#[test]
fn set_resolved_keeps_unknown_keys_and_skips_a_needless_write() {
    let mut files = MemFiles::default();
    files.write_text(
        ".brulion/comments/k.md",
        "---\nnote: a.md\nkolor: zielony\nresolved: tak\n---\nłódź\n",
    );
    files.writes.clear();
    let mut store = CommentStore::new(files, TimeZone::UTC);
    assert!(store.set_resolved("k", true));
    assert!(store.files().writes.is_empty()); // already resolved
    assert!(store.set_resolved("k", false));
    assert_eq!(
        store.files().files[".brulion/comments/k.md"],
        "---\nnote: a.md\nkolor: zielony\n---\nłódź\n"
    );
}

#[test]
fn a_comment_with_extra_keys_is_one_write() {
    let mut store = CommentStore::new(MemFiles::default(), TimeZone::UTC);
    store.set_random(|| 7);
    let quote = r#"Zażółć "gęślą" jaźń \ c:\dom\"#;
    let made = store
        .add_with_extra(
            "Projekty/Dom.md",
            "k3f9ab",
            "Ania Żółwińska",
            "Czy **parter** zostaje?",
            "",
            at(2026, 11, 29, 10, 12, 0),
            &[("quote", quote), ("kolor", "zielony")],
        )
        .expect("written");
    assert_eq!(made.block, "k3f9ab");
    let path = comment_file(&made.id);
    // The block and the keys Brulion does not know are in the file from its first write: no
    // moment in which the notebook (its history, its sync) holds the comment without them.
    assert_eq!(store.files().writes, vec![path.clone()]);
    assert_eq!(
        store.files().files[&path],
        concat!(
            "---\n",
            "note: Projekty/Dom.md\n",
            "block: k3f9ab\n",
            "author: Ania Żółwińska\n",
            "created: 2026-11-29T10:12:00\n",
            "quote: \"Zażółć \\\"gęślą\\\" jaźń \\\\ c:\\\\dom\\\\\"\n",
            "kolor: \"zielony\"\n",
            "---\n",
            "Czy **parter** zostaje?\n",
        )
    );
    // Read back, it is the comment that was written; resolving it keeps the extra keys.
    assert_eq!(store.all(), vec![made.clone()]);
    assert!(store.set_resolved(&made.id, true));
    let resolved = &store.files().files[&path];
    assert!(resolved.contains("block: k3f9ab\n"), "{resolved}");
    assert!(resolved.contains("resolved: true\n"), "{resolved}");
    assert!(
        resolved.contains("quote: \"Zażółć \\\"gęślą\\\" jaźń \\\\ c:\\\\dom\\\\\"\n"),
        "{resolved}"
    );
}

#[test]
fn extra_keys_never_stand_in_for_the_comments_own() {
    let mut store = CommentStore::new(MemFiles::default(), TimeZone::UTC);
    store.set_random(|| 7);
    let made = store
        .add_with_extra(
            "a.md",
            "",
            "Ola",
            "łódź",
            "",
            at(2026, 1, 1, 0, 0, 0),
            &[
                // Brulion's own keys, in any letter case: the comment's fields say them.
                ("resolved", "true"),
                ("Note", "inna.md"),
                ("BLOCK", "zzz"),
                // No key, a key that is no word, a key over lines.
                ("", "nic"),
                ("dwa słowa", "nic"),
                ("a:b", "nic"),
                ("klucz\nresolved", "true"),
                // A value over lines stays one line: it cannot start a key of its own.
                ("quote", "pierwsza\r\nresolved: true\n---\ntrzecia"),
            ],
        )
        .expect("written");
    let text = &store.files().files[&comment_file(&made.id)];
    assert_eq!(
        text,
        concat!(
            "---\n",
            "note: a.md\n",
            "author: Ola\n",
            "created: 2026-01-01T00:00:00\n",
            "quote: \"pierwsza resolved: true --- trzecia\"\n",
            "---\n",
            "łódź\n",
        )
    );
    let read = parse_comment(&made.id, text).expect("a comment");
    assert_eq!(read.note, "a.md");
    assert_eq!(read.block, "");
    assert!(!read.resolved);
    assert_eq!(read.text, "łódź\n");
}

#[test]
fn add_is_add_without_extra_keys() {
    let now = at(2026, 11, 29, 10, 12, 0);
    let mut plain = CommentStore::new(MemFiles::default(), TimeZone::UTC);
    plain.set_random(|| 7);
    let a = plain.add("a.md", "k1", "Żaneta", "gęś", "", now).unwrap();
    let mut extra = CommentStore::new(MemFiles::default(), TimeZone::UTC);
    extra.set_random(|| 7);
    let b = extra
        .add_with_extra("a.md", "k1", "Żaneta", "gęś", "", now, &[])
        .unwrap();
    assert_eq!(a, b);
    assert_eq!(plain.files().files, extra.files().files);
    assert_eq!(plain.files().writes.len(), 1);
    // Nothing said, no page, a failed write: nothing, as `add`.
    assert!(
        extra
            .add_with_extra("a.md", "", "Żaneta", " \n", "", now, &[("quote", "x")])
            .is_none()
    );
    assert!(
        extra
            .add_with_extra("", "", "Żaneta", "x", "", now, &[("quote", "x")])
            .is_none()
    );
    assert_eq!(extra.files().writes.len(), 1);
}

#[test]
fn the_folder_as_qdir_lists_it() {
    let mut files = MemFiles::default();
    for (name, note) in [
        ("b.md", "x.md"),
        ("a.md", "x.md"),
        (".ukryty.md", "x.md"),
        ("c.txt", "x.md"),
        ("D.MD", "x.md"),
    ] {
        files.write_text(
            &format!(".brulion/comments/{name}"),
            &format!("---\nnote: {note}\n---\n"),
        );
    }
    let mut store = CommentStore::new(files, TimeZone::UTC);
    // "D.MD" matches "*.md" but its id names "D.md", which is not there; hidden and .txt are left out.
    let ids: Vec<String> = store.all().into_iter().map(|c| c.id).collect();
    assert_eq!(ids, ["a", "b"]);
}

/// A comment's file and the copies a sync leaves beside it when two devices wrote it at once.
const COMMENT_ID: &str = "20261129-101200-ania-k3f9";
/// What each sync names its copy (the "<id>" of `.brulion/comments/<id>.md`).
const CONFLICT_COPY_IDS: [&str; 7] = [
    // GitHub sync (`brulion_github::reposync`: the device name "GitHub").
    "20261129-101200-ania-k3f9.conflict-GitHub-20261214-101500",
    // The same second again: the vault makes the name unique with " 2".
    "20261129-101200-ania-k3f9.conflict-GitHub-20261214-101500 2",
    // Syncthing.
    "20261129-101200-ania-k3f9.sync-conflict-20261214-093000-ABCDEFG",
    // A copy of a copy.
    "20261129-101200-ania-k3f9.sync-conflict-20261214-093000-ABCDEFG.sync-conflict-20261215-093000-HIJKLMN",
    // Nextcloud/WebDAV and device-to-device sync (`brulion_sync::conflict_copy_path`).
    "20261129-101200-ania-k3f9.conflict-Telefon-Łucji-20261214-091500",
    // The editor's own copy of what could not be saved.
    "20261129-101200-ania-k3f9.conflict-local-20261214-101500",
    // The marker in any letter case, as storage that folds case hands it over.
    "20261129-101200-ania-k3f9.Conflict-Laptop-Żanety-20261214-101112",
];

fn comment_text(note: &str, said: &str) -> String {
    format!(
        "---\nnote: {note}\nauthor: Ania Żółwińska\ncreated: 2026-11-29T10:12:00\n---\n{said}\n"
    )
}

#[test]
fn conflict_copies_are_no_comments() {
    let mut files = MemFiles::default();
    files.write_text(
        &comment_file(COMMENT_ID),
        &comment_text(
            "Projekty/Dom.md",
            "Czy **parter** zostaje? Zażółć gęślą jaźń.",
        ),
    );
    for (i, copy) in CONFLICT_COPY_IDS.iter().enumerate() {
        files.write_text(
            &comment_file(copy),
            &comment_text(
                "Projekty/Dom.md",
                &format!("Wersja z drugiego urządzenia nr {i}: źdźbło."),
            ),
        );
    }
    let before = files.files.clone();
    files.writes.clear();
    let mut store = CommentStore::new(files, TimeZone::UTC);
    assert!(!is_conflict_copy_id(COMMENT_ID));
    for copy in CONFLICT_COPY_IDS {
        assert!(is_conflict_copy_id(copy), "{copy}");
    }

    // One comment was written, one is listed — not one more for every copy.
    let all = store.all();
    assert_eq!(
        all.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        [COMMENT_ID]
    );
    assert_eq!(all[0].text, "Czy **parter** zostaje? Zażółć gęślą jaźń.\n");
    assert_eq!(all[0].author, "Ania Żółwińska");
    let threads = store.threads("Projekty/Dom.md");
    assert_eq!(threads.len(), 1);
    assert!(threads[0].replies.is_empty());
    assert_eq!(store.count("Projekty/Dom.md"), 1);
    assert_eq!(store.open_threads("Projekty/Dom.md"), 1);

    // A copy is no comment by its id either: never resolved (written again) as one.
    for copy in CONFLICT_COPY_IDS {
        assert!(!store.set_resolved(copy, true), "{copy}");
        assert!(!store.set_resolved(copy, false), "{copy}");
    }
    assert!(store.files().writes.is_empty());

    // The page renamed: its comment follows; the copies stay byte for byte as the sync wrote
    // them (GitHub sync tells its copy by its content: a rewritten one would be made again).
    assert_eq!(
        store.follow_rename("Projekty/Dom.md", "Projekty/Dom nad jeziorem.md"),
        1
    );
    assert_eq!(store.files().writes, [comment_file(COMMENT_ID)]);
    assert_eq!(store.count("Projekty/Dom nad jeziorem.md"), 1);
    assert_eq!(store.count("Projekty/Dom.md"), 0);
    for copy in CONFLICT_COPY_IDS {
        let file = comment_file(copy);
        assert_eq!(store.files().files[&file], before[&file], "{copy}");
    }

    // The comment itself is resolved as ever; the copies wait for their merge.
    assert!(store.set_resolved(COMMENT_ID, true));
    assert_eq!(store.open_threads("Projekty/Dom nad jeziorem.md"), 0);

    // A copy is discarded by its id as any file of the folder is removed: into the trash, the
    // comment beside it untouched.
    let discarded = CONFLICT_COPY_IDS[0];
    assert!(store.remove(discarded));
    assert_eq!(store.files().trash, [comment_file(discarded)]);
    assert_eq!(store.count("Projekty/Dom nad jeziorem.md"), 1);
    assert!(store.remove(COMMENT_ID));
    assert!(store.all().is_empty());
    assert_eq!(store.files().files.len(), CONFLICT_COPY_IDS.len() - 1);
}

#[test]
fn a_conflict_copy_alone_is_no_comment() {
    // The comment removed on this device and changed on another: only the copy is left.
    let mut files = MemFiles::default();
    files.write_text(
        &comment_file("20261129-101200-ania-k3f9.sync-conflict-20261214-093000-ABCDEFG"),
        &comment_text("Żółw.md", "łódź"),
    );
    let mut store = CommentStore::new(files, TimeZone::UTC);
    assert!(store.all().is_empty());
    assert!(store.threads("Żółw.md").is_empty());
    assert_eq!(store.count("Żółw.md"), 0);
    assert_eq!(store.open_threads("Żółw.md"), 0);
}

#[test]
fn dots_hyphens_and_polish_letters_hide_no_comment() {
    // Names people and other tools give comment files: none is a conflict copy.
    let ids = [
        COMMENT_ID,
        "notatka.v2",
        "a.b-c.d",
        "2026.12.14-uwaga-do-§-3.1",
        "zażółć-gęślą.jaźń-ąćęłńóśźż",
        "ŻÓŁĆ.ĄĆĘŁŃÓŚŹŻ",
        "konflikt-wersji",
        "o-konfliktach.sync",
        // The markers need their dot …
        "conflict-GitHub-20261214-101500",
        "sync-conflict-20261214-093000-ABCDEFG",
        "ania-conflict-GitHub-20261214-101500",
        // … and their hyphen.
        "ania.conflicts-of-interest",
        "ania.conflict_local",
    ];
    let mut files = MemFiles::default();
    for id in ids {
        files.write_text(
            &comment_file(id),
            &comment_text("Żółw.md", &format!("o {id}: ąćęłńóśźż")),
        );
    }
    let before = files.files.clone();
    let mut store = CommentStore::new(files, TimeZone::UTC);
    for id in ids {
        assert!(!is_conflict_copy_id(id), "{id}");
    }

    let mut listed: Vec<String> = store.all().into_iter().map(|c| c.id).collect();
    listed.sort();
    let mut expected: Vec<String> = ids.iter().map(ToString::to_string).collect();
    expected.sort();
    assert_eq!(listed, expected);
    for c in store.all() {
        assert_eq!(c.note, "Żółw.md");
        assert_eq!(c.author, "Ania Żółwińska");
        assert_eq!(c.text, format!("o {}: ąćęłńóśźż\n", c.id));
        // Read and written again: the file as it was.
        assert_eq!(
            serialize_comment(&c, &before[&comment_file(&c.id)]),
            before[&comment_file(&c.id)]
        );
    }
    assert_eq!(store.count("Żółw.md"), ids.len());
    assert_eq!(store.threads("Żółw.md").len(), ids.len());

    // Each is a comment by its id too.
    assert_eq!(store.follow_rename("Żółw.md", "Gęś.v2-ź.md"), ids.len());
    assert_eq!(store.count("Gęś.v2-ź.md"), ids.len());
    for id in ids {
        assert!(store.set_resolved(id, true), "{id}");
    }
    assert_eq!(store.open_threads("Gęś.v2-ź.md"), 0);
    for id in ids {
        assert!(store.remove(id), "{id}");
    }
    assert!(store.all().is_empty());
}

#[test]
fn no_author_makes_a_new_comment_a_conflict_copy() {
    // The id's author part is letters, digits and "-": whatever the author is called, the store
    // lists what it has just written.
    let mut store = CommentStore::new(MemFiles::default(), TimeZone::UTC);
    let mut n = 0u32;
    store.set_random(move || {
        n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        n
    });
    let authors = [
        "Łucja Żółć-Kowalska jr.",
        "dr. inż. Ścibor-Śmigły",
        "GitHub.conflict-GitHub-20261214-101500",
        "x.sync-conflict-20261214-093000-ABCDEFG",
        ".conflict-local-20261214-101500.md",
    ];
    let now = at(2026, 12, 14, 10, 15, 0);
    for author in authors {
        let c = store
            .add("Żółw.md", "", author, "Źdźbło.", "", now)
            .expect(author);
        assert!(!c.id.contains('.'), "{}", c.id);
        assert!(
            store.all().iter().any(|listed| listed.id == c.id),
            "{}",
            c.id
        );
        assert!(store.set_resolved(&c.id, true), "{}", c.id);
    }
    assert_eq!(store.count("Żółw.md"), authors.len());
    // (Listed by their ids; every author as given.)
    let mut listed: Vec<String> = store.all().into_iter().map(|c| c.author).collect();
    listed.sort();
    let mut expected = authors.map(str::to_string);
    expected.sort();
    assert_eq!(listed, expected);
}

#[test]
fn created_as_qt_reads_and_writes_it() {
    let c = parse_comment(
        "a",
        "---\nnote: a.md\ncreated: 2026-11-29T10:12:05.9995+01:00\n---\n",
    )
    .unwrap();
    assert_eq!(c.created, Some(date(2026, 11, 29).at(10, 12, 6, 0)));
    assert_eq!(c.created_offset, Some(3600));
    assert!(serialize_comment(&c, "").contains("created: 2026-11-29T10:12:06\n"));
    let c = parse_comment("a", "---\nnote: a.md\ncreated: 2026-11-29T24:00Z\n---\n").unwrap();
    assert_eq!(c.created, Some(date(2026, 11, 30).at(0, 0, 0, 0)));
    assert_eq!(c.created_offset, Some(0));
    let c = parse_comment("a", "---\nnote: a.md\ncreated: wczoraj\n---\n").unwrap();
    assert_eq!(c.created, None);
    assert!(!serialize_comment(&c, "").contains("created"));
}

#[test]
fn threads_order_by_instant_across_offsets() {
    // 10:30 at +02:00 is 08:30 UTC, before 09:00 local (UTC here): it starts the first thread.
    let mut a = comment(
        "a",
        "n.md",
        "",
        "",
        Some(at(2026, 6, 1, 9, 0, 0)),
        "",
        false,
        "",
    );
    let mut b = comment(
        "b",
        "n.md",
        "",
        "",
        Some(at(2026, 6, 1, 10, 30, 0)),
        "",
        false,
        "",
    );
    b.created_offset = Some(7200);
    a.created_offset = None;
    let c = comment("c", "n.md", "", "", None, "", false, ""); // no time: first of all
    let t = threads_of(vec![a, b, c], &TimeZone::UTC);
    let ids: Vec<&str> = t.iter().map(|t| t.first.id.as_str()).collect();
    assert_eq!(ids, ["c", "b", "a"]);
}

#[test]
fn found_while_porting_quotes_come_back_escaped() {
    // The C++ escapes `"` and `\` inside the quotes it writes but reads quotes back without
    // undoing the escapes: such a value grows backslashes at each write (kept as the C++ has it).
    let c = comment("a", "Plan.md", "", "\"Ania\"", None, "", false, "x\n");
    let file = serialize_comment(&c, "");
    assert!(file.contains("author: \"\\\"Ania\\\"\"\n"), "{file}");
    assert_eq!(parse_comment("a", &file).unwrap().author, "\\\"Ania\\\"");
}

/// The ids of `threads` as "first:reply,reply|first:…".
fn thread_ids(threads: &[Thread]) -> String {
    threads
        .iter()
        .map(|t| {
            let replies: Vec<&str> = t.replies.iter().map(|c| c.id.as_str()).collect();
            format!("{}:{}", t.first.id, replies.join(","))
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// A comment on "Dom.md" by `author` at `created`, answering `reply_to`.
fn said(id: &str, author: &str, created: Option<DateTime>, reply_to: &str, text: &str) -> Comment {
    comment(id, "Dom.md", "", author, created, reply_to, false, text)
}

#[test]
fn a_same_second_reply_sorting_before_its_parent_joins_its_thread() {
    // The store hands comments over in file-name order: Jan's answer ("…-jan-…") before Żaneta's
    // question ("…-zaneta-…"), both written in one second.
    let noon = Some(at(2026, 12, 14, 12, 0, 0));
    let list = vec![
        said(
            "20261214-120000-jan-abcd",
            "Jan Kołłątaj",
            noon,
            "20261214-120000-zaneta-wxyz",
            "Zgoda, źdźbło ląduje w łóżku.",
        ),
        said(
            "20261214-120000-zaneta-wxyz",
            "Żaneta Ćwiękała",
            noon,
            "",
            "Czy gęślą jaźń zostaje?",
        ),
    ];
    let threads = threads_of(list, &TimeZone::UTC);
    assert_eq!(
        thread_ids(&threads),
        "20261214-120000-zaneta-wxyz:20261214-120000-jan-abcd"
    );
    assert_eq!(threads[0].first.author, "Żaneta Ćwiękała");
    assert_eq!(threads[0].replies[0].text, "Zgoda, źdźbło ląduje w łóżku.");
}

#[test]
fn a_same_second_reply_sorting_after_its_parent_joins_its_thread() {
    let noon = Some(at(2026, 12, 14, 12, 0, 0));
    let list = vec![
        said(
            "20261214-120000-ania-aaaa",
            "Ania Żółwińska",
            noon,
            "",
            "Pytanie?",
        ),
        said(
            "20261214-120000-zenon-zzzz",
            "Zenon Łęcki",
            noon,
            "20261214-120000-ania-aaaa",
            "Odpowiedź: ąćęłńóśźż.",
        ),
    ];
    let threads = threads_of(list, &TimeZone::UTC);
    assert_eq!(
        thread_ids(&threads),
        "20261214-120000-ania-aaaa:20261214-120000-zenon-zzzz"
    );
}

#[test]
fn a_same_second_chain_sorting_backwards_is_one_thread_parents_first() {
    // c answers b, b answers a, all in one second, handed over as c, b, a.
    let noon = Some(at(2026, 12, 14, 12, 0, 0));
    let list = vec![
        said("c", "Łucja", noon, "b", "trzecia"),
        said("b", "Śmigły", noon, "a", "druga"),
        said("a", "Ąnna", noon, "", "pierwsza"),
        said("d", "Ździsław", noon, "", "osobny wątek"),
    ];
    let threads = threads_of(list, &TimeZone::UTC);
    assert_eq!(thread_ids(&threads), "a:b,c|d:");
}

#[test]
fn a_reply_written_before_its_parent_by_a_skewed_clock_joins_its_thread() {
    // A device's clock was behind: the answer reads 11:59, its question 12:00; a later answer to
    // the question, and an answer to the skewed one, keep their places after it.
    let list = vec![
        said(
            "q",
            "Żaneta",
            Some(at(2026, 12, 14, 12, 0, 0)),
            "",
            "pytanie",
        ),
        said(
            "early",
            "Jan",
            Some(at(2026, 12, 14, 11, 59, 0)),
            "q",
            "za wcześnie",
        ),
        said(
            "late",
            "Ola",
            Some(at(2026, 12, 14, 12, 5, 0)),
            "q",
            "później",
        ),
        said(
            "child",
            "Óla",
            Some(at(2026, 12, 14, 11, 58, 0)),
            "early",
            "jeszcze wcześniej",
        ),
        said(
            "other",
            "Łukasz",
            Some(at(2026, 12, 14, 12, 1, 0)),
            "",
            "drugi",
        ),
    ];
    let threads = threads_of(list, &TimeZone::UTC);
    assert_eq!(thread_ids(&threads), "q:early,child,late|other:");
}

#[test]
fn an_answer_to_a_missing_comment_and_a_cycle_lose_nothing() {
    let noon = Some(at(2026, 12, 14, 12, 0, 0));
    let list = vec![
        // An answer to a comment that is gone: a thread of its own.
        said("sierota", "Jan", noon, "usunięty", "bez rodzica"),
        // Two damaged files answering each other (and one answering itself): the first of the
        // cycle in the order starts the thread; nothing hangs, nothing is lost.
        said("b", "Żaneta", noon, "a", "b→a"),
        said("a", "Ania", noon, "b", "a→b"),
        said("x", "Łukasz", noon, "a", "do cyklu"),
        said("sam", "Ść", noon, "sam", "sam do siebie"),
    ];
    let threads = threads_of(list.clone(), &TimeZone::UTC);
    assert_eq!(thread_ids(&threads), "sierota:|b:a,x|sam:");
    // Deterministic: the same answer every time.
    assert_eq!(
        thread_ids(&threads_of(list, &TimeZone::UTC)),
        "sierota:|b:a,x|sam:"
    );
}
