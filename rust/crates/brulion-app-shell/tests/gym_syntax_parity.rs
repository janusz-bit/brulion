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
) -> (WasmEngine, Rc<RefCell<NotebookHost>>, MemFs) {
    let fs = make_fs(files);
    let fs_handle = fs.clone();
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
    (engine, host, fs_handle)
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

    let (plugin_lb, _host_lb, _) = open_silownia_plugin(&files, "pl", "lb", 45);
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

    let (plugin_kg, _host_kg, _) = open_silownia_plugin(&files, "pl", "kg", 45);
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

#[test]
fn plan_rest_resolves_links_through_index_without_title_collisions() {
    let root_a_3m = "tags:: plan-treningowy\nprzerwa:: 3 min\n\n- [[Przysiad]] 3×5\n";
    let root_a_no_rest = "tags:: plan-treningowy\n\n- [[Przysiad]] 3×5\n";
    let backup_a_30s = "tags:: plan-treningowy\nprzerwa:: 30 s\n\n- [[Przysiad]] 3×5\n";
    let aliased =
        "tags:: plan-treningowy\naliases:: Mój Plan\nprzerwa:: 150 s\n\n- [[Wyciskanie]] 3×5\n";
    let folder_plan = "tags:: plan-treningowy\nprzerwa:: 210 s\n\n- [[Wiosłowanie]] 3×5\n";

    // Duplicate title: root `Trening A.md` (3 min) wins over `Zapas/Trening A.md` (30 s).
    let journal = "\
- Z nagłówkiem #trening\n  plan:: [[Trening A#Sekcja]]\n  - [x] [[Przysiad]] 100 kg 3×5\n\n\
- Z komentarzem #trening\n  plan:: [[Trening A]] (ciężko)\n  - [x] [[Przysiad]] 100 kg 3×5\n\n\
- Po aliasie #trening\n  plan:: [[Mój Plan]]\n  - [x] [[Wyciskanie]] 80 kg 3×5\n\n\
- Po ścieżce #trening\n  plan:: [[Folder/Plan D]]\n  - [x] [[Wiosłowanie]] 60 kg 3×5\n\n\
- Zapasowy #trening\n  plan:: [[Zapas/Trening A]]\n  - [x] [[Przysiad]] 100 kg 3×5\n";

    let fs = make_fs(&[
        ("Trening A.md", root_a_3m),
        ("Zapas/Trening A.md", backup_a_30s),
        ("Plan Aliasowany.md", aliased),
        ("Folder/Plan D.md", folder_plan),
        (TODAY_PATH, journal),
    ]);
    let mut shell = open_shell(&fs, UiLanguage::Pl);
    set_gym(&mut shell, "rest", json!(45));
    let summary = rpc(&mut shell, "gym.summary", json!({}));
    let workouts = summary["todayWorkouts"].as_array().expect("todayWorkouts");
    assert_eq!(workouts.len(), 5, "{summary}");
    assert_eq!(
        workouts[0]["restSeconds"], 180,
        "heading link: {}",
        workouts[0]
    );
    assert_eq!(
        workouts[1]["restSeconds"], 180,
        "trailing comment: {}",
        workouts[1]
    );
    assert_eq!(
        workouts[2]["restSeconds"], 150,
        "alias link: {}",
        workouts[2]
    );
    assert_eq!(
        workouts[3]["restSeconds"], 210,
        "folder link: {}",
        workouts[3]
    );
    assert_eq!(
        workouts[4]["restSeconds"], 30,
        "explicit backup path: {}",
        workouts[4]
    );

    // `gym.startPlan` on root `Trening A.md` gets 180 s (not 30 s from `Zapas/Trening A.md`).
    let fs_start = make_fs(&[
        ("Trening A.md", root_a_3m),
        ("Zapas/Trening A.md", backup_a_30s),
    ]);
    let mut shell_start = open_shell(&fs_start, UiLanguage::Pl);
    set_gym(&mut shell_start, "rest", json!(45));
    let started = rpc(
        &mut shell_start,
        "gym.startPlan",
        json!({ "planPageId": "Trening A.md" }),
    );
    assert_eq!(
        started["summary"]["todayWorkouts"][0]["restSeconds"], 180,
        "startPlan on root plan: {started}"
    );

    // When root `Trening A.md` has NO rest property, it falls back to the setting (45 s),
    // NOT `Zapas/Trening A.md`'s 30 s.
    let fs_fallback = make_fs(&[
        ("Trening A.md", root_a_no_rest),
        ("Zapas/Trening A.md", backup_a_30s),
        (
            TODAY_PATH,
            "- Trening A #trening\n  plan:: [[Trening A]]\n  - [x] [[Przysiad]] 100 kg 3×5\n",
        ),
    ]);
    let mut shell_fallback = open_shell(&fs_fallback, UiLanguage::Pl);
    set_gym(&mut shell_fallback, "rest", json!(45));
    let fallback_summary = rpc(&mut shell_fallback, "gym.summary", json!({}));
    assert_eq!(
        fallback_summary["todayWorkouts"][0]["restSeconds"], 45,
        "root without rest must use setting: {fallback_summary}"
    );

    // Item 6: starting `Zapas/Trening A.md` (30 s) writes `plan:: [[Zapas/Trening A]]` and gets 30 s.
    let fs_backup = make_fs(&[
        ("Trening A.md", root_a_3m),
        ("Zapas/Trening A.md", backup_a_30s),
    ]);
    let mut shell_backup = open_shell(&fs_backup, UiLanguage::Pl);
    set_gym(&mut shell_backup, "rest", json!(45));
    let started_backup = rpc(
        &mut shell_backup,
        "gym.startPlan",
        json!({ "planPageId": "Zapas/Trening A.md" }),
    );
    assert_eq!(
        started_backup["summary"]["todayWorkouts"][0]["restSeconds"], 30,
        "startPlan on backup plan must keep 30 s: {started_backup}"
    );
    let backup_journal =
        String::from_utf8(fs_backup.file(TODAY_ABS).expect("journal")).expect("utf8");
    assert!(
        backup_journal.contains("plan:: [[Zapas/Trening A]]"),
        "expected unambiguous link target in journal: {backup_journal}"
    );

    // Items 11 & 12: empty `plan::`, self-link `plan:: [[#Plan]]`, fenced `rest::`,
    // and `plan:: **[[Trening A]]**` / `plan:: dziś [[Trening A]]`.
    let fenced_plan = concat!(
        "tags:: plan-treningowy\n\n",
        "```markdown\n",
        "rest:: 300 s\n",
        "```\n\n",
        "- [[Przysiad]] 3×5\n",
    );
    let edge_journal = concat!(
        "rest:: 999 s\n\n",
        "- Pusty plan #trening\n  plan::\n  - [x] [[Przysiad]] 100 kg 3×5\n\n",
        "- Samolink #trening\n  plan:: [[#Plan]]\n  - [x] [[Przysiad]] 100 kg 3×5\n\n",
        "- W bloku kodu #trening\n  plan:: [[Kod]]\n  - [x] [[Przysiad]] 100 kg 3×5\n\n",
        "- Pogrubiony #trening\n  plan:: **[[Trening A]]**\n  - [x] [[Przysiad]] 100 kg 3×5\n\n",
        "- Z prefiksem #trening\n  plan:: dziś [[Trening A]]\n  - [x] [[Przysiad]] 100 kg 3×5\n",
    );
    let fs_edge = make_fs(&[
        ("Trening A.md", root_a_3m),
        ("Kod.md", fenced_plan),
        (TODAY_PATH, edge_journal),
    ]);
    let mut shell_edge = open_shell(&fs_edge, UiLanguage::Pl);
    set_gym(&mut shell_edge, "rest", json!(45));
    let edge_summary = rpc(&mut shell_edge, "gym.summary", json!({}));
    let edge_workouts = edge_summary["todayWorkouts"]
        .as_array()
        .expect("todayWorkouts");
    assert_eq!(edge_workouts.len(), 5, "{edge_summary}");
    assert_eq!(
        edge_workouts[0]["restSeconds"], 45,
        "empty plan:: {}",
        edge_workouts[0]
    );
    assert!(
        edge_workouts[0]["planName"].is_null(),
        "empty planName: {}",
        edge_workouts[0]
    );
    assert_eq!(
        edge_workouts[1]["restSeconds"], 45,
        "self-link plan:: {}",
        edge_workouts[1]
    );
    assert_eq!(
        edge_workouts[2]["restSeconds"], 45,
        "fenced rest:: {}",
        edge_workouts[2]
    );
    assert_eq!(
        edge_workouts[3]["restSeconds"], 180,
        "bold plan:: {}",
        edge_workouts[3]
    );
    assert_eq!(
        edge_workouts[4]["restSeconds"], 180,
        "prefixed plan:: {}",
        edge_workouts[4]
    );
}

#[test]
fn progression_zero_step_holds_weight_in_view_and_plugin() {
    let plan = concat!(
        "tags:: plan-treningowy\n\n",
        "- [[Przysiad]] 3×5\n  progresja:: 0 kg\n",
    );
    let past = concat!("- Trening #trening\n", "  - [x] [[Przysiad]] 100 kg 3×5\n",);
    let files = [("Plan.md", plan), (PAST_PATH, past)];

    let fs = make_fs(&files);
    let mut shell = open_shell(&fs, UiLanguage::Pl);
    let summary = rpc(&mut shell, "gym.summary", json!({}));
    let squat = find_plan_exercise(&summary, "Plan", "Przysiad");
    assert_eq!(squat["progressionStep"], 0.0, "{squat}");
    assert_eq!(squat["suggestedWeight"], 100.0, "{squat}");

    let (plugin, _host, _) = open_silownia_plugin(&files, "pl", "kg", 120);
    let mut plan_params = VariantMap::new();
    plan_params.insert("args".into(), Variant::List(vec![vtext("Plan")]));
    let out = plugin.run_variable("silownia", "plan", &plan_params, None);
    assert!(out.ok(), "{}", out.error);
    let text = out.value.to_qstring();
    assert!(
        text.contains("[[Przysiad]] 100 kg 3×5"),
        "0 kg hold should keep 100 kg: {text}"
    );
}

#[test]
fn set_syntax_table_agrees_between_view_and_plugin_tidy() {
    type ExpectedSet = (Option<f64>, Option<u32>, bool);
    type ParityRow<'a> = (&'a str, &'a str, Option<&'a str>, Option<Vec<ExpectedSet>>);

    // `(name, raw_sets, want_tidy_sets_or_none, want_shell_sets)`
    // where `want_shell_sets` is `(weight, reps, bodyweight)` for each expected set (when checked).
    let rows: &[ParityRow<'_>] = &[
        (
            "A",
            "100 kg 3×5, 3",
            Some("100 kg × 5, 5, 5, 3"),
            Some(vec![
                (Some(100.0), Some(5), false),
                (Some(100.0), Some(5), false),
                (Some(100.0), Some(5), false),
                (Some(100.0), Some(3), false),
            ]),
        ),
        (
            "B",
            "MC 3×8, 6",
            Some("MC × 8, 8, 8, 6"),
            Some(vec![
                (None, Some(8), true),
                (None, Some(8), true),
                (None, Some(8), true),
                (None, Some(6), true),
            ]),
        ),
        (
            "C",
            "100 kg 2×5, 8 @9",
            Some("100 kg × 5, 5, 8 @9"),
            Some(vec![
                (Some(100.0), Some(5), false),
                (Some(100.0), Some(5), false),
                (Some(100.0), Some(8), false),
            ]),
        ),
        (
            "D",
            "100 kg 1 3×5",
            Some("100 kg × 1, 5, 5, 5"),
            Some(vec![
                (Some(100.0), Some(1), false),
                (Some(100.0), Some(5), false),
                (Some(100.0), Some(5), false),
                (Some(100.0), Some(5), false),
            ]),
        ),
        (
            "E",
            "5×5, 100 kg",
            Some("100 kg 5×5"),
            Some(vec![(Some(100.0), Some(5), false); 5]),
        ),
        (
            "F",
            "3x8, 60kg",
            Some("60 kg 3×8"),
            Some(vec![(Some(60.0), Some(8), false); 3]),
        ),
        (
            "G",
            "3×8, MC",
            Some("MC 3×8"),
            Some(vec![(None, Some(8), true); 3]),
        ),
        (
            "H",
            "5x5, 225 lb @8",
            Some("225 lb 5×5 @8"),
            Some(vec![(Some(225.0 / LB_PER_KG), Some(5), false); 5]),
        ),
        (
            "I",
            "3×8; 60 kg × 5",
            Some("3×8; 60 kg × 5"),
            Some(vec![
                (None, Some(8), false),
                (None, Some(8), false),
                (None, Some(8), false),
                (Some(60.0), Some(5), false),
            ]),
        ),
        (
            "J",
            "3×8, 10",
            Some("× 8, 8, 8, 10"),
            Some(vec![
                (None, Some(8), false),
                (None, Some(8), false),
                (None, Some(8), false),
                (None, Some(10), false),
            ]),
        ),
        (
            "K",
            "2×8, 6, 5",
            Some("× 8, 8, 6, 5"),
            Some(vec![
                (None, Some(8), false),
                (None, Some(8), false),
                (None, Some(6), false),
                (None, Some(5), false),
            ]),
        ),
        (
            "L",
            "60x5x5",
            Some("60 kg 5×5"),
            Some(vec![(Some(60.0), Some(5), false); 5]),
        ),
        (
            "M",
            "3x8x60",
            Some("60 kg 3×8"),
            Some(vec![(Some(60.0), Some(8), false); 3]),
        ),
        (
            "N",
            "5x5x60",
            Some("60 kg 5×5"),
            Some(vec![(Some(60.0), Some(5), false); 5]),
        ),
        (
            "O",
            "60 × 5,5",
            Some("60 kg 2×5"),
            Some(vec![(Some(60.0), Some(5), false); 2]),
        ),
        (
            "P",
            "5×5 60; 5×5 70",
            Some("60 kg 5×5; 70 kg 5×5"),
            Some(
                std::iter::repeat_n((Some(60.0), Some(5), false), 5)
                    .chain(std::iter::repeat_n((Some(70.0), Some(5), false), 5))
                    .collect(),
            ),
        ),
        (
            "T",
            "MC+20 3×8",
            Some("MC+20 kg 3×8"),
            Some(vec![(Some(20.0), Some(8), true); 3]),
        ),
        (
            "U",
            "60 × 5",
            Some("60×5"),
            Some(vec![(None, Some(5), false); 60]),
        ),
    ];

    let mut journal = String::from("- Trening #trening\n");
    for (name, raw, _, _) in rows {
        journal.push_str(&format!("  - [x] [[{name}]] {raw}\n"));
    }
    let weigh_in = "- 80 kg #waga\n";
    let full_journal = format!("{weigh_in}{journal}");

    let fs = make_fs(&[(TODAY_PATH, &full_journal)]);
    let mut shell = open_shell(&fs, UiLanguage::Pl);
    set_gym(&mut shell, "unit", json!("kg"));
    let summary = rpc(&mut shell, "gym.summary", json!({}));

    let (plugin, host, plugin_fs) =
        open_silownia_plugin(&[(TODAY_PATH, &full_journal)], "pl", "kg", 120);

    for (idx, (name, raw, want_tidy, want_shell)) in rows.iter().enumerate() {
        if let Some(expected_sets) = want_shell {
            let ex = find_exercise(&summary, name);
            let got = ex["sets"].as_array().expect("sets array");
            assert_eq!(
                got.len(),
                expected_sets.len(),
                "shell set count for {name} ({raw}): {ex}"
            );
            for (si, (want_w, want_r, want_bw)) in expected_sets.iter().enumerate() {
                let s = &got[si];
                assert_eq!(
                    s["bodyweight"].as_bool(),
                    Some(*want_bw),
                    "{name} set {si} ({raw}): {s}"
                );
                assert_eq!(
                    s["reps"].as_u64(),
                    want_r.map(u64::from),
                    "{name} set {si} ({raw}): {s}"
                );
                match want_w {
                    None => assert!(s["weight"].is_null(), "{name} set {si} ({raw}): {s}"),
                    Some(w) => {
                        let gw = s["weight"].as_f64().unwrap_or_else(|| {
                            panic!("{name} set {si} ({raw}) missing weight: {s}")
                        });
                        assert!(
                            approx(gw, *w, 0.2),
                            "{name} set {si} ({raw}): got {gw}, want {w}"
                        );
                    }
                }
            }
        }

        if let Some(want_sets_text) = want_tidy {
            let line_idx = 2 + idx;
            let mut ctx = VariantMap::new();
            ctx.insert("page".into(), vtext(TODAY_PATH));
            ctx.insert("selection".into(), vtext(""));
            let block = host.borrow().block_at(TODAY_PATH, line_idx);
            assert!(
                !block.is_empty(),
                "missing block at line {line_idx} for {name}"
            );
            ctx.insert("block".into(), Variant::Map(block));
            let res = plugin.run_command("silownia", "tidy", &ctx);
            assert!(res.ok(), "tidy failed for {name} ({raw}): {}", res.error);
            let file_text =
                String::from_utf8(plugin_fs.file(TODAY_ABS).expect("journal")).expect("utf8");
            let tidied_line = file_text.lines().nth(line_idx).expect("tidied line");
            let want_line = format!("  - [x] [[{name}]] {want_sets_text}");
            assert_eq!(tidied_line, want_line, "tidy mismatch for {name} ({raw})");
        }
    }

    // Trailing words, tempo, and dates must not turn into weights in `tidy`.
    let trailing_journal = concat!(
        "- Trening #trening\n",
        "  - [x] [[Q]] 3×8 RIR 2\n",
        "  - [x] [[R]] 3×8 tempo 3-1-2\n",
        "  - [x] [[S]] 3×8 2026-12-17\n",
    );
    let (trail_plugin, trail_host, trail_fs) =
        open_silownia_plugin(&[(TODAY_PATH, trailing_journal)], "pl", "kg", 120);
    for (idx, raw) in ["3×8 RIR 2", "3×8 tempo 3-1-2", "3×8 2026-12-17"]
        .iter()
        .enumerate()
    {
        let line_idx = 1 + idx;
        let mut ctx = VariantMap::new();
        ctx.insert("page".into(), vtext(TODAY_PATH));
        ctx.insert("selection".into(), vtext(""));
        ctx.insert(
            "block".into(),
            Variant::Map(trail_host.borrow().block_at(TODAY_PATH, line_idx)),
        );
        let res = trail_plugin.run_command("silownia", "tidy", &ctx);
        assert!(res.ok(), "tidy failed for {raw}: {}", res.error);
        let file_text =
            String::from_utf8(trail_fs.file(TODAY_ABS).expect("journal")).expect("utf8");
        let tidied = file_text.lines().nth(line_idx).expect("tidied line");
        assert!(
            !tidied.contains(" kg"),
            "trailing token became weight for {raw}: {tidied}"
        );
    }

    // Verify shell volume for `5×5 60; 5×5 70` is 3250 kg, not 7200 kg.
    let shell_p_vol = find_exercise(&summary, "P")["volume"].as_f64().unwrap();
    assert!(
        approx(shell_p_vol, 3250.0, 0.1),
        "shell P volume: {shell_p_vol}"
    );

    // Verify plugin `MC+20 3×8` uses default_unit = lb when unit = "lb".
    let bw_lb_journal = "- 80 kg #waga\n- Trening #trening\n  - [x] [[Dipy]] MC+20 3×8\n";
    let (plugin_lb, _host_lb, _) =
        open_silownia_plugin(&[(TODAY_PATH, bw_lb_journal)], "en", "lb", 120);
    let mut vol_params = VariantMap::new();
    vol_params.insert("weeks".into(), Variant::Int(1));
    let vol_res = plugin_lb.run_command("silownia", "volume-report", &vol_params);
    assert!(vol_res.ok(), "volume-report failed: {}", vol_res.error);
    let vol_total = vol_res.value.get("totals").to_list();
    // `volume-report` returns totals in the gym's setting unit (`lb`).
    let expected_bw_lb_vol = (80.0 * LB_PER_KG + 20.0) * 24.0;
    let got_bw_lb_vol = vol_total.last().map(Variant::to_f64).unwrap_or(0.0);
    assert!(
        approx(got_bw_lb_vol, expected_bw_lb_vol, 0.5),
        "MC+20 3×8 in lb mode volume: got {got_bw_lb_vol}, want {expected_bw_lb_vol}"
    );
}

