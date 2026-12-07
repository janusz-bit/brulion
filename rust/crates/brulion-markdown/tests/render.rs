//! Port of `tests/core/markdown/tst_markdown_render.cpp` (InlineRenderer: exact Qt rich text for
//! inline Markdown, chips, links, hidden syntax, escaping of hostile input, block-level rendering).
//! Carries all of its test functions: inlineMarkdown, links, linkTitles, inlineQueries,
//! inlineQueryWithoutTheCalculator, taskDependencies, taskChips, linkParts,
//! linkPartsNeedTheCallback, linkPartsNotForOtherTitles, linkPartUrls, malformedLinkPartUrls,
//! nestedTags, hoveredLink, findHighlight, findHighlightColorIsSafe, linkUrlAt,
//! oneLetterWordsKeepTheNextWord, formulas, indexAgreesAboutFormulas,
//! quotedDisplayFormulaKeepsItsLines, hostileInput, tasksAndChips, recurrenceChips,
//! longChipsWrapBetweenWords, hiddenAndProperties, transclusionsHidden, taskCheckboxHidden,
//! englishLocale, withoutCallbacksOrToday, paletteIsSanitised, escapeHelper, renderBlocks,
//! reminderRangesPointIntoTheBody, dateLinksPointIntoTheBody, tokenLinksPointIntoTheBody,
//! onlyWhitelistedTags, unmatchedDelimitersAreLinear, largeInputIsFast.
//!
//! Every rendering goes through `render_common` (the render-parity check of
//! `renderparity.cpp`). The `reminder:` / `date:` / … href ranges are UTF-16 units, as the C++
//! writes them; `link_url_at` takes byte positions (the C++'s UTF-16 positions converted).

mod render_common;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use brulion_dates::UiLocale;
use brulion_markdown::{
    BlockKind, INLINE_CALC_ERROR, InlineQueryView, InlineRenderer, LinkPartTargetKind, Palette,
    RenderContext, TaskDependencyView, TokenKind, VaultConfig, extract_inline, find_tokens,
    journal_link_title, link_part_url, link_path_parts, parse_link_part_url, render_math,
    task_chips_html, task_time_label,
};
use brulion_text_offsets::{utf8_offset, utf16_len};
use jiff::civil::date;

// --- helpers (the C++ file's anonymous namespace) -----------------------------------------------

/// A context with short colour names so the expected HTML stays readable.
fn context_in(locale: UiLocale) -> RenderContext<'static> {
    RenderContext {
        today: Some(date(2026, 10, 14)),
        locale,
        palette: Palette {
            link: "L".into(),
            unresolved: "U".into(),
            muted: "M".into(),
            code_background: "C".into(),
            highlight_background: "H".into(),
            tag: brulion_markdown::ChipColors::new("TF", "TB"),
            due: brulion_markdown::ChipColors::new("DF", "DB"),
            overdue: brulion_markdown::ChipColors::new("OF", "OB"),
            scheduled: brulion_markdown::ChipColors::new("SF", "SB"),
            reminder: brulion_markdown::ChipColors::new("RF", "RB"),
            alarm: brulion_markdown::ChipColors::new("AF", "AB"),
            recurrence: brulion_markdown::ChipColors::new("EF", "EB"),
            done: brulion_markdown::ChipColors::new("XF", "XB"),
            neutral: brulion_markdown::ChipColors::new("NF", "NB"),
        },
        resolve_page: Some(Rc::new(|target: &str| {
            (target != "Brak" && target != "Projekty/Brak").then(|| format!("{target}.md"))
        })),
        block_text: Some(Rc::new(|id: &str| match id {
            "abc" => Some("Treść <b>bloku</b>".into()),
            "znaczniki" => Some("Umowa z **sąsiadami** z [[2026-10-22]] i [[Dom|domem]]".into()),
            _ => None,
        })),
        // The block a [[target#^id]] leads to: per page ("Inna" has its own ^abc).
        linked_block_text: Some(Rc::new(|target: &str, id: &str| {
            if target == "Inna" && id == "abc" {
                return Some("Inny blok, to samo id".into());
            }
            match id {
                "abc" => Some("Treść <b>bloku</b>".into()),
                "dlugi" => Some(
                    "Zażółć gęślą jaźń\n  i dalej: bardzo długi tekst bloku, który nie mieści się w odnośniku wcale"
                        .into(),
                ),
                // 📅 (a surrogate pair) at UTF-16 58–59, across the cut
                "emoji" => Some("a".repeat(57) + " 📅 i dalej tekst"),
                // "é" as e + a combining acute accent at 58–59
                "akcent" => Some("b".repeat(58) + "e\u{301} i dalej tekst"),
                // the index keeps a block's Markdown
                "znaczniki" => Some(
                    "Ekipa o 9:00 (umowa z **sąsiadami** z [[2026-10-22]] i [[Dom|domem]], `kod`)"
                        .into(),
                ),
                _ => None,
            }
        })),
        inline_calc: Some(Rc::new(|expr: &str| {
            if expr == "2 + 2" {
                "4".into()
            } else {
                String::new()
            }
        })),
        ..RenderContext::default()
    }
}

fn context() -> RenderContext<'static> {
    context_in(UiLocale::Polish)
}

/// `render()` with context(), parity checked.
fn render(text: &str) -> String {
    render_with(&context(), text)
}

fn render_with(ctx: &RenderContext<'_>, text: &str) -> String {
    render_common::render(&InlineRenderer::new(ctx.clone()), text)
}

fn render_block_with(ctx: &RenderContext<'_>, body: &str, kind: BlockKind) -> String {
    render_common::render_block(&InlineRenderer::new(ctx.clone()), body, kind)
}

/// context() with the path parts of page links: the prefixes "Firma", "A", "A/B", "Zażółć" are
/// pages, "Projekty" a folder, anything else ("Nowa") new.
fn parts_context() -> RenderContext<'static> {
    RenderContext {
        resolve_link_part: Some(Rc::new(|target: &str, part: usize| {
            let parts = link_path_parts(target);
            if part < 1 || part >= parts.len() {
                return LinkPartTargetKind::New;
            }
            match &target[..parts[part - 1].to] {
                "Firma" | "A" | "A/B" | "Zażółć" => LinkPartTargetKind::Page,
                "Projekty" => LinkPartTargetKind::Folder,
                _ => LinkPartTargetKind::New,
            }
        })),
        ..context()
    }
}

/// A parent part's anchor (`enc`: the whole target percent-encoded).
fn part(k: usize, enc: &str, color: &str, label: &str) -> String {
    format!("<a href=\"part:{k}:{enc}\" style=\"color:{color};text-decoration:none\">{label}</a>")
}

/// The muted separator between two parts.
fn sep_text(text: &str) -> String {
    format!("<span style=\"color:M\">{text}</span>")
}

fn sep() -> String {
    sep_text("/")
}

fn link(href: &str, color: &str, label: &str) -> String {
    format!("<a href=\"{href}\" style=\"color:{color};text-decoration:none\">{label}</a>")
}

fn chip(fg: &str, bg: &str, text: &str) -> String {
    format!(
        "<span style=\"background-color:{bg};color:{fg}\">&nbsp;{}&nbsp;</span>",
        text.replace(' ', "&nbsp;")
    )
}

fn reminder_chip(from: usize, to: usize, fg: &str, bg: &str, text: &str) -> String {
    format!(
        "<a href=\"reminder:{from}-{to}\" style=\"text-decoration:none\">{}</a>",
        chip(fg, bg, text)
    )
}

fn tag(href: &str, name: &str) -> String {
    format!(
        "<a href=\"tag:{href}\" style=\"color:TF;background-color:TB;text-decoration:none\">&nbsp;#{name}&nbsp;</a>"
    )
}

const CODE: &str = "<code style=\"background-color:C\">";

/// Checks rows of (name, input, expected) with `f`.
fn check(rows: &[(&str, String, String)], f: impl Fn(&str) -> String) {
    for (name, input, expected) in rows {
        assert_eq!(&f(input), expected, "row {name:?}: input {input:?}");
    }
}

fn row(
    name: &str,
    input: impl Into<String>,
    expected: impl Into<String>,
) -> (&str, String, String) {
    (name, input.into(), expected.into())
}

/// `<a href="…">` values in order.
fn hrefs(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find("<a href=\"") {
        let after = &rest[at + 9..];
        let end = after.find('"').unwrap_or(after.len());
        out.push(after[..end].to_string());
        rest = &after[end..];
    }
    out
}

/// `html` without its tags (`<[^>]*>` removed).
fn without_tags(html: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => inside = false,
            c if !inside => out.push(c),
            _ => {}
        }
    }
    out
}

/// Every `<scheme>:<from>-<to>` link range in `html` (`href="` before it when `in_href`), in
/// order: (scheme, from, to) in UTF-16 units.
fn ranges(html: &str, schemes: &[&str], in_href: bool) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    for (at, _) in html.match_indices(if in_href { "href=\"" } else { "" }) {
        let rest = &html[at + if in_href { 6 } else { 0 }..];
        for scheme in schemes {
            let Some(after) = rest.strip_prefix(&format!("{scheme}:")) else {
                continue;
            };
            let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
            let n = digits(after);
            if n == 0 || after.as_bytes().get(n) != Some(&b'-') {
                continue;
            }
            let m = digits(&after[n + 1..]);
            if m == 0 || (in_href && after.as_bytes().get(n + 1 + m) != Some(&b'"')) {
                continue;
            }
            out.push((
                scheme.to_string(),
                after[..n].parse().unwrap(),
                after[n + 1..n + 1 + m].parse().unwrap(),
            ));
        }
    }
    out
}

/// The byte range of the UTF-16 range `from..to` of `text`.
fn slice16(text: &str, from: usize, to: usize) -> &str {
    &text[utf8_offset(text, from)..utf8_offset(text, to)]
}

/// The C++'s UTF-16 position as a byte position (past the end: as far past it; -1: never one).
fn at16(text: &str, position: i64) -> usize {
    if position < 0 {
        return usize::MAX;
    }
    let p = position as usize;
    let len = utf16_len(text);
    if p > len {
        text.len() + (p - len)
    } else {
        utf8_offset(text, p)
    }
}

// --- tests --------------------------------------------------------------------------------------

