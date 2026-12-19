use brulion_markdown::{
    BlockDocument, BlockKind, VaultConfig, XEmbedRun, XEmbedSourceKind, is_x_post_url, parse_note,
    parse_x_embed, parse_x_embed_html, parse_x_embed_markdown_image, parse_x_post_url,
};
use jiff::tz::TimeZone;

const SAMPLE_X_EMBED: &str = r#"<blockquote class="twitter-tweet" data-theme="dark"><p lang="en" dir="ltr">RCO (Riemannian Constrained Optimization) has been accepted to ICLR 2027.

Want to see how we do state-of-the-art expert pruning and mixed-precision quantization for our GSQ-RCO models? https://t.co/SzGuBPL485</p>&mdash; Michael Helcig (@mhelcig) <a href="https://x.com/mhelcig/status/2134274180698808668?ref_src=twsrc%5Etfw">December 19, 2026</a></blockquote>
<script async src="https://platform.x.com/widgets.js" charset="utf-8"></script>"#;

#[test]
fn parses_official_x_embed_snippet_with_internal_blank_line_as_one_block() {
    let note_src = format!("# Notes\n\n{SAMPLE_X_EMBED}\n\nFollow-up paragraph.\n");
    let parsed = parse_note(
        "Notes.md",
        &note_src,
        &VaultConfig::default(),
        &TimeZone::UTC,
    );
    let kinds: Vec<BlockKind> = parsed.blocks.iter().map(|b| b.kind).collect();
    assert_eq!(
        kinds,
        vec![BlockKind::Heading, BlockKind::Html, BlockKind::Paragraph]
    );

    let html_block = &parsed.blocks[1];
    assert_eq!(html_block.text.as_str(), SAMPLE_X_EMBED);

    // BlockDocument preserves the whole X embed as one atomic block and byte-identical text.
    let doc = BlockDocument::new(&note_src);
    assert_eq!(doc.count(), 3);
    assert_eq!(doc.at(1).kind, BlockKind::Html);
    assert_eq!(doc.at(1).body, SAMPLE_X_EMBED);
    assert_eq!(doc.text(), note_src);

    let embed = parse_x_embed(&html_block.text).expect("must parse sample X embed");
    assert_eq!(embed.source_kind, XEmbedSourceKind::Html);
    assert_eq!(embed.status_id, "2134274180698808668");
    assert_eq!(
        embed.url,
        "https://x.com/mhelcig/status/2134274180698808668"
    );
    assert_eq!(embed.author_name.as_deref(), Some("Michael Helcig"));
    assert_eq!(embed.author_handle.as_deref(), Some("mhelcig"));
    assert_eq!(embed.date_label.as_deref(), Some("December 19, 2026"));
    assert_eq!(embed.lang.as_deref(), Some("en"));
    assert_eq!(embed.dir.as_deref(), Some("ltr"));
    assert_eq!(embed.theme_hint.as_deref(), Some("dark"));
    assert!(!embed.hide_thread);
    assert!(!embed.hide_cards);
    assert_eq!(embed.paragraphs.len(), 2);
    assert_eq!(
        embed.paragraphs[0],
        vec![XEmbedRun::Text(
            "RCO (Riemannian Constrained Optimization) has been accepted to ICLR 2027.".to_owned()
        )]
    );
    assert_eq!(
        embed.paragraphs[1],
        vec![
            XEmbedRun::Text(
                "Want to see how we do state-of-the-art expert pruning and mixed-precision quantization for our GSQ-RCO models? "
                    .to_owned()
            ),
            XEmbedRun::Link {
                label: "https://t.co/SzGuBPL485".to_owned(),
                href: "https://t.co/SzGuBPL485".to_owned(),
            },
        ]
    );
}

