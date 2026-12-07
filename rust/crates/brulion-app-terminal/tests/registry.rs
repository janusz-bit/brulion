//! Port of `TerminalGroup`, `TerminalThread`, and `TerminalRegistry` tests from
//! `tests/app/terminal/tst_terminal.cpp` (tabs, splits, remote threads, keys/rekeying, limits,
//! settling, resizable splits, and JSON layout persistence).

use std::cell::RefCell;
use std::rc::Rc;

use brulion_app_terminal::group::{MAX_SESSIONS as MAX_GROUP_SESSIONS, MIN_SHARE};
use brulion_app_terminal::testing::FakeTerminalHost;
use brulion_app_terminal::{
    GroupEvent, Orientation, RegistryEvent, RemotePlace, SettleScript, TerminalRegistry,
    ThreadEvent, moved_edge,
};
use brulion_host::HttpResponse;
use brulion_host::testing::FakeHttp;
use brulion_qtjson::{Object, Value, parse};
use brulion_qurl::Url;

fn near_slice(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1e-9)
}

#[test]
fn tabs_and_splits() {
    let host = FakeTerminalHost::shared();
    host.add_dir("/tmp/proj");
    let mut registry = TerminalRegistry::new(host.clone());
    let key = "AI/2026-11-26 Wątek.md";

    {
        let thread = registry.thread(key, "/tmp/proj").expect("thread");
        assert_eq!(thread.key(), key);
        assert_eq!(thread.folder(), "/tmp/proj");
        assert_eq!(thread.count(), 0);
        assert_eq!(thread.current_index(), None);
        assert!(thread.current_session().is_none());
        assert!(thread.auto_open());
    }

    // Open first tab.
    let first = registry.open_tab(key, "", "Powłoka").expect("first tab");
    assert!(first.borrow().is_running());
    assert_eq!(first.borrow().folder(), "/tmp/proj");
    {
        let thread = registry.find(key).expect("thread");
        assert_eq!(thread.count(), 1);
        assert_eq!(thread.current_index(), Some(0));
        assert!(Rc::ptr_eq(
            &thread.current_session().expect("current"),
            &first
        ));
        let group = thread.current().expect("group");
        assert_eq!(group.count(), 1);
        assert_eq!(group.title(), "Powłoka");
        assert_eq!(thread.row(0).expect("row").title, "Powłoka");
    }

    // Splits up to MAX_GROUP_SESSIONS (4).
    let right = registry.split(key, Orientation::Horizontal).expect("right");
    {
        let thread = registry.find(key).expect("thread");
        let group = thread.current().expect("group");
        assert_eq!(group.count(), 2);
        assert_eq!(group.orientation(), Orientation::Horizontal);
        assert_eq!(group.focus_index(), Some(1));
        assert!(Rc::ptr_eq(
            &thread.current_session().expect("current"),
            &right
        ));
        assert_eq!(thread.row(0).expect("row").pane_count, 2);
    }
    let down = registry.split(key, Orientation::Vertical).expect("down");
    {
        let group = registry.find(key).unwrap().current().unwrap();
        assert_eq!(group.orientation(), Orientation::Vertical);
        assert_eq!(group.index_of(&down), Some(2));
    }
    assert!(registry.split(key, Orientation::Vertical).is_some());
    {
        let group = registry.find(key).unwrap().current().unwrap();
        assert_eq!(group.count(), MAX_GROUP_SESSIONS);
        assert!(!group.can_split());
    }
    assert!(registry.split(key, Orientation::Horizontal).is_none());
    assert!(!registry.find(key).unwrap().error().is_empty());
    assert_eq!(registry.find(key).unwrap().session_count(), 4);

    // Second tab with a command; exit code reflected in tab row.
    let echo = registry
        .open_tab(key, "echo hej; exit 3", "")
        .expect("second tab");
    let echo_pty = host.last_pty().expect("pty");
    assert!(registry.find(key).unwrap().error().is_empty());
    assert_eq!(registry.find(key).unwrap().count(), 2);
    assert_eq!(registry.find(key).unwrap().current_index(), Some(1));
    echo_pty.push_exit(3, false);
    registry.poll();
    let row1 = registry.find(key).unwrap().row(1).expect("row 1");
    assert!(row1.has_exited);
    assert_eq!(row1.exit_code, 3);
    let _ = echo;

    // Focus cycling across all panes & tabs.
    {
        let thread = registry.find_mut(key).unwrap();
        thread.focus_next(1);
        assert_eq!(thread.current_index(), Some(0));
        assert_eq!(thread.current().unwrap().focus_index(), Some(0));
        thread.focus_next(1);
        assert_eq!(thread.current().unwrap().focus_index(), Some(1));
        thread.focus_next(-2);
        assert_eq!(thread.current_index(), Some(1));
        thread.set_current_index(Some(0));
        thread.set_pane_focus(0, 2);
        assert!(Rc::ptr_eq(&thread.current_session().unwrap(), &down));
    }

    // Closing sessions and tabs.
    let weak_down = Rc::downgrade(&down);
    registry.close_session(key, &down, true);
    drop(down);
    assert!(weak_down.upgrade().is_none());
    assert_eq!(registry.find(key).unwrap().current().unwrap().count(), 3);
    assert_eq!(
        registry.find(key).unwrap().current().unwrap().focus_index(),
        Some(2)
    );

    registry.close_tab(key, 1, true);
    assert_eq!(registry.find(key).unwrap().count(), 1);
    assert_eq!(registry.find(key).unwrap().current_index(), Some(0));
    assert!(registry.find(key).unwrap().auto_open());

    // Closing the last tab by user turns auto_open off.
    registry.close_tab(key, 0, true);
    {
        let thread = registry.find(key).unwrap();
        assert_eq!(thread.count(), 0);
        assert_eq!(thread.session_count(), 0);
        assert_eq!(thread.current_index(), None);
        assert!(!thread.auto_open());
    }

    // New terminals start in the updated folder.
    registry.find_mut(key).unwrap().set_folder("/tmp");
    let again = registry.open_tab(key, "", "").expect("again");
    assert_eq!(again.borrow().folder(), "/tmp");
    registry.find_mut(key).unwrap().close_all();
    assert_eq!(registry.find(key).unwrap().count(), 0);
}

