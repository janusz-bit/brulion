//! The remote control's server as a state machine (tst_ipc_control: answersInAnyOrder, grants,
//! chatGrants, hookGrants, shareGrants, noHandlerMeansNotReady, the refusal of other users'
//! connections).

mod common;

use brulion_ipc::{ControlServer, GrantScope, ServerAction};
use brulion_qtjson::{Object, Value};
use common::{echo_request, exchange, hello_with_token, obj, outcome, server_with_connection};

fn words(n: u32) -> [u32; 8] {
    [n, n + 1, n + 2, n + 3, n + 4, n + 5, n + 6, n + 7]
}

#[test]
fn bad_lines_are_answered_with_the_id_they_had() {
    let (mut server, conn) = server_with_connection();
    let out = exchange(&mut server, conn, "{nie json");
    assert_eq!(out.responses.len(), 1);
    assert!(!out.responses[0].value("ok").to_bool_or(true));
    assert!(out.responses[0].value("id").is_null());
    assert_eq!(out.code(), "parse_error");
    let out = exchange(
        &mut server,
        conn,
        r#"{"id":3,"method":"click","params":{"x":1}}"#,
    );
    assert_eq!(out.responses[0].value("id").to_int(), 3);
    assert_eq!(out.code(), "bad_params");
    assert!(out.requests.is_empty());
    // A blank line is no request.
    let out = exchange(&mut server, conn, "   ");
    assert!(out.responses.is_empty() && out.requests.is_empty());
}

