//! A drawing is saved in the format it is given: `drawing.save` took `assets/*.svg` only, so one
//! called `.excalidraw.md` (the board's choice "Excalidraw note") or opened from an Excalidraw file
//! could not be saved. These files go the way of the SVGs (`drawing_save_conflict.rs`,
//! `unreadable_drawing.rs`), and one that is there keeps every byte that did not change: the note
//! around the scene, the elements, settings and files the board does not know, the numbers as typed.

#![forbid(unsafe_code)]

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, RpcError, ShellConfig, UiLanguage};
use brulion_drawing::drawingfile::{DrawingFile, FileFormat, new_drawing_file, read_drawing_file};
use brulion_drawing::excalidrawmd::plugin_text_id;
use brulion_drawing::model::{Drawing, Element, ElementType};
use brulion_host::testing::FixedClock;
use brulion_qtjson::Object;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const NOTE: &str = "Ogród.md";
const NOTE_TEXT: &str = "- zażółć gęślą jaźń\n";

fn fixture(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/data/drawing")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn shell_with(files: &[(&str, &[u8])]) -> (MemFs, AppShell) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    for (path, bytes) in files {
        let file = format!("/vault/{path}");
        fs.mkdir_p(file.rsplit_once('/').expect("a folder").0);
        assert!(fs.write_file(&file, bytes, None), "{path}");
    }
    let now = date(2026, 12, 23).at(9, 0, 0, 0);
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

fn file(fs: &MemFs, path: &str) -> Option<Vec<u8>> {
    fs.file(&format!("/vault/{path}"))
}

fn text(fs: &MemFs, path: &str) -> String {
    String::from_utf8(file(fs, path).unwrap_or_else(|| panic!("no {path}"))).expect("UTF-8")
}

fn drawing(fs: &MemFs, path: &str) -> DrawingFile {
    let bytes = file(fs, path).unwrap_or_else(|| panic!("no {path}"));
    read_drawing_file(&bytes).unwrap_or_else(|e| panic!("{path}: {e:?}"))
}

fn ids(file: &DrawingFile) -> Vec<&str> {
    file.drawing.strokes.iter().map(|s| s.id.as_str()).collect()
}

/// What the board does not draw. (A whole new file gets its fractional indices from Excalidraw.)
fn foreign(file: &DrawingFile) -> Vec<Object> {
    let elements = file.drawing.foreign.iter().map(|v| v.to_object());
    elements
        .map(|mut e| {
            e.remove("index");
            e
        })
        .collect()
}

fn rect(id: &str) -> Value {
    json!({
        "id": id, "kind": "rect", "x": 1.0, "y": 2.0, "width": 30.0, "height": 40.0,
        "points": [], "strokeColor": "#112233", "strokeWidth": 2.0, "opacity": 100,
    })
}

fn save(shell: &mut AppShell, scene: &Value) -> Result<Value, RpcError> {
    shell.handle_rpc("drawing.save", scene.clone())
}

/// The scene at `path` as the board sends it back: with its hash, and a paper where the file says
/// none.
fn on_the_board(shell: &mut AppShell, path: &str) -> Value {
    let mut scene = shell
        .handle_rpc("drawing.read", json!({ "path": path }))
        .unwrap_or_else(|e| panic!("{path}: {e:?}"));
    scene["expectedHash"] = scene["hash"].take();
    let object = scene.as_object_mut().expect("an object");
    object.remove("hash");
    object.entry("paperPattern").or_insert(json!("blank"));
    object.entry("paperSpacing").or_insert(json!(24.0));
    for element in scene["elements"].as_array_mut().expect("elements") {
        if element["opacity"].is_null() {
            element["opacity"] = json!(100);
        }
    }
    scene
}

fn add(scene: &mut Value, element: Value) {
    let elements = scene["elements"].as_array_mut().expect("elements");
    elements.push(element);
}

#[test]
fn a_new_drawing_is_saved_in_the_format_of_its_name_and_goes_on_there() {
    for (target, path, format) in [
        (
            json!({ "path": "assets/Żółw na łące.svg" }),
            "assets/Żółw na łące.svg",
            FileFormat::Svg,
        ),
        (
            json!({ "path": "assets/Żółw na łące.excalidraw" }),
            "assets/Żółw na łące.excalidraw",
            FileFormat::Excalidraw,
        ),
        (
            json!({ "path": "assets/Żółw na łące.excalidraw.md" }),
            "assets/Żółw na łące.excalidraw.md",
            FileFormat::ExcalidrawMarkdown,
        ),
        (
            json!({ "path": "Szkice/Żółw.excalidraw.md" }),
            "Szkice/Żółw.excalidraw.md",
            FileFormat::ExcalidrawMarkdown,
        ),
        (
            json!({ "name": "Żółw.Excalidraw.MD" }),
            "assets/Żółw.excalidraw.md",
            FileFormat::ExcalidrawMarkdown,
        ),
        (
            json!({ "name": "Żółw.excalidraw" }),
            "assets/Żółw.excalidraw",
            FileFormat::Excalidraw,
        ),
        (
            json!({ "name": "Żółw" }),
            "assets/Żółw.svg",
            FileFormat::Svg,
        ),
    ] {
        let (fs, mut shell) = shell_with(&[(NOTE, NOTE_TEXT.as_bytes())]);
        let mut scene = json!({
            "width": 200.0, "height": 100.0, "paperPattern": "grid", "paperSpacing": 24.0,
            "onlyNew": true, "insertIntoPageId": NOTE,
            "elements": [rect("ramka"), {
                "id": "t", "kind": "text", "x": 1.0, "y": 2.0, "width": 80.0, "height": 30.0,
                "points": [], "strokeColor": "#112233", "strokeWidth": 3.0, "text": "Źdźbło",
            }],
        });
        let object = scene.as_object_mut().expect("an object");
        object.extend(target.as_object().expect("an object").clone());
        let saved = save(&mut shell, &scene).expect(path);
        assert_eq!(saved["path"], path);
        assert_eq!(saved["elementCount"], 2);
        assert_eq!(text(&fs, NOTE), format!("{NOTE_TEXT}- ![[{path}]]\n"));
        let made = drawing(&fs, path);
        assert_eq!(made.format, format, "{path}");
        assert!(made.writable);

        let read = on_the_board(&mut shell, path);
        assert_eq!(read["expectedHash"], saved["hash"]);
        assert_eq!(read["elements"][1]["text"], "Źdźbło");
        assert_eq!(read["paperPattern"], "grid");
        // The board goes on with the ids it has: its text is one text, also where the plugin's
        // file gave it a longer id.
        let object = scene.as_object_mut().expect("an object");
        object.remove("onlyNew");
        scene["path"] = json!(path);
        scene["expectedHash"] = saved["hash"].clone();
        scene["elements"][1]["text"] = json!("Źdźbła");
        add(&mut scene, rect("druga"));
        save(&mut shell, &scene).expect(path);
        let after = drawing(&fs, path);
        assert_eq!(after.drawing.strokes.len(), 3, "{path}");
        let (was, now) = (&made.drawing.strokes[1], &after.drawing.strokes[1]);
        assert_eq!((&now.id, now.text.as_str()), (&was.id, "Źdźbła"));
        // (Obsidian with the drawing open takes a newer version of an element only.)
        assert_eq!(now.version, was.version + 1, "{path}");
        assert_eq!(now.element.value("seed"), was.element.value("seed"));
        let deleted = after.markdown.map_or(0, |m| m.tombstones.len());
        assert_eq!(deleted, 0, "{path}");
    }
}

