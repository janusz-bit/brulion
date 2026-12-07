//! `tst_acp.cpp`: the Agent Client Protocol from the client's side, the agent played by the test.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use brulion_acp::{
    AUTH_REQUIRED, AuthMethod, Block, BlockKind, CLOSED_CODE, Capabilities, ClientEvent,
    ConfigOption, Connection, Diff, Failure, FailureKind, INVALID_PARAMS, Incoming,
    MAX_DETAIL_CHARS, MAX_INPUT_FIELDS, MAX_LINE_BYTES, METHOD_NOT_FOUND, SessionInfo, ToolCall,
    TurnInput, TurnState, Usage, Via, describe_input, read_options, read_permission,
};
use brulion_qtjson::{Object, Value};
use brulion_util::strings::utf16_len;
use common::{Agent, at, input, j, jo, prompt_text, q, s, test_clock};

fn notes_of(items: Vec<Incoming<usize>>, notes: &mut Vec<Object>, bad: &mut Vec<String>) {
    for item in items {
        match item {
            Incoming::Notification { params, .. } => notes.push(params),
            Incoming::Malformed(why) => bad.push(why),
            other => panic!("unexpected {other:?}"),
        }
    }
}

#[test]
fn lines() {
    let mut notes = Vec::new();
    let mut bad = Vec::new();
    let mut c: Connection<usize> = Connection::new(Box::new(|_| {}));
    // A message split over three reads, two in one, CRLF, a blank line, a bad one between.
    notes_of(
        c.receive(br#"{"jsonrpc":"2.0","method":"a","par"#),
        &mut notes,
        &mut bad,
    );
    notes_of(c.receive(br#"ams":{"n":1}}"#), &mut notes, &mut bad);
    assert!(notes.is_empty());
    notes_of(
        c.receive(
            b"\n{\"jsonrpc\":\"2.0\",\"method\":\"a\",\"params\":{\"n\":2}}\r\n\n{nie json}\n",
        ),
        &mut notes,
        &mut bad,
    );
    notes_of(
        c.receive(
            "{\"jsonrpc\":\"2.0\",\"method\":\"a\",\"params\":{\"n\":3,\"t\":\"żółć\"}}\n"
                .as_bytes(),
        ),
        &mut notes,
        &mut bad,
    );
    assert_eq!(notes.len(), 3);
    assert_eq!(notes[1].value("n").to_int(), 2);
    assert_eq!(notes[2].value("t").to_qstring(), "żółć");
    assert_eq!(bad.len(), 1);

    // A line too long is dropped to its end, the next one read.
    let huge = vec![b'x'; MAX_LINE_BYTES / 4];
    for _ in 0..5 {
        notes_of(c.receive(&huge), &mut notes, &mut bad);
    }
    notes_of(
        c.receive(b"x\n{\"jsonrpc\":\"2.0\",\"method\":\"a\",\"params\":{\"n\":4}}\n"),
        &mut notes,
        &mut bad,
    );
    assert_eq!(notes.len(), 4);
    assert_eq!(notes.last().unwrap().value("n").to_int(), 4);
    assert_eq!(bad.len(), 2);
    // An answer to no request.
    notes_of(
        c.receive(b"{\"jsonrpc\":\"2.0\",\"id\":99,\"result\":{}}\n"),
        &mut notes,
        &mut bad,
    );
    assert_eq!(bad.len(), 3);
}

#[test]
fn requests_and_close() {
    let out: Rc<RefCell<Vec<Vec<u8>>>> = Rc::default();
    let sink = Rc::clone(&out);
    let mut c: Connection<usize> = Connection::new(Box::new(move |line: &[u8]| {
        sink.borrow_mut().push(line.to_vec())
    }));
    c.request("x", &Object::new(), 7);
    assert_eq!(out.borrow().len(), 1);
    let sent = jo(std::str::from_utf8(&out.borrow()[0]).unwrap());
    assert_eq!(s(&sent, "jsonrpc"), "2.0");
    assert_eq!(s(&sent, "method"), "x");
    let closed = c.close("gone");
    assert_eq!(closed.len(), 1);
    assert_eq!(closed[0].0, 7);
    assert_eq!(closed[0].1.code, CLOSED_CODE);
    assert_eq!(closed[0].1.message, "gone");
    // A request of the other side without a handler: method not found.
    let items = c.receive(
        b"{\"jsonrpc\":\"2.0\",\"id\":\"r1\",\"method\":\"fs/read_text_file\",\"params\":{}}\n",
    );
    assert!(items.is_empty());
    let answer = jo(std::str::from_utf8(out.borrow().last().unwrap()).unwrap());
    assert_eq!(s(&answer, "id"), "r1");
    assert_eq!(at(&answer, "error.code").to_int(), METHOD_NOT_FOUND);
}

#[test]
fn turn() {
    let mut agent = Agent::with_version("0.25.0");
    let key = "AI/2026-11-20 Pytanie.md";

    assert!(
        agent
            .client
            .prompt(key, input("Kontekst i pytanie", "Pytanie"))
    );
    assert!(agent.client.running(key));
    assert!(!agent.client.prompt(key, input("x", "x"))); // (one turn at a time)
    // The handshake first, nothing more before its answer.
    assert_eq!(agent.sent().len(), 1);
    let init = agent.last("initialize");
    assert_eq!(at(&init, "params.protocolVersion").to_int(), 1);
    assert!(!at(&init, "params.clientCapabilities.fs.readTextFile").to_bool_or(true));
    assert!(!at(&init, "params.clientCapabilities.fs.writeTextFile").to_bool_or(true));
    assert!(!at(&init, "params.clientCapabilities.terminal").to_bool_or(true));
    assert_eq!(s(&init, "params.clientInfo.version"), "0.25.0");

    agent.initialize("");
    assert_eq!(agent.client.agent_name(), "Fake Agent");
    assert!(agent.client.takes_images());
    let create = agent.last("session/new");
    assert_eq!(s(&create, "params.cwd"), "/home/ala/Notatki");
    assert_eq!(s(&create, "params.mcpServers.0.name"), "brulion");
    assert_eq!(
        s(&create, "params.mcpServers.0.command"),
        "/usr/bin/brulion-cli"
    );
    assert_eq!(at(&create, "params.mcpServers.0.args").items().len(), 3);
    assert!(at(&create, "params.mcpServers.0.env").is_array());
    assert!(!agent.client.has_session(key));
    agent.new_session("s1");
    assert!(agent.client.has_session(key));
    assert_eq!(
        prompt_text(&agent.last("session/prompt"), 0),
        "Kontekst i pytanie"
    );
    assert_eq!(s(&agent.last("session/prompt"), "params.sessionId"), "s1");

    // The answer as it comes, a tool call in between, thoughts.
    agent.chunk_of("s1", "Myślę o tym…", "agent_thought_chunk");
    agent.chunk("s1", "Sprawdzę notatki.");
    agent.update(
        "s1",
        r#"{"sessionUpdate":"tool_call","toolCallId":"t1","title":"Read Dom.md","kind":"read","status":"pending"}"#,
    );
    assert_eq!(agent.status().last().unwrap().1, "Read Dom.md");
    agent.update(
        "s1",
        r#"{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed"}"#,
    );
    assert_eq!(agent.status().last().unwrap().1, "");
    agent.chunk("s1", "Jutro: zapłacić czynsz.");
    agent.chunk("other", "nie tej rozmowy"); // (an unknown session)
    let progress = agent.progress();
    assert_eq!(
        progress.last().unwrap().1,
        "Sprawdzę notatki.\n\nJutro: zapłacić czynsz."
    );
    assert_eq!(progress.last().unwrap().2, "Myślę o tym…");
    agent.end_turn("end_turn");
    let finished = agent.finished();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].0, key);
    assert_eq!(
        finished[0].1,
        "Sprawdzę notatki.\n\nJutro: zapłacić czynsz."
    );
    assert_eq!(finished[0].2, "end_turn");
    assert!(!agent.client.running(key));

    // The next turn: the same session, the next prompt.
    assert!(agent.client.prompt(key, input("Kontekst", "A pojutrze?")));
    assert_eq!(agent.count("session/new"), 1);
    assert_eq!(agent.count("initialize"), 1);
    assert_eq!(prompt_text(&agent.last("session/prompt"), 0), "A pojutrze?");
    agent.chunk("s1", "Nic.");
    agent.end_turn("max_tokens");
    let finished = agent.finished();
    assert_eq!(finished.len(), 2);
    assert_eq!(finished[1].1, "Nic."); // (the progress of the last turn not kept)
    assert!(agent.failed().is_empty());
}

const OPTIONS: &str = r#"[{"optionId":"allow","name":"Allow","kind":"allow_once"},
    {"optionId":"always","name":"Always allow","kind":"allow_always"},
    {"optionId":"reject","name":"Reject","kind":"reject_once"}]"#;