#[test]
fn folds_widgets_script_after_single_blank_line_and_rejects_untrusted_scripts() {
    let with_blank = r#"<blockquote class="twitter-tweet"><p>Hello</p>&mdash; Jan (@jan) <a href="https://twitter.com/jan/status/42">May 1, 2026</a></blockquote>

<script async src="https://platform.twitter.com/widgets.js" charset="utf-8"></script>"#;
    let parsed = parse_note("A.md", with_blank, &VaultConfig::default(), &TimeZone::UTC);
    assert_eq!(parsed.blocks.len(), 1);
    assert_eq!(parsed.blocks[0].kind, BlockKind::Html);
    assert!(parse_x_embed_html(&parsed.blocks[0].text).is_some());

    // Untrusted script right after blockquote is NOT folded in.
    let hostile = r#"<blockquote class="twitter-tweet"><p>Hello</p>&mdash; Jan (@jan) <a href="https://x.com/jan/status/42">May 1, 2026</a></blockquote>
<script>alert(1)</script>"#;
    let parsed_hostile = parse_note("B.md", hostile, &VaultConfig::default(), &TimeZone::UTC);
    assert_eq!(parsed_hostile.blocks.len(), 2);
    assert!(parse_x_embed_html(hostile).is_none());
}

#[test]
fn unclosed_twitter_blockquote_does_not_swallow_following_paragraphs() {
    let unclosed = r#"<blockquote class="twitter-tweet"><p>Half pasted

Normal paragraph after blank line."#;
    let parsed = parse_note("U.md", unclosed, &VaultConfig::default(), &TimeZone::UTC);
    assert_eq!(parsed.blocks.len(), 2);
    assert_eq!(parsed.blocks[0].kind, BlockKind::Html);
    assert_eq!(parsed.blocks[1].kind, BlockKind::Paragraph);
    assert_eq!(
        parsed.blocks[1].text.as_str(),
        "Normal paragraph after blank line."
    );
}

#[test]
fn decodes_entities_breaks_safe_links_and_strips_dangerous_tags() {
    let html = r#"<blockquote class="twitter-tweet" data-conversation="none" data-cards="hidden" data-lang="pl"><p lang="pl" dir="rtl">Zażółć &amp; &lt;gęślą&gt; &#x1F680;<br />Link: <a href="https://example.com/a?x=1&amp;y=2">opis &quot;test&quot;</a> i <a href="javascript:alert(1)">zły</a><script>evil()</script></p>&mdash; Dr. Jan (AI Lab) (@jan_ai) <a href="https://mobile.x.com/jan_ai/statuses/9876543210/photo/1">19 gru 2026</a></blockquote>"#;
    let embed = parse_x_embed_html(html).expect("must parse");
    assert_eq!(embed.author_name.as_deref(), Some("Dr. Jan (AI Lab)"));
    assert_eq!(embed.author_handle.as_deref(), Some("jan_ai"));
    assert_eq!(embed.status_id, "9876543210");
    assert_eq!(embed.url, "https://x.com/jan_ai/status/9876543210");
    assert_eq!(embed.lang.as_deref(), Some("pl"));
    assert_eq!(embed.dir.as_deref(), Some("rtl"));
    assert!(embed.hide_thread);
    assert!(embed.hide_cards);
    assert_eq!(
        embed.paragraphs,
        vec![vec![
            XEmbedRun::Text("Zażółć & <gęślą> 🚀".to_owned()),
            XEmbedRun::Break,
            XEmbedRun::Text("Link: ".to_owned()),
            XEmbedRun::Link {
                label: "opis \"test\"".to_owned(),
                href: "https://example.com/a?x=1&y=2".to_owned(),
            },
            XEmbedRun::Text(" i zły".to_owned()),
        ]]
    );
}

#[test]
fn rejects_non_x_hosts_and_plain_blockquotes() {
    assert!(
        parse_x_embed_html(
            r#"<blockquote class="twitter-tweet"><p>Hi</p><a href="https://evil.example/u/status/123">Dec 19</a></blockquote>"#
        )
        .is_none()
    );
    assert!(
        parse_x_embed_html(
            r#"<blockquote><p>Regular quote</p><a href="https://x.com/u/status/123">Dec 19</a></blockquote>"#
        )
        .is_none()
    );
}

