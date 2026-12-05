//! tst_sync_streamed: large files synced in pieces (`SyncEngine::stream_above()`): downloads into
//! a staging file next to their place, uploads read as they are sent, never a whole file in
//! memory — and what a broken download or a failing disk leaves behind: nothing.
//!
//! The C++'s full disk (a file size limit, EFBIG) is the `MemFs` failing its syncs here: the
//! staging file cannot be made durable, the same "write-failed" path.

mod common;

use std::rc::Rc;

use brulion_text::fnv1a64_hex;
use common::engine::*;

const MIB: usize = 1024 * 1024;

/// `size` bytes of a pattern that differs with `seed` (no two files alike by accident).
fn pattern(size: usize, seed: i64) -> Vec<u8> {
    (0..size as i64)
        .map(|i| ((i * 7919 + 13 + seed * 31) & 0xff) as u8)
        .collect()
}

fn server() -> Rc<MemServer> {
    MemServer::new(&EventLoop::new(), &TestClock::default())
}

/// The vault's own temporary files (a staging file left behind would be one).
fn leftovers(device: &Device) -> Vec<String> {
    device
        .fs
        .files_below(ROOT)
        .into_iter()
        .filter(|rel| {
            rel.rsplit('/')
                .next()
                .is_some_and(|n| n.starts_with(".brulion-tmp-"))
        })
        .collect()
}

fn file_bytes(device: &Device, rel: &str) -> Option<Vec<u8>> {
    device.fs.file(&format!("{ROOT}/{rel}"))
}

#[test]
fn large_download_goes_through_a_staging_file() {
    let server = server();
    server.mkdir(FOLDER);
    let film = pattern(20 * MIB, 0);
    server.put_file("Notatki/Wakacje/łódź.mp4", &film);
    server.put_text("Notatki/Notatka.md", "Zażółć gęślą jaźń\n");
    let a = Device::new(&server, "laptop", &[]);
    let r = a.sync();
    assert_eq!(counts(&r), c(0, 2, 0, 0, 0, 0, 0));
    assert_eq!(file_bytes(&a, "Wakacje/łódź.mp4"), Some(film.clone()));
    assert_eq!(a.read("Notatka.md"), "Zażółć gęślą jaźń\n");
    assert!(leftovers(&a).is_empty());
    // Nothing of the film crossed the transport whole: it came in pieces.
    assert!(server.largest_payload.get() < MIB);
    assert_eq!(
        a.engine.state_of("Wakacje/łódź.mp4").unwrap().local_hash,
        fnv1a64_hex(&film)
    );
    // Synced: nothing to do the next time (the hash read in pieces matches).
    assert_eq!(counts(&a.sync()), Counts::default());
}

