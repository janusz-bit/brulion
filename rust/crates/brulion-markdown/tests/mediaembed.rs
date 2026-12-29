//! Unit and security tests for offline Vimeo, Spotify, SoundCloud, and Loom embed parsing
//! (`brulion-markdown::mediaembed`).

use brulion_markdown::{
    MediaEmbedProvider, MediaEmbedSourceKind, is_loom_url, is_media_embed_url, is_soundcloud_url,
    is_spotify_url, is_vimeo_url, parse_loom_url, parse_media_embed, parse_media_embed_html,
    parse_media_embed_macro, parse_media_embed_markdown_image, parse_media_embed_url,
    parse_soundcloud_url, parse_spotify_url, parse_vimeo_url,
};

#[test]
fn parses_vimeo_urls_and_enforces_dnt_without_autoplay() {
    let cases = [
        (
            "https://vimeo.com/123456789",
            "123456789",
            None,
            "https://vimeo.com/123456789",
            "https://player.vimeo.com/video/123456789?dnt=1",
        ),
        (
            "https://www.vimeo.com/123456789",
            "123456789",
            None,
            "https://vimeo.com/123456789",
            "https://player.vimeo.com/video/123456789?dnt=1",
        ),
        (
            "https://vimeo.com/123456789/AbCdEf12",
            "123456789",
            None,
            "https://vimeo.com/123456789/abcdef12",
            "https://player.vimeo.com/video/123456789?h=abcdef12&dnt=1",
        ),
        (
            "https://vimeo.com/video/987654321?autoplay=1#t=45s",
            "987654321",
            Some(45),
            "https://vimeo.com/987654321#t=45s",
            "https://player.vimeo.com/video/987654321?dnt=1#t=45s",
        ),
        (
            "https://vimeo.com/manage/videos/11223344/a1b2c3d4",
            "11223344",
            None,
            "https://vimeo.com/11223344/a1b2c3d4",
            "https://player.vimeo.com/video/11223344?h=a1b2c3d4&dnt=1",
        ),
        (
            "https://player.vimeo.com/video/123456789?h=deadbeef&autoplay=1&dnt=0#t=1m23s",
            "123456789",
            Some(83),
            "https://vimeo.com/123456789/deadbeef#t=83s",
            "https://player.vimeo.com/video/123456789?h=deadbeef&dnt=1#t=83s",
        ),
    ];

    for (raw, id, start, canonical, embed) in cases {
        assert!(is_vimeo_url(raw), "expected Vimeo URL: {raw}");
        assert!(is_media_embed_url(raw), "expected media URL: {raw}");
        let parsed = parse_vimeo_url(raw).unwrap_or_else(|| panic!("failed to parse {raw}"));
        assert_eq!(parsed.provider, MediaEmbedProvider::Vimeo);
        assert!(parsed.provider.is_video());
        assert!(!parsed.provider.is_audio());
        assert!(parsed.provider.supports_video_macro());
        assert_eq!(parsed.item_id, id, "url={raw}");
        assert_eq!(parsed.resource_kind, "video", "url={raw}");
        assert_eq!(parsed.start_seconds, start, "url={raw}");
        assert_eq!(parsed.canonical_url, canonical, "url={raw}");
        assert_eq!(parsed.embed_url, embed, "url={raw}");
        assert!(parsed.embed_url.contains("dnt=1"), "url={raw}");
        assert!(!parsed.embed_url.contains("autoplay=1"), "url={raw}");
    }
}

