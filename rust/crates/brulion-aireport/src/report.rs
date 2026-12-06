//! `aireport.h`/`aireport.cpp`.

use std::sync::LazyLock;

use brulion_ai::{Settings, default_model, local_model};
use brulion_qt::{left, percent_encoded, simplified};
use brulion_qurl::{ParsingMode, Url};
use brulion_util::strings::utf16_len;
use brulion_util::unicode::{to_lower, to_lower_char};
use regex::Regex;

/// Why the user reports the response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Reason {
    Offensive,
    Sexual,
    Violent,
    Harassment,
    Misleading,
    #[default]
    Other,
}

/// The reasons in the order the dialog lists them.
pub fn reasons() -> [Reason; 6] {
    [
        Reason::Offensive,
        Reason::Sexual,
        Reason::Violent,
        Reason::Harassment,
        Reason::Misleading,
        Reason::Other,
    ]
}

/// "offensive", "sexual", "violent", "harassment", "misleading", "other".
pub fn reason_id(reason: Reason) -> &'static str {
    match reason {
        Reason::Offensive => "offensive",
        Reason::Sexual => "sexual",
        Reason::Violent => "violent",
        Reason::Harassment => "harassment",
        Reason::Misleading => "misleading",
        Reason::Other => "other",
    }
}

/// The reason of an id (any case, white space around it ignored); none for an unknown one.
pub fn reason_from_id(id: &str) -> Option<Reason> {
    let wanted = to_lower(id.trim());
    reasons().into_iter().find(|&r| reason_id(r) == wanted)
}

/// The reason as the report says it: "Offensive or hateful", "Sexual content", "Violent or
/// dangerous", "Harassment", "False or misleading", "Other".
pub fn reason_text(reason: Reason) -> &'static str {
    match reason {
        Reason::Offensive => "Offensive or hateful",
        Reason::Sexual => "Sexual content",
        Reason::Violent => "Violent or dangerous",
        Reason::Harassment => "Harassment",
        Reason::Misleading => "False or misleading",
        Reason::Other => "Other",
    }
}

/// What is reported.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    pub reason: Reason,
    /// The user's own words ("" none).
    pub comment: String,
    /// The AI's text, as the user left it in the preview.
    pub response: String,
    /// The question before it, only when the user added it ("" none).
    pub question: String,
    /// What showed it: [`place`] ("AI chat") — the C++'s `where`.
    pub where_: String,
    /// Who answered, as the app knows it ("Brulion's AI assistant · Anthropic · …").
    pub model: String,
    /// The app's ("0.28.1"; "0.28.1 (Google Play)").
    pub version: String,
    /// `platform::deviceDescription()` ("Android 15, arm64"): no user or host names.
    pub device: String,
}

/// How long a link may be: GitHub refuses addresses of some 8 KB, mail apps differ.
pub const MAX_LINK_LENGTH: usize = 7000;

/// Where Brulion's issues are: "https://github.com/janusz-bit/brulion".
pub fn repository_url() -> &'static str {
    "https://github.com/janusz-bit/brulion"
}

/// "AI response report: Offensive or hateful".
pub fn title(report: &Report) -> String {
    format!("AI response report: {}", reason_text(report.reason))
}

/// `text` cut to at most `limit` UTF-16 units (never inside a surrogate pair) with "…"; whole when
/// it fits or `limit` < 0. The flag tells whether it was cut.
fn cut_to(text: &str, limit: i64) -> (String, bool) {
    if limit < 0 || utf16_len(text) as i64 <= limit {
        return (text.to_string(), false);
    }
    let mut out = left(text, limit as usize).to_string();
    out.push('…');
    (out, true)
}

/// One line of a value the report lists: white space (line breaks too) collapsed, at most 200
/// characters; "not known" for none.
fn one_line(value: &str) -> String {
    let mut s = simplified(value);
    if utf16_len(&s) > 200 {
        s = cut_to(&s, 200).0;
    }
    if s.is_empty() {
        "not known".to_string()
    } else {
        s
    }
}

