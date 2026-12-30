//! Integration tests for `acp::agent` (`brulion-cli acp agent`), porting
//! `tests/cli/tst_cli_acp_agent.cpp` over an in-memory `Vault` + `VaultIndex`, `brulion_acp::Client`,
//! and a streaming fake OpenAI-compatible `brulion_host::Http` transport.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_acp::{
    Block, Client as AcpClient, ClientEvent, Failure, FailureKind, Permission, TurnInput,
};
use brulion_ai::{
    Client as AiClient, DataCallback, Post, Settings as AiSettings, StreamingHttp, Task, Transport,
};
use brulion_cli_serve::acp::agent::{
    AcpAgent, AcpAgentOptions, AgentNotebook, ai_problem_for_cli, ai_settings_of_app,
};
use brulion_cli_serve::host::MemStateFs;
use brulion_host::{Header, Http, HttpCallback, HttpError, HttpRequest, HttpResponse, RequestId};
use brulion_index::VaultIndex;
use brulion_qsettings::Settings as AppSettings;
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_vault::{MemFs, Vault, VaultClock};
use jiff::civil;
use jiff::tz::TimeZone;

const VAULT_ROOT: &str = "/tmp/acp-agent/Zeszyt";
const STATE_DIR: &str = "/tmp/acp-agent/state";

#[derive(Debug)]
struct FixedVaultClock;

impl VaultClock for FixedVaultClock {
    fn now_ms(&self) -> i64 {
        1_795_341_600_000 // 2026-11-22 10:00:00 UTC
    }

    fn time_zone(&self) -> TimeZone {
        TimeZone::UTC
    }
}

struct PendingHttp {
    id: RequestId,
    request: HttpRequest,
    answer: String,
    on_data: Option<DataCallback>,
    done: HttpCallback,
}

struct FakeAiHttpState {
    answers: VecDeque<String>,
    hold: bool,
    fail_network: Option<String>,
    requests: Vec<Object>,
    authorizations: Vec<String>,
    pending: VecDeque<PendingHttp>,
    call_seq: u64,
}

struct FakeAiHttp {
    state: RefCell<FakeAiHttpState>,
    next_id: AtomicU64,
}

impl FakeAiHttp {
    fn new(answers: &[&str]) -> Rc<Self> {
        Rc::new(Self {
            state: RefCell::new(FakeAiHttpState {
                answers: answers.iter().map(|s| (*s).to_owned()).collect(),
                hold: false,
                fail_network: None,
                requests: Vec::new(),
                authorizations: Vec::new(),
                pending: VecDeque::new(),
                call_seq: 0,
            }),
            next_id: AtomicU64::new(1),
        })
    }

    fn waiting(&self) -> usize {
        self.state.borrow().pending.len()
    }

    fn set_hold(&self, hold: bool) {
        self.state.borrow_mut().hold = hold;
    }

    fn set_fail_network(&self, err: Option<&str>) {
        self.state.borrow_mut().fail_network = err.map(str::to_owned);
    }

    fn requests(&self) -> Vec<Object> {
        self.state.borrow().requests.clone()
    }

    fn authorizations(&self) -> Vec<String> {
        self.state.borrow().authorizations.clone()
    }

    fn release_all(&self) -> usize {
        let mut count = 0;
        loop {
            let next = self.state.borrow_mut().pending.pop_front();
            let Some(item) = next else {
                return count;
            };
            self.deliver(item);
            count += 1;
        }
    }

    fn step(&self) -> usize {
        if self.state.borrow().hold {
            return 0;
        }
        self.release_all()
    }

    fn deliver(&self, mut item: PendingHttp) {
        let (fail_net, call_id) = {
            let mut st = self.state.borrow_mut();
            let fail_net = st.fail_network.clone();
            st.call_seq += 1;
            (fail_net, format!("call_{}", st.call_seq))
        };
        if let Some(err) = fail_net {
            (item.done)(Err(HttpError::Network(err)));
            return;
        }
        let req_obj = match parse(&item.request.body) {
            Ok(Value::Object(o)) => o,
            _ => Object::new(),
        };
        let stream = req_obj.value("stream").to_bool();
        let (content_type, chunks) = build_openai_response(&item.answer, stream, &call_id);
        let mut full_body = Vec::new();
        for chunk in chunks {
            if let Some(cb) = &mut item.on_data {
                cb(&chunk);
            }
            full_body.extend_from_slice(&chunk);
        }
        (item.done)(Ok(HttpResponse {
            status: 200,
            headers: vec![Header::new("Content-Type", content_type)],
            body: full_body,
        }));
    }

