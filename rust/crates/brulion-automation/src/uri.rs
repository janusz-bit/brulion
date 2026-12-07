//! brulion:// addresses (`uri.h`, docs/UI.md "Automation"): what a link on a web page, a launcher,
//! a script, Tasker or the browser's protocol handler asks of Brulion, read into a [`Request`] —
//! and the other way round, a request written as an address ([`build_uri`]). Pure: nothing here
//! reads the clock or touches a notebook.
//!
//! ```text
//! brulion://append?page=Zakupy&heading=Dzi%C5%9B&text=Mleko
//! brulion://task?text=Zadzwoni%C4%87%20do%20mamy&remind=jutro%20o%2018&key=…
//! brulion:open?page=Projekty/Dom            ("//" is optional)
//! brulion://open/Projekty/Dom               (a path after the action: its page)
//! brulion://x-callback-url/append?…         (the x-callback-url spelling)
//! web+brulion://daily?date=wczoraj          (the browser's protocol handler)
//! ```
//!
//! The query is read as a form: "+" is a space, `%XX` are UTF-8 bytes (a literal plus is "%2B").
//! Invalid UTF-8 or a "%" without two hex digits makes the address invalid (nothing is guessed for
//! text that is written into a note). Keys are case-insensitive, a repeated key is refused.
//! Control characters other than a line break and a tab are dropped from values; "\r\n" and "\r"
//! become "\n".

use brulion_qt::eq_ignoring_case;
use brulion_util::unicode::to_lower;

use crate::qt::{left, size, trimmed};

/// The longest address read (UTF-16 units): a whole page of text fits, a megabyte does not.
pub const MAX_URI_LENGTH: usize = 100_000;
/// The longest value of one parameter once decoded (UTF-16 units); longer: `TooLong`.
pub const MAX_VALUE_LENGTH: usize = 50_000;
/// The most parameters one address may have.
pub const MAX_PARAMETERS: usize = 32;

/// What an address asks for (docs/UI.md "Automation" lists the parameters of each).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Action {
    /// A page, a heading of it, a block, a line.
    #[default]
    Open,
    /// The daily note of a day (today by default).
    Daily,
    /// A new page (optionally from a template).
    New,
    /// Text at the end of a page, a heading's section, a block's children, a daily note.
    Append,
    /// Text at the start of the same.
    Prepend,
    /// A task with a due date, a reminder or an alarm (natural-language dates).
    Task,
    /// Quick capture into today's note (a date makes a task); no text: the capture dialog.
    Capture,
    /// The search view with a query.
    Search,
    /// A view of the app (calendar, tasks, …).
    View,
    /// A command of an extension approved on this device.
    Run,
    /// Pairing with a computer's AI agents: the dialog, filled in.
    Pair,
    /// A new conversation of the AI chat with a prompt in its field (never sent).
    Chat,
}

const ACTIONS: [(Action, &str); 12] = [
    (Action::Open, "open"),
    (Action::Daily, "daily"),
    (Action::New, "new"),
    (Action::Append, "append"),
    (Action::Prepend, "prepend"),
    (Action::Task, "task"),
    (Action::Capture, "capture"),
    (Action::Search, "search"),
    (Action::View, "view"),
    (Action::Run, "run"),
    (Action::Pair, "pair"),
    (Action::Chat, "chat"),
];

const ALIASES: [(Action, &str); 4] = [
    (Action::Daily, "journal"),
    (Action::Daily, "today"),
    (Action::New, "create"),
    (Action::Run, "command"),
];

const SCHEMES: [&str; 2] = ["web+brulion:", "brulion:"];

/// The action's name in addresses ("open", "daily", "new", "append", "prepend", "task",
/// "capture", "search", "view", "run", "pair", "chat").
pub fn action_name(action: Action) -> &'static str {
    ACTIONS
        .iter()
        .find(|(a, _)| *a == action)
        .map_or("", |(_, name)| *name)
}

/// The action an address names; also the aliases "journal" and "today" (daily), "create" (new),
/// "command" (run). Case-insensitive.
pub fn action_from_name(name: &str) -> Option<Action> {
    let n = trimmed(name);
    ACTIONS
        .iter()
        .chain(ALIASES.iter())
        .find(|(_, candidate)| eq_ignoring_case(n, candidate))
        .map(|(action, _)| *action)
}

