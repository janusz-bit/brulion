//! The desktop packages' own dictionaries (`src-tauri/resources/dictionaries/`): found in every
//! layout a package gives Tauri's resource directory — also under folders named with Polish
//! letters —, ranked against the machine's copies, and the real `en_US`, `pl_PL` and `de_DE`
//! files load and check words.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_spell::{
    BUNDLED_DICTIONARY_FOLDER, HunspellBackend, SpellChecker, SpellDictionary,
    bundled_dictionary_dirs, dictionary_dirs, encode_dictionary_text, find_dictionaries,
};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// A new empty folder whose path holds Polish letters, as a user's folder may.
fn temp_dir(label: &str) -> PathBuf {
    let n = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "brulion-spell-{label}-ąćęłńóśźż-{}-{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// Small `en_US`, `pl_PL` (ISO8859-2, as the real one) and `de_DE` (ISO8859-1) dictionaries in
/// `dir`.
fn write_tiny_dictionaries(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("en_US.aff"), "SET UTF-8\n").unwrap();
    fs::write(dir.join("en_US.dic"), "2\ncolor\nreceive\n").unwrap();
    let pl_aff = encode_dictionary_text("SET ISO8859-2\n", b"ISO8859-2").unwrap();
    let pl_dic = encode_dictionary_text("3\nzażółć\ngęślą\njaźń\n", b"ISO8859-2").unwrap();
    fs::write(dir.join("pl_PL.aff"), pl_aff).unwrap();
    fs::write(dir.join("pl_PL.dic"), pl_dic).unwrap();
    let de_aff = encode_dictionary_text("SET ISO8859-1\n", b"ISO8859-1").unwrap();
    let de_dic = encode_dictionary_text("2\nStraße\nGrüße\n", b"ISO8859-1").unwrap();
    fs::write(dir.join("de_DE.aff"), de_aff).unwrap();
    fs::write(dir.join("de_DE.dic"), de_dic).unwrap();
}

fn names(found: &[SpellDictionary]) -> Vec<(&str, &str)> {
    found
        .iter()
        .map(|d| (d.language.as_str(), d.name.as_str()))
        .collect()
}

fn checker_for(dict: &SpellDictionary) -> SpellChecker {
    let backend =
        HunspellBackend::from_paths(&dict.language, &dict.name, &dict.aff_path, &dict.dic_path)
            .unwrap_or_else(|e| panic!("load {}: {e}", dict.aff_path.display()));
    let mut checker = SpellChecker::new();
    checker.set_backends(vec![Box::new(backend)]);
    checker
}

fn dictionary<'a>(found: &'a [SpellDictionary], language: &str) -> &'a SpellDictionary {
    found
        .iter()
        .find(|d| d.language == language)
        .unwrap_or_else(|| panic!("no {language} dictionary in {:?}", names(found)))
}

/// Each package layout: where the executable is (relative to the install root) and where the
/// package puts the dictionaries.
const LAYOUTS: &[(&str, &str, &str)] = &[
    (
        "Windows installer, portable zip, cargo build: next to the executable",
        "Brulion",
        "Brulion/dictionaries",
    ),
    (
        "portable layout: resources/ beside the executable",
        "Brulion",
        "Brulion/resources/dictionaries",
    ),
    (
        "macOS application bundle",
        "Brulion.app/Contents/MacOS",
        "Brulion.app/Contents/Resources/dictionaries",
    ),
    (
        "Linux .deb/.rpm/AppImage and Nix: <prefix>/lib/<productName>",
        "usr/bin",
        "usr/lib/Brulion/dictionaries",
    ),
    (
        "distribution package: <prefix>/share/brulion",
        "usr/bin",
        "usr/share/brulion/dictionaries",
    ),
];

#[test]
fn finds_bundled_dictionaries_in_every_package_layout_under_polish_folder_names() {
    for (what, exe_dir, dict_dir) in LAYOUTS {
        let root = temp_dir("layout").join("Programy użytkownika ąćęłńóśźż");
        let app_dir = root.join(exe_dir);
        let dict_dir = root.join(dict_dir);
        fs::create_dir_all(&app_dir).unwrap();
        write_tiny_dictionaries(&dict_dir);

        let found = find_dictionaries(&bundled_dictionary_dirs(&app_dir));
        assert_eq!(
            names(&found),
            vec![("de", "de_DE"), ("en", "en_US"), ("pl", "pl_PL")],
            "{what}"
        );
        for dict in &found {
            assert_eq!(
                dict.aff_path
                    .parent()
                    .map(fs::canonicalize)
                    .unwrap()
                    .unwrap(),
                fs::canonicalize(&dict_dir).unwrap(),
                "{what}: {} from the package's folder",
                dict.name
            );
        }
        // Whole app search list too (no DICPATH, no system folders).
        let all = find_dictionaries(&dictionary_dirs("", ':', Some(&app_dir), &[], &[], &[]));
        assert_eq!(names(&all), names(&found), "{what}");

        // The 8-bit dictionaries read from a path with Polish letters check Polish and German.
        let mut pl = checker_for(dictionary(&found, "pl"));
        assert!(pl.is_correct("zażółć"), "{what}");
        assert!(pl.is_correct("jaźń"), "{what}");
        assert!(!pl.is_correct("zażułć"), "{what}");
        let mut de = checker_for(dictionary(&found, "de"));
        assert!(de.is_correct("Grüße"), "{what}");
        assert!(!de.is_correct("Grüsse"), "{what}");

        let _ = fs::remove_dir_all(root.parent().unwrap());
    }
}