#[test]
fn parses_vimeo_markdown_wiki_macro_and_iframe_with_polish_captions() {
    let md = parse_media_embed_markdown_image(
        "![Wykład o żółwiach|640](https://vimeo.com/123456789?autoplay=1#t=1m23s \"Tytuł\")",
    )
    .expect("vimeo markdown embed");
    assert_eq!(md.provider, MediaEmbedProvider::Vimeo);
    assert_eq!(md.source_kind, MediaEmbedSourceKind::MarkdownImage);
    assert_eq!(md.item_id, "123456789");
    assert_eq!(md.start_seconds, Some(83));
    assert_eq!(md.caption.as_deref(), Some("Wykład o żółwiach"));
    assert_eq!(
        md.embed_url,
        "https://player.vimeo.com/video/123456789?dnt=1#t=83s"
    );

    let wiki = parse_media_embed_markdown_image(
        "![[https://vimeo.com/123456789|Opis ąćęłńóśźżĄĆĘŁŃÓŚŹŻ]]",
    )
    .expect("vimeo wiki embed");
    assert_eq!(wiki.caption.as_deref(), Some("Opis ąćęłńóśźżĄĆĘŁŃÓŚŹŻ"));

    let macro_embed =
        parse_media_embed_macro("{{VIDEO https://vimeo.com/987654321?t=12}}").expect("vimeo macro");
    assert_eq!(macro_embed.provider, MediaEmbedProvider::Vimeo);
    assert_eq!(macro_embed.source_kind, MediaEmbedSourceKind::Macro);
    assert_eq!(macro_embed.start_seconds, Some(12));

    let iframe = parse_media_embed_html(
        "<iframe src=\"//player.vimeo.com/video/11223344?autoplay=1\" title=\"Film &amp; ąćęłńóśźż\" allowfullscreen></iframe>",
    )
    .expect("vimeo iframe");
    assert_eq!(iframe.provider, MediaEmbedProvider::Vimeo);
    assert_eq!(iframe.source_kind, MediaEmbedSourceKind::Html);
    assert_eq!(iframe.caption.as_deref(), Some("Film & ąćęłńóśźż"));
    assert_eq!(
        iframe.embed_url,
        "https://player.vimeo.com/video/11223344?dnt=1"
    );

    let generic = parse_media_embed(
        "<iframe src=\"https://player.vimeo.com/video/11223344\" title=\"Vimeo video player\" />",
    )
    .expect("self-closing generic vimeo iframe");
    assert_eq!(generic.caption, None);
}

