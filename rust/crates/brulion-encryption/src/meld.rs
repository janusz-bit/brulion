//! Meld Encrypt's formats (C++ `encryption/meld.h`).
//!
//! Inline fragments (`brulion_markdown::encrypted` finds them) carry a Base64 payload:
//!
//! | Version | Marker | Format |
//! |---|---|---|
//! | v0 | obsolete | AES-256-GCM, key SHA-256(password), the plugin's fixed 12-byte IV; the ciphertext |
//! | v1 | α | AES-256-GCM, key PBKDF2-SHA256(password, fixed salt "XHWnDAT6ehMVY2zD", 1000); 16-byte IV ‖ ciphertext |
//! | v2 | β | AES-256-GCM, key PBKDF2-SHA512(password, salt, 210 000); 16-byte IV ‖ 16-byte salt ‖ ciphertext |
//! | v3 | γ | suite 1 (PBKDF2-SHA512 / AES-256-GCM) ‖ rounds (3 bytes, big-endian, 220 000 … 2 000 000) ‖ 16-byte salt ‖ 12-byte IV ‖ ciphertext; the AAD is the compact JSON header `{"version":"3.0","kdf":{…},"cipher":{…}}`; strict, canonical Base64 |
//!
//! (The ciphertext always ends with the 16-byte GCM tag.) v0, v1 and v2 are read only; every
//! write is v3, as the plugin's own.
//!
//! A whole note (`.mdenc`) is JSON: `{"version":"1.0"|"2.0", "hint", "encodedData": v1 | v2
//! payload}` or `{"version":"3.0", "hint", "encodedData": ciphertext, "kdf": {name, hash,
//! iterations, salt}, "cipher": {name, keyLength, iv, tagLength}}` (unknown keys refused, the AAD
//! rebuilt from the values); an empty file is a blank note (its password not chosen yet).

use brulion_crypto::{
    Base64Mode, Hash, RandomSource, SecureBytes, aesgcm, decode_base64, digest, encode_base64,
    pbkdf2, random_bytes,
};
use brulion_markdown::EncryptedVersion;
use brulion_qtjson::{Object, Value};
use zeroize::Zeroizing;

/// Rounds of PBKDF2-SHA512 Brulion writes (v3: Meld Encrypt's default, OWASP's figure).
pub const DEFAULT_ITERATIONS: u32 = 220_000;
/// The fewest rounds a v3 payload may name (Meld Encrypt's reader bounds).
pub const MIN_ITERATIONS: u32 = 220_000;
/// The most rounds a v3 payload may name.
pub const MAX_ITERATIONS: u32 = 2_000_000;
/// The largest ciphertext read, in UTF-16 code units of a payload or a note (as the C++ counts a
/// `QString`): bigger is refused before anything is decoded.
pub const MAX_ENCODED_SIZE: usize = 96 * 1024 * 1024;

/// Why something could not be decrypted or read (the C++'s `Failure` but `None`, which is `Ok`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Failure {
    /// The tag did not match: another password — or a changed payload.
    WrongPassword,
    /// Not the format: bad Base64, wrong lengths, broken JSON, missing fields.
    Malformed,
    /// A format this version does not know: another suite or version, rounds out of bounds.
    Unsupported,
    /// More than [`MAX_ENCODED_SIZE`].
    TooLarge,
}

/// Decrypted text: wiped when it is dropped.
pub type Plaintext = Zeroizing<String>;

/// A decryption's result (the C++'s `Decrypted`): the text, or why there is none.
pub type Decrypted = Result<Plaintext, Failure>;

const KEY_SIZE: usize = 32;
const TAG_SIZE: usize = aesgcm::TAG_SIZE;

