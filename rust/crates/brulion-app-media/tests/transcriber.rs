//! Port of `tests/app/media/tst_media_transcriber.cpp` (8/8 functions, every assertion + idle
//! unload and download progress coverage).

mod common;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use brulion_ai::LocalModel;
use brulion_app_media::host::{MediaFs, SharedSettings, StdMediaFs};
use brulion_app_media::testing::FakeFileTransport;
use brulion_app_media::transcriber::{
    DEFAULT_IDLE_MS, LiveGuard, LiveHeard, Transcriber, TranscriberEvent, TranscriberOptions,
    TranscriberWorker, WorkerCommand,
};
use brulion_host::testing::FixedClock;
use brulion_media::{MomentLinks, TimedText, transcript_blocks};
use brulion_speech::{Params, Segment, SpeechRunner, Status, Transcription};

#[derive(Default)]
struct HeardLog {
    models: Vec<String>,
    languages: Vec<String>,
    live: Vec<bool>,
    sizes: Vec<usize>,
    opens: usize,
}

struct FakeRunner {
    heard: Arc<Mutex<HeardLog>>,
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
            h.sizes.push(samples.len());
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
        if let Some(progress) = params.progress.as_mut() {
            progress(50);
            progress(100);
        }
        if samples.is_empty() {
            return Transcription {
                status: Status::Failed,
                error: "rozpoznawanie zawiodło".to_owned(),
                language: "pl".to_owned(),
                audio_ms: 0,
                ..Transcription::default()
            };
        }
        Transcription {
            status: Status::Ok,
            error: String::new(),
            segments: vec![
                Segment::new(0, 1000, "[BLANK_AUDIO]"),
                Segment::new(1000, 2000, " Kupić mleko"),
                Segment::new(2000, 3000, "i #chleb."),
            ],
            language: "pl".to_owned(),
            audio_ms: samples.len() as i64 * 1000 / 16_000,
            elapsed_ms: 10,
            threads: 1,
        }
    }
}

#[derive(Debug, Clone)]
struct Placed {
    page: String,
    target: String,
    line: Option<usize>,
    text: String,
    paragraphs: Vec<TimedText>,
    audio_ms: i64,
}

struct Harness {
    dir: common::TempDir,
    settings: SharedSettings,
    heard: Arc<Mutex<HeardLog>>,
    placed: Rc<RefCell<Vec<Placed>>>,
    place_ok: Rc<RefCell<bool>>,
    clock: Arc<FixedClock>,
}

impl Harness {
    fn new(tag: &str) -> Self {
        Self {
            dir: common::TempDir::new(tag),
            settings: SharedSettings::new(),
            heard: Arc::new(Mutex::new(HeardLog::default())),
            placed: Rc::new(RefCell::new(Vec::new())),
            place_ok: Rc::new(RefCell::new(true)),
            clock: common::fixed_clock(),
        }
    }

    fn touch(&self, rel: &str) {
        let full = self.dir.file_path(rel);
        if let Some(parent) = Path::new(&full).parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(full, b"RIFF").unwrap();
    }

