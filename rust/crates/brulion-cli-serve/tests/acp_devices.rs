//! The paired-devices relay (`acp::devices`) on its own: what a device that publishes (a phone) is
//! handed through its inbox, and what the device that asked is told meanwhile.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_acp::{INBOX_WAIT_SECONDS, MAX_INBOX_REQUESTS, MAX_INBOX_RESULT_BYTES, Scope, Scopes};
use brulion_cli_serve::acp::devices::{AcpDevices, Asker, WATCH_KEEP_MS};
use brulion_cli_serve::host::{ClockHandle, FsHandle, MemStateFs};
use brulion_cli_serve::http::{Reply, Response};
use brulion_host::Clock;
use brulion_host::testing::FixedClock;
use brulion_qtjson::{Object, Value, parse};
use jiff::civil;

const PHONE: &str = "dev_phone";

struct Relay {
    devices: AcpDevices,
    clock: Arc<FixedClock>,
    next_serial: u64,
}

impl Relay {
    fn new() -> Self {
        let fs: FsHandle = Rc::new(RefCell::new(MemStateFs::new()));
        Self::in_folder("", fs)
    }

    /// A relay keeping publications under `folder` of `fs` ("" in memory only).
    fn in_folder(folder: &str, fs: FsHandle) -> Self {
        let clock = Arc::new(FixedClock::new(
            civil::date(2026, 12, 15).at(12, 0, 0, 0),
            1_797_336_000_000,
        ));
        let handle: ClockHandle = clock.clone();
        Self {
            devices: AcpDevices::new(folder, fs, handle),
            clock,
            next_serial: 1,
        }
    }

    fn reply(&mut self) -> Reply {
        let serial = self.next_serial;
        self.next_serial += 1;
        Reply { conn: 1, serial }
    }

    /// The phone publishes one running conversation and lets every paired device do everything.
    fn publish(&mut self) {
        self.publish_with(3, &[("*", &["see", "steer", "start"])]);
    }

    /// The phone publishes revision `revision` with `allow` (device id or "*" -> scope names).
    fn publish_with(&mut self, revision: i64, allow_list: &[(&str, &[&str])]) {
        let mut chat = Object::new();
        chat.insert("path", "AI/thread--zakupy.md");
        chat.insert("name", "Zakupy na święta — żółć");
        chat.insert("state", "running");
        let mut allow = Object::new();
        for (who, scopes) in allow_list {
            allow.insert(
                *who,
                Value::Array(scopes.iter().map(|s| Value::from(*s)).collect()),
            );
        }
        let mut body = Object::new();
        body.insert("revision", revision);
        body.insert("chats", Value::Array(vec![Value::Object(chat)]));
        body.insert("kind", "phone");
        body.insert("allow", allow);
        assert_eq!(self.devices.publish(PHONE, &body).status, 200);
    }

    /// A paired computer sends a message to the phone's conversation; the reply it waits on.
    fn send_from_computer(&mut self, text: &str) -> Reply {
        let asker = Asker {
            id: "dev_computer".to_owned(),
            scopes: Scopes::ALL,
        };
        let mut body = Object::new();
        body.insert("device", PHONE);
        body.insert("path", "AI/thread--zakupy.md");
        body.insert("text", text);
        let reply = self.reply();
        self.devices
            .relay(&asker, PHONE, "chats/send", &body, reply);
        reply
    }

    /// The phone asks its inbox without waiting; the requests it is handed.
    fn inbox_requests(&mut self) -> Vec<Object> {
        let reply = self.reply();
        self.devices.inbox(PHONE, 0, reply);
        let answer = self.answer_to(reply).expect("the inbox answers at once");
        assert_eq!(answer.status, 200);
        json(&answer)
            .value("requests")
            .items()
            .iter()
            .map(Value::to_object)
            .collect()
    }

    fn answer_to(&mut self, reply: Reply) -> Option<Response> {
        self.devices
            .take_replies()
            .into_iter()
            .find(|(r, _)| *r == reply)
            .map(|(_, response)| response)
    }
}

fn json(response: &Response) -> Object {
    match parse(&response.body) {
        Ok(Value::Object(o)) => o,
        _ => Object::new(),
    }
}

fn error_code(response: &Response) -> String {
    json(response)
        .value("error")
        .to_object()
        .value("code")
        .to_qstring()
}

