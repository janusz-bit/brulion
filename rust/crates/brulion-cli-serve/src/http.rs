//! HTTP/1.1 parser and pure state-machine server (`src/cli/http.{h,cpp}`).
//!
//! Parsing follows RFC 9112 strictly where leniency would let a request mean two things (request
//! smuggling): `Content-Length` and `Transfer-Encoding` together, duplicate `Content-Length`,
//! folded header lines, whitespace before a header colon, bare CRs and other control characters
//! are refused with 400.
//!
//! The server ([`Server`]) is a pure R7 state machine with no sockets and no timers of its own:
//! the host calls [`Server::accept`], [`Server::receive`], [`Server::disconnect`],
//! [`Server::poll`], and acts on [`Server::take_actions`] ([`ServerAction`]).

use std::collections::HashMap;

use brulion_dates::{language_code, ui_locale_for};
use brulion_qt::{HostAddress, from_utf8, percent_encoded};
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_qurl::{Url, UrlQuery};

/// The largest body read only to be dropped on an early response.
const DRAIN_LIMIT: i64 = 64 * 1024;
/// Grace period for closing a connection cleanly before aborting.
const CLOSE_GRACE_MS: u64 = 5000;
/// Lingering close ends after this long without client input.
const LINGER_QUIET_MS: u64 = 500;
/// Lingering close ends after this long at most.
const LINGER_MAX_MS: u64 = 5000;
/// Lingering close drops at most this many extra bytes before shutting immediately.
const MAX_DRAIN_BYTES: u64 = 1024 * 1024;

/// RFC 9110 `tchar`: valid characters of a token (method, header name).
fn is_tchar(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}

fn is_token(bytes: &[u8]) -> bool {
    !bytes.is_empty() && bytes.iter().all(|&b| is_tchar(b))
}

/// Valid header field value bytes: VCHAR, obs-text, SP, HTAB (no CR, LF, NUL, DEL, or controls).
fn is_field_value(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .all(|&b| b == b'\t' || (b >= 0x20 && b != 0x7f))
}

fn trim_ows(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|&b| b != b' ' && b != b'\t')
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|&b| b != b' ' && b != b'\t')
        .map_or(start, |p| p + 1);
    &bytes[start..end]
}

fn hex_value(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

// ---- Headers ------------------------------------------------------------------------------------

/// One HTTP header field (name as written, raw bytes for value).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderField {
    pub name: String,
    pub value: Vec<u8>,
}

/// Ordered HTTP header fields with ASCII case-insensitive lookup.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Headers {
    fields: Vec<HeaderField>,
}

impl Headers {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, name: impl Into<String>, value: impl Into<Vec<u8>>) {
        self.fields.push(HeaderField {
            name: name.into(),
            value: value.into(),
        });
    }

    /// Replaces any existing fields of `name` (case-insensitive) with a single field.
    pub fn set(&mut self, name: impl Into<String>, value: impl Into<Vec<u8>>) {
        let name = name.into();
        self.remove(&name);
        self.add(name, value);
    }

    pub fn remove(&mut self, name: &str) {
        self.fields.retain(|f| !f.name.eq_ignore_ascii_case(name));
    }

    pub fn has(&self, name: &str) -> bool {
        self.count(name) > 0
    }

    pub fn count(&self, name: &str) -> usize {
        self.fields
            .iter()
            .filter(|f| f.name.eq_ignore_ascii_case(name))
            .count()
    }

    /// First matching field value (empty slice when absent).
    pub fn value_bytes(&self, name: &str) -> &[u8] {
        self.fields
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(name))
            .map_or(&[], |f| f.value.as_slice())
    }

    /// First matching field value decoded as UTF-8 (empty string when absent).
    pub fn value(&self, name: &str) -> String {
        from_utf8(self.value_bytes(name))
    }

    /// Every comma-separated token across all fields matching `name` (trimmed of OWS, empty
    /// tokens omitted).
    pub fn tokens(&self, name: &str) -> Vec<String> {
        let mut out = Vec::new();
        for f in &self.fields {
            if !f.name.eq_ignore_ascii_case(name) {
                continue;
            }
            for part in f.value.split(|&b| b == b',') {
                let tok = trim_ows(part);
                if !tok.is_empty() {
                    out.push(from_utf8(tok));
                }
            }
        }
        out
    }

    pub fn fields(&self) -> &[HeaderField] {
        &self.fields
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }
}

// ---- Requests and responses ---------------------------------------------------------------------

/// A parsed HTTP/1.x request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    /// Raw request-target as sent.
    pub target: String,
    /// Path component (no query).
    pub path: String,
    /// Query component without the leading `?`.
    pub query: String,
    /// `0` for HTTP/1.0, `1` for HTTP/1.1.
    pub minor_version: u8,
    pub headers: Headers,
    pub body: Vec<u8>,
    pub peer: HostAddress,
    pub peer_port: u16,
    pub secure: bool,
}

impl Default for Request {
    fn default() -> Self {
        Self {
            method: String::new(),
            target: String::new(),
            path: String::new(),
            query: String::new(),
            minor_version: 1,
            headers: Headers::new(),
            body: Vec::new(),
            peer: HostAddress::default(),
            peer_port: 0,
            secure: false,
        }
    }
}

impl Request {
    /// Decoded query items of `self.query` (`QUrlQuery`).
    pub fn query_items(&self) -> UrlQuery {
        UrlQuery::from_query(&self.query)
    }

    /// Value of query parameter `name` (`""` when absent), decoded as `QUrlQuery::queryItemValue`.
    pub fn query_value(&self, name: &str) -> String {
        self.query_items().query_item_value(name)
    }

    pub fn has_query_item(&self, name: &str) -> bool {
        self.query_items().has_query_item(name)
    }
}

/// Standard HTTP reason phrase matching `src/cli/http.cpp`.
pub fn reason_phrase(status: u16) -> &'static str {
    match status {
        100 => "Continue",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        408 => "Request Timeout",
        411 => "Length Required",
        413 => "Content Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        417 => "Expectation Failed",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        _ => "Unknown",
    }
}

/// An HTTP/1.1 response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Headers,
    pub body: Vec<u8>,
    pub close: bool,
}

impl Default for Response {
    fn default() -> Self {
        Self {
            status: 200,
            headers: Headers::new(),
            body: Vec::new(),
            close: false,
        }
    }
}

