//! Pure-Rust reaction queue and optimistic-concurrency tests (`Reactions` + `NotebookHost`),
//! over a notebook in memory (no Luau VM): every event with its fields and where it comes from, no
//! echo, a chain of plugins answering each other that ends, a failing one taken off, and bursts
//! that never make more calls than the bounds.

mod common;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use brulion_extensions::events::{ChangeBatch, Origin};
use brulion_extensions::host::{BlockQuery, Host};
use brulion_extensions::reactions::{Hook, LeftOut, Reactions, Step, Turn, page_event};
use brulion_extensions::{HookInfo, Variant, VariantMap, vtext};
use brulion_vault::ChangeSource;
use common::nb::{Nb, nov_14, options_at};

type HookFn = Box<dyn FnMut(&mut Nb, &VariantMap) -> Result<(), String>>;

struct HookEntry {
    hook: Hook,
    run: HookFn,
}

/// The app's part: plugins registered with pure-Rust callbacks over `NotebookHost`, and what the
/// reactions ask for run against them.
struct App {
    nb: Nb,
    reactions: Reactions,
    hooks: Vec<HookEntry>,
    next_hook_id: i64,
    /// What happened to the notes since the last call.
    steps: Rc<RefCell<Vec<Step>>>,
    /// Every turn run, in order.
    ran: Vec<Turn>,
}

impl App {
    fn open(files: &[(&str, &str)]) -> App {
        let nb = Nb::open(
            files,
            brulion_extensions::notebookhost::Options {
                update_index: true,
                ..options_at(nov_14(), false)
            },
        );
        let steps = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&steps);
        nb.host.borrow_mut().on_written = Some(Box::new(move |extension, path| {
            seen.borrow_mut().push(Step::Written {
                extension: extension.to_owned(),
                path: path.to_owned(),
            });
        }));
        let seen = Rc::clone(&steps);
        nb.host.borrow_mut().on_outside_change = Some(Box::new(move |path, held, there| {
            seen.borrow_mut().push(Step::Outside {
                path: path.to_owned(),
                held,
                there,
            });
        }));
        App {
            nb,
            reactions: Reactions::default(),
            hooks: Vec::new(),
            next_hook_id: 1,
            steps,
            ran: Vec::new(),
        }
    }

    fn forget(&mut self, id: &str) {
        self.reactions.forget(id);
        self.hooks.retain(|entry| entry.hook.extension != id);
        self.hooks_changed();
    }

    fn add_hook(
        &mut self,
        extension: &str,
        event: &str,
        run: impl FnMut(&mut Nb, &VariantMap) -> Result<(), String> + 'static,
    ) {
        let id = self.next_hook_id;
        self.next_hook_id += 1;
        let hook = Hook::wasm(HookInfo {
            id,
            extension: extension.to_owned(),
            event: event.to_owned(),
        });
        self.hooks.push(HookEntry {
            hook,
            run: Box::new(run),
        });
        self.hooks_changed();
    }

    fn listen(&mut self, extension: &str, events: &[&str]) {
        self.forget(extension);
        for event in events {
            self.add_hook(extension, event, |_, _| Ok(()));
        }
    }

    fn hooks_changed(&mut self) {
        let hooks: Vec<Hook> = self.hooks.iter().map(|entry| entry.hook.clone()).collect();
        self.reactions.set_hooks(hooks);
        self.nb
            .index
            .borrow_mut()
            .record_replaced(self.reactions.follows_notes());
    }

    /// What a call of `extension` did reaches the reactions.
    fn settle(&mut self, depth: i64) {
        let steps = self.steps.take();
        let replaced = self.nb.index.borrow_mut().take_replaced();
        self.reactions
            .wrote(&steps, depth, replaced, &self.nb.index.borrow());
    }

    /// Runs a host action as `extension`, asserting success and settling reactions at depth 1.
    fn act(&mut self, act: impl FnOnce(&mut Nb) -> Result<(), String>) {
        let result = act(&mut self.nb);
        assert!(result.is_ok(), "{}", result.unwrap_err());
        self.settle(1);
    }

    /// A file written by anything but a plugin, and the app's word on who it was.
    fn outside(&mut self, path: &str, text: &str, origin: Origin) {
        self.nb.write_outside(path, text);
        self.tell(&[(path, origin)], None);
    }

    /// The user saves `text`, and the index has yet to read it.
    fn typed(&self, path: &str, text: &str) {
        let mut vault = self.nb.vault.borrow_mut();
        assert!(vault.write_text(path, text, ChangeSource::User), "{path}");
    }

    /// Runs `act` with `text` typed into the note at `path` right when `during` is replaced.
    fn typed_during<R>(
        &mut self,
        during: &str,
        (path, text): (&str, &str),
        act: impl FnOnce(&mut App) -> R,
    ) -> R {
        let fs = self.nb.fs.clone();
        let (file, text) = (format!("{}/{path}", common::nb::ROOT), text.to_owned());
        let write = Arc::new(move || assert!(fs.write_file(&file, text.as_bytes(), None)));
        self.nb
            .fs
            .refuse_replaces(Some(during), 1, true, "in use", Some(write));
        let result = act(self);
        self.nb.fs.refuse_replaces(None, 0, false, "", None);
        result
    }

    fn tell(&mut self, named: &[(&str, Origin)], rest: Option<Origin>) {
        let replaced = self.nb.index.borrow_mut().take_replaced();
        self.reactions.found(replaced);
        let named: BTreeMap<String, Origin> = named
            .iter()
            .map(|(path, origin)| ((*path).to_owned(), *origin))
            .collect();
        self.reactions.told(&named, rest, &self.nb.index.borrow());
    }

    /// Runs what waits, and what that brings, to the end; the calls taken off on the way.
    fn run(&mut self) -> Vec<Hook> {
        let mut taken_off = Vec::new();
        loop {
            self.reactions.flush();
            let Some(turn) = self.reactions.next(|_| false) else {
                return taken_off;
            };
            let ok = if let Some(entry) = self.hooks.iter_mut().find(|e| e.hook == turn.hook) {
                (entry.run)(&mut self.nb, &turn.event).is_ok()
            } else {
                false
            };
            self.settle(turn.depth + 1);
            if self.reactions.ended(&turn.hook, ok) {
                self.hooks.retain(|e| e.hook != turn.hook);
                taken_off.push(turn.hook.clone());
            }
            self.ran.push(turn);
            assert!(self.ran.len() < 2_000, "the reactions never end");
        }
    }

    fn ran(&self, extension: &str, event: &str) -> Vec<&Turn> {
        self.ran
            .iter()
            .filter(|t| t.hook.extension == extension && t.hook.event == event)
            .collect()
    }
}

