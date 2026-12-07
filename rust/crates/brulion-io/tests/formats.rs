//! Archive and data formats of the io module: ZIP, tar, CSV (`tst_io_formats.cpp`; its iCalendar
//! functions are in `ical.rs`).

mod common;

use std::cell::Cell;
use std::rc::Rc;

use brulion_io::{
    FileEntry, ZipReadOptions, ZipWriteOptions, bytes_of, csv_field, csv_row, csv_safe_text,
    is_tar, is_zip, list_zip_file, parse_csv, read_tar, read_tar_file, read_zip, read_zip_file,
    sanitize_archive_path, write_zip,
};
use common::*;
use jiff::civil::datetime;

/// The largest piece, the total and the callback that counts a piece.
type PieceCounters = (Rc<Cell<i64>>, Rc<Cell<i64>>, Rc<dyn Fn(i64)>);

fn entry(path: &str, data: &[u8]) -> FileEntry {
    FileEntry::new(path, data)
}

fn zip_of(entries: &[FileEntry]) -> Vec<u8> {
    write_zip(entries, &ZipWriteOptions::default())
}

fn read(zip: &[u8]) -> (Vec<FileEntry>, Vec<String>) {
    let mut warnings = Vec::new();
    let read = read_zip(zip, &mut warnings, &ZipReadOptions::default());
    (read, warnings)
}

/// Clear the UTF-8 name flag (bit 11) in local and central headers.
fn without_utf8_flag(mut zip: Vec<u8>) -> Vec<u8> {
    let mut pos = 0;
    while let Some(at) = find(&zip, b"PK\x03\x04", pos) {
        zip[at + 7] &= !0x08;
        pos = at + 4;
    }
    pos = 0;
    while let Some(at) = find(&zip, b"PK\x01\x02", pos) {
        zip[at + 9] &= !0x08;
        pos = at + 4;
    }
    zip
}

// --- ZIP ---------------------------------------------------------------------------------------

#[test]
fn zip_round_trip() {
    let binary: Vec<u8> = (0..5000).map(|i: i32| (i * 7) as u8).collect();
    let entries = vec![
        entry(
            "Notatki/Zażółć gęślą jaźń.md",
            "# Łódź\n\n- [ ] zadanie 📅 2026-10-15\n".as_bytes(),
        ),
        entry("assets/zdjęcie.png", &binary),
        entry("pusty.md", b""),
        entry("głęboko/a/b/c.txt", &vec![b'x'; 100_000]),
    ];
    let zip = zip_of(&entries);
    assert!(is_zip(&zip));
    let (read, warnings) = read(&zip);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(read, entries);
    assert!(zip.len() < 100_000); // compressed
}

// An archive's entries listed without unpacking them (the Code mode file viewer): paths, sizes,
// the encrypted ones marked; cut at a limit; a file that is no archive is none.
#[test]
fn zip_listed() {
    let work = TempDir::new();
    let note = "Zażółć gęślą jaźń";
    let archive = saved(
        &work,
        "Paczka.zip",
        &zip_of(&[
            entry("Notatka ąćę.md", note.as_bytes()),
            entry("src/a/b.cpp", &vec![b'x'; 10_000]),
            entry("pusty.txt", b""),
        ]),
    );
    let listing = list_zip_file(&archive, 10_000);
    assert!(listing.ok);
    assert!(!listing.cut);
    assert_eq!(listing.entries.len(), 3);
    assert_eq!(listing.entries[0].path, "Notatka ąćę.md");
    assert_eq!(listing.entries[0].size, note.len() as i64);
    assert_eq!(listing.entries[1].path, "src/a/b.cpp");
    assert_eq!(listing.entries[1].size, 10_000);
    assert!(listing.entries[1].packed_size < 10_000);
    assert!(!listing.entries[1].encrypted);
    assert_eq!(listing.entries[2].size, 0);
    let two = list_zip_file(&archive, 2);
    assert!(two.ok);
    assert!(two.cut);
    assert_eq!(two.entries.len(), 2);
    assert!(!list_zip_file(&saved(&work, "nie.zip", b"to nie jest archiwum"), 10_000).ok);
    assert!(!list_zip_file(&work.file_path("brak.zip"), 10_000).ok);
}

