//! ICS subscriptions (docs/UI.md "Calendars"): a calendar's address as people paste it (http(s),
//! webcal://, webcals://), fetched read-only with conditional requests (If-None-Match /
//! If-Modified-Since: an unchanged feed answers 304 and costs nothing), redirects followed by hand
//! (never from https down to http; no credentials ever travel), a size limit and a check that the
//! answer is a calendar (an HTML error page is none) (`feed.h`, `feed.cpp`).
//!
//! Single-threaded (R7): the callbacks run on the host's thread; the Qt `FeedHttpTransport`
//! (`QNetworkAccessManager`) stays with the host.

use std::cell::Cell;
use std::rc::Rc;

use brulion_log::redact;
use brulion_qt::starts_with_ignoring_case;
use brulion_qurl::{ParsingMode, Url};
use brulion_sync::errors::{WebDavError, WebDavErrorCode};
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_tr::tr;

use crate::urls::{resolve, without_user_info};

/// The address a subscription fetches: `webcal://` and `webcals://` become `https://` (Apple's
/// scheme for "subscribe"; a calendar server answers https today), `http` and `https` stay; user
/// info and fragment are dropped (a feed sends no credentials). `Err` (translated under
/// `CalDavMessages`) for anything else: no host, another scheme, spaces.
pub fn feed_url(typed: &str) -> Result<Url, String> {
    let text = typed.trim();
    if text.is_empty() {
        return Err(tr!("CalDavMessages", "Enter the address of the calendar."));
    }
    if text.contains([' ', '\n', '\t']) {
        return Err(tr!("CalDavMessages", "A calendar address has no spaces."));
    }
    let normalized = if starts_with_ignoring_case(text, "webcals://") {
        format!("https://{}", &text[10..])
    } else if starts_with_ignoring_case(text, "webcal://") {
        format!("https://{}", &text[9..])
    } else if !text.contains("://") {
        format!("https://{text}")
    } else {
        text.to_owned()
    };
    let mut url = Url::parse(&normalized, ParsingMode::Strict);
    if !url.is_valid() {
        url = Url::parse(&normalized, ParsingMode::Tolerant);
    }
    let scheme = url.scheme();
    if !url.is_valid() || (scheme != "https" && scheme != "http") {
        return Err(tr!(
            "CalDavMessages",
            "Use an address that starts with https://, http:// or webcal://."
        ));
    }
    if url.host().is_empty() {
        return Err(tr!("CalDavMessages", "The address names no server."));
    }
    Ok(without_user_info(&url, true))
}

/// Does `data` look like iCalendar (`BEGIN:VCALENDAR` after a BOM and blank lines)?
pub fn looks_like_calendar(data: &[u8]) -> bool {
    let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    let i = data
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
        .unwrap_or(data.len());
    let rest = &data[i..];
    rest.len() >= 15 && rest[..15].eq_ignore_ascii_case(b"BEGIN:VCALENDAR")
}

/// What one fetch brought.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedResult {
    /// 304: the cached copy is current.
    pub not_modified: bool,
    /// The calendar (200).
    pub data: Vec<u8>,
    /// The answer's ETag as sent ("" none).
    pub etag: String,
    /// Its Last-Modified as sent.
    pub last_modified: String,
    /// Where it came from after redirects.
    pub url: Url,
    /// Failures: network, timeout, auth (a private feed), not found, parse.
    pub error: WebDavError,
    /// The browser refused the answer: no status at all, typically CORS (docs/WEB.md "Calendars
    /// in the browser").
    pub maybe_cors: bool,
}

impl Default for FeedResult {
    fn default() -> Self {
        FeedResult {
            not_modified: false,
            data: Vec::new(),
            etag: String::new(),
            last_modified: String::new(),
            url: Url::new(""),
            error: WebDavError::default(),
            maybe_cors: false,
        }
    }
}

impl FeedResult {
    pub fn ok(&self) -> bool {
        !self.error.is_error()
    }
}

pub const DEFAULT_MAX_BYTES: i64 = 16 * 1024 * 1024;
pub const DEFAULT_TIMEOUT_MS: i32 = 60_000;
pub const MAX_REDIRECTS: i32 = 5;

struct FeedInner {
    transport: Rc<dyn HttpTransport>,
    max_bytes: Cell<i64>,
    timeout_ms: Cell<i32>,
    browser: Cell<bool>,
}

/// Fetches subscriptions through an [`HttpTransport`]. One fetch at a time per call; callbacks
/// come from the event loop.
#[derive(Clone)]
pub struct FeedFetcher {
    inner: Rc<FeedInner>,
}

impl std::fmt::Debug for FeedFetcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FeedFetcher")
            .field("max_bytes", &self.inner.max_bytes.get())
            .field("timeout_ms", &self.inner.timeout_ms.get())
            .field("browser", &self.inner.browser.get())
            .finish_non_exhaustive()
    }
}

