//! Runaway reaction limits, stale-write detection, restarts, restricted mode, and delayed timer tests over WASM ABI v2.

use std::fs;
use std::thread;
use std::time::Duration;

use brulion_crypto::encode_base64;
use brulion_extensions::events::Origin;
use brulion_extensions::notebookhost::SeenPages;
use serde_json::json;
use tempfile::tempdir;

use crate::extension_timers::{MAX_NOTIFICATIONS_PER_HOUR, TIMERS_KEY};
use crate::reactions::News;

use super::super::STOPPED_KEY;
use super::super::dto::{ExtCommandResultDto, LiveExtensionSnapshot};
use super::reactions_support::{Notebook, in_every_language};
use super::{approve, listed, switches, wasm_fixture_bytes, wasm_note};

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

fn asked(result: ExtCommandResultDto) -> i64 {
    result.question.expect("a question").serial
}

#[test]
fn what_changed_during_the_first_of_two_waits_is_still_old_after_the_second() {
    let (mut notebook, id) = hooks_notebook("Pisarz", &["write", "app", "ai"]);
    for (page, meanwhile) in [("Lista", "Lista.md"), ("Nowa", "Nowa.md")] {
        notebook.write("Lista.md", "- jeden\n");
        notebook.session.sync_from_disk();
        let first = asked(notebook.session.run_command(&id, "asks-twice", None));
        notebook.write(meanwhile, "- od użytkownika\n");
        notebook.session.sync_from_disk();
        let session = &mut notebook.session;
        let answer = json!("tak");
        let second = asked(session.answer_suspended_question(first, true, false, Some(&answer)));
        let page = json!(page);
        let done = session.answer_suspended_question(second, true, false, Some(&page));
        let error = done.error.unwrap_or_default();
        assert!(error.contains("stale:"), "{meanwhile}: {error}");
        assert_eq!(notebook.text(meanwhile), "- od użytkownika\n");
        assert_eq!(*notebook.session.seen.borrow(), SeenPages::default());
    }
    let done = notebook.session.run_command(&id, "write-now", None);
    assert!(done.ok, "{:?}", done.error);
    assert_eq!(notebook.text("Lista.md"), "- od razu");
}

#[test]
fn what_a_call_knew_goes_with_it() {
    let (mut notebook, id) = hooks_notebook("Pisarz", &["write", "app", "ai"]);
    let parked = |notebook: &Notebook| notebook.session.parked.borrow().len();
    let question = asked(notebook.session.run_command(&id, "asks-twice", None));
    assert_eq!(parked(&notebook), 1);
    notebook
        .session
        .answer_suspended_question(question, true, true, None);
    assert_eq!(parked(&notebook), 0, "cancelled");
    asked(notebook.session.run_command(&id, "asks-twice", None));
    notebook.session.react(vec![(id, false)], News::default());
    assert_eq!(parked(&notebook), 0, "switched off");
}

