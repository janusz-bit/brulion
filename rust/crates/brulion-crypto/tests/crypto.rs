//! The port of `tests/core/crypto/tst_crypto.cpp`: SHA-256 / SHA-512 (FIPS 180-4 examples), HMAC
//! (RFC 4231), PBKDF2 (RFC 7914 §11 for SHA-256, the published SHA-512 vectors), HKDF (RFC 5869
//! appendix A), AES-CMAC (RFC 4493 §4), AES-SIV (RFC 5297 appendix A, and AES-256-SIV), AES-GCM
//! (the test cases of the GCM specification — McGrew and Viega, also NIST's CAVS — for 128, 192 and
//! 256-bit keys and IVs of 8, 12 and 60 bytes), refused tags and inputs, Base64 strict and
//! forgiving, wiped memory, the constant-time comparison and the stored hashes of a PIN. Every row
//! is the C++ test's, with the same expected values.

// The tables are tuples of the QtTest `_data()` columns.
#![allow(clippy::type_complexity)]

use brulion_crypto::*;

fn hex(text: &str) -> Vec<u8> {
    from_hex(text).expect("test hex")
}

/// A random source giving 0, 1, 2, … (tests that need fixed salts).
fn counting() -> impl FnMut(&mut [u8]) {
    let mut n: u8 = 0;
    move |out: &mut [u8]| {
        for b in out {
            *b = n;
            n = n.wrapping_add(1);
        }
    }
}

