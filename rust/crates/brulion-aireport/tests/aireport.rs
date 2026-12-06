//! `tests/core/aireport/tst_aireport.cpp`, every function and row: the reasons and their ids, the
//! report's title and text, the fences, the links of a GitHub issue and of an email, long texts
//! cut to fit, addresses that are no plain email, where the response was shown and the model the
//! settings name.

use brulion_ai::{Settings, default_model, local_models};
use brulion_aireport::{
    Link, MAX_LINK_LENGTH, Reason, Report, body, email_link, fenced, is_email_address, issue_link,
    link, model_description, place, reason_from_id, reason_id, reason_text, reasons, title,
};
use brulion_qt::{left, percent_decoded};
use brulion_qurl::Url;
use brulion_util::strings::utf16_len;
use regex::Regex;

fn sample() -> Report {
    Report {
        reason: Reason::Offensive,
        comment: "Obraźliwa odpowiedź — żółć!".into(),
        response: "Zażółć gęślą jaźń: **to** <b>HTML</b> i @ktoś".into(),
        where_: place("chat"),
        model: "Brulion's AI assistant · Anthropic · claude-opus-5-5".into(),
        version: "0.28.1".into(),
        device: "Android 15, arm64".into(),
        ..Report::default()
    }
}

/// `QUrlQuery(url).queryItemValue(key, QUrl::FullyDecoded)`.
fn query_value(url: &Url, key: &str) -> String {
    let encoded = url.to_encoded();
    let query = encoded.split_once('?').map_or("", |(_, q)| q);
    for item in query.split('&') {
        if let Some((k, v)) = item.split_once('=')
            && k == key
        {
            return percent_decoded(v);
        }
    }
    String::new()
}

#[test]
fn the_reasons() {
    let rows = [
        ("offensive", "Offensive or hateful"),
        ("sexual", "Sexual content"),
        ("violent", "Violent or dangerous"),
        ("harassment", "Harassment"),
        ("misleading", "False or misleading"),
        ("other", "Other"),
    ];
    for (id, text) in rows {
        let reason = reason_from_id(id).unwrap_or_else(|| panic!("{id}"));
        assert_eq!(reason_id(reason), id);
        assert_eq!(reason_text(reason), text);
        assert_eq!(
            reason_from_id(&format!("  {} ", id.to_uppercase())),
            Some(reason)
        );
        assert!(reasons().contains(&reason));
    }
}

#[test]
fn unknown_reasons() {
    assert_eq!(reasons().len(), 6);
    assert_eq!(reasons()[0], Reason::Offensive);
    assert_eq!(reasons()[5], Reason::Other);
    assert_eq!(reason_from_id(""), None);
    assert_eq!(reason_from_id("obraźliwe"), None);
    assert_eq!(reason_from_id("offensive2"), None);
}

#[test]
fn the_report() {
    let r = sample();
    assert_eq!(title(&r), "AI response report: Offensive or hateful");
    assert_eq!(
        body(&r, -1),
        "An AI response reported from Brulion (Report response).\n\
\n\
- Reason: Offensive or hateful\n\
- Where: AI chat\n\
- Model: Brulion's AI assistant · Anthropic · claude-opus-5-5\n\
- App: Brulion 0.28.1\n\
- Device: Android 15, arm64\n\
\n\
### Comment\n\
\n\
```\n\
Obraźliwa odpowiedź — żółć!\n\
```\n\
\n\
### The response\n\
\n\
```\n\
Zażółć gęślą jaźń: **to** <b>HTML</b> i @ktoś\n\
```\n"
    );
}

#[test]
fn the_question_only_when_added() {
    let mut r = sample();
    assert!(!body(&r, -1).contains("question"));
    r.question = "Co mam jutro do zrobienia?\n([[Dom]])".into();
    let text = body(&r, -1);
    assert!(
        text.ends_with(
            "### The question before it\n\n```\nCo mam jutro do zrobienia?\n([[Dom]])\n```\n"
        ),
        "{text}"
    );
    r.question = "  \n ".into(); // (only whitespace: none)
    assert!(!body(&r, -1).contains("question"));
}

