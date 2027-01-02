use brulion_clipper::offline::{
    OfflineArchiveKind, append_saved_images, bluesky_thread_fetch_step, build_fetch_plan,
    classify_offline_url, clippings_folder_for_language, extract_bluesky_at_uri_from_html,
    extract_readable_html, parse_bluesky_thread_json, parse_oembed_payload, parse_reddit_post_json,
    parse_verified_social_oembed_html, parse_verified_x_oembed_html, parse_webpage_preview,
    parse_x_enrichment_json, parse_x_syndication_json, render_bluesky_offline_blockquote,
    render_embed_markdown, render_reddit_offline_blockquote, render_webpage_archive_note,
    render_webpage_inline_summary, render_x_offline_blockquote, sanitize_archive_title,
    x_image_fallback_url,
};
use brulion_markdown::socialembed::{SocialEmbedProvider, parse_social_embed_html};
use brulion_markdown::xembed::parse_x_embed_html;

#[test]
fn classifies_supported_public_urls_and_rejects_private_or_binary() {
    let x = classify_offline_url("https://x.com/januszbit/status/1842180754984915022?s=20")
        .expect("x post");
    assert_eq!(x.kind, OfflineArchiveKind::XPost);
    assert_eq!(x.item_id.as_deref(), Some("1842180754984915022"));
    assert_eq!(x.author_handle.as_deref(), Some("januszbit"));

    let bsky = classify_offline_url(
        "https://bsky.app/profile/did:plc:z72i7hdynmk6r22z27h6tvur/post/3l6oveex3ii2l",
    )
    .expect("bluesky post");
    assert_eq!(bsky.kind, OfflineArchiveKind::BlueskyPost);
    assert_eq!(
        bsky.at_uri.as_deref(),
        Some("at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l")
    );

    let reddit = classify_offline_url("https://www.reddit.com/r/rust/comments/1abcde/some_post/")
        .expect("reddit post");
    assert_eq!(reddit.kind, OfflineArchiveKind::RedditPost);
    assert_eq!(reddit.community.as_deref(), Some("r/rust"));

    let yt = classify_offline_url("https://youtu.be/dQw4w9WgXcQ?t=42").expect("youtube");
    assert_eq!(yt.kind, OfflineArchiveKind::YouTube);
    assert_eq!(yt.item_id.as_deref(), Some("dQw4w9WgXcQ"));

    let vimeo = classify_offline_url("https://vimeo.com/123456789").expect("vimeo");
    assert_eq!(vimeo.kind, OfflineArchiveKind::Media);
    assert_eq!(vimeo.provider, "vimeo");

    let codepen = classify_offline_url("https://codepen.io/alice/pen/abcde").expect("codepen");
    assert_eq!(codepen.kind, OfflineArchiveKind::Developer);
    assert_eq!(codepen.provider, "codepen");

    let web = classify_offline_url("https://example.org/artykul").expect("webpage");
    assert_eq!(web.kind, OfflineArchiveKind::WebPage);
    assert!(web.is_webpage_html);

    // SSRF & invalid inputs rejected.
    for blocked in [
        "http://127.0.0.1/secret",
        "http://localhost:8080/admin",
        "http://192.168.1.10/router",
        "http://10.0.0.1/internal",
        "http://169.254.169.254/latest/meta-data/",
        "https://user:pass@example.org/post",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "https://example.org/photo.png",
        "https://example.org/archive.pdf",
    ] {
        assert!(
            classify_offline_url(blocked).is_none(),
            "expected blocked: {blocked}"
        );
    }
}

