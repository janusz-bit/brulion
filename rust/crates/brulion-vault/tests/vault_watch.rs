//! External changes (`tests/core/vault/tst_vault_watch.cpp`): rescan() diffing and the file
//! system watcher (echo suppression, renames, atomic replace by other programs, new folders,
//! config reloads). Files are changed "behind the vault's back" on the file system in memory, its
//! watcher's events delivered and the vault's timers fired by `Fixture::settle()` (the C++ tests'
//! event loop: QTRY_*, qWait).

mod common;

use brulion_vault::config::{VAULT_DICTIONARY_PATH, is_comment_path};
use brulion_vault::{ChangeSource, ChangeType, Timer, VaultFs, WriteOutcome};
use common::*;

fn disk_mtime(f: &Fixture, rel: &str) -> i64 {
    f.fs.metadata(&f.abs(rel))
        .and_then(|m| m.target)
        .map_or(0, |t| t.mtime_ms)
}

fn tail(list: Vec<String>, from: usize) -> Vec<String> {
    list.into_iter().skip(from).collect()
}

// ---- rescan ----------------------------------------------------------------------------------

#[test]
fn rescan_detects_changes_made_while_not_watching() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    f.write("b.md", "b");
    f.write("c.md", "c");
    f.write("img.png", b"\x01");
    assert!(f.open());
    assert_eq!(f.text("a.md"), "a");
    assert_eq!(f.text("c.md"), "c");
    f.write("a.md", "a2");
    f.touch("c.md"); // same content
    assert!(f.remove_behind("b.md"));
    f.write("d/nowy.md", "d");
    f.write("img.png", b"\x01\x02");
    assert!(f.fs.mkdir_p(&f.abs("pusty")));
    let changes = f.v().rescan();
    assert_eq!(
        sorted(short_changes(&changes)),
        strings(&[
            "create:d/nowy.md@external",
            "delete:b.md@external",
            "modify:a.md@external",
            "modify:img.png@external"
        ])
    );
    assert_eq!(f.reports(), 1);
    assert_eq!(f.changes(), short_changes(&changes));
    assert_eq!(f.folders(), strings(&["d", "pusty"]));
    assert_eq!(f.text("a.md"), "a2");
    assert_eq!(f.v().stat("c.md").unwrap().mtime, disk_mtime(&f, "c.md"));
    assert_eq!(f.history_contents("a.md"), strings(&["a"])); // replaced content kept
    assert_eq!(f.history_reasons("a.md"), strings(&["external"]));
    assert!(f.v().rescan().is_empty());
    assert_eq!(f.reports(), 1);
}

#[test]
fn rescan_drops_vanished_folders() {
    let mut f = Fixture::new();
    f.write("F/a.md", "a");
    assert!(f.open());
    assert!(f.fs.mkdir_p(&f.abs("E/pod")));
    assert!(f.v().rescan().is_empty()); // folders produce no changes
    assert_eq!(f.folders(), strings(&["E", "E/pod", "F"]));
    assert!(f.remove_behind("F"));
    assert!(f.remove_behind("E"));
    assert_eq!(
        short_changes(&f.v().rescan()),
        strings(&["delete:F/a.md@external"])
    );
    assert!(f.folders().is_empty());
}

#[test]
fn rescan_reports_modifications_of_unread_files() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    assert!(f.open());
    f.write("a.md", "b");
    assert_eq!(
        short_changes(&f.v().rescan()),
        strings(&["modify:a.md@external"])
    );
    assert!(f.v().history().unwrap().list("a.md").is_empty()); // the old content was never seen
}

#[test]
fn rescan_detects_renames() {
    let mut f = Fixture::new();
    f.write("a.md", "v0");
    f.write("zdjęcie.png", b"\x01\x02\x03"); // never read: matched by size + mtime
    assert!(f.open());
    assert!(f.v().write_text("a.md", "v1", ChangeSource::User));
    f.clear();
    assert!(f.rename_behind("a.md", "Przeniesione/ą.md"));
    assert!(f.rename_behind("zdjęcie.png", "assets/zdjęcie.png"));
    assert_eq!(
        sorted(short_changes(&f.v().rescan())),
        strings(&[
            "rename:a.md->Przeniesione/ą.md@external",
            "rename:zdjęcie.png->assets/zdjęcie.png@external"
        ])
    );
    assert!(f.v().exists("Przeniesione"));
    assert_eq!(f.text("Przeniesione/ą.md"), "v1");
    assert_eq!(f.history_contents("Przeniesione/ą.md"), strings(&["v0"]));
}

#[test]
fn rescan_rename_with_changed_content_is_delete_and_create() {
    let mut f = Fixture::new();
    f.write("a.md", "v0");
    assert!(f.open());
    assert_eq!(f.text("a.md"), "v0");
    assert!(f.rename_behind("a.md", "b.md"));
    f.write("b.md", "v1"); // same size, other content
    assert_eq!(
        sorted(short_changes(&f.v().rescan())),
        strings(&["create:b.md@external", "delete:a.md@external"])
    );
}

#[test]
fn rescan_detects_folder_renames() {
    let mut f = Fixture::new();
    f.write("F/a.md", "a");
    f.write("F/sub/b.md", "b");
    f.write("F/sub/pusty.md", "");
    f.write("F/też pusty.md", "");
    assert!(f.open());
    assert!(f.rename_behind("F", "G"));
    assert_eq!(
        sorted(short_changes(&f.v().rescan())),
        strings(&[
            "rename:F/a.md->G/a.md@external",
            "rename:F/sub/b.md->G/sub/b.md@external",
            "rename:F/sub/pusty.md->G/sub/pusty.md@external",
            "rename:F/też pusty.md->G/też pusty.md@external"
        ])
    );
    assert_eq!(f.folders(), strings(&["G", "G/sub"]));
}

