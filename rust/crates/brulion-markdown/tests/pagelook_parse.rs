//! `tests/core/markdown/tst_markdown_pagelook.cpp`: `looks` (the page look of a parsed note's
//! properties). The rest of the file is in `tests/pagelook.rs`; propertyRoundTrips (pageprops)
//! and renderedLinkIcons (InlineRenderer) are left for those modules' ports.

use brulion_markdown::{VaultConfig, page_look, parse_note};
use jiff::tz::TimeZone;

#[test]
fn looks() {
    let rows: &[(&str, &str, &str, &str, f64)] = &[
        (
            "yaml",
            "---\nicon: 🚀\nbanner: \"![[assets/góry.jpg]]\"\nbanner_y: 0.2\n---\nTekst\n",
            "🚀",
            "assets/góry.jpg",
            0.2,
        ),
        (
            "yaml unquoted link",
            "---\nbanner: [[góry.jpg]]\n---\n",
            "",
            "góry.jpg",
            0.5,
        ),
        (
            "upper-case keys",
            "---\nIcon: LiHouse\nBanner: https://example.com/a.png\n---\n",
            "house",
            "https://example.com/a.png",
            0.5,
        ),
        ("banners icon", "---\nbanner_icon: 🌳\n---\n", "🌳", "", 0.5),
        (
            "icon wins",
            "---\nicon: 🚀\nbanner_icon: 🌳\n---\n",
            "🚀",
            "",
            0.5,
        ),
        (
            "unusable icon falls back",
            "---\nicon: FasHome\nbanner_icon: 🌳\n---\n",
            "🌳",
            "",
            0.5,
        ),
        (
            "logseq",
            "icon:: 📚\nbanner:: ![[assets/półka.png]]\n\n- blok\n",
            "📚",
            "assets/półka.png",
            0.5,
        ),
        (
            "logseq link",
            "banner:: [[półka.png]]\n\n- blok\n",
            "",
            "półka.png",
            0.5,
        ),
        ("none", "# Tytuł\n", "", "", 0.5),
        (
            "block property is no page icon",
            "- blok\n  icon:: 🚀\n",
            "",
            "",
            0.5,
        ),
        ("list icon", "---\nicon: [a, b]\n---\n", "", "", 0.5),
    ];
    for &(name, content, icon, cover, position) in rows {
        let look = page_look(
            &parse_note(
                "Strona.md",
                content,
                &VaultConfig::default(),
                &TimeZone::UTC,
            )
            .properties,
        );
        assert_eq!(look.icon.name, icon, "{name}");
        assert_eq!(look.cover.target, cover, "{name}");
        assert_eq!(look.cover.position, position, "{name}");
    }
}
