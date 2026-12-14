//! `tst_backup_restore`: a restore — the pure plan (what changes, comes back and goes to the
//! trash), the check of a backup against a real notebook, and applying the plan through the
//! Vault: bytes exact, identical files untouched, History and the trash make it reversible.

#[macro_use]
mod common;

use std::collections::HashMap;

use brulion_backup::{
    ArchiveEntry, ArchiveProblem, NotebookFile, PlannedWrite, RestoreApplier, RestoreCheckOptions,
    WriteOptions, collect_sources, notebook_files, notebook_folders, plan_restore,
};
use brulion_vault::types::ChangeSource;
use brulion_vault::{Vault, VaultEvent};
use common::{
    TempDir, apply_to, check_against, open_vault, raw_zip, read_file, run_checker, run_writer,
    with_manifest, write_file,
};

const BACKUP_NAME: &str = "Brulion-N-2026-11-02-143005.zip";
const MAX: i64 = brulion_backup::MAX_RESTORED_ENTRY_BYTES;

fn file_entry(path: &str, size: i64, crc: u32) -> ArchiveEntry {
    ArchiveEntry {
        path: path.to_owned(),
        index: 0,
        size,
        compressed_size: size,
        crc32: crc,
        ..ArchiveEntry::default()
    }
}

fn folder_entry(path: &str) -> ArchiveEntry {
    ArchiveEntry {
        path: path.to_owned(),
        folder: true,
        ..ArchiveEntry::default()
    }
}

fn file(path: &str, size: i64) -> NotebookFile {
    NotebookFile {
        path: path.to_owned(),
        absolute_path: format!("/x/{path}"),
        size,
    }
}

fn targets(writes: &[PlannedWrite]) -> Vec<&str> {
    writes.iter().map(|w| w.target.as_str()).collect()
}

/// A backup of what `vault` holds now, at `name` in `folder`.
fn backup_of(vault: &mut Vault, folder: &str, name: &str) -> String {
    let options = WriteOptions {
        target_path: format!("{folder}/{name}"),
        create_folder: true,
        ..WriteOptions::default()
    };
    let result = run_writer(true, collect_sources(vault), options);
    assert!(result.ok(), "{}", result.detail);
    result.path
}

fn leftovers(root: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut todo = vec![std::path::PathBuf::from(root)];
    while let Some(dir) = todo.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                todo.push(path);
            } else if entry
                .file_name()
                .to_string_lossy()
                .starts_with(".brulion-tmp-")
            {
                out.push(path.to_string_lossy().into_owned());
            }
        }
    }
    out
}

#[test]
fn plan() {
    struct Row {
        name: &'static str,
        entries: Vec<ArchiveEntry>,
        current: Vec<NotebookFile>,
        change: Vec<&'static str>,
        recreate: Vec<&'static str>,
        trash: Vec<&'static str>,
        identical: i32,
        case_insensitive: bool,
    }
    let row = |name, entries, current, change, recreate, trash, identical, case_insensitive| Row {
        name,
        entries,
        current,
        change,
        recreate,
        trash,
        identical,
        case_insensitive,
    };
    let rows = vec![
        row(
            "identical bytes are skipped",
            vec![file_entry("a.md", 3, 11)],
            vec![file("a.md", 3)],
            vec![],
            vec![],
            vec![],
            1,
            false,
        ),
        row(
            "another size changes",
            vec![file_entry("a.md", 3, 11)],
            vec![file("a.md", 4)],
            vec!["a.md"],
            vec![],
            vec![],
            0,
            false,
        ),
        row(
            "the same size, another checksum changes",
            vec![file_entry("a.md", 3, 99)],
            vec![file("a.md", 3)],
            vec!["a.md"],
            vec![],
            vec![],
            0,
            false,
        ),
        row(
            "gone comes back, extra goes",
            vec![file_entry("Żółw.md", 3, 11)],
            vec![file("nowa.md", 3)],
            vec![],
            vec!["Żółw.md"],
            vec!["nowa.md"],
            0,
            false,
        ),
        row(
            "settings are never trashed",
            vec![file_entry("a.md", 3, 11)],
            vec![file("a.md", 3), file(".brulion/config.json", 2)],
            vec![],
            vec![],
            vec![],
            1,
            false,
        ),
        row(
            "the dictionary and comments are never trashed",
            vec![file_entry("a.md", 3, 11)],
            vec![
                file("a.md", 3),
                file(".brulion/dictionary.txt", 14),
                file(".brulion/comments/20261129-101200-ania-k3f9.md", 40),
            ],
            vec![],
            vec![],
            vec![],
            1,
            false,
        ),
        row(
            "the dictionary and comments are restored when the backup has them",
            vec![
                file_entry(".brulion/dictionary.txt", 14, 99),
                file_entry(".brulion/comments/20261129-101200-ania-k3f9.md", 40, 98),
                file_entry(".brulion/comments/20261130-080000-ola-zz11.md", 30, 97),
            ],
            vec![
                file(".brulion/dictionary.txt", 9),
                file(".brulion/comments/20261129-101200-ania-k3f9.md", 41),
                file(".brulion/comments/20261201-090000-ewa-q1w2.md", 5),
            ],
            vec![
                ".brulion/dictionary.txt",
                ".brulion/comments/20261129-101200-ania-k3f9.md",
            ],
            vec![".brulion/comments/20261130-080000-ola-zz11.md"],
            vec![],
            0,
            false,
        ),
        row(
            "settings are restored when the backup has them",
            vec![file_entry(".brulion/config.json", 3, 99)],
            vec![file(".brulion/config.json", 2)],
            vec![".brulion/config.json"],
            vec![],
            vec![],
            0,
            false,
        ),
        row(
            "letter case: the notebook's spelling, not a second file",
            vec![file_entry("Dom.md", 3, 99)],
            vec![file("dom.md", 3)],
            vec!["dom.md"],
            vec![],
            vec![],
            0,
            true,
        ),
        row(
            "twins on case-sensitive storage stay apart",
            vec![file_entry("Dom.md", 3, 11)],
            vec![file("Dom.md", 3), file("dom.md", 3)],
            vec![],
            vec![],
            vec!["dom.md"],
            1,
            false,
        ),
        row(
            "an empty backup empties the notebook",
            vec![],
            vec![file("a.md", 1)],
            vec![],
            vec![],
            vec!["a.md"],
            0,
            false,
        ),
        row(
            "case-sensitive: another spelling is another file",
            vec![file_entry("Dom.md", 3, 99)],
            vec![file("dom.md", 3)],
            vec![],
            vec!["Dom.md"],
            vec!["dom.md"],
            0,
            false,
        ),
        row(
            "case-insensitive: an entry of that very name keeps its own",
            vec![file_entry("Plan.md", 3, 99), file_entry("plan.md", 3, 11)],
            vec![file("plan.md", 3)],
            vec![],
            vec!["Plan.md"],
            vec![],
            1,
            true,
        ),
    ];
    for r in rows {
        let crcs: HashMap<String, u32> = r.current.iter().map(|f| (f.path.clone(), 11)).collect();
        let result = plan_restore(&r.entries, &r.current, &[], &crcs, r.case_insensitive, MAX);
        assert_eq!(targets(&result.to_change), r.change, "{}", r.name);
        assert_eq!(targets(&result.to_recreate), r.recreate, "{}", r.name);
        assert_eq!(result.to_trash, r.trash, "{}", r.name);
        assert_eq!(result.identical, r.identical, "{}", r.name);
    }
}

