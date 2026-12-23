//! `conflicts.list` / `conflicts.resolve` over `brulion-app-io`'s `ConflictResolver`: Markdown
//! 3-way merges over the `History` base it picks, JSON Canvas and drawing (`.svg`,
//! `.excalidraw.md`) merges, and every resolved conflict copy kept in `.trash/`.

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use brulion_app_shell::{
    AppShell, ConflictsListResult, ConflictsResolveResult, ExternalChange, ExternalChangeKind,
    PlatformKind, ShellConfig, ShellEvent, TrashListResult, UiLanguage,
};
use brulion_canvas::read_canvas;
use brulion_drawing::drawingfile::{FileFormat, read_drawing_file, write_drawing_file};
use brulion_drawing::model::{Drawing, Element, StrokePoint};
use brulion_drawing::svgwrite::{SvgOptions, to_svg};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const VAULT: &str = "/vault";
const STAMP: &str = "sync-conflict-20261214-101500-ABCDEFG";

fn abs(rel: &str) -> String {
    format!("{VAULT}/{rel}")
}

fn write_mem(fs: &MemFs, path: &str, bytes: &[u8]) {
    if let Some(parent) = path.rfind('/').filter(|&i| i > 0).map(|i| &path[..i]) {
        fs.create_dir_all(parent);
    }
    let mut w = fs.create_truncate(path).expect("create_truncate");
    w.write_all(bytes).expect("write_all");
    w.sync().expect("sync");
}

fn read_mem(fs: &MemFs, path: &str) -> Option<Vec<u8>> {
    fs.read(path, 16 * 1024 * 1024).ok().flatten()
}

fn read_mem_text(fs: &MemFs, path: &str) -> String {
    String::from_utf8(read_mem(fs, path).unwrap_or_else(|| panic!("{path} missing"))).expect("utf8")
}

/// A shell over a notebook holding `files` (vault-relative paths).
fn open_shell(files: &[(&str, &[u8])]) -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.create_dir_all(VAULT);
    for (rel, bytes) in files {
        write_mem(&fs, &abs(rel), bytes);
    }
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 14).at(10, 30, 0, 0),
        1_797_244_200_000,
    ));
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            time_zone: TimeZone::UTC,
            vault_path: Some(VAULT.to_string()),
            ..ShellConfig::default()
        },
    );
    shell
        .handle_rpc("vault.open", json!({ "path": VAULT }))
        .expect("vault.open");
    let _ = shell.drain_events();
    (shell, fs)
}

/// Another program rewrites `rel`: the notebook keeps the replaced version in its History.
fn edit_outside(shell: &mut AppShell, fs: &MemFs, rel: &str, bytes: &[u8]) {
    write_mem(fs, &abs(rel), bytes);
    shell
        .apply_external_changes(&[ExternalChange::new(ExternalChangeKind::Modified, rel)])
        .expect("apply_external_changes");
}

/// Sync drops a conflict copy into the notebook.
fn add_copy(shell: &mut AppShell, fs: &MemFs, rel: &str, bytes: &[u8]) {
    write_mem(fs, &abs(rel), bytes);
    shell
        .apply_external_changes(&[ExternalChange::new(ExternalChangeKind::Created, rel)])
        .expect("apply_external_changes");
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let value = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method}: {e}"));
    serde_json::from_value(value).unwrap_or_else(|e| panic!("{method}: {e}"))
}

fn resolve(shell: &mut AppShell, copy: &str, choice: &str) -> ConflictsResolveResult {
    rpc(
        shell,
        "conflicts.resolve",
        json!({ "conflictId": copy, "choice": choice }),
    )
}

/// The resolved copy is gone from its place but kept, byte for byte, in `.trash/`.
fn assert_copy_in_trash(shell: &mut AppShell, fs: &MemFs, copy: &str, bytes: &[u8]) {
    assert!(
        fs.metadata(&abs(copy)).is_none(),
        "{copy} must leave its place"
    );
    let trash: TrashListResult = rpc(shell, "trash.list", json!({}));
    let item = trash
        .items
        .iter()
        .find(|item| item.original_path == copy)
        .unwrap_or_else(|| panic!("{copy} must be in the trash: {:?}", trash.items));
    assert!(item.trash_path.starts_with(".trash/"), "{item:?}");
    assert_eq!(
        read_mem(fs, &abs(&item.trash_path)).as_deref(),
        Some(bytes),
        "the trashed copy keeps its content"
    );
}

