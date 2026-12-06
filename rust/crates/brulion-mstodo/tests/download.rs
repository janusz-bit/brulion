//! `tst_mstodo_download.cpp`: the Graph download against the fake Microsoft: lists and tasks with
//! @odata.nextLink paging, steps and links by $expand or (when Graph refuses it) task by task,
//! attachments within the size budget, Retry-After on 429, the ways it fails (expired sign-in, no
//! permission, no network), paging links to other hosts, cancel.

mod common;

use brulion_host::testing::FakeHttp;
use brulion_mstodo::{DownloadEvent, DownloadLimits, TodoDownload};
use brulion_qt::base64;
use brulion_qtjson::{Object, Value, parse};
use common::*;

#[derive(Debug, Default)]
struct Outcome {
    bundle: Value,
    raw: Vec<u8>,
    warnings: Vec<String>,
    failed_code: String,
    failed_message: String,
    events: Vec<DownloadEvent>,
}

fn outcome_of(events: Vec<DownloadEvent>) -> Outcome {
    let mut out = Outcome::default();
    for event in &events {
        match event {
            DownloadEvent::Finished { bundle, warnings } => {
                out.raw.clone_from(bundle);
                out.bundle = parse(bundle).expect("a bundle");
                out.warnings.clone_from(warnings);
            }
            DownloadEvent::Failed { code, message } => {
                out.failed_code.clone_from(code);
                out.failed_message.clone_from(message);
            }
            DownloadEvent::Progress { .. } => {}
        }
    }
    out.events = events;
    out
}

fn new_download() -> TodoDownload {
    let mut d = TodoDownload::new(clock());
    d.set_time_unit_ms(1);
    d
}

fn download_with(
    ms: &FakeMicrosoft,
    http: &FakeHttp,
    token: Option<&str>,
    limits: DownloadLimits,
) -> Outcome {
    let mut d = new_download();
    d.set_limits(limits);
    d.start(token.unwrap_or(&ms.access_token()));
    outcome_of(drive_download(&mut d, http))
}

fn download(ms: &FakeMicrosoft, http: &FakeHttp) -> Outcome {
    download_with(ms, http, None, DownloadLimits::default())
}

fn list_named(bundle: &Value, name: &str) -> Object {
    bundle
        .get("lists")
        .items()
        .iter()
        .find(|l| l.get("displayName").to_qstring() == name)
        .map(Value::to_object)
        .unwrap_or_default()
}

fn task_titled(list: &Object, title: &str) -> Object {
    list.value("tasks")
        .items()
        .iter()
        .find(|t| t.get("title").to_qstring() == title)
        .map(Value::to_object)
        .unwrap_or_default()
}

fn tasks_of(list: &Object) -> usize {
    list.value("tasks").items().len()
}

const T1: &str = "Zadzwonić do pani Józefy";

