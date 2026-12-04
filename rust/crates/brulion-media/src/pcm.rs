//! Sound as numbers (C++ `media/pcm.h`): WAV files — what the recorder writes where the device
//! encodes nothing better, and what speech recognition reads without a decoder —, samples as
//! floats in [-1, 1], mono at 16 kHz for Whisper, and the level the recorder's meter shows.
//!
//! ```
//! # use brulion_media::pcm::*;
//! # let bytes = wav_file(&Pcm { sample_rate: 48000, channels: 2, samples: vec![0.5; 960] });
//! let pcm = read_wav(&bytes).unwrap();
//! let speech = resample(&to_mono(&pcm.samples, pcm.channels), pcm.sample_rate, SPEECH_SAMPLE_RATE);
//! assert_eq!(speech.len(), 160);
//! ```

use std::f64::consts::PI;
use std::sync::OnceLock;

/// Samples of one recording: interleaved (left, right, left, …) floats in [-1, 1].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Pcm {
    pub sample_rate: i32,
    pub channels: i32,
    pub samples: Vec<f32>,
}

impl Pcm {
    pub fn frames(&self) -> i64 {
        if self.channels > 0 {
            self.samples.len() as i64 / i64::from(self.channels)
        } else {
            0
        }
    }

    pub fn duration_ms(&self) -> i64 {
        if self.sample_rate > 0 {
            self.frames() * 1000 / i64::from(self.sample_rate)
        } else {
            0
        }
    }
}

const FORMAT_PCM: u16 = 1;
const FORMAT_FLOAT: u16 = 3;
const FORMAT_EXTENSIBLE: u16 = 0xFFFE;

/// The sample rate Whisper listens at.
pub const SPEECH_SAMPLE_RATE: i32 = 16000;

fn u16_at(d: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([d[at], d[at + 1]])
}

fn u32_at(d: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(d[at..at + 4].try_into().expect("4 bytes"))
}

fn u64_at(d: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(d[at..at + 8].try_into().expect("8 bytes"))
}

fn peak_level(peak: f64) -> f64 {
    if peak <= 0.0 {
        return 0.0;
    }
    let db = 20.0 * peak.min(1.0).log10();
    ((db + 60.0) / 60.0).clamp(0.0, 1.0)
}

