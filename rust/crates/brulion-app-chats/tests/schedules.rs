//! `ChatSchedules` error paths: loading empty, malformed, partial or non-UTF-8 JSON, the
//! `load → serialize → load` round trip with Polish titles and prompts, failed updates leaving no
//! trace, and webhook tokens masked and unmasked with the notebook.

use brulion_app_chats::host::NotebookHost;
use brulion_app_chats::schedules::{
    ChatSchedules, HookRequest, LaunchResult, ScheduleEvent, ScheduleFields, ScheduleRunner,
};
use brulion_app_chats::testing::FakeChatHost;
use brulion_dates::Now;
use brulion_log::SecretRegistry;
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_schedule::MAX_SCHEDULES;

const TITLE: &str = "Przypomnienie: zażółć gęślą jaźń ąćęłńóśźż";
const PROMPT: &str = "Przypomnij mi: zażółć gęślą jaźń — ĄĆĘŁŃÓŚŹŻ ąćęłńóśźż 🦀";

/// Starts a conversation for every launch, at `AI/Zaplanowana N.md`.
#[derive(Default)]
struct Runner {
    launched: Vec<String>,
}

impl ScheduleRunner for Runner {
    fn ready(&self) -> bool {
        true
    }
    fn partner_available(&self, _partner: &str) -> bool {
        true
    }
    fn conversation_exists(&self, _path: &str) -> bool {
        false
    }
    fn is_running(&self, _path: &str) -> bool {
        false
    }
    fn launch(
        &mut self,
        _existing: Option<&str>,
        message: &str,
        _partner: &str,
        _parent: &str,
    ) -> LaunchResult {
        self.launched.push(message.to_owned());
        let n = self.launched.len();
        LaunchResult::Started {
            path: format!("AI/Zaplanowana {n}.md"),
            name: format!("Zaplanowana {n}"),
        }
    }
}

fn row_object(json: &str) -> Object {
    parse(json.as_bytes())
        .expect("one schedule's JSON")
        .to_object()
}

fn compact(o: Object) -> String {
    to_json(&Value::Object(o), JsonFormat::Compact)
}

fn now() -> Now {
    FakeChatHost::new().now()
}

fn loaded(registry: &'static SecretRegistry, json: &[u8]) -> ChatSchedules {
    let mut s = ChatSchedules::with_registry(registry);
    s.load(json);
    s
}

fn fields(title: &str, prompt: &str, when: &str) -> ScheduleFields {
    ScheduleFields {
        title: Some(title.to_owned()),
        prompt: Some(prompt.to_owned()),
        when: Some(when.to_owned()),
        ..ScheduleFields::default()
    }
}

fn add_polish(s: &mut ChatSchedules) -> String {
    s.add(
        fields(TITLE, PROMPT, "codziennie o 7:30"),
        "Agent Łucja",
        "AI/2026-12-16 Zażółć gęślą jaźń ąćęłńóśźż.md",
        &now(),
        "pl",
    )
    .expect("a valid schedule")
}

#[test]
fn load_of_empty_or_malformed_json_gives_no_schedules_and_stays_usable() {
    static REG: SecretRegistry = SecretRegistry::new();
    let inputs: &[&[u8]] = &[
        b"",
        b"   \n",
        b"{",
        b"[",
        b"null",
        b"42",
        b"\"[]\"",
        b"{\"schedules\": []}",
        b"[{\"id\": \"s1\"",
        b"\xff\xfe[\x00]\x00",
        b"[\"\xc5\x82\xff\"]",
        "[\"Przypomnienie: zażółć gęślą jaźń ąćęłńóśźż\"]".as_bytes(),
        b"[1, \"x\", null, true, [], {}]",
    ];
    for json in inputs {
        let mut s = ChatSchedules::with_registry(&REG);
        assert!(!s.is_loaded());
        s.load(json);
        assert!(s.is_loaded(), "{json:?}");
        assert!(s.is_empty(), "{json:?}");
        assert_eq!(s.take_events(), vec![ScheduleEvent::Changed]);
        assert_eq!(s.serialize(), b"[]", "{json:?}");
        // A notebook whose store was unreadable can still have schedules added.
        let id = add_polish(&mut s);
        assert_eq!(s.find(&id).unwrap().title, TITLE);
    }
}

