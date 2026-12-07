//! Robustness of the archive readers (`tst_io_robust.cpp`'s zip and tar rows; its importer and
//! exporter rows belong to parts B and C): zip bombs, forged sizes, hostile headers.

mod common;

use brulion_io::{
    FileEntry, ZipReadOptions, ZipWriteOptions, gunzip, read_tar, read_zip, write_zip,
};
use common::*;
use flate2::Compression;
use flate2::write::{GzEncoder, ZlibEncoder};
use std::io::Write;

#[test]
fn zip_bomb_limits() {
    // 50 MB of zeros compresses to ~50 KB; the limits reject it before allocating.
    let bomb = write_zip(
        &[FileEntry::new("zeros.md", vec![0u8; 50 << 20])],
        &ZipWriteOptions::default(),
    );
    assert!(bomb.len() < (1 << 20));
    let o = ZipReadOptions {
        max_entry_size: 1 << 20,
        ..Default::default()
    };
    let mut warnings = Vec::new();
    assert!(read_zip(&bomb, &mut warnings, &o).is_empty());
    assert_eq!(warnings.len(), 1);
}

#[test]
fn zip_entries_of_impossible_sizes_are_skipped() {
    // A header that claims more than its compressed bytes can give (deflate expands about 1032
    // times at most; a stored entry is as long as it is): skipped before memory is set aside for
    // the claim, and the entries around it are read.
    let rows: [(&str, u32, Vec<&str>, &str); 2] = [
        ("deflated", 6, vec!["przed.md", "po.md"], "fałsz.md"),
        // (A stored entry of another length than its bytes: the archive itself is refused.)
        ("stored", 0, vec![], "not a valid ZIP"),
    ];
    for (name, level, read, warning) in rows {
        let written = ZipWriteOptions {
            compression_level: level as i32,
            ..Default::default()
        };
        let mut zip = write_zip(
            &[
                FileEntry::new("przed.md", "zażółć".as_bytes()),
                FileEntry::new("fałsz.md", vec![b'x'; 1000]),
                FileEntry::new("po.md", "gęślą".as_bytes()),
            ],
            &written,
        );
        // The central directory's record of the middle entry: its uncompressed size is at 24.
        let entry_name = "fałsz.md".as_bytes();
        let mut record = None;
        let mut at = find(&zip, b"PK\x01\x02", 0);
        while let Some(a) = at {
            if zip.len() >= a + 46 + entry_name.len()
                && &zip[a + 46..a + 46 + entry_name.len()] == entry_name
            {
                record = Some(a);
            }
            at = find(&zip, b"PK\x01\x02", a + 4);
        }
        let record = record.expect("the record");
        zip[record + 24..record + 28].copy_from_slice(&(400u32 << 20).to_le_bytes());
        let mut warnings = Vec::new();
        let found: Vec<String> = read_zip(&zip, &mut warnings, &ZipReadOptions::default())
            .into_iter()
            .map(|e| e.path)
            .collect();
        assert_eq!(found, read, "{name}");
        assert_eq!(warnings.len(), 1, "{name}");
        assert!(warnings[0].contains(warning), "{name}: {}", warnings[0]);
    }
}

#[test]
fn tar_header_claiming_a_huge_size() {
    let mut huge = tar_archive(&[member("big.md", b"x", b'0', "")]);
    huge[124..135].copy_from_slice(b"77777777777");
    let mut warnings = Vec::new();
    assert!(read_tar(&huge, &mut warnings, &ZipReadOptions::default()).is_empty());
    assert_eq!(warnings.len(), 1);
}

#[test]
fn gzip_and_zlib() {
    let text = "Zażółć gęślą jaźń ".repeat(300);
    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    gz.write_all(text.as_bytes()).unwrap();
    let gz = gz.finish().unwrap();
    assert_eq!(gunzip(&gz, 256 << 20).as_deref(), Some(text.as_bytes()));
    let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
    z.write_all(text.as_bytes()).unwrap();
    let z = z.finish().unwrap();
    assert_eq!(gunzip(&z, 256 << 20).as_deref(), Some(text.as_bytes()));
    // The size limit is inclusive: exactly the size is read, one byte less is a bomb.
    assert!(gunzip(&gz, text.len() as i64).is_some());
    assert!(gunzip(&gz, text.len() as i64 - 1).is_none());
    assert!(gunzip(&gz, 0).is_none());
    // Neither a gzip member nor a zlib stream; damaged; cut.
    assert!(gunzip(b"to nie jest gzip", 1 << 20).is_none());
    assert!(gunzip(b"", 1 << 20).is_none());
    assert!(gunzip(&gz[..gz.len() / 2], 1 << 20).is_none());
    let mut damaged = z.clone();
    let last = damaged.len() - 1;
    damaged[last] ^= 0xff; // the Adler-32 does not match
    assert!(gunzip(&damaged, 1 << 20).is_none());
}
