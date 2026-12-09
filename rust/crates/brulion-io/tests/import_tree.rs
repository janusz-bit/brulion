//! The tree importers — Markdown, Obsidian, Bear, HTML (`tst_io_import.cpp`: `markdownFolder`,
//! `markdownLegacyEncodings`, `legacyTablesMatchCodecs`, `markdownExistingPaths`,
//! `uniqueNamesSkipExistingSuffixes`, `windowsReservedAndBidiNames`,
//! `attachmentSubfolderAndSuffixLinks`, `obsidianVault`, `obsidianZipAttachmentStaysAttachment`,
//! the importing half of `preparedFromDiskStagesLargeAttachments`, `bearBundles`, `htmlSite`,
//! `htmlDollarsShowAsWritten`, `htmlLegacyCharset`, `htmlDataUriText`, `htmlGarbage`). The
//! registry and the detection rows are in `registry.rs`, the importers of apps in `import_apps.rs`
//! and `import_notes.rs`.

mod common;
mod imp;

use brulion_io::importer::{ImportOptions, prepare_import_files};
use brulion_io::{InputFile, ZipReadOptions, ZipWriteOptions, write_zip};
use brulion_markdown::Value;
use brulion_text::{TextEncoding, decode_text_as};
use common::{TempDir, saved};
use imp::*;

#[test]
fn markdown_folder() {
    let files = [
        text(
            "notes/Projekty/Dom.md",
            "# Dom\n\n![plan](../img/plan%201.png) [[Budżet]] ![[plan 1.png]] [x](https://x.org/a b)\n```\n[[nie link]](../img/plan%201.png)\n```\n",
        ),
        text("notes/Budżet.txt", "Zażółć gęślą jaźń\r\nlinia 2"),
        bytes("notes/img/plan 1.png", b"PNG"),
        text("notes/.obsidian/workspace.json", "{}"),
        text("notes/.git/HEAD", "ref"),
    ];
    let r = import_with("markdown", &files, &options("Import"));
    assert_eq!(
        paths_of(&r),
        [
            "Import/Budżet.md",
            "Import/Projekty/Dom.md",
            "assets/Import/img/plan 1.png"
        ]
    );
    assert_eq!(
        text_at(&r, "Import/Projekty/Dom.md"),
        "# Dom\n\n![plan](../../assets/Import/img/plan%201.png) [[Budżet]] ![[plan 1.png]] [x](https://x.org/a b)\n```\n[[nie link]](../img/plan%201.png)\n```\n"
    );
    assert_eq!(
        text_at(&r, "Import/Budżet.md"),
        "Zażółć gęślą jaźń\r\nlinia 2"
    );
    assert_eq!(
        file_at(&r, "assets/Import/img/plan 1.png").unwrap().data,
        b"PNG"
    );
    assert!(r.warnings.is_empty());
}

#[test]
fn markdown_legacy_encodings() {
    // Files that are not UTF-8: windows-1250 (Polish Windows Notepad) is recognised by its Polish
    // letters, anything else is windows-1252 (never C1 control characters).
    let rows: [(&str, &[u8], &str); 5] = [
        (
            "windows-1250",
            b"Za\xBF\xF3\xB3\xE6 g\xEA\x9Cl\xB9 ja\x9F\xF1\r\n\xA3\xF3d\x9F, \x8C\x8Fdziebko \xAF\xA5\xD1",
            "Zażółć gęślą jaźń\r\nŁódź, ŚŹdziebko ŻĄŃ",
        ),
        (
            "windows-1252 punctuation",
            b"\x93Cytat\x94 \x96 5 \x80\x85 \x91x\x92",
            "“Cytat” – 5 €… ‘x’",
        ),
        ("spanish stays western", b"\xBFQu\xE9? a\xF1o", "¿Qué? año"),
        ("french stays western", b"c\x9Cur \xE0 la cr\xE8me", "cœur à la crème"),
        (
            "utf-8 untouched",
            "Zażółć “x”".as_bytes(),
            "Zażółć “x”",
        ),
    ];
    for (name, data, expected) in rows {
        let r = import_with("markdown", &[bytes("stara.txt", data)], &options(""));
        assert_eq!(text_at(&r, "stara.md"), expected, "{name}");
    }
}

