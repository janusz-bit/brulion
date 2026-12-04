//! Is a newer Brulion released on GitHub? — the port of the C++ core module `appupdate`
//! (`src/core/appupdate`).
//!
//! Only plain versions count ("0.6.3", "v0.6.3"): GitHub's "latest release" is never a draft or a
//! pre-release, and an answer that says otherwise, or whose tag is anything else, names no
//! version. The address of a release's page is built from its version, never taken from the
//! answer, so a wrong answer cannot send the user anywhere but this project's releases.
//!
//! [`UpdateChecker`] asks for the latest release and tells nothing else about the device: no
//! cookies, no language, the app's name without its version. At most [`MAX_BYTES`] are read, a
//! stall of [`TIMEOUT_MS`] fails.
//!
//! # No I/O (R7)
//!
//! The C++ `UpdateChecker` owns a `QNetworkAccessManager`. Here the checker is the same state
//! machine without the network: [`UpdateChecker::check`] gives the [`Request`] the host sends (or
//! nothing while one runs), [`UpdateChecker::exceeds_limit`] tells the host when to abort a reply
//! that grows too large, and [`UpdateChecker::finish`] turns the host's [`Reply`] into the
//! version or the failure's detail — the C++ `checked` and `failed` signals.
//!
//! # Where it matches Qt on purpose
//!
//! * `\d` in the version's pattern was PCRE2's ASCII digit: Arabic-Indic digits are no version.
//! * `QVersionNumber::toString()` drops leading zeros ("v01.02.003" → "1.2.3").
//! * `QJsonValue::toBool()` is true only for JSON `true`, `toString()` empty for anything but a
//!   string; a document that is not an object names no version.
//!
//! Known difference: `serde_json` refuses a document with a lone surrogate escape (`"\ud800"`),
//! which `QJsonDocument` reads; such an answer names no version here.

#![forbid(unsafe_code)]

/// The most bytes of an answer read.
pub const MAX_BYTES: u64 = 2 * 1024 * 1024;
/// A stall this long (ms) fails the check.
pub const TIMEOUT_MS: u64 = 30 * 1000;

/// GitHub's API answer about the project's latest release.
pub fn latest_release_api_url() -> String {
    "https://api.github.com/repos/janusz-bit/brulion/releases/latest".to_owned()
}

/// The page of the release of `version` ([`normalized_version`]'s form).
pub fn release_page_url(version: &str) -> String {
    format!("https://github.com/janusz-bit/brulion/releases/tag/v{version}")
}

/// The three numbers of a plain version: "v0.6.3" and "0.6.3", each part 1–9 ASCII digits.
fn parts(text: &str) -> Option<[u32; 3]> {
    let plain = text.strip_prefix('v').unwrap_or(text);
    let mut out = [0u32; 3];
    let mut count = 0;
    for part in plain.split('.') {
        if count == 3
            || part.is_empty()
            || part.len() > 9
            || !part.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        out[count] = part.parse().ok()?;
        count += 1;
    }
    (count == 3).then_some(out)
}

/// "v0.6.3" and "0.6.3" → "0.6.3"; "" for anything else ("0.7.0-rc.1", "1.2", "latest").
pub fn normalized_version(text: &str) -> String {
    parts(text).map_or_else(String::new, |[a, b, c]| format!("{a}.{b}.{c}"))
}

/// `candidate` is a later version than `current`; false when either is no plain version.
pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    match (parts(candidate), parts(current)) {
        (Some(newer), Some(base)) => newer > base,
        _ => false,
    }
}

/// The version in GitHub's answer about a release; "" when the answer is malformed, the release
/// is a draft or a pre-release, or its tag is no plain version.
pub fn version_from_release(json: &[u8]) -> String {
    let Ok(serde_json::Value::Object(release)) = serde_json::from_slice::<serde_json::Value>(json)
    else {
        return String::new();
    };
    let flag = |key: &str| {
        release
            .get(key)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    };
    if flag("draft") || flag("prerelease") {
        return String::new();
    }
    release
        .get("tag_name")
        .and_then(serde_json::Value::as_str)
        .map_or_else(String::new, normalized_version)
}

/// What the host sends for a check: a GET of `url` with these headers, no cookies loaded or saved,
/// redirects only to as safe a scheme (`NoLessSafeRedirectPolicy`), a transfer timeout of
/// [`TIMEOUT_MS`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub timeout_ms: u64,
}

/// What came back.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Reply {
    /// The HTTP status, 0 for none (a network error before any).
    pub status: u16,
    /// The network's error text, `None` for no error.
    pub error: Option<String>,
    /// The body read.
    pub body: Vec<u8>,
    /// The host aborted the reply because [`UpdateChecker::exceeds_limit`] said so.
    pub too_large: bool,
}

/// The check of the latest release: one request at a time.
#[derive(Clone, Debug)]
pub struct UpdateChecker {
    api_url: String,
    max_bytes: u64,
    checking: bool,
}

impl UpdateChecker {
    /// Asks `api_url` (tests: any address).
    pub fn new(api_url: impl Into<String>) -> Self {
        Self {
            api_url: api_url.into(),
            max_bytes: MAX_BYTES,
            checking: false,
        }
    }

    /// The request to send, `None` while a check is running (ignored, as in the C++).
    pub fn check(&mut self) -> Option<Request> {
        if self.checking {
            return None;
        }
        self.checking = true;
        Some(Request {
            url: self.api_url.clone(),
            headers: vec![
                // GitHub refuses requests without an agent.
                ("User-Agent".to_owned(), "Brulion".to_owned()),
                (
                    "Accept".to_owned(),
                    "application/vnd.github+json".to_owned(),
                ),
                ("Accept-Language".to_owned(), "*".to_owned()),
            ],
            timeout_ms: TIMEOUT_MS,
        })
    }

    pub fn is_checking(&self) -> bool {
        self.checking
    }

    pub fn set_max_bytes(&mut self, bytes: u64) {
        self.max_bytes = bytes;
    }

    /// Should the host abort a reply announcing (Content-Length) or having received `bytes`?
    pub fn exceeds_limit(&self, bytes: u64) -> bool {
        bytes > self.max_bytes
    }

    /// The check's end: the latest release's version ([`normalized_version`]'s form), or the
    /// failure's detail for the log (the size, the HTTP status, the network's error text).
    pub fn finish(&mut self, reply: &Reply) -> Result<String, String> {
        self.checking = false;
        if reply.too_large {
            return Err(format!("more than {} bytes", self.max_bytes));
        }
        if reply.status != 0 && reply.status != 200 {
            return Err(format!("HTTP {}", reply.status));
        }
        if let Some(error) = &reply.error {
            return Err(error.clone());
        }
        let version = version_from_release(&reply.body);
        if version.is_empty() {
            Err("no version in the answer".to_owned())
        } else {
            Ok(version)
        }
    }
}
