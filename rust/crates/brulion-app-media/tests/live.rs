//! Port of `tests/app/media/tst_media_live.cpp` (7/7 functions, every assertion).

mod common;

use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use brulion_app_media::host::{MediaFs, SharedSettings};
use brulion_app_media::livetranscript::{LiveEvent, LiveStatus, LiveTranscript};
use brulion_app_media::recorder::{
    RecorderEvent, RecorderState, VoiceRecorder, WavRecorderBackend,
};
use brulion_app_media::testing::{FakeFileTransport, MemoryMediaFs};
use brulion_app_media::transcriber::{
    DEFAULT_IDLE_MS, Transcriber, TranscriberEvent, TranscriberOptions, TranscriberWorker,
    WorkerCommand,
};
use brulion_media::to_pcm16;
use brulion_speech::{Params, Segment, SpeechRunner, Status, Transcription};

const RATE: i32 = 16_000;

#[derive(Default)]
struct Heard {
    languages: Vec<String>,
    live: Vec<bool>,
    windows: usize,
}

struct FakeRunner {
    heard: Arc<Mutex<Heard>>,
}

impl SpeechRunner for FakeRunner {
    fn device(&self) -> String {
        "fake".to_owned()
    }

    fn transcribe(&mut self, samples: &[f32], params: &mut Params) -> Transcription {
        {
            let mut h = self.heard.lock().unwrap();
            h.languages.push(params.language.clone());
            h.live.push(params.live);
        }
        if params
            .cancel
            .as_ref()
            .is_some_and(|c| c.load(Ordering::SeqCst))
        {
            return Transcription {
                status: Status::Cancelled,
                ..Transcription::default()
            };
        }
        self.heard.lock().unwrap().windows += 1;
        let rate = RATE as usize;
        let mut segments = Vec::new();
        let mut from = 0;
        while from + rate <= samples.len() {
            let n = (samples[from + rate / 2] * 100.0).round() as i32;
            let start_ms = from as i64 * 1000 / i64::from(RATE);
            segments.push(Segment::new(
                start_ms,
                start_ms + 1000,
                format!("słowo{n}."),
            ));
            from += rate;
        }
        Transcription {
            status: Status::Ok,
            error: String::new(),
            segments,
            language: if params.language == "auto" {
                "pl".to_owned()
            } else {
                params.language.clone()
            },
            audio_ms: samples.len() as i64 * 1000 / i64::from(RATE),
            elapsed_ms: 5,
            threads: 1,
        }
    }
}

fn words(from: i32, to: i32) -> String {
    (from..=to)
        .map(|n| format!("słowo{n}."))
        .collect::<Vec<_>>()
        .join(" ")
}

struct Harness {
    dir: common::TempDir,
    fs: Rc<MemoryMediaFs>,
    settings: SharedSettings,
    heard: Arc<Mutex<Heard>>,
    seq: usize,
}

impl Harness {
    fn new(tag: &str) -> Self {
        Self {
            dir: common::TempDir::new(tag),
            fs: MemoryMediaFs::new(),
            settings: SharedSettings::new(),
            heard: Arc::new(Mutex::new(Heard::default())),
            seq: 0,
        }
    }

    fn transcriber(&mut self, model_here: bool) -> (Transcriber, TranscriberWorker) {
        self.seq += 1;
        let folder = self.dir.file_path(&format!("modele-{}", self.seq));
        let clock = common::fixed_clock();
        let t = Transcriber::new(TranscriberOptions {
            folder: folder.clone(),
            plugin_dirs: Vec::new(),
            models: vec![common::fake_model(
                &folder,
                "small",
                b"model mowy",
                model_here,
            )],
            available_override: Some(true),
            idle_ms: DEFAULT_IDLE_MS,
            transport: FakeFileTransport::new(),
            clock: clock.clone(),
            fs: Rc::clone(&self.fs) as Rc<dyn MediaFs>,
            settings: Box::new(self.settings.clone()),
            file_path: None,
        });
        let heard = Arc::clone(&self.heard);
        let w = TranscriberWorker::new(
            Box::new(move |_| {
                Ok(Box::new(FakeRunner {
                    heard: Arc::clone(&heard),
                }))
            }),
            Box::new(|_, _, _| Ok(vec![0.5f32; RATE as usize])),
            clock,
            DEFAULT_IDLE_MS,
        );
        (t, w)
    }

