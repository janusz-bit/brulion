//! `tst_index_linkparts.cpp`: the path parts of a link (docs/SYNTAX.md §2 "Path parts") — what a
//! parent part of [[A/B/C]] opens — and the index's folders with notes (`note_folder`), kept
//! through adds, removals and renames. (`foldersSurviveTheCache` waits for the index cache port.)

#![allow(clippy::type_complexity, clippy::needless_late_init)]

use brulion_index::*;
use brulion_markdown::{LinkPartTarget, LinkPartTargetKind};
use brulion_util::paths;

/// An index of `files`: "path" or "path|alias1,alias2"; non-Markdown files are attachments.
fn index_of(files: &[&str]) -> VaultIndex {
    let mut index = VaultIndex::default();
    for f in files {
        let (path, aliases) = match f.find('|') {
            Some(bar) => (&f[..bar], Some(&f[bar + 1..])),
            None => (*f, None),
        };
        let mut content = "- Notatka\n".to_owned();
        if let Some(a) = aliases {
            content = format!("---\naliases: [{a}]\n---\n{content}");
        }
        index.update(
            path,
            if paths::is_markdown(path) {
                &content
            } else {
                ""
            },
        );
    }
    index
}

fn describe(t: Option<LinkPartTarget>) -> String {
    match t {
        None => "none".into(),
        Some(t) => {
            let kind = match t.kind {
                LinkPartTargetKind::Page => "page",
                LinkPartTargetKind::Folder => "folder",
                LinkPartTargetKind::New => "new",
            };
            format!("{kind} {} | {}", t.path, t.prefix)
        }
    }
}

#[test]
fn resolve_link_part() {
    let nfd = "FIRMA/z\u{307}o\u{301}\u{142}w"; // żółw decomposed
    // (row, files, target, part, from, expected). The C++'s row "negative part" (-1) has no
    // counterpart: parts are `usize`.
    let rows: &[(&str, &[&str], &str, usize, &str, &str)] = &[
        (
            "page at the root",
            &["Firma.md", "Firma/Adam cośtam.md"],
            "Firma/Adam cośtam",
            1,
            "",
            "page Firma.md | Firma",
        ),
        (
            "folder only",
            &["Firma/Adam cośtam.md"],
            "Firma/Adam cośtam",
            1,
            "",
            "folder Firma | Firma",
        ),
        (
            "nothing",
            &["Inne.md"],
            "Firma/Adam cośtam",
            1,
            "",
            "new  | Firma",
        ),
        (
            "page beside the deeper folder",
            &["Klienci/Firma.md", "Klienci/Firma/Adam.md", "Firma.md"],
            "Firma/Adam",
            1,
            "",
            "page Klienci/Firma.md | Firma",
        ),
        (
            "deeper folder without its page",
            &["Klienci/Firma/Adam.md"],
            "Firma/Adam",
            1,
            "",
            "folder Klienci/Firma | Firma",
        ),
        (
            "title elsewhere beats the folder",
            &["Archiwum/Firma.md", "Klienci/Firma/Adam.md"],
            "Firma/Adam",
            1,
            "",
            "page Archiwum/Firma.md | Firma",
        ),
        (
            "alias",
            &["Spółki/ACME.md|Firma", "Firma/Adam.md"],
            "Firma/Adam",
            1,
            "",
            "page Spółki/ACME.md | Firma",
        ),
        (
            "alias with a slash",
            &["Ludzie/Adam.md|Firma/Adam"],
            "Firma/Adam",
            1,
            "",
            "new  | Firma",
        ),
        (
            "case and NFD",
            &["firma/Żółw.md"],
            nfd,
            1,
            "",
            "folder firma | FIRMA",
        ),
        (
            "second part",
            &["A/B.md", "A/B/C.md"],
            "A/B/C",
            2,
            "",
            "page A/B.md | A/B",
        ),
        (
            "first of three",
            &["A/B/C.md"],
            "A/B/C",
            1,
            "",
            "folder A | A",
        ),
        (
            "second of three, folder",
            &["A/B/C.md"],
            "A/B/C",
            2,
            "",
            "folder A/B | A/B",
        ),
        (
            "relative to the note",
            &["Klienci/Notatka.md", "Klienci/Firma/Adam.md"],
            "Firma/Adam",
            1,
            "Klienci/Notatka.md",
            "folder Klienci/Firma | Firma",
        ),
        (
            "relative, unresolved link",
            &["Klienci/Notatka.md", "Klienci/Firma/Stara.md"],
            "Firma/Nowa",
            1,
            "Klienci/Notatka.md",
            "folder Klienci/Firma | Firma",
        ),
        (
            "root folder first",
            &["Firma/X.md", "Klienci/Firma/Y.md", "Klienci/N.md"],
            "Firma/Nowa",
            1,
            "Klienci/N.md",
            "folder Firma | Firma",
        ),
        (
            "attachments-only folder",
            &["Zdjęcia/kot.png"],
            "Zdjęcia/Nowa",
            1,
            "",
            "new  | Zdjęcia",
        ),
        (
            "part named like an attachment",
            &["plan.pdf", "Inne.md"],
            "plan.pdf/x",
            1,
            "",
            "new  | plan.pdf",
        ),
        (
            "written .md",
            &["Firma.md", "Firma/Adam.md"],
            "Firma/Adam.md",
            1,
            "",
            "page Firma.md | Firma",
        ),
        (
            ".markdown note",
            &["Firma.markdown", "Firma/Adam.md"],
            "Firma/Adam",
            1,
            "",
            "page Firma.markdown | Firma",
        ),
        (
            "journals folder",
            &["journals/2026-10-14.md"],
            "journals/2026-10-15",
            1,
            "",
            "folder journals | journals",
        ),
        (
            "Polish deep path",
            &["Projekty/Zażółć gęślą/Notatki.md"],
            "Projekty/Zażółć gęślą/Notatki",
            2,
            "",
            "folder Projekty/Zażółć gęślą | Projekty/Zażółć gęślą",
        ),
        (
            "spaces as written",
            &["Firma/Adam.md"],
            "Firma / Adam",
            1,
            "",
            "folder Firma | Firma",
        ),
        ("not split", &["Firma.md"], "Firma", 1, "", "none"),
        ("part out of range", &["A/B.md"], "A/B", 2, "", "none"),
        ("part 0", &["A/B.md"], "A/B", 0, "", "none"),
        (
            "trailing slash",
            &["Firma/Adam.md"],
            "Firma/Adam/",
            1,
            "",
            "none",
        ),
        (
            "attachment target",
            &["assets/plan.png"],
            "assets/plan.png",
            1,
            "",
            "none",
        ),
        ("empty index", &[], "Firma/Adam", 1, "", "new  | Firma"),
    ];
    for &(row, files, target, part, from, expected) in rows {
        let index = index_of(files);
        assert_eq!(
            describe(index.resolve_link_part(target, part, from)),
            expected,
            "{row}"
        );
    }
}

