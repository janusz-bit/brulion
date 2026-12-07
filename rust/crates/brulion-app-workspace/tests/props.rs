//! Property-based (`proptest`) invariants for `brulion-app-workspace`:
//! - `ReplaceSession` tick/count/apply/undo invariants
//! - `CleanupSelection` filter/selection/work-count invariants
//! - History & trash invariants
//! - Query/filter/cache invariants
//! - Folder/relocation invariants
//! - `external_file_type` and `utf8_complete_prefix` invariants

mod common;

use brulion_app_workspace::{
    CleanupSelection, ReplaceRowKind, ReplaceSession, UnreferencedFileRow, external_file_type,
    utf8_complete_prefix,
};
use brulion_notebook::pool::WorkerPool;
use proptest::prelude::*;

use common::TestEnv;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `utf8_complete_prefix` always returns a prefix <= len that never panics and is valid UTF-8
    /// whenever the full input was valid UTF-8 sliced at an arbitrary byte index.
    #[test]
    fn utf8_complete_prefix_never_splits_valid_utf8(
        s in "[a-zA-Z0-9 ąćęłńóśźż😀🚀]{1,40}",
        cut_ratio in 0usize..=100,
    ) {
        let bytes = s.as_bytes();
        let cut = (bytes.len() * cut_ratio) / 100;
        let prefix_len = utf8_complete_prefix(&bytes[..cut]);
        prop_assert!(prefix_len <= cut);
        prop_assert!(std::str::from_utf8(&bytes[..prefix_len]).is_ok());
        // Never drops more than 3 bytes of an incomplete UTF-8 char.
        prop_assert!(cut - prefix_len <= 3);
    }

    /// `external_file_type` never allows unknown/executable extensions regardless of bytes.
    #[test]
    fn external_file_type_rejects_disallowed_extensions(
        ext in prop::sample::select(vec!["sh", "exe", "bat", "html", "js", "svg", "md", "png", "lnk"]),
        head in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let name = format!("file.{ext}");
        prop_assert!(!external_file_type(&name, &head).allowed());
    }

    /// `CleanupSelection` invariants:
    /// - `shown_ticked` is always a subset of both `ticked` and `shown` paths
    /// - `ticked_with_work <= ticked.len()`
    /// - `with_all_shown(true)` includes every `shown` path; `with_all_shown(false)` includes none.
    #[test]
    fn cleanup_selection_invariants(
        specs in prop::collection::vec((any::<bool>(), 0usize..4, 0usize..4), 1..15),
        kind in prop::sample::select(vec!["all", "notes", "attachments"]),
        tick_flags in prop::collection::vec(any::<bool>(), 1..15),
    ) {
        let files: Vec<UnreferencedFileRow> = specs
            .iter()
            .enumerate()
            .map(|(i, &(attachment, open_tasks, reminders))| UnreferencedFileRow {
                path: if attachment {
                    format!("assets/f{i}.png")
                } else {
                    format!("Page{i}.md")
                },
                title: format!("Item{i}"),
                attachment,
                open_tasks,
                reminders,
                ..UnreferencedFileRow::default()
            })
            .collect();

        let ticked: Vec<String> = files
            .iter()
            .enumerate()
            .filter(|(i, _)| tick_flags.get(*i).copied().unwrap_or(false))
            .map(|(_, f)| f.path.clone())
            .collect();

        let mut sel = CleanupSelection::new();
        sel.set_files(files.clone());
        sel.set_kind(kind);
        sel.set_ticked(ticked);

        let shown_paths: Vec<&str> = sel.shown().iter().map(|r| r.path.as_str()).collect();
        for p in sel.shown_ticked() {
            prop_assert!(shown_paths.contains(&p.as_str()));
            prop_assert!(sel.ticked().contains(p));
        }
        prop_assert!(sel.ticked_with_work() <= sel.ticked().len());

        let all_on = sel.with_all_shown(true);
        for p in &shown_paths {
            prop_assert!(all_on.iter().any(|x| x == p));
        }
        let all_off = sel.with_all_shown(false);
        for p in &shown_paths {
            prop_assert!(!all_off.iter().any(|x| x == p));
        }
    }

    /// `ReplaceSession` invariants:
    /// - Row count equals files + visible hits (+ more rows)
    /// - Ticking/unticking maintains `ticked_hits <= hit_count` and `ticked_files <= file_count`
    /// - Applying then undoing restores every file verbatim.
    #[test]
    fn replace_session_apply_and_undo_roundtrip(
        counts in prop::collection::vec(1usize..4, 1..5),
        untick_first in any::<bool>(),
    ) {
        let env = TestEnv::new();
        let mut originals = Vec::new();
        for (i, &n) in counts.iter().enumerate() {
            let path = format!("Note{i}.md");
            let body: String = (0..n).map(|k| format!("- token item {k}\n")).collect();
            env.write_text(&path, &body);
            originals.push((path, body));
        }
        let mut ws = env.open_workspace();

        let mut session = ReplaceSession::new();
        session.set_query("token");
        session.set_replacement("REPLACED");
        session.scan_now(ws.vault(), WorkerPool::default(), None, &mut || false);

        let total_expected: usize = counts.iter().sum();
        prop_assert_eq!(session.file_count(), counts.len());
        prop_assert_eq!(session.hit_count(), total_expected);
        prop_assert_eq!(session.ticked_hits(), total_expected);

        let file_rows = (0..session.row_count())
            .filter_map(|i| session.row_data(i))
            .filter(|r| r.kind == ReplaceRowKind::File)
            .count();
        prop_assert_eq!(file_rows, counts.len());

        if untick_first {
            session.set_hit_ticked("Note0.md", 0, false);
            prop_assert_eq!(session.ticked_hits(), total_expected - 1);
        }
        prop_assert!(session.ticked_files() <= session.file_count());
        prop_assert!(session.ticked_hits() <= session.hit_count());

        let _ = session.take_events();
        if session.ticked_hits() > 0 {
            prop_assert!(session.apply(ws.vault_mut(), &mut || false));
            ws.process_vault_events();
            let token = session
                .take_events()
                .into_iter()
                .find_map(|e| match e {
                    brulion_app_workspace::ReplaceEvent::Applied { token, .. } => Some(token),
                    _ => None,
                })
                .unwrap();
            prop_assert!(session.undo(token, ws.vault_mut(), &mut || false));
            ws.process_vault_events();
            for (path, orig) in &originals {
                let got = ws.read(path);
                prop_assert_eq!(got.as_deref(), Some(orig.as_str()));
            }
        }
    }

    /// Folder creation & page relocation invariants:
    /// - Creating a valid folder adds it to `folder_paths()`
    /// - Moving a page into that folder preserves its content and updates `exists()`.
    #[test]
    fn folder_create_and_move_preserves_content(
        folder in "[A-Za-z][A-Za-z0-9]{1,8}",
        body in "[a-zA-Z0-9 ]{1,30}",
    ) {
        let env = TestEnv::new();
        let content = format!("- {body}\n");
        env.write_text("Start.md", &content);
        let mut ws = env.open_workspace();

        let created = ws.create_folder(&folder);
        prop_assert_eq!(&created, &folder);
        prop_assert!(ws.folder_paths().contains(&folder));

        let moved = ws.move_path("Start.md", &folder);
        let expected_path = format!("{folder}/Start.md");
        prop_assert_eq!(&moved, &expected_path);
        prop_assert!(!ws.exists("Start.md"));
        prop_assert!(ws.exists(&expected_path));
        let got = ws.read(&expected_path);
        prop_assert_eq!(got.as_deref(), Some(content.as_str()));
    }

    /// History & trash invariants:
    /// - Writing distinct versions after throttle records history snapshots; restoring any snapshot
    ///   brings back its exact text.
    /// - Deleting then restoring a page brings back its exact text and drops trash_count to 0.
    #[test]
    fn history_and_trash_roundtrip(
        v1 in "[a-zA-Z0-9]{2,16}",
        v2 in "[a-zA-Z0-9]{2,16}",
    ) {
        prop_assume!(v1 != v2);
        let env = TestEnv::new();
        env.write_text("Memo.md", &v1);
        let mut ws = env.open_workspace();

        env.clock.advance_ms(400_000);
        prop_assert!(ws.write("Memo.md", &v2));
        let hist = ws.history("Memo.md");
        prop_assert!(!hist.is_empty());
        prop_assert_eq!(ws.history_text(&hist[0].id), v1.clone());
        prop_assert!(ws.restore_version("Memo.md", &hist[0].id));
        let restored_v1 = ws.read("Memo.md");
        prop_assert_eq!(restored_v1.as_deref(), Some(v1.as_str()));

        let trash_path = ws.delete_page("Memo.md");
        prop_assert!(!trash_path.is_empty());
        prop_assert_eq!(ws.trash_count(), 1);
        let restored = ws.restore(&trash_path);
        prop_assert_eq!(&restored, "Memo.md");
        prop_assert_eq!(ws.trash_count(), 0);
        let after_trash = ws.read("Memo.md");
        prop_assert_eq!(after_trash.as_deref(), Some(v1.as_str()));
    }

    /// Query cache invariants:
    /// - Running `n` distinct calendar ranges never exceeds `MAX_CACHED_RANGES` cached keys.
    #[test]
    fn calendar_query_cache_stays_bounded(n in 1usize..16) {
        let env = TestEnv::new();
        env.write_text("Cal.md", "- [ ] Task 📅 2026-05-15\n");
        let mut ws = env.open_workspace();
        for day in 1..=n {
            let d = format!("2026-05-{day:02}");
            let _ = ws.calendar_items(&d, &d);
        }
        prop_assert!(ws.cached_lists().len() <= brulion_app_workspace::MAX_CACHED_RANGES);
    }
}