/// The 44 bytes that start a WAV file of 16-bit little-endian samples, `data_bytes` of them (a
/// recorder writes it with 0 first and again with the size once it stops).
pub fn wav_header(sample_rate: i32, channels: i32, data_bytes: i64) -> Vec<u8> {
    let data = data_bytes.clamp(0, 0xFFFF_FFFF - 36) as u32;
    let ch = channels.clamp(1, 16) as u16;
    let rate = sample_rate.max(1) as u32;
    let mut out = Vec::with_capacity(44);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&FORMAT_PCM.to_le_bytes());
    out.extend_from_slice(&ch.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(
        &rate
            .wrapping_mul(u32::from(ch))
            .wrapping_mul(2)
            .to_le_bytes(),
    );
    out.extend_from_slice(&(ch * 2).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    out
}

/// `samples` (floats in [-1, 1]) as 16-bit little-endian bytes, what a WAV file's data holds:
/// each clamped, NaN and infinities silence, rounded half away from zero.
pub fn to_pcm16(samples: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for &sample in samples {
        let s = if sample.is_finite() {
            sample.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let v = (s * if s < 0.0 { 32768.0f32 } else { 32767.0f32 }).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// A whole WAV file of `pcm` as 16-bit samples (each clamped to [-1, 1], rounded).
pub fn wav_file(pcm: &Pcm) -> Vec<u8> {
    let data = to_pcm16(&pcm.samples);
    let mut out = wav_header(pcm.sample_rate, pcm.channels, data.len() as i64);
    out.extend_from_slice(&data);
    out
}

/// The samples of a WAV file (RIFF/WAVE or RF64): integer PCM of 8, 16, 24 or 32 bits, floats of
/// 32 or 64 bits, also as WAVE_FORMAT_EXTENSIBLE, any number of channels (1–16), any rate (1 Hz –
/// 768 kHz). A data chunk shorter than it says (a recording cut off) gives what is there; a size
/// of 0 or 0xFFFFFFFF in the data chunk (a recorder that never wrote its sizes back) means "to
/// the end of the file". Anything else — compressed formats (μ-law, ADPCM, MP3 in WAV), no `fmt `
/// before `data`, a truncated header — is an error saying why (English, as the C++'s).
pub fn read_wav(bytes: &[u8]) -> Result<Pcm, String> {
    let d = bytes;
    let size = d.len();
    if size < 12 || (&d[..4] != b"RIFF" && &d[..4] != b"RF64") || &d[8..12] != b"WAVE" {
        return Err("not a WAV file".into());
    }
    let rf64 = &d[..4] == b"RF64";
    let mut format: u16 = 0;
    let mut channels: i32 = 0;
    let mut rate: i32 = 0;
    let mut bits: i32 = 0;
    let mut have_format = false;
    let mut rf64_data: i64 = -1; // RF64: the data's size from its ds64 chunk
    let mut at: usize = 12;
    while at + 8 <= size {
        let id = &d[at..at + 4];
        let chunk_size = u32_at(d, at + 4);
        let body = at + 8;
        if id == b"ds64" && chunk_size >= 16 && body + 16 <= size {
            rf64_data = u64_at(d, body + 8) as i64;
        } else if id == b"fmt " {
            if chunk_size < 16 || body + 16 > size {
                return Err("the WAV file's format is cut off".into());
            }
            format = u16_at(d, body);
            channels = i32::from(u16_at(d, body + 2));
            rate = u32_at(d, body + 4) as i32;
            bits = i32::from(u16_at(d, body + 14));
            if format == FORMAT_EXTENSIBLE {
                if chunk_size < 40 || body + 40 > size {
                    return Err("the WAV file's format is cut off".into());
                }
                format = u16_at(d, body + 24); // the sub-format GUID's first two bytes
            }
            have_format = true;
        } else if id == b"data" {
            if !have_format {
                return Err("the WAV file has no format before its samples".into());
            }
            if format != FORMAT_PCM && format != FORMAT_FLOAT {
                return Err(format!("the WAV file is compressed (format {format})"));
            }
            let floats = format == FORMAT_FLOAT;
            if (floats && bits != 32 && bits != 64)
                || (!floats && bits != 8 && bits != 16 && bits != 24 && bits != 32)
            {
                return Err(format!("the WAV file has {bits}-bit samples"));
            }
            if !(1..=16).contains(&channels) || !(1..=768_000).contains(&rate) {
                return Err(format!("the WAV file has {channels} channels at {rate} Hz"));
            }
            let rest = (size - body) as i64;
            let mut length = i64::from(chunk_size);
            if rf64 && chunk_size == 0xFFFF_FFFF && rf64_data >= 0 {
                length = rf64_data;
            } else if chunk_size == 0 || chunk_size == 0xFFFF_FFFF {
                length = rest;
            }
            let length = length.min(rest);
            let width = (bits / 8) as usize;
            let count =
                (length / (width as i64 * i64::from(channels))) as usize * channels as usize;
            let mut samples = Vec::with_capacity(count);
            for i in 0..count {
                let p = &d[body + i * width..body + (i + 1) * width];
                let v: f32 = if floats && bits == 32 {
                    f32::from_le_bytes(p.try_into().expect("4 bytes"))
                } else if floats {
                    f64::from_le_bytes(p.try_into().expect("8 bytes")) as f32
                } else if bits == 8 {
                    (f32::from(p[0]) - 128.0) / 128.0
                } else if bits == 16 {
                    f32::from(i16::from_le_bytes([p[0], p[1]])) / 32768.0
                } else if bits == 24 {
                    let s = ((u32::from(p[0]) << 8 | u32::from(p[1]) << 16 | u32::from(p[2]) << 24)
                        as i32)
                        >> 8;
                    s as f32 / 8_388_608.0
                } else {
                    (f64::from(i32::from_le_bytes(p.try_into().expect("4 bytes")))
                        / 2_147_483_648.0) as f32
                };
                samples.push(if v.is_finite() {
                    v.clamp(-1.0, 1.0)
                } else {
                    0.0
                });
            }
            return Ok(Pcm {
                sample_rate: rate,
                channels,
                samples,
            });
        }
        // Chunks are padded to an even size.
        at = body + chunk_size as usize + (chunk_size & 1) as usize;
    }
    Err(if have_format {
        "the WAV file has no samples".into()
    } else {
        "the WAV file has no format".into()
    })
}

/// Interleaved samples of `channels` channels as one channel: their mean (a frame cut off at the
/// end goes).
pub fn to_mono(interleaved: &[f32], channels: i32) -> Vec<f32> {
    if channels <= 1 {
        return interleaved.to_vec();
    }
    let channels = channels as usize;
    interleaved
        .chunks_exact(channels)
        .map(|frame| {
            let mut sum = 0.0f32;
            for &s in frame {
                sum += s;
            }
            sum / channels as f32
        })
        .collect()
}

const HALF_TAPS: usize = 16;
const TABLE_STEPS: usize = 256;

/// The windowed sinc (Blackman) of `HALF_TAPS` zero crossings, `TABLE_STEPS` points each.
fn kernel() -> &'static [f32] {
    static KERNEL: OnceLock<Vec<f32>> = OnceLock::new();
    KERNEL.get_or_init(|| {
        (0..HALF_TAPS * TABLE_STEPS + 2)
            .map(|i| {
                let x = i as f64 / TABLE_STEPS as f64;
                if x >= HALF_TAPS as f64 {
                    return 0.0;
                }
                let sinc = if x < 1e-9 {
                    1.0
                } else {
                    (PI * x).sin() / (PI * x)
                };
                let w = 0.42
                    + 0.5 * (PI * x / HALF_TAPS as f64).cos()
                    + 0.08 * (2.0 * PI * x / HALF_TAPS as f64).cos();
                (sinc * w) as f32
            })
            .collect()
    })
}

/// One channel from `from_rate` to `to_rate` samples a second: a windowed-sinc resampler (a
/// low-pass below the lower rate's half first, so nothing above it folds back), its taps
/// normalised (the edges keep their level). The same rate, a rate of 0 or less, or no samples:
/// unchanged.
pub fn resample(mono: &[f32], from_rate: i32, to_rate: i32) -> Vec<f32> {
    if from_rate <= 0 || to_rate <= 0 || from_rate == to_rate || mono.is_empty() {
        return mono.to_vec();
    }
    let table = kernel();
    let ratio = f64::from(to_rate) / f64::from(from_rate);
    let cutoff = 0.95 * ratio.min(1.0); // of the input's Nyquist rate
    let step = 1.0 / ratio; // input samples per output sample
    let reach = HALF_TAPS as f64 / cutoff; // input samples either side
    let in_count = mono.len();
    let out_count = (in_count as f64 * ratio).floor() as usize;
    let scale = cutoff * TABLE_STEPS as f64;
    let mut out = Vec::with_capacity(out_count);
    for o in 0..out_count {
        let centre = o as f64 * step;
        let first = 0.0f64.max((centre - reach).ceil()) as usize;
        let last = ((in_count - 1) as f64).min((centre + reach).floor()) as i64;
        let mut sum = 0.0f32;
        let mut weights = 0.0f32;
        let mut i = first as i64;
        while i <= last {
            let t = (i as f64 - centre).abs() * scale;
            let k = t as usize;
            if k < HALF_TAPS * TABLE_STEPS {
                let f = (t - k as f64) as f32;
                let w = table[k] + f * (table[k + 1] - table[k]);
                sum += w * mono[i as usize];
                weights += w;
            }
            i += 1;
        }
        out.push(if weights != 0.0 { sum / weights } else { 0.0 });
    }
    out
}

/// The level a meter shows for these samples: their peak in decibels below full scale mapped
/// linearly from -60 dB (0) to 0 dB (1); silence 0. NaN and infinities are left out.
pub fn meter_level(samples: &[f32]) -> f64 {
    let mut peak = 0.0f64;
    for &s in samples {
        if s.is_finite() {
            peak = peak.max(f64::from(s.abs()));
        }
    }
    peak_level(peak)
}

/// [`meter_level`] for 16-bit samples.
pub fn meter_level_i16(samples: &[i16]) -> f64 {
    let peak = samples
        .iter()
        .map(|&s| i32::from(s).abs())
        .max()
        .unwrap_or(0);
    peak_level(f64::from(peak) / 32768.0)
}
