//! tst_sync_encryption: the formats of the encrypted sync — the keys from a notebook key, names
//! (AES-SIV, base32), file contents in 64 KiB chunks (STREAM over AES-GCM) whole and in pieces,
//! the sizes, and what a server could do to a file refused. The fixed values are the C++ test's
//! (made by an independent implementation over OpenSSL).

use brulion_crypto::{Hash, aesgcm, from_hex, hkdf, sha256_hex};
use brulion_sync::encryption::*;

const CHUNK: usize = CHUNK_SIZE;

fn hex(text: &str) -> Vec<u8> {
    from_hex(text).expect("hex")
}

fn notebook_key() -> Vec<u8> {
    (0..32u8).collect()
}

fn keys() -> Keys {
    Keys::from_notebook_key(&notebook_key())
}

/// A source giving 100, 101, … (the fixed values' file nonce).
fn counting() -> impl FnMut(&mut [u8]) {
    let mut n: u8 = 100;
    move |out: &mut [u8]| {
        for b in out {
            *b = n;
            n = n.wrapping_add(1);
        }
    }
}

fn pattern(size: usize, seed: usize) -> Vec<u8> {
    (0..size)
        .map(|i| ((i * 7919 + 13 + seed * 31) & 0xff) as u8)
        .collect()
}

fn seal_counting(keys: &Keys, plain: &[u8]) -> Vec<u8> {
    let mut source = counting();
    seal(keys, plain, Some(&mut source))
}

fn open_in_pieces(keys: &Keys, sealed: &[u8], sizes: &[usize]) -> Option<Vec<u8>> {
    let mut decryptor = Decryptor::new(keys);
    let mut plain = Vec::new();
    let mut at = 0;
    let mut i = 0;
    while at < sealed.len() {
        let n = sizes[i % sizes.len()].min(sealed.len() - at);
        plain.extend_from_slice(decryptor.add(&sealed[at..at + n])?.as_slice());
        at += n;
        i += 1;
    }
    plain.extend_from_slice(decryptor.finish()?.as_slice());
    Some(plain)
}

#[test]
fn keys_from_the_notebook_key() {
    let keys = keys();
    assert_eq!(
        keys.names.as_slice(),
        hex(
            "5b97c39236c597560ab1969684bc08e2d4df30913f134f9f8ef3c1b680f9863525718a5f7a3591b27021090f0355b02fb6826a07fc782270dc3a8a594a405cd8"
        )
    );
    assert_eq!(
        keys.content.as_slice(),
        hex("9fafe679724bb23fdbb3922f08a54480cb49214116485bf1322126253977853f")
    );
    assert!(!Keys::from_notebook_key(&[b'k'; 31]).is_valid());
    assert!(keys.is_valid());
}

#[test]
fn names() {
    for (name, encrypted) in [
        ("Dziennik", "qoz4ejjv7avkpwehdxllghvodubmsxc5rec2dui"),
        (
            "2026-11-28.md",
            "dwv4bzuasnmtwsa62iu767kaxe5po3v72xui2b6h5zw7kxi",
        ),
        (
            "Zażółć gęślą jaźń.md",
            "mvkrcbws5mmo6xyoj62ka5j6ofs7rx4yjehon7nmhl4krtlvrwu2sckfbzwvyutrytxywl46",
        ),
    ] {
        assert_eq!(encrypt_name(&keys(), name).as_deref(), Some(encrypted));
        assert_eq!(decrypt_name(&keys(), encrypted).as_deref(), Some(name));
    }
}

#[test]
fn names_that_cannot_be_encrypted() {
    let keys = keys();
    assert!(encrypt_name(&keys, "").is_none());
    let fits = format!("{}a", "ż".repeat(71));
    assert_eq!(fits.len(), 143);
    assert_eq!(
        encrypt_name(&keys, &fits).unwrap().len(),
        MAX_ENCRYPTED_NAME
    );
    assert!(encrypt_name(&keys, &format!("{fits}b")).is_none());
    assert_eq!(
        decrypt_name(&keys, &encrypt_name(&keys, &fits).unwrap()),
        Some(fits)
    );
}