// v0: the plugin's fixed IV (CryptoHelperObsolete.algorithmObsolete).
const OBSOLETE_IV: [u8; 12] = [196, 190, 240, 190, 188, 78, 41, 132, 15, 220, 84, 211];
// v1: the plugin's fixed salt (CryptoHelper).
const ALPHA_SALT: &[u8] = b"XHWnDAT6ehMVY2zD";
const ALPHA_ITERATIONS: u32 = 1000;
// v2: CryptoHelper2304(16, 16, 210000).
const BETA_IV_SIZE: usize = 16;
const BETA_SALT_SIZE: usize = 16;
const BETA_ITERATIONS: u32 = 210_000;
// v3: suite 1.
const V3_SUITE: u8 = 1;
const V3_SALT_SIZE: usize = 16;
const V3_IV_SIZE: usize = 12;
const V3_HEADER_SIZE: usize = 4 + V3_SALT_SIZE + V3_IV_SIZE; // suite, rounds, salt, IV

/// More than `max` UTF-16 code units (the C++'s `QString::size() > max`), counted only when the
/// UTF-8 is longer (UTF-16 never has more units than UTF-8 has bytes).
pub(crate) fn utf16_longer_than(text: &str, max: usize) -> bool {
    text.len() > max && brulion_util::strings::utf16_len(text) > max
}

/// The text a decryption gives (the bytes as the browser's `TextDecoder` reads them: UTF-8, U+FFFD
/// for invalid sequences, a leading BOM dropped), or `WrongPassword`.
fn opened(plain: Option<SecureBytes>) -> Decrypted {
    match plain {
        Some(bytes) => Ok(Zeroizing::new(bytes.to_utf8_string())),
        None => Err(Failure::WrongPassword),
    }
}