#[test]
fn a_plan_without_a_checksum_counts_as_changed() {
    // The file could not be read for its checksum.
    let result = plan_restore(
        &[file_entry("a.md", 3, 11)],
        &[file("a.md", 3)],
        &[],
        &HashMap::new(),
        false,
        MAX,
    );
    assert_eq!(targets(&result.to_change), ["a.md"]);
}

#[test]
fn a_plan_has_bytes_and_a_limit() {
    let result = plan_restore(
        &[
            file_entry("a.md", 10, 1),
            file_entry("b.md", 20, 1),
            file_entry("film.mp4", 5000, 1),
            file_entry("nowy.mp4", 5000, 1),
        ],
        &[file("a.md", 3), file("film.mp4", 7)],
        &[],
        &HashMap::new(),
        false,
        100,
    );
    assert_eq!(result.bytes_to_write, 30);
    assert_eq!(result.too_large, ["film.mp4", "nowy.mp4"]);
    // What could not be restored stays.
    assert!(result.to_trash.is_empty());
}

#[test]
fn a_plan_makes_folders() {
    let result = plan_restore(
        &[folder_entry("Puste"), folder_entry("Już jest")],
        &[],
        &["Już jest".to_owned()],
        &HashMap::new(),
        false,
        MAX,
    );
    assert_eq!(result.folders_to_create, ["Puste"]);
    assert!(result.has_changes());
}

#[test]
fn a_plan_removes_blockers_first() {
    // The backup has a file where the notebook has a folder, a folder where it has a file.
    let result = plan_restore(
        &[file_entry("a", 1, 1), file_entry("b/c.md", 1, 1)],
        &[file("a/x.md", 1), file("b", 1)],
        &["a".to_owned()],
        &HashMap::new(),
        false,
        MAX,
    );
    assert_eq!(result.remove_first, ["a", "b"]);
    assert_eq!(result.to_trash, ["a/x.md", "b"]);
    assert_eq!(targets(&result.to_recreate), ["a", "b/c.md"]);
}

#[test]
fn identical_below_a_blocker_is_written_back() {
    // Only case-insensitive storage gets here, and the checker refuses such a backup there: the
    // plan is right all the same.
    let crcs: HashMap<String, u32> = [("notes/x.md".to_owned(), 11)].into();
    let result = plan_restore(
        &[file_entry("Notes", 1, 1), file_entry("notes/x.md", 3, 11)],
        &[file("notes/x.md", 3)],
        &["notes".to_owned()],
        &crcs,
        true,
        MAX,
    );
    assert_eq!(result.remove_first, ["notes"]);
    assert_eq!(result.identical, 0);
    assert!(targets(&result.to_recreate).contains(&"notes/x.md"));
}

#[test]
fn an_archive_colliding_on_this_storage_is_refused() {
    let rows = [
        (
            "two files",
            raw_zip(zip_entries![(b"Plan.md", b"a"), (b"plan.md", b"b")], 6),
        ),
        (
            "a file and a folder",
            raw_zip(zip_entries![(b"Notes", b"a"), (b"notes/x.md", b"b")], 6),
        ),
        (
            "a file and an empty folder",
            raw_zip(zip_entries![(b"Notes", b"a"), (b"notes/", b"")], 6),
        ),
    ];
    for (name, zip) in rows {
        let dir = TempDir::new();
        let path = dir.file("z.zip");
        write_file(&path, &zip);
        let mut options = RestoreCheckOptions {
            case_insensitive: Some(true),
            ..RestoreCheckOptions::default()
        };
        assert_eq!(
            run_checker(false, &path, vec![], vec![], options.clone()).problem,
            ArchiveProblem::CaseCollision,
            "{name}"
        );
        // Case-sensitive storage holds them apart.
        options.case_insensitive = Some(false);
        assert!(
            run_checker(false, &path, vec![], vec![], options).ok(),
            "{name}"
        );
    }
}