#[test]
fn foreign_names_do_not_decrypt() {
    let keys = keys();
    let real = encrypt_name(&keys, "Notatka.md").unwrap();
    let mut changed = real.clone();
    let c = if &real[3..4] == "a" { "b" } else { "a" };
    changed.replace_range(3..4, c);
    let names = [
        "Notatka.md".to_owned(),
        ".brulion".into(),
        "README.txt".into(),
        real.to_uppercase(),
        changed,
        real[..real.len() - 1].to_owned(),
        "aaaaaaaa".into(),
        format!("{real}="),
        String::new(),
        encrypt_name(&Keys::from_notebook_key(&[b'x'; 32]), "Notatka.md").unwrap(),
    ];
    for name in names {
        assert!(decrypt_name(&keys, &name).is_none(), "{name}");
    }
}

#[test]
fn paths() {
    let keys = keys();
    let path = encrypt_path(&keys, "Dziennik/2026-11-28.md").unwrap();
    assert_eq!(
        path,
        "qoz4ejjv7avkpwehdxllghvodubmsxc5rec2dui/dwv4bzuasnmtwsa62iu767kaxe5po3v72xui2b6h5zw7kxi"
    );
    assert_eq!(
        decrypt_path(&keys, &path).as_deref(),
        Some("Dziennik/2026-11-28.md")
    );
    assert_eq!(encrypt_path(&keys, "").as_deref(), Some(""));
    assert!(encrypt_path(&keys, "a//b").is_none());
    assert!(encrypt_path(&keys, &format!("a/{}", "x".repeat(200))).is_none());
    assert!(decrypt_path(&keys, &format!("{path}/README.txt")).is_none());
}

#[test]
fn sizes() {
    let c = CHUNK as i64;
    for (plain, encrypted) in [
        (0, 48),
        (1, 49),
        (c - 1, 32 + c - 1 + 16),
        (c, 32 + c + 16),
        (c + 1, 32 + c + 1 + 32),
        (3 * c, 32 + 3 * c + 48),
        (200_000_000, 32 + 200_000_000 + 16 * 3052),
    ] {
        assert_eq!(encrypted_size(plain), encrypted);
        assert_eq!(plain_size(encrypted), Some(plain));
    }
}

#[test]
fn sizes_no_file_has() {
    let c = CHUNK as i64;
    for size in [0, 31, 47, 32 + c + 16 + 1, 32 + c + 16 + 16, -1] {
        assert!(plain_size(size).is_none(), "{size}");
    }
}

#[test]
fn fixed_files() {
    let keys = keys();
    for (plain, sealed) in [
        (
            Vec::new(),
            hex(
                "42524c4e011000006465666768696a6b6c6d6e6f707172737475767778797a7b5ce643bd8570d048eb9cea627566e804",
            ),
        ),
        (
            "Zażółć gęślą jaźń\n".as_bytes().to_vec(),
            hex(
                "42524c4e011000006465666768696a6b6c6d6e6f707172737475767778797a7b3e465f7ac2268c09c2f88854cdb8183f85b1e6fff218c93deea6eb16f1f0668963245e89f5d411a048a3b5",
            ),
        ),
    ] {
        assert_eq!(seal_counting(&keys, &plain), sealed);
        assert_eq!(open(&keys, &sealed).unwrap().as_slice(), plain);
    }
}

#[test]
fn a_file_of_two_chunks() {
    let sealed = seal_counting(&keys(), &pattern(CHUNK + 5, 0));
    assert_eq!(sealed.len(), 65605);
    assert_eq!(
        sha256_hex(&sealed),
        "d7798271e43c24d54f241237a5a81b4f0b88ea9e8b73be678405c7c9b2d2cbce"
    );
}

#[test]
fn every_upload_has_its_own_nonce() {
    let keys = keys();
    let a = seal(&keys, "ta sama treść".as_bytes(), None);
    let b = seal(&keys, "ta sama treść".as_bytes(), None);
    assert_ne!(a, b);
    assert_eq!(
        open(&keys, &a).unwrap().as_slice(),
        open(&keys, &b).unwrap().as_slice()
    );
}

#[test]
fn in_pieces() {
    let rows: [(usize, Vec<usize>, Vec<usize>); 6] = [
        (0, vec![1], vec![7]),
        (100, vec![1], vec![1]),
        (CHUNK, vec![CHUNK], vec![CHUNK + 16]),
        (2 * CHUNK, vec![1000, 77777], vec![3, 65552, 9999]),
        (200 * 1024 + 5, vec![256 * 1024], vec![256 * 1024]),
        (1024 * 1024, vec![4096, 13], vec![16384, 5]),
    ];
    let keys = keys();
    for (size, encrypt_pieces, decrypt_pieces) in rows {
        let plain = pattern(size, 1);
        let mut source = counting();
        let mut encryptor = Encryptor::new(&keys, Some(&mut source));
        let mut sealed = encryptor.header().to_vec();
        let mut largest = 0;
        let (mut at, mut i) = (0, 0);
        while at < plain.len() {
            let n = encrypt_pieces[i % encrypt_pieces.len()].min(plain.len() - at);
            let piece = encryptor.add(&plain[at..at + n]);
            largest = largest.max(piece.len());
            sealed.extend(piece);
            at += n;
            i += 1;
        }
        sealed.extend(encryptor.finish());
        assert_eq!(sealed, seal_counting(&keys, &plain));
        assert_eq!(sealed.len() as i64, encrypted_size(size as i64));
        assert!(largest <= encrypt_pieces[0] + 2 * (CHUNK + TAG_SIZE));
        assert_eq!(open_in_pieces(&keys, &sealed, &decrypt_pieces), Some(plain));
    }
}