impl Response {
    pub fn json(status: u16, object: &Object) -> Self {
        let mut r = Self {
            status,
            body: to_json(&Value::Object(object.clone()), JsonFormat::Compact).into_bytes(),
            ..Self::default()
        };
        r.headers.set("Content-Type", "application/json");
        r
    }

    pub fn text(status: u16, text: impl Into<Vec<u8>>) -> Self {
        let mut body = text.into();
        if !body.ends_with(b"\n") {
            body.push(b'\n');
        }
        let mut r = Self {
            status,
            body,
            ..Self::default()
        };
        r.headers.set("Content-Type", "text/plain; charset=utf-8");
        r
    }

    pub fn html(status: u16, html: impl Into<Vec<u8>>) -> Self {
        let mut r = Self {
            status,
            body: html.into(),
            ..Self::default()
        };
        r.headers.set("Content-Type", "text/html; charset=utf-8");
        r
    }

    pub fn empty(status: u16) -> Self {
        Self {
            status,
            ..Self::default()
        }
    }

    /// Serializes the response into HTTP/1.1 wire bytes (suppressing the body when `head` is true
    /// or the status is bodyless).
    pub fn serialize(&self, head: bool) -> Vec<u8> {
        let mut out = Vec::with_capacity(256 + self.body.len());
        out.extend_from_slice(
            format!(
                "HTTP/1.1 {} {}\r\n",
                self.status,
                reason_phrase(self.status)
            )
            .as_bytes(),
        );
        let bodyless = self.status < 200 || self.status == 204 || self.status == 304;
        for f in self.headers.fields() {
            if f.name.eq_ignore_ascii_case("Content-Length")
                || f.name.eq_ignore_ascii_case("Connection")
            {
                continue;
            }
            out.extend_from_slice(f.name.as_bytes());
            out.extend_from_slice(b": ");
            // Strip CR/LF from header values to prevent response splitting.
            for &b in &f.value {
                out.push(if b == b'\r' || b == b'\n' { b' ' } else { b });
            }
            out.extend_from_slice(b"\r\n");
        }
        if !self.headers.has("Cache-Control") {
            out.extend_from_slice(b"Cache-Control: no-store\r\n");
        }
        if !self.headers.has("X-Content-Type-Options") {
            out.extend_from_slice(b"X-Content-Type-Options: nosniff\r\n");
        }
        if !bodyless {
            out.extend_from_slice(format!("Content-Length: {}\r\n", self.body.len()).as_bytes());
        }
        if self.close {
            out.extend_from_slice(b"Connection: close\r\n");
        }
        out.extend_from_slice(b"\r\n");
        if !head && !bodyless {
            out.extend_from_slice(&self.body);
        }
        out
    }
}

// ---- application/x-www-form-urlencoded ----------------------------------------------------------

/// Parses an `application/x-www-form-urlencoded` body or query string.
///
/// Rejects truncated/invalid `%XX` escapes, invalid UTF-8, and ASCII control characters
/// (`< 0x20` or `0x7f`), matching `http::parseForm` in C++.
pub fn parse_form(data: &[u8]) -> Option<Vec<(String, String)>> {
    fn decode_part(part: &[u8]) -> Option<String> {
        let mut bytes = Vec::with_capacity(part.len());
        let mut i = 0;
        while i < part.len() {
            match part[i] {
                b'+' => {
                    bytes.push(b' ');
                    i += 1;
                }
                b'%' => {
                    if i + 2 >= part.len() {
                        return None;
                    }
                    let hi = hex_value(part[i + 1])?;
                    let lo = hex_value(part[i + 2])?;
                    bytes.push((hi << 4) | lo);
                    i += 3;
                }
                b => {
                    bytes.push(b);
                    i += 1;
                }
            }
        }
        let text = std::str::from_utf8(&bytes).ok()?;
        if text
            .chars()
            .any(|c| (c as u32) < 0x20 || (c as u32) == 0x7f)
        {
            return None;
        }
        Some(text.to_owned())
    }

    let mut out = Vec::new();
    for part in data.split(|&b| b == b'&') {
        if part.is_empty() {
            continue;
        }
        let (raw_name, raw_value) = match part.iter().position(|&b| b == b'=') {
            Some(eq) => (&part[..eq], &part[eq + 1..]),
            None => (part, &[][..]),
        };
        let name = decode_part(raw_name)?;
        let value = decode_part(raw_value)?;
        out.push((name, value));
    }
    Some(out)
}

/// Percent-encodes one form/query component (`QUrl::toPercentEncoding`).
pub fn form_encode(value: &str) -> String {
    percent_encoded(value)
}

// ---- RequestParser ------------------------------------------------------------------------------

/// Bounds enforced by [`RequestParser`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParserLimits {
    pub max_request_line: usize,
    pub max_header_bytes: usize,
    pub max_headers: usize,
    pub max_chunk_line: usize,
}

impl Default for ParserLimits {
    fn default() -> Self {
        Self {
            max_request_line: 8192,
            max_header_bytes: 65536,
            max_headers: 100,
            max_chunk_line: 1024,
        }
    }
}

/// Progress of [`RequestParser`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParserState {
    Incomplete,
    HeadersDone,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    RequestLine,
    Headers,
    Body,
    ChunkSize,
    ChunkData,
    ChunkDataEnd,
    Trailers,
    Finished,
}

/// Incremental RFC 9112 HTTP/1.x request parser.
#[derive(Debug, Clone)]
pub struct RequestParser {
    limits: ParserLimits,
    phase: Phase,
    state: ParserState,
    buffer: Vec<u8>,
    pos: usize,
    request: Request,
    header_bytes: usize,
    empty_lines: usize,
    content_length: i64,
    body_limit: i64,
    chunk_left: usize,
    chunked: bool,
    expect_continue: bool,
    error_status: u16,
    error_text: String,
}

impl Default for RequestParser {
    fn default() -> Self {
        Self::new(ParserLimits::default())
    }
}

impl RequestParser {
    pub fn new(limits: ParserLimits) -> Self {
        Self {
            limits,
            phase: Phase::RequestLine,
            state: ParserState::Incomplete,
            buffer: Vec::new(),
            pos: 0,
            request: Request::default(),
            header_bytes: 0,
            empty_lines: 0,
            content_length: 0,
            body_limit: -1,
            chunk_left: 0,
            chunked: false,
            expect_continue: false,
            error_status: 0,
            error_text: String::new(),
        }
    }

