//! The importers' framework (`tst_io_import.cpp`'s functions that do not need an importer of an
//! app: `prepare`, `pathRules`, `pathRulesPageAfterJournal`, `prepareLimitsUnpackedTotal`,
//! `appendImported`, `stagedNestedArchivesAreUnpackedAndRemoved` and the preparing half of
//! `preparedFromDiskStagesLargeAttachments`) and tests of the helpers of `importutil` the C++ tests
//! reach through the importers. The registry and the importers themselves are part B's.

mod common;

use std::rc::Rc;

use brulion_io::importer::{
    ImportOptions, ImportResult, ImportedFile, Importer, Registry, append_imported,
    prepare_import_files, run_import,
};
use brulion_io::importutil::{
    ImportContext, PageLinks, PathClaims, SourceTree, add_title_alias, attachment_file_name,
    attachment_link, decode_data_uri, extension_for_mime, normalize_newlines, page_segment,
    safe_relative_path, strip_common_root, tag_name, title_from_text,
};
use brulion_io::{FileEntry, InputFile, ZipReadOptions, ZipWriteOptions, bytes_of, write_zip};
use common::*;

/// (name, the existing note, the imported text, the expected note)
type ByteRow = (&'static str, &'static [u8], &'static [u8], &'static [u8]);

/// An importer returning a fixed result (for the path rules of `run_import`).
struct FixedImporter {
    files: Vec<ImportedFile>,
}

impl Importer for FixedImporter {
    fn id(&self) -> &str {
        "fixed"
    }
    fn name(&self) -> String {
        "Fixed".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        Vec::new()
    }
    fn detect(&self, _files: &[InputFile]) -> i32 {
        0
    }
    fn run(&self, _files: &[InputFile], _options: &ImportOptions) -> ImportResult {
        ImportResult {
            files: self.files.clone(),
            config_files: Vec::new(),
            warnings: vec!["from importer".to_owned()],
        }
    }
}

fn imported(path: &str, data: &str, append: bool) -> ImportedFile {
    ImportedFile {
        append,
        ..ImportedFile::new(path, data.as_bytes().to_vec())
    }
}

fn paths_of(r: &ImportResult) -> Vec<String> {
    let mut out: Vec<String> = r.files.iter().map(|f| f.path.clone()).collect();
    out.sort();
    out
}

fn text_at(r: &ImportResult, path: &str) -> String {
    r.files.iter().find(|f| f.path == path).map_or_else(
        || format!("<missing: {path}> in {}", paths_of(r).join(", ")),
        |f| String::from_utf8_lossy(&f.data).into_owned(),
    )
}

fn input(path: &str, data: &[u8]) -> InputFile {
    InputFile::new(path, data)
}

fn zip_of(entries: &[FileEntry]) -> Vec<u8> {
    write_zip(entries, &ZipWriteOptions::default())
}

fn prepared(files: &[InputFile], limits: &ZipReadOptions) -> (Vec<InputFile>, Vec<String>) {
    let mut warnings = Vec::new();
    let out = prepare_import_files(files, &mut warnings, limits);
    (out, warnings)
}

#[test]
fn registry_is_empty_until_part_b_fills_it() {
    let registry = Registry::new(vec![
        Box::new(FixedImporter { files: Vec::new() }) as Box<dyn Importer>
    ]);
    assert_eq!(registry.importers().len(), 1);
    assert!(registry.by_id("fixed").is_some());
    assert!(registry.by_id("nope").is_none());
    assert!(registry.detect_importer(&[], false).is_none());
    assert!(
        run_import(
            registry.by_id("fixed").unwrap(),
            &[],
            &ImportOptions::default()
        )
        .files
        .is_empty()
    );
}

