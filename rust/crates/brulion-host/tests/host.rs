//! The public contract of `brulion-host` as the networked crates see it (docs/RUST.md R7): the
//! value types, the traits as objects, and the doubles in `brulion_host::testing` that their tests
//! lean on.

use brulion_host::testing::{FakeHttp, FakeSpawner, FixedClock};
use brulion_host::{
    Clock, Command, Exit, Header, Http, HttpCallback, HttpError, HttpRequest, HttpResponse,
    HttpResult, Output, ProcessCallback, ProcessId, RequestId, Spawner,
};
use std::collections::{HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

const POLISH: &str = "zażółć gęślą jaźń";

fn response(headers: &[(&str, &str)]) -> HttpResponse {
    HttpResponse {
        status: 200,
        headers: headers.iter().map(|(n, v)| Header::new(*n, *v)).collect(),
        body: Vec::new(),
    }
}

/// A callback that keeps what it gets, with the request's tag, in `log`.
fn http_sink(log: &Rc<Mutex<Vec<(String, HttpResult)>>>, tag: &str) -> HttpCallback {
    let log = Rc::clone(log);
    let tag = tag.to_owned();
    Box::new(move |result| log.lock().unwrap().push((tag, result)))
}

fn process_sink(log: &Arc<Mutex<Vec<(String, Output)>>>, tag: &str) -> ProcessCallback {
    let log = Arc::clone(log);
    let tag = tag.to_owned();
    Box::new(move |output| log.lock().unwrap().push((tag, output)))
}

fn ok(status: u16) -> HttpResult {
    Ok(HttpResponse {
        status,
        ..Default::default()
    })
}

fn exited(code: i32) -> Output {
    Output {
        exit: Exit::Code(code),
        stdout: Vec::new(),
        stderr: Vec::new(),
    }
}

// --- Header, HttpRequest, HttpResponse -------------------------------------------------------

#[test]
fn header_new_keeps_name_and_value_as_given() {
    let header = Header::new("X-Notatka", POLISH);
    assert_eq!(header.name, "X-Notatka");
    assert_eq!(header.value, POLISH);
    assert_eq!(
        header,
        Header::new(String::from("X-Notatka"), POLISH.to_owned())
    );
    assert_ne!(
        header,
        Header::new("x-notatka", POLISH),
        "names are kept as given"
    );
    assert_eq!(Header::new("", ""), Header::new("", ""));
}

#[test]
fn request_new_has_empty_defaults() {
    let request = HttpRequest::new("PROPFIND", "https://dav.example.org/Notatki/Żółw/");
    assert_eq!(request.method, "PROPFIND");
    assert_eq!(request.url, "https://dav.example.org/Notatki/Żółw/");
    assert!(request.headers.is_empty());
    assert!(request.body.is_empty());
    assert_eq!(request.timeout_ms, 0, "0 means the host's default");
    assert_eq!(request.clone(), request);
    assert_ne!(request, HttpRequest::new("propfind", &request.url));
}

#[test]
fn response_default_is_an_empty_status_zero() {
    let response = HttpResponse::default();
    assert_eq!(response.status, 0);
    assert!(response.headers.is_empty());
    assert!(response.body.is_empty());
    assert_eq!(response.header("Content-Type"), None);
}

#[test]
fn response_header_ignores_ascii_case() {
    let response = response(&[("Content-Type", "text/plain; charset=utf-8")]);
    for name in [
        "Content-Type",
        "content-type",
        "CONTENT-TYPE",
        "cOnTeNt-TyPe",
    ] {
        assert_eq!(
            response.header(name),
            Some("text/plain; charset=utf-8"),
            "{name}"
        );
    }
    let shouted = self::response(&[("ETAG", "\"1\"")]);
    assert_eq!(shouted.header("etag"), Some("\"1\""));
}

#[test]
fn response_header_returns_the_first_of_duplicates() {
    let response = response(&[
        ("Set-Cookie", "a=1"),
        ("X-Other", "x"),
        ("set-cookie", "b=2"),
        ("SET-COOKIE", "c=3"),
    ]);
    assert_eq!(response.header("set-cookie"), Some("a=1"));
    assert_eq!(response.header("SET-COOKIE"), Some("a=1"));
    // An empty first value still wins over a later non-empty one.
    let empty_first = self::response(&[("Location", ""), ("location", "/b")]);
    assert_eq!(empty_first.header("Location"), Some(""));
}

#[test]
fn response_header_is_none_when_missing_or_only_similar() {
    let response = response(&[("Content-Type", "text/plain"), ("DAV", "1, 2")]);
    assert_eq!(response.header("Content-Length"), None);
    assert_eq!(response.header("Content"), None, "no prefix match");
    assert_eq!(response.header("Content-Type-X"), None);
    assert_eq!(
        response.header(" Content-Type"),
        None,
        "names are not trimmed"
    );
    assert_eq!(response.header(""), None);
    assert_eq!(response.header("dav"), Some("1, 2"));
}

#[test]
fn response_header_folds_only_ascii_and_keeps_polish_values() {
    let response = response(&[("X-Żółw", POLISH), ("x-tytuł", "Ąę")]);
    assert_eq!(response.header("X-Żółw"), Some(POLISH));
    assert_eq!(
        response.header("x-Żółw"),
        Some(POLISH),
        "the ASCII part folds"
    );
    assert_eq!(
        response.header("X-żółw"),
        None,
        "non-ASCII letters do not fold"
    );
    assert_eq!(response.header("X-TYTUŁ"), None);
    assert_eq!(response.header("X-TYTuł"), Some("Ąę"));
}

#[test]
fn http_error_variants_and_a_404_are_distinct() {
    assert_ne!(HttpError::Timeout, HttpError::Cancelled);
    assert_ne!(
        HttpError::Network("a".into()),
        HttpError::Network("b".into())
    );
    assert_eq!(
        HttpError::Network(POLISH.into()),
        HttpError::Network(POLISH.into())
    );
    let not_found: HttpResult = ok(404);
    assert!(not_found.is_ok(), "a 404 is a response, not an error");
}

#[test]
fn ids_are_plain_hashable_values() {
    let requests: HashSet<RequestId> = [RequestId(1), RequestId(2), RequestId(1)].into();
    assert_eq!(requests.len(), 2);
    let processes: HashSet<ProcessId> = [ProcessId(0), ProcessId(u64::MAX)].into();
    assert!(processes.contains(&ProcessId(u64::MAX)));
    let copy = RequestId(7);
    let again = copy;
    assert_eq!(copy, again);
}

// --- Command, Exit, Output -------------------------------------------------------------------

#[test]
fn command_new_has_empty_defaults() {
    let command = Command::new("git");
    assert_eq!(command.program, "git");
    assert!(command.args.is_empty());
    assert_eq!(
        command.working_dir, "",
        "\"\" means the host's current folder"
    );
    assert!(command.env.is_empty());
    assert!(command.stdin.is_empty());
}

#[test]
fn command_arg_appends_in_call_order_and_keeps_empty_and_polish_args() {
    let command = Command::new("git")
        .arg("commit")
        .arg("")
        .arg("-m")
        .arg(POLISH)
        .arg(String::from("--"))
        .arg("Notatki/Żółw ąćęłńóśźż.md");
    assert_eq!(
        command.args,
        [
            "commit",
            "",
            "-m",
            POLISH,
            "--",
            "Notatki/Żółw ąćęłńóśźż.md"
        ]
    );
    // The same args in another order make another command.
    assert_ne!(
        Command::new("a").arg("1").arg("2"),
        Command::new("a").arg("2").arg("1")
    );
    assert_eq!(Command::new("a").arg("x"), Command::new("a").arg("x"));
}

#[test]
fn command_fields_carry_folder_env_and_stdin_unchanged() {
    let mut command = Command::new("rg").arg("ż");
    command.working_dir = "Notatki/Żółw ąćęłńóśźż".into();
    command.env = vec![
        ("LANG".into(), Some("pl_PL.UTF-8".into())),
        ("GIT_DIR".into(), None),
        ("EMPTY".into(), Some(String::new())),
        ("LANG".into(), Some("C".into())),
    ];
    command.stdin = POLISH.as_bytes().to_vec();
    let copy = command.clone();
    assert_eq!(copy, command);
    assert_eq!(copy.working_dir, "Notatki/Żółw ąćęłńóśźż");
    assert_eq!(copy.env[1], ("GIT_DIR".to_owned(), None), "None removes");
    assert_eq!(
        copy.env[2].1.as_deref(),
        Some(""),
        "set to empty, not removed"
    );
    assert_eq!(copy.env[3].1.as_deref(), Some("C"), "order is kept");
    assert_eq!(copy.stdin, POLISH.as_bytes());
}

#[test]
fn exit_and_output_compare_by_value() {
    assert_ne!(Exit::Code(0), Exit::Code(1));
    assert_ne!(Exit::Code(0), Exit::Crashed);
    assert_ne!(Exit::Crashed, Exit::FailedToStart(String::new()));
    assert_eq!(exited(3), exited(3));
    assert_ne!(
        exited(0),
        Output {
            stdout: b"x".to_vec(),
            ..exited(0)
        }
    );
}

// --- FakeHttp --------------------------------------------------------------------------------

#[test]
fn fake_http_ids_start_at_one_and_count_up() {
    let http = FakeHttp::new(|_| ok(200));
    let ids: Vec<RequestId> = (0..4)
        .map(|_| http.send(HttpRequest::new("GET", "https://a"), Box::new(|_| {})))
        .collect();
    assert_eq!(
        ids,
        [RequestId(1), RequestId(2), RequestId(3), RequestId(4)]
    );
}

#[test]
fn fake_http_answers_nothing_before_run_pending_then_in_send_order() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let http = FakeHttp::new({
        let seen = Arc::clone(&seen);
        move |request| {
            seen.lock().unwrap().push(request.url.clone());
            ok(200)
        }
    });
    let log = Rc::new(Mutex::new(Vec::new()));
    assert_eq!(http.run_pending(), 0, "nothing sent: nothing answered");
    for tag in ["a", "b", "c"] {
        http.send(
            HttpRequest::new("GET", format!("https://x/{tag}")),
            http_sink(&log, tag),
        );
    }
    assert!(log.lock().unwrap().is_empty(), "never before run_pending");
    assert!(seen.lock().unwrap().is_empty(), "the responder waits too");
    assert_eq!(http.run_pending(), 3);
    let tags: Vec<String> = log.lock().unwrap().iter().map(|(t, _)| t.clone()).collect();
    assert_eq!(tags, ["a", "b", "c"]);
    assert_eq!(
        *seen.lock().unwrap(),
        ["https://x/a", "https://x/b", "https://x/c"]
    );
    assert_eq!(http.run_pending(), 0, "each request is answered once");
    assert_eq!(log.lock().unwrap().len(), 3);
}

