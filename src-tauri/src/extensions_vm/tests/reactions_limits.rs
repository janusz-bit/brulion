//! Runaway reaction limits, restarts, restricted mode, and delayed timer delivery tests.

use std::fs;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use brulion_extensions::events::Origin;
use brulion_extensions::notebookhost::SeenPages;
use brulion_extensions::reactions::Reactions;
use brulion_extensions::{VariantMap, vtext};
use serde_json::json;
use tempfile::tempdir;

use crate::extension_timers::{ExtensionNotifyLimiter, MAX_NOTIFICATIONS_PER_HOUR, TIMERS_KEY};
use crate::reactions::{News, Stopped};

use super::super::calls::{CallDone, CallStep, WaitingReaction};
use super::super::dto::{ExtCommandResultDto, LiveExtensionSnapshot};
use super::super::session::{ReactionWrites, SharedVmState, VmNotebook, VmSession};
use super::super::worker::{WorkerCommand, ensure_session, vm_worker_loop};
use super::super::{EnabledMap, MAX_REACTION_ASKS, STOPPED_KEY};
use super::reactions_support::{LISTENER, Notebook, in_every_language};
use super::{approve, listed, switches};

/// A command that reads `Lista`, asks twice, and writes the page its last answer names.
const ASKS_TWICE: &str = "brulion.command('pisz', function()\n\
         brulion.read('Lista')\n\
         brulion.ask('Raz?')\n\
         local page = brulion.ask('Dwa?')\n\
         brulion.write(page, '- od nowa')\n\
     end)\n\
     brulion.command('od razu', function() brulion.write('Lista', '- od razu') end)";

fn asked(result: ExtCommandResultDto) -> i64 {
    result.question.expect("a question").serial
}

#[test]
fn what_changed_during_the_first_of_two_waits_is_still_old_after_the_second() {
    let mut notebook = Notebook::new(&[("Pisarz", "write", ASKS_TWICE)]);
    let id = "page:Pisarz.md";
    for (page, meanwhile) in [("Lista", "Lista.md"), ("Nowa", "Nowa.md")] {
        notebook.write("Lista.md", "- jeden\n");
        notebook.session.sync_from_disk();
        let first = asked(notebook.session.run_command(id, "pisz", None));
        notebook.write(meanwhile, "- od użytkownika\n");
        notebook.session.sync_from_disk();
        let session = &mut notebook.session;
        let answer = json!("tak");
        let second = asked(session.answer_suspended_question(first, false, false, Some(&answer)));
        let page = json!(page);
        let done = session.answer_suspended_question(second, false, false, Some(&page));
        let error = done.error.unwrap_or_default();
        assert!(error.contains("stale:"), "{meanwhile}: {error}");
        assert_eq!(notebook.text(meanwhile), "- od użytkownika\n");
        // The next call begins anew: it has read nothing that could be old.
        assert_eq!(*notebook.session.seen.borrow(), SeenPages::default());
    }
    let done = notebook.session.run_command(id, "od razu", None);
    assert!(done.ok, "{:?}", done.error);
    assert_eq!(notebook.text("Lista.md"), "- od razu");
}

#[test]
fn a_line_of_the_console_leaves_nothing_old_behind() {
    let mut notebook = Notebook::new(&[("Pisarz", "write", ASKS_TWICE)]);
    let id = "page:Pisarz.md";
    notebook.write("Lista.md", "- jeden\n");
    notebook.session.sync_from_disk();
    notebook.write("Lista.md", "- dwa\n");
    let line = "brulion.write('Lista', '- z konsoli')";
    let refused = notebook.session.eval_console(line, Some(id));
    assert!(refused.error.unwrap_or_default().contains("stale:"));
    let done = notebook.session.eval_console(line, Some(id));
    assert!(done.ok, "{:?}", done.error);
    notebook.write("Lista.md", "- trzy\n");
    assert!(!notebook.session.eval_console(line, Some(id)).ok);
    let done = notebook.session.run_command(id, "od razu", None);
    assert!(done.ok, "{:?}", done.error);
}

#[test]
fn what_a_call_knew_goes_with_it() {
    let mut notebook = Notebook::new(&[("Pisarz", "write", ASKS_TWICE)]);
    let id = "page:Pisarz.md";
    let parked = |notebook: &Notebook| notebook.session.parked.borrow().len();
    let question = asked(notebook.session.run_command(id, "pisz", None));
    assert_eq!(parked(&notebook), 1);
    notebook
        .session
        .answer_suspended_question(question, false, true, None);
    assert_eq!(parked(&notebook), 0, "cancelled");
    asked(notebook.session.run_command(id, "pisz", None));
    notebook
        .session
        .react(vec![(id.to_owned(), false)], News::default());
    assert_eq!(parked(&notebook), 0, "switched off");
}