#[test]
fn everything() {
    let ms = FakeMicrosoft::with_sample_data();
    let http = ms.http();
    let mut d = TodoDownload::new(clock());
    d.start(&ms.access_token());
    assert!(d.active());
    let out = outcome_of(drive_download(&mut d, &http));
    assert!(!d.active());
    assert_eq!(out.failed_code, "");
    assert!(out.warnings.is_empty());
    let bundle = &out.bundle;
    assert_eq!(bundle.get("brulion").to_qstring(), "mstodo-export");
    assert_eq!(bundle.get("version").to_int(), 1);
    assert_eq!(bundle.get("lists").items().len(), 2); // two pages of lists
    let zadania = list_named(bundle, "Zadania");
    assert_eq!(
        zadania.value("wellknownListName").to_qstring(),
        "defaultList"
    );
    assert_eq!(tasks_of(&zadania), 3); // two pages of tasks
    assert!(!zadania.contains_key("tasks@odata.nextLink"));
    let t1 = task_titled(&zadania, T1);
    assert_eq!(t1.value("checklistItems").items().len(), 2);
    assert_eq!(t1.value("linkedResources").items().len(), 1);
    let attachments = t1.value("attachments").items();
    assert_eq!(attachments.len(), 1);
    assert_eq!(
        base64::decode_lenient(attachments[0].get("contentBytes").to_qstring().as_bytes()),
        "źdźbło".as_bytes()
    );
    assert_eq!(tasks_of(&list_named(bundle, "Zakupy ąę")), 1);

    // Progress: list by list, the tasks so far.
    let progress: Vec<&DownloadEvent> = out
        .events
        .iter()
        .filter(|e| matches!(e, DownloadEvent::Progress { .. }))
        .collect();
    assert!(progress.len() >= 3);
    assert_eq!(
        progress.last().copied(),
        Some(&DownloadEvent::Progress {
            lists_done: 2,
            lists: 2,
            tasks: 4
        })
    );

    // The requests: Graph only, the token as a Bearer header, the ids percent-encoded, steps and
    // links in one go, attachments of the task that has some.
    let sent = http.sent();
    for r in &sent {
        assert!(
            r.url.starts_with("https://graph.microsoft.com/"),
            "{}",
            r.url
        );
        assert_eq!(r.method, "GET");
        assert_eq!(
            r.headers
                .iter()
                .find(|h| h.name == "Authorization")
                .map(|h| h.value.clone()),
            Some(format!("Bearer {}", ms.access_token()))
        );
        assert!(r.timeout_ms > 0);
    }
    assert_eq!(
        sent[0].url,
        "https://graph.microsoft.com/v1.0/me/todo/lists"
    );
    assert!(
        sent[2]
            .url
            .starts_with("https://graph.microsoft.com/v1.0/me/todo/lists/AAMkADZhZG%3D%3D/tasks?"),
        "{}",
        sent[2].url
    );
    assert_eq!(
        requests_matching(&http, "$expand=checklistItems,linkedResources"),
        3
    );
    assert_eq!(requests_matching(&http, "/checklistItems"), 0);
    assert_eq!(requests_matching(&http, "/attachments"), 2); // the list, then the file
    assert_eq!(graph_requests(&http), 7);
    // The bundle carries no token.
    assert!(!String::from_utf8_lossy(&out.raw).contains(&ms.access_token()));
}

#[test]
fn the_bundle_has_the_importers_shape() {
    // (The io module's importer is not ported yet: its input is pinned instead — what
    // `importsTheBundle` of the C++ test feeds it.)
    let ms = FakeMicrosoft::with_sample_data();
    let http = ms.http();
    let out = download(&ms, &http);
    let keys = |o: &Object| o.keys().map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(
        keys(out.bundle.as_object().unwrap()),
        ["brulion", "exported", "lists", "version"]
    );
    assert_eq!(
        out.bundle.get("exported").to_qstring(),
        "2026-10-27T10:00:00Z"
    );
    // Compact JSON, UTF-8.
    let text = String::from_utf8(out.raw.clone()).unwrap();
    assert!(!text.contains('\n'), "{text}");
    assert!(
        text.starts_with(
            r#"{"brulion":"mstodo-export","exported":"2026-10-27T10:00:00Z","lists":["#
        ),
        "{text}"
    );
    assert!(text.contains("Zakupy ąę") && text.contains("Numer w notesie — źródło: ąćęłńóśźż"));
    let zadania = list_named(&out.bundle, "Zadania");
    assert_eq!(
        keys(&zadania),
        [
            "displayName",
            "id",
            "isOwner",
            "isShared",
            "tasks",
            "wellknownListName"
        ]
    );
    assert_eq!(zadania.value("id").to_qstring(), "AAMkADZhZG==");
    let t1 = task_titled(&zadania, T1);
    assert_eq!(
        keys(&t1),
        [
            "attachments",
            "body",
            "checklistItems",
            "createdDateTime",
            "dueDateTime",
            "hasAttachments",
            "id",
            "importance",
            "isReminderOn",
            "linkedResources",
            "reminderDateTime",
            "status",
            "title"
        ]
    );
    assert_eq!(
        t1.value("checklistItems").items()[0]
            .get("displayName")
            .to_qstring(),
        "Znaleźć numer"
    );
    assert!(
        t1.value("checklistItems").items()[0]
            .get("isChecked")
            .to_bool()
    );
    assert_eq!(
        t1.value("linkedResources").items()[0]
            .get("webUrl")
            .to_qstring(),
        "https://example.com/kontakt"
    );
    let attachment = &t1.value("attachments").items()[0];
    assert_eq!(attachment.get("name").to_qstring(), "notatka.txt");
    // A task without steps still has the (empty) collections the expansion gives.
    let t3 = task_titled(&zadania, "Oddać książkę");
    assert!(t3.contains_key("checklistItems"));
    assert_eq!(t3.value("checklistItems").items().len(), 0);
    // (A task with no attachments has no such key.)
    assert!(!t3.contains_key("attachments"));
}