#[test]
fn zip_is_deterministic() {
    let entries = vec![entry("a.md", b"alpha"), entry("b/c.md", b"beta")];
    assert_eq!(zip_of(&entries), zip_of(&entries));
    let o = ZipWriteOptions {
        modified: Some(datetime(2026, 10, 15, 9, 30, 0, 0)),
        ..Default::default()
    };
    assert_ne!(write_zip(&entries, &o), zip_of(&entries));
    assert_eq!(read(&write_zip(&entries, &o)).0, entries);
}

#[test]
fn zip_timestamps() {
    // DOS date/time fields of the first local header: dates outside 1980–2107 cannot be
    // represented and are clamped instead of overflowing into the other bit fields.
    let rows = [
        ("default", None, (1 << 5) | 1, 0),
        (
            "2026",
            Some(datetime(2026, 10, 15, 12, 0, 30, 0)),
            (46 << 9) | (10 << 5) | 15,
            (12 << 11) | 15,
        ),
        (
            "before 1980",
            Some(datetime(1970, 1, 1, 5, 0, 0, 0)),
            (1 << 5) | 1,
            0,
        ),
        (
            "after 2107",
            Some(datetime(2200, 6, 1, 5, 0, 0, 0)),
            (127 << 9) | (12 << 5) | 31,
            (23 << 11) | (59 << 5) | 29,
        ),
    ];
    for (name, modified, dos_date, dos_time) in rows {
        let o = ZipWriteOptions {
            modified,
            ..Default::default()
        };
        let zip = write_zip(&[entry("a.md", b"a")], &o);
        assert!(zip.len() > 30, "{name}");
        let le16 = |offset: usize| usize::from(zip[offset]) | (usize::from(zip[offset + 1]) << 8);
        assert_eq!(le16(12), dos_date, "{name}");
        assert_eq!(le16(10), dos_time, "{name}");
    }
}

#[test]
fn zip_store_and_levels() {
    let entries = vec![
        entry("a.txt", &vec![b'a'; 10_000]),
        entry("b.png", &vec![b'b'; 10_000]),
    ];
    let stored = ZipWriteOptions {
        compression_level: 0,
        ..Default::default()
    };
    let big = write_zip(&entries, &stored);
    let small = zip_of(&entries);
    assert!(big.len() > 20_000);
    assert!(small.len() > 10_000); // the PNG is stored
    assert!(small.len() < 12_000);
    assert_eq!(read(&big).0, entries);
    assert_eq!(read(&small).0, entries);
}

#[test]
fn zip_write_skips_unsafe_and_duplicates() {
    let zip = zip_of(&[
        entry("../../etc/passwd", b"x"),
        entry("/abs/path.md", b"y"),
        entry("dup.md", b"first"),
        entry("dup.md", b"second"),
        entry("./..", b"nothing"),
        entry("", b"empty"),
    ]);
    let (read, _) = read(&zip);
    assert_eq!(
        entry_paths(&read),
        strings(&["abs/path.md", "dup.md", "etc/passwd"])
    );
    assert_eq!(entry_data(&read, "dup.md"), b"first");
}

