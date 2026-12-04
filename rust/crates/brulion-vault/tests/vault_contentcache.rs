//! ContentCache (`tests/core/vault/tst_vault_contentcache.cpp`): the content the vault keeps for
//! History snapshots — as bytes, or as the very text a reader got (shared with it, no second
//! copy) when that text gives the bytes back. Also the vault around it: a note read as text is
//! kept as text, and History still gets the exact old bytes when another program replaces it.

mod common;

use std::sync::Arc;

use brulion_vault::util::decode_utf8;
use brulion_vault::{ChangeSource, ContentCache};
use common::*;
use proptest::prelude::*;

fn key_of(bytes: &[u8]) -> u64 {
    brulion_text::fnv1a64(bytes)
}

fn put(cache: &mut ContentCache, path: &str, bytes: &[u8]) -> Arc<str> {
    let text: Arc<str> = Arc::from(decode_utf8(bytes));
    cache.put_text(path, bytes, text.clone(), key_of(bytes), None);
    text
}

#[test]
fn text_form() {
    let rows: Vec<(&str, Vec<u8>, bool)> = vec![
        ("ascii", b"# Note\n- one\n".to_vec(), true),
        (
            "polish",
            "Zażółć gęślą jaźń\n- ąćęłńóśźż\n".as_bytes().to_vec(),
            true,
        ),
        ("crlf", "- zadanie\r\n- łódź\r\n".as_bytes().to_vec(), true),
        ("lone cr", b"a\rb\r".to_vec(), true),
        ("bom", b"\xEF\xBB\xBF# Tytu\xC5\x82\n".to_vec(), true),
        // QString::fromUtf8() drops a BOM too: two of them decode to a text without either.
        ("two boms", b"\xEF\xBB\xBF\xEF\xBB\xBFx".to_vec(), false),
        ("bom later", b"x\xEF\xBB\xBFy".to_vec(), true),
        ("bom only", b"\xEF\xBB\xBF".to_vec(), true),
        ("empty", Vec::new(), true),
        ("nul byte", b"a\0b".to_vec(), true),
        (
            "emoji",
            "✅ 📅 2026-11-25 🔁 every week\n".as_bytes().to_vec(),
            true,
        ),
        ("noncharacter", "\u{fffe}\u{ffff}".as_bytes().to_vec(), true),
        // Not UTF-8: kept as the bytes (decoding would lose them).
        ("latin-2", b"Za\xBF\xF3\xB3\xE6\n".to_vec(), false),
        ("truncated sequence", b"abc\xC5".to_vec(), false),
        ("overlong", b"\xC0\xAF".to_vec(), false),
        ("surrogate", b"\xED\xA0\x80".to_vec(), false),
        ("bom then invalid", b"\xEF\xBB\xBF\xFF".to_vec(), false),
    ];
    for (row, bytes, as_text) in rows {
        let mut cache = ContentCache::default();
        put(&mut cache, "n.md", &bytes);
        assert!(cache.contains("n.md"), "{row}");
        assert_eq!(cache.holds_text("n.md"), as_text, "{row}");
        assert_eq!(
            cache.get("n.md").as_deref(),
            Some(bytes.as_slice()),
            "{row}"
        );
    }
}

#[test]
fn holds_compares_the_bytes() {
    let polish = "- Zażółć gęślą jaźń\r\n".as_bytes().to_vec();
    let mut longer = polish.clone();
    longer.push(b'x');
    let rows: Vec<(&str, Vec<u8>, Vec<u8>, bool)> = vec![
        ("same", polish.clone(), polish.clone(), true),
        (
            "one letter",
            polish.clone(),
            "- Zażółć gęślą jaźn\r\n".as_bytes().to_vec(),
            false,
        ),
        ("other size", polish.clone(), longer, false),
        (
            "bom added",
            b"abc".to_vec(),
            b"\xEF\xBB\xBF".to_vec(),
            false,
        ),
        (
            "same with bom",
            b"\xEF\xBB\xBFabc".to_vec(),
            b"\xEF\xBB\xBFabc".to_vec(),
            true,
        ),
        (
            "bom dropped",
            b"\xEF\xBB\xBFabc".to_vec(),
            b"abcdef".to_vec(),
            false,
        ),
        // Invalid UTF-8 of the same size that decodes to the same text is other bytes.
        (
            "same text, invalid bytes",
            b"\xEF\xBF\xBDbc".to_vec(),
            b"\xF0\x9F\x98bc".to_vec(),
            false,
        ),
        ("empty", Vec::new(), Vec::new(), true),
    ];
    for (row, stored, other, same) in rows {
        let mut cache = ContentCache::default();
        put(&mut cache, "n.md", &stored);
        assert_eq!(cache.holds("n.md", &other), same, "{row}");
        cache.put_bytes("b.md", &stored); // as bytes
        assert_eq!(cache.holds("b.md", &other), same, "{row}");
        assert!(!cache.holds("none.md", &other));
    }
}