#[test]
fn rescan_file_replaced_by_folder() {
    let mut f = Fixture::new();
    f.write("Szkic", "stary plik — zażółć");
    f.write("inne.md", "i");
    assert!(f.open());
    assert_eq!(f.text("Szkic"), "stary plik — zażółć");
    assert!(f.remove_behind("Szkic"));
    f.write("Szkic/nowy.md", "nowy");
    assert_eq!(
        sorted(short_changes(&f.v().rescan())),
        strings(&["create:Szkic/nowy.md@external", "delete:Szkic@external"])
    );
    assert_eq!(f.files(), strings(&["Szkic/nowy.md", "inne.md"]));
    assert_eq!(f.folders(), strings(&["Szkic"]));
    assert_eq!(f.history_reasons("Szkic"), strings(&["external"]));
    assert_eq!(
        f.history_contents("Szkic"),
        strings(&["stary plik — zażółć"])
    );
}

#[test]
fn rescan_folder_replaced_by_file() {
    let mut f = Fixture::new();
    f.write("Szkic/a.md", "a");
    f.write("Szkic/b/ć.md", "ć");
    f.write("inne.md", "i");
    assert!(f.open());
    assert!(f.remove_behind("Szkic"));
    f.write("Szkic", "teraz plik");
    assert_eq!(
        sorted(short_changes(&f.v().rescan())),
        strings(&[
            "create:Szkic@external",
            "delete:Szkic/a.md@external",
            "delete:Szkic/b/ć.md@external"
        ])
    );
    assert_eq!(f.files(), strings(&["Szkic", "inne.md"]));
    assert!(f.folders().is_empty());
}

#[test]
fn a_note_back_in_the_place_of_a_folder_is_written_before_the_watcher_tells_of_it() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    assert!(f.open());
    // Another program moves the note away and makes a folder of its name.
    assert!(f.remove_behind("a.md"));
    assert!(f.fs.mkdir_p(&f.abs("a.md")));
    f.v().rescan();
    assert_eq!(f.folders(), strings(&["a.md"]));
    assert!(!f.v().write_text("a.md", "b", ChangeSource::User));
    assert_eq!(f.v().error_string(), "Cannot write a.md: it is a folder");
    // The note is back, and no event told so yet.
    assert!(f.remove_behind("a.md"));
    f.write("a.md", "a");
    assert!(
        f.v().write_text("a.md", "b", ChangeSource::User),
        "{}",
        f.v().error_string()
    );
    assert_eq!(f.text("a.md"), "b");
    assert!(f.folders().is_empty());
}

#[test]
fn rescan_distinct_case_variants() {
    let mut f = Fixture::new();
    f.write("A.md", "duże");
    assert!(f.open());
    assert!(f.remove_behind("A.md"));
    f.write("a.md", "małe");
    assert_eq!(
        sorted(short_changes(&f.v().rescan())),
        strings(&["create:a.md@external", "delete:A.md@external"])
    );
}

#[test]
fn rescan_takes_in_config_changes() {
    let mut f = Fixture::new();
    assert!(f.open());
    f.write(".brulion/config.json", r#"{"journalsFolder":"Dni"}"#);
    f.write(".brulion/inne.json", "{}");
    f.write(".brulion/dictionary.txt", "kot\n");
    assert_eq!(
        sorted(short_changes(&f.v().rescan())),
        strings(&[
            "create:.brulion/config.json@external",
            "create:.brulion/dictionary.txt@external"
        ])
    );
    assert_eq!(f.v().config().journals_folder, "Dni");
    assert_eq!(f.config_changed_count(), 1);
}

#[test]
fn comments_are_tracked_the_rest_of_the_settings_folder_is_not() {
    let mut f = Fixture::new();
    assert!(f.open());
    f.write(
        ".brulion/comments/20261129-101200-ania-k3f9.md",
        "---\nnote: Plan.md\n---\nCzy parter?\n",
    );
    f.write(".brulion/comments/notatka.txt", "x");
    f.write(".brulion/comments/głębiej/a.md", "x");
    f.write(".brulion/stan.md", "x");
    assert_eq!(
        sorted(short_changes(&f.v().rescan())),
        strings(&["create:.brulion/comments/20261129-101200-ania-k3f9.md@external"])
    );
    assert!(
        f.v()
            .exists(".brulion/comments/20261129-101200-ania-k3f9.md")
    );
    assert!(
        f.v()
            .files()
            .iter()
            .all(|s| !s.path.starts_with(".brulion"))
    ); // never a page
    assert!(is_comment_path(".brulion/comments"));
    assert!(is_comment_path(".brulion/comments/a.md"));
    assert!(!is_comment_path(".brulion/comments/a.txt"));
    assert!(!is_comment_path(".brulion/comments/x/a.md"));
    assert!(!is_comment_path(".brulion/a.md"));
    assert!(!is_comment_path("comments/a.md"));
}

#[test]
fn a_missing_vault_folder_is_not_a_mass_deletion() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    f.write("b.md", "b");
    assert!(f.open());
    let root = f.root();
    let away = format!("{root}-odmontowany");
    assert!(f.fs.rename(&root, &away));
    assert!(f.v().rescan().is_empty());
    assert_eq!(
        f.v().scan_status().state,
        brulion_vault::ScanState::RootMissing
    );
    assert_eq!(f.files(), strings(&["a.md", "b.md"]));
    assert!(f.fs.rename(&away, &root));
    assert!(f.v().rescan().is_empty());
    assert!(f.v().scan_status().is_ok());
    assert_eq!(f.reports(), 0);
}

#[test]
fn reading_a_changed_file_schedules_a_check() {
    let mut f = Fixture::new();
    f.write("a.md", "v0");
    assert!(f.open());
    assert_eq!(f.text("a.md"), "v0");
    f.write("a.md", "v1 zmieniona");
    assert_eq!(f.text("a.md"), "v1 zmieniona");
    assert_eq!(f.reports(), 0); // never synchronously from a read
    f.settle();
    assert_eq!(f.changes(), strings(&["modify:a.md@external"]));
    assert_eq!(f.history_contents("a.md"), strings(&["v0"]));
}

