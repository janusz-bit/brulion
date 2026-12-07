use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_acp::{RemoteError, RemoteErrorKind, SendMode};
use brulion_app_ai_devices::computerchats::{
    Computer, ComputerChats, ComputerChatsEvent, MIN_POLL_GAP_MS, error_text, scope_text,
};
use brulion_app_ai_devices::testing::ManualHttp;
use brulion_host::Http;
use brulion_host::testing::FixedClock;
use brulion_qtjson::parse as parse_json;
use jiff::civil::DateTime;

#[test]
fn error_text_and_scope_text_cover_all_refusals() {
    assert_eq!(error_text("Biuro", &RemoteError::default()), "");
    assert!(
        error_text(
            "Biuro",
            &RemoteError::new(RemoteErrorKind::Network, 0, "", "timeout")
        )
        .contains("cannot be reached")
    );
    assert!(
        error_text(
            "Biuro",
            &RemoteError::new(RemoteErrorKind::Unauthorized, 401, "unauthorized", "")
        )
        .contains("no longer paired")
    );
    assert!(
        error_text(
            "Biuro",
            &RemoteError::new(RemoteErrorKind::Version, 0, "", "")
        )
        .contains("another version")
    );
    assert!(
        error_text(
            "Biuro",
            &RemoteError::new(RemoteErrorKind::Malformed, 200, "", "bad json")
        )
        .contains("does not understand")
    );

    let code_cases = [
        ("app_unavailable", "does not run on Biuro"),
        ("no_question", "answered already"),
        ("busy", "still running"),
        ("not_found", "does not know this conversation"),
        ("not_held", "No messages wait"),
        ("device_asleep", "may be asleep"),
        ("no_device", "does not share its threads"),
    ];
    for (code, want) in code_cases {
        let msg = error_text(
            "Biuro",
            &RemoteError::new(RemoteErrorKind::Refused, 409, code, ""),
        );
        assert!(msg.contains(want), "{code} -> {msg:?}");
    }

    assert!(scope_text("Biuro", "see").contains("may not see"));
    assert!(scope_text("Biuro", "start").contains("may not start"));
    assert!(scope_text("Biuro", "steer").contains("may not steer"));
    assert!(
        error_text(
            "Biuro",
            &RemoteError::new(RemoteErrorKind::Refused, 403, "scope", "start")
        )
        .contains("may not start")
    );
}

