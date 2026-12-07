//! Integration tests for `conflictresolver` (ported from `tests/app/io/tst_appio_conflicts.cpp`).

use std::fs;
use std::path::PathBuf;

use brulion_app_io::conflictresolver::{
    ConflictEvent, ConflictKind, ConflictResolver, MergeViewHunk, merge_hunks_for_view,
    pick_merge_base,
};
use brulion_app_io::host::WorkspaceHost;
use brulion_app_io::testing::{FakeConflictSync, FakeWorkspace};
use brulion_drawing::drawingfile::{FileFormat, read_drawing_file, write_drawing_file};
use brulion_drawing::model::{Drawing, Element, PaperTheme, StrokePoint};
use brulion_drawing::svgwrite::{SvgOptions, to_svg};
use brulion_sync::merge::merge3;
use brulion_vault::history::HistoryEntry;

const COPY: &str = "Zakupy.sync-conflict-20261014-093000-ABCDEFG.md";
const SKETCH: &str = "assets/Szkic ćwiczeń.svg";
const SKETCH_COPY: &str = "assets/Szkic ćwiczeń.sync-conflict-20261014-093000-ABCDEFG.svg";

fn drawing_fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/data/drawing")
        .join(name);
    fs::read(&path).unwrap_or_else(|e| panic!("missing fixture {}: {e}", path.display()))
}

fn line(id: &str) -> Element {
    let last = id.chars().last().unwrap_or('a') as u32;
    let y = 40.0 + 50.0 * f64::from(last % 10);
    Element {
        id: id.to_owned(),
        points: vec![
            StrokePoint {
                x: 100.0,
                y,
                pressure: 0.5,
            },
            StrokePoint {
                x: 200.0,
                y: y + 8.0,
                pressure: 0.5,
            },
            StrokePoint {
                x: 300.0,
                y,
                pressure: 0.5,
            },
        ],
        ..Element::default()
    }
}

fn drawing_file(ids: &[&str]) -> Vec<u8> {
    let mut d = Drawing::default();
    for id in ids {
        d.strokes.push(line(id));
    }
    to_svg(&d, &SvgOptions::default())
}

fn ids_of(bytes: &[u8]) -> Vec<String> {
    match read_drawing_file(bytes) {
        Ok(file) => file.drawing.strokes.into_iter().map(|s| s.id).collect(),
        Err(_) => vec!["<no drawing>".to_owned()],
    }
}

fn joined_with_mine(hunks: &[MergeViewHunk]) -> String {
    let mut out = String::new();
    for h in hunks {
        match h {
            MergeViewHunk::Same { text, .. } => out.push_str(text),
            MergeViewHunk::Conflict { ours, .. } => out.push_str(ours),
        }
    }
    out
}

fn text_conflict(base: &str, ours: &str, theirs: &str) -> (FakeWorkspace, FakeConflictSync) {
    let mut ws = FakeWorkspace::new("Test");
    // 2026-10-14 09:10 UTC
    let base_ms = 1_791_969_000_000_i64;
    ws.add_history(
        "Zakupy.md",
        HistoryEntry {
            id: "base-1".to_owned(),
            time_ms: base_ms,
            size: base.len() as i64,
            reason: "user".to_owned(),
        },
        base,
    );
    ws.put_text("Zakupy.md", ours);
    ws.put_text(COPY, theirs);
    let mut sync = ws.conflict_sync();
    sync.add_conflict("Zakupy.md", COPY, ConflictKind::Text, "syncthing");
    (ws, sync)
}

