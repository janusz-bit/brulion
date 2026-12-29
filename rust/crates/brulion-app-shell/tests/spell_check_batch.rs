//! Fail-first integration tests for batched spellcheck (`spell.checkBatch`) and cached
//! `SpellState::personal_words` invalidation across page/tag rename, personal dictionary edits,
//! vault switches, App Lock, and encrypted note locks.

use std::path::Path;
use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig, UiLanguage};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

struct TempDictDir(std::path::PathBuf);

impl TempDictDir {
    fn new(label: &str) -> Self {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "brulion-spell-batch-{label}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create dictionary dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDictDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_test_dictionaries(dir: &Path) {
    // Pure UTF-8 Polish + English test dictionaries so `zażółć`, `gęślą`, `jaźń`, `hello`,
    // `world` are known and `błedne`, `ąćęłńóśźż`, `wrold` are unknown.
    let pl_aff = "SET UTF-8\nTRY aąbcćdeęfghijklłmnńoópqrsśtuvwxyzźż\n";
    let pl_dic = "5\nzażółć\ngęślą\njaźń\nnotatka\nżółw\n";
    std::fs::write(dir.join("pl_PL.aff"), pl_aff).expect("write pl_PL.aff");
    std::fs::write(dir.join("pl_PL.dic"), pl_dic).expect("write pl_PL.dic");

    let en_aff = "SET UTF-8\nTRY esianrtolcdugmphbyfvkwz\n";
    let en_dic = "3\nhello\nworld\nnote\n";
    std::fs::write(dir.join("en_US.aff"), en_aff).expect("write en_US.aff");
    std::fs::write(dir.join("en_US.dic"), en_dic).expect("write en_US.dic");
}

fn write_mem_file(fs: &MemFs, path: &str, content: &str) {
    if let Some((parent, _)) = path.rsplit_once('/')
        && !parent.is_empty()
    {
        fs.mkdir_p(parent);
    }
    fs.write_file(path, content.as_bytes(), None);
}

fn make_shell_with_dicts(
    fs: &MemFs,
    dict_dir: &Path,
    vault_path: &str,
    files: &[(&str, &str)],
) -> AppShell {
    fs.mkdir_p(vault_path);
    for (rel, content) in files {
        write_mem_file(fs, &format!("{vault_path}/{rel}"), content);
    }
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 29).at(12, 0, 0, 0),
        1_798_545_600_000,
    ));
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            time_zone: TimeZone::UTC,
            vault_path: Some(vault_path.to_owned()),
            spell_dictionary_dirs: vec![dict_dir.to_string_lossy().into_owned()],
            spell_enabled: Some(true),
            spell_languages: Some(vec!["pl".to_owned(), "en".to_owned()]),
            ..ShellConfig::default()
        },
    );
    shell
        .handle_rpc("vault.open", json!({ "path": vault_path }))
        .expect("vault.open");
    shell
}

fn js_slice(s: &str, from: usize, to: usize) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    String::from_utf16(&units[from..to]).expect("valid UTF-16 slice")
}