#[test]
fn builds_allowlisted_fetch_plans_for_each_kind() {
    let x = classify_offline_url("https://x.com/user/status/12345").unwrap();
    let xp = build_fetch_plan(&x);
    assert!(
        xp.primary
            .url
            .starts_with("https://publish.x.com/oembed?url=")
    );
    assert!(xp.primary.url.contains("omit_script=true"));
    assert!(xp.primary.url.contains("dnt=true"));
    assert_eq!(
        xp.enrichment.as_ref().unwrap().url,
        "https://api.fxtwitter.com/status/12345"
    );
    let steps = xp.enrichment_steps();
    assert_eq!(steps.len(), 3);
    assert_eq!(steps[0].url, "https://api.fxtwitter.com/status/12345");
    assert_eq!(steps[1].url, "https://api.vxtwitter.com/i/status/12345");
    assert!(
        steps[2]
            .url
            .starts_with("https://cdn.syndication.twimg.com/tweet-result?id=12345&lang=en&token=")
    );

    let bsky = classify_offline_url(
        "https://bsky.app/profile/did:plc:z72i7hdynmk6r22z27h6tvur/post/3l6xyz",
    )
    .unwrap();
    let bp = build_fetch_plan(&bsky);
    assert!(
        bp.primary
            .url
            .starts_with("https://embed.bsky.app/oembed?url=")
    );
    assert!(
        bp.enrichment
            .unwrap()
            .url
            .starts_with("https://public.api.bsky.app/xrpc/app.bsky.feed.getPostThread?uri=")
    );

    let step = bluesky_thread_fetch_step("at://did:plc:abc123/app.bsky.feed.post/3l6xyz");
    assert!(step.url.contains("depth=0&parentHeight=0"));

    let reddit =
        classify_offline_url("https://reddit.com/r/polska/comments/1xyz23/watek/").unwrap();
    let rp = build_fetch_plan(&reddit);
    assert!(
        rp.primary
            .url
            .starts_with("https://www.reddit.com/oembed?url=")
    );
    assert!(
        rp.enrichment
            .unwrap()
            .url
            .starts_with("https://www.reddit.com/r/polska/comments/1xyz23.json")
    );
}

#[test]
fn x_oembed_and_syndication_roundtrip_and_strip_scripts_and_bad_hosts() {
    let oembed_json = r#"{
        "author_name": "Łukasz Żółć",
        "html": "<blockquote class=\"twitter-tweet\"><p lang=\"pl\" dir=\"ltr\">Zażółć gęślą jaźń — ąćęłńóśźż! <script>alert(1)</script><a href=\"javascript:evil()\">zły</a> <a href=\"https://example.org/ok\">ok</a></p>&mdash; Łukasz Żółć (@lukasz) <a href=\"https://x.com/lukasz/status/1842180754984915022\">20 grudnia 2026</a></blockquote><script async src=\"https://platform.twitter.com/widgets.js\"></script>"
    }"#.as_bytes();
    let parsed_oembed = parse_oembed_payload(oembed_json).expect("oembed");
    let verified = parse_verified_x_oembed_html(parsed_oembed.html.as_deref().unwrap()).unwrap();

    let syn_json = r#"{
        "text": "Fallback",
        "lang": "pl",
        "created_at": "2026-12-20T12:00:00Z",
        "user": { "name": "Łukasz Żółć", "screen_name": "lukasz" },
        "photos": [
            { "url": "https://pbs.twimg.com/media/abc123.jpg" },
            { "url": "https://evil.example/tracker.png" },
            { "url": "http://127.0.0.1/ssrf.png" }
        ]
    }"#
    .as_bytes();
    let enrichment = parse_x_syndication_json(syn_json).expect("syndication");
    assert_eq!(
        enrichment.image_urls,
        vec!["https://pbs.twimg.com/media/abc123.jpg"]
    );

    let bq = render_x_offline_blockquote(
        "https://x.com/lukasz/status/1842180754984915022",
        Some(&verified),
        Some(&enrichment),
    );
    assert!(!bq.to_lowercase().contains("<script"));
    assert!(!bq.to_lowercase().contains("javascript:"));
    assert!(bq.contains("Zażółć gęślą jaźń"));

    let roundtrip = parse_x_embed_html(&bq).expect("roundtrip x blockquote");
    assert_eq!(roundtrip.status_id, "1842180754984915022");
    assert_eq!(roundtrip.author_handle.as_deref(), Some("lukasz"));
    assert_eq!(roundtrip.author_name.as_deref(), Some("Łukasz Żółć"));
    assert_eq!(roundtrip.date_label.as_deref(), Some("20 grudnia 2026"));
}

