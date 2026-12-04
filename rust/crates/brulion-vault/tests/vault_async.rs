//! `Vault::write_text_if_unchanged_async()` (`tests/core/vault/tst_vault_async.cpp`): an
//! editor's save with its work on a writer thread. Results, another program's write between the
//! start and the writer's read, every other vault operation during a write in flight, order,
//! closing with a write in flight, bytes kept exactly, the watcher's echo (never External),
//! History's throttle, the same results without a writer thread, and another program's change of
//! the folder while a save syncs its data.
//!
//! The C++'s `done` callback is the `WriteDone` event, its `changed()` the `Changed` event; a read
//! or a query that merges a write leaves the reports in the vault's event queue (the C++ leaves
//! them to the event loop): both are delivered only when the host takes them.

mod common;

use std::sync::{Arc, Mutex};

use brulion_vault::{AsyncTextWrite, ChangeSource, VaultEvent, VaultFs, WriteOutcome};
use common::*;

const MODES: [bool; 2] = [true, false]; // writer thread, inline

fn start(f: &mut Fixture, path: &str, content: &Arc<str>, expected: &str) -> u64 {
    f.v()
        .write_text_if_unchanged_async(AsyncTextWrite::new(path, content.clone(), expected))
}

fn text(s: &str) -> Arc<str> {
    Arc::from(s)
}

/// Makes the writer's rename wait `ms` (the test's next call surely meets the write in flight).
fn slow_writes(f: &mut Fixture, ms: u64) {
    f.v().set_before_rename_hook(Some(Arc::new(move |_: &str| {
        std::thread::sleep(std::time::Duration::from_millis(ms))
    })));
}

/// Paths of the `Changed` events and tickets of the `WriteDone` events, in their order.
fn reports(f: &mut Fixture) -> Vec<String> {
    f.pump();
    let mut out = Vec::new();
    for e in &f.events {
        match e {
            VaultEvent::WriteDone { ticket, .. } => out.push(format!("done {ticket}")),
            VaultEvent::Changed { changes, .. } => {
                out.extend(changes.iter().map(|c| c.path.clone()))
            }
            _ => {}
        }
    }
    out
}

#[test]
fn results() {
    for threaded in MODES {
        let mut f = Fixture::new();
        let writer = Writer::new();
        f.write("Dziennik/2026-11-18.md", "- rano: kawa\n");
        assert!(f.open());
        writer.attach(f.v(), threaded);
        let path = "Dziennik/2026-11-18.md";
        let before = f.text(path);

        // Written: the change after `done`, Modified by the user.
        let next = text(&format!("{before}- południe: żurek ąćęłńóśźż\n"));
        let ticket = start(&mut f, path, &next, &before);
        assert!(ticket > 0);
        if !threaded {
            assert!(f.outcome(ticket).is_some());
        }
        f.v().wait_for_writes();
        assert_eq!(f.outcome(ticket), Some(WriteOutcome::Written));
        assert!(f.done_before_change(ticket));
        assert!(!f.v().has_writes_in_flight());
        assert_eq!(f.read(path), next.as_bytes());
        assert_eq!(
            f.changes(),
            strings(&["modify:Dziennik/2026-11-18.md@user"])
        );
        assert_eq!(f.v().stat(path).unwrap().size, next.len() as i64);
        assert!(f.v().holds_text(path, &next));
        assert!(!f.v().holds_text(path, &text(&next))); // an equal text is not the same string
        assert_eq!(f.history_contents(path), vec![before.clone()]);

        // Nothing to write: Written, no change.
        let same = start(&mut f, path, &next, &next.clone());
        f.v().wait_for_writes();
        assert_eq!(f.outcome(same), Some(WriteOutcome::Written));
        assert_eq!(f.reports(), 1);

        // Changed: another program's text is kept and reported.
        f.write(path, "- tekst innego programu\n");
        let later = text(&format!("{next}- wieczór\n"));
        let changed = start(&mut f, path, &later, &next);
        f.v().wait_for_writes();
        assert_eq!(f.outcome(changed), Some(WriteOutcome::Changed));
        assert_eq!(f.read(path), b"- tekst innego programu\n");
        assert_eq!(
            f.changes().last().unwrap(),
            "modify:Dziennik/2026-11-18.md@external"
        );
        assert!(!f.v().holds_text(path, &next));
        assert_eq!(f.history_reasons(path)[0], "external");
        assert_eq!(f.history_contents(path)[0], *next);
    }
}

