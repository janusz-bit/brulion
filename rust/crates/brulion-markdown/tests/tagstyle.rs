// tests/core/markdown/tst_markdown_tagstyle.cpp — every function: styleOf, theStyleAsDeclared.
//
// tag_style_of: the style a block gets from its tags (an extension's brulion.app.tagStyle,
// docs/EXTENSIONS.md "Styles of blocks by tag") — the first tag that has one, itself or a parent
// (`#projekt/dom` by `projekt`), in any case; never for code, the frontmatter, HTML or a rule.

use brulion_markdown::{BlockKind, TagStyle, TagStyles, tag_style_of};

#[test]
fn style_of() {
    let item = BlockKind::ListItem;
    let rows: &[(&str, BlockKind, &str, &str)] = &[
        ("its tag", item, "Zapłacić czynsz #pilne", "danger"),
        ("any case", item, "Zapłacić #PILNE", "danger"),
        (
            "the first tag that has one",
            item,
            "#dom #projekt",
            "#12ab34",
        ),
        ("a parent tag", item, "Remont #projekt/kuchnia", "#12ab34"),
        ("its own over the parent's", item, "#ważne/dziś", "info"),
        ("a Polish parent", item, "#ważne/jutro", "warning"),
        ("no styled tag", item, "Zwykły blok #dom", ""),
        ("no tag", item, "Bez tagów", ""),
        ("in a code span: no tag", item, "`#pilne` w kodzie", ""),
        ("a heading", BlockKind::Heading, "Plan #pilne", "danger"),
        (
            "a paragraph",
            BlockKind::Paragraph,
            "Akapit #pilne",
            "danger",
        ),
        ("code", BlockKind::Code, "#pilne", ""),
        (
            "the frontmatter",
            BlockKind::Frontmatter,
            "tags: #pilne",
            "",
        ),
        ("HTML", BlockKind::Html, "<b>#pilne</b>", ""),
        ("a rule", BlockKind::Rule, "---", ""),
    ];
    let styles: TagStyles = [
        ("pilne", TagStyle::new("danger", true, true)),
        ("projekt", TagStyle::new("#12ab34", false, true)),
        ("ważne", TagStyle::new("warning", true, false)),
        ("ważne/dziś", TagStyle::new("info", true, true)),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    for &(row, kind, text, tint) in rows {
        let style = tag_style_of(kind, text, &styles);
        assert_eq!(style.map(|s| s.tint).unwrap_or_default(), tint, "{row}");
    }
}

#[test]
fn the_style_as_declared() {
    let styles: TagStyles = [("projekt".to_string(), TagStyle::new("#12ab34", false, true))].into();
    assert_eq!(
        tag_style_of(BlockKind::ListItem, "#projekt", &styles),
        Some(TagStyle::new("#12ab34", false, true))
    );
    assert_eq!(
        tag_style_of(BlockKind::ListItem, "#projekt", &TagStyles::new()),
        None
    );
}