#[test]
fn bluesky_and_reddit_roundtrip_and_filter_image_hosts() {
    let bsky_html = r#"<blockquote class="bluesky-embed" data-bluesky-uri="at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l"><p lang="pl">Cześć Bluesky — ąćęłńóśźż</p>&mdash; Anna (@anna.bsky.social) <a href="https://bsky.app/profile/did:plc:z72i7hdynmk6r22z27h6tvur/post/3l6oveex3ii2l">2026-12-20</a></blockquote><script async src="https://embed.bsky.app/static/embed.js"></script>"#;
    let uri = extract_bluesky_at_uri_from_html(bsky_html).expect("at uri");
    assert_eq!(
        uri,
        "at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l"
    );
    let parsed_bsky = parse_verified_social_oembed_html(bsky_html).expect("bsky embed");
    let thread_json = r#"{
        "thread": {
            "post": {
                "author": { "displayName": "Anna", "handle": "anna.bsky.social" },
                "record": { "text": "Cześć Bluesky", "createdAt": "2026-12-20T10:00:00Z", "langs": ["pl"] },
                "embed": {
                    "images": [
                        { "fullsize": "https://cdn.bsky.app/img/feed_fullsize/plain/did/cid@jpeg" },
                        { "fullsize": "https://untrusted.example/img.jpg" }
                    ]
                }
            }
        }
    }"#.as_bytes();
    let bsky_enr = parse_bluesky_thread_json(thread_json).expect("bsky thread");
    assert_eq!(bsky_enr.image_urls.len(), 1);
    assert!(bsky_enr.image_urls[0].starts_with("https://cdn.bsky.app/"));

    let bsky_bq = render_bluesky_offline_blockquote(
        "https://bsky.app/profile/did:plc:z72i7hdynmk6r22z27h6tvur/post/3l6oveex3ii2l",
        Some(&uri),
        Some(&parsed_bsky),
        Some(&bsky_enr),
    );
    assert!(!bsky_bq.contains("<script"));
    let bsky_rt = parse_social_embed_html(&bsky_bq).expect("bsky roundtrip");
    assert_eq!(bsky_rt.provider, SocialEmbedProvider::Bluesky);
    assert_eq!(bsky_rt.author_handle.as_deref(), Some("anna.bsky.social"));

    let reddit_json = r#"[
        {
            "data": {
                "children": [
                    {
                        "data": {
                            "title": "Wątek o Rust — ąćęłńóśźż",
                            "author": "jan_dev",
                            "selftext": "Treść wpisu z polskimi znakami.",
                            "url_overridden_by_dest": "https://i.redd.it/example123.png",
                            "preview": {
                                "images": [
                                    { "source": { "url": "https://preview.redd.it/prev123.jpg" } },
                                    { "source": { "url": "https://evil.example/no.png" } }
                                ]
                            }
                        }
                    }
                ]
            }
        }
    ]"#
    .as_bytes();
    let reddit_enr = parse_reddit_post_json(reddit_json).expect("reddit json");
    assert_eq!(reddit_enr.image_urls.len(), 2);
    let reddit_bq = render_reddit_offline_blockquote(
        "https://www.reddit.com/r/rust/comments/1abcde/watek/",
        Some("rust"),
        None,
        Some(&reddit_enr),
    );
    assert!(!reddit_bq.contains("<script"));
    let reddit_rt = parse_social_embed_html(&reddit_bq).expect("reddit roundtrip");
    assert_eq!(reddit_rt.provider, SocialEmbedProvider::Reddit);
    assert_eq!(reddit_rt.community.as_deref(), Some("r/rust"));
    assert_eq!(reddit_rt.author_handle.as_deref(), Some("jan_dev"));
    assert_eq!(reddit_rt.title.as_deref(), Some("Wątek o Rust — ąćęłńóśźż"));
}