/// The v3 `kdf` member as `JSON.stringify` writes it compact.
fn v3_kdf(iterations: u32, salt: &str) -> String {
    format!(r#"{{"name":"PBKDF2","hash":"SHA-512","iterations":{iterations},"salt":"{salt}"}}"#)
}

/// The v3 `cipher` member as `JSON.stringify` writes it compact.
fn v3_cipher(iv: &str) -> String {
    format!(r#"{{"name":"AES-GCM","keyLength":256,"iv":"{iv}","tagLength":128}}"#)
}

/// The v3 header as `JSON.stringify` writes `{version, kdf, cipher}` compact: the AAD.
fn v3_aad(iterations: u32, salt: &[u8], iv: &[u8]) -> Vec<u8> {
    format!(
        r#"{{"version":"3.0","kdf":{},"cipher":{}}}"#,
        v3_kdf(iterations, &encode_base64(salt)),
        v3_cipher(&encode_base64(iv))
    )
    .into_bytes()
}

fn derive_key(hash: Hash, password: &SecureBytes, salt: &[u8], iterations: u32) -> SecureBytes {
    pbkdf2(hash, password.as_slice(), salt, iterations, KEY_SIZE)
}

/// v3: open the ciphertext with the header's parameters.
fn open_v3(
    iterations: u32,
    salt: &[u8],
    iv: &[u8],
    sealed: &[u8],
    password: &SecureBytes,
) -> Decrypted {
    let key = derive_key(Hash::Sha512, password, salt, iterations);
    opened(aesgcm::open(
        key.as_slice(),
        iv,
        &v3_aad(iterations, salt, iv),
        sealed,
    ))
}

/// The rounds of a v3 header's bytes 1–3.
fn v3_rounds(bytes: &[u8]) -> u32 {
    u32::from(bytes[1]) << 16 | u32::from(bytes[2]) << 8 | u32::from(bytes[3])
}

/// A v3 payload taken apart: its rounds and its bytes.
fn v3_payload(payload: &str) -> Result<(u32, Vec<u8>), Failure> {
    let bytes = match decode_base64(payload, Base64Mode::Strict) {
        Some(b) if b.len() >= V3_HEADER_SIZE + TAG_SIZE => b,
        _ => return Err(Failure::Malformed),
    };
    if bytes[0] != V3_SUITE {
        return Err(Failure::Unsupported);
    }
    let iterations = v3_rounds(&bytes);
    if !(MIN_ITERATIONS..=MAX_ITERATIONS).contains(&iterations) {
        return Err(Failure::Unsupported);
    }
    Ok((iterations, bytes))
}

/// A JSON string as `JSON.stringify` writes it: `"`, `\` and the control characters escaped (`\b`
/// `\f` `\n` `\r` `\t`, else `\u00XX`), everything else as is. (A lone surrogate, which the C++
/// writes as `\uXXXX`, cannot reach a `&str`.)
fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The members of `object` are all in `allowed`.
fn only_keys(object: &Object, allowed: &[&str]) -> bool {
    object.keys().all(|key| allowed.contains(&key))
}

/// A whole number of JSON (a double) in `[min, max]`.
fn integer_in(value: &Value, min: u32, max: u32) -> Option<u32> {
    if !value.is_double() {
        return None;
    }
    let d = value.to_double();
    if !d.is_finite() || d.floor() != d || d < f64::from(min) || d > f64::from(max) {
        return None;
    }
    Some(d as u32)
}

/// `QJsonValue == QString`: a string with that text (one with a lone surrogate holds U+FFFD
/// there, so it equals no ASCII name either).
fn is_text(value: &Value, text: &str) -> bool {
    value.as_str() == Some(text)
}

/// A v3 file's parameters, checked as `validateEnvelopeV3()` checks them.
struct V3File {
    iterations: u32,
    salt: Vec<u8>,
    iv: Vec<u8>,
    sealed: Vec<u8>,
}

fn v3_file(root: &Object) -> Result<V3File, Failure> {
    let unsupported = Err(Failure::Unsupported);
    if !only_keys(root, &["version", "hint", "kdf", "cipher", "encodedData"]) {
        return unsupported;
    }
    let (Some(kdf), Some(cipher)) = (
        root.value("kdf").as_object(),
        root.value("cipher").as_object(),
    ) else {
        return Err(Failure::Malformed);
    };
    if !only_keys(kdf, &["name", "hash", "iterations", "salt"])
        || !only_keys(cipher, &["name", "keyLength", "iv", "tagLength"])
    {
        return unsupported;
    }
    if !is_text(kdf.value("name"), "PBKDF2")
        || !is_text(kdf.value("hash"), "SHA-512")
        || !is_text(cipher.value("name"), "AES-GCM")
        || integer_in(cipher.value("keyLength"), 256, 256) != Some(256)
        || integer_in(cipher.value("tagLength"), 128, 128) != Some(128)
    {
        return unsupported;
    }
    let Some(iterations) = integer_in(kdf.value("iterations"), MIN_ITERATIONS, MAX_ITERATIONS)
    else {
        return unsupported;
    };
    let (Some(salt), Some(iv), Some(data)) = (
        kdf.value("salt").as_str(),
        cipher.value("iv").as_str(),
        root.value("encodedData").as_str(),
    ) else {
        return Err(Failure::Malformed);
    };
    if utf16_longer_than(data, MAX_ENCODED_SIZE) {
        return Err(Failure::TooLarge);
    }
    // (A lone surrogate is U+FFFD here: no Base64 character, as in the C++.)
    let decoded = |text: &str| decode_base64(text, Base64Mode::Strict);
    match (decoded(salt), decoded(iv), decoded(data)) {
        (Some(salt), Some(iv), Some(sealed))
            if salt.len() == V3_SALT_SIZE && iv.len() == V3_IV_SIZE && sealed.len() >= TAG_SIZE =>
        {
            Ok(V3File {
                iterations,
                salt,
                iv,
                sealed,
            })
        }
        _ => Err(Failure::Malformed),
    }
}

/// The file's JSON object, checked as `JsonFileEncoding.decode()` checks it.
fn file_object(file_text: &str) -> Result<Object, Failure> {
    if utf16_longer_than(file_text, MAX_ENCODED_SIZE) {
        return Err(Failure::TooLarge);
    }
    let Ok(Value::Object(root)) = brulion_qtjson::parse(file_text.as_bytes()) else {
        return Err(Failure::Malformed);
    };
    if !root.value("version").is_string()
        || !root.value("hint").is_string()
        || !root.value("encodedData").is_string()
    {
        return Err(Failure::Malformed);
    }
    Ok(root)
}

fn text_of(object: &Object, key: &str) -> String {
    object.value(key).to_qstring()
}

/// The plaintext of an inline payload (`EncryptedSpan`'s Base64) of `version` under `password`
/// (its UTF-8). Invalid UTF-8 in the plaintext becomes U+FFFD and a leading BOM is dropped, as
/// the browser's `TextDecoder` reads it.
pub fn decrypt_payload(
    version: EncryptedVersion,
    payload: &str,
    password: &SecureBytes,
) -> Decrypted {
    if utf16_longer_than(payload, MAX_ENCODED_SIZE) {
        return Err(Failure::TooLarge);
    }
    if version == EncryptedVersion::Gamma {
        let (iterations, bytes) = v3_payload(payload)?;
        return open_v3(
            iterations,
            &bytes[4..4 + V3_SALT_SIZE],
            &bytes[4 + V3_SALT_SIZE..V3_HEADER_SIZE],
            &bytes[V3_HEADER_SIZE..],
            password,
        );
    }
    // The older readers decode as atob() does.
    let bytes = decode_base64(payload, Base64Mode::Forgiving).ok_or(Failure::Malformed)?;
    match version {
        EncryptedVersion::Obsolete => {
            if bytes.len() < TAG_SIZE {
                return Err(Failure::Malformed);
            }
            let key = SecureBytes::from_vec(digest(Hash::Sha256, password.as_slice()));
            opened(aesgcm::open(key.as_slice(), &OBSOLETE_IV, &[], &bytes))
        }
        EncryptedVersion::Alpha => {
            if bytes.len() < BETA_IV_SIZE + TAG_SIZE {
                return Err(Failure::Malformed);
            }
            let key = derive_key(Hash::Sha256, password, ALPHA_SALT, ALPHA_ITERATIONS);
            opened(aesgcm::open(
                key.as_slice(),
                &bytes[..BETA_IV_SIZE],
                &[],
                &bytes[BETA_IV_SIZE..],
            ))
        }
        EncryptedVersion::Beta => {
            if bytes.len() < BETA_IV_SIZE + BETA_SALT_SIZE + TAG_SIZE {
                return Err(Failure::Malformed);
            }
            let salt = &bytes[BETA_IV_SIZE..BETA_IV_SIZE + BETA_SALT_SIZE];
            let key = derive_key(Hash::Sha512, password, salt, BETA_ITERATIONS);
            opened(aesgcm::open(
                key.as_slice(),
                &bytes[..BETA_IV_SIZE],
                &[],
                &bytes[BETA_IV_SIZE + BETA_SALT_SIZE..],
            ))
        }
        EncryptedVersion::Gamma => unreachable!("handled above"),
    }
}

/// A random source lent again for one call (`None` stays the system's).
pub(crate) fn reborrow<'s>(random: &'s mut Option<RandomSource<'_>>) -> Option<RandomSource<'s>> {
    match random {
        Some(fill) => Some(&mut **fill),
        None => None,
    }
}

/// Rounds outside the bounds mean the default (the C++'s rule for every writer).
fn bounded(iterations: u32) -> u32 {
    if (MIN_ITERATIONS..=MAX_ITERATIONS).contains(&iterations) {
        iterations
    } else {
        DEFAULT_ITERATIONS
    }
}

/// A v3 (γ) payload of `plaintext` (its UTF-8) under `password`: fresh salt and IV from `random`
/// (`None`: the system's), `iterations` rounds ([`MIN_ITERATIONS`] … [`MAX_ITERATIONS`];
/// [`DEFAULT_ITERATIONS`] otherwise). Always succeeds.
pub fn encrypt_payload(
    plaintext: &str,
    password: &SecureBytes,
    mut random: Option<RandomSource<'_>>,
    iterations: u32,
) -> String {
    let iterations = bounded(iterations);
    let salt = random_bytes(V3_SALT_SIZE, reborrow(&mut random));
    let iv = random_bytes(V3_IV_SIZE, reborrow(&mut random));
    let key = derive_key(Hash::Sha512, password, &salt, iterations);
    let plain = SecureBytes::from_utf8(plaintext);
    let aad = v3_aad(iterations, &salt, &iv);
    let mut bytes = Vec::with_capacity(V3_HEADER_SIZE + plain.len() + TAG_SIZE);
    bytes.push(V3_SUITE);
    bytes.extend_from_slice(&iterations.to_be_bytes()[1..]);
    bytes.extend_from_slice(&salt);
    bytes.extend_from_slice(&iv);
    bytes.extend_from_slice(&aesgcm::seal(key.as_slice(), &iv, &aad, plain.as_slice()));
    encode_base64(&bytes)
}

/// The rounds a payload costs to try (0 when it is not even well-formed): v3's from its header,
/// 210 000 for v2, 1000 for v1, 1 for v0. What a caller weighs before trying passwords.
pub fn payload_iterations(version: EncryptedVersion, payload: &str) -> u32 {
    match version {
        EncryptedVersion::Obsolete => 1,
        EncryptedVersion::Alpha => ALPHA_ITERATIONS,
        EncryptedVersion::Beta => BETA_ITERATIONS,
        EncryptedVersion::Gamma => {
            // The header is in the first 8 Base64 characters (6 bytes). (The C++ takes 8 UTF-16
            // units; any non-ASCII character among them fails the decoding either way.)
            let end = payload
                .char_indices()
                .nth(8)
                .map_or(payload.len(), |(i, _)| i);
            match decode_base64(&payload[..end], Base64Mode::Forgiving) {
                Some(head) if head.len() >= 4 && head[0] == V3_SUITE => {
                    let iterations = v3_rounds(&head);
                    if (MIN_ITERATIONS..=MAX_ITERATIONS).contains(&iterations) {
                        iterations
                    } else {
                        0
                    }
                }
                _ => 0,
            }
        }
    }
}

/// A whole encrypted note's file, read ([`read_note_file`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NoteFile {
    /// "1.0", "2.0", "3.0"; "" for a blank file.
    pub version: String,
    /// Public ("" none).
    pub hint: String,
    /// An empty file: no password chosen yet, its text is "".
    pub blank: bool,
    /// The rounds a try costs.
    pub iterations: u32,
}

/// The file text of a `.mdenc` note read (not decrypted), or why it is no such note
/// (`Malformed`, `Unsupported`, `TooLarge`).
pub fn read_note_file(file_text: &str) -> Result<NoteFile, Failure> {
    if file_text.is_empty() {
        return Ok(NoteFile {
            blank: true,
            ..NoteFile::default()
        });
    }
    let root = file_object(file_text)?;
    let version = text_of(&root, "version");
    let iterations = match version.as_str() {
        "1.0" => ALPHA_ITERATIONS,
        "2.0" => BETA_ITERATIONS,
        "3.0" => v3_file(&root)?.iterations,
        _ => return Err(Failure::Unsupported),
    };
    Ok(NoteFile {
        hint: text_of(&root, "hint"),
        version,
        blank: false,
        iterations,
    })
}

/// The note's Markdown, decrypted. A blank file gives "" with any password.
pub fn decrypt_note(file_text: &str, password: &SecureBytes) -> Decrypted {
    if file_text.is_empty() {
        return Ok(Plaintext::default());
    }
    let root = file_object(file_text)?;
    let version = text_of(&root, "version");
    match version.as_str() {
        "3.0" => {
            let v3 = v3_file(&root)?;
            open_v3(v3.iterations, &v3.salt, &v3.iv, &v3.sealed, password)
        }
        "1.0" | "2.0" => {
            let encoded = text_of(&root, "encodedData");
            if encoded.is_empty() {
                return Ok(Plaintext::default()); // (the plugin's FileDataHelper.decrypt)
            }
            let version = if version == "1.0" {
                EncryptedVersion::Alpha
            } else {
                EncryptedVersion::Beta
            };
            decrypt_payload(version, &encoded, password)
        }
        _ => Err(Failure::Unsupported),
    }
}

/// The key of an open note: derived once when it is unlocked (PBKDF2, the slow part), then used
/// for every save while it is open — a save costs AES-GCM only, with a fresh IV each time (the
/// salt and rounds stay those of the key).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NoteKey {
    /// 32 bytes.
    pub key: SecureBytes,
    /// 16 bytes.
    pub salt: Vec<u8>,
    pub iterations: u32,
}

