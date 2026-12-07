//! Requests of the import downloads (`apiclient.h`): one service's HTTP through the host's
//! [`HttpTransport`] with its access token, retries after 429 / 503 / 504 and dropped connections
//! (Retry-After in seconds or as an HTTP date, else 1, 2, 4 … s), only to the service's own hosts
//! over https, and a body size limit. Single-threaded; callbacks never run after
//! [`ApiClient::cancel`] or once the client is dropped.
//!
//! The pauses are the host's ([`PostAfter`]: a task run after some milliseconds from the event
//! loop), the clock for a Retry-After date too ([`NowMs`]).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use brulion_log::ScopedSecret;
use brulion_qt::{IsoDateTime, IsoZone, bytes_to_i32};
use brulion_qurl::Url;
use brulion_sync::Task;
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};

/// Runs a task from the host's event loop after some milliseconds (`QTimer::singleShot`).
pub type PostAfter = Rc<dyn Fn(u64, Task)>;
/// The wall clock, in ms since the epoch (UTC).
pub type NowMs = Rc<dyn Fn() -> i64>;
/// Says whether a URL belongs to a set of hosts.
pub type HostFn = Rc<dyn Fn(&Url) -> bool>;
/// What a request comes to, called exactly once.
pub type Done = Box<dyn FnOnce(TransportResponse)>;

/// What the host lends every download: the network, a timer, the clock.
#[derive(Clone)]
pub struct CloudHost {
    pub transport: Rc<dyn HttpTransport>,
    pub post_after: PostAfter,
    pub now_ms: NowMs,
}

impl std::fmt::Debug for CloudHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CloudHost")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApiLimits {
    pub max_retries: i32,
    pub max_retry_after_seconds: i32,
    pub timeout_ms: i32,
    /// The largest answer accepted (a file, a page of records).
    pub max_body_bytes: i64,
}

impl Default for ApiLimits {
    fn default() -> Self {
        ApiLimits {
            max_retries: 4,
            max_retry_after_seconds: 60,
            timeout_ms: 60_000,
            max_body_bytes: 64 * 1024 * 1024,
        }
    }
}

/// A request of a download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiRequest {
    /// GET when empty.
    pub method: String,
    pub url: Url,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl ApiRequest {
    pub fn get(url: Url) -> ApiRequest {
        ApiRequest {
            method: String::new(),
            url,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    pub fn with_header(mut self, name: &str, value: &str) -> ApiRequest {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }
}

struct ClientState {
    limits: ApiLimits,
    token: String,
    secret: ScopedSecret<'static>,
    allowed: Option<HostFn>,
    authorized: Option<HostFn>,
    unit_ms: i32,
    spacing_ms: i32,
    generation: u32,
}

struct ClientInner {
    host: CloudHost,
    state: RefCell<ClientState>,
}

/// One service's requests.
#[derive(Clone)]
pub struct ApiClient {
    inner: Rc<ClientInner>,
}

impl std::fmt::Debug for ApiClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiClient")
    }
}

impl ApiClient {
    pub fn new(host: CloudHost) -> ApiClient {
        ApiClient {
            inner: Rc::new(ClientInner {
                host,
                state: RefCell::new(ClientState {
                    limits: ApiLimits::default(),
                    token: String::new(),
                    secret: ScopedSecret::new(""),
                    allowed: None,
                    authorized: None,
                    unit_ms: 1000,
                    spacing_ms: 0,
                    generation: 0,
                }),
            }),
        }
    }

    pub fn set_limits(&self, limits: ApiLimits) {
        self.inner.state.borrow_mut().limits = limits;
    }

    pub fn limits(&self) -> ApiLimits {
        self.inner.state.borrow().limits
    }

    /// Length of one second of Retry-After and of spacing in ms (default 1000; tests).
    pub fn set_time_unit_ms(&self, ms: i32) {
        self.inner.state.borrow_mut().unit_ms = ms.max(1);
    }

    pub fn time_unit_ms(&self) -> i32 {
        self.inner.state.borrow().unit_ms
    }

