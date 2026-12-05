//! `tst_media_pcm.cpp` ported function by function, every row: WAV files written and read back
//! in every sample format a recorder or another program writes, damaged and cut-off files, the
//! mix to one channel, the resampler (a tone keeps its pitch and level, what lies above the new
//! rate's half is gone), and the meter's level.

use std::f64::consts::PI;

use brulion_media::*;

fn sine(hz: f64, rate: i32, seconds: f64, amplitude: f32) -> Vec<f32> {
    let n = (seconds * f64::from(rate)) as usize;
    (0..n)
        .map(|i| amplitude * (2.0 * PI * hz * i as f64 / f64::from(rate)).sin() as f32)
        .collect()
}

/// The amplitude of `hz` in `samples` (a single-bin DFT).
fn amplitude_at(samples: &[f32], rate: i32, hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &s) in samples.iter().enumerate() {
        let a = 2.0 * PI * hz * i as f64 / f64::from(rate);
        re += f64::from(s) * a.cos();
        im += f64::from(s) * a.sin();
    }
    2.0 * (re * re + im * im).sqrt() / samples.len() as f64
}

fn u16le(b: &mut Vec<u8>, v: u16) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn u32le(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}

/// A WAV file by hand (the C++ test's `wav()`).
#[allow(clippy::too_many_arguments)]
fn wav(
    format: u16,
    channels: u16,
    rate: u32,
    bits: u16,
    data: &[u8],
    stated: i64,
    extensible: bool,
    extra_chunk: bool,
) -> Vec<u8> {
    let mut fmt = Vec::new();
    u16le(&mut fmt, if extensible { 0xFFFE } else { format });
    u16le(&mut fmt, channels);
    u32le(&mut fmt, rate);
    u32le(
        &mut fmt,
        rate.wrapping_mul(u32::from(channels))
            .wrapping_mul(u32::from(bits))
            / 8,
    );
    u16le(&mut fmt, (u32::from(channels) * u32::from(bits) / 8) as u16);
    u16le(&mut fmt, bits);
    if extensible {
        u16le(&mut fmt, 22);
        u16le(&mut fmt, bits);
        u32le(&mut fmt, 0);
        u16le(&mut fmt, format);
        fmt.extend_from_slice(b"\x00\x00\x00\x00\x10\x00\x80\x00\x00\xAA\x00\x38\x9B\x71");
    }
    let mut body = b"WAVEfmt ".to_vec();
    u32le(&mut body, fmt.len() as u32);
    body.extend_from_slice(&fmt);
    if extra_chunk {
        body.extend_from_slice(b"LIST");
        u32le(&mut body, 5);
        body.extend_from_slice(b"INFOx\0");
    }
    body.extend_from_slice(b"data");
    u32le(
        &mut body,
        if stated < 0 {
            data.len() as u32
        } else {
            stated as u32
        },
    );
    body.extend_from_slice(data);
    let mut out = b"RIFF".to_vec();
    u32le(&mut out, body.len() as u32);
    out.extend_from_slice(&body);
    out
}

fn simple(format: u16, channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
    wav(format, channels, rate, bits, data, -1, false, false)
}

#[test]
fn header() {
    let h = wav_header(16000, 1, 32000);
    assert_eq!(h.len(), 44);
    assert!(h.starts_with(b"RIFF"));
    let u32_at = |at: usize| u32::from_le_bytes(h[at..at + 4].try_into().unwrap());
    let u16_at = |at: usize| u16::from_le_bytes(h[at..at + 2].try_into().unwrap());
    assert_eq!(u32_at(4), 36 + 32000);
    assert_eq!(&h[8..16], b"WAVEfmt ");
    assert_eq!(u16_at(20), 1); // PCM
    assert_eq!(u16_at(22), 1);
    assert_eq!(u32_at(24), 16000);
    assert_eq!(u32_at(28), 32000);
    assert_eq!(u16_at(34), 16);
    assert_eq!(&h[36..40], b"data");
    assert_eq!(u32_at(40), 32000);
}

#[test]
fn round_trip() {
    let pcm = Pcm {
        sample_rate: 48000,
        channels: 2,
        samples: vec![
            0.0, 0.5, -0.5, 1.0, -1.0, 0.25, 2.0, /* clamped */
            -3.0,
        ],
    };
    let file = wav_file(&pcm);
    assert_eq!(file.len(), 44 + 16);
    let back = read_wav(&file).unwrap();
    assert_eq!(back.sample_rate, 48000);
    assert_eq!(back.channels, 2);
    assert_eq!(back.frames(), 4);
    let want = [0.0f32, 0.5, -0.5, 1.0, -1.0, 0.25, 1.0, -1.0];
    for (i, w) in want.iter().enumerate() {
        assert!((back.samples[i] - w).abs() < 1.0 / 16000.0, "{i}");
    }
    // NaN and infinity are silence.
    assert_eq!(to_pcm16(&[f32::NAN, f32::INFINITY]), vec![0u8; 4]);
}