impl NoteKey {
    pub fn is_null(&self) -> bool {
        self.key.is_empty()
    }
}

/// A key with a fresh salt from `random` (a new note, a new password, an older note's first v3
/// save).
pub fn derive_note_key(
    password: &SecureBytes,
    random: Option<RandomSource<'_>>,
    iterations: u32,
) -> NoteKey {
    let iterations = bounded(iterations);
    let salt = random_bytes(V3_SALT_SIZE, random);
    NoteKey {
        key: derive_key(Hash::Sha512, password, &salt, iterations),
        salt,
        iterations,
    }
}

/// The file text of a `.mdenc` note holding `markdown` under `password`, v3, with the public
/// `hint` — exactly what Meld Encrypt writes (`JSON.stringify` of {version, hint, encodedData,
/// kdf, cipher} indented by two spaces, no final line break).
pub fn write_note_file(
    markdown: &str,
    password: &SecureBytes,
    hint: &str,
    mut random: Option<RandomSource<'_>>,
    iterations: u32,
) -> String {
    // (The salt is drawn before the IV, as the plugin draws them.)
    let key = derive_note_key(password, reborrow(&mut random), iterations);
    write_note_file_with_key(markdown, &key, hint, random).unwrap_or_default()
}

/// [`write_note_file`] with a key held already (the note's own: no derivation); `None` for a null
/// key or one whose salt is not 16 bytes (the C++ gives "").
pub fn write_note_file_with_key(
    markdown: &str,
    key: &NoteKey,
    hint: &str,
    random: Option<RandomSource<'_>>,
) -> Option<String> {
    if key.is_null() || key.salt.len() != V3_SALT_SIZE {
        return None;
    }
    let iv = random_bytes(V3_IV_SIZE, random);
    let plain = SecureBytes::from_utf8(markdown);
    let sealed = aesgcm::seal(
        key.key.as_slice(),
        &iv,
        &v3_aad(key.iterations, &key.salt, &iv),
        plain.as_slice(),
    );
    // JSON.stringify(fileData, null, 2): FileData's own fields first (version, hint,
    // encodedData), then kdf and cipher as Object.assign added them.
    Some(format!(
        "{{\n  \"version\": \"3.0\",\n  \"hint\": {},\n  \"encodedData\": \"{}\",\n  \"kdf\": {{\n    \
         \"name\": \"PBKDF2\",\n    \"hash\": \"SHA-512\",\n    \"iterations\": {},\n    \"salt\": \
         \"{}\"\n  }},\n  \"cipher\": {{\n    \"name\": \"AES-GCM\",\n    \"keyLength\": 256,\n    \
         \"iv\": \"{}\",\n    \"tagLength\": 128\n  }}\n}}",
        json_string(hint),
        encode_base64(&sealed),
        key.iterations,
        encode_base64(&key.salt),
        encode_base64(&iv)
    ))
}