// Another program writes between the start and the writer's read: Changed, its text kept — also
// behind the same size and modification time.
#[test]
fn other_program_before_the_writers_read() {
    for same_stat in [false, true] {
        let mut f = Fixture::new();
        f.write("a.md", "- moje\n");
        assert!(f.open());
        let (gate, gate_rx) = std::sync::mpsc::channel();
        let writer = Writer::gated(Some(gate_rx));
        writer.attach(f.v(), true);
        assert_eq!(f.text("a.md"), "- moje\n");
        let known = f.v().stat("a.md").unwrap().mtime;
        let ticket = start(&mut f, "a.md", &text("- moje i nowe\n"), "- moje\n");
        let other: &[u8] = if same_stat {
            b"- obce\n"
        } else {
            "- obce zdanie źdźbła\n".as_bytes()
        };
        if same_stat {
            f.write_at("a.md", other, known);
        } else {
            f.write("a.md", other);
        }
        gate.send(()).unwrap();
        f.v().wait_for_writes();
        assert_eq!(f.outcome(ticket), Some(WriteOutcome::Changed));
        assert_eq!(f.read("a.md"), other);
        assert_eq!(f.changes(), strings(&["modify:a.md@external"]));
        assert_eq!(f.text("a.md"), String::from_utf8_lossy(other));
        assert_eq!(f.history_contents("a.md"), strings(&["- moje\n"]));
    }
}

// Every other operation waits for the write in flight and sees its result.
#[test]
fn operations_during_a_write() {
    for operation in [
        "rename",
        "remove",
        "removePermanently",
        "restore",
        "write",
        "read",
        "rescan",
        "create",
        "stat",
        "exists",
    ] {
        let mut f = Fixture::new();
        let writer = Writer::new();
        f.write("Projekty/łódź.md", "- plan\n");
        f.write(".trash/Projekty/łódź.md", "- stara wersja\n");
        assert!(f.open());
        writer.attach(f.v(), true);
        slow_writes(&mut f, 50);
        let path = "Projekty/łódź.md";
        let newest = text("- plan\n- nowy punkt ąę\n");
        let ticket = start(&mut f, path, &newest, "- plan\n");
        assert!(f.v().has_writes_in_flight());
        let u = ChangeSource::User;
        match operation {
            "rename" => {
                assert!(f.v().rename(path, "Projekty/Gdańsk.md", u));
                assert!(!f.exists_behind(path)); // never written again under the old name
                assert_eq!(f.read("Projekty/Gdańsk.md"), newest.as_bytes());
                assert_eq!(
                    f.changes(),
                    strings(&[
                        "modify:Projekty/łódź.md@user",
                        "rename:Projekty/łódź.md->Projekty/Gdańsk.md@user"
                    ])
                );
            }
            "remove" => {
                assert!(f.v().remove(path, u));
                assert!(!f.exists_behind(path));
                // The trash holds the newest text (the older trashed copy keeps its own name).
                let trash = f.v().trash();
                assert!(trash.iter().any(|st| f.read(&st.path) == newest.as_bytes()));
            }
            "removePermanently" => {
                assert!(f.v().remove_permanently(path, u));
                assert!(!f.exists_behind(path));
                assert_eq!(f.changes().last().unwrap(), "delete:Projekty/łódź.md@user");
            }
            "restore" => {
                let restored = f.v().restore(".trash/Projekty/łódź.md", u);
                assert_eq!(restored, "Projekty/łódź 2.md"); // the note is there, with the newest text
                assert_eq!(f.read(path), newest.as_bytes());
                assert_eq!(f.read(&restored), b"- stara wersja\n");
            }
            "write" => {
                // A save over the text in flight: the write in flight landed first.
                let third = format!("{newest}- trzeci\n");
                assert_eq!(
                    f.v().write_text_if_unchanged(path, &third, &newest, u),
                    WriteOutcome::Written
                );
                assert_eq!(f.read(path), third.as_bytes());
            }
            "read" => assert_eq!(f.v().read_text(path).unwrap(), *newest),
            "rescan" => {
                assert!(f.v().rescan().is_empty()); // its own write, not another program's
                assert_eq!(f.changes(), strings(&["modify:Projekty/łódź.md@user"]));
            }
            "create" => {
                assert_eq!(f.v().create(path, "- inna\n", u), "Projekty/łódź 2.md");
                assert_eq!(f.read(path), newest.as_bytes());
            }
            "stat" => {
                // The stat after the write (a sync's guard before it writes compares it).
                assert_eq!(f.v().stat(path).unwrap().size, newest.len() as i64);
            }
            _ => assert!(f.v().exists(path)),
        }
        if matches!(operation, "read" | "stat" | "exists") {
            // A read or a query merged the write; its reports wait in the queue, in order, for
            // the host (the C++ leaves them to the event loop: done and changed() come later).
            assert_eq!(f.read(path), newest.as_bytes());
            assert!(f.done_before_change(ticket), "{operation}");
            assert_eq!(
                f.changes(),
                strings(&["modify:Projekty/łódź.md@user"]),
                "{operation}"
            );
        }
        assert_eq!(
            f.outcome(ticket),
            Some(WriteOutcome::Written),
            "{operation}"
        );
        assert!(!f.v().has_writes_in_flight());
    }
}

