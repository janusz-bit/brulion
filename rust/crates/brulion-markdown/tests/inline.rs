// tests/core/markdown/tst_markdown_inline.cpp — every function: wikiLinks, samePageLinks, embeds,
// escapedTablePipe, invalidWikiLinks, blockRefs, markdownLinks, images, balancedBrackets,
// notLinks, bareUrls, autolinks, emailAutolinks, emailAutolinksMatchTheRegexOnTheWholeText,
// emailAutolinksMatchTheRegexAtTheirOffset, manyAngleBracketsAreLinear, tagsUnicode, tagRules,
// findTagsGivesRanges, tagSyntax, formulasHideWhatStartsInside, offsetsAndLines, garbage,
// unclosedLinkTitlesAreLinear, pathologicalInputIsLinear, helpers, markdownDestinations,
// linkPathParts, pathologicalPathIsBounded.
//
// Offsets the C++ expects in UTF-16 units are converted (utf16_offset of the byte offsets found,
// so the expected strings stay the C++'s).

use std::time::{Duration, Instant};

use brulion_markdown::inlines::{
    has_url_scheme, parse_md_destination, parse_md_link, parse_wiki_inner,
};
use brulion_markdown::{
    Link, LinkKind, extract_inline, find_tags, link_path_parts, markdown_destination, tag_syntax,
    unique_tags,
};
use brulion_text_offsets::utf16_offset;
use brulion_util::unicode::{nfc, to_lower};

fn links(s: &str) -> Vec<Link> {
    extract_inline(s, 0, 0).links
}

fn tags(s: &str) -> Vec<String> {
    extract_inline(s, 0, 0).tags
}

fn kind_name(k: LinkKind) -> &'static str {
    match k {
        LinkKind::Wiki => "wiki",
        LinkKind::Embed => "embed",
        LinkKind::BlockRef => "blockref",
        LinkKind::BlockEmbed => "blockembed",
        LinkKind::Markdown => "markdown",
        LinkKind::Url => "url",
    }
}

/// "kind|target|heading|blockId|display|from-to@line", the offsets in UTF-16 units of `text`.
fn describe(text: &str, l: &Link) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}-{}@{}",
        kind_name(l.kind),
        l.target,
        l.heading,
        l.block_id,
        l.display,
        utf16_offset(text, l.from),
        utf16_offset(text, l.to),
        l.line
    )
}

fn describe_all(s: &str) -> Vec<String> {
    links(s).iter().map(|l| describe(s, l)).collect()
}

fn describe_first(s: &str) -> String {
    describe(s, &links(s)[0])
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// A time limit for the C++'s `limit_ms` in a debug build (as BRULION_TEST_SLOWDOWN gives the
/// C++ one).
fn budget(limit_ms: u64) -> Duration {
    Duration::from_millis(limit_ms * if cfg!(debug_assertions) { 10 } else { 2 })
}

/// A small deterministic generator (the C++ uses QRandomGenerator with a seed).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// In `[lo, hi)`.
    fn bounded(&mut self, lo: usize, hi: usize) -> usize {
        lo + (self.next() % (hi - lo) as u64) as usize
    }
}

#[test]
fn wiki_links() {
    assert_eq!(
        describe_all("see [[Page]] and [[Other Page|alias]]"),
        strings(&["wiki|Page||||4-12@0", "wiki|Other Page|||alias|17-37@0"])
    );
    assert_eq!(
        describe_first("[[Page#Heading]]"),
        "wiki|Page|Heading|||0-16@0"
    );
    assert_eq!(
        describe_first("[[Page#^abc123]]"),
        "wiki|Page||abc123||0-16@0"
    );
    assert_eq!(
        describe_first("[[Page#H1#H2|x]]"),
        "wiki|Page|H1#H2||x|0-16@0"
    );
    assert_eq!(
        describe_first("[[Zażółć gęślą jaźń]]"),
        "wiki|Zażółć gęślą jaźń||||0-21@0"
    );
}

#[test]
fn same_page_links() {
    assert_eq!(describe_first("[[#^abc]]"), "wiki|||abc||0-9@0");
    let h = &links("[[#Sekcja]]")[0];
    assert!(h.target.is_empty());
    assert_eq!(h.heading, "Sekcja");
}

