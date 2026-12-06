//! `speech.h`/`speech.cpp`: speech recognition on the device (docs/UI.md "Voice notes",
//! docs/EXTENSIONS.md "AI"): OpenAI's Whisper models (MIT) run by whisper.cpp over the same ggml
//! that runs the local language models — no audio ever leaves the device. This part is the one
//! without the recognizer: which models there are (their files, sizes, licence), the languages
//! one is asked to hear, and what a transcription gives back.
//!
//! A model is a [`brulion_ai::LocalModel`] of the format "whisper" (only `file` set): the app
//! downloads and removes it with `brulion_ai::localfiles::LocalModelFiles`, as it does the
//! language models, in a folder of its own.

use std::sync::{LazyLock, OnceLock};

use brulion_ai::{LocalFile, LocalModel};
use brulion_media::TimedText;
use regex::Regex;

// whisper.cpp's conversions of OpenAI's Whisper models (ggerganov/whisper.cpp on Hugging Face, MIT
// like the models), pinned to one revision of the repository (the files behind a revision never
// change), with the SHA-256 each download is checked against — Hugging Face's own LFS object ids.
const REPOSITORY: &str = "https://huggingface.co/ggerganov/whisper.cpp";
const REVISION: &str = "5359861c739e955e79d9a303bcbc70fb988958b1";

fn whisper(id: &str, name: &str, label: &str, file: &str, sha256: &str, bytes: i64) -> LocalModel {
    LocalModel {
        id: id.into(),
        name: name.into(),
        label: label.into(),
        maker: "OpenAI".into(),
        format: "whisper".into(),
        file: LocalFile {
            name: file.into(),
            url: format!("{REPOSITORY}/resolve/{REVISION}/{file}"),
            sha256: sha256.into(),
            bytes,
            path: String::new(),
        },
        license: "MIT".into(),
        license_url: "https://github.com/openai/whisper/blob/main/LICENSE".into(),
        page_url: "https://github.com/openai/whisper".into(),
        thinks: false,
        ..LocalModel::default()
    }
}

fn known_models() -> Vec<LocalModel> {
    vec![
        // Small (8-bit): Polish heard well enough to edit, a minute of speech in seconds on a
        // phone — the default.
        whisper(
            "whisper-small",
            "Whisper Small",
            "Small",
            "ggml-small-q8_0.bin",
            "49c8fb02b65e6049d5fa6c04f81f53b867b5ec9540406812c643f177317f779f",
            264_464_607,
        ),
        // Base (8-bit): fast on any device, rough in Polish.
        whisper(
            "whisper-base",
            "Whisper Base",
            "Base",
            "ggml-base-q8_0.bin",
            "c577b9a86e7e048a0b7eada054f4dd79a56bbfa911fbdacf900ac5b567cbb7d9",
            81_768_585,
        ),
        // Large v3 Turbo (5-bit): the most accurate, also with names and numbers; slower.
        whisper(
            "whisper-large-v3-turbo",
            "Whisper Large v3 Turbo",
            "Large Turbo",
            "ggml-large-v3-turbo-q5_0.bin",
            "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
            574_041_195,
        ),
    ]
}

/// The models the app knows, the default first: multilingual Whisper models (they hear Polish),
/// from small and fast to large and accurate.
pub fn speech_models() -> &'static [LocalModel] {
    static MODELS: OnceLock<Vec<LocalModel>> = OnceLock::new();
    MODELS.get_or_init(known_models)
}

/// The model `id` names ("": the default); `None` for an unknown one.
pub fn speech_model(id: &str) -> Option<&'static LocalModel> {
    let models = speech_models();
    if id.is_empty() {
        return models.first();
    }
    models.iter().find(|m| m.id == id)
}

/// What the recognizer is asked to hear: "auto" (it decides from the first 30 seconds), "pl",
/// "en", "de" (Whisper's codes). The first is the default.
pub const SPEECH_LANGUAGES: [&str; 4] = ["auto", "pl", "en", "de"];

/// `language` when it is one of [`SPEECH_LANGUAGES`], else "auto".
pub fn known_language(language: &str) -> String {
    if SPEECH_LANGUAGES.contains(&language) {
        language.to_string()
    } else {
        SPEECH_LANGUAGES[0].to_string()
    }
}

/// One stretch of speech the recognizer heard: its start, end (milliseconds into what it heard)
/// and text — what a transcript's paragraphs are made of (`brulion_media`).
pub type Segment = TimedText;

// (`\s` and `\b` of these patterns are ASCII's: `QRegularExpression` without the Unicode option.)
/// A segment that is only a note in brackets (or between asterisks), a run of ♪ or of dots.
static NOTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?-u:\s)*(\[[^\]]*\]|\([^)]*\)|\*[^*]*\*|\x{266A}+|\.+)(?-u:\s)*$")
        .expect("a pattern")
});

/// A credit of subtitles Whisper learnt from films and writes over silence.
static CREDIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^(?-u:\s)*(napisy|tłumaczenie|subtitles|transcription|transcribed|translated)(?-u:\b)",
        r".*(?-u:\b)(by|przez|wykonane|wykonał|wykonała|zrobione|amara)(?-u:\b)"
    ))
    .expect("a pattern")
});

/// `segments`, in order, without what Whisper writes for no speech at all — its bracketed or
/// parenthesised notes ("[BLANK_AUDIO]", "(muzyka)", "[Music]", "*laughs*") and subtitle credits
/// it learnt from films ("Napisy wykonane przez …", "Subtitles by …") —, their texts trimmed.
pub fn spoken_segments(segments: &[Segment]) -> Vec<Segment> {
    let mut out = Vec::new();
    for s in segments {
        let text = s.text.trim();
        if text.is_empty() || NOTE.is_match(text) || CREDIT.is_match(text) {
            continue;
        }
        out.push(Segment::new(s.start_ms, s.end_ms, text));
    }
    out
}

/// The texts of [`spoken_segments`].
pub fn spoken_texts(segments: &[Segment]) -> Vec<String> {
    spoken_segments(segments)
        .into_iter()
        .map(|s| s.text)
        .collect()
}
