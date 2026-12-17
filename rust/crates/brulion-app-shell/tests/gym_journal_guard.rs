//! `gym.startPlan`, `gym.toggleExercise` and `gym.logWeight` write today's note back: a note that
//! cannot be read or is not UTF-8 is refused and keeps its bytes, and a UTF-8 note keeps its BOM,
//! line endings and every byte the edit does not concern.

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, RpcError, ShellConfig, UiLanguage};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const TODAY: &str = "/vault/journals/2026-12-17.md";
const TODAY_ID: &str = "journals/2026-12-17.md";
const PLAN: &str = "/vault/Plan.md";

/// Thursday 2026-12-17, 18:00, a notebook with a workout plan and, if given, today's journal.
fn gym_shell(journal: Option<&[u8]>) -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/journals");
    fs.write_file(
        PLAN,
        "#plan-treningowy\n\n- [[Przysiad]] 60 kg 3×5\n".as_bytes(),
        None,
    );
    if let Some(bytes) = journal {
        fs.write_file(TODAY, bytes, None);
    }
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 17).at(18, 0, 0, 0),
        1_797_530_400_000,
    ));
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    );
    shell.open_vault("/vault").expect("vault opens");
    (shell, fs)
}

fn start_plan(shell: &mut AppShell) -> Result<Value, RpcError> {
    shell.handle_rpc("gym.startPlan", json!({ "planPageId": "Plan.md" }))
}

fn log_weight(shell: &mut AppShell) -> Result<Value, RpcError> {
    shell.handle_rpc("gym.logWeight", json!({ "weight": 82.5, "note": "łydki" }))
}

fn toggle(shell: &mut AppShell, line: usize, done: Option<bool>) -> Result<Value, RpcError> {
    shell.handle_rpc(
        "gym.toggleExercise",
        json!({ "pageId": TODAY_ID, "line": line, "done": done }),
    )
}

/// The journal's text, which must be UTF-8 (a BOM included).
fn journal(fs: &MemFs) -> String {
    String::from_utf8(fs.file(TODAY).expect("journal")).expect("UTF-8")
}

const STARTED: &str = "- Plan #trening\n  plan:: [[Plan]]\n  - [ ] [[Przysiad]] 60 kg 3×5\n";
const WEIGHED: &str = "- 82,5 kg łydki #waga\n";

/// "- Żółw" and a task, in Windows-1250, CRLF.
const NOT_UTF8: &[u8] =
    b"- Trening #trening\r\n  - [ ] [[\xAF\xF3\xB3w]] 60 kg\r\n- \xAF\xF3\xB3w\r\n";

#[track_caller]
fn assert_refuses_non_utf8(call: impl FnOnce(&mut AppShell) -> Result<Value, RpcError>) {
    let (mut shell, fs) = gym_shell(Some(NOT_UTF8));

    let result = call(&mut shell);

    assert_eq!(
        fs.file(TODAY).as_deref(),
        Some(NOT_UTF8),
        "the journal keeps its bytes"
    );
    let error = result.expect_err("a note that is not UTF-8 is refused");
    assert_eq!(error.code, "invalid_params", "{error:?}");
    assert!(error.message.contains("not valid UTF-8"), "{error:?}");
}

#[test]
fn gym_start_plan_refuses_a_journal_that_is_not_utf8() {
    assert_refuses_non_utf8(start_plan);
}

#[test]
fn gym_toggle_exercise_refuses_a_journal_that_is_not_utf8() {
    assert_refuses_non_utf8(|shell| toggle(shell, 1, Some(true)));
}

#[test]
fn gym_log_weight_refuses_a_journal_that_is_not_utf8() {
    assert_refuses_non_utf8(log_weight);
}

#[track_caller]
fn assert_refuses_unreadable(call: impl FnOnce(&mut AppShell) -> Result<Value, RpcError>) {
    let note = "\u{feff}- Ważne: zażółć gęślą jaźń\r\n- [ ] Przysiad\r\n".as_bytes();
    let (mut shell, fs) = gym_shell(Some(note));
    assert!(fs.set_permissions(TODAY, false, true, false));

    let result = call(&mut shell);

    assert!(fs.set_permissions(TODAY, true, true, false));
    assert_eq!(
        fs.file(TODAY).as_deref(),
        Some(note),
        "the journal keeps its bytes"
    );
    let error = result.expect_err("an unreadable journal is refused");
    assert_eq!(error.code, "io_error", "{error:?}");
}

#[test]
fn gym_start_plan_does_not_write_over_an_unreadable_journal() {
    assert_refuses_unreadable(start_plan);
}

#[test]
fn gym_log_weight_does_not_write_over_an_unreadable_journal() {
    assert_refuses_unreadable(log_weight);
}

#[test]
fn gym_toggle_exercise_reports_an_unreadable_journal_as_such() {
    assert_refuses_unreadable(|shell| toggle(shell, 1, Some(true)));
}

#[test]
fn gym_toggle_exercise_reports_a_missing_note_as_not_found() {
    let (mut shell, fs) = gym_shell(None);

    let error = toggle(&mut shell, 0, None).expect_err("no such note");

    assert_eq!(error.code, "not_found", "{error:?}");
    assert_eq!(fs.file(TODAY), None, "nothing is made");
}

#[test]
fn gym_start_plan_and_log_weight_keep_the_bom_crlf_and_polish_letters() {
    let note = "\u{feff}- Zażółć gęślą jaźń  \r\n\t- ąćęłńóśźż\r\n";
    for (call, added) in [
        (start_plan as fn(&mut AppShell) -> _, STARTED),
        (log_weight, WEIGHED),
    ] {
        let (mut shell, fs) = gym_shell(Some(note.as_bytes()));

        call(&mut shell).expect("written");

        assert_eq!(
            journal(&fs),
            format!("{note}{}", added.replace('\n', "\r\n"))
        );
    }
}

#[test]
fn gym_start_plan_and_log_weight_keep_an_lf_journal_lf() {
    let note = "- Zażółć gęślą jaźń\n";
    let (mut shell, fs) = gym_shell(Some(note.as_bytes()));

    start_plan(&mut shell).expect("plan started");
    log_weight(&mut shell).expect("weight logged");

    assert_eq!(journal(&fs), format!("{note}{STARTED}{WEIGHED}"));
}

#[test]
fn gym_start_plan_and_log_weight_make_a_new_journal() {
    for (call, added) in [
        (start_plan as fn(&mut AppShell) -> _, STARTED),
        (log_weight, WEIGHED),
    ] {
        let (mut shell, fs) = gym_shell(None);

        call(&mut shell).expect("written");

        let text = journal(&fs);
        assert!(text.ends_with(added), "{text:?}");
    }
}

#[test]
fn gym_toggle_exercise_changes_only_its_line_of_a_crlf_journal_with_a_bom() {
    let head = "\u{feff}- Trening #trening\r\n";
    let tail = "\r\n\t- Zażółć gęślą jaźń  \r\n- [ ] ąćęłńóśźż";
    let todo = format!("{head}  - [ ] [[Przysiad]] 60 kg 3×5{tail}");
    let done = format!("{head}  - [x] [[Przysiad]] 60 kg 3×5 ✅ 2026-12-17{tail}");
    let (mut shell, fs) = gym_shell(Some(todo.as_bytes()));

    toggle(&mut shell, 1, None).expect("done");
    assert_eq!(journal(&fs), done);

    toggle(&mut shell, 1, None).expect("todo again");
    assert_eq!(journal(&fs), todo);
}
