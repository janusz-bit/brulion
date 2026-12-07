//! The exporters' framework (`tst_io_export.cpp`'s `momentFormats`, and tests of the helpers of
//! `exportutil` and `exporter` the C++ tests reach through the exporters; the registry and the
//! exporters themselves are part C's).

use std::collections::HashMap;

use brulion_io::FileEntry;
use brulion_io::exporter::{
    ExportInput, ExportResult, ExportedFile, Exporter, ExporterRegistry, WebPictureCopy,
    clean_export_input, prepare_export_input, run_export,
};
use brulion_io::exportutil::{
    block_text, is_uuid, linked_heading, logseq_uuid, mime_for_path, mime_for_picture_format,
    moment_format, section_blocks, web_picture_file_name,
};
use brulion_markdown::{ParsedNote, VaultConfig, parse_note};
use jiff::tz::TimeZone;

struct Named(&'static str);

impl Exporter for Named {
    fn id(&self) -> &str {
        self.0
    }
    fn name(&self) -> String {
        self.0.to_owned()
    }
    fn file_extension(&self) -> String {
        ".txt".to_owned()
    }
    fn run(&self, input: &ExportInput) -> ExportResult {
        ExportResult {
            files: input
                .files
                .iter()
                .map(|f| ExportedFile {
                    name: f.path.clone(),
                    mime: "text/plain".to_owned(),
                    data: f.data.clone(),
                })
                .collect(),
            warnings: Vec::new(),
        }
    }
}

fn note(content: &str) -> ParsedNote {
    parse_note(
        "Notatka.md",
        content,
        &VaultConfig::default(),
        &TimeZone::UTC,
    )
}

#[test]
fn moment_formats() {
    let rows = [
        ("iso", "yyyy-MM-dd", "YYYY-MM-DD"),
        ("polish", "dd.MM.yyyy", "DD.MM.YYYY"),
        ("short year", "d.M.yy", "D.M.YY"),
        ("folders", "yyyy/MM/yyyy-MM-dd", "YYYY/MM/YYYY-MM-DD"),
        ("names", "dddd, d MMMM yyyy", "dddd, D MMMM YYYY"),
        ("literal", "'Dziennik' yyyy", "[Dziennik] YYYY"),
    ];
    for (name, qt, moment) in rows {
        assert_eq!(moment_format(qt), moment, "{name}");
    }
    // An unclosed literal runs to the end; other letters are literals too.
    assert_eq!(moment_format("'abc"), "[abc]");
    assert_eq!(moment_format("yyyy 'r.' w"), "YYYY [r.] [w]");
}

#[test]
fn mime_types() {
    assert_eq!(mime_for_path("a/Zdjęcie.JPG"), "image/jpeg");
    assert_eq!(mime_for_path("Notatka.md"), "text/markdown");
    assert_eq!(mime_for_path("plik.xyz"), "application/octet-stream");
    assert_eq!(
        mime_for_path("bez-rozszerzenia"),
        "application/octet-stream"
    );
    assert_eq!(mime_for_picture_format("PNG"), "image/png");
    assert_eq!(mime_for_picture_format("svg"), "image/svg+xml");
    assert_eq!(mime_for_picture_format("pdf"), "");
    assert_eq!(mime_for_picture_format("../x"), "");
    assert_eq!(mime_for_picture_format(""), "");
}

#[test]
fn uuids() {
    assert!(is_uuid("6523f6a0-1234-4abc-9def-0123456789ab"));
    assert!(is_uuid("6523F6A0-1234-4ABC-9DEF-0123456789AB"));
    assert!(!is_uuid("6523f6a0-1234-4abc-9def-0123456789a"));
    assert!(!is_uuid("abc"));
    assert_eq!(
        logseq_uuid("6523F6A0-1234-4ABC-9DEF-0123456789AB"),
        "6523f6a0-1234-4abc-9def-0123456789ab"
    );
    let derived = logseq_uuid("zadanie-1");
    assert!(is_uuid(&derived));
    assert_eq!(logseq_uuid("zadanie-1"), derived);
    assert_ne!(logseq_uuid("zadanie-2"), derived);
}

#[test]
fn web_picture_file_names() {
    let copy = |format: &str, file_name: &str| WebPictureCopy {
        data: Vec::new(),
        format: format.to_owned(),
        file_name: file_name.to_owned(),
    };
    assert_eq!(web_picture_file_name(&copy("jpg", "kot.jpg")), "kot.jpg");
    assert_eq!(web_picture_file_name(&copy("PNG", "kot")), "kot.png");
    assert_eq!(web_picture_file_name(&copy("png", "")), "picture.png");
    assert_eq!(web_picture_file_name(&copy("", "")), "picture");
    assert_eq!(
        web_picture_file_name(&copy("png", "../../etc/passwd")),
        "passwd.png"
    );
}

#[test]
fn block_text_and_sections() {
    let n = note(
        "# Budżet\n\nPierwszy akapit\ndruga linia\n\n## Zadania\n\n- a\n\n## Koniec\n\ntekst\n\n# Inny\n\nx\n",
    );
    assert_eq!(block_text(&n, -1), "Notatka");
    assert_eq!(block_text(&n, 1000), "Notatka");
    assert_eq!(block_text(&n, 1), "Pierwszy akapit");
    let first = linked_heading(&n, "Budżet").expect("a heading");
    assert_eq!(n.blocks[first].heading_level, 1);
    assert!(linked_heading(&n, "Nie ma").is_none());
    let section = section_blocks(&n, "Budżet");
    // The heading and the roots up to the next heading of the same or a higher level.
    assert_eq!(section.len(), 6);
    assert_eq!(section[0], first);
    assert_eq!(section_blocks(&n, "Zadania").len(), 2);
    assert!(section_blocks(&n, "Nie ma").is_empty());
}

#[test]
fn clean_input_normalises_and_drops() {
    let input = ExportInput {
        files: vec![
            FileEntry::new("../../x.md", "x"),
            FileEntry::new("a\\b.md", "b"),
            FileEntry::new("a/b.md", "dup"),
            FileEntry::new(".trash/old.md", "old"),
            FileEntry::new(".brulion/config.json", "{}"),
            FileEntry::new(".brulion/other.json", "{}"),
            FileEntry::new(
                "Notatka.sync-conflict-20260101-120000-ABCDEFG.md",
                "conflict",
            ),
            FileEntry::new("", "empty"),
            FileEntry::new("Zażółć.md", "z"),
        ],
        ..ExportInput::default()
    };
    let clean = clean_export_input(&input);
    let paths: Vec<&str> = clean.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        ["x.md", "a/b.md", ".brulion/config.json", "Zażółć.md"]
    );
    assert_eq!(clean.files[1].data, b"b");
}