#[test]
fn a_name_that_leads_to_another_page_after_a_wait_is_refused() {
    // By its folder, by an alias, and where another page has the same title.
    for (name, path, text) in [
        ("Prywatne/Sejf", "Prywatne/Sejf.md", "- hasło\n"),
        (
            "Skrytka",
            "Prywatne/Sejf.md",
            "---\naliases: [Skrytka]\n---\n\n- hasło\n",
        ),
        ("Sejf", "Prywatne/Sejf.md", "- hasło\n"),
    ] {
        let code = format!(
            "brulion.command('pisz', function()\n\
                 local text = brulion.read('{name}')\n\
                 brulion.write('{name}', text .. brulion.ask('Co?'))\n\
             end)"
        );
        let mut notebook = Notebook::new(&[("Pisarz", "write", &code)]);
        notebook.write(path, text);
        notebook.session.sync_from_disk();
        let id = "page:Pisarz.md";
        let question = asked(notebook.session.run_command(id, "pisz", None));
        fs::remove_file(notebook.dir.path().join(path)).unwrap();
        if name == "Sejf" {
            notebook.write("Praca/Sejf.md", "- inna strona\n");
        }
        notebook.session.sync_from_disk();
        let answer = json!("żółw");
        let done =
            notebook
                .session
                .answer_suspended_question(question, false, false, Some(&answer));
        let error = done.error.unwrap_or_default();
        assert!(error.contains("stale:"), "{name}: {error}");
        assert_eq!(notebook.text(path), "", "{name}");
        for made in ["Sejf.md", "Skrytka.md"] {
            assert!(!notebook.dir.path().join(made).exists(), "{name}: {made}");
        }
        if name == "Sejf" {
            assert_eq!(notebook.text("Praca/Sejf.md"), "- inna strona\n");
        }
    }
}

#[test]
fn a_file_that_is_no_utf8_text_keeps_its_letters() {
    let mut notebook = Notebook::new(&[(
        "Dopisuje",
        "write",
        "brulion.on('save', function(e) brulion.appendToPage('Stary', '- x') end)\n\
         brulion.on('day', function(e) brulion.write('Stary', brulion.read('Stary') .. 'x') end)",
    )]);
    let old = b"za\xbf\xf3\xb3\xe6\r\n";
    let file = notebook.dir.path().join("Stary.md");
    fs::write(&file, old).unwrap();
    notebook.changed(&["Stary.md"], Origin::Sync);
    notebook.react(News {
        saved: vec!["Żółw.md".to_owned()],
        day: Some((
            jiff::civil::date(2026, 12, 26),
            jiff::civil::date(2026, 12, 25),
        )),
        ..News::default()
    });
    assert_eq!(fs::read(&file).unwrap(), old);
    let heard = notebook.heard();
    assert_eq!(heard.len(), 2, "{heard:?}");
    assert!(
        heard.iter().all(|line| line.contains("not valid UTF-8")),
        "{heard:?}"
    );
}

/// Notes each change, and asks the model or writes too much when it is told to.
const RUNS_AWAY: &str = "brulion.on('change', function(e)\n\
         local page = e.pages[1]\n\
         if page:find('Pytaj') then brulion.ai('Co u żółwia?') end\n\
         if page:find('Dużo') then brulion.write('Duża ' .. page, string.rep('x', 1500000)) end\n\
         if page:find('Nowa') then brulion.write('Odpowiedź ' .. page, '- ą\\n') end\n\
         brulion.write('Spis', '- ' .. page .. '\\n')\n\
     end)\n\
     brulion.command('ile', function() return 'działa' end)";
const AWAY: &str = "page:Zbieg.md";

fn runaway() -> Notebook {
    let quiet = "brulion.on('change', function(e) end)";
    let mut notebook = Notebook::new(&[("Zbieg", "write, ai", RUNS_AWAY), ("Inny", "", quiet)]);
    notebook.heard();
    notebook
}

fn news_of(notebook: &mut Notebook, page: &str, origin: Origin) -> Vec<String> {
    let path = format!("{page}.md");
    notebook.write(&path, "- żółw\n");
    notebook.changed(&[&path], origin).notices
}

