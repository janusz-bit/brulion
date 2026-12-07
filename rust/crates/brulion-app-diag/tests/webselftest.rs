//! Ports the UI-free tests of `tests/app/diag/tst_webselftest.cpp`: `stroke_facts` (all 5 `_data`
//! rows), `--selftest-*` flags, `WebPicturesSelfTest` (settle & export, timeout, editor failure
//! messages, missing page, refused when device asks, local network `"ask"`), `PenSelfTest`,
//! `PdfSelfTest`, `LinkPartsSelfTest` + `sample_link_boxes`, `ChatSelfTest`, and `MediaSelfTest`
//! + `generate_test_tone_wav`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use brulion_app_diag::selftest::{
    ChatNotification, ChatSelfTest, ExportSnapshot, LinkPartsSelfTest, LinkPartsSnapshot,
    MediaProbeInfo, MediaSelfTest, MediaSelfTestHost, PdfChipSnapshot, PdfOpenResult,
    PdfRectSnapshot, PdfSelfTest, PdfSnapshot, PenCanvasSnapshot, PenSelfTest, SelfTestEvent,
    SelfTestFlags, WebPictureStatus, WebPicturesHost, WebPicturesOptions, WebPicturesSelfTest,
    generate_test_tone_wav, parse_self_test_args, sample_link_boxes, stroke_facts,
};
use brulion_drawing::{Drawing, Element, ElementType, StrokePoint, Tool};
use brulion_io::exporter::ExportedFile;
use brulion_media::read_wav;
use brulion_qt::geom::Rect;
use brulion_qtjson::Object;
use brulion_vault::config::VaultConfig;

fn published_events(events: &[SelfTestEvent]) -> Vec<(&'static str, &Object)> {
    events
        .iter()
        .filter_map(|e| match e {
            SelfTestEvent::Publish { name, result } => Some((*name, result)),
            SelfTestEvent::Finished => None,
        })
        .collect()
}

fn picture_of<'a>(report: &'a Object, url: &str) -> &'a Object {
    let arr = report.value("pictures").as_array().expect("pictures array");
    arr.iter()
        .filter_map(|v| v.as_object())
        .find(|o| o.value("url").as_str() == Some(url))
        .expect("picture present")
}

// ---- stroke_facts (all 5 rows of tst_webselftest::strokeFacts_data) ---------------------------

#[test]
fn stroke_facts_rows() {
    struct Row {
        name: &'static str,
        pressures: &'static [f64],
        simulate: bool,
        highlighter: bool,
        width: f64,
        expected: &'static [f64], // min, max, first, last (empty -> null)
    }
    let rows = [
        Row {
            name: "pióro, nacisk 0,1→0,9",
            pressures: &[0.1, 0.35, 0.6, 0.9],
            simulate: false,
            highlighter: false,
            width: 1.0,
            expected: &[0.1, 0.9, 0.1, 0.9],
        },
        Row {
            name: "stały nacisk",
            pressures: &[0.5, 0.5, 0.5],
            simulate: true,
            highlighter: false,
            width: 2.0,
            expected: &[0.5, 0.5, 0.5, 0.5],
        },
        Row {
            name: "zakreślacz",
            pressures: &[0.3, 0.8, 0.4],
            simulate: false,
            highlighter: true,
            width: 6.0,
            expected: &[0.3, 0.8, 0.3, 0.4],
        },
        Row {
            name: "linia bez punktów",
            pressures: &[],
            simulate: true,
            highlighter: false,
            width: 1.0,
            expected: &[],
        },
        Row {
            name: "nacisk poza zakresem 1,4 / −0,3",
            pressures: &[1.4, -0.3, 0.7],
            simulate: false,
            highlighter: false,
            width: 0.5,
            expected: &[-0.3, 1.4, 1.4, 0.7],
        },
    ];
    let keys = [
        "pressureMin",
        "pressureMax",
        "pressureFirst",
        "pressureLast",
    ];
    for row in rows {
        let mut stroke = Element {
            simulate_pressure: row.simulate,
            tool: if row.highlighter {
                Tool::Highlighter
            } else {
                Tool::Pen
            },
            width: row.width,
            ..Element::default()
        };
        for (i, &p) in row.pressures.iter().enumerate() {
            stroke.points.push(StrokePoint {
                x: (10 * i) as f64,
                y: 5.0,
                pressure: p,
            });
        }
        let facts = stroke_facts(&stroke);
        assert_eq!(
            facts.value("tool").as_str(),
            Some(if row.highlighter {
                "highlighter"
            } else {
                "pen"
            }),
            "{}",
            row.name
        );
        assert_eq!(
            facts.value("simulatePressure").to_bool(),
            row.simulate,
            "{}",
            row.name
        );
        assert_eq!(
            facts.value("points").to_int(),
            row.pressures.len() as i32,
            "{}",
            row.name
        );
        assert_eq!(facts.value("width").to_double(), row.width, "{}", row.name);
        for (i, key) in keys.iter().enumerate() {
            let v = facts.value(key);
            if row.expected.is_empty() {
                assert!(v.is_null(), "{} {key}", row.name);
            } else {
                assert!(v.is_double(), "{} {key}", row.name);
                assert_eq!(v.to_double(), row.expected[i], "{} {key}", row.name);
            }
        }
    }
}

