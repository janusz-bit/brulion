//! Unit tests for the four shell modules without standalone C++ test binaries:
//! - [`WorkspaceReminders`] (`workspacereminders.rs`)
//! - [`ReplaceSession`] (`replacesession.rs`)
//! - [`CleanupSelection`] (`cleanupselection.rs`)
//! - [`AiReportDraft`] (`aireportdraft.rs`)

use std::sync::{Arc, Mutex};

use brulion_app_workspace_ops::aireportdraft::{
    AiReportBuildInfo, AiReportDraft, AiReportDraftEvent,
};
use brulion_app_workspace_ops::cleanupselection::{
    CleanupFile, CleanupSelection, CleanupSelectionEvent,
};
use brulion_app_workspace_ops::replacesession::{ReplaceEvent, ReplaceRowKind, ReplaceSession};
use brulion_app_workspace_ops::workspacereminders::{
    EVENT_NOTIFICATION_PREFIX, ReminderRoute, RemindersEnv, RemindersEvent, WorkspaceReminders,
};
use brulion_dates::TimeZone;
use brulion_index::{VaultConfig, VaultIndex};
use brulion_notebook::{WorkerPool, index_file};
use brulion_qtjson::{Object, Value};
use brulion_reminders::{NotificationSink, ScheduledNotification};
use brulion_vault::{ChangeSource, MemFs, SystemClock, Vault};
use jiff::ZonedDateTime;
use jiff::civil::DateTime;

// ---- AiReportDraft ----------------------------------------------------------------------------

#[test]
fn ai_report_draft_email_and_github_destinations() {
    let mut draft = AiReportDraft::new(AiReportBuildInfo {
        version: "0.36.8".to_owned(),
        play_store_build: true,
        device: "Android 15, arm64".to_owned(),
        build_address: "reports@example.com".to_owned(),
    });
    assert!(draft.by_email());
    assert_eq!(draft.destination(), "reports@example.com");
    assert_eq!(draft.version(), "0.36.8 (Google Play)");
    assert_eq!(draft.device(), "Android 15, arm64");
    assert!(!draft.reasons().is_empty());
    assert!(!draft.ready()); // no response yet

    draft.set_response("Zażółć gęślą jaźń — niepoprawna odpowiedź");
    draft.set_question("Jak zrobić tort?");
    draft.set_include_question(true);
    draft.set_reason("violent");
    draft.set_comment("Niebezpieczna rada");
    draft.set_where("chat");
    draft.set_model("claude-test");

    assert!(draft.ready());
    assert!(draft.take_events().contains(&AiReportDraftEvent::Changed));
    assert!(!draft.title().is_empty());
    assert!(draft.body().contains("Zażółć gęślą jaźń"));
    assert!(draft.body().contains("Jak zrobić tort?"));
    assert!(draft.body().contains("Niebezpieczna rada"));
    assert!(draft.url().to_encoded().starts_with("mailto:"));

    // Exclude question: disappears from body.
    draft.set_include_question(false);
    assert!(!draft.body().contains("Jak zrobić tort?"));

    // Invalid reason clears the selection (ready becomes false).
    draft.set_reason("not-a-valid-reason");
    assert_eq!(draft.reason(), "");
    assert!(!draft.ready());
    assert!(!draft.reason_label("violent").is_empty());

    // GitHub issue destination when build_address is empty.
    let mut gh = AiReportDraft::new(AiReportBuildInfo {
        version: "0.36.8".to_owned(),
        play_store_build: false,
        device: "Linux".to_owned(),
        build_address: String::new(),
    });
    assert!(!gh.by_email());
    assert!(gh.destination().contains("github.com"));
    gh.set_response("A".repeat(10_000));
    assert!(gh.cut());
    assert!(gh.url().to_encoded().starts_with("https://"));
}

// ---- CleanupSelection -------------------------------------------------------------------------

fn make_cleanup_files() -> Vec<CleanupFile> {
    vec![
        CleanupFile {
            path: "Stara.md".to_owned(),
            title: "Stara".to_owned(),
            attachment: false,
            open_tasks: 2,
            reminders: 0,
            ..CleanupFile::default()
        },
        CleanupFile {
            path: "Pusta.md".to_owned(),
            title: "Pusta".to_owned(),
            attachment: false,
            open_tasks: 0,
            reminders: 1,
            ..CleanupFile::default()
        },
        CleanupFile {
            path: "assets/obraz.png".to_owned(),
            title: "obraz.png".to_owned(),
            attachment: true,
            picture: true,
            ..CleanupFile::default()
        },
    ]
}