#[test]
fn zip_nested() {
    let inner = zip_of(&[entry("Strona.md", b"inner"), entry("sub/x.md", b"x")]);
    let deeper = zip_of(&[entry("deep.zip", &zip_of(&[entry("z.md", b"z")]))]);
    let outer = zip_of(&[
        entry("top.md", b"top"),
        entry("Export/Part-1.zip", &inner),
        entry("nest/two.zip", &deeper),
        entry("bad.zip", b"PK\x03\x04garbage"),
    ]);
    let (read, warnings) = read(&outer);
    assert_eq!(
        entry_paths(&read),
        strings(&[
            "Export/Strona.md",
            "Export/sub/x.md",
            "bad.zip",
            "nest/z.md",
            "top.md"
        ])
    );
    assert_eq!(warnings.len(), 1); // bad.zip kept as a file
    let flat = ZipReadOptions {
        expand_nested: false,
        ..Default::default()
    };
    let mut w = Vec::new();
    assert_eq!(
        entry_paths(&read_zip(&outer, &mut w, &flat)),
        strings(&["Export/Part-1.zip", "bad.zip", "nest/two.zip", "top.md"])
    );
    let shallow = ZipReadOptions {
        max_nesting_depth: 1,
        ..Default::default()
    };
    assert!(entry_paths(&read_zip(&outer, &mut w, &shallow)).contains(&"nest/deep.zip".to_owned()));
}

#[test]
fn zip_limits() {
    let zip = zip_of(&[
        entry("small.md", b"abc"),
        entry("big.md", &vec![b'x'; 5000]),
    ]);
    let o = ZipReadOptions {
        max_entry_size: 1000,
        ..Default::default()
    };
    let mut warnings = Vec::new();
    assert_eq!(
        entry_paths(&read_zip(&zip, &mut warnings, &o)),
        strings(&["small.md"])
    );
    assert_eq!(warnings.len(), 1);
    let total = ZipReadOptions {
        max_total_size: 100,
        ..Default::default()
    };
    warnings.clear();
    assert_eq!(
        entry_paths(&read_zip(&zip, &mut warnings, &total)),
        strings(&["small.md"])
    );
    assert_eq!(warnings.len(), 1);
    let count = ZipReadOptions {
        max_entries: 1,
        ..Default::default()
    };
    assert_eq!(read_zip(&zip, &mut Vec::new(), &count).len(), 1);
}

// --- unpacked into files of a staging folder -------------------------------------------------

/// The size of the 24 MB film of the C++ test, kept: the unpacking is by pieces either way.
const FILM: i64 = 24 << 20;

#[test]
fn zip_file_stages_large_entries_in_pieces() {
    for deflated in [false, true] {
        // A film from an archive on disk: unpacked a piece at a time into the staging folder, the
        // notes and small files in memory as before.
        let work = TempDir::new();
        let staging = TempDir::new();
        let film = pattern(FILM, 0);
        let icon = pattern(4096, 1);
        let write = ZipWriteOptions {
            store_compressed_formats: !deflated,
            compression_level: if deflated { 1 } else { 0 },
            ..Default::default()
        };
        let archive = saved(
            &work,
            "Eksport.zip",
            &write_zip(
                &[
                    entry("Notatka ąćę.md", "Zażółć gęślą jaźń".as_bytes()),
                    entry("assets/łódź.mp4", &film),
                    entry("assets/ikona.png", &icon),
                ],
                &write,
            ),
        );
        let largest = Rc::new(Cell::new(0i64));
        let total = Rc::new(Cell::new(0i64));
        let (l, t) = (Rc::clone(&largest), Rc::clone(&total));
        let options = ZipReadOptions {
            staging_folder: staging.path(),
            on_staged_piece: Some(Rc::new(move |bytes| {
                l.set(l.get().max(bytes));
                t.set(t.get() + bytes);
            })),
            ..Default::default()
        };
        let mut warnings = Vec::new();
        let read = read_zip_file(&archive, &mut warnings, &options);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(
            entry_paths(&read),
            strings(&["Notatka ąćę.md", "assets/ikona.png", "assets/łódź.mp4"])
        );
        let get = |path: &str| read.iter().find(|e| e.path == path).unwrap().clone();
        let staged = get("assets/łódź.mp4");
        assert!(staged.on_disk());
        assert!(staged.data.is_empty());
        assert_eq!(staged.size(), film.len() as i64);
        assert!(staged.file.starts_with(&format!("{}/", staging.path())));
        assert!(bytes_of(&staged) == film);
        assert_eq!(total.get(), film.len() as i64);
        assert!(largest.get() <= 256 * 1024, "{}", largest.get()); // the buffers
        assert!(!get("assets/ikona.png").on_disk()); // small: in memory
        assert_eq!(get("assets/ikona.png").data, icon);
        assert!(!get("Notatka ąćę.md").on_disk()); // a note: always in memory
        // The same archive from memory unpacks to the same content.
        let (from_memory, _) = self::read(&std::fs::read(&archive).unwrap());
        assert!(entry_data(&from_memory, "assets/łódź.mp4") == film);
    }
}