#[test]
fn prepare() {
    let inner = zip_of(&[
        entry("a.md", b"A"),
        entry("b/c.md", b"C"),
        entry("__MACOSX/._a.md", b"junk"),
    ]);
    let tar = tar_archive(&[
        member("0123.md", b"raw", b'0', ""),
        member("resources/x.png", b"png", b'0', ""),
    ]);
    let (prepared, warnings) = prepared(
        &[
            input("folder/x.zip", &inner),
            input("export.jex", &tar),
            input("../../evil.md", b"e"),
            input("C:\\Users\\jan\\notatka.md", b"n"),
            input(".DS_Store", b"x"),
            input("a/Thumbs.db", b"x"),
            input("._forks.md", b"x"),
            input("dup.md", b"1"),
            input("dup.md", b"2"),
            input("same.md", b"s"),
            input("same.md", b"s"),
            input("doc.docx", &zip_of(&[entry("word/document.xml", b"<w/>")])),
            input("bad.zip", b"PK\x03\x04garbage"),
        ],
        &ZipReadOptions::default(),
    );
    let got: Vec<&str> = prepared.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        got,
        [
            "folder/a.md",
            "folder/b/c.md",
            "0123.md",
            "resources/x.png",
            "evil.md",
            "Users/jan/notatka.md",
            "dup.md",
            "same.md",
            "doc.docx",
            "bad.zip"
        ]
    );
    assert_eq!(entry_data(&prepared, "dup.md"), b"1");
    assert_eq!(warnings.len(), 2); // duplicate with other content, damaged archive
}

fn entry(path: &str, data: &[u8]) -> FileEntry {
    FileEntry::new(path, data)
}

#[test]
fn path_rules() {
    let importer = FixedImporter {
        files: vec![
            imported("../x.md", "x", false),
            imported("/abs/y.md", "y", false),
            imported(".brulion/config.json", "{}", false),
            imported("a/.trash/old.md", "old", false),
            imported("a.md", "first", false),
            imported("A.md", "second", false),
            imported("journals/2026-10-14.md", "- rano\n", true),
            imported("journals/2026-10-14.md", "- wieczór\n", true),
            imported("Strona.md", "nowa strona", false),
            imported(
                "Inna.md",
                "Zobacz [[Strona]] i [[Strona#Sekcja|tu]].",
                false,
            ),
            imported("x\u{1}y.md", "ctl", false),
        ],
    };
    let options = ImportOptions {
        exists: Some(Rc::new(|p: &str| p.eq_ignore_ascii_case("strona.md"))),
        ..ImportOptions::default()
    };
    let r = run_import(&importer, &[], &options);
    assert_eq!(
        paths_of(&r),
        [
            "A 2.md",
            "Inna.md",
            "Strona 2.md",
            "a.md",
            "abs/y.md",
            "journals/2026-10-14.md",
            "x.md",
            "xy.md"
        ]
    );
    assert_eq!(text_at(&r, "a.md"), "first");
    assert_eq!(text_at(&r, "A 2.md"), "second");
    assert_eq!(
        text_at(&r, "journals/2026-10-14.md"),
        "- rano\n\n- wieczór\n"
    );
    assert!(
        r.files
            .iter()
            .find(|f| f.path == "journals/2026-10-14.md")
            .unwrap()
            .append
    );
    assert!(!r.files.iter().find(|f| f.path == "a.md").unwrap().append);
    assert_eq!(
        text_at(&r, "Inna.md"),
        "Zobacz [[Strona 2]] i [[Strona 2#Sekcja|tu]]."
    );
    assert!(r.warnings.contains(&"from importer".to_owned()));
    assert_eq!(r.warnings.len(), 5); // importer + 2 protected + duplicate + existing
}

#[test]
fn path_rules_page_after_journal() {
    // A page at the path of a daily note produced earlier must not share its path.
    let importer = FixedImporter {
        files: vec![
            imported("journals/2026-10-14.md", "- dziennik\n", true),
            imported("journals/2026-10-14.md", "strona", false),
        ],
    };
    let r = run_import(&importer, &[], &ImportOptions::default());
    assert_eq!(
        paths_of(&r),
        ["journals/2026-10-14 2.md", "journals/2026-10-14.md"]
    );
    assert_eq!(text_at(&r, "journals/2026-10-14.md"), "- dziennik\n");
    assert!(
        r.files
            .iter()
            .find(|f| f.path == "journals/2026-10-14.md")
            .unwrap()
            .append
    );
    assert_eq!(text_at(&r, "journals/2026-10-14 2.md"), "strona");
    assert!(
        !r.files
            .iter()
            .find(|f| f.path == "journals/2026-10-14 2.md")
            .unwrap()
            .append
    );
}

