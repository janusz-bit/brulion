//! The per-device store (`<device state>/store.json`: flashcard schedules, saved task queries,
//! favourites, …) is on the disk when the request that changed it is answered — not only when
//! the shell is dropped, which a desktop app that is quit or killed and an Android app that the
//! system ends never do (docs/TAURI.md "Device state"). Over `MemFs`, which outlives the shell:
//! a shell is forgotten (`std::mem::forget`, no `Drop`) and a second one opens the same files.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, DeviceStateConfig, FlashcardsDueResult, PageToggleFavoriteResult, PlatformKind,
    ShellConfig, ShellEvent, TasksSavedQueriesResult, ToastTone, TreeListResult, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_notebook::device_state_path;
use brulion_qtjson::Value as QtValue;
use brulion_vault::{LocalStore, MemFs, VaultFs};
use jiff::tz::TimeZone;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const VAULT: &str = "/notatki/Zeszyt żółwia";
const APP_DATA: &str = "/home/ala/.local/share/Brulion/Brulion";
const NOW_MS: i64 = 1_797_163_200_000;
const QUERY: &str = "Zażółć gęślą jaźń";
const FAVORITE: &str = "Łąka.md";

fn notebook() -> MemFs {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    fs.write_file(
        &format!("{VAULT}/Słówka.md"),
        "# Słówka #fiszki\n\nzażółć::gęślą jaźń\nżółw::tortuga\nłąka::prado\n".as_bytes(),
        None,
    );
    fs.write_file(
        &format!("{VAULT}/{FAVORITE}"),
        "- TODO Kaczeńce ąćęłńóśźż #pilne\n".as_bytes(),
        None,
    );
    fs
}

fn open_app(fs: &MemFs) -> AppShell {
    open_app_with(fs, Some(DeviceStateConfig::in_app_data(APP_DATA)))
}

/// `device_state` `None`: the state in the notebook's own `.brulion/state` (the browser build).
fn open_app_with(fs: &MemFs, device_state: Option<DeviceStateConfig>) -> AppShell {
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
            time_zone: TimeZone::get("Europe/Warsaw").expect("the bundled zones"),
            device_state,
            ..ShellConfig::default()
        },
    );
    assert_eq!(shell.active_vault_path(), Some(VAULT));
    shell
}

fn store_file(fs: &MemFs) -> String {
    format!("{}/store.json", device_state_path(fs, APP_DATA, VAULT))
}

fn call<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let value = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method}: {e:?}"));
    serde_json::from_value(value).unwrap_or_else(|e| panic!("{method}: {e}"))
}

fn due(shell: &mut AppShell) -> FlashcardsDueResult {
    call(shell, "flashcards.due", json!({}))
}

/// Rates every due card, saves a task query and marks a favourite: the three kinds of state the
/// tester saw lost.
fn study_and_mark(shell: &mut AppShell) {
    let cards = due(shell);
    assert_eq!(cards.due_count, 3, "{cards:?}");
    for card in &cards.cards {
        let _: Value = call(
            shell,
            "flashcards.review",
            json!({"cardId": card.id, "rating": 4}),
        );
    }
    let saved: TasksSavedQueriesResult = call(
        shell,
        "tasks.saveQuery",
        json!({"name": QUERY, "queryText": "#pilne"}),
    );
    assert_eq!(saved.queries.len(), 1);
    let fav: PageToggleFavoriteResult =
        call(shell, "page.toggleFavorite", json!({"pageId": FAVORITE}));
    assert!(fav.favorite);
}

fn assert_kept(shell: &mut AppShell) {
    let cards = due(shell);
    assert_eq!(
        (cards.due_count, cards.reviewed_today),
        (0, 3),
        "the schedule of the rated cards is kept: {cards:?}"
    );
    let saved: TasksSavedQueriesResult = call(shell, "tasks.savedQueries", json!({}));
    assert_eq!(
        saved
            .queries
            .iter()
            .map(|q| q.name.as_str())
            .collect::<Vec<_>>(),
        [QUERY]
    );
    let tree: TreeListResult = call(shell, "tree.list", json!({}));
    assert_eq!(
        tree.favorites
            .iter()
            .map(|p| p.id.as_str())
            .collect::<Vec<_>>(),
        [FAVORITE]
    );
}

