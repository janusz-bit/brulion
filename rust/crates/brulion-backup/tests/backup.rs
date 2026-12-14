//! `tst_backup`: backup names, what pruning takes and leaves alone, the schedule's decision
//! (never wedged by a clock set back or a restored notebook), what goes into a backup and the
//! folder checks (`backup.h`).

mod common;

use std::collections::HashSet;

use brulion_backup::{
    BackupFile, Decision, Interval, ScheduleState, Settings, SourceFile, Sources, backup_file_name,
    backup_file_time, backup_manifest, backups_to_prune, check_folder_writable, collect_sources,
    decide, fingerprint, free_backup_path, is_case_insensitive_folder, is_due, is_inside_folder,
    list_backups, prune_backups, remove_stale_partials,
};
use brulion_vault::types::ChangeSource;
use common::{TempDir, names_in, open_vault, write_file};
use jiff::SignedDuration;
use jiff::civil::{DateTime, date};
use unicode_normalization::UnicodeNormalization;

fn now() -> DateTime {
    date(2026, 11, 2).at(14, 30, 5, 0)
}

fn plus_secs(t: DateTime, secs: i64) -> DateTime {
    t.checked_add(SignedDuration::from_secs(secs))
        .expect("a date in range")
}

fn plus_days(t: DateTime, days: i64) -> DateTime {
    plus_secs(t, days * 86_400)
}

fn named(day: i8) -> String {
    backup_file_name("Żółw", date(2026, 10, day).at(8, 0, 0, 0))
}

/// The end of a ZIP (an empty one) with a manifest: all `read_backup_manifest` looks at.
fn with_manifest_of(notebook_id: &str, complete: bool) -> Vec<u8> {
    let manifest = backup_manifest(notebook_id, complete, 1);
    let mut end = b"PK\x05\x06".to_vec();
    end.extend_from_slice(&[0u8; 16]);
    end.push((manifest.len() & 0xff) as u8);
    end.push(((manifest.len() >> 8) & 0xff) as u8);
    end.extend_from_slice(&manifest);
    end
}

/// A personal dictionary with Polish words, as the app writes it.
const DICTIONARY: &[u8] = "gęślą\nzażółć\n".as_bytes();
/// A comment's file name (`brulion-comments`' id).
const COMMENT: &str = "20261129-101200-ania-k3f9.md";

#[test]
fn file_names() {
    let rows = [
        ("plain", "Notatki", "Brulion-Notatki-2026-11-02-143005.zip"),
        (
            "Polish",
            "Mój żółw ąćęłńóśźż",
            "Brulion-Mój żółw ąćęłńóśźż-2026-11-02-143005.zip",
        ),
        (
            "reserved characters",
            "a/b:c*d",
            "Brulion-a b c d-2026-11-02-143005.zip",
        ),
        (
            "leading and trailing dots",
            "..tajne..",
            "Brulion-tajne-2026-11-02-143005.zip",
        ),
        (
            "nothing usable",
            "///",
            "Brulion-Untitled-2026-11-02-143005.zip",
        ),
    ];
    for (name, notebook, expected) in rows {
        assert_eq!(backup_file_name(notebook, now()), expected, "{name}");
        assert_eq!(backup_file_time(expected, notebook), Some(now()), "{name}");
    }
}

#[test]
fn foreign_names() {
    let rows = [
        ("another notebook", "Brulion-Inny-2026-11-02-143005.zip"),
        (
            "a longer notebook name",
            "Brulion-Żółw 2-2026-11-02-143005.zip",
        ),
        ("a user's zip", "Żółw.zip"),
        ("no stamp", "Brulion-Żółw-.zip"),
        ("short stamp", "Brulion-Żółw-2026-11-02-1430.zip"),
        ("impossible date", "Brulion-Żółw-2026-13-45-143005.zip"),
        ("impossible time", "Brulion-Żółw-2026-11-02-256105.zip"),
        ("letters in the stamp", "Brulion-Żółw-2026-11-02-14300a.zip"),
        ("other digits", "Brulion-Żółw-٢٠٢٦-11-02-143005.zip"),
        ("another extension", "Brulion-Żółw-2026-11-02-143005.tar"),
        ("partial", "Brulion-Żółw-2026-11-02-143005.zip.AbCdEf"),
        ("a prefix", "kopia Brulion-Żółw-2026-11-02-143005.zip"),
        // (Beyond the C++ rows: there is no year 0 in `QDate`, and "Brulion-X-.zip" is no stamp.)
        ("year zero", "Brulion-Żółw-0000-11-02-143005.zip"),
        ("a name that is only its frame", "Brulion-Żółw-.zip.zip"),
    ];
    for (name, file) in rows {
        assert!(backup_file_time(file, "Żółw").is_none(), "{name}");
    }
}

