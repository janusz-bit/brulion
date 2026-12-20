//! `tst_acp_devices.cpp`: the user's devices and their threads — scopes, a device's connection by
//! when it was heard of, the JSON of devices, publications and inbox requests both ways, and the
//! device's requests.

mod common;

use std::sync::{Arc, Mutex};

use brulion_acp::{
    ASLEEP_MS, DeviceKind, DevicePublication, INBOX_WAIT_SECONDS, InboxRequest, MAX_DEVICES,
    MAX_INBOX_REQUESTS, MAX_INBOX_RESULT_BYTES, MAX_WATCHED, ONLINE_MS, RemoteChat,
    RemoteChatDetail, RemoteChats, RemoteDevice, RemoteDevices, RemoteError, RemoteErrorKind,
    Scope, Scopes, connection_name, connection_of, device_address, device_of, fetch_inbox,
    fetch_remote_chats, fetch_remote_devices, host_address_of, post_remote_chat, publish_device,
    report_inbox_done, scope_for, scope_names, scopes_from, watched_from,
};
use brulion_qtjson::{Object, Value};
use brulion_qurl::Url;
use common::{FakeHost, error_response, j, jo, json_response, q};

fn base() -> Url {
    Url::new("http://nixos.tail1ea20e.ts.net:8790")
}

/// 2026-11-30 21:30 UTC, in milliseconds.
const NOW: i64 = 1_796_074_200_000;

fn s(x: &str) -> String {
    x.to_owned()
}

fn phone() -> RemoteDevice {
    RemoteDevice {
        id: s("dev_7f3a"),
        name: s("Pixel Jadwigi"),
        kind: DeviceKind::Phone,
        app: true,
        active: false,
        last_seen: Some(NOW - 90_000),
        last_active: Some(NOW - 300_000),
        features: vec![s("chats")],
        scopes: Scope::See | Scope::Steer,
    }
}

fn publication() -> DevicePublication {
    let chat = RemoteChat {
        path: s("AI/2026-11-30 Żółw w ogrodzie.md"),
        name: s("Żółw w ogrodzie"),
        partner: s("local:assistant"),
        state: s("asking"),
        question: s("Dodać przypomnienie na jutro?"),
        ..RemoteChat::default()
    };
    let mut detail = RemoteChatDetail {
        path: chat.path.clone(),
        state: s("asking"),
        ..RemoteChatDetail::default()
    };
    detail.question.text = chat.question.clone();
    detail.question.options = vec![s("Tak"), s("Nie")];
    let mut p = DevicePublication {
        chats: RemoteChats {
            revision: 7,
            chats: vec![chat],
            ..RemoteChats::default()
        },
        kind: DeviceKind::Browser,
        active: true,
        last_active: Some(NOW),
        details: vec![detail],
        ..DevicePublication::default()
    };
    p.allow.insert(s("host"), Scopes::ALL);
    p.allow.insert(s("dev_laptop"), Scopes::of(Scope::See));
    p
}

fn detail_of(path: &str) -> RemoteChatDetail {
    RemoteChatDetail {
        path: path.to_owned(),
        state: s("running"),
        partial: s("Piszę…"),
        ..RemoteChatDetail::default()
    }
}

#[test]
fn scopes_by_name() {
    assert_eq!(scope_names(Scopes::ALL), vec!["see", "steer", "start"]);
    assert_eq!(
        scopes_from(&[s("start"), s("see")]),
        Ok(Scope::See | Scope::Start)
    );
    assert_eq!(scopes_from(&[]), Ok(Scopes::NONE));
    assert_eq!(scopes_from(&[s("see"), s("admin")]), Err(s("admin")));
}

#[test]
fn the_scope_a_request_needs() {
    let rows = [
        ("its conversations", "chats", Some(Scope::See)),
        ("a page", "chats/page", Some(Scope::See)),
        ("a picture", "chats/picture", Some(Scope::See)),
        ("a new thread", "chats/start", Some(Scope::Start)),
        ("an answer", "chats/answer", Some(Scope::Steer)),
        ("a message", "chats/send", Some(Scope::Steer)),
        ("Stop", "chats/stop", Some(Scope::Steer)),
        ("an option", "chats/option", Some(Scope::Steer)),
        ("held messages", "chats/resume", Some(Scope::Steer)),
        ("delete a thread", "chats/delete", Some(Scope::Steer)),
        ("rename a thread", "chats/rename", Some(Scope::Steer)),
        ("not a chats request", "projects", None),
        ("a near miss", "chats/answers", None),
    ];
    for (name, endpoint, scope) in rows {
        assert_eq!(scope_for(endpoint), scope, "{name}");
    }
}

