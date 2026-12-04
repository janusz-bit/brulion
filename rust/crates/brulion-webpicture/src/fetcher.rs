//! Downloads pictures from the internet for the editor (`webpicture/picturefetcher.h`) — the
//! rules, with the network lent by the host ([`PictureHttp`], R7): only http(s); redirects
//! followed at most 5 times and each checked ([`redirect_allowed`]); no cookies, no referrer; at
//! most a size (also when the server announces more, aborted at once); a stall fails; the bytes
//! must be a picture by their signature. One request per URL at a time, at most
//! [`MAX_PARALLEL`] at once, the rest queued.
//!
//! The host starts and aborts requests when the fetcher asks ([`PictureHttp`]) and reports what
//! its network says ([`PictureFetcher::on_redirected`], [`PictureFetcher::on_content_length`],
//! [`PictureFetcher::on_progress`], [`PictureFetcher::on_finished`] — also after an abort the
//! fetcher asked for, as `QNetworkReply` does); the outcomes come back as [`FetchEvent`]s.

use std::collections::{HashMap, VecDeque};

use crate::picture::{MAX_BYTES, TIMEOUT_MS, is_private_host, redirect_allowed, sniff_format};
use brulion_qurl::Url;

/// Requests at once.
pub const MAX_PARALLEL: usize = 4;
/// Redirects followed at most.
pub const MAX_REDIRECTS: u32 = 5;

/// Why a fetch failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FetchError {
    /// No connection, DNS, TLS, refused.
    Network,
    /// A redirect refused or too many: the server did answer.
    Redirect,
    /// No progress for the timeout.
    Timeout,
    /// The server answered with an error status (404, 403, …).
    Http,
    /// More than the size limit.
    TooLarge,
    /// The bytes are no picture.
    NotPicture,
}

/// A short English reason of `error` for the log.
pub fn error_name(error: FetchError) -> &'static str {
    match error {
        FetchError::Network => "network error",
        FetchError::Redirect => "redirect refused",
        FetchError::Timeout => "timed out",
        FetchError::Http => "HTTP error",
        FetchError::TooLarge => "too large",
        FetchError::NotPicture => "not a picture",
    }
}

/// A GET the host sends: no cookies either way, every redirect handed to
/// [`PictureFetcher::on_redirected`] (at most `max_redirects`), `timeout_ms` without progress
/// fails, these headers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PictureRequest {
    pub url: Url,
    pub headers: Vec<(&'static str, &'static str)>,
    pub max_redirects: u32,
    pub timeout_ms: i64,
}

/// What the network reports at a request's end.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Finished {
    pub error: NetworkError,
    /// The HTTP status, 0 none.
    pub status: i32,
    pub data: Vec<u8>,
    /// The `Content-Type` header.
    pub content_type: String,
    /// The network's error text, for the log.
    pub error_string: String,
}

/// The network's error at a request's end (`QNetworkReply::NetworkError`, the ones that tell).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NetworkError {
    #[default]
    None,
    Timeout,
    /// Aborted (by the fetcher, or a transfer timeout Qt reports so).
    OperationCanceled,
    InsecureRedirect,
    TooManyRedirects,
    /// Any other: no connection, DNS, TLS, an HTTP error status.
    Other,
}

/// What a fetch came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchEvent {
    /// `data` is a picture in `format`.
    Fetched {
        url: Url,
        data: Vec<u8>,
        format: &'static str,
    },
    /// `detail`: the HTTP status ("404") or the network's error text, for the log.
    Failed {
        url: Url,
        error: FetchError,
        detail: String,
    },
}

/// The network, lent by the host (`QNetworkAccessManager` today).
pub trait PictureHttp {
    /// Send `request`; the id the host's reports name it by.
    fn start(&mut self, request: &PictureRequest) -> u64;
    /// Abort a request (its end is still reported, unless the fetcher forgot it: a cancel).
    fn abort(&mut self, id: u64);
}

/// The fetcher's queue and the requests running.
#[derive(Debug)]
pub struct PictureFetcher {
    queue: VecDeque<Url>,
    running: HashMap<u64, Url>,
    /// Requests aborted by the fetcher, with what their end reports.
    aborted: HashMap<u64, (FetchError, String)>,
    max_bytes: i64,
    timeout_ms: i64,
    simple_requests: bool,
    is_private: fn(&str) -> bool,
}

impl Default for PictureFetcher {
    fn default() -> Self {
        PictureFetcher {
            queue: VecDeque::new(),
            running: HashMap::new(),
            aborted: HashMap::new(),
            max_bytes: MAX_BYTES,
            timeout_ms: TIMEOUT_MS,
            simple_requests: false,
            is_private: is_private_host,
        }
    }
}