/// Every action, in the order of the documentation.
pub fn all_actions() -> Vec<Action> {
    ACTIONS.iter().map(|(action, _)| *action).collect()
}

/// Why an address could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UriError {
    #[default]
    None,
    /// Another scheme (not `brulion:` / `web+brulion:`).
    NotBrulion,
    /// Over [`MAX_URI_LENGTH`], a value over [`MAX_VALUE_LENGTH`], over [`MAX_PARAMETERS`].
    TooLong,
    /// No action named.
    NoAction,
    /// An action this version does not know.
    UnknownAction,
    /// A "%" without two hex digits, invalid UTF-8, an empty key.
    BadEncoding,
    /// A parameter given twice.
    Duplicate,
}

/// "not_brulion", "too_long", "no_action", "unknown_action", "bad_encoding", "duplicate"; "" for
/// none.
pub fn uri_error_code(error: UriError) -> &'static str {
    match error {
        UriError::None => "",
        UriError::NotBrulion => "not_brulion",
        UriError::TooLong => "too_long",
        UriError::NoAction => "no_action",
        UriError::UnknownAction => "unknown_action",
        UriError::BadEncoding => "bad_encoding",
        UriError::Duplicate => "duplicate",
    }
}

/// A read address.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Request {
    pub action: Action,
    /// Parameters as given (keys lower-case, values decoded), in the address's order — without
    /// the common ones below, which have their own fields.
    pub params: Vec<(String, String)>,
    /// `vault` (also `notebook`): the notebook by name or folder; "" = the open one.
    pub vault: String,
    /// `key`: the notebook's automation key (docs/UI.md "Automation").
    pub key: String,
    /// `x-source`: the caller's name as it gives it (shown, never trusted).
    pub source: String,
    /// `id`: a caller's request id, echoed in results and callbacks.
    pub id: String,
    /// `x-success`: an address opened after success (only with a valid key).
    pub x_success: String,
    /// `x-error`.
    pub x_error: String,
    /// `x-cancel`.
    pub x_cancel: String,
    /// "brulion" or "web+brulion".
    pub scheme: String,
}

impl Request {
    /// The first of `keys` that is given (aliases: `value(&["page", "file", "path"])`); "" when
    /// none.
    pub fn value(&self, keys: &[&str]) -> String {
        for wanted in keys {
            if let Some((_, v)) = self.params.iter().find(|(k, _)| k == wanted) {
                return v.clone();
            }
        }
        String::new()
    }

    /// Whether one of `keys` is given.
    pub fn has(&self, keys: &[&str]) -> bool {
        keys.iter()
            .any(|wanted| self.params.iter().any(|(k, _)| k == wanted))
    }

    /// Keys given that `known` does not list (a typo the caller should hear about), each once.
    pub fn unknown_keys(&self, known: &[String]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (k, _) in &self.params {
            if !known.contains(k) && !out.contains(k) {
                out.push(k.clone());
            }
        }
        out
    }
}

/// [`parse_uri`]'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedUri {
    pub request: Option<Request>,
    pub error: UriError,
    /// What was wrong (the action's name, the parameter), English, for logs.
    pub detail: String,
}

fn hex_value(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// The scheme's length (with its ':') when `text` starts with one of ours, else 0.
fn scheme_length(text: &str) -> usize {
    for scheme in SCHEMES {
        let n = scheme.len();
        if text.len() >= n && text.as_bytes()[..n].eq_ignore_ascii_case(scheme.as_bytes()) {
            return n;
        }
    }
    0
}

/// One component percent-decoded: its characters as UTF-8 bytes with every %XX replaced by its
/// byte, then read as UTF-8 (a leading byte order mark dropped, as Qt's decoder drops one, and
/// one more as the C++ does). `None` for a "%" without two hex digits or invalid UTF-8.
fn decode_component(text: &str, plus_is_space: bool) -> Option<String> {
    let raw = text.as_bytes();
    let mut bytes: Vec<u8> = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let c = raw[i];
        if c == b'%' {
            if i + 2 >= raw.len() {
                return None;
            }
            let hi = hex_value(raw[i + 1])?;
            let lo = hex_value(raw[i + 2])?;
            bytes.push(hi * 16 + lo);
            i += 2;
        } else if c == b'+' && plus_is_space {
            bytes.push(b' ');
        } else {
            bytes.push(c);
        }
        i += 1;
    }
    let decoded = String::from_utf8(bytes).ok()?;
    let once = decoded.strip_prefix('\u{feff}').unwrap_or(&decoded);
    let twice = once.strip_prefix('\u{feff}').unwrap_or(once);
    Some(twice.to_owned())
}

