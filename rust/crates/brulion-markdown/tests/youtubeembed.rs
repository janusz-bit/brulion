//! Unit and security tests for offline YouTube embed parsing (`brulion-markdown::youtubeembed`).

use brulion_markdown::{
    YouTubeEmbedSourceKind, format_youtube_timestamp, is_youtube_url, parse_youtube_embed,
    parse_youtube_embed_html, parse_youtube_embed_macro, parse_youtube_embed_markdown_image,
    parse_youtube_timestamp, parse_youtube_url,
};

#[test]
fn parses_all_supported_youtube_url_forms_and_canonicalizes() {
    let cases = [
        (
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "dQw4w9WgXcQ",
            None,
            None,
            false,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?rel=0",
        ),
        (
            "https://youtu.be/dQw4w9WgXcQ?t=1m23s",
            "dQw4w9WgXcQ",
            Some(83),
            None,
            false,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=83s",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?rel=0&start=83",
        ),
        (
            "https://m.youtube.com/watch?v=AbCdEf_12-9&start=95&list=PL1234567890",
            "AbCdEf_12-9",
            Some(95),
            Some("PL1234567890"),
            false,
            "https://www.youtube.com/watch?v=AbCdEf_12-9&t=95s&list=PL1234567890",
            "https://www.youtube-nocookie.com/embed/AbCdEf_12-9?rel=0&start=95&list=PL1234567890",
        ),
        (
            "https://www.youtube.com/shorts/9bZkp7q19f0",
            "9bZkp7q19f0",
            None,
            None,
            true,
            "https://www.youtube.com/shorts/9bZkp7q19f0",
            "https://www.youtube-nocookie.com/embed/9bZkp7q19f0?rel=0",
        ),
        (
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?start=42",
            "dQw4w9WgXcQ",
            Some(42),
            None,
            false,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?rel=0&start=42",
        ),
        (
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ#t=1:02:03",
            "dQw4w9WgXcQ",
            Some(3723),
            None,
            false,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=3723s",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?rel=0&start=3723",
        ),
        (
            "https://www.youtube.com/live/dQw4w9WgXcQ?time_continue=12",
            "dQw4w9WgXcQ",
            Some(12),
            None,
            false,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=12s",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?rel=0&start=12",
        ),
        (
            "http://youtube.com/v/dQw4w9WgXcQ",
            "dQw4w9WgXcQ",
            None,
            None,
            false,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?rel=0",
        ),
    ];

    for (raw, id, start, list, shorts, canonical, embed) in cases {
        assert!(is_youtube_url(raw), "expected YouTube URL: {raw}");
        let parsed = parse_youtube_url(raw).unwrap_or_else(|| panic!("failed to parse {raw}"));
        assert_eq!(parsed.video_id, id, "url={raw}");
        assert_eq!(parsed.start_seconds, start, "url={raw}");
        assert_eq!(parsed.playlist_id.as_deref(), list, "url={raw}");
        assert_eq!(parsed.is_shorts, shorts, "url={raw}");
        assert_eq!(parsed.canonical_url, canonical, "url={raw}");
        assert_eq!(parsed.embed_url, embed, "url={raw}");
    }
}

#[test]
fn rejects_non_youtube_invalid_ids_userinfo_ports_and_unsafe_schemes() {
    let invalid = [
        "",
        "javascript:alert(1)",
        "ftp://www.youtube.com/watch?v=dQw4w9WgXcQ",
        "https://evil-youtube.com/watch?v=dQw4w9WgXcQ",
        "https://youtube.com.evil.test/watch?v=dQw4w9WgXcQ",
        "https://user:pass@www.youtube.com/watch?v=dQw4w9WgXcQ",
        "https://www.youtube.com:8443/watch?v=dQw4w9WgXcQ",
        "https://youtu.be/abc", // too short (must be exact 11 chars)
        "https://youtu.be/dQw4w9WgXcQ123", // too long
        "https://www.youtube.com/watch?v=dQw4w9WgXc$", // invalid char
        "https://www.youtube.com/watch", // missing v
        "https://www.youtube.com/channel/UC1234567890",
        "https://www.youtube.com/@brulion",
        "https://x.com/janusz/status/1234567890",
    ];
    for raw in invalid {
        assert!(!is_youtube_url(raw), "should reject {raw}");
        assert!(parse_youtube_url(raw).is_none(), "should reject {raw}");
    }
}

#[test]
fn parses_and_formats_timestamps_within_bounds() {
    assert_eq!(parse_youtube_timestamp("83"), Some(83));
    assert_eq!(parse_youtube_timestamp("83s"), Some(83));
    assert_eq!(parse_youtube_timestamp("1m23s"), Some(83));
    assert_eq!(parse_youtube_timestamp("1h2m3s"), Some(3723));
    assert_eq!(parse_youtube_timestamp("1:23"), Some(83));
    assert_eq!(parse_youtube_timestamp("1:02:03"), Some(3723));
    assert_eq!(parse_youtube_timestamp("0"), None);
    assert_eq!(parse_youtube_timestamp("999999"), None);
    assert_eq!(parse_youtube_timestamp("abc"), None);

    assert_eq!(format_youtube_timestamp(45), "0:45");
    assert_eq!(format_youtube_timestamp(83), "1:23");
    assert_eq!(format_youtube_timestamp(3723), "1:02:03");
}