#[test]
fn an_archive_without_a_file_of_the_notebook_is_refused() {
    let rows = [
        ("no entries", raw_zip(zip_entries![], 6)),
        ("only a folder", raw_zip(zip_entries![(b"pusty/", b"")], 6)),
        (
            "only the settings",
            raw_zip(zip_entries![(b".brulion/config.json", b"{}")], 6),
        ),
        (
            "only the settings folder's files",
            raw_zip(
                zip_entries![
                    (b".brulion/config.json", b"{}"),
                    (b".brulion/dictionary.txt", "zażółć\n".as_bytes()),
                    (
                        b".brulion/comments/20261129-101200-ania-k3f9.md",
                        "gęślą".as_bytes()
                    )
                ],
                6,
            ),
        ),
    ];
    for (name, zip) in rows {
        let dir = TempDir::new();
        let path = dir.file("z.zip");
        write_file(&path, &with_manifest(zip, "", true));
        let check = run_checker(
            false,
            &path,
            vec![file("a.md", 1)],
            vec![],
            RestoreCheckOptions::default(),
        );
        assert_eq!(check.problem, ArchiveProblem::NoFiles, "{name}");
        assert!(check.plan.to_trash.is_empty(), "{name}");
    }
}

#[test]
fn an_incomplete_backup_sends_nothing_to_the_trash() {
    let rows = [
        (
            "it says so",
            with_manifest(raw_zip(zip_entries![(b"a.md", b"a")], 6), "", false),
        ),
        ("it says nothing", raw_zip(zip_entries![(b"a.md", b"a")], 6)),
    ];
    for (name, zip) in rows {
        let dir = TempDir::new();
        let root = dir.file("N");
        write_file(&format!("{root}/b.md"), b"b");
        let mut vault = open_vault(&root, "");
        let path = dir.file("z.zip");
        write_file(&path, &zip);
        let check = check_against(&mut vault, &path, RestoreCheckOptions::default());
        assert!(check.ok(), "{name}: {}", check.detail);
        assert!(check.plan.incomplete, "{name}");
        assert!(check.plan.to_trash.is_empty(), "{name}");
        assert_eq!(targets(&check.plan.to_recreate), ["a.md"], "{name}");
    }
}

#[test]
fn round_trip() {
    for threads in [true, false] {
        let dir = TempDir::new();
        let root = dir.file("N");
        let crlf = "- zażółć\r\n- gęślą\r\n".as_bytes();
        let bom = b"\xEF\xBB\xBF- z BOM\n";
        let binary = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        let config = b"{\"journalsFolder\": \"dziennik\"}\n";
        write_file(&format!("{root}/Żółw.md"), crlf);
        write_file(&format!("{root}/BOM.md"), bom);
        write_file(&format!("{root}/assets/obrazek.png"), binary);
        write_file(&format!("{root}/Bez zmian.md"), b"tak samo");
        write_file(&format!("{root}/.brulion/config.json"), config);
        std::fs::create_dir_all(format!("{root}/Pusty folder")).expect("a folder");

        let state = TempDir::new();
        let mut vault = open_vault(&root, &state.path());
        let zip = backup_of(&mut vault, &dir.file("kopie"), BACKUP_NAME);

        // The notebook moves on: edited, deleted, added, folder removed.
        assert!(vault.write_binary("Żółw.md", b"- nowy tekst\n", ChangeSource::User));
        assert!(vault.remove("BOM.md", ChangeSource::User));
        assert!(vault.write_binary("assets/obrazek.png", b"inne bajty", ChangeSource::User));
        assert!(vault.write_text("Dodana później.md", "- po kopii\n", ChangeSource::User));
        assert!(vault.write_binary(".brulion/config.json", b"{}\n", ChangeSource::User));
        std::fs::remove_dir_all(format!("{root}/Pusty folder")).expect("removed");
        vault.rescan();
        let untouched_stamp = vault.stat("Bez zmian.md").expect("a file").mtime;

        let check = run_checker(
            threads,
            &zip,
            notebook_files(&mut vault),
            notebook_folders(&vault),
            RestoreCheckOptions::default(),
        );
        assert!(check.ok(), "{}", check.detail);
        let plan = &check.plan;
        assert_eq!(
            targets(&plan.to_change),
            [".brulion/config.json", "assets/obrazek.png", "Żółw.md"]
        );
        assert_eq!(targets(&plan.to_recreate), ["BOM.md"]);
        assert_eq!(plan.to_trash, ["Dodana później.md"]);
        assert_eq!(plan.folders_to_create, ["Pusty folder"]);
        assert_eq!(plan.identical, 1);

        let _ = vault.take_events();
        let result = apply_to(&mut vault, plan, &zip);
        assert!(
            result.ok(),
            "{} {}",
            result.detail,
            result.failed.join(", ")
        );
        assert_eq!(result.changed, 3);
        assert_eq!(result.recreated, 1);
        assert_eq!(result.trashed, 1);
        assert_eq!(result.folders_created, 1);

        assert_eq!(read_file(&format!("{root}/Żółw.md")), crlf);
        assert_eq!(read_file(&format!("{root}/BOM.md")), bom);
        assert_eq!(read_file(&format!("{root}/assets/obrazek.png")), binary);
        assert_eq!(read_file(&format!("{root}/.brulion/config.json")), config);
        assert!(std::path::Path::new(&format!("{root}/Pusty folder")).is_dir());
        assert!(!std::path::Path::new(&format!("{root}/Dodana później.md")).exists());
        assert_eq!(
            vault.stat("Bez zmian.md").expect("a file").mtime,
            untouched_stamp
        );
        // The settings were taken in, as for any other write of the file.
        let events = vault.take_events();
        assert!(
            events
                .iter()
                .any(|e| matches!(e, VaultEvent::ConfigChanged)),
            "the settings changed"
        );
        assert_eq!(vault.config().journals_folder, "dziennik");

        // Reversible: the trash has what left, History what was replaced, and nothing else moved.
        let trash = vault.trash();
        assert!(trash.iter().any(|f| f.path.contains("Dodana później")));
        let history = vault.history().expect("a History").clone();
        let versions = history.list("Żółw.md");
        assert!(!versions.is_empty());
        assert_eq!(
            history.read_bytes(&versions[0].id).as_deref(),
            Some(b"- nowy tekst\n".as_slice())
        );
        assert_eq!(versions[0].reason, "import");
        for event in &events {
            if let VaultEvent::Changed { changes, .. } = event {
                for change in changes {
                    assert_eq!(change.source, ChangeSource::Import, "{}", change.path);
                }
            }
        }

        // Restoring the same backup again finds nothing to do.
        let again = run_checker(
            threads,
            &zip,
            notebook_files(&mut vault),
            notebook_folders(&vault),
            RestoreCheckOptions::default(),
        );
        assert!(again.ok(), "{}", again.detail);
        assert!(!again.plan.has_changes());
        assert_eq!(again.plan.identical, 5);
    }
}