// What a read merged is reported before anything newer, in order (its `done` before its
// changed(), as always).
#[test]
fn reads_report_before_the_next_change() {
    let mut f = Fixture::new();
    let writer = Writer::new();
    f.write("a.md", "- ą\n");
    f.write("b.md", "- b\n");
    assert!(f.open());
    writer.attach(f.v(), true);
    slow_writes(&mut f, 30);
    let ticket = start(&mut f, "a.md", &text("- ąę\n"), "- ą\n");
    assert_eq!(f.text("b.md"), "- b\n"); // (merges a.md's write, reports nothing to the caller)
    assert!(f.v().write_text("b.md", "- bę\n", ChangeSource::User));
    assert_eq!(f.outcome(ticket), Some(WriteOutcome::Written));
    assert_eq!(
        reports(&mut f),
        vec![
            format!("done {ticket}"),
            "a.md".to_string(),
            "b.md".to_string()
        ]
    );
    assert!(!f.v().has_writes_in_flight());
    f.wait(20);
    assert_eq!(reports(&mut f).len(), 3);
}

// The writer's fallback (a stat that changed behind the vault: decided on the vault's thread)
// merged by a query: written there and then.
#[test]
fn fallback_merged_by_a_read() {
    let mut f = Fixture::new();
    f.write("a.md", "- moje\n");
    assert!(f.open());
    let (gate, gate_rx) = std::sync::mpsc::channel();
    let writer = Writer::gated(Some(gate_rx));
    writer.attach(f.v(), true);
    assert_eq!(f.text("a.md"), "- moje\n");
    let known = f.v().stat("a.md").unwrap().mtime;
    let ticket = start(&mut f, "a.md", &text("- moje i nowe\n"), "- moje\n");
    f.write_at("a.md", "- moje\n", known + 5000); // (the same text, another stat)
    gate.send(()).unwrap();
    assert!(f.v().exists("a.md"));
    assert_eq!(f.read("a.md"), b"- moje i nowe\n");
    assert_eq!(f.outcome(ticket), Some(WriteOutcome::Written));
    assert!(f.changes().contains(&"modify:a.md@user".to_string()));
}

