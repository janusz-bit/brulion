//! ICS subscriptions (docs/UI.md "Calendars"): a calendar's address as people paste it (http(s),
//! webcal://, webcals://), fetched read-only with conditional requests (If-None-Match /
//! If-Modified-Since: an unchanged feed answers 304 and costs nothing), redirects followed by hand
//! (never from https down to http; no credentials ever travel), a size limit and a check that the
//! answer is a calendar (an HTML error page is none) (`feed.h`, `feed.cpp`).
//!
//! Single-threaded (R7): the callbacks run on the host's thread; the Qt `FeedHttpTransport`
//! (`QNetworkAccessManager`) stays with the host.

use std::cell::Cell;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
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
    /// The browser refused the answer: no status at all, typically CORS (docs/WASM.md
    /// "Browser Capabilities & Limitations").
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
        let allow_loopback = is_loopback_host(&url.host());
        step(
            Rc::clone(&self.inner),
            url.clone(),
            etag.to_owned(),
            last_modified.to_owned(),
            0,
            allow_loopback,
            Box::new(done),
        );
    }
}

fn is_public_ipv4(v4: u32) -> bool {
    let top = v4 >> 24;
    let top16 = v4 >> 16;
    let top24 = v4 >> 8;
    // 0.0.0.0/8, 10.0.0.0/8, 127.0.0.0/8
    if top == 0 || top == 10 || top == 127 {
        return false;
    }
    // 100.64.0.0/10 (CGNAT / Tailscale)
    if (v4 & 0xffc0_0000) == 0x6440_0000 {
        return false;
    }
    // 169.254.0.0/16 (link-local / cloud metadata), 192.168.0.0/16 (private)
    if top16 == 0xa9fe || top16 == 0xc0a8 {
        return false;
    }
    // 172.16.0.0/12 (private)
    if (v4 & 0xfff0_0000) == 0xac10_0000 {
        return false;
    }
    // 192.0.0.0/24, 192.0.2.0/24, 198.51.100.0/24, 203.0.113.0/24
    if matches!(top24, 0xc00000 | 0xc00002 | 0xc63364 | 0xcb0071) {
        return false;
    }
    // 198.18.0.0/15 (benchmarking)
    if (v4 & 0xfffe_0000) == 0xc612_0000 {
        return false;
    }
    // 224.0.0.0/4 (multicast) and 240.0.0.0/4 (reserved / broadcast)
    if top >= 224 {
        return false;
    }
    true
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    let b = ip.octets();
    // IPv4-mapped ::ffff:0:0/96
    if b[..10] == [0; 10] && b[10] == 0xff && b[11] == 0xff {
        return is_public_ipv4(u32::from_be_bytes([b[12], b[13], b[14], b[15]]));
    }
    // Unspecified ::, loopback ::1, deprecated IPv4-compatible ::/96
    if b[..12] == [0; 12] {
        return false;
    }
    // NAT64 64:ff9b::/96 and 64:ff9b:1::/48
    if b[..12] == [0, 0x64, 0xff, 0x9b, 0, 0, 0, 0, 0, 0, 0, 0]
        || b[..6] == [0, 0x64, 0xff, 0x9b, 0, 1]
    {
        return false;
    }
    // Discard 100::/64
    if b[..8] == [1, 0, 0, 0, 0, 0, 0, 0] {
        return false;
    }
    // Documentation 2001:db8::/32
    if b[..4] == [0x20, 0x01, 0x0d, 0xb8] {
        return false;
    }
    // 6to4 2002::/16
    if b[..2] == [0x20, 0x02] {
        return false;
    }
    // ULA fc00::/7
    if (b[0] & 0xfe) == 0xfc {
        return false;
    }
    // Link-local fe80::/10 and site-local fec0::/10
    if b[0] == 0xfe && (b[1] & 0x80) == 0x80 {
        return false;
    }
    // Multicast ff00::/8
    if b[0] == 0xff {
        return false;
    }
    true
}

fn normalize_host(host: &str) -> String {
    let trimmed = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.');
    // Strip any IPv6 zone identifier (%eth0 / %25eth0).
    let no_zone = trimmed.split('%').next().unwrap_or(trimmed);
    no_zone.to_ascii_lowercase()
}

fn parse_numeric_ipv4_part(part: &str) -> Option<u32> {
    if part.is_empty() {
        return None;
    }
    if let Some(hex) = part.strip_prefix("0x").or_else(|| part.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok()
    } else if part.starts_with('0') && part.len() > 1 {
        u32::from_str_radix(part, 8).ok()
    } else {
        part.parse::<u32>().ok()
    }
}

fn parse_ip_host(normalized_host: &str) -> Option<IpAddr> {
    if let Ok(ip) = normalized_host.parse::<IpAddr>() {
        return Some(ip);
    }
    // Legacy BSD/WHATWG shorthand IPv4 literals (e.g. `2130706433`, `0x7f000001`, `127.1`, `0177.0.0.1`).
    let parts: Vec<&str> = normalized_host.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    let nums: Vec<u32> = parts
        .iter()
        .map(|p| parse_numeric_ipv4_part(p))
        .collect::<Option<Vec<_>>>()?;
    let v4 = match nums.as_slice() {
        [a] => *a,
        [a, b] if *a <= 0xff && *b <= 0x00ff_ffff => (*a << 24) | *b,
        [a, b, c] if *a <= 0xff && *b <= 0xff && *c <= 0xffff => (*a << 24) | (*b << 16) | *c,
        [a, b, c, d] if *a <= 0xff && *b <= 0xff && *c <= 0xff && *d <= 0xff => {
            (*a << 24) | (*b << 16) | (*c << 8) | *d
        }
        _ => return None,
    };
    Some(IpAddr::V4(Ipv4Addr::from(v4)))
}

fn is_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return true;
            }
            let b = v6.octets();
            b[..10] == [0; 10]
                && b[10] == 0xff
                && b[11] == 0xff
                && Ipv4Addr::new(b[12], b[13], b[14], b[15]).is_loopback()
        }
    }
}

fn is_loopback_host(host: &str) -> bool {
    let h = normalize_host(host);
    if h == "localhost" || h.ends_with(".localhost") || h == "localhost.localdomain" {
        return true;
    }
    parse_ip_host(&h).is_some_and(is_loopback_ip)
}

fn is_blocked_redirect_host(host: &str, allow_loopback: bool) -> bool {
    let h = normalize_host(host);
    if h.is_empty() {
        return true;
    }
    if is_loopback_host(&h) {
        return !allow_loopback;
    }
    if h == "local"
        || h.ends_with(".local")
        || h == "internal"
        || h.ends_with(".internal")
        || h == "metadata.goog"
        || h.ends_with(".metadata.goog")
    {
        return true;
    }
    if let Some(ip) = parse_ip_host(&h) {
        return !match ip {
            IpAddr::V4(v4) => is_public_ipv4(u32::from(v4)),
            IpAddr::V6(v6) => is_public_ipv6(v6),
        };
    }
    false
}

fn step(
    inner: Rc<FeedInner>,
    url: Url,
    etag: String,
    last_modified: String,
    redirects: i32,
    allow_loopback: bool,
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
                    || is_blocked_redirect_host(&target.host(), allow_loopback)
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
                step(
                    inner2,
                    next,
                    etag,
                    last_modified,
                    redirects + 1,
                    allow_loopback,
                    done,
                );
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
