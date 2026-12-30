use brulion_markdown::{
    BlockDocument, BlockKind, SocialEmbedProvider, SocialEmbedRun, SocialEmbedSourceKind,
    VaultConfig, is_bluesky_embed_blockquote_open, is_bluesky_embed_script_line, is_bluesky_url,
    is_codepen_url, is_figma_url, is_reddit_embed_blockquote_open, is_reddit_embed_script_line,
    is_reddit_url, is_social_embed_url, parse_bluesky_url, parse_codepen_url, parse_figma_url,
    parse_note, parse_reddit_url, parse_social_embed, parse_social_embed_html,
    parse_social_embed_markdown_image, parse_social_embed_url,
};
use jiff::tz::TimeZone;

const SAMPLE_BLUESKY_EMBED: &str = r#"<blockquote class="bluesky-embed" data-bluesky-uri="at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l" data-bluesky-cid="bafyreih123"><p lang="pl">Zażółć gęślą jaźń!

Drugi akapit o ąćęłńóśźżĄĆĘŁŃÓŚŹŻ.</p>&mdash; Łukasz Żółć (<a href="https://bsky.app/profile/did:plc:z72i7hdynmk6r22z27h6tvur">@lukasz.bsky.social</a>) <a href="https://bsky.app/profile/lukasz.bsky.social/post/3l6oveex3ii2l?ref_src=embed">19 gru 2026</a></blockquote>
<script async src="https://embed.bsky.app/static/embed.js" charset="utf-8"></script>"#;

const SAMPLE_REDDIT_EMBED: &str = r#"<blockquote class="reddit-embed-bq" style="height:500px" data-embed-height="500"><a href="https://www.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/">Wydanie Rust 2024

z polskimi znakami ąćęłńóśźż</a><br> by<a href="https://www.reddit.com/user/jan_kowalski/">u/jan_kowalski</a> in<a href="https://www.reddit.com/r/rust/">rust</a></blockquote>
<script async="" src="https://embed.reddit.com/widgets.js" charset="UTF-8"></script>"#;

#[test]
fn folds_bluesky_and_reddit_blockquotes_with_blank_lines_and_companion_scripts_atomically() {
    let note_src = format!(
        "# Notes\n\n{SAMPLE_BLUESKY_EMBED}\n\n{SAMPLE_REDDIT_EMBED}\n\nFollow-up paragraph.\n"
    );
    let parsed = parse_note(
        "Notes.md",
        &note_src,
        &VaultConfig::default(),
        &TimeZone::UTC,
    );
    let kinds: Vec<BlockKind> = parsed.blocks.iter().map(|b| b.kind).collect();
    assert_eq!(
        kinds,
        vec![
            BlockKind::Heading,
            BlockKind::Html,
            BlockKind::Html,
            BlockKind::Paragraph
        ]
    );
    assert_eq!(parsed.blocks[1].text.as_str(), SAMPLE_BLUESKY_EMBED);
    assert_eq!(parsed.blocks[2].text.as_str(), SAMPLE_REDDIT_EMBED);

    let doc = BlockDocument::new(&note_src);
    assert_eq!(doc.count(), 4);
    assert_eq!(doc.at(1).kind, BlockKind::Html);
    assert_eq!(doc.at(1).body, SAMPLE_BLUESKY_EMBED);
    assert_eq!(doc.at(2).kind, BlockKind::Html);
    assert_eq!(doc.at(2).body, SAMPLE_REDDIT_EMBED);
    assert_eq!(doc.text(), note_src);

    let bsky = parse_social_embed(&parsed.blocks[1].text).expect("bluesky blockquote");
    assert_eq!(bsky.provider, SocialEmbedProvider::Bluesky);
    assert_eq!(bsky.source_kind, SocialEmbedSourceKind::Html);
    assert_eq!(bsky.item_id, "lukasz.bsky.social/3l6oveex3ii2l");
    assert_eq!(
        bsky.url,
        "https://bsky.app/profile/lukasz.bsky.social/post/3l6oveex3ii2l"
    );
    assert_eq!(
        bsky.embed_url,
        "https://embed.bsky.app/embed/did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l"
    );
    assert_eq!(bsky.author_name.as_deref(), Some("Łukasz Żółć"));
    assert_eq!(bsky.author_handle.as_deref(), Some("lukasz.bsky.social"));
    assert_eq!(bsky.date_label.as_deref(), Some("19 gru 2026"));
    assert_eq!(bsky.lang.as_deref(), Some("pl"));
    assert_eq!(bsky.paragraphs.len(), 2);
    assert_eq!(
        bsky.paragraphs[0],
        vec![SocialEmbedRun::Text("Zażółć gęślą jaźń!".to_owned())]
    );
    assert_eq!(
        bsky.paragraphs[1],
        vec![SocialEmbedRun::Text(
            "Drugi akapit o ąćęłńóśźżĄĆĘŁŃÓŚŹŻ.".to_owned()
        )]
    );

    let reddit = parse_social_embed(&parsed.blocks[2].text).expect("reddit blockquote");
    assert_eq!(reddit.provider, SocialEmbedProvider::Reddit);
    assert_eq!(reddit.source_kind, SocialEmbedSourceKind::Html);
    assert_eq!(reddit.resource_kind, "post");
    assert_eq!(reddit.item_id, "r/rust/comments/1abc2de");
    assert_eq!(
        reddit.url,
        "https://www.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/"
    );
    assert_eq!(
        reddit.embed_url,
        "https://embed.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/"
    );
    assert_eq!(
        reddit.title.as_deref(),
        Some("Wydanie Rust 2024 z polskimi znakami ąćęłńóśźż")
    );
    assert_eq!(reddit.author_handle.as_deref(), Some("jan_kowalski"));
    assert_eq!(reddit.community.as_deref(), Some("r/rust"));
}

