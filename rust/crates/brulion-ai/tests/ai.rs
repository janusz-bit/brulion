//! AI for extensions (`tst_ai.cpp`): `brulion.ai`'s requests, the HTTP requests to Anthropic's
//! Messages API and to OpenAI-compatible chat APIs, the answers, refusals and errors, pictures in
//! a request, and the client over a fake transport and a fake model on the device.

mod common;

use brulion_ai::ai::{
    Client, DEFAULT_MAX_TOKENS, HttpCall, Image, LocalBackend, MAX_REQUEST_CHARS,
    MAX_REQUEST_IMAGES, Partial, Request, Response, Settings, StreamReader, Transport, VariantMap,
    default_model, http_request, read_reply, read_stream, request_from, shows_thinking,
    text_message,
};
use brulion_ai::local::local_model;
use brulion_markdown::Value as Variant;
use brulion_qtjson::{JsonFormat, Object, Value as Json, parse, to_json};
use common::fakes::{EventLoop, FakeLocal, Got, Seen, Transport as FakeTransport};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering;

// ---- Builders of a script's tables ----------------------------------------------------------------

fn s(text: &str) -> Variant {
    Variant::String(text.into())
}

fn i(n: i64) -> Variant {
    Variant::Int(n)
}

fn m(pairs: Vec<(&str, Variant)>) -> Variant {
    Variant::Map(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn l(items: Vec<Variant>) -> Variant {
    Variant::List(items)
}

fn table(pairs: Vec<(&str, Variant)>) -> VariantMap {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn json(status: u16, body: &str) -> Response {
    Response::new(status, body.as_bytes())
}

fn body_of(call: &HttpCall) -> Json {
    call.body_json()
}

fn doc(text: &str) -> Json {
    parse(text.as_bytes()).expect("a document")
}

fn claude() -> Settings {
    Settings {
        api_key: "sk-ant-test".into(),
        ..Settings::default()
    }
}

fn openai(model: &str) -> Settings {
    Settings {
        provider: "openai".into(),
        model: model.into(),
        ..Settings::default()
    }
}

fn ask(prompt: &str) -> Request {
    Request {
        messages: vec![text_message("user", prompt)],
        ..Request::default()
    }
}

fn refused(table: &VariantMap, why: &str) -> bool {
    match request_from(table, None) {
        Err(error) => {
            assert!(error.contains(why), "{error} (wanted: {why})");
            true
        }
        Ok(_) => false,
    }
}

fn user(content: &str) -> Variant {
    m(vec![("role", s("user")), ("content", s(content))])
}

// ---- Tests -----------------------------------------------------------------------------------------

#[test]
fn requests_from_scripts() {
    let r = request_from(
        &table(vec![
            ("prompt", s("Streść: żółw")),
            ("system", s("Krótko.")),
            ("maxTokens", i(300)),
            ("effort", s("low")),
            ("model", s("m")),
        ]),
        None,
    )
    .expect("a request");
    assert_eq!(r.messages.len(), 1);
    assert_eq!(r.messages[0].role, "user");
    assert_eq!(r.messages[0].content, "Streść: żółw");
    assert_eq!(r.system, "Krótko.");
    assert_eq!(r.max_tokens, 300);
    assert_eq!(r.effort, "low");
    assert_eq!(r.model, "m");
    // A conversation.
    let r = request_from(
        &table(vec![(
            "messages",
            l(vec![
                user("a"),
                m(vec![("role", s("assistant")), ("content", s("b"))]),
                user("c"),
            ]),
        )]),
        None,
    )
    .expect("a request");
    assert_eq!(r.messages.len(), 3);
    assert_eq!(r.max_tokens, 0);
    // Refused, each with why.
    assert!(refused(&table(vec![]), "needs a prompt"));
    assert!(refused(
        &table(vec![("prompt", i(5))]),
        "prompt must be a text"
    ));
    assert!(refused(
        &table(vec![(
            "messages",
            l(vec![m(vec![("role", s("system")), ("content", s("x"))])])
        )]),
        "role must be"
    ));
    assert!(refused(
        &table(vec![(
            "messages",
            l(vec![m(vec![("role", s("assistant")), ("content", s("x"))])])
        )]),
        "last message must be the user's"
    ));
    assert!(refused(
        &table(vec![("prompt", s(&"a".repeat(MAX_REQUEST_CHARS + 1)))]),
        "too long"
    ));
    assert!(refused(
        &table(vec![("prompt", s("x")), ("maxTokens", i(0))]),
        "maxTokens"
    ));
    assert!(refused(
        &table(vec![
            ("prompt", s("x")),
            ("maxTokens", Variant::Double(2.5))
        ]),
        "maxTokens"
    ));
    assert!(refused(
        &table(vec![("prompt", s("x")), ("effort", s("ogromny"))]),
        "effort must be"
    ));
}

#[test]
fn addresses_that_are_not_encrypted() {
    let rows: [(&str, &str, bool); 12] = [
        ("the provider's own", "", false),
        ("https", "https://api.example.com/v1", false),
        ("this device", "http://localhost:11434/v1", false),
        ("this device by number", "http://127.0.0.1:11434/v1", false),
        ("this device, IPv6", "http://[::1]:11434/v1", false),
        ("a name of this device", "http://ollama.localhost/v1", false),
        ("a server at home", "http://192.168.1.10:11434/v1", true),
        ("a name at home", "http://serwer.lan:11434/v1", true),
        ("the internet", "http://api.example.com/v1", true),
        ("in capitals", "HTTP://API.EXAMPLE.COM/v1", true),
        (
            "a host that only starts like this device",
            "http://localhost.example.com/v1",
            true,
        ),
        ("no address at all", "zażółć", false),
    ];
    for (name, address, unencrypted) in rows {
        for provider in ["anthropic", "openai"] {
            let settings = Settings {
                provider: provider.into(),
                base_url: address.into(),
                ..Settings::default()
            };
            assert_eq!(settings.unencrypted(), unencrypted, "{name} / {provider}");
        }
        // The model on the device sends nothing: an address left from another provider is not
        // used.
        let on_device = Settings {
            provider: "local".into(),
            base_url: address.into(),
            ..Settings::default()
        };
        assert!(!on_device.unencrypted(), "{name} / local");
    }
}

#[test]
fn anthropic_requests() {
    let mut request = ask("Cześć");
    request.system = "Odpowiadaj po polsku.".into();
    request.effort = "low".into();
    let http = http_request(&claude(), &request, false).expect("a request");
    assert_eq!(http.method, "POST");
    assert_eq!(http.url, "https://api.anthropic.com/v1/messages");
    assert_eq!(http.header("x-api-key"), "sk-ant-test");
    assert_eq!(http.header("anthropic-version"), "2023-06-01");
    assert_eq!(http.header("content-type"), "application/json");
    assert_eq!(
        http.header("anthropic-beta"),
        "server-side-fallback-2026-07-01"
    );
    assert!(!http.has_header("anthropic-dangerous-direct-browser-access"));
    assert!(http.timeout_ms > 0);
    let body = body_of(&http);
    assert_eq!(body.get("model").to_qstring(), "claude-opus-5-5");
    assert_eq!(body.get("max_tokens").to_integer(), DEFAULT_MAX_TOKENS);
    assert_eq!(body.get("system").to_qstring(), "Odpowiadaj po polsku.");
    assert_eq!(body.get("fallbacks").to_qstring(), "default");
    assert_eq!(body.get("output_config").get("effort").to_qstring(), "low");
    assert_eq!(
        body.get("messages").at(0).get("content").to_qstring(),
        "Cześć"
    );
    assert!(!body.as_object().unwrap().contains_key("temperature")); // refused by the API version
    // A model without server-side fallbacks (Haiku), the browser's header, another address.
    let mut settings = claude();
    settings.model = "claude-haiku-5-5".into();
    settings.browser = true;
    settings.base_url = "https://proxy.example/anthropic/".into();
    let http = http_request(&settings, &ask("x"), false).expect("a request");
    assert_eq!(http.url, "https://proxy.example/anthropic/v1/messages");
    assert!(
        !body_of(&http)
            .as_object()
            .unwrap()
            .contains_key("fallbacks")
    );
    assert!(!http.has_header("anthropic-beta"));
    assert_eq!(
        http.header("anthropic-dangerous-direct-browser-access"),
        "true"
    );
    assert!(!body_of(&http).as_object().unwrap().contains_key("system"));
    // A request's own model wins over the settings'.
    request.model = "claude-sonnet-5-5".into();
    let http = http_request(&settings, &request, false).unwrap();
    assert_eq!(
        body_of(&http).get("model").to_qstring(),
        "claude-sonnet-5-5"
    );
    // Nothing to send without a key.
    let error = http_request(&Settings::default(), &ask("x"), false).unwrap_err();
    assert!(error.contains("no API key"), "{error}");
    // No thinking asked for unless the request wants to show it.
    let http = http_request(&claude(), &ask("x"), false).unwrap();
    assert!(!body_of(&http).as_object().unwrap().contains_key("thinking"));
}

#[test]
fn thinking_shown() {
    let rows: [(&str, &str, bool); 13] = [
        ("Opus 5.5", "claude-opus-5-5", true),
        ("Opus 5", "claude-opus-5", true),
        ("Sonnet 5.5", "claude-sonnet-5-5", true),
        ("Sonnet 5", "claude-sonnet-5", true),
        ("Haiku 5.5", "claude-haiku-5-5", true),
        ("Fable 5.2", "claude-fable-5-2", true),
        ("Mythos 5.1", "claude-mythos-5-1", true),
        // Opus 4.7 / 4.8 think only when asked (it would cost more); older models refuse
        // `display`.
        ("Opus 4.8", "claude-opus-4-8", false),
        ("Opus 4.7", "claude-opus-4-7", false),
        ("Sonnet 4.6", "claude-sonnet-4-6", false),
        ("Haiku 4.5", "claude-haiku-4-5", false),
        ("a look-alike", "claude-opus-50", false),
        ("another provider's", "gpt-test", false),
    ];
    for (name, model, shown) in rows {
        assert_eq!(shows_thinking(model), shown, "{name}");
        let mut request = ask("Pomyśl");
        request.thoughts = true;
        request.model = model.into();
        let http = http_request(&claude(), &request, false).unwrap();
        let body = body_of(&http);
        assert_eq!(
            body.as_object().unwrap().contains_key("thinking"),
            shown,
            "{name}"
        );
        if shown {
            assert_eq!(
                body.get("thinking"),
                &doc(r#"{"type":"adaptive","display":"summarized"}"#),
                "{name}"
            );
        }
        // An OpenAI-compatible API gets nothing of it (its server sends its reasoning by itself).
        let http = http_request(&openai(model), &request, false).unwrap();
        assert!(
            !body_of(&http).as_object().unwrap().contains_key("thinking"),
            "{name}"
        );
    }
}

#[test]
fn thoughts_in_replies() {
    // brulion.ai's thoughts = true.
    let r = request_from(
        &table(vec![("prompt", s("x")), ("thoughts", Variant::Bool(true))]),
        None,
    )
    .unwrap();
    assert!(r.thoughts);
    assert!(
        !request_from(&table(vec![("prompt", s("x"))]), None)
            .unwrap()
            .thoughts
    );
    assert!(refused(
        &table(vec![("prompt", s("x")), ("thoughts", s("tak"))]),
        "thoughts"
    ));
    // Claude's summarised thinking: its blocks' text, the empty ones (display omitted) none.
    let claude_reply = read_reply(
        &claude(),
        &json(
            200,
            r#"{"model":"claude-opus-5-5","stop_reason":"end_turn","content":[
                {"type":"thinking","thinking":"Najpierw zadania.","signature":"c2ln"},
                {"type":"thinking","thinking":"","signature":"c2ln"},
                {"type":"text","text":"Masz dwa."},
                {"type":"thinking","thinking":"  Potem daty. ","signature":"c2ln"}]}"#,
        ),
    );
    assert!(claude_reply.ok);
    assert_eq!(claude_reply.text, "Masz dwa.");
    assert_eq!(claude_reply.thoughts, "Najpierw zadania.\n\nPotem daty.");
    assert_eq!(
        claude_reply.to_variant().get("thoughts"),
        Some(&s(&claude_reply.thoughts))
    );
    // A server's reasoning.
    let server_reply = read_reply(
        &openai("qwen"),
        &json(
            200,
            r#"{"model":"qwen","choices":[{"index":0,"finish_reason":"stop",
                "message":{"role":"assistant","content":"Tak.","reasoning_content":"Sprawdzam."}}]}"#,
        ),
    );
    assert_eq!(server_reply.thoughts, "Sprawdzam.");
    // None: no key in brulion.ai's answer.
    let plain = read_reply(
        &claude(),
        &json(
            200,
            r#"{"model":"m","stop_reason":"end_turn","content":[{"type":"text","text":"x"}]}"#,
        ),
    );
    assert!(plain.thoughts.is_empty());
    assert!(!plain.to_variant().contains_key("thoughts"));
}

