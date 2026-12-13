//! Regression tests for Journal missed reminders, tasks/reminders editing, calendar task IDs,
//! and inline editor date/reminder commands.

#![forbid(unsafe_code)]

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, CalendarRangeResult, EditorStateResult, JournalDayContextResult, PageDetail,
    PlatformKind, RemindersDismissMissedResult, RemindersSnoozeResult, ShellConfig,
    TaskMutationResult, TasksListResult, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn fixed_clock(y: i16, m: i8, d: i8, hh: i8, mm: i8) -> Arc<FixedClock> {
    let dt = DateTime::new(y, m, d, hh, mm, 0, 0).expect("valid fixed clock");
    let utc_ms = TimeZone::UTC
        .to_ambiguous_zoned_datetime(dt)
        .compatible()
        .expect("zoned utc")
        .timestamp()
        .as_millisecond();
    Arc::new(FixedClock::new(dt, utc_ms))
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let raw = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("RPC {method} failed: {e:?}"));
    serde_json::from_value(raw).unwrap_or_else(|e| panic!("RPC {method} JSON decode failed: {e}"))
}

fn make_shell(fs: &MemFs, clock: Arc<FixedClock>, lang: UiLanguage) -> AppShell {
    AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: lang,
            vault_path: Some("/vault".to_owned()),
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    )
}

#[test]
fn journal_missed_reminders_done_snooze_dismiss_and_filtering() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/journals");
    let journal = concat!(
        "# 2026-12-13\n",
        "\n",
        "- [ ] Zadzwonić do przychodni ⏰ 2026-12-13 09:00\n",
        "- [ ] Wyłączyć piekarnik ⏰! 2026-12-13 11:30\n",
        "- Spotkanie z zespołem ⏰ 2026-12-13 14:00\n",
        "- [x] Odebrać paczkę ⏰ 2026-12-13 08:30\n",
        "- [x] Przygotować raport kwartalny\n",
        "  - ⏰ 2026-12-13 10:00\n",
        "- [ ] Sprawdzić ciśnienie\n",
        "  - ⏰ 2026-12-13 12:00\n",
        "- [ ] Zaległe z piątku ⏰ 2026-12-11 10:00\n",
    );
    fs.write_file("/vault/journals/2026-12-13.md", journal.as_bytes(), None);
    fs.write_file(
        "/vault/Stare.md",
        "- [ ] Stare przypomnienie ⏰ 2026-10-01 09:00\n".as_bytes(),
        None,
    );

    let mut shell = make_shell(&fs, fixed_clock(2026, 12, 13, 17, 10), UiLanguage::Pl);

    let ctx: JournalDayContextResult = rpc(
        &mut shell,
        "journal.dayContext",
        json!({ "date": "2026-12-13" }),
    );

    // Must exclude: completed task (08:30), child reminder of completed parent (10:00),
    // and stale reminder older than HISTORY_DAYS (2026-10-01).
    let texts: Vec<&str> = ctx
        .missed_reminders
        .iter()
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(
        texts,
        vec![
            "Wyłączyć piekarnik",
            "Zaległe z piątku",
            "Zadzwonić do przychodni",
            "Sprawdzić ciśnienie",
            "Spotkanie z zespołem",
        ],
        "alarms must sort first, followed by chronological order; completed parents & stale reminders excluded"
    );

    // Bare child reminder under open task inherits parent task text & parent taskId,
    // while keeping its own 0-based reminder line for snoozing.
    let child_rem = ctx
        .missed_reminders
        .iter()
        .find(|m| m.text == "Sprawdzić ciśnienie")
        .expect("child reminder under open parent task");
    assert_eq!(child_rem.line, Some(9));
    assert_eq!(
        child_rem.task_id.as_deref(),
        Some("journals/2026-12-13.md#L8")
    );

    // Non-task reminder has no taskId, only its 0-based reminder line.
    let non_task = ctx
        .missed_reminders
        .iter()
        .find(|m| m.text == "Spotkanie z zespołem")
        .expect("non-task reminder");
    assert_eq!(non_task.line, Some(4));
    assert_eq!(non_task.task_id, None);

    // 1. Clicking Done on a task reminder uses item.taskId and succeeds without "Task not found".
    let phone_call = ctx
        .missed_reminders
        .iter()
        .find(|m| m.text == "Zadzwonić do przychodni")
        .expect("phone call task reminder");
    let toggled: TaskMutationResult = rpc(
        &mut shell,
        "tasks.toggle",
        json!({ "taskId": phone_call.task_id.as_deref().unwrap(), "done": true }),
    );
    assert!(toggled.task.done);

    // 2. Clicking Snooze uses item.line (0-based) and moves the alarm into the future (17:25).
    let oven = ctx
        .missed_reminders
        .iter()
        .find(|m| m.text == "Wyłączyć piekarnik")
        .expect("oven alarm");
    assert_eq!(oven.line, Some(3));
    let snoozed: RemindersSnoozeResult = rpc(
        &mut shell,
        "reminders.snooze",
        json!({ "pageId": oven.page_id, "line": oven.line.unwrap(), "minutes": 15 }),
    );
    assert!(snoozed.snoozed);
    let disk = String::from_utf8(fs.file("/vault/journals/2026-12-13.md").unwrap()).unwrap();
    assert!(
        disk.contains("Wyłączyć piekarnik ⏰! 2026-12-13 17:25"),
        "snooze must update exact line and preserve alarm flag: {disk}"
    );

    // 3. Dismissing the non-task reminder persists in vault LocalStore.
    let dismissed: RemindersDismissMissedResult = rpc(
        &mut shell,
        "reminders.dismissMissed",
        json!({ "id": non_task.id }),
    );
    assert_eq!(dismissed.dismissed, 1);

    let after: JournalDayContextResult = rpc(
        &mut shell,
        "journal.dayContext",
        json!({ "date": "2026-12-13" }),
    );
    let remaining: Vec<&str> = after
        .missed_reminders
        .iter()
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(remaining, vec!["Zaległe z piątku", "Sprawdzić ciśnienie"]);

    // 4. Disabling notifyMissed in settings hides remaining missed reminders.
    let _: Value = rpc(
        &mut shell,
        "settings.set",
        json!({ "patch": { "notifyMissed": false } }),
    );
    let muted: JournalDayContextResult = rpc(
        &mut shell,
        "journal.dayContext",
        json!({ "date": "2026-12-13" }),
    );
    assert!(muted.missed_reminders.is_empty());
}