    fn enqueue(
        &self,
        request: HttpRequest,
        on_data: Option<DataCallback>,
        done: HttpCallback,
    ) -> RequestId {
        let id = RequestId(self.next_id.fetch_add(1, Ordering::Relaxed));
        let req_obj = match parse(&request.body) {
            Ok(Value::Object(o)) => o,
            _ => Object::new(),
        };
        let auth = request
            .headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case("Authorization"))
            .map(|h| h.value.clone())
            .unwrap_or_default();
        let mut st = self.state.borrow_mut();
        st.requests.push(req_obj);
        st.authorizations.push(auth);
        let answer = st
            .answers
            .pop_front()
            .unwrap_or_else(|| "Dobrze.".to_owned());
        st.pending.push_back(PendingHttp {
            id,
            request,
            answer,
            on_data,
            done,
        });
        id
    }
}

impl Http for FakeAiHttp {
    fn send(&self, request: HttpRequest, done: HttpCallback) -> RequestId {
        self.enqueue(request, None, done)
    }

    fn cancel(&self, id: RequestId) {
        self.state.borrow_mut().pending.retain(|p| p.id != id);
    }
}

impl StreamingHttp for FakeAiHttp {
    fn send_streaming(
        &self,
        request: HttpRequest,
        on_data: DataCallback,
        done: HttpCallback,
    ) -> RequestId {
        self.enqueue(request, Some(on_data), done)
    }
}

fn sse_chunk(delta: Object, finish: Option<&str>) -> Vec<u8> {
    let mut choice = Object::new();
    choice.insert("index", 0_i64);
    choice.insert("delta", delta);
    if let Some(reason) = finish {
        choice.insert("finish_reason", reason);
    }
    let mut event = Object::new();
    event.insert("model", "fake");
    event.insert("choices", Value::Array(vec![Value::Object(choice)]));
    let json = to_json(&Value::Object(event), JsonFormat::Compact);
    format!("data: {json}\n\n").into_bytes()
}

fn build_openai_response(
    answer: &str,
    stream: bool,
    call_id: &str,
) -> (&'static str, Vec<Vec<u8>>) {
    if let Some(rest) = answer.strip_prefix("tool:") {
        let (name, args) = match rest.find(' ') {
            Some(pos) => (&rest[..pos], rest[pos + 1..].trim()),
            None => (rest, "{}"),
        };
        let mut function = Object::new();
        function.insert("name", name);
        function.insert("arguments", args);
        let mut tc = Object::new();
        tc.insert("id", call_id);
        tc.insert("type", "function");
        tc.insert("function", function);
        let mut msg = Object::new();
        msg.insert("role", "assistant");
        msg.insert("content", Value::Null);
        msg.insert("tool_calls", Value::Array(vec![Value::Object(tc)]));
        let mut choice = Object::new();
        choice.insert("index", 0_i64);
        choice.insert("message", msg);
        choice.insert("finish_reason", "tool_calls");
        let mut completion = Object::new();
        completion.insert("model", "fake");
        completion.insert("choices", Value::Array(vec![Value::Object(choice)]));
        let bytes = to_json(&Value::Object(completion), JsonFormat::Compact).into_bytes();
        return ("application/json", vec![bytes]);
    }

    if stream {
        let mut chunks = Vec::new();
        let mut text = answer;
        if let Some(rest) = text.strip_prefix("think:") {
            let (thoughts, body) = match rest.find('\n') {
                Some(nl) => (&rest[..nl], &rest[nl + 1..]),
                None => (rest, ""),
            };
            let mut d = Object::new();
            d.insert("reasoning_content", thoughts);
            chunks.push(sse_chunk(d, None));
            text = body;
        }
        if !text.is_empty() {
            let mut d = Object::new();
            d.insert("content", text);
            chunks.push(sse_chunk(d, None));
        }
        chunks.push(sse_chunk(Object::new(), Some("stop")));
        chunks.push(b"data: [DONE]\n\n".to_vec());
        return ("text/event-stream", chunks);
    }

    let mut msg = Object::new();
    msg.insert("role", "assistant");
    msg.insert("content", answer);
    let mut choice = Object::new();
    choice.insert("index", 0_i64);
    choice.insert("message", msg);
    choice.insert("finish_reason", "stop");
    let mut completion = Object::new();
    completion.insert("model", "fake");
    completion.insert("choices", Value::Array(vec![Value::Object(choice)]));
    let bytes = to_json(&Value::Object(completion), JsonFormat::Compact).into_bytes();
    ("application/json", vec![bytes])
}

