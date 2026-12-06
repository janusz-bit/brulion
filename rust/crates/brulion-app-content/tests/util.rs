//! The pure helpers of the content views (`tst_content_util.cpp`, src/app/content/contentutil.h):
//! turning a plain mention into a `[[link]]` (whole words, case- and diacritic-aware, never inside
//! code / links / tags, line endings kept), search-term highlight positions, tag keys and page
//! tags, sizes and the Polish name order.
//!
//! Highlight positions are byte offsets of the matched characters here (the C++'s UTF-16 units).

use brulion_app_content::fake_host::epoch_ms;
use brulion_app_content::util::{
    MentionEdit, compare_names, contains_all, human_size, link_mention, match_positions,
    mention_positions, normalize_tag, one_line, page_tags, render_context, search_terms, short_age,
};
use brulion_dates::UiLocale;
use brulion_index::VaultIndex;
use brulion_markdown::inlinerenderer::Palette;
use brulion_markdown::{InlineRenderer, VaultConfig, parse_note};
use jiff::civil::date;
use jiff::tz::TimeZone;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// The characters of `text` at `positions`, joined (to check highlights readably).
fn marked(text: &str, positions: &[usize]) -> String {
    let mut out = String::new();
    let mut last_end: Option<usize> = None;
    for &p in positions {
        if last_end != Some(p) && !out.is_empty() {
            out.push('|');
        }
        let c = text[p..].chars().next().expect("a position at a character");
        out.push(c);
        last_end = Some(p + c.len_utf8());
    }
    out
}

#[test]
fn link_mention_rows() {
    let remont = names(&["Remont mieszkania"]);
    let rows: Vec<(&str, &str, i64, Vec<String>, &str)> = vec![
        (
            "plain, lower case",
            "- Zadzwonić w sprawie remont mieszkania jutro\n",
            0,
            remont.clone(),
            "- Zadzwonić w sprawie [[remont mieszkania]] jutro\n",
        ),
        (
            "only the given line",
            "remont mieszkania\n- remont mieszkania\n",
            1,
            remont.clone(),
            "remont mieszkania\n- [[remont mieszkania]]\n",
        ),
        (
            "whitespace run inside the name",
            "- Remont  mieszkania trwa\n",
            0,
            remont.clone(),
            "- [[Remont  mieszkania]] trwa\n",
        ),
        (
            "skips links, code and tags",
            "- [[Remont mieszkania]] `remont mieszkania` #remont-mieszkania i remont mieszkania\n",
            0,
            remont.clone(),
            "- [[Remont mieszkania]] `remont mieszkania` #remont-mieszkania i [[remont mieszkania]]\n",
        ),
        (
            "not inside a longer word",
            "- Żółwik i żółw\n",
            0,
            names(&["Żółw"]),
            "- Żółwik i [[żółw]]\n",
        ),
        (
            "Polish capitals",
            "Spotkanie ŁÓDŹ\n",
            0,
            names(&["Łódź"]),
            "Spotkanie [[ŁÓDŹ]]\n",
        ),
        (
            "longest name first",
            "- u Dom Jana na kawie\n",
            0,
            names(&["Dom", "Dom Jana"]),
            "- u [[Dom Jana]] na kawie\n",
        ),
        (
            "earliest mention wins",
            "- dom, a potem Dom Jana\n",
            0,
            names(&["Dom Jana", "Dom"]),
            "- [[dom]], a potem Dom Jana\n",
        ),
        (
            "CRLF kept",
            "pierwsza\r\n- remont mieszkania\r\nostatnia",
            1,
            remont.clone(),
            "pierwsza\r\n- [[remont mieszkania]]\r\nostatnia",
        ),
        (
            "URL is not a mention",
            "https://example.com/remont mieszkania, remont mieszkania\n",
            0,
            remont.clone(),
            "https://example.com/remont mieszkania, [[remont mieszkania]]\n",
        ),
        (
            "markdown link text",
            "[remont mieszkania](https://x.pl) remont mieszkania\n",
            0,
            remont.clone(),
            "[remont mieszkania](https://x.pl) [[remont mieszkania]]\n",
        ),
    ];
    for (row, content, line, names, expected) in rows {
        let edit = link_mention(content, line, &names, None);
        assert!(edit.ok(), "{row}");
        assert_eq!(edit.content, expected, "{row}");
        let (from, to) = (edit.from.unwrap(), edit.to.unwrap());
        assert_eq!(&edit.content[..from], &content[..from], "{row}");
        assert_eq!(
            &edit.content[from + edit.replacement.len()..],
            &content[to..],
            "{row}"
        );
    }
}