impl PictureFetcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_max_bytes(&mut self, bytes: i64) {
        self.max_bytes = bytes;
    }

    pub fn max_bytes(&self) -> i64 {
        self.max_bytes
    }

    pub fn set_timeout(&mut self, ms: i64) {
        self.timeout_ms = ms;
    }

    /// Requests a web page may send to another site without asking it first (CORS "simple"
    /// requests; the browser build): only the Accept header.
    pub fn set_simple_requests(&mut self, simple: bool) {
        self.simple_requests = simple;
    }

    /// Which hosts are private for the redirect rule (tests; [`is_private_host`] by default).
    pub fn set_private_host_check(&mut self, check: fn(&str) -> bool) {
        self.is_private = check;
    }

    /// Fetch `url` (http(s); any other URL fails at once with `Network` — the host reports it
    /// from its event loop, as the C++ does).
    pub fn fetch(&mut self, http: &mut dyn PictureHttp, url: &Url) -> Vec<FetchEvent> {
        if self.is_fetching(url) {
            return Vec::new();
        }
        let scheme = url.scheme();
        if !url.is_valid() || url.host().is_empty() || (scheme != "http" && scheme != "https") {
            return vec![FetchEvent::Failed {
                url: url.clone(),
                error: FetchError::Network,
                detail: "not an http(s) URL".into(),
            }];
        }
        self.queue.push_back(url.clone());
        self.start_next(http);
        Vec::new()
    }

    /// `url` is being fetched or waits for its turn.
    pub fn is_fetching(&self, url: &Url) -> bool {
        self.queue.contains(url) || self.running.values().any(|u| u == url)
    }

    /// Forget `urls`: taken from the queue or their requests aborted (no event for them); none of
    /// them is started by the places that frees.
    pub fn cancel(&mut self, http: &mut dyn PictureHttp, urls: &[Url]) {
        if urls.is_empty() {
            return;
        }
        self.queue.retain(|u| !urls.contains(u));
        let mut ids: Vec<u64> = self
            .running
            .iter()
            .filter(|(_, u)| urls.contains(u))
            .map(|(&id, _)| id)
            .collect();
        ids.sort_unstable();
        for id in &ids {
            self.running.remove(id);
            self.aborted.remove(id);
            http.abort(*id);
        }
        if !ids.is_empty() {
            self.start_next(http);
        }
    }

    /// Abort everything (no events for the aborted fetches).
    pub fn cancel_all(&mut self, http: &mut dyn PictureHttp) {
        self.queue.clear();
        let urls: Vec<Url> = self.running.values().cloned().collect();
        self.cancel(http, &urls);
    }

    fn start_next(&mut self, http: &mut dyn PictureHttp) {
        while self.running.len() < MAX_PARALLEL {
            let Some(url) = self.queue.pop_front() else {
                break;
            };
            let mut headers = vec![(
                "Accept",
                "image/avif,image/webp,image/png,image/svg+xml,image/*;q=0.8",
            )];
            if !self.simple_requests {
                // A generic agent, no language: a picture tells a server no more than its address.
                headers.push(("User-Agent", "Mozilla/5.0"));
                headers.push(("Accept-Language", "*"));
            }
            let request = PictureRequest {
                url: url.clone(),
                headers,
                max_redirects: MAX_REDIRECTS,
                timeout_ms: self.timeout_ms,
            };
            let id = http.start(&request);
            self.running.insert(id, url);
        }
    }

    fn abort_with(
        &mut self,
        http: &mut dyn PictureHttp,
        id: u64,
        error: FetchError,
        detail: String,
    ) {
        if !self.running.contains_key(&id) || self.aborted.contains_key(&id) {
            return;
        }
        self.aborted.insert(id, (error, detail));
        http.abort(id);
    }

    /// The request `id` is redirected to `target`: true when it may follow, else it is aborted
    /// (its end reports `Redirect`).
    pub fn on_redirected(&mut self, http: &mut dyn PictureHttp, id: u64, target: &Url) -> bool {
        let Some(url) = self.running.get(&id).cloned() else {
            return false;
        };
        if redirect_allowed(&url, target, &self.is_private) {
            return true;
        }
        let detail = format!("redirect to {} refused", target.to_display_string());
        self.abort_with(http, id, FetchError::Redirect, detail);
        false
    }

    /// The server announced `length` bytes (the `Content-Length` header; -1 none).
    pub fn on_content_length(&mut self, http: &mut dyn PictureHttp, id: u64, length: i64) {
        if length > self.max_bytes {
            let detail = self.max_bytes.to_string();
            self.abort_with(http, id, FetchError::TooLarge, detail);
        }
    }

    /// `received` bytes so far.
    pub fn on_progress(&mut self, http: &mut dyn PictureHttp, id: u64, received: i64) {
        if received > self.max_bytes {
            let detail = self.max_bytes.to_string();
            self.abort_with(http, id, FetchError::TooLarge, detail);
        }
    }

    /// The request `id` ended: what it came to (nothing for one cancelled), and the next ones
    /// started.
    pub fn on_finished(
        &mut self,
        http: &mut dyn PictureHttp,
        id: u64,
        reply: Finished,
    ) -> Vec<FetchEvent> {
        let Some(url) = self.running.remove(&id) else {
            return Vec::new(); // cancelled
        };
        let failed = |error, detail: String| FetchEvent::Failed {
            url: url.clone(),
            error,
            detail,
        };
        let event = if let Some((error, detail)) = self.aborted.remove(&id) {
            failed(error, detail)
        } else if matches!(
            reply.error,
            NetworkError::Timeout | NetworkError::OperationCanceled
        ) {
            failed(FetchError::Timeout, reply.error_string)
        } else if matches!(
            reply.error,
            NetworkError::InsecureRedirect | NetworkError::TooManyRedirects
        ) {
            // The status is the last redirect's (301): no error of the server's.
            failed(FetchError::Redirect, reply.error_string)
        } else if reply.status > 0 && !(200..300).contains(&reply.status) {
            failed(FetchError::Http, reply.status.to_string())
        } else if reply.error != NetworkError::None {
            failed(FetchError::Network, reply.error_string)
        } else if reply.data.len() as i64 > self.max_bytes {
            failed(FetchError::TooLarge, self.max_bytes.to_string())
        } else {
            match sniff_format(&reply.data) {
                "" => failed(FetchError::NotPicture, reply.content_type),
                format => FetchEvent::Fetched {
                    url: url.clone(),
                    data: reply.data,
                    format,
                },
            }
        };
        self.start_next(http);
        vec![event]
    }
}