fn last_user_text(request: &Object) -> String {
    let msgs = request.value("messages").to_array();
    for m in msgs.iter().rev() {
        let obj = m.to_object();
        if obj.value("role").to_qstring() != "user" {
            continue;
        }
        let content = obj.value("content");
        if let Some(s) = content.as_str() {
            return s.to_owned();
        }
        let mut out = String::new();
        for part in content.items() {
            let p = part.to_object();
            if p.value("type").to_qstring() == "text" {
                out.push_str(&p.value("text").to_qstring());
            }
        }
        return out;
    }
    String::new()
}

fn open_test_notebook() -> (MemFs, AgentNotebook) {
    let fs = MemFs::new();
    assert!(fs.mkdir_p(VAULT_ROOT));
    assert!(fs.write_file(
        &format!("{VAULT_ROOT}/Zakupy.md"),
        "- chleb\n- masło\n".as_bytes(),
        None,
    ));
    assert!(fs.mkdir_p(&format!("{VAULT_ROOT}/Projekty")));
    assert!(fs.write_file(
        &format!("{VAULT_ROOT}/Projekty/Dom.md"),
        "# Dom\n\n- [ ] Pomalować płot\n".as_bytes(),
        None,
    ));
    let mut vault = Vault::new(
        VAULT_ROOT,
        STATE_DIR,
        Arc::new(fs.clone()),
        Arc::new(FixedVaultClock),
    );
    vault.open().expect("open vault");
    let config = brulion_notebook::dialect_config(vault.config());
    let mut index = VaultIndex::new(config);
    for f in vault.files() {
        let text = if brulion_index::reads_text(&f.path) {
            vault.read_text(&f.path).unwrap_or_default()
        } else {
            String::new()
        };
        index.update(&f.path, &text);
    }
    vault.take_events();
    let nb = AgentNotebook {
        vault: Rc::new(RefCell::new(vault)),
        index: Rc::new(RefCell::new(index)),
        root: VAULT_ROOT.to_owned(),
    };
    (fs, nb)
}

fn default_options() -> AcpAgentOptions {
    AcpAgentOptions {
        ai: AiSettings {
            provider: "openai".to_owned(),
            base_url: "http://127.0.0.1:9999/v1".to_owned(),
            model: "fake".to_owned(),
            api_key: "sk-test-ąę".to_owned(),
            ..AiSettings::default()
        },
        language: "pl".to_owned(),
        now: Some(Rc::new(|| civil::date(2026, 11, 22).at(10, 0, 0, 0))),
        version: "0-test".to_owned(),
        ..AcpAgentOptions::default()
    }
}

#[derive(Default)]
struct Heard {
    answer: String,
    stop_reason: String,
    failure: Option<Failure>,
    questions: Vec<Permission>,
    statuses: Vec<String>,
}

type LineQueue = Rc<RefCell<VecDeque<Vec<u8>>>>;

struct Pair {
    nb: Option<AgentNotebook>,
    http: Rc<FakeAiHttp>,
    posts: Rc<RefCell<VecDeque<Task>>>,
    to_client: LineQueue,
    to_agent: LineQueue,
    from_agent: Rc<RefCell<Vec<Object>>>,
    agent: AcpAgent,
    client: AcpClient,
    heard: HashMap<String, Heard>,
    answer_kind: String,
}

impl Pair {
    fn new(
        notebook: Option<AgentNotebook>,
        problem: &str,
        options: AcpAgentOptions,
        answers: &[&str],
    ) -> Self {
        let http = FakeAiHttp::new(answers);
        let posts: Rc<RefCell<VecDeque<Task>>> = Rc::new(RefCell::new(VecDeque::new()));
        let post_q = posts.clone();
        let post: Post = Rc::new(move |task| {
            post_q.borrow_mut().push_back(task);
        });
        let ai_client = AiClient::new(Transport::Streaming(http.clone()), post);

        let to_client: LineQueue = Rc::new(RefCell::new(VecDeque::new()));
        let to_agent: LineQueue = Rc::new(RefCell::new(VecDeque::new()));
        let from_agent: Rc<RefCell<Vec<Object>>> = Rc::new(RefCell::new(Vec::new()));

        let tc = to_client.clone();
        let fa = from_agent.clone();
        let agent = AcpAgent::new(
            notebook.clone(),
            problem,
            options,
            ai_client,
            Box::new(move |line: &[u8]| {
                if let Ok(Value::Object(o)) = parse(line) {
                    fa.borrow_mut().push(o);
                }
                tc.borrow_mut().push_back(line.to_vec());
            }),
        );

        let ta = to_agent.clone();
        let client = AcpClient::new(
            Box::new(move |line: &[u8]| {
                ta.borrow_mut().push_back(line.to_vec());
            }),
            "0-test",
        );

        Self {
            nb: notebook,
            http,
            posts,
            to_client,
            to_agent,
            from_agent,
            agent,
            client,
            heard: HashMap::new(),
            answer_kind: "allow_once".to_owned(),
        }
    }