/// An encrypted note opened: its Markdown and the key to save it again with.
#[derive(Debug, Clone, Default)]
pub struct OpenedNote {
    /// Why it did not open (`None`: it did).
    pub failure: Option<Failure>,
    /// The Markdown ("" on a failure).
    pub text: Plaintext,
    /// The public hint (read even when the password was wrong).
    pub hint: String,
    /// A v3 file: its own salt and rounds (saves keep them); an older or blank one: a fresh v3
    /// key (its next save writes v3, which the plugin reads too). Null on a failure.
    pub key: NoteKey,
}

impl OpenedNote {
    pub fn ok(&self) -> bool {
        self.failure.is_none()
    }

    fn failed(failure: Failure) -> Self {
        Self {
            failure: Some(failure),
            ..Self::default()
        }
    }
}

/// [`decrypt_note`] keeping the key: one derivation for the file (two for a 1.0 / 2.0 file).
pub fn open_note(
    file_text: &str,
    password: &SecureBytes,
    random: Option<RandomSource<'_>>,
) -> OpenedNote {
    if file_text.is_empty() {
        return OpenedNote {
            key: derive_note_key(password, random, DEFAULT_ITERATIONS),
            ..OpenedNote::default()
        };
    }
    let root = match file_object(file_text) {
        Ok(root) => root,
        Err(failure) => return OpenedNote::failed(failure),
    };
    let mut out = OpenedNote {
        hint: text_of(&root, "hint"),
        ..OpenedNote::default()
    };
    if text_of(&root, "version") == "3.0" {
        let v3 = match v3_file(&root) {
            Ok(v3) => v3,
            Err(failure) => {
                out.failure = Some(failure);
                return out;
            }
        };
        let key = NoteKey {
            key: derive_key(Hash::Sha512, password, &v3.salt, v3.iterations),
            salt: v3.salt.clone(),
            iterations: v3.iterations,
        };
        match open_with(&key, &v3) {
            Ok(text) => {
                out.text = text;
                out.key = key;
            }
            Err(failure) => out.failure = Some(failure),
        }
        return out;
    }
    match decrypt_note(file_text, password) {
        Ok(text) => {
            out.text = text;
            out.key = derive_note_key(password, random, DEFAULT_ITERATIONS);
        }
        Err(failure) => out.failure = Some(failure),
    }
    out
}

