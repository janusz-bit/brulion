//! Fail-first regression tests for:
//! 1. `gym.startPlan` preserving every set and original unit (`kg`, `lb`, `MC`/`BW`, `s`, `min`,
//!    `m`, `km`, mixed schemes like `3×5; 30 s`, descending reps like `MC × 10, 8, 6`, repeated
//!    distances like `3×400 m`, duration `45 min`).
//! 2. `GymPlanExerciseDto` carrying time/distance/sets/setsSummary fields for the plan card.
//! 3. Empty workout headers containing numbers (`- Dzień 1 #trening`, `- Siłownia 60 min #trening`).
//! 4. Cancelled workouts (`[-]`, `CANCELLED`, `CANCELED`) nested inside an ongoing workout.
//! 5. Unlinked run with `plan::` not absorbing unrelated logged sets.
//! 6. Workouts, weigh-ins, and plan exercises inside fenced/unclosed code blocks being ignored.

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig, UiLanguage};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const TODAY: &str = "/vault/journals/2026-12-17.md";
const PLAN_NAME: &str = "Plan ąćęłńóśźż.md";

fn make_shell(
    files: &[(&str, &str)],
    language: UiLanguage,
    unit: Option<&str>,
) -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/journals");
    for (rel, body) in files {
        let abs = format!("/vault/{rel}");
        if let Some((parent, _)) = abs.rsplit_once('/') {
            fs.mkdir_p(parent);
        }
        fs.write_file(&abs, body.as_bytes(), None);
    }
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
    if let Some(u) = unit {
        let _ = shell.handle_rpc(
            "extensions.saveSettings",
            json!({ "id": "silownia", "settings": { "unit": u } }),
        );
    }
    (shell, fs)
}

fn rpc(shell: &mut AppShell, method: &str, params: Value) -> Value {
    shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"))
}

fn journal_text(fs: &MemFs) -> String {
    String::from_utf8(fs.file(TODAY).expect("today journal")).expect("UTF-8")
}

fn find_plan_ex<'a>(summary: &'a Value, name: &str) -> &'a Value {
    summary["plans"][0]["exercises"]
        .as_array()
        .expect("plan exercises")
        .iter()
        .find(|e| e["name"] == name)
        .unwrap_or_else(|| panic!("plan exercise {name} not found in {summary}"))
}

fn full_plan_md() -> &'static str {
    concat!(
        "tags:: plan-treningowy\n\n",
        "- [[Podciąganie ąćęłńóśźż]] MC × 10, 8, 6\n",
        "- [[Podciąganie EN]] BW+25 lb × 8, 6, 5\n",
        "- [[Martwy ciąg]] 100 kg 3×5; 30 s\n",
        "- [[Wiosłowanie]] 3×5; 30 s\n",
        "- [[Interwały żwawe]] 3×400 m\n",
        "- [[Kardio łagodne]] 45 min\n",
        "- [[Deska]] 3×60 s\n",
        "- [[Bieg]] 5 km 27:30\n",
        "- [[Przysiad lb]] 225 lb 3×5\n",
        "- [[Wyciskanie kg]] 80 kg 3×5\n",
    )
}

