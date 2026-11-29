//! The benchmark page as blocks: the subset of Brulion's Markdown (docs/SYNTAX.md) that
//! tests/bench/atramentbenchpage.h generates — headings, list items nested by two spaces, tasks,
//! and inline bold, italic, strike-through, highlight, code, wiki links and tags.
//!
//! The parse happens once, where the file comes in; the view only reads blocks.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Heading(u8),
    Item,
    Task { done: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Bold,
    Italic,
    Strike,
    Highlight,
    Code,
    Link,
    Tag,
}

/// A styled range of a block's shown text (UTF-8 byte offsets).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub look: Look,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    pub depth: u8,
    /// The text as shown (markers removed): what the spans index.
    pub text: String,
    pub spans: Vec<Span>,
    /// The block's source text after its list or heading marker (what an edit starts from).
    pub source: String,
}

pub fn parse(markdown: &str) -> Vec<Block> {
    // An item nests at most one level under the item above it; a heading ends the outline above
    // (an indented item right after a heading has no parent: depth 0, as Brulion's parser says).
    let mut above: Option<u8> = None;
    markdown
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|line| {
            let block = parse_line(line, above.map_or(0, |d| d + 1));
            above = match block.kind {
                Kind::Heading(_) => None,
                _ => Some(block.depth),
            };
            block
        })
        .collect()
}

fn parse_line(line: &str, deepest: u8) -> Block {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[indent..];
    let depth = ((indent / 2) as u8).min(deepest);
    let (kind, source) = if let Some(h) = rest.strip_prefix('#').filter(|_| rest.contains("# ")) {
        let level = 1 + h.chars().take_while(|&c| c == '#').count();
        (Kind::Heading(level as u8), rest[level..].trim_start())
    } else if let Some(item) = rest.strip_prefix("- ") {
        if let Some(t) = item.strip_prefix("[ ] ") {
            (Kind::Task { done: false }, t)
        } else if let Some(t) = item.strip_prefix("[x] ") {
            (Kind::Task { done: true }, t)
        } else {
            (Kind::Item, item)
        }
    } else {
        (Kind::Item, rest)
    };
    let (text, spans) = inline(source);
    Block { kind, depth, text, spans, source: source.to_string() }
}

/// The blocks as Brulion's C++ core parses them (markdown::parseNote through cxx), their inline
/// markup styled here: path (b) of docs/GPUI-EVALUATION.md.
#[cfg(feature = "brulion-core")]
pub fn parse_with_core(markdown: &str) -> Vec<Block> {
    brulion_core_ffi::parse_note("Strona.md", markdown)
        .into_iter()
        .map(|b| {
            let kind = match (b.kind, b.task) {
                (2, _) => Kind::Heading(b.heading_level as u8),
                (_, t) if t >= 0 => Kind::Task { done: t == 2 },
                _ => Kind::Item,
            };
            let (text, spans) = inline(&b.text);
            Block { kind, depth: b.depth as u8, text, spans, source: b.text }
        })
        .collect()
}

/// The inline markup of a block: shown text and its styled spans.
pub fn inline(source: &str) -> (String, Vec<Span>) {
    let mut text = String::with_capacity(source.len());
    let mut spans = Vec::new();
    let mut rest = source;
    while !rest.is_empty() {
        let delimited = [
            ("**", "**", Look::Bold),
            ("~~", "~~", Look::Strike),
            ("==", "==", Look::Highlight),
            ("[[", "]]", Look::Link),
            ("`", "`", Look::Code),
            ("*", "*", Look::Italic),
        ]
        .into_iter()
        .find_map(|(open, close, look)| {
            let inner = rest.strip_prefix(open)?;
            let end = inner.find(close).filter(|&e| e > 0)?;
            Some((&inner[..end], open.len() + end + close.len(), look))
        });
        if let Some((inner, used, look)) = delimited {
            let start = text.len();
            text.push_str(inner);
            spans.push(Span { range: start..text.len(), look });
            rest = &rest[used..];
            continue;
        }
        if rest.starts_with('#') && (text.is_empty() || text.ends_with(' ')) {
            let end = rest[1..].find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-')).map_or(rest.len(), |e| e + 1);
            if end > 1 {
                let start = text.len();
                text.push_str(&rest[..end]);
                spans.push(Span { range: start..text.len(), look: Look::Tag });
                rest = &rest[end..];
                continue;
            }
        }
        let c = rest.chars().next().unwrap();
        text.push(c);
        rest = &rest[c.len_utf8()..];
    }
    (text, spans)
}

