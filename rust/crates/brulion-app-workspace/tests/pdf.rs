//! Ports `tests/app/shell/tst_workspace_pdf.cpp` (all 8 test cases) and external file type checks.

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use brulion_app_workspace::{
    AttachmentsHook, OpenResult, PdfArea, PdfThumbnailEntry, PdfThumbnailState, PreparedDrawing,
    WorkspaceEvent, WorkspacePlatform, external_file_type, text_layer_of,
};
use brulion_attachments::{Page, PageSource, Word};
use brulion_pdfoutline::{Limits, read_annotations};
use brulion_qt::geom::Rect;

use common::{TestEnv, minimal_pdf, sample_drawing_svg};

#[derive(Debug)]
struct PdfTestPlatform {
    available: bool,
    open_result: Mutex<OpenResult>,
    opened_files: Mutex<Vec<(String, String, String)>>,
    forgotten_readers: Mutex<Vec<String>>,
    thumb_entry: Mutex<PdfThumbnailEntry>,
    wasm: bool,
}

impl Default for PdfTestPlatform {
    fn default() -> Self {
        Self {
            available: false,
            open_result: Mutex::new(OpenResult::Failed),
            opened_files: Mutex::new(Vec::new()),
            forgotten_readers: Mutex::new(Vec::new()),
            thumb_entry: Mutex::new(PdfThumbnailEntry::default()),
            wasm: false,
        }
    }
}

impl WorkspacePlatform for PdfTestPlatform {
    fn is_wasm(&self) -> bool {
        self.wasm
    }

    fn pdf_available(&self) -> bool {
        self.available
    }

    fn pdf_text_available(&self) -> bool {
        self.available
    }

    fn pdf_thumbnail(&self, _file: &str, _size: i64, _mtime: i64, _page: u32) -> PdfThumbnailEntry {
        self.thumb_entry.lock().unwrap().clone()
    }

    fn forget_pdf_reader(&self, file: &str) {
        self.forgotten_readers.lock().unwrap().push(file.to_owned());
    }

    fn open_file_externally(
        &self,
        file: &str,
        mime: &str,
        name: &str,
        _bytes: &[u8],
    ) -> OpenResult {
        self.opened_files
            .lock()
            .unwrap()
            .push((file.to_owned(), mime.to_owned(), name.to_owned()));
        *self.open_result.lock().unwrap()
    }
}

#[derive(Debug, Default)]
struct FakeAttachments {
    pages: HashMap<(String, usize), Page>,
}

impl AttachmentsHook for FakeAttachments {
    fn page(&self, file: &str, page: usize) -> Option<Page> {
        self.pages.get(&(file.to_owned(), page)).cloned()
    }
}