#[test]
fn connection_by_when_last_heard() {
    let rows = [
        ("never", None, true, "offline"),
        ("a minute ago, in front", Some(NOW - 60_000), true, "online"),
        (
            "two minutes ago exactly",
            Some(NOW - ONLINE_MS),
            true,
            "online",
        ),
        (
            "a minute ago, in the background",
            Some(NOW - 60_000),
            false,
            "asleep",
        ),
        ("three minutes ago", Some(NOW - 180_000), true, "asleep"),
        ("a day ago exactly", Some(NOW - ASLEEP_MS), false, "asleep"),
        (
            "a day and a second ago",
            Some(NOW - ASLEEP_MS - 1000),
            true,
            "offline",
        ),
        ("a clock ahead", Some(NOW + 30_000), true, "online"),
    ];
    for (name, last_seen, active, connection) in rows {
        assert_eq!(
            connection_name(connection_of(last_seen, active, NOW)),
            connection,
            "{name}"
        );
    }
}

#[test]
fn device_json_both_ways() {
    let d = phone();
    assert_eq!(RemoteDevice::from_json(&d.to_json()), Some(d));
    let computer = RemoteDevice {
        id: s("host"),
        name: s("nixos"),
        app: false,
        ..RemoteDevice::default()
    };
    assert_eq!(RemoteDevice::from_json(&computer.to_json()), Some(computer));
}

