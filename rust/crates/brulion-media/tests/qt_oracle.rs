//! The differential test: every input of `qt_oracle.txt.gz` (written by `oracle/generate.py` from
//! what the C++ media module answered: file kinds, `#t=` fragments, times, voice notes' names, WAV
//! files read, mixed, metered, resampled and written, floats as 16-bit samples, transcripts made,
//! split and placed) gives the same answer here — samples to the bit — compared by the SHA-256 of
//! the answer written in the format `oracle/oracle.cpp` writes. Set BRULION_MEDIA_DUMP to a folder
//! to have the answers that differ written there (`NNNNN.txt`).

use std::io::{BufRead, BufReader};

use brulion_media::*;
use sha2::{Digest, Sha256};

const F: char = '\u{1f}';
const R: char = '\u{1e}';
const G: char = '\u{1d}';

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn d(v: f64) -> String {
    brulion_qt::number_g(v, 17)
}

fn b(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}

fn floats_hex(v: &[f32]) -> String {
    hex(&v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>())
}

fn floats_of(text: &str) -> Vec<f32> {
    let bytes = unhex(text);
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect()
}

/// `QString::toLongLong()` / `toInt()` of the corpus's numbers.
fn int(s: &str) -> i64 {
    s.parse().unwrap()
}

fn timed(records: &str) -> Vec<TimedText> {
    records
        .split(R)
        .filter(|r| !r.is_empty())
        .map(|r| {
            let f: Vec<&str> = r.split(G).collect();
            TimedText::new(int(f[0]), int(f[1]), f.get(2).copied().unwrap_or(""))
        })
        .collect()
}

fn timed_text(list: &[TimedText]) -> String {
    list.iter()
        .map(|t| format!("{},{},{}", t.start_ms, t.end_ms, t.text))
        .collect::<Vec<_>>()
        .join(&R.to_string())
}

fn open(v: i64) -> Option<i64> {
    (v >= 0).then_some(v)
}

fn ms(v: Option<i64>) -> i64 {
    v.unwrap_or(-1)
}

fn near(s: &str) -> Option<usize> {
    let n = int(s);
    (n >= 0).then_some(n as usize)
}

fn placed(p: Option<TranscriptPlace>) -> String {
    match p {
        Some(p) => format!("{}{F}{}", p.line, p.content),
        None => format!("-1{F}"),
    }
}

