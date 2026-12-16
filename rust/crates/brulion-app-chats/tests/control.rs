//! `ChatControl` error and edge paths: `chatRequestSecret` failing, cancelled or answered through
//! the dispatcher (and the secret events it must not swallow), schedule calls with missing or
//! unknown ids, title resolution with Polish names, and scoped callers.

use brulion_app_chats::chats::WorkspaceChats;
use brulion_app_chats::control::{
    Caller, ChatControl, ControlCall, ControlEvent, ControlReply, ERR_AMBIGUOUS, ERR_BAD_OPTION,
    ERR_BAD_PARAMS, ERR_FAILED, ERR_NOT_FOUND, ERR_REFUSED, ResolveResult,
};
use brulion_app_chats::host::NotebookHost;
use brulion_app_chats::secrets::{ChatSecrets, SecretEvent};
use brulion_app_chats::testing::{FakeChatHost, FakeSecretFs};
use brulion_qtjson::{Object, Value};

const CHAT: &str = "AI/2026-12-16 Zażółć gęślą jaźń ąćęłńóśźż.md";
const CHAT_2: &str = "AI/2026-12-16 Zażółć gęślą jaźń — część druga.md";
const CHILD: &str = "AI/2026-12-16 Podrozmowa źdźbła.md";
const STRANGER: &str = "AI/2026-12-16 Obca rozmowa.md";

fn obj<const N: usize>(pairs: [(&str, Value); N]) -> Object {
    let mut o = Object::new();
    for (k, v) in pairs {
        o.insert(k, v);
    }
    o
}

struct Rig {
    host: FakeChatHost,
    chats: WorkspaceChats,
    secrets: ChatSecrets<FakeSecretFs>,
    ctrl: ChatControl,
}

impl Rig {
    fn new() -> Self {
        let mut host = FakeChatHost::new();
        host.write(CHAT, "- 🧑 Cześć\n").unwrap();
        host.write(CHAT_2, "- 🧑 Druga\n").unwrap();
        host.write(
            CHILD,
            &format!(
                "---\nparent: \"[[{}]]\"\n---\n- 🧑 Zadanie\n",
                &CHAT[..CHAT.len() - 3]
            ),
        )
        .unwrap();
        host.write(STRANGER, "- 🧑 Obca\n").unwrap();
        let mut chats = WorkspaceChats::new();
        chats.load_local_state(&host);
        Self {
            host,
            chats,
            secrets: ChatSecrets::new(FakeSecretFs::new(), "/tmp/brulion-sekrety-sterowanie"),
            ctrl: ChatControl::new(),
        }
    }

    fn call(&mut self, method: &str, params: Object, caller: &Caller) -> ControlCall {
        self.ctrl.handle(
            method,
            &params,
            caller,
            &mut self.chats,
            &mut self.secrets,
            &mut self.host,
        )
    }

    fn err(&mut self, method: &str, params: Object, caller: &Caller) -> (String, Object) {
        match self.call(method, params, caller) {
            ControlCall::Immediate(ControlReply::Err { code, details, .. }) => (code, details),
            other => panic!("{method} should fail at once: {other:?}"),
        }
    }

    fn tick(&mut self) -> Vec<ControlEvent> {
        self.ctrl
            .tick(&mut self.chats, &mut self.secrets, &mut self.host);
        self.ctrl.take_events()
    }
}

fn agent_in(conversation: &str) -> Caller {
    Caller {
        agent: "Agent Łucja".to_owned(),
        conversation: conversation.to_owned(),
    }
}

fn secret_params(path: &str) -> Object {
    obj([
        ("path", path.into()),
        ("label", "Token GitHuba".into()),
        ("reason", "Żeby wypchnąć gałąź".into()),
    ])
}