#[test]
fn parses_obsidian_markdown_wiki_and_logseq_video_macros() {
    let md = parse_youtube_embed_markdown_image(
        "![Wykład o żółwiach|640](https://youtu.be/dQw4w9WgXcQ?t=2m5s \"Tytuł\")",
    )
    .expect("markdown image");
    assert_eq!(md.source_kind, YouTubeEmbedSourceKind::MarkdownImage);
    assert_eq!(md.video_id, "dQw4w9WgXcQ");
    assert_eq!(md.start_seconds, Some(125));
    assert_eq!(md.caption.as_deref(), Some("Wykład o żółwiach"));

    let wiki = parse_youtube_embed_markdown_image(
        "![[https://www.youtube.com/watch?v=9bZkp7q19f0|Krótki opis ąćęłńóśźż]]",
    )
    .expect("wiki embed");
    assert_eq!(wiki.source_kind, YouTubeEmbedSourceKind::MarkdownImage);
    assert_eq!(wiki.video_id, "9bZkp7q19f0");
    assert_eq!(wiki.caption.as_deref(), Some("Krótki opis ąćęłńóśźż"));

    let sized_only =
        parse_youtube_embed_markdown_image("![[https://youtu.be/9bZkp7q19f0|640x360]]")
            .expect("sized wiki embed");
    assert_eq!(sized_only.caption, None);

    let macro_embed =
        parse_youtube_embed_macro("{{video https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=15}}")
            .expect("logseq video macro");
    assert_eq!(macro_embed.source_kind, YouTubeEmbedSourceKind::Macro);
    assert_eq!(macro_embed.video_id, "dQw4w9WgXcQ");
    assert_eq!(macro_embed.start_seconds, Some(15));

    // Case-insensitive macro keyword and dispatch via `parse_youtube_embed`
    let via_entry = parse_youtube_embed("{{VIDEO https://youtu.be/9bZkp7q19f0}}").unwrap();
    assert_eq!(via_entry.source_kind, YouTubeEmbedSourceKind::Macro);
    assert_eq!(via_entry.video_id, "9bZkp7q19f0");
}

#[test]
fn parses_official_iframe_html_and_rejects_unclosed_nested_or_trailing_markup() {
    let official = concat!(
        "<iframe width=\"560\" height=\"315\" ",
        "src=\"https://www.youtube.com/embed/dQw4w9WgXcQ?start=42\" ",
        "title=\"Zażółć gęślą jaźń &amp; Rust\" frameborder=\"0\" ",
        "allow=\"accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture\" ",
        "referrerpolicy=\"strict-origin-when-cross-origin\" allowfullscreen></iframe>"
    );
    let embed = parse_youtube_embed_html(official).expect("official iframe");
    assert_eq!(embed.source_kind, YouTubeEmbedSourceKind::Html);
    assert_eq!(embed.video_id, "dQw4w9WgXcQ");
    assert_eq!(embed.start_seconds, Some(42));
    assert_eq!(embed.caption.as_deref(), Some("Zażółć gęślą jaźń & Rust"));
    assert_eq!(
        embed.embed_url,
        "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?rel=0&start=42"
    );

    // Generic YouTube default title is omitted so card shows localized title.
    let generic = "<iframe src=\"//www.youtube-nocookie.com/embed/9bZkp7q19f0\" title=\"YouTube video player\"></iframe>";
    let generic_embed = parse_youtube_embed_html(generic).expect("generic iframe");
    assert_eq!(generic_embed.caption, None);

    // Self-closing iframe is accepted.
    let self_closing = "<iframe src=\"https://www.youtube.com/embed/9bZkp7q19f0\" />";
    assert!(parse_youtube_embed_html(self_closing).is_some());

    // Unclosed <iframe> without </iframe> MUST be rejected.
    let unclosed = "<iframe src=\"https://www.youtube.com/embed/9bZkp7q19f0\">";
    assert!(parse_youtube_embed_html(unclosed).is_none());

    // Nested HTML / script injection or trailing script MUST be rejected.
    let nested = "<iframe src=\"https://www.youtube.com/embed/9bZkp7q19f0\"><script>alert(1)</script></iframe>";
    assert!(parse_youtube_embed_html(nested).is_none());

    let trailing = "<iframe src=\"https://www.youtube.com/embed/9bZkp7q19f0\"></iframe><script>alert(1)</script>";
    assert!(parse_youtube_embed_html(trailing).is_none());

    // Non-YouTube iframe src MUST be rejected.
    let evil = "<iframe src=\"https://evil.example/embed/9bZkp7q19f0\"></iframe>";
    assert!(parse_youtube_embed_html(evil).is_none());
}