#[test]
fn embeds() {
    let e = &links("![[Page#^id]]")[0];
    assert_eq!(e.kind, LinkKind::Embed);
    assert_eq!(e.target, "Page");
    assert_eq!(e.block_id, "id");
    assert_eq!(e.from, 0);
    assert_eq!(e.to, 13);
    let img = &links("![[zdjęcie.png|300]]")[0];
    assert_eq!(img.kind, LinkKind::Embed);
    assert_eq!(img.target, "zdjęcie.png");
    assert_eq!(img.display, "300");
}

#[test]
fn escaped_table_pipe() {
    let l = &links("| [[Page\\|Alias]] |")[0];
    assert_eq!(l.target, "Page");
    assert_eq!(l.display, "Alias");
}

#[test]
fn invalid_wiki_links() {
    assert!(links("[[]] [[ ]] [[open").is_empty());
    assert!(links("[[a\nb]]").is_empty());
    let nested = links("[[a [[b]]");
    assert_eq!(nested.len(), 1);
    assert_eq!(nested[0].target, "b");
    assert!(links("\\[[not a link]]").is_empty());
}

#[test]
fn block_refs() {
    assert_eq!(
        describe_all("see ((abc-123)) and !((64f0a1b2-0000-4c4c-8888-123456789abc))"),
        strings(&[
            "blockref|abc-123||abc-123||4-15@0",
            "blockembed|64f0a1b2-0000-4c4c-8888-123456789abc||64f0a1b2-0000-4c4c-8888-123456789abc||20-61@0"
        ])
    );
    assert!(links("((not valid))").is_empty());
}

#[test]
fn markdown_links() {
    let l = &links("[Brulion](https://example.com/a?b=c#frag)")[0];
    assert_eq!(l.kind, LinkKind::Markdown);
    assert_eq!(l.target, "https://example.com/a?b=c#frag");
    assert_eq!(l.display, "Brulion");
    let l = &links("[x](folder/Old%20Name.md#My%20Heading)")[0];
    assert_eq!(l.target, "folder/Old Name.md");
    assert_eq!(l.heading, "My Heading");
    let l = &links("[x](Page.md#^blk)")[0];
    assert_eq!(l.target, "Page.md");
    assert_eq!(l.block_id, "blk");
    let l = &links("[x](#local)")[0];
    assert!(l.target.is_empty());
    assert_eq!(l.heading, "local");
    assert_eq!(
        links("[x](<Some Page.md> \"title\")")[0].target,
        "Some Page.md"
    );
    assert_eq!(links("[x](Strona%20%C5%BC.md)")[0].target, "Strona ż.md");
}

#[test]
fn images() {
    let l = &links("![wykres](assets/wykres.png)")[0];
    assert_eq!(l.kind, LinkKind::Markdown);
    assert_eq!(l.target, "assets/wykres.png");
    assert_eq!(l.display, "wykres");
    assert_eq!(l.from, 0);
}

#[test]
fn balanced_brackets() {
    let l = &links("[a [b] c](x(1).md)")[0];
    assert_eq!(l.target, "x(1).md");
    assert_eq!(l.display, "a [b] c");
}

#[test]
fn not_links() {
    assert!(links("note[^1] and [label] and [x]()").is_empty());
    assert_eq!(links("[x](100%25%zz.md)")[0].target, "100%%zz.md");
}

#[test]
fn bare_urls() {
    let l = &links("Zobacz https://example.com/a_(b). Koniec")[0];
    assert_eq!(l.kind, LinkKind::Url);
    assert_eq!(l.target, "https://example.com/a_(b)");
    assert_eq!(
        links("(https://example.com/x)")[0].target,
        "https://example.com/x"
    );
    assert_eq!(
        links("HTTPS://EXAMPLE.COM, ok")[0].target,
        "HTTPS://EXAMPLE.COM"
    );
    assert!(links("xhttps://no.pl").is_empty());
    assert!(links("https://").is_empty());
    assert_eq!(
        links("Strona: https://pl.wikipedia.org/wiki/Łódź!")[0].target,
        "https://pl.wikipedia.org/wiki/Łódź"
    );
}

