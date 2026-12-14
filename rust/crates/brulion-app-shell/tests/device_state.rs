//! One device state folder for the app and `brulion-cli` (docs/TAURI.md "Device state"), over
//! `MemFs`: a host that names its data folder keeps a notebook's version history, local store,
//! App Lock file and index cache in `<app data>/vaults/<vault id>` — the folder
//! `brulion_notebook::device_state_path` gives `brulion-cli` —, so a version saved by one is
//! listed by the other and both read one `index-cache.bin`; what an earlier version of the app
//! left in the notebook's own `.brulion/state` is moved there without replacing anything; and
//! a host without a data folder (the browser build) keeps the state in the notebook as before.
//!
//! `brulion-cli` is here its session of a notebook (`brulion_notebook::Notebook`, opened as
//! `brulion-cli`'s `Context::open_notebook` opens it): this crate cannot run the binary. The
//! binary's side is `rust/crates/brulion-cli/tests/commands.rs`.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, DeviceStateConfig, HistoryListResult, HistoryReadResult, INDEX_CACHE_FILE,
    IndexCacheConfig, LockStatus, LockUnlockResult, PlatformKind, ShellConfig, UiLanguage,
    VaultDeleteResult,
};
use brulion_host::testing::FixedClock;
use brulion_notebook::{Notebook, NotebookOptions, WriteOptions, device_state_path};
use brulion_vault::{MemFs, Vault, VaultClock, VaultFs};
use jiff::tz::TimeZone;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const VAULT: &str = "/notatki/Zeszyt żółwia";
/// Where the notebook itself held the state up to version 0.48.
const OLD_STATE: &str = "/notatki/Zeszyt żółwia/.brulion/state";
/// The app's data folder as `brulion-cli` computes it on Linux.
const APP_DATA: &str = "/home/ala/.local/share/Brulion/Brulion";
/// 2026-12-14 08:00 UTC, 09:00 in Warsaw.
const NOW_MS: i64 = 1_797_163_200_000;
/// Every Markdown note of the test notebook.
const NOTES: usize = 12;

fn zone() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("the bundled zones")
}

/// The command line's clock: a minute after the app's, in the zone given.
#[derive(Debug)]
struct CliClock(TimeZone);

impl VaultClock for CliClock {
    fn now_ms(&self) -> i64 {
        NOW_MS + 60_000
    }

    fn time_zone(&self) -> TimeZone {
        self.0.clone()
    }
}

fn notebook() -> MemFs {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    fs.write_file(
        &format!("{VAULT}/Żółw.md"),
        "- Pierwsza wersja: zażółć gęślą jaźń\n".as_bytes(),
        None,
    );
    fs.write_file(
        &format!("{VAULT}/Łąka.md"),
        "- Kaczeńce ąćęłńóśźż\n".as_bytes(),
        None,
    );
    for i in 0..NOTES - 2 {
        fs.write_file(
            &format!("{VAULT}/Strona {i}.md"),
            format!("- TODO Zadanie {i} #pilne [[Żółw]]\n").as_bytes(),
            None,
        );
    }
    fs
}

fn in_app_data() -> Option<DeviceStateConfig> {
    Some(DeviceStateConfig::in_app_data(APP_DATA))
}

/// The folder `brulion-cli` uses for the notebook.
fn shared_state(fs: &MemFs) -> String {
    device_state_path(fs, APP_DATA, VAULT)
}

fn cache_config() -> IndexCacheConfig {
    IndexCacheConfig {
        min_notes: 0,
        ..IndexCacheConfig::default()
    }
}

fn open_app(
    fs: &MemFs,
    device_state: Option<DeviceStateConfig>,
    index_cache: Option<IndexCacheConfig>,
) -> AppShell {
    let clock = Arc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 14).at(9, 0, 0, 0),
        NOW_MS,
    ));
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some(VAULT.to_owned()),
            time_zone: zone(),
            index_cache,
            device_state,
            ..ShellConfig::default()
        },
    );
    assert_eq!(
        shell.active_vault_path(),
        Some(VAULT),
        "the notebook opened"
    );
    shell
}