#[test]
fn external_file_type_allow_list_and_magic_bytes() {
    // Allowed PDF with %PDF- inside first 1024 bytes.
    let pdf = external_file_type("Lecture.PDF", b"%PDF-1.7\n...");
    assert!(pdf.allowed());
    assert_eq!(pdf.mime_type, "application/pdf");
    assert_eq!(pdf.kind, "pdf");

    // Fake PDF refused.
    assert!(!external_file_type("fake.pdf", b"<html>not a pdf</html>").allowed());

    // OOXML DOCX needs PK\x03\x04 + [Content_Types].xml + word/
    let mut docx_head = b"PK\x03\x04xxxx[Content_Types].xmlxxxxword/document.xml".to_vec();
    let docx = external_file_type("Report.docx", &docx_head);
    assert!(docx.allowed());
    assert_eq!(docx.kind, "document");
    // Renamed to .xlsx fails because xl/ is missing!
    assert!(!external_file_type("Report.xlsx", &docx_head).allowed());
    docx_head.extend_from_slice(b"xl/workbook.xml");
    assert!(external_file_type("Report.xlsx", &docx_head).allowed());

    // OpenDocument & EPUB zip with mimetype at offset 30.
    let mut odt = vec![0u8; 30];
    odt[..4].copy_from_slice(b"PK\x03\x04");
    odt.extend_from_slice(b"mimetypeapplication/vnd.oasis.opendocument.text");
    assert!(external_file_type("notes.odt", &odt).allowed());
    assert!(!external_file_type("notes.epub", &odt).allowed());

    let mut epub = vec![0u8; 30];
    epub[..4].copy_from_slice(b"PK\x03\x04");
    epub.extend_from_slice(b"mimetypeapplication/epub+zip");
    let epub_t = external_file_type("book.epub", &epub);
    assert!(epub_t.allowed());
    assert_eq!(epub_t.kind, "ebook");

    // OLE2, RTF, audio, video.
    assert!(external_file_type("old.doc", b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1rest").allowed());
    assert!(external_file_type("doc.rtf", b"{\\rtf1 hello}").allowed());
    assert!(external_file_type("song.mp3", b"ID3\x03\x00").allowed());
    assert!(external_file_type("song2.mp3", b"\xff\xfb\x90\x00").allowed());
    assert!(external_file_type("clip.mp4", b"\x00\x00\x00\x18ftypisom").allowed());
    assert!(external_file_type("voice.ogg", b"OggS\x00\x02").allowed());
    assert!(external_file_type("sound.wav", b"RIFF\x24\x00\x00\x00WAVEfmt ").allowed());
    assert!(external_file_type("hi.flac", b"fLaC\x00\x00").allowed());
    assert!(external_file_type("vid.webm", b"\x1a\x45\xdf\xa3").allowed());

    // Text files: valid UTF-8, truncated trailing multibyte UTF-8, UTF-16 BOM, reject NUL / invalid UTF-8.
    assert!(external_file_type("notes.txt", "Zażółć gęślą jaźń".as_bytes()).allowed());
    let mut cut_utf8 = "Zażółć".as_bytes().to_vec();
    cut_utf8.push(0xC4); // leading byte of 2-byte char cut by head limit
    assert!(external_file_type("cut.csv", &cut_utf8).allowed());
    assert!(external_file_type("utf16.txt", b"\xff\xfeA\x00B\x00").allowed());
    assert!(!external_file_type("bin.txt", b"hello\x00world").allowed());
    assert!(external_file_type("bad.txt", b"\xff\xfe\xff").allowed()); // BOM wins
    assert!(!external_file_type("bad2.txt", b"\x80\x81\x82").allowed());

    // Executables / scripts / HTML / missing extension are refused.
    assert!(!external_file_type("run.sh", b"#!/bin/sh").allowed());
    assert!(!external_file_type("page.html", b"<html>").allowed());
    assert!(!external_file_type("README", b"hello").allowed());
}

#[test]
fn open_in_other_app_handles_allowed_refused_blocked_no_app_and_failed() {
    let env = TestEnv::new();
    env.write_bytes("assets/slides.pdf", &minimal_pdf(1));
    env.write_bytes("assets/fake.pdf", b"not actually a pdf");
    env.write_text("assets/script.sh", "#!/bin/sh\necho hi\n");

    let mut ws = env.make_workspace();
    let plat = Arc::new(PdfTestPlatform {
        available: true,
        open_result: Mutex::new(OpenResult::Opened),
        ..PdfTestPlatform::default()
    });
    // Wrap Arc in forwarding platform so test can tweak open_result.
    #[derive(Debug)]
    struct SharedPlat(Arc<PdfTestPlatform>);
    impl WorkspacePlatform for SharedPlat {
        fn is_wasm(&self) -> bool {
            self.0.is_wasm()
        }
        fn pdf_available(&self) -> bool {
            self.0.pdf_available()
        }
        fn pdf_text_available(&self) -> bool {
            self.0.pdf_text_available()
        }
        fn pdf_thumbnail(&self, f: &str, s: i64, m: i64, p: u32) -> PdfThumbnailEntry {
            self.0.pdf_thumbnail(f, s, m, p)
        }
        fn forget_pdf_reader(&self, f: &str) {
            self.0.forget_pdf_reader(f);
        }
        fn open_file_externally(&self, f: &str, m: &str, n: &str, b: &[u8]) -> OpenResult {
            self.0.open_file_externally(f, m, n, b)
        }
    }
    ws.set_platform(Box::new(SharedPlat(Arc::clone(&plat))));
    ws.open(&env.root, &env.state_dir).unwrap();
    ws.finish_indexing();
    let _ = ws.take_events();

    assert!(ws.can_open_in_other_app("assets/slides.pdf"));
    assert!(!ws.can_open_in_other_app("assets/fake.pdf"));
    assert!(!ws.can_open_in_other_app("assets/script.sh"));
    assert!(!ws.can_open_in_other_app("../outside.pdf"));

    assert!(ws.open_in_other_app("assets/slides.pdf"));
    assert_eq!(plat.opened_files.lock().unwrap().len(), 1);

    // Fake PDF emits specific PDF error.
    assert!(!ws.open_in_other_app("assets/fake.pdf"));
    let ev = ws.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        WorkspaceEvent::ErrorOccurred(msg) if msg.contains("is not a PDF file")
    )));

    // Disallowed extension emits allow-list error.
    assert!(!ws.open_in_other_app("assets/script.sh"));
    let ev = ws.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        WorkspaceEvent::ErrorOccurred(msg) if msg.contains("does not hand")
    )));

    // Blocked in browser -> notice + returns true.
    *plat.open_result.lock().unwrap() = OpenResult::Blocked;
    assert!(ws.open_in_other_app("assets/slides.pdf"));
    let ev = ws.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        WorkspaceEvent::NoticeOccurred(msg) if msg.contains("downloaded instead")
    )));

    // NoApp -> error + returns false.
    *plat.open_result.lock().unwrap() = OpenResult::NoApp;
    assert!(!ws.open_in_other_app("assets/slides.pdf"));
    let ev = ws.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        WorkspaceEvent::ErrorOccurred(msg) if msg.contains("No app")
    )));

    // Failed -> error + returns false.
    *plat.open_result.lock().unwrap() = OpenResult::Failed;
    assert!(!ws.open_in_other_app("assets/slides.pdf"));
    let ev = ws.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        WorkspaceEvent::ErrorOccurred(msg) if msg.contains("Could not open")
    )));
}

