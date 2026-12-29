//! Event payload, privacy/encryption, chains, throttling, and plugin reaction tests.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use brulion_extensions::events::Origin;
use serde_json::json;
use tempfile::tempdir;

use crate::reactions::{News, ReactionFeed, WindowRoute};

use super::super::session::{ReactionWrites, VmNotebook, VmSession};
use super::super::{MAX_REACTION_ASKS, MAX_REACTION_WRITES, REACTION_WRITES_TIME};
use super::policy_and_approval::WASM_ID;
use super::reactions_support::{LISTENER, Notebook, in_every_language};
use super::{approve, hello_wasm_note, is_loaded, listed, switches};

#[test]
fn every_event_comes_with_its_fields() {
    let mut notebook = Notebook::new(&[("Słuchacz", "write", LISTENER)]);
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
    assert_eq!(
        heard[1],
        "journal: by=; date=2026-12-23; page=2026-12-23; path=journals/2026-12-23.md; \
         source=sync",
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
    let mut notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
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
        extension: "page:Tablica.md".to_owned(),
        name: "main".to_owned(),
        ..WindowRoute::default()
    };
    assert_eq!(
        shows(view, "canvas"),
        ["route: extension=page:Tablica.md; name=main; previous=canvas; view=extension"]
    );
}

#[test]
fn an_encrypted_note_is_no_change_and_no_save_an_extension_hears_of() {
    let mut notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
    notebook.write("Skrytka.mdenc", "{\"hint\":\"imię kota\"}");
    notebook.changed(&["Skrytka.mdenc"], Origin::App);
    // (A whole notebook read again finds it as little.)
    notebook.write("Druga.encrypted", "{\"hint\":\"imię psa\"}");
    notebook.react(News {
        rest: Some(Origin::Sync),
        settled: true,
        ..News::default()
    });
    assert_eq!(notebook.heard(), Vec::<String>::new());
}

#[test]
fn a_reaction_hears_of_no_write_of_its_own_and_a_chain_ends_after_four_rounds() {
    let echo =
        "brulion.on('change', function(e) brulion.appendToPage('Echo', '- ' .. e.paths[1]) end)";
    let mut notebook = Notebook::new(&[("Echo słucha", "write", echo)]);
    notebook.write("Żółw.md", "- tekst\n");
    let round = notebook.changed(&["Żółw.md"], Origin::App);
    assert_eq!(round.mutated_paths, ["Echo.md"]);
    while notebook.session.report().burst {
        notebook.changed(&[], Origin::App);
    }
    assert_eq!(notebook.text("Echo.md").matches("- ").count(), 1);

    let answers = |mine: &str, theirs: &str| {
        format!(
            "brulion.on('change', function(e)\n\
                 if table.find(e.paths, '{theirs}.md') then brulion.appendToPage('{mine}', '- raz') end\n\
             end)"
        )
    };
    let (ping, pong) = (answers("Ping", "Pong"), answers("Pong", "Ping"));
    let mut notebook = Notebook::new(&[("Gracz A", "write", &ping), ("Gracz B", "write", &pong)]);
    notebook.write("Ping.md", "- serw\n");
    notebook.changed(&["Ping.md"], Origin::App);
    let mut rounds = 1;
    while notebook.session.report().burst {
        assert!(rounds < 10, "the chain does not end");
        notebook.changed(&[], Origin::App);
        rounds += 1;
    }
    let hits = |page: &str| notebook.text(page).matches("- raz").count();
    // (Four answers are answered, the fifth is not.)
    assert_eq!((hits("Pong.md"), hits("Ping.md")), (3, 2));
    let heard = notebook.heard();
    assert_eq!(
        heard.len(),
        1,
        "the console says that it was stopped: {heard:?}"
    );
    assert!(
        in_every_language("Extensions answering", &["4", "1"]).contains(&heard[0]),
        "{heard:?}"
    );
}