#[test]
fn zip_file_staging_keeps_the_limits_and_paths() {
    let work = TempDir::new();
    let staging = TempDir::new();
    let big = pattern(3 << 20, 2);
    let archive = saved(
        &work,
        "a.zip",
        &zip_of(&[
            entry("../../poza/ucieczka.pdf", &big),
            entry("za-duży.mov", &pattern(5 << 20, 3)),
        ]),
    );
    let options = ZipReadOptions {
        staging_folder: staging.path(),
        max_entry_size: 4 << 20,
        ..Default::default()
    };
    let mut warnings = Vec::new();
    let read = read_zip_file(&archive, &mut warnings, &options);
    // ".." resolved inside the archive; the file lands in the staging folder, nowhere else.
    assert_eq!(entry_paths(&read), strings(&["poza/ucieczka.pdf"]));
    assert!(read[0].file.starts_with(&format!("{}/", staging.path())));
    assert!(bytes_of(&read[0]) == big);
    assert_eq!(warnings.len(), 1); // the one over max_entry_size, never unpacked
    assert_eq!(staging.files(), 1);
    // The total holds as before: nothing past it is unpacked.
    let staging2 = TempDir::new();
    let total = ZipReadOptions {
        staging_folder: staging2.path(),
        max_entry_size: 64 << 20,
        max_total_size: 4 << 20,
        ..Default::default()
    };
    warnings.clear();
    assert_eq!(read_zip_file(&archive, &mut warnings, &total).len(), 1);
    assert_eq!(staging2.files(), 1);
}

#[test]
fn zip_file_damaged_staged_entry_leaves_nothing() {
    let work = TempDir::new();
    let staging = TempDir::new();
    let film = pattern(2 << 20, 4);
    let write = ZipWriteOptions {
        store_compressed_formats: false,
        ..Default::default()
    };
    let mut zip = write_zip(&[entry("film.mp4", &film), entry("a.md", b"a")], &write);
    let at = find(&zip, b"film.mp4", 0).unwrap();
    zip[at + 8 + 1000] ^= 0x5a; // inside the compressed data
    let archive = saved(&work, "uszkodzony.zip", &zip);
    let options = ZipReadOptions {
        staging_folder: staging.path(),
        ..Default::default()
    };
    let mut warnings = Vec::new();
    let read = read_zip_file(&archive, &mut warnings, &options);
    assert_eq!(entry_paths(&read), strings(&["a.md"]));
    assert_eq!(warnings.len(), 1);
    assert_eq!(staging.files(), 0);
    // Not a ZIP at all: a warning, nothing read.
    warnings.clear();
    assert!(
        read_zip_file(
            &saved(&work, "nie.zip", b"to nie jest archiwum"),
            &mut warnings,
            &options
        )
        .is_empty()
    );
    assert_eq!(warnings.len(), 1);
    assert!(read_zip_file(&work.file_path("brak.zip"), &mut warnings, &options).is_empty());
}