#[test]
fn shares_the_text() {
    let mut cache = ContentCache::default();
    let text = put(&mut cache, "a.md", "- Kupić farbę\n".as_bytes());
    // The cache holds a reference to the reader's text, not a copy of its own.
    assert_eq!(Arc::strong_count(&text), 2);
    assert!(Arc::ptr_eq(&text, &cache.text("a.md").unwrap()));
}

#[test]
fn wrong_text_is_never_given_as_bytes() {
    // A text that is not what the bytes decode to (same length): the key check refuses it rather
    // than give other bytes than the file had.
    let mut cache = ContentCache::default();
    let bytes = b"abc";
    cache.put_text("a.md", bytes, Arc::from("abd"), key_of(bytes), None);
    assert!(cache.get("a.md").is_none());
    // A text longer than the bytes cannot be theirs: kept as the bytes.
    cache.put_text("b.md", bytes, Arc::from("abcd"), key_of(bytes), None);
    assert!(!cache.holds_text("b.md"));
    assert_eq!(cache.get("b.md").unwrap(), bytes);
    // Bytes with an empty text (or the other way round): the bytes.
    cache.put_text("c.md", bytes, Arc::from(""), key_of(bytes), None);
    assert!(!cache.holds_text("c.md"));
    assert_eq!(cache.get("c.md").unwrap(), bytes);
}

#[test]
fn bytes_form() {
    let mut cache = ContentCache::default();
    cache.put_bytes("x.bin", b"\x00\x01\xFF");
    assert!(!cache.holds_text("x.bin"));
    assert_eq!(cache.get("x.bin").unwrap(), b"\x00\x01\xFF");
    cache.put_bytes("x.bin", b"nowe"); // replaced
    assert_eq!(cache.get("x.bin").unwrap(), b"nowe");
    cache.remove("x.bin");
    assert!(!cache.contains("x.bin"));
    assert!(cache.get("x.bin").is_none());
}

#[test]
fn take_and_restore() {
    let mut cache = ContentCache::default();
    let bytes = b"\xEF\xBB\xBF\xC5\xBC\xC3\xB3\xC5\x82w\r\n"; // BOM "żółw" CRLF
    put(&mut cache, "stara.md", bytes);
    let item = cache.take("stara.md").expect("taken");
    assert!(!cache.contains("stara.md"));
    assert!(cache.take("stara.md").is_none());
    cache.restore("nowa.md", item);
    assert!(cache.holds_text("nowa.md")); // as it was
    assert_eq!(cache.get("nowa.md").unwrap(), bytes);
}

#[test]
fn eviction_counts_the_files_bytes() {
    // Entries kept as text count as many bytes as the file has. The limit is 64 MiB; items over a
    // quarter of it are never kept.
    let mut cache = ContentCache::default();
    let big = vec![b'a'; ContentCache::MAX_ITEM_BYTES as usize];
    let big_text: Arc<str> = Arc::from(std::str::from_utf8(&big).unwrap());
    let mut too_big = big.clone();
    too_big.push(b'b');
    let too_big_text: Arc<str> = Arc::from(std::str::from_utf8(&too_big).unwrap());
    cache.put_text("too-big.md", &too_big, too_big_text, key_of(&too_big), None);
    assert!(!cache.contains("too-big.md"));
    for i in 0..4 {
        cache.put_text(
            &format!("{i}.md"),
            &big,
            big_text.clone(),
            key_of(&big),
            None,
        );
    }
    assert!(cache.holds_text("3.md"));
    assert!(cache.contains("0.md")); // exactly at the limit: nothing evicted
    cache.put_text("4.md", b"x", Arc::from("x"), key_of(b"x"), None);
    // Over the limit: the oldest go until three quarters of it are left.
    assert!(!cache.contains("0.md"));
    assert!(!cache.contains("1.md"));
    assert!(cache.contains("2.md"));
    assert!(cache.contains("4.md"));
    cache.clear();
    assert!(!cache.contains("2.md"));
}