fn line(id: &str, row: u32) -> Element {
    let y = 40.0 + 50.0 * f64::from(row);
    let point = |x: f64, y: f64| StrokePoint {
        x,
        y,
        pressure: 0.5,
    };
    Element {
        id: id.to_owned(),
        points: vec![point(100.0, y), point(200.0, y + 8.0), point(300.0, y)],
        ..Element::default()
    }
}

fn svg_drawing(ids: &[&str]) -> Vec<u8> {
    let mut d = Drawing::default();
    for (row, id) in (0u32..).zip(ids) {
        d.strokes.push(line(id, row));
    }
    to_svg(&d, &SvgOptions::default())
}

fn stroke_ids(bytes: &[u8]) -> BTreeSet<String> {
    let file = read_drawing_file(bytes).expect("a drawing file");
    file.drawing.strokes.into_iter().map(|s| s.id).collect()
}

fn set(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|s| (*s).to_owned()).collect()
}

fn drawing_fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/data/drawing")
        .join(name);
    fs::read(&path).unwrap_or_else(|e| panic!("missing fixture {}: {e}", path.display()))
}

// ---- Markdown ----------------------------------------------------------------------------------

#[test]
fn markdown_both_merges_over_the_history_base_and_trashes_the_copy() {
    let note = "Zakupy ąćęłńóśźż.md";
    let copy = format!("Zakupy ąćęłńóśźż.{STAMP}.md");
    let base = "# Zakupy\n\n- mleko\n- chleb\n- masło\n";
    let mine = "# Zakupy\n\n- mleko\n- chleb\n- masło\n- jajka żółte\n";
    let theirs = "# Zakupy\n\n- mleko\n- chleb razowy, źdźbło\n- masło\n";

    let (mut shell, fs) = open_shell(&[(note, base.as_bytes())]);
    edit_outside(&mut shell, &fs, note, mine.as_bytes());
    add_copy(&mut shell, &fs, &copy, theirs.as_bytes());

    let listed: ConflictsListResult = rpc(&mut shell, "conflicts.list", json!({}));
    assert_eq!(listed.conflicts.len(), 1);
    let entry = &listed.conflicts[0];
    assert_eq!(entry.id, copy);
    assert_eq!(entry.path, note);
    assert_eq!(entry.local_content, mine);
    assert_eq!(entry.remote_content, theirs);
    assert_eq!(
        entry.base_content.as_deref(),
        Some(base),
        "the History version both devices had is the base"
    );

    let resolved = resolve(&mut shell, &copy, "both");
    assert!(resolved.resolved);
    assert_eq!(resolved.remaining, 0);
    assert_eq!(
        read_mem_text(&fs, &abs(note)),
        "# Zakupy\n\n- mleko\n- chleb razowy, źdźbło\n- masło\n- jajka żółte\n",
        "a clean 3-way merge over the base, not both versions glued together"
    );
    assert_copy_in_trash(&mut shell, &fs, &copy, theirs.as_bytes());
}

#[test]
fn markdown_both_without_a_base_keeps_both_versions_and_trashes_the_copy() {
    let note = "Dziennik łąki.md";
    let copy = format!("Dziennik łąki.{STAMP}.md");
    let mine = "Pszczoły na koniczynie.\n";
    let theirs = "Żuraw nad stawem.\n";
    let (mut shell, fs) = open_shell(&[(note, mine.as_bytes())]);
    add_copy(&mut shell, &fs, &copy, theirs.as_bytes());

    assert!(resolve(&mut shell, &copy, "both").resolved);
    let merged = read_mem_text(&fs, &abs(note));
    assert!(merged.contains("Pszczoły na koniczynie."), "{merged}");
    assert!(merged.contains("Żuraw nad stawem."), "{merged}");
    assert_copy_in_trash(&mut shell, &fs, &copy, theirs.as_bytes());
}