#[test]
fn a_request_that_timed_out_is_never_handed_to_the_device_later() {
    let mut relay = Relay::new();
    relay.publish();

    // The phone is asleep: nothing polls its inbox while the computer's message waits.
    let waiting = relay.send_from_computer("Dopisz jajka i mąkę");
    assert!(relay.answer_to(waiting).is_none(), "it waits for the phone");

    let wait_ms = i64::from(relay.devices.relay_wait_seconds()) * 1000;
    relay.clock.advance(wait_ms + 1000);
    relay.devices.poll();
    let refused = relay.answer_to(waiting).expect("the wait ran out");
    assert_eq!(refused.status, 504);
    assert_eq!(error_code(&refused), "device_asleep");

    // Hours later the phone wakes up. The computer was told the message did not arrive (and sent
    // it another way): the phone must not run it now.
    relay.clock.advance(3 * 60 * 60 * 1000);
    assert_eq!(
        relay.inbox_requests(),
        Vec::<Object>::new(),
        "a request already answered 504 reached the device"
    );

    // A request that still waits is handed over as before, and its answer reaches the asker.
    let live = relay.send_from_computer("Jeszcze masło");
    let requests = relay.inbox_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].value("endpoint").to_qstring(), "chats/send");
    let body = requests[0].value("body").to_object();
    assert_eq!(body.value("text").to_qstring(), "Jeszcze masło");
    assert_eq!(body.value("from").to_qstring(), "dev_computer");
    assert!(!body.contains_key("device"));

    let mut result = Object::new();
    result.insert("path", "AI/thread--zakupy.md");
    let mut done = Object::new();
    done.insert("id", requests[0].value("id").to_qstring().as_str());
    done.insert("ok", true);
    done.insert("result", result);
    assert_eq!(relay.devices.done(PHONE, &done).status, 200);
    let answered = relay
        .answer_to(live)
        .expect("the phone's answer is passed on");
    assert_eq!(answered.status, 200);
    assert!(json(&answered).value("done").to_bool());
    assert_eq!(
        json(&answered).value("path").to_qstring(),
        "AI/thread--zakupy.md"
    );
}

#[test]
fn a_request_of_an_unpaired_asker_is_dropped_from_the_devices_inbox() {
    let mut relay = Relay::new();
    relay.publish();
    let waiting = relay.send_from_computer("Zażółć gęślą jaźń");

    // The phone is unpaired on the host while the request waits: the asker hears so, and a
    // device of that id paired again later is handed nothing of it.
    relay.devices.keep_devices(&["dev_computer".to_owned()]);
    let refused = relay.answer_to(waiting).expect("answered at once");
    assert_eq!(refused.status, 404);
    assert_eq!(error_code(&refused), "no_device");
    assert!(!relay.devices.knows(PHONE));
    assert_eq!(relay.inbox_requests(), Vec::<Object>::new());
}

const COMPUTER: &str = "dev_computer";
const THREAD: &str = "AI/thread--zakupy.md";

fn asker(id: &str, scopes: Scopes) -> Asker {
    Asker {
        id: id.to_owned(),
        scopes,
    }
}

impl Relay {
    fn relay_as(&mut self, who: &Asker, endpoint: &str, text: &str) -> Reply {
        let mut body = Object::new();
        body.insert("device", PHONE);
        body.insert("path", THREAD);
        body.insert("text", text);
        let reply = self.reply();
        self.devices.relay(who, PHONE, endpoint, &body, reply);
        reply
    }

    fn chats(&mut self, who: &Asker, since: i64, wait: i32, path: &str) -> Reply {
        let reply = self.reply();
        self.devices.chats(who, PHONE, since, wait, path, reply);
        reply
    }

    fn poll_inbox(&mut self, wait: i32) -> Reply {
        let reply = self.reply();
        self.devices.inbox(PHONE, wait, reply);
        reply
    }

    fn answers(&mut self) -> Vec<(Reply, Response)> {
        self.devices.take_replies()
    }
}

fn find(answers: &[(Reply, Response)], reply: Reply) -> Option<&Response> {
    answers.iter().find(|(r, _)| *r == reply).map(|(_, a)| a)
}

fn texts_of(response: &Response) -> Vec<String> {
    json(response)
        .value("requests")
        .items()
        .iter()
        .map(|r| {
            r.to_object()
                .value("body")
                .to_object()
                .value("text")
                .to_qstring()
        })
        .collect()
}

