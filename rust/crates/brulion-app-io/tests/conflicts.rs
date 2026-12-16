//! Integration tests for `conflictresolver` (ported from `tests/app/io/tst_appio_conflicts.cpp`),
//! and, in [`syncthing_live`], the resolver over a real vault and the conflict copies of two real
//! Syncthing daemons (`scripts/syncthing-conflict-test.sh`).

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

// ---- Live Syncthing conflicts (scripts/syncthing-conflict-test.sh) ------------------------------

/// `ConflictResolver` over a real notebook: a [`brulion_vault::Vault`] on the real file system
/// with its `History` in a device state folder, against the `*.sync-conflict-*` copies two real
/// Syncthing daemons made. Driven by `scripts/syncthing-conflict-test.sh`; `#[ignore]` so a plain
/// `cargo test` only compiles it.
mod syncthing_live {
    use std::cell::RefCell;
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::sync::Arc;

    use brulion_app_io::conflictresolver::{
        ConflictDetails, ConflictEvent, ConflictKind, ConflictResolver, ConflictSummary,
        ConflictSyncHost,
    };
    use brulion_app_io::host::WorkspaceHost;
    use brulion_canvas::{is_canvas_path, read_canvas};
    use brulion_drawing::drawingfile::{FileFormat, looks_like_drawing_file, read_drawing_file};
    use brulion_index::VaultIndex;
    use brulion_sync::conflicts::{ConflictSource, find_conflicts};
    use brulion_sync::syncengine::is_sync_text_path;
    use brulion_util::paths;
    use brulion_vault::config::VaultConfig;
    use brulion_vault::fs::local_time;
    use brulion_vault::history::HistoryEntry;
    use brulion_vault::types::ChangeSource;
    use brulion_vault::{StdFs, SystemClock, TRASH_FOLDER, Vault, VaultClock};
    use jiff::civil::DateTime;

    const SVG: &str = "assets/Szkic ćwiczebny.svg";
    const EXCALIDRAW: &str = "Excalidraw/Szkic ogrodu łąka.excalidraw.md";
    const NOTE: &str = "Notatki/Zażółć gęślą jaźń.md";
    const CANVAS: &str = "Tablice/Plan ogródka żółć.canvas";