/// Two folders whose names differ in letter case are one folder on Windows and macOS.
#[test]
fn a_drawing_goes_into_the_folder_that_is_there_in_other_letter_case() {
    let (fs, mut shell) = shell_with(&[
        (NOTE, NOTE_TEXT.as_bytes()),
        ("szkice/łąka/Plan.md", b"- plan\n"),
        ("Assets/Skan.png", PNG),
    ]);
    for (asked, path) in [
        (
            "Szkice/ŁĄKA/Żółw.excalidraw.md",
            "szkice/łąka/Żółw.excalidraw.md",
        ),
        ("SZKICE/Nowe/Żółw.excalidraw", "szkice/Nowe/Żółw.excalidraw"),
        // (An SVG is opened from `assets/` only.)
        ("assets/Żółw.svg", "assets/Żółw.svg"),
    ] {
        let scene = json!({
            "path": asked, "onlyNew": true, "insertIntoPageId": NOTE,
            "width": 200.0, "height": 100.0, "elements": [rect("ramka")],
        });
        let saved = save(&mut shell, &scene).expect(asked);
        assert_eq!(saved["path"], path);
        assert_eq!(drawing(&fs, path).drawing.strokes.len(), 1);
        assert!(text(&fs, NOTE).ends_with(&format!("- ![[{path}]]\n")));
        assert_eq!(save(&mut shell, &scene).expect_err(asked).code, "exists");
        on_the_board(&mut shell, path);
    }
    let there = fs.read_dir("/vault").expect("the notebook");
    let folders = |name: &str| there.iter().filter(|f| f.to_lowercase() == name).count();
    assert_eq!(folders("szkice"), 1, "{there:?}");
}

/// What the plugin or excalidraw.com wrote, saved from the board: unchanged, then with one element
/// more. Only that element is new in the file.
#[test]
fn an_excalidraw_file_goes_back_into_itself_with_all_the_board_does_not_know() {
    for (name, path) in [
        ("excalidraw_shapes.excalidraw", "Szkice/Łąka.excalidraw"),
        ("excalidraw_mixed.excalidraw", "Łąka.EXCALIDRAW"),
        ("obsidian_json.excalidraw.md", "Szkice/Łąka.excalidraw.md"),
        ("obsidian_mixed.excalidraw.md", "Łąka.excalidraw.md"),
        ("obsidian_crlf.excalidraw.md", "Łąka.excalidraw.md"),
        ("obsidian_frame.excalidraw.md", "assets/Łąka.excalidraw.md"),
    ] {
        let theirs = fixture(name);
        let (fs, mut shell) = shell_with(&[(path, &theirs)]);
        let mut scene = on_the_board(&mut shell, path);
        let saved = save(&mut shell, &scene).expect(name);
        assert_eq!(saved["path"], path);
        assert!(file(&fs, path).as_deref() == Some(&theirs[..]), "{name}");
        assert_eq!(saved["hash"], scene["expectedHash"], "{name}");

        add(&mut scene, rect("moja-ramka"));
        save(&mut shell, &scene).expect(name);
        let (before, after) = (read_drawing_file(&theirs).expect(name), drawing(&fs, path));
        let mut expected = ids(&before);
        expected.push("moja-ramka");
        assert_eq!(ids(&after), expected, "{name}");
        assert_eq!(after.drawing.foreign, before.drawing.foreign, "{name}");
        assert_eq!(after.drawing.files, before.drawing.files, "{name}");
        assert_eq!(after.drawing.app_state, before.drawing.app_state, "{name}");
        let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).expect("UTF-8");
        let (old, new) = (text(&theirs), text(&file(&fs, path).expect("there")));
        if path.ends_with(".md") {
            let around = |text: &str| {
                let (head, rest) = text.split_once("\n```").expect("a block");
                let (_, tail) = rest.split_once("\n```").expect("its end");
                (head.to_owned(), tail.to_owned())
            };
            assert_eq!(around(&new), around(&old), "{name}");
        }
        // A scene that is not compressed has every line of theirs, in their order.
        if !old.contains("```compressed-json") {
            let mut lines = new.lines();
            for line in old.lines() {
                let kept = lines.any(|l| l == line || l.strip_suffix(',') == Some(line));
                assert!(kept, "{name}: {line}");
            }
        }
    }
}

#[test]
fn an_excalidraw_file_is_protected_as_an_svg_is() {
    let theirs = fixture("obsidian_mixed.excalidraw.md");
    let since = fixture("obsidian_freedraw.excalidraw.md");
    for (path, theirs, since) in [
        ("Szkice/Łąka.excalidraw.md", &theirs, &since),
        (
            "Szkice/Łąka.excalidraw",
            &fixture("excalidraw_mixed.excalidraw"),
            &fixture("excalidraw_freedraw.excalidraw"),
        ),
    ] {
        let copy = path.replace("Łąka", "Łąka 2");
        let (fs, mut shell) = shell_with(&[(path, theirs), (NOTE, NOTE_TEXT.as_bytes())]);
        let mut mine = on_the_board(&mut shell, path);
        add(&mut mine, rect("moja-ramka"));
        mine["insertIntoPageId"] = json!(NOTE);

        // Changed since it was read.
        assert!(fs.write_file(&format!("/vault/{path}"), since, None));
        assert_eq!(save(&mut shell, &mine).expect_err(path).code, "conflict");
        // Its name asked for as a new one.
        let mut new = mine.clone();
        new["onlyNew"] = json!(true);
        assert_eq!(save(&mut shell, &new).expect_err(path).code, "exists");
        // Damaged since.
        let cut = &theirs[..theirs.len() / 2];
        assert!(fs.write_file(&format!("/vault/{path}"), cut, None));
        let refused = save(&mut shell, &mine).expect_err(path);
        assert_eq!(refused.code, "drawing_unreadable", "{refused:?}");
        assert_eq!(file(&fs, path).as_deref(), Some(cut));
        assert_eq!(text(&fs, NOTE), NOTE_TEXT);

        // Under another name, and where the file is gone: all of the version it was made from.
        let whole = read_drawing_file(theirs).expect("theirs");
        new["path"] = json!(copy);
        assert!(fs.remove_file(&format!("/vault/{path}")));
        for (scene, made) in [(&new, copy.as_str()), (&mine, path)] {
            save(&mut shell, scene).expect(made);
            let made = drawing(&fs, made);
            assert_eq!(made.drawing.foreign, whole.drawing.foreign);
            assert_eq!(made.drawing.scene, whole.drawing.scene);
            assert_eq!(made.drawing.strokes.len(), whole.drawing.strokes.len() + 1);
            if let (Some(made), Some(whole)) = (made.markdown, &whole.markdown) {
                assert_eq!(
                    made.bytes[..made.scene_from],
                    whole.bytes[..whole.scene_from]
                );
                assert_eq!(made.bytes[made.scene_to..], whole.bytes[whole.scene_to..]);
            }
        }
        // Made from a version nobody has.
        mine["expectedHash"] = json!("0123456789abcdef");
        mine["path"] = json!(path.replace("Łąka", "Nowa"));
        let refused = save(&mut shell, &mine).expect_err(path);
        assert_eq!(refused.code, "drawing_base_unknown", "{refused:?}");
    }
}