#[test]
fn open_ai_compatible_requests() {
    let mut settings = Settings {
        provider: "openai".into(),
        api_key: "sk-test".into(),
        model: "gpt-test".into(),
        ..Settings::default()
    };
    let mut request = ask("Cześć");
    request.system = "Krótko.".into();
    request.max_tokens = 500;
    let http = http_request(&settings, &request, false).unwrap();
    assert_eq!(http.url, "https://api.openai.com/v1/chat/completions");
    assert_eq!(http.header("authorization"), "Bearer sk-test");
    let body = body_of(&http);
    assert_eq!(body.get("model").to_qstring(), "gpt-test");
    let messages = body.get("messages").to_array();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].get("role").to_qstring(), "system");
    assert_eq!(messages[1].get("content").to_qstring(), "Cześć");
    assert_eq!(body.get("max_completion_tokens").to_int(), 500);
    // A server of one's own: no key, its own address, max_tokens.
    settings.api_key.clear();
    settings.base_url = "http://192.168.1.10:11434/v1/".into();
    settings.model = "llama3.2".into();
    let http = http_request(&settings, &request, false).unwrap();
    assert_eq!(http.url, "http://192.168.1.10:11434/v1/chat/completions");
    assert!(!http.has_header("authorization"));
    assert_eq!(body_of(&http).get("max_tokens").to_int(), 500);
    // A model is needed; an address must be one.
    settings.model.clear();
    let error = http_request(&settings, &request, false).unwrap_err();
    assert!(error.contains("no model"), "{error}");
    settings.model = "m".into();
    settings.base_url = "ftp://x".into();
    let error = http_request(&settings, &request, false).unwrap_err();
    assert!(error.contains("not a web address"), "{error}");
}

