//! The shell keeps `tr!`'s translator in the interface's language (docs/RUST.md R12): a shell
//! sets `brulion_tr::set_translator(brulion_tr::catalog_translator(language))` when it starts,
//! when its settings are restored, when `settings.set` changes the language, and again on
//! `app.bootstrap` and whenever a notebook is opened, switched or reloaded — so the texts Rust
//! makes outside the shell's own tables (the Todoist import's warnings and errors, which the
//! built-in catalog translates) follow the language live, on every thread.
//!
//! The translator is one for the process and these tests look at the process's own (as the
//! import's worker threads do), so they take turns: every test of this binary holds [`SERIAL`].

use std::sync::{Arc, Mutex, MutexGuard};

use brulion_app_shell::{
    AppSettingsSnapshot, AppShell, BootstrapResult, PlatformKind, ShellConfig, UiLanguage,
    VaultStatus,
};
use brulion_host::testing::FixedClock;
use brulion_tr::tr;
use brulion_vault::MemFs;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

static SERIAL: Mutex<()> = Mutex::new(());

/// The process's translator for one test at a time, left unset before and after it.
struct Turn {
    _serial: MutexGuard<'static, ()>,
}

fn turn() -> Turn {
    let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    brulion_tr::set_translator(None);
    Turn { _serial: serial }
}

impl Drop for Turn {
    fn drop(&mut self) {
        brulion_tr::set_translator(None);
    }
}

/// A Todoist import warning, a Todoist error with an argument and a progress label: three texts
/// of `brulion-cloudimport/src/todoist.rs`, as its `tr!` calls give them right now.
fn todoist_texts() -> [String; 3] {
    [
        tr!(
            "CloudMessages",
            "Todoist's completed tasks could not be downloaded: only the active tasks were imported."
        ),
        tr!(
            "CloudMessages",
            "%1 sent an answer Brulion does not understand.",
            "Todoist"
        ),
        tr!("CloudMessages", "Todoist's completed tasks"),
    ]
}

fn expected(language: UiLanguage) -> [&'static str; 3] {
    match language {
        UiLanguage::Pl => [
            "Nie udało się pobrać ukończonych zadań z Todoist: zaimportowano tylko aktywne zadania.",
            "Brulion nie rozumie odpowiedzi, którą przysłał serwis Todoist.",
            "Ukończone zadania z Todoist",
        ],
        UiLanguage::De => [
            "Die erledigten Aufgaben aus Todoist ließen sich nicht herunterladen: Nur die aktiven Aufgaben wurden importiert.",
            "Todoist hat eine Antwort gesendet, die Brulion nicht versteht.",
            "Erledigte Aufgaben aus Todoist",
        ],
        UiLanguage::En => [
            "Todoist's completed tasks could not be downloaded: only the active tasks were imported.",
            "Todoist sent an answer Brulion does not understand.",
            "Todoist's completed tasks",
        ],
    }
}

#[track_caller]
fn assert_texts_in(language: UiLanguage, when: &str) {
    assert_eq!(todoist_texts(), expected(language), "{when}");
    // The import downloads on a worker thread: the language is the process's, not a thread's.
    let on_a_worker = std::thread::spawn(todoist_texts)
        .join()
        .expect("the worker thread");
    assert_eq!(on_a_worker, expected(language), "{when}, on another thread");
}

const ALL: [UiLanguage; 3] = [UiLanguage::Pl, UiLanguage::De, UiLanguage::En];

fn code(language: UiLanguage) -> &'static str {
    match language {
        UiLanguage::Pl => "pl",
        UiLanguage::De => "de",
        UiLanguage::En => "en",
    }
}

/// A file system with two notebooks: `/vault` (Polish text) and `/drugi`.
fn two_notebooks() -> MemFs {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Zażółć.md", "- Zażółć gęślą jaźń\n".as_bytes(), None);
    fs.mkdir_p("/drugi");
    fs.write_file("/drugi/Über.md", "- Größe\n".as_bytes(), None);
    fs
}

fn shell_on(fs: &MemFs, language: UiLanguage, vault_path: Option<&str>) -> AppShell {
    let clock = Arc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 14).at(10, 30, 0, 0),
        1_797_244_200_000,
    ));
    AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language,
            vault_path: vault_path.map(str::to_owned),
            lock_enabled: false,
            ..ShellConfig::default()
        },
    )
}

fn call<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let value = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"));
    serde_json::from_value(value).unwrap_or_else(|e| panic!("{method}: unexpected result: {e}"))
}

fn set_language(shell: &mut AppShell, language: &str) -> AppSettingsSnapshot {
    call(
        shell,
        "settings.set",
        json!({ "patch": { "language": language } }),
    )
}

#[test]
fn without_a_shell_the_texts_are_english() {
    let _turn = turn();
    assert_texts_in(UiLanguage::En, "no shell yet");
}