#[test]
fn cleanup_selection_filtering_ticks_and_route() {
    let mut sel = CleanupSelection::new();
    sel.set_files(make_cleanup_files());
    assert_eq!(sel.shown().len(), 3);
    assert_eq!(sel.attachment_count(), 1);
    assert!(sel.take_events().contains(&CleanupSelectionEvent::Changed));

    // Filter to notes only.
    sel.set_kind("notes");
    assert_eq!(sel.shown().len(), 2);
    let all_notes = sel.with_all_shown(true);
    sel.set_ticked(all_notes);
    assert_eq!(sel.shown_ticked().len(), 2);
    assert_eq!(sel.ticked_with_work(), 2);

    // Filter to attachments only: previous note ticks stay in `ticked`, not in `shown_ticked`.
    sel.set_kind("attachments");
    assert_eq!(sel.shown().len(), 1);
    assert!(sel.shown_ticked().is_empty());

    let with_img = sel.with_ticked("assets/obraz.png", true);
    sel.set_ticked(with_img);
    assert_eq!(sel.shown_ticked(), &["assets/obraz.png"]);
    assert_eq!(sel.ticked().len(), 3);

    // Unchecking all shown only removes attachment tick, leaving note ticks intact.
    let without_att = sel.with_all_shown(false);
    sel.set_ticked(without_att);
    assert_eq!(sel.ticked().len(), 2);

    // Route ticks read `"selected"`; existing_ticks prunes non-existent files.
    let mut route = Object::new();
    route.insert(
        "selected",
        Value::Array(vec![Value::from("Stara.md"), Value::from("Usunięta.md")]),
    );
    assert_eq!(sel.route_ticks(&route), vec!["Stara.md", "Usunięta.md"]);
    sel.set_ticked(vec!["Stara.md".to_owned(), "Brak.md".to_owned()]);
    assert_eq!(sel.existing_ticks(), vec!["Stara.md"]);
}

// ---- ReplaceSession ---------------------------------------------------------------------------

fn open_mem_vault(name: &str, files: &[(&str, &str)]) -> Vault {
    let fs = Arc::new(MemFs::new());
    let root = format!("/{name}");
    fs.mkdir_p(&root);
    for (path, content) in files {
        let abs = format!("{root}/{path}");
        if let Some(slash) = abs.rfind('/') {
            fs.mkdir_p(&abs[..slash]);
        }
        fs.write_file(&abs, content.as_bytes(), None);
    }
    let mut vault = Vault::new(&root, &format!("/{name}-state"), fs, Arc::new(SystemClock));
    vault.open().expect("open vault");
    let _ = vault.take_events();
    vault
}