/// The reactions of [`RUNS_AWAY`] are off, now and after a restart, and nothing else is; they
/// run again once the user switches it on.
fn stays_off_until_switched_on(mut notebook: Notebook, why: &str) {
    let listed = |notebook: &Notebook| {
        let list = notebook.session.list_dto();
        let of = |id: &str| listed(&list, id).clone();
        let (away, other) = (of(AWAY), of("page:Inny.md"));
        assert_eq!(other.hooks, ["change"], "another one goes on");
        assert_eq!(other.reactions_stopped, None);
        assert_eq!(away.state, "running", "its commands stay");
        (away.hooks, away.reactions_stopped)
    };
    let off = (Vec::new(), Some(why.to_owned()));
    assert_eq!(listed(&notebook), off);
    let seen = notebook.text("Spis.md");
    assert!(news_of(&mut notebook, "Po wyłączeniu", Origin::App).is_empty());
    assert_eq!(notebook.text("Spis.md"), seen);
    let done = notebook.session.run_command(AWAY, "ile", None);
    assert_eq!(done.output, "działa", "{:?}", done.error);

    let on = notebook.session.enabled_map.clone();
    let Notebook { session, dir, .. } = notebook;
    drop(session);
    let mut notebook = Notebook::opened(dir, on);
    assert_eq!(listed(&notebook), off, "after a restart");
    news_of(&mut notebook, "Po starcie", Origin::App);
    assert_eq!(notebook.text("Spis.md"), seen);

    notebook.session.feed.switched_on("page:Inny.md");
    notebook.session.settle(1);
    assert_eq!(listed(&notebook), off, "another one was switched on");
    notebook.session.feed.switched_on(AWAY);
    notebook.session.settle(1);
    assert_eq!(listed(&notebook), (vec!["change".to_owned()], None));
    news_of(&mut notebook, "Znów", Origin::App);
    assert_eq!(notebook.text("Spis.md"), "- Znów\n");
    let kept = notebook.session.vault.borrow().store_ref().get(STOPPED_KEY);
    assert!(kept.as_object().is_none(), "nothing is kept of it");
}

#[test]
fn reactions_that_ask_the_model_too_often_are_stopped_and_the_user_hears_why() {
    let mut notebook = runaway();
    {
        let mut writes = notebook.session.reaction_writes.borrow_mut();
        for _ in 0..MAX_REACTION_ASKS {
            writes.ask(AWAY, Instant::now()).unwrap();
        }
    }
    assert!(news_of(&mut notebook, "Żółw", Origin::App).is_empty());
    let told = news_of(&mut notebook, "Pytaj", Origin::App);
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(in_every_language("%1: its reactions asked", &["Zbieg"]).contains(&told[0]));
    assert!(notebook.heard().contains(&told[0]), "the console too");
    stays_off_until_switched_on(notebook, "model");
}

#[test]
fn the_user_hears_of_stopped_reactions_also_when_the_call_still_waits_for_the_model() {
    let code = "brulion.on('change', function(e)\n\
                    pcall(brulion.write, 'Duża', string.rep('x', 4000001))\n\
                    brulion.ai('Co u żółwia?')\n\
                end)";
    let mut notebook = Notebook::new(&[("Zbieg", "write, ai", code)]);
    notebook.write("Żółw.md", "- żółw\n");
    let round = notebook.changed(&["Żółw.md"], Origin::App);
    assert_eq!((round.waiting.len(), round.notices.len()), (1, 1));
    assert!(notebook.session.untold.is_empty(), "told once");
}

#[test]
fn a_page_in_place_of_a_built_in_one_reacts_again_once_it_is_switched_on() {
    let dir = tempdir().expect("temp vault");
    let code = "brulion.on('change', function(e)\n\
                    if e.pages[1] == 'Żółw' then brulion.write('Duża', string.rep('x', 4000001)) end\n\
                    brulion.write('Spis', '- ' .. e.pages[1])\n\
                end)";
    let page = format!(
        "---\ntags: [extension]\noverrides: nawyki\npermissions: [write]\n---\n\n\
         ```luau\n{code}\n```\n"
    );
    fs::write(dir.path().join("Moje.md"), page).expect("the page");
    approve(dir.path(), "Moje.md");
    let id = "page:Moje.md";
    let mut notebook = Notebook::opened(dir, switches(&[(id, true)]));
    let state = |notebook: &Notebook| {
        let list = notebook.session.list_dto();
        let page = listed(&list, id);
        (page.hooks.clone(), page.reactions_stopped.clone())
    };
    let runs = (vec!["change".to_owned()], None);
    assert_eq!(state(&notebook), runs);
    assert_eq!(news_of(&mut notebook, "Żółw", Origin::App).len(), 1);
    assert_eq!(state(&notebook), (Vec::new(), Some("writes".to_owned())));

    // As the app does it: off, then on, and the reactions' thread may look in between.
    notebook.session.set_enabled_map(&switches(&[(id, false)]));
    notebook.session.settle(1);
    notebook.session.feed.switched_on(id);
    notebook.session.settle(1);
    notebook.session.set_enabled_map(&switches(&[(id, true)]));
    notebook.session.settle(1);
    assert_eq!(state(&notebook), runs);
    news_of(&mut notebook, "Gęś", Origin::App);
    assert_eq!(notebook.text("Spis.md"), "- Gęś");
}