#[test]
fn the_store_is_written_by_the_call_and_survives_an_app_that_never_drops_its_shell() {
    let fs = notebook();
    let mut app = open_app(&fs);
    study_and_mark(&mut app);
    // Answered: on the disk, before the shell ends in any way.
    let text =
        String::from_utf8(fs.file(&store_file(&fs)).expect("store.json written")).expect("UTF-8");
    assert!(text.contains(QUERY), "{text}");
    assert!(
        text.contains(&format!("shell/favorites/{FAVORITE}")),
        "{text}"
    );
    // Flashcard schedules now live in the Markdown note (<!--SR:...-->) and monthly review log.
    assert!(
        !text.contains("shell/flashcards/card/"),
        "normal reviews must not duplicate card state in store.json: {text}"
    );
    let note_text =
        String::from_utf8(fs.file(&format!("{VAULT}/Słówka.md")).expect("note")).expect("UTF-8");
    assert_eq!(
        note_text.matches("<!--SR:!fsrs,").count(),
        3,
        "all 3 rated cards must persist inline SR state: {note_text}"
    );
    let log_text = String::from_utf8(
        fs.file(&format!("{VAULT}/Fiszki/Powtórki 2026-12.md"))
            .expect("log"),
    )
    .expect("UTF-8");
    assert!(log_text.contains("łatwe"), "{log_text}");
    // Killed: no `Drop`, no flush.
    std::mem::forget(app);

    let mut again = open_app(&fs);
    assert_kept(&mut again);
}

#[test]
fn a_call_that_changes_nothing_writes_nothing() {
    let fs = notebook();
    let mut app = open_app(&fs);
    study_and_mark(&mut app);
    let path = store_file(&fs);
    let before = fs.file(&path).expect("written");
    // Count every rename over the store from here on (an atomic save is one).
    fs.refuse_replaces(Some("store.json"), 0, false, "", None);
    let _ = due(&mut app);
    let _: Value = call(&mut app, "flashcards.stats", json!({}));
    let _: Value = call(&mut app, "tasks.savedQueries", json!({}));
    let _: Value = call(&mut app, "tasks.list", json!({}));
    let _: Value = call(&mut app, "tree.list", json!({}));
    let _: Value = call(&mut app, "vault.status", json!({}));
    assert_eq!(fs.replace_calls(), 0, "reading writes nothing");
    assert_eq!(fs.file(&path).expect("kept"), before);
    // A change is one save; the same values again are no change.
    let settings = json!({"newPerDay": 7, "desiredRetention": 85});
    let _: Value = call(&mut app, "flashcards.saveSettings", settings.clone());
    assert_eq!(fs.replace_calls(), 1, "the change is one save");
    let _: Value = call(&mut app, "flashcards.saveSettings", settings);
    assert_eq!(fs.replace_calls(), 1, "the same settings again");
    assert_eq!(app.save_device_store(), Ok(false), "nothing pending");
    std::mem::forget(app);
}

