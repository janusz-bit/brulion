//! `tst_acp_appchats.cpp`: the conversations the desktop app runs, followed and steered from
//! another device — their JSON both ways and the device's requests.

mod common;

use std::sync::{Arc, Mutex};

use brulion_acp::{
    MAX_LIVE_OPTIONS, MAX_LIVE_TEXT_CHARS, MAX_OPTION_CHOICES, MAX_QUESTION_OPTIONS,
    MAX_REMOTE_CHATS, MAX_REMOTE_PARTNERS, MAX_REMOTE_PICTURE_BYTES, MAX_REMOTE_PICTURES,
    REMOTE_WAIT_SECONDS, RemoteChat, RemoteChatChoice, RemoteChatDetail, RemoteChatOption,
    RemoteChatPartner, RemoteChatStep, RemoteChatTool, RemoteChats, RemoteError, RemoteErrorKind,
    RemotePicture, SendMode, answer_remote_chat, fetch_remote_chat_page, fetch_remote_chats,
    is_remote_chat_path, keep_end, pictures_json, remote_pictures_from_json, resume_remote_chat,
    send_remote_chat, set_remote_chat_option, start_remote_thread, stop_remote_chat,
};
use brulion_qt::base64;
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_qurl::Url;
use brulion_util::strings::utf16_len;
use brulion_util::unicode::to_upper;
use common::{FakeHost, error_response, j, jo, json_response, q};

const PATH: &str = "AI/2026-11-26 Popraw testy żółwia.md";

fn base() -> Url {
    Url::new("http://nixos.tail1ea20e.ts.net:8790")
}

fn s(x: &str) -> String {
    x.to_owned()
}

fn sample() -> RemoteChats {
    let running = RemoteChat {
        path: s(PATH),
        name: s("Popraw testy żółwia"),
        partner: s("acp:claude"),
        partner_name: s("Claude Code"),
        state: s("asking"),
        status: s("Czytam „Dom”…"),
        question: s("Uruchomić ctest?"),
        project: s("brulion"),
        worktree: s("/home/ala/.brulion/worktrees/brulion/popraw-testy"),
        branch: s("t3/popraw-testy"),
        messages: 3,
        waiting: 1,
        ..RemoteChat::default()
    };
    let ended = RemoteChat {
        held: true, // (stopped there: its message waits)
        waiting: 1,
        path: s("AI/2026-11-25 Plan wyjazdu.md"),
        name: s("Plan wyjazdu"),
        state: s("idle"),
        messages: 8,
        changed: 3, // (its last turn changed three files there)
        ended: s("2026-11-26T09:12:00"),
        ..RemoteChat::default()
    };
    let detail = RemoteChatDetail {
        path: s(PATH),
        state: s("asking"),
        status: s("Uruchamiam testy"),
        partial: s("Zmieniłem **trzy** pliki.\n\n- ąćęłńóśźż"),
        thoughts: s("…więc najpierw testy"),
        tools: vec![
            RemoteChatTool {
                title: s("Read src/turtle.cpp"),
                status: s("completed"),
                kind: s("read"),
            },
            RemoteChatTool {
                title: s("ctest -R turtle"),
                status: s("pending"),
                kind: s("execute"),
            },
        ],
        plan: vec![
            RemoteChatStep {
                content: s("Przeczytać testy"),
                status: s("completed"),
            },
            RemoteChatStep {
                content: s("Poprawić"),
                status: s("in_progress"),
            },
        ],
        question: brulion_acp::RemoteChatQuestion {
            text: s("Uruchomić ctest?"),
            details: s("ctest -R turtle --output-on-failure"),
            options: vec![s("Allow once"), s("Always allow"), s("Reject")],
            file: s("src/turtle.cpp"),
            old_text: s("int a;\n"),
            new_text: s("int a = 0;\n"),
            plan: String::new(),
        },
        waiting: vec![s("A potem zrób commit")],
        held: true,
        options: vec![
            RemoteChatOption {
                id: s("model"),
                name: s("Model"),
                description: s("Który model odpowiada"),
                current: s("opus"),
                current_name: s("Opus 5.5"),
                choices: vec![
                    RemoteChatChoice {
                        value: s("opus"),
                        name: s("Opus 5.5"),
                        group: s("Claude"),
                    },
                    RemoteChatChoice {
                        value: s("sonnet"),
                        name: s("Sonnet 5.5"),
                        group: String::new(),
                    },
                ],
                boolean: false,
            },
            RemoteChatOption {
                id: s("fast"),
                name: s("Szybko"),
                boolean: true,
                current: s("false"),
                ..RemoteChatOption::default()
            },
        ],
        messages: 3,
        ..RemoteChatDetail::default()
    };
    RemoteChats {
        revision: 41,
        chats: vec![running, ended],
        agents: vec![
            RemoteChatPartner {
                id: s("acp:claude"),
                name: s("Claude Code"),
                running: 1,
            },
            RemoteChatPartner {
                id: s("asystent"),
                name: s("Asystent Brulionu"),
                running: 0,
            },
        ],
        detail: Some(detail),
    }
}