/// A decoded value as it is kept: line breaks as "\n", no control characters but "\n" and "\t".
fn clean_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                out.push('\n');
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
            }
            '\n' | '\t' => out.push(c),
            c if (c as u32) < 0x20 || c as u32 == 0x7f || (0x80..0xa0).contains(&(c as u32)) => {}
            c => out.push(c),
        }
    }
    out
}

/// The key a common parameter is kept under (its aliases folded), "" for an action's own one.
fn common_key(key: &str) -> &'static str {
    match key {
        "vault" | "notebook" => "vault",
        "key" => "key",
        "x-source" => "x-source",
        "id" => "id",
        "x-success" => "x-success",
        "x-error" => "x-error",
        "x-cancel" => "x-cancel",
        _ => "",
    }
}

fn is_unreserved(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_' | b'~')
}

/// The address's own decoded text, `fail`'s helper.
fn failed(error: UriError, detail: impl Into<String>) -> ParsedUri {
    ParsedUri {
        request: None,
        error,
        detail: detail.into(),
    }
}

/// Whether the address starts with "brulion:" or "web+brulion:" (any letter case) — an argument a
/// launch hands over as an address, not as a file.
pub fn is_automation_uri(text: &str) -> bool {
    scheme_length(trimmed(text)) > 0
}

/// Read `uri` (see the module's comment). Leading and trailing whitespace is ignored.
pub fn parse_uri(raw_uri: &str) -> ParsedUri {
    let uri = trimmed(raw_uri);
    let scheme = scheme_length(uri);
    if scheme == 0 {
        return failed(UriError::NotBrulion, "");
    }
    if size(uri) > MAX_URI_LENGTH {
        return failed(
            UriError::TooLong,
            format!(
                "the address has {} characters (at most {MAX_URI_LENGTH})",
                size(uri)
            ),
        );
    }
    let mut request = Request {
        scheme: to_lower(&uri[..scheme - 1]),
        ..Request::default()
    };
    let mut rest = &uri[scheme..];
    while let Some(r) = rest.strip_prefix('/') {
        rest = r;
    }
    let (path, query) = match rest.find('?') {
        Some(q) => (&rest[..q], &rest[q + 1..]),
        None => (rest, ""),
    };

    // The path: the action, then (optionally) a page path after it.
    let mut segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if segments
        .first()
        .is_some_and(|s| eq_ignoring_case(s, "x-callback-url"))
    {
        segments.remove(0);
    }
    if segments.is_empty() {
        return failed(UriError::NoAction, "");
    }
    let Some(action_text) = decode_component(segments[0], false) else {
        return failed(UriError::BadEncoding, "the action");
    };
    let Some(action) = action_from_name(&action_text) else {
        let error = if trimmed(&action_text).is_empty() {
            UriError::NoAction
        } else {
            UriError::UnknownAction
        };
        return failed(error, left(&action_text, 64));
    };
    request.action = action;
    let mut tail: Vec<String> = Vec::new();
    for segment in &segments[1..] {
        let Some(part) = decode_component(segment, false) else {
            return failed(UriError::BadEncoding, "the path");
        };
        tail.push(clean_value(&part));
    }

    let mut count = 0;
    let mut seen: Vec<String> = Vec::new();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        count += 1;
        if count > MAX_PARAMETERS {
            return failed(
                UriError::TooLong,
                format!("more than {MAX_PARAMETERS} parameters"),
            );
        }
        let (raw_key, raw_value) = match pair.find('=') {
            Some(eq) => (&pair[..eq], &pair[eq + 1..]),
            None => (pair, ""),
        };
        let (Some(key), Some(value)) = (
            decode_component(raw_key, true),
            decode_component(raw_value, true),
        ) else {
            return failed(UriError::BadEncoding, "a parameter");
        };
        let name = to_lower(trimmed(&clean_value(&key)));
        if name.is_empty() {
            return failed(UriError::BadEncoding, "a parameter without a name");
        }
        if size(&value) > MAX_VALUE_LENGTH {
            return failed(
                UriError::TooLong,
                format!(
                    "{} has {} characters (at most {MAX_VALUE_LENGTH})",
                    left(&name, 64),
                    size(&value)
                ),
            );
        }
        let common = common_key(&name);
        let seen_as = if common.is_empty() {
            name.clone()
        } else {
            common.to_owned()
        };
        if seen.contains(&seen_as) {
            return failed(UriError::Duplicate, left(&name, 64));
        }
        seen.push(seen_as);
        let v = clean_value(&value);
        let t = trimmed(&v);
        match common {
            "vault" => request.vault = t.to_owned(),
            "key" => request.key = t.to_owned(),
            "x-source" => request.source = left(t, 80).to_owned(),
            "id" => request.id = left(t, 200).to_owned(),
            "x-success" => request.x_success = t.to_owned(),
            "x-error" => request.x_error = t.to_owned(),
            "x-cancel" => request.x_cancel = t.to_owned(),
            _ => request.params.push((name, v)),
        }
    }
    if !tail.is_empty() {
        // brulion://open/Projekty/Dom: the page (a new page's title).
        let key = if request.action == Action::New {
            "title"
        } else {
            "page"
        };
        if request.has(&[key]) {
            return failed(UriError::Duplicate, key);
        }
        request.params.insert(0, (key.to_owned(), tail.join("/")));
    }
    ParsedUri {
        request: Some(request),
        error: UriError::None,
        detail: String::new(),
    }
}