#[test]
fn legacy_tables_match_codecs() {
    // The importer decodes every byte of an 8-bit file as the codec table does (the C++ compares
    // them to ICU where it exists; the tables are `brulion_text`'s).
    let rows: [(&str, TextEncoding, &[u8]); 2] = [
        ("windows-1250", TextEncoding::Windows1250, b"\xB9\xB3\x9C"),
        (
            "windows-1252",
            TextEncoding::Windows1252,
            b"\xE0\xE8\xEC\xF2",
        ),
    ];
    for (name, encoding, sample) in rows {
        for b in 0x80u8..=0xFF {
            let expected = decode_text_as(&[b], encoding);
            // Undefined code points: both keep a placeholder.
            if expected == "\u{FFFD}"
                || expected.is_empty()
                || expected.chars().next().is_some_and(|c| c.is_control())
            {
                continue;
            }
            let mut data = sample.to_vec();
            data.push(0xFF);
            data.push(b);
            let r = import_with("markdown", &[bytes("t.txt", &data)], &options(""));
            let shown = text_at(&r, "t.md");
            assert!(shown.ends_with(&expected), "{name} {b:x} {shown}");
        }
    }
}

#[test]
fn markdown_existing_paths() {
    let o = with_existing(options(""), &["Notatka.md", "assets/Markdown/a.png"]);
    let r = import_with(
        "markdown",
        &[
            text("Notatka.md", "![](a.png) [[Notatka]]"),
            bytes("a.png", b"A"),
        ],
        &o,
    );
    assert_eq!(paths_of(&r), ["Notatka 2.md", "assets/Markdown/a 2.png"]);
    assert_eq!(
        text_at(&r, "Notatka 2.md"),
        "![](assets/Markdown/a%202.png) [[Notatka 2]]"
    );
    assert!(r.warnings.is_empty());
}

#[test]
fn unique_names_skip_existing_suffixes() {
    // Many notes with one title: " 2", " 3", … skipping names that exist in the vault.
    let o = with_existing(options(""), &["Bez tytułu.md", "Bez tytułu 3.md"]);
    let files: Vec<InputFile> = (0..4)
        .map(|i| {
            let body = format!(
                "{{\"title\":\"Bez tytułu\",\"textContent\":\"{i}\",\"isTrashed\":false,\"userEditedTimestampUsec\":1}}"
            );
            bytes(&format!("Keep/n{i}.json"), body.as_bytes())
        })
        .collect();
    let r = import_with("keep", &files, &o);
    assert_eq!(
        paths_of(&r),
        [
            "Bez tytułu 2.md",
            "Bez tytułu 4.md",
            "Bez tytułu 5.md",
            "Bez tytułu 6.md"
        ]
    );
}

#[test]
fn windows_reserved_and_bidi_names() {
    // Vaults sync to Windows too: names it reserves ("CON", "nul.txt", "COM1") get a "_";
    // bidirectional controls, which make a name look like another, are dropped.
    let r = import_with(
        "markdown",
        &[
            text("CON.md", "1"),
            text("Aux.md", "2"),
            text("lpt1.md", "3"),
            text("con.txt.md", "4"),
            text("\u{202E}fdp.exe.md", "5"),
            text("Konsola.md", "6"),
            text("Prn/a.md", "7"),
            bytes("nul.png", b"P"),
        ],
        &options(""),
    );
    assert_eq!(
        paths_of(&r),
        [
            "Aux_.md",
            "CON_.md",
            "Konsola.md",
            "Prn_/a.md",
            "assets/Markdown/nul_.png",
            "con_.txt.md",
            "fdp.exe.md",
            "lpt1_.md"
        ]
    );
}