#[test]
fn decomposed_names_are_recognised() {
    // macOS, or a copy from it: the same name in NFD.
    let nfd: String = backup_file_name("Żółw", now()).nfd().collect();
    assert_eq!(backup_file_time(&nfd, "Żółw"), Some(now()));
}

#[test]
fn free_path() {
    let dir = TempDir::new();
    let first = free_backup_path(&dir.path(), "Żółw", now());
    assert!(first.ends_with(&backup_file_name("Żółw", now())));
    write_file(&first, b"x");
    let second = free_backup_path(&dir.path(), "Żółw", now());
    assert!(second.ends_with(&backup_file_name("Żółw", plus_secs(now(), 1))));
}

#[test]
fn list_is_newest_first_and_ours_only() {
    let dir = TempDir::new();
    let folder = dir.path();
    write_file(&format!("{folder}/{}", named(1)), b"x");
    write_file(&format!("{folder}/{}", named(3)), b"abc");
    write_file(&format!("{folder}/{}", named(2)), b"x");
    write_file(
        &format!("{folder}/Brulion-Inny-2026-10-02-080000.zip"),
        b"x",
    );
    write_file(&format!("{folder}/zdjęcia.zip"), b"x");
    write_file(&format!("{folder}/notatka.md"), b"x");
    // A folder of that name.
    std::fs::create_dir(format!("{folder}/{}", backup_file_name("Żółw", now()))).expect("a folder");
    let list = list_backups(&folder, "Żółw");
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].file_name, named(3));
    assert_eq!(list[0].size, 3);
    assert_eq!(list[1].file_name, named(2));
    assert_eq!(list[2].file_name, named(1));
    assert!(list_backups(&format!("{folder}/brak"), "Żółw").is_empty());
}

#[cfg(unix)]
#[test]
fn symlinks_are_not_ours() {
    let dir = TempDir::new();
    write_file(&dir.file("prawdziwy.zip"), b"x");
    std::os::unix::fs::symlink(dir.file("prawdziwy.zip"), dir.file(&named(4))).expect("a link");
    assert!(list_backups(&dir.path(), "Żółw").is_empty());
}

