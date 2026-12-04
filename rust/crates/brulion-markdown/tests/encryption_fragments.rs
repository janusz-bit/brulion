//! Port of the markdown-only functions of `tests/core/encryption/tst_encryption.cpp`
//! (`markdown/encrypted.h`): findFragments (+ _data), fragmentTextAndHints, maskForSearch,
//! notePaths. The rest of that file decrypts and encrypts (the `encryption` module's port).
//!
//! findFragments checks the payload with `crypto::decodeBase64`; here the payload is compared with
//! the fixture written into the row (stronger, and no Base64 decoder needed).

use brulion_markdown::{
    EncryptedSpan, EncryptedVersion, encrypted_fragment_at, encrypted_fragment_text,
    find_encrypted_fragments, is_encrypted_note_path, is_valid_encrypted_hint,
    mask_encrypted_fragments, may_contain_encrypted, replace_encrypted_fragments,
};

// meldfixtures.h
const INLINE_V0: &str = "+bFtH6Gldeu9TzwBrdYYND5+L1oY+xGJ2cVFPkO2x/VvKbfozgEP6uXbfh2sRxEnIxKDx7ExK/Rw/1CmI9P9Nwj5lYU7Uiec4IpZ0fF+H7qRlqk7PN59OPg=";
const INLINE_V1: &str = "J9Lef77CgY4RsRRHp4vPyJDz/2Oz8i1r1/J3DGwqzRHTlK5GEohgn68p5n0wYA8Dn9ssH8XHiknCPqkwItcRCGX85MCbmFDpag8RxRZxynopi5n6acR8z+K+gFjSmSvuWjzS4mT7hk6N";
const INLINE_V2: &str = "RlnsQriAmH0U5/O9fiS5eb6h7YXZQH+S7KOYIBsuyi6wYRW4tDzgVE1hpbf9gvcLbUrqDLf5BRwiOyRsETstoTwyIH4Wp+p1/lQIjQqEM2rS4jtorZ1t23yv5un/V0pJc2uKDZXddWBiuzoTFfvUx/Wtd8hPwKbwRA==";
const INLINE_V3: &str = "AQNbYAWeS1Nspelbi7JOIG57XRSQf2Bct+v9VEmfhtn+Buq5WLJoArGo6rHtagI04U4wokv4RMgLg3kQ+B4yeweYu7mW7ntkhqP+yjYe1otitOmpU6U8NCBxhlZ+xTYWrVB6D7BBeRppNBFA43qY3p/77I+Rnrg5Jg==";

#[test]
fn find_fragments() {
    let v3 = INLINE_V3;
    // (name, text, count, version, hidden, hint, payload of the first)
    let rows: Vec<(&str, String, usize, u8, bool, &str, &str)> = vec![
        (
            "hidden gamma",
            format!("Hasło: %%🔐γ {v3} 🔐%% koniec"),
            1,
            3,
            true,
            "",
            v3,
        ),
        ("visible gamma", format!("🔐γ {v3} 🔐"), 1, 3, false, "", v3),
        (
            "hint",
            format!("%%🔐γ 💡imię psa💡{v3} 🔐%%"),
            1,
            3,
            true,
            "imię psa",
            v3,
        ),
        (
            "beta",
            format!("%%🔐β {INLINE_V2} 🔐%%"),
            1,
            2,
            true,
            "",
            INLINE_V2,
        ),
        (
            "alpha visible",
            format!("🔐α {INLINE_V1} 🔐"),
            1,
            1,
            false,
            "",
            INLINE_V1,
        ),
        (
            "obsolete",
            format!("%%🔐 {INLINE_V0} 🔐%%"),
            1,
            0,
            true,
            "",
            INLINE_V0,
        ),
        (
            "two in a line",
            format!("%%🔐γ {v3} 🔐%% i 🔐γ {v3} 🔐"),
            2,
            3,
            true,
            "",
            v3,
        ),
        (
            "prose with locks",
            "🔐 hello 🔐 i 🔐γ krótko 🔐".to_string(),
            0,
            0,
            false,
            "",
            "",
        ),
        ("unclosed", format!("%%🔐γ {v3}"), 0, 0, false, "", ""),
        (
            "across lines",
            format!("%%🔐γ {}\n{} 🔐%%", &v3[..30], &v3[30..]),
            0,
            0,
            false,
            "",
            "",
        ),
        (
            "unclosed hint",
            format!("%%🔐γ 💡bez końca{v3} 🔐%%"),
            0,
            0,
            false,
            "",
            "",
        ),
        (
            "not base64",
            format!("%%🔐γ {}ż{} 🔐%%", &v3[..40], &v3[41..]),
            0,
            0,
            false,
            "",
            "",
        ),
        (
            "no space before suffix",
            format!("%%🔐γ {v3}🔐%%"),
            0,
            0,
            false,
            "",
            "",
        ),
        (
            "hidden prefix, visible suffix",
            format!("%%🔐γ {v3} 🔐 dalej"),
            1,
            3,
            false,
            "",
            v3,
        ),
        ("empty", String::new(), 0, 0, false, "", ""),
        ("lonely icon", "🔐".to_string(), 0, 0, false, "", ""),
        (
            "percent noise",
            format!("%%%🔐γ {v3} 🔐%%%"),
            1,
            3,
            true,
            "",
            v3,
        ),
    ];
    for (name, text, count, version, hidden, hint, payload) in rows {
        let spans = find_encrypted_fragments(&text);
        assert_eq!(spans.len(), count, "{name}");
        if count == 0 {
            continue;
        }
        let s: &EncryptedSpan = &spans[0];
        assert_eq!(s.version as u8, version, "{name}");
        assert_eq!(s.hidden, hidden, "{name}");
        assert_eq!(s.hint, hint, "{name}");
        // The ranges: the payload inside the fragment, the fragment found again exactly there.
        assert!(s.from <= s.payload_from && s.payload_to <= s.to, "{name}");
        assert_eq!(&text[s.payload_from..s.payload_to], payload, "{name}");
        let again = encrypted_fragment_at(&text, s.from, s.to);
        assert_eq!(again.as_ref(), Some(s), "{name}");
        assert!(
            encrypted_fragment_at(&text, s.from + 1, s.to).is_none(),
            "{name}"
        );
        assert!(may_contain_encrypted(&text), "{name}");
    }
}

