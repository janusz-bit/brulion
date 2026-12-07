//! Port of `tests/app/media/tst_media_dictation.cpp` (7/7 functions, every assertion).

mod common;

use std::f64::consts::PI;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use brulion_app_media::dictation::{Dictation, DictationEvent, MAX_MS};
use brulion_app_media::host::{MediaFs, SharedSettings};
use brulion_app_media::recorder::WavRecorderBackend;
use brulion_app_media::testing::{FakeFileTransport, MemoryMediaFs};
use brulion_app_media::transcriber::{
    DEFAULT_IDLE_MS, Transcriber, TranscriberOptions, TranscriberWorker, WorkerCommand,
};
use brulion_media::to_pcm16;
use brulion_speech::{Params, Segment, SpeechRunner, Status, Transcription};

const RATE: i32 = 16_000;

struct FakeRunner {
    languages: Arc<Mutex<Vec<String>>>,
}

impl SpeechRunner for FakeRunner {
    fn device(&self) -> String {
        "fake".to_owned()
    }

    fn transcribe(&mut self, samples: &[f32], params: &mut Params) -> Transcription {
        self.languages.lock().unwrap().push(params.language.clone());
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
        Transcription {
            status: if samples.is_empty() {
                Status::Failed
            } else {
                Status::Ok
            },
            error: String::new(),
            segments: vec![
                Segment::new(0, 1000, " Zadzwonić do mamy"),
                Segment::new(1000, 2000, "w piątek o ósmej."),
            ],
            language: params.language.clone(),
            audio_ms: samples.len() as i64 * 1000 / i64::from(RATE),
            elapsed_ms: 5,
            threads: 1,
        }
    }
}

struct Harness {
    dir: common::TempDir,
    fs: Rc<MemoryMediaFs>,
    settings: SharedSettings,
    languages: Arc<Mutex<Vec<String>>>,
    seq: usize,
}

impl Harness {
    fn new(tag: &str) -> Self {
        Self {
            dir: common::TempDir::new(tag),
            fs: MemoryMediaFs::new(),
            settings: SharedSettings::new(),
            languages: Arc::new(Mutex::new(Vec::new())),
            seq: 0,
        }
    }

    fn transcriber(&mut self, model_here: bool) -> (Transcriber, TranscriberWorker) {
        self.seq += 1;
        let folder = self.dir.file_path(&format!("modele-{}", self.seq));
        let clock = common::fixed_clock();
        let fs_ref = Rc::clone(&self.fs);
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
            fs: fs_ref as Rc<dyn MediaFs>,
            settings: Box::new(self.settings.clone()),
            file_path: None,
        });
        let languages = Arc::clone(&self.languages);
        let w = TranscriberWorker::new(
            Box::new(move |_| {
                Ok(Box::new(FakeRunner {
                    languages: Arc::clone(&languages),
                }))
            }),
            Box::new(|_, _, _| Ok(vec![0.1f32; RATE as usize])),
            clock,
            DEFAULT_IDLE_MS,
        );
        (t, w)
    }

    fn dictation(&mut self, t: Option<&mut Transcriber>) -> Dictation {
        self.seq += 1;
        let folder = format!("/tmp/dyktowanie-{}", self.seq);
        let mut d = Dictation::new(
            Box::new(WavRecorderBackend::new(
                Rc::clone(&self.fs) as Rc<dyn brulion_app_media::MediaFs>
            )),
            Rc::clone(&self.fs) as Rc<dyn brulion_app_media::MediaFs>,
            common::fixed_clock(),
            folder,
            t,
        );
        d.recorder_mut().use_feed(RATE, 1);
        d
    }

    fn folder_empty(&self, folder: &str) -> bool {
        self.fs.list_files(folder).is_empty()
    }
}

fn speak(d: &mut Dictation, t: &mut Transcriber, seconds: f64) {
    let count = (seconds * f64::from(RATE)) as usize;
    let samples: Vec<f32> = (0..count)
        .map(|i| (0.4 * (2.0 * PI * 220.0 * i as f64 / f64::from(RATE)).sin()) as f32)
        .collect();
    let bytes = to_pcm16(&samples);
    let piece = (RATE as usize) / 10 * 2;
    for chunk in bytes.chunks(piece) {
        d.feed(chunk, Some(t));
    }
}