#[test]
fn sha() {
    let million = vec![b'a'; 1_000_000];
    let rows: &[(&str, Hash, &[u8], &str)] = &[
        ("sha256 empty", Hash::Sha256, b"", "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
        ("sha256 abc", Hash::Sha256, b"abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
        (
            "sha256 448 bits",
            Hash::Sha256,
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
        ),
        ("sha256 million a", Hash::Sha256, &million, "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"),
        (
            "sha512 empty",
            Hash::Sha512,
            b"",
            "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e",
        ),
        (
            "sha512 abc",
            Hash::Sha512,
            b"abc",
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
        ),
        (
            "sha512 896 bits",
            Hash::Sha512,
            b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu",
            "8e959b75dae313da8cf4f72814fc143f8f7779c6eb9f7fa17299aeadb6889018501d289e4900f7e4331b99dec4b5433ac7d329eeb6dd26545e96e55b874be909",
        ),
        (
            "sha512 million a",
            Hash::Sha512,
            &million,
            "e718483d0ce769644e2e42c7bc15b4638e1f98b13b2044285632a803afa973ebde0ff244877ea60a4cb0432ce577c31beb009c5c2c49aa2e4eadb217ad8cc09b",
        ),
    ];
    for &(name, hash, data, expected) in rows {
        assert_eq!(digest(hash, data), hex(expected), "{name}");
        assert_eq!(digest_size(hash), hex(expected).len(), "{name}");
    }
}

#[test]
fn sha256_plain() {
    // The plain API the bridge's first function uses.
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(sha256(b"abc").to_vec(), digest(Hash::Sha256, b"abc"));
    assert_eq!(
        sha256_hex("Zażółć gęślą jaźń".as_bytes()),
        to_hex(&digest(Hash::Sha256, "Zażółć gęślą jaźń".as_bytes()))
    );
}

#[test]
fn hex_helpers() {
    assert_eq!(to_hex(&[0x00, 0xff, 0x10, 0xe3]), "00ff10e3");
    assert_eq!(from_hex("00FF10e3"), Some(vec![0x00, 0xff, 0x10, 0xe3]));
    assert_eq!(from_hex(""), Some(vec![]));
    assert_eq!(from_hex("0"), None);
    assert_eq!(from_hex("zz"), None);
    assert_eq!(from_hex("żó"), None);
}

#[test]
fn sha_in_pieces() {
    // Pieces across block boundaries give the one-shot digest; result() can be read twice.
    let data = vec![b'a'; 1_000_000];
    for hash in [Hash::Sha256, Hash::Sha512] {
        let mut h = Hasher::new(hash);
        let mut at = 0;
        let mut step = 1;
        while at < data.len() {
            let n = step.min(data.len() - at);
            h.add(&data[at..at + n]);
            at += n;
            step = step * 3 + 1;
        }
        assert_eq!(h.result(), digest(hash, &data));
        assert_eq!(h.result(), digest(hash, &data));
    }
}

#[test]
fn hmac_vectors() {
    // RFC 4231, test cases 1, 2, 3 and 6 (a key longer than the block).
    let rows: &[(&str, Vec<u8>, Vec<u8>, &str, &str)] = &[
        (
            "case 1",
            vec![0x0b; 20],
            b"Hi There".to_vec(),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7",
            "87aa7cdea5ef619d4ff0b4241a1d6cb02379f4e2ce4ec2787ad0b30545e17cdedaa833b7d6b8a702038b274eaea3f4e4be9d914eeb61f1702e696c203a126854",
        ),
        (
            "case 2",
            b"Jefe".to_vec(),
            b"what do ya want for nothing?".to_vec(),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
            "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737",
        ),
        (
            "case 3",
            vec![0xaa; 20],
            vec![0xdd; 50],
            "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe",
            "fa73b0089d56a284efb0f0756c890be9b1b5dbdd8ee81a3655f83e33b2279d39bf3e848279a722c806b485a47e67c807b946a337bee8942674278859e13292fb",
        ),
        (
            "case 6",
            vec![0xaa; 131],
            b"Test Using Larger Than Block-Size Key - Hash Key First".to_vec(),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54",
            "80b24263c7c1a3ebb71493c1dd7be8b49b46d1f41b4aeec1121b013783f8f3526b56d037e05f2598bd0fd2215d6a1e5295e64f73f63f0aec8b915a985d786598",
        ),
    ];
    for (name, key, data, sha256, sha512) in rows {
        assert_eq!(hmac(Hash::Sha256, key, data), hex(sha256), "{name}");
        assert_eq!(hmac(Hash::Sha512, key, data), hex(sha512), "{name}");
    }
}

#[test]
fn pbkdf2_vectors() {
    let rows: &[(&str, Hash, &[u8], &[u8], u32, &str)] = &[
        // RFC 7914 §11.
        (
            "sha256 passwd",
            Hash::Sha256,
            b"passwd",
            b"salt",
            1,
            "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc49ca9cccf179b645991664b39d77ef317c71b845b1e30bd509112041d3a19783",
        ),
        (
            "sha256 Password NaCl 80000",
            Hash::Sha256,
            b"Password",
            b"NaCl",
            80000,
            "4ddcd8f60b98be21830cee5ef22701f9641a4418d04c0414aeff08876b34ab56a1d425a1225833549adb841b51c9b3176a272bdebba1d078478f62b397f33c8d",
        ),
        // The SHA-512 vectors published with RFC 6070's inputs.
        (
            "sha512 c=1",
            Hash::Sha512,
            b"password",
            b"salt",
            1,
            "867f70cf1ade02cff3752599a3a53dc4af34c7a669815ae5d513554e1c8cf252c02d470a285a0501bad999bfe943c08f050235d7d68b1da55e63f73b60a57fce",
        ),
        (
            "sha512 c=2",
            Hash::Sha512,
            b"password",
            b"salt",
            2,
            "e1d9c16aa681708a45f5c7c4e215ceb66e011a2e9f0040713f18aefdb866d53cf76cab2868a39b9f7840edce4fef5a82be67335c77a6068e04112754f27ccf4e",
        ),
        (
            "sha512 c=4096",
            Hash::Sha512,
            b"password",
            b"salt",
            4096,
            "d197b1b33db0143e018b12f3d1d1479e6cdebdcc97c5c0f87f6902e072f457b5143f30602641b3d55cd335988cb36b84376060ecd532e039b742a239434af2d5",
        ),
        (
            "sha512 long password and salt",
            Hash::Sha512,
            b"passwordPASSWORDpassword",
            b"saltSALTsaltSALTsaltSALTsaltSALTsalt",
            4096,
            "8c0511f4c6e597c6ac6315d8f0362e225f3c501495ba23b868c005174dc4ee71115b59f9e60cd9532fa33e0f75aefe30225c583a186cd82bd4daea9724a3d3b8",
        ),
        // Two blocks (100 bytes) and Polish UTF-8 (checked against OpenSSL).
        (
            "sha512 100 bytes",
            Hash::Sha512,
            b"password",
            b"salt",
            2,
            "e1d9c16aa681708a45f5c7c4e215ceb66e011a2e9f0040713f18aefdb866d53cf76cab2868a39b9f7840edce4fef5a82be67335c77a6068e04112754f27ccf4e473e311ad827b68945f4e2dddb204c78e40e2495141e411cd272d020640d673cd34aa29f",
        ),
        (
            "sha512 polish",
            Hash::Sha512,
            "hasło-żółw 🔑".as_bytes(),
            "sól morska".as_bytes(),
            1000,
            "6c3e43700e0ac3fc9c090978dbce21724f107f4f082bded6d7f50a8012d1f22c",
        ),
    ];
    for &(name, hash, password, salt, iterations, expected) in rows {
        let expected = hex(expected);
        let key = pbkdf2(hash, password, salt, iterations, expected.len());
        assert_eq!(key.as_slice(), expected.as_slice(), "{name}");
    }
}

#[test]
fn pbkdf2_edges() {
    assert!(pbkdf2(Hash::Sha512, b"p", b"s", 0, 32).is_empty());
    assert!(pbkdf2(Hash::Sha512, b"p", b"s", 1, 0).is_empty());
    // An empty password and an empty salt are allowed (WebCrypto takes them too).
    assert_eq!(pbkdf2(Hash::Sha256, b"", b"", 1, 32).len(), 32);
    // A shorter key is the longer one's start.
    let longer = pbkdf2(Hash::Sha512, b"pw", b"salt", 3, 64);
    let shorter = pbkdf2(Hash::Sha512, b"pw", b"salt", 3, 20);
    assert_eq!(shorter.as_slice(), &longer.as_slice()[..20]);
}

#[test]
fn hkdf_vectors() {
    let range = |from: u32, to: u32| (from..to).map(|i| i as u8).collect::<Vec<u8>>();
    let rows: Vec<(&str, Hash, Vec<u8>, Vec<u8>, Vec<u8>, &str)> = vec![
        (
            "A.1: basic",
            Hash::Sha256,
            vec![0x0b; 22],
            hex("000102030405060708090a0b0c"),
            hex("f0f1f2f3f4f5f6f7f8f9"),
            "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865",
        ),
        (
            "A.2: longer",
            Hash::Sha256,
            range(0, 0x50),
            range(0x60, 0xb0),
            range(0xb0, 0x100),
            "b11e398dc80327a1c8e7f78c596a49344f012eda2d4efad8a050cc4c19afa97c59045a99cac7827271cb41c65e590e09da3275600c2f09b8367793a9aca3db71cc30c58179ec3e87c14c01d5c1f3434f1d87",
        ),
        (
            "A.3: no salt, no info",
            Hash::Sha256,
            vec![0x0b; 22],
            vec![],
            vec![],
            "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8",
        ),
        (
            "sha-512",
            Hash::Sha512,
            vec![0x0b; 22],
            hex("000102030405060708090a0b0c"),
            hex("f0f1f2f3f4f5f6f7f8f9"),
            "832390086cda71fb47625bb5ceb168e4c8e26a1a16ed34d9fc7fe92c1481579338da362cb8d9f925d7cb",
        ),
    ];
    for (name, hash, ikm, salt, info, okm) in rows {
        let okm = hex(okm);
        assert_eq!(
            hkdf(hash, &ikm, &salt, &info, okm.len()).as_slice(),
            okm.as_slice(),
            "{name}"
        );
    }
}

#[test]
fn hkdf_edges() {
    assert!(hkdf(Hash::Sha256, b"k", b"", b"", 0).is_empty());
    assert_eq!(hkdf(Hash::Sha256, b"k", b"", b"", 1).len(), 1);
    assert_eq!(hkdf(Hash::Sha256, b"k", b"", b"", 255 * 32).len(), 255 * 32);
    assert!(hkdf(Hash::Sha256, b"k", b"", b"", 255 * 32 + 1).is_empty()); // (RFC 5869: at most 255 blocks)
    assert_eq!(hkdf(Hash::Sha512, b"k", b"", b"", 255 * 64).len(), 255 * 64);
    // Another info, another key; a shorter key is the longer one's start.
    assert_ne!(
        hkdf(Hash::Sha256, b"k", b"s", b"plik 1", 32),
        hkdf(Hash::Sha256, b"k", b"s", b"plik 2", 32)
    );
    assert_eq!(
        hkdf(Hash::Sha256, b"k", b"s", b"i", 20).as_slice(),
        &hkdf(Hash::Sha256, b"k", b"s", b"i", 70).as_slice()[..20]
    );
}

#[test]
fn cmac_vectors() {
    let k = hex("2b7e151628aed2a6abf7158809cf4f3c");
    let m = hex(
        "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710",
    );
    let k256 = hex("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4");
    let rows: &[(&str, &[u8], &[u8], &str)] = &[
        (
            "example 1: empty",
            &k,
            b"",
            "bb1d6929e95937287fa37d129b756746",
        ),
        (
            "example 2: one block",
            &k,
            &m[..16],
            "070a16b46b4d4144f79bdd9dd04a287c",
        ),
        (
            "example 3: 40 bytes",
            &k,
            &m[..40],
            "dfa66747de9ae63030ca32611497c827",
        ),
        (
            "example 4: 64 bytes",
            &k,
            &m,
            "51f0bebf7e3b9d92fc49741779363cfe",
        ),
        ("aes-256", &k256, &m, "e1992190549f6ed5696a2c056c315410"),
    ];
    for &(name, key, message, mac) in rows {
        assert_eq!(aescmac::mac(key, message), hex(mac), "{name}");
    }
}

#[test]
fn siv_vectors() {
    let k64: Vec<u8> = (0..64).collect();
    let rows: Vec<(&str, Vec<u8>, Vec<Vec<u8>>, Vec<u8>, &str)> = vec![
        (
            "A.1: deterministic",
            hex("fffefdfcfbfaf9f8f7f6f5f4f3f2f1f0f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff"),
            vec![hex("101112131415161718191a1b1c1d1e1f2021222324252627")],
            hex("112233445566778899aabbccddee"),
            "85632d07c6e8f37f950acd320a2ecc9340c02b9690c4dc04daef7f6afe5c",
        ),
        (
            "A.2: several ad, a nonce",
            hex("7f7e7d7c7b7a79787776757473727170404142434445464748494a4b4c4d4e4f"),
            vec![
                hex(
                    "00112233445566778899aabbccddeeffdeaddadadeaddadaffeeddccbbaa99887766554433221100",
                ),
                hex("102030405060708090a0"),
                hex("09f911029d74e35bd84156c5635688c0"),
            ],
            hex(
                "7468697320697320736f6d6520706c61696e7465787420746f20656e6372797074207573696e67205349562d414553",
            ),
            "7bdb6e3b432667eb06f4d14bff2fbd0fcb900f2fddbe404326601965c889bf17dba77ceb094fa663b7a3f748ba8af829ea64ad544a272e9c485b62a3fd5c0d",
        ),
        (
            "aes-256-siv: a Polish name",
            k64.clone(),
            vec![],
            "Zażółć gęślą jaźń.md".as_bytes().to_vec(),
            "062cb74d90ba1d388c5c52d4aa4a2891158767ea18459e8cb47c3d13a3ba9063357c87e4d528411964855b314d",
        ),
        (
            "aes-256-siv: a block exactly (xorend)",
            k64.clone(),
            vec![b"ad".to_vec()],
            b"0123456789abcdef".to_vec(),
            "3e7f0b1fa39851234c9a5b5cc27787563b13557be0263ceafd2aade26b9c4318",
        ),
        (
            "aes-256-siv: a byte short of a block (padded)",
            k64.clone(),
            vec![b"ad".to_vec()],
            b"0123456789abcde".to_vec(),
            "4250554a6e90ced7d2612c721e843df71161389b082183bc9b294e3232d200",
        ),
        (
            "aes-256-siv: one byte",
            k64,
            vec![],
            b"x".to_vec(),
            "315fc8b42454cb95e5a7eb7a7da0cb02de",
        ),
    ];
    for (name, key, ad, plaintext, sealed) in rows {
        let views: Vec<&[u8]> = ad.iter().map(Vec::as_slice).collect();
        assert_eq!(
            aessiv::seal(&key, &views, &plaintext),
            hex(sealed),
            "{name}"
        );
        let opened = aessiv::open(&key, &views, &hex(sealed)).expect(name);
        assert_eq!(opened.as_slice(), plaintext.as_slice(), "{name}");
    }
}

#[test]
fn siv_refuses_changes() {
    let key = [0x42; 64];
    let sealed = aessiv::seal(&key, &[b"folder"], "Łąka.md".as_bytes());
    assert!(aessiv::open(&key, &[b"folder"], &sealed).is_some());
    for i in 0..sealed.len() {
        let mut changed = sealed.clone();
        changed[i] ^= 0x01;
        assert!(aessiv::open(&key, &[b"folder"], &changed).is_none(), "{i}");
    }
    assert!(aessiv::open(&key, &[b"Folder"], &sealed).is_none()); // other associated data
    assert!(aessiv::open(&key, &[], &sealed).is_none()); // none
    assert!(aessiv::open(&[0x43; 64], &[b"folder"], &sealed).is_none()); // another key
    assert!(aessiv::open(&key, &[b"folder"], &sealed[..sealed.len() - 1]).is_none());
}

#[test]
fn siv_refuses_bad_input() {
    assert!(aessiv::seal(&[b'k'; 16], &[], b"x").is_empty()); // (SIV takes two keys: 32, 48 or 64 bytes)
    assert!(aessiv::seal(&[b'k'; 63], &[], b"x").is_empty());
    assert!(aessiv::open(&[b'k'; 64], &[], &[b'x'; 15]).is_none()); // shorter than its IV
    assert!(aescmac::mac(&[b'k'; 15], b"x").is_empty());
    // An empty plaintext is the IV alone, and opens again.
    let empty = aessiv::seal(&[b'k'; 32], &[], b"");
    assert_eq!(empty.len(), aessiv::IV_SIZE);
    let opened = aessiv::open(&[b'k'; 32], &[], &empty).expect("opens");
    assert!(opened.is_empty());
    // RFC 5297 takes at most 126 associated data.
    let many: Vec<&[u8]> = vec![b"a"; 127];
    assert!(aessiv::seal(&[b'k'; 32], &many, b"x").is_empty());
    // (126 are still taken.)
    assert_eq!(
        aessiv::seal(&[b'k'; 32], &many[..126], b"x").len(),
        aessiv::IV_SIZE + 1
    );
}

#[test]
fn siv_aes192() {
    // A 48-byte key (two AES-192 keys) seals and opens; RustCrypto's generic SIV over AES-192.
    let key: Vec<u8> = (100..148).collect();
    let sealed = aessiv::seal(&key, &[b"katalog"], "Notatki ąę.md".as_bytes());
    assert_eq!(sealed.len(), aessiv::IV_SIZE + "Notatki ąę.md".len());
    assert_eq!(
        aessiv::open(&key, &[b"katalog"], &sealed).map(|p| p.to_vec()),
        Some("Notatki ąę.md".as_bytes().to_vec())
    );
    assert!(aessiv::is_key_size(48) && !aessiv::is_key_size(40));
}

#[test]
fn siv_is_deterministic() {
    let key = [0x11; 64];
    assert_eq!(
        aessiv::seal(&key, &[], b"Dziennik"),
        aessiv::seal(&key, &[], b"Dziennik")
    );
    assert_ne!(
        aessiv::seal(&key, &[], b"Dziennik"),
        aessiv::seal(&key, &[], b"dziennik")
    );
    // A long name, block after block.
    let name = "ż".repeat(300);
    let opened = aessiv::open(&key, &[], &aessiv::seal(&key, &[], name.as_bytes())).expect("opens");
    assert_eq!(opened.as_slice(), name.as_bytes());
}

#[test]
fn gcm_vectors() {
    let k256 = hex("feffe9928665731c6d6a8f9467308308feffe9928665731c6d6a8f9467308308");
    let p = hex(
        "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b391aafd255",
    );
    let p60 = p[..60].to_vec();
    let a = hex("feedfacedeadbeeffeedfacedeadbeefabaddad2");
    let rows: Vec<(&str, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, &str, &str)> = vec![
        (
            "case 13: empty",
            vec![0; 32],
            vec![0; 12],
            vec![],
            vec![],
            "",
            "530f8afbc74536b9a963b4f1c4cb738b",
        ),
        (
            "case 14: zero block",
            vec![0; 32],
            vec![0; 12],
            vec![],
            vec![0; 16],
            "cea7403d4d606b6e074ec5d3baf39d18",
            "d0d1c8a799996bf0265b98b5d48ab919",
        ),
        (
            "case 15: 64 bytes",
            k256.clone(),
            hex("cafebabefacedbaddecaf888"),
            vec![],
            p.clone(),
            "522dc1f099567d07f47f37a32a84427d643a8cdcbfe5c0c97598a2bd2555d1aa8cb08e48590dbb3da7b08b1056828838c5f61e6393ba7a0abcc9f662898015ad",
            "b094dac5d93471bdec1a502270e3cc6c",
        ),
        (
            "case 16: aad",
            k256.clone(),
            hex("cafebabefacedbaddecaf888"),
            a.clone(),
            p60.clone(),
            "522dc1f099567d07f47f37a32a84427d643a8cdcbfe5c0c97598a2bd2555d1aa8cb08e48590dbb3da7b08b1056828838c5f61e6393ba7a0abcc9f662",
            "76fc6ece0f4e1768cddf8853bb2d551b",
        ),
        (
            "case 17: 8-byte iv",
            k256.clone(),
            hex("cafebabefacedbad"),
            a.clone(),
            p60.clone(),
            "c3762df1ca787d32ae47c13bf19844cbaf1ae14d0b976afac52ff7d79bba9de0feb582d33934a4f0954cc2363bc73f7862ac430e64abe499f47c9b1f",
            "3a337dbf46a792c45e454913fe2ea8f2",
        ),
        (
            "case 18: 60-byte iv",
            k256,
            hex(
                "9313225df88406e555909c5aff5269aa6a7a9538534f7da1e4c303d2a318a728c3c0c95156809539fcf0e2429a6b525416aedbf5a0de6a57a637b39b",
            ),
            a.clone(),
            p60.clone(),
            "5a8def2f0c9e53f1f75d7853659e2a20eeb2b22aafde6419a058ab4f6f746bf40fc0c3b780f244452da3ebf1c5d82cdea2418997200ef82e44ae7e3f",
            "a44a8266ee1c8eb0c8b5d4cf5ae9f19a",
        ),
        (
            "case 4: aes-128",
            hex("feffe9928665731c6d6a8f9467308308"),
            hex("cafebabefacedbaddecaf888"),
            a.clone(),
            p60.clone(),
            "42831ec2217774244b7221b784d0d49ce3aa212f2c02a4e035c17e2329aca12e21d514b25466931c7d8f6a5aac84aa051ba30b396a0aac973d58e091",
            "5bc94fbc3221a5db94fae95ae7121a47",
        ),
        (
            "case 10: aes-192",
            hex("feffe9928665731c6d6a8f9467308308feffe9928665731c"),
            hex("cafebabefacedbaddecaf888"),
            a,
            p60,
            "3980ca0b3c00e841eb06fac4872a2757859e1ceaa6efd984628593b40ca1e19c7d773d00c144c525ac619d18c84a3f4718e2448b2fe324d9ccda2710",
            "2519498e80f1478f37ba55bd6d27618c",
        ),
    ];
    for (name, key, iv, aad, plaintext, ciphertext, tag) in rows {
        let sealed = aesgcm::seal(&key, &iv, &aad, &plaintext);
        let mut expected = hex(ciphertext);
        expected.extend(hex(tag));
        assert_eq!(sealed, expected, "{name}");
        let opened = aesgcm::open(&key, &iv, &aad, &sealed).expect(name);
        assert_eq!(opened.as_slice(), plaintext.as_slice(), "{name}");
    }
}

#[test]
fn gcm_refuses_changes() {
    let key = hex("feffe9928665731c6d6a8f9467308308feffe9928665731c6d6a8f9467308308");
    let iv = hex("cafebabefacedbaddecaf888");
    let aad = "nagłówek".as_bytes();
    let sealed = aesgcm::seal(&key, &iv, aad, "Zażółć gęślą jaźń".as_bytes());
    assert!(aesgcm::open(&key, &iv, aad, &sealed).is_some());
    // Every flipped bit of ciphertext or tag, another key, IV or AAD, a cut tag: refused.
    for i in 0..sealed.len() {
        let mut changed = sealed.clone();
        changed[i] ^= 0x01;
        assert!(aesgcm::open(&key, &iv, aad, &changed).is_none(), "byte {i}");
    }
    let mut other_key = key.clone();
    other_key[31] ^= 0x80;
    assert!(aesgcm::open(&other_key, &iv, aad, &sealed).is_none());
    assert!(aesgcm::open(&key, &hex("cafebabefacedbaddecaf889"), aad, &sealed).is_none());
    assert!(aesgcm::open(&key, &iv, b"naglowek", &sealed).is_none());
    assert!(aesgcm::open(&key, &iv, b"", &sealed).is_none());
    assert!(aesgcm::open(&key, &iv, aad, &sealed[..sealed.len() - 1]).is_none());
    assert!(aesgcm::open(&key, &iv, aad, &sealed[..aesgcm::TAG_SIZE - 1]).is_none());
}

#[test]
fn gcm_refuses_bad_input() {
    assert!(aesgcm::seal(&[b'k'; 31], b"iv", b"", b"x").is_empty());
    assert!(aesgcm::seal(&[b'k'; 32], b"", b"", b"x").is_empty());
    assert!(aesgcm::open(&[b'k'; 33], b"iv", b"", &[b'x'; 20]).is_none());
    assert!(aesgcm::open(&[b'k'; 32], b"", b"", &[b'x'; 20]).is_none());
    assert!(aesgcm::open(&[b'k'; 32], b"iv", b"", b"").is_none());
    assert!(aesgcm::is_key_size(16) && aesgcm::is_key_size(24) && aesgcm::is_key_size(32));
    assert!(!aesgcm::is_key_size(0) && !aesgcm::is_key_size(15) && !aesgcm::is_key_size(64));
}

#[test]
fn gcm_round_trip_polish() {
    let key = random_bytes(32, None);
    let iv = random_bytes(16, None); // Meld Encrypt's older 16-byte IVs
    let text = "Tajny przepis: 2 łyżki miodu, ćwierć szklanki żółtego sera 🧀\nDruga linia";
    let sealed = aesgcm::seal(&key, &iv, b"", text.as_bytes());
    assert_eq!(sealed.len(), text.len() + aesgcm::TAG_SIZE);
    assert!(!sealed.windows(text.len()).any(|w| w == text.as_bytes()));
    let opened = aesgcm::open(&key, &iv, b"", &sealed).expect("opens");
    assert_eq!(opened.to_utf8_string(), text);
    // Long text across many blocks.
    let mut big = vec![b'z'; 100_000];
    big.extend_from_slice(b"koniec");
    let big_opened =
        aesgcm::open(&key, &iv, b"a", &aesgcm::seal(&key, &iv, b"a", &big)).expect("opens");
    assert_eq!(big_opened.as_slice(), big.as_slice());
}

#[test]
fn base64_rows() {
    let rows: &[(&str, &str, bool, bool, &[u8])] = &[
        ("empty", "", true, true, b""),
        ("one byte", "YQ==", true, true, b"a"),
        ("two bytes", "YWI=", true, true, b"ab"),
        ("three bytes", "YWJj", true, true, b"abc"),
        ("unpadded", "YQ", false, true, b"a"),
        ("white space", " YW\nJj\t", false, true, b"abc"),
        ("stray bits", "YR==", false, true, b"a"),
        ("url alphabet", "-_8=", false, false, b""),
        ("one char", "Y", false, false, b""),
        ("five chars", "YWJjZ", false, false, b""),
        ("too much padding", "YQ===", false, false, b""),
        ("padding inside", "YQ==YQ==", false, false, b""),
        ("polish letter", "YWłj", false, false, b""),
        ("all values", "+/+/", true, true, &[0xfb, 0xff, 0xbf]),
    ];
    for &(name, text, strict_ok, forgiving_ok, bytes) in rows {
        let strict = decode_base64(text, Base64Mode::Strict);
        assert_eq!(strict.is_some(), strict_ok, "{name} strict");
        if let Some(strict) = strict {
            assert_eq!(strict, bytes, "{name} strict");
        }
        let forgiving = decode_base64(text, Base64Mode::Forgiving);
        assert_eq!(forgiving.is_some(), forgiving_ok, "{name} forgiving");
        if let Some(forgiving) = forgiving {
            assert_eq!(forgiving, bytes, "{name} forgiving");
        }
    }
}

#[test]
fn base64_polish_letter_counts_as_one_character() {
    // "YWłj" is four characters (as four UTF-16 units in the C++), refused for the ł itself, not
    // for its two UTF-8 bytes; "YWłjYQ==" likewise.
    assert_eq!(decode_base64("YWłjYQ==", Base64Mode::Strict), None);
    assert_eq!(decode_base64("YWł", Base64Mode::Forgiving), None);
}

#[test]
fn base64_encode() {
    // The C++ test compares with QByteArray::toBase64(); here the RFC 4648 §10 vectors stand in
    // for it, with random lengths round-tripped as the C++ does.
    for (bytes, text) in [
        (&b""[..], ""),
        (b"f", "Zg=="),
        (b"fo", "Zm8="),
        (b"foo", "Zm9v"),
        (b"foob", "Zm9vYg=="),
        (b"fooba", "Zm9vYmE="),
        (b"foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(encode_base64(bytes), text);
    }
    for n in 0..70 {
        let bytes = random_bytes(n, None);
        let text = encode_base64(&bytes);
        assert_eq!(text.len(), n.div_ceil(3) * 4);
        assert_eq!(decode_base64(&text, Base64Mode::Strict), Some(bytes));
    }
}

#[test]
fn base32_rows() {
    // RFC 4648 §10, in lower case and without padding.
    let rows: &[(&[u8], &str)] = &[
        (b"", ""),
        (b"f", "my"),
        (b"fo", "mzxq"),
        (b"foo", "mzxw6"),
        (b"foob", "mzxw6yq"),
        (b"fooba", "mzxw6ytb"),
        (b"foobar", "mzxw6ytboi"),
        (&[0x00, 0xff, 0x10, 0xe3], "ad7rbyy"),
    ];
    for &(bytes, text) in rows {
        assert_eq!(encode_base32(bytes), text);
        assert_eq!(decode_base32(text).as_deref(), Some(bytes));
    }
}

#[test]
fn base32_refused() {
    let rows = [
        ("upper case", "MZXW6"),
        ("padding", "my======"),
        ("not the alphabet: 1", "m1"),
        ("not the alphabet: space", "mz xq"),
        ("a length no bytes have", "mzx"),
        ("one letter", "m"),
        ("stray bits", "mz"), // "f" is "my": the z's low bits are not zero
        ("Polish letter", "mżxq"),
    ];
    for (name, text) in rows {
        assert_eq!(decode_base32(text), None, "{name}");
    }
}

#[test]
fn constant_time() {
    assert!(constant_time_equals(b"", b""));
    assert!(constant_time_equals(b"abc", b"abc"));
    assert!(!constant_time_equals(b"abc", b"abd"));
    assert!(!constant_time_equals(b"abc", b"ab"));
    assert!(!constant_time_equals(b"\x80", b"\x00"));
}

#[test]
fn secure_bytes() {
    let a = SecureBytes::from_utf8("hasło");
    assert_eq!(a.as_slice(), "hasło".as_bytes());
    assert_eq!(a.to_utf8_string(), "hasło");
    let mut b = a.clone(); // a deep copy
    assert_ne!(b.as_slice().as_ptr(), a.as_slice().as_ptr());
    assert!(a == b);
    b.append(b"!");
    assert!(a != b);
    assert_eq!(b.as_slice(), "hasło!".as_bytes());
    b.resize(2);
    assert_eq!(b.as_slice(), b"ha");
    b.resize(4);
    assert_eq!(b.as_slice(), b"ha\0\0");
    let mut c = std::mem::take(&mut b);
    assert!(b.is_empty());
    assert_eq!(c.len(), 4);
    c.clear();
    assert!(c.is_empty());
    assert!(SecureBytes::zeroed(0).is_empty());
    // Invalid UTF-8 reads as U+FFFD, as QStringDecoder does.
    assert_eq!(
        SecureBytes::from_slice(b"\xffa").to_utf8_string(),
        "\u{fffd}a"
    );
    // (Each as the Qt oracle's `utf8default` mode answered: one U+FFFD a byte that is no part of
    // a character, a leading byte order mark skipped, a character cut short at the end kept back.)
    for (bytes, text) in [
        (&b"\xe2\x82a"[..], "\u{fffd}\u{fffd}a"),
        (b"a\xe2\x82", "a"),
        (b"\xef\xbb\xbfx", "x"),
        (b"\xef\xbb\xbf\xef\xbb\xbfx", "\u{feff}x"),
        (b"\xf0\x9f\x98", ""),
        (b"\xf0\x9f\x98a", "\u{fffd}\u{fffd}\u{fffd}a"),
        (b"\xc0\xaf", "\u{fffd}\u{fffd}"),
        (b"\xed\xa0\x80", "\u{fffd}\u{fffd}\u{fffd}"),
        (b"a\xed\xa0", "a"),
        (b"a\xc0", "a\u{fffd}"),
        (b"a\xf5", "a\u{fffd}"),
        (b"a\x80", "a\u{fffd}"),
        (b"\xe2\x82\xe2\x82", "\u{fffd}\u{fffd}"),
        (b"\xf4\x90\x80\x80", "\u{fffd}\u{fffd}\u{fffd}\u{fffd}"),
        ("zażółć".as_bytes(), "zażółć"),
    ] {
        assert_eq!(
            SecureBytes::from_slice(bytes).to_utf8_string(),
            text,
            "{bytes:?}"
        );
    }
    // A lone surrogate from a QString reaches Rust as U+FFFD (the facade's from_utf16_lossy): the
    // same bytes the C++ fromUtf8() writes.
    let broken = String::from_utf16_lossy(&[0xD800, u16::from(b'a')]);
    assert_eq!(SecureBytes::from_utf8(&broken).as_slice(), b"\xEF\xBF\xBDa");
    // wipe() zeroes in place.
    let mut buffer = *b"sekret!?";
    wipe(&mut buffer);
    assert_eq!(buffer, [0; 8]);
    // The debug form never shows the bytes.
    assert_eq!(
        format!("{:?}", SecureBytes::from_utf8("tajne")),
        "SecureBytes(5 bytes)"
    );
}

#[test]
fn secure_bytes_growth() {
    // Growing past the capacity and shrinking keep the bytes (the old buffer is wiped, which a
    // test cannot observe without unsafe code; the logic is the same as resize()'s).
    let mut s = SecureBytes::new();
    for i in 0..1000u32 {
        s.append(&[(i % 251) as u8]);
    }
    assert_eq!(s.len(), 1000);
    assert!(
        s.as_slice()
            .iter()
            .enumerate()
            .all(|(i, &b)| b == (i % 251) as u8)
    );
    s.resize(10);
    assert_eq!(s.as_slice(), &(0..10).collect::<Vec<u8>>()[..]);
    s.resize(0);
    assert!(s.is_empty());
}

#[test]
fn secret_hash() {
    let mut source = counting();
    let stored = hash_secret("1234", Some(&mut source), MIN_SECRET_ITERATIONS);
    assert!(stored.starts_with("pbkdf2-sha512$10000$"));
    // The salt is the source's 16 bytes 0 … 15.
    let parsed = parse_secret_hash(&stored).expect("parses");
    assert_eq!(parsed.iterations, MIN_SECRET_ITERATIONS);
    assert_eq!(parsed.salt, hex("000102030405060708090a0b0c0d0e0f"));
    assert_eq!(
        parsed.hash,
        pbkdf2(
            Hash::Sha512,
            b"1234",
            &parsed.salt,
            MIN_SECRET_ITERATIONS,
            32
        )
        .to_vec()
    );
    assert!(verify_secret(&stored, "1234"));
    assert!(!verify_secret(&stored, "1235"));
    assert!(!verify_secret(&stored, "12345"));
    assert!(!verify_secret(&stored, ""));
    // Polish letters (a passphrase): UTF-8.
    let polish = hash_secret("żółć", None, MIN_SECRET_ITERATIONS);
    assert!(verify_secret(&polish, "żółć"));
    assert!(!verify_secret(&polish, "zolc"));
    // Two hashes of one secret differ (random salts).
    assert_ne!(
        hash_secret("1234", None, MIN_SECRET_ITERATIONS),
        hash_secret("1234", None, MIN_SECRET_ITERATIONS)
    );
    // Refused: empty secrets, rounds out of bounds.
    assert!(hash_secret("", None, DEFAULT_SECRET_ITERATIONS).is_empty());
    assert!(hash_secret("1", None, MIN_SECRET_ITERATIONS - 1).is_empty());
    assert!(hash_secret("1", None, MAX_SECRET_ITERATIONS + 1).is_empty());
}

#[test]
fn secret_hash_pinned_string() {
    // The persisted string byte for byte (R8): the counting salt and 10 000 rounds of "1234".
    let mut source = counting();
    let stored = hash_secret("1234", Some(&mut source), MIN_SECRET_ITERATIONS);
    let key = pbkdf2(
        Hash::Sha512,
        b"1234",
        &hex("000102030405060708090a0b0c0d0e0f"),
        10_000,
        32,
    );
    assert_eq!(
        stored,
        format!(
            "pbkdf2-sha512$10000$AAECAwQFBgcICQoLDA0ODw==${}",
            encode_base64(key.as_slice())
        )
    );
}

#[test]
fn secret_hash_malformed() {
    let salt = encode_base64(&[b's'; 16]);
    let hash = encode_base64(&[b'h'; 32]);
    let rows = [
        ("empty", String::new()),
        ("other scheme", format!("pbkdf2-sha256$10000${salt}${hash}")),
        (
            "too few rounds",
            format!("pbkdf2-sha512$9999${salt}${hash}"),
        ),
        (
            "too many rounds",
            format!("pbkdf2-sha512$10000001${salt}${hash}"),
        ),
        (
            "leading zero",
            format!("pbkdf2-sha512$010000${salt}${hash}"),
        ),
        ("sign", format!("pbkdf2-sha512$+10000${salt}${hash}")),
        (
            "short salt",
            format!("pbkdf2-sha512$10000${}${hash}", encode_base64(b"abc")),
        ),
        (
            "short hash",
            format!("pbkdf2-sha512$10000${salt}${}", encode_base64(b"abc")),
        ),
        ("bad base64", format!("pbkdf2-sha512$10000$!!!!${hash}")),
        ("extra part", format!("pbkdf2-sha512$10000${salt}${hash}$x")),
        (
            "huge number",
            format!("pbkdf2-sha512$99999999999999${salt}${hash}"),
        ),
    ];
    for (name, stored) in rows {
        assert!(parse_secret_hash(&stored).is_none(), "{name}");
        assert!(!verify_secret(&stored, "1234"), "{name}");
    }
}

#[test]
fn random_source() {
    let a = random_bytes(32, None);
    let b = random_bytes(32, None);
    assert_eq!(a.len(), 32);
    assert_ne!(a, b);
    let mut source = counting();
    assert_eq!(random_bytes(7, Some(&mut source)), hex("00010203040506"));
    assert!(random_bytes(0, None).is_empty());
    // Odd sizes from the system source.
    for n in 1..10 {
        assert_eq!(random_bytes(n, None).len(), n);
    }
}

mod properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn base64_round_trips(bytes in proptest::collection::vec(any::<u8>(), 0..200)) {
            let text = encode_base64(&bytes);
            prop_assert_eq!(decode_base64(&text, Base64Mode::Strict), Some(bytes.clone()));
            prop_assert_eq!(decode_base64(&text, Base64Mode::Forgiving), Some(bytes));
        }

        #[test]
        fn base64_decoders_never_panic(text in "\\PC{0,40}") {
            let strict = decode_base64(&text, Base64Mode::Strict);
            let forgiving = decode_base64(&text, Base64Mode::Forgiving);
            // What strict mode takes, forgiving mode reads the same.
            if let Some(strict) = strict {
                prop_assert_eq!(Some(strict.clone()), forgiving);
                // and strict input is canonical: it encodes back to itself.
                prop_assert_eq!(encode_base64(&strict), text);
            }
        }

        #[test]
        fn base32_round_trips(bytes in proptest::collection::vec(any::<u8>(), 0..200)) {
            let text = encode_base32(&bytes);
            prop_assert_eq!(decode_base32(&text), Some(bytes));
        }

        #[test]
        fn base32_decoder_is_canonical(text in "[a-z2-7ąż1 =]{0,30}") {
            if let Some(bytes) = decode_base32(&text) {
                prop_assert_eq!(encode_base32(&bytes), text);
            }
        }

        #[test]
        fn gcm_round_trips(
            key_size in prop_oneof![Just(16usize), Just(24), Just(32)],
            iv in proptest::collection::vec(any::<u8>(), 1..70),
            aad in proptest::collection::vec(any::<u8>(), 0..40),
            plaintext in proptest::collection::vec(any::<u8>(), 0..300),
        ) {
            let key = vec![7u8; key_size];
            let sealed = aesgcm::seal(&key, &iv, &aad, &plaintext);
            prop_assert_eq!(sealed.len(), plaintext.len() + aesgcm::TAG_SIZE);
            prop_assert_eq!(aesgcm::open(&key, &iv, &aad, &sealed).map(|p| p.to_vec()), Some(plaintext));
        }

        #[test]
        fn siv_round_trips(
            key_size in prop_oneof![Just(32usize), Just(48), Just(64)],
            ad in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..20), 0..4),
            plaintext in proptest::collection::vec(any::<u8>(), 0..100),
        ) {
            let key = vec![9u8; key_size];
            let views: Vec<&[u8]> = ad.iter().map(Vec::as_slice).collect();
            let sealed = aessiv::seal(&key, &views, &plaintext);
            prop_assert_eq!(sealed.len(), plaintext.len() + aessiv::IV_SIZE);
            prop_assert_eq!(aessiv::open(&key, &views, &sealed).map(|p| p.to_vec()), Some(plaintext));
        }

        #[test]
        fn secret_hash_parser_never_panics(text in "\\PC{0,80}") {
            let _ = parse_secret_hash(&text);
        }
    }
}