#[test]
fn fake_http_records_every_request_exactly() {
    let http = FakeHttp::new(|_| ok(207));
    let mut put = HttpRequest::new("PUT", "https://dav.example.org/Notatki/Żółw%20ą.md");
    put.headers = vec![
        Header::new("Content-Type", "text/markdown; charset=utf-8"),
        Header::new("If-Match", "\"1\""),
        Header::new("if-match", "\"2\""),
        Header::new("X-Tytuł", POLISH),
    ];
    put.body = [POLISH.as_bytes(), b"\r\n\0\xff"].concat();
    put.timeout_ms = u32::MAX;
    http.send(put.clone(), Box::new(|_| {}));
    http.send(HttpRequest::new("DELETE", ""), Box::new(|_| {}));
    let sent = http.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(
        sent[0], put,
        "method, url, headers (order and duplicates), body, timeout"
    );
    assert_eq!(sent[1], HttpRequest::new("DELETE", ""));
    // Recorded when sent, still there after answering.
    http.run_pending();
    assert_eq!(http.sent(), sent);
}

#[test]
fn fake_http_passes_the_responders_errors_through() {
    let http = FakeHttp::new(|request| match request.method.as_str() {
        "GET" => Err(HttpError::Network(format!("brak sieci: {}", request.url))),
        "HEAD" => Err(HttpError::Timeout),
        _ => ok(500),
    });
    let log = Rc::new(Mutex::new(Vec::new()));
    http.send(HttpRequest::new("GET", "https://ż"), http_sink(&log, "get"));
    http.send(
        HttpRequest::new("HEAD", "https://ż"),
        http_sink(&log, "head"),
    );
    http.send(
        HttpRequest::new("POST", "https://ż"),
        http_sink(&log, "post"),
    );
    http.run_pending();
    let log = log.lock().unwrap();
    assert_eq!(
        log[0].1,
        Err(HttpError::Network("brak sieci: https://ż".into()))
    );
    assert_eq!(log[1].1, Err(HttpError::Timeout));
    assert_eq!(log[2].1, ok(500));
}

