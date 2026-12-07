//! Ports `tests/app/shell/tst_workspace_pictures.cpp` (all 6 test cases).

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use brulion_app_editor::host::HostEvent;
use brulion_app_workspace::{AI_PICTURE_FILE_BYTES, MemoryCacheFs, WorkspacePlatform};
use brulion_util::pixels::{Pixels, encoded_png, make_pixels};
use brulion_vault::fs::VaultFs;
use brulion_webpicture::{Finished, NetworkError, PictureHttp, PictureRequest};

use common::{TestEnv, host_events, sample_drawing_svg, tiny_png};

type StartedLog = Rc<RefCell<Vec<(u64, String)>>>;
type AbortedLog = Rc<RefCell<Vec<u64>>>;

#[derive(Debug, Default)]
struct RecordingHttp {
    next_id: u64,
    started: StartedLog,
    aborted: AbortedLog,
}

impl PictureHttp for RecordingHttp {
    fn start(&mut self, request: &PictureRequest) -> u64 {
        self.next_id += 1;
        self.started
            .borrow_mut()
            .push((self.next_id, request.url.to_encoded()));
        self.next_id
    }

    fn abort(&mut self, id: u64) {
        self.aborted.borrow_mut().push(id);
    }
}

fn make_recording_http() -> (Box<RecordingHttp>, StartedLog, AbortedLog) {
    let started = Rc::new(RefCell::new(Vec::new()));
    let aborted = Rc::new(RefCell::new(Vec::new()));
    let http = Box::new(RecordingHttp {
        next_id: 0,
        started: Rc::clone(&started),
        aborted: Rc::clone(&aborted),
    });
    (http, started, aborted)
}

#[test]
fn web_pictures_ask_show_cache_and_failure_memory() {
    let env = TestEnv::new();
    let mut ws = env.open_workspace();
    let (http, started, _) = make_recording_http();
    ws.set_picture_http(http);
    ws.set_web_picture_cache_fs(Box::new(MemoryCacheFs::new()), "/webcache");

    // Invalid URL fails immediately.
    let bad = ws.web_picture("javascript:alert(1)");
    assert_eq!(bad.state, "failed");

    let url = "https://example.com/photo.png";
    // Default consent is off -> "ask" and no network request.
    assert_eq!(ws.web_picture(url).state, "ask");
    assert!(started.borrow().is_empty());

    // User clicks "Show".
    ws.load_web_picture(url, false);
    assert_eq!(started.borrow().len(), 1);
    let req_id = started.borrow()[0].0;
    assert_eq!(ws.web_picture(url).state, "loading");

    // Complete fetch with valid PNG bytes.
    let png = tiny_png(12, 8);
    let mut http_dummy = RecordingHttp::default();
    let events = ws.picture_fetcher_mut().on_finished(
        &mut http_dummy,
        req_id,
        Finished {
            error: NetworkError::None,
            status: 200,
            data: png.clone(),
            content_type: "image/png".into(),
            error_string: String::new(),
        },
    );
    ws.handle_web_picture_events(&events);

    let ready = ws.web_picture(url);
    assert_eq!(ready.state, "ready");
    assert_eq!(ready.format, "png");
    assert!(ready.url.starts_with("file:///"));
    let (cached_bytes, cached_fmt) = ws.web_picture_data(url).expect("cached bytes");
    assert_eq!(cached_bytes, png);
    assert_eq!(cached_fmt, "png");

    // A failing fetch remembers its error for the session until explicitly re-requested.
    let fail_url = "https://example.com/missing.png";
    ws.load_web_picture(fail_url, false);
    let fail_id = started.borrow().last().unwrap().0;
    let fail_events = ws.picture_fetcher_mut().on_finished(
        &mut http_dummy,
        fail_id,
        Finished {
            error: NetworkError::Other,
            status: 404,
            data: Vec::new(),
            content_type: String::new(),
            error_string: "Not Found".into(),
        },
    );
    ws.handle_web_picture_events(&fail_events);
    let failed = ws.web_picture(fail_url);
    assert_eq!(failed.state, "failed");
    assert!(failed.error.contains("404"));
}

