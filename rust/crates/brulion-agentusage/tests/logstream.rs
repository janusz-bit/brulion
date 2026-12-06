//! `tst_agentusage.cpp`'s `logStream`: a log's text in pieces, plain or through its frames,
//! bounded — and zstd frames built by hand (raw blocks) for what the fixtures do not reach:
//! several blocks, skippable frames, windows at the limit, a frame's end at the file's end.

mod common;

use brulion_agentusage::{LogStream, MAX_UNPACKED_BYTES};
use common::*;

#[test]
fn log_stream() {
    // A log's text in pieces, plain or through its frames, bounded.
    let text = fixture("rollout.jsonl");
    let dir = TempDir::new();
    let plain = dir.file("tekst.jsonl");
    let packed = dir.file("tekst.jsonl.zst");
    write_file(&plain, &text);
    write_file(&packed, &fixture("rollout.jsonl.zst"));
    for compressed in [false, true] {
        let mut s = LogStream::new(
            if compressed { &packed } else { &plain },
            compressed,
            MAX_UNPACKED_BYTES,
        );
        assert!(s.read(10).is_empty(), "{compressed}: not open yet");
        assert!(!s.skip_to(5));
        assert!(s.open());
        assert_eq!(s.read(100), text[..100], "{compressed}");
        assert_eq!(s.position(), 100);
        assert!(!s.skip_to(50), "never back");
        assert!(s.skip_to(s.position()), "where it stands: nothing to do");
        assert_eq!(s.position(), 100);
        assert!(s.read(0).is_empty());
        assert!(s.skip_to(12000));
        assert_eq!(s.read(1000), text[12000..], "{compressed}");
        assert!(s.read(1000).is_empty());
        assert!(!s.skip_to(text.len() as u64 + 1));
        assert!(!s.failed(), "{compressed}");
    }
    let mut beyond = LogStream::new(&plain, false, MAX_UNPACKED_BYTES);
    assert!(beyond.open());
    assert!(!beyond.skip_to(text.len() as u64 + 1));
    assert!(beyond.skip_to(text.len() as u64));
    assert!(beyond.read(10).is_empty());
    // At most so much of a compressed text: the rest is no text, and says so — once more is
    // asked.
    let mut bounded = LogStream::new(&packed, true, 50);
    assert!(bounded.open());
    assert_eq!(bounded.read(100), text[..50]);
    assert!(bounded.failed());
    assert!(bounded.read(100).is_empty());
    let mut up_to = LogStream::new(&packed, true, 50);
    assert!(up_to.open());
    assert_eq!(up_to.read(1), text[..1]);
    assert_eq!(up_to.read(49), text[1..50]);
    assert!(!up_to.failed());
    assert!(up_to.read(100).is_empty());
    assert!(up_to.failed());
    // As much as the limit, exactly: whole, not failed.
    let mut exact = LogStream::new(&packed, true, text.len() as i64);
    assert!(exact.open());
    assert_eq!(exact.read(text.len() + 10), text);
    assert!(exact.read(10).is_empty());
    assert!(!exact.failed());
    assert!(!LogStream::new(&dir.file("brak.zst"), true, 1).open());
    // A folder is no log.
    assert!(!LogStream::new(dir.path(), false, 1).open());
    assert!(!LogStream::new(dir.path(), true, 1).open());
}

#[test]
fn a_negative_limit_is_none() {
    let dir = TempDir::new();
    write_file(&dir.file("a.zst"), &fixture("rollout.jsonl.zst"));
    let mut s = LogStream::new(&dir.file("a.zst"), true, -5);
    assert!(s.open());
    assert!(s.read(100).is_empty());
    assert!(s.failed());
}

// ---- frames by hand ------------------------------------------------------------------------

const MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];

/// A frame of raw blocks: a window of 2^(10 + exponent) bytes, an optional checksum field (any
/// bytes: not verified).
fn frame(exponent: u8, blocks: &[&[u8]], checksum: Option<[u8; 4]>) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.push(if checksum.is_some() { 0x04 } else { 0x00 });
    out.push(exponent << 3);
    out.extend(raw_blocks(blocks));
    if let Some(sum) = checksum {
        out.extend(sum);
    }
    out
}