/// The lines of a section: its heading, the text fenced (or what stands for none) and, when it
/// was cut, how much of it there is.
fn section(heading: &str, text: &str, limit: i64, empty: &str) -> String {
    let mut out = format!("### {heading}\n\n");
    if text.trim().is_empty() {
        out.push_str(empty);
        out.push('\n');
        return out;
    }
    let (kept, cut) = cut_to(text, limit);
    out.push_str(&fenced(&kept));
    out.push('\n');
    if cut {
        out.push_str(&format!(
            "\n(Cut to fit the link: the first {limit} of {} characters.)\n",
            utf16_len(text)
        ));
    }
    out
}

/// The report's text (Markdown): what it is, a list of the reason, where, the model, the app and
/// the device, then the comment, the response and the question (when there are) each fenced.
/// `limit` >= 0 cuts each of the three to at most that many characters (UTF-16 units, never inside
/// a surrogate pair), "…" after it, and a line under it says how much of it is there; a negative
/// `limit` cuts nothing.
pub fn body(report: &Report, limit: i64) -> String {
    let mut out = String::from("An AI response reported from Brulion (Report response).\n\n");
    out.push_str(&format!("- Reason: {}\n", reason_text(report.reason)));
    out.push_str(&format!("- Where: {}\n", one_line(&report.where_)));
    out.push_str(&format!("- Model: {}\n", one_line(&report.model)));
    out.push_str(&format!("- App: Brulion {}\n", one_line(&report.version)));
    out.push_str(&format!("- Device: {}\n", one_line(&report.device)));
    if !report.comment.trim().is_empty() {
        out.push('\n');
        out.push_str(&section("Comment", report.comment.trim(), limit, ""));
    }
    out.push('\n');
    out.push_str(&section(
        "The response",
        &report.response,
        limit,
        "(The response is empty.)",
    ));
    if !report.question.trim().is_empty() {
        out.push('\n');
        out.push_str(&section(
            "The question before it",
            &report.question,
            limit,
            "",
        ));
    }
    out
}

/// `text` in a code fence of backticks longer than any run of them in it, so nothing in it closes
/// the fence ("```" at least); "\n" between the lines.
pub fn fenced(text: &str) -> String {
    let mut s = text.replace("\r\n", "\n").replace('\r', "\n");
    while s.ends_with('\n') {
        s.pop();
    }
    let longest = s.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}\n{s}\n{fence}")
}

/// A link that opens the report, with the title and the text it holds (cut to fit: `cut`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub url: Url,
    pub title: String,
    pub body: String,
    pub cut: bool,
    /// A `mailto:` link (else a new issue on GitHub).
    pub email: bool,
}

/// The link with each long text cut to `limit` characters (< 0: none cut); an email to `address`
/// ("" : the issue).
fn make(report: &Report, limit: i64, address: &str) -> Link {
    let email = !address.is_empty();
    let title = title(report);
    let body = body(report, limit);
    let text = if email {
        // (RFC 6068: a line break in a body is CRLF)
        let crlf = body.replace('\n', "\r\n");
        format!(
            "mailto:{address}?subject={}&body={}",
            percent_encoded(&title),
            percent_encoded(&crlf)
        )
    } else {
        format!(
            "{}/issues/new?title={}&body={}",
            repository_url(),
            percent_encoded(&title),
            percent_encoded(&body)
        )
    };
    Link {
        url: Url::parse(&text, ParsingMode::Strict),
        title,
        body,
        cut: limit >= 0 && limit < longest_text(report),
        email,
    }
}

/// The length of the longest of the three texts, in UTF-16 units.
fn longest_text(report: &Report) -> i64 {
    [&report.comment, &report.response, &report.question]
        .iter()
        .map(|t| utf16_len(t) as i64)
        .max()
        .unwrap_or(0)
}

fn length_of(link: &Link) -> usize {
    link.url.to_encoded().len()
}