#[test]
fn attachment_subfolder_and_suffix_links() {
    let mut o = options("Import/Stare");
    o.attachment_subfolder = "z importu/2026".to_owned();
    o.config.attachments_folder = "Załączniki".to_owned();
    let r = import_with(
        "markdown",
        &[
            text(
                "a/b/c/Głęboka.md",
                "[[Projekty/Dom]] ![x](../../../img.png)",
            ),
            text("Projekty/Dom.md", "dom"),
            bytes("img.png", b"I"),
        ],
        &o,
    );
    assert_eq!(
        paths_of(&r),
        [
            "Import/Stare/Projekty/Dom.md",
            "Import/Stare/a/b/c/Głęboka.md",
            "Załączniki/z importu/2026/img.png"
        ]
    );
    assert_eq!(
        text_at(&r, "Import/Stare/a/b/c/Głęboka.md"),
        "[[Import/Stare/Projekty/Dom]] ![x](../../../../../Załączniki/z%20importu/2026/img.png)"
    );
}

// --- Obsidian ---------------------------------------------------------------------------------

#[test]
fn obsidian_vault() {
    let vault = zip_bytes(&[
        entry("Vault/.obsidian/app.json", b"{}"),
        entry(
            "Vault/Notes/Dom.md",
            "---\ntags: [dom]\n---\n[[Notes/Inne]] ![[attachments/zdjęcie.png]] [[Inne#Sekcja|alias]] [md](Inne.md) ![[zdjęcie.png]] - [ ] zadanie 📅 2026-10-15 ^abc\n".as_bytes(),
        ),
        entry("Vault/Notes/Inne.md", b"## Sekcja\n"),
        entry("Vault/attachments/zdjęcie.png", b"IMG"),
        entry("Vault/.trash/old.md", b"old"),
        entry("Vault/Plan.canvas", b"{}"),
    ]);
    let r = import_with(
        "obsidian",
        &[bytes("Vault.zip", &vault)],
        &options("Obsidian"),
    );
    assert_eq!(
        paths_of(&r),
        [
            "Obsidian/Notes/Dom.md",
            "Obsidian/Notes/Inne.md",
            "Obsidian/Plan.canvas",
            "assets/Obsidian/attachments/zdjęcie.png"
        ]
    );
    assert_eq!(
        text_at(&r, "Obsidian/Notes/Dom.md"),
        "---\ntags: [dom]\n---\n[[Obsidian/Notes/Inne]] ![[assets/Obsidian/attachments/zdjęcie.png]] [[Inne#Sekcja|alias]] [md](Inne.md) ![[zdjęcie.png]] - [ ] zadanie 📅 2026-10-15 ^abc\n"
    );
    assert!(
        r.config_files
            .iter()
            .any(|f| f.path == ".brulion/obsidian-compat.json")
    );
}

