//! Regression and parity tests for `docs/SYNTAX.md` ("Gym"):
//! 1. Weights written without a unit are read in the gym's `unit` setting (`kg` or `lb`).
//! 2. Workouts linked to a plan via `plan:: [[...]]` inherit the plan's `przerwa::` / `rest::`
//!    (both existing journal notes and freshly started workouts, without rewriting old notes).
//! 3. Progression steps (`progresja::` / `progression::`) convert between `kg`, `lb` / `lbs`,
//!    and the gym's unit setting.
//! 4. `brulion-app-shell`'s `gym.rs` and the compiled `silownia.wasm` plugin agree on the same
//!    notebook.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig, UiLanguage};
use brulion_extensions::builtin::builtin_extension;
use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
use brulion_extensions::{Host, Variant, VariantExt, VariantMap, vtext};
use brulion_host::testing::FixedClock;
use brulion_index::VaultIndex;
use brulion_notebook::dialect_config;
use brulion_vault::{MemFs, Vault, VaultClock};
use brulion_wasm_plugins::{WasmEngine, WasmLimits, WasmPlugin};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const TODAY_PATH: &str = "journals/2026-12-17.md";
const PAST_PATH: &str = "journals/2026-12-10.md";
const TODAY_ABS: &str = "/vault/journals/2026-12-17.md";
const LB_PER_KG: f64 = 2.204_622_621_8;

fn make_fs(files: &[(&str, &str)]) -> MemFs {
    let fs = MemFs::new();
    assert!(fs.mkdir_p("/vault/journals"));
    for &(path, content) in files {
        assert!(fs.write_file(&format!("/vault/{path}"), content.as_bytes(), None));
    }
    fs
}

fn open_shell(fs: &MemFs, language: UiLanguage) -> AppShell {
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 17).at(18, 0, 0, 0),
        1_797_530_400_000,
    ));
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language,
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    );
    shell.open_vault("/vault").expect("vault opens");
    shell
}

fn rpc(shell: &mut AppShell, method: &str, params: Value) -> Value {
    shell
        .handle_rpc(method, params)
        .unwrap_or_else(|error| panic!("{method}: {error:?}"))
}

fn set_gym(shell: &mut AppShell, key: &str, value: Value) {
    rpc(
        shell,
        "extensions.setSetting",
        json!({ "extensionId": "silownia", "key": key, "value": value }),
    );
}

#[derive(Debug)]
struct TestVaultClock;

impl VaultClock for TestVaultClock {
    fn now_ms(&self) -> i64 {
        1_797_530_400_000
    }
    fn time_zone(&self) -> TimeZone {
        TimeZone::UTC
    }
}

fn open_silownia_plugin(
    files: &[(&str, &str)],
    language: &str,
    unit: &str,
    rest: i64,
) -> (WasmEngine, Rc<RefCell<NotebookHost>>) {
    let fs = make_fs(files);
    let mut vault = Vault::new("/vault", "/state", Arc::new(fs), Arc::new(TestVaultClock));
    vault.open().expect("open mem vault");
    let cfg = dialect_config(vault.config());
    let mut index = VaultIndex::new(cfg);
    for &(path, content) in files {
        index.update(path, content);
    }
    vault.take_events();

    let vault = Rc::new(RefCell::new(vault));
    let index = Rc::new(RefCell::new(index));
    let now = date(2026, 12, 17).at(18, 0, 0, 0);
    let options = HostOptions {
        now: Some(Rc::new(move || now)),
        language: language.into(),
        ui_language: language.into(),
        update_index: true,
        ..HostOptions::default()
    };
    let host = Rc::new(RefCell::new(NotebookHost::new(vault, index, options)));
    let _ = host
        .borrow_mut()
        .set_setting("silownia", "unit", &vtext(unit));
    let _ = host
        .borrow_mut()
        .set_setting("silownia", "rest", &Variant::Int(rest));

    let engine = WasmEngine::new();
    engine
        .start(host.clone(), WasmLimits::default())
        .expect("start wasm engine");
    let wasm = brulion_wasm_plugins::builtin_wasm_plugin("silownia")
        .expect("built-in silownia.wasm embedded");
    let mut plugin = WasmPlugin::new("silownia", wasm.bytes)
        .named("silownia")
        .permissions(["write"]);
    plugin.data = builtin_extension("silownia").data;
    let loaded = engine.load(&plugin);
    assert!(loaded.ok(), "failed to load silownia.wasm: {loaded:?}");
    (engine, host)
}