#[test]
fn a_drawing_given_another_format_keeps_its_pictures_and_what_is_not_drawn() {
    for (name, path) in [
        ("excalidraw_shapes.svg", "assets/Łąka.svg"),
        ("excalidraw_frame.svg", "assets/Łąka.svg"),
        ("excalidraw_shapes.excalidraw", "Szkice/Łąka.excalidraw"),
        ("obsidian_frame.excalidraw.md", "Szkice/Łąka.excalidraw.md"),
        // (Its picture is not in the notebook: an empty frame in every format.)
        ("obsidian_mixed.excalidraw.md", "Szkice/Łąka.excalidraw.md"),
    ] {
        let theirs = fixture(name);
        let whole = read_drawing_file(&theirs).expect(name);
        for target in [
            "assets/Kopia.svg",
            "assets/Kopia.excalidraw",
            "assets/Kopia.excalidraw.md",
        ] {
            let (fs, mut shell) = shell_with(&[(path, &theirs)]);
            let mut scene = on_the_board(&mut shell, path);
            scene["path"] = json!(target);
            scene["onlyNew"] = json!(true);
            save(&mut shell, &scene).expect(target);
            let made = drawing(&fs, target);
            // (The plugin's own ids of texts have eight letters or more.)
            let expected: Vec<_> = whole
                .drawing
                .strokes
                .iter()
                .map(|s| match s.r#type {
                    ElementType::Text if target.ends_with(".md") => plugin_text_id(&s.id),
                    _ => s.id.as_str().into(),
                })
                .collect();
            assert_eq!(ids(&made), expected, "{name} {target}");
            assert_eq!(made.drawing.files, whole.drawing.files, "{name} {target}");
            assert_eq!(foreign(&made), foreign(&whole), "{name} {target}");
            assert_eq!(file(&fs, path).as_deref(), Some(&theirs[..]));
        }
    }
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nzupka";
const PNG_URL: &str = "data:image/png;base64,iVBORw0KGgp6dXBrYQ==";

/// The plugin has the pictures of a drawing in files of their own and in the drawing the links to
/// them: in a file of another format the picture was an empty frame.
#[test]
fn pictures_a_plugin_file_links_to_go_into_a_file_of_another_format() {
    let picture = "Pasted Image 20261028143205.png";
    let theirs = fixture("obsidian_mixed.excalidraw.md");
    let path = "Szkice/Łąka.excalidraw.md";
    let beside = format!("Szkice/{picture}");
    let files: [(&str, &[u8]); 3] = [
        (path, &theirs),
        (&beside, PNG),
        // Its link means the one beside it.
        (&format!("Inne/{picture}"), b"GIF89a"),
    ];
    let check = |fs: &MemFs, target: &str| {
        let made = drawing(fs, target).drawing;
        let entry = made.files.value("a1b2c3d4e5f60718").to_object();
        assert_eq!(entry.value("dataURL").as_str(), Some(PNG_URL), "{target}");
        assert_eq!(entry.value("mimeType").as_str(), Some("image/png"));
        // (Marked as only shown, the next save into a plugin file would leave it out.)
        assert!(!entry.contains_key("brulionEmbedded"), "{target}");
        assert_eq!(made.files.len(), 1, "{target}");
    };
    let copy = |shell: &mut AppShell, target: &str| {
        let mut scene = on_the_board(shell, path);
        scene["path"] = json!(target);
        scene["onlyNew"] = json!(true);
        save(shell, &scene)
    };
    for target in ["assets/Mix.svg", "Mix 2.excalidraw"] {
        let (fs, mut shell) = shell_with(&files);
        copy(&mut shell, target).expect(target);
        check(&fs, target);
        assert_eq!(file(&fs, path).as_deref(), Some(&theirs[..]));

        // One that would make the drawing too large to be opened again.
        let large = [PNG, &vec![0; 16 * 1024 * 1024]].concat();
        let (fs, mut shell) = shell_with(&[(path, &theirs), (&beside, &large)]);
        let refused = copy(&mut shell, target).expect_err(target);
        assert_eq!(refused.code, "drawing_too_large", "{refused:?}");
        assert_eq!(file(&fs, target), None);
    }
    let (fs, mut shell) = shell_with(&files);
    let imported = shell
        .handle_rpc("drawing.importExcalidraw", json!({ "sourcePath": path }))
        .expect("imported");
    check(&fs, imported["path"].as_str().expect("a path"));
    // Erased before the drawing went into the other file, in the note too or not, and brought back
    // by an undo since.
    for target in ["assets/Mix.svg", "Mix 2.excalidraw"] {
        for in_the_note in [false, true] {
            let (fs, mut shell) = shell_with(&files);
            let mut scene = on_the_board(&mut shell, path);
            let all = scene["elements"].take();
            scene["elements"] = json!([]);
            if in_the_note {
                let saved = save(&mut shell, &scene).expect(path);
                scene["expectedHash"] = saved["hash"].clone();
            }
            scene["path"] = json!(target);
            let saved = save(&mut shell, &scene).expect(target);
            assert_eq!(drawing(&fs, target).drawing.files.len(), 0, "{target}");
            scene["expectedHash"] = saved["hash"].clone();
            scene["elements"] = all;
            let mut further = scene.clone();
            save(&mut shell, &scene).expect(target);
            check(&fs, target);
            // Into a plugin file made from the other one, which has no link either.
            further["path"] = json!("Mix 3.excalidraw.md");
            save(&mut shell, &further).expect("a note");
            check(&fs, "Mix 3.excalidraw.md");
        }
    }
    // In a plugin file of its own the drawing keeps the link.
    copy(&mut shell, "Mix.excalidraw.md").expect("a copy");
    assert!(text(&fs, "Mix.excalidraw.md").contains(&format!("a1b2c3d4e5f60718: [[{picture}]]")));
    assert_eq!(drawing(&fs, "Mix.excalidraw.md").drawing.files.len(), 0);
}

