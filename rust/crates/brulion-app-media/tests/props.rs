//! Property tests for `brulion-app-media`.

mod common;

use std::rc::Rc;

use brulion_app_media::engine::{ProberQueue, SurfaceId};
use brulion_app_media::host::{format_data_size, local_file_url};
use brulion_app_media::htmlmedia::{
    HtmlMediaChanges, HtmlMediaState, changes_between, duration_ms, is_loading, is_playing,
    media_mime_type,
};
use brulion_app_media::playback::MediaPlayback;
use brulion_app_media::recorder::{LEVEL_COUNT, VoiceRecorder, WavRecorderBackend};
use brulion_app_media::testing::{FakeEngine, FakeProber, MemoryMediaFs};
use brulion_media::{read_wav, to_pcm16};
use proptest::prelude::*;

proptest! {
    #[test]
    fn html_media_changes_reflexive_and_state_invariants(
        current_time in -1e6f64..1e6f64,
        duration_kind in 0u8..4,
        duration_val in 0.0f64..1e6f64,
        paused in any::<bool>(),
        ended in any::<bool>(),
        ready_state in 0i32..=4,
        error in 0i32..=5,
        video_width in 0i32..=4096,
        video_height in 0i32..=2160,
        has_source in any::<bool>(),
    ) {
        let duration = match duration_kind {
            0 => f64::NAN,
            1 => f64::INFINITY,
            2 => f64::NEG_INFINITY,
            _ => duration_val,
        };
        let state = HtmlMediaState {
            current_time,
            duration,
            paused,
            ended,
            ready_state,
            error,
            video_width,
            video_height,
        };
        prop_assert_eq!(changes_between(&state, &state), HtmlMediaChanges::default());
        if !duration.is_finite() {
            prop_assert_eq!(duration_ms(&state), -1);
        } else {
            prop_assert!(duration_ms(&state) >= 0);
        }
        if !has_source || error != 0 {
            prop_assert!(!is_loading(&state, has_source));
        }
        if paused || ended {
            prop_assert!(!is_playing(&state));
        }
    }

    #[test]
    fn media_mime_type_case_insensitive_and_valid(
        stem in "[a-zA-Z0-9 żółć_-]{1,20}",
        ext in "[a-zA-Z0-9]{0,6}",
    ) {
        let lower_name = if ext.is_empty() {
            stem.clone()
        } else {
            format!("{stem}.{}", ext.to_ascii_lowercase())
        };
        let upper_name = if ext.is_empty() {
            stem
        } else {
            format!("{stem}.{}", ext.to_ascii_uppercase())
        };
        let a = media_mime_type(&lower_name);
        let b = media_mime_type(&upper_name);
        prop_assert_eq!(a, b);
        prop_assert!(a.contains('/'));
    }

    #[test]
    fn playback_invariants_under_random_commands(
        ops in prop::collection::vec((0u8..10, -50_000i64..150_000i64), 1..60)
    ) {
        let fs = MemoryMediaFs::new();
        let (engine, engine_state) = FakeEngine::new();
        let (prober, _prober_state) = FakeProber::new();
        let mut player = MediaPlayback::with_backends(Box::new(engine), Box::new(prober), fs);
        player.set_poster_folder("");
        let url_a = local_file_url("/vault/a.mp3");
        let url_b = local_file_url("/vault/b.mp4");

        for (op, arg) in ops {
            match op {
                0 => player.play("a.mp3", &url_a, None, None),
                1 => {
                    engine_state.borrow_mut().video = true;
                    player.play("b.mp4", &url_b, Some(arg), Some(arg.saturating_add(5000)));
                }
                2 => player.pause(),
                3 => player.stop(),
                4 => player.seek(arg),
                5 => player.skip(arg / 10),
                6 => player.set_rate(arg as f64 / 10_000.0),
                7 => player.set_volume(arg as f64 / 100_000.0),
                8 => player.cycle_rate(),
                _ => {
                    let s = SurfaceId((arg.unsigned_abs() % 3) + 1);
                    if arg >= 0 {
                        player.attach_video("b.mp4", s);
                    } else {
                        player.detach_video(s);
                    }
                }
            }
            prop_assert!((0.25..=4.0).contains(&player.rate()));
            prop_assert!((0.0..=1.0).contains(&player.volume()));
            prop_assert!(player.position() >= 0);
            prop_assert!(player.position_of("a.mp3") >= 0);
            prop_assert!(player.position_of("b.mp4") >= 0);
            if player.path().is_empty() {
                prop_assert_eq!(player.views(), 0);
                prop_assert!(!player.playing());
            }
        }
    }

    #[test]
    fn recorder_levels_capped_and_wav_roundtrips(
        chunks in prop::collection::vec(prop::collection::vec(-1.0f32..1.0f32, 16..320), 1..70)
    ) {
        let fs = MemoryMediaFs::new();
        let clock = common::fixed_clock();
        let mut rec = VoiceRecorder::new(
            Box::new(WavRecorderBackend::new(Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>)),
            Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>,
            clock,
            "/tmp/prop-rec",
        );
        rec.set_wav_only(true);
        rec.use_feed(16_000, 1);
        rec.start();

        let mut prev_ms = 0;
        let mut total_samples = 0usize;
        for samples in &chunks {
            let pcm16 = to_pcm16(samples);
            rec.feed(&pcm16);
            total_samples += samples.len();
            prop_assert!(rec.levels().len() <= LEVEL_COUNT);
            prop_assert!((0.0..=1.0).contains(&rec.level()));
            prop_assert!(rec.duration_ms() >= prev_ms);
            prev_ms = rec.duration_ms();
        }
        rec.stop();
        if rec.duration_ms() > 0 {
            let bytes = fs.file_bytes(rec.file_path()).expect("wav written");
            let parsed = read_wav(&bytes).expect("valid wav");
            prop_assert_eq!(parsed.sample_rate, 16_000);
            prop_assert_eq!(parsed.channels, 1);
            prop_assert_eq!(parsed.samples.len(), total_samples);
        }
    }

    #[test]
    fn prober_queue_deduplicates_and_drains(
        ids in prop::collection::vec(0u8..8, 1..50)
    ) {
        let mut q = ProberQueue::new();
        let mut seen_order = Vec::new();
        for id in ids {
            let url = format!("file:///media/{id}.mp3");
            if q.enqueue(&url) {
                let _ = q.take_next();
            }
            if !seen_order.contains(&url) {
                seen_order.push(url);
            }
        }
        let mut drained = Vec::new();
        while let Some(cur) = q.finish_current() {
            drained.push(cur);
            let _ = q.take_next();
        }
        prop_assert!(q.is_empty());
        prop_assert_eq!(drained, seen_order);
    }

    #[test]
    fn format_data_size_never_panics(bytes in any::<i64>()) {
        let s = format_data_size(bytes);
        prop_assert!(!s.is_empty());
        prop_assert!(s.contains(' '));
    }
}