#[test]
fn two_quick_saves_in_order() {
    for threaded in MODES {
        let mut f = Fixture::new();
        let writer = Writer::new();
        f.write("a.md", "- 0\n");
        assert!(f.open());
        writer.attach(f.v(), threaded);
        let first = start(&mut f, "a.md", &text("- 0\n- 1\n"), "- 0\n");
        let second = start(&mut f, "a.md", &text("- 0\n- 1\n- 2\n"), "- 0\n- 1\n");
        f.v().wait_for_writes();
        assert_eq!(f.outcome(first), Some(WriteOutcome::Written));
        assert_eq!(f.outcome(second), Some(WriteOutcome::Written));
        assert_eq!(f.read("a.md"), b"- 0\n- 1\n- 2\n");
        assert_eq!(
            f.changes(),
            strings(&["modify:a.md@user", "modify:a.md@user"])
        );
    }
}

// The merge arrives through the host's loop by itself (the waker, merge_finished_writes()).
#[test]
fn merged_from_the_event_loop() {
    let mut f = Fixture::new();
    let writer = Writer::new();
    f.write("a.md", "- 0\n");
    assert!(f.open());
    writer.attach(f.v(), true);
    let ticket = start(&mut f, "a.md", &text("- 0\n- 1\n"), "- 0\n");
    assert_eq!(f.wait_done(ticket), Some(WriteOutcome::Written));
    assert_eq!(f.reports(), 1);
}

// The ticket of the write while changed() reports it, the parse's text on the writer.
#[test]
fn reporting_and_after_write() {
    let mut f = Fixture::new();
    let writer = Writer::new();
    f.write("a.md", b"\xEF\xBB\xBF- z BOM\r\n");
    assert!(f.open());
    writer.attach(f.v(), true);
    let parsed = Arc::new(Mutex::new((String::new(), false)));
    let main = std::thread::current().id();
    let mut write = AsyncTextWrite::new("a.md", "- z BOM\r\n- dalej\r\n", "- z BOM\r\n");
    let into = parsed.clone();
    write.after_write = Some(Box::new(move |t: &str| {
        *into.lock().unwrap() = (t.to_string(), std::thread::current().id() != main);
    }));
    let ticket = f.v().write_text_if_unchanged_async(write);
    f.v().wait_for_writes();
    f.pump();
    let reported: Vec<u64> = f
        .events
        .iter()
        .filter_map(|e| match e {
            VaultEvent::Changed { ticket, .. } => Some(*ticket),
            _ => None,
        })
        .collect();
    assert_eq!(reported, vec![ticket]);
    assert_eq!(f.v().reporting_write(), 0);
    let (text_seen, other_thread) = parsed.lock().unwrap().clone();
    assert_eq!(text_seen, "- z BOM\r\n- dalej\r\n");
    assert!(other_thread);
    // A sync write reports no ticket.
    assert_eq!(
        f.v()
            .write_text_if_unchanged("a.md", "- x\r\n", &text_seen, ChangeSource::User),
        WriteOutcome::Written
    );
    f.pump();
    assert!(matches!(
        f.events.last(),
        Some(VaultEvent::Changed { ticket: 0, .. })
    ));
}

#[test]
fn bytes_kept() {
    for threaded in MODES {
        let mut f = Fixture::new();
        let writer = Writer::new();
        f.write("Zażółć.md", "\u{feff}- gęślą jaźń\r\n- druga\r\n");
        assert!(f.open());
        writer.attach(f.v(), threaded);
        let next = text("- gęślą jaźń\r\n- druga\r\n- trzecia ćma\r\n");
        let current = f.text("Zażółć.md");
        let ticket = start(&mut f, "Zażółć.md", &next, &current);
        f.v().wait_for_writes();
        assert_eq!(f.outcome(ticket), Some(WriteOutcome::Written));
        assert_eq!(f.read("Zażółć.md"), format!("\u{feff}{next}").as_bytes());
        // History keeps the bytes as they were, BOM and CRLF included.
        let h = f.v().history().unwrap().clone();
        let versions = h.list("Zażółć.md");
        assert_eq!(versions.len(), 1);
        assert_eq!(
            h.read_bytes(&versions[0].id).unwrap(),
            "\u{feff}- gęślą jaźń\r\n- druga\r\n".as_bytes()
        );
    }
}