#[test]
fn self_test_arg_flags() {
    assert_eq!(parse_self_test_args(&["brulion"]), SelfTestFlags::default());
    let flags = parse_self_test_args(&[
        "brulion",
        "--selftest-webpictures",
        "--selftest-pdfauto",
        "--selftest-chat",
    ]);
    assert!(flags.web_pictures);
    assert!(flags.pdf);
    assert!(flags.pdf_auto);
    assert!(flags.chat);
    assert!(!flags.pen);
    assert!(!flags.link_parts);
    assert!(!flags.media);
    assert!(flags.has_ready_tests());
    assert!(flags.any());
}

// ---- WebPicturesSelfTest ----------------------------------------------------------------------

struct FakeWebPicturesHost {
    shown: Cell<bool>,
    scheme: RefCell<String>,
    pages: RefCell<HashMap<String, Vec<u8>>>,
    pictures: RefCell<HashMap<String, WebPictureStatus>>,
    looked_urls: RefCell<Vec<String>>,
    shown_texts: RefCell<Option<Vec<String>>>,
    ready: Cell<bool>,
    export_started: Cell<bool>,
    export_save_in_browser: Cell<bool>,
    export_snapshot: RefCell<ExportSnapshot>,
}

impl FakeWebPicturesHost {
    fn new() -> Self {
        Self {
            shown: Cell::new(true),
            scheme: RefCell::new(String::new()),
            pages: RefCell::new(HashMap::new()),
            pictures: RefCell::new(HashMap::new()),
            looked_urls: RefCell::new(Vec::new()),
            shown_texts: RefCell::new(None),
            ready: Cell::new(true),
            export_started: Cell::new(false),
            export_save_in_browser: Cell::new(false),
            export_snapshot: RefCell::new(ExportSnapshot::default()),
        }
    }
}

impl WebPicturesHost for FakeWebPicturesHost {
    fn web_pictures_shown(&self) -> bool {
        self.shown.get()
    }
    fn web_page_scheme(&self) -> String {
        self.scheme.borrow().clone()
    }
    fn read_page_bytes(&self, path: &str) -> Option<Vec<u8>> {
        self.pages.borrow().get(path).cloned()
    }
    fn vault_config(&self) -> VaultConfig {
        VaultConfig::default()
    }
    fn web_picture(&self, url: &str) -> WebPictureStatus {
        self.looked_urls.borrow_mut().push(url.to_owned());
        self.pictures
            .borrow()
            .get(url)
            .cloned()
            .unwrap_or_else(|| WebPictureStatus {
                state: "loading".to_owned(),
                ..WebPictureStatus::default()
            })
    }
    fn shown_web_picture_texts(&self) -> Option<Vec<String>> {
        self.shown_texts.borrow().clone()
    }
    fn workspace_ready(&self) -> bool {
        self.ready.get()
    }
    fn start_export(&self, _format: &str, _scope: &str, _web_pictures_mode: &str) {
        self.export_started.set(true);
    }
    fn save_export_in_browser(&self) -> bool {
        self.export_save_in_browser.get()
    }
    fn export_snapshot(&self) -> ExportSnapshot {
        self.export_snapshot.borrow().clone()
    }
}