/// The notebook's dictionary and comments live in its settings folder (`.brulion`), which no list
/// of its files shows: a backup must hold them, a restore must bring them back byte for byte.
#[test]
fn the_dictionary_and_comments_round_trip() {
    const DICTIONARY: &str = ".brulion/dictionary.txt";
    const FIRST: &str = ".brulion/comments/20261129-101200-ania-k3f9.md";
    const SECOND: &str = ".brulion/comments/20261130-080000-ola-zz11.md";
    const LATER: &str = ".brulion/comments/20261201-090000-ewa-q1w2.md";
    for threads in [true, false] {
        let dir = TempDir::new();
        let root = dir.file("N");
        let words = "gęślą\njaźń\nzażółć\nŹdźbło\n".as_bytes();
        let first = "---\nnote: Żółw.md\nauthor: Ania\n---\nZażółć gęślą jaźń?\n".as_bytes();
        // (CRLF and no final line break: bytes, not text.)
        let second = "---\r\nnote: Żółw.md\r\nreply-to: k3f9\r\n---\r\nTak — ąćęłńóśźż".as_bytes();
        write_file(&format!("{root}/Żółw.md"), "- zażółć\n".as_bytes());
        write_file(&format!("{root}/{DICTIONARY}"), words);
        write_file(&format!("{root}/{FIRST}"), first);
        write_file(&format!("{root}/{SECOND}"), second);
        // This device's own state in the settings folder never travels.
        write_file(&format!("{root}/.brulion/cache.json"), b"{}");

        let state = TempDir::new();
        let mut vault = open_vault(&root, &state.path());
        let zip = backup_of(&mut vault, &dir.file("kopie"), BACKUP_NAME);
        let info = brulion_backup::ArchiveReader::new(&zip)
            .read_entries(&brulion_backup::ArchiveLimits::default());
        assert!(info.ok(), "{}", info.detail);
        let mut held: Vec<&str> = info.entries.iter().map(|e| e.path.as_str()).collect();
        held.sort_unstable();
        assert_eq!(held, [FIRST, SECOND, DICTIONARY, "Żółw.md"]);

        // The notebook moves on: words removed and added, a comment edited, one deleted, one new.
        assert!(vault.write_text(DICTIONARY, "jaźń\nnowe\n", ChangeSource::User));
        assert!(vault.write_text(FIRST, "zmieniony", ChangeSource::User));
        assert!(vault.remove(SECOND, ChangeSource::User));
        assert!(vault.write_text(LATER, "po kopii", ChangeSource::User));

        let check = run_checker(
            threads,
            &zip,
            notebook_files(&mut vault),
            notebook_folders(&vault),
            RestoreCheckOptions::default(),
        );
        assert!(check.ok(), "{}", check.detail);
        let plan = &check.plan;
        assert_eq!(targets(&plan.to_change), [FIRST, DICTIONARY]);
        assert_eq!(targets(&plan.to_recreate), [SECOND]);
        // A comment written after the backup stays: backups made before comments were in them
        // hold none, and restoring one must not send every comment to the trash.
        assert!(plan.to_trash.is_empty(), "{:?}", plan.to_trash);
        assert!(plan.remove_first.is_empty(), "{:?}", plan.remove_first);
        assert_eq!(plan.identical, 1);

        let result = apply_to(&mut vault, plan, &zip);
        assert!(
            result.ok(),
            "{} {}",
            result.detail,
            result.failed.join(", ")
        );
        assert_eq!(
            (result.changed, result.recreated, result.trashed),
            (2, 1, 0)
        );
        assert_eq!(read_file(&format!("{root}/{DICTIONARY}")), words);
        assert_eq!(read_file(&format!("{root}/{FIRST}")), first);
        assert_eq!(read_file(&format!("{root}/{SECOND}")), second);
        assert_eq!(read_file(&format!("{root}/{LATER}")), b"po kopii");
        assert_eq!(read_file(&format!("{root}/.brulion/cache.json")), b"{}");
        assert!(leftovers(&root).is_empty());
        // What was replaced is in History, as for a note.
        let history = vault.history().expect("a History").clone();
        let versions = history.list(DICTIONARY);
        assert!(!versions.is_empty());
        assert_eq!(
            history.read_bytes(&versions[0].id).as_deref(),
            Some("jaźń\nnowe\n".as_bytes())
        );

        // Restoring the same backup again finds nothing to do.
        let again = run_checker(
            threads,
            &zip,
            notebook_files(&mut vault),
            notebook_folders(&vault),
            RestoreCheckOptions::default(),
        );
        assert!(again.ok(), "{}", again.detail);
        assert!(!again.plan.has_changes());
        assert_eq!(again.plan.identical, 4);
    }
}

