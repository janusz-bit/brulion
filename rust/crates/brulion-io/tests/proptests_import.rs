//! Property tests of the importers' parsers on garbage: SQLite pages and records, protocol
//! buffers, ENEX, CSV dialects, every importer under every interesting file name — no panic, no
//! unbounded allocation, every path obeying the path rules.

mod imp;

use brulion_io::csvimport::{CsvFlavor, CsvImportOptions, analyze_csv};
use brulion_io::importers::builtin_registry;
use brulion_io::protobuf::{ProtoMessage, proto_fields};
use brulion_io::sqlitereader::{SqliteReader, decode_sqlite_record};
use brulion_util::paths;
use imp::*;
use jiff::tz::TimeZone;
use proptest::prelude::*;

const NAMES: [&str; 14] = [
    "a.md",
    "notes.json",
    "export.enex",
    "cal.ics",
    "index.html",
    "db.csv",
    "n.txt",
    "B.textbundle/text.md",
    "logseq/config.edn",
    "journals/2026_10_14.md",
    "Keep/n.json",
    "onenote.json",
    "x/NoteStore.sqlite",
    "!!!meta.json",
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn protobuf_never_panics(data in proptest::collection::vec(any::<u8>(), 0..400)) {
        let fields = proto_fields(&data, 1000);
        let m = ProtoMessage::new(&data);
        prop_assert_eq!(m.valid(), proto_fields(&data, 1_000_000).is_some());
        if let Some(fields) = fields {
            prop_assert!(fields.len() <= 1000);
            for f in &fields {
                let _ = m.integer(f.number, 0);
                let _ = m.string(f.number);
                let _ = m.message(f.number);
                let _ = m.first(f.number);
            }
        }
    }

    #[test]
    fn sqlite_records_never_panic(
        data in proptest::collection::vec(any::<u8>(), 0..300),
        encoding in 0i32..5,
        columns in 0usize..12,
    ) {
        let mut values = Vec::new();
        let _ = decode_sqlite_record(&data, encoding, columns, &[], &mut values);
        let _ = decode_sqlite_record(&data, encoding, columns, &[0, 3, 7], &mut values);
        prop_assert_eq!(values.len(), columns);
    }

    #[test]
    fn sqlite_files_never_panic(
        page_size in prop_oneof![Just(512u16), Just(1024), Just(4096), Just(3), Just(0), any::<u16>()],
        reserved in any::<u8>(),
        body in proptest::collection::vec(any::<u8>(), 0..6000),
        wal in proptest::collection::vec(any::<u8>(), 0..400),
    ) {
        let mut db = b"SQLite format 3\0".to_vec();
        db.extend(page_size.to_be_bytes());
        db.extend([1u8, 1, reserved]);
        db.resize(100, 0);
        db.extend(&body);
        db.resize(db.len().max(512), 0);
        if let Ok(reader) = SqliteReader::open(db, &wal) {
            for name in reader.tables() {
                if let Some(table) = reader.table(&name) {
                    let mut rows = 0usize;
                    reader.scan(table, &mut |_, _| { rows += 1; rows < 10_000 }, &[]);
                }
            }
        }
    }

    #[test]
    fn csv_dialects_never_panic(
        text in "[a-zA-Z0-9 ,;|\t\"'\n\r.:/\\-żółć]{0,400}",
        separator in proptest::option::of(prop_oneof![Just(','), Just(';'), Just('\t'), Just('|')]),
        header in proptest::option::of(any::<bool>()),
    ) {
        let options = CsvImportOptions { separator, header, ..CsvImportOptions::default() };
        let files = [text_file("t.csv", &text)];
        let a = analyze_csv(&files, &options, CsvFlavor::Generic, &TimeZone::UTC);
        for file in &a.files {
            prop_assert!(file.rows.len() <= 8);
            for row in &file.rows {
                prop_assert_eq!(row.len(), file.columns.len());
            }
        }
    }

    #[test]
    fn enex_never_panics(tail in "[<>/a-z=\" &;!\\[\\]\n-]{0,300}") {
        let doc = format!("<en-export><note><title>x</title><content><![CDATA[<en-note>{tail}</en-note>]]></content>{tail}</note></en-export>");
        let r = import_with("evernote", &[text_file("a.enex", &doc)], &options("Import"));
        for f in &r.files {
            prop_assert!(!f.path.contains(".."));
        }
    }

    #[test]
    fn every_importer_keeps_the_path_rules(
        name in prop::sample::select(NAMES.to_vec()),
        data in proptest::collection::vec(any::<u8>(), 0..800),
    ) {
        let registry = builtin_registry();
        let files = [bytes(name, &data)];
        for importer in registry.importers() {
            let r = brulion_io::importer::run_import(importer.as_ref(), &files, &options("Import"));
            for f in &r.files {
                prop_assert!(!f.path.is_empty());
                prop_assert!(!f.path.starts_with('/'));
                prop_assert!(!f.path.split('/').any(|s| s == ".."));
                prop_assert!(!paths::is_ignored(&f.path));
                prop_assert_eq!(paths::normalize(&f.path), f.path.clone());
            }
        }
    }
}

fn text_file(path: &str, content: &str) -> brulion_io::InputFile {
    text(path, content)
}
