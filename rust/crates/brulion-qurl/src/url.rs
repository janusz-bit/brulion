//! A URL as `QUrl` parses, keeps and writes it (`qurl.cpp`, `qurlrecode.cpp`): the parts it
//! has, the percent-encoding it keeps them in (unreserved characters decoded, delimiters left,
//! what may not stand in a URL encoded, a stray '%' making every '%' a "%25" in tolerant mode),
//! the host normalised (IPv4 forms, IPv6, IDNA), `path(FullyDecoded)`, `toEncoded()` and
//! `toDisplayString()`. Enough of QUrl for pictures from the internet; other crates may grow it.

use brulion_qt::{HostAddress, Protocol};

use crate::idna::ace_do;

/// `QUrl::ParsingMode` (decoded mode has no use here).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParsingMode {
    Tolerant,
    Strict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Decode,
    Leave,
    Encode,
}

/// `defaultActionTable` of `qurlrecode.cpp`, for ' ' (0x20) to DEL (0x7F).
fn default_action(c: u8) -> Action {
    match c {
        b' ' | b'-' | b'.' | b'0'..=b'9' | b'A'..=b'Z' | b'_' | b'a'..=b'z' | b'~' => {
            Action::Decode
        }
        b'"' | b'%' | b'<' | b'>' | b'\\' | b'^' | b'`' | b'{' | b'|' | b'}' | 0x7f => {
            Action::Encode
        }
        _ => Action::Leave,
    }
}

/// Table changes: (character, action).
type Mods = &'static [(u8, Action)];

const ISOLATION_TAIL: [(u8, Action); 8] = [
    (b'"', Action::Decode),
    (b'<', Action::Decode),
    (b'>', Action::Decode),
    (b'^', Action::Decode),
    (b'\\', Action::Decode),
    (b'|', Action::Decode),
    (b'{', Action::Decode),
    (b'}', Action::Decode),
];
const USER_NAME_IN_ISOLATION: [(u8, Action); 15] = [
    (b':', Action::Decode),
    (b'@', Action::Decode),
    (b']', Action::Decode),
    (b'[', Action::Decode),
    (b'/', Action::Decode),
    (b'?', Action::Decode),
    (b'#', Action::Decode),
    ISOLATION_TAIL[0],
    ISOLATION_TAIL[1],
    ISOLATION_TAIL[2],
    ISOLATION_TAIL[3],
    ISOLATION_TAIL[4],
    ISOLATION_TAIL[5],
    ISOLATION_TAIL[6],
    ISOLATION_TAIL[7],
];
const USER_NAME_IN_URL: [(u8, Action); 7] = [
    (b':', Action::Encode),
    (b'@', Action::Encode),
    (b']', Action::Encode),
    (b'[', Action::Encode),
    (b'/', Action::Encode),
    (b'?', Action::Encode),
    (b'#', Action::Encode),
];

fn user_name_in_isolation() -> Mods {
    &USER_NAME_IN_ISOLATION
}
fn password_in_isolation() -> Mods {
    &USER_NAME_IN_ISOLATION[1..]
}
fn path_in_isolation() -> Mods {
    &USER_NAME_IN_ISOLATION[5..]
}
fn query_in_isolation() -> Mods {
    &USER_NAME_IN_ISOLATION[6..]
}
fn fragment_in_isolation() -> Mods {
    &USER_NAME_IN_ISOLATION[7..]
}
fn user_name_in_url() -> Mods {
    &USER_NAME_IN_URL
}
fn password_in_url() -> Mods {
    &USER_NAME_IN_URL[1..]
}
fn path_in_url() -> Mods {
    &USER_NAME_IN_URL[5..]
}

/// `QUrl::ComponentFormattingOptions` the recoder reads.
#[derive(Debug, Clone, Copy, Default)]
struct Encoding {
    encode_spaces: bool,
    encode_unicode: bool,
}

fn is_hex(c: u16) -> bool {
    matches!(c, 0x30..=0x39 | 0x41..=0x46 | 0x61..=0x66)
}

fn nibble(c: u16) -> u16 {
    if c >= u16::from(b'a') {
        c - u16::from(b'a') + 10
    } else if c >= u16::from(b'A') {
        c - u16::from(b'A') + 10
    } else {
        c - u16::from(b'0')
    }
}

fn hex_upper(n: u16) -> u16 {
    u16::from(b"0123456789ABCDEF"[usize::from(n & 0xf)])
}

fn to_upper_hex(c: u16) -> u16 {
    if c < 0x60 { c } else { c - 0x20 }
}

/// The character `%XX` at `at` stands for, `None` when it is no such sequence.
fn decoded_at(units: &[u16], at: usize) -> Option<u16> {
    let (c1, c2) = (*units.get(at + 1)?, *units.get(at + 2)?);
    (is_hex(c1) && is_hex(c2)).then(|| nibble(c1) << 4 | nibble(c2))
}

/// A UTF-8 sequence of `%XX`s from `at` (its first byte `first`): the character and how many
/// units it took — `QUtf8Functions::fromUtf8` with `QUrlUtf8Traits` (no non-characters).
fn utf8_at(units: &[u16], at: usize, first: u16) -> Option<(char, usize)> {
    let first = u8::try_from(first).ok()?;
    let need = match first {
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return None,
    };
    let mut bytes = vec![first];
    for k in 1..need {
        let p = at + 3 * k;
        if units.get(p) != Some(&u16::from(b'%')) {
            return None;
        }
        bytes.push(u8::try_from(decoded_at(units, p)?).ok()?);
    }
    let c = std::str::from_utf8(&bytes).ok()?.chars().next()?;
    let cp = u32::from(c);
    // QUrlUtf8Traits: allowNonCharacters = false.
    if (0xFDD0..=0xFDEF).contains(&cp) || (cp & 0xFFFE) == 0xFFFE {
        return None;
    }
    Some((c, 3 * need))
}