    /// The pause between two requests in "seconds" × 1000 (Airtable allows 5 a second).
    pub fn set_spacing_ms(&self, ms: i32) {
        self.inner.state.borrow_mut().spacing_ms = ms.max(0);
    }

    /// The token sent as "Authorization: Bearer …" to the hosts `authorized` accepts (registered
    /// with `brulion_log`'s redaction while set).
    pub fn set_token(&self, token: &str) {
        let mut st = self.inner.state.borrow_mut();
        st.token = token.to_owned();
        st.secret.reset(token);
    }

    /// Which hosts may be asked at all (https only), and which of them get the token.
    pub fn set_hosts(&self, allowed: HostFn, authorized: HostFn) {
        let mut st = self.inner.state.borrow_mut();
        st.allowed = Some(allowed);
        st.authorized = Some(authorized);
    }

    /// Whether `url` may be asked: valid, https, and one of the hosts set.
    pub fn allowed(&self, url: &Url) -> bool {
        // (The predicate runs outside the borrow: it is the caller's.)
        let allowed = self.inner.state.borrow().allowed.clone();
        url.is_valid() && url.scheme() == "https" && allowed.is_none_or(|f| f(url))
    }

    /// Forget the token and stop: no callback of an earlier request runs.
    pub fn cancel(&self) {
        let mut st = self.inner.state.borrow_mut();
        st.generation = st.generation.wrapping_add(1);
        st.token.clear();
        st.secret.reset("");
    }

    /// Send `request` (GET when no method): a 2xx answer, or the last failed one after the
    /// retries, reaches `done`. A URL the hosts refuse is answered at once with status 0 and
    /// network error "refused".
    pub fn send(&self, mut request: ApiRequest, done: Done) {
        if request.method.is_empty() {
            request.method = "GET".to_owned();
        }
        if !self.allowed(&request.url) {
            done(TransportResponse {
                network_error: "refused".to_owned(),
                ..TransportResponse::default()
            });
            return;
        }
        let (authorized, token, generation, spacing, unit) = {
            let st = self.inner.state.borrow();
            (
                st.authorized.clone(),
                st.token.clone(),
                st.generation,
                st.spacing_ms,
                st.unit_ms,
            )
        };
        if !token.is_empty() && authorized.is_some_and(|f| f(&request.url)) {
            request
                .headers
                .push(("Authorization".to_owned(), format!("Bearer {token}")));
        }
        if spacing > 0 {
            let weak = Rc::downgrade(&self.inner);
            let delay = i64::from(spacing) * i64::from(unit) / 1000;
            (self.inner.host.post_after)(
                delay as u64,
                Box::new(move || {
                    if let Some(c) = weak.upgrade() {
                        let current = c.state.borrow().generation == generation;
                        if current {
                            attempt(&c, request, done, 0, generation);
                        }
                    }
                }),
            );
            return;
        }
        attempt(&self.inner, request, done, 0, generation);
    }
}

fn attempt(
    client: &Rc<ClientInner>,
    request: ApiRequest,
    done: Done,
    attempt_number: i32,
    generation: u32,
) {
    let limits = client.state.borrow().limits;
    let transport_request = TransportRequest {
        method: request.method.clone(),
        url: request.url.to_encoded(),
        headers: request.headers.clone(),
        body: request.body.clone(),
        timeout_ms: limits.timeout_ms,
        max_body_bytes: limits.max_body_bytes,
        ..TransportRequest::default()
    };
    let weak: Weak<ClientInner> = Rc::downgrade(client);
    client.host.transport.send(
        transport_request,
        Box::new(move |response| {
            let Some(c) = weak.upgrade() else {
                return;
            };
            let (current, limits, unit) = {
                let st = c.state.borrow();
                (st.generation == generation, st.limits, st.unit_ms)
            };
            if !current {
                return;
            }
            let status = response.status;
            let retry = matches!(status, 429 | 503 | 504)
                || (status == 0 && !response.timed_out && !response.too_large);
            if retry && attempt_number < limits.max_retries {
                let seconds = retry_delay_seconds(
                    &response.header("retry-after"),
                    attempt_number,
                    limits.max_retry_after_seconds,
                    (c.host.now_ms)(),
                );
                let again = Rc::downgrade(&c);
                (c.host.post_after)(
                    i64::from(seconds) as u64 * unit as u64,
                    Box::new(move || {
                        if let Some(c) = again.upgrade() {
                            let current = c.state.borrow().generation == generation;
                            if current {
                                attempt(&c, request, done, attempt_number + 1, generation);
                            }
                        }
                    }),
                );
                return;
            }
            done(response);
        }),
    );
}