#[test]
fn an_extension_switched_off_or_changed_since_its_approval_hears_nothing() {
    let mut notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
    let id = "page:Słuchacz.md";
    let saved = || News {
        saved: vec!["Żółw.md".to_owned()],
        ..News::default()
    };
    notebook
        .session
        .react(vec![(id.to_owned(), false)], saved());
    assert!(notebook.heard().is_empty());
    assert!(notebook.session.report().events.is_empty());
    assert!(!is_loaded(&notebook.session, id));

    // Switched on again it loads as new.
    notebook.session.react(vec![(id.to_owned(), true)], saved());
    assert_eq!(notebook.heard(), ["save: page=Żółw; path=Żółw.md"]);

    // Its page changed on the disk — a sync brought another version: not approved here.
    let other = notebook
        .text("Słuchacz.md")
        .replace("\": \" .. told(e)", "\": obce\"");
    assert!(other.contains("obce"));
    notebook.write("Słuchacz.md", &other);
    notebook.react(News {
        named: BTreeMap::from([("Słuchacz.md".to_owned(), Origin::Sync)]),
        settled: true,
        ..saved()
    });
    assert!(notebook.heard().is_empty());
    assert!(notebook.session.report().events.is_empty());

    // Approved, it hears again.
    approve(notebook.dir.path(), "Słuchacz.md");
    notebook.react(saved());
    assert_eq!(notebook.heard(), ["save: obce"]);
}

#[test]
fn a_reaction_that_fails_three_times_is_taken_off_and_the_console_says_so() {
    let mut notebook = Notebook::new(&[(
        "Zawodny żółw",
        "",
        "brulion.on('save', function(e) error('nie udało się') end)\n\
         brulion.on('save', function(e) return 'drugi działa' end)",
    )]);
    for _ in 0..4 {
        notebook.react(News {
            saved: vec!["Żółw.md".to_owned()],
            ..News::default()
        });
    }
    let lines = notebook.console();
    let errors: Vec<&str> = lines
        .iter()
        .filter(|line| line.kind == "error")
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(errors.len(), 4, "{lines:?}");
    assert!(errors[..3].iter().all(|e| e.contains("nie udało się")));
    assert!(
        in_every_language("%1: the reaction to", &["Zawodny żółw", "save"])
            .contains(&errors[3].to_string()),
        "{errors:?}"
    );
    assert!(
        lines
            .iter()
            .all(|line| line.source == "page:Zawodny żółw.md")
    );
    let good = lines.iter().filter(|l| l.text == "drugi działa").count();
    assert_eq!(good, 4, "the other function goes on");
}

#[test]
fn a_reaction_refused_by_an_encrypted_day_goes_on_when_the_day_is_plain() {
    // The recipe "A work log by itself" of the guide.
    let recipe = "brulion.on('save', function(e)\n\
                      local page = brulion.page(e.page)\n\
                      if not page or page.date then return end\n\
                      local link = `[[{e.page}]]`\n\
                      local today = brulion.read(brulion.today()) or ''\n\
                      if not today:find(link, 1, true) then\n\
                          brulion.appendToJournal(brulion.today(), `- Worked on {link}`)\n\
                      end\n\
                  end)";
    let caught = "brulion.on('save', function(e)\n\
                      pcall(brulion.appendToJournal, brulion.today(), '- x')\n\
                      error('własny błąd')\n\
                  end)";
    let mut notebook =
        Notebook::new(&[("Dziennik", "write", recipe), ("Zawodny", "write", caught)]);
    let day = format!("journals/{}", notebook.session.today());
    notebook.write("Projekt.md", "- żółw\n");
    notebook.write(&format!("{day}.mdenc"), "{}");
    notebook.changed(&["Projekt.md"], Origin::App);
    let save = |notebook: &mut Notebook| {
        notebook.react(News {
            saved: vec!["Projekt.md".to_owned()],
            ..News::default()
        });
    };
    for _ in 0..4 {
        save(&mut notebook);
    }
    assert!(!notebook.dir.path().join(format!("{day}.md")).exists());
    let refused = |text: &String| text.contains("is encrypted");
    assert_eq!(notebook.heard().iter().filter(|t| refused(t)).count(), 4);
    let list = notebook.session.list_dto();
    assert_eq!(listed(&list, "page:Dziennik.md").hooks, ["save"]);
    let own = &listed(&list, "page:Zawodny.md").hooks;
    assert!(own.is_empty(), "its own failures count");

    fs::remove_file(notebook.dir.path().join(format!("{day}.mdenc"))).unwrap();
    save(&mut notebook);
    let text = notebook.text(&format!("{day}.md"));
    assert!(text.contains("- Worked on [[Projekt]]"), "{text}");
}

