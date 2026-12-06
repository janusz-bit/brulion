//! `tests/core/speech/tst_speech.cpp`, every function and row: the Whisper models the app
//! downloads — each pinned to one revision with its checksum and size, all multilingual (they hear
//! Polish), MIT —, the languages it is asked to hear, and what is kept of the segments a
//! recognizer heard (with their times).

use std::collections::HashSet;

use brulion_qurl::Url;
use brulion_speech::{
    SPEECH_LANGUAGES, Segment, known_language, speech_model, speech_models, spoken_segments,
    spoken_texts,
};
use regex::Regex;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn models() {
    let models = speech_models();
    assert!(models.len() >= 3);
    let mut ids = HashSet::new();
    let mut files = HashSet::new();
    let sha = Regex::new("^[0-9a-f]{64}$").unwrap();
    let revision =
        Regex::new(r"^https://huggingface\.co/[^/]+/[^/]+/resolve/[0-9a-f]{40}/").unwrap();
    for m in models {
        assert!(ids.insert(m.id.as_str()), "{}", m.id);
        assert!(files.insert(m.file.name.as_str()), "{}", m.file.name);
        assert_eq!(m.format, "whisper");
        assert!(!m.name.is_empty() && !m.label.is_empty() && !m.maker.is_empty());
        assert_eq!(m.license, "MIT");
        assert!(Url::new(&m.license_url).is_valid() && Url::new(&m.page_url).is_valid());
        // Only the model's own file; English-only models (".en") would not hear Polish.
        assert!(!m.adapted() && !m.sees());
        assert!(!m.file.name.contains(".en"), "{}", m.file.name);
        assert!(
            m.file.name.starts_with("ggml-") && m.file.name.ends_with(".bin"),
            "{}",
            m.file.name
        );
        assert!(sha.is_match(&m.file.sha256), "{}", m.file.name);
        assert!(m.file.bytes > 10_000_000 && m.file.bytes < 2_000_000_000);
        // One revision of the repository: the file behind the address never changes.
        assert!(revision.is_match(&m.file.url), "{}", m.file.url);
        assert!(m.file.url.ends_with(&format!("/{}", m.file.name)));
        assert!(std::ptr::eq(speech_model(&m.id).unwrap(), m));
    }
    assert!(std::ptr::eq(speech_model("").unwrap(), &models[0]));
    assert_eq!(speech_model("whisper-small").unwrap().id, models[0].id);
    assert!(speech_model("lfm3-1.7b").is_none());
    assert!(speech_model("whisper-medium.en").is_none());
}

#[test]
fn the_models_as_the_cpp_describes_them() {
    let rows = [
        (
            "whisper-small",
            "Whisper Small",
            "Small",
            "ggml-small-q8_0.bin",
            "49c8fb02b65e6049d5fa6c04f81f53b867b5ec9540406812c643f177317f779f",
            264_464_607,
        ),
        (
            "whisper-base",
            "Whisper Base",
            "Base",
            "ggml-base-q8_0.bin",
            "c577b9a86e7e048a0b7eada054f4dd79a56bbfa911fbdacf900ac5b567cbb7d9",
            81_768_585,
        ),
        (
            "whisper-large-v3-turbo",
            "Whisper Large v3 Turbo",
            "Large Turbo",
            "ggml-large-v3-turbo-q5_0.bin",
            "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
            574_041_195,
        ),
    ];
    assert_eq!(speech_models().len(), rows.len());
    for (m, (id, name, label, file, sha, bytes)) in speech_models().iter().zip(rows) {
        assert_eq!(
            (m.id.as_str(), m.name.as_str(), m.label.as_str()),
            (id, name, label)
        );
        assert_eq!(m.maker, "OpenAI");
        assert_eq!(m.file.name, file);
        assert_eq!(m.file.sha256, sha);
        assert_eq!(m.file.bytes, bytes);
        assert_eq!(
            m.file.url,
            format!(
                "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/{file}"
            )
        );
        assert_eq!(
            m.license_url,
            "https://github.com/openai/whisper/blob/main/LICENSE"
        );
        assert_eq!(m.page_url, "https://github.com/openai/whisper");
        assert!(!m.thinks);
    }
}

#[test]
fn languages() {
    assert_eq!(SPEECH_LANGUAGES, ["auto", "pl", "en", "de"]);
    assert_eq!(known_language("pl"), "pl");
    assert_eq!(known_language("en"), "en");
    assert_eq!(known_language("auto"), "auto");
    assert_eq!(known_language(""), "auto");
    assert_eq!(known_language("PL"), "auto");
    assert_eq!(known_language("de"), "de");
    assert_eq!(known_language("fr"), "auto");
}