#[test]
fn markdown_both_gives_one_frontmatter_with_the_properties_of_both() {
    let note = "Remont łazienki.md";
    let copy = format!("Remont łazienki.{STAMP}.md");
    let mine = "\u{feff}---\r\ntags: [dom]\r\nstatus: otwarte\r\n---\r\n\r\nKupić farbę.\r\n";
    let theirs =
        "---\ntags: [remont]\nstatus: w toku\ntermin: 2027-01-10\n---\n\nZadzwonić do płytkarza.\n";
    let (mut shell, fs) = open_shell(&[(note, mine.as_bytes())]);
    add_copy(&mut shell, &fs, &copy, theirs.as_bytes());

    assert!(resolve(&mut shell, &copy, "both").resolved);
    assert_eq!(
        read_mem_text(&fs, &abs(note)),
        concat!(
            "\u{feff}---\r\ntags: [dom, remont]\r\nstatus: otwarte\r\ntermin: 2027-01-10\r\n---\r\n",
            "\r\nKupić farbę.\r\n",
            "\r\n---\r\n\r\n```yaml\r\nstatus: w toku\r\n```\r\n",
            "\nZadzwonić do płytkarza.\n",
        ),
        "one frontmatter, the other status readable, each text with its own line ends"
    );
    assert_copy_in_trash(&mut shell, &fs, &copy, theirs.as_bytes());
    let page = shell
        .handle_rpc("page.read", json!({ "pageId": note }))
        .expect("page.read");
    assert_eq!(page["tags"], json!(["dom", "remont"]), "{page}");
}

/// The resolver reads both files as text, with U+FFFD for what is not UTF-8.
#[test]
fn a_version_that_is_not_utf8_is_never_written_back_decoded() {
    let note = "Żółw.md";
    let copy = format!("Żółw.{STAMP}.md");
    let cp1250: &[u8] = b"\xaf\xf3\xb3w \x9cpi.\r\n";
    let utf8 = "Żółw śpi pod łopianem.\n".as_bytes();
    for (mine, theirs) in [(utf8, cp1250), (cp1250, utf8)] {
        let (mut shell, fs) = open_shell(&[(note, mine)]);
        add_copy(&mut shell, &fs, &copy, theirs);

        let refused = shell
            .handle_rpc(
                "conflicts.resolve",
                json!({ "conflictId": copy, "choice": "both" }),
            )
            .expect_err("both");
        assert_eq!(refused.code, "invalid_params", "{refused:?}");
        assert_eq!(read_mem(&fs, &abs(note)).as_deref(), Some(mine));
        assert_eq!(read_mem(&fs, &abs(&copy)).as_deref(), Some(theirs));

        assert!(resolve(&mut shell, &copy, "remote").resolved);
        assert_eq!(read_mem(&fs, &abs(note)).as_deref(), Some(theirs));
        assert_copy_in_trash(&mut shell, &fs, &copy, theirs);
    }
}

#[test]
fn markdown_remote_and_merged_choices_trash_the_copy() {
    let note = "Plan ćwiczeń.md";
    let copy = format!("Plan ćwiczeń.{STAMP}.md");
    let (mut shell, fs) = open_shell(&[(note, "poniedziałek\n".as_bytes())]);
    add_copy(&mut shell, &fs, &copy, "środa\n".as_bytes());
    assert!(resolve(&mut shell, &copy, "remote").resolved);
    assert_eq!(read_mem_text(&fs, &abs(note)), "środa\n");
    assert_copy_in_trash(&mut shell, &fs, &copy, "środa\n".as_bytes());

    let second = "Plan ćwiczeń.sync-conflict-20261214-111500-HIJKLMN.md";
    add_copy(&mut shell, &fs, second, "piątek\n".as_bytes());
    let resolved: ConflictsResolveResult = rpc(
        &mut shell,
        "conflicts.resolve",
        json!({ "conflictId": second, "choice": "merged", "mergedContent": "środa i piątek\n" }),
    );
    assert!(resolved.resolved);
    assert_eq!(read_mem_text(&fs, &abs(note)), "środa i piątek\n");
    assert_copy_in_trash(&mut shell, &fs, second, "piątek\n".as_bytes());
}