/// `recode()` of `qurlrecode.cpp` over UTF-16 units; `None` when nothing changed.
fn recode(
    input: &[u16],
    encoding: Encoding,
    table: &[Action; 96],
    retry_bad_encoding: bool,
) -> Option<Vec<u16>> {
    let mut out: Vec<u16> = Vec::with_capacity(input.len() + 8);
    let mut changed = false;
    let mut action = Action::Encode;
    let mut i = 0;
    while i < input.len() {
        let c = input[i];
        if c < 0x20 {
            action = Action::Encode;
        }
        if (0x20..0x80).contains(&c) {
            action = table[usize::from(c - 0x20)];
            if action != Action::Encode {
                out.push(c);
                i += 1;
                continue;
            }
        }
        // non-trivial
        let decoded;
        if c == u16::from(b'%') && retry_bad_encoding {
            out.extend([u16::from(b'%'), u16::from(b'2'), u16::from(b'5')]);
            changed = true;
            i += 1;
            continue;
        } else if c == u16::from(b'%') {
            let Some(d) = (i + 2 < input.len())
                .then(|| decoded_at(input, i))
                .flatten()
            else {
                return recode(input, encoding, table, true).or_else(|| Some(input.to_vec()));
            };
            decoded = d;
            if decoded >= 0x80 {
                if !encoding.encode_unicode
                    && let Some((ch, took)) = utf8_at(input, i, decoded)
                {
                    let mut buf = [0u16; 2];
                    out.extend_from_slice(ch.encode_utf16(&mut buf));
                    changed = true;
                    i += took;
                    continue;
                }
                action = Action::Leave;
            } else if decoded >= 0x20 {
                action = table[usize::from(decoded - 0x20)];
            }
        } else {
            decoded = c;
            if decoded >= 0x80 && encoding.encode_unicode {
                // The UTF-8 of the character (a pair of surrogates together).
                let (ch, took) = match char::decode_utf16(input[i..].iter().copied()).next() {
                    Some(Ok(ch)) => (ch, ch.len_utf16()),
                    _ => ('\u{fffd}', 1),
                };
                let mut buf = [0u8; 4];
                for &b in ch.encode_utf8(&mut buf).as_bytes() {
                    out.extend([
                        u16::from(b'%'),
                        hex_upper(u16::from(b) >> 4),
                        hex_upper(u16::from(b)),
                    ]);
                }
                changed = true;
                i += took;
                continue;
            } else if decoded >= 0x80 {
                out.push(c);
                i += 1;
                continue;
            }
        }
        if c == u16::from(b'%') && action != Action::Decode {
            let (h1, h2) = (input[i + 1], input[i + 2]);
            if to_upper_hex(h1) != h1 || to_upper_hex(h2) != h2 {
                changed = true;
            }
            out.extend([u16::from(b'%'), to_upper_hex(h1), to_upper_hex(h2)]);
            i += 3;
        } else if c == u16::from(b'%') {
            out.push(decoded);
            changed = true;
            i += 3;
        } else {
            out.extend([u16::from(b'%'), hex_upper(c >> 4), hex_upper(c)]);
            changed = true;
            i += 1;
        }
    }
    changed.then_some(out)
}

/// `qt_urlRecode(appendTo, in, encoding, mods)`: the recoded text, `None` when it stays as it is.
fn url_recode(input: &str, encoding: Encoding, mods: Mods) -> Option<String> {
    let mut table = [Action::Leave; 96];
    for (i, slot) in table.iter_mut().enumerate() {
        *slot = default_action(0x20 + i as u8);
    }
    if encoding.encode_spaces {
        table[0] = Action::Encode;
    }
    for &(c, a) in mods {
        table[usize::from(c - 0x20)] = a;
    }
    let units: Vec<u16> = input.encode_utf16().collect();
    recode(&units, encoding, &table, false).map(|u| String::from_utf16_lossy(&u))
}

fn recoded(input: &str, encoding: Encoding, mods: Mods) -> String {
    url_recode(input, encoding, mods).unwrap_or_else(|| input.to_owned())
}

/// `decode()` of `qurlrecode.cpp` (FullyDecoded): every `%XX` its byte as a character (≥ 0x80
/// U+FFFD); a text with a stray '%' comes back as it is.
fn fully_decoded(input: &str) -> String {
    let units: Vec<u16> = input.encode_utf16().collect();
    let mut out: Vec<u16> = Vec::with_capacity(units.len());
    let mut i = 0;
    while i < units.len() {
        if units[i] == u16::from(b'%') {
            match decoded_at(&units, i) {
                Some(d) if i + 2 < units.len() => {
                    out.push(if d >= 0x80 { 0xFFFD } else { d });
                    i += 3;
                    continue;
                }
                _ => return input.to_owned(),
            }
        }
        out.push(units[i]);
        i += 1;
    }
    String::from_utf16_lossy(&out)
}

/// A URL (`QUrl`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Url {
    scheme: String,
    user_name: Option<String>,
    password: Option<String>,
    /// As QUrl keeps it: "[…]" for IPv6, else the name as `qt_ACE_do` normalises it.
    host: String,
    host_present: bool,
    port: i32,
    path: String,
    query: Option<String>,
    fragment: Option<String>,
    scheme_present: bool,
    error: bool,
}

/// `validateComponent`: the characters a component may not have in strict mode.
fn component_valid(text: &str, user_info: bool) -> bool {
    let units: Vec<u16> = text.encode_utf16().collect();
    for (i, &uc) in units.iter().enumerate() {
        if uc >= 0x80 {
            continue;
        }
        let c = uc as u8;
        if (c == b'%' && (units.len() < i + 3 || !is_hex(units[i + 1]) || !is_hex(units[i + 2])))
            || c <= 0x20
            || b"\"<>\\^`{|}\x7f".contains(&c)
            || (user_info && b"/?#[]@".contains(&c))
        {
            return false;
        }
    }
    true
}