#[test]
fn large_upload_is_read_as_it_is_sent() {
    let server = server();
    let scan = pattern(12 * MIB, 1);
    let a = Device::new(
        &server,
        "laptop",
        &[("Skany/umowa.pdf", &scan), ("a.md", b"x\n")],
    );
    assert_eq!(counts(&a.sync()), c(2, 0, 0, 0, 0, 0, 0));
    assert_eq!(server.bytes("Notatki/Skany/umowa.pdf"), Some(scan));
    assert!(server.largest_payload.get() < MIB);
    // Changed locally (another program): uploaded again, from the file.
    let signed = pattern(12 * MIB, 2);
    a.write_behind_at("Skany/umowa.pdf", &signed, 1_800_000_000_000);
    a.rescan();
    assert_eq!(counts(&a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(server.bytes("Notatki/Skany/umowa.pdf"), Some(signed));
    // Changed on the server: downloaded over it.
    let stamped = pattern(12 * MIB, 3);
    server.put_file("Notatki/Skany/umowa.pdf", &stamped);
    assert_eq!(counts(&a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(file_bytes(&a, "Skany/umowa.pdf"), Some(stamped));
    assert!(leftovers(&a).is_empty());
}

#[test]
fn small_files_and_notes_stay_in_memory() {
    // Below the limit (and every note): whole, as before — one piece each way.
    let server = server();
    let icon = pattern(64 * 1024, 0);
    let a = Device::new(&server, "laptop", &[("ikona.png", &icon)]);
    assert_eq!(counts(&a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(server.largest_payload.get(), icon.len());
}

fn dropped_connection_leaves_no_partial_file(existing: bool) {
    let server = server();
    server.mkdir(FOLDER);
    let old = pattern(6 * MIB, 4);
    let files: Vec<(&str, &[u8])> = if existing {
        vec![("nagranie.m4a", &old)]
    } else {
        vec![]
    };
    let a = Device::new(&server, "laptop", &files);
    if existing {
        assert_eq!(counts(&a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    }
    let recording = pattern(16 * MIB, 5);
    server.put_file("Notatki/nagranie.m4a", &recording);
    server.drop_streamed_gets(Some((".m4a", 5 * MIB)));
    let broken = a.sync();
    assert_eq!(broken.downloaded, 0);
    assert!(!broken.errors.is_empty() || broken.remote_error.is_error());
    // Never a part of the download under the real name; the old version stays as it was.
    if existing {
        assert_eq!(file_bytes(&a, "nagranie.m4a"), Some(old));
    } else {
        assert_eq!(file_bytes(&a, "nagranie.m4a"), None);
    }
    assert!(leftovers(&a).is_empty());
    // The connection is back: the next sync brings the whole file.
    server.drop_streamed_gets(None);
    assert_eq!(counts(&a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(file_bytes(&a, "nagranie.m4a"), Some(recording));
    assert!(leftovers(&a).is_empty());
}

#[test]
fn dropped_connection_leaves_no_partial_file_new_file() {
    dropped_connection_leaves_no_partial_file(false);
}

#[test]
fn dropped_connection_leaves_no_partial_file_file_replaced() {
    dropped_connection_leaves_no_partial_file(true);
}

#[test]
fn failing_disk_leaves_no_partial_file() {
    let server = server();
    server.mkdir(FOLDER);
    let film = pattern(20 * MIB, 6);
    server.put_file("Notatki/film.mkv", &film);
    let a = Device::new(&server, "laptop", &[]);
    a.fs.set_fail_syncs(true);
    let r = a.sync();
    a.fs.set_fail_syncs(false);
    assert_eq!(r.downloaded, 0);
    assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
    assert_eq!(r.errors[0].code, "write-failed");
    assert!(!r.remote_error.is_error()); // (a local failure: the network is fine)
    assert_eq!(file_bytes(&a, "film.mkv"), None);
    assert!(leftovers(&a).is_empty());
    assert_eq!(counts(&a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(file_bytes(&a, "film.mkv"), Some(film));
}

#[test]
fn unreadable_local_file_is_never_uploaded_empty() {
    let server = server();
    let v1 = pattern(6 * MIB, 7);
    let a = Device::new(&server, "laptop", &[("wideo.mov", &v1)]);
    assert_eq!(counts(&a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    a.write_behind_at("wideo.mov", &pattern(6 * MIB, 8), 1_800_000_000_000);
    a.rescan();
    let path = format!("{ROOT}/wideo.mov");
    a.fs.set_permissions(&path, false, true, false);
    let r = a.sync();
    a.fs.set_permissions(&path, true, true, false);
    assert_eq!(r.uploaded, 0);
    assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
    assert_eq!(r.errors[0].code, "read-failed");
    assert_eq!(server.bytes("Notatki/wideo.mov"), Some(v1));
}

#[test]
fn large_conflict_keeps_both_versions() {
    let server = server();
    let base = pattern(6 * MIB, 9);
    let a = Device::new(&server, "laptop", &[("Projekt/plan.pdf", &base)]);
    assert_eq!(counts(&a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    let local = pattern(6 * MIB, 10);
    let remote = pattern(7 * MIB, 11);
    a.write_behind_at("Projekt/plan.pdf", &local, 1_800_000_000_000);
    a.rescan();
    server.put_file("Notatki/Projekt/plan.pdf", &remote);
    let r = a.sync();
    assert_eq!(r.conflicts, vec!["Projekt/plan.pdf".to_owned()]);
    assert_eq!(r.conflict_copies.len(), 1);
    let copy = r.conflict_copies[0].clone();
    assert!(copy.starts_with("Projekt/"));
    // Local wins at the path, the server's version is kept as a copy — on both sides.
    assert_eq!(file_bytes(&a, "Projekt/plan.pdf"), Some(local.clone()));
    assert_eq!(file_bytes(&a, &copy), Some(remote.clone()));
    assert_eq!(server.bytes("Notatki/Projekt/plan.pdf"), Some(local));
    assert_eq!(server.bytes(&format!("Notatki/{copy}")), Some(remote));
    assert!(server.largest_payload.get() < MIB);
    assert!(leftovers(&a).is_empty());
    assert_eq!(counts(&a.sync()), Counts::default());
}

#[test]
fn same_content_downloaded_is_only_remembered() {
    // A new ETag, the same bytes: the staged download is compared by its hash and dropped.
    let server = server();
    let photo = pattern(5 * MIB, 12);
    let a = Device::new(&server, "laptop", &[("zdjęcie.jpg", &photo)]);
    assert_eq!(counts(&a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    server.touch_etag("Notatki/zdjęcie.jpg");
    a.changes.borrow_mut().clear();
    assert_eq!(counts(&a.sync()), Counts::default());
    assert!(a.changes.borrow().is_empty()); // the file was not written
    assert!(leftovers(&a).is_empty());
}