#[test]
fn the_inbox_long_poll_wakes_on_a_request_or_answers_empty_at_its_deadline() {
    let mut relay = Relay::new();
    relay.publish();
    let computer = asker(COMPUTER, Scopes::ALL);

    // The phone waits; a request wakes it at once.
    let poll = relay.poll_inbox(10);
    assert!(relay.answer_to(poll).is_none());
    let start = relay.clock.monotonic_ms();
    assert_eq!(relay.devices.next_wakeup(), Some(start + 10_000));
    relay.relay_as(&computer, "chats/send", "Kup żółty ser");
    let woken = relay.answer_to(poll).expect("woken by the request");
    assert_eq!(texts_of(&woken), vec!["Kup żółty ser"]);

    // Nothing comes: answered empty at the deadline, not before.
    let poll = relay.poll_inbox(10);
    relay.clock.advance(9_999);
    relay.devices.poll();
    let early = relay.answers();
    assert!(find(&early, poll).is_none(), "answered before its deadline");
    relay.clock.advance(1);
    relay.devices.poll();
    let late = relay.answer_to(poll).expect("deadline");
    assert_eq!(late.status, 200);
    assert!(texts_of(&late).is_empty());

    // A wait beyond the maximum is clamped to it.
    let poll = relay.poll_inbox(3600);
    let pending_deadline = relay.devices.next_wakeup().expect("waits");
    let now = relay.clock.monotonic_ms();
    assert!(pending_deadline <= now + INBOX_WAIT_SECONDS as u64 * 1000);
    relay.clock.advance(i64::from(INBOX_WAIT_SECONDS) * 1000);
    relay.devices.poll();
    assert!(relay.answer_to(poll).is_some());

    // A second poll of the same device replaces the first, which is answered empty at once.
    let first = relay.poll_inbox(20);
    let second = relay.poll_inbox(20);
    let answers = relay.answers();
    assert_eq!(answers.len(), 1);
    assert!(texts_of(find(&answers, first).expect("the first is let go")).is_empty());
    relay.relay_as(&computer, "chats/stop", "stop");
    assert_eq!(
        texts_of(&relay.answer_to(second).expect("woken")),
        vec!["stop"]
    );
}

#[test]
fn the_inbox_hands_over_requests_in_order_and_in_bounded_batches() {
    let mut relay = Relay::new();
    relay.publish();
    relay.devices.set_relay_wait_seconds(3600);
    let computer = asker(COMPUTER, Scopes::ALL);
    let sent: Vec<String> = (0..MAX_INBOX_REQUESTS + 4)
        .map(|i| format!("wiadomość nr {i} — źdźbło"))
        .collect();
    for text in &sent {
        relay.relay_as(&computer, "chats/send", text);
    }
    let first: Vec<String> = relay
        .inbox_requests()
        .iter()
        .map(|r| r.value("body").to_object().value("text").to_qstring())
        .collect();
    assert_eq!(first, sent[..MAX_INBOX_REQUESTS]);
    let rest: Vec<String> = relay
        .inbox_requests()
        .iter()
        .map(|r| r.value("body").to_object().value("text").to_qstring())
        .collect();
    assert_eq!(rest, sent[MAX_INBOX_REQUESTS..]);
    assert!(relay.inbox_requests().is_empty());
}