#[test]
fn a_live_extension_reacts_again_once_it_is_loaded_again() {
    let mut notebook = Notebook::new(&[]);
    let live = |notebook: &mut Notebook| {
        let spec = LiveExtensionSnapshot {
            id: "żywe".to_owned(),
            title: "Na żywo".to_owned(),
            source: "brulion.on('change', function(e) end)".to_owned(),
            permissions: Vec::new(),
            who: "agent".to_owned(),
            wasm_base64: None,
        };
        let loaded = notebook.session.load_live_extension(spec, false);
        assert!(loaded.result.ok, "{:?}", loaded.result);
        notebook.session.settle(1);
        listed(&notebook.session.list_dto(), "żywe").hooks.clone()
    };
    assert_eq!(live(&mut notebook), ["change"]);
    let over = ("żywe".to_owned(), Stopped::Writes);
    notebook
        .session
        .reaction_writes
        .borrow_mut()
        .over
        .push(over);
    notebook.session.stop_reactions();
    notebook.session.settle(1);
    assert!(
        listed(&notebook.session.list_dto(), "żywe")
            .hooks
            .is_empty()
    );
    assert_eq!(live(&mut notebook), ["change"]);
}

#[test]
fn reactions_that_write_too_much_are_stopped_and_count_anew_when_switched_on() {
    let mut notebook = runaway();
    for page in ["Dużo 1", "Dużo 2"] {
        assert!(news_of(&mut notebook, page, Origin::App).is_empty());
    }
    let told = news_of(&mut notebook, "Dużo 3", Origin::App);
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(in_every_language("%1: its reactions wrote", &["Zbieg"]).contains(&told[0]));
    assert!(!notebook.dir.path().join("Duża Dużo 3.md").exists());
    notebook.session.feed.switched_on(AWAY);
    notebook.session.settle(1);
    let told = news_of(&mut notebook, "Dużo 4", Origin::App);
    assert_eq!(told, Vec::<String>::new(), "a new count");
    for page in ["Dużo 5", "Dużo 6"] {
        news_of(&mut notebook, page, Origin::App);
    }
    stays_off_until_switched_on(notebook, "writes");
}

#[test]
fn reactions_that_answer_another_device_with_new_pages_forever_are_stopped() {
    let most = Reactions::MAX_ANSWERS;
    let mut notebook = runaway();
    // (Half a minute between two looks at the clock.)
    let looked = std::cell::Cell::new(Instant::now());
    notebook.session.now = Box::new(move || {
        looked.set(looked.get() + Duration::from_secs(30));
        looked.get()
    });
    // What the user does here, and pages that are only written again, never count.
    for n in 0..=most {
        let of_user = news_of(&mut notebook, &format!("Nowa tutaj {n}"), Origin::App);
        let again = news_of(&mut notebook, &format!("Zwykła {n}"), Origin::Sync);
        assert_eq!((of_user.len(), again.len()), (0, 0), "{n}");
    }
    for n in 0..most {
        let origin = if n % 2 == 0 {
            Origin::Sync
        } else {
            Origin::Other
        };
        let told = news_of(&mut notebook, &format!("Nowa stamtąd {n}"), origin);
        assert_eq!(told, Vec::<String>::new(), "{n}");
    }
    let told = news_of(&mut notebook, "Nowa stamtąd", Origin::Sync);
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(in_every_language("%1: its reactions kept", &["Zbieg"]).contains(&told[0]));
    stays_off_until_switched_on(notebook, "answers");
}