fn strings(event: &VariantMap, key: &str) -> Vec<String> {
    event
        .get(key)
        .map(Variant::to_string_list)
        .unwrap_or_default()
}

fn text(event: &VariantMap, key: &str) -> String {
    event.get(key).map(Variant::to_qstring).unwrap_or_default()
}

fn block_ref(nb: &Nb, page: &str, index: usize) -> String {
    let blocks = nb.host.borrow_mut().blocks(&BlockQuery {
        page: page.to_owned(),
        ..BlockQuery::default()
    });
    match &blocks[index] {
        Variant::Map(map) => map.get("ref").map(Variant::to_qstring).unwrap_or_default(),
        other => panic!("expected block map, got {other:?}"),
    }
}

const DEFAULT_EVENTS: &[&str] = &["change", "task", "journal", "save"];

#[test]
fn a_change_a_task_and_a_daily_note_come_with_their_fields_and_origin() {
    let mut app = App::open(&[
        ("Żółwie/Dom.md", "- [ ] nakarmić żółwia\n- [ ] podlać\n"),
        ("Stara.md", "do usunięcia\n"),
    ]);
    app.listen("sluchacz", DEFAULT_EVENTS);

    app.outside(
        "Żółwie/Dom.md",
        "- [x] nakarmić żółwia ✅ 2026-11-14\n- [ ] podlać\n",
        Origin::App,
    );
    app.outside("journals/2026-11-14.md", "- Dzień dobry\n", Origin::Sync);
    app.nb.index.borrow_mut().remove("Stara.md");
    app.tell(&[("Stara.md", Origin::Other)], None);
    assert!(app.run().is_empty());

    let changes = app.ran("sluchacz", "change");
    assert_eq!(changes.len(), 1, "one burst is one event");
    let change = &changes[0].event;
    assert_eq!(
        strings(change, "paths"),
        ["Żółwie/Dom.md", "journals/2026-11-14.md", "Stara.md"]
    );
    assert_eq!(strings(change, "pages"), ["Dom", "2026-11-14", "Stara"]);
    assert_eq!(strings(change, "sources"), ["app", "sync", "other"]);
    assert!(strings(change, "by").is_empty());

    let tasks = app.ran("sluchacz", "task");
    assert_eq!(tasks.len(), 1, "the other task did not change");
    let task = &tasks[0].event;
    assert_eq!(text(task, "task"), "x");
    assert_eq!(text(task, "previous"), " ");
    assert_eq!(text(task, "plain"), "nakarmić żółwia");
    assert_eq!(text(task, "path"), "Żółwie/Dom.md");
    assert_eq!(text(task, "source"), "app");
    assert_eq!(text(task, "by"), "");

    let days = app.ran("sluchacz", "journal");
    assert_eq!(days.len(), 1);
    assert_eq!(text(&days[0].event, "date"), "2026-11-14");
    assert_eq!(text(&days[0].event, "source"), "sync");
}

#[test]
fn a_text_that_came_back_is_no_change_and_neither_is_a_file_that_is_no_note() {
    let mut app = App::open(&[("Dom.md", "żółw\n")]);
    app.listen("sluchacz", DEFAULT_EVENTS);
    app.nb.write_outside("Dom.md", "żaba\n");
    app.nb.write_outside("Dom.md", "żółw\n");
    app.nb.write_outside("Tablica.canvas", "{\"nodes\":[]}");
    app.tell(
        &[("Dom.md", Origin::App), ("Tablica.canvas", Origin::App)],
        None,
    );
    app.run();
    assert!(app.ran.is_empty(), "{:?}", app.ran);
}

#[test]
fn changes_wait_until_somebody_is_named_for_them() {
    let mut app = App::open(&[("A.md", "a\n"), ("B.md", "b\n")]);
    app.listen("sluchacz", DEFAULT_EVENTS);
    app.nb.write_outside("A.md", "aa\n");
    app.nb.write_outside("B.md", "bb\n");
    app.tell(&[("A.md", Origin::App)], None);
    app.run();
    assert_eq!(
        strings(&app.ran("sluchacz", "change")[0].event, "paths"),
        ["A.md"]
    );
    assert!(app.reactions.has_found(), "B.md has nobody yet");

    app.tell(&[], Some(Origin::Sync));
    assert!(!app.reactions.has_found());
    app.run();
    let later = &app.ran("sluchacz", "change")[1].event;
    assert_eq!(strings(later, "paths"), ["B.md"]);
    assert_eq!(strings(later, "sources"), ["sync"]);
}