#[test]
fn reading_an_unknown_file_reports_it() {
    let mut f = Fixture::new();
    assert!(f.open());
    f.write("nowy.md", "nowy");
    assert_eq!(f.text("nowy.md"), "nowy");
    f.v().process_pending_events();
    assert_eq!(f.changes(), strings(&["create:nowy.md@external"]));
}

#[test]
fn periodic_rescan() {
    let mut f = Fixture::new();
    assert!(f.open());
    f.v().set_rescan_interval(20);
    assert_eq!(f.rescan_timer(), Some(20));
    f.write("x.md", "x");
    f.v().on_timer(Timer::Rescan);
    assert_eq!(f.changes(), strings(&["create:x.md@external"]));
    f.v().set_rescan_interval(0);
    assert_eq!(f.rescan_timer(), None);
}

// ---- watching --------------------------------------------------------------------------------

#[test]
fn watcher_reports_external_changes() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    f.write("b.md", "b");
    assert!(f.open());
    assert_eq!(f.text("a.md"), "a");
    f.v().start_watching();
    assert!(f.v().is_watching());
    f.write("new.md", "nowa");
    f.write("a.md", "a zmieniona");
    assert!(f.remove_behind("b.md"));
    f.settle();
    assert_eq!(
        sorted(f.changes()),
        strings(&[
            "create:new.md@external",
            "delete:b.md@external",
            "modify:a.md@external"
        ])
    );
    assert_eq!(f.text("a.md"), "a zmieniona");
    assert!(!f.v().exists("b.md"));
    f.v().stop_watching();
    assert!(!f.v().is_watching());
    f.write("c.md", "c");
    f.wait(200);
    assert_eq!(f.changes().len(), 3);
}

#[test]
fn watcher_suppresses_echoes_of_own_changes() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    f.write("F/x.md", "x");
    assert!(f.open());
    // Open in editors: rewritten in place below (other files are seen through their folders).
    f.v().watch_file_itself("a.md");
    f.v().watch_file_itself("F/x.md");
    f.v().start_watching();
    let u = ChangeSource::User;
    assert!(f.v().write_text("a.md", "moja zmiana", u));
    assert!(f.v().write_text("b.md", "nowy", u));
    assert!(f.v().write_binary("img.png", b"\x01", u));
    assert!(f.v().rename("b.md", "c.md", u));
    assert!(f.v().rename("F", "G", u));
    assert!(f.v().remove("c.md", u));
    let mut config = f.v().config().clone();
    config.journals_folder = "Dziennik".to_string();
    assert!(f.v().save_config(&config));
    assert!(f.v().create_folder("Nowy folder"));
    let own = f.changes();
    assert_eq!(own.len(), 7, "{own:?}");
    f.wait(300); // let every watcher echo arrive
    f.v().process_pending_events();
    assert_eq!(f.changes(), own);
    // The watches are still alive afterwards (F/x.md's moved along with its folder).
    f.write("a.md", "z zewnątrz");
    f.write("G/x.md", "x2");
    f.write("Nowy folder/y.md", "y");
    f.settle();
    assert_eq!(
        sorted(tail(f.changes(), own.len())),
        strings(&[
            "create:Nowy folder/y.md@external",
            "modify:G/x.md@external",
            "modify:a.md@external"
        ])
    );
}

// The echo of an own save: no External change, and no folder listed for it — the folder is still
// at the modification time the save left it at (whatever else it holds).
#[test]
fn own_save_echo_lists_nothing() {
    for path in [
        "Notatka źdźbło.md",
        "Dziennik/2026-11-18.md",
        "Projekty/Dom/łazienka.md",
    ] {
        let mut f = Fixture::new();
        let folder = match path.rfind('/') {
            Some(i) => format!("{}/", &path[..i]),
            None => String::new(),
        };
        f.write(path, "- start\n");
        for i in 0..30 {
            f.write(&format!("{folder}inna {i} ąę.md"), "- inna\n");
        }
        assert!(f.open());
        f.v().start_watching();
        let mut content = f.text(path);
        for i in 0..5 {
            f.wait(20); // a later clock tick than the listing
            let listed = f.v().listed_folders();
            let next = format!("{content}- zapis {i} źdźbło\n");
            assert_eq!(
                f.v()
                    .write_text_if_unchanged(path, &next, &content, ChangeSource::User),
                WriteOutcome::Written
            );
            content = next;
            f.wait(200); // the echo arrives and is handled
            f.v().process_pending_events();
            assert_eq!(
                f.v().listed_folders(),
                listed,
                "{path}: save {i} listed a folder"
            );
        }
        let all = f.collected();
        assert_eq!(all.len(), 5);
        for change in &all {
            assert_eq!(short_change(change), format!("modify:{path}@user"));
        }
        assert_eq!(f.read(path), content.as_bytes());
    }
}

