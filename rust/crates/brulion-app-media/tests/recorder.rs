//! Port of UI-free tests from `tests/app/media/tst_media_engine.cpp` (`decodesWav`, `probesAQueue`
//! queue semantics, `records` (WAV), `systemRecords`, `encodedAfterwards`, `cancelledWhileEncoding`,
//! `cancels`, `nothingRecorded`) plus locked-file retry, permission denial, test voice, and
//! duplicate-minute file naming.

mod common;

use std::f64::consts::PI;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

use brulion_app_media::engine::{ProberQueue, decode_wav_only};
use brulion_app_media::host::MediaFs;
use brulion_app_media::recorder::{
    LEVEL_COUNT, NoRecorderBackend, RecorderEvent, RecorderState, VoiceRecorder,
    WavRecorderBackend, system_records, test_voice_chunk,
};
use brulion_app_media::testing::{MemoryMediaFs, ScriptedWavEncoder};
use brulion_media::{Pcm, SPEECH_SAMPLE_RATE, read_wav, to_pcm16, wav_file};

fn tone(hz: f64, rate: i32, channels: i32, seconds: f64) -> Pcm {
    let frames = (seconds * f64::from(rate)) as usize;
    let ch = channels as usize;
    let mut samples = vec![0.0f32; frames * ch];
    for (f, frame) in samples.chunks_exact_mut(ch).enumerate() {
        let v = 0.4f32 * (2.0 * PI * hz * f as f64 / f64::from(rate)).sin() as f32;
        frame.fill(v);
    }
    Pcm {
        sample_rate: rate,
        channels,
        samples,
    }
}

fn strongest(samples: &[f32], candidates: &[f64]) -> f64 {
    let mut best = 0.0;
    let mut best_power = -1.0;
    for &hz in candidates {
        let mut re = 0.0f64;
        let mut im = 0.0f64;
        for (i, &s) in samples.iter().enumerate() {
            let a = 2.0 * PI * hz * i as f64 / f64::from(SPEECH_SAMPLE_RATE);
            re += f64::from(s) * a.cos();
            im += f64::from(s) * a.sin();
        }
        let power = re * re + im * im;
        if power > best_power {
            best_power = power;
            best = hz;
        }
    }
    best
}

fn feed_tone(recorder: &mut VoiceRecorder, hz: f64, seconds: f64) {
    let pcm = tone(hz, 48_000, 1, seconds);
    let bytes = to_pcm16(&pcm.samples);
    let piece = 48_000 / 10 * 2; // 100 ms
    for chunk in bytes.chunks(piece) {
        recorder.feed(chunk);
    }
}

#[test]
fn decodes_wav_and_keeps_pitch() {
    let fs = MemoryMediaFs::new();
    let wav_path = "/tmp/ton żółwia 440 Hz.wav";
    fs.add_file(wav_path, &wav_file(&tone(440.0, 44_100, 2, 2.0)), 0);

    let samples = decode_wav_only(wav_path, &*fs, None).expect("decoded wav");
    assert!((samples.len() as isize - (2 * SPEECH_SAMPLE_RATE) as isize).abs() < 100);
    assert!((strongest(&samples, &[220.0, 330.0, 440.0, 550.0, 880.0]) - 440.0).abs() < 1e-9);

    // Cancelled before read.
    let cancel = AtomicBool::new(true);
    assert_eq!(
        decode_wav_only(wav_path, &*fs, Some(&cancel)).unwrap_err(),
        "stopped"
    );

    // Missing file error names the file name.
    assert_eq!(
        decode_wav_only("/tmp/brak.wav", &*fs, None).unwrap_err(),
        "cannot read brak.wav"
    );

    // Non-WAV file reports WAV-only error.
    fs.add_file("/tmp/zepsuty.mp3", b"xxxxxxxxxxxx", 0);
    let err = decode_wav_only("/tmp/zepsuty.mp3", &*fs, None).unwrap_err();
    assert!(err.contains("only WAV"), "{err}");
}