#[test]
fn an_extension_never_hears_its_own_write_and_every_other_does() {
    let mut app = App::open(&[("Lista.md", "- [ ] kupić żółwia\n")]);
    app.listen("pisarz", &["change", "task"]);
    app.listen("sluchacz", DEFAULT_EVENTS);
    app.act(|nb| {
        nb.host
            .borrow_mut()
            .write("pisarz", "Lista", "- [x] kupić żółwia\n")
    });
    app.run();
    assert!(app.ran("pisarz", "change").is_empty(), "no echo");
    assert!(app.ran("pisarz", "task").is_empty(), "no echo");

    let heard = app.ran("sluchacz", "task");
    assert_eq!(heard.len(), 1);
    assert_eq!(text(&heard[0].event, "source"), "extension");
    assert_eq!(text(&heard[0].event, "by"), "pisarz");
    assert_eq!(
        strings(&app.ran("sluchacz", "change")[0].event, "by"),
        ["pisarz"]
    );
}

#[test]
fn what_the_user_wrote_before_an_extension_wrote_the_same_page_is_still_heard_by_it() {
    let mut app = App::open(&[("Lista.md", "- [ ] kupić żółwia\n")]);
    app.listen("pisarz", &["change", "task"]);
    // The user's tick is on the disk, but the app has not said yet that it was the user's.
    app.nb.write_outside("Lista.md", "- [x] kupić żółwia\n");
    let replaced = app.nb.index.borrow_mut().take_replaced();
    app.reactions.found(replaced);
    app.act(|nb| {
        nb.host
            .borrow_mut()
            .append_to_page("pisarz", "Lista", "- dopisane")
    });
    app.tell(&[("Lista.md", Origin::App)], None);
    app.run();

    let tasks = app.ran("pisarz", "task");
    assert_eq!(tasks.len(), 1, "the tick was not its own");
    assert_eq!(text(&tasks[0].event, "source"), "app");
    assert_eq!(
        strings(&app.ran("pisarz", "change")[0].event, "sources"),
        ["app"]
    );
    assert_eq!(app.nb.file("Lista.md"), "- [x] kupić żółwia\n- dopisane\n");
}

/// The one task `extension` heard of: its status now, its origin and its writer.
fn heard_task(app: &App, extension: &str) -> (String, String, String) {
    let heard = app.ran(extension, "task");
    assert_eq!(heard.len(), 1, "{extension}: {heard:?}");
    let event = &heard[0].event;
    (
        text(event, "task"),
        text(event, "source"),
        text(event, "by"),
    )
}

#[test]
fn a_tick_an_extension_first_sees_when_it_writes_the_note_is_the_users() {
    let ticked = "- [x] kupić żółwia\n- żaba\n";
    for (name, after) in [
        ("dopisz", format!("{ticked}- dopisane\n")),
        (
            "ustaw",
            "- [x] kupić żółwia\n- żaba\n  ile:: 2\n".to_owned(),
        ),
    ] {
        let mut app = App::open(&[("Lista.md", "- [ ] kupić żółwia\n- żaba\n")]);
        app.listen("pisarz", &["change", "task"]);
        app.listen("sluchacz", DEFAULT_EVENTS);
        app.typed("Lista.md", ticked);
        app.act(|nb| {
            if name == "dopisz" {
                nb.host
                    .borrow_mut()
                    .append_to_page("pisarz", "Lista", "- dopisane")
            } else {
                let bref = block_ref(nb, "Lista", 1);
                nb.host
                    .borrow_mut()
                    .set_property("pisarz", &bref, "ile", "2")
                    .map(|_| ())
            }
        });
        assert_eq!(app.nb.on_disk("Lista.md"), after);
        assert!(app.reactions.has_found(), "{name}: nobody is named yet");
        app.tell(&[("Lista.md", Origin::App)], None);
        app.run();

        for extension in ["pisarz", "sluchacz"] {
            let heard = heard_task(&app, extension);
            assert_eq!(heard, ("x".into(), "app".into(), String::new()), "{name}");
        }
        assert_eq!(app.ran("pisarz", "task")[0].depth, 0, "{name}");
        let changes = app.ran("sluchacz", "change");
        assert_eq!(strings(&changes[0].event, "sources"), ["extension", "app"]);
        let own = app.ran("pisarz", "change");
        assert_eq!(strings(&own[0].event, "sources"), ["app"], "{name}");
    }
}

#[test]
fn a_page_changed_since_it_was_read_is_not_written_over() {
    let mut app = App::open(&[("Lista.md", "- [ ] kupić żółwia\n")]);
    app.listen("pisarz", &["change", "task"]);
    app.listen("sluchacz", DEFAULT_EVENTS);
    app.typed("Lista.md", "- [x] kupić żółwia\n");
    let refused = app
        .nb
        .host
        .borrow_mut()
        .write("pisarz", "Lista", "- [ ] kupić żółwia\n")
        .unwrap_err();
    assert!(refused.contains("stale:"), "{refused}");
    assert_eq!(app.nb.on_disk("Lista.md"), "- [x] kupić żółwia\n");
    app.settle(1);
    app.tell(&[("Lista.md", Origin::App)], None);
    app.run();
    let users = ("x".to_owned(), "app".to_owned(), String::new());
    assert_eq!(heard_task(&app, "pisarz"), users);

    // Trying again is refused too, until the page is read: then it is the plugin's change.
    let again = app
        .nb
        .host
        .borrow_mut()
        .write("pisarz", "Lista", "- [ ] kupić żółwia\n")
        .unwrap_err();
    assert!(again.contains("stale:"), "{again}");
    let _ = app.nb.host.borrow_mut().read("Lista");
    app.act(|nb| {
        nb.host
            .borrow_mut()
            .write("pisarz", "Lista", "- [ ] kupić żółwia\n")
    });
    app.run();
    assert_eq!(app.nb.on_disk("Lista.md"), "- [ ] kupić żółwia\n");
    let told = app.ran("sluchacz", "task");
    assert_eq!(told.len(), 2);
    assert_eq!(text(&told[1].event, "source"), "extension");
}