#[test]
fn blockquote_folding_handles_same_line_blank_line_unclosed_and_cross_provider_scripts() {
    // Same-line companion script stays with the blockquote and does NOT swallow a following script.
    let same_line = concat!(
        r#"<blockquote class="bluesky-embed" data-bluesky-uri="at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l"><p>Hi</p></blockquote><script async src="https://embed.bsky.app/static/embed.js"></script>"#,
        "\n",
        r#"<script async src="https://embed.bsky.app/static/embed.js"></script>"#,
    );
    let parsed_same = parse_note("S.md", same_line, &VaultConfig::default(), &TimeZone::UTC);
    assert_eq!(parsed_same.blocks.len(), 2);
    assert!(parse_social_embed_html(&parsed_same.blocks[0].text).is_some());

    // Single blank line before companion script folds atomically.
    let blank_before_script = concat!(
        r#"<blockquote class="reddit-embed-bq"><a href="https://www.reddit.com/r/rust/comments/1abc2de/">Rust</a></blockquote>"#,
        "\n\n",
        r#"<script async src="//embed.reddit.com/widgets.js" charset="utf-8"></script>"#,
    );
    let parsed_blank = parse_note(
        "R.md",
        blank_before_script,
        &VaultConfig::default(),
        &TimeZone::UTC,
    );
    assert_eq!(parsed_blank.blocks.len(), 1);
    assert_eq!(parsed_blank.blocks[0].kind, BlockKind::Html);
    assert!(parse_social_embed_html(&parsed_blank.blocks[0].text).is_some());

    // Cross-provider script (Reddit script right after Bluesky blockquote) is NOT folded and fails parse.
    let cross_provider = concat!(
        r#"<blockquote class="bluesky-embed" data-bluesky-uri="at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l"><p>Hi</p></blockquote>"#,
        "\n",
        r#"<script async src="https://embed.reddit.com/widgets.js"></script>"#,
    );
    let parsed_cross = parse_note(
        "C.md",
        cross_provider,
        &VaultConfig::default(),
        &TimeZone::UTC,
    );
    assert_eq!(parsed_cross.blocks.len(), 2);
    assert!(parse_social_embed_html(cross_provider).is_none());

    // Untrusted script is NOT folded and fails parse.
    let untrusted = concat!(
        r#"<blockquote class="reddit-embed-bq"><a href="https://www.reddit.com/r/rust/comments/1abc2de/">Rust</a></blockquote>"#,
        "\n",
        r#"<script>alert(1)</script>"#,
    );
    let parsed_untrusted = parse_note("X.md", untrusted, &VaultConfig::default(), &TimeZone::UTC);
    assert_eq!(parsed_untrusted.blocks.len(), 2);
    assert!(parse_social_embed_html(untrusted).is_none());

    // Unclosed Bluesky / Reddit blockquotes do NOT swallow following paragraphs.
    for unclosed in [
        "<blockquote class=\"bluesky-embed\"><p>Half pasted\n\nNormal paragraph.",
        "<blockquote class=\"reddit-embed-bq\"><a href=\"https://www.reddit.com/r/rust/comments/1abc2de/\">Half\n\nNormal paragraph.",
    ] {
        let parsed = parse_note("U.md", unclosed, &VaultConfig::default(), &TimeZone::UTC);
        assert_eq!(parsed.blocks.len(), 2);
        assert_eq!(parsed.blocks[0].kind, BlockKind::Html);
        assert_eq!(parsed.blocks[1].kind, BlockKind::Paragraph);
        assert_eq!(parsed.blocks[1].text.as_str(), "Normal paragraph.");
    }

    // Structure helpers sanity checks.
    assert!(is_bluesky_embed_blockquote_open(
        r#"   <blockquote class="bluesky-embed">"#
    ));
    assert!(is_reddit_embed_blockquote_open(
        r#"  <blockquote class="foo reddit-embed-bq">"#
    ));
    assert!(is_bluesky_embed_script_line(
        r#"<script async src="https://embed.bsky.app/static/embed.js" charset="utf-8"></script>"#
    ));
    assert!(is_bluesky_embed_script_line(
        r#"<script src="//embed.bsky.app/static/embed.js"></script>"#
    ));
    assert!(is_reddit_embed_script_line(
        r#"<script async="" src="https://embed.reddit.com/widgets.js" charset="UTF-8"></script>"#
    ));
    assert!(!is_bluesky_embed_script_line(
        r#"<script src="https://embed.bsky.app/static/embed.js" src="https://evil.example/x.js"></script>"#
    ));
    assert!(!is_reddit_embed_script_line(
        r#"<script src="https://embed.reddit.com/widgets.js">alert(1)</script>"#
    ));
}