#[test]
fn what_a_server_could_do_is_refused() {
    let keys = keys();
    let sealed_chunk = CHUNK + TAG_SIZE;
    for what in 0..10 {
        let mut sealed = seal(&keys, &pattern(3 * CHUNK + 100, 2), None);
        match what {
            0 => sealed.truncate(sealed.len() - (100 + TAG_SIZE)),
            1 => sealed.truncate(sealed.len() - 50),
            2 => sealed.push(0),
            3 => {
                let first = sealed[HEADER_SIZE..HEADER_SIZE + sealed_chunk].to_vec();
                let second =
                    sealed[HEADER_SIZE + sealed_chunk..HEADER_SIZE + 2 * sealed_chunk].to_vec();
                sealed[HEADER_SIZE..HEADER_SIZE + sealed_chunk].copy_from_slice(&second);
                sealed[HEADER_SIZE + sealed_chunk..HEADER_SIZE + 2 * sealed_chunk]
                    .copy_from_slice(&first);
            }
            4 => sealed[10] ^= 1,
            5 => sealed[HEADER_SIZE + sealed_chunk + 7] ^= 1,
            6 => sealed[0] = b'b',
            7 => sealed[4] = 2,
            8 => sealed.truncate(HEADER_SIZE),
            _ => {
                let other = seal(&keys, &pattern(3 * CHUNK + 100, 3), None);
                sealed[HEADER_SIZE..HEADER_SIZE + sealed_chunk]
                    .copy_from_slice(&other[HEADER_SIZE..HEADER_SIZE + sealed_chunk]);
            }
        }
        assert!(open(&keys, &sealed).is_none(), "{what}");
        assert!(open_in_pieces(&keys, &sealed, &[4096]).is_none(), "{what}");
    }
}

#[test]
fn another_key_opens_nothing() {
    let sealed = seal(&keys(), b"sekret", None);
    assert!(open(&Keys::from_notebook_key(&[b'y'; 32]), &sealed).is_none());
}

#[test]
fn a_refused_decryptor_stays_refused() {
    let keys = keys();
    let mut sealed = seal(&keys, &pattern(3 * CHUNK, 4), None);
    sealed[HEADER_SIZE + 3] ^= 1;
    let mut decryptor = Decryptor::new(&keys);
    let cut = HEADER_SIZE + CHUNK + TAG_SIZE + 1;
    assert!(decryptor.add(&sealed[..cut]).is_none());
    assert!(decryptor.add(&sealed[cut..]).is_none());
    assert!(decryptor.finish().is_none());
}

#[test]
fn an_empty_chunk_after_a_full_one_is_refused() {
    let keys = keys();
    let mut header = b"BRLN\x01\x10\x00\x00".to_vec();
    header.extend([7u8; 24]);
    let file_key = hkdf(
        Hash::Sha256,
        keys.content.as_slice(),
        &header[8..],
        b"brulion-sync file v1",
        32,
    );
    let nonce = |index: u8, last: bool| {
        let mut n = [0u8; 12];
        n[10] = index;
        n[11] = u8::from(last);
        n
    };
    let plain = pattern(CHUNK, 5);
    let mut file = header.clone();
    file.extend(aesgcm::seal(
        file_key.as_slice(),
        &nonce(0, false),
        &header,
        &plain,
    ));
    file.extend(aesgcm::seal(
        file_key.as_slice(),
        &nonce(1, true),
        &header,
        &[],
    ));
    assert!(open(&keys, &file).is_none());
    let mut one = header.clone();
    one.extend(aesgcm::seal(
        file_key.as_slice(),
        &nonce(0, true),
        &header,
        &plain,
    ));
    assert_eq!(open(&keys, &one).unwrap().as_slice(), plain);
}