// ---- JSON Canvas -------------------------------------------------------------------------------

fn canvas_text(nodes: &[(&str, &str)]) -> String {
    let lines: Vec<String> = nodes
        .iter()
        .enumerate()
        .map(|(i, (id, text))| {
            format!(
                "\t\t{{\"id\":\"{id}\",\"type\":\"text\",\"text\":\"{text}\",\"x\":{},\"y\":0,\"width\":200,\"height\":80}}",
                i * 260
            )
        })
        .collect();
    format!(
        "{{\n\t\"nodes\":[\n{}\n\t],\n\t\"edges\":[]\n}}\n",
        lines.join(",\n")
    )
}

fn node_texts(text: &str) -> BTreeSet<String> {
    let canvas = read_canvas(text).expect("a JSON Canvas");
    canvas.nodes.iter().map(|n| n.id.clone()).collect()
}

#[test]
fn canvas_both_merges_nodes_honouring_the_history_base_and_trashes_the_copy() {
    let board = "Tablica ąćęłńóśźż.canvas";
    let copy = format!("Tablica ąćęłńóśźż.{STAMP}.canvas");
    let base = canvas_text(&[("n1", "Raz"), ("n2", "Dwa"), ("n5", "Pięć")]);
    // Here: a new node n3. There: n2 deleted, a new node n4.
    let mine = canvas_text(&[("n1", "Raz"), ("n2", "Dwa"), ("n5", "Pięć"), ("n3", "Trzy")]);
    let theirs = canvas_text(&[("n1", "Raz"), ("n5", "Pięć"), ("n4", "Cztery żółw")]);

    let (mut shell, fs) = open_shell(&[(board, base.as_bytes())]);
    edit_outside(&mut shell, &fs, board, mine.as_bytes());
    add_copy(&mut shell, &fs, &copy, theirs.as_bytes());

    let listed: ConflictsListResult = rpc(&mut shell, "conflicts.list", json!({}));
    assert_eq!(listed.conflicts.len(), 1);
    assert_eq!(listed.conflicts[0].path, board);
    assert_eq!(listed.conflicts[0].base_content.as_deref(), Some(&*base));

    assert!(resolve(&mut shell, &copy, "both").resolved);
    let merged = read_mem_text(&fs, &abs(board));
    assert_eq!(
        node_texts(&merged),
        set(&["n1", "n3", "n4", "n5"]),
        "both sides' new nodes, and n2 stays deleted as the base shows: {merged}"
    );
    assert!(merged.contains("Cztery żółw"), "{merged}");
    assert_copy_in_trash(&mut shell, &fs, &copy, theirs.as_bytes());
}

#[test]
fn canvas_merged_choice_refuses_text_that_is_no_canvas_and_keeps_both_files() {
    let board = "Mapa myśli.canvas";
    let copy = format!("Mapa myśli.{STAMP}.canvas");
    let mine = canvas_text(&[("n1", "Raz")]);
    let theirs = canvas_text(&[("n1", "Raz"), ("n2", "Dwa")]);
    let (mut shell, fs) = open_shell(&[(board, mine.as_bytes())]);
    add_copy(&mut shell, &fs, &copy, theirs.as_bytes());

    let refused = shell.handle_rpc(
        "conflicts.resolve",
        json!({ "conflictId": copy, "choice": "merged", "mergedContent": "zażółć <<<" }),
    );
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(read_mem_text(&fs, &abs(board)), mine);
    assert_eq!(read_mem_text(&fs, &abs(&copy)), theirs);
}

// ---- Drawings ----------------------------------------------------------------------------------

