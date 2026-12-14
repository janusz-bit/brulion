//! tst_index_cache's functions that need a VaultIndex: the search section's round trip, the
//! search half of `corruption`, and the snapshots — taken in steps, given up when the index or its
//! full-text index changes in between, carrying an incomplete full-text index but none built
//! elsewhere, and encoding, in steps or at once and on another thread, the index as it was.
//!
//! The full `cacheDigest` (record bodies + the corpus's search section) is not reproduced: two
//! corpus notes hold lone surrogates, whose content keys (in the search section) Rust cannot give;
//! the records' digest is `indexcache.rs`'s, the search section's bytes the parser oracle's
//! (`qt_oracle.rs`: 700 sessions encoded byte for byte).

mod common;

use std::sync::Arc;

use brulion_index::indexcache::{FileStat, Identity, Reader, Writer, WriterState, encode};
use brulion_index::search::{SearchDecoder, SearchIndex, decode_search};
use brulion_index::snapshot::{SnapshotTaker, TakerState, encode_index, take_snapshot};
use brulion_index::{VaultConfig, VaultIndex};

fn test_identity() -> Identity {
    Identity::current(
        &VaultConfig::default(),
        "vault-żółw",
        brulion_index::search::FORMAT_VERSION,
        "6.12.0",
        "0.36.8",
    )
}

fn fake_stat(path: &str) -> Option<FileStat> {
    Some(FileStat {
        size: 1000 + brulion_util::strings::utf16_len(path) as i64,
        mtime_ms: 1_700_000_000_000,
    })
}

/// An index of the corpus with its full-text index built.
fn corpus_index() -> VaultIndex {
    let mut index = VaultIndex::default();
    for n in common::corpus() {
        index.update(&n.path, &n.content);
    }
    index.update("assets/zdjęcie.png", "");
    index.flush_search();
    index
}

fn decoder_of(reader: &Reader) -> SearchDecoder {
    let body: Arc<[u8]> = Arc::from(reader.search_body().expect("a search section"));
    let len = body.len();
    SearchDecoder::new(body, 0..len)
}

#[test]
fn search_round_trip() {
    let index = corpus_index();
    let file = encode_index(&index, test_identity(), &fake_stat);
    let reader = Reader::open(file, &test_identity()).expect("opens");
    assert!(reader.has_search());
    let mut decoder = decoder_of(&reader);
    let mut steps = 0;
    while !decoder.step(&mut || true) {
        steps += 1; // one term per step
    }
    assert!(steps > 10);
    assert!(!decoder.failed());
    let mut adopted = VaultIndex::default();
    for n in common::corpus() {
        adopted.update(&n.path, &n.content);
    }
    adopted.update("assets/zdjęcie.png", "");
    adopted.set_search_built_elsewhere(true);
    adopted.adopt_search(decoder.take());
    assert_eq!(adopted.pending_search_documents(), 0);
    for q in [
        "zolw",
        "żółw",
        "spotkanie",
        "zadanie",
        "notatka 12",
        "lodz",
        "slowo",
    ] {
        assert_eq!(adopted.search(q, 50), index.search(q, 50), "{q}");
    }
}

#[test]
fn corrupted_search_sections_never_crash() {
    assert!(decode_search(b"\xff\xff\xff\xff\x0f").is_none());
    let index = corpus_index();
    let file = encode_index(&index, test_identity(), &fake_stat);
    let reader = Reader::open(file.clone(), &test_identity()).expect("opens");
    let body = reader.search_body().expect("a search section").to_vec();
    let mut seed = 2026u64;
    let mut next = |n: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n.max(1)
    };
    for _ in 0..500 {
        let mut bytes = body.clone();
        for _ in 0..1 + next(4) {
            let at = next(bytes.len());
            bytes[at] ^= 1 << next(8);
        }
        let len = bytes.len();
        let mut decoder = SearchDecoder::new(Arc::from(bytes), 0..len);
        while !decoder.step(&mut || false) {}
        let _ = decoder.take();
    }
    for n in (0..body.len()).step_by(97) {
        let mut decoder = SearchDecoder::new(Arc::from(&body[..n]), 0..n);
        while !decoder.step(&mut || true) {}
        assert!(decoder.failed() || n == body.len());
    }
}

