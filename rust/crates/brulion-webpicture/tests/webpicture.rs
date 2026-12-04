//! The rows of `tests/core/webpicture/tst_webpicture.cpp`: web URLs, formats, attachment and
//! display names, private hosts, the redirect rule; the cache over a folder in memory lent as
//! `CacheFs`; the fetcher over a network in memory lent as `PictureHttp` (the C++ tests' HTTP
//! server: its requests recorded, its answers fed back as the network would report them).

use std::collections::{BTreeMap, HashMap};

use brulion_webpicture::*;

fn png() -> Vec<u8> {
    vec![
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0,
        0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89,
    ]
}

fn jpeg() -> Vec<u8> {
    b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00".to_vec()
}

#[test]
fn web_urls() {
    let rows = [
        ("https://example.com/a.png", true),
        ("http://example.com/a", true),
        ("HTTPS://Example.com/zdjęcie.jpg", true),
        ("https://cdn.example.pl/img?id=3&w=200", true),
        ("https://przykład.pl/źdźbło żółw.png", true),
        ("  https://example.com/a.png ", true),
        ("https:///a.png", false),
        ("assets/a.png", false),
        ("file:///etc/passwd", false),
        ("data:image/png;base64,AAAA", false),
        ("ftp://example.com/a.png", false),
        ("javascript:alert(1)", false),
        ("", false),
        ("https://", false),
    ];
    for (target, web) in rows {
        assert_eq!(is_web_url(target), web, "{target}");
        if web {
            let url = web_url(target).unwrap();
            assert!(url.scheme() == "http" || url.scheme() == "https");
            assert!(!url.host().is_empty());
        }
    }
}

#[test]
fn formats() {
    let mut bmp = b"BM\x46\x00\x00\x00\x00\x00\x00\x00\x36\x00\x00\x00".to_vec();
    bmp.extend([0x28]);
    bmp.extend([0; 11]);
    let mut ico = b"\x00\x00\x01\x00\x01\x00".to_vec();
    ico.extend([0x10; 20]);
    let mut ico_none = b"\x00\x00\x01\x00\x00\x00".to_vec();
    ico_none.extend([0x10; 20]);
    let rows: Vec<(Vec<u8>, &str)> = vec![
        (png(), "png"),
        (jpeg(), "jpg"),
        (b"GIF89a\x01\x00\x01\x00".to_vec(), "gif"),
        (b"GIF87a....".to_vec(), "gif"),
        (b"RIFF\x10\x00\x00\x00WEBPVP8 ".to_vec(), "webp"),
        (b"RIFF\x10\x00\x00\x00WAVEfmt ".to_vec(), ""),
        (bmp, "bmp"),
        (b"BMW is a car brand, not a picture".to_vec(), ""),
        (ico, "ico"),
        (ico_none, ""),
        (
            b"\x00\x00\x00\x1cftypavif\x00\x00\x00\x00avifmif1miaf".to_vec(),
            "avif",
        ),
        (
            b"\x00\x00\x00\x1cftypmif1\x00\x00\x00\x00mif1avifmiaf".to_vec(),
            "avif",
        ),
        (
            b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom".to_vec(),
            "",
        ),
        (
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec(),
            "svg",
        ),
        (
            b"\xef\xbb\xbf  <?xml version=\"1.0\"?>\n<svg/>".to_vec(),
            "svg",
        ),
        (
            b"<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\"><svg/>".to_vec(),
            "svg",
        ),
        (
            b"<!DOCTYPE html><html><body>Zaloguj si\xc4\x99</body></html>".to_vec(),
            "",
        ),
        (b"<?xml version=\"1.0\"?><html><svg/></html>".to_vec(), ""),
        (b"{\"error\":\"not found\"}".to_vec(), ""),
        (Vec::new(), ""),
        (b"\x89PNG".to_vec(), ""),
    ];
    for (data, format) in rows {
        assert_eq!(
            sniff_format(&data),
            format,
            "{:?}",
            String::from_utf8_lossy(&data)
        );
    }
}