#[test]
fn replace_session_scan_ticks_apply_and_undo() {
    let mut vault = open_mem_vault(
        "replace",
        &[
            ("Dom.md", "- Żółw ma żółwia i ŻÓŁWIA\n- koniec\n"),
            ("Ogród.md", "- mały żółw w trawie\n"),
        ],
    );
    let mut session = ReplaceSession::new();
    session.set_query("żółw");
    session.set_replacement("jeż");
    assert!(session.debounce_active());

    session.scan_now(Some(&vault), WorkerPool::default(), None, &mut || false);
    assert!(!session.scanning());
    assert_eq!(session.file_count(), 2);
    assert_eq!(session.hit_count(), 4);
    assert_eq!(session.ticked_files(), 2);
    assert_eq!(session.ticked_hits(), 4);

    let rows = session.rows();
    assert!(
        rows.iter()
            .any(|r| r.kind == ReplaceRowKind::File && r.path == "Dom.md")
    );
    assert!(
        rows.iter()
            .any(|r| r.kind == ReplaceRowKind::Hit && r.path == "Dom.md")
    );

    // Untick hit #1 in Dom.md ("żółwia" -> keep it untouched).
    session.set_hit_ticked("Dom.md", 1, false);
    assert_eq!(session.ticked_hits(), 3);
    let dom_row = session
        .rows()
        .into_iter()
        .find(|r| r.kind == ReplaceRowKind::File && r.path == "Dom.md")
        .unwrap();
    assert_eq!(dom_row.tick, 1); // partial

    // Keep ticks across a rescan when nothing changed on disk.
    session.keep_ticks();
    session.scan_now(Some(&vault), WorkerPool::default(), None, &mut || false);
    assert_eq!(session.ticked_hits(), 3);

    // Apply all ticked hits.
    let _ = session.take_events();
    assert!(session.apply(Some(&mut vault), &mut || false));
    while session.applying() {
        session.on_slice_timer(Some(&mut vault), &mut || false);
    }
    let applied_token = session
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            ReplaceEvent::Applied {
                token,
                hits,
                files,
                changed,
                failed,
            } => {
                assert_eq!(hits, 3);
                assert_eq!(files, 2);
                assert!(changed.is_empty());
                assert!(failed.is_empty());
                Some(token)
            }
            _ => None,
        })
        .expect("Applied event");

    assert_eq!(
        vault.read_text("Dom.md").as_deref(),
        Some("- jeż ma żółwia i jeżIA\n- koniec\n")
    );
    assert_eq!(
        vault.read_text("Ogród.md").as_deref(),
        Some("- mały jeż w trawie\n")
    );

    // Undo restores both files cleanly.
    assert!(session.can_undo(applied_token, true));
    let _ = session.take_events();
    assert!(session.undo(Some(&mut vault), applied_token, &mut || false));
    while session.applying() {
        session.on_slice_timer(Some(&mut vault), &mut || false);
    }
    assert!(session.take_events().iter().any(|e| matches!(
        e,
        ReplaceEvent::Undone { restored: 2, left } if left.is_empty()
    )));
    assert_eq!(
        vault.read_text("Dom.md").as_deref(),
        Some("- Żółw ma żółwia i ŻÓŁWIA\n- koniec\n")
    );
    assert_eq!(
        vault.read_text("Ogród.md").as_deref(),
        Some("- mały żółw w trawie\n")
    );
}

// ---- WorkspaceReminders -----------------------------------------------------------------------

#[derive(Default)]
struct RecordingSink {
    fires_when_closed: bool,
    scheduled: Vec<ScheduledNotification>,
    shown: Vec<ScheduledNotification>,
}

impl NotificationSink for RecordingSink {
    fn fires_when_closed(&self) -> bool {
        self.fires_when_closed
    }

    fn schedule(&mut self, notifications: &[ScheduledNotification]) {
        self.scheduled = notifications.to_vec();
    }

    fn show_now(&mut self, notification: &ScheduledNotification) {
        self.shown.push(notification.clone());
    }
}

fn zoned(y: i16, m: i8, d: i8, hh: i8, mm: i8) -> ZonedDateTime {
    DateTime::new(y, m, d, hh, mm, 0, 0)
        .unwrap()
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap()
}