    fn env_path(name: &str) -> PathBuf {
        let value = std::env::var(name).unwrap_or_else(|_| {
            panic!("{name} must be set (run scripts/syncthing-conflict-test.sh)")
        });
        PathBuf::from(value)
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("brulion-{prefix}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create the test's folder");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The files below `root` by their "/"-separated relative path; Syncthing's own `.st*` entries
    /// are left out.
    fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
        fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
            for entry in fs::read_dir(dir).expect("read a folder") {
                let entry = entry.expect("folder entry");
                let path = entry.path();
                if dir == root && entry.file_name().to_string_lossy().starts_with(".st") {
                    continue;
                }
                let kind = entry.file_type().expect("file type");
                if kind.is_dir() {
                    walk(root, &path, out);
                } else if kind.is_file() {
                    let rel = path.strip_prefix(root).expect("a path below the root");
                    out.insert(
                        rel.to_string_lossy().replace('\\', "/"),
                        fs::read(&path).expect("read a file"),
                    );
                }
            }
        }
        let mut out = BTreeMap::new();
        if root.is_dir() {
            walk(root, root, &mut out);
        }
        out
    }

    fn copy_tree(from: &Path, to: &Path) {
        fs::create_dir_all(to).expect("create the copy's folder");
        for (rel, bytes) in tree(from) {
            let target = to.join(&rel);
            fs::create_dir_all(target.parent().expect("a parent folder")).expect("create folders");
            fs::write(&target, bytes).expect("write the copy");
        }
    }

    /// The notebook as the app opens it: the real file system, the system clock, History and the
    /// trash's records in `state`.
    fn open_vault(root: &Path, state: &Path) -> Rc<RefCell<Vault>> {
        let mut vault = Vault::new(
            &root.to_string_lossy(),
            &state.to_string_lossy(),
            Arc::new(StdFs::new()),
            Arc::new(SystemClock),
        );
        vault.open().expect("open the notebook");
        assert!(vault.history().is_some(), "the notebook has no History");
        Rc::new(RefCell::new(vault))
    }

    /// Runs `write` with History's throttle off, as `brulion-app-sync`'s history-keeping writes
    /// do: the replaced version is recorded however recent the last snapshot is.
    fn unthrottled<T>(vault: &mut Vault, write: impl FnOnce(&mut Vault) -> T) -> T {
        let history = vault.history().cloned();
        let policy = history.as_ref().map(|h| {
            let policy = h.policy();
            let mut immediate = policy;
            immediate.throttle_seconds = 0;
            h.set_policy(immediate);
            policy
        });
        let result = write(vault);
        if let (Some(h), Some(policy)) = (history, policy) {
            h.set_policy(policy);
        }
        result
    }

    /// `WorkspaceHost` over the real vault (what `ConflictResolver` reads: files, History, clock).
    struct LiveWorkspace(Rc<RefCell<Vault>>);

    impl LiveWorkspace {
        fn result(&self, ok: bool) -> Result<(), String> {
            if ok {
                Ok(())
            } else {
                Err(self.0.borrow().error_string().to_owned())
            }
        }
    }

    impl WorkspaceHost for LiveWorkspace {
        fn is_open(&self) -> bool {
            self.0.borrow().is_open()
        }
        fn vault_name(&self) -> String {
            paths::basename(self.0.borrow().root_path()).to_owned()
        }
        fn vault_root(&self) -> String {
            self.0.borrow().root_path().to_owned()
        }
        fn state_dir(&self) -> String {
            self.0.borrow().device_state_path().to_owned()
        }
        fn app_data_dir(&self) -> String {
            String::new()
        }
        fn config(&self) -> VaultConfig {
            self.0.borrow().config().clone()
        }
        fn files(&self) -> Vec<String> {
            let files = self.0.borrow().files();
            files.into_iter().map(|f| f.path).collect()
        }
        fn folders(&self) -> Vec<String> {
            let folders = self.0.borrow().folders();
            folders.into_iter().map(|f| f.path).collect()
        }
        fn exists(&self, path: &str) -> bool {
            self.0.borrow_mut().exists(path)
        }
        fn file_size(&self, path: &str) -> Option<i64> {
            self.0.borrow_mut().stat(path).map(|s| s.size)
        }
        fn read_text(&self, path: &str) -> Option<String> {
            self.0.borrow_mut().read_text(path)
        }
        fn read_binary(&self, path: &str) -> Option<Vec<u8>> {
            self.0.borrow_mut().read_binary(path)
        }
        fn write_text(
            &mut self,
            path: &str,
            text: &str,
            source: ChangeSource,
        ) -> Result<(), String> {
            let ok = self.0.borrow_mut().write_text(path, text, source);
            self.result(ok)
        }
        fn write_binary(
            &mut self,
            path: &str,
            data: &[u8],
            source: ChangeSource,
        ) -> Result<(), String> {
            let ok = self.0.borrow_mut().write_binary(path, data, source);
            self.result(ok)
        }
        fn remove(&mut self, path: &str, source: ChangeSource) -> Result<(), String> {
            let ok = self.0.borrow_mut().remove(path, source);
            self.result(ok)
        }
        fn rename(&mut self, from: &str, to: &str, source: ChangeSource) -> Result<(), String> {
            let ok = self.0.borrow_mut().rename(from, to, source);
            self.result(ok)
        }
        fn list_history(&self, path: &str) -> Vec<HistoryEntry> {
            let vault = self.0.borrow();
            vault.history().map(|h| h.list(path)).unwrap_or_default()
        }
        fn read_history(&self, id: &str) -> Option<String> {
            let vault = self.0.borrow();
            vault.history().and_then(|h| h.read(id))
        }
        fn local_time_from_ms(&self, ms: i64) -> DateTime {
            local_time(ms, &SystemClock.time_zone()).expect("a time within jiff's range")
        }
        fn index(&self) -> Option<&VaultIndex> {
            None
        }
        fn now_local(&self) -> DateTime {
            self.local_time_from_ms(self.now_utc_ms())
        }
        fn now_utc_ms(&self) -> i64 {
            SystemClock.now_ms()
        }
    }

    /// `ConflictSyncHost` over the real vault, as `brulion-app-sync`'s `WorkspaceSync` serves it:
    /// the copies `find_conflicts` names among the vault's files, the merged version written with
    /// the replaced one kept in History, the copy moved to the vault's trash.
    struct LiveConflictSync(Rc<RefCell<Vault>>);

    impl LiveConflictSync {
        fn listed(&self, original: &str, copy: &str) -> bool {
            let (original, copy) = (paths::normalize(original), paths::normalize(copy));
            self.conflicts()
                .iter()
                .any(|c| c.copy == copy && c.original == original)
        }

        fn is_drawing(&self, path: &str) -> bool {
            let bytes = self.0.borrow_mut().read_binary(path);
            bytes.is_some_and(|b| looks_like_drawing_file(path, &b))
        }
    }

    impl ConflictSyncHost for LiveConflictSync {
        fn conflicts(&self) -> Vec<ConflictSummary> {
            let files = self.0.borrow().files();
            find_conflicts(&files)
                .into_iter()
                .map(|c| ConflictSummary {
                    title: paths::page_title(&c.original).to_owned(),
                    original: c.original,
                    copy: c.copy,
                    time: c.time,
                    device: c.device,
                    source: match c.source {
                        ConflictSource::Syncthing => "syncthing".to_owned(),
                        ConflictSource::Brulion => "brulion".to_owned(),
                    },
                })
                .collect()
        }

        fn conflict_details(&self, copy_path: &str) -> Option<ConflictDetails> {
            let copy = paths::normalize(copy_path);
            let summary = self.conflicts().into_iter().find(|c| c.copy == copy)?;
            let kind = if self.is_drawing(&summary.copy) || self.is_drawing(&summary.original) {
                ConflictKind::Drawing
            } else if is_canvas_path(&summary.original) {
                ConflictKind::Canvas
            } else if is_sync_text_path(&summary.copy) {
                ConflictKind::Text
            } else {
                ConflictKind::Binary
            };
            let mut vault = self.0.borrow_mut();
            let textual = matches!(kind, ConflictKind::Text | ConflictKind::Canvas);
            let ours = vault.read_text(&summary.original).filter(|_| textual);
            let theirs = vault.read_text(&summary.copy).filter(|_| textual);
            Some(ConflictDetails {
                original_exists: Some(vault.exists(&summary.original)),
                original: summary.original,
                copy: summary.copy,
                title: summary.title,
                time: summary.time,
                device: summary.device,
                source: summary.source,
                kind,
                ours: ours.unwrap_or_default(),
                theirs: theirs.unwrap_or_default(),
            })
        }

        fn discard_conflict_copy(&mut self, copy_path: &str) -> bool {
            let copy = paths::normalize(copy_path);
            if !self.conflicts().iter().any(|c| c.copy == copy) {
                return false;
            }
            self.0.borrow_mut().remove(&copy, ChangeSource::User)
        }

        fn resolve_conflict(&mut self, original: &str, copy: &str, text: &str) -> bool {
            if !self.listed(original, copy) {
                return false;
            }
            let written = {
                let mut vault = self.0.borrow_mut();
                vault.read_text(original).as_deref() == Some(text)
                    || unthrottled(&mut vault, |v| {
                        v.write_text(original, text, ChangeSource::User)
                    })
            };
            written && self.discard_conflict_copy(copy)
        }

        fn resolve_conflict_bytes(
            &mut self,
            original: &str,
            copy: &str,
            bytes: &[u8],
            trash_copy: bool,
        ) -> bool {
            if !self.listed(original, copy) {
                return false;
            }
            let written = {
                let mut vault = self.0.borrow_mut();
                vault.read_binary(original).as_deref() == Some(bytes)
                    || unthrottled(&mut vault, |v| {
                        v.write_binary(original, bytes, ChangeSource::User)
                    })
            };
            written && (!trash_copy || self.discard_conflict_copy(copy))
        }
    }

    fn stroke_ids(bytes: &[u8]) -> BTreeSet<String> {
        let file = read_drawing_file(bytes).expect("a drawing file");
        file.drawing.strokes.into_iter().map(|s| s.id).collect()
    }

    /// The newest version History holds of `path`, as bytes.
    fn newest_snapshot(vault: &Rc<RefCell<Vault>>, path: &str) -> Option<(HistoryEntry, Vec<u8>)> {
        let vault = vault.borrow();
        let history = vault.history()?;
        let entry = history.list(path).into_iter().next()?;
        let bytes = history.read_bytes(&entry.id)?;
        Some((entry, bytes))
    }

    /// One device's offline edits, made as the app makes them: each staged file is written through
    /// the vault, which records the version it replaces — the one both devices had — in the
    /// device's on-disk History.
    #[test]
    #[ignore = "requires live Syncthing; run scripts/syncthing-conflict-test.sh"]
    fn offline_edits_record_history() {
        let vault_dir = env_path("BRULION_SYNCTHING_VAULT_DIR");
        let state_dir = env_path("BRULION_SYNCTHING_STATE_DIR");
        let edits = tree(&env_path("BRULION_SYNCTHING_EDITS_DIR"));
        assert_eq!(
            edits.keys().map(String::as_str).collect::<Vec<_>>(),
            [EXCALIDRAW, NOTE, CANVAS, SVG],
            "the staged edits are not the four files of the test"
        );

        let before = tree(&vault_dir);
        let vault = open_vault(&vault_dir, &state_dir);
        for (path, edited) in &edits {
            let baseline = before
                .get(path)
                .unwrap_or_else(|| panic!("{path} is not in the synced notebook"));
            assert_ne!(baseline, edited, "{path}: the staged edit changes nothing");
            let text = std::str::from_utf8(edited).expect("the staged edit is UTF-8");
            assert!(
                vault
                    .borrow_mut()
                    .write_text(path, text, ChangeSource::User),
                "{path}: {}",
                vault.borrow().error_string()
            );
            let (entry, recorded) = newest_snapshot(&vault, path)
                .unwrap_or_else(|| panic!("{path}: the edit left no version in History"));
            assert_eq!(entry.reason, "user", "{path}");
            assert_eq!(
                &recorded, baseline,
                "{path}: History does not hold the version the edit replaced"
            );
        }
        drop(vault);

        // The edit changed these four files and nothing else in the folder Syncthing shares; the
        // versions went to the state folder beside it.
        let mut expected = before;
        expected.extend(edits);
        assert_eq!(tree(&vault_dir), expected);
        assert!(
            tree(&state_dir)
                .keys()
                .any(|p| p.starts_with("history/objects/")),
            "no History on disk in {}",
            state_dir.display()
        );
    }

    struct Resolved {
        original_before: Vec<u8>,
        copy_bytes: Vec<u8>,
    }

    /// What every resolved conflict leaves: the copy out of the vault's files and the conflict
    /// list and in `.trash/` with its bytes, the version the merge replaced in History.
    fn assert_resolved(
        vault: &Rc<RefCell<Vault>>,
        sync: &LiveConflictSync,
        root: &Path,
        original: &str,
        copy: &str,
        was: &Resolved,
    ) {
        assert!(
            sync.conflicts().iter().all(|c| c.copy != copy),
            "{copy} is still listed as a conflict"
        );
        assert!(!root.join(copy).exists(), "{copy} is still in the notebook");
        let trashed: Vec<String> = {
            let vault = vault.borrow();
            let trash = vault.trash();
            trash
                .into_iter()
                .filter(|f| vault.trash_info(&f.path).original == copy)
                .map(|f| f.path)
                .collect()
        };
        assert_eq!(trashed.len(), 1, "{copy} is not in the trash: {trashed:?}");
        assert!(trashed[0].starts_with(&format!("{TRASH_FOLDER}/")));
        assert_eq!(
            fs::read(root.join(&trashed[0])).expect("read the trashed copy"),
            was.copy_bytes,
            "{copy}: the trash holds other bytes"
        );
        let (_, previous) = newest_snapshot(vault, original)
            .unwrap_or_else(|| panic!("{original}: nothing in History after the merge"));
        assert_eq!(
            previous, was.original_before,
            "{original}: History does not hold the version the merge replaced"
        );
    }

    #[test]
    #[ignore = "requires live Syncthing; run scripts/syncthing-conflict-test.sh"]
    fn conflict_resolver_merges_with_history_base() {
        let conflict_dir = env_path("BRULION_SYNCTHING_CONFLICT_DIR");
        let state_dir = env_path("BRULION_SYNCTHING_STATE_DIR");
        let note_base = fs::read_to_string(env_path("BRULION_SYNCTHING_NOTE_BASE_FILE"))
            .expect("read the note both devices started from");
        let canvas_base = fs::read_to_string(env_path("BRULION_SYNCTHING_CANVAS_BASE_FILE"))
            .expect("read the canvas both devices started from");

        // A copy of the device's notebook and of its state: the running daemons see nothing.
        let tmp = TempDir::new("syncthing-resolver");
        let root = tmp.0.join("vault");
        let state = tmp.0.join("state");
        copy_tree(&conflict_dir, &root);
        copy_tree(&state_dir, &state);

        let vault = open_vault(&root, &state);
        let ws = LiveWorkspace(Rc::clone(&vault));
        let mut sync = LiveConflictSync(Rc::clone(&vault));

        // What the device's offline edits left in its History: the version both devices had.
        for (path, base) in [(NOTE, &note_base), (CANVAS, &canvas_base)] {
            let seeded = newest_snapshot(&vault, path)
                .map(|(_, bytes)| String::from_utf8_lossy(&bytes).into_owned());
            assert_eq!(
                seeded.as_ref(),
                Some(base),
                "{path}: the device's History does not hold the version both devices started from"
            );
        }
        // Other versions History may hold beside it, newer ones: none of them is the base.
        {
            let vault = vault.borrow();
            let history = vault.history().expect("History");
            for (path, decoys) in [
                (
                    NOTE,
                    [
                        "# Zażółć gęślą jaźń — ąćęłńóśźż\n\n- [ ] Kupić ser\n",
                        "# Lista lektur\n\n- Pan Tadeusz\n- Lalka\n",
                    ],
                ),
                (CANVAS, ["{}", "to nie jest płótno: ąćęłńóśźż\n"]),
            ] {
                for decoy in decoys {
                    assert!(history.snapshot(path, decoy, "sync"), "{path}");
                }
                assert_eq!(history.list(path).len(), 3, "{path}");
            }
        }

        let listed = sync.conflicts();
        assert_eq!(
            listed
                .iter()
                .map(|c| c.original.as_str())
                .collect::<Vec<_>>(),
            [EXCALIDRAW, NOTE, CANVAS, SVG],
            "expected one real Syncthing conflict copy per file: {listed:?}"
        );

        let mut r = ConflictResolver::new();
        for conflict in &listed {
            let (original, copy) = (conflict.original.as_str(), conflict.copy.as_str());
            assert_eq!(conflict.source, "syncthing");
            assert!(copy.contains(".sync-conflict-"), "{copy}");
            assert!(!conflict.time.is_empty() && !conflict.device.is_empty());
            let was = Resolved {
                original_before: fs::read(root.join(original)).expect("read the original"),
                copy_bytes: fs::read(root.join(copy)).expect("read the copy"),
            };

            r.set_copy(copy, Some(&ws), Some(&sync));
            assert!(r.loaded(), "{copy} was not loaded");
            assert!(r.original_exists() && !r.identical(), "{original}");
            let _ = r.take_events();

            match original {
                SVG | EXCALIDRAW => {
                    assert_eq!(r.kind(), ConflictKind::Drawing, "{original}");
                    assert!(!r.copy_is_older() && !r.notes_differ(), "{original}");
                    assert!(r.can_merge_drawings(), "{original}");
                    let counts = r.drawing_counts().expect("the drawings' counts");
                    assert!(
                        counts.only_ours > 0 && counts.only_theirs > 0,
                        "{original}: both devices drew: {counts:?}"
                    );
                    let expected: BTreeSet<String> = stroke_ids(&was.original_before)
                        .into_iter()
                        .chain(stroke_ids(&was.copy_bytes))
                        .collect();
                    assert_eq!(counts.merged, expected.len(), "{original}");

                    assert!(r.merge_drawings(&ws, &mut sync), "{:?}", r.take_events());
                    let merged = fs::read(root.join(original)).expect("read the merged drawing");
                    assert_eq!(stroke_ids(&merged), expected, "{original}");
                    let file = read_drawing_file(&merged).expect("the merged drawing");
                    if original == EXCALIDRAW {
                        assert_eq!(file.format, FileFormat::ExcalidrawMarkdown);
                        assert!(expected.contains("kreska-z-laptopa-ąćęł"), "{expected:?}");
                        assert!(expected.contains("kreska-z-telefonu-ńóśźż"), "{expected:?}");
                        let text = String::from_utf8(merged).expect("UTF-8");
                        assert!(text.contains("Notatka z tyłu: Zażółć gęślą jaźń"));
                    } else {
                        assert_eq!(file.format, FileFormat::Svg);
                    }
                }
                NOTE => {
                    assert_eq!(r.kind(), ConflictKind::Text);
                    assert!(r.has_base(), "no base picked from History for {NOTE}");
                    assert_eq!(r.base(), note_base, "the base is not the common version");
                    assert_eq!(
                        r.base_when().len(),
                        "2026-12-14 09:30".len(),
                        "{}",
                        r.base_when()
                    );
                    assert!(!r.copy_is_older());
                    assert!(r.clean(), "the devices edited other lines: {:?}", r.hunks());
                    assert_eq!(r.collisions(), 0);
                    let merged = r.merged().to_owned();
                    for line in [
                        "# Zażółć gęślą jaźń — ąćęłńóśźż",
                        "- [ ] Kupić żółty ser, ćwikłę i ogórki",
                        "- [ ] Sprawdzić łącze światłowodowe",
                        "- [ ] Odebrać książkę od Łucji w środę",
                        "- [ ] Dodać notatkę z laptopa: ąćęłńóśźż",
                        "- [ ] Dopisać z telefonu: ĄĆĘŁŃÓŚŹŻ",
                    ] {
                        assert_eq!(
                            merged.lines().filter(|l| *l == line).count(),
                            1,
                            "{line:?} in {merged:?}"
                        );
                    }
                    assert_eq!(merged.lines().count(), 7, "{merged:?}");

                    assert!(
                        r.apply_merged(&merged, &ws, &mut sync),
                        "{:?}",
                        r.take_events()
                    );
                    assert_eq!(fs::read_to_string(root.join(NOTE)).unwrap(), merged);
                }
                CANVAS => {
                    assert_eq!(r.kind(), ConflictKind::Canvas);
                    assert!(r.has_base(), "no base picked from History for {CANVAS}");
                    assert_eq!(r.base(), canvas_base, "the base is not the common version");
                    assert!(!r.copy_is_older());
                    assert!(r.can_merge_canvases());
                    let counts = r.canvas_counts().expect("the canvases' counts");
                    assert!(
                        counts.only_ours > 0 && counts.only_theirs > 0 && counts.changed > 0,
                        "both devices added and changed cards: {counts:?}"
                    );
                    // Six cards and four connections: with the base, the card one device deleted
                    // stays deleted (a union of the two versions would bring it back).
                    assert_eq!(counts.merged, 10, "{counts:?}");

                    assert!(r.merge_canvases(&ws, &mut sync), "{:?}", r.take_events());
                    let text = fs::read_to_string(root.join(CANVAS)).unwrap();
                    let merged = read_canvas(&text).expect("the merged canvas");
                    let node = |id: &str| {
                        merged
                            .node(id)
                            .unwrap_or_else(|| panic!("no card {id} in {text}"))
                    };
                    // One card changed on both devices, field by field: the laptop's text, the
                    // phone's place.
                    let bed = node("grzadka");
                    assert_eq!(bed.text, "Grządka warzywna: ąćęłńóśźż + pomidory (laptop)");
                    assert_eq!((bed.x, bed.y), (-40.0, -120.0));
                    assert_eq!(node("sciezka").text, "Ścieżka żwirowa (poszerzyć w środę)");
                    assert_eq!(
                        node("szklarnia-laptop-ąćęł").text,
                        "Szklarnia z laptopa: ąćęłńóśźż"
                    );
                    assert_eq!(
                        node("oczko-telefon-ńóśźż").text,
                        "Oczko wodne z telefonu: ĄĆĘŁŃÓŚŹŻ"
                    );
                    assert!(merged.node("kompost").is_none(), "{text}");
                    let cards: BTreeSet<&str> =
                        merged.nodes.iter().map(|n| n.id.as_str()).collect();
                    assert_eq!(
                        cards,
                        BTreeSet::from([
                            "altana",
                            "grzadka",
                            "oczko-telefon-ńóśźż",
                            "sciezka",
                            "studnia",
                            "szklarnia-laptop-ąćęł",
                        ])
                    );
                    let edges: BTreeSet<&str> =
                        merged.edges.iter().map(|e| e.id.as_str()).collect();
                    assert_eq!(
                        edges,
                        BTreeSet::from([
                            "altana-oczko",
                            "grzadka-sciezka",
                            "grzadka-szklarnia",
                            "sciezka-altana",
                        ])
                    );
                    assert!(text.contains("Dojście: żółć"), "{text}");
                }
                other => panic!("unexpected conflict of {other}"),
            }

            let events = r.take_events();
            assert!(
                events
                    .iter()
                    .any(|e| matches!(e, ConflictEvent::Resolved(_))),
                "{original}: {events:?}"
            );
            assert!(!r.loaded() && r.copy().is_empty(), "{original}");
            assert_resolved(&vault, &sync, &root, original, copy, &was);
        }

        // Nothing left to resolve; the four copies are in the trash and nowhere else.
        assert!(sync.conflicts().is_empty(), "{:?}", sync.conflicts());
        drop((ws, sync, vault));
        // (An encrypted note's copy is brulion-app-shell's `syncthing_encrypted_live`'s.)
        let copies: Vec<String> = tree(&root)
            .into_keys()
            .filter(|p| p.contains(".sync-conflict-") && !p.ends_with(".mdenc"))
            .collect();
        assert_eq!(copies.len(), 4, "{copies:?}");
        assert!(
            copies.iter().all(|p| p.starts_with(".trash/")),
            "conflict copies outside the trash: {copies:?}"
        );
    }
}
