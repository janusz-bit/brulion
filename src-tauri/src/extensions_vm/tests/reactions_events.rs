//! Event payload, privacy/encryption, and WASM plugin reaction tests.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;

use brulion_extensions::events::Origin;
use serde_json::json;
use tempfile::tempdir;

use crate::reactions::{News, WindowRoute};

use super::super::session::VmSession;
use super::policy_and_approval::WASM_ID;
use super::reactions_support::Notebook;
use super::{approve, hello_wasm_note, is_loaded, switches, wasm_note};

fn hooks_notebook(name: &str, perms: &[&str]) -> (Notebook, String) {
    let dir = tempdir().expect("temp vault");
    let plugins_dir = dir.path().join("Plugins");
    fs::create_dir_all(&plugins_dir).expect("create Plugins dir");
    let rel = format!("Plugins/{name}.md");
    let id = format!("wasm:{rel}");
    fs::write(
        dir.path().join(&rel),
        wasm_note("e2e_hooks.wasm", name, perms, ""),
    )
    .expect("write e2e_hooks plugin note");
    approve(dir.path(), &rel);
    let notebook = Notebook::opened(dir, switches(&[(&id, true)]));
    (notebook, id)
}

#[test]
fn every_event_comes_with_its_fields() {
    let (mut notebook, _id) = hooks_notebook("Słuchacz", &["write", "app", "ai"]);
    let report = notebook.session.report();
    assert_eq!(report.events.len(), 8, "{:?}", report.events);
    assert!(report.loaded && !report.untold && !report.turns);
    assert!(
        notebook.heard().is_empty(),
        "nothing happened since the notebook was opened"
    );

    notebook.write("Zadania.md", "- [ ] Nakarmić żółwia\n");
    notebook.changed(&["Zadania.md"], Origin::App);
    assert_eq!(
        notebook.heard(),
        ["change: by=; pages=Zadania; paths=Zadania.md; sources=app"]
    );
    notebook.write("Zadania.md", "- [x] Nakarmić żółwia ✅ 2026-12-23\n");
    notebook.changed(&["Zadania.md"], Origin::Other);
    let heard = notebook.heard();
    assert_eq!(heard.len(), 2, "{heard:?}");
    assert_eq!(
        heard[0],
        "change: by=; pages=Zadania; paths=Zadania.md; sources=other"
    );
    assert!(heard[1].starts_with("task: by=; "), "{}", heard[1]);
    for field in [
        "line=1",
        "page=Zadania",
        "path=Zadania.md",
        "plain=Nakarmić żółwia",
        "previous= ",
        "source=other",
        "task=x",
    ] {
        assert!(heard[1].contains(field), "{field}: {}", heard[1]);
    }

    notebook.write("journals/2026-12-23.md", "- Zażółć gęślą jaźń\n");
    notebook.changed(&["journals/2026-12-23.md"], Origin::Sync);
    let heard = notebook.heard();
    assert!(
        heard.iter().any(|l| l
            == "journal: by=; date=2026-12-23; page=2026-12-23; path=journals/2026-12-23.md; source=sync"),
        "{heard:?}"
    );

    notebook.react(News {
        saved: vec!["Zadania.md".to_owned()],
        ..News::default()
    });
    assert_eq!(notebook.heard(), ["save: page=Zadania; path=Zadania.md"]);

    let today = notebook.session.today();
    notebook.react(News {
        opened: true,
        ..News::default()
    });
    assert_eq!(notebook.heard(), [format!("open: date={today}")]);
    notebook.react(News {
        day: Some((
            jiff::civil::date(2026, 12, 24),
            jiff::civil::date(2026, 12, 22),
        )),
        ..News::default()
    });
    assert_eq!(
        notebook.heard(),
        ["day: date=2026-12-24; previous=2026-12-22"]
    );
}