/// `brulion-cli`'s session of the notebook: the state folder it computes, its clock's zone and
/// its version in the index cache's identity.
fn open_cli(fs: &MemFs, zone: TimeZone, app_version: &str) -> Notebook {
    Notebook::open(
        VAULT,
        NotebookOptions {
            state_dir: shared_state(fs),
            app_version: app_version.to_owned(),
            temp_dir: "/tmp".to_owned(),
            ..NotebookOptions::default()
        },
        Arc::new(fs.clone()),
        Arc::new(CliClock(zone)),
    )
    .map_err(|(_, error)| error)
    .expect("the notebook opens")
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let value = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"));
    serde_json::from_value(value).unwrap_or_else(|e| panic!("{method}: {e}"))
}

fn write_page(shell: &mut AppShell, page: &str, content: &str) {
    shell
        .handle_rpc("page.write", json!({ "pageId": page, "content": content }))
        .unwrap_or_else(|e| panic!("page.write {page}: {e:?}"));
}

fn reasons(shell: &mut AppShell, page: &str) -> Vec<String> {
    let listed: HistoryListResult = rpc(shell, "history.list", json!({ "pageId": page }));
    listed.entries.into_iter().map(|e| e.reason).collect()
}

fn text(fs: &MemFs, path: &str) -> Option<String> {
    fs.file(path)
        .map(|bytes| String::from_utf8(bytes).expect("UTF-8"))
}

/// A session of the app as it was up to version 0.48 (the state in the notebook itself): a page
/// saved, so its first text is a version, and the App Lock set.
fn session_of_an_earlier_version(fs: &MemFs) {
    let mut shell = open_app(fs, None, None);
    assert_eq!(shell.device_state_dir(), Some(OLD_STATE));
    write_page(&mut shell, "Żółw.md", "- Druga wersja: źdźbło\n");
    let lock: LockStatus = rpc(
        &mut shell,
        "lock.configure",
        json!({ "newPassphrase": "4829", "hint": "Cztery cyfry" }),
    );
    assert!(lock.pin_configured);
}

#[test]
fn the_state_lives_in_the_apps_data_folder_where_the_command_line_keeps_it() {
    let fs = notebook();
    let state = shared_state(&fs);
    assert_eq!(
        state,
        format!("{APP_DATA}/vaults/{}", Vault::id_for_path(&fs, VAULT))
    );

    let mut shell = open_app(&fs, in_app_data(), Some(cache_config()));
    assert_eq!(shell.device_state_dir(), Some(state.as_str()));
    assert_eq!(
        shell.index_cache_file(),
        Some(format!("{state}/{INDEX_CACHE_FILE}"))
    );
    // The version history, the App Lock's file and the index cache are written there.
    write_page(&mut shell, "Żółw.md", "- Druga wersja: źdźbło\n");
    let lock: LockStatus = rpc(
        &mut shell,
        "lock.configure",
        json!({ "newPassphrase": "4829" }),
    );
    assert!(lock.pin_configured);
    while shell.warm_search_index(1_000) {}
    let step = shell.save_index_cache();
    assert!(step.saved_bytes.is_some_and(|b| b > 0), "{step:?}");
    drop(shell);

    assert_eq!(fs.files_below(&format!("{state}/history/objects")).len(), 1);
    assert!(fs.file(&format!("{state}/applock.json")).is_some());
    assert!(fs.file(&format!("{state}/{INDEX_CACHE_FILE}")).is_some());
    // Nothing of it lies among the notes.
    assert!(fs.metadata(OLD_STATE).is_none());
}