#[test]
fn parses_spotify_urls_all_kinds_and_rejects_video_macro() {
    let cases = [
        (
            "https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT?si=tracking",
            "track",
            "4cOdK2wGLETKBW3PvgPWqT",
            None,
            "https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT",
            "https://open.spotify.com/embed/track/4cOdK2wGLETKBW3PvgPWqT",
        ),
        (
            "https://open.spotify.com/album/1DFixLWuPkv3KT3TnV35m3",
            "album",
            "1DFixLWuPkv3KT3TnV35m3",
            None,
            "https://open.spotify.com/album/1DFixLWuPkv3KT3TnV35m3",
            "https://open.spotify.com/embed/album/1DFixLWuPkv3KT3TnV35m3",
        ),
        (
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M",
            "playlist",
            "37i9dQZF1DXcBWIGoYBM5M",
            None,
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M",
            "https://open.spotify.com/embed/playlist/37i9dQZF1DXcBWIGoYBM5M",
        ),
        (
            "https://open.spotify.com/intl-pl/episode/4cOdK2wGLETKBW3PvgPWqT?t=45",
            "episode",
            "4cOdK2wGLETKBW3PvgPWqT",
            Some(45),
            "https://open.spotify.com/episode/4cOdK2wGLETKBW3PvgPWqT?t=45",
            "https://open.spotify.com/embed/episode/4cOdK2wGLETKBW3PvgPWqT?t=45",
        ),
        (
            "https://open.spotify.com/show/5CfCWKI5pZ28U0uOzXkDHe",
            "show",
            "5CfCWKI5pZ28U0uOzXkDHe",
            None,
            "https://open.spotify.com/show/5CfCWKI5pZ28U0uOzXkDHe",
            "https://open.spotify.com/embed/show/5CfCWKI5pZ28U0uOzXkDHe",
        ),
        (
            "https://open.spotify.com/embed/track/37i9dQZF1DXcBWIGoYBM5M?utm_source=generator&autoplay=1",
            "track",
            "37i9dQZF1DXcBWIGoYBM5M",
            None,
            "https://open.spotify.com/track/37i9dQZF1DXcBWIGoYBM5M",
            "https://open.spotify.com/embed/track/37i9dQZF1DXcBWIGoYBM5M",
        ),
        (
            "https://open.spotify.com/embed-podcast/episode/4cOdK2wGLETKBW3PvgPWqT",
            "episode",
            "4cOdK2wGLETKBW3PvgPWqT",
            None,
            "https://open.spotify.com/episode/4cOdK2wGLETKBW3PvgPWqT",
            "https://open.spotify.com/embed/episode/4cOdK2wGLETKBW3PvgPWqT",
        ),
    ];

    for (raw, kind, id, start, canonical, embed) in cases {
        assert!(is_spotify_url(raw), "expected Spotify URL: {raw}");
        let parsed = parse_spotify_url(raw).unwrap_or_else(|| panic!("failed to parse {raw}"));
        assert_eq!(parsed.provider, MediaEmbedProvider::Spotify);
        assert!(parsed.provider.is_audio());
        assert!(!parsed.provider.is_video());
        assert!(!parsed.provider.supports_video_macro());
        assert_eq!(parsed.resource_kind, kind, "url={raw}");
        assert_eq!(parsed.item_id, id, "url={raw}");
        assert_eq!(parsed.start_seconds, start, "url={raw}");
        assert_eq!(parsed.canonical_url, canonical, "url={raw}");
        assert_eq!(parsed.embed_url, embed, "url={raw}");
        assert!(!parsed.embed_url.contains("autoplay=1"), "url={raw}");
    }

    let md = parse_media_embed_markdown_image(
        "![](https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT)",
    )
    .expect("spotify md");
    assert_eq!(md.provider, MediaEmbedProvider::Spotify);
    assert_eq!(md.caption, None);

    let wiki = parse_media_embed_markdown_image(
        "![[https://open.spotify.com/album/1DFixLWuPkv3KT3TnV35m3|Opis ąćęłńóśźż]]",
    )
    .expect("spotify wiki");
    assert_eq!(wiki.caption.as_deref(), Some("Opis ąćęłńóśźż"));

    let iframe = parse_media_embed_html(
        "<iframe src=\"https://open.spotify.com/embed/track/37i9dQZF1DXcBWIGoYBM5M?utm_source=generator\" title=\"Spotify Embed\"></iframe>",
    )
    .expect("spotify iframe");
    assert_eq!(iframe.caption, None);
    assert_eq!(iframe.source_kind, MediaEmbedSourceKind::Html);

    // Logseq {{video ...}} is rejected for audio-only Spotify.
    assert!(
        parse_media_embed_macro("{{video https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT}}")
            .is_none()
    );
    assert!(
        parse_media_embed("{{video https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT}}")
            .is_none()
    );
}