#[test]
fn web_pictures_settle_and_export() {
    let host = FakeWebPicturesHost::new();
    *host.scheme.borrow_mut() = "https".to_owned();
    let ok = "http://127.0.0.1:8080/łąka.png";
    let http = "http://127.0.0.1:9999/x.png";
    let https = "https://127.0.0.1:9999/zdj%C4%99cie.png";
    let missing = "http://127.0.0.1:8080/brak.png";
    let page = "http://127.0.0.1:8080/strona.html";
    let journal = format!(
        "- Łąka: ![łąka]({ok})\n- ![obraz]({http})\n- ![zdjęcie]({https})\n- ![brak]({missing})\n\
         - ![strona]({page})\n- zwykły tekst, zażółć gęślą jaźń\n"
    );
    host.pages
        .borrow_mut()
        .insert("journals/2026-10-14.md".to_owned(), journal.into_bytes());
    {
        let mut pics = host.pictures.borrow_mut();
        pics.insert(
            ok.to_owned(),
            WebPictureStatus {
                state: "ready".to_owned(),
                error: String::new(),
                format: "png".to_owned(),
                width: 64,
                height: 48,
            },
        );
        pics.insert(
            http.to_owned(),
            WebPictureStatus {
                state: "failed".to_owned(),
                error: "http:// blocked on https://".to_owned(),
                ..WebPictureStatus::default()
            },
        );
        pics.insert(
            https.to_owned(),
            WebPictureStatus {
                state: "failed".to_owned(),
                error: "127.0.0.1 blocked (CORS)".to_owned(),
                ..WebPictureStatus::default()
            },
        );
        pics.insert(
            missing.to_owned(),
            WebPictureStatus {
                state: "failed".to_owned(),
                error: "HTTP 404".to_owned(),
                ..WebPictureStatus::default()
            },
        );
        pics.insert(
            page.to_owned(),
            WebPictureStatus {
                state: "failed".to_owned(),
                error: "127.0.0.1 is not a picture".to_owned(),
                ..WebPictureStatus::default()
            },
        );
    }

    let mut test = WebPicturesSelfTest::new(WebPicturesOptions {
        page: "journals/2026-10-14.md".to_owned(),
        ui_grace_ms: 0,
        settle_ms: 20_000,
        ..WebPicturesOptions::default()
    });
    test.start(&host, 1000);
    // Tick once to start export once workspace is ready.
    test.tick(&host, 1250);
    assert!(host.export_started.get());
    *host.export_snapshot.borrow_mut() = ExportSnapshot {
        state: "ready".to_owned(),
        error_text: String::new(),
        files: vec![ExportedFile {
            name: "Brulion.html".to_owned(),
            mime: "text/html".to_owned(),
            data: b"<html><img src=\"data:image/png;base64,AAA\"><img src=\"data:image/svg+xml;base64,BBB\"></html>"
                .to_vec(),
        }],
        warnings: vec!["127.0.0.1 warn".to_owned()],
    };
    test.on_export_state_changed(&host);
    assert!(test.is_finished());

    let events = test.take_events();
    let pub_ev = published_events(&events);
    let names: Vec<&str> = pub_ev.iter().map(|(n, _)| *n).collect();
    assert_eq!(
        names,
        vec!["brulionWebPictureSelfTest", "brulionExportSelfTest"]
    );

    let pictures = pub_ev[0].1;
    assert_eq!(
        pictures.value("page").as_str(),
        Some("journals/2026-10-14.md")
    );
    assert_eq!(pictures.value("pageScheme").as_str(), Some("https"));
    assert!(pictures.value("done").to_bool());
    assert!(!pictures.value("refused").to_bool());
    assert!(!pictures.value("timedOut").to_bool());
    assert!(!pictures.contains_key("shownTexts"));
    let all = pictures.value("pictures").as_array().expect("array");
    assert_eq!(all.len(), 5);
    assert_eq!(all[0].get("url").as_str(), Some(ok));
    let ready = picture_of(pictures, ok);
    assert_eq!(ready.value("state").as_str(), Some("ready"));
    assert_eq!(ready.value("format").as_str(), Some("png"));
    assert_eq!(ready.value("width").to_int(), 64);

    let exported = pub_ev[1].1;
    assert_eq!(exported.value("state").as_str(), Some("ready"));
    assert!(!exported.value("saved").to_bool());
    assert_eq!(exported.value("fileName").as_str(), Some("Brulion.html"));
    assert_eq!(exported.value("dataPictures").to_int(), 2);
}