#[test]
fn load_keeps_the_well_formed_rows_of_a_partly_broken_list() {
    static REG: SecretRegistry = SecretRegistry::new();
    let mut src = loaded(&REG, b"[]");
    let good = add_polish(&mut src);
    let text = String::from_utf8(src.serialize()).unwrap();
    let row = text.trim_start_matches('[').trim_end_matches(']');
    let base = row_object(row);
    let without = |key: &str| {
        let mut o = base.clone();
        o.remove(key);
        compact(o)
    };
    let with = |key: &str, value: Value| {
        let mut o = base.clone();
        o.insert(key, value);
        compact(o)
    };
    let json = format!(
        "[{row}, {}, {}, {}, {}, {}, {}, {}, {}, 7, \"tekst\", null]",
        // The same id again: the first is kept.
        with("title", "Duplikat ąę".into()),
        without("prompt"),
        with("prompt", "  \n ".into()),
        with("id", "zły id z ąę".into()),
        with("id", "s".repeat(65).into()),
        without("rule"),
        without("created"),
        // A malformed webhook token is dropped; with no rule of its own the row never runs.
        with("hook", "za-krótki".into()),
    );
    let mut s = loaded(&REG, json.as_bytes());
    assert_eq!(s.len(), 1);
    let kept = s.find(&good).unwrap();
    assert_eq!(kept.title, TITLE);
    assert_eq!(kept.prompt, PROMPT);
    assert!(kept.hook.is_empty());
    assert_eq!(s.take_events(), vec![ScheduleEvent::Changed]);

    // A row with a malformed token but a rule of its own is kept without the token.
    let mut o = row_object(row);
    o.insert("id", "s2");
    o.insert("hook", "a".repeat(42));
    let s = loaded(&REG, format!("[{}]", compact(o)).as_bytes());
    assert_eq!(s.len(), 1);
    assert!(s.find("s2").unwrap().hook.is_empty());
}

#[test]
fn load_keeps_at_most_max_schedules() {
    static REG: SecretRegistry = SecretRegistry::new();
    let mut src = loaded(&REG, b"[]");
    add_polish(&mut src);
    let text = String::from_utf8(src.serialize()).unwrap();
    let row = row_object(text.trim_start_matches('[').trim_end_matches(']'));
    let rows: Vec<Value> = (0..MAX_SCHEDULES + 5)
        .map(|i| {
            let mut r = row.clone();
            r.insert("id", format!("s{i}"));
            Value::Object(r)
        })
        .collect();
    let mut s = loaded(
        &REG,
        to_json(&Value::Array(rows), JsonFormat::Compact).as_bytes(),
    );
    assert_eq!(s.len(), MAX_SCHEDULES);
    assert!(
        s.add(
            fields("Za dużo", PROMPT, "co 3 godziny"),
            "",
            "",
            &now(),
            "pl"
        )
        .is_err()
    );
    assert_eq!(s.len(), MAX_SCHEDULES);
}

#[test]
fn load_serialize_load_round_trip_keeps_polish_text_and_every_field() {
    static REG: SecretRegistry = SecretRegistry::new();
    let now = now();
    let mut s = loaded(&REG, b"[]");
    let daily = add_polish(&mut s);
    let token = ChatSchedules::new_hook_token();
    let hook_only = s
        .add(
            ScheduleFields {
                title: Some("Dzwonek do drzwi — ŻÓŁW".to_owned()),
                prompt: Some("Ktoś dzwoni: sprawdź kamerę ąę".to_owned()),
                when: Some(String::new()),
                continues: Some(true),
                enabled: Some(false),
                hook: Some(token.clone()),
                ..ScheduleFields::default()
            },
            "",
            "",
            &now,
            "pl",
        )
        .expect("a webhook-only schedule");
    let mut runner = Runner::default();
    assert_eq!(s.run_now(&daily, &now, &mut runner), "AI/Zaplanowana 1.md");
    assert_eq!(runner.launched, vec![PROMPT.to_owned()]);

    let bytes = s.serialize();
    assert!(std::str::from_utf8(&bytes).unwrap().contains(TITLE));
    let mut back = loaded(&REG, &bytes);
    assert_eq!(back.schedules(), s.schedules());
    assert_eq!(back.serialize(), bytes);
    let d = back.find(&daily).unwrap();
    assert_eq!(d.by, "Agent Łucja");
    assert_eq!(d.parent, "AI/2026-12-16 Zażółć gęślą jaźń ąćęłńóśźż.md");
    assert_eq!(d.last_conversation, "AI/Zaplanowana 1.md");
    assert!(d.last_run.is_some());
    let h = back.find(&hook_only).unwrap();
    assert_eq!(h.hook, token);
    assert!(h.continues);
    assert!(!h.enabled);
    // The loaded token is masked in the log again.
    assert!(!REG.redact(&format!("/hooks/{token}")).contains(&token));

    // A third pass changes nothing either.
    let again = loaded(&REG, &back.serialize());
    assert_eq!(again.serialize(), bytes);

    // Closing the notebook forgets the schedules and the token's masking.
    drop(s);
    drop(again);
    back.unload();
    assert!(!back.is_loaded());
    assert!(back.is_empty());
    assert!(REG.redact(&format!("/hooks/{token}")).contains(&token));
}

#[test]
fn load_replaces_what_was_loaded_before() {
    static REG: SecretRegistry = SecretRegistry::new();
    let mut s = loaded(&REG, b"[]");
    add_polish(&mut s);
    let token = ChatSchedules::new_hook_token();
    s.save(
        "",
        "Webhook ąę",
        "Zrób coś",
        "",
        "",
        false,
        true,
        Some(&token),
        &now(),
        "pl",
    )
    .expect("saved");
    assert_eq!(s.len(), 2);
    assert!(!REG.redact(&token).contains(&token));
    s.load(b"[]");
    assert!(s.is_empty());
    // The token of a schedule no longer loaded is no longer masked.
    assert!(REG.redact(&token).contains(&token));
}

