//! The remote control protocol (tst_ipc_control: parseRequests, encodeAndBack, checkRequests,
//! everyMethodIsDescribed, modifiersAndButtons, routes, clientNamesAndLists, keyNextToTheSingleInstanceOne,
//! peersOfThisUserOnly's pure half, onlyInAPrivateFolder's pure half).

#![allow(clippy::type_complexity)]

mod common;

use brulion_ipc::protocol::control_error;
use brulion_ipc::{
    CONTROL_PROTOCOL_VERSION, ControlRequest, FolderFacts, MAX_CLIENT_NAME, MAX_LINE_BYTES,
    Modifiers, MouseButton, check_request, clean_client_name, control_folder_problem,
    control_key_for, control_methods, encode_error, encode_request, encode_result,
    find_control_method, folder_problem, listener_problem, parse_modifiers, parse_mouse_button,
    parse_request, route_matches, string_list, trusted_peer, trusted_peer_lenient,
};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use common::{json, obj};

#[test]
fn the_key_is_next_to_the_single_instance_one() {
    assert_eq!(
        control_key_for("/run/user/1000/brulion-0123456789abcdef"),
        "/run/user/1000/brulion-0123456789abcdef-control"
    );
    assert_eq!(CONTROL_PROTOCOL_VERSION, 1);
}

#[test]
fn requests_are_parsed() {
    // (name, line, error code or "" when it parses, id, method)
    let rows: Vec<(&str, Vec<u8>, &str, Value, &str)> = vec![
        (
            "full",
            br#"{"id":1,"method":"state","params":{}}"#.to_vec(),
            "",
            Value::Integer(1),
            "state",
        ),
        (
            "string id, no params",
            br#"{"id":"a-1","method":"hello"}"#.to_vec(),
            "",
            "a-1".into(),
            "hello",
        ),
        (
            "no id",
            br#"{"method":"hello"}"#.to_vec(),
            "",
            Value::Null,
            "hello",
        ),
        (
            "spaces around",
            b"   {\"id\":2,\"method\":\"quit\"}  \r".to_vec(),
            "",
            Value::Integer(2),
            "quit",
        ),
        (
            "Polish params",
            r#"{"id":3,"method":"type","params":{"text":"zażółć gęślą jaźń"}}"#
                .as_bytes()
                .to_vec(),
            "",
            Value::Integer(3),
            "type",
        ),
        (
            "not JSON",
            b"{nie json".to_vec(),
            control_error::PARSE_ERROR,
            Value::Null,
            "",
        ),
        (
            "empty",
            b"".to_vec(),
            control_error::PARSE_ERROR,
            Value::Null,
            "",
        ),
        (
            "an array",
            br#"[{"id":1,"method":"state"}]"#.to_vec(),
            control_error::INVALID_REQUEST,
            Value::Null,
            "",
        ),
        // A document is an object or an array: a lone string is not JSON to Qt.
        (
            "a string",
            br#""state""#.to_vec(),
            control_error::PARSE_ERROR,
            Value::Null,
            "",
        ),
        (
            "no method",
            br#"{"id":4}"#.to_vec(),
            control_error::INVALID_REQUEST,
            Value::Integer(4),
            "",
        ),
        (
            "empty method",
            br#"{"id":5,"method":""}"#.to_vec(),
            control_error::INVALID_REQUEST,
            Value::Integer(5),
            "",
        ),
        (
            "method a number",
            br#"{"id":6,"method":7}"#.to_vec(),
            control_error::INVALID_REQUEST,
            Value::Integer(6),
            "",
        ),
        (
            "id an object",
            br#"{"id":{},"method":"state"}"#.to_vec(),
            control_error::INVALID_REQUEST,
            Value::Null,
            "",
        ),
        (
            "params an array",
            br#"{"id":8,"method":"state","params":[1]}"#.to_vec(),
            control_error::INVALID_REQUEST,
            Value::Integer(8),
            "",
        ),
        (
            "unknown field",
            br#"{"id":9,"method":"state","pararms":{}}"#.to_vec(),
            control_error::INVALID_REQUEST,
            Value::Integer(9),
            "",
        ),
        (
            "jsonrpc is allowed",
            br#"{"jsonrpc":"2.0","id":10,"method":"state"}"#.to_vec(),
            "",
            Value::Integer(10),
            "state",
        ),
        (
            "a null id",
            br#"{"id":null,"method":"state"}"#.to_vec(),
            "",
            Value::Null,
            "state",
        ),
        (
            "a fractional id",
            br#"{"id":1.5,"method":"state"}"#.to_vec(),
            "",
            Value::Double(1.5),
            "state",
        ),
        (
            "a boolean id",
            br#"{"id":true,"method":"state"}"#.to_vec(),
            control_error::INVALID_REQUEST,
            Value::Null,
            "",
        ),
        (
            "null params",
            br#"{"id":1,"method":"state","params":null}"#.to_vec(),
            "",
            Value::Integer(1),
            "state",
        ),
    ];
    for (name, line, error, id, method) in rows {
        match parse_request(&line) {
            Ok(request) => {
                assert_eq!(error, "", "{name} should not parse");
                assert_eq!(request.id, id, "{name}");
                assert_eq!(request.method, method, "{name}");
            }
            Err(failure) => {
                assert_eq!(failure.code, error, "{name}: {}", failure.message);
                assert_eq!(failure.id, id, "{name}");
                assert!(!failure.message.is_empty(), "{name}");
            }
        }
    }
}