#[test]
fn inline_markdown() {
    let rows = [
        row(
            "plain polish",
            "zwykły tekst ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ",
            "zwykły tekst ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ",
        ),
        // "i" keeps the next word
        row(
            "emphasis",
            "**pogrubienie** i *kursywa* oraz _też_",
            "<b>pogrubienie</b> i\u{a0}<i>kursywa</i> oraz <i>też</i>",
        ),
        row(
            "strike highlight",
            "~~skreślone~~ ==ważne==",
            "<s>skreślone</s> <span style=\"background-color:H\">ważne</span>",
        ),
        row("triple", "***oba***", "<i><b>oba</b></i>"),
        row("nested", "**bold *it* bold**", "<b>bold <i>it</i> bold</b>"),
        row(
            "intraword underscore",
            "snake_case_name i 2 * 3 * 4",
            "snake_case_name i\u{a0}2 * 3 * 4",
        ),
        row("unclosed", "**niezamknięte", "**niezamknięte"),
        row("single tilde and equals", "~a~ a = b =c=", "~a~ a = b =c="),
        row("code", "`kod <b>`", format!("{CODE}kod &lt;b&gt;</code>")),
        row(
            "code keeps markup",
            "`**x** [[y]] #z`",
            format!("{CODE}**x** [[y]] #z</code>"),
        ),
        row(
            "double backticks",
            "`` a ` b ``",
            format!("{CODE}a ` b</code>"),
        ),
        row(
            "inline calc",
            "wynik `= 2 + 2`",
            format!("wynik {}", chip("NF", "NB", "4")),
        ),
        row(
            "inline calc unknown",
            "`= nieznane`",
            format!("{CODE}= nieznane</code>"),
        ),
        row(
            "html escaped",
            "<script>alert(1)</script> & \"cudzysłów\"",
            "&lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;cudzysłów&quot;",
        ),
        row("html comment hidden", "a <!-- ukryte --> b", "a  b"),
        row(
            "comment hidden",
            "Widoczne %%ukryte [[X]]%% dalej",
            "Widoczne  dalej",
        ),
        row("line breaks", "linia 1\nlinia 2", "linia 1<br/>linia 2"),
        row(
            "escapes",
            "\\*nie kursywa\\* \\[[nie link]]",
            "*nie kursywa* [[nie link]]",
        ),
        row(
            "hard line break",
            "linia 1\\\nlinia 2\\\r\nkoniec \\",
            "linia 1<br/>linia 2<br/>koniec \\",
        ),
        row("footnote", "tekst[^1]", "tekst<sup>1</sup>"),
        row(
            "javascript text",
            "javascript:alert(1)",
            "javascript:alert(1)",
        ),
    ];
    check(&rows, render);
}

#[test]
fn links() {
    let rows = [
        row("wiki", "[[Strona]]", link("page:Strona", "L", "Strona")),
        row("unresolved", "[[Brak]]", link("page:Brak", "U", "Brak")),
        row(
            "alias heading",
            "[[Projekty/Dom#Plan|dom]]",
            link("page:Projekty%2FDom#Plan", "L", "dom"),
        ),
        row(
            "block link",
            "[[Strona#^blok1]]",
            link("page:Strona#^blok1", "L", "Strona › ^blok1"),
        ),
        // A known block: its text (escaped), like ((id)); cut after 60 characters.
        row(
            "block link text",
            "[[Strona#^abc]]",
            link(
                "page:Strona#^abc",
                "L",
                "Strona › Treść &lt;b&gt;bloku&lt;/b&gt;",
            ),
        ),
        row(
            "block link long text",
            "[[Strona#^dlugi]]",
            link(
                "page:Strona#^dlugi",
                "L",
                "Strona › Zażółć gęślą jaźń i dalej: bardzo długi tekst bloku, który…",
            ),
        ),
        // Cut at a whole character: never inside a surrogate pair or before a combining mark.
        row(
            "block link cut before an emoji",
            "[[Strona#^emoji]]",
            link(
                "page:Strona#^emoji",
                "L",
                &format!("Strona › {}…", "a".repeat(57)),
            ),
        ),
        row(
            "block link cut before an accent",
            "[[Strona#^akcent]]",
            link(
                "page:Strona#^akcent",
                "L",
                &format!("Strona › {}…", "b".repeat(58)),
            ),
        ),
        // The block's Markdown as the text it shows: links by their labels, no emphasis marks —
        // never raw "[[" cut by the 60 characters.
        row(
            "block link text without markup",
            "[[Strona#^znaczniki]]",
            link(
                "page:Strona#^znaczniki",
                "L",
                "Strona › Ekipa o 9:00 (umowa z sąsiadami z 2026-10-22 i domem, kod)",
            ),
        ),
        // Another page's block with the same id is another block.
        row(
            "block link same id elsewhere",
            "[[Inna#^abc]]",
            link("page:Inna#^abc", "L", "Inna › Inny blok, to samo id"),
        ),
        row(
            "same page block link",
            "[[#^abc]]",
            link("page:#^abc", "L", "Treść &lt;b&gt;bloku&lt;/b&gt;"),
        ),
        row(
            "block link alias",
            "[[Strona#^abc|tutaj]]",
            link("page:Strona#^abc", "L", "tutaj"),
        ),
        row(
            "same page",
            "[[#Sekcja]]",
            link("page:#Sekcja", "L", "Sekcja"),
        ),
        row(
            "polish",
            "[[Żółw]]",
            link("page:%C5%BB%C3%B3%C5%82w", "L", "Żółw"),
        ),
        row(
            "embed file",
            "![[obraz.png]]",
            link("page:obraz.png", "L", "📎 obraz.png"),
        ),
        row(
            "embed page",
            "![[Strona]]",
            link("page:Strona", "L", "⧉ Strona"),
        ),
        row(
            "external",
            "[strona](https://example.com/a?b=c&d=e)",
            link("ext:https://example.com/a?b=c&amp;d=e", "L", "strona"),
        ),
        row(
            "label markup",
            "[**pogrubiony** link](https://example.com)",
            link("ext:https://example.com", "L", "<b>pogrubiony</b> link"),
        ),
        row(
            "label no links",
            "[a [[X]] #t](https://e.pl)",
            link("ext:https://e.pl", "L", "a\u{a0}[[X]] #t"),
        ),
        row(
            "mailto",
            "[x](mailto:jan@example.com)",
            link("ext:mailto:jan@example.com", "L", "x"),
        ),
        row(
            "brulion link",
            "[dodaj](brulion://capture?text=Mleko%202%25)",
            link("ext:brulion://capture?text=Mleko%202%25", "L", "dodaj"),
        ),
        row(
            "relative",
            "[notatka](Folder/Moja%20notatka.md#Sekcja)",
            link("page:Folder%2FMoja%20notatka.md#Sekcja", "L", "notatka"),
        ),
        row(
            "image",
            "![wykres](https://x.pl/a.png)",
            link("ext:https://x.pl/a.png", "L", "🖼&nbsp;wykres"),
        ),
        row(
            "bare url",
            "https://example.com/x.",
            link("ext:https://example.com/x", "L", "https://example.com/x") + ".",
        ),
        row(
            "autolink",
            "<https://a.pl>",
            link("ext:https://a.pl", "L", "https://a.pl"),
        ),
        row(
            "email autolink",
            "<jan@example.com>",
            link("ext:mailto:jan@example.com", "L", "jan@example.com"),
        ),
        row(
            "angle destination",
            "[x](<https://a.pl/x y>)",
            link("ext:https://a.pl/x%20y", "L", "x"),
        ),
        row("tag", "#zakupy", tag("zakupy", "zakupy")),
        row(
            "bracket tag",
            "#[[dwa słowa]]",
            tag("dwa%20s%C5%82owa", "dwa słowa"),
        ),
        row(
            "block ref",
            "((abc))",
            link("block:abc", "L", "Treść &lt;b&gt;bloku&lt;/b&gt;"),
        ),
        row(
            "block ref without markup",
            "((znaczniki))",
            link(
                "block:znaczniki",
                "L",
                "Umowa z sąsiadami z 2026-10-22 i domem",
            ),
        ),
        row(
            "unknown block ref",
            "((nieznany))",
            link("block:nieznany", "U", "((nieznany))"),
        ),
        row(
            "block embed",
            "!((abc))",
            link("block:abc", "L", "⧉ Treść &lt;b&gt;bloku&lt;/b&gt;"),
        ),
        row(
            "emphasis around link",
            "**pogrubiony [[Link]] tekst**",
            format!("<b>pogrubiony {} tekst</b>", link("page:Link", "L", "Link")),
        ),
        row(
            "italic link",
            "*[[Link]]*",
            format!("<i>{}</i>", link("page:Link", "L", "Link")),
        ),
    ];
    check(&rows, render);
}

#[test]
fn link_titles() {
    // RenderContext::link_title changes what a link shows, never where it goes.
    let mut c = context();
    c.link_title = Some(Rc::new(|target: &str| {
        (target == "Strona").then(|| "Strona <główna>".to_string())
    }));
    assert_eq!(
        render_with(&c, "[[Strona]]"),
        link("page:Strona", "L", "Strona &lt;główna&gt;")
    );
    assert_eq!(
        render_with(&c, "[[Strona#Plan]]"),
        link("page:Strona#Plan", "L", "Strona &lt;główna&gt; › Plan")
    );
    // an alias wins
    assert_eq!(
        render_with(&c, "[[Strona|moja]]"),
        link("page:Strona", "L", "moja")
    );
    assert_eq!(render_with(&c, "[[Inna]]"), link("page:Inna", "L", "Inna"));
    assert_eq!(
        render_with(&c, "![[Strona]]"),
        link("page:Strona", "L", "⧉ Strona &lt;główna&gt;")
    );

    // Daily notes by their date, in the UI language; the year when it is not this year's.
    let nb = "\u{a0}";
    c.link_title = Some(journal_link_title(
        &VaultConfig::default(),
        UiLocale::Polish,
        Some(date(2026, 10, 14)),
    ));
    assert_eq!(
        render_with(&c, "[[2026-10-13]]"),
        link("page:2026-10-13", "L", &format!("wt{nb}13{nb}paź"))
    );
    assert_eq!(
        render_with(&c, "[[2025-12-31]]"),
        link("page:2025-12-31", "L", &format!("31{nb}gru{nb}2025"))
    );
    assert_eq!(
        render_with(&c, "[[2026-10-13|wtorek]]"),
        link("page:2026-10-13", "L", "wtorek")
    );
    assert_eq!(
        render_with(&c, "[[Żółw]]"),
        link("page:%C5%BB%C3%B3%C5%82w", "L", "Żółw")
    );
    c.link_title = Some(journal_link_title(
        &VaultConfig::default(),
        UiLocale::English,
        Some(date(2026, 10, 14)),
    ));
    assert_eq!(
        render_with(&c, "[[2026-10-13]]"),
        link("page:2026-10-13", "L", &format!("Tue,{nb}Oct{nb}13"))
    );
    // No "today": always with the year.
    c.link_title = Some(journal_link_title(
        &VaultConfig::default(),
        UiLocale::Polish,
        None,
    ));
    assert_eq!(
        render_with(&c, "[[2026-10-13]]"),
        link("page:2026-10-13", "L", &format!("13{nb}paź{nb}2026"))
    );
}