#[test]
fn a_view_comes_with_what_it_shows_and_a_locked_note_with_its_files_name_alone() {
    let (mut notebook, _id) = hooks_notebook("Słuchacz", &["write", "app", "ai"]);
    notebook.write("Żółwie/Łąka.md", "- trawa\n");
    notebook.write("Skrytka.mdenc", "{\"hint\":\"imię kota\"}");
    notebook.changed(&["Żółwie/Łąka.md"], Origin::App);
    notebook.heard();
    let mut shows = |route: WindowRoute, before: &str| {
        notebook.react(News {
            route: Some((route, before.to_owned())),
            ..News::default()
        });
        notebook.heard()
    };
    let page = |path: &str| WindowRoute {
        view: "page".to_owned(),
        path: path.to_owned(),
        ..WindowRoute::default()
    };
    assert_eq!(
        shows(page("Żółwie/Łąka.md"), "journals"),
        ["route: page=Łąka; path=Żółwie/Łąka.md; previous=journals; view=page"]
    );
    assert_eq!(
        shows(page("Skrytka.mdenc"), "page"),
        ["route: page=Skrytka; path=Skrytka.mdenc; previous=page; view=page"]
    );
    let calendar = WindowRoute {
        view: "calendar".to_owned(),
        date: "2026-12-24".to_owned(),
        ..WindowRoute::default()
    };
    assert_eq!(
        shows(calendar, "page"),
        ["route: date=2026-12-24; previous=page; view=calendar"]
    );
    let drawing = WindowRoute {
        view: "canvas".to_owned(),
        path: "Rysunki/Żółw.canvas".to_owned(),
        ..WindowRoute::default()
    };
    assert_eq!(
        shows(drawing, "calendar"),
        ["route: path=Rysunki/Żółw.canvas; previous=calendar; view=canvas"]
    );
    let view = WindowRoute {
        view: "extension".to_owned(),
        extension: "wasm:Plugins/Tablica.md".to_owned(),
        name: "main".to_owned(),
        ..WindowRoute::default()
    };
    assert_eq!(
        shows(view, "canvas"),
        ["route: extension=wasm:Plugins/Tablica.md; name=main; previous=canvas; view=extension"]
    );
}

#[test]
fn an_encrypted_note_is_no_change_and_no_save_an_extension_hears_of() {
    let (mut notebook, _id) = hooks_notebook("Słuchacz", &["write", "app", "ai"]);
    notebook.write("Skrytka.mdenc", "{\"hint\":\"imię kota\"}");
    notebook.changed(&["Skrytka.mdenc"], Origin::App);
    notebook.write("Druga.encrypted", "{\"hint\":\"imię psa\"}");
    notebook.react(News {
        rest: Some(Origin::Sync),
        settled: true,
        ..News::default()
    });
    assert_eq!(notebook.heard(), Vec::<String>::new());
}

#[test]
fn an_extension_switched_off_or_changed_since_its_approval_hears_nothing() {
    let (mut notebook, id) = hooks_notebook("Słuchacz", &["write", "app", "ai"]);
    let rel = "Plugins/Słuchacz.md";
    let saved = || News {
        saved: vec!["Żółw.md".to_owned()],
        ..News::default()
    };
    notebook
        .session
        .react(vec![(id.to_owned(), false)], saved());
    assert!(notebook.heard().is_empty());
    assert!(notebook.session.report().events.is_empty());
    assert!(!is_loaded(&notebook.session, &id));

    notebook.session.react(vec![(id.to_owned(), true)], saved());
    assert_eq!(notebook.heard(), ["save: page=Żółw; path=Żółw.md"]);

    let changed = wasm_note(
        "e2e_hooks.wasm",
        "Słuchacz Zmieniony",
        &["write", "app", "ai"],
        "",
    );
    notebook.write(rel, &changed);
    notebook.react(News {
        named: BTreeMap::from([(rel.to_owned(), Origin::Sync)]),
        settled: true,
        ..saved()
    });
    assert!(notebook.heard().is_empty());
    assert!(notebook.session.report().events.is_empty());

    approve(notebook.dir.path(), rel);
    notebook.react(saved());
    assert_eq!(notebook.heard(), ["save: page=Żółw; path=Żółw.md"]);
}