#[test]
fn answers() {
    let anthropic = claude();
    let mut r = read_reply(
        &anthropic,
        &json(
            200,
            r#"{"model":"claude-opus-5-5","stop_reason":"end_turn","content":[{"type":"thinking","thinking":""},{"type":"text","text":"Żółw "},{"type":"text","text":"to gad."}],"usage":{"input_tokens":12,"output_tokens":7}}"#,
        ),
    );
    assert!(r.ok);
    assert_eq!(r.text, "Żółw to gad.");
    assert_eq!(r.model, "claude-opus-5-5");
    assert_eq!(r.input_tokens, 12);
    assert_eq!(r.output_tokens, 7);
    let v = r.to_variant();
    assert_eq!(v.get("text"), Some(&s("Żółw to gad.")));
    assert!(!v.contains_key("error"));
    // A refusal is an error, never an empty answer.
    r = read_reply(
        &anthropic,
        &json(200, r#"{"stop_reason":"refusal","content":[]}"#),
    );
    assert!(!r.ok);
    assert!(r.error.contains("declined"));
    // HTTP errors with the provider's message; no connection; no answer in time.
    r = read_reply(
        &anthropic,
        &json(
            401,
            r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#,
        ),
    );
    assert_eq!(
        r.error,
        "the API key was refused (HTTP 401): invalid x-api-key"
    );
    assert_eq!(r.to_variant().get("error"), Some(&s(&r.error)));
    r = read_reply(&anthropic, &json(529, "<html>"));
    assert!(
        r.error.starts_with("the provider is overloaded"),
        "{}",
        r.error
    );
    let mut offline = Response {
        network_error: "Host not found".into(),
        ..Response::default()
    };
    assert_eq!(
        read_reply(&anthropic, &offline).error,
        "no connection: Host not found"
    );
    offline.timed_out = true;
    assert!(
        read_reply(&anthropic, &offline)
            .error
            .starts_with("no answer in")
    );
    assert!(!read_reply(&anthropic, &json(200, "nie json")).ok);

    let compatible = Settings {
        provider: "openai".into(),
        ..Settings::default()
    };
    r = read_reply(
        &compatible,
        &json(
            200,
            r#"{"model":"gpt-test","choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"Cześć!","refusal":null}}],"usage":{"prompt_tokens":3,"completion_tokens":2}}"#,
        ),
    );
    assert!(r.ok);
    assert_eq!(r.text, "Cześć!");
    assert_eq!(r.stop_reason, "stop");
    assert_eq!(r.output_tokens, 2);
    r = read_reply(
        &compatible,
        &json(
            200,
            r#"{"choices":[{"message":{"content":null,"refusal":"No."}}]}"#,
        ),
    );
    assert!(!r.ok);
    assert!(r.error.contains("declined"));
    r = read_reply(
        &compatible,
        &json(
            429,
            r#"{"error":{"message":"Rate limit reached","type":"requests"}}"#,
        ),
    );
    assert!(r.error.ends_with("Rate limit reached"), "{}", r.error);
    assert!(!read_reply(&compatible, &json(200, r#"{"choices":[]}"#)).ok);
}

const ANTHROPIC_TURN: &str = r#"[{"type":"thinking","thinking":"","signature":"sig=="},{"type":"text","text":"Szukam."},{"type":"tool_use","id":"toolu_1","name":"search_notes","input":{"query":"żółw"}}]"#;

/// Tools (an agent's loop): a script's table → each provider's request, the assistant's turn sent
/// back verbatim (thinking blocks included), one turn's results in one message, the calls read.
#[test]
fn tools() {
    let schema = m(vec![
        ("type", s("object")),
        (
            "properties",
            m(vec![("query", m(vec![("type", s("string"))]))]),
        ),
        ("required", l(vec![s("query")])),
    ]);
    let tool_table = table(vec![
        ("system", s("Notatki.")),
        (
            "tools",
            l(vec![
                m(vec![
                    ("name", s("search_notes")),
                    ("description", s("Szuka w notatkach.")),
                    ("input", schema),
                ]),
                // `{}` of a script reads as an empty list: an empty object.
                m(vec![
                    ("name", s("today")),
                    ("description", s("Dzisiejsza data.")),
                    ("input", m(vec![("properties", l(vec![]))])),
                ]),
            ]),
        ),
        (
            "messages",
            l(vec![
                user("Co wiem o żółwiach?"),
                m(vec![("role", s("assistant")), ("raw", s(ANTHROPIC_TURN))]),
                m(vec![
                    ("role", s("user")),
                    (
                        "results",
                        l(vec![
                            m(vec![("id", s("toolu_1")), ("content", s("[[Żółw]]: gad"))]),
                            m(vec![
                                ("id", s("toolu_2")),
                                ("content", s("no such page")),
                                ("isError", Variant::Bool(true)),
                            ]),
                        ]),
                    ),
                ]),
            ]),
        ),
    ]);
    let request = request_from(&tool_table, None).expect("a request");
    assert_eq!(request.tools.len(), 2);
    assert_eq!(request.messages.len(), 3);
    assert_eq!(request.messages[2].results.len(), 2);
    assert!(request.messages[2].results[1].is_error);

    let http = http_request(&claude(), &request, false).unwrap();
    let body = body_of(&http);
    let tools = body.get("tools").to_array();
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0].get("name").to_qstring(), "search_notes");
    assert_eq!(
        tools[0]
            .get("input_schema")
            .get("required")
            .at(0)
            .to_qstring(),
        "query"
    );
    assert!(tools[1].get("input_schema").get("properties").is_object());
    assert_eq!(
        tools[1].get("input_schema").get("type").to_qstring(),
        "object"
    );
    // (forced tool use is refused by the current models)
    assert!(!body.as_object().unwrap().contains_key("tool_choice"));
    let messages = body.get("messages").to_array();
    assert_eq!(messages.len(), 3);
    // The assistant's content blocks as they came: the thinking block and its signature too.
    assert_eq!(messages[1].get("content"), &doc(ANTHROPIC_TURN));
    let results = messages[2].get("content").to_array();
    assert_eq!(messages[2].get("role").to_qstring(), "user");
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].get("type").to_qstring(), "tool_result");
    assert_eq!(results[0].get("tool_use_id").to_qstring(), "toolu_1");
    assert_eq!(results[0].get("content").to_qstring(), "[[Żółw]]: gad");
    assert!(!results[0].as_object().unwrap().contains_key("is_error"));
    assert!(results[1].get("is_error").to_bool());

    // An OpenAI-compatible API: functions; the assistant's message as it came; a "tool" message
    // per result.
    let compatible = Settings {
        provider: "openai".into(),
        model: "qwen3".into(),
        base_url: "http://192.168.1.10:11434/v1".into(),
        ..Settings::default()
    };
    // (Built, not written out: the arguments are JSON in a JSON text.)
    let mut function = Object::new();
    function.insert("name", "search_notes");
    function.insert("arguments", "{\"query\":\"żółw\"}");
    let mut call = Object::new();
    call.insert("id", "call_1");
    call.insert("type", "function");
    call.insert("function", Json::Object(function));
    let mut turn = Object::new();
    turn.insert("role", "assistant");
    turn.insert("content", Json::Null);
    turn.insert("tool_calls", Json::Array(vec![Json::Object(call)]));
    let open_ai_turn = to_json(&Json::Object(turn), JsonFormat::Compact);
    let mut second = tool_table.clone();
    let Some(Variant::List(conversation)) = second.get_mut("messages") else {
        panic!("messages");
    };
    conversation[1] = m(vec![("role", s("assistant")), ("raw", s(&open_ai_turn))]);
    let open_ai_request = request_from(&second, None).expect("a request");
    let http = http_request(&compatible, &open_ai_request, false).unwrap();
    let body = body_of(&http);
    let function = body.get("tools").at(0).clone();
    assert_eq!(function.get("type").to_qstring(), "function");
    assert_eq!(
        function.get("function").get("name").to_qstring(),
        "search_notes"
    );
    assert!(function.get("function").get("parameters").is_object());
    let messages = body.get("messages").to_array();
    // system, user, the assistant's message, a tool message per result
    assert_eq!(messages.len(), 5);
    assert_eq!(messages[2], doc(&open_ai_turn));
    assert_eq!(messages[3].get("role").to_qstring(), "tool");
    assert_eq!(messages[3].get("tool_call_id").to_qstring(), "toolu_1");
    assert_eq!(
        messages[4].get("content").to_qstring(),
        "Error: no such page"
    );
    // A turn of the other provider (the provider changed mid-conversation): its text.
    let http = http_request(&claude(), &open_ai_request, false).unwrap();
    assert!(
        body_of(&http)
            .get("messages")
            .at(1)
            .get("content")
            .is_string()
    );

    // Reading the calls: Anthropic's tool_use blocks, the turn to send back.
    let mut reply = read_reply(
        &claude(),
        &json(
            200,
            &format!(
                r#"{{"model":"claude-opus-5-5","stop_reason":"tool_use","content":{ANTHROPIC_TURN}}}"#
            ),
        ),
    );
    assert!(reply.ok);
    assert_eq!(reply.stop_reason, "tool_use");
    assert_eq!(reply.text, "Szukam.");
    assert_eq!(reply.tool_calls.len(), 1);
    assert_eq!(reply.tool_calls[0].id, "toolu_1");
    assert_eq!(reply.tool_calls[0].name, "search_notes");
    assert_eq!(reply.tool_calls[0].input.get("query"), Some(&s("żółw")));
    assert_eq!(parse(&reply.raw).unwrap(), doc(ANTHROPIC_TURN));
    let v = reply.to_variant();
    let Some(Variant::List(calls)) = v.get("toolCalls") else {
        panic!("toolCalls");
    };
    assert_eq!(calls.len(), 1);
    let Variant::Map(first) = &calls[0] else {
        panic!("a call");
    };
    let Some(Variant::Map(input)) = first.get("input") else {
        panic!("an input");
    };
    assert_eq!(input.get("query"), Some(&s("żółw")));
    // The raw text goes back into a request unchanged.
    let raw = v.get("raw").cloned().unwrap();
    assert!(
        request_from(
            &table(vec![(
                "messages",
                l(vec![
                    user("a"),
                    m(vec![("role", s("assistant")), ("raw", raw)]),
                    user("b"),
                ])
            )]),
            None
        )
        .is_ok()
    );
    // An OpenAI-compatible API's tool_calls, their arguments a JSON text.
    reply = read_reply(
        &compatible,
        &json(
            200,
            &format!(
                r#"{{"model":"qwen3","choices":[{{"finish_reason":"tool_calls","message":{open_ai_turn}}}]}}"#
            ),
        ),
    );
    assert!(reply.ok);
    assert_eq!(reply.stop_reason, "tool_calls");
    assert_eq!(reply.tool_calls.len(), 1);
    assert_eq!(reply.tool_calls[0].id, "call_1");
    assert_eq!(reply.tool_calls[0].input.get("query"), Some(&s("żółw")));
    assert_eq!(parse(&reply.raw).unwrap(), doc(&open_ai_turn));
    // Arguments that are no JSON object: no input, the call still named.
    reply = read_reply(
        &compatible,
        &json(
            200,
            r#"{"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[{"id":"c","function":{"name":"today","arguments":"nie json"}}]}}]}"#,
        ),
    );
    assert!(reply.ok);
    assert_eq!(reply.tool_calls.len(), 1);
    assert!(reply.tool_calls[0].input.is_empty());
    // A plain answer has no toolCalls in brulion.ai's table.
    reply = read_reply(
        &claude(),
        &json(
            200,
            r#"{"stop_reason":"end_turn","content":[{"type":"text","text":"Gad."}]}"#,
        ),
    );
    assert!(!reply.to_variant().contains_key("toolCalls"));
    // (The same blocks; the keys in Qt's order.)
    let raw_text = reply.to_variant().get("raw").unwrap().to_qstring();
    assert_eq!(doc(&raw_text), doc(r#"[{"type":"text","text":"Gad."}]"#));

    // Refused, each with why.
    let with_tools = |list: Vec<Variant>| table(vec![("prompt", s("a")), ("tools", l(list))]);
    assert!(refused(
        &with_tools(vec![m(vec![("name", s("szukaj notatek"))])]),
        "letters, digits"
    ));
    assert!(refused(
        &with_tools(vec![m(vec![("name", s("x"))]), m(vec![("name", s("x"))])]),
        "two tools"
    ));
    assert!(refused(
        &with_tools(vec![m(vec![
            ("name", s("x")),
            ("input", m(vec![("type", s("string"))]))
        ])]),
        "type \"object\""
    ));
    assert!(refused(
        &table(vec![("prompt", s("a")), ("tools", s("wszystkie"))]),
        "tools must be a list"
    ));
    assert!(refused(
        &table(vec![(
            "messages",
            l(vec![
                user("a"),
                m(vec![("role", s("assistant")), ("raw", s("nie json"))]),
                user("a")
            ])
        )]),
        "raw"
    ));
    assert!(refused(
        &table(vec![(
            "messages",
            l(vec![m(vec![("role", s("user")), ("results", l(vec![]))])])
        )]),
        "results must be"
    ));
    assert!(refused(
        &table(vec![(
            "messages",
            l(vec![m(vec![
                ("role", s("user")),
                ("results", l(vec![m(vec![("content", s("x"))])]))
            ])])
        )]),
        "call's id"
    ));
    assert!(refused(
        &table(vec![(
            "messages",
            l(vec![
                user("a"),
                m(vec![("role", s("assistant")), ("raw", s(ANTHROPIC_TURN))])
            ])
        )]),
        "last message must be the user's"
    ));
    // Results count toward the request's length.
    assert!(refused(
        &table(vec![(
            "messages",
            l(vec![m(vec![
                ("role", s("user")),
                (
                    "results",
                    l(vec![m(vec![
                        ("id", s("t")),
                        ("content", s(&"a".repeat(MAX_REQUEST_CHARS + 1)))
                    ])])
                )
            ])])
        )]),
        "too long"
    ));
}

/// A picture loader that knows two pictures and how often it was asked.
#[derive(Debug, Default)]
struct Pictures {
    asked: RefCell<Vec<String>>,
}

impl Pictures {
    fn load(&self, name: &str) -> Result<Image, String> {
        self.asked.borrow_mut().push(name.into());
        if name == "paragon.jpg" {
            return Ok(Image {
                data: b"\xff\xd8 paragon".to_vec(),
                media_type: "image/jpeg".into(),
            });
        }
        if name == "Zdjęcia/żółw.png" {
            return Ok(Image {
                data: b"\x89PNG zolw".to_vec(),
                media_type: "image/png".into(),
            });
        }
        Err("no such picture in the notebook".into())
    }
}

fn refused_with(table: &VariantMap, why: &str, pictures: Option<&Pictures>) -> bool {
    let loader = |name: &str| pictures.expect("a loader").load(name);
    let result = match pictures {
        Some(_) => request_from(table, Some(&loader)),
        None => request_from(table, None),
    };
    match result {
        Err(error) => {
            assert!(error.contains(why), "got: {error} (wanted: {why})");
            true
        }
        Ok(_) => false,
    }
}

#[test]
fn pictures_in_requests() {
    let pictures = Pictures::default();
    let loader = |name: &str| pictures.load(name);
    // With a prompt.
    let r = request_from(
        &table(vec![
            ("prompt", s("Co jest na paragonie?")),
            ("images", l(vec![s("paragon.jpg"), s(" Zdjęcia/żółw.png ")])),
        ]),
        Some(&loader),
    )
    .expect("a request");
    assert_eq!(r.messages.len(), 1);
    assert_eq!(r.messages[0].content, "Co jest na paragonie?");
    assert_eq!(r.messages[0].images.len(), 2);
    assert_eq!(
        r.messages[0].images[0],
        Image {
            data: b"\xff\xd8 paragon".to_vec(),
            media_type: "image/jpeg".into()
        }
    );
    assert_eq!(r.messages[0].images[1].media_type, "image/png");
    assert_eq!(
        *pictures.asked.borrow(),
        ["paragon.jpg", "Zdjęcia/żółw.png"]
    );
    // In a user's message of a conversation (its text may be empty).
    let r = request_from(
        &table(vec![(
            "messages",
            l(vec![
                user("a"),
                m(vec![("role", s("assistant")), ("content", s("b"))]),
                m(vec![
                    ("role", s("user")),
                    ("content", s("")),
                    ("images", l(vec![s("paragon.jpg")])),
                ]),
            ]),
        )]),
        Some(&loader),
    )
    .expect("a request");
    assert!(r.messages[0].images.is_empty());
    assert_eq!(r.messages[2].images.len(), 1);

    let one = table(vec![
        ("prompt", s("?")),
        ("images", l(vec![s("paragon.jpg")])),
    ]);
    // Nowhere to load pictures from (brulion-cli, a test).
    assert!(refused_with(&one, "cannot be sent from here", None));
    // A picture the notebook does not have: the loader's reason, with the name.
    assert!(refused_with(
        &table(vec![("prompt", s("?")), ("images", l(vec![s("brak.jpg")]))]),
        "the picture \"brak.jpg\": no such picture in the notebook",
        Some(&pictures)
    ));
    assert!(refused_with(
        &table(vec![("prompt", s("?")), ("images", s("paragon.jpg"))]),
        "a list of picture names",
        Some(&pictures)
    ));
    assert!(refused_with(
        &table(vec![("prompt", s("?")), ("images", l(vec![i(7)]))]),
        "a list of picture names",
        Some(&pictures)
    ));
    assert!(refused_with(
        &table(vec![("prompt", s("?")), ("images", l(vec![s("  ")]))]),
        "a list of picture names",
        Some(&pictures)
    ));
    let many: Vec<Variant> = (0..=MAX_REQUEST_IMAGES).map(|_| s("paragon.jpg")).collect();
    assert!(refused_with(
        &table(vec![("prompt", s("?")), ("images", l(many))]),
        "at most 8 pictures",
        Some(&pictures)
    ));
    // Only the user shows pictures.
    assert!(refused_with(
        &table(vec![(
            "messages",
            l(vec![
                user("a"),
                m(vec![
                    ("role", s("assistant")),
                    ("content", s("b")),
                    ("images", l(vec![s("paragon.jpg")]))
                ]),
                user("c"),
            ])
        )]),
        "only a user's message has pictures",
        Some(&pictures)
    ));
    // No pictures asked for: no loader needed.
    assert!(request_from(&table(vec![("prompt", s("?"))]), None).is_ok());
}

#[test]
fn pictures_in_http_requests() {
    let mut request = ask("Co to?");
    request.messages[0].images = vec![
        Image {
            data: b"JPEG bytes".to_vec(),
            media_type: "image/jpeg".into(),
        },
        Image {
            data: b"PNG bytes".to_vec(),
            media_type: "image/png".into(),
        },
    ];
    // Claude: image blocks (base64), then the text.
    let http = http_request(&claude(), &request, false).unwrap();
    let content = body_of(&http)
        .get("messages")
        .at(0)
        .get("content")
        .to_array();
    assert_eq!(content.len(), 3);
    assert_eq!(content[0].get("type").to_qstring(), "image");
    let source = content[0].get("source");
    assert_eq!(source.get("type").to_qstring(), "base64");
    assert_eq!(source.get("media_type").to_qstring(), "image/jpeg");
    assert_eq!(
        brulion_qt::base64::decode_lenient(source.get("data").to_qstring().as_bytes()),
        b"JPEG bytes"
    );
    assert_eq!(
        content[1].get("source").get("media_type").to_qstring(),
        "image/png"
    );
    assert_eq!(content[2].get("type").to_qstring(), "text");
    assert_eq!(content[2].get("text").to_qstring(), "Co to?");

    // An OpenAI-compatible API: image_url parts with data: addresses, then the text.
    let compatible = Settings {
        provider: "openai".into(),
        model: "llava".into(),
        base_url: "http://192.168.1.10:11434/v1".into(),
        ..Settings::default()
    };
    let http = http_request(&compatible, &request, false).unwrap();
    let content = body_of(&http)
        .get("messages")
        .at(0)
        .get("content")
        .to_array();
    assert_eq!(content.len(), 3);
    assert_eq!(content[0].get("type").to_qstring(), "image_url");
    assert_eq!(
        content[0].get("image_url").get("url").to_qstring(),
        format!(
            "data:image/jpeg;base64,{}",
            brulion_qt::base64::encode(b"JPEG bytes")
        )
    );
    assert_eq!(
        content[1].get("image_url").get("url").to_qstring(),
        format!(
            "data:image/png;base64,{}",
            brulion_qt::base64::encode(b"PNG bytes")
        )
    );
    assert_eq!(content[2].get("text").to_qstring(), "Co to?");

    // A picture alone: no empty text part.
    request.messages[0].content.clear();
    let http = http_request(&claude(), &request, false).unwrap();
    assert_eq!(
        body_of(&http)
            .get("messages")
            .at(0)
            .get("content")
            .to_array()
            .len(),
        2
    );
    // A message without pictures is a plain text, as before.
    let http = http_request(&claude(), &ask("x"), false).unwrap();
    assert!(
        body_of(&http)
            .get("messages")
            .at(0)
            .get("content")
            .is_string()
    );
}

#[test]
fn the_model_on_the_device() {
    // The provider "local": a model the app knows, no key, no address.
    let mut local = Settings {
        provider: "local".into(),
        ..Settings::default()
    };
    assert_eq!(local.check(), Ok(()));
    local.model = "lfm3-1.7b".into();
    assert!(local.usable());
    local.model = "claude-opus-5-5".into(); // left from another provider
    let why = local.check().unwrap_err();
    assert!(
        why.contains("no such model on this device") && why.contains("claude-opus-5-5"),
        "{why}"
    );
    assert!(!default_model("local").is_empty());
    assert!(local_model(&default_model("local")).is_some());
    // Nothing goes to the network for it.
    local.model.clear();
    let error = http_request(&local, &ask("x"), false).unwrap_err();
    assert!(error.contains("no network request"), "{error}");

    // The client hands the request to the model on the device …
    let event_loop = EventLoop::new();
    let transport = FakeTransport::new();
    let device = FakeLocal::new(event_loop.post());
    let mut client = Client::new(Transport::Plain(transport.clone()), event_loop.post());
    let backend: Rc<dyn LocalBackend> = device.clone();
    client.set_local(Some(backend));
    let got = Got::default();
    let mut request = ask("Co słychać?");
    request.messages[0].images.push(Image {
        data: b"JPEG".to_vec(),
        media_type: "image/jpeg".into(),
    });
    client.send(&local, &request, got.done(), None);
    assert_eq!(got.calls(), 0);
    event_loop.run();
    assert_eq!(got.calls(), 1);
    assert!(got.last().ok);
    assert_eq!(got.last().text, "Z urządzenia.");
    assert_eq!(device.requests.lock().unwrap().len(), 1);
    assert_eq!(
        device.requests.lock().unwrap()[0].messages[0].content,
        "Co słychać?"
    );
    assert_eq!(
        device.requests.lock().unwrap()[0].messages[0].images.len(),
        1
    );
    assert_eq!(transport.sent_count(), 0);
    // … other providers still go to the network …
    transport.answer(
        200,
        br#"{"model":"claude-opus-5-5","stop_reason":"end_turn","content":[{"type":"text","text":"OK"}]}"#,
    );
    client.send(&claude(), &ask("x"), got.done(), None);
    transport.flush();
    event_loop.run();
    assert_eq!(got.calls(), 2);
    assert_eq!(got.last().text, "OK");
    assert_eq!(transport.sent_count(), 1);
    assert_eq!(device.requests.lock().unwrap().len(), 1);
    // … a model the app does not know is an error, as is a build without a model runner.
    local.model = "gpt".into();
    client.send(&local, &ask("x"), got.done(), None);
    event_loop.run();
    assert_eq!(got.calls(), 3);
    assert!(!got.last().ok);
    assert!(
        got.last().error.contains("no such model on this device"),
        "{}",
        got.last().error
    );
    local.model.clear();
    let bare = Client::new(Transport::Plain(transport.clone()), event_loop.post());
    bare.send(&local, &ask("x"), got.done(), None);
    assert_eq!(got.calls(), 3);
    event_loop.run();
    assert_eq!(got.calls(), 4);
    assert!(!got.last().ok);
    assert!(
        got.last().error.contains("runs no model on the device"),
        "{}",
        got.last().error
    );
    assert_eq!(transport.sent_count(), 1);
}

#[test]
fn streamed_requests() {
    // Asked to stream: Anthropic's "stream", an OpenAI-compatible API's too, with the counts.
    let anthropic = http_request(&claude(), &ask("Hej"), true).unwrap();
    assert!(body_of(&anthropic).get("stream").to_bool());
    assert!(anthropic.timeout_while_idle);
    let compatible = Settings {
        provider: "openai".into(),
        model: "qwen".into(),
        base_url: "http://localhost:8080/v1".into(),
        ..Settings::default()
    };
    let streamed = http_request(&compatible, &ask("Hej"), true).unwrap();
    assert!(body_of(&streamed).get("stream").to_bool());
    assert!(
        body_of(&streamed)
            .get("stream_options")
            .get("include_usage")
            .to_bool()
    );
    // Not asked: neither (brulion.ai's requests stay as they were).
    let plain = http_request(&compatible, &ask("Hej"), false).unwrap();
    assert!(!body_of(&plain).as_object().unwrap().contains_key("stream"));
    assert!(
        !body_of(&plain)
            .as_object()
            .unwrap()
            .contains_key("stream_options")
    );
    assert!(!plain.timeout_while_idle);
}

// ---- Streams ----------------------------------------------------------------------------------------

/// `text` cut into pieces at the given byte offsets (inside a letter too).
fn cut_at(text: &[u8], at: &[usize]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut from = 0;
    for &to in at {
        out.push(text[from..to].to_vec());
        from = to;
    }
    out.push(text[from..].to_vec());
    out
}

/// Every way to cut `text` in two, and byte by byte: the reader sees the same events.
fn cuttings(text: &[u8]) -> Vec<Vec<Vec<u8>>> {
    let mut out: Vec<Vec<Vec<u8>>> = (1..text.len())
        .step_by(7)
        .map(|i| cut_at(text, &[i]))
        .collect();
    let bytes: Vec<usize> = (1..text.len()).collect();
    out.push(cut_at(text, &bytes));
    out
}

/// A streamed Anthropic answer: thoughts, Polish words, a tool call whose input comes in parts.
fn anthropic_stream() -> Vec<u8> {
    let mut stream = String::new();
    stream += "event: message_start\r\n";
    stream += r#"data: {"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","model":"claude-opus-5-5","content":[],"stop_reason":null,"usage":{"input_tokens":120,"output_tokens":1}}}"#;
    stream += "\r\n\r\n";
    stream += ": a comment, and a ping\n";
    stream += "event: ping\ndata: {\"type\": \"ping\"}\n\n";
    let events: [(&str, &str); 12] = [
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Szukam zadań"}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"c2lnbg=="}}"#,
        ),
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":0}"#,
        ),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Zaraz sprawdzę "}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"żółte karteczki."}}"#,
        ),
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":1}"#,
        ),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"toolu_1","name":"search_notes","input":{}}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"query\": \"karte"}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"czki\"}"}}"#,
        ),
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":2}"#,
        ),
    ];
    for (name, data) in events {
        stream += &format!("event: {name}\ndata: {data}\n\n");
    }
    stream += "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":42}}\n\n";
    stream += "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
    stream.into_bytes()
}