fn host_component_valid(text: &str) -> bool {
    component_valid(text, false)
}

impl Url {
    /// `QUrl(text, mode)`.
    pub fn parse(text: &str, mode: ParsingMode) -> Url {
        let mut u = Url {
            port: -1,
            ..Url::default()
        };
        if text.is_empty() {
            return u;
        }
        let b = text.as_bytes();
        let (mut colon, mut question, mut hash) = (None, None, None);
        for (i, &c) in b.iter().enumerate() {
            if c == b'#' {
                hash = Some(i);
                break;
            }
            if question.is_none() {
                if c == b':' && colon.is_none() {
                    colon = Some(i);
                } else if c == b'?' {
                    question = Some(i);
                }
            }
        }
        let mut hier_start = 0;
        if let Some(colon) = colon
            && u.set_scheme(&text[..colon])
        {
            hier_start = colon + 1;
        }
        let hier_end = question
            .unwrap_or(text.len())
            .min(hash.unwrap_or(text.len()));
        let path_start = if hier_end >= hier_start + 2 && &b[hier_start..hier_start + 2] == b"//" {
            let authority_end = b[hier_start + 2..hier_end]
                .iter()
                .position(|&c| c == b'/')
                .map_or(hier_end, |p| hier_start + 2 + p);
            u.set_authority(&text[hier_start + 2..authority_end], mode);
            authority_end
        } else {
            hier_start
        };
        u.path = recoded(
            &text[path_start..hier_end],
            Encoding::default(),
            path_in_isolation(),
        );
        if let Some(q) = question
            && hash.is_none_or(|h| q < h)
        {
            u.query = Some(recoded(
                &text[q + 1..hash.unwrap_or(text.len())],
                Encoding::default(),
                query_in_isolation(),
            ));
        }
        if let Some(h) = hash {
            u.fragment = Some(recoded(
                &text[h + 1..],
                Encoding::default(),
                fragment_in_isolation(),
            ));
        }
        if u.error || mode == ParsingMode::Tolerant {
            return u;
        }
        if !component_valid(&text[path_start..hier_end], false) {
            u.error = true;
            return u;
        }
        if let Some(q) = question
            && hash.is_none_or(|h| q < h)
            && !component_valid(&text[q + 1..hash.unwrap_or(text.len())], false)
        {
            u.error = true;
            return u;
        }
        if let Some(h) = hash
            && !component_valid(&text[h + 1..], false)
        {
            u.error = true;
        }
        u
    }

    /// `QUrl(text)`: tolerant.
    pub fn new(text: &str) -> Url {
        Url::parse(text, ParsingMode::Tolerant)
    }

    fn set_scheme(&mut self, value: &str) -> bool {
        if value.is_empty() {
            return false;
        }
        for (i, c) in value.bytes().enumerate() {
            let ok = c.is_ascii_alphabetic()
                || (i > 0 && (c.is_ascii_digit() || matches!(c, b'+' | b'-' | b'.')));
            if !ok {
                return false;
            }
        }
        self.scheme = value.to_ascii_lowercase();
        self.scheme_present = true;
        true
    }

    fn set_authority(&mut self, auth: &str, mode: ParsingMode) {
        self.port = -1;
        // (An authority, even empty, means a host is there.)
        self.host_present = true;
        if auth.is_empty() {
            return;
        }
        let mut from = 0;
        let end = auth.len();
        if let Some(at) = auth.find('@') {
            let info = &auth[..at];
            match info.find(':') {
                None => {
                    self.user_name =
                        Some(recoded(info, Encoding::default(), user_name_in_isolation()));
                    self.password = None;
                }
                Some(c) => {
                    self.user_name = Some(recoded(
                        &info[..c],
                        Encoding::default(),
                        user_name_in_isolation(),
                    ));
                    self.password = Some(recoded(
                        &info[c + 1..],
                        Encoding::default(),
                        password_in_isolation(),
                    ));
                }
            }
            if mode == ParsingMode::Strict && !component_valid(info, true) {
                self.error = true;
                self.clear_authority();
                return;
            }
            from = at + 1;
        }
        let mut colon = auth[from..].rfind(':').map(|c| from + c);
        if let Some(c) = colon
            && auth.as_bytes().get(from) == Some(&b'[')
        {
            match auth[from..].find(']') {
                Some(close) if from + close <= c => {}
                _ => colon = None,
            }
        }
        if let Some(c) = colon
            && c < end - 1
        {
            // (Qt's unsigned long wraps: a port of 2^64 + 1 is 1.)
            let digits = &auth[c + 1..];
            let value = digits.bytes().try_fold(0u64, |x, d| {
                d.is_ascii_digit()
                    .then(|| x.wrapping_mul(10).wrapping_add(u64::from(d - b'0')))
            });
            match value {
                Some(p) if p <= 0xFFFF => self.port = p as i32,
                _ => {
                    self.error = true;
                    if mode == ParsingMode::Strict {
                        self.clear_authority();
                        return;
                    }
                }
            }
        }
        let host_end = colon.unwrap_or(end).min(end);
        let host = &auth[from..host_end];
        self.set_host(host, mode);
        if mode == ParsingMode::Strict && !host_component_valid(host) {
            self.error = true;
            self.host.clear();
        }
    }

    fn clear_authority(&mut self) {
        self.user_name = None;
        self.password = None;
        self.host.clear();
        self.port = -1;
    }

