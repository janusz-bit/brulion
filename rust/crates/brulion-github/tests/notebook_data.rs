//! RepoSync and the notebook's own files of its settings folder: the personal dictionary
//! (`.brulion/dictionary.txt`) and the comments of a shared notebook (`.brulion/comments/*.md`)
//! travel with the notes — committed, pulled, merged when two devices change them at once (the
//! dictionary as a set of words, never line by line) — while everything else under `.brulion`,
//! and every name that only looks like one of them, stays where it is.

#![allow(clippy::type_complexity)]

mod common;

use brulion_github::*;
use common::{FakeGitHub, Notebook, REPO, ROOT};

const DICTIONARY: &str = ".brulion/dictionary.txt";
const FIRST: &str = ".brulion/comments/20261129-101200-ania-k3f9.md";
const SECOND: &str = ".brulion/comments/20261130-080000-ola-zz11.md";
const THIRD: &str = ".brulion/comments/20261201-090000-ewa-q1w2.md";
const CONFIG: &str = ".brulion/config.json";

type Change<'a> = (&'a str, Option<&'a [u8]>);

fn put<'a>(path: &'a str, bytes: &'a [u8]) -> Change<'a> {
    (path, Some(bytes))
}

fn list(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn repo_with_a_note(github: &FakeGitHub) {
    github.create_repo(
        "jan",
        "notatki",
        &[("Notatki/Żółw.md", "- zażółć gęślą jaźń\n".as_bytes())],
    );
}

fn in_repo(github: &FakeGitHub, path: &str) -> Option<Vec<u8>> {
    github.file(REPO, "main", &format!("Notatki/{path}"))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn assert_ok(report: &PullReport) {
    assert!(
        !report.failed(),
        "{} {} {:?}",
        report.error.message,
        report.refused,
        report.errors
    );
    assert!(report.errors.is_empty(), "{:?}", report.errors);
}

fn assert_committed(report: &CommitReport) {
    assert!(
        !report.failed(),
        "{} {}",
        report.refused,
        report.error.message
    );
}

#[test]
fn the_dictionary_and_comments_are_committed_and_pulled() {
    let github = FakeGitHub::new();
    repo_with_a_note(&github);
    let here = Notebook::new(&github, "Notatki");
    assert_ok(&here.pull());

    let words = "gęślą\njaźń\nzażółć\nŹdźbło\n".as_bytes();
    let comment = "---\nnote: Żółw.md\nauthor: Ania\n---\nZażółć gęślą jaźń — ąćęłńóśźż?\r\n";
    here.write(DICTIONARY, words);
    here.write(FIRST, comment.as_bytes());
    // This device's own state in the settings folder is nobody else's.
    here.fs
        .write_file(&format!("{ROOT}/.brulion/cache.json"), b"{}", None);
    here.vault.borrow_mut().rescan();
    assert_eq!(
        here.changes(),
        list(&[&format!("added {FIRST}"), &format!("added {DICTIONARY}")])
    );

    assert_committed(&here.commit("Słownik i komentarz", &[]));
    assert_eq!(in_repo(&github, DICTIONARY).as_deref(), Some(words));
    assert_eq!(in_repo(&github, FIRST).as_deref(), Some(comment.as_bytes()));
    assert_eq!(in_repo(&github, ".brulion/cache.json"), None);
    assert!(here.changes().is_empty());

    // Another device gets both, byte for byte.
    let there = Notebook::new(&github, "Notatki");
    let report = there.pull();
    assert_ok(&report);
    assert_eq!(report.downloaded, 3);
    assert_eq!(there.read(DICTIONARY), words);
    assert_eq!(there.read(FIRST), comment.as_bytes());
    assert!(there.changes().is_empty());

    // A comment removed there goes to the trash here; a word removed there is gone here.
    there.remove(FIRST);
    there.write(DICTIONARY, "gęślą\njaźń\nŹdźbło\n".as_bytes());
    assert_eq!(
        there.changes(),
        list(&[
            &format!("deleted {FIRST}"),
            &format!("modified {DICTIONARY}")
        ])
    );
    assert_committed(&there.commit("Porządki", &[]));
    assert_eq!(in_repo(&github, FIRST), None);
    let report = here.pull();
    assert_ok(&report);
    assert_eq!((report.downloaded, report.deleted_local), (1, 1));
    assert!(!here.has(FIRST));
    assert_eq!(text(&here.read(DICTIONARY)), "gęślą\njaźń\nŹdźbło\n");
    assert!(here.changes().is_empty());
}

#[test]
fn what_another_program_put_into_the_settings_folder_is_seen() {
    // The vault does not watch its settings folder: a comment a sync tool or `brulion-cli` wrote
    // there, and a dictionary changed by another program, are committed all the same.
    let github = FakeGitHub::new();
    repo_with_a_note(&github);
    let nb = Notebook::new(&github, "Notatki");
    assert_ok(&nb.pull());
    nb.write(DICTIONARY, "gęślą\n".as_bytes());
    assert_committed(&nb.commit("Słownik", &[]));

    nb.fs.advance_ns(5_000_000_000);
    nb.fs.write_file(
        &format!("{ROOT}/{DICTIONARY}"),
        "gęślą\nzażółć\n".as_bytes(),
        None,
    );
    nb.fs
        .write_file(&format!("{ROOT}/{FIRST}"), "Źdźbło?\n".as_bytes(), None);
    // (A link in the comments folder is no comment of the notebook.)
    nb.fs.write_file("/elsewhere.md", b"poza notatnikiem", None);
    nb.fs.symlink("/elsewhere.md", &format!("{ROOT}/{SECOND}"));
    assert_eq!(
        nb.changes(),
        list(&[&format!("added {FIRST}"), &format!("modified {DICTIONARY}")])
    );
    assert_committed(&nb.commit("Z innego programu", &[]));
    assert_eq!(
        in_repo(&github, DICTIONARY).map(|b| text(&b)).as_deref(),
        Some("gęślą\nzażółć\n")
    );
    assert_eq!(
        in_repo(&github, FIRST).map(|b| text(&b)).as_deref(),
        Some("Źdźbło?\n")
    );
    assert_eq!(in_repo(&github, SECOND), None);
    assert!(nb.changes().is_empty());
}

#[test]
fn a_dictionary_changed_on_two_devices_is_merged_as_a_set_of_words() {
    let github = FakeGitHub::new();
    repo_with_a_note(&github);
    let here = Notebook::new(&github, "Notatki");
    assert_ok(&here.pull());
    here.write(DICTIONARY, "gęślą\nzażółć\n".as_bytes());
    assert_committed(&here.commit("Słownik", &[]));
    let there = Notebook::new(&github, "Notatki");
    assert_ok(&there.pull());

    // Both devices add words at the very same place — line by line that is a conflict — and one
    // takes a word out. (The other device's file was written by hand: unsorted, a word twice,
    // spaces around one, an empty line.)
    here.write(DICTIONARY, "gęślą\njaźń\n".as_bytes());
    assert_committed(&here.commit("jaźń zamiast zażółć", &[]));
    there.write(
        DICTIONARY,
        "gęślą\nŹdźbło\n\n  ćma  \nzażółć\nćma\n".as_bytes(),
    );

    let report = there.pull();
    assert_ok(&report);
    assert_eq!(report.merged, 1);
    assert!(report.conflicts.is_empty(), "{:?}", report.conflicts);
    assert!(
        report.conflict_copies.is_empty(),
        "{:?}",
        report.conflict_copies
    );
    // The union of what both added, without what one removed, sorted, one word a line.
    let merged = "gęślą\njaźń\nćma\nŹdźbło\n";
    assert_eq!(text(&there.read(DICTIONARY)), merged);
    assert_eq!(there.changes(), list(&[&format!("modified {DICTIONARY}")]));
    assert_committed(&there.commit("Scalony słownik", &[]));
    assert_eq!(
        in_repo(&github, DICTIONARY).map(|b| text(&b)).as_deref(),
        Some(merged)
    );

    let report = here.pull();
    assert_ok(&report);
    assert_eq!(report.downloaded, 1);
    assert_eq!(text(&here.read(DICTIONARY)), merged);
    assert!(here.changes().is_empty());
    assert!(there.changes().is_empty());
    // No copy of the dictionary was left anywhere in the settings folder.
    for nb in [&here, &there] {
        let mut names = nb.fs.files_below(&format!("{ROOT}/.brulion"));
        names.retain(|name| name.contains("conflict"));
        assert!(names.is_empty(), "{names:?}");
    }
}

#[test]
fn dictionaries_that_never_met_become_their_union() {
    // A notebook linked to a repository that has a dictionary already: no version both had.
    let github = FakeGitHub::new();
    github.create_repo(
        "jan",
        "notatki",
        &[
            ("Notatki/Żółw.md", "- zażółć\n".as_bytes()),
            (
                "Notatki/.brulion/dictionary.txt",
                "zażółć\nżółw\n".as_bytes(),
            ),
        ],
    );
    let nb = Notebook::new(&github, "Notatki");
    nb.write(DICTIONARY, "gęślą\nzażółć\n".as_bytes());

    let report = nb.pull();
    assert_ok(&report);
    assert_eq!(report.merged, 1);
    assert!(report.conflicts.is_empty(), "{:?}", report.conflicts);
    assert!(report.conflict_copies.is_empty());
    assert_eq!(text(&nb.read(DICTIONARY)), "gęślą\nzażółć\nżółw\n");
    assert_committed(&nb.commit("Słownik", &[]));
    assert_eq!(
        in_repo(&github, DICTIONARY).map(|b| text(&b)).as_deref(),
        Some("gęślą\nzażółć\nżółw\n")
    );
    assert!(nb.changes().is_empty());
}

#[test]
fn a_dictionary_that_is_no_text_is_still_merged_never_copied() {
    // Bytes that are no UTF-8 (a file damaged or written by another program) on one side: the
    // words that can be read are kept, and no conflict copy is asked for where none can be made.
    let github = FakeGitHub::new();
    repo_with_a_note(&github);
    let nb = Notebook::new(&github, "Notatki");
    assert_ok(&nb.pull());
    nb.write(DICTIONARY, "gęślą\n".as_bytes());
    assert_committed(&nb.commit("Słownik", &[]));

    github.push(
        REPO,
        "main",
        &[put(
            "Notatki/.brulion/dictionary.txt",
            b"g\xc4\x99\xc5\x9bl\xc4\x85\n\xff\xfe\nzdalne\n",
        )],
    );
    nb.write(DICTIONARY, "gęślą\nlokalne\n".as_bytes());
    let report = nb.pull();
    assert_ok(&report);
    assert_eq!(report.merged, 1);
    assert!(report.conflicts.is_empty(), "{:?}", report.conflicts);
    let merged = text(&nb.read(DICTIONARY));
    for word in ["gęślą", "lokalne", "zdalne"] {
        assert!(merged.lines().any(|line| line == word), "{word}: {merged}");
    }
}

#[test]
fn comments_from_two_devices_meet() {
    let github = FakeGitHub::new();
    repo_with_a_note(&github);
    let here = Notebook::new(&github, "Notatki");
    assert_ok(&here.pull());
    let first = "---\nnote: Żółw.md\nauthor: Ania\nresolved: false\n---\nZażółć gęślą jaźń?\n";
    here.write(FIRST, first.as_bytes());
    assert_committed(&here.commit("Komentarz", &[]));
    let there = Notebook::new(&github, "Notatki");
    assert_ok(&there.pull());
    assert_eq!(there.read(FIRST), first.as_bytes());

    // At once: each device writes a comment of its own, and both change the first one — one
    // resolves it, the other edits its text.
    let second = "---\nnote: Żółw.md\nauthor: Ola\n---\nTak — ąćęłńóśźż.\n";
    let third = "---\nnote: Żółw.md\nauthor: Ewa\n---\nŹdźbło!\n";
    here.write(SECOND, second.as_bytes());
    here.write(
        FIRST,
        first
            .replace("resolved: false", "resolved: true")
            .as_bytes(),
    );
    there.write(THIRD, third.as_bytes());
    there.write(FIRST, first.replace("jaźń?", "jaźń, prawda?").as_bytes());
    assert_committed(&here.commit("Odpowiedź i rozwiązanie", &[]));

    let report = there.pull();
    assert_ok(&report);
    assert_eq!((report.downloaded, report.merged), (1, 1));
    assert!(report.conflicts.is_empty(), "{:?}", report.conflicts);
    let both =
        "---\nnote: Żółw.md\nauthor: Ania\nresolved: true\n---\nZażółć gęślą jaźń, prawda?\n";
    assert_eq!(text(&there.read(FIRST)), both);
    assert_eq!(there.read(SECOND), second.as_bytes());
    assert_eq!(
        there.changes(),
        list(&[&format!("modified {FIRST}"), &format!("added {THIRD}")])
    );
    assert_committed(&there.commit("Mój komentarz", &[]));

    let report = here.pull();
    assert_ok(&report);
    assert_eq!(report.downloaded, 2);
    for nb in [&here, &there] {
        assert_eq!(text(&nb.read(FIRST)), both);
        assert_eq!(nb.read(SECOND), second.as_bytes());
        assert_eq!(nb.read(THIRD), third.as_bytes());
        assert!(nb.changes().is_empty());
    }
    for path in [FIRST, SECOND, THIRD] {
        assert!(in_repo(&github, path).is_some(), "{path}");
    }
}

#[test]
fn a_comment_changed_at_the_same_place_keeps_both_versions_until_merged() {
    let github = FakeGitHub::new();
    repo_with_a_note(&github);
    let nb = Notebook::new(&github, "Notatki");
    assert_ok(&nb.pull());
    nb.write(FIRST, "Spotkanie o 9\n".as_bytes());
    assert_committed(&nb.commit("Komentarz", &[]));
    github.push(
        REPO,
        "main",
        &[put(
            "Notatki/.brulion/comments/20261129-101200-ania-k3f9.md",
            b"Spotkanie o 10\n",
        )],
    );
    nb.write(FIRST, b"Spotkanie o 11\n");

    let report = nb.pull();
    assert_ok(&report);
    assert_eq!(report.conflicts, list(&[FIRST]));
    assert_eq!(report.conflict_copies.len(), 1);
    let copy = report.conflict_copies[0].clone();
    assert!(
        copy.starts_with(".brulion/comments/20261129-101200-ania-k3f9.conflict-GitHub-"),
        "{copy}"
    );
    assert_eq!(nb.read(&copy), b"Spotkanie o 10\n");
    assert_eq!(nb.read(FIRST), b"Spotkanie o 11\n");
    // The copy stays on this device, a second pull makes no second one, and a commit waits for
    // the merge as it does for a note.
    assert_eq!(nb.changes(), list(&[&format!("modified {FIRST}")]));
    assert!(nb.pull().conflict_copies.is_empty());
    let refused = nb.commit("Za wcześnie", &[]);
    assert_eq!(refused.refused, "conflicts");
    assert_eq!(refused.conflicts_pending, list(&[FIRST]));
    assert_eq!(
        in_repo(&github, FIRST).as_deref(),
        Some(b"Spotkanie o 10\n".as_slice())
    );
}

#[test]
fn settings_that_never_met_keep_githubs_in_one_copy_that_stays_here_until_resolved() {
    let theirs = "{\n    \"journalsFolder\": \"Dziennik — zażółć gęślą jaźń\"\n}\n";
    let ours = "{\n    \"journalsFolder\": \"Łódź — ąćęłńóśźż\"\n}\n";
    let github = FakeGitHub::new();
    github.create_repo(
        "jan",
        "notatki",
        &[
            ("Notatki/Żółw.md", "- zażółć gęślą jaźń\n".as_bytes()),
            ("Notatki/.brulion/config.json", theirs.as_bytes()),
        ],
    );
    let nb = Notebook::new(&github, "Notatki");
    nb.write(CONFIG, ours.as_bytes());

    // No version both had: GitHub's settings wait beside this device's in a conflict copy.
    let report = nb.pull();
    assert_ok(&report);
    assert_eq!(report.conflicts, list(&[CONFIG]));
    assert_eq!(report.conflict_copies.len(), 1);
    let copy = report.conflict_copies[0].clone();
    assert!(
        copy.starts_with(".brulion/config.conflict-GitHub-") && copy.ends_with(".json"),
        "{copy}"
    );
    assert_eq!(nb.read(&copy), theirs.as_bytes());
    assert_eq!(nb.read(CONFIG), ours.as_bytes());
    assert_eq!(
        nb.vault.borrow().config().journals_folder,
        "Łódź — ąćęłńóśźż"
    );
    let copies = || -> Vec<String> {
        nb.vault
            .borrow_mut()
            .settings_conflict_files()
            .into_iter()
            .map(|f| f.path)
            .collect()
    };
    assert_eq!(copies(), list(&[&copy]));

    // Pulled again from scratch (the bookkeeping forgotten), GitHub's same version finds its copy:
    // never a second one.
    nb.sync.reset_state();
    nb.advance(60);
    let again = nb.pull();
    assert_ok(&again);
    assert_eq!(again.conflicts, list(&[CONFIG]));
    assert!(
        again.conflict_copies.is_empty(),
        "{:?}",
        again.conflict_copies
    );
    assert_eq!(copies(), list(&[&copy]));

    // The copy is never a change to commit, and a commit waits for the decision.
    assert_eq!(nb.changes(), list(&[&format!("modified {CONFIG}")]));
    let refused = nb.commit("Za wcześnie", &[]);
    assert_eq!(refused.refused, "conflicts");
    assert_eq!(refused.conflicts_pending, list(&[CONFIG]));
    assert_eq!(in_repo(&github, CONFIG).as_deref(), Some(theirs.as_bytes()));

    // Resolved (the copy in the trash): this device's settings go to GitHub, the copy never does.
    nb.remove(&copy);
    assert!(copies().is_empty());
    assert_committed(&nb.commit("Ustawienia", &[]));
    assert_eq!(in_repo(&github, CONFIG).as_deref(), Some(ours.as_bytes()));
    assert!(
        github
            .files(REPO, "main")
            .keys()
            .all(|path| !path.contains(".conflict-")),
        "{:?}",
        github.files(REPO, "main").keys().collect::<Vec<_>>()
    );
}

#[test]
fn nothing_else_of_a_settings_folder_is_taken_from_a_repository() {
    // A repository anyone may push to: names that only look like the notebook's own files of
    // its settings folder, and names that lead out of it, are the repository's — never written.
    let hostile: &[(&str, &[u8])] = &[
        ("Notatki/Żółw.md", "- zażółć\n".as_bytes()),
        ("Notatki/.brulion/dictionary.txt", "dobre\n".as_bytes()),
        (
            "Notatki/.brulion/comments/20261129-101200-ania-k3f9.md",
            b"dobry\n",
        ),
        ("Notatki/.brulion/state.json", b"owned"),
        ("Notatki/.brulion/sync/state.json", b"owned"),
        ("Notatki/.brulion/chats/watek.json", b"owned"),
        ("Notatki/.brulion/dictionary.txt.bak", b"owned"),
        ("Notatki/.brulion/DICTIONARY.TXT", b"owned"),
        ("Notatki/.brulion/comments/run.sh", b"owned"),
        ("Notatki/.brulion/comments/.ukryty.md", b"owned"),
        ("Notatki/.brulion/comments/x/a.md", b"owned"),
        ("Notatki/.brulion/comments/a.MD", b"owned"),
        ("Notatki/.brulion/Comments/b.md", b"owned"),
        ("Notatki/.Brulion/dictionary.txt", b"owned"),
        ("Notatki/.BRULION/comments/c.md", b"owned"),
        ("Notatki/BRULIO~1/dictionary.txt", b"owned"),
        ("Notatki/Dziennik/.brulion/dictionary.txt", b"owned"),
        ("Notatki/.brulion/comments/../../../poza.md", b"owned"),
        ("Notatki/.brulion/comments/..\\..\\poza.md", b"owned"),
        ("Notatki/.brulion/comments\\d.md", b"owned"),
    ];
    let github = FakeGitHub::new();
    github.create_repo("jan", "notatki", hostile);
    let nb = Notebook::new(&github, "Notatki");
    let report = nb.pull();
    assert_ok(&report);
    assert_eq!(report.downloaded, 3, "{:?}", report.written);
    assert_eq!(
        nb.fs.files_below("/"),
        list(&[
            "notes/.brulion/comments/20261129-101200-ania-k3f9.md",
            "notes/.brulion/dictionary.txt",
            "notes/Żółw.md",
        ])
    );
    // … and the notebook, which has none of the others, does not call them removed.
    assert!(nb.changes().is_empty());
    assert_committed(&nb.commit("Nic", &[]));
    assert_eq!(github.files(REPO, "main").len(), hostile.len());
}

#[test]
fn a_folder_named_like_the_dictionary_is_not_the_dictionary() {
    let github = FakeGitHub::new();
    github.create_repo(
        "jan",
        "notatki",
        &[
            ("Notatki/Żółw.md", "- zażółć\n".as_bytes()),
            ("Notatki/.brulion/dictionary.txt/x.md", b"owned"),
            ("Notatki/.brulion/comments/k.md/x.md", b"owned"),
        ],
    );
    let nb = Notebook::new(&github, "Notatki");
    let report = nb.pull();
    assert_ok(&report);
    assert_eq!(report.downloaded, 1);
    assert_eq!(nb.fs.files_below("/"), list(&["notes/Żółw.md"]));
    assert!(nb.changes().is_empty());
}
