//! SSRF-guarded OpenGraph / oEmbed link preview fetcher over [`PictureHttp`].
//!
//! Enforces:
//! * `http://` and `https://` ONLY, rejecting userinfo credentials and private/loopback/RFC1918/
//!   link-local/ULA/CGNAT/local-DNS hosts on the initial URL, every redirect hop (up to
//!   [`MAX_REDIRECTS`]), and every discovered oEmbed endpoint or thumbnail URL.
//! * Zero `Cookie`, `Referer`, or `Authorization` headers.
//! * Strict HTML and oEmbed JSON byte caps (announced via `Content-Length`, incremental via
//!   `on_progress`, and final body length).
//! * Strict `Content-Type` validation (`text/html`, `application/xhtml+xml` for pages;
//!   `application/json`, `application/json+oembed` for oEmbed endpoints).

use std::collections::{HashMap, VecDeque};

use brulion_qurl::Url;

use crate::fetcher::{
    Finished, MAX_PARALLEL, MAX_REDIRECTS, NetworkError, PictureHttp, PictureRequest,
};
use crate::link_preview::parser::{
    is_html_content_type, is_json_content_type, parse_html_link_preview_detailed,
    parse_oembed_json_with,
};
use crate::link_preview::{LinkPreview, is_valid_public_url, validate_public_preview_url_with};
use crate::picture::{is_private_host, redirect_allowed};

/// Default maximum HTML document size accepted for link preview parsing (512 KiB).
pub const DEFAULT_MAX_HTML_BYTES: i64 = 512 * 1024;
/// Default maximum oEmbed JSON response size accepted (64 KiB).
pub const DEFAULT_MAX_OEMBED_BYTES: i64 = 64 * 1024;
/// Default per-request stall timeout for link preview fetches (15 s).
pub const DEFAULT_PREVIEW_TIMEOUT_MS: i64 = 15 * 1000;

/// Why a link preview fetch failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkPreviewError {
    /// Non-http(s) scheme, malformed URL, userinfo credentials, or private/loopback initial host.
    InvalidUrl,
    /// No connection, DNS, TLS, or transport failure.
    Network,
    /// A redirect was refused (private host, https->http downgrade, non-http(s), userinfo) or
    /// exceeded [`MAX_REDIRECTS`].
    Redirect,
    /// No progress for the timeout.
    Timeout,
    /// The server answered with a non-2xx HTTP status.
    Http,
    /// Announced or received body exceeded the HTML or oEmbed byte cap.
    TooLarge,
    /// `Content-Type` was not an accepted HTML or JSON media type.
    UnsupportedContentType,
    /// Response succeeded but yielded no preview metadata.
    NoMetadata,
}

/// Short English diagnostic label for [`LinkPreviewError`].
pub fn link_preview_error_name(error: LinkPreviewError) -> &'static str {
    match error {
        LinkPreviewError::InvalidUrl => "invalid or private URL",
        LinkPreviewError::Network => "network error",
        LinkPreviewError::Redirect => "redirect refused",
        LinkPreviewError::Timeout => "timed out",
        LinkPreviewError::Http => "HTTP error",
        LinkPreviewError::TooLarge => "too large",
        LinkPreviewError::UnsupportedContentType => "unsupported content type",
        LinkPreviewError::NoMetadata => "no preview metadata",
    }
}

/// Outcome of a link preview fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkPreviewEvent {
    Fetched {
        url: Url,
        preview: LinkPreview,
    },
    Failed {
        url: Url,
        error: LinkPreviewError,
        detail: String,
    },
}

#[derive(Debug, Clone)]
enum InFlightPhase {
    Html,
    OEmbed {
        html_preview: LinkPreview,
        title_is_fallback: bool,
    },
}

#[derive(Debug, Clone)]
struct RunningRequest {
    /// Original URL requested by the caller (used for event reporting, deduplication, and cancel).
    requested_url: Url,
    /// Current hop URL (updated on every allowed redirect; used for relative URL resolution and
    /// subsequent redirect checks).
    current_url: Url,
    redirects_followed: u32,
    phase: InFlightPhase,
}