    pub fn state(&self) -> ParserState {
        self.state
    }

    pub fn request(&self) -> &Request {
        &self.request
    }

    pub fn request_mut(&mut self) -> &mut Request {
        &mut self.request
    }

    pub fn has_body(&self) -> bool {
        self.chunked || self.content_length > 0
    }

    pub fn chunked(&self) -> bool {
        self.chunked
    }

    pub fn content_length(&self) -> i64 {
        self.content_length
    }

    pub fn expects_continue(&self) -> bool {
        self.expect_continue
    }

    pub fn has_buffered_bytes(&self) -> bool {
        self.pos < self.buffer.len()
    }

    pub fn error_status(&self) -> u16 {
        self.error_status
    }

    pub fn error_text(&self) -> &str {
        &self.error_text
    }

    fn fail(&mut self, status: u16, text: &str) -> ParserState {
        self.state = ParserState::Failed;
        self.error_status = status;
        self.error_text = text.to_owned();
        self.state
    }

    fn take_line(&mut self, limit: usize) -> Result<Option<Vec<u8>>, ()> {
        let slice = &self.buffer[self.pos..];
        let Some(rel_end) = slice.iter().position(|&b| b == b'\n') else {
            if slice.len() > limit {
                return Err(());
            }
            return Ok(None);
        };
        if rel_end > limit + 1 {
            return Err(());
        }
        let mut len = rel_end;
        if len > 0 && slice[rel_end - 1] == b'\r' {
            len -= 1;
        }
        let line = slice[..len].to_vec();
        self.pos += rel_end + 1;
        Ok(Some(line))
    }

    pub fn feed(&mut self, data: &[u8]) -> ParserState {
        if self.state == ParserState::Failed {
            return self.state;
        }
        self.buffer.extend_from_slice(data);
        self.parse()
    }

    pub fn set_body_limit(&mut self, bytes: i64) {
        self.body_limit = bytes.max(0);
        if self.state == ParserState::HeadersDone
            && !self.chunked
            && self.content_length > self.body_limit
        {
            self.fail(413, "The request body is too large");
        }
    }

    fn after_headers(&mut self) -> ParserState {
        let hosts = self.request.headers.count("Host");
        if hosts > 1 || (self.request.minor_version == 1 && hosts == 0) {
            return self.fail(400, "One Host header field is required");
        }
        if self.request.headers.has("Transfer-Encoding") {
            if self.request.minor_version == 0 {
                return self.fail(400, "Transfer-Encoding in an HTTP/1.0 request");
            }
            if self.request.headers.has("Content-Length") {
                return self.fail(400, "Both Content-Length and Transfer-Encoding");
            }
            let codings = self.request.headers.tokens("Transfer-Encoding");
            if codings
                .last()
                .is_none_or(|c| !c.eq_ignore_ascii_case("chunked"))
            {
                return self.fail(400, "The last transfer coding must be chunked");
            }
            if codings.len() > 1 {
                return self.fail(501, "Only the chunked transfer coding is supported");
            }
            self.chunked = true;
        } else if self.request.headers.has("Content-Length") {
            if self.request.headers.count("Content-Length") > 1 {
                return self.fail(400, "More than one Content-Length");
            }
            let raw = self.request.headers.value_bytes("Content-Length");
            if raw.is_empty() || raw.len() > 15 || !raw.iter().all(u8::is_ascii_digit) {
                return self.fail(400, "Content-Length is not a number");
            }
            let Ok(len) = std::str::from_utf8(raw).unwrap_or("").parse::<i64>() else {
                return self.fail(400, "Content-Length is not a number");
            };
            self.content_length = len;
        }
        if self.request.headers.has("Expect") {
            if !self
                .request
                .headers
                .value("Expect")
                .eq_ignore_ascii_case("100-continue")
            {
                return self.fail(417, "Only Expect: 100-continue is supported");
            }
            self.expect_continue = true;
        }
        self.phase = if self.chunked {
            Phase::ChunkSize
        } else if self.content_length > 0 {
            Phase::Body
        } else {
            Phase::Finished
        };
        self.state = ParserState::HeadersDone;
        self.state
    }