#[test]
fn parses_bluesky_urls_markdown_iframe_and_blockquote_variants() {
    let by_handle =
        parse_bluesky_url("https://www.bsky.app/profile/Jay.Bsky.Team/post/3l6oveex3ii2l?ref=1#x")
            .expect("handle url");
    assert_eq!(by_handle.provider, SocialEmbedProvider::Bluesky);
    assert_eq!(by_handle.item_id, "jay.bsky.team/3l6oveex3ii2l");
    assert_eq!(by_handle.author_handle.as_deref(), Some("jay.bsky.team"));
    assert_eq!(
        by_handle.canonical_url,
        "https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l"
    );
    assert_eq!(
        by_handle.embed_url,
        "https://embed.bsky.app/embed/jay.bsky.team/app.bsky.feed.post/3l6oveex3ii2l"
    );

    let by_did = parse_bluesky_url(
        "https://bsky.app/profile/did:plc:z72i7hdynmk6r22z27h6tvur/post/3l6oveex3ii2l",
    )
    .expect("did:plc url");
    assert_eq!(by_did.author_handle, None);
    assert_eq!(
        by_did.embed_url,
        "https://embed.bsky.app/embed/did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l"
    );

    let by_did_web =
        parse_bluesky_url("https://bsky.app/profile/did:web:jan.example.pl/post/3l6oveex3ii2l")
            .expect("did:web url");
    assert_eq!(by_did_web.author_handle, None);

    let by_embed = parse_bluesky_url(
        "https://embed.bsky.app/embed/did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l",
    )
    .expect("embed.bsky.app url");
    assert_eq!(by_embed.canonical_url, by_did.canonical_url);
    assert_eq!(by_embed.embed_url, by_did.embed_url);

    // Obsidian Markdown & wiki embeds with Polish UTF-8 and size suffixes.
    let md = parse_social_embed_markdown_image(
        r#"![Wpis o żółwiu ąćęłńóśźż|480](https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l "Tytuł")"#,
    )
    .expect("md bluesky");
    assert_eq!(md.provider, SocialEmbedProvider::Bluesky);
    assert_eq!(md.source_kind, SocialEmbedSourceKind::MarkdownImage);
    assert_eq!(md.caption.as_deref(), Some("Wpis o żółwiu ąćęłńóśźż"));

    let wiki = parse_social_embed_markdown_image(
        "![[https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l|Komentarz ĄĆĘŁŃÓŚŹŻ]]",
    )
    .expect("wiki bluesky");
    assert_eq!(wiki.caption.as_deref(), Some("Komentarz ĄĆĘŁŃÓŚŹŻ"));

    let size_only = parse_social_embed_markdown_image(
        "![[https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l|500x300]]",
    )
    .expect("size-only wiki bluesky");
    assert_eq!(size_only.caption, None);

    // Minimal blockquote with only `data-bluesky-uri` and stripped `<script>`/`<style>` in body & tail.
    let sanitized = parse_social_embed_html(concat!(
        r#"<blockquote class="bluesky-embed" data-bluesky-uri="at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l">"#,
        r#"<p lang="pl" dir="rtl">Zażółć &amp; &lt;gęślą&gt;<br/>Link: <a href="https://example.com/a?x=1&amp;y=2">opis</a> i <a href="javascript:alert(1)">zły</a><script>evil_body()</script><style>body{display:none}</style></p>"#,
        r#"&mdash; Dr. Jan (Lab) <script>evil_tail()</script>(<a href="https://bsky.app/profile/jan.example.pl">@jan.example.pl</a>) <a href="https://bsky.app/profile/jan.example.pl/post/3l6oveex3ii2l">19 gru 2026</a></blockquote>"#,
    ))
    .expect("sanitized bluesky blockquote");
    assert_eq!(sanitized.author_name.as_deref(), Some("Dr. Jan (Lab)"));
    assert_eq!(sanitized.author_handle.as_deref(), Some("jan.example.pl"));
    assert_eq!(sanitized.lang.as_deref(), Some("pl"));
    assert_eq!(sanitized.dir.as_deref(), Some("rtl"));
    assert_eq!(
        sanitized.paragraphs,
        vec![vec![
            SocialEmbedRun::Text("Zażółć & <gęślą>".to_owned()),
            SocialEmbedRun::Break,
            SocialEmbedRun::Text("Link: ".to_owned()),
            SocialEmbedRun::Link {
                label: "opis".to_owned(),
                href: "https://example.com/a?x=1&y=2".to_owned(),
            },
            SocialEmbedRun::Text(" i zły".to_owned()),
        ]]
    );

    // Direct Bluesky iframe.
    let iframe = parse_social_embed_html(
        r#"<iframe src="https://embed.bsky.app/embed/did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l" title="Wpis ąćęłńóśźż"></iframe>"#,
    )
    .expect("bluesky iframe");
    assert_eq!(iframe.provider, SocialEmbedProvider::Bluesky);
    assert_eq!(iframe.caption.as_deref(), Some("Wpis ąćęłńóśźż"));
}