fn find_card(v: &Variant, exercise: &str) -> Option<Variant> {
    if v.get("type").to_qstring() == "card" {
        let mut found = false;
        for line in v.get("children").to_list() {
            for ctrl in line.get("children").to_list() {
                if ctrl.get("page").to_qstring() == exercise {
                    found = true;
                    break;
                }
            }
            if found {
                break;
            }
        }
        if found {
            return Some(v.clone());
        }
    }
    for child in v.get("children").to_list() {
        if let Some(hit) = find_card(&child, exercise) {
            return Some(hit);
        }
    }
    None
}

fn find_button_rest(v: &Variant) -> Option<i64> {
    if v.get("type").to_qstring() == "button" {
        let rest = v.get("args").get("rest");
        if !rest.is_null() {
            return Some(rest.to_i64());
        }
    }
    for child in v.get("children").to_list() {
        if let Some(hit) = find_button_rest(&child) {
            return Some(hit);
        }
    }
    None
}

fn approx(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn find_exercise<'a>(summary: &'a Value, name: &str) -> &'a Value {
    summary["todayWorkouts"][0]["exercises"]
        .as_array()
        .expect("exercises")
        .iter()
        .find(|e| e["name"] == name)
        .unwrap_or_else(|| panic!("exercise {name} not found in {summary}"))
}

fn find_plan_exercise<'a>(summary: &'a Value, plan_title: &str, name: &str) -> &'a Value {
    let plan = summary["plans"]
        .as_array()
        .expect("plans")
        .iter()
        .find(|p| p["title"] == plan_title)
        .unwrap_or_else(|| panic!("plan {plan_title} not found in {summary}"));
    plan["exercises"]
        .as_array()
        .expect("plan exercises")
        .iter()
        .find(|e| e["name"] == name)
        .unwrap_or_else(|| panic!("plan exercise {name} not found in {plan}"))
}

fn variant_text(v: &Variant) -> String {
    match v {
        Variant::String(s) => s.clone(),
        Variant::List(items) => items.iter().map(variant_text).collect::<Vec<_>>().join(""),
        Variant::Map(m) => m
            .get("text")
            .map(Variant::to_qstring)
            .unwrap_or_else(|| v.to_qstring()),
        _ => v.to_qstring(),
    }
}

