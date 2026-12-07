//! Property tests of the exporters: whatever the notes say, every exporter gives one file, the
//! ZIPs read back with their paths inside the archive, the DOCX, OPML and JSON stay well-formed and
//! the HTML holds no script.

use brulion_io::exporter::{ExportInput, run_export};
use brulion_io::exporters::builtin_exporters;
use brulion_io::{FileEntry, ZipReadOptions, read_zip};
use brulion_qxml::Reader;
use proptest::prelude::*;

const PIECES: [&str; 40] = [
    "# ",
    "## ",
    "- ",
    "  - ",
    "- [ ] ",
    "- [x] ",
    "1. ",
    "> ",
    "> [!note] ",
    "```",
    "```js\n",
    "|",
    "| a | b |\n| - | - |\n",
    "---\n",
    "**",
    "*",
    "~~",
    "==",
    "`",
    "$x^2$",
    "[[Inna]]",
    "![[a.png]]",
    "[a](b.md)",
    "#tag",
    "^id",
    "((id))",
    " 📅 2026-10-20",
    " ⏰ 2026-10-16 09:00",
    " 🔁 every week",
    "ż",
    "ó",
    "\t",
    " ",
    " ",
    "\n",
    "\n\n",
    "x",
    "<b>",
    "<script>",
    "&",
];

fn note() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(&PIECES[..]), 0..40)
        .prop_map(|pieces| pieces.concat())
}

fn well_formed(xml: &[u8]) -> bool {
    let mut r = Reader::from_bytes(xml);
    while !r.at_end() {
        r.read_next();
    }
    !r.has_error()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn exporters_cope_with_any_notes(a in note(), b in note(), journal in note()) {
        let input = ExportInput {
            files: vec![
                FileEntry::new("A.md", a.into_bytes()),
                FileEntry::new("Dir/B.md", b.into_bytes()),
                FileEntry::new("journals/2026-10-14.md", journal.into_bytes()),
                FileEntry::new("a.png", vec![1u8, 2, 3]),
            ],
            ..ExportInput::default()
        };
        let registry = builtin_exporters();
        for e in registry.exporters() {
            let r = run_export(e.as_ref(), &input);
            prop_assert_eq!(r.files.len(), 1, "{}", e.id());
            let file = &r.files[0];
            prop_assert!(!file.data.is_empty(), "{}", e.id());
            if file.mime == "application/zip" {
                let mut warnings = Vec::new();
                let entries = read_zip(&file.data, &mut warnings, &ZipReadOptions::default());
                prop_assert!(warnings.is_empty(), "{}", e.id());
                for f in &entries {
                    prop_assert!(!f.path.contains(".."), "{}", f.path);
                }
                if e.id() == "docx" {
                    for f in &entries {
                        if f.path.ends_with(".xml") || f.path.ends_with(".rels") {
                            prop_assert!(well_formed(&f.data), "{}", f.path);
                        }
                    }
                }
            }
            match e.id() {
                "opml" => prop_assert!(well_formed(&file.data)),
                "json" => prop_assert!(brulion_qtjson::parse(&file.data).is_ok()),
                "html-single" => {
                    let html = String::from_utf8_lossy(&file.data).to_lowercase();
                    prop_assert!(!html.contains("<script"));
                }
                _ => {}
            }
        }
    }
}