#[test]
fn permission() {
    let mut agent = Agent::new();
    let key = "k";
    agent.client.prompt(key, input("p", "p"));
    agent.initialize("");
    agent.new_session("s");
    agent.update(
        "s",
        r#"{"sessionUpdate":"tool_call","toolCallId":"w1","title":"Write Dom.md","status":"pending"}"#,
    );
    agent.write_text(&format!(
        r#"{{"id":"q1","method":"session/request_permission","params":{{"sessionId":"s",
            "toolCall":{{"toolCallId":"w1","content":[{{"type":"diff","path":"/home/ala/Notatki/Dom.md",
            "oldText":"- czynsz","newText":"- czynsz w piątek"}}]}},"options":{OPTIONS}}}}}"#
    ));
    let asked = agent.asked();
    assert_eq!(asked.len(), 1);
    let p = &asked[0].1;
    assert_eq!(p.title, "Write Dom.md"); // (the call's title from its tool_call)
    assert_eq!(
        p.diffs,
        vec![Diff {
            path: "/home/ala/Notatki/Dom.md".to_owned(),
            old_text: "- czynsz".to_owned(),
            new_text: "- czynsz w piątek".to_owned()
        }]
    );
    assert_eq!(p.details, "/home/ala/Notatki/Dom.md\n- czynsz w piątek");
    assert_eq!(p.options.len(), 3);
    assert_eq!(p.options[1].kind, "allow_always");
    // A second question waits behind the first.
    agent.write_text(&format!(
        r#"{{"id":7,"method":"session/request_permission","params":{{"sessionId":"s",
            "toolCall":{{"toolCallId":"x","title":"Run git status","rawInput":{{"command":"git status"}}}},
            "options":{OPTIONS}}}}}"#
    ));
    assert_eq!(agent.asked().len(), 1);
    agent.client.answer(key, "allow");
    let answer = agent.last_sent();
    assert_eq!(s(&answer, "id"), "q1");
    assert_eq!(s(&answer, "result.outcome.outcome"), "selected");
    assert_eq!(s(&answer, "result.outcome.optionId"), "allow");
    let asked = agent.asked();
    assert_eq!(asked.len(), 2);
    let second = &asked[1].1;
    assert_eq!(second.title, "Run git status");
    assert!(second.details.contains("\"command\": \"git status\""));
    // An option it did not offer: cancelled.
    agent.client.answer(key, "nonsense");
    let answer = agent.last_sent();
    assert_eq!(at(&answer, "id").to_int(), 7);
    assert_eq!(s(&answer, "result.outcome.outcome"), "cancelled");
    // A question of a session that runs no turn, or without options: cancelled at once.
    agent.write_text(
        r#"{"id":8,"method":"session/request_permission","params":{"sessionId":"s","toolCall":{},"options":[]}}"#,
    );
    assert_eq!(s(&agent.last_sent(), "result.outcome.outcome"), "cancelled");
    assert_eq!(agent.asked().len(), 2);
}

#[test]
fn read_permission_details() {
    // The input as JSON when there is no content; long details cut; options without a name.
    let long = "ż".repeat(MAX_DETAIL_CHARS * 2);
    let mut params = jo(&format!(
        r#"{{"toolCall":{{"toolCallId":"a","rawInput":{{"text":{}}}}},
            "options":[{{"optionId":"ok"}},{{"name":"no id"}}]}}"#,
        q(&long)
    ));
    let titles = [("a".to_owned(), "Edit Zakupy.md".to_owned())]
        .into_iter()
        .collect();
    let none = Default::default();
    let p = read_permission(&params, &titles, &none).expect("a question");
    assert_eq!(p.title, "Edit Zakupy.md");
    assert_eq!(utf16_len(&p.details), MAX_DETAIL_CHARS + 1);
    assert!(p.details.ends_with('…'));
    assert_eq!(p.options.len(), 1);
    assert_eq!(p.options[0].name, "ok");
    // Text content.
    params.insert(
        "toolCall",
        j(r#"{"content":[{"type":"content","content":{"type":"text","text":"rm -rf ~"}}]}"#),
    );
    let p = read_permission(&params, &Default::default(), &none).unwrap();
    assert_eq!(p.details, "rm -rf ~");
    assert_eq!(p.title, "");
}

#[test]
fn read_permission_plan_and_kind() {
    // Claude Code leaving its plan mode: the plan to approve, as the details too; the kind the turn
    // knows for the call when the request does not say it.
    let plan = "# Porządki w notatkach\n\n1. Połączyć „Zakupy” i „Lista”\n2. Usunąć duplikaty";
    let params = jo(&format!(
        r#"{{"toolCall":{{"toolCallId":"p1","title":"Ready to code?",
            "rawInput":{{"plan":{},"planFilePath":"/tmp/p.md"}}}},
            "options":[{{"optionId":"default","name":"Yes","kind":"allow_once"}},
                       {{"optionId":"plan","name":"No, keep planning","kind":"reject_once"}}]}}"#,
        q(plan)
    ));
    let kinds = [("p1".to_owned(), "switch_mode".to_owned())]
        .into_iter()
        .collect();
    let p = read_permission(&params, &Default::default(), &kinds).unwrap();
    assert_eq!(p.plan, plan);
    assert_eq!(p.details, plan);
    assert_eq!(p.kind, "switch_mode");
    // The request's own kind wins; no plan: none.
    let mut edit = params.clone();
    edit.insert(
        "toolCall",
        j(r#"{"toolCallId":"p1","kind":"edit","rawInput":{"plan":3}}"#),
    );
    let e = read_permission(&edit, &Default::default(), &kinds).unwrap();
    assert_eq!(e.kind, "edit");
    assert_eq!(e.plan, "");
}