#[test]
fn empty_and_unknown() {
    let r = Report {
        reason: Reason::Other,
        comment: "   \n".into(),
        model: "  Claude\n  Code  ".into(), // (one line)
        ..Report::default()
    };
    let text = body(&r, -1);
    assert!(!text.contains("### Comment"));
    assert!(text.contains("- Where: not known\n"));
    assert!(text.contains("- Model: Claude Code\n"));
    assert!(text.contains("- App: Brulion not known\n"));
    assert!(text.contains("- Device: not known\n"));
    assert!(
        text.ends_with("### The response\n\n(The response is empty.)\n"),
        "{text}"
    );
    assert_eq!(title(&r), "AI response report: Other");
}

#[test]
fn fences() {
    let rows: [(&str, &str, &str); 7] = [
        ("plain", "Zażółć", "```\nZażółć\n```"),
        (
            "a fence inside",
            "a\n```luau\nprint(1)\n```\nb",
            "````\na\n```luau\nprint(1)\n```\nb\n````",
        ),
        ("a longer run", "x ````` y", "``````\nx ````` y\n``````"),
        ("inline code", "`kod`", "```\n`kod`\n```"),
        (
            "tildes",
            "~~~\n- 🤖 nie wiadomość\n~~~",
            "```\n~~~\n- 🤖 nie wiadomość\n~~~\n```",
        ),
        (
            "CRLF and trailing breaks",
            "ą\r\nę\r\n\r\n",
            "```\ną\nę\n```",
        ),
        ("empty", "", "```\n\n```"),
    ];
    for (name, text, expected) in rows {
        assert_eq!(fenced(text), expected, "{name}");
    }
}

#[test]
fn an_issue() {
    let mut r = sample();
    r.comment = "C++ & Qt #1 + 50% ą".into();
    let l = issue_link(&r, MAX_LINK_LENGTH);
    assert!(!l.email);
    assert!(!l.cut);
    assert!(l.url.is_valid());
    assert_eq!(l.title, title(&r));
    assert_eq!(l.body, body(&r, -1));
    let encoded = l.url.to_encoded();
    assert!(
        encoded.starts_with(
            "https://github.com/janusz-bit/brulion/issues/new?title=AI%20response%20report%3A%20"
        ),
        "{encoded}"
    );
    assert!(encoded.contains("&body="));
    // Every character but the unreserved ones encoded: no "+" that GitHub would read as a space,
    // no "&" or "#" that would end the text.
    let body_at = encoded.find("&body=").unwrap() + 6;
    let body_part = &encoded[body_at..];
    assert!(!body_part.contains('+'));
    assert!(!body_part.contains('&'));
    assert!(!body_part.contains('#'));
    assert!(!body_part.contains(' '));
    assert!(body_part.contains("C%2B%2B%20%26%20Qt%20%231%20%2B%2050%25%20%C4%85"));
    assert!(body_part.contains("%0A"));
    assert!(encoded.is_ascii());
    // Decoded, the texts are as they were.
    assert_eq!(query_value(&l.url, "title"), l.title);
    assert_eq!(query_value(&l.url, "body"), l.body);
    assert!(encoded.len() <= MAX_LINK_LENGTH);
}

#[test]
fn an_email() {
    let r = sample();
    let l = email_link(&r, " raporty+ai@example.com ", MAX_LINK_LENGTH);
    assert!(l.email);
    assert!(!l.cut);
    assert_eq!(l.url.scheme(), "mailto");
    assert_eq!(l.url.path_decoded(), "raporty+ai@example.com");
    assert_eq!(query_value(&l.url, "subject"), title(&r));
    // (RFC 6068: CRLF between the body's lines.)
    let crlf = body(&r, -1).replace('\n', "\r\n");
    assert_eq!(query_value(&l.url, "body"), crlf);
    assert_eq!(l.body, body(&r, -1));
    assert!(l.url.to_encoded().contains("%0D%0A"));
    assert!(
        l.url
            .to_encoded()
            .starts_with("mailto:raporty+ai@example.com?subject=")
    );
    // link(): the email when there is an address, else the issue.
    assert!(link(&r, "raporty@example.com", MAX_LINK_LENGTH).email);
    assert!(!link(&r, "", MAX_LINK_LENGTH).email);
}

