//! Suspended question (`ask`, `choose`, `form`) and cancellation tests over WASM ABI v2.

use std::fs;

use serde_json::json;
use tempfile::tempdir;

use super::{approve, switches, wasm_note};

#[test]
fn run_command_chains_ask_choose_and_form_questions_and_supports_cancel() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let plugins_dir = dir.path().join("Plugins");
    fs::create_dir_all(&plugins_dir).expect("create Plugins dir");
    let rel = "Plugins/AskFlow.md";
    let id = "wasm:Plugins/AskFlow.md";
    fs::write(
        dir.path().join(rel),
        wasm_note("e2e_smoke.wasm", "AskFlow", &["write", "app", "ai"], ""),
    )
    .expect("write e2e_smoke plugin note");
    approve(dir.path(), rel);

    let bridge = super::reactions_support::TestAppHostBridge::new();
    let shared = super::super::session::SharedVmState {
        host_bridge: std::sync::Arc::new(std::sync::Mutex::new(Some(std::sync::Arc::new(bridge)))),
        ..Default::default()
    };
    let mut session = super::super::session::VmSession::open_with_shared(
        &super::super::VmNotebook::in_notebook_state(&root),
        "pl",
        switches(&[(id, true)]),
        shared,
        std::collections::BTreeMap::new(),
        std::collections::BTreeMap::new(),
    )
    .expect("open VM session");
    let step1 = session.run_command(id, "ask-flow", None);
    assert!(step1.ok, "{:?}", step1.error);
    let q1 = step1.question.expect("expected ask question");
    assert_eq!(q1.kind, "ask");
    assert_eq!(q1.title, "Twoje słowo");
    assert!(q1.is_wasm);
    assert!(q1.serial > 0);

    let step2 =
        session.answer_suspended_question(q1.serial, q1.is_wasm, false, Some(&json!("zażółć")));
    assert!(step2.ok, "{:?}", step2.error);
    let q2 = step2.question.expect("expected chained choose question");
    assert_eq!(q2.kind, "choose");
    assert_eq!(q2.title, "Wybierz zwierzę");
    assert_eq!(q2.options, vec!["żółw".to_owned(), "lis".to_owned()]);
    assert!(q2.is_wasm);

    let step3 =
        session.answer_suspended_question(q2.serial, q2.is_wasm, false, Some(&json!("żółw")));
    assert!(step3.ok, "{:?}", step3.error);
    let q3 = step3.question.expect("expected chained form question");
    assert_eq!(q3.kind, "form");
    assert_eq!(q3.title, "Dane");
    assert_eq!(q3.fields.len(), 1);
    assert_eq!(q3.fields[0].key, "imie");
    assert_eq!(q3.fields[0].label, "Imię");

    let done = session.answer_suspended_question(
        q3.serial,
        q3.is_wasm,
        false,
        Some(&json!({ "imie": "Janusz" })),
    );
    assert!(done.ok, "{:?}", done.error);
    assert!(done.question.is_none());
    assert_eq!(
        fs::read_to_string(dir.path().join("Pytania.md")).expect("Pytania.md written"),
        "zażółć|żółw|Janusz\n"
    );

    // Cancelling a suspended prompt drops it cleanly.
    let to_cancel = session.run_command(id, "ask-flow", None);
    let q_cancel = to_cancel.question.expect("expected ask to cancel");
    let cancelled =
        session.answer_suspended_question(q_cancel.serial, q_cancel.is_wasm, true, None);
    assert!(cancelled.ok);
    assert!(cancelled.question.is_none());
}