    fn prompt_blocks(&mut self, key: &str, blocks: Vec<Block>) -> bool {
        let input = TurnInput {
            cwd: VAULT_ROOT.to_owned(),
            prompt: blocks,
            ..TurnInput::default()
        };
        self.client.prompt(key, input)
    }

    fn prompt(&mut self, key: &str, text: &str) -> bool {
        self.prompt_blocks(key, vec![Block::text_block(text)])
    }

    fn drive(&mut self) {
        for _ in 0..200 {
            let mut progressed = false;

            while let Some(line) = self.to_agent.borrow_mut().pop_front() {
                self.agent.received(&line);
                progressed = true;
            }
            if self.http.step() > 0 {
                progressed = true;
            }
            while let Some(task) = self.posts.borrow_mut().pop_front() {
                task();
                progressed = true;
            }
            self.agent.poll();

            while let Some(line) = self.to_client.borrow_mut().pop_front() {
                self.client.received(&line);
                progressed = true;
            }

            let events = self.client.take_events();
            if !events.is_empty() {
                progressed = true;
            }
            for ev in events {
                match ev {
                    ClientEvent::Finished {
                        key,
                        text,
                        stop_reason,
                    } => {
                        let h = self.heard.entry(key).or_default();
                        h.answer = text;
                        h.stop_reason = stop_reason;
                    }
                    ClientEvent::Failed { key, failure } => {
                        let h = self.heard.entry(key).or_default();
                        h.failure = Some(failure);
                    }
                    ClientEvent::Status { key, text } => {
                        if !text.is_empty() {
                            self.heard.entry(key).or_default().statuses.push(text);
                        }
                    }
                    ClientEvent::PermissionAsked { key, permission } => {
                        self.heard
                            .entry(key.clone())
                            .or_default()
                            .questions
                            .push(permission.clone());
                        if let Some(opt) = permission
                            .options
                            .iter()
                            .find(|o| o.kind == self.answer_kind)
                        {
                            self.client.answer(&key, &opt.id);
                        }
                    }
                    _ => {}
                }
            }

            if !progressed {
                break;
            }
        }
    }

    fn done(&self, key: &str) -> bool {
        self.heard
            .get(key)
            .is_some_and(|h| !h.stop_reason.is_empty() || h.failure.is_some())
    }

    fn updates(&self, kind: &str) -> Vec<Object> {
        self.from_agent
            .borrow()
            .iter()
            .filter_map(|m| {
                if m.value("method").to_qstring() != "session/update" {
                    return None;
                }
                let u = m.value("params").to_object().value("update").to_object();
                (u.value("sessionUpdate").to_qstring() == kind).then_some(u)
            })
            .collect()
    }

    fn request_json(&self, index: usize) -> String {
        let reqs = self.http.requests();
        to_json(&Value::Object(reqs[index].clone()), JsonFormat::Compact)
    }

    fn files_with(&self, needle: &str) -> Vec<String> {
        let Some(nb) = &self.nb else {
            return Vec::new();
        };
        let mut vault = nb.vault.borrow_mut();
        let mut out = Vec::new();
        for f in vault.files() {
            if !f.path.ends_with(".md") || f.path.starts_with(".brulion/") {
                continue;
            }
            if let Some(text) = vault.read_text(&f.path)
                && text.contains(needle)
            {
                out.push(f.path.clone());
            }
        }
        out
    }
}

