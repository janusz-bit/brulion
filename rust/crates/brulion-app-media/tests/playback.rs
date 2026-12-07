//! Port of `tests/app/media/tst_media_playback.cpp` (11/11 functions + 2 extra edge tests).

use std::cell::RefCell;
use std::rc::Rc;

use brulion_app_media::engine::{MediaInfo, NoMediaEngine, NoMediaProber, SurfaceId, VideoSize};
use brulion_app_media::host::{MediaFs, local_file_url};
use brulion_app_media::playback::{MediaInfoState, MediaPlayback, PlaybackEvent};
use brulion_app_media::testing::{
    FakeEngine, FakeEngineState, FakeProber, FakeProberState, MemoryMediaFs,
};

fn file_url(name: &str) -> String {
    local_file_url(&format!("/notatki/assets/{name}"))
}

fn make_player(
    fs: Rc<MemoryMediaFs>,
) -> (
    MediaPlayback,
    Rc<RefCell<FakeEngineState>>,
    Rc<RefCell<FakeProberState>>,
) {
    let (engine, engine_state) = FakeEngine::new();
    let (prober, prober_state) = FakeProber::new();
    let mut player = MediaPlayback::with_backends(Box::new(engine), Box::new(prober), fs);
    player.set_poster_folder("");
    (player, engine_state, prober_state)
}

#[test]
fn no_engine_until_something_is_played() {
    let fs = MemoryMediaFs::new();
    let mut player = MediaPlayback::new(
        true,
        Box::new(|| Box::new(NoMediaEngine)),
        Box::new(|| Box::new(NoMediaProber)),
        fs,
    );
    player.set_poster_folder("");
    assert!(!player.engine_made());
    assert!(player.available());
    assert_eq!(player.path(), "");
    assert!(!player.playing());
    assert!(!player.loading());
    assert!(!player.has_video());
    assert_eq!(player.position(), 0);
    assert_eq!(player.duration(), -1);
    assert_eq!(player.error(), "");
    assert_eq!(player.position_of("assets/Wykład żółwia.mp3"), 0);
    player.set_rate(1.5);
    player.set_volume(0.4);
    player.set_muted(true);
    assert!((player.rate() - 1.5).abs() < 1e-12);
    assert!((player.volume() - 0.4).abs() < 1e-12);
    assert!(player.muted());
    player.pause();
    player.stop();
    player.seek(5000);
    player.skip(1000);
    player.add_view("assets/Wykład żółwia.mp3");
    player.remove_view("assets/Wykład żółwia.mp3");
    player.attach_video("assets/film.mp4", SurfaceId(1));
    player.detach_video(SurfaceId(1));
    assert_eq!(player.info("", "").state, MediaInfoState::Unknown);
    assert_eq!(
        player.info("assets/film.mp4", "").state,
        MediaInfoState::Unknown
    );
    assert!(!player.engine_made());
}

#[test]
fn unavailable_engine_emits_available_changed() {
    let fs = MemoryMediaFs::new();
    let mut player = MediaPlayback::new(
        true,
        Box::new(|| Box::new(NoMediaEngine)),
        Box::new(|| Box::new(NoMediaProber)),
        fs,
    );
    assert!(player.available());
    player.play("assets/a.mp3", &file_url("a.mp3"), None, None);
    assert!(player.engine_made());
    assert!(!player.available());
    let events = player.take_events();
    assert!(events.contains(&PlaybackEvent::AvailableChanged));
}

