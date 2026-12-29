//! A drawing changed since it was read is not replaced. `drawing.save` did not say which version
//! its scene was made from, so strokes another device synced in while the board was open were
//! written over. `drawing.read` and `drawing.save` answer with the file's `hash` now, a save sends it
//! back as `expectedHash` (`conflict` when the file holds something else by now), and one that makes a
//! new file says so with `onlyNew` (`exists` when the name is taken). Names keep their Polish letters,
//! typed composed (NFC) or decomposed (NFD, as macOS does), and a file is never renamed for it.

#![forbid(unsafe_code)]

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, RpcError, ShellConfig, UiLanguage};
use brulion_drawing::drawingfile::read_drawing_file;
use brulion_drawing::excalidraw::scene_object;
use brulion_drawing::model::Drawing;
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const DRAWING: &str = "assets/Żółw na łące.svg";
/// The same name, decomposed.
const DRAWING_NFD: &str = "assets/Z\u{307}o\u{301}łw na ła\u{328}ce.svg";
const NOTE: &str = "Ogród.md";
const NOTE_TEXT: &str = "- zażółć gęślą jaźń\n";

fn shell_with(files: &[(&str, &[u8])]) -> (MemFs, AppShell) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/assets");
    for (path, bytes) in files {
        assert!(
            fs.write_file(&format!("/vault/{path}"), bytes, None),
            "{path}"
        );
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

/// Saves a drawing of one rectangle `id`; `more` are the parameters the test is about.
fn save(shell: &mut AppShell, id: &str, more: Value) -> Result<Value, RpcError> {
    let mut params = json!({
        "width": 200.0,
        "height": 100.0,
        "elements": [{
            "id": id, "kind": "rect", "x": 1.0, "y": 2.0, "width": 30.0, "height": 40.0,
            "points": [], "strokeColor": "#112233", "strokeWidth": 2.0,
        }],
    });
    let Value::Object(more) = more else {
        panic!("not an object: {more}")
    };
    params.as_object_mut().expect("an object").extend(more);
    shell.handle_rpc("drawing.save", params)
}

/// The bytes of a drawing made elsewhere, by another shell.
fn drawn_elsewhere(id: &str) -> Vec<u8> {
    let (fs, mut shell) = shell_with(&[]);
    save(&mut shell, id, json!({ "path": DRAWING })).expect("drawn elsewhere");
    file(&fs, DRAWING).expect("made")
}

fn file(fs: &MemFs, path: &str) -> Option<Vec<u8>> {
    fs.file(&format!("/vault/{path}"))
}

fn drawing(bytes: &[u8]) -> Drawing {
    read_drawing_file(bytes).expect("a drawing").drawing
}

fn ids(bytes: &[u8]) -> Vec<String> {
    drawing(bytes).strokes.into_iter().map(|s| s.id).collect()
}

fn fixture(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/data/drawing")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"))
}

/// The scene at `path` as the board sends it back, `expectedHash` included.
fn on_the_board(shell: &mut AppShell, path: &str) -> Value {
    let mut scene = shell
        .handle_rpc("drawing.read", json!({ "path": path }))
        .expect("read");
    scene["expectedHash"] = scene["hash"].take();
    scene.as_object_mut().expect("an object").remove("hash");
    for element in scene["elements"].as_array_mut().expect("elements") {
        if element["opacity"].is_null() {
            element["opacity"] = json!(100);
        }
    }
    scene
}

/// The element `id` of a drawing, as its file keeps it.
fn raw_element(drawing: &Drawing, id: &str) -> Value {
    let scene = brulion_qtjson::to_json(
        &brulion_qtjson::Value::Object(scene_object(drawing)),
        brulion_qtjson::JsonFormat::Compact,
    );
    let scene: Value = serde_json::from_str(&scene).expect("json");
    let elements = scene["elements"].as_array().expect("elements");
    let found = elements.iter().find(|e| e["id"] == id);
    found.unwrap_or_else(|| panic!("no {id}")).clone()
}

fn read_hash(shell: &mut AppShell, path: &str) -> String {
    let scene = shell
        .handle_rpc("drawing.read", json!({ "path": path }))
        .expect("read");
    scene["hash"].as_str().expect("hash").to_owned()
}

fn names_in_assets(fs: &MemFs) -> Vec<String> {
    let mut names = fs.read_dir("/vault/assets").expect("assets");
    names.sort();
    names
}