#[test]
fn a_page_made_after_the_model_answered_is_an_answer_to_the_outside_too() {
    let code = "brulion.on('change', function(e)\n\
                    local text = brulion.ai('Co u żółwia?')\n\
                    brulion.write('Odpowiedź ' .. e.pages[1], '- ' .. text)\n\
                    text = brulion.ai('I co dalej?')\n\
                    brulion.write('Dalej ' .. e.pages[1], '- ' .. text)\n\
                end)";
    let mut notebook = Notebook::new(&[("Zbieg", "write, ai", code)]);
    // (Five minutes between two looks at the clock: under the limit of requests in an hour.)
    let looked = std::cell::Cell::new(Instant::now());
    notebook.session.now = Box::new(move || {
        looked.set(looked.get() + Duration::from_secs(300));
        looked.get()
    });
    let mut round = |n: u32, origin: Origin| {
        let page = format!("Stamtąd {n}.md");
        notebook.write(&page, "- żółw\n");
        notebook.session.reaction_writes.borrow_mut().of.clear();
        let mut waiting = notebook.changed(&[&page], origin).waiting;
        loop {
            let Some(WaitingReaction(CallStep::Model { ticket, .. })) = waiting.pop() else {
                panic!("it asks the model");
            };
            let answer = VariantMap::from([("text".to_owned(), vtext("dobrze"))]);
            let switches = notebook.session.feed.switches();
            match notebook.session.answer_model(ticket.id, answer, switches) {
                Some(CallStep::Done(CallDone::Reaction(done))) => {
                    assert!(notebook.text(&format!("Dalej {page}")).contains("dobrze"));
                    return done.notices;
                }
                Some(step) => waiting.push(WaitingReaction(step)),
                None => panic!("the answer is used"),
            }
        }
    };
    let most = Reactions::MAX_ANSWERS;
    for n in 0..5 {
        assert_eq!(round(1000 + n, Origin::App), Vec::<String>::new());
    }
    for n in 0..most {
        assert_eq!(round(n, Origin::Sync), Vec::<String>::new(), "{n}");
    }
    let told = round(most, Origin::Sync);
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(in_every_language("%1: its reactions kept", &["Zbieg"]).contains(&told[0]));
}

#[test]
fn a_sync_of_hundreds_of_new_pages_stops_no_reaction_that_makes_a_page_for_each() {
    let code = "brulion.on('change', function(e)\n\
                    for _, page in e.pages do brulion.write('Karta ' .. page, '- ą\\n') end\n\
                end)";
    let mut notebook = Notebook::new(&[("Karty", "write", code)]);
    for burst in 0..5 {
        let paths: Vec<String> = (0..80).map(|n| format!("Żółw {burst} {n}.md")).collect();
        for path in &paths {
            notebook.write(path, "- z synchronizacji\n");
        }
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        let told = notebook.changed(&paths, Origin::Sync).notices;
        assert_eq!(told, Vec::<String>::new());
    }
    assert!(notebook.dir.path().join("Karta Żółw 4 79.md").exists());
    let list = notebook.session.list_dto();
    let cards = listed(&list, "page:Karty.md");
    assert_eq!(cards.hooks, ["change"]);
    assert_eq!(cards.reactions_stopped, None);
}

#[test]
fn a_page_read_as_gone_is_made_anew_also_after_another_wait() {
    let code = "brulion.command('pisz', function()\n\
                    brulion.ask('Raz?')\n\
                    if not brulion.read('Lista') then\n\
                        brulion.ask('Dwa?')\n\
                        brulion.write('Lista', '- nowa')\n\
                    end\n\
                end)";
    let mut notebook = Notebook::new(&[("Pisarz", "write", code)]);
    notebook.write("Lista.md", "- stara\n");
    notebook.session.sync_from_disk();
    let answer = json!("tak");
    let first = asked(notebook.session.run_command("page:Pisarz.md", "pisz", None));
    fs::remove_file(notebook.dir.path().join("Lista.md")).unwrap();
    notebook.session.sync_from_disk();
    let session = &mut notebook.session;
    let second = asked(session.answer_suspended_question(first, false, false, Some(&answer)));
    notebook.write("Inna.md", "- inna\n");
    notebook.session.sync_from_disk();
    let session = &mut notebook.session;
    let done = session.answer_suspended_question(second, false, false, Some(&answer));
    assert!(done.ok, "{:?}", done.error);
    assert_eq!(notebook.text("Lista.md"), "- nowa");
}

#[test]
fn a_page_of_the_same_title_in_another_folder_is_made_though_one_went_away() {
    let code = "brulion.command('pisz', function()\n\
                    brulion.ask('Co?')\n\
                    brulion.write('Projekty/Notatka', '- nowa')\n\
                    brulion.write('Projekty/Notatka', '- nowa ą')\n\
                end)";
    let mut notebook = Notebook::new(&[("Pisarz", "write", code)]);
    notebook.write("Archiwum/Notatka.md", "- stara\n");
    notebook.session.sync_from_disk();
    let question = asked(notebook.session.run_command("page:Pisarz.md", "pisz", None));
    fs::remove_file(notebook.dir.path().join("Archiwum/Notatka.md")).unwrap();
    notebook.session.sync_from_disk();
    let answer = json!("tak");
    let session = &mut notebook.session;
    let done = session.answer_suspended_question(question, false, false, Some(&answer));
    assert!(done.ok, "{:?}", done.error);
    assert_eq!(notebook.text("Projekty/Notatka.md"), "- nowa ą");
}

