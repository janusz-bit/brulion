//! Integration tests for `exportcontroller` (ported from `tests/app/io/tst_appio_export.cpp` and
//! `tests/app/io/tst_appio_pageexport.cpp`).

use std::fs;

use brulion_app_io::exportcontroller::{
    ExportController, ExportEvent, ExportState, select_export_files,
};
use brulion_app_io::host::{ExportPlatformHost, PlatformKind, local_file_url};
use brulion_app_io::testing::{
    FakeExportPlatform, FakePaperRenderer, FakeWebPictureHost, FakeWorkspace, TempDir,
};
use brulion_io::paperdoc::SharedRenderer;
use brulion_io::zip::{ZipReadOptions, read_zip};
use brulion_markdown::TagStyle;
use brulion_qurl::Url;
use brulion_vault::types::FileStat;
use jiff::civil::DateTime;

const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x60, 0x00, 0x00, 0x00,
    0x02, 0x00, 0x01, 0xE2, 0x21, 0xBC, 0x33, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

const TINY_GIF: &[u8] = b"GIF89a\x01\x00\x01\x00\x00\x00\x00;";

fn zip_paths(zip: &[u8]) -> Vec<String> {
    let mut warnings = Vec::new();
    let mut out: Vec<String> = read_zip(zip, &mut warnings, &ZipReadOptions::default())
        .into_iter()
        .map(|e| e.path)
        .collect();
    out.sort();
    out
}

fn sample_workspace() -> FakeWorkspace {
    let mut ws = FakeWorkspace::new("Mój brulion");
    ws.now_local = DateTime::constant(2026, 10, 15, 9, 30, 0, 0);
    ws.put_text(
        "journals/2026-10-14.md",
        "- [ ] Zadzwonić do Łucji 📅 2026-10-16\n- spotkanie ⏰ 2026-10-15 18:00\n",
    );
    ws.put_text(
        "Projekty/Remont.md",
        "# Remont\n- [ ] kupić farbę\n- ![[assets/kuchnia.jpg]]\n- [[Zakupy]]\n",
    );
    ws.put_text("Projekty/Ogród/Grządki.md", "- marchew, pietruszka\n");
    ws.put_text("Zakupy.md", "- mleko\n- ![[paragon.png]]\n");
    ws.put_binary("assets/kuchnia.jpg", b"JPEG");
    ws.put_binary("assets/paragon.png", TINY_PNG);
    ws.put_binary("assets/niepotrzebne.png", b"PNG2");
    ws.put_text(
        ".brulion/config.json",
        "{\"journalsFolder\": \"journals\"}\n",
    );
    ws
}

#[test]
fn formats_and_chosen_format() {
    let renderer: Option<SharedRenderer> = Some(FakePaperRenderer::shared());
    let mut c = ExportController::default();
    let formats = c.formats(renderer.clone());
    let ids: Vec<&str> = formats.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "markdown-zip",
            "obsidian-zip",
            "logseq-zip",
            "html-site",
            "html-single",
            "pdf",
            "docx",
            "pandoc",
            "json",
            "ics",
            "opml",
            "tasks-csv",
        ]
    );
    for f in &formats {
        assert!(!f.description.is_empty());
        assert!(f.ext.starts_with('.'));
    }

    c.set_format("nie-ma", renderer.clone());
    assert_eq!(c.format(), "markdown-zip");
    c.set_scope("cokolwiek");
    assert_eq!(c.scope(), "vault");
    assert!(!c.summary().valid);

    c.set_format("pdf", renderer.clone());
    let chosen = c.chosen_format(renderer.clone()).expect("pdf format");
    assert_eq!(chosen.id, "pdf");
    assert_eq!(chosen.ext, ".pdf");
    assert!(!chosen.name.is_empty());

    // markdown-file has no format card row of its own
    c.set_format("markdown-file", renderer.clone());
    assert_eq!(c.format(), "markdown-file");
    assert!(c.chosen_format(renderer).is_none());
}