#[test]
fn spoken_texts_of_what_was_heard() {
    let rows: [(&str, Vec<&str>, Vec<&str>); 7] = [
        (
            "speech",
            vec![" Dzień dobry.", "Kupić mleko i chleb. "],
            vec!["Dzień dobry.", "Kupić mleko i chleb."],
        ),
        ("blank audio", vec!["[BLANK_AUDIO]"], vec![]),
        (
            "notes in brackets",
            vec![
                "[Muzyka]",
                "(śmiech)",
                "*kaszel*",
                "\u{266A}\u{266A}",
                "...",
                "Tak.",
            ],
            vec!["Tak."],
        ),
        (
            "subtitle credits",
            vec![
                "Napisy wykonane przez społeczność Amara.org",
                "Subtitles by the Amara.org community",
                "Tłumaczenie: Jan Kowalski, przez Zespół",
            ],
            vec![],
        ),
        (
            "a bracket inside speech stays",
            vec!["Spotkanie (w czwartek) o 10."],
            vec!["Spotkanie (w czwartek) o 10."],
        ),
        (
            "napisy as a word",
            vec!["Napisy na tablicy są stare."],
            vec!["Napisy na tablicy są stare."],
        ),
        ("empty", vec!["", "   "], vec![]),
    ];
    for (name, heard, kept) in rows {
        let mut at = 0;
        let segments: Vec<Segment> = heard
            .iter()
            .map(|text| {
                let s = Segment::new(at, at + 1000, *text);
                at += 1000;
                s
            })
            .collect();
        assert_eq!(spoken_texts(&segments), strings(&kept), "{name}");
    }
}

#[test]
fn spoken_segments_keep_their_times() {
    let heard = [
        Segment::new(0, 1200, "[BLANK_AUDIO]"),
        Segment::new(1200, 3400, " Kupić mleko "),
        Segment::new(3400, 5000, "(muzyka)"),
        Segment::new(5000, 7600, "i chleb."),
    ];
    let kept = spoken_segments(&heard);
    assert_eq!(
        kept,
        [
            Segment::new(1200, 3400, "Kupić mleko"),
            Segment::new(5000, 7600, "i chleb.")
        ]
    );
    assert!(spoken_segments(&[]).is_empty());
}

#[test]
fn the_notes_whisper_writes_for_nothing() {
    let rows = [
        "[Music]",
        "[ Music ]",
        "  (muzyka)  ",
        "*laughs*",
        "♪",
        "♪♪♪",
        "…",
        ".",
        "....",
        "[BLANK_AUDIO]\n",
        "[a\nb]",
    ];
    // (…, the ellipsis character, is no run of dots.)
    for text in rows {
        let kept = spoken_texts(&[Segment::new(0, 1, text)]);
        if text.trim() == "…" {
            assert_eq!(kept, strings(&["…"]), "{text:?}");
        } else {
            assert!(kept.is_empty(), "{text:?}");
        }
    }
    // More than a note: speech.
    for text in [
        "[Music] and words",
        "a (b) c",
        "*x* y",
        "♪ la la ♪",
        "[a] [b]x",
    ] {
        assert_eq!(
            spoken_texts(&[Segment::new(0, 1, text)]),
            [text],
            "{text:?}"
        );
    }
}

#[test]
fn the_credits_word_boundaries_are_ascii() {
    let credits = [
        "Napisy wykonane przez Jana",
        "NAPISY ZROBIONE PRZEZ AMARA.ORG",
        "Subtitles by someone",
        "Subtitles translated by Amara",
        "Transcription by ESO, translation by —",
        "Translated by the community",
        "  tłumaczenie: Jan, wykonane",
        "Napisy\nprzez",
    ];
    for text in credits {
        // (A credit on one line: the dot of the pattern does not cross a line break.)
        let kept = spoken_texts(&[Segment::new(0, 1, text)]);
        if text.contains('\n') {
            assert_eq!(kept.len(), 1, "{text:?}");
        } else {
            assert!(kept.is_empty(), "{text:?}");
        }
    }
    // Not a credit: no second word, a first word that goes on as another word.
    for text in [
        "Napisy na tablicy",
        "Subtitled by",
        "Napisyprzez",
        "Subtitles",
        "by Napisy",
        "Transcriptions by",
    ] {
        assert_eq!(
            spoken_texts(&[Segment::new(0, 1, text)]),
            [text],
            "{text:?}"
        );
    }
    // "wykonał" ends in a letter that is no word letter to ASCII: it counts only when a word letter
    // follows ("wykonałem"), as `\b` of `QRegularExpression` has it.
    assert!(spoken_texts(&[Segment::new(0, 1, "Napisy wykonał Jan")]).len() == 1);
    assert!(spoken_texts(&[Segment::new(0, 1, "Napisy wykonałem")]).is_empty());
    // Polish capitals match the lower-case words.
    assert!(spoken_texts(&[Segment::new(0, 1, "TŁUMACZENIE przez Jan")]).is_empty());
}