// Inline expressions: the calculator first, then an inline Dataview query (docs/SYNTAX.md §9
// "Inline calculations", §10 "Inline queries").
#[test]
fn inline_queries() {
    let rows = [
        row(
            "the calculator's value wins",
            "`= 2 + 2`",
            chip("NF", "NB", "4"),
        ),
        row(
            "a value as a chip",
            "Nazwa: `= this.file.name`",
            format!("Nazwa: {}", chip("NF", "NB", "Łąka zielona")),
        ),
        row(
            "a link rendered",
            "`= this.właściciel`",
            link("page:%C5%BBaneta%20Kowalska", "L", "Żaneta Kowalska"),
        ),
        row(
            "markup is escaped",
            "`= this.html`",
            chip("NF", "NB", "&lt;b&gt;gruby&lt;/b&gt;"),
        ),
        row(
            "an error chip",
            "`= żółw.x`",
            chip("OF", "NB", "⚠ Nie można"),
        ),
        row(
            "no Dataview value: the calculator's error",
            "`= brak * 2`",
            chip("NF", "NB", "#ERR"),
        ),
        row("no expression: code", "`=`", format!("{CODE}=</code>")),
        row(
            "no = : code",
            "`this.file.name`",
            format!("{CODE}this.file.name</code>"),
        ),
    ];
    let mut c = context();
    c.inline_calc = Some(Rc::new(|expr: &str| {
        if expr == "2 + 2" {
            "4".into()
        } else {
            INLINE_CALC_ERROR.into()
        }
    }));
    let view = |markdown: &str, text: &str, error: &str| InlineQueryView {
        markdown: markdown.into(),
        text: text.into(),
        error: error.into(),
    };
    c.inline_query = Some(Rc::new(move |expr: &str| match expr {
        // never asked: the calculator has it
        "2 + 2" => Some(view("nie to", "nie to", "")),
        "this.file.name" => Some(view("Łąka zielona", "Łąka zielona", "")),
        "this.właściciel" => Some(view("[[Żaneta Kowalska]]", "Żaneta Kowalska", "")),
        "this.html" => Some(view("<b>gruby</b>", "<b>gruby</b>", "")),
        "żółw.x" => Some(view("", "", "Nie można")),
        _ => None,
    }));
    check(&rows, |input| render_with(&c, input));
}

#[test]
fn inline_query_without_the_calculator() {
    let mut c = context();
    c.inline_calc = None;
    c.inline_query = Some(Rc::new(|_: &str| {
        Some(InlineQueryView {
            markdown: "2026-10-21".into(),
            text: "2026-10-21".into(),
            error: String::new(),
        })
    }));
    assert_eq!(
        render_with(&c, "`= date(today) + dur(1 week)`"),
        chip("NF", "NB", "2026-10-21")
    );
    // The value's own code spans stay code: no query inside a query.
    let nested = Rc::new(Cell::new(0));
    let counter = Rc::clone(&nested);
    c.inline_query = Some(Rc::new(move |expr: &str| {
        if expr == "x" {
            counter.set(counter.get() + 1);
        }
        Some(InlineQueryView {
            markdown: "a `= x` b".into(),
            text: "a `= x` b".into(),
            error: String::new(),
        })
    }));
    let html = render_with(&c, "`= this.kod`");
    assert_eq!(nested.get(), 0);
    assert!(html.contains("<code"), "{html}");
    // A reminder in a value is a chip, never a link naming a range of the block's text.
    c.inline_query = Some(Rc::new(|_: &str| {
        Some(InlineQueryView {
            markdown: "Spotkanie ⏰ 2026-10-15 09:00 i [[Dom]]".into(),
            text: "Spotkanie".into(),
            error: String::new(),
        })
    }));
    let reminder = render_with(&c, "Zobacz `= this.plan`");
    assert!(!reminder.contains("reminder:"), "{reminder}");
    assert!(reminder.contains("href=\"page:Dom\""), "{reminder}");
    assert!(reminder.contains("RB"), "{reminder}"); // the reminder's chip
}

// `⛔ a,b` with RenderContext::task_dependency: one taskdep: link chip per id, the text of the task
// it waits for (open: overdue colours), "⛔ id?" for a missing id; unset: muted text.
#[test]
fn task_dependencies() {
    let mut c = context();
    assert!(!render_with(&c, "a ⛔ x1").contains("taskdep:"));
    c.task_dependency = Some(Rc::new(|id: &str| match id {
        "x1" => Some(TaskDependencyView {
            text: "Wylać <fundament> żółty".into(),
            open: true,
        }),
        "x2" => Some(TaskDependencyView {
            text: "ż".repeat(60),
            open: false,
        }),
        _ => None,
    }));
    let html = render_with(&c, "Ściany ⛔ x1,x2, brak").replace("&nbsp;", " ");
    assert!(html.contains("href=\"taskdep:x1\""), "{html}");
    assert!(html.contains("⛔ Wylać &lt;fundament&gt; żółty"), "{html}"); // escaped
    assert!(html.contains("href=\"taskdep:x2\""), "{html}");
    assert!(html.contains(&("ż".repeat(39) + "…")), "{html}"); // 40 characters at most
    assert!(
        html.contains("href=\"taskdep:brak\"") && html.contains("⛔ brak?"),
        "{html}"
    );
    assert!(html.contains(&c.palette.overdue.foreground));
    assert!(!html.contains("x1,x2")); // the token itself is not shown
    // 🆔 stays muted text.
    assert!(render_with(&c, "a 🆔 abc").contains("🆔 abc"));
}

#[test]
fn task_chips() {
    let p = Palette::default();
    assert_eq!(task_chips_html(0, 0, 0, None, &p, UiLocale::Polish), "");
    let chips = |done, total, seconds, start, l| {
        task_chips_html(done, total, seconds, start, &Palette::default(), l).replace("&nbsp;", " ")
    };
    let progress = chips(3, 5, 0, None, UiLocale::Polish);
    assert!(
        progress.contains("3/5") && !progress.contains("⏱"),
        "{progress}"
    );
    assert!(task_chips_html(5, 5, 0, None, &p, UiLocale::Polish).contains(&p.done.background));
    assert!(task_chips_html(3, 5, 0, None, &p, UiLocale::Polish).contains(&p.neutral.background));
    let time = chips(0, 0, 3900, None, UiLocale::Polish);
    assert!(time.contains("⏱ 1 h 05 min"), "{time}");
    let start = Some(date(2026, 11, 3).at(10, 0, 0, 0));
    assert!(chips(0, 0, 0, start, UiLocale::Polish).contains("⏱ od 10:00"));
    assert!(chips(0, 0, 25 * 60, start, UiLocale::English).contains("⏱ 25 min + since 10:00"));
    assert_eq!(
        task_time_label(25 * 60, start, UiLocale::Polish),
        "25 min + od 10:00"
    );
    assert_eq!(task_time_label(0, None, UiLocale::Polish), "");
}

#[test]
fn link_parts() {
    let adam = "Firma%2FAdam%20co%C5%9Btam";
    let firma_adam =
        part(1, "Firma%2FAdam", "L", "Firma") + &sep() + &link("page:Firma%2FAdam", "L", "Adam");
    let hostile = "%3Cb%3E%2Fx%22%26%3C%2Fb%3E";
    // A long path (within a wiki link's 1000 characters): one link (render cost bounded).
    let many = "a/".repeat(399) + "a";
    let polish = "Za%C5%BC%C3%B3%C5%82%C4%87%2Fg%C4%99%C5%9Bl%C4%85%20ja%C5%BA%C5%84";
    let rows = [
        row(
            "a page in a folder",
            "[[Firma/Adam cośtam]]",
            part(1, adam, "L", "Firma")
                + &sep()
                + &link(&format!("page:{adam}"), "L", "Adam cośtam"),
        ),
        row(
            "a folder part, a missing page",
            "[[Projekty/Brak]]",
            part(1, "Projekty%2FBrak", "L", "Projekty")
                + &sep()
                + &link("page:Projekty%2FBrak", "U", "Brak"),
        ),
        row(
            "a new part",
            "[[Nowa/Strona]]",
            part(1, "Nowa%2FStrona", "U", "Nowa")
                + &sep()
                + &link("page:Nowa%2FStrona", "L", "Strona"),
        ),
        row(
            "three parts",
            "[[A/B/C]]",
            part(1, "A%2FB%2FC", "L", "A")
                + &sep()
                + &part(2, "A%2FB%2FC", "L", "B")
                + &sep()
                + &link("page:A%2FB%2FC", "L", "C"),
        ),
        row(
            "Polish",
            "[[Zażółć/gęślą jaźń]]",
            part(1, polish, "L", "Zażółć")
                + &sep()
                + &link(&format!("page:{polish}"), "L", "gęślą jaźń"),
        ),
        row(
            "a display text: one link",
            "[[Firma/Adam|Adam]]",
            link("page:Firma%2FAdam", "L", "Adam"),
        ),
        row(
            "a heading",
            "[[Firma/Adam#Plan]]",
            part(1, "Firma%2FAdam", "L", "Firma")
                + &sep()
                + &link("page:Firma%2FAdam#Plan", "L", "Adam › Plan"),
        ),
        row(
            "a block",
            "[[Firma/Adam#^abc]]",
            part(1, "Firma%2FAdam", "L", "Firma")
                + &sep()
                + &link(
                    "page:Firma%2FAdam#^abc",
                    "L",
                    "Adam › Treść &lt;b&gt;bloku&lt;/b&gt;",
                ),
        ),
        row(
            "spaces as written",
            "[[ Firma / Adam ]]",
            part(1, "Firma%20%2F%20Adam", "L", "Firma")
                + &sep_text(" / ")
                + &link("page:Firma%20%2F%20Adam", "L", "Adam"),
        ),
        row(
            "in bold",
            "**[[Firma/Adam]]**",
            format!("<b>{firma_adam}</b>"),
        ),
        row(
            "two links",
            "[[Firma/Adam]] i [[Firma/Adam]]",
            format!("{firma_adam} i\u{a0}{firma_adam}"),
        ),
        row(
            "an embed stays one",
            "![[Firma/Adam]]",
            link("page:Firma%2FAdam", "L", "⧉ Firma/Adam"),
        ),
        row(
            "a Markdown link stays one",
            "[x](Firma/Adam.md)",
            link("page:Firma%2FAdam.md", "L", "x"),
        ),
        row("a tag", "#Firma", tag("Firma", "Firma")),
        row(
            "an attachment",
            "[[assets/plan.png]]",
            link("page:assets%2Fplan.png", "L", "assets/plan.png"),
        ),
        row(
            "a trailing slash",
            "[[Firma/]]",
            link("page:Firma%2F", "L", "Firma/"),
        ),
        row(
            "an empty part",
            "[[A//B]]",
            link("page:A%2F%2FB", "L", "A//B"),
        ),
        row(
            "relative",
            "[[../A/B]]",
            link("page:..%2FA%2FB", "L", "../A/B"),
        ),
        // Escaped part by part, the whole target percent-encoded in each URL.
        row(
            "hostile",
            "[[<b>/x\"&</b>]]",
            part(1, hostile, "U", "&lt;b&gt;")
                + &sep()
                + &part(2, hostile, "U", "x&quot;&amp;&lt;")
                + &sep()
                + &link(&format!("page:{hostile}"), "L", "b&gt;"),
        ),
        row(
            "code",
            "`[[Firma/Adam]]`",
            format!("{CODE}[[Firma/Adam]]</code>"),
        ),
        row(
            "400 parts",
            format!("[[{many}]]"),
            link(&format!("page:{}", many.replace('/', "%2F")), "L", &many),
        ),
    ];
    let c = parts_context();
    for (name, input, expected) in &rows {
        let t = Instant::now();
        assert_eq!(
            &render_with(&c, input),
            expected,
            "row {name:?}: input {input:?}"
        );
        // (The C++'s limit is 500 ms; debug builds and the parity check take longer.)
        assert!(
            t.elapsed().as_millis() < 5000,
            "row {name:?}: {:?}",
            t.elapsed()
        );
        // Without the callback (exports, the clipboard): one link as before.
        let single = render(input);
        assert!(!single.contains("part:"), "row {name:?}: {single}");
    }
}