#[test]
fn select_export_files_cases() {
    let files = vec![
        FileStat::new("Projekty", true, 0, 0),
        FileStat::new("Projekty/Remont.md", false, 100, 0),
        FileStat::new("Projekty/Ogród", true, 0, 0),
        FileStat::new("Projekty/Ogród/Grządki.md", false, 20, 0),
        FileStat::new("Zakupy.md", false, 30, 0),
        FileStat::new("assets/kuchnia.jpg", false, 1000, 0),
        FileStat::new("assets/paragon.png", false, 500, 0),
        FileStat::new("assets/niepotrzebne.png", false, 7, 0),
    ];
    let links = |p: &str| -> Vec<String> {
        if p == "Projekty/Remont.md" {
            vec![
                "assets/kuchnia.jpg".to_owned(),
                "Zakupy.md".to_owned(),
                String::new(),
            ]
        } else if p == "Zakupy.md" {
            vec![
                "assets/paragon.png".to_owned(),
                "assets/nie-ma.png".to_owned(),
            ]
        } else {
            Vec::new()
        }
    };

    let cases: &[(&str, &str, &str, &[&str])] = &[
        (
            "vault",
            "",
            "",
            &[
                "Projekty/Ogród/Grządki.md",
                "Projekty/Remont.md",
                "Zakupy.md",
                "assets/kuchnia.jpg",
                "assets/niepotrzebne.png",
                "assets/paragon.png",
            ],
        ),
        (
            "folder",
            "Projekty",
            "",
            &[
                "Projekty/Ogród/Grządki.md",
                "Projekty/Remont.md",
                "assets/kuchnia.jpg",
            ],
        ),
        (
            "folder",
            "Projekty/Ogród/",
            "",
            &["Projekty/Ogród/Grządki.md"],
        ),
        (
            "page",
            "",
            "Zakupy.md",
            &["Zakupy.md", "assets/paragon.png"],
        ),
        ("page", "", "Nie ma.md", &[]),
        ("folder", "Proj", "", &[]),
    ];

    for &(scope, folder, page, expected) in cases {
        let sel = select_export_files(&files, scope, folder, page, Some(&links));
        let mut got = sel.paths.clone();
        got.sort();
        let mut exp: Vec<String> = expected.iter().map(|s| (*s).to_owned()).collect();
        exp.sort();
        assert_eq!(got, exp, "scope={scope} folder={folder} page={page}");
        let pages = exp.iter().filter(|p| p.ends_with(".md")).count();
        assert_eq!(sel.pages, pages);
        assert_eq!(sel.attachments, exp.len() - pages);
    }
}

#[test]
fn whole_vault_zip_and_save() {
    let ws = sample_workspace();
    let mut web = FakeWebPictureHost::default();
    let mut platform = FakeExportPlatform::default();
    let tmp = TempDir::new("export-zip");
    platform.write_to_disk = true;

    let mut c = ExportController::default();
    c.set_read_chunk(2);
    c.update_summary(Some(&ws));
    assert!(c.summary().valid);
    assert_eq!(c.summary().pages, 4);
    assert_eq!(c.summary().attachments, 3);
    assert!(c.folders(Some(&ws)).contains(&"Projekty/Ogród".to_owned()));

    let _ = c.take_events();
    c.prepare(Some(&ws));
    assert_eq!(c.state(), ExportState::Preparing);
    c.run_to_completion(Some(&ws), &mut web, &mut platform);
    assert_eq!(c.state(), ExportState::Ready);
    let progress_events = c
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, ExportEvent::ProgressChanged { .. }))
        .count();
    assert!(progress_events >= 4);
    assert!(c.file_name().ends_with(".zip"));
    assert!(!c.file_size_text().is_empty());

    let entries = zip_paths(&c.files()[0].data);
    assert!(entries.len() >= 7);
    assert!(
        entries
            .iter()
            .any(|e| e.ends_with("journals/2026-10-14.md"))
    );
    assert!(entries.iter().any(|e| e.ends_with(".brulion/config.json")));

    let target = tmp.file_path("eksport/kopia zapasowa.zip");
    assert!(c.save_to(&Url::new(&local_file_url(&target)), &mut platform));
    assert_eq!(c.state(), ExportState::Saved);
    assert!(fs::metadata(&target).unwrap().len() > 0);
    assert_eq!(c.saved_to(), target);

    // Changing an option discards produced file
    c.set_scope("page");
    assert_eq!(c.state(), ExportState::Idle);
    assert!(c.files().is_empty());
}

