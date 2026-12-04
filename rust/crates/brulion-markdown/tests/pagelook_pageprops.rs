use jiff::tz::TimeZone;
// tests/core/markdown/tst_markdown_pagelook.cpp — propertyRoundTrips (+ _data): setting and
// removing the icon and the cover through the property edits changes only their lines.
// (The other functions of the C++ file are in tests/pagelook.rs and tests/pagelook_parse.rs;
// renderedLinkIcons waits for the InlineRenderer.)

use brulion_markdown::{
    PageLook, PropertyEditStatus, PropertyType, Value, VaultConfig, cover_position_value,
    page_cover_value, page_icon_value, page_look, parse_note, read_page_properties,
    remove_page_property, set_page_property,
};

fn look_of(content: &str) -> PageLook {
    page_look(
        &parse_note(
            "Strona.md",
            content,
            &VaultConfig::default(),
            &TimeZone::UTC,
        )
        .properties,
    )
}

/// The lines of `a` and `b` that differ (both split at '\n', the line endings kept); -1 when they
/// have different numbers of lines.
fn changed_lines(a: &str, b: &str) -> i64 {
    let x: Vec<&str> = a.split('\n').collect();
    let y: Vec<&str> = b.split('\n').collect();
    if x.len() != y.len() {
        return -1;
    }
    x.iter().zip(&y).filter(|(p, q)| p != q).count() as i64
}

#[test]
fn property_round_trips() {
    let rows: &[(&str, &str, &str, &str, &str)] = &[
        (
            "new yaml icon",
            "---\ntags: [dom]\n# komentarz\n---\nZażółć gęślą jaźń\r\n",
            "icon",
            "🚀",
            "---\ntags: [dom]\n# komentarz\nicon: 🚀\n---\nZażółć gęślą jaźń\r\n",
        ),
        (
            "replace icon",
            "---\nicon: 🌳  # drzewo\nb: 2\n---\n",
            "icon",
            "LiBookOpen",
            "---\nicon: LiBookOpen  # drzewo\nb: 2\n---\n",
        ),
        (
            "cover is quoted",
            "---\na: 1\n---\n",
            "banner",
            "![[assets/góry.jpg]]",
            "---\na: 1\nbanner: \"![[assets/góry.jpg]]\"\n---\n",
        ),
        (
            "web cover",
            "---\na: 1\n---\n",
            "banner",
            "https://example.com/a.jpg",
            "---\na: 1\nbanner: https://example.com/a.jpg\n---\n",
        ),
        (
            "no frontmatter",
            "# Tytuł\r\n\r\nTekst\r\n",
            "icon",
            "📚",
            "---\r\nicon: 📚\r\n---\r\n# Tytuł\r\n\r\nTekst\r\n",
        ),
        (
            "logseq",
            "tags:: dom\n\n- blok\n",
            "icon",
            "📚",
            "tags:: dom\nicon:: 📚\n\n- blok\n",
        ),
        (
            "logseq replace",
            "icon:: 🌳\ntags:: dom\n\n- blok\n",
            "icon",
            "🚀",
            "icon:: 🚀\ntags:: dom\n\n- blok\n",
        ),
        (
            "logseq cover",
            "tags:: dom\n\n- blok\n",
            "banner",
            "![[assets/a.png]]",
            "tags:: dom\nbanner:: ![[assets/a.png]]\n\n- blok\n",
        ),
        (
            "position",
            "---\nbanner: \"![[a.png]]\"\n---\n",
            "banner_y",
            "0.25",
            "---\nbanner: \"![[a.png]]\"\nbanner_y: 0.25\n---\n",
        ),
    ];
    for &(row, content, key, value, expected) in rows {
        let props = read_page_properties(content);
        let mut source = props.add_target();
        for p in &props.items {
            if p.key.eq_ignore_ascii_case(key) {
                source = p.source;
            }
        }
        let (kind, v) = if key == "banner_y" {
            (
                PropertyType::Number,
                Value::Double(value.parse().expect("a number")),
            )
        } else {
            (PropertyType::Text, Value::String(value.into()))
        };
        let set = set_page_property(content, source, key, &v, kind);
        assert_eq!(set.content, expected, "row {row}");
        // It reads back as the look written.
        let look = look_of(&set.content);
        match key {
            "icon" => assert_eq!(page_icon_value(&look.icon), value, "row {row}"),
            "banner" => assert_eq!(page_cover_value(&look.cover), value, "row {row}"),
            _ => assert_eq!(
                cover_position_value(look.cover.position),
                value,
                "row {row}"
            ),
        }
        // Removing it again: the file as it was when the key was new; else one line changed.
        let removed = remove_page_property(&set.content, source, key);
        assert_eq!(removed.status, PropertyEditStatus::Changed, "row {row}");
        if read_page_properties(content).find(source, key).is_none() {
            assert_eq!(removed.content, content, "row {row}");
        } else {
            assert_eq!(changed_lines(content, &set.content), 1, "row {row}");
        }
    }
}