#[test]
fn a_notebook_closed_and_opened_again_begins_no_new_hour() {
    let notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
    let here = notebook.session.notebook();
    let id = "page:Słuchacz.md";
    let shared = SharedVmState::default();
    let mut shown = ExtensionNotifyLimiter::default();
    shown
        .one_more(id, jiff::Timestamp::now().as_millisecond())
        .unwrap();
    let of = Arc::clone(&shared.spent);
    let spent = (ReactionWrites::default(), shown);
    of.lock().unwrap().insert(here.root.clone(), spent);
    let (tx, rx) = mpsc::channel();
    let worker = thread::spawn(move || vm_worker_loop(rx, shared));
    let list = |notebook: Option<VmNotebook>| {
        let (reply, answer) = mpsc::channel();
        tx.send(WorkerCommand::List {
            notebook,
            locale: "pl".to_owned(),
            enabled_map: EnabledMap::new(),
            dark: false,
            reply,
        })
        .unwrap();
        answer.recv().unwrap().unwrap();
    };
    list(Some(here.clone()));
    assert!(of.lock().unwrap().is_empty(), "the open notebook has it");
    list(None);
    assert_eq!(of.lock().unwrap()[&here.root].1.count_for(id), 1);
    drop(tx);
    worker.join().unwrap();
}

#[test]
fn another_notebook_in_between_begins_no_new_hour() {
    let notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
    let other = tempdir().expect("another notebook");
    let shared = SharedVmState::default();
    let mut slot = None;
    let here = notebook.session.notebook();
    let there = VmNotebook {
        root: other.path().to_string_lossy().into_owned(),
        device_state: other.path().join("stan").to_string_lossy().into_owned(),
    };
    let open = |slot: &mut Option<VmSession>, of: &VmNotebook, locale| {
        ensure_session(slot, of, Some(locale), None, &shared).expect("a session");
    };
    let shown = |slot: &Option<VmSession>| {
        slot.as_ref()
            .unwrap()
            .shown
            .borrow()
            .count_for("page:Słuchacz.md")
    };
    open(&mut slot, &here, "pl");
    {
        let session = slot.as_ref().unwrap();
        session
            .shown
            .borrow_mut()
            .one_more("page:Słuchacz.md", jiff::Timestamp::now().as_millisecond())
            .unwrap();
        let mut writes = session.reaction_writes.borrow_mut();
        writes.ask("page:Słuchacz.md", Instant::now()).unwrap();
    }
    open(&mut slot, &here, "de");
    assert_eq!(shown(&slot), 1, "another language");
    open(&mut slot, &there, "de");
    assert_eq!(shown(&slot), 0, "another notebook has its own");
    open(&mut slot, &here, "de");
    assert_eq!(shown(&slot), 1, "and back");
    let session = slot.as_ref().unwrap();
    assert_eq!(
        session.reaction_writes.borrow().of["page:Słuchacz.md"].asked,
        1
    );
}

#[test]
fn a_day_the_app_makes_comes_as_the_apps() {
    let mut notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
    notebook.write("journals/2026-12-24.md", "- Wigilia u żółwi\n");
    notebook.changed(&["journals/2026-12-24.md"], Origin::App);
    let heard = notebook.heard();
    assert_eq!(
        heard[1],
        "journal: by=; date=2026-12-24; page=2026-12-24; path=journals/2026-12-24.md; source=app"
    );
    // The second line makes no day.
    notebook.write("journals/2026-12-24.md", "- Wigilia u żółwi\n- pierniki\n");
    notebook.changed(&["journals/2026-12-24.md"], Origin::App);
    assert_eq!(notebook.heard().len(), 1);
}

#[test]
fn a_folder_is_no_page_and_a_name_in_other_letters_is_the_same_page() {
    let mut notebook = Notebook::new(&[(
        "Słuchacz",
        "",
        "brulion.on('change', function(e) return table.concat(e.paths, '+') .. \n\
             ': ' .. table.concat(e.sources, '+') .. ' ' .. #brulion.attachments() end)",
    )]);
    notebook.write("Łąka/Żaba.md", "- kum\n");
    notebook.changed(&["Łąka", "Łąka/Żaba.md"], Origin::App);
    assert_eq!(notebook.heard(), ["Łąka/Żaba.md: app 0"]);
}