#[test]
fn prober_queue_deduplicates_in_order() {
    let mut q = ProberQueue::new();
    let files: Vec<String> = (1..=4)
        .map(|i| format!("file:///tmp/kolejka {i}.wav"))
        .collect();
    assert!(q.enqueue(&files[0]));
    assert!(!q.enqueue(&files[1])); // already queued an item; wait until started
    assert_eq!(q.take_next(), Some(files[0].as_str()));
    assert!(!q.enqueue(&files[0])); // duplicate of active
    assert!(!q.enqueue(&files[2]));
    assert!(!q.enqueue(&files[3]));
    assert!(!q.enqueue(&files[1])); // duplicate of queued
    assert_eq!(q.pending_len(), 3);

    let mut order = Vec::new();
    while let Some(done) = q.finish_current() {
        order.push(done);
        let _ = q.take_next();
    }
    assert_eq!(order, files);
    assert!(q.is_empty());
}

#[test]
fn records_wav_with_pause_and_keeps_pitch() {
    let fs = MemoryMediaFs::new();
    let clock = common::fixed_clock();
    let mut recorder = VoiceRecorder::new(
        Box::new(WavRecorderBackend::new(
            Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>
        )),
        Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>,
        clock,
        "/tmp/nagrania",
    );
    recorder.set_name_prefix("Nagranie");
    recorder.use_feed(48_000, 1);
    recorder.set_wav_only(true);
    let _ = recorder.take_events();

    recorder.start();
    assert_eq!(recorder.state(), RecorderState::Recording);
    assert_eq!(recorder.format(), "wav");
    assert!(recorder.file_path().contains("/Nagranie "));
    assert!(recorder.file_path().ends_with(".wav"));

    feed_tone(&mut recorder, 440.0, 1.5);
    assert!(recorder.level() > 0.5);
    assert!((10..=LEVEL_COUNT).contains(&recorder.levels().len()));

    // Paused: incoming samples are ignored.
    recorder.pause();
    assert_eq!(recorder.state(), RecorderState::Paused);
    feed_tone(&mut recorder, 880.0, 1.0);
    recorder.resume();
    feed_tone(&mut recorder, 440.0, 1.0);
    assert!((recorder.duration_ms() - 2500).abs() < 50);

    let _ = recorder.take_events();
    recorder.stop();
    let events = recorder.take_events();
    assert_eq!(recorder.state(), RecorderState::Done);
    let finished_path = events
        .iter()
        .find_map(|e| match e {
            RecorderEvent::Finished(p) => Some(p.as_str()),
            _ => None,
        })
        .expect("finished event");
    assert_eq!(finished_path, recorder.file_path());
    assert!(fs.file_stat(finished_path).expect("saved wav").size > 1000);

    // Written WAV decodes cleanly and holds only the 440 Hz tone (not the paused 880 Hz).
    let pcm = read_wav(&fs.file_bytes(finished_path).unwrap()).expect("valid wav");
    assert!((pcm.duration_ms() - 2500).abs() < 50);
    let samples = decode_wav_only(finished_path, &*fs, None).expect("decode wav");
    assert!((strongest(&samples, &[220.0, 440.0, 660.0, 880.0]) - 440.0).abs() < 1e-9);
}

#[test]
fn system_records_rows() {
    let rows = [
        ("no buffer input", false, false, false, false, true),
        ("text while recording", false, false, false, true, false),
        ("an encoder", true, false, false, false, false),
        ("WAV asked for", false, true, false, false, false),
        ("the test feed", false, false, true, false, false),
    ];
    for (name, encoder_opened, wav_only, fed, samples_wanted, want) in rows {
        assert_eq!(
            system_records(encoder_opened, wav_only, fed, samples_wanted),
            want,
            "{name}"
        );
    }
}