#[test]
fn pick_base() {
    let ancestor = "- mleko\n- chleb\n- masło\n".to_owned();
    let ours = "- mleko\n- chleb\n- masło\n- jajka\n- ser żółty\n";
    let theirs = "- mleko\n- chleb razowy\n- masło\n";
    let too_new = "- mleko\n- chleb\n- masło\n- jajka\n".to_owned();
    let too_old = "- mleko\n".to_owned();
    let unrelated = "# Zupełnie inna notatka\n".to_owned();

    assert_eq!(
        pick_merge_base(&[too_new, ancestor.clone(), too_old], ours, theirs),
        Some(1)
    );
    assert_eq!(
        pick_merge_base(&[unrelated.clone(), ancestor.clone()], ours, theirs),
        Some(1)
    );
    assert_eq!(pick_merge_base(&[unrelated], ours, theirs), None);
    assert_eq!(pick_merge_base(&[], ours, theirs), None);
    assert_eq!(pick_merge_base(&["\n\n".to_owned()], ours, theirs), None);
    assert_eq!(
        pick_merge_base(&[ancestor.clone(), ancestor], ours, theirs),
        Some(0)
    );
}

#[test]
fn hunks_for_view_cases() {
    let cases = [
        ("a\nb\nc\n", "a\nb\nc\nd\n", "a\nB\nc\n", 0usize),
        (
            "a\nchleb\nc\n",
            "a\nchleb żytni\nc\n",
            "a\nchleb razowy\nc\n",
            1,
        ),
        ("a\r\nb\r\nc\r\n", "a\r\nż\r\nc\r\n", "a\r\nź\r\nc\r\n", 1),
        ("a\nb", "a\nb\nc", "x\nb", 0),
        ("a\nb", "a\nmoje", "a\nich\n", 1),
        ("a\nb\nc\n", "a\nc\n", "a\nb\nc\nd\n", 0),
    ];
    for (base, ours, theirs, expected_collisions) in cases {
        let r = merge3(base, ours, theirs);
        let hunks = merge_hunks_for_view(&r, ours, theirs);
        let mut collisions = 0usize;
        for h in &hunks {
            match h {
                MergeViewHunk::Conflict { .. } => collisions += 1,
                MergeViewHunk::Same { lines, .. } => assert!(*lines > 0),
            }
        }
        assert_eq!(collisions, expected_collisions);
        assert_eq!(r.clean, expected_collisions == 0);
        assert_eq!(joined_with_mine(&hunks), r.text);
    }
}

#[test]
fn clean_three_way_merge() {
    let (ws, mut sync) = text_conflict(
        "- mleko\n- chleb\n- masło\n",
        "- mleko\n- chleb\n- masło\n- jajka\n",
        "- mleko\n- chleb razowy\n- masło\n",
    );
    let mut r = ConflictResolver::new();
    r.set_copy(COPY, Some(&ws), Some(&sync));
    assert!(r.loaded());
    assert!(r.is_text());
    assert_eq!(r.conflict().unwrap().original, "Zakupy.md");
    assert_eq!(r.conflict().unwrap().source, "syncthing");
    assert!(r.original_exists());
    assert!(r.has_base());
    assert_eq!(r.base(), "- mleko\n- chleb\n- masło\n");
    assert_eq!(r.base_when(), "2026-10-14 09:10");
    assert!(r.clean());
    assert_eq!(r.collisions(), 0);
    assert_eq!(r.merged(), "- mleko\n- chleb razowy\n- masło\n- jajka\n");
    assert!(!r.identical());
    assert!(!r.ours_size_text().is_empty());

    let _ = r.take_events();
    let merged = r.merged().to_owned();
    assert!(r.apply_merged(&merged, &ws, &mut sync));
    let events = r.take_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ConflictEvent::Resolved(_)))
    );
    assert!(!r.loaded());
    assert_eq!(
        ws.read_text("Zakupy.md").as_deref(),
        Some("- mleko\n- chleb razowy\n- masło\n- jajka\n")
    );
    assert!(!ws.exists(COPY));
    assert!(sync.conflicts.is_empty());
    assert!(!sync.trashed.is_empty());
}