#[test]
fn expand_refused() {
    let ms = FakeMicrosoft::with_sample_data();
    ms.with(|m| m.refuse_expand = true);
    let http = ms.http();
    let out = download(&ms, &http);
    assert_eq!(out.failed_code, "", "{}", out.failed_message);
    let t1 = task_titled(&list_named(&out.bundle, "Zadania"), T1);
    assert_eq!(t1.value("checklistItems").items().len(), 2);
    assert_eq!(t1.value("linkedResources").items().len(), 1);
    // Asked once with $expand, then without for every list; steps and links task by task.
    assert_eq!(requests_matching(&http, "$expand"), 1);
    assert_eq!(requests_matching(&http, "/checklistItems"), 4);
    assert_eq!(requests_matching(&http, "/linkedResources"), 4);
    let chleb = task_titled(&list_named(&out.bundle, "Zakupy ąę"), "Chleb");
    assert_eq!(chleb.value("checklistItems").items().len(), 0);
}

#[test]
fn expand_ignored() {
    // Graph answers 200 but leaves the expanded steps and links out: they come task by task.
    let ms = FakeMicrosoft::with_sample_data();
    ms.with(|m| m.ignore_expand = true);
    let http = ms.http();
    let out = download(&ms, &http);
    assert_eq!(out.failed_code, "", "{}", out.failed_message);
    let t1 = task_titled(&list_named(&out.bundle, "Zadania"), T1);
    assert_eq!(t1.value("checklistItems").items().len(), 2);
    assert_eq!(t1.value("linkedResources").items().len(), 1);
    assert_eq!(requests_matching(&http, "/checklistItems"), 4);
    assert_eq!(requests_matching(&http, "/linkedResources"), 4);
    assert!(out.warnings.is_empty());
}

#[test]
fn network_lost_during_details() {
    // The connection drops once the first list's tasks are there: the download fails at the first
    // step request (after its retries) instead of trying every task's details.
    let ms = FakeMicrosoft::with_sample_data();
    ms.with(|m| {
        m.ignore_expand = true;
        m.drop_network_after = 4; // two pages of lists, two pages of tasks
    });
    let http = ms.http();
    let out = download(&ms, &http);
    assert_eq!(out.failed_code, "network");
    assert!(out.raw.is_empty());
    assert_eq!(graph_requests(&http), 4 + 1 + 4); // one step request and its four retries
}

#[test]
fn failure_message_redacted() {
    // Graph's error text echoing the token: the shown message has it masked (a personal
    // account's token is no JWT, only the registered secret catches it).
    let ms = FakeMicrosoft::with_sample_data();
    let token = ms.access_token();
    ms.with(|m| {
        m.graph_status = 500;
        m.graph_error_message = format!("Token {token} ąę nie pasuje.");
    });
    let http = ms.http();
    let out = download(&ms, &http);
    assert_eq!(out.failed_code, "server");
    assert!(
        !out.failed_message.contains(&token),
        "{}",
        out.failed_message
    );
    assert!(
        out.failed_message.contains("Token ***"),
        "{}",
        out.failed_message
    );
    assert!(
        out.failed_message.contains("nie pasuje"),
        "{}",
        out.failed_message
    );
}

#[test]
fn throttled() {
    let ms = FakeMicrosoft::with_sample_data();
    ms.with(|m| m.throttle = 3);
    let http = ms.http();
    let out = download(&ms, &http);
    assert_eq!(out.failed_code, "", "{}", out.failed_message);
    assert_eq!(out.bundle.get("lists").items().len(), 2);
    assert_eq!(graph_requests(&http), 7 + 3);
}

#[test]
fn failures() {
    // (name, graph status, throttle, wrong token, the failure's code)
    let rows = [
        ("sign-in expired", 0, 0, true, "unauthorized"),
        ("no permission", 403, 0, false, "forbidden"),
        ("server error", 500, 0, false, "server"),
        ("no network", -1, 0, false, "network"),
        ("throttled for good", 0, 1000, false, "throttled"),
    ];
    for (name, status, throttle, wrong_token, code) in rows {
        let ms = FakeMicrosoft::with_sample_data();
        ms.with(|m| {
            m.graph_status = status;
            m.throttle = throttle;
        });
        let http = ms.http();
        let token = if wrong_token {
            "EwBwA8l6BAAUexpiredTokenWithSecretBits0987654321".to_owned()
        } else {
            ms.access_token()
        };
        let out = download_with(&ms, &http, Some(&token), DownloadLimits::default());
        assert_eq!(out.failed_code, code, "{name}");
        assert!(!out.failed_message.is_empty(), "{name}");
        assert!(!out.failed_message.contains(&token), "{name}");
        assert!(out.raw.is_empty(), "{name}");
        assert!(graph_requests(&http) <= 5, "{name}: retries are bounded"); // (4 retries)
    }
}