/// (Not in the C++ test: Qt's case-insensitive `startsWith` folds ſ to s, so "httpſ://" starts a
/// URL as "https://" does; and a URL ends at any Unicode space.)
#[test]
fn bare_urls_fold_case_as_qt() {
    assert_eq!(
        links("a httpſ://example.com b")[0].target,
        "httpſ://example.com"
    );
    assert_eq!(links("https://a.pl/x\u{3000}y")[0].target, "https://a.pl/x");
    assert_eq!(links("https://a.pl/ą\u{a0}y")[0].target, "https://a.pl/ą");
}

#[test]
fn autolinks() {
    assert!(links("<https://a.pl/x y>").is_empty());
    let l = &links("<https://a.pl/x>")[0];
    assert_eq!(l.kind, LinkKind::Url);
    assert_eq!(l.target, "https://a.pl/x");
    assert_eq!(l.from, 0);
    assert_eq!(l.to, 16);
    assert_eq!(
        links("<jan@example.com>")[0].target,
        "mailto:jan@example.com"
    );
}

#[test]
fn email_autolinks() {
    let x63 = "x".repeat(63);
    let x64 = "x".repeat(64);
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "plain",
            "<jan@example.com>".into(),
            "mailto:jan@example.com",
        ),
        (
            "local part punctuation",
            "Pisz: <jan.k+x!#$%&'*/=?^_`{|}~-@a.example.pl>.".into(),
            "mailto:jan.k+x!#$%&'*/=?^_`{|}~-@a.example.pl",
        ),
        (
            "inner of double brackets",
            "<<jan@example.com>>".into(),
            "mailto:jan@example.com",
        ),
        (
            "after other tags",
            "<b>x</b> <i>y <a@b.pl>".into(),
            "mailto:a@b.pl",
        ),
        (
            "hyphen inside a label",
            "<a@my-host.pl>".into(),
            "mailto:a@my-host.pl",
        ),
        ("label of 63", format!("<a@{x63}.pl>"), ""), // expected filled in below
        ("label of 64", format!("<a@{x64}.pl>"), ""),
        ("label starts with hyphen", "<a@-host.pl>".into(), ""),
        ("label ends with hyphen", "<a@host-.pl>".into(), ""),
        ("empty label", "<a@host..pl>".into(), ""),
        ("trailing dot", "<a@host.>".into(), ""),
        ("underscore in domain", "<a@ho_st.pl>".into(), ""),
        ("no local part", "<@host.pl>".into(), ""),
        ("two at signs", "<a@b@c.pl>".into(), ""),
        ("space", "<jan @example.com>".into(), ""),
        ("not closed", "<jan@example.com".into(), ""),
        ("Polish letter", "<żaneta@example.com>".into(), ""),
        (
            "bracket inside",
            "<jan<x@example.com>".into(),
            "mailto:x@example.com",
        ),
        // The C++ rows "lone surrogate after", "lone low surrogate after", "lone surrogate
        // before" and "lone low surrogate before" cannot be written: a Rust string holds no lone
        // surrogate. The C++ refuses an autolink with one after it (PCRE2's UTF-16 check); in
        // their place U+FFFD, which a facade gives for one: linked, as the C++ links it too.
        (
            "replacement character after",
            "<jan@example.com> \u{FFFD}".into(),
            "mailto:jan@example.com",
        ),
        (
            "replacement character before",
            "\u{FFFD} żółw <jan@example.com>".into(),
            "mailto:jan@example.com",
        ),
        (
            "surrogate pair after",
            "<jan@example.com> 😀".into(),
            "mailto:jan@example.com",
        ),
    ];
    let label63 = format!("mailto:a@{x63}.pl");
    for (name, text, target) in &rows {
        let target = if *name == "label of 63" {
            label63.as_str()
        } else {
            target
        };
        let found = links(text);
        let got = found.first().map_or("", |l| l.target.as_str());
        assert_eq!(got, target, "{name}");
    }
}

const EMAIL_REGEX: &str = r"<[A-Za-z0-9.!#$%&'*+/=?^_`{|}~-]+@[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)*>";