#[test]
fn collision_and_custom_resolution() {
    let (ws, mut sync) = text_conflict(
        "- mleko\n- chleb\n- masło\n",
        "- mleko\n- chleb żytni\n- masło\n",
        "- mleko\n- chleb razowy\n- masło\n- ser\n",
    );
    let mut r = ConflictResolver::new();
    r.set_copy(COPY, Some(&ws), Some(&sync));
    assert!(r.has_base());
    assert!(!r.clean());
    assert_eq!(r.collisions(), 1);
    assert!(r.hunks().iter().any(|h| matches!(
        h,
        MergeViewHunk::Conflict { ours, theirs }
            if ours == "- chleb żytni\n" && theirs == "- chleb razowy\n"
    )));
    assert!(r.apply_merged(
        "- mleko\n- chleb żytni\n- chleb razowy\n- masło\n- ser\n",
        &ws,
        &mut sync
    ));
    assert_eq!(
        ws.read_text("Zakupy.md").as_deref(),
        Some("- mleko\n- chleb żytni\n- chleb razowy\n- masło\n- ser\n")
    );
}

#[test]
fn no_history_keep_copy_and_identical_keep_mine() {
    let mut ws = FakeWorkspace::new("Test");
    ws.put_text("Zakupy.md", "- moja wersja\n");
    ws.put_text(COPY, "- ich wersja\n");
    let mut sync = ws.conflict_sync();
    sync.add_conflict("Zakupy.md", COPY, ConflictKind::Text, "syncthing");

    let mut r = ConflictResolver::new();
    r.set_copy(COPY, Some(&ws), Some(&sync));
    assert!(r.loaded());
    assert!(!r.has_base());
    assert!(r.hunks().is_empty());
    assert_eq!(r.ours(), "- moja wersja\n");
    assert_eq!(r.theirs(), "- ich wersja\n");
    assert!(r.keep_copy(&mut ws, &mut sync));
    assert_eq!(ws.read_text("Zakupy.md").as_deref(), Some("- ich wersja\n"));
    assert!(!ws.exists(COPY));
    let hist = ws.list_history("Zakupy.md");
    assert!(!hist.is_empty());
    assert_eq!(
        ws.read_history(&hist[0].id).as_deref(),
        Some("- moja wersja\n")
    );

    // Identical except line endings -> keep_mine
    let mut ws2 = FakeWorkspace::new("Test");
    ws2.put_text("Zakupy.md", "- to samo\r\n");
    ws2.put_text(COPY, "- to samo\n");
    let mut sync2 = ws2.conflict_sync();
    sync2.add_conflict("Zakupy.md", COPY, ConflictKind::Text, "syncthing");
    let mut r2 = ConflictResolver::new();
    r2.set_copy(COPY, Some(&ws2), Some(&sync2));
    assert!(r2.identical());
    assert!(r2.keep_mine(&ws2, &mut sync2));
    assert_eq!(ws2.read_text("Zakupy.md").as_deref(), Some("- to samo\r\n"));
    assert!(!ws2.exists(COPY));
}

#[test]
fn copy_is_older_and_binary_keep_copy() {
    let (ws, sync) = text_conflict("- mleko\n", "- mleko\n- chleb\n", "- mleko\n");
    let mut r = ConflictResolver::new();
    r.set_copy(COPY, Some(&ws), Some(&sync));
    assert!(r.copy_is_older());

    // Binary file conflict
    let photo = "assets/zdjęcie.png";
    let photo_copy = "assets/zdjęcie.sync-conflict-20261014-093000-ABCDEFG.png";
    let mut ws_bin = FakeWorkspace::new("Test");
    ws_bin.put_binary(photo, b"\x89PNG-moje");
    ws_bin.put_binary(photo_copy, b"\x89PNG-ich!");
    let mut sync_bin = ws_bin.conflict_sync();
    sync_bin.add_conflict(photo, photo_copy, ConflictKind::Image, "syncthing");
    let mut rb = ConflictResolver::new();
    rb.set_copy(photo_copy, Some(&ws_bin), Some(&sync_bin));
    assert!(rb.loaded());
    assert!(!rb.is_text());
    assert!(rb.is_image());
    assert!(!rb.identical());
    assert!(rb.ours().is_empty());
    assert!(rb.keep_copy(&mut ws_bin, &mut sync_bin));
    assert_eq!(
        ws_bin.read_binary(photo).as_deref(),
        Some(&b"\x89PNG-ich!"[..])
    );
    assert!(!ws_bin.exists(photo_copy));
}