#[test]
fn fake_http_scripted_replies_come_in_order_and_run_out_as_the_responder_says() {
    // The pattern downstream tests use: a queue of replies in the responder.
    let script = Mutex::new(VecDeque::from([ok(201), ok(204)]));
    let http = FakeHttp::new(move |_| {
        script
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Err(HttpError::Network("no reply scripted".into())))
    });
    let log = Rc::new(Mutex::new(Vec::new()));
    for tag in ["1", "2", "3"] {
        http.send(HttpRequest::new("PUT", "https://a"), http_sink(&log, tag));
    }
    assert_eq!(http.run_pending(), 3);
    let results: Vec<HttpResult> = log.lock().unwrap().iter().map(|(_, r)| r.clone()).collect();
    assert_eq!(
        results,
        [
            ok(201),
            ok(204),
            Err(HttpError::Network("no reply scripted".into()))
        ]
    );
}

#[test]
fn fake_http_answers_requests_sent_from_callbacks_in_the_same_run() {
    let http = Rc::new(FakeHttp::new(|request| {
        ok(if request.url.ends_with("/2") {
            202
        } else {
            200
        })
    }));
    let log = Rc::new(Mutex::new(Vec::new()));
    let follow_up = {
        let http = Rc::clone(&http);
        let log = Rc::clone(&log);
        Box::new(move |result: HttpResult| {
            log.lock().unwrap().push(("1".to_owned(), result));
            http.send(HttpRequest::new("GET", "https://a/2"), http_sink(&log, "2"));
        })
    };
    http.send(HttpRequest::new("GET", "https://a/1"), follow_up);
    assert_eq!(http.run_pending(), 2, "the follow-up is answered too");
    let log = log.lock().unwrap();
    assert_eq!(log[0], ("1".to_owned(), ok(200)));
    assert_eq!(log[1], ("2".to_owned(), ok(202)));
    assert_eq!(http.sent().len(), 2);
}