#[test]
fn without_a_usable_data_folder_the_state_stays_in_the_notebook() {
    // No data folder named: the browser build, whose notebook lives in memory.
    let fs = notebook();
    let mut shell = open_app(&fs, None, None);
    assert_eq!(shell.device_state_dir(), Some(OLD_STATE));
    write_page(&mut shell, "Żółw.md", "- Druga wersja: źdźbło\n");
    drop(shell);
    assert_eq!(
        fs.files_below(&format!("{OLD_STATE}/history/objects"))
            .len(),
        1
    );
    assert!(fs.metadata("/home").is_none());

    // A data folder that cannot be made: the history must not fail with it.
    let fs = notebook();
    fs.write_file("/home/ala/plik", b"x", None);
    let blocked = Some(DeviceStateConfig::in_app_data("/home/ala/plik/Brulion"));
    let mut shell = open_app(&fs, blocked, None);
    assert_eq!(shell.device_state_dir(), Some(OLD_STATE));
    write_page(&mut shell, "Żółw.md", "- Druga wersja: źdźbło\n");
    assert_eq!(reasons(&mut shell, "Żółw.md"), ["edit"]);
    drop(shell);

    // A notebook that holds the app's data folder: its history would lie among its notes.
    let fs = notebook();
    let inside = Some(DeviceStateConfig::in_app_data(format!("{VAULT}/Dane")));
    let shell = open_app(&fs, inside, None);
    assert_eq!(shell.device_state_dir(), Some(OLD_STATE));
    drop(shell);
    assert!(fs.metadata(&format!("{VAULT}/Dane")).is_none());

    // A data folder that is no name at all.
    let shell = open_app(
        &notebook(),
        Some(DeviceStateConfig::in_app_data("  ")),
        None,
    );
    assert_eq!(shell.device_state_dir(), Some(OLD_STATE));
}

#[test]
fn a_version_saved_by_one_is_listed_by_the_other() {
    let fs = notebook();
    let mut shell = open_app(&fs, in_app_data(), None);
    write_page(&mut shell, "Żółw.md", "- Druga wersja: źdźbło ąćęłńóśźż\n");

    // `brulion-cli history list` reads the history of the folder it computes.
    let mut cli = open_cli(&fs, zone(), "");
    let history = Arc::clone(cli.vault().history().expect("a history"));
    let versions = history.list("Żółw.md");
    assert_eq!(versions.len(), 1, "{versions:?}");
    assert_eq!(versions[0].reason, "edit");
    assert_eq!(
        history.read(&versions[0].id).as_deref(),
        Some("- Pierwsza wersja: zażółć gęślą jaźń\n")
    );

    // And back: what an edit of the command line's replaced is a version in the app.
    let written = cli.edit(
        "Łąka.md",
        &mut |text, _| Some(format!("{text}- Dopisane z wiersza poleceń: gęś\n")),
        &WriteOptions::default(),
    );
    assert!(written.ok(), "{written:?}");
    drop(cli);
    let listed: HistoryListResult = rpc(&mut shell, "history.list", json!({ "pageId": "Łąka.md" }));
    assert_eq!(listed.entries.len(), 1, "{listed:?}");
    assert_eq!(listed.entries[0].reason, "cli");
    let read: HistoryReadResult = rpc(
        &mut shell,
        "history.read",
        json!({ "pageId": "Łąka.md", "snapshotId": listed.entries[0].id }),
    );
    assert_eq!(read.content, "- Kaczeńce ąćęłńóśźż\n");
}

