//! Redaction of secrets in free text (`log/redact.h`). Applied by the logger to every message
//! (before the ring, the file and the host's own output), and by the sync history and the sync
//! UI to every error message they keep or show. Idempotent, thread-safe, never panics.

use std::collections::BTreeMap;
use std::sync::{LazyLock, RwLock};

use brulion_util::strings::{utf16_cmp, utf16_len};
use regex::{Captures, Regex};

use brulion_qt::percent_encoded;

/// What a secret is replaced with.
pub const MASK: &str = "***";

/// Registered secrets shorter than this (UTF-16 units) are ignored: they would mask ordinary
/// words.
const MIN_SECRET_LENGTH: usize = 4;

/// ASCII white space: the patterns were PCRE2's without Unicode properties.
const WS: &str = r"[\t\n\x0B\x0C\r ]";

/// One rule of the table: a pattern, its replacement and, for the PCRE2 lookarounds the
/// `regex` crate has not, the checks around a match.
struct Rule {
    re: Regex,
    replacement: &'static str,
    /// The character before the match must not be one of these ASCII bytes (a negative
    /// lookbehind of one character).
    not_after: &'static [u8],
    /// The character after the match must not be one of these (a negative lookahead).
    not_before: &'static [u8],
    /// The text after capture group 2 must not start with the mask (`(?!\*\*\*)`).
    no_mask_after_group2: bool,
}

const WORD_DASH: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";
const KEY_BEFORE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_?&;.-";
const ALNUM: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

fn rules() -> &'static [Rule] {
    static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
        // Key names whose values are secrets: any prefix, this ending (password, app_password, …).
        let long_keys = "(?:password|passwd|pwd|passphrase|secret|token|apikey|api[-_]key|sessionid\
                         |session[-_]id|session|auth|signature|credentials?)";
        // Short names that are secret only on their own.
        let short_keys = "(?:pass|sid|sig)";
        // Header names whose values are secrets.
        let headers = "(?:proxy-authorization|authorization|set-cookie|cookie|x-api-key|x-auth-token\
                       |x-csrf-token|requesttoken)";
        // PCRE2's \w is ASCII and not subject to the caseless option.
        let any_key = format!("(?:(?-i:[0-9A-Za-z_.\\-])*{long_keys}|{short_keys})");
        let rule = |pattern: String, replacement| Rule {
            re: Regex::new(&pattern).expect("the redaction patterns compile"),
            replacement,
            not_after: &[],
            not_before: &[],
            no_mask_after_group2: false,
        };
        vec![
            // user:password@ in URLs (any scheme; the user name goes too).
            rule(
                r#"(?i)((?-u:\b)[a-z][a-z0-9+.\-]*://)[^\t\n\x0B\x0C\r /?#@\[\]<>"']+@"#.to_owned(),
                "${1}***@",
            ),
            // Header lines: "Authorization: Basic …" -> "Authorization: ***" (to the end of the line).
            Rule {
                not_after: WORD_DASH,
                ..rule(
                    format!(r"(?i)({headers})({WS}*:{WS}*)[^\r\n]*"),
                    "${1}${2}***",
                )
            },
            // JSON / QDebug pairs: "authorization": "…", ("Authorization", "…"), "appPassword":"…".
            rule(
                format!(r#"(?i)("(?:{headers}|{any_key})"{WS}*[:,]{WS}*")(?:[^"\\]|\\.)*(")"#),
                "${1}***${2}",
            ),
            // Auth schemes anywhere.
            rule(
                format!(r"(?-u:\b)(Basic|Bearer)({WS}+)[A-Za-z0-9+/=._~\-]{{8,}}"),
                "${1}${2}***",
            ),
            // Query parameters: "?token=abc&x=1" -> "?token=***&x=1" (OAuth codes too, and the bare
            // `key` of automation deep links: `brulion://task?text=…&key=…`; "keyboard=",
            // "monkey=" stay, as the name must run from the delimiter to the "=").
            rule(
                format!(r#"(?i)([?&;](?:{any_key}|code|key)=)[^&#\t\n\x0B\x0C\r "'<>]*"#),
                "${1}***",
            ),
            // key=value pairs outside URLs: to the next separator or the end of the line.
            Rule {
                not_after: KEY_BEFORE,
                no_mask_after_group2: true,
                ..rule(
                    format!(r#"(?i)({any_key})({WS}*={WS}*)[^\r\n&;,"'<>]*"#),
                    "${1}${2}***",
                )
            },
            // Nextcloud app passwords: five groups of five letters / digits.
            Rule {
                not_after: ALNUM,
                not_before: ALNUM,
                ..rule("[A-Za-z0-9]{5}(?:-[A-Za-z0-9]{5}){4}".to_owned(), "***")
            },
            // JSON Web Tokens.
            rule(
                r"(?-u:\b)eyJ[A-Za-z0-9_\-]{4,}\.[A-Za-z0-9_\-]{4,}\.[A-Za-z0-9_\-]*".to_owned(),
                "***",
            ),
        ]
    });
    &RULES
}