#[test]
fn folder_page_tag_tints_and_markdown_file() {
    let mut ws = sample_workspace();
    ws.tag_styles
        .insert("pilne".to_owned(), TagStyle::new("danger", true, true));
    ws.put_text("Zadania.md", "- Zapłacić czynsz #pilne\n- Zwykły blok\n");
    let mut web = FakeWebPictureHost::default();
    let mut platform = FakeExportPlatform::default();

    let mut c = ExportController::default();
    c.set_scope("folder");
    c.update_summary(Some(&ws));
    assert!(!c.summary().valid);
    assert!(!c.summary().error.is_empty());

    c.set_folder("Projekty");
    c.update_summary(Some(&ws));
    assert_eq!(c.summary().files, 3);
    assert_eq!(c.summary().attachments, 1);
    c.prepare(Some(&ws));
    c.run_to_completion(Some(&ws), &mut web, &mut platform);
    assert_eq!(c.state(), ExportState::Ready);
    assert_eq!(zip_paths(&c.files()[0].data).len(), 3);
    assert!(c.file_name().starts_with("Projekty"));

    // Single page HTML with tag tints
    c.set_scope("page");
    c.set_page("Zadania.md");
    c.set_format("html-single", platform.paper_renderer());
    c.prepare(Some(&ws));
    c.run_to_completion(Some(&ws), &mut web, &mut platform);
    assert_eq!(c.state(), ExportState::Ready);
    let html = String::from_utf8_lossy(&c.files()[0].data);
    assert!(html.contains("border-left:3px solid #b23c31"));
    assert!(html.contains("<li>Zwykły blok"));

    // markdown-file requires page scope
    c.set_scope("vault");
    c.set_format("markdown-file", platform.paper_renderer());
    c.update_summary(Some(&ws));
    assert!(!c.summary().valid);
    c.set_scope("page");
    c.set_page("Zakupy.md");
    c.update_summary(Some(&ws));
    assert!(c.summary().valid);
    c.prepare(Some(&ws));
    c.run_to_completion(Some(&ws), &mut web, &mut platform);
    assert_eq!(c.state(), ExportState::Ready);
    assert_eq!(c.file_name(), "Zakupy.md");
    assert_eq!(c.files()[0].data, b"- mleko\n- ![[paragon.png]]\n");

    // Missing page fails
    c.set_page("Nie ma.md");
    c.prepare(Some(&ws));
    assert_eq!(c.state(), ExportState::Error);
}

#[test]
fn password_protected_single_html() {
    let mut ws = FakeWorkspace::new("Święta");
    ws.put_text("Zakupy na święta.md", "- mleko i jabłka\n- żółty ser\n");
    let mut web = FakeWebPictureHost::default();
    let mut platform = FakeExportPlatform::default();

    let mut c = ExportController::default();
    c.set_protect_iterations(1000);
    c.set_scope("page");
    c.set_page("Zakupy na święta.md");
    c.set_format("html-single", platform.paper_renderer());
    assert!(c.protect_apply());
    assert!(!c.protect());

    c.set_protect(true);
    c.prepare(Some(&ws));
    assert_eq!(c.state(), ExportState::Error);

    c.set_password("Źdźbło trawy na łące");
    assert!(c.has_password());
    c.prepare(Some(&ws));
    c.run_to_completion(Some(&ws), &mut web, &mut platform);
    assert_eq!(c.state(), ExportState::Ready);
    let locked = c.files()[0].data.clone();
    let lock_html = String::from_utf8_lossy(&locked);
    assert!(lock_html.contains("id=\"brulion-sealed\""));
    for word in ["mleko", "jabłka", "żółty", "Zakupy", "święta"] {
        assert!(!lock_html.contains(word), "leaked plaintext word: {word}");
    }

    // Second run generates a fresh salt -> different bytes
    c.prepare(Some(&ws));
    c.run_to_completion(Some(&ws), &mut web, &mut platform);
    assert_ne!(c.files()[0].data, locked);

    // Changing password drops result
    c.set_password("inne hasło");
    assert_eq!(c.state(), ExportState::Idle);
    assert!(c.files().is_empty());

    // Turning off protection yields plain HTML
    c.set_protect(false);
    c.prepare(Some(&ws));
    c.run_to_completion(Some(&ws), &mut web, &mut platform);
    assert!(String::from_utf8_lossy(&c.files()[0].data).contains("mleko i jabłka"));
}