#[test]
fn stale_text_decision_refused_and_reloaded() {
    let (mut ws, mut sync) = text_conflict(
        "- mleko\n- chleb\n- masło\n",
        "- mleko\n- chleb\n- masło\n- jajka\n",
        "- mleko\n- chleb razowy\n- masło\n",
    );
    let mut r = ConflictResolver::new();
    r.set_copy(COPY, Some(&ws), Some(&sync));
    assert!(r.clean());
    let merged = r.merged().to_owned();
    let _ = r.take_events();

    ws.put_text(
        "Zakupy.md",
        "- mleko\n- chleb\n- masło\n- jajka\n- nowa linia z drugiego okna\n",
    );
    assert!(!r.apply_merged(&merged, &ws, &mut sync));
    assert!(
        r.take_events()
            .iter()
            .any(|e| matches!(e, ConflictEvent::Failed(_)))
    );
    assert!(ws.exists(COPY));
    assert_eq!(
        r.ours(),
        "- mleko\n- chleb\n- masło\n- jajka\n- nowa linia z drugiego okna\n"
    );

    ws.put_text(COPY, "- mleko\n- chleb razowy\n- masło\n- miód\n");
    assert!(!r.keep_copy(&mut ws, &mut sync));
    assert!(
        r.take_events()
            .iter()
            .any(|e| matches!(e, ConflictEvent::Failed(_)))
    );
    assert_eq!(r.theirs(), "- mleko\n- chleb razowy\n- masło\n- miód\n");
    let final_text = if r.clean() {
        r.merged().to_owned()
    } else {
        r.ours().to_owned()
    };
    assert!(r.apply_merged(&final_text, &ws, &mut sync));
    assert!(!ws.exists(COPY));
}