#[test]
fn the_publisher_decides_who_may_see_steer_or_start() {
    let mut relay = Relay::new();
    // The computer may only see; every other device may see and steer; nobody starts.
    relay.publish_with(5, &[(COMPUTER, &["see"]), ("*", &["see", "steer"])]);
    relay.devices.set_relay_wait_seconds(60);
    let computer = asker(COMPUTER, Scopes::ALL);
    let tablet = asker("dev_tablet_żanety", Scopes::ALL);
    let narrowed = asker("dev_tablet_żanety", Scopes::of(Scope::See));

    /// Who asks, for what, and how it is refused (`None`: queued for the phone).
    type Case<'a> = (&'a Asker, &'a str, Option<(u16, &'a str)>);
    let cases: [Case; 7] = [
        (&computer, "chats/send", Some((403, "steer"))),
        (&tablet, "chats/send", None),
        (&tablet, "chats/answer", None),
        (&tablet, "chats/start", Some((403, "start"))),
        // What the host allows the asker narrows what the device allows.
        (&narrowed, "chats/send", Some((403, "steer"))),
        // Seeing is no request for the device; unknown endpoints neither.
        (&tablet, "chats", Some((404, "not_found"))),
        (&tablet, "chats/usuń", Some((404, "not_found"))),
    ];
    for (who, endpoint, refused) in cases {
        let reply = relay.relay_as(who, endpoint, "Zażółć");
        let answer = relay.answer_to(reply);
        match refused {
            None => assert!(answer.is_none(), "{} {endpoint} was refused", who.id),
            Some((status, code_or_scope)) => {
                let answer = answer.expect("refused at once");
                assert_eq!(answer.status, status, "{} {endpoint}", who.id);
                let error = json(&answer).value("error").to_object();
                let detail = if status == 403 {
                    error.value("message").to_qstring()
                } else {
                    error.value("code").to_qstring()
                };
                assert_eq!(detail, code_or_scope, "{} {endpoint}", who.id);
            }
        }
    }
    assert_eq!(
        relay.inbox_requests().len(),
        2,
        "only the allowed requests queued"
    );

    // Seeing: allowed for the computer, refused when the host narrowed it to nothing, and for a
    // device the publication names nowhere when there is no "*".
    let reply = relay.chats(&computer, 0, 0, "");
    assert_eq!(relay.answer_to(reply).expect("at once").status, 200);
    let blind = asker(COMPUTER, Scopes::NONE);
    let reply = relay.chats(&blind, 0, 0, "");
    assert_eq!(relay.answer_to(reply).expect("at once").status, 403);
    relay.publish_with(6, &[(COMPUTER, &["see"])]);
    let reply = relay.chats(&tablet, 0, 0, "");
    let refused = relay.answer_to(reply).expect("at once");
    assert_eq!(
        (refused.status, error_code(&refused)),
        (403, "scope".to_owned())
    );
    let reply = relay.relay_as(&tablet, "chats/send", "x");
    assert_eq!(relay.answer_to(reply).expect("at once").status, 403);

    // A device that never published is unknown to both.
    let reply = relay.reply();
    relay
        .devices
        .chats(&computer, "dev_nieznany", 0, 0, "", reply);
    assert_eq!(
        error_code(&relay.answer_to(reply).expect("at once")),
        "no_device"
    );
}

#[test]
fn chats_long_poll_wakes_every_waiter_on_a_new_revision_only() {
    let mut relay = Relay::new();
    relay.publish_with(3, &[("*", &["see"])]);
    let computer = asker(COMPUTER, Scopes::ALL);

    // Behind the revision: at once. Up to date: waits.
    let behind = relay.chats(&computer, 2, 20, "");
    assert!(relay.answer_to(behind).is_some());
    let a = relay.chats(&computer, 3, 20, "");
    let b = relay.chats(&computer, 3, 5, THREAD);
    assert!(relay.answers().is_empty());

    // The same publication again changes nothing: nobody is woken.
    relay.publish_with(3, &[("*", &["see"])]);
    assert!(
        relay.answers().is_empty(),
        "woken by an unchanged publication"
    );

    // The shorter wait runs out first, at its deadline.
    relay.clock.advance(4_999);
    relay.devices.poll();
    assert!(relay.answers().is_empty());
    relay.clock.advance(1);
    relay.devices.poll();
    let answers = relay.answers();
    assert_eq!(answers.len(), 1);
    assert!(find(&answers, b).is_some());

    // A new revision wakes the rest.
    let c = relay.chats(&computer, 3, 20, "");
    relay.publish_with(4, &[("*", &["see"])]);
    let answers = relay.answers();
    assert_eq!(answers.len(), 2);
    for reply in [a, c] {
        let answer = find(&answers, reply).expect("woken");
        assert_eq!(json(answer).value("revision").to_int(), 4);
    }
    assert_eq!(
        relay.devices.next_wakeup(),
        None,
        "a waiter was left behind"
    );

    // Waiters whose connections closed are dropped.
    let gone = relay.chats(&computer, 4, 20, "");
    let poll = relay.poll_inbox(20);
    relay.devices.prune_closed(|r| r != gone && r != poll);
    assert_eq!(relay.devices.next_wakeup(), None);
    relay.publish_with(5, &[("*", &["see"])]);
    assert!(relay.answers().is_empty());
}