    pub fn parse(&mut self) -> ParserState {
        if self.state == ParserState::Failed || self.state == ParserState::Done {
            return self.state;
        }
        loop {
            match self.phase {
                Phase::RequestLine => {
                    let line = match self.take_line(self.limits.max_request_line) {
                        Ok(Some(line)) => line,
                        Ok(None) => {
                            self.state = ParserState::Incomplete;
                            return self.state;
                        }
                        Err(()) => return self.fail(414, "The request line is too long"),
                    };
                    if line.is_empty() {
                        self.empty_lines += 1;
                        if self.empty_lines > 2 {
                            return self.fail(400, "Empty lines instead of a request");
                        }
                        continue;
                    }
                    let parts: Vec<&[u8]> = line.split(|&b| b == b' ').collect();
                    if parts.len() != 3 {
                        return self.fail(400, "Malformed request line");
                    }
                    let (method, target, version) = (parts[0], parts[1], parts[2]);
                    if !is_token(method) || method.len() > 32 {
                        return self.fail(400, "Malformed method");
                    }
                    if target.is_empty() || !target.iter().all(|&b| b > 0x20 && b < 0x7f) {
                        return self.fail(400, "Malformed request target");
                    }
                    if version == b"HTTP/1.1" {
                        self.request.minor_version = 1;
                    } else if version == b"HTTP/1.0" {
                        self.request.minor_version = 0;
                    } else if version.len() == 8
                        && version.starts_with(b"HTTP/")
                        && version[6] == b'.'
                        && version[5].is_ascii_digit()
                        && version[7].is_ascii_digit()
                    {
                        return self.fail(505, "Only HTTP/1.0 and HTTP/1.1");
                    } else {
                        return self.fail(400, "Malformed HTTP version");
                    }
                    let method_str = String::from_utf8_lossy(method).into_owned();
                    let target_str = String::from_utf8_lossy(target).into_owned();
                    let path_and_query = if target_str.starts_with('/') {
                        target_str.clone()
                    } else if target_str == "*" && method_str == "OPTIONS" {
                        "*".to_owned()
                    } else if target_str.starts_with("http://")
                        || target_str.starts_with("https://")
                    {
                        let authority = target_str.find("://").unwrap_or(0) + 3;
                        let tail = &target_str[authority..];
                        let path_start = tail.find('/');
                        let query_start = tail.find('?');
                        let start = match (path_start, query_start) {
                            (Some(p), Some(q)) => Some(p.min(q)),
                            (Some(p), None) => Some(p),
                            (None, Some(q)) => Some(q),
                            (None, None) => None,
                        };
                        match start {
                            None => "/".to_owned(),
                            Some(s) => {
                                let part = &tail[s..];
                                if part.starts_with('?') {
                                    format!("/{part}")
                                } else {
                                    part.to_owned()
                                }
                            }
                        }
                    } else {
                        return self.fail(400, "Unsupported request target");
                    };
                    if path_and_query.contains('#') {
                        return self.fail(400, "A fragment in the request target");
                    }
                    let (path, query) = match path_and_query.find('?') {
                        Some(q) => (
                            path_and_query[..q].to_owned(),
                            path_and_query[q + 1..].to_owned(),
                        ),
                        None => (path_and_query, String::new()),
                    };
                    self.request.method = method_str;
                    self.request.target = target_str;
                    self.request.path = path;
                    self.request.query = query;
                    self.phase = Phase::Headers;
                    self.state = ParserState::Incomplete;
                }
                Phase::Headers | Phase::Trailers => {
                    let room = self
                        .limits
                        .max_header_bytes
                        .saturating_sub(self.header_bytes);
                    let line = match self.take_line(room) {
                        Ok(Some(line)) => line,
                        Ok(None) => {
                            self.state = ParserState::Incomplete;
                            return self.state;
                        }
                        Err(()) => return self.fail(431, "The header fields are too large"),
                    };
                    self.header_bytes = self.header_bytes.saturating_add(line.len() + 2);
                    if self.header_bytes > self.limits.max_header_bytes {
                        return self.fail(431, "The header fields are too large");
                    }
                    if line.is_empty() {
                        if self.phase == Phase::Trailers {
                            self.phase = Phase::Finished;
                            continue;
                        }
                        return self.after_headers();
                    }
                    if line[0] == b' ' || line[0] == b'\t' {
                        return self.fail(400, "Folded header lines are not allowed");
                    }
                    let Some(colon) = line.iter().position(|&b| b == b':').filter(|&c| c > 0)
                    else {
                        return self.fail(400, "Malformed header line");
                    };
                    let name = &line[..colon];
                    if !is_token(name) {
                        return self.fail(400, "Malformed header name");
                    }
                    let value = trim_ows(&line[colon + 1..]);
                    if !is_field_value(value) {
                        return self.fail(400, "Control characters in a header value");
                    }
                    if self.phase == Phase::Headers {
                        if self.request.headers.fields().len() >= self.limits.max_headers {
                            return self.fail(431, "Too many header fields");
                        }
                        self.request
                            .headers
                            .add(String::from_utf8_lossy(name).into_owned(), value.to_vec());
                    }
                }
                Phase::Body => {
                    if self.body_limit < 0 {
                        return self.state;
                    }
                    let need = usize::try_from(self.content_length).unwrap_or(usize::MAX);
                    if self.buffer.len() - self.pos < need {
                        self.state = ParserState::Incomplete;
                        return self.state;
                    }
                    self.request.body = self.buffer[self.pos..self.pos + need].to_vec();
                    self.pos += need;
                    self.phase = Phase::Finished;
                }
                Phase::ChunkSize => {
                    if self.body_limit < 0 {
                        return self.state;
                    }
                    let line = match self.take_line(self.limits.max_chunk_line) {
                        Ok(Some(line)) => line,
                        Ok(None) => {
                            self.state = ParserState::Incomplete;
                            return self.state;
                        }
                        Err(()) => return self.fail(400, "Malformed chunk"),
                    };
                    let digits = line.iter().take_while(|&&b| hex_value(b).is_some()).count();
                    if digits == 0 || digits > 15 {
                        return self.fail(400, "Malformed chunk size");
                    }
                    let rest = trim_ows(&line[digits..]);
                    if !rest.is_empty() && (rest[0] != b';' || !is_field_value(rest)) {
                        return self.fail(400, "Malformed chunk extension");
                    }
                    let Ok(size_i64) =
                        i64::from_str_radix(std::str::from_utf8(&line[..digits]).unwrap_or(""), 16)
                    else {
                        return self.fail(400, "Malformed chunk size");
                    };
                    if size_i64 == 0 {
                        self.phase = Phase::Trailers;
                        continue;
                    }
                    if (self.request.body.len() as i64).saturating_add(size_i64) > self.body_limit {
                        return self.fail(413, "The request body is too large");
                    }
                    let Ok(size) = usize::try_from(size_i64) else {
                        return self.fail(413, "The request body is too large");
                    };
                    self.chunk_left = size;
                    self.phase = Phase::ChunkData;
                }
                Phase::ChunkData => {
                    let available = (self.buffer.len() - self.pos).min(self.chunk_left);
                    self.request
                        .body
                        .extend_from_slice(&self.buffer[self.pos..self.pos + available]);
                    self.pos += available;
                    self.chunk_left -= available;
                    if self.chunk_left > 0 {
                        self.state = ParserState::Incomplete;
                        return self.state;
                    }
                    self.phase = Phase::ChunkDataEnd;
                }
                Phase::ChunkDataEnd => {
                    let line = match self.take_line(2) {
                        Ok(Some(line)) => line,
                        Ok(None) => {
                            self.state = ParserState::Incomplete;
                            return self.state;
                        }
                        Err(()) => return self.fail(400, "Malformed chunk"),
                    };
                    if !line.is_empty() {
                        return self.fail(400, "Malformed chunk");
                    }
                    self.phase = Phase::ChunkSize;
                }
                Phase::Finished => {
                    if self.body_limit < 0 {
                        return self.state;
                    }
                    self.state = ParserState::Done;
                    return self.state;
                }
            }
        }
    }

    /// Drops already-consumed bytes from the front of the buffer.
    fn compact(&mut self) {
        if self.pos > 0 {
            self.buffer.drain(..self.pos);
            self.pos = 0;
        }
    }