fn raw_blocks(blocks: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        let last = u32::from(i + 1 == blocks.len());
        let header = ((block.len() as u32) << 3) | last;
        out.extend_from_slice(&header.to_le_bytes()[..3]);
        out.extend_from_slice(block);
    }
    out
}

/// A single-segment frame: its content size is its window.
fn single_segment(text: &[u8]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.push(0x20); // single segment, a one-byte content size
    out.push(text.len() as u8);
    out.extend(raw_blocks(&[text]));
    out
}

fn skippable(content: &[u8]) -> Vec<u8> {
    let mut out = vec![0x52, 0x2A, 0x4D, 0x18]; // 0x184D2A52
    out.extend((content.len() as u32).to_le_bytes());
    out.extend_from_slice(content);
    out
}

/// What a stream gives of `bytes` read `piece` bytes at a time, and whether it failed.
fn read_all(bytes: &[u8], piece: usize, max_bytes: i64) -> (Vec<u8>, bool) {
    let dir = TempDir::new();
    let path = dir.file("a.zst");
    write_file(&path, bytes);
    let mut s = LogStream::new(&path, true, max_bytes);
    assert!(s.open());
    let mut out = Vec::new();
    loop {
        let chunk = s.read(piece);
        if chunk.is_empty() {
            break;
        }
        out.extend(chunk);
    }
    (out, s.failed())
}

fn lines() -> Vec<u8> {
    "Zażółć gęślą jaźń\n".repeat(120).into_bytes()
}

#[test]
fn raw_blocks_in_any_pieces() {
    let text = lines();
    let third = text.len() / 3;
    let packed = frame(
        7,
        &[&text[..third], &text[third..2 * third], &text[2 * third..]],
        None,
    );
    for piece in [1, 7, 100, 4096, 1 << 20] {
        assert_eq!(
            read_all(&packed, piece, MAX_UNPACKED_BYTES),
            (text.clone(), false),
            "{piece}"
        );
    }
}

#[test]
fn several_frames_and_skippable_ones() {
    let text = lines();
    let (a, b) = text.split_at(700);
    let packed = [
        frame(7, &[a], None),
        skippable(b"metadata"),
        frame(7, &[b], Some([1, 2, 3, 4])),
        skippable(b""),
    ]
    .concat();
    assert_eq!(read_all(&packed, 4096, MAX_UNPACKED_BYTES), (text, false));
    // A file of nothing but skippable frames is an empty text; no frame at all is no zstd.
    assert_eq!(
        read_all(&skippable(b"x"), 10, MAX_UNPACKED_BYTES),
        (Vec::new(), false)
    );
    assert_eq!(read_all(b"", 10, MAX_UNPACKED_BYTES), (Vec::new(), true));
}

#[test]
fn a_checksum_is_not_verified() {
    // (libzstd refuses a text whose checksum is wrong; the pure decoder here does not check it.)
    let text = lines();
    let packed = frame(7, &[&text], Some([0xde, 0xad, 0xbe, 0xef]));
    assert_eq!(read_all(&packed, 4096, MAX_UNPACKED_BYTES), (text, false));
}

#[test]
fn a_single_segment_frame() {
    let text = "Zażółć gęślą jaźń\n".as_bytes();
    assert_eq!(
        read_all(&single_segment(text), 4096, MAX_UNPACKED_BYTES),
        (text.to_vec(), false)
    );
    // Two bytes of content size (the value less 256), four, eight: the window is that.
    let mut two = MAGIC.to_vec();
    two.extend([0x60]);
    two.extend((300u16 - 256).to_le_bytes());
    let body = vec![b'a'; 300];
    two.extend(raw_blocks(&[&body]));
    assert_eq!(read_all(&two, 4096, MAX_UNPACKED_BYTES), (body, false));
}