fn answer(mode: &str, input: &str) -> String {
    let f: Vec<&str> = input.split(F).collect();
    let at = |i: usize| f.get(i).copied().unwrap_or("");
    match mode {
        "kind" => (kind_of(input) as i32).to_string(),
        "frag" => {
            let r = parse_time_fragment(input);
            format!(
                "{}{F}{}{F}{}{F}{}",
                ms(r.start_ms),
                ms(r.end_ms),
                b(r.is_valid()),
                time_fragment(&r)
            )
        }
        "tfrag" => time_fragment(&TimeRange {
            start_ms: open(int(at(0))),
            end_ms: open(int(at(1))),
        }),
        "fmt" => format_time(int(at(0)), int(at(1))),
        "rec" => {
            let when = jiff::civil::date(int(at(2)) as i16, int(at(3)) as i8, int(at(4)) as i8).at(
                int(at(5)) as i8,
                int(at(6)) as i8,
                0,
                0,
            );
            recording_name(at(0), when, at(1))
        }
        "wav" => match read_wav(&unhex(input)) {
            Err(e) => format!("E{F}{e}"),
            Ok(pcm) => {
                let mono = to_mono(&pcm.samples, pcm.channels);
                format!(
                    "{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}",
                    pcm.sample_rate,
                    pcm.channels,
                    pcm.frames(),
                    pcm.duration_ms(),
                    floats_hex(&pcm.samples),
                    floats_hex(&mono),
                    d(meter_level(&pcm.samples)),
                    floats_hex(&resample(&mono, pcm.sample_rate, SPEECH_SAMPLE_RATE)),
                    hex(&wav_file(&pcm))
                )
            }
        },
        "header" => hex(&wav_header(
            int(at(0)) as i32,
            int(at(1)) as i32,
            int(at(2)),
        )),
        "pcm16" => {
            let s = floats_of(input);
            let bytes = to_pcm16(&s);
            let ints: Vec<i16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| i16::from_le_bytes(*c))
                .collect();
            format!(
                "{}{F}{}{F}{}",
                hex(&bytes),
                d(meter_level(&s)),
                d(meter_level_i16(&ints))
            )
        }
        "resample" => floats_hex(&resample(
            &floats_of(at(0)),
            int(at(1)) as i32,
            int(at(2)) as i32,
        )),
        "mono" => floats_hex(&to_mono(&floats_of(at(0)), int(at(1)) as i32)),
        "text" => transcript_text(&input.split(R).collect::<Vec<_>>()),
        "ends" => b(ends_sentence(input)).into(),
        "sent" => {
            let segments = timed(at(0));
            let rules = ParagraphRules {
                longest_ms: int(at(1)),
                pause_ms: int(at(2)),
                length_ms: int(at(3)),
                length_chars: int(at(4)) as usize,
            };
            let paragraphs = transcript_paragraphs(&segments, &rules);
            let links = MomentLinks {
                wiki: at(5) == "1",
                target: at(6).to_owned(),
                duration_ms: int(at(7)),
            };
            format!(
                "{}{F}{}{F}{}{F}{}",
                timed_text(&transcript_sentences(&segments, rules.longest_ms)),
                timed_text(&paragraphs),
                transcript_blocks(&paragraphs, &links).join(&R.to_string()),
                moment_link(&links, int(at(8)))
            )
        }
        "place" => {
            let text = transcript_text(&at(3).split(R).collect::<Vec<_>>());
            placed(place_transcript(at(0), at(1), near(at(2)), &text))
        }
        "ptimed" => {
            let duration = int(at(4));
            placed(place_timed_transcript(
                at(0),
                at(1),
                near(at(2)),
                &timed(at(3)),
                (duration >= 0).then_some(duration),
            ))
        }
        _ => "?".into(),
    }
}

// The C++'s answers hash full-precision doubles from the platform's libm (sin, cos, log10: the waveform and the PCM conversion): dumped on
// Linux, 1 of 5512 rows differ on Windows, whose MSVC runtime rounds them differently in the last digit
// (CI, 2026-12-05) — as the C++'s own would there.
#[cfg_attr(windows, ignore = "dumped with Linux's libm (full-precision doubles)")]
#[test]
fn answers_as_the_cpp_module() {
    let file = std::fs::File::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/qt_oracle.txt.gz"
    ))
    .expect("fixture");
    let dump = std::env::var_os("BRULION_MEDIA_DUMP");
    let (mut rows, mut failures) = (0, Vec::new());
    for (i, line) in BufReader::new(flate2::read::GzDecoder::new(file))
        .lines()
        .enumerate()
    {
        let line = line.unwrap();
        let mut parts = line.split('\t');
        let (mode, input, expected) = (
            parts.next().unwrap(),
            parts.next().unwrap(),
            parts.next().unwrap(),
        );
        let input = String::from_utf8(unhex(input)).expect("UTF-8 input");
        let got = answer(mode, &input);
        rows += 1;
        if hex(&Sha256::digest(got.as_bytes())) != expected {
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).unwrap();
                std::fs::write(std::path::Path::new(dir).join(format!("{i:05}.txt")), &got)
                    .unwrap();
            }
            failures.push(format!("{i} {mode}"));
        }
    }
    assert!(rows > 5000, "{rows} rows");
    assert!(
        failures.is_empty(),
        "{} of {rows} differ: {:?}",
        failures.len(),
        &failures[..failures.len().min(30)]
    );
}