#[test]
fn pdf_annotations_add_hit_test_edit_and_remove() {
    let env = TestEnv::new();
    env.write_bytes("assets/book.pdf", &minimal_pdf(2));
    let mut ws = env.open_workspace();

    // Invalid kind or empty areas refused.
    assert!(
        !ws.annotate_pdf("assets/book.pdf", 1, &[], "highlight", "x")
            .is_empty()
    );
    assert!(
        !ws.annotate_pdf(
            "assets/book.pdf",
            1,
            &[PdfArea {
                x: 0.1,
                y: 0.1,
                width: 0.2,
                height: 0.05
            }],
            "invalid",
            "x"
        )
        .is_empty()
    );

    // Add highlight on page 1.
    let area = PdfArea {
        x: 0.1,
        y: 0.2,
        width: 0.3,
        height: 0.05,
    };
    assert_eq!(
        ws.annotate_pdf("assets/book.pdf", 1, &[area], "highlight", "Key idea"),
        ""
    );

    // Hit-test finds the highlight.
    let hit = ws
        .pdf_annotation_at("assets/book.pdf", 1, 0.2, 0.22)
        .expect("highlight hit");
    assert_eq!(hit.kind, "highlight");
    assert_eq!(hit.text, "Key idea");

    // Edit highlight text.
    assert_eq!(
        ws.set_pdf_annotation_text("assets/book.pdf", 1, hit.index as i32, "Updated"),
        ""
    );
    let hit2 = ws
        .pdf_annotation_at("assets/book.pdf", 1, 0.2, 0.22)
        .expect("updated hit");
    assert_eq!(hit2.text, "Updated");

    // Add sticky note on page 2.
    assert_eq!(ws.add_pdf_note("assets/book.pdf", 2, 0.5, 0.5, "Check"), "");
    let note_hit = ws
        .pdf_annotation_at("assets/book.pdf", 2, 0.5, 0.5)
        .expect("note hit");
    assert_eq!(note_hit.kind, "note");
    assert_eq!(note_hit.text, "Check");

    // Remove page 1 highlight.
    assert_eq!(
        ws.remove_pdf_annotation("assets/book.pdf", 1, hit2.index as i32),
        ""
    );
    assert!(
        ws.pdf_annotation_at("assets/book.pdf", 1, 0.2, 0.22)
            .is_none()
    );

    // Out-of-range page reports error.
    assert!(
        !ws.add_pdf_note("assets/book.pdf", 99, 0.5, 0.5, "Nope")
            .is_empty()
    );
    let bytes = ws.read_attachment("assets/book.pdf");
    let anns = read_annotations(&bytes, &Limits::default());
    assert_eq!(anns.len(), 1);
    assert_eq!(anns[0].page, 2);
}