#[test]
fn parses_soundcloud_web_and_player_urls_and_strips_autoplay() {
    let web_track = parse_soundcloud_url("https://soundcloud.com/jan-kowalski/moj-utwor?si=abc")
        .expect("soundcloud track");
    assert_eq!(web_track.provider, MediaEmbedProvider::SoundCloud);
    assert!(web_track.provider.is_audio());
    assert!(!web_track.provider.supports_video_macro());
    assert_eq!(web_track.resource_kind, "track");
    assert_eq!(web_track.item_id, "jan-kowalski/moj-utwor");
    assert_eq!(
        web_track.canonical_url,
        "https://soundcloud.com/jan-kowalski/moj-utwor"
    );
    assert_eq!(
        web_track.embed_url,
        "https://w.soundcloud.com/player/?url=https%3A%2F%2Fsoundcloud.com%2Fjan-kowalski%2Fmoj-utwor&auto_play=false"
    );

    let web_set = parse_soundcloud_url("https://www.soundcloud.com/jan-kowalski/sets/album-zolw")
        .expect("soundcloud set");
    assert_eq!(web_set.resource_kind, "set");
    assert_eq!(web_set.item_id, "jan-kowalski/sets/album-zolw");
    assert_eq!(
        web_set.canonical_url,
        "https://soundcloud.com/jan-kowalski/sets/album-zolw"
    );

    let mobile = parse_soundcloud_url("https://m.soundcloud.com/artist_1/track-2")
        .expect("mobile soundcloud");
    assert_eq!(
        mobile.canonical_url,
        "https://soundcloud.com/artist_1/track-2"
    );

    let player_web = parse_soundcloud_url(
        "https://w.soundcloud.com/player/?url=https%3A%2F%2Fsoundcloud.com%2Fjan-kowalski%2Fmoj-utwor&auto_play=true",
    )
    .expect("player wrapping web url");
    assert_eq!(
        player_web.canonical_url,
        "https://soundcloud.com/jan-kowalski/moj-utwor"
    );
    assert!(player_web.embed_url.ends_with("&auto_play=false"));
    assert!(!player_web.embed_url.contains("auto_play=true"));

    let player_api_track = parse_soundcloud_url(
        "https://w.soundcloud.com/player/?url=https%3A//api.soundcloud.com/tracks/123456&auto_play=true",
    )
    .expect("player api track");
    assert_eq!(player_api_track.resource_kind, "track");
    assert_eq!(player_api_track.item_id, "tracks/123456");
    assert_eq!(
        player_api_track.embed_url,
        "https://w.soundcloud.com/player/?url=https%3A%2F%2Fapi.soundcloud.com%2Ftracks%2F123456&auto_play=false"
    );
    assert_eq!(player_api_track.canonical_url, player_api_track.embed_url);

    let player_api_playlist = parse_soundcloud_url(
        "https://w.soundcloud.com/player/?url=https%3A//api.soundcloud.com/playlists/789012&auto_play=true",
    )
    .expect("player api playlist");
    assert_eq!(player_api_playlist.resource_kind, "set");
    assert_eq!(player_api_playlist.item_id, "playlists/789012");
    assert!(is_soundcloud_url(
        "https://w.soundcloud.com/player/?url=https%3A//api.soundcloud.com/playlists/789012"
    ));

    let wiki = parse_media_embed_markdown_image(
        "![[https://soundcloud.com/jan-kowalski/sets/album-zolw|Album ąćęłńóśźż]]",
    )
    .expect("soundcloud wiki");
    assert_eq!(wiki.caption.as_deref(), Some("Album ąćęłńóśźż"));

    let iframe = parse_media_embed_html(
        "<iframe scrolling=\"no\" src=\"https://w.soundcloud.com/player/?url=https%3A//api.soundcloud.com/tracks/555666777&amp;auto_play=true\" title=\"SoundCloud\"></iframe>",
    )
    .expect("soundcloud iframe");
    assert_eq!(iframe.caption, None);
    assert!(!iframe.embed_url.contains("auto_play=true"));
    assert!(iframe.embed_url.ends_with("&auto_play=false"));

    // Logseq {{video ...}} is rejected for audio-only SoundCloud.
    assert!(
        parse_media_embed_macro("{{video https://soundcloud.com/jan-kowalski/moj-utwor}}")
            .is_none()
    );
}

