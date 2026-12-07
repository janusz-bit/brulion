//! Ports all UI-free tests from `tests/app/shell/tst_workspace.cpp` (skipping `folderTree*` tests
//! owned by sibling crate `brulion-app-navigation`).

mod common;

use std::collections::HashMap;

use brulion_app_editor::host::{HostEvent, ValueMap};
use brulion_app_workspace::{
    ApplicationState, WorkspaceEvent, WorkspacePlatform, utf8_complete_prefix,
};
use brulion_markdown::Value;

use common::{TestEnv, host_events, tiny_png};

#[test]
fn open_close_journal_marks_and_background_indexing() {
    let env = TestEnv::new();
    env.write_text("journals/2026-05-14.md", "- Yesterday\n");
    env.write_text("journals/2026-05-15.md", "- Today\n");
    env.write_text("Alpha.md", "- Note A\n");
    env.write_text("Beta.md", "- Note B\n");

    let mut ws = env.make_workspace();
    assert!(!ws.is_open());
    assert!(!ws.ready());

    ws.open(&env.root, &env.state_dir).unwrap();
    assert!(ws.is_open());
    while ws.indexing() {
        ws.index_chunk();
    }
    assert!(ws.ready());
    assert_eq!(ws.journal_count(), 2);
    assert_eq!(ws.page_count(), 4);
    assert_eq!(ws.pages_without_journals(), 2);

    let marks = ws.journal_marks(&[
        "2026-05-13".into(),
        "2026-05-14".into(),
        "2026-05-15".into(),
        "2026-05-16".into(),
    ]);
    assert_eq!(marks.get("2026-05-14"), Some(&vec!["journal".to_owned()]));
    assert_eq!(marks.get("2026-05-15"), Some(&vec!["journal".to_owned()]));
    assert!(!marks.contains_key("2026-05-13"));
    assert!(!marks.contains_key("2026-05-16"));

    let journals = ws.journals(0, 10);
    assert_eq!(journals.len(), 2);
    assert_eq!(journals[0].date, "2026-05-15");

    ws.close();
    assert!(!ws.is_open());
    assert_eq!(ws.journal_count(), 0);
}

#[test]
fn read_write_atomic_read_text_start_and_change_signals() {
    let env = TestEnv::new();
    env.write_text("Notes.md", "Zażółć gęślą jaźń\nSecond line\n");
    let mut ws = env.open_workspace();

    // `read_text_start` never splits a trailing multibyte UTF-8 character!
    let full = ws.read_text_start("Notes.md", 1024);
    assert!(full.ok);
    assert!(!full.truncated);
    assert_eq!(full.text, "Zażółć gęślą jaźń\nSecond line\n");

    let cut = ws.read_text_start("Notes.md", 3); // "Za" + first byte of 'ż' (0xC5 0xBC)
    assert!(cut.ok);
    assert!(cut.truncated);
    assert_eq!(cut.text, "Za");
    assert_eq!(cut.bytes, 2);

    // Writing emits RevisionChanged, FilesChanged, HostEvent::FileChanged & IndexChanged.
    let _ = ws.take_events();
    let rev_before = ws.revision();
    assert!(ws.write("Notes.md", "Updated #fresh\n"));
    assert!(ws.revision() > rev_before);
    let ev = ws.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        WorkspaceEvent::FilesChanged(paths) if paths.contains(&"Notes.md".to_owned())
    )));
    let hev = host_events(&ev);
    assert!(hev.contains(&HostEvent::FileChanged("Notes.md".into())));
    assert!(hev.contains(&HostEvent::IndexChanged));

    // Encrypted note refuses plaintext writes!
    env.write_text("Secret.md.enc", "{\"version\":\"1.0\"}");
    ws.vault_mut().unwrap().rescan();
    ws.process_vault_events();
    let _ = ws.take_events();
    assert!(!ws.write("Secret.md.enc", "plain secret"));
    let ev_enc = ws.take_events();
    assert!(ev_enc.iter().any(|e| matches!(
        e,
        WorkspaceEvent::ErrorOccurred(msg) if msg.contains("encrypted page")
    )));
}