#[test]
fn a_burst_of_tasks_calls_at_most_two_hundred_times_and_the_console_says_it() {
    let mut notebook = Notebook::new(&[(
        "Licznik",
        "write",
        "brulion.on('task', function(e) brulion.appendToPage('Zrobione', '- ' .. e.plain) end)",
    )]);
    let tasks =
        |mark: &str| -> String { (0..250).map(|n| format!("- [{mark}] Żółw {n}\n")).collect() };
    notebook.write("Zadania.md", &tasks(" "));
    notebook.changed(&["Zadania.md"], Origin::App);
    notebook.write("Zadania.md", &tasks("x"));
    notebook.changed(&["Zadania.md"], Origin::Sync);
    while notebook.session.report().turns {
        notebook.react(News::default());
    }
    assert_eq!(notebook.text("Zrobione.md").matches("- Żółw").count(), 200);
    let heard = notebook.heard();
    assert_eq!(heard.len(), 1, "{heard:?}");
    let said = in_every_language("Too much happened", &["200", "50"]);
    assert!(said.contains(&heard[0]), "{heard:?}");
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
    assert_eq!(notebook.heard(), ["Żółw słyszy", "Żółw słyszy"]);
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
    let asker = "---\ntags: [extension]\n---\n\n```luau\n\
                 brulion.command('spytaj', function() return brulion.ask('Imię żółwia?') end)\n\
                 ```\n";
    fs::write(dir.path().join("Pytalski.md"), asker).expect("the page");
    approve(dir.path(), "Pytalski.md");
    let on = switches(&[(WASM_ID, true), ("page:Pytalski.md", true)]);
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
    let asked = session.run_command("page:Pytalski.md", "spytaj", None);
    assert!(session.held().is_empty());
    let question = asked.question.expect("a question").serial;
    assert_eq!(answer(session, question, false).output, "żółw");

    // The window that showed it was loaded again.
    ask(session);
    session.cancel_questions(|_| true);
    assert!(session.held().is_empty());
    assert!(session.run_command(WASM_ID, "hello", None).ok);
}

/// Eight pages are saved, and `switch` is made while the first reaction to it runs: what was
/// written after that round, and after the next one, for which the feed says `then`.
fn switched_during_a_round(
    switch: impl FnOnce(&ReactionFeed) + Send + 'static,
    then: impl FnOnce(&ReactionFeed) -> News,
) -> (String, String) {
    let mut notebook = Notebook::new(&[(
        "Dziennikarz",
        "write",
        "brulion.on('save', function(e)\n\
             brulion.appendToPage('Zapisane', '- ' .. e.page)\n\
             brulion.log('zapisane')\n\
         end)",
    )]);
    let feed = Arc::clone(&notebook.session.feed);
    let switched = Arc::clone(&feed);
    let console = Arc::clone(&notebook.session.console_log);
    let written = notebook.dir.path().join("Zapisane.md");
    let (holds, held) = mpsc::channel();
    // The first reaction waits for the console until the user has switched.
    let user = thread::spawn(move || {
        let _console = console.lock().unwrap();
        holds.send(()).expect("the test goes on");
        let started = Instant::now();
        while !written.exists() {
            assert!(started.elapsed() < Duration::from_secs(20), "nothing ran");
            thread::sleep(Duration::from_millis(1));
        }
        switch(&switched);
    });
    held.recv().expect("the console is held");
    notebook.react(News {
        saved: (1..=8).map(|n| format!("Żółw {n}.md")).collect(),
        ..News::default()
    });
    user.join().expect("the user");
    let first = notebook.text("Zapisane.md");
    let news = then(&feed);
    notebook.react(news);
    (first, notebook.text("Zapisane.md"))
}