#[test]
fn extracts_readable_html_and_formats_archive_and_summary() {
    let raw = r#"
    <html>
      <head>
        <title>Artykuł testowy — ąćęłńóśźż</title>
        <meta property="og:description" content="Krótki opis artykułu z polskimi znakami." />
        <meta property="og:site_name" content="Blog" />
      </head>
      <body>
        <nav><a href="/home">Menu</a></nav>
        <article>
          <h1>Artykuł testowy</h1>
          <p>To jest wystarczająco długi akapit główny artykułu z treścią, która powinna zostać zachowana w całości w wersji offline bez nawigacji, skryptów ani stopki strony.</p>
          <script>alert('xss')</script>
          <style>.bad { color: red; }</style>
        </article>
        <footer>Stopka</footer>
      </body>
    </html>"#;

    let readable = extract_readable_html(raw);
    assert!(readable.contains("To jest wystarczająco długi akapit"));
    assert!(!readable.contains("Menu"));
    assert!(!readable.contains("alert('xss')"));
    assert!(!readable.contains("Stopka"));
    assert!(!readable.contains(".bad"));

    let preview = parse_webpage_preview(raw, "https://example.org/artykul");
    assert_eq!(preview.site_name.as_deref(), Some("Blog"));

    assert_eq!(clippings_folder_for_language("pl"), "Wycinki");
    assert_eq!(clippings_folder_for_language("de"), "Ausschnitte");
    assert_eq!(clippings_folder_for_language("en"), "Clippings");

    assert_eq!(
        sanitize_archive_title("a/b:c*d?\"e<f>g|h [i]#j", "example.org"),
        "a b c d e f g h i j"
    );

    let note = render_webpage_archive_note(
        "https://example.org/artykul",
        "Tytuł \"w cudzysłowie\"",
        Some("Jan Kowalski"),
        Some("Blog"),
        Some("2026-12-20"),
        "2026-12-30",
        "Treść notatki.",
    );
    assert!(note.contains("title: \"Tytuł \\\"w cudzysłowie\\\"\""));
    assert!(note.contains("  - offline-archive"));
    assert!(note.contains("Treść notatki."));

    let summary = render_webpage_inline_summary(
        "https://example.org/artykul",
        "Artykuł testowy",
        Some("Blog"),
        Some("Krótki opis."),
        Some("Wycinki/Artykuł testowy"),
        Some("![[cover.jpg]]"),
    );
    assert!(summary.starts_with("> [!summary] Artykuł testowy\n"));
    assert!(summary.contains("[[Wycinki/Artykuł testowy]]"));
    assert!(summary.ends_with("\n\n![[cover.jpg]]"));

    let media = render_embed_markdown(
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        Some("Film [1]"),
        Some("Autor"),
        "YouTube",
    );
    assert_eq!(
        media,
        "![Film \\[1\\] — Autor](https://www.youtube.com/watch?v=dQw4w9WgXcQ)"
    );
    assert_eq!(
        append_saved_images(&media, &["![[thumb.jpg]]".to_owned()]),
        format!("{media}\n\n![[thumb.jpg]]")
    );
}

