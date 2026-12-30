//! Limit-ladder parser tests for `brulion-markdown` (Rattle-inspired stack-budget & truncation
//! hardening): deeply nested structures (`64..=2048`), mid-UTF-8 / structural truncations, and
//! Polish diacritics (`ąćęłńóśźżĄĆĘŁŃÓŚŹŻ`) executed on a stack-constrained worker thread.

use brulion_markdown::{
    BlockDocument, InlineRenderer, RenderContext, VaultConfig, extract_inline, find_math_spans,
    parse_frontmatter, parse_media_embed, parse_note, parse_social_embed, parse_x_embed,
    parse_yaml, render_math, stringify_yaml,
};
use jiff::tz::TimeZone;

const LADDER_DEPTHS: &[usize] = &[64, 256, 512, 1024, 2048];
const POLISH_SAMPLE: &str = "Zażółć gęślą jaźń ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ";

/// Runs `work` on a worker thread with a 1 MiB stack (matching constrained mobile stacks).
fn run_on_bounded_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .name("markdown-limit-ladder".to_owned())
        .stack_size(1024 * 1024)
        .spawn(work)
        .expect("spawn bounded-stack worker")
        .join()
        .expect("worker panicked or overflowed stack")
}

#[test]
fn blockquote_and_callout_nesting_ladder() {
    run_on_bounded_stack(|| {
        let cfg = VaultConfig::default();
        for &depth in LADDER_DEPTHS {
            let quote = format!("{}{POLISH_SAMPLE}\n", "> ".repeat(depth));
            let parsed = parse_note("Notatki/Żółw.md", &quote, &cfg, &TimeZone::UTC);
            assert!(
                !parsed.blocks.is_empty(),
                "nested blockquote depth {depth} should yield at least one block"
            );
            let doc = BlockDocument::new(&quote);
            assert!(doc.count() >= 1);

            let callout = format!(
                "{}[!note] Tytuł ąćęłńóśźż\n{}Treść {POLISH_SAMPLE}\n",
                "> ".repeat(depth),
                "> ".repeat(depth)
            );
            let parsed_callout = parse_note("Notatki/Żółw.md", &callout, &cfg, &TimeZone::UTC);
            assert!(!parsed_callout.blocks.is_empty());
        }
    });
}

#[test]
fn list_indentation_ladder_with_polish_diacritics() {
    run_on_bounded_stack(|| {
        let cfg = VaultConfig::default();
        for &depth in &[64usize, 256, 512, 1024] {
            let mut src = String::with_capacity(depth * 32);
            for level in 0..depth {
                for _ in 0..level.min(64) {
                    src.push_str("  ");
                }
                src.push_str("- Poziom ");
                src.push_str(&level.to_string());
                src.push_str(": zażółć gęślą jaźń #tag_ąćę\n");
            }
            let parsed = parse_note("Lista/Gęślą.md", &src, &cfg, &TimeZone::UTC);
            assert_eq!(parsed.blocks.len(), depth);
            let doc = BlockDocument::new(&src);
            assert_eq!(doc.count(), depth);
        }
    });
}

#[test]
fn yaml_frontmatter_and_flow_nesting_ladder() {
    run_on_bounded_stack(|| {
        for &depth in LADDER_DEPTHS {
            // Deeply nested block YAML mapping.
            let mut block_yaml = String::new();
            for level in 0..depth {
                for _ in 0..level {
                    block_yaml.push_str("  ");
                }
                block_yaml.push_str(&format!("k{level}:\n"));
            }
            for _ in 0..depth {
                block_yaml.push_str("  ");
            }
            block_yaml.push_str(&format!("wartość: \"{POLISH_SAMPLE}\"\n"));

            let map = parse_yaml(&block_yaml);
            let serialized = stringify_yaml(&map, &[]);
            assert!(!serialized.is_empty() || map.is_empty());

            // Deeply nested flow sequences and mappings.
            let flow_seq = format!("klucz: {}ząb{}\n", "[".repeat(depth), "]".repeat(depth));
            let _ = parse_yaml(&flow_seq);

            let flow_map = format!(
                "klucz: {}\"{POLISH_SAMPLE}\"{}\n",
                "{a:".repeat(depth),
                "}".repeat(depth)
            );
            let _ = parse_yaml(&flow_map);

            let full_doc = format!("---\n{flow_seq}---\n{POLISH_SAMPLE}\n");
            let fm = parse_frontmatter(&full_doc);
            assert!(fm.body_start > 0);
        }
    });
}

#[test]
fn math_and_inline_markup_nesting_ladder() {
    run_on_bounded_stack(|| {
        let renderer = InlineRenderer::new(RenderContext::default());
        for &depth in LADDER_DEPTHS {
            let braces = format!(
                "{}\\text{{{POLISH_SAMPLE}}}{}",
                "{".repeat(depth),
                "}".repeat(depth)
            );
            let html = render_math(&braces, false);
            assert!(!html.is_empty());

            let fracs = format!(
                "{}{POLISH_SAMPLE}{}",
                "\\frac{".repeat(depth),
                "}{x}".repeat(depth)
            );
            let frac_html = render_math(&fracs, true);
            assert!(!frac_html.is_empty());

            let note_math = format!("Wzór: ${braces}$ i dalej {POLISH_SAMPLE}");
            let spans = find_math_spans(&note_math);
            assert!(!spans.is_empty());

            let nested_inline = format!(
                "{}{POLISH_SAMPLE}{}",
                "**[[".repeat(depth),
                "]]**".repeat(depth)
            );
            let _ = extract_inline(&nested_inline, 0, 0);
            let rendered = renderer.render(&nested_inline);
            assert!(!rendered.is_empty());
        }
    });
}

