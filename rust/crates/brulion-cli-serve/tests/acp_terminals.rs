//! The remote pseudo-terminals of `acp serve --projects` (`acp::terminals::AcpTerminals`) on their
//! own: opening through a fake PTY spawner, input, resize, long-polled output on a fake clock, the
//! answer and backlog limits, ownership, hangup, unpairing and idle eviction.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_acp::{
    MAX_TERMINAL_ANSWER_BYTES, MAX_TERMINAL_COLUMNS, MAX_TERMINAL_INPUT_BYTES, MAX_TERMINAL_ROWS,
    MAX_TERMINALS_PER_DEVICE, RemoteTerminalOpen, TERMINAL_BACKLOG_BYTES,
};
use brulion_cli_serve::acp::terminals::{
    AcpTerminals, MAX_INPUT_BODY_BYTES, MAX_RESIZE_BODY_BYTES, PtyFactory, PtyProcess,
    UnavailablePtyFactory,
};
use brulion_cli_serve::host::ClockHandle;
use brulion_cli_serve::http::{Reply, Request, Response};
use brulion_host::Clock;
use brulion_host::testing::FixedClock;
use brulion_qt::base64;
use brulion_qtjson::{Object, Value, parse};
use jiff::civil;

const PHONE: &str = "dev_telefon_łucji";
const LAPTOP: &str = "dev_laptop_żanety";
const FOLDER: &str = "/home/ala/Projekty/zażółć";

/// What the fake PTYs saw, shared between the test and the spawner.
#[derive(Debug, Default)]
struct PtyLog {
    spawned: Vec<(String, String, i32, i32)>,
    written: Vec<(String, Vec<u8>)>,
    resized: Vec<(String, i32, i32)>,
    closed: Vec<String>,
    /// Ids whose `write` reports failure (the program stopped reading).
    broken: Vec<String>,
    /// `spawn` fails with this text when set.
    spawn_error: Option<String>,
}

type Shared = Rc<RefCell<PtyLog>>;

struct FakePty {
    id: String,
    log: Shared,
}

impl PtyProcess for FakePty {
    fn write(&mut self, data: &[u8]) -> bool {
        let mut log = self.log.borrow_mut();
        if log.broken.contains(&self.id) {
            return false;
        }
        log.written.push((self.id.clone(), data.to_vec()));
        true
    }

    fn resize(&mut self, columns: i32, rows: i32) {
        self.log
            .borrow_mut()
            .resized
            .push((self.id.clone(), columns, rows));
    }

    fn close(&mut self) {
        self.log.borrow_mut().closed.push(self.id.clone());
    }
}

struct FakeFactory {
    log: Shared,
}

impl PtyFactory for FakeFactory {
    fn available(&self) -> bool {
        true
    }

    fn spawn(
        &mut self,
        id: &str,
        folder: &str,
        columns: i32,
        rows: i32,
    ) -> Result<Box<dyn PtyProcess>, String> {
        let mut log = self.log.borrow_mut();
        if let Some(error) = &log.spawn_error {
            return Err(error.clone());
        }
        log.spawned
            .push((id.to_owned(), folder.to_owned(), columns, rows));
        Ok(Box::new(FakePty {
            id: id.to_owned(),
            log: self.log.clone(),
        }))
    }
}

struct Rig {
    terminals: AcpTerminals,
    clock: Arc<FixedClock>,
    log: Shared,
    next_serial: u64,
}

impl Rig {
    fn new() -> Self {
        let log: Shared = Rc::default();
        let clock = Arc::new(FixedClock::new(
            civil::date(2026, 12, 16).at(9, 30, 0, 0),
            1_797_413_400_000,
        ));
        let handle: ClockHandle = clock.clone();
        let terminals = AcpTerminals::new(Box::new(FakeFactory { log: log.clone() }), handle);
        Self {
            terminals,
            clock,
            log,
            next_serial: 1,
        }
    }

    fn reply(&mut self) -> Reply {
        let serial = self.next_serial;
        self.next_serial += 1;
        Reply { conn: 7, serial }
    }