#[test]
fn parses_reddit_urls_posts_comments_blockquotes_and_iframes() {
    let post = parse_reddit_url(
        "https://www.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/?utm_source=share",
    )
    .expect("reddit post");
    assert_eq!(post.provider, SocialEmbedProvider::Reddit);
    assert_eq!(post.resource_kind, "post");
    assert_eq!(post.item_id, "r/rust/comments/1abc2de");
    assert_eq!(post.community.as_deref(), Some("r/rust"));
    assert_eq!(
        post.canonical_url,
        "https://www.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/"
    );
    assert_eq!(
        post.embed_url,
        "https://embed.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/"
    );

    // `reddit.com` and `old.reddit.com` with percent-encoded Polish slug.
    let old_pl = parse_reddit_url(
        "https://old.reddit.com/r/pl/comments/9xyz8ab/za%C5%BC%C3%B3%C5%82%C4%87/",
    )
    .expect("old reddit Polish slug");
    assert_eq!(old_pl.community.as_deref(), Some("r/pl"));
    assert_eq!(
        old_pl.canonical_url,
        "https://www.reddit.com/r/pl/comments/9xyz8ab/"
    );
    assert_eq!(
        old_pl.embed_url,
        "https://embed.reddit.com/r/pl/comments/9xyz8ab/"
    );

    // Comment URL forms.
    let comment = parse_reddit_url("https://reddit.com/r/rust/comments/1abc2de/comment/k123456/")
        .expect("reddit comment");
    assert_eq!(comment.resource_kind, "comment");
    assert_eq!(comment.item_id, "r/rust/comments/1abc2de/comment/k123456");
    assert_eq!(
        comment.canonical_url,
        "https://www.reddit.com/r/rust/comments/1abc2de/comment/k123456/"
    );
    assert_eq!(
        comment.embed_url,
        "https://embed.reddit.com/r/rust/comments/1abc2de/comment/k123456/"
    );

    // Comment blockquote extracts discussion title + author + subreddit and strips `<script>`.
    let comment_bq = parse_social_embed_html(concat!(
        r#"<blockquote class="reddit-embed-bq" data-embed-height="316">"#,
        r#"<a href="https://www.reddit.com/r/rust/comments/1abc2de/comment/k123456/">Comment</a><br>"#,
        r#" by<a href="https://www.reddit.com/user/anna_nowak/">u/anna_nowak</a> from discussion<br>"#,
        r#"<a href="https://www.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/">Dyskusja ąćęłńóśźż<script>evil()</script></a><br>"#,
        r#" in<a href="https://www.reddit.com/r/rust/">rust</a>"#,
        r#"<p>Cytat z komentarza ąćęłńóśźż.</p>"#,
        r#"</blockquote><script async="" src="https://embed.reddit.com/widgets.js" charset="UTF-8"></script>"#,
    ))
    .expect("reddit comment blockquote");
    assert_eq!(comment_bq.resource_kind, "comment");
    assert_eq!(comment_bq.title.as_deref(), Some("Dyskusja ąćęłńóśźż"));
    assert_eq!(comment_bq.author_handle.as_deref(), Some("anna_nowak"));
    assert_eq!(comment_bq.community.as_deref(), Some("r/rust"));
    assert_eq!(
        comment_bq.paragraphs,
        vec![vec![SocialEmbedRun::Text(
            "Cytat z komentarza ąćęłńóśźż.".to_owned()
        )]]
    );

    // Outline list item with indented Reddit blockquote + script.
    let outline = concat!(
        "- <blockquote class=\"reddit-embed-bq\"><a href=\"https://www.reddit.com/r/rust/comments/1abc2de/rust_2024/\">Rust 2024</a></blockquote>\n",
        "  <script async src=\"https://embed.reddit.com/widgets.js\"></script>\n",
        "- Kolejny punkt\n",
    );
    let parsed_outline = parse_note("Day.md", outline, &VaultConfig::default(), &TimeZone::UTC);
    assert_eq!(parsed_outline.blocks.len(), 2);
    assert_eq!(parsed_outline.blocks[0].kind, BlockKind::ListItem);
    assert!(parse_social_embed(&parsed_outline.blocks[0].text).is_some());

    // Direct Reddit iframe.
    let iframe = parse_social_embed_html(
        r#"<iframe src="https://embed.reddit.com/r/rust/comments/1abc2de/rust_2024/" title="Wątek"></iframe>"#,
    )
    .expect("reddit iframe");
    assert_eq!(iframe.provider, SocialEmbedProvider::Reddit);
    assert_eq!(iframe.caption.as_deref(), Some("Wątek"));
}