#[test]
fn fake_http_cancel_answers_cancelled_at_once_and_only_once() {
    let http = FakeHttp::new(|_| ok(200));
    let log = Rc::new(Mutex::new(Vec::new()));
    let a = http.send(HttpRequest::new("GET", "https://a"), http_sink(&log, "a"));
    let b = http.send(HttpRequest::new("GET", "https://b"), http_sink(&log, "b"));
    http.cancel(b);
    assert_eq!(
        *log.lock().unwrap(),
        [("b".to_owned(), Err(HttpError::Cancelled))],
        "the callback runs from cancel itself"
    );
    http.cancel(b); // already cancelled: nothing
    http.cancel(RequestId(0)); // never sent: nothing
    http.cancel(RequestId(u64::MAX));
    assert_eq!(log.lock().unwrap().len(), 1);
    assert_eq!(http.run_pending(), 1, "only the request still on its way");
    http.cancel(a); // finished: left alone
    let log = log.lock().unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log[1], ("a".to_owned(), ok(200)));
    assert_eq!(http.sent().len(), 2, "a cancelled request was still sent");
}

#[test]
fn fake_http_a_callback_can_cancel_a_later_request() {
    let http = Rc::new(FakeHttp::new(|_| ok(200)));
    let log = Rc::new(Mutex::new(Vec::new()));
    let later = Rc::new(Mutex::new(None::<RequestId>));
    let first = {
        let http = Rc::clone(&http);
        let log = Rc::clone(&log);
        let later = Rc::clone(&later);
        Box::new(move |result: HttpResult| {
            log.lock().unwrap().push(("first".to_owned(), result));
            http.cancel(later.lock().unwrap().expect("sent before running"));
        })
    };
    http.send(HttpRequest::new("GET", "https://a"), first);
    *later.lock().unwrap() = Some(http.send(
        HttpRequest::new("GET", "https://b"),
        http_sink(&log, "second"),
    ));
    assert_eq!(
        http.run_pending(),
        1,
        "the second never reached the responder"
    );
    assert_eq!(
        *log.lock().unwrap(),
        [
            ("first".to_owned(), ok(200)),
            ("second".to_owned(), Err(HttpError::Cancelled))
        ]
    );
}