#[test]
fn one_at_a_time() {
    let fs = MemoryMediaFs::new();
    let (mut player, engine, _prober) = make_player(fs);
    let a = "assets/Wykład żółwia.mp3";
    let b = "assets/Nagranie 2026-11-20 18.30.m4a";
    let url_a = file_url("Wykład żółwia.mp3");
    let url_b = file_url("Nagranie 2026-11-20 18.30.m4a");

    assert!(player.available());
    assert_eq!(player.path(), "");
    assert_eq!(player.duration(), -1);

    player.play(a, &url_a, None, None);
    assert_eq!(player.path(), a);
    assert_eq!(player.title(), "Wykład żółwia.mp3");
    assert!(player.playing());
    assert_eq!(engine.borrow().source, url_a);
    let events = player.take_events();
    assert!(events.contains(&PlaybackEvent::SourceChanged));

    engine.borrow_mut().advance(12_000);
    player.poll_engine();
    assert_eq!(player.position(), 12_000);

    // Another file: the first pauses and keeps its place.
    player.play(b, &url_b, None, None);
    assert_eq!(player.path(), b);
    assert!(player.playing());
    assert_eq!(engine.borrow().pos, 0);
    assert_eq!(player.position_of(a), 12_000);

    engine.borrow_mut().advance(3000);
    player.poll_engine();
    player.pause();
    assert!(!player.playing());
    assert_eq!(player.position_of(b), 3000);

    // Back to the first: resumes where it was left.
    player.play(a, &url_a, None, None);
    assert_eq!(engine.borrow().pos, 12_000);
    assert_eq!(player.position_of(b), 3000);

    // toggle(): pauses the playing file, plays it again.
    player.toggle(a, &url_a, None, None);
    assert!(!player.playing());
    player.toggle(a, &url_a, None, None);
    assert!(player.playing());

    // Played to the end: starts from 0 next time and forgets saved position.
    let _ = player.take_events();
    engine.borrow_mut().finish();
    player.poll_engine();
    let ended: Vec<_> = player
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, PlaybackEvent::Ended(_)))
        .collect();
    assert_eq!(ended, [PlaybackEvent::Ended(a.to_owned())]);
    assert_eq!(player.position_of(a), 60_000);
    player.play(a, &url_a, None, None);
    assert_eq!(engine.borrow().pos, 0);
}

#[test]
fn stop_forgets_the_source() {
    let fs = MemoryMediaFs::new();
    let (mut player, engine, _prober) = make_player(fs);
    let url = file_url("a.ogg");
    player.play("a.ogg", &url, None, None);
    engine.borrow_mut().advance(5000);
    player.poll_engine();
    player.stop();
    assert_eq!(player.path(), "");
    assert!(!player.playing());
    assert_eq!(engine.borrow().source, "");
    assert_eq!(player.position_of("a.ogg"), 5000);
    player.stop(); // nothing loaded: no-op
}

#[test]
fn fragments() {
    let fs = MemoryMediaFs::new();
    let (mut player, engine, _prober) = make_player(fs);
    let url_w = file_url("w.mp3");
    let url_x = file_url("x.mp3");

    // #t=10,20: starts at 10 s, pauses at 20 s; playing again restarts from 10 s.
    player.play("w.mp3", &url_w, Some(10_000), Some(20_000));
    assert_eq!(engine.borrow().pos, 10_000);
    assert_eq!(player.end_position(), 20_000);

    engine.borrow_mut().advance(15_000);
    player.poll_engine();
    assert!(player.playing());

    let _ = player.take_events();
    engine.borrow_mut().advance(20_040);
    player.poll_engine();
    assert!(!player.playing());
    assert_eq!(engine.borrow().pos, 20_000);
    let ended_count = player
        .take_events()
        .iter()
        .filter(|e| matches!(e, PlaybackEvent::Ended(_)))
        .count();
    assert_eq!(ended_count, 1);

    player.play("w.mp3", &url_w, Some(10_000), Some(20_000));
    assert_eq!(engine.borrow().pos, 10_000);
    assert!(player.playing());

    // Seeking past the fragment's end lets it play on.
    player.seek(30_000);
    assert_eq!(player.end_position(), -1);
    engine.borrow_mut().advance(31_000);
    player.poll_engine();
    assert!(player.playing());

    // Another embed of the same file at another moment.
    player.play("w.mp3", &url_w, Some(5000), None);
    assert_eq!(engine.borrow().pos, 5000);

    // An end not after the start is ignored.
    player.play("x.mp3", &url_x, Some(8000), Some(8000));
    assert_eq!(player.end_position(), -1);
}

#[test]
fn play_at_clears_fragment_end() {
    let fs = MemoryMediaFs::new();
    let (mut player, engine, _prober) = make_player(fs);
    let url = file_url("wykład.m4a");
    player.play("wykład.m4a", &url, Some(10_000), Some(20_000));
    assert_eq!(player.end_position(), 20_000);
    player.play_at("wykład.m4a", &url, 15_000);
    assert_eq!(player.end_position(), -1);
    assert_eq!(engine.borrow().pos, 15_000);
    assert!(player.playing());
}

#[test]
fn seek_and_skip() {
    let fs = MemoryMediaFs::new();
    let (mut player, engine, _prober) = make_player(fs);
    player.seek(1000); // nothing loaded
    player.play("a.ogg", &file_url("a.ogg"), None, None);
    player.seek(-500);
    assert_eq!(engine.borrow().pos, 0);
    player.seek(90_000);
    assert_eq!(engine.borrow().pos, 60_000);
    player.seek(20_000);
    player.skip(10_000);
    assert_eq!(engine.borrow().pos, 30_000);
    player.skip(-40_000);
    assert_eq!(engine.borrow().pos, 0);
}