#[test]
fn tasks_update_preserves_crlf_alarm_inline_code_and_anchors_reminder_date() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    let original = concat!(
        "# Zażółć gęślą jaźń\r\n",
        "- [ ] Alarm z `⏰ 2026-12-13 08:00` w kodzie ⏰! 2026-12-13 9:00 [#A]\r\n",
        "- [ ] Faktury do wysłania 📅 2026-12-14\r\n",
        "- [ ] Kompatybilność (@2026-12-13 9:00)\r\n",
    );
    fs.write_file("/vault/Zadania.md", original.as_bytes(), None);

    let mut shell = make_shell(&fs, fixed_clock(2026, 12, 13, 17, 0), UiLanguage::Pl);

    // 1. Updating reminder time with `alarm` omitted MUST preserve existing `⏰!`,
    // keep inline code untouched, strip 1-digit hour token cleanly, and preserve CRLF.
    let updated_alarm: TaskMutationResult = rpc(
        &mut shell,
        "tasks.update",
        json!({
            "taskId": "Zadania.md#L1",
            "reminder": "2026-12-13 19:30",
            "priority": "low"
        }),
    );
    assert_eq!(
        updated_alarm.task.reminder_date.as_deref(),
        Some("2026-12-13")
    );
    assert_eq!(updated_alarm.task.reminder_time.as_deref(), Some("19:30"));
    assert_eq!(updated_alarm.task.reminder_alarm, Some(true));

    let after1 = String::from_utf8(fs.file("/vault/Zadania.md").unwrap()).unwrap();
    assert!(
        after1.contains("\r\n"),
        "CRLF must be preserved: {after1:?}"
    );
    assert!(
        !after1.contains("\n- [ ]") || after1.contains("\r\n- [ ]"),
        "line endings must remain CRLF: {after1:?}"
    );
    assert!(
        after1.contains("`⏰ 2026-12-13 08:00`"),
        "inline code token must stay intact: {after1}"
    );
    assert!(
        after1.contains("⏰! 2026-12-13 19:30"),
        "existing alarm flag must be preserved: {after1}"
    );
    let line1 = after1.lines().nth(1).unwrap();
    assert!(
        !line1.contains("9:00") && !line1.contains("[#A]"),
        "old 1-digit reminder and Logseq [#A] priority must be stripped: {line1}"
    );

    // 2. Flipping `alarm: false` without `reminder` downgrades `⏰!` to `⏰` in place.
    let flipped: TaskMutationResult = rpc(
        &mut shell,
        "tasks.update",
        json!({ "taskId": "Zadania.md#L1", "alarm": false }),
    );
    assert_eq!(flipped.task.reminder_alarm, None);
    let after2 = String::from_utf8(fs.file("/vault/Zadania.md").unwrap()).unwrap();
    assert!(
        after2.contains("⏰ 2026-12-13 19:30") && !after2.contains("⏰!"),
        "alarm toggle without reminder must flip token in place: {after2}"
    );

    // 3. Setting a time-only reminder ("09:00") on a task due tomorrow anchors to 2026-12-14.
    let anchored: TaskMutationResult = rpc(
        &mut shell,
        "tasks.update",
        json!({ "taskId": "Zadania.md#L2", "reminder": "09:00" }),
    );
    assert_eq!(anchored.task.reminder_date.as_deref(), Some("2026-12-14"));
    assert_eq!(anchored.task.reminder_time.as_deref(), Some("09:00"));

    // 4. Clearing a compat `(@...)` reminder removes it cleanly.
    let cleared: TaskMutationResult = rpc(
        &mut shell,
        "tasks.update",
        json!({ "taskId": "Zadania.md#L3", "reminder": "" }),
    );
    assert_eq!(cleared.task.reminder_label, None);
    let after4 = String::from_utf8(fs.file("/vault/Zadania.md").unwrap()).unwrap();
    assert!(
        !after4.contains("(@2026-12-13 9:00)"),
        "compat reminder must be stripped: {after4}"
    );

    // 5. Adding a task due tomorrow with time-only reminder anchors reminder to tomorrow too.
    let added: TaskMutationResult = rpc(
        &mut shell,
        "tasks.add",
        json!({
            "text": "Sprawdzić kopie zapasowe",
            "due": "tomorrow",
            "reminder": "09:30"
        }),
    );
    assert_eq!(added.task.due_date.as_deref(), Some("2026-12-14"));
    assert_eq!(added.task.reminder_date.as_deref(), Some("2026-12-14"));
    assert_eq!(added.task.reminder_time.as_deref(), Some("09:30"));

    // 6. tasks.list exposes structured reminderDate/reminderTime/reminderAlarm.
    let listed: TasksListResult = rpc(&mut shell, "tasks.list", json!({ "filter": "reminder" }));
    let flat: Vec<_> = listed.sections.iter().flat_map(|s| &s.items).collect();
    assert!(flat.iter().any(|t| {
        t.text == "Sprawdzić kopie zapasowe"
            && t.reminder_date.as_deref() == Some("2026-12-14")
            && t.reminder_time.as_deref() == Some("09:30")
    }));
}

