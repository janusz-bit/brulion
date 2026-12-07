use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use brulion_acp::{DeviceKind, Scope, Scopes};
use brulion_app_ai_devices::devicepublisher::{
    Answer, DevicePublisher, MIN_INTERVAL_MS, PublisherHost, RETRY_OLD_MS, method_for,
};
use brulion_app_ai_devices::testing::ManualHttp;
use brulion_host::Http;
use brulion_host::testing::FixedClock;
use brulion_qtjson::{Object, parse as parse_json};
use jiff::civil::DateTime;

#[test]
fn method_for_maps_all_inbox_endpoints() {
    assert_eq!(method_for("chats/send"), "chatSend");
    assert_eq!(method_for("chats/start"), "chatStart");
    assert_eq!(method_for("chats/stop"), "chatStop");
    assert_eq!(method_for("chats/answer"), "chatAnswer");
    assert_eq!(method_for("chats/option"), "chatOption");
    assert_eq!(method_for("chats/resume"), "chatResume");
    assert_eq!(method_for("chats/unknown"), "");
}

#[test]
fn publishes_polls_inbox_dispatches_and_reports_done() {
    let http = Rc::new(ManualHttp::new());
    let clock = Arc::new(FixedClock::new(
        DateTime::constant(2026, 11, 23, 12, 0, 0, 0),
        1_795_435_200_000,
    ));

    let mut pub_ctrl = DevicePublisher::new(
        Rc::clone(&http) as Rc<dyn Http>,
        Arc::clone(&clock) as Arc<dyn brulion_host::Clock>,
    );
    pub_ctrl.set_kind(DeviceKind::Phone);
    pub_ctrl.set_live(Some(Rc::new(|path: &str| {
        if path.is_empty() {
            parse_json(br#"{"revision":3,"chats":[{"path":"AI/rozmowa.md","name":"Rozmowa","state":"running"}]}"#)
                .expect("json")
                .to_object()
        } else {
            parse_json(r#"{"revision":3,"chats":[],"detail":{"path":"AI/rozmowa.md","state":"running","partial":"Piszę…"}}"#.as_bytes())
                .expect("json")
                .to_object()
        }
    })));

    let dispatched = Rc::new(RefCell::new(Vec::<(String, Object)>::new()));
    let dispatched_cb = Rc::clone(&dispatched);
    pub_ctrl.set_dispatch(Some(Rc::new(move |method, params, reply| {
        dispatched_cb.borrow_mut().push((method.to_owned(), params));
        let mut res = Object::new();
        res.insert("path", "AI/nowa.md");
        reply(Answer::ok(res));
    })));

    let mut allow = BTreeMap::new();
    allow.insert("*".to_owned(), Scopes::of(Scope::See));
    allow.insert("http://dom:8790#host".to_owned(), Scope::See | Scope::Steer);
    pub_ctrl.set_allow(allow);

    pub_ctrl.set_hosts(vec![PublisherHost {
        url: "http://dom:8790".to_owned(),
        token: "tok-1".to_owned(),
    }]);

    // First publish goes out immediately.
    let req = http
        .take_method_matching("POST", "devices/publish")
        .expect("publish request");
    let body = parse_json(&req.request.body).expect("body").to_object();
    assert_eq!(body.value("kind").to_qstring(), "phone");
    assert!(body.value("allow").to_object().value("host").is_array());
    assert!(body.value("details").is_undefined());

    // Host answers with watch list -> starts inbox poll AND schedules coalesced republish with detail.
    let watch_resp = parse_json(br#"{"watch":["AI/rozmowa.md"]}"#)
        .expect("json")
        .to_object();
    req.reply_json(200, &watch_resp);

    let inbox_req = http
        .take_method_matching("GET", "devices/inbox")
        .expect("inbox poll");

    // Advance past coalescing delay -> republish now includes watched conversation detail!
    clock.advance(MIN_INTERVAL_MS as i64);
    pub_ctrl.run_timers();
    let pub2 = http
        .take_method_matching("POST", "devices/publish")
        .expect("republish with details");
    let body2 = parse_json(&pub2.request.body).expect("body2").to_object();
    let details = body2.value("details").as_array().expect("details array");
    assert_eq!(details.len(), 1);
    assert_eq!(
        details[0].to_object().value("partial").to_qstring(),
        "Piszę…"
    );
    pub2.reply_json(200, &watch_resp);

    // Inbox delivers a command with a "from" field that must be stripped before dispatch.
    let inbox_body = parse_json(
        r#"{"watch":["AI/rozmowa.md"],"requests":[{"id":"req_1","endpoint":"chats/send","body":{"path":"AI/rozmowa.md","text":"Cześć","from":"host"}}]}"#
            .as_bytes(),
    )
    .expect("inbox json")
    .to_object();
    inbox_req.reply_json(200, &inbox_body);

    let calls = dispatched.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "chatSend");
    assert!(calls[0].1.value("from").is_undefined());
    assert_eq!(calls[0].1.value("text").to_qstring(), "Cześć");

    let done_req = http
        .take_method_matching("POST", "devices/done")
        .expect("report done");
    let done_body = parse_json(&done_req.request.body)
        .expect("done body")
        .to_object();
    assert_eq!(done_body.value("id").to_qstring(), "req_1");
    assert!(done_body.value("ok").to_bool());
    assert_eq!(
        done_body
            .value("result")
            .to_object()
            .value("path")
            .to_qstring(),
        "AI/nowa.md"
    );
}

#[test]
fn backs_off_for_old_host_404() {
    let http = Rc::new(ManualHttp::new());
    let clock = Arc::new(FixedClock::new(
        DateTime::constant(2026, 11, 23, 12, 0, 0, 0),
        1_795_435_200_000,
    ));
    let mut pub_ctrl = DevicePublisher::new(
        Rc::clone(&http) as Rc<dyn Http>,
        Arc::clone(&clock) as Arc<dyn brulion_host::Clock>,
    );
    pub_ctrl.set_hosts(vec![PublisherHost {
        url: "http://stary:8790".to_owned(),
        token: "tok".to_owned(),
    }]);

    let req = http
        .take_method_matching("POST", "devices/publish")
        .expect("first publish");
    req.reply_error(404, "not_found", "no such endpoint");

    // Coalesced change during 404 backoff does NOT re-send.
    pub_ctrl.changed();
    clock.advance(MIN_INTERVAL_MS as i64);
    pub_ctrl.run_timers();
    assert_eq!(http.pending_count(), 0);

    // After RETRY_OLD_MS elapses, next publish tries again.
    clock.advance(RETRY_OLD_MS + 1000);
    pub_ctrl.changed();
    clock.advance(MIN_INTERVAL_MS as i64);
    pub_ctrl.run_timers();
    assert_eq!(http.pending_count(), 1);
}