// What another program does in the folder of an own save, right after it or just before it (still
// unseen), is reported: the folder's modification time is not the one the save left.
#[test]
fn other_programs_next_to_an_own_save_are_seen() {
    let rows = [
        ("created after", "create:Wspólny/nowa ź.md@external"),
        ("deleted after", "delete:Wspólny/b.md@external"),
        (
            "renamed after",
            "rename:Wspólny/b.md->Wspólny/bę.md@external",
        ),
        ("replaced after", "modify:Wspólny/c.md@external"),
        ("created before", "create:Wspólny/nowa ź.md@external"),
        ("created before, seen", "create:Wspólny/nowa ź.md@external"),
    ];
    for (kind, expected) in rows {
        let mut f = Fixture::new();
        f.write("Wspólny/a.md", "- moja\n");
        f.write("Wspólny/b.md", "- b\n");
        f.write("Wspólny/c.md", "- c\n");
        assert!(f.open());
        f.v().set_watch_delay(300);
        f.v().start_watching();
        f.wait(20);
        let other = |f: &mut Fixture| {
            if kind.starts_with("created") {
                assert!(f.create_plain("Wspólny/nowa ź.md", "- obca\n"));
            } else if kind.starts_with("deleted") {
                assert!(f.remove_behind("Wspólny/b.md"));
            } else if kind.starts_with("renamed") {
                assert!(f.rename_behind("Wspólny/b.md", "Wspólny/bę.md"));
            } else {
                f.write("Wspólny/.syncthing.c.md.tmp", "- c z innego urządzenia\n");
                assert!(f.replace_behind("Wspólny/.syncthing.c.md.tmp", "Wspólny/c.md"));
            }
        };
        let before = kind.ends_with("before") || kind.ends_with("seen");
        if before {
            other(&mut f);
            if kind.ends_with("seen") {
                // The watcher's event is queued (the batch waits 300 ms).
                f.deliver();
            }
        }
        f.fs.advance_ns(20_000_000); // another clock tick
        assert_eq!(
            f.v().write_text_if_unchanged(
                "Wspólny/a.md",
                "- moja\n- dalej\n",
                "- moja\n",
                ChangeSource::User
            ),
            WriteOutcome::Written
        );
        if !before {
            f.fs.advance_ns(20_000_000);
            other(&mut f);
        }
        f.settle();
        assert_eq!(tail(f.changes(), 1), strings(&[expected]), "{kind}");
        assert_eq!(f.changes()[0], "modify:Wspólny/a.md@user", "{kind}");
    }
}

#[test]
fn watcher_ignores_touches() {
    let mut f = Fixture::new();
    f.write("a.md", "same");
    assert!(f.open());
    assert_eq!(f.text("a.md"), "same");
    f.v().watch_file_itself("a.md"); // open in an editor: a new modification time alone is seen
    f.v().start_watching();
    f.touch("a.md");
    let mtime = disk_mtime(&f, "a.md");
    f.settle();
    assert_eq!(f.v().stat("a.md").unwrap().mtime, mtime);
    assert!(f.changes().is_empty());
}

#[test]
fn watcher_snapshots_replaced_and_deleted_content() {
    let mut f = Fixture::new();
    f.write("a.md", "moja wersja");
    f.write("b.md", "do usunięcia");
    assert!(f.open());
    assert_eq!(f.text("a.md"), "moja wersja");
    assert_eq!(f.text("b.md"), "do usunięcia");
    f.v().start_watching();
    f.write("a.md", "wersja z Syncthinga");
    assert!(f.remove_behind("b.md"));
    f.settle();
    assert_eq!(f.changes().len(), 2);
    assert_eq!(f.history_reasons("a.md"), strings(&["external"]));
    assert_eq!(f.history_contents("a.md"), strings(&["moja wersja"]));
    assert_eq!(f.history_contents("b.md"), strings(&["do usunięcia"]));
}

#[test]
fn watcher_detects_renames() {
    let mut f = Fixture::new();
    f.write("a.md", "v0");
    assert!(f.open());
    assert!(f.v().write_text("a.md", "v1", ChangeSource::User));
    f.v().watch_file_itself("a.md"); // open in an editor
    f.v().start_watching();
    assert!(f.rename_behind("a.md", "Przeniesione/ą.md"));
    f.settle();
    assert_eq!(
        tail(f.changes(), 1),
        strings(&["rename:a.md->Przeniesione/ą.md@external"])
    );
    assert_eq!(f.history_contents("Przeniesione/ą.md"), strings(&["v0"]));
    assert!(f.v().exists("Przeniesione"));
    // The moved file is watched under its new name.
    f.write("Przeniesione/ą.md", "v2 z zewnątrz");
    f.settle();
    assert_eq!(
        tail(f.changes(), 2),
        strings(&["modify:Przeniesione/ą.md@external"])
    );
    assert!(f.watched_rel().contains(&"Przeniesione/ą.md".to_string()));
}

#[test]
fn watcher_detects_folder_renames() {
    let mut f = Fixture::new();
    f.write("F/a.md", "a");
    f.write("F/sub/b.md", "b");
    assert!(f.open());
    f.v().start_watching();
    assert!(f.rename_behind("F", "G"));
    f.settle();
    assert_eq!(
        sorted(f.changes()),
        strings(&[
            "rename:F/a.md->G/a.md@external",
            "rename:F/sub/b.md->G/sub/b.md@external"
        ])
    );
    assert_eq!(f.folders(), strings(&["G", "G/sub"]));
    f.write("G/sub/c.md", "c");
    f.settle();
    assert_eq!(
        tail(f.changes(), 2),
        strings(&["create:G/sub/c.md@external"])
    );
}

#[test]
fn watcher_scans_and_watches_new_folders() {
    let mut f = Fixture::new();
    assert!(f.open());
    f.v().start_watching();
    f.write("Nowy/a.md", "a");
    f.write("Nowy/Głęboki/b.md", "b");
    f.settle();
    assert_eq!(
        sorted(f.changes()),
        strings(&[
            "create:Nowy/Głęboki/b.md@external",
            "create:Nowy/a.md@external"
        ])
    );
    assert_eq!(f.folders(), strings(&["Nowy", "Nowy/Głęboki"]));
    // Syncthing writes a temporary file and renames it over the note.
    f.write("Nowy/.syncthing.a.md.tmp", "a zmieniona");
    assert!(f.replace_behind("Nowy/.syncthing.a.md.tmp", "Nowy/a.md"));
    f.write("Nowy/Głęboki/c.md", "c");
    f.settle();
    assert_eq!(
        sorted(tail(f.changes(), 2)),
        strings(&[
            "create:Nowy/Głęboki/c.md@external",
            "modify:Nowy/a.md@external"
        ])
    );
}