#[test]
fn attachment_names() {
    let rows = [
        ("https://example.com/photos/kot.png", "png", "kot.png"),
        ("https://example.com/Kot.JPEG", "jpg", "Kot.JPEG"),
        ("https://example.com/kot.jpg", "png", "kot.png"),
        ("https://example.com/image/12345", "webp", "12345.webp"),
        ("https://example.com/thumb.php?id=4", "gif", "thumb.php.gif"),
        (
            "https://example.com/%C5%BC%C3%B3%C5%82w%20na%20pla%C5%BCy.jpg",
            "jpg",
            "żółw na plaży.jpg",
        ),
        ("https://example.com/galeria/zdjęcie/", "png", "zdjęcie.png"),
        ("https://example.com/", "svg", "example.com picture.svg"),
        ("https://example.com", "png", "example.com picture.png"),
        (
            "https://example.com/a%3Ab%7Cc%23d.png",
            "png",
            "a b c d.png",
        ),
        ("https://example.com/..hidden.png", "png", "hidden.png"),
        ("https://example.com/a%2F..%2Fb.png", "png", "b.png"),
    ];
    for (url, format, name) in rows {
        let name_got = attachment_name(&Url::new(url), format);
        assert_eq!(name_got, name, "{url}");
        assert!(!name_got.contains('/'));
    }
}

#[test]
fn display_names() {
    for (url, name) in [
        (
            "https://example.com/a/b/kot.png?x=1",
            "example.com › kot.png",
        ),
        (
            "https://example.com/%C5%BC%C3%B3%C5%82w.jpg",
            "example.com › żółw.jpg",
        ),
        ("https://example.com/", "example.com"),
    ] {
        assert_eq!(display_name(&Url::new(url)), name);
    }
}

#[test]
fn private_hosts() {
    let rows = [
        ("https://example.com/a.png", false),
        ("https://zdjęcia.przykład.pl/kot.png", false),
        ("http://nas.example.com/żółw.png", false),
        ("http://zdjęcia.lan.example.pl/a.png", false),
        ("http://example.locally.pl/a.png", false),
        ("http://100.63.255.255/a.png", false),
        ("http://100.128.0.1/a.png", false),
        ("http://[2001:db8::fec0]/a.png", false),
        ("http://nas/zdjęcie.jpg", true),
        ("http://drukarka-żółta:631/a.png", true),
        ("http://nas.lan/żółw.png", true),
        ("http://drukarka.local/status.png", true),
        ("http://Drukarka.LOCAL./status.png", true),
        ("http://router.home.arpa/a.png", true),
        ("http://grafana.internal/a.png", true),
        ("http://fritz.box/a.png", true),
        ("http://100.101.102.103:5000/webapi/a.png", true),
        ("http://100.100.100.100/a.png", true),
        ("http://100.127.255.254/a.png", true),
        ("http://[::ffff:100.64.0.1]/a.png", true),
        ("http://[fec0::1]/a.png", true),
        ("http://[feff::1]/a.png", true),
        ("http://93.184.216.34/a.png", false),
        ("http://[2606:2800:220:1::1]/a.png", false),
        ("http://172.15.0.1/a.png", false),
        ("http://172.32.0.1/a.png", false),
        ("http://localhost:631/admin", true),
        ("http://LOCALHOST./a.png", true),
        ("http://drukarka.localhost/a.png", true),
        ("http://localhost.example.com/a.png", false),
        ("http://127.0.0.1:8080/a.png", true),
        ("http://127.8.9.10/a.png", true),
        ("http://127.1/a.png", true),
        ("http://2130706433/a.png", true),
        ("http://10.1.2.3/a.png", true),
        ("http://172.31.255.1/a.png", true),
        ("http://192.168.1.1/cgi-bin/reboot?x=1", true),
        ("http://169.254.169.254/latest/meta-data", true),
        ("http://0.0.0.0:8000/a.png", true),
        ("http://0.1.2.3/a.png", true),
        ("http://[::1]:8080/a.png", true),
        ("http://[::]/a.png", true),
        ("http://[fe80::1]/a.png", true),
        ("http://[fd12:3456::1]/a.png", true),
        ("http://[::ffff:127.0.0.1]/a.png", true),
        ("http://[::ffff:192.168.0.10]/a.png", true),
    ];
    for (url, private) in rows {
        let u = Url::new(url);
        assert!(u.is_valid(), "{url}");
        assert_eq!(is_private_host(&u.host()), private, "{url}");
        // A trailing dot changes nothing.
        if !u.host().contains(':') && !u.host().ends_with('.') {
            assert_eq!(is_private_host(&format!("{}.", u.host())), private, "{url}");
        }
    }
}