#[test]
fn attachments_within_budget() {
    let ms = FakeMicrosoft::with_sample_data();
    let http = ms.http();
    let limits = DownloadLimits {
        max_attachment_bytes: 5,
        ..DownloadLimits::default()
    };
    let out = download_with(&ms, &http, None, limits);
    let t1 = task_titled(&list_named(&out.bundle, "Zadania"), T1);
    assert_eq!(t1.value("attachments").items().len(), 0);
    assert_eq!(requests_matching(&http, "/attachments/att-1"), 0); // never downloaded
    assert_eq!(out.warnings.len(), 1);
    assert!(out.warnings[0].contains("25 MB"), "{}", out.warnings[0]);

    let ms2 = FakeMicrosoft::with_sample_data();
    let http2 = ms2.http();
    let limits = DownloadLimits {
        max_total_attachment_bytes: 4,
        ..DownloadLimits::default()
    };
    let out2 = download_with(&ms2, &http2, None, limits);
    assert_eq!(
        task_titled(&list_named(&out2.bundle, "Zadania"), T1)
            .value("attachments")
            .items()
            .len(),
        0
    );
    assert_eq!(out2.warnings.len(), 1);
    assert!(
        out2.warnings[0].contains("too large"),
        "{}",
        out2.warnings[0]
    );
}

#[test]
fn attachment_content_in_the_list() {
    let ms = FakeMicrosoft::with_sample_data();
    ms.with(|m| m.attachment_list_has_content = true);
    let http = ms.http();
    let out = download(&ms, &http);
    assert_eq!(
        task_titled(&list_named(&out.bundle, "Zadania"), T1)
            .value("attachments")
            .items()
            .len(),
        1
    );
    assert_eq!(requests_matching(&http, "/attachments/att-1"), 0);
}

#[test]
fn paging_to_another_host() {
    let ms = FakeMicrosoft::with_sample_data();
    ms.with(|m| m.foreign_next_link_list = "AAMkADZhZG==".to_owned());
    let http = ms.http();
    let out = download(&ms, &http);
    for r in http.sent() {
        // The token never leaves Graph.
        assert!(
            r.url.starts_with("https://graph.microsoft.com/"),
            "{}",
            r.url
        );
    }
    let zadania = list_named(&out.bundle, "Zadania");
    assert_eq!(tasks_of(&zadania), 2);
    // The importer says it is incomplete.
    assert!(zadania.contains_key("tasks@odata.nextLink"));
}

#[test]
fn task_limit() {
    let ms = FakeMicrosoft::with_sample_data();
    let http = ms.http();
    let limits = DownloadLimits {
        max_tasks: 2,
        ..DownloadLimits::default()
    };
    let out = download_with(&ms, &http, None, limits);
    assert_eq!(tasks_of(&list_named(&out.bundle, "Zadania")), 2);
    assert!(list_named(&out.bundle, "Zakupy ąę").contains_key("tasks@odata.nextLink"));
}

/// The minimal input proptest found: the lists are collected page by page under the same limit as
/// the tasks (download.cpp's `collect`), so with `max_tasks` 1 and one list per page only the
/// first list comes, and the answer says it is incomplete.
#[test]
fn the_list_paging_stops_at_the_task_limit() {
    let ms = FakeMicrosoft::new();
    ms.with(|m| {
        for l in 0..2 {
            m.lists.push(obj(vec![
                ("id", s(&format!("L{l}"))),
                ("displayName", s(&format!("Lista {l}"))),
            ]));
            m.tasks.insert(format!("L{l}"), Vec::new());
        }
        m.list_page_size = 1;
    });
    let http = ms.http();
    let limits = DownloadLimits {
        max_tasks: 1,
        ..DownloadLimits::default()
    };
    let out = download_with(&ms, &http, None, limits);
    assert_eq!(out.failed_code, "", "{}", out.failed_message);
    assert_eq!(out.bundle.get("lists").items().len(), 1);
    assert_eq!(out.warnings.len(), 1);
}