/// The board drew nothing in the place of a picture: the scene did not have it.
#[test]
fn the_pictures_of_a_drawing_are_read_with_its_scene() {
    let read = |files: &[(&str, &[u8])], path: &str| {
        let (_, mut shell) = shell_with(files);
        let scene = shell.handle_rpc("drawing.read", json!({ "path": path }));
        scene.unwrap_or_else(|e| panic!("{path}: {e:?}"))
    };

    let image = |id: &str, scale: [i32; 2]| {
        json!({
            "id": id, "type": "image", "fileId": id, "scale": scale,
            "x": 1, "y": 2, "width": 30, "height": 40, "version": 1,
        })
    };
    let entry = |url: &str| json!({ "mimeType": "image/png", "dataURL": url });
    let own = json!({
        "type": "excalidraw", "version": 2, "appState": {},
        "elements": [
            image("żółw", [1, 1]), image("lustro", [-1, 1]), image("adres", [1, -1]),
            image("brak", [1, 1]),
            {
                "id": "romb", "type": "diamond", "x": 1, "y": 2, "width": 8, "height": 8,
                "locked": true,
            },
        ],
        "files": {
            "żółw": entry(PNG_URL), "lustro": entry(PNG_URL),
            // Whoever wrote the note would learn when it is looked at.
            "adres": entry("https://example.org/a.png"),
            "niczyj": entry(PNG_URL),
        },
    });
    let own = own.to_string().into_bytes();
    let path = "Szkice/Łąka.excalidraw";
    let scene = read(&[(path, &own)], path);
    assert_eq!(
        scene["pictures"],
        json!({ "lustro": PNG_URL, "żółw": PNG_URL })
    );
    let kinds: Vec<_> = scene["elements"]
        .as_array()
        .expect("elements")
        .iter()
        .map(|e| {
            (
                e["kind"].as_str(),
                e["flipX"].as_bool(),
                e["flipY"].as_bool(),
            )
        })
        .collect();
    let locked = scene["elements"].as_array().expect("elements").iter();
    let locked: Vec<_> = locked.map(|e| e["locked"].as_bool()).collect();
    assert_eq!(locked, [None, None, None, None, Some(true)]);
    let plain = (Some("image"), None, None);
    assert_eq!(
        kinds,
        [
            plain,
            (Some("image"), Some(true), None),
            (Some("image"), None, Some(true)),
            plain,
            (Some("diamond"), None, None),
        ]
    );

    // Those a note of the plugin links to are in files of their own.
    let theirs = fixture("obsidian_mixed.excalidraw.md");
    let path = "Szkice/Łąka.excalidraw.md";
    let beside = "Szkice/Pasted Image 20261028143205.png";
    let scene = read(&[(path, &theirs), (beside, PNG)], path);
    assert_eq!(scene["pictures"], json!({ "a1b2c3d4e5f60718": PNG_URL }));
    // One that does not fit is left out alone, wherever its link stands.
    let two = json!({
        "type": "excalidraw", "version": 2, "appState": {}, "files": {},
        "elements": [image("zaduzy", [1, 1]), image("miesci", [1, 1])],
    });
    let two = format!(
        "---\n\nexcalidraw-plugin: parsed\n\n---\n\n# Excalidraw Data\n\n## Embedded Files\n\
         zaduzy: [[Szkice/Duży.png]]\nmiesci: [[Pasted Image 20261028143205.png]]\n\n\
         %%\n## Drawing\n```json\n{two}\n```\n%%"
    );
    let large = [PNG, &vec![0; 16 * 1024 * 1024]].concat();
    let files: [(&str, &[u8]); 3] = [
        (path, two.as_bytes()),
        (beside, PNG),
        ("Szkice/Duży.png", &large),
    ];
    let with_both = read(&files, path);
    assert_eq!(with_both["elements"].as_array().map(Vec::len), Some(2));
    assert_eq!(with_both["pictures"], json!({ "miesci": PNG_URL }));
    // One that is not there, is none or is too large leaves the rest of the drawing as it is.
    for files in [
        vec![(path, &theirs[..])],
        vec![(path, &theirs), (beside, b"%PDF-1.7\n")],
        vec![(path, &theirs), (beside, &large)],
    ] {
        let without = read(&files, path);
        assert_eq!(without["pictures"], Value::Null);
        assert_eq!(without["elements"], scene["elements"]);
    }
}

/// Only a slide keeps its colours on a dark sheet, and the ink on it: another locked picture does not.
#[test]
fn a_drawing_says_whether_it_was_made_on_a_slide() {
    let path = "Szkice/Łąka.excalidraw";
    for (custom, on_slide) in [
        (
            json!({ "brulionBackdrop": { "path": "a.pdf", "page": 1 } }),
            json!(true),
        ),
        (json!({}), Value::Null),
    ] {
        let file = json!({
            "type": "excalidraw", "version": 2, "appState": {}, "files": {},
            "elements": [{
                "id": "a", "type": "image", "fileId": "a", "locked": true, "customData": custom,
                "x": 1, "y": 2, "width": 30, "height": 40, "version": 1,
            }],
        });
        let (_, mut shell) = shell_with(&[(path, file.to_string().as_bytes())]);
        let read = shell.handle_rpc("drawing.read", json!({ "path": path }));
        assert_eq!(read.expect(path)["onSlide"], on_slide);
    }
}

/// An SVG of 1.7 KB with nested `<use>` is a million shapes: the window stood still with it.
#[test]
fn an_svg_that_repeats_itself_without_end_is_left_out_of_the_pictures() {
    let svg_url = |body: &str| {
        let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\">{body}</svg>");
        let data = brulion_drawing::base64::encode(svg.as_bytes());
        (
            svg.into_bytes(),
            format!("data:image/svg+xml;base64,{data}"),
        )
    };
    let mut bomb = String::from("<defs><path id=\"p0\" d=\"M0 0h9\"/>");
    for level in 1..=6 {
        let uses = format!("<use href=\"#p{}\"/>", level - 1).repeat(10);
        bomb += &format!("<g id=\"p{level}\">{uses}</g>");
    }
    bomb += "</defs><use href=\"#p6\"/>";
    let (bomb, bomb_url) = svg_url(&bomb);
    assert!(bomb.len() < 2000);
    let (plain, plain_url) = svg_url("<path id=\"p\" d=\"M0 0h9\"/><use href=\"#p\"/>");
    let image = |id: &str| {
        json!({
            "id": id, "type": "image", "fileId": id,
            "x": 1, "y": 2, "width": 30, "height": 40, "version": 1,
        })
    };
    let entry = |url: &str| json!({ "mimeType": "image/svg+xml", "dataURL": url });
    let elements = json!([image("bomba"), image("zwykly")]);
    let own = json!({
        "type": "excalidraw", "version": 2, "appState": {}, "elements": elements,
        "files": { "bomba": entry(&bomb_url), "zwykly": entry(&plain_url) },
    });
    let two = json!({
        "type": "excalidraw", "version": 2, "appState": {}, "files": {}, "elements": elements,
    });
    let linked = format!(
        "---\n\nexcalidraw-plugin: parsed\n\n---\n\n# Excalidraw Data\n\n## Embedded Files\n\
         bomba: [[bomba.svg]]\nzwykly: [[zwykly.svg]]\n\n%%\n## Drawing\n```json\n{two}\n```\n%%"
    );
    let own = own.to_string();
    for (path, bytes) in [
        ("Szkice/Łąka.excalidraw", own.as_bytes()),
        ("Szkice/Łąka.excalidraw.md", linked.as_bytes()),
    ] {
        let (_, mut shell) = shell_with(&[
            (path, bytes),
            ("Szkice/bomba.svg", &bomb),
            ("Szkice/zwykly.svg", &plain),
        ]);
        let scene = shell
            .handle_rpc("drawing.read", json!({ "path": path }))
            .expect(path);
        assert_eq!(
            scene["elements"].as_array().map(Vec::len),
            Some(2),
            "{path}"
        );
        assert_eq!(scene["pictures"], json!({ "zwykly": plain_url }), "{path}");
    }
}

