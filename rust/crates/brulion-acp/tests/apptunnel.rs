//! `tst_acp_apptunnel.cpp`: the app's live tools for an agent on another computer.

mod common;

use brulion_acp::{
    APP_META_KEY, APP_METHOD, APP_SCOPE_CHAT, APP_SCOPE_CONTROL, AppAnswer, AppCall, AppSession,
    Block, ClientEvent, MAX_APP_ANSWER_BYTES, MAX_APP_CALL_BYTES, MAX_APP_HANDLE_CHARS,
    METHOD_NOT_FOUND, TurnInput, app_answer_message, take_app_session, with_app_session,
};
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use common::{Agent, at, j, jo, q, s};

fn request(method: &str, params: Object) -> Object {
    let mut o = Object::new();
    o.insert("jsonrpc", "2.0");
    o.insert("id", 7);
    o.insert("method", method);
    o.insert("params", params);
    o
}

/// The params of a call, `over` (a JSON object's text) replacing its keys and `without` taken out.
fn call_params(over: &str, without: &[&str]) -> Object {
    let mut p = jo(
        r##"{"handle":"h_K7QM2XRP-zaz","scope":"control","method":"theme",
            "params":{"tokens":{"accent":"#33aa77"}}}"##,
    );
    if !over.is_empty() {
        for (k, v) in jo(over).iter() {
            p.insert(k.clone(), v.clone());
        }
    }
    for key in without {
        p.remove(key);
    }
    p
}

fn session(handle: &str, control: bool, chat: bool) -> AppSession {
    AppSession {
        handle: handle.to_owned(),
        control,
        chat,
    }
}