fn detail_of(extra: &str) -> Option<RemoteChatDetail> {
    let mut o = jo(&format!(r#"{{"path":{},"state":"idle"}}"#, q(PATH)));
    for (k, v) in jo(extra).iter() {
        o.insert(k.clone(), v.clone());
    }
    RemoteChatDetail::from_json(&o)
}

fn row_of(extra: &str) -> Option<RemoteChat> {
    let mut o = jo(&format!(r#"{{"path":{},"state":"idle"}}"#, q(PATH)));
    for (k, v) in jo(extra).iter() {
        o.insert(k.clone(), v.clone());
    }
    RemoteChat::from_json(&o)
}

#[test]
fn round_trip() {
    let chats = sample();
    let read = RemoteChats::from_json(&chats.to_json()).expect("read");
    assert_eq!(read, chats);
    assert!(read.chats[0].active());
    assert!(!read.chats[1].active());
    // Through bytes too (as the host passes it on).
    let bytes = to_json(&Value::Object(chats.to_json()), JsonFormat::Indented);
    let Ok(Value::Object(again)) = parse(bytes.as_bytes()) else {
        panic!("not an object")
    };
    assert_eq!(RemoteChats::from_json(&again), Some(chats));
}

#[test]
fn no_revision() {
    assert!(RemoteChats::from_json(&Object::new()).is_none());
    assert!(RemoteChats::from_json(&jo(r#"{"revision":"7"}"#)).is_none());
    assert!(RemoteChats::from_json(&jo(r#"{"revision":-1}"#)).is_none());
    let empty = RemoteChats::from_json(&jo(r#"{"revision":0}"#)).expect("empty");
    assert!(empty.chats.is_empty());
    assert!(empty.detail.is_none());
}

#[test]
fn paths() {
    let long = format!("AI/{}.md", "ż".repeat(5000));
    let rows = [
        ("conversation", s(PATH), true),
        ("lower case folder", s("ai/Rozmowa.md"), true),
        ("deeper", s("AI/Wątki/Rozmowa.md"), true),
        ("empty", String::new(), false),
        ("no .md", s("AI/Rozmowa"), false),
        ("another folder", s("Journal/2026-11-26.md"), false),
        ("the folder alone", s("AI.md"), false),
        ("absolute", s("/AI/Rozmowa.md"), false),
        ("dot dot", s("AI/../Sekrety.md"), false),
        ("dot", s("AI/./Rozmowa.md"), false),
        ("empty part", s("AI//Rozmowa.md"), false),
        ("backslash", s("AI\\..\\Sekrety.md"), false),
        ("nul", s("AI/Roz\0mowa.md"), false),
        ("too long", long, false),
    ];
    for (name, path, ok) in rows {
        assert_eq!(is_remote_chat_path(&path), ok, "{name}");
    }
}

#[test]
fn odd_entries_dropped() {
    let list = format!(
        r#"[{{"path":{p},"state":"running"}},{{"path":{upper},"state":"running"}},
            {{"path":"Notatki/Hasła.md","state":"running"}},{{"path":"AI/Inna.md","state":"thinking"}},
            {{"state":"running"}},"AI/Napis.md",
            {{"path":"AI/Druga.md","state":"failed","messages":-4}}]"#,
        p = q(PATH),
        upper = q(&to_upper(PATH))
    );
    let read = RemoteChats::from_json(&jo(&format!(r#"{{"revision":3,"chats":{list}}}"#))).unwrap();
    assert_eq!(read.chats.len(), 2);
    assert_eq!(read.chats[0].path, PATH);
    assert_eq!(read.chats[0].name, "2026-11-26 Popraw testy żółwia"); // (none given: the file's)
    assert_eq!(read.chats[1].path, "AI/Druga.md");
    assert_eq!(read.chats[1].messages, 0);
    // A detail of another folder: none.
    let detail = RemoteChats::from_json(&jo(
        r#"{"revision":3,"detail":{"path":"Hasła.md","state":"idle"}}"#,
    ))
    .unwrap();
    assert!(detail.detail.is_none());
}

#[test]
fn many_chats() {
    let list: Vec<String> = (0..MAX_REMOTE_CHATS + 20)
        .map(|i| format!(r#"{{"path":"AI/Rozmowa {i}.md","state":"running"}}"#))
        .collect();
    let read = RemoteChats::from_json(&jo(&format!(
        r#"{{"revision":1,"chats":[{}]}}"#,
        list.join(",")
    )))
    .unwrap();
    assert_eq!(read.chats.len(), MAX_REMOTE_CHATS);
}

#[test]
fn bounded() {
    // An answer longer than MAX_LIVE_TEXT_CHARS: its end, said to be cut; a surrogate pair whole.
    let mut partial = format!("początek {}", "x".repeat(MAX_LIVE_TEXT_CHARS));
    partial.insert(9, '😀'); // (the cut falls next to the pair)
    let options: Vec<String> = (0..12).map(|i| format!(r#""Opcja {}""#, i % 10)).collect();
    let o = jo(&format!(
        r#"{{"path":{},"state":"asking","partial":{},"question":{{"text":"Wolno?\nreszta","options":[{}]}}}}"#,
        q(PATH),
        q(&partial),
        options.join(",")
    ));
    let d = RemoteChatDetail::from_json(&o).expect("a detail");
    assert!(d.partial_cut);
    assert!(utf16_len(&d.partial) <= MAX_LIVE_TEXT_CHARS);
    assert_eq!(d.question.options.len(), MAX_QUESTION_OPTIONS);
    assert_eq!(d.question.options[0], "Opcja 0");
    assert_eq!(d.question.text, "Wolno? reszta"); // (one line)
    // A question without options is none.
    let none = RemoteChatDetail::from_json(&jo(&format!(
        r#"{{"path":{},"state":"running","question":{{"text":"?"}}}}"#,
        q(PATH)
    )))
    .unwrap();
    assert!(none.question.is_empty());
    assert!(none.question.text.is_empty());
}

#[test]
fn keep_end_of_text() {
    assert_eq!(keep_end("żółw", 10), (s("żółw"), false));
    assert_eq!(keep_end("zażółć gęślą", 5), (s("gęślą"), true));
    assert_eq!(keep_end("a😀b", 2).0, "b"); // (half a pair left out)
}

fn auth_header(request: &brulion_host::HttpRequest) -> bool {
    request
        .headers
        .iter()
        .any(|h| h.name == "Authorization" && h.value == "Bearer bat_x")
}

type Slot<T> = Arc<Mutex<Option<T>>>;

fn slot<T>() -> Slot<T> {
    Arc::new(Mutex::new(None))
}

#[test]
fn fetch_chats() {
    let host = FakeHost::new();
    let got: Slot<(RemoteChats, RemoteError)> = slot();
    let sink = |got: &Slot<(RemoteChats, RemoteError)>| {
        let got = Arc::clone(got);
        Box::new(move |c: RemoteChats, e: RemoteError| *got.lock().unwrap() = Some((c, e)))
            as brulion_acp::Done<RemoteChats>
    };
    fetch_remote_chats(&*host, &base(), "bat_x", 40, 99, PATH, sink(&got), "");
    let p = host.take_first();
    assert_eq!(p.request.method, "GET");
    assert_eq!(p.endpoint(), "chats");
    assert_eq!(p.query().query_item_value("since"), "40");
    assert_eq!(
        p.query().query_item_value("wait"),
        REMOTE_WAIT_SECONDS.to_string()
    ); // (at most)
    assert_eq!(p.query().query_item_value_decoded("path"), PATH);
    assert!(p.request.timeout_ms > REMOTE_WAIT_SECONDS as u32 * 1000);
    assert!(auth_header(&p.request));
    (p.done)(json_response(
        200,
        &to_json(&Value::Object(sample().to_json()), JsonFormat::Compact),
    ));
    let (chats, error) = got.lock().unwrap().take().unwrap();
    assert!(!error.failed());
    assert_eq!(chats, sample());

    // No path, no wait: neither in the query beyond wait=0.
    fetch_remote_chats(&*host, &base(), "bat_x", -1, 0, "", sink(&got), "");
    let p = host.take_first();
    assert_eq!(p.query().query_item_value("since"), "-1");
    assert_eq!(p.query().query_item_value("wait"), "0");
    assert!(!p.query().has_query_item("path"));
    // The app is not running: the host's error.
    (p.done)(error_response(
        503,
        "app_unavailable",
        "The app does not answer",
    ));
    let (_, error) = got.lock().unwrap().take().unwrap();
    assert_eq!(error.kind, RemoteErrorKind::Server);
    assert_eq!(error.code, "app_unavailable");

    // An answer that is not the API's.
    fetch_remote_chats(&*host, &base(), "bat_x", 0, 5, "", sink(&got), "");
    (host.take_first().done)(json_response(200, r#"{"chats":[]}"#));
    let (_, error) = got.lock().unwrap().take().unwrap();
    assert_eq!(error.kind, RemoteErrorKind::Malformed);
}

#[test]
fn page() {
    let host = FakeHost::new();
    let got: Slot<(String, RemoteError)> = slot();
    let sink = |got: &Slot<(String, RemoteError)>| {
        let got = Arc::clone(got);
        Box::new(move |t: String, e: RemoteError| *got.lock().unwrap() = Some((t, e)))
            as brulion_acp::Done<String>
    };
    fetch_remote_chat_page(&*host, &base(), "bat_x", PATH, sink(&got));
    let p = host.take_first();
    assert_eq!(p.endpoint(), "chats/page");
    assert_eq!(p.query().query_item_value_decoded("path"), PATH);
    (p.done)(json_response(
        200,
        &format!(r#"{{"path":{},"text":"- 🧑 Cześć\n"}}"#, q(PATH)),
    ));
    let (text, error) = got.lock().unwrap().take().unwrap();
    assert!(!error.failed());
    assert_eq!(text, "- 🧑 Cześć\n");
    fetch_remote_chat_page(&*host, &base(), "bat_x", PATH, sink(&got));
    (host.take_first().done)(json_response(200, &format!(r#"{{"path":{}}}"#, q(PATH))));
    let (_, error) = got.lock().unwrap().take().unwrap();
    assert_eq!(error.kind, RemoteErrorKind::Malformed);
}

fn err_sink(slot: &Slot<RemoteError>) -> brulion_acp::DoneError {
    let slot = Arc::clone(slot);
    Box::new(move |e| *slot.lock().unwrap() = Some(e))
}

#[test]
fn send() {
    for (name, mode, expected) in [
        ("now", SendMode::Now, ""),
        ("queue", SendMode::Queue, "queue"),
        ("steer", SendMode::Steer, "steer"),
    ] {
        let host = FakeHost::new();
        let error: Slot<RemoteError> = slot();
        send_remote_chat(
            &*host,
            &base(),
            "bat_x",
            PATH,
            "A teraz commit, proszę",
            mode,
            &[],
            err_sink(&error),
        );
        let p = host.take_first();
        assert_eq!(p.request.method, "POST", "{name}");
        assert_eq!(p.endpoint(), "chats/send", "{name}");
        assert_eq!(p.body().value("path").to_qstring(), PATH, "{name}");
        assert_eq!(
            p.body().value("text").to_qstring(),
            "A teraz commit, proszę",
            "{name}"
        );
        assert_eq!(p.body().value("mode").to_qstring(), expected, "{name}");
        assert!(!p.body().contains_key("pictures"), "{name}"); // (none: not named)
        (p.done)(error_response(409, "busy", "Its turn runs"));
        let e = error.lock().unwrap().take().unwrap();
        assert_eq!(e.kind, RemoteErrorKind::Refused, "{name}");
        assert_eq!(e.code, "busy", "{name}");
    }
}

#[test]
fn start_stop_answer() {
    let host = FakeHost::new();
    let result: Slot<(String, RemoteError)> = slot();
    let sink = |result: &Slot<(String, RemoteError)>| {
        let result = Arc::clone(result);
        Box::new(move |p: String, e: RemoteError| *result.lock().unwrap() = Some((p, e)))
            as brulion_acp::Done<String>
    };
    start_remote_thread(
        &*host,
        &base(),
        "bat_x",
        "brulion",
        "Napraw testy",
        "acp:claude",
        "",
        "",
        &[],
        sink(&result),
    );
    let mut p = host.take_first();
    assert_eq!(p.endpoint(), "chats/start");
    assert_eq!(
        p.body(),
        jo(r#"{"project":"brulion","text":"Napraw testy","partner":"acp:claude"}"#)
    );
    (p.done)(json_response(200, &format!(r#"{{"path":{}}}"#, q(PATH))));
    let (path, error) = result.lock().unwrap().take().unwrap();
    assert_eq!(path, PATH);
    assert!(!error.failed());
    // A path that is no conversation's: refused as malformed.
    start_remote_thread(
        &*host,
        &base(),
        "bat_x",
        "brulion",
        "x",
        "",
        "/w",
        "t3/x",
        &[],
        sink(&result),
    );
    p = host.take_first();
    assert_eq!(p.body().value("worktree").to_qstring(), "/w");
    assert_eq!(p.body().value("branch").to_qstring(), "t3/x");
    (p.done)(json_response(200, r#"{"path":"../etc/passwd"}"#));
    let (path, error) = result.lock().unwrap().take().unwrap();
    assert_eq!(error.kind, RemoteErrorKind::Malformed);
    assert!(path.is_empty());

    let error: Slot<RemoteError> = slot();
    stop_remote_chat(&*host, &base(), "bat_x", PATH, err_sink(&error));
    p = host.take_first();
    assert_eq!(p.endpoint(), "chats/stop");
    assert_eq!(p.body(), jo(&format!(r#"{{"path":{}}}"#, q(PATH))));
    (p.done)(json_response(200, r#"{"stopped":true}"#));
    assert!(!error.lock().unwrap().take().unwrap().failed());

    answer_remote_chat(
        &*host,
        &base(),
        "bat_x",
        PATH,
        "Allow once",
        err_sink(&error),
    );
    p = host.take_first();
    assert_eq!(p.endpoint(), "chats/answer");
    assert_eq!(
        p.body(),
        jo(&format!(r#"{{"path":{},"option":"Allow once"}}"#, q(PATH)))
    );
    (p.done)(error_response(409, "no_question", "Nothing is asked"));
    assert_eq!(error.lock().unwrap().take().unwrap().code, "no_question");
}

#[test]
fn options_bounded() {
    // An option without an id is none; one of no choices and not boolean is none too; choices at
    // most MAX_OPTION_CHOICES, none twice; options at most MAX_LIVE_OPTIONS.
    let mut choices: Vec<String> = (0..MAX_OPTION_CHOICES + 5)
        .map(|i| {
            format!(
                r#"{{"value":"m{}","name":"Model {i}"}}"#,
                i % (MAX_OPTION_CHOICES + 2)
            )
        })
        .collect();
    choices.push(r#"{"name":"bez wartości"}"#.to_owned());
    let choices = choices.join(",");
    let mut options = vec![
        format!(r#"{{"name":"Bez id","choices":[{choices}]}}"#),
        r#"{"id":"pusta","name":"Pusta"}"#.to_owned(),
    ];
    for i in 0..MAX_LIVE_OPTIONS + 3 {
        options.push(format!(
            r#"{{"id":"o{i}","name":"Opcja\n{i}","choices":[{choices}]}}"#
        ));
    }
    let d = RemoteChatDetail::from_json(&jo(&format!(
        r#"{{"path":{},"state":"idle","options":[{}]}}"#,
        q(PATH),
        options.join(",")
    )))
    .unwrap();
    assert_eq!(d.options.len(), MAX_LIVE_OPTIONS);
    assert_eq!(d.options[0].id, "o0");
    assert_eq!(d.options[0].name, "Opcja 0"); // (one line)
    assert_eq!(d.options[0].choices.len(), MAX_OPTION_CHOICES);
    assert!(RemoteChatOption::from_json(&jo(r#"{"id":"x"}"#)).is_none());
    assert!(RemoteChatOption::from_json(&jo(r#"{"id":"x","boolean":true}"#)).is_some());
}

#[test]
fn the_apps_partners() {
    // Each with an id, once; its name the id when it has none; a count never below 0; so many at
    // most. None named: the key left out.
    let mut agents = vec![
        r#"{"name":"Bez id"}"#.to_owned(),
        r#"{"id":7,"name":"Liczba"}"#.to_owned(),
        r#"{"id":"","name":"Asystent"}"#.to_owned(),
        r#"{"id":"acp:codex","running":-3}"#.to_owned(),
        r#"{"id":"acp:codex","name":"Drugi raz"}"#.to_owned(),
        r#"{"id":"acp:gemini","name":"Gemini\nCLI","running":2}"#.to_owned(),
    ];
    for i in 0..MAX_REMOTE_PARTNERS + 4 {
        agents.push(format!(r#"{{"id":"acp:a{i}","name":"Agent żółwia {i}"}}"#));
    }
    let read = RemoteChats::from_json(&jo(&format!(
        r#"{{"revision":3,"chats":[],"agents":[{}]}}"#,
        agents.join(",")
    )))
    .unwrap();
    assert_eq!(read.agents.len(), MAX_REMOTE_PARTNERS);
    assert_eq!(
        read.agents[0],
        RemoteChatPartner {
            id: String::new(),
            name: s("Asystent"),
            running: 0
        }
    ); // ("": the assistant)
    assert_eq!(
        read.agents[1],
        RemoteChatPartner {
            id: s("acp:codex"),
            name: s("acp:codex"),
            running: 0
        }
    );
    assert_eq!(
        read.agents[2],
        RemoteChatPartner {
            id: s("acp:gemini"),
            name: s("Gemini CLI"),
            running: 2
        }
    ); // (one line)
    assert_eq!(read.agents[3].name, "Agent żółwia 0");
    assert!(!RemoteChats::default().to_json().contains_key("agents"));
    assert!(
        RemoteChats::from_json(&jo(r#"{"revision":3,"agents":"nie lista"}"#))
            .unwrap()
            .agents
            .is_empty()
    );
}

#[test]
fn held_needs_waiting() {
    // Held means messages wait: none waiting, none held — on the row and in the detail; and a
    // detail said to be cut stays so, however short.
    assert!(!row_of(r#"{"held":true}"#).unwrap().held);
    assert!(!row_of(r#"{"held":false,"waiting":2}"#).unwrap().held);
    assert!(row_of(r#"{"held":true,"waiting":2}"#).unwrap().held);
    // The files a turn changed: a count, nothing else.
    assert_eq!(row_of(r#"{"changed":4}"#).unwrap().changed, 4);
    assert_eq!(row_of(r#"{"changed":-2}"#).unwrap().changed, 0);
    assert_eq!(row_of(r#"{"changed":"dwa"}"#).unwrap().changed, 0);
    assert_eq!(row_of(r#"{"changed":1e12}"#).unwrap().changed, 0);
    assert_eq!(row_of("{}").unwrap().changed, 0);
    let bare = RemoteChat {
        path: s(PATH),
        state: s("idle"),
        ..RemoteChat::default()
    };
    assert!(!bare.to_json().contains_key("changed")); // (none: not said)
    assert!(!detail_of(r#"{"held":true}"#).unwrap().held);
    assert!(!detail_of(r#"{"waiting":["Potem"]}"#).unwrap().held);
    assert!(
        detail_of(r#"{"held":true,"waiting":["Potem"]}"#)
            .unwrap()
            .held
    );
    let cut = RemoteChatDetail {
        path: s(PATH),
        state: s("running"),
        partial: s("…koniec"),
        partial_cut: true,
        ..RemoteChatDetail::default()
    };
    assert!(
        RemoteChatDetail::from_json(&cut.to_json())
            .unwrap()
            .partial_cut
    );
}

#[test]
fn choices_need_values() {
    // A choice without a value is none; a value twice counts once; a nameless one is named by it.
    let o = RemoteChatOption::from_json(&jo(
        r#"{"id":"model","choices":[{"name":"Bez wartości"},{"value":"opus"},
            {"value":"opus","name":"Drugi raz"}]}"#,
    ))
    .expect("an option");
    assert_eq!(o.choices.len(), 1);
    assert_eq!(
        o.choices[0],
        RemoteChatChoice {
            value: s("opus"),
            name: s("opus"),
            group: String::new()
        }
    );
    assert!(RemoteChatOption::from_json(&jo(r#"{"id":"x","choices":[{"name":"Bez"}]}"#)).is_none());
}

#[test]
fn pictures() {
    let jpeg = base64::encode("\u{ff}\u{d8}\u{ff} zdjęcie".as_bytes());
    let one = |name: &str, data: &str| format!(r#"{{"name":{},"data":{data}}}"#, q(name));
    let jpeg_json = q(&jpeg);
    let big = q(&base64::encode(&vec![b'x'; MAX_REMOTE_PICTURE_BYTES + 1]));
    let half = q(&base64::encode(&vec![b'x'; MAX_REMOTE_PICTURE_BYTES]));
    let many: Vec<String> = (0..=MAX_REMOTE_PICTURES)
        .map(|i| one(&format!("a{i}.jpg"), &jpeg_json))
        .collect();
    let list = |items: &[String]| format!("[{}]", items.join(","));
    // value, count (-1: refused)
    let rows: Vec<(&str, Value, i32)> = vec![
        ("none", Value::Undefined, 0),
        ("null", Value::Null, 0),
        ("empty list", j("[]"), 0),
        ("one", j(&list(&[one("Paragon żabki.jpg", &jpeg_json)])), 1),
        (
            "png upper case",
            j(&list(&[one("EKRAN.PNG", &jpeg_json)])),
            1,
        ),
        ("not a list", Value::from("x"), -1),
        ("no object", j(r#"["a.jpg"]"#), -1),
        ("no picture", j(&list(&[one("skrypt.sh", &jpeg_json)])), -1),
        ("no name", j(&list(&[one("", &jpeg_json)])), -1),
        ("no data", j(&list(&[one("a.jpg", r#""""#)])), -1),
        ("data no string", j(&list(&[one("a.jpg", "7")])), -1),
        ("not base64", j(&list(&[one("a.jpg", r#""!!!*""#)])), -1),
        ("too many", j(&list(&many)), -1),
        ("one too large", j(&list(&[one("a.jpg", &big)])), -1),
        (
            "two at the limit",
            j(&list(&[one("a.jpg", &half), one("b.jpg", &half)])),
            2,
        ),
        (
            "all too large",
            j(&list(&[
                one("a.jpg", &half),
                one("b.jpg", &half),
                one("c.jpg", &jpeg_json),
            ])),
            -1,
        ),
    ];
    for (name, value, count) in rows {
        let read = remote_pictures_from_json(&value);
        let got = read.as_ref().map_or(-1, |l| l.len() as i32);
        assert_eq!(got, count, "{name}");
        assert_eq!(read.is_ok(), count >= 0, "{name}");
    }
}

#[test]
fn pictures_round_trip() {
    let sent = vec![
        RemotePicture {
            name: s("Paragon żabki.jpg"),
            data: vec![0xff, 0xd8, 0xff, 0x00, 0x01],
        },
        RemotePicture {
            name: s("ekran.png"),
            data: b"\x89PNG".to_vec(),
        },
    ];
    assert_eq!(
        remote_pictures_from_json(&Value::Array(pictures_json(&sent))),
        Ok(sent.clone())
    );
    // A name's folders are dropped: only its file name is taken.
    let odd = j(&format!(
        r#"[{{"name":"../../.ssh/id.jpg","data":{}}},{{"name":"C:\\Users\\a.jpg","data":{}}}]"#,
        q(&base64::encode(b"x")),
        q(&base64::encode(b"y"))
    ));
    let read = remote_pictures_from_json(&odd).unwrap();
    assert_eq!(read[0].name, "id.jpg");
    assert_eq!(read[1].name, "a.jpg");
}

#[test]
fn send_with_pictures() {
    let host = FakeHost::new();
    let error: Slot<RemoteError> = slot();
    let pictures = vec![RemotePicture {
        name: s("zdjęcie.jpg"),
        data: vec![0xff, 0xd8],
    }];
    send_remote_chat(
        &*host,
        &base(),
        "bat_x",
        PATH,
        "Co tu widać?",
        SendMode::Queue,
        &pictures,
        err_sink(&error),
    );
    let p = host.take_first();
    assert_eq!(
        remote_pictures_from_json(p.body().value("pictures")),
        Ok(pictures.clone())
    );
    assert_eq!(p.body().value("mode").to_qstring(), "queue");
    (p.done)(json_response(200, &format!(r#"{{"path":{}}}"#, q(PATH))));
    assert!(!error.lock().unwrap().take().unwrap().failed());
    start_remote_thread(
        &*host,
        &base(),
        "bat_x",
        "brulion",
        "Jak na zdjęciu",
        "",
        "",
        "",
        &pictures,
        Box::new(|_, _| {}),
    );
    let p = host.take_first();
    assert_eq!(p.endpoint(), "chats/start");
    assert_eq!(
        remote_pictures_from_json(p.body().value("pictures")),
        Ok(pictures)
    );
}

#[test]
fn option_and_resume() {
    let host = FakeHost::new();
    let error: Slot<RemoteError> = slot();
    set_remote_chat_option(
        &*host,
        &base(),
        "bat_x",
        PATH,
        "model",
        "sonnet",
        err_sink(&error),
    );
    let mut p = host.take_first();
    assert_eq!(p.request.method, "POST");
    assert_eq!(p.endpoint(), "chats/option");
    assert_eq!(
        p.body(),
        jo(&format!(
            r#"{{"path":{},"option":"model","value":"sonnet"}}"#,
            q(PATH)
        ))
    );
    (p.done)(error_response(400, "bad_option", "No such option"));
    assert_eq!(error.lock().unwrap().take().unwrap().code, "bad_option");

    resume_remote_chat(&*host, &base(), "bat_x", PATH, err_sink(&error));
    p = host.take_first();
    assert_eq!(p.endpoint(), "chats/resume");
    assert_eq!(p.body(), jo(&format!(r#"{{"path":{}}}"#, q(PATH))));
    (p.done)(json_response(200, r#"{"resumed":true}"#));
    assert!(!error.lock().unwrap().take().unwrap().failed());
}