#[test]
fn parses_obsidian_markdown_and_wiki_x_embeds() {
    let a = parse_x_embed_markdown_image("![](https://x.com/mhelcig/status/2134274180698808668)")
        .expect("md image");
    assert_eq!(a.source_kind, XEmbedSourceKind::MarkdownImage);
    assert_eq!(a.status_id, "2134274180698808668");
    assert_eq!(a.author_handle.as_deref(), Some("mhelcig"));
    assert_eq!(a.caption, None);

    let b = parse_x_embed_markdown_image(
        "![ICLR 2027 RCO](https://twitter.com/mhelcig/status/2134274180698808668?s=20)",
    )
    .expect("md image with caption");
    assert_eq!(b.caption.as_deref(), Some("ICLR 2027 RCO"));
    assert_eq!(b.url, "https://x.com/mhelcig/status/2134274180698808668");

    let c = parse_x_embed_markdown_image("![](<https://x.com/i/web/status/555666777>)")
        .expect("angle-bracket url");
    assert_eq!(c.status_id, "555666777");
    assert_eq!(c.author_handle, None);
    assert_eq!(c.url, "https://x.com/i/status/555666777");

    let d = parse_x_embed_markdown_image(
        "![[https://x.com/mhelcig/status/2134274180698808668|Wpis o kwantyzacji]]",
    )
    .expect("wiki embed");
    assert_eq!(d.caption.as_deref(), Some("Wpis o kwantyzacji"));

    // Non-status X URLs and regular web pictures must NOT match.
    assert!(parse_x_embed_markdown_image("![](https://x.com/logo.png)").is_none());
    assert!(parse_x_embed_markdown_image("![](https://x.com/mhelcig)").is_none());
    assert!(parse_x_embed_markdown_image("![](https://pbs.twimg.com/media/abc.jpg)").is_none());
    assert!(!is_x_post_url("https://x.com/mhelcig"));
    assert!(parse_x_post_url("https://user@x.com/mhelcig/status/123").is_none());
}

#[test]
fn outline_list_item_keeps_indented_x_embed_as_single_block() {
    let outline = "- <blockquote class=\"twitter-tweet\"><p lang=\"en\">First line.\n\n  Second line.</p>&mdash; Michael (@mhelcig) <a href=\"https://x.com/mhelcig/status/2134274180698808668\">December 19, 2026</a></blockquote>\n  <script async src=\"https://platform.x.com/widgets.js\" charset=\"utf-8\"></script>\n- Next bullet\n";
    let parsed = parse_note("Day.md", outline, &VaultConfig::default(), &TimeZone::UTC);
    assert_eq!(parsed.blocks.len(), 2);
    assert_eq!(parsed.blocks[0].kind, BlockKind::ListItem);
    let embed = parse_x_embed(&parsed.blocks[0].text).expect("list item embed");
    assert_eq!(embed.status_id, "2134274180698808668");
    assert_eq!(embed.paragraphs.len(), 2);
}