#[test]
fn parses_codepen_urls_markdown_wiki_and_iframe_embeds() {
    for raw in [
        "https://codepen.io/jan_kowalski/pen/PoZgQWE",
        "https://www.codepen.io/jan_kowalski/embed/PoZgQWE?default-tab=html%2Cresult&theme-id=dark",
        "https://codepen.io/jan_kowalski/embed/preview/PoZgQWE",
    ] {
        let parsed = parse_codepen_url(raw).unwrap_or_else(|| panic!("must parse {raw}"));
        assert_eq!(parsed.provider, SocialEmbedProvider::CodePen);
        assert_eq!(parsed.item_id, "jan_kowalski/PoZgQWE");
        assert_eq!(parsed.resource_kind, "pen");
        assert_eq!(parsed.author_handle.as_deref(), Some("jan_kowalski"));
        assert_eq!(
            parsed.canonical_url,
            "https://codepen.io/jan_kowalski/pen/PoZgQWE"
        );
        assert_eq!(
            parsed.embed_url,
            "https://codepen.io/jan_kowalski/embed/PoZgQWE?default-tab=result"
        );
    }

    let md = parse_social_embed_markdown_image(
        "![Siatka CSS ąćęłńóśźż](<https://codepen.io/jan_kowalski/pen/PoZgQWE>)",
    )
    .expect("codepen md");
    assert_eq!(md.caption.as_deref(), Some("Siatka CSS ąćęłńóśźż"));

    let wiki = parse_social_embed_markdown_image(
        "![[https://codepen.io/jan_kowalski/embed/PoZgQWE|Animacja żółwia]]",
    )
    .expect("codepen wiki");
    assert_eq!(wiki.caption.as_deref(), Some("Animacja żółwia"));

    let iframe = parse_social_embed_html(
        r#"<iframe height="300" title="Interaktywny wykres ąćęłńóśźż" src="//codepen.io/jan_kowalski/embed/PoZgQWE?default-tab=js,result" loading="lazy" />"#,
    )
    .expect("codepen self-closing iframe");
    assert_eq!(iframe.provider, SocialEmbedProvider::CodePen);
    assert_eq!(
        iframe.caption.as_deref(),
        Some("Interaktywny wykres ąćęłńóśźż")
    );
    assert_eq!(
        iframe.embed_url,
        "https://codepen.io/jan_kowalski/embed/PoZgQWE?default-tab=result"
    );

    let generic_title = parse_social_embed_html(
        r#"<iframe title="CodePen Embed" src="https://codepen.io/jan_kowalski/embed/PoZgQWE"></iframe>"#,
    )
    .expect("generic title iframe");
    assert_eq!(generic_title.caption, None);
}