#[test]
fn parses_loom_urls_markdown_macro_and_iframe() {
    let share = parse_loom_url(
        "https://www.loom.com/share/E5B8C04BCA094DD8A5507925AB887002?sid=xyz&t=45&autoplay=1",
    )
    .expect("loom share");
    assert_eq!(share.provider, MediaEmbedProvider::Loom);
    assert!(share.provider.is_video());
    assert!(share.provider.supports_video_macro());
    assert_eq!(share.resource_kind, "video");
    assert_eq!(share.item_id, "e5b8c04bca094dd8a5507925ab887002");
    assert_eq!(share.start_seconds, Some(45));
    assert_eq!(
        share.canonical_url,
        "https://www.loom.com/share/e5b8c04bca094dd8a5507925ab887002?t=45"
    );
    assert_eq!(
        share.embed_url,
        "https://www.loom.com/embed/e5b8c04bca094dd8a5507925ab887002?t=45"
    );
    assert!(!share.embed_url.contains("autoplay=1"));

    let embed = parse_loom_url("https://loom.com/embed/0123456789abcdef0123456789abcdef#t=1m5s")
        .expect("loom embed");
    assert_eq!(embed.start_seconds, Some(65));
    assert_eq!(
        embed.canonical_url,
        "https://www.loom.com/share/0123456789abcdef0123456789abcdef?t=65"
    );
    assert!(is_loom_url(
        "https://loom.com/embed/0123456789abcdef0123456789abcdef"
    ));

    let wiki = parse_media_embed_markdown_image(
        "![[https://www.loom.com/share/e5b8c04bca094dd8a5507925ab887002|Nagranie ąćęłńóśźż]]",
    )
    .expect("loom wiki");
    assert_eq!(wiki.caption.as_deref(), Some("Nagranie ąćęłńóśźż"));

    let macro_embed = parse_media_embed_macro(
        "{{video https://www.loom.com/share/e5b8c04bca094dd8a5507925ab887002}}",
    )
    .expect("loom macro");
    assert_eq!(macro_embed.source_kind, MediaEmbedSourceKind::Macro);
    assert_eq!(macro_embed.provider, MediaEmbedProvider::Loom);

    let generic_iframe = parse_media_embed_html(
        "<iframe src=\"https://www.loom.com/embed/0123456789abcdef0123456789abcdef\" title=\"Loom video player\"></iframe>",
    )
    .expect("loom iframe");
    assert_eq!(generic_iframe.caption, None);
    assert_eq!(generic_iframe.source_kind, MediaEmbedSourceKind::Html);
}

#[test]
fn rejects_hostile_urls_userinfo_ports_spoofed_hosts_and_invalid_ids() {
    let hostile_urls = [
        "",
        "javascript:alert(1)",
        "data:text/html,<script>alert(1)</script>",
        "ftp://vimeo.com/123456",
        // Userinfo credentials
        "https://user:pass@vimeo.com/123456",
        "https://user@open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT",
        "https://w.soundcloud.com/player/?url=https%3A%2F%2Fuser%40soundcloud.com%2Fa%2Fb",
        "https://user@www.loom.com/share/e5b8c04bca094dd8a5507925ab887002",
        // Explicit / non-standard ports
        "https://vimeo.com:8443/123456",
        "https://vimeo.com:443/123456",
        "https://open.spotify.com:80/track/4cOdK2wGLETKBW3PvgPWqT",
        "https://w.soundcloud.com/player/?url=https%3A%2F%2Fsoundcloud.com%3A8443%2Fa%2Fb",
        "https://www.loom.com:443/share/e5b8c04bca094dd8a5507925ab887002",
        // Disallowed or spoofed hosts
        "https://evil-vimeo.com/123456",
        "https://vimeo.com.evil.test/123456",
        "https://spotify.com/track/4cOdK2wGLETKBW3PvgPWqT",
        "https://sub.open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT",
        "https://api.soundcloud.com/tracks/123456",
        "https://w.soundcloud.com/player/?url=https%3A%2F%2Fevil.com%2Fa%2Fb",
        "https://w.soundcloud.com/player/?url=https%3A%2F%2Fw.soundcloud.com%2Fplayer%3Furl%3Dhttps%253A%252F%252Fsoundcloud.com%252Fa%252Fb",
        "https://notloom.com/share/e5b8c04bca094dd8a5507925ab887002",
        "https://loom.com\\@evil.com/share/e5b8c04bca094dd8a5507925ab887002",
        // Disallowed paths / kinds / IDs
        "https://vimeo.com/0",
        "https://vimeo.com/abc",
        "https://vimeo.com/123/evil.png",
        "https://vimeo.com/123456789012345678901",
        "https://open.spotify.com/artist/4cOdK2wGLETKBW3PvgPWqT",
        "https://open.spotify.com/track/short",
        "https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWq$",
        "https://open.spotify.com/embed-podcast/track/4cOdK2wGLETKBW3PvgPWqT",
        "https://soundcloud.com/artist",
        "https://soundcloud.com/discover/sets",
        "https://soundcloud.com/artist/likes",
        "https://soundcloud.com/assets/cover.png",
        "https://w.soundcloud.com/player/?url=https%3A//api.soundcloud.com/users/1",
        "https://w.soundcloud.com/player/?url=https%3A//soundcloud.com/a/b%00",
        "https://w.soundcloud.com/player/?url=https%ZZ//soundcloud.com/a/b",
        "https://www.loom.com/share/tooshort",
        "https://www.loom.com/share/zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
        "https://www.loom.com/spaces/e5b8c04bca094dd8a5507925ab887002",
    ];

    for raw in hostile_urls {
        assert!(!is_media_embed_url(raw), "should reject {raw}");
        assert!(parse_media_embed_url(raw).is_none(), "should reject {raw}");
    }

    // Oversized URL (> 4096 bytes)
    let huge_url = format!("https://vimeo.com/123456789?pad={}", "a".repeat(4096));
    assert!(parse_media_embed_url(&huge_url).is_none());
}