/// The picture a note shows drew a pen's stroke up to eight times as thick as the board: Excalidraw
/// counts the width of one otherwise, and makes up a pressure for one that has none.
#[test]
fn a_stroke_without_pressure_is_as_thick_everywhere_as_its_width_says() {
    // Fast at first, then slowly.
    let xs = (0..10).map(|i| f64::from(i) * 40.0);
    let xs = xs.chain((0..60).map(|i| 400.0 + f64::from(i) * 2.0));
    let points: Vec<_> = xs
        .map(|x| json!({ "x": x, "y": 50.0, "pressure": 0.5 }))
        .collect();
    let (fs, mut shell) = shell_with(&[]);
    // (Three pixels on the board: `PEN` in `sheetInk.ts`.)
    let width = 0.499;
    let path = "assets/Pismo żółwia.svg";
    let scene = json!({
        "path": path, "width": 800.0, "height": 480.0, "darkBacking": false,
        "elements": [{
            "id": "a", "kind": "freedraw", "x": 0.0, "y": 50.0, "width": 518.0, "height": 0.0,
            "points": points, "strokeColor": "#112233", "strokeWidth": width, "opacity": 100,
        }],
    });
    save(&mut shell, &scene).expect("saved");
    let element = &drawing(&fs, path).drawing.strokes[0];
    assert_eq!((element.width, element.simulate_pressure), (width, false));
    let read = shell
        .handle_rpc("drawing.read", json!({ "path": path }))
        .expect("read");
    let outline = read["elements"][0]["svgPath"].as_str().expect("an outline");
    assert!(text(&fs, path).contains("<path d=\"M"));
    let ys: Vec<f64> = outline
        .split([' ', 'M', 'Q', 'L'])
        .filter_map(|pair| pair.split_once(',')?.1.parse().ok())
        .collect();
    let top = ys.iter().copied().fold(f64::MAX, f64::min);
    let bottom = ys.iter().copied().fold(f64::MIN, f64::max);
    assert!((bottom - top - 3.0).abs() < 0.05, "{top}..{bottom}");
    // The edges are where they should be all along, not only at the thickest place.
    let inside = ys.iter().filter(|y| (*y - 50.0).abs() < 1.4).count();
    assert!(inside < ys.len() / 2, "{inside} of {}", ys.len());

    // A pressure the board does not say is Excalidraw's to make up, as before.
    let mut bare = scene.clone();
    bare["path"] = json!("assets/Bez nacisku.svg");
    for point in bare["elements"][0]["points"]
        .as_array_mut()
        .expect("points")
    {
        point.as_object_mut().expect("a point").remove("pressure");
    }
    save(&mut shell, &bare).expect("saved");
    let element = &drawing(&fs, "assets/Bez nacisku.svg").drawing.strokes[0];
    assert!(element.simulate_pressure);

    // Sent again without its pressures, and as it was otherwise, a stroke is not written anew.
    let before = drawing(&fs, path).drawing.strokes[0].clone();
    let mut again = on_the_board(&mut shell, path);
    for point in again["elements"][0]["points"]
        .as_array_mut()
        .expect("points")
    {
        point.as_object_mut().expect("a point").remove("pressure");
    }
    save(&mut shell, &again).expect("saved");
    assert_eq!(drawing(&fs, path).drawing.strokes[0], before);
}

/// A drawing with one picture shown thousands of times took minutes to read, and as many copies of it.
#[test]
fn a_picture_shown_many_times_is_read_once() {
    let elements: Vec<_> = (0..5000)
        .map(|i| {
            json!({
                "id": format!("ż{i}"), "type": "image", "fileId": "żółw",
                "x": i, "y": 2, "width": 30, "height": 40, "version": 1,
            })
        })
        .collect();
    let url = format!("data:image/png;base64,{}", "A".repeat(4 * 1024 * 1024));
    let scene = json!({
        "type": "excalidraw", "version": 2, "appState": {}, "elements": elements,
        "files": { "żółw": { "mimeType": "image/png", "dataURL": url } },
    });
    let path = "Szkice/Łąka.excalidraw";
    let (_, mut shell) = shell_with(&[(path, scene.to_string().as_bytes())]);
    let began = std::time::Instant::now();
    let scene = shell
        .handle_rpc("drawing.read", json!({ "path": path }))
        .expect(path);
    let took = began.elapsed();
    assert_eq!(scene["elements"].as_array().map(Vec::len), Some(5000));
    assert_eq!(scene["pictures"], json!({ "żółw": url }));
    // (Under a second. Read for every element, it is 20 GB to look through.)
    assert!(took < std::time::Duration::from_secs(20), "{took:?}");
}

/// Only a picture takes room in the new file: one a link names that is something else, or that no
/// drawing can show, stays the empty frame it is.
#[test]
fn a_large_file_that_is_no_picture_does_not_stop_the_save() {
    let theirs = fixture("obsidian_mixed.excalidraw.md");
    let elements = read_drawing_file(&theirs)
        .expect("a drawing")
        .drawing
        .strokes;
    let path = "Szkice/Łąka.excalidraw.md";
    let large = [&b"%PDF-1.7\n"[..], &vec![0; 16 * 1024 * 1024]].concat();
    let files: [(&str, &[u8]); 2] = [
        (path, &theirs),
        ("Szkice/Pasted Image 20261028143205.png", &large),
    ];
    for target in ["assets/Mix.svg", "Mix 2.excalidraw"] {
        let (fs, mut shell) = shell_with(&files);
        let mut scene = on_the_board(&mut shell, path);
        scene["path"] = json!(target);
        scene["onlyNew"] = json!(true);
        save(&mut shell, &scene).expect(target);
        let made = drawing(&fs, target).drawing;
        assert_eq!(made.strokes.len(), elements.len(), "{target}");
        assert_eq!(made.files.len(), 0, "{target}");
    }
}

fn go_to(shell: &mut AppShell, notebook: &str) {
    let opened = shell.handle_rpc("vault.open", json!({ "path": notebook }));
    opened.unwrap_or_else(|e| panic!("{notebook}: {e:?}"));
}

/// The links of a drawing mean the pictures beside it, not those beside a file with the same bytes
/// in another notebook.
#[test]
fn the_pictures_of_a_drawing_are_not_those_beside_a_copy_of_it() {
    let picture = "Pasted Image 20261028143205.png";
    let theirs = fixture("obsidian_mixed.excalidraw.md");
    let (fs, mut shell) = shell_with(&[
        ("Szkice/Łąka.excalidraw.md", &theirs),
        (&format!("Szkice/{picture}"), PNG),
        (&format!("Inne/{picture}"), b"GIF89a"),
    ]);
    fs.mkdir_p("/kopia/Inne");
    assert!(fs.write_file("/kopia/Inne/Łąka.excalidraw.md", &theirs, None));

    let mut scene = on_the_board(&mut shell, "Szkice/Łąka.excalidraw.md");
    go_to(&mut shell, "/kopia");
    on_the_board(&mut shell, "Inne/Łąka.excalidraw.md");
    go_to(&mut shell, "/vault");
    scene["path"] = json!("assets/Mix.svg");
    scene["onlyNew"] = json!(true);
    save(&mut shell, &scene).expect("saved");
    let made = drawing(&fs, "assets/Mix.svg").drawing;
    let entry = made.files.value("a1b2c3d4e5f60718").to_object();
    assert_eq!(entry.value("dataURL").as_str(), Some(PNG_URL));
}

/// An erased element comes back as it was in its own file, also when a copy of the drawing (in
/// another folder, or another notebook) differed in it alone.
#[test]
fn what_was_erased_comes_back_from_the_drawing_itself_and_not_from_a_copy() {
    let (fs, mut shell) = shell_with(&[]);
    fs.mkdir_p("/vault/Kopie");
    fs.mkdir_p("/kopia");
    let of = |link: &str| HELD.replace("[[Plan żółwia]]", link).into_bytes();
    let copies = [
        ("/vault", "Łąka.excalidraw", "[[Plan żółwia]]"),
        ("/vault", "Kopie/Łąka.excalidraw", "[[Plan z kopii]]"),
        ("/kopia", "Łąka.excalidraw", "[[Plan z notesu]]"),
    ];
    for (notebook, path, link) in copies {
        assert!(fs.write_file(&format!("{notebook}/{path}"), &of(link), None));
    }
    let mut boards = Vec::new();
    for (notebook, path, link) in copies {
        go_to(&mut shell, notebook);
        let mut scene = on_the_board(&mut shell, path);
        let all = scene["elements"].take();
        scene["elements"] = json!([]);
        let saved = save(&mut shell, &scene).expect(path);
        scene["expectedHash"] = saved["hash"].clone();
        scene["elements"] = all;
        boards.push((notebook, path, link, scene));
    }
    let on_disk: Vec<_> = copies
        .iter()
        .map(|(notebook, path, _)| fs.file(&format!("{notebook}/{path}")).expect(path))
        .collect();
    assert!(on_disk.iter().all(|bytes| *bytes == on_disk[0]));
    for (notebook, path, link, scene) in &boards {
        go_to(&mut shell, notebook);
        save(&mut shell, scene).expect(path);
        let bytes = fs.file(&format!("{notebook}/{path}")).expect("there");
        let made = read_drawing_file(&bytes).expect("a drawing").drawing;
        let shape = made.strokes.iter().find(|s| s.id == "prostokąt");
        let shape = shape.expect("the shape");
        assert_eq!(
            shape.element.value("link").as_str(),
            Some(*link),
            "{notebook} {path}"
        );
    }
}