#[test]
fn start_plan_preserves_every_set_and_original_units_in_kg_and_lb() {
    let expected_lines_pl = concat!(
        "- Plan ąćęłńóśźż #trening\n",
        "  plan:: [[Plan ąćęłńóśźż]]\n",
        "  - [ ] [[Podciąganie ąćęłńóśźż]] MC × 10, 8, 6\n",
        "  - [ ] [[Podciąganie EN]] BW+25 lb × 8, 6, 5\n",
        "  - [ ] [[Martwy ciąg]] 100 kg 3×5; 30 s\n",
        "  - [ ] [[Wiosłowanie]] 3×5; 30 s\n",
        "  - [ ] [[Interwały żwawe]] 3×400 m\n",
        "  - [ ] [[Kardio łagodne]] 45 min\n",
        "  - [ ] [[Deska]] 3×60 s\n",
        "  - [ ] [[Bieg]] 5 km 27:30\n",
        "  - [ ] [[Przysiad lb]] 225 lb 3×5\n",
        "  - [ ] [[Wyciskanie kg]] 80 kg 3×5\n",
    );

    for unit in ["kg", "lb"] {
        let (mut shell, fs) =
            make_shell(&[(PLAN_NAME, full_plan_md())], UiLanguage::Pl, Some(unit));
        let started = rpc(
            &mut shell,
            "gym.startPlan",
            json!({ "planPageId": PLAN_NAME }),
        );
        assert_eq!(journal_text(&fs), expected_lines_pl, "unit={unit}");

        let exercises = started["summary"]["todayWorkouts"][0]["exercises"]
            .as_array()
            .expect("started exercises");
        assert_eq!(exercises.len(), 10, "unit={unit}");

        let by_name = |name: &str| -> &Value {
            exercises
                .iter()
                .find(|e| e["name"] == name)
                .unwrap_or_else(|| panic!("missing {name} in {exercises:?}"))
        };

        let pullups = by_name("Podciąganie ąćęłńóśźż")["sets"].as_array().unwrap();
        assert_eq!(pullups.len(), 3, "unit={unit}: {pullups:?}");
        assert!(pullups.iter().all(|s| s["bodyweight"] == true));
        assert_eq!(
            pullups
                .iter()
                .map(|s| s["reps"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            vec![10, 8, 6]
        );

        let dl = by_name("Martwy ciąg")["sets"].as_array().unwrap();
        assert_eq!(dl.len(), 4, "unit={unit}: {dl:?}");
        assert_eq!(dl[0]["reps"], 5);
        assert_eq!(dl[2]["reps"], 5);
        assert_eq!(dl[3]["durationSec"], 30);

        let row = by_name("Wiosłowanie")["sets"].as_array().unwrap();
        assert_eq!(row.len(), 4, "unit={unit}: {row:?}");
        assert_eq!(row[0]["reps"], 5);
        assert_eq!(row[3]["durationSec"], 30);

        let intervals = by_name("Interwały żwawe")["sets"].as_array().unwrap();
        assert_eq!(intervals.len(), 3, "unit={unit}: {intervals:?}");
        assert!(
            intervals
                .iter()
                .all(|s| s["distanceKm"].as_f64() == Some(0.4))
        );

        let cardio = by_name("Kardio łagodne")["sets"].as_array().unwrap();
        assert_eq!(cardio.len(), 1, "unit={unit}: {cardio:?}");
        assert_eq!(cardio[0]["durationSec"], 2700);

        let plank = by_name("Deska")["sets"].as_array().unwrap();
        assert_eq!(plank.len(), 3, "unit={unit}: {plank:?}");
        assert!(plank.iter().all(|s| s["durationSec"] == 60));

        let run = by_name("Bieg")["sets"].as_array().unwrap();
        assert_eq!(run.len(), 1, "unit={unit}: {run:?}");
        assert_eq!(run[0]["distanceKm"], 5.0);
        assert_eq!(run[0]["durationSec"], 1650);
    }

    // Progression with prior completed sessions preserves non-rep holds and original units.
    let past = concat!(
        "- Poprzedni #trening\n",
        "  - [x] [[Wiosłowanie]] 80 kg 3×5; 30 s\n",
        "  - [x] [[Przysiad lb]] 225 lb 3×5\n",
        "  - [x] [[Wyciskanie kg]] 80 kg 3×5\n",
    );
    let (mut shell_kg, fs_kg) = make_shell(
        &[
            (PLAN_NAME, full_plan_md()),
            ("journals/2026-12-10.md", past),
        ],
        UiLanguage::Pl,
        Some("kg"),
    );
    rpc(
        &mut shell_kg,
        "gym.startPlan",
        json!({ "planPageId": PLAN_NAME }),
    );
    let text_kg = journal_text(&fs_kg);
    assert!(
        text_kg.contains("  - [ ] [[Wiosłowanie]] 82,5 kg 3×5; 30 s\n"),
        "expected progressed Wiosłowanie with hold preserved:\n{text_kg}"
    );
    assert!(
        text_kg.contains("  - [ ] [[Przysiad lb]] 230 lb 3×5\n"),
        "expected Przysiad lb to keep lb and step +5 lb under kg setting:\n{text_kg}"
    );

    let (mut shell_lb, fs_lb) = make_shell(
        &[
            (PLAN_NAME, full_plan_md()),
            ("journals/2026-12-10.md", past),
        ],
        UiLanguage::Pl,
        Some("lb"),
    );
    rpc(
        &mut shell_lb,
        "gym.startPlan",
        json!({ "planPageId": PLAN_NAME }),
    );
    let text_lb = journal_text(&fs_lb);
    assert!(
        text_lb.contains("  - [ ] [[Wyciskanie kg]] 82,5 kg 3×5\n"),
        "expected Wyciskanie kg to keep kg and step +2,5 kg under lb setting:\n{text_lb}"
    );

    // gym.logSet formats 2700 s as 45 min and 3×0.4 km as 3×400 m.
    let (mut shell_log, fs_log) = make_shell(&[], UiLanguage::Pl, Some("kg"));
    rpc(
        &mut shell_log,
        "gym.logSet",
        json!({ "exercise": "Kardio łagodne", "durationSec": 2700, "done": false }),
    );
    rpc(
        &mut shell_log,
        "gym.logSet",
        json!({ "exercise": "Interwały żwawe", "distanceKm": 0.4, "setsCount": 3, "done": false }),
    );
    let logged = journal_text(&fs_log);
    assert!(logged.contains("[[Kardio łagodne]] 45 min"), "{logged}");
    assert!(logged.contains("[[Interwały żwawe]] 3×400 m"), "{logged}");
}

#[test]
fn plan_card_dto_exposes_time_distance_sets_and_summary() {
    let (mut shell, _fs) = make_shell(&[(PLAN_NAME, full_plan_md())], UiLanguage::Pl, Some("kg"));
    let summary = rpc(&mut shell, "gym.summary", json!({}));

    let plank = find_plan_ex(&summary, "Deska");
    assert_eq!(plank["targetSets"], 3, "{plank}");
    assert_eq!(plank["targetReps"], 0, "{plank}");
    assert_eq!(plank["targetDurationSec"], 60, "{plank}");
    assert!(plank["targetDistanceKm"].is_null(), "{plank}");
    assert_eq!(plank["sets"].as_array().unwrap().len(), 3, "{plank}");
    assert_eq!(plank["sets"][0]["durationSec"], 60, "{plank}");
    assert_eq!(plank["setsSummary"], "3×60 s", "{plank}");

    let cardio = find_plan_ex(&summary, "Kardio łagodne");
    assert_eq!(cardio["targetSets"], 1, "{cardio}");
    assert_eq!(cardio["targetReps"], 0, "{cardio}");
    assert_eq!(cardio["targetDurationSec"], 2700, "{cardio}");
    assert_eq!(cardio["setsSummary"], "45 min", "{cardio}");

    let intervals = find_plan_ex(&summary, "Interwały żwawe");
    assert_eq!(intervals["targetSets"], 3, "{intervals}");
    assert_eq!(intervals["targetReps"], 0, "{intervals}");
    assert_eq!(intervals["targetDistanceKm"], 0.4, "{intervals}");
    assert_eq!(
        intervals["sets"].as_array().unwrap().len(),
        3,
        "{intervals}"
    );
    assert_eq!(intervals["sets"][0]["distanceKm"], 0.4, "{intervals}");
    assert_eq!(intervals["setsSummary"], "3×400 m", "{intervals}");

    let run = find_plan_ex(&summary, "Bieg");
    assert_eq!(run["targetSets"], 1, "{run}");
    assert_eq!(run["targetReps"], 0, "{run}");
    assert_eq!(run["targetDistanceKm"], 5.0, "{run}");
    assert_eq!(run["targetDurationSec"], 1650, "{run}");
    assert_eq!(run["setsSummary"], "5 km 27:30", "{run}");

    let pullups = find_plan_ex(&summary, "Podciąganie ąćęłńóśźż");
    let pullup_sets = pullups["sets"].as_array().unwrap();
    assert_eq!(pullup_sets.len(), 3, "{pullups}");
    assert!(pullup_sets.iter().all(|s| s["bodyweight"] == true));
    assert_eq!(
        pullup_sets
            .iter()
            .map(|s| s["reps"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        vec![10, 8, 6]
    );
    assert_eq!(pullups["setsSummary"], "MC × 10, 8, 6", "{pullups}");

    let dl = find_plan_ex(&summary, "Martwy ciąg");
    assert_eq!(dl["sets"].as_array().unwrap().len(), 4, "{dl}");
    assert_eq!(dl["setsSummary"], "100 kg 3×5; 30 s", "{dl}");
}

#[test]
fn empty_workout_with_number_in_name_is_not_misread_as_an_exercise() {
    for (header, lang) in [
        ("- Dzień 1 #trening\n", UiLanguage::Pl),
        ("- Siłownia 60 min #trening\n", UiLanguage::Pl),
        ("- Trening 2 ąćęłńóśźż #trening\n", UiLanguage::Pl),
        ("- Workout 45 min #workout\n", UiLanguage::En),
    ] {
        let (mut shell, fs) = make_shell(&[("journals/2026-12-17.md", header)], lang, Some("kg"));
        let summary = rpc(&mut shell, "gym.summary", json!({}));
        let workouts = summary["todayWorkouts"].as_array().unwrap();
        assert_eq!(workouts.len(), 1, "{header}: {summary}");
        assert_eq!(
            workouts[0]["exercises"].as_array().unwrap().len(),
            0,
            "{header}: {workouts:?}"
        );
        assert_eq!(workouts[0]["totalSets"], 0, "{header}: {workouts:?}");

        rpc(
            &mut shell,
            "gym.logSet",
            json!({ "exercise": "Przysiad", "weight": 60.0, "reps": 5 }),
        );
        assert_eq!(
            journal_text(&fs),
            format!("{header}  - [x] [[Przysiad]] 60 kg × 5\n"),
            "{header}"
        );
    }
}

#[test]
fn cancelled_workout_nested_inside_ongoing_workout_never_receives_sets_or_counts() {
    for (note, expected) in [
        (
            concat!(
                "- Siłownia #trening\n",
                "  - [x] [[Wyciskanie]] 50 kg × 8\n",
                "  - [-] Trening B #trening\n",
                "    - [ ] [[Przysiad]] 60 kg 3×5\n",
            ),
            concat!(
                "- Siłownia #trening\n",
                "  - [x] [[Wyciskanie]] 50 kg × 8\n",
                "  - [-] Trening B #trening\n",
                "    - [ ] [[Przysiad]] 60 kg 3×5\n",
                "  - [x] [[Przysiad]] 65 kg × 5\n",
            ),
        ),
        (
            concat!(
                "- Siłownia #trening\n",
                "  - [x] [[Wyciskanie]] 50 kg × 8\n",
                "  - CANCELLED Trening B #trening\n",
                "    - [ ] [[Przysiad]] 60 kg 3×5\n",
            ),
            concat!(
                "- Siłownia #trening\n",
                "  - [x] [[Wyciskanie]] 50 kg × 8\n",
                "  - CANCELLED Trening B #trening\n",
                "    - [ ] [[Przysiad]] 60 kg 3×5\n",
                "  - [x] [[Przysiad]] 65 kg × 5\n",
            ),
        ),
        (
            concat!(
                "- Siłownia #trening\n",
                "  - [x] [[Wyciskanie]] 50 kg × 8\n",
                "  - CANCELED Trening B #trening\n",
                "    - [ ] [[Przysiad]] 60 kg 3×5\n",
            ),
            concat!(
                "- Siłownia #trening\n",
                "  - [x] [[Wyciskanie]] 50 kg × 8\n",
                "  - CANCELED Trening B #trening\n",
                "    - [ ] [[Przysiad]] 60 kg 3×5\n",
                "  - [x] [[Przysiad]] 65 kg × 5\n",
            ),
        ),
        (
            concat!(
                "- Siłownia #trening\n",
                " - [-] Trening B #trening\n",
                "   - [ ] [[Przysiad]] 60 kg 3×5\n",
            ),
            concat!(
                "- Siłownia #trening\n",
                "  - [x] [[Przysiad]] 65 kg × 5\n",
                " - [-] Trening B #trening\n",
                "   - [ ] [[Przysiad]] 60 kg 3×5\n",
            ),
        ),
    ] {
        let (mut shell, fs) = make_shell(
            &[("journals/2026-12-17.md", note)],
            UiLanguage::Pl,
            Some("kg"),
        );
        let summary = rpc(&mut shell, "gym.summary", json!({}));
        let workouts = summary["todayWorkouts"].as_array().unwrap();
        assert_eq!(workouts.len(), 1, "{note}: {workouts:?}");
        assert_eq!(workouts[0]["title"], "Siłownia", "{note}: {workouts:?}");
        assert!(
            workouts[0]["exercises"]
                .as_array()
                .unwrap()
                .iter()
                .all(|e| e["name"] != "Przysiad"),
            "{note}: cancelled Przysiad must not count: {workouts:?}"
        );

        rpc(
            &mut shell,
            "gym.logSet",
            json!({ "exercise": "Przysiad", "weight": 65.0, "reps": 5 }),
        );
        assert_eq!(journal_text(&fs), expected, "{note}");
    }

    // Top-level cancelled workouts do not count and receive no sets.
    for cancelled in [
        "- [-] Trening B #trening\n  - [ ] [[Przysiad]] 60 kg 3×5\n",
        "- CANCELLED Trening B #trening\n  - [ ] [[Przysiad]] 60 kg 3×5\n",
    ] {
        let (mut shell, fs) = make_shell(
            &[("journals/2026-12-17.md", cancelled)],
            UiLanguage::Pl,
            Some("kg"),
        );
        let summary = rpc(&mut shell, "gym.summary", json!({}));
        assert_eq!(
            summary["todayWorkouts"].as_array().unwrap().len(),
            0,
            "{cancelled}: {summary}"
        );
        rpc(
            &mut shell,
            "gym.logSet",
            json!({ "exercise": "Przysiad", "weight": 65.0, "reps": 5 }),
        );
        assert_eq!(
            journal_text(&fs),
            format!("{cancelled}- Trening #trening\n  - [x] [[Przysiad]] 65 kg × 5\n"),
            "{cancelled}"
        );
    }
}

#[test]
fn unlinked_run_with_plan_property_does_not_absorb_unrelated_sets() {
    let beside_strength = concat!(
        "- Siłownia #trening\n",
        "  - [x] [[Wyciskanie]] 50 kg × 8\n",
        "- Bieg 5 km 27:30 #trening\n",
        "  plan:: [[Półmaraton]]\n",
    );
    let (mut shell, fs) = make_shell(
        &[("journals/2026-12-17.md", beside_strength)],
        UiLanguage::Pl,
        Some("kg"),
    );
    rpc(
        &mut shell,
        "gym.logSet",
        json!({ "exercise": "Przysiad", "weight": 60.0, "reps": 5 }),
    );
    assert_eq!(
        journal_text(&fs),
        concat!(
            "- Siłownia #trening\n",
            "  - [x] [[Wyciskanie]] 50 kg × 8\n",
            "  - [x] [[Przysiad]] 60 kg × 5\n",
            "- Bieg 5 km 27:30 #trening\n",
            "  plan:: [[Półmaraton]]\n",
        )
    );

    // Alone: unrelated exercise starts a new workout; another run appends to the run line.
    let solo = "- Bieg 5 km 27:30 #trening\n  plan:: [[Półmaraton]]\n";
    let (mut shell_solo, fs_solo) = make_shell(
        &[("journals/2026-12-17.md", solo)],
        UiLanguage::Pl,
        Some("kg"),
    );
    rpc(
        &mut shell_solo,
        "gym.logSet",
        json!({ "exercise": "Przysiad", "weight": 60.0, "reps": 5 }),
    );
    assert_eq!(
        journal_text(&fs_solo),
        concat!(
            "- Bieg 5 km 27:30 #trening\n",
            "  plan:: [[Półmaraton]]\n",
            "- Trening #trening\n",
            "  - [x] [[Przysiad]] 60 kg × 5\n",
        )
    );

    let (mut shell_run, fs_run) = make_shell(
        &[("journals/2026-12-17.md", solo)],
        UiLanguage::Pl,
        Some("kg"),
    );
    rpc(
        &mut shell_run,
        "gym.logSet",
        json!({ "exercise": "Bieg", "distanceKm": 6.0, "durationSec": 1800 }),
    );
    assert_eq!(
        journal_text(&fs_run),
        "- Bieg 5 km 27:30; 6 km 30:00 #trening\n  plan:: [[Półmaraton]]\n"
    );
}

#[test]
fn workouts_weigh_ins_and_plan_lines_in_code_blocks_are_ignored() {
    let fenced_journal = concat!(
        "```md\n",
        "- Trening backtick #trening\n",
        "  - [x] [[Przysiad]] 100 kg 3×5\n",
        "- 80 kg #waga\n",
        "```\n",
        "~~~\n",
        "- Trening tilde #trening\n",
        "  - [x] [[Wyciskanie]] 70 kg 3×5\n",
        "~~~\n",
        "- Przykład:\n",
        "  ```md\n",
        "  - Trening indented #trening\n",
        "    - [x] [[Martwy ciąg]] 120 kg 3×5\n",
        "  ```\n",
        "```\n",
        "- Trening unclosed #trening\n",
        "  - [x] [[Wiosłowanie]] 60 kg 3×5\n",
    );
    let (mut shell, fs) = make_shell(
        &[("journals/2026-12-17.md", fenced_journal)],
        UiLanguage::Pl,
        Some("kg"),
    );
    let summary = rpc(&mut shell, "gym.summary", json!({}));
    assert_eq!(
        summary["todayWorkouts"].as_array().unwrap().len(),
        0,
        "fenced workouts must not count: {summary}"
    );
    assert_eq!(
        summary["weighIns"].as_array().unwrap().len(),
        0,
        "fenced weigh-in must not count: {summary}"
    );

    rpc(
        &mut shell,
        "gym.logSet",
        json!({ "exercise": "Przysiad", "weight": 60.0, "reps": 5 }),
    );
    assert_eq!(
        journal_text(&fs),
        format!("{fenced_journal}- Trening #trening\n  - [x] [[Przysiad]] 60 kg × 5\n")
    );

    // Ongoing workout with indented code fence containing a blank line, followed by a real exercise.
    let workout_with_fence = concat!(
        "- Siłownia #trening\n",
        "  ```md\n",
        "  - [x] [[Fake]] 100 kg 3×5\n",
        "\n",
        "  - [x] [[Fake 2]] 90 kg 3×5\n",
        "  ```\n",
        "  - [x] [[Przysiad]] 60 kg 3×5\n",
    );
    let (mut shell_w, _fs_w) = make_shell(
        &[("journals/2026-12-17.md", workout_with_fence)],
        UiLanguage::Pl,
        Some("kg"),
    );
    let sum_w = rpc(&mut shell_w, "gym.summary", json!({}));
    let ex_names: Vec<&str> = sum_w["todayWorkouts"][0]["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(ex_names, vec!["Przysiad"], "{sum_w}");

    // Plan page with fenced code block and unclosed fence.
    let plan_with_fence = concat!(
        "tags:: plan-treningowy\n\n",
        "- [[Przysiad]] 3×5\n",
        "```md\n",
        "- [[Fake]] 100 kg 3×5\n",
        "```\n",
        "~~~\n",
        "- [[Fake unclosed]] 120 kg 3×5\n",
    );
    let (mut shell_p, _fs_p) =
        make_shell(&[("Plan.md", plan_with_fence)], UiLanguage::Pl, Some("kg"));
    let sum_p = rpc(&mut shell_p, "gym.summary", json!({}));
    let plan_names: Vec<&str> = sum_p["plans"][0]["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(plan_names, vec!["Przysiad"], "{sum_p}");
}