#[test]
fn link_parts_need_the_callback() {
    assert_eq!(
        render("[[Firma/Adam cośtam]]"),
        link("page:Firma%2FAdam%20co%C5%9Btam", "L", "Firma/Adam cośtam")
    );
    assert_eq!(
        render("[[Projekty/Dom#Plan|dom]]"),
        link("page:Projekty%2FDom#Plan", "L", "dom")
    );
}

#[test]
fn link_parts_not_for_other_titles() {
    // A link shown by another name (a day by its date) stays one link.
    let mut c = parts_context();
    c.link_title = Some(Rc::new(|target: &str| {
        (target == "Firma/Adam").then(|| "Adam N.".to_string())
    }));
    assert_eq!(
        render_with(&c, "[[Firma/Adam]]"),
        link("page:Firma%2FAdam", "L", "Adam N.")
    );
    assert_eq!(
        render_with(&c, "[[Firma/Ewa]]"),
        part(1, "Firma%2FEwa", "L", "Firma") + &sep() + &link("page:Firma%2FEwa", "L", "Ewa")
    );
    let mut c = parts_context();
    c.day_links = true;
    assert_eq!(
        render_with(&c, "[[2026-10-13]]"),
        link("day:0-14", "L", "2026-10-13")
    );
}

#[test]
fn link_part_urls() {
    let rows = [
        (
            "Polish",
            "Firma/Adam cośtam",
            1,
            "part:1:Firma%2FAdam%20co%C5%9Btam",
            "Firma",
        ),
        ("second of three", "A/B/C", 2, "part:2:A%2FB%2FC", "A/B"),
        (
            "spaces",
            "Firma / Adam",
            1,
            "part:1:Firma%20%2F%20Adam",
            "Firma",
        ),
        (
            "deep Polish",
            "Projekty/Zażółć gęślą/Notatki",
            2,
            "part:2:Projekty%2FZa%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85%2FNotatki",
            "Projekty/Zażółć gęślą",
        ),
    ];
    for (name, target, k, url, prefix) in rows {
        assert_eq!(link_part_url(target, k), url, "row {name:?}");
        let parsed = parse_link_part_url(url).unwrap_or_else(|| panic!("row {name:?}"));
        assert_eq!(parsed.target, target, "row {name:?}");
        assert_eq!(parsed.part, k, "row {name:?}");
        assert_eq!(parsed.prefix, prefix, "row {name:?}");
    }
}

#[test]
fn malformed_link_part_urls() {
    let rows = [
        ("nothing", "part:"),
        ("no target", "part:1"),
        ("empty target", "part:1:"),
        ("part 0", "part:0:A%2FB"),
        ("the last part", "part:2:A%2FB"),
        ("negative", "part:-1:A%2FB"),
        ("leading zero", "part:01:A%2FB"),
        ("not a number", "part:x:A%2FB"),
        ("a plus sign", "part:+1:A%2FB"),
        ("no path", "part:1:Firma"),
        ("overflow", "part:99999999999:A%2FB"),
        ("five digits", "part:10000:A%2FB"),
        ("broken encoding", "part:1:%ZZ"),
        ("a page link", "page:A%2FB"),
        ("upper case", "PART:1:A%2FB"),
        ("an attachment", "part:1:assets%2Fa.png"),
        ("a trailing slash", "part:1:A%2FB%2F"),
        ("empty", ""),
    ];
    for (name, url) in rows {
        assert!(parse_link_part_url(url).is_none(), "row {name:?}");
    }
}

#[test]
fn nested_tags() {
    let nb = "\u{a0}";
    let rows: [(&str, &str, &[&str], String); 7] = [
        (
            "a plain tag",
            "#praca",
            &["tag:praca"],
            format!("{nb}#praca{nb}"),
        ),
        (
            "two parts",
            "#praca/raporty",
            &["tag:praca", "tag:praca%2Fraporty"],
            format!("{nb}#praca/raporty{nb}"),
        ),
        (
            "three parts, Polish",
            "#żółw/gęś/jaźń",
            &[
                "tag:%C5%BC%C3%B3%C5%82w",
                "tag:%C5%BC%C3%B3%C5%82w%2Fg%C4%99%C5%9B",
                "tag:%C5%BC%C3%B3%C5%82w%2Fg%C4%99%C5%9B%2Fja%C5%BA%C5%84",
            ],
            format!("{nb}#żółw/gęś/jaźń{nb}"),
        ),
        (
            "brackets with spaces",
            "#[[Dom i ogród/Kuchnia]]",
            &[
                "tag:Dom%20i%20ogr%C3%B3d",
                "tag:Dom%20i%20ogr%C3%B3d%2FKuchnia",
            ],
            format!("{nb}#Dom i ogród/Kuchnia{nb}"),
        ),
        (
            "markup is escaped",
            "#[[<b>/x]]",
            &["tag:%3Cb%3E", "tag:%3Cb%3E%2Fx"],
            format!("{nb}#<b>/x{nb}"),
        ),
        // By the rules of a link's path parts: one link.
        (
            "an attachment's name",
            "#[[assets/plan.png]]",
            &["tag:assets%2Fplan.png"],
            format!("{nb}#assets/plan.png{nb}"),
        ),
        (
            "a blank part",
            "#[[a//b]]",
            &["tag:a%2F%2Fb"],
            format!("{nb}#a//b{nb}"),
        ),
    ];
    for (name, markdown, expected_hrefs, shown) in rows {
        let html = render(markdown);
        assert_eq!(hrefs(&html), expected_hrefs, "row {name:?}");
        assert_eq!(
            without_tags(&html)
                .replace("&nbsp;", nb)
                .replace("&lt;", "<")
                .replace("&gt;", ">"),
            shown,
            "row {name:?}"
        );
        // Every piece has the tag's tint, so the pieces read as one chip.
        assert_eq!(
            html.matches("background-color:").count(),
            expected_hrefs.len() * 2 - 1,
            "row {name:?}"
        );
    }
}

#[test]
fn hovered_link() {
    let under = |href: &str, color: &str, label: &str| {
        format!("<a href=\"{href}\" style=\"color:{color};text-decoration:underline\">{label}</a>")
    };
    let parts = |text: &str| render_with(&parts_context(), text);
    let nested = render("#praca/raporty");
    // Only the part under the pointer: the first decoration is the parent's.
    let first = nested.find(";text-decoration:none").unwrap();
    let mut under_parent = nested.clone();
    under_parent.replace_range(first..first + 21, ";text-decoration:underline");
    let reminder = render("Zadzwonić ⏰ 2026-10-15 09:00");
    let hostile = "<a href=\"page:x\" style=\"color:L\" onclick=\";text-decoration:none\">";
    let rows: Vec<(&str, String, &str, String)> = vec![
        (
            "a link",
            render("[[Strona]]"),
            "page:Strona",
            under("page:Strona", "L", "Strona"),
        ),
        (
            "the second of two",
            render("[[Strona]] i [[Brak]]"),
            "page:Brak",
            link("page:Strona", "L", "Strona") + " i\u{a0}" + &under("page:Brak", "U", "Brak"),
        ),
        (
            "a path part",
            parts("[[Firma/Adam]]"),
            "part:1:Firma%2FAdam",
            under("part:1:Firma%2FAdam", "L", "Firma")
                + &sep()
                + &link("page:Firma%2FAdam", "L", "Adam"),
        ),
        (
            "the last part",
            parts("[[Firma/Adam]]"),
            "page:Firma%2FAdam",
            part(1, "Firma%2FAdam", "L", "Firma")
                + &sep()
                + &under("page:Firma%2FAdam", "L", "Adam"),
        ),
        (
            "a tag stays",
            render("#zakupy"),
            "tag:zakupy",
            tag("zakupy", "zakupy"),
        ),
        ("a nested tag's parent", nested, "tag:praca", under_parent),
        (
            "a reminder chip stays",
            reminder.clone(),
            "reminder:10-28",
            reminder,
        ),
        (
            "nothing hovered",
            render("[[Strona]]"),
            "",
            render("[[Strona]]"),
        ),
        (
            "an unknown href",
            render("[[Strona]]"),
            "page:Inna",
            render("[[Strona]]"),
        ),
        (
            "a prefix of the href",
            render("[[Strona]]"),
            "page:Str",
            render("[[Strona]]"),
        ),
        (
            "an escaped address",
            render("[strona](https://a.pl/?b=c&d=e)"),
            "ext:https://a.pl/?b=c&d=e",
            under("ext:https://a.pl/?b=c&amp;d=e", "L", "strona"),
        ),
        (
            "a quote in the href",
            render("[[a\"b]]"),
            "page:a%22b",
            under("page:a%22b", "L", "a&quot;b"),
        ),
        (
            "the same link twice",
            render("[[Strona]] [[Strona]]"),
            "page:Strona",
            under("page:Strona", "L", "Strona") + " " + &under("page:Strona", "L", "Strona"),
        ),
        (
            "hostile text is not html",
            hostile.to_string(),
            "page:x",
            hostile.to_string(),
        ),
    ];
    for (name, html, href, expected) in rows {
        let hovered = InlineRenderer::with_hovered_link(&html, href);
        assert_eq!(hovered, expected, "row {name:?}");
        // idempotent
        assert_eq!(
            InlineRenderer::with_hovered_link(&hovered, href),
            hovered,
            "row {name:?}"
        );
    }
}