#[test]
fn request_secret_failing_to_write_is_answered_failed_and_the_toast_survives() {
    let mut rig = Rig::new();
    rig.secrets.fs_mut().fail_writes = true;
    let ControlCall::Pending(call) =
        rig.call("chatRequestSecret", secret_params(CHAT), &Caller::default())
    else {
        panic!("the request waits for the user");
    };
    assert!(!rig.secrets.send(CHAT, "ghp_ZażółćGęśląJaźń0123", 0));

    let events = rig.tick();
    assert!(
        events.iter().any(|e| matches!(
            e,
            ControlEvent::Resolved { id, reply: ControlReply::Err { code, .. } }
                if *id == call && code == ERR_FAILED
        )),
        "{events:?}"
    );
    // The card, the question and the error toast are the UI's: the dispatcher forwards only
    // the replies it waits for and leaves every other event to whoever shows them.
    let left = rig.secrets.take_events();
    assert!(
        left.iter()
            .any(|e| matches!(e, SecretEvent::Asked { path, .. } if path == CHAT)),
        "{left:?}"
    );
    assert!(
        left.iter()
            .any(|e| matches!(e, SecretEvent::Message { kind, .. } if kind == "error")),
        "{left:?}"
    );
    assert!(
        !left
            .iter()
            .any(|e| matches!(e, SecretEvent::Resolved { .. })),
        "{left:?}"
    );
    assert!(rig.secrets.fs().files.is_empty());
    // Nothing waits any more.
    assert!(rig.tick().is_empty());
    assert_eq!(rig.ctrl.next_timer_ms(&rig.secrets), None);
}

#[test]
fn request_secret_answered_in_the_app_resolves_the_call_with_the_file() {
    let mut rig = Rig::new();
    let caller = agent_in(CHAT);
    // A scoped agent asking with no path asks in its own conversation.
    let ControlCall::Pending(call) = rig.call(
        "chatRequestSecret",
        obj([("label", "PIN routera".into()), ("waitMs", 2_000.into())]),
        &caller,
    ) else {
        panic!("pending");
    };
    let card = rig
        .secrets
        .card(CHAT)
        .expect("card in its own conversation");
    assert_eq!(card.agent, "Agent Łucja");
    assert!(rig.ctrl.next_timer_ms(&rig.secrets).is_some());
    assert!(rig.secrets.send(CHAT, "hasło-ąćęłńóśźż-42", 0));

    let events = rig.tick();
    let [
        ControlEvent::Resolved {
            id,
            reply: ControlReply::Ok(o),
        },
    ] = events.as_slice()
    else {
        panic!("{events:?}");
    };
    assert_eq!(*id, call);
    let file = o.value("file").to_qstring();
    assert!(rig.secrets.fs().files.contains_key(&file));
    rig.secrets.turn_ended(CHAT, false);
    assert!(rig.secrets.fs().files.is_empty());
}

#[test]
fn request_secret_cancelled_by_the_client_is_never_answered() {
    let mut rig = Rig::new();
    let ControlCall::Pending(call) =
        rig.call("chatRequestSecret", secret_params(CHAT), &Caller::default())
    else {
        panic!("pending");
    };
    // Unknown call ids are harmless.
    rig.ctrl.cancel_call(call + 50, &mut rig.secrets);
    assert!(rig.secrets.pending(CHAT));

    rig.ctrl.cancel_call(call, &mut rig.secrets);
    assert!(!rig.secrets.pending(CHAT));
    assert!(!rig.secrets.send(CHAT, "ghp_spóźniony", 0));
    assert!(rig.tick().is_empty());
    assert!(rig.secrets.fs().files.is_empty());
    // A new request may follow.
    assert!(matches!(
        rig.call("chatRequestSecret", secret_params(CHAT), &Caller::default()),
        ControlCall::Pending(_)
    ));
}

#[test]
fn request_secret_times_out_through_the_dispatcher() {
    let mut rig = Rig::new();
    let ControlCall::Pending(call) = rig.call(
        "chatRequestSecret",
        obj([
            ("path", CHAT.into()),
            ("label", "PIN".into()),
            ("waitMs", 1_000.into()),
        ]),
        &Caller::default(),
    ) else {
        panic!("pending");
    };
    assert!(rig.tick().is_empty());
    rig.host.advance_ms(1_000);
    let events = rig.tick();
    assert!(events.iter().any(|e| matches!(
        e,
        ControlEvent::Resolved { id, reply: ControlReply::Err { code, .. } }
            if *id == call && code == "timeout"
    )));
}