/// State-machine fetcher for SSRF-guarded link previews over [`PictureHttp`].
#[derive(Debug)]
pub struct LinkPreviewFetcher {
    queue: VecDeque<Url>,
    running: HashMap<u64, RunningRequest>,
    aborted: HashMap<u64, (LinkPreviewError, String)>,
    max_html_bytes: i64,
    max_oembed_bytes: i64,
    timeout_ms: i64,
    fetch_oembed: bool,
    is_private: fn(&str) -> bool,
}

impl Default for LinkPreviewFetcher {
    fn default() -> Self {
        Self {
            queue: VecDeque::new(),
            running: HashMap::new(),
            aborted: HashMap::new(),
            max_html_bytes: DEFAULT_MAX_HTML_BYTES,
            max_oembed_bytes: DEFAULT_MAX_OEMBED_BYTES,
            timeout_ms: DEFAULT_PREVIEW_TIMEOUT_MS,
            fetch_oembed: true,
            is_private: is_private_host,
        }
    }
}

impl LinkPreviewFetcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_max_html_bytes(&mut self, bytes: i64) {
        self.max_html_bytes = bytes.max(0);
    }

    pub fn max_html_bytes(&self) -> i64 {
        self.max_html_bytes
    }

    pub fn set_max_oembed_bytes(&mut self, bytes: i64) {
        self.max_oembed_bytes = bytes.max(0);
    }

    pub fn max_oembed_bytes(&self) -> i64 {
        self.max_oembed_bytes
    }

    pub fn set_timeout(&mut self, ms: i64) {
        self.timeout_ms = ms;
    }

    /// Enables or disables automatic follow-up fetches of discovered public oEmbed JSON endpoints
    /// (enabled by default).
    pub fn set_fetch_oembed(&mut self, enabled: bool) {
        self.fetch_oembed = enabled;
    }

    /// Overrides the private-host predicate (tests only; defaults to [`is_private_host`]).
    pub fn set_private_host_check(&mut self, check: fn(&str) -> bool) {
        self.is_private = check;
    }

    /// Enqueues a link preview fetch for `url`.
    ///
    /// Immediately rejects non-`http(s)` schemes, userinfo credentials, malformed URLs, and
    /// private/loopback/RFC1918/link-local/CGNAT hosts without starting any network request.
    pub fn fetch(&mut self, http: &mut dyn PictureHttp, url: &Url) -> Vec<LinkPreviewEvent> {
        if self.is_fetching(url) {
            return Vec::new();
        }
        if !is_valid_public_url(url, &self.is_private) {
            return vec![LinkPreviewEvent::Failed {
                url: url.clone(),
                error: LinkPreviewError::InvalidUrl,
                detail: "URL must be a public http(s) address without credentials".into(),
            }];
        }
        self.queue.push_back(url.clone());
        self.start_next(http);
        Vec::new()
    }

    /// Returns `true` if `url` is queued or currently in flight (HTML or oEmbed follow-up).
    pub fn is_fetching(&self, url: &Url) -> bool {
        self.queue.contains(url) || self.running.values().any(|req| req.requested_url == *url)
    }

    /// Cancels queued or running fetches matching `urls` without emitting events for them.
    pub fn cancel(&mut self, http: &mut dyn PictureHttp, urls: &[Url]) {
        if urls.is_empty() {
            return;
        }
        self.queue.retain(|u| !urls.contains(u));
        let mut ids: Vec<u64> = self
            .running
            .iter()
            .filter(|(_, r)| urls.contains(&r.requested_url))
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

    /// Aborts all queued and running fetches without emitting events.
    pub fn cancel_all(&mut self, http: &mut dyn PictureHttp) {
        self.queue.clear();
        let urls: Vec<Url> = self
            .running
            .values()
            .map(|r| r.requested_url.clone())
            .collect();
        self.cancel(http, &urls);
    }

    fn start_html_request(&mut self, http: &mut dyn PictureHttp, url: Url) {
        let request = PictureRequest {
            url: url.clone(),
            headers: vec![
                ("Accept", "text/html,application/xhtml+xml;q=0.9,*/*;q=0.1"),
                ("User-Agent", "Mozilla/5.0"),
                ("Accept-Language", "*"),
            ],
            max_redirects: MAX_REDIRECTS,
            timeout_ms: self.timeout_ms,
        };
        let id = http.start(&request);
        self.running.insert(
            id,
            RunningRequest {
                requested_url: url.clone(),
                current_url: url,
                redirects_followed: 0,
                phase: InFlightPhase::Html,
            },
        );
    }

    fn start_oembed_request(
        &mut self,
        http: &mut dyn PictureHttp,
        requested_url: Url,
        oembed_url: Url,
        html_preview: LinkPreview,
        title_is_fallback: bool,
    ) {
        let request = PictureRequest {
            url: oembed_url.clone(),
            headers: vec![
                ("Accept", "application/json,application/json+oembed;q=0.9"),
                ("User-Agent", "Mozilla/5.0"),
                ("Accept-Language", "*"),
            ],
            max_redirects: MAX_REDIRECTS,
            timeout_ms: self.timeout_ms,
        };
        let id = http.start(&request);
        self.running.insert(
            id,
            RunningRequest {
                requested_url,
                current_url: oembed_url,
                redirects_followed: 0,
                phase: InFlightPhase::OEmbed {
                    html_preview,
                    title_is_fallback,
                },
            },
        );
    }

    fn start_next(&mut self, http: &mut dyn PictureHttp) {
        while self.running.len() < MAX_PARALLEL {
            let Some(url) = self.queue.pop_front() else {
                break;
            };
            self.start_html_request(http, url);
        }
    }

    fn cap_for(&self, id: u64) -> Option<i64> {
        let req = self.running.get(&id)?;
        Some(match req.phase {
            InFlightPhase::Html => self.max_html_bytes,
            InFlightPhase::OEmbed { .. } => self.max_oembed_bytes,
        })
    }

    fn abort_with(
        &mut self,
        http: &mut dyn PictureHttp,
        id: u64,
        error: LinkPreviewError,
        detail: String,
    ) {
        if !self.running.contains_key(&id) || self.aborted.contains_key(&id) {
            return;
        }
        self.aborted.insert(id, (error, detail));
        http.abort(id);
    }

    /// Validates a redirect hop for request `id`.
    ///
    /// Enforces [`MAX_REDIRECTS`], public `http(s)` scheme without credentials, no `https -> http`
    /// downgrade, and `!is_private_host` via [`redirect_allowed`].
    pub fn on_redirected(&mut self, http: &mut dyn PictureHttp, id: u64, target: &Url) -> bool {
        let Some(req) = self.running.get(&id) else {
            return false;
        };
        if req.redirects_followed >= MAX_REDIRECTS {
            self.abort_with(
                http,
                id,
                LinkPreviewError::Redirect,
                "too many redirects".into(),
            );
            return false;
        }
        let current_url = req.current_url.clone();
        let allowed = is_valid_public_url(target, &self.is_private)
            && redirect_allowed(&current_url, target, &self.is_private);
        if allowed {
            if let Some(entry) = self.running.get_mut(&id) {
                entry.redirects_followed += 1;
                entry.current_url = target.clone();
            }
            return true;
        }
        let detail = format!("redirect to {} refused", target.to_display_string());
        self.abort_with(http, id, LinkPreviewError::Redirect, detail);
        false
    }

    /// Reports an announced `Content-Length` header (`-1` when absent).
    pub fn on_content_length(&mut self, http: &mut dyn PictureHttp, id: u64, length: i64) {
        if let Some(cap) = self.cap_for(id)
            && length > cap
        {
            self.abort_with(http, id, LinkPreviewError::TooLarge, cap.to_string());
        }
    }

    /// Reports cumulative bytes received so far.
    pub fn on_progress(&mut self, http: &mut dyn PictureHttp, id: u64, received: i64) {
        if let Some(cap) = self.cap_for(id)
            && received > cap
        {
            self.abort_with(http, id, LinkPreviewError::TooLarge, cap.to_string());
        }
    }

    /// Handles completion of request `id` and starts queued requests if slots freed.
    pub fn on_finished(
        &mut self,
        http: &mut dyn PictureHttp,
        id: u64,
        reply: Finished,
    ) -> Vec<LinkPreviewEvent> {
        let Some(req) = self.running.remove(&id) else {
            return Vec::new();
        };
        let aborted = self.aborted.remove(&id);

        match req.phase {
            InFlightPhase::Html => {
                let err = self.classify_transport_error(aborted, &reply, self.max_html_bytes);
                let event = if let Some((error, detail)) = err {
                    Some(LinkPreviewEvent::Failed {
                        url: req.requested_url,
                        error,
                        detail,
                    })
                } else if !is_html_content_type(&reply.content_type) {
                    Some(LinkPreviewEvent::Failed {
                        url: req.requested_url,
                        error: LinkPreviewError::UnsupportedContentType,
                        detail: reply.content_type,
                    })
                } else {
                    let parsed = parse_html_link_preview_detailed(
                        &req.current_url,
                        &reply.data,
                        &self.is_private,
                    );
                    if self.fetch_oembed
                        && let Some(oembed_raw) = parsed.preview.oembed_url.as_deref()
                        && let Some(oembed_url) =
                            validate_public_preview_url_with(oembed_raw, &self.is_private)
                        && redirect_allowed(&req.current_url, &oembed_url, &self.is_private)
                    {
                        self.start_oembed_request(
                            http,
                            req.requested_url,
                            oembed_url,
                            parsed.preview,
                            parsed.title_is_fallback,
                        );
                        None
                    } else if parsed.preview.is_empty() {
                        Some(LinkPreviewEvent::Failed {
                            url: req.requested_url,
                            error: LinkPreviewError::NoMetadata,
                            detail: "no OpenGraph, Twitter Card, or title metadata found".into(),
                        })
                    } else {
                        Some(LinkPreviewEvent::Fetched {
                            url: req.requested_url,
                            preview: parsed.preview,
                        })
                    }
                };
                self.start_next(http);
                event.into_iter().collect()
            }
            InFlightPhase::OEmbed {
                mut html_preview,
                title_is_fallback,
            } => {
                let err = self.classify_transport_error(aborted, &reply, self.max_oembed_bytes);
                let oembed_result = if let Some(e) = err {
                    Err(e)
                } else if !is_json_content_type(&reply.content_type) {
                    Err((LinkPreviewError::UnsupportedContentType, reply.content_type))
                } else {
                    match parse_oembed_json_with(&req.current_url, &reply.data, &self.is_private) {
                        Some(meta) => Ok(meta),
                        None => Err((
                            LinkPreviewError::NoMetadata,
                            "invalid or empty oEmbed JSON".into(),
                        )),
                    }
                };

                let event = match oembed_result {
                    Ok(meta) => {
                        html_preview.apply_oembed(&meta, title_is_fallback);
                        LinkPreviewEvent::Fetched {
                            url: req.requested_url,
                            preview: html_preview,
                        }
                    }
                    Err((error, detail)) => {
                        // Drop the failed/hostile oEmbed endpoint from the returned card; keep
                        // any safe HTML preview metadata already extracted.
                        html_preview.oembed_url = None;
                        if html_preview.is_empty() {
                            LinkPreviewEvent::Failed {
                                url: req.requested_url,
                                error,
                                detail,
                            }
                        } else {
                            LinkPreviewEvent::Fetched {
                                url: req.requested_url,
                                preview: html_preview,
                            }
                        }
                    }
                };
                self.start_next(http);
                vec![event]
            }
        }
    }

    fn classify_transport_error(
        &self,
        aborted: Option<(LinkPreviewError, String)>,
        reply: &Finished,
        max_bytes: i64,
    ) -> Option<(LinkPreviewError, String)> {
        if let Some(reason) = aborted {
            return Some(reason);
        }
        if matches!(
            reply.error,
            NetworkError::Timeout | NetworkError::OperationCanceled
        ) {
            return Some((LinkPreviewError::Timeout, reply.error_string.clone()));
        }
        if matches!(
            reply.error,
            NetworkError::InsecureRedirect | NetworkError::TooManyRedirects
        ) {
            return Some((LinkPreviewError::Redirect, reply.error_string.clone()));
        }
        if reply.status > 0 && !(200..300).contains(&reply.status) {
            return Some((LinkPreviewError::Http, reply.status.to_string()));
        }
        if reply.error != NetworkError::None {
            return Some((LinkPreviewError::Network, reply.error_string.clone()));
        }
        if reply.data.len() as i64 > max_bytes {
            return Some((LinkPreviewError::TooLarge, max_bytes.to_string()));
        }
        None
    }
}