#[test]
fn ai_settings_and_cli_problem_checks() {
    let mut mem = MemStateFs::new();
    mem.insert_file(
        "/data/secrets/ai-key",
        b"sk-test-\xc4\x85\xc4\x99\n".to_vec(),
    );

    let ini = b"[ai]\nprovider=openai\nbaseUrl=http://127.0.0.1:8080/v1\nmodel=fake\n";
    let settings = AppSettings::parse(ini);
    let ai = ai_settings_of_app(&settings, "/data", &mem);
    assert_eq!(ai.provider, "openai");
    assert_eq!(ai.base_url, "http://127.0.0.1:8080/v1");
    assert_eq!(ai.model, "fake");
    assert_eq!(ai.api_key, "sk-test-ąę");
    assert!(ai_problem_for_cli(&ai).is_empty());

    let local_ini = b"[ai]\nprovider=local\nlocalModel=gemma\n";
    let local_ai = ai_settings_of_app(&AppSettings::parse(local_ini), "/data", &mem);
    assert_eq!(local_ai.provider, "local");
    assert_eq!(local_ai.model, "gemma");
    assert!(local_ai.api_key.is_empty());
    assert!(ai_problem_for_cli(&local_ai).contains("only in the Brulion app"));

    let empty_anthropic = AiSettings::default();
    assert!(ai_problem_for_cli(&empty_anthropic).contains("no API key"));

    let openai_no_model = AiSettings {
        provider: "openai".to_owned(),
        base_url: "http://127.0.0.1:8080/v1".to_owned(),
        ..AiSettings::default()
    };
    assert!(ai_problem_for_cli(&openai_no_model).contains("no model"));
}

#[test]
fn conversation_thoughts_history_and_auth_header() {
    let (_fs, nb) = open_test_notebook();
    let mut p = Pair::new(
        Some(nb),
        "",
        default_options(),
        &[
            "think:Użytkownik pyta o pogodę.\nNie wiem, jaka jest pogoda.",
            "Wcześniej pytałeś o pogodę.",
        ],
    );

    assert!(p.prompt("a", "Jaka jest dziś pogoda?"));
    p.drive();
    assert!(p.done("a"));
    let h = &p.heard["a"];
    assert!(h.failure.is_none(), "unexpected failure: {:?}", h.failure);
    assert_eq!(h.answer, "Nie wiem, jaka jest pogoda.");
    assert_eq!(h.stop_reason, "end_turn");

    // Model thoughts streamed as agent_thought_chunk.
    let thought: String = p
        .updates("agent_thought_chunk")
        .iter()
        .map(|u| u.value("content").to_object().value("text").to_qstring())
        .collect();
    assert_eq!(thought.trim(), "Użytkownik pyta o pogodę.");
    assert_eq!(p.client.agent_name(), "Brulion");

    let reqs = p.http.requests();
    assert_eq!(reqs.len(), 1);
    assert!(p.request_json(0).contains("Brulion"));
    let asked = last_user_text(&reqs[0]);
    assert!(asked.contains("Jaka jest dziś pogoda?"));
    assert!(asked.contains("2026-11-22"));
    assert_eq!(p.http.authorizations()[0], "Bearer sk-test-ąę");

    // Next turn includes prior conversation history.
    p.heard.remove("a");
    assert!(p.prompt("a", "O co pytałem?"));
    p.drive();
    assert!(p.done("a"));
    assert_eq!(p.heard["a"].answer, "Wcześniej pytałeś o pogodę.");
    assert_eq!(p.http.requests().len(), 2);
    let second = p.request_json(1);
    assert!(second.contains("Jaka jest dziś pogoda?"));
    assert!(second.contains("Nie wiem, jaka jest pogoda."));
    assert!(second.contains("O co pytałem?"));
    assert_eq!(p.agent.sessions().len(), 1);
}

#[test]
fn search_is_a_tool_call() {
    let (_fs, nb) = open_test_notebook();
    let mut p = Pair::new(
        Some(nb),
        "",
        default_options(),
        &[
            r#"tool:search_notes {"query": "masło"}"#,
            "Masło jest na liście [[Zakupy]].",
        ],
    );

    assert!(p.prompt("s", "Gdzie zapisałem masło?"));
    p.drive();
    assert!(p.done("s"));
    let h = &p.heard["s"];
    assert!(h.failure.is_none());
    assert_eq!(h.answer, "Masło jest na liście [[Zakupy]].");
    assert!(
        h.statuses
            .iter()
            .any(|s| s == "Szukam w notatkach: „masło”…"),
        "statuses: {:?}",
        h.statuses
    );

    let calls = p.updates("tool_call");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].value("kind").to_qstring(), "read");
    assert_eq!(calls[0].value("status").to_qstring(), "in_progress");

    let ends = p.updates("tool_call_update");
    assert!(!ends.is_empty());
    let last_end = ends.last().expect("has end");
    assert_eq!(
        last_end.value("toolCallId").to_qstring(),
        calls[0].value("toolCallId").to_qstring()
    );
    assert_eq!(last_end.value("status").to_qstring(), "completed");
    assert!(p.request_json(1).contains("Zakupy"));
}