#[test]
fn x_embed_nesting_ladder() {
    run_on_bounded_stack(|| {
        for &depth in LADDER_DEPTHS {
            let nested_html = format!(
                "<blockquote class=\"twitter-tweet\">{}<p>{POLISH_SAMPLE}</p>{}\
                 <a href=\"https://x.com/jan/status/1234567890\">19 gru 2026</a></blockquote>",
                "<div>".repeat(depth),
                "</div>".repeat(depth),
            );
            let _ = parse_x_embed(&nested_html);
        }
    });
}

#[test]
fn media_embed_nesting_ladder() {
    run_on_bounded_stack(|| {
        for &depth in LADDER_DEPTHS {
            let nested_iframe = format!(
                "<iframe src=\"https://player.vimeo.com/video/123456789\">{}<p>{POLISH_SAMPLE}</p>{}</iframe>",
                "<div>".repeat(depth),
                "</div>".repeat(depth),
            );
            assert!(parse_media_embed(&nested_iframe).is_none());

            let deep_encoded = format!(
                "https://w.soundcloud.com/player/?url={}",
                "https%3A%2F%2Fw.soundcloud.com%2Fplayer%3Furl%3D".repeat(depth.min(200))
            );
            assert!(parse_media_embed(&format!("![]({deep_encoded})")).is_none());
        }
    });
}

#[test]
fn social_embed_nesting_ladder() {
    run_on_bounded_stack(|| {
        for &depth in LADDER_DEPTHS {
            let nested_bsky = format!(
                "<blockquote class=\"bluesky-embed\" data-bluesky-uri=\"at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l\">{}<p>{POLISH_SAMPLE}</p>{}\
                 <a href=\"https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l\">19 gru 2026</a></blockquote>",
                "<div>".repeat(depth),
                "</div>".repeat(depth),
            );
            let _ = parse_social_embed(&nested_bsky);

            let nested_reddit = format!(
                "<blockquote class=\"reddit-embed-bq\">{}<a href=\"https://www.reddit.com/r/rust/comments/1abc2de/\">{POLISH_SAMPLE}</a>{}</blockquote>",
                "<div>".repeat(depth),
                "</div>".repeat(depth),
            );
            let _ = parse_social_embed(&nested_reddit);

            let nested_iframe = format!(
                "<iframe src=\"https://codepen.io/jan/embed/PoZgQWE\">{}<p>{POLISH_SAMPLE}</p>{}</iframe>",
                "<div>".repeat(depth),
                "</div>".repeat(depth),
            );
            assert!(parse_social_embed(&nested_iframe).is_none());

            let deep_figma = format!(
                "https://www.figma.com/embed?embed_host=share&url={}",
                "https%3A%2F%2Fwww.figma.com%2Fembed%3Furl%3D".repeat(depth.min(200))
            );
            assert!(parse_social_embed(&format!("![]({deep_figma})")).is_none());
        }
    });
}

#[test]
fn mid_utf8_and_structural_truncation_ladder() {
    run_on_bounded_stack(|| {
        let rich_note = concat!(
            "---\n",
            "tytuł: Zażółć gęślą jaźń\n",
            "tags: [ąćęłńóśźż, ĄĆĘŁŃÓŚŹŻ]\n",
            "zagnieżdżone:\n",
            "  a: [1, {b: \"żółć\"}]\n",
            "---\n",
            "# Nagłówek ąćęłńóśźż\n\n",
            "> [!tip] Wskazówka żółwia\n",
            "> > Zagnieżdżony cytat z [[Strona/Łódź#Sekcja|etykieta]] i $x^2 + \\frac{1}{2}$\n\n",
            "- [ ] Zadanie #pilne/żółć 📅 2026-12-19 ⏰ 14:30 `= 2 + 2`\n",
            "  - Podpunkt **pogrubiony ==wyróżniony==** oraz {{cloze::odpowiedź}}\n\n",
            "<blockquote class=\"twitter-tweet\"><p>Wpis ąćęłńóśźż</p>",
            "<a href=\"https://x.com/user/status/987654321\">Dec 19, 2026</a></blockquote>\n",
            "<blockquote class=\"bluesky-embed\" data-bluesky-uri=\"at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l\"><p>Wpis ąćęłńóśźż</p></blockquote>\n",
            "<blockquote class=\"reddit-embed-bq\"><a href=\"https://www.reddit.com/r/rust/comments/1abc2de/\">Rust ąćęłńóśźż</a></blockquote>\n",
        );

        let cfg = VaultConfig::default();
        let renderer = InlineRenderer::new(RenderContext::default());
        let raw_bytes = rich_note.as_bytes();

        // Cut at every single raw byte offset (including mid-UTF-8 multibyte sequences for Polish
        // diacritics and emoji) via `from_utf8_lossy` so every partial structural prefix is tested.
        for cut in 0..=raw_bytes.len() {
            let prefix = String::from_utf8_lossy(&raw_bytes[..cut]);
            let _ = parse_note("Notatki/Zażółć.md", &prefix, &cfg, &TimeZone::UTC);
            let _ = parse_frontmatter(&prefix);
            let _ = extract_inline(&prefix, 0, 0);
            let _ = render_math(&prefix, false);
            let _ = renderer.render(&prefix);
            let _ = parse_x_embed(&prefix);
            let _ = parse_media_embed(&prefix);
            let _ = parse_social_embed(&prefix);
        }
    });
}