#[test]
fn request_secret_errors_are_immediate() {
    let mut rig = Rig::new();
    let user = Caller::default();
    let (code, _) = rig.err(
        "chatRequestSecret",
        secret_params("Rozmowa/Zażółć.md"),
        &user,
    );
    assert_eq!(code, ERR_NOT_FOUND);
    let (code, details) = rig.err(
        "chatRequestSecret",
        obj([("path", CHAT.into()), ("label", "  ".into())]),
        &user,
    );
    assert_eq!(code, ERR_BAD_PARAMS);
    assert_eq!(details.value("param").to_qstring(), "label");
    let (code, details) = rig.err(
        "chatRequestSecret",
        obj([
            ("path", CHAT.into()),
            ("label", "Token".into()),
            ("url", "https://ktoś:hasło@example.com/".into()),
        ]),
        &user,
    );
    assert_eq!(code, ERR_BAD_PARAMS);
    assert_eq!(details.value("param").to_qstring(), "url");
    // A scoped agent may not ask in a conversation that is not its own or its child's.
    let (code, _) = rig.err(
        "chatRequestSecret",
        secret_params(STRANGER),
        &agent_in(CHAT),
    );
    assert_eq!(code, ERR_REFUSED);
    // …but may in its sub-conversation.
    assert!(matches!(
        rig.call("chatRequestSecret", secret_params(CHILD), &agent_in(CHAT)),
        ControlCall::Pending(_)
    ));
    // A second request in the same conversation is busy.
    let (code, _) = rig.err("chatRequestSecret", secret_params(CHILD), &user);
    assert_eq!(code, "busy");
    // A child may not reach up to its parent.
    let (code, _) = rig.err("chatRequestSecret", secret_params(CHAT), &agent_in(CHILD));
    assert_eq!(code, ERR_REFUSED);
}

#[test]
fn resolve_with_polish_titles_finds_exact_ambiguous_and_missing() {
    let rig = Rig::new();
    assert_eq!(
        ChatControl::resolve(CHAT, &rig.host),
        ResolveResult::Found(CHAT.to_owned())
    );
    assert_eq!(
        ChatControl::resolve(&CHAT[..CHAT.len() - 3], &rig.host),
        ResolveResult::Found(CHAT.to_owned())
    );
    assert_eq!(
        ChatControl::resolve("ZAŻÓŁĆ GĘŚLĄ JAŹŃ ĄĆĘŁŃÓŚŹŻ", &rig.host),
        ResolveResult::Found(CHAT.to_owned())
    );
    let ResolveResult::Ambiguous(both) = ChatControl::resolve("gęślą jaźń", &rig.host) else {
        panic!("two conversations match");
    };
    let mut expected = vec![CHAT.to_owned(), CHAT_2.to_owned()];
    expected.sort();
    assert_eq!(both, expected);
    assert_eq!(
        ChatControl::resolve("źdźbła", &rig.host),
        ResolveResult::Found(CHILD.to_owned())
    );
    for missing in ["", "   ", "nie ma takiej rozmowy", "Rozmowa/Zażółć"] {
        assert_eq!(
            ChatControl::resolve(missing, &rig.host),
            ResolveResult::NotFound,
            "{missing:?}"
        );
    }

    let mut rig = Rig::new();
    let (code, details) = rig.err(
        "chatRead",
        obj([("path", "gęślą jaźń".into())]),
        &Caller::default(),
    );
    assert_eq!(code, ERR_AMBIGUOUS);
    assert_eq!(details.value("matches").items().len(), 2);
}

#[test]
fn schedule_calls_with_missing_or_unknown_ids_fail() {
    let mut rig = Rig::new();
    let user = Caller::default();
    for (method, params, want) in [
        ("chatScheduleSet", Object::new(), ERR_BAD_PARAMS),
        (
            "chatScheduleSet",
            obj([("id", "   ".into())]),
            ERR_BAD_PARAMS,
        ),
        (
            "chatScheduleSet",
            obj([("id", "s-nieznany".into()), ("title", "Ąę".into())]),
            ERR_NOT_FOUND,
        ),
        ("chatScheduleRemove", Object::new(), ERR_NOT_FOUND),
        (
            "chatScheduleRun",
            obj([("id", "s-nieznany".into())]),
            ERR_NOT_FOUND,
        ),
        (
            "chatScheduleAdd",
            obj([
                ("prompt", "Przypomnij".into()),
                ("when", "bzdura ąę".into()),
            ]),
            ERR_BAD_PARAMS,
        ),
        (
            "chatScheduleAdd",
            obj([("when", "codziennie o 7:30".into())]),
            ERR_BAD_PARAMS,
        ),
    ] {
        let (code, _) = rig.err(method, params, &user);
        assert_eq!(code, want, "{method}");
    }
    assert!(rig.chats.schedules().is_empty());

    // An agent's schedule keeps who made it and where; a refused change leaves it as it was.
    let ControlCall::Immediate(ControlReply::Ok(added)) = rig.call(
        "chatScheduleAdd",
        obj([
            ("title", "Przypomnienie: zażółć gęślą jaźń ąćęłńóśźż".into()),
            ("prompt", "Sprawdź pocztę ąę".into()),
            ("when", "codziennie o 7:30".into()),
        ]),
        &agent_in(CHAT),
    ) else {
        panic!("added");
    };
    let schedule = added.value("schedule").to_object();
    let id = schedule.value("id").to_qstring();
    assert_eq!(schedule.value("by").to_qstring(), "Agent Łucja");
    assert_eq!(schedule.value("parent").to_qstring(), CHAT);
    assert!(!schedule.contains_key("hook"));
    let saved = rig.host.local_get("chat.schedules").unwrap().to_qstring();
    assert!(saved.contains("Przypomnienie: zażółć gęślą jaźń ąćęłńóśźż"));

    let (code, _) = rig.err(
        "chatScheduleSet",
        obj([("id", id.as_str().into()), ("when", "co 5 minut".into())]),
        &user,
    );
    assert_eq!(code, ERR_BAD_PARAMS);
    assert_eq!(
        rig.chats.schedules().find(&id).unwrap().when_text,
        "codziennie o 7:30"
    );
    assert_eq!(
        rig.host.local_get("chat.schedules").unwrap().to_qstring(),
        saved
    );
}

