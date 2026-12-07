//! A clip's pictures downloaded for the notebook (`pictures.h`, docs/CLIPPER.md "Pictures"):
//! `brulion-webpicture`'s fetcher (http(s) only, no cookies, redirects checked, the bytes must be
//! a picture by their signature) within limits of their own — how many, how large each and all
//! together, how long — and pictures of this device or its private network only when the clipped
//! page is there itself (a page on the internet cannot make the computer send requests into its
//! home network). data: pictures are decoded, never fetched. What is not downloaded stays a
//! picture from the internet in the note.
//!
//! [`PictureBatch`] is a state machine over the network the host lends ([`PictureHttp`]): the
//! host reports what its network says ([`PictureBatch::on_finished`] …), the deadline of the
//! whole download is the host's timer ([`PictureBatch::deadline_ms`], [`PictureBatch::on_deadline`])
//! and what the C++ posts to its event loop is [`PictureBatch::run_posted`].

use brulion_qt::{base64, from_percent_encoding, left, to_latin1};
use brulion_util::paths::sanitize_file_name;
use brulion_util::strings::utf16_len;
use brulion_webpicture::{
    FetchError, FetchEvent, Finished, PictureFetcher, PictureHttp, TIMEOUT_MS, Url,
    attachment_name, is_private_host, sniff_format, web_url,
};

use crate::article::ClipPicture;

/// What a download may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PictureLimits {
    /// Pictures saved at most; the rest stay links.
    pub max_count: usize,
    /// One picture.
    pub max_bytes: i64,
    /// All of them together.
    pub max_total_bytes: i64,
    /// The whole download.
    pub timeout_ms: i64,
    /// One request without progress.
    pub stall_ms: i64,
    /// Also this device's and its network's pictures.
    pub private_hosts: bool,
}

impl Default for PictureLimits {
    fn default() -> Self {
        PictureLimits {
            max_count: 60,
            max_bytes: 15 * 1024 * 1024,
            max_total_bytes: 60 * 1024 * 1024,
            timeout_ms: 90 * 1000,
            stall_ms: TIMEOUT_MS,
            private_hosts: false,
        }
    }
}

/// What became of one picture.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PictureResult {
    /// The picture (empty unless `error` is "").
    pub data: Vec<u8>,
    /// `sniff_format`'s.
    pub format: String,
    /// "" (downloaded), or why not: "too_many", "total_size", "private_host", "too_large",
    /// "not_picture", "bad_data", "network", "http", "timeout", "redirect", "cancelled".
    pub error: String,
}

impl PictureResult {
    fn failed(error: &str) -> PictureResult {
        PictureResult {
            error: error.to_owned(),
            ..PictureResult::default()
        }
    }
}

/// What a batch tells the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchEvent {
    /// `done` of `total` pictures settled.
    Progress { done: usize, total: usize },
    /// Every picture is settled.
    Finished,
}

fn error_code(error: FetchError) -> &'static str {
    match error {
        FetchError::Network => "network",
        FetchError::Redirect => "redirect",
        FetchError::Timeout => "timeout",
        FetchError::Http => "http",
        FetchError::TooLarge => "too_large",
        FetchError::NotPicture => "not_picture",
    }
}

fn extension_of(format: &str) -> String {
    format!(".{format}")
}

/// Download the pictures of a clip. [`Self::start`] once; the events come back from every call
/// that moves it on.
#[derive(Debug)]
pub struct PictureBatch {
    fetcher: PictureFetcher,
    is_private: fn(&str) -> bool,
    results: Vec<PictureResult>,
    /// Per picture: the URL fetched (`None` when not fetched).
    urls: Vec<Option<Url>>,
    done: Vec<bool>,
    limits: PictureLimits,
    total_bytes: i64,
    saved: usize,
    pending: usize,
    total: usize,
    started: bool,
    finished: bool,
    /// The deadline's timer is running.
    deadline: bool,
    /// `finishIfDone` is posted to the host's loop.
    posted: bool,
}

impl Default for PictureBatch {
    fn default() -> Self {
        Self::new()
    }
}

impl PictureBatch {
    pub fn new() -> Self {
        PictureBatch {
            fetcher: PictureFetcher::new(),
            is_private: is_private_host,
            results: Vec::new(),
            urls: Vec::new(),
            done: Vec::new(),
            limits: PictureLimits::default(),
            total_bytes: 0,
            saved: 0,
            pending: 0,
            total: 0,
            started: false,
            finished: false,
            deadline: false,
            posted: false,
        }
    }