fn pump(d: &mut Dictation, t: &mut Transcriber, w: &mut TranscriberWorker) -> Vec<DictationEvent> {
    let mut out = d.take_events();
    loop {
        let cmds = t.take_worker_commands();
        let t_events = t.take_events();
        if cmds.is_empty() && t_events.is_empty() {
            break;
        }
        for event in &t_events {
            d.on_transcriber_event(event, Some(t));
        }
        out.extend(d.take_events());
        for cmd in cmds {
            match cmd {
                WorkerCommand::Transcribe(job) => {
                    let res = w.run_job(&job, Arc::new(|_, _| {}));
                    t.on_job_done(&job.attachment, res);
                }
                WorkerCommand::HearLive(job) => {
                    let heard = w.hear_live(&job);
                    t.on_live_done(job.id, heard);
                }
                WorkerCommand::CloseAndRemoveModel { model } => {
                    w.close();
                    t.on_model_closed_for_remove(&model);
                }
            }
        }
    }
    out.extend(d.take_events());
    out
}

#[test]
fn not_ready_without_a_model() {
    let mut h = Harness::new("nomodel");
    let (mut t, _w) = h.transcriber(false);
    let mut d = h.dictation(Some(&mut t));

    assert!(!d.ready(Some(&t)));
    assert!(!d.start("pl-PL", Some(&mut t)));
    let events = d.take_events();
    let failed: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            DictationEvent::Failed(why) => Some(why.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(failed.len(), 1);
    assert!(failed[0].contains("Speech"), "got: {}", failed[0]);
    assert!(!d.listening());
    assert_eq!(d.max_ms(), MAX_MS);
}

#[test]
fn dictates() {
    let mut h = Harness::new("dictates");
    let (mut t, mut w) = h.transcriber(true);
    let mut d = h.dictation(Some(&mut t));
    assert!(d.ready(Some(&t)));

    // Leftover file from a crashed earlier run is deleted on start.
    let leftover = format!("{}/Dictation 2026-11-22 10.00.wav", d.folder());
    h.fs.add_file(&leftover, b"RIFF", 0);
    assert!(h.fs.exists(&leftover));

    assert!(d.start("pl-PL", Some(&mut t)));
    assert!(d.listening());
    assert!(!d.recognizing());
    assert!(!h.fs.exists(&leftover));
    assert!(!d.start("pl-PL", Some(&mut t))); // one at a time

    speak(&mut d, &mut t, 0.6);
    assert!(d.elapsed_ms() >= 500);

    d.stop(Some(&mut t));
    assert!(!d.listening());
    let events = pump(&mut d, &mut t, &mut w);
    assert!(events.contains(&DictationEvent::Recognized(
        "Zadzwonić do mamy w piątek o ósmej.".to_owned()
    )));
    assert!(events.contains(&DictationEvent::ElapsedChanged));
    assert!(
        events
            .iter()
            .filter(|e| **e == DictationEvent::ListeningChanged)
            .count()
            >= 2
    );
    assert!(!d.recognizing());
    assert_eq!(*h.languages.lock().unwrap(), ["pl"]);
    assert!(h.folder_empty(d.folder()));

    // Speech setting language overrides dictation's requested language.
    t.set_language("en");
    assert!(d.start("pl-PL", Some(&mut t)));
    speak(&mut d, &mut t, 0.3);
    d.stop(Some(&mut t));
    let events = pump(&mut d, &mut t, &mut w);
    assert!(events.contains(&DictationEvent::Recognized(
        "Zadzwonić do mamy w piątek o ósmej.".to_owned()
    )));
    assert_eq!(
        h.languages.lock().unwrap().last().map(String::as_str),
        Some("en")
    );
    assert!(h.folder_empty(d.folder()));
}

#[test]
fn partial_while_recording() {
    let mut h = Harness::new("partial");
    let (mut t, mut w) = h.transcriber(true);
    let mut d = h.dictation(Some(&mut t));

    assert!(d.start("pl-PL", Some(&mut t)));
    speak(&mut d, &mut t, 3.5);
    let mid_events = pump(&mut d, &mut t, &mut w);
    let partials: Vec<_> = mid_events
        .iter()
        .filter_map(|e| match e {
            DictationEvent::Partial(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(!partials.is_empty());
    assert_eq!(
        *partials.last().unwrap(),
        "Zadzwonić do mamy w piątek o ósmej."
    );
    assert!(!t.hearing_live());

    d.stop(Some(&mut t));
    let end_events = pump(&mut d, &mut t, &mut w);
    assert!(
        end_events
            .iter()
            .any(|e| matches!(e, DictationEvent::Recognized(_)))
    );
    assert_eq!(*h.languages.lock().unwrap(), ["pl", "pl"]);

    // Text while recording off: no partial events emitted.
    t.set_live(false);
    let _ = pump(&mut d, &mut t, &mut w);
    assert!(d.start("pl-PL", Some(&mut t)));
    speak(&mut d, &mut t, 3.5);
    d.stop(Some(&mut t));
    let events = pump(&mut d, &mut t, &mut w);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, DictationEvent::Partial(_)))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, DictationEvent::Recognized(_)))
    );
    assert!(h.folder_empty(d.folder()));
}