#[test]
fn prepare_limits_unpacked_total() {
    // Each archive alone is within the limits; together they are not. The budget covers all
    // archives of one import (archives in archives too), not each archive separately.
    let part = zip_of(&[entry("duże.md", &vec![b'x'; 600 << 10])]);
    let outer = zip_of(&[entry("a.textpack", &part), entry("b.textpack", &part)]);
    let limits = ZipReadOptions {
        max_total_size: 1 << 20,
        ..Default::default()
    };
    let (prepared, warnings) = prepared(&[input("x.zip", &part), input("y.zip", &outer)], &limits);
    let unpacked: usize = prepared
        .iter()
        .filter(|f| f.path.ends_with("duże.md"))
        .map(|f| f.data.len())
        .sum();
    assert!(unpacked as i64 <= limits.max_total_size, "{unpacked}");
    assert!(unpacked > 0);
    assert!(!warnings.is_empty());
}

#[test]
fn append_imported_rows() {
    let rows: Vec<ByteRow> = vec![
        (
            "crlf, frontmatter dropped",
            b"# Dziennik\r\n\r\n- rano\r\n",
            "---\ntags: [a]\n---\n- wieczór\n- noc\n".as_bytes(),
            "# Dziennik\r\n\r\n- rano\r\n\r\n- wieczór\r\n- noc\r\n".as_bytes(),
        ),
        (
            "existing empty",
            b"  \n",
            b"---\na: 1\n---\nx\n",
            b"---\na: 1\n---\nx\n",
        ),
        (
            "bom kept",
            b"\xEF\xBB\xBF- a",
            b"- b",
            b"\xEF\xBB\xBF- a\n\n- b\n",
        ),
        ("nothing to add", b"- a\n", b"---\nx: 1\n---\n\n", b"- a\n"),
        // The existing text is untouched: a hard line break (two trailing spaces) stays.
        (
            "hard break kept",
            b"- a  \n  \n\n",
            b"- b\n",
            b"- a  \n\n- b\n",
        ),
    ];
    for (name, existing, imported, expected) in rows {
        assert_eq!(append_imported(existing, imported), expected, "{name}");
    }
}

#[test]
fn staged_nested_archives_are_unpacked_and_removed() {
    // Notion's multi-part export (a ZIP of ZIPs) with large parts: each part is staged, unpacked
    // from there and removed; a large picture inside goes on as a staged file.
    let staging = TempDir::new();
    let picture = vec![b'p'; 3 << 20];
    let store = ZipWriteOptions {
        store_compressed_formats: false,
        compression_level: 0,
        ..Default::default()
    };
    let part1 = write_zip(
        &[
            entry("Strona abc123.md", b"# Strona\n"),
            entry("obraz.png", &picture),
        ],
        &store,
    );
    let part2 = write_zip(
        &[
            entry("Druga def456.md", b"# Druga\n"),
            entry("pad.bin", &vec![b'x'; 2 << 20]),
        ],
        &store,
    );
    let outer = write_zip(
        &[
            entry("Export-Part-1.zip", &part1),
            entry("Export-Part-2.zip", &part2),
        ],
        &store,
    );
    let limits = ZipReadOptions {
        staging_folder: staging.path(),
        ..Default::default()
    };
    let (prepared, _) = prepared(&[input("Export.zip", &outer)], &limits);
    let got: Vec<String> = prepared
        .iter()
        .map(|f| format!("{}{}", f.path, if f.on_disk() { " (disk)" } else { "" }))
        .collect();
    assert_eq!(
        got,
        [
            "Strona abc123.md",
            "obraz.png (disk)",
            "Druga def456.md",
            "pad.bin"
        ]
    );
    // Only the picture is left in the staging folder: the parts went once unpacked.
    assert_eq!(staging.files(), 1);
    let found = prepared.iter().find(|f| f.path == "obraz.png").unwrap();
    assert!(bytes_of(found) == picture);
}

