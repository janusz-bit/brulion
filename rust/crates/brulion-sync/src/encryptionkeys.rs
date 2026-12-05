//! The key file of an end-to-end encrypted sync (`encryptionkeys.h`; docs/SYNC-ENCRYPTION.md
//! "Keys", "Recovery"): `.brulion/encryption.json` in the notebook's server folder, plain JSON
//! holding the notebook key sealed twice with AES-256-GCM — once under a key from the password
//! (PBKDF2-HMAC-SHA-512), once under a key from the recovery key (HKDF-SHA-256). Either opens it;
//! the password changes without anything else being encrypted again. Pure functions; the JSON is
//! written as the C++ writes it (`QJsonDocument::Indented`), byte for byte with the same random
//! bytes (R8).

use brulion_crypto::random::{RandomSource, random_bytes};
use brulion_crypto::{
    Base64Mode, Hash, SecureBytes, aesgcm, decode_base32, decode_base64, encode_base32,
    encode_base64, hkdf, pbkdf2, to_hex,
};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_util::unicode::to_lower_char;

/// The key file's path in the server folder.
pub const KEY_FILE_PATH: &str = ".brulion/encryption.json";
/// PBKDF2's rounds for a new key file.
pub const DEFAULT_ITERATIONS: u32 = 600_000;
/// The most rounds a key file may ask for.
pub const MAX_ITERATIONS: u32 = 20_000_000;
/// The shortest password a key file is made with (UTF-16 units, spaces around not counted).
pub const MIN_PASSWORD_LENGTH: usize = 12;

const FORMAT: &str = "brulion-sync-encryption";
const VERSION: i32 = 1;
const KEY_SIZE: usize = 32;
const SALT_SIZE: usize = 16;
const IV_SIZE: usize = 12;
const PASSWORD_AAD: &[u8] = b"brulion-sync-encryption v1 password";
const RECOVERY_AAD: &[u8] = b"brulion-sync-encryption v1 recovery";

/// A new notebook key and its key file.
#[derive(Debug)]
pub struct NewNotebook {
    /// The JSON for the server.
    pub key_file: Vec<u8>,
    /// 32 random bytes ([`crate::encryption::Keys::from_notebook_key`]).
    pub notebook_key: SecureBytes,
    /// To be shown once: 52 base32 characters in groups of four.
    pub recovery_key: String,
}

/// Why a key file did not open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UnlockError {
    #[default]
    None,
    /// Not a key file, or one with values no Brulion writes.
    Malformed,
    /// A key file of a later format.
    UnknownVersion,
    /// The password or recovery key does not open it (or it was changed).
    WrongSecret,
}

/// What unlocking gave.
#[derive(Debug, Default)]
pub struct Unlocked {
    /// Empty unless `error` is None.
    pub notebook_key: SecureBytes,
    pub error: UnlockError,
}

fn failed(error: UnlockError) -> Unlocked {
    Unlocked {
        notebook_key: SecureBytes::default(),
        error,
    }
}

/// `n` bytes of the given source (the system's without one).
fn draw(n: usize, random: &mut Option<RandomSource<'_>>) -> Vec<u8> {
    match random {
        Some(source) => {
            let mut bytes = vec![0u8; n];
            source(&mut bytes);
            bytes
        }
        None => random_bytes(n, None),
    }
}

fn text(s: &str) -> Value {
    Value::String(s.into())
}

/// A base64 field of `section` of exactly `size` bytes (0: any but none).
fn bytes_of(section: &Object, key: &str, size: usize) -> Option<Vec<u8>> {
    let bytes = decode_base64(&section.value(key).to_qstring(), Base64Mode::Strict)?;
    (!bytes.is_empty() && (size == 0 || bytes.len() == size)).then_some(bytes)
}

fn password_key(password: &str, salt: &[u8], iterations: u32) -> SecureBytes {
    let utf8 = SecureBytes::from_utf8(password);
    pbkdf2(Hash::Sha512, utf8.as_slice(), salt, iterations, KEY_SIZE)
}

fn recovery_wrap_key(recovery: &SecureBytes) -> SecureBytes {
    hkdf(
        Hash::Sha256,
        recovery.as_slice(),
        &[],
        b"brulion-sync recovery v1",
        KEY_SIZE,
    )
}