#[test]
fn remote_threads() {
    let host = FakeTerminalHost::shared();
    host.set_pty_available(false);
    let http = Rc::new(FakeHttp::new(|_| {
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: br#"{"terminal":"t_remote"}"#.to_vec(),
        })
    }));
    let remote_flag = Rc::new(RefCell::new(true));

    let mut registry = TerminalRegistry::new(host.clone());
    {
        let http_clone = http.clone();
        let flag_clone = remote_flag.clone();
        registry.set_remote_resolver(Some(Box::new(move |key: &str| {
            if !*flag_clone.borrow() || key != "AI/zdalny.md" {
                return None;
            }
            Some(RemotePlace {
                http: http_clone.clone(),
                base: Url::new("https://malinka.example.ts.net:8790"),
                token: "bat_x".to_owned(),
                project: "zolw".to_owned(),
                worktree: "/home/pi/drzewa/zolw".to_owned(),
                host: "malinka".to_owned(),
                thread: String::new(),
            })
        })));
    }

    {
        let here = registry.thread("AI/tutaj.md", "").expect("here");
        assert!(!here.available());
        assert_eq!(here.remote_host(), "");
    }
    {
        let there = registry
            .thread("AI/zdalny.md", "/home/pi/drzewa/zolw")
            .expect("there");
        assert!(there.available());
        assert_eq!(there.remote_host(), "malinka");
    }

    let session = registry
        .open_tab("AI/zdalny.md", "", "")
        .expect("remote tab");
    assert!(session.borrow().is_remote());
    assert!(session.borrow().can_start());
    assert_eq!(session.borrow().title(), "malinka");
    assert_eq!(session.borrow().current_directory(), "/home/pi/drzewa/zolw");
    assert!(session.borrow().is_running());
    assert!(!http.sent().is_empty());

    // Asking for the same thread again emits no RemoteChanged.
    registry.find_mut("AI/zdalny.md").unwrap().take_events();
    let _ = registry.thread("AI/zdalny.md", "");
    assert!(
        !registry
            .find_mut("AI/zdalny.md")
            .unwrap()
            .take_events()
            .contains(&ThreadEvent::RemoteChanged)
    );

    // Switching back to local emits RemoteChanged.
    *remote_flag.borrow_mut() = false;
    let _ = registry.thread("AI/zdalny.md", "");
    assert!(
        registry
            .find_mut("AI/zdalny.md")
            .unwrap()
            .take_events()
            .contains(&ThreadEvent::RemoteChanged)
    );
    assert_eq!(registry.find("AI/zdalny.md").unwrap().remote_host(), "");
    assert!(!registry.find("AI/zdalny.md").unwrap().available());

    session.borrow_mut().stop();
    assert!(!session.borrow().is_running());
}