#[test]
fn prune_choice() {
    // `x:` another notebook's, `!` incomplete.
    let three = vec![named(3), named(2), named(1)];
    #[allow(clippy::type_complexity)]
    let rows: Vec<(&str, Vec<String>, i32, Vec<String>, bool, Vec<String>)> = vec![
        ("under the limit", three.clone(), 3, vec![], true, vec![]),
        (
            "oldest goes",
            three.clone(),
            2,
            vec![],
            true,
            vec![named(1)],
        ),
        (
            "keeps at least one",
            three.clone(),
            0,
            vec![],
            true,
            vec![named(2), named(1)],
        ),
        (
            "another notebook's are left alone and not counted",
            vec![named(3), format!("x:{}", named(2)), named(1)],
            1,
            vec![],
            true,
            vec![named(1)],
        ),
        (
            "protected is never pruned and counts",
            three.clone(),
            1,
            vec![named(1)],
            true,
            vec![named(3), named(2)],
        ),
        (
            "a new backup older by its name (clock set back) is protected",
            three.clone(),
            2,
            vec![named(1)],
            true,
            vec![named(2)],
        ),
        (
            "after an incomplete run no complete one goes",
            vec![format!("!{}", named(3)), named(2), named(1)],
            1,
            vec![named(3)],
            false,
            vec![],
        ),
        (
            "incomplete ones are counted apart",
            vec![
                format!("!{}", named(4)),
                format!("!{}", named(3)),
                named(2),
                named(1),
            ],
            1,
            vec![],
            false,
            vec![named(3)],
        ),
        (
            "an incomplete copy does not push the only good one out",
            vec![format!("!{}", named(3)), named(2)],
            1,
            vec![named(3)],
            true,
            vec![],
        ),
    ];
    for (name, backups, keep, protect, prune_complete, pruned) in rows {
        let files: Vec<BackupFile> = backups
            .iter()
            .map(|entry| {
                let foreign = entry.starts_with("x:");
                let incomplete = entry.starts_with('!');
                let file = entry
                    .trim_start_matches("x:")
                    .trim_start_matches('!')
                    .to_owned();
                BackupFile {
                    time: backup_file_time(&file, "Żółw").expect("a backup's name"),
                    path: file.clone(),
                    file_name: file,
                    size: 1,
                    notebook_id: if foreign { "inny" } else { "mój" }.to_owned(),
                    complete: !incomplete,
                }
            })
            .collect();
        let protect: HashSet<String> = protect.into_iter().collect();
        assert_eq!(
            backups_to_prune(&files, keep, "mój", &protect, prune_complete),
            pruned,
            "{name}"
        );
    }
}

#[test]
fn prune_leaves_foreign_files_alone() {
    let dir = TempDir::new();
    let folder = dir.path();
    for day in 1..=5 {
        write_file(
            &format!("{folder}/{}", named(day)),
            &with_manifest_of("mój", true),
        );
    }
    let foreign = [
        "Brulion-Inny-2026-10-01-080000.zip",
        "Żółw.zip",
        "zdjęcia.zip",
        "Brulion-Żółw-ważne.zip",
        "notatka.md",
    ];
    for name in foreign {
        write_file(&format!("{folder}/{name}"), b"x");
    }
    // The same notebook name: another notebook's, and a file with no manifest at all.
    let twin = named(9);
    write_file(&format!("{folder}/{twin}"), &with_manifest_of("inny", true));
    let bare = named(8);
    write_file(&format!("{folder}/{bare}"), b"x");

    let pruned = prune_backups(&folder, "Żółw", 2, "mój", &HashSet::new(), true);
    assert_eq!(pruned.removed, vec![named(3), named(2), named(1)]);
    assert!(pruned.failed.is_empty());
    for name in foreign {
        assert!(
            std::path::Path::new(&format!("{folder}/{name}")).exists(),
            "{name}"
        );
    }
    assert!(std::path::Path::new(&format!("{folder}/{twin}")).exists());
    assert!(std::path::Path::new(&format!("{folder}/{bare}")).exists());
    assert!(std::path::Path::new(&format!("{folder}/{}", named(5))).exists());
    assert!(std::path::Path::new(&format!("{folder}/{}", named(4))).exists());
}

#[test]
fn prune_never_acts_without_an_id() {
    let dir = TempDir::new();
    write_file(&dir.file(&named(1)), b"x");
    write_file(&dir.file(&named(2)), b"x");
    assert!(
        prune_backups(&dir.path(), "Żółw", 1, "", &HashSet::new(), true)
            .removed
            .is_empty()
    );
}

#[test]
fn config_is_not_a_notebook_file() {
    let settings_folder_file = |path: &str| SourceFile {
        path: path.into(),
        absolute_path: String::new(),
        size: 2,
        mtime: 0,
    };
    let mut sources = Sources {
        files: vec![
            settings_folder_file(".brulion/config.json"),
            settings_folder_file(".brulion/dictionary.txt"),
            settings_folder_file(".brulion/comments/20261129-101200-ania-k3f9.md"),
        ],
        ..Sources::default()
    };
    assert_eq!(sources.notebook_file_count(), 0);
    sources.files.push(SourceFile {
        path: "a.md".into(),
        absolute_path: String::new(),
        size: 2,
        mtime: 0,
    });
    assert_eq!(sources.notebook_file_count(), 1);
}