#[test]
fn a_line_added_first_does_not_let_an_old_text_go_over_the_users() {
    for (n, use_append) in [(0, true), (1, false)] {
        let mut app = App::open(&[("Lista.md", "- [ ] kupić żółwia\n- żaba\n")]);
        app.listen("pisarz", &["change", "task"]);
        let typed = format!("- [ ] kupić żółwia\n- żaba\n- od użytkownika {n}\n");
        app.typed("Lista.md", &typed);
        let old = app.nb.host.borrow_mut().read("Lista").unwrap();
        if use_append {
            app.nb
                .host
                .borrow_mut()
                .append_to_page("pisarz", "Lista", "- dopisane")
                .unwrap();
        } else {
            let bref = block_ref(&app.nb, "Lista", 0);
            app.nb
                .host
                .borrow_mut()
                .set_task("pisarz", &bref, "x")
                .unwrap();
        }
        let refused = app
            .nb
            .host
            .borrow_mut()
            .write("pisarz", "Lista", &format!("{old}- nowe\n"))
            .unwrap_err();
        assert!(refused.contains("stale:"), "{refused}");
        let there = app.nb.on_disk("Lista.md");
        assert!(
            there.contains(&format!("- od użytkownika {n}\n")),
            "{there}"
        );

        // Read again it goes on from what is there.
        let latest = app.nb.host.borrow_mut().read("Lista").unwrap();
        app.nb
            .host
            .borrow_mut()
            .write("pisarz", "Lista", &format!("{latest}- nowe\n"))
            .unwrap();
        assert_eq!(app.nb.on_disk("Lista.md"), format!("{there}- nowe\n"));
    }

    // Its own line alone is no reason to look again.
    let mut app = App::open(&[("Lista.md", "- [ ] kupić żółwia\n- żaba\n")]);
    app.listen("pisarz", &["change", "task"]);
    let old = app.nb.host.borrow_mut().read("Lista").unwrap();
    app.nb
        .host
        .borrow_mut()
        .append_to_page("pisarz", "Lista", "- a")
        .unwrap();
    assert!(
        app.nb
            .host
            .borrow_mut()
            .write("pisarz", "Lista", &old)
            .is_ok()
    );
}

#[test]
fn a_write_of_the_user_begins_the_turns_with_the_outside_anew() {
    let mut app = App::open(&[("Lista.md", "- żaba\n")]);
    app.listen("pisarz", &["change", "task"]);
    let most = Reactions::MAX_RETURNS;
    for turn in 0..most * 2 {
        app.act(|nb| {
            nb.host
                .borrow_mut()
                .append_to_page("pisarz", "Lista", "- dopisane")
        });
        app.outside("Lista.md", &format!("- z telefonu {turn}\n"), Origin::Sync);
        if turn % most == most - 1 {
            app.outside("Lista.md", &format!("- tutaj {turn}\n"), Origin::App);
        }
    }
    app.run();
    assert_eq!(app.reactions.take_left_out().returned, 0);
    for turn in 0..=most {
        app.act(|nb| {
            nb.host
                .borrow_mut()
                .append_to_page("pisarz", "Lista", "- dopisane")
        });
        app.outside("Lista.md", &format!("- z komputera {turn}\n"), Origin::Sync);
    }
    assert!(app.reactions.has_burst());
    app.run();
    assert_eq!(app.reactions.take_left_out().returned, 1);
}

#[test]
fn a_burst_for_every_hook_there_may_be_is_told_quickly() {
    let hooks = (0..256).map(|n| Hook {
        luau: None,
        extension: format!("r{n}"),
        event: "journal".into(),
    });
    let mut app = App::open(&[]);
    app.reactions.set_hooks(hooks.collect());
    app.nb.index.borrow_mut().record_replaced(true);
    for n in 0..250 {
        let day = nov_14()
            .date()
            .checked_sub(jiff::Span::new().days(n))
            .unwrap();
        app.nb
            .index
            .borrow_mut()
            .update(&format!("journals/{day}.md"), "- gęś\n");
    }
    app.tell(&[], Some(Origin::Sync));
    let started = std::time::Instant::now();
    app.reactions.flush();
    assert!(started.elapsed().as_secs() < 3, "{:?}", started.elapsed());
    let mut calls = 0;
    while calls < 256 && app.reactions.next(|_| false).is_some() {
        calls += 1;
    }
    assert_eq!(calls, 256);
}

#[test]
fn a_page_taken_away_since_the_index_read_it_is_not_made_again() {
    let mut app = App::open(&[("Lista.md", "- [ ] kupić żółwia\n")]);
    app.listen("pisarz", &["change", "task"]);
    // Encrypted by the app at this moment: the plain file is gone, and the index still has it.
    let file = format!("{}/Lista.md", common::nb::ROOT);
    assert!(brulion_vault::VaultFs::remove_file(&app.nb.fs, &file));
    for _ in 0..2 {
        let refused = app
            .nb
            .host
            .borrow_mut()
            .write("pisarz", "Lista", "- [ ] kupić żółwia\n")
            .unwrap_err();
        assert!(refused.contains("stale:"), "{refused}");
        assert!(!app.nb.vault.borrow_mut().exists("Lista.md"));
    }
    // A plugin that looked and found nothing may make a new one.
    assert!(app.nb.host.borrow_mut().read("Lista").is_none());
    app.nb
        .host
        .borrow_mut()
        .write("pisarz", "Lista", "- nowa")
        .unwrap();
    assert_eq!(app.nb.on_disk("Lista.md"), "- nowa");
}