/// What the board does not know of its elements: links, fields of others, bindings, how a shape is
/// hatched, a picture's data.
const HELD: &str = r##"{"type":"excalidraw","version":2,"elements":[
  {"id":"prostokąt","type":"rectangle","x":10,"y":10,"width":50,"height":40,"angle":0,"strokeColor":"#1e1e1e","backgroundColor":"#ffc9c9","fillStyle":"hachure","strokeWidth":2,"strokeStyle":"solid","roughness":2,"opacity":100,"groupIds":[],"frameId":"ramka","roundness":{"type":3},"seed":7,"version":3,"versionNonce":5,"isDeleted":false,"boundElements":[{"id":"strzałka","type":"arrow"}],"updated":5,"link":"[[Plan żółwia]]","locked":false,"customData":{"moje":[1.5]}},
  {"id":"strzałka","type":"arrow","x":60,"y":30,"width":40,"height":0,"points":[[0,0],[40,0]],"endArrowhead":"triangle","startBinding":{"elementId":"prostokąt","focus":0.25,"gap":4},"endBinding":null,"elbowed":true,"version":2},
  {"id":"napis--1","type":"text","x":10,"y":90,"width":80,"height":25,"text":"Źdźbło","originalText":"Źdźbło","rawText":"[[Łąka|Źdźbło]]","fontSize":20,"fontFamily":5,"textAlign":"center","version":4,"link":"[[Łąka]]"},
  {"id":"trójkąt","type":"line","x":200,"y":200,"points":[[0,0],[80,0],[40,60],[0,0]],"polygon":true,"backgroundColor":"#a5d8ff","groupIds":["brulion-label-trójkąt"],"roughness":2,"version":2},
  {"id":"podpis--1","type":"text","x":220,"y":215,"width":40,"height":25,"text":"Ćma","groupIds":["brulion-label-trójkąt"],"customData":{"brulionLabel":true,"moje":1},"version":2},
  {"id":"zdjęcie","type":"image","x":5,"y":150,"width":10,"height":10,"fileId":"plik-1","crop":{"x":1},"version":2}
],"appState":{},"files":{"plik-1":{"id":"plik-1","mimeType":"image/png","dataURL":"data:image/png;base64,AA=="}}}"##;

/// The files of the three formats that hold `scene`.
fn in_every_format(scene: &str) -> Vec<(&'static str, Vec<u8>)> {
    let plugin = |scene: &str| {
        format!(
            "---\nexcalidraw-plugin: parsed\n---\nTył karty\n# Excalidraw Data\n## Text Elements\n[[Łąka|Źdźbło]] ^napis--1\n\n%%\n## Drawing\n```json\n{scene}\n```\n%%"
        )
    };
    let drawing = read_drawing_file(scene.as_bytes())
        .expect("a scene")
        .drawing;
    vec![
        ("Łąka.excalidraw", scene.as_bytes().to_vec()),
        ("Łąka.excalidraw.md", plugin(scene).into_bytes()),
        (
            "assets/Łąka.svg",
            new_drawing_file(FileFormat::Svg, &drawing),
        ),
    ]
}

/// What an element's `boundElements` lists. (The order there says nothing.)
fn listed(element: &Element) -> Vec<Object> {
    let bound = element.element.value("boundElements");
    let mut bound: Vec<_> = bound.items().iter().map(|v| v.to_object()).collect();
    bound.sort_by_key(|v| v.value("id").to_qstring());
    bound
}

/// The elements of `path` hold all that is in `scene`, but when and how often they changed.
fn assert_holds(fs: &MemFs, path: &str, scene: &str) {
    let made = drawing(fs, path).drawing;
    let whole = read_drawing_file(scene.as_bytes())
        .expect("a scene")
        .drawing;
    assert_eq!(made.strokes.len(), whole.strokes.len(), "{path}");
    for (now, was) in made.strokes.iter().zip(&whole.strokes) {
        for (key, value) in was.element.iter() {
            if !["version", "versionNonce", "updated", "boundElements"].contains(&key.as_str()) {
                let id = &was.id;
                assert_eq!(
                    now.element.value(key.as_str()),
                    value,
                    "{path} {id} {key:?}"
                );
            }
        }
        assert_eq!(now.container_id, was.container_id, "{path} {}", was.id);
        assert_eq!(listed(now), listed(was), "{path} {}", was.id);
    }
    assert_eq!(made.files, whole.files, "{path}");
}

/// The board's undo goes back over a save. An element erased, saved and brought back was a new one
/// to the file: without its link, bindings, hatching and picture.
#[test]
fn elements_erased_and_brought_back_after_a_save_are_as_they_were() {
    for (path, theirs) in in_every_format(HELD) {
        for with_hash in [true, false] {
            let (fs, mut shell) = shell_with(&[(path, &theirs)]);
            let mut scene = on_the_board(&mut shell, path);
            let all = scene["elements"].take();
            let mut go_on = |shell: &mut AppShell, elements: Value| {
                scene["elements"] = elements;
                let saved = save(shell, &scene).expect(path);
                if with_hash {
                    scene["expectedHash"] = saved["hash"].clone();
                } else {
                    scene
                        .as_object_mut()
                        .expect("a scene")
                        .remove("expectedHash");
                }
            };
            // Erased, then a stroke and its undo saved too: the file is one it was before.
            go_on(&mut shell, json!([]));
            assert_eq!(ids(&drawing(&fs, path)), Vec::<&str>::new());
            go_on(&mut shell, json!([rect("nowa")]));
            go_on(&mut shell, json!([]));
            // Another board reads it meanwhile.
            on_the_board(&mut shell, path);
            go_on(&mut shell, all.clone());
            assert_holds(&fs, path, HELD);
            // As often as one likes, and with what was changed on the board since.
            go_on(&mut shell, json!([]));
            let mut moved = all.clone();
            moved[0]["x"] = json!(12.5);
            go_on(&mut shell, moved);
            let made = drawing(&fs, path).drawing;
            assert_eq!(made.strokes[0].r#box.x, 12.5, "{path}");
            let link = made.strokes[0].element.value("link").to_qstring();
            assert_eq!(link, "[[Plan żółwia]]", "{path}");
            // (Brought back twice: each time a newer element.)
            let whole = read_drawing_file(HELD.as_bytes()).expect("a scene").drawing;
            let mut newer = made.strokes.iter().zip(&whole.strokes);
            assert!(newer.all(|(now, was)| now.version >= was.version + 2));
        }
    }
}

/// A box with its label, and an arrow from it to a circle.
const BOUND: &str = r##"{"type":"excalidraw","version":2,"elements":[
  {"id":"ramka-01","type":"rectangle","x":10,"y":10,"width":80,"height":40,"boundElements":[{"id":"strzałka","type":"arrow"},{"id":"napis-01","type":"text"}],"version":3},
  {"id":"koło-001","type":"ellipse","x":200,"y":10,"width":40,"height":40,"boundElements":[{"id":"strzałka","type":"arrow"}],"version":2},
  {"id":"strzałka","type":"arrow","x":90,"y":30,"width":110,"height":0,"points":[[0,0],[110,0]],"startBinding":{"elementId":"ramka-01","focus":0,"gap":4},"endBinding":{"elementId":"koło-001","focus":0.5,"gap":2},"version":2},
  {"id":"napis-01","type":"text","x":20,"y":18,"width":60,"height":25,"text":"Źdźbło","originalText":"Źdźbło","containerId":"ramka-01","version":2}
],"appState":{},"files":{}}"##;