#[test]
fn spell_check_batch_checks_multiple_texts_with_polish_diacritics_and_utf16_ranges() {
    let dicts = TempDictDir::new("utf16");
    write_test_dictionaries(dicts.path());
    let fs = MemFs::new();
    let mut shell = make_shell_with_dicts(
        &fs,
        dicts.path(),
        "/vault-a",
        &[("Notatka.md", "# Notatka\n\n- zażółć gęślą jaźń\n")],
    );

    let texts = vec![
        "zażółć gęślą jaźń".to_owned(),
        "🦆 zażółć błedne ąćęłńóśźż".to_owned(),
        "   ".to_owned(),
        "hello wrold\nżółw błedne".to_owned(),
    ];

    let batch = shell
        .handle_rpc(
            "spell.checkBatch",
            json!({ "texts": texts, "languages": ["pl", "en"] }),
        )
        .expect("spell.checkBatch succeeds");

    assert_eq!(batch["enabled"], Value::Bool(true));
    let results = batch["results"].as_array().expect("results array");
    assert_eq!(results.len(), 4);

    // Entry 0: all known Polish words.
    assert_eq!(results[0].as_array().unwrap().len(), 0);

    // Entry 1: emoji surrogate pair (2 UTF-16 code units) before Polish diacritics.
    let m1 = results[1].as_array().unwrap();
    assert_eq!(m1.len(), 2);
    for (mark, expected_word) in m1.iter().zip(["błedne", "ąćęłńóśźż"]) {
        let from = mark["from"].as_u64().unwrap() as usize;
        let to = mark["to"].as_u64().unwrap() as usize;
        assert_eq!(mark["word"].as_str().unwrap(), expected_word);
        assert_eq!(js_slice(&texts[1], from, to), expected_word);
    }

    // Entry 2: blank string yields zero marks.
    assert_eq!(results[2].as_array().unwrap().len(), 0);

    // Entry 3: multiline UTF-16 offsets match `spell.check` identically.
    let single = shell
        .handle_rpc(
            "spell.check",
            json!({ "text": texts[3], "languages": ["pl", "en"] }),
        )
        .expect("spell.check");
    assert_eq!(results[3], single["marks"]);

    // Empty batch succeeds cleanly with empty results.
    let empty = shell
        .handle_rpc("spell.checkBatch", json!({ "texts": [] }))
        .expect("empty spell.checkBatch");
    assert_eq!(empty["results"].as_array().unwrap().len(), 0);
}

#[test]
fn spell_check_batch_rejects_oversized_batch_and_byte_budget() {
    let dicts = TempDictDir::new("bounds");
    write_test_dictionaries(dicts.path());
    let fs = MemFs::new();
    let mut shell =
        make_shell_with_dicts(&fs, dicts.path(), "/vault-b", &[("Note.md", "- hello\n")]);

    let too_many: Vec<String> = (0..300).map(|i| format!("hello {i}")).collect();
    let err = shell
        .handle_rpc("spell.checkBatch", json!({ "texts": too_many }))
        .expect_err("oversized batch item count must fail");
    assert_eq!(err.code, "invalid_params");

    let huge = "a".repeat(600 * 1024);
    let err_bytes = shell
        .handle_rpc("spell.checkBatch", json!({ "texts": [huge] }))
        .expect_err("oversized batch byte size must fail");
    assert_eq!(err_bytes.code, "invalid_params");
}