#[test]
fn drawing_on_pdf_page_embeds_after_pdf_and_lists_drawings_on_page() {
    let env = TestEnv::new();
    env.write_bytes("assets/Physics.pdf", &minimal_pdf(5));
    env.write_text("Lecture.md", "- Intro\n- ![[Physics.pdf]]\n- Summary\n");
    let mut ws = env.open_workspace();

    let svg = sample_drawing_svg(Some(("assets/Physics.pdf", 3)));
    let prepared = PreparedDrawing {
        svg,
        name: "Physics".into(),
        path: "assets/Physics.pdf".into(),
        page: 3,
        error: String::new(),
    };

    let res = ws
        .add_drawing_on_pdf_page("assets/Physics.pdf", &prepared, "Lecture.md", Some(1))
        .expect("drawing embedded");
    assert!(!res.journal);
    assert_eq!(res.note, "Lecture.md");
    assert_eq!(res.line, Some(2));
    assert!(res.path.contains("Physics p. 3.svg"));

    let note_text = ws.read("Lecture.md").unwrap();
    let lines: Vec<&str> = note_text.lines().collect();
    assert_eq!(lines[1], "- ![[Physics.pdf]]");
    assert!(lines[2].contains("Physics p. 3.svg"));
    assert_eq!(lines[3], "- Summary");

    // `note_of_drawing` finds the embedding note.
    assert_eq!(ws.note_of_drawing(&res.path, "Lecture.md"), "Lecture.md");
    assert_eq!(ws.note_of_drawing(&res.path, ""), "Lecture.md");

    // `drawings_on_pdf_page` lists the page-3 drawing and NOT page-4.
    let on_p3 = ws.drawings_on_pdf_page("assets/Physics.pdf", 3, "Lecture.md");
    assert_eq!(on_p3.len(), 1);
    assert_eq!(on_p3[0].path, res.path);
    assert!(
        ws.drawings_on_pdf_page("assets/Physics.pdf", 4, "Lecture.md")
            .is_empty()
    );

    // `add_drawing_beside` before=true inserts page 2 drawing above page 3 drawing!
    let svg2 = sample_drawing_svg(Some(("assets/Physics.pdf", 2)));
    let prep2 = PreparedDrawing {
        svg: svg2,
        name: "Physics".into(),
        path: "assets/Physics.pdf".into(),
        page: 2,
        error: String::new(),
    };
    let res2 = ws
        .add_drawing_beside(&res.path, &prep2, "Lecture.md", true)
        .expect("beside drawing");
    assert_eq!(res2.note, "Lecture.md");
    let note_after = ws.read("Lecture.md").unwrap();
    let lines_after: Vec<&str> = note_after.lines().collect();
    let idx2 = lines_after
        .iter()
        .position(|l| l.contains("Physics p. 2.svg"))
        .unwrap();
    let idx3 = lines_after
        .iter()
        .position(|l| l.contains("Physics p. 3.svg"))
        .unwrap();
    assert!(idx2 < idx3);
}

#[test]
fn drawing_on_pdf_page_falls_back_to_journal_when_no_source_note() {
    let env = TestEnv::new();
    env.write_bytes("assets/Doc.pdf", &minimal_pdf(2));
    let mut ws = env.open_workspace();

    let prepared = PreparedDrawing {
        svg: sample_drawing_svg(Some(("assets/Doc.pdf", 1))),
        name: String::new(),
        path: "assets/Doc.pdf".into(),
        page: 1,
        error: String::new(),
    };
    let res = ws
        .add_drawing_on_pdf_page("assets/Doc.pdf", &prepared, "", None)
        .expect("journal fallback");
    assert!(res.journal);
    assert_eq!(res.note, "journals/2026-05-15.md");
    assert!(
        ws.read("journals/2026-05-15.md")
            .unwrap()
            .contains("Doc p. 1.svg")
    );
}