#[test]
fn a_line_too_long_is_refused() {
    let mut line = br#"{"id":10,"method":"type","params":{"text":""#.to_vec();
    line.extend(std::iter::repeat_n(b'a', MAX_LINE_BYTES));
    line.extend_from_slice(br#""}}"#);
    let failure = parse_request(&line).unwrap_err();
    assert_eq!(failure.code, control_error::INVALID_REQUEST);
    assert_eq!(failure.id, Value::Null);
    assert_eq!(failure.message, "The request is longer than 16777216 bytes");
}

#[test]
fn the_texts_of_the_failures_are_the_cpps() {
    let message = |line: &str| parse_request(line.as_bytes()).unwrap_err().message;
    let qt = parse(b"{nie json").unwrap_err().error_string();
    assert_eq!(message("{nie json"), format!("Not JSON: {qt}"));
    assert_eq!(message(r#"[1]"#), "A request is one JSON object");
    assert_eq!(
        message(r#"{"id":{},"method":"a"}"#),
        "The id is a number or a string"
    );
    assert_eq!(message(r#"{"id":1}"#), "The request has no method");
    assert_eq!(
        message(r#"{"id":1,"method":"a","params":1}"#),
        "params is an object"
    );
    assert_eq!(
        message(r#"{"id":1,"method":"a","x":1}"#),
        "Unknown request field x"
    );
}

#[test]
fn lines_are_encoded_and_read_back() {
    let params = obj(r#"{"text":"ĄĆĘŁŃÓŚŹŻ ąćęłńóśźż"}"#);
    let line = encode_request(&Value::Integer(7), "type", &params);
    assert!(!line.contains(&b'\n'));
    assert_eq!(
        line,
        r#"{"id":7,"method":"type","params":{"text":"ĄĆĘŁŃÓŚŹŻ ąćęłńóśźż"}}"#.as_bytes()
    );
    let request = parse_request(&line).unwrap();
    assert_eq!(request.params, params);
    assert_eq!(
        encode_request(&Value::Integer(1), "state", &Object::new()),
        br#"{"id":1,"method":"state"}"#
    );

    let ok = encode_result(&Value::Integer(7), &json(r#"{"a":1}"#));
    assert_eq!(ok, br#"{"id":7,"ok":true,"result":{"a":1}}"#);
    let error = encode_error(
        &"x".into(),
        "not_found",
        "Nie ma",
        &obj(r#"{"handle":"h1"}"#),
    );
    assert_eq!(
        error,
        br#"{"error":{"code":"not_found","details":{"handle":"h1"},"message":"Nie ma"},"id":"x","ok":false}"#
    );
    assert_eq!(
        encode_error(&Value::Null, "parse_error", "Not JSON: x", &Object::new()),
        br#"{"error":{"code":"parse_error","message":"Not JSON: x"},"id":null,"ok":false}"#
    );
    // Numbers and strings as ids, both ways.
    assert_eq!(
        parse(&encode_result(&"a-1".into(), &Value::Null))
            .unwrap()
            .get("id")
            .to_qstring(),
        "a-1"
    );
}

/// `checkRequests_data`: (name, method, params, error code, details.param).
#[test]
fn requests_are_checked() {
    let bad = control_error::BAD_PARAMS;
    let unknown = control_error::UNKNOWN_METHOD;
    let mut long_text = String::from(r#"{"text":""#);
    long_text.push_str(&"ż".repeat(20001));
    long_text.push_str(r#""}"#);
    let theme_tokens = r##"{"tokens":{"accent":"#3a7","dark":{"bg":"#0b0d10"}},"catalog":true}"##;
    let rows: Vec<(&str, &str, &str, &str, &str)> = vec![
        ("hello", "hello", "{}", "", ""),
        ("state with a param", "state", r#"{"all":true}"#, bad, "all"),
        ("unknown method", "explode", "{}", unknown, ""),
        ("method case", "State", "{}", unknown, ""),
        (
            "navigate a view",
            "navigate",
            r#"{"route":"tasks"}"#,
            "",
            "",
        ),
        (
            "navigate a route",
            "navigate",
            r#"{"route":{"view":"page","path":"Żółw.md"}}"#,
            "",
            "",
        ),
        ("navigate without a route", "navigate", "{}", bad, "route"),
        (
            "navigate a number",
            "navigate",
            r#"{"route":5}"#,
            bad,
            "route",
        ),
        (
            "navigate side a string",
            "navigate",
            r#"{"route":"tasks","side":"yes"}"#,
            bad,
            "side",
        ),
        ("open nothing", "open", "{}", "", ""),
        ("open a line", "open", r#"{"ref":"Dom","line":12}"#, "", ""),
        (
            "open a fractional line",
            "open",
            r#"{"ref":"Dom","line":1.5}"#,
            bad,
            "line",
        ),
        (
            "open a negative line",
            "open",
            r#"{"ref":"Dom","line":-1}"#,
            bad,
            "line",
        ),
        ("command", "command", r#"{"id":"go.tasks"}"#, "", ""),
        ("command without id", "command", "{}", bad, "id"),
        (
            "capture Polish",
            "capture",
            r#"{"text":"Kupić mleko jutro o 18"}"#,
            "",
            "",
        ),
        (
            "screenshot",
            "screenshot",
            r#"{"path":"/tmp/a.png"}"#,
            "",
            "",
        ),
        (
            "find a text",
            "find",
            r#"{"text":"Zadania","limit":5}"#,
            "",
            "",
        ),
        ("find nothing", "find", r#"{"visibleOnly":false}"#, bad, ""),
        (
            "find limit 0",
            "find",
            r#"{"text":"a","limit":0}"#,
            bad,
            "limit",
        ),
        (
            "find with a handle",
            "find",
            r#"{"handle":"h1"}"#,
            bad,
            "handle",
        ),
        ("click a handle", "click", r#"{"handle":"h3"}"#, "", ""),
        (
            "click a point",
            "click",
            r#"{"x":10,"y":20.5,"button":"Right"}"#,
            "",
            "",
        ),
        (
            "click a text with modifiers",
            "click",
            r#"{"text":"Zażółć","modifiers":"ctrl+shift","device":"touch"}"#,
            "",
            "",
        ),
        (
            "click modifiers as a list",
            "click",
            r#"{"text":"a","modifiers":["Ctrl","Alt"]}"#,
            "",
            "",
        ),
        ("click nothing", "click", "{}", bad, ""),
        ("click half a point", "click", r#"{"x":10}"#, bad, ""),
        (
            "click two targets",
            "click",
            r#"{"handle":"h1","text":"a"}"#,
            bad,
            "",
        ),
        ("click an empty text", "click", r#"{"text":""}"#, bad, ""),
        (
            "click exact alone",
            "click",
            r#"{"x":1,"y":2,"exact":true}"#,
            bad,
            "",
        ),
        (
            "click a bad button",
            "click",
            r#"{"x":1,"y":2,"button":"fourth"}"#,
            bad,
            "button",
        ),
        (
            "click a bad modifier",
            "click",
            r#"{"x":1,"y":2,"modifiers":"hyper"}"#,
            bad,
            "modifiers",
        ),
        (
            "click a bad device",
            "click",
            r#"{"x":1,"y":2,"device":"pen"}"#,
            bad,
            "device",
        ),
        ("click far away", "click", r#"{"x":1e7,"y":2}"#, bad, "x"),
        ("click a string x", "click", r#"{"x":"10","y":2}"#, bad, "x"),
        (
            "long press",
            "longPress",
            r#"{"text":"Żółw","ms":1200}"#,
            "",
            "",
        ),
        (
            "long press too short",
            "longPress",
            r#"{"text":"a","ms":10}"#,
            bad,
            "ms",
        ),
        (
            "double click",
            "doubleClick",
            r#"{"objectName":"pageEditor"}"#,
            "",
            "",
        ),
        (
            "drag",
            "drag",
            r#"{"from":{"handle":"h1"},"to":{"x":5,"y":6},"holdMs":300}"#,
            "",
            "",
        ),
        (
            "drag without to",
            "drag",
            r#"{"from":{"handle":"h1"}}"#,
            bad,
            "to",
        ),
        (
            "drag to nothing",
            "drag",
            r#"{"from":{"handle":"h1"},"to":{}}"#,
            bad,
            "to",
        ),
        (
            "drag from a string",
            "drag",
            r#"{"from":"h1","to":{"x":1,"y":1}}"#,
            bad,
            "from",
        ),
        (
            "drag an unknown field",
            "drag",
            r#"{"from":{"handle":"h1","z":1},"to":{"x":1,"y":1}}"#,
            bad,
            "from",
        ),
        ("scroll the middle", "scroll", r#"{"dy":300}"#, "", ""),
        (
            "scroll a target",
            "scroll",
            r#"{"type":"ListView","dy":-120.5,"dx":0}"#,
            "",
            "",
        ),
        ("scroll by nothing", "scroll", r#"{"dy":0}"#, bad, "dy"),
        (
            "scroll without a distance",
            "scroll",
            r#"{"text":"Żółw"}"#,
            bad,
            "dy",
        ),
        ("type", "type", r#"{"text":"Zażółć gęślą jaźń\n"}"#, "", ""),
        ("type nothing", "type", "{}", bad, "text"),
        ("type too much", "type", &long_text, bad, "text"),
        ("key", "key", r#"{"sequence":"Ctrl+K","count":2}"#, "", ""),
        ("key blank", "key", r#"{"sequence":"  "}"#, bad, "sequence"),
        (
            "key count 0",
            "key",
            r#"{"sequence":"Down","count":0}"#,
            bad,
            "count",
        ),
        (
            "wait a route",
            "waitFor",
            r#"{"route":"tasks","ms":200}"#,
            "",
            "",
        ),
        (
            "wait an item gone",
            "waitFor",
            r#"{"text":"Zapisano","gone":true}"#,
            "",
            "",
        ),
        (
            "wait idle and a route",
            "waitFor",
            r#"{"idle":true,"route":{"view":"page"}}"#,
            "",
            "",
        ),
        ("wait for nothing", "waitFor", r#"{"ms":100}"#, bad, ""),
        ("wait idle false", "waitFor", r#"{"idle":false}"#, bad, ""),
        (
            "wait gone alone",
            "waitFor",
            r#"{"route":"tasks","gone":true}"#,
            bad,
            "gone",
        ),
        (
            "wait too long",
            "waitFor",
            r#"{"idle":true,"ms":999999}"#,
            bad,
            "ms",
        ),
        (
            "wait a handle and a text",
            "waitFor",
            r#"{"handle":"h1","text":"a"}"#,
            bad,
            "",
        ),
        ("quit", "quit", "{}", "", ""),
        // Live changes.
        (
            "hello with a client and a token",
            "hello",
            r#"{"client":"Claude Code","token":"ab12"}"#,
            "",
            "",
        ),
        (
            "hello a number token",
            "hello",
            r#"{"token":12}"#,
            bad,
            "token",
        ),
        (
            "eval",
            "eval",
            r#"{"code":"brulion.today()","extension":"nawyki","allowWrite":false}"#,
            "",
            "",
        ),
        (
            "eval allowWrite string",
            "eval",
            r#"{"code":"brulion.today()","allowWrite":"yes"}"#,
            bad,
            "allowWrite",
        ),
        ("eval nothing", "eval", "{}", bad, "code"),
        ("eval blank", "eval", "{\"code\":\"  \\n\"}", bad, "code"),
        (
            "eval an extension number",
            "eval",
            r#"{"code":"x","extension":1}"#,
            bad,
            "extension",
        ),
        ("extensions", "extensions", "{}", "", ""),
        (
            "extensions with a param",
            "extensions",
            r#"{"all":1}"#,
            bad,
            "all",
        ),
        (
            "load",
            "load",
            r#"{"id":"zywy","source":"local n = 1","title":"Żywy","permissions":["write","app"]}"#,
            bad,
            "source",
        ),
        (
            "load permissions as text",
            "load",
            r#"{"id":"a","wasmBase64":"AGFzbQEAAAA=","permissions":"write, ai"}"#,
            "",
            "",
        ),
        (
            "load permissions of numbers",
            "load",
            r#"{"id":"a","wasmBase64":"AGFzbQEAAAA=","permissions":[1]}"#,
            bad,
            "permissions",
        ),
        (
            "load without wasmBase64",
            "load",
            r#"{"id":"a"}"#,
            bad,
            "wasmBase64",
        ),
        (
            "load blank source",
            "load",
            r#"{"id":"a","source":" "}"#,
            bad,
            "wasmBase64",
        ),
        (
            "load without id",
            "load",
            r#"{"wasmBase64":"AGFzbQEAAAA="}"#,
            bad,
            "id",
        ),
        (
            "load wasm",
            "load",
            r#"{"id":"a","wasmBase64":"AGFzbQEAAAA=","permissions":["write"]}"#,
            "",
            "",
        ),
        (
            "load source and wasm",
            "load",
            r#"{"id":"a","source":"x = 1","wasmBase64":"AGFzbQEAAAA="}"#,
            bad,
            "source",
        ),
        (
            "load blank wasm",
            "load",
            r#"{"id":"a","wasmBase64":" "}"#,
            bad,
            "wasmBase64",
        ),
        ("unload", "unload", r#"{"id":"a"}"#, "", ""),
        ("unload nothing", "unload", "{}", bad, "id"),
        (
            "pluginApply valid",
            "pluginApply",
            r#"{"id":"my-ext","wasmBase64":"AGFzbQEAAAA=","title":"My Ext","permissions":["write"]}"#,
            "",
            "",
        ),
        (
            "pluginApply missing wasmBase64",
            "pluginApply",
            r#"{"id":"my-ext"}"#,
            bad,
            "wasmBase64",
        ),
        (
            "pluginApply blank id",
            "pluginApply",
            r#"{"id":"  ","wasmBase64":"AGFzbQEAAAA="}"#,
            bad,
            "id",
        ),
        (
            "pluginApply blank wasmBase64",
            "pluginApply",
            r#"{"id":"my-ext","wasmBase64":"  "}"#,
            bad,
            "wasmBase64",
        ),
        (
            "pluginExport valid",
            "pluginExport",
            r#"{"id":"my-ext","title":"Moja wtyczka","out":"Wtyczki/Moja wtyczka.md","raw":false}"#,
            "",
            "",
        ),
        ("pluginExport missing id", "pluginExport", "{}", bad, "id"),
        (
            "pluginExport blank id",
            "pluginExport",
            r#"{"id":" "}"#,
            bad,
            "id",
        ),
        (
            "pluginExport raw and link mutually exclusive",
            "pluginExport",
            r#"{"id":"my-ext","raw":true,"link":true}"#,
            bad,
            "link",
        ),
        ("runtimeInspect", "runtimeInspect", "{}", "", ""),
        ("pluginDocsList", "pluginDocsList", "{}", "", ""),
        (
            "pluginDocsRead",
            "pluginDocsRead",
            r#"{"id":"nawyki","topic":"README","outline":true,"section":"Intro"}"#,
            "",
            "",
        ),
        (
            "pluginDocsRead missing id",
            "pluginDocsRead",
            "{}",
            bad,
            "id",
        ),
        (
            "pluginDocsRead blank id",
            "pluginDocsRead",
            r#"{"id":" "}"#,
            bad,
            "id",
        ),
        ("pluginsProfileGet empty", "pluginsProfileGet", "{}", "", ""),
        (
            "pluginsProfileGet scoped",
            "pluginsProfileGet",
            r#"{"projectId":"proj-1","threadId":"t-1","presetId":"researcher","notesAccess":true,"readOnly":false,"restrictedMode":false}"#,
            "",
            "",
        ),
        (
            "pluginsToolsetSet enable",
            "pluginsToolsetSet",
            r#"{"scope":"thread","scopeId":"t-1","toolsetKey":"acme:reading","enabled":true}"#,
            "",
            "",
        ),
        (
            "pluginsToolsetSet inherit null",
            "pluginsToolsetSet",
            r#"{"scope":"global","toolsetKey":"acme:reading","enabled":null}"#,
            "",
            "",
        ),
        (
            "pluginsToolsetSet missing toolsetKey",
            "pluginsToolsetSet",
            r#"{"scope":"global"}"#,
            bad,
            "toolsetKey",
        ),
        (
            "pluginsToolsetSet invalid scope",
            "pluginsToolsetSet",
            r#"{"scope":"evil","toolsetKey":"acme:reading"}"#,
            bad,
            "scope",
        ),
        ("agentsPresetsList", "agentsPresetsList", "{}", "", ""),
        ("reload", "reload", "{}", "", ""),
        ("console", "console", r#"{"since":12,"limit":50}"#, "", ""),
        ("console limit 0", "console", r#"{"limit":0}"#, bad, "limit"),
        (
            "console since -1",
            "console",
            r#"{"since":-1}"#,
            bad,
            "since",
        ),
        ("settings", "settings", "{}", "", ""),
        (
            "set a word",
            "set",
            r#"{"key":"density","value":"compact"}"#,
            "",
            "",
        ),
        (
            "set a list",
            "set",
            r#"{"key":"bottomNav","value":["a","b"]}"#,
            "",
            "",
        ),
        (
            "set null",
            "set",
            r#"{"key":"uiFont","value":null}"#,
            "",
            "",
        ),
        (
            "set without a value",
            "set",
            r#"{"key":"density"}"#,
            bad,
            "value",
        ),
        ("theme tokens", "theme", theme_tokens, "", ""),
        ("theme nothing", "theme", "{}", "", ""),
        (
            "theme tokens as text",
            "theme",
            r#"{"tokens":"accent=green"}"#,
            bad,
            "tokens",
        ),
        (
            "theme tokens and clear",
            "theme",
            r#"{"tokens":{},"clear":true}"#,
            bad,
            "clear",
        ),
        (
            "contributions",
            "contributions",
            r#"{"slot":"toolbar"}"#,
            "",
            "",
        ),
        (
            "inspect",
            "inspect",
            r#"{"handle":"h2","depth":8,"properties":true,"limit":2000}"#,
            "",
            "",
        ),
        (
            "inspect too deep",
            "inspect",
            r#"{"depth":9}"#,
            bad,
            "depth",
        ),
        (
            "inspect too many",
            "inspect",
            r#"{"limit":2001}"#,
            bad,
            "limit",
        ),
        (
            "set a property",
            "setProperty",
            r#"{"handle":"h2","name":"font.pixelSize","value":18}"#,
            "",
            "",
        ),
        (
            "set a property without a value",
            "setProperty",
            r#"{"handle":"h2","name":"color"}"#,
            bad,
            "value",
        ),
        (
            "set a blank property",
            "setProperty",
            r#"{"handle":"h2","name":" ","value":1}"#,
            bad,
            "name",
        ),
        ("events", "events", r#"{"since":40,"wait":30000}"#, "", ""),
        (
            "events waiting too long",
            "events",
            r#"{"wait":30001}"#,
            bad,
            "wait",
        ),
        (
            "paste html",
            "paste",
            r#"{"html":"<ul><li><b>Zażółć</b></li></ul>","text":"Zażółć"}"#,
            "",
            "",
        ),
        (
            "paste text only",
            "paste",
            r#"{"text":"gęślą jaźń"}"#,
            "",
            "",
        ),
        (
            "paste plain",
            "paste",
            r#"{"html":"<b>ą</b>","text":"ą","plain":true}"#,
            "",
            "",
        ),
        ("paste nothing", "paste", "{}", bad, "text"),
        (
            "paste empty",
            "paste",
            r#"{"html":"","text":""}"#,
            bad,
            "text",
        ),
        (
            "paste plain without text",
            "paste",
            r#"{"html":"<b>ą</b>","plain":true}"#,
            bad,
            "text",
        ),
        ("paste a number", "paste", r#"{"html":5}"#, bad, "html"),
        ("changes", "changes", "{}", "", ""),
        ("revert one", "revert", r#"{"who":"Claude Code"}"#, "", ""),
        ("revert a number", "revert", r#"{"who":3}"#, bad, "who"),
    ];
    assert!(rows.len() > 100);
    for (name, method, params, error, param) in rows {
        let request = ControlRequest::new(Value::Integer(1), method, obj(params));
        let problem = check_request(&request);
        if error.is_empty() {
            assert!(
                problem.is_none(),
                "{name}: {:?}",
                problem.map(|p| p.message)
            );
            continue;
        }
        let problem = problem.unwrap_or_else(|| panic!("{name} should be refused"));
        assert_eq!(problem.code, error, "{name}: {}", problem.message);
        assert_eq!(problem.id, Value::Integer(1), "{name}");
        assert!(!problem.message.is_empty(), "{name}");
        if !param.is_empty() {
            assert_eq!(problem.details.value("param").to_qstring(), param, "{name}");
        }
        if error == unknown {
            let names = problem.details.value("methods").as_array().unwrap().clone();
            assert!(names.contains(&Value::from("state")), "{name}");
        }
    }
}

#[test]
fn the_texts_of_the_checks_are_the_cpps() {
    let message = |method: &str, params: &str| {
        check_request(&ControlRequest::new(Value::Integer(1), method, obj(params)))
            .unwrap()
            .message
    };
    assert_eq!(
        message("state", r#"{"all":true}"#),
        "state takes no parameter all"
    );
    assert_eq!(message("navigate", "{}"), "navigate needs route");
    assert_eq!(
        message("navigate", r#"{"route":5}"#),
        "route is a string or an object"
    );
    assert_eq!(
        message("navigate", r#"{"route":"a","side":1}"#),
        "side is true or false"
    );
    assert_eq!(message("open", r#"{"line":1.5}"#), "line is a whole number");
    assert_eq!(
        message("open", r#"{"line":-1}"#),
        "line is between 0 and 1e+07"
    );
    assert_eq!(
        message("click", r#"{"x":1e7,"y":2}"#),
        "x is between -100000 and 100000"
    );
    assert_eq!(
        message("click", r#"{"x":1,"y":2,"button":"fourth"}"#),
        "button is one of: left, right, middle"
    );
    assert_eq!(
        message("find", r#"{"limit":0,"text":"a"}"#),
        "limit is between 1 and 1000"
    );
    assert_eq!(
        message("click", r#"{"x":1,"y":2,"modifiers":"hyper"}"#),
        "modifiers is modifier names (\"ctrl+shift\" or [\"ctrl\", \"shift\"])"
    );
    assert_eq!(
        message("drag", r#"{"from":"h1","to":{"x":1,"y":1}}"#),
        "from is a target object ({handle}, {x, y} or {text, objectName, type})"
    );
    assert_eq!(
        message("drag", r#"{"from":{"handle":"h1"},"to":{}}"#),
        "to: A target is needed: a handle (from find), x and y, or text / objectName / type"
    );
    assert_eq!(
        message(
            "drag",
            r#"{"from":{"handle":"h1","z":1},"to":{"x":1,"y":1}}"#
        ),
        "from has no field z"
    );
    assert_eq!(
        message("click", "{}"),
        "A target is needed: a handle (from find), x and y, or text / objectName / type"
    );
    assert_eq!(
        message("click", r#"{"x":10}"#),
        "A point needs both x and y (numbers, window coordinates)"
    );
    assert_eq!(
        message("click", r#"{"handle":"h1","text":"a"}"#),
        "Give one target: a handle, x and y, or text / objectName / type"
    );
    assert_eq!(
        message("click", r#"{"text":""}"#),
        "text is a non-empty string"
    );
    assert_eq!(
        message("click", r#"{"x":1,"y":2,"exact":true}"#),
        "exact goes with text / objectName / type"
    );
    assert_eq!(
        message("find", r#"{"visibleOnly":false}"#),
        "find needs text, objectName or type"
    );
    assert_eq!(
        message("waitFor", r#"{"ms":100}"#),
        "waitFor needs a condition: route, text, objectName, type, handle or idle"
    );
    assert_eq!(
        message("waitFor", r#"{"route":"a","gone":true}"#),
        "gone goes with an item: text, objectName, type or handle"
    );
    assert_eq!(
        message("key", r#"{"sequence":" "}"#),
        "sequence names keys, e.g. \"Ctrl+K\" or \"Escape\""
    );
    assert_eq!(
        message("scroll", r#"{"dy":0}"#),
        "scroll needs dx or dy: pixels, not 0 (positive: down, right)"
    );
    assert_eq!(message("eval", r#"{"code":" "}"#), "eval needs code");
    assert_eq!(
        message("load", r#"{"id":"a","source":" "}"#),
        "load needs the plugin's wasmBase64"
    );
    assert_eq!(
        message("load", r#"{"id":"a","source":"x","wasmBase64":"AGFzbQ=="}"#),
        "luau_removed: load accepts wasmBase64 only (Luau source was removed in Plugin Kernel Stage 2)"
    );
    assert_eq!(
        message("pluginDocsRead", r#"{"id":" "}"#),
        "pluginDocsRead needs the plugin's id"
    );
    assert_eq!(
        message("theme", r#"{"tokens":{},"clear":true}"#),
        "theme takes tokens or clear, not both"
    );
    assert_eq!(
        message("setProperty", r#"{"handle":"h","name":" ","value":1}"#),
        "name is a property's name (\"color\", \"font.pixelSize\")"
    );
    assert_eq!(message("explode", "{}"), "Unknown method explode");
}

#[test]
fn every_method_is_described() {
    let mut names: Vec<&str> = Vec::new();
    for m in control_methods() {
        assert!(!names.contains(&m.name), "{} twice", m.name);
        names.push(m.name);
        assert!(!m.summary.is_empty(), "{}", m.name);
        assert_eq!(find_control_method(m.name).map(|f| f.name), Some(m.name));
    }
    for expected in [
        "hello",
        "state",
        "navigate",
        "open",
        "commands",
        "command",
        "capture",
        "screenshot",
        "find",
        "click",
        "longPress",
        "doubleClick",
        "drag",
        "scroll",
        "type",
        "paste",
        "key",
        "waitFor",
        "quit",
        "eval",
        "extensions",
        "load",
        "unload",
        "pluginApply",
        "pluginExport",
        "runtimeInspect",
        "pluginDocsList",
        "pluginDocsRead",
        "pluginsProfileGet",
        "pluginsToolsetSet",
        "agentsPresetsList",
        "reload",
        "console",
        "settings",
        "set",
        "theme",
        "contributions",
        "inspect",
        "setProperty",
        "events",
        "changes",
        "revert",
    ] {
        assert!(names.contains(&expected), "{expected}");
    }
    for full_only in [
        "eval",
        "load",
        "unload",
        "pluginApply",
        "pluginExport",
        "pluginsProfileGet",
        "pluginsToolsetSet",
        "agentsPresetsList",
    ] {
        let spec = find_control_method(full_only).expect("Stage 4/5 IPC method");
        assert!(
            !spec.chat && !spec.share && !spec.hook,
            "{full_only} must be GrantScope::Full only"
        );
    }
    // Security invariant: ephemeral plugin approval MUST NEVER be exposed over IPC.
    for m in control_methods() {
        let lower = m.name.to_ascii_lowercase();
        assert!(
            !lower.contains("approve"),
            "IPC control protocol must never expose approval method `{}`",
            m.name
        );
    }
    assert!(find_control_method("nothing").is_none());
}

#[test]
fn the_method_lists_of_the_grants_are_the_protocols() {
    let named = |pick: fn(&brulion_ipc::MethodSpec) -> bool| -> Vec<&'static str> {
        control_methods()
            .iter()
            .filter(|m| pick(m))
            .map(|m| m.name)
            .collect()
    };
    assert_eq!(
        named(|m| m.chat),
        [
            "chats",
            "chatRead",
            "chatStart",
            "chatSend",
            "chatOption",
            "chatResume",
            "chatWait",
            "chatStop",
            "chatPartners",
            "chatLive",
            "chatSchedules",
            "chatScheduleAdd",
            "chatScheduleSet",
            "chatScheduleRemove",
            "chatScheduleRun",
            "chatRequestSecret",
            "chatNotify",
        ]
    );
    assert_eq!(named(|m| m.hook), ["chatHook"]);
    assert_eq!(
        named(|m| m.share),
        [
            "chats",
            "chatRead",
            "chatStart",
            "chatSend",
            "chatOption",
            "chatResume",
            "chatWait",
            "chatStop",
            "chatPartners",
            "chatLive",
            "chatAnswer",
            "chatDelete",
            "chatRename",
        ]
    );
    for m in control_methods() {
        assert!(!(m.hook && m.chat), "{}", m.name);
        assert!(!(m.share && m.hook), "{}", m.name);
    }
}

#[test]
fn modifiers_and_buttons_are_read() {
    let rows: Vec<(&str, Value, bool, u32)> = vec![
        ("none", Value::Undefined, true, 0),
        ("null", Value::Null, true, 0),
        ("empty", "".into(), true, 0),
        ("ctrl", "ctrl".into(), true, Modifiers::CONTROL.0),
        (
            "Control+Shift",
            "Control+Shift".into(),
            true,
            (Modifiers::CONTROL | Modifiers::SHIFT).0,
        ),
        (
            "list",
            json(r#"["alt","META"]"#),
            true,
            (Modifiers::ALT | Modifiers::META).0,
        ),
        ("super", "super".into(), true, Modifiers::META.0),
        (
            "empty parts",
            "ctrl++shift".into(),
            true,
            (Modifiers::CONTROL | Modifiers::SHIFT).0,
        ),
        ("unknown", "ctrl+hyper".into(), false, 0),
        ("number in list", json("[1]"), false, 0),
        ("number", Value::Integer(3), false, 0),
    ];
    for (name, value, valid, flags) in rows {
        let parsed = parse_modifiers(&value);
        assert_eq!(parsed.is_some(), valid, "{name}");
        if let Some(parsed) = parsed {
            assert_eq!(parsed.0, flags, "{name}");
        }
    }
    assert_eq!(Modifiers::SHIFT.0, 0x0200_0000);
    assert_eq!(Modifiers::ALT.0, 0x0800_0000);
    assert_eq!(parse_mouse_button(""), Some(MouseButton::Left));
    assert_eq!(parse_mouse_button("Right"), Some(MouseButton::Right));
    assert_eq!(parse_mouse_button(" middle "), Some(MouseButton::Middle));
    assert_eq!(parse_mouse_button("back"), None);
    assert_eq!(MouseButton::Right as i32, 2);
}

#[test]
fn routes_match() {
    let page = obj(r#"{"view":"page","path":"Projekty/Żółw.md","line":3}"#);
    let rows: Vec<(&str, Object, Value, bool)> = vec![
        ("view name", page.clone(), "page".into(), true),
        ("other view", page.clone(), "tasks".into(), false),
        ("home", obj(r#"{"view":"journals"}"#), "home".into(), true),
        (
            "path",
            page.clone(),
            json(r#"{"view":"page","path":"Projekty/Żółw.md"}"#),
            true,
        ),
        (
            "other path",
            page.clone(),
            json(r#"{"path":"Projekty/Zolw.md"}"#),
            false,
        ),
        (
            "line as a double",
            page.clone(),
            json(r#"{"line":3.0}"#),
            true,
        ),
        (
            "missing key",
            page.clone(),
            json(r#"{"blockId":"abc"}"#),
            false,
        ),
        ("empty object", page.clone(), json("{}"), true),
        ("a number", page.clone(), Value::Integer(4), false),
    ];
    for (name, route, wanted, matches) in rows {
        assert_eq!(route_matches(&route, &wanted), matches, "{name}");
    }
}

#[test]
fn client_names_and_lists_are_cleaned() {
    assert_eq!(clean_client_name("  Claude\n Code\u{200b} "), "Claude Code");
    assert_eq!(clean_client_name("Żółw\tbłotny"), "Żółw błotny");
    assert_eq!(
        clean_client_name(&"ż".repeat(100)).chars().count(),
        MAX_CLIENT_NAME
    );
    assert_eq!(clean_client_name("\u{1}\u{2}"), "");
    let names = |v: Value| string_list(&v);
    assert_eq!(names("write, ai,,  app ".into()), ["write", "ai", "app"]);
    assert_eq!(names(json(r#"[" write","","app"]"#)), ["write", "app"]);
    assert!(names(Value::Undefined).is_empty());
}

#[test]
fn peers_of_this_user_only() {
    let own = 1000;
    assert!(trusted_peer(own, own));
    assert!(!trusted_peer(own + 1, own));
    assert!(!trusted_peer(-1, own));
    assert!(trusted_peer_lenient(-1, own));
    assert!(trusted_peer_lenient(own, -1));
    assert!(!trusted_peer_lenient(own + 1, own));
    assert_eq!(listener_problem(own, own, "/run/user/1000/brulion-x"), "");
    assert_eq!(
        listener_problem(own + 1, own, "/tmp/brulion-x"),
        "Another user (uid 1001) listens at /tmp/brulion-x: not this user's Brulion"
    );
    assert_eq!(
        listener_problem(-1, own, "/tmp/brulion-x"),
        "Could not tell who listens at /tmp/brulion-x"
    );
}

#[test]
fn a_socket_lives_only_in_a_folder_of_this_user() {
    let own = 1000;
    let facts = |is_dir, uid, mode| Some(FolderFacts { is_dir, uid, mode });
    let what = "the remote control";
    // A bare name (no runtime folder): never the temp folder.
    assert_eq!(
        control_folder_problem("brulion-test-bare-1-control", None, own, true),
        "There is no private runtime folder ($XDG_RUNTIME_DIR): the remote control does not listen in the shared temporary folder"
    );
    let key = "/run/user/1000/brulion-x-control";
    assert_eq!(
        folder_problem(key, what, facts(true, own, 0o40700), own, true),
        ""
    );
    // Group- or world-readable/executable folders are rejected (only 0700 is private).
    assert_eq!(
        folder_problem(key, what, facts(true, own, 0o40750), own, true),
        "Others can access /run/user/1000: the remote control listens only in a folder only the user can access"
    );
    assert!(
        folder_problem(key, what, facts(true, own, 0o40705), own, true)
            .starts_with("Others can access")
    );
    assert_eq!(
        folder_problem(key, what, facts(true, own, 0o41777), own, true),
        "Others can access /run/user/1000: the remote control listens only in a folder only the user can access"
    );
    assert!(
        folder_problem(key, what, facts(true, own, 0o40770), own, true)
            .starts_with("Others can access")
    );
    assert_eq!(
        folder_problem(key, what, facts(true, 0, 0o40700), own, true),
        "/run/user/1000 belongs to another user: the remote control listens only in the user's own runtime folder"
    );
    // A symbolic link, a file, nothing at all.
    for f in [facts(false, own, 0o120777), None] {
        assert_eq!(
            folder_problem(key, what, f, own, true),
            "/run/user/1000 is not a folder (a symbolic link is not used for the remote control)"
        );
    }
    // Windows: a named pipe, no folder to check.
    assert_eq!(
        folder_problem(
            "C:/Users/jan/AppData/Local/Temp/brulion-x",
            what,
            None,
            own,
            false
        ),
        ""
    );
    assert!(!folder_problem("brulion-x", what, None, own, false).is_empty());
    assert_eq!(
        folder_problem(
            "/brulion-x",
            "the single-instance socket",
            facts(true, own, 0o40700),
            own,
            true
        ),
        ""
    );
}

#[test]
fn encoded_lines_stay_compact() {
    let line = encode_request(
        &Value::Integer(3),
        "scroll",
        &obj(r#"{"dy":-120.5,"dx":0}"#),
    );
    assert_eq!(
        line,
        br#"{"id":3,"method":"scroll","params":{"dx":0,"dy":-120.5}}"#
    );
    let parsed = parse(&line).unwrap();
    assert_eq!(to_json(&parsed, JsonFormat::Compact).as_bytes(), &line[..]);
}

#[test]
fn chat_start_accepts_notes_access_and_env_mode_and_rejects_bad_values() {
    for env_mode in [
        "local", "worktree", "scratch", "same", "WORKTREE", "Scratch",
    ] {
        for notes_access in [true, false] {
            let params = obj(&format!(
                r#"{{"text":"Zażółć gęślą jaźń","partner":"acp:codex","project":"Żółty Sklep","parent":"AI/thread--t1.md","page":"Notatki/Żółw.md","wake":true,"notesAccess":{notes_access},"envMode":"{env_mode}"}}"#
            ));
            let req = ControlRequest::new(Value::Integer(42), "chatStart", params);
            assert_eq!(
                check_request(&req),
                None,
                "chatStart should accept envMode={env_mode}, notesAccess={notes_access}"
            );
        }
    }

    // Backwards compatibility: existing minimal chatStart without notesAccess/envMode still passes.
    let minimal = ControlRequest::new(
        Value::Integer(1),
        "chatStart",
        obj(r#"{"text":"Cześć ąćęłńóśźż"}"#),
    );
    assert_eq!(check_request(&minimal), None);

    // Invalid envMode must be rejected with bad_params on `envMode`.
    let bad_env = ControlRequest::new(
        Value::Integer(2),
        "chatStart",
        obj(r#"{"text":"Test","envMode":"container"}"#),
    );
    let err = check_request(&bad_env).expect("invalid envMode should fail");
    assert_eq!(err.code, control_error::BAD_PARAMS);
    assert_eq!(err.details.value("param").to_qstring(), "envMode");

    // Non-bool notesAccess must be rejected with bad_params on `notesAccess`.
    let bad_notes = ControlRequest::new(
        Value::Integer(3),
        "chatStart",
        obj(r#"{"text":"Test","notesAccess":"tak"}"#),
    );
    let err = check_request(&bad_notes).expect("non-bool notesAccess should fail");
    assert_eq!(err.code, control_error::BAD_PARAMS);
    assert_eq!(err.details.value("param").to_qstring(), "notesAccess");
}

#[test]
fn a_message_and_a_start_take_an_id_and_who_asks() {
    for (method, params) in [
        (
            "chatSend",
            r#"{"path":"AI/żółw.md","text":"Cześć","id":"0123456789","from":"dev_a"}"#,
        ),
        (
            "chatStart",
            r#"{"text":"Cześć","id":"0123456789","from":"dev_a"}"#,
        ),
    ] {
        let request = ControlRequest::new(Value::Integer(1), method, obj(params));
        assert_eq!(check_request(&request), None);
        let odd = params.replace("\"0123456789\"", "7");
        let request = ControlRequest::new(Value::Integer(1), method, obj(&odd));
        let failure = check_request(&request).expect("id is a string");
        assert_eq!(failure.details.value("param").to_qstring(), "id");
    }
}

#[test]
fn command_accepts_optional_arg_with_polish_path_and_rejects_non_string_arg() {
    let bare = ControlRequest::new(
        Value::Integer(1),
        "command",
        obj(r#"{"id":"toggle-inspector"}"#),
    );
    assert_eq!(check_request(&bare), None);

    let with_arg = ControlRequest::new(
        Value::Integer(2),
        "command",
        obj(r#"{"id":"vault-copy-image","arg":"Załączniki/zdjęcie żółwia.png"}"#),
    );
    assert_eq!(check_request(&with_arg), None);

    let bad_arg = ControlRequest::new(
        Value::Integer(3),
        "command",
        obj(r#"{"id":"vault-copy-image","arg":123}"#),
    );
    let err = check_request(&bad_arg).expect("non-string arg should fail");
    assert_eq!(err.code, control_error::BAD_PARAMS);
    assert_eq!(err.details.value("param").to_qstring(), "arg");
}