#[test]
fn session_roundtrip() {
    let s = session("h_abc-DEF_123", true, false);
    assert_eq!(
        AppSession::from_json(&Value::Object(s.to_json())),
        Some(s.clone())
    );
    assert!(!s.is_empty());
    assert!(session("h", false, false).is_empty()); // (asks for nothing)
    assert!(session("", true, true).is_empty());
    // Only a true boolean asks.
    let strings =
        AppSession::from_json(&j(r#"{"handle":"h1","control":"true","chat":1}"#)).unwrap();
    assert!(!strings.control);
    assert!(!strings.chat);
}

#[test]
fn session_refused() {
    let long = format!(
        r#"{{"handle":{},"control":true}}"#,
        q(&"a".repeat(MAX_APP_HANDLE_CHARS + 1))
    );
    let rows: Vec<(&str, Value)> = vec![
        ("no object", Value::from("h1")),
        ("no handle", j(r#"{"control":true}"#)),
        ("empty handle", j(r#"{"handle":"","control":true}"#)),
        ("a number", j(r#"{"handle":12,"control":true}"#)),
        ("spaces", j(r#"{"handle":"h 1","control":true}"#)),
        ("Polish letters", j(r#"{"handle":"żółw","control":true}"#)),
        ("a slash", j(r#"{"handle":"../h","control":true}"#)),
        ("too long", j(&long)),
    ];
    for (name, value) in rows {
        assert!(AppSession::from_json(&value).is_none(), "{name}");
    }
}

#[test]
fn session_meta() {
    let sess = session("h_rozmowa1", true, true);
    // Written into the params, the meta keys already there kept.
    let params = with_app_session(
        jo(r#"{"cwd":"/home/ala/Notatki","_meta":{"inne":1}}"#),
        &sess,
    );
    assert_eq!(at(&params, "_meta.inne").to_int(), 1);
    assert_eq!(
        params
            .value("_meta")
            .to_object()
            .value(APP_META_KEY)
            .to_object(),
        sess.to_json()
    );
    // Taken out of session/new, /load, /resume — the other keys stay.
    for method in ["session/new", "session/load", "session/resume"] {
        let mut m = request(method, params.clone());
        let taken = take_app_session(&mut m).unwrap_or_else(|| panic!("{method}"));
        assert_eq!(taken, sess);
        let left = m.value("params").to_object();
        assert_eq!(left.value("cwd").to_qstring(), "/home/ala/Notatki");
        assert_eq!(left.value("_meta").to_object(), jo(r#"{"inne":1}"#));
    }
    // Alone in `_meta`: `_meta` goes with it.
    let mut alone = request(
        "session/new",
        with_app_session(jo(r#"{"cwd":"/x"}"#), &sess),
    );
    assert!(take_app_session(&mut alone).is_some());
    assert!(!alone.value("params").to_object().contains_key("_meta"));
    // A malformed one is taken out all the same (the agent never sees it), and asks for nothing.
    let mut odd = request("session/new", jo(r#"{"_meta":{"brulion/app":"wszystko"}}"#));
    assert!(take_app_session(&mut odd).is_none());
    assert!(!odd.value("params").to_object().contains_key("_meta"));
    // Another method, or none there: untouched.
    let mut prompt = request("session/prompt", params);
    let before = prompt.clone();
    assert!(take_app_session(&mut prompt).is_none());
    assert_eq!(prompt, before);
    let mut plain = request("session/new", jo(r#"{"cwd":"/x"}"#));
    let plain_before = plain.clone();
    assert!(take_app_session(&mut plain).is_none());
    assert_eq!(plain, plain_before);
}

#[test]
fn call() {
    let c = AppCall {
        id: Value::from("_brulion/app#Q7-1"),
        handle: "h_K7QM2XRP-zaz".to_owned(),
        scope: APP_SCOPE_CHAT.to_owned(),
        method: "chatStart".to_owned(),
        params: jo(r#"{"text":"Czy ten plan wyjazdu ma sens? Zażółć gęślą jaźń."}"#),
    };
    let m = c.to_message();
    assert_eq!(m.value("method").to_qstring(), APP_METHOD);
    assert_eq!(m.value("jsonrpc").to_qstring(), "2.0");
    let back = AppCall::from_message(&m).expect("a call");
    assert_eq!(back.id, c.id);
    assert_eq!(back.handle, c.handle);
    assert_eq!(back.scope, c.scope);
    assert_eq!(back.method, c.method);
    assert_eq!(back.params, c.params);
    // No params of its own: an empty object (also as null).
    let bare = request(APP_METHOD, call_params("", &["params"]));
    assert!(AppCall::from_message(&bare).unwrap().params.is_empty());
    let bare = request(APP_METHOD, call_params(r#"{"params":null}"#, &[]));
    assert!(AppCall::from_message(&bare).is_ok());
    // A number as the id is a JSON-RPC id too.
    assert!(AppCall::from_message(&request(APP_METHOD, call_params("", &[]))).is_ok());
}

#[test]
fn call_refused() {
    let method = APP_METHOD;
    let mut no_id = request(method, call_params("", &[]));
    no_id.remove("id");
    let mut object_id = request(method, call_params("", &[]));
    object_id.insert("id", j(r#"{"a":1}"#));
    let mut no_params = request(method, Object::new());
    no_params.remove("params");
    let huge = format!(
        r#"{{"params":{{"code":{}}}}}"#,
        q(&"x".repeat(MAX_APP_CALL_BYTES))
    );
    let rows: Vec<(&str, Object, &str)> = vec![
        ("no id", no_id, "no id"),
        ("an object as id", object_id, "no id"),
        (
            "another method",
            request("_brulion/inne", call_params("", &[])),
            "not a call",
        ),
        ("no params", no_params, "no params"),
        (
            "no handle",
            request(method, call_params("", &["handle"])),
            "handle",
        ),
        (
            "a bad handle",
            request(method, call_params(r#"{"handle":"h/../x"}"#, &[])),
            "handle",
        ),
        (
            "another scope",
            request(method, call_params(r#"{"scope":"admin"}"#, &[])),
            "scope",
        ),
        (
            "no scope",
            request(method, call_params("", &["scope"])),
            "scope",
        ),
        (
            "no method",
            request(method, call_params(r#"{"method":""}"#, &[])),
            "method",
        ),
        (
            "a method with spaces",
            request(method, call_params(r#"{"method":"set Property"}"#, &[])),
            "method",
        ),
        (
            "a Polish method",
            request(method, call_params(r#"{"method":"żółć"}"#, &[])),
            "method",
        ),
        (
            "a long method",
            request(
                method,
                call_params(&format!(r#"{{"method":{}}}"#, q(&"a".repeat(65))), &[]),
            ),
            "method",
        ),
        (
            "params an array",
            request(method, call_params(r#"{"params":[1,2]}"#, &[])),
            "no object",
        ),
        (
            "too large",
            request(method, call_params(&huge, &[])),
            "larger",
        ),
    ];
    for (name, message, why) in rows {
        let error = AppCall::from_message(&message).expect_err(name);
        assert!(error.contains(why), "{name}: {error}");
    }
}

#[test]
fn answers() {
    // A result, as the remote control's socket gives it.
    let ok = AppAnswer::success(j(r#"{"undone":3}"#));
    assert_eq!(ok.to_json(), jo(r#"{"ok":true,"result":{"undone":3}}"#));
    let ok_message = app_answer_message(&Value::from("_brulion/app#1"), &ok);
    assert_eq!(ok_message.value("id").to_qstring(), "_brulion/app#1");
    let ok_back = AppAnswer::from_response(&ok_message);
    assert!(ok_back.ok);
    assert_eq!(ok_back.result.get("undone").to_int(), 3);
    // A refusal with its details.
    let bad = AppAnswer::failure(
        "bad_params",
        "Nie ma takiego tokenu: ąę",
        jo(r#"{"param":"tokens"}"#),
    );
    let bad_back = AppAnswer::from_response(&app_answer_message(&Value::from(2), &bad));
    assert!(!bad_back.ok);
    assert_eq!(bad_back.code, "bad_params");
    assert_eq!(bad_back.message, "Nie ma takiego tokenu: ąę");
    assert_eq!(bad_back.details.value("param").to_qstring(), "tokens");
    assert!(
        !AppAnswer::failure("refused", "x", Object::new())
            .to_json()
            .value("error")
            .to_object()
            .contains_key("details")
    );
    assert_eq!(AppAnswer::failure("", "x", Object::new()).code, "failed");
    // An older app knows no such method: a JSON-RPC error, which says so.
    let older = AppAnswer::from_response(&jo(&format!(
        r#"{{"id":3,"error":{{"code":{METHOD_NOT_FOUND},"message":"Method not found: _brulion/app"}}}}"#
    )));
    assert!(!older.ok);
    assert_eq!(older.code, "failed");
    assert!(
        older.message.contains("Method not found"),
        "{}",
        older.message
    );
    // Answers that are none.
    let nones = [
        r#"{"id":4}"#.to_owned(),
        r#"{"id":4,"result":{"ok":true}}"#.to_owned(),
        r#"{"id":4,"result":{"ok":"tak","result":1}}"#.to_owned(),
        r#"{"id":4,"result":{"ok":false,"error":"zły"}}"#.to_owned(),
        format!(
            r#"{{"id":4,"result":{{"ok":false,"error":{{"code":{}}}}}}}"#,
            q(&"x".repeat(200))
        ),
    ];
    for none in nones {
        let a = AppAnswer::from_response(&jo(&none));
        assert!(!a.ok, "{none}");
        assert_eq!(a.code, "failed", "{none}");
    }
    // An answer larger than MAX_APP_ANSWER_BYTES: a failure that says so, small.
    let mut png = Object::new();
    png.insert("png", "A".repeat(MAX_APP_ANSWER_BYTES));
    let huge = AppAnswer::success(Value::Object(png));
    let replaced = app_answer_message(&Value::from(5), &huge);
    assert!(to_json(&Value::Object(replaced.clone()), JsonFormat::Compact).len() < 1000);
    let cut = AppAnswer::from_response(&replaced);
    assert!(!cut.ok);
    assert!(cut.message.contains("larger"), "{}", cut.message);
}

#[test]
fn client_hands_on_extension_methods() {
    let mut agent = Agent::new();
    let c = AppCall {
        id: Value::from("_brulion/app#x-1"),
        handle: "h1".to_owned(),
        scope: APP_SCOPE_CONTROL.to_owned(),
        method: "state".to_owned(),
        params: Object::new(),
    };
    // Without a handler: "method not found", as before.
    agent.write(c.to_message());
    assert_eq!(agent.sent().len(), 1);
    assert_eq!(s(&agent.last_sent(), "id"), "_brulion/app#x-1");
    assert_eq!(
        at(&agent.last_sent(), "error.code").to_int(),
        METHOD_NOT_FOUND
    );
    // With one: it gets the request and answers it later.
    agent.client.set_extension_handler(true);
    agent.write(c.to_message());
    let heard: Vec<(Value, String, Object)> = agent
        .events()
        .iter()
        .filter_map(|e| match e {
            ClientEvent::ExtensionRequest { id, method, params } => {
                Some((id.clone(), method.clone(), params.clone()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0].1, APP_METHOD);
    assert_eq!(heard[0].2.value("method").to_qstring(), "state");
    assert_eq!(agent.sent().len(), 1); // (nothing answered by itself)
    let answer = AppAnswer::success(j(r#"{"ready":true}"#)).to_json();
    agent.client.respond(&heard[0].0, &Value::Object(answer));
    assert_eq!(agent.sent().len(), 2);
    assert!(AppAnswer::from_response(&agent.last_sent()).ok);
    // Other unknown methods are still "method not found".
    agent.write_text(r#"{"jsonrpc":"2.0","id":9,"method":"unknown/thing"}"#);
    assert_eq!(
        agent
            .events()
            .iter()
            .filter(|e| matches!(e, ClientEvent::ExtensionRequest { .. }))
            .count(),
        1
    );
    assert_eq!(
        at(&agent.last_sent(), "error.code").to_int(),
        METHOD_NOT_FOUND
    );
}

#[test]
fn session_meta_sent() {
    let mut agent = Agent::new();
    let mut turn = TurnInput {
        cwd: "/srv/Notatki".to_owned(),
        first_prompt: vec![Block::text_block("Cześć")],
        prompt: vec![Block::text_block("Cześć")],
        ..TurnInput::default()
    };
    turn.session_meta
        .insert(APP_META_KEY, session("h_a1", true, true).to_json());
    assert!(agent.client.prompt("AI/Rozmowa.md", turn.clone()));
    let init = agent.last("initialize");
    agent.reply(&init, j(r#"{"protocolVersion":1,"agentCapabilities":{}}"#));
    let created = agent.last("session/new");
    assert!(!created.is_empty());
    assert_eq!(s(&created, "params.cwd"), "/srv/Notatki");
    let meta = at(&created, "params._meta");
    assert_eq!(
        AppSession::from_json(meta.get(APP_META_KEY)),
        Some(session("h_a1", true, true))
    );
    // A turn without one sends no `_meta` (as before).
    let mut plain = Agent::new();
    turn.session_meta = Object::new();
    assert!(plain.client.prompt("AI/Inna.md", turn));
    let init = plain.last("initialize");
    plain.reply(&init, j(r#"{"protocolVersion":1}"#));
    assert!(
        !plain
            .last("session/new")
            .value("params")
            .to_object()
            .contains_key("_meta")
    );
}