#[test]
fn prepared_from_disk_stages_large_attachments() {
    // An exported vault on disk: notes in memory, a large picture unpacked into the staging folder
    // and passed on as a file — never read.
    let work = TempDir::new();
    let staging = TempDir::new();
    let photo: Vec<u8> = (0..6i64 << 20)
        .map(|i| ((i * 131 + 7) & 0xff) as u8)
        .collect();
    let write = ZipWriteOptions {
        store_compressed_formats: false,
        ..Default::default()
    };
    let vault = write_zip(
        &[
            entry("Sejf/.obsidian/app.json", b"{}"),
            entry(
                "Sejf/Wakacje nad morzem.md",
                "![[plaża w Łebie.jpg]]\n".as_bytes(),
            ),
            entry("Sejf/zdjęcia/plaża w Łebie.jpg", &photo),
        ],
        &write,
    );
    let archive = saved(&work, "Sejf.zip", &vault);
    let limits = ZipReadOptions {
        staging_folder: staging.path(),
        ..Default::default()
    };
    let size = std::fs::metadata(&archive).unwrap().len() as i64;
    let (prepared, warnings) = prepared(
        &[InputFile::on_disk_file("Sejf.zip", &archive, size)],
        &limits,
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(std::path::Path::new(&archive).exists()); // the picked file itself is never removed
    let picture = prepared
        .iter()
        .find(|f| f.path == "Sejf/zdjęcia/plaża w Łebie.jpg")
        .unwrap();
    assert!(picture.on_disk());
    assert_eq!(picture.size(), photo.len() as i64);
}

// --- the helpers of importutil -------------------------------------------------------------------------

#[test]
fn claims_are_unique_and_linear() {
    let mut claims = PathClaims::new(None);
    assert_eq!(claims.claim("Untitled.md"), "Untitled.md");
    assert_eq!(claims.claim("untitled.MD"), "untitled 2.MD");
    assert_eq!(claims.claim("Untitled.md"), "Untitled 3.md");
    assert_eq!(claims.claim("Dir/photo.png"), "Dir/photo.png");
    claims.reserve("journals/2026-10-14.md");
    assert!(claims.is_taken("Journals/2026-10-14.md"));
    assert_eq!(
        claims.claim("journals/2026-10-14.md"),
        "journals/2026-10-14 2.md"
    );
    for i in 0..3000 {
        assert_eq!(
            claims.claim("Note.md"),
            if i == 0 {
                "Note.md".to_owned()
            } else {
                format!("Note {}.md", i + 1)
            }
        );
    }
    let existing = PathClaims::new(Some(Rc::new(|p: &str| p == "a.md")));
    assert!(existing.is_taken("a.md"));
    assert!(!existing.is_taken("b.md"));
}

#[test]
fn claims_keep_an_extension_whose_lower_case_has_another_length() {
    // "İ" lower-cases to "i̇" (three bytes for two), "ẞ" to "ß" (two for three): the number goes
    // before the extension as it is written, never into a letter (a taken "ż.İ" used to panic).
    let mut claims = PathClaims::new(None);
    assert_eq!(claims.claim("assets/ż.İ"), "assets/ż.İ");
    assert_eq!(claims.claim("assets/ż.İ"), "assets/ż 2.İ");
    assert_eq!(claims.claim("assets/ż.İ"), "assets/ż 3.İ");
    assert_eq!(claims.claim("Dosya.İndirme"), "Dosya.İndirme");
    assert_eq!(claims.claim("Dosya.İndirme"), "Dosya 2.İndirme");
    assert_eq!(claims.claim("Maße.GROẞ"), "Maße.GROẞ");
    assert_eq!(claims.claim("Maße.GROẞ"), "Maße 2.GROẞ");
    // A folder's dot is no extension, a hidden name has none.
    assert_eq!(claims.claim("a.b/plik"), "a.b/plik");
    assert_eq!(claims.claim("a.b/plik"), "a.b/plik 2");
    assert_eq!(claims.claim("Żółw/.ukryty"), "Żółw/.ukryty");
    assert_eq!(claims.claim("Żółw/.ukryty"), "Żółw/.ukryty 2");
}

#[test]
fn page_segments() {
    let rows = [
        ("plain", "Zażółć gęślą jaźń", "Zażółć gęślą jaźń"),
        ("empty", "", "Untitled"),
        ("only dots", "...", "Untitled"),
        ("hidden", ".hidden", "hidden"),
        ("trailing dots and spaces", "Notatka. . ", "Notatka"),
        ("windows reserved", "CON", "CON_"),
        ("windows reserved with an extension", "nul.txt", "nul_.txt"),
        ("reserved prefix only", "Console", "Console"),
        ("com port", "com1", "com1_"),
        ("bidi controls", "a\u{202E}b\u{200F}c", "abc"),
    ];
    for (name, input, expected) in rows {
        assert_eq!(page_segment(input), expected, "{name}");
    }
    let long = "ż".repeat(300);
    let segment = page_segment(&long);
    assert!(segment.len() <= 200 && segment.chars().all(|c| c == 'ż'));
}

#[test]
fn attachment_names_and_paths() {
    assert_eq!(attachment_file_name("Zdjęcie.JPG"), "Zdjęcie.jpg");
    assert_eq!(attachment_file_name(".png"), "png");
    assert_eq!(attachment_file_name("bez rozszerzenia"), "bez rozszerzenia");
    assert_eq!(attachment_file_name("a.tar.gz"), "a.tar.gz");
    assert_eq!(safe_relative_path("a/../b\\c.PNG", true), "a/b/c.png");
    assert_eq!(safe_relative_path("a/./b", false), "a/b");
    assert_eq!(safe_relative_path("", false), "Untitled");
    assert_eq!(attachment_link("assets/x.png", ""), "![[assets/x.png]]");
    assert_eq!(
        attachment_link("assets/x.docx", ""),
        "[[assets/x.docx|x.docx]]"
    );
    assert_eq!(
        attachment_link("assets/x.docx", "Umowa"),
        "[[assets/x.docx|Umowa]]"
    );
    assert_eq!(extension_for_mime("IMAGE/JPEG; charset=x"), ".jpg");
    assert_eq!(extension_for_mime("application/x-unknown"), "");
}

#[test]
fn small_text_helpers() {
    assert_eq!(normalize_newlines("\r\n\r\n a  \r b\t \n\n\n"), " a  \n b");
    assert_eq!(tag_name("  #Praca dom  "), "Praca-dom");
    assert_eq!(tag_name("Żółć/łódź"), "Żółć/łódź");
    assert_eq!(tag_name("2026"), "");
    assert_eq!(tag_name("a!b?c"), "abc");
    assert_eq!(
        title_from_text("\n\n## Tytuł notatki\nreszta", 80),
        "Tytuł notatki"
    );
    assert_eq!(title_from_text("- [ ] zadanie", 80), "zadanie");
    assert_eq!(title_from_text("", 80), "");
    assert_eq!(
        title_from_text("jeden dwa trzy cztery pięć", 14),
        "jeden dwa trzy"
    );
    assert_eq!(title_from_text(&"x".repeat(200), 10), "xxxxxxxxxx");
    let (mime, data) = decode_data_uri("data:image/PNG;base64,aGVsbG8=").unwrap();
    assert_eq!(
        (mime.as_str(), data.as_slice()),
        ("image/png", b"hello".as_slice())
    );
    assert_eq!(
        decode_data_uri("data:,a%20b").unwrap(),
        ("text/plain".to_owned(), b"a b".to_vec())
    );
    assert!(decode_data_uri("data:text/plain;base64,@@@").is_none());
    assert!(decode_data_uri("https://x.org").is_none());
    assert!(decode_data_uri("data:text/plain,").is_none());
    let mut frontmatter = brulion_markdown::VariantMap::new();
    add_title_alias(&mut frontmatter, "Tytuł: z dwukropkiem");
    add_title_alias(&mut frontmatter, "Zwykły");
    assert_eq!(
        frontmatter["aliases"].to_string_list(),
        ["Tytuł: z dwukropkiem"]
    );
}

#[test]
fn strip_common_roots() {
    let files = [input("Eksport/a.md", b"a"), input("Eksport/b/c.md", b"c")];
    let stripped = strip_common_root(&files, None);
    assert_eq!(
        stripped.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
        ["a.md", "b/c.md"]
    );
    let kept = strip_common_root(&files, Some(&|root: &str| root == "Eksport"));
    assert_eq!(kept[0].path, "Eksport/a.md");
    let mixed = [input("A/a.md", b"a"), input("B/b.md", b"b")];
    assert_eq!(strip_common_root(&mixed, None)[0].path, "A/a.md");
    assert!(strip_common_root(&[], None).is_empty());
}

#[test]
fn source_tree_rewrites_links() {
    let mut tree = SourceTree::new();
    tree.add("Vault/Folder/Strona.md", "Import/Strona.md");
    tree.add("Vault/Folder/Inna.md", "Import/Inna.md");
    tree.add("Vault/img/obraz.png", "assets/Import/img/obraz.png");
    assert!(tree.contains("vault/folder/strona.md"));
    assert_eq!(
        tree.destination("Vault/Folder/Strona.md"),
        "Import/Strona.md"
    );
    assert_eq!(
        tree.resolve("Strona", "Vault/Folder/Inna.md", true)
            .as_deref(),
        Some("Vault/Folder/Strona.md")
    );
    assert_eq!(
        tree.resolve("Folder/Strona", "Vault/x.md", true).as_deref(),
        Some("Vault/Folder/Strona.md")
    );
    assert_eq!(
        tree.resolve("Strona", "Vault/Folder/Inna.md", false)
            .as_deref(),
        Some("Vault/Folder/Strona.md")
    );
    assert_eq!(
        tree.resolve("../img/obraz.png", "Vault/Folder/Inna.md", false)
            .as_deref(),
        Some("Vault/img/obraz.png")
    );
    assert_eq!(tree.resolve("nie ma", "Vault/x.md", true), None);
    // A bare name keeps working by its base name; a path moves with the page.
    let content = "[[Strona]] i [[Folder/Strona|tu]] i ![[obraz.png]] i [x](../img/obraz.png) i [y](https://x.org)";
    let out = tree.rewrite(content, "Vault/Folder/Inna.md", PageLinks::Keep);
    assert_eq!(
        out,
        "[[Strona]] i [[Import/Strona|tu]] i ![[obraz.png]] i [x](../assets/Import/img/obraz.png) i [y](https://x.org)"
    );
    assert_eq!(tree.wiki_target("Import/Strona.md"), "Strona");
}

#[test]
fn import_context_collects_files() {
    let options = ImportOptions {
        target_folder: "Import/Notion".to_owned(),
        ..ImportOptions::default()
    };
    let mut ctx = ImportContext::new(&options, "notion");
    assert_eq!(ctx.attachment_folder(), "assets/Notion");
    assert_eq!(
        ctx.page_path("Folder/Strona"),
        "Import/Notion/Folder/Strona.md"
    );
    let page = ctx.claim_page("Strona");
    assert_eq!(page, "Import/Notion/Strona.md");
    assert_eq!(ctx.claim_page("strona"), "Import/Notion/strona 2.md");
    ctx.add_page(&page, "treść");
    let a = ctx.add_attachment("obraz.png", b"PNG");
    let b = ctx.add_attachment("obraz.png", b"PNG");
    let c = ctx.add_attachment("obraz.png", b"INNY");
    assert_eq!(a, "assets/Notion/obraz.png");
    assert_eq!(a, b);
    assert_eq!(c, "assets/Notion/obraz 2.png");
    ctx.warn("raz");
    ctx.warn("raz");
    let date = jiff::civil::date(2026, 10, 14);
    assert_eq!(ctx.journal_path(date), "journals/2026-10-14.md");
    assert_eq!(ctx.journal_link_target(date), "2026-10-14");
    let journal = ctx.add_journal(date, "- rano\n");
    ctx.add_journal(date, "- wieczór\n");
    let result = ctx.take();
    assert_eq!(result.warnings, ["raz"]);
    assert_eq!(result.files.len(), 4);
    let day = result.files.iter().find(|f| f.path == journal).unwrap();
    assert!(day.append);
    assert_eq!(String::from_utf8_lossy(&day.data), "- rano\n\n- wieczór\n");
}