#[test]
fn both_read_the_index_cache_the_other_wrote() {
    let fs = notebook();
    let config = cache_config();
    let version = config.app_version.clone();
    let cache = format!("{}/{INDEX_CACHE_FILE}", shared_state(&fs));

    // The app writes it…
    {
        let mut shell = open_app(&fs, in_app_data(), Some(config.clone()));
        let load = shell
            .index_load_stats()
            .expect("a notebook is open")
            .clone();
        assert_eq!((load.parsed, load.from_cache), (NOTES, 0), "{load:?}");
        while shell.warm_search_index(1_000) {}
        let step = shell.save_index_cache();
        assert!(step.saved_bytes.is_some_and(|b| b > 0), "{step:?}");
    }
    assert!(fs.file(&cache).is_some());
    // …and the command line of the same version, in the same zone, parses nothing.
    {
        let mut cli = open_cli(&fs, zone(), &version);
        cli.set_index_cache_min_notes(1);
        assert_eq!(cli.index_cache_path(), cache);
        cli.index();
        let stats = cli.index_stats();
        assert_eq!((stats.parsed, stats.from_cache), (0, NOTES), "{stats:?}");
        assert_eq!(stats.cache, "used");
    }
    // In another zone the app's parse is not the command line's (task clocks are local time).
    {
        let mut cli = open_cli(&fs, TimeZone::UTC, &version);
        // (Too small a notebook for this session to write the cache anew.)
        cli.set_index_cache_min_notes(usize::MAX);
        cli.index();
        let stats = cli.index_stats();
        assert_eq!((stats.parsed, stats.from_cache), (NOTES, 0), "{stats:?}");
        assert!(stats.cache.starts_with("invalid"), "{}", stats.cache);
    }

    // The command line writes it (its session closes after a load that parsed)…
    assert!(fs.remove_file(&cache));
    {
        let mut cli = open_cli(&fs, zone(), &version);
        cli.set_index_cache_min_notes(1);
        cli.index();
        assert_eq!(cli.index_stats().parsed, NOTES);
    }
    assert!(fs.file(&cache).is_some());
    // …and the app's next start parses nothing.
    let shell = open_app(&fs, in_app_data(), Some(config));
    let load = shell
        .index_load_stats()
        .expect("a notebook is open")
        .clone();
    assert_eq!((load.parsed, load.from_cache), (0, NOTES), "{load:?}");
    assert_eq!(load.cache, "used");
}

#[test]
fn the_old_folder_in_the_notebook_moves_to_the_apps_data_folder() {
    let fs = notebook();
    session_of_an_earlier_version(&fs);
    assert!(fs.metadata(APP_DATA).is_none());

    let mut shell = open_app(&fs, in_app_data(), None);
    let state = shared_state(&fs);
    assert_eq!(shell.device_state_dir(), Some(state.as_str()));
    // The App Lock is still set, with its PIN: the app starts locked and the PIN opens it.
    let status: LockStatus = rpc(&mut shell, "lock.status", json!({}));
    assert!(status.pin_configured && status.locked, "{status:?}");
    assert_eq!(status.hint.as_deref(), Some("Cztery cyfry"));
    let unlocked: LockUnlockResult =
        rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(unlocked.unlocked);
    // The version of the earlier session is listed.
    assert_eq!(reasons(&mut shell, "Żółw.md"), ["edit"]);
    // Nothing is left among the notes: the folder is gone.
    assert!(fs.metadata(OLD_STATE).is_none());
    assert!(fs.file(&format!("{state}/applock.json")).is_some());
    drop(shell);

    // The next open finds nothing to move and everything where it was.
    let mut shell = open_app(&fs, in_app_data(), None);
    let unlocked: LockUnlockResult =
        rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(unlocked.unlocked);
    assert_eq!(reasons(&mut shell, "Żółw.md"), ["edit"]);
    assert!(fs.metadata(OLD_STATE).is_none());
}

