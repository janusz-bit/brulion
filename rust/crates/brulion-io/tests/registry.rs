//! The built-in importers' registry and format detection (`tst_io_import.cpp`: `registry`,
//! `detect`; `tst_io_import_csv.cpp`: `detection`).

mod imp;

use brulion_io::InputFile;
use brulion_io::importer::run_import;
use brulion_io::importers::builtin_registry;
use imp::*;
use serde_json::json;

fn keep_json() -> Vec<u8> {
    json!({
        "title": "Zakupy",
        "textContent": "mleko",
        "userEditedTimestampUsec": 1_760_000_000_000_000.0,
    })
    .to_string()
    .into_bytes()
}

#[test]
fn registry() {
    let reg = builtin_registry();
    let mut ids: Vec<&str> = Vec::new();
    for i in reg.importers() {
        ids.push(i.id());
        assert!(!i.name().is_empty(), "{}", i.id());
        assert!(!i.file_types().is_empty(), "{}", i.id());
        assert_eq!(i.detect(&[]), 0, "{}", i.id());
        // Every importer survives empty input.
        assert!(
            run_import(i.as_ref(), &[], &options("")).files.is_empty(),
            "{}",
            i.id()
        );
    }
    assert_eq!(
        ids,
        [
            "obsidian",
            "logseq",
            "notion",
            "evernote",
            "keep",
            "onenote",
            "applenotes",
            "mstodo",
            "todoist",
            "joplin",
            "simplenote",
            "roam",
            "trilium",
            "bear",
            "airtable",
            "markdown",
            "html",
            "csv",
            "ics",
        ]
    );
    assert_eq!(reg.by_id("keep").unwrap().name(), "Google Keep");
    assert!(reg.by_id("nope").is_none());
}