#[test]
fn registry_keys() {
    let host = FakeTerminalHost::shared();
    let mut registry = TerminalRegistry::new(host.clone());
    assert!(registry.thread("", "/tmp").is_none());

    let _ = registry.thread("/tmp", "/tmp");
    registry.shown("/tmp");
    assert!(registry.open_tab("/tmp", "", "").is_some());
    assert_eq!(registry.keys(), vec!["/tmp"]);
    assert_eq!(registry.session_count(), 1);

    let page = "AI/2026-11-26 Napraw błąd.md";
    assert!(registry.rekey("/tmp", page));
    assert!(registry.find("/tmp").is_none());
    assert_eq!(registry.find(page).unwrap().key(), page);
    assert_eq!(registry.keys(), vec![page]);
    assert!(!registry.rekey("AI/none.md", page));

    let _ = registry.thread("AI/inny.md", "/tmp");
    assert!(registry.open_tab("AI/inny.md", "", "").is_some());
    assert!(!registry.rekey("AI/inny.md", page));

    let renamed = "AI/2026-11-26 Błąd naprawiony.md";
    registry.path_renamed(page, renamed);
    assert!(registry.find(renamed).is_some());
    assert!(registry.find(page).is_none());

    // Busy tracking & archiving.
    registry.take_events();
    assert!(registry.open_tab(renamed, "sleep 100", "").is_some());
    assert!(registry.is_busy(renamed));
    assert_eq!(registry.busy_keys(), &[renamed.to_owned()]);
    assert!(
        registry
            .take_events()
            .contains(&RegistryEvent::BusyChanged {
                key: renamed.to_owned(),
                busy: true,
            })
    );
    assert_eq!(registry.find(renamed).unwrap().session_count(), 2);

    registry.archived(renamed, true);
    assert_eq!(registry.find(renamed).unwrap().session_count(), 1);
    assert!(
        registry.find(renamed).unwrap().sessions()[0]
            .borrow()
            .is_busy()
    );
    registry.archived(renamed, false);
    assert_eq!(registry.find(renamed).unwrap().session_count(), 1);

    // Deleted non-shown thread is forgotten and clears busy.
    registry.shown("AI/inny.md");
    registry.take_events();
    registry.path_removed(renamed);
    assert!(registry.find(renamed).is_none());
    assert!(!registry.is_busy(renamed));
    assert!(
        registry
            .take_events()
            .contains(&RegistryEvent::BusyChanged {
                key: renamed.to_owned(),
                busy: false,
            })
    );
    assert_eq!(registry.keys(), vec!["AI/inny.md"]);

    // Closing the shown thread ends its sessions while keeping the thread object.
    registry.close("AI/inny.md");
    assert!(registry.find("AI/inny.md").is_some());
    assert_eq!(registry.find("AI/inny.md").unwrap().session_count(), 0);
    assert_eq!(registry.session_count(), 0);

    assert!(registry.open_tab("AI/inny.md", "", "").is_some());
    registry.close_all();
    assert_eq!(registry.session_count(), 0);
}

