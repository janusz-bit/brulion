//! Property tests: files written with a key read back to the same text and hint, byte for byte
//! the same for the same random bytes; hostile files, payloads and spans never panic and never
//! open; the keyring never hands out more than asked, nor a password twice, nor one past its time.

use brulion_crypto::SecureBytes;
use brulion_encryption::*;
use brulion_markdown::{EncryptedSpan, EncryptedVersion};
use proptest::prelude::*;

fn note_key(bytes: &[u8], salt: &[u8]) -> NoteKey {
    NoteKey {
        key: SecureBytes::from_slice(bytes),
        salt: salt.to_vec(),
        iterations: DEFAULT_ITERATIONS,
    }
}

fn counting(seed: u8) -> impl FnMut(&mut [u8]) {
    let mut n = seed;
    move |out: &mut [u8]| {
        for b in out {
            *b = n;
            n = n.wrapping_add(1);
        }
    }
}

fn version() -> impl Strategy<Value = EncryptedVersion> {
    prop_oneof![
        Just(EncryptedVersion::Obsolete),
        Just(EncryptedVersion::Alpha),
        Just(EncryptedVersion::Beta),
        Just(EncryptedVersion::Gamma),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn written_files_open_with_their_key(
        text in "\\PC*",
        hint in "\\PC*",
        k in proptest::collection::vec(any::<u8>(), 32),
        salt in proptest::collection::vec(any::<u8>(), 16),
        seed in any::<u8>(),
    ) {
        let key = note_key(&k, &salt);
        let mut random = counting(seed);
        let file = write_note_file_with_key(&text, &key, &hint, Some(&mut random)).unwrap();
        let mut again = counting(seed);
        prop_assert_eq!(&file, &write_note_file_with_key(&text, &key, &hint, Some(&mut again)).unwrap());
        let read = read_note_file(&file).unwrap();
        prop_assert_eq!(&read.version, "3.0");
        prop_assert_eq!(&read.hint, &hint);
        prop_assert_eq!(read.iterations, DEFAULT_ITERATIONS);
        let opened = open_note_with_key(&file, &key);
        prop_assert!(opened.ok());
        prop_assert_eq!(opened.text.as_str(), text.as_str());
        prop_assert_eq!(&opened.hint, &hint);
        // Another key with the same salt and rounds: the tag says no.
        let mut other = k.clone();
        other[0] ^= 1;
        prop_assert_eq!(open_note_with_key(&file, &note_key(&other, &salt)).failure, Some(Failure::WrongPassword));
    }

    #[test]
    fn hostile_files_never_panic(file in "\\PC*", k in proptest::collection::vec(any::<u8>(), 32)) {
        let read = read_note_file(&file);
        if file.is_empty() {
            prop_assert!(read.unwrap().blank);
        }
        let opened = open_note_with_key(&file, &note_key(&k, &[0; 16]));
        if !file.is_empty() {
            prop_assert!(!opened.ok());
        }
        prop_assert!(opened.text.is_empty() || opened.ok());
    }

    #[test]
    fn hostile_payloads_never_panic(v in version(), payload in "[A-Za-z0-9+/= \\nż]{0,120}") {
        let iterations = payload_iterations(v, &payload);
        if v == EncryptedVersion::Gamma {
            prop_assert!(iterations == 0 || (MIN_ITERATIONS..=MAX_ITERATIONS).contains(&iterations));
        }
        // (Only the cheap versions are tried: β and γ derive 210 000 rounds and more.)
        if matches!(v, EncryptedVersion::Obsolete | EncryptedVersion::Alpha) {
            prop_assert!(decrypt_payload(v, &payload, &SecureBytes::from_utf8("żółw")).is_err());
        }
    }

    #[test]
    fn spans_anywhere_never_panic(text in "\\PC{0,40}", a in 0usize..80, b in 0usize..80) {
        let span = EncryptedSpan { payload_from: a, payload_to: b, from: a, to: b, ..EncryptedSpan::default() };
        prop_assert!(decrypt_fragment(&text, &span, &SecureBytes::from_utf8("p")).is_err());
        let replaced = replace_range(&text, a, b, "ż");
        prop_assert!(replaced.contains('ż'));
        prop_assert!(replaced.len() <= text.len() + 'ż'.len_utf8());
    }

    #[test]
    fn keyring_limits(
        ops in proptest::collection::vec((0u8..4, 0usize..4, 0usize..3, 0i64..100), 0..40),
        limit in 0usize..4,
    ) {
        let pages = ["a.md", "b.md", "Sekrety/c.md", "d.md"];
        let words = ["jeden", "dwa", "żółw"];
        let mut ring = Keyring::new(50);
        let mut now = 0;
        for (op, page, word, step) in ops {
            now += step;
            match op {
                0 => ring.remember(pages[page], &SecureBytes::from_utf8(words[word]), now),
                1 => ring.touch(now),
                2 => { ring.expire(now); }
                _ => ring.renamed("Sekrety", "Tajne"),
            }
            let got = ring.candidates(pages[page], now, limit);
            prop_assert!(got.len() <= limit);
            for (i, p) in got.iter().enumerate() {
                prop_assert!(!got[..i].contains(p));
            }
            if let Some(at) = ring.expires_at()
                && now >= at
            {
                prop_assert!(got.is_empty());
                prop_assert!(ring.password_for(pages[page], now).is_none());
            }
        }
    }
}