#[test]
fn fxtwitter_v1_and_v2_extract_photos_video_thumbs_and_reject_errors_and_bad_hosts() {
    let fx_v1 = r#"{
        "code": 200,
        "tweet": {
            "id": "440322224407314432",
            "text": "Skrot",
            "raw_text": { "text": "Zażółć gęślą jaźń — ąćęłńóśźż!" },
            "lang": "pl",
            "created_at": "Mon Mar 03 03:06:13 +0000 2014",
            "author": { "name": "Anna Żółć", "screen_name": "anna_dev" },
            "media": {
                "photos": [
                    { "url": "https://pbs.twimg.com/media/BhxWutnCEAAtEQ6.jpg?name=orig" },
                    { "url": "https://pbs.twimg.com/media/BhxWutnCEAAtEQ6.jpg" },
                    { "url": "https://evil.example/tracker.jpg" },
                    { "url": "http://127.0.0.1/ssrf.png" }
                ],
                "all": [
                    { "type": "photo", "url": "https://pbs.twimg.com/media/SecondPhoto.png?name=orig" },
                    { "type": "video", "url": "https://video.twimg.com/ext_tw_video/1.mp4", "thumbnail_url": "https://pbs.twimg.com/ext_tw_video_thumb/1/img/thumb.jpg" }
                ],
                "videos": [
                    { "thumbnail_url": "https://pbs.twimg.com/tweet_video_thumb/gif_thumb.jpg" }
                ]
            }
        }
    }"#
    .as_bytes();
    let enr_v1 = parse_x_enrichment_json(fx_v1).expect("fx v1");
    assert_eq!(
        enr_v1.text.as_deref(),
        Some("Zażółć gęślą jaźń — ąćęłńóśźż!")
    );
    assert_eq!(enr_v1.author_name.as_deref(), Some("Anna Żółć"));
    assert_eq!(enr_v1.author_handle.as_deref(), Some("anna_dev"));
    assert_eq!(enr_v1.lang.as_deref(), Some("pl"));
    assert_eq!(
        enr_v1.image_urls,
        vec![
            "https://pbs.twimg.com/media/BhxWutnCEAAtEQ6.jpg?name=orig",
            "https://pbs.twimg.com/media/SecondPhoto.png?name=orig",
            "https://pbs.twimg.com/ext_tw_video_thumb/1/img/thumb.jpg",
            "https://pbs.twimg.com/tweet_video_thumb/gif_thumb.jpg",
        ]
    );

    // FxTwitter v2 status shape + article cover_media + card fallback excluded when photos exist.
    let fx_v2 = r#"{
        "code": 200,
        "status": {
            "type": "status",
            "text": "Artykuł",
            "author": { "name": "Jan", "screen_name": "jan" },
            "created_at": "2026-12-30",
            "lang": "pl",
            "media": {
                "photos": [
                    { "url": "https://pbs.twimg.com/media/V2Photo.jpg?name=orig" }
                ]
            },
            "article": {
                "cover_media": {
                    "media_info": { "original_img_url": "https://pbs.twimg.com/media/ArticleCover.jpg" }
                }
            },
            "card": {
                "image": { "url": "https://pbs.twimg.com/card_img/123.jpg" }
            }
        }
    }"#
    .as_bytes();
    let enr_v2 = parse_x_enrichment_json(fx_v2).expect("fx v2");
    assert_eq!(
        enr_v2.image_urls,
        vec![
            "https://pbs.twimg.com/media/V2Photo.jpg?name=orig",
            "https://pbs.twimg.com/media/ArticleCover.jpg",
        ]
    );

    // FxTwitter v2 thread[0] shape + card image fallback when no media/article images exist.
    let fx_thread = r#"{
        "code": 200,
        "thread": [
            {
                "type": "status",
                "text": "Wątek",
                "author": { "name": "Marek", "screen_name": "marek" },
                "card": {
                    "image": { "url": "https://pbs.twimg.com/card_img/999.jpg" }
                }
            }
        ]
    }"#
    .as_bytes();
    let enr_thread = parse_x_enrichment_json(fx_thread).expect("fx v2 thread");
    assert_eq!(
        enr_thread.image_urls,
        vec!["https://pbs.twimg.com/card_img/999.jpg"]
    );

    // Error envelopes and tombstones are rejected so callers fall back to the next endpoint.
    let err_404 = br#"{"code":404,"message":"NOT_FOUND"}"#;
    assert!(parse_x_enrichment_json(err_404).is_none());
    let err_with_tweet = br#"{"code":404,"tweet":{"text":"stale"}}"#;
    assert!(parse_x_enrichment_json(err_with_tweet).is_none());
    let tombstone = br#"{"code":200,"status":{"type":"tombstone","reason":"deleted"}}"#;
    assert!(parse_x_enrichment_json(tombstone).is_none());
}