    fn set_host(&mut self, value: &str, mode: ParsingMode) -> bool {
        self.host.clear();
        self.host_present = true;
        if value.is_empty() {
            return true;
        }
        if let Some(inner) = value.strip_prefix('[') {
            let Some(inner) = inner.strip_suffix(']') else {
                self.error = true;
                return false;
            };
            if value.len() > 5 && inner.starts_with('v') {
                return match parse_ip_future(inner, mode) {
                    Some(host) => {
                        self.host = host;
                        true
                    }
                    None => {
                        self.error = true;
                        false
                    }
                };
            } else if inner.starts_with('v') {
                self.error = true;
            }
            return match parse_ip6_host(inner, mode) {
                Some(host) => {
                    self.host = host;
                    true
                }
                None => {
                    self.error = true;
                    false
                }
            };
        }
        if let Some(v4) = parse_ip4(value) {
            self.host = v4;
            return true;
        }
        if mode == ParsingMode::Tolerant
            && let Some(s) = url_recode(value, Encoding::default(), &[])
        {
            if s.contains('%') {
                self.error = true;
                return false;
            }
            return self.set_host(&s, ParsingMode::Strict);
        }
        match ace_do(value, false, true) {
            None => {
                self.error = true;
                false
            }
            Some(s) => {
                self.host = parse_ip4(&s).unwrap_or(s);
                true
            }
        }
    }

    /// `QUrl::isValid()`.
    pub fn is_valid(&self) -> bool {
        let empty = !self.scheme_present
            && !self.host_present
            && self.user_name.is_none()
            && self.query.is_none()
            && self.fragment.is_none()
            && self.port == -1
            && self.path.is_empty();
        if empty || self.error {
            return false;
        }
        let p = self.path.as_bytes();
        if p.is_empty() {
            return true;
        }
        if p[0] == b'/' {
            return self.host_present || p.len() == 1 || p[1] != b'/';
        }
        if self.host_present {
            return false;
        }
        if self.scheme_present {
            return true;
        }
        for &c in p {
            if c == b'/' {
                return true;
            }
            if c == b':' {
                return false;
            }
        }
        true
    }

    /// `QUrl::scheme()`: lower case.
    pub fn scheme(&self) -> &str {
        &self.scheme
    }

    /// `QUrl::host()` (fully decoded): an IPv6 address without its brackets (its zone after a
    /// '%'), a name in Unicode only for a whitelisted top-level domain.
    pub fn host(&self) -> String {
        match self
            .host
            .strip_prefix('[')
            .and_then(|h| h.strip_suffix(']'))
        {
            Some(inner) => fully_decoded(inner),
            None => self.host.clone(),
        }
    }

    /// Whether `QUrl::userInfo()` is not empty: a user name, or a password (even an empty one
    /// after its ':' — "u:" has the user info "u:").
    pub fn has_user_info(&self) -> bool {
        self.user_name
            .as_deref()
            .is_some_and(|name| !name.is_empty())
            || self.password.is_some()
    }

    /// `QUrl::port()`: -1 when none.
    pub fn port(&self) -> i32 {
        self.port
    }

    /// `QUrl::userName(QUrl::FullyDecoded)`.
    pub fn user_name(&self) -> String {
        self.user_name
            .as_deref()
            .map(fully_decoded)
            .unwrap_or_default()
    }

    /// `QUrl::password(QUrl::FullyDecoded)`.
    pub fn password(&self) -> String {
        self.password
            .as_deref()
            .map(fully_decoded)
            .unwrap_or_default()
    }

    /// `QUrl::path(QUrl::FullyDecoded)`.
    pub fn path_decoded(&self) -> String {
        fully_decoded(&self.path)
    }

    /// `QUrl::hasFragment()`.
    pub fn has_fragment(&self) -> bool {
        self.fragment.is_some()
    }

    /// `QUrl::fragment(QUrl::FullyDecoded)`.
    pub fn fragment_decoded(&self) -> String {
        self.fragment
            .as_deref()
            .map(fully_decoded)
            .unwrap_or_default()
    }

    /// `QUrl::path(QUrl::FullyEncoded)`.
    pub fn path_fully_encoded(&self) -> String {
        recoded(
            &self.path,
            Encoding {
                encode_spaces: true,
                encode_unicode: true,
            },
            path_in_url(),
        )
    }

    /// `QUrl::path().endsWith(u'/')` (an encoded "%2F" is no slash).
    pub fn path_ends_with_slash(&self) -> bool {
        self.path.ends_with('/')
    }

    /// `QUrl::adjusted(QUrl::NormalizePathSegments).path(QUrl::FullyEncoded)`: "." and ".."
    /// segments resolved as RFC 3986 resolves them (`qt_normalizePathSegments` in URL mode:
    /// repeated slashes kept but for a file URL), then every part percent-encoded.
    pub fn normalized_path_fully_encoded(&self) -> String {
        let path = normalize_path_segments(&self.path, !self.is_local_file());
        recoded(
            &path,
            Encoding {
                encode_spaces: true,
                encode_unicode: true,
            },
            path_in_url(),
        )
    }

    /// `QUrl::isLocalFile()`: the scheme is "file".
    pub fn is_local_file(&self) -> bool {
        self.scheme == "file"
    }

    /// `QUrl::toLocalFile()` (Unix): the decoded path, "//host" before it when there is a host;
    /// "" for a URL of another scheme.
    pub fn to_local_file(&self) -> String {
        if !self.is_local_file() {
            return String::new();
        }
        let path = self.path_decoded();
        let host = self.host();
        if host.is_empty() {
            return path;
        }
        let mut out = format!("//{host}");
        if !path.is_empty() && !path.starts_with('/') {
            out.push('/');
        }
        out + &path
    }

    fn has_authority(&self) -> bool {
        self.host_present || self.user_name.is_some() || self.port != -1
    }