#[test]
fn calendar_range_emits_real_task_id_for_merged_task_reminders_and_toggles_cleanly() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/journals");
    fs.write_file(
        "/vault/journals/2026-12-13.md",
        concat!(
            "# 2026-12-13\n",
            "- [ ] Opłacić fakturę 📅 2026-12-13 ⏰ 2026-12-13 18:00\n",
            "- [ ] Wyłączyć alarm ⏰! 2026-12-13 21:00\n",
            "- Spotkanie bez zadania ⏰ 2026-12-13 14:00\n",
        )
        .as_bytes(),
        None,
    );

    let mut shell = make_shell(&fs, fixed_clock(2026, 12, 13, 12, 0), UiLanguage::Pl);
    let cal: CalendarRangeResult = rpc(
        &mut shell,
        "calendar.range",
        json!({ "start": "2026-12-13", "end": "2026-12-13" }),
    );

    let invoice = cal
        .items
        .iter()
        .find(|i| i.title == "Opłacić fakturę")
        .expect("merged task+reminder calendar item");
    assert_eq!(
        invoice.task_id.as_deref(),
        Some("journals/2026-12-13.md#L1")
    );
    assert_eq!(invoice.has_reminder, Some(true));
    assert_eq!(invoice.done, Some(false));

    let alarm_task = cal
        .items
        .iter()
        .find(|i| i.title == "Wyłączyć alarm")
        .expect("alarm task calendar item");
    assert_eq!(
        alarm_task.task_id.as_deref(),
        Some("journals/2026-12-13.md#L2")
    );
    assert_eq!(alarm_task.is_alarm, Some(true));

    let meeting = cal
        .items
        .iter()
        .find(|i| i.title == "Spotkanie bez zadania")
        .expect("non-task reminder");
    assert_eq!(meeting.task_id, None);

    // Toggling with the calendar item's taskId writes [x] cleanly.
    let toggled: TaskMutationResult = rpc(
        &mut shell,
        "tasks.toggle",
        json!({ "taskId": invoice.task_id.as_deref().unwrap() }),
    );
    assert!(toggled.task.done);
}

#[test]
fn editor_set_block_date_preserves_due_time_and_existing_alarm_flag() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Plan.md",
        "- [ ] Budzik ⏰! 2026-12-13 08:00\n".as_bytes(),
        None,
    );
    let mut shell = make_shell(&fs, fixed_clock(2026, 12, 13, 12, 0), UiLanguage::Pl);

    let page: PageDetail = rpc(&mut shell, "page.read", json!({ "pageId": "Plan.md" }));
    let block_id = page.blocks[0].id.clone();

    let opened: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "Plan.md",
            "command": {
                "type": "setBlockDate",
                "blockId": block_id,
                "kind": "due",
                "date": "2026-12-14",
                "time": "14:30"
            }
        }),
    );
    assert!(
        opened.source.contains("📅 2026-12-14 14:30"),
        "due chip must preserve explicit time: {}",
        opened.source
    );

    // Updating reminder time with alarm omitted must keep `⏰!`.
    let updated: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "Plan.md",
            "command": {
                "type": "setBlockDate",
                "blockId": block_id,
                "kind": "reminder",
                "date": "2026-12-14",
                "time": "09:15"
            }
        }),
    );
    assert!(
        updated.source.contains("⏰! 2026-12-14 09:15"),
        "reminder edit without explicit alarm must keep ⏰!: {}",
        updated.source
    );
}
