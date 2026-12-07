//! `tst_backup_zipwriter`: the streaming ZIP writer under the backups — what it writes is read
//! back byte for byte in every size class and with ZIP64 records (forced, where a test cannot
//! write 4 GiB), the sizes of an entry are in its local header for readers that stream, an entry
//! given up is overwritten by the next one, and a size limit stops the archive.

mod common;

use std::io::Cursor;

use brulion_backup::{
    ArchiveReader, ZipError, ZipOptions, ZipWriter, backup_manifest, file_crc32,
    read_backup_manifest,
};
use common::TempDir;
use flate2::Crc;
use jiff::tz::TimeZone;

fn le32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// Deterministic noise (xorshift), as a seeded generator gives.
fn noise(size: usize, seed: u32) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2_654_435_761).max(1);
    (0..size)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 8) as u8
        })
        .collect()
}

/// Text that deflates well, with Polish letters.
fn text(size: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    while out.len() < size {
        out.extend_from_slice(
            format!(
                "- zażółć gęślą jaźń, a potem [[Notatka {}]]\n",
                out.len() % 97
            )
            .as_bytes(),
        );
    }
    out.truncate(size);
    out
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = Crc::new();
    crc.update(bytes);
    crc.sum()
}

fn utc() -> ZipOptions {
    ZipOptions {
        time_zone: TimeZone::UTC,
        ..ZipOptions::default()
    }
}

#[test]
fn round_trip() {
    // (size, level, zip64, piece)
    let mut rows: Vec<(String, usize, i32, bool, usize)> = Vec::new();
    for zip64 in [false, true] {
        let kind = if zip64 { " (ZIP64)" } else { "" };
        for size in [0usize, 1, 3, 4, 100, 70_000, 1 << 20] {
            for level in [0, 1, 6, 10] {
                rows.push((
                    format!("{size} bytes, level {level}{kind}"),
                    size,
                    level,
                    zip64,
                    4093,
                ));
            }
        }
        rows.push((format!("a byte at a time{kind}"), 3000, 6, zip64, 1));
        rows.push((format!("one piece{kind}"), 1 << 20, 6, zip64, 1 << 20));
    }
    for (name, size, level, zip64, piece) in rows {
        let dir = TempDir::new();
        let path = dir.file("z.zip");
        let bytes = if size > 1000 && level % 2 == 0 {
            noise(size, 1)
        } else {
            text(size)
        };
        let file = std::fs::File::create(&path).expect("the archive");
        let mut writer = ZipWriter::new(
            file,
            ZipOptions {
                force_zip64: zip64,
                ..utc()
            },
        );
        assert!(writer.add_folder("Pusty żółw".as_bytes(), 0), "{name}");
        let mtime = 1_793_629_805_000i64; // 2026-11-02 14:30:05 UTC
        assert!(
            writer.begin_file("Żółć/gęślą jaźń.md".as_bytes(), mtime, size as i64, level),
            "{name}"
        );
        for chunk in bytes.chunks(piece) {
            assert!(writer.write(chunk), "{name}");
        }
        assert!(writer.end_file(), "{name}");
        assert!(writer.begin_file(b"drugi.md", 0, 2, level), "{name}");
        assert!(writer.write(b"ok"), "{name}");
        assert!(writer.end_file(), "{name}");
        let manifest = backup_manifest("id", true, 2);
        assert!(writer.finish(&manifest), "{name}");
        assert_eq!(writer.error(), ZipError::None, "{name}");
        let offset = writer.offset();
        drop(writer);
        assert_eq!(
            offset,
            std::fs::metadata(&path).expect("the archive").len() as i64,
            "{name}"
        );

        let mut reader = ArchiveReader::new(&path);
        let info = reader.read_entries(&Default::default());
        assert!(info.ok(), "{name}: {}", info.detail);
        assert_eq!(info.entries.len(), 3, "{name}");
        assert_eq!(info.entries[0].path, "Pusty żółw", "{name}");
        assert!(info.entries[0].folder, "{name}");
        let entry = info.entries[1].clone();
        assert_eq!(entry.path, "Żółć/gęślą jaźń.md", "{name}");
        assert_eq!(entry.size, size as i64, "{name}");
        assert!(reader.verify(&entry, None), "{name}");
        assert_eq!(reader.read(&entry), Some(bytes.clone()), "{name}");
        assert_eq!(
            reader.read(&info.entries[2]),
            Some(b"ok".to_vec()),
            "{name}"
        );
        if level == 0 || size <= 3 {
            assert_eq!(entry.compressed_size, entry.size, "{name}");
        }
        if level > 0 && size > 100_000 && bytes == text(size) {
            assert!(entry.compressed_size < entry.size / 4, "{name}");
        }
        assert!(read_backup_manifest(&path).valid, "{name}");
        assert_eq!(read_backup_manifest(&path).notebook_id, "id", "{name}");
        // The checksum a streaming reader would compare.
        assert!(file_crc32(&path, None).is_some(), "{name}");
        assert_eq!(entry.crc32, crc32(&bytes), "{name}");
    }
}

