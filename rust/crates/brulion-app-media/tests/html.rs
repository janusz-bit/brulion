//! Port of `tests/app/media/tst_media_html.cpp` (4/4 functions, every row).

use brulion_app_media::htmlmedia::{
    HtmlMediaChanges, HtmlMediaState, changes_between, duration_ms, error_text, has_picture,
    is_loading, is_playing, media_mime_type, position_ms, recording_type_of,
};

#[test]
fn state_read() {
    let mut s = HtmlMediaState::default();
    assert_eq!(position_ms(&s), 0);
    assert_eq!(duration_ms(&s), -1); // NaN: no metadata yet
    assert!(is_loading(&s, true));
    assert!(!is_loading(&s, false)); // no file: nothing loads
    assert!(!is_playing(&s));
    assert!(!has_picture(&s));

    s.duration = f64::INFINITY; // a stream
    assert_eq!(duration_ms(&s), -1);

    s.duration = 61.2345;
    assert_eq!(duration_ms(&s), 61_235);
    s.current_time = 1.0004;
    assert_eq!(position_ms(&s), 1000);

    s.ready_state = 1; // HAVE_METADATA: still nothing to play
    assert!(is_loading(&s, true));
    s.ready_state = 2; // HAVE_CURRENT_DATA
    assert!(!is_loading(&s, true));

    s.paused = false;
    assert!(is_playing(&s));
    s.ended = true; // an element at its end is not paused, yet plays nothing
    assert!(!is_playing(&s));

    s.video_width = 640;
    s.video_height = 360;
    assert!(has_picture(&s));
    s.video_height = 0;
    assert!(!has_picture(&s));

    // An error: not loading any more, its words.
    let s = HtmlMediaState {
        error: 4,
        ..HtmlMediaState::default()
    };
    assert!(!is_loading(&s, true));
    assert!(error_text(s.error).contains("format"));
    assert_eq!(error_text(0), "");
    assert!(!error_text(1).is_empty());
    assert!(!error_text(2).is_empty());
    assert!(!error_text(3).is_empty());
    assert!(!error_text(99).is_empty());
}

#[test]
fn changes() {
    let a = HtmlMediaState::default();
    let mut b = a;
    assert_eq!(changes_between(&a, &b), HtmlMediaChanges::default());

    b.current_time = 0.5;
    let c = changes_between(&a, &b);
    assert!(c.position);
    assert!(!c.duration && !c.state && !c.picture && !c.ended && !c.error);

    // Less than a millisecond: no change reported.
    b = a;
    b.current_time = 0.0002;
    assert!(!changes_between(&a, &b).position);

    b = a;
    b.duration = 12.0;
    assert!(changes_between(&a, &b).duration);
    assert!(!changes_between(&b, &b).duration);
    assert!(!changes_between(&a, &a).duration); // NaN to NaN

    b = a;
    b.paused = false;
    assert!(changes_between(&a, &b).state);

    b = a;
    b.ready_state = 4;
    assert!(changes_between(&a, &b).state);

    b = a;
    b.video_width = 2;
    b.video_height = 2;
    assert!(changes_between(&a, &b).picture);

    b = a;
    b.ended = true;
    let c = changes_between(&a, &b);
    assert!(c.ended);
    assert!(c.state);
    assert!(!changes_between(&b, &b).ended); // reported once, when it gets there
    assert!(!changes_between(&b, &a).ended);

    b = a;
    b.error = 3;
    let c = changes_between(&a, &b);
    assert!(c.error);
    assert!(c.state);
}

#[test]
fn mime_types() {
    let rows = [
        ("Nagranie żółwia.MP3", "audio/mpeg"),
        ("a.m4a", "audio/mp4"),
        ("a.aac", "audio/aac"),
        ("a.ogg", "audio/ogg"),
        ("a.oga", "audio/ogg"),
        ("a.opus", "audio/ogg"),
        ("a.wav", "audio/wav"),
        ("a.flac", "audio/flac"),
        ("a.weba", "audio/webm"),
        ("a.webm", "video/webm"),
        ("film.mp4", "video/mp4"),
        ("film.m4v", "video/mp4"),
        ("film.mov", "video/quicktime"),
        ("film.ogv", "video/ogg"),
        ("a.xyz", "application/octet-stream"),
        ("README", "application/octet-stream"),
        ("folder.mp3/README", "application/octet-stream"),
    ];
    for (file, want) in rows {
        assert_eq!(media_mime_type(file), want, "{file}");
    }
}

#[test]
fn recording_type() {
    let pick = |supported: &[&str]| recording_type_of(|mime| supported.contains(&mime));

    let t = pick(&["audio/mp4", "audio/webm;codecs=opus"]);
    assert_eq!(t.mime, "audio/mp4");
    assert_eq!(t.extension, "m4a");

    let t = pick(&["audio/webm;codecs=opus", "audio/ogg;codecs=opus"]);
    assert_eq!(t.mime, "audio/webm;codecs=opus");
    assert_eq!(t.extension, "webm");

    let t = pick(&["audio/ogg;codecs=opus"]);
    assert_eq!(t.extension, "ogg");

    let t = pick(&[]);
    assert!(t.mime.is_empty());
    assert!(t.extension.is_empty());
    assert!(t.is_empty());
}