#[test]
fn a_drawing_nobody_else_changed_is_saved_again_and_again() {
    let (fs, mut shell) = shell_with(&[(DRAWING, &drawn_elsewhere("stary"))]);
    let mut hash = read_hash(&mut shell, DRAWING);
    for id in ["raz", "dwa"] {
        let saved = save(
            &mut shell,
            id,
            json!({ "path": DRAWING, "expectedHash": hash }),
        )
        .expect(id);
        hash = saved["hash"].as_str().expect("hash").to_owned();
        assert_eq!(hash, read_hash(&mut shell, DRAWING), "{id}");
        assert_eq!(ids(&file(&fs, DRAWING).expect("there")), [id]);
    }
}

#[test]
fn a_drawing_changed_since_it_was_read_stays_and_the_work_goes_under_another_name() {
    let (fs, mut shell) = shell_with(&[
        (DRAWING, &drawn_elsewhere("stary")),
        (NOTE, NOTE_TEXT.as_bytes()),
    ]);
    let hash = read_hash(&mut shell, DRAWING);
    let theirs = drawn_elsewhere("z-tabletu");
    assert!(fs.write_file(&format!("/vault/{DRAWING}"), &theirs, None));

    let refused = save(
        &mut shell,
        "moja",
        json!({ "path": DRAWING, "expectedHash": hash, "insertIntoPageId": NOTE }),
    )
    .expect_err("changed since");
    assert_eq!(refused.code, "conflict", "{refused:?}");
    assert_eq!(file(&fs, DRAWING).as_ref(), Some(&theirs));
    assert_eq!(file(&fs, NOTE).as_deref(), Some(NOTE_TEXT.as_bytes()));

    let saved = save(
        &mut shell,
        "moja",
        json!({ "path": "assets/Żółw mój.svg", "onlyNew": true, "insertIntoPageId": NOTE }),
    )
    .expect("another name");
    assert_eq!(saved["path"], "assets/Żółw mój.svg");
    assert_eq!(file(&fs, DRAWING).as_ref(), Some(&theirs));
    assert_eq!(
        ids(&file(&fs, "assets/Żółw mój.svg").expect("mine")),
        ["moja"]
    );
    assert_eq!(
        file(&fs, NOTE).as_deref(),
        Some(format!("{NOTE_TEXT}- ![[assets/Żółw mój.svg]]\n").as_bytes())
    );
}

#[test]
fn a_new_drawing_takes_no_name_that_is_taken_in_either_normal_form_or_other_letters() {
    let theirs = drawn_elsewhere("ich");
    for on_disk in [DRAWING, DRAWING_NFD] {
        let (fs, mut shell) = shell_with(&[(on_disk, &theirs)]);
        let before = names_in_assets(&fs);
        for name in [
            json!({ "path": DRAWING }),
            json!({ "path": DRAWING_NFD }),
            json!({ "path": "assets/ŻÓŁW na łące.svg" }),
        ] {
            let mut params = name.clone();
            params["onlyNew"] = json!(true);
            let refused = save(&mut shell, "moja", params).expect_err("taken");
            assert_eq!(refused.code, "exists", "{on_disk} {name}: {refused:?}");
        }
        assert_eq!(names_in_assets(&fs), before);
        assert_eq!(file(&fs, on_disk).as_ref(), Some(&theirs));
    }
    // One that arrived behind the notebook's back, not listed yet.
    let (fs, mut shell) = shell_with(&[]);
    assert!(fs.write_file(&format!("/vault/{DRAWING}"), &theirs, None));
    let refused = save(
        &mut shell,
        "moja",
        json!({ "path": DRAWING, "onlyNew": true }),
    )
    .expect_err("just arrived");
    assert_eq!(refused.code, "exists", "{refused:?}");
    assert_eq!(file(&fs, DRAWING).as_ref(), Some(&theirs));
}

#[test]
fn a_drawing_deleted_since_it_was_read_is_made_again() {
    let (fs, mut shell) = shell_with(&[(DRAWING, &drawn_elsewhere("stary"))]);
    let hash = read_hash(&mut shell, DRAWING);
    assert!(fs.remove_file(&format!("/vault/{DRAWING}")));
    let gone = shell
        .handle_rpc("drawing.read", json!({ "path": DRAWING }))
        .expect_err("gone");
    assert_eq!(gone.code, "not_found", "{gone:?}");
    save(
        &mut shell,
        "moja",
        json!({ "path": DRAWING, "expectedHash": hash }),
    )
    .expect("nobody's work is there to replace");
    assert_eq!(ids(&file(&fs, DRAWING).expect("made again")), ["moja"]);

    // Its name is free too, though the notebook's list has not heard of it, in any letter case.
    for name in [DRAWING, "assets/ŻÓŁW na łące.svg"] {
        assert!(fs.write_file(
            &format!("/vault/{DRAWING}"),
            &drawn_elsewhere("stary"),
            None
        ));
        read_hash(&mut shell, DRAWING);
        assert!(fs.remove_file(&format!("/vault/{DRAWING}")));
        save(&mut shell, "nowa", json!({ "path": name, "onlyNew": true })).expect(name);
        assert_eq!(ids(&file(&fs, name).expect("made")), ["nowa"], "{name}");
        assert!(fs.remove_file(&format!("/vault/{name}")));
    }
}