    fn open(&mut self, device: &str) -> String {
        let response = self
            .terminals
            .open(device, FOLDER, &RemoteTerminalOpen::default());
        assert_eq!(response.status, 201, "{}", body_text(&response));
        json(&response).value("terminal").to_qstring()
    }

    /// Sends `method terminals/<parts…>` with `query` and `body`; the reply it waits on.
    fn send(&mut self, device: &str, parts: &[&str], query: &str, body: &[u8]) -> Reply {
        let mut all = vec!["terminals"];
        all.extend_from_slice(parts);
        let request = Request {
            method: "POST".to_owned(),
            query: query.to_owned(),
            body: body.to_vec(),
            ..Request::default()
        };
        let reply = self.reply();
        self.terminals.request(device, &all, &request, reply);
        reply
    }

    /// Sends a request that is answered at once and returns that answer.
    fn call(&mut self, device: &str, parts: &[&str], query: &str, body: &[u8]) -> Response {
        let reply = self.send(device, parts, query, body);
        self.answer_to(reply).expect("answered at once")
    }

    fn input(&mut self, device: &str, id: &str, data: &[u8]) -> Response {
        let mut body = Object::new();
        body.insert("data", base64::encode(data));
        self.call(device, &[id, "input"], "", &object_bytes(&body))
    }

    fn resize(&mut self, device: &str, id: &str, body: &str) -> Response {
        self.call(device, &[id, "resize"], "", body.as_bytes())
    }

    fn output(&mut self, device: &str, id: &str, from: i64, wait: i32) -> Reply {
        self.send(
            device,
            &[id, "output"],
            &format!("from={from}&wait={wait}"),
            b"",
        )
    }

    fn answer_to(&mut self, reply: Reply) -> Option<Response> {
        let mut found = None;
        for (r, response) in self.terminals.take_replies() {
            if r == reply {
                assert!(found.is_none(), "one reply answered twice");
                found = Some(response);
            }
        }
        found
    }
}

fn object_bytes(o: &Object) -> Vec<u8> {
    brulion_qtjson::to_json(
        &Value::Object(o.clone()),
        brulion_qtjson::JsonFormat::Compact,
    )
    .into_bytes()
}

