//! Limit-ladder parser tests for `brulion-clipper`: deeply nested HTML trees (`64..=2048`),
//! deeply nested native-messaging JSON frames, oversized headers, deep folder paths, mid-byte /
//! mid-UTF-8 truncations, and Polish diacritics (`ąćęłńóśźżĄĆĘŁŃÓŚŹŻ`) on a bounded stack.

use brulion_clipper::{
    FrameDecoder, FrameError, MAX_FOLDER_DEPTH, MAX_INCOMING_BYTES, PictureList, checked_folder,
    checked_page_path, convert_html, parse_clip_request,
};
use brulion_qurl::Url;

const LADDER_DEPTHS: &[usize] = &[64, 256, 512, 1024, 2048];
const POLISH_SAMPLE: &str = "Zażółć gęślą jaźń ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ";
const BASE_URL: &str = "https://przyroda.example/artykuly/za%C5%BC%C3%B3%C5%82%C4%87.html";

fn run_on_bounded_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .name("clipper-limit-ladder".to_owned())
        .stack_size(1024 * 1024)
        .spawn(work)
        .expect("spawn bounded-stack worker")
        .join()
        .expect("worker panicked or overflowed stack")
}

fn frame_bytes(payload: &[u8]) -> Vec<u8> {
    let mut out = (payload.len() as u32).to_ne_bytes().to_vec();
    out.extend_from_slice(payload);
    out
}

#[test]
fn html_nesting_ladder_with_polish_text() {
    run_on_bounded_stack(|| {
        let base = Url::new(BASE_URL);
        for &depth in LADDER_DEPTHS {
            for (open, close) in [
                ("<div>", "</div>"),
                ("<blockquote>", "</blockquote>"),
                ("<ul><li>", "</li></ul>"),
                ("<span><b>", "</b></span>"),
            ] {
                let html = format!(
                    "{}<p>{POLISH_SAMPLE}</p>{}",
                    open.repeat(depth),
                    close.repeat(depth)
                );
                let mut pictures = PictureList::new();
                let converted = convert_html(&html, &base, &mut pictures, false);
                assert!(
                    !converted.markdown.is_empty() || !converted.plain_text.is_empty(),
                    "HTML nesting depth {depth} for {open} dropped all text unexpectedly"
                );
            }
        }
    });
}

#[test]
fn folder_depth_and_native_json_nesting_ladder() {
    run_on_bounded_stack(|| {
        for &depth in &[16usize, 64, 256, 512, 1024] {
            let folder = (0..depth)
                .map(|i| format!("katalog_{i}_żółć"))
                .collect::<Vec<_>>()
                .join("/");
            let checked = checked_folder(&folder);
            if depth > MAX_FOLDER_DEPTH {
                assert!(
                    checked.is_none(),
                    "folder depth {depth} > MAX_FOLDER_DEPTH must be rejected"
                );
                assert!(checked_page_path(&format!("{folder}/notatka.md")).is_none());
            }

            // Deeply nested JSON objects inside native messaging frame.
            let nested_json = format!(
                "{}\"{POLISH_SAMPLE}\"{}",
                "{\"a\":".repeat(depth),
                "}".repeat(depth)
            );
            let framed = frame_bytes(nested_json.as_bytes());
            let mut decoder = FrameDecoder::default();
            decoder.feed(&framed);
            if let Some(frame) = decoder.next_frame()
                && frame.error == FrameError::None
            {
                let _ = parse_clip_request(&frame.message);
            }
        }
    });
}

#[test]
fn oversized_frame_header_rejected_without_allocation() {
    run_on_bounded_stack(|| {
        for bad_len in [MAX_INCOMING_BYTES + 1, u32::MAX] {
            let mut decoder = FrameDecoder::default();
            decoder.feed(&bad_len.to_ne_bytes());
            let frame = decoder
                .next_frame()
                .expect("oversized frame header must fail immediately");
            assert_eq!(frame.error, FrameError::TooLarge);
        }
    });
}

#[test]
fn mid_byte_and_mid_utf8_truncation_ladder() {
    run_on_bounded_stack(|| {
        let json_payload = format!(
            concat!(
                "{{\"kind\":\"article\",\"url\":\"https://przyroda.example/a\",",
                "\"title\":\"{title}\",\"html\":\"<article><h1>{title}</h1>",
                "<p>Treść z <a href=\\\"/link\\\">linkiem ąćę</a> i ",
                "<img src=\\\"https://przyroda.example/img.png\\\" alt=\\\"Żółw\\\"></p></article>\",",
                "\"tags\":[\"żółć\",\"gęślą\"],\"place\":{{\"kind\":\"page\",\"folder\":\"Wycinki/Łódź\"}}}}"
            ),
            title = POLISH_SAMPLE,
        );
        let framed = frame_bytes(json_payload.as_bytes());

        // Truncate the native-messaging frame at every single byte offset `0..=framed.len()`.
        for cut in 0..framed.len() {
            let mut decoder = FrameDecoder::default();
            decoder.feed(&framed[..cut]);
            let next = decoder.next_frame();
            let fin = decoder.finish();
            if cut == 0 {
                assert!(next.is_none());
                assert_eq!(fin, FrameError::None);
            } else {
                assert!(
                    next.is_none() || next.as_ref().is_some_and(|f| f.error != FrameError::None),
                    "truncated frame at byte {cut} must not decode as a complete valid frame"
                );
                assert_eq!(fin, FrameError::Truncated);
            }
        }

        // Complete frame decodes cleanly and preserves Polish text.
        let mut decoder = FrameDecoder::default();
        decoder.feed(&framed);
        let decoded = decoder.next_frame().expect("full frame must decode");
        assert_eq!(decoded.error, FrameError::None);
        let parsed = parse_clip_request(&decoded.message).expect("valid Polish clip request");
        assert_eq!(parsed.title, POLISH_SAMPLE);

        // Truncate HTML at every raw byte offset (including mid-UTF-8 sequences via lossy decode).
        let html = format!(
            "<article><h1>{POLISH_SAMPLE}</h1><blockquote><p>Akapit <b>ąćęłńóśźż</b></p></blockquote></article>"
        );
        let base = Url::new(BASE_URL);
        let raw_html = html.as_bytes();
        for cut in 0..=raw_html.len() {
            let prefix = String::from_utf8_lossy(&raw_html[..cut]);
            let mut pictures = PictureList::new();
            let _ = convert_html(&prefix, &base, &mut pictures, true);
        }
    });
}