#[test]
fn round2_parity_tidy_guard_and_mc_plans() {
    type ExpectedSet = (Option<f64>, Option<u32>, bool);
    type ParityRow<'a> = (&'a str, &'a str, &'a str, Vec<ExpectedSet>);

    let rows: &[ParityRow<'_>] = &[
        (
            "R1",
            "10×5, 3 60 kg",
            "60 kg × 5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 3",
            std::iter::repeat_n((Some(60.0), Some(5), false), 10)
                .chain(std::iter::once((Some(60.0), Some(3), false)))
                .collect(),
        ),
        (
            "R2",
            "5x3, 2 100kg",
            "100 kg × 3, 3, 3, 3, 3, 2",
            std::iter::repeat_n((Some(100.0), Some(3), false), 5)
                .chain(std::iter::once((Some(100.0), Some(2), false)))
                .collect(),
        ),
        (
            "R3",
            "6×4, 3 80 kg",
            "80 kg × 4, 4, 4, 4, 4, 4, 3",
            std::iter::repeat_n((Some(80.0), Some(4), false), 6)
                .chain(std::iter::once((Some(80.0), Some(3), false)))
                .collect(),
        ),
        (
            "R4",
            "100 kg 5,5,4,3x8",
            "100 kg × 5, 5, 4, 8, 8, 8",
            vec![
                (Some(100.0), Some(5), false),
                (Some(100.0), Some(5), false),
                (Some(100.0), Some(4), false),
                (Some(100.0), Some(8), false),
                (Some(100.0), Some(8), false),
                (Some(100.0), Some(8), false),
            ],
        ),
        (
            "R5",
            "3x8,2x10",
            "× 8, 8, 8, 10, 10",
            vec![
                (None, Some(8), false),
                (None, Some(8), false),
                (None, Some(8), false),
                (None, Some(10), false),
                (None, Some(10), false),
            ],
        ),
        (
            "R6",
            "72,5 × 5; 75 × 5; 77,5 × 5",
            "72,5 kg × 5; 75 kg × 5; 77,5 kg × 5",
            vec![
                (Some(72.5), Some(5), false),
                (Some(75.0), Some(5), false),
                (Some(77.5), Some(5), false),
            ],
        ),
        (
            "R7",
            "12,5 × 10; 15 × 8; 17,5 × 6",
            "12,5 kg × 10; 15 kg × 8; 17,5 kg × 6",
            vec![
                (Some(12.5), Some(10), false),
                (Some(15.0), Some(8), false),
                (Some(17.5), Some(6), false),
            ],
        ),
        (
            "R8",
            "100 kg 5×5, 82,5 × 8",
            "100 kg 5×5; 82,5 kg × 8",
            std::iter::repeat_n((Some(100.0), Some(5), false), 5)
                .chain(std::iter::once((Some(82.5), Some(8), false)))
                .collect(),
        ),
        (
            "R9",
            "60 kg × 10, 80 kg × 5, 5, 4 @9",
            "60 kg × 10; 80 kg × 5, 5, 4 @9",
            vec![
                (Some(60.0), Some(10), false),
                (Some(80.0), Some(5), false),
                (Some(80.0), Some(5), false),
                (Some(80.0), Some(4), false),
            ],
        ),
        (
            "R10",
            "3×8 MC+20; 3×6 MC+25",
            "MC+20 kg 3×8; MC+25 kg 3×6",
            std::iter::repeat_n((Some(20.0), Some(8), true), 3)
                .chain(std::iter::repeat_n((Some(25.0), Some(6), true), 3))
                .collect(),
        ),
        (
            "R11",
            "MC+20, 3×8",
            "MC+20 kg 3×8",
            vec![(Some(20.0), Some(8), true); 3],
        ),
        (
            "R12",
            "3×8 MC+20@8",
            "MC+20 kg 3×8 @8",
            vec![(Some(20.0), Some(8), true); 3],
        ),
    ];

    let mut journal = String::from("- 80 kg #waga\n- Trening #trening\n");
    for (name, raw, _, _) in rows {
        journal.push_str(&format!("  - [x] [[{name}]] {raw}\n"));
    }

    let fs = make_fs(&[(TODAY_PATH, &journal)]);
    let mut shell = open_shell(&fs, UiLanguage::Pl);
    set_gym(&mut shell, "unit", json!("kg"));
    let summary = rpc(&mut shell, "gym.summary", json!({}));

    let (plugin, host, plugin_fs) =
        open_silownia_plugin(&[(TODAY_PATH, &journal)], "pl", "kg", 120);

    for (idx, (name, raw, want_tidy, expected_sets)) in rows.iter().enumerate() {
        let ex = find_exercise(&summary, name);
        let got = ex["sets"].as_array().expect("sets array");
        assert_eq!(
            got.len(),
            expected_sets.len(),
            "shell count for {name} ({raw}): {ex}"
        );
        for (si, (want_w, want_r, want_bw)) in expected_sets.iter().enumerate() {
            let s = &got[si];
            assert_eq!(
                s["bodyweight"].as_bool(),
                Some(*want_bw),
                "{name} set {si} ({raw}): {s}"
            );
            assert_eq!(
                s["reps"].as_u64(),
                want_r.map(u64::from),
                "{name} set {si} ({raw}): {s}"
            );
            match want_w {
                None => assert!(s["weight"].is_null(), "{name} set {si} ({raw}): {s}"),
                Some(w) => {
                    let gw = s["weight"]
                        .as_f64()
                        .unwrap_or_else(|| panic!("{name} set {si}: {s}"));
                    assert!(
                        approx(gw, *w, 0.2),
                        "{name} set {si} ({raw}): got {gw}, want {w}"
                    );
                }
            }
        }

        let line_idx = 2 + idx;
        let mut ctx = VariantMap::new();
        ctx.insert("page".into(), vtext(TODAY_PATH));
        ctx.insert("selection".into(), vtext(""));
        ctx.insert(
            "block".into(),
            Variant::Map(host.borrow().block_at(TODAY_PATH, line_idx)),
        );
        let res = plugin.run_command("silownia", "tidy", &ctx);
        assert!(res.ok(), "tidy failed for {name} ({raw}): {}", res.error);
        let file_text =
            String::from_utf8(plugin_fs.file(TODAY_ABS).expect("journal")).expect("utf8");
        let tidied_line = file_text.lines().nth(line_idx).expect("tidied line");
        assert_eq!(
            tidied_line,
            format!("  - [x] [[{name}]] {want_tidy}"),
            "tidy mismatch for {name} ({raw})"
        );
    }

    // Exact volumes for pyramid and comma-split group.
    assert!(approx(
        find_exercise(&summary, "R6")["volume"].as_f64().unwrap(),
        1125.0,
        0.1
    ));
    assert!(approx(
        find_exercise(&summary, "R8")["volume"].as_f64().unwrap(),
        3160.0,
        0.1
    ));
    assert!(approx(
        find_exercise(&summary, "R9")["volume"].as_f64().unwrap(),
        1720.0,
        0.1
    ));

    // Item 8: `cmd_tidy` leaves unparsed-weight lines untouched and explains why.
    let guard_journal = concat!(
        "- Trening #trening\n",
        "  - [x] [[U1]] 10,8,6 60kg\n",
        "  - [x] [[U2]] 5×5 @8 100 kg\n",
        "  - [x] [[U3]] 3x8 60kg, 3x8 70kg\n",
    );
    let (guard_plugin, guard_host, guard_fs) =
        open_silownia_plugin(&[(TODAY_PATH, guard_journal)], "pl", "kg", 120);
    for line_idx in 1..=3 {
        let mut ctx = VariantMap::new();
        ctx.insert("page".into(), vtext(TODAY_PATH));
        ctx.insert("selection".into(), vtext(""));
        ctx.insert(
            "block".into(),
            Variant::Map(guard_host.borrow().block_at(TODAY_PATH, line_idx)),
        );
        let res = guard_plugin.run_command("silownia", "tidy", &ctx);
        assert!(
            res.ok(),
            "tidy guard errored on line {line_idx}: {}",
            res.error
        );
        let msg = res.value.to_qstring();
        assert!(
            msg.contains("Nie poprawiono wiersza"),
            "expected tidy refusal message on line {line_idx}, got: {msg:?}"
        );
    }
    assert_eq!(
        String::from_utf8(guard_fs.file(TODAY_ABS).expect("journal")).expect("utf8"),
        guard_journal,
        "cmd_tidy must not overwrite lines with unparsed explicit weights"
    );

    // Item 5: `MC-20 3×8` and `MC+10 3×8` in a plan keep `MC` in the plugin when there is no history.
    let bw_plan = concat!(
        "tags:: plan-treningowy\n\n",
        "- [[Wspomagane]] MC-20 3×8\n",
        "- [[Dipy]] MC+10 3×8\n",
    );
    let (plan_plugin, _plan_host, _) =
        open_silownia_plugin(&[("BWPlan.md", bw_plan)], "pl", "kg", 120);
    let mut plan_params = VariantMap::new();
    plan_params.insert("args".into(), Variant::List(vec![vtext("BWPlan")]));
    let out = plan_plugin.run_variable("silownia", "plan", &plan_params, None);
    assert!(out.ok(), "{}", out.error);
    let plan_text = out.value.to_qstring();
    assert!(
        plan_text.contains("[[Wspomagane]] MC-20 kg 3×8"),
        "{plan_text}"
    );
    assert!(plan_text.contains("[[Dipy]] MC+10 kg 3×8"), "{plan_text}");
}