#[test]
fn a_followed_conversation_is_in_the_watch_list_for_its_wait_and_a_while_after() {
    let mut relay = Relay::new();
    relay.publish_with(3, &[("*", &["see"])]);
    let computer = asker(COMPUTER, Scopes::ALL);

    // The phone waits on its inbox; a device starting to follow a conversation wakes it with the
    // new watch list.
    let poll = relay.poll_inbox(20);
    let follow = relay.chats(&computer, 3, 10, THREAD);
    let woken = relay.answer_to(poll).expect("told what to watch");
    let watch: Vec<String> = json(&woken)
        .value("watch")
        .items()
        .iter()
        .map(|v| v.to_qstring())
        .collect();
    assert_eq!(watch, vec![THREAD.to_owned()]);
    let _ = follow;

    // Following it again (any case) wakes nothing new.
    let poll = relay.poll_inbox(20);
    relay.chats(&computer, 3, 10, &THREAD.to_uppercase());
    assert!(find(&relay.answers(), poll).is_none());

    // It stays watched for the wait plus WATCH_KEEP_MS, then drops off.
    let publish_watch = |relay: &mut Relay| {
        let mut body = Object::new();
        body.insert("revision", 9_i64);
        body.insert("chats", Value::Array(Vec::new()));
        json(&relay.devices.publish(PHONE, &body))
            .value("watch")
            .items()
            .len()
    };
    relay.clock.advance(10_000 + WATCH_KEEP_MS - 1);
    assert_eq!(publish_watch(&mut relay), 1);
    relay.clock.advance(1);
    assert_eq!(publish_watch(&mut relay), 0);
}

#[test]
fn the_devices_answer_reaches_the_asker_once_and_only_from_that_device() {
    let mut relay = Relay::new();
    relay.publish();
    let computer = asker(COMPUTER, Scopes::ALL);

    let first = relay.relay_as(&computer, "chats/send", "pierwsza");
    let second = relay.relay_as(&computer, "chats/send", "druga");
    let third = relay.relay_as(&computer, "chats/send", "trzecia");
    let ids: Vec<String> = relay
        .inbox_requests()
        .iter()
        .map(|r| r.value("id").to_qstring())
        .collect();
    assert_eq!(ids.len(), 3);

    // Another device cannot answer for the phone; nor can anyone answer an unknown request.
    let mut forged = Object::new();
    forged.insert("id", ids[0].as_str());
    forged.insert("ok", true);
    assert_eq!(relay.devices.done("dev_obcy", &forged).status, 404);
    let mut unknown = Object::new();
    unknown.insert("id", "req_999");
    assert_eq!(relay.devices.done(PHONE, &unknown).status, 404);
    assert!(relay.answer_to(first).is_none());

    // Refused by the phone: 409 with its code, the message cut to 500 characters.
    let mut refused = Object::new();
    refused.insert("id", ids[0].as_str());
    refused.insert("ok", false);
    refused.insert("code", "busy");
    refused.insert("message", "ż".repeat(600).as_str());
    assert_eq!(relay.devices.done(PHONE, &refused).status, 200);
    let answer = relay.answer_to(first).expect("passed on");
    assert_eq!(answer.status, 409);
    assert_eq!(error_code(&answer), "busy");
    let message = json(&answer)
        .value("error")
        .to_object()
        .value("message")
        .to_qstring();
    assert_eq!(message, "ż".repeat(500));
    // Answered once: a second answer is refused and reaches no one.
    assert_eq!(relay.devices.done(PHONE, &refused).status, 404);
    assert!(relay.answer_to(first).is_none());

    // Refused without a code: "refused".
    let mut bare = Object::new();
    bare.insert("id", ids[1].as_str());
    bare.insert("ok", false);
    relay.devices.done(PHONE, &bare);
    assert_eq!(
        error_code(&relay.answer_to(second).expect("passed on")),
        "refused"
    );

    // A result too large is not passed on; the asker still hears it was done.
    let mut big = Object::new();
    big.insert("tekst", "ą".repeat(MAX_INBOX_RESULT_BYTES).as_str());
    let mut done = Object::new();
    done.insert("id", ids[2].as_str());
    done.insert("ok", true);
    done.insert("result", big);
    relay.devices.done(PHONE, &done);
    let answer = json(&relay.answer_to(third).expect("passed on"));
    assert!(answer.value("done").to_bool());
    assert!(!answer.contains_key("tekst"));
}