#[test]
fn polls_watches_fetches_pages_and_steers_conversations() {
    let http = Rc::new(ManualHttp::new());
    let clock = Arc::new(FixedClock::new(
        DateTime::constant(2026, 11, 23, 12, 0, 0, 0),
        1_795_435_200_000,
    ));

    let mut cc = ComputerChats::new(
        Rc::clone(&http) as Rc<dyn Http>,
        Arc::clone(&clock) as Arc<dyn brulion_host::Clock>,
    );
    cc.set_local_messages(Some(Rc::new(|_| 1)));
    cc.set_computers(vec![
        Computer {
            url: "http://biuro:8790/".to_owned(),
            token: "tok".to_owned(),
            host: "Biuro".to_owned(),
        },
        Computer {
            url: "http://biuro:8790#device=dev_tel".to_owned(),
            token: "tok".to_owned(),
            host: "Telefon".to_owned(),
        },
    ]);
    assert_eq!(cc.computers().len(), 2);

    // Initial long poll for Biuro arrives with a running chat that has 2 messages (> local 1).
    let poll_req = http
        .take_method_matching("GET", "chats?since=-1")
        .expect("initial long poll");
    let body = parse_json(
        r#"{
            "revision": 5,
            "chats": [{"path": "AI/2026-11-23 Żółw.md", "name": "Żółw", "state": "running", "messages": 2}],
            "agents": [{"id": "acp:claude", "name": "Claude Code", "running": 1}]
        }"#
        .as_bytes(),
    )
    .expect("json")
    .to_object();
    poll_req.reply_json(200, &body);

    assert!(cc.attached("http://biuro:8790"));
    assert_eq!(cc.agents_of("http://biuro:8790").len(), 1);
    assert!(cc.find("ai/2026-11-23 żółw.md").is_some());

    // Automatically fetched page because remote messages (2) > local (1).
    let page_req = http
        .take_method_matching("GET", "chats/page")
        .expect("page fetch");
    let page_body = parse_json(r#"{"text":"- 🧑 Hej\n- 🤖 Cześć, żółwiu!"}"#.as_bytes())
        .expect("json")
        .to_object();
    page_req.reply_json(200, &page_body);
    assert_eq!(cc.page_messages("AI/2026-11-23 Żółw.md"), 2);
    assert!(cc.page("AI/2026-11-23 Żółw.md").contains("żółwiu"));
    assert!(cc.take_events().contains(&ComputerChatsEvent::PageChanged(
        "AI/2026-11-23 Żółw.md".to_owned()
    )));

    // Watching a listed path triggers an immediate quick poll (since=-1, wait=0).
    cc.watch("AI/2026-11-23 Żółw.md");
    let quick = http
        .take_method_matching("GET", "wait=0")
        .expect("quick poll on watch");
    let detail_body = parse_json(
        r#"{
            "revision": 6,
            "chats": [{"path": "AI/2026-11-23 Żółw.md", "name": "Żółw", "state": "asking", "question": "Pozwolić?", "messages": 2}],
            "detail": {"path": "AI/2026-11-23 Żółw.md", "state": "asking", "partial": "Sprawdzam…", "messages": 2}
        }"#
        .as_bytes(),
    )
    .expect("json")
    .to_object();
    quick.reply_json(200, &detail_body);
    assert_eq!(
        cc.detail("AI/2026-11-23 Żółw.md").expect("detail").partial,
        "Sprawdzam…"
    );

    // Answer & send actions hit the right endpoints and trigger a quick poll on completion.
    let answer_err = Rc::new(RefCell::new(None::<String>));
    let answer_cb = Rc::clone(&answer_err);
    cc.answer(
        "AI/2026-11-23 Żółw.md",
        "Tak",
        Box::new(move |e| *answer_cb.borrow_mut() = Some(e)),
    );
    let ans_req = http
        .take_method_matching("POST", "chats/answer")
        .expect("POST chats/answer");
    ans_req.reply_json(
        200,
        &parse_json(br#"{"ok":true}"#).expect("json").to_object(),
    );
    assert_eq!(answer_err.borrow().as_deref(), Some(""));

    let send_err = Rc::new(RefCell::new(None::<String>));
    let send_cb = Rc::clone(&send_err);
    cc.send(
        "AI/2026-11-23 Żółw.md",
        "Kontynuuj",
        &[],
        SendMode::Steer,
        Box::new(move |e| *send_cb.borrow_mut() = Some(e)),
    );
    let send_req = http
        .take_method_matching("POST", "chats/send")
        .expect("POST chats/send");
    send_req.reply_json(
        200,
        &parse_json(br#"{"ok":true}"#).expect("json").to_object(),
    );
    assert_eq!(send_err.borrow().as_deref(), Some(""));

    // Start new thread on Biuro.
    let started = Rc::new(RefCell::new((String::new(), String::new())));
    let started_cb = Rc::clone(&started);
    cc.start(
        "http://biuro:8790",
        "sklep",
        "Napraw testy",
        "acp:claude",
        "",
        "",
        &[],
        Box::new(move |path, err| *started_cb.borrow_mut() = (path, err)),
    );
    let start_req = http
        .take_method_matching("POST", "chats/start")
        .expect("POST chats/start");
    start_req.reply_json(
        200,
        &parse_json(br#"{"path":"AI/nowy.md"}"#)
            .expect("json")
            .to_object(),
    );
    assert_eq!(started.borrow().0, "AI/nowy.md");
    assert_eq!(started.borrow().1, "");

    // Next long poll fires after MIN_POLL_GAP_MS.
    clock.advance(MIN_POLL_GAP_MS as i64);
    cc.run_timers();
    assert!(http.take_method_matching("GET", "wait=25").is_some());
}

#[test]
fn unauthorized_drops_state_and_stops_polling() {
    let http = Rc::new(ManualHttp::new());
    let clock = Arc::new(FixedClock::new(
        DateTime::constant(2026, 11, 23, 12, 0, 0, 0),
        1_795_435_200_000,
    ));
    let mut cc = ComputerChats::new(
        Rc::clone(&http) as Rc<dyn Http>,
        Arc::clone(&clock) as Arc<dyn brulion_host::Clock>,
    );
    cc.set_retry_delays(100, 200, 300, 500);
    cc.set_computers(vec![Computer {
        url: "http://biuro:8790".to_owned(),
        token: "tok".to_owned(),
        host: "Biuro".to_owned(),
    }]);

    let r1 = http.take_first().expect("poll 1");
    r1.reply_json(
        200,
        &parse_json(br#"{"revision":1,"chats":[{"path":"AI/a.md","name":"A","state":"running"}]}"#)
            .expect("json")
            .to_object(),
    );
    assert!(cc.attached("http://biuro:8790"));

    clock.advance(MIN_POLL_GAP_MS as i64);
    cc.run_timers();
    let r2 = http.take_first().expect("poll 2");
    r2.reply_error(401, "unauthorized", "revoked");
    assert!(!cc.attached("http://biuro:8790"));
    assert!(cc.chats().is_empty());
    assert!(cc.next_timer_ms().is_none());
}