#[test]
fn web_pictures_always_shown_skips_private_hosts_cancels_and_fetches_once() {
    let env = TestEnv::new();
    let mut ws = env.open_workspace();
    let (http, started, aborted) = make_recording_http();
    ws.set_picture_http(http);
    ws.set_web_picture_cache_fs(Box::new(MemoryCacheFs::new()), "/webcache");

    ws.set_web_pictures_shown(true);
    assert!(ws.web_pictures_shown());

    // Private host still waits for "Show".
    assert_eq!(ws.web_picture("http://192.168.1.5/cam.jpg").state, "ask");
    assert_eq!(ws.web_picture("http://localhost:8080/a.png").state, "ask");
    assert!(started.borrow().is_empty());

    // Public host auto-fetches.
    let pub_url = "https://cdn.example.org/pic.png";
    assert_eq!(ws.web_picture(pub_url).state, "loading");
    assert_eq!(started.borrow().len(), 1);
    let req_id = started.borrow()[0].0;

    // Turning off consent cancels auto-queued fetches!
    ws.set_web_pictures_shown(false);
    assert_eq!(aborted.borrow().as_slice(), &[req_id]);
    assert_eq!(ws.web_picture(pub_url).state, "ask");

    // Re-enabling and completing caches, then pruning prevents re-fetching automatically.
    ws.set_web_pictures_shown(true);
    ws.set_web_picture_cache_bytes(10); // smaller than any PNG -> immediately pruned!
    assert_eq!(ws.web_picture(pub_url).state, "loading");
    let req_id2 = started.borrow().last().unwrap().0;
    let mut http_dummy = RecordingHttp::default();
    let events = ws.picture_fetcher_mut().on_finished(
        &mut http_dummy,
        req_id2,
        Finished {
            error: NetworkError::None,
            status: 200,
            data: tiny_png(16, 16),
            content_type: "image/png".into(),
            error_string: String::new(),
        },
    );
    ws.handle_web_picture_events(&events);
    // Pruned from cache, and autoFetched prevents infinite re-fetch loop -> waits for "Show".
    assert_eq!(ws.web_picture(pub_url).state, "ask");
}

#[test]
fn browser_data_urls_and_cors_mixed_content_messages() {
    let env = TestEnv::new();
    let mut ws = env.open_workspace();
    let (http, started, _) = make_recording_http();
    ws.set_picture_http(http);
    ws.set_web_picture_cache_fs(Box::new(MemoryCacheFs::new()), "/webcache");
    ws.set_data_url_assets(true);
    ws.set_web_page_scheme("https");

    let url = "https://example.com/pic.png";
    ws.load_web_picture(url, false);
    let req_id = started.borrow()[0].0;
    let mut http_dummy = RecordingHttp::default();
    let events = ws.picture_fetcher_mut().on_finished(
        &mut http_dummy,
        req_id,
        Finished {
            error: NetworkError::None,
            status: 200,
            data: tiny_png(20, 10),
            content_type: "image/png".into(),
            error_string: String::new(),
        },
    );
    ws.handle_web_picture_events(&events);

    let ready = ws.web_picture(url);
    assert_eq!(ready.state, "ready");
    assert!(ready.url.starts_with("data:image/png;base64,"));
    assert_eq!(ready.width, Some(20));
    assert_eq!(ready.height, Some(10));

    // HTTP picture on HTTPS page -> mixed-content message.
    let http_url = "http://example.com/insecure.png";
    ws.load_web_picture(http_url, false);
    let http_id = started.borrow().last().unwrap().0;
    let http_events = ws.picture_fetcher_mut().on_finished(
        &mut http_dummy,
        http_id,
        Finished {
            error: NetworkError::Other,
            status: 0,
            data: Vec::new(),
            content_type: String::new(),
            error_string: "blocked".into(),
        },
    );
    ws.handle_web_picture_events(&http_events);
    let mixed = ws.web_picture(http_url);
    assert_eq!(mixed.state, "failed");
    assert!(mixed.error.contains("http://"));

    // HTTPS picture network failure -> CORS message.
    let cors_url = "https://other.example.com/cors.png";
    ws.load_web_picture(cors_url, false);
    let cors_id = started.borrow().last().unwrap().0;
    let cors_events = ws.picture_fetcher_mut().on_finished(
        &mut http_dummy,
        cors_id,
        Finished {
            error: NetworkError::Other,
            status: 0,
            data: Vec::new(),
            content_type: String::new(),
            error_string: "failed".into(),
        },
    );
    ws.handle_web_picture_events(&cors_events);
    let cors = ws.web_picture(cors_url);
    assert_eq!(cors.state, "failed");
    assert!(cors.error.contains("CORS"));
}

