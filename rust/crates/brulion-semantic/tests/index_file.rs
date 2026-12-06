//! The vector index's file, byte by byte: the layout of `vectorindex.cpp`'s `save()` — "BRSV", the
//! format's version, the model's id, the chunker's version, the dimension and the number of notes,
//! then per note (sorted by id) its id, key and number of chunks and per chunk its line, its
//! language and its vector as half floats; little-endian, a string as `QDataStream` writes it —
//! built here by hand from that layout.

mod common;

use brulion_semantic::{CHUNKER_VERSION, Chunk, VectorIndex};
use common::{chunk, vec};

fn u32le(x: u32) -> Vec<u8> {
    x.to_le_bytes().to_vec()
}

/// A `QString` of `QDataStream`: the byte count of its UTF-16, then the units.
fn string(s: &str) -> Vec<u8> {
    let units: Vec<u16> = s.encode_utf16().collect();
    let mut out = u32le((units.len() * 2) as u32);
    for u in units {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out
}

fn golden() -> Vec<u8> {
    let mut out = b"BRSV".to_vec();
    out.extend(u32le(1)); // the format's version
    out.extend(string("e5"));
    out.extend(u32le(CHUNKER_VERSION));
    out.extend(u32le(2)); // the dimension
    out.extend(u32le(2)); // the notes
    // "a.md": key 7, two chunks.
    out.extend(string("a.md"));
    out.extend(7u64.to_le_bytes());
    out.extend(u32le(2));
    out.extend(3i32.to_le_bytes()); // line 3, Polish
    out.push(0);
    out.extend([0x00, 0x3c, 0x00, 0x00]); // (1, 0) as halves: 0x3c00, 0
    out.extend(4i32.to_le_bytes()); // line 4, English
    out.push(1);
    out.extend([0xcd, 0x38, 0x66, 0x3a]); // (0.6, 0.8): 0x38cd, 0x3a66
    // "Żółw.md": key 0, one chunk.
    out.extend(string("Żółw.md"));
    out.extend(0u64.to_le_bytes());
    out.extend(u32le(1));
    out.extend(0i32.to_le_bytes());
    out.push(0);
    out.extend([0x00, 0x00, 0x00, 0x3c]); // (0, 1)
    out
}

fn index() -> VectorIndex {
    let mut index = VectorIndex::default();
    index.set(
        "Żółw.md",
        &[chunk("T\nTo jest notatka", 0)],
        &[vec(&[0.0, 1.0])],
        0,
    );
    index.set(
        "a.md",
        &[
            chunk("T\nTo jest notatka i nie tylko", 3),
            chunk("T\nThis is the note for the trip", 4),
        ],
        &[vec(&[1.0, 0.0]), vec(&[3.0, 4.0])],
        7,
    );
    index
}

#[test]
fn the_file_is_written_as_the_cpp_writes_it() {
    // (Notes sorted by id, as UTF-16 units: "a.md" before "Żółw.md".)
    assert_eq!(index().save("e5"), golden());
}

#[test]
fn the_file_is_read_as_the_cpp_reads_it() {
    let loaded = VectorIndex::load(&golden(), "e5").expect("an index");
    assert_eq!(loaded.ids(), ["a.md", "Żółw.md"]);
    assert_eq!(loaded.dimension(), 2);
    assert_eq!(loaded.chunk_count(), 3);
    assert_eq!(loaded.key("a.md"), 7);
    assert_eq!(loaded.key("Żółw.md"), 0);
    // The second chunk of "a.md" is English: the calibration is estimated from the stored
    // languages (not enough of either: no direction), the lines come back with the hits.
    let hits = loaded.search(&vec(&[0.6, 0.8]), 5, false);
    assert_eq!(hits[0].id, "a.md");
    assert_eq!(hits[0].line, 4);
    assert!((hits[0].score - 1.0).abs() < 1e-3);
    // And it is saved again as it was.
    assert_eq!(loaded.save("e5"), golden());
}

#[test]
fn the_languages_are_the_stored_ones() {
    // Eight chunks each: the direction exists only when the stored languages are read back.
    let mut index = VectorIndex::default();
    for i in 0..8 {
        index.set(
            &format!("pl{i}.md"),
            &[chunk("T\nTo jest notatka i nie tylko", 0)],
            &[vec(&[1.0, 0.1 * i as f32])],
            1,
        );
        index.set(
            &format!("en{i}.md"),
            &[chunk("T\nThis is the note for the trip", 0)],
            &[vec(&[0.1 * i as f32, 1.0])],
            1,
        );
    }
    let loaded = VectorIndex::load(&index.save("e5"), "e5").unwrap();
    assert!(!loaded.estimate_calibration(&[]).direction.is_empty());
}

#[test]
fn a_damaged_file_is_refused() {
    let good = golden();
    // The magic, the version, the model, the chunker's version, the dimension.
    let mut bad = good.clone();
    bad[0] = b'X';
    assert!(VectorIndex::load(&bad, "e5").is_none());
    let mut bad = good.clone();
    bad[4] = 2;
    assert!(VectorIndex::load(&bad, "e5").is_none());
    assert!(VectorIndex::load(&good, "e6").is_none());
    let mut bad = good.clone();
    bad[16] = 0; // the chunker's version's first byte
    assert!(VectorIndex::load(&bad, "e5").is_none());
    let mut bad = good.clone();
    let dimension_at = 4 + 4 + 8 + 4;
    bad[dimension_at..dimension_at + 4].copy_from_slice(&0u32.to_le_bytes());
    assert!(VectorIndex::load(&bad, "e5").is_none());
    bad[dimension_at..dimension_at + 4].copy_from_slice(&5000u32.to_le_bytes());
    assert!(VectorIndex::load(&bad, "e5").is_none());
    // A string of an odd number of bytes; an empty id; the same note twice; more chunks than bytes.
    let mut bad = good.clone();
    let id_at = dimension_at + 8;
    bad[id_at..id_at + 4].copy_from_slice(&7u32.to_le_bytes());
    assert!(VectorIndex::load(&bad, "e5").is_none());
    let mut bad = good.clone();
    bad[id_at..id_at + 4].copy_from_slice(&0u32.to_le_bytes());
    assert!(VectorIndex::load(&bad, "e5").is_none());
    let mut twice = b"BRSV".to_vec();
    twice.extend(u32le(1));
    twice.extend(string("e5"));
    twice.extend(u32le(CHUNKER_VERSION));
    twice.extend(u32le(1));
    twice.extend(u32le(2));
    for _ in 0..2 {
        twice.extend(string("a.md"));
        twice.extend(0u64.to_le_bytes());
        twice.extend(u32le(1));
        twice.extend(0i32.to_le_bytes());
        twice.push(0);
        twice.extend([0x00, 0x3c]);
    }
    assert!(VectorIndex::load(&twice, "e5").is_none());
    let mut many = good.clone();
    let count_at = id_at + string("a.md").len() + 8;
    many[count_at..count_at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(VectorIndex::load(&many, "e5").is_none());
    // A vector with an infinity or a NaN in it.
    let mut inf = good.clone();
    let vector_at = count_at + 4 + 4 + 1;
    inf[vector_at..vector_at + 2].copy_from_slice(&0x7c00u16.to_le_bytes());
    assert!(VectorIndex::load(&inf, "e5").is_none());
    inf[vector_at..vector_at + 2].copy_from_slice(&0x7e00u16.to_le_bytes());
    assert!(VectorIndex::load(&inf, "e5").is_none());
    // The good one still loads.
    assert!(VectorIndex::load(&good, "e5").is_some());
}

#[test]
fn a_null_string_reads_as_the_empty_one() {
    // The model's id written as a null `QString` (0xFFFFFFFF) is an empty one: "" matches.
    let mut bytes = b"BRSV".to_vec();
    bytes.extend(u32le(1));
    bytes.extend(u32le(u32::MAX));
    bytes.extend(u32le(CHUNKER_VERSION));
    bytes.extend(u32le(2));
    bytes.extend(u32le(0));
    let loaded = VectorIndex::load(&bytes, "").expect("an empty index of dimension 2");
    assert_eq!(loaded.len(), 0);
    assert_eq!(loaded.dimension(), 2);
    assert!(VectorIndex::load(&bytes, "e5").is_none());
}

#[test]
fn only_vectors_of_the_dimension_are_kept() {
    let mut index = VectorIndex::default();
    let c = Chunk::default();
    index.set("a", std::slice::from_ref(&c), &[vec(&[1.0, 0.0])], 1);
    index.set("b", &[c], &[vec(&[1.0, 0.0, 0.0])], 2);
    let loaded = VectorIndex::load(&index.save("e5"), "e5").unwrap();
    assert_eq!(loaded.ids(), ["a", "b"]);
    assert_eq!(loaded.chunk_count(), 1);
    assert_eq!(loaded.key("b"), 2);
}