// The watcher's echo of a write in flight (and after) is the vault's own: no External change, no
// "external" snapshot.
#[test]
fn echo_is_not_external() {
    let mut f = Fixture::new();
    let writer = Writer::new();
    f.write("Dziennik/a.md", "- 0\n");
    for i in 0..10 {
        f.write(&format!("Dziennik/inna {i}.md"), "- inna\n");
    }
    assert!(f.open());
    f.v().set_watch_delay(10);
    f.v().start_watching();
    f.v().watch_file_itself("Dziennik/a.md");
    writer.attach(f.v(), true);
    slow_writes(&mut f, 40); // the echo of the temporary file arrives while the write is in flight
    let mut current = "- 0\n".to_string();
    for i in 1..=3 {
        f.wait(20);
        let next = text(&format!("{current}- {i} źdźbło\n"));
        let ticket = start(&mut f, "Dziennik/a.md", &next, &current);
        assert_eq!(f.wait_done(ticket), Some(WriteOutcome::Written));
        current = next.to_string();
        f.wait(150);
    }
    f.v().process_pending_events();
    f.settle();
    assert_eq!(
        f.changes(),
        vec!["modify:Dziennik/a.md@user".to_string(); 3]
    );
    assert!(
        !f.history_reasons("Dziennik/a.md")
            .contains(&"external".to_string())
    );
}

// History throttles the writer's snapshots as before: one per 5 minutes of ordinary saves.
#[test]
fn history_throttle() {
    let mut f = Fixture::new();
    let writer = Writer::new();
    f.write("a.md", "- 0\n");
    assert!(f.open());
    writer.attach(f.v(), true);
    let mut current = "- 0\n".to_string();
    let mut save = |f: &mut Fixture, line: &str| {
        let next = text(&format!("{current}{line}"));
        let ticket = start(f, "a.md", &next, &current);
        f.v().wait_for_writes();
        assert_eq!(f.outcome(ticket), Some(WriteOutcome::Written));
        current = next.to_string();
    };
    save(&mut f, "- 1\n");
    f.clock.advance_ms(60 * 1000);
    save(&mut f, "- 2\n");
    assert_eq!(f.history_contents("a.md"), strings(&["- 0\n"]));
    f.clock.advance_ms(5 * 60 * 1000);
    save(&mut f, "- 3\n");
    assert_eq!(
        f.history_contents("a.md"),
        strings(&["- 0\n- 1\n- 2\n", "- 0\n"])
    );
}

// Closing with a write in flight: the vault's drop waits for it (the file holds the text) and
// reports nothing; a vault opened again drops nothing either.
#[test]
fn close_with_a_write_in_flight() {
    let mut f = Fixture::new();
    let writer = Writer::new();
    f.write("a.md", "- 0\n");
    assert!(f.open());
    writer.attach(f.v(), true);
    slow_writes(&mut f, 50);
    let ticket = start(&mut f, "a.md", &text("- 0\n- ostatnie słowo\n"), "- 0\n");
    assert_eq!(f.outcome(ticket), None);
    f.vault = None;
    assert_eq!(f.read("a.md"), "- 0\n- ostatnie słowo\n".as_bytes());

    assert!(f.open());
    writer.attach(f.v(), true);
    slow_writes(&mut f, 50);
    let again = start(
        &mut f,
        "a.md",
        &text("- po otwarciu\n"),
        "- 0\n- ostatnie słowo\n",
    );
    assert!(f.v().open().is_ok()); // open() again: waits, merges, then reads the folder anew
    assert_eq!(f.outcome(again), Some(WriteOutcome::Written));
    assert_eq!(f.text("a.md"), "- po otwarciu\n");
}