#[test]
fn fake_http_keeps_working_after_its_responder_panics() {
    let http = FakeHttp::new(|request| {
        assert!(!request.url.contains("panika"), "the responder refuses");
        ok(200)
    });
    let log = Rc::new(Mutex::new(Vec::new()));
    http.send(
        HttpRequest::new("GET", "https://panika"),
        http_sink(&log, "bad"),
    );
    http.send(
        HttpRequest::new("GET", "https://dobrze"),
        http_sink(&log, "good"),
    );
    let panicked = catch_unwind(AssertUnwindSafe(|| http.run_pending()));
    assert!(panicked.is_err());
    assert!(
        log.lock().unwrap().is_empty(),
        "the panicking request's callback is dropped"
    );
    assert_eq!(http.run_pending(), 1, "the poisoned locks are taken over");
    assert_eq!(*log.lock().unwrap(), [("good".to_owned(), ok(200))]);
    assert_eq!(http.sent().len(), 2);
}

#[test]
fn fake_http_works_through_dyn_http() {
    let fake = FakeHttp::new(|request| ok(if request.method == "GET" { 200 } else { 405 }));
    let http: &dyn Http = &fake;
    let log = Rc::new(Mutex::new(Vec::new()));
    let id = http.send(HttpRequest::new("POST", "https://a"), http_sink(&log, "p"));
    assert_eq!(id, RequestId(1));
    fake.run_pending();
    assert_eq!(*log.lock().unwrap(), [("p".to_owned(), ok(405))]);
    assert!(format!("{fake:?}").starts_with("FakeHttp"));
}

// --- FakeSpawner -----------------------------------------------------------------------------

#[test]
fn fake_spawner_ids_start_at_one_and_processes_end_in_spawn_order() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let spawner = FakeSpawner::new({
        let seen = Arc::clone(&seen);
        move |command| {
            seen.lock().unwrap().push(command.clone());
            exited(command.args.len() as i32)
        }
    });
    let log = Arc::new(Mutex::new(Vec::new()));
    assert_eq!(spawner.run_pending(), 0);
    let ids: Vec<ProcessId> = ["a", "b", "c"]
        .iter()
        .enumerate()
        .map(|(i, tag)| {
            let mut command = Command::new(*tag);
            for _ in 0..i {
                command = command.arg("x");
            }
            spawner.spawn(command, process_sink(&log, tag))
        })
        .collect();
    assert_eq!(ids, [ProcessId(1), ProcessId(2), ProcessId(3)]);
    assert!(log.lock().unwrap().is_empty(), "never before run_pending");
    assert!(seen.lock().unwrap().is_empty());
    assert_eq!(spawner.run_pending(), 3);
    assert_eq!(
        *log.lock().unwrap(),
        [
            ("a".to_owned(), exited(0)),
            ("b".to_owned(), exited(1)),
            ("c".to_owned(), exited(2))
        ]
    );
    assert_eq!(spawner.run_pending(), 0);
}