#[test]
fn web_pictures_timeout_and_editor_messages_and_missing_and_refused_and_local() {
    // 1. Timeout on stalled picture.
    let host = FakeWebPicturesHost::new();
    let stalled = "http://127.0.0.1:8080/czekał.png";
    host.pages.borrow_mut().insert(
        "Strona.md".to_owned(),
        format!("![]({stalled})\n").into_bytes(),
    );
    let mut test = WebPicturesSelfTest::new(WebPicturesOptions {
        page: "Strona.md".to_owned(),
        ui_grace_ms: 100,
        settle_ms: 500,
        export_copies: false,
        ..WebPicturesOptions::default()
    });
    test.start(&host, 0);
    assert!(!test.is_finished());
    test.tick(&host, 100); // exits grace into polling
    assert!(!test.is_finished());
    test.tick(&host, 600); // 500ms in polling -> timeout
    assert!(test.is_finished());
    assert!(test.pictures_report().value("timedOut").to_bool());
    assert_eq!(
        picture_of(test.pictures_report(), stalled)
            .value("state")
            .as_str(),
        Some("loading")
    );
    assert!(test.pictures_report().value("elapsedMs").to_double() >= 500.0);

    // 2. Waits up to ui_settle_ms for editor error messages.
    let host2 = FakeWebPicturesHost::new();
    let missing = "http://127.0.0.1:8080/brak-zdjęcia.png";
    let hidden = "http://127.0.0.1:8080/ukryta-strona.html";
    host2.pages.borrow_mut().insert(
        "Strona.md".to_owned(),
        format!("- ![]({missing})\n- ![]({hidden})\n").into_bytes(),
    );
    host2.pictures.borrow_mut().insert(
        missing.to_owned(),
        WebPictureStatus {
            state: "failed".to_owned(),
            error: "HTTP 404".to_owned(),
            ..WebPictureStatus::default()
        },
    );
    host2.pictures.borrow_mut().insert(
        hidden.to_owned(),
        WebPictureStatus {
            state: "failed".to_owned(),
            error: "not an image".to_owned(),
            ..WebPictureStatus::default()
        },
    );
    *host2.shown_texts.borrow_mut() = Some(vec!["HTTP 404".to_owned()]);
    let mut test2 = WebPicturesSelfTest::new(WebPicturesOptions {
        page: "Strona.md".to_owned(),
        ui_grace_ms: 0,
        ui_settle_ms: 2000,
        export_copies: false,
        ..WebPicturesOptions::default()
    });
    test2.start(&host2, 1000);
    assert!(!test2.is_finished()); // second error text never appears yet
    test2.tick(&host2, 2500);
    assert!(!test2.is_finished());
    test2.tick(&host2, 3000); // 2000 ms elapsed since settled
    assert!(test2.is_finished());
    assert!(!test2.pictures_report().value("timedOut").to_bool());
    assert_eq!(
        test2
            .pictures_report()
            .value("shownTexts")
            .as_array()
            .expect("shownTexts")
            .len(),
        1
    );

    // 3. Missing page settles immediately with empty pictures.
    let host3 = FakeWebPicturesHost::new();
    let mut test3 = WebPicturesSelfTest::new(WebPicturesOptions {
        page: "Nie ma takiej.md".to_owned(),
        export_copies: false,
        ..WebPicturesOptions::default()
    });
    test3.start(&host3, 0);
    assert!(test3.is_finished());
    assert!(test3.pictures_report().value("done").to_bool());
    assert!(!test3.pictures_report().value("timedOut").to_bool());
    assert!(
        test3
            .pictures_report()
            .value("pictures")
            .as_array()
            .expect("arr")
            .is_empty()
    );

    // 4. Refused when device asks (both rows: with export, without export).
    for (export_copies, with_window) in [(true, false), (false, true)] {
        let host4 = FakeWebPicturesHost::new();
        host4.shown.set(false);
        if with_window {
            *host4.shown_texts.borrow_mut() = Some(Vec::new());
        }
        let mut test4 = WebPicturesSelfTest::new(WebPicturesOptions {
            page: "journals/2026-10-14.md".to_owned(),
            ui_grace_ms: 0,
            export_copies,
            ..WebPicturesOptions::default()
        });
        test4.start(&host4, 0);
        assert!(test4.is_finished());
        assert!(test4.pictures_report().value("refused").to_bool());
        assert!(test4.export_report().is_empty());
        assert!(host4.looked_urls.borrow().is_empty());
        assert!(!host4.export_started.get());
    }

    // 5. Local network ("ask") settles without timing out.
    let host5 = FakeWebPicturesHost::new();
    let nas = "http://127.0.0.1:8080/zdjęcie-z-NAS.png";
    host5.pages.borrow_mut().insert(
        "Strona.md".to_owned(),
        format!("- Zażółć ![NAS]({nas})\n").into_bytes(),
    );
    host5.pictures.borrow_mut().insert(
        nas.to_owned(),
        WebPictureStatus {
            state: "ask".to_owned(),
            ..WebPictureStatus::default()
        },
    );
    let mut test5 = WebPicturesSelfTest::new(WebPicturesOptions {
        page: "Strona.md".to_owned(),
        ui_grace_ms: 0,
        settle_ms: 5000,
        export_copies: false,
        ..WebPicturesOptions::default()
    });
    test5.start(&host5, 0);
    assert!(test5.is_finished());
    assert!(!test5.pictures_report().value("timedOut").to_bool());
    assert_eq!(
        picture_of(test5.pictures_report(), nas)
            .value("state")
            .as_str(),
        Some("ask")
    );
}