#[test]
fn redirect_rule() {
    let rows = [
        (
            "http://example.com/a.png",
            "https://cdn.example.org/ą.png",
            true,
        ),
        ("http://example.com/a", "https://example.com/a", true),
        ("https://example.com/a", "https://example.com/b", true),
        ("https://example.com/a", "http://example.com/a", false),
        ("HTTPS://example.com/a", "http://example.com/a", false),
        (
            "http://evil.example/kot.png",
            "http://192.168.0.1/reset",
            false,
        ),
        ("http://evil.example/a", "http://localhost:631/admin", false),
        ("http://evil.example/a", "http://127.0.0.1:8080/x", false),
        ("http://evil.example/a", "http://[::1]/x", false),
        ("https://evil.example/a", "https://169.254.169.254/x", false),
        (
            "http://evil.example/a",
            "http://drukarka.local/status",
            false,
        ),
        ("https://evil.example/a", "https://nas/zdjęcie.jpg", false),
        ("https://evil.example/a", "https://100.101.102.103/x", false),
        (
            "http://192.168.1.5/zdjęcie.jpg",
            "http://192.168.1.5/f/zdjęcie.jpg",
            true,
        ),
        ("http://192.168.1.5/a", "https://example.com/a", true),
        ("http://example.com/a", "ftp://example.com/a", false),
        ("http://localhost/a", "file:///etc/passwd", false),
        ("http://example.com/a", "", false),
    ];
    for (from, to, allowed) in rows {
        let (f, t) = (Url::new(from), Url::new(to));
        assert_eq!(
            redirect_allowed(&f, &t, &is_private_host),
            allowed,
            "{from} → {to}"
        );
        // A swapped check: nothing private, so only the schemes count.
        let schemes_only = redirect_allowed(&f, &t, &|_| false);
        let scheme = t.scheme();
        assert_eq!(
            schemes_only,
            (scheme == "https" || (scheme == "http" && f.scheme() == "http"))
                && !t.host().is_empty(),
            "{from} → {to}"
        );
    }
}

/// A folder in memory: name → (bytes, modified, last read).
#[derive(Debug, Default)]
struct Folder {
    files: BTreeMap<String, (Vec<u8>, i64, Option<i64>)>,
    now: i64,
}

impl CacheFs for Folder {
    fn file_names(&self, dir: &str) -> Vec<String> {
        let prefix = format!("{dir}/");
        self.files
            .keys()
            .filter_map(|p| {
                p.strip_prefix(&prefix)
                    .filter(|n| !n.contains('/'))
                    .map(str::to_owned)
            })
            .collect()
    }
    fn exists(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }
    fn make_path(&mut self, _dir: &str) -> bool {
        true
    }
    fn write(&mut self, path: &str, data: &[u8]) -> bool {
        self.files
            .insert(path.into(), (data.to_vec(), self.now, None));
        true
    }
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.files.get(path).map(|f| f.0.clone())
    }
    fn remove(&mut self, path: &str) -> bool {
        self.files.remove(path).is_some()
    }
    fn size(&self, path: &str) -> i64 {
        self.files.get(path).map_or(0, |f| f.0.len() as i64)
    }
    fn modified(&self, path: &str) -> i64 {
        self.files.get(path).map_or(0, |f| f.1)
    }
    fn last_read(&self, path: &str) -> Option<i64> {
        self.files.get(path).and_then(|f| f.2)
    }
    fn set_modified(&mut self, path: &str, time: i64) {
        if let Some(f) = self.files.get_mut(path) {
            f.1 = time;
        }
    }
}

const NOW: i64 = 1_790_000_000;

fn folder() -> Folder {
    Folder {
        now: NOW,
        ..Folder::default()
    }
}

#[test]
fn cache_stores_and_finds() {
    let mut cache = PictureCache::new(folder(), "/tmp/c/pictures");
    let url = Url::new("https://example.com/kot.png");
    assert!(cache.lookup(&url, NOW).is_none());
    let path = cache.store(&url, &png(), "png").unwrap();
    assert!(path.ends_with(".png"));
    assert_eq!(path, format!("/tmp/c/pictures/{}.png", key_of(&url)));
    assert_eq!(cache.lookup(&url, NOW).as_deref(), Some(path.as_str()));
    assert_eq!(cache.read(&url, NOW), Some(png()));
    assert!(
        cache
            .lookup(&Url::new("https://example.com/kot.png?x"), NOW)
            .is_none()
    );
    // A new cache object finds the files already there.
    let files = std::mem::take(&mut cache.fs_mut().files);
    let mut again = PictureCache::new(Folder { files, now: NOW }, "/tmp/c/pictures");
    assert_eq!(again.lookup(&url, NOW).as_deref(), Some(path.as_str()));
    // A file removed behind the cache's back is not found.
    again.fs_mut().remove(&path);
    assert!(again.lookup(&url, NOW).is_none());
    again.store(&url, &png(), "png");
    again.remove(&url);
    assert!(again.lookup(&url, NOW).is_none());
    assert!(!again.fs().exists(&path));
}

