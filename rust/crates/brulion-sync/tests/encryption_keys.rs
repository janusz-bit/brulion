//! tst_sync_encryption_keys: the key file of an encrypted sync — a notebook key sealed with the
//! password and a recovery key, opened by either, the password changed, and key files that are
//! malformed, changed or ask too much refused.

use brulion_crypto::{SecureBytes, encode_base64};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_sync::encryption::NOTEBOOK_KEY_SIZE;
use brulion_sync::encryptionkeys::*;

const FAST: u32 = 1000;
const PASSWORD: &str = "Zażółć gęślą jaźń 2026";

fn object(json: &[u8]) -> Object {
    match parse(json) {
        Ok(Value::Object(o)) => o,
        _ => Object::new(),
    }
}

fn write(o: &Object) -> Vec<u8> {
    to_json(&Value::Object(o.clone()), JsonFormat::Compact).into_bytes()
}

fn made() -> NewNotebook {
    create_key_file(PASSWORD, None, FAST).expect("made")
}

fn section(o: &Object, key: &str) -> Object {
    o.value(key).as_object().cloned().unwrap_or_default()
}

#[test]
fn created_and_unlocked() {
    let made = made();
    assert_eq!(made.notebook_key.len(), NOTEBOOK_KEY_SIZE);
    let by_password = unlock_with_password(&made.key_file, PASSWORD);
    assert_eq!(by_password.error, UnlockError::None);
    assert_eq!(
        by_password.notebook_key.as_slice(),
        made.notebook_key.as_slice()
    );
    let by_recovery = unlock_with_recovery_key(&made.key_file, &made.recovery_key);
    assert_eq!(by_recovery.error, UnlockError::None);
    assert_eq!(
        by_recovery.notebook_key.as_slice(),
        made.notebook_key.as_slice()
    );
    assert_eq!(key_id_of(&made.key_file), key_id_for(&made.notebook_key));
    assert_eq!(key_id_of(&made.key_file).len(), 16);
}

#[test]
fn the_file_says_nothing_without_a_secret() {
    let made = made();
    let json = String::from_utf8(made.key_file.clone()).unwrap();
    assert!(!json.contains(&encode_base64(made.notebook_key.as_slice())));
    assert!(!json.contains(PASSWORD));
    let o = object(&made.key_file);
    assert_eq!(o.value("format").to_qstring(), "brulion-sync-encryption");
    assert_eq!(o.value("version").to_int(), 1);
    assert_eq!(
        section(&o, "password").value("kdf").to_qstring(),
        "pbkdf2-sha512"
    );
    assert_eq!(
        section(&o, "password").value("iterations").to_integer(),
        i64::from(FAST)
    );
}

#[test]
fn the_default_rounds() {
    let made = create_key_file(PASSWORD, None, DEFAULT_ITERATIONS).unwrap();
    assert_eq!(
        section(&object(&made.key_file), "password")
            .value("iterations")
            .to_integer(),
        i64::from(DEFAULT_ITERATIONS)
    );
    assert_eq!(DEFAULT_ITERATIONS, 600_000);
}

#[test]
fn wrong_secrets() {
    let made = made();
    assert_eq!(
        unlock_with_password(&made.key_file, "zażółć gęślą jaźń 2026").error,
        UnlockError::WrongSecret
    );
    assert_eq!(
        unlock_with_password(&made.key_file, "").error,
        UnlockError::WrongSecret
    );
    assert!(
        unlock_with_password(&made.key_file, "x")
            .notebook_key
            .is_empty()
    );
    let mut other = made.recovery_key.clone();
    let first = if other.starts_with('a') { "b" } else { "a" };
    other.replace_range(0..1, first);
    assert_eq!(
        unlock_with_recovery_key(&made.key_file, &other).error,
        UnlockError::WrongSecret
    );
    assert_eq!(
        unlock_with_recovery_key(&made.key_file, "to nie jest klucz").error,
        UnlockError::WrongSecret
    );
}

#[test]
fn recovery_keys_as_people_type_them() {
    let made = made();
    let key = &made.recovery_key;
    let groups: Vec<&str> = key.split('-').collect();
    assert_eq!(groups.len(), 13, "{key}");
    assert!(groups.iter().all(|g| {
        g.len() == 4
            && g.bytes()
                .all(|c| c.is_ascii_lowercase() || (b'2'..=b'7').contains(&c))
    }));
    let typed = format!("  {}\n", key.to_uppercase().replace('-', "  "));
    assert_eq!(
        unlock_with_recovery_key(&made.key_file, &typed).error,
        UnlockError::None
    );
    assert_eq!(parse_recovery_key(&typed).unwrap().len(), 32);
    assert!(parse_recovery_key(&key[..key.len() - 1]).is_none());
    assert!(parse_recovery_key(&format!("{key}a")).is_none());
    assert!(parse_recovery_key(&format!("1{}", &key[1..])).is_none());
    // (QChar::toLower: the Kelvin sign is a 'k'.)
    if let Some(at) = key.find('k') {
        let kelvin = format!("{}\u{212a}{}", &key[..at], &key[at + 1..]);
        assert_eq!(
            parse_recovery_key(&kelvin).unwrap().as_slice(),
            parse_recovery_key(key).unwrap().as_slice()
        );
    }
}