#[test]
fn find_highlight() {
    let on = "<span style=\"background-color:#ff0\">";
    let off = "</span>";
    let rows: Vec<(&str, &str, &str, String)> = vec![
        ("plain", "a żółw b", "zolw", format!("a {on}żółw{off} b")),
        ("no match", "a <b>b</b>", "z", "a <b>b</b>".into()),
        ("empty query", "a", "", "a".into()),
        (
            "tag names and attributes are not text",
            "<a href=\"page:kot\" style=\"color:#000\">pies</a>",
            "kot",
            "<a href=\"page:kot\" style=\"color:#000\">pies</a>".into(),
        ),
        (
            "a quote with > in an attribute",
            "<a title=\"x>kot\">kot</a>",
            "kot",
            format!("<a title=\"x>kot\">{on}kot{off}</a>"),
        ),
        (
            "inside a tag's text",
            "<b>kot</b>",
            "kot",
            format!("<b>{on}kot{off}</b>"),
        ),
        (
            "across tags",
            "<b>ko</b>t",
            "kot",
            format!("<b>{on}ko{off}</b>{on}t{off}"),
        ),
        (
            "entity whole",
            "a &amp; b",
            "&",
            format!("a {on}&amp;{off} b"),
        ),
        ("entity's name is not text", "&amp;", "amp", "&amp;".into()),
        (
            "query with a less-than",
            "x &lt; y",
            "x < y",
            format!("{on}x &lt; y{off}"),
        ),
        (
            "no-break space",
            "w&nbsp;domu",
            "w domu",
            format!("{on}w&nbsp;domu{off}"),
        ),
        (
            "numeric entity",
            "&#39;a&#x27;",
            "'a'",
            format!("{on}&#39;a&#x27;{off}"),
        ),
        (
            "line break stops a match",
            "a<br/>b",
            "a b",
            "a<br/>b".into(),
        ),
        (
            "two",
            "kot kot",
            "kot",
            format!("{on}kot{off} {on}kot{off}"),
        ),
        (
            "emoji stays whole",
            "😀kot😀",
            "kot",
            format!("😀{on}kot{off}😀"),
        ),
        ("a bare ampersand", "a & b", "&", format!("a {on}&{off} b")),
    ];
    for (name, html, query, result) in rows {
        assert_eq!(
            InlineRenderer::with_find_highlight(html, query, false, false, false, "#ff0", ""),
            result,
            "row {name:?}"
        );
    }
}

#[test]
fn find_highlight_color_is_safe() {
    let out = InlineRenderer::with_find_highlight(
        "kot",
        "kot",
        false,
        false,
        false,
        "#ff0\"><img src=x>",
        "",
    );
    assert!(!out.contains("<img"));
}

#[test]
fn find_highlight_text_color() {
    // A search result's found words: their own ink on the tint (round 5: muted ink, 3.8:1).
    assert_eq!(
        InlineRenderer::with_find_highlight(
            "Zażółć gęślą",
            "gęślą",
            false,
            false,
            false,
            "#5a4723",
            "#ececf1"
        ),
        "Zażółć <span style=\"background-color:#5a4723;color:#ececf1\">gęślą</span>"
    );
    let out = InlineRenderer::with_find_highlight(
        "kot",
        "kot",
        false,
        false,
        false,
        "#ff0",
        "red\"><img src=x>",
    );
    assert!(!out.contains("<img"));
    // No text colour: the background alone, as before.
    assert_eq!(
        InlineRenderer::with_find_highlight("kot", "kot", false, false, false, "#ff0", ""),
        "<span style=\"background-color:#ff0\">kot</span>"
    );
}

#[test]
fn link_url_at() {
    let text = "Zapytać się [[Firma/Adam cośtam]] o to";
    let page = "page:Firma%2FAdam%20co%C5%9Btam";
    let part1 = "part:1:Firma%2FAdam%20co%C5%9Btam";
    let len = utf16_len(text) as i64;
    // (text, UTF-16 position as the C++ writes it, url)
    let rows: Vec<(&str, &str, i64, &str)> = vec![
        ("before the link", text, 5, ""),
        ("on the brackets", text, 12, page),
        ("at the part's start", text, 14, part1),
        ("inside the part", text, 16, part1),
        ("right after the part", text, 19, part1),
        ("after the slash", text, 20, page),
        ("inside the last part", text, 25, page),
        ("at the link's end", text, 33, page),
        ("after the link", text, 34, ""),
        ("past the end", text, len + 1, ""),
        ("negative", text, -1, ""),
        ("far past the end", text, len + 5, ""),
        (
            "a display text",
            "[[Firma/Adam|tekst]]",
            2,
            "page:Firma%2FAdam",
        ),
        ("an embed", "![[Firma/Adam]]", 4, "page:Firma%2FAdam"),
        (
            "a heading fragment",
            "[[Firma/Adam#Plan]]",
            15,
            "page:Firma%2FAdam#Plan",
        ),
        (
            "spaces as written",
            "[[ Firma / Adam ]]",
            3,
            "part:1:Firma%20%2F%20Adam",
        ),
        ("a tag", "#zakupy", 3, "tag:zakupy"),
        ("a nested tag's #", "#zakupy/spożywcze", 0, "tag:zakupy"),
        (
            "a nested tag's parent",
            "#zakupy/spożywcze",
            3,
            "tag:zakupy",
        ),
        (
            "right after the parent",
            "#zakupy/spożywcze",
            7,
            "tag:zakupy",
        ),
        (
            "a nested tag's last part",
            "#zakupy/spożywcze",
            8,
            "tag:zakupy%2Fspo%C5%BCywcze",
        ),
        (
            "a nested tag's end",
            "#zakupy/spożywcze",
            17,
            "tag:zakupy%2Fspo%C5%BCywcze",
        ),
        ("the middle of three", "#a/b/c", 4, "tag:a%2Fb"),
        (
            "brackets, the parent",
            "#[[ Dom i ogród/Kuchnia ]]",
            6,
            "tag:Dom%20i%20ogr%C3%B3d",
        ),
        (
            "brackets, the last part",
            "#[[ Dom i ogród/Kuchnia ]]",
            20,
            "tag:Dom%20i%20ogr%C3%B3d%2FKuchnia",
        ),
        ("a block reference", "((abc))", 3, "block:abc"),
        (
            "a bare URL",
            "https://example.com/x",
            5,
            "ext:https://example.com/x",
        ),
        (
            "a Markdown link to a note",
            "[x](Firma/Adam.md)",
            1,
            "page:Firma%2FAdam.md",
        ),
        ("a script link", "[x](javascript:alert(1))", 1, ""),
        ("inline code", "`[[A/B]]`", 3, ""),
        ("a formula", "$[[A/B]]$", 3, ""),
        ("a day", "[[2026-10-13]]", 4, "page:2026-10-13"),
        (
            "the second of three parts",
            "[[A/B/C]]",
            4,
            "part:2:A%2FB%2FC",
        ),
        (
            "before the second slash",
            "[[A/B/C]]",
            5,
            "part:2:A%2FB%2FC",
        ),
        ("the last of three parts", "[[A/B/C]]", 6, "page:A%2FB%2FC"),
        ("the next link wins", "[[A/B]][[C]]", 7, "page:C"),
        ("plain text", "Zażółć gęślą jaźń", 3, ""),
        ("empty", "", 0, ""),
    ];
    let mut c = parts_context();
    c.day_links = true;
    let parts = InlineRenderer::new(c);
    let plain = InlineRenderer::new(context());
    for (name, text, position, url) in rows {
        let position = at16(text, position);
        assert_eq!(parts.link_url_at(text, position), url, "row {name:?}");
        // Without resolve_link_part a part is the page link.
        if url.starts_with("part:") {
            let page = plain.link_url_at(text, position);
            assert!(page.starts_with("page:"), "row {name:?}: {page}");
        }
    }
}

#[test]
fn one_letter_words_keep_the_next_word() {
    // Polish typography: "w", "z", "i", "a", "o", "u" never end a line — a no-break space
    // (U+00A0, written "~" here) joins them to the next word. Display only.
    let rows = [
        row(
            "words",
            "Spotkanie w domu i z Łucją",
            "Spotkanie w~domu i~z~Łucją",
        ),
        row("start", "W piątek o 9", "W~piątek o~9"),
        row(
            "all letters",
            "a b, i c, o d, u e, w f, z g",
            "a~b, i~c, o~d, u~e, w~f, z~g",
        ),
        row("capitals", "A potem U nas", "A~potem U~nas"),
        row(
            "brackets and quotes",
            "(w domu) „z ogrodem”",
            "(w~domu) „z~ogrodem”",
        ),
        row("not inside words", "aw b, ż c, ów d", "aw b, ż c, ów d"),
        row(
            "before a link",
            "w [[Domu]]",
            format!("w~{}", link("page:Domu", "L", "Domu")),
        ),
        row("before emphasis", "i **dalej**", "i~<b>dalej</b>"),
        row("before a formula", "i $x$", "i~<i>x</i>"),
        row("line end", "jest w\ndomu", "jest w<br/>domu"),
        row("last word", "mam i", "mam i"),
        row("two spaces", "w  domu", "w  domu"),
        row(
            "code untouched",
            "`w domu` i",
            format!("{CODE}w domu</code> i"),
        ),
        row("after digits", "5 z 7", "5 z~7"),
    ];
    check(&rows, |input| render(input).replace('\u{a0}', "~"));
}