// A failed write is reported with the result, its reason in the vault's error; the note, the
// folder and the changes stay as they were. Once the cause is gone the next write goes through.
#[test]
fn failed_write() {
    for read_only_folder in [false, true] {
        let mut f = Fixture::new();
        let writer = Writer::new();
        f.write("Zamknięte/a.md", "- 0\n");
        assert!(f.open());
        writer.attach(f.v(), true);
        let dir = f.abs("Zamknięte");
        let reason = "nośnik tylko do odczytu (test)";
        if read_only_folder {
            assert!(f.fs.set_permissions(&dir, true, false, true));
        } else {
            f.fs.refuse_replaces(Some("/Zamknięte/a.md"), u32::MAX, false, reason, None);
        }
        let ticket = start(&mut f, "Zamknięte/a.md", &text("- 1\n"), "- 0\n");
        f.v().wait_for_writes();
        if read_only_folder {
            assert!(f.fs.set_permissions(&dir, true, true, true));
        } else {
            assert_eq!(f.fs.replace_calls(), 1); // (refused for good: not tried again)
            f.fs.refuse_replaces(None, 0, false, "", None);
        }
        assert_eq!(f.outcome(ticket), Some(WriteOutcome::Failed));
        let error = f.v().error_string().to_string();
        assert!(error.contains("Zamknięte/a.md"), "{error}");
        if !read_only_folder {
            assert!(error.contains(reason), "{error}");
        }
        f.pump();
        assert!(f.events.iter().any(
            |e| matches!(e, VaultEvent::WriteDone { ticket: t, error: why, .. } if *t == ticket && why.contains("Zamknięte/a.md"))
        ));
        assert_eq!(f.read("Zamknięte/a.md"), b"- 0\n");
        assert!(f.changes().is_empty());
        assert!(
            !f.fs
                .read_dir(&dir)
                .unwrap()
                .iter()
                .any(|n| n.starts_with(".brulion-tmp-"))
        );
        // The cause gone: the next write goes through.
        let retry = start(&mut f, "Zamknięte/a.md", &text("- 1\n"), "- 0\n");
        f.v().wait_for_writes();
        assert_eq!(f.outcome(retry), Some(WriteOutcome::Written));
        assert_eq!(f.read("Zamknięte/a.md"), b"- 1\n");
    }
}

// A note made read-only is not written over, by an async save or a plain one, and no temporary
// file is left.
#[test]
fn read_only_note_not_overwritten() {
    for threaded in MODES {
        let mut f = Fixture::new();
        let writer = Writer::new();
        f.write("Archiwum/zamknięta.md", "- stała treść\n");
        assert!(f.open());
        writer.attach(f.v(), threaded);
        let abs = f.abs("Archiwum/zamknięta.md");
        assert!(f.fs.set_permissions(&abs, true, false, false));
        let ticket = start(
            &mut f,
            "Archiwum/zamknięta.md",
            &text("- zmieniona\n"),
            "- stała treść\n",
        );
        f.v().wait_for_writes();
        assert_eq!(f.outcome(ticket), Some(WriteOutcome::Failed));
        assert!(
            !f.v()
                .write_text("Archiwum/zamknięta.md", "- zmieniona\n", ChangeSource::User)
        );
        assert!(f.fs.set_permissions(&abs, true, true, false));
        assert_eq!(
            f.read("Archiwum/zamknięta.md"),
            "- stała treść\n".as_bytes()
        );
        assert_eq!(
            f.fs.read_dir(&f.abs("Archiwum")).unwrap(),
            strings(&["zamknięta.md"])
        );
    }
}

// Not the plain case (a file the vault does not know yet): written at once, same outcome.
#[test]
fn new_file_written_at_once() {
    let mut f = Fixture::new();
    let writer = Writer::new();
    assert!(f.open());
    writer.attach(f.v(), true);
    let ticket = start(&mut f, "Nowy folder/nowa ść.md", &text("- pierwsza\n"), "");
    assert_eq!(f.outcome(ticket), Some(WriteOutcome::Written)); // before it returned
    assert_eq!(
        f.changes(),
        strings(&["create:Nowy folder/nowa ść.md@user"])
    );
}