#[test]
fn what_the_user_saved_while_a_syncs_notes_were_read_is_the_users() {
    let mut notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
    notebook.write("Zadania.md", "- [ ] Nakarmić żółwia\n");
    notebook.changed(&["Zadania.md"], Origin::App);
    notebook.heard();
    let report = notebook.session.report();
    notebook.session.feed.reported(report);
    notebook.write("Z telefonu.md", "- gęś\n");
    notebook.write("Zadania.md", "- [x] Nakarmić żółwia\n");
    // (The app tells of its own write after the sync's round took its news.)
    let feed = Arc::clone(&notebook.session.feed);
    feed.changed(["Zadania.md"].into_iter(), Origin::App);
    notebook.react(News {
        rest: Some(Origin::Sync),
        settled: true,
        ..News::default()
    });
    let heard = notebook.heard();
    assert!(heard[0].ends_with("sources=sync+app") || heard[0].ends_with("sources=app+sync"));
    assert!(heard[1].contains("source=app"), "{heard:?}");
}

#[test]
fn messages_of_reactions_say_whose_they_are_and_ten_come_in_an_hour() {
    let mut notebook = Notebook::new(&[(
        "Gaduła",
        "app",
        "brulion.on('save', function(e)\n\
             for i = 1, 30 do brulion.app.toast('Sesja wygasła ' .. i) end\n\
             return 'do końca'\n\
         end)",
    )]);
    let round = notebook.react(News {
        saved: vec!["Żółw.md".to_owned()],
        ..News::default()
    });
    assert_eq!(round.notices.len(), MAX_NOTIFICATIONS_PER_HOUR);
    assert_eq!(round.notices[0], "Gaduła: Sesja wygasła 1");
    // One too many is no failure, which would take the reaction off.
    assert_eq!(notebook.heard(), ["do końca"]);
}

#[test]
fn another_language_forgets_neither_what_changed_nor_what_was_written() {
    let notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
    // (Not even the session before has read it.)
    notebook.write("Żółw.md", "- tekst\n");
    {
        let mut writes = notebook.session.reaction_writes.borrow_mut();
        writes.counting = true;
        writes.write("page:Słuchacz.md", 7, Instant::now()).unwrap();
        writes.counting = false;
    }
    let shared = SharedVmState {
        feed: Arc::clone(&notebook.session.feed),
        console_log: Arc::clone(&notebook.session.console_log),
        ..SharedVmState::default()
    };
    let of = notebook.session.notebook();
    let map = notebook.session.enabled_map.clone();
    let Notebook { session, dir, .. } = notebook;
    let mut slot = Some(session);
    let german = ensure_session(&mut slot, &of, Some("de"), Some(&map), &shared).unwrap();
    assert!(german.report().untold);
    assert_eq!(
        german.reaction_writes.borrow().of["page:Słuchacz.md"].grown,
        7
    );
    drop(dir);
}

#[test]
fn a_timer_that_ends_in_restricted_mode_is_told_of_never() {
    let mut notebook = Notebook::new(&[("Minutnik", "", LISTENER)]);
    let run_out = |notebook: &mut Notebook| {
        let id = "page:Minutnik.md";
        let started = notebook.session.run_command(id, "start", None);
        assert!(started.ok, "{:?}", started.error);
        notebook.session.settle(1);
        let end = notebook.session.report().timer_ms.expect("a timer runs");
        while jiff::Timestamp::now().as_millisecond() <= end {
            thread::sleep(Duration::from_millis(20));
        }
    };
    run_out(&mut notebook);
    notebook.react(News {
        drop_waiting: true,
        ..News::default()
    });
    assert_eq!(notebook.session.report().timer_ms, None);
    notebook.react(News::default());
    assert_eq!(notebook.heard(), Vec::<String>::new());
    // (Nor after a restart: it is kept no longer.)
    let kept = notebook.session.vault.borrow().store_ref().get(TIMERS_KEY);
    assert!(kept.as_object().is_none(), "{kept:?}");

    run_out(&mut notebook);
    notebook.react(News::default());
    assert_eq!(
        notebook.heard(),
        ["timer: label=Sesja żółwia; late=false; seconds=1"]
    );
}