fn folder(index: &VaultIndex, path: &str) -> String {
    index.note_folder(path).unwrap_or_default()
}

#[test]
fn note_folders() {
    let mut index = VaultIndex::default();
    assert!(index.note_folder("Firma").is_none());
    index.update("Firma/Adam.md", "- a");
    assert_eq!(folder(&index, "Firma"), "Firma");
    assert_eq!(folder(&index, "firma/"), "Firma");
    assert_eq!(folder(&index, "/FIRMA"), "Firma");
    assert!(index.note_folder("").is_none());
    assert!(index.note_folder("/").is_none());
    assert!(index.note_folder("Firma/Adam").is_none());
    index.update("Firma/Ewa.md", "- b");
    index.remove("Firma/Adam.md");
    assert!(index.note_folder("Firma").is_some());
    index.remove("Firma/Ewa.md");
    assert!(index.note_folder("Firma").is_none());
    index.update("A/B/C.md", "- c");
    assert_eq!(folder(&index, "A"), "A");
    assert_eq!(folder(&index, "a/b"), "A/B");
    index.update("Zwierzęta/Żółw.md", "- d");
    assert_eq!(folder(&index, "zwierzęta"), "Zwierzęta");
    index.update("Zdjęcia/kot.png", "");
    assert!(index.note_folder("Zdjęcia").is_none());
    index.update("Stare/Notatka.md", "- e");
    index.rename("Stare/Notatka.md", "Nowe/Notatka.md", "- e");
    assert!(index.note_folder("Stare").is_none());
    assert_eq!(folder(&index, "Nowe"), "Nowe");
    index.update("Nowe/Notatka.md", "- zmienione");
    assert!(index.note_folder("Nowe").is_some());
    index.remove("Nowe/Notatka.md");
    assert!(index.note_folder("Nowe").is_none());
    index.clear();
    assert!(index.note_folder("A").is_none());
}