/// The regex's match anchored at `from`: its end.
fn regex_match_at(re: &fancy_regex::Regex, s: &str, from: usize) -> Option<usize> {
    let m = re.find_from_pos(s, from).ok()??;
    (m.start() == from).then_some(m.end())
}

#[test]
fn email_autolinks_match_the_regex_on_the_whole_text() {
    // Property: an e-mail autolink at the start of a text is what the CommonMark regex finds when
    // matched on the whole text there (the parser matches by hand).
    let whole = fancy_regex::Regex::new(EMAIL_REGEX).unwrap();
    let alphabet: Vec<char> = "abz09@.-_+~>< ąż\t!".chars().collect();
    let mut rng = Rng(1017);
    for _ in 0..20000 {
        let mut s: Vec<char> = "<jan.kowalski@poczta.example.pl>".chars().collect();
        // A valid autolink with up to four random edits, or random text.
        if rng.bounded(0, 4) == 0 {
            s = vec!['<'];
            for _ in 0..rng.bounded(1, 30) {
                s.push(alphabet[rng.bounded(0, alphabet.len())]);
            }
        } else {
            for _ in 0..rng.bounded(0, 5) {
                let at = 1 + rng.bounded(0, s.len());
                let c = alphabet[rng.bounded(0, alphabet.len())];
                match rng.bounded(0, 3) {
                    0 => s.insert(at, c),
                    1 => {
                        if at < s.len() {
                            s.remove(at);
                        }
                    }
                    _ => {
                        if at < s.len() {
                            s[at] = c;
                        }
                    }
                }
            }
        }
        let s: String = s.into_iter().collect();
        let m = regex_match_at(&whole, &s, 0);
        let found = links(&s);
        let at_start = found.first().is_some_and(|l| l.from == 0);
        assert_eq!(at_start, m.is_some(), "{s}");
        if let Some(end) = m {
            assert_eq!(found[0].to, end, "{s}");
            assert_eq!(found[0].target, format!("mailto:{}", &s[1..end - 1]), "{s}");
        }
    }
}

#[test]
fn email_autolinks_match_the_regex_at_their_offset() {
    // Property: an e-mail autolink is exactly what the CommonMark regex matches on the whole
    // paragraph at the '<'. The C++ mixes in lone surrogates (U+D800, U+DBFF, U+DC00, U+DFFF),
    // which no Rust string holds: U+FFFD (what a facade gives for one) stands in for them, and
    // no autolink is refused for it (the C++ refused >1000 for a lone surrogate after them).
    let whole = fancy_regex::Regex::new(EMAIL_REGEX).unwrap();
    let mut pieces: Vec<&str> = "<a@b.pl>|<jan@example.com>|<x@y>|<a@b| |żółw|😀|<|>|@|ab"
        .split('|')
        .collect();
    pieces.extend(["\u{FFFD}"; 4]);
    let mut rng = Rng(1018);
    let mut linked = 0;
    let mut refused = 0;
    for _ in 0..20000 {
        let mut s = String::new();
        for _ in 0..rng.bounded(1, 9) {
            s.push_str(pieces[rng.bounded(0, pieces.len())]);
        }
        let mut expected = Vec::new();
        let mut from = 0;
        while let Some(p) = s[from..].find('<') {
            let at = from + p;
            if let Some(end) = regex_match_at(&whole, &s, at) {
                expected.push((at, end, format!("mailto:{}", &s[at + 1..end - 1])));
                from = end;
            } else {
                // An autolink on its own, refused only in the whole paragraph?
                if let Some(close) = s[at..].find('>')
                    && regex_match_at(&whole, &s[at..=at + close], 0).is_some()
                {
                    refused += 1;
                }
                from = at + 1;
            }
        }
        let found = links(&s);
        assert_eq!(found.len(), expected.len(), "{s}");
        for (l, (from, to, target)) in found.iter().zip(&expected) {
            assert_eq!(l.from, *from, "{s}");
            assert_eq!(l.to, *to, "{s}");
            assert_eq!(&l.target, target, "{s}");
        }
        linked += found.len();
    }
    assert!(linked > 1000, "{linked}");
    assert_eq!(refused, 0);
}