#[test]
fn case_probe() {
    let dir = TempDir::new();
    // (Linux's storage tells letter case apart; elsewhere it may not, and the probe says so.)
    if cfg!(target_os = "linux") {
        assert!(!is_case_insensitive_folder(&dir.path()));
    }
    assert!(names_in(&dir.path()).is_empty());
    assert!(!is_case_insensitive_folder(&dir.file("brak")));
}

#[test]
fn stale_partials() {
    let dir = TempDir::new();
    let folder = dir.path();
    let stale = format!("{folder}/{}.AbCdEf", named(1));
    let fresh = format!("{folder}/{}.GhIjKl", named(2));
    let foreign = format!("{folder}/Brulion-Inny-2026-10-01-080000.zip.AbCdEf");
    let user = format!("{folder}/{}.kopia", named(3));
    for file in [&stale, &fresh, &foreign, &user] {
        write_file(file, b"x");
    }
    let modified = std::fs::metadata(&fresh)
        .and_then(|m| m.modified())
        .expect("a modification time");
    let later_ms = jiff::Timestamp::try_from(modified)
        .expect("a timestamp")
        .as_millisecond()
        + 2 * 86_400_000;
    // The fresh one is made two days younger than "now": the others are two days old at least.
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&fresh)
        .expect("the fresh file");
    file.set_modified(modified + std::time::Duration::from_secs(2 * 86_400))
        .expect("a modification time set");
    drop(file);
    assert_eq!(remove_stale_partials(&folder, "Żółw", later_ms), 1);
    assert!(!std::path::Path::new(&stale).exists());
    assert!(std::path::Path::new(&fresh).exists());
    assert!(std::path::Path::new(&foreign).exists());
    assert!(std::path::Path::new(&user).exists());
}

#[test]
fn due() {
    let rows = [
        ("never", Interval::Daily, None, true),
        (
            "today",
            Interval::Daily,
            Some(plus_secs(now(), -3600)),
            false,
        ),
        (
            "yesterday late",
            Interval::Daily,
            Some(date(2026, 11, 1).at(23, 59, 0, 0)),
            true,
        ),
        (
            "six days",
            Interval::Weekly,
            Some(plus_days(now(), -6)),
            false,
        ),
        (
            "seven days",
            Interval::Weekly,
            Some(plus_days(now(), -7)),
            true,
        ),
        (
            "clock set back, daily",
            Interval::Daily,
            Some(plus_secs(now(), 60)),
            true,
        ),
        (
            "clock set back, weekly",
            Interval::Weekly,
            Some(plus_days(now(), 400)),
            true,
        ),
    ];
    for (name, interval, last, expected) in rows {
        assert_eq!(is_due(interval, last, now()), expected, "{name}");
    }
}

#[test]
fn decision() {
    let mut settings = Settings::default();
    let mut state = ScheduleState::default();
    assert_eq!(decide(&settings, &state, "a", 3, now()), Decision::Run);
    assert_eq!(decide(&settings, &state, "a", 0, now()), Decision::Empty);
    state.last_backup = Some(plus_days(now(), -1));
    state.last_fingerprint = "a".into();
    state.last_file_exists = true;
    assert_eq!(
        decide(&settings, &state, "a", 3, now()),
        Decision::Unchanged
    );
    assert_eq!(decide(&settings, &state, "b", 3, now()), Decision::Run);
    // The user deleted it, or changed the folder.
    state.last_file_exists = false;
    assert_eq!(decide(&settings, &state, "a", 3, now()), Decision::Run);
    state.last_file_exists = true;
    state.last_backup = Some(now());
    assert_eq!(decide(&settings, &state, "b", 3, now()), Decision::NotDue);
    // A clock set back: a later backup in the books never stops backups of changes.
    state.last_backup = Some(plus_days(now(), 3 * 365));
    assert_eq!(decide(&settings, &state, "b", 3, now()), Decision::Run);
    settings.enabled = false;
    assert_eq!(decide(&settings, &state, "b", 3, now()), Decision::Disabled);
}