fn toasts(shell: &mut AppShell) -> Vec<(String, Option<ToastTone>)> {
    shell
        .drain_events()
        .into_iter()
        .filter_map(|e| match e {
            ShellEvent::Toast { message, tone, .. } => Some((message, tone)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_failing_disk_is_told_once_keeps_the_change_and_saves_it_later() {
    let fs = notebook();
    let mut app = open_app(&fs);
    let _ = toasts(&mut app);
    fs.refuse_replaces(
        Some("store.json"),
        u32::MAX,
        false,
        "Brak miejsca na dysku",
        None,
    );
    // The user's call succeeds; the failure is the store's, told once.
    let fav: PageToggleFavoriteResult =
        call(&mut app, "page.toggleFavorite", json!({"pageId": FAVORITE}));
    assert!(fav.favorite);
    let told = toasts(&mut app);
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].0.contains("Brak miejsca na dysku"), "{told:?}");
    assert_eq!(told[0].1, Some(ToastTone::Danger));
    assert!(fs.file(&store_file(&fs)).is_none());

    // More calls with changes: no toast at each of them.
    let _: Value = call(
        &mut app,
        "tasks.saveQuery",
        json!({"name": QUERY, "queryText": "#pilne"}),
    );
    let _: Value = call(&mut app, "tree.list", json!({}));
    assert_eq!(toasts(&mut app), Vec::new());

    // The host's save (the app goes to the background) reports the error to it too.
    assert!(app.save_device_store().is_err());
    assert_eq!(toasts(&mut app), Vec::new());

    // The disk is free again: the next save writes both changes.
    fs.refuse_replaces(None, 0, false, "", None);
    assert_eq!(app.save_device_store(), Ok(true));
    let told = toasts(&mut app);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].1, Some(ToastTone::Success), "saved again: {told:?}");
    assert_eq!(app.save_device_store(), Ok(false), "nothing left");
    std::mem::forget(app);
    let mut again = open_app(&fs);
    let saved: TasksSavedQueriesResult = call(&mut again, "tasks.savedQueries", json!({}));
    assert_eq!(saved.queries.len(), 1);
    let tree: TreeListResult = call(&mut again, "tree.list", json!({}));
    assert_eq!(tree.favorites.len(), 1);
}

#[test]
fn two_writers_of_one_store_keep_each_others_keys() {
    let fs = notebook();
    let mut app = open_app(&fs);
    let path = store_file(&fs);
    // `brulion-cli` on the same notebook: its own store over the same file, opened now.
    let shared: Arc<dyn VaultFs> = Arc::new(fs.clone());
    let mut cli = LocalStore::new(Arc::clone(&shared), &path);

    let fav: PageToggleFavoriteResult =
        call(&mut app, "page.toggleFavorite", json!({"pageId": FAVORITE}));
    assert!(fav.favorite);
    // The command line saves a key of its own after the app's save, from what it read before.
    cli.set("cli/ostatnie", QtValue::from("żółw"));
    assert!(cli.flush());
    // The app saves again: the command line's key stays, and so does the app's.
    let _: Value = call(
        &mut app,
        "tasks.saveQuery",
        json!({"name": QUERY, "queryText": "#pilne"}),
    );
    let check = LocalStore::new(Arc::clone(&shared), &path);
    assert_eq!(check.get("cli/ostatnie").as_str(), Some("żółw"));
    assert!(check.get(&format!("shell/favorites/{FAVORITE}")).to_bool());
    assert!(check.contains("shell/tasks/saved_queries"));
    drop(check);
    std::mem::forget(app);

    let mut again = open_app(&fs);
    assert_eq!(
        call::<TreeListResult>(&mut again, "tree.list", json!({}))
            .favorites
            .len(),
        1
    );
    drop(cli);
}

fn refuse_store_saves(fs: &MemFs) {
    fs.refuse_replaces(
        Some("store.json"),
        u32::MAX,
        false,
        "Brak miejsca na dysku",
        None,
    );
}

fn favorites(shell: &mut AppShell) -> Vec<String> {
    call::<TreeListResult>(shell, "tree.list", json!({}))
        .favorites
        .into_iter()
        .map(|p| p.id)
        .collect()
}