#[test]
fn formulas() {
    // Formulas in a block body (docs/SYNTAX.md §11): the LaTeX source becomes rich text, the
    // delimiters vanish; text that only looks like a formula stays as written.
    let rows = [
        row(
            "inline",
            "Pole koła: $\\pi r^2$.",
            "Pole koła: <i>π</i><i>r</i><sup>2</sup>.",
        ),
        row("display inline", "$$\\frac{1}{2}$$", "½"),
        row(
            "display keeps lines",
            "$$\na \\\\ b\n$$",
            "<i>a</i><br/><i>b</i>",
        ),
        row(
            "emphasis is math",
            "$a*b*c$",
            "<i>a</i> ∗ <i>b</i> ∗ <i>c</i>",
        ),
        row(
            "underscore is a subscript",
            "$x_1$ i $y$",
            "<i>x</i><sub>1</sub> i\u{a0}<i>y</i>",
        ),
        row(
            "two formulas",
            "$x$ oraz $y^2$",
            "<i>x</i> oraz <i>y</i><sup>2</sup>",
        ),
        row(
            "in a link label",
            "[$x^2$](https://e.pl)",
            link("ext:https://e.pl", "L", "<i>x</i><sup>2</sup>"),
        ),
        // Not formulas.
        row("prices", "kosztuje $5 i $10", "kosztuje $5 i\u{a0}$10"),
        row(
            "escaped dollar",
            "cena \\$100, a $x$ tyle",
            "cena $100, a\u{a0}<i>x</i> tyle",
        ),
        row(
            "prices after the number",
            "Netflix 15$, Spotify 10$",
            "Netflix 15$, Spotify 10$",
        ),
        row(
            "hourly rates around a link",
            "Stawka 10$/h — patrz [[Plan]] w weekend 15$/h.",
            format!(
                "Stawka 10$/h — patrz {} w\u{a0}weekend 15$/h.",
                link("page:Plan", "L", "Plan")
            ),
        ),
        row(
            "shell variables",
            "export PATH=$PATH:$HOME/bin",
            "export PATH=$PATH:$HOME/bin",
        ),
        row(
            "dollar after a space",
            "$5 a wzór $x$",
            "$5 a\u{a0}wzór <i>x</i>",
        ),
        row(
            "lone display",
            "Drogo $$ i wzór $x^2$",
            "Drogo $$ i\u{a0}wzór <i>x</i><sup>2</sup>",
        ),
        // `\(…\)` and `\[…\]` are escaped brackets (CommonMark), as the importers write them for
        // literal brackets: the brackets are shown, a later formula still renders.
        row("escaped parens", "\\(x \\le y\\)", "(x \\le y)"),
        row("escaped brackets", "\\[x = y\\]", "[x = y]"),
        row(
            "importer index",
            "Indeks\\[2\\] i H2O",
            "Indeks[2] i\u{a0}H2O",
        ),
        row(
            "importer double brackets",
            "\\[\\[Nie link\\]\\]",
            "[[Nie link]]",
        ),
        row(
            "importer link label",
            "Zob. [\\[1\\]](https://example.org)",
            format!("Zob. {}", link("ext:https://example.org", "L", "[1]")),
        ),
        row("importer parens", "\\((x)) i $x$", "((x)) i\u{a0}<i>x</i>"),
        row(
            "importer footnote",
            "Zobacz \\[^1\\] i $x$ potem",
            "Zobacz [^1] i\u{a0}<i>x</i> potem",
        ),
        row("code span", "`$x$`", format!("{CODE}$x$</code>")),
        row("comment", "a %%$x$%% b", "a  b"),
        row(
            "property line",
            "autor:: $x$",
            "<span style=\"color:M\">autor:</span> <i>x</i>",
        ),
    ];
    check(&rows, render);
}

// The index (extract_inline) counts exactly the tags and links the editor shows next to a
// formula: what starts inside one is part of it (SYNTAX §11).
#[test]
fn index_agrees_about_formulas() {
    let rows = [
        (
            "tag and link in formulas",
            "$x \\in A #B$ oraz $[[Strona]]$ i #poza [[Łąka]]",
        ),
        ("link starts before the formula", "[[a $b]] c$ #d"),
        (
            "formula in a link label",
            "[$\\alpha$ i #tag](Wzory.md) #źródło",
        ),
        (
            "url in a formula",
            "$f(https://example.org)$ i https://brulion.pl",
        ),
        ("not over a blank line", "$a\n\n#b$"),
        ("display", "$$\n#b [[S]]\n$$ #d ((abc))"),
    ];
    for (name, input) in rows {
        let html = render(input);
        let scan = extract_inline(input, 0, 0);
        let tags = html.matches("<a href=\"tag:").count();
        assert_eq!(tags, scan.tags.len(), "row {name:?}: {html}");
        assert_eq!(
            html.matches("<a href=\"").count() - tags,
            scan.links.len(),
            "row {name:?}: {html}"
        );
    }
}

// A quote shows "- x" lines as bullets, but not inside a display formula between `$$` lines
// (SYNTAX §11): there "- b" is part of the formula.
#[test]
fn quoted_display_formula_keeps_its_lines() {
    let c = context();
    let html = render_block_with(&c, "> $$\n> a\n> - b\n> $$\n> - punkt", BlockKind::Quote);
    assert!(html.contains(&render_math("\na\n- b\n", true)), "{html}");
    assert_eq!(html.matches('•').count(), 1);
    assert!(html.contains("• punkt"));
    // Without a closing `$$` line the lines are bullets as before.
    assert_eq!(
        render_block_with(&c, "> $$\n> - b", BlockKind::Quote)
            .matches('•')
            .count(),
        1
    );
}

#[test]
fn hostile_input() {
    let rows = [
        row(
            "javascript link",
            "[x](javascript:alert(1))",
            "[x](javascript:alert(1))",
        ),
        row(
            "javascript upper",
            "[x](JaVaScRiPt:alert(1))",
            "[x](JaVaScRiPt:alert(1))",
        ),
        row(
            "data link",
            "[x](data:text/html;base64,PHNjcmlwdD4=)",
            "[x](data:text/html;base64,PHNjcmlwdD4=)",
        ),
        row(
            "file link",
            "[x](file:///etc/passwd)",
            "[x](file:///etc/passwd)",
        ),
        row(
            "javascript autolink",
            "<javascript:alert(1)>",
            "&lt;javascript:alert(1)&gt;",
        ),
        row(
            "entity trick",
            "[x](jav&#x09;ascript:alert(1))",
            link("page:jav%26#x09%3Bascript%3Aalert%281%29", "L", "x"),
        ),
        row(
            "alias html",
            "[[Strona|<img src=x onerror=alert(1)>]]",
            link("page:Strona", "L", "&lt;img src=x onerror=alert(1)&gt;"),
        ),
        row(
            "quote in target",
            "[[a\"b]]",
            link("page:a%22b", "L", "a&quot;b"),
        ),
        row(
            "html in label",
            "[<b>x</b>](https://e.pl)",
            link("ext:https://e.pl", "L", "&lt;b&gt;x&lt;/b&gt;"),
        ),
        row(
            "quote in url",
            "[x](https://e.pl/\"onmouseover=\"alert(1))",
            link(
                "ext:https://e.pl/&quot;onmouseover=&quot;alert(1)",
                "L",
                "x",
            ),
        ),
        row(
            "img tag",
            "<img src=\"https://tracker.example/p.gif\">",
            format!(
                "&lt;img src=&quot;{}&quot;&gt;",
                link(
                    "ext:https://tracker.example/p.gif",
                    "L",
                    "https://tracker.example/p.gif"
                )
            ),
        ),
        row(
            "style tag",
            "<style>*{display:none}</style>",
            "&lt;style&gt;*{display:none}&lt;/style&gt;",
        ),
    ];
    check(&rows, render);
}

#[test]
fn tasks_and_chips() {
    let todo = link("task:toggle", "L", "☐") + "&nbsp;";
    let rows = [
        row(
            "overdue",
            "[ ] Zadanie 📅 2026-10-13",
            format!("{todo}Zadanie {}", chip("OF", "OB", "📅 wczoraj")),
        ),
        row(
            "due tomorrow",
            "[/] Zadanie 📅 2026-10-15 10:00",
            format!(
                "{}&nbsp;Zadanie {}",
                link("task:toggle", "L", "◐"),
                chip("DF", "DB", "📅 jutro 10:00")
            ),
        ),
        row(
            "done not overdue",
            "[x] Zrobione 📅 2026-10-13 ✅ 2026-10-14",
            format!(
                "{}&nbsp;Zrobione {} {}",
                link("task:toggle", "XF", "☑"),
                chip("DF", "DB", "📅 wczoraj"),
                chip("XF", "XB", "✅ dziś")
            ),
        ),
        row(
            "cancelled",
            "[-] Odwołane ❌ 2026-10-14",
            format!(
                "{}&nbsp;Odwołane {}",
                link("task:toggle", "XF", "☒"),
                chip("XF", "XB", "❌ dziś")
            ),
        ),
        // A code span right after the checkbox is shown, not taken with the marker's whitespace.
        row(
            "code span first",
            "[ ] `npm i` w katalogu",
            format!("{todo}{CODE}npm i</code> w\u{a0}katalogu"),
        ),
        row(
            "no task",
            "Zwykły blok 📅 2026-10-13",
            format!("Zwykły blok {}", chip("DF", "DB", "📅 wczoraj")),
        ),
        row(
            "reminder",
            "Spotkanie ⏰ 2026-10-14 09:00",
            format!(
                "Spotkanie {}",
                reminder_chip(10, 28, "RF", "RB", "⏰ dziś 09:00")
            ),
        ),
        row(
            "alarm",
            "Pobudka ⏰! 2026-10-15 06:30",
            format!(
                "Pobudka {}",
                reminder_chip(8, 27, "AF", "AB", "🔔 jutro 06:30")
            ),
        ),
        row(
            "compat reminder",
            "(@2026-10-14 18:00) dzwonić",
            reminder_chip(0, 19, "RF", "RB", "⏰ dziś 18:00") + " dzwonić",
        ),
        row(
            "recurrence",
            "Podlać 🔁 every week on Monday",
            format!(
                "Podlać {}",
                chip("EF", "EB", "🔁 co tydzień w poniedziałek")
            ),
        ),
        row(
            "polish recurrence",
            "Czynsz 🔁 co miesiąc",
            format!("Czynsz {}", chip("EF", "EB", "🔁 co miesiąc")),
        ),
        // A 🔁 whose text is no rule stays text (it never swallows the rest of the line in a chip).
        row(
            "raw recurrence",
            "x 🔁 every blue moon",
            "x 🔁 every blue moon",
        ),
        row(
            "other dates",
            "Plan ⏳ 2026-10-15 🛫 2026-10-14 ➕ 2026-10-01",
            format!(
                "Plan {} {} {}",
                chip("SF", "SB", "⏳ jutro"),
                chip("NF", "NB", "🛫 dziś"),
                chip("NF", "NB", "➕ czw 1 paź")
            ),
        ),
        row(
            "priorities",
            "Ważne ⏫ [#A]",
            format!("Ważne ⏫ {}", chip("NF", "NB", "A")),
        ),
        row(
            "logseq task",
            "TODO Zadzwonić\nSCHEDULED: <2026-10-15 Thu .+1w>",
            format!(
                "{todo}Zadzwonić<br/>{} {}",
                chip("SF", "SB", "⏳ jutro"),
                chip("EF", "EB", "🔁 co tydzień po wykonaniu")
            ),
        ),
        row(
            "deadline overdue",
            "LATER x\nDEADLINE: <2026-10-01 Thu>",
            format!("{todo}x<br/>{}", chip("OF", "OB", "📅 czw 1 paź")),
        ),
        row(
            "task ids",
            "🆔 abc123 zadanie ⛔ x1,y2",
            "<span style=\"color:M\">🆔 abc123</span> zadanie <span style=\"color:M\">⛔ x1,y2</span>",
        ),
        row(
            "token in code",
            "`📅 2026-10-13` tekst",
            format!("{CODE}📅 2026-10-13</code> tekst"),
        ),
    ];
    check(&rows, render);
}