#[test]
fn svg_drawing_both_unions_the_strokes_and_trashes_the_copy() {
    let sketch = "assets/Szkic ćwiczeń.svg";
    let copy = format!("assets/Szkic ćwiczeń.{STAMP}.svg");
    let mine = svg_drawing(&["a", "b"]);
    let theirs = svg_drawing(&["a", "c-ż"]);
    let (mut shell, fs) = open_shell(&[(sketch, &mine)]);
    add_copy(&mut shell, &fs, &copy, &theirs);

    let listed: ConflictsListResult = rpc(&mut shell, "conflicts.list", json!({}));
    assert_eq!(listed.conflicts.len(), 1);
    assert_eq!(listed.conflicts[0].path, sketch);

    assert!(resolve(&mut shell, &copy, "both").resolved);
    let merged = read_mem(&fs, &abs(sketch)).expect("the sketch");
    assert_eq!(stroke_ids(&merged), set(&["a", "b", "c-ż"]));
    assert_copy_in_trash(&mut shell, &fs, &copy, &theirs);
}

#[test]
fn svg_drawing_remote_and_local_choices_trash_the_copy() {
    let sketch = "Rysunki/Łódź.svg";
    let copy = format!("Rysunki/Łódź.{STAMP}.svg");
    let mine = svg_drawing(&["a"]);
    let theirs = svg_drawing(&["b"]);
    let (mut shell, fs) = open_shell(&[(sketch, &mine)]);
    add_copy(&mut shell, &fs, &copy, &theirs);
    assert!(resolve(&mut shell, &copy, "remote").resolved);
    assert_eq!(read_mem(&fs, &abs(sketch)).as_deref(), Some(&*theirs));
    assert_copy_in_trash(&mut shell, &fs, &copy, &theirs);

    let second = "Rysunki/Łódź.sync-conflict-20261214-111500-HIJKLMN.svg";
    let other = svg_drawing(&["z"]);
    add_copy(&mut shell, &fs, second, &other);
    assert!(resolve(&mut shell, second, "local").resolved);
    assert_eq!(read_mem(&fs, &abs(sketch)).as_deref(), Some(&*theirs));
    assert_copy_in_trash(&mut shell, &fs, second, &other);
}

#[test]
fn excalidraw_markdown_both_merges_the_strokes_keeping_the_notes() {
    let original = "Excalidraw/Szkic ogrodu łąka.excalidraw.md";
    let copy = format!("Excalidraw/Szkic ogrodu łąka.excalidraw.{STAMP}.md");
    let fixture = drawing_fixture("obsidian_freedraw.excalidraw.md");
    let file = read_drawing_file(&fixture).expect("the fixture");
    let before = stroke_ids(&fixture);
    let mut mine = file.drawing.clone();
    mine.strokes.push(line("tutaj", 3));
    let mut theirs = file.drawing.clone();
    theirs.strokes.push(line("tam-ż", 5));
    let now = 1_797_244_200_000;
    let ours_bytes = write_drawing_file(&file, &mine, now, &SvgOptions::default());
    let theirs_bytes = write_drawing_file(&file, &theirs, now, &SvgOptions::default());

    let (mut shell, fs) = open_shell(&[(original, &ours_bytes)]);
    add_copy(&mut shell, &fs, &copy, &theirs_bytes);

    assert!(resolve(&mut shell, &copy, "both").resolved);
    let merged = read_mem(&fs, &abs(original)).expect("the drawing");
    let back = read_drawing_file(&merged).expect("still a drawing");
    assert_eq!(back.format, FileFormat::ExcalidrawMarkdown);
    let ids = stroke_ids(&merged);
    assert!(ids.is_superset(&before), "{ids:?}");
    assert!(ids.contains("tutaj") && ids.contains("tam-ż"), "{ids:?}");
    let text = String::from_utf8(merged).expect("utf8");
    assert!(
        text.contains("Notatka z tyłu: Zażółć gęślą jaźń"),
        "the notes around the scene stay"
    );
    assert_copy_in_trash(&mut shell, &fs, &copy, &theirs_bytes);
}