#[test]
fn stops_at_its_limit() {
    let mut h = Harness::new("limit");
    let (mut t, mut w) = h.transcriber(true);
    let mut d = h.dictation(Some(&mut t));
    d.set_max_ms(400);

    assert!(d.start("en-GB", Some(&mut t)));
    speak(&mut d, &mut t, 1.0);
    assert!(!d.listening());
    let events = pump(&mut d, &mut t, &mut w);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, DictationEvent::Recognized(_)))
    );
    assert_eq!(*h.languages.lock().unwrap(), ["en"]);
    assert!(h.folder_empty(d.folder()));
}

#[test]
fn cancelled() {
    let mut h = Harness::new("cancelled");
    let (mut t, mut w) = h.transcriber(true);
    let mut d = h.dictation(Some(&mut t));

    // Cancelled while recording.
    assert!(d.start("pl-PL", Some(&mut t)));
    speak(&mut d, &mut t, 0.3);
    let _ = d.take_events();
    d.cancel(Some(&mut t));
    let events = d.take_events();
    assert!(events.contains(&DictationEvent::Failed(String::new())));
    assert!(!d.listening());
    assert!(h.folder_empty(d.folder()));

    // Cancelled while recognizing: recording removed once recognizer finishes.
    assert!(d.start("pl-PL", Some(&mut t)));
    speak(&mut d, &mut t, 0.3);
    d.stop(Some(&mut t));
    assert!(d.recognizing());
    let _ = d.take_events();
    d.cancel(Some(&mut t));
    assert!(!d.recognizing());
    let events = pump(&mut d, &mut t, &mut w);
    assert!(events.contains(&DictationEvent::Failed(String::new())));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, DictationEvent::Recognized(_)))
    );
    assert!(!t.busy());
    assert!(h.folder_empty(d.folder()));

    // Cancelled when idle: no-op.
    let _ = d.take_events();
    d.cancel(Some(&mut t));
    assert!(d.take_events().is_empty());
}

#[test]
fn nothing_recorded() {
    let mut h = Harness::new("nothing");
    let (mut t, mut w) = h.transcriber(true);
    let mut d = h.dictation(Some(&mut t));

    assert!(d.start("pl-PL", Some(&mut t)));
    d.stop(Some(&mut t));
    let events = pump(&mut d, &mut t, &mut w);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, DictationEvent::Failed(why) if !why.is_empty()))
    );
    assert!(!d.listening());
    assert!(!d.recognizing());
    assert!(h.folder_empty(d.folder()));
}

#[test]
fn transcriber_goes_first() {
    let mut h = Harness::new("gone");
    let mut d = {
        let (mut t, _w) = h.transcriber(true);
        h.dictation(Some(&mut t))
    };
    assert!(!d.ready(None));
    assert!(!d.start("pl-PL", None));
}