#[test]
fn zip_malformed() {
    let good = zip_of(&[entry("a.md", &vec![b'a'; 3000]), entry("b.md", b"b")]);
    let mut corrupt = good.clone();
    corrupt[40] ^= 0x55; // inside the compressed data of a.md
    let rows: Vec<(&str, Vec<u8>)> = vec![
        ("empty", Vec::new()),
        ("text", b"hello world, not a zip".to_vec()),
        ("magic only", b"PK\x03\x04".to_vec()),
        ("truncated", good[..good.len() / 2].to_vec()),
        ("no central directory", good[..good.len() - 22].to_vec()),
        ("corrupt data", corrupt),
    ];
    for (name, data) in rows {
        let (read, warnings) = read(&data);
        assert!(!warnings.is_empty(), "{name}");
        for e in &read {
            assert!(!e.path.is_empty(), "{name}");
        }
    }
}

#[test]
fn zip_legacy_names() {
    // A name without the UTF-8 flag in CP437 ("café.txt", é = 0x82) and one that is valid UTF-8.
    let mut zip = zip_of(&[entry("caf_.txt", b"cp437"), entry("zaz_.txt", b"utf8")]);
    zip = patched(zip, b"caf_", b"caf\x82");
    zip = patched(without_utf8_flag(zip), b"z_.txt", "ż.txt".as_bytes());
    let (read, _) = read(&zip);
    assert_eq!(read.len(), 2);
    assert_eq!(read[0].path, "café.txt");
    assert_eq!(read[0].data, b"cp437");
    assert_eq!(read[1].path, "zaż.txt");
    assert_eq!(read[1].data, b"utf8");
}

#[test]
fn sanitize_archive_path_rows() {
    let rows = [
        ("plain", "a/b.md", "a/b.md"),
        ("backslashes", "a\\b\\c.md", "a/b/c.md"),
        ("absolute", "/etc/passwd", "etc/passwd"),
        ("drive letter", "C:\\Users\\x.md", "Users/x.md"),
        ("parent escape", "../../x.md", "x.md"),
        ("parent inside", "a/b/../c.md", "a/c.md"),
        ("dots and empties", "./a//./b/", "a/b"),
        ("control chars", "a\u{1}b/\u{7f}c.md", "ab/c.md"),
        ("polish nfd", "Z\u{307}o\u{301}\u{142}w.md", "Żółw.md"),
        ("only dots", "../..", ""),
    ];
    for (name, input, expected) in rows {
        assert_eq!(sanitize_archive_path(input), expected, "{name}");
    }
}

// --- tar ---------------------------------------------------------------------------------------

fn tar_read(tar: &[u8]) -> (Vec<FileEntry>, Vec<String>) {
    let mut warnings = Vec::new();
    let read = read_tar(tar, &mut warnings, &ZipReadOptions::default());
    (read, warnings)
}

#[test]
fn tar_read_members() {
    let mut long_name = b"very/".to_vec();
    long_name.extend(vec![b'n'; 120]);
    long_name.extend_from_slice(b".md");
    let mut long_data = long_name.clone();
    long_data.push(0);
    let tar = tar_archive(&[
        member(
            "0123456789abcdef0123456789abcdef.md",
            "Notatka\n\nTreść ąę\n".as_bytes(),
            b'0',
            "",
        ),
        member("resources/", b"", b'5', ""),
        member("img.png", &vec![b'p'; 700], b'0', "resources"),
        member("././@LongLink", &long_data, b'L', ""),
        member("truncated-name", b"long body", b'0', ""),
        member("pax", "28 path=pax/real name ż.md\n".as_bytes(), b'x', ""),
        member("PaxShort", b"pax body", b'0', ""),
        member("link", b"", b'2', ""),
        member("../escape.md", b"x", b'0', ""),
    ]);
    assert!(is_tar(&tar));
    let (read, warnings) = tar_read(&tar);
    assert!(warnings.is_empty(), "{warnings:?}");
    let long = String::from_utf8(long_name).unwrap();
    let mut expected = strings(&[
        "0123456789abcdef0123456789abcdef.md",
        "escape.md",
        "pax/real name ż.md",
        "resources/img.png",
    ]);
    expected.push(long.clone());
    expected.sort();
    assert_eq!(entry_paths(&read), expected);
    assert_eq!(entry_data(&read, "resources/img.png"), vec![b'p'; 700]);
    assert_eq!(
        String::from_utf8(entry_data(&read, "0123456789abcdef0123456789abcdef.md")).unwrap(),
        "Notatka\n\nTreść ąę\n"
    );
    assert_eq!(entry_data(&read, &long), b"long body");
}