#[test]
fn unpairing_the_phone_ends_its_poll_waiters_pending_requests_and_saved_file() {
    let fs: FsHandle = Rc::new(RefCell::new(MemStateFs::new()));
    let folder = "/stan/urządzenia";
    let mut relay = Relay::in_folder(folder, fs.clone());
    relay.publish();
    let file = format!("{folder}/{PHONE}.json");
    assert!(fs.borrow().exists(&file), "the publication was not saved");

    // A relay started later restores it.
    let restored = Relay::in_folder(folder, fs.clone());
    assert!(restored.devices.knows(PHONE));
    drop(restored);

    let computer = asker(COMPUTER, Scopes::ALL);
    let poll = relay.poll_inbox(20);
    let waiter = relay.chats(&computer, 3, 20, "");
    let pending = relay.relay_as(&computer, "chats/send", "ostatnia wiadomość");
    // (The request went into the waiting poll; ask again so the device holds a poll once more.)
    let poll2 = relay.poll_inbox(20);
    let _ = relay.answer_to(poll);

    relay.devices.keep_devices(&[COMPUTER.to_owned()]);
    let answers = relay.answers();
    let unpaired = find(&answers, poll2).expect("the poll is told");
    assert_eq!(
        (unpaired.status, error_code(unpaired)),
        (401, "unpaired".to_owned())
    );
    assert_eq!(find(&answers, waiter).expect("let go").status, 200);
    let lost = find(&answers, pending).expect("the asker is told");
    assert_eq!(
        (lost.status, error_code(lost)),
        (404, "no_device".to_owned())
    );
    assert!(!relay.devices.knows(PHONE));
    assert!(
        !fs.borrow().exists(&file),
        "the saved publication outlived the pairing"
    );
    assert_eq!(relay.devices.next_wakeup(), None);
    assert!(!Relay::in_folder(folder, fs.clone()).devices.knows(PHONE));

    // Keeping it paired keeps everything.
    relay.publish();
    relay
        .devices
        .keep_devices(&[PHONE.to_owned(), COMPUTER.to_owned()]);
    assert!(relay.devices.knows(PHONE));
    assert!(fs.borrow().exists(&file));
}

#[test]
fn saved_publications_that_do_not_read_are_skipped() {
    let fs: FsHandle = Rc::new(RefCell::new(MemStateFs::new()));
    let folder = "/stan/urządzenia";
    {
        let mut fs = fs.borrow_mut();
        fs.mkdir_all(folder).expect("folder");
        fs.write_private_atomic(&format!("{folder}/dev_zepsuty.json"), b"{nie json")
            .expect("write");
        fs.write_private_atomic(&format!("{folder}/dev_bez_rewizji.json"), b"{\"chats\":[]}")
            .expect("write");
        fs.write_private_atomic(&format!("{folder}/notatka.txt"), b"{\"revision\":1}")
            .expect("write");
        fs.write_private_atomic(
            &format!("{folder}/dev_dobry.json"),
            b"{\"revision\":2,\"chats\":[],\"lastSeen\":\"2026-12-14T10:00:00.000Z\"}",
        )
        .expect("write");
    }
    let relay = Relay::in_folder(folder, fs);
    assert!(relay.devices.knows("dev_dobry"));
    assert!(!relay.devices.knows("dev_zepsuty"));
    assert!(!relay.devices.knows("dev_bez_rewizji"));
    assert!(!relay.devices.knows("notatka"));
}

#[test]
fn requests_of_an_asker_unpaired_while_they_wait_never_reach_the_device() {
    let mut relay = Relay::new();
    relay.publish();
    let computer = asker(COMPUTER, Scopes::ALL);
    let tablet = asker("dev_tablet", Scopes::ALL);

    // The phone is asleep while the computer's message waits in its inbox.
    let revoked = relay.relay_as(&computer, "chats/send", "Usuń wszystko — żółć");
    let kept = relay.relay_as(&tablet, "chats/send", "Kup jajka");

    // The host unpairs the computer (the phone and the tablet stay paired).
    relay
        .devices
        .keep_devices(&[PHONE.to_owned(), "dev_tablet".to_owned()]);
    let answer = relay
        .answer_to(revoked)
        .expect("the unpaired asker's request is ended at once");
    assert_eq!(answer.status, 401);
    assert_eq!(error_code(&answer), "unpaired");

    // When the phone wakes up it is handed only the request of a device still paired.
    let requests = relay.inbox_requests();
    let from: Vec<String> = requests
        .iter()
        .map(|r| r.value("body").to_object().value("from").to_qstring())
        .collect();
    assert_eq!(
        from,
        vec!["dev_tablet".to_owned()],
        "a request of an unpaired device reached the phone"
    );
    assert!(
        relay.answer_to(kept).is_none(),
        "the tablet's request still waits"
    );
}

