//! The pictures' download (`tst_clipper`: downloads, downloadLimits, downloadTimeout,
//! nothingToDownload, dataPictures) over a network in memory, lent as `PictureHttp`.

#![allow(clippy::type_complexity)]

use brulion_clipper::{
    BatchEvent, ClipPicture, PictureBatch, PictureLimits, PictureResult, decode_data_picture,
    picture_file_name,
};
use brulion_qt::base64;
use brulion_webpicture::{Finished, PictureHttp, PictureRequest, Url};
use proptest::prelude::*;

fn png_bytes() -> Vec<u8> {
    base64::decode_lenient(
        b"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR42mNgAAIAAAUAAen63NgAAAAASUVORK5CYII=",
    )
}

fn jpeg_bytes() -> Vec<u8> {
    b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00".to_vec()
}

fn data_png(bytes: &[u8]) -> String {
    format!("data:image/png;base64,{}", base64::encode(bytes))
}

/// A network in memory: requests recorded, aborted ones remembered.
#[derive(Debug, Default)]
struct Net {
    next: u64,
    requests: Vec<(u64, PictureRequest)>,
    aborted: Vec<u64>,
}

impl PictureHttp for Net {
    fn start(&mut self, request: &PictureRequest) -> u64 {
        self.next += 1;
        self.requests.push((self.next, request.clone()));
        self.next
    }

    fn abort(&mut self, id: u64) {
        self.aborted.push(id);
    }
}