#[test]
fn suggested_save_export_folder_browser_and_android() {
    let mut ws = FakeWorkspace::new("Notatnik");
    ws.put_text("Plany 100% – żółw/Grządki.md", "- [ ] podlać marchew\n");
    let mut web = FakeWebPictureHost::default();
    let tmp = TempDir::new("export-folder");
    let mut platform = FakeExportPlatform {
        default_save_folder: tmp.file_path("docs"),
        export_folder: tmp.file_path("exports"),
        write_to_disk: true,
        ..FakeExportPlatform::default()
    };

    let mut c = ExportController::default();
    assert!(c.suggested_save_file(&platform).is_empty());
    c.set_scope("folder");
    c.set_folder("Plany 100% – żółw");
    c.prepare(Some(&ws));
    c.run_to_completion(Some(&ws), &mut web, &mut platform);
    assert_eq!(c.state(), ExportState::Ready);
    let suggested = c.suggested_save_file(&platform);
    assert!(suggested.starts_with("file:"));
    assert!(suggested.contains("Plany%20100%25"));
    assert!(!c.save_in_browser(&mut platform)); // desktop build

    // save_to_export_folder avoids collision
    c.set_scope("vault");
    c.set_format("tasks-csv", platform.paper_renderer());
    c.prepare(Some(&ws));
    c.run_to_completion(Some(&ws), &mut web, &mut platform);
    assert!(c.save_to_export_folder(&mut platform));
    let first = c.saved_to().to_owned();
    assert!(fs::metadata(&first).is_ok());

    c.prepare(Some(&ws));
    c.run_to_completion(Some(&ws), &mut web, &mut platform);
    assert!(c.save_to_export_folder(&mut platform));
    let second = c.saved_to().to_owned();
    assert_ne!(first, second);
    assert!(fs::metadata(second).is_ok());

    // Web platform browser download
    platform.platform = PlatformKind::Web;
    c.prepare(Some(&ws));
    c.run_to_completion(Some(&ws), &mut web, &mut platform);
    assert!(c.save_in_browser(&mut platform));
    assert_eq!(platform.browser_downloads.len(), 1);

    // Android Downloads save
    platform.platform = PlatformKind::Android;
    platform.downloads_response = Some(Ok("Zadania.csv".to_owned()));
    c.prepare(Some(&ws));
    c.run_to_completion(Some(&ws), &mut web, &mut platform);
    assert!(c.save_to_export_folder(&mut platform));
    assert_eq!(c.saved_to(), "Downloads/Zadania.csv");
}