#[test]
fn describe_input_rows() {
    struct Row {
        name: &'static str,
        input: Value,
        action: &'static str,
        description: &'static str,
        command: &'static str,
        fields: Vec<&'static str>,
    }
    let rows = vec![
        Row {
            name: "a command with its description",
            input: j(r#"{"command":"python3 -m unittest -q","description":"run the unit tests"}"#),
            action: "execute",
            description: "Run the unit tests",
            command: "python3 -m unittest -q",
            fields: vec![],
        },
        Row {
            name: "a command's words, quoted where needed",
            input: j(
                r#"{"command":["git","commit","-m","Zażółć gęślą"],"cwd":"/home/ola/projekt","timeout":120000}"#,
            ),
            action: "execute",
            description: "",
            command: "git commit -m 'Zażółć gęślą'",
            fields: vec!["Cwd: /home/ola/projekt", "Timeout: 120000"],
        },
        Row {
            name: "a script on one line",
            input: j(r#"{"cmd":"cd src\r\nmake -j4\n\nctest"}"#),
            action: "execute",
            description: "",
            command: "cd src ; make -j4 ; ctest",
            fields: vec![],
        },
        Row {
            name: "an edit: the file first, texts by their first line",
            input: j(
                r#"{"old_string":"    \"tsp\": 4.93,\n","new_string":"    \"tsp\": 4.93,\n    \"tbsp\": 14.79,\n","file_path":"/repo/pantry/units.py","replace_all":false}"#,
            ),
            action: "edit",
            description: "",
            command: "",
            fields: vec![
                "File path: /repo/pantry/units.py",
                "New string: \"tsp\": 4.93, …",
                "Old string: \"tsp\": 4.93,",
                "Replace all: no",
            ],
        },
        Row {
            name: "a read",
            input: j(r#"{"filePath":"Dom/Łódź.md"}"#),
            action: "read",
            description: "",
            command: "",
            fields: vec!["File path: Dom/Łódź.md"],
        },
        Row {
            name: "a fetch",
            input: j(r#"{"url":"https://example.org/żaba","prompt":"streść"}"#),
            action: "fetch",
            description: "",
            command: "",
            fields: vec!["Url: https://example.org/żaba", "Prompt: streść"],
        },
        Row {
            name: "a search, a list of words",
            input: j(r#"{"pattern":"TODO","globs":["*.cpp","*.h"]}"#),
            action: "search",
            description: "",
            command: "",
            fields: vec!["Pattern: TODO", "Globs: *.cpp, *.h"],
        },
        Row {
            name: "objects inside are left to Details",
            input: j(r#"{"options":{"a":1},"items":[{}]}"#),
            action: "",
            description: "",
            command: "",
            fields: vec![],
        },
        Row {
            name: "not an object",
            input: Value::from("rm -rf ~"),
            action: "",
            description: "",
            command: "",
            fields: vec![],
        },
        Row {
            name: "an empty command",
            input: j(r#"{"command":"  "}"#),
            action: "",
            description: "",
            command: "",
            fields: vec![],
        },
    ];
    for row in rows {
        let summary = describe_input(&row.input);
        assert_eq!(summary.action, row.action, "{}", row.name);
        assert_eq!(summary.description, row.description, "{}", row.name);
        assert_eq!(summary.command, row.command, "{}", row.name);
        let got: Vec<String> = summary
            .fields
            .iter()
            .map(|(name, value)| format!("{name}: {value}").trim().to_owned())
            .collect();
        assert_eq!(got, row.fields, "{}", row.name);
    }
}

#[test]
fn describe_input_capped() {
    // At most MAX_INPUT_FIELDS fields; a long value cut.
    let mut many = Object::new();
    for i in 0..20 {
        many.insert(format!("k{i:02}"), "ż".repeat(500));
    }
    let s = describe_input(&Value::Object(many));
    assert_eq!(s.fields.len(), MAX_INPUT_FIELDS);
    assert_eq!(utf16_len(&s.fields[0].1), 201);
    assert!(s.fields[0].1.ends_with('…'));
}

#[test]
fn tool_call_paths() {
    // The files a call works on: its locations and its diffs' paths, each once.
    let mut state = TurnState::default();
    state.apply(&jo(
        r#"{"sessionUpdate":"tool_call","toolCallId":"t","title":"Edit Dom.md","kind":"edit","status":"pending",
            "locations":[{"path":"/n/Dom.md","line":3}]}"#,
    ));
    state.apply(&jo(
        r#"{"sessionUpdate":"tool_call_update","toolCallId":"t","status":"completed",
            "content":[{"type":"diff","path":"/n/Dom.md","oldText":"a","newText":"b"},
                       {"type":"diff","path":"/n/Ogród.md","newText":"ż"}]}"#,
    ));
    assert_eq!(state.tools.len(), 1);
    assert_eq!(state.tools[0].paths, vec!["/n/Dom.md", "/n/Ogród.md"]);
    assert_eq!(state.tools[0].status, "completed");
}

#[test]
fn cancel() {
    let mut agent = Agent::new();
    let key = "k";
    agent.client.prompt(key, input("p", "p"));
    agent.initialize("");
    agent.new_session("s");
    let first = agent.last("session/prompt");
    agent.write_text(
        r#"{"id":"q","method":"session/request_permission","params":{"sessionId":"s",
            "toolCall":{"title":"Write"},"options":[{"optionId":"a"}]}}"#,
    );
    agent.client.cancel(key);
    assert!(!agent.client.running(key));
    // Its question answered "cancelled", then session/cancel.
    let sent = agent.sent();
    let answer = &sent[sent.len() - 2];
    assert_eq!(s(answer, "id"), "q");
    assert_eq!(s(answer, "result.outcome.outcome"), "cancelled");
    assert_eq!(s(sent.last().unwrap(), "method"), "session/cancel");
    assert_eq!(s(sent.last().unwrap(), "params.sessionId"), "s");
    // What it still says is not heard; a turn sent meanwhile waits for the cancelled one.
    agent.chunk("s", "jeszcze");
    assert_eq!(agent.progress().len(), 0);
    assert!(agent.client.prompt(key, input("p", "Drugie pytanie")));
    assert_eq!(agent.count("session/prompt"), 1);
    agent.reply(&first, j(r#"{"stopReason":"cancelled"}"#));
    assert_eq!(agent.finished().len(), 0);
    assert_eq!(agent.failed().len(), 0);
    assert_eq!(agent.count("session/prompt"), 2);
    assert_eq!(
        prompt_text(&agent.last("session/prompt"), 0),
        "Drugie pytanie"
    );
    agent.chunk("s", "Odpowiedź");
    agent.end_turn("end_turn");
    let finished = agent.finished();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].1, "Odpowiedź");

    // Cancelled before the handshake answered: nothing is asked of the agent for it.
    let mut other = Agent::new();
    other.client.prompt(key, input("p", "p"));
    other.client.cancel(key);
    other.initialize("");
    assert_eq!(other.count("session/new"), 0);
    // Cancelled while its session is made: kept for the next turn, no prompt.
    other.client.prompt(key, input("p", "p"));
    other.client.cancel(key);
    other.new_session("z");
    assert_eq!(other.count("session/prompt"), 0);
    assert!(other.client.has_session(key));
    assert_eq!(other.failed().len(), 0);
}

#[test]
fn sign_in() {
    let mut agent = Agent::new();
    let key = "k";
    agent.client.prompt(key, input("p", "p"));
    agent.initialize(
        r#"{"authMethods":[{"id":"oauth","name":"Log in with Google","description":"Opens the browser"},
            {"id":"login","name":"Claude login","type":"terminal","args":["/login"]},{"name":"no id"}]}"#,
    );
    let request = agent.last("session/new");
    agent.reply_error(&request, AUTH_REQUIRED, "Authentication required");
    let auth: Vec<(Vec<AuthMethod>, String)> = agent
        .events()
        .iter()
        .filter_map(|e| match e {
            ClientEvent::AuthRequired {
                methods, message, ..
            } => Some((methods.clone(), message.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(auth.len(), 1);
    let methods = &auth[0].0;
    assert_eq!(methods.len(), 2);
    assert_eq!(methods[0].description, "Opens the browser");
    assert!(!methods[0].terminal);
    assert!(methods[1].terminal);
    assert_eq!(methods[1].args, vec!["/login"]);
    assert_eq!(auth[0].1, "Authentication required");
    assert!(agent.client.running(key));
    agent.client.authenticate(key, "oauth");
    assert_eq!(s(&agent.last("authenticate"), "params.methodId"), "oauth");
    let request = agent.last("authenticate");
    agent.reply(&request, j("{}"));
    assert_eq!(agent.count("session/new"), 2);
    agent.new_session("s");
    agent.chunk("s", "Zalogowano.");
    agent.end_turn("end_turn");
    assert_eq!(agent.finished().len(), 1);
}

fn input_pp() -> TurnInput {
    input("p", "p")
}

#[test]
fn failures() {
    // Another version of the protocol: every turn fails, now and later.
    {
        let mut agent = Agent::new();
        agent.client.prompt("a", input_pp());
        agent.client.prompt("b", input_pp());
        agent.initialize(r#"{"protocolVersion":2}"#);
        let failed = agent.failed();
        assert_eq!(failed.len(), 2);
        assert_eq!(
            failed[0].1,
            Failure {
                kind: FailureKind::Version,
                detail: "2".to_owned()
            }
        );
        agent.client.prompt("a", input_pp());
        assert_eq!(agent.failed().len(), 3);
        assert_eq!(agent.count("session/new"), 0);
    }
    // A refusal, an empty answer, an error.
    {
        let mut agent = Agent::new();
        agent.client.prompt("a", input_pp());
        agent.initialize("");
        agent.new_session("s");
        agent.end_turn("refusal");
        assert_eq!(agent.failed().last().unwrap().1.kind, FailureKind::Refusal);
        agent.client.prompt("a", input_pp());
        agent.end_turn("max_turn_requests");
        assert_eq!(
            agent.failed().last().unwrap().1,
            Failure {
                kind: FailureKind::Empty,
                detail: "max_turn_requests".to_owned()
            }
        );
        agent.client.prompt("a", input_pp());
        let request = agent.last("session/prompt");
        agent.reply_error(&request, -32603, "Internal error: limit reached");
        assert_eq!(
            agent.failed().last().unwrap().1,
            Failure {
                kind: FailureKind::Error,
                detail: "Internal error: limit reached".to_owned()
            }
        );
        // A session/new without a session id.
        agent.client.prompt("b", input_pp());
        let request = agent.last("session/new");
        agent.reply(&request, j("{}"));
        assert_eq!(
            agent.failed().last().unwrap().1.kind,
            FailureKind::Malformed
        );
        assert_eq!(agent.failed().len(), 4);
    }
    // The agent went away: the running turns fail, and every later one.
    {
        let mut agent = Agent::new();
        agent.client.prompt("a", input_pp());
        agent.initialize("");
        agent.new_session("s");
        agent.client.closed("exit code 1: npx: command not found");
        let failed = agent.failed();
        assert_eq!(failed.len(), 1);
        assert_eq!(
            failed[0].1,
            Failure {
                kind: FailureKind::Closed,
                detail: "exit code 1: npx: command not found".to_owned()
            }
        );
        assert!(!agent.client.has_session("a"));
        assert!(!agent.client.running("a"));
        agent.client.prompt("a", input_pp());
        assert_eq!(agent.failed().len(), 2);
    }
    // Gone before the handshake answered.
    {
        let mut agent = Agent::new();
        agent.client.prompt("a", input_pp());
        agent.client.closed("no such program");
        let failed = agent.failed();
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].1.kind, FailureKind::Closed);
    }
}

#[test]
fn agent_requests() {
    let mut agent = Agent::new();
    agent.client.prompt("a", input_pp());
    agent.initialize("");
    agent.write_text(
        r#"{"id":5,"method":"fs/write_text_file","params":{"path":"/etc/passwd","content":"x"}}"#,
    );
    assert_eq!(at(&agent.last_sent(), "id").to_int(), 5);
    assert_eq!(
        at(&agent.last_sent(), "error.code").to_int(),
        METHOD_NOT_FOUND
    );
    agent.write_text(r#"{"id":6,"method":"terminal/create","params":{}}"#);
    assert_eq!(
        at(&agent.last_sent(), "error.code").to_int(),
        METHOD_NOT_FOUND
    );
}

#[test]
fn side_by_side() {
    let mut agent = Agent::new();
    agent.client.prompt("a", input("pa", "pa"));
    agent.client.prompt("b", input("pb", "pb"));
    agent.initialize("");
    assert_eq!(agent.count("session/new"), 2);
    let created: Vec<Object> = agent
        .sent()
        .into_iter()
        .filter(|o| s(o, "method") == "session/new")
        .collect();
    agent.reply(&created[1], j(r#"{"sessionId":"s2"}"#));
    agent.reply(&created[0], j(r#"{"sessionId":"s1"}"#));
    // Each session's prompt is its conversation's; what each session says goes to its turn.
    let prompts: Vec<Object> = agent
        .sent()
        .into_iter()
        .filter(|o| s(o, "method") == "session/prompt")
        .collect();
    assert_eq!(prompts.len(), 2);
    let by = |session: &str| {
        prompts
            .iter()
            .find(|o| s(o, "params.sessionId") == session)
            .unwrap()
            .clone()
    };
    let first = if prompt_text(&by("s1"), 0) == "pa" {
        "a"
    } else {
        "b"
    };
    let second = if first == "a" { "b" } else { "a" };
    assert_eq!(prompt_text(&by("s2"), 0), format!("p{second}"));
    agent.chunk("s1", &format!("Odpowiedź {first}"));
    agent.chunk("s2", &format!("Odpowiedź {second}"));
    agent.reply(&by("s2"), j(r#"{"stopReason":"end_turn"}"#));
    agent.reply(&by("s1"), j(r#"{"stopReason":"end_turn"}"#));
    let finished = agent.finished();
    assert_eq!(finished.len(), 2);
    assert_eq!(finished[0].0, second);
    assert_eq!(finished[0].1, format!("Odpowiedź {second}"));
    assert_eq!(finished[1].0, first);
    assert_eq!(finished[1].1, format!("Odpowiedź {first}"));
}

#[test]
fn options() {
    // configOptions (a flat list and groups, a bool), the older modes and models as options of
    // their own — only where no option of their kind came.
    let result = jo(r#"{"sessionId":"s","configOptions":[
            {"id":"model","name":"Model","category":"model","type":"select","currentValue":"sonnet",
             "options":[{"value":"sonnet","name":"Sonnet 5.5"},
                        {"name":"Większe","options":[{"value":"opus","name":"Opus 5.5","description":"Najlepszy"}]}]},
            {"id":"fast","name":"Fast","type":"boolean","currentValue":true},
            {"id":"odd","type":"slider"},
            {"name":"no id","type":"select"}],
          "modes":{"currentModeId":"ask","availableModes":[{"id":"ask","name":"Ask"},{"id":"code","name":"Code"}]},
          "models":{"currentModelId":"x","availableModels":[{"modelId":"x"}]}}"#);
    let options = read_options(&result);
    assert_eq!(options.len(), 3); // model, fast, the modes (the models: a model option is there)
    assert_eq!(options[0].choices.len(), 2);
    assert_eq!(options[0].choices[1].group, "Większe");
    assert_eq!(options[0].current_name(), "Sonnet 5.5");
    assert!(options[1].boolean);
    assert_eq!(options[1].current, Value::Bool(true));
    assert_eq!(options[2].via, Via::Mode);
    assert_eq!(options[2].id, "mode");
    assert_eq!(options[2].current_name(), "Ask");
    // Kept as JSON and read back.
    for o in &options {
        assert_eq!(ConfigOption::from_json(&o.to_json()), Some(o.clone()));
    }
    // Only models: an option of their own.
    let mut only = Object::new();
    only.insert("models", result.value("models").clone());
    let models = read_options(&only);
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].via, Via::Model);
    assert_eq!(models[0].choices[0].name, "x");
}

const CONFIG_OPTIONS: &str = r#"[{"id":"model","category":"model","type":"select","currentValue":"sonnet",
    "options":[{"value":"sonnet"},{"value":"opus"}]},
    {"id":"fast","type":"boolean","currentValue":true}]"#;

#[test]
fn options_set() {
    let mut agent = Agent::new();
    let key = "k";
    let mut turn = input("p", "p");
    turn.config.insert("model".to_owned(), Value::from("opus"));
    turn.config.insert("mode".to_owned(), Value::from("code"));
    turn.config.insert("missing".to_owned(), Value::from("x")); // (no such option: left out)
    agent.client.set_option(key, "fast", Value::Bool(false)); // (before the session: set when it comes)
    agent.client.prompt(key, turn);
    agent.initialize("");
    let request = agent.last("session/new");
    agent.reply(
        &request,
        j(&format!(
            r#"{{"sessionId":"s","configOptions":{CONFIG_OPTIONS},
                "modes":{{"currentModeId":"ask","availableModes":[{{"id":"ask"}},{{"id":"code"}}]}}}}"#
        )),
    );
    let started: Vec<bool> = agent
        .events()
        .iter()
        .filter_map(|e| match e {
            ClientEvent::SessionStarted { resumed, .. } => Some(*resumed),
            _ => None,
        })
        .collect();
    assert_eq!(started, vec![false]);
    assert_eq!(agent.client.session(key).options.len(), 3);
    // One option at a time, the prompt after the last.
    let mut sets: Vec<String> = Vec::new();
    for _ in 0..3 {
        assert_eq!(agent.count("session/prompt"), 0);
        let last = agent.last_sent();
        let method = s(&last, "method");
        if method == "session/set_mode" {
            sets.push(format!("mode={}", s(&last, "params.modeId")));
            agent.reply(&last, j("{}"));
        } else {
            assert_eq!(method, "session/set_config_option");
            let id = s(&last, "params.configId");
            if id == "fast" {
                assert_eq!(s(&last, "params.type"), "boolean");
                sets.push(format!(
                    "fast={}",
                    if at(&last, "params.value").to_bool() {
                        "on"
                    } else {
                        "off"
                    }
                ));
            } else {
                sets.push(format!("{id}={}", s(&last, "params.value")));
            }
            agent.reply(
                &last,
                j(&format!(r#"{{"configOptions":{CONFIG_OPTIONS}}}"#)),
            );
        }
    }
    sets.sort();
    assert_eq!(sets, vec!["fast=off", "mode=code", "model=opus"]);
    assert_eq!(agent.count("session/prompt"), 1);
    let changed = agent.count_events(|e| matches!(e, ClientEvent::SessionChanged { .. }));
    assert!(changed >= 3);
    // The mode set locally (set_mode answers nothing), an update from the agent.
    let now = agent.client.session(key).options;
    let mode = now.iter().find(|o| o.id == "mode").unwrap();
    assert_eq!(mode.current, Value::from("code"));
    agent.update(
        "s",
        r#"{"sessionUpdate":"current_mode_update","currentModeId":"ask"}"#,
    );
    assert_eq!(
        agent.client.session(key).options.last().unwrap().current,
        Value::from("ask")
    );
    // While the turn runs: at once.
    assert!(agent.client.set_option(key, "model", Value::from("opus"))); // (its reply above said "sonnet")
    assert_eq!(s(&agent.last_sent(), "method"), "session/set_config_option");
    assert!(!agent.client.set_option(key, "nonsense", Value::from("x")));
}

#[test]
fn resume() {
    // session/resume of an earlier run's session: no first prompt, no session/new.
    {
        let mut agent = Agent::new();
        let mut turn = input("Kontekst", "Dalej");
        turn.resume = "old".to_owned();
        agent.client.prompt("k", turn);
        agent.initialize(
            r#"{"agentCapabilities":{"loadSession":true,"sessionCapabilities":{"resume":{}}}}"#,
        );
        assert!(agent.client.resumes());
        let resume = agent.last("session/resume");
        assert_eq!(s(&resume, "params.sessionId"), "old");
        assert_eq!(s(&resume, "params.cwd"), "/home/ala/Notatki");
        agent.reply(&resume, j("{}"));
        let started: Vec<(String, bool)> = agent
            .events()
            .iter()
            .filter_map(|e| match e {
                ClientEvent::SessionStarted {
                    session_id,
                    resumed,
                    ..
                } => Some((session_id.clone(), *resumed)),
                _ => None,
            })
            .collect();
        assert_eq!(started[0], ("old".to_owned(), true));
        assert_eq!(prompt_text(&agent.last("session/prompt"), 0), "Dalej");
        assert_eq!(agent.count("session/new"), 0);
    }
    // Only session/load: its replay is not heard; a load that fails: a new session, the first prompt.
    {
        let mut agent = Agent::new();
        let mut turn = input("Kontekst", "Dalej");
        turn.resume = "old".to_owned();
        agent.client.prompt("k", turn);
        agent.initialize(r#"{"agentCapabilities":{"loadSession":true}}"#);
        let load = agent.last("session/load");
        assert!(!load.is_empty());
        agent.reply_error(&load, -32603, "No such session");
        agent.new_session("fresh");
        assert_eq!(prompt_text(&agent.last("session/prompt"), 0), "Kontekst");
        assert_eq!(agent.progress().len(), 0);
    }
    // An agent that resumes nothing: the id is not sent.
    {
        let mut agent = Agent::new();
        let mut turn = input("Kontekst", "Dalej");
        turn.resume = "old".to_owned();
        agent.client.prompt("k", turn);
        agent.initialize("");
        assert!(at(&agent.last("session/new"), "params.sessionId").is_undefined());
    }
}

#[test]
fn session_and_activity() {
    let mut agent = Agent::new();
    let key = "k";
    agent.client.prompt(key, input("p", "p"));
    agent.initialize("");
    agent.new_session("s");
    agent.update(
        "s",
        r#"{"sessionUpdate":"available_commands_update","availableCommands":[
            {"name":"review","description":"Przejrzyj zmiany"},
            {"name":"/plan","input":{"hint":"czego dotyczy"}},{"name":"zły zapis"}]}"#,
    );
    agent.update(
        "s",
        r#"{"sessionUpdate":"usage_update","used":42552,"size":1000000,"cost":{"amount":0.21,"currency":"USD"}}"#,
    );
    agent.update(
        "s",
        r#"{"sessionUpdate":"session_info_update","title":"Czynsz"}"#,
    );
    let changed = agent.count_events(|e| matches!(e, ClientEvent::SessionChanged { .. }));
    assert_eq!(changed, 4); // (the session's start, then three)
    let info: SessionInfo = agent.client.session(key);
    assert_eq!(info.commands.len(), 2);
    assert_eq!(info.commands[1].name, "plan");
    assert_eq!(info.commands[1].hint, "czego dotyczy");
    assert_eq!(
        info.usage,
        Usage {
            used: 42552,
            size: 1_000_000,
            cost: 0.21,
            currency: "USD".to_owned()
        }
    );
    assert_eq!(info.title, "Czynsz");

    // A plan, tool calls with their output, messages with their ids.
    agent.update(
        "s",
        r#"{"sessionUpdate":"plan","entries":[{"content":"Przeczytać Dom.md","status":"completed"},
            {"content":"Dopisać mleko","status":"in_progress"}]}"#,
    );
    assert_eq!(agent.client.turn(key).unwrap().plan.len(), 2);
    assert_eq!(
        agent.client.turn(key).unwrap().plan[1].status,
        "in_progress"
    );
    agent.update(
        "s",
        r#"{"sessionUpdate":"agent_message_chunk","messageId":"m1","content":{"type":"text","text":"Najpierw."}}"#,
    );
    agent.update(
        "s",
        r#"{"sessionUpdate":"tool_call","toolCallId":"t","title":"Terminal","kind":"execute","status":"pending",
            "content":[{"type":"terminal","terminalId":"term-1"}]}"#,
    );
    agent.update(
        "s",
        r#"{"sessionUpdate":"tool_call_update","toolCallId":"t","title":"ls -la","status":"completed",
            "content":[{"type":"content","content":{"type":"text","text":"Dom.md\nŻółw.md"}}]}"#,
    );
    let call = agent.client.turn(key).unwrap().tools[0].clone();
    assert_eq!(
        call,
        ToolCall {
            id: "t".to_owned(),
            title: "ls -la".to_owned(),
            kind: "execute".to_owned(),
            status: "completed".to_owned(),
            terminal: "term-1".to_owned(),
            output: "Dom.md\nŻółw.md".to_owned(),
            ..ToolCall::default()
        }
    );
    agent.update(
        "s",
        r#"{"sessionUpdate":"tool_call","toolCallId":"e","title":"Edit Dom.md",
            "content":[{"type":"diff","path":"Dom.md","oldText":"a","newText":"b"}]}"#,
    );
    let last = agent
        .client
        .turn(key)
        .unwrap()
        .tools
        .last()
        .unwrap()
        .clone();
    assert_eq!(
        last.diff,
        Some(Diff {
            path: "Dom.md".to_owned(),
            old_text: "a".to_owned(),
            new_text: "b".to_owned()
        })
    );
    assert_eq!(last.output, "Dom.md");
    agent.update(
        "s",
        r#"{"sessionUpdate":"agent_message_chunk","messageId":"m2","content":{"type":"text","text":"Potem."}}"#,
    );
    agent.update(
        "s",
        r#"{"sessionUpdate":"agent_message_chunk","messageId":"m3","content":{"type":"text","text":"Koniec."}}"#,
    );
    assert_eq!(
        agent.client.turn(key).unwrap().text,
        "Najpierw.\n\nPotem.\n\nKoniec."
    );
    let activity = agent.count_events(|e| matches!(e, ClientEvent::ActivityChanged { .. }));
    assert!(activity >= 3);
    agent.end_turn("end_turn");
    assert_eq!(agent.finished().len(), 1);
    assert!(agent.client.turn(key).is_none());

    // A turn of tool calls only ends without words; one with neither fails.
    agent.client.prompt(key, input("p", "p"));
    agent.update(
        "s",
        r#"{"sessionUpdate":"tool_call","toolCallId":"w","title":"Write Dom.md"}"#,
    );
    agent.end_turn("end_turn");
    let finished = agent.finished();
    assert_eq!(finished.len(), 2);
    assert_eq!(finished[1].1, "");
    assert_eq!(agent.failed().len(), 0);
}

#[test]
fn files_and_terminals() {
    let mut agent = Agent::new();
    agent.client.set_capabilities(Capabilities {
        files: true,
        terminals: true,
    });
    agent.client.set_handler(true);
    agent.client.prompt("k", input("p", "p"));
    let init = agent.last("initialize");
    assert!(at(&init, "params.clientCapabilities.fs.readTextFile").to_bool());
    assert!(at(&init, "params.clientCapabilities.fs.writeTextFile").to_bool());
    assert!(at(&init, "params.clientCapabilities.terminal").to_bool());
    agent.initialize("");
    agent.new_session("s");
    // The handler of the C++ answers at once: here the app takes the request from the events.
    let mut handled: Vec<Vec<String>> = Vec::new();
    let serve = |agent: &mut Agent, handled: &mut Vec<Vec<String>>| {
        let requests: Vec<ClientEvent> = agent
            .client
            .take_events()
            .into_iter()
            .filter(|e| matches!(e, ClientEvent::Request { .. }))
            .collect();
        for e in requests {
            if let ClientEvent::Request {
                key,
                id,
                method,
                params,
            } = e
            {
                handled.push(vec![key, method, params.value("path").to_qstring()]);
                agent
                    .client
                    .respond(&id, &j(r#"{"content":"- [ ] czynsz"}"#));
            }
        }
    };
    agent.write_text(
        r#"{"id":10,"method":"fs/read_text_file","params":{"sessionId":"s","path":"/home/ala/Notatki/Dom.md"}}"#,
    );
    serve(&mut agent, &mut handled);
    assert_eq!(handled.len(), 1);
    assert_eq!(
        handled[0],
        vec!["k", "fs/read_text_file", "/home/ala/Notatki/Dom.md"]
    );
    assert_eq!(s(&agent.last_sent(), "result.content"), "- [ ] czynsz");
    // Of a session it does not know: refused, not handed on.
    agent.write_text(
        r#"{"id":11,"method":"terminal/create","params":{"sessionId":"obcy","command":"ls"}}"#,
    );
    serve(&mut agent, &mut handled);
    assert_eq!(handled.len(), 1);
    assert_eq!(
        at(&agent.last_sent(), "error.code").to_int(),
        INVALID_PARAMS
    );
    agent.write_text(
        r#"{"id":12,"method":"terminal/create","params":{"sessionId":"s","command":"ls"}}"#,
    );
    serve(&mut agent, &mut handled);
    assert_eq!(handled.len(), 2);
}

#[test]
fn prompt_blocks() {
    // Pictures and embedded text as the agent takes them, else as links to their files.
    let mut agent = Agent::new();
    let prompt = vec![
        Block::image(b"jpg", "image/jpeg", "file:///n/a.jpg", "a.jpg"),
        Block::resource("file:///n/Dom.md", "Dom.md", "- czynsz", "text/markdown"),
    ];
    let turn = TurnInput {
        cwd: "/n".to_owned(),
        prompt: prompt.clone(),
        ..TurnInput::default()
    };
    agent.client.prompt("k", turn);
    agent.initialize(
        r#"{"agentCapabilities":{"promptCapabilities":{"image":false,"embeddedContext":false}}}"#,
    );
    agent.new_session("s");
    let request = agent.last("session/prompt");
    assert_eq!(s(&request, "params.prompt.0.type"), "resource_link");
    assert_eq!(s(&request, "params.prompt.0.uri"), "file:///n/a.jpg");
    assert_eq!(s(&request, "params.prompt.1.type"), "resource_link");
    let embedded = prompt[1].to_json(true, true);
    assert_eq!(embedded.value("type").to_qstring(), "resource");
    assert_eq!(at(&embedded, "resource.text").to_qstring(), "- czynsz");
    assert_eq!(
        prompt[0].to_json(true, true).value("type").to_qstring(),
        "image"
    );
}

#[test]
fn open_forget_rename() {
    let mut agent = Agent::new();
    assert!(agent.client.open("k", input_pp()));
    assert!(!agent.client.running("k"));
    agent.initialize("");
    agent.new_session("s");
    let opened = agent.count_events(|e| matches!(e, ClientEvent::Opened { .. }));
    assert_eq!(opened, 1);
    assert_eq!(agent.count("session/prompt"), 0);
    assert!(agent.client.has_session("k"));
    // A prompt while open() makes its session takes it over.
    assert!(agent.client.open("j", input_pp()));
    assert!(agent.client.prompt("j", input("pierwszy", "p")));
    agent.new_session("t");
    assert_eq!(prompt_text(&agent.last("session/prompt"), 0), "pierwszy");
    let opened = agent.count_events(|e| matches!(e, ClientEvent::Opened { .. }));
    assert_eq!(opened, 1);
    // Renamed: the session goes along; forgotten: a new one next time.
    agent.client.rename("k", "k2");
    assert!(!agent.client.has_session("k"));
    assert_eq!(agent.client.session_id("k2"), "s");
    assert_eq!(agent.client.key_of("s"), "k2");
    agent.client.forget("k2");
    assert!(!agent.client.has_session("k2"));
    agent.client.forget("j"); // (a turn runs: kept)
    assert!(agent.client.has_session("j"));
    // Closed (the conversation deleted): its turn cancelled, session/close where the agent closes.
    agent.client.close("j");
    assert_eq!(s(&agent.last_sent(), "method"), "session/cancel"); // (no close offered)
    assert!(!agent.client.has_session("j"));
    agent.end_turn("cancelled");
    assert_eq!(agent.failed().len(), 0);
    let mut closing = Agent::new();
    closing.client.open("k", input_pp());
    closing.initialize(r#"{"agentCapabilities":{"sessionCapabilities":{"close":{}}}}"#);
    closing.new_session("z");
    closing.client.close("k");
    assert_eq!(s(&closing.last("session/close"), "params.sessionId"), "z");
}

// A conversation renamed while its stopped turn's answer is still on its way: the answer ends the
// session's turn under the new name, and the turn sent meanwhile goes on in that session.
#[test]
fn renamed_while_stopped_turn_on_its_way() {
    let mut agent = Agent::new();
    let before = "AI/2026-11-24 Zakupy na środę";
    let after = "AI/2026-11-24 Zakupy na piątek";
    assert!(agent.client.prompt(before, input("pierwsze pytanie", "p")));
    agent.initialize("");
    agent.new_session("s");
    let stopped = agent.last("session/prompt");
    agent.client.cancel(before);
    assert_eq!(s(&agent.last("session/cancel"), "params.sessionId"), "s");
    agent.client.rename(before, after);
    assert!(!agent.client.has_session(before));
    assert_eq!(agent.client.key_of("s"), after);
    // A turn sent meanwhile waits for the stopped one to end …
    assert!(
        agent
            .client
            .prompt(after, input("pierwsze pytanie", "drugie pytanie"))
    );
    assert_eq!(agent.count("session/prompt"), 1);
    agent.chunk("s", "Jeszcze piszę o środzie"); // (said after the cancel: not heard)
    agent.reply(&stopped, j(r#"{"stopReason":"cancelled"}"#));
    // … then goes on in the same session, under the conversation's new name.
    assert_eq!(agent.count("session/new"), 1);
    assert_eq!(agent.count("session/prompt"), 2);
    let next = agent.last("session/prompt");
    assert_eq!(s(&next, "params.sessionId"), "s");
    assert_eq!(prompt_text(&next, 0), "drugie pytanie");
    assert!(agent.client.running(after));
    agent.chunk("s", "Piątek: chleb, mleko");
    agent.reply(&next, j(r#"{"stopReason":"end_turn"}"#));
    assert_eq!(agent.failed().len(), 0);
    let finished = agent.finished();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].0, after);
    assert_eq!(finished[0].1, "Piątek: chleb, mleko");
    assert!(!agent.client.running(after));
}

// A session's option set, the conversation renamed before the agent answered: the turn goes on
// under the new name (the option's answer finds its session).
#[test]
fn renamed_while_option_on_its_way() {
    let mut agent = Agent::new();
    let mut turn = input("pytanie", "p");
    turn.config.insert("model".to_owned(), Value::from("opus"));
    assert!(agent.client.prompt("a", turn));
    agent.initialize("");
    let request = agent.last("session/new");
    agent.reply(
        &request,
        j(
            r#"{"sessionId":"s","configOptions":[{"id":"model","name":"Model","type":"select",
            "currentValue":"sonnet","options":[{"value":"sonnet","name":"Sonnet"},
            {"value":"opus","name":"Opus"}]}]}"#,
        ),
    );
    let set = agent.last("session/set_config_option");
    assert!(!set.is_empty());
    assert_eq!(agent.count("session/prompt"), 0);
    // (a turn's session moves along only through WorkspaceAgents' wait; here directly)
    agent.client.rename("a", "b");
    agent.reply(&set, j("{}"));
    assert_eq!(agent.count("session/prompt"), 1);
    assert_eq!(
        agent.client.session("b").options[0].current.to_qstring(),
        "opus"
    );
    agent.chunk("s", "Gotowe");
    agent.end_turn("end_turn");
    let finished = agent.finished();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].0, "b");
}

// A conversation closed and asked again before the old turn's answer came: that answer is not taken
// for the new session's.
#[test]
fn closed_and_asked_again() {
    let mut agent = Agent::new();
    assert!(agent.client.prompt("k", input("stare", "p")));
    agent.initialize("");
    agent.new_session("s");
    let old = agent.last("session/prompt");
    agent.client.close("k");
    assert!(agent.client.prompt("k", input("nowe", "p")));
    assert_eq!(agent.count("session/new"), 2);
    let made = agent.last("session/new");
    agent.reply(&old, j(r#"{"stopReason":"end_turn"}"#)); // (the closed session's)
    assert_eq!(agent.finished().len(), 0);
    assert_eq!(agent.failed().len(), 0);
    agent.reply(&made, j(r#"{"sessionId":"t"}"#));
    assert_eq!(prompt_text(&agent.last("session/prompt"), 0), "nowe");
    agent.chunk("t", "Nowa odpowiedź");
    agent.end_turn("end_turn");
    let finished = agent.finished();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].1, "Nowa odpowiedź");
}

#[test]
fn blocks() {
    assert_eq!(
        Block::text_block("Cześć").to_json(true, true),
        jo(r#"{"type":"text","text":"Cześć"}"#)
    );
    assert_eq!(
        Block::link("file:///home/ala/Notatki/Dom.md", "Dom.md", "text/markdown")
            .to_json(true, true),
        jo(
            r#"{"type":"resource_link","uri":"file:///home/ala/Notatki/Dom.md","name":"Dom.md",
            "mimeType":"text/markdown"}"#
        )
    );
    assert!(
        !Block::link("file:///a", "a", "")
            .to_json(true, true)
            .contains_key("mimeType")
    );
    let image = Block::image(&[0xff, 0xd8, 0xff], "image/jpeg", "", "").to_json(true, true);
    assert_eq!(image.value("type").to_qstring(), "image");
    assert_eq!(image.value("data").to_qstring(), "/9j/");
    assert_eq!(image.value("mimeType").to_qstring(), "image/jpeg");
    assert_eq!(Block::text_block("").kind, BlockKind::Text);
}

#[test]
fn turn_state() {
    // Non-text chunks, a status that changes with its call's title, a call in progress after
    // another one ended.
    let mut st = TurnState::default();
    assert_eq!(
        st.apply(&jo(
            r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"image","data":""}}"#
        )),
        0
    );
    assert_eq!(st.apply(&jo(r#"{"sessionUpdate":"plan","entries":[]}"#)), 0);
    assert_ne!(
        st.apply(&jo(
            r#"{"sessionUpdate":"tool_call","toolCallId":"1","title":"Search"}"#
        )),
        0
    );
    assert_eq!(st.status, "Search");
    assert_ne!(
        st.apply(&jo(
            r#"{"sessionUpdate":"tool_call_update","toolCallId":"1","title":"Search “czynsz”"}"#
        )),
        0
    );
    assert_eq!(st.status, "Search “czynsz”");
    assert!(!st.after_tool); // (no text before it)
    assert_ne!(
        st.apply(&jo(
            r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Mam.\n"}}"#
        )),
        0
    );
    assert_ne!(
        st.apply(&jo(
            r#"{"sessionUpdate":"tool_call_update","toolCallId":"1","status":"failed"}"#
        )),
        0
    );
    assert_eq!(st.status, "");
    assert_ne!(
        st.apply(&jo(
            r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Dalej"}}"#
        )),
        0
    );
    assert_eq!(st.text, "Mam.\n\nDalej");
}

/// An update of a command the agent runs (`rawInput` says whether it goes on in the background).
fn bash(agent: &mut Agent, id: &str, in_background: bool, kind: &str) {
    let raw = if in_background {
        r#","rawInput":{"command":"make","run_in_background":true}"#
    } else {
        ""
    };
    let update = format!(
        r#"{{"sessionUpdate":{},"toolCallId":{},"title":"Budowa „brulion”"{raw}}}"#,
        q(kind),
        q(id)
    );
    agent.update("s", &update);
}

#[test]
fn own_turn() {
    let (clock, handle) = test_clock();
    let mut agent = Agent::new();
    agent.client.set_clock(handle);
    let key = "Kod/Wątek budowy.md";
    agent.client.prompt(key, input("Zbuduj", "Zbuduj"));
    agent.initialize("");
    agent.new_session("s");

    // A turn that leaves two commands in the background (one said so in an update only), and a
    // command of its own that does not.
    bash(&mut agent, "b1", true, "tool_call");
    bash(&mut agent, "b2", false, "tool_call");
    bash(&mut agent, "b2", true, "tool_call_update");
    bash(&mut agent, "f1", false, "tool_call");
    let tools = agent.client.turn(key).unwrap().tools.clone();
    assert_eq!(tools.len(), 3);
    assert!(tools[0].background);
    assert!(tools[1].background);
    assert!(!tools[2].background);
    assert_eq!(agent.client.background(key), 0); // (not while the turn runs)
    agent.chunk("s", "Czekam na wyniki budowy i testów.");
    agent.end_turn("end_turn");
    assert_eq!(agent.finished().len(), 1);
    assert_eq!(agent.client.background(key), 2);
    assert_eq!(agent.background_changes().last().unwrap().1, 2);
    assert!(agent.own_turns().is_empty());

    // A late word of the last turn's call, usage without a cost: no turn.
    agent.update(
        "s",
        r#"{"sessionUpdate":"tool_call_update","toolCallId":"b1","status":"completed"}"#,
    );
    agent.update(
        "s",
        r#"{"sessionUpdate":"usage_update","used":1000,"size":200000}"#,
    );
    assert!(agent.own_turns().is_empty());
    assert!(!agent.client.running(key));

    // A command ended: the agent goes on by itself — a turn of its own, one command still left.
    agent.chunk("s", "Budowa przeszła. ");
    assert_eq!(agent.own_turns(), vec![key.to_owned()]);
    assert!(agent.client.running(key));
    assert_eq!(agent.client.background(key), 0);
    assert!(!agent.client.prompt(key, input("x", "I jak?"))); // (one turn at a time)
    agent.chunk("s", "Testy też.");
    assert_eq!(
        agent.progress().last().unwrap().1,
        "Budowa przeszła. Testy też."
    );
    // Usage meanwhile has no cost; its result's has.
    agent.update(
        "s",
        r#"{"sessionUpdate":"usage_update","used":2000,"size":200000}"#,
    );
    assert!(agent.client.running(key));
    agent.update(
        "s",
        r#"{"sessionUpdate":"usage_update","used":2100,"size":200000,
            "cost":{"amount":0.12,"currency":"USD"}}"#,
    );
    assert!(!agent.client.running(key));
    let finished = agent.finished();
    assert_eq!(finished.len(), 2);
    assert_eq!(finished[1].1, "Budowa przeszła. Testy też.");
    assert_eq!(agent.client.background(key), 1);
    assert_eq!(agent.client.session(key).usage.used, 2100);

    // The user's next turn: what went on in the background is not known any more.
    assert!(agent.client.prompt(key, input("x", "Dzięki")));
    assert_eq!(agent.client.background(key), 0);
    agent.chunk("s", "Proszę.");
    agent.end_turn("end_turn");
    assert_eq!(agent.client.background(key), 0);
    assert_eq!(agent.own_turns().len(), 1);

    // Stopped: session/cancel, ended at once, its last words not a turn.
    agent.chunk("s", "Jeszcze coś.");
    assert_eq!(agent.own_turns().len(), 2);
    let cancels = agent.count("session/cancel");
    agent.client.cancel(key);
    assert_eq!(agent.count("session/cancel"), cancels + 1);
    assert!(!agent.client.running(key));
    agent.chunk("s", " i jeszcze.");
    assert_eq!(agent.own_turns().len(), 2);
    assert_eq!(agent.finished().len(), 3); // (a stopped turn says nothing more)

    // ... but after its quiet time a word of the agent's is a turn again.
    clock.advance(3001);
    agent.chunk("s", "Znowu.");
    assert_eq!(agent.own_turns().len(), 3);
}

#[test]
fn own_turn_quiet() {
    // An agent that never says its turn ended: it ends after a while without a word.
    let (clock, handle) = test_clock();
    let mut agent = Agent::new();
    agent.client.set_clock(handle);
    agent.client.set_own_turn_quiet_ms(50);
    let key = "k";
    agent.client.prompt(key, input("p", "p"));
    agent.initialize("");
    agent.new_session("s");
    agent.chunk("s", "Zaczynam.");
    agent.end_turn("end_turn");
    agent.update(
        "s",
        r#"{"sessionUpdate":"tool_call","toolCallId":"t9","title":"Read Dom.md","kind":"read"}"#,
    );
    assert_eq!(agent.own_turns().len(), 1);
    // (The host looks at it when its timer is due: half the quiet time.)
    assert_eq!(agent.client.next_timer_ms(), Some(25));
    agent.client.run_timers();
    assert!(agent.client.running(key));
    clock.advance(25);
    agent.client.run_timers();
    assert!(agent.client.running(key)); // (25 ms without a word)
    assert_eq!(agent.client.next_timer_ms(), Some(50));
    clock.advance(50);
    agent.client.run_timers();
    let finished = agent.finished();
    assert_eq!(finished.len(), 2);
    assert_eq!(finished[1].1, ""); // (tool calls only)
    assert_eq!(agent.client.last_turn(key).unwrap().tools.len(), 1);
    assert!(!agent.client.running(key));
    assert_eq!(agent.client.next_timer_ms(), None);

    // Not for a session not made yet (session/load replays its history before it is), and a turn of
    // its own fails when the agent goes away.
    let mut second = Agent::new();
    second.client.set_clock(test_clock().1);
    second.client.prompt(key, input("p", "p"));
    second.initialize("");
    second.chunk("s2", "stara historia"); // (no session of that id yet)
    second.new_session("s2");
    second.chunk("s2", "Gotowe.");
    second.end_turn("end_turn");
    assert!(second.own_turns().is_empty());
    second.chunk("s2", "Sam z siebie.");
    assert_eq!(second.own_turns().len(), 1);
    second.client.closed("zakończony");
    let failed = second.failed();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].1.kind, FailureKind::Closed);
    assert!(!second.client.running(key));
}

// Not in the C++ suite: the order of events within one call, and what the Rust client does where the
// C++'s hash order was arbitrary.
#[test]
fn events_come_in_order() {
    let mut agent = Agent::new();
    agent.client.prompt("k", input_pp());
    agent.initialize("");
    agent.new_session("s");
    agent.chunk("s", "a");
    agent.end_turn("end_turn");
    let kinds: Vec<&str> = agent
        .events()
        .iter()
        .map(|e| match e {
            ClientEvent::SessionStarted { .. } => "started",
            ClientEvent::SessionChanged { .. } => "changed",
            ClientEvent::Progress { .. } => "progress",
            ClientEvent::Finished { .. } => "finished",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, vec!["started", "changed", "progress", "finished"]);
}
