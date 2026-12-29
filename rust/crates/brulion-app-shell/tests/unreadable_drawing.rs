//! A drawing file that cannot be read is never written over. `drawing.save` read the old file with
//! `.ok()`, so a damaged, cut off or too large one, one the disk refuses to give, and a plain SVG
//! picture were taken for "no drawing yet" and replaced. It answers `drawing_unreadable` now and
//! writes nothing, and `drawing.read` says with its code which of these a file is. A missing file is
//! still made. `drawing.importExcalidraw` never looked at its target, so a second import wrote over
//! the edits of the first: it takes the next free name now.

#![forbid(unsafe_code)]

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, RpcError, ShellConfig, UiLanguage};
use brulion_drawing::drawingfile::read_drawing_file;
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const TARGET: &str = "assets/Żółw.svg";
const NOTE: &str = "Ogród.md";
const NOTE_TEXT: &str = "- zażółć gęślą jaźń\n";
const SOURCE: &str = "Żółw.excalidraw";
const LOGO: &str =
    "<svg xmlns=\"http://www.w3.org/2000/svg\"><title>Łódź</title><path d=\"M0 0h9\"/></svg>\n";

fn fixture(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/data/drawing")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn cut(mut bytes: Vec<u8>, keep: usize) -> Vec<u8> {
    assert!(bytes.len() > keep, "{} bytes", bytes.len());
    bytes.truncate(keep);
    bytes
}

fn shell_with(files: &[(&str, &[u8])]) -> (MemFs, AppShell) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    for (path, bytes) in files {
        let file = format!("/vault/{path}");
        fs.mkdir_p(file.rsplit_once('/').expect("a folder").0);
        assert!(fs.write_file(&file, bytes, None), "{path}");
    }
    let now = date(2026, 12, 22).at(9, 0, 0, 0);
    let utc_ms = TimeZone::UTC
        .to_ambiguous_zoned_datetime(now)
        .compatible()
        .expect("zoned utc")
        .timestamp()
        .as_millisecond();
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        Arc::new(FixedClock::new(now, utc_ms)),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_owned()),
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    );
    (fs, shell)
}

fn save(shell: &mut AppShell, path: &str) -> Result<Value, RpcError> {
    shell.handle_rpc(
        "drawing.save",
        json!({
            "path": path,
            "width": 200.0,
            "height": 100.0,
            "elements": [{
                "id": "nowa", "kind": "rect", "x": 1.0, "y": 2.0, "width": 30.0, "height": 40.0,
                "points": [], "strokeColor": "#112233", "strokeWidth": 2.0,
            }],
            "insertIntoPageId": NOTE,
        }),
    )
}

/// What a file at a drawing's path may be, whether the disk gives it, and the code of its read.
fn unreadable_svgs() -> Vec<(&'static str, Vec<u8>, bool, &'static str)> {
    let drawing = fixture("excalidraw_mixed.svg");
    let scene_start = drawing
        .windows(13)
        .position(|w| w == b"payload-start")
        .expect("the fixture holds a scene");
    let mut garbled = drawing.clone();
    for b in &mut garbled[scene_start + 40..scene_start + 80] {
        *b = b'!';
    }
    // Readable but for its size.
    let mut large = drawing.clone();
    large.resize(16 * 1024 * 1024 + 1, b'\n');
    vec![
        ("empty", Vec::new(), true, "drawing_damaged"),
        (
            "cut off in its first tag",
            cut(drawing.clone(), 30),
            true,
            "drawing_damaged",
        ),
        (
            "cut off in its scene",
            cut(drawing.clone(), scene_start + 200),
            true,
            "drawing_damaged",
        ),
        ("damaged scene", garbled, true, "drawing_damaged"),
        ("too large", large, true, "drawing_too_large"),
        ("not given by the disk", drawing, false, "io_error"),
        ("a picture", LOGO.as_bytes().to_vec(), true, "not_a_drawing"),
    ]
}