#[test]
fn many_angle_brackets_are_linear() {
    // Review regression (perf plan N6): 20 000 inline tags took seconds with a regex per '<'.
    let tags = format!("{}<jan@example.com>", "<span>a</span> ".repeat(20000));
    let less_than = format!("{}<jan@example.com>", "a < b ".repeat(50000));
    let t = Instant::now();
    let a = links(&tags);
    let b = links(&less_than);
    assert!(t.elapsed() < budget(2000), "{:?}", t.elapsed());
    assert_eq!(a.len(), 1);
    assert_eq!(a[0].target, "mailto:jan@example.com");
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].from, less_than.len() - 17);
}

#[test]
fn tags_unicode() {
    assert_eq!(
        tags("#zakupy/spożywcze #Łódź #a_b-c #[[dwa słowa]]"),
        strings(&["zakupy/spożywcze", "Łódź", "a_b-c", "dwa słowa"])
    );
}

#[test]
fn tag_rules() {
    assert_eq!(
        tags("#1 #2026 #1a (#ok) a#nie x.#nie"),
        strings(&["1a", "ok"])
    );
    assert!(tags("# Heading").is_empty());
    assert!(tags("`#code` ``#x``").is_empty());
    assert!(tags("[[Page#Heading]] [x](#anchor) https://x.pl/#frag \\#esc %%#hidden%%").is_empty());
    assert_eq!(tags("#Praca #praca #PRACA"), strings(&["Praca"]));
    assert_eq!(tags("#a/b/"), strings(&["a/b"]));
    assert_eq!(tags("#spoz\u{0307}ywcze"), strings(&["spożywcze"]));
    assert!(tags("TODO [#A] zadanie").is_empty());
    assert_eq!(tags("tekst\u{00a0}#tag"), strings(&["tag"]));
    // Numbers in any script are no tags; a letter or another digit kind makes one.
    assert!(tags("#٣ #١٢ #１２ #- #_ #/").is_empty());
    assert_eq!(tags("#٣a #12_"), strings(&["٣a", "12_"]));
}

#[test]
fn find_tags_gives_ranges() {
    let text = "a #Łódź i (#x/y/) #[[dwa słowa]] `#kod` [[S#n]] #1";
    let spans = find_tags(text);
    assert_eq!(spans.len(), 3);
    assert_eq!(spans[0].name, "Łódź");
    assert_eq!(&text[spans[0].from..spans[0].to], "#Łódź");
    assert_eq!(spans[1].name, "x/y");
    assert_eq!(&text[spans[1].from..spans[1].to], "#x/y");
    assert_eq!(spans[2].name, "dwa słowa");
    assert_eq!(&text[spans[2].from..spans[2].to], "#[[dwa słowa]]");
    // Same tags as extract_inline(), not deduplicated.
    let names: Vec<String> = find_tags("#a #A #b").into_iter().map(|s| s.name).collect();
    assert_eq!(names, strings(&["a", "A", "b"]));
    assert_eq!(extract_inline("#a #A #b", 0, 0).tags, strings(&["a", "b"]));
    assert!(find_tags("").is_empty());
}

#[test]
fn tag_syntax_rows() {
    // tag_syntax(): the tag that names a page, simple when that reads back as the same name.
    let rows: &[(&str, &str, &str)] = &[
        ("word", "praca", "#praca"),
        ("polish", "żółw", "#żółw"),
        ("nested", "Remont/Łazienka", "#Remont/Łazienka"),
        ("dash and underscore", "do-zrobienia_2", "#do-zrobienia_2"),
        ("trimmed", "  praca  ", "#praca"),
        ("trailing slash", "a/", "#a"),
        ("date", "2026-10-13", "#2026-10-13"),
        ("space", "Jan Kowalski", "#[[Jan Kowalski]]"),
        ("plus", "C++", "#[[C++]]"),
        ("hash", "C#", "#[[C#]]"),
        ("digits", "2026", "#[[2026]]"),
        ("arabic digits", "١٢", "#[[١٢]]"),
        ("dot", "Dr. Nowak", "#[[Dr. Nowak]]"),
        ("only punctuation", "-_", "#[[-_]]"),
        ("emoji", "☕ kawa", "#[[☕ kawa]]"),
        (
            "NFD",
            "z\u{0307}o\u{0301}\u{0142}w",
            "#\u{017C}\u{00F3}\u{0142}w",
        ),
        ("empty", "", ""),
        ("blank", "   ", ""),
        ("slashes", "//", ""),
        ("bracket", "a]b", ""),
        ("open bracket", "a[b", ""),
        ("pipe", "x|y", ""),
        ("line break", "a\nb", ""),
    ];
    for &(row, name, tag) in rows {
        assert_eq!(tag_syntax(name), tag, "{row}");
        // What it writes reads back as the name (the key).
        if !tag.is_empty() {
            let read = tags(&format!("x {tag} y"));
            assert_eq!(read.len(), 1, "{row}");
            let key = to_lower(&nfc(name.trim()));
            assert_eq!(to_lower(&read[0]), key.trim_end_matches('/'), "{row}");
        }
    }
}

