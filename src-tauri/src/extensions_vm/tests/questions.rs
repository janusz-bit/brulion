//! Suspended question (`choose`, `ask`, `form`) and cancellation tests.

use std::fs;

use serde_json::json;
use tempfile::tempdir;

use super::super::session::VmSession;
use super::{approve, switches};

#[test]
fn dispatch_action_choose_suspends_and_resumes_with_selected_option() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let rel = "InteractivePick.md";
    let id = "page:InteractivePick.md";
    fs::write(
        dir.path().join(rel),
        concat!(
            "---\ntags: [extension]\n---\n\n",
            "```luau\n",
            "local picked = \"none\"\n",
            "brulion.view(\"main\", function()\n",
            "  return brulion.ui.column({ brulion.ui.heading(\"Picked: \" .. picked) })\n",
            "end, {\n",
            "  pick = function()\n",
            "    local choice = brulion.choose(\"Pick\", {\"A\", \"B\"})\n",
            "    if choice == nil then\n",
            "      return \"cancelled\"\n",
            "    end\n",
            "    picked = choice\n",
            "    return choice\n",
            "  end\n",
            "})\n",
            "```\n"
        ),
    )
    .expect("write interactive extension");
    approve(dir.path(), rel);

    let mut session =
        VmSession::open_with(&root, "en", switches(&[(id, true)])).expect("open VM session");
    let act = session.dispatch_action(id, Some("main"), "pick", None, None);
    assert!(act.ok, "suspended action should be ok: {:?}", act.error);
    assert!(act.error.is_none());
    let q = act.question.expect("expected suspended choose question");
    assert_eq!(q.kind, "choose");
    assert_eq!(q.title, "Pick");
    assert_eq!(q.options, vec!["A".to_owned(), "B".to_owned()]);
    assert_eq!(q.extension_id, id);
    assert!(!q.is_wasm);
    assert!(q.serial > 0);

    let resumed = session.answer_suspended_question(q.serial, q.is_wasm, false, Some(&json!("B")));
    assert!(resumed.ok, "resume failed: {:?}", resumed.error);
    assert!(resumed.question.is_none());
    assert_eq!(resumed.output, "B");
    assert_eq!(resumed.value, json!("B"));

    let after = session.render_view(id, Some("main"), None);
    assert_eq!(after.title, "Picked: B");

    // Explicit choice in payload still auto-resumes without returning a modal question.
    let auto = session.dispatch_action(
        id,
        Some("main"),
        "pick",
        Some(&json!({ "choice": "A" })),
        None,
    );
    assert!(auto.ok, "explicit choice failed: {:?}", auto.error);
    assert!(auto.question.is_none());
    assert_eq!(auto.view.title, "Picked: A");
}

#[test]
fn run_command_chains_ask_and_form_questions_and_supports_cancel() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let rel = "ChainedPrompt.md";
    let id = "page:ChainedPrompt.md";
    fs::write(
        dir.path().join(rel),
        concat!(
            "---\ntags: [extension]\n---\n\n",
            "```luau\n",
            "brulion.command(\"wizard\", function()\n",
            "  local name = brulion.ask(\"Exercise name?\")\n",
            "  if not name then return \"aborted\" end\n",
            "  local form = brulion.form(\"Log set\\nEnter working set\", {\n",
            "    { key = \"weight\", label = \"Weight\", value = 80, step = 2.5, unit = \"kg\" },\n",
            "    { key = \"note\", label = \"Note\", kind = \"text\", value = \"\", placeholder = \"Optional\" },\n",
            "  })\n",
            "  if not form then return \"aborted\" end\n",
            "  return name .. \" \" .. tostring(form.weight) .. \"kg \" .. tostring(form.note)\n",
            "end)\n",
            "```\n"
        ),
    )
    .expect("write chained prompt extension");
    approve(dir.path(), rel);

    let mut session =
        VmSession::open_with(&root, "en", switches(&[(id, true)])).expect("open VM session");
    let step1 = session.run_command(id, "wizard", None);
    assert!(step1.ok, "{:?}", step1.error);
    let q1 = step1.question.expect("expected ask question");
    assert_eq!(q1.kind, "ask");
    assert_eq!(q1.title, "Exercise name?");

    let step2 =
        session.answer_suspended_question(q1.serial, q1.is_wasm, false, Some(&json!("Squat")));
    assert!(step2.ok, "{:?}", step2.error);
    let q2 = step2.question.expect("expected chained form question");
    assert_eq!(q2.kind, "form");
    assert_eq!(q2.title, "Log set");
    assert_eq!(q2.details, "Enter working set");
    assert_eq!(q2.extension_id, id);
    assert_eq!(q2.fields.len(), 2);
    assert_eq!(q2.fields[0].key, "weight");
    assert_eq!(q2.fields[0].kind, "number");
    assert_eq!(q2.fields[0].number_value, 80.0);
    assert_eq!(q2.fields[0].step, Some(2.5));
    assert_eq!(q2.fields[0].unit, "kg");
    assert_eq!(q2.fields[1].key, "note");
    assert_eq!(q2.fields[1].kind, "text");
    assert_eq!(q2.fields[1].placeholder, "Optional");

    let done = session.answer_suspended_question(
        q2.serial,
        q2.is_wasm,
        false,
        Some(&json!({ "weight": 100, "note": "easy" })),
    );
    assert!(done.ok, "{:?}", done.error);
    assert!(done.question.is_none());
    assert_eq!(done.output, "Squat 100kg easy");

    // Cancelling a suspended prompt drops it cleanly.
    let to_cancel = session.run_command(id, "wizard", None);
    let q_cancel = to_cancel.question.expect("expected ask to cancel");
    let cancelled =
        session.answer_suspended_question(q_cancel.serial, q_cancel.is_wasm, true, None);
    assert!(cancelled.ok);
    assert_eq!(cancelled.output, "Cancelled");
    assert!(cancelled.question.is_none());
}