/// The notebook key sealed under `key`: {iv, sealed}.
fn seal_key(
    key: &SecureBytes,
    notebook_key: &SecureBytes,
    aad: &[u8],
    random: &mut Option<RandomSource<'_>>,
) -> Object {
    let iv = draw(IV_SIZE, random);
    let mut section = Object::new();
    section.insert("iv", text(&encode_base64(&iv)));
    section.insert(
        "sealed",
        text(&encode_base64(&aesgcm::seal(
            key.as_slice(),
            &iv,
            aad,
            notebook_key.as_slice(),
        ))),
    );
    section
}

fn open_key(key: &SecureBytes, section: &Object, aad: &[u8]) -> Unlocked {
    let iv = bytes_of(section, "iv", IV_SIZE);
    let sealed = bytes_of(section, "sealed", KEY_SIZE + aesgcm::TAG_SIZE);
    let (Some(iv), Some(sealed)) = (iv, sealed) else {
        return failed(UnlockError::Malformed);
    };
    match aesgcm::open(key.as_slice(), &iv, aad, &sealed) {
        Some(notebook_key) => Unlocked {
            notebook_key,
            error: UnlockError::None,
        },
        None => failed(UnlockError::WrongSecret),
    }
}

/// The key file's object, or the error that it is not one.
fn parse_key_file(key_file: &[u8]) -> Result<Object, UnlockError> {
    let Ok(Value::Object(o)) = parse(key_file) else {
        return Err(UnlockError::Malformed);
    };
    if o.value("format").to_qstring() != FORMAT {
        return Err(UnlockError::Malformed);
    }
    let version = o.value("version").to_int();
    if version != VERSION {
        return Err(if version > VERSION {
            UnlockError::UnknownVersion
        } else {
            UnlockError::Malformed
        });
    }
    Ok(o)
}

/// The recovery key as it is shown: base32 in groups of four letters ("abcd-efgh-…").
fn recovery_text(recovery: &SecureBytes) -> String {
    let letters = encode_base32(recovery.as_slice());
    letters
        .as_bytes()
        .chunks(4)
        .map(|g| String::from_utf8_lossy(g).into_owned())
        .collect::<Vec<_>>()
        .join("-")
}

fn password_section(
    password: &str,
    notebook_key: &SecureBytes,
    random: &mut Option<RandomSource<'_>>,
    iterations: u32,
) -> Object {
    let salt = draw(SALT_SIZE, random);
    let mut section = seal_key(
        &password_key(password, &salt, iterations),
        notebook_key,
        PASSWORD_AAD,
        random,
    );
    section.insert("kdf", text("pbkdf2-sha512"));
    section.insert("iterations", Value::Integer(i64::from(iterations)));
    section.insert("salt", text(&encode_base64(&salt)));
    section
}

fn indented(o: Object) -> Vec<u8> {
    to_json(&Value::Object(o), JsonFormat::Indented).into_bytes()
}

/// PBKDF2's rounds a key file may have: 1 to [`MAX_ITERATIONS`].
pub fn is_iteration_count_acceptable(iterations: i64) -> bool {
    (1..=i64::from(MAX_ITERATIONS)).contains(&iterations)
}

/// The password is long enough for a key file ([`MIN_PASSWORD_LENGTH`] UTF-16 units, trimmed).
pub fn is_password_acceptable(password: &str) -> bool {
    password.trim().encode_utf16().count() >= MIN_PASSWORD_LENGTH
}