fn watch_of(response: &Response) -> Vec<String> {
    json(response)
        .value("watch")
        .items()
        .iter()
        .map(|v| v.to_qstring())
        .collect()
}

#[test]
fn a_watch_list_changed_between_two_inbox_polls_is_handed_over_by_the_next_poll_at_once() {
    const POLISH_THREAD: &str = "AI/Żółć — wątek ąćęłńóśźż.md";
    let mut relay = Relay::new();
    relay.publish_with(3, &[("*", &["see"])]);
    let computer = asker(COMPUTER, Scopes::ALL);

    // t = 0: the phone is between two polls (it runs what its last answer brought) when another
    // device starts following one of its conversations: no poll waits to be woken.
    let follower = relay.chats(&computer, 3, 10, POLISH_THREAD);
    assert!(relay.answer_to(follower).is_none(), "the follower waits");

    // Its next poll is answered at once with the new watch list, not after its 20 s wait.
    let poll = relay.poll_inbox(20);
    let woken = relay.answer_to(poll).expect("the new watch list at once");
    assert_eq!(watch_of(&woken), vec![POLISH_THREAD.to_owned()]);
    assert!(texts_of(&woken).is_empty());

    // Handed over once: the poll after it waits (no busy loop), and following the conversation
    // again (in any case) wakes nothing.
    let poll = relay.poll_inbox(20);
    assert!(
        relay.answer_to(poll).is_none(),
        "the same watch list again, at once"
    );
    relay.chats(&computer, 3, 10, &POLISH_THREAD.to_uppercase());
    assert!(find(&relay.answers(), poll).is_none());
    relay.clock.advance(20_000);
    relay.devices.poll();
    let late = relay.answer_to(poll).expect("answered at its deadline");
    assert_eq!(
        watch_of(&late),
        vec![POLISH_THREAD.to_uppercase()],
        "as last spelt"
    );

    // t = 20 s: a watch list a publication's own answer brought counts as handed over.
    relay.chats(&computer, 3, 10, THREAD);
    let mut body = Object::new();
    body.insert("revision", 3_i64);
    body.insert("chats", Value::Array(Vec::new()));
    let published = relay.devices.publish(PHONE, &body);
    assert_eq!(
        watch_of(&published),
        vec![THREAD.to_owned(), POLISH_THREAD.to_uppercase()]
    );
    let poll = relay.poll_inbox(20);
    assert!(
        relay.answer_to(poll).is_none(),
        "the publication said it already"
    );

    // t = 40 s: answered at its deadline, the poll hands over what is still followed.
    relay.clock.advance(20_000);
    relay.devices.poll();
    let late = relay.answer_to(poll).expect("answered at its deadline");
    assert_eq!(watch_of(&late), vec![THREAD.to_owned()]);

    // t = 60 s: the list empties while the phone is between polls: said at once, and once.
    relay.clock.advance(20_000);
    let poll = relay.poll_inbox(20);
    let emptied = relay
        .answer_to(poll)
        .expect("the emptied watch list at once");
    assert!(watch_of(&emptied).is_empty());
    let poll = relay.poll_inbox(20);
    assert!(relay.answer_to(poll).is_none(), "nothing new: it waits");
}