#[test]
fn view_and_plugin_agree_on_all_former_disagreements() {
    type ExpectedSet = (Option<f64>, Option<u32>, bool, Option<u32>, Option<f64>);

    let rows: &[(&str, &str, &str, Vec<ExpectedSet>)] = &[
        // (1) Counted group after `;` inherits the weight in force in both view and plugin.
        (
            "S1",
            "100 kg 5×5; 3×8",
            "100 kg × 5, 5, 5, 5, 5, 8, 8, 8",
            std::iter::repeat_n((Some(100.0), Some(5), false, None, None), 5)
                .chain(std::iter::repeat_n(
                    (Some(100.0), Some(8), false, None, None),
                    3,
                ))
                .collect(),
        ),
        (
            "S2",
            "MC+10 kg 3×8; 2×6",
            "MC+10 kg × 8, 8, 8, 6, 6",
            std::iter::repeat_n((Some(10.0), Some(8), true, None, None), 3)
                .chain(std::iter::repeat_n(
                    (Some(10.0), Some(6), true, None, None),
                    2,
                ))
                .collect(),
        ),
        // Exact boundary around 10 (9, 10, 11) for leading `<n> × r1, r2` and counted pyramids.
        (
            "B9",
            "9 × 5, 5",
            "10×5",
            vec![(None, Some(5), false, None, None); 10],
        ),
        (
            "B10",
            "10 × 5, 5",
            "10 kg 2×5",
            vec![(Some(10.0), Some(5), false, None, None); 2],
        ),
        (
            "B11",
            "11 × 5, 5",
            "11 kg 2×5",
            vec![(Some(11.0), Some(5), false, None, None); 2],
        ),
        (
            "P9",
            "4 kg 3×12; 9×10",
            "4 kg × 12, 12, 12, 10, 10, 10, 10, 10, 10, 10, 10, 10",
            std::iter::repeat_n((Some(4.0), Some(12), false, None, None), 3)
                .chain(std::iter::repeat_n(
                    (Some(4.0), Some(10), false, None, None),
                    9,
                ))
                .collect(),
        ),
        (
            "P10",
            "4 kg 3×12; 10×10",
            "4 kg 3×12; 10 kg × 10",
            std::iter::repeat_n((Some(4.0), Some(12), false, None, None), 3)
                .chain(std::iter::once((Some(10.0), Some(10), false, None, None)))
                .collect(),
        ),
        (
            "P11",
            "4 kg 3×12; 11×10",
            "4 kg 3×12; 11 kg × 10",
            std::iter::repeat_n((Some(4.0), Some(12), false, None, None), 3)
                .chain(std::iter::once((Some(11.0), Some(10), false, None, None)))
                .collect(),
        ),
        // (2) Unitless weight with trailing single rep and unitless dumbbell ladder.
        (
            "W1",
            "60 5×5, 3",
            "60 kg × 5, 5, 5, 5, 5, 3",
            std::iter::repeat_n((Some(60.0), Some(5), false, None, None), 5)
                .chain(std::iter::once((Some(60.0), Some(3), false, None, None)))
                .collect(),
        ),
        (
            "W2",
            "10 3×12, 12 3×12, 14 3×10",
            "10 kg 3×12; 12 kg 3×12; 14 kg 3×10",
            std::iter::repeat_n((Some(10.0), Some(12), false, None, None), 3)
                .chain(std::iter::repeat_n(
                    (Some(12.0), Some(12), false, None, None),
                    3,
                ))
                .chain(std::iter::repeat_n(
                    (Some(14.0), Some(10), false, None, None),
                    3,
                ))
                .collect(),
        ),
        // (4) Leading single rep before `N×M` and trailing bare `MC`/`BW` (and Polish names).
        (
            "D",
            "100 kg 1 3×5",
            "100 kg × 1, 5, 5, 5",
            vec![
                (Some(100.0), Some(1), false, None, None),
                (Some(100.0), Some(5), false, None, None),
                (Some(100.0), Some(5), false, None, None),
                (Some(100.0), Some(5), false, None, None),
            ],
        ),
        (
            "G",
            "3×8, MC",
            "MC 3×8",
            vec![(None, Some(8), true, None, None); 3],
        ),
        (
            "GBW",
            "3×8, BW",
            "MC 3×8",
            vec![(None, Some(8), true, None, None); 3],
        ),
        // (5) Weighted timed and distance sets keep their explicit weight in both view and plugin.
        (
            "Plank z obciążeniem",
            "MC+10 kg 3×60 s",
            "MC+10 kg 3×60 s",
            vec![(Some(10.0), None, true, Some(60), None); 3],
        ),
        (
            "Wyciskanie żółć",
            "32 kg 40 m",
            "32 kg 40 m",
            vec![(Some(32.0), None, false, None, Some(0.04))],
        ),
        (
            "Deska lb",
            "MC+10 lb 3×60 s",
            "MC+10 lb 3×60 s",
            vec![(Some(10.0 / LB_PER_KG), None, true, Some(60), None); 3],
        ),
        (
            "Spacer lb",
            "50 lb 40 m",
            "50 lb 40 m",
            vec![(Some(50.0 / LB_PER_KG), None, false, None, Some(0.04))],
        ),
    ];

    let mut journal = String::from("- Trening #trening\n");
    for (name, raw, _, _) in rows {
        journal.push_str(&format!("  - [x] [[{name}]] {raw}\n"));
    }

    // Check kg mode.
    let fs = make_fs(&[(TODAY_PATH, &journal)]);
    let mut shell = open_shell(&fs, UiLanguage::Pl);
    set_gym(&mut shell, "unit", json!("kg"));
    let summary = rpc(&mut shell, "gym.summary", json!({}));

    let (plugin, host, plugin_fs) =
        open_silownia_plugin(&[(TODAY_PATH, &journal)], "pl", "kg", 120);

    for (idx, (name, raw, want_tidy, expected_sets)) in rows.iter().enumerate() {
        let ex = find_exercise(&summary, name);
        let got = ex["sets"].as_array().expect("sets array");
        assert_eq!(
            got.len(),
            expected_sets.len(),
            "shell set count for {name} ({raw}): {ex}"
        );
        for (si, (want_w, want_r, want_bw, want_dur, want_dist)) in expected_sets.iter().enumerate()
        {
            let s = &got[si];
            assert_eq!(
                s["bodyweight"].as_bool(),
                Some(*want_bw),
                "{name} set {si} ({raw}): {s}"
            );
            assert_eq!(
                s["reps"].as_u64(),
                want_r.map(u64::from),
                "{name} set {si} ({raw}): {s}"
            );
            assert_eq!(
                s["durationSec"].as_u64(),
                want_dur.map(u64::from),
                "{name} set {si} ({raw}): {s}"
            );
            match want_dist {
                None => assert!(s["distanceKm"].is_null(), "{name} set {si} ({raw}): {s}"),
                Some(d) => {
                    let gd = s["distanceKm"]
                        .as_f64()
                        .unwrap_or_else(|| panic!("{name} set {si} missing distance: {s}"));
                    assert!(
                        approx(gd, *d, 0.001),
                        "{name} set {si} ({raw}): got {gd}, want {d}"
                    );
                }
            }
            match want_w {
                None => assert!(s["weight"].is_null(), "{name} set {si} ({raw}): {s}"),
                Some(w) => {
                    let gw = s["weight"]
                        .as_f64()
                        .unwrap_or_else(|| panic!("{name} set {si} missing weight: {s}"));
                    assert!(
                        approx(gw, *w, 0.2),
                        "{name} set {si} ({raw}): got {gw}, want {w}"
                    );
                }
            }
        }

        let line_idx = 1 + idx;
        let mut ctx = VariantMap::new();
        ctx.insert("page".into(), vtext(TODAY_PATH));
        ctx.insert("selection".into(), vtext(""));
        ctx.insert(
            "block".into(),
            Variant::Map(host.borrow().block_at(TODAY_PATH, line_idx)),
        );
        let res = plugin.run_command("silownia", "tidy", &ctx);
        assert!(res.ok(), "tidy failed for {name} ({raw}): {}", res.error);
        let text = String::from_utf8(plugin_fs.file(TODAY_ABS).expect("journal")).expect("utf8");
        assert_eq!(
            text.lines().nth(line_idx).unwrap(),
            format!("  - [x] [[{name}]] {want_tidy}"),
            "tidy mismatch for {name} ({raw})"
        );
    }

    // Check lb mode for unitless lines (`60 5×5, 3`, `10 3×12, 12 3×12, 14 3×10`, `100 lb 5×5; 3×8`, `100 lb 1 3×5`).
    let lb_journal = concat!(
        "- Trening #trening\n",
        "  - [x] [[S1lb]] 100 lb 5×5; 3×8\n",
        "  - [x] [[W1lb]] 60 5×5, 3\n",
        "  - [x] [[W2lb]] 10 3×12, 12 3×12, 14 3×10\n",
        "  - [x] [[Dlb]] 100 lb 1 3×5\n",
        "  - [x] [[B10lb]] 10 × 5, 5\n",
    );
    let fs_lb = make_fs(&[(TODAY_PATH, lb_journal)]);
    let mut shell_lb = open_shell(&fs_lb, UiLanguage::En);
    set_gym(&mut shell_lb, "unit", json!("lb"));
    let summary_lb = rpc(&mut shell_lb, "gym.summary", json!({}));

    let s1_lb = find_exercise(&summary_lb, "S1lb")["sets"]
        .as_array()
        .unwrap();
    assert_eq!(s1_lb.len(), 8);
    assert!(
        s1_lb
            .iter()
            .all(|s| approx(s["weight"].as_f64().unwrap(), 100.0, 0.1))
    );
    let w1_lb = find_exercise(&summary_lb, "W1lb")["sets"]
        .as_array()
        .unwrap();
    assert_eq!(w1_lb.len(), 6);
    assert!(
        w1_lb
            .iter()
            .all(|s| approx(s["weight"].as_f64().unwrap(), 60.0, 0.1))
    );
    assert_eq!(w1_lb[5]["reps"], 3);
    let w2_lb = find_exercise(&summary_lb, "W2lb")["sets"]
        .as_array()
        .unwrap();
    assert_eq!(w2_lb.len(), 9);
    assert!(approx(w2_lb[0]["weight"].as_f64().unwrap(), 10.0, 0.1));
    assert!(approx(w2_lb[3]["weight"].as_f64().unwrap(), 12.0, 0.1));
    assert!(approx(w2_lb[6]["weight"].as_f64().unwrap(), 14.0, 0.1));
    let d_lb = find_exercise(&summary_lb, "Dlb")["sets"]
        .as_array()
        .unwrap();
    assert_eq!(d_lb.len(), 4);
    assert_eq!(d_lb[0]["reps"], 1);
    let b10_lb = find_exercise(&summary_lb, "B10lb")["sets"]
        .as_array()
        .unwrap();
    assert_eq!(b10_lb.len(), 2);
    assert!(approx(b10_lb[0]["weight"].as_f64().unwrap(), 10.0, 0.1));

    let (plugin_lb, host_lb, plugin_lb_fs) =
        open_silownia_plugin(&[(TODAY_PATH, lb_journal)], "en", "lb", 120);
    for (line_idx, want) in [
        (1, "  - [x] [[S1lb]] 100 lb × 5, 5, 5, 5, 5, 8, 8, 8"),
        (2, "  - [x] [[W1lb]] 60 lb × 5, 5, 5, 5, 5, 3"),
        (3, "  - [x] [[W2lb]] 10 lb 3×12; 12 lb 3×12; 14 lb 3×10"),
        (4, "  - [x] [[Dlb]] 100 lb × 1, 5, 5, 5"),
        (5, "  - [x] [[B10lb]] 10 lb 2×5"),
    ] {
        let mut ctx = VariantMap::new();
        ctx.insert("page".into(), vtext(TODAY_PATH));
        ctx.insert("selection".into(), vtext(""));
        ctx.insert(
            "block".into(),
            Variant::Map(host_lb.borrow().block_at(TODAY_PATH, line_idx)),
        );
        let res = plugin_lb.run_command("silownia", "tidy", &ctx);
        assert!(res.ok(), "tidy lb line {line_idx}: {}", res.error);
        let text = String::from_utf8(plugin_lb_fs.file(TODAY_ABS).expect("journal")).expect("utf8");
        assert_eq!(text.lines().nth(line_idx).unwrap(), want);
    }

    // (3) Rest-line parity (setting = 45): bare `90` -> 90, `3 min 30 s` -> 210, `1 h 30 min` -> 5400, `0 s` -> 45.
    let plan_bare = "tags:: plan-treningowy\nrest:: 90\n\n- [[Przysiad]] 3×5\n";
    let plan_compound = "tags:: plan-treningowy\nrest:: 3 min 30 s\n\n- [[Przysiad]] 3×5\n";
    let plan_hours = "tags:: plan-treningowy\nrest:: 1 h 30 min\n\n- [[Przysiad]] 3×5\n";
    let plan_zero = "tags:: plan-treningowy\nrest:: 0 s\n\n- [[Przysiad]] 3×5\n";
    let rest_journal = concat!(
        "- Bare #trening\n  plan:: [[Bare]]\n  - [ ] [[Przysiad]] 100 kg 3×5\n\n",
        "- Compound #trening\n  plan:: [[Compound]]\n  - [ ] [[Przysiad]] 100 kg 3×5\n\n",
        "- Hours #trening\n  plan:: [[Hours]]\n  - [ ] [[Przysiad]] 100 kg 3×5\n\n",
        "- Zero #trening\n  plan:: [[Zero]]\n  - [ ] [[Przysiad]] 100 kg 3×5\n",
    );
    let rest_files = [
        ("Bare.md", plan_bare),
        ("Compound.md", plan_compound),
        ("Hours.md", plan_hours),
        ("Zero.md", plan_zero),
        (TODAY_PATH, rest_journal),
    ];
    let fs_rest = make_fs(&rest_files);
    let mut shell_rest = open_shell(&fs_rest, UiLanguage::Pl);
    set_gym(&mut shell_rest, "rest", json!(45));
    let rest_summary = rpc(&mut shell_rest, "gym.summary", json!({}));
    assert_eq!(rest_summary["todayWorkouts"][0]["restSeconds"], 90);
    assert_eq!(rest_summary["todayWorkouts"][1]["restSeconds"], 210);
    assert_eq!(rest_summary["todayWorkouts"][2]["restSeconds"], 5400);
    assert_eq!(rest_summary["todayWorkouts"][3]["restSeconds"], 45);

    let (rest_plugin, _rest_host, _) = open_silownia_plugin(&rest_files, "pl", "kg", 45);
    let tree = rest_plugin.render("silownia", "today", &VariantMap::new());
    assert!(tree.ok(), "{}", tree.error);
    let mut rests = Vec::new();
    fn collect_rests(v: &Variant, out: &mut Vec<i64>) {
        if v.get("type").to_qstring() == "button" {
            let r = v.get("args").get("rest");
            if !r.is_null() {
                out.push(r.to_i64());
            }
        }
        for c in v.get("children").to_list() {
            collect_rests(&c, out);
        }
    }
    collect_rests(&tree.value, &mut rests);
    for want in [90, 210, 5400, 45] {
        assert!(
            rests.contains(&want),
            "plugin missing expected rest {want}: {rests:?}"
        );
    }
    assert!(
        !rests.contains(&180),
        "plugin must not truncate `3 min 30 s` to 180: {rests:?}"
    );

    // (5) Plugin `add-set` command and `today` view actions keep weights and respect the guard.
    let cmd_journal = concat!(
        "- Trening #trening\n",
        "  - [x] [[Plank z obciążeniem]] MC+10 kg 3×60 s\n",
        "  - [x] [[Wyciskanie żółć]] 32 kg 40 m\n",
        "  - [x] [[Guarded]] 10,8,6 60kg\n",
    );
    let (cmd_plugin, cmd_host, cmd_fs) =
        open_silownia_plugin(&[(TODAY_PATH, cmd_journal)], "pl", "kg", 120);

    // `today` view `addSet` keeps weight on timed and distance sets.
    for (line_idx, want_line) in [
        (1, "  - [x] [[Plank z obciążeniem]] MC+10 kg 4×60 s"),
        (2, "  - [x] [[Wyciskanie żółć]] 32 kg 40 m; 32 kg 40 m"),
    ] {
        let block = cmd_host.borrow().block_at(TODAY_PATH, line_idx);
        let res = cmd_plugin.act("silownia", "today", "addSet", &block);
        assert!(res.ok(), "today addSet line {line_idx}: {}", res.error);
        let text = String::from_utf8(cmd_fs.file(TODAY_ABS).expect("journal")).expect("utf8");
        assert_eq!(text.lines().nth(line_idx).unwrap(), want_line);
    }

    // Guarded line `10,8,6 60kg` is left untouched by `add-set` command and ALL `today` edit actions.
    let before_guard = String::from_utf8(cmd_fs.file(TODAY_ABS).expect("journal")).expect("utf8");
    let guard_block = cmd_host.borrow().block_at(TODAY_PATH, 3);
    let mut guard_ctx = VariantMap::new();
    guard_ctx.insert("page".into(), vtext(TODAY_PATH));
    guard_ctx.insert("selection".into(), vtext(""));
    guard_ctx.insert("block".into(), Variant::Map(guard_block.clone()));
    let add_res = cmd_plugin.run_command("silownia", "add-set", &guard_ctx);
    assert!(add_res.ok(), "add-set guard errored: {}", add_res.error);
    assert!(
        add_res
            .value
            .to_qstring()
            .contains("Nie poprawiono wiersza"),
        "add-set must refuse guarded line, got: {:?}",
        add_res.value
    );
    assert!(
        !cmd_plugin.is_waiting(),
        "add-set must not open form on guarded line"
    );

    for (action, extra_val) in [
        ("addSet", None),
        ("removeSet", None),
        ("weight", Some(Variant::Double(65.0))),
        ("reps", Some(Variant::Int(8))),
    ] {
        let mut args = guard_block.clone();
        if let Some(v) = extra_val {
            args.insert("value".into(), v);
        }
        let res = cmd_plugin.act("silownia", "today", action, &args);
        assert!(res.ok(), "today {action} guard errored: {}", res.error);
        assert!(
            res.value
                .get("message")
                .to_qstring()
                .contains("Nie poprawiono wiersza"),
            "today {action} must refuse guarded line, got: {:?}",
            res.value
        );
    }
    let after_guard = String::from_utf8(cmd_fs.file(TODAY_ABS).expect("journal")).expect("utf8");
    assert_eq!(
        after_guard, before_guard,
        "guarded line must remain byte-for-byte unchanged across add-set and steppers"
    );
}

