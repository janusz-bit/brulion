//! Ports `tests/app/shell/tst_workspace_editor.cpp` using `PageController` over `SharedWorkspace`.

mod common;

use std::rc::Rc;

use brulion_app_editor::controller::{MergeOutcome, PageController};
use brulion_app_editor::host::{AsyncWrite, EditorHost, HostEvent, WriteResult};
use brulion_app_workspace::{ReplaceEvent, ReplaceSession, SharedWorkspace};
use brulion_notebook::pool::WorkerPool;

use common::{TestEnv, host_events};

fn relay_host_events(ws: &SharedWorkspace, ctrl: &mut PageController) {
    let events = ws.borrow_mut().take_events();
    for ev in host_events(&events) {
        ctrl.handle_host_event(&ev);
    }
}

#[test]
fn replace_requests_save_of_open_editors_before_scanning_and_applying() {
    let env = TestEnv::new();
    env.write_text("Note.md", "- alpha original\n");
    let ws = env.open_shared();

    let mut ctrl = PageController::new();
    ctrl.set_host(Some(Rc::new(ws.clone()) as Rc<dyn EditorHost>));
    ctrl.set_path("Note.md");
    relay_host_events(&ws, &mut ctrl);

    // Edit in memory without flushing to disk yet.
    ctrl.set_body(0, "beta unsaved");
    assert!(ctrl.dirty());

    let mut replace = ReplaceSession::new();
    replace.set_query("beta");
    replace.set_replacement("gamma");
    let _ = replace.take_events();

    // Flush open editors when ReplaceSession asks (`SaveOpenEditorsRequested`).
    {
        let w = ws.borrow();
        replace.scan_now(w.vault(), WorkerPool::default(), None, &mut || false);
    }
    let rev = replace.take_events();
    assert!(rev.contains(&ReplaceEvent::SaveOpenEditorsRequested));
    // Simulate shell saving open editors on `SaveOpenEditorsRequested`, then rescanning.
    ctrl.handle_host_event(&HostEvent::SaveOpenEditorsRequested);
    assert!(!ctrl.dirty());
    assert_eq!(env.read_text("Note.md").unwrap(), "- beta unsaved\n");

    {
        let w = ws.borrow();
        replace.scan_now(w.vault(), WorkerPool::default(), None, &mut || false);
    }
    assert_eq!(replace.hit_count(), 1);

    {
        let mut w = ws.borrow_mut();
        assert!(replace.apply(w.vault_mut(), &mut || false));
        w.process_vault_events();
    }
    relay_host_events(&ws, &mut ctrl);
    assert_eq!(env.read_text("Note.md").unwrap(), "- gamma unsaved\n");
}

fn merge_appended(base: &str, local: &str, remote: &str) -> MergeOutcome {
    if local == remote || remote == base {
        return MergeOutcome {
            text: local.to_owned(),
            clean: true,
        };
    }
    if local == base {
        return MergeOutcome {
            text: remote.to_owned(),
            clean: true,
        };
    }
    if let Some(appended) = remote.strip_prefix(base) {
        return MergeOutcome {
            text: format!("{local}{appended}"),
            clean: true,
        };
    }
    MergeOutcome {
        text: local.to_owned(),
        clean: false,
    }
}