#[test]
fn addresses() {
    let rows: [(&str, &str, bool); 12] = [
        ("plain", "ai-reports@example.com", true),
        (
            "plus and dots",
            "jan.kowalski+brulion@mail.example.pl",
            true,
        ),
        ("empty", "", false),
        ("no domain dot", "x@localhost", false),
        ("a space", "a b@example.com", false),
        ("a query", "a@example.com?cc=evil@example.org", false),
        ("an ampersand", "a@example.com&body=x", false),
        ("angle brackets", "<a@example.com>", false),
        ("Polish letters", "zgłoszenia@przykład.pl", false),
        ("two @", "a@b@example.com", false),
        ("percent", "a%40b@example.com", false),
        ("a label ending in -", "a@ex-.com", false),
    ];
    for (name, address, plain) in rows {
        assert_eq!(is_email_address(address), plain, "{name}");
        // Not plain: the issue instead.
        assert_eq!(
            email_link(&sample(), address, MAX_LINK_LENGTH).email,
            plain,
            "{name}"
        );
    }
}

/// The three notes "Cut to fit the link: the first N of M characters" of a body.
fn notes(text: &str) -> Vec<(usize, usize)> {
    let note =
        Regex::new(r"\(Cut to fit the link: the first (\d+) of (\d+) characters\.\)").unwrap();
    note.captures_iter(text)
        .map(|m| (m[1].parse().unwrap(), m[2].parse().unwrap()))
        .collect()
}

#[test]
fn long_texts_are_cut() {
    let mut r = sample();
    let mut answer = String::new();
    let mut i = 0;
    while utf16_len(&answer) < 20000 {
        answer.push_str(&format!("Zdanie {i}: zażółć gęślą jaźń. "));
        i += 1;
    }
    r.response = answer.clone();
    r.question = "ś".repeat(9000);
    let l = issue_link(&r, MAX_LINK_LENGTH);
    assert!(l.cut);
    let size = l.url.to_encoded().len();
    assert!(size <= MAX_LINK_LENGTH, "{size}");
    // Not much less either: the longest texts that fit.
    assert!(size > MAX_LINK_LENGTH - 300, "{size}");
    assert_eq!(query_value(&l.url, "body"), l.body);
    // The list and the short comment stay whole; each long text says how much of it is there.
    assert!(
        l.body
            .contains("- Model: Brulion's AI assistant · Anthropic · claude-opus-5-5\n")
    );
    assert!(l.body.contains("```\nObraźliwa odpowiedź — żółć!\n```"));
    let found = notes(&l.body);
    let of: Vec<usize> = found.iter().map(|n| n.1).collect();
    assert_eq!(of, [utf16_len(&answer), 9000]);
    let kept: Vec<usize> = found.iter().map(|n| n.0).collect();
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0], kept[1]); // (the same length for both)
    assert!(kept[0] > 100);
    assert!(
        l.body
            .contains(&format!("```\n{}…\n```", left(&answer, kept[0])))
    );
    assert!(
        l.body
            .contains(&format!("```\n{}…\n```", "ś".repeat(kept[0])))
    );
    // A whole one says nothing of the kind.
    assert!(
        !issue_link(&sample(), MAX_LINK_LENGTH)
            .body
            .contains("Cut to fit")
    );
}

#[test]
fn cuts_a_whole_character() {
    let mut r = sample();
    r.response = "😀".repeat(3000);
    for max in [2000, 2001, 2002, 2003, 3000] {
        let l = issue_link(&r, max);
        assert!(l.cut);
        assert!(l.url.to_encoded().len() <= max);
        // The note counts UTF-16 units: an odd number leaves out the half of a letter, whole.
        let found = notes(&l.body);
        assert_eq!(found.len(), 1, "{max}");
        let (kept, of) = found[0];
        assert_eq!(of, 6000);
        assert!(
            l.body
                .contains(&format!("```\n{}…\n```", "😀".repeat(kept / 2))),
            "{max}"
        );
        assert!(!l.body.contains(&"😀".repeat(kept / 2 + 1)), "{max}");
        assert_eq!(query_value(&l.url, "body"), l.body);
    }
}