#[test]
fn excalidraw_markdown_both_with_different_notes_merges_the_strokes_and_keeps_the_copy() {
    let original = "Excalidraw/Notatki ćmy.excalidraw.md";
    let copy = format!("Excalidraw/Notatki ćmy.excalidraw.{STAMP}.md");
    let fixture = drawing_fixture("obsidian_freedraw.excalidraw.md");
    let file = read_drawing_file(&fixture).expect("the fixture");
    let mut mine = file.drawing.clone();
    mine.strokes.push(line("tutaj", 3));
    let mut theirs = file.drawing.clone();
    theirs.strokes.push(line("tam-ż", 5));
    let now = 1_797_244_200_000;
    let ours_bytes = write_drawing_file(&file, &mine, now, &SvgOptions::default());
    let theirs_bytes = String::from_utf8(write_drawing_file(
        &file,
        &theirs,
        now,
        &SvgOptions::default(),
    ))
    .expect("utf8")
    .replace(
        "Notatka z tyłu: Zażółć gęślą jaźń",
        "Notatka z tyłu: WAŻNE zmiany z laptopa, ąę",
    )
    .into_bytes();

    let (mut shell, fs) = open_shell(&[(original, &ours_bytes)]);
    add_copy(&mut shell, &fs, &copy, &theirs_bytes);

    let result = resolve(&mut shell, &copy, "both");
    assert!(!result.resolved, "the copy's own notes are still to decide");
    assert_eq!(result.remaining, 1);
    let merged = read_mem(&fs, &abs(original)).expect("the drawing");
    let ids = stroke_ids(&merged);
    assert!(ids.contains("tutaj") && ids.contains("tam-ż"), "{ids:?}");
    assert_eq!(
        read_mem(&fs, &abs(&copy)).as_deref(),
        Some(&*theirs_bytes),
        "the copy with its different notes stays where it was"
    );

    assert!(resolve(&mut shell, &copy, "local").resolved);
    assert_copy_in_trash(&mut shell, &fs, &copy, &theirs_bytes);
}

// ---- announced when they appear --------------------------------------------------------------------

/// The conflict counts the shell announced since the last look.
fn announced(shell: &mut AppShell) -> Vec<usize> {
    shell
        .drain_events()
        .into_iter()
        .filter_map(|event| match event {
            ShellEvent::SyncStatus { status } => Some(status.conflict_count),
            _ => None,
        })
        .collect()
}

#[test]
fn a_conflict_copy_that_appears_changes_or_goes_is_announced_and_no_other_change_is() {
    let note = "Dziennik łąki.md";
    let copy = format!("Dziennik łąki.{STAMP}.md");
    let (mut shell, fs) = open_shell(&[
        (note, "Pszczoły.\n".as_bytes()),
        ("Inne.md", "Nic.\n".as_bytes()),
    ]);

    edit_outside(&mut shell, &fs, "Inne.md", "Nadal nic.\n".as_bytes());
    assert_eq!(announced(&mut shell), [0; 0], "a note without a conflict");

    add_copy(&mut shell, &fs, &copy, "Żuraw.\n".as_bytes());
    assert_eq!(announced(&mut shell), [1], "Syncthing wrote a copy");
    edit_outside(&mut shell, &fs, "Inne.md", "Dalej nic.\n".as_bytes());
    assert_eq!(
        announced(&mut shell),
        [0; 0],
        "a note beside an open conflict"
    );
    edit_outside(&mut shell, &fs, note, "Pszczoły i trzmiele.\n".as_bytes());
    assert_eq!(announced(&mut shell), [1], "the note in conflict changed");

    // Syncthing itself renames the note away and puts the other version in its place.
    let second = "Inne.sync-conflict-20261214-111500-HIJKLMN.md";
    assert!(fs.rename(&abs("Inne.md"), &abs(second)));
    write_mem(&fs, &abs("Inne.md"), "Coś.\n".as_bytes());
    shell
        .apply_external_changes(&[
            ExternalChange::renamed("Inne.md", second),
            ExternalChange::new(ExternalChangeKind::Created, "Inne.md"),
        ])
        .expect("apply_external_changes");
    assert_eq!(announced(&mut shell), [2]);

    // Resolved on another device: the copies go.
    assert!(fs.remove_file(&abs(&copy)) && fs.remove_file(&abs(second)));
    shell
        .apply_external_changes(&[
            ExternalChange::new(ExternalChangeKind::Removed, copy.as_str()),
            ExternalChange::new(ExternalChangeKind::Removed, second),
        ])
        .expect("apply_external_changes");
    assert_eq!(announced(&mut shell), [0]);

    // The copies of the settings and of a shared comment are conflicts too.
    for path in [
        ".brulion/config.sync-conflict-20261214-101500-ABCDEFG.json",
        ".brulion/comments/c1.sync-conflict-20261214-101500-ABCDEFG.md",
    ] {
        write_mem(&fs, &abs(path), b"{}");
        shell
            .apply_external_changes(&[ExternalChange::new(ExternalChangeKind::Created, path)])
            .expect("apply_external_changes");
        assert_eq!(announced(&mut shell), [1], "{path}");
        assert!(fs.remove_file(&abs(path)));
        shell
            .apply_external_changes(&[ExternalChange::new(ExternalChangeKind::Removed, path)])
            .expect("apply_external_changes");
        assert_eq!(announced(&mut shell), [0], "{path} removed");
    }
}