#[test]
fn speed_and_volume() {
    let fs = MemoryMediaFs::new();
    let (mut player, engine, _prober) = make_player(fs);
    assert!((player.rate() - 1.0).abs() < 1e-12);
    player.cycle_rate();
    assert!((player.rate() - 1.25).abs() < 1e-12);
    player.set_rate(2.0);
    player.cycle_rate();
    assert!((player.rate() - 0.5).abs() < 1e-12);
    assert!((engine.borrow().rate_set - 0.5).abs() < 1e-12);
    player.set_rate(100.0);
    assert!((player.rate() - 4.0).abs() < 1e-12);
    assert_eq!(MediaPlayback::rates().len(), 7);
    assert!(MediaPlayback::rate_text(1.5).ends_with('×'));
    assert!(MediaPlayback::rate_text(1.5).starts_with('1'));

    // A file loaded later receives current rate, volume, and mute.
    player.set_rate(1.5);
    player.set_volume(0.3);
    player.set_muted(true);
    player.play("a.ogg", &file_url("a.ogg"), None, None);
    assert!((engine.borrow().rate_set - 1.5).abs() < 1e-12);
    assert!((engine.borrow().volume_set - 0.3).abs() < 1e-12);
    assert!(engine.borrow().muted_set);

    // Turning volume up unmutes.
    player.set_volume(0.6);
    assert!(!player.muted());
    assert!(!engine.borrow().muted_set);
    player.set_volume(-2.0);
    assert!(player.volume().abs() < 1e-12);
}

#[test]
fn video_surfaces() {
    let fs = MemoryMediaFs::new();
    let (mut player, engine, _prober) = make_player(fs);
    let embed = SurfaceId(1);
    let fullscreen = SurfaceId(2);
    let other = SurfaceId(3);
    let stranger = SurfaceId(4);
    engine.borrow_mut().video = true;

    // Embed surface attached before loading gets the picture once loaded.
    player.attach_video("film.mp4", embed);
    assert_eq!(engine.borrow().output, None);
    player.play("film.mp4", &file_url("film.mp4"), None, None);
    assert_eq!(engine.borrow().output, Some(embed));

    // Fullscreen overlay wins...
    player.attach_video("film.mp4", fullscreen);
    assert_eq!(engine.borrow().output, Some(fullscreen));
    // ...and hands the picture back when closed, still playing.
    player.detach_video(fullscreen);
    assert_eq!(engine.borrow().output, Some(embed));
    assert!(player.playing());

    // Last surface goes (block scrolled away): video pauses.
    player.detach_video(embed);
    assert_eq!(engine.borrow().output, None);
    assert!(!player.playing());
    assert_eq!(player.path(), "film.mp4");

    // Surface for another file does not take this file's picture.
    player.attach_video("inny.mp4", other);
    assert_eq!(engine.borrow().output, None);

    // Detaching an unattached surface changes nothing.
    player.detach_video(stranger);
}

#[test]
fn sound_plays_on_unseen() {
    let fs = MemoryMediaFs::new();
    let (mut player, engine, _prober) = make_player(fs);
    let surface = SurfaceId(1);
    engine.borrow_mut().video = false;
    player.attach_video("a.ogg", surface);
    player.play("a.ogg", &file_url("a.ogg"), None, None);
    player.detach_video(surface);
    assert!(player.playing());
}

#[test]
fn views() {
    let fs = MemoryMediaFs::new();
    let (mut player, _engine, _prober) = make_player(fs);
    player.add_view("a.ogg");
    player.add_view("a.ogg");
    player.add_view("b.ogg");
    assert_eq!(player.views(), 0); // nothing loaded
    player.play("a.ogg", &file_url("a.ogg"), None, None);
    assert_eq!(player.views(), 2);
    player.remove_view("a.ogg");
    assert_eq!(player.views(), 1);
    player.remove_view("a.ogg");
    assert_eq!(player.views(), 0);
    player.remove_view("a.ogg"); // one too many: no-op
    assert_eq!(player.views(), 0);
    player.play("b.ogg", &file_url("b.ogg"), None, None);
    assert_eq!(player.views(), 1);
    player.add_view("");
    assert!(player.take_events().contains(&PlaybackEvent::ViewsChanged));
    player.stop();
    assert_eq!(player.views(), 0);
}