#[test]
fn fake_spawner_hands_the_runner_the_command_exactly() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let spawner = FakeSpawner::new({
        let seen = Arc::clone(&seen);
        move |command| {
            seen.lock().unwrap().push(command.clone());
            Output {
                exit: Exit::Code(0),
                stdout: command.stdin.clone(),
                stderr: command.working_dir.clone().into_bytes(),
            }
        }
    });
    let mut command = Command::new("/usr/bin/git")
        .arg("-C")
        .arg("Notatki/Żółw ąćęłńóśźż")
        .arg("")
        .arg(POLISH);
    command.working_dir = "Notatki/Żółw ąćęłńóśźż".into();
    command.env = vec![
        ("GIT_AUTHOR_NAME".into(), Some("Łucja Źdźbło".into())),
        ("GIT_DIR".into(), None),
        ("GIT_AUTHOR_NAME".into(), Some(String::new())),
    ];
    command.stdin = POLISH.as_bytes().to_vec();
    let log = Arc::new(Mutex::new(Vec::new()));
    spawner.spawn(command.clone(), process_sink(&log, "git"));
    spawner.run_pending();
    assert_eq!(*seen.lock().unwrap(), [command]);
    let log = log.lock().unwrap();
    assert_eq!(log[0].1.stdout, POLISH.as_bytes());
    assert_eq!(log[0].1.stderr, "Notatki/Żółw ąćęłńóśźż".as_bytes());
}

#[test]
fn fake_spawner_passes_any_exit_through() {
    let spawner = FakeSpawner::new(|command| Output {
        exit: match command.program.as_str() {
            "brak" => Exit::FailedToStart("nie ma takiego programu: brak".into()),
            "pada" => Exit::Crashed,
            _ => Exit::Code(-1),
        },
        stdout: Vec::new(),
        stderr: POLISH.as_bytes().to_vec(),
    });
    let log = Arc::new(Mutex::new(Vec::new()));
    for program in ["brak", "pada", "zły"] {
        spawner.spawn(Command::new(program), process_sink(&log, program));
    }
    spawner.run_pending();
    let exits: Vec<Exit> = log
        .lock()
        .unwrap()
        .iter()
        .map(|(_, o)| o.exit.clone())
        .collect();
    assert_eq!(
        exits,
        [
            Exit::FailedToStart("nie ma takiego programu: brak".into()),
            Exit::Crashed,
            Exit::Code(-1)
        ]
    );
}

#[test]
fn fake_spawner_kill_crashes_at_once_with_no_output_and_only_once() {
    let ran = Arc::new(Mutex::new(Vec::new()));
    let spawner = FakeSpawner::new({
        let ran = Arc::clone(&ran);
        move |command| {
            ran.lock().unwrap().push(command.program.clone());
            Output {
                exit: Exit::Code(0),
                stdout: b"out".to_vec(),
                stderr: b"err".to_vec(),
            }
        }
    });
    let log = Arc::new(Mutex::new(Vec::new()));
    let a = spawner.spawn(Command::new("a"), process_sink(&log, "a"));
    let b = spawner.spawn(Command::new("b"), process_sink(&log, "b"));
    spawner.kill(b);
    assert_eq!(
        *log.lock().unwrap(),
        [(
            "b".to_owned(),
            Output {
                exit: Exit::Crashed,
                stdout: Vec::new(),
                stderr: Vec::new()
            }
        )],
        "the callback runs from kill itself"
    );
    spawner.kill(b);
    spawner.kill(ProcessId(0));
    spawner.kill(ProcessId(u64::MAX));
    assert_eq!(spawner.run_pending(), 1);
    spawner.kill(a); // ended: left alone
    assert_eq!(log.lock().unwrap().len(), 2);
    assert_eq!(log.lock().unwrap()[1].1.exit, Exit::Code(0));
    assert_eq!(
        *ran.lock().unwrap(),
        ["a"],
        "a killed process never reaches the runner"
    );
}