#[test]
fn a_copy_has_all_of_the_drawing_it_was_made_from() {
    for (name, pictures, frames) in [
        ("excalidraw_shapes.svg", 1, 0),
        ("excalidraw_frame.svg", 0, 1),
        ("excalidraw_mixed.svg", 0, 0),
        ("backdrop.svg", 1, 0),
    ] {
        let theirs = fixture(name);
        let whole = drawing(&theirs);
        assert_eq!(
            (whole.files.len(), whole.foreign.len()),
            (pictures, frames),
            "{name}"
        );
        for deleted in [false, true] {
            let (fs, mut shell) = shell_with(&[(DRAWING, &theirs)]);
            let mut mine = on_the_board(&mut shell, DRAWING);
            mine["elements"]
                .as_array_mut()
                .expect("elements")
                .push(json!({
                    "id": "moja", "kind": "rect", "x": 1.0, "y": 2.0, "width": 30.0, "height": 40.0,
                    "points": [], "strokeColor": "#112233", "strokeWidth": 2.0,
                }));
            let path = if deleted {
                assert!(fs.remove_file(&format!("/vault/{DRAWING}")));
                DRAWING
            } else {
                assert!(fs.write_file(
                    &format!("/vault/{DRAWING}"),
                    &drawn_elsewhere("z-tabletu"),
                    None
                ));
                let refused = shell.handle_rpc("drawing.save", mine.clone());
                assert_eq!(refused.expect_err("changed since").code, "conflict");
                mine["path"] = json!("assets/Żółw mój.svg");
                mine["onlyNew"] = json!(true);
                "assets/Żółw mój.svg"
            };
            shell.handle_rpc("drawing.save", mine).expect(name);
            let copy = drawing(&file(&fs, path).expect("made"));
            assert_eq!(copy.files, whole.files, "{name}, deleted: {deleted}");
            assert_eq!(copy.foreign, whole.foreign, "{name}, deleted: {deleted}");
            assert_eq!(copy.scene, whole.scene, "{name}, deleted: {deleted}");
            assert_eq!(copy.paper, whole.paper, "{name}, deleted: {deleted}");
            assert_eq!(copy.theme, whole.theme, "{name}, deleted: {deleted}");
            let (added, kept) = copy.strokes.split_last().expect("elements");
            assert_eq!(added.id, "moja");
            assert_eq!(kept, whole.strokes, "{name}, deleted: {deleted}");
        }
    }
}

#[test]
fn an_element_changed_on_the_board_is_changed_in_the_file_and_the_rest_of_it_stays() {
    let theirs = fixture("excalidraw_shapes.svg");
    let whole = drawing(&theirs);
    let (fs, mut shell) = shell_with(&[(DRAWING, &theirs)]);
    let mut mine = on_the_board(&mut shell, DRAWING);
    let moved = mine["elements"][0]["id"].as_str().expect("id").to_owned();
    let x = mine["elements"][0]["x"].as_f64().expect("x");
    mine["elements"][0]["x"] = json!(x + 12.5);
    mine["elements"][0]["strokeColor"] = json!("#0b7285");
    // In place, then under another name.
    for path in [DRAWING, "assets/Kopia łąki.svg"] {
        mine["path"] = json!(path);
        shell.handle_rpc("drawing.save", mine.clone()).expect(path);
        let saved = drawing(&file(&fs, path).expect("there"));
        for old in &whole.strokes {
            let (mut before, mut after) =
                (raw_element(&whole, &old.id), raw_element(&saved, &old.id));
            if old.id == moved {
                assert_eq!(after["x"], json!(x + 12.5), "{path}");
                assert_eq!(after["strokeColor"], "#0b7285", "{path}");
                assert!(
                    after["version"].as_i64() > before["version"].as_i64(),
                    "{path}"
                );
                for key in ["x", "strokeColor", "version", "versionNonce", "updated"] {
                    before[key] = json!(null);
                    after[key] = json!(null);
                }
            }
            assert_eq!(after, before, "{path}: {}", old.id);
        }
        mine["onlyNew"] = json!(true);
    }
}

