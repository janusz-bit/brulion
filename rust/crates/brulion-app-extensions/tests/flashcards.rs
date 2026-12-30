//! Port of `tests/app/shell/tst_workspace_flashcards.cpp`: `FlashcardFitter` (FSRS-6 parameter
//! fitting, too few reviews, closed meanwhile). The legacy embedded `fiszki.luau` view tests have
//! been retired in favor of `brulion-wasm-plugins/tests/fiszki_wasm.rs`.

use std::sync::Arc;

use brulion_app_extensions::{FlashcardFitter, FlashcardsEvent, apply_vault_config_patch};
use brulion_extensions::{VariantExt, VariantMap, vmap, vtext};
use brulion_notebook::vault_config_json;
use brulion_vault::{MemFs, SystemClock as VaultSystemClock, Vault, VaultClock, VaultFs};

// ---- tst_workspace_flashcards.cpp ---------------------------------------------------------------

fn remembered_log(cards: usize) -> String {
    let mut log = String::from("Powtórki fiszek: 2026-10.\n\n");
    for i in 0..cards {
        let card = format!(" · Słówko {i} <!--s{i}-->\n");
        log.push_str(&format!("- 2026-08-01 10:00 dobrze · nowa{card}"));
        log.push_str(&format!("- 2026-08-21 10:00 dobrze · powtórka{card}"));
        log.push_str(&format!("- 2026-09-30 10:00 dobrze · powtórka{card}"));
    }
    log
}

fn open_fit_vault(name: &str, log: &str) -> (MemFs, Vault) {
    let fs = MemFs::new();
    let root = format!("/{name}");
    let state = format!("/{name}-state");
    fs.mkdir_p(&format!("{root}/Fiszki"));
    fs.mkdir_p(&state);
    fs.write_file(
        &format!("{root}/Fiszki/Powtórki 2026-10.md"),
        log.as_bytes(),
        None,
    );
    fs.write_file(
        &format!("{root}/Nauka.md"),
        "#fiszki\nżółw::turtle\n".as_bytes(),
        None,
    );
    let fs_arc: Arc<dyn VaultFs> = Arc::new(fs.clone());
    let clock_arc: Arc<dyn VaultClock> = Arc::new(VaultSystemClock);
    let mut vault = Vault::new(&root, &state, fs_arc, clock_arc);
    vault.open().expect("open vault");
    (fs, vault)
}

fn weights_of(vault: &Vault) -> String {
    vault_config_json(vault.config())
        .value("flashcards")
        .get("fsrsWeights")
        .to_qstring()
}

#[test]
fn fitted_and_saved() {
    let (fs, mut vault) = open_fit_vault("nauka", &remembered_log(100));
    assert_eq!(weights_of(&vault), "");

    let mut fitter = FlashcardFitter::new();
    fitter.attach_notebook();
    assert!(fitter.fit_sync(&mut vault, false));
    assert!(!fitter.is_running());

    let fitted = fitter
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            FlashcardsEvent::Fitted { result, summary } => Some((result, summary)),
            _ => None,
        })
        .expect("Fitted event");
    let (r, text) = fitted;
    assert!(r.get("fitted").is_some_and(VariantExt::to_bool));
    assert!(r.get("saved").is_some_and(VariantExt::to_bool));
    assert_eq!(r.get("cards").map(VariantExt::to_i64), Some(100));
    assert_eq!(r.get("reviews").map(VariantExt::to_i64), Some(200));
    assert!(
        r.get("lossAfter").map(VariantExt::to_f64).unwrap_or(1.0)
            < r.get("lossBefore").map(VariantExt::to_f64).unwrap_or(0.0)
    );
    assert!(
        text.starts_with("Fitted to 200 reviews of 100 cards and saved"),
        "summary was: {text}"
    );

    assert_eq!(weights_of(&vault).split(", ").count(), 21);
    assert!(fs.file("/nauka/.brulion/config.json").is_some());

    let mut cfg = vault.config().clone();
    let mut patch = VariantMap::new();
    patch.insert("flashcards".into(), vmap([("fsrsWeights", vtext(""))]));
    assert!(apply_vault_config_patch(&mut cfg, &patch));
    assert!(vault.save_config(&cfg));
    assert_eq!(weights_of(&vault), "");
}

#[test]
fn too_few_reviews() {
    let (_fs, mut vault) = open_fit_vault("mało", &remembered_log(5));
    let mut fitter = FlashcardFitter::new();
    fitter.attach_notebook();
    assert!(fitter.fit_sync(&mut vault, false));

    let (r, text) = fitter
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            FlashcardsEvent::Fitted { result, summary } => Some((result, summary)),
            _ => None,
        })
        .expect("Fitted event");
    assert!(!r.get("fitted").is_some_and(VariantExt::to_bool));
    assert!(!r.get("saved").is_some_and(VariantExt::to_bool));
    assert_eq!(r.get("reviews").map(VariantExt::to_i64), Some(10));
    assert_eq!(r.get("needed").map(VariantExt::to_i64), Some(64));
    assert!(
        text.starts_with("Not enough reviews yet: 10 of the 64 needed"),
        "summary was: {text}"
    );
    assert_eq!(weights_of(&vault), "");
}

#[test]
fn closed_meanwhile() {
    let (fs, mut vault) = open_fit_vault("zamknięty", &remembered_log(100));
    let mut fitter = FlashcardFitter::new();
    fitter.attach_notebook();
    let job = fitter.prepare(&mut vault, false).expect("prepared job");
    assert!(fitter.is_running());

    fitter.detach_notebook();
    let mut closed = Vault::new(
        "/zamknięty",
        "/zamknięty-state",
        Arc::new(fs.clone()),
        Arc::new(VaultSystemClock),
    );
    fitter.take_events();

    let output = job.run();
    assert!(!fitter.finish(Some(&mut closed), output));
    assert!(fitter.take_events().is_empty());
    assert!(fs.file("/zamknięty/.brulion/config.json").is_none());

    assert!(fitter.prepare(&mut closed, false).is_none());
    assert!(fitter.take_events().is_empty());
}