fn open_with(key: &NoteKey, v3: &V3File) -> Decrypted {
    opened(aesgcm::open(
        key.key.as_slice(),
        &v3.iv,
        &v3_aad(v3.iterations, &v3.salt, &v3.iv),
        &v3.sealed,
    ))
}

/// [`open_note`] with a key the caller holds already (a file changed elsewhere and read again): no
/// derivation when the file has the key's salt and rounds, else `WrongPassword` — the caller
/// derives from the password then ([`open_note`]).
pub fn open_note_with_key(file_text: &str, key: &NoteKey) -> OpenedNote {
    if key.is_null() {
        return OpenedNote::failed(Failure::WrongPassword);
    }
    if file_text.is_empty() {
        return OpenedNote {
            key: key.clone(),
            ..OpenedNote::default()
        };
    }
    let root = match file_object(file_text) {
        Ok(root) => root,
        Err(failure) => return OpenedNote::failed(failure),
    };
    let mut out = OpenedNote {
        failure: Some(Failure::WrongPassword),
        hint: text_of(&root, "hint"),
        ..OpenedNote::default()
    };
    if text_of(&root, "version") != "3.0" {
        return out; // an older file: derived from the password
    }
    let v3 = match v3_file(&root) {
        Ok(v3) => v3,
        Err(failure) => {
            out.failure = Some(failure);
            return out;
        }
    };
    if v3.salt != key.salt || v3.iterations != key.iterations {
        return out; // another key: derived from the password
    }
    match open_with(key, &v3) {
        Ok(text) => {
            out.failure = None;
            out.text = text;
            out.key = key.clone();
        }
        Err(failure) => out.failure = Some(failure),
    }
    out
}