#[test]
fn a_drawing_made_from_a_version_nobody_has_is_not_saved_without_its_pictures_unasked() {
    let (fs, mut shell) = shell_with(&[]);
    let made_from_unknown = json!({ "path": DRAWING, "expectedHash": "0123456789abcdef" });
    for only_new in [false, true] {
        let mut params = made_from_unknown.clone();
        params["onlyNew"] = json!(only_new);
        let refused = save(&mut shell, "moja", params).expect_err("unknown");
        assert_eq!(refused.code, "drawing_base_unknown", "{refused:?}");
        assert_eq!(names_in_assets(&fs), Vec::<String>::new());
    }
    save(
        &mut shell,
        "moja",
        json!({ "path": DRAWING, "onlyNew": true }),
    )
    .expect("asked to be saved as it is");
    assert_eq!(ids(&file(&fs, DRAWING).expect("made")), ["moja"]);
}

#[test]
fn a_scene_saved_again_is_the_same_file_and_a_backdrop_taken_off_is_gone() {
    let (_, mut shell) = shell_with(&[]);
    // As the board has them: it does not read again what the save made of its elements.
    let mut scene = json!({
        "path": DRAWING, "width": 200.0, "height": 100.0,
        "paperPattern": "isometric", "paperSpacing": 24.0,
        "backdropPath": "assets/Łąka.png", "backdropOpacity": 0.5,
        "elements": [
            { "id": "strzałka", "kind": "arrow", "x": 1.0, "y": 2.0, "width": 30.333, "height": 40.0,
              "points": [], "strokeColor": "#112233", "strokeWidth": 2.0, "groupId": "grp-1" },
            { "id": "napis", "kind": "text", "x": 1.0, "y": 2.0, "width": 3.0, "height": 4.0,
              "points": [], "strokeColor": "#112233", "strokeWidth": 3.0, "text": "Źdźbło" },
            { "id": "kreska", "kind": "freedraw", "x": 0.0, "y": 0.0, "width": 9.0, "height": 9.0,
              "points": [{ "x": 0.123, "y": 0.0, "pressure": 0.7331 }, { "x": 9.0, "y": 9.0 }],
              "strokeColor": "#112233", "strokeWidth": 2.0, "opacity": 40, "highlighter": true },
        ],
    });
    let first = shell
        .handle_rpc("drawing.save", scene.clone())
        .expect("saved");
    let again = shell
        .handle_rpc("drawing.save", scene.clone())
        .expect("again");
    assert_eq!(again["hash"], first["hash"]);
    let read = on_the_board(&mut shell, DRAWING);
    assert_eq!(read["backdropPath"], "assets/Łąka.png");
    assert_eq!(read["elements"][0]["endArrowhead"], "arrow");

    let bare = scene.as_object_mut().expect("an object");
    bare.remove("backdropPath");
    bare.remove("backdropOpacity");
    bare["elements"][1]["strokeWidth"] = json!(5.0);
    shell.handle_rpc("drawing.save", scene).expect("bare");
    let read = on_the_board(&mut shell, DRAWING);
    assert_eq!(read["backdropPath"], Value::Null);
    assert_eq!(read["backdropOpacity"], Value::Null);
    assert_eq!(read["paperPattern"], "isometric");
    // The board says no size of the letters: they keep theirs.
    assert_eq!(read["elements"][1]["strokeWidth"], 5.0);
    assert_eq!(read["elements"][1]["fontSize"], 18.0);
}

#[test]
fn a_name_keeps_its_polish_letters_in_both_normal_forms() {
    for name in [
        "Zażółć gęślą jaźń",
        "Zaz\u{307}o\u{301}łc\u{301} ge\u{328}s\u{301}la\u{328} jaz\u{301}n\u{301}",
    ] {
        let (fs, mut shell) = shell_with(&[]);
        let saved = save(&mut shell, "moja", json!({ "name": name })).expect(name);
        assert_eq!(saved["path"], "assets/Zażółć-gęślą-jaźń.svg", "{name}");
        assert_eq!(names_in_assets(&fs), ["Zażółć-gęślą-jaźń.svg"], "{name}");
    }
    // A mark without a composed form stays on its letter; one without a letter goes, as that of ❤️.
    let (fs, mut shell) = shell_with(&[]);
    save(
        &mut shell,
        "moja",
        json!({ "name": "\u{301}x\u{30c}❤\u{fe0f} (ł)" }),
    )
    .expect("saved");
    assert_eq!(names_in_assets(&fs), ["x\u{30c}-ł.svg"]);
}