#[test]
fn a_round_ends_after_the_reaction_that_runs_when_no_more_may() {
    let one = "- Żółw 1\n";
    let all: String = (1..=8).map(|n| format!("- Żółw {n}\n")).collect();

    // Restricted mode: what waited is forgotten.
    let restricted = switched_during_a_round(
        |feed| {
            feed.window(true, None);
        },
        |feed| {
            feed.window(false, None);
            feed.next_news()
        },
    );
    assert_eq!(restricted, (one.to_owned(), one.to_owned()));

    // The app is locked: it runs after the unlock.
    let locked = switched_during_a_round(
        |feed| feed.locked(true),
        |feed| {
            feed.locked(false);
            feed.next_news()
        },
    );
    assert_eq!(locked, (one.to_owned(), all.clone()));

    // An extension is switched: the next round asks which are on.
    let switched =
        switched_during_a_round(ReactionFeed::extensions_changed, ReactionFeed::next_news);
    assert_eq!(switched, (one.to_owned(), all));

    // Another notebook is opened.
    let other = switched_during_a_round(
        |feed| {
            feed.notebook_opened(Some(VmNotebook {
                root: "/inny/notatnik".to_owned(),
                device_state: "/stan/inny".to_owned(),
            }));
        },
        ReactionFeed::next_news,
    );
    assert_eq!(other, (one.to_owned(), one.to_owned()));
}

#[test]
fn reactions_add_so_much_in_an_hour_and_a_command_as_it_likes() {
    let writer = [(
        "Pisarz",
        "write",
        "local text = string.rep('żółw ', 400000)\n\
         brulion.on('save', function(e) brulion.write('Duża ' .. e.page, text) end)\n\
         brulion.on('day', function(e) brulion.appendToJournal(e.date, text) end)\n\
         brulion.command('pisz', function() brulion.write('Z polecenia', text) end)",
    )];
    let saved = |name: &str| News {
        saved: vec![format!("{name}.md")],
        ..News::default()
    };
    // A day it may not write is not made either.
    let mut notebook = Notebook::new(&writer);
    notebook.react(saved("Ąę"));
    assert_eq!(notebook.text("Duża Ąę.md").len(), 3_200_000);
    notebook.heard();
    notebook.react(News {
        day: Some((
            jiff::civil::date(2026, 11, 1),
            jiff::civil::date(2026, 10, 31),
        )),
        ..News::default()
    });
    assert!(!notebook.dir.path().join("journals").exists());
    let heard = notebook.heard();
    assert!(heard[0].contains("at most 5000 writes"), "{heard:?}");

    let mut notebook = Notebook::new(&writer);
    notebook.react(saved("Ąę"));
    notebook.heard();
    // (The same page again adds nothing.)
    notebook.react(saved("Ąę"));
    assert_eq!(notebook.heard(), Vec::<String>::new());
    notebook.react(saved("Łó"));
    assert!(!notebook.dir.path().join("Duża Łó.md").exists());
    let heard = notebook.heard();
    assert!(heard[0].contains("at most 5000 writes"), "{heard:?}");
    assert_eq!(heard.len(), 2, "and that its reactions are off: {heard:?}");
    let done = notebook.session.run_command("page:Pisarz.md", "pisz", None);
    assert!(done.ok, "{:?}", done.error);
    notebook.session.settle(1);

    let mut writes = ReactionWrites {
        counting: true,
        ..ReactionWrites::default()
    };
    let start = Instant::now();
    for n in 0..MAX_REACTION_WRITES {
        assert_eq!(writes.write("pisarz", 1, start), Ok(()), "{n}");
    }
    assert!(writes.write("pisarz", 0, start).is_err());
    assert_eq!(writes.write("inny", 1, start), Ok(()));
    let later = start + REACTION_WRITES_TIME;
    assert_eq!(writes.write("pisarz", 1, later), Ok(()));

    for _ in 0..MAX_REACTION_ASKS {
        assert_eq!(writes.ask("pisarz", later), Ok(()));
    }
    assert!(writes.ask("pisarz", later).is_err());
    assert_eq!(writes.ask("inny", later), Ok(()));
    assert_eq!(writes.ask("pisarz", later + REACTION_WRITES_TIME), Ok(()));
}

