//! Integration tests for pure-Rust Hunspell loading (`spellbook`), 8-bit dictionary encodings
//! (ISO8859-2 Polish), and desktop dictionary directory discovery.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_spell::{
    HunspellBackend, HunspellDictionary, HunspellError, SpellChecker, detect_aff_encoding,
    dictionary_dirs, encode_dictionary_text, expand_libreoffice_extension_dirs, find_dictionaries,
};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let n = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("brulion-spell-{label}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn tiny_polish_iso8859_2_files() -> (Vec<u8>, Vec<u8>) {
    let aff_utf8 = "\
# Minimal Polish ISO8859-2 test affix file
SET ISO8859-2
TRY aąbcćdeęfghijklłmnńoópqrsśtuvwxyzźż

SFX R Y 2
SFX R 0 ze r
SFX R 0 y r

SFX P Y 1
SFX P 0 ą c

SFX W Y 1
SFX W ek ki ek

SFX A Y 2
SFX A y e y
SFX A y ego y

SFX B Y 1
SFX B ąd ędu ąd
";
    let dic_utf8 = "\
7
komputer/R
pomoc/P
wydatek/W
dzisiejszy/A
Konspekt
błąd/B
zażółć
";
    let aff = encode_dictionary_text(aff_utf8, b"ISO8859-2").expect("encode aff as ISO8859-2");
    let dic = encode_dictionary_text(dic_utf8, b"ISO8859-2").expect("encode dic as ISO8859-2");
    (aff, dic)
}

#[test]
fn detects_aff_encoding_across_comments_bom_and_case() {
    assert_eq!(
        detect_aff_encoding(b"# comment\n\nSET ISO8859-2\n").as_deref(),
        Some(b"ISO8859-2".as_slice())
    );
    assert_eq!(
        detect_aff_encoding(b"\xEF\xBB\xBFset UTF-8\r\n").as_deref(),
        Some(b"UTF-8".as_slice())
    );
    assert_eq!(detect_aff_encoding(b"TRY abcdef\n"), None);
}

#[test]
fn rejects_unknown_dictionary_encoding() {
    let err = HunspellDictionary::from_bytes("ru", "ru_RU", b"SET KOI8-R\n", b"1\ntest\n")
        .expect_err("KOI8-R must be rejected");
    assert!(matches!(err, HunspellError::UnsupportedEncoding(ref enc) if enc == "KOI8-R"));
}

#[test]
fn polish_iso8859_2_dictionary_checks_inflections_and_suggests_corrections() {
    let (aff, dic) = tiny_polish_iso8859_2_files();
    let backend = HunspellBackend::from_bytes("pl_PL", "pl_PL", &aff, &dic)
        .expect("compile ISO8859-2 Polish dictionary");

    let mut checker = SpellChecker::new();
    checker.set_backends(vec![Box::new(backend)]);

    for valid in [
        "komputer",
        "komputerze",
        "komputery",
        "pomoc",
        "pomocą",
        "wydatek",
        "Wydatki",
        "dzisiejszy",
        "dzisiejszego",
        "Konspekt",
        "błąd",
        "błędu",
        "zażółć",
    ] {
        assert!(
            checker.is_correct(valid),
            "expected '{valid}' to be accepted by Polish ISO8859-2 dictionary"
        );
    }

    assert!(!checker.is_correct("bląd"));
    assert!(
        checker.suggestions("bląd", 5).iter().any(|s| s == "błąd"),
        "expected 'błąd' in suggestions for 'bląd'"
    );

    assert!(!checker.is_correct("zażułć"));
    assert!(
        checker
            .suggestions("zażułć", 5)
            .iter()
            .any(|s| s == "zażółć"),
        "expected 'zażółć' in suggestions for 'zażułć'"
    );
}

#[test]
fn discovers_ranks_and_loads_hunspell_dictionaries_including_libreoffice_layout() {
    let root = temp_dir("discover");
    let primary = root.join("primary");
    let secondary = root.join("secondary");
    let lo_ext = root.join("libreoffice").join("extensions");
    let lo_pl = lo_ext.join("dict-pl");
    fs::create_dir_all(&primary).unwrap();
    fs::create_dir_all(&secondary).unwrap();
    fs::create_dir_all(&lo_pl).unwrap();

    // Secondary has en_GB; primary has en_US (higher rank) and an unsupported KOI8-R dict.
    fs::write(secondary.join("en_GB.aff"), b"SET UTF-8\n").unwrap();
    fs::write(secondary.join("en_GB.dic"), b"1\ncolour\n").unwrap();
    fs::write(primary.join("en_US.aff"), b"SET UTF-8\n").unwrap();
    fs::write(primary.join("en_US.dic"), b"1\ncolor\n").unwrap();
    // Unpaired .aff without .dic is ignored.
    fs::write(primary.join("de_DE.aff"), b"SET UTF-8\n").unwrap();
    // Unsupported encoding is ignored.
    fs::write(primary.join("ru_RU.aff"), b"SET KOI8-R\n").unwrap();
    fs::write(primary.join("ru_RU.dic"), b"1\nword\n").unwrap();

    // LibreOffice extension folder holds the ISO8859-2 Polish dictionary.
    let (pl_aff, pl_dic) = tiny_polish_iso8859_2_files();
    fs::write(lo_pl.join("pl_PL.aff"), &pl_aff).unwrap();
    fs::write(lo_pl.join("pl_PL.dic"), &pl_dic).unwrap();

    let lo_dirs = expand_libreoffice_extension_dirs(&lo_ext);
    assert_eq!(lo_dirs, vec![lo_pl.clone()]);

    let search_dirs = dictionary_dirs(
        &format!("{}:{}", secondary.display(), primary.display()),
        ':',
        None,
        &lo_dirs,
        &[],
        &[],
    );
    let found = find_dictionaries(&search_dirs);
    let summary: Vec<(&str, &str)> = found
        .iter()
        .map(|d| (d.language.as_str(), d.name.as_str()))
        .collect();
    assert_eq!(summary, vec![("en", "en_US"), ("pl", "pl_PL")]);

    // Load the discovered Polish dictionary directly from disk and verify checking.
    let pl_meta = found.iter().find(|d| d.language == "pl").unwrap();
    let pl_backend = HunspellBackend::from_paths(
        &pl_meta.language,
        &pl_meta.name,
        &pl_meta.aff_path,
        &pl_meta.dic_path,
    )
    .expect("load discovered pl_PL dictionary");
    let mut checker = SpellChecker::new();
    checker.set_backends(vec![Box::new(pl_backend)]);
    assert!(checker.is_correct("komputerze"));
    assert!(checker.is_correct("pomocą"));
    assert!(!checker.is_correct("bląd"));

    let _ = fs::remove_dir_all(&root);
}