#[test]
fn snapshot_aborts() {
    let mut index = corpus_index();
    {
        let mut taker = SnapshotTaker::new(test_identity(), Box::new(fake_stat));
        assert_eq!(taker.step(&index, &mut || true), TakerState::More);
        index.update("Nowa.md", "- zmiana w trakcie");
        assert_eq!(taker.step(&index, &mut || false), TakerState::Aborted);
        assert!(taker.take().is_none());
    }
    assert!(index.pending_search_documents() > 0);
    let mut taker = SnapshotTaker::new(test_identity(), Box::new(fake_stat));
    let mut steps = 0;
    while taker.step(&index, &mut || true) == TakerState::More {
        steps += 1;
    }
    assert!(steps + 1 >= index.paths().len()); // a note per step at least
    let snapshot = taker.take().expect("done");
    assert!(snapshot.has_search()); // with the edited note's document pending
    assert!(!snapshot.search_complete());
    assert_eq!(snapshot.note_count(), index.paths().len());
    let mut writer = Writer::new(snapshot.clone());
    let mut out = Vec::new();
    while writer.step(&mut || true, &mut out) == WriterState::More {}
    assert!(writer.has_search());
    let whole = out.clone();
    assert_eq!(writer.step(&mut || false, &mut out), WriterState::Done); // nothing appended
    assert_eq!(out, whole);
    assert_eq!(out, encode(snapshot)); // in steps or at once: the same bytes
    let reader = Reader::open(out, &test_identity()).expect("opens");
    assert!(reader.has_search());
    {
        let mut decoder = decoder_of(&reader);
        while !decoder.step(&mut || false) {}
        assert!(!decoder.failed());
        let mut adopted = VaultIndex::default();
        for p in index.paths().iter() {
            let content = index.content(p).expect("a note");
            adopted.update(p, &content);
        }
        adopted.set_search_built_elsewhere(true);
        adopted.adopt_search(decoder.take());
        assert_eq!(adopted.pending_search_documents(), 1);
        for q in ["zmiana trakcie", "zolw", "spotkanie", "notatka 12"] {
            assert_eq!(adopted.search(q, 50), index.search(q, 50), "{q}");
        }
    }
    // Built elsewhere (an index loader's thread): no search section.
    index.set_search_built_elsewhere(true);
    assert!(!take_snapshot(&index, test_identity(), &fake_stat).has_search());
    index.set_search_built_elsewhere(false);
    assert_eq!(reader.note_count(), index.paths().len());
    assert_eq!(writer.notes_written(), index.paths().len());
    // A note without a stat (not in the vault's listing) gets no record.
    let partial = encode_index(&index, test_identity(), &|p: &str| {
        (p != "Nowa.md").then_some(FileStat {
            size: 1,
            mtime_ms: 1,
        })
    });
    let r2 = Reader::open(partial, &test_identity()).expect("opens");
    assert_eq!(r2.find("Nowa.md").expect("listed").length, 0);
}

#[test]
fn snapshot_aborts_on_search_changes() {
    let mut index = corpus_index();
    index.update("Żółw.md", "- żółw w ogrodzie");
    {
        let mut taker = SnapshotTaker::new(test_identity(), Box::new(fake_stat));
        assert_eq!(taker.step(&index, &mut || true), TakerState::More);
        index.flush_search(); // the document of the edit, no version change
        assert_eq!(taker.step(&index, &mut || false), TakerState::Aborted);
    }
    let mut complete = SnapshotTaker::new(test_identity(), Box::new(fake_stat));
    assert_eq!(complete.step(&index, &mut || true), TakerState::More);
    index.set_search_built_elsewhere(false);
    index.adopt_search(SearchIndex::default()); // every document dropped
    assert_eq!(complete.step(&index, &mut || false), TakerState::Aborted);
    index.flush_search();
    let mut again = SnapshotTaker::new(test_identity(), Box::new(fake_stat));
    let mut state = TakerState::More;
    while state == TakerState::More {
        state = again.step(&index, &mut || true);
    }
    assert_eq!(state, TakerState::Done);
    assert!(again.take().expect("done").search_complete());
}