/// A streamed OpenAI-compatible answer (llama.cpp's server): thoughts, words, a call in parts.
fn open_ai_stream() -> Vec<u8> {
    let events: [&str; 10] = [
        r#"{"id":"c1","object":"chat.completion.chunk","model":"qwen","choices":[{"index":0,"delta":{"role":"assistant","content":null}}]}"#,
        r#"{"model":"qwen","choices":[{"index":0,"delta":{"reasoning_content":"Użytkownik pyta"}}]}"#,
        r#"{"model":"qwen","choices":[{"index":0,"delta":{"reasoning_content":" o zakupy."}}]}"#,
        r#"{"model":"qwen","choices":[{"index":0,"delta":{"content":"Sprawdzę "}}]}"#,
        r#"{"model":"qwen","choices":[{"index":0,"delta":{"content":"listę."}}]}"#,
        r#"{"model":"qwen","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_7","type":"function","function":{"name":"read_page","arguments":""}}]}}]}"#,
        r#"{"model":"qwen","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"name\":"}}]}}]}"#,
        r#"{"model":"qwen","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":" \"Zakupy\"}"}}]}}]}"#,
        r#"{"model":"qwen","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
        r#"{"model":"qwen","choices":[],"usage":{"prompt_tokens":300,"completion_tokens":25}}"#,
    ];
    let mut stream = String::new();
    for data in events {
        stream += &format!("data: {data}\n\n");
    }
    stream += "data: [DONE]\n\n";
    stream.into_bytes()
}