#[test]
fn list_deleted_meanwhile() {
    let ms = FakeMicrosoft::with_sample_data();
    ms.with(|m| m.missing_lists = vec!["AAMkADZhZG==".to_owned()]);
    let http = ms.http();
    let out = download(&ms, &http);
    assert_eq!(out.failed_code, "", "{}", out.failed_message);
    assert_eq!(tasks_of(&list_named(&out.bundle, "Zadania")), 0);
    assert_eq!(tasks_of(&list_named(&out.bundle, "Zakupy ąę")), 1);
    assert_eq!(out.warnings.len(), 1);
}

#[test]
fn no_lists() {
    let ms = FakeMicrosoft::new();
    let http = ms.http();
    let out = download(&ms, &http);
    assert_eq!(out.failed_code, "");
    assert_eq!(out.bundle.get("lists").items().len(), 0);
    assert!(out.bundle.get("lists").is_array());
}

#[test]
fn cancel() {
    let ms = FakeMicrosoft::with_sample_data();
    let http = ms.http();
    let mut d = new_download();
    d.start(&ms.access_token());
    // Cancelled once the lists are there (the first progress).
    let mut events = Vec::new();
    while !events
        .iter()
        .any(|e| matches!(e, DownloadEvent::Progress { .. }))
    {
        assert!(step_download(&mut d, &http, &mut events));
    }
    d.cancel();
    assert!(!d.active());
    let sent = http.sent().len();
    events.clear();
    events.extend(drive_download(&mut d, &http));
    assert_eq!(http.sent().len(), sent);
    assert!(events.is_empty(), "{events:?}");
}

#[test]
fn destroyed_while_running() {
    let ms = FakeMicrosoft::with_sample_data();
    let http = ms.http();
    {
        let mut d = new_download();
        d.start(&ms.access_token());
        d.pump(&http);
    }
    // The pending answer finds no download and does nothing.
    assert_eq!(http.run_pending(), 1);
    assert_eq!(http.sent().len(), 1);
}

// ---- beyond the C++ tests ------------------------------------------------------------------

#[test]
fn retry_after_is_honoured_and_bounded() {
    // (the header, the waits of the first retries in "seconds" of one ms)
    let rows: Vec<(Option<&str>, Vec<i64>)> = vec![
        (Some("7"), vec![7, 7]),
        (Some(" 3 "), vec![3, 3]),
        (Some("120"), vec![60, 60]),
        (Some("0"), vec![1, 1]),
        (Some("abc"), vec![1, 2]),
        (Some("-3"), vec![1, 2]),
        (Some("Wed, 21 Oct 2026 07:28:00 GMT"), vec![1, 2]),
        (None, vec![1, 2]),
    ];
    for (header, waits) in rows {
        let ms = FakeMicrosoft::with_sample_data();
        ms.with(|m| {
            m.throttle = waits.len() as i32;
            m.retry_after = header.map(str::to_owned);
        });
        let http = ms.http();
        let mut d = new_download();
        d.start(&ms.access_token());
        let mut got = Vec::new();
        for _ in 0..waits.len() {
            d.pump(&http);
            http.run_pending();
            d.pump(&http);
            let timers = d.take_timers();
            assert_eq!(timers.len(), 1, "{header:?}");
            got.push(timers[0].after_ms);
            d.timer_fired(timers[0].ticket);
            // (A timer fires once.)
            d.timer_fired(timers[0].ticket);
        }
        assert_eq!(got, waits, "{header:?}");
        let events = drive_download(&mut d, &http);
        assert_eq!(outcome_of(events).failed_code, "", "{header:?}");
    }
}

#[test]
fn a_timed_out_request() {
    // The lists' request: no answer in time — the download fails, and says so.
    let ms = FakeMicrosoft::with_sample_data();
    ms.with(|m| m.timeout_on = vec!["/v1.0/me/todo/lists".to_owned()]);
    let http = ms.http();
    let out = download(&ms, &http);
    assert_eq!(out.failed_code, "network");
    assert!(
        out.failed_message.contains("did not answer in time"),
        "{}",
        out.failed_message
    );
    assert_eq!(graph_requests(&http), 1, "(a timeout is not retried)");

    // A step that times out: the same (no more could come).
    let ms = FakeMicrosoft::with_sample_data();
    ms.with(|m| {
        m.ignore_expand = true;
        m.timeout_on = vec!["/checklistItems".to_owned()];
    });
    let http = ms.http();
    let out = download(&ms, &http);
    assert_eq!(out.failed_code, "network");
    assert!(
        out.failed_message.contains("did not answer in time"),
        "{}",
        out.failed_message
    );

    // An attachment that times out: only that file is left out.
    let ms = FakeMicrosoft::with_sample_data();
    ms.with(|m| m.timeout_on = vec!["/attachments/att-1".to_owned()]);
    let http = ms.http();
    let out = download(&ms, &http);
    assert_eq!(out.failed_code, "", "{}", out.failed_message);
    let t1 = task_titled(&list_named(&out.bundle, "Zadania"), T1);
    assert_eq!(t1.value("attachments").items().len(), 0);
    assert_eq!(out.warnings.len(), 1);
    assert!(
        out.warnings[0].contains("could not be downloaded"),
        "{}",
        out.warnings[0]
    );
    assert_eq!(tasks_of(&list_named(&out.bundle, "Zakupy ąę")), 1);
}

