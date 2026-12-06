//! `tst_agentlimits.cpp`'s `reader`: at most every five minutes per account, a forced refresh,
//! no request without a sign-in or with an expired one, the token masked in the log while it is
//! on its way and not kept afterwards — over the host's fake HTTP and clock.

mod common;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use brulion_agentlimits::{Account, Credentials, Failure, LimitsReader, Provider};
use brulion_host::testing::{FakeHttp, FixedClock};
use brulion_host::{Clock, HttpError, HttpResponse, HttpResult};
use common::*;

const FILE: &str = "/home/ola/.claude/.credentials.json";

type Answers = Arc<Mutex<VecDeque<HttpResult>>>;
type Files = Arc<Mutex<HashMap<String, Credentials>>>;

fn ok(body: &str) -> HttpResult {
    Ok(HttpResponse {
        status: 200,
        body: body.as_bytes().to_vec(),
        ..HttpResponse::default()
    })
}

fn status(status: u16, body: &str) -> HttpResult {
    Ok(HttpResponse {
        status,
        body: body.as_bytes().to_vec(),
        ..HttpResponse::default()
    })
}

struct Fixture {
    /// Each test its own token: the log's secrets are the process's.
    token: &'static str,
    clock: Arc<FixedClock>,
    http: FakeHttp,
    answers: Answers,
    files: Files,
    reads: Arc<AtomicUsize>,
    reader: LimitsReader,
}

impl Fixture {
    fn new(token: &'static str) -> Self {
        let clock = Arc::new(FixedClock::new(
            jiff::civil::date(2026, 11, 22).at(14, 30, 0, 0),
            checked(),
        ));
        let answers: Answers = Arc::default();
        let queue = Arc::clone(&answers);
        let http = FakeHttp::new(move |_| {
            queue
                .lock()
                .unwrap()
                .pop_front()
                .expect("an answer was queued")
        });
        let files: Files = Arc::default();
        files.lock().unwrap().insert(
            FILE.to_owned(),
            Credentials {
                token: token.to_owned(),
                expires_at_ms: Some(utc(2026, 11, 23, 0, 0)),
                ..Credentials::default()
            },
        );
        let reads = Arc::new(AtomicUsize::new(0));
        let mut reader = LimitsReader::new(clock.clone());
        let (read_files, read_count) = (Arc::clone(&files), Arc::clone(&reads));
        reader.set_credentials_reader(move |_, file| {
            read_count.fetch_add(1, Ordering::SeqCst);
            read_files
                .lock()
                .unwrap()
                .get(file)
                .cloned()
                .unwrap_or(Credentials {
                    failure: Failure::NoCredentials,
                    ..Credentials::default()
                })
        });
        Self {
            token,
            clock,
            http,
            answers,
            files,
            reads,
            reader,
        }
    }

    /// Queues `answer` and lets the host deliver it: the oldest request is answered.
    fn answer(&self, answer: HttpResult) {
        self.answers.lock().unwrap().push_back(answer);
        assert_eq!(self.http.run_pending(), 1);
    }

    fn set_time(&self, ms: i64) {
        self.clock.advance(ms - self.clock.now_utc_ms());
    }
}