/// The disk is full, cards are rated and a favourite set; the notebook is loaded again (its
/// files changed under the app, as the watcher's reload does): the unsaved changes go on in the
/// new store and reach the disk once it is free.
#[test]
fn a_notebook_loaded_again_while_its_saves_fail_keeps_the_unsaved_changes() {
    let fs = notebook();
    let mut app = open_app(&fs);
    refuse_store_saves(&fs);
    study_and_mark(&mut app);
    let told = toasts(&mut app);
    assert_eq!(told.len(), 1, "{told:?}");

    app.open_vault(VAULT).expect("loaded again");
    assert_kept(&mut app);
    assert_eq!(toasts(&mut app), Vec::new(), "the failure was told already");

    fs.refuse_replaces(None, 0, false, "", None);
    assert_eq!(app.save_device_store(), Ok(true));
    std::mem::forget(app);
    let mut again = open_app(&fs);
    assert_kept(&mut again);
}

/// While the saves fail, the user goes to another notebook and back: the changes are kept for
/// the first one, given back to it, and written alone at the host's save once the disk is free.
#[test]
fn a_notebook_left_and_opened_again_while_its_saves_fail_keeps_them() {
    const OTHER: &str = "/notatki/Drugi zeszyt";
    let fs = notebook();
    fs.mkdir_p(OTHER);
    fs.write_file(
        &format!("{OTHER}/Inna.md"),
        "- Inna notatka ąę\n".as_bytes(),
        None,
    );
    let mut app = open_app(&fs);
    refuse_store_saves(&fs);
    let _: Value = call(&mut app, "page.toggleFavorite", json!({"pageId": FAVORITE}));

    let _: Value = call(&mut app, "vault.open", json!({"path": OTHER}));
    assert_eq!(favorites(&mut app), Vec::<String>::new());
    let _: Value = call(&mut app, "vault.open", json!({"path": VAULT}));
    assert_eq!(favorites(&mut app), [FAVORITE], "given back");

    // Left again; the disk is freed while the other notebook is open.
    let _: Value = call(&mut app, "vault.open", json!({"path": OTHER}));
    let _ = toasts(&mut app);
    fs.refuse_replaces(None, 0, false, "", None);
    assert_eq!(
        app.save_device_store(),
        Ok(false),
        "the open one had nothing"
    );
    let told = toasts(&mut app);
    assert!(
        told.iter()
            .any(|(_, tone)| *tone == Some(ToastTone::Success)),
        "{told:?}"
    );
    std::mem::forget(app);
    let mut again = open_app(&fs);
    assert_eq!(favorites(&mut again), [FAVORITE]);
}

/// `extensions.setSetting` saves at once and answers a failed save with its error — once: no
/// toast besides, and no second try at the end of the same request.
#[test]
fn an_extension_setting_is_saved_by_its_request_and_a_failure_is_its_answer() {
    let fs = notebook();
    let mut app = open_app(&fs);
    let _ = toasts(&mut app);
    let set = |app: &mut AppShell, unit: &str| {
        app.handle_rpc(
            "extensions.setSetting",
            json!({"extensionId": "silownia", "key": "unit", "value": unit}),
        )
    };
    set(&mut app, "lb").expect("saved");
    let text = String::from_utf8(fs.file(&store_file(&fs)).expect("written")).expect("UTF-8");
    assert!(text.contains("extensions/settings/silownia"), "{text}");

    refuse_store_saves(&fs);
    let error = set(&mut app, "kg").expect_err("the save failed");
    assert!(
        error.message.contains("Nie udało się zapisać ustawień")
            && error.message.contains("Brak miejsca"),
        "{error:?}"
    );
    assert_eq!(
        fs.replace_calls(),
        1,
        "one try, not a second at the end of the request"
    );
    assert_eq!(toasts(&mut app), Vec::new(), "the answer tells it");
    std::mem::forget(app);
}

