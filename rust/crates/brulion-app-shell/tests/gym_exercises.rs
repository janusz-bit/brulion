//! `gym.exercises`: the full bundled exercise catalog (`brulion-extensions/builtin/exercises.json`,
//! 879 exercises, with their Polish and English instructions and free-exercise-db frames) searched
//! by the shell itself, so the Tauri apps and the browser WASM build list the same exercises.

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig, UiLanguage};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const CATALOG_SIZE: u64 = 879;

fn shell(language: UiLanguage) -> AppShell {
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 15).at(9, 0, 0, 0),
        1_797_325_200_000,
    ));
    AppShell::new(
        Arc::new(MemFs::new()),
        clock,
        ShellConfig {
            platform: PlatformKind::Web,
            language,
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    )
}

fn search(shell: &mut AppShell, params: Value) -> Value {
    shell
        .handle_rpc("gym.exercises", params)
        .expect("gym.exercises answers")
}

fn ids(result: &Value) -> Vec<&str> {
    result["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_str().expect("id"))
        .collect()
}

fn item<'a>(result: &'a Value, id: &str) -> &'a Value {
    result["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["id"] == id)
        .unwrap_or_else(|| panic!("{id} in {:?}", ids(result)))
}

#[test]
fn lists_the_whole_catalog_without_a_notebook() {
    let mut shell = shell(UiLanguage::Pl);
    let all = search(&mut shell, json!({ "limit": 2000 }));
    assert_eq!(all["total"], CATALOG_SIZE);
    assert_eq!(all["items"].as_array().unwrap().len() as u64, CATALOG_SIZE);
    assert_eq!(all["locale"], "pl");
    // Far beyond the 16 exercises `gym.summary` carries.
    item(&all, "barbell-rear-delt-row");
    item(&all, "bent-over-two-dumbbell-row");

    // Without a limit: the first page only, the total still the whole catalog's.
    let page = search(&mut shell, json!({}));
    assert_eq!(page["total"], CATALOG_SIZE);
    assert_eq!(page["items"].as_array().unwrap().len(), 40);
    // `null` params are the same as `{}`.
    let null = shell
        .handle_rpc("gym.exercises", Value::Null)
        .expect("null params");
    assert_eq!(null["total"], CATALOG_SIZE);
    // A zero limit still gives one row.
    let one = search(&mut shell, json!({ "limit": 0 }));
    assert_eq!(one["items"].as_array().unwrap().len(), 1);
}

#[test]
fn folds_polish_diacritics_and_case() {
    let mut shell = shell(UiLanguage::Pl);
    for query in [
        "wyciskanie sztangi leżąc",
        "WYCISKANIE SZTANGI LEZAC",
        "wyciskanie lezac",
        "Ławka",
        "lawka",
    ] {
        let found = search(&mut shell, json!({ "query": query, "locale": "pl" }));
        assert_eq!(
            ids(&found).first().copied(),
            Some("bench-press"),
            "query {query:?}: {:?}",
            ids(&found)
        );
        let bench = item(&found, "bench-press");
        assert_eq!(bench["name"], "Wyciskanie sztangi leżąc");
        assert_eq!(bench["namePl"], "Wyciskanie sztangi leżąc");
        assert_eq!(bench["nameEn"], "Bench press");
    }
    // A Polish word inside a longer name, any case, no diacritics.
    let rows = search(&mut shell, json!({ "query": "wioslowanie", "limit": 200 }));
    assert!(rows["total"].as_u64().unwrap() >= 3, "{rows}");
    item(&rows, "barbell-row");
    item(&rows, "bent-over-two-dumbbell-row");
}

#[test]
fn finds_exercises_by_alias_and_id_first() {
    let mut shell = shell(UiLanguage::En);
    // An exact alias ranks its exercise first.
    let squats = search(&mut shell, json!({ "query": "Squats" }));
    assert_eq!(ids(&squats)[0], "back-squat");
    let swing = search(&mut shell, json!({ "query": "KB swing" }));
    assert_eq!(ids(&swing)[0], "kettlebell-swing");
    let polish_alias = search(&mut shell, json!({ "query": "Przysiad głęboki" }));
    assert_eq!(ids(&polish_alias)[0], "barbell-full-squat");
    let by_id = search(&mut shell, json!({ "query": "bulgarian-split-squat" }));
    assert_eq!(ids(&by_id)[0], "bulgarian-split-squat");
    // Nothing matches: an empty page, the facets still the whole catalog's.
    let none = search(&mut shell, json!({ "query": "zzzz-nie-ma-takiego" }));
    assert_eq!(none["total"], 0);
    assert!(none["items"].as_array().unwrap().is_empty());
    assert_eq!(none["muscles"].as_array().unwrap().len(), 17);
}

