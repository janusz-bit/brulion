//! Port of `tests/core/markdown/tst_markdown_blockclipboard.cpp`. Carries inlineMarkup (+ _data)
//! (`strip_inline_markup`).
//!
//! Left for the `BlockDocument` port (the rest of blockclipboard.h): topRowsOfASelection,
//! markdownOfBlocks, copiedMarkdownReadsBackAsTheSameBlocks, plainText, blockIdsForAPaste,
//! idsOfPastedBlocks, malformedInputNeverBreaks, largeSelectionIsLinear.

use brulion_markdown::strip_inline_markup;

#[test]
fn inline_markup() {
    let rows: &[(&str, &str, &str)] = &[
        (
            "wiki links",
            "[[Strona]] i [[Strona|alias]]",
            "Strona i alias",
        ),
        ("an embed", "![[obraz.png]]", "obraz.png"),
        (
            "Markdown links and images",
            "[tekst](https://a.pl) ![alt](b.png)",
            "tekst alt",
        ),
        (
            "emphasis",
            "**gruby** __też__ ~~skreślony~~ ==zaznaczony== `kod`",
            "gruby też skreślony zaznaczony kod",
        ),
        (
            "single marks around words",
            "*kursywa* i _też_",
            "kursywa i też",
        ),
        (
            "marks inside words stay",
            "snake_case_name i 2*3*4",
            "snake_case_name i 2*3*4",
        ),
        (
            "tags and dates stay",
            "#praca ⏰ 2026-10-15 09:00 📅 jutro",
            "#praca ⏰ 2026-10-15 09:00 📅 jutro",
        ),
        ("lines kept", "a **b**\nc", "a b\nc"),
        (
            "unbalanced brackets",
            "[[niezamknięty i [x](",
            "[[niezamknięty i [x](",
        ),
        ("Polish", "**Zażółć** gęślą jaźń", "Zażółć gęślą jaźń"),
        (
            "code spans are their code",
            "Warunek `x == 0` i `__init__` oraz `a*b*c`",
            "Warunek x == 0 i __init__ oraz a*b*c",
        ),
        (
            "links inside code stay",
            "`[[Strona]]` i [[Strona]]",
            "[[Strona]] i Strona",
        ),
        ("double backticks", "``a ` b`` i `` `x` ``", "a ` b i `x`"),
        (
            "an unclosed backtick",
            "jeden ` dwa\n`trzy`",
            "jeden ` dwa\ntrzy",
        ),
        (
            "unpaired marks stay",
            "2**3 i a == b oraz ~~ i __",
            "2**3 i a == b oraz ~~ i __",
        ),
        (
            "emphasis around code",
            "**ważne `x`** i ==`y`==",
            "ważne x i y",
        ),
        ("nested pairs", "**__żółć__** ~~==b==~~", "żółć b"),
        (
            "coloured highlights",
            "<mark style=\"background: #FF5582A6;\">**gęślą**</mark> i <mark>x</mark>",
            "gęślą i x",
        ),
        (
            "lone mark tag stays",
            "<mark>otwarte i `<mark>kod</mark>`",
            "<mark>otwarte i <mark>kod</mark>",
        ),
        ("private-use characters", "\u{e000} `kod`", "\u{e000} kod"),
    ];
    for &(name, text, expected) in rows {
        assert_eq!(strip_inline_markup(text), expected, "row {name}");
    }
}