#[test]
fn external_append_merges_with_unsaved_editor_changes() {
    let env = TestEnv::new();
    env.write_text("Shared.md", "- Line 1\n- Line 2\n");
    let ws = env.open_shared();

    let mut ctrl = PageController::new();
    ctrl.set_merge_function(Some(Box::new(merge_appended)));
    ctrl.set_host(Some(Rc::new(ws.clone()) as Rc<dyn EditorHost>));
    ctrl.set_path("Shared.md");
    relay_host_events(&ws, &mut ctrl);

    // Local edit on block 0.
    ctrl.set_body(0, "Line 1 edited");
    assert!(ctrl.dirty());

    // Meanwhile an external process appends a third block directly on disk before the watcher
    // fires (matching `writeBehind` in `tst_workspace_editor.cpp`).
    env.clock.advance_ms(2000);
    env.write_text("Shared.md", "- Line 1\n- Line 2\n- Line 3 external\n");

    // Save now: CAS sees the external change, merges, and saves both edits cleanly.
    assert!(ctrl.save());
    relay_host_events(&ws, &mut ctrl);
    assert!(!ctrl.dirty());
    let final_text = env.read_text("Shared.md").unwrap();
    assert!(final_text.contains("Line 1 edited"));
    assert!(final_text.contains("Line 3 external"));
}

#[test]
fn write_if_unchanged_reports_external_change_and_async_write_completes() {
    let env = TestEnv::new();
    env.write_text("Cas.md", "v1\n");
    let ws = env.open_shared();

    // Direct CAS mismatch returns Changed and refreshes vault/index.
    env.clock.advance_ms(2000);
    env.write_text("Cas.md", "v2-disk\n");
    let res = ws
        .borrow_mut()
        .write_if_unchanged("Cas.md", "v3-editor\n", "v1\n");
    assert_eq!(res, WriteResult::Changed);
    assert_eq!(env.read_text("Cas.md").unwrap(), "v2-disk\n");

    // Async CAS write succeeds when expected matches and pre-parses into the index.
    let async_res = ws.borrow_mut().write_if_unchanged_async(
        "Cas.md",
        "# Updated\n- item #fresh\n",
        "v2-disk\n",
    );
    match async_res {
        AsyncWrite::Done(r) => assert_eq!(r, WriteResult::Written),
        AsyncWrite::Pending(ticket) => {
            ws.borrow_mut().wait_for_writes();
            assert_eq!(
                ws.borrow_mut().take_write_result(ticket),
                Some(WriteResult::Written)
            );
        }
    }
    assert_eq!(
        env.read_text("Cas.md").unwrap(),
        "# Updated\n- item #fresh\n"
    );
    assert!(
        ws.borrow()
            .tag_list()
            .iter()
            .any(|t| t.tag == "fresh" && t.count == 1)
    );
}

#[test]
fn rename_and_delete_during_save_and_dataview_re_runs() {
    let env = TestEnv::new();
    env.write_text("Source.md", "---\nstatus: open\n---\n- body\n");
    env.write_text(
        "Board.md",
        "```dataview\nLIST FROM \"\"\nWHERE status = \"done\"\n```\n",
    );
    let ws = env.open_shared();

    let dv_before = ws
        .borrow_mut()
        .run_dataview("LIST FROM \"\"\nWHERE status = \"done\"", "Board.md");
    assert_eq!(
        dv_before.get("total"),
        Some(&brulion_markdown::Value::Int(0))
    );

    // Save via async write, then immediately query dataview: waits for writes and sees new data!
    let _ = ws.borrow_mut().write_if_unchanged_async(
        "Source.md",
        "---\nstatus: done\n---\n- body\n",
        "---\nstatus: open\n---\n- body\n",
    );
    ws.borrow_mut().wait_for_writes();

    let dv_after = ws
        .borrow_mut()
        .run_dataview("LIST FROM \"\"\nWHERE status = \"done\"", "Board.md");
    assert_eq!(
        dv_after.get("total"),
        Some(&brulion_markdown::Value::Int(1))
    );

    // Rename & delete after async writes keep vault consistent.
    let renamed = ws.borrow_mut().rename_page("Source.md", "Target", false);
    assert_eq!(renamed, "Target.md");
    assert!(!ws.borrow_mut().exists("Source.md"));
    assert!(ws.borrow_mut().exists("Target.md"));

    let trashed = ws.borrow_mut().delete_page("Target.md");
    assert!(!trashed.is_empty());
    assert!(!ws.borrow_mut().exists("Target.md"));
}