#[test]
fn a_page_found_to_be_gone_is_refused_by_its_other_names_too() {
    let secret = "---\naliases: [Skrytka]\n---\n- tajne\n";
    for follows in [true, false] {
        let mut app = App::open(&[("Dom/Sejf.md", secret), ("Praca/Sejf.md", "- praca\n")]);
        // (With a reaction to changes the host tells of what others did, and else it does not.)
        let event = if follows { "change" } else { "open" };
        app.listen("pisarz", &[event]);
        assert_eq!(app.nb.index.borrow().records_replaced(), follows);
        let file = format!("{}/Dom/Sejf.md", common::nb::ROOT);
        assert!(brulion_vault::VaultFs::remove_file(&app.nb.fs, &file));
        let text = app
            .nb
            .host
            .borrow_mut()
            .read("Dom/Sejf.md")
            .unwrap_or_default();
        for name in ["Dom/Sejf.md", "Sejf", "skrytka"] {
            let w = app
                .nb
                .host
                .borrow_mut()
                .write("pisarz", name, &text)
                .unwrap_err();
            assert!(w.contains("stale"), "{name} write: {w}");
            let a = app
                .nb
                .host
                .borrow_mut()
                .append_to_page("pisarz", name, &text)
                .unwrap_err();
            assert!(a.contains("stale"), "{name} append: {a}");
        }
        assert_eq!(app.nb.on_disk("Praca/Sejf.md"), "- praca\n");
        assert!(!app.nb.vault.borrow_mut().exists("Skrytka.md"));
        // The other page by its own path, and each name once it was read again, are written.
        app.nb
            .host
            .borrow_mut()
            .append_to_page("pisarz", "Praca/Sejf", "- a")
            .unwrap();
        let _ = app.nb.host.borrow_mut().read("Sejf");
        app.nb
            .host
            .borrow_mut()
            .write("pisarz", "sejf", "- b")
            .unwrap();
        assert_eq!(app.nb.on_disk("Praca/Sejf.md"), "- b");
    }
}

#[test]
fn a_name_that_led_nowhere_is_no_permission_for_the_page_it_leads_to_later() {
    let mut app = App::open(&[("Inna.md", "- inna\n")]);
    app.listen("pisarz", &["change"]);
    assert!(app.nb.host.borrow_mut().read("Sejf").is_none());
    app.nb
        .host
        .borrow_mut()
        .write("pisarz", "Dom/Sejf", "- tajne")
        .unwrap();
    // Meanwhile that page is encrypted, and another of its title comes.
    let before = app.nb.index.borrow().names_now();
    let secret = format!("{}/Dom/Sejf.md", common::nb::ROOT);
    assert!(brulion_vault::VaultFs::remove_file(&app.nb.fs, &secret));
    app.nb.index.borrow_mut().remove("Dom/Sejf.md");
    let other = format!("{}/Praca/Sejf.md", common::nb::ROOT);
    assert!(app.nb.fs.write_file(&other, "- praca\n".as_bytes(), None));
    app.nb
        .index
        .borrow_mut()
        .update("Praca/Sejf.md", "- praca\n");
    let now = app.nb.index.borrow().names_now();
    let seen = Rc::clone(&app.nb.host.borrow().seen);
    seen.borrow_mut().others_changed_names(before, &now);

    let refused = app
        .nb
        .host
        .borrow_mut()
        .append_to_page("pisarz", "Sejf", "- x")
        .unwrap_err();
    assert!(refused.contains("stale:"), "{refused}");
    assert_eq!(app.nb.on_disk("Praca/Sejf.md"), "- praca\n");
}

#[test]
fn a_gone_page_in_a_folder_named_like_a_heading_leads_to_no_other() {
    // ("C# i ja/Bieg.md" is a path while the page is there, and then a link to "C".)
    let app = App::open(&[
        ("C# i ja/Bieg.md", "- tajne\n"),
        ("C.md", "- inna\n"),
        (" X/Żółw.md", "- spacja\n"),
        ("X/Żółw.md", "- bez\n"),
    ]);
    let file = format!("{}/C# i ja/Bieg.md", common::nb::ROOT);
    assert!(brulion_vault::VaultFs::remove_file(&app.nb.fs, &file));
    let text = app
        .nb
        .host
        .borrow_mut()
        .read("C# i ja/Bieg.md")
        .unwrap_or_default();
    assert!(
        app.nb
            .host
            .borrow_mut()
            .write("pisarz", "C# i ja/Bieg.md", &text)
            .is_err()
    );
    assert!(
        app.nb
            .host
            .borrow_mut()
            .write("pisarz", "C# i ja/Bieg.md", &text)
            .is_err()
    );
    let _ = app.nb.host.borrow_mut().read(" X/Żółw.md");
    app.nb
        .host
        .borrow_mut()
        .write("pisarz", "X/Żółw.md", "- nowe")
        .unwrap();
    assert_eq!(app.nb.on_disk("C.md"), "- inna\n");
    assert_eq!(app.nb.on_disk("X/Żółw.md"), "- nowe");
}

#[test]
fn a_day_is_not_made_for_a_line_that_may_not_be_written_and_its_template_counts() {
    let app = App::open(&[]);
    let asked = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&asked);
    app.nb.host.borrow_mut().on_may_write = Some(Box::new(move |_, grown| {
        seen.borrow_mut().push(grown);
        if grown > 100 {
            Err("too much".into())
        } else {
            Ok(())
        }
    }));
    let long = "ż".repeat(100);
    let refused = app
        .nb
        .host
        .borrow_mut()
        .append_to_journal("pisarz", "2026-11-14", &long)
        .unwrap_err();
    assert!(refused.contains("too much"), "{refused}");
    assert!(!app.nb.vault.borrow_mut().exists("journals/2026-11-14.md"));
    app.nb
        .host
        .borrow_mut()
        .append_to_journal("pisarz", "2026-11-14", "- żółw")
        .unwrap();
    assert_eq!(asked.borrow().len(), 2, "each line is asked about once");
}