#[test]
fn odd_devices_read() {
    let long = format!(r#"{{"id":{}}}"#, q(&"a".repeat(65)));
    let rows = [
        ("no id", r#"{"name":"x"}"#.to_owned(), false),
        ("an id with a slash", r#"{"id":"../dev"}"#.to_owned(), false),
        ("an id too long", long, false),
        ("an id alone", r#"{"id":"dev_1"}"#.to_owned(), true),
    ];
    for (name, json, read) in rows {
        assert_eq!(
            RemoteDevice::from_json(&jo(&json)).is_some(),
            read,
            "{name}"
        );
    }
}

#[test]
fn a_devices_fields_bounded() {
    let name = format!("  Telefon\nŁucji   {}", "ż".repeat(80));
    let d = RemoteDevice::from_json(&jo(&format!(
        r#"{{"id":"dev_1","name":{},"kind":"toaster","scopes":["steer","admin"],"lastSeen":"not a date"}}"#,
        q(&name)
    )))
    .expect("a device");
    assert!(d.name.starts_with("Telefon Łucji żż"));
    assert_eq!(brulion_util::strings::utf16_len(&d.name), 64);
    assert_eq!(d.kind, DeviceKind::Computer); // (a kind nobody knows)
    assert_eq!(d.scopes, Scopes::of(Scope::Steer)); // (the known ones kept)
    assert!(d.last_seen.is_none());
    // A device listed before scopes existed may do all it could.
    assert_eq!(
        RemoteDevice::from_json(&jo(r#"{"id":"dev_1"}"#))
            .unwrap()
            .scopes,
        Scopes::ALL
    );
}

#[test]
fn devices_listed() {
    let mut list: Vec<String> = vec![
        brulion_qtjson::to_json(
            &Value::Object(phone().to_json()),
            brulion_qtjson::JsonFormat::Compact,
        );
        2
    ];
    list.push(r#"{"name":"no id"}"#.to_owned());
    for i in 0..MAX_DEVICES + 5 {
        list.push(format!(r#"{{"id":"dev_{i}"}}"#));
    }
    let read = RemoteDevices::from_json(&jo(&format!(r#"{{"devices":[{}]}}"#, list.join(","))));
    assert_eq!(read.devices.len(), MAX_DEVICES);
    assert_eq!(read.devices[0], phone()); // (listed twice: once)
    assert_eq!(read.devices[1].id, "dev_0");
    assert_eq!(RemoteDevices::from_json(&read.to_json()), read);
}

#[test]
fn the_askers_own_id_named() {
    // A device that publishes through the host finds itself among the devices by `you`.
    let rows: Vec<(&str, Option<Value>, &str)> = vec![
        ("a device's id", Some(Value::from("dev_7")), "dev_7"),
        ("none (the host's app, an older host)", None, ""),
        ("not an id", Some(Value::from("../dev")), ""),
        ("not text", Some(Value::from(7)), ""),
    ];
    for (name, you, read) in rows {
        let mut json = jo("{}");
        json.insert(
            "devices",
            Value::Array(vec![Value::Object(phone().to_json())]),
        );
        if let Some(you) = you {
            json.insert("you", you);
        }
        let d = RemoteDevices::from_json(&json);
        assert_eq!(d.you, read, "{name}");
        assert_eq!(RemoteDevices::from_json(&d.to_json()), d, "{name}");
    }
}

#[test]
fn publications_both_ways() {
    let p = publication();
    assert_eq!(DevicePublication::from_json(&p.to_json()), Some(p.clone()));
    let mut no_revision = p.to_json();
    no_revision.remove("revision");
    assert!(DevicePublication::from_json(&no_revision).is_none());
    let mut odd = p.to_json();
    odd.insert(
        "allow",
        jo(r#"{"dev_ok":["see"],"bad id!":["see"],"*":["see","steer"]}"#),
    );
    let read = DevicePublication::from_json(&odd).expect("read");
    let keys: Vec<&String> = read.allow.keys().collect();
    assert_eq!(keys, vec!["*", "dev_ok"]); // (every device's rule kept, an odd id dropped)
}

#[test]
fn a_publications_details_bounded() {
    // The details of the conversations someone follows: MAX_WATCHED at most, one per path, odd ones
    // dropped.
    let mut p = publication();
    p.details = (0..MAX_WATCHED + 3)
        .map(|i| detail_of(&format!("AI/2026-12-01 Wątek {i}.md")))
        .collect();
    let mut json = p.to_json();
    let mut details = json.value("details").to_array();
    details.insert(0, j(r#"{"path":"../poza.md","state":"running"}"#));
    details.insert(
        0,
        Value::Object(detail_of("AI/2026-12-01 Wątek 1.md").to_json()),
    );
    json.insert("details", Value::Array(details));
    let read = DevicePublication::from_json(&json).expect("read");
    assert_eq!(read.details.len(), MAX_WATCHED);
    assert_eq!(read.details[0].path, "AI/2026-12-01 Wątek 1.md");
    assert_eq!(read.details[1].path, "AI/2026-12-01 Wątek 0.md"); // (the odd one dropped)
    assert_eq!(read.details[2].path, "AI/2026-12-01 Wątek 2.md"); // (Wątek 1 twice: once)
    // A publication without any (a device before them).
    json.remove("details");
    assert!(
        DevicePublication::from_json(&json)
            .unwrap()
            .details
            .is_empty()
    );
}

type Slot<T> = Arc<Mutex<T>>;

#[test]
fn what_others_follow() {
    // The paths a host wants the details of (someone follows them), with its inbox's answer and a
    // publication's.
    let a = "AI/2026-12-01 Żółw.md";
    let b = "AI/2026-12-01 Plan.md";
    let many: Vec<String> = (0..MAX_WATCHED + 2)
        .map(|i| format!("AI/W {i}.md"))
        .collect();
    let first: Vec<String> = many[..MAX_WATCHED].to_vec();
    let rows: Vec<(&str, Option<String>, Vec<String>)> = vec![
        (
            "two",
            Some(format!("[{},{}]", q(a), q(b))),
            vec![s(a), s(b)],
        ),
        ("none", None, vec![]),
        (
            "not a conversation, twice",
            Some(format!(r#"["../x.md",{},7,{},"Notatki/x.md"]"#, q(a), q(a))),
            vec![s(a)],
        ),
        (
            "too many",
            Some(format!(
                "[{}]",
                many.iter().map(|p| q(p)).collect::<Vec<_>>().join(",")
            )),
            first,
        ),
    ];
    for (name, watch, read) in rows {
        let mut answer = jo(r#"{"requests":[]}"#);
        if let Some(watch) = watch {
            answer.insert("watch", j(&watch));
        }
        let host = FakeHost::new();
        let from_inbox: Slot<Vec<String>> = Arc::new(Mutex::new(vec![s("stale")]));
        let sink = Arc::clone(&from_inbox);
        fetch_inbox(
            &*host,
            &base(),
            "tok",
            1,
            Box::new(move |_, w, _| *sink.lock().unwrap() = w),
        );
        (host.take_first().done)(json_response(
            200,
            &brulion_qtjson::to_json(
                &Value::Object(answer.clone()),
                brulion_qtjson::JsonFormat::Compact,
            ),
        ));
        assert_eq!(*from_inbox.lock().unwrap(), read, "{name}");
        let from_publish: Slot<Vec<String>> = Arc::new(Mutex::new(vec![s("stale")]));
        let sink = Arc::clone(&from_publish);
        publish_device(
            &*host,
            &base(),
            "tok",
            &publication(),
            Box::new(move |w, _| *sink.lock().unwrap() = w),
        );
        answer.remove("requests");
        (host.take_first().done)(json_response(
            200,
            &brulion_qtjson::to_json(&Value::Object(answer), brulion_qtjson::JsonFormat::Compact),
        ));
        assert_eq!(*from_publish.lock().unwrap(), read, "{name}");
    }
    assert!(watched_from(&Object::new()).is_empty());
}

#[test]
fn inbox_requests() {
    let body = jo(r#"{"path":"AI/x.md","option":"tak"}"#);
    let request = |id: &str, endpoint: &str| {
        InboxRequest {
            id: id.to_owned(),
            endpoint: endpoint.to_owned(),
            body: body.clone(),
        }
        .to_json()
    };
    let rows = [
        ("an answer", request("req_1", "chats/answer"), true),
        ("a new thread", request("req_2", "chats/start"), true),
        ("a page transcript", request("req_2b", "chats/page"), true),
        ("delete a thread", request("req_2c", "chats/delete"), true),
        ("rename a thread", request("req_2d", "chats/rename"), true),
        (
            "its list (the host answers it)",
            request("req_3", "chats"),
            false,
        ),
        ("not a chats request", request("req_4", "pair"), false),
        ("no id", request("", "chats/stop"), false),
    ];
    for (name, json, read) in rows {
        let r = InboxRequest::from_json(&json);
        assert_eq!(r.is_some(), read, "{name}");
        if let Some(r) = r {
            assert_eq!(r.to_json(), json, "{name}");
        }
    }
}

#[test]
fn the_devices_requests() {
    let host = FakeHost::new();
    let got: Slot<Option<(RemoteDevices, RemoteError)>> = Arc::new(Mutex::new(None));
    let sink = Arc::clone(&got);
    fetch_remote_devices(
        &*host,
        &base(),
        "tok",
        Box::new(move |d, e| *sink.lock().unwrap() = Some((d, e))),
    );
    let list = host.take_first();
    assert_eq!(list.request.method, "GET");
    assert_eq!(list.endpoint(), "devices");
    let answer = RemoteDevices {
        devices: vec![phone()],
        you: String::new(),
    };
    (list.done)(json_response(
        200,
        &brulion_qtjson::to_json(
            &Value::Object(answer.to_json()),
            brulion_qtjson::JsonFormat::Compact,
        ),
    ));
    let (devices, error) = got.lock().unwrap().take().unwrap();
    assert!(!error.failed());
    assert_eq!(devices, answer);

    // A publication.
    let published: Slot<Option<RemoteError>> = Arc::new(Mutex::new(None));
    let sink = Arc::clone(&published);
    publish_device(
        &*host,
        &base(),
        "tok",
        &publication(),
        Box::new(move |_, e| *sink.lock().unwrap() = Some(e)),
    );
    let publish = host.take_first();
    assert_eq!(publish.request.method, "POST");
    assert_eq!(publish.endpoint(), "devices/publish");
    assert_eq!(
        DevicePublication::from_json(&publish.body()),
        Some(publication())
    );
    (publish.done)(error_response(404, "not_found", "no such endpoint")); // (an older host)
    let error = published.lock().unwrap().take().unwrap();
    assert!(error.failed());
    assert_eq!(error.status, 404);
}

#[test]
fn a_devices_chats() {
    // GET chats of a device that publishes through the host: appchats' long poll, the device named.
    let host = FakeHost::new();
    let got: Slot<Option<RemoteChats>> = Arc::new(Mutex::new(None));
    let sink = Arc::clone(&got);
    fetch_remote_chats(
        &*host,
        &base(),
        "tok",
        6,
        10,
        "AI/x.md",
        Box::new(move |c, _| *sink.lock().unwrap() = Some(c)),
        "dev_7f3a",
    );
    let poll = host.take_first();
    assert_eq!(poll.endpoint(), "chats");
    assert_eq!(poll.query().query_item_value("device"), "dev_7f3a");
    assert_eq!(poll.query().query_item_value("since"), "6");
    (poll.done)(json_response(
        200,
        &brulion_qtjson::to_json(
            &Value::Object(publication().chats.to_json()),
            brulion_qtjson::JsonFormat::Compact,
        ),
    ));
    assert_eq!(got.lock().unwrap().take().unwrap(), publication().chats);
}

#[test]
fn a_devices_address() {
    // A relayed device as an address of its own: every request goes to its host, naming it.
    let phone = device_address(&base(), "dev_7f3a");
    assert_eq!(device_of(&phone), "dev_7f3a");
    assert_eq!(host_address_of(&phone), base());
    assert_eq!(device_of(&base()), "");
    let host = FakeHost::new();
    post_remote_chat(
        &*host,
        &phone,
        "tok",
        "chats/stop",
        &jo(r#"{"path":"AI/x.md"}"#),
        Box::new(|_| {}),
    );
    let stop = host.take_first();
    assert!(!stop.url().has_fragment());
    assert_eq!(stop.endpoint(), "chats/stop");
    assert_eq!(stop.body(), jo(r#"{"path":"AI/x.md","device":"dev_7f3a"}"#));
    fetch_remote_chats(&*host, &phone, "tok", -1, 0, "", Box::new(|_, _| {}), "");
    let list = host.take_first();
    assert!(!list.url().has_fragment());
    assert_eq!(list.query().query_item_value("device"), "dev_7f3a");
    assert_eq!(list.query().query_item_value("since"), "-1"); // (the endpoint's own query kept)
}

#[test]
fn the_inbox_long_poll() {
    let host = FakeHost::new();
    let got: Slot<Vec<InboxRequest>> = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&got);
    fetch_inbox(
        &*host,
        &base(),
        "tok",
        600,
        Box::new(move |r, _, _| *sink.lock().unwrap() = r),
    );
    let poll = host.take_first();
    assert_eq!(poll.endpoint(), "devices/inbox");
    assert_eq!(
        poll.query().query_item_value("wait"),
        INBOX_WAIT_SECONDS.to_string()
    ); // (bounded)
    assert!(poll.request.timeout_ms >= INBOX_WAIT_SECONDS as u32 * 1000);
    let mut requests: Vec<String> = vec![r#"{"id":"req_x","endpoint":"chats"}"#.to_owned()]; // (dropped)
    for i in 0..MAX_INBOX_REQUESTS + 3 {
        requests.push(format!(
            r#"{{"id":"req_{i}","endpoint":"chats/stop","body":{{}}}}"#
        ));
    }
    (poll.done)(json_response(
        200,
        &format!(r#"{{"requests":[{}]}}"#, requests.join(",")),
    ));
    let requests = got.lock().unwrap().clone();
    assert_eq!(requests.len(), MAX_INBOX_REQUESTS);
    assert_eq!(requests[0].id, "req_0");

    // Done, and refused with why.
    let error = RemoteError::new(
        RemoteErrorKind::Refused,
        409,
        "no_question",
        "Nie ma pytania",
    );
    let none = Object::new();
    report_inbox_done(
        &*host,
        &base(),
        "tok",
        "req_0",
        &RemoteError::default(),
        Box::new(|_| {}),
        &none,
    );
    report_inbox_done(
        &*host,
        &base(),
        "tok",
        "req_1",
        &error,
        Box::new(|_| {}),
        &none,
    );
    assert_eq!(host.take_first().body(), jo(r#"{"id":"req_0","ok":true}"#));
    assert_eq!(
        host.take_first().body(),
        jo(r#"{"id":"req_1","ok":false,"code":"no_question","message":"Nie ma pytania"}"#)
    );
    // With what the method answered (a new conversation's row): sent along while it is small, never
    // with a refusal, left out when too large.
    let row = jo(r#"{"path":"AI/2026-12-03 Żółw.md","state":"running"}"#);
    report_inbox_done(
        &*host,
        &base(),
        "tok",
        "req_2",
        &RemoteError::default(),
        Box::new(|_| {}),
        &row,
    );
    report_inbox_done(
        &*host,
        &base(),
        "tok",
        "req_3",
        &error,
        Box::new(|_| {}),
        &row,
    );
    let big = jo(&format!(
        r#"{{"path":{}}}"#,
        q(&"ż".repeat(MAX_INBOX_RESULT_BYTES))
    ));
    report_inbox_done(
        &*host,
        &base(),
        "tok",
        "req_4",
        &RemoteError::default(),
        Box::new(|_| {}),
        &big,
    );
    assert_eq!(host.take_first().body().value("result").to_object(), row);
    assert!(!host.take_first().body().contains_key("result"));
    assert_eq!(host.take_first().body(), jo(r#"{"id":"req_4","ok":true}"#));
}