/// A user-facing English sentence for a failure (the source text the app translates in context
/// "brulion::encryption").
pub fn failure_message(failure: Failure) -> &'static str {
    match failure {
        Failure::WrongPassword => "Wrong password (or the encrypted text was changed).",
        Failure::Malformed => "The encrypted text is damaged and cannot be read.",
        Failure::Unsupported => {
            "This encrypted text uses a format this version of Brulion does not know."
        }
        Failure::TooLarge => "The encrypted text is too large to open.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_strings_as_json_stringify_writes_them() {
        assert_eq!(json_string("a\"b\\c"), r#""a\"b\\c""#);
        assert_eq!(
            json_string("\u{8}\u{c}\n\r\t\u{1}\u{1f} żółw"),
            "\"\\b\\f\\n\\r\\t\\u0001\\u001f żółw\""
        );
        assert_eq!(json_string("\u{7f}\u{2028}🔑"), "\"\u{7f}\u{2028}🔑\"");
    }

    #[test]
    fn utf16_lengths_count_units() {
        assert!(!utf16_longer_than("żółw", 4));
        assert!(utf16_longer_than("żółwi", 4));
        assert!(utf16_longer_than("🔑🔑🔑", 5));
        assert!(!utf16_longer_than("🔑🔑", 4));
    }
}