// Without a writer thread the same sequence gives the same files, changes and History.
#[test]
fn inline_equals_threaded() {
    let run = |threaded: bool| -> Vec<String> {
        let mut f = Fixture::new();
        let writer = Writer::new();
        f.write("a.md", "- 0\n");
        f.write("b/c.md", b"\xEF\xBB\xBF- c\r\n");
        assert!(f.open());
        writer.attach(f.v(), threaded);
        let mut outcomes = Vec::new();
        let mut save = |f: &mut Fixture, path: &str, next: &str, expected: &str| {
            let ticket = start(f, path, &text(next), expected);
            f.v().wait_for_writes();
            outcomes.push(format!("{:?}", f.outcome(ticket)));
        };
        save(&mut f, "a.md", "- 0\n- 1\n", "- 0\n");
        save(&mut f, "b/c.md", "- c\r\n- d\r\n", "- c\r\n");
        save(&mut f, "a.md", "- 0\n- 1\n", "- 0\n- 1\n");
        f.write("a.md", "- obcy\n");
        save(&mut f, "a.md", "- 0\n- 1\n- 2\n", "- 0\n- 1\n");
        [
            outcomes,
            f.changes(),
            f.disk_files(),
            vec![f.read_str("a.md"), f.read_str("b/c.md")],
            f.history_contents("a.md"),
            f.history_contents("b/c.md"),
        ]
        .concat()
    };
    assert_eq!(run(true), run(false));
}

// Another program changes the folder while a save writes and syncs its data: the folder's stamp
// moved by more than the save's own steps, so its echo is not trusted and the change is reported.
#[test]
fn foreign_change_while_saving() {
    for is_async in [false, true] {
        for kind in ["created", "replaced"] {
            let mut f = Fixture::new();
            let writer = Writer::new();
            f.write("journals/A.md", "- moja\n");
            f.write("journals/B.md", "- b\n");
            assert!(f.open());
            f.v().set_watch_delay(30);
            f.v().start_watching();
            writer.attach(f.v(), true);
            f.wait(20);
            // An own save first, so the folder's stamp is known as the save left it.
            assert_eq!(
                f.v().write_text_if_unchanged(
                    "journals/A.md",
                    "- moja\n- 1\n",
                    "- moja\n",
                    ChangeSource::User
                ),
                WriteOutcome::Written
            );
            f.wait(150);
            f.v().process_pending_events();
            f.clear();
            let fs = f.fs.clone();
            let root = f.root();
            f.v().set_before_rename_hook(Some(Arc::new(move |_: &str| {
                if kind == "created" {
                    assert!(fs.write_file(
                        &format!("{root}/journals/C.md"),
                        "- z innego urządzenia\n".as_bytes(),
                        None
                    ));
                } else {
                    let tmp = format!("{root}/journals/.syncthing.B.md.tmp");
                    assert!(fs.write_file(&tmp, "- b z innego urządzenia\n".as_bytes(), None));
                    assert_eq!(
                        fs.replace(&tmp, &format!("{root}/journals/B.md")),
                        brulion_vault::Replaced::Done
                    );
                }
            })));
            let next = "- moja\n- 1\n- 2\n";
            if is_async {
                let ticket = start(&mut f, "journals/A.md", &text(next), "- moja\n- 1\n");
                assert_eq!(f.wait_done(ticket), Some(WriteOutcome::Written));
            } else {
                assert_eq!(
                    f.v().write_text_if_unchanged(
                        "journals/A.md",
                        next,
                        "- moja\n- 1\n",
                        ChangeSource::User
                    ),
                    WriteOutcome::Written
                );
            }
            f.v().set_before_rename_hook(None);
            let expected = if kind == "created" {
                "create:journals/C.md@external"
            } else {
                "modify:journals/B.md@external"
            };
            f.settle();
            let changes = f.changes();
            assert!(
                changes.contains(&expected.to_string()),
                "{is_async} {kind}: {changes:?}"
            );
            assert_eq!(changes[0], "modify:journals/A.md@user");
            if kind != "created" {
                assert_eq!(f.text("journals/B.md"), "- b z innego urządzenia\n");
            }
        }
    }
}