#[test]
fn filters_by_muscles_and_equipment() {
    let mut shell = shell(UiLanguage::Pl);
    // The facets: every muscle group and every piece of equipment with localized labels.
    let all = search(&mut shell, json!({ "limit": 1 }));
    let muscles = all["muscles"].as_array().unwrap();
    assert_eq!(muscles.len(), 17);
    let calves = muscles.iter().find(|m| m["id"] == "calves").unwrap();
    assert_eq!(calves["label"], "łydki");
    assert_eq!(calves["count"], 28);
    let equipment = all["equipment"].as_array().unwrap();
    assert_eq!(equipment.len(), 12);
    let kettlebell = equipment.iter().find(|e| e["id"] == "kettlebell").unwrap();
    assert_eq!(kettlebell["count"], 57);
    let body = equipment.iter().find(|e| e["id"] == "body-only").unwrap();
    assert_eq!(body["label"], "masa ciała");

    // Primary muscles, any of them (an id, a Polish or English label, a synonym).
    let chest = search(&mut shell, json!({ "muscles": ["chest"], "limit": 2000 }));
    assert_eq!(chest["total"], 85);
    for row in chest["items"].as_array().unwrap() {
        assert!(
            row["primaryMuscles"]
                .as_array()
                .unwrap()
                .contains(&json!("chest"))
        );
    }
    let by_label = search(&mut shell, json!({ "muscles": ["ŁYDKI"], "limit": 1 }));
    assert_eq!(by_label["total"], 28);
    let either = search(
        &mut shell,
        json!({ "muscles": ["calves", "klatka piersiowa"], "limit": 1 }),
    );
    assert_eq!(either["total"], 28 + 85);

    // Equipment, any of it.
    let bells = search(
        &mut shell,
        json!({ "equipment": ["kettlebell"], "limit": 2000 }),
    );
    assert_eq!(bells["total"], 57);
    for row in bells["items"].as_array().unwrap() {
        assert_eq!(row["equipment"], "kettlebell");
        assert_eq!(row["equipmentLabel"], "kettlebell");
    }
    let two = search(
        &mut shell,
        json!({ "equipment": ["kettlebell", "ez-bar"], "limit": 1 }),
    );
    assert_eq!(two["total"], 57 + 9);

    // Filters and a query together.
    let swing = search(
        &mut shell,
        json!({ "query": "swing", "equipment": ["kettlebell"], "muscles": ["glutes"] }),
    );
    assert_eq!(ids(&swing)[0], "kettlebell-swing");
    let none = search(
        &mut shell,
        json!({ "query": "swing", "equipment": ["barbell"], "muscles": ["glutes"] }),
    );
    assert!(!ids(&none).contains(&"kettlebell-swing"));

    // The single `muscleGroup` of `ext_vm_exercises_search`: primary or secondary.
    let group = search(
        &mut shell,
        json!({ "query": "przysiad", "muscleGroup": "łydki", "limit": 200 }),
    );
    item(&group, "back-squat");
    // An unknown muscle matches nothing rather than everything.
    let unknown = search(&mut shell, json!({ "muscles": ["skrzydła"] }));
    assert_eq!(unknown["total"], 0);
}

#[test]
fn carries_localized_instructions_and_labels() {
    let mut shell = shell(UiLanguage::Pl);
    let pl = search(&mut shell, json!({ "query": "back-squat" }));
    let squat = item(&pl, "back-squat");
    assert_eq!(squat["name"], "Przysiad ze sztangą");
    let steps = squat["instructions"].as_array().unwrap();
    assert_eq!(steps.len(), 6);
    assert!(
        steps[0]
            .as_str()
            .unwrap()
            .starts_with("Ze względów bezpieczeństwa")
    );
    assert_eq!(squat["primaryMuscleLabels"], json!(["czworogłowe uda"]));
    assert_eq!(squat["levelLabel"], "początkujący");

    let en = search(&mut shell, json!({ "query": "back-squat", "locale": "en" }));
    assert_eq!(en["locale"], "en");
    let squat = item(&en, "back-squat");
    assert_eq!(squat["name"], "Back squat");
    assert!(
        squat["instructions"][0]
            .as_str()
            .unwrap()
            .starts_with("This exercise is best performed inside a squat rack")
    );
    assert_eq!(squat["primaryMuscleLabels"], json!(["quadriceps"]));

    // Without a locale: the shell's own language (German reads the English catalog).
    let mut german = self::shell(UiLanguage::De);
    let de = search(&mut german, json!({ "query": "back-squat" }));
    assert_eq!(de["locale"], "de");
    assert_eq!(item(&de, "back-squat")["name"], "Back squat");
}

#[test]
fn carries_free_exercise_db_pictures() {
    let mut shell = shell(UiLanguage::Pl);
    let found = search(&mut shell, json!({ "query": "przysiad ze sztangą" }));
    let squat = item(&found, "back-squat");
    let pictures = squat["pictures"].as_array().expect("pictures");
    assert_eq!(pictures.len(), 2);
    let first = pictures[0].as_str().unwrap();
    assert!(first.starts_with("https://raw.githubusercontent.com/yuhonas/free-exercise-db/"));
    assert!(first.ends_with("/Barbell_Squat/0.jpg"));
    assert!(
        pictures[1]
            .as_str()
            .unwrap()
            .ends_with("/Barbell_Squat/1.jpg")
    );
    // An exercise of the full catalog only, not of the 16 built-ins.
    let row = search(&mut shell, json!({ "query": "Barbell Rear Delt Row" }));
    let row = item(&row, "barbell-rear-delt-row");
    assert!(
        row["pictures"][0]
            .as_str()
            .unwrap()
            .ends_with("/Barbell_Rear_Delt_Row/0.jpg")
    );
    // An exercise with no frames leaves the key out.
    let swing = search(&mut shell, json!({ "query": "kettlebell-swing" }));
    assert!(item(&swing, "kettlebell-swing").get("pictures").is_none());
}

#[test]
fn malformed_params_are_refused() {
    let mut shell = shell(UiLanguage::Pl);
    for bad in [
        json!({ "limit": "dużo" }),
        json!({ "muscles": "chest" }),
        json!({ "query": 5 }),
        json!([1, 2]),
    ] {
        let err = shell
            .handle_rpc("gym.exercises", bad.clone())
            .expect_err("malformed params refused");
        assert_eq!(err.code, "invalid_params", "{bad}: {err:?}");
    }
}