#[test]
fn link_mention_not_found() {
    let content = "- [[Remont mieszkania]] i `remont mieszkania`\n- nic\n";
    for line in [0, 1, 2, -1, 7] {
        let edit = link_mention(content, line, &names(&["Remont mieszkania"]), None);
        assert!(!edit.ok(), "{line}");
        assert_eq!(edit.content, content);
    }
    // Names shorter than two characters are never looked for.
    assert!(!link_mention("a b c\n", 0, &names(&["a"]), None).ok());
    assert!(!link_mention("tekst\n", 0, &[], None).ok());
}

#[test]
fn link_mention_custom_link() {
    let custom = |m: &str| format!("[[Projekty/Dom|{m}]]");
    let edit: MentionEdit =
        link_mention("- kupić farbę do dom\n", 0, &names(&["Dom"]), Some(&custom));
    assert!(edit.ok());
    assert_eq!(edit.mention, "dom");
    assert_eq!(edit.content, "- kupić farbę do [[Projekty/Dom|dom]]\n");
}

#[test]
fn search_terms_rows() {
    assert_eq!(
        search_terms("  Żółw  \"Remont\" -stary tag:Praca remont "),
        names(&["remont", "praca", "zolw"])
    );
    assert!(search_terms("   ").is_empty());
    assert!(search_terms("- !!").is_empty());
}

#[test]
fn match_positions_rows() {
    let text = "Żółw i żółtko, Mażółw";
    assert_eq!(
        marked(text, &match_positions(text, &names(&["zol"]), true)),
        "Żół|żół"
    );
    assert_eq!(
        marked(text, &match_positions(text, &names(&["zol"]), false)),
        "Żół|żół|żół"
    );
    assert!(match_positions(text, &[], true).is_empty());
    assert!(match_positions("", &names(&["a"]), true).is_empty());
    // Combining marks (NFD input) are highlighted with their letter.
    let nfd = "Zaz\u{307}o\u{301}łc\u{301}"; // "Zażółć" decomposed
    assert_eq!(
        match_positions(nfd, &names(&["zazolc"]), true).len(),
        nfd.chars().count()
    );
    assert!(contains_all(
        "Remont mieszkania — Łódź",
        &names(&["lodz", "remont"])
    ));
    assert!(!contains_all("Remont", &names(&["lodz"])));
}

#[test]
fn mention_positions_rows() {
    let excerpt = "…sprawie remont  mieszkania i Remontu…";
    assert_eq!(
        marked(
            excerpt,
            &mention_positions(excerpt, &names(&["Remont mieszkania"]))
        ),
        "remont  mieszkania"
    );
}

fn parse(path: &str, content: &str) -> brulion_markdown::ParsedNote {
    parse_note(path, content, &VaultConfig::default(), &TimeZone::UTC)
}

#[test]
fn tags() {
    assert_eq!(normalize_tag(" #Praca/Projekt "), "praca/projekt");
    assert_eq!(normalize_tag("#[[Do przeczytania]]"), "do przeczytania");
    assert_eq!(normalize_tag("ŻÓŁW"), "żółw");

    let note = parse(
        "Strona.md",
        "---\ntags: [Praca, \"#Dom\"]\naliases: [Strona A]\n---\n- blok #inny\n",
    );
    assert_eq!(page_tags(&note), names(&["praca", "dom"]));
    let logseq = parse("L.md", "tags:: [[Książki]], #czytanie\n\n- treść\n");
    assert_eq!(page_tags(&logseq), names(&["książki", "czytanie"]));
    let none = parse("N.md", "- tylko #blokowy tag\n");
    assert!(page_tags(&none).is_empty());
}

#[test]
fn sizes_and_names() {
    assert_eq!(human_size(512, UiLocale::Polish), "512 B");
    assert_eq!(human_size(1229, UiLocale::Polish), "1,2 kB");
    assert_eq!(human_size(1229, UiLocale::English), "1.2 kB");
    assert_eq!(
        human_size(3 * 1024 * 1024 + 400 * 1024, UiLocale::Polish),
        "3,4 MB"
    );
    assert!(compare_names("lody", "łódź").is_lt());
    assert!(compare_names("Łódź", "mak").is_lt());
    assert!(compare_names("żaba", "Zebra").is_gt());
    assert!(compare_names("Strona 2", "Strona 10").is_lt());
    assert!(compare_names("a", "A").is_ne()); // total order
    assert_eq!(
        one_line("  wiele\n  linii\ttekstu  ", 300),
        "wiele linii tekstu"
    );
    assert_eq!(one_line("abcdefghij", 5), "abcd…");
}