#[test]
fn registry_settle() {
    let host = FakeTerminalHost::shared();
    host.add_dir("/tmp/proj");
    host.add_dir("/tmp/wt");
    let mut registry = TerminalRegistry::new(host.clone());
    let page = "AI/2026-11-28 Rabat żółwia.md";

    let _ = registry.thread(page, "/tmp/proj");
    let _idle = registry.open_tab(page, "", "").expect("idle");
    let dev = registry.open_tab(page, "sleep 100", "Dev").expect("dev");
    let build = registry
        .open_tab(page, "sleep 200", "Build")
        .expect("build");
    assert!(dev.borrow().is_busy() && build.borrow().is_busy());
    let weak_dev = Rc::downgrade(&dev);
    drop(dev);

    registry.take_events();
    registry.settle(
        page,
        &["sleep 100"],
        "/tmp/wt",
        &[
            SettleScript {
                command: "pwd > settled.txt".to_owned(),
                label: "Czyść".to_owned(),
            },
            SettleScript {
                command: "exit 3".to_owned(),
                label: "Zły".to_owned(),
            },
        ],
    );
    assert!(registry.settle_running());
    assert_eq!(registry.settle_waiting(), 1);
    assert!(weak_dev.upgrade().is_none());
    // Idle shell & stopped dev server gone; build stays; 1st settle script running in /tmp/wt.
    let first_script_pty = host.last_pty().expect("first settle pty");
    assert_eq!(first_script_pty.state().started[0].working_dir, "/tmp/wt");

    // Second thread settled waits in the same serial queue.
    registry.settle(
        "AI/inny.md",
        &[],
        "/tmp/wt",
        &[SettleScript {
            command: "true".to_owned(),
            label: "Inny".to_owned(),
        }],
    );
    assert_eq!(registry.settle_waiting(), 2);

    // Finish script 1 (exit 0 -> closed), script 2 (exit 3 -> kept), script 3 (exit 0 -> closed).
    first_script_pty.push_exit(0, false);
    registry.poll();
    let second_script_pty = host.last_pty().expect("second settle pty");
    second_script_pty.push_exit(3, false);
    registry.poll();
    let third_script_pty = host.last_pty().expect("third settle pty");
    third_script_pty.push_exit(0, false);
    registry.poll();

    let ended: Vec<_> = registry
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            RegistryEvent::SettleScriptEnded {
                key,
                label,
                exit_code,
            } => Some((key, label, exit_code)),
            _ => None,
        })
        .collect();
    assert_eq!(
        ended,
        vec![
            (page.to_owned(), "Czyść".to_owned(), 0),
            (page.to_owned(), "Zły".to_owned(), 3),
            ("AI/inny.md".to_owned(), "Inny".to_owned(), 0),
        ]
    );
    assert_eq!(registry.find(page).unwrap().session_count(), 2);
    assert!(
        registry
            .find(page)
            .unwrap()
            .sessions()
            .iter()
            .any(|s| Rc::ptr_eq(s, &build))
    );
    assert_eq!(registry.find("AI/inny.md").unwrap().session_count(), 0);
    assert!(!registry.settle_running());

    // Empty worktree folder: nothing runs.
    registry.settle(
        page,
        &[],
        "",
        &[SettleScript {
            command: "true".to_owned(),
            label: "Nic".to_owned(),
        }],
    );
    assert_eq!(registry.settle_waiting(), 0);
    assert!(!registry.settle_running());
}