#[test]
fn encoded_afterwards_rows() {
    let rows = [
        ("works", "m4a", Some(b"ftypM4A ".to_vec()), true),
        ("fails", "wav", Some(b"ftypM4A ".to_vec()), false),
        ("empty", "wav", Some(Vec::new()), true),
        ("none", "wav", None, true),
    ];

    for (mode, want_format, write_bytes, says_ok) in rows {
        let fs = MemoryMediaFs::new();
        let clock = common::fixed_clock();
        let folder = format!("/tmp/bez wejścia {mode}");
        let mut recorder = VoiceRecorder::new(
            Box::new(WavRecorderBackend::new(
                Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>
            )),
            Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>,
            clock,
            &folder,
        );
        recorder.use_feed(48_000, 1);
        recorder.set_buffer_input(false);
        recorder.set_samples_wanted(true);

        let enc_state = if mode == "none" {
            None
        } else {
            let (enc, state) = ScriptedWavEncoder::new(
                Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>,
                write_bytes,
            );
            recorder.set_wav_encoder(Some(Box::new(enc)));
            Some(state)
        };

        recorder.start();
        assert_eq!(recorder.format(), "wav");
        assert!(recorder.metered());
        let wav = recorder.file_path().to_owned();
        feed_tone(&mut recorder, 440.0, 1.0);

        let heard_samples: usize = recorder
            .take_events()
            .into_iter()
            .map(|e| match e {
                RecorderEvent::Samples { samples, .. } => samples.len(),
                _ => 0,
            })
            .sum();
        assert_eq!(heard_samples, 48_000);

        recorder.stop();
        if let Some(state) = &enc_state {
            assert_eq!(recorder.state(), RecorderState::Saving);
            let req = state.borrow().requests[0].clone();
            assert_eq!(req.wav, wav);
            assert_eq!(req.m4a, format!("{}m4a", &wav[..wav.len() - 3]));
            recorder.on_wav_encoded(
                &req.wav,
                &req.m4a,
                says_ok,
                if says_ok { "" } else { "no AAC encoder" },
            );
        }

        assert_eq!(recorder.state(), RecorderState::Done, "{mode}");
        assert_eq!(recorder.format(), want_format, "{mode}");
        let file = recorder.file_path().to_owned();
        assert!(file.ends_with(&format!(".{want_format}")), "{mode}: {file}");
        assert!(fs.file_stat(&file).expect("output exists").size > 0);
        assert_eq!(fs.exists(&wav), want_format == "wav", "{mode}");
        assert_eq!(fs.file_count_in(&folder), 1, "{mode}");

        // Next recording starts fresh with a distinct file path.
        recorder.start();
        assert_eq!(recorder.duration_ms(), 0);
        assert_eq!(recorder.format(), "wav");
        assert_ne!(recorder.file_path(), file);
        recorder.cancel();
    }
}

#[test]
fn cancelled_while_encoding() {
    let fs = MemoryMediaFs::new();
    let clock = common::fixed_clock();
    let folder = "/tmp/anulowane w trakcie";
    let mut recorder = VoiceRecorder::new(
        Box::new(WavRecorderBackend::new(
            Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>
        )),
        Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>,
        clock,
        folder,
    );
    let (enc, enc_state) = ScriptedWavEncoder::new(
        Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>,
        Some(b"ftypM4A ".to_vec()),
    );
    recorder.set_wav_encoder(Some(Box::new(enc)));
    recorder.use_feed(48_000, 1);
    recorder.set_buffer_input(false);
    recorder.set_samples_wanted(true);

    recorder.start();
    feed_tone(&mut recorder, 440.0, 0.5);
    recorder.stop();
    assert_eq!(recorder.state(), RecorderState::Saving);
    let req = enc_state.borrow().requests[0].clone();

    recorder.cancel();
    recorder.on_wav_encoded(&req.wav, &req.m4a, true, "");
    assert_eq!(recorder.state(), RecorderState::Idle);
    assert_eq!(fs.file_count_in(folder), 0);
}