#[test]
fn answers_come_in_any_order() {
    let (mut server, conn) = server_with_connection();
    // A waitFor is answered later.
    let out = exchange(
        &mut server,
        conn,
        r#"{"id":"w","method":"waitFor","params":{"idle":true}}"#,
    );
    assert_eq!(out.requests.len(), 1);
    assert!(out.responses.is_empty());
    let waiting = out.requests[0].1.clone();
    assert_eq!(waiting.id(), &Value::from("w"));
    // The next request is answered meanwhile.
    let out = exchange(&mut server, conn, r#"{"id":"h","method":"hello"}"#);
    let hello = out.requests[0].1.clone();
    let mut protocol = Object::new();
    protocol.insert("protocol", 1);
    assert!(server.answer_ok(&hello, &Value::Object(protocol)));
    let out = outcome(&mut server, conn);
    assert_eq!(out.responses[0].value("id").to_qstring(), "h");
    // The waiting one is answered, a second answer is dropped.
    let mut waited = Object::new();
    waited.insert("waitedMs", 5);
    assert!(server.answer_ok(&waiting, &Value::Object(waited)));
    assert!(!server.answer_ok(&waiting, &Value::Object(obj(r#"{"twice":true}"#))));
    assert!(!server.answer_fail(&waiting, "failed", "x", &Object::new()));
    let out = outcome(&mut server, conn);
    assert_eq!(out.responses.len(), 1);
    assert_eq!(out.responses[0].value("id").to_qstring(), "w");
    assert_eq!(out.responses[0].value("result").get("waitedMs").to_int(), 5);
}

#[test]
fn two_requests_in_one_write_are_answered_in_turn() {
    let (mut server, conn) = server_with_connection();
    server.receive(
        conn,
        b"{\"id\":1,\"method\":\"hello\"}\n{\"id\":2,\"method\":\"state\"}\n{\"id\":3,\"method\":\"quit\"",
    );
    let out = outcome(&mut server, conn);
    assert_eq!(out.requests.len(), 2);
    assert_eq!(out.requests[0].0.method, "hello");
    assert_eq!(out.requests[1].0.method, "state");
    // The rest of a line comes in pieces.
    server.receive(conn, b"}\n");
    let out = outcome(&mut server, conn);
    assert_eq!(out.requests.len(), 1);
    assert_eq!(out.requests[0].0.method, "quit");
    assert_eq!(out.requests[0].0.id, Value::Integer(3));
}

#[test]
fn a_client_that_leaves_gets_no_answer() {
    let (mut server, conn) = server_with_connection();
    let out = exchange(
        &mut server,
        conn,
        r#"{"id":1,"method":"waitFor","params":{"idle":true}}"#,
    );
    let reply = out.requests[0].1.clone();
    assert!(server.is_connected(&reply));
    server.disconnect(conn);
    assert!(!server.is_connected(&reply));
    assert!(!server.answer_ok(&reply, &Value::Null));
    assert!(server.take_actions().is_empty());
    // The server goes on: another connection is served.
    server.accept(2, 1000, 1000);
    let out = exchange(&mut server, 2, r#"{"id":9,"method":"hello"}"#);
    assert_eq!(out.requests[0].1.id(), &Value::Integer(9));
}

#[test]
fn close_drops_every_connection_and_keeps_the_grants() {
    let (mut server, conn) = server_with_connection();
    server.accept(2, 1000, 1000);
    let token = server.add_grant("Codex", GrantScope::Full, words(1));
    server.close_all();
    let out = outcome(&mut server, conn);
    assert_eq!(out.closed, [1, 2]);
    assert_eq!(server.grant_count(), 1);
    // Data on a connection that is gone is ignored.
    server.receive(conn, b"{\"id\":1,\"method\":\"hello\"}\n");
    assert!(server.take_actions().is_empty());
    server.accept(3, 1000, 1000);
    let out = exchange(&mut server, 3, &hello_with_token(1, &token));
    assert_eq!(out.requests.len(), 1);
    assert_eq!(out.requests[0].0.client, "Codex");
}

#[test]
fn a_line_that_never_ends_is_refused() {
    let (mut server, conn) = server_with_connection();
    let chunk = vec![b'a'; 1024 * 1024];
    for _ in 0..16 {
        server.receive(conn, &chunk);
        assert!(server.take_actions().is_empty());
    }
    server.receive(conn, b"a");
    let out = outcome(&mut server, conn);
    assert_eq!(out.code(), "invalid_request");
    assert_eq!(out.message(), "The request is longer than 16777216 bytes");
    assert!(out.responses[0].value("id").is_null());
    assert_eq!(out.closed, [conn]);
}

#[test]
fn another_users_connection_is_refused() {
    let mut server = ControlServer::new();
    server.accept(1, 1001, 1000);
    server.accept(2, -1, 1000);
    let actions = server.take_actions();
    assert_eq!(
        actions,
        [
            ServerAction::Refused { uid: 1001 },
            ServerAction::Close { conn: 1 },
            ServerAction::Refused { uid: -1 },
            ServerAction::Close { conn: 2 },
        ]
    );
    server.receive(1, b"{\"id\":1,\"method\":\"hello\"}\n");
    assert!(server.take_actions().is_empty());
}

#[test]
fn without_a_handler_the_app_is_not_ready() {
    let mut server = ControlServer::new();
    server.accept(1, 1000, 1000);
    let out = exchange(&mut server, 1, r#"{"id":1,"method":"hello"}"#);
    assert_eq!(out.code(), "not_ready");
    assert_eq!(out.message(), "The app is not ready for requests");
    assert!(out.requests.is_empty());
}

#[test]
fn grants_gate_a_closed_server() {
    let mut server = ControlServer::new();
    server.set_has_handler(true);
    server.set_open(false);
    assert!(!server.is_open());
    let stranger = 1;
    server.accept(stranger, 1000, 1000);
    let token = server.add_grant("Claude\nCode", GrantScope::Full, words(10));
    assert_eq!(token.len(), 64);
    assert!(
        token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "{token}"
    );
    let other = server.add_grant("Codex", GrantScope::Full, words(20));
    assert_ne!(other, token);
    assert_eq!(server.grant_count(), 2);

    // Nothing before hello with a grant's token: not even an unknown method's list.
    for (n, line) in [
        r#"{"id":1,"method":"state"}"#,
        r#"{"id":2,"method":"hello"}"#,
        r#"{"id":3,"method":"hello","params":{"client":"Ja"}}"#,
        r#"{"id":4,"method":"explode"}"#,
    ]
    .iter()
    .enumerate()
    {
        let out = exchange(&mut server, stranger, line);
        assert_eq!(out.code(), "unauthorized", "{n}");
        assert!(out.requests.is_empty());
    }
    assert_eq!(
        exchange(&mut server, stranger, r#"{"id":4,"method":"state"}"#).message(),
        "The remote control is off: only an agent the app started may connect, with its token (hello {token})"
    );
    let wrong = exchange(
        &mut server,
        stranger,
        r#"{"id":5,"method":"hello","params":{"token":"00ff"}}"#,
    );
    assert_eq!(wrong.code(), "unauthorized");
    assert_eq!(wrong.responses[0].value("id").to_int(), 5);
    assert_eq!(
        wrong.message(),
        "The token is no grant of this app (its agent stopped, or it was never one)"
    );
    // (A token of the right length but not a grant's: refused too.)
    let almost = hello_with_token(6, &"a".repeat(64));
    assert_eq!(
        exchange(&mut server, stranger, &almost).code(),
        "unauthorized"
    );

    // A grant's token: its client from now on (hello's own name does not replace it).
    server.accept(2, 1000, 1000);
    let hello =
        format!(r#"{{"id":1,"method":"hello","params":{{"token":"{token}","client":"Inny"}}}}"#);
    let out = exchange(&mut server, 2, &hello);
    let r = echo_request(&mut server, 2, &out);
    assert_eq!(r.value("result").get("client").to_qstring(), "Claude Code");
    assert!(r.value("result").get("granted").to_bool());
    assert_eq!(r.value("result").get("grant").to_qstring(), token);
    let out = exchange(
        &mut server,
        2,
        r#"{"id":2,"method":"hello","params":{"client":"Ktoś"}}"#,
    );
    let r = echo_request(&mut server, 2, &out);
    assert_eq!(r.value("result").get("client").to_qstring(), "Claude Code");
    let out = exchange(
        &mut server,
        2,
        r#"{"id":3,"method":"eval","params":{"code":"return 1"}}"#,
    );
    let r = echo_request(&mut server, 2, &out);
    assert_eq!(r.value("result").get("method").to_qstring(), "eval");
    assert_eq!(r.value("result").get("client").to_qstring(), "Claude Code");
    assert_eq!(
        exchange(&mut server, 2, r#"{"id":4,"method":"explode"}"#).code(),
        "unknown_method"
    );

    // Open (the setting on): a connection without a token is served and may name itself; a wrong
    // token is still refused.
    server.set_open(true);
    server.accept(3, 1000, 1000);
    let out = exchange(&mut server, 3, r#"{"id":1,"method":"state"}"#);
    let r = echo_request(&mut server, 3, &out);
    assert_eq!(r.value("result").get("client").to_qstring(), "");
    assert!(!r.value("result").get("granted").to_bool());
    let out = exchange(
        &mut server,
        3,
        "{\"id\":2,\"method\":\"hello\",\"params\":{\"client\":\"  Skrypt\\u0007 \"}}",
    );
    let r = echo_request(&mut server, 3, &out);
    assert_eq!(r.value("result").get("client").to_qstring(), "Skrypt");
    let out = exchange(&mut server, 3, r#"{"id":3,"method":"state"}"#);
    let r = echo_request(&mut server, 3, &out);
    assert_eq!(r.value("result").get("client").to_qstring(), "Skrypt");
    assert_eq!(
        exchange(
            &mut server,
            3,
            r#"{"id":4,"method":"hello","params":{"token":"zły"}}"#
        )
        .code(),
        "unauthorized"
    );

    // Closed again: the connections without a grant end, the agent's goes on.
    server.set_open(false);
    let actions = server.take_actions();
    assert!(actions.contains(&ServerAction::Close { conn: 1 }));
    assert!(actions.contains(&ServerAction::Close { conn: 3 }));
    assert!(!actions.contains(&ServerAction::Close { conn: 2 }));
    let out = exchange(&mut server, 2, r#"{"id":5,"method":"state"}"#);
    assert_eq!(out.requests.len(), 1);
    assert!(server.answer_ok(&out.requests[0].1, &Value::Null));
    let _ = outcome(&mut server, 2);

    // Revoked (the agent stopped): its connections end, its token is no grant any more.
    assert!(server.revoke_grant(&token));
    assert!(!server.revoke_grant(&token));
    assert_eq!(server.grant_count(), 1);
    assert!(
        server
            .take_actions()
            .contains(&ServerAction::Close { conn: 2 })
    );
    server.accept(4, 1000, 1000);
    assert_eq!(exchange(&mut server, 4, &hello).code(), "unauthorized");

    // Grants outlive close().
    server.close_all();
    assert_eq!(server.grant_count(), 1);
    server.accept(5, 1000, 1000);
    let out = exchange(&mut server, 5, &hello_with_token(1, &other));
    let r = echo_request(&mut server, 5, &out);
    assert_eq!(r.value("result").get("client").to_qstring(), "Codex");
}

#[test]
fn a_chat_grant_serves_only_the_chat() {
    let (mut server, _) = server_with_connection();
    server.set_open(false);
    let chat = server.add_grant("Claude Code", GrantScope::Chat, words(1));
    let full = server.add_grant("Claude Code", GrantScope::Full, words(2));
    for (round, open) in [false, true].into_iter().enumerate() {
        server.set_open(open);
        let conn = 10 + round as u64;
        server.accept(conn, 1000, 1000);
        let out = exchange(&mut server, conn, &hello_with_token(1, &chat));
        assert!(
            echo_request(&mut server, conn, &out)
                .value("result")
                .get("chatOnly")
                .to_bool()
        );
        let out = exchange(
            &mut server,
            conn,
            r#"{"id":2,"method":"chatStart","params":{"text":"Zapytaj Codexa o zdanie"}}"#,
        );
        let r = echo_request(&mut server, conn, &out);
        assert_eq!(r.value("result").get("grant").to_qstring(), chat);
        assert_eq!(r.value("result").get("client").to_qstring(), "Claude Code");
        assert!(r.value("result").get("chatOnly").to_bool());
        for line in [
            r#"{"id":3,"method":"eval","params":{"code":"return 1"}}"#,
            r#"{"id":4,"method":"state"}"#,
            r#"{"id":5,"method":"click","params":{"x":1,"y":2}}"#,
        ] {
            let out = exchange(&mut server, conn, line);
            assert_eq!(out.code(), "unauthorized", "{line}");
            assert!(out.message().contains("chat"), "{}", out.message());
        }
        assert_eq!(
            exchange(&mut server, conn, r#"{"id":4,"method":"state"}"#).message(),
            "This grant covers the AI chat's methods only (chats, chatStart, chatWait …), not state"
        );
        // (Its requests are checked as anyone's.)
        assert_eq!(
            exchange(&mut server, conn, r#"{"id":6,"method":"explode"}"#).code(),
            "unknown_method"
        );
        assert_eq!(
            exchange(
                &mut server,
                conn,
                r#"{"id":7,"method":"chatWait","params":{"path":"AI/a.md","ms":-1}}"#
            )
            .code(),
            "bad_params"
        );
        for line in [
            r#"{"id":8,"method":"chatSchedules"}"#,
            r#"{"id":9,"method":"chatNotify","params":{"text":"Gotowe","title":"Budowanie"}}"#,
        ] {
            let out = exchange(&mut server, conn, line);
            assert_eq!(out.requests.len(), 1, "{line}");
            let _ = echo_request(&mut server, conn, &out);
        }
    }
    // The full grant: everything, not chat-only.
    server.accept(20, 1000, 1000);
    let out = exchange(&mut server, 20, &hello_with_token(1, &full));
    let _ = echo_request(&mut server, 20, &out);
    let out = exchange(&mut server, 20, r#"{"id":2,"method":"state"}"#);
    let r = echo_request(&mut server, 20, &out);
    assert!(!r.value("result").get("chatOnly").to_bool());
    assert_eq!(r.value("result").get("grant").to_qstring(), full);
    // Without a grant (open): no token, not chat-only.
    server.accept(21, 1000, 1000);
    let out = exchange(&mut server, 21, r#"{"id":1,"method":"chats"}"#);
    let r = echo_request(&mut server, 21, &out);
    assert_eq!(r.value("result").get("grant").to_qstring(), "");
    assert!(!r.value("result").get("chatOnly").to_bool());
    // A secret asked for: its parameters checked before the app sees them.
    let out = exchange(
        &mut server,
        21,
        r#"{"id":2,"method":"chatRequestSecret","params":{"label":"Token GitHuba","delivery":"value"}}"#,
    );
    assert_eq!(out.requests.len(), 1);
    let _ = echo_request(&mut server, 21, &out);
    for (id, line) in [
        (
            3,
            r#"{"id":3,"method":"chatRequestSecret","params":{"reason":"bez etykiety"}}"#,
        ),
        (
            4,
            r#"{"id":4,"method":"chatRequestSecret","params":{"label":"x","delivery":"mail"}}"#,
        ),
        (
            5,
            r#"{"id":5,"method":"chatRequestSecret","params":{"label":"x","ms":900001}}"#,
        ),
        (
            6,
            r#"{"id":6,"method":"chatNotify","params":{"title":"Gotowe"}}"#,
        ),
        (
            7,
            r#"{"id":7,"method":"chatNotify","params":{"text":"Już","page":3}}"#,
        ),
    ] {
        let out = exchange(&mut server, 21, line);
        assert_eq!(out.code(), "bad_params", "{id}");
    }
    let out = exchange(
        &mut server,
        21,
        r#"{"id":8,"method":"chatNotify","params":{"text":"Zbudowane — żółwie są szybkie"}}"#,
    );
    assert_eq!(out.requests.len(), 1);
}

#[test]
fn a_hook_grant_serves_only_the_webhooks_method() {
    let (mut server, _) = server_with_connection();
    let hooks = server.add_grant("webhooks", GrantScope::Hook, words(1));
    let chat = server.add_grant("Claude Code", GrantScope::Chat, words(2));
    let full = server.add_grant("Claude Code", GrantScope::Full, words(3));
    let hook = format!(
        r#"{{"id":2,"method":"chatHook","params":{{"token":"{}","text":"{{\"a\": 1}}","kind":"json","bytes":8,"cut":false}}}}"#,
        "a".repeat(43)
    );
    let mut next = 100;
    for open in [false, true] {
        server.set_open(open);
        next += 1;
        let conn = next;
        server.accept(conn, 1000, 1000);
        let out = exchange(&mut server, conn, &hello_with_token(1, &hooks));
        assert!(
            echo_request(&mut server, conn, &out)
                .value("result")
                .get("hookOnly")
                .to_bool()
        );
        let out = exchange(&mut server, conn, &hook);
        let r = echo_request(&mut server, conn, &out);
        assert!(r.value("result").get("hookOnly").to_bool());
        assert!(!r.value("result").get("chatOnly").to_bool());
        for line in [
            r#"{"id":3,"method":"chats"}"#,
            r#"{"id":4,"method":"state"}"#,
            r#"{"id":5,"method":"eval","params":{"code":"return 1"}}"#,
            r#"{"id":6,"method":"chatScheduleRun","params":{"id":"s1"}}"#,
        ] {
            let out = exchange(&mut server, conn, line);
            assert_eq!(out.code(), "unauthorized", "{line}");
            assert!(out.message().contains("chatHook"));
        }
        assert_eq!(
            exchange(
                &mut server,
                conn,
                r#"{"id":7,"method":"chatHook","params":{}}"#
            )
            .code(),
            "bad_params"
        );
        assert_eq!(
            exchange(
                &mut server,
                conn,
                r#"{"id":8,"method":"chatHook","params":{"token":"t","kind":"xml"}}"#
            )
            .code(),
            "bad_params"
        );
        // Nobody else calls it: a chat grant, a full grant.
        for token in [&chat, &full] {
            next += 1;
            let other = next;
            server.accept(other, 1000, 1000);
            let out = exchange(&mut server, other, &hello_with_token(1, token));
            let _ = echo_request(&mut server, other, &out);
            assert_eq!(exchange(&mut server, other, &hook).code(), "unauthorized");
        }
    }
    // Nor a script of the open socket.
    server.set_open(true);
    server.accept(900, 1000, 1000);
    let out = exchange(&mut server, 900, &hook);
    assert_eq!(out.code(), "unauthorized");
    assert!(out.message().contains("webhook"));
    assert_eq!(
        out.message(),
        "Only the app's webhook server calls chatHook"
    );
}

#[test]
fn a_share_grant_serves_the_methods_a_device_needs() {
    let (mut server, _) = server_with_connection();
    let share = server.add_grant("agent sharing", GrantScope::Share, words(1));
    let chat = server.add_grant("Claude Code", GrantScope::Chat, words(2));
    let mut next = 200;
    for open in [false, true] {
        server.set_open(open);
        next += 1;
        let conn = next;
        server.accept(conn, 1000, 1000);
        let out = exchange(&mut server, conn, &hello_with_token(1, &share));
        assert!(
            echo_request(&mut server, conn, &out)
                .value("result")
                .get("shareOnly")
                .to_bool()
        );
        for line in [
            r#"{"id":2,"method":"chats"}"#,
            r#"{"id":3,"method":"chatRead","params":{"path":"AI/a.md"}}"#,
            r#"{"id":4,"method":"chatLive","params":{"since":-1,"timeout":0,"path":"AI/Żółw.md"}}"#,
            r#"{"id":5,"method":"chatSend","params":{"path":"AI/a.md","text":"Dalej","mode":"steer"}}"#,
            r#"{"id":6,"method":"chatStart","params":{"text":"Popraw testy","project":"p1","worktree":"/w"}}"#,
            r#"{"id":7,"method":"chatStop","params":{"path":"AI/a.md"}}"#,
            r#"{"id":8,"method":"chatWait","params":{"path":"AI/a.md","ms":0}}"#,
            r#"{"id":9,"method":"chatPartners"}"#,
            r#"{"id":10,"method":"chatAnswer","params":{"path":"AI/a.md","option":"Zezwól"}}"#,
        ] {
            let out = exchange(&mut server, conn, line);
            assert_eq!(out.requests.len(), 1, "{line}: {:?}", out.responses);
            let r = echo_request(&mut server, conn, &out);
            let result = r.value("result");
            assert!(result.get("shareOnly").to_bool());
            assert!(result.get("granted").to_bool());
            assert!(!result.get("chatOnly").to_bool());
            assert_eq!(result.get("client").to_qstring(), "agent sharing");
        }
        for line in [
            r#"{"id":11,"method":"chatSchedules"}"#,
            r#"{"id":12,"method":"chatScheduleRun","params":{"id":"s1"}}"#,
            r#"{"id":13,"method":"chatRequestSecret","params":{"label":"PIN"}}"#,
            r#"{"id":14,"method":"chatNotify","params":{"text":"Gotowe"}}"#,
            r#"{"id":15,"method":"state"}"#,
            r#"{"id":16,"method":"eval","params":{"code":"return 1"}}"#,
            r#"{"id":17,"method":"quit"}"#,
        ] {
            let out = exchange(&mut server, conn, line);
            assert_eq!(out.code(), "unauthorized", "{line}");
            assert!(out.message().contains("agent sharing"));
        }
        assert_eq!(
            exchange(
                &mut server,
                conn,
                r#"{"id":18,"method":"chatHook","params":{"token":"t"}}"#
            )
            .code(),
            "unauthorized"
        );
        // (Its requests are checked as anyone's.)
        for line in [
            r#"{"id":19,"method":"chatLive","params":{"timeout":60001}}"#,
            r#"{"id":20,"method":"chatLive","params":{"since":-2}}"#,
            r#"{"id":21,"method":"chatSend","params":{"path":"a","text":"x","mode":"teraz"}}"#,
            r#"{"id":22,"method":"chatAnswer","params":{"path":"AI/a.md"}}"#,
        ] {
            assert_eq!(
                exchange(&mut server, conn, line).code(),
                "bad_params",
                "{line}"
            );
        }
    }
    // An agent's chat grant reads chatLive, but never answers the user's questions.
    server.accept(300, 1000, 1000);
    let out = exchange(&mut server, 300, &hello_with_token(1, &chat));
    let _ = echo_request(&mut server, 300, &out);
    let out = exchange(&mut server, 300, r#"{"id":2,"method":"chatLive"}"#);
    assert_eq!(out.requests.len(), 1);
    let _ = echo_request(&mut server, 300, &out);
    assert_eq!(
        exchange(
            &mut server,
            300,
            r#"{"id":3,"method":"chatAnswer","params":{"path":"AI/a.md","option":"Tak"}}"#
        )
        .code(),
        "unauthorized"
    );
    // Revoked: its connection dropped, a new hello refused.
    server.accept(301, 1000, 1000);
    let out = exchange(&mut server, 301, &hello_with_token(1, &share));
    let _ = echo_request(&mut server, 301, &out);
    assert!(server.revoke_grant(&share));
    assert!(
        server
            .take_actions()
            .contains(&ServerAction::Close { conn: 301 })
    );
    server.accept(302, 1000, 1000);
    assert_eq!(
        exchange(&mut server, 302, &hello_with_token(1, &share)).code(),
        "unauthorized"
    );
}