#[test]
fn a_window_beyond_two_to_the_twenty_fourth_is_refused() {
    let text = lines();
    // Exactly 2^24: taken (exponent 14, no mantissa) …
    let at_limit = frame(14, &[&text], None);
    assert_eq!(
        read_all(&at_limit, 4096, MAX_UNPACKED_BYTES),
        (text.clone(), false)
    );
    // … a mantissa on top of it, or a larger exponent: refused before anything is decoded.
    let mut mantissa = frame(14, &[&text], None);
    mantissa[5] |= 1;
    assert_eq!(
        read_all(&mantissa, 4096, MAX_UNPACKED_BYTES),
        (Vec::new(), true)
    );
    assert_eq!(
        read_all(&frame(15, &[&text], None), 4096, MAX_UNPACKED_BYTES),
        (Vec::new(), true)
    );
    // A single-segment frame whose content is above it (four bytes of content size).
    let mut big = MAGIC.to_vec();
    big.push(0xA0);
    big.extend(17_000_000u32.to_le_bytes());
    big.extend(raw_blocks(&[b"x"]));
    assert_eq!(read_all(&big, 4096, MAX_UNPACKED_BYTES), (Vec::new(), true));
}

#[test]
fn broken_files_end_the_text_and_say_so() {
    let text = lines();
    let good = frame(7, &[&text], None);
    // Four bytes of no frame after a frame; three bytes of a magic number; a dictionary the
    // frame names (none is lent).
    for (name, tail) in [
        ("garbage", vec![0xffu8; 4]),
        ("a cut magic number", MAGIC[..3].to_vec()),
        ("a cut skippable frame", skippable(b"123456")[..10].to_vec()),
        (
            "no size in a skippable frame",
            vec![0x50, 0x2A, 0x4D, 0x18, 1],
        ),
    ] {
        let packed = [good.clone(), tail].concat();
        assert_eq!(
            read_all(&packed, 4096, MAX_UNPACKED_BYTES),
            (text.clone(), true),
            "{name}"
        );
    }
    let mut with_dictionary = MAGIC.to_vec();
    with_dictionary.extend([0x01, 7 << 3, 42]); // dictionary id 42 in one byte
    with_dictionary.extend(raw_blocks(&[b"x"]));
    assert_eq!(
        read_all(&with_dictionary, 100, MAX_UNPACKED_BYTES),
        (Vec::new(), true)
    );
    // A reserved bit.
    let mut reserved = frame(7, &[&text], None);
    reserved[4] |= 0x08;
    assert_eq!(
        read_all(&reserved, 100, MAX_UNPACKED_BYTES),
        (Vec::new(), true)
    );
}

#[test]
fn a_frame_cut_in_the_middle_gives_a_prefix_and_failed() {
    // Where libzstd gives every block decoded before the cut, the decoder here lets go of the
    // text beyond its last window: a prefix of the text, never more than it.
    let text: Vec<u8> = (0..8000u32).map(|i| b'a' + (i % 26) as u8).collect();
    let blocks: Vec<&[u8]> = text.chunks(1000).collect();
    let packed = frame(0, &blocks, None); // (a window of 1 KiB)
    let cut = &packed[..packed.len() - 1500];
    let (got, failed) = read_all(cut, 4096, MAX_UNPACKED_BYTES);
    assert!(failed);
    assert!(got.len() < text.len());
    assert_eq!(got, text[..got.len()]);
    // Cut within the first block: nothing.
    assert_eq!(
        read_all(&packed[..600], 4096, MAX_UNPACKED_BYTES),
        (Vec::new(), true)
    );
}

#[test]
fn the_limit_counts_the_text_not_the_file() {
    let text = lines();
    let packed = frame(7, &[&text], None);
    let (got, failed) = read_all(&packed, 100, 1000);
    assert_eq!(got, text[..1000]);
    assert!(failed);
    let (got, failed) = read_all(&packed, 100, text.len() as i64);
    assert_eq!(got, text);
    assert!(!failed);
}