#[test]
fn formulas_hide_what_starts_inside() {
    // What starts inside a formula is part of the formula (SYNTAX §11), as the editor shows it:
    // no tag, link or URL for the index; whatever starts first wins, as in the renderer.
    let rows: &[(&str, &str, &[&str], &[&str])] = &[
        (
            "tag and wiki link in formulas",
            "$x \\in A #B$ oraz $[[Strona]]$",
            &[],
            &[],
        ),
        // The Trilium importer writes 0.6x macros like this one as a formula.
        (
            "trilium macro",
            "Makro $% \\f is #1f(#2) \\int_{-\\infty}^\\infty \\hat\\xi\\,e^{2 \\pi i}$ koniec",
            &[],
            &[],
        ),
        (
            "tags around a formula",
            "#przed $x^2$ #po i [[Łąka]]",
            &["przed", "po"],
            &["Łąka"],
        ),
        (
            "formula in a wiki alias",
            "[[Wzory|$x^2$ #wzór]] #tag",
            &["tag"],
            &["Wzory"],
        ),
        (
            "formula in a link label",
            "[$\\alpha$ i #tag](Wzory.md) #źródło",
            &["źródło"],
            &["Wzory.md"],
        ),
        (
            "link starts before the formula",
            "[[a $b]] c$ #d",
            &["d"],
            &["a $b"],
        ),
        (
            "url in a formula",
            "$f(https://example.org)$ i https://brulion.pl",
            &[],
            &["https://brulion.pl"],
        ),
        (
            "embed and block ref in formulas",
            "$![[obraz.png]]$ $((abc123))$ ((def456))",
            &[],
            &["def456"],
        ),
        (
            "prices are no formula",
            "Stawka 10$/h #pilne, w weekend 15$/h.",
            &["pilne"],
            &[],
        ),
        ("escaped dollars", "\\$5 #tag \\$", &["tag"], &[]),
        ("dollars in code", "`$x` #tag [[Ś]] `$`", &["tag"], &["Ś"]),
        ("over a line break", "$a\n#b$ #c", &["c"], &[]),
        ("not over a blank line", "$a\n\n#b$", &["b"], &[]),
        (
            "display over lines",
            "$$\n#b [[S]]\n\n#c\n$$ #d",
            &["d"],
            &[],
        ),
    ];
    for &(row, text, tags, links) in rows {
        let scan = extract_inline(text, 0, 0);
        let targets: Vec<&str> = scan.links.iter().map(|l| l.target.as_str()).collect();
        assert_eq!(scan.tags, strings(tags), "{row}");
        assert_eq!(targets, links, "{row}");
        let names: Vec<String> = find_tags(text).into_iter().map(|t| t.name).collect();
        assert_eq!(names, strings(tags), "{row}");
    }
}

#[test]
fn offsets_and_lines() {
    let r = extract_inline("first\nsecond [[P]]", 100, 7);
    assert_eq!(r.links[0].line, 8);
    assert_eq!(r.links[0].from, 113);
    assert_eq!(r.links[0].to, 118);
    let r = extract_inline("a\r\nb [[P]]", 10, 0);
    assert_eq!(r.links[0].line, 1);
    assert_eq!(r.links[0].from, 15);
    assert_eq!(r.links[0].to, 20);
}

