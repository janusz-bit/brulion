//! Robustness of the exporters (`tst_io_robust.cpp`'s `exportersSurvivePathologicalNotes`,
//! `htmlExportNeverEmitsActiveContent` and `deepOutlinesExportOnASmallStack`): nothing may crash or
//! hang, every produced path must obey the path rules, the HTML never holds active content, the
//! deepest outlines nest like the renderers. (A lone surrogate cannot occur in a Rust string: U+FFFD
//! stands in its row.)

mod common;

use brulion_io::exporter::{ExportInput, HtmlSiteOptions, run_export};
use brulion_io::exporters::{builtin_exporters, html_site_files};
use brulion_io::{FileEntry, ZipReadOptions, read_zip};
use brulion_qxml::{Reader, TokenType};
use jiff::civil::date;

fn text(path: &str, content: &str) -> FileEntry {
    FileEntry::new(path, content.as_bytes().to_vec())
}

/// Text a hostile note could contain.
fn pathological_texts() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    out.push(format!("{}{}", "[[".repeat(5000), "]]".repeat(10)));
    out.push(format!("{}x", "((".repeat(5000)));
    out.push(format!("{}deep quote", "> ".repeat(300)));
    let mut list = String::new();
    for i in 0..300 {
        list.push_str(&format!("{}- [ ] item {i}\n", "\t".repeat(i)));
    }
    out.push(list);
    out.push("```\nunclosed fence\n[[link]]\n".to_owned());
    out.push(format!("---\nkey: {}\n", "[".repeat(500)));
    out.push("#".repeat(10000));
    out.push("*_~=".repeat(5000));
    out.push(
        "- TODO 📅 2026-13-45 ⏰ 9999-99-99 🔁 every ⏳ ⏫⏫⏫ ^ ^^ ^-\n  SCHEDULED: <".repeat(200),
    );
    out.push("\u{FFFD}lone surrogate [[a\u{FFFD}]]".to_owned());
    out.push("nul\u{0}byte [[x]]".to_owned());
    out.push(format!("| a | b |\n{}", "| --- |\n".repeat(1000)));
    out.push("#tag/".repeat(3000));
    out.push("![[](()))]]![](<>)[](#)[^]^^__**~~==%%".repeat(500));
    out.push("<script>alert(1)</script><img src=x onerror=alert(1)>".repeat(100));
    out
}

#[test]
fn exporters_survive_pathological_notes() {
    let mut input = ExportInput::default();
    for (k, t) in pathological_texts().iter().enumerate() {
        input.files.push(text(&format!("p{k}.md"), t));
        input
            .files
            .push(text(&format!("journals/2026-10-{}.md", 10 + k % 10), t));
    }
    input
        .files
        .push(FileEntry::new("assets/bin.png", vec![0xFFu8; 1000]));
    input.files.push(text("../escape.md", "[[p1]]"));
    input.now = Some(date(2026, 10, 15).at(12, 0, 0, 0));
    let registry = builtin_exporters();
    for e in registry.exporters() {
        let r = run_export(e.as_ref(), &input);
        assert_eq!(r.files.len(), 1, "{}", e.id());
        assert!(!r.files[0].data.is_empty(), "{}", e.id());
        if r.files[0].mime == "application/zip" {
            let mut warnings = Vec::new();
            let entries = read_zip(&r.files[0].data, &mut warnings, &ZipReadOptions::default());
            assert!(warnings.is_empty(), "{}: {warnings:?}", e.id());
            for f in &entries {
                assert!(!f.path.contains(".."), "{}", f.path);
            }
        }
    }
}