#[test]
fn a_file_with_a_decomposed_name_is_saved_in_place_and_embedded_once() {
    let note = format!("- ![[{DRAWING_NFD}]]\n");
    let (fs, mut shell) = shell_with(&[
        (DRAWING_NFD, &drawn_elsewhere("stary")),
        (NOTE, note.as_bytes()),
    ]);
    let hash = read_hash(&mut shell, DRAWING);
    save(
        &mut shell,
        "moja",
        json!({ "path": DRAWING, "expectedHash": hash, "insertIntoPageId": NOTE }),
    )
    .expect("saved");
    assert_eq!(
        names_in_assets(&fs),
        ["Z\u{307}o\u{301}łw na ła\u{328}ce.svg"]
    );
    assert_eq!(ids(&file(&fs, DRAWING_NFD).expect("there")), ["moja"]);
    assert_eq!(file(&fs, NOTE).as_deref(), Some(note.as_bytes()));
}

/// Two notebooks, each with `assets/` and a note of the same name: a drawing begun in the one that
/// was open before is never written into the one that is open now.
#[test]
fn a_drawing_of_another_notebook_is_not_written_into_the_open_one() {
    let original = drawn_elsewhere("stary");
    let other_drawing = drawn_elsewhere("obcy");
    let (fs, mut shell) = shell_with(&[(DRAWING, &original), (NOTE, NOTE_TEXT.as_bytes())]);
    let hash = read_hash(&mut shell, DRAWING);

    fs.mkdir_p("/drugi/assets");
    let other_existing = format!("/drugi/{DRAWING}");
    let other_new = "/drugi/assets/Nowy żółw.svg";
    let other_note = format!("/drugi/{NOTE}");
    assert!(fs.write_file(&other_existing, &other_drawing, None));
    assert!(fs.write_file(&other_note, "- obcy\n".as_bytes(), None));

    shell
        .handle_rpc("vault.open", json!({ "path": "/drugi" }))
        .expect("open drugi");
    let _ = shell.drain_events();

    let new_save = json!({
        "path": "assets/Nowy żółw.svg",
        "onlyNew": true,
        "insertIntoPageId": NOTE,
        "vaultPath": "/vault",
    });
    let update_save = json!({
        "path": DRAWING,
        "expectedHash": hash,
        "insertIntoPageId": NOTE,
        "vaultPath": "/vault",
    });
    let bare_save = json!({
        "path": DRAWING,
        "vaultPath": "/vault",
    });
    for params in [&new_save, &update_save, &bare_save] {
        let err = save(&mut shell, "moja", params.clone()).expect_err("must refuse other vault");
        assert_eq!(err.code, "other_vault", "{params}: {err:?}");
    }
    assert_eq!(fs.file(other_new), None);
    assert_eq!(
        fs.file(&other_existing).as_deref(),
        Some(other_drawing.as_slice())
    );
    assert_eq!(
        fs.file(&other_note).as_deref(),
        Some(b"- obcy\n".as_slice())
    );
    assert_eq!(file(&fs, DRAWING).as_deref(), Some(original.as_slice()));
    assert_eq!(file(&fs, NOTE).as_deref(), Some(NOTE_TEXT.as_bytes()));
    assert_eq!(shell.drain_events(), []);

    // Its own notebook is open again (however its path is written): the same call writes.
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault/" }))
        .expect("reopen vault");
    let _ = shell.drain_events();
    save(&mut shell, "moja", new_save).expect("new save in matching vault");
    assert_eq!(
        ids(&file(&fs, "assets/Nowy żółw.svg").expect("created")),
        ["moja"]
    );
    save(&mut shell, "zaktualizowany", update_save).expect("update save in matching vault");
    assert_eq!(
        ids(&file(&fs, DRAWING).expect("updated")),
        ["zaktualizowany"]
    );
    assert_eq!(
        fs.file(&other_existing).as_deref(),
        Some(other_drawing.as_slice())
    );
    assert_eq!(fs.file(other_new), None);
    // Omitting vaultPath remains backwards compatible.
    save(
        &mut shell,
        "bez-vault",
        json!({ "path": "assets/Bez.svg", "onlyNew": true }),
    )
    .expect("save without vaultPath");
    assert_eq!(
        ids(&file(&fs, "assets/Bez.svg").expect("created without vaultPath")),
        ["bez-vault"]
    );
}