#[test]
fn two_notebooks_have_two_keys() {
    let (a, b) = (made(), made());
    assert_ne!(a.notebook_key.as_slice(), b.notebook_key.as_slice());
    assert_ne!(a.recovery_key, b.recovery_key);
    assert_ne!(key_id_of(&a.key_file), key_id_of(&b.key_file));
    assert_eq!(
        unlock_with_recovery_key(&a.key_file, &b.recovery_key).error,
        UnlockError::WrongSecret
    );
}

#[test]
fn password_changed() {
    let made = made();
    let changed = change_password(
        &made.key_file,
        &made.notebook_key,
        "nowe hasło łąka 42",
        None,
        FAST,
    )
    .unwrap();
    assert_eq!(
        unlock_with_password(&changed, PASSWORD).error,
        UnlockError::WrongSecret
    );
    assert_eq!(
        unlock_with_password(&changed, "nowe hasło łąka 42")
            .notebook_key
            .as_slice(),
        made.notebook_key.as_slice()
    );
    assert_eq!(
        unlock_with_recovery_key(&changed, &made.recovery_key).error,
        UnlockError::None
    );
    assert_eq!(key_id_of(&changed), key_id_of(&made.key_file));
    assert!(
        change_password(
            &made.key_file,
            &SecureBytes::from_slice(&[b'z'; 32]),
            "cokolwiek długiego",
            None,
            FAST
        )
        .is_none()
    );
}

#[test]
fn passwords_too_short() {
    assert!(!is_password_acceptable("krótkie"));
    assert!(!is_password_acceptable("           x"));
    assert!(is_password_acceptable("dwanaście zn"));
    assert_eq!(MIN_PASSWORD_LENGTH, 12);
    assert!(create_key_file("krótkie", None, FAST).is_none());
}

#[test]
fn malformed_files() {
    let made = made();
    let good = object(&made.key_file);
    let changed = |sec: &str, key: &str, value: Value| {
        let mut o = good.clone();
        if sec.is_empty() {
            o.insert(key, value);
        } else {
            let mut inner = section(&o, sec);
            inner.insert(key, value);
            o.insert(sec, Value::Object(inner));
        }
        write(&o)
    };
    let s = |t: &str| Value::String(t.into());
    use UnlockError::*;
    let rows: Vec<(Vec<u8>, UnlockError)> = vec![
        (b"{".to_vec(), Malformed),
        (b"[]".to_vec(), Malformed),
        (Vec::new(), Malformed),
        (changed("", "format", s("joplin")), Malformed),
        (changed("", "version", Value::Integer(2)), UnknownVersion),
        (changed("password", "kdf", s("md5")), Malformed),
        (
            changed("password", "iterations", Value::Integer(0)),
            Malformed,
        ),
        (
            changed("password", "iterations", Value::Integer(2_000_001)),
            Malformed,
        ),
        (
            changed("password", "iterations", Value::Integer(20_000_001)),
            Malformed,
        ),
        (changed("password", "salt", s("***")), Malformed),
        (changed("password", "sealed", s("")), Malformed),
        (changed("password", "iv", s("AAAA")), Malformed),
        (
            changed("password", "sealed", s(&encode_base64(&[b'q'; 48]))),
            WrongSecret,
        ),
        (
            changed(
                "password",
                "iterations",
                Value::Integer(i64::from(FAST) - 1),
            ),
            WrongSecret,
        ),
    ];
    for (json, error) in rows {
        assert_eq!(
            unlock_with_password(&json, PASSWORD).error,
            error,
            "{}",
            String::from_utf8_lossy(&json)
        );
    }
}

#[test]
fn rounds_a_key_file_may_have() {
    assert_eq!(MAX_ITERATIONS, 2_000_000);
    assert!(!is_iteration_count_acceptable(0));
    assert!(is_iteration_count_acceptable(1));
    assert!(is_iteration_count_acceptable(MAX_ITERATIONS.into()));
    assert!(!is_iteration_count_acceptable(
        i64::from(MAX_ITERATIONS) + 1
    ));
    assert!(!is_iteration_count_acceptable(2_000_001));
    assert!(create_key_file(PASSWORD, None, MAX_ITERATIONS + 1).is_none());
    assert!(create_key_file(PASSWORD, None, 0).is_none());
}

#[test]
fn recovery_of_malformed_files() {
    let made = made();
    assert_eq!(
        unlock_with_recovery_key(b"{", &made.recovery_key).error,
        UnlockError::Malformed
    );
    let mut o = object(&made.key_file);
    let mut recovery = section(&o, "recovery");
    recovery.insert("kdf", Value::String("md5".into()));
    o.insert("recovery", Value::Object(recovery));
    assert_eq!(
        unlock_with_recovery_key(&write(&o), &made.recovery_key).error,
        UnlockError::Malformed
    );
}

#[test]
fn a_key_file_written_with_fixed_random_bytes_is_stable() {
    // The C++ draws the notebook key, the recovery key, the recovery IV, the salt and the
    // password IV in this order; the same bytes give the same file (the oracle compares it).
    let mut n: u8 = 0;
    let mut source = |out: &mut [u8]| {
        for b in out {
            *b = n;
            n = n.wrapping_add(1);
        }
    };
    let made = create_key_file(PASSWORD, Some(&mut source), 7).unwrap();
    assert_eq!(made.notebook_key.as_slice(), (0..32u8).collect::<Vec<_>>());
    let o = object(&made.key_file);
    assert_eq!(
        section(&o, "password").value("salt").to_qstring(),
        encode_base64(&(76..92u8).collect::<Vec<_>>())
    );
    assert!(
        String::from_utf8(made.key_file)
            .unwrap()
            .starts_with("{\n    \"format\"")
    );
}
