//! The file-system side of `tests/core/vault/tst_vault_paths.cpp`: `vaultutil::readContent()`
//! (every row; the system files of /proc and /dev over the real disk, in `vault_stdfs.rs`), and
//! the vault's paths on storage — NFD and NFC spellings, letters' case on case-insensitive storage
//! — resolved to one entry (property tests). The pure path functions' rows are in
//! `util_paths.rs`.

mod common;

use brulion_vault::util::{ContentRead, read_content};
use brulion_vault::{ChangeSource, MemFs};
use common::*;
use proptest::prelude::*;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Status {
    Ok,
    TooBig,
    Link,
    Failed,
}

fn status(read: &ContentRead) -> Status {
    match read {
        ContentRead::Ok(_) => Status::Ok,
        ContentRead::TooBig => Status::TooBig,
        ContentRead::Link => Status::Link,
        ContentRead::Failed(_) => Status::Failed,
    }
}

#[test]
fn read_content_rows() {
    let note = "# Zakupy\r\n- mleko, jaja\nzażółć gęślą jaźń\n"
        .as_bytes()
        .to_vec();
    let big = "ąę".repeat(1024).into_bytes();
    let rows: Vec<(&str, &str, Vec<u8>, u64, Status)> = vec![
        ("a note", "file", note.clone(), 1024, Status::Ok),
        (
            "exactly the limit",
            "file",
            big.clone(),
            big.len() as u64,
            Status::Ok,
        ),
        (
            "one byte over",
            "file",
            big.clone(),
            big.len() as u64 - 1,
            Status::TooBig,
        ),
        ("empty", "file", Vec::new(), 0, Status::Ok),
        ("missing", "missing", Vec::new(), 1024, Status::Failed),
        ("a folder", "folder", Vec::new(), 1024, Status::Failed),
        ("a link to a file", "link", note.clone(), 1024, Status::Link),
    ];
    for (row, kind, content, limit, expected) in rows {
        let fs = MemFs::new();
        let path = "/tmp/r/Notatka.md";
        assert!(fs.mkdir_p("/tmp/r"));
        match kind {
            "file" => assert!(fs.write_file(path, &content, None)),
            "link" => {
                assert!(fs.write_file("/tmp/r/cel.md", &content, None));
                assert!(fs.symlink("/tmp/r/cel.md", path));
            }
            "folder" => assert!(fs.mkdir_p(path)),
            _ => {}
        }
        let read = read_content(&fs, path, limit);
        assert_eq!(status(&read), expected, "{row}");
        match read {
            ContentRead::Ok(bytes) => assert_eq!(bytes, content, "{row}"),
            ContentRead::Failed(error) => assert!(!error.is_empty(), "{row}"),
            _ => {}
        }
    }
}

#[test]
fn a_sparse_file_over_the_limit_is_never_read() {
    let fs = MemFs::new();
    assert!(fs.write_sparse("/tmp/r/duży.bin", 10 * 1024 * 1024));
    assert_eq!(
        read_content(&fs, "/tmp/r/duży.bin", 1024),
        ContentRead::TooBig
    );
}

/// A spelling of `name` storage may hold: NFC, NFD, or with its letters' case changed.
fn spelled(name: &str, form: u8) -> String {
    match form {
        0 => name.nfc().collect(),
        1 => name.nfd().collect(),
        _ => name.nfd().collect::<String>().to_uppercase(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A note written under an NFD spelling (copied from macOS) is one entry under its NFC path:
    /// read, written and renamed through it, never duplicated on disk.
    #[test]
    fn nfd_spellings_resolve_to_one_entry(
        folder in "[A-Za-ząćęłńóśźżĄĆĘŁŃÓŚŹŻ]{1,8}",
        name in "[a-ząćęłńóśźż ]{1,10}",
        text in "[a-ząćęłńóśźż \n]{0,30}",
    ) {
        let mut f = Fixture::new();
        let nfc_path = format!("{}/{}.md", spelled(&folder, 0), spelled(name.trim(), 0));
        prop_assume!(!name.trim().is_empty());
        let disk = format!("{}/{}.md", spelled(&folder, 1), spelled(name.trim(), 1));
        f.write(&disk, text.as_bytes());
        prop_assert!(f.open());
        prop_assert_eq!(f.files(), vec![nfc_path.clone()]);
        prop_assert_eq!(f.text(&nfc_path), text.clone());
        prop_assert!(f.v().write_text(&nfc_path, "nowa treść", ChangeSource::User));
        prop_assert_eq!(f.disk_files(), vec![disk.clone()]);
        prop_assert!(f.v().rescan().is_empty());
        prop_assert!(f.v().rename(&nfc_path, "Gotowe.md", ChangeSource::User));
        prop_assert_eq!(f.disk_files(), strings(&["Gotowe.md"]));
        prop_assert_eq!(f.read("Gotowe.md"), "nowa treść".as_bytes().to_vec());
    }

    /// On case-insensitive storage a path in any letter case reaches the one entry the vault
    /// knows: `create()` never makes a second file, `existing_case()` gives its spelling.
    #[test]
    fn case_variants_resolve_to_one_entry(name in "[a-ząćęłńóśźż]{1,10}", form in 0u8..3) {
        let mut f = Fixture::new();
        f.fs.set_case_insensitive(true);
        let stored = format!("Projekty/{name}.md");
        f.write(&stored, "jest");
        prop_assert!(f.open());
        let asked = format!("{}/{}.md", spelled("projekty", 2), spelled(&name, form));
        let asked: String = asked.nfc().collect();
        prop_assert_eq!(f.v().existing_case(&asked.to_lowercase()), stored.clone());
        let created = f.v().create(&asked, "nowa", ChangeSource::User);
        prop_assert!(created.starts_with("Projekty/"), "{}", created);
        prop_assert_ne!(created.to_lowercase(), stored.to_lowercase());
        prop_assert_eq!(f.read(&stored), b"jest".to_vec());
        prop_assert_eq!(f.disk_files().len(), 2);
    }
}