    fn recorder(&mut self) -> VoiceRecorder {
        self.seq += 1;
        let mut r = VoiceRecorder::new(
            Box::new(WavRecorderBackend::new(
                Rc::clone(&self.fs) as Rc<dyn brulion_app_media::MediaFs>
            )),
            Rc::clone(&self.fs) as Rc<dyn brulion_app_media::MediaFs>,
            common::fixed_clock(),
            format!("/tmp/nagrania-{}", self.seq),
        );
        r.set_wav_only(true);
        r.use_feed(RATE, 1);
        r
    }
}

fn sync_recorder(r: &mut VoiceRecorder, live: &mut LiveTranscript, t: &mut Transcriber) {
    for event in r.take_events() {
        match event {
            RecorderEvent::StateChanged(state) => {
                live.on_recorder_state(state, r.metered(), Some(t));
            }
            RecorderEvent::Samples { samples, rate } => {
                live.on_samples(&samples, rate, Some(t));
            }
            _ => {}
        }
    }
}

fn speak(
    r: &mut VoiceRecorder,
    live: &mut LiveTranscript,
    t: &mut Transcriber,
    from: i32,
    to: i32,
) {
    let piece = (RATE as usize) / 10 * 2;
    for second in from..to {
        let samples = vec![(second + 1) as f32 / 100.0; RATE as usize];
        let bytes = to_pcm16(&samples);
        for chunk in bytes.chunks(piece) {
            r.feed(chunk);
            sync_recorder(r, live, t);
        }
    }
}

fn settle(
    live: &mut LiveTranscript,
    t: &mut Transcriber,
    w: &mut TranscriberWorker,
    r: Option<&mut VoiceRecorder>,
) -> Vec<TranscriberEvent> {
    let mut r = r;
    let mut all = Vec::new();
    loop {
        let cmds = t.take_worker_commands();
        let events = t.take_events();
        if cmds.is_empty() && events.is_empty() {
            break;
        }
        for event in events {
            match &event {
                TranscriberEvent::LiveHeard { id, heard } => {
                    live.on_live_heard(*id, heard, Some(t));
                }
                TranscriberEvent::LiveReadyChanged => {
                    live.sync_transcriber(Some(t), r.as_deref_mut());
                }
                _ => {}
            }
            all.push(event);
        }
        for cmd in cmds {
            match cmd {
                WorkerCommand::HearLive(job) => {
                    let heard = w.hear_live(&job);
                    t.on_live_done(job.id, heard);
                }
                WorkerCommand::Transcribe(job) => {
                    let res = w.run_job(&job, Arc::new(|_, _| {}));
                    t.on_job_done(&job.attachment, res);
                }
                WorkerCommand::CloseAndRemoveModel { model } => {
                    w.close();
                    t.on_model_closed_for_remove(&model);
                }
            }
        }
    }
    all
}