#[test]
fn editor_file_watching_and_foreground_rescan() {
    let env = TestEnv::new();
    env.write_text("Watch.md", "initial\n");
    let mut ws = env.open_workspace();

    ws.editor_opened("Watch.md");
    ws.editor_opened("Watch.md"); // ref-counted
    ws.editor_closed("Watch.md");

    // Simulate background -> external edit -> foreground active rescan.
    ws.application_state_changed(ApplicationState::Inactive);
    env.clock.advance_ms(3000);
    env.write_text("Watch.md", "edited-outside\n");
    let _ = ws.take_events();
    ws.application_state_changed(ApplicationState::Active);

    assert_eq!(ws.read("Watch.md").unwrap(), "edited-outside\n");
    let hev = host_events(&ws.take_events());
    assert!(hev.contains(&HostEvent::FileChanged("Watch.md".into())));

    ws.editor_closed("Watch.md");
}

#[test]
fn attachments_import_dedup_discard_and_android_document_uri() {
    #[derive(Debug)]
    struct AndroidPickPlatform {
        vault_root: String,
        external_files: HashMap<String, Vec<u8>>,
    }
    impl WorkspacePlatform for AndroidPickPlatform {
        fn local_path_of_document(&self, uri: &str, _root: &str) -> Option<String> {
            uri.strip_prefix("content://doc/")
                .map(|rel| format!("{}/{rel}", self.vault_root))
        }
        fn read_local_file(&self, path: &str, max_bytes: u64) -> Option<Vec<u8>> {
            let bytes = self.external_files.get(path)?.clone();
            ((bytes.len() as u64) <= max_bytes).then_some(bytes)
        }
        fn local_file_exists(&self, path: &str) -> bool {
            self.external_files.contains_key(path)
        }
    }

    let env = TestEnv::new();
    let png = tiny_png(16, 16);
    env.write_bytes("assets/inside.png", &png);

    let mut ext_files = HashMap::new();
    ext_files.insert("/external/drop.png".into(), png.clone());

    let mut ws = env.make_workspace();
    ws.set_platform(Box::new(AndroidPickPlatform {
        vault_root: env.root.clone(),
        external_files: ext_files,
    }));
    ws.open(&env.root, &env.state_dir).unwrap();
    ws.finish_indexing();
    let _ = ws.take_events();

    // Nameless pasted PNG sniffs extension automatically.
    let saved = ws.save_attachment("", &png);
    assert!(saved.starts_with("assets/attachment-"));
    assert!(saved.ends_with(".png"));

    // Import deduplicates identical bytes and discard_import only removes abandoned copies.
    let imp1 = ws.import_attachment("photo.png", &png);
    assert_eq!(imp1, "assets/photo.png");
    let imp2 = ws.import_attachment("photo.png", &png);
    assert_eq!(imp2, "assets/photo.png");
    // Used a second time -> no longer treated as abandoned copy.
    ws.discard_import(&imp1);
    assert!(ws.exists("assets/photo.png"));

    // Fresh single import CAN be discarded cleanly.
    let other_png = tiny_png(8, 8);
    let imp_temp = ws.import_attachment("temp.png", &other_png);
    assert_eq!(imp_temp, "assets/temp.png");
    ws.discard_import(&imp_temp);
    assert!(!ws.exists("assets/temp.png"));

    // Android content:// URI pointing inside vault reuses file in place without copying.
    let reused = ws.import_attachment_url("content://doc/assets/inside.png", 10_000_000);
    assert_eq!(reused, "assets/inside.png");

    // Picture helpers.
    assert!(ws.is_picture("assets/inside.png"));
    assert!(ws.can_decode_picture("assets/inside.png"));
    assert_eq!(ws.picture_size("assets/inside.png"), Some((16, 16)));
    let pics = ws.picture_attachments("inside", 10);
    assert_eq!(pics.len(), 1);
    assert_eq!(pics[0].path, "assets/inside.png");
}