#[test]
fn watcher_follows_atomic_replaces() {
    // Editors and Syncthing write a temporary file and rename it over the note.
    let mut f = Fixture::new();
    f.write("a.md", "v0");
    assert!(f.open());
    assert_eq!(f.text("a.md"), "v0");
    f.v().start_watching();
    for i in 1..=3usize {
        f.write("~syncthing~a.md.tmp", format!("wersja {i}"));
        assert!(f.replace_behind("~syncthing~a.md.tmp", "a.md"));
        f.settle();
        assert_eq!(f.changes().len(), i);
        assert_eq!(f.changes().last().unwrap(), "modify:a.md@external");
        assert_eq!(f.text("a.md"), format!("wersja {i}"));
    }
    assert_eq!(
        f.history_contents("a.md"),
        strings(&["wersja 2", "wersja 1", "v0"])
    );
}

#[test]
fn watcher_reloads_the_config_and_ignores_ignored_paths() {
    let mut f = Fixture::new();
    assert!(f.open());
    f.v().start_watching();
    f.write(".brulion/config.json", r#"{"journalsFolder":"Dni"}"#);
    f.settle();
    assert_eq!(f.v().config().journals_folder, "Dni");
    f.write(".obsidian/workspace.json", "{}");
    f.write("~syncthing~x.md.tmp", "tmp");
    f.write(".brulion/config.json", r#"{"journalsFolder":"Dziennik"}"#);
    f.settle();
    assert_eq!(f.v().config().journals_folder, "Dziennik");
    assert!(f.remove_behind(".brulion/config.json"));
    f.settle();
    assert_eq!(f.v().config().journals_folder, "journals");
    assert_eq!(
        f.changes(),
        strings(&[
            "create:.brulion/config.json@external",
            "modify:.brulion/config.json@external",
            "delete:.brulion/config.json@external"
        ])
    );
    assert_eq!(f.config_changed_count(), 3);
}

/// The notebook's personal dictionary is tracked like its settings: never listed among the notes
/// and attachments, but read, written and reported.
#[test]
fn watcher_reports_the_personal_dictionary() {
    let mut f = Fixture::new();
    f.write(VAULT_DICTIONARY_PATH, "kot\n");
    assert!(f.open());
    assert!(f.v().exists(VAULT_DICTIONARY_PATH));
    assert!(!f.files().contains(&VAULT_DICTIONARY_PATH.to_string()));
    assert_eq!(f.text(VAULT_DICTIONARY_PATH), "kot\n");
    f.v().start_watching();
    f.write(VAULT_DICTIONARY_PATH, "kot\nżółw\n");
    f.settle();
    assert_eq!(
        f.changes(),
        strings(&["modify:.brulion/dictionary.txt@external"])
    );
    assert_eq!(f.text(VAULT_DICTIONARY_PATH), "kot\nżółw\n");
    assert!(f.remove_behind(VAULT_DICTIONARY_PATH));
    f.settle();
    assert_eq!(f.changes().len(), 2);
    assert_eq!(
        f.changes().last().unwrap(),
        "delete:.brulion/dictionary.txt@external"
    );
    assert!(
        f.v()
            .write_text(VAULT_DICTIONARY_PATH, "Łódź\n", ChangeSource::User)
    );
    assert_eq!(
        f.changes().last().unwrap(),
        "create:.brulion/dictionary.txt@user"
    );
}

#[test]
fn watcher_compares_binary_files_by_stat() {
    let mut f = Fixture::new();
    f.write("img.png", b"\x01");
    assert!(f.open());
    f.v().start_watching();
    f.write("img.png.part", b"\x01\x02"); // a download, renamed into place when complete
    assert!(f.replace_behind("img.png.part", "img.png"));
    f.settle();
    assert_eq!(f.changes(), strings(&["modify:img.png@external"]));
}

#[test]
fn own_writes_racing_with_events_are_never_external() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    assert!(f.open());
    f.v().start_watching();
    for i in 0..10 {
        assert!(
            f.v()
                .write_text("a.md", &format!("pisanie {i}"), ChangeSource::User)
        );
        if i % 2 == 0 {
            f.wait(5); // let some events through in between
        } else {
            f.deliver(); // … and leave some queued
        }
    }
    f.wait(200);
    f.v().process_pending_events();
    let all = f.collected();
    assert_eq!(all.len(), 10);
    assert!(all.iter().all(|c| c.source == ChangeSource::User));
    assert_eq!(f.read("a.md"), b"pisanie 9");
}

#[test]
fn many_new_folders_in_one_batch() {
    // Syncthing's first sync: the watcher reports only the new top-level folders.
    let mut f = Fixture::new();
    assert!(f.open());
    f.v().start_watching();
    for i in 0..20 {
        f.write(
            &format!("Folder {i}/Notatka ż {i}.md"),
            format!("treść {i}"),
        );
    }
    f.settle();
    assert_eq!(f.files().len(), 20);
    let all = f.collected();
    assert_eq!(all.len(), 20);
    for change in &all {
        assert_eq!(change.kind, ChangeType::Created);
        assert_eq!(change.source, ChangeSource::External);
    }
}

#[test]
fn folders_deleted_by_other_programs() {
    let mut f = Fixture::new();
    f.write("Projekt/Etap/a.md", "a");
    f.write("Projekt/b.md", "b");
    f.write("Inne/c.md", "c");
    assert!(f.open());
    f.v().start_watching();
    assert!(f.remove_behind("Projekt"));
    assert!(f.remove_behind("Inne/c.md")); // emptied, but still on disk
    f.settle();
    assert_eq!(
        sorted(f.changes()),
        strings(&[
            "delete:Inne/c.md@external",
            "delete:Projekt/Etap/a.md@external",
            "delete:Projekt/b.md@external"
        ])
    );
    assert_eq!(f.folders(), strings(&["Inne"]));
}

#[test]
fn start_watching_is_idempotent_and_survives_reopen() {
    let mut f = Fixture::new();
    assert!(f.open());
    f.v().start_watching();
    f.v().start_watching();
    assert!(f.v().is_watching());
    assert!(f.v().open().is_ok());
    assert!(f.v().is_watching());
    f.write("po.md", "po");
    f.settle();
    assert_eq!(f.changes(), strings(&["create:po.md@external"]));
}

// ---- what is watched: folders, the config file and the files open in editors -----------------

#[test]
fn watches_folders_and_open_files_not_every_file() {
    let mut f = Fixture::new();
    for i in 0..150 {
        f.write(&format!("Strony {}/Notatka ż {i}.md", i % 3), "treść");
    }
    f.write(".brulion/config.json", "{}");
    assert!(f.open());
    f.v().watch_file_itself("Strony 0/Notatka ż 0.md"); // before watching: kept for later
    f.v().start_watching();
    let folders = strings(&["", ".brulion", "Strony 0", "Strony 1", "Strony 2"]);
    assert_eq!(
        f.watched_rel(),
        [
            folders.clone(),
            strings(&[".brulion/config.json", "Strony 0/Notatka ż 0.md"])
        ]
        .concat()
    );
    let max = brulion_vault::Vault::max_watched_files();
    assert!((16..1000).contains(&max));
    let mut named = Vec::new();
    for i in 0..max + 20 {
        let path = format!("Strony {}/Notatka ż {i}.md", i % 3);
        f.v().watch_file_itself(&path);
        named.push(path);
    }
    let mut expected: Vec<String> = named[named.len() - max..].to_vec();
    expected.push(".brulion/config.json".to_string());
    brulion_vault::sort_paths(&mut expected);
    assert_eq!(f.watched_rel(), [folders.clone(), expected].concat());
    // Naming a file again makes it the most recent; unwatch_file() lets it go.
    let oldest = named[20].clone();
    f.v().watch_file_itself(&oldest); // the oldest still watched
    f.v().watch_file_itself("Strony 2/Notatka ż 149.md");
    assert!(f.watched_rel().contains(&oldest));
    assert!(!f.watched_rel().contains(&named[21]));
    f.v().unwatch_file(&oldest);
    assert!(!f.watched_rel().contains(&oldest));
    f.v().unwatch_file(".brulion/config.json"); // the config file stays watched
    assert!(
        f.watched_rel()
            .contains(&".brulion/config.json".to_string())
    );
    // Kept across a reopen; nothing when not watching.
    let before = f.watched_rel();
    assert!(f.v().open().is_ok());
    assert_eq!(f.watched_rel(), before);
    f.v().stop_watching();
    assert!(f.v().watched_paths().is_empty());
    f.v().start_watching();
    assert_eq!(f.watched_rel(), before);
}

#[test]
fn in_place_rewrite_of_an_open_file_is_reported_at_once() {
    let mut f = Fixture::new();
    f.write("Otwarta.md", "- pierwsza wersja\n");
    assert!(f.open());
    assert_eq!(f.text("Otwarta.md"), "- pierwsza wersja\n");
    f.v().watch_file_itself("Otwarta.md");
    f.v().start_watching();
    assert!(f.rewrite_in_place("Otwarta.md", "- druga wersja, zapisana w miejscu\n"));
    f.settle();
    assert_eq!(f.changes(), strings(&["modify:Otwarta.md@external"]));
    assert_eq!(f.text("Otwarta.md"), "- druga wersja, zapisana w miejscu\n");
    assert_eq!(
        f.history_contents("Otwarta.md"),
        strings(&["- pierwsza wersja\n"])
    );
    // Saved atomically (a new file renamed over it), then in place again: the watch follows.
    assert!(f.create_plain(".syncthing.Otwarta.md.tmp", "- trzecia\n"));
    assert!(f.replace_behind(".syncthing.Otwarta.md.tmp", "Otwarta.md"));
    f.settle();
    assert_eq!(f.changes().len(), 2);
    assert_eq!(f.changes().last().unwrap(), "modify:Otwarta.md@external");
    assert!(f.rewrite_in_place("Otwarta.md", "- czwarta, znowu w miejscu\n"));
    f.settle();
    assert_eq!(f.changes().len(), 3);
    assert_eq!(f.changes().last().unwrap(), "modify:Otwarta.md@external");
    assert_eq!(f.text("Otwarta.md"), "- czwarta, znowu w miejscu\n");
    // Our own saves keep it watched too (an own write replaces the file).
    assert!(
        f.v()
            .write_text("Otwarta.md", "- moja wersja\n", ChangeSource::User)
    );
    assert!(f.rewrite_in_place("Otwarta.md", "- piąta, w miejscu po naszym zapisie\n"));
    f.settle();
    assert_eq!(f.changes().len(), 5);
    assert_eq!(
        tail(f.changes(), 3),
        strings(&["modify:Otwarta.md@user", "modify:Otwarta.md@external"])
    );
    // Saved by us, the echo handled, then rewritten in place. (The C++'s variant with the old file
    // still open in another program is about inodes: the file system in memory watches paths.)
    assert!(
        f.v()
            .write_text("Otwarta.md", "- szósta, nasza\n", ChangeSource::User)
    );
    f.wait(150);
    f.v().process_pending_events();
    assert_eq!(f.changes().len(), 6);
    assert!(f.rewrite_in_place(
        "Otwarta.md",
        "- siódma, w miejscu, gdy stary plik jest otwarty\n"
    ));
    f.settle();
    assert_eq!(f.changes().len(), 7);
    assert_eq!(f.changes().last().unwrap(), "modify:Otwarta.md@external");
}

#[test]
fn watch_follows_renames_and_files_that_appear_later() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    assert!(f.open());
    f.v().start_watching();
    f.v().watch_file_itself("a.md");
    f.v().watch_file_itself("Nowe/jeszcze nie ma.md"); // an editor on a page not created yet
    // Renamed by the vault: watched under the new name.
    assert!(f.v().rename("a.md", "Folder/b.md", ChangeSource::User));
    assert!(
        f.watched_rel().contains(&"Folder/b.md".to_string()),
        "{:?}",
        f.watched_rel()
    );
    assert!(
        !f.watched_rel().contains(&"a.md".to_string()),
        "{:?}",
        f.watched_rel()
    );
    // Renamed by another program: found through the folders, watched under the new name.
    assert!(f.rename_behind("Folder/b.md", "Inny/c.md"));
    f.settle();
    assert_eq!(
        tail(f.changes(), 1),
        strings(&["rename:Folder/b.md->Inny/c.md@external"])
    );
    assert!(f.watched_rel().contains(&"Inny/c.md".to_string()));
    assert!(f.rewrite_in_place("Inny/c.md", "c zapisane w miejscu"));
    f.settle();
    assert_eq!(
        tail(f.changes(), 2),
        strings(&["modify:Inny/c.md@external"])
    );
    // A watched path that appears later is watched from then on.
    assert!(f.create_plain("Nowe/jeszcze nie ma.md", "już jest"));
    f.settle();
    assert_eq!(
        tail(f.changes(), 3),
        strings(&["create:Nowe/jeszcze nie ma.md@external"])
    );
    assert!(
        f.watched_rel()
            .contains(&"Nowe/jeszcze nie ma.md".to_string())
    );
    assert!(f.rewrite_in_place("Nowe/jeszcze nie ma.md", "już jest i się zmienia"));
    f.settle();
    assert_eq!(
        tail(f.changes(), 4),
        strings(&["modify:Nowe/jeszcze nie ma.md@external"])
    );
}