#[test]
fn rejects_malformed_nested_duplicate_src_trailing_and_oversized_html_and_markdown() {
    let hostile_html = [
        // Unclosed iframe
        "<iframe src=\"https://player.vimeo.com/video/123456789\">",
        // Duplicate src attributes
        "<iframe src=\"https://player.vimeo.com/video/123456789\" src=\"https://evil.example/\"></iframe>",
        // Nested script or tags inside iframe
        "<iframe src=\"https://player.vimeo.com/video/123456789\"><script>alert(1)</script></iframe>",
        "<iframe src=\"https://www.loom.com/embed/e5b8c04bca094dd8a5507925ab887002\"><b>x</b></iframe>",
        // Trailing markup after closing tag
        "<iframe src=\"https://open.spotify.com/embed/track/37i9dQZF1DXcBWIGoYBM5M\"></iframe><script>alert(1)</script>",
        "<iframe src=\"https://player.vimeo.com/video/123456789\"></iframe><div>extra</div>",
        // Self-closing with trailing text
        "<iframe src=\"https://player.vimeo.com/video/123456789\" />extra",
        // Disallowed host in iframe
        "<iframe src=\"https://evil.example/embed/123456789\"></iframe>",
    ];
    for raw in hostile_html {
        assert!(parse_media_embed_html(raw).is_none(), "should reject {raw}");
        assert!(parse_media_embed(raw).is_none(), "should reject {raw}");
    }

    // Oversized iframe (> 8192 bytes)
    let huge_iframe = format!(
        "<iframe src=\"https://player.vimeo.com/video/123456789\" title=\"{}\"></iframe>",
        "ż".repeat(4200)
    );
    assert!(huge_iframe.len() > 8192);
    assert!(parse_media_embed_html(&huge_iframe).is_none());

    // Trailing text after markdown, wiki, or macro embeds
    assert!(parse_media_embed_markdown_image("![](https://vimeo.com/123456789) extra").is_none());
    assert!(parse_media_embed_markdown_image("![[https://vimeo.com/123456789]] extra").is_none());
    assert!(parse_media_embed_macro("{{video https://vimeo.com/123456789 extra}}").is_none());
}