#[test]
fn the_move_joins_what_the_command_line_wrote_and_replaces_nothing() {
    let fs = notebook();
    session_of_an_earlier_version(&fs);
    let state = shared_state(&fs);
    let old_lock = fs
        .file(&format!("{OLD_STATE}/applock.json"))
        .expect("the earlier version's App Lock file");
    // More of the earlier version's state: its store, its index cache, a temporary file of an
    // interrupted write, a file in a folder — and the host's semantic index, which is read by
    // the notebook's path and stays.
    for (name, content) in [
        (
            "store.json",
            r#"{"tylko-aplikacja":"zażółć","wspólny":"z aplikacji"}"#,
        ),
        (INDEX_CACHE_FILE, "dawny indeks"),
        (".brulion-tmp-0123456789abcdef", "przerwany zapis"),
        ("scalanie/Żółw/baza.md", "- Baza scalania: gęś\n"),
        ("zapiski.json", r#"{"z":"aplikacji"}"#),
        ("semantic-index.bin", "wektory"),
    ] {
        assert!(fs.write_file(&format!("{OLD_STATE}/{name}"), content.as_bytes(), None));
    }
    // The command line used the same notebook meanwhile: a version of the same page, a store
    // and a file of the same name in the shared folder.
    {
        let mut cli = open_cli(&fs, zone(), "");
        let written = cli.edit(
            "Żółw.md",
            &mut |text, _| Some(format!("{text}- Dopisane z wiersza poleceń: gęś\n")),
            &WriteOptions::default(),
        );
        assert!(written.ok(), "{written:?}");
    }
    for (name, content) in [
        (
            "store.json",
            r#"{"tylko-cli":1,"wspólny":"z wiersza poleceń"}"#,
        ),
        ("zapiski.json", r#"{"z":"wiersza poleceń"}"#),
    ] {
        assert!(fs.write_file(&format!("{state}/{name}"), content.as_bytes(), None));
    }

    let mut shell = open_app(&fs, in_app_data(), None);
    // The App Lock's file moved byte for byte, and the PIN opens the app.
    assert_eq!(fs.file(&format!("{state}/applock.json")), Some(old_lock));
    let unlocked: LockUnlockResult =
        rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(unlocked.unlocked);
    // One history of the page: the app's version and, a minute later, the command line's.
    assert_eq!(reasons(&mut shell, "Żółw.md"), ["cli", "edit"]);
    let listed: HistoryListResult = rpc(&mut shell, "history.list", json!({ "pageId": "Żółw.md" }));
    let oldest: HistoryReadResult = rpc(
        &mut shell,
        "history.read",
        json!({ "pageId": "Żółw.md", "snapshotId": listed.entries[1].id }),
    );
    assert_eq!(oldest.content, "- Pierwsza wersja: zażółć gęślą jaźń\n");
    drop(shell);

    // The store: the earlier version's keys are added; a key both have keeps the value there.
    let store: Value =
        serde_json::from_str(&text(&fs, &format!("{state}/store.json")).expect("the store"))
            .expect("JSON");
    assert_eq!(store["tylko-aplikacja"], "zażółć");
    assert_eq!(store["tylko-cli"], 1);
    assert_eq!(store["wspólny"], "z wiersza poleceń");
    // A file in a folder moved with its folder.
    assert_eq!(
        text(&fs, &format!("{state}/scalanie/Żółw/baza.md")).as_deref(),
        Some("- Baza scalania: gęś\n")
    );
    // A file the shared folder held already is not replaced: the earlier version's stays in
    // the notebook, beside the host's semantic index. The old index cache and the temporary
    // file are simply gone (the cache is built again).
    assert_eq!(
        text(&fs, &format!("{state}/zapiski.json")).as_deref(),
        Some(r#"{"z":"wiersza poleceń"}"#)
    );
    assert_eq!(
        fs.files_below(OLD_STATE),
        ["semantic-index.bin", "zapiski.json"]
    );
    assert_eq!(
        text(&fs, &format!("{OLD_STATE}/zapiski.json")).as_deref(),
        Some(r#"{"z":"aplikacji"}"#)
    );
    assert!(fs.file(&format!("{state}/{INDEX_CACHE_FILE}")).is_none());
    assert!(
        fs.file(&format!("{state}/.brulion-tmp-0123456789abcdef"))
            .is_none()
    );

    // Opening again changes nothing of it.
    let mut shell = open_app(&fs, in_app_data(), None);
    let unlocked: LockUnlockResult =
        rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(unlocked.unlocked);
    assert_eq!(reasons(&mut shell, "Żółw.md"), ["cli", "edit"]);
    assert_eq!(
        fs.files_below(OLD_STATE),
        ["semantic-index.bin", "zapiski.json"]
    );
}

/// A notebook deleted with its files takes its device state in the app's data with it: its
/// history holds the notes' earlier versions, and a notebook made at that path later must not
/// inherit its App Lock. A notebook only forgotten keeps it.
#[test]
fn a_deleted_notebook_takes_its_device_state_with_it() {
    let fs = notebook();
    let state = shared_state(&fs);
    let mut shell = open_app(&fs, in_app_data(), None);
    write_page(&mut shell, "Żółw.md", "- Druga wersja: źdźbło\n");
    let lock: LockStatus = rpc(
        &mut shell,
        "lock.configure",
        json!({ "newPassphrase": "4829" }),
    );
    assert!(lock.pin_configured);
    assert!(fs.file(&format!("{state}/applock.json")).is_some());

    // Forgotten only: the folder and its state stay.
    let forgotten: VaultDeleteResult = rpc(
        &mut shell,
        "vault.delete",
        json!({ "path": VAULT, "deleteFiles": false }),
    );
    assert!(!forgotten.files_deleted);
    assert!(fs.file(&format!("{state}/applock.json")).is_some());
    drop(shell);

    // Deleted with its files: the state goes too.
    let mut shell = open_app(&fs, in_app_data(), None);
    let unlocked: LockUnlockResult =
        rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(unlocked.unlocked);
    let deleted: VaultDeleteResult = rpc(
        &mut shell,
        "vault.delete",
        json!({ "path": VAULT, "deleteFiles": true }),
    );
    assert!(deleted.files_deleted);
    assert!(fs.metadata(VAULT).is_none());
    assert!(fs.metadata(&state).is_none());
    drop(shell);

    // A notebook made at that path later starts without a lock and without those versions.
    assert!(fs.write_file(
        &format!("{VAULT}/Żółw.md"),
        "- Nowy zeszyt\n".as_bytes(),
        None
    ));
    let mut shell = open_app(&fs, in_app_data(), None);
    let status: LockStatus = rpc(&mut shell, "lock.status", json!({}));
    assert!(!status.pin_configured && !status.locked, "{status:?}");
    assert_eq!(reasons(&mut shell, "Żółw.md"), Vec::<String>::new());
}

/// The documents name the two folders the shell resolves: docs/TAURI.md both, docs/CLI.md and
/// docs/ANDROID.md the one in the app's data (`<app data>/vaults/<id>`), and the guide's "File
/// format" page (three languages) `.brulion/state/` for the browser edition and migration. (The
/// folder of each platform: `rust/crates/brulion-cli/tests/commands.rs`.)
#[test]
fn the_documents_name_the_folders_the_shell_resolves() {
    let fs = notebook();
    let id = Vault::id_for_path(&fs, VAULT);
    let shell = open_app(&fs, in_app_data(), None);
    let in_app_data_folder = shell
        .device_state_dir()
        .expect("a notebook is open")
        .replace(APP_DATA, "<app data>")
        .replace(&id, "<id>");
    assert_eq!(in_app_data_folder, "<app data>/vaults/<id>");
    let shell = open_app(&notebook(), None, None);
    let in_notebook = shell
        .device_state_dir()
        .expect("a notebook is open")
        .replace(VAULT, "<notebook>");
    assert_eq!(in_notebook, "<notebook>/.brulion/state");

    let read = |doc: &str| {
        let path = format!("{}/../../../{doc}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
    };
    let names = |doc: &str, folder: &str| {
        assert!(
            read(doc).contains(&format!("`{folder}`")),
            "{doc} does not name {folder}"
        );
    };
    names("docs/TAURI.md", &in_app_data_folder);
    names("docs/TAURI.md", &in_notebook);
    names("docs/CLI.md", &in_app_data_folder);
    names("docs/ANDROID.md", &in_app_data_folder);
    for page in [
        "docs/guide/en/File format.md",
        "docs/guide/pl/Format plików.md",
        "docs/guide/de/Dateiformat.md",
    ] {
        names(page, &in_app_data_folder);
        names(page, ".brulion/state/");
        names(page, INDEX_CACHE_FILE);
    }
    // Neither desktop nor Android keeps the index cache among the notes any more.
    assert!(!read("docs/TAURI.md").contains("<notebook>/.brulion/state/index-cache.bin"));
}