#[test]
fn a_plugins_reactions_run_too() {
    let dir = tempdir().expect("temp vault");
    let note = brulion_wasm_plugins::pack_wasm_plugin_note(
        include_bytes!("../../../../rust/crates/brulion-wasm-plugins/tests/fixtures/listener.wasm"),
        &brulion_wasm_plugins::PackPluginOptions::default(),
    )
    .expect("pack the plugin note");
    fs::create_dir_all(dir.path().join("Wtyczki")).expect("the folder");
    fs::write(dir.path().join("Wtyczki/Słuchacz.md"), note).expect("the note");
    approve(dir.path(), "Wtyczki/Słuchacz.md");
    let id = "wasm:Wtyczki/Słuchacz.md";
    let mut notebook = Notebook::opened(dir, switches(&[(id, true)]));
    assert_eq!(
        notebook.session.report().events,
        BTreeSet::from(["save".to_owned(), "task".to_owned()])
    );
    notebook.write("Zadania.md", "- [ ] Nakarmić żółwia\n");
    notebook.changed(&["Zadania.md"], Origin::App);
    notebook.write("Zadania.md", "- [x] Nakarmić żółwia\n");
    notebook.react(News {
        named: BTreeMap::from([("Zadania.md".to_owned(), Origin::App)]),
        settled: true,
        saved: vec!["Zadania.md".to_owned()],
        ..News::default()
    });
    let texts: Vec<String> = notebook
        .console()
        .into_iter()
        .map(|line| line.text)
        .collect();
    assert_eq!(texts, ["Żółw słyszy", "Żółw słyszy"]);
}

#[test]
fn a_plugin_that_waits_for_the_user_is_not_called_meanwhile() {
    let dir = tempdir().expect("temp vault");
    fs::create_dir_all(dir.path().join("Plugins")).expect("the folder");
    fs::write(dir.path().join("Plugins/Hello.md"), hello_wasm_note()).expect("the note");
    approve(dir.path(), "Plugins/Hello.md");
    let mut notebook = Notebook::opened(dir, switches(&[(WASM_ID, true)]));
    assert!(notebook.session.held().is_empty());
    let asks = notebook.session.run_command(WASM_ID, "ask-note", None);
    let question = asks.question.expect("a question");
    assert_eq!(notebook.session.held(), HashSet::from([WASM_ID.to_owned()]));
    notebook
        .session
        .answer_suspended_question(question.serial, true, false, Some(&json!("żółw")));
    assert!(notebook.session.held().is_empty());
}

#[test]
fn a_plugin_whose_question_was_lost_reacts_again() {
    let dir = tempdir().expect("temp vault");
    fs::create_dir_all(dir.path().join("Plugins")).expect("the folder");
    fs::write(dir.path().join("Plugins/Hello.md"), hello_wasm_note()).expect("the note");
    approve(dir.path(), "Plugins/Hello.md");
    let asker_rel = "Plugins/Pytalski.md";
    let asker_id = "wasm:Plugins/Pytalski.md";
    fs::write(
        dir.path().join(asker_rel),
        wasm_note("e2e_smoke.wasm", "Pytalski", &["write", "app", "ai"], ""),
    )
    .expect("the plugin");
    approve(dir.path(), asker_rel);
    let on = switches(&[(WASM_ID, true), (asker_id, true)]);
    let mut notebook = Notebook::opened(dir, on);
    let session = &mut notebook.session;
    let ask = |session: &mut VmSession| {
        let asked = session.run_command(WASM_ID, "ask-note", None);
        asked.question.expect("a question").serial
    };
    let answer = |session: &mut VmSession, question: i64, is_wasm: bool| {
        session.answer_suspended_question(question, is_wasm, false, Some(&json!("żółw")))
    };

    // Its next command takes the place of the question nobody answered.
    let lost = ask(session);
    let next = session.run_command(WASM_ID, "hello", None);
    assert!(next.ok, "{:?}", next.error);
    assert!(session.held().is_empty());
    assert!(!answer(session, lost, true).ok, "it is asked no longer");
    ask(session);
    let second = ask(session);
    assert!(answer(session, second, true).ok);
    assert!(session.held().is_empty());

    // So does the question of another extension: the window shows one at a time.
    ask(session);
    let asked = session.run_command(asker_id, "ask-flow", None);
    assert!(!session.held().contains(WASM_ID));
    assert!(session.held().contains(asker_id));
    let question = asked.question.expect("a question").serial;
    let next_q = answer(session, question, true);
    assert!(next_q.ok, "{:?}", next_q.error);
    let q2 = next_q.question.expect("choose question").serial;
    let _ = session.answer_suspended_question(q2, true, true, None);
    assert!(session.held().is_empty());

    // The window that showed it was loaded again.
    ask(session);
    session.cancel_questions(|_| true);
    assert!(session.held().is_empty());
    assert!(session.run_command(WASM_ID, "hello", None).ok);
}