#[test]
fn recurrence_chips() {
    let rows = [
        row("empty rule", "Podlać 🔁", "Podlać 🔁"),
        row(
            "no rule",
            "Spotkanie 🔁 kiedyś tam, zobaczymy",
            "Spotkanie 🔁 kiedyś tam, zobaczymy",
        ),
        row(
            "rule then text",
            "Podlać 🔁 co tydzień kwiaty na balkonie",
            format!(
                "Podlać {} kwiaty na balkonie",
                chip("EF", "EB", "🔁 co tydzień")
            ),
        ),
        row(
            "english rule then text",
            "Water 🔁 every day the żółte plants",
            format!(
                "Water {} the żółte plants",
                chip("EF", "EB", "🔁 codziennie")
            ),
        ),
        row(
            "comma after the rule",
            "🔁 co miesiąc, czynsz",
            chip("EF", "EB", "🔁 co miesiąc") + ", czynsz",
        ),
        row(
            "rule before a tag",
            "x 🔁 every day #dom",
            format!(
                "x {} {}",
                chip("EF", "EB", "🔁 codziennie"),
                tag("dom", "dom")
            ),
        ),
        row(
            "text before a due date",
            "x 🔁 nie wiem 📅 2026-10-15",
            format!("x 🔁 nie wiem {}", chip("DF", "DB", "📅 jutro")),
        ),
        row(
            "escaped text after the rule",
            "🔁 every week <b>x</b>",
            chip("EF", "EB", "🔁 co tydzień") + " &lt;b&gt;x&lt;/b&gt;",
        ),
    ];
    check(&rows, render);
}

#[test]
fn long_chips_wrap_between_words() {
    // A long chip may wrap at word boundaries (never inside a word); the emoji and short words
    // ("co", "w", "2") stay with the next word.
    let html = render("Raport 🔁 every 2 weeks on Wednesday, Saturday, Sunday");
    assert_eq!(
        html,
        "Raport <span style=\"background-color:EB;color:EF\">&nbsp;🔁&nbsp;co&nbsp;2&nbsp;tygodnie \
         w&nbsp;środę, sobotę, niedzielę&nbsp;</span>"
    );
    // Short chips never wrap: no breakable space in their visible text.
    let visible = without_tags(&render("📅 2026-10-20"));
    assert_eq!(visible, "&nbsp;📅&nbsp;wt&nbsp;20&nbsp;paź&nbsp;");
}

#[test]
fn hidden_and_properties() {
    let rows = [
        row(
            "property",
            "kwota:: 1200 zł",
            "<span style=\"color:M\">kwota:</span> 1200 zł",
        ),
        row(
            "property link",
            "autor:: [[Lem]]",
            format!(
                "<span style=\"color:M\">autor:</span> {}",
                link("page:Lem", "L", "Lem")
            ),
        ),
        row(
            "empty property",
            "tekst\npusty::",
            "tekst<br/><span style=\"color:M\">pusty:</span>",
        ),
        row(
            "id lines",
            "tekst\nid:: 64f0a1b2\ncollapsed:: true",
            "tekst",
        ),
        row("id line in middle", "a\nid:: x\nb", "a<br/>b"),
        row("block id", "tekst ^abc123", "tekst"),
        row(
            "block id lines",
            "pierwsza ^a1\ndruga ^b2",
            "pierwsza<br/>druga",
        ),
        row(
            "drawer",
            "Zrobione\n:LOGBOOK:\nCLOCK: x\n:END:\nnotatka",
            "Zrobione<br/>notatka",
        ),
    ];
    check(&rows, render);
}

#[test]
fn transclusions_hidden() {
    // The editor shows embedded pages, sections and blocks in frames: their syntax is hidden,
    // attachments and plain links stay.
    let mut c = context();
    c.hide_transclusions = true;
    assert_eq!(
        render_with(&c, "Zobacz ![[Budżet#Październik]] i !((abc)) tutaj"),
        "Zobacz  i  tutaj"
    );
    assert_eq!(render_with(&c, "![[Strona]] ![[Strona#^id1]]"), " ");
    assert!(render_with(&c, "![[plan.png]]").contains("📎"));
    assert!(render_with(&c, "[[Strona]] ((abc))").contains("block:abc"));
    assert!(render_with(&c, "[[Strona]] ((abc))").contains("page:Strona"));
    // Off by default (query results, table cells): placeholder links.
    assert!(render("![[Budżet#Październik]]").contains("page:Bud%C5%BCet#Pa%C5%BAdziernik"));
}

#[test]
fn task_checkbox_hidden() {
    let mut c = context();
    c.task_checkbox = false;
    assert_eq!(render_with(&c, "[ ] Zadanie"), "Zadanie");
    assert_eq!(render_with(&c, "DONE Zrobione"), "Zrobione");
}

#[test]
fn english_locale() {
    let c = context_in(UiLocale::English);
    assert_eq!(
        render_with(&c, "x 📅 2026-10-15 🔁 every week on Monday"),
        format!(
            "x {} {}",
            chip("DF", "DB", "📅 tomorrow"),
            chip("EF", "EB", "🔁 every week on Monday")
        )
    );
    assert_eq!(
        render_with(&c, "⏰ 2026-10-20 08:00"),
        reminder_chip(0, 18, "RF", "RB", "⏰ Tue, Oct 20 08:00")
    );
}

#[test]
fn without_callbacks_or_today() {
    let mut c = RenderContext::default();
    c.palette.link = "L".into();
    assert_eq!(
        render_with(&c, "[[Brak]] `= 2 + 2`"),
        link("page:Brak", "L", "Brak") + " <code style=\"background-color:#f3eee2\">= 2 + 2</code>"
    );
    assert_eq!(
        render_with(&c, "((abc))"),
        "<a href=\"block:abc\" style=\"color:#7a5ea3;text-decoration:none\">((abc))</a>"
    );
    assert!(render_with(&c, "📅 2026-10-15").contains("15&nbsp;paź&nbsp;2026"));
}

#[test]
fn palette_is_sanitised() {
    let mut c = context();
    c.palette.link = "red\" onclick=\"alert(1)".into();
    let out = render_with(&c, "[[Strona]]");
    assert!(!out.contains("onclick=\""));
    assert_eq!(out.matches('"').count(), 4);
}

#[test]
fn escape_helper() {
    assert_eq!(
        InlineRenderer::escape("a<b\nc & \"d\""),
        "a&lt;b<br/>c &amp; &quot;d&quot;"
    );
}

#[test]
fn render_blocks() {
    let c = context();
    let block = |body: &str, kind| render_block_with(&c, body, kind);
    assert_eq!(block("## Tytuł ##", BlockKind::Heading), "Tytuł");
    assert_eq!(
        block("# **Ważne** #tag", BlockKind::Heading),
        format!("<b>Ważne</b> {}", tag("tag", "tag"))
    );
    assert_eq!(block("Tytuł\n===", BlockKind::Heading), "Tytuł");
    assert_eq!(block("> a\n> b", BlockKind::Quote), "a<br/>b");
    assert_eq!(
        block("> - punkt\n> - [[Link]]", BlockKind::Quote),
        format!("• punkt<br/>• {}", link("page:Link", "L", "Link"))
    );
    assert_eq!(
        block("> [!note] Uwaga\n> treść", BlockKind::Callout),
        "<b>Uwaga</b><br/>treść"
    );
    assert_eq!(
        block("> [!tip]\n> x", BlockKind::Callout),
        "<b>Tip</b><br/>x"
    );
    assert_eq!(
        block("> [!warning]- Zwinięte", BlockKind::Callout),
        "<b>Zwinięte</b>"
    );
    assert_eq!(
        block("```js\nif (a < b) {}\n```", BlockKind::Code),
        "<pre>```js\nif (a &lt; b) {}\n```</pre>"
    );
    assert_eq!(block("---", BlockKind::Rule), "<hr/>");
    assert_eq!(
        block("<div onclick=\"x\">a</div>", BlockKind::Html),
        "&lt;div onclick=&quot;x&quot;&gt;a&lt;/div&gt;"
    );
    assert_eq!(block("**p**", BlockKind::Paragraph), "<b>p</b>");
    assert_eq!(
        block("[ ] t", BlockKind::ListItem),
        link("task:toggle", "L", "☐") + "&nbsp;t"
    );
    // Only list items are tasks (SYNTAX §5): elsewhere a leading marker is text.
    assert_eq!(block("[ ] t", BlockKind::Paragraph), "[ ] t");
    assert_eq!(
        block("TODO zadanie?", BlockKind::Paragraph),
        "TODO zadanie?"
    );
    assert_eq!(
        block("# DONE nagłówek", BlockKind::Heading),
        "DONE nagłówek"
    );
    assert_eq!(block("> [x] cytat", BlockKind::Quote), "[x] cytat");
    assert_eq!(
        block("> [!note] TODO tytuł\n> LATER treść", BlockKind::Callout),
        "<b>TODO tytuł</b><br/>LATER treść"
    );
    assert_eq!(
        render_with(&c, "TODO t"),
        link("task:toggle", "L", "☐") + "&nbsp;t"
    );
}