#[test]
fn parses_twitter_video_mirror_hosts_protocol_relative_script_and_multiple_paragraphs() {
    for host in ["fxtwitter.com", "vxtwitter.com", "fixupx.com"] {
        let url = format!("https://{host}/lukasz_zolc/status/1234567890123456789/video/1?s=20");
        let parsed = parse_x_post_url(&url).unwrap_or_else(|| panic!("host {host} must parse"));
        assert_eq!(parsed.status_id, "1234567890123456789");
        assert_eq!(parsed.handle.as_deref(), Some("lukasz_zolc"));
        assert_eq!(
            parsed.canonical_url,
            "https://x.com/lukasz_zolc/status/1234567890123456789"
        );
    }

    // Reject angle brackets on raw URL, ports, credentials, >25-digit IDs, and disallowed subpaths.
    assert!(parse_x_post_url("<https://x.com/jan/status/42>").is_none());
    assert!(parse_x_post_url("https://x.com:443/jan/status/42").is_none());
    assert!(parse_x_post_url("https://user:pass@x.com/jan/status/42").is_none());
    assert!(parse_x_post_url("https://x.com/jan/status/12345678901234567890123456").is_none());
    assert!(parse_x_post_url("https://x.com/jan/status/42/evil.png").is_none());

    let html = concat!(
        r#"<blockquote class="twitter-video" data-lang="pl" data-cards="hidden" data-conversation="none">"#,
        r#"<p dir="rtl">Zażółć gęślą jaźń &laquo;ąćęłńóśźż&raquo; &middot; &copy; 2026</p>"#,
        r#"<p>Drugi akapit z <a href="https://example.com/a">linkiem</a>.</p>"#,
        r#"&mdash; Łukasz Żółć (@lukasz_zolc) <a href="https://vxtwitter.com/lukasz_zolc/status/777888999/video/1">19 grudnia 2026</a></blockquote>"#,
        "\n",
        r#"<script async src="//platform.twitter.com/widgets.js" charset="utf-8"></script>"#,
    );
    let embed = parse_x_embed_html(html).expect("twitter-video with protocol-relative widgets.js");
    assert_eq!(embed.status_id, "777888999");
    assert_eq!(embed.url, "https://x.com/lukasz_zolc/status/777888999");
    assert_eq!(embed.author_name.as_deref(), Some("Łukasz Żółć"));
    assert_eq!(embed.author_handle.as_deref(), Some("lukasz_zolc"));
    assert_eq!(embed.lang.as_deref(), Some("pl"));
    assert_eq!(embed.dir.as_deref(), Some("rtl"));
    assert!(embed.hide_cards);
    assert!(embed.hide_thread);
    assert_eq!(embed.paragraphs.len(), 2);
    assert_eq!(
        embed.paragraphs[0],
        vec![XEmbedRun::Text(
            "Zażółć gęślą jaźń «ąćęłńóśźż» · © 2026".to_owned()
        )]
    );
}

#[test]
fn handles_wikipedia_autolinks_single_newlines_standalone_handle_bare_url_date_and_malformed_entities()
 {
    let html = concat!(
        r#"<blockquote class="twitter-tweet"><p>Linia 1: https://en.wikipedia.org/wiki/Rust_(programming_language)."#,
        "\n",
        r#"Błędne encje: &#xD800; &#x110000; &#0; ąćęłńóśźż (https://example.com/path[1]).</p>"#,
        r#"&mdash; @jan_dev <a href="https://fixupx.com/jan_dev/status/999">https://x.com/jan_dev/status/999</a></blockquote>"#,
    );
    let embed = parse_x_embed_html(html).expect("must parse");
    assert_eq!(embed.author_name, None);
    assert_eq!(embed.author_handle.as_deref(), Some("jan_dev"));
    assert_eq!(embed.date_label, None);
    assert_eq!(
        embed.paragraphs,
        vec![vec![
            XEmbedRun::Text("Linia 1: ".to_owned()),
            XEmbedRun::Link {
                label: "https://en.wikipedia.org/wiki/Rust_(programming_language)".to_owned(),
                href: "https://en.wikipedia.org/wiki/Rust_(programming_language)".to_owned(),
            },
            XEmbedRun::Text(".".to_owned()),
            XEmbedRun::Break,
            XEmbedRun::Text("Błędne encje: &#xD800; &#x110000; &#0; ąćęłńóśźż (".to_owned()),
            XEmbedRun::Link {
                label: "https://example.com/path[1]".to_owned(),
                href: "https://example.com/path[1]".to_owned(),
            },
            XEmbedRun::Text(").".to_owned()),
        ]]
    );

    // Obsidian image with |400 sizing + quoted title
    let sized = parse_x_embed_markdown_image(
        r#"![Wpis o żółwiu|400](https://fxtwitter.com/lukasz/status/123456 "Tytuł ąćęłńóśźż")"#,
    )
    .expect("sized md image with title");
    assert_eq!(sized.caption.as_deref(), Some("Wpis o żółwiu"));
    assert_eq!(sized.url, "https://x.com/lukasz/status/123456");

    let size_only =
        parse_x_embed_markdown_image("![400x300](https://vxtwitter.com/lukasz/status/123456)")
            .expect("size-only md image");
    assert_eq!(size_only.caption, None);
}
