//! Port of `tests/app/shell/tst_flashcards.cpp` and `tests/app/shell/tst_workspace_flashcards.cpp`:
//! the built-in `fiszki` extension through `WorkspaceExtensions` + `ExtensionViewModel` (decks,
//! keyboard-driven review session, whole-note `#review`, settings & due count, off state) and
//! `FlashcardFitter` (FSRS-6 parameter fitting, too few reviews, closed meanwhile).

use std::sync::Arc;

use brulion_app_extensions::testing::TestWorkspace;
use brulion_app_extensions::{
    ExtensionTimer, ExtensionViewModel, ExtensionsEvent, FlashcardFitter, FlashcardsEvent,
    ViewModelEvent, apply_vault_config_patch,
};
use brulion_extensions::{Variant, VariantExt, VariantMap, vmap, vtext};
use brulion_notebook::vault_config_json;
use brulion_vault::{
    ChangeSource, MemFs, SystemClock as VaultSystemClock, Vault, VaultClock, VaultFs,
};

const DECK: &str = "Nauka/Geografia.md";
const DECK_TEXT: &str = "---\ntags: [fiszki]\n---\n# Geografia\n\nStolica **Peru**::Lima\nStolica Chile::Santiago\nNajwyższe są ==Rysy==.\n";

fn open_flashcards(files: &[(&str, &str)]) -> TestWorkspace {
    let mut ws = TestWorkspace::new(2026, 11, 20, 18, 30);
    for &(path, content) in files {
        ws.write_note(path, content, ChangeSource::External);
    }
    ws.extensions.set_language("pl");
    let mut settings = VariantMap::new();
    settings.insert("tags".into(), vtext("flashcards, fiszki"));
    settings.insert("newPerDay".into(), Variant::Int(20));
    settings.insert("retention".into(), Variant::Double(0.9));
    settings.insert("fuzz".into(), Variant::Bool(false));
    ws.extensions.set_flashcard_settings(settings);
    ws.extensions.set_enabled(vec!["fiszki".into()]);
    ws.flush();
    ws.extensions.take_events();
    ws
}

fn draw(ws: &mut TestWorkspace, model: &mut ExtensionViewModel, view: &str) {
    model.set_extension("fiszki");
    model.set_view(view);
    model.refresh(&mut ws.extensions);
    assert!(
        model.error().is_empty(),
        "unexpected view error: {}",
        model.error()
    );
}

fn types(model: &ExtensionViewModel) -> Vec<String> {
    (0..model.row_count())
        .map(|i| model.role_by_name(i, "lineType").to_qstring())
        .collect()
}

fn row_of(model: &ExtensionViewModel, kind: &str, from: usize) -> Option<usize> {
    (from..model.row_count()).find(|&i| model.role_by_name(i, "lineType").to_qstring() == kind)
}

fn buttons(model: &ExtensionViewModel) -> Vec<String> {
    let mut out = Vec::new();
    for i in 0..model.row_count() {
        let Some(c) = model.controls(i) else { continue };
        for k in 0..c.row_count() {
            if c.role_by_name(k, "controlType").to_qstring() != "button" {
                continue;
            }
            out.push(format!(
                "{} [{}]",
                c.role_by_name(k, "controlText").to_qstring(),
                c.role_by_name(k, "controlKey").to_qstring()
            ));
        }
    }
    out
}

fn messages(ws: &mut TestWorkspace) -> Vec<String> {
    ws.extensions
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            ExtensionsEvent::Message { text, tone } => Some(format!("{tone}: {text}")),
            _ => None,
        })
        .collect()
}

