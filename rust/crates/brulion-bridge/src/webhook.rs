//! Webhooks that start a scheduled conversation (brulion-webhook) across the bridge: the
//! functions of src/core/webhook/webhook.cpp, a facade over these. Sizes cross as `usize` (the
//! facade clamps a negative one to 0); texts as UTF-8.

use brulion_webhook as webhook;

#[cxx::bridge(namespace = "brulion::rs::webhook")]
mod ffi {
    /// What a body is.
    #[derive(Debug)]
    #[repr(u8)]
    enum BodyKind {
        Empty = 0,
        Text = 1,
        Json = 2,
        Form = 3,
    }

    /// Why a body was refused.
    #[derive(Debug)]
    #[repr(u8)]
    enum BodyError {
        /// It was not refused.
        None = 0,
        TooLarge = 1,
        NotUtf8 = 2,
        Charset = 3,
        Binary = 4,
    }

    /// A request's body as the conversation gets it.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Body {
        kind: BodyKind,
        text: String,
        bytes: usize,
        cut: bool,
    }

    /// A body read, or why not (`error` is not None, `body` empty).
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct ReadResult {
        error: BodyError,
        body: Body,
    }

    /// `text` cut, and whether it was.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Cut {
        text: String,
        cut: bool,
    }

    /// A kind found by its name, or not.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct KindResult {
        found: bool,
        kind: BodyKind,
    }

    extern "Rust" {
        /// A new token from the system's secure generator (a panic, which aborts after the
        /// panic hook logged it, when the system has none to give).
        fn new_token() -> String;
        fn is_token(text: &str) -> bool;
        fn same_token(a: &str, b: &str) -> bool;
        /// The index of `given` among `known`, -1 for none.
        fn find_token(known: Vec<String>, given: &str) -> i32;
        fn token_of_path(path: &[u8]) -> String;
        fn masked(token: &str) -> String;
        fn mask_paths(text: &str) -> String;
        fn kind_name(kind: BodyKind) -> String;
        fn kind_from_name(name: &str) -> KindResult;
        fn cut_utf8(text: &str, max_bytes: usize) -> Cut;
        fn read_body(body: &[u8], content_type: &[u8]) -> ReadResult;
        fn message(prompt: &str, body: &Body, polish: bool) -> String;

        /// At most one run per interval per key; a value (copied with `copy`).
        type RateLimit;
        fn rate_limit_new(interval_ms: i64) -> Box<RateLimit>;
        fn copy(self: &RateLimit) -> Box<RateLimit>;
        fn wait(self: &RateLimit, key: &str, now_ms: i64) -> i64;
        fn ran(self: &mut RateLimit, key: &str, now_ms: i64);
        fn forget(self: &mut RateLimit, key: &str);

        /// At most `max` events per window per key; a value (copied with `copy`).
        type Window;
        fn window_new(max: usize, window_ms: i64) -> Box<Window>;
        fn copy(self: &Window) -> Box<Window>;
        fn allow(self: &mut Window, key: &str, now_ms: i64) -> bool;
    }
}

use ffi::{Body, BodyError, BodyKind, Cut, KindResult, ReadResult};

/// brulion-webhook's rate limit for C++.
#[derive(Clone, Debug)]
pub struct RateLimit(webhook::RateLimit);

/// brulion-webhook's window for C++.
#[derive(Clone, Debug)]
pub struct Window(webhook::Window);

fn kind_of(kind: BodyKind) -> webhook::BodyKind {
    match kind {
        BodyKind::Text => webhook::BodyKind::Text,
        BodyKind::Json => webhook::BodyKind::Json,
        BodyKind::Form => webhook::BodyKind::Form,
        _ => webhook::BodyKind::Empty,
    }
}

fn kind_to(kind: webhook::BodyKind) -> BodyKind {
    match kind {
        webhook::BodyKind::Empty => BodyKind::Empty,
        webhook::BodyKind::Text => BodyKind::Text,
        webhook::BodyKind::Json => BodyKind::Json,
        webhook::BodyKind::Form => BodyKind::Form,
    }
}

fn new_token() -> String {
    webhook::new_token()
}

fn is_token(text: &str) -> bool {
    webhook::is_token(text)
}

fn same_token(a: &str, b: &str) -> bool {
    webhook::same_token(a, b)
}

fn find_token(known: Vec<String>, given: &str) -> i32 {
    webhook::find_token(&known, given).map_or(-1, |i| i32::try_from(i).unwrap_or(-1))
}

fn token_of_path(path: &[u8]) -> String {
    webhook::token_of_path(path)
}

fn masked(token: &str) -> String {
    webhook::masked(token)
}

fn mask_paths(text: &str) -> String {
    webhook::mask_paths(text)
}

fn kind_name(kind: BodyKind) -> String {
    webhook::kind_name(kind_of(kind)).to_owned()
}

fn kind_from_name(name: &str) -> KindResult {
    match webhook::kind_from_name(name) {
        Some(kind) => KindResult {
            found: true,
            kind: kind_to(kind),
        },
        None => KindResult {
            found: false,
            kind: BodyKind::Empty,
        },
    }
}

fn cut_utf8(text: &str, max_bytes: usize) -> Cut {
    let (text, cut) = webhook::cut_utf8(text, max_bytes);
    Cut { text, cut }
}

fn read_body(body: &[u8], content_type: &[u8]) -> ReadResult {
    match webhook::read_body(body, content_type) {
        Ok(read) => ReadResult {
            error: BodyError::None,
            body: Body {
                kind: kind_to(read.kind),
                text: read.text,
                bytes: read.bytes,
                cut: read.cut,
            },
        },
        Err(why) => ReadResult {
            error: match why {
                webhook::BodyError::TooLarge => BodyError::TooLarge,
                webhook::BodyError::NotUtf8 => BodyError::NotUtf8,
                webhook::BodyError::Charset => BodyError::Charset,
                webhook::BodyError::Binary => BodyError::Binary,
            },
            body: Body {
                kind: BodyKind::Empty,
                text: String::new(),
                bytes: 0,
                cut: false,
            },
        },
    }
}

fn message(prompt: &str, body: &Body, polish: bool) -> String {
    let body = webhook::Body {
        kind: kind_of(body.kind),
        text: body.text.clone(),
        bytes: body.bytes,
        cut: body.cut,
    };
    webhook::message(prompt, &body, polish)
}

fn rate_limit_new(interval_ms: i64) -> Box<RateLimit> {
    Box::new(RateLimit(webhook::RateLimit::new(interval_ms)))
}

impl RateLimit {
    fn copy(&self) -> Box<RateLimit> {
        Box::new(self.clone())
    }

    fn wait(&self, key: &str, now_ms: i64) -> i64 {
        self.0.wait(key, now_ms)
    }

    fn ran(&mut self, key: &str, now_ms: i64) {
        self.0.ran(key, now_ms);
    }

    fn forget(&mut self, key: &str) {
        self.0.forget(key);
    }
}

fn window_new(max: usize, window_ms: i64) -> Box<Window> {
    Box::new(Window(webhook::Window::new(max, window_ms)))
}

impl Window {
    fn copy(&self) -> Box<Window> {
        Box::new(self.clone())
    }

    fn allow(&mut self, key: &str, now_ms: i64) -> bool {
        self.0.allow(key, now_ms)
    }
}
