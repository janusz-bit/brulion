//! The plain views and event enums of `src/types.rs`: defaults, equality over every field, and
//! clones that keep Polish text intact.

use brulion_app_sync::{
    FirstSyncEvent, GitHubEvent, HistoryRowView, LiveSyncView, RunDetailsView, SyncEvent,
    SyncFileErrorView, SyncReportView, SyncthingStatusView,
};

#[test]
fn defaults_are_empty() {
    let report = SyncReportView::default();
    assert_eq!(report.uploaded, 0);
    assert!(report.conflict_paths.is_empty());
    assert!(report.errors.is_empty());
    assert!(!report.cancelled && !report.failed);
    assert!(report.failure.is_empty());

    let live = LiveSyncView::default();
    assert!(!live.running);
    assert!(live.active.is_empty() && live.waiting_for.is_empty());

    let details = RunDetailsView::default();
    assert!(details.phases.is_empty());
    assert_eq!(details.more_errors, 0);
    assert_eq!(details.row, HistoryRowView::default());

    let syncthing = SyncthingStatusView::default();
    assert!(!syncthing.enabled);
    assert_eq!(syncthing.completion, 0.0);
}

#[test]
fn first_sync_events_compare_every_field() {
    let finished = FirstSyncEvent::Finished {
        ok: false,
        downloaded: 2,
        code: "not-found".to_owned(),
        message: "Folder „Żółw ąćęłńóśźż” zniknął".to_owned(),
    };
    assert_eq!(finished.clone(), finished);
    for other in [
        FirstSyncEvent::Finished {
            ok: true,
            downloaded: 2,
            code: "not-found".to_owned(),
            message: "Folder „Żółw ąćęłńóśźż” zniknął".to_owned(),
        },
        FirstSyncEvent::Finished {
            ok: false,
            downloaded: 3,
            code: "not-found".to_owned(),
            message: "Folder „Żółw ąćęłńóśźż” zniknął".to_owned(),
        },
        FirstSyncEvent::Finished {
            ok: false,
            downloaded: 2,
            code: "server".to_owned(),
            message: "Folder „Żółw ąćęłńóśźż” zniknął".to_owned(),
        },
        FirstSyncEvent::Finished {
            ok: false,
            downloaded: 2,
            code: "not-found".to_owned(),
            message: "Folder „Zolw” zniknal".to_owned(),
        },
        FirstSyncEvent::Progress { done: 2, total: 2 },
    ] {
        assert_ne!(other, finished);
    }
    assert_ne!(
        FirstSyncEvent::Progress { done: 1, total: 2 },
        FirstSyncEvent::Progress { done: 2, total: 1 }
    );
    let debug = format!("{finished:?}");
    assert!(debug.contains("Żółw ąćęłńóśźż"), "{debug}");
}

#[test]
fn sync_events_carry_their_payloads() {
    let moved = SyncEvent::FolderMovedHere {
        from: "Stare/Łąki".to_owned(),
        to: "Nowe/Łąki ąę".to_owned(),
    };
    assert_eq!(moved.clone(), moved);
    assert_ne!(
        moved,
        SyncEvent::FolderMovedHere {
            from: "Nowe/Łąki ąę".to_owned(),
            to: "Stare/Łąki".to_owned(),
        }
    );
    let folders = SyncEvent::FoldersChanged {
        paths: vec!["Źródła".to_owned(), "Ćwiczenia".to_owned()],
    };
    assert_ne!(
        folders,
        SyncEvent::FoldersChanged {
            paths: vec!["Ćwiczenia".to_owned(), "Źródła".to_owned()],
        },
        "order matters"
    );
    assert_ne!(SyncEvent::StatusChanged, SyncEvent::LiveChanged);
    assert_ne!(
        GitHubEvent::OperationFinished {
            operation: "pull".to_owned(),
            ok: true,
            message: String::new(),
            tone: "success".to_owned(),
        },
        GitHubEvent::OperationFinished {
            operation: "commit".to_owned(),
            ok: true,
            message: String::new(),
            tone: "success".to_owned(),
        }
    );
}

#[test]
fn views_clone_deeply() {
    let mut report = SyncReportView {
        conflict_paths: vec!["Dziennik/Środa.md".to_owned()],
        errors: vec![SyncFileErrorView {
            path: "Żółw.md".to_owned(),
            title: "Żółw".to_owned(),
            code: "forbidden".to_owned(),
            text: "Brak dostępu".to_owned(),
            message: "403".to_owned(),
        }],
        ..SyncReportView::default()
    };
    let copy = report.clone();
    report.errors[0].title.push('!');
    report.conflict_paths.push("Łąka.md".to_owned());
    assert_eq!(copy.errors[0].title, "Żółw");
    assert_eq!(copy.conflict_paths, vec!["Dziennik/Środa.md".to_owned()]);
    assert_ne!(copy, report);
}