#[test]
fn garbage() {
    let junk = "[[((([](<>)!#\\`%%]]((!![[#^|]]]((((".repeat(50);
    extract_inline(&junk, 0, 0); // must not panic
}

#[test]
fn unclosed_link_titles_are_linear() {
    // Review regression: a link title opened with '(' (or a quote) that never closes made every
    // '[' search to the end of the text (quadratic).
    let s = "[a](b (".repeat(300000);
    let quotes = "[ż](c \"x".repeat(100000);
    let t = Instant::now();
    assert!(extract_inline(&s, 0, 0).links.is_empty());
    assert_eq!(
        extract_inline("[a](b (tytuł)) [c](d \"t\")", 0, 0)
            .links
            .len(),
        2
    );
    extract_inline(&quotes, 0, 0);
    assert!(t.elapsed() < budget(4000), "{:?}", t.elapsed());
}

#[test]
fn pathological_input_is_linear() {
    let brackets = format!("{}{}", "[[".repeat(20000), "[(".repeat(20000));
    let mut url = format!("see https://a.b/{}", "()".repeat(5000));
    let expected_url = url[4..].to_string();
    url.push_str(&")".repeat(20000));
    let many = "[[a]] ".repeat(60000);
    let open_images = "![".repeat(100000);
    let open_links = "[x ".repeat(100000);
    let t = Instant::now();
    extract_inline(&brackets, 0, 0);
    let u = extract_inline(&url, 0, 0);
    let m = extract_inline(&many, 0, 0);
    extract_inline(&open_images, 0, 0);
    extract_inline(&open_links, 0, 0);
    assert!(t.elapsed() < budget(4000), "{:?}", t.elapsed());
    assert_eq!(u.links[0].target, expected_url);
    assert_eq!(m.links.len(), 60000);
}

#[test]
fn helpers() {
    let w = parse_wiki_inner("  A  #  H  | d ").unwrap();
    assert_eq!(w.target, "A");
    assert_eq!(w.heading, "H");
    assert_eq!(w.display, "d");
    assert!(parse_wiki_inner("|x").is_none());
    assert_eq!(
        parse_md_destination("C:\\notes\\a.md").target,
        "C:\\notes\\a.md"
    );
    assert_eq!(
        parse_md_destination("mailto:a@b.pl").target,
        "mailto:a@b.pl"
    );
    assert!(parse_md_link("[a](b", 0).is_none());
    assert!(has_url_scheme("https://x"));
    assert!(!has_url_scheme("C:/x"));
    assert!(!has_url_scheme("Page.md"));
    assert_eq!(
        unique_tags(&strings(&["A", "a", "B"])),
        strings(&["A", "B"])
    );
}

#[test]
fn markdown_destinations() {
    // (source, the text at the range or "-" for none, angle)
    let rows: &[(&str, &str, &str, bool)] = &[
        (
            "picture",
            "![kot](https://example.com/kot.jpg)",
            "https://example.com/kot.jpg",
            false,
        ),
        (
            "link",
            "[Mój dom](Projekty/M%C3%B3j%20dom.md#Plan)",
            "Projekty/M%C3%B3j%20dom.md#Plan",
            false,
        ),
        (
            "title naming the url",
            "![k](https://example.com/kot.jpg \"źródło: https://example.com/kot.jpg\")",
            "https://example.com/kot.jpg",
            false,
        ),
        (
            "title with brackets",
            "![k](https://example.com/a.png \"a](b\")",
            "https://example.com/a.png",
            false,
        ),
        (
            "alt naming the url",
            "![https://example.com/a.png](https://example.com/a.png)",
            "https://example.com/a.png",
            false,
        ),
        (
            "escapes kept",
            "![](https://example.com/Foo_\\(1\\)\\_b.jpg)",
            "https://example.com/Foo_\\(1\\)\\_b.jpg",
            false,
        ),
        (
            "parentheses",
            "![](https://pl.wikipedia.org/wiki/Kot_(zwierzę).png)",
            "https://pl.wikipedia.org/wiki/Kot_(zwierzę).png",
            false,
        ),
        (
            "angle",
            "![ż](  <https://example.com/mój kot.png> 'tytuł' )",
            "https://example.com/mój kot.png",
            true,
        ),
        // Code spans and comments are masked, as the lexer reads the link: their `]` or quote
        // ends nothing.
        (
            "code span in alt",
            "![wykres `a]b`](https://example.com/w.png)",
            "https://example.com/w.png",
            false,
        ),
        (
            "code span bracket only",
            "![`]` ikona](https://example.com/i.png)",
            "https://example.com/i.png",
            false,
        ),
        (
            "code span in title",
            "![ż](https://example.com/a.png \"a `\"` b\")",
            "https://example.com/a.png",
            false,
        ),
        (
            "comment in alt",
            "![a %%]%% b](https://example.com/a.png)",
            "https://example.com/a.png",
            false,
        ),
        ("empty", "![]()", "", false),
        ("wiki", "![[kot.png]]", "-", false),
        ("unclosed", "![a](https://example.com/a.png", "-", false),
        ("more after", "![a](a.png) tekst", "-", false),
        ("no link", "zwykły tekst", "-", false),
        ("blank", "", "-", false),
    ];
    for &(row, source, dest, angle) in rows {
        let d = markdown_destination(source);
        if dest == "-" {
            assert_eq!(d, None, "{row}");
            continue;
        }
        let d = d.unwrap_or_else(|| panic!("{row}"));
        assert!(d.to >= d.from && d.to <= source.len(), "{row}");
        assert_eq!(&source[d.from..d.to], dest, "{row}");
        assert_eq!(d.angle, angle, "{row}");
    }
}

