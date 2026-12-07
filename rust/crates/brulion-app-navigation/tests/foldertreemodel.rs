//! FolderTreeModel tests ported from `tests/app/shell/tst_workspace.cpp`
//! (`folderTree`, `folderTreePageIcons`, `folderTreeIgnoresEdits`, `folderTreeSortsByCompareNames`,
//! `folderTreeDiffs`, `folderTreeOrderAndJournals`, `moveKeepsLocalState`).

use brulion_app_navigation::{
    FakeFolderTreeHost, FolderTreeEvent, FolderTreeModel, FolderTreeRole, ROLE_NAMES,
};
use brulion_markdown::PageIcon;
use brulion_text::compare_names;

fn paths_of(model: &FolderTreeModel) -> Vec<String> {
    (0..model.count())
        .map(|i| model.path_at(i).unwrap().to_owned())
        .collect()
}

/// Applies `FolderTreeEvent`s to a shadow path list and verifies it matches the model.
fn replay_events(model: &mut FolderTreeModel, shadow: &mut Vec<String>, resets: &mut usize) {
    let events = model.take_events();
    for ev in events {
        match ev {
            FolderTreeEvent::Reset => {
                *resets += 1;
                *shadow = paths_of(model);
            }
            FolderTreeEvent::Inserted { first, last } => {
                let count = last - first + 1;
                shadow.splice(first..first, std::iter::repeat_n(String::new(), count));
            }
            FolderTreeEvent::Removed { first, last } => {
                shadow.drain(first..=last);
            }
            FolderTreeEvent::Changed { .. }
            | FolderTreeEvent::CountChanged
            | FolderTreeEvent::ShowAttachmentsChanged
            | FolderTreeEvent::StartRefreshTimer(_)
            | FolderTreeEvent::StopRefreshTimer => {}
        }
    }
    // Fill inserted placeholders with current model paths (matching QAbstractItemModel's post-insert
    // data lookup in tst_workspace.cpp).
    assert_eq!(shadow.len(), model.count());
    for (i, slot) in shadow.iter_mut().enumerate() {
        if slot.is_empty() {
            *slot = model.path_at(i).unwrap().to_owned();
        }
    }
    assert_eq!(*shadow, paths_of(model));
}

#[test]
fn folder_tree_page_icons() {
    assert_eq!(ROLE_NAMES[FolderTreeRole::PageIcon as usize], "pageIcon");
    let mut host = FakeFolderTreeHost::new();
    host.add_file("Łąka.md");
    host.add_file("Projekty/Dom.md");
    host.page_icons
        .insert("Łąka.md".to_owned(), PageIcon::emoji("🌼"));

    let mut model = FolderTreeModel::new();
    model.on_open_changed(&mut host);

    let laka = model.index_of("Łąka.md").unwrap();
    let row = model.row(laka, &host).unwrap();
    assert_eq!(row.page_icon, PageIcon::emoji("🌼"));

    let projekty = model.index_of("Projekty").unwrap();
    assert_eq!(
        model.row(projekty, &host).unwrap().page_icon,
        PageIcon::default()
    );

    model.take_events();
    host.page_icons
        .insert("Łąka.md".to_owned(), PageIcon::emoji("🌻"));
    model.on_properties_revision_changed();
    let events = model.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        FolderTreeEvent::Changed { roles, .. } if roles.contains(&FolderTreeRole::PageIcon)
    )));
    assert_eq!(
        model.row(laka, &host).unwrap().page_icon,
        PageIcon::emoji("🌻")
    );
}