#[test]
fn the_sizes_of_an_entry_are_in_its_local_header() {
    // Android's ZipInputStream, and every reader that goes entry by entry, takes the sizes and
    // the checksum from the local header: no data descriptor (bit 3) follows the entry.
    for (name, level) in [("stored", 0), ("deflated", 6)] {
        let bytes = text(50_000);
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()), utc());
        assert!(
            writer.begin_file(b"a.md", 0, bytes.len() as i64, level),
            "{name}"
        );
        assert!(writer.write(&bytes), "{name}");
        assert!(writer.end_file(), "{name}");
        assert!(writer.finish(&[]), "{name}");
        let zip = writer.into_inner().into_inner();
        assert_eq!(le32(&zip, 0), 0x0403_4b50, "{name}");
        assert_eq!(zip[6] & 0x08, 0, "{name}"); // no data descriptor
        assert_eq!(le32(&zip, 22) as usize, bytes.len(), "{name}");
        assert!(le32(&zip, 18) > 0, "{name}");
        assert_eq!(le32(&zip, 18) as usize == bytes.len(), level == 0, "{name}");
        assert_eq!(le32(&zip, 14), crc32(&bytes), "{name}");
    }
}

#[test]
fn many_entries_need_the_zip64_end() {
    // 65 535 entries do not fit the end record's counter: the ZIP64 end record carries them.
    let dir = TempDir::new();
    let path = dir.file("z.zip");
    let file = std::fs::File::create(&path).expect("the archive");
    let mut writer = ZipWriter::new(file, utc());
    let count = 70_000usize;
    for i in 0..count {
        assert!(writer.begin_file(format!("d{}/n{i}.md", i % 100).as_bytes(), 0, 0, 6));
        assert!(writer.end_file());
    }
    assert!(writer.finish(&backup_manifest("id", true, count as i32)));
    drop(writer);
    let mut reader = ArchiveReader::new(&path);
    let info = reader.read_entries(&Default::default());
    assert!(info.ok(), "{}", info.detail);
    assert_eq!(info.entries.len(), count);
    assert_eq!(info.entries.last().expect("entries").path, "d99/n69999.md");
    assert!(read_backup_manifest(&path).valid);
}

#[test]
fn an_entry_given_up_is_overwritten_by_the_next() {
    let dir = TempDir::new();
    let path = dir.file("z.zip");
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .expect("the archive");
    let mut writer = ZipWriter::new(file, utc());
    assert!(writer.begin_file("pierwszy.md".as_bytes(), 0, 2, 6));
    assert!(writer.write(b"ok"));
    assert!(writer.end_file());
    let big = noise(300_000, 3);
    assert!(writer.begin_file("zmienia się.md".as_bytes(), 0, big.len() as i64, 6));
    assert!(writer.write(&big[..200_000]));
    assert!(writer.in_file());
    writer.abandon_file();
    assert!(!writer.in_file());
    let third = "treść".as_bytes();
    assert!(writer.begin_file("trzeci.md".as_bytes(), 0, third.len() as i64, 0));
    assert!(writer.write(third));
    assert!(writer.end_file());
    assert!(writer.finish(&[]));
    let end = writer.offset();
    writer
        .device()
        .set_len(end as u64)
        .expect("the archive shortened");
    drop(writer);
    let mut reader = ArchiveReader::new(&path);
    let info = reader.read_entries(&Default::default());
    assert!(info.ok(), "{}", info.detail);
    assert_eq!(info.entries.len(), 2);
    assert_eq!(info.entries[0].path, "pierwszy.md");
    assert_eq!(info.entries[1].path, "trzeci.md");
    assert_eq!(
        reader.read(&info.entries[1]),
        Some("treść".as_bytes().to_vec())
    );
    assert!(std::fs::metadata(&path).expect("the archive").len() < 1000);
}