#[test]
fn drawing_conflicts_merge_older_identical_frame_and_stale() {
    for (copy, source) in [
        (SKETCH_COPY, "syncthing"),
        (
            "assets/Szkic ćwiczeń.conflict-Telefon-Łucji-20261014-091500.svg",
            "brulion",
        ),
    ] {
        let original = drawing_file(&["a", "b", "c"]);
        let copied = drawing_file(&["a", "b", "d"]);
        let mut ws = FakeWorkspace::new("Test");
        ws.put_binary(SKETCH, &original);
        ws.put_binary(copy, &copied);
        let mut sync = ws.conflict_sync();
        sync.add_conflict(SKETCH, copy, ConflictKind::Drawing, source);

        let mut r = ConflictResolver::new();
        r.set_copy(copy, Some(&ws), Some(&sync));
        assert!(r.loaded());
        assert!(r.is_drawing());
        assert!(!r.is_text());
        assert!(r.hunks().is_empty());
        assert!(r.can_merge_drawings());
        assert!(!r.identical());
        assert!(!r.copy_is_older());
        assert_eq!(r.ours_bytes(), original.as_slice());
        assert_eq!(r.theirs_bytes(), copied.as_slice());
        let counts = r.drawing_counts().unwrap();
        assert_eq!(counts.ours, 3);
        assert_eq!(counts.theirs, 3);
        assert_eq!(counts.common, 2);
        assert_eq!(counts.only_ours, 1);
        assert_eq!(counts.only_theirs, 1);
        assert_eq!(counts.merged, 4);
        assert_eq!(ids_of(r.merged_bytes()), vec!["a", "b", "c", "d"]);

        let _ = r.take_events();
        assert!(r.merge_drawings(&ws, &mut sync));
        assert!(
            r.take_events()
                .iter()
                .any(|e| matches!(e, ConflictEvent::Resolved(_)))
        );
        assert_eq!(
            ids_of(&ws.read_binary(SKETCH).unwrap()),
            vec!["a", "b", "c", "d"]
        );
        assert!(!ws.exists(copy));
    }

    // Drawing copy is older
    {
        let mut ws = FakeWorkspace::new("Test");
        ws.put_binary(SKETCH, &drawing_file(&["a", "b", "c"]));
        ws.put_binary(SKETCH_COPY, &drawing_file(&["a", "b"]));
        let mut sync = ws.conflict_sync();
        sync.add_conflict(SKETCH, SKETCH_COPY, ConflictKind::Drawing, "syncthing");
        let mut r = ConflictResolver::new();
        r.set_copy(SKETCH_COPY, Some(&ws), Some(&sync));
        assert!(r.is_drawing());
        assert!(!r.identical());
        assert!(r.copy_is_older());
        assert!(r.can_merge_drawings());
        assert!(r.keep_mine(&ws, &mut sync));
        assert!(!ws.exists(SKETCH_COPY));
    }

    // Identical drawings with different XML comments
    {
        let original = drawing_file(&["a", "ż"]);
        let copied_str = String::from_utf8(original.clone())
            .unwrap()
            .replace("</svg>", "<!-- zapisane gdzie indziej --></svg>");
        let copied = copied_str.into_bytes();
        assert_ne!(original, copied);
        let mut ws = FakeWorkspace::new("Test");
        ws.put_binary(SKETCH, &original);
        ws.put_binary(SKETCH_COPY, &copied);
        let mut sync = ws.conflict_sync();
        sync.add_conflict(SKETCH, SKETCH_COPY, ConflictKind::Drawing, "syncthing");
        let mut r = ConflictResolver::new();
        r.set_copy(SKETCH_COPY, Some(&ws), Some(&sync));
        assert!(r.is_drawing());
        assert!(r.identical());
        assert!(!r.copy_is_older());
        assert!(r.keep_mine(&ws, &mut sync));
        assert_eq!(ws.read_binary(SKETCH).unwrap(), original);
    }

    // Drawing with frame fixture cannot be merged
    {
        let original = drawing_file(&["a"]);
        let framed = drawing_fixture("excalidraw_frame.svg");
        let mut ws = FakeWorkspace::new("Test");
        ws.put_binary(SKETCH, &original);
        ws.put_binary(SKETCH_COPY, &framed);
        let mut sync = ws.conflict_sync();
        sync.add_conflict(SKETCH, SKETCH_COPY, ConflictKind::Drawing, "syncthing");
        let mut r = ConflictResolver::new();
        r.set_copy(SKETCH_COPY, Some(&ws), Some(&sync));
        assert!(r.is_drawing());
        assert!(!r.can_merge_drawings());
        assert!(r.merged_bytes().is_empty());
        assert!(!r.merge_drawings(&ws, &mut sync));
        assert!(!r.apply_merged(&String::from_utf8_lossy(&framed), &ws, &mut sync));
        assert!(r.keep_copy(&mut ws, &mut sync));
        assert_eq!(ws.read_binary(SKETCH).unwrap(), framed);
    }

    // Stale drawing decision refused
    {
        let mut ws = FakeWorkspace::new("Test");
        ws.put_binary(SKETCH, &drawing_file(&["a", "b"]));
        ws.put_binary(SKETCH_COPY, &drawing_file(&["a", "c"]));
        let mut sync = ws.conflict_sync();
        sync.add_conflict(SKETCH, SKETCH_COPY, ConflictKind::Drawing, "syncthing");
        let mut r = ConflictResolver::new();
        r.set_copy(SKETCH_COPY, Some(&ws), Some(&sync));
        assert_eq!(r.drawing_counts().unwrap().merged, 3);
        ws.put_binary(SKETCH_COPY, &drawing_file(&["a", "c", "e"]));
        assert!(!r.merge_drawings(&ws, &mut sync));
        assert_eq!(r.drawing_counts().unwrap().merged, 4);
        ws.put_binary(SKETCH, &drawing_file(&["a", "b", "f"]));
        assert!(!r.keep_copy(&mut ws, &mut sync));
        assert!(r.merge_drawings(&ws, &mut sync));
        assert_eq!(
            ids_of(&ws.read_binary(SKETCH).unwrap()),
            vec!["a", "b", "f", "c", "e"]
        );
    }
}