#[test]
fn a_reaction_asks_no_question_and_shows_ten_messages_an_hour() {
    let mut notebook = Notebook::new(&[(
        "Pytalski",
        "",
        "brulion.on('save', function(e) return brulion.ask('Jak masz na imię?') end)\n\
         brulion.on('day', function(e)\n\
             for n = 1, 12 do\n\
                 local ok, why = brulion.notify('Żółw ' .. n)\n\
                 if not ok then return n .. ': ' .. tostring(why) end\n\
             end\n\
         end)",
    )]);
    notebook.react(News {
        saved: vec!["Żółw.md".to_owned()],
        ..News::default()
    });
    let heard = notebook.heard();
    assert!(
        heard.len() == 1 && heard[0].contains("cannot ask a question"),
        "{heard:?}"
    );
    let round = notebook.react(News {
        day: Some((
            jiff::civil::date(2026, 12, 24),
            jiff::civil::date(2026, 12, 23),
        )),
        ..News::default()
    });
    assert_eq!(round.notifications.len(), MAX_NOTIFICATIONS_PER_HOUR);
    assert_eq!(round.notifications[0].extension_title, "Pytalski");
    assert_eq!(round.notifications[0].text, "Żółw 1");
    assert!(round.notifications[0].delivered_os);
    assert!(round.notices.is_empty(), "{:?}", round.notices);
    let heard = notebook.heard();
    assert!(
        heard.len() == 1 && heard[0].starts_with("11: ") && heard[0].contains("10 an hour"),
        "{heard:?}"
    );
}

#[test]
fn a_timer_is_heard_by_its_extension_alone_and_after_a_restart_as_late() {
    let start = |notebook: &mut Notebook| {
        let started = notebook
            .session
            .run_command("page:Minutnik.md", "start", None);
        assert!(started.ok, "{:?}", started.error);
        notebook.session.settle(1);
    };
    let mut notebook = Notebook::new(&[
        ("Minutnik", "", LISTENER),
        (
            "Obcy",
            "",
            "brulion.on('timer', function(e) return 'obcy' end)",
        ),
    ]);
    start(&mut notebook);
    let end = notebook.session.report().timer_ms.expect("a timer runs");
    notebook.react(News::default());
    assert!(notebook.heard().is_empty(), "it goes on");
    let until_over = || loop {
        let left = end - jiff::Timestamp::now().as_millisecond();
        let Ok(left) = u64::try_from(left) else {
            break;
        };
        thread::sleep(Duration::from_millis(left + 1));
    };
    until_over();
    notebook.react(News::default());
    assert_eq!(
        notebook.heard(),
        ["timer: label=Sesja żółwia; late=false; seconds=1"]
    );
    assert_eq!(notebook.session.report().timer_ms, None);

    // The app closed before the end.
    start(&mut notebook);
    let end = notebook.session.report().timer_ms.expect("a timer runs");
    let on = notebook.session.enabled_map.clone();
    let Notebook { session, dir, .. } = notebook;
    drop(session);
    let mut again = Notebook::opened(dir, on);
    assert_eq!(again.session.report().timer_ms, Some(end));
    while jiff::Timestamp::now().as_millisecond() <= end {
        thread::sleep(Duration::from_millis(20));
    }
    again.react(News {
        opened: true,
        opened_ms: end + 1,
        ..News::default()
    });
    let heard = again.heard();
    assert!(heard[0].starts_with("open: "), "{heard:?}");
    assert_eq!(
        heard[1..],
        ["timer: label=Sesja żółwia; late=true; seconds=1"]
    );
}

#[test]
fn what_happened_in_restricted_mode_is_dropped() {
    let mut notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
    notebook.write("Żółw.md", "- w trybie ograniczonym\n");
    // (A request in between read the note already.)
    notebook.session.sync_and_refresh();
    assert!(notebook.session.report().untold);
    notebook.write("Drugi.md", "- też\n");
    notebook.react(News {
        drop_waiting: true,
        ..News::default()
    });
    notebook.react(News {
        settled: true,
        rest: Some(Origin::Other),
        ..News::default()
    });
    assert_eq!(notebook.heard(), Vec::<String>::new());
    assert!(!notebook.session.report().untold);
    notebook.write("Drugi.md", "- potem słychać\n");
    notebook.changed(&["Drugi.md"], Origin::App);
    assert_eq!(
        notebook.heard(),
        ["change: by=; pages=Drugi; paths=Drugi.md; sources=app"]
    );
}

#[test]
fn a_notebook_nothing_reacts_in_keeps_no_changes() {
    let mut notebook = Notebook::new(&[(
        "Komenda",
        "write",
        "brulion.command('pisz', function() brulion.write('Żółw', '- tekst') brulion.timer(60, 'Żółw') end)",
    )]);
    let ran = notebook
        .session
        .run_command("page:Komenda.md", "pisz", None);
    assert!(ran.ok, "{:?}", ran.error);
    notebook.session.settle(1);
    let report = notebook.session.report();
    assert!(report.events.is_empty());
    assert!(!report.burst && !report.untold && !report.turns);
    assert!(report.timer_ms.is_some());
    assert!(notebook.session.timers.to_store().is_some());
}