#[test]
fn drawings_urls_sizes_and_safe_writes() {
    let env = TestEnv::new();
    let svg = sample_drawing_svg(None);
    env.write_bytes("assets/sketch.svg", &svg);
    env.write_bytes("assets/plain.png", &tiny_png(32, 16));
    let mut ws = env.open_workspace();

    assert!(ws.is_drawing("assets/sketch.svg"));
    assert!(!ws.is_drawing("assets/plain.png"));
    let size = ws.drawing_size("assets/sketch.svg").expect("drawing size");
    assert!(size.0 > 0 && size.1 > 0);

    let asset = ws.asset_url("assets/sketch.svg");
    assert!(asset.contains("?v="));
    let dark_url = ws.drawing_url("assets/sketch.svg", true);
    assert!(dark_url.starts_with("image://drawing/"));
    assert!(dark_url.contains("&dark=1"));

    // Deleting the file externally makes write_attachment refuse to recreate it.
    env.fs.remove_file(&env.abs("assets/sketch.svg"));
    assert!(!ws.write_attachment("assets/sketch.svg", &svg));
}

#[test]
fn excalidraw_markdown_detection_and_embedded_files_url() {
    let env = TestEnv::new();
    env.write_bytes("assets/pic.png", &tiny_png(10, 10));
    let excalidraw_md = "---\nexcalidraw-plugin: parsed\n---\n# Text Elements\n\n## Embedded Files\nabc123: [[pic.png]]\n\n## Drawing\n```json\n{\"type\":\"excalidraw\",\"version\":2,\"elements\":[],\"appState\":{},\"files\":{}}\n```\n";
    env.write_text("Diagram.excalidraw.md", excalidraw_md);
    let mut ws = env.open_workspace();

    assert!(ws.is_drawing("Diagram.excalidraw.md"));
    let url = ws.drawing_url("Diagram.excalidraw.md", false);
    assert!(url.starts_with("image://drawing/"));
    assert!(url.contains("&dark=0"));
    assert!(url.contains("&f="));
    assert!(url.contains("abc123"));
}

#[test]
fn ai_picture_decodes_flattens_and_refuses_invalid() {
    #[derive(Debug)]
    struct CodecPlatform {
        prefer_jpeg: bool,
    }
    impl WorkspacePlatform for CodecPlatform {
        fn decode_picture(&self, bytes: &[u8], _format: &str, max_side: u32) -> Option<Pixels> {
            let h = brulion_util::pictureheader::read_picture_header(bytes);
            if !h.is_valid() {
                return None;
            }
            let (w, ht) = brulion_util::pixels::fitted_sides(h.width, h.height, max_side);
            Some(make_pixels(w, ht))
        }
        fn encode_picture(&self, pixels: &Pixels, format: &str, _quality: i32) -> Option<Vec<u8>> {
            if format == "jpeg" && self.prefer_jpeg {
                Some(b"\xff\xd8\xff\xe0FAKEJPEG".to_vec())
            } else if format == "png" {
                Some(encoded_png(pixels))
            } else {
                None
            }
        }
    }

    let env = TestEnv::new();
    env.write_bytes("assets/photo.png", &tiny_png(40, 20));
    env.write_text("Note.md", "Not a picture");
    env.fs
        .write_sparse(&env.abs("assets/huge.png"), AI_PICTURE_FILE_BYTES + 1);

    let mut ws = env.make_workspace();
    ws.set_platform(Box::new(CodecPlatform { prefer_jpeg: true }));
    ws.open(&env.root, &env.state_dir).unwrap();
    ws.finish_indexing();
    let _ = ws.take_events();

    // Resolves by path or wiki-link target name.
    let img = ws.ai_picture("photo.png").expect("ai image");
    assert_eq!(img.mime_type, "image/jpeg");
    assert!(img.bytes.starts_with(b"\xff\xd8"));

    // Refusals.
    assert!(ws.ai_picture("missing.png").is_err());
    assert!(ws.ai_picture("Note.md").is_err());
    assert!(ws.ai_picture("assets/huge.png").is_err());

    // Fallback to PNG when JPEG encoder is absent.
    ws.set_platform(Box::new(CodecPlatform { prefer_jpeg: false }));
    let img_png = ws.ai_picture("assets/photo.png").expect("png fallback");
    assert_eq!(img_png.mime_type, "image/png");
    assert!(img_png.bytes.starts_with(b"\x89PNG"));

    // Verify HostEvent::WebPictureChanged emitted when toggling web_pictures_shown.
    ws.set_web_pictures_shown(true);
    let hev = host_events(&ws.take_events());
    assert!(hev.contains(&HostEvent::WebPictureChanged(String::new())));
}