#[test]
fn folder_spelling_follows_the_notes() {
    let mut index = VaultIndex::default();
    index.update("projekty/a.md", "- a");
    index.update("projekty/b.md", "- b");
    index.update("projekty/żółw/c.md", "- c");
    assert_eq!(folder(&index, "Projekty"), "projekty");
    index.rename("projekty/a.md", "Projekty/a.md", "- a");
    assert_eq!(folder(&index, "Projekty"), "projekty");
    index.rename("projekty/b.md", "Projekty/b.md", "- b");
    assert_eq!(folder(&index, "Projekty"), "projekty");
    index.rename("projekty/żółw/c.md", "Projekty/Żółw/c.md", "- c");
    assert_eq!(folder(&index, "projekty"), "Projekty");
    assert_eq!(folder(&index, "PROJEKTY/ŻÓŁW"), "Projekty/Żółw");
    assert_eq!(
        describe(index.resolve_link_part("Projekty/Nowy pomysł", 1, "")),
        "folder Projekty | Projekty"
    );
    index.update("Projekty/a.md", "- zmienione");
    assert_eq!(folder(&index, "projekty"), "Projekty");

    let mut two = VaultIndex::default();
    two.update("Firma/a.md", "- a");
    two.update("firma/b.md", "- b");
    two.update("FIRMA/c.md", "- c");
    two.update("FIRMA/d.md", "- d");
    assert_eq!(folder(&two, "firma"), "Firma");
    two.update("Firma/a.md", "- zmienione");
    assert_eq!(folder(&two, "firma"), "Firma");
    two.remove("Firma/a.md");
    assert_eq!(folder(&two, "firma"), "FIRMA");
    two.remove("FIRMA/c.md");
    two.remove("FIRMA/d.md");
    assert_eq!(folder(&two, "Firma"), "firma");
    two.remove("firma/b.md");
    assert!(two.note_folder("Firma").is_none());
    two.update("Firma/e.md", "- e");
    two.update("firma/f.md", "- f");
    two.remove("firma/f.md");
    two.remove("Firma/e.md");
    assert!(two.note_folder("firma").is_none());
    two.update("Firma/g.md", "- g");
    two.remove("firma/brak.md");
    assert_eq!(folder(&two, "firma"), "Firma");
}

#[test]
fn parts_follow_the_index() {
    let mut index = VaultIndex::default();
    index.update("Inne.md", "- x");
    assert_eq!(
        describe(index.resolve_link_part("Firma/Adam", 1, "")),
        "new  | Firma"
    );
    index.update("Firma/Ewa.md", "- y");
    assert_eq!(
        describe(index.resolve_link_part("Firma/Adam", 1, "")),
        "folder Firma | Firma"
    );
    index.update("Firma.md", "- z");
    assert_eq!(
        describe(index.resolve_link_part("Firma/Adam", 1, "")),
        "page Firma.md | Firma"
    );
    index.remove("Firma.md");
    index.remove("Firma/Ewa.md");
    assert_eq!(
        describe(index.resolve_link_part("Firma/Adam", 1, "")),
        "new  | Firma"
    );
}

// foldersSurviveTheCache: needs the index cache (fork C). Enable by removing the `cfg`.
#[test]
fn folders_survive_the_cache() {
    use brulion_index::indexcache::*;
    let files = [
        "Klienci/Firma/Adam.md",
        "Projekty/Zażółć gęślą/Notatki.md",
        "Inne.md",
        "Zdjęcia/kot.png",
    ];
    let fresh = index_of(&files);
    let notes: Vec<SnapshotNote> = fresh
        .paths()
        .iter()
        .map(|p| {
            let e = fresh.shared_entry(p).unwrap();
            SnapshotNote {
                path: p.to_string(),
                content: Some(e.content.clone()),
                note: Some(e.note.clone()),
                stat: Some(FileStat {
                    size: 1000 + p.encode_utf16().count() as i64,
                    mtime_ms: 1_700_000_000_000,
                }),
                content_key: e.content_key,
            }
        })
        .collect();
    let identity = Identity::current(
        &VaultConfig::default(),
        "vault-żółw",
        brulion_index::search::FORMAT_VERSION,
        "6.12.0",
        "0.36.8",
    );
    let data = SnapshotData {
        identity: identity.clone(),
        notes,
        search: None,
        search_complete: false,
    };
    let reader = Reader::open(encode(std::sync::Arc::new(data)), &identity).expect("opens");
    let mut restored = VaultIndex::default();
    let mut decoded = 0;
    for path in fresh.paths().iter() {
        let content = fresh.content(path).unwrap();
        let record = reader.find(path).expect("record");
        let note = reader
            .decode_note(record, path, &content, &VaultConfig::default())
            .expect("decodes");
        restored.update_prepared(
            VaultIndex::prepare_parsed(path, &content, note, &VaultConfig::default()),
            None,
        );
        decoded += 1;
    }
    assert_eq!(decoded, 3);
    restored.update("Zdjęcia/kot.png", "");
    for f in [
        "Klienci",
        "Klienci/Firma",
        "projekty/zażółć gęślą",
        "Zdjęcia",
    ] {
        assert_eq!(restored.note_folder(f), fresh.note_folder(f));
    }
    assert_eq!(
        describe(restored.resolve_link_part("Firma/Adam", 1, "")),
        "folder Klienci/Firma | Firma"
    );
    assert_eq!(
        describe(restored.resolve_link_part("Projekty/Zażółć gęślą/Nowa", 2, "")),
        describe(fresh.resolve_link_part("Projekty/Zażółć gęślą/Nowa", 2, ""))
    );
}