#[test]
fn unitless_weights_use_the_gym_setting_and_keep_unloaded_lines_unloaded() {
    let journal = concat!(
        "- Trening #trening\r\n",
        "  - [x] [[Przysiad]] 60 5×5\r\n",
        "  - [x] [[Wyciskanie leżąc]] 72,5 5×5\r\n",
        "  - [x] [[Martwy ciąg]] 60 × 5, 5, 4\r\n",
        "  - [x] [[Wiosłowanie]] 72,5 × 5,5,4\r\n",
        "  - [x] [[Opad]] 5×5 60\r\n",
        "  - [x] [[Bark]] 5 × 5 × 60\r\n",
        "  - [x] [[Podciąganie]] 3×8\r\n",
        "  - [x] [[Pompki]] 5, 5, 4\r\n",
        "  - [x] [[Pompki wąsko]] 5,5,4\r\n",
        "  - [x] [[Brzuszki]] 10\r\n",
        "  - [x] [[Deska]] 3×60 s\r\n",
        "  - [x] [[Bieg]] 5 km 27:30\r\n",
        "- Zażółć gęślą jaźń\r\n",
    );

    let fs = make_fs(&[(TODAY_PATH, journal)]);
    let mut shell = open_shell(&fs, UiLanguage::Pl);

    // Default unit: kg
    let summary_kg = rpc(&mut shell, "gym.summary", json!({}));

    let squat = find_exercise(&summary_kg, "Przysiad");
    assert_eq!(squat["sets"].as_array().unwrap().len(), 5, "{squat}");
    assert_eq!(squat["sets"][0]["weight"], 60.0, "{squat}");
    assert_eq!(squat["sets"][0]["reps"], 5, "{squat}");
    assert_eq!(squat["volume"], 1500.0, "{squat}");
    assert!(
        approx(squat["est1rm"].as_f64().unwrap(), 70.0, 0.1),
        "{squat}"
    );

    let bench = find_exercise(&summary_kg, "Wyciskanie leżąc");
    assert_eq!(bench["sets"].as_array().unwrap().len(), 5, "{bench}");
    assert_eq!(bench["sets"][0]["weight"], 72.5, "{bench}");
    assert!(
        approx(bench["volume"].as_f64().unwrap(), 1812.5, 0.1),
        "{bench}"
    );

    let dl = find_exercise(&summary_kg, "Martwy ciąg");
    assert_eq!(dl["sets"].as_array().unwrap().len(), 3, "{dl}");
    assert_eq!(dl["sets"][0]["weight"], 60.0, "{dl}");
    assert_eq!(dl["sets"][0]["reps"], 5, "{dl}");
    assert_eq!(dl["sets"][2]["reps"], 4, "{dl}");
    assert_eq!(dl["volume"], 840.0, "{dl}");

    let row = find_exercise(&summary_kg, "Wiosłowanie");
    assert_eq!(row["sets"].as_array().unwrap().len(), 3, "{row}");
    assert_eq!(row["sets"][0]["weight"], 72.5, "{row}");
    assert_eq!(row["sets"][2]["reps"], 4, "{row}");

    let opad = find_exercise(&summary_kg, "Opad");
    assert_eq!(opad["sets"].as_array().unwrap().len(), 5, "{opad}");
    assert_eq!(opad["sets"][0]["weight"], 60.0, "{opad}");
    assert_eq!(opad["sets"][0]["reps"], 5, "{opad}");

    let bark = find_exercise(&summary_kg, "Bark");
    assert_eq!(bark["sets"].as_array().unwrap().len(), 5, "{bark}");
    assert_eq!(bark["sets"][0]["weight"], 60.0, "{bark}");
    assert_eq!(bark["sets"][0]["reps"], 5, "{bark}");

    // Unloaded, timed, and distance lines stay unloaded.
    for unloaded in ["Podciąganie", "Pompki", "Pompki wąsko", "Brzuszki"] {
        let ex = find_exercise(&summary_kg, unloaded);
        assert!(
            ex["sets"]
                .as_array()
                .unwrap()
                .iter()
                .all(|s| s["weight"].is_null()),
            "{unloaded} should remain unloaded: {ex}"
        );
    }
    let plank = find_exercise(&summary_kg, "Deska");
    assert_eq!(plank["sets"].as_array().unwrap().len(), 3, "{plank}");
    assert_eq!(plank["sets"][0]["durationSec"], 60, "{plank}");
    assert!(plank["sets"][0]["weight"].is_null(), "{plank}");

    let run = find_exercise(&summary_kg, "Bieg");
    assert_eq!(run["sets"][0]["distanceKm"], 5.0, "{run}");
    assert_eq!(run["sets"][0]["durationSec"], 1650, "{run}");

    // With setting = lb, a unitless line is read in lb and converted when viewing in kg.
    set_gym(&mut shell, "unit", json!("lb"));
    let summary_lb = rpc(&mut shell, "gym.summary", json!({}));
    let squat_lb = find_exercise(&summary_lb, "Przysiad");
    assert_eq!(squat_lb["sets"][0]["weight"], 60.0, "{squat_lb}");
    assert_eq!(squat_lb["volume"], 1500.0, "{squat_lb}");

    let summary_lb_viewed_in_kg = rpc(&mut shell, "gym.summary", json!({ "unit": "kg" }));
    let squat_converted = find_exercise(&summary_lb_viewed_in_kg, "Przysiad");
    assert!(
        approx(
            squat_converted["sets"][0]["weight"].as_f64().unwrap(),
            60.0 / LB_PER_KG,
            0.1
        ),
        "{squat_converted}"
    );

    // Existing journal bytes (CRLF + Polish letters) are untouched.
    assert_eq!(
        String::from_utf8(fs.file(TODAY_ABS).expect("journal")).expect("utf8"),
        journal
    );
}