#[test]
fn folder_tree_basic_expand_reveal_attachments_and_reopen() {
    let mut host = FakeFolderTreeHost::new();
    for f in [
        "b.md",
        "A.md",
        "Projekty/Dom.md",
        "Projekty/Archiwum/Stare.md",
        "assets/zdjęcie.png",
        "Notatka.sync-conflict-20261014-101010-ABCDEFG.md",
    ] {
        host.add_file(f);
    }

    let mut model = FolderTreeModel::new();
    model.on_open_changed(&mut host);

    // Folders first, then pages; conflict copies and attachment-only folders hidden.
    assert_eq!(paths_of(&model), vec!["Projekty", "A.md", "b.md"]);
    let projekty = model.index_of("Projekty").unwrap();
    assert_eq!(projekty, 0);
    let p_row = model.row(projekty, &host).unwrap();
    assert!(p_row.has_children);
    assert_eq!(p_row.file_icon, "folder");

    model.take_events();
    model.toggle(&mut host, projekty);
    let ev = model.take_events();
    assert_eq!(
        ev.iter()
            .filter(|e| matches!(e, FolderTreeEvent::Inserted { .. }))
            .count(),
        1
    );
    assert_eq!(
        paths_of(&model),
        vec![
            "Projekty",
            "Projekty/Archiwum",
            "Projekty/Dom.md",
            "A.md",
            "b.md"
        ]
    );
    assert_eq!(model.row(1, &host).unwrap().depth, 1);
    assert_eq!(model.row(2, &host).unwrap().title, "Dom");
    assert_eq!(model.row(0, &host).unwrap().file_icon, "folder-open");
    assert!(model.row(0, &host).unwrap().expanded);

    assert_eq!(
        model.reveal(&mut host, "Projekty/Archiwum/Stare.md"),
        Some(2)
    );
    model.take_events();
    model.toggle(&mut host, projekty);
    let ev = model.take_events();
    assert_eq!(
        ev.iter()
            .filter(|e| matches!(e, FolderTreeEvent::Removed { .. }))
            .count(),
        1
    );
    assert_eq!(model.count(), 3);

    // Nested expansion is remembered.
    model.toggle(&mut host, projekty);
    assert_eq!(model.count(), 6);
    let a_idx = model.index_of("A.md").unwrap();
    model.toggle(&mut host, a_idx); // not a folder: no-op
    assert_eq!(model.count(), 6);

    // Debounced refresh on new file & empty folder.
    host.add_file("Projekty/Nowy.md");
    model.on_file_list_changed();
    assert!(model.refresh_pending());
    model.fire_refresh_timer(&mut host);
    assert_eq!(model.count(), 7);

    host.add_folder("Pusty");
    model.on_file_list_changed();
    model.fire_refresh_timer(&mut host);
    assert!(model.index_of("Pusty").is_some());

    // Show attachments exposes attachment-only folder and image icon.
    model.set_show_attachments(&mut host, true);
    assert!(model.index_of("assets").is_some());
    model.set_expanded(&mut host, "assets", true);
    let img = model.index_of("assets/zdjęcie.png").unwrap();
    assert_eq!(model.row(img, &host).unwrap().file_icon, "image");

    // Expanded state survives close & reopen via host persistence.
    host.open = false;
    model.on_open_changed(&mut host);
    assert_eq!(model.count(), 0);
    host.open = true;
    model.on_open_changed(&mut host);
    assert!(model.is_expanded("Projekty"));
    assert!(model.index_of("Projekty/Archiwum/Stare.md").is_some());

    model.collapse_all(&mut host);
    assert_eq!(
        paths_of(&model),
        vec!["assets", "Projekty", "Pusty", "A.md", "b.md"]
    );
}

#[test]
fn folder_tree_ignores_body_edits_and_sorts_by_compare_names() {
    let names = [
        "Ćwiczenia 10",
        "ćwiczenia 2",
        "Cwiczenia",
        "żaba",
        "Zebra",
        "źdźbło",
        "Łąka",
        "lato 007",
        "Lato 7a",
        "Ąę",
    ];
    let mut host = FakeFolderTreeHost::new();
    for n in names {
        host.add_file(&format!("{n}.md"));
    }
    for f in ["Żółw", "zoo", "Apteka 3", "apteka 20"] {
        host.add_file(&format!("{f}/plik.md"));
    }
    let mut model = FolderTreeModel::new();
    model.on_open_changed(&mut host);
    model.take_events();

    // No file_list_changed -> zero events, no refresh pending.
    assert!(!model.refresh_pending());
    assert!(model.take_events().is_empty());

    let titles: Vec<String> = model.rows(&host).into_iter().map(|r| r.title).collect();
    let mut expected_folders = vec!["Żółw", "zoo", "Apteka 3", "apteka 20"];
    expected_folders.sort_by(|a, b| compare_names(a, b));
    let mut expected_pages: Vec<&str> = names.to_vec();
    expected_pages.sort_by(|a, b| compare_names(a, b));
    let expected: Vec<String> = expected_folders
        .into_iter()
        .chain(expected_pages)
        .map(str::to_owned)
        .collect();
    assert_eq!(titles, expected);
}

