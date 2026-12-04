//! `tst_encryption.cpp` ported function by function, every row: every format Meld Encrypt wrote,
//! read from fixtures the plugin itself made (`meldfixtures`); what Brulion writes equal byte for
//! byte to the plugin's own output for the same random bytes; wrong passwords; malformed, tampered
//! and hostile payloads and files; the edits (encrypt, save again, change the password, decrypt in
//! place) and the session's keyring. The four functions on the fragments' syntax alone
//! (`findFragments`, `fragmentTextAndHints`, `maskForSearch`, `notePaths`) are ported in
//! `brulion-markdown`'s `tests/encryption_fragments.rs`; `legacyFixtures` here finds and opens.

mod meldfixtures;

use brulion_crypto::{Base64Mode, SecureBytes, decode_base64, encode_base64};
use brulion_encryption::*;
use brulion_markdown::{EncryptedSpan, EncryptedVersion, find_encrypted_fragments};
use brulion_qtjson::{JsonFormat, Value};
use meldfixtures as mf;

fn pw(text: &str) -> SecureBytes {
    SecureBytes::from_utf8(text)
}

/// 0, 1, 2, … as Meld Encrypt's fixtures were made with (`mf::DETERMINISTIC_*`).
fn counting() -> impl FnMut(&mut [u8]) {
    let mut n: u8 = 0;
    move |out: &mut [u8]| {
        for b in out {
            *b = n;
            n = n.wrapping_add(1);
        }
    }
}

/// A v3 payload whose bytes were changed by `edit`, Base64 again.
fn edited_v3(payload: &str, edit: impl FnOnce(&mut Vec<u8>)) -> String {
    let mut bytes = decode_base64(payload, Base64Mode::Strict).unwrap();
    edit(&mut bytes);
    encode_base64(&bytes)
}

/// The file `json` with the member at `path` ("kdf.iterations") replaced by `value` (`None`:
/// removed), written compact as `QJsonDocument` writes it.
fn edited_file(json: &str, path: &str, value: Option<Value>) -> String {
    let Value::Object(mut root) = brulion_qtjson::parse(json.as_bytes()).unwrap() else {
        panic!("an object");
    };
    let parts: Vec<&str> = path.split('.').collect();
    if parts.len() == 1 {
        match value {
            None => {
                root.remove(parts[0]);
            }
            Some(v) => root.insert(parts[0], v),
        }
    } else {
        let mut inner = root.value(parts[0]).to_object();
        match value {
            None => {
                inner.remove(parts[1]);
            }
            Some(v) => inner.insert(parts[1], v),
        }
        root.insert(parts[0], inner);
    }
    brulion_qtjson::to_json(&Value::Object(root), JsonFormat::Compact)
}

fn text(d: &Decrypted) -> &str {
    d.as_ref().map(|t| t.as_str()).unwrap_or("")
}

fn meld_inline_rows() -> Vec<(&'static str, EncryptedVersion, &'static str, &'static str)> {
    vec![
        (
            "v0 obsolete",
            EncryptedVersion::Obsolete,
            mf::INLINE_V0,
            mf::TEXT,
        ),
        ("v1 alpha", EncryptedVersion::Alpha, mf::INLINE_V1, mf::TEXT),
        ("v2 beta", EncryptedVersion::Beta, mf::INLINE_V2, mf::TEXT),
        ("v3 gamma", EncryptedVersion::Gamma, mf::INLINE_V3, mf::TEXT),
        (
            "v3 empty text",
            EncryptedVersion::Gamma,
            mf::INLINE_V3_EMPTY,
            "",
        ),
        (
            "v3 300000 rounds",
            EncryptedVersion::Gamma,
            mf::INLINE_V3_ITER300K,
            mf::TEXT,
        ),
    ]
}

#[test]
fn meld_inline() {
    for (name, version, payload, expected) in meld_inline_rows() {
        let d = decrypt_payload(version, payload, &pw(mf::PASSWORD));
        assert_eq!(text(&d), expected, "{name}");
        assert!(d.is_ok(), "{name}");
    }
}