#[test]
fn note_changes_allowed_declined_and_allow_always() {
    // 1) Allowed once: writes journal entry and asks with 3 permission options.
    let (_fs1, nb1) = open_test_notebook();
    let mut p = Pair::new(
        Some(nb1),
        "",
        default_options(),
        &[
            r#"tool:append_to_journal {"markdown": "- Kupić mleko dla żółwia"}"#,
            "Dopisałem mleko.",
        ],
    );
    assert!(p.prompt("w", "Zanotuj: kupić mleko dla żółwia"));
    p.drive();
    assert!(p.done("w"));
    let h = &p.heard["w"];
    assert!(h.failure.is_none(), "failure: {:?}", h.failure);
    assert_eq!(h.questions.len(), 1);
    let q = &h.questions[0];
    assert!(q.title.contains("2026-11-22"), "title: {}", q.title);
    assert!(q.details.contains("Kupić mleko dla żółwia"));
    assert_eq!(q.options.len(), 3);
    assert_eq!(q.options[0].name, "Zgoda");
    assert_eq!(q.options[0].kind, "allow_once");
    assert_eq!(q.options[1].kind, "allow_always");
    assert_eq!(q.options[2].name, "Nie");
    assert_eq!(q.options[2].kind, "reject_once");

    let written = p.files_with("Kupić mleko dla żółwia");
    assert_eq!(written.len(), 1);
    assert!(written[0].contains("2026"));
    assert!(h.answer.starts_with("Dopisałem mleko."));
    assert!(h.answer.contains("✏️"));
    assert!(
        p.request_json(1)
            .contains("Added to the journal of 2026-11-22.")
    );
    assert!(
        p.updates("tool_call")
            .iter()
            .any(|u| u.value("kind").to_qstring() == "edit")
    );

    // 2) Declined: nothing written, model informed, tool call ends as failed.
    let (_fs2, nb2) = open_test_notebook();
    let mut p2 = Pair::new(
        Some(nb2),
        "",
        default_options(),
        &[
            r#"tool:append_to_page {"name": "Zakupy", "markdown": "- ser"}"#,
            "Dobrze, nie dopisuję.",
        ],
    );
    p2.answer_kind = "reject_once".to_owned();
    assert!(p2.prompt("d", "Dopisz ser do zakupów"));
    p2.drive();
    assert!(p2.done("d"));
    let h2 = &p2.heard["d"];
    assert!(h2.failure.is_none());
    assert_eq!(h2.questions.len(), 1);
    assert!(h2.questions[0].title.contains("Zakupy"));
    assert_eq!(h2.answer, "Dobrze, nie dopisuję.");
    assert!(p2.files_with("- ser").is_empty());
    assert!(
        p2.request_json(1)
            .contains("The user declined this change.")
    );
    assert_eq!(
        p2.updates("tool_call_update")
            .last()
            .expect("update")
            .value("status")
            .to_qstring(),
        "failed"
    );

    // 3) Allow always: second edit in same turn does not ask again.
    let (_fs3, nb3) = open_test_notebook();
    let mut p3 = Pair::new(
        Some(nb3),
        "",
        default_options(),
        &[
            r#"tool:append_to_page {"name": "Zakupy", "markdown": "- jabłka"}"#,
            r#"tool:append_to_page {"name": "Projekty/Dom", "markdown": "- [ ] Kupić farbę"}"#,
            "Dopisane.",
        ],
    );
    p3.answer_kind = "allow_always".to_owned();
    assert!(p3.prompt("e", "Dopisz jabłka do zakupów i farbę do domu"));
    p3.drive();
    assert!(p3.done("e"));
    let h3 = &p3.heard["e"];
    assert!(h3.failure.is_none(), "failure: {:?}", h3.failure);
    assert_eq!(h3.questions.len(), 1);
    assert_eq!(p3.files_with("- jabłka"), vec!["Zakupy.md".to_owned()]);
    assert_eq!(
        p3.files_with("Kupić farbę"),
        vec!["Projekty/Dom.md".to_owned()]
    );
}