#[test]
fn folder_tree_diffs_incrementally_without_resets() {
    let mut host = FakeFolderTreeHost::new();
    for f in ["A/a1.md", "A/B/b1.md", "A/B/C/c1.md", "D/d1.md", "z.md"] {
        host.add_file(f);
    }
    let mut model = FolderTreeModel::new();
    model.on_open_changed(&mut host);
    model.take_events();

    let mut shadow = paths_of(&model);
    let mut resets = 0;

    model.set_expanded(&mut host, "A", true);
    replay_events(&mut model, &mut shadow, &mut resets);
    model.set_expanded(&mut host, "A/B", true);
    replay_events(&mut model, &mut shadow, &mut resets);
    model.set_expanded(&mut host, "A/B/C", true);
    replay_events(&mut model, &mut shadow, &mut resets);
    assert_eq!(
        paths_of(&model),
        vec![
            "A",
            "A/B",
            "A/B/C",
            "A/B/C/c1.md",
            "A/B/b1.md",
            "A/a1.md",
            "D",
            "z.md"
        ]
    );

    // Add pages in expanded, collapsed, and root.
    host.add_file("A/B/C/c0.md");
    host.add_file("D/d0.md");
    host.add_file("m.md");
    model.refresh(&mut host);
    replay_events(&mut model, &mut shadow, &mut resets);
    assert!(paths_of(&model).contains(&"A/B/C/c0.md".to_owned()));
    assert!(paths_of(&model).contains(&"m.md".to_owned()));
    assert!(!paths_of(&model).contains(&"D/d0.md".to_owned()));

    // Rename nested folder: stays open under new name.
    host.rename_path("A/B", "A/Bę");
    model.on_folder_renamed(&mut host, "A/B", "A/Bę");
    model.refresh(&mut host);
    replay_events(&mut model, &mut shadow, &mut resets);
    assert!(model.is_expanded("A/Bę/C"));
    assert!(paths_of(&model).contains(&"A/Bę/C/c1.md".to_owned()));

    // Move into collapsed folder D.
    host.rename_path("A/Bę", "D/Bę");
    model.on_folder_renamed(&mut host, "A/Bę", "D/Bę");
    model.refresh(&mut host);
    replay_events(&mut model, &mut shadow, &mut resets);
    assert!(!paths_of(&model).contains(&"A/Bę".to_owned()));
    model.set_expanded(&mut host, "D", true);
    replay_events(&mut model, &mut shadow, &mut resets);
    assert!(paths_of(&model).contains(&"D/Bę/C/c1.md".to_owned()));

    // Delete moved folder: pruned from expanded.
    host.remove_path("D/Bę");
    model.refresh(&mut host);
    replay_events(&mut model, &mut shadow, &mut resets);
    assert!(!model.is_expanded("D/Bę"));
    assert!(!model.is_expanded("D/Bę/C"));

    // Rename page into another sort position & create folder at top.
    host.rename_path("z.md", "Ą.md");
    host.add_folder("0 Pierwszy");
    model.refresh(&mut host);
    replay_events(&mut model, &mut shadow, &mut resets);
    assert_eq!(paths_of(&model)[0], "0 Pierwszy");
    assert_eq!(resets, 0);

    // Remove everything -> reset; add one -> reset back.
    for root in ["0 Pierwszy", "A", "D", "Ą.md", "m.md"] {
        host.remove_path(root);
    }
    model.refresh(&mut host);
    replay_events(&mut model, &mut shadow, &mut resets);
    assert_eq!(model.count(), 0);
    assert_eq!(resets, 1);

    host.add_file("nowa.md");
    model.refresh(&mut host);
    replay_events(&mut model, &mut shadow, &mut resets);
    assert_eq!(paths_of(&model), vec!["nowa.md"]);
    assert_eq!(resets, 2);
}

