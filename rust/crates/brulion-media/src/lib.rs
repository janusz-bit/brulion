//! Audio and video in notes — the port of the C++ core module `media` (`src/core/media`;
//! docs/SYNTAX.md §2 "Audio and video", docs/UI.md "Voice notes"): the part without a player.
//! Pure functions; the players and the recorder are the app's, speech recognition the speech
//! module's.
//!
//! | Module | C++ header | Holds |
//! |---|---|---|
//! | [`media`] | `media.h` | [`kind_of`], [`TimeRange`], [`parse_time_fragment`] / [`time_fragment`] (`#t=`), [`format_time`], [`recording_name`], [`MAX_RECORDING_MS`] |
//! | [`pcm`] | `pcm.h` | [`Pcm`], [`wav_header`], [`wav_file`], [`to_pcm16`], [`read_wav`], [`to_mono`], [`resample`], [`meter_level`], [`SPEECH_SAMPLE_RATE`] |
//! | [`transcript`] | `transcript.h` | [`TimedText`], [`ends_sentence`], [`transcript_sentences`], [`transcript_paragraphs`], [`MomentLinks`], [`moment_link`], [`transcript_blocks`], [`transcript_text`], [`place_transcript`], [`place_timed_transcript`] |
//!
//! # Where it matches Qt on purpose
//!
//! * A fragment's value is decoded as `QUrl::fromPercentEncoding` decodes it (`brulion-qt`'s
//!   `from_percent_encoding` and `from_utf8`: "%zz" is a byte, bad UTF-8 one U+FFFD a byte); its
//!   key compared as `compare(…, Qt::CaseInsensitive)`; seconds written as `QString::number(…,
//!   'f', 3)`.
//! * A transcript's characters are judged per UTF-16 unit as `QChar` judges them: a character
//!   above U+FFFF is kept whatever its category (its units are surrogates to Qt), and is no
//!   letter after a `#`; a paragraph's length is counted in UTF-16 units.
//! * WAV samples are converted with the C++'s single-precision arithmetic, step for step (16-bit
//!   samples rounded half away from zero), the resampler's sums in `f32` in the same order: the
//!   samples are the C++'s to the bit (on x86-64; a C++ build that fuses multiply-adds, as clang
//!   may for aarch64, can differ in the last bit there — Rust never fuses).
//!
//! # Differences from the C++
//!
//! * Open times are `None` ([`TimeRange`]'s fields; the C++'s -1); a negative time given to
//!   [`time_fragment`] counts as open. Lines are `usize`, "no line" is `None` (`near_line`,
//!   [`TranscriptPlace`]); "not placed" is `None` instead of `line == -1`.
//! * The two `placeTranscript` overloads are [`place_transcript`] and [`place_timed_transcript`];
//!   the meter's two overloads [`meter_level`] and [`meter_level_i16`]; [`read_wav`] returns
//!   `Result` with the C++'s English reason.
//! * [`recording_name`] takes a civil `jiff::civil::DateTime` (always valid; the C++'s invalid
//!   `QDateTime` wrote no time).
//! * Byte offsets (R5) where the markdown crate gives them (a link's start).

#![forbid(unsafe_code)]

pub mod media;
pub mod pcm;
pub mod transcript;

pub use media::{
    Kind, MAX_RECORDING_MS, TimeRange, format_time, kind_of, parse_time_fragment, recording_name,
    time_fragment,
};
pub use pcm::{
    Pcm, SPEECH_SAMPLE_RATE, meter_level, meter_level_i16, read_wav, resample, to_mono, to_pcm16,
    wav_file, wav_header,
};
pub use transcript::{
    MomentLinks, ParagraphRules, TimedText, TranscriptPlace, ends_sentence, moment_link,
    place_timed_transcript, place_transcript, transcript_blocks, transcript_paragraphs,
    transcript_sentences, transcript_text,
};