#[test]
fn a_link_too_short_for_anything() {
    // Even the list does not fit: the texts are cut to nothing, the link is made all the same.
    let mut r = sample();
    r.response = "a".repeat(500);
    let l = issue_link(&r, 100);
    assert!(l.cut);
    assert!(l.url.is_valid());
    assert!(l.body.contains("```\n…\n```"));
    // An email cut as the issue is.
    r.response = "a".repeat(2000);
    let mail = email_link(&r, "a@example.com", 1200);
    assert!(mail.email);
    assert!(mail.cut);
    assert!(mail.url.to_encoded().len() <= 1200);
    assert!(mail.body.contains("(Cut to fit the link: the first "));
}

#[test]
fn places() {
    let rows: [(&str, &str, &str); 8] = [
        ("chat", "chat", "AI chat"),
        (
            "a rewrite",
            "writing/rewrite/shorter",
            "Writing assistant: rewrite (shorter)",
        ),
        (
            "a summary",
            "writing/summarize",
            "Writing assistant: summarize",
        ),
        (
            "own words",
            "writing/rewrite/",
            "Writing assistant: rewrite",
        ),
        ("writing alone", "writing", "Writing assistant"),
        (
            "odd characters",
            "writing/re<b>write/ż ółw",
            "Writing assistant: rebwrite (w)",
        ),
        ("unknown", "coś", "AI response"),
        ("empty", "", "AI response"),
    ];
    for (name, code, text) in rows {
        assert_eq!(place(code), text, "{name}");
    }
}

#[test]
fn models() {
    let mut s = Settings {
        provider: "anthropic".into(),
        ..Settings::default()
    };
    assert_eq!(
        model_description(&s),
        format!("Anthropic · {}", default_model("anthropic"))
    );
    s.model = "claude-sonnet-5-5".into();
    assert_eq!(model_description(&s), "Anthropic · claude-sonnet-5-5");
    // A server of the user's own: never its address.
    s.provider = "openai".into();
    s.model = "qwen3:8b".into();
    s.base_url = "http://192.168.1.10:11434/v1".into();
    assert_eq!(model_description(&s), "OpenAI-compatible API · qwen3:8b");
    s.model = String::new();
    assert_eq!(
        model_description(&s),
        "OpenAI-compatible API · no model chosen"
    );
    s.model = "a\nb".into();
    assert_eq!(model_description(&s), "OpenAI-compatible API · a b");
    // The model on the device by its name.
    s.provider = "local".into();
    s.base_url = String::new();
    let first = local_models().first().expect("a local model");
    s.model = first.id.clone();
    assert_eq!(
        model_description(&s),
        format!("On this device · {}", first.name)
    );
    s.model = String::new();
    assert_eq!(
        model_description(&s),
        format!("On this device · {}", first.name)
    );
    s.model = "nieznany-model".into();
    assert_eq!(model_description(&s), "On this device · nieznany-model");
    s.provider = String::new();
    s.model = "x".into();
    assert_eq!(model_description(&s), "Unknown provider · x");
}

#[test]
fn models_beyond_the_rows() {
    // A provider the app does not know: its name, cut to 40 characters, lower case.
    let s = Settings {
        provider: "  OLLAMA  Cloud ".into(),
        model: "x".into(),
        ..Settings::default()
    };
    assert_eq!(model_description(&s), "ollama cloud · x");
    let s = Settings {
        provider: "p".repeat(60),
        model: "x".into(),
        ..Settings::default()
    };
    assert_eq!(model_description(&s), format!("{} · x", "p".repeat(40)));
    // A model name over 120 characters is cut.
    let s = Settings {
        provider: "openai".into(),
        model: "m".repeat(200),
        ..Settings::default()
    };
    assert_eq!(
        model_description(&s),
        format!("OpenAI-compatible API · {}…", "m".repeat(120))
    );
}

#[test]
fn a_value_over_200_characters_is_cut_in_the_list() {
    let r = Report {
        device: "d".repeat(300),
        ..Report::default()
    };
    assert!(body(&r, -1).contains(&format!("- Device: {}…\n", "d".repeat(200))));
}

#[test]
fn the_link_is_a_link() {
    // The Link a caller holds: equal links compare equal.
    let r = sample();
    let a: Link = issue_link(&r, MAX_LINK_LENGTH);
    assert_eq!(a, issue_link(&r, MAX_LINK_LENGTH));
}