#[test]
fn templates_journals_periodic_notes_and_page_creation() {
    let env = TestEnv::new();
    env.write_text("templates/Meeting.md", "# {{title}}\n- Date: {{date}}\n");
    env.write_text("templates/journal.md", "## {{date}}\n- ");
    env.write_text("templates/weekly.md", "# Week {{week}}\n");
    let mut ws = env.open_workspace();

    let tpls = ws.templates();
    assert_eq!(tpls.len(), 3);
    assert_eq!(tpls[0].title, "journal");

    // Ensure journal fills template and creates file.
    let jpath = ws.ensure_journal("2026-05-15");
    assert_eq!(jpath, "journals/2026-05-15.md");
    assert!(ws.read(&jpath).unwrap().contains("## 2026-05-15"));
    assert_eq!(ws.journal_date(&jpath), "2026-05-15");

    // Periodic note metadata & parsing.
    let weekly = ws.periodic_note("week", "2026-05-15");
    assert_eq!(weekly.get("period"), Some(&Value::String("week".into())));
    assert_eq!(
        weekly.get("start"),
        Some(&Value::String("2026-05-11".into()))
    );
    assert_eq!(weekly.get("end"), Some(&Value::String("2026-05-17".into())));
    assert_eq!(
        weekly.get("template"),
        Some(&Value::String("templates/weekly.md".into()))
    );
    assert_eq!(ws.parse_period("week", "2026-W20"), "2026-05-11");

    // Create page with mode and case-insensitive collision notice.
    let created = ws.create_page("Project Alpha", Some("Work"), "outline");
    assert_eq!(created, "Work/Project Alpha.md");
    assert!(ws.read(&created).unwrap().contains("brulion: outline"));

    let _ = ws.take_events();
    let dup = ws.create_page("project alpha", Some("Work"), "");
    assert_eq!(dup, "Work/Project Alpha.md");
    assert!(ws.take_events().iter().any(|e| matches!(
        e,
        WorkspaceEvent::NoticeOccurred(msg) if msg.contains("letter case")
    )));

    // Create canvas & untitled page.
    let canvas = ws.create_canvas("Work");
    assert!(canvas.starts_with("Work/Untitled canvas"));
    assert!(canvas.ends_with(".canvas"));
    let untitled = ws.create_untitled_page("Work", "");
    assert!(untitled.starts_with("Work/Untitled"));
    assert!(untitled.ends_with(".md"));
}

#[test]
fn folders_subfolders_relocation_links_tags_and_move_impact() {
    let env = TestEnv::new();
    env.write_text("Projects/Home.md", "- Task\n");
    env.write_text("Index.md", "- Link [[Home]] and #Home\n");
    env.write_bytes("assets/pic.png", &tiny_png(4, 4));
    let mut ws = env.open_workspace();

    // Folder validation & creation.
    assert!(!ws.folder_problem(".hidden").is_empty());
    assert!(!ws.folder_problem("Projects").is_empty());
    assert!(ws.folder_problem("Archive").is_empty());
    assert_eq!(ws.create_folder("Archive/2026"), "Archive/2026");
    assert!(ws.folder_paths().contains(&"Archive/2026".to_owned()));

    // Subfolders list excludes attachment-only folders ("assets").
    let subs = ws.subfolders("");
    let sub_paths: Vec<&str> = subs.iter().map(|s| s.path.as_str()).collect();
    assert!(sub_paths.contains(&"Projects"));
    assert!(sub_paths.contains(&"Archive"));
    assert!(!sub_paths.contains(&"assets"));

    // Incremental move_impact request delivers MoveImpactReady.
    let _ = ws.take_events();
    ws.request_move_impact("Projects/Home.md", "Archive");
    while ws.move_impact_step() {}
    let ev = ws.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        WorkspaceEvent::MoveImpactReady { path, target_folder, impact }
            if path == "Projects/Home.md"
                && target_folder == "Archive"
                && impact.get("ok") == Some(&Value::Bool(true))
    )));

    // Rename page updates wiki links and tags in Index.md!
    let renamed = ws.rename_page("Projects/Home.md", "House", false);
    assert_eq!(renamed, "Projects/House.md");
    let idx_text = ws.read("Index.md").unwrap();
    assert!(idx_text.contains("[[House]]"));
    assert!(idx_text.contains("#House"));

    // Moving special folder "assets" rebases attachmentsFolder setting and emits notice!
    let _ = ws.take_events();
    let moved_assets = ws.rename_folder("assets", "media", false);
    assert_eq!(moved_assets, "media");
    assert_eq!(
        ws.vault_config().get("attachmentsFolder"),
        Some(&Value::String("media".into()))
    );
    assert!(ws.take_events().iter().any(|e| matches!(
        e,
        WorkspaceEvent::NoticeOccurred(msg) if msg.contains("attachments folder")
    )));

    // Delete & restore folder.
    let trash = ws.delete_page("Archive");
    assert!(!trash.is_empty());
    assert!(!ws.folder_paths().contains(&"Archive".to_owned()));
    let restored = ws.restore(&trash);
    assert_eq!(restored, "Archive");
}