#[test]
fn plugin_drawing_merge_and_notes_differ() {
    let original = "Excalidraw/Szkic.excalidraw.md";
    let copy = "Excalidraw/Szkic.excalidraw.sync-conflict-20261014-093000-ABCDEFG.md";
    let base = drawing_fixture("obsidian_freedraw.excalidraw.md");
    let file = read_drawing_file(&base).expect("read fixture");

    // Clean plugin drawing merge keeps frontmatter & card back
    {
        let mut mine = file.drawing.clone();
        mine.strokes.push(line("tutaj"));
        let mut theirs = file.drawing.clone();
        theirs.strokes.push(line("tam-ż"));
        let mut ws = FakeWorkspace::new("Test");
        ws.put_binary(
            original,
            &write_drawing_file(&file, &mine, 1_761_650_000_000, &SvgOptions::default()),
        );
        ws.put_binary(
            copy,
            &write_drawing_file(&file, &theirs, 1_761_650_000_000, &SvgOptions::default()),
        );
        let mut sync = ws.conflict_sync();
        sync.add_conflict(original, copy, ConflictKind::Drawing, "syncthing");
        let mut r = ConflictResolver::new();
        r.set_copy(copy, Some(&ws), Some(&sync));
        assert!(r.is_drawing());
        assert!(r.can_merge_drawings());
        assert!(r.merge_drawings(&ws, &mut sync));
        let merged = ws.read_binary(original).unwrap();
        let back = read_drawing_file(&merged).unwrap();
        assert_eq!(back.format, FileFormat::ExcalidrawMarkdown);
        assert!(!ws.exists(copy));
    }

    // Plugin drawing where only notes differ (all 4 combinations)
    for (drawn_here, other_paper) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut mine = file.drawing.clone();
        if drawn_here {
            mine.strokes.push(line("tutaj"));
        }
        let mut theirs = file.drawing.clone();
        theirs.theme = PaperTheme::Dark;
        let noted_raw = if other_paper {
            write_drawing_file(&file, &theirs, 1_761_650_000_000, &SvgOptions::default())
        } else {
            base.clone()
        };
        let noted = String::from_utf8(noted_raw)
            .unwrap()
            .replace(
                "Notatka z tyłu: Zażółć gęślą jaźń",
                "Notatka z tyłu: WAŻNE zmiany z laptopa, ąę",
            )
            .into_bytes();
        let mut ws = FakeWorkspace::new("Test");
        ws.put_binary(
            original,
            &write_drawing_file(&file, &mine, 1_761_650_000_000, &SvgOptions::default()),
        );
        ws.put_binary(copy, &noted);
        let mut sync = ws.conflict_sync();
        sync.add_conflict(original, copy, ConflictKind::Drawing, "syncthing");
        let mut r = ConflictResolver::new();
        r.set_copy(copy, Some(&ws), Some(&sync));
        assert!(r.is_drawing());
        assert!(!r.identical());
        assert!(!r.copy_is_older());
        assert!(r.notes_differ());
        assert!(r.notes_only());
        assert!(!r.can_merge_drawings());
        assert!(r.ours_notes().contains("Notatka z tyłu: Zażółć gęślą jaźń"));
        assert!(
            r.theirs_notes()
                .contains("Notatka z tyłu: WAŻNE zmiany z laptopa, ąę")
        );
        assert!(r.keep_mine(&ws, &mut sync));
        assert!(!ws.exists(copy));
    }

    // Both drew + notes differ -> merge keeps copy, emits Updated, then reloads as notes_only
    {
        let mut mine = file.drawing.clone();
        mine.strokes.push(line("tutaj"));
        let mut theirs = file.drawing.clone();
        theirs.strokes.push(line("tam-ż"));
        let ours_bytes =
            write_drawing_file(&file, &mine, 1_761_650_000_000, &SvgOptions::default());
        let copied_bytes = String::from_utf8(write_drawing_file(
            &file,
            &theirs,
            1_761_650_000_000,
            &SvgOptions::default(),
        ))
        .unwrap()
        .replace(
            "Notatka z tyłu: Zażółć gęślą jaźń",
            "Notatka z tyłu: WAŻNE zmiany z laptopa",
        )
        .into_bytes();
        let mut ws = FakeWorkspace::new("Test");
        ws.put_binary(original, &ours_bytes);
        ws.put_binary(copy, &copied_bytes);
        let mut sync = ws.conflict_sync();
        sync.add_conflict(original, copy, ConflictKind::Drawing, "syncthing");
        let mut r = ConflictResolver::new();
        r.set_copy(copy, Some(&ws), Some(&sync));
        assert!(r.notes_differ());
        assert!(!r.notes_only());
        assert!(r.can_merge_drawings());
        let _ = r.take_events();
        assert!(r.merge_drawings(&ws, &mut sync));
        let events = r.take_events();
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ConflictEvent::Updated(_)))
        );
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, ConflictEvent::Resolved(_)))
        );
        assert!(ws.exists(copy));
        assert!(r.loaded());
        assert!(r.notes_only());
        assert!(!r.can_merge_drawings());
        assert!(r.keep_mine(&ws, &mut sync));
        assert!(!ws.exists(copy));
    }
}