#[test]
fn sources_and_fingerprint() {
    let dir = TempDir::new();
    let root = dir.file("Notatnik");
    write_file(&format!("{root}/Żółw.md"), "- ąćę\n".as_bytes());
    write_file(&format!("{root}/assets/zdjęcie.png"), b"\x89PNG\0\x01");
    write_file(&format!("{root}/.brulion/config.json"), b"{}");
    write_file(&format!("{root}/.brulion/inny.json"), b"{}");
    // The notebook's own under `.brulion`: its dictionary and its comments …
    write_file(&format!("{root}/.brulion/dictionary.txt"), DICTIONARY);
    write_file(&format!("{root}/.brulion/comments/{COMMENT}"), b"komentarz");
    // … and nothing else found there: other names, folders, hidden and temporary files, chats.
    write_file(&format!("{root}/.brulion/comments/notatka.txt"), b"x");
    write_file(&format!("{root}/.brulion/comments/głębiej/a.md"), b"x");
    write_file(&format!("{root}/.brulion/comments/.ukryty.md"), b"x");
    write_file(&format!("{root}/.brulion/chats/wątek.json"), b"{}");
    write_file(&format!("{root}/.brulion/dictionary.txt.part"), b"x");
    write_file(&format!("{root}/.trash/stary.md"), b"stary");
    write_file(&format!("{root}/.git/config"), b"[core]");
    write_file(&format!("{root}/.obsidian/app.json"), b"{}");
    write_file(&format!("{root}/node_modules/x.js"), b"x");
    write_file(&format!("{root}/.DS_Store"), b"x");
    write_file(&format!("{root}/szkic.md.part"), b"x");
    std::fs::create_dir_all(format!("{root}/Puste/Głębiej")).expect("folders");
    std::fs::create_dir_all(format!("{root}/Pełne")).expect("a folder");
    write_file(&format!("{root}/Pełne/a.md"), b"a");

    let mut vault = open_vault(&root, "");
    let sources = collect_sources(&mut vault);
    let paths: Vec<&str> = sources.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            ".brulion/comments/20261129-101200-ania-k3f9.md",
            ".brulion/config.json",
            ".brulion/dictionary.txt",
            "Pełne/a.md",
            "assets/zdjęcie.png",
            "Żółw.md"
        ]
    );
    assert_eq!(sources.empty_folders, ["Puste/Głębiej"]);
    // The settings folder's files do not make a notebook: an empty one is never backed up.
    assert_eq!(sources.notebook_file_count(), 3);
    let total = 2
        + "komentarz".len() as u64
        + DICTIONARY.len() as u64
        + 1
        + 6
        + std::fs::metadata(format!("{root}/Żółw.md"))
            .expect("a file")
            .len();
    assert_eq!(sources.total_bytes, total as i64);

    let before = fingerprint(&sources);
    assert_eq!(fingerprint(&collect_sources(&mut vault)), before);
    // Anything ignored changes nothing.
    write_file(&format!("{root}/.trash/nowy.md"), b"nowy");
    vault.rescan();
    assert_eq!(fingerprint(&collect_sources(&mut vault)), before);
    // A real change does.
    assert!(vault.write_text("Pełne/a.md", "inny tekst", ChangeSource::User));
    let after_edit = fingerprint(&collect_sources(&mut vault));
    assert_ne!(after_edit, before);
    assert!(vault.create_folder("Nowy pusty"));
    let after_folder = fingerprint(&collect_sources(&mut vault));
    assert_ne!(after_folder, after_edit);
    // A word added to the dictionary and a new comment are changes to back up.
    assert!(vault.write_text(
        ".brulion/dictionary.txt",
        "gęślą\njaźń\nzażółć\n",
        ChangeSource::User
    ));
    let after_word = fingerprint(&collect_sources(&mut vault));
    assert_ne!(after_word, after_folder);
    assert!(vault.write_text(
        ".brulion/comments/20261130-080000-ola-zz11.md",
        "drugi komentarz",
        ChangeSource::User
    ));
    let sources = collect_sources(&mut vault);
    assert_ne!(fingerprint(&sources), after_word);
    assert!(
        sources
            .files
            .iter()
            .any(|f| f.path == ".brulion/comments/20261130-080000-ola-zz11.md")
    );
}