#[test]
fn durations() {
    let mut pcm = Pcm {
        sample_rate: 16000,
        channels: 1,
        samples: sine(440.0, 16000, 2.5, 0.5),
    };
    assert_eq!(pcm.duration_ms(), 2500);
    pcm.channels = 2;
    assert_eq!(pcm.duration_ms(), 1250);
    assert_eq!(Pcm::default().duration_ms(), 0);
}

#[test]
fn formats() {
    let d8 = [128u8, 255, 0];
    let mut d16 = Vec::new();
    u16le(&mut d16, 0x4000);
    u16le(&mut d16, 0xC000);
    let d24 = [0x00u8, 0x00, 0x40, 0x00, 0x00, 0xC0];
    let mut d32 = Vec::new();
    u32le(&mut d32, 0x4000_0000);
    let mut f32s = Vec::new();
    f32s.extend_from_slice(&0.25f32.to_le_bytes());
    f32s.extend_from_slice(&(-0.75f32).to_le_bytes());
    let f64s = 0.125f64.to_le_bytes();
    let mut cut = d16.clone();
    cut.push(1);
    #[allow(clippy::type_complexity)]
    let rows: Vec<(&str, Vec<u8>, i32, i32, Vec<f32>)> = vec![
        (
            "8-bit unsigned",
            simple(1, 1, 8000, 8, &d8),
            1,
            8000,
            vec![0.0, 127.0 / 128.0, -1.0],
        ),
        (
            "16-bit stereo",
            simple(1, 2, 44100, 16, &d16),
            2,
            44100,
            vec![0.5, -0.5],
        ),
        (
            "24-bit",
            simple(1, 1, 48000, 24, &d24),
            1,
            48000,
            vec![0.5, -0.5],
        ),
        (
            "32-bit integer",
            simple(1, 1, 96000, 32, &d32),
            1,
            96000,
            vec![0.5],
        ),
        (
            "32-bit float",
            simple(3, 1, 22050, 32, &f32s),
            1,
            22050,
            vec![0.25, -0.75],
        ),
        (
            "64-bit float",
            simple(3, 1, 16000, 64, &f64s),
            1,
            16000,
            vec![0.125],
        ),
        (
            "extensible, 16-bit",
            wav(1, 2, 44100, 16, &d16, -1, true, false),
            2,
            44100,
            vec![0.5, -0.5],
        ),
        (
            "extensible, float",
            wav(3, 1, 22050, 32, &f32s, -1, true, false),
            1,
            22050,
            vec![0.25, -0.75],
        ),
        (
            "a chunk of odd size before the data",
            wav(1, 2, 44100, 16, &d16, -1, false, true),
            2,
            44100,
            vec![0.5, -0.5],
        ),
        // A recorder that never wrote its sizes back: to the end of the file.
        (
            "data size 0",
            wav(1, 2, 44100, 16, &d16, 0, false, false),
            2,
            44100,
            vec![0.5, -0.5],
        ),
        (
            "data size 0xFFFFFFFF",
            wav(1, 2, 44100, 16, &d16, 0xFFFF_FFFF, false, false),
            2,
            44100,
            vec![0.5, -0.5],
        ),
        // Cut off: what is there, whole frames only.
        (
            "cut off",
            wav(1, 2, 44100, 16, &cut, 400, false, false),
            2,
            44100,
            vec![0.5, -0.5],
        ),
        ("no samples", simple(1, 1, 16000, 16, &[]), 1, 16000, vec![]),
    ];
    for (name, file, channels, rate, samples) in rows {
        let pcm = read_wav(&file).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(pcm.channels, channels, "{name}");
        assert_eq!(pcm.sample_rate, rate, "{name}");
        assert_eq!(pcm.samples.len(), samples.len(), "{name}");
        for (got, want) in pcm.samples.iter().zip(&samples) {
            assert!((got - want).abs() < 1e-4, "{name}: {got}");
        }
    }
}