#[test]
fn workspace_reminders_schedule_snooze_complete_and_countdown() {
    let mut vault = open_mem_vault(
        "reminders",
        &[(
            "Zadania.md",
            "- [ ] Zadzwonić do mamy ⏰ 2026-11-20 11:00\n",
        )],
    );
    let mut index = VaultIndex::new(VaultConfig::default());
    index.set_time_zone(TimeZone::UTC);
    index_file(&mut vault, &mut index, "Zadania.md");

    let clock_val = Arc::new(Mutex::new(zoned(2026, 11, 20, 10, 0)));
    let clock_ref = clock_val.clone();
    let mut reminders = WorkspaceReminders::new(
        Arc::new(move || clock_ref.lock().unwrap().clone()),
        TimeZone::UTC,
    );
    reminders.set_language(
        &mut RemindersEnv {
            vault: None,
            index: None,
            sink: None,
        },
        "en",
    );
    let mut sink = RecordingSink::default();

    let vault_id = vault.id().to_owned();
    {
        let mut env = RemindersEnv {
            vault: Some(&mut vault),
            index: Some(&mut index),
            sink: Some(&mut sink),
        };
        reminders.attach(&mut env, &vault_id);
        reminders.start(&mut env);
    }
    assert!(reminders.is_running());
    assert_eq!(reminders.upcoming().len(), 1);
    let row = reminders.next().expect("next reminder");
    assert_eq!(row.path, "Zadania.md");
    assert!(row.title.contains("Zadzwonić do mamy"));
    assert!(!sink.scheduled.is_empty());
    assert_eq!(sink.scheduled[0].vault, vault_id);

    // Countdown formatting.
    assert_eq!(WorkspaceReminders::countdown_text(0), "now");
    assert_eq!(WorkspaceReminders::countdown_text(45), "in 45 min");
    assert_eq!(WorkspaceReminders::countdown_text(60), "in 1 h");
    assert_eq!(WorkspaceReminders::countdown_text(90), "in 1 h 30 min");
    assert_eq!(WorkspaceReminders::countdown_text(24 * 60), "in 1 day(s)");
    assert_eq!(reminders.countdown_to("2026-11-20 11:00"), "in 1 h");

    // Hide note text mode strips private text from sink payloads.
    reminders.set_hide_note_text(Some(&mut sink), true);
    assert!(!sink.scheduled[0].title.contains("Zadzwonić"));
    reminders.set_hide_note_text(Some(&mut sink), false);

    // Snooze by 15 minutes from current time (10:00 -> 10:15).
    let id = row.id.clone();
    {
        let mut env = RemindersEnv {
            vault: Some(&mut vault),
            index: Some(&mut index),
            sink: Some(&mut sink),
        };
        assert!(reminders.snooze(&mut env, &id, 15));
    }
    let after_snooze = vault.read_text("Zadania.md").unwrap();
    assert!(after_snooze.contains("2026-11-20 10:15"), "{after_snooze}");
    index_file(&mut vault, &mut index, "Zadania.md");

    // Refresh & complete via notification action (foreign notebook id refused).
    {
        let mut env_for_refresh = RemindersEnv {
            vault: Some(&mut vault),
            index: Some(&mut index),
            sink: Some(&mut sink),
        };
        reminders.refresh(&mut env_for_refresh);
        let new_id = reminders.next().unwrap().id;
        let mut foreign = ScheduledNotification::new(new_id.clone(), zoned(2026, 11, 20, 10, 15));
        foreign.vault = "other-vault".to_owned();
        foreign.path = "Zadania.md".to_owned();
        assert!(!reminders.complete_notification(&mut env_for_refresh, &foreign, None));
        assert!(reminders.complete(&mut env_for_refresh, &new_id));
    }
    let after_done = vault.read_text("Zadania.md").unwrap();
    assert!(after_done.starts_with("- [x] "), "{after_done}");

    // Calendar event VALARM via extra source routes to Calendar date on open_missed().
    reminders.set_extra_source(Some(Box::new(|_, _| {
        let mut cal_notif = ScheduledNotification::new("cal-1", zoned(2026, 11, 20, 10, 5));
        cal_notif.path = format!("{EVENT_NOTIFICATION_PREFIX}2026-11-20");
        cal_notif.title = "Spotkanie".to_owned();
        vec![cal_notif]
    })));
    {
        let mut env = RemindersEnv {
            vault: Some(&mut vault),
            index: Some(&mut index),
            sink: Some(&mut sink),
        };
        reminders.refresh(&mut env);
        let _ = reminders.take_events();
        reminders.open_missed(&mut env, "cal-1");
        let events = reminders.take_events();
        assert!(events.iter().any(|e| matches!(
            e,
            RemindersEvent::NavigationRequested(ReminderRoute::Calendar { date })
                if date == "2026-11-20"
        )));
    }
    assert!(reminders.show_notification(Some(&mut sink), "custom-1", "Tytuł", "Treść"));
    assert!(sink.shown.iter().any(|n| n.id == "custom-1"));

    // Detach cleans up cleanly.
    let mut env = RemindersEnv {
        vault: Some(&mut vault),
        index: Some(&mut index),
        sink: Some(&mut sink),
    };
    reminders.detach(&mut env);
    assert!(!reminders.is_running());

    // Suppress unused warning on ChangeSource import check via a simple write.
    assert!(vault.write_text("Done.md", "- ok\n", ChangeSource::User));
}
