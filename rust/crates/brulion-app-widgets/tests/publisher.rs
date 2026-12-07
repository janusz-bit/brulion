//! Tests for `WidgetPublisher` (debounced publishing, foreground/background flush, midnight
//! re-arming, app-lock redaction, empty onboarding snapshot, queued action draining and requeuing,
//! and reminder resending).

use std::rc::Rc;

use brulion_app_widgets::{DEBOUNCE_MS, FakeWidgetHost, PageRef, PublisherEvent, WidgetPublisher};
use brulion_qtjson::{Object, Value};
use jiff::civil::date;

fn sample_action_json(id: &str, text: &str) -> Value {
    let mut o = Object::new();
    o.insert("id", id);
    o.insert("kind", "task");
    o.insert("text", text);
    o.insert("date", "2026-10-27");
    o.insert("time", "09:30");
    o.insert("alarm", true);
    Value::Object(o)
}

#[test]
fn publisher_debounce_background_flush_and_midnight() {
    let host = Rc::new(FakeWidgetHost::new());
    host.open_vault(
        "/tmp/pub-vault",
        &[(
            "journals/2026-10-27.md",
            "- [ ] Zadzwonić do Łucji 📅 2026-10-27\n",
        )],
    );
    host.set_favorites(vec![PageRef {
        path: "Dom.md".to_owned(),
        title: "Dom".to_owned(),
    }]);

    let mut pub_ctrl = WidgetPublisher::new(host.clone());
    // Midnight timer armed on construction (14:05:00 -> 00:00:05 next day = 9h 55m 5s).
    assert_eq!(
        pub_ctrl.midnight_delay_ms(),
        (9 * 3600 + 55 * 60 + 5) * 1000
    );
    assert_eq!(
        pub_ctrl.take_events(),
        vec![PublisherEvent::MidnightArmed {
            delay_ms: (9 * 3600 + 55 * 60 + 5) * 1000
        }]
    );

    // Workspace edits start debounce rather than publishing immediately.
    pub_ctrl.on_files_changed();
    assert!(pub_ctrl.debounce_active());
    assert!(host.published_snapshots().is_empty());
    assert_eq!(
        pub_ctrl.take_events(),
        vec![PublisherEvent::DebounceStarted {
            delay_ms: DEBOUNCE_MS
        }]
    );

    // Leaving the app flushes pending debounced publish immediately.
    pub_ctrl.on_application_inactive();
    assert!(!pub_ctrl.debounce_active());
    assert_eq!(host.published_snapshots().len(), 1);
    assert!(pub_ctrl.caches().is_some());
    assert_eq!(
        pub_ctrl.take_events(),
        vec![
            PublisherEvent::DebounceStopped,
            PublisherEvent::SnapshotPublished {
                placed: 2,
                locked: false
            }
        ]
    );
    // Inactive again when debounce is off: no extra publish.
    pub_ctrl.on_application_inactive();
    assert_eq!(host.published_snapshots().len(), 1);

    // Midnight fires: publishes for the new day and re-arms the midnight timer.
    host.set_now(date(2026, 10, 28).at(0, 0, 5, 0));
    pub_ctrl.fire_midnight();
    assert_eq!(host.published_snapshots().len(), 2);
    assert_eq!(
        host.published_snapshots()[1].value("today").to_qstring(),
        "2026-10-28"
    );
    assert_eq!(pub_ctrl.midnight_delay_ms(), 24 * 3600 * 1000);
}

#[test]
fn publisher_app_lock_and_onboarding_empty() {
    let host = Rc::new(FakeWidgetHost::new());
    host.open_vault(
        "/tmp/lock-vault",
        &[("journals/2026-10-27.md", "- [ ] Tajne 📅 2026-10-27\n")],
    );
    let mut pub_ctrl = WidgetPublisher::new(host.clone());
    pub_ctrl.take_events();

    host.set_hides_widgets(true);
    pub_ctrl.on_app_lock_changed();
    pub_ctrl.fire_debounce();
    let snaps = host.published_snapshots();
    assert_eq!(snaps.len(), 1);
    assert!(snaps[0].value("locked").to_bool());
    assert!(snaps[0].value("tasks").is_undefined());
    assert!(snaps[0].value("vault").get("name").to_qstring().is_empty());

    // Entering onboarding publishes an empty snapshot and clears caches.
    pub_ctrl.on_app_status_changed("onboarding");
    assert!(pub_ctrl.caches().is_none());
    let snaps = host.published_snapshots();
    assert_eq!(snaps.len(), 2);
    assert!(snaps[1].value("vault").is_null());
}

#[test]
fn publisher_takes_and_requeues_actions_and_resends_reminders() {
    let host = Rc::new(FakeWidgetHost::new());
    host.open_vault("/tmp/act-vault", &[]);
    host.set_queued_actions(vec![
        sample_action_json("1", "Kupić mleko"),
        sample_action_json("2", "   "), // blank: skipped without failure
    ]);

    let mut pub_ctrl = WidgetPublisher::new(host.clone());
    pub_ctrl.take_events();

    // doneTargetChanged publishes snapshot and drains actions.
    pub_ctrl.on_done_target_changed();
    assert_eq!(
        host.appended_blocks(),
        vec!["- [ ] Kupić mleko ⏰! 2026-10-27 09:30"]
    );
    assert!(host.requeued_actions().is_empty());
    assert_eq!(host.toasts().len(), 1);
    assert_eq!(host.toasts()[0].1, "success");

    // Failed write requeues the action and shows an error toast.
    host.set_fail_append(true);
    host.set_queued_actions(vec![sample_action_json("3", "Zażółć\ngęślą")]);
    pub_ctrl.on_widget_actions_queued();
    assert_eq!(host.requeued_actions().len(), 1);
    assert_eq!(host.requeued_actions()[0].get("id").to_qstring(), "3");
    let toasts = host.toasts();
    assert_eq!(toasts.last().unwrap().1, "error");
    assert!(toasts.last().unwrap().0.contains("Zażółć gęślą"));

    // External note write triggers reminder resend.
    pub_ctrl.on_widget_note_written("journals/2026-10-27.md");
    assert_eq!(host.resent_count(), 1);
}