#[test]
fn vxtwitter_extracts_images_and_video_thumbs_and_skips_mp4_hosts() {
    let vx = r#"{
        "user_name": "The Ellen Show",
        "user_screen_name": "TheEllenShow",
        "date": "Mon Mar 03 03:06:13 +0000 2014",
        "lang": "en",
        "text": "If only Bradley's arm was longer. Best photo ever. #oscars",
        "mediaURLs": [
            "https://pbs.twimg.com/media/BhxWutnCEAAtEQ6.jpg",
            "https://video.twimg.com/ext_tw_video/clip.mp4",
            "https://evil.example/photo.jpg"
        ],
        "media_extended": [
            {
                "type": "image",
                "url": "https://pbs.twimg.com/media/BhxWutnCEAAtEQ6.jpg?name=orig",
                "thumbnail_url": "https://pbs.twimg.com/media/BhxWutnCEAAtEQ6.jpg"
            },
            {
                "type": "video",
                "url": "https://video.twimg.com/ext_tw_video/clip.mp4",
                "thumbnail_url": "https://pbs.twimg.com/ext_tw_video_thumb/clip.jpg"
            },
            {
                "type": "gif",
                "url": "https://video.twimg.com/tweet_video/loop.mp4",
                "thumbnail_url": "https://pbs.twimg.com/tweet_video_thumb/loop.jpg"
            }
        ]
    }"#
    .as_bytes();
    let enr = parse_x_enrichment_json(vx).expect("vxtwitter");
    assert_eq!(enr.author_name.as_deref(), Some("The Ellen Show"));
    assert_eq!(enr.author_handle.as_deref(), Some("TheEllenShow"));
    assert_eq!(
        enr.image_urls,
        vec![
            "https://pbs.twimg.com/media/BhxWutnCEAAtEQ6.jpg?name=orig",
            "https://pbs.twimg.com/ext_tw_video_thumb/clip.jpg",
            "https://pbs.twimg.com/tweet_video_thumb/loop.jpg",
        ]
    );
}

#[test]
fn x_image_fallback_url_downgrades_orig_to_large_on_pbs_only() {
    assert_eq!(
        x_image_fallback_url("https://pbs.twimg.com/media/ABC.jpg?name=orig"),
        Some("https://pbs.twimg.com/media/ABC.jpg?name=large".to_owned())
    );
    assert_eq!(
        x_image_fallback_url("https://pbs.twimg.com/media/ABC?format=jpg&name=orig"),
        Some("https://pbs.twimg.com/media/ABC?format=jpg&name=large".to_owned())
    );
    assert_eq!(
        x_image_fallback_url("https://pbs.twimg.com/media/ABC.jpg?name=medium"),
        None
    );
    assert_eq!(
        x_image_fallback_url("https://pbs.twimg.com/media/ABC.jpg"),
        None
    );
    assert_eq!(
        x_image_fallback_url("https://evil.example/media/ABC.jpg?name=orig"),
        None
    );
    assert_eq!(
        x_image_fallback_url("http://pbs.twimg.com/media/ABC.jpg?name=orig"),
        None
    );
}

#[test]
fn long_x_note_tweet_prefers_untruncated_enrichment_text() {
    let oembed_json = r#"{
        "author_name": "Autor",
        "html": "<blockquote class=\"twitter-tweet\"><p lang=\"pl\" dir=\"ltr\">Krótki początek długiego wpisu…</p>&mdash; Autor (@autor) <a href=\"https://x.com/autor/status/999\">30 grudnia 2026</a></blockquote>"
    }"#
    .as_bytes();
    let verified = parse_verified_x_oembed_html(
        parse_oembed_payload(oembed_json)
            .unwrap()
            .html
            .as_deref()
            .unwrap(),
    )
    .unwrap();
    let long_body = "Zażółć gęślą jaźń — ".repeat(22);
    assert!(long_body.chars().count() > 280);
    let enr = brulion_clipper::offline::SocialEnrichment {
        text: Some(long_body.clone()),
        author_name: Some("Autor".to_owned()),
        author_handle: Some("autor".to_owned()),
        date_label: Some("30 grudnia 2026".to_owned()),
        lang: Some("pl".to_owned()),
        ..Default::default()
    };
    let bq = render_x_offline_blockquote(
        "https://x.com/autor/status/999",
        Some(&verified),
        Some(&enr),
    );
    assert!(bq.contains(long_body.trim()));
    assert!(!bq.contains("Krótki początek długiego wpisu…"));
    let rt = parse_x_embed_html(&bq).expect("roundtrip long note tweet");
    assert_eq!(rt.status_id, "999");
}