// ---- PenSelfTest, PdfSelfTest, LinkPartsSelfTest, ChatSelfTest, MediaSelfTest -----------------

#[test]
fn pen_reports_canvas_and_deadline() {
    let mut pen = PenSelfTest::new();
    let mut drawing = Drawing::default();
    let mut snap = PenCanvasSnapshot {
        editable: true,
        modified: false,
        stylus_seen: false,
        zoom: 1.0,
        canvas_rect: Rect {
            x: 20.0,
            y: 40.0,
            w: 400.0,
            h: 300.0,
        },
        drawing: drawing.clone(),
        stroke_screen_bounds: Vec::new(),
    };
    pen.start(Some(&snap), 0);
    let report = pen.report();
    assert!(report.value("found").to_bool());
    assert_eq!(report.value("strokeCount").to_int(), 0);
    assert_eq!(report.value("canvas").get("x").to_double(), 20.0);

    let mut freedraw = Element {
        r#type: ElementType::Freedraw,
        simulate_pressure: true,
        tool: Tool::Pen,
        width: 1.0,
        ..Element::default()
    };
    freedraw.points.push(StrokePoint {
        x: 0.0,
        y: 0.0,
        pressure: 0.5,
    });
    freedraw.points.push(StrokePoint {
        x: 240.0,
        y: 60.0,
        pressure: 0.5,
    });
    let rect_el = Element {
        r#type: ElementType::Rectangle,
        ..Element::default()
    };
    drawing.strokes = vec![freedraw, rect_el];
    snap.drawing = drawing;
    snap.modified = true;
    snap.stroke_screen_bounds = vec![
        Some(Rect {
            x: 60.0,
            y: 100.0,
            w: 240.0,
            h: 60.0,
        }),
        None,
    ];
    pen.on_content_changed(&snap);
    assert_eq!(pen.report().value("strokeCount").to_int(), 1);
    assert_eq!(pen.report().value("elements").to_int(), 2);
    assert_eq!(pen.report().value("changes").to_int(), 1);
    assert!(pen.report().value("modified").to_bool());

    // Without a canvas past deadline.
    let mut missing = PenSelfTest::new();
    missing.set_deadline_ms(300);
    missing.start(None, 0);
    assert!(missing.take_events().is_empty());
    missing.look(None, 300);
    let ev = missing.take_events();
    assert_eq!(ev.len(), 1);
    assert!(!missing.report().value("found").to_bool());
    assert_eq!(
        missing.report().value("error").as_str(),
        Some("no drawing canvas on screen")
    );
}