/// The longest link of at most `max_length` characters: the whole report, else its texts cut to
/// the longest length that fits (the shorter texts whole).
fn fitted(report: &Report, max_length: usize, address: &str) -> Link {
    let whole = make(report, -1, address);
    if length_of(&whole) <= max_length {
        return whole;
    }
    let mut lo: i64 = 0;
    let mut hi: i64 = longest_text(report) - 1;
    while lo < hi {
        let mid = lo + (hi - lo + 1) / 2;
        if length_of(&make(report, mid, address)) <= max_length {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut best = make(report, lo.max(0), address);
    best.cut = true;
    best
}

/// A new issue of the repository: …/issues/new?title=…&body=… (every character but letters,
/// digits and "-._~" percent-encoded, a space as %20, "+" as %2B), the texts cut so the link is
/// at most `max_length` characters.
pub fn issue_link(report: &Report, max_length: usize) -> Link {
    fitted(report, max_length, "")
}

/// An email to `address`: mailto:address?subject=…&body=… (RFC 6068: line breaks as %0D%0A), cut
/// as [`issue_link`] cuts; the issue's link when `address` is no plain email address.
pub fn email_link(report: &Report, address: &str, max_length: usize) -> Link {
    if !is_email_address(address) {
        return issue_link(report, max_length);
    }
    fitted(report, max_length, address.trim())
}

/// [`email_link`] when `address` is an email address ([`is_email_address`]), else
/// [`issue_link`].
pub fn link(report: &Report, address: &str, max_length: usize) -> Link {
    if is_email_address(address) {
        email_link(report, address, max_length)
    } else {
        issue_link(report, max_length)
    }
}

static PLAIN_EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^[A-Za-z0-9._+-]{1,64}@[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)+$",
    )
    .expect("a pattern")
});

/// A plain email address, `name@example.com` (letters, digits and `._%+-` before the @, a domain
/// of labels with a dot): nothing that would change the mailto: link's meaning.
pub fn is_email_address(address: &str) -> bool {
    let a = address.trim();
    utf16_len(a) <= 254 && PLAIN_EMAIL.is_match(a)
}

/// A code's part as [`place`] keeps it: `[a-z0-9-]`, at most 40 characters.
fn code_part(part: &str) -> String {
    let mut out = String::new();
    for c in part.chars() {
        let l = to_lower_char(c);
        if l.is_ascii_lowercase() || l.is_ascii_digit() || l == '-' {
            out.push(l);
        }
        if out.len() >= 40 {
            break;
        }
    }
    out
}

/// What showed the response, from the app's code for it: "chat" → "AI chat", "writing/rewrite/
/// shorter" → "Writing assistant: rewrite (shorter)", "writing/summarize" → "Writing assistant:
/// summarize"; an unknown code → "AI response". Only `[a-z0-9-]` of a code's parts are kept.
pub fn place(code: &str) -> String {
    let parts: Vec<&str> = code.trim().split('/').collect();
    let part = |i: usize| code_part(parts.get(i).copied().unwrap_or(""));
    let kind = part(0);
    if kind == "chat" {
        return "AI chat".to_string();
    }
    if kind == "writing" {
        let action = part(1);
        let preset = part(2);
        let mut out = String::from("Writing assistant");
        if !action.is_empty() {
            out.push_str(": ");
            out.push_str(&action);
        }
        if !action.is_empty() && !preset.is_empty() {
            out.push_str(&format!(" ({preset})"));
        }
        return out;
    }
    "AI response".to_string()
}

/// The model the settings name, as a report says it: "Anthropic · claude-opus-5-5" (the
/// provider's default when none is set), "OpenAI-compatible API · qwen3" — never its address,
/// which may name a computer at home —, "On this device · LFM3-VL 2B".
pub fn model_description(settings: &Settings) -> String {
    let provider = to_lower(&simplified(&settings.provider));
    let mut model = simplified(&settings.model);
    if model.is_empty() {
        model = default_model(&provider);
    }
    if utf16_len(&model) > 120 {
        model = cut_to(&model, 120).0;
    }
    if provider == "local" {
        let name = match local_model(&model) {
            Some(local) => local.name.clone(),
            None if model.is_empty() => "no model chosen".to_string(),
            None => model,
        };
        return format!("On this device · {name}");
    }
    let chosen: &str = if model.is_empty() {
        "no model chosen"
    } else {
        model.as_str()
    };
    match provider.as_str() {
        "anthropic" => format!("Anthropic · {chosen}"),
        "openai" => format!("OpenAI-compatible API · {chosen}"),
        "" => format!("Unknown provider · {chosen}"),
        other => format!("{} · {chosen}", left(other, 40)),
    }
}