#[test]
fn a_size_limit_stops_the_archive() {
    let dir = TempDir::new();
    let path = dir.file("z.zip");
    let file = std::fs::File::create(&path).expect("the archive");
    let mut writer = ZipWriter::new(
        file,
        ZipOptions {
            max_bytes: 100_000,
            ..utc()
        },
    );
    let big = noise(200_000, 5);
    assert!(writer.begin_file(b"a.bin", 0, big.len() as i64, 0));
    let mut refused = false;
    for chunk in big.chunks(4096) {
        if !writer.write(chunk) {
            refused = true;
            break;
        }
    }
    assert!(refused);
    assert_eq!(writer.error(), ZipError::TooLarge);
    drop(writer);
    assert!(std::fs::metadata(&path).expect("the archive").len() <= 100_000);
}

#[test]
fn misuse_is_refused() {
    {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()), utc());
        assert!(writer.begin_file(b"a.md", 0, 3, 0));
        assert!(!writer.write(b"abcd")); // more than promised
        assert_eq!(writer.error(), ZipError::Misuse);
    }
    {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()), utc());
        assert!(writer.begin_file(b"a.md", 0, 3, 0));
        assert!(writer.write(b"ab"));
        assert!(!writer.end_file()); // fewer than promised
    }
    {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()), utc());
        assert!(!writer.begin_file(b"", 0, 3, 0));
    }
    {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()), utc());
        assert!(writer.begin_file(b"a.md", 0, 3, 0));
        assert!(!writer.finish(&[])); // an entry is open
    }
}

// ---- Beyond the C++ rows ----

#[test]
fn the_times_of_entries_are_dos_times_in_the_given_zone() {
    // 2026-11-02 14:30:05 UTC: DOS time (14 << 11 | 30 << 5 | 2) and date (46 << 9 | 11 << 5 | 2).
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()), utc());
    assert!(writer.begin_file(b"a.md", 1_793_629_805_000, 0, 0));
    assert!(writer.end_file());
    assert!(writer.finish(&[]));
    let zip = writer.into_inner().into_inner();
    let time = u16::from_le_bytes([zip[10], zip[11]]);
    let day = u16::from_le_bytes([zip[12], zip[13]]);
    assert_eq!(time, (14 << 11) | (30 << 5) | 2);
    assert_eq!(day, (46 << 9) | (11 << 5) | 2);
    // Before 1980 and after 2107 are clamped into the range ZIP can hold.
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()), utc());
    assert!(writer.begin_file(b"a.md", 0, 0, 0));
    assert!(writer.end_file());
    assert!(writer.begin_file(b"b.md", i64::MAX / 1000, 0, 0));
    assert!(writer.end_file());
    assert!(writer.finish(&[]));
    let zip = writer.into_inner().into_inner();
    let first_day = u16::from_le_bytes([zip[12], zip[13]]);
    assert_eq!(first_day >> 9, 0); // 1980
    assert_eq!(first_day & 0x1f, 2);
}

#[test]
fn what_the_writer_leaves_on_a_failed_device_is_an_error() {
    struct Refusing;
    impl std::io::Write for Refusing {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("a full disk"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    impl std::io::Seek for Refusing {
        fn seek(&mut self, _: std::io::SeekFrom) -> std::io::Result<u64> {
            Ok(0)
        }
    }
    let mut writer = ZipWriter::new(Refusing, utc());
    assert!(!writer.begin_file(b"a.md", 0, 3, 0));
    assert_eq!(writer.error(), ZipError::WriteFailed);
}