#[test]
fn link_path_parts_rows() {
    // (target, "from-to,from-to" in UTF-16 units; "" — one link)
    let mut sixteen = String::new();
    let mut sixteen_parts = String::new();
    for k in 0..16 {
        if k > 0 {
            sixteen.push('/');
            sixteen_parts.push(',');
        }
        sixteen.push('ą');
        sixteen_parts.push_str(&format!("{}-{}", 2 * k, 2 * k + 1));
    }
    let seventeen = format!("{sixteen}/ą");
    let rows: Vec<(&str, &str, &str)> = vec![
        ("two parts", "Firma/Adam cośtam", "0-5,6-17"),
        ("three parts", "A/B/C", "0-1,2-3,4-5"),
        ("spaces around the slash", "A / B", "0-1,4-5"),
        ("Polish", "Zażółć/gęślą jaźń", "0-6,7-17"),
        ("a single name", "Firma", ""),
        ("trailing slash", "Firma/", ""),
        ("leading slash", "/Firma/Adam", ""),
        ("explicitly relative", "./A/B", ""),
        ("up", "../A/B", ""),
        ("a dot part", "A/./B", ""),
        ("a dot-dot part", "A/../B", ""),
        ("an empty part", "A//B", ""),
        ("a blank part", "A/ /B", ""),
        ("a backslash", "A\\B/C", ""),
        ("a URL", "https://x.pl/a", ""),
        ("a Windows drive", "C:/x/y", ""),
        ("an attachment", "assets/plan.png", ""),
        ("an attachment in upper case", "assets/PLAN.PDF", ""),
        ("a date is no extension", "Raporty/2026.10", "0-7,8-15"),
        ("Dr. Smith", "Dr. Smith/Notatki", "0-9,10-17"),
        ("a written .md", "Firma/Adam.md", "0-5,6-13"),
        ("an extension on a folder", "plan.pdf/x", "0-8,9-10"),
        ("16 parts", &sixteen, &sixteen_parts),
        ("17 parts", &seventeen, ""),
        ("empty", "", ""),
        ("only a slash", "/", ""),
    ];
    for (row, target, parts) in rows {
        let got: Vec<String> = link_path_parts(target)
            .iter()
            .map(|p| {
                format!(
                    "{}-{}",
                    utf16_offset(target, p.from),
                    utf16_offset(target, p.to)
                )
            })
            .collect();
        assert_eq!(got.join(","), parts, "{row}");
    }
}

#[test]
fn pathological_path_is_bounded() {
    // Thousands of parts: one link, found in linear time.
    let target = format!("{}ż", "ż/".repeat(100000));
    let t = Instant::now();
    assert!(link_path_parts(&target).is_empty());
    assert!(t.elapsed() < budget(1000), "{:?}", t.elapsed());
}