#[test]
fn plain_programs_are_seen_through_the_folders() {
    let mut f = Fixture::new();
    f.write("Zamknięta.md", "- stara treść\n");
    f.write("Do usunięcia.md", "x");
    f.write("Stary folder/w środku.md", "y");
    f.write("Przenoszona.md", "z");
    assert!(f.open());
    assert_eq!(f.text("Zamknięta.md"), "- stara treść\n");
    f.v().start_watching();
    assert!(f.create_plain("Nowy/Głęboki/Najgłębszy/notatka.md", "- nowa\n"));
    f.settle();
    assert_eq!(
        f.changes(),
        strings(&["create:Nowy/Głęboki/Najgłębszy/notatka.md@external"])
    );
    assert_eq!(
        f.folders(),
        strings(&[
            "Nowy",
            "Nowy/Głęboki",
            "Nowy/Głęboki/Najgłębszy",
            "Stary folder"
        ])
    );
    // The new folders are watched now.
    assert!(f.create_plain("Nowy/Głęboki/Najgłębszy/druga.md", "- druga\n"));
    f.settle();
    assert_eq!(
        tail(f.changes(), 1),
        strings(&["create:Nowy/Głęboki/Najgłębszy/druga.md@external"])
    );
    // Syncthing: a temporary file renamed over a note nobody has open.
    assert!(f.create_plain(".syncthing.Zamknięta.md.tmp", "- nowa treść z telefonu\n"));
    assert!(f.replace_behind(".syncthing.Zamknięta.md.tmp", "Zamknięta.md"));
    f.settle();
    assert_eq!(
        tail(f.changes(), 2),
        strings(&["modify:Zamknięta.md@external"])
    );
    assert_eq!(
        f.history_contents("Zamknięta.md"),
        strings(&["- stara treść\n"])
    );
    // Renames, deletions of files and folders.
    assert!(f.rename_behind("Przenoszona.md", "Nowy/Przeniesiona.md"));
    f.settle();
    assert_eq!(
        tail(f.changes(), 3),
        strings(&["rename:Przenoszona.md->Nowy/Przeniesiona.md@external"])
    );
    assert!(f.remove_behind("Do usunięcia.md"));
    assert!(f.remove_behind("Stary folder"));
    f.settle();
    assert_eq!(
        sorted(tail(f.changes(), 4)),
        strings(&[
            "delete:Do usunięcia.md@external",
            "delete:Stary folder/w środku.md@external"
        ])
    );
    assert!(!f.folders().contains(&"Stary folder".to_string()));
}

