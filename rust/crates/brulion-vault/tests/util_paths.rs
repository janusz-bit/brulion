//! `tst_vault_paths`' rows of the path helpers (vaultutil) and the bounded reads: ancestors,
//! within, rebase, insertBeforeExtension, uniqueName, trashStamp, stripTrashStamp, isTextPath,
//! isTracked, decodeUtf8, readContent (over the in-memory file system and the real disk).

use std::collections::HashSet;

use brulion_vault::util::{self, ContentRead};
use brulion_vault::{MemFs, StdFs, VaultFs};

#[test]
fn ancestors() {
    let rows: &[(&str, &str, &[&str])] = &[
        ("deep", "a/b/c.md", &["a", "a/b"]),
        ("top level", "c.md", &[]),
        (
            "polish",
            "Książki/Żółw/Lalka.md",
            &["Książki", "Książki/Żółw"],
        ),
        ("empty", "", &[]),
    ];
    for (name, path, expected) in rows {
        assert_eq!(util::ancestors(path), *expected, "{name}");
    }
}

#[test]
fn within() {
    let rows = [
        ("inside", "a/b.md", "a", true, true),
        ("same", "a", "a", true, false),
        ("prefix only", "ab/c.md", "a", false, false),
        ("root contains all", "x.md", "", true, true),
        ("root itself", "", "", true, false),
        ("sibling with space", "a b/c.md", "a", false, false),
        ("deeper", ".trash/a/b/c.md", ".trash", true, true),
    ];
    for (name, path, dir, within, strictly) in rows {
        assert_eq!(util::is_within(path, dir), within, "{name}");
        assert_eq!(util::is_strictly_within(path, dir), strictly, "{name}");
    }
}

#[test]
fn rebase() {
    let rows = [
        ("file in folder", "a/x/y.md", "a", "b", "b/x/y.md"),
        ("the folder itself", "a", "a", "Archiwum/a", "Archiwum/a"),
        ("to root", "a/x.md", "a", "", "x.md"),
        ("from root", "x.md", "", "b", "b/x.md"),
        (
            "polish",
            "Projekty/Dom/ściana.md",
            "Projekty",
            "Archiwum/Projekty 2025",
            "Archiwum/Projekty 2025/Dom/ściana.md",
        ),
    ];
    for (name, path, from, to, expected) in rows {
        assert_eq!(util::rebase(path, from, to), expected, "{name}");
    }
}

#[test]
fn insert_before_extension() {
    let rows = [
        ("markdown", "a/b.md", false, "a/b 2.md"),
        ("no extension", "a/Zakupy", false, "a/Zakupy 2"),
        ("dot file", ".env", false, ".env 2"),
        (
            "dot in folder name",
            "v1.0/notatka",
            false,
            "v1.0/notatka 2",
        ),
        (
            "folder keeps dots",
            "Archiwum.2025",
            true,
            "Archiwum.2025 2",
        ),
        ("two dots", "plik.tar.gz", false, "plik.tar 2.gz"),
        ("keeps case", "Raport.PDF", false, "Raport 2.PDF"),
    ];
    for (name, path, is_dir, expected) in rows {
        assert_eq!(
            util::insert_before_extension(path, " 2", is_dir),
            expected,
            "{name}"
        );
    }
}

#[test]
fn unique_name() {
    let taken: HashSet<&str> = [
        "Nowa notatka.md",
        "Nowa notatka 2.md",
        "Raport.PDF",
        "Projekt",
    ]
    .into_iter()
    .collect();
    let is_taken = |p: &str| taken.contains(p);
    assert_eq!(util::unique_name("Inna.md", is_taken, false), "Inna.md");
    assert_eq!(
        util::unique_name("Nowa notatka.md", is_taken, false),
        "Nowa notatka 3.md"
    );
    assert_eq!(
        util::unique_name("Raport.PDF", is_taken, false),
        "Raport 2.PDF"
    );
    assert_eq!(util::unique_name("Projekt", is_taken, true), "Projekt 2");
}

#[test]
fn trash_stamp() {
    assert_eq!(
        util::trash_stamp(jiff::civil::date(2026, 10, 14).at(10, 11, 12, 0)),
        "20261014-101112"
    );
    assert_eq!(
        util::trash_stamp(jiff::civil::date(2026, 1, 2).at(3, 4, 5, 0)),
        "20260102-030405"
    );
}