// A thread row's corner: how long ago, short, in each UI language.
#[test]
fn short_ages() {
    use UiLocale::{English as En, German as De, Polish as Pl};
    // (now: 2026-12-04 12:00 — a week back is 27 November, this year.)
    let rows: Vec<(&str, i64, UiLocale, &str)> = vec![
        ("seconds", 30, En, "now"),
        ("seconds pl", 30, Pl, "teraz"),
        ("seconds de", 30, De, "jetzt"),
        ("the future", -600, En, "now"),
        ("minutes", 5 * 60 + 59, En, "5 min"),
        ("minutes de", 59 * 60, De, "59 Min."),
        ("hours", 3 * 3600 + 10, En, "3 h"),
        ("hours pl", 23 * 3600, Pl, "23 godz."),
        ("hours de", 2 * 3600, De, "2 Std."),
        ("a day", 25 * 3600, En, "1 d"),
        ("a day pl", 25 * 3600, Pl, "1 dzień"),
        ("days pl", 6 * 86400, Pl, "6 dni"),
        ("days de", 3 * 86400, De, "3 T."),
        ("a week", 7 * 86400, En, "Nov 27"),
        ("a week pl", 7 * 86400, Pl, "27 lis"),
        ("a week de", 7 * 86400, De, "27. Nov."),
        ("last year", 340 * 86400, En, "Dec 29, 2025"),
        ("last year pl", 340 * 86400, Pl, "29 gru 2025"),
    ];
    let now = date(2026, 12, 4).at(12, 0, 0, 0);
    let now_ms = epoch_ms(now);
    let local = |ms: i64| {
        jiff::Timestamp::from_millisecond(ms)
            .ok()
            .map(|t| TimeZone::UTC.to_datetime(t))
    };
    for (row, ago, locale, expected) in rows {
        assert_eq!(
            short_age(now_ms - ago * 1000, now_ms, now, &local, locale),
            expected,
            "{row}"
        );
        assert_eq!(short_age(0, now_ms, now, &local, locale), "", "{row}");
    }
}

// Linked references and tag pages split a path link too, its parts coloured by the index as seen
// from the referencing note (page and folder: link colour; nothing: unresolved).
#[test]
fn path_parts_in_references() {
    let link = |target: &str, text: &str| {
        format!(
            "<a href=\"part:1:{target}\" style=\"color:#2c6aa3;text-decoration:none\">{text}</a>"
        )
    };
    let missing = |target: &str, text: &str| {
        format!(
            "<a href=\"part:1:{target}\" style=\"color:#7a5ea3;text-decoration:none\">{text}</a>"
        )
    };
    let rows: Vec<(&str, &str, &str, String)> = vec![
        (
            "a Polish folder",
            "[[Zażółć/Gęślą]]",
            "Notatka.md",
            link(
                "Za%C5%BC%C3%B3%C5%82%C4%87%2FG%C4%99%C5%9Bl%C4%85",
                "Zażółć",
            ),
        ),
        (
            "an alias",
            "[[Firma/Nowy]]",
            "Notatka.md",
            link("Firma%2FNowy", "Firma"),
        ),
        (
            "relative",
            "[[Dział/Nowy]]",
            "Klienci/N.md",
            link("Dzia%C5%82%2FNowy", "Dział"),
        ),
        (
            "nothing there",
            "[[Nowa/Strona]]",
            "Notatka.md",
            missing("Nowa%2FStrona", "Nowa"),
        ),
    ];
    for (row, markdown, from, part) in rows {
        let mut index = VaultIndex::new(VaultConfig::default());
        index.update("Zażółć/Gęślą.md", "- jaźń\n");
        index.update("Spółki/ACME.md", "---\naliases: [Firma]\n---\n- acme\n");
        index.update("Klienci/Dział/Stary.md", "- stary\n");
        index.update("Klienci/N.md", "- n\n");
        let ctx = render_context(
            None,
            Some(&index),
            from,
            Some(date(2026, 10, 14)),
            UiLocale::Polish,
            Palette::default(),
        );
        let html = InlineRenderer::new(ctx).render(markdown);
        assert!(html.contains(&part), "{row}: {html}");
        // Without an index: one link as before.
        let single = InlineRenderer::new(render_context(
            None,
            None,
            from,
            Some(date(2026, 10, 14)),
            UiLocale::Polish,
            Palette::default(),
        ))
        .render(markdown);
        assert!(!single.contains("part:"), "{row}: {single}");
    }
}