#[test]
fn in_place_rewrites_of_other_files_are_found_by_rescan() {
    let mut f = Fixture::new();
    f.write("Zamknięta.md", "- moja\n");
    f.write("Druga.md", "- druga\n");
    assert!(f.open());
    assert_eq!(f.text("Zamknięta.md"), "- moja\n");
    f.v().start_watching();
    assert!(f.rewrite_in_place("Zamknięta.md", "- zmieniona w miejscu przez inny program\n"));
    assert!(f.rewrite_in_place("Druga.md", "- druga, zmieniona\n"));
    f.wait(100);
    assert!(f.changes().is_empty()); // (no watch sees an in-place rewrite of a closed note)
    f.v().rescan();
    assert_eq!(
        sorted(f.changes()),
        strings(&["modify:Druga.md@external", "modify:Zamknięta.md@external"])
    );
    assert_eq!(f.history_contents("Zamknięta.md"), strings(&["- moja\n"]));
    // Before writing, the vault looks at the file: an unseen change is taken in, never lost.
    assert!(f.rewrite_in_place("Druga.md", "- druga, zmieniona znowu w miejscu\n"));
    assert!(
        f.v()
            .write_text("Druga.md", "- druga, nasza wersja\n", ChangeSource::User)
    );
    assert_eq!(
        tail(f.changes(), 2),
        strings(&["modify:Druga.md@external", "modify:Druga.md@user"])
    );
    assert_eq!(
        f.history_contents("Druga.md")[0],
        "- druga, zmieniona znowu w miejscu\n"
    );
}