#[test]
fn text_grows_window_by_window() {
    let mut h = Harness::new("grows");
    let (mut t, mut w) = h.transcriber(true);
    let mut r = h.recorder();
    let mut live = LiveTranscript::new();
    live.attach_recorder(&mut r, Some(&mut t));
    assert_eq!(live.status(), LiveStatus::Off);

    r.start();
    sync_recorder(&mut r, &mut live, &mut t);
    assert_eq!(r.state(), RecorderState::Recording);
    assert_eq!(live.status(), LiveStatus::Waiting);

    // Under one step (2 s): nothing heard.
    speak(&mut r, &mut live, &mut t, 0, 2);
    settle(&mut live, &mut t, &mut w, Some(&mut r));
    assert_eq!(h.heard.lock().unwrap().windows, 0);

    // First window (3 s): tentative text, language locked to "pl".
    let _ = live.take_events();
    speak(&mut r, &mut live, &mut t, 2, 3);
    settle(&mut live, &mut t, &mut w, Some(&mut r));
    assert_eq!(live.windows(), 1);
    assert_eq!(live.status(), LiveStatus::Hearing);
    assert_eq!(live.committed(), "");
    assert_eq!(live.tentative(), words(1, 3));
    assert_eq!(live.language(), "pl");
    assert!(live.take_events().contains(&LiveEvent::TextChanged));

    // Up to 25 seconds, one window at a time: no duplicates or drops at seams.
    for second in 3..25 {
        speak(&mut r, &mut live, &mut t, second, second + 1);
        settle(&mut live, &mut t, &mut w, Some(&mut r));
    }
    assert!(
        live.text().starts_with(&words(1, 20)),
        "got: {}",
        live.text()
    );
    assert!(!live.committed().is_empty());
    assert!(
        words(1, 25).starts_with(&live.text()),
        "got: {}",
        live.text()
    );
    assert!(live.text().ends_with("słowo24.") || live.text().ends_with("słowo25."));
    assert!(live.windows() >= 7);
    {
        let log = h.heard.lock().unwrap();
        assert!(!log.live.contains(&false));
        assert_eq!(log.languages.first().map(String::as_str), Some("auto"));
        assert_eq!(log.languages.last().map(String::as_str), Some("pl"));
    }

    // Small field tail.
    live.set_tail_chars(20);
    assert!(live.tail().starts_with('…'));
    assert!(live.tail().encode_utf16().count() <= 21);

    // Stopping keeps the text until the next recording starts.
    let heard_text = live.text();
    r.stop();
    sync_recorder(&mut r, &mut live, &mut t);
    assert_eq!(r.state(), RecorderState::Done);
    assert_eq!(live.status(), LiveStatus::Off);
    assert_eq!(live.text(), heard_text);

    r.start();
    sync_recorder(&mut r, &mut live, &mut t);
    assert_eq!(live.text(), "");
    assert_eq!(live.windows(), 0);
    r.cancel();
    sync_recorder(&mut r, &mut live, &mut t);
}

#[test]
fn the_settings_language() {
    let mut h = Harness::new("lang");
    let (mut t, mut w) = h.transcriber(true);
    t.set_language("en");
    let mut r = h.recorder();
    let mut live = LiveTranscript::new();
    live.attach_recorder(&mut r, Some(&mut t));

    r.start();
    sync_recorder(&mut r, &mut live, &mut t);
    assert_eq!(live.language(), "en");
    speak(&mut r, &mut live, &mut t, 0, 3);
    settle(&mut live, &mut t, &mut w, Some(&mut r));
    assert_eq!(live.windows(), 1);
    assert_eq!(h.heard.lock().unwrap().languages, ["en"]);
    r.cancel();
}