#[test]
fn split_sizes() {
    assert!(near_slice(
        &moved_edge(vec![0.5, 0.5], 1, 0.3, MIN_SHARE),
        &[0.3, 0.7]
    ));
    assert!(near_slice(
        &moved_edge(vec![0.25, 0.25, 0.5], 2, 0.6, MIN_SHARE),
        &[0.25, 0.35, 0.4]
    ));
    assert!(near_slice(
        &moved_edge(vec![0.5, 0.5], 1, 0.01, MIN_SHARE),
        &[MIN_SHARE, 1.0 - MIN_SHARE]
    ));
    assert!(near_slice(
        &moved_edge(vec![0.5, 0.5], 1, 2.0, MIN_SHARE),
        &[1.0 - MIN_SHARE, MIN_SHARE]
    ));
    assert!(near_slice(
        &moved_edge(vec![0.2, 0.3, 0.5], 1, 0.9, MIN_SHARE),
        &[0.5 - MIN_SHARE, MIN_SHARE, 0.5]
    ));
    assert!(near_slice(
        &moved_edge(vec![0.5, 0.5], 0, 0.3, MIN_SHARE),
        &[0.5, 0.5]
    ));
    assert!(near_slice(
        &moved_edge(vec![0.5, 0.5], 2, 0.3, MIN_SHARE),
        &[0.5, 0.5]
    ));
    assert!(near_slice(
        &moved_edge(vec![1.0], 1, 0.3, MIN_SHARE),
        &[1.0]
    ));

    let host = FakeTerminalHost::shared();
    let mut registry = TerminalRegistry::new(host);
    let key = "AI/podział.md";
    let _ = registry.thread(key, "/tmp");
    assert!(registry.open_tab(key, "", "").is_some());
    assert!((registry.find(key).unwrap().current().unwrap().share(0) - 1.0).abs() < 1e-9);
    assert!(registry.split(key, Orientation::Horizontal).is_some());
    {
        let group = registry.find_mut(key).unwrap().current_mut().unwrap();
        assert!((group.share(0) - 0.5).abs() < 1e-9);
        assert!((group.start(1) - 0.5).abs() < 1e-9);
        group.take_events();
        group.move_edge(1, 0.25);
        assert_eq!(
            group
                .take_events()
                .iter()
                .filter(|e| **e == GroupEvent::SharesChanged)
                .count(),
            1
        );
        assert!((group.share(0) - 0.25).abs() < 1e-9);
        assert!((group.start(1) - 0.25).abs() < 1e-9);
        assert!((group.share(1) - 0.75).abs() < 1e-9);
        assert!((group.share(5) - 0.0).abs() < 1e-9);
    }
    assert!(registry.split(key, Orientation::Horizontal).is_some());
    {
        let group = registry.find_mut(key).unwrap().current_mut().unwrap();
        assert!((group.share(2) - 1.0 / 3.0).abs() < 1e-9);
        group.move_edge(1, 0.5);
    }
    let pane2 = registry
        .find(key)
        .unwrap()
        .current()
        .unwrap()
        .at(2)
        .unwrap();
    registry.close_session(key, &pane2, true);
    {
        let group = registry.find_mut(key).unwrap().current_mut().unwrap();
        assert_eq!(group.count(), 2);
        assert!((group.share(0) + group.share(1) - 1.0).abs() < 1e-9);
        assert!(group.share(0) > group.share(1));
        group.equalize();
        assert!((group.share(1) - 0.5).abs() < 1e-9);
    }
}

#[test]
fn split_sizes_kept() {
    let host = FakeTerminalHost::shared();
    let key = "AI/podział.md";
    let layouts = {
        let mut registry = TerminalRegistry::new(host.clone());
        let _ = registry.thread(key, "/tmp");
        registry.shown(key);
        assert!(registry.open_tab(key, "", "").is_some());
        assert!(registry.split(key, Orientation::Vertical).is_some());
        registry
            .find_mut(key)
            .unwrap()
            .current_mut()
            .unwrap()
            .move_edge(1, 0.7);
        let obj = registry.layouts();
        registry.close_all();
        obj
    };
    let sizes = layouts
        .value("threads")
        .at(0)
        .get("tabs")
        .at(0)
        .get("sizes")
        .as_array()
        .expect("sizes array");
    assert_eq!(sizes.len(), 2);
    assert!((sizes[0].to_double() - 0.7).abs() < 1e-9);

    let mut again = TerminalRegistry::new(host);
    again.set_layouts(&layouts);
    let thread = again.thread(key, "/tmp").expect("restored");
    assert_eq!(thread.count(), 1);
    let group = thread.current().unwrap();
    assert_eq!(group.count(), 2);
    assert!((group.share(0) - 0.7).abs() < 1e-9);
    assert_eq!(group.orientation(), Orientation::Vertical);
}

