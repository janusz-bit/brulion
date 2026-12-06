//! Is a newer Brulion released? (brulion-appupdate) across the bridge: the versions, GitHub's
//! answer and the check's state machine. `appupdate::*` and `UpdateChecker` in
//! src/core/appupdate/appupdate.cpp are facades over these: the C++ `UpdateChecker` keeps the
//! `QNetworkAccessManager` (R7: the host does the I/O) and asks the state machine what to send,
//! when to abort a reply and what the reply means.

use brulion_appupdate as appupdate;

#[cxx::bridge(namespace = "brulion::rs::appupdate")]
mod ffi {
    /// One request header.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Header {
        name: String,
        value: String,
    }

    /// What the host sends for a check: a GET of `url` with `headers`, no cookies loaded or
    /// saved, a transfer timeout of `timeout_ms`.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Request {
        url: String,
        headers: Vec<Header>,
        timeout_ms: u64,
    }

    /// `send` false: a check is running already, nothing to send.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Check {
        send: bool,
        request: Request,
    }

    /// A check's end: `ok` with the latest release's version in `text`, or not with the failure's
    /// detail for the log.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Outcome {
        ok: bool,
        text: String,
    }

    extern "Rust" {
        fn latest_release_api_url() -> String;
        fn release_page_url(version: &str) -> String;
        /// "v0.6.3" and "0.6.3" → "0.6.3"; "" for anything else.
        fn normalized_version(text: &str) -> String;
        fn is_newer_version(candidate: &str, current: &str) -> bool;
        /// The version in GitHub's answer about a release; "" for none.
        fn version_from_release(json: &[u8]) -> String;

        /// The check of the latest release: one request at a time.
        type Checker;
        fn checker_new(api_url: &str) -> Box<Checker>;
        /// The request to send; `send` false while a check is running.
        fn check(self: &mut Checker) -> Check;
        fn is_checking(self: &Checker) -> bool;
        fn set_max_bytes(self: &mut Checker, bytes: u64);
        /// Should the host abort a reply announcing or having received `bytes`?
        fn exceeds_limit(self: &Checker, bytes: u64) -> bool;
        /// The check's end. `status` is the HTTP status (0 for none), `has_error` and `error` the
        /// network's error, `too_large` that the host aborted the reply for its size.
        fn finish(
            self: &mut Checker,
            status: u16,
            has_error: bool,
            error: &str,
            body: &[u8],
            too_large: bool,
        ) -> Outcome;
    }
}

/// brulion-appupdate's checker, for C++.
#[derive(Debug)]
pub struct Checker(appupdate::UpdateChecker);

fn latest_release_api_url() -> String {
    appupdate::latest_release_api_url()
}

fn release_page_url(version: &str) -> String {
    appupdate::release_page_url(version)
}

fn normalized_version(text: &str) -> String {
    appupdate::normalized_version(text)
}

fn is_newer_version(candidate: &str, current: &str) -> bool {
    appupdate::is_newer_version(candidate, current)
}

fn version_from_release(json: &[u8]) -> String {
    appupdate::version_from_release(json)
}

fn checker_new(api_url: &str) -> Box<Checker> {
    Box::new(Checker(appupdate::UpdateChecker::new(api_url)))
}

impl Checker {
    fn check(&mut self) -> ffi::Check {
        match self.0.check() {
            None => ffi::Check {
                send: false,
                request: ffi::Request {
                    url: String::new(),
                    headers: Vec::new(),
                    timeout_ms: 0,
                },
            },
            Some(request) => ffi::Check {
                send: true,
                request: ffi::Request {
                    url: request.url,
                    headers: request
                        .headers
                        .into_iter()
                        .map(|(name, value)| ffi::Header { name, value })
                        .collect(),
                    timeout_ms: request.timeout_ms,
                },
            },
        }
    }

    fn is_checking(&self) -> bool {
        self.0.is_checking()
    }

    fn set_max_bytes(&mut self, bytes: u64) {
        self.0.set_max_bytes(bytes);
    }

    fn exceeds_limit(&self, bytes: u64) -> bool {
        self.0.exceeds_limit(bytes)
    }

    fn finish(
        &mut self,
        status: u16,
        has_error: bool,
        error: &str,
        body: &[u8],
        too_large: bool,
    ) -> ffi::Outcome {
        let reply = appupdate::Reply {
            status,
            error: has_error.then(|| error.to_owned()),
            body: body.to_vec(),
            too_large,
        };
        match self.0.finish(&reply) {
            Ok(text) => ffi::Outcome { ok: true, text },
            Err(text) => ffi::Outcome { ok: false, text },
        }
    }
}