    fn to_string_with(&self, encoding: Encoding, remove_password: bool, ace_host: bool) -> String {
        if !self.is_valid() {
            return String::new();
        }
        let mut url = String::new();
        if self.scheme_present {
            url += &self.scheme;
            url.push(':');
        }
        if self.has_authority() {
            url += "//";
            if let Some(user) = &self.user_name {
                url += &recoded(user, encoding, user_name_in_url());
                if let Some(password) = self.password.as_ref().filter(|_| !remove_password) {
                    url.push(':');
                    url += &recoded(password, encoding, password_in_url());
                }
                url.push('@');
            } else if let Some(password) = self.password.as_ref().filter(|_| !remove_password) {
                url.push(':');
                url += &recoded(password, encoding, password_in_url());
                url.push('@');
            }
            if self.host.starts_with('[') || !ace_host {
                url += &self.host;
            } else if !self.host.is_empty() {
                url += &ace_do(&self.host, true, false).unwrap_or_default();
            }
            if self.port != -1 {
                url += &format!(":{}", self.port);
            }
        } else if self.scheme == "file" && self.path.starts_with('/') {
            // (The XDG file URI spec's three slashes.)
            url += "//";
        }
        url += &recoded(&self.path, encoding, path_in_url());
        if let Some(q) = &self.query {
            url.push('?');
            url += &recoded(q, encoding, &USER_NAME_IN_URL[6..]);
        }
        if let Some(f) = &self.fragment {
            url.push('#');
            url += &recoded(
                f,
                encoding,
                if ace_host {
                    &USER_NAME_IN_URL[6..]
                } else {
                    &[]
                },
            );
        }
        url
    }

    /// `QUrl::setPath(path)` (its default, DecodedMode: a '%' is a character).
    pub fn set_path_decoded(&mut self, path: &str) {
        self.path = recoded(
            &path.replace('%', "%25"),
            Encoding::default(),
            path_in_isolation(),
        );
    }

    /// `QUrl::path()` (PrettyDecoded).
    pub fn path_pretty(&self) -> String {
        recoded(&self.path, Encoding::default(), path_in_url())
    }

    /// `QUrl::setQuery(text)` (tolerant): the text as the user typed it.
    pub fn set_query(&mut self, query: &str) {
        self.query = Some(recoded(query, Encoding::default(), query_in_isolation()));
    }

    /// `QUrl::hasQuery()`.
    pub fn has_query(&self) -> bool {
        self.query.is_some()
    }

    /// `QUrl::query()` (PrettyDecoded), `None` when the URL has no query.
    pub fn query_pretty(&self) -> Option<String> {
        self.query
            .as_deref()
            .map(|q| recoded(q, Encoding::default(), &USER_NAME_IN_URL[6..]))
    }

    /// `QUrl::setFragment(text)` (tolerant); `None` takes it away.
    pub fn set_fragment(&mut self, fragment: Option<&str>) {
        self.fragment = fragment.map(|f| recoded(f, Encoding::default(), fragment_in_isolation()));
    }

    /// `QUrl::fragment()` (PrettyDecoded).
    pub fn fragment_pretty(&self) -> String {
        self.fragment
            .as_deref()
            .map(|f| recoded(f, Encoding::default(), &[]))
            .unwrap_or_default()
    }

    /// `QUrl::isRelative()`: no scheme.
    pub fn is_relative(&self) -> bool {
        !self.scheme_present
    }

    /// `QUrlPrivate::mergePaths` (RFC 3986 §5.2.3): `relative` after the last '/' of this path.
    fn merge_paths(&self, relative: &str) -> String {
        let mut merged = if !self.host.is_empty() && self.path.is_empty() {
            "/".to_owned()
        } else {
            self.path[..self.path.rfind('/').map_or(0, |i| i + 1)].to_owned()
        };
        merged.push_str(relative);
        merged
    }

    /// `QUrl::resolved(relative)` (RFC 3986 §5.2): `relative` against this URL as its base; "."
    /// and ".." segments of the result's path are removed. For a valid base.
    pub fn resolved(&self, relative: &Url) -> Url {
        let mut t = if relative.scheme_present || relative.has_authority() {
            let mut t = relative.clone();
            if !relative.scheme_present {
                t.scheme = self.scheme.clone();
                t.scheme_present = self.scheme_present;
            }
            t
        } else {
            let mut t = Url {
                port: self.port,
                user_name: self.user_name.clone(),
                password: self.password.clone(),
                host: self.host.clone(),
                host_present: self.host_present,
                scheme: self.scheme.clone(),
                scheme_present: self.scheme_present,
                ..Url::default()
            };
            if relative.path.is_empty() {
                t.path = self.path.clone();
                if relative.query.is_some() {
                    t.query = relative.query.clone();
                } else if self.query.is_some() {
                    t.query = self.query.clone();
                }
            } else {
                t.path = if relative.path.starts_with('/') {
                    relative.path.clone()
                } else {
                    self.merge_paths(&relative.path)
                };
                t.query = relative.query.clone();
            }
            t
        };
        t.fragment = relative.fragment.clone();
        t.path = normalize_path_segments(&t.path, true);
        t
    }

    /// `QUrl::userInfo().isEmpty()`.
    pub fn user_info_is_empty(&self) -> bool {
        self.user_name.as_deref().is_none_or(str::is_empty)
            && self.password.as_deref().is_none_or(str::is_empty)
    }

    /// `QUrl::toEncoded()` (as text: it is ASCII): every part percent-encoded, the host in ACE.
    pub fn to_encoded(&self) -> String {
        self.to_string_with(
            Encoding {
                encode_spaces: true,
                encode_unicode: true,
            },
            false,
            true,
        )
    }