    /// Resets for the next keep-alive request, preserving any already-buffered pipelined bytes.
    pub fn next(&mut self) {
        self.compact();
        self.phase = Phase::RequestLine;
        self.state = ParserState::Incomplete;
        self.request = Request::default();
        self.header_bytes = 0;
        self.empty_lines = 0;
        self.content_length = 0;
        self.body_limit = -1;
        self.chunk_left = 0;
        self.chunked = false;
        self.expect_continue = false;
        self.error_status = 0;
        self.error_text.clear();
    }
}

// ---- Pure state-machine HTTP server -------------------------------------------------------------

/// Transport-assigned connection identifier.
pub type ConnId = u64;

/// Handle to one in-flight HTTP request awaiting a response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Reply {
    pub conn: ConnId,
    pub serial: u64,
}

/// Limits enforced by [`Server`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerLimits {
    pub parser: ParserLimits,
    pub max_connections: usize,
    pub max_connections_per_peer: usize,
    pub max_requests_per_connection: usize,
    pub handshake_timeout_ms: u64,
    pub header_timeout_ms: u64,
    pub body_timeout_ms: u64,
    pub idle_timeout_ms: u64,
}

impl Default for ServerLimits {
    fn default() -> Self {
        Self {
            parser: ParserLimits::default(),
            max_connections: 128,
            max_connections_per_peer: 32,
            max_requests_per_connection: 1000,
            handshake_timeout_ms: 10_000,
            header_timeout_ms: 15_000,
            body_timeout_ms: 30_000,
            idle_timeout_ms: 60_000,
        }
    }
}

/// Actions emitted by [`Server`] for the host transport to carry out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerAction {
    /// Send raw HTTP/1.1 bytes on `conn`.
    Write { conn: ConnId, bytes: Vec<u8> },
    /// Half-close / disconnect `conn` cleanly.
    Disconnect { conn: ConnId },
    /// Abort `conn` immediately after the close grace period.
    Abort { conn: ConnId },
    /// Headers arrived; call [`Server::headers_decision`] with `(max_body, early_response)`.
    CheckHeaders { conn: ConnId, request: Box<Request> },
    /// Full request ready; answer via [`Server::respond`] now or later.
    Request { reply: Reply, request: Box<Request> },
    /// Diagnostic log line.
    Log(String),
}

#[derive(Debug)]
struct ConnState {
    peer: HostAddress,
    peer_port: u16,
    peer_key: String,
    parser: RequestParser,
    serial: u64,
    handled: usize,
    in_flight: bool,
    headers_seen: bool,
    awaiting_header_decision: bool,
    head: bool,
    keep_alive: bool,
    closing: bool,
    shut: bool,
    drained: u64,
    started_at: Option<u64>,
    request_deadline: Option<u64>,
    linger_quiet_deadline: Option<u64>,
    linger_max_deadline: Option<u64>,
    abort_deadline: Option<u64>,
    early: Option<Response>,
    log_method: String,
    log_path: String,
}