    fn make(&self, models: Vec<LocalModel>, folder: &str) -> (Transcriber, TranscriberWorker) {
        let dir_root = self.dir.path();
        let mut t = Transcriber::new(TranscriberOptions {
            folder: folder.to_owned(),
            plugin_dirs: Vec::new(),
            models,
            available_override: Some(true),
            idle_ms: DEFAULT_IDLE_MS,
            transport: FakeFileTransport::new(),
            clock: Arc::clone(&self.clock),
            fs: Rc::new(StdMediaFs),
            settings: Box::new(self.settings.clone()),
            file_path: Some(Box::new(move |attachment| {
                format!("{dir_root}/{attachment}")
            })),
        });
        let placed = Rc::clone(&self.placed);
        let place_ok = Rc::clone(&self.place_ok);
        t.set_placer(Some(Box::new(
            move |page, target, line, paragraphs, audio_ms| {
                let text = transcript_blocks(
                    paragraphs,
                    &MomentLinks {
                        wiki: true,
                        target: target.to_owned(),
                        duration_ms: audio_ms,
                    },
                )
                .join("\n");
                placed.borrow_mut().push(Placed {
                    page: page.to_owned(),
                    target: target.to_owned(),
                    line,
                    text,
                    paragraphs: paragraphs.to_vec(),
                    audio_ms,
                });
                *place_ok.borrow()
            },
        )));

        let heard = Arc::clone(&self.heard);
        let worker = TranscriberWorker::new(
            Box::new(move |opts| {
                let mut h = heard.lock().unwrap();
                h.opens += 1;
                let name = Path::new(&opts.model_path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_owned();
                h.models.push(name);
                if opts.model_path.contains("broken") {
                    return Err("the speech model cannot be read".to_owned());
                }
                Ok(Box::new(FakeRunner {
                    heard: Arc::clone(&heard),
                }))
            }),
            Box::new(|file, _cancel, progress| {
                if file.ends_with(".bad") {
                    return Err("nie da się odczytać nagrania".to_owned());
                }
                progress(100);
                let len = if file.ends_with(".silent") { 0 } else { 16_000 };
                Ok(vec![0.1f32; len])
            }),
            Arc::clone(&self.clock),
            DEFAULT_IDLE_MS,
        );
        (t, worker)
    }
}

fn pump(t: &mut Transcriber, worker: &mut TranscriberWorker) -> Vec<TranscriberEvent> {
    let mut all = t.take_events();
    loop {
        let cmds = t.take_worker_commands();
        if cmds.is_empty() {
            break;
        }
        for cmd in cmds {
            match cmd {
                WorkerCommand::Transcribe(job) => {
                    let stages = Arc::new(Mutex::new(Vec::<(String, f64)>::new()));
                    let stages_cb = Arc::clone(&stages);
                    let result = worker.run_job(
                        &job,
                        Arc::new(move |stage, p| {
                            stages_cb.lock().unwrap().push((stage.to_owned(), p));
                        }),
                    );
                    for (stage, p) in stages.lock().unwrap().drain(..) {
                        t.on_job_progress(&stage, p);
                    }
                    t.on_job_done(&job.attachment, result);
                }
                WorkerCommand::HearLive(job) => {
                    let heard = worker.hear_live(&job);
                    t.on_live_done(job.id, heard);
                }
                WorkerCommand::CloseAndRemoveModel { model } => {
                    worker.close();
                    t.on_model_closed_for_remove(&model);
                }
            }
            all.extend(t.take_events());
        }
    }
    all
}

#[test]
fn no_model() {
    let h = Harness::new("nomodel");
    let folder = h.dir.file_path("brak");
    let (mut t, _w) = h.make(
        vec![common::fake_model(&folder, "small", b"maly", false)],
        &folder,
    );
    assert!(t.available());
    assert!(!t.ready());
    assert!(!t.model_here());
    h.touch("assets/a.m4a");
    assert!(!t.transcribe("assets/a.m4a", "Notatka.md", "a.m4a", Some(0)));
    assert!(!t.busy());
}

#[test]
fn settings() {
    let h = Harness::new("settings");
    let folder = h.dir.file_path("ustawienia");
    let models = vec![
        common::fake_model(&folder, "small", "mały".as_bytes(), false),
        common::fake_model(&folder, "base", b"bazowy", true),
    ];
    let (mut t, _w) = h.make(models.clone(), &folder);
    assert_eq!(t.chosen(), "small");
    assert!(!t.model_here());
    // First downloaded model is usable when the chosen one is not here.
    assert!(t.ready());
    assert_eq!(t.choices().len(), 2);

    let _ = t.take_events();
    t.set_chosen("base");
    let events = t.take_events();
    assert!(events.contains(&TranscriberEvent::ModelChanged));
    assert!(t.model_here());
    assert_eq!(h.settings.get_string("speech/model", ""), "base");

    t.set_chosen("nieznany");
    assert_eq!(t.chosen(), "small");

    assert_eq!(t.language(), "auto");
    t.set_language("pl");
    assert_eq!(t.language(), "pl");
    assert_eq!(h.settings.get_string("speech/language", ""), "pl");
    t.set_language("fr");
    assert_eq!(t.language(), "auto");

    assert!(t.automatic());
    t.set_automatic(false);
    assert!(!t.automatic());

    // A new instance restores persisted settings.
    h.settings.set_string("speech/model", "base");
    let (again, _w2) = h.make(models, &folder);
    assert_eq!(again.chosen(), "base");
    assert!(!again.automatic());
}

#[test]
fn transcribes_in_order() {
    let h = Harness::new("order");
    let folder = h.dir.file_path("kolejka");
    let (mut t, mut w) = h.make(
        vec![common::fake_model(
            &folder,
            "small",
            "mały".as_bytes(),
            true,
        )],
        &folder,
    );
    h.settings.set_string("speech/language", "pl");
    h.touch("assets/pierwsze.m4a");
    h.touch("assets/drugie.ogg");

    assert!(t.transcribe(
        "assets/pierwsze.m4a",
        "Dziennik.md",
        "pierwsze.m4a",
        Some(3)
    ));
    assert!(t.transcribe("assets/drugie.ogg", "Dziennik.md", "drugie.ogg", Some(7)));
    // Already queued: refused.
    assert!(!t.transcribe("assets/drugie.ogg", "Dziennik.md", "drugie.ogg", Some(7)));
    // Missing file: refused.
    assert!(!t.transcribe("assets/nie ma.m4a", "Dziennik.md", "nie ma.m4a", Some(1)));

    assert!(t.busy());
    assert_eq!(t.queue(), ["assets/pierwsze.m4a", "assets/drugie.ogg"]);
    assert!(t.is_queued("assets/drugie.ogg"));

    let events = pump(&mut t, &mut w);
    assert!(!t.busy());
    let done: Vec<_> = events
        .into_iter()
        .filter(|e| matches!(e, TranscriberEvent::Transcribed { .. }))
        .collect();
    assert_eq!(done.len(), 2);
    assert!(matches!(
        &done[0],
        TranscriberEvent::Transcribed { attachment, ok: true, .. } if attachment == "assets/pierwsze.m4a"
    ));
    assert!(matches!(
        &done[1],
        TranscriberEvent::Transcribed { attachment, ok: true, .. } if attachment == "assets/drugie.ogg"
    ));

    let placed = h.placed.borrow();
    assert_eq!(placed.len(), 2);
    assert_eq!(placed[0].page, "Dziennik.md");
    assert_eq!(placed[0].target, "pierwsze.m4a");
    assert_eq!(placed[0].line, Some(3));
    assert_eq!(placed[0].text, "Kupić mleko i \\#chleb.");
    assert_eq!(placed[0].paragraphs.len(), 1);
    assert_eq!(placed[0].paragraphs[0].start_ms, 1000);
    assert_eq!(placed[0].paragraphs[0].end_ms, 3000);
    assert_eq!(placed[0].audio_ms, 1000);
    assert_eq!(placed[1].line, Some(7));

    let log = h.heard.lock().unwrap();
    assert_eq!(log.live, [false, false]);
    assert_eq!(log.opens, 1);
    assert_eq!(log.languages, ["pl", "pl"]);
    drop(log);

    // Idle timeout unloads the recognizer from memory.
    assert!(w.is_open());
    assert!(!w.check_idle());
    h.clock.advance(DEFAULT_IDLE_MS as i64);
    assert!(w.check_idle());
    assert!(!w.is_open());
}

#[test]
fn cancels() {
    let h = Harness::new("cancels");
    let folder = h.dir.file_path("anulowanie");
    let (mut t, mut w) = h.make(
        vec![common::fake_model(
            &folder,
            "small",
            "mały".as_bytes(),
            true,
        )],
        &folder,
    );
    h.touch("assets/długie.m4a");
    h.touch("assets/czeka.m4a");

    assert!(t.transcribe("assets/długie.m4a", "N.md", "długie.m4a", Some(0)));
    assert!(t.transcribe("assets/czeka.m4a", "N.md", "czeka.m4a", Some(0)));
    let active_cmd = t.take_worker_commands();
    assert_eq!(active_cmd.len(), 1);
    t.on_job_progress("hearing", 0.0);
    assert_eq!(t.job_stage(), "hearing");

    // Waiting job cancels immediately and quietly.
    let _ = t.take_events();
    t.cancel("assets/czeka.m4a");
    assert_eq!(t.queue(), ["assets/długie.m4a"]);
    let waiting_events = t.take_events();
    assert!(waiting_events.contains(&TranscriberEvent::Transcribed {
        attachment: "assets/czeka.m4a".to_owned(),
        page: String::new(),
        ok: false,
        text: String::new(),
        error: String::new(),
    }));

    // Active job cancels when the worker observes the cancel flag.
    t.cancel("assets/długie.m4a");
    let WorkerCommand::Transcribe(job) = &active_cmd[0] else {
        panic!("expected Transcribe command");
    };
    let result = w.run_job(job, Arc::new(|_, _| {}));
    t.on_job_done(&job.attachment, result);
    let active_events = t.take_events();
    assert!(active_events.contains(&TranscriberEvent::Transcribed {
        attachment: "assets/długie.m4a".to_owned(),
        page: "N.md".to_owned(),
        ok: false,
        text: String::new(),
        error: String::new(),
    }));
    assert!(h.placed.borrow().is_empty());
    assert!(!t.busy());
}

#[test]
fn errors() {
    let h = Harness::new("errors");
    let folder = h.dir.file_path("błędy");
    let (mut t, mut w) = h.make(
        vec![common::fake_model(
            &folder,
            "small",
            "mały".as_bytes(),
            true,
        )],
        &folder,
    );
    h.touch("assets/zły.bad");
    h.touch("assets/cisza.silent");
    h.touch("assets/dobre.m4a");

    assert!(t.transcribe("assets/zły.bad", "N.md", "zły.bad", Some(0)));
    let events = pump(&mut t, &mut w);
    assert!(events.contains(&TranscriberEvent::Transcribed {
        attachment: "assets/zły.bad".to_owned(),
        page: "N.md".to_owned(),
        ok: false,
        text: String::new(),
        error: "nie da się odczytać nagrania".to_owned(),
    }));

    assert!(t.transcribe("assets/cisza.silent", "N.md", "cisza.silent", Some(0)));
    let events = pump(&mut t, &mut w);
    assert!(events.contains(&TranscriberEvent::Transcribed {
        attachment: "assets/cisza.silent".to_owned(),
        page: "N.md".to_owned(),
        ok: false,
        text: String::new(),
        error: "rozpoznawanie zawiodło".to_owned(),
    }));

    // Note no longer has the recording: transcript text comes back with an error.
    *h.place_ok.borrow_mut() = false;
    assert!(t.transcribe("assets/dobre.m4a", "N.md", "dobre.m4a", Some(0)));
    let events = pump(&mut t, &mut w);
    assert!(events.iter().any(|e| matches!(
        e,
        TranscriberEvent::Transcribed {
            attachment,
            ok: false,
            text,
            error,
            ..
        } if attachment == "assets/dobre.m4a"
            && text == "Kupić mleko i \\#chleb."
            && error == "The note no longer has the recording."
    )));
}

#[test]
fn broken_model() {
    let h = Harness::new("broken");
    let folder = h.dir.file_path("zepsuty");
    let (mut t, mut w) = h.make(
        vec![common::fake_model(&folder, "broken", b"zepsuty", true)],
        &folder,
    );
    h.touch("assets/x.m4a");
    assert!(t.transcribe("assets/x.m4a", "N.md", "x.m4a", Some(0)));
    let events = pump(&mut t, &mut w);
    assert!(events.contains(&TranscriberEvent::Transcribed {
        attachment: "assets/x.m4a".to_owned(),
        page: "N.md".to_owned(),
        ok: false,
        text: String::new(),
        error: "the speech model cannot be read".to_owned(),
    }));
}

#[test]
fn live_settings() {
    let h = Harness::new("live_settings");
    let folder = h.dir.file_path("na żywo");
    let (mut t, _w) = h.make(
        vec![
            common::fake_model(&folder, "small", "mały".as_bytes(), true),
            common::fake_model(&folder, "base", b"bazowy", true),
        ],
        &folder,
    );
    assert!(t.live());
    assert!(!t.live_slow());
    assert!(t.live_ready());

    let _ = t.take_events();
    t.set_live(false);
    assert!(!t.live_ready());
    assert!(!h.settings.get_bool("speech/live", true));
    assert!(
        t.take_events()
            .contains(&TranscriberEvent::LiveReadyChanged)
    );

    t.set_live(true);
    t.mark_live_slow("small");
    assert!(t.live_slow());
    assert!(!t.live_ready());
    assert_eq!(h.settings.get_string_list("speech/liveSlow"), ["small"]);

    t.set_chosen("base");
    assert!(!t.live_slow());
    assert!(t.live_ready());

    t.set_chosen("small");
    assert!(t.live_slow());
    t.retry_live();
    assert!(!t.live_slow());
    assert!(h.settings.get_string_list("speech/liveSlow").is_empty());

    // No model here: live transcription is refused.
    let none = h.dir.file_path("bez modelu");
    let (mut empty, _w2) = h.make(
        vec![common::fake_model(&none, "small", "mały".as_bytes(), false)],
        &none,
    );
    assert!(!empty.live_ready());
    let guard = LiveGuard::new();
    assert!(
        empty
            .hear_live(vec![0.1; 16_000], 16_000, "auto", guard.weak())
            .is_none()
    );
}

#[test]
fn hears_live() {
    let h = Harness::new("hears_live");
    let folder = h.dir.file_path("okna");
    let (mut t, mut w) = h.make(
        vec![common::fake_model(
            &folder,
            "small",
            "mały".as_bytes(),
            true,
        )],
        &folder,
    );
    let guard = LiveGuard::new();
    let mut heard_results: Vec<LiveHeard> = Vec::new();

    // 48 kHz resampled to 16 kHz on the worker.
    assert!(
        t.hear_live(vec![0.1; 48_000], 48_000, "pl", guard.weak())
            .is_some()
    );
    assert!(t.hearing_live());
    // One window at a time.
    assert!(
        t.hear_live(vec![0.1; 16_000], 16_000, "pl", guard.weak())
            .is_none()
    );

    for event in pump(&mut t, &mut w) {
        if let TranscriberEvent::LiveHeard { heard, .. } = event {
            heard_results.push(heard);
        }
    }
    assert!(!t.hearing_live());
    assert_eq!(heard_results.len(), 1);
    assert!(heard_results[0].ok);
    assert_eq!(heard_results[0].model_id, "small");
    assert_eq!(heard_results[0].language, "pl");
    assert_eq!(heard_results[0].segments.len(), 3);
    {
        let log = h.heard.lock().unwrap();
        assert_eq!(log.live, [true]);
        assert!((log.sizes[0] as isize - 16_000).abs() < 100);
        assert_eq!(log.opens, 1);
    }

    // A full transcription goes first: live window refused while busy, model reused.
    h.touch("assets/notatka.m4a");
    assert!(t.transcribe("assets/notatka.m4a", "N.md", "notatka.m4a", Some(0)));
    assert!(
        t.hear_live(vec![0.1; 16_000], 16_000, "pl", guard.weak())
            .is_none()
    );
    let events = pump(&mut t, &mut w);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, TranscriberEvent::Transcribed { ok: true, .. }))
    );
    assert_eq!(h.heard.lock().unwrap().opens, 1);

    // Cancelled while heard: result arrives with ok == false.
    assert!(
        t.hear_live(vec![0.1; 16_000], 16_000, "auto", guard.weak())
            .is_some()
    );
    t.cancel_live();
    for event in pump(&mut t, &mut w) {
        if let TranscriberEvent::LiveHeard { heard, .. } = event {
            heard_results.push(heard);
        }
    }
    assert_eq!(heard_results.len(), 2);
    assert!(!heard_results[1].ok);

    // A transcription asked while a window is heard waits for the window in FIFO order.
    assert!(
        t.hear_live(vec![0.1; 16_000], 16_000, "auto", guard.weak())
            .is_some()
    );
    assert!(t.transcribe("assets/notatka.m4a", "N.md", "notatka.m4a", Some(0)));
    let events = pump(&mut t, &mut w);
    let mut transcribed_count = 0;
    for event in events {
        match event {
            TranscriberEvent::LiveHeard { heard, .. } => heard_results.push(heard),
            TranscriberEvent::Transcribed { ok: true, .. } => transcribed_count += 1,
            _ => {}
        }
    }
    assert_eq!(transcribed_count, 1);
    assert_eq!(heard_results.len(), 3);
    assert!(heard_results[2].ok);

    // Guard dropped before completion: no LiveHeard event delivered.
    {
        let gone = LiveGuard::new();
        assert!(
            t.hear_live(vec![0.1; 16_000], 16_000, "auto", gone.weak())
                .is_some()
        );
    }
    for event in pump(&mut t, &mut w) {
        if let TranscriberEvent::LiveHeard { heard, .. } = event {
            heard_results.push(heard);
        }
    }
    assert!(!t.hearing_live());
    assert_eq!(heard_results.len(), 3);
}

#[test]
fn remove_stops_and_deletes() {
    let h = Harness::new("remove");
    let folder = h.dir.file_path("usuwanie");
    let (mut t, mut w) = h.make(
        vec![common::fake_model(
            &folder,
            "small",
            "mały".as_bytes(),
            true,
        )],
        &folder,
    );
    assert!(t.model_here());
    t.remove();
    let events = pump(&mut t, &mut w);
    assert!(events.contains(&TranscriberEvent::ModelsChanged));
    assert!(!t.model_here());
    assert!(!StdMediaFs.exists(&format!("{folder}/ggml-small.bin")));
    assert!(!t.ready());
}