#[test]
fn notify_option_and_unknown_method_bad_params() {
    let mut rig = Rig::new();
    let user = Caller::default();
    let (code, details) = rig.err(
        "chatNotify",
        obj([("title", " \n ".into()), ("body", "\t".into())]),
        &user,
    );
    assert_eq!(code, ERR_BAD_PARAMS);
    assert_eq!(details.value("param").to_qstring(), "body");
    assert!(rig.host.notifications.is_empty());
    // A scoped agent cannot notify about a stranger's conversation.
    let (code, _) = rig.err(
        "chatNotify",
        obj([("path", STRANGER.into()), ("body", "Gotowe ąę".into())]),
        &agent_in(CHAT),
    );
    assert_eq!(code, ERR_REFUSED);

    for params in [
        obj([("path", CHAT.into())]),
        obj([("path", CHAT.into()), ("option", "model".into())]),
        obj([
            ("path", CHAT.into()),
            ("option", "  ".into()),
            ("value", "x".into()),
        ]),
        obj([
            ("path", CHAT.into()),
            ("option", "model".into()),
            ("value", Value::Null),
        ]),
    ] {
        let (code, _) = rig.err("chatOption", params, &user);
        assert_eq!(code, ERR_BAD_PARAMS);
    }
    let (code, _) = rig.err(
        "chatOption",
        obj([
            ("path", CHAT.into()),
            ("option", "model".into()),
            ("value", "żaden".into()),
        ]),
        &user,
    );
    assert_eq!(code, ERR_BAD_OPTION);

    let (code, _) = rig.err("chatZażółć", Object::new(), &user);
    assert_eq!(code, ERR_BAD_PARAMS);
    assert!(!ChatControl::handles("chatZażółć"));
}

#[test]
fn live_with_no_wait_or_an_old_revision_answers_at_once() {
    let mut rig = Rig::new();
    let user = Caller::default();
    for params in [
        Object::new(),
        obj([("since", (-1).into()), ("wait", 25.into())]),
        obj([("since", 0.into()), ("wait", 0.into())]),
        obj([("since", 0.into()), ("wait", (-5).into())]),
    ] {
        assert!(matches!(
            rig.call("chatLive", params, &user),
            ControlCall::Immediate(ControlReply::Ok(_))
        ));
    }
    // A long poll pends at most MAX_LIVE_WAIT_SECONDS, and a cancelled one never answers.
    let rev = rig.chats.live_revision();
    let ControlCall::Pending(id) = rig.call(
        "chatLive",
        obj([("since", rev.into()), ("wait", 1_000.into())]),
        &user,
    ) else {
        panic!("pending");
    };
    let start = rig.host.monotonic_ms() as i64;
    assert_eq!(rig.ctrl.next_timer_ms(&rig.secrets), Some(start + 25_000));
    rig.ctrl.cancel_call(id, &mut rig.secrets);
    rig.host.advance_ms(30_000);
    assert!(rig.tick().is_empty());
    assert_eq!(rig.ctrl.next_timer_ms(&rig.secrets), None);
}