#[test]
fn registry_limits() {
    let host = FakeTerminalHost::shared();
    let mut registry = TerminalRegistry::new(host.clone());
    registry.set_limits(2, 4);

    let mut open = |reg: &mut TerminalRegistry, key: &str, tabs: usize| {
        let _ = reg.thread(key, "/tmp");
        reg.shown(key);
        for _ in 0..tabs {
            if reg.open_tab(key, "", "").is_none() {
                break;
            }
        }
    };
    open(&mut registry, "A.md", 1);
    open(&mut registry, "B.md", 2);
    assert_eq!(registry.session_count(), 3);
    assert_eq!(registry.keys(), vec!["B.md", "A.md"]);

    // Third thread shown: LRU idle thread A.md evicted.
    open(&mut registry, "C.md", 1);
    registry.shown("C.md");
    assert_eq!(registry.keys(), vec!["C.md", "B.md"]);
    assert!(registry.find("A.md").is_none());
    assert_eq!(registry.session_count(), 3);

    // Beyond max_sessions: evicts one idle session from B.md.
    assert!(registry.open_tab("C.md", "", "").is_some());
    assert_eq!(registry.session_count(), 4);
    assert!(registry.open_tab("C.md", "", "").is_some());
    assert_eq!(registry.session_count(), 4);
    assert_eq!(registry.find("B.md").unwrap().session_count(), 1);
    assert_eq!(registry.find("C.md").unwrap().session_count(), 3);

    // Running program is never evicted to make room.
    let mut busy = TerminalRegistry::new(host);
    busy.set_limits(1, 2);
    let _ = busy.thread("Serwer.md", "/tmp");
    busy.shown("Serwer.md");
    assert!(
        busy.open_tab("Serwer.md", "sleep 100", "Dev server")
            .is_some()
    );
    let _ = busy.thread("Inny.md", "/tmp");
    busy.shown("Inny.md");
    assert!(busy.open_tab("Inny.md", "", "").is_some());
    busy.shown("Inny.md");
    assert_eq!(busy.find("Serwer.md").unwrap().session_count(), 1);
    assert!(busy.open_tab("Inny.md", "", "").is_none());
    assert!(!busy.find("Inny.md").unwrap().error().is_empty());
    assert_eq!(busy.session_count(), 2);
}