#[test]
fn html_export_never_emits_active_content() {
    let hostile = pathological_texts().pop().expect("a text");
    let input = ExportInput {
        files: vec![text(
            "x.md",
            &format!(
                "{hostile}\n\n[a](javascript:alert(1)) [b](data:text/html,x) \
                 <iframe src=x></iframe> ![c](vbscript:x)"
            ),
        )],
        ..ExportInput::default()
    };
    let registry = builtin_exporters();
    for id in ["html-site", "html-single"] {
        let f = run_export(registry.by_id(id).expect("exporter"), &input)
            .files
            .remove(0);
        let html = if f.mime == "application/zip" {
            let mut warnings = Vec::new();
            read_zip(&f.data, &mut warnings, &ZipReadOptions::default())
                .into_iter()
                .filter(|e| e.path.ends_with("x.html"))
                .map(|e| String::from_utf8_lossy(&e.data).into_owned())
                .next_back()
                .unwrap_or_default()
        } else {
            String::from_utf8_lossy(&f.data).into_owned()
        };
        assert!(!html.is_empty(), "{id}");
        let lower = html.to_lowercase();
        assert!(!lower.contains("<script"), "{id}");
        assert!(!lower.contains("<iframe"), "{id}");
        assert!(
            !html.contains("onerror=") || html.contains("onerror=alert(1)&gt;"),
            "{id}"
        );
        assert!(!html.contains("href=\"javascript:"), "{id}");
        assert!(!html.contains("href=\"data:text"), "{id}");
        assert!(!html.contains("src=\"vbscript:"), "{id}");
    }
    // The published site's search (htmlSiteFiles with search): its own script is the page's only
    // one.
    let options = HtmlSiteOptions { search: true };
    for e in html_site_files(&input, &options) {
        if !e.path.ends_with(".html") {
            continue;
        }
        let html = String::from_utf8_lossy(&e.data).into_owned();
        assert_eq!(
            html.to_lowercase().matches("<script").count(),
            1,
            "{}",
            e.path
        );
        assert!(
            html.contains("<script src=\"search.js\" data-root=\"\" defer></script>"),
            "{}",
            e.path
        );
        assert!(!html.to_lowercase().contains("<iframe"));
    }
}

#[test]
fn deep_outlines_export_on_a_small_stack() {
    // The OPML and Logseq exports nest like the renderers: 100 list levels, the deeper items on the
    // last one, in order, on a thread with a 1 MB stack.
    let worker = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            let mut src = String::new();
            for i in 0..3000 {
                src.push_str(&format!("{}- poziom {i}\n", " ".repeat(i)));
            }
            let input = ExportInput {
                files: vec![text("Głęboko.md", &src)],
                ..ExportInput::default()
            };
            let registry = builtin_exporters();
            let opml = run_export(registry.by_id("opml").expect("opml"), &input)
                .files
                .remove(0)
                .data;
            let logseq = run_export(registry.by_id("logseq-zip").expect("logseq"), &input)
                .files
                .remove(0)
                .data;
            (opml, logseq)
        })
        .expect("a thread");
    let (opml, logseq) = worker.join().expect("the export finished");

    // OPML: the note's outline holds the items, 100 levels deep at most.
    let outline: Vec<u16> = "outline".encode_utf16().collect();
    let text_attribute: Vec<u16> = "text".encode_utf16().collect();
    let mut r = Reader::from_bytes(&opml);
    let (mut depth, mut deepest) = (0usize, 0usize);
    let mut texts: Vec<String> = Vec::new();
    while !r.at_end() {
        match r.read_next() {
            TokenType::StartElement if r.name() == outline.as_slice() => {
                depth += 1;
                deepest = deepest.max(depth);
                texts.push(
                    r.attributes()
                        .iter()
                        .find(|a| a.qualified_name == text_attribute)
                        .map(|a| String::from_utf16_lossy(&a.value))
                        .unwrap_or_default(),
                );
            }
            TokenType::EndElement if r.name() == outline.as_slice() => depth -= 1,
            _ => {}
        }
    }
    assert!(!r.has_error());
    assert_eq!(deepest, 101);
    assert_eq!(texts.len(), 3001);
    for i in 0..3000 {
        assert_eq!(texts[i + 1], format!("poziom {i}"));
    }

    // Logseq: one bullet per item, indented by its level up to the 100th.
    let mut warnings = Vec::new();
    let entries = read_zip(&logseq, &mut warnings, &ZipReadOptions::default());
    let page = entries
        .iter()
        .find(|e| e.path.ends_with("Głęboko.md"))
        .expect("the page");
    let page_text = String::from_utf8_lossy(&page.data).into_owned();
    let lines: Vec<&str> = page_text.split('\n').filter(|l| !l.is_empty()).collect();
    assert_eq!(lines.len(), 3000);
    for (i, line) in lines.iter().enumerate() {
        assert_eq!(*line, format!("{}- poziom {i}", "\t".repeat(i.min(99))));
    }
}