#[test]
fn a_graph_error_is_explained() {
    // (The error's code, its message, the status) -> the failure's code and a part of the text.
    let rows = [
        ("ErrorCode", "x", 404, "server", "HTTP 404): x"),
        ("", "", 418, "server", "HTTP 418)."),
        ("ErrorCode", "", 418, "server", "HTTP 418): ErrorCode"),
        (
            "ErrorMailboxNotEnabledForRESTAPI",
            "no box",
            404,
            "no-mailbox",
            "Exchange Online",
        ),
        ("MailboxNotSupported", "", 400, "no-mailbox", "mailbox"),
        (
            "",
            "Zażółć gęślą\n   jaźń",
            400,
            "server",
            "Zażółć gęślą jaźń",
        ),
    ];
    for (code, message, status, failed_code, part) in rows {
        let ms = FakeMicrosoft::with_sample_data();
        ms.with(|m| {
            m.graph_status = status;
            m.graph_error_code = code.to_owned();
            m.graph_error_message = message.to_owned();
        });
        let http = ms.http();
        let out = download(&ms, &http);
        assert_eq!(out.failed_code, failed_code, "{code} {status}");
        assert!(
            out.failed_message.contains(part),
            "{code}: {}",
            out.failed_message
        );
    }
}

#[test]
fn a_second_start_forgets_the_first() {
    let ms = FakeMicrosoft::with_sample_data();
    let http = ms.http();
    let mut d = new_download();
    d.start(&ms.access_token());
    d.pump(&http);
    d.start(&ms.access_token());
    d.pump(&http);
    // Both answers come; the first is the first download's and counts for nothing.
    assert_eq!(http.run_pending(), 2);
    let events = drive_download(&mut d, &http);
    let finished = events
        .iter()
        .filter(|e| matches!(e, DownloadEvent::Finished { .. }))
        .count();
    assert_eq!(finished, 1);
    assert_eq!(outcome_of(events).bundle.get("lists").items().len(), 2);
}

#[test]
fn the_token_is_registered_for_the_redaction_only_while_it_is_in_use() {
    let ms = FakeMicrosoft::with_sample_data();
    let token = "EwBwA8l6BAAUuniqueTokenOfTheRedactionTest-42";
    ms.with(|m| m.access_token = token.to_owned());
    let http = ms.http();
    let mut d = new_download();
    assert_eq!(brulion_log::redact(token), token);
    d.start(token);
    assert_eq!(
        brulion_log::redact(&format!("w logu: {token}")),
        "w logu: ***"
    );
    let events = drive_download(&mut d, &http);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, DownloadEvent::Finished { .. }))
    );
    assert_eq!(brulion_log::redact(token), token);
    // (Cancelled: forgotten too.)
    d.start(token);
    assert_ne!(brulion_log::redact(token), token);
    d.cancel();
    assert_eq!(brulion_log::redact(token), token);
}

#[test]
fn a_page_that_is_no_json_object_fails_the_download() {
    let ms = FakeMicrosoft::new();
    ms.with(|m| {
        m.other_graph.insert(
            "/v1.0/me/todo/lists".to_owned(),
            b"<html>Bad gateway</html>".to_vec(),
        );
    });
    let http = ms.http();
    let out = download(&ms, &http);
    assert_eq!(out.failed_code, "server");
    assert!(
        out.failed_message.contains("does not understand"),
        "{}",
        out.failed_message
    );
    ms.with(|m| {
        m.other_graph
            .insert("/v1.0/me/todo/lists".to_owned(), b"[1,2]".to_vec());
    });
    let http = ms.http();
    assert_eq!(download(&ms, &http).failed_code, "server");
}
