//! Property tests of the parsers: whatever the bytes, nothing panics, paths stay inside the
//! archive, and what is written reads back.

mod common;

use brulion_io::{
    FileEntry, PasteTarget, ZipReadOptions, ZipWriteOptions, csv_row, gunzip, is_tar, parse_csv,
    parse_pasted_cells, paste_table_cells, read_tar, read_zip, sanitize_archive_path,
    table_from_csv, write_zip,
};
use common::*;
use proptest::prelude::*;

fn safe(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path
            .split('/')
            .any(|s| s.is_empty() || s == ".." || s == ".")
        && !path.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn zip_of_garbage_never_panics(data in proptest::collection::vec(any::<u8>(), 0..3000)) {
        let mut warnings = Vec::new();
        for e in read_zip(&data, &mut warnings, &ZipReadOptions::default()) {
            prop_assert!(safe(&e.path));
        }
    }

    #[test]
    fn zip_with_flipped_bytes_never_panics(
        flips in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..8)
    ) {
        let good = write_zip(
            &[
                FileEntry::new("a.md", vec![b'a'; 3000]),
                FileEntry::new("dir/b.md", "zażółć gęślą jaźń".as_bytes()),
                FileEntry::new("c.zip", write_zip(&[FileEntry::new("d.md", "d")], &ZipWriteOptions::default())),
            ],
            &ZipWriteOptions::default(),
        );
        let mut zip = good.clone();
        for (index, value) in &flips {
            let at = index.index(zip.len());
            zip[at] ^= value;
        }
        let mut warnings = Vec::new();
        for e in read_zip(&zip, &mut warnings, &ZipReadOptions::default()) {
            prop_assert!(safe(&e.path));
        }
    }

    #[test]
    fn zip_round_trips(
        items in proptest::collection::vec(
            (prop::sample::select(vec!["a.md", "b/c.md", "d.txt", "e/f/g.png", "../x.md", "Łódź.md"]),
             proptest::collection::vec(any::<u8>(), 0..300)),
            0..6)
    ) {
        let entries: Vec<FileEntry> = items.iter().map(|(p, d)| FileEntry::new(*p, d.clone())).collect();
        let zip = write_zip(&entries, &ZipWriteOptions::default());
        let mut expected: Vec<FileEntry> = Vec::new();
        for e in &entries {
            let path = sanitize_archive_path(&e.path);
            if !path.is_empty() && !expected.iter().any(|x| x.path == path) {
                expected.push(FileEntry::new(path, e.data.clone()));
            }
        }
        let (read, warnings) = {
            let mut w = Vec::new();
            let r = read_zip(&zip, &mut w, &ZipReadOptions::default());
            (r, w)
        };
        prop_assert!(warnings.is_empty(), "{:?}", warnings);
        prop_assert_eq!(read, expected);
    }

    #[test]
    fn sanitized_paths_are_safe(name in "\\PC{0,40}") {
        let path = sanitize_archive_path(&name);
        prop_assert!(path.is_empty() || safe(&path), "{:?}", path);
        // Matching C++ sanitizeArchivePath: NFC and drive-prefix stripping run before control-char
        // and leading-slash removal (e.g. "/a:" -> "a:", then "a:" -> ""), so a second pass is
        // still safe though not always identical.
        let again = sanitize_archive_path(&path);
        prop_assert!(again.is_empty() || safe(&again), "{:?}", again);
    }

    #[test]
    fn tar_of_garbage_never_panics(data in proptest::collection::vec(any::<u8>(), 0..3000)) {
        let _ = is_tar(&data);
        let mut warnings = Vec::new();
        for e in read_tar(&data, &mut warnings, &ZipReadOptions::default()) {
            prop_assert!(safe(&e.path));
        }
    }

    #[test]
    fn tar_with_flipped_bytes_never_panics(
        flips in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..8)
    ) {
        let mut tar = tar_archive(&[
            member("a.md", b"aaa", b'0', ""),
            member("b.md", &vec![b'b'; 700], b'0', "dir"),
        ]);
        for (index, value) in &flips {
            let at = index.index(tar.len());
            tar[at] ^= value;
        }
        let mut warnings = Vec::new();
        for e in read_tar(&tar, &mut warnings, &ZipReadOptions::default()) {
            prop_assert!(safe(&e.path));
        }
    }

    #[test]
    fn gunzip_of_garbage_never_panics(data in proptest::collection::vec(any::<u8>(), 0..300)) {
        let _ = gunzip(&data, 1 << 20);
    }

    #[test]
    fn csv_round_trips(
        table in proptest::collection::vec(
            proptest::collection::vec("[a-zA-Z0-9ąę ,;\"\n\r\t]{0,8}", 1..4), 0..5)
    ) {
        let mut text = String::new();
        for r in &table {
            text.push_str(&csv_row(r, ','));
            text.push_str("\r\n");
        }
        prop_assert_eq!(parse_csv(&text, ','), table);
    }

    #[test]
    fn csv_of_anything_never_panics(text in "\\PC{0,200}", separator in prop::sample::select(vec![',', ';', '\t'])) {
        let _ = parse_csv(&text, separator);
        let _ = table_from_csv(&text);
        let pasted = parse_pasted_cells(&text);
        let mut model = brulion_calc::TableModel {
            header: vec!["a".to_owned(), "b".to_owned()],
            aligns: vec![brulion_calc::TableAlign::None; 2],
            rows: vec![vec!["1".to_owned(), "2".to_owned()]],
        };
        let target = PasteTarget { rows: vec![0], column: 1, selected_rows: 1, selected_columns: 1 };
        let _ = paste_table_cells(&mut model, &target, &pasted.grid);
        prop_assert!(model.header.len() == 2);
    }
}