#[test]
fn not_heard() {
    let mut h = Harness::new("not_heard");
    let mut r = h.recorder();

    // No model on device.
    {
        let (mut t, mut w) = h.transcriber(false);
        let mut live = LiveTranscript::new();
        live.attach_recorder(&mut r, Some(&mut t));
        assert!(!r.samples_wanted());
        r.start();
        sync_recorder(&mut r, &mut live, &mut t);
        assert_eq!(live.status(), LiveStatus::Off);
        speak(&mut r, &mut live, &mut t, 0, 4);
        settle(&mut live, &mut t, &mut w, Some(&mut r));
        assert_eq!(h.heard.lock().unwrap().windows, 0);
        r.cancel();
        sync_recorder(&mut r, &mut live, &mut t);
    }

    // Setting off; owner switch off; re-enabled mid-recording.
    let (mut t, mut w) = h.transcriber(true);
    t.set_live(false);
    let mut live = LiveTranscript::new();
    live.attach_recorder(&mut r, Some(&mut t));
    assert!(!r.samples_wanted());
    r.start();
    sync_recorder(&mut r, &mut live, &mut t);
    assert_eq!(live.status(), LiveStatus::Off);
    speak(&mut r, &mut live, &mut t, 0, 4);
    settle(&mut live, &mut t, &mut w, Some(&mut r));
    assert_eq!(h.heard.lock().unwrap().windows, 0);
    r.cancel();
    sync_recorder(&mut r, &mut live, &mut t);

    t.set_live(true);
    live.sync_transcriber(Some(&t), Some(&mut r));
    assert!(r.samples_wanted());

    live.set_enabled(false, Some(&mut r), Some(&t));
    assert!(!r.samples_wanted());
    r.start();
    sync_recorder(&mut r, &mut live, &mut t);
    speak(&mut r, &mut live, &mut t, 0, 4);
    settle(&mut live, &mut t, &mut w, Some(&mut r));
    assert_eq!(h.heard.lock().unwrap().windows, 0);
    assert_eq!(live.text(), "");

    // Re-enabled mid-recording: hears from here on.
    live.set_enabled(true, Some(&mut r), Some(&t));
    assert!(r.samples_wanted());
    assert_eq!(live.status(), LiveStatus::Waiting);
    speak(&mut r, &mut live, &mut t, 4, 7);
    settle(&mut live, &mut t, &mut w, Some(&mut r));
    assert!(live.windows() >= 1);

    r.cancel();
    sync_recorder(&mut r, &mut live, &mut t);
    live.detach_recorder(&mut r, Some(&mut t));
    assert!(!r.samples_wanted());
}

#[test]
fn samples_wanted_whatever_the_order() {
    let mut h = Harness::new("wanted_order");
    let mut r = h.recorder();
    let (mut t, _w) = h.transcriber(true);

    // Transcriber ready, then recorder attached, then shutdown.
    let mut live = LiveTranscript::new();
    live.attach_recorder(&mut r, Some(&mut t));
    assert!(r.samples_wanted());
    live.shutdown(Some(&mut r), Some(&mut t));
    assert!(!r.samples_wanted());

    // Recorder attached first without transcriber, then transcriber synced.
    let mut live2 = LiveTranscript::new();
    live2.attach_recorder(&mut r, None);
    assert!(!r.samples_wanted());
    live2.sync_transcriber(Some(&t), Some(&mut r));
    assert!(r.samples_wanted());
}

#[test]
fn a_transcription_goes_first() {
    let mut h = Harness::new("first");
    let (mut t, mut w) = h.transcriber(true);
    let mut r = h.recorder();
    h.fs.add_file("poprzednia.m4a", b"RIFF", 0);

    let mut live = LiveTranscript::new();
    live.attach_recorder(&mut r, Some(&mut t));

    assert!(t.transcribe("poprzednia.m4a", "N.md", "poprzednia.m4a", Some(0)));
    // Hold the transcription job on the worker while recording 4 seconds.
    r.start();
    sync_recorder(&mut r, &mut live, &mut t);
    speak(&mut r, &mut live, &mut t, 0, 4);
    assert!(!t.hearing_live());
    assert_eq!(live.windows(), 0);

    // Complete the transcription job.
    let events = settle(&mut live, &mut t, &mut w, Some(&mut r));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, TranscriberEvent::Transcribed { ok: true, .. }))
    );

    // Next samples hear everything recorded so far.
    speak(&mut r, &mut live, &mut t, 4, 7);
    settle(&mut live, &mut t, &mut w, Some(&mut r));
    assert!(live.windows() >= 1);
    assert!(
        live.text().starts_with(&words(1, 4)),
        "got: {}",
        live.text()
    );
    r.cancel();
}

