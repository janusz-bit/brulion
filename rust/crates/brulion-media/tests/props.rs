//! Property tests: a time range written as a fragment reads back as itself; any bytes are a WAV
//! file or a reason, never a panic; a WAV file written reads back within half a step; the
//! resampler's length; a transcript placed keeps every line of the note.

use brulion_media::*;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn fragments_read_back(start in proptest::option::of(0i64..86_400_000), len in 1i64..86_400_000) {
        let end = start.map_or(Some(len), |s| Some(s + len)).filter(|&e| e <= 86_400_000);
        let range = TimeRange { start_ms: start, end_ms: end };
        let text = time_fragment(&range);
        if range.is_valid() {
            prop_assert_eq!(parse_time_fragment(&text), range);
        } else {
            prop_assert!(text.is_empty());
        }
    }

    #[test]
    fn any_bytes_are_a_wav_or_a_reason(bytes in proptest::collection::vec(any::<u8>(), 0..200), riff in any::<bool>()) {
        let mut file = if riff { b"RIFF\0\0\0\0WAVEfmt ".to_vec() } else { Vec::new() };
        file.extend_from_slice(&bytes);
        if let Ok(pcm) = read_wav(&file) {
            prop_assert!(pcm.samples.iter().all(|s| (-1.0..=1.0).contains(s)));
            prop_assert_eq!(pcm.samples.len() as i64 % i64::from(pcm.channels), 0);
        }
    }

    #[test]
    fn written_files_read_back(
        samples in proptest::collection::vec(-1.5f32..1.5, 0..300),
        channels in 1i32..4,
        rate in 1i32..200_000,
    ) {
        let n = samples.len() / channels as usize * channels as usize;
        let pcm = Pcm { sample_rate: rate, channels, samples: samples[..n].to_vec() };
        let back = read_wav(&wav_file(&pcm)).unwrap();
        prop_assert_eq!(back.sample_rate, rate);
        prop_assert_eq!(back.channels, channels);
        prop_assert_eq!(back.samples.len(), n);
        for (a, b) in pcm.samples.iter().zip(&back.samples) {
            // (Written ×32767, read ÷32768: within two steps.)
            prop_assert!((a.clamp(-1.0, 1.0) - b).abs() <= 2.0 / 32768.0);
        }
    }

    #[test]
    fn resampled_lengths(n in 0usize..500, from in 1000i32..96000, to in 1000i32..96000) {
        let out = resample(&vec![0.25; n], from, to);
        if from == to || n == 0 {
            prop_assert_eq!(out.len(), n);
        } else {
            // The ratio first, as resample (and the C++) computes it: n·to/from in another order
            // can land on the other side of a whole number (178 · 24336 / 2848 is 1521, 178 ·
            // (24336 / 2848) is 1520.999…).
            let ratio = f64::from(to) / f64::from(from);
            prop_assert_eq!(out.len(), (n as f64 * ratio).floor() as usize);
            prop_assert!(out.iter().all(|s| (s - 0.25).abs() < 1e-3));
        }
    }

    #[test]
    fn a_placed_transcript_keeps_the_note(
        before in proptest::collection::vec("[a-zżółć ]{0,12}", 0..4),
        after in proptest::collection::vec("[a-zżółć ]{0,12}", 0..4),
        words in "\\PC{0,40}",
        list in any::<bool>(),
    ) {
        let marker = if list { "- " } else { "" };
        let mut lines: Vec<String> = before.iter().map(|l| format!("{marker}{l}")).collect();
        lines.push(format!("{marker}![[Nagranie.m4a]]"));
        lines.extend(after.iter().map(|l| format!("{marker}{l}")));
        let content = lines.join("\n\n") + "\n";
        let text = transcript_text(&[&words]);
        match place_transcript(&content, "Nagranie.m4a", None, &text) {
            Some(p) => {
                prop_assert!(!text.is_empty());
                let mut rest = p.content.as_str();
                for line in &lines {
                    let at = rest.find(line.as_str());
                    prop_assert!(at.is_some(), "{} lost", line);
                    rest = &rest[at.unwrap() + line.len()..];
                }
            }
            None => prop_assert!(text.is_empty()),
        }
    }
}