    /// Which hosts are private (tests treat 127.0.0.1 as the internet); `is_private_host` by
    /// default.
    pub fn set_host_check(&mut self, check: fn(&str) -> bool) {
        self.is_private = check;
        self.fetcher.set_private_host_check(check);
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// One result per picture given to [`Self::start`], in its order.
    pub fn results(&self) -> &[PictureResult] {
        &self.results
    }

    pub fn downloaded(&self) -> usize {
        self.results.iter().filter(|r| r.error.is_empty()).count()
    }

    /// The whole download's time, while its timer should be running: the host calls
    /// [`Self::on_deadline`] when it is up.
    pub fn deadline_ms(&self) -> Option<i64> {
        (self.deadline && !self.finished).then_some(self.limits.timeout_ms)
    }

    fn settle(&mut self, index: usize, result: PictureResult, events: &mut Vec<BatchEvent>) {
        if self.done[index] {
            return;
        }
        self.done[index] = true;
        if result.error.is_empty() {
            self.saved += 1;
            self.total_bytes += result.data.len() as i64;
        }
        self.results[index] = result;
        self.pending -= 1;
        events.push(BatchEvent::Progress {
            done: self.total - self.pending,
            total: self.total,
        });
    }

    fn finish_if_done(&mut self, events: &mut Vec<BatchEvent>) {
        if self.finished || self.pending > 0 || !self.started {
            return;
        }
        self.finished = true;
        self.deadline = false;
        events.push(BatchEvent::Finished);
    }

    fn stop_all(&mut self, http: &mut dyn PictureHttp, error: &str, events: &mut Vec<BatchEvent>) {
        if self.finished {
            return;
        }
        self.fetcher.cancel_all(http);
        let open: Vec<usize> = (0..self.done.len()).filter(|&i| !self.done[i]).collect();
        for i in open {
            self.settle(i, PictureResult::failed(error), events);
        }
        self.finish_if_done(events);
    }

    /// Stop: what is still running fails with "cancelled"; `Finished` follows.
    pub fn cancel(&mut self, http: &mut dyn PictureHttp) -> Vec<BatchEvent> {
        let mut events = Vec::new();
        self.stop_all(http, "cancelled", &mut events);
        events
    }

    /// The whole download's time is up: what is still running fails with "timeout".
    pub fn on_deadline(&mut self, http: &mut dyn PictureHttp) -> Vec<BatchEvent> {
        let mut events = Vec::new();
        self.stop_all(http, "timeout", &mut events);
        events
    }

    /// What the C++ posts to its event loop (`finishIfDone` after a start with nothing to fetch):
    /// the host calls this from its loop once `start` returned.
    pub fn run_posted(&mut self) -> Vec<BatchEvent> {
        let mut events = Vec::new();
        if std::mem::take(&mut self.posted) {
            self.finish_if_done(&mut events);
        }
        events
    }

    /// Whether [`Self::run_posted`] has something to do.
    pub fn has_posted(&self) -> bool {
        self.posted
    }

    fn on_fetch_events(&mut self, fetched: Vec<FetchEvent>, events: &mut Vec<BatchEvent>) {
        for event in fetched {
            match event {
                FetchEvent::Fetched { url, data, format } => {
                    let matching: Vec<usize> = (0..self.urls.len())
                        .filter(|&i| !self.done[i] && self.urls[i].as_ref() == Some(&url))
                        .collect();
                    for i in matching {
                        let size = data.len() as i64;
                        let result = if self.saved >= self.limits.max_count {
                            PictureResult::failed("too_many")
                        } else if self.total_bytes + size > self.limits.max_total_bytes {
                            PictureResult::failed("total_size")
                        } else {
                            PictureResult {
                                data: data.clone(),
                                format: format.to_owned(),
                                error: String::new(),
                            }
                        };
                        self.settle(i, result, events);
                    }
                }
                FetchEvent::Failed { url, error, .. } => {
                    let matching: Vec<usize> = (0..self.urls.len())
                        .filter(|&i| !self.done[i] && self.urls[i].as_ref() == Some(&url))
                        .collect();
                    for i in matching {
                        self.settle(i, PictureResult::failed(error_code(error)), events);
                    }
                }
            }
            self.finish_if_done(events);
        }
    }

    /// The request `id` is redirected to `target`: true when it may follow.
    pub fn on_redirected(&mut self, http: &mut dyn PictureHttp, id: u64, target: &Url) -> bool {
        self.fetcher.on_redirected(http, id, target)
    }

    /// The server announced `length` bytes (-1 none).
    pub fn on_content_length(&mut self, http: &mut dyn PictureHttp, id: u64, length: i64) {
        self.fetcher.on_content_length(http, id, length);
    }

    /// `received` bytes so far.
    pub fn on_progress(&mut self, http: &mut dyn PictureHttp, id: u64, received: i64) {
        self.fetcher.on_progress(http, id, received);
    }

    /// The request `id` ended.
    pub fn on_finished(
        &mut self,
        http: &mut dyn PictureHttp,
        id: u64,
        reply: Finished,
    ) -> Vec<BatchEvent> {
        let mut events = Vec::new();
        let fetched = self.fetcher.on_finished(http, id, reply);
        self.on_fetch_events(fetched, &mut events);
        events
    }

    /// Start the download of `pictures` within `limits` (once). data: pictures are settled at
    /// once; the others are fetched through `http`. When there is nothing to fetch, `Finished`
    /// comes from [`Self::run_posted`], never inside `start`.
    pub fn start(
        &mut self,
        http: &mut dyn PictureHttp,
        pictures: &[ClipPicture],
        limits: &PictureLimits,
    ) -> Vec<BatchEvent> {
        let mut events = Vec::new();
        if self.started {
            return events;
        }
        self.started = true;
        self.limits = *limits;
        self.fetcher.set_max_bytes(limits.max_bytes);
        self.fetcher.set_timeout(limits.stall_ms);
        self.results = vec![PictureResult::default(); pictures.len()];
        self.urls = vec![None; pictures.len()];
        self.done = vec![false; pictures.len()];
        self.total = pictures.len();
        self.pending = self.total;
        let mut fetch: Vec<Url> = Vec::new();
        // Pictures that may still be saved (the count limit is checked on arrival too).
        let mut planned = 0;
        for (i, picture) in pictures.iter().enumerate() {
            if brulion_qt::starts_with_ignoring_case(&picture.source, "data:") {
                let data = decode_data_picture(&picture.source, limits.max_bytes);
                let format = sniff_format(&data);
                let result = if data.is_empty() {
                    PictureResult::failed("bad_data")
                } else if format.is_empty() {
                    PictureResult::failed("not_picture")
                } else if planned >= limits.max_count {
                    PictureResult::failed("too_many")
                } else if self.total_bytes + data.len() as i64 > limits.max_total_bytes {
                    PictureResult::failed("total_size")
                } else {
                    planned += 1;
                    PictureResult {
                        data,
                        format: format.to_owned(),
                        error: String::new(),
                    }
                };
                self.settle(i, result, &mut events);
                continue;
            }
            let Some(url) = web_url(&picture.source).filter(Url::is_valid) else {
                self.settle(i, PictureResult::failed("network"), &mut events);
                continue;
            };
            if !limits.private_hosts && (self.is_private)(&url.host()) {
                self.settle(i, PictureResult::failed("private_host"), &mut events);
                continue;
            }
            if planned >= limits.max_count {
                self.settle(i, PictureResult::failed("too_many"), &mut events);
                continue;
            }
            planned += 1;
            self.urls[i] = Some(url.clone());
            if !fetch.contains(&url) {
                fetch.push(url);
            }
        }
        if fetch.is_empty() {
            // `Finished` from the host's loop, as after a download.
            self.posted = true;
            return events;
        }
        self.deadline = true;
        for url in &fetch {
            for event in self.fetcher.fetch(http, url) {
                self.on_fetch_events(vec![event], &mut events);
            }
        }
        events
    }
}

/// The bytes of a data: picture URL (base64 or percent-encoded), or empty when it is malformed or
/// larger than `max_bytes`.
pub fn decode_data_picture(url: &str, max_bytes: i64) -> Vec<u8> {
    if !brulion_qt::starts_with_ignoring_case(url, "data:") {
        return Vec::new();
    }
    let Some(comma) = url.find(',') else {
        return Vec::new();
    };
    if comma < 5 || !url.is_char_boundary(5) {
        return Vec::new();
    }
    let header = &url[5..comma];
    let payload = &url[comma + 1..];
    let is_base64 = brulion_qt::ends_with_ignoring_case(header, ";base64");
    // A base64 payload of n characters holds at most 3n/4 bytes: refuse before decoding.
    let size = utf16_len(payload) as i64;
    if (if is_base64 { size / 4 * 3 } else { size }) > max_bytes + 3 {
        return Vec::new();
    }
    let bytes = if is_base64 {
        let mut ascii = to_latin1(payload);
        ascii.retain(|&c| !matches!(c, b' ' | b'\n' | b'\r' | b'\t'));
        match base64::decode_strict(&ascii) {
            Some(decoded) => decoded,
            None => return Vec::new(),
        }
    } else {
        from_percent_encoding(payload.as_bytes())
    };
    if bytes.len() as i64 > max_bytes {
        Vec::new()
    } else {
        bytes
    }
}

/// The file name a saved picture gets: `attachment_name` for an address, "<stem> <n>.<ext>" for a
/// data: picture ("Artykuł 3.png").
pub fn picture_file_name(picture: &ClipPicture, format: &str, stem: &str, number: usize) -> String {
    if !brulion_qt::starts_with_ignoring_case(&picture.source, "data:") {
        return attachment_name(&Url::new(&picture.source), format);
    }
    let base = sanitize_file_name(left(stem, 80));
    format!("{base} {number}{}", extension_of(format))
}
