//! Port of `tests/app/scan/tst_scansession.cpp` (6/6 test functions plus extra edge cases for
//! Polish filenames, `blackwhite` look, cache write failures, and PDF `/MediaBox` proportions).

use std::rc::Rc;

use brulion_app_scan::{
    FakeScanHost, MAX_PHOTO_SIDE, PAGE_QUALITY, ScanEvent, ScanHost, ScanSession, folder_of,
    is_all_gray, local_file_url, local_path, page_of, rgb_to_rgba, rgba_over_white, waiting_for,
};
use brulion_docscan::{Point, Rgb, Size, jpeg_info, luma, rgb};
use jiff::civil::date;
use regex::bytes::Regex;

fn distance(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn setup(name: &str) -> (Rc<FakeScanHost>, String) {
    let host = Rc::new(FakeScanHost::new());
    host.set_folder_root(&format!("/tmp/skany-{name}"));
    host.set_now(date(2026, 11, 28).at(10, 15, 0, 0));
    let sample = "/tmp/zdjęcie kartki.jpg".to_owned();
    let s = ScanSession::new(host.clone());
    assert!(s.write_sample(&sample));
    (host, sample)
}

fn pdf_mediaboxes(pdf: &[u8]) -> Vec<(f64, f64)> {
    let re = Regex::new(r"/MediaBox \[0 0 ([\d.]+) ([\d.]+)\]").unwrap();
    re.captures_iter(pdf)
        .map(|cap| {
            let w: f64 = std::str::from_utf8(&cap[1]).unwrap().parse().unwrap();
            let h: f64 = std::str::from_utf8(&cap[2]).unwrap().parse().unwrap();
            (w, h)
        })
        .collect()
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

// ---- pictures -----------------------------------------------------------------------------------

#[test]
fn photos_read_upright() {
    let (host, sample) = setup("photos_read_upright");

    // The sample is stored sideways with an EXIF Rotate90 tag: read upright, 1200 × 900.
    let upright = host.decode_photo(&sample, MAX_PHOTO_SIDE).expect("upright");
    assert_eq!(
        Size::new(upright.width, upright.height),
        Size::new(1200, 900)
    );

    let (raw_size, rotated) = host.inspect_raw_photo(&sample).expect("raw");
    assert!(rotated);
    assert_eq!(raw_size, Size::new(900, 1200));

    // The sheet's mark at its top-left corner is dark; the desk beside it is not.
    let s = ScanSession::new(host.clone());
    let tl = s.sample_corner(0);
    let mark = upright.at((tl.x * 1200.0) as i32 + 25, (tl.y * 900.0) as i32 + 25);
    assert!(luma(mark) < 60, "expected dark mark, luma = {}", luma(mark));

    // Shrunk to the side asked for.
    let small = host.decode_photo(&sample, 600).expect("shrunk");
    assert_eq!(Size::new(small.width, small.height), Size::new(600, 450));

    // No picture: error with reason.
    let text = "/tmp/nie obraz.jpg";
    host.seed_file(text, "tekst, nie zdjęcie".as_bytes());
    let err = host.decode_photo(text, 100).unwrap_err();
    assert!(!err.is_empty());
    assert!(host.decode_photo("/tmp/brak.jpg", MAX_PHOTO_SIDE).is_err());
}

#[test]
fn images_and_rasters() {
    // 3 × 2 transparent RGBA image with two opaque pixels.
    let mut rgba = vec![0u8; 3 * 2 * 4];
    // (0, 0) = (10, 20, 30, 255)
    rgba[0..4].copy_from_slice(&[10, 20, 30, 255]);
    // (2, 1) = index 5 -> (200, 100, 50, 255)
    rgba[20..24].copy_from_slice(&[200, 100, 50, 255]);

    let raster = rgba_over_white(3, 2, &rgba);
    assert_eq!(raster.width, 3);
    assert_eq!(raster.height, 2);
    assert_eq!(raster.at(0, 0), rgb(10, 20, 30));
    assert_eq!(raster.at(2, 1), rgb(200, 100, 50));
    assert_eq!(raster.at(1, 0), rgb(255, 255, 255)); // transparent dropped onto white

    let back = rgb_to_rgba(&raster);
    assert_eq!(back.len(), 3 * 2 * 4);
    assert_eq!(&back[20..24], &[200, 100, 50, 255]);

    assert!(rgba_over_white(0, 0, &[]).is_null());
    assert!(rgb_to_rgba(&Rgb::default()).is_empty());
}

#[test]
fn pages_as_jpeg() {
    let host = FakeScanHost::new();

    let colour = Rgb::filled(40, 30, rgb(200, 50, 50));
    assert!(!is_all_gray(&colour));
    let c = host
        .encode_jpeg(&colour, PAGE_QUALITY)
        .expect("colour jpeg");
    let info_c = jpeg_info(&c).expect("colour info");
    assert_eq!(info_c.components, 3);
    assert_eq!(info_c.width, 40);

    let gray = Rgb::filled(40, 30, rgb(120, 120, 120));
    assert!(is_all_gray(&gray));
    let g = host.encode_jpeg(&gray, PAGE_QUALITY).expect("gray jpeg");
    let info_g = jpeg_info(&g).expect("gray info");
    assert_eq!(info_g.components, 1);

    assert!(host.encode_jpeg(&Rgb::default(), PAGE_QUALITY).is_none());

    // A lower quality is smaller.
    let mut noisy = Rgb::filled(200, 200, 0);
    for y in 0..200 {
        for x in 0..200 {
            noisy.set(
                x,
                y,
                rgb((x * 37 + y * 11) % 256, (x * 5) % 256, (y * 13) % 256),
            );
        }
    }
    let low = host.encode_jpeg(&noisy, 30).expect("low q");
    let high = host.encode_jpeg(&noisy, 95).expect("high q");
    assert!(low.len() < high.len());
}

// ---- a scan -------------------------------------------------------------------------------------

#[test]
fn scan_of_two_pages() {
    let (host, sample) = setup("scan_of_two_pages");
    let mut s = ScanSession::new(host.clone());

    assert!(!s.open_photo(&sample)); // not started
    assert!(s.start("Notatki/Zakupy ąę.md"));
    assert_eq!(s.page(), "Notatki/Zakupy ąę.md");
    assert!(!s.id().is_empty());
    assert_eq!(page_of(&*host, s.id()), "Notatki/Zakupy ąę.md");
    assert!(s.photo().is_empty());
    assert!(!s.corners_valid());
    assert_eq!(s.look(), "document");
    assert!(!s.corner_near(0, 0.0, 0.0, 1.0)); // no photo

    // The photo: copied into the scan's folder, the sheet's corners found on it.
    let sample_url = local_file_url(&sample);
    assert!(s.open_photo(&sample_url));
    assert!(host.exists(&sample)); // picked file stays
    let photo_local = local_path(&s.photo());
    let scan_folder = folder_of(&host.folder_root(), s.id());
    assert!(
        photo_local.starts_with(&format!("{scan_folder}/")),
        "photo {photo_local} not in {scan_folder}"
    );
    assert_eq!(s.photo_size(), Size::new(1200, 900));
    assert!(s.found());
    assert!(s.corners_valid());
    for i in 0..4 {
        let d = distance(s.corner(i), s.sample_corner(i));
        assert!(d < 0.015, "corner {i} distance {d}");
    }
    assert_eq!(s.corner(4), Point::default());
    assert_eq!(s.corner(-1), Point::default());

    // Self-test corner proximity helpers.
    assert!(s.corners_near_sample(0.015));
    assert!(!s.corners_near_sample(0.0001));
    assert!(s.corner_near(1, s.corner(1).x, s.corner(1).y, 0.0));
    assert!(s.corner_near(1, s.corner(1).x + 0.009, s.corner(1).y - 0.009, 0.01));
    assert!(!s.corner_near(1, s.corner(1).x + 0.02, s.corner(1).y, 0.01));
    assert!(!s.corner_near(1, s.corner(1).x, s.corner(1).y - 0.02, 0.01));
    assert!(!s.corner_near(4, 0.0, 0.0, 1.0));
    assert!(!s.corner_near(-1, 0.0, 0.0, 1.0));

    // A corner moved, kept inside the photo; crossed corners make no page.
    let before = s.corners_revision();
    s.set_corner(2, 0.9, 0.95);
    assert!((s.corner(2).x - 0.9).abs() < 1e-9);
    assert!((s.corner(2).y - 0.95).abs() < 1e-9);
    assert!(s.corners_revision() > before);
    s.set_corner(1, 1.7, -0.4);
    assert_eq!(s.corner(1), Point::new(1.0, 0.0));
    s.set_corner(7, 0.5, 0.5); // no such corner: nothing

    let bottom_right = s.corner(2);
    s.set_corner(0, bottom_right.x + 0.05, bottom_right.y);
    assert!(!s.corners_valid());
    assert!(!s.accept_page());
    assert!(!s.error().is_empty());

    // Whole photo; found again.
    s.whole_photo();
    assert_eq!(s.corner(0), Point::new(0.0, 0.0));
    assert_eq!(s.corner(2), Point::new(1.0, 1.0));
    s.reset_corners();
    assert!(distance(s.corner(3), s.sample_corner(3)) < 0.015);
    let corners_events = s
        .take_events()
        .into_iter()
        .filter(|&e| e == ScanEvent::CornersChanged)
        .count();
    assert!(corners_events >= 6);

    // Done: the first page, the sheet's proportions; the photo gone.
    assert!(s.accept_page());
    assert!(s.error().is_empty());
    assert!(s.photo().is_empty());
    assert_eq!(s.page_count(), 1);
    assert!(!s.accept_page()); // no photo now
    let first = local_path(&s.page_url(0));
    assert!(first.ends_with("/page-001.jpg"));
    let one = jpeg_info(&host.read_bytes(&first).unwrap()).expect("first jpeg");
    let aspect = f64::from(one.height) / f64::from(one.width);
    assert!(
        (aspect - 662.0 / 531.0).abs() < 0.03,
        "unexpected aspect {}x{} ({aspect})",
        one.width,
        one.height
    );
    assert_eq!(one.components, 1); // document look is gray
    let remaining_photos: Vec<_> = host
        .list_files(&scan_folder)
        .into_iter()
        .filter(|f| f.starts_with("photo."))
        .collect();
    assert!(remaining_photos.is_empty());

    // A second page in colour, the whole photo.
    s.set_look("original");
    s.set_look("sepia"); // unknown look: ignored
    assert_eq!(s.look(), "original");
    assert!(s.open_photo(&sample));
    s.whole_photo();
    assert!(s.accept_page());
    assert_eq!(s.page_count(), 2);
    let second = local_path(&s.page_url(1));
    let two = jpeg_info(&host.read_bytes(&second).unwrap()).expect("second jpeg");
    assert_eq!(two.components, 3);
    assert_eq!(Size::new(two.width, two.height), Size::new(1200, 900));
    assert!(s.page_url(2).is_empty());

    // Save: one PDF of two pages, named after the scan's time.
    let pdf_path = s.write_pdf("Skan");
    assert!(
        pdf_path.ends_with("/Skan 2026-11-28 10.15.pdf"),
        "got {pdf_path}"
    );
    let pdf_bytes = host.read_bytes(&pdf_path).expect("pdf bytes");
    assert!(contains_bytes(&pdf_bytes, b"/Count 2"));
    let boxes = pdf_mediaboxes(&pdf_bytes);
    assert_eq!(boxes.len(), 2);
    assert!((boxes[0].1 / boxes[0].0 - f64::from(one.height) / f64::from(one.width)).abs() < 0.01);
    assert!((boxes[1].0 / boxes[1].1 - 1200.0 / 900.0).abs() < 0.01);

    // A page removed; the next one numbered after the last.
    s.remove_page(0);
    s.remove_page(5);
    assert_eq!(s.page_count(), 1);
    assert!(local_path(&s.page_url(0)).ends_with("/page-002.jpg"));
    assert!(s.open_photo(&sample));
    assert!(s.accept_page());
    assert!(local_path(&s.page_url(1)).ends_with("/page-003.jpg"));

    // Discarded: the folder goes.
    let folder = folder_of(&host.folder_root(), s.id());
    s.discard();
    assert!(!host.exists(&folder));
    assert!(s.id().is_empty());
    assert_eq!(s.page_count(), 0);
}

#[test]
fn a_scan_outlives_its_session() {
    let (host, sample) = setup("a_scan_outlives_its_session");
    let id;
    {
        let mut s = ScanSession::new(host.clone());
        assert!(s.start("Dom.md"));
        id = s.id().to_owned();
        assert!(s.open_photo(&sample));
        assert!(s.accept_page());
        assert!(waiting_for(&*host, "Dom.md").is_empty()); // no photo waits
        // The camera's next photo, moved into the folder while the app's process was gone.
        let waiting_dest = format!("{}/photo.jpg", folder_of(&host.folder_root(), &id));
        assert!(host.copy_file(&sample, &waiting_dest));
    }

    assert_eq!(waiting_for(&*host, "Dom.md"), vec![id.clone()]);
    assert!(waiting_for(&*host, "Inna.md").is_empty());

    let mut again = ScanSession::new(host.clone());
    assert!(!again.resume("nie ma takiego"));
    assert!(!again.resume("../x"));
    assert!(again.resume(&id));
    assert_eq!(again.page(), "Dom.md");
    assert_eq!(again.page_count(), 1);
    assert!(!again.photo().is_empty());
    assert!(again.found());
    assert!(again.accept_page());
    assert_eq!(again.page_count(), 2);
    assert!(waiting_for(&*host, "Dom.md").is_empty());

    // Retake: photo thrown away, no page added.
    assert!(again.open_photo(&sample));
    again.drop_photo();
    assert!(again.photo().is_empty());
    assert_eq!(again.page_count(), 2);

    // A second scan of the same note: two waiting, newest first.
    let mut other = ScanSession::new(host.clone());
    host.set_now(date(2026, 11, 28).at(11, 0, 0, 0));
    assert!(other.start("Dom.md"));
    assert!(other.open_photo(&sample));
    let waiting_dest = format!("{}/photo.jpg", folder_of(&host.folder_root(), &id));
    assert!(host.copy_file(&sample, &waiting_dest));
    assert_eq!(
        waiting_for(&*host, "Dom.md"),
        vec![other.id().to_owned(), id]
    );

    // start() again: a new scan, the previous one left where it is.
    let other_id = other.id().to_owned();
    assert!(other.start("Dom.md"));
    assert_ne!(other.id(), other_id);
    assert!(host.exists(&folder_of(&host.folder_root(), &other_id)));
}

#[test]
fn what_fails() {
    let (host, sample) = setup("what_fails");
    let mut s = ScanSession::new(host.clone());
    assert!(s.start("A.md"));
    s.take_events();

    let text = "/tmp/lista.jpg";
    host.seed_file(text, "nie zdjęcie".as_bytes());
    assert!(!s.open_photo(text));
    assert!(!s.error().is_empty());
    let scan_folder = folder_of(&host.folder_root(), s.id());
    let photos: Vec<_> = host
        .list_files(&scan_folder)
        .into_iter()
        .filter(|f| f.starts_with("photo."))
        .collect();
    assert!(photos.is_empty());

    assert!(!s.open_photo("/tmp/brak.jpg"));
    assert!(!s.open_photo(""));
    assert!(!s.accept_page());
    assert!(s.write_pdf("Skan").is_empty());
    assert!(!s.error().is_empty());
    let err_events = s
        .take_events()
        .into_iter()
        .filter(|&e| e == ScanEvent::ErrorChanged)
        .count();
    assert!(err_events >= 1);

    // A photo that works clears the error.
    assert!(s.open_photo(&sample));
    assert!(s.error().is_empty());

    // No page on a plain picture: the corners at its edges.
    let plain = Rgb::filled(300, 200, rgb(128, 128, 128));
    let flat = "/tmp/szare.png";
    host.seed_image(flat, &plain);
    assert!(s.open_photo(flat));
    assert!(!s.found());
    assert_eq!(s.corner(0), Point::new(0.0, 0.0));
    assert_eq!(s.corner(2), Point::new(1.0, 1.0));
    assert!(local_path(&s.photo()).ends_with("/photo.png"));

    // Invalid scan ids.
    let root = host.folder_root();
    assert!(folder_of(&root, "").is_empty());
    assert!(folder_of(&root, "a/b").is_empty());
    assert!(folder_of(&root, "a\\b").is_empty());
    assert!(folder_of(&root, "..").is_empty());
    assert!(page_of(&*host, "brak").is_empty());
    assert_eq!(s.sample_corner(4), Point::default());

    // Default cache folder when override is cleared.
    host.set_folder_root("");
    assert!(host.folder_root().ends_with("/scan"));
}

#[test]
fn blackwhite_look_and_write_failures() {
    let (host, sample) = setup("bw_and_failures");
    let mut s = ScanSession::new(host.clone());
    assert!(s.start("Łąka/Zażółć.md"));
    s.set_look("blackwhite");
    assert_eq!(s.look(), "blackwhite");
    assert!(s.open_photo(&sample));
    assert!(s.accept_page());
    let p = local_path(&s.page_url(0));
    let info = jpeg_info(&host.read_bytes(&p).unwrap()).expect("bw jpeg");
    assert_eq!(info.components, 1);

    // PDF write failure surfaces translated error.
    host.set_fail_writes(true);
    assert!(s.write_pdf("Skan").is_empty());
    assert_eq!(
        s.error(),
        "The PDF could not be written: the app's cache cannot be written."
    );

    // Start failure when cache cannot be written.
    assert!(!s.start("Nowa.md"));
    assert_eq!(
        s.error(),
        "The scan could not be started: the app's cache cannot be written."
    );
    host.set_fail_writes(false);
}