impl FeedFetcher {
    pub fn new(transport: Rc<dyn HttpTransport>) -> FeedFetcher {
        FeedFetcher {
            inner: Rc::new(FeedInner {
                transport,
                max_bytes: Cell::new(DEFAULT_MAX_BYTES),
                timeout_ms: Cell::new(DEFAULT_TIMEOUT_MS),
                browser: Cell::new(false),
            }),
        }
    }

    /// The largest feed accepted (default 16 MB): a larger answer fails with `Oversized`.
    pub fn set_max_bytes(&self, bytes: i64) {
        self.inner.max_bytes.set(bytes);
    }

    pub fn set_timeout(&self, msec: i32) {
        self.inner.timeout_ms.set(msec);
    }

    /// In the browser the page cannot set a User-Agent (the browser sends its own).
    pub fn set_browser(&self, browser: bool) {
        self.inner.browser.set(browser);
    }

    /// GET `url` (already a [`feed_url`]); `etag` / `last_modified`: the cached copy's validators
    /// ("" none).
    pub fn fetch(
        &self,
        url: &Url,
        etag: &str,
        last_modified: &str,
        done: impl FnOnce(FeedResult) + 'static,
    ) {
        step(
            Rc::clone(&self.inner),
            url.clone(),
            etag.to_owned(),
            last_modified.to_owned(),
            0,
            Box::new(done),
        );
    }
}

fn step(
    inner: Rc<FeedInner>,
    url: Url,
    etag: String,
    last_modified: String,
    redirects: i32,
    done: Box<dyn FnOnce(FeedResult)>,
) {
    let max_bytes = inner.max_bytes.get();
    let browser = inner.browser.get();
    let mut request = TransportRequest::new("GET", &url.to_encoded());
    request.timeout_ms = inner.timeout_ms.get();
    request.timeout_while_idle = true;
    request.max_body_bytes = max_bytes;
    request
        .headers
        .push(("Accept".to_owned(), "text/calendar, */*;q=0.5".to_owned()));
    if !browser {
        request
            .headers
            .push(("User-Agent".to_owned(), "Brulion".to_owned()));
    }
    if !etag.is_empty() {
        request
            .headers
            .push(("If-None-Match".to_owned(), etag.clone()));
    }
    if !last_modified.is_empty() {
        request
            .headers
            .push(("If-Modified-Since".to_owned(), last_modified.clone()));
    }
    let shown = url.to_string_removing(true, true, false);
    let inner2 = Rc::clone(&inner);
    inner.transport.send(
        request,
        Box::new(move |response: TransportResponse| {
            let mut result = FeedResult {
                url: url.clone(),
                ..FeedResult::default()
            };
            if response.too_large {
                result.error = WebDavError::make(
                    WebDavErrorCode::Oversized,
                    format!("The calendar is larger than {max_bytes} bytes"),
                    shown,
                );
                done(result);
                return;
            }
            if response.status == 0 {
                let code = if response.timed_out {
                    WebDavErrorCode::Timeout
                } else {
                    WebDavErrorCode::Network
                };
                result.error = WebDavError::make(code, redact(&response.network_error), shown);
                result.maybe_cors = browser && !response.timed_out;
                done(result);
                return;
            }
            if (300..400).contains(&response.status) && response.status != 304 {
                let location = response.header("location");
                let target = if location.is_empty() {
                    Url::new("")
                } else {
                    resolve(&url, &location)
                };
                let downgrade = url.scheme() == "https" && target.scheme() != "https";
                if !target.is_valid()
                    || target.host().is_empty()
                    || downgrade
                    || redirects >= MAX_REDIRECTS
                    || (target.scheme() != "https" && target.scheme() != "http")
                {
                    result.error = WebDavError::make(
                        WebDavErrorCode::Http,
                        format!(
                            "Refused a redirect to {}",
                            target.to_string_removing(true, false, false)
                        ),
                        shown,
                    );
                    result.error.status = response.status;
                    done(result);
                    return;
                }
                let next = without_user_info(&target, false);
                step(inner2, next, etag, last_modified, redirects + 1, done);
                return;
            }
            if response.status == 304 {
                result.not_modified = true;
                result.etag = response.header("etag");
                result.last_modified = response.header("last-modified");
                if result.etag.is_empty() {
                    result.etag = etag;
                }
                if result.last_modified.is_empty() {
                    result.last_modified = last_modified;
                }
                done(result);
                return;
            }
            if !(200..300).contains(&response.status) {
                result.error = WebDavError::from_status(
                    response.status,
                    format!("GET answered {}", response.status),
                    shown,
                );
                done(result);
                return;
            }
            if !looks_like_calendar(&response.body) {
                result.error = WebDavError::make(
                    WebDavErrorCode::Parse,
                    format!(
                        "The answer is no calendar ({})",
                        response.header("content-type")
                    ),
                    shown,
                );
                done(result);
                return;
            }
            result.etag = response.header("etag");
            result.last_modified = response.header("last-modified");
            result.data = response.body;
            done(result);
        }),
    );
}