/// A host without named paths (the browser, Android) loads the notebook again.
#[test]
fn a_notebook_loaded_again_announces_its_conflicts() {
    let (mut shell, fs) = open_shell(&[("Plan.md", "a\n".as_bytes())]);
    shell.apply_external_changes(&[]).expect("loaded again");
    assert_eq!(announced(&mut shell), [0; 0], "none before, none now");
    write_mem(&fs, &abs(&format!("Plan.{STAMP}.md")), "ż\n".as_bytes());
    shell.apply_external_changes(&[]).expect("loaded again");
    assert_eq!(announced(&mut shell), [1]);
    assert!(fs.remove_file(&abs(&format!("Plan.{STAMP}.md"))));
    shell.apply_external_changes(&[]).expect("loaded again");
    assert_eq!(announced(&mut shell), [0]);
}

/// The app's own writes: a note in conflict changed here is told once, another note never — the
/// list of conflicts is read again only when it is another one.
#[test]
fn an_own_write_is_announced_only_when_it_touches_a_conflict() {
    let note = "Projekty/Dom.md";
    let copy = format!("Projekty/Dom.{STAMP}.md");
    let (mut shell, fs) = open_shell(&[
        (note, "Dach kot.\n".as_bytes()),
        ("Inne.md", "Nic, kot.\n".as_bytes()),
    ]);
    let write = |shell: &mut AppShell, page: &str, content: &str| {
        let _: Value = rpc(
            shell,
            "page.write",
            json!({ "pageId": page, "content": content }),
        );
    };
    write(&mut shell, note, "Dach, kot.\n");
    assert_eq!(announced(&mut shell), [0; 0], "no conflict yet");
    add_copy(&mut shell, &fs, &copy, "Okna, kot.\n".as_bytes());
    assert_eq!(announced(&mut shell), [1]);

    write(&mut shell, "Inne.md", "Nadal nic, kot.\n");
    let _: Value = rpc(&mut shell, "conflicts.list", json!({}));
    let _: Value = rpc(&mut shell, "tree.list", json!({}));
    assert_eq!(announced(&mut shell), [0; 0], "another note, and reading");
    write(&mut shell, note, "Dach i okna, kot.\n");
    assert_eq!(announced(&mut shell), [1], "the note in conflict");
    let _: Value = rpc(&mut shell, "tree.list", json!({}));
    assert_eq!(announced(&mut shell), [0; 0], "told once");
    let _: Value = rpc(
        &mut shell,
        "replace.apply",
        json!({ "find": "kot", "replace": "pies" }),
    );
    assert_eq!(announced(&mut shell), [1], "a replace over both notes");

    // The copy deleted as a page, and brought back from the trash.
    let _: Value = rpc(&mut shell, "page.delete", json!({ "pageId": copy }));
    assert_eq!(announced(&mut shell), [0], "the copy deleted here");
    let trash: TrashListResult = rpc(&mut shell, "trash.list", json!({}));
    let _: Value = rpc(
        &mut shell,
        "trash.restore",
        json!({ "trashPath": trash.items[0].trash_path }),
    );
    assert_eq!(announced(&mut shell), [1], "and restored");

    // A decision tells the new count itself, once.
    assert!(resolve(&mut shell, &copy, "local").resolved);
    assert_eq!(announced(&mut shell), [0]);
}