#[test]
fn reminder_ranges_point_into_the_body() {
    // Review regression: the UI edits [from, to) of the block body when a reminder chip is
    // clicked, so the range must point at the token in the body even when render_block() strips
    // heading markers or quote / callout prefixes first. (The ranges are UTF-16 units.)
    let rows = [
        (
            "paragraph",
            "Spotkanie ⏰ 2026-10-15 09:00\ndruga ⏰! 2026-10-16 06:30",
            BlockKind::Paragraph,
            2,
        ),
        (
            "list item",
            "[ ] zadanie 😀 ⏰ 2026-10-15 09:00",
            BlockKind::ListItem,
            1,
        ),
        (
            "atx heading",
            "## Spotkanie ⏰ 2026-10-15 09:00 ##",
            BlockKind::Heading,
            1,
        ),
        (
            "setext heading",
            "Spotkanie (@2026-10-15 09:00)\n===",
            BlockKind::Heading,
            1,
        ),
        (
            "quote",
            "> Cytat ⏰ 2026-10-15 09:00\n> > głębiej ⏰ 2026-10-16",
            BlockKind::Quote,
            2,
        ),
        (
            "quote with list",
            "> - punkt ⏰ 2026-10-15 09:00\r\n>   * pod ⏰! 2026-10-16 07:00",
            BlockKind::Quote,
            2,
        ),
        (
            "callout",
            "> [!todo] Tytuł ⏰ 2026-10-14 08:00\n> - [ ] zadanie ⏰ 2026-10-15 09:00\n> tekst ⏰ 2026-10-16",
            BlockKind::Callout,
            3,
        ),
        (
            "callout without space",
            ">[!note]⏰ 2026-10-15\n>żółw ⏰ 2026-10-16",
            BlockKind::Callout,
            2,
        ),
    ];
    let c = context();
    for (name, body, kind, chips) in rows {
        let out = render_block_with(&c, body, kind);
        let found = ranges(&out, &["reminder"], false);
        for (_, from, to) in &found {
            assert!(from < to && *to <= utf16_len(body), "row {name:?}: {out}");
            let token = slice16(body, *from, *to);
            let tokens = find_tokens(token);
            assert!(
                tokens.len() == 1
                    && tokens[0].from == 0
                    && tokens[0].to == token.len()
                    && matches!(
                        tokens[0].kind,
                        TokenKind::Reminder | TokenKind::ReminderCompat
                    ),
                "row {name:?}: {token} in {out}"
            );
        }
        assert_eq!(found.len(), chips, "row {name:?}: {out}");
    }
}

#[test]
fn date_links_point_into_the_body() {
    let rows: [(&str, &str, BlockKind, &[&str]); 7] = [
        (
            "task fields",
            "[ ] Zapłacić za żółte światło 📅 2026-10-20 ⏳ 2026-10-18 09:00 🛫 2026-10-17 ➕ 2026-10-14",
            BlockKind::ListItem,
            &["due", "scheduled", "start", "created"],
        ),
        (
            "done and cancelled",
            "[x] gotowe ✅ 2026-10-15\n[-] nie ❌ 2026-10-16",
            BlockKind::ListItem,
            &["done", "cancelled"],
        ),
        (
            "heading",
            "## Plan 📅 2026-10-20",
            BlockKind::Heading,
            &["due"],
        ),
        (
            "quote",
            "> cytat ⏳ 2026-10-18",
            BlockKind::Quote,
            &["scheduled"],
        ),
        (
            "reminder is no date: link",
            "tekst ⏰ 2026-10-16 09:00",
            BlockKind::Paragraph,
            &[],
        ),
        (
            "logseq planning is no date: link",
            "TODO zadanie\nSCHEDULED: <2026-10-15 Thu>",
            BlockKind::ListItem,
            &[],
        ),
        (
            "in code",
            "`📅 2026-10-20` poza kodem 📅 2026-10-21",
            BlockKind::Paragraph,
            &["due"],
        ),
    ];
    for (name, body, kind, kinds) in rows {
        let mut ctx = context();
        // off by default
        assert!(
            !render_block_with(&ctx, body, kind).contains("date:"),
            "row {name:?}"
        );
        ctx.date_links = true;
        let out = render_block_with(&ctx, body, kind);
        let mut found = Vec::new();
        for (_, from, to) in ranges(&out, &["date"], true) {
            assert!(from < to && to <= utf16_len(body), "row {name:?}: {out}");
            let token = slice16(body, from, to);
            let tokens = find_tokens(token);
            assert!(
                tokens.len() == 1 && tokens[0].from == 0 && tokens[0].to == token.len(),
                "row {name:?}: {token} in {out}"
            );
            found.push(match tokens[0].kind {
                TokenKind::Due => "due",
                TokenKind::Scheduled => "scheduled",
                TokenKind::Start => "start",
                TokenKind::Created => "created",
                TokenKind::Done => "done",
                TokenKind::Cancelled => "cancelled",
                _ => "?",
            });
        }
        assert_eq!(found, kinds, "row {name:?}: {out}");
    }
}

#[test]
fn token_links_point_into_the_body() {
    let rows: [(&str, &str, BlockKind, &[&str]); 9] = [
        (
            "recurrence",
            "[ ] Podlać kwiaty 🔁 co tydzień w poniedziałek 📅 2026-10-20",
            BlockKind::ListItem,
            &["recur:🔁 co tydzień w poniedziałek", "date:📅 2026-10-20"],
        ),
        (
            "recurrence prefix",
            "Zakupy 🔁 co tydzień kupić mleko",
            BlockKind::Paragraph,
            &["recur:🔁 co tydzień"],
        ),
        (
            "no rule is no link",
            "Notatka 🔁 kiedyś tam",
            BlockKind::Paragraph,
            &[],
        ),
        (
            "priorities",
            "[ ] Pilne ⏫ zadanie [#B]",
            BlockKind::ListItem,
            &["prio:⏫", "prio:[#B]"],
        ),
        // (an embed is a frame of its own)
        (
            "journal days",
            "Spotkanie [[2026-10-20]] i ![[2026-10-21|środa]] oraz [[Strona]]",
            BlockKind::Paragraph,
            &["day:[[2026-10-20]]"],
        ),
        (
            "journal heading link stays a page",
            "[[2026-10-20#Plan]]",
            BlockKind::Paragraph,
            &[],
        ),
        (
            "heading offsets",
            "## Żółw 🔼 🔁 every day",
            BlockKind::Heading,
            &["prio:🔼", "recur:🔁 every day"],
        ),
        (
            "quote offsets",
            "> cytat [[2026-10-20]] 🔽",
            BlockKind::Quote,
            &["day:[[2026-10-20]]", "prio:🔽"],
        ),
        (
            "in code",
            "`⏫ [[2026-10-20]]` 🔺",
            BlockKind::Paragraph,
            &["prio:🔺"],
        ),
    ];
    for (name, body, kind, links) in rows {
        let mut ctx = context();
        let plain = render_block_with(&ctx, body, kind);
        for scheme in ["recur:", "prio:", "day:"] {
            assert!(!plain.contains(scheme), "row {name:?}: {plain}"); // off by default
        }
        ctx.date_links = true;
        ctx.day_links = true;
        let out = render_block_with(&ctx, body, kind);
        let mut found = Vec::new();
        for (scheme, from, to) in ranges(&out, &["date", "recur", "prio", "day"], true) {
            assert!(from < to && to <= utf16_len(body), "row {name:?}: {out}");
            found.push(format!("{scheme}:{}", slice16(body, from, to)));
        }
        assert_eq!(found, links, "row {name:?}: {out}");
        // Without the flags nothing else changes: the same text, colours and chips.
        ctx.date_links = false;
        ctx.day_links = false;
        assert_eq!(render_block_with(&ctx, body, kind), plain, "row {name:?}");
    }
}

#[test]
fn only_whitelisted_tags() {
    let pieces = [
        "**",
        "*",
        "_",
        "~~",
        "==",
        "`",
        "[[",
        "]]",
        "[x](",
        ")",
        "<script>",
        "<img src=x>",
        "\"",
        "'",
        "&",
        "#tag ",
        "((abc))",
        "📅 2026-10-15",
        "⏰ 2026-10-15 09:00",
        "🔁 every day",
        "%%",
        "\\",
        "\n",
        "key:: ",
        "https://e.pl/a ",
        "javascript:",
        "![[",
        "^id",
        " ",
        "żółw",
        "[ ] ",
        "<!--",
        "-->",
        "[^1]",
    ];
    let allowed = ["a", "b", "i", "s", "code", "span", "sup", "br"];
    let mut seed: u32 = 5;
    let mut rnd = |n: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345) % 2_147_483_648;
        seed % n
    };
    let r = InlineRenderer::new(context());
    for _ in 0..400 {
        let mut s = String::new();
        let len = 1 + rnd(40);
        for _ in 0..len {
            s.push_str(pieces[rnd(pieces.len() as u32) as usize]);
        }
        let out = render_common::render(&r, &s);
        // `<(/?)([A-Za-z]+)`
        let mut open: Vec<String> = Vec::new();
        let b = out.as_bytes();
        for (at, _) in out.match_indices('<') {
            let mut i = at + 1;
            let closing = b.get(i) == Some(&b'/');
            if closing {
                i += 1;
            }
            let start = i;
            while i < b.len() && b[i].is_ascii_alphabetic() {
                i += 1;
            }
            if i == start {
                continue;
            }
            let name = out[start..i].to_ascii_lowercase();
            assert!(allowed.contains(&name.as_str()), "{s:?} -> {out}");
            if name == "br" {
                continue;
            }
            if !closing {
                open.push(name);
            } else {
                assert!(open.last() == Some(&name), "bad nesting: {s:?} -> {out}");
                open.pop();
            }
        }
        assert!(open.is_empty(), "unclosed: {s:?} -> {out}");
        assert!(!out.to_ascii_lowercase().contains("href=\"javascript"));
    }
}

#[test]
fn unmatched_delimiters_are_linear() {
    let mut s = "*a ".repeat(20000);
    s.push_str(&"b_ ~~c ".repeat(20000));
    let t = Instant::now();
    let out = render(&s);
    assert!(out.starts_with("*a *a"));
    // (The C++'s limit is 5 s; debug builds and the parity check take longer.)
    assert!(t.elapsed().as_secs() < 60, "{:?}", t.elapsed());
}

#[test]
fn large_input_is_fast() {
    let s = "**a* _b_ [[c]] #d `e` 📅 2026-10-15 ~~f ".repeat(5000);
    let t = Instant::now();
    let out = render(&s);
    assert!(!out.is_empty());
    assert!(t.elapsed().as_secs() < 60, "{:?}", t.elapsed());
}