#[test]
fn bundled_folders_are_listed_most_specific_first() {
    let app_dir = Path::new("/opt/Zażółć gęślą jaźń/bin");
    let expected: Vec<PathBuf> = [
        "/opt/Zażółć gęślą jaźń/bin/dictionaries",
        "/opt/Zażółć gęślą jaźń/bin/resources/dictionaries",
        "/opt/Zażółć gęślą jaźń/Resources/dictionaries",
        "/opt/Zażółć gęślą jaźń/lib/Brulion/dictionaries",
        "/opt/Zażółć gęślą jaźń/lib/brulion/dictionaries",
        "/opt/Zażółć gęślą jaźń/share/brulion/dictionaries",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    assert_eq!(bundled_dictionary_dirs(app_dir), expected);
    assert!(bundled_dictionary_dirs(Path::new("")).is_empty());
    // A root has no parent: only the folders below it.
    let root = bundled_dictionary_dirs(Path::new("/"));
    assert_eq!(
        root,
        vec![
            PathBuf::from("/").join(BUNDLED_DICTIONARY_FOLDER),
            PathBuf::from("/resources").join(BUNDLED_DICTIONARY_FOLDER),
        ]
    );
}

#[test]
fn bundled_dictionaries_win_over_the_machines_and_lose_to_the_users_own_folders() {
    let root = temp_dir("rank");
    let app_dir = root.join("usr").join("bin");
    fs::create_dir_all(&app_dir).unwrap();
    let bundled = root
        .join("usr")
        .join("lib")
        .join("Brulion")
        .join("dictionaries");
    write_tiny_dictionaries(&bundled);
    let system = root.join("system-hunspell");
    write_tiny_dictionaries(&system);
    let xdg_data = root.join("xdg-data");
    write_tiny_dictionaries(&xdg_data.join("hunspell"));
    let users = root.join("Moje słowniki");
    write_tiny_dictionaries(&users);
    let dicpath = root.join("dicpath");
    fs::create_dir_all(&dicpath).unwrap();
    fs::write(dicpath.join("en_US.aff"), "SET UTF-8\n").unwrap();
    fs::write(dicpath.join("en_US.dic"), "1\ncolour\n").unwrap();

    let folder_of = |found: &[SpellDictionary], lang: &str| {
        dictionary(found, lang)
            .aff_path
            .parent()
            .unwrap()
            .to_path_buf()
    };

    // The machine's copies (XDG data dirs, system folders) lose to the package's.
    let dirs = dictionary_dirs(
        "",
        ':',
        Some(&app_dir),
        &[],
        std::slice::from_ref(&xdg_data),
        std::slice::from_ref(&system),
    );
    let found = find_dictionaries(&dirs);
    for lang in ["de", "en", "pl"] {
        assert_eq!(folder_of(&found, lang), bundled, "{lang}");
    }

    // BRULION_SPELL_DICTIONARY_DIRS and DICPATH are the user's choice: they win.
    let dirs = dictionary_dirs(
        &dicpath.to_string_lossy(),
        ':',
        Some(&app_dir),
        std::slice::from_ref(&users),
        std::slice::from_ref(&xdg_data),
        std::slice::from_ref(&system),
    );
    let found = find_dictionaries(&dirs);
    assert_eq!(folder_of(&found, "en"), dicpath);
    assert_eq!(folder_of(&found, "pl"), users);
    assert_eq!(folder_of(&found, "de"), users);

    let _ = fs::remove_dir_all(&root);
}

/// `src-tauri/resources/dictionaries/`, which `src-tauri/tauri.conf.json` bundles.
fn shipped_dictionaries_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src-tauri/resources")
        .join(BUNDLED_DICTIONARY_FOLDER)
}

#[test]
fn the_shipped_dictionaries_load_and_check_english_polish_and_german() {
    let dir = shipped_dictionaries_dir();
    let found = find_dictionaries(std::slice::from_ref(&dir));
    assert_eq!(
        names(&found),
        vec![("de", "de_DE"), ("en", "en_US"), ("pl", "pl_PL")],
        "the dictionaries in {}",
        dir.display()
    );
    // Their licences travel with them (igerman98 asks for both GPL texts).
    for notice in [
        "README.md",
        "README_en_US.txt",
        "README_pl_PL.txt",
        "README_de_DE.txt",
        "Copyright_de_DE.txt",
        "COPYING_GPLv2",
        "COPYING_GPLv3",
    ] {
        assert!(
            dir.join(notice).is_file(),
            "{notice} next to the dictionaries"
        );
    }

    let mut en = checker_for(dictionary(&found, "en"));
    for word in ["receive", "color", "spelling", "dictionaries", "can't"] {
        assert!(en.is_correct(word), "en_US: {word}");
    }
    for word in ["recieve", "dictionarys", "speling"] {
        assert!(!en.is_correct(word), "en_US: {word} is a misspelling");
    }

    let mut pl = checker_for(dictionary(&found, "pl"));
    for word in [
        "zażółć",
        "gęślą",
        "jaźń",
        "źdźbło",
        "pszczółka",
        "Łódź",
        "komputerze",
    ] {
        assert!(pl.is_correct(word), "pl_PL: {word}");
    }
    for word in ["zażułć", "pszczułka", "błendny"] {
        assert!(!pl.is_correct(word), "pl_PL: {word} is a misspelling");
    }
    assert!(
        pl.suggestions("zażułć", 5).iter().any(|s| s == "zażółć"),
        "pl_PL suggests zażółć for zażułć"
    );

    let mut de = checker_for(dictionary(&found, "de"));
    for word in ["Grüße", "Straße", "übermäßig", "schön", "Schmetterling"] {
        assert!(de.is_correct(word), "de_DE: {word}");
    }
    for word in ["Fahrrrad", "Schmetterlinng"] {
        assert!(!de.is_correct(word), "de_DE: {word} is a misspelling");
    }
}