/// One value percent-encoded as [`build_uri`] writes it ("%20" for a space; unreserved
/// characters and "/" as they are).
pub fn encode_value(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(value.len());
    for &c in value.as_bytes() {
        if is_unreserved(c) || c == b'/' {
            out.push(char::from(c));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(c >> 4)]));
            out.push(char::from(HEX[usize::from(c & 0xf)]));
        }
    }
    out
}

/// `request` written as an address: "brulion://<action>?<params>" with the common parameters
/// after the action's own (vault, then x-source, id, the callbacks, the key last), values
/// percent-encoded as UTF-8. `parse_uri(&build_uri(r))` gives `r` back.
pub fn build_uri(request: &Request) -> String {
    let mut params = request.params.clone();
    let mut add = |key: &str, value: &str| {
        if !value.is_empty() {
            params.push((key.to_owned(), value.to_owned()));
        }
    };
    add("vault", &request.vault);
    add("x-source", &request.source);
    add("id", &request.id);
    add("x-success", &request.x_success);
    add("x-error", &request.x_error);
    add("x-cancel", &request.x_cancel);
    add("key", &request.key);
    let scheme = if request.scheme.is_empty() {
        "brulion"
    } else {
        &request.scheme
    };
    let mut out = format!("{scheme}://{}", action_name(request.action));
    let mut separator = '?';
    for (key, value) in &params {
        out.push(separator);
        out.push_str(&encode_value(key));
        out.push('=');
        out.push_str(&encode_value(value));
        separator = '&';
    }
    out
}

/// `uri` with the value of its `key` parameter replaced by "•••" — for logs, the event log and
/// anything shown. Other text is kept as given (no decoding).
pub fn redacted_uri(uri: &str) -> String {
    let mut out = uri.to_owned();
    let Some(question) = out.find('?') else {
        return out;
    };
    let mut start = question + 1;
    while start < out.len() {
        let mut end = out[start..].find('&').map_or(out.len(), |a| start + a);
        let pair = &out[start..end];
        if let Some(eq) = pair.find('=')
            && eq + 1 < pair.len()
            && eq_ignoring_case(trimmed(&pair[..eq]), "key")
        {
            let value_start = start + eq + 1;
            out.replace_range(value_start..end, "•••");
            end = value_start + "•••".len();
        }
        start = end + 1;
    }
    out
}

/// `base` (an x-callback address) with `params` added to its query ("?" or "&" as needed, before
/// a "#fragment"), values encoded as [`encode_value`] does.
pub fn with_query(base: &str, params: &[(String, String)]) -> String {
    let (head, fragment) = match base.find('#') {
        Some(hash) => (&base[..hash], &base[hash..]),
        None => (base, ""),
    };
    let mut head = head.to_owned();
    for (key, value) in params {
        if !head.contains('?') {
            head.push('?');
        } else if !head.ends_with('?') && !head.ends_with('&') {
            head.push('&');
        }
        head.push_str(&encode_value(key));
        head.push('=');
        head.push_str(&encode_value(value));
    }
    head + fragment
}