/// Flashcards settings whose notebook part (`.brulion/config.json`) cannot be saved change
/// nothing on this device either.
#[test]
fn flashcards_settings_that_fail_change_nothing() {
    let fs = notebook();
    let mut app = open_app(&fs);
    let before: Value = call(&mut app, "flashcards.getSettings", json!({}));
    fs.refuse_replaces(
        Some("config.json"),
        u32::MAX,
        false,
        "Tylko do odczytu",
        None,
    );
    let answer = app.handle_rpc(
        "flashcards.saveSettings",
        json!({"newPerDay": 7, "desiredRetention": 85, "tags": ["#nauka"]}),
    );
    assert!(answer.is_err(), "{answer:?}");
    fs.refuse_replaces(None, 0, false, "", None);
    let after: Value = call(&mut app, "flashcards.getSettings", json!({}));
    assert_eq!(after["newPerDay"], before["newPerDay"]);
    assert_eq!(after["desiredRetention"], before["desiredRetention"]);
    std::mem::forget(app);
}

const OTHER: &str = "/notatki/Drugi zeszyt";

fn with_other_notebook(fs: &MemFs) {
    fs.mkdir_p(OTHER);
    fs.write_file(
        &format!("{OTHER}/Inna.md"),
        "- Inna notatka ąę\n".as_bytes(),
        None,
    );
}

/// A notebook deleted with its files while its store's changes were put aside: they go with
/// it, and nothing of its state is made again — neither in the app's data nor, where the
/// state lives in the notebook, a folder at its path.
#[test]
fn a_notebook_deleted_while_its_saves_fail_gets_no_state_back() {
    for in_app_data in [true, false] {
        let fs = notebook();
        let device_state = in_app_data.then(|| DeviceStateConfig::in_app_data(APP_DATA));
        let mut app = open_app_with(&fs, device_state);
        let state = if in_app_data {
            device_state_path(&fs, APP_DATA, VAULT)
        } else {
            format!("{VAULT}/.brulion/state")
        };
        refuse_store_saves(&fs);
        let _: Value = call(&mut app, "page.toggleFavorite", json!({"pageId": FAVORITE}));
        let _: Value = call(
            &mut app,
            "vault.delete",
            json!({"path": VAULT, "deleteFiles": true}),
        );
        assert!(fs.metadata(VAULT).is_none(), "deleted");
        fs.refuse_replaces(None, 0, false, "", None);
        assert_eq!(app.save_device_store(), Ok(false));
        assert!(fs.metadata(VAULT).is_none(), "no folder made at its path");
        assert!(
            fs.metadata(&format!("{state}/store.json")).is_none(),
            "no state made again ({in_app_data})"
        );
        // A new notebook made at the same path inherits none of it.
        fs.mkdir_p(VAULT);
        fs.write_file(
            &format!("{VAULT}/{FAVORITE}"),
            "- Nowa łąka ąę\n".as_bytes(),
            None,
        );
        let _: Value = call(&mut app, "vault.open", json!({"path": VAULT}));
        let _ = app.save_device_store();
        assert_eq!(favorites(&mut app), Vec::<String>::new(), "({in_app_data})");
        std::mem::forget(app);
        let mut again = open_app_with(
            &fs,
            in_app_data.then(|| DeviceStateConfig::in_app_data(APP_DATA)),
        );
        assert_eq!(
            favorites(&mut again),
            Vec::<String>::new(),
            "({in_app_data})"
        );
        std::mem::forget(again);
    }
}

