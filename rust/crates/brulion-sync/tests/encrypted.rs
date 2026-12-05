//! tst_sync_encrypted, its rows of the layer itself (the devices syncing through the fake
//! server need the engine: part 2): requests outside the folder refused, the folder itself as it
//! is, a listing rewritten, the answer limits, a MOVE whose destination cannot be encrypted, and
//! streamed downloads changed, cut or failed.

use brulion_sync::encryptingtransport::*;
use brulion_sync::encryption::{self, Keys};
use brulion_sync::{DavResource, parse_multistatus, write_multistatus};

const BASE: &str = "https://chmura.example.pl/remote.php/dav/files/jan/Notatki";

fn keys() -> Keys {
    Keys::from_notebook_key(&[b'k'; encryption::NOTEBOOK_KEY_SIZE])
}

fn folder() -> EncryptedFolder {
    EncryptedFolder::new(BASE, keys())
}

fn pattern(size: usize, seed: usize) -> Vec<u8> {
    (0..size)
        .map(|i| ((i * 7919 + 13 + seed * 31) & 0xff) as u8)
        .collect()
}

#[test]
fn requests_outside_the_folder_are_refused() {
    let folder = folder();
    let refusal = folder
        .server_url("https://chmura.example.pl/remote.php/dav/files/jan/Inny/a.md")
        .unwrap_err();
    assert_eq!(refusal.status, 403);
    assert_eq!(
        folder.server_url(&format!("{BASE}/")).unwrap(),
        format!("{BASE}/")
    );
    let sent = folder.server_url(&format!("{BASE}/Dziennik/")).unwrap();
    assert!(!sent.contains("Dziennik"));
    assert!(sent.ends_with('/'));
    assert_eq!(
        sent,
        format!(
            "{BASE}/{}/",
            encryption::encrypt_name(&keys(), "Dziennik").unwrap()
        )
    );
    // A Polish name, percent-encoded in the request: decoded, encrypted, joined.
    let sent = folder
        .server_url(&format!("{BASE}/Zeszyt/Za%C5%BC%C3%B3%C5%82%C4%87.md"))
        .unwrap();
    assert_eq!(
        sent,
        format!(
            "{BASE}/{}",
            encryption::encrypt_path(&keys(), "Zeszyt/Zażółć.md").unwrap()
        )
    );
}

#[test]
fn a_listing_is_rewritten() {
    let keys = keys();
    let base = "/remote.php/dav/files/jan/Notatki";
    let resource = |href: String, dir: bool, size: i64| DavResource {
        href,
        is_collection: dir,
        size,
        etag: "e1".into(),
        ..DavResource::default()
    };
    let body = write_multistatus(&[
        resource(format!("{base}/"), true, 0),
        resource(
            format!(
                "{base}/{}/",
                encryption::encrypt_name(&keys, "Łódź").unwrap()
            ),
            true,
            0,
        ),
        resource(
            format!(
                "{base}/{}",
                encryption::encrypt_name(&keys, "a.md").unwrap()
            ),
            false,
            encryption::encrypted_size(5),
        ),
        resource(
            format!(
                "{base}/{}",
                encryption::encrypt_name(&keys, "zły rozmiar.md").unwrap()
            ),
            false,
            47,
        ),
        resource(format!("{base}/README.txt"), false, 10),
        resource("/remote.php/dav/files/jan/Inny/x".into(), false, 49),
    ]);
    let listed = parse_multistatus(&folder().decrypted_listing(&body).unwrap());
    assert!(listed.ok());
    let hrefs: Vec<String> = listed
        .resources
        .iter()
        .map(|r| format!("{} {}", r.href, r.size))
        .collect();
    assert_eq!(
        hrefs,
        vec![
            format!("{base}/ 0"),
            format!("{base}/%C5%81%C3%B3d%C5%BA/ 0"),
            format!("{base}/a.md 5"),
        ]
    );
    // Answers that are not listings go back as they came.
    assert!(folder().decrypted_listing(b"<html>login</html>").is_none());
}

#[test]
fn request_limits_and_refusals() {
    assert_eq!(
        encrypted_max_body_bytes("GET", 1000),
        encryption::encrypted_size(1000)
    );
    assert_eq!(encrypted_max_body_bytes("PROPFIND", 1000), 3000);
    assert_eq!(encrypted_max_body_bytes("GET", 0), 0);
    let refusal = folder()
        .destination(format!("{BASE}/{}", "x".repeat(150)).as_bytes())
        .unwrap_err();
    assert_eq!(refusal.status, 400);
    assert!(refusal.reason.contains("too long"));
    let delete = folder().server_url(&format!("{BASE}/a.md")).unwrap();
    assert!(!delete.contains("a.md"));
}

#[test]
fn streamed_downloads_changed_cut_or_failed() {
    let keys = keys();
    let plain = pattern(2 * encryption::CHUNK_SIZE + 500, 4);
    let sealed = encryption::seal(&keys, &plain, None);
    for what in 0..3 {
        let mut stored = sealed.clone();
        match what {
            0 => {}
            1 => stored.truncate(stored.len() - (500 + encryption::TAG_SIZE)),
            _ => stored[encryption::HEADER_SIZE + 70000] ^= 1,
        }
        let mut download = StreamedDownload::new(&keys);
        let mut received = Vec::new();
        let mut stopped = false;
        for piece in stored.chunks(1000) {
            match download.piece(piece) {
                Some(p) => {
                    for part in pieces(p.as_slice()) {
                        assert!(part.len() <= STREAM_PIECE_BYTES);
                        received.extend_from_slice(part);
                    }
                }
                None => {
                    stopped = true;
                    break;
                }
            }
        }
        let finished = download.finish(true);
        if what == 0 {
            assert!(!stopped);
            received.extend_from_slice(finished.unwrap().unwrap().as_slice());
            assert_eq!(received, plain);
        } else {
            assert_eq!(finished.unwrap_err().status, 422, "{what}");
        }
    }
    // A failed answer goes back as it came, nothing handed on.
    let mut download = StreamedDownload::new(&keys);
    assert!(download.finish(false).unwrap().is_none());
    // A whole body that does not decrypt is a 422.
    assert_eq!(
        folder().decrypted_body(b"nie szyfr").unwrap_err().status,
        422
    );
    assert_eq!(
        folder().decrypted_body(&sealed).unwrap().as_slice(),
        plain.as_slice()
    );
}