#[test]
fn save_leaves_a_file_it_cannot_read_and_the_note_as_they_are() {
    let mut wrong = Vec::new();
    for (what, bytes, given, read_code) in unreadable_svgs() {
        let (fs, mut shell) = shell_with(&[(TARGET, &bytes), (NOTE, NOTE_TEXT.as_bytes())]);
        let file = format!("/vault/{TARGET}");
        if !given {
            assert!(fs.set_permissions(&file, false, true, false), "{what}");
        }

        let read = shell.handle_rpc("drawing.read", json!({ "path": TARGET }));
        let saved = save(&mut shell, TARGET);

        match read {
            Err(e) if e.code == read_code && !e.message.is_empty() => {}
            other => wrong.push(format!("{what}: read: {other:?}")),
        }
        match saved {
            Err(e) if e.code == "drawing_unreadable" => {}
            other => wrong.push(format!("{what}: save: {other:?}")),
        }
        if fs.file(&file).as_deref() != Some(&bytes[..]) {
            wrong.push(format!("{what}: the file was written over"));
        }
        if fs.file(&format!("/vault/{NOTE}")).as_deref() != Some(NOTE_TEXT.as_bytes()) {
            wrong.push(format!("{what}: the note was changed"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_damaged_excalidraw_file_is_named_so_and_neither_saved_over_nor_imported() {
    let scene = fixture("excalidraw_mixed.excalidraw");
    for (path, bytes, code) in [
        (SOURCE, cut(scene, 300), "drawing_damaged"),
        (
            "Szkic.excalidraw.md",
            cut(fixture("obsidian_mixed.excalidraw.md"), 900),
            "drawing_damaged",
        ),
        (
            "Zwykła.excalidraw.md",
            NOTE_TEXT.as_bytes().to_vec(),
            "not_a_drawing",
        ),
    ] {
        let (fs, mut shell) = shell_with(&[(path, &bytes), (NOTE, NOTE_TEXT.as_bytes())]);

        let read = shell
            .handle_rpc("drawing.read", json!({ "path": path }))
            .expect_err(path);
        assert_eq!(read.code, code, "{path}: {read:?}");
        let import = shell
            .handle_rpc("drawing.importExcalidraw", json!({ "sourcePath": path }))
            .expect_err(path);
        assert_eq!(import.code, code, "{path}: {import:?}");
        let saved = save(&mut shell, path).expect_err(path);
        assert_eq!(saved.code, "drawing_unreadable", "{path}: {saved:?}");

        assert_eq!(
            fs.file(&format!("/vault/{path}")).as_deref(),
            Some(&bytes[..]),
            "{path}"
        );
        assert_eq!(
            fs.read_dir("/vault/assets").unwrap_or_default(),
            Vec::<String>::new()
        );
    }
}

fn import(shell: &mut AppShell, params: Value) -> String {
    let answer = shell
        .handle_rpc("drawing.importExcalidraw", params)
        .expect("imported");
    let path = answer["path"].as_str().expect("path").to_owned();
    shell
        .handle_rpc("drawing.read", json!({ "path": path }))
        .expect("the answer's path opens");
    path
}

#[test]
fn an_import_never_replaces_a_drawing_the_first_import_edited_since() {
    let source = fixture("excalidraw_mixed.excalidraw");
    let (fs, mut shell) = shell_with(&[(SOURCE, &source), (NOTE, NOTE_TEXT.as_bytes())]);
    assert_eq!(import(&mut shell, json!({ "sourcePath": SOURCE })), TARGET);
    save(&mut shell, TARGET).expect("edited");
    let edited = fs.file(&format!("/vault/{TARGET}")).expect("edited");

    // Without a name and with one that is taken, also in other letters.
    for (params, made) in [
        (json!({ "sourcePath": SOURCE }), "assets/Żółw 2.svg"),
        (
            json!({ "sourcePath": SOURCE, "targetName": "Żółw" }),
            "assets/Żółw 3.svg",
        ),
        (
            json!({ "sourcePath": SOURCE, "targetName": "ŻÓŁW" }),
            "assets/ŻÓŁW 4.svg",
        ),
        (
            json!({ "sourcePath": SOURCE, "targetName": "Nowy" }),
            "assets/Nowy.svg",
        ),
    ] {
        assert_eq!(import(&mut shell, params), made);
        assert_eq!(
            fs.file(&format!("/vault/{TARGET}")).as_ref(),
            Some(&edited),
            "{made}"
        );
    }
}

#[test]
fn an_import_leaves_a_file_of_its_name_it_cannot_read() {
    let source = fixture("excalidraw_mixed.excalidraw");
    let damaged = cut(fixture("excalidraw_mixed.svg"), 700);
    for bytes in [&damaged[..], LOGO.as_bytes()] {
        let (fs, mut shell) = shell_with(&[(SOURCE, &source), (TARGET, bytes)]);
        let made = import(&mut shell, json!({ "sourcePath": SOURCE }));
        assert_eq!(made, "assets/Żółw 2.svg");
        assert_eq!(fs.file(&format!("/vault/{TARGET}")).as_deref(), Some(bytes));
    }
}

#[test]
fn an_import_sees_a_file_that_just_arrived_and_a_folder_in_other_letters() {
    let source = fixture("excalidraw_mixed.excalidraw");
    let (fs, mut shell) = shell_with(&[(SOURCE, &source)]);
    // Written behind the notebook's back, not listed yet.
    fs.mkdir_p("/vault/assets");
    assert!(fs.write_file(&format!("/vault/{TARGET}"), LOGO.as_bytes(), None));
    assert_eq!(
        import(&mut shell, json!({ "sourcePath": SOURCE })),
        "assets/Żółw 2.svg"
    );
    assert_eq!(
        fs.file(&format!("/vault/{TARGET}")).as_deref(),
        Some(LOGO.as_bytes())
    );

    // `Assets/` made by another app, alone and beside `assets/`: the two are one folder on macOS and
    // Windows, so the name is taken; the drawing goes where the board opens it.
    let theirs = ("Assets/Żółw.svg", LOGO.as_bytes());
    for files in [
        vec![(SOURCE, &source[..]), theirs],
        vec![
            (SOURCE, &source[..]),
            theirs,
            ("assets/inny.svg", LOGO.as_bytes()),
        ],
    ] {
        let (fs, mut shell) = shell_with(&files);
        assert_eq!(
            import(&mut shell, json!({ "sourcePath": SOURCE })),
            "assets/Żółw 2.svg"
        );
        assert_eq!(
            fs.file("/vault/Assets/Żółw.svg").as_deref(),
            Some(LOGO.as_bytes())
        );
    }

    // A link that leads nowhere has the name too.
    let (fs, mut shell) = shell_with(&[(SOURCE, &source), ("assets/inny.svg", LOGO.as_bytes())]);
    assert!(fs.symlink("/vault/nie ma.svg", &format!("/vault/{TARGET}")));
    assert_eq!(
        import(&mut shell, json!({ "sourcePath": SOURCE })),
        "assets/Żółw 2.svg"
    );
}

#[test]
fn a_missing_drawing_is_not_found_and_is_made_and_a_whole_one_is_replaced() {
    let (fs, mut shell) = shell_with(&[
        ("assets/Cały.svg", &fixture("excalidraw_mixed.svg")),
        (NOTE, NOTE_TEXT.as_bytes()),
    ]);
    let missing = shell
        .handle_rpc("drawing.read", json!({ "path": TARGET }))
        .expect_err("missing");
    assert_eq!(missing.code, "not_found", "{missing:?}");

    for path in [TARGET, "assets/Cały.svg"] {
        save(&mut shell, path).expect(path);
        let made = fs.file(&format!("/vault/{path}")).expect(path);
        let drawing = read_drawing_file(&made).expect(path).drawing;
        assert!(drawing.strokes.iter().any(|s| s.id == "nowa"), "{path}");
    }
}

#[test]
fn a_drawing_too_large_to_be_opened_again_is_not_written() {
    let (fs, mut shell) = shell_with(&[(NOTE, NOTE_TEXT.as_bytes())]);
    // Text that does not compress: the picture holds it twice, as text and in the scene.
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let text: String = (0..12 * 1024 * 1024)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            char::from(b'a' + (seed % 26) as u8)
        })
        .collect();
    let error = shell
        .handle_rpc(
            "drawing.save",
            json!({
                "path": TARGET, "width": 200.0, "height": 100.0,
                "elements": [{
                    "id": "t", "kind": "text", "x": 1.0, "y": 2.0, "width": 30.0, "height": 40.0,
                    "points": [], "strokeColor": "#112233", "strokeWidth": 2.0, "text": text,
                }],
            }),
        )
        .expect_err("refused");
    assert_eq!(error.code, "drawing_too_large", "{error:?}");
    assert_eq!(fs.file(&format!("/vault/{TARGET}")), None);
}

#[test]
fn an_svg_with_over_half_a_million_points_is_not_written() {
    let (fs, mut shell) = shell_with(&[(NOTE, NOTE_TEXT.as_bytes())]);
    let path = "assets/Żółw punkty.svg";
    let points = vec![json!({ "x": 0.0, "y": 0.0 }); 500_001];
    let error = shell
        .handle_rpc(
            "drawing.save",
            json!({
                "path": path,
                "width": 200.0,
                "height": 100.0,
                "elements": [{
                    "id": "kreska",
                    "kind": "freedraw",
                    "x": 0.0,
                    "y": 0.0,
                    "width": 1.0,
                    "height": 1.0,
                    "points": points,
                    "strokeColor": "#112233",
                    "strokeWidth": 2.0,
                }],
            }),
        )
        .expect_err("over 500,000 points cannot be opened again and must be refused");
    assert_eq!(error.code, "drawing_too_large", "{error:?}");
    assert_eq!(fs.file(&format!("/vault/{path}")), None);
}