#[test]
fn cancels_and_retries_locked_file() {
    let fs = MemoryMediaFs::new();
    let clock = common::fixed_clock();
    let mut recorder = VoiceRecorder::new(
        Box::new(WavRecorderBackend::new(
            Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>
        )),
        Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>,
        clock,
        "/tmp/anulowane",
    );
    recorder.use_feed(16_000, 1);
    recorder.start();
    feed_tone(&mut recorder, 440.0, 0.5);
    let file = recorder.file_path().to_owned();
    assert!(fs.exists(&file));

    // Simulate Windows holding the file open briefly after abort.
    fs.lock_file(&file);
    recorder.cancel();
    assert_eq!(recorder.state(), RecorderState::Idle);
    assert_eq!(recorder.duration_ms(), 0);
    assert!(recorder.has_pending_removals());
    assert!(fs.exists(&file));

    recorder.retry_removals();
    assert!(recorder.has_pending_removals());

    fs.unlock_file(&file);
    recorder.retry_removals();
    assert!(!recorder.has_pending_removals());
    assert!(!fs.exists(&file));
}

#[test]
fn nothing_recorded() {
    let fs = MemoryMediaFs::new();
    let clock = common::fixed_clock();
    let folder = "/tmp/puste";
    let mut recorder = VoiceRecorder::new(
        Box::new(WavRecorderBackend::new(
            Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>
        )),
        Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>,
        clock,
        folder,
    );
    recorder.use_feed(16_000, 1);
    recorder.set_wav_only(true);
    let _ = recorder.take_events();

    recorder.start();
    recorder.stop();
    let events = recorder.take_events();
    assert!(events.iter().any(|e| matches!(e, RecorderEvent::Failed(_))));
    assert_eq!(recorder.state(), RecorderState::Failed);
    assert!(recorder.file_path().is_empty());
    assert_eq!(fs.file_count_in(folder), 0);
}

#[test]
fn no_recorder_permission_denied_and_test_voice() {
    let fs = MemoryMediaFs::new();
    let clock = common::fixed_clock();

    // NoRecorderBackend fails cleanly.
    let mut none = VoiceRecorder::new(
        Box::new(NoRecorderBackend::new()),
        Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>,
        clock.clone(),
        "/tmp/none",
    );
    assert!(!none.available());
    none.start();
    assert_eq!(none.state(), RecorderState::Failed);
    assert!(none.error().contains("cannot record"));

    // Permission denied -> Denied state.
    let mut backend = WavRecorderBackend::new(Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>);
    backend.set_permission(None);
    let mut rec = VoiceRecorder::new(
        Box::new(backend),
        Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>,
        clock.clone(),
        "/tmp/perm",
    );
    rec.start();
    assert_eq!(rec.state(), RecorderState::Asking);
    rec.on_permission(false);
    assert_eq!(rec.state(), RecorderState::Denied);
    assert!(rec.error().contains("microphone"));

    // Synthesized test voice feeds 100 ms chunks and allocates unique names within the same minute.
    let mut test_rec = VoiceRecorder::new(
        Box::new(WavRecorderBackend::new(
            Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>
        )),
        Rc::clone(&fs) as Rc<dyn brulion_app_media::MediaFs>,
        clock,
        "/tmp/test-voice",
    );
    test_rec.set_wav_only(true);
    test_rec.enable_test_voice();
    test_rec.start();
    assert!(test_rec.test_voice_active());
    let chunk = test_voice_chunk(0);
    assert_eq!(chunk.len(), 4800 * 2);
    test_rec.fire_test_voice_timer();
    test_rec.fire_test_voice_timer();
    assert_eq!(test_rec.duration_ms(), 200);
    test_rec.stop();
    assert!(!test_rec.test_voice_active());
    assert_eq!(test_rec.state(), RecorderState::Done);
    let first = test_rec.file_path().to_owned();

    // Second recording in the same minute gets " 2.wav".
    test_rec.start();
    let second = test_rec.file_path().to_owned();
    assert_ne!(first, second);
    assert!(second.ends_with(" 2.wav"), "{second}");
    test_rec.cancel();
}