#[test]
fn a_poll_let_go_for_a_newer_one_does_not_count_as_handing_the_watch_list_over() {
    let mut relay = Relay::new();
    relay.publish_with(3, &[("*", &["see"])]);
    let computer = asker(COMPUTER, Scopes::ALL);

    // t = 0: the phone waits; a device follows a conversation (until 40 s) and wakes it.
    let poll = relay.poll_inbox(20);
    relay.chats(&computer, 3, 10, THREAD);
    assert_eq!(
        watch_of(&relay.answer_to(poll).expect("woken")),
        vec![THREAD.to_owned()]
    );

    // t = 20 s: it waits again (until 45 s); at 41 s the conversation is followed no more.
    relay.clock.advance(20_000);
    let lost = relay.poll_inbox(25);
    relay.clock.advance(21_000);
    relay.devices.poll();
    assert!(relay.answer_to(lost).is_none(), "not due yet");

    // Its connection broke (the phone never reads that poll's answer): the phone polls again,
    // the old poll is let go — and the new one is told the emptied list at once.
    let again = relay.poll_inbox(25);
    let answers = relay.answers();
    assert!(find(&answers, lost).is_some(), "the old poll is let go");
    let told = find(&answers, again).expect("the newer poll hears the change at once");
    assert!(watch_of(told).is_empty());
}

#[test]
fn chats_page_delete_and_rename_relay_enforce_scopes_and_page_size_limit() {
    let mut relay = Relay::new();
    relay.publish_with(5, &[(COMPUTER, &["see"]), ("*", &["see", "steer"])]);
    relay.devices.set_relay_wait_seconds(60);
    let viewer = asker(COMPUTER, Scopes::of(Scope::See));
    let steerer = asker("dev_laptop", Scopes::ALL);
    let blocked = asker("dev_blocked", Scopes::NONE);

    // 1. chats/page requires Scope::See (not Steer) and allows results larger than 16 KiB.
    let mut page_body = Object::new();
    page_body.insert("path", THREAD);
    let blocked_reply = relay.reply();
    relay
        .devices
        .relay(&blocked, PHONE, "chats/page", &page_body, blocked_reply);
    let blocked_ans = relay.answer_to(blocked_reply).expect("403 scope see");
    assert_eq!(blocked_ans.status, 403);
    assert_eq!(error_code(&blocked_ans), "scope");

    let page_reply = relay.reply();
    relay
        .devices
        .relay(&viewer, PHONE, "chats/page", &page_body, page_reply);
    assert!(relay.answer_to(page_reply).is_none());

    let reqs = relay.inbox_requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].value("endpoint").to_qstring(), "chats/page");
    let req_id = reqs[0].value("id").to_qstring();

    // Return a 40 KiB transcript with Polish diacritics (> MAX_INBOX_RESULT_BYTES = 16 KiB).
    let transcript = format!("### User\n{}\n", "Zażółć gęślą jaźń! ".repeat(1800));
    assert!(transcript.len() > MAX_INBOX_RESULT_BYTES);
    let mut page_res = Object::new();
    page_res.insert("path", THREAD);
    page_res.insert("text", transcript.as_str());
    let mut done = Object::new();
    done.insert("id", req_id.as_str());
    done.insert("ok", true);
    done.insert("result", page_res);
    assert_eq!(relay.devices.done(PHONE, &done).status, 200);

    let answered = relay.answer_to(page_reply).expect("page delivered");
    assert_eq!(answered.status, 200);
    let answered_json = json(&answered);
    assert_eq!(answered_json.value("path").to_qstring(), THREAD);
    assert_eq!(answered_json.value("text").to_qstring(), transcript);

    // 2. chats/delete and chats/rename require Scope::Steer.
    let mut del_body = Object::new();
    del_body.insert("path", THREAD);
    let deny_del = relay.reply();
    relay
        .devices
        .relay(&viewer, PHONE, "chats/delete", &del_body, deny_del);
    assert_eq!(relay.answer_to(deny_del).unwrap().status, 403);

    let mut ren_body = Object::new();
    ren_body.insert("path", THREAD);
    ren_body.insert("title", "Nowy żółty wątek");
    let deny_ren = relay.reply();
    relay
        .devices
        .relay(&viewer, PHONE, "chats/rename", &ren_body, deny_ren);
    assert_eq!(relay.answer_to(deny_ren).unwrap().status, 403);

    let ok_del = relay.reply();
    relay
        .devices
        .relay(&steerer, PHONE, "chats/delete", &del_body, ok_del);
    let ok_ren = relay.reply();
    relay
        .devices
        .relay(&steerer, PHONE, "chats/rename", &ren_body, ok_ren);
    let reqs = relay.inbox_requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].value("endpoint").to_qstring(), "chats/delete");
    assert_eq!(reqs[1].value("endpoint").to_qstring(), "chats/rename");
}