/// The notebook's folder moved away from outside (or its drive unplugged) while its changes
/// were put aside: nothing is made at its path; when the folder is back they are written.
#[test]
fn a_notebook_folder_gone_is_waited_for_and_written_when_it_is_back() {
    let fs = notebook();
    with_other_notebook(&fs);
    let mut app = open_app_with(&fs, None);
    refuse_store_saves(&fs);
    let _: Value = call(&mut app, "page.toggleFavorite", json!({"pageId": FAVORITE}));
    let _: Value = call(&mut app, "vault.open", json!({"path": OTHER}));
    let _ = toasts(&mut app);
    fs.refuse_replaces(None, 0, false, "", None);

    let away = "/notatki/Przeniesiony żółw";
    assert!(fs.rename(VAULT, away));
    assert_eq!(app.save_device_store(), Ok(false));
    assert!(fs.metadata(VAULT).is_none(), "nothing made at the old path");
    assert!(
        fs.file(&format!("{away}/.brulion/state/store.json"))
            .is_none_or(|b| !String::from_utf8_lossy(&b).contains(FAVORITE)),
        "nothing written while it is away"
    );
    assert_eq!(toasts(&mut app), Vec::new());

    // Back (the drive plugged in again): written at the next save.
    assert!(fs.rename(away, VAULT));
    assert_eq!(
        app.save_device_store(),
        Ok(false),
        "the open one had nothing"
    );
    let text = String::from_utf8(
        fs.file(&format!("{VAULT}/.brulion/state/store.json"))
            .expect("written"),
    )
    .expect("UTF-8");
    assert!(
        text.contains(&format!("shell/favorites/{FAVORITE}")),
        "{text}"
    );
    let told = toasts(&mut app);
    assert!(
        told.iter()
            .any(|(_, tone)| *tone == Some(ToastTone::Success)),
        "{told:?}"
    );
    std::mem::forget(app);
}

fn set_unit(app: &mut AppShell, unit: &str) -> Result<Value, brulion_app_shell::RpcError> {
    app.handle_rpc(
        "extensions.setSetting",
        json!({"extensionId": "silownia", "key": "unit", "value": unit}),
    )
}

fn saved_text(fs: &MemFs) -> String {
    String::from_utf8(fs.file(&store_file(fs)).expect("written")).expect("UTF-8")
}

/// A setting whose save failed answered its call with the error: it told no one of other
/// changes, so the next failure is told; and it is not saved later — the value before stays.
#[test]
fn a_refused_setting_first_then_a_failed_favourite_is_told_and_the_setting_is_not_saved_later() {
    let fs = notebook();
    let mut app = open_app(&fs);
    set_unit(&mut app, "lb").expect("saved");
    let _ = toasts(&mut app);
    refuse_store_saves(&fs);
    assert!(set_unit(&mut app, "kg").is_err());
    assert_eq!(toasts(&mut app), Vec::new(), "the answer told it");

    let _: Value = call(&mut app, "page.toggleFavorite", json!({"pageId": FAVORITE}));
    assert!(app.save_device_store().is_err());
    let told = toasts(&mut app);
    assert_eq!(told.len(), 1, "the favourite's failure is told: {told:?}");
    assert_eq!(told[0].1, Some(ToastTone::Danger));

    fs.refuse_replaces(None, 0, false, "", None);
    assert_eq!(app.save_device_store(), Ok(true));
    let text = saved_text(&fs);
    assert!(
        text.contains(&format!("shell/favorites/{FAVORITE}")),
        "{text}"
    );
    assert!(text.contains("lb") && !text.contains("kg"), "{text}");
    std::mem::forget(app);
}

/// The other order: the favourite's failure is told first; the refused setting adds no toast,
/// and "saved again" follows a failure the user was told of — with the favourite, not the
/// setting.
#[test]
fn a_failed_favourite_first_then_a_refused_setting_is_not_saved_later() {
    let fs = notebook();
    let mut app = open_app(&fs);
    set_unit(&mut app, "lb").expect("saved");
    let _ = toasts(&mut app);
    refuse_store_saves(&fs);
    let _: Value = call(&mut app, "page.toggleFavorite", json!({"pageId": FAVORITE}));
    assert_eq!(toasts(&mut app).len(), 1);
    assert!(set_unit(&mut app, "kg").is_err());
    assert_eq!(toasts(&mut app), Vec::new());

    fs.refuse_replaces(None, 0, false, "", None);
    assert_eq!(app.save_device_store(), Ok(true));
    let told = toasts(&mut app);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].1, Some(ToastTone::Success));
    let text = saved_text(&fs);
    assert!(
        text.contains(&format!("shell/favorites/{FAVORITE}")),
        "{text}"
    );
    assert!(text.contains("lb") && !text.contains("kg"), "{text}");
    std::mem::forget(app);
}