/// A shape changed in the save that erased its arrow or label did not list them any more, also
/// after the undo: in Excalidraw the arrow then stayed behind when the shape was moved.
#[test]
fn a_shape_and_what_is_bound_to_it_know_each_other_again_after_an_undo() {
    let [ramka, kolo, strzalka, napis] = [0, 1, 2, 3];
    for (path, theirs) in in_every_format(BOUND) {
        for erased in [
            vec![strzalka],
            vec![strzalka, napis],
            vec![ramka],
            vec![ramka, kolo],
            vec![ramka, napis],
        ] {
            let (fs, mut shell) = shell_with(&[(path, &theirs)]);
            let mut scene = on_the_board(&mut shell, path);
            let all = scene["elements"].clone();
            let mut go_on = |elements: &Value| {
                scene["elements"] = elements.clone();
                let saved = save(&mut shell, &scene).expect(path);
                scene["expectedHash"] = saved["hash"].clone();
                drawing(&fs, path).drawing
            };
            let without = |elements: &Value| {
                let mut left = elements.clone();
                let mut at = 0;
                left.as_array_mut().expect("elements").retain(|_| {
                    at += 1;
                    !erased.contains(&(at - 1))
                });
                left
            };
            // What is left is moved, and moved back by the undo.
            let mut moved = all.clone();
            for element in moved.as_array_mut().expect("elements") {
                element["y"] = json!(element["y"].as_f64().expect("a number") + 100.0);
                for point in element["points"].as_array_mut().into_iter().flatten() {
                    point["y"] = json!(point["y"].as_f64().expect("a number") + 100.0);
                }
            }
            // A shape that was not moved lists what is erased all along: not twice when it moves in the
            // save that brings it back.
            go_on(&without(&all));
            go_on(&moved);
            go_on(&all);
            assert_holds(&fs, path, BOUND);

            let left = without(&moved);
            go_on(&left);
            go_on(&all);
            assert_holds(&fs, path, BOUND);

            // Moved for good, what was erased comes back beside it: a shape that lists it once more
            // is one version newer (Obsidian takes no other), the rest stays as it was saved.
            let before = go_on(&left);
            let after = go_on(&moved);
            let whole = read_drawing_file(BOUND.as_bytes())
                .expect("a scene")
                .drawing;
            for (now, was) in after.strokes.iter().zip(&whole.strokes) {
                assert_eq!(listed(now), listed(was), "{path} {erased:?} {}", now.id);
                if let Some(saved) = before.strokes.iter().find(|s| s.id == now.id) {
                    let newer = i32::from(listed(saved) != listed(now));
                    assert_eq!(now.version, saved.version + newer, "{path} {}", now.id);
                }
            }
        }
    }
}

/// The versions a shell read are gone with it; a plugin file has its deleted elements itself.
#[test]
fn a_plugin_file_gives_back_what_it_keeps_as_deleted() {
    let (path, theirs) = in_every_format(HELD).remove(1);
    let (fs, mut shell) = shell_with(&[(path, &theirs)]);
    let whole = on_the_board(&mut shell, path);
    let mut scene = whole.clone();
    scene["elements"] = json!([]);
    save(&mut shell, &scene).expect("erased");
    let erased = file(&fs, path).expect("there");
    let (fs, mut shell) = shell_with(&[(path, &erased)]);
    let hash = on_the_board(&mut shell, path)["expectedHash"].clone();
    scene["expectedHash"] = hash;
    scene["elements"] = json!([whole["elements"][0]]);
    save(&mut shell, &scene).expect("drawn again");
    let made = drawing(&fs, path);
    let again = &made.drawing.strokes[0];
    assert_eq!(again.element.value("link").to_qstring(), "[[Plan żółwia]]");
    assert_eq!(again.element.value("roughness").to_double(), 2.0);
    // (Read at 3, deleted at 4.)
    assert_eq!(again.version, 5);
    assert_eq!(made.markdown.map_or(0, |m| m.tombstones.len()), 5);
}

/// The second of two elements with one id was the base of both.
#[test]
fn elements_with_one_id_are_told_apart() {
    let theirs = r##"{"type":"excalidraw","elements":[
        {"id":"a","type":"rectangle","x":1.0,"y":2,"width":30,"height":40,"link":"pierwszy"},
        {"id":"a","type":"ellipse","x":5.0,"y":6,"width":30,"height":40,"link":"drugi"},
        {"id":"a","type":"ellipse","x":5.0,"y":6,"width":30,"height":40,"link":"trzeci"}
    ]}"##;
    let path = "Łąka.excalidraw";
    let (fs, mut shell) = shell_with(&[(path, theirs.as_bytes())]);
    let mut scene = on_the_board(&mut shell, path);
    save(&mut shell, &scene).expect("unchanged");
    assert_eq!(text(&fs, path), theirs);
    // The first erased, the last moved: the one in the middle stays as it is.
    let elements = scene["elements"].as_array_mut().expect("elements");
    elements.remove(0);
    elements[1]["x"] = json!(50.0);
    save(&mut shell, &scene).expect("changed");
    let made = drawing(&fs, path).drawing;
    let links = |d: &Drawing| -> Vec<_> {
        let of = |s: &Element| (s.element.value("link").to_qstring(), s.r#box.x);
        d.strokes.iter().map(of).collect()
    };
    assert_eq!(
        links(&made),
        [("drugi".into(), 5.0), ("trzeci".into(), 50.0)]
    );
    assert!(text(&fs, path).contains(theirs.lines().nth(2).expect("a line").trim_end_matches(',')));
}