#[test]
fn a_burst_of_twenty_thousand_pages_is_one_event_made_quickly() {
    let mut app = App::open(&[]);
    app.reactions.set_hooks(vec![
        Hook {
            luau: Some(1),
            extension: "sluchacz".into(),
            event: "change".into(),
        },
        Hook {
            luau: Some(2),
            extension: "sluchacz".into(),
            event: "change".into(),
        },
    ]);
    app.nb.index.borrow_mut().record_replaced(true);
    for n in 0..20_000 {
        app.nb
            .index
            .borrow_mut()
            .update(&format!("Żółwie/{n}.md"), "- gęś\n");
    }
    app.tell(&[], Some(Origin::Sync));
    let started = std::time::Instant::now();
    app.reactions.flush();
    assert!(
        started.elapsed().as_millis() < 1_500,
        "{:?}",
        started.elapsed()
    );
    let first = app.reactions.next(|_| false).expect("a call");
    let second = app.reactions.next(|_| false).expect("a call");
    assert_eq!(strings(&first.event, "paths").len(), 20_000);
    assert!(Arc::ptr_eq(&first.event, &second.event), "kept once");
}

#[test]
fn a_tick_that_comes_while_an_extension_writes_is_the_users() {
    // Between the reading of the note and its replacement …
    let mut app = App::open(&[("Lista.md", "- [ ] kupić żółwia\n")]);
    app.listen("pisarz", &["change", "task"]);
    let ticked = ("Lista.md", "- [x] kupić żółwia\n");
    app.typed_during("Lista.md", ticked, |app| {
        app.act(|nb| {
            nb.host
                .borrow_mut()
                .append_to_page("pisarz", "Lista", "- dopisane")
        });
    });
    assert_eq!(
        app.nb.on_disk("Lista.md"),
        "- [x] kupić żółwia\n- dopisane\n"
    );
    app.tell(&[("Lista.md", Origin::App)], None);
    app.run();
    let users = ("x".to_owned(), "app".to_owned(), String::new());
    assert_eq!(heard_task(&app, "pisarz"), users);

    // … and between two writes of one call.
    let mut app = App::open(&[("Lista.md", "- [ ] kupić żółwia\n"), ("Inna.md", "")]);
    app.listen("pisarz", &["change", "task"]);
    app.listen("sluchacz", DEFAULT_EVENTS);
    let ticked = ("Lista.md", "- [x] kupić żółwia\n- raz\n");
    app.typed_during("Inna.md", ticked, |app| {
        app.act(|nb| {
            nb.host
                .borrow_mut()
                .append_to_page("pisarz", "Lista", "- raz")?;
            nb.host
                .borrow_mut()
                .append_to_page("pisarz", "Inna", "- pomiędzy")?;
            nb.host
                .borrow_mut()
                .append_to_page("pisarz", "Lista", "- dwa")
        });
    });
    assert_eq!(
        app.nb.on_disk("Lista.md"),
        "- [x] kupić żółwia\n- raz\n- dwa\n"
    );
    app.tell(&[("Lista.md", Origin::App)], None);
    app.run();
    for extension in ["pisarz", "sluchacz"] {
        assert_eq!(heard_task(&app, extension), users);
    }
    let own = app.ran("pisarz", "change");
    assert_eq!(own.len(), 1);
    assert_eq!(strings(&own[0].event, "paths"), ["Lista.md"]);
}

#[test]
fn a_daily_note_an_extension_makes_is_its_own() {
    let mut app = App::open(&[]);
    app.listen("pisarz", &["journal"]);
    app.listen("sluchacz", DEFAULT_EVENTS);
    app.act(|nb| {
        nb.host
            .borrow_mut()
            .append_to_journal("pisarz", "2026-11-14", "- żółw")
    });
    assert!(!app.reactions.has_found(), "nobody else had a hand in it");
    app.run();
    assert!(app.ran("pisarz", "journal").is_empty());
    let days = app.ran("sluchacz", "journal");
    assert_eq!(days.len(), 1);
    assert_eq!(text(&days[0].event, "date"), "2026-11-14");
    assert_eq!(text(&days[0].event, "source"), "extension");
    assert_eq!(text(&days[0].event, "by"), "pisarz");

    // One another program made at that moment, which the index does not know yet, is not.
    app.typed("journals/2026-11-15.md", "- z telefonu\n");
    app.nb
        .host
        .borrow_mut()
        .append_to_journal("pisarz", "2026-11-15", "- ważka")
        .unwrap();
    app.settle(1);
    app.tell(&[], Some(Origin::Sync));
    app.run();
    let heard = app.ran("pisarz", "journal");
    assert_eq!(heard.len(), 1);
    assert_eq!(text(&heard[0].event, "source"), "sync");
    assert_eq!(
        app.nb.on_disk("journals/2026-11-15.md"),
        "- z telefonu\n- ważka\n"
    );
}

#[test]
fn extensions_answering_each_other_stop_after_four_rounds() {
    let mut app = App::open(&[("Dom.md", "żółw\n")]);
    app.add_hook("jeden", "change", |nb, _| {
        let current = nb.host.borrow_mut().read("Od jednego").unwrap_or_default();
        nb.host
            .borrow_mut()
            .write("jeden", "Od jednego", &format!("{current}x"))
    });
    app.add_hook("dwa", "change", |nb, _| {
        let current = nb.host.borrow_mut().read("Od dwóch").unwrap_or_default();
        nb.host
            .borrow_mut()
            .write("dwa", "Od dwóch", &format!("{current}x"))
    });
    app.outside("Dom.md", "żółw i żaba\n", Origin::App);
    app.run();

    let depths: Vec<i64> = app.ran.iter().map(|t| t.depth).collect();
    assert_eq!(depths.iter().max(), Some(&ChangeBatch::MAX_DEPTH));
    let left_out = app.reactions.take_left_out();
    assert!(left_out.too_deep > 0, "the last answers were not passed on");
    assert_eq!(left_out.too_many, 0);
    assert_eq!(app.reactions.take_left_out(), LeftOut::default());

    // The next change of the user starts a chain of its own.
    let before = app.ran.len();
    app.outside("Dom.md", "żółw, żaba i ważka\n", Origin::App);
    app.run();
    assert!(app.ran.len() > before);
}