#[test]
fn falls_behind() {
    let mut h = Harness::new("slow");
    let (mut t, mut w) = h.transcriber(true);
    let mut r = h.recorder();
    let mut live = LiveTranscript::new();
    live.attach_recorder(&mut r, Some(&mut t));
    live.set_late_ms(1500);

    r.start();
    sync_recorder(&mut r, &mut live, &mut t);

    // Two windows arrive 2 seconds behind the recording -> gives up and marks model slow.
    for round in 0..2 {
        let from = 3 + round * 5;
        speak(&mut r, &mut live, &mut t, from - 3, from);
        assert!(t.hearing_live());
        // Hold the in-flight window while 2 more seconds arrive.
        speak(&mut r, &mut live, &mut t, from, from + 2);
        settle(&mut live, &mut t, &mut w, Some(&mut r));
        assert_eq!(live.windows(), (round + 1) as usize);
    }

    assert_eq!(live.status(), LiveStatus::Slow);
    assert!(t.live_slow());
    assert!(!t.live_ready());

    let heard_before = h.heard.lock().unwrap().windows;
    speak(&mut r, &mut live, &mut t, 12, 18);
    settle(&mut live, &mut t, &mut w, Some(&mut r));
    assert_eq!(h.heard.lock().unwrap().windows, heard_before);

    // Next recording starts Off with this model until retry_live().
    r.cancel();
    sync_recorder(&mut r, &mut live, &mut t);
    r.start();
    sync_recorder(&mut r, &mut live, &mut t);
    assert_eq!(live.status(), LiveStatus::Off);
    r.cancel();
    sync_recorder(&mut r, &mut live, &mut t);

    t.retry_live();
    live.sync_transcriber(Some(&t), Some(&mut r));
    r.start();
    sync_recorder(&mut r, &mut live, &mut t);
    assert_eq!(live.status(), LiveStatus::Waiting);
    r.cancel();
}

#[test]
fn cancelled_when_the_recording_ends() {
    let mut h = Harness::new("cancelled");
    let (mut t, mut w) = h.transcriber(true);
    let mut r = h.recorder();
    let mut live = Some(LiveTranscript::new());
    live.as_mut().unwrap().attach_recorder(&mut r, Some(&mut t));

    r.start();
    sync_recorder(&mut r, live.as_mut().unwrap(), &mut t);
    speak(&mut r, live.as_mut().unwrap(), &mut t, 0, 3);
    assert!(t.hearing_live());

    // Cancelling the recorder cancels the in-flight live window; nothing shown.
    r.cancel();
    sync_recorder(&mut r, live.as_mut().unwrap(), &mut t);
    settle(live.as_mut().unwrap(), &mut t, &mut w, Some(&mut r));
    assert!(!t.hearing_live());
    assert_eq!(live.as_ref().unwrap().text(), "");

    // Dropping LiveTranscript while a window is in flight cancels the job and drops delivery.
    r.start();
    sync_recorder(&mut r, live.as_mut().unwrap(), &mut t);
    speak(&mut r, live.as_mut().unwrap(), &mut t, 0, 3);
    assert!(t.hearing_live());
    let cmds = t.take_worker_commands();
    assert_eq!(cmds.len(), 1);
    drop(live.take());
    let WorkerCommand::HearLive(job) = &cmds[0] else {
        panic!("expected HearLive");
    };
    assert!(job.cancel.load(Ordering::SeqCst));
    let heard = w.hear_live(job);
    assert!(!heard.ok);
    t.on_live_done(job.id, heard);
    assert!(!t.hearing_live());
    assert!(
        !t.take_events()
            .iter()
            .any(|e| matches!(e, TranscriberEvent::LiveHeard { .. }))
    );
    r.cancel();
}