#[test]
fn add_and_update_before_load_or_with_bad_fields_change_nothing() {
    static REG: SecretRegistry = SecretRegistry::new();
    let now = now();
    let mut s = ChatSchedules::with_registry(&REG);
    assert!(
        s.add(
            fields(TITLE, PROMPT, "codziennie o 7:30"),
            "",
            "",
            &now,
            "pl"
        )
        .is_err()
    );
    s.load(b"[]");
    s.take_events();
    for bad in [
        fields(TITLE, "  ", "codziennie o 7:30"),
        fields(TITLE, PROMPT, "bzdura ąę"),
        fields(TITLE, PROMPT, ""),
        fields(TITLE, PROMPT, "co 5 minut"),
        ScheduleFields {
            hook: Some("nie-token-ąę".to_owned()),
            ..fields(TITLE, PROMPT, "")
        },
    ] {
        assert!(s.add(bad, "", "", &now, "pl").is_err());
        assert!(s.is_empty());
    }
    assert!(s.take_events().is_empty());

    let id = add_polish(&mut s);
    let before = s.serialize();
    s.take_events();
    assert!(
        s.update(&id, fields("Nowy", PROMPT, "bzdura"), &now, "pl")
            .is_err()
    );
    assert!(
        s.update("s-nieznany", fields("Nowy", PROMPT, ""), &now, "pl")
            .is_err()
    );
    assert!(!s.set_enabled("s-nieznany", false, &now, "pl"));
    assert!(!s.remove("s-nieznany"));
    assert_eq!(s.serialize(), before);
    assert!(s.take_events().is_empty());
    assert!(
        s.save("", "", "", "", "", false, true, None, &now, "pl")
            .is_none()
    );
    assert!(!s.last_error().is_empty());
}

#[test]
fn a_failed_update_keeps_the_webhooks_rate_limit() {
    static REG: SecretRegistry = SecretRegistry::new();
    let host = FakeChatHost::new();
    let now = host.now();
    let utc = host.now_utc_ms();
    let mut s = loaded(&REG, b"[]");
    let token = ChatSchedules::new_hook_token();
    let id = s
        .save(
            "",
            "Dzwonek ąę",
            "Ktoś dzwoni",
            "",
            "",
            false,
            true,
            Some(&token),
            &now,
            "pl",
        )
        .expect("saved");
    let request = HookRequest {
        token: token.clone(),
        ..HookRequest::default()
    };
    let mut runner = Runner::default();
    assert_eq!(
        s.run_hook(&request, &now, utc, "pl", &mut runner).status,
        "started"
    );
    assert_eq!(
        s.run_hook(&request, &now, utc + 1000, "pl", &mut runner)
            .status,
        "busy"
    );

    // A change of the token that is refused (its rule is not understood) changes nothing…
    let other = ChatSchedules::new_hook_token();
    assert!(
        s.save(
            &id,
            "Dzwonek ąę",
            "Ktoś dzwoni",
            "",
            "bzdura ąę",
            false,
            true,
            Some(&other),
            &now,
            "pl",
        )
        .is_none()
    );
    assert_eq!(s.find(&id).unwrap().hook, token);
    // …so the old token is still within its one run a minute.
    let outcome = s.run_hook(&request, &now, utc + 2000, "pl", &mut runner);
    assert_eq!(outcome.status, "busy");
    assert!(outcome.wait_ms > 0);
    assert_eq!(runner.launched.len(), 1);

    // A change that is saved starts the new token afresh.
    assert!(
        s.save(
            &id,
            "Dzwonek ąę",
            "Ktoś dzwoni",
            "",
            "",
            false,
            true,
            Some(&other),
            &now,
            "pl",
        )
        .is_some()
    );
    let fresh = HookRequest {
        token: other,
        ..HookRequest::default()
    };
    assert_eq!(
        s.run_hook(&fresh, &now, utc + 3000, "pl", &mut runner)
            .status,
        "started"
    );
    assert_eq!(
        s.run_hook(&request, &now, utc + 3000, "pl", &mut runner)
            .status,
        "unknown"
    );
}

#[test]
fn run_hook_with_an_unknown_or_malformed_token_or_before_load_is_unknown() {
    static REG: SecretRegistry = SecretRegistry::new();
    let host = FakeChatHost::new();
    let now = host.now();
    let mut runner = Runner::default();
    let mut s = ChatSchedules::with_registry(&REG);
    let unknown = HookRequest {
        token: ChatSchedules::new_hook_token(),
        ..HookRequest::default()
    };
    assert_eq!(
        s.run_hook(&unknown, &now, 0, "pl", &mut runner).status,
        "unknown"
    );
    s.load(b"[]");
    add_polish(&mut s);
    for token in ["", "zażółć", &"ą".repeat(43)] {
        let req = HookRequest {
            token: token.to_owned(),
            ..HookRequest::default()
        };
        assert_eq!(
            s.run_hook(&req, &now, 0, "pl", &mut runner).status,
            "unknown"
        );
    }
    assert_eq!(
        s.run_hook(&unknown, &now, 0, "pl", &mut runner).status,
        "unknown"
    );
    assert!(runner.launched.is_empty());
}