#[test]
fn workouts_inherit_rest_time_from_their_plan_page() {
    let plan_a = "tags:: plan-treningowy\nprzerwa:: 3 min\n\n- [[Przysiad]] 3×5\n";
    let plan_b = "tags:: workout-plan\nrest:: 1:30\n\n- [[Wyciskanie]] 3×5\n";
    let plan_c = "tags:: plan-treningowy\nprzerwa:: 2,5 min\n\n- [[Wiosłowanie]] 3×5\n";
    let plan_no_rest = "tags:: plan-treningowy\n\n- [[Podciąganie]] MC 3×8\n";
    let journal = "\
- Trening A #trening\n  plan:: [[Trening A]]\n  - [x] [[Przysiad]] 100 kg 3×5\n\n\
- Trening A własna przerwa #trening\n  plan:: [[Trening A]]\n  przerwa:: 90 sek\n  - [x] [[Przysiad]] 100 kg 3×5\n\n\
- Plan B #trening\n  plan:: [[Plan B]]\n  - [x] [[Wyciskanie]] 80 kg 3×5\n\n\
- Plan C #trening\n  plan:: [[Plan C]]\n  - [x] [[Wiosłowanie]] 60 kg 3×5\n\n\
- Plan bez przerwy #trening\n  plan:: [[Plan bez przerwy]]\n  - [x] [[Podciąganie]] MC 3×8\n";

    let fs = make_fs(&[
        ("Trening A.md", plan_a),
        ("Plan B.md", plan_b),
        ("Plan C.md", plan_c),
        ("Plan bez przerwy.md", plan_no_rest),
        (TODAY_PATH, journal),
    ]);
    let mut shell = open_shell(&fs, UiLanguage::Pl);
    set_gym(&mut shell, "rest", json!(45));

    let summary = rpc(&mut shell, "gym.summary", json!({}));
    let workouts = summary["todayWorkouts"].as_array().expect("todayWorkouts");
    assert_eq!(workouts.len(), 5, "{summary}");
    assert_eq!(workouts[0]["restSeconds"], 180, "{}", workouts[0]);
    assert_eq!(workouts[1]["restSeconds"], 90, "{}", workouts[1]);
    assert_eq!(workouts[2]["restSeconds"], 90, "{}", workouts[2]);
    assert_eq!(workouts[3]["restSeconds"], 150, "{}", workouts[3]);
    assert_eq!(workouts[4]["restSeconds"], 45, "{}", workouts[4]);

    // Existing journal bytes are unchanged.
    assert_eq!(
        String::from_utf8(fs.file(TODAY_ABS).expect("journal")).expect("utf8"),
        journal
    );

    // Starting a workout from a plan also resolves the plan's rest time (not the 45 s setting).
    let fs2 = make_fs(&[("Trening A.md", plan_a)]);
    let mut shell2 = open_shell(&fs2, UiLanguage::Pl);
    set_gym(&mut shell2, "rest", json!(45));
    let started = rpc(
        &mut shell2,
        "gym.startPlan",
        json!({ "planPageId": "Trening A.md" }),
    );
    assert_eq!(
        started["summary"]["todayWorkouts"][0]["restSeconds"], 180,
        "{started}"
    );
}