fn piece_counters() -> PieceCounters {
    let largest = Rc::new(Cell::new(0i64));
    let total = Rc::new(Cell::new(0i64));
    let (l, t) = (Rc::clone(&largest), Rc::clone(&total));
    let on_piece: Rc<dyn Fn(i64)> = Rc::new(move |bytes| {
        l.set(l.get().max(bytes));
        t.set(t.get() + bytes);
    });
    (largest, total, on_piece)
}

#[test]
fn tar_file_stages_large_entries_in_pieces() {
    // A Joplin JEX on disk: read header by header, the film copied into the staging folder a
    // piece at a time, the notes and small files in memory as from read_tar().
    let work = TempDir::new();
    let staging = TempDir::new();
    let film = pattern(FILM, 5);
    let icon = pattern(4096, 6);
    let tar = tar_archive(&[
        member("0123abcd.md", "Zażółć gęślą jaźń\n".as_bytes(), b'0', ""),
        member("resources/łódź.mp4", &film, b'0', ""),
        member("resources/ikona.png", &icon, b'0', ""),
    ]);
    let archive = saved(&work, "Eksport.jex", &tar);
    let (largest, total, on_piece) = piece_counters();
    let options = ZipReadOptions {
        staging_folder: staging.path(),
        on_staged_piece: Some(on_piece),
        ..Default::default()
    };
    let mut warnings = Vec::new();
    let read = read_tar_file(&archive, &mut warnings, &options);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        entry_paths(&read),
        strings(&["0123abcd.md", "resources/ikona.png", "resources/łódź.mp4"])
    );
    let get = |path: &str| read.iter().find(|e| e.path == path).unwrap().clone();
    let staged = get("resources/łódź.mp4");
    assert!(staged.on_disk());
    assert!(staged.data.is_empty());
    assert_eq!(staged.size(), film.len() as i64);
    assert!(staged.file.starts_with(&format!("{}/", staging.path())));
    assert!(bytes_of(&staged) == film);
    assert_eq!(total.get(), film.len() as i64);
    assert!(largest.get() <= 256 * 1024, "{}", largest.get());
    assert_eq!(get("resources/ikona.png").data, icon);
    assert!(!get("0123abcd.md").on_disk());
    // Without a staging folder everything comes into memory, as read_tar() gives it.
    let whole = read_tar_file(&archive, &mut Vec::new(), &ZipReadOptions::default());
    assert!(entry_data(&whole, "resources/łódź.mp4") == film);
    assert_eq!(entry_paths(&whole), entry_paths(&tar_read(&tar).0));
}

#[test]
fn tar_file_keeps_the_limits_and_warnings() {
    let work = TempDir::new();
    let staging = TempDir::new();
    let tar = tar_archive(&[
        member("a.md", b"aaa", b'0', ""),
        member("za-duży.mov", &pattern(5 << 20, 7), b'0', ""),
        member("b.pdf", &pattern(3 << 20, 8), b'0', ""),
    ]);
    let archive = saved(&work, "a.tar", &tar);
    let options = ZipReadOptions {
        staging_folder: staging.path(),
        max_entry_size: 4 << 20,
        ..Default::default()
    };
    let mut warnings = Vec::new();
    // Too large: skipped (never read), the rest goes on.
    assert_eq!(
        entry_paths(&read_tar_file(&archive, &mut warnings, &options)),
        strings(&["a.md", "b.pdf"])
    );
    assert_eq!(warnings.len(), 1);
    // Damaged and cut archives: what was read so far, a warning, nothing left in the staging folder.
    let cut = tar[..512 + 512 + 512 + (1 << 20)].to_vec();
    let renamed = patched(tar.clone(), b"b.pdf", b"X.pdf");
    for bad in [cut, renamed] {
        let staging2 = TempDir::new();
        let o = ZipReadOptions {
            staging_folder: staging2.path(),
            ..Default::default()
        };
        warnings.clear();
        let read = read_tar_file(&saved(&work, "zły.tar", &bad), &mut warnings, &o);
        assert_eq!(entry_paths(&read)[0], "a.md");
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].contains("truncated") || warnings[0].contains("damaged"),
            "{}",
            warnings[0]
        ); // (never taken for a full disk)
        // (Only what was read whole stays staged: the cut film is gone.)
        let staged = read.iter().filter(|e| e.on_disk()).count();
        assert_eq!(staging2.files(), staged);
    }
    warnings.clear();
    assert!(
        read_tar_file(
            &work.file_path("brak.tar"),
            &mut warnings,
            &ZipReadOptions::default()
        )
        .is_empty()
    );
    assert_eq!(warnings.len(), 1);
}