#[test]
fn fragment_text_and_hints() {
    let payload = INLINE_V3;
    assert_eq!(
        encrypted_fragment_text(EncryptedVersion::Gamma, true, "", payload),
        format!("%%🔐γ {payload} 🔐%%")
    );
    assert_eq!(
        encrypted_fragment_text(EncryptedVersion::Gamma, false, "pies", payload),
        format!("🔐γ 💡pies💡{payload} 🔐")
    );
    assert_eq!(
        encrypted_fragment_text(EncryptedVersion::Beta, true, "", payload),
        format!("%%🔐β {payload} 🔐%%")
    );
    assert!(is_valid_encrypted_hint("Imię pierwszego psa"));
    assert!(is_valid_encrypted_hint(""));
    assert!(!is_valid_encrypted_hint("z 🔐 w środku"));
    assert!(!is_valid_encrypted_hint("💡"));
    assert!(!is_valid_encrypted_hint("dwie\nlinie"));
    // Every written fragment is found again with its hint and look.
    for hidden in [true, false] {
        let text = format!(
            "a {}",
            encrypted_fragment_text(EncryptedVersion::Gamma, hidden, "żółw", payload)
        );
        let spans = find_encrypted_fragments(&text);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].hidden, hidden);
        assert_eq!(spans[0].hint, "żółw");
        assert_eq!(spans[0].from, 2);
        assert_eq!(spans[0].to, text.len());
    }
}

#[test]
fn mask_for_search() {
    let fragment = format!("%%🔐γ 💡pies💡{INLINE_V3} 🔐%%");
    let text = format!("Początek\n{fragment} koniec\nDruga linia");
    let masked = mask_encrypted_fragments(&text);
    assert_eq!(masked.len(), text.len());
    // One space per byte of the fragment (the C++: per UTF-16 unit).
    assert_eq!(
        masked,
        format!(
            "Początek\n{} koniec\nDruga linia",
            " ".repeat(fragment.len())
        )
    );
    assert_eq!(mask_encrypted_fragments("bez szyfru"), "bez szyfru");
}

#[test]
fn replace_fragments() {
    let text = format!("a %%🔐γ {INLINE_V3} 🔐%% b 🔐γ {INLINE_V3} 🔐");
    assert_eq!(replace_encrypted_fragments(&text, "🔒"), "a 🔒 b 🔒");
    assert_eq!(
        replace_encrypted_fragments("bez 🔐 szyfru", "🔒"),
        "bez 🔐 szyfru"
    );
}

#[test]
fn note_paths() {
    assert!(is_encrypted_note_path("Sekrety/Hasła.mdenc"));
    assert!(is_encrypted_note_path("a.MDENC"));
    assert!(is_encrypted_note_path("stare.encrypted"));
    assert!(!is_encrypted_note_path("notatka.md"));
    assert!(!is_encrypted_note_path("mdenc"));
    assert!(!is_encrypted_note_path("x.mdenc.md"));
}