#[test]
fn parses_figma_urls_all_resource_kinds_legacy_wrapper_markdown_and_iframe() {
    for kind in ["file", "design", "board", "proto"] {
        let raw = format!(
            "https://www.figma.com/{kind}/LKQ4FJ4bTnCSjedbRpk931/Nocny-2-%C5%BC%C3%B3%C5%82w?node-id=1-2&t=tracking"
        );
        let parsed = parse_figma_url(&raw).unwrap_or_else(|| panic!("must parse {raw}"));
        assert_eq!(parsed.provider, SocialEmbedProvider::Figma);
        assert_eq!(parsed.resource_kind, kind);
        assert_eq!(parsed.item_id, format!("{kind}/LKQ4FJ4bTnCSjedbRpk931"));
        assert_eq!(
            parsed.canonical_url,
            format!("https://www.figma.com/{kind}/LKQ4FJ4bTnCSjedbRpk931?node-id=1-2")
        );
        assert_eq!(
            parsed.embed_url,
            format!(
                "https://embed.figma.com/{kind}/LKQ4FJ4bTnCSjedbRpk931?embed-host=share&node-id=1-2"
            )
        );
    }

    // Bare `figma.com`, `embed.figma.com`, and legacy `www.figma.com/embed?embed_host=share&url=...`.
    let bare = parse_figma_url("https://figma.com/design/LKQ4FJ4bTnCSjedbRpk931").expect("bare");
    assert_eq!(
        bare.embed_url,
        "https://embed.figma.com/design/LKQ4FJ4bTnCSjedbRpk931?embed-host=share"
    );

    let embed_direct = parse_figma_url(
        "https://embed.figma.com/proto/LKQ4FJ4bTnCSjedbRpk931/Prototyp?embed-host=share&node-id=12%3A34",
    )
    .expect("embed.figma.com");
    assert_eq!(
        embed_direct.canonical_url,
        "https://www.figma.com/proto/LKQ4FJ4bTnCSjedbRpk931?node-id=12%3A34"
    );
    assert_eq!(
        embed_direct.embed_url,
        "https://embed.figma.com/proto/LKQ4FJ4bTnCSjedbRpk931?embed-host=share&node-id=12%3A34"
    );

    let legacy = parse_figma_url(
        "https://www.figma.com/embed?embed_host=share&url=https%3A%2F%2Fwww.figma.com%2Fboard%2FLKQ4FJ4bTnCSjedbRpk931%2FTablica%3Fnode-id%3D0-1",
    )
    .expect("legacy figma wrapper");
    assert_eq!(legacy.resource_kind, "board");
    assert_eq!(
        legacy.canonical_url,
        "https://www.figma.com/board/LKQ4FJ4bTnCSjedbRpk931?node-id=0-1"
    );
    assert_eq!(
        legacy.embed_url,
        "https://embed.figma.com/board/LKQ4FJ4bTnCSjedbRpk931?embed-host=share&node-id=0-1"
    );

    let iframe = parse_social_embed_html(
        r#"<iframe style="border: 1px solid rgba(0, 0, 0, 0.1);" width="800" height="450" title="Makieta ąćęłńóśźż" src="https://www.figma.com/embed?embed_host=share&amp;url=https%3A%2F%2Fwww.figma.com%2Fdesign%2FLKQ4FJ4bTnCSjedbRpk931%2FNocny-2" allowfullscreen></iframe>"#,
    )
    .expect("figma iframe");
    assert_eq!(iframe.provider, SocialEmbedProvider::Figma);
    assert_eq!(iframe.caption.as_deref(), Some("Makieta ąćęłńóśźż"));
    assert_eq!(
        iframe.embed_url,
        "https://embed.figma.com/design/LKQ4FJ4bTnCSjedbRpk931?embed-host=share"
    );
}