fn body_text(response: &Response) -> String {
    String::from_utf8_lossy(&response.body).into_owned()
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

/// `(from, data, next, exited, exitCode?)` of an output answer.
fn chunk(response: &Response) -> (i64, Vec<u8>, i64, bool, Option<i64>) {
    assert_eq!(response.status, 200, "{}", body_text(response));
    let o = json(response);
    let data =
        base64::decode_strict(o.value("data").to_qstring().as_bytes()).expect("the data is base64");
    let code = o
        .contains_key("exitCode")
        .then(|| i64::from(o.value("exitCode").to_int()));
    (
        o.value("from").to_double() as i64,
        data,
        o.value("next").to_double() as i64,
        o.value("exited").to_bool(),
        code,
    )
}

#[test]
fn opening_spawns_in_the_folder_and_caps_terminals_per_device() {
    let mut rig = Rig::new();
    let open = RemoteTerminalOpen {
        columns: 132,
        rows: 43,
        ..RemoteTerminalOpen::default()
    };
    let first = rig.terminals.open(PHONE, FOLDER, &open);
    assert_eq!(first.status, 201);
    assert_eq!(json(&first).value("terminal").to_qstring(), "t_1");
    assert_eq!(
        rig.log.borrow().spawned,
        vec![("t_1".to_owned(), FOLDER.to_owned(), 132, 43)]
    );

    for _ in 1..MAX_TERMINALS_PER_DEVICE {
        rig.open(PHONE);
    }
    assert_eq!(rig.terminals.count(), MAX_TERMINALS_PER_DEVICE);
    let refused = rig
        .terminals
        .open(PHONE, FOLDER, &RemoteTerminalOpen::default());
    assert_eq!(refused.status, 429);
    assert_eq!(error_code(&refused), "too_many_terminals");
    assert_eq!(rig.log.borrow().spawned.len(), MAX_TERMINALS_PER_DEVICE);

    // The cap is per device: another one still opens its own, with ids never reused.
    let other = rig.open(LAPTOP);
    assert_eq!(other, format!("t_{}", MAX_TERMINALS_PER_DEVICE + 1));

    // A closed terminal frees its place.
    let deleted = rig.call(PHONE, &["t_1"], "", b"");
    assert_eq!(deleted.status, 204);
    assert_ne!(rig.open(PHONE), "t_1");
}

#[test]
fn a_host_without_terminals_or_a_failing_spawn_opens_nothing() {
    let clock: ClockHandle = Arc::new(FixedClock::new(
        civil::date(2026, 12, 16).at(9, 30, 0, 0),
        0,
    ));
    let mut none = AcpTerminals::new(Box::new(UnavailablePtyFactory), clock);
    assert!(!none.available());
    let refused = none.open(PHONE, FOLDER, &RemoteTerminalOpen::default());
    assert_eq!(refused.status, 404);
    assert_eq!(error_code(&refused), "no_terminals");
    assert_eq!(none.count(), 0);

    let mut rig = Rig::new();
    rig.log.borrow_mut().spawn_error = Some("brak powłoki: /bin/zsh".to_owned());
    let failed = rig
        .terminals
        .open(PHONE, FOLDER, &RemoteTerminalOpen::default());
    assert_eq!(failed.status, 500);
    assert_eq!(error_code(&failed), "terminal_failed");
    assert!(
        json(&failed)
            .value("error")
            .to_object()
            .value("message")
            .to_qstring()
            .contains("brak powłoki: /bin/zsh")
    );
    assert_eq!(rig.terminals.count(), 0);
}

#[test]
fn headers_pick_the_method_and_body_limit_of_each_endpoint() {
    /// Path parts, method, body limit, early status.
    type Case<'a> = (&'a [&'a str], &'a str, Option<i64>, Option<u16>);
    let cases: &[Case] = &[
        (&["terminals", "t_1"], "DELETE", None, None),
        (&["terminals", "t_1"], "GET", None, Some(405)),
        (&["terminals", "t_1", "output"], "GET", None, None),
        (&["terminals", "t_1", "output"], "POST", None, Some(405)),
        (
            &["terminals", "t_1", "input"],
            "POST",
            Some(MAX_INPUT_BODY_BYTES),
            None,
        ),
        (
            &["terminals", "t_1", "input"],
            "PUT",
            Some(MAX_INPUT_BODY_BYTES),
            Some(405),
        ),
        (
            &["terminals", "t_1", "resize"],
            "POST",
            Some(MAX_RESIZE_BODY_BYTES),
            None,
        ),
        (&["terminals", "t_1", "zażółć"], "POST", None, Some(404)),
        (&["terminals", "t_1", "output", "x"], "GET", None, Some(404)),
    ];
    for (parts, method, limit, status) in cases {
        let (max_body, early) = AcpTerminals::headers(parts, method);
        assert_eq!(max_body, *limit, "{parts:?} {method}");
        assert_eq!(early.map(|r| r.status), *status, "{parts:?} {method}");
    }
    // The input limit fits the largest input in base64 with JSON around it.
    assert!(MAX_INPUT_BODY_BYTES as usize > MAX_TERMINAL_INPUT_BYTES.div_ceil(3) * 4);
}

#[test]
fn input_reaches_the_pty_byte_for_byte_and_bad_input_is_refused() {
    let mut rig = Rig::new();
    let id = rig.open(PHONE);

    let text = "echo 'zażółć gęślą jaźń' ąćęłńóśźż\n";
    assert_eq!(rig.input(PHONE, &id, text.as_bytes()).status, 204);
    assert_eq!(
        rig.log.borrow().written,
        vec![(id.clone(), text.as_bytes().to_vec())]
    );

    // Not base64, Polish text sent raw (not Latin-1, so never base64), no data, malformed JSON.
    let bad_bodies: [&[u8]; 5] = [
        br#"{"data":"nie*base64"}"#,
        r#"{"data":"zażółć"}"#.as_bytes(),
        br#"{"data":42}"#,
        b"{}",
        b"{\"data\":",
    ];
    for body in bad_bodies {
        let refused = rig.call(PHONE, &[&id, "input"], "", body);
        assert_eq!(refused.status, 400, "{}", String::from_utf8_lossy(body));
        assert_eq!(error_code(&refused), "bad_input");
    }
    assert_eq!(
        rig.log.borrow().written.len(),
        1,
        "nothing more was written"
    );

    // The input limit holds to the byte.
    let largest = vec![b'a'; MAX_TERMINAL_INPUT_BYTES];
    assert_eq!(rig.input(PHONE, &id, &largest).status, 204);
    let one_more = vec![b'a'; MAX_TERMINAL_INPUT_BYTES + 1];
    let refused = rig.input(PHONE, &id, &one_more);
    assert_eq!(refused.status, 400);
    assert_eq!(rig.log.borrow().written.len(), 2);

    // A program that stopped reading, and one that ended: 409.
    rig.log.borrow_mut().broken.push(id.clone());
    let ended = rig.input(PHONE, &id, b"ls\n");
    assert_eq!(ended.status, 409);
    assert_eq!(error_code(&ended), "terminal_ended");
    rig.log.borrow_mut().broken.clear();
    rig.terminals.on_pty_finished(&id, 0);
    let ended = rig.input(PHONE, &id, b"ls\n");
    assert_eq!(ended.status, 409);
    assert_eq!(rig.log.borrow().written.len(), 2);
}

#[test]
fn resize_takes_whole_sizes_in_range_and_refuses_the_rest() {
    let mut rig = Rig::new();
    let id = rig.open(PHONE);

    assert_eq!(
        rig.resize(PHONE, &id, r#"{"columns":120,"rows":40}"#)
            .status,
        204
    );
    let largest = format!(r#"{{"columns":{MAX_TERMINAL_COLUMNS},"rows":{MAX_TERMINAL_ROWS}}}"#);
    assert_eq!(rig.resize(PHONE, &id, &largest).status, 204);
    assert_eq!(
        rig.resize(PHONE, &id, r#"{"columns":1,"rows":1}"#).status,
        204
    );
    assert_eq!(
        rig.log.borrow().resized,
        vec![
            (id.clone(), 120, 40),
            (id.clone(), MAX_TERMINAL_COLUMNS, MAX_TERMINAL_ROWS),
            (id.clone(), 1, 1),
        ]
    );

    let too_wide = format!(r#"{{"columns":{},"rows":24}}"#, MAX_TERMINAL_COLUMNS + 1);
    let too_tall = format!(r#"{{"columns":80,"rows":{}}}"#, MAX_TERMINAL_ROWS + 1);
    let bad = [
        r#"{"columns":0,"rows":24}"#,
        r#"{"columns":80,"rows":-3}"#,
        r#"{"columns":80.5,"rows":24}"#,
        r#"{"columns":"80","rows":24}"#,
        r#"{"columns":80}"#,
        r#"{"wiersze":24,"kolumny":80}"#,
        "nie json",
        too_wide.as_str(),
        too_tall.as_str(),
    ];
    for body in bad {
        let refused = rig.resize(PHONE, &id, body);
        assert_eq!(refused.status, 400, "{body}");
        assert_eq!(error_code(&refused), "bad_size", "{body}");
    }
    assert_eq!(
        rig.log.borrow().resized.len(),
        3,
        "a refused size reached the PTY"
    );
}

#[test]
fn output_long_poll_waits_for_data_or_its_deadline_on_the_clock() {
    let mut rig = Rig::new();
    let id = rig.open(PHONE);

    // Nothing yet: the reader waits.
    let waiting = rig.output(PHONE, &id, 0, 5);
    assert!(rig.answer_to(waiting).is_none());
    assert_eq!(rig.terminals.next_wakeup(), Some(5_000));

    // Data wakes it at once.
    rig.terminals
        .on_pty_data(&id, "Witaj, Łucjo!\r\n".as_bytes());
    let (from, data, next, exited, code) = chunk(&rig.answer_to(waiting).expect("woken"));
    let greeting_len = "Witaj, Łucjo!\r\n".len() as i64;
    assert_eq!((from, next, exited, code), (0, greeting_len, false, None));
    assert_eq!(data, "Witaj, Łucjo!\r\n".as_bytes());
    assert_eq!(rig.terminals.next_wakeup(), None);

    // No new data: the deadline answers empty, not a millisecond earlier.
    let waiting = rig.output(PHONE, &id, next, 5);
    rig.clock.advance(4_999);
    rig.terminals.poll();
    assert!(
        rig.answer_to(waiting).is_none(),
        "answered before its deadline"
    );
    rig.clock.advance(1);
    rig.terminals.poll();
    let (from, data, next2, exited, _) = chunk(&rig.answer_to(waiting).expect("timed out"));
    assert_eq!((from, next2, exited), (next, next, false));
    assert!(data.is_empty());

    // wait=0 answers at once; a wait above the host's maximum is clamped to it.
    let at_once = rig.output(PHONE, &id, next, 0);
    assert!(rig.answer_to(at_once).is_some());
    rig.terminals.set_max_wait_seconds(2);
    let clamped = rig.output(PHONE, &id, next, 3600);
    let now = rig.clock.monotonic_ms();
    assert_eq!(rig.terminals.next_wakeup(), Some(now + 2_000));
    rig.clock.advance(2_000);
    rig.terminals.poll();
    assert!(rig.answer_to(clamped).is_some());

    // Data already there answers at once, even with a wait.
    rig.terminals.on_pty_data(&id, b"$ ");
    let ready = rig.output(PHONE, &id, next, 25);
    let (_, data, _, _, _) = chunk(&rig.answer_to(ready).expect("at once"));
    assert_eq!(data, b"$ ");

    // A second reader takes over: the first is answered at once (empty), the second waits.
    let first = rig.output(PHONE, &id, next + 2, 10);
    let second = rig.output(PHONE, &id, next + 2, 10);
    let replies = rig.terminals.take_replies();
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].0, first);
    rig.terminals.on_pty_data(&id, b"x");
    assert!(rig.answer_to(second).is_some());

    // A negative or unreadable `from` reads from the start of what is kept.
    let reply = rig.send(PHONE, &[&id, "output"], "from=-50&wait=nie", b"");
    let (from, data, _, _, _) = chunk(&rig.answer_to(reply).expect("at once"));
    assert_eq!(from, 0);
    assert!(data.starts_with("Witaj, Łucjo!".as_bytes()));
}

#[test]
fn output_is_cut_to_the_answer_limit_and_to_the_backlog_even_mid_character() {
    let mut rig = Rig::new();
    let id = rig.open(PHONE);

    // More than one answer holds, made of two-byte letters: the cut falls inside one when the
    // limit is odd, and the bytes still join up exactly.
    let letter = "ż".as_bytes();
    let total = MAX_TERMINAL_ANSWER_BYTES + 3;
    let mut sent = Vec::with_capacity(total);
    while sent.len() < total {
        sent.push(letter[sent.len() % 2]);
    }
    // Delivered in pieces split inside a character, as a PTY reads them.
    let mut at = 0;
    for piece in [1, 4095, 7, 100_000, total] {
        let end = (at + piece).min(total);
        rig.terminals.on_pty_data(&id, &sent[at..end]);
        at = end;
        if at == total {
            break;
        }
    }
    assert_eq!(at, total);

    let first = rig.output(PHONE, &id, 0, 0);
    let (from, data, next, exited, _) = chunk(&rig.answer_to(first).expect("at once"));
    assert_eq!(from, 0);
    assert_eq!(data.len(), MAX_TERMINAL_ANSWER_BYTES);
    assert_eq!(next, MAX_TERMINAL_ANSWER_BYTES as i64);
    assert!(!exited);
    let rest = rig.output(PHONE, &id, next, 0);
    let (from2, data2, next2, _, _) = chunk(&rig.answer_to(rest).expect("at once"));
    assert_eq!(from2, next);
    assert_eq!(next2, total as i64);
    let mut joined = data;
    joined.extend_from_slice(&data2);
    assert_eq!(joined, sent);

    // Past the backlog, the oldest bytes are gone: a reader behind them is moved up to the
    // oldest byte kept (and can see from `from` that it skipped some).
    let mut rig = Rig::new();
    let id = rig.open(PHONE);
    let extra = 1000;
    let block = vec![b'#'; 64 * 1024];
    let mut fed = 0;
    while fed < TERMINAL_BACKLOG_BYTES + extra {
        let n = block.len().min(TERMINAL_BACKLOG_BYTES + extra - fed);
        rig.terminals.on_pty_data(&id, &block[..n]);
        fed += n;
    }
    let behind = rig.output(PHONE, &id, 10, 0);
    let (from, data, next, _, _) = chunk(&rig.answer_to(behind).expect("at once"));
    assert_eq!(from, extra as i64);
    assert_eq!(data.len(), MAX_TERMINAL_ANSWER_BYTES);
    assert_eq!(next, (extra + MAX_TERMINAL_ANSWER_BYTES) as i64);
    // A reader ahead of the output waits for it.
    let ahead = rig.output(PHONE, &id, (fed + 50) as i64, 3);
    assert!(rig.answer_to(ahead).is_none());
}

#[test]
fn the_end_of_the_program_is_told_once_all_output_was_read() {
    let mut rig = Rig::new();
    let id = rig.open(PHONE);

    let waiting = rig.output(PHONE, &id, 0, 20);
    rig.terminals.on_pty_finished(&id, 3);
    let (_, data, next, exited, code) = chunk(&rig.answer_to(waiting).expect("woken"));
    assert!(data.is_empty());
    assert_eq!(next, 0);
    assert!(exited);
    assert_eq!(code, Some(3));

    // An ended terminal with more output than one answer: `exited` only on the last part.
    let id = rig.open(PHONE);
    rig.terminals
        .on_pty_data(&id, &vec![b'.'; MAX_TERMINAL_ANSWER_BYTES + 10]);
    rig.terminals.on_pty_finished(&id, -1);
    let part = rig.output(PHONE, &id, 0, 20);
    let (_, _, next, exited, code) = chunk(&rig.answer_to(part).expect("at once"));
    assert!(!exited, "told it ended with output still unread");
    assert_eq!(code, None);
    let last = rig.output(PHONE, &id, next, 20);
    let (_, data, _, exited, code) = chunk(&rig.answer_to(last).expect("at once"));
    assert_eq!(data.len(), 10);
    assert!(exited);
    assert_eq!(code, Some(-1));

    // Data or an end reported for a terminal that is gone changes nothing.
    rig.terminals.on_pty_data("t_999", b"duch");
    rig.terminals.on_pty_finished("t_999", 1);
    assert!(rig.terminals.take_replies().is_empty());
}

#[test]
fn only_the_device_that_opened_a_terminal_reaches_it() {
    let mut rig = Rig::new();
    let id = rig.open(PHONE);
    rig.terminals.on_pty_data(&id, b"sekret");

    let foreign: [&[&str]; 4] = [&[&id], &[&id, "output"], &[&id, "input"], &[&id, "resize"]];
    for parts in foreign {
        let refused = rig.call(LAPTOP, parts, "from=0", br#"{"columns":80,"rows":24}"#);
        assert_eq!(refused.status, 404, "{parts:?}");
        assert_eq!(error_code(&refused), "no_terminal");
    }
    assert_eq!(rig.terminals.count(), 1, "another device closed it");
    assert!(rig.log.borrow().resized.is_empty());

    // Unknown ids and a request naming no terminal.
    assert_eq!(rig.call(PHONE, &["t_404"], "", b"").status, 404);
    assert_eq!(rig.call(PHONE, &[], "", b"").status, 404);
}

#[test]
fn hangup_unpairing_and_closed_readers_free_terminals_and_their_waiters() {
    let mut rig = Rig::new();
    let mine = rig.open(PHONE);
    let theirs = rig.open(LAPTOP);

    // DELETE answers a reader still waiting with 404 and closes the PTY.
    let waiting = rig.output(PHONE, &mine, 0, 25);
    let delete = rig.send(PHONE, &[&mine], "", b"");
    let replies = rig.terminals.take_replies();
    let by_reply = |r: Reply| replies.iter().find(|(x, _)| *x == r).map(|(_, resp)| resp);
    assert_eq!(by_reply(waiting).expect("the reader hears").status, 404);
    assert_eq!(by_reply(delete).expect("deleted").status, 204);
    assert_eq!(rig.log.borrow().closed, vec![mine.clone()]);
    assert_eq!(
        rig.terminals.next_wakeup(),
        None,
        "a waiter outlived its terminal"
    );
    assert_eq!(rig.call(PHONE, &[&mine], "", b"").status, 404);

    // Unpairing a device ends its terminals only.
    let waiting = rig.output(LAPTOP, &theirs, 0, 25);
    let kept = rig.open(PHONE);
    rig.terminals.keep_devices(&[PHONE.to_owned()]);
    assert_eq!(rig.answer_to(waiting).expect("told").status, 404);
    assert_eq!(rig.terminals.count(), 1);
    assert!(rig.log.borrow().closed.contains(&theirs));
    assert!(!rig.log.borrow().closed.contains(&kept));

    // A reader whose connection closed is dropped: data later reaches no one.
    let gone = rig.output(PHONE, &kept, 0, 25);
    rig.terminals.prune_closed(|r| r != gone);
    assert_eq!(rig.terminals.next_wakeup(), None);
    rig.terminals.on_pty_data(&kept, b"za pozno");
    assert!(rig.terminals.take_replies().is_empty());

    // Dropping the manager closes every PTY still open.
    drop(rig.terminals);
    assert!(rig.log.borrow().closed.contains(&kept));
}

#[test]
fn idle_terminals_are_evicted_unless_someone_reads_them() {
    let mut rig = Rig::new();
    let idle_ms: u64 = 60 * 60 * 1000;
    let quiet = rig.open(PHONE);
    let watched = rig.open(PHONE);
    let ended = rig.open(LAPTOP);

    rig.terminals.evict_idle(0);
    assert_eq!(rig.terminals.count(), 3, "0 turns eviction off");

    // Output keeps a terminal alive only while someone waits for it.
    rig.clock.advance(10 * 60 * 1000);
    let reader = rig.output(PHONE, &watched, 0, 25);
    rig.terminals.on_pty_finished(&ended, 0);
    rig.clock.advance(5 * 60 * 1000);
    rig.terminals.evict_idle(idle_ms);
    assert_eq!(
        rig.terminals.count(),
        3,
        "exactly 5 minutes is not past the limit"
    );
    rig.clock.advance(1);
    rig.terminals.evict_idle(idle_ms);
    assert_eq!(
        rig.terminals.count(),
        2,
        "an ended terminal stays at most 5 minutes"
    );
    assert!(rig.log.borrow().closed.contains(&ended));

    rig.clock.advance(idle_ms as i64);
    rig.terminals.evict_idle(idle_ms);
    assert_eq!(rig.terminals.count(), 1);
    assert!(rig.log.borrow().closed.contains(&quiet));
    assert!(!rig.log.borrow().closed.contains(&watched));

    // Once its reader is gone, it goes too.
    rig.terminals.prune_closed(|r| r != reader);
    rig.terminals.evict_idle(idle_ms);
    assert_eq!(rig.terminals.count(), 0);
}