#[test]
fn strip_trash_stamp() {
    let rows = [
        ("file", "a (20261014-101112).md", "a.md"),
        ("numbered", "x (20261002-090000) 3.md", "x.md"),
        ("folder", "Notatki (20261001-080000)", "Notatki"),
        ("no stamp", "Zażółć gęślą jaźń.md", "Zażółć gęślą jaźń.md"),
        (
            "stamp in the middle stays",
            "a (20261014-101112) b.md",
            "a (20261014-101112) b.md",
        ),
        ("not a stamp", "a (2026).md", "a (2026).md"),
        // (Beyond the C++ rows: two extensions, digits that are no ASCII, two stamps.)
        (
            "before the last extension only",
            "a (20261014-101112).tar.gz",
            "a (20261014-101112).tar.gz",
        ),
        (
            "arabic digits",
            "a (٢٠٢٦١٠١٤-101112).md",
            "a (٢٠٢٦١٠١٤-101112).md",
        ),
        (
            "two stamps",
            "a (20261014-101112) (20261014-101113).md",
            "a (20261014-101112).md",
        ),
    ];
    for (name, segment, expected) in rows {
        assert_eq!(util::strip_trash_stamp(segment), expected, "{name}");
    }
}

#[test]
fn is_text_path() {
    let rows = [
        ("md", "a.md", true),
        ("MD upper", "a.MD", true),
        ("markdown", "a.markdown", true),
        ("json", ".brulion/config.json", true),
        ("canvas", "Tablica.canvas", true),
        ("png", "assets/zdjęcie.png", false),
        ("pdf", "a.pdf", false),
        ("no extension", "Zakupy", false),
    ];
    for (name, path, text) in rows {
        assert_eq!(util::is_text_path(path), text, "{name}");
    }
}

#[test]
fn is_tracked() {
    let rows = [
        ("note", "Strona.md", true),
        ("config", ".brulion/config.json", true),
        ("other brulion file", ".brulion/cache.json", false),
        ("brulion folder", ".brulion", false),
        ("trash", ".trash/old.md", false),
        ("obsidian", ".obsidian/app.json", false),
        ("syncthing temp", "~syncthing~Strona.md.tmp", false),
        (
            "conflict copy",
            "Strona.sync-conflict-20261014-101010-ABCDEFG.md",
            true,
        ),
        ("root", "", false),
        // (The dictionary and the comments, tracked though hidden.)
        ("dictionary", ".brulion/dictionary.txt", true),
        ("comments folder", ".brulion/comments", true),
        (
            "a comment",
            ".brulion/comments/20261129-101200-ania-k3f9.md",
            true,
        ),
        ("not a comment", ".brulion/comments/a/b.md", false),
        ("only the extension", ".brulion/comments/.md", false),
        // Persisted AI chat threads are tracked so sync transfers them across devices.
        ("chats folder", ".brulion/chats", true),
        (
            "chat thread json",
            ".brulion/chats/thread_1_abcd.json",
            true,
        ),
        (
            "chat temp dotfile",
            ".brulion/chats/.thread_1.json.tmp",
            false,
        ),
        ("chat non-json", ".brulion/chats/notes.txt", false),
        ("chat nested", ".brulion/chats/sub/thread.json", false),
        ("chat only ext", ".brulion/chats/.json", false),
    ];
    for (name, path, tracked) in rows {
        assert_eq!(util::is_tracked(path), tracked, "{name}");
    }
}

#[test]
fn decode_utf8() {
    assert_eq!(
        util::decode_utf8(b"\xEF\xBB\xBFza\xC5\xBC\xC3\xB3\xC5\x82\xC4\x87\r\n"),
        "zażółć\r\n"
    );
    assert_eq!(util::decode_utf8(b"a\r\nb\rc\n"), "a\r\nb\rc\n");
    assert_eq!(util::decode_utf8(b""), "");
    // (QString::fromUtf8() drops a second byte order mark too; a broken byte is one U+FFFD.)
    assert_eq!(util::decode_utf8(b"\xEF\xBB\xBF\xEF\xBB\xBFx"), "x");
    assert_eq!(util::decode_utf8(b"a\xC5b"), "a\u{fffd}b");
}

#[test]
fn leftover_temp_names() {
    let rows = [
        (".brulion-tmp-0123456789abcdef", true),
        (".brulion-tmp-0123456789ABCDEF", false),
        (".brulion-tmp-0123456789abcde", false),
        (".brulion-tmp-01234567-89ab-cdef-0123-456789abcdef", true),
        (".brulion-tmp-01234567-89ab-cdef-0123-456789abcde", false),
        (".brulion-tmp-CaseProbe-a1B2c3", true),
        (".brulion-tmp-CaseProbe-a1B2c", false),
        (".brulion-tmp-CaseProbe-a1B2cż", false),
        (".brulion-tmp-1x3z", false),
        ("brulion-tmp-0123456789abcdef", false),
        (".brulion-tmp-0123456789abcdef\n", false),
    ];
    for (name, leftover) in rows {
        assert_eq!(util::is_leftover_temp_name(name), leftover, "{name:?}");
    }
}

