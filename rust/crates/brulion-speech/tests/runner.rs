//! The recognizer's plugin: `hasSpeechRunner`'s rows of `tst_speech_plugin.cpp` over a fake plugin
//! file (the rest of that test loads the real plugin and whisper.cpp), and the traits the host
//! implements.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use brulion_speech::{
    NO_SPEECH_RUNNER, Options, Params, SPEECH_RUNNER_PLUGIN, Segment, SpeechRunner,
    SpeechRunnerPlugin, Status, Transcription, has_speech_runner, plugin_file_in, spoken_texts,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let path = std::env::temp_dir().join(format!(
            "brulion-speech-{tag}-{}-{nanos:x}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> String {
        self.0.to_str().unwrap().to_string()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_plugin_is_found() {
    let empty = TempDir::new("empty");
    let with = TempDir::new("with");
    std::fs::write(
        format!("{}/lib{SPEECH_RUNNER_PLUGIN}.so", with.path()),
        b"\x7fELF",
    )
    .unwrap();
    let dir = with.path();
    assert!(has_speech_runner(&[dir.clone()]));
    assert!(!has_speech_runner(&[empty.path()]));
    assert!(!has_speech_runner(&[]));
    assert!(has_speech_runner(&[empty.path(), dir.clone()]));
    // By its name alone (Android): nothing to look at, so it is taken to be there.
    assert!(has_speech_runner(&[String::new()]));
    assert_eq!(plugin_file_in(&dir), format!("{dir}/libbrulion_speech.so"));
    assert_eq!(plugin_file_in(&empty.path()), "");
    // Each system's name for it.
    for file in ["brulion_speech.dll", "libbrulion_speech.dylib"] {
        let other = TempDir::new("names");
        std::fs::write(format!("{}/{file}", other.path()), b"x").unwrap();
        assert!(has_speech_runner(&[other.path()]), "{file}");
    }
}

/// A recognizer of the host's: it hears every sample as one segment, as a plugin would answer.
struct Fake {
    heard_calls: usize,
}

impl SpeechRunner for Fake {
    fn device(&self) -> String {
        "fake, up to 1 threads".into()
    }

    fn transcribe(&mut self, samples: &[f32], params: &mut Params) -> Transcription {
        self.heard_calls += 1;
        if params
            .cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
        {
            return Transcription {
                status: Status::Cancelled,
                ..Transcription::default()
            };
        }
        let segment = Segment::new(0, (samples.len() / 16) as i64, "[BLANK_AUDIO] Tak.");
        if let Some(progress) = params.progress.as_mut() {
            progress(100);
        }
        if let Some(heard) = params.heard.as_mut() {
            heard(&segment);
        }
        Transcription {
            status: Status::Ok,
            segments: vec![segment],
            language: if params.language == "auto" {
                "pl".into()
            } else {
                params.language.clone()
            },
            audio_ms: (samples.len() / 16) as i64,
            threads: 1,
            ..Transcription::default()
        }
    }
}

struct FakePlugin;

impl SpeechRunnerPlugin for FakePlugin {
    fn open(
        &self,
        plugin_dirs: &[String],
        options: Options,
    ) -> Result<Option<Box<dyn SpeechRunner>>, String> {
        if !has_speech_runner(plugin_dirs) {
            return Err(NO_SPEECH_RUNNER.into());
        }
        if options.model_path.is_empty() {
            return Ok(None);
        }
        Ok(Some(Box::new(Fake { heard_calls: 0 })))
    }
}

#[test]
fn a_host_implements_the_recognizer() {
    let plugin = FakePlugin;
    let empty = TempDir::new("none");
    let error = plugin
        .open(
            &[empty.path()],
            Options {
                model_path: "/nonexistent/ggml.bin".into(),
                ..Options::default()
            },
        )
        .err()
        .unwrap();
    assert!(error.contains("recognizes no speech"), "{error}");
    // No model: only the check that the plugin loads.
    assert!(
        plugin
            .open(&[String::new()], Options::default())
            .unwrap()
            .is_none()
    );
    let mut runner = plugin
        .open(
            &[String::new()],
            Options {
                model_path: "ggml-base-q8_0.bin".into(),
                ..Options::default()
            },
        )
        .unwrap()
        .unwrap();
    assert!(runner.device().contains("threads"));

    // Hearing: the callbacks are called on this thread, the result is read.
    let progress = Arc::new(std::sync::Mutex::new(Vec::new()));
    let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut params = Params {
        language: "pl".into(),
        progress: Some(Box::new({
            let progress = Arc::clone(&progress);
            move |p| progress.lock().unwrap().push(p)
        })),
        heard: Some(Box::new({
            let heard = Arc::clone(&heard);
            move |s: &Segment| heard.lock().unwrap().push(s.clone())
        })),
        ..Params::default()
    };
    let result = runner.transcribe(&[0.0; 16000], &mut params);
    assert_eq!(result.status, Status::Ok);
    assert_eq!(result.language, "pl");
    assert_eq!(result.audio_ms, 1000);
    assert_eq!(*progress.lock().unwrap(), [100]);
    assert_eq!(heard.lock().unwrap().len(), 1);
    assert_eq!(spoken_texts(&result.segments), ["[BLANK_AUDIO] Tak."]);

    // Cancelled from another thread's flag.
    let cancel = Arc::new(AtomicBool::new(false));
    let mut params = Params {
        cancel: Some(Arc::clone(&cancel)),
        ..Params::default()
    };
    assert_eq!(params.language, "auto");
    cancel.store(true, Ordering::SeqCst);
    assert_eq!(
        runner.transcribe(&[0.0; 16], &mut params).status,
        Status::Cancelled
    );
    // The default of a result is a failure; of a parameter set, nothing to call.
    assert_eq!(Transcription::default().status, Status::Failed);
    assert!(!Params::default().live);
    assert!(format!("{:?}", Params::default()).contains("language"));
}