#[test]
fn broken() {
    let mut d16 = Vec::new();
    u16le(&mut d16, 0x4000);
    let mut no_fmt = b"RIFF".to_vec();
    u32le(&mut no_fmt, 12);
    no_fmt.extend_from_slice(b"WAVEdata");
    u32le(&mut no_fmt, 2);
    no_fmt.extend_from_slice(&d16);
    let cut = simple(1, 1, 8000, 16, &d16)[..30].to_vec();
    let rows: Vec<(&str, Vec<u8>, &str)> = vec![
        ("empty", Vec::new(), "not a WAV"),
        ("not RIFF", b"OggS\0\0\0\0WAVE".to_vec(), "not a WAV"),
        ("RIFF but AVI", b"RIFF\x04\0\0\0AVI ".to_vec(), "not a WAV"),
        ("μ-law", simple(7, 1, 8000, 8, &d16), "compressed"),
        ("ADPCM", simple(2, 1, 8000, 4, &d16), "compressed"),
        ("MP3 in WAV", simple(0x55, 1, 44100, 0, &d16), "compressed"),
        ("12-bit", simple(1, 1, 8000, 12, &d16), "12-bit"),
        ("16-bit float", simple(3, 1, 8000, 16, &d16), "16-bit"),
        ("no channels", simple(1, 0, 8000, 16, &d16), "0 channels"),
        (
            "too many channels",
            simple(1, 32, 8000, 16, &d16),
            "32 channels",
        ),
        ("rate 0", simple(1, 1, 0, 16, &d16), "0 Hz"),
        ("data before fmt", no_fmt, "no format before"),
        ("cut inside fmt", cut, "cut off"),
        ("only a header", b"RIFF\x04\0\0\0WAVE".to_vec(), "no format"),
    ];
    for (name, file, why) in rows {
        let error = read_wav(&file).expect_err(name);
        assert!(error.contains(why), "{name}: {error}");
    }
}

#[test]
fn mono() {
    assert_eq!(to_mono(&[0.5, -0.5, 1.0, 0.0], 2), [0.0, 0.5]);
    let three = to_mono(&[0.25, 0.5, 0.75], 3);
    assert_eq!(three.len(), 1);
    assert!((three[0] - 0.5).abs() < 1e-6);
    assert_eq!(to_mono(&[0.25, 0.5], 1), [0.25, 0.5]);
    // A frame cut off at the end goes.
    assert_eq!(to_mono(&[1.0, 1.0, 0.5], 2), [1.0]);
}

#[test]
fn resample_rows() {
    for (name, from, to) in [
        ("48 kHz to 16 kHz", 48000, 16000),
        ("44.1 kHz to 16 kHz", 44100, 16000),
        ("8 kHz to 16 kHz", 8000, 16000),
        ("22.05 kHz to 16 kHz", 22050, 16000),
    ] {
        // A 1 kHz tone keeps its pitch and level; one above the new rate's half does not fold back.
        let out = resample(&sine(1000.0, from, 1.0, 0.5), from, to);
        assert_eq!(out.len(), to as usize, "{name}");
        // (Away from the edges, where the filter sees only half of its taps.)
        let middle = &out[(to / 10) as usize..(to / 10 + to * 8 / 10) as usize];
        let a = amplitude_at(middle, to, 1000.0);
        assert!((a - 0.5).abs() < 0.02, "{name}: {a}");
        if from > to {
            let high = resample(&sine(9000.0, from, 1.0, 0.5), from, to);
            let middle = &high[(to / 10) as usize..(to / 10 + to * 8 / 10) as usize];
            let rms = (middle
                .iter()
                .map(|&s| f64::from(s) * f64::from(s))
                .sum::<f64>()
                / middle.len() as f64)
                .sqrt();
            assert!(rms < 0.02, "{name}: {rms}");
        }
    }
}

#[test]
fn resample_edges() {
    let input = [0.1f32, 0.2, 0.3];
    assert_eq!(resample(&input, 16000, 16000), input);
    assert_eq!(resample(&input, 0, 16000), input);
    assert_eq!(resample(&input, 16000, -1), input);
    assert!(resample(&[], 48000, 16000).is_empty());
    // A constant stays that constant to the edges (the filter's taps are normalised).
    let out = resample(&[0.25f32; 4800], 48000, 16000);
    assert_eq!(out.len(), 1600);
    for s in out {
        assert!((s - 0.25).abs() < 1e-3);
    }
}

#[test]
fn meter() {
    assert_eq!(meter_level(&[]), 0.0);
    assert_eq!(meter_level(&[0.0; 100]), 0.0);
    assert_eq!(meter_level(&[0.1, -1.0, 0.3]), 1.0);
    // -20 dB (0.1): two thirds of the way from -60 dB.
    assert!((meter_level(&[0.1]) - 2.0 / 3.0).abs() < 1e-6);
    // Below -60 dB: nothing.
    assert_eq!(meter_level(&[0.0005]), 0.0);
    assert!((meter_level(&[f32::NAN, 0.1]) - 2.0 / 3.0).abs() < 1e-6);
    assert_eq!(meter_level_i16(&[0, -32768, 100]), 1.0);
    assert!((meter_level_i16(&[3277]) - 2.0 / 3.0).abs() < 1e-3);
}