#[test]
fn link_parts_boxes_and_dedup() {
    let part_href = "part:1:Firma%2FAdam%20co%C5%9Btam";
    let page_href = "page:Firma%2FAdam%20co%C5%9Btam";
    let boxes = sample_link_boxes(500.0, 40.0, 30.0, 50.0, |x, y| {
        if (10.0..=24.0).contains(&y) {
            if (80.0..=140.0).contains(&x) {
                return part_href.to_owned();
            }
            if (150.0..=260.0).contains(&x) {
                return page_href.to_owned();
            }
        }
        String::new()
    });
    assert_eq!(boxes.len(), 2);
    assert_eq!(boxes[0].href, part_href);
    assert_eq!(boxes[1].href, page_href);
    assert!(boxes[0].rect.x > 30.0 + 40.0);
    assert!(boxes[0].rect.x + boxes[0].rect.w < boxes[1].rect.x);
    assert!(boxes[0].rect.y >= 50.0 && boxes[0].rect.y < 80.0);

    let mut test = LinkPartsSelfTest::new();
    let snap = LinkPartsSnapshot {
        ready: true,
        parts: boxes,
        route_view: String::new(),
        route_path: String::new(),
    };
    test.start(&snap);
    test.look(&snap); // unchanged -> not republished
    assert_eq!(test.take_events().len(), 1);
    test.look(&LinkPartsSnapshot::default());
    let ev = test.take_events();
    assert_eq!(ev.len(), 1);
    assert!(!published_events(&ev)[0].1.value("ready").to_bool());
}

#[test]
fn pdf_reports_and_open_now() {
    let mut pdf = PdfSelfTest::new();
    pdf.set_duration_ms(1000);
    let snap = PdfSnapshot {
        route_view: "page".to_owned(),
        route_path: "Notatki/Wykład.md".to_owned(),
        chip: Some(PdfChipSnapshot {
            rect: PdfRectSnapshot {
                x: 10.0,
                y: 20.0,
                w: 120.0,
                h: 30.0,
            },
            icon: "file-text".to_owned(),
            text: "wykład.pdf".to_owned(),
        }),
        link: None,
        message: String::new(),
        button: String::new(),
    };
    pdf.start(&snap, 0);
    pdf.look(&snap, 250); // unchanged
    assert_eq!(pdf.take_events().len(), 1);
    pdf.look(&snap, 1000); // duration elapsed -> stops polling
    assert!(pdf.timer_interval_ms().is_none());

    pdf.publish_open_result(
        "assets/wykład.pdf",
        &PdfOpenResult {
            opened: false,
            notices: vec!["blocked".to_owned()],
            errors: vec!["popup blocked".to_owned()],
        },
    );
    let ev = pdf.take_events();
    let pubs = published_events(&ev);
    assert_eq!(pubs[0].0, "brulionPdfOpenSelfTest");
    assert_eq!(pubs[0].1.value("path").as_str(), Some("assets/wykład.pdf"));
    assert!(!pubs[0].1.value("opened").to_bool());
}