/// A backup written before the dictionary and the comments were in backups holds neither:
/// restoring it leaves both alone, as it leaves the settings.
#[test]
fn a_backup_without_the_dictionary_and_comments_leaves_them_alone() {
    let dir = TempDir::new();
    let root = dir.file("N");
    write_file(&format!("{root}/a.md"), b"nowe");
    write_file(&format!("{root}/b.md"), b"po kopii");
    write_file(
        &format!("{root}/.brulion/dictionary.txt"),
        "zażółć\n".as_bytes(),
    );
    write_file(
        &format!("{root}/.brulion/comments/20261129-101200-ania-k3f9.md"),
        "gęślą".as_bytes(),
    );
    let mut vault = open_vault(&root, "");
    let path = dir.file("z.zip");
    write_file(
        &path,
        &with_manifest(raw_zip(zip_entries![(b"a.md", b"stare")], 6), "", true),
    );
    let check = check_against(&mut vault, &path, RestoreCheckOptions::default());
    assert!(check.ok(), "{}", check.detail);
    assert_eq!(targets(&check.plan.to_change), ["a.md"]);
    assert_eq!(check.plan.to_trash, ["b.md"]);
    let result = apply_to(&mut vault, &check.plan, &path);
    assert!(result.ok(), "{}", result.detail);
    assert_eq!(
        read_file(&format!("{root}/.brulion/dictionary.txt")),
        "zażółć\n".as_bytes()
    );
    assert_eq!(
        read_file(&format!(
            "{root}/.brulion/comments/20261129-101200-ania-k3f9.md"
        )),
        "gęślą".as_bytes()
    );
}

#[test]
fn a_file_that_is_no_backup_of_brulions_is_refused_when_a_manifest_is_required() {
    let plain = raw_zip(
        zip_entries![
            ("żółć.md".as_bytes(), "- treść\n".as_bytes()),
            ("Folder/gęślą.md".as_bytes(), "- a\n".as_bytes())
        ],
        6,
    );
    let mut other = plain.clone();
    let comment = b"Created by Zipper 9000";
    let n = other.len();
    other[n - 2] = comment.len() as u8;
    other.extend_from_slice(comment);
    let mut cut = with_manifest(
        raw_zip(
            zip_entries![
                (b"a.bin", &vec![b'x'; 40_000]),
                (b"b.md", "treść".as_bytes())
            ],
            0,
        ),
        "id",
        true,
    );
    cut.truncate(20_000);
    let rows: Vec<(&str, Vec<u8>, ArchiveProblem, bool)> = vec![
        (
            "a ZIP of someone else's",
            plain.clone(),
            ArchiveProblem::NotABackup,
            true,
        ),
        (
            "the same, a listed backup needs no manifest",
            plain.clone(),
            ArchiveProblem::None,
            false,
        ),
        (
            "with the manifest",
            with_manifest(plain.clone(), "id", true),
            ArchiveProblem::None,
            true,
        ),
        (
            "another program's comment",
            other,
            ArchiveProblem::NotABackup,
            true,
        ),
        (
            "a manifest without files is still no backup of a notebook",
            with_manifest(raw_zip(zip_entries![(b"pusty/", b"")], 6), "id", true),
            ArchiveProblem::NoFiles,
            true,
        ),
        (
            "not a ZIP",
            b"to nie jest archiwum".to_vec(),
            ArchiveProblem::NotAZip,
            true,
        ),
        ("cut short", cut, ArchiveProblem::Truncated, true),
    ];
    for (name, zip, problem, require) in rows {
        let dir = TempDir::new();
        let path = dir.file("Moja kopia żółć.zip");
        write_file(&path, &zip);
        let options = RestoreCheckOptions {
            require_manifest: require,
            ..RestoreCheckOptions::default()
        };
        let check = run_checker(false, &path, vec![file("a.md", 1)], vec![], options);
        assert_eq!(check.problem, problem, "{name}: {}", check.detail);
        if problem == ArchiveProblem::None {
            assert_eq!(check.files, 2, "{name}");
            assert_eq!(
                check.bytes,
                ("- treść\n".len() + "- a\n".len()) as i64,
                "{name}"
            );
            assert_eq!(
                check.manifest.valid,
                zip.windows(13).any(|w| w == b"brulionBackup"),
                "{name}"
            );
        } else {
            // Nothing was planned from it.
            assert!(!check.plan.has_changes(), "{name}");
        }
    }
}

#[test]
fn a_real_backup_cut_short_is_truncated() {
    for threads in [true, false] {
        let dir = TempDir::new();
        let root = dir.file("N");
        write_file(&format!("{root}/Żółw.md"), &vec![b'x'; 100_000]);
        write_file(&format!("{root}/obraz.png"), &vec![b'y'; 300_000]);
        let mut vault = open_vault(&root, "");
        let zip = backup_of(&mut vault, &dir.file("kopie"), BACKUP_NAME);
        let whole = read_file(&zip);
        for keep in [3, whole.len() / 3, whole.len() * 2 / 3, whole.len() - 1] {
            let cut = dir.file(&format!("ucięta {keep}.zip"));
            write_file(&cut, &whole[..keep]);
            let options = RestoreCheckOptions {
                require_manifest: true,
                ..RestoreCheckOptions::default()
            };
            let check = run_checker(
                threads,
                &cut,
                notebook_files(&mut vault),
                notebook_folders(&vault),
                options,
            );
            // (Without its last byte the directory still reads, but the manifest, the comment, is
            // cut: no backup.)
            assert!(
                matches!(
                    check.problem,
                    ArchiveProblem::Truncated
                        | ArchiveProblem::NotAZip
                        | ArchiveProblem::NotABackup
                ),
                "{keep}: {:?}",
                check.problem
            );
            assert!(!check.ok());
        }
        // The whole of it is fine.
        let options = RestoreCheckOptions {
            require_manifest: true,
            ..RestoreCheckOptions::default()
        };
        assert!(
            run_checker(
                threads,
                &zip,
                notebook_files(&mut vault),
                notebook_folders(&vault),
                options
            )
            .ok()
        );
    }
}