impl ConnState {
    fn next_deadline(&self) -> Option<u64> {
        [
            self.request_deadline,
            self.linger_quiet_deadline,
            self.linger_max_deadline,
            self.abort_deadline,
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

/// Pure R7 HTTP/1.1 server state machine (connections, limits, timeouts, pipelining, lingering
/// close, early header decisions, async replies).
#[derive(Debug)]
pub struct Server {
    limits: ServerLimits,
    tls: bool,
    connections: HashMap<ConnId, ConnState>,
    per_peer: HashMap<String, usize>,
    actions: Vec<ServerAction>,
}

impl Default for Server {
    fn default() -> Self {
        Self::new(ServerLimits::default())
    }
}

impl Server {
    pub fn new(limits: ServerLimits) -> Self {
        Self {
            limits,
            tls: false,
            connections: HashMap::new(),
            per_peer: HashMap::new(),
            actions: Vec::new(),
        }
    }

    pub fn limits(&self) -> &ServerLimits {
        &self.limits
    }

    pub fn set_tls(&mut self, tls: bool) {
        self.tls = tls;
    }

    pub fn is_tls(&self) -> bool {
        self.tls
    }

    pub fn connection_count(&self) -> usize {
        self.connections.len()
    }

    /// True while `reply`'s request is still waiting for its response on a live connection.
    pub fn is_reply_alive(&self, reply: Reply) -> bool {
        self.connections
            .get(&reply.conn)
            .is_some_and(|c| c.in_flight && c.serial == reply.serial && !c.closing)
    }

    /// Accepts a new peer connection. Refuses with 503 if global or per-peer limits are exceeded.
    pub fn accept(&mut self, conn: ConnId, peer: HostAddress, peer_port: u16, now_ms: u64) {
        let peer_key = peer.to_string();
        let over_limit = self.connections.len() >= self.limits.max_connections
            || self.per_peer.get(&peer_key).copied().unwrap_or(0)
                >= self.limits.max_connections_per_peer;
        *self.per_peer.entry(peer_key.clone()).or_insert(0) += 1;
        let mut state = ConnState {
            peer,
            peer_port,
            peer_key: peer_key.clone(),
            parser: RequestParser::new(self.limits.parser),
            serial: 0,
            handled: 0,
            in_flight: false,
            headers_seen: false,
            awaiting_header_decision: false,
            head: false,
            keep_alive: false,
            closing: false,
            shut: false,
            drained: 0,
            started_at: None,
            request_deadline: None,
            linger_quiet_deadline: None,
            linger_max_deadline: None,
            abort_deadline: None,
            early: None,
            log_method: String::new(),
            log_path: String::new(),
        };
        if over_limit {
            self.actions.push(ServerAction::Log(format!(
                "{peer_key} refused: too many connections"
            )));
            let mut r = Response::text(503, "The server is busy: too many connections");
            r.close = true;
            self.actions.push(ServerAction::Write {
                conn,
                bytes: r.serialize(false),
            });
            state.closing = true;
            state.linger_quiet_deadline = Some(now_ms.saturating_add(LINGER_QUIET_MS));
            state.linger_max_deadline = Some(now_ms.saturating_add(LINGER_MAX_MS));
        } else {
            state.request_deadline = Some(now_ms.saturating_add(self.limits.idle_timeout_ms));
        }
        self.connections.insert(conn, state);
    }

    /// Removes `conn` once the transport observes it closed.
    pub fn disconnect(&mut self, conn: ConnId) {
        if let Some(c) = self.connections.remove(&conn)
            && let Some(count) = self.per_peer.get_mut(&c.peer_key)
        {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.per_peer.remove(&c.peer_key);
            }
        }
    }

    /// Feeds bytes read from `conn`.
    pub fn receive(&mut self, conn: ConnId, data: &[u8], now_ms: u64) {
        let Some(c) = self.connections.get_mut(&conn) else {
            return;
        };
        if c.closing {
            c.drained = c.drained.saturating_add(data.len() as u64);
            if !c.shut && c.drained > MAX_DRAIN_BYTES {
                self.shut(conn, now_ms);
            } else if let Some(c) = self.connections.get_mut(&conn)
                && !c.shut
                && c.linger_quiet_deadline.is_some()
            {
                c.linger_quiet_deadline = Some(now_ms.saturating_add(LINGER_QUIET_MS));
            }
            return;
        }
        if c.in_flight || c.awaiting_header_decision {
            // Buffer bytes for the next pipelined request or after header decision, but only up
            // to a bound: timers are off and long-polls keep a request in flight for many
            // seconds, while transports read sockets unconditionally.
            c.parser.compact();
            let cap = self.limits.parser.max_request_line
                + self.limits.parser.max_header_bytes
                + DRAIN_LIMIT as usize;
            if c.parser.buffer.len().saturating_add(data.len()) <= cap {
                c.parser.buffer.extend_from_slice(data);
                return;
            }
            c.parser.buffer = Vec::new();
            c.drained = data.len() as u64;
            let mut r = Response::text(413, "Too much data sent before the response");
            r.close = true;
            self.write_response(conn, &r, now_ms);
            self.close_soon(conn, now_ms);
            return;
        }
        if !data.is_empty() && c.started_at.is_none() {
            c.started_at = Some(now_ms);
        }
        c.parser.feed(data);
        self.process(conn, now_ms);
    }

    /// Supplies the policy decision for a [`ServerAction::CheckHeaders`] event.
    pub fn headers_decision(
        &mut self,
        conn: ConnId,
        max_body: i64,
        early: Option<Response>,
        now_ms: u64,
    ) {
        let Some(c) = self.connections.get_mut(&conn) else {
            return;
        };
        if !c.awaiting_header_decision || c.closing {
            return;
        }
        c.awaiting_header_decision = false;
        if let Some(mut resp) = early {
            if !c.parser.expects_continue()
                && c.parser.content_length() > 0
                && c.parser.content_length() <= DRAIN_LIMIT
            {
                let cl = c.parser.content_length();
                c.early = Some(resp);
                c.parser.set_body_limit(cl);
                self.arm_timer(conn, now_ms);
                self.process(conn, now_ms);
                return;
            }
            if c.parser.has_body() {
                resp.close = true;
            }
            c.handled += 1;
            if !c.keep_alive || c.handled >= self.limits.max_requests_per_connection {
                resp.close = true;
            }
            let close = resp.close;
            self.write_response(conn, &resp, now_ms);
            if close {
                self.close_soon(conn, now_ms);
                return;
            }
            if let Some(c) = self.connections.get_mut(&conn) {
                c.parser.next();
                c.headers_seen = false;
                c.started_at = if c.parser.has_buffered_bytes() {
                    Some(now_ms)
                } else {
                    None
                };
            }
            self.process(conn, now_ms);
            return;
        }
        if c.parser.has_body() && c.parser.expects_continue() {
            self.actions.push(ServerAction::Write {
                conn,
                bytes: b"HTTP/1.1 100 Continue\r\n\r\n".to_vec(),
            });
        }
        c.parser.set_body_limit(max_body);
        self.arm_timer(conn, now_ms);
        self.process(conn, now_ms);
    }

    /// Delivers the response to an in-flight request (`reply`). Returns `false` if already
    /// answered or the connection closed.
    pub fn respond(&mut self, reply: Reply, mut response: Response, now_ms: u64) -> bool {
        let Some(c) = self.connections.get_mut(&reply.conn) else {
            return false;
        };
        if !c.in_flight || c.serial != reply.serial || c.closing {
            return false;
        }
        c.in_flight = false;
        c.handled += 1;
        if !c.keep_alive || c.handled >= self.limits.max_requests_per_connection {
            response.close = true;
        }
        let close = response.close;
        self.write_response(reply.conn, &response, now_ms);
        if close {
            self.close_soon(reply.conn, now_ms);
            return true;
        }
        if let Some(c) = self.connections.get_mut(&reply.conn) {
            c.parser.next();
            c.headers_seen = false;
            c.started_at = if c.parser.has_buffered_bytes() {
                Some(now_ms)
            } else {
                None
            };
        }
        self.process(reply.conn, now_ms);
        true
    }

    /// Fires any timeouts due at `now_ms`.
    pub fn poll(&mut self, now_ms: u64) {
        let mut ids: Vec<ConnId> = self.connections.keys().copied().collect();
        ids.sort_unstable();
        for conn in ids {
            let Some(c) = self.connections.get(&conn) else {
                continue;
            };
            if c.abort_deadline.is_some_and(|d| d <= now_ms) {
                self.actions.push(ServerAction::Abort { conn });
                self.disconnect(conn);
                continue;
            }
            if c.closing {
                let quiet_due = c.linger_quiet_deadline.is_some_and(|d| d <= now_ms);
                let max_due = c.linger_max_deadline.is_some_and(|d| d <= now_ms);
                if !c.shut && (quiet_due || max_due) {
                    self.shut(conn, now_ms);
                }
                continue;
            }
            if !c.in_flight
                && !c.awaiting_header_decision
                && c.request_deadline.is_some_and(|d| d <= now_ms)
            {
                let idle = !c.headers_seen && c.started_at.is_none();
                if idle {
                    self.close_soon(conn, now_ms);
                } else {
                    let mut r = Response::text(408, "The request took too long");
                    r.close = true;
                    self.write_response(conn, &r, now_ms);
                    self.close_soon(conn, now_ms);
                }
            }
        }
    }

    /// Earliest monotonic timestamp at which [`Server::poll`] has work to do.
    pub fn next_wakeup(&self) -> Option<u64> {
        self.connections
            .values()
            .filter_map(ConnState::next_deadline)
            .min()
    }

    /// Drains pending actions for the host transport.
    pub fn take_actions(&mut self) -> Vec<ServerAction> {
        std::mem::take(&mut self.actions)
    }

    fn arm_timer(&mut self, conn: ConnId, now_ms: u64) {
        let Some(c) = self.connections.get_mut(&conn) else {
            return;
        };
        if c.closing || c.in_flight || c.awaiting_header_decision {
            c.request_deadline = None;
            return;
        }
        c.request_deadline = if c.headers_seen {
            Some(now_ms.saturating_add(self.limits.body_timeout_ms))
        } else if let Some(started) = c.started_at {
            let elapsed = now_ms.saturating_sub(started);
            let left = self.limits.header_timeout_ms.saturating_sub(elapsed);
            Some(now_ms.saturating_add(left))
        } else {
            Some(now_ms.saturating_add(self.limits.idle_timeout_ms))
        };
    }

    fn process(&mut self, conn: ConnId, now_ms: u64) {
        let (in_flight, closing, awaiting) = match self.connections.get(&conn) {
            Some(c) => (c.in_flight, c.closing, c.awaiting_header_decision),
            None => return,
        };
        if in_flight || closing || awaiting {
            return;
        }
        let state = match self.connections.get_mut(&conn) {
            Some(c) => c.parser.parse(),
            None => return,
        };
        match state {
            ParserState::Incomplete => {
                self.arm_timer(conn, now_ms);
            }
            ParserState::Failed => {
                let resp = {
                    let c = self.connections.get_mut(&conn).expect("present");
                    let mut r = Response::text(
                        c.parser.error_status(),
                        c.parser.error_text().as_bytes().to_vec(),
                    );
                    r.close = true;
                    c.log_method = c.parser.request().method.clone();
                    c.log_path = c.parser.request().path.clone();
                    r
                };
                self.write_response(conn, &resp, now_ms);
                self.close_soon(conn, now_ms);
            }
            ParserState::HeadersDone => {
                let already_seen = self.connections.get(&conn).is_some_and(|c| c.headers_seen);
                if already_seen {
                    self.arm_timer(conn, now_ms);
                    return;
                }
                let head_clone = {
                    let c = self.connections.get_mut(&conn).expect("present");
                    c.headers_seen = true;
                    c.awaiting_header_decision = true;
                    c.request_deadline = None;
                    let peer = c.peer.clone();
                    let peer_port = c.peer_port;
                    let head = c.parser.request_mut();
                    head.peer = peer;
                    head.peer_port = peer_port;
                    head.secure = self.tls;
                    c.log_method = head.method.clone();
                    c.log_path = head.path.clone();
                    c.head = head.method == "HEAD";
                    let close_tok = head
                        .headers
                        .tokens("Connection")
                        .iter()
                        .any(|t| t.eq_ignore_ascii_case("close"));
                    c.keep_alive = head.minor_version == 1 && !close_tok;
                    head.clone()
                };
                self.actions.push(ServerAction::CheckHeaders {
                    conn,
                    request: Box::new(head_clone),
                });
            }
            ParserState::Done => {
                let (reply, early, request) = {
                    let c = self.connections.get_mut(&conn).expect("present");
                    c.in_flight = true;
                    c.request_deadline = None;
                    c.serial += 1;
                    let reply = Reply {
                        conn,
                        serial: c.serial,
                    };
                    let early = c.early.take();
                    let req = c.parser.request().clone();
                    (reply, early, req)
                };
                if let Some(resp) = early {
                    self.respond(reply, resp, now_ms);
                    return;
                }
                self.actions.push(ServerAction::Request {
                    reply,
                    request: Box::new(request),
                });
            }
        }
    }

    fn write_response(&mut self, conn: ConnId, response: &Response, now_ms: u64) {
        let Some(c) = self.connections.get_mut(&conn) else {
            return;
        };
        let bytes = response.serialize(c.head);
        self.actions.push(ServerAction::Write { conn, bytes });
        if !c.log_method.is_empty() || response.status >= 400 {
            let elapsed = c
                .started_at
                .map_or(0, |started| now_ms.saturating_sub(started));
            let short_path = brulion_qt::left(&c.log_path, 200);
            self.actions.push(ServerAction::Log(format!(
                "{} {} {} {} {} ms",
                c.peer_key, c.log_method, short_path, response.status, elapsed
            )));
        }
        c.log_method.clear();
        c.log_path.clear();
    }

    fn close_soon(&mut self, conn: ConnId, now_ms: u64) {
        let Some(c) = self.connections.get_mut(&conn) else {
            return;
        };
        if c.closing {
            return;
        }
        c.closing = true;
        c.request_deadline = None;
        c.linger_quiet_deadline = Some(now_ms.saturating_add(LINGER_QUIET_MS));
        c.linger_max_deadline = Some(now_ms.saturating_add(LINGER_MAX_MS));
    }

    fn shut(&mut self, conn: ConnId, now_ms: u64) {
        let Some(c) = self.connections.get_mut(&conn) else {
            return;
        };
        if c.shut {
            return;
        }
        c.shut = true;
        c.linger_quiet_deadline = None;
        c.linger_max_deadline = None;
        c.abort_deadline = Some(now_ms.saturating_add(CLOSE_GRACE_MS));
        self.actions.push(ServerAction::Disconnect { conn });
    }
}

// ---- Helpers ------------------------------------------------------------------------------------

/// Canonical origin (`scheme://host[:port]`) of `url`, omitting default ports 80/443 and
/// bracketing IPv6 literals.
pub fn origin_of(url: &Url) -> String {
    let scheme = url.scheme().to_ascii_lowercase();
    let host = url.host().to_ascii_lowercase();
    let mut origin = if host.contains(':') {
        format!("{scheme}://[{host}]")
    } else {
        format!("{scheme}://{host}")
    };
    let port = url.port();
    let is_default = (scheme == "https" && port == 443) || (scheme == "http" && port == 80);
    if port >= 0 && !is_default {
        origin.push(':');
        origin.push_str(&port.to_string());
    }
    origin
}

/// App UI language (`"en"`, `"pl"`, or `"de"`) with the highest `q` value in `Accept-Language`.
pub fn preferred_language(request: &Request) -> &'static str {
    let mut best = 0.0_f64;
    let mut language = "en";
    for item in request.headers.tokens("Accept-Language") {
        let parts: Vec<&str> = item.split(';').collect();
        let tag = parts
            .first()
            .copied()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let mut q = 1.0_f64;
        for part in parts.iter().skip(1) {
            let p = part.trim();
            if let Some(val) = p.strip_prefix("q=") {
                q = val.parse::<f64>().unwrap_or(0.0);
                if q.is_nan() {
                    q = 0.0;
                }
            }
        }
        if let Some(locale) = ui_locale_for(&tag)
            && q > best
        {
            best = q;
            language = language_code(locale);
        }
    }
    language
}

/// Escapes `&`, `<`, `>`, `"`, `'` and strips control characters (`< 0x20`, `0x7f`, C1 `0x80..0xa0`)
/// for safe HTML text/attribute interpolation.
pub fn html_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => {
                let cp = c as u32;
                if cp >= 0x20 && cp != 0x7f && !(0x80..0xa0).contains(&cp) {
                    out.push(c);
                }
            }
        }
    }
    out
}