#[test]
fn chat_reports_what_it_did() {
    let mut chat = ChatSelfTest::new();
    chat.start();
    assert!(chat.report().value("ready").to_bool());
    assert!(
        chat.report()
            .value("sent")
            .as_array()
            .expect("sent")
            .is_empty()
    );
    assert!(
        chat.report()
            .value("failures")
            .as_array()
            .expect("failures")
            .is_empty()
    );

    // Failure on new conversation.
    chat.on_state_changed(|path| {
        if path.is_empty() {
            "The assistant is off".to_owned()
        } else {
            String::new()
        }
    });
    assert_eq!(
        chat.report()
            .value("failures")
            .as_array()
            .expect("arr")
            .len(),
        1
    );

    // Conversation written twice -> listed once; notification recorded.
    let path = "AI/2026-10-14 Co wiesz o żółwiu.md";
    chat.on_written(path);
    chat.on_written(path);
    chat.on_notification_wanted(ChatNotification {
        path: path.to_owned(),
        title: "Co wiesz o żółwiu".to_owned(),
        text: "Żółw stepowy żyje długo.".to_owned(),
        question: false,
    });
    let sent = chat.report().value("sent").as_array().expect("sent");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].as_str(), Some(path));
    let notified = chat
        .report()
        .value("notified")
        .as_array()
        .expect("notified");
    assert_eq!(notified.len(), 1);
    assert_eq!(notified[0].get("title").as_str(), Some("Co wiesz o żółwiu"));
    assert_eq!(
        notified[0].get("text").as_str(),
        Some("Żółw stepowy żyje długo.")
    );
    assert!(!notified[0].get("question").to_bool());
}

struct FakeMediaHost {
    written: RefCell<HashMap<String, Vec<u8>>>,
    probed: Cell<bool>,
    played: Cell<bool>,
    engine_available: Cell<bool>,
    engine_duration_ms: Cell<i64>,
}

impl FakeMediaHost {
    fn new(available: bool) -> Self {
        Self {
            written: RefCell::new(HashMap::new()),
            probed: Cell::new(false),
            played: Cell::new(false),
            engine_available: Cell::new(available),
            engine_duration_ms: Cell::new(1000),
        }
    }
}

impl MediaSelfTestHost for FakeMediaHost {
    fn temp_wav_path(&self) -> String {
        "/tmp/brulion-media-selftest.wav".to_owned()
    }
    fn write_file(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        self.written
            .borrow_mut()
            .insert(path.to_owned(), bytes.to_vec());
        Ok(())
    }
    fn remove_file(&self, path: &str) {
        self.written.borrow_mut().remove(path);
    }
    fn probe(&self, _path: &str) {
        self.probed.set(true);
    }
    fn engine_available(&self) -> bool {
        self.engine_available.get()
    }
    fn play_muted(&self, _path: &str) {
        self.played.set(true);
    }
    fn engine_duration_ms(&self) -> i64 {
        self.engine_duration_ms.get()
    }
}

#[test]
fn media_plays_a_tone_and_cleans_up() {
    // Generated WAV decodes back to 1 second of 16 kHz mono PCM.
    let wav = generate_test_tone_wav();
    let pcm = read_wav(&wav).expect("valid wav");
    assert_eq!(pcm.sample_rate, 16_000);
    assert_eq!(pcm.channels, 1);
    assert_eq!(pcm.duration_ms(), 1000);

    // Full probe + muted playback path.
    let host = FakeMediaHost::new(true);
    let mut media = MediaSelfTest::new();
    media.start(&host);
    assert!(host.probed.get());
    assert!(host.written.borrow().contains_key(media.file_path()));
    media.on_probed(
        &host,
        &MediaProbeInfo {
            ok: true,
            duration_ms: 1000,
            has_video: false,
            error: String::new(),
        },
    );
    assert!(host.played.get());
    media.on_position(450);
    media.on_position(980);
    media.on_ended(&host);
    media.on_ended(&host); // published only once
    let ev = media.take_events();
    assert_eq!(published_events(&ev).len(), 1);
    assert!(media.report().value("ok").to_bool());
    assert_eq!(
        media.report().value("played").get("reachedMs").to_double(),
        980.0
    );
    media.cleanup(&host);
    assert!(host.written.borrow().is_empty());

    // No player in this build.
    let no_player = FakeMediaHost::new(false);
    let mut media2 = MediaSelfTest::new();
    media2.start(&no_player);
    media2.on_probed(
        &no_player,
        &MediaProbeInfo {
            ok: false,
            duration_ms: 0,
            has_video: false,
            error: "no backend".to_owned(),
        },
    );
    assert!(media2.is_done());
    assert!(!media2.report().value("ok").to_bool());
    assert_eq!(
        media2.report().value("played").get("error").as_str(),
        Some("no player in this build")
    );
}