#[test]
fn spell_check_batch_invalidates_personal_words_on_page_tag_rename_dict_vault_and_lock() {
    let dicts = TempDictDir::new("invalidation");
    write_test_dictionaries(dicts.path());
    let fs = MemFs::new();
    let mut shell = make_shell_with_dicts(
        &fs,
        dicts.path(),
        "/vault-one",
        &[
            (
                "Zażółćalfa.md",
                "# Zażółćalfa\n\n- wpis z tagiem #gęślątag\n",
            ),
            ("Inna.md", "# Inna\n\n- hello\n"),
        ],
    );

    // 1. Page title `Zażółćalfa` and tag `gęślątag` are valid notebook vocabulary.
    let res1 = shell
        .handle_rpc(
            "spell.checkBatch",
            json!({ "texts": ["Zażółćalfa gęślątag nieznane"] }),
        )
        .expect("initial batch");
    let words1: Vec<&str> = res1["results"][0]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["word"].as_str().unwrap())
        .collect();
    assert_eq!(words1, vec!["nieznane"]);

    // 2. Rename page: old title `Zażółćalfa` becomes misspelled, new title `Źdźbłobeta` becomes valid.
    shell
        .handle_rpc(
            "page.rename",
            json!({ "pageId": "Zażółćalfa.md", "title": "Źdźbłobeta" }),
        )
        .expect("page.rename");
    let res2 = shell
        .handle_rpc(
            "spell.checkBatch",
            json!({ "texts": ["Zażółćalfa Źdźbłobeta gęślątag"] }),
        )
        .expect("after page.rename");
    let words2: Vec<&str> = res2["results"][0]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["word"].as_str().unwrap())
        .collect();
    assert_eq!(words2, vec!["Zażółćalfa"]);

    // 3. Rename tag: old tag `gęślątag` becomes misspelled, new tag `jaźńtag` becomes valid.
    shell
        .handle_rpc(
            "tags.rename",
            json!({ "oldTag": "gęślątag", "newTag": "jaźńtag" }),
        )
        .expect("tags.rename");
    let res3 = shell
        .handle_rpc("spell.checkBatch", json!({ "texts": ["gęślątag jaźńtag"] }))
        .expect("after tags.rename");
    let words3: Vec<&str> = res3["results"][0]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["word"].as_str().unwrap())
        .collect();
    assert_eq!(words3, vec!["gęślątag"]);

    // 4. Personal dictionary edit (`spell.addWord` and `spell.setConfig`) invalidates cache.
    shell
        .handle_rpc("spell.addWord", json!({ "word": "słownikowe" }))
        .expect("spell.addWord");
    let res4 = shell
        .handle_rpc("spell.checkBatch", json!({ "texts": ["słownikowe"] }))
        .expect("after addWord");
    assert!(res4["results"][0].as_array().unwrap().is_empty());

    shell
        .handle_rpc("spell.setConfig", json!({ "dictionaryWords": [] }))
        .expect("spell.setConfig clear");
    let res4b = shell
        .handle_rpc("spell.checkBatch", json!({ "texts": ["słownikowe"] }))
        .expect("after setConfig clear");
    assert_eq!(res4b["results"][0].as_array().unwrap().len(), 1);

    // 5. Vault switch drops Vault One's titles/tags completely.
    fs.mkdir_p("/vault-two");
    write_mem_file(&fs, "/vault-two/Drugi.md", "# Drugi\n\n- hello\n");
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault-two" }))
        .expect("vault.open vault-two");
    let res5 = shell
        .handle_rpc(
            "spell.checkBatch",
            json!({ "texts": ["Źdźbłobeta jaźńtag Drugi"] }),
        )
        .expect("after vault switch");
    let words5: Vec<&str> = res5["results"][0]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["word"].as_str().unwrap())
        .collect();
    assert_eq!(words5, vec!["Źdźbłobeta", "jaźńtag"]);

    // 6. Encrypted note lock clears session-ignored words and cached personal vocabulary.
    shell
        .handle_rpc("spell.ignoreWord", json!({ "word": "sekretnywyraz" }))
        .expect("spell.ignoreWord");
    let before_enc_lock = shell
        .handle_rpc("spell.checkBatch", json!({ "texts": ["sekretnywyraz"] }))
        .expect("before encryption.lockNote");
    assert!(before_enc_lock["results"][0].as_array().unwrap().is_empty());

    shell
        .handle_rpc("encryption.lockNote", json!({}))
        .expect("encryption.lockNote");
    let after_enc_lock = shell
        .handle_rpc("spell.checkBatch", json!({ "texts": ["sekretnywyraz"] }))
        .expect("after encryption.lockNote");
    assert_eq!(
        after_enc_lock["results"][0].as_array().unwrap().len(),
        1,
        "session-ignored word from before encryption lock must not leak after lock"
    );

    // 7. App Lock refuses `spell.checkBatch` with `locked` error.
    shell
        .handle_rpc(
            "lock.configure",
            json!({ "enabled": true, "passphrase": "1234", "idleMinutes": 5 }),
        )
        .expect("lock.configure");
    shell.handle_rpc("lock.lock", json!({})).expect("lock.lock");
    let locked_err = shell
        .handle_rpc("spell.checkBatch", json!({ "texts": ["hello"] }))
        .expect_err("spell.checkBatch must be refused while locked");
    assert_eq!(locked_err.code, "locked");
}