#[test]
fn detect() {
    let rows: [(&str, Vec<InputFile>, &str); 27] = [
        (
            "obsidian",
            vec![text("V/.obsidian/app.json", "{}"), text("V/a.md", "x")],
            "obsidian",
        ),
        (
            "obsidian zip",
            vec![zip(
                "vault.zip",
                &[
                    entry(".obsidian/app.json", b"{}"),
                    entry("Notatka.md", b"x"),
                ],
            )],
            "obsidian",
        ),
        (
            "logseq",
            vec![text("logseq/config.edn", "{}"), text("pages/a.md", "- x")],
            "logseq",
        ),
        (
            "logseq folders",
            vec![
                text("g/journals/2026_10_14.md", "- x"),
                text("g/pages/a.md", "- y"),
            ],
            "logseq",
        ),
        (
            "notion",
            vec![zip(
                "Export.zip",
                &[entry("Plan 0123456789abcdef0123456789abcdef.md", b"# Plan")],
            )],
            "notion",
        ),
        (
            "evernote",
            vec![text("Moje notatki.enex", "<en-export/>")],
            "evernote",
        ),
        (
            "keep",
            vec![bytes("Takeout/Keep/Zakupy.json", &keep_json())],
            "keep",
        ),
        (
            "mstodo graph explorer",
            vec![text(
                "response.json",
                r#"{"@odata.context": "https://graph.microsoft.com/v1.0/$metadata#users('x')/todo/lists(tasks())", "value": [{"displayName": "Zadania", "tasks": []}]}"#,
            )],
            "mstodo",
        ),
        (
            "mstodo bundle",
            vec![text(
                "Microsoft To Do.json",
                r#"{"brulion": "mstodo-export", "version": 1, "lists": []}"#,
            )],
            "mstodo",
        ),
        (
            "mstodo tasks",
            vec![text(
                "Zakupy.json",
                r#"{"value": [{"title": "Chleb", "status": "notStarted", "importance": "normal"}]}"#,
            )],
            "mstodo",
        ),
        (
            "mstodo zip",
            vec![zip(
                "To Do.zip",
                &[entry(
                    "listy.json",
                    br#"{"brulion": "mstodo-export", "lists": []}"#,
                )],
            )],
            "mstodo",
        ),
        // Other JSON is not To Do's: a Graph answer about something else, a vault with a tasks.json.
        (
            "graph mail is not mstodo",
            vec![text(
                "mail.json",
                r#"{"@odata.context": "https://graph.microsoft.com/v1.0/$metadata#users('x')/messages", "value": [{"subject": "x"}]}"#,
            )],
            "",
        ),
        (
            "obsidian with tasks.json",
            vec![
                text("V/.obsidian/app.json", "{}"),
                text("V/a.md", "x"),
                text(
                    "V/dane/tasks.json",
                    r#"{"value": [{"title": "x", "status": "notStarted"}]}"#,
                ),
            ],
            "obsidian",
        ),
        (
            "joplin",
            vec![text(
                "0123456789abcdef0123456789abcdef.md",
                "Tytuł\n\nTreść\n\nid: 0123456789abcdef0123456789abcdef\ntype_: 1",
            )],
            "joplin",
        ),
        (
            "simplenote",
            vec![text("source/notes.json", r#"{"activeNotes": []}"#)],
            "simplenote",
        ),
        (
            "roam",
            vec![text("graph.json", r#"[{"title": "A", "children": []}]"#)],
            "roam",
        ),
        (
            "bear",
            vec![text("Notatka.textbundle/text.md", "# x")],
            "bear",
        ),
        (
            "markdown",
            vec![text("a.md", "x"), text("b.txt", "y")],
            "markdown",
        ),
        ("html", vec![text("a.html", "<p>x</p>")], "html"),
        (
            "ics",
            vec![text("kalendarz.ics", "BEGIN:VCALENDAR\nEND:VCALENDAR")],
            "ics",
        ),
        (
            "ics by content",
            vec![text("export", "BEGIN:VCALENDAR\nEND:VCALENDAR")],
            "ics",
        ),
        // A vault or a notes folder that merely contains a calendar or an Evernote export is still
        // a vault / notes folder (the other file is imported as an attachment).
        (
            "obsidian with ics attachment",
            vec![
                text("V/.obsidian/app.json", "{}"),
                text("V/a.md", "x"),
                text("V/zał/spotkanie.ics", "BEGIN:VCALENDAR\nEND:VCALENDAR"),
            ],
            "obsidian",
        ),
        (
            "markdown with enex backup",
            vec![
                text("a.md", "x"),
                text("b.md", "y"),
                text("stare/kopia.enex", "<en-export/>"),
            ],
            "markdown",
        ),
        (
            "notion with ics attachment",
            vec![
                text("Plan 0123456789abcdef0123456789abcdef.md", "# Plan"),
                text(
                    "Plan 0123456789abcdef0123456789abcdef/termin.ics",
                    "BEGIN:VCALENDAR",
                ),
            ],
            "notion",
        ),
        (
            "several calendars",
            vec![
                text("a.ics", "BEGIN:VCALENDAR"),
                text("b.ics", "BEGIN:VCALENDAR"),
            ],
            "ics",
        ),
        ("nothing", vec![bytes("foto.png", b"\x89PNG")], ""),
        ("empty", Vec::new(), ""),
    ];
    let reg = builtin_registry();
    for (name, files, expected) in rows {
        let got = reg.detect_importer(&files, false).map_or("", |i| i.id());
        assert_eq!(got, expected, "{name}");
    }
}

#[test]
fn csv_detection() {
    const BOOKS: &str = "Tytuł,Autor,Rok,Cena,Przeczytana,Gatunki,Data zakupu\n\
Pan Tadeusz,Adam Mickiewicz,1834,\"29,99\",tak,\"epopeja, klasyka\",2026-03-15\n\
Lalka,Bolesław Prus,1890,\"34,50\",nie,\"powieść, klasyka\",15.04.2026\n\
Quo vadis,Henryk Sienkiewicz,1896,\"19,90\",tak,\"powieść, historyczna\",20 listopada 2025\n";
    let rows: [(&str, Vec<InputFile>, &str); 6] = [
        ("plain csv", vec![text("a.csv", BOOKS)], "csv"),
        ("tsv", vec![text("a.tsv", "a\tb\n1\t2\n")], "csv"),
        (
            "todoist",
            vec![text(
                "Dom.csv",
                "TYPE,CONTENT,PRIORITY,INDENT\ntask,x,4,1\n",
            )],
            "todoist",
        ),
        (
            "airtable view name",
            vec![text("Zadania-Grid view.csv", "Nazwa\nx\n")],
            "airtable",
        ),
        (
            "notion database",
            vec![
                text("Zadania 0123456789abcdef0123456789abcdef.csv", BOOKS),
                text("Zadania 0123456789abcdef0123456789abcdef.md", "# x"),
            ],
            "notion",
        ),
        (
            "csv in a vault",
            vec![
                text("dane.csv", BOOKS),
                text("a.md", "x"),
                text("b.md", "y"),
            ],
            "markdown",
        ),
    ];
    let reg = builtin_registry();
    for (name, files, id) in rows {
        assert_eq!(
            reg.detect_importer(&files, false).map(|i| i.id()),
            Some(id),
            "{name}"
        );
    }
}
