//! Property tests (not in the C++ suite): the readers of what an agent or a host says never panic
//! and keep their bounds, whatever they are given; the line reader gives the same messages however
//! the bytes are cut; what is kept of a text stays a piece of it.

use brulion_acp::{
    Connection, Incoming, MAX_INPUT_FIELDS, MAX_TOOL_CALLS, RemoteChats, SessionInfo, TurnState,
    describe_input, host_offers, is_remote_chat_path, keep_last, parse_host_projects, read_options,
    read_permission, text_lines,
};
use brulion_qtjson::{Object, Value};
use proptest::prelude::*;

const KEYS: [&str; 22] = [
    "sessionUpdate",
    "toolCallId",
    "title",
    "status",
    "kind",
    "content",
    "type",
    "text",
    "path",
    "entries",
    "options",
    "optionId",
    "name",
    "id",
    "rawInput",
    "command",
    "toolCall",
    "configOptions",
    "currentValue",
    "value",
    "locations",
    "agentHosts",
];

fn json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        (-1000i64..1000).prop_map(Value::Integer),
        "[a-zA-Zżółć /_.:#-]{0,14}".prop_map(Value::from),
        prop::sample::select(vec![
            "tool_call",
            "tool_call_update",
            "agent_message_chunk",
            "plan",
            "usage_update",
            "available_commands_update",
            "config_option_update",
            "select",
            "boolean",
            "diff",
            "terminal",
            "AI/Rozmowa.md",
        ])
        .prop_map(Value::from),
    ];
    leaf.prop_recursive(3, 32, 4, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
            prop::collection::vec((prop::sample::select(KEYS.to_vec()), inner), 0..6).prop_map(
                |pairs| {
                    let mut o = Object::new();
                    for (k, v) in pairs {
                        o.insert(k, v);
                    }
                    Value::Object(o)
                }
            ),
        ]
    })
}

fn object() -> impl Strategy<Value = Object> {
    json().prop_map(|v| match v {
        Value::Object(o) => o,
        other => {
            let mut o = Object::new();
            o.insert("content", other);
            o
        }
    })
}

fn events(c: &mut Connection<usize>, chunks: &[&[u8]]) -> Vec<Incoming<usize>> {
    chunks.iter().flat_map(|chunk| c.receive(chunk)).collect()
}

proptest! {
    #[test]
    fn tool_input_in_words_is_bounded(v in json()) {
        let summary = describe_input(&v);
        prop_assert!(summary.fields.len() <= MAX_INPUT_FIELDS);
    }

    #[test]
    fn a_turn_keeps_its_bounds(updates in prop::collection::vec(object(), 0..12)) {
        let mut state = TurnState::default();
        let mut info = SessionInfo::default();
        for u in &updates {
            state.apply(u);
            info.apply(u);
        }
        prop_assert!(state.tools.len() <= MAX_TOOL_CALLS);
    }

    #[test]
    fn a_question_has_options_or_none(params in object()) {
        let titles = Default::default();
        let kinds = Default::default();
        if let Some(p) = read_permission(&params, &titles, &kinds) {
            prop_assert!(!p.options.is_empty());
        }
    }

    #[test]
    fn options_have_each_id_once(result in object()) {
        let options = read_options(&result);
        let mut ids: Vec<&String> = options.iter().map(|o| &o.id).collect();
        let before = ids.len();
        ids.sort();
        ids.dedup();
        prop_assert_eq!(ids.len(), before);
    }

    #[test]
    fn lines_read_the_same_however_they_are_cut(
        bytes in prop::collection::vec(any::<u8>(), 0..200),
        at in 0usize..200,
    ) {
        let at = at.min(bytes.len());
        let mut whole: Connection<usize> = Connection::new(Box::new(|_| {}));
        let mut cut: Connection<usize> = Connection::new(Box::new(|_| {}));
        let a = events(&mut whole, &[&bytes]);
        let b = events(&mut cut, &[&bytes[..at], &bytes[at..]]);
        prop_assert_eq!(a, b);
    }

    #[test]
    fn a_chats_answer_lists_only_conversations(o in object()) {
        let mut o = o;
        o.insert("revision", 1);
        if let Some(chats) = RemoteChats::from_json(&o) {
            prop_assert!(chats.chats.len() <= 50);
            for c in &chats.chats {
                prop_assert!(is_remote_chat_path(&c.path));
            }
        }
    }

    #[test]
    fn offers_and_projects_never_panic(o in object(), bytes in prop::collection::vec(any::<u8>(), 0..80)) {
        let _ = host_offers(&o);
        let _ = parse_host_projects(&bytes);
    }

    #[test]
    fn the_last_bytes_are_a_piece_of_the_text(text in "\\PC{0,60}", limit in 0i64..80) {
        let (kept, cut) = keep_last(text.as_bytes(), limit);
        prop_assert!(text.as_bytes().ends_with(&kept));
        if limit > 0 {
            prop_assert!(kept.len() as i64 <= limit);
        }
        prop_assert!(std::str::from_utf8(&kept).is_ok());
        prop_assert_eq!(cut, limit > 0 && text.len() as i64 > limit);
    }

    #[test]
    fn lines_of_a_text_are_a_piece_of_it(text in "[a-z\n]{0,40}", line in 0i32..8, limit in 0i32..6) {
        let got = text_lines(&text, line, limit);
        prop_assert!(text.contains(&got));
    }
}

#[test]
fn text_lines_as_fs_read_text_file_asks() {
    let text = "a\nb\nc\nd";
    assert_eq!(text_lines(text, 0, 0), text);
    assert_eq!(text_lines(text, 1, 0), text);
    assert_eq!(text_lines(text, 2, 0), "b\nc\nd");
    assert_eq!(text_lines(text, 2, 2), "b\nc\n");
    assert_eq!(text_lines(text, 3, 5), "c\nd");
    assert_eq!(text_lines(text, 9, 1), "");
    assert_eq!(text_lines(text, 0, 1), "a\n");
}

#[test]
fn keep_last_cuts_at_a_character() {
    let (kept, cut) = keep_last("zażółć".as_bytes(), 5);
    assert!(cut);
    assert_eq!(String::from_utf8(kept).unwrap(), "łć");
    let (kept, cut) = keep_last(b"abc", 0);
    assert!(!cut);
    assert_eq!(kept, b"abc");
}
