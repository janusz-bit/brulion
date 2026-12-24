//! The gym's unit and rest time are one value, the extension's `unit` and `rest` settings: the
//! native view's `gym.*` methods read what "Settings of Gym" stores, in the summary, in the lines
//! they write and for the rest timer, and keep it over a restart.

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig, UiLanguage};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const TODAY: &str = "/vault/journals/2026-12-17.md";

fn open(fs: &MemFs) -> AppShell {
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 17).at(18, 0, 0, 0),
        1_797_530_400_000,
    ));
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    );
    shell.open_vault("/vault").expect("vault opens");
    shell
}

fn notebook(journal: Option<&str>) -> MemFs {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/journals");
    fs.write_file(
        "/vault/Plan.md",
        "#plan-treningowy\n\n- [[Przysiad]] 3×5\n".as_bytes(),
        None,
    );
    if let Some(text) = journal {
        fs.write_file(TODAY, text.as_bytes(), None);
    }
    fs
}

fn rpc(shell: &mut AppShell, method: &str, params: Value) -> Value {
    shell
        .handle_rpc(method, params)
        .unwrap_or_else(|error| panic!("{method}: {error:?}"))
}

fn set(shell: &mut AppShell, key: &str, value: Value) {
    rpc(
        shell,
        "extensions.setSetting",
        json!({ "extensionId": "silownia", "key": key, "value": value }),
    );
}

fn journal(fs: &MemFs) -> String {
    String::from_utf8(fs.file(TODAY).expect("journal")).expect("UTF-8")
}

fn preferences(summary: &Value) -> (&str, u64) {
    (
        summary["unit"].as_str().expect("unit"),
        summary["restSeconds"].as_u64().expect("restSeconds"),
    )
}

#[test]
fn without_settings_the_gym_is_in_kilograms_and_rests_two_minutes() {
    let mut shell = open(&notebook(None));
    let summary = rpc(&mut shell, "gym.summary", json!({}));
    assert_eq!(preferences(&summary), ("kg", 120));
}

#[test]
fn the_extension_settings_are_the_views_unit_and_rest_time_also_after_a_restart() {
    let fs = notebook(None);
    let mut shell = open(&fs);
    set(&mut shell, "unit", json!("lb"));
    set(&mut shell, "rest", json!(150));

    let summary = rpc(&mut shell, "gym.summary", json!({}));
    assert_eq!(preferences(&summary), ("lb", 150));
    assert_eq!(summary["plans"][0]["restSeconds"], 150);

    drop(shell);
    let mut restarted = open(&fs);
    let summary = rpc(&mut restarted, "gym.summary", json!({}));
    assert_eq!(preferences(&summary), ("lb", 150));
}

#[test]
fn lines_written_without_a_unit_of_their_own_are_in_the_settings_unit() {
    let fs = notebook(None);
    let mut shell = open(&fs);
    set(&mut shell, "unit", json!("lb"));

    let logged = rpc(
        &mut shell,
        "gym.logSet",
        json!({ "exercise": "Żuraw", "weight": 135, "reps": 5, "setsCount": 3 }),
    );
    assert!(
        journal(&fs).contains("[[Żuraw]] 135 lb 3×5"),
        "{}",
        journal(&fs)
    );
    assert_eq!(logged["summary"]["unit"], "lb");
    assert_eq!(logged["summary"]["todayWorkouts"][0]["restSeconds"], 120);

    let weighed = rpc(&mut shell, "gym.logWeight", json!({ "weight": 181 }));
    assert!(journal(&fs).contains("- 181 lb #waga"), "{}", journal(&fs));
    assert_eq!(weighed["summary"]["unit"], "lb");

    // A toggle answers with the summary the view shows next: in the same unit.
    let line = journal(&fs)
        .lines()
        .position(|l| l.contains("Żuraw"))
        .expect("the exercise's line");
    let toggled = rpc(
        &mut shell,
        "gym.toggleExercise",
        json!({ "pageId": "journals/2026-12-17.md", "line": line, "done": true }),
    );
    assert_eq!(toggled["summary"]["unit"], "lb");
}

#[test]
fn a_logged_set_answers_with_the_rest_of_the_workout_it_went_into() {
    let mut shell = open(&notebook(Some(concat!(
        "- [[Bieg]] 5 km 27:30 #trening\n",
        "- Siłownia #trening\n",
        "  przerwa:: 3 min\n",
        "  - [ ] [[Przysiad]] 60 kg 3×5\n",
        "- [-] Wieczorem #trening\n",
        "  przerwa:: 1 min\n",
        "  - [ ] [[Przysiad]] 60 kg 3×5\n",
    ))));
    set(&mut shell, "rest", json!(45));
    let mut rest = |set: Value| rpc(&mut shell, "gym.logSet", set)["restSeconds"].clone();

    // Into its line, under its workout and into the one line that is a workout.
    assert_eq!(rest(json!({ "exercise": "Przysiad", "weight": 60 })), 180);
    assert_eq!(rest(json!({ "exercise": "Żuraw", "weight": 40 })), 180);
    assert_eq!(rest(json!({ "exercise": "Bieg", "distanceKm": 3 })), 45);
    // Another day's workout is none of those the view shows.
    assert_eq!(
        rest(json!({ "exercise": "Żuraw", "weight": 40, "date": "2026-12-16" })),
        Value::Null
    );

    // Into a workout of its own.
    let mut shell = open(&notebook(Some("- Zażółć gęślą jaźń\n")));
    let logged = rpc(&mut shell, "gym.logSet", json!({ "exercise": "Żuraw" }));
    assert_eq!(logged["restSeconds"], 120);
}

#[test]
fn a_change_of_unit_converts_the_view_and_leaves_the_notebook_as_it_is() {
    let written = "- Trening #trening\n  rest:: 3 min\n  - [x] [[Przysiad]] 60 kg 3×5\n";
    let fs = notebook(Some(written));
    let mut shell = open(&fs);
    set(&mut shell, "unit", json!("lb"));
    set(&mut shell, "rest", json!(45));

    let summary = rpc(&mut shell, "gym.summary", json!({}));

    assert_eq!(journal(&fs), written);
    let workout = &summary["todayWorkouts"][0];
    let weight = workout["exercises"][0]["sets"][0]["weight"]
        .as_f64()
        .expect("weight");
    assert!((weight - 132.277).abs() < 0.001, "{weight}");
    // The note's own rest time wins over the setting.
    assert_eq!(workout["restSeconds"], 180);
    assert_eq!(summary["restSeconds"], 45);
}