#[test]
fn registry_layouts() {
    let host = FakeTerminalHost::shared();
    host.add_dir("/tmp/root");
    host.add_dir("/tmp/root/zażółć");

    let stored: Rc<RefCell<Vec<u8>>> = Rc::new(RefCell::new(Vec::new()));
    let saves: Rc<RefCell<usize>> = Rc::new(RefCell::new(0));
    {
        let mut before = TerminalRegistry::new(host.clone());
        let stored_c = stored.clone();
        let saves_c = saves.clone();
        before.set_layout_storage(
            Vec::new,
            Some(Box::new(move |json| {
                *stored_c.borrow_mut() = json.to_vec();
                *saves_c.borrow_mut() += 1;
            })),
        );
        let _ = before.thread("AI/Wątek.md", "/tmp/root");
        before.shown("AI/Wątek.md");
        assert!(before.open_tab("AI/Wątek.md", "", "").is_some());
        assert!(before.split("AI/Wątek.md", Orientation::Vertical).is_some());
        assert!(
            before
                .open_tab("AI/Wątek.md", "echo gotowe-$((40+2)); sleep 100", "Serwer")
                .is_some()
        );
        before.set_current_tab("AI/Wątek.md", 0);

        // Debounced save timer fires after 2000 ms.
        assert!(before.save_timer_active());
        host.advance_ms(2000);
        before.run_timers();
        assert!(*saves.borrow() > 0);

        before
            .find_mut("AI/Wątek.md")
            .unwrap()
            .set_folder("/tmp/root/zażółć");
        let _ = before.thread("AI/Inny.md", "/tmp/root/zażółć");
        assert!(before.open_tab("AI/Inny.md", "", "").is_some());
        before.shown("AI/Wątek.md");
        before.save_layouts();

        let parsed = parse(&stored.borrow()).expect("valid json");
        let threads = parsed.get("threads").as_array().expect("threads");
        assert_eq!(threads.len(), 2);
        assert_eq!(threads[0].get("key").to_qstring(), "AI/Wątek.md");
        let tabs = threads[0].get("tabs").as_array().expect("tabs");
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0].get("split").to_qstring(), "down");
        assert_eq!(tabs[0].get("terminals").as_array().unwrap().len(), 2);
        assert_eq!(
            tabs[1].get("terminals").at(0).get("label").to_qstring(),
            "Serwer"
        );
    }

    // After restart: lazy restoration when thread is opened.
    let mut after = TerminalRegistry::new(host.clone());
    let bytes = stored.borrow().clone();
    after.set_layout_storage(move || bytes, None);
    assert_eq!(after.saved_count(), 2);
    assert_eq!(after.session_count(), 0);

    let _ = after.thread("AI/Wątek.md", "/tmp/root");
    assert_eq!(after.saved_count(), 1);
    let server = {
        let t = after.find("AI/Wątek.md").unwrap();
        assert_eq!(t.count(), 2);
        assert_eq!(t.current_index(), Some(0));
        assert_eq!(t.group(0).unwrap().count(), 2);
        assert_eq!(t.group(0).unwrap().orientation(), Orientation::Vertical);
        t.group(1).unwrap().at(0).unwrap()
    };
    let server_pty = host.last_pty().expect("server pty");
    assert_eq!(server.borrow().label(), "Serwer");
    assert_eq!(server.borrow().command(), "");
    assert!(!server.borrow().is_busy());

    // First prompt output triggers typing the restored command (without Enter).
    server_pty.push_output(b"$ ");
    after.poll();
    assert_eq!(
        String::from_utf8(server_pty.all_written()).unwrap(),
        "echo gotowe-$((40+2)); sleep 100"
    );

    // Saved again: keeps the typed command and the untouched second thread.
    let again = after.layouts();
    let threads = again.value("threads").as_array().unwrap();
    assert_eq!(threads.len(), 2);
    assert_eq!(
        threads[0]
            .get("tabs")
            .at(1)
            .get("terminals")
            .at(0)
            .get("command")
            .to_qstring(),
        "echo gotowe-$((40+2)); sleep 100"
    );
    assert_eq!(threads[1].get("key").to_qstring(), "AI/Inny.md");

    // Rename & delete un-restored layouts.
    after.path_renamed("AI/Inny.md", "AI/Nowa nazwa.md");
    assert_eq!(
        after
            .layouts()
            .value("threads")
            .at(1)
            .get("key")
            .to_qstring(),
        "AI/Nowa nazwa.md"
    );
    after.path_removed("AI/Nowa nazwa.md");
    assert_eq!(after.saved_count(), 0);

    // Malformed settings skipped safely.
    let mut broken = TerminalRegistry::new(host.clone());
    let malformed = parse(
        br#"{"threads": [1, {"key": ""}, {"key": "a", "tabs": "x"}, {"key": "b", "tabs": [{"terminals": [{"folder": 5}]}]}]}"#,
    )
    .expect("json");
    broken.set_layouts(malformed.as_object().unwrap());
    assert_eq!(broken.saved_count(), 1);
    assert_eq!(broken.thread("b", "/tmp").unwrap().count(), 1);
    broken.set_layouts(&Object::new());
    assert_eq!(broken.saved_count(), 0);

    // Tab of four capped to limit of three; multi-line command recorded but not typed.
    let mut limited = TerminalRegistry::new(host.clone());
    limited.set_limits(10, 3);
    let mut four = Vec::new();
    let mut first_term = Object::new();
    first_term.insert("folder", "/tmp");
    first_term.insert("label", "");
    first_term.insert("command", "echo raz\necho dwa");
    four.push(Value::Object(first_term));
    for _ in 0..3 {
        let mut t = Object::new();
        t.insert("folder", "/tmp");
        t.insert("label", "");
        t.insert("command", "");
        four.push(Value::Object(t));
    }
    let mut tab = Object::new();
    tab.insert("split", "right");
    tab.insert("terminals", Value::Array(four));
    let mut thread_obj = Object::new();
    thread_obj.insert("key", "c");
    thread_obj.insert("tabs", Value::Array(vec![Value::Object(tab)]));
    let mut root = Object::new();
    root.insert("threads", Value::Array(vec![Value::Object(thread_obj)]));
    limited.set_layouts(&root);

    let ptys_before = host.ptys().len();
    let _ = limited.thread("c", "/tmp");
    assert_eq!(limited.session_count(), 3);
    assert_eq!(limited.find("c").unwrap().group(0).unwrap().count(), 3);
    let script = limited.find("c").unwrap().group(0).unwrap().at(0).unwrap();
    assert_eq!(script.borrow().label(), "echo raz echo dwa");
    assert_eq!(script.borrow().typed_command(), "echo raz\necho dwa");
    let script_pty = &host.ptys()[ptys_before];
    script_pty.push_output(b"$ ");
    limited.poll();
    assert!(script_pty.all_written().is_empty());
}
