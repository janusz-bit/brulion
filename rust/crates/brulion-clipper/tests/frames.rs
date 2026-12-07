//! Native messaging frames (`tst_clipper`: frames, tooLargeNeverAllocates, encodeRoundTrip).

#![allow(clippy::type_complexity)]

use brulion_clipper::{
    FrameDecoder, FrameError, MAX_OUTGOING_BYTES, encode_frame, frame_error_code, frame_length,
};
use brulion_qtjson::{Object, Value};
use proptest::prelude::*;

fn frame(json: &[u8]) -> Vec<u8> {
    let mut out = (json.len() as u32).to_ne_bytes().to_vec();
    out.extend_from_slice(json);
    out
}

fn header(length: u32) -> Vec<u8> {
    length.to_ne_bytes().to_vec()
}

fn concat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

/// The frames in `chunks`: per frame the message's "t", or the error's code.
fn read(chunks: &[Vec<u8>]) -> (Vec<String>, bool) {
    let mut decoder = FrameDecoder::default();
    let mut got = Vec::new();
    for chunk in chunks {
        decoder.feed(chunk);
        while let Some(f) = decoder.next_frame() {
            got.push(if f.error == FrameError::None {
                f.message.value("t").to_qstring()
            } else {
                frame_error_code(f.error).to_owned()
            });
        }
    }
    (got, decoder.finish() == FrameError::Truncated)
}

#[test]
fn frames() {
    let hello = frame(br#"{"t":"hello"}"#);
    let polish = frame("{\"t\":\"Zażółć gęślą jaźń\"}".as_bytes());
    let both = concat(&[&hello, &polish]);
    let bytes: Vec<Vec<u8>> = both.iter().map(|&b| vec![b]).collect();
    let rows: Vec<(&str, Vec<Vec<u8>>, Vec<&str>, bool)> = vec![
        ("one", vec![hello.clone()], vec!["hello"], false),
        (
            "two in one piece",
            vec![both.clone()],
            vec!["hello", "Zażółć gęślą jaźń"],
            false,
        ),
        (
            "byte by byte",
            bytes,
            vec!["hello", "Zażółć gęślą jaźń"],
            false,
        ),
        (
            "split in the header",
            vec![hello[..2].to_vec(), hello[2..].to_vec()],
            vec!["hello"],
            false,
        ),
        (
            "empty frame",
            vec![header(0), hello.clone()],
            vec!["invalid_json", "hello"],
            false,
        ),
        (
            "no JSON, then one",
            vec![frame(b"{\"t\":"), hello.clone()],
            vec!["invalid_json", "hello"],
            false,
        ),
        (
            "not an object",
            vec![frame(b"[1,2]"), frame(b"\"x\""), hello.clone()],
            vec!["not_object", "invalid_json", "hello"],
            false,
        ),
        (
            "invalid UTF-8",
            vec![frame(b"{\"t\":\"\xff\xfe\"}")],
            vec!["invalid_json"],
            false,
        ),
        (
            "over the limit",
            vec![concat(&[&header(0xffff_ffff), &hello]), hello.clone()],
            vec!["too_large"],
            false,
        ),
        (
            "text typed at a terminal",
            vec![b"abcdefgh\n".to_vec()],
            vec!["too_large"],
            false,
        ),
        (
            "ends inside a frame",
            vec![hello.clone(), concat(&[&header(10), b"{\"t\""])],
            vec!["hello"],
            true,
        ),
        ("ends inside a header", vec![vec![5, 0]], vec![], true),
        ("nothing", vec![], vec![], false),
    ];
    for (name, chunks, expected, truncated) in rows {
        let (got, was_truncated) = read(&chunks);
        assert_eq!(got, expected, "{name}");
        assert_eq!(was_truncated, truncated, "{name}");
    }
}

#[test]
fn too_large_never_allocates() {
    let mut decoder = FrameDecoder::new(1024);
    decoder.feed(&header(1025));
    let f = decoder.next_frame().expect("a frame");
    assert_eq!(f.error, FrameError::TooLarge);
    assert_eq!(f.length, 1025);
    assert!(decoder.broken());
    decoder.feed(&[b'x'; 4096]);
    assert_eq!(decoder.buffered(), 0);
    assert!(decoder.next_frame().is_none());
}

#[test]
fn encode_round_trip() {
    let mut message = Object::new();
    message.insert("type", "result");
    message.insert("path", "Wycinki/Żółw stepowy.md");
    message.insert("line", 3);
    let bytes = encode_frame(&message, MAX_OUTGOING_BYTES);
    assert_eq!(frame_length(&bytes) as usize, bytes.len() - 4);
    let mut decoder = FrameDecoder::default();
    decoder.feed(&bytes);
    let f = decoder.next_frame().expect("a frame");
    assert_eq!(f.error, FrameError::None);
    assert_eq!(f.message, message);
    // An answer a browser would drop is not encoded.
    let mut big = Object::new();
    big.insert("x", Value::from("a".repeat(2000)));
    assert!(encode_frame(&big, 1000).is_empty());
    let mut huge = Object::new();
    huge.insert("x", Value::from("a".repeat(MAX_OUTGOING_BYTES)));
    assert!(encode_frame(&huge, MAX_OUTGOING_BYTES).is_empty());
}

#[test]
fn frame_length_of_a_short_header_is_zero() {
    assert_eq!(frame_length(&[1, 2, 3]), 0);
    assert_eq!(frame_length(&[]), 0);
    assert_eq!(frame_length(&header(7)), 7);
}

proptest! {
    /// However the bytes are cut into pieces, the same frames come out (and garbage never panics).
    #[test]
    fn pieces_do_not_matter(
        bytes in proptest::collection::vec(any::<u8>(), 0..400),
        cuts in proptest::collection::vec(1usize..40, 1..30),
    ) {
        let whole = read(std::slice::from_ref(&bytes));
        let mut pieces = Vec::new();
        let mut at = 0;
        for cut in cuts.iter().cycle() {
            if at >= bytes.len() {
                break;
            }
            let end = (at + cut).min(bytes.len());
            pieces.push(bytes[at..end].to_vec());
            at = end;
        }
        prop_assert_eq!(read(&pieces), whole);
    }

    /// A valid frame of any JSON object is read back.
    #[test]
    fn frames_of_objects_round_trip(key in "[a-zA-Zżółć]{1,8}", text in ".{0,60}") {
        // Qt's QJsonDocument (matched by brulion-qtjson) drops a leading U+FEFF from unescaped
        // UTF-8 strings (`hidden_bom`), so exclude inputs starting with a raw BOM.
        prop_assume!(!text.starts_with('\u{feff}'));
        let mut message = Object::new();
        message.insert(key.as_str(), text.as_str());
        let bytes = encode_frame(&message, MAX_OUTGOING_BYTES);
        let mut decoder = FrameDecoder::default();
        decoder.feed(&bytes);
        let f = decoder.next_frame().expect("a frame");
        prop_assert_eq!(f.error, FrameError::None);
        prop_assert_eq!(f.message, message);
        prop_assert_eq!(decoder.finish(), FrameError::None);
    }
}