#[test]
fn fake_spawner_ends_processes_spawned_from_callbacks_in_the_same_run() {
    let spawner = Arc::new(FakeSpawner::new(
        |command| exited(command.args.len() as i32),
    ));
    let log = Arc::new(Mutex::new(Vec::new()));
    let chain = {
        let spawner = Arc::clone(&spawner);
        let log = Arc::clone(&log);
        Box::new(move |output: Output| {
            log.lock().unwrap().push(("1".to_owned(), output));
            spawner.spawn(Command::new("git").arg("push"), process_sink(&log, "2"));
        })
    };
    spawner.spawn(Command::new("git"), chain);
    assert_eq!(spawner.run_pending(), 2);
    assert_eq!(
        *log.lock().unwrap(),
        [("1".to_owned(), exited(0)), ("2".to_owned(), exited(1))]
    );
}

#[test]
fn fake_spawner_is_shared_across_threads_with_unique_ids() {
    let spawner = Arc::new(FakeSpawner::new(|_| exited(0)));
    let log = Arc::new(Mutex::new(Vec::new()));
    let threads: Vec<_> = (0..8)
        .map(|t| {
            let spawner = Arc::clone(&spawner);
            let log = Arc::clone(&log);
            std::thread::spawn(move || {
                (0..25)
                    .map(|i| {
                        spawner.spawn(
                            Command::new("echo").arg(format!("{t}-{i}")),
                            process_sink(&log, "t"),
                        )
                    })
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    let ids: HashSet<ProcessId> = threads
        .into_iter()
        .flat_map(|t| t.join().unwrap())
        .collect();
    assert_eq!(ids.len(), 200, "no id handed out twice");
    assert_eq!(ids.iter().map(|id| id.0).max(), Some(200));
    assert_eq!(spawner.run_pending(), 200);
    assert_eq!(log.lock().unwrap().len(), 200);
}

#[test]
fn fake_spawner_works_through_dyn_spawner() {
    let fake = FakeSpawner::new(|_| exited(7));
    let spawner: &dyn Spawner = &fake;
    let log = Arc::new(Mutex::new(Vec::new()));
    spawner.spawn(Command::new("x"), process_sink(&log, "x"));
    fake.run_pending();
    assert_eq!(log.lock().unwrap()[0].1, exited(7));
    assert!(format!("{fake:?}").starts_with("FakeSpawner"));
}

// --- FixedClock ------------------------------------------------------------------------------

#[test]
fn fixed_clock_starts_where_told_with_monotonic_at_zero() {
    let start = jiff::civil::date(2026, 12, 16).at(9, 30, 0, 0);
    let clock = FixedClock::new(start, -5_000);
    assert_eq!(clock.now_local(), start);
    assert_eq!(clock.now_utc_ms(), -5_000, "before 1970 is fine");
    assert_eq!(clock.monotonic_ms(), 0);
    clock.advance(0);
    assert_eq!(clock.now_local(), start);
    assert_eq!(clock.now_utc_ms(), -5_000);
    assert_eq!(clock.monotonic_ms(), 0);
    clock.advance(10_000);
    assert_eq!(clock.now_utc_ms(), 5_000, "crosses zero");
}

#[test]
fn fixed_clock_local_time_moves_with_milliseconds_over_a_leap_day() {
    let start = jiff::civil::date(2028, 2, 28).at(23, 59, 59, 500_000_000);
    let clock = FixedClock::new(start, 0);
    clock.advance(1_000);
    assert_eq!(
        clock.now_local(),
        jiff::civil::date(2028, 2, 29).at(0, 0, 0, 500_000_000)
    );
    clock.advance(24 * 3_600_000);
    assert_eq!(
        clock.now_local(),
        jiff::civil::date(2028, 3, 1).at(0, 0, 0, 500_000_000)
    );
    clock.advance(-(24 * 3_600_000) - 1);
    assert_eq!(
        clock.now_local(),
        jiff::civil::date(2028, 2, 29).at(0, 0, 0, 499_000_000)
    );
    assert_eq!(clock.now_utc_ms(), 999);
    assert_eq!(clock.monotonic_ms(), 1_000 + 24 * 3_600_000);
}

#[test]
fn fixed_clock_monotonic_never_goes_back() {
    let clock = FixedClock::new(jiff::civil::date(2026, 1, 1).at(0, 0, 0, 0), 0);
    let mut last = clock.monotonic_ms();
    for ms in [
        5,
        -3,
        0,
        i64::MIN,
        1,
        i64::MAX,
        i64::MAX,
        i64::MAX,
        -1,
        i64::MAX,
        1,
    ] {
        clock.advance(ms);
        let now = clock.monotonic_ms();
        assert!(
            now >= last,
            "advance({ms}) took it from {last} back to {now}"
        );
        last = now;
    }
    assert_eq!(last, u64::MAX, "it stops at the end instead of wrapping");
}

#[test]
fn fixed_clock_utc_stops_at_the_ends_of_i64() {
    let local = jiff::civil::date(2026, 1, 1).at(0, 0, 0, 0);
    let clock = FixedClock::new(local, i64::MAX - 1);
    clock.advance(1);
    assert_eq!(clock.now_utc_ms(), i64::MAX);
    clock.advance(1);
    assert_eq!(clock.now_utc_ms(), i64::MAX, "no wrap to i64::MIN");
    clock.advance(i64::MAX);
    assert_eq!(clock.now_utc_ms(), i64::MAX);

    let clock = FixedClock::new(local, i64::MIN);
    assert_eq!(clock.now_utc_ms(), i64::MIN);
    clock.advance(-1);
    assert_eq!(clock.now_utc_ms(), i64::MIN, "no wrap to i64::MAX");
    clock.advance(i64::MIN);
    assert_eq!(clock.now_utc_ms(), i64::MIN);
    clock.advance(i64::MAX);
    assert_eq!(clock.now_utc_ms(), -1);
}

#[test]
fn fixed_clock_local_time_stops_at_the_ends_of_the_calendar() {
    let start = jiff::civil::date(2026, 6, 1).at(12, 0, 0, 0);
    let clock = FixedClock::new(start, 0);
    clock.advance(i64::MAX);
    assert_eq!(
        clock.now_local(),
        jiff::civil::DateTime::MAX,
        "moved as far forward as a date goes, not left behind"
    );
    let clock = FixedClock::new(start, 0);
    clock.advance(i64::MIN);
    assert_eq!(clock.now_local(), jiff::civil::DateTime::MIN);
}

#[test]
fn fixed_clock_is_shared_across_threads() {
    let clock = Arc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 31).at(23, 0, 0, 0),
        0,
    ));
    let dyn_clock: Arc<dyn Clock> = Arc::clone(&clock) as Arc<dyn Clock>;
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let clock = Arc::clone(&clock);
            std::thread::spawn(move || {
                for _ in 0..1_000 {
                    clock.advance(450);
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(dyn_clock.now_utc_ms(), 8 * 1_000 * 450);
    assert_eq!(dyn_clock.monotonic_ms(), 8 * 1_000 * 450);
    assert_eq!(
        dyn_clock.now_local(),
        jiff::civil::date(2027, 1, 1).at(0, 0, 0, 0),
        "3 600 000 ms is one hour"
    );
}