#[test]
fn info_and_posters() {
    let fs = MemoryMediaFs::new();
    let local = "/tmp/files/Wycieczka.mp4";
    fs.add_file(local, b"fake", 1_700_000_000_000);
    let url = local_file_url(local);

    let (mut player, engine, prober) = make_player(Rc::clone(&fs));
    player.set_poster_folder("/tmp/posters");

    assert_eq!(player.info("", &url).state, MediaInfoState::Unknown);
    assert_eq!(
        player.info("assets/Wycieczka.mp4", "").state,
        MediaInfoState::Unknown
    );

    let _ = player.take_events();
    let i = player.info("assets/Wycieczka.mp4", &url);
    assert_eq!(i.state, MediaInfoState::Loading);
    assert_eq!(prober.borrow().asked, std::slice::from_ref(&url));
    // Asked again while loading: probed only once.
    let _ = player.info("assets/Wycieczka.mp4", &url);
    assert_eq!(prober.borrow().asked.len(), 1);

    let png_stub = b"\x89PNG\r\n\x1a\nfake-poster".to_vec();
    let media = MediaInfo {
        ok: true,
        error: String::new(),
        duration_ms: 6000,
        has_video: true,
        video_size: VideoSize::new(640, 360),
        poster_png: Some(png_stub.clone()),
    };
    prober.borrow_mut().answer(url.clone(), media.clone());
    player.poll_prober();

    let info_events: Vec<_> = player
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, PlaybackEvent::InfoChanged(_)))
        .collect();
    assert_eq!(
        info_events,
        [PlaybackEvent::InfoChanged(
            "assets/Wycieczka.mp4".to_owned()
        )]
    );

    let i = player.info("assets/Wycieczka.mp4", &url);
    assert_eq!(i.state, MediaInfoState::Ready);
    assert_eq!(i.duration_ms, 6000);
    assert!(i.has_video);
    assert_eq!(i.width, 640);
    assert_eq!(i.height, 360);
    let parsed_poster = brulion_qurl::Url::new(&i.poster);
    assert!(parsed_poster.is_local_file());
    assert_eq!(
        fs.file_bytes(&parsed_poster.to_local_file()),
        Some(png_stub)
    );

    // Duration shows from info() before engine reports it.
    engine.borrow_mut().dur = -1;
    player.play("assets/Wycieczka.mp4", &url, None, None);
    assert_eq!(player.duration(), 6000);

    // Another run: cached poster on disk is available immediately while re-probing.
    let (mut player2, _engine2, prober2) = make_player(Rc::clone(&fs));
    player2.set_poster_folder("/tmp/posters");
    let i = player2.info("assets/Wycieczka.mp4", &url);
    assert_eq!(i.state, MediaInfoState::Loading);
    assert!(brulion_qurl::Url::new(&i.poster).is_local_file());

    // A broken file.
    let broken = MediaInfo {
        ok: false,
        error: "not a file this device plays".to_owned(),
        ..MediaInfo::default()
    };
    prober2.borrow_mut().answer(url.clone(), broken.clone());
    player2.poll_prober();
    let i = player2.info("assets/Wycieczka.mp4", &url);
    assert_eq!(i.state, MediaInfoState::Failed);
    assert_eq!(i.error, broken.error);

    // forget(): probes again on next ask.
    player2.forget("assets/Wycieczka.mp4");
    assert_eq!(
        player2.info("assets/Wycieczka.mp4", &url).state,
        MediaInfoState::Loading
    );

    // An answer nobody asked for is ignored.
    let rev_before = player2.info_revision();
    prober2
        .borrow_mut()
        .answer(local_file_url("/nic.mp3"), media);
    player2.poll_prober();
    assert_eq!(player2.info_revision(), rev_before);
    assert!(fs.exists(&parsed_poster.to_local_file()));
}

#[test]
fn texts() {
    assert_eq!(MediaPlayback::time_text(83_000, -1), "1:23");
    assert_eq!(MediaPlayback::time_text(83_000, 3_600_000), "0:01:23");
    assert_eq!(
        MediaPlayback::moment_link("Wykład żółwia.mp3", 83_700),
        "[[Wykład żółwia.mp3#t=83]]"
    );
    assert_eq!(MediaPlayback::moment_link("a.ogg", 400), "[[a.ogg]]");
}