#[test]
fn decks() {
    let mut ws = open_flashcards(&[
        (DECK, DECK_TEXT),
        ("Logseq.md", "- Co znaczy „brulion”? #card\n  - zeszyt\n"),
    ]);
    let mut model = ExtensionViewModel::new();
    draw(&mut ws, &mut model, "decks");

    let t = types(&model);
    assert_eq!(t.first().map(String::as_str), Some("stats"));
    let tiles = model.role_by_name(0, "lineItems").to_list();
    assert_eq!(tiles.len(), 4);
    assert_eq!(
        tiles[1]
            .to_map()
            .get("value")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("4")
    );
    assert_eq!(
        tiles[1]
            .to_map()
            .get("label")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("Nowe")
    );

    let study = model.controls(1).expect("study row controls");
    assert!(study.role_by_name(0, "controlStyled").to_bool());
    assert!(study.role_by_name(0, "controlPrimary").to_bool());
    assert_eq!(study.role_by_name(0, "controlKey").to_qstring(), "enter");

    model.take_events();
    assert!(model.activate_key(&mut ws.extensions, "enter"));
    let opened: Vec<(String, VariantMap)> = model
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            ViewModelEvent::OpenView { view, params, .. } => Some((view, params)),
            _ => None,
        })
        .collect();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].0, "review");
    let route = model.tab_route("flashcards", "review", &opened[0].1);
    assert_eq!(
        route.get("view").map(Variant::to_qstring).as_deref(),
        Some("flashcards")
    );
    assert_eq!(
        route.get("tab").map(Variant::to_qstring).as_deref(),
        Some("review")
    );
    assert!(!model.activate_key(&mut ws.extensions, "x"));

    assert_eq!(t.iter().filter(|k| k.as_str() == "row").count(), 3);
    let heading_row = row_of(&model, "heading", 0).expect("heading row");
    let deck_row = row_of(&model, "row", heading_row).expect("deck row");
    assert!(deck_row > 0);
    assert_eq!(
        model.menu_labels(deck_row, Some(1), ""),
        vec!["Ucz się", "Ucz się z wyprzedzeniem", "Statystyki"]
    );
    model.activate_menu_item(&mut ws.extensions, deck_row, Some(1), "", 2);
    let opened2: Vec<String> = model
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            ViewModelEvent::OpenView { view, .. } => Some(view),
            _ => None,
        })
        .collect();
    assert_eq!(opened2, vec!["stats"]);
}

#[test]
fn review_by_keys() {
    let mut ws = open_flashcards(&[(DECK, DECK_TEXT)]);
    let mut model = ExtensionViewModel::new();
    draw(&mut ws, &mut model, "review");

    assert_eq!(types(&model).first().map(String::as_str), Some("row"));
    assert!(model.role_by_name(0, "lineBare").to_bool());
    let progress = model.controls(0).expect("progress row");
    assert_eq!(progress.row_count(), 1);
    assert_eq!(
        progress.role_by_name(0, "controlType").to_qstring(),
        "progress"
    );
    assert_eq!(progress.role_by_name(0, "controlValue").to_f64(), 0.0);
    assert!(progress.role_by_name(0, "controlMax").to_f64() >= 1.0);
    let label = progress.role_by_name(0, "controlLabel").to_qstring();
    assert!(label.starts_with("0 ocenione · "), "label was {label}");

    let question = row_of(&model, "markdown", 0).expect("question row");
    assert!(question > 0);
    assert_eq!(
        model.role_by_name(question, "lineSize").to_qstring(),
        "large"
    );
    let html = model.role_by_name(question, "lineHtml").to_qstring();
    assert!(html.contains("<b>Peru</b>"), "html was {html}");
    assert_eq!(
        model.role_by_name(question, "lineTitle").to_qstring(),
        "Stolica Peru"
    );
    assert_eq!(buttons(&model), vec!["Pokaż odpowiedź [space]"]);

    assert!(model.activate_key(&mut ws.extensions, "space"));
    if model.refresh_pending() {
        model.refresh(&mut ws.extensions);
    }
    assert_eq!(
        buttons(&model),
        vec!["Znowu [1]", "Trudne [2]", "Dobrze [3]", "Łatwe [4]"]
    );
    assert!(row_of(&model, "divider", 0).is_some());

    let grades_row = row_of(&model, "row", 1).expect("grades row");
    let grades = model.controls(grades_row).expect("grades controls");
    assert_eq!(grades.role_by_name(2, "controlHint").to_qstring(), "10 min");
    assert_eq!(grades.role_by_name(0, "controlTone").to_qstring(), "danger");

    assert!(model.activate_key(&mut ws.extensions, "3"));
    if model.refresh_pending() {
        model.refresh(&mut ws.extensions);
    }
    assert!(
        ws.read_note(DECK)
            .contains("Stolica **Peru**::Lima <!--SR:!fsrs,")
    );
    assert!(
        ws.read_note("Fiszki/Powtórki 2026-11.md")
            .contains("- 2026-11-20 18:30 dobrze · nowa · Stolica Peru")
    );
    let q2 = row_of(&model, "markdown", 0).expect("second card");
    assert_eq!(
        model.role_by_name(q2, "lineTitle").to_qstring(),
        "Stolica Chile"
    );

    assert!(buttons(&model).contains(&"Cofnij [u]".to_string()));
    ws.extensions.take_events();
    assert!(model.activate_key(&mut ws.extensions, "u"));
    if model.refresh_pending() {
        model.refresh(&mut ws.extensions);
    }
    assert_eq!(ws.read_note(DECK), DECK_TEXT);
    assert!(
        !ws.read_note("Fiszki/Powtórki 2026-11.md")
            .contains("Stolica Peru")
    );
    let q_back = row_of(&model, "markdown", 0).expect("undone card");
    assert_eq!(
        model.role_by_name(q_back, "lineTitle").to_qstring(),
        "Stolica Peru"
    );
    assert!(buttons(&model).contains(&"Dobrze [3]".to_string()));
    assert!(messages(&mut ws).contains(&"info: Cofnięto ocenę".to_string()));
}