// The vault: notes read as text are kept as that text, and History gets the exact bytes.
#[test]
fn read_text_keeps_the_text() {
    let rows: [(&str, &[u8], bool); 3] = [
        ("bom crlf", b"\xEF\xBB\xBF# Za\xC5\xBC\xC3\xB3\xC5\x82\xC4\x87\r\n- g\xC4\x99\xC5\x9Bl\xC4\x85 ja\xC5\xBA\xC5\x84\r\n", false),
        ("lf", "- [ ] zadanie 📅 2026-11-25\n".as_bytes(), false),
        ("windows-1250", b"Za\xBF\xF3\xB3\xE6\n", true),
    ];
    for (row, old, detached) in rows {
        let mut f = Fixture::new();
        f.write("notatka.md", old);
        assert!(f.open());
        let text = f.v().read_text_shared("notatka.md").expect("read");
        assert_eq!(&*text, decode_utf8(old), "{row}");
        // Shared with the vault's cache when it gives the bytes back.
        let shared = f
            .v()
            .cached_text("notatka.md")
            .is_some_and(|t| Arc::ptr_eq(&t, &text));
        assert_eq!(!shared, detached, "{row}");
        // Another program replaces it (a sync): History keeps the old bytes as they were.
        f.write("notatka.md", "nowa treść\n");
        f.v().rescan();
        let h = f.v().history().unwrap().clone();
        let entries = h.list("notatka.md");
        assert_eq!(entries.len(), 1, "{row}");
        assert_eq!(h.read_bytes(&entries[0].id).unwrap(), old, "{row}");
    }
}

#[test]
fn rename_keeps_the_text() {
    let mut f = Fixture::new();
    let old = "- łódź\n".as_bytes();
    f.write("a.md", old);
    assert!(f.open());
    let text = f.v().read_text_shared("a.md").unwrap();
    assert!(f.v().rename("a.md", "b/ćma.md", ChangeSource::User));
    // Moved with the file, still shared.
    assert!(Arc::ptr_eq(&f.v().cached_text("b/ćma.md").unwrap(), &text));
    assert!(f.v().write_text("b/ćma.md", "nowa\n", ChangeSource::User));
    let h = f.v().history().unwrap().clone();
    let entries = h.list("b/ćma.md");
    assert_eq!(entries.len(), 1);
    assert_eq!(h.read_bytes(&entries[0].id).unwrap(), old);
}

proptest! {
    /// Whatever the bytes, the cache gives them back exactly, kept as text exactly when they are
    /// valid UTF-8 that decodes back to them.
    #[test]
    fn any_bytes_round_trip(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
        let mut cache = ContentCache::default();
        put(&mut cache, "p.md", &bytes);
        prop_assert_eq!(cache.get("p.md"), Some(bytes.clone()));
        prop_assert!(cache.holds("p.md", &bytes));
        let body = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
        let text_form = std::str::from_utf8(body).is_ok() && !body.starts_with(b"\xEF\xBB\xBF");
        prop_assert_eq!(cache.holds_text("p.md"), text_form);
    }

    /// Polish text, kept as text, compares equal to its own bytes and to nothing else.
    #[test]
    fn polish_text_holds_only_itself(a in "[a-ząćęłńóśźż \r\n]{0,24}", b in "[a-ząćęłńóśźż \r\n]{0,24}") {
        let mut cache = ContentCache::default();
        put(&mut cache, "p.md", a.as_bytes());
        prop_assert!(cache.holds_text("p.md"));
        prop_assert_eq!(cache.holds("p.md", b.as_bytes()), a == b);
    }
}