/// A new notebook key and its key file; `None` for a password that is not acceptable. The
/// random bytes are taken in the C++'s order: the notebook key, the recovery key, the recovery
/// section's IV, the salt, the password section's IV.
pub fn create_key_file(
    password: &str,
    mut random: Option<RandomSource<'_>>,
    iterations: u32,
) -> Option<NewNotebook> {
    if !is_password_acceptable(password) || !is_iteration_count_acceptable(iterations.into()) {
        return None;
    }
    let notebook_key = SecureBytes::from_vec(draw(KEY_SIZE, &mut random));
    let recovery = SecureBytes::from_vec(draw(KEY_SIZE, &mut random));
    let mut recovery_section = seal_key(
        &recovery_wrap_key(&recovery),
        &notebook_key,
        RECOVERY_AAD,
        &mut random,
    );
    recovery_section.insert("kdf", text("hkdf-sha256"));
    let mut o = Object::new();
    o.insert("format", text(FORMAT));
    o.insert("version", Value::Integer(VERSION.into()));
    o.insert("keyId", text(&key_id_for(&notebook_key)));
    o.insert(
        "password",
        Value::Object(password_section(
            password,
            &notebook_key,
            &mut random,
            iterations,
        )),
    );
    o.insert("recovery", Value::Object(recovery_section));
    Some(NewNotebook {
        key_file: indented(o),
        notebook_key,
        recovery_key: recovery_text(&recovery),
    })
}

fn section_of(o: &Object, key: &str) -> Object {
    o.value(key).as_object().cloned().unwrap_or_default()
}

pub fn unlock_with_password(key_file: &[u8], password: &str) -> Unlocked {
    let o = match parse_key_file(key_file) {
        Ok(o) => o,
        Err(e) => return failed(e),
    };
    let section = section_of(&o, "password");
    let iterations = section.value("iterations").to_integer();
    let salt = bytes_of(&section, "salt", 0);
    match salt {
        Some(salt)
            if section.value("kdf").to_qstring() == "pbkdf2-sha512"
                && is_iteration_count_acceptable(iterations) =>
        {
            open_key(
                &password_key(password, &salt, iterations as u32),
                &section,
                PASSWORD_AAD,
            )
        }
        _ => failed(UnlockError::Malformed),
    }
}

pub fn unlock_with_recovery_key(key_file: &[u8], recovery_key: &str) -> Unlocked {
    let o = match parse_key_file(key_file) {
        Ok(o) => o,
        Err(e) => return failed(e),
    };
    let section = section_of(&o, "recovery");
    if section.value("kdf").to_qstring() != "hkdf-sha256" {
        return failed(UnlockError::Malformed);
    }
    let Some(recovery) = parse_recovery_key(recovery_key) else {
        return failed(UnlockError::WrongSecret);
    };
    open_key(&recovery_wrap_key(&recovery), &section, RECOVERY_AAD)
}

/// The key file with the notebook key sealed under `new_password` (the recovery key and the key
/// id unchanged); `None` when `notebook_key` is not the file's or the password is not acceptable.
pub fn change_password(
    key_file: &[u8],
    notebook_key: &SecureBytes,
    new_password: &str,
    mut random: Option<RandomSource<'_>>,
    iterations: u32,
) -> Option<Vec<u8>> {
    let mut o = parse_key_file(key_file).ok()?;
    if !is_password_acceptable(new_password)
        || !is_iteration_count_acceptable(iterations.into())
        || o.value("keyId").to_qstring() != key_id_for(notebook_key)
    {
        return None;
    }
    o.insert(
        "password",
        Value::Object(password_section(
            new_password,
            notebook_key,
            &mut random,
            iterations,
        )),
    );
    Some(indented(o))
}

/// The 32 bytes of a recovery key as people type it: any case, spaces and dashes anywhere.
pub fn parse_recovery_key(typed: &str) -> Option<SecureBytes> {
    let mut letters = String::new();
    for c in typed.chars() {
        if !c.is_whitespace() && c != '-' {
            letters.push(to_lower_char(c));
        }
    }
    let bytes = decode_base32(&letters);
    let bytes = SecureBytes::from_vec(bytes?);
    (bytes.len() == KEY_SIZE).then_some(bytes)
}

/// A notebook key's id (16 hex digits, no secret: HKDF of the key).
pub fn key_id_for(notebook_key: &SecureBytes) -> String {
    to_hex(
        hkdf(
            Hash::Sha256,
            notebook_key.as_slice(),
            &[],
            b"brulion-sync key id v1",
            8,
        )
        .as_slice(),
    )
}

/// The id a key file names ("" for a malformed one).
pub fn key_id_of(key_file: &[u8]) -> String {
    parse_key_file(key_file)
        .map(|o| o.value("keyId").to_qstring())
        .unwrap_or_default()
}