#[test]
fn round3_small_counts_and_comma_groups() {
    let journal = concat!(
        "- Trening #trening\n",
        "  - [x] [[L1]] 4 kg 3×12; 4×10\n",
        "  - [x] [[L2]] 2 kg 3×15; 3×15\n",
        "  - [x] [[L3]] 5×3, 2\n",
        "  - [x] [[L4]] 6×5, 4\n",
        "  - [x] [[L5]] 2,5 × 15; 5 × 12; 7,5 × 10\n",
        "  - [x] [[L6]] 72,5 × 5,5\n",
        "  - [x] [[L7]] 20 2×10, 40 1×5, 60 3×5\n",
        "  - [x] [[L8]] 100 kg 5, 5, 4 3×8\n",
        "  - [x] [[L9]] 3×8 2 RIR\n",
        "  - [x] [[L10]] 3×10 8 RPE\n",
    );

    let fs = make_fs(&[(TODAY_PATH, journal)]);
    let mut shell = open_shell(&fs, UiLanguage::Pl);
    set_gym(&mut shell, "unit", json!("kg"));
    let summary = rpc(&mut shell, "gym.summary", json!({}));

    // L1/L2: view must not turn `4×10` / `3×15` into a pyramid weight.
    assert_eq!(
        find_exercise(&summary, "L1")["sets"]
            .as_array()
            .unwrap()
            .len(),
        7
    );
    assert_eq!(
        find_exercise(&summary, "L2")["sets"]
            .as_array()
            .unwrap()
            .len(),
        6
    );

    // L3/L4: small integers before `×` stay counts (unloaded).
    for (name, len) in [("L3", 6), ("L4", 7)] {
        let ex = find_exercise(&summary, name);
        let sets = ex["sets"].as_array().unwrap();
        assert_eq!(sets.len(), len, "{name}: {ex}");
        assert!(sets.iter().all(|s| s["weight"].is_null()), "{name}: {ex}");
    }

    // L5: uncounted light pyramid still reads as weights.
    let l5 = find_exercise(&summary, "L5")["sets"].as_array().unwrap();
    assert_eq!(l5.len(), 3);
    assert_eq!(l5[0]["weight"], 2.5);
    assert_eq!(l5[1]["weight"], 5.0);
    assert_eq!(l5[2]["weight"], 7.5);

    // L6: compact decimal rep list.
    let l6 = find_exercise(&summary, "L6")["sets"].as_array().unwrap();
    assert_eq!(l6.len(), 2);
    assert_eq!(l6[0]["weight"], 72.5);
    assert_eq!(l6[1]["weight"], 72.5);

    // L7: three comma groups (`20 2×10, 40 1×5, 60 3×5`).
    let l7 = find_exercise(&summary, "L7")["sets"].as_array().unwrap();
    assert_eq!(l7.len(), 6);
    assert_eq!(l7[0]["weight"], 20.0);
    assert_eq!(l7[2]["weight"], 40.0);
    assert_eq!(l7[3]["weight"], 60.0);

    // L8: `100 kg 5, 5, 4 3×8` keeps 100 kg across all 6 sets.
    let l8 = find_exercise(&summary, "L8")["sets"].as_array().unwrap();
    assert_eq!(l8.len(), 6);
    assert!(l8.iter().all(|s| s["weight"] == 100.0));
    let l8_reps: Vec<u64> = l8.iter().map(|s| s["reps"].as_u64().unwrap()).collect();
    assert_eq!(l8_reps, vec![5, 5, 4, 8, 8, 8]);

    // Plugin tidy checks on L1–L6, L9–L10 via the compiled WASM blob.
    let (plugin, host, plugin_fs) = open_silownia_plugin(&[(TODAY_PATH, journal)], "pl", "kg", 120);
    for (line_idx, want) in [
        (1, "  - [x] [[L1]] 4 kg × 12, 12, 12, 10, 10, 10, 10"),
        (2, "  - [x] [[L2]] 2 kg 6×15"),
        (3, "  - [x] [[L3]] × 3, 3, 3, 3, 3, 2"),
        (4, "  - [x] [[L4]] × 5, 5, 5, 5, 5, 5, 4"),
        (5, "  - [x] [[L5]] 2,5 kg × 15; 5 kg × 12; 7,5 kg × 10"),
        (6, "  - [x] [[L6]] 72,5 kg 2×5"),
    ] {
        let mut ctx = VariantMap::new();
        ctx.insert("page".into(), vtext(TODAY_PATH));
        ctx.insert("selection".into(), vtext(""));
        ctx.insert(
            "block".into(),
            Variant::Map(host.borrow().block_at(TODAY_PATH, line_idx)),
        );
        let res = plugin.run_command("silownia", "tidy", &ctx);
        assert!(res.ok(), "tidy line {line_idx}: {}", res.error);
        let text = String::from_utf8(plugin_fs.file(TODAY_ABS).expect("journal")).expect("utf8");
        assert_eq!(text.lines().nth(line_idx).unwrap(), want);
    }
    for line_idx in [9, 10] {
        let mut ctx = VariantMap::new();
        ctx.insert("page".into(), vtext(TODAY_PATH));
        ctx.insert("selection".into(), vtext(""));
        ctx.insert(
            "block".into(),
            Variant::Map(host.borrow().block_at(TODAY_PATH, line_idx)),
        );
        let res = plugin.run_command("silownia", "tidy", &ctx);
        assert!(res.ok(), "tidy line {line_idx}: {}", res.error);
        let text = String::from_utf8(plugin_fs.file(TODAY_ABS).expect("journal")).expect("utf8");
        assert!(
            !text.lines().nth(line_idx).unwrap().contains(" kg"),
            "RIR/RPE became weight on line {line_idx}: {}",
            text.lines().nth(line_idx).unwrap()
        );
    }
}