#[test]
fn a_large_file_is_inflated_into_a_staging_file_and_put_in_place() {
    for threads in [true, false] {
        let dir = TempDir::new();
        let root = dir.file("N");
        // Above the 4 MiB that is streamed.
        let mut x = 5u32.wrapping_mul(2_654_435_761);
        let big: Vec<u8> = (0..9usize << 20)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x >> 8) as u8
            })
            .collect();
        // A note too: History keeps what it replaced.
        let pattern = "zażółć gęślą jaźń\n".as_bytes();
        let text: Vec<u8> = (0..6usize << 20)
            .map(|i| pattern[i % pattern.len()])
            .collect();
        write_file(&format!("{root}/Duże/żółć ąę.bin"), &big);
        write_file(&format!("{root}/Długa notatka.md"), &text);
        write_file(&format!("{root}/mała.md"), "- mała\n".as_bytes());
        let state = TempDir::new();
        let mut vault = open_vault(&root, &state.path());
        let zip = backup_of(&mut vault, &dir.file("kopie"), BACKUP_NAME);

        // The notebook moves on: the big file is other bytes, the note other text, one file is
        // gone.
        assert!(vault.write_binary("Duże/żółć ąę.bin", &vec![b'z'; 5 << 20], ChangeSource::User));
        assert!(vault.write_binary("Długa notatka.md", &vec![b'q'; 5 << 20], ChangeSource::User));
        assert!(vault.remove("mała.md", ChangeSource::User));
        vault.rescan();

        let check = run_checker(
            threads,
            &zip,
            notebook_files(&mut vault),
            notebook_folders(&vault),
            RestoreCheckOptions::default(),
        );
        assert!(check.ok(), "{}", check.detail);
        assert_eq!(check.plan.to_change.len(), 2);
        assert_eq!(check.plan.to_recreate.len(), 1);
        assert!(check.plan.too_large.is_empty());
        let result = apply_to(&mut vault, &check.plan, &zip);
        assert!(
            result.ok(),
            "{} {}",
            result.detail,
            result.failed.join(", ")
        );
        assert_eq!(result.changed, 2);
        assert_eq!(result.recreated, 1);
        assert!(read_file(&format!("{root}/Duże/żółć ąę.bin")) == big);
        assert!(read_file(&format!("{root}/Długa notatka.md")) == text);
        assert_eq!(read_file(&format!("{root}/mała.md")), "- mała\n".as_bytes());
        // What the note was before is in History; nothing of the staging is left anywhere.
        let history = vault.history().expect("a History").clone();
        let versions = history.list("Długa notatka.md");
        assert!(!versions.is_empty());
        assert!(
            history.read_bytes(&versions[0].id) == Some(vec![b'q'; 5 << 20]),
            "the replaced note"
        );
        assert!(leftovers(&root).is_empty());
        assert_eq!(vault.files().len(), 3);
    }
}

#[test]
fn cancelling_a_large_restore_leaves_no_staging_file_and_the_file_as_it_was() {
    let dir = TempDir::new();
    let root = dir.file("N");
    let mut x = 9u32.wrapping_mul(2_654_435_761);
    let big: Vec<u8> = (0..12usize << 20)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 8) as u8
        })
        .collect();
    write_file(&format!("{root}/duży.bin"), &big);
    let state = TempDir::new();
    let mut vault = open_vault(&root, &state.path());
    let zip = backup_of(&mut vault, &dir.file("kopie"), BACKUP_NAME);
    let other = vec![b'o'; 7 << 20];
    assert!(vault.write_binary("duży.bin", &other, ChangeSource::User));
    let check = check_against(&mut vault, &zip, RestoreCheckOptions::default());
    assert!(check.ok());

    let mut applier = RestoreApplier::new(check.plan.clone(), &zip);
    // Before the first slice.
    applier.cancel();
    let result = loop {
        if let Some(result) = applier.step(&mut vault, 8) {
            break result;
        }
    };
    assert!(result.cancelled);
    assert!(read_file(&format!("{root}/duży.bin")) == other);
    assert!(leftovers(&root).is_empty());
}

#[test]
fn many_files_across_batches() {
    for threads in [true, false] {
        let dir = TempDir::new();
        let root = dir.file("N");
        let name = |i: usize| format!("{root}/Folder {}/Notatka ż {i}.md", i % 7);
        for i in 0..200 {
            write_file(&name(i), format!("treść {i}").as_bytes());
        }
        let mut vault = open_vault(&root, "");
        let zip = backup_of(&mut vault, &dir.file("kopie"), BACKUP_NAME);
        for i in 0..200 {
            std::fs::remove_file(name(i)).expect("removed");
        }
        vault.rescan();
        let check = run_checker(
            threads,
            &zip,
            notebook_files(&mut vault),
            notebook_folders(&vault),
            RestoreCheckOptions::default(),
        );
        assert!(check.ok(), "{}", check.detail);
        assert_eq!(check.plan.to_recreate.len(), 200);
        let result = apply_to(&mut vault, &check.plan, &zip);
        assert!(result.ok(), "{}", result.detail);
        assert_eq!(result.recreated, 200);
        for i in 0..200 {
            assert_eq!(read_file(&name(i)), format!("treść {i}").as_bytes());
        }
    }
}