/// What a server on the internet (127.0.0.1 here) answers for a path.
type Files = Vec<(&'static str, u16, Vec<u8>)>;

fn server_url(path: &str) -> String {
    format!("http://127.0.0.1:43210{path}")
}

fn pic(url: String, alt: &str) -> ClipPicture {
    ClipPicture {
        source: url,
        alt: alt.to_owned(),
    }
}

/// Runs a batch to its end: every request is answered from `files` (404 for the others).
fn run(
    pictures: &[ClipPicture],
    limits: &PictureLimits,
    files: &Files,
    internet: bool,
) -> (PictureBatch, Vec<BatchEvent>) {
    let mut net = Net::default();
    let mut batch = PictureBatch::new();
    if internet {
        batch.set_host_check(|_| false); // 127.0.0.1 as a host of the internet
    }
    let mut events = batch.start(&mut net, pictures, limits);
    let mut answered = 0;
    while answered < net.requests.len() {
        let (id, request) = net.requests[answered].clone();
        answered += 1;
        let path = request.url.path_decoded();
        let reply = match files.iter().find(|(p, _, _)| *p == path) {
            Some((_, status, data)) => Finished {
                status: i32::from(*status),
                data: data.clone(),
                content_type: if data.starts_with(b"<!doctype") {
                    "text/html".into()
                } else {
                    "image/png".into()
                },
                ..Finished::default()
            },
            None => Finished {
                status: 404,
                ..Finished::default()
            },
        };
        events.extend(batch.on_finished(&mut net, id, reply));
    }
    events.extend(batch.run_posted());
    (batch, events)
}

fn errors(batch: &PictureBatch) -> Vec<&str> {
    batch.results().iter().map(|r| r.error.as_str()).collect()
}

#[test]
fn downloads() {
    let files: Files = vec![
        ("/a.png", 200, png_bytes()),
        ("/b.jpg", 200, jpeg_bytes()),
        (
            "/page.html",
            200,
            b"<!doctype html><html>Zaloguj si\xc4\x99</html>".to_vec(),
        ),
    ];
    let pictures = vec![
        pic(server_url("/a.png"), "A"),
        pic(server_url("/b.jpg"), "B"),
        pic(server_url("/brak.png"), ""),
        pic(server_url("/page.html"), ""),
        pic(data_png(&png_bytes()), ""),
        pic("data:image/png;base64,!!!".into(), ""),
        pic(data_png(b"not a picture"), ""),
    ];
    let (batch, events) = run(&pictures, &PictureLimits::default(), &files, true);
    assert_eq!(
        events
            .iter()
            .filter(|e| **e == BatchEvent::Finished)
            .count(),
        1
    );
    assert!(batch.is_finished());
    assert_eq!(
        errors(&batch),
        ["", "", "http", "not_picture", "", "bad_data", "not_picture"]
    );
    assert_eq!(batch.results()[0].data, png_bytes());
    assert_eq!(batch.results()[0].format, "png");
    assert_eq!(batch.results()[1].format, "jpg");
    assert_eq!(batch.downloaded(), 3);
    let last_progress = events.iter().rev().find_map(|e| match e {
        BatchEvent::Progress { done, total } => Some((*done, *total)),
        BatchEvent::Finished => None,
    });
    assert_eq!(last_progress, Some((pictures.len(), pictures.len())));
    assert!(events.last() == Some(&BatchEvent::Finished));
}

#[test]
fn download_limits() {
    let mut big = png_bytes();
    big.extend([0u8; 100]);
    let mut bigger = png_bytes();
    bigger.extend([0u8; 1000]);
    let files: Files = vec![
        ("/a.png", 200, png_bytes()),
        ("/b.png", 200, big),
        ("/c.png", 200, bigger),
    ];
    let three = vec![
        pic(server_url("/a.png"), ""),
        pic(server_url("/b.png"), ""),
        pic(server_url("/c.png"), ""),
    ];
    let results = |limits: &PictureLimits, internet: bool| -> Vec<String> {
        let (batch, _) = run(&three, limits, &files, internet);
        errors(&batch).into_iter().map(str::to_owned).collect()
    };
    let count = PictureLimits {
        max_count: 2,
        ..PictureLimits::default()
    };
    assert_eq!(results(&count, true), ["", "", "too_many"]);
    let size = PictureLimits {
        max_bytes: 500,
        ..PictureLimits::default()
    };
    assert_eq!(results(&size, true), ["", "", "too_large"]);
    let total = PictureLimits {
        max_total_bytes: 300,
        ..PictureLimits::default()
    };
    let totals = results(&total, true);
    assert_eq!(totals.iter().filter(|e| e.is_empty()).count(), 2);
    assert_eq!(totals.iter().filter(|e| *e == "total_size").count(), 1);
    // A page on the internet never makes the computer fetch from its own network …
    assert_eq!(
        results(&PictureLimits::default(), false),
        ["private_host", "private_host", "private_host"]
    );
    // … a page there may.
    let local = PictureLimits {
        private_hosts: true,
        ..PictureLimits::default()
    };
    assert_eq!(results(&local, false), ["", "", ""]);
}

#[test]
fn download_timeout() {
    // A server that accepts and never answers: the whole download's deadline ends it.
    let mut net = Net::default();
    let mut batch = PictureBatch::new();
    batch.set_host_check(|_| false);
    let limits = PictureLimits {
        timeout_ms: 300,
        ..PictureLimits::default()
    };
    let events = batch.start(&mut net, &[pic(server_url("/x.png"), "")], &limits);
    assert!(events.is_empty());
    assert_eq!(net.requests.len(), 1);
    assert_eq!(net.requests[0].1.timeout_ms, limits.stall_ms);
    assert_eq!(batch.deadline_ms(), Some(300));
    assert!(!batch.is_finished());
    let events = batch.on_deadline(&mut net);
    assert_eq!(events.last(), Some(&BatchEvent::Finished));
    assert_eq!(batch.results()[0].error, "timeout");
    assert_eq!(net.aborted, [1]);
    assert_eq!(batch.deadline_ms(), None);
    // The network's late report of the aborted request changes nothing.
    assert!(
        batch
            .on_finished(&mut net, 1, Finished::default())
            .is_empty()
    );
}

#[test]
fn cancelling_fails_what_runs() {
    let mut net = Net::default();
    let mut batch = PictureBatch::new();
    batch.set_host_check(|_| false);
    batch.start(
        &mut net,
        &[
            pic(server_url("/a.png"), ""),
            pic(data_png(&png_bytes()), ""),
        ],
        &PictureLimits::default(),
    );
    let events = batch.cancel(&mut net);
    assert_eq!(events.last(), Some(&BatchEvent::Finished));
    assert_eq!(errors(&batch), ["cancelled", ""]);
    assert!(batch.cancel(&mut net).is_empty());
}

#[test]
fn nothing_to_download() {
    let mut net = Net::default();
    let mut batch = PictureBatch::new();
    let events = batch.start(&mut net, &[], &PictureLimits::default());
    assert!(events.is_empty());
    assert!(!batch.is_finished()); // never inside start()
    assert!(batch.has_posted());
    assert_eq!(batch.run_posted(), [BatchEvent::Finished]);
    assert!(batch.is_finished());
    assert!(batch.run_posted().is_empty());
}

#[test]
fn the_same_picture_twice_is_fetched_once() {
    let files: Files = vec![("/a.png", 200, png_bytes())];
    let url = server_url("/a.png");
    let two = vec![pic(url.clone(), "A"), pic(url, "B")];
    let (batch, _) = run(&two, &PictureLimits::default(), &files, true);
    assert_eq!(errors(&batch), ["", ""]);
}

#[test]
fn data_pictures() {
    assert_eq!(
        decode_data_picture(&data_png(&png_bytes()), 1000),
        png_bytes()
    );
    assert_eq!(
        decode_data_picture("data:image/svg+xml,%3Csvg%3E", 1000),
        b"<svg>"
    );
    assert!(
        decode_data_picture(&format!("data:image/png;base64,{}", "A".repeat(4000)), 1000)
            .is_empty()
    ); // too large
    assert!(decode_data_picture("https://a.example/x.png", 1000).is_empty());
    assert!(decode_data_picture("data:image/png;base64", 1000).is_empty());
    assert_eq!(
        picture_file_name(
            &pic(
                "https://a.example/zdj%C4%99cia/%C5%BC%C3%B3%C5%82w.jpeg".into(),
                ""
            ),
            "jpg",
            "x",
            0
        ),
        "żółw.jpeg"
    );
    assert_eq!(
        picture_file_name(
            &pic("data:image/png;base64,AAAA".into(), ""),
            "png",
            "Żółw: stepowy",
            2
        ),
        "Żółw stepowy 2.png"
    );
}

proptest! {
    /// Any data: URL decodes to at most the limit, or to nothing; never a panic.
    #[test]
    fn data_urls_are_bounded(url in "(data:)?[a-z/;,=+A-Z0-9%!\\- ąę]{0,200}", max in 0i64..300) {
        let bytes = decode_data_picture(&url, max);
        prop_assert!(bytes.len() as i64 <= max);
    }

    /// A batch of any pictures, answered with garbage, ends with a result for each.
    #[test]
    fn batches_always_end(
        sources in prop::collection::vec("(https?://[a-z0-9.:]{0,20}/[a-z.]{0,8}|data:image/png;base64,[A-Za-z0-9+/=]{0,30}|[a-z:/]{0,12})", 0..12),
        data in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let pictures: Vec<ClipPicture> = sources.iter().map(|s| pic(s.clone(), "")).collect();
        let mut net = Net::default();
        let mut batch = PictureBatch::new();
        let mut events = batch.start(&mut net, &pictures, &PictureLimits::default());
        let mut answered = 0;
        while answered < net.requests.len() {
            let id = net.requests[answered].0;
            answered += 1;
            events.extend(batch.on_finished(
                &mut net,
                id,
                Finished { status: 200, data: data.clone(), ..Finished::default() },
            ));
        }
        events.extend(batch.run_posted());
        prop_assert!(batch.is_finished());
        prop_assert_eq!(batch.results().len(), pictures.len());
        prop_assert_eq!(events.iter().filter(|e| **e == BatchEvent::Finished).count(), 1);
        let _: &[PictureResult] = batch.results();
    }
}

#[test]
fn urls_of_a_request_are_the_pictures_own() {
    let mut net = Net::default();
    let mut batch = PictureBatch::new();
    batch.set_host_check(|_| false);
    batch.start(
        &mut net,
        &[pic("https://zdjęcia.pl/łąka.png?x=1".into(), "")],
        &PictureLimits::default(),
    );
    let url: &Url = &net.requests[0].1.url;
    assert_eq!(url.host(), "zdjęcia.pl");
    assert_eq!(url.path_decoded(), "/łąka.png");
}