#[test]
fn notes_by_keys() {
    let note = "---\ntags: [review]\nsr-due: 2026-11-19\nsr-interval: 4\nsr-ease: 260\n---\n# Notatka\n\nTreść **ąę**\n";
    let mut ws = open_flashcards(&[
        (DECK, DECK_TEXT),
        ("Notatka.md", note),
        ("Nowa.md", "#review\n\nDruga\n"),
    ]);
    let mut model = ExtensionViewModel::new();
    draw(&mut ws, &mut model, "decks");

    let mut found = false;
    for i in 0..model.row_count() {
        if let Some(c) = model.controls(i) {
            for k in 0..c.row_count() {
                if c.role_by_name(k, "controlText").to_qstring() == "Notatki do powtórki" {
                    found = true;
                }
            }
        }
    }
    assert!(found);

    draw(&mut ws, &mut model, "notes");
    let body = row_of(&model, "markdown", 0).expect("note markdown");
    assert!(body > 0);
    let html = model.role_by_name(body, "lineHtml").to_qstring();
    assert!(html.contains("<b>ąę</b>"), "html was {html}");
    assert!(
        !model
            .role_by_name(body, "lineTitle")
            .to_qstring()
            .contains("sr-due")
    );
    let btns = buttons(&model);
    assert_eq!(&btns[..3], &["Trudne [1]", "Dobrze [2]", "Łatwe [3]"]);
    assert!(btns.contains(&"Pomiń [s]".to_string()));

    let grades = model
        .controls(row_of(&model, "row", 1).expect("grades row"))
        .expect("grades controls");
    assert_eq!(grades.role_by_name(1, "controlHint").to_qstring(), "12 dni");

    assert!(model.activate_key(&mut ws.extensions, "2"));
    if model.refresh_pending() {
        model.refresh(&mut ws.extensions);
    }
    assert!(
        ws.read_note("Notatka.md")
            .contains("sr-due: 2026-12-02\nsr-interval: 12\nsr-ease: 260\n")
    );
    let next_body = row_of(&model, "markdown", 0).expect("second note");
    assert!(
        model
            .role_by_name(next_body, "lineTitle")
            .to_qstring()
            .contains("Druga")
    );

    assert!(model.activate_key(&mut ws.extensions, "s"));
    if model.refresh_pending() {
        model.refresh(&mut ws.extensions);
    }
    assert!(buttons(&model).contains(&"Pokaż pominięte []".to_string()));

    assert!(model.activate_key(&mut ws.extensions, "u"));
    if model.refresh_pending() {
        model.refresh(&mut ws.extensions);
    }
    assert_eq!(ws.read_note("Notatka.md"), note);
    let undone_body = row_of(&model, "markdown", 0).expect("undone note");
    assert!(
        model
            .role_by_name(undone_body, "lineTitle")
            .to_qstring()
            .contains("Notatka")
    );

    let mut custom = VariantMap::new();
    custom.insert("newPerDay".into(), Variant::Int(20));
    custom.insert("reviewTags".into(), vtext("powtórka"));
    ws.extensions.set_flashcard_settings(custom);
    model.refresh(&mut ws.extensions);
    assert_eq!(row_of(&model, "markdown", 0), None);
    assert!(row_of(&model, "empty", 0).is_some());
}

#[test]
fn settings_and_due_count() {
    let mut ws = open_flashcards(&[(DECK, DECK_TEXT)]);
    ws.extensions.take_events();
    ws.extensions.refresh_flashcards_due();
    assert_eq!(ws.extensions.flashcards_due(), 3);

    let mut limited = VariantMap::new();
    limited.insert("newPerDay".into(), Variant::Int(2));
    ws.extensions.set_flashcard_settings(limited);
    ws.extensions.on_timer(ExtensionTimer::FlashcardsDue);
    assert_eq!(ws.extensions.flashcards_due(), 2);

    let due_events = ws
        .extensions
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, ExtensionsEvent::FlashcardsDueChanged))
        .count();
    assert!(due_events >= 2);

    let mut model = ExtensionViewModel::new();
    draw(&mut ws, &mut model, "decks");
    let tiles = model.role_by_name(0, "lineItems").to_list();
    assert_eq!(
        tiles[1]
            .to_map()
            .get("value")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("2")
    );

    ws.extensions.set_enabled(Vec::new());
    ws.extensions.refresh_flashcards_due();
    assert_eq!(ws.extensions.flashcards_due(), 0);
    model.refresh(&mut ws.extensions);
    assert_eq!(model.row_count(), 0);
}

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