#[test]
fn suggestions_blocks_ensure_block_id_and_clipboard() {
    let env = TestEnv::new();
    env.write_text(
        "Alpha.md",
        "---\nstatus: open\nicon: book-open\n---\n- First block ^blk1\n- Second block #work\n",
    );
    env.write_text("Beta.md", "- Ref to ((blk1)) and [[Alpha]]\n");
    let mut ws = env.open_workspace();

    assert_eq!(ws.suggest_pages("Alp", 5)[0].path, "Alpha.md");
    assert!(!ws.suggest_blocks("First", 5).is_empty());
    assert!(ws.suggest_tags("wo", 5).iter().any(|t| t.tag == "work"));
    assert!(ws.property_keys().iter().any(|k| k.key == "status"));
    assert!(
        ws.property_values("status", "", 5)
            .iter()
            .any(|v| v.value == "open")
    );
    assert_eq!(ws.block_text("blk1"), "First block");
    assert!(ws.block_id_taken("blk1"));
    assert_eq!(ws.linked_block_text("Alpha.md", "blk1"), "First block");
    assert_eq!(ws.page_icon("Alpha.md").name, "book-open");

    // Ensure block id writes a new ^id into line 5 (0-based line of "- Second block #work").
    let new_id = ws.ensure_block_id("Alpha.md", 5);
    assert!(!new_id.is_empty());
    assert!(ws.read("Alpha.md").unwrap().contains(&format!("^{new_id}")));

    // Clipboard HTML render & HTML->Markdown roundtrip.
    let html = ws.render_html("- Hello **world** ((blk1))", "Beta.md");
    assert!(html.contains("<strong>world</strong>"));
    assert!(html.contains("First block"));
    let md = ws.html_to_markdown("<p>Hello <strong>world</strong></p>");
    assert!(md.contains("**world**"));
}