#[test]
fn rejects_hostile_urls_spoofed_hosts_credentials_ports_and_malformed_html() {
    let rejected_urls = [
        // Userinfo credentials
        "https://user@bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l",
        "https://user:pass@www.reddit.com/r/rust/comments/1abc2de/",
        "https://user@codepen.io/jan/pen/PoZgQWE",
        "https://user:pass@www.figma.com/design/LKQ4FJ4bTnCSjedbRpk931/Nocny",
        // Non-standard and explicit ports
        "https://bsky.app:443/profile/jay.bsky.team/post/3l6oveex3ii2l",
        "https://www.reddit.com:8080/r/rust/comments/1abc2de/",
        "https://codepen.io:80/jan/pen/PoZgQWE",
        "https://www.figma.com:8443/design/LKQ4FJ4bTnCSjedbRpk931/Nocny",
        "https://embed.figma.com:443/design/LKQ4FJ4bTnCSjedbRpk931",
        // Spoofed / disallowed hosts
        "https://bsky.app.evil.example/profile/jay.bsky.team/post/3l6oveex3ii2l",
        "https://evil-reddit.com/r/rust/comments/1abc2de/",
        "https://codepen.io.attacker.tld/jan/pen/PoZgQWE",
        "https://figma.com.evil.org/design/LKQ4FJ4bTnCSjedbRpk931/Nocny",
        "https://embed.figma.com.evil.org/design/LKQ4FJ4bTnCSjedbRpk931",
        // Non-HTTP schemes
        "javascript:alert(1)//bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l",
        "at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l",
        "file:///r/rust/comments/1abc2de/",
        // Invalid Bluesky actors / rkeys / image URLs
        "https://bsky.app/profile/127.0.0.1/post/3l6oveex3ii2l",
        "https://bsky.app/profile/no-dot-handle/post/3l6oveex3ii2l",
        "https://bsky.app/profile/jay.bsky.team/post/evil.png",
        "https://bsky.app/logo.png",
        "https://bsky.app/profile/jay.bsky.team",
        // Invalid Reddit paths / file extensions / extra segments
        "https://www.reddit.com/r/a/comments/1abc2de/",
        "https://www.reddit.com/r/rust/comments/1abc2de/photo.png",
        "https://www.reddit.com/r/rust/comments/1abc2de/slug/cid/extra",
        "https://www.reddit.com/user/jan_kowalski/",
        // Invalid CodePen routes / extensions
        "https://codepen.io/trending/pen/PoZgQWE",
        "https://codepen.io/jan/pen/logo.png",
        "https://codepen.io/jan/full/PoZgQWE",
        // Invalid Figma keys / kinds / recursive wrapper / spoofed inner URL / control bytes
        "https://www.figma.com/design/short/Title",
        "https://www.figma.com/design/logo.png",
        "https://www.figma.com/community/LKQ4FJ4bTnCSjedbRpk931",
        "https://www.figma.com/design/LKQ4FJ4bTnCSjedbRpk931/Title/Extra",
        "https://www.figma.com/embed?url=https%3A%2F%2Fevil.example%2Fdesign%2FLKQ4FJ4bTnCSjedbRpk931",
        "https://www.figma.com/embed?url=https%3A%2F%2Fwww.figma.com%2Fembed%3Furl%3Dhttps%253A%252F%252Fwww.figma.com%252Fdesign%252FLKQ4FJ4bTnCSjedbRpk931",
        "https://www.figma.com/embed?url=https%3A%2F%2Fwww.figma.com%2Fdesign%2FLKQ4FJ4bTnCSjedbRpk931%2F%00bad",
        // Backslashes / whitespace / control chars
        "https://codepen.io\\jan/pen/PoZgQWE",
        "https://codepen.io/jan/pen/PoZgQWE\n",
        "https://codepen.io/jan/pen/PoZg QWE",
        "https://codepen.io/jan/pen/PoZgQWE\x00",
    ];
    for raw in rejected_urls {
        assert!(!is_social_embed_url(raw), "should reject {raw}");
        assert!(!is_bluesky_url(raw), "bluesky should reject {raw}");
        assert!(!is_reddit_url(raw), "reddit should reject {raw}");
        assert!(!is_codepen_url(raw), "codepen should reject {raw}");
        assert!(!is_figma_url(raw), "figma should reject {raw}");
        assert!(parse_social_embed_url(raw).is_none(), "should reject {raw}");
    }

    // Oversized URL (> 4096 bytes)
    let huge_url = format!(
        "https://www.figma.com/design/LKQ4FJ4bTnCSjedbRpk931/{}",
        "a".repeat(5000)
    );
    assert!(parse_social_embed_url(&huge_url).is_none());

    // Hostile HTML snippets (duplicate src, `<script>` in attrs/body/tail, nested HTML, mismatched rkey, malformed at-uri).
    let rejected_html = [
        // Duplicate `src` on iframe
        r#"<iframe src="https://codepen.io/jan/embed/PoZgQWE" src="https://evil.example/x"></iframe>"#,
        // `<script>` inside iframe body
        r#"<iframe src="https://codepen.io/jan/embed/PoZgQWE"><script>alert(1)</script></iframe>"#,
        // Trailing markup after iframe
        r#"<iframe src="https://codepen.io/jan/embed/PoZgQWE"></iframe><script>alert(1)</script>"#,
        // `<script>` inside iframe `title` attribute
        r#"<iframe src="https://codepen.io/jan/embed/PoZgQWE" title="Demo <script>alert(1)</script>"></iframe>"#,
        // `<script>` inside blockquote attribute
        r#"<blockquote class="bluesky-embed" data-note="<script>alert(1)</script>" data-bluesky-uri="at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l"><p>Hi</p></blockquote>"#,
        // Unclosed iframe
        r#"<iframe src="https://codepen.io/jan/embed/PoZgQWE">"#,
        // Self-closing iframe with trailing closing tag
        r#"<iframe src="https://codepen.io/jan/embed/PoZgQWE" /></iframe>"#,
        // Nested HTML inside iframe
        r#"<iframe src="https://embed.figma.com/design/LKQ4FJ4bTnCSjedbRpk931"><div>nested</div></iframe>"#,
        // Mismatched rkey between `data-bluesky-uri` and post link
        r#"<blockquote class="bluesky-embed" data-bluesky-uri="at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l"><p>Hi</p><a href="https://bsky.app/profile/jay.bsky.team/post/different999">Date</a></blockquote>"#,
        // Malformed `data-bluesky-uri`
        r#"<blockquote class="bluesky-embed" data-bluesky-uri="javascript:alert(1)"><p>Hi</p><a href="https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l">Date</a></blockquote>"#,
        // Plain blockquote without embed class
        r#"<blockquote><a href="https://www.reddit.com/r/rust/comments/1abc2de/">Rust</a></blockquote>"#,
        // Bluesky blockquote pointing to evil host
        r#"<blockquote class="bluesky-embed"><p>Hi</p><a href="https://evil.example/profile/jay.bsky.team/post/3l6oveex3ii2l">Date</a></blockquote>"#,
        // Reddit blockquote pointing to evil host
        r#"<blockquote class="reddit-embed-bq"><a href="https://evil.example/r/rust/comments/1abc2de/">Rust</a></blockquote>"#,
    ];
    for raw in rejected_html {
        assert!(
            parse_social_embed_html(raw).is_none(),
            "should reject html: {raw}"
        );
        assert!(
            parse_social_embed(raw).is_none(),
            "should reject embed: {raw}"
        );
    }

    // Oversized iframe (> 8192 bytes) and oversized blockquote (> 65536 bytes)
    let huge_iframe = format!(
        "<iframe src=\"https://codepen.io/jan/embed/PoZgQWE\" data-pad=\"{}\"></iframe>",
        "x".repeat(9000)
    );
    assert!(parse_social_embed_html(&huge_iframe).is_none());

    let huge_bq = format!(
        "<blockquote class=\"bluesky-embed\" data-bluesky-uri=\"at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l\"><p>{}</p></blockquote>",
        "a".repeat(70_000)
    );
    assert!(parse_social_embed_html(&huge_bq).is_none());

    // Trailing text after Markdown / wiki embeds
    assert!(
        parse_social_embed_markdown_image(
            "![](https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l) extra"
        )
        .is_none()
    );
    assert!(
        parse_social_embed_markdown_image("![[https://codepen.io/jan/pen/PoZgQWE]] extra")
            .is_none()
    );
}
