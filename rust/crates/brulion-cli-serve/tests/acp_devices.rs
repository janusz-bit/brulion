//! The paired-devices relay (`acp::devices`) on its own: what a device that publishes (a phone) is
//! handed through its inbox, and what the device that asked is told meanwhile.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_acp::Scopes;
use brulion_cli_serve::acp::devices::{AcpDevices, Asker};
use brulion_cli_serve::host::{ClockHandle, FsHandle, MemStateFs};
use brulion_cli_serve::http::{Reply, Response};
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
        let clock = Arc::new(FixedClock::new(
            civil::date(2026, 12, 15).at(12, 0, 0, 0),
            1_797_336_000_000,
        ));
        let handle: ClockHandle = clock.clone();
        Self {
            devices: AcpDevices::new("", fs, handle),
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
        let mut chat = Object::new();
        chat.insert("path", "AI/thread--zakupy.md");
        chat.insert("name", "Zakupy na święta — żółć");
        chat.insert("state", "running");
        let mut allow = Object::new();
        allow.insert(
            "*",
            Value::Array(vec![
                Value::from("see"),
                Value::from("steer"),
                Value::from("start"),
            ]),
        );
        let mut body = Object::new();
        body.insert("revision", 3_i64);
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