#[test]
fn folder_tree_order_and_journals_and_encrypted_notes() {
    let mut host = FakeFolderTreeHost::new();
    for f in [
        "Żagle.md",
        "Zakupy.md",
        "Łódź.md",
        "Ćwiczenia.md",
        "Rozdział 10.md",
        "Rozdział 2.md",
        "Archiwum/a.md",
        "Notatki/n.md",
        "journals/2026-10-12.md",
        "journals/2026-10-14.md",
        "journals/2025-01-01.md",
        "journals/Notatka.md",
        "Sejf.mdenc",
    ] {
        host.add_file(f);
    }
    let mut model = FolderTreeModel::new();
    model.on_open_changed(&mut host);

    assert_eq!(
        paths_of(&model),
        vec![
            "journals",
            "Archiwum",
            "Notatki",
            "Ćwiczenia.md",
            "Łódź.md",
            "Rozdział 2.md",
            "Rozdział 10.md",
            "Sejf.mdenc",
            "Zakupy.md",
            "Żagle.md",
        ]
    );
    let j_row = model.row(0, &host).unwrap();
    assert_eq!(j_row.special, "journals");
    assert_eq!(j_row.file_icon, "calendar-days");
    assert!(!model.is_expanded("journals"));

    // Encrypted page shows stem title and lock icon.
    let sejf_idx = model.index_of("Sejf.mdenc").unwrap();
    let sejf = model.row(sejf_idx, &host).unwrap();
    assert_eq!(sejf.title, "Sejf");
    assert_eq!(sejf.file_icon, "lock");

    // Expand journals: daily notes newest first, then non-journal page.
    model.toggle(&mut host, 0);
    assert_eq!(
        &paths_of(&model)[1..5],
        &[
            "journals/2026-10-14.md",
            "journals/2026-10-12.md",
            "journals/2025-01-01.md",
            "journals/Notatka.md",
        ]
    );
    let newest = model.row(1, &host).unwrap();
    assert_eq!(newest.journal_date, "2026-10-14");
    assert_eq!(newest.file_icon, "calendar");
    assert_eq!(model.row(4, &host).unwrap().journal_date, "");

    // Changing journalsFolder moves the pin.
    host.config.journals_folder = "Notatki".to_owned();
    model.refresh(&mut host);
    assert_eq!(paths_of(&model)[0], "Notatki");
    assert_eq!(model.row(0, &host).unwrap().special, "journals");
}

#[test]
fn move_keeps_expanded_state() {
    let mut host = FakeFolderTreeHost::new();
    host.add_file("Projekty/Dom/Kuchnia.md");
    host.add_file("Projekty/Plan.md");

    let mut model = FolderTreeModel::new();
    model.on_open_changed(&mut host);
    model.set_expanded(&mut host, "Projekty", true);
    model.set_expanded(&mut host, "Projekty/Dom", true);

    host.rename_path("Projekty", "Archiwum/Projekty");
    model.on_folder_renamed(&mut host, "Projekty", "Archiwum/Projekty");
    assert!(model.is_expanded("Archiwum/Projekty"));
    assert!(model.is_expanded("Archiwum/Projekty/Dom"));
    assert!(!model.is_expanded("Projekty"));

    // Drop target metadata check.
    model.refresh(&mut host);
    let info = model.get(0).unwrap();
    assert_eq!(info.path, "Archiwum");
    assert!(info.is_dir);
    assert_eq!(info.depth, 0);
    assert!(model.get(999).is_none());
}