    /// `QUrl::toString(QUrl::PrettyDecoded | options)` with `RemoveUserInfo`, `RemoveQuery` and
    /// `RemoveFragment` as asked: the address as a person reads it ("" for an invalid URL).
    pub fn to_string_removing(&self, user_info: bool, query: bool, fragment: bool) -> String {
        let mut url = self.clone();
        if user_info {
            url.user_name = None;
            url.password = None;
        }
        if query {
            url.query = None;
        }
        if fragment {
            url.fragment = None;
        }
        url.to_string_with(Encoding::default(), false, false)
    }

    /// `QUrl::toDisplayString()`: readable, without the password.
    pub fn to_display_string(&self) -> String {
        self.to_string_with(Encoding::default(), true, false)
    }
}

/// `QIPAddressUtils::parseIp4` (inet_aton's forms: "127.1", "0x7f.1", "2130706433"), as
/// QUrl writes it back; `None` when `text` is no IPv4 address.
fn parse_ip4(text: &str) -> Option<String> {
    if text.is_empty()
        || text.contains(':')
        || text.bytes().any(|b| b.is_ascii_whitespace() || b >= 0x7f)
    {
        return None;
    }
    let a = HostAddress::parse(text);
    (a.protocol() == Protocol::IPv4).then(|| a.to_string())
}

/// `parseIpFuture`: the inside of "[v…]" as QUrl keeps it ("[vX.…]", the version's hex digit
/// upper-cased), `None` when it is none.
fn parse_ip_future(inner: &str, mode: ParsingMode) -> Option<String> {
    let b = inner.as_bytes();
    if b.len() < 3 || b[2] != b'.' || !b[1].is_ascii_hexdigit() {
        return None;
    }
    let mut host = format!("[v{}.", char::from(b[1]).to_ascii_uppercase());
    let rest = &inner[3..];
    let rest = if mode == ParsingMode::Tolerant {
        match url_recode_fully_decoded(rest) {
            Some(d) => d,
            None => rest.to_owned(),
        }
    } else {
        rest.to_owned()
    };
    for c in rest.chars() {
        if c.is_ascii_alphanumeric() || "!$&'()*+,;=:-._~".contains(c) {
            host.push(c);
        } else {
            return None;
        }
    }
    host.push(']');
    Some(host)
}

/// `qt_urlRecode(…, FullyDecoded)`: `None` when there is nothing to decode.
fn url_recode_fully_decoded(input: &str) -> Option<String> {
    input.contains('%').then(|| fully_decoded(input))
}

/// The inside of an IPv6 host's brackets as QUrl keeps it ("[…]"), `None` when it is none.
fn parse_ip6_host(inner: &str, mode: ParsingMode) -> Option<String> {
    let decoded = if mode == ParsingMode::Tolerant {
        recoded(inner, Encoding::default(), &[(b':', Action::Decode)])
    } else {
        inner.to_owned()
    };
    let (address, zone) = match decoded.find("%25") {
        Some(at) if decoded.rfind("%25") == Some(at) => {
            let zone = &decoded[at + 3..];
            if zone.is_empty() {
                return None;
            }
            (&decoded[..at], Some(zone))
        }
        _ => (decoded.as_str(), None),
    };
    if address.is_empty()
        || !address.contains(':')
        || address
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b >= 0x7f || b == b'%')
    {
        return None;
    }
    let a = HostAddress::parse(address);
    if a.protocol() != Protocol::IPv6 {
        return None;
    }
    let mut host = format!("[{}", HostAddress::from_ipv6(a.to_ipv6_address()));
    if let Some(zone) = zone {
        host += "%25";
        host += zone;
    }
    host.push(']');
    Some(host)
}

/// `QUrl::fromPercentEncoding(text.toUtf8())`: every '%' with two characters after it the byte
/// they make (a character that is no hex digit counts as -1, as `QByteArray::fromPercentEncoding`
/// takes it), the bytes then read as UTF-8 (`QString::fromUtf8`: one U+FFFD per bad byte, a
/// leading byte order mark dropped) — `brulion_qt::percent_decoded`.
pub fn from_percent_encoding(text: &str) -> String {
    brulion_qt::percent_decoded(text)
}

/// `qt_normalizePathSegments` (qdir.cpp) in URL mode on Unix: `remote` for any URL but a
/// file URL (its repeated slashes stay; a ".." above the root is dropped).
fn normalize_path_segments(path: &str, remote: bool) -> String {
    let p = path.as_bytes();
    let n = p.len();
    let prefix = usize::from(p.first() == Some(&b'/'));
    // findStartOfNonNormalizedPath
    let mut i = prefix;
    let mut last_was_slash = true;
    while i < n {
        if last_was_slash && p[i] == b'.' {
            if i + 1 == n || p[i + 1] == b'/' {
                break;
            }
            if p[i + 1] == b'.' && (i + 2 == n || p[i + 2] == b'/') {
                break;
            }
        }
        if !remote && last_was_slash && p[i] == b'/' && i > 0 {
            i -= 1;
            break;
        }
        last_was_slash = p[i] == b'/';
        i += 1;
    }
    if i == n {
        return path.to_owned();
    }
    let mut out_buf: Vec<u8> = p.to_vec();
    let at = |k: usize| if k < n { p[k] } else { 0 };
    let mut start = prefix;
    let mut out = i;
    let mut inp = i;
    loop {
        if at(inp) == b'/' {
            out_buf[out] = b'/';
            out += 1;
            inp += 1;
            while inp < n && p[inp] == b'/' {
                if remote {
                    out_buf[out] = b'/';
                    out += 1;
                }
                inp += 1;
            }
        }
        let dot = at(inp) == b'.' && (inp + 1 == n || at(inp + 1) == b'/');
        let dot_dot =
            !dot && at(inp) == b'.' && at(inp + 1) == b'.' && (inp + 2 == n || at(inp + 2) == b'/');
        if !dot && !dot_dot {
            while inp < n && p[inp] != b'/' {
                out_buf[out] = p[inp];
                out += 1;
                inp += 1;
            }
            if inp < n {
                continue;
            }
            break;
        }
        if dot_dot {
            if out == start && !remote {
                out_buf[out] = b'.';
                out_buf[out + 1] = b'.';
                out += 2;
                if inp + 2 != n {
                    out_buf[out] = b'/';
                    out += 1;
                    inp += 1;
                }
                start = out;
                inp += 2;
                if inp < n {
                    continue;
                }
                break;
            }
            if out > start {
                out -= 1;
            }
            while out > start && out_buf[out - 1] != b'/' {
                out -= 1;
            }
            inp += 2;
        } else {
            inp += 1;
        }
        if inp != n && out > start && out_buf[out - 1] == b'/' {
            out -= 1;
        }
        if out == start {
            if inp != n && at(inp) == b'/' {
                inp += 1;
            }
            while prefix == 0 && inp != n && at(inp) == b'/' {
                inp += 1;
            }
        }
        if inp >= n {
            break;
        }
    }
    out_buf.truncate(out);
    let mut result = String::from_utf8(out_buf).unwrap_or_default();
    if !remote && result.is_empty() {
        result = ".".to_owned();
    }
    result
}