#[test]
fn web_pictures_cache_fetch_private_and_limit() {
    let kot = "https://img.example.org/kot.png";
    let brak = "https://img.example.org/brak.png";
    let cached = "https://img.example.org/%C5%82%C4%85ka.gif";
    let page = format!("# Zwierzęta\n- ![Mój kot]({kot})\n- ![[{brak}]]\n- ![łąka]({cached})\n");
    let mut ws = FakeWorkspace::new("Test");
    ws.put_text("Zwierzęta.md", &page);
    let mut web = FakeWebPictureHost::default();
    web.insert(cached, TINY_GIF.to_vec(), "gif");
    let mut platform = FakeExportPlatform::default();

    let mut c = ExportController::default();
    c.set_format("html-single", platform.paper_renderer());
    assert!(c.web_pictures_apply());

    // Keep links: nothing requested
    c.prepare(Some(&ws));
    c.run_to_completion(Some(&ws), &mut web, &mut platform);
    assert!(web.requested.is_empty());
    let html_link = String::from_utf8_lossy(&c.files()[0].data);
    assert!(html_link.contains(kot));

    // Include copies: cached used immediately, missing requested via WebPictureHost
    c.set_web_pictures("include");
    c.prepare(Some(&ws));
    c.run_to_completion(Some(&ws), &mut web, &mut platform);
    assert_eq!(c.state(), ExportState::Preparing);
    assert_eq!(web.requested.len(), 2);
    c.on_web_picture_changed(
        kot,
        "ready",
        Some((TINY_PNG.to_vec(), "png".to_owned())),
        "",
    );
    c.on_web_picture_changed(brak, "error", None, "HTTP 404");
    c.run_to_completion(Some(&ws), &mut web, &mut platform);
    assert_eq!(c.state(), ExportState::Ready);
    let html_inc = String::from_utf8_lossy(&c.files()[0].data);
    assert!(html_inc.contains("data:image/png;base64,"));
    assert!(html_inc.contains("data:image/gif;base64,"));
    assert!(html_inc.contains(brak));
    assert_eq!(c.warnings().len(), 1);
    assert!(c.warnings()[0].contains("HTTP 404"));

    // Private hosts are never fetched
    let mut ws_priv = FakeWorkspace::new("Priv");
    ws_priv.put_text(
        "Sieć.md",
        "- ![](http://127.0.0.1/router.png)\n- ![](http://192.168.1.1/cam.png)\n",
    );
    let mut web_priv = FakeWebPictureHost::default();
    let mut c_priv = ExportController::default();
    c_priv.set_format("html-single", platform.paper_renderer());
    c_priv.set_web_pictures("include");
    c_priv.prepare(Some(&ws_priv));
    c_priv.run_to_completion(Some(&ws_priv), &mut web_priv, &mut platform);
    assert_eq!(c_priv.state(), ExportState::Ready);
    assert!(web_priv.requested.is_empty());
    assert_eq!(c_priv.warnings().len(), 1);
    assert!(c_priv.warnings()[0].contains("127.0.0.1"));
    assert!(c_priv.warnings()[0].contains("192.168.1.1"));

    // Byte limit stops caching further copies and warns with count
    let mut ws_lim = FakeWorkspace::new("Lim");
    ws_lim.put_text(
        "Żółw.md",
        "![](https://a.example.org/1.gif) ![](https://a.example.org/2.gif) ![](https://a.example.org/3.gif)\n",
    );
    let mut web_lim = FakeWebPictureHost::default();
    web_lim.insert("https://a.example.org/1.gif", TINY_GIF.to_vec(), "gif");
    web_lim.insert("https://a.example.org/2.gif", TINY_GIF.to_vec(), "gif");
    let mut c_lim = ExportController::default();
    c_lim.set_read_chunk(1);
    c_lim.set_web_picture_limit(TINY_GIF.len() as i64);
    c_lim.set_format("html-single", platform.paper_renderer());
    c_lim.set_web_pictures("include");
    c_lim.prepare(Some(&ws_lim));
    c_lim.run_to_completion(Some(&ws_lim), &mut web_lim, &mut platform);
    assert_eq!(c_lim.state(), ExportState::Ready);
    assert!(web_lim.requested.is_empty());
    assert_eq!(c_lim.warnings().len(), 1);
    assert!(c_lim.warnings()[0].starts_with("2 picture(s)"));
}

#[test]
fn paper_formats_paper_size_and_printing() {
    let mut ws = FakeWorkspace::new("Notatnik");
    ws.now_local = DateTime::constant(2026, 11, 3, 9, 30, 0, 0);
    ws.put_text(
        "Projekty/Remont kuchni.md",
        "# Remont kuchni\n\nZażółć gęślą jaźń ![[assets/blat.png]]\n",
    );
    ws.put_binary("assets/blat.png", TINY_PNG);
    let mut web = FakeWebPictureHost::default();
    let mut platform = FakeExportPlatform::default();
    let tmp = TempDir::new("export-paper");

    let mut c = ExportController::default();
    c.set_paper_size("LETTER");
    assert_eq!(c.paper_size(), "letter");
    c.set_paper_size("nie-ma");
    assert_eq!(c.paper_size(), "a4");

    // PDF and DOCX exports
    for (fmt, magic) in [("pdf", &b"%PDF-"[..]), ("docx", &b"PK"[..])] {
        c.set_scope("page");
        c.set_page("Projekty/Remont kuchni.md");
        c.set_format(fmt, platform.paper_renderer());
        c.prepare(Some(&ws));
        c.run_to_completion(Some(&ws), &mut web, &mut platform);
        assert_eq!(c.state(), ExportState::Ready);
        assert_eq!(c.file_name(), format!("Remont kuchni-2026-11-03.{fmt}"));
        assert!(c.files()[0].data.starts_with(magic));
        if fmt == "docx" {
            let paths = zip_paths(&c.files()[0].data);
            assert!(paths.contains(&"word/media/image1.png".to_owned()));
        }
    }

    // Print to PDF file on desktop
    let pdf_out = tmp.file_path("wydruk.pdf");
    c.set_print_to_file(&pdf_out);
    c.print(Some(&ws), &platform);
    c.run_to_completion(Some(&ws), &mut web, &mut platform);
    assert_eq!(c.state(), ExportState::Printed);
    assert!(fs::read(pdf_out).unwrap().starts_with(b"%PDF-"));

    // Print unavailable
    platform.print_available = false;
    c.print(Some(&ws), &platform);
    assert_eq!(c.state(), ExportState::Error);
}