#[test]
fn tar_file_boundaries() {
    let work = TempDir::new();
    let staging = TempDir::new();
    // No end blocks, an empty file last: its header ends the file and is still read.
    let mut tar = tar_archive(&[
        member("a.md", b"aaa", b'0', ""),
        member("pusty.md", b"", b'0', ""),
    ]);
    tar.truncate(tar.len() - 1024);
    let none = ZipReadOptions::default();
    assert_eq!(
        entry_paths(&read_tar_file(
            &saved(&work, "bez-końca.tar", &tar),
            &mut Vec::new(),
            &none
        )),
        strings(&["a.md", "pusty.md"])
    );
    // The limits are inclusive: a total of exactly max_total_size is read, one byte more is not.
    let three = tar_archive(&[
        member("1.md", &vec![b'1'; 600], b'0', ""),
        member("2.md", &vec![b'2'; 400], b'0', ""),
        member("3.md", &[b'3'; 10], b'0', ""),
    ]);
    let file = saved(&work, "trzy.tar", &three);
    let mut limits = ZipReadOptions {
        max_total_size: 1000,
        ..Default::default()
    };
    let mut warnings = Vec::new();
    assert_eq!(
        entry_paths(&read_tar_file(&file, &mut warnings, &limits)),
        strings(&["1.md", "2.md"])
    );
    assert_eq!(warnings.len(), 1);
    limits.max_total_size = 1010;
    assert_eq!(read_tar_file(&file, &mut Vec::new(), &limits).len(), 3);
    limits.max_entries = 2;
    warnings.clear();
    assert_eq!(read_tar_file(&file, &mut warnings, &limits).len(), 2);
    assert_eq!(warnings.len(), 1);
    // Staged only above stage_above; a last piece of one byte is copied too.
    let film = pattern(256 * 1024 + 1, 9);
    let films = saved(
        &work,
        "filmy.tar",
        &tar_archive(&[
            member("równo.mp4", &[b'r'; 100], b'0', ""),
            member("film.mp4", &film, b'0', ""),
        ]),
    );
    let staged = ZipReadOptions {
        staging_folder: staging.path(),
        stage_above: 100,
        ..Default::default()
    };
    warnings.clear();
    let read = read_tar_file(&films, &mut warnings, &staged);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(read.len(), 2);
    assert!(!read[0].on_disk()); // exactly stage_above: in memory
    assert!(read[1].on_disk());
    assert!(bytes_of(&read[1]) == film);
}