/// The text of `rule`'s replacement for every match the rule accepts (`QString::replace` with
/// a `QRegularExpression`: left to right, never overlapping).
fn apply(rule: &Rule, text: &str) -> String {
    let byte_in =
        |set: &[u8], c: Option<char>| c.is_some_and(|c| c.is_ascii() && set.contains(&(c as u8)));
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut from = 0;
    while from <= text.len() {
        let Some(caps) = rule.re.captures_at(text, from) else {
            break;
        };
        let m = caps.get(0).expect("group 0");
        let before = text[..m.start()].chars().next_back();
        let after = text[m.end()..].chars().next();
        let accepted = !byte_in(rule.not_after, before)
            && !byte_in(rule.not_before, after)
            && !(rule.no_mask_after_group2 && group_end_followed_by_mask(&caps, text));
        if !accepted {
            // As PCRE2 does: the next start position.
            from = m.start() + text[m.start()..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        out.push_str(&text[copied..m.start()]);
        caps.expand(rule.replacement, &mut out);
        copied = m.end();
        from = if m.end() > m.start() {
            m.end()
        } else {
            m.end() + text[m.end()..].chars().next().map_or(1, char::len_utf8)
        };
    }
    if copied == 0 {
        return text.to_owned();
    }
    out.push_str(&text[copied..]);
    out
}

fn group_end_followed_by_mask(caps: &Captures<'_>, text: &str) -> bool {
    caps.get(2)
        .is_some_and(|g| text[g.end()..].starts_with(MASK))
}

/// Cheap check: can any pattern match at all?
fn may_contain_pattern(text: &str) -> bool {
    text.bytes()
        .any(|b| matches!(b, b'@' | b'=' | b':' | b'"' | b'-'))
        || text.contains("Basic")
        || text.contains("Bearer")
        || text.contains("eyJ")
}

/// The patterns alone, without registered secrets.
pub fn redact_patterns(text: &str) -> String {
    if !may_contain_pattern(text) {
        return text.to_owned();
    }
    let mut out = text.to_owned();
    for rule in rules() {
        out = apply(rule, &out);
    }
    out
}

/// Secrets known at run time (the stored app password, the Basic token a WebDAV client built,
/// the Syncthing API key), reference-counted, with the text forms they are masked in.
/// Thread-safe. The process has one ([`add_secret`] and the functions beside it); others serve
/// tests.
#[derive(Debug, Default)]
pub struct SecretRegistry {
    inner: RwLock<Registry>,
}

#[derive(Debug, Default)]
struct Registry {
    counts: BTreeMap<String, i32>,
    /// Every registered form, longest first.
    forms: Vec<String>,
}

/// Plain, percent-encoded (UTF-8, as `QUrl::toPercentEncoding`, and its lower-case variant)
/// and Base64 forms of a secret.
fn forms_of(secret: &str) -> Vec<String> {
    let mut forms = vec![secret.to_owned()];
    let encoded = percent_encoded(secret);
    if encoded != secret {
        forms.push(encoded.clone());
    }
    let lower_encoded = encoded.to_ascii_lowercase();
    if lower_encoded != encoded && lower_encoded != secret {
        forms.push(lower_encoded);
    }
    forms.push(brulion_qt::base64::encode(secret.as_bytes()));
    forms
}

impl Registry {
    fn rebuild_forms(&mut self) {
        let mut forms: Vec<String> = Vec::new();
        for secret in self.counts.keys() {
            for form in forms_of(secret) {
                if utf16_len(&form) >= MIN_SECRET_LENGTH && !forms.contains(&form) {
                    forms.push(form);
                }
            }
        }
        forms.sort_by(|a, b| {
            utf16_len(b)
                .cmp(&utf16_len(a))
                .then_with(|| utf16_cmp(a, b))
        });
        self.forms = forms;
    }
}

impl SecretRegistry {
    pub const fn new() -> Self {
        SecretRegistry {
            inner: RwLock::new(Registry {
                counts: BTreeMap::new(),
                forms: Vec::new(),
            }),
        }
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, Registry> {
        self.inner.read().unwrap_or_else(|e| e.into_inner())
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, Registry> {
        self.inner.write().unwrap_or_else(|e| e.into_inner())
    }

    /// Register a secret (once more); values shorter than 4 UTF-16 units are ignored.
    pub fn add(&self, secret: &str) {
        if utf16_len(secret) < MIN_SECRET_LENGTH {
            return;
        }
        let mut r = self.write();
        let count = r.counts.entry(secret.to_owned()).or_insert(0);
        *count += 1;
        if *count == 1 {
            r.rebuild_forms();
        }
    }

    /// Unregister a secret (once); harmless for one never added.
    pub fn remove(&self, secret: &str) {
        if utf16_len(secret) < MIN_SECRET_LENGTH {
            return;
        }
        let mut r = self.write();
        let Some(count) = r.counts.get_mut(secret) else {
            return;
        };
        *count -= 1;
        if *count <= 0 {
            r.counts.remove(secret);
            r.rebuild_forms();
        }
    }

    /// Forget every registered secret.
    pub fn clear(&self) {
        let mut r = self.write();
        r.counts.clear();
        r.forms.clear();
    }

    /// Number of registered secrets.
    pub fn count(&self) -> usize {
        self.read().counts.len()
    }

    /// Removes the registered secrets in every form, then what [`redact_patterns`] removes.
    pub fn redact(&self, text: &str) -> String {
        let mut out = text.to_owned();
        {
            let r = self.read();
            for form in &r.forms {
                if out.contains(form.as_str()) {
                    out = out.replace(form.as_str(), MASK);
                }
            }
        }
        redact_patterns(&out)
    }
}

static GLOBAL: SecretRegistry = SecretRegistry::new();

/// The process's registry.
pub fn secrets() -> &'static SecretRegistry {
    &GLOBAL
}

/// Removes:
///
/// * registered secrets ([`add_secret`]) in their plain, percent-encoded (UTF-8) and Base64
///   forms;
/// * header values of Authorization, Proxy-Authorization, Cookie, Set-Cookie, X-API-Key,
///   X-Auth-Token, X-CSRF-Token, requesttoken — as "Name: value" (to the end of the line), QDebug
///   pairs (`("Authorization", "Basic …")`) and JSON (`"authorization": "…"`);
/// * "Basic <token>", "Bearer <token>" anywhere;
/// * user info in URLs: `https://jan:tajne@host/…` → `https://***@host/…` (any scheme, IPv6
///   hosts, percent-encoded user info);
/// * values of secret-like keys in query strings (`?token=abc&x=1` → `?token=***&x=1`),
///   key=value pairs (to the next & ; , quote or the end of the line) and `"key": "value"`:
///   names ending in password, passwd, pwd, passphrase, secret, token, apikey, api_key,
///   sessionid, session, auth, signature, credential(s) (any prefix: app_password, access_token,
///   nc_session_id), and exactly pass, sid, sig; "code" (OAuth) and "key" (automation deep
///   links) only in a URL query.
///   Case-insensitive; "passage", "keyboard=pl", "monkey=1", "author=Jan" stay;
/// * the Nextcloud app-password shape `xxxxx-xxxxx-xxxxx-xxxxx-xxxxx` and JWTs (`eyJ….….…`).
///
/// Text without any trigger character and without registered secrets comes back unchanged
/// (cheap).
pub fn redact(text: &str) -> String {
    GLOBAL.redact(text)
}

/// Register a secret in the process's registry (reference-counted; under 4 UTF-16 units
/// ignored).
pub fn add_secret(secret: &str) {
    GLOBAL.add(secret);
}

pub fn remove_secret(secret: &str) {
    GLOBAL.remove(secret);
}

/// Forget every registered secret (tests).
pub fn clear_secrets() {
    GLOBAL.clear();
}

/// Number of registered secrets (tests).
pub fn secret_count() -> usize {
    GLOBAL.count()
}

/// A secret registered for as long as the value lives (members of the WebDAV client, the
/// Syncthing client, the app settings).
#[derive(Debug)]
pub struct ScopedSecret<'r> {
    registry: &'r SecretRegistry,
    secret: String,
}

impl ScopedSecret<'static> {
    /// Registered in the process's registry.
    pub fn new(secret: impl Into<String>) -> Self {
        ScopedSecret::in_registry(&GLOBAL, secret)
    }
}

impl<'r> ScopedSecret<'r> {
    pub fn in_registry(registry: &'r SecretRegistry, secret: impl Into<String>) -> Self {
        let secret = secret.into();
        registry.add(&secret);
        ScopedSecret { registry, secret }
    }

    /// Replace the registered value ("" = none).
    pub fn reset(&mut self, secret: &str) {
        if secret == self.secret {
            return;
        }
        self.registry.add(secret);
        self.registry.remove(&self.secret);
        self.secret = secret.to_owned();
    }

    pub fn value(&self) -> &str {
        &self.secret
    }
}

impl Drop for ScopedSecret<'_> {
    fn drop(&mut self) {
        self.registry.remove(&self.secret);
    }
}