#[test]
fn meld_inline_wrong_password() {
    for (name, version, payload, _) in meld_inline_rows() {
        for wrong in ["hasło-zółw 🔑", ""] {
            let d = decrypt_payload(version, payload, &pw(wrong));
            assert_eq!(d.err(), Some(Failure::WrongPassword), "{name}");
        }
        // A payload read as another version: never the text.
        let other = if version == EncryptedVersion::Gamma {
            EncryptedVersion::Beta
        } else {
            EncryptedVersion::Gamma
        };
        assert!(
            decrypt_payload(other, payload, &pw(mf::PASSWORD)).is_err(),
            "{name}"
        );
    }
}

#[test]
fn meld_notes() {
    let rows: [(&str, &str, &str, &str, &str, &str, u32); 5] = [
        ("1.0", mf::FILE_V1, mf::PASSWORD, mf::TEXT, "1.0", "", 1000),
        (
            "2.0",
            mf::FILE_V2,
            mf::PASSWORD,
            mf::TEXT,
            "2.0",
            "stara",
            210_000,
        ),
        (
            "3.0",
            mf::FILE_V3,
            mf::PASSWORD,
            mf::TEXT,
            "3.0",
            "Podpowiedź: zwierzę",
            220_000,
        ),
        (
            "3.0 compact, other order",
            mf::FILE_V3_COMPACT,
            "p",
            "Krótki",
            "3.0",
            "podpowiedź",
            220_000,
        ),
        (
            "plugin's v2 note",
            mf::LEGACY_WHOLE,
            mf::LEGACY_PASSWORD,
            mf::LEGACY_TEXT,
            "2.0",
            "legacy test",
            210_000,
        ),
    ];
    for (name, file, password, expected, version, hint, iterations) in rows {
        let read = read_note_file(file).unwrap();
        assert_eq!(read.version, version, "{name}");
        assert_eq!(read.hint, hint, "{name}");
        assert_eq!(read.iterations, iterations, "{name}");
        assert!(!read.blank, "{name}");
        let d = decrypt_note(file, &pw(password));
        assert_eq!(text(&d), expected, "{name}");
        assert!(d.is_ok());
        assert_eq!(
            decrypt_note(file, &pw(&format!("{password}x"))).err(),
            Some(Failure::WrongPassword),
            "{name}"
        );
    }
}

#[test]
fn legacy_fixtures() {
    // The plugin's beta marker in a note, found and opened.
    let note = format!("Przed tekstem {} i po nim.", mf::LEGACY_INLINE);
    let spans = find_encrypted_fragments(&note);
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].version, EncryptedVersion::Beta);
    assert!(spans[0].hidden);
    assert!(spans[0].hint.is_empty());
    assert_eq!(&note[spans[0].from..spans[0].to], mf::LEGACY_INLINE);
    let d = decrypt_fragment(&note, &spans[0], &pw(mf::LEGACY_PASSWORD));
    assert_eq!(text(&d), mf::LEGACY_TEXT);
}