#[test]
fn blockers_go_first() {
    let dir = TempDir::new();
    let root = dir.file("N");
    write_file(&format!("{root}/a"), "plik a".as_bytes());
    write_file(&format!("{root}/b/c.md"), "plik c".as_bytes());
    let mut vault = open_vault(&root, "");
    let zip = backup_of(&mut vault, &dir.file("kopie"), BACKUP_NAME);
    assert!(vault.remove("a", ChangeSource::User));
    assert!(vault.remove("b", ChangeSource::User));
    assert!(vault.write_text("a/teraz folder.md", "x", ChangeSource::User));
    assert!(vault.write_text("b", "teraz plik", ChangeSource::User));
    let check = check_against(&mut vault, &zip, RestoreCheckOptions::default());
    assert!(check.ok(), "{}", check.detail);
    let result = apply_to(&mut vault, &check.plan, &zip);
    assert!(
        result.ok(),
        "{} {}",
        result.detail,
        result.failed.join(", ")
    );
    assert_eq!(read_file(&format!("{root}/a")), "plik a".as_bytes());
    assert_eq!(read_file(&format!("{root}/b/c.md")), "plik c".as_bytes());
}

#[test]
fn a_damaged_backup_changes_nothing() {
    for threads in [true, false] {
        let dir = TempDir::new();
        let root = dir.file("N");
        write_file(&format!("{root}/a.md"), "stara treść".as_bytes());
        let mut vault = open_vault(&root, "");
        let zip = dir.file("z.zip");
        let mut bytes = raw_zip(
            zip_entries![(b"a.md", &vec![b'x'; 1000]), (b"b.md", b"nowy")],
            0,
        );
        let at = bytes
            .windows(1000)
            .position(|w| w.iter().all(|&b| b == b'x'))
            .expect("the stored bytes");
        bytes[at + 10] = b'y';
        write_file(&zip, &bytes);
        let check = run_checker(
            threads,
            &zip,
            notebook_files(&mut vault),
            notebook_folders(&vault),
            RestoreCheckOptions::default(),
        );
        assert_eq!(check.problem, ArchiveProblem::Damaged);
        assert_eq!(read_file(&format!("{root}/a.md")), "stara treść".as_bytes());
    }
}

#[test]
fn a_hostile_backup_is_refused_before_anything() {
    let names: [(&str, &[u8]); 7] = [
        ("zip slip", b"../poza.md"),
        ("into the trash", b".trash/x.md"),
        ("into git", b".git/hooks/pre-commit"),
        ("into git in upper case", b".GIT/hooks/pre-commit"),
        ("into git with a dot at its end", b".git./config"),
        ("into git by its short name", b"GIT~1/config"),
        (
            "into Obsidian's plugins in another case",
            b".Obsidian/plugins/x/main.js",
        ),
    ];
    for (label, name) in names {
        let dir = TempDir::new();
        let root = dir.file("N/głęboko");
        write_file(&format!("{root}/a.md"), b"a");
        let mut vault = open_vault(&root, "");
        let zip = dir.file("z.zip");
        write_file(
            &zip,
            &raw_zip(
                zip_entries![(b"dobry.md", b"dobry"), (name, "zły".as_bytes())],
                6,
            ),
        );
        let check = check_against(&mut vault, &zip, RestoreCheckOptions::default());
        assert!(!check.ok(), "{label}");
        assert!(check.plan.to_recreate.is_empty(), "{label}");
        assert!(
            !std::path::Path::new(&dir.file("N/poza.md")).exists(),
            "{label}"
        );
        assert!(
            !std::path::Path::new(&format!("{root}/dobry.md")).exists(),
            "{label}"
        );
    }
}

#[test]
fn a_backup_swapped_after_the_check_is_refused() {
    let dir = TempDir::new();
    let root = dir.file("N");
    write_file(&format!("{root}/a.md"), b"stara");
    let mut vault = open_vault(&root, "");
    let zip = dir.file("z.zip");
    write_file(
        &zip,
        &raw_zip(zip_entries![(b"a.md", "z kopii".as_bytes())], 6),
    );
    let check = check_against(&mut vault, &zip, RestoreCheckOptions::default());
    assert!(check.ok());
    write_file(&zip, &raw_zip(zip_entries![(b"a.md", b"podmienione")], 6));
    let result = apply_to(&mut vault, &check.plan, &zip);
    assert!(!result.ok());
    assert_eq!(read_file(&format!("{root}/a.md")), b"stara");
}

#[cfg(unix)]
#[test]
fn a_failed_write_trashes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new();
    let root = dir.file("N");
    write_file(&format!("{root}/Zamknięty/a.md"), b"stara");
    write_file(&format!("{root}/dodatkowy.md"), "został".as_bytes());
    let mut vault = open_vault(&root, "");
    let zip = dir.file("z.zip");
    write_file(
        &zip,
        &with_manifest(
            raw_zip(
                zip_entries![("Zamknięty/a.md".as_bytes(), b"nowa"), (b"b.md", b"b")],
                6,
            ),
            "",
            true,
        ),
    );
    let check = check_against(&mut vault, &zip, RestoreCheckOptions::default());
    assert!(check.ok(), "{}", check.detail);
    let locked = format!("{root}/Zamknięty");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).expect("modes");
    let writable_anyway = std::fs::File::create(format!("{locked}/probe")).is_ok();
    if !writable_anyway {
        let result = apply_to(&mut vault, &check.plan, &zip);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).expect("modes");
        assert_eq!(result.failed, ["Zamknięty/a.md"]);
        assert!(result.trash_skipped);
        // The rest of what the backup holds is back.
        assert_eq!(result.recreated, 1);
        assert_eq!(
            read_file(&format!("{root}/dodatkowy.md")),
            "został".as_bytes()
        );
    } else {
        let _ = std::fs::remove_file(format!("{locked}/probe"));
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).expect("modes");
    }
}