#[test]
fn cancel_turn_and_continue_conversation() {
    let (_fs, nb) = open_test_notebook();
    let mut p = Pair::new(
        Some(nb),
        "",
        default_options(),
        &["Za późno.", "Teraz tak."],
    );
    p.http.set_hold(true);

    assert!(p.prompt("c", "Napisz długi wiersz"));
    p.drive();
    assert_eq!(p.http.waiting(), 1);
    let sid = p.client.session_id("c");
    assert!(p.agent.running(&sid));

    p.client.cancel("c");
    p.drive();
    assert!(!p.agent.running(&sid));
    assert!(p.from_agent.borrow().iter().any(|m| {
        m.value("result")
            .to_object()
            .value("stopReason")
            .to_qstring()
            == "cancelled"
    }));

    // Releasing late HTTP traffic produces no finished/failed event for the cancelled turn.
    p.http.set_hold(false);
    p.http.release_all();
    p.drive();
    assert!(!p.done("c"));

    // Subsequent turn in the same session succeeds.
    assert!(p.prompt("c", "A teraz?"));
    p.drive();
    assert!(p.done("c"));
    assert_eq!(p.heard["c"].answer, "Teraz tak.");
}

#[test]
fn failure_modes_and_prompt_blocks() {
    // 1) No API key: fails with ai_problem and sends zero HTTP requests.
    let (_fs1, nb1) = open_test_notebook();
    let mut no_key_opts = default_options();
    no_key_opts.ai = AiSettings::default();
    no_key_opts.ai_problem = ai_problem_for_cli(&no_key_opts.ai);
    let expected_problem = no_key_opts.ai_problem.clone();
    assert!(expected_problem.contains("no API key"));

    let mut p1 = Pair::new(Some(nb1), "", no_key_opts, &[]);
    assert!(p1.prompt("k", "Cześć"));
    p1.drive();
    assert!(p1.done("k"));
    let f1 = p1.heard["k"].failure.as_ref().expect("failure");
    assert_eq!(f1.kind, FailureKind::Error);
    assert_eq!(f1.detail, expected_problem);
    assert!(p1.http.requests().is_empty());

    // 2) Provider network failure: starts with "AI: " and leaks no ".luau" or ".wasm".
    let (_fs2, nb2) = open_test_notebook();
    let mut p2 = Pair::new(Some(nb2), "", default_options(), &[]);
    p2.http.set_fail_network(Some("Connection refused"));
    assert!(p2.prompt("f", "Cześć"));
    p2.drive();
    assert!(p2.done("f"));
    let f2 = p2.heard["f"].failure.as_ref().expect("failure");
    assert!(f2.detail.starts_with("AI: "), "detail: {}", f2.detail);
    assert!(!f2.detail.contains(".luau"));
    assert!(!f2.detail.contains(".wasm"));

    // 3) No notebook: session/new fails cleanly with notebook problem.
    let mut p3 = Pair::new(
        None,
        "No notebook: give --vault <folder>",
        default_options(),
        &[],
    );
    assert!(p3.prompt("n", "Cześć"));
    p3.drive();
    assert!(p3.done("n"));
    let f3 = p3.heard["n"].failure.as_ref().expect("failure");
    assert_eq!(f3.detail, "No notebook: give --vault <folder>");
    assert!(p3.agent.sessions().is_empty());

    // 4) Prompt blocks: local notebook .md link turns into [[Projekty/Dom]], embedded resource kept.
    let (_fs4, nb4) = open_test_notebook();
    let mut p4 = Pair::new(Some(nb4), "", default_options(), &["Widzę."]);
    let dom_uri = format!("file://{VAULT_ROOT}/Projekty/Dom.md");
    assert!(p4.prompt_blocks(
        "b",
        vec![
            Block::text_block("Co jest w "),
            Block::link(&dom_uri, "Dom.md", ""),
            Block::text_block(" i tu?"),
            Block::resource(
                "file:///home/ala/kod/main.cpp",
                "main.cpp",
                "int main() { return 0; }",
                "text/x-c++src",
            ),
        ],
    ));
    p4.drive();
    assert!(p4.done("b"));
    let asked = last_user_text(&p4.http.requests()[0]);
    assert!(
        asked.contains("Co jest w [[Projekty/Dom]] i tu?"),
        "asked: {asked}"
    );
    assert!(asked.contains("[main.cpp](file:///home/ala/kod/main.cpp):"));
    assert!(asked.contains("int main() { return 0; }"));
}