#[test]
fn snapshot_is_immutable() {
    let mut index = corpus_index();
    let before = encode_index(&index, test_identity(), &fake_stat);
    let snapshot = take_snapshot(&index, test_identity(), &fake_stat);
    assert!(snapshot.has_search());
    let worker = {
        let snapshot = snapshot.clone();
        std::thread::spawn(move || encode(snapshot))
    };
    let paths: Vec<String> = index.paths().iter().map(|p| p.to_string()).collect();
    for (i, p) in paths.iter().enumerate() {
        if i % 3 == 0 {
            index.remove(p);
        } else {
            index.update(p, &format!("- zmieniona treść {i} źdźbło\n"));
        }
    }
    index.flush_search();
    assert_eq!(worker.join().expect("encoded"), before);
    index.clear();
    assert_eq!(encode(snapshot), before);
}

/// A note taken from the cache by a loader (`VaultIndex::prepare_cached`) is the note
/// `prepare_parsed` gives — the same index, the same searches — while its entry keeps the text
/// the loader read (the decoded blocks point into it: held once) and the key the loader compared.
#[test]
fn a_cached_note_shares_the_text_read_and_its_key() {
    let index = corpus_index();
    let file = encode_index(&index, test_identity(), &fake_stat);
    let reader = Reader::open(file, &test_identity()).expect("opens");
    let config = VaultConfig::default();

    let mut shared = VaultIndex::default();
    let mut copied = VaultIndex::default();
    let mut notes = 0;
    for n in common::corpus() {
        let Some(record) = reader.find(&n.path) else {
            continue; // (lone surrogates: no record)
        };
        // What a loader has: the file's text, shared, and its content key.
        let text: Arc<str> = Arc::from(n.content.as_str());
        let key = brulion_index::indexcache::content_key(&text);
        assert_eq!(key, record.content_key, "{}", n.path);
        let decode = || {
            reader
                .decode_note(record, &n.path, &text, &config)
                .expect("decodes")
        };

        let cached = VaultIndex::prepare_cached(&n.path, &text, key, decode(), &config);
        let parsed = VaultIndex::prepare_parsed(&n.path, &text, decode(), &config);
        assert_eq!(cached.content_key(), parsed.content_key(), "{}", n.path);
        assert_eq!(cached.text(), parsed.text(), "{}", n.path);
        assert_eq!(
            format!("{:?}", cached.note()),
            format!("{:?}", parsed.note()),
            "{}",
            n.path
        );
        assert!(
            std::ptr::eq(cached.text().as_ptr(), text.as_ptr()),
            "{}: the entry keeps the text that was read, not a copy",
            n.path
        );
        shared.update_prepared(cached, None);
        copied.update_prepared(parsed, None);
        assert!(
            Arc::ptr_eq(&shared.content(&n.path).expect("indexed"), &text),
            "{}",
            n.path
        );
        notes += 1;
    }
    assert!(notes > 20, "{notes}");
    shared.flush_search();
    copied.flush_search();
    assert_eq!(shared.paths(), copied.paths());
    for q in ["zażółć", "gęślą jaźń", "tag", "TODO", "łódź"] {
        assert_eq!(shared.search(q, 50), copied.search(q, 50), "{q}");
    }
    for path in shared.paths().iter() {
        assert_eq!(
            format!("{:?}", shared.backlinks(path)),
            format!("{:?}", copied.backlinks(path)),
            "{path}"
        );
    }
}