/// tests/bench/atramentbenchpage.h's generator, in Rust: the prototype runs without the exported
/// file too (the browser, a phone), and the test below keeps the two equal.
pub fn generate(blocks: usize) -> String {
    let mut lines = Vec::with_capacity(blocks);
    for k in 0..blocks {
        lines.push(if k % 50 == 0 {
            format!("## Rozdział {}: zażółć gęślą jaźń", k / 50 + 1)
        } else if k % 9 == 4 {
            format!("  - zagnieżdżony punkt {k}: źdźbło trawy, `kod` i **gęś**")
        } else if k % 13 == 6 {
            format!(
                "- {k} Długi punkt, który zawija się na kilka linii: zażółć gęślą jaźń, pchnąć w tę łódź jeża \
                 lub ośm skrzyń fig, a potem jeszcze raz to samo, bo tak się pisze notatki."
            )
        } else if k % 7 == 3 {
            format!("- [ ] Zadanie {k} do zrobienia z [[Stroną]] i #tagiem")
        } else if k % 11 == 5 {
            format!("- [x] Zrobione {k} ~~dawno~~")
        } else {
            format!("- punkt {k} o [[Stronie {}]] i #tag{}, *kursywą* oraz ==ważne==", k % 17, k % 5)
        });
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_generator_matches_the_cpp_export() {
        let exported = include_str!("../data/page-1000.md");
        assert_eq!(generate(1000), exported);
    }

    #[test]
    fn a_page_has_one_block_per_line() {
        let blocks = parse(&generate(1000));
        assert_eq!(blocks.len(), 1000);
        assert_eq!(blocks[0].kind, Kind::Heading(2));
        assert_eq!(blocks[0].text, "Rozdział 1: zażółć gęślą jaźń");
        assert_eq!(blocks[3].kind, Kind::Task { done: false });
        assert_eq!(blocks[4].depth, 1);
        assert_eq!(blocks[5].kind, Kind::Task { done: true });
    }

    #[test]
    fn an_indented_item_after_a_heading_has_no_parent() {
        let blocks = parse("## Rozdział\n  - zagnieżdżony\n- punkt\n  - pod punktem\n      - za głęboko\n");
        let depths: Vec<_> = blocks.iter().map(|b| b.depth).collect();
        assert_eq!(depths, [0, 0, 0, 1, 2]);
    }

    #[test]
    fn inline_markup_becomes_spans() {
        let (text, spans) = inline("punkt 1 o [[Stronie 1]] i #tag1, *kursywą* oraz ==ważne==");
        assert_eq!(text, "punkt 1 o Stronie 1 i #tag1, kursywą oraz ważne");
        let looks: Vec<_> = spans.iter().map(|s| (&text[s.range.clone()], s.look)).collect();
        assert_eq!(
            looks,
            [("Stronie 1", Look::Link), ("#tag1", Look::Tag), ("kursywą", Look::Italic), ("ważne", Look::Highlight)]
        );
        let (text, spans) = inline("źdźbło trawy, `kod` i **gęś**");
        assert_eq!(text, "źdźbło trawy, kod i gęś");
        assert_eq!(spans[0].look, Look::Code);
        assert_eq!(&text[spans[1].range.clone()], "gęś");
    }

    #[cfg(feature = "brulion-core")]
    #[test]
    fn the_cpp_core_parses_the_page_as_page_rs_does() {
        let page = generate(1000);
        let (core, ours) = (parse_with_core(&page), parse(&page));
        assert_eq!(core.len(), ours.len());
        for (i, (c, o)) in core.iter().zip(&ours).enumerate() {
            assert_eq!(c, o, "block {i}");
        }
    }

    #[test]
    fn malformed_markup_stays_text() {
        assert_eq!(inline("a ** b").0, "a ** b");
        assert_eq!(inline("[[niedomknięte").0, "[[niedomknięte");
        assert_eq!(inline("x#nie-tag").1, []);
        assert_eq!(inline("``").0, "``");
    }
}