#[test]
fn the_oldest_form_of_the_plugin_is_refused_before_anything_is_written() {
    // With a note, a text and a picture of its own, as the plugin wrote them then.
    let theirs = String::from_utf8(fixture("obsidian_legacy.excalidraw.md")).expect("UTF-8");
    let image = r#""elements":[{"id":"zdjęcie","type":"image","x":1,"y":2,"width":30,"height":40,"fileId":"a1b2c3d4e5f6"},"#;
    let theirs = theirs
        .replace(r#""elements":["#, image)
        .replace(
            "# Text Elements\n",
            "Tył karty: jaźń\n# Text Elements\n# Embedded files\na1b2c3d4e5f6: [[Ogród.png]]\n\n",
        )
        .into_bytes();
    let path = "Szkice/Stary żółw.excalidraw.md";
    let (fs, mut shell) = shell_with(&[
        (path, &theirs),
        (NOTE, NOTE_TEXT.as_bytes()),
        ("Obrazy/Ogród.png", PNG),
    ]);
    let mut scene = on_the_board(&mut shell, path);
    add(&mut scene, rect("moja-ramka"));
    scene["insertIntoPageId"] = json!(NOTE);
    let refused = save(&mut shell, &scene).expect_err("never written");
    assert_eq!(refused.code, "drawing_read_only", "{refused:?}");
    assert!(refused.message.contains(path), "{refused:?}");
    assert_eq!(file(&fs, path).as_deref(), Some(&theirs[..]));
    assert_eq!(text(&fs, NOTE), NOTE_TEXT);

    scene["path"] = json!("Szkice/Nowy żółw.excalidraw.md");
    scene["onlyNew"] = json!(true);
    save(&mut shell, &scene).expect("under another name");
    let (old, new) = (
        read_drawing_file(&theirs).expect("old"),
        drawing(&fs, "Szkice/Nowy żółw.excalidraw.md"),
    );
    assert!(new.writable);
    assert_eq!(new.drawing.strokes.len(), old.drawing.strokes.len() + 1);
    // With all that is around the scene, the links to its pictures among it.
    let around = |file: DrawingFile| {
        let m = file.markdown.expect("a plugin file");
        let head = m.bytes[..m.scene_from].to_vec();
        String::from_utf8(head).expect("UTF-8")
    };
    assert_eq!(around(new), around(old) + "```compressed-json\n");
    let new = text(&fs, "Szkice/Nowy żółw.excalidraw.md");
    assert!(new.ends_with("\n```\n%%"), "{new}");

    scene["path"] = json!("assets/Nowy żółw.svg");
    save(&mut shell, &scene).expect("as an SVG");
    let files = drawing(&fs, "assets/Nowy żółw.svg").drawing.files;
    let picture = files.value("a1b2c3d4e5f6").get("dataURL").to_qstring();
    assert_eq!(picture, PNG_URL);
}

#[test]
fn no_name_leads_out_of_the_notebook_or_into_its_hidden_folders() {
    let (fs, mut shell) = shell_with(&[(NOTE, NOTE_TEXT.as_bytes())]);
    fs.mkdir_p("/poza");
    assert!(fs.symlink("/poza", "/vault/Skrót"));
    let mut wrong = Vec::new();
    for suffix in [".svg", ".excalidraw", ".excalidraw.md"] {
        for path in [
            "../żółw",
            "assets/../../żółw",
            "Szkice/../żółw",
            "./żółw",
            "/etc/żółw",
            "/vault/żółw",
            "C:/żółw",
            "C:żółw",
            "assets\\żółw",
            "..\\żółw",
            "assets/żó\0łw",
            ".brulion/żółw",
            ".trash/żółw",
            "Szkice/.ukryte/żółw",
            ".żółw",
            "assets/",
            "Szkice/",
            "",
            "Skrót/żółw",
        ] {
            // (An `.svg` may be in any folder of `assets/`.)
            let path = format!("{path}{suffix}");
            let scene = json!({
                "path": path, "width": 200.0, "height": 100.0, "elements": [rect("ramka")],
                "insertIntoPageId": NOTE,
            });
            match save(&mut shell, &scene) {
                Err(e) if e.code == "drawing_misplaced" => {}
                Err(e) if path.starts_with("Skrót/") && e.code == "io_error" => {}
                other => wrong.push(format!("{path:?}: {other:?}")),
            }
        }
        assert_eq!(
            fs.read_dir("/poza").unwrap_or_default(),
            Vec::<String>::new()
        );
    }
    for path in [
        "Szkice/żółw.svg",
        "assets/żółw.png",
        "assets/żółw.md",
        "żółw",
    ] {
        let scene = json!({ "path": path, "width": 200.0, "height": 100.0, "elements": [] });
        match save(&mut shell, &scene) {
            Err(e) if e.code == "drawing_misplaced" => {}
            other => wrong.push(format!("{path:?}: {other:?}")),
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(text(&fs, NOTE), NOTE_TEXT);
}

#[test]
fn a_scene_that_unpacks_over_the_limit_is_not_written() {
    let path = "assets/Żółw.excalidraw.md";
    let (fs, mut shell) = shell_with(&[]);
    // A few hundred bytes once compressed, three times itself in the scene.
    let scene = json!({
        "path": path, "width": 200.0, "height": 100.0,
        "elements": [{
            "id": "napis-żółwia", "kind": "text", "x": 1.0, "y": 2.0, "width": 30.0, "height": 40.0,
            "points": [], "strokeColor": "#112233", "strokeWidth": 2.0,
            "text": "a".repeat(12 * 1024 * 1024),
        }],
    });
    let refused = save(&mut shell, &scene).expect_err("could not be opened again");
    assert_eq!(refused.code, "drawing_too_large", "{refused:?}");
    assert_eq!(file(&fs, path), None);
}

#[test]
fn a_save_under_a_third_name_keeps_the_source_opened_first_not_the_one_read_last() {
    // Part A: two Excalidraw notes with identical bytes in the same notebook, each beside a
    // different picture; saving the first one under a third name must embed the first's picture.
    let picture = "Pasted Image 20261028143205.png";
    let theirs = fixture("obsidian_mixed.excalidraw.md");
    let (fs, mut shell) = shell_with(&[
        ("Szkice/Łąka.excalidraw.md", &theirs),
        ("Inne/Łąka.excalidraw.md", &theirs),
        (&format!("Szkice/{picture}"), PNG),
        (&format!("Inne/{picture}"), b"GIF89a"),
    ]);
    let mut first = on_the_board(&mut shell, "Szkice/Łąka.excalidraw.md");
    let _second = on_the_board(&mut shell, "Inne/Łąka.excalidraw.md");
    first["path"] = json!("assets/Trzecia.svg");
    first["onlyNew"] = json!(true);
    save(&mut shell, &first).expect("save first under third name");
    let made = drawing(&fs, "assets/Trzecia.svg").drawing;
    let entry = made.files.value("a1b2c3d4e5f60718").to_object();
    assert_eq!(
        entry.value("dataURL").as_str(),
        Some(PNG_URL),
        "must resolve linked picture beside Szkice/Łąka.excalidraw.md, not Inne/Łąka.excalidraw.md read last"
    );

    // Part B: two drawings whose erased-to-empty files have identical bytes in the same notebook;
    // restoring and saving the first one under a third name must restore the first's erased element.
    let first_bytes = HELD
        .replace("[[Plan żółwia]]", "[[Plan pierwszy]]")
        .into_bytes();
    let second_bytes = HELD
        .replace("[[Plan żółwia]]", "[[Plan drugi]]")
        .into_bytes();
    let (fs, mut shell) = shell_with(&[
        ("Pierwsza.excalidraw", &first_bytes),
        ("Druga.excalidraw", &second_bytes),
    ]);
    let mut first_scene = on_the_board(&mut shell, "Pierwsza.excalidraw");
    let first_all = first_scene["elements"].take();
    first_scene["elements"] = json!([]);
    let first_saved = save(&mut shell, &first_scene).expect("erase first");

    let mut second_scene = on_the_board(&mut shell, "Druga.excalidraw");
    second_scene["elements"] = json!([]);
    let _second_saved = save(&mut shell, &second_scene).expect("erase second");

    assert_eq!(
        file(&fs, "Pierwsza.excalidraw"),
        file(&fs, "Druga.excalidraw"),
        "both emptied drawings have identical bytes on disk"
    );

    first_scene["path"] = json!("Trzecia.excalidraw");
    first_scene["onlyNew"] = json!(true);
    first_scene["expectedHash"] = first_saved["hash"].clone();
    first_scene["elements"] = first_all;
    save(&mut shell, &first_scene).expect("restore first under third name");
    let restored = drawing(&fs, "Trzecia.excalidraw").drawing;
    let shape = restored
        .strokes
        .iter()
        .find(|s| s.id == "prostokąt")
        .expect("restored shape");
    assert_eq!(
        shape.element.value("link").as_str(),
        Some("[[Plan pierwszy]]"),
        "must restore erased element from Pierwsza.excalidraw, not Druga.excalidraw saved last"
    );
}