#[test]
fn make_pdf_searchable_embeds_ocr_text_layer() {
    let env = TestEnv::new();
    env.write_bytes("assets/scan.pdf", &minimal_pdf(1));
    let mut ws = env.open_workspace();

    // Without OCR pages, returns informative error.
    let err = ws.make_pdf_searchable("assets/scan.pdf");
    assert!(err.contains("No recognized text yet"));

    // Provide OCR page via AttachmentsHook.
    let mut fake = FakeAttachments::default();
    fake.pages.insert(
        ("assets/scan.pdf".into(), 1),
        Page {
            source: PageSource::Ocr,
            text: "Hello world".into(),
            ocr_languages: "eng".into(),
            words: vec![
                Word {
                    start: 0,
                    length: 5,
                    bounds: Rect::new(0.1, 0.1, 0.2, 0.05),
                },
                Word {
                    start: 6,
                    length: 5,
                    bounds: Rect::new(0.32, 0.1, 0.2, 0.05),
                },
            ],
        },
    );
    ws.subsystems_mut().attachments = Box::new(fake);

    let layer = text_layer_of(&[(
        1,
        Page {
            source: PageSource::Ocr,
            text: "Zażółć kot".into(),
            ocr_languages: "pol".into(),
            words: vec![Word {
                start: 0,
                length: 6,
                bounds: Rect::new(0.1, 0.1, 0.2, 0.05),
            }],
        },
    )]);
    assert_eq!(layer.len(), 1);
    assert_eq!(layer[0].words[0].text, "Zażółć");

    let before_len = ws.read_attachment("assets/scan.pdf").len();
    assert_eq!(ws.make_pdf_searchable("assets/scan.pdf"), "");
    let after = ws.read_attachment("assets/scan.pdf");
    assert!(after.len() > before_len);
    assert!(after.windows(10).any(|w| w == b"BrulionOcr"));
}

#[test]
fn pdf_thumbnail_states_and_file_version() {
    let env = TestEnv::new();
    env.write_bytes("assets/report.pdf", &minimal_pdf(3));

    let mut ws = env.make_workspace();
    let plat = PdfTestPlatform {
        available: true,
        thumb_entry: Mutex::new(PdfThumbnailEntry {
            state: PdfThumbnailState::Ready,
            file: "/cache/thumb1.png".into(),
            pixel_width: 300,
            pixel_height: 400,
            pages: 3,
            page_width: 600.0,
            page_height: 800.0,
            error: String::new(),
        }),
        ..PdfTestPlatform::default()
    };
    ws.set_platform(Box::new(plat));
    ws.open(&env.root, &env.state_dir).unwrap();
    ws.finish_indexing();

    assert!(ws.pdf_viewable());
    assert!(ws.pdf_searchable());
    assert!(ws.is_pdf("assets/report.pdf"));
    assert!(!ws.file_version("assets/report.pdf").is_empty());
    assert!(!ws.file_size_text("assets/report.pdf").is_empty());

    let thumb = ws.pdf_thumbnail("assets/report.pdf", 1);
    assert_eq!(thumb.state, "ready");
    assert_eq!(thumb.pages, 3);
    assert_eq!(thumb.width, 300);
    assert!(thumb.url.starts_with("file:///"));

    let missing = ws.pdf_thumbnail("assets/missing.pdf", 1);
    assert_eq!(missing.state, "failed");
    assert!(!missing.locked);
}

#[test]
fn document_attachment_reads_as_extracted_text() {
    let env = TestEnv::new();
    env.write_bytes(
        "assets/memo.rtf",
        br"{\rtf1\ansi Hello RTF world!\par Second line.}",
    );
    env.write_bytes("assets/broken.docx", b"not a zip file");
    let mut ws = env.open_workspace();

    let text = ws.read("assets/memo.rtf").expect("rtf text");
    assert!(text.contains("Hello RTF world!"));
    assert!(text.contains("Second line."));

    let broken = ws.read("assets/broken.docx").expect("error fallback");
    assert!(broken.contains("cannot be read"));
}