#[test]
fn many_files_few_watches() {
    let mut f = Fixture::new();
    for i in 0..2000 {
        f.write(&format!("Dziennik {}/2026-{i}.md", i % 4), "- dzień");
    }
    assert!(f.open());
    f.v().start_watching();
    assert_eq!(f.v().watched_paths().len(), 1 + 4);
    assert!(f.create_plain("Dziennik 3/nowy.md", "- nowy"));
    f.settle();
    assert_eq!(
        f.changes(),
        strings(&["create:Dziennik 3/nowy.md@external"])
    );
    assert_eq!(f.v().watched_paths().len(), 1 + 4);
}

#[test]
fn watch_delay_coalesces_events() {
    let mut f = Fixture::new();
    assert!(f.open());
    f.v().set_watch_delay(300);
    f.v().start_watching();
    f.write("a.md", "a");
    f.deliver(); // the batch starts its 300 ms
    f.fs.advance_ns(50_000_000);
    f.write("b.md", "b");
    f.settle();
    assert_eq!(f.changes().len(), 2);
    assert_eq!(f.reports(), 1); // one batch
    // The batch timer was asked for with the delay.
    let mut f = Fixture::new();
    assert!(f.open());
    f.v().set_watch_delay(300);
    f.v().start_watching();
    f.write("a.md", "a");
    f.deliver();
    f.pump();
    assert!(f.events.contains(&brulion_vault::VaultEvent::StartTimer {
        timer: Timer::Batch,
        ms: 300
    }));
}

// ---- property: batches and rescans leave what a fresh open lists ----------------------------

mod props {
    use super::*;
    use proptest::prelude::*;

    #[derive(Debug, Clone)]
    enum Op {
        Write(u8, u8),
        Remove(u8),
        Rename(u8, u8),
        MakeFolder(u8),
        RemoveFolder(u8),
        Settle,
    }

    fn name(i: u8) -> String {
        let folders = ["", "Dziennik/", "Projekty/Dom/", "Łąki/"];
        let names = ["a.md", "żółw.md", "b.png", "Zadania ść.md"];
        format!("{}{}", folders[(i as usize / 4) % 4], names[i as usize % 4])
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            4 => (0u8..16, 0u8..4).prop_map(|(a, b)| Op::Write(a, b)),
            2 => (0u8..16).prop_map(Op::Remove),
            2 => (0u8..16, 0u8..16).prop_map(|(a, b)| Op::Rename(a, b)),
            1 => (0u8..4).prop_map(Op::MakeFolder),
            1 => (0u8..4).prop_map(Op::RemoveFolder),
            2 => Just(Op::Settle),
        ]
    }

    fn apply(f: &mut Fixture, op: &Op) {
        let folders = ["Dziennik", "Projekty/Dom", "Łąki", "Puste ąę"];
        match op {
            Op::Write(a, b) => {
                let _ =
                    f.fs.write_file(&f.abs(&name(*a)), format!("treść {b}").as_bytes(), None);
                if f.fs
                    .metadata(&brulion_vault::util::parent_dir(&f.abs(&name(*a))))
                    .is_none()
                {
                    f.fs.mkdir_p(&brulion_vault::util::parent_dir(&f.abs(&name(*a))));
                    let _ =
                        f.fs.write_file(&f.abs(&name(*a)), format!("treść {b}").as_bytes(), None);
                }
            }
            Op::Remove(a) => {
                let _ = f.fs.remove_file(&f.abs(&name(*a)));
            }
            Op::Rename(a, b) => {
                let _ = f.fs.replace(&f.abs(&name(*a)), &f.abs(&name(*b)));
            }
            Op::MakeFolder(a) => {
                f.fs.mkdir_p(&f.abs(folders[*a as usize]));
            }
            Op::RemoveFolder(a) => {
                let _ = f.fs.remove_dir_all(&f.abs(folders[*a as usize]));
            }
            Op::Settle => f.settle(),
        }
    }

    fn fresh(f: &Fixture) -> (Vec<String>, Vec<String>) {
        let mut v = brulion_vault::Vault::new(
            &f.root(),
            "",
            std::sync::Arc::new(f.fs.clone()),
            f.clock.clone(),
        );
        v.open().unwrap();
        (stat_paths(&v.files()), stat_paths(&v.folders()))
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// Whatever other programs do while the vault watches, its batches end where a fresh open
        /// of the folder starts.
        #[test]
        fn batches_end_where_a_fresh_open_starts(ops in proptest::collection::vec(op(), 1..40)) {
            let mut f = Fixture::new();
            f.write("Dziennik/a.md", "start");
            prop_assert!(f.open());
            f.v().start_watching();
            for op in &ops {
                apply(&mut f, op);
            }
            f.settle();
            let (files, folders) = fresh(&f);
            prop_assert_eq!(stat_paths(&f.v().files()), files);
            prop_assert_eq!(stat_paths(&f.v().folders()), folders);
            prop_assert!(f.v().rescan().is_empty());
        }

        /// The same without a watcher: one rescan takes it all in.
        #[test]
        fn a_rescan_ends_where_a_fresh_open_starts(ops in proptest::collection::vec(op(), 1..40)) {
            let mut f = Fixture::new();
            f.write("Dziennik/a.md", "start");
            prop_assert!(f.open());
            for op in &ops {
                apply(&mut f, op);
            }
            f.v().rescan();
            let (files, folders) = fresh(&f);
            prop_assert_eq!(stat_paths(&f.v().files()), files);
            prop_assert_eq!(stat_paths(&f.v().folders()), folders);
            prop_assert!(f.v().rescan().is_empty());
        }
    }
}