#[test]
fn a_reaction_that_fails_three_times_in_a_row_is_taken_off_until_it_is_loaded_again() {
    let mut app = App::open(&[("Dom.md", "żółw\n")]);
    app.add_hook("psuja", "save", |_, event| {
        if text(event, "page") == "Zła" {
            Err("nie umiem".into())
        } else {
            Ok(())
        }
    });
    app.add_hook("psuja", "change", |_, _| Ok(()));
    let bad = page_event("Zła.md");
    let good = page_event("Dobra.md");
    for event in [&bad, &bad, &good, &bad, &bad] {
        app.reactions.raise("save", event, None);
        assert!(app.run().is_empty(), "never three in a row");
    }
    app.reactions.raise("save", &bad, None);
    let off = app.run();
    assert_eq!(off.len(), 1);
    assert_eq!(
        (off[0].extension.as_str(), off[0].event.as_str()),
        ("psuja", "save")
    );

    app.reactions.raise("save", &good, None);
    app.run();
    assert_eq!(app.ran("psuja", "save").len(), 6, "taken off");
    app.outside("Dom.md", "żaba\n", Origin::App);
    app.run();
    assert_eq!(app.ran("psuja", "change").len(), 1, "its other one stays");

    app.forget("psuja");
    app.add_hook("psuja", "save", |_, _| Ok(()));
    app.reactions.raise("save", &good, None);
    app.run();
    assert_eq!(app.ran("psuja", "save").len(), 7, "loaded again");
}

#[test]
fn a_plugins_reaction_taken_off_stays_off_though_its_manifest_names_it() {
    let hook = Hook {
        luau: None,
        extension: "wasm:Wtyczki/Żółw.md".into(),
        event: "save".into(),
    };
    let mut reactions = Reactions::default();
    reactions.set_hooks(vec![hook.clone()]);
    for _ in 0..Reactions::MAX_FAILURES - 1 {
        assert!(!reactions.ended(&hook, false));
    }
    assert!(reactions.ended(&hook, false));
    reactions.set_hooks(vec![hook.clone()]);
    assert!(reactions.hooks().is_empty());

    reactions.forget(&hook.extension);
    reactions.set_hooks(vec![hook.clone()]);
    assert_eq!(reactions.hooks(), [hook]);
}

#[test]
fn a_burst_of_tasks_calls_a_reaction_at_most_two_hundred_times() {
    let (mut before, mut after) = (String::new(), String::new());
    for i in 0..ChangeBatch::MAX_TASKS + 30 {
        before.push_str(&format!("- [ ] zadanie {i}\n"));
        after.push_str(&format!("- [x] zadanie {i}\n"));
    }
    let mut app = App::open(&[("Dużo.md", &before)]);
    app.listen("sluchacz", DEFAULT_EVENTS);
    app.outside("Dużo.md", &after, Origin::Sync);
    app.run();
    assert_eq!(app.ran("sluchacz", "task").len(), ChangeBatch::MAX_TASKS);
    assert_eq!(app.ran("sluchacz", "change").len(), 1);
    assert_eq!(app.reactions.take_left_out().too_many, 30);
}

#[test]
fn a_sync_of_thousands_of_notes_is_one_change_and_the_newest_days() {
    let mut app = App::open(&[]);
    app.listen("sluchacz", DEFAULT_EVENTS);
    let mut day = jiff::civil::date(2020, 1, 1);
    let days = 2_000;
    for _ in 0..days {
        app.nb
            .index
            .borrow_mut()
            .update(&format!("journals/{day}.md"), "- żółw\n");
        day = day.tomorrow().unwrap();
    }
    app.tell(&[], Some(Origin::Sync));
    app.reactions.flush();
    // (A second burst while the first one still waits.)
    app.nb.write_outside("Dom.md", "żaba\n");
    app.tell(&[("Dom.md", Origin::Other)], None);
    app.run();

    let changes = app.ran("sluchacz", "change");
    assert_eq!(changes.len(), 1, "the later burst joins the one that waits");
    assert_eq!(strings(&changes[0].event, "paths").len(), days + 1);
    assert_eq!(strings(&changes[0].event, "sources"), ["sync", "other"]);
    let made = app.ran("sluchacz", "journal");
    assert_eq!(made.len(), Reactions::MAX_WAITING);
    let newest = day.yesterday().unwrap().to_string();
    assert_eq!(text(&made.last().unwrap().event, "date"), newest);
    assert_eq!(
        app.reactions.take_left_out().too_many,
        days - Reactions::MAX_WAITING
    );
}