#[test]
fn cancel_stops_applying() {
    let dir = TempDir::new();
    let root = dir.file("N");
    let mut vault = open_vault(&root, "");
    let zip = dir.file("z.zip");
    let names: Vec<String> = (0..300).map(|i| format!("plik{i}.md")).collect();
    let content = "treść".as_bytes();
    let entries: Vec<(&[u8], &[u8])> = names.iter().map(|n| (n.as_bytes(), content)).collect();
    write_file(&zip, &raw_zip(&entries, 6));
    let check = check_against(&mut vault, &zip, RestoreCheckOptions::default());
    assert!(check.ok(), "{}", check.detail);
    let mut applier = RestoreApplier::new(check.plan.clone(), &zip);
    assert!(applier.is_running());
    applier.cancel();
    let result = loop {
        if let Some(result) = applier.step(&mut vault, 8) {
            break result;
        }
    };
    assert!(result.cancelled);
    assert!(!applier.is_running());
    assert!(vault.files().len() < 300);
}

#[test]
fn twins_differing_in_letter_case_both_come_back() {
    // Linux: the backup has Plan.md and plan.md, the notebook only plan.md.
    let dir = TempDir::new();
    if brulion_backup::is_case_insensitive_folder(&dir.path()) {
        return; // this storage does not tell letter case apart
    }
    let root = dir.file("N");
    write_file(&format!("{root}/Plan.md"), b"wielka");
    write_file(&format!("{root}/plan.md"), "mała".as_bytes());
    let mut vault = open_vault(&root, "");
    let zip = backup_of(&mut vault, &dir.file("kopie"), BACKUP_NAME);
    std::fs::remove_file(format!("{root}/Plan.md")).expect("removed");
    vault.rescan();
    let check = check_against(&mut vault, &zip, RestoreCheckOptions::default());
    assert!(check.ok(), "{}", check.detail);
    let result = apply_to(&mut vault, &check.plan, &zip);
    assert!(result.ok(), "{}", result.detail);
    assert_eq!(read_file(&format!("{root}/Plan.md")), b"wielka");
    assert_eq!(read_file(&format!("{root}/plan.md")), "mała".as_bytes());
}

#[test]
fn a_file_and_a_folder_differing_in_letter_case_stay_apart() {
    // The backup has the file Notes and notes/x.md; the notebook only notes/x.md, identical.
    let dir = TempDir::new();
    if brulion_backup::is_case_insensitive_folder(&dir.path()) {
        return; // this storage does not tell letter case apart
    }
    let root = dir.file("N");
    write_file(&format!("{root}/Notes"), "plik".as_bytes());
    write_file(&format!("{root}/notes/x.md"), "w folderze".as_bytes());
    let mut vault = open_vault(&root, "");
    let zip = backup_of(&mut vault, &dir.file("kopie"), BACKUP_NAME);
    std::fs::remove_file(format!("{root}/Notes")).expect("removed");
    vault.rescan();
    let check = check_against(&mut vault, &zip, RestoreCheckOptions::default());
    assert!(check.ok(), "{}", check.detail);
    let result = apply_to(&mut vault, &check.plan, &zip);
    assert!(result.ok(), "{}", result.detail);
    assert_eq!(read_file(&format!("{root}/Notes")), "plik".as_bytes());
    assert_eq!(
        read_file(&format!("{root}/notes/x.md")),
        "w folderze".as_bytes()
    );
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_is_not_replaced() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new();
    let state = TempDir::new();
    let root = dir.file("N");
    write_file(&format!("{root}/tajne.md"), "treść bieżąca".as_bytes());
    let mut vault = open_vault(&root, &state.path());
    let zip = dir.file("z.zip");
    write_file(
        &zip,
        &raw_zip(zip_entries![(b"tajne.md", "z kopii".as_bytes())], 6),
    );
    let check = check_against(&mut vault, &zip, RestoreCheckOptions::default());
    assert!(check.ok(), "{}", check.detail);
    let secret = format!("{root}/tajne.md");
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o200)).expect("modes");
    if std::fs::File::open(&secret).is_ok() {
        std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o600)).expect("modes");
        return; // this user can read everything
    }
    let result = apply_to(&mut vault, &check.plan, &zip);
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o600)).expect("modes");
    assert_eq!(result.failed, ["tajne.md"]);
    assert_eq!(read_file(&secret), "treść bieżąca".as_bytes());
}

#[test]
fn a_mass_deletion_by_a_restore_reaches_the_sync_as_ordinary_local_deletions() {
    // A backup that holds little restored into a notebook that grew: what the sync's guard asks
    // about is the deletions the vault reports, each an ordinary one of the restore's source.
    // (The guard's own answer is `brulion-sync`'s, `tst_sync_massdelete`'s rows; the C++ test of
    // this name runs the whole engine against a fake server.)
    let dir = TempDir::new();
    let root = dir.file("N");
    for i in 0..20 {
        write_file(
            &format!("{root}/Notatka {i}.md"),
            "- treść
"
            .as_bytes(),
        );
    }
    let mut vault = open_vault(&root, "");
    let zip = dir.file("z.zip");
    write_file(
        &zip,
        &with_manifest(
            raw_zip(
                zip_entries![(
                    b"Notatka 0.md",
                    "- treść
"
                    .as_bytes()
                )],
                6,
            ),
            "",
            true,
        ),
    );
    let check = check_against(&mut vault, &zip, RestoreCheckOptions::default());
    assert!(check.ok(), "{}", check.detail);
    assert_eq!(check.plan.to_trash.len(), 19);
    let _ = vault.take_events();
    let result = apply_to(&mut vault, &check.plan, &zip);
    assert!(result.ok(), "{}", result.detail);
    assert_eq!(vault.files().len(), 1);
    let mut deleted = 0;
    for event in vault.take_events() {
        if let VaultEvent::Changed { changes, .. } = event {
            for change in changes {
                if change.kind == brulion_vault::types::ChangeType::Deleted {
                    assert_eq!(change.source, ChangeSource::Import, "{}", change.path);
                    deleted += 1;
                }
            }
        }
    }
    assert_eq!(deleted, 19);
}