#[test]
fn fine_stamp_age_wraps() {
    assert_eq!(util::fine_stamp_age(10, 3), 7);
    assert_eq!(util::fine_stamp_age(i64::MIN, i64::MAX), 1);
}

/// What `kind` sets up: "file", "link" (to such a file), "folder" or "missing".
fn read_rows() -> Vec<(&'static str, &'static str, Vec<u8>, u64, &'static str)> {
    let note = b"# Zakupy\r\n- mleko, jaja\nza\xc5\xbc\xc3\xb3\xc5\x82\xc4\x87 g\xc4\x99\xc5\x9bl\xc4\x85 ja\xc5\xba\xc5\x84\n".to_vec();
    let big = "ąę".repeat(1024).into_bytes();
    let n = big.len() as u64;
    vec![
        ("a note", "file", note.clone(), 1024, "ok"),
        ("exactly the limit", "file", big.clone(), n, "ok"),
        ("one byte over", "file", big, n - 1, "big"),
        ("empty", "file", Vec::new(), 0, "ok"),
        ("missing", "missing", Vec::new(), 1024, "failed"),
        ("a folder", "folder", Vec::new(), 1024, "failed"),
        ("a link to a file", "link", note, 1024, "link"),
    ]
}

fn status(read: &ContentRead) -> &'static str {
    match read {
        ContentRead::Ok(_) => "ok",
        ContentRead::TooBig => "big",
        ContentRead::Link => "link",
        ContentRead::Failed(e) => {
            assert!(!e.is_empty());
            "failed"
        }
    }
}

#[test]
fn read_content_in_memory() {
    for (name, kind, content, limit, want) in read_rows() {
        let fs = MemFs::new();
        fs.mkdir_p("/tmp/t");
        let path = "/tmp/t/Notatka.md";
        match kind {
            "file" => assert!(fs.write_file(path, &content, None)),
            "link" => {
                assert!(fs.write_file("/tmp/t/cel.md", &content, None));
                assert!(fs.symlink("/tmp/t/cel.md", path));
            }
            "folder" => assert!(fs.mkdir_p(path)),
            _ => {}
        }
        let read = util::read_content(&fs, path, limit);
        assert_eq!(status(&read), want, "{name}");
        if let ContentRead::Ok(bytes) = read {
            assert_eq!(bytes, content, "{name}");
        }
    }
}

fn temp_dir(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!(
        "brulion-vault-{name}-{}-{}",
        std::process::id(),
        rand_suffix()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir.to_str().expect("utf-8").replace('\\', "/")
}

fn rand_suffix() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
}

#[test]
fn read_content_on_disk() {
    let fs = StdFs::new();
    for (name, kind, content, limit, want) in read_rows() {
        let dir = temp_dir("read");
        let path = format!("{dir}/Notatka.md");
        match kind {
            "file" => std::fs::write(&path, &content).expect("write"),
            "link" => {
                std::fs::write(format!("{dir}/cel.md"), &content).expect("write");
                #[cfg(unix)]
                std::os::unix::fs::symlink(format!("{dir}/cel.md"), &path).expect("link");
                #[cfg(not(unix))]
                {
                    std::fs::remove_dir_all(&dir).ok();
                    continue;
                }
            }
            "folder" => {
                // Entries enough that the folder's own size passes the limit where a file system
                // counts it (ext4: 4096 for any folder; btrfs: by its names), as CI's ext4 had it.
                std::fs::create_dir_all(&path).expect("folder");
                for i in 0..64 {
                    std::fs::write(format!("{path}/wpis-{i:02}-zażółć-gęślą-jaźń.md"), b"")
                        .expect("entry");
                }
            }
            _ => {}
        }
        let read = util::read_content(&fs, &path, limit);
        assert_eq!(status(&read), want, "{name}");
        if let ContentRead::Ok(bytes) = read {
            assert_eq!(bytes, content, "{name}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }
    // Files that report no size are read to their end, which some never reach.
    if fs.metadata("/proc/self/status").is_some() {
        match util::read_content(&fs, "/proc/self/status", 1 << 20) {
            ContentRead::Ok(bytes) => assert!(bytes.starts_with(b"Name:") && bytes.len() < 1 << 20),
            other => panic!("/proc/self/status: {other:?}"),
        }
        assert_eq!(
            util::read_content(&fs, "/proc/self/status", 16),
            ContentRead::TooBig
        );
    }
    if fs.metadata("/dev/zero").is_some() {
        assert_eq!(
            util::read_content(&fs, "/dev/zero", 100_000),
            ContentRead::TooBig
        );
    }
}