#[test]
fn canvas_conflict_merges_and_conflict_disappearing_clears() {
    let orig = "Tablica.canvas";
    let copy = "Tablica.sync-conflict-20261014-093000-ABCDEFG.canvas";
    let ours = r#"{"nodes":[{"id":"n1","type":"text","text":"Raz","x":0,"y":0,"width":200,"height":80}],"edges":[]}"#;
    let theirs = r#"{"nodes":[{"id":"n1","type":"text","text":"Raz","x":0,"y":0,"width":200,"height":80},{"id":"n2","type":"text","text":"Dwa","x":260,"y":0,"width":200,"height":80}],"edges":[]}"#;
    let mut ws = FakeWorkspace::new("Test");
    ws.put_text(orig, ours);
    ws.put_text(copy, theirs);
    let mut sync = ws.conflict_sync();
    sync.add_conflict(orig, copy, ConflictKind::Canvas, "syncthing");

    let mut r = ConflictResolver::new();
    r.set_copy(copy, Some(&ws), Some(&sync));
    assert!(r.is_canvas());
    assert!(r.can_merge_canvases());
    let counts = r.canvas_counts().unwrap();
    assert_eq!(counts.merged, 2);
    assert!(r.merge_canvases(&ws, &mut sync));
    assert!(!ws.exists(copy));
    let merged = ws.read_text(orig).unwrap();
    assert!(merged.contains("Raz") && merged.contains("Dwa"));

    // External disappearance clears active copy
    ws.put_text(COPY, "x");
    sync.add_conflict("Zakupy.md", COPY, ConflictKind::Text, "syncthing");
    r.set_copy(COPY, Some(&ws), Some(&sync));
    assert!(r.loaded());
    sync.conflicts.clear();
    r.on_conflicts_changed(Some(&ws), Some(&sync));
    assert!(!r.loaded());
    assert!(r.copy().is_empty());
}