#[test]
fn a_shell_starts_with_its_language() {
    let _turn = turn();
    let fs = two_notebooks();
    for language in ALL {
        // With a notebook to open at once, and with none.
        for vault in [Some("/vault"), None] {
            brulion_tr::set_translator(None);
            let _shell = shell_on(&fs, language, vault);
            assert_texts_in(language, &format!("started in {language:?} with {vault:?}"));
        }
    }
    // The shell started last decides — an English one too: it leaves nothing of the one before.
    let _german = shell_on(&fs, UiLanguage::De, None);
    let _polish = shell_on(&fs, UiLanguage::Pl, None);
    assert_texts_in(UiLanguage::Pl, "the Polish shell started last");
    let _english = shell_on(&fs, UiLanguage::En, None);
    assert_texts_in(UiLanguage::En, "the English shell started last");
}

#[test]
fn settings_set_changes_the_language_live() {
    let _turn = turn();
    let fs = two_notebooks();
    let mut shell = shell_on(&fs, UiLanguage::En, Some("/vault"));
    assert_texts_in(UiLanguage::En, "started in English");

    // Every language from every other one, and each one again while it is set.
    for from in ALL {
        for to in ALL {
            set_language(&mut shell, code(from));
            assert_texts_in(from, &format!("set to {from:?}"));
            let settings = set_language(&mut shell, code(to));
            assert_eq!(settings.language, to);
            assert_texts_in(to, &format!("set to {to:?} after {from:?}"));
        }
    }

    // A patch of something else keeps the language.
    set_language(&mut shell, "pl");
    let settings: AppSettingsSnapshot = call(
        &mut shell,
        "settings.set",
        json!({ "patch": { "dark": false } }),
    );
    assert_eq!(settings.language, UiLanguage::Pl);
    assert_texts_in(UiLanguage::Pl, "after a patch without a language");
}

#[test]
fn a_refused_language_changes_nothing() {
    let _turn = turn();
    let fs = two_notebooks();
    let mut shell = shell_on(&fs, UiLanguage::De, Some("/vault"));
    for patch in [
        json!({ "patch": { "language": "fr" } }),
        json!({ "patch": { "language": "PL" } }),
        json!({ "patch": { "language": "" } }),
        json!({ "patch": { "language": 7 } }),
        json!({ "patch": { "language": "żółw" } }),
    ] {
        shell
            .handle_rpc("settings.set", patch.clone())
            .expect_err("no such language");
        assert_texts_in(UiLanguage::De, &format!("after the refused {patch}"));
    }
    let settings: AppSettingsSnapshot = call(&mut shell, "settings.get", json!({}));
    assert_eq!(settings.language, UiLanguage::De);
}

#[test]
fn restored_settings_bring_their_language() {
    let _turn = turn();
    let fs = two_notebooks();
    // What a host does on start-up: a shell in the default language, then the saved settings.
    let mut shell = shell_on(&fs, UiLanguage::Pl, Some("/vault"));
    assert_texts_in(UiLanguage::Pl, "before the settings are restored");
    for language in [UiLanguage::De, UiLanguage::En, UiLanguage::Pl] {
        shell
            .restore_settings_snapshot(AppSettingsSnapshot {
                language,
                ..AppSettingsSnapshot::default()
            })
            .unwrap();
        assert_texts_in(language, &format!("restored settings in {language:?}"));
        let settings: AppSettingsSnapshot = call(&mut shell, "settings.get", json!({}));
        assert_eq!(settings.language, language);
    }
}

#[test]
fn bootstrap_and_every_notebook_change_set_the_language_again() {
    let _turn = turn();
    let fs = two_notebooks();
    for language in ALL {
        let mut shell = shell_on(&fs, language, Some("/vault"));

        // The page loads (again): `app.bootstrap`.
        brulion_tr::set_translator(None);
        let boot: BootstrapResult = call(&mut shell, "app.bootstrap", json!({}));
        assert_eq!(boot.language, language);
        assert_texts_in(language, &format!("{language:?}: after app.bootstrap"));

        // Another notebook is opened.
        brulion_tr::set_translator(brulion_tr::catalog_translator("de"));
        let status: VaultStatus = call(&mut shell, "vault.open", json!({ "path": "/drugi" }));
        assert!(status.open);
        assert_eq!(status.path, "/drugi");
        assert_texts_in(language, &format!("{language:?}: after a notebook switch"));

        // The same notebook is loaded again (a sync or another program changed its files).
        brulion_tr::set_translator(brulion_tr::catalog_translator("pl"));
        fs.write_file("/drugi/Nowa.md", "- Źdźbło\n".as_bytes(), None);
        shell.open_vault("/drugi").expect("the reload");
        assert_texts_in(language, &format!("{language:?}: after a reload"));

        // A new notebook is created.
        brulion_tr::set_translator(None);
        let status: VaultStatus = call(
            &mut shell,
            "vault.create",
            json!({ "name": "Trzeci", "path": "/trzeci" }),
        );
        assert!(status.open);
        assert_texts_in(language, &format!("{language:?}: after vault.create"));

        // The documentation in another language is a notebook like any other: the interface,
        // and with it `tr!`, keeps its own.
        let docs_language = if language == UiLanguage::De {
            "pl"
        } else {
            "de"
        };
        brulion_tr::set_translator(None);
        shell
            .handle_rpc("vault.openDocs", json!({ "language": docs_language }))
            .expect("the documentation opens");
        assert_texts_in(
            language,
            &format!("{language:?}: in the {docs_language} documentation"),
        );
    }
}