#[test]
fn cache_replaces_format_and_rescans() {
    let mut cache = PictureCache::new(folder(), "/tmp/c");
    let url = Url::new("https://example.com/zmienny");
    let png_path = cache.store(&url, &png(), "png").unwrap();
    let jpg_path = cache.store(&url, &jpeg(), "jpg").unwrap();
    assert!(jpg_path.ends_with(".jpg"));
    assert!(!cache.fs().exists(&png_path));
    assert_eq!(cache.lookup(&url, NOW).as_deref(), Some(jpg_path.as_str()));
    // Foreign files in the folder are ignored.
    cache.fs_mut().write("/tmp/c/notatka.txt", b"x");
    let files = std::mem::take(&mut cache.fs_mut().files);
    let mut fresh = PictureCache::new(Folder { files, now: NOW }, "/tmp/c");
    assert_eq!(fresh.lookup(&url, NOW).as_deref(), Some(jpg_path.as_str()));
}

#[test]
fn cache_prunes_oldest() {
    let mut cache = PictureCache::new(folder(), "/tmp/c");
    let mut big = png();
    big.extend([b'x'; 1000]);
    let mut urls = Vec::new();
    for i in 0..5 {
        urls.push(Url::new(&format!("https://example.com/{i}.png")));
        let path = cache.store(urls.last().unwrap(), &big, "png").unwrap();
        let when = NOW - 1000 + i * 100;
        cache.fs_mut().set_modified(&path, when);
        cache.fs_mut().files.get_mut(&path).unwrap().2 = Some(when);
    }
    cache.prune(3 * big.len() as i64);
    assert!(cache.lookup(&urls[0], NOW).is_none());
    assert!(cache.lookup(&urls[1], NOW).is_none());
    assert!(cache.lookup(&urls[2], NOW).is_some());
    assert!(cache.lookup(&urls[4], NOW).is_some());
    cache.prune(DEFAULT_CACHE_BYTES); // below the default: nothing happens
    assert!(cache.lookup(&urls[4], NOW).is_some());
}

#[test]
fn cache_lookup_marks_used() {
    let mut cache = PictureCache::new(folder(), "/tmp/c");
    let mut big = png();
    big.extend([b'x'; 1000]);
    let day = 86_400;
    let mut urls = Vec::new();
    for i in 0..3 {
        urls.push(Url::new(&format!("https://example.com/zdjęcie-{i}.png")));
        let path = cache.store(urls.last().unwrap(), &big, "png").unwrap();
        cache.fs_mut().set_modified(&path, NOW + (-10 + i) * day);
        cache.fs_mut().files.get_mut(&path).unwrap().2 = Some(NOW + (-10 + i) * day);
    }
    // The file system keeps no access times worth trusting: the reads are as old as the writes.
    let looked = cache.lookup(&urls[0], NOW).unwrap();
    assert!(NOW - cache.fs().modified(&looked) < 60);
    // contains() marks nothing.
    assert!(cache.contains(&urls[1]));
    let second = format!("/tmp/c/{}.png", key_of(&urls[1]));
    assert!(cache.fs().modified(&second) < NOW - 8 * day);
    cache.prune(2 * big.len() as i64);
    assert!(!cache.contains(&urls[1]));
    assert!(cache.contains(&urls[0]));
    assert!(cache.contains(&urls[2]));
    // Used again within the hour: the time is not rewritten.
    let recent = NOW - 30 * 60;
    cache.fs_mut().set_modified(&looked, recent);
    let again = cache.lookup(&urls[0], NOW).unwrap();
    assert_eq!(cache.fs().modified(&again), recent);
}