#[test]
fn shell_state_json_ai_settings_parsing() {
    use brulion_cli_serve::acp::agent::{KEYCHAIN_SENTINEL, ai_settings_from_shell_state_json};

    // Malformed, missing `ai`, or `provider: none` -> None.
    assert!(ai_settings_from_shell_state_json(b"not json").is_none());
    assert!(ai_settings_from_shell_state_json(b"{}").is_none());
    assert!(ai_settings_from_shell_state_json(br#"{"ai":{"provider":"none"}}"#).is_none());
    assert!(ai_settings_from_shell_state_json(br#"{"ai":{"provider":"unknown"}}"#).is_none());

    // OpenAI-compatible with trailing slash and Polish model name.
    let openai = ai_settings_from_shell_state_json(
        r#"{"ai":{"provider":"openai","baseUrl":" https://llm.example.com/v1/ ","model":" model-żółć ","apiKey":" sk-123 "}}"#
            .as_bytes(),
    )
    .expect("openai settings");
    assert_eq!(openai.provider, "openai");
    assert_eq!(openai.base_url, "https://llm.example.com/v1");
    assert_eq!(openai.model, "model-żółć");
    assert_eq!(openai.api_key, "sk-123");
    assert!(openai.usable());

    // Anthropic with keychain sentinel strips sentinel so it is never sent as an API key.
    let sentinel_json = format!(
        r#"{{"ai":{{"provider":"anthropic","model":"claude-sonnet-4-5","apiKey":"{KEYCHAIN_SENTINEL}"}}}}"#
    );
    let anthropic =
        ai_settings_from_shell_state_json(sentinel_json.as_bytes()).expect("anthropic settings");
    assert_eq!(anthropic.provider, "anthropic");
    assert_eq!(anthropic.model, "claude-sonnet-4-5");
    assert!(anthropic.api_key.is_empty());
    assert!(!anthropic.usable());

    // Local GGUF uses localModelId (falling back to model).
    let local = ai_settings_from_shell_state_json(
        br#"{"ai":{"provider":"local","localModelId":"lfm3-vl-2b","model":"ignored"}}"#,
    )
    .expect("local settings");
    assert_eq!(local.provider, "local");
    assert_eq!(local.model, "lfm3-vl-2b");
    assert!(ai_problem_for_cli(&local).contains("runs only in the Brulion app"));
}

#[test]
fn wasm_tool_suite_reference_data_and_limits() {
    let (_fs, nb) = open_test_notebook();
    let mut p = Pair::new(
        Some(nb),
        "",
        default_options(),
        &[
            r#"tool:extension_reference {}"#,
            r#"tool:extension_reference {"section": "Quick start"}"#,
            "Got the extension reference.",
        ],
    );

    assert!(p.prompt("r", "How do I write a Brulion extension?"));
    p.drive();
    assert!(p.done("r"));
    let h = &p.heard["r"];
    assert!(h.failure.is_none(), "unexpected failure: {:?}", h.failure);
    assert_eq!(h.answer, "Got the extension reference.");

    // Full remote tool suite is advertised by asystent.wasm.
    let first_req = p.http.requests();
    let tools: Vec<String> = first_req[0]
        .value("tools")
        .to_array()
        .iter()
        .map(|t| {
            t.to_object()
                .value("function")
                .to_object()
                .value("name")
                .to_qstring()
        })
        .collect();
    for expected in [
        "search_notes",
        "query_notes",
        "read_page",
        "append_to_journal",
        "append_to_page",
        "update_block",
        "look_at_picture",
        "extension_reference",
        "check_extension",
        "write_extension",
    ] {
        assert!(
            tools.iter().any(|name| name == expected),
            "missing tool {expected} in {tools:?}"
        );
    }

    // data("reference") serves bundled docs/EXTENSIONS.md headings and sections.
    let index_reply = p.request_json(1);
    assert!(
        index_reply.contains("Sections of the reference") && index_reply.contains("Quick start"),
        "expected EXTENSIONS.md section list, got: {index_reply}"
    );
    let section_reply = p.request_json(2);
    assert!(
        section_reply.contains("Quick start") && section_reply.contains("brulion"),
        "expected EXTENSIONS.md Quick start section, got: {section_reply}"
    );
    assert!(!index_reply.contains("The reference is not available."));

    // AcpAgentOptions.limits is enforced by WasmEngine (fuel exhaustion fails loudly).
    let (_fs2, nb2) = open_test_notebook();
    let mut low_fuel_opts = default_options();
    low_fuel_opts.limits.fuel = 1;
    let mut p2 = Pair::new(Some(nb2), "", low_fuel_opts, &[]);
    assert!(p2.prompt("o", "Cześć"));
    p2.drive();
    assert!(p2.done("o"));
    let f = p2.heard["o"].failure.as_ref().expect("fuel failure");
    assert_eq!(f.kind, FailureKind::Error);
    assert!(
        f.detail.contains("does not load"),
        "expected explicit load failure, got: {}",
        f.detail
    );
    assert!(p2.http.requests().is_empty());
    assert!(p2.agent.sessions().is_empty());
}