fn sse(data: &[&str]) -> Vec<u8> {
    data.iter()
        .map(|d| format!("data: {d}\n\n"))
        .collect::<String>()
        .into_bytes()
}

fn response(status: u16, body: &[u8]) -> Response {
    Response::new(status, body)
}

#[test]
fn anthropic_streams() {
    // However the body is cut — inside a letter, between \r and \n —, the reader sees the same:
    // the thoughts and the words as they come, then the answer read_reply would read.
    let stream = anthropic_stream();
    for pieces in cuttings(&stream) {
        let mut reader = StreamReader::new("anthropic");
        let mut seen: Vec<Partial> = Vec::new();
        for piece in &pieces {
            if reader.feed(piece) {
                seen.push(reader.partial().clone());
            }
        }
        assert_eq!(reader.partial().thoughts, "Szukam zadań");
        assert_eq!(reader.partial().text, "Zaraz sprawdzę żółte karteczki.");
        assert!(!seen.is_empty() && seen.len() <= 3);
        assert!(reader.error().is_empty());
        if pieces.len() > 2 {
            // byte by byte: every change on its own
            assert_eq!(seen.len(), 3); // the thoughts, then the words in two steps
            assert_eq!(
                seen[0],
                Partial {
                    thoughts: "Szukam zadań".into(),
                    ..Partial::default()
                }
            );
            assert_eq!(seen[1].text, "Zaraz sprawdzę ");
        }
    }
    let reply = read_stream(&claude(), &response(200, &stream));
    assert!(reply.ok, "{}", reply.error);
    assert_eq!(reply.text, "Zaraz sprawdzę żółte karteczki.");
    assert_eq!(reply.model, "claude-opus-5-5");
    assert_eq!(reply.stop_reason, "tool_use");
    assert_eq!(reply.input_tokens, 120);
    assert_eq!(reply.output_tokens, 42);
    assert_eq!(reply.tool_calls.len(), 1);
    assert_eq!(reply.tool_calls[0].id, "toolu_1");
    assert_eq!(reply.tool_calls[0].name, "search_notes");
    assert_eq!(
        reply.tool_calls[0].input,
        table(vec![("query", s("karteczki"))])
    );
    // The turn as the provider gives it at once: the thinking block with its signature.
    let raw = parse(&reply.raw).unwrap().to_array();
    assert_eq!(raw.len(), 3);
    assert_eq!(
        raw[0],
        doc(r#"{"type":"thinking","thinking":"Szukam zadań","signature":"c2lnbg=="}"#)
    );
    assert_eq!(raw[2].get("input"), &doc(r#"{"query":"karteczki"}"#));
}

#[test]
fn anthropic_streams_edge_cases() {
    // A call without arguments: its input is {}.
    let no_input = sse(&[
        r#"{"type":"message_start","message":{"model":"claude-opus-5-5","usage":{"input_tokens":5}}}"#,
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t","name":"list_pages","input":{}}}"#,
        r#"{"type":"content_block_stop","index":0}"#,
        r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":9}}"#,
    ]);
    let mut reply = read_stream(&claude(), &response(200, &no_input));
    assert!(reply.ok);
    assert_eq!(reply.tool_calls.len(), 1);
    assert_eq!(reply.tool_calls[0].input, VariantMap::new());

    // A fallback in the middle (the server's: another model goes on on the same stream): the
    // declined part's thinking and tool call are not sent back, its words stay the start.
    let fallback = sse(&[
        r#"{"type":"message_start","message":{"model":"claude-opus-4-8","usage":{"input_tokens":5}}}"#,
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
        r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hm"}}"#,
        r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":"Zacz"}}"#,
        r#"{"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"t","name":"read_page","input":{}}}"#,
        r#"{"type":"content_block_start","index":3,"content_block":{"type":"fallback","model":"claude-opus-4-8"}}"#,
        r#"{"type":"content_block_start","index":4,"content_block":{"type":"text","text":""}}"#,
        r#"{"type":"content_block_delta","index":4,"delta":{"type":"text_delta","text":"ynam."}}"#,
        r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":9}}"#,
    ]);
    reply = read_stream(&claude(), &response(200, &fallback));
    assert!(reply.ok);
    assert_eq!(reply.text, "Zaczynam.");
    assert!(reply.tool_calls.is_empty());
    let types: Vec<String> = parse(&reply.raw)
        .unwrap()
        .to_array()
        .iter()
        .map(|b| b.get("type").to_qstring())
        .collect();
    assert_eq!(types, ["text", "fallback", "text"]);

    // An error in the stream: an error, not a cut answer.
    let overloaded = b"data: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-opus-5-5\"}}\n\nevent: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n";
    reply = read_stream(&claude(), &response(200, overloaded));
    assert!(!reply.ok);
    assert_eq!(reply.error, "the provider stopped the answer: Overloaded");
    // A refusal: as one that came at once.
    reply = read_stream(
        &claude(),
        &response(
            200,
            b"data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"refusal\"}}\n\n",
        ),
    );
    assert!(!reply.ok);
    assert!(reply.error.contains("declined"));
    // An HTTP error's JSON, and a server that answered at once although asked to stream.
    reply = read_stream(
        &claude(),
        &json(
            401,
            r#"{"type":"error","error":{"type":"authentication_error","message":"bad key"}}"#,
        ),
    );
    assert!(!reply.ok);
    assert!(reply.error.contains("API key"));
    reply = read_stream(
        &claude(),
        &json(
            200,
            r#"{"model":"m","stop_reason":"end_turn","content":[{"type":"text","text":"Od razu."}]}"#,
        ),
    );
    assert!(reply.ok);
    assert_eq!(reply.text, "Od razu.");
    // No connection.
    reply = read_stream(&claude(), &Response::default());
    assert!(!reply.ok);
    assert!(reply.error.starts_with("no connection"));
}

#[test]
fn open_ai_compatible_streams() {
    let compatible = openai("");
    let stream = open_ai_stream();
    for pieces in cuttings(&stream) {
        let mut reader = StreamReader::new(&compatible.provider);
        for piece in &pieces {
            reader.feed(piece);
        }
        assert_eq!(
            *reader.partial(),
            Partial {
                text: "Sprawdzę listę.".into(),
                thoughts: "Użytkownik pyta o zakupy.".into(),
                ..Partial::default()
            }
        );
    }
    let reply = read_stream(&compatible, &response(200, &stream));
    assert!(reply.ok, "{}", reply.error);
    assert_eq!(reply.text, "Sprawdzę listę.");
    assert_eq!(reply.model, "qwen");
    assert_eq!(reply.stop_reason, "tool_calls");
    assert_eq!(reply.input_tokens, 300);
    assert_eq!(reply.output_tokens, 25);
    assert_eq!(reply.tool_calls.len(), 1);
    assert_eq!(reply.tool_calls[0].id, "call_7");
    assert_eq!(reply.tool_calls[0].name, "read_page");
    assert_eq!(
        reply.tool_calls[0].input,
        table(vec![("name", s("Zakupy"))])
    );
    // The message sent back as the server wrote it: its thoughts under the server's name.
    let raw = parse(&reply.raw).unwrap();
    assert_eq!(
        raw.get("reasoning_content").to_qstring(),
        "Użytkownik pyta o zakupy."
    );
    assert_eq!(
        raw.get("tool_calls")
            .at(0)
            .get("function")
            .get("arguments")
            .to_qstring(),
        "{\"name\": \"Zakupy\"}"
    );

    // Only tool calls: content null, as at once. OpenRouter's "reasoning"; an error event.
    let calls = sse(&[
        r#"{"model":"m","choices":[{"index":0,"delta":{"reasoning":"hmm","tool_calls":[{"id":"a","function":{"name":"list_pages","arguments":"{}"}}]}}]}"#,
        r#"{"model":"m","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
    ]);
    let only_calls = parse(&read_stream(&compatible, &response(200, &calls)).raw).unwrap();
    assert!(only_calls.get("content").is_null());
    assert_eq!(only_calls.get("reasoning").to_qstring(), "hmm");
    let failed = read_stream(
        &compatible,
        &response(
            200,
            b"data: {\"error\":{\"message\":\"model unloaded\"}}\n\n",
        ),
    );
    assert_eq!(
        failed.error,
        "the provider stopped the answer: model unloaded"
    );
}

#[test]
fn client_streams_and_stops() {
    // With a `partial`, the request streams: the words as they come, then the reply.
    let event_loop = EventLoop::new();
    let transport = FakeTransport::new();
    let stream = anthropic_stream();
    transport.stream(cut_at(&stream, &[300, 900, 1400]));
    let client = Client::new(Transport::Streaming(transport.clone()), event_loop.post());
    let got = Got::default();
    let seen = Seen::default();
    client.send(
        &claude(),
        &ask("Co mam?"),
        got.done(),
        Some(seen.callback()),
    );
    transport.flush();
    event_loop.run();
    assert_eq!(got.calls(), 1);
    assert!(got.last().ok);
    assert_eq!(got.last().tool_calls.len(), 1);
    assert!(!seen.list().is_empty());
    assert_eq!(
        seen.list().last().unwrap(),
        &Partial {
            text: "Zaraz sprawdzę żółte karteczki.".into(),
            thoughts: "Szukam zadań".into(),
            ..Partial::default()
        }
    );
    assert!(
        parse(&transport.sent.lock().unwrap()[0].body)
            .unwrap()
            .get("stream")
            .to_bool()
    );

    // Stopped on its way: "stopped" at once (from the event loop), the connection closed,
    // nothing more of it — no partial, no second `done`.
    let seen = Seen::default();
    let got = Got::default();
    let pending = client.send(
        &claude(),
        &ask("Co mam?"),
        got.done(),
        Some(seen.callback()),
    );
    pending.stop();
    assert!(pending.stopped());
    assert!(transport.aborted.load(Ordering::SeqCst));
    assert_eq!(got.calls(), 0);
    event_loop.run();
    assert_eq!(got.calls(), 1);
    assert_eq!(got.last().error, "stopped");
    transport.flush();
    event_loop.run();
    assert_eq!(got.calls(), 1);
    assert!(seen.list().is_empty());
    pending.stop(); // (again: nothing)
    event_loop.run();
    assert_eq!(got.calls(), 1);

    // Without a partial nothing streams (brulion.ai's requests).
    transport.answer(
        200,
        br#"{"model":"m","stop_reason":"end_turn","content":[{"type":"text","text":"x"}]}"#,
    );
    client.send(&claude(), &ask("x"), got.done(), None);
    let last = transport.sent.lock().unwrap().last().cloned().unwrap();
    assert!(
        !parse(&last.body)
            .unwrap()
            .as_object()
            .unwrap()
            .contains_key("stream")
    );
    transport.flush();
    event_loop.run();
    assert_eq!(got.calls(), 2);
}

#[test]
fn client_hands_the_model_on_the_device_its_watchers() {
    let event_loop = EventLoop::new();
    let local = FakeLocal::new(event_loop.post());
    let transport = FakeTransport::new();
    let mut client = Client::new(Transport::Plain(transport), event_loop.post());
    let backend: Rc<dyn LocalBackend> = local.clone();
    client.set_local(Some(backend));
    let device = Settings {
        provider: "local".into(),
        ..Settings::default()
    };
    let got = Got::default();
    let pending = client.send(
        &device,
        &ask("Hej"),
        got.done(),
        Some(Seen::default().callback()),
    );
    assert_eq!(*local.partials.lock().unwrap(), [true]);
    let stopped = local.stopped.lock().unwrap().clone().expect("a flag");
    assert!(!stopped.load(Ordering::SeqCst));
    pending.stop(); // the model on the device sees it
    assert!(stopped.load(Ordering::SeqCst));
    event_loop.run();
    assert_eq!(got.calls(), 1);
    event_loop.run();
    assert_eq!(got.calls(), 1); // (its own answer, late, is dropped)
    client.send(&device, &ask("Hej"), got.done(), None);
    assert_eq!(*local.partials.lock().unwrap(), [true, false]);
    event_loop.run();
    assert_eq!(got.calls(), 2);
}

#[test]
fn client_over_a_transport() {
    let event_loop = EventLoop::new();
    let transport = FakeTransport::new();
    transport.answer(
        200,
        br#"{"model":"claude-opus-5-5","stop_reason":"end_turn","content":[{"type":"text","text":"OK"}]}"#,
    );
    let client = Client::new(Transport::Plain(transport.clone()), event_loop.post());
    let got = Got::default();
    client.send(&claude(), &ask("Say OK."), got.done(), None);
    assert_eq!(got.calls(), 0); // from the event loop
    transport.flush();
    event_loop.run();
    assert_eq!(got.calls(), 1);
    assert!(got.last().ok);
    assert_eq!(got.last().text, "OK");
    assert_eq!(transport.sent_count(), 1);
    // Settings that cannot send: an error, still from the event loop, nothing sent.
    client.send(&Settings::default(), &ask("x"), got.done(), None);
    assert_eq!(got.calls(), 1);
    event_loop.run();
    assert_eq!(got.calls(), 2);
    assert!(!got.last().ok);
    assert!(got.last().error.contains("no API key"));
    assert_eq!(transport.sent_count(), 1);
}

#[test]
fn a_tool_name_with_a_final_newline_is_one() {
    // `QRegularExpression`'s `$` also matches before a final "\n": the C++ takes "a\n" as a name.
    let tools = |name: &str| {
        table(vec![
            ("prompt", s("a")),
            ("tools", l(vec![m(vec![("name", s(name))])])),
        ])
    };
    assert!(request_from(&tools("a\n"), None).is_ok());
    assert!(request_from(&tools("a\n\n"), None).is_err());
    assert!(request_from(&tools(&"a".repeat(64)), None).is_ok());
    assert!(request_from(&tools(&"a".repeat(65)), None).is_err());
    assert!(request_from(&tools(""), None).is_err());
}

#[test]
fn a_long_provider_message_is_cut_between_letters() {
    // The message is cut at 400 UTF-16 units (399 and "…"). Emoji take two units: the C++ keeps
    // the first half of one that straddles the cut, which a `String` cannot hold (the facade
    // would make it U+FFFD); here the whole letter is left out.
    let message = "😀".repeat(300);
    let body = format!(r#"{{"error":{{"message":"{message}"}}}}"#);
    let r = read_reply(&claude(), &json(400, &body));
    let shown = r
        .error
        .strip_prefix("the request was refused (HTTP 400): ")
        .expect("a prefix");
    assert_eq!(shown.chars().filter(|c| *c == '😀').count(), 199);
    assert!(shown.ends_with("😀…"));
    // A message of exactly 400 units is shown whole.
    let r = read_reply(
        &claude(),
        &json(
            400,
            &format!(r#"{{"error":{{"message":"{}"}}}}"#, "a".repeat(400)),
        ),
    );
    assert!(r.error.ends_with(&"a".repeat(400)));
}

#[test]
fn openai_stream_does_not_duplicate_both_reasoning_fields() {
    let compatible = openai("");
    let stream = sse(&[
        r#"{"model":"proxy-r1","choices":[{"index":0,"delta":{"reasoning_content":"Myślę o żółwiu.","reasoning":"Myślę o żółwiu."}}]}"#,
        r#"{"model":"proxy-r1","choices":[{"index":0,"delta":{"reasoning_content":" Sprawdzam.","reasoning":"Sprawdzam."}}]}"#,
        r#"{"model":"proxy-r1","choices":[{"index":0,"delta":{"content":"Gotowe!"}}]}"#,
        r#"{"model":"proxy-r1","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}"#,
    ]);
    let mut reader = StreamReader::new(&compatible.provider);
    reader.feed(&stream);
    assert_eq!(reader.partial().thoughts, "Myślę o żółwiu. Sprawdzam.");
    assert_eq!(reader.partial().text, "Gotowe!");
    let reply = read_stream(&compatible, &response(200, &stream));
    assert!(reply.ok, "{}", reply.error);
    assert_eq!(reply.text, "Gotowe!");
    let raw = parse(&reply.raw).unwrap();
    assert_eq!(
        raw.get("reasoning_content").to_qstring(),
        "Myślę o żółwiu. Sprawdzam."
    );
}

#[test]
fn openai_stream_parses_ollama_single_chunk_duplicate_index_object_args_and_null_id() {
    let compatible = openai("http://127.0.0.1:11434/v1");

    // 1. Ollama multi-tool chunk where every call omits `index` or reuses `index: 0` with
    //    distinct ids and complete arguments in one chunk (plus object arguments).
    let duplicate_index_stream = sse(&[
        r#"{"model":"lfm3:1.7b-bf16","choices":[{"index":0,"delta":{"role":"assistant","content":"","tool_calls":[{"index":0,"id":"call_a","type":"function","function":{"name":"search_notes","arguments":"{\"query\":\"plan\"}"}}]}}]}"#,
        r#"{"model":"lfm3:1.7b-bf16","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_b","type":"function","function":{"name":"read_note","arguments":{"pageId":"Plan.md"}}}]}}]}"#,
        r#"{"model":"lfm3:1.7b-bf16","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
    ]);
    let reply = read_stream(&compatible, &response(200, &duplicate_index_stream));
    assert!(reply.ok, "{}", reply.error);
    assert_eq!(reply.tool_calls.len(), 2);
    assert_eq!(reply.tool_calls[0].id, "call_a");
    assert_eq!(reply.tool_calls[0].name, "search_notes");
    assert_eq!(reply.tool_calls[0].input.get("query"), Some(&s("plan")));
    assert_eq!(reply.tool_calls[1].id, "call_b");
    assert_eq!(reply.tool_calls[1].name, "read_note");
    assert_eq!(reply.tool_calls[1].input.get("pageId"), Some(&s("Plan.md")));

    // 2. Continuation chunk with `id: null` and no `index` must append to the existing call, not
    //    spawn a broken empty-name call.
    let null_id_stream = sse(&[
        r#"{"model":"lfm3:1.7b-bf16","choices":[{"index":0,"delta":{"tool_calls":[{"id":"call_1","function":{"name":"search_notes","arguments":"{\"query\":"}}]}}]}"#,
        r#"{"model":"lfm3:1.7b-bf16","choices":[{"index":0,"delta":{"tool_calls":[{"id":null,"function":{"arguments":"\"zażółć\"}"}}]}}]}"#,
        r#"{"model":"lfm3:1.7b-bf16","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
    ]);
    let reply = read_stream(&compatible, &response(200, &null_id_stream));
    assert!(reply.ok, "{}", reply.error);
    assert_eq!(reply.tool_calls.len(), 1);
    assert_eq!(reply.tool_calls[0].id, "call_1");
    assert_eq!(reply.tool_calls[0].name, "search_notes");
    assert_eq!(reply.tool_calls[0].input.get("query"), Some(&s("zażółć")));

    // 3. Single chunk without `index` or `id` synthesizes a stable id shared between `tool_calls`
    //    and `raw` so follow-up `role: "tool"` messages match.
    let idless_stream = sse(&[
        r#"{"model":"lfm3:1.7b-bf16","choices":[{"index":0,"delta":{"tool_calls":[{"function":{"name":"list_notes","arguments":"{\"limit\":5}"}}]}}]}"#,
        r#"{"model":"lfm3:1.7b-bf16","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
    ]);
    let reply = read_stream(&compatible, &response(200, &idless_stream));
    assert!(reply.ok, "{}", reply.error);
    assert_eq!(reply.tool_calls.len(), 1);
    assert_eq!(reply.tool_calls[0].id, "call_0");
    assert_eq!(reply.tool_calls[0].name, "list_notes");
    let raw = parse(&reply.raw).unwrap();
    assert_eq!(raw.get("tool_calls").at(0).get("id").to_qstring(), "call_0");
}