#[test]
fn events_that_wait_join() {
    let mut app = App::open(&[]);
    app.listen("sluchacz", &["save", "open", "day", "timer", "route"]);
    app.listen("inny", &["timer"]);
    let route = |view: &str, previous: &str| {
        VariantMap::from([
            ("view".to_owned(), vtext(view)),
            ("previous".to_owned(), vtext(previous)),
        ])
    };
    for _ in 0..3 {
        app.reactions.raise("save", &page_event("Żółw.md"), None);
        app.reactions.raise("open", &VariantMap::new(), None);
    }
    app.reactions.raise("save", &page_event("Dom.md"), None);
    app.reactions
        .raise("route", &route("calendar", "page"), None);
    app.reactions
        .raise("route", &route("tasks", "calendar"), None);
    app.reactions
        .raise("timer", &VariantMap::new(), Some("inny"));
    app.run();
    let saves: Vec<String> = app
        .ran("sluchacz", "save")
        .iter()
        .map(|t| text(&t.event, "path"))
        .collect();
    assert_eq!(saves, ["Żółw.md", "Dom.md"]);
    assert_eq!(app.ran("sluchacz", "open").len(), 1);
    let routes = app.ran("sluchacz", "route");
    assert_eq!(routes.len(), 1);
    assert_eq!(*routes[0].event, route("tasks", "page"));
    assert!(app.ran("sluchacz", "timer").is_empty(), "another's timer");
    assert_eq!(app.ran("inny", "timer").len(), 1);
}

#[test]
fn a_held_extension_waits_while_the_others_go_on() {
    let mut app = App::open(&[]);
    app.listen("czeka", &["save"]);
    app.listen("idzie", &["save"]);
    app.reactions.raise("save", &page_event("Dom.md"), None);
    let held = |h: &Hook| h.extension == "czeka";
    assert_eq!(app.reactions.next(held).unwrap().hook.extension, "idzie");
    assert!(!app.reactions.has_turn(held));
    assert!(app.reactions.has_turn(|_| false));

    // Unloading the plugin drops what waits for it.
    app.forget("czeka");
    assert!(!app.reactions.has_turn(|_| false));
}

#[test]
fn a_notebook_without_a_listener_keeps_nothing() {
    let mut app = App::open(&[("Dom.md", "żółw\n")]);
    app.listen("cichy", &["save"]);
    assert!(!app.reactions.follows_notes());
    assert!(
        app.nb
            .vault
            .borrow_mut()
            .write_text("Dom.md", "żaba\n", ChangeSource::User)
    );
    app.nb.index.borrow_mut().update("Dom.md", "żaba\n");
    assert!(app.nb.index.borrow_mut().take_replaced().is_empty());
}

#[test]
fn a_folder_the_app_renamed_names_the_notes_in_it() {
    let mut app = App::open(&[("Łąka/Żaba.md", "rechot\n"), ("Dom.md", "żółw\n")]);
    app.listen("sluchacz", DEFAULT_EVENTS);
    app.nb.index.borrow_mut().remove("Łąka/Żaba.md");
    app.nb.write_outside("Staw/Żaba.md", "rechot\n");
    app.nb.write_outside("Dom.md", "żółwie\n");
    app.tell(&[("Łąka", Origin::App), ("Staw", Origin::App)], None);
    assert!(app.reactions.has_found(), "nobody was named for Dom.md");
    app.run();
    let changes = app.ran("sluchacz", "change");
    assert_eq!(changes.len(), 1);
    assert_eq!(
        strings(&changes[0].event, "paths"),
        ["Staw/Żaba.md", "Łąka/Żaba.md"]
    );
    assert_eq!(strings(&changes[0].event, "sources"), ["app"]);
}

#[test]
fn what_waits_can_be_dropped() {
    let mut app = App::open(&[("Dom.md", "- [ ] żółw\n")]);
    app.listen("sluchacz", DEFAULT_EVENTS);
    app.outside("Dom.md", "- [x] żółw\n", Origin::App);
    app.reactions.flush();
    app.reactions.raise("save", &page_event("Dom.md"), None);
    app.nb.write_outside("Dom.md", "- [ ] żółw\n");
    let replaced = app.nb.index.borrow_mut().take_replaced();
    app.reactions.found(replaced);
    app.reactions.drop_waiting();
    assert!(!app.reactions.has_found() && !app.reactions.has_burst());
    assert!(app.run().is_empty());
    assert!(app.ran.is_empty(), "{:?}", app.ran);
}

#[test]
fn two_devices_that_answer_each_other_through_the_sync_stop() {
    let page = "Dziennik zmian.md";
    let mut here = App::open(&[(page, "- początek\n")]);
    let mut there = App::open(&[(page, "- początek\n")]);
    for app in [&mut here, &mut there] {
        app.add_hook("dziennikarz", "change", move |nb, event| {
            if strings(event, "paths").iter().any(|p| p == page) {
                nb.host.borrow_mut().append_to_page(
                    "dziennikarz",
                    "Dziennik zmian",
                    "- zażółcone",
                )?;
            }
            Ok(())
        });
    }
    here.outside(page, "- początek\n- od użytkownika\n", Origin::App);
    here.run();
    let mut syncs = 0;
    while here.nb.on_disk(page) != there.nb.on_disk(page) {
        syncs += 1;
        assert!(syncs < 200, "they never stop");
        let (from, to) = if syncs % 2 == 1 {
            (&here, &mut there)
        } else {
            (&there, &mut here)
        };
        // (Syncthing is another program.)
        let origin = [Origin::Sync, Origin::Other][syncs % 2];
        let text = from.nb.on_disk(page);
        to.outside(page, &text, origin);
        to.run();
    }
    let left_out =
        here.reactions.take_left_out().returned + there.reactions.take_left_out().returned;
    assert_eq!(left_out, 1, "the console says so once");

    // What the user types here is heard as before, and so is another note.
    let before = here.ran("dziennikarz", "change").len();
    here.outside("Żółw.md", "- z telefonu\n", Origin::Sync);
    here.run();
    here.outside(page, "- od nowa\n", Origin::App);
    here.run();
    assert_eq!(here.ran("dziennikarz", "change").len(), before + 2);
    assert_eq!(here.nb.on_disk(page), "- od nowa\n- zażółcone\n");
}