/// True when `peer` is loopback (`127.0.0.0/8`, `::1`, or IPv4-mapped `::ffff:127.0.0.0/104`).
pub fn is_loopback_peer(peer: &HostAddress) -> bool {
    if peer.is_loopback() {
        return true;
    }
    peer.to_ipv4_address()
        .is_some_and(|v4| HostAddress::from_ipv4(v4).is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONN: ConnId = 7;
    const CHUNK: usize = 16 * 1024;
    const FLOOD: usize = 8 * 1024 * 1024;

    fn cap() -> usize {
        let p = ParserLimits::default();
        p.max_request_line + p.max_header_bytes + DRAIN_LIMIT as usize
    }

    fn polish_chunk() -> Vec<u8> {
        "ąćęłńóśźż".bytes().cycle().take(CHUNK).collect()
    }

    fn take_request(server: &mut Server) -> Option<(Reply, Request)> {
        server.take_actions().into_iter().find_map(|a| match a {
            ServerAction::Request { reply, request } => Some((reply, *request)),
            _ => None,
        })
    }

    fn take_check_headers(server: &mut Server) -> bool {
        server
            .take_actions()
            .into_iter()
            .any(|a| matches!(a, ServerAction::CheckHeaders { .. }))
    }

    /// Feeds 8 MiB in 16 KiB chunks and checks the parser buffer never grows past the cap.
    fn flood(server: &mut Server) {
        let chunk = polish_chunk();
        let mut fed = 0;
        let mut largest = 0;
        let mut first_over = None;
        while fed < FLOOD {
            server.receive(CONN, &chunk, 1);
            fed += chunk.len();
            let len = server.connections[&CONN].parser.buffer.len();
            largest = largest.max(len);
            if len > cap() && first_over.is_none() {
                first_over = Some(fed);
            }
        }
        let last = server.connections[&CONN].parser.buffer.len();
        assert!(
            first_over.is_none(),
            "parser buffer over the cap ({} bytes) first after {first_over:?} bytes fed; \
             largest {largest} bytes, {last} bytes after all {FLOOD} bytes",
            cap()
        );
        let c = server
            .connections
            .get(&CONN)
            .expect("connection kept until the transport closes");
        assert!(c.closing, "an over-cap connection must be closing");
        assert!(
            c.shut,
            "the flood past MAX_DRAIN_BYTES must shut the connection"
        );
        assert!(
            c.parser.buffer.capacity() <= cap(),
            "buffer memory kept: {}",
            c.parser.buffer.capacity()
        );
    }

    fn connect() -> Server {
        let mut server = Server::default();
        server.accept(CONN, HostAddress::parse("192.168.1.5"), 50_000, 0);
        server
    }

    #[test]
    fn in_flight_flood_is_capped_and_closes() {
        let mut server = connect();
        server.receive(
            CONN,
            b"GET /terminals/t/output?wait=25 HTTP/1.1\r\nHost: x\r\n\r\n",
            0,
        );
        assert!(take_check_headers(&mut server));
        server.headers_decision(CONN, 0, None, 0);
        let (reply, request) = take_request(&mut server).expect("request");
        assert_eq!(request.path, "/terminals/t/output");
        flood(&mut server);
        let actions = server.take_actions();
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, ServerAction::Disconnect { conn } if *conn == CONN))
        );
        assert!(!server.is_reply_alive(reply));
        assert!(!server.respond(reply, Response::text(200, "late"), 2));
        server.disconnect(CONN);
        assert_eq!(server.connection_count(), 0);
    }

    #[test]
    fn awaiting_header_decision_flood_is_capped_and_closes() {
        let mut server = connect();
        server.receive(
            CONN,
            b"POST /devices/pair HTTP/1.1\r\nHost: x\r\nContent-Length: 100000000\r\n\r\n",
            0,
        );
        assert!(take_check_headers(&mut server));
        flood(&mut server);
        // A late decision on a closed connection changes nothing.
        server.headers_decision(CONN, i64::MAX, None, 2);
        assert!(take_request(&mut server).is_none());
        server.disconnect(CONN);
        assert_eq!(server.connection_count(), 0);
    }

    #[test]
    fn small_pipelined_request_within_cap_still_works() {
        let mut server = connect();
        server.receive(CONN, b"GET /chats?wait=25 HTTP/1.1\r\nHost: x\r\n\r\n", 0);
        assert!(take_check_headers(&mut server));
        server.headers_decision(CONN, 0, None, 0);
        let (reply, _) = take_request(&mut server).expect("first request");
        // A pipelined follow-up with a Polish body, well under the cap.
        let body = "ąćęłńóśźż".repeat(100);
        let next = format!(
            "POST /notatki HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        for part in next.as_bytes().chunks(64) {
            server.receive(CONN, part, 1);
        }
        let c = server.connections.get(&CONN).expect("open");
        assert!(!c.closing);
        assert!(c.parser.buffer.len() <= cap());
        assert!(server.respond(reply, Response::text(200, "ok"), 2));
        assert!(take_check_headers(&mut server));
        server.headers_decision(CONN, 1 << 20, None, 2);
        let (reply2, request2) = take_request(&mut server).expect("pipelined request");
        assert_eq!(request2.path, "/notatki");
        assert_eq!(request2.body, body.as_bytes());
        assert!(server.respond(reply2, Response::text(200, "ok"), 3));
        assert!(!server.connections[&CONN].closing);
    }
}