#[test]
fn tar_malformed() {
    assert!(!is_tar(b""));
    assert!(!is_tar(&[0u8; 512]));
    assert!(!is_tar(&zip_of(&[entry("a", b"b")])));
    let tar = tar_archive(&[
        member("a.md", b"aaa", b'0', ""),
        member("b.md", &vec![b'b'; 2000], b'0', ""),
    ]);
    // Damaged second header: the first file is still read.
    let mut damaged = tar.clone();
    damaged[1024 + 3] = b'X';
    let (read, warnings) = tar_read(&damaged);
    assert_eq!(entry_paths(&read), strings(&["a.md"]));
    assert_eq!(warnings.len(), 1);
    // Truncated data of the second file.
    let (read, warnings) = tar_read(&tar[..1024 + 512 + 100]);
    assert_eq!(entry_paths(&read), strings(&["a.md"]));
    assert_eq!(warnings.len(), 1);
    // Garbage.
    let (read, warnings) = tar_read(&vec![b'z'; 2000]);
    assert!(read.is_empty());
    assert_eq!(warnings.len(), 1);
}

// --- CSV ---------------------------------------------------------------------------------------

fn rows(items: &[&[&str]]) -> Vec<Vec<String>> {
    items.iter().map(|r| strings(r)).collect()
}

#[test]
fn csv_parse_rows() {
    let table: Vec<(&str, &str, Vec<Vec<String>>)> = vec![
        ("simple", "a,b\nc,d", rows(&[&["a", "b"], &["c", "d"]])),
        (
            "crlf + final newline",
            "Imię,Miasto\r\nŻaneta,Łódź\r\n",
            rows(&[&["Imię", "Miasto"], &["Żaneta", "Łódź"]]),
        ),
        (
            "quotes",
            "\"a,b\",\"say \"\"hi\"\"\",c",
            rows(&[&["a,b", "say \"hi\"", "c"]]),
        ),
        (
            "newline in quotes",
            "\"line1\nline2\",x\ny,z",
            rows(&[&["line1\nline2", "x"], &["y", "z"]]),
        ),
        (
            "empty fields",
            ",,\na,,",
            rows(&[&["", "", ""], &["a", "", ""]]),
        ),
        (
            "bom",
            "\u{FEFF}Name,Tags\nX,\"a, b\"",
            rows(&[&["Name", "Tags"], &["X", "a, b"]]),
        ),
        ("stray quote", "ab\"c,d", rows(&[&["ab\"c", "d"]])),
        ("unterminated quote", "\"abc,d\nx", rows(&[&["abc,d\nx"]])),
        ("empty", "", Vec::new()),
    ];
    for (name, input, expected) in table {
        assert_eq!(parse_csv(input, ','), expected, "{name}");
    }
}

#[test]
fn csv_write() {
    assert_eq!(csv_field("plain", ','), "plain");
    assert_eq!(csv_field("a,b", ','), "\"a,b\"");
    assert_eq!(csv_field("say \"hi\"", ','), "\"say \"\"hi\"\"\"");
    assert_eq!(csv_field("two\nlines", ','), "\"two\nlines\"");
    assert_eq!(csv_field(" padded", ','), "\" padded\"");
    assert_eq!(
        csv_row(&["Zadanie", "a;b", "", "x,y"], ','),
        "Zadanie,a;b,,\"x,y\""
    );
    assert_eq!(csv_row(&["a;b", "c"], ';'), "\"a;b\";c");
    // Round trip.
    let table = rows(&[&["ą,ę", "\"q\"", "multi\r\nline"], &["", "x", " y "]]);
    let mut text = String::new();
    for r in &table {
        text.push_str(&csv_row(r, ','));
        text.push_str("\r\n");
    }
    assert_eq!(parse_csv(&text, ','), table);
}

#[test]
fn csv_safe_text_rows() {
    let table = [
        ("formula", "=HYPERLINK(\"x\")", "'=HYPERLINK(\"x\")"),
        ("plus", "+cmd", "'+cmd"),
        ("at", "@SUM(A1)", "'@SUM(A1)"),
        ("dash text", "-zadanie", "'-zadanie"),
        ("negative number", "-5.5", "-5.5"),
        ("normal", "Kup mleko", "Kup mleko"),
        ("empty", "", ""),
    ];
    for (name, input, expected) in table {
        assert_eq!(csv_safe_text(input), expected, "{name}");
    }
}