#[test]
fn progression_steps_convert_between_kg_lb_and_setting_unit() {
    let plan = concat!(
        "tags:: plan-treningowy\n",
        "przerwa:: 3 min\n\n",
        "- [[Przysiad]] 3×5\n  progresja:: +5 kg\n",
        "- [[Wyciskanie leżąc]] 3×5\n  progression:: +5 lb\n",
        "- [[Wiosłowanie]] 3×5\n  progression:: +5 lbs\n",
        "- [[Martwy ciąg]] 3×5\n  progresja:: +2,5\n",
        "- [[Wyciskanie żołnierskie]] 3×5\n  progresja:: -2,5 kg\n",
    );

    let past = concat!(
        "- Trening #trening\n",
        "  - [x] [[Przysiad]] 225 lb 3×5\n",
        "  - [x] [[Wyciskanie leżąc]] 100 kg 3×5\n",
        "  - [x] [[Wiosłowanie]] 80 kg 3×5\n",
        "  - [x] [[Martwy ciąg]] 140 3×5\n",
        "  - [x] [[Wyciskanie żołnierskie]] 60 kg 3×5\n",
    );

    // In lb mode:
    let fs_lb = make_fs(&[("Plan.md", plan), (PAST_PATH, past)]);
    let mut shell_lb = open_shell(&fs_lb, UiLanguage::Pl);
    set_gym(&mut shell_lb, "unit", json!("lb"));
    let summary_lb = rpc(&mut shell_lb, "gym.summary", json!({}));

    let squat_lb = find_plan_exercise(&summary_lb, "Plan", "Przysiad");
    assert!(
        approx(
            squat_lb["progressionStep"].as_f64().unwrap(),
            5.0 * LB_PER_KG,
            0.1
        ),
        "{squat_lb}"
    );
    assert!(
        approx(
            squat_lb["suggestedWeight"].as_f64().unwrap(),
            225.0 + 5.0 * LB_PER_KG,
            0.1
        ),
        "{squat_lb}"
    );

    let dl_lb = find_plan_exercise(&summary_lb, "Plan", "Martwy ciąg");
    assert_eq!(dl_lb["progressionStep"], 2.5, "{dl_lb}");
    assert_eq!(dl_lb["suggestedWeight"], 142.5, "{dl_lb}");

    let ohp_lb = find_plan_exercise(&summary_lb, "Plan", "Wyciskanie żołnierskie");
    assert_eq!(
        ohp_lb["progressionStep"], 5.0,
        "negative step ignored: {ohp_lb}"
    );

    // In kg mode:
    let fs_kg = make_fs(&[("Plan.md", plan), (PAST_PATH, past)]);
    let mut shell_kg = open_shell(&fs_kg, UiLanguage::Pl);
    set_gym(&mut shell_kg, "unit", json!("kg"));
    let summary_kg = rpc(&mut shell_kg, "gym.summary", json!({}));

    let bench_kg = find_plan_exercise(&summary_kg, "Plan", "Wyciskanie leżąc");
    assert!(
        approx(
            bench_kg["progressionStep"].as_f64().unwrap(),
            5.0 / LB_PER_KG,
            0.1
        ),
        "{bench_kg}"
    );
    assert!(
        approx(
            bench_kg["suggestedWeight"].as_f64().unwrap(),
            100.0 + 5.0 / LB_PER_KG,
            0.1
        ),
        "{bench_kg}"
    );

    let row_kg = find_plan_exercise(&summary_kg, "Plan", "Wiosłowanie");
    assert!(
        approx(
            row_kg["suggestedWeight"].as_f64().unwrap(),
            80.0 + 5.0 / LB_PER_KG,
            0.1
        ),
        "{row_kg}"
    );

    let dl_kg = find_plan_exercise(&summary_kg, "Plan", "Martwy ciąg");
    assert_eq!(dl_kg["progressionStep"], 2.5, "{dl_kg}");
    assert_eq!(dl_kg["suggestedWeight"], 142.5, "{dl_kg}");

    let ohp_kg = find_plan_exercise(&summary_kg, "Plan", "Wyciskanie żołnierskie");
    assert_eq!(
        ohp_kg["progressionStep"], 2.5,
        "negative step ignored: {ohp_kg}"
    );
}