#[test]
fn what_another_program_put_into_the_settings_folder_is_backed_up() {
    // The vault does not watch its settings folder (the desktop's watcher skips it): a comment a
    // sync tool or `brulion-cli` wrote there after the notebook was opened is in the next backup,
    // and so is a dictionary another program changed.
    let dir = TempDir::new();
    let root = dir.file("Notatnik");
    write_file(&format!("{root}/a.md"), b"a");
    write_file(&format!("{root}/.brulion/dictionary.txt"), DICTIONARY);
    let mut vault = open_vault(&root, "");
    write_file(
        &format!("{root}/.brulion/dictionary.txt"),
        "gęślą\njaźń\nzażółć\n".as_bytes(),
    );
    write_file(&format!("{root}/.brulion/comments/{COMMENT}"), b"komentarz");
    #[cfg(unix)]
    {
        // (A link in the comments folder is no comment of the notebook.)
        write_file(&dir.file("poza.md"), b"poza notatnikiem");
        std::os::unix::fs::symlink(
            dir.file("poza.md"),
            format!("{root}/.brulion/comments/20261130-080000-ola-zz11.md"),
        )
        .expect("a link");
    }
    let sources = collect_sources(&mut vault);
    let files: Vec<(&str, i64)> = sources
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.size))
        .collect();
    assert_eq!(
        files,
        [
            (".brulion/comments/20261129-101200-ania-k3f9.md", 9),
            (
                ".brulion/dictionary.txt",
                "gęślą\njaźń\nzażółć\n".len() as i64
            ),
            ("a.md", 1)
        ]
    );
}

#[test]
fn a_notebook_without_a_settings_folder_has_only_its_files() {
    let dir = TempDir::new();
    let root = dir.file("Notatnik");
    write_file(&format!("{root}/a.md"), b"a");
    let mut vault = open_vault(&root, "");
    let paths: Vec<String> = collect_sources(&mut vault)
        .files
        .into_iter()
        .map(|f| f.path)
        .collect();
    assert_eq!(paths, ["a.md"]);
}

#[test]
fn folder_inside_notebook() {
    let dir = TempDir::new();
    let root = dir.file("Notatnik");
    std::fs::create_dir_all(format!("{root}/Podfolder")).expect("folders");
    assert!(is_inside_folder(&root, &root));
    assert!(is_inside_folder(&format!("{root}/Podfolder"), &root));
    assert!(is_inside_folder(&format!("{root}/Nie ma/Głęboko"), &root));
    assert!(!is_inside_folder(&dir.path(), &root));
    // Only a prefix of its name.
    assert!(!is_inside_folder(&format!("{root} 2"), &root));
    assert!(!is_inside_folder(&dir.file("Notatnik-kopie"), &root));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(format!("{root}/Podfolder"), dir.file("skrót")).expect("a link");
        assert!(is_inside_folder(&dir.file("skrót/x"), &root));
    }
}

#[test]
fn writable_folder() {
    let dir = TempDir::new();
    assert!(check_folder_writable(&dir.path()).is_ok());
    assert!(names_in(&dir.path()).is_empty());
    let error = check_folder_writable(&dir.file("brak")).expect_err("no such folder");
    assert!(!error.is_empty());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let locked = dir.file("tylko do odczytu");
        std::fs::create_dir_all(&locked).expect("a folder");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).expect("modes");
        let writable_anyway = std::fs::File::create(format!("{locked}/probe")).is_ok();
        if !writable_anyway {
            assert!(check_folder_writable(&locked).is_err());
        }
        let _ = std::fs::remove_file(format!("{locked}/probe"));
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).expect("modes");
    }
}