/// A component as `QUrlQuery` hands it back (PrettyDecoded): escapes of unreserved characters
/// and of UTF-8 decoded, the others kept.
pub(crate) fn pretty_component(text: &str) -> String {
    recoded(text, Encoding::default(), &[])
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// RFC 3986 §5.2.4 `remove_dot_segments`, written from the RFC's steps A–E.
    fn remove_dot_segments(path: &str) -> String {
        fn drop_last_segment(output: &mut String) {
            match output.rfind('/') {
                Some(at) => output.truncate(at),
                None => output.clear(),
            }
        }
        let mut input = path.to_owned();
        let mut output = String::new();
        while !input.is_empty() {
            if input.starts_with("../") {
                input.drain(..3);
            } else if input.starts_with("./") {
                input.drain(..2);
            } else if input.starts_with("/./") {
                input.replace_range(..3, "/");
            } else if input == "/." {
                input = "/".to_owned();
            } else if input.starts_with("/../") {
                input.replace_range(..4, "/");
                drop_last_segment(&mut output);
            } else if input == "/.." {
                input = "/".to_owned();
                drop_last_segment(&mut output);
            } else if input == "." || input == ".." {
                input.clear();
            } else {
                let from = usize::from(input.starts_with('/'));
                let end = input[from..].find('/').map_or(input.len(), |p| p + from);
                output.push_str(&input[..end]);
                input.drain(..end);
            }
        }
        output
    }

    fn segment() -> impl Strategy<Value = String> {
        prop_oneof![
            Just(String::new()),
            Just(".".to_owned()),
            Just("..".to_owned()),
            Just("...".to_owned()),
            Just(".a".to_owned()),
            Just("a.".to_owned()),
            Just("ż".to_owned()),
            "[a-c]{1,3}",
            "[a-z.ąćęłńóśźż=;]{0,4}",
        ]
    }

    /// A path of any segments (empty ones too: "//"), absolute or not.
    fn path() -> impl Strategy<Value = String> {
        (any::<bool>(), prop::collection::vec(segment(), 0..8)).prop_map(|(absolute, segs)| {
            let joined = segs.join("/");
            if absolute {
                format!("/{joined}")
            } else {
                joined
            }
        })
    }

    /// A path of segments without empty ones (no "//"), absolute or not.
    fn path_without_empty_segments() -> impl Strategy<Value = String> {
        (any::<bool>(), prop::collection::vec(segment(), 0..8)).prop_map(|(absolute, segs)| {
            let joined = segs
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("/");
            if absolute {
                format!("/{joined}")
            } else {
                joined
            }
        })
    }

    /// `qt_normalizePathSegments` in remote mode against the rows of Qt's own tests
    /// (`tst_QUrl::normalizeRemotePaths`, `tst_QUrl::comparison`) and the TODO's edge cases —
    /// each also what RFC 3986 gives.
    #[test]
    fn remote_rows() {
        for (path, normalized) in [
            ("/some/long/..//path", "/some//path"),
            ("/some//../path", "/some/path"),
            ("/some//path/../", "/some//"),
            ("/some/./path", "/some/path"),
            ("/some//.//path", "/some///path"),
            ("/some/.//path", "/some//path"),
            ("/some////path", "/some////path"),
            ("/path/./../", "/"),
            ("/path//.//.//", "/path////"),
            ("/../", "/"),
            ("/root/test/../foo/bar", "/root/foo/bar"),
            ("/path/../../", "/"),
            ("/stem/path/./../tail", "/stem/tail"),
            ("/stem/path//..//tail", "/stem/path//tail"),
            ("/./b/../b/c/%7Bfoo%7D/", "/b/c/%7Bfoo%7D/"),
            ("/.//b/..%2F/b/c/", "//b/..%2F/b/c/"),
            // ".." above the root is dropped.
            ("/..", "/"),
            ("/../../a", "/a"),
            ("/a/../../../b", "/b"),
            ("//a//../b", "//a/b"),
            ("/a/b/c/./../../g", "/a/g"),
            ("mid/content=5/../6", "mid/6"),
            ("/a/..", "/"),
            ("/a/.", "/a/"),
            ("/a/b/..", "/a/"),
            ("/a/..//b", "//b"),
            ("/zażółć/./gęślą/../jaźń", "/zażółć/jaźń"),
            ("", ""),
            ("/", "/"),
            ("/...", "/..."),
            ("/.a/a./..b", "/.a/a./..b"),
        ] {
            assert_eq!(normalize_path_segments(path, true), normalized, "{path:?}");
            assert_eq!(
                remove_dot_segments(path),
                normalized,
                "RFC 3986 of {path:?}"
            );
        }
    }

    /// Where Qt's algorithm is not RFC 3986's — kept on purpose (QUrl does this; traced through
    /// `qt_normalizePathSegments` of Qt 6.12's qdir.cpp).
    #[test]
    fn qt_quirks_at_the_root() {
        // A "." or ".." that brings the output back to the root eats one slash after it
        // ("we don't turn a relative path to absolute or ... into UNC", qdir.cpp).
        assert_eq!(normalize_path_segments("//./a", true), "/a");
        assert_eq!(remove_dot_segments("//./a"), "//a");
        assert_eq!(normalize_path_segments("/./a//b", true), "/a//b");
        // A relative path stays relative (RFC 3986 makes "a/.." "/").
        assert_eq!(normalize_path_segments("a/..", true), "");
        assert_eq!(remove_dot_segments("a/.."), "/");
        assert_eq!(normalize_path_segments(".//a", true), "a");
        // Local (file URL) mode: repeated slashes collapse, ".." above a relative root stays,
        // nothing left is ".".
        assert_eq!(normalize_path_segments("/a//b/./c/..", false), "/a/b/");
        assert_eq!(normalize_path_segments("../../a/../b", false), "../../b");
        assert_eq!(normalize_path_segments("a/..", false), ".");
        assert_eq!(normalize_path_segments("/..", false), "/..");
        // ... and the root's quirk makes it not idempotent there, as Qt's: "/.//x" -> "//x".
        assert_eq!(normalize_path_segments("/.//x", false), "//x");
        assert_eq!(normalize_path_segments("//x", false), "/x");
    }

    /// Hostile and truncated escapes through the recoder with every option and table QUrl uses.
    #[test]
    fn recoder_takes_any_escape() {
        let tables: [Mods; 7] = [
            &[],
            user_name_in_isolation(),
            password_in_isolation(),
            path_in_isolation(),
            query_in_isolation(),
            fragment_in_isolation(),
            path_in_url(),
        ];
        for text in [
            "%",
            "%4",
            "%zz",
            "%e2%82",
            "%e2%82%",
            "%00",
            "%25",
            "%%",
            "%%%",
            "a%",
            "a%4",
            "%C5%BC%",
            "%c3",
            "%ff%fe",
            "%ed%a0%80",
            "%f4%90%80%80",
            "%ef%bf%be",
            "%ef%b7%90",
            "ż%",
            "ąćęłńóśźż",
            "😀%2",
            "\u{7f}\u{0}\u{1f}",
            " %20+&=#",
        ] {
            for mods in tables {
                for (encode_spaces, encode_unicode) in
                    [(false, false), (true, false), (false, true), (true, true)]
                {
                    let encoding = Encoding {
                        encode_spaces,
                        encode_unicode,
                    };
                    let once = recoded(text, encoding, mods);
                    // A recoded text recodes to itself.
                    assert_eq!(recoded(&once, encoding, mods), once, "{text:?} {mods:?}");
                }
            }
            let _ = fully_decoded(text);
        }
        // Hex digits upper-cased, unreserved decoded, a stray '%' makes every '%' "%25".
        assert_eq!(recoded("%7e%2f%c5%bc", Encoding::default(), &[]), "~%2Fż");
        assert_eq!(recoded("%41%", Encoding::default(), &[]), "%2541%25");
        assert_eq!(fully_decoded("a%41%c5"), "aA\u{fffd}");
        assert_eq!(fully_decoded("a%41%"), "a%41%");
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(4096))]

        /// Qt's remote mode is RFC 3986's `remove_dot_segments` for an absolute path (all a URL
        /// with an authority has) — where no "." or ".." reaches the root with a slash after
        /// it (see `qt_quirks_at_the_root`).
        #[test]
        fn remote_normalization_is_rfc_3986_remove_dot_segments(p in path_without_empty_segments()) {
            let p = if p.starts_with('/') { p } else { format!("/{p}") };
            prop_assert_eq!(normalize_path_segments(&p, true), remove_dot_segments(&p), "path {:?}", p);
        }

        #[test]
        fn remote_normalization_is_idempotent(p in path()) {
            let once = normalize_path_segments(&p, true);
            prop_assert_eq!(normalize_path_segments(&once, true), once.clone(), "path {:?}", p);
        }

        #[test]
        fn local_normalization_is_idempotent(p in path_without_empty_segments()) {
            let once = normalize_path_segments(&p, false);
            prop_assert_eq!(normalize_path_segments(&once, false), once.clone(), "path {:?}", p);
        }

        #[test]
        fn normalization_never_panics(p in "[./a-cż%]{0,24}", remote in any::<bool>()) {
            let _ = normalize_path_segments(&p, remote);
        }

        #[test]
        fn recoder_never_panics_and_is_stable(
            text in "([%a-fA-F0-9zż ]|%[0-9a-fA-F]{0,2}|\\PC){0,24}",
            encode_spaces in any::<bool>(),
            encode_unicode in any::<bool>(),
        ) {
            let encoding = Encoding { encode_spaces, encode_unicode };
            for mods in [&[][..], path_in_isolation(), query_in_isolation(), path_in_url()] {
                let once = recoded(&text, encoding, mods);
                prop_assert_eq!(recoded(&once, encoding, mods), once.clone());
                if encode_unicode && encode_spaces {
                    prop_assert!(once.is_ascii() && !once.contains(' '), "{:?} -> {:?}", text, once);
                }
            }
            let _ = fully_decoded(&text);
        }
    }
}