/// How long to wait before the retry after the `attempt`-th failed try (counted from 0): a
/// Retry-After in seconds, or as an HTTP date ("Wed, 21 Oct 2026 07:28:00 GMT", 1 … 3600 s from
/// `now_ms`), else 1, 2, 4 … s; at least 1 s and at most `max_seconds`.
pub fn retry_delay_seconds(header: &str, attempt: i32, max_seconds: i32, now_ms: i64) -> i32 {
    let header = header.trim_matches(|c: char| matches!(c, ' ' | '\t'..='\r'));
    let mut numeric = bytes_to_i32(header.as_bytes());
    if numeric.is_none()
        && !header.is_empty()
        && let Some(at_ms) = parse_http_date(header)
    {
        numeric = Some((at_ms.saturating_sub(now_ms) / 1000).clamp(1, 3600) as i32);
    }
    let seconds = match numeric {
        Some(s) if s >= 0 => s,
        _ => 1 << attempt.clamp(0, 30),
    };
    seconds.clamp(1, max_seconds.max(1))
}

/// `QLocale::c().toDateTime(header.chopped(4), "ddd, dd MMM yyyy HH:mm:ss")` as UTC: the day's
/// name is read and not checked against the date; "GMT" (anything of four characters) is cut off
/// first. Ms since the epoch.
fn parse_http_date(header: &str) -> Option<i64> {
    const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let chars: Vec<char> = header.chars().collect();
    let text: String = chars[..chars.len().saturating_sub(4)].iter().collect();
    let b = text.as_bytes();
    if b.len() != 25
        || !text.is_ascii()
        || &b[3..5] != b", "
        || b[7] != b' '
        || b[11] != b' '
        || b[16] != b' '
        || b[19] != b':'
        || b[22] != b':'
    {
        return None;
    }
    if !DAYS.iter().any(|d| d.eq_ignore_ascii_case(&text[0..3])) {
        return None;
    }
    let number = |from: usize, to: usize| -> Option<u32> {
        let part = &text[from..to];
        if !part.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        part.parse().ok()
    };
    let day = number(5, 7)?;
    let month = MONTHS
        .iter()
        .position(|m| m.eq_ignore_ascii_case(&text[8..11]))?
        + 1;
    let year = number(12, 16)?;
    let (hour, minute, second) = (number(17, 19)?, number(20, 22)?, number(23, 25)?);
    if year == 0
        || !(1..=days_in_month(year, month as u32)).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    Some(
        IsoDateTime {
            year: year as i32,
            month: month as u8,
            day: day as u8,
            hour: hour as u8,
            minute: minute as u8,
            second: second as u8,
            msec: 0,
            zone: IsoZone::Utc,
        }
        .utc_ms(0),
    )
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400) => {
            29
        }
        2 => 28,
        _ => 31,
    }
}

/// "https://graph.microsoft.com/…" and nothing else: no user info, the default port.
pub fn is_https_host(url: &Url, host: &str) -> bool {
    url.is_valid()
        && url.scheme() == "https"
        && brulion_qt::eq_ignoring_case(&url.host(), host)
        && url.user_info_is_empty()
        && (url.port() == -1 || url.port() == 443)
}

/// The host or any subdomain of it ("files.todoist.com" for "todoist.com").
pub fn is_https_domain(url: &Url, domain: &str) -> bool {
    if !url.is_valid()
        || url.scheme() != "https"
        || !url.user_info_is_empty()
        || (url.port() != -1 && url.port() != 443)
    {
        return false;
    }
    let host = brulion_util::unicode::to_lower(&url.host());
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}