/// A remark after a list of repetitions is no set: not in the view, not in the volume, and not in
/// the plan's line that `gym.startPlan` writes into the day's note.
#[test]
fn remarks_after_a_comma_are_no_sets() {
    /// A set's weight and repetitions.
    type Set = (Option<f64>, u64);
    let lines: &[(&str, &[Set])] = &[
        (
            "80 kg × 5, 5, 4, przerwa 3 min",
            &[(Some(80.0), 5), (Some(80.0), 5), (Some(80.0), 4)],
        ),
        (
            "60 kg 12, 10, 8, 90 s przerwy",
            &[(Some(60.0), 12), (Some(60.0), 10), (Some(60.0), 8)],
        ),
        (
            "60 kg × 10, 8, 6, następnym razem 65 kg",
            &[(Some(60.0), 10), (Some(60.0), 8), (Some(60.0), 6)],
        ),
        ("MC × 10, 8, 6, 2 RIR", &[(None, 10), (None, 8), (None, 6)]),
        ("MC 12, 5 z gumą 20", &[(None, 12), (None, 5)]),
        (
            "100 kg 3×5, 80 kg",
            &[(Some(100.0), 5), (Some(100.0), 5), (Some(100.0), 5)],
        ),
        ("20 kg 10, 3×60 s", &[(Some(20.0), 10)]),
        // The load and how its sets were written outlast a remark of its own.
        (
            "4 kg 2×12; przerwa 2 min; 2×10",
            &[
                (Some(4.0), 12),
                (Some(4.0), 12),
                (Some(4.0), 10),
                (Some(4.0), 10),
            ],
        ),
        // Repetitions in pairs are no decimal weight.
        ("10,10 8,8", &[(None, 10), (None, 10), (None, 8), (None, 8)]),
    ];
    let mut journal = String::from("- Trening #trening\n");
    for (i, (line, _)) in lines.iter().enumerate() {
        journal.push_str(&format!("  - [x] [[R{i}]] {line}\n"));
    }
    let fs = make_fs(&[(TODAY_PATH, &journal)]);
    let mut shell = open_shell(&fs, UiLanguage::Pl);
    set_gym(&mut shell, "unit", json!("kg"));
    let summary = rpc(&mut shell, "gym.summary", json!({}));
    for (i, (line, want)) in lines.iter().enumerate() {
        let sets: Vec<Set> = find_exercise(&summary, &format!("R{i}"))["sets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| (s["weight"].as_f64(), s["reps"].as_u64().unwrap()))
            .collect();
        assert_eq!(&sets, want, "{line}");
    }

    // The plugin's tidying: an effort is no weight, and pairs of repetitions stay what they are.
    let journal = concat!(
        "- Trening #trening\n",
        "  - [x] [[P1]] 10,10 8,8\n",
        "  - [x] [[P2]] 3×8 10 RPE\n",
        "  - [x] [[P3]] 3×8 8,5 RPE\n",
    );
    let (plugin, host, plugin_fs) = open_silownia_plugin(&[(TODAY_PATH, journal)], "pl", "kg", 120);
    for line_idx in 1..=3 {
        let mut ctx = VariantMap::new();
        ctx.insert("page".into(), vtext(TODAY_PATH));
        ctx.insert("selection".into(), vtext(""));
        ctx.insert(
            "block".into(),
            Variant::Map(host.borrow().block_at(TODAY_PATH, line_idx)),
        );
        let res = plugin.run_command("silownia", "tidy", &ctx);
        assert!(res.ok(), "tidy line {line_idx}: {}", res.error);
        let text = String::from_utf8(plugin_fs.file(TODAY_ABS).expect("journal")).expect("utf8");
        let line = text.lines().nth(line_idx).unwrap();
        assert!(!line.contains(" kg"), "a weight out of nothing: {line}");
    }
}