#[test]
fn obsidian_vault_lossless_canvas_base_and_config_import() {
    let canvas_json = r##"{
  "nodes": [
    { "id": "n1", "type": "file", "file": "Projekty/Dom.md", "subpath": "#Koszty", "x": 0, "y": 0, "width": 300, "height": 200, "styleAttributes": { "shape": "pill" } },
    { "id": "n2", "type": "text", "text": "Zobacz [[Projekty/Dom]] i ![[obrazy/plan.png|300]]", "x": 400, "y": 0, "width": 260, "height": 140 },
    { "id": "g1", "type": "group", "label": "Wnętrza", "background": "obrazy/plan.png", "backgroundStyle": "cover", "x": -40, "y": -40, "width": 800, "height": 400 },
    { "id": "l1", "type": "link", "url": "https://obsidian.md", "x": 0, "y": 300, "width": 300, "height": 180 }
  ],
  "edges": [
    { "id": "e1", "fromNode": "n1", "fromSide": "right", "fromEnd": "none", "toNode": "n2", "toSide": "left", "toEnd": "arrow", "color": "4", "label": "budżet" }
  ]
}"##;
    let base_yaml = "filters:\n  and:\n    - file.inFolder(\"Projekty\")\n    - file.path != \"Projekty/Dom.md\"\nviews:\n  - type: table\n    name: Lista projektów\n";
    let bookmarks = r##"{"items":[{"type":"group","title":"Praca","items":[{"type":"file","path":"Projekty/Dom.md","subpath":"#Koszty"},{"type":"folder","path":"Projekty"}]}]}"##;
    let types =
        r#"{"types":{"status":"text","ocena":"number","zakończone":"checkbox","termin":"date"}}"#;
    let graph = r#"{"search":"path:Projekty","colorGroups":[{"query":"path:\"Projekty\"","color":{"a":1,"rgb":16711680}}]}"#;
    let hotkeys = r#"{"editor:toggle-bold":[{"modifiers":["Mod"],"key":"b"}]}"#;
    let zk = r#"{"folder":"Zettelkasten","format":"YYYYMMDDHHmm"}"#;
    let appearance = r#"{"baseFontSize":16,"enabledCssSnippets":["moje-style"]}"#;
    let snippet_css = ".moje-style { color: var(--brulion-accent); }\n";

    let vault = zip_bytes(&[
        entry("Skarbiec/.obsidian/app.json", br#"{"attachmentFolderPath":"./obrazy","newLinkFormat":"relative","useMarkdownLinks":false,"strictLineBreaks":true}"#),
        entry("Skarbiec/.obsidian/daily-notes.json", br#"{"folder":"Dziennik","format":"YYYY-MM-DD"}"#),
        entry("Skarbiec/.obsidian/templates.json", br#"{"folder":"Szablony"}"#),
        entry("Skarbiec/.obsidian/types.json", types.as_bytes()),
        entry("Skarbiec/.obsidian/bookmarks.json", bookmarks.as_bytes()),
        entry("Skarbiec/.obsidian/graph.json", graph.as_bytes()),
        entry("Skarbiec/.obsidian/hotkeys.json", hotkeys.as_bytes()),
        entry("Skarbiec/.obsidian/zk-prefixer.json", zk.as_bytes()),
        entry("Skarbiec/.obsidian/appearance.json", appearance.as_bytes()),
        entry("Skarbiec/.obsidian/snippets/moje-style.css", snippet_css.as_bytes()),
        entry("Skarbiec/.obsidian/snippets/nested/ignored.css", b"body{}"),
        entry(
            "Skarbiec/Projekty/Dom.md",
            "---\nstatus: aktywny\ncssclasses: [moje-style]\n---\n## Koszty\n![[obrazy/plan.png|300x200]]\n==ważne== %%sekret%% [^1]\n\n> [!tip]- Wskazówka\n> Zażółć gęślą jaźń\n\n[^1]: Przypis końcowy\n".as_bytes(),
        ),
        entry("Skarbiec/obrazy/plan.png", b"PNG-PLAN"),
        entry("Skarbiec/Tablica.canvas", canvas_json.as_bytes()),
        entry("Skarbiec/Baza.base", base_yaml.as_bytes()),
    ]);

    let r = import_with(
        "obsidian",
        &[bytes("Skarbiec.zip", &vault)],
        &options("Obs"),
    );
    assert_eq!(
        paths_of(&r),
        [
            "Obs/Baza.base",
            "Obs/Projekty/Dom.md",
            "Obs/Tablica.canvas",
            "assets/Obs/obrazy/plan.png",
        ]
    );

    // Canvas stays in place, preserves all JSON Canvas 1.0 + Advanced Canvas fields, and rewrites paths.
    let imported_canvas = text_at(&r, "Obs/Tablica.canvas");
    assert!(imported_canvas.contains("\"Obs/Projekty/Dom.md\""));
    assert!(imported_canvas.contains("\"assets/Obs/obrazy/plan.png\""));
    assert!(imported_canvas.contains("\"type\": \"group\""));
    assert!(imported_canvas.contains("\"type\": \"link\""));
    assert!(imported_canvas.contains("\"subpath\": \"#Koszty\""));
    assert!(imported_canvas.contains("\"styleAttributes\""));
    assert!(imported_canvas.contains("\"fromSide\": \"right\""));
    assert!(imported_canvas.contains("\"toEnd\": \"arrow\""));

    // Base stays in place and updates folder/path filters.
    let imported_base = text_at(&r, "Obs/Baza.base");
    assert!(imported_base.contains("file.inFolder(\"Obs/Projekty\")"));
    assert!(imported_base.contains("file.path != \"Obs/Projekty/Dom.md\""));

    // Note retains OFM syntax including image sizing, callouts, footnotes, highlights, comments.
    let imported_note = text_at(&r, "Obs/Projekty/Dom.md");
    assert!(imported_note.contains("![[assets/Obs/obrazy/plan.png|300x200]]"));
    assert!(imported_note.contains("==ważne== %%sekret%% [^1]"));
    assert!(imported_note.contains("> [!tip]- Wskazówka"));
    assert!(imported_note.contains("[^1]: Przypis końcowy"));

    // All allowlisted `.obsidian/` metadata files and top-level CSS snippets are imported cleanly.
    let cfg_paths: Vec<&str> = r.config_files.iter().map(|f| f.path.as_str()).collect();
    for expected in [
        ".brulion/types.json",
        ".brulion/bookmarks.json",
        ".brulion/graph.json",
        ".brulion/hotkeys.json",
        ".brulion/unique-note.json",
        ".brulion/appearance.json",
        ".brulion/obsidian-compat.json",
        ".brulion/snippets/moje-style.css",
    ] {
        assert!(
            cfg_paths.contains(&expected),
            "missing {expected} in {cfg_paths:?}"
        );
    }
    assert!(!cfg_paths.iter().any(|p| p.contains("nested")));

    let bm = std::str::from_utf8(
        &r.config_files
            .iter()
            .find(|f| f.path == ".brulion/bookmarks.json")
            .unwrap()
            .data,
    )
    .unwrap();
    assert!(bm.contains("Obs/Projekty/Dom.md"));
    assert!(bm.contains("\"Obs/Projekty\""));

    let gr = std::str::from_utf8(
        &r.config_files
            .iter()
            .find(|f| f.path == ".brulion/graph.json")
            .unwrap()
            .data,
    )
    .unwrap();
    assert!(gr.contains("path:Obs/Projekty"));
    assert!(gr.contains("path:\\\"Obs/Projekty\\\""));
}

#[test]
fn obsidian_zip_attachment_stays_attachment() {
    // A .zip attached to a note of a vault is an attachment, not part of the export (only an
    // archive of archives — Notion's multi-part export — is unpacked level by level).
    let attached = zip_bytes(&[entry("wewnątrz.md", b"nie importuj")]);
    let vault = zip_bytes(&[
        entry(".obsidian/app.json", b"{}"),
        entry("Notatka.md", b"Kopia: [[kopia.zip]]"),
        entry("pliki/kopia.zip", &attached),
    ]);
    let r = import_with("obsidian", &[bytes("vault.zip", &vault)], &options("O"));
    assert_eq!(paths_of(&r), ["O/Notatka.md", "assets/O/pliki/kopia.zip"]);
    assert_eq!(
        file_at(&r, "assets/O/pliki/kopia.zip").unwrap().data,
        attached
    );
    // Archives of archives are still unpacked.
    let outer = zip_bytes(&[
        entry("Part-1.zip", &zip_bytes(&[entry("a.md", b"A")])),
        entry("Part-2.zip", &zip_bytes(&[entry("b.md", b"B")])),
    ]);
    let mut warnings = Vec::new();
    let prepared = prepare_import_files(
        &[bytes("Export.zip", &outer)],
        &mut warnings,
        &ZipReadOptions::default(),
    );
    let got: Vec<&str> = prepared.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(got, ["a.md", "b.md"]);
}

#[test]
fn prepared_from_disk_stages_large_attachments_and_imports() {
    // An exported Obsidian vault on disk: notes in memory, a large picture unpacked into the
    // staging folder and passed on as a file — never read by the importer.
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
    let mut warnings = Vec::new();
    let prepared = prepare_import_files(
        &[InputFile::on_disk_file("Sejf.zip", &archive, size)],
        &mut warnings,
        &limits,
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(std::path::Path::new(&archive).exists()); // the picked file itself is never removed
    let picture = prepared
        .iter()
        .find(|f| f.path == "Sejf/zdjęcia/plaża w Łebie.jpg")
        .expect("the picture");
    assert!(picture.on_disk());
    assert_eq!(picture.size(), photo.len() as i64);
    let registry = brulion_io::importers::builtin_registry();
    assert_eq!(
        registry
            .detect_importer(&prepared, true)
            .map(|i| i.id().to_owned()),
        Some("obsidian".to_owned())
    );
    let o = ImportOptions {
        input_prepared: true,
        ..options("Import/Obsidian")
    };
    let r = import_with("obsidian", &prepared, &o);
    assert_eq!(
        paths_of(&r),
        [
            "Import/Obsidian/Wakacje nad morzem.md",
            "assets/Obsidian/zdjęcia/plaża w Łebie.jpg"
        ]
    );
    let copied = file_at(&r, "assets/Obsidian/zdjęcia/plaża w Łebie.jpg").unwrap();
    assert!(copied.data.is_empty());
    assert_eq!(copied.file, picture.file);
    assert_eq!(copied.size(), photo.len() as i64);
    assert!(text_at(&r, "Import/Obsidian/Wakacje nad morzem.md").contains("plaża w Łebie.jpg"));
    // Run again (the options changed): the prepared input is not unpacked a second time.
    let staged_files = staging.files();
    import_with("obsidian", &prepared, &o);
    assert_eq!(staging.files(), staged_files);
}

// --- Bear -------------------------------------------------------------------------------------

#[test]
fn bear_bundles() {
    let backup = zip_bytes(&[
        entry(
            "Lista zakupów.textbundle/text.md",
            "# Lista zakupów\n#zakupy/dom #multi word tag# ::ważne:: (#inny tag#)\n![](assets/foto%20a.jpg)\n`#not a tag#`\n```\n#code tag#\n```\n".as_bytes(),
        ),
        entry("Lista zakupów.textbundle/assets/foto a.jpg", b"JPG"),
        entry(
            "Lista zakupów.textbundle/info.json",
            br#"{"net.shinyfrog.bear": {"creationDate": "2026-10-14T08:00:00Z", "modificationDate": "2026-10-15T10:30:00Z"}}"#,
        ),
        entry("Inna.md", b"#a b c# tekst"),
    ]);
    let r = import_with(
        "bear",
        &[bytes("Bear Notes.bear2bk", &backup)],
        &options(""),
    );
    assert_eq!(
        paths_of(&r),
        [
            "Inna.md",
            "Lista zakupów.md",
            "assets/Bear/Lista zakupów/foto a.jpg"
        ]
    );
    let note = text_at(&r, "Lista zakupów.md");
    let fm = frontmatter_of(&note);
    assert_eq!(
        fm.get("created").map(Value::to_qstring).as_deref(),
        Some("2026-10-14 10:00")
    );
    assert_eq!(
        fm.get("updated").map(Value::to_qstring).as_deref(),
        Some("2026-10-15 12:30")
    );
    assert_eq!(
        body_of(&note),
        "# Lista zakupów\n#zakupy/dom #[[multi word tag]] ==ważne== (#[[inny tag]])\n![](assets/Bear/Lista%20zakupów/foto%20a.jpg)\n`#not a tag#`\n```\n#code tag#\n```\n"
    );
    assert_eq!(text_at(&r, "Inna.md"), "#[[a b c]] tekst");
}

// --- HTML -------------------------------------------------------------------------------------

#[test]
fn html_site() {
    let files = [
        text(
            "site/index.html",
            "<html><head><title>Strona główna</title></head><body><h1>Strona główna</h1><p>Zobacz <a href=\"o-nas.html#zespol\">O nas</a> i <a href=\"pliki/cennik.pdf\">cennik</a>.</p><p><img src=\"img/logo.png\"><img src=\"data:image/png;base64,iVBORw0KGgo=\"><img src=\"https://x.org/a.png\" alt=\"Zew\"><img src=\"brak.png\" alt=\"brak\"></p></body></html>",
        ),
        text("site/o-nas.html", "<h1>o-nas</h1><p>Zespół</p>"),
        bytes("site/img/logo.png", b"LOGO"),
        bytes("site/pliki/cennik.pdf", b"%PDF"),
        text("site/style.css", "p{}"),
    ];
    let r = import_with("html", &files, &options("Web"));
    assert_eq!(
        paths_of(&r),
        [
            "Web/index.md",
            "Web/o-nas.md",
            "assets/Web/cennik.pdf",
            "assets/Web/index-1.png",
            "assets/Web/logo.png"
        ]
    );
    let index = text_at(&r, "Web/index.md");
    assert_eq!(
        frontmatter_of(&index)
            .get("aliases")
            .map(Value::to_string_list),
        Some(strings(&["Strona główna"]))
    );
    assert_eq!(
        body_of(&index),
        "Zobacz [[Web/o-nas|O nas]] i [[assets/Web/cennik.pdf|cennik]].\n\n![[assets/Web/logo.png]]![[assets/Web/index-1.png]]![Zew](https://x.org/a.png)brak\n"
    );
    assert_eq!(text_at(&r, "Web/o-nas.md"), "Zespół\n");
    assert_eq!(
        file_at(&r, "assets/Web/index-1.png").unwrap().data,
        brulion_qt::base64::decode_lenient(b"iVBORw0KGgo=")
    );
    assert_eq!(r.warnings.len(), 1); // brak.png
}

#[test]
fn html_dollars_show_as_written() {
    // Dollars of a web page are text (SYNTAX §11): prices never pair into a formula in the
    // imported note, in the editor or the export; code keeps its dollars as written.
    let r = import_with(
        "html",
        &[text(
            "ceny.html",
            "<p>Cena $10, <i>Netflix</i> 15$</p><p>$5 i $10</p><ul><li>Wzór $x$ i <code>$y$</code></li></ul>",
        )],
        &options(""),
    );
    let note = text_at(&r, "ceny.md");
    assert_eq!(
        body_of(&note),
        "Cena \\$10, *Netflix* 15$\n\n$5 i $10\n\n- Wzór \\$x$ i `$y$`\n"
    );
    for exported in [false, true] {
        assert_eq!(
            shown_text(&body_of(&note), exported),
            "Cena $10, Netflix 15$\n$5 i $10\nWzór $x$ i $y$",
            "exported: {exported}"
        );
    }
}

#[test]
fn html_legacy_charset() {
    // Polish pages saved by old browsers: windows-1250 declared in a <meta> tag.
    let page = legacy(
        "<html><head><meta http-equiv=\"Content-Type\" content=\"text/html; charset=windows-1250\"><title>Zażółć</title></head><body><p>Gęślą jaźń ĄĆĘŁŃÓŚŹŻ</p></body></html>",
        TextEncoding::Windows1250,
    );
    let r = import_with("html", &[bytes("stara.html", &page)], &options(""));
    let note = text_at(&r, "stara.md");
    assert_eq!(body_of(&note), "Gęślą jaźń ĄĆĘŁŃÓŚŹŻ\n");
    assert_eq!(
        frontmatter_of(&note)
            .get("aliases")
            .map(Value::to_string_list),
        Some(strings(&["Zażółć"]))
    );
}

#[test]
fn html_data_uri_text() {
    // Non-base64 data: URIs carry UTF-8 text (SVG drawings, …).
    let r = import_with(
        "html",
        &[text(
            "a.html",
            "<p><img src=\"data:image/svg+xml;utf8,%3Csvg%3E%C5%BC ż%3C/svg%3E\"></p>",
        )],
        &options(""),
    );
    assert_eq!(
        file_at(&r, "assets/HTML/a-1.svg")
            .map(|f| f.data.clone())
            .unwrap_or_default(),
        "<svg>ż ż</svg>".as_bytes()
    );
}

#[test]
fn html_garbage() {
    let garbage: Vec<u8> = (0..4000).map(|i| ((i * 37) % 256) as u8).collect();
    let r = import_with(
        "html",
        &[bytes("zły.html", &garbage), text("pusty.htm", "")],
        &options(""),
    );
    assert_eq!(paths_of(&r), ["pusty.md", "zły.md"]);
}