#[test]
fn gym_rs_and_silownia_plugin_agree_on_the_same_notebook() {
    let plan = concat!(
        "tags:: plan-treningowy\n",
        "przerwa:: 3 min\n\n",
        "- [[Przysiad]] 3×5\n  progresja:: +5 kg\n",
        "- [[Wyciskanie leżąc]] 3×5\n  progression:: +5 lb\n",
    );
    let past = concat!(
        "- Trening A #trening\n",
        "  plan:: [[Trening A]]\n",
        "  - [x] [[Przysiad]] 225 3×5\n",
        "  - [x] [[Wyciskanie leżąc]] 72,5 3×5\n",
    );
    let today = concat!(
        "- Trening A #trening\n",
        "  plan:: [[Trening A]]\n",
        "  - [ ] [[Przysiad]] 225 3×5\n",
    );
    let files = [
        ("Trening A.md", plan),
        (PAST_PATH, past),
        (TODAY_PATH, today),
    ];

    // Both evaluated with unit = "lb" and rest = 45.
    let fs_lb = make_fs(&files);
    let mut shell_lb = open_shell(&fs_lb, UiLanguage::Pl);
    set_gym(&mut shell_lb, "unit", json!("lb"));
    set_gym(&mut shell_lb, "rest", json!(45));
    let summary_lb = rpc(&mut shell_lb, "gym.summary", json!({}));

    let (plugin_lb, _host_lb) = open_silownia_plugin(&files, "pl", "lb", 45);
    let today_tree_lb = plugin_lb.render("silownia", "today", &VariantMap::new());
    assert!(today_tree_lb.ok(), "{}", today_tree_lb.error);
    let squat_card = find_card(&today_tree_lb.value, "Przysiad").expect("plugin Przysiad card");
    let plugin_rest = find_button_rest(&squat_card).expect("plugin rest arg");
    assert_eq!(plugin_rest, 180);
    assert_eq!(summary_lb["todayWorkouts"][0]["restSeconds"], plugin_rest);

    let mut macro_params = VariantMap::new();
    macro_params.insert("args".into(), Variant::List(vec![vtext("Przysiad")]));
    let plugin_rec_lb = plugin_lb.run_macro("silownia", "rekord", &macro_params, None);
    assert!(plugin_rec_lb.ok(), "{}", plugin_rec_lb.error);
    let rec_text_lb = variant_text(&plugin_rec_lb.value);
    assert!(
        rec_text_lb.contains("225 lb × 5"),
        "plugin record: {rec_text_lb}"
    );
    assert!(
        rec_text_lb.contains("262,5 lb"),
        "plugin record: {rec_text_lb}"
    );

    let shell_squat_1rm_lb = summary_lb["progress"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "Przysiad")
        .expect("shell Przysiad progress")["pr1rm"]
        .as_f64()
        .unwrap();
    assert!(
        approx(shell_squat_1rm_lb, 262.5, 0.1),
        "{shell_squat_1rm_lb}"
    );

    let mut plan_params = VariantMap::new();
    plan_params.insert("args".into(), Variant::List(vec![vtext("Trening A")]));
    let plugin_plan_lb = plugin_lb.run_variable("silownia", "plan", &plan_params, None);
    assert!(plugin_plan_lb.ok(), "{}", plugin_plan_lb.error);
    let plan_text_lb = plugin_plan_lb.value.to_qstring();
    assert!(
        plan_text_lb.contains("[[Przysiad]] 236 lb 3×5"),
        "plugin plan lb: {plan_text_lb}"
    );
    let shell_squat_next_lb =
        find_plan_exercise(&summary_lb, "Trening A", "Przysiad")["suggestedWeight"]
            .as_f64()
            .unwrap();
    assert!(
        approx(shell_squat_next_lb, 236.0, 0.1),
        "{shell_squat_next_lb}"
    );

    // Both evaluated with unit = "kg" and rest = 45.
    let fs_kg = make_fs(&files);
    let mut shell_kg = open_shell(&fs_kg, UiLanguage::Pl);
    set_gym(&mut shell_kg, "unit", json!("kg"));
    set_gym(&mut shell_kg, "rest", json!(45));
    let summary_kg = rpc(&mut shell_kg, "gym.summary", json!({}));

    let (plugin_kg, _host_kg) = open_silownia_plugin(&files, "pl", "kg", 45);
    let mut bench_macro = VariantMap::new();
    bench_macro.insert(
        "args".into(),
        Variant::List(vec![vtext("Wyciskanie leżąc")]),
    );
    let plugin_rec_kg = plugin_kg.run_macro("silownia", "rekord", &bench_macro, None);
    assert!(plugin_rec_kg.ok(), "{}", plugin_rec_kg.error);
    let rec_text_kg = variant_text(&plugin_rec_kg.value);
    assert!(
        rec_text_kg.contains("72,5 kg × 5"),
        "plugin record: {rec_text_kg}"
    );

    let plugin_plan_kg = plugin_kg.run_variable("silownia", "plan", &plan_params, None);
    assert!(plugin_plan_kg.ok(), "{}", plugin_plan_kg.error);
    let plan_text_kg = plugin_plan_kg.value.to_qstring();
    assert!(
        plan_text_kg.contains("[[Wyciskanie leżąc]] 74,8 kg 3×5"),
        "plugin plan kg: {plan_text_kg}"
    );
    let shell_bench_next_kg =
        find_plan_exercise(&summary_kg, "Trening A", "Wyciskanie leżąc")["suggestedWeight"]
            .as_f64()
            .unwrap();
    assert!(
        approx(shell_bench_next_kg, 74.8, 0.1),
        "{shell_bench_next_kg}"
    );

    // Original journal note bytes are untouched.
    assert_eq!(
        String::from_utf8(fs_lb.file(TODAY_ABS).expect("journal")).expect("utf8"),
        today
    );
}