/// The file with its random parts (data, salt, IV) replaced by "…".
fn skeleton(file: &str) -> String {
    let mut out = String::new();
    let mut rest = file;
    while let Some(at) = ["\"encodedData\": \"", "\"salt\": \"", "\"iv\": \""]
        .iter()
        .filter_map(|k| rest.find(k).map(|i| (i, k.len())))
        .min()
    {
        let (i, len) = at;
        out.push_str(&rest[..i + len]);
        rest = &rest[i + len..];
        let end = rest.find('"').unwrap();
        out.push('…');
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

#[test]
fn writes_what_the_plugin_writes() {
    // The same random bytes give the plugin's bytes exactly: payload and file.
    let mut random = counting();
    assert_eq!(
        encrypt_payload(
            mf::TEXT,
            &pw(mf::PASSWORD),
            Some(&mut random),
            DEFAULT_ITERATIONS
        ),
        mf::DETERMINISTIC_INLINE
    );
    let mut random = counting();
    assert_eq!(
        write_note_file(
            mf::TEXT,
            &pw(mf::PASSWORD),
            mf::DETERMINISTIC_HINT,
            Some(&mut random),
            DEFAULT_ITERATIONS
        ),
        mf::DETERMINISTIC_FILE
    );
    // The plugin's FILE_V3 has exactly our layout (only the random parts differ).
    let ours = write_note_file(
        "x",
        &pw("p"),
        "Podpowiedź: zwierzę",
        None,
        DEFAULT_ITERATIONS,
    );
    assert_eq!(skeleton(&ours), skeleton(mf::FILE_V3));
    assert!(skeleton(&ours).contains("\"salt\": \"…\""));
}

#[test]
fn round_trips() {
    let long = "ż".repeat(20000);
    let rows = [
        ("polish", "Zażółć gęślą jaźń — ĄĆĘŁŃÓŚŹŻ", "żółw"),
        ("empty text", "", "hasło"),
        ("empty password", "tekst", ""),
        (
            "lines and markdown",
            "- [ ] zadanie 📅 2026-11-20\n  - [[Strona]] #tag\r\n```\nkod\n```",
            "długie hasło z odstępami i znakami !@#$%^&*()",
        ),
        ("emoji and markers", "🔐γ nie fragment 🔐 💡 %% ` *", "🔑"),
        ("long", long.as_str(), "p"),
    ];
    for (name, plain, password) in rows {
        let payload = encrypt_payload(plain, &pw(password), None, DEFAULT_ITERATIONS);
        let back = decrypt_payload(EncryptedVersion::Gamma, &payload, &pw(password));
        assert_eq!(text(&back), plain, "{name}");
        assert!(back.is_ok(), "{name}");
        let file = write_note_file(plain, &pw(password), "podpowiedź", None, DEFAULT_ITERATIONS);
        let read = read_note_file(&file).unwrap();
        assert_eq!(read.version, "3.0");
        assert_eq!(read.hint, "podpowiedź");
        let back = decrypt_note(&file, &pw(password));
        assert_eq!(text(&back), plain, "{name}");
        // Fresh salt and IV each time.
        assert_ne!(
            encrypt_payload(plain, &pw(password), None, DEFAULT_ITERATIONS),
            payload
        );
    }
}

#[test]
fn malformed_payloads() {
    use EncryptedVersion::*;
    let v3 = mf::INLINE_V3;
    let rows: Vec<(&str, EncryptedVersion, String, Failure)> = vec![
        ("v3 not base64", Gamma, "!!!!".into(), Failure::Malformed),
        (
            "v3 unpadded",
            Gamma,
            v3.replace('=', ""),
            Failure::Malformed,
        ),
        (
            "v3 white space",
            Gamma,
            format!("{} {}", &v3[..20], &v3[20..]),
            Failure::Malformed,
        ),
        (
            "v3 header only",
            Gamma,
            encode_base64(&[1u8; 47]),
            Failure::Malformed,
        ),
        (
            "v3 other suite",
            Gamma,
            edited_v3(v3, |b| b[0] = 2),
            Failure::Unsupported,
        ),
        (
            "v3 too few rounds",
            Gamma,
            edited_v3(v3, |b| {
                b[1] = 0;
                b[2] = 0;
                b[3] = 1;
            }),
            Failure::Unsupported,
        ),
        (
            "v3 too many rounds",
            Gamma,
            edited_v3(v3, |b| {
                b[1] = 0xff;
                b[2] = 0xff;
                b[3] = 0xff;
            }),
            Failure::Unsupported,
        ),
        // Rounds changed within the bounds: authenticated (another key and another AAD).
        (
            "v3 other rounds",
            Gamma,
            edited_v3(v3, |b| b[3] = b[3].wrapping_add(1)),
            Failure::WrongPassword,
        ),
        (
            "v3 salt changed",
            Gamma,
            edited_v3(v3, |b| b[5] ^= 1),
            Failure::WrongPassword,
        ),
        (
            "v3 iv changed",
            Gamma,
            edited_v3(v3, |b| b[21] ^= 1),
            Failure::WrongPassword,
        ),
        (
            "v3 tag cut",
            Gamma,
            edited_v3(v3, |b| {
                b.pop();
            }),
            Failure::WrongPassword,
        ),
        (
            "v2 short",
            Beta,
            encode_base64(&[b'x'; 47]),
            Failure::Malformed,
        ),
        (
            "v1 short",
            Alpha,
            encode_base64(&[b'x'; 31]),
            Failure::Malformed,
        ),
        (
            "v0 short",
            Obsolete,
            encode_base64(&[b'x'; 15]),
            Failure::Malformed,
        ),
        ("v2 not base64", Beta, "żółw".into(), Failure::Malformed),
        (
            "v2 changed",
            Beta,
            edited_v3(mf::INLINE_V2, |b| b[40] ^= 4),
            Failure::WrongPassword,
        ),
        ("empty", Gamma, String::new(), Failure::Malformed),
        (
            "too large",
            Gamma,
            "A".repeat(MAX_ENCODED_SIZE + 4),
            Failure::TooLarge,
        ),
    ];
    for (name, version, payload, failure) in rows {
        let d = decrypt_payload(version, &payload, &pw(mf::PASSWORD));
        assert_eq!(d.err(), Some(failure), "{name}");
    }
}

#[test]
fn malformed_files() {
    let v3 = mf::FILE_V3;
    let e = |path: &str, value: Option<Value>| edited_file(v3, path, value);
    let b64 = |byte: u8, n: usize| Value::from(encode_base64(&vec![byte; n]));
    let rows: Vec<(&str, String, Failure)> = vec![
        ("not json", "to nie jest JSON".into(), Failure::Malformed),
        ("markdown", "# Tytuł\n\nTreść".into(), Failure::Malformed),
        ("array", "[1, 2]".into(), Failure::Malformed),
        ("white space only", "  \n".into(), Failure::Malformed),
        ("no hint", e("hint", None), Failure::Malformed),
        (
            "hint not a string",
            e("hint", Some(5.into())),
            Failure::Malformed,
        ),
        ("no data", e("encodedData", None), Failure::Malformed),
        (
            "version 4.0",
            e("version", Some("4.0".into())),
            Failure::Unsupported,
        ),
        (
            "version number",
            e("version", Some(3.into())),
            Failure::Malformed,
        ),
        (
            "unknown key",
            e("extra", Some("x".into())),
            Failure::Unsupported,
        ),
        (
            "unknown kdf key",
            e("kdf.pepper", Some("x".into())),
            Failure::Unsupported,
        ),
        (
            "sha-256",
            e("kdf.hash", Some("SHA-256".into())),
            Failure::Unsupported,
        ),
        (
            "aes-128",
            e("cipher.keyLength", Some(128.into())),
            Failure::Unsupported,
        ),
        (
            "short tag",
            e("cipher.tagLength", Some(96.into())),
            Failure::Unsupported,
        ),
        (
            "too few rounds",
            e("kdf.iterations", Some(219_999.into())),
            Failure::Unsupported,
        ),
        (
            "fractional rounds",
            e("kdf.iterations", Some(220_000.5.into())),
            Failure::Unsupported,
        ),
        (
            "rounds as text",
            e("kdf.iterations", Some("220000".into())),
            Failure::Unsupported,
        ),
        (
            "too many rounds",
            e("kdf.iterations", Some(2_000_001.into())),
            Failure::Unsupported,
        ),
        ("no kdf", e("kdf", None), Failure::Malformed),
        (
            "short salt",
            e("kdf.salt", Some(b64(b's', 15))),
            Failure::Malformed,
        ),
        (
            "long iv",
            e("cipher.iv", Some(b64(b'i', 16))),
            Failure::Malformed,
        ),
        (
            "short data",
            e("encodedData", Some(b64(b'd', 15))),
            Failure::Malformed,
        ),
        (
            "data not canonical",
            e("encodedData", Some("YR==".into())),
            Failure::Malformed,
        ),
        // Changed parameters within the bounds: the AAD and the key differ — never decrypted.
        (
            "other rounds",
            e("kdf.iterations", Some(220_001.into())),
            Failure::WrongPassword,
        ),
        (
            "other salt",
            e("kdf.salt", Some(b64(b's', 16))),
            Failure::WrongPassword,
        ),
    ];
    for (name, file, failure) in rows {
        let d = decrypt_note(&file, &pw(mf::PASSWORD));
        assert_eq!(d.err(), Some(failure), "{name}");
        if failure != Failure::WrongPassword {
            assert_eq!(read_note_file(&file).err(), Some(failure), "{name}");
        }
    }
}

#[test]
fn hint_is_public_but_parameters_are_not() {
    // The hint is not authenticated (the plugin's design): changing it keeps the note readable.
    let changed = edited_file(mf::FILE_V3, "hint", Some("inna podpowiedź".into()));
    assert_eq!(read_note_file(&changed).unwrap().hint, "inna podpowiedź");
    assert_eq!(text(&decrypt_note(&changed, &pw(mf::PASSWORD))), mf::TEXT);
}

#[test]
fn blank_files() {
    let read = read_note_file("").unwrap();
    assert!(read.blank);
    assert!(decrypt_note("", &pw("cokolwiek")).is_ok());
    // Older files with no data are empty notes too (the plugin's reader).
    let empty_v2 = r#"{"version":"2.0","hint":"","encodedData":""}"#;
    let d = decrypt_note(empty_v2, &pw("x"));
    assert!(d.is_ok());
    assert!(text(&d).is_empty());
}

#[test]
fn open_notes_keep_their_key() {
    // A v3 note: its own salt and rounds, the plugin's note read again with the key alone.
    let opened = open_note(mf::FILE_V3, &pw(mf::PASSWORD), None);
    assert!(opened.ok());
    assert_eq!(opened.text.as_str(), mf::TEXT);
    assert_eq!(opened.hint, "Podpowiedź: zwierzę");
    assert_eq!(opened.key.iterations, 220_000);
    assert_eq!(encode_base64(&opened.key.salt), "40ShtIjS+ZA7VMyYOnQgdw==");
    assert_eq!(
        open_note_with_key(mf::FILE_V3, &opened.key).text.as_str(),
        mf::TEXT
    );
    // A save with the key: no derivation, the same salt, a fresh IV, readable with the password.
    let saved =
        write_note_file_with_key("Zmieniona treść", &opened.key, &opened.hint, None).unwrap();
    assert!(saved.contains("\"salt\": \"40ShtIjS+ZA7VMyYOnQgdw==\""));
    assert_ne!(
        saved,
        write_note_file_with_key("Zmieniona treść", &opened.key, &opened.hint, None).unwrap()
    );
    assert_eq!(
        text(&decrypt_note(&saved, &pw(mf::PASSWORD))),
        "Zmieniona treść"
    );
    assert_eq!(
        open_note_with_key(&saved, &opened.key).text.as_str(),
        "Zmieniona treść"
    );
    // Another salt (the plugin saved it again elsewhere): the key alone says no, the password
    // opens it.
    let elsewhere = write_note_file(
        "Z innego urządzenia",
        &pw(mf::PASSWORD),
        "h",
        None,
        DEFAULT_ITERATIONS,
    );
    assert_eq!(
        open_note_with_key(&elsewhere, &opened.key).failure,
        Some(Failure::WrongPassword)
    );
    assert_eq!(
        open_note(&elsewhere, &pw(mf::PASSWORD), None).text.as_str(),
        "Z innego urządzenia"
    );
    // A wrong password: no key handed out.
    let wrong = open_note(mf::FILE_V3, &pw("nie to"), None);
    assert_eq!(wrong.failure, Some(Failure::WrongPassword));
    assert!(wrong.key.is_null());
    // An older note: a fresh v3 key, so the next save is v3.
    let old = open_note(mf::FILE_V2, &pw(mf::PASSWORD), None);
    assert!(old.ok());
    assert_eq!(old.text.as_str(), mf::TEXT);
    assert_eq!(old.key.iterations, DEFAULT_ITERATIONS);
    let again = write_note_file_with_key(&old.text, &old.key, &old.hint, None).unwrap();
    assert_eq!(read_note_file(&again).unwrap().version, "3.0");
    assert_eq!(
        open_note_with_key(mf::FILE_V2, &old.key).failure,
        Some(Failure::WrongPassword)
    );
    // A blank file: an empty note and a key for its first save.
    let blank = open_note("", &pw("nowe"), None);
    assert!(blank.ok());
    assert!(!blank.key.is_null());
    let first = write_note_file_with_key("Pierwsza", &blank.key, "", None).unwrap();
    assert_eq!(text(&decrypt_note(&first, &pw("nowe"))), "Pierwsza");
    // Malformed files are refused before any derivation.
    assert_eq!(
        open_note("{", &pw("p"), None).failure,
        Some(Failure::Malformed)
    );
    assert!(write_note_file_with_key("x", &NoteKey::default(), "", None).is_none());
}

#[test]
fn iterations_of_payloads() {
    use EncryptedVersion::*;
    assert_eq!(payload_iterations(Gamma, mf::INLINE_V3), 220_000);
    assert_eq!(payload_iterations(Gamma, mf::INLINE_V3_ITER300K), 300_000);
    assert_eq!(payload_iterations(Beta, mf::INLINE_V2), 210_000);
    assert_eq!(payload_iterations(Alpha, mf::INLINE_V1), 1000);
    assert_eq!(payload_iterations(Gamma, "!!"), 0);
    assert_eq!(
        payload_iterations(Gamma, &edited_v3(mf::INLINE_V3, |b| b[1] = 0x7f)),
        0
    );
}

#[test]
fn failure_messages() {
    for f in [
        Failure::WrongPassword,
        Failure::Malformed,
        Failure::Unsupported,
        Failure::TooLarge,
    ] {
        assert!(!failure_message(f).is_empty());
    }
}

#[test]
fn encrypt_and_decrypt_fragments() {
    let secret = "PIN do sejfu: 4711, kod: żółć";
    let fragment = encrypt_fragment(secret, &pw("hasło"), "zwykłe", true, None).unwrap();
    assert!(fragment.starts_with("%%🔐γ 💡zwykłe💡"));
    assert!(fragment.ends_with(" 🔐%%"));
    let note = format!("- Bank: {fragment}\n- Inne");
    let spans = find_encrypted_fragments(&note);
    assert_eq!(spans.len(), 1);
    assert_eq!(
        text(&decrypt_fragment(&note, &spans[0], &pw("hasło"))),
        secret
    );
    assert_eq!(
        decrypt_fragment(&note, &spans[0], &pw("haslo")).err(),
        Some(Failure::WrongPassword)
    );
    // Visible look, no hint.
    let visible = encrypt_fragment(secret, &pw("hasło"), "", false, None).unwrap();
    assert!(visible.starts_with("🔐γ ") && visible.ends_with(" 🔐"));
    // A hint the markers forbid: nothing.
    assert!(encrypt_fragment(secret, &pw("hasło"), "zła 💡", true, None).is_none());
    // A span outside the text is malformed, never a crash.
    let bogus = EncryptedSpan {
        payload_from: 5,
        payload_to: 500,
        ..EncryptedSpan::default()
    };
    assert_eq!(
        decrypt_fragment("krótki", &bogus, &pw("x")).err(),
        Some(Failure::Malformed)
    );
    // (Rust only) a span off a character boundary or reversed: malformed too.
    let inside = EncryptedSpan {
        payload_from: 2,
        payload_to: 4,
        ..EncryptedSpan::default()
    };
    assert_eq!(
        decrypt_fragment("krótki", &inside, &pw("x")).err(),
        Some(Failure::Malformed)
    );
    let reversed = EncryptedSpan {
        payload_from: 4,
        payload_to: 2,
        ..EncryptedSpan::default()
    };
    assert_eq!(
        decrypt_fragment("krótki", &reversed, &pw("x")).err(),
        Some(Failure::Malformed)
    );
}

#[test]
fn reencrypt_upgrades_and_keeps_look() {
    let beta = format!("🔐β 💡stara💡{} 🔐", mf::INLINE_V2);
    let span = find_encrypted_fragments(&beta).remove(0);
    assert_eq!(span.version, EncryptedVersion::Beta);
    let again = reencrypt_fragment(&span, "Nowa treść", &pw(mf::PASSWORD), None).unwrap();
    let upgraded = find_encrypted_fragments(&again).remove(0);
    assert_eq!(upgraded.version, EncryptedVersion::Gamma);
    assert!(!upgraded.hidden);
    assert_eq!(upgraded.hint, "stara");
    assert_eq!(
        text(&decrypt_fragment(&again, &upgraded, &pw(mf::PASSWORD))),
        "Nowa treść"
    );
}

#[test]
fn change_password() {
    let note = format!(
        "A {} B",
        encrypt_fragment("tajemnica", &pw("stare"), "stara", true, None).unwrap()
    );
    let span = find_encrypted_fragments(&note).remove(0);
    assert_eq!(
        change_fragment_password(&note, &span, &pw("złe"), &pw("nowe"), "nowa", None).err(),
        Some(Failure::WrongPassword)
    );
    let changed =
        change_fragment_password(&note, &span, &pw("stare"), &pw("nowe"), "nowa", None).unwrap();
    assert!(changed.starts_with("A ") && changed.ends_with(" B"));
    let now = find_encrypted_fragments(&changed).remove(0);
    assert_eq!(now.hint, "nowa");
    assert_eq!(
        text(&decrypt_fragment(&changed, &now, &pw("nowe"))),
        "tajemnica"
    );
    assert_eq!(
        decrypt_fragment(&changed, &now, &pw("stare")).err(),
        Some(Failure::WrongPassword)
    );
    // (Rust only) a forbidden new hint: malformed, as the C++.
    assert_eq!(
        change_fragment_password(&note, &span, &pw("stare"), &pw("nowe"), "a\nb", None).err(),
        Some(Failure::Malformed)
    );
}

#[test]
fn decrypt_in_place_keeps_the_rest() {
    let note = format!(
        "Przed\r\nKod: {} po\r\n",
        encrypt_fragment("1234\nlinia", &pw("p"), "", true, None).unwrap()
    );
    let span = find_encrypted_fragments(&note).remove(0);
    assert!(decrypt_in_place(&note, &span, &pw("q")).is_err());
    assert_eq!(
        decrypt_in_place(&note, &span, &pw("p")).unwrap(),
        "Przed\r\nKod: 1234\nlinia po\r\n"
    );
}

#[test]
fn ciphertext_hides_the_plaintext() {
    let secret = "żółwie tajne słowo";
    let fragment = encrypt_fragment(secret, &pw("p"), "", true, None).unwrap();
    let file = write_note_file(secret, &pw("p"), "hint", None, DEFAULT_ITERATIONS);
    for word in secret.split(' ') {
        assert!(!fragment.contains(word));
        assert!(!file.contains(word));
    }
}

#[test]
fn replace_range_clamps() {
    assert_eq!(replace_range("abcdef", 2, 4, "XY"), "abXYef");
    assert_eq!(replace_range("abc", 5, 9, "!"), "abc!");
    assert_eq!(replace_range("abc", 2, 1, "!"), "ab!c");
    // Inside a character: its start.
    assert_eq!(replace_range("żółw", 1, 3, "-"), "-ółw");
}

fn s(b: &SecureBytes) -> String {
    b.to_utf8_string()
}

#[test]
fn keyring_remembers_per_page() {
    let mut ring = Keyring::new(60000);
    assert!(ring.candidates("a.md", 0, 2).is_empty());
    ring.remember("a.md", &pw("jeden"), 1000);
    ring.remember("b.md", &pw("dwa"), 2000);
    ring.remember("c.md", &pw("jeden"), 3000);
    assert_eq!(ring.len(), 3);
    // The page's own first, then by last use; no password twice; at most `limit`.
    let got = ring.candidates("b.md", 4000, 2);
    assert_eq!(got.len(), 2);
    assert_eq!(s(&got[0]), "dwa");
    assert_eq!(s(&got[1]), "jeden");
    let got = ring.candidates("nowa.md", 4000, 5);
    assert_eq!(got.len(), 2); // "jeden" once
    assert_eq!(s(&got[0]), "jeden");
    assert_eq!(s(&ring.password_for("b.md", 4000).unwrap()), "dwa");
    assert!(ring.password_for("nowa.md", 4000).is_none());
    // A page's password replaced.
    ring.remember("b.md", &pw("trzy"), 5000);
    assert_eq!(s(&ring.password_for("b.md", 5000).unwrap()), "trzy");
    ring.forget("b.md");
    assert!(ring.password_for("b.md", 5000).is_none());
    ring.clear();
    assert!(ring.is_empty());
    assert_eq!(ring.expires_at(), None);
    // Empty passwords are not remembered.
    ring.remember("a.md", &pw(""), 6000);
    assert!(ring.is_empty());
}

#[test]
fn keyring_forgets_after_inactivity() {
    let mut ring = Keyring::new(60000);
    ring.remember("a.md", &pw("p"), 0);
    assert_eq!(ring.expires_at(), Some(60000));
    assert!(!ring.expire(59999));
    ring.touch(50000); // used again: the timeout starts anew
    assert_eq!(ring.expires_at(), Some(110_000));
    assert!(!ring.expire(100_000));
    assert_eq!(ring.candidates("a.md", 100_000, 2).len(), 1);
    // Past the timeout nothing is handed out even before expire().
    assert!(ring.candidates("a.md", 110_000, 2).is_empty());
    assert!(ring.password_for("a.md", 110_000).is_none());
    ring.touch(110_000); // too late: no revival
    assert!(ring.expire(110_001));
    assert!(ring.is_empty());
    // A timeout of 0 remembers nothing; lowering it to 0 forgets at once.
    let mut none = Keyring::new(0);
    none.remember("a.md", &pw("p"), 0);
    assert!(none.is_empty());
    ring.remember("a.md", &pw("p"), 200_000);
    ring.set_timeout(0);
    assert!(ring.is_empty());
    // Remembering after expiry starts a fresh ring (the old passwords are not revived).
    let mut later = Keyring::new(1000);
    later.remember("a.md", &pw("stare"), 0);
    later.remember("b.md", &pw("nowe"), 5000);
    assert_eq!(later.len(), 1);
    assert_eq!(s(&later.candidates("a.md", 5000, 2)[0]), "nowe");
}

#[test]
fn keyring_follows_renames() {
    let mut ring = Keyring::new(60000);
    ring.remember("Sekrety/a.mdenc", &pw("p"), 0);
    ring.remember("Sekrety/b/c.md", &pw("q"), 0);
    ring.remember("Inne.md", &pw("r"), 0);
    ring.renamed("Sekrety", "Tajne");
    assert!(ring.password_for("Tajne/a.mdenc", 1).is_some());
    assert!(ring.password_for("Tajne/b/c.md", 1).is_some());
    assert!(ring.password_for("Sekrety/a.mdenc", 1).is_none());
    ring.renamed("Inne.md", "Nowe.md");
    assert_eq!(s(&ring.password_for("Nowe.md", 1).unwrap()), "r");
    // A folder prefix that is no folder ("Tajn" vs "Tajne/…") moves nothing.
    ring.renamed("Tajn", "X");
    assert!(ring.password_for("Tajne/a.mdenc", 1).is_some());
}