#[test]
fn a_reaction_reads_what_was_just_saved_also_while_the_burst_goes_on() {
    let code = "brulion.on('route', function(e)\n\
                    brulion.write('Żółw', brulion.read('Żółw') .. '- z reakcji\\n')\n\
                end)";
    let mut notebook = Notebook::new(&[("Pisarz", "write", code)]);
    notebook.write("Żółw.md", "- dawny tekst\n");
    notebook.changed(&["Żółw.md"], Origin::App);
    notebook.write("Żółw.md", "- dawny tekst\n- właśnie zapisane: gęś\n");
    let route = || {
        let view = WindowRoute {
            view: "calendar".to_owned(),
            ..WindowRoute::default()
        };
        Some((view, "page".to_owned()))
    };
    notebook.react(News {
        pending: vec!["Żółw.md".to_owned()],
        route: route(),
        ..News::default()
    });
    let both = "- dawny tekst\n- właśnie zapisane: gęś\n- z reakcji\n";
    assert_eq!(notebook.text("Żółw.md"), both);

    // Nobody has told of the change yet: whatever the reaction knows of it, the text stays.
    notebook.write("Żółw.md", "- całkiem nowy\n");
    notebook.react(News {
        route: route(),
        ..News::default()
    });
    assert!(notebook.text("Żółw.md").starts_with("- całkiem nowy\n"));
}

#[test]
fn a_page_the_user_wrote_while_a_command_asked_is_not_written_over() {
    let mut notebook = Notebook::new(&[(
        "Pisarz",
        "write",
        "brulion.command('dopisz', function()\n\
             local text = brulion.read('Lista')\n\
             local answer = brulion.ask('Co dopisać?')\n\
             brulion.write('Inna', '- ' .. answer)\n\
             local ok, why = pcall(brulion.write, 'Lista', text .. '- ' .. answer .. '\\n')\n\
             if not ok then brulion.write('Lista', brulion.read('Lista') .. '- ' .. answer .. '\\n') end\n\
             return tostring(why)\n\
         end)",
    )]);
    notebook.write("Lista.md", "- jeden\n");
    notebook.write("Inna.md", "- bez zmian\n");
    notebook.changed(&["Lista.md", "Inna.md"], Origin::App);
    let id = "page:Pisarz.md";
    let asked = notebook.session.run_command(id, "dopisz", None);
    let question = asked.question.expect("a question").serial;
    notebook.write("Lista.md", "- jeden\n- użytkownik pisze dalej\n");
    notebook.session.sync_from_disk();
    let done =
        notebook
            .session
            .answer_suspended_question(question, false, false, Some(&json!("żółw")));
    assert!(done.output.contains("stale:"), "{}", done.output);
    assert_eq!(
        notebook.text("Inna.md"),
        "- żółw",
        "nobody changed this one"
    );
    assert_eq!(
        notebook.text("Lista.md"),
        "- jeden\n- użytkownik pisze dalej\n- żółw\n"
    );
    assert!(notebook.session.parked.borrow().is_empty());
}