#[test]
fn reader() {
    let f = Fixture::new("sk-ant-oat01-tajny-token");
    let token = f.token;
    let account = Account::new(Provider::Claude, FILE);
    assert_eq!(f.reader.limits(&account).checked_at_ms, None);

    assert!(f.reader.refresh(&f.http, &account, false));
    assert_eq!(f.http.sent().len(), 1);
    assert!(f.reader.busy(&account));
    assert_eq!(f.reader.take_changed(), vec![account.key()]);
    // While it is on its way the token is masked in the log.
    assert_eq!(
        brulion_log::redact(&format!("w logu: {token}")),
        "w logu: ***"
    );
    // One at a time, even forced.
    assert!(!f.reader.refresh(&f.http, &account, true));
    assert_eq!(f.http.sent().len(), 1);

    f.answer(ok(CLAUDE_MAX));
    assert!(!f.reader.busy(&account));
    let limits = f.reader.limits(&account);
    assert!(limits.ok());
    assert_eq!(limits.windows.len(), 4);
    assert_eq!(limits.checked_at_ms, Some(checked()));
    assert_eq!(f.reader.take_changed(), vec![account.key()]);
    // The token is not kept: no longer a secret of the log's.
    assert_eq!(
        brulion_log::redact(&format!("w logu: {token}")),
        format!("w logu: {token}")
    );

    // Not again within five minutes …
    f.set_time(checked() + 4 * 60 * 1000);
    assert!(!f.reader.refresh(&f.http, &account, false));
    assert_eq!(f.http.sent().len(), 1);
    assert_eq!(f.reads.load(Ordering::SeqCst), 1);
    // … but forced (a manual refresh), and after them.
    assert!(f.reader.refresh(&f.http, &account, true));
    f.answer(status(401, r#"{"error":"invalid token"}"#));
    assert!(!f.reader.busy(&account));
    assert_eq!(f.reader.limits(&account).failure, Failure::SignedOut);
    assert_eq!(f.reader.limits(&account).status, 401);
    assert!(!f.reader.refresh(&f.http, &account, false));
    f.clock.advance(5 * 60 * 1000);
    assert!(f.reader.refresh(&f.http, &account, false));
    f.answer(Err(HttpError::Network("Host not found".to_owned())));
    assert!(!f.reader.busy(&account));
    assert_eq!(f.reader.limits(&account).failure, Failure::Offline);
    let sent = f.http.sent().len();
    assert_eq!(sent, 3);

    // An expired token: nothing goes out, and the next look tries again at once.
    f.set_time(utc(2026, 11, 23, 1, 0));
    assert!(!f.reader.refresh(&f.http, &account, false));
    assert_eq!(f.http.sent().len(), sent);
    assert_eq!(f.reader.limits(&account).failure, Failure::Expired);
    let before = f.reads.load(Ordering::SeqCst);
    assert!(!f.reader.refresh(&f.http, &account, false));
    assert_eq!(f.reads.load(Ordering::SeqCst), before + 1);

    // Another account (no sign-in file) is its own.
    let other = Account::new(Provider::Codex, "/home/ola/.codex/auth.json");
    assert!(!f.reader.refresh(&f.http, &other, false));
    assert_eq!(f.reader.limits(&other).failure, Failure::NoCredentials);
    assert_eq!(f.reader.limits(&other).provider, Provider::Codex);
    assert_eq!(f.reader.limits(&account).failure, Failure::Expired);
    assert!(!f.reader.refresh(&f.http, &Account::default(), false));
    assert!(
        !f.reader
            .refresh(&f.http, &Account::new(Provider::Claude, ""), true)
    );
    assert_eq!(f.http.sent().len(), sent);

    // Destroyed with a request on its way: its answer goes nowhere.
    f.files.lock().unwrap().insert(
        FILE.to_owned(),
        Credentials {
            token: token.to_owned(),
            ..Credentials::default()
        },
    );
    assert!(f.reader.refresh(&f.http, &account, true));
    let Fixture {
        http,
        answers,
        reader,
        ..
    } = f;
    drop(reader);
    answers.lock().unwrap().push_back(ok(CLAUDE_MAX));
    assert_eq!(http.run_pending(), 1);
    assert_eq!(
        brulion_log::redact(&format!("w logu: {token}")),
        format!("w logu: {token}")
    );
}

#[test]
fn a_failed_reading_keeps_what_the_account_had_until_it_is_replaced() {
    let f = Fixture::new("sk-ant-oat01-drugi-token");
    let account = Account::new(Provider::Claude, FILE);
    assert!(f.reader.refresh(&f.http, &account, false));
    f.answer(ok(CLAUDE_MAX));
    f.set_time(checked() + 10 * 60 * 1000);
    assert!(f.reader.refresh(&f.http, &account, false));
    // (Busy: the earlier windows are still there to show.)
    assert_eq!(f.reader.limits(&account).windows.len(), 4);
    f.answer(status(429, ""));
    let limits = f.reader.limits(&account);
    assert_eq!(limits.failure, Failure::RateLimited);
    assert_eq!(limits.status, 429);
    assert!(limits.windows.is_empty());
}

#[test]
fn accounts_with_one_sign_in_file_share_a_reading_and_others_do_not() {
    let f = Fixture::new("sk-ant-oat01-trzeci-token");
    let a = Account::new(Provider::Claude, FILE);
    let same = Account::new(Provider::Claude, FILE);
    assert_eq!(a.key(), same.key());
    assert_eq!(a.key(), format!("claude:{FILE}"));
    assert!(a.valid());
    assert!(!Account::new(Provider::None, FILE).valid());
    assert!(!Account::new(Provider::Codex, "").valid());
    assert!(f.reader.refresh(&f.http, &a, false));
    assert!(f.reader.busy(&same));
    assert!(!f.reader.refresh(&f.http, &same, false));
    // Another file of the same provider is another account.
    let second = Account::new(Provider::Claude, "/srv/claude-praca/.credentials.json");
    assert!(!f.reader.busy(&second));
    assert!(!f.reader.refresh(&f.http, &second, false)); // (no such sign-in file)
    assert_eq!(f.reader.limits(&second).failure, Failure::NoCredentials);
}