#[test]
fn macros_are_replaced_in_documents_only() {
    let mut texts = HashMap::new();
    texts.insert(
        "{{ext:silownia/rekord Przysiad}}".to_owned(),
        "**100 kg**".to_owned(),
    );
    let mut by_note = HashMap::new();
    by_note.insert("Trening.md".to_owned(), texts);
    let input = ExportInput {
        files: vec![
            FileEntry::new(
                "Trening.md",
                "Rekord: {{ext:silownia/rekord Przysiad}} i {{ext:inne/makro}}\n",
            ),
            FileEntry::new("Inna.md", "{{ext:silownia/rekord Przysiad}}\n"),
        ],
        macro_texts: by_note,
        ..ExportInput::default()
    };
    let html = prepare_export_input("html-site", &input);
    assert_eq!(
        String::from_utf8_lossy(&html.files[0].data),
        "Rekord: **100 kg** i {{ext:inne/makro}}\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&html.files[1].data),
        "{{ext:silownia/rekord Przysiad}}\n"
    );
    // The Markdown exports keep the macro as written.
    let markdown = prepare_export_input("markdown-zip", &input);
    assert_eq!(markdown.files[0].data, input.files[0].data);
}

#[test]
fn registry_and_run() {
    let mut registry = ExporterRegistry::new(vec![
        Box::new(Named("markdown-zip")) as Box<dyn Exporter>,
        Box::new(Named("html-single")),
        Box::new(Named("pandoc")),
    ]);
    registry.register_after(Box::new(Named("pdf")), "html-single");
    registry.register_after(Box::new(Named("pdf")), "html-single"); // (once)
    registry.register_after(Box::new(Named("tail")), "nie ma");
    let ids: Vec<&str> = registry.exporters().iter().map(|e| e.id()).collect();
    assert_eq!(
        ids,
        ["markdown-zip", "html-single", "pdf", "pandoc", "tail"]
    );
    assert!(registry.by_id("pdf").is_some());
    assert!(registry.by_id("nope").is_none());
    let input = ExportInput {
        files: vec![
            FileEntry::new("../a.md", "a"),
            FileEntry::new(".trash/b.md", "b"),
        ],
        ..ExportInput::default()
    };
    let result = run_export(registry.by_id("pandoc").unwrap(), &input);
    assert_eq!(result.files.len(), 1);
    assert_eq!(result.files[0].name, "a.md"); // the exporter sees the cleaned input
}