#[test]
fn a_name_that_leads_to_another_page_after_a_wait_is_refused() {
    for (name, path, text) in [
        ("Prywatne/Sejf", "Prywatne/Sejf.md", "- hasło\n"),
        (
            "Skrytka",
            "Prywatne/Sejf.md",
            "---\naliases: [Skrytka]\n---\n\n- hasło\n",
        ),
        ("Sejf", "Prywatne/Sejf.md", "- hasło\n"),
    ] {
        let (mut notebook, id) = hooks_notebook("Pisarz", &["write", "app", "ai"]);
        notebook.write(path, text);
        notebook.session.sync_from_disk();
        let question = asked(notebook.session.run_command(
            &id,
            "read-ask-write",
            Some(&json!({ "name": name })),
        ));
        fs::remove_file(notebook.dir.path().join(path)).unwrap();
        if name == "Sejf" {
            notebook.write("Praca/Sejf.md", "- inna strona\n");
        }
        notebook.session.sync_from_disk();
        let answer = json!("żółw");
        let done = notebook
            .session
            .answer_suspended_question(question, true, false, Some(&answer));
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
fn runaway_wasm_reactions_are_stopped_and_stay_off_until_switched_on() {
    let dir = tempdir().expect("temp vault");
    let plugins_dir = dir.path().join("Plugins");
    fs::create_dir_all(&plugins_dir).expect("create Plugins dir");
    let away_rel = "Plugins/Zbieg.md";
    let away_id = "wasm:Plugins/Zbieg.md";
    let other_rel = "Plugins/Inny.md";
    let other_id = "wasm:Plugins/Inny.md";
    fs::write(
        dir.path().join(away_rel),
        wasm_note("e2e_hooks.wasm", "Zbieg", &["write", "app", "ai"], ""),
    )
    .expect("write Zbieg");
    fs::write(
        dir.path().join(other_rel),
        brulion_wasm_plugins::pack_wasm_plugin_note(
            include_bytes!(
                "../../../../rust/crates/brulion-wasm-plugins/tests/fixtures/listener.wasm"
            ),
            &brulion_wasm_plugins::PackPluginOptions::default(),
        )
        .expect("pack Inny listener plugin note"),
    )
    .expect("write Inny");
    approve(dir.path(), away_rel);
    approve(dir.path(), other_rel);
    let mut notebook = Notebook::opened(dir, switches(&[(away_id, true), (other_id, true)]));
    notebook.heard();

    notebook.write("Pamiętnik.md", "- dużo\n");
    let round = notebook.changed(&["Pamiętnik.md"], Origin::App);
    assert!(
        round
            .notices
            .iter()
            .any(|n| in_every_language("%1: its reactions wrote", &["Zbieg"]).contains(n)),
        "{:?}",
        round.notices
    );

    let list = notebook.session.list_dto();
    let away = listed(&list, away_id);
    let other = listed(&list, other_id);
    assert_eq!(away.reactions_stopped.as_deref(), Some("writes"));
    assert!(away.hooks.is_empty());
    assert_eq!(other.reactions_stopped, None);
    assert!(!other.hooks.is_empty());

    let ping = notebook.session.run_command(away_id, "ping", None);
    assert!(ping.ok, "commands stay usable: {:?}", ping.error);

    let on = notebook.session.enabled_map.clone();
    let Notebook { session, dir, .. } = notebook;
    drop(session);
    let mut reopened = Notebook::opened(dir, on);
    let list = reopened.session.list_dto();
    assert_eq!(
        listed(&list, away_id).reactions_stopped.as_deref(),
        Some("writes")
    );

    reopened.session.feed.switched_on(away_id);
    reopened.session.settle(1);
    let list = reopened.session.list_dto();
    assert_eq!(listed(&list, away_id).reactions_stopped, None);
    let kept = reopened.session.vault.borrow().store_ref().get(STOPPED_KEY);
    assert!(kept.as_object().is_none(), "nothing is kept of it");
}

#[test]
fn a_live_wasm_extension_reacts_again_once_it_is_loaded_again() {
    let dir = tempdir().expect("temp vault");
    let mut notebook = Notebook::opened(dir, switches(&[]));
    let hooks_b64 = encode_base64(&wasm_fixture_bytes("e2e_hooks.wasm"));
    let spec = LiveExtensionSnapshot {
        id: "żywe".to_owned(),
        title: "Żywe".to_owned(),
        source: String::new(),
        permissions: vec!["write".to_owned(), "app".to_owned(), "ai".to_owned()],
        who: "agent".to_owned(),
        wasm_base64: Some(hooks_b64),
    };
    let loaded = notebook.session.load_live_extension(spec.clone(), false);
    assert!(
        loaded.result.ok && loaded.result.pending_approval,
        "{:?}",
        loaded.result.error
    );
    let sha1 = loaded.result.sha256.expect("staged sha1");
    assert!(
        notebook
            .session
            .approve_ephemeral("żywe", &sha1, false)
            .result
            .ok
    );
    notebook.session.settle(1);
    notebook.session.stopped.insert(
        "żywe".to_owned(),
        crate::reactions::Stopped::Writes.name().to_owned(),
    );
    notebook.session.settle(1);
    assert_eq!(
        listed(&notebook.session.list_dto(), "żywe")
            .reactions_stopped
            .as_deref(),
        Some("writes")
    );

    let reloaded = notebook.session.load_live_extension(spec, false);
    assert!(reloaded.result.ok && reloaded.result.pending_approval);
    let sha2 = reloaded.result.sha256.expect("staged sha2");
    assert!(
        notebook
            .session
            .approve_ephemeral("żywe", &sha2, false)
            .result
            .ok
    );
    notebook.session.settle(1);
    assert_eq!(
        listed(&notebook.session.list_dto(), "żywe").reactions_stopped,
        None
    );
}

#[test]
fn notify_burst_respects_hourly_limit() {
    let (mut notebook, id) = hooks_notebook("Notify", &["write", "app", "ai"]);
    notebook.write("Łódź.md", "# Łódź\n");
    notebook.session.sync_from_disk();
    let res = notebook.session.run_command(
        &id,
        "notify-burst",
        Some(&json!({ "count": MAX_NOTIFICATIONS_PER_HOUR + 2 })),
    );
    assert!(res.ok, "{:?}", res.error);
    assert_eq!(res.value["shown"], json!(MAX_NOTIFICATIONS_PER_HOUR));
}

#[test]
fn a_timer_that_ends_in_restricted_mode_is_told_of_never() {
    let (mut notebook, id) = hooks_notebook("Minutnik", &["write", "app", "ai"]);
    let run_out = |notebook: &mut Notebook| {
        let started = notebook.session.run_command(&id, "start-1s", None);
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
fn a_timer_is_heard_by_its_extension_alone_and_after_a_restart_as_late() {
    let dir = tempdir().expect("temp vault");
    let plugins_dir = dir.path().join("Plugins");
    fs::create_dir_all(&plugins_dir).expect("create Plugins dir");
    let m_rel = "Plugins/Minutnik.md";
    let m_id = "wasm:Plugins/Minutnik.md";
    let o_rel = "Plugins/Obcy.md";
    let o_id = "wasm:Plugins/Obcy.md";
    fs::write(
        dir.path().join(m_rel),
        wasm_note("e2e_hooks.wasm", "Minutnik", &["write", "app", "ai"], ""),
    )
    .expect("write Minutnik");
    fs::write(
        dir.path().join(o_rel),
        wasm_note("e2e_hooks.wasm", "Obcy", &["write", "app", "ai"], ""),
    )
    .expect("write Obcy");
    approve(dir.path(), m_rel);
    approve(dir.path(), o_rel);
    let mut notebook = Notebook::opened(dir, switches(&[(m_id, true), (o_id, true)]));

    let start = |notebook: &mut Notebook| {
        let started = notebook.session.run_command(m_id, "start-1s", None);
        assert!(started.ok, "{:?}", started.error);
        notebook.session.settle(1);
    };
    start(&mut notebook);
    let end = notebook.session.report().timer_ms.expect("a timer runs");
    notebook.react(News::default());
    assert!(notebook.heard().is_empty(), "it goes on");
    while jiff::Timestamp::now().as_millisecond() <= end {
        thread::sleep(Duration::from_millis(20));
    }
    notebook.react(News::default());
    assert_eq!(
        notebook.heard(),
        ["timer: label=Sesja żółwia; late=false; seconds=1"]
    );
    assert_eq!(notebook.session.report().timer_ms, None);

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
    assert!(
        heard
            .iter()
            .any(|l| l == "timer: label=Sesja żółwia; late=true; seconds=1"),
        "{heard:?}"
    );
}

#[test]
fn what_happened_in_restricted_mode_is_dropped() {
    let (mut notebook, _id) = hooks_notebook("Słuchacz", &["write", "app", "ai"]);
    notebook.write("Żółw.md", "- w trybie ograniczonym\n");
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