#[test]
fn config_settings_note_favorites_recent_fold_state_and_routes() {
    let env = TestEnv::new();
    env.write_text("Work/Team.md", "- Block A ^moved1\n");
    env.write_text("Other.md", "- Empty\n");
    let mut ws = env.open_workspace();

    // Update vault config.
    let mut cfg = ValueMap::new();
    cfg.insert("weekStartsOn".into(), Value::Int(7));
    cfg.insert("defaultReminderTime".into(), Value::String("08:30".into()));
    cfg.insert("pageMode".into(), Value::String("outline".into()));
    assert!(ws.set_config(&cfg));
    assert_eq!(ws.vault_config().get("weekStartsOn"), Some(&Value::Int(7)));

    // Invalid config refused.
    let mut bad_cfg = ValueMap::new();
    bad_cfg.insert("weekStartsOn".into(), Value::Int(9));
    assert!(!ws.set_config(&bad_cfg));

    // Move settings to settings note.
    let note_path = ws.move_settings_to_note();
    assert!(!note_path.is_empty());
    assert!(ws.exists(&note_path));

    // Favorites, recent pages, fold state follow renames and deletions!
    ws.set_favorite("Work/Team.md", true);
    assert!(ws.is_favorite("Work/Team.md"));
    ws.note_page_opened("Work/Team.md");
    assert_eq!(ws.recent_pages()[0].path, "Work/Team.md");
    ws.set_fold_state("Work/Team.md", &[5, 2, 5]);
    assert_eq!(ws.fold_state("Work/Team.md"), vec![2, 5]);

    let renamed = ws.rename_page("Work/Team.md", "Squad", false);
    assert_eq!(renamed, "Work/Squad.md");
    assert!(ws.is_favorite("Work/Squad.md"));
    assert_eq!(ws.recent_pages()[0].path, "Work/Squad.md");
    assert_eq!(ws.fold_state("Work/Squad.md"), vec![2, 5]);

    // Route resolution: tag -> page, moved blockId -> new page, linkPart -> folder.
    let mut tag_route = ValueMap::new();
    tag_route.insert("view".into(), Value::String("tag".into()));
    tag_route.insert("tag".into(), Value::String("Squad".into()));
    let resolved_tag = ws.resolve_route(&tag_route);
    assert_eq!(
        resolved_tag.get("view"),
        Some(&Value::String("page".into()))
    );
    assert_eq!(
        resolved_tag.get("path"),
        Some(&Value::String("Work/Squad.md".into()))
    );

    let mut moved_route = ValueMap::new();
    moved_route.insert("view".into(), Value::String("page".into()));
    moved_route.insert("path".into(), Value::String("Other.md".into()));
    moved_route.insert("blockId".into(), Value::String("moved1".into()));
    let resolved_moved = ws.resolve_route(&moved_route);
    assert_eq!(
        resolved_moved.get("path"),
        Some(&Value::String("Work/Squad.md".into()))
    );

    let mut part_route = ValueMap::new();
    part_route.insert("view".into(), Value::String("page".into()));
    part_route.insert("linkTarget".into(), Value::String("Work/Squad".into()));
    part_route.insert("linkPart".into(), Value::Int(1));
    let resolved_part = ws.resolve_route(&part_route);
    assert_eq!(
        resolved_part.get("view"),
        Some(&Value::String("allPages".into()))
    );
    assert_eq!(
        resolved_part.get("path"),
        Some(&Value::String("Work".into()))
    );

    // Automation URI emitted via open_url; javascript: refused.
    let _ = ws.take_events();
    ws.open_url("brulion://open?page=Other");
    assert!(ws.take_events().iter().any(|e| matches!(
        e,
        WorkspaceEvent::AutomationUriRequested(u) if u.starts_with("brulion://")
    )));
    ws.open_url("javascript:alert(1)");
    assert!(ws.take_events().is_empty());

    // Switcher lists recent pages first.
    let switcher = ws.switcher_pages("", 5);
    assert_eq!(switcher[0].path, "Work/Squad.md");

    // Task status update & clock stopping.
    ws.set_task_status_history(true);
    assert!(ws.write("Other.md", "- [ ] Do work\n"));
    assert!(ws.set_task_status("Other.md", 0, "doing"));
    let other_text = ws.read("Other.md").unwrap();
    assert!(other_text.contains("CLOCK:"));
    assert_eq!(ws.stop_task_clocks(), 1);

    // Queries, calendar items, day plan, cached_lists.
    assert!(ws.write(
        "Tasks.md",
        "- [ ] Pay rent 📅 2026-05-15 ⏰ 2026-05-15 09:00\n"
    ));
    let plan = ws.day_plan("2026-05-15");
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].time, "09:00");
    let qres = ws.run_query("type:tasks", "");
    assert_eq!(qres.get("ok"), Some(&Value::Bool(true)));
    assert!(!ws.cached_lists().is_empty());

    // Helper sanity check.
    assert_eq!(utf8_complete_prefix(b"abc"), 3);
    assert_eq!(utf8_complete_prefix(&[b'a', 0xE2, 0x82]), 1);
}