#[test]
fn cache_without_folder() {
    let mut cache = PictureCache::new(folder(), "");
    let url = Url::new("https://example.com/a.png");
    assert!(cache.store(&url, &png(), "png").is_none());
    assert!(cache.lookup(&url, NOW).is_none());
    cache.prune(0);
    cache.set_dir("/tmp/c");
    assert!(cache.store(&url, &[], "png").is_none());
    assert!(cache.store(&url, &png(), "png").is_some());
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

impl Net {
    fn id_of(&self, path: &str) -> u64 {
        self.requests
            .iter()
            .rev()
            .find(|(_, r)| r.url.path_decoded() == path)
            .map(|(id, _)| *id)
            .expect("requested")
    }
}

fn ok(data: Vec<u8>, content_type: &str) -> Finished {
    Finished {
        status: 200,
        data,
        content_type: content_type.into(),
        ..Finished::default()
    }
}

fn server(path: &str) -> Url {
    Url::new(&format!("http://127.0.0.1:43210{path}"))
}

#[test]
fn fetches_picture() {
    let (mut net, mut fetcher) = (Net::default(), PictureFetcher::new());
    let url = server("/kot.png");
    assert!(fetcher.fetch(&mut net, &url).is_empty());
    assert!(fetcher.is_fetching(&url));
    let id = net.id_of("/kot.png");
    let events = fetcher.on_finished(&mut net, id, ok(png(), "image/png"));
    assert_eq!(
        events,
        [FetchEvent::Fetched {
            url: url.clone(),
            data: png(),
            format: "png"
        }]
    );
    assert!(!fetcher.is_fetching(&url));
    assert_eq!(net.requests.len(), 1);
}

#[test]
fn sends_no_cookies_and_follows_redirects() {
    let (mut net, mut fetcher) = (Net::default(), PictureFetcher::new());
    fetcher.fetch(&mut net, &server("/stare.png"));
    let id = net.id_of("/stare.png");
    // The redirect is followed (the network follows it within the request).
    assert!(fetcher.on_redirected(&mut net, id, &server("/nowe.png")));
    let events = fetcher.on_finished(&mut net, id, ok(jpeg(), "image/jpeg"));
    assert!(
        matches!(&events[0], FetchEvent::Fetched { url, format: "jpg", .. } if *url == server("/stare.png"))
    );
    fetcher.fetch(&mut net, &server("/nowe.png"));
    for (_, r) in &net.requests {
        assert_eq!(r.max_redirects, 5);
        let headers: HashMap<&str, &str> = r.headers.iter().copied().collect();
        assert!(!headers.contains_key("Cookie") && !headers.contains_key("Referer"));
        assert!(headers["Accept"].starts_with("image/"));
        assert_eq!(headers["User-Agent"], "Mozilla/5.0");
        assert_eq!(headers["Accept-Language"], "*");
    }
}

#[test]
fn simple_requests_in_the_browser() {
    let (mut net, mut fetcher) = (Net::default(), PictureFetcher::new());
    fetcher.fetch(&mut net, &server("/łąka.png"));
    let id = net.id_of("/łąka.png");
    fetcher.on_finished(&mut net, id, ok(png(), "image/png"));
    fetcher.set_simple_requests(true);
    fetcher.fetch(&mut net, &server("/żółw.png"));
    let id = net.id_of("/żółw.png");
    let events = fetcher.on_finished(&mut net, id, ok(png(), "image/png"));
    assert!(matches!(
        &events[0],
        FetchEvent::Fetched { format: "png", .. }
    ));
    assert_eq!(net.requests.len(), 2);
    let names = |i: usize| {
        net.requests[i]
            .1
            .headers
            .iter()
            .map(|h| h.0)
            .collect::<Vec<_>>()
    };
    assert!(names(0).contains(&"Accept-Language") && names(0).contains(&"User-Agent"));
    assert_eq!(names(1), ["Accept"]);
}

#[test]
fn failures() {
    let html = b"<!DOCTYPE html><html>Zaloguj</html>".to_vec();
    let mut too_large_body = png();
    too_large_body.extend([b'x'; 5000]);
    // (name, announced length, the end, error, detail)
    let rows: Vec<(&str, i64, Finished, FetchError, &str)> = vec![
        (
            "404",
            -1,
            Finished {
                status: 404,
                error: NetworkError::Other,
                data: b"<html>Nie ma</html>".to_vec(),
                ..Finished::default()
            },
            FetchError::Http,
            "404",
        ),
        (
            "500 with picture",
            -1,
            Finished {
                status: 500,
                error: NetworkError::Other,
                data: png(),
                ..Finished::default()
            },
            FetchError::Http,
            "500",
        ),
        (
            "html page",
            -1,
            ok(html, "text/html"),
            FetchError::NotPicture,
            "text/html",
        ),
        (
            "empty body",
            0,
            ok(Vec::new(), ""),
            FetchError::NotPicture,
            "",
        ),
        (
            "announced too large",
            100 * 1024 * 1024,
            Finished {
                error: NetworkError::OperationCanceled,
                ..Finished::default()
            },
            FetchError::TooLarge,
            "",
        ),
        (
            "too large body",
            -1,
            ok(too_large_body, ""),
            FetchError::TooLarge,
            "",
        ),
    ];
    for (name, announced, end, error, detail) in rows {
        let (mut net, mut fetcher) = (Net::default(), PictureFetcher::new());
        fetcher.set_max_bytes(4096);
        let url = server("/a.png");
        fetcher.fetch(&mut net, &url);
        let id = net.id_of("/a.png");
        fetcher.on_content_length(&mut net, id, announced);
        let events = fetcher.on_finished(&mut net, id, end);
        let FetchEvent::Failed {
            error: got,
            detail: why,
            ..
        } = &events[0]
        else {
            panic!("{name}: {events:?}");
        };
        assert_eq!(*got, error, "{name}");
        if !detail.is_empty() {
            assert_eq!(why, detail, "{name}");
        }
        assert!(!error_name(error).is_empty());
    }
}

#[test]
fn refuses_other_schemes() {
    let (mut net, mut fetcher) = (Net::default(), PictureFetcher::new());
    let mut events = fetcher.fetch(&mut net, &Url::new("file:///etc/passwd"));
    events.extend(fetcher.fetch(&mut net, &Url::new("ftp://example.com/a.png")));
    assert_eq!(events.len(), 2);
    assert!(matches!(
        events[0],
        FetchEvent::Failed {
            error: FetchError::Network,
            ..
        }
    ));
    assert!(net.requests.is_empty());
}

#[test]
fn one_request_per_url_and_queue() {
    let (mut net, mut fetcher) = (Net::default(), PictureFetcher::new());
    let same = server("/jeden.png");
    fetcher.fetch(&mut net, &same);
    fetcher.fetch(&mut net, &same);
    for i in 0..6 {
        fetcher.fetch(&mut net, &server(&format!("/{i}.png")));
    }
    assert_eq!(net.requests.len(), MAX_PARALLEL);
    let mut fetched = 0;
    while fetched < 7 {
        let (id, _) = net.requests[fetched].clone();
        fetched += fetcher.on_finished(&mut net, id, ok(png(), "")).len();
    }
    assert_eq!(net.requests.len(), 7);
}

#[test]
fn stall_times_out() {
    let (mut net, mut fetcher) = (Net::default(), PictureFetcher::new());
    fetcher.set_timeout(300);
    fetcher.fetch(&mut net, &server("/wolny.png"));
    assert_eq!(net.requests[0].1.timeout_ms, 300);
    let id = net.id_of("/wolny.png");
    let events = fetcher.on_finished(
        &mut net,
        id,
        Finished {
            error: NetworkError::OperationCanceled,
            error_string: "Operation canceled".into(),
            ..Finished::default()
        },
    );
    assert!(matches!(
        events[0],
        FetchEvent::Failed {
            error: FetchError::Timeout,
            ..
        }
    ));
    // cancel_all() aborts without events.
    fetcher.fetch(&mut net, &server("/drugi.png"));
    fetcher.cancel_all(&mut net);
    let id = net.id_of("/drugi.png");
    assert!(net.aborted.contains(&id));
    assert!(
        fetcher
            .on_finished(&mut net, id, Finished::default())
            .is_empty()
    );
}

#[test]
fn refuses_redirect_to_private_host() {
    let (mut net, mut fetcher) = (Net::default(), PictureFetcher::new());
    // 127.0.0.1 plays a host of the internet, "localhost" the device.
    fetcher.set_private_host_check(|host| host == "localhost");
    let url = server("/kot.png");
    fetcher.fetch(&mut net, &url);
    let id = net.id_of("/kot.png");
    assert!(!fetcher.on_redirected(&mut net, id, &Url::new("http://localhost:43210/reset")));
    assert_eq!(net.aborted, [id]);
    let events = fetcher.on_finished(
        &mut net,
        id,
        Finished {
            error: NetworkError::OperationCanceled,
            status: 302,
            ..Finished::default()
        },
    );
    let FetchEvent::Failed {
        url: failed,
        error,
        detail,
    } = &events[0]
    else {
        panic!("{events:?}");
    };
    assert_eq!(*failed, url);
    assert_eq!(*error, FetchError::Redirect); // not "error 302"
    assert!(detail.contains("localhost"), "{detail}");
    assert_eq!(error_name(FetchError::Redirect), "redirect refused");
    assert_eq!(net.requests.len(), 1);
    assert!(!fetcher.is_fetching(&url));
}

#[test]
fn too_many_redirects_is_no_http_error() {
    let (mut net, mut fetcher) = (Net::default(), PictureFetcher::new());
    fetcher.fetch(&mut net, &server("/hop/0"));
    let id = net.id_of("/hop/0");
    for hop in 1..=5 {
        assert!(fetcher.on_redirected(&mut net, id, &server(&format!("/hop/{hop}"))));
    }
    let events = fetcher.on_finished(
        &mut net,
        id,
        Finished {
            error: NetworkError::TooManyRedirects,
            status: 301,
            error_string: "Too many redirects".into(),
            ..Finished::default()
        },
    );
    let FetchEvent::Failed { error, detail, .. } = &events[0] else {
        panic!("{events:?}");
    };
    assert_eq!(*error, FetchError::Redirect);
    assert_ne!(detail, "301");
}

#[test]
fn cancels_one_url() {
    let (mut net, mut fetcher) = (Net::default(), PictureFetcher::new());
    let stalled: Vec<Url> = (0..=MAX_PARALLEL)
        .map(|i| server(&format!("/wolny-{i}.png")))
        .collect();
    for u in &stalled {
        fetcher.fetch(&mut net, u);
    }
    let last = server("/ostatni.png");
    fetcher.fetch(&mut net, &last); // queued behind the stalled ones
    assert_eq!(net.requests.len(), MAX_PARALLEL);
    fetcher.cancel(&mut net, std::slice::from_ref(&stalled[MAX_PARALLEL])); // queued: never sent
    assert!(!fetcher.is_fetching(&stalled[MAX_PARALLEL]));
    assert!(fetcher.is_fetching(&last));
    fetcher.cancel(&mut net, &stalled[..1]); // running: aborted, the queue moves on
    assert!(!fetcher.is_fetching(&stalled[0]));
    let id = net.id_of("/ostatni.png");
    let events = fetcher.on_finished(&mut net, id, ok(png(), ""));
    assert!(matches!(&events[0], FetchEvent::Fetched { url, .. } if *url == last));
    fetcher.cancel(&mut net, &[Url::new("https://example.com/nieznany.png")]); // nothing to cancel
    assert_eq!(net.requests.len(), MAX_PARALLEL + 1);
    assert!(
        net.requests
            .iter()
            .all(|(_, r)| r.url.path_decoded() != "/wolny-4.png")
    );
    fetcher.cancel_all(&mut net);
}

#[test]
fn cancels_many_without_starting_them() {
    let (mut net, mut fetcher) = (Net::default(), PictureFetcher::new());
    let automatic: Vec<Url> = (0..3 * MAX_PARALLEL)
        .map(|i| server(&format!("/żółw-{i}.png")))
        .collect();
    for u in &automatic {
        fetcher.fetch(&mut net, u);
    }
    let kept = server("/zostaje.png");
    fetcher.fetch(&mut net, &kept);
    assert_eq!(net.requests.len(), MAX_PARALLEL);
    // Running ones first: aborting each must not send the next of the same list.
    fetcher.cancel(&mut net, &automatic);
    assert!(automatic.iter().all(|u| !fetcher.is_fetching(u)));
    assert!(fetcher.is_fetching(&kept));
    let id = net.id_of("/zostaje.png");
    let events = fetcher.on_finished(&mut net, id, ok(png(), ""));
    assert!(matches!(&events[0], FetchEvent::Fetched { url, .. } if *url == kept));
    assert_eq!(net.requests.len(), MAX_PARALLEL + 1);
    fetcher.cancel(&mut net, &[]);
    fetcher.cancel_all(&mut net);
}
