//! The built-in gym extension (`src/core/extensions/builtin/silownia.luau`) on a real notebook
//! (`tst_extensions_gym.cpp`): a vault, its index and the `NotebookHost`. Writing an exercise line
//! back in Brulion's spelling, the history, records and progress, a plan written into today's note
//! with progression, today's view and its actions, a stale line, the catalog, English notes,
//! hostile lines, two years of workouts.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use brulion_extensions::builtin::builtin_extension;
use brulion_extensions::{
    CallResult, Host, Status, Variant, VariantExt, VariantMap, resolved_data, vmap, vtext,
};
use common::nb::Nb;
use common::{approx, json_text};
use jiff::Span;
use jiff::civil::date;

const ID: &str = "silownia";

/// The C++ test's bound of work is `Limits{}.timeoutMs * BRULION_TEST_SLOWDOWN`; the clock here
/// is a wall clock, so five times that.
const WORK_MS: u128 = 5 * 2000;

const SAMPLE_NOTES: &[(&str, &str)] = &[
    (
        "Trening A.md",
        "tags:: plan-treningowy\nprzerwa:: 3 min\n\n- [[Przysiad]] 3×5\n- [[Wyciskanie leżąc]] 3×5\n- [[Wiosłowanie sztangą]] 3×5\n",
    ),
    (
        "Trening B.md",
        "tags:: plan-treningowy\n\n- [[Przysiad]] 3×5\n- [[Wyciskanie żołnierskie]] 3×5\n- [[Martwy ciąg]] 1×5\n  progresja:: +5 kg\n- [[Podciąganie]] MC 3×8\n",
    ),
    (
        "journals/2026-11-02.md",
        "- Trening A #trening\n  plan:: [[Trening A]]\n  - [x] [[Przysiad]] 95 kg 3×5\n  - [x] [[Wyciskanie leżąc]] 60 kg × 10; 77,5 kg 3×5\n- Zakupy: mleko, chleb\n",
    ),
    (
        "journals/2026-11-04.md",
        "- Trening B #trening\n  plan:: [[Trening B]]\n  - [x] [[Przysiad]] 97,5 kg 3×5\n  - [x] [[Wyciskanie żołnierskie]] 45 kg × 5, 5, 4\n  - [x] [[Martwy ciąg]] 120 kg 1×5 ✅ 2026-11-04\n  - [x] [[Podciąganie]] MC × 8, 7, 6\n",
    ),
    (
        "journals/2026-11-06.md",
        "- Trening A #trening\n  - [x] [[Przysiad]] 100 kg 3×5\n  - [x] [[Wyciskanie leżąc]] 80 kg × 5, 5, 4 @9\n  - [ ] [[Wiosłowanie sztangą]] 60 kg 3×5\n  - Rozgrzewka na rowerku, bez liczb\n",
    ),
    ("journals/2026-11-08.md", "- [[Bieg]] 5 km 27:30 #trening\n"),
    (
        "journals/2026-11-09.md",
        "- Trening B #trening\n  - [x] [[przysiad]] 102,5 kg 3×5\n  - [-] [[Martwy ciąg]] 125 kg 1×5\n",
    ),
];

fn open(files: &[(&str, &str)], language: &str) -> Nb {
    Nb::open_builtin(files, ID, language, date(2026, 11, 11).at(18, 30, 0, 0))
}

fn open_pl(files: &[(&str, &str)]) -> Nb {
    open(files, "pl")
}

fn command(nb: &Nb, name: &str, ctx: &VariantMap) -> CallResult {
    nb.command(ID, name, ctx)
}

fn ctx_at(nb: &Nb, path: &str, line: usize) -> VariantMap {
    let mut ctx = VariantMap::new();
    ctx.insert("page".into(), vtext(path));
    ctx.insert("selection".into(), vtext(""));
    let block = nb.host.borrow().block_at(path, line);
    if !block.is_empty() {
        ctx.insert("block".into(), Variant::Map(block));
    }
    ctx
}

fn params<const N: usize>(pairs: [(&str, Variant); N]) -> VariantMap {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn render(nb: &Nb, view: &str, params: &VariantMap) -> Variant {
    let r = nb.engine.render(ID, view, params);
    assert!(r.ok(), "{}: {}", view, r.error);
    r.value
}

/// A card's controls in order, through its lines (the rows in the card).
fn controls_of(card: &Variant) -> Vec<Variant> {
    card.get("children")
        .to_list()
        .iter()
        .flat_map(|line| line.get("children").to_list())
        .collect()
}

/// The first card of today's view whose link names `exercise` (null: none).
fn card_of(view: &Variant, exercise: &str) -> Variant {
    for card in view.get("children").to_list() {
        if card.get("type").to_qstring() != "card" {
            continue;
        }
        let controls = controls_of(&card);
        if controls.len() > 1 && controls[1].get("page").to_qstring() == exercise {
            return card;
        }
    }
    Variant::Null
}

fn control(card: &Variant, kind: &str, nth: usize) -> Variant {
    controls_of(card)
        .into_iter()
        .filter(|c| c.get("type").to_qstring() == kind)
        .nth(nth - 1)
        .unwrap_or(Variant::Null)
}

/// The kinds of a card's lines and their controls: "row: check link text|row: stepper stepper|…".
fn lines_of(card: &Variant) -> String {
    card.get("children")
        .to_list()
        .iter()
        .map(|line| {
            let types: Vec<String> = line
                .get("children")
                .to_list()
                .iter()
                .map(|c| c.get("type").to_qstring())
                .collect();
            format!("{}: {}", line.get("type").to_qstring(), types.join(" "))
        })
        .collect::<Vec<_>>()
        .join("|")
}

fn act(nb: &Nb, node: &Variant, extra: &[(&str, Variant)]) -> CallResult {
    let mut args = node.get("args").to_map();
    for (k, v) in extra {
        args.insert((*k).to_string(), v.clone());
    }
    nb.engine
        .act(ID, "today", &node.get("action").to_qstring(), &args)
}

fn act_in(nb: &Nb, view: &str, action: &str, args: &VariantMap) -> CallResult {
    nb.engine.act(ID, view, action, args)
}

fn text_of(v: &Variant, key: &str) -> String {
    v.get(key).to_qstring()
}

#[test]
fn tidy() {
    // (line, the line written back; None: not an exercise, nothing changes)
    let same = |line: &'static str| (line, Some(line));
    let to = |line: &'static str, expected: &'static str| (line, Some(expected));
    let mut rows: Vec<(&str, Option<&str>)> = vec![
        same("- [[Przysiad]] 100 kg 5×5"),
        same("- [[Wyciskanie leżąc]] 60 kg × 10; 80 kg × 5, 5, 4 @9"),
        to(
            "- [[Wyciskanie leżąc]] 60 kg × 10, 80 kg × 5, 5, 4",
            "- [[Wyciskanie leżąc]] 60 kg × 10; 80 kg × 5, 5, 4",
        ),
        to("- Przysiad 4x8 60kg", "- Przysiad 60 kg 4×8"),
        to("- Przysiad: 3 x 5 x 100 kg", "- Przysiad 100 kg 3×5"),
        same("- [[Wyciskanie żołnierskie]] 42,5 kg 3×8 @7,5"),
        to(
            "- [[Wyciskanie żołnierskie]] 42.5 kg 3x8",
            "- [[Wyciskanie żołnierskie]] 42,5 kg 3×8",
        ),
        same("- [[Podciąganie]] MC × 10, 8, 6"),
        same("- [[Podciąganie]] 3×8"),
        to("- [[Wiosłowanie]] 3 x 8", "- [[Wiosłowanie]] 3×8"),
        same("- [[Dipy]] MC+10 kg 3×8"),
        same("- [[Podciąganie]] MC-20 kg × 5"),
        same("- [[Plank]] 3×60 s"),
        to("- [[Plank]] 3x2 min", "- [[Plank]] 3×2 min"),
        same("- [[Plank]] 45 s"),
        same("- [[Bieg]] 5 km 27:30"),
        same("- [[Rower]] 42,2 km 1:35:10"),
        same("- [x] [[Wiosłowanie sztangą|Wiosłowanie]] 60 kg × 8 ✅ 2026-11-04"),
        to(
            "- [x] [[Wiosłowanie sztangą|Wiosłowanie]] 60kg x8 ✅ 2026-11-04",
            "- [x] [[Wiosłowanie sztangą|Wiosłowanie]] 60 kg × 8 ✅ 2026-11-04",
        ),
        same("- [[Przysiad]] 225 lb 3×5 #nogi ^ab12cd"),
        to(
            "- [[Przysiad]] 225lbs 3x5 #nogi ^ab12cd",
            "- [[Przysiad]] 225 lb 3×5 #nogi ^ab12cd",
        ),
        same("- Rozciąganie 10 min"),
        same("- [[Przysiad]] 100 kg × 5 ciężko, kolano boli"),
        same("- [[Przysiad]] 100 kg 3×5 (kolano boli 2 dni, 3 serie lżej)"),
        same("- [[Przysiad]] 100 kg 3×5 — 2 tygodnie przerwy"),
        same("- [[Ćwiczenie 21]] 10 kg × 21"),
        same("- Bieg 21,1 km"),
        to(
            "- [[Przysiad]] 100 kg × 5,5,4",
            "- [[Przysiad]] 100 kg × 5, 5, 4",
        ),
        to("- [[Przysiad]] 100kg 3x5", "- [[Przysiad]] 100 kg 3×5"),
        same("- [[Przysiad]] 100 kg × 1"),
        to(
            "  - [ ] [[Przysiad]]  100 kg   5 x 5",
            "  - [ ] [[Przysiad]] 100 kg 5×5",
        ),
        to(
            "- TODO [[Przysiad]] 100 kg 5x5",
            "- TODO [[Przysiad]] 100 kg 5×5",
        ),
    ];
    for none in [
        "- Trening A",
        "- Trening: Push",
        "- [[Przysiad]]",
        "- 100 kg 5×5",
        "- [[Przysiad",
        "- [[]] 5×5",
    ] {
        rows.push((none, None));
    }
    for (line, expected) in rows {
        let before = format!("# Linie\r\n\r\n{line}\r\n- dalej\r\n");
        let nb = open_pl(&[("Linie.md", before.as_str())]);
        let r = command(&nb, "tidy", &ctx_at(&nb, "Linie.md", 2));
        assert!(r.ok(), "{line}: {}", r.error);
        let after = nb.file("Linie.md");
        match expected {
            None => {
                assert!(
                    r.value.to_qstring().starts_with("Ustaw kursor"),
                    "{line}: {}",
                    r.value.to_qstring()
                );
                assert_eq!(after, before, "{line}");
            }
            Some(expected) => {
                // line endings kept
                assert_eq!(
                    after,
                    format!("# Linie\r\n\r\n{expected}\r\n- dalej\r\n"),
                    "{line}"
                );
                // writing is stable: tidying again changes nothing
                assert!(
                    command(&nb, "tidy", &ctx_at(&nb, "Linie.md", 2)).ok(),
                    "{line}"
                );
                assert_eq!(nb.file("Linie.md"), after, "{line}");
            }
        }
    }
}

#[test]
fn tidy_in_english() {
    let nb = open(
        &[(
            "Lines.md",
            "- [[Squat]] 3x8 100kg\n- [[Pull-up]] bw x 10, 8\n",
        )],
        "en",
    );
    assert!(command(&nb, "tidy", &ctx_at(&nb, "Lines.md", 0)).ok());
    assert!(command(&nb, "tidy", &ctx_at(&nb, "Lines.md", 1)).ok());
    assert_eq!(
        nb.file("Lines.md"),
        "- [[Squat]] 100 kg 3×8\n- [[Pull-up]] BW × 10, 8\n"
    );
    assert!(
        command(&nb, "tidy", &ctx_at(&nb, "Lines.md", 5))
            .value
            .to_qstring()
            .starts_with("Put the cursor")
    );
}

#[test]
fn history_and_progress() {
    let nb = open_pl(SAMPLE_NOTES);
    let list = render(&nb, "progress", &VariantMap::new());
    let names: Vec<String> = list
        .get("children")
        .to_list()
        .iter()
        .map(|row| row.get("children").to_list()[0].get("label").to_qstring())
        .collect();
    // done lines only ([ ] planned, [-] cancelled are not history), names compared folded
    assert_eq!(
        names,
        vec![
            "Bieg",
            "Martwy ciąg",
            "Podciąganie",
            "Przysiad",
            "Wyciskanie leżąc",
            "Wyciskanie żołnierskie"
        ]
    );
    let squat_row = list.get("children").to_list()[3].clone();
    assert_eq!(
        squat_row.get("children").to_list()[1]
            .get("text")
            .to_qstring(),
        "Rekord: 102,5 kg × 5 (szac. 1RM 119,6 kg), 2026-11-09 · 4 sesje"
    );

    let squat = render(&nb, "progress", &params([("exercise", vtext("Przysiad"))]));
    let mut chart = Variant::Null;
    let mut table = Variant::Null;
    for item in squat.get("children").to_list() {
        match item.get("type").to_qstring().as_str() {
            "chart" => chart = item,
            "table" => table = item,
            _ => {}
        }
    }
    assert_eq!(
        chart.get("labels").to_string_list(),
        vec!["2026-11-02", "2026-11-04", "2026-11-06", "2026-11-09"]
    );
    let estimates = chart.get("series").to_list()[0].get("values").to_list();
    assert_eq!(estimates.len(), 4);
    assert_eq!((estimates[0].to_f64() * 10.0).round() as i64, 1108);
    assert_eq!((estimates[3].to_f64() * 10.0).round() as i64, 1196);
    // newest first
    let rows = table.get("rows").to_list();
    assert_eq!(
        rows[0].to_string_list(),
        vec!["2026-11-09", "102,5 kg 3×5", "1537,5 kg", "119,6 kg"]
    );
    assert_eq!(
        rows[3].to_string_list(),
        vec!["2026-11-02", "95 kg 3×5", "1425 kg", "110,8 kg"]
    );
    // one session: no chart; an unknown exercise: just the link
    let run = render(&nb, "progress", &params([("exercise", vtext("Bieg"))]));
    for item in run.get("children").to_list() {
        assert_ne!(item.get("type").to_qstring(), "chart");
    }
}

#[test]
fn start_a_workout_from_a_plan() {
    let nb = open_pl(SAMPLE_NOTES);
    let mut r = command(&nb, "start", &VariantMap::new());
    assert_eq!(r.status, Status::Suspended);
    assert_eq!(
        r.value.get("options").to_string_list(),
        vec!["Trening A", "Trening B"]
    );
    r = nb.engine.resume(&vtext("Trening B"));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        r.value.to_qstring(),
        "Trening „Trening B” dopisany do dzisiejszej notatki"
    );
    // progression: the squat's 3×5 at 102,5 kg all done → +2,5; the press missed a rep → the
    // same; the deadlift's last done session (the cancelled one does not count) → +5 kg (its
    // plan's progresja::); pull-ups stay bodyweight
    assert_eq!(
        nb.file("journals/2026-11-11.md").trim(),
        "- Trening B #trening\n  plan:: [[Trening B]]\n  - [ ] [[Przysiad]] 105 kg 3×5\n  - [ ] [[Wyciskanie żołnierskie]] 45 kg 3×5\n  - [ ] [[Martwy ciąg]] 125 kg × 5\n  - [ ] [[Podciąganie]] MC 3×8"
    );
    // cancelled
    assert_eq!(
        command(&nb, "start", &VariantMap::new()).status,
        Status::Suspended
    );
    assert_eq!(
        nb.engine.resume(&Variant::Null).value.to_qstring(),
        "Anulowano"
    );
    // no plans at all
    let nb = open_pl(&[("journals/2026-11-02.md", "- x\n")]);
    assert!(
        command(&nb, "start", &VariantMap::new())
            .value
            .to_qstring()
            .starts_with("Brak planów")
    );
}

#[test]
fn todays_workout_on_a_phone() {
    let nb = open_pl(SAMPLE_NOTES);
    command(&nb, "start", &VariantMap::new());
    assert!(nb.engine.resume(&vtext("Trening B")).ok());
    let today = "journals/2026-11-11.md";
    let no_params = VariantMap::new();

    let view = render(&nb, "today", &no_params);
    assert_eq!(
        view.get("children").to_list()[0].get("text").to_qstring(),
        "Trening B"
    );
    let mut row = card_of(&view, "Przysiad");
    assert_eq!(text_of(&control(&row, "text", 1), "text"), "105 kg 3×5");
    assert!(!control(&row, "check", 1).get("checked").to_bool());

    // "+ seria": one more set like the last, and the rest timer (Trening B sets none: 2 minutes)
    assert!(act(&nb, &control(&row, "button", 1), &[]).ok());
    assert_eq!(nb.line_of(today, 2), "  - [ ] [[Przysiad]] 105 kg 4×5");
    assert_eq!(
        nb.timers.borrow().first(),
        Some(&(120, "Przerwa".to_string()))
    );

    // without a rest:: anywhere, the gym's own setting decides (Settings → Extensions → Gym)
    assert_eq!(nb.engine.settings_of(ID)[0].get("key").to_qstring(), "rest");
    assert!(
        nb.host
            .borrow_mut()
            .set_setting(ID, "rest", &Variant::Int(90))
            .is_ok()
    );
    let rest_of = |nb: &Nb| {
        control(
            &card_of(&render(nb, "today", &VariantMap::new()), "Przysiad"),
            "button",
            1,
        )
        .get("args")
        .get("rest")
        .to_i64()
    };
    assert_eq!(rest_of(&nb), 90);
    assert!(
        nb.engine
            .evaluate(ID, "brulion.setSetting(\"rest\", nil)", "t")
            .ok()
    );
    assert_eq!(rest_of(&nb), 120);

    // every card has the same lines, however long its texts: the exercise, the last set's
    // steppers, the set buttons
    row = card_of(&render(&nb, "today", &no_params), "Przysiad");
    assert_eq!(
        lines_of(&row),
        "row: check link text|row: stepper stepper|row: button button"
    );

    // the steppers change the last set
    assert!(approx(
        control(&row, "stepper", 1).get("step").to_f64(),
        2.5
    ));
    assert!(
        act(
            &nb,
            &control(&row, "stepper", 1),
            &[("value", Variant::Double(107.5))]
        )
        .ok()
    );
    row = card_of(&render(&nb, "today", &no_params), "Przysiad");
    assert!(
        act(
            &nb,
            &control(&row, "stepper", 2),
            &[("value", Variant::Int(3))]
        )
        .ok()
    );
    assert_eq!(
        nb.line_of(today, 2),
        "  - [ ] [[Przysiad]] 105 kg 3×5; 107,5 kg × 3"
    );
    // "− seria"
    row = card_of(&render(&nb, "today", &no_params), "Przysiad");
    assert!(act(&nb, &control(&row, "button", 2), &[]).ok());
    assert_eq!(nb.line_of(today, 2), "  - [ ] [[Przysiad]] 105 kg 3×5");

    // tick it: Obsidian Tasks' done date, and the history has today's squat
    row = card_of(&render(&nb, "today", &no_params), "Przysiad");
    assert!(act(&nb, &control(&row, "check", 1), &[]).ok());
    assert_eq!(
        nb.line_of(today, 2),
        "  - [x] [[Przysiad]] 105 kg 3×5 ✅ 2026-11-11"
    );
    row = card_of(&render(&nb, "today", &no_params), "Przysiad");
    assert!(control(&row, "check", 1).get("checked").to_bool());
    // a change of a done line keeps its done date; unticking removes it
    assert!(act(&nb, &control(&row, "button", 1), &[]).ok());
    assert_eq!(
        nb.line_of(today, 2),
        "  - [x] [[Przysiad]] 105 kg 4×5 ✅ 2026-11-11"
    );
    row = card_of(&render(&nb, "today", &no_params), "Przysiad");
    assert!(act(&nb, &control(&row, "check", 1), &[]).ok());
    assert_eq!(nb.line_of(today, 2), "  - [ ] [[Przysiad]] 105 kg 4×5");

    // a line changed elsewhere (a sync arrived) is refused, not overwritten
    let stale = card_of(&render(&nb, "today", &no_params), "Martwy ciąg");
    let mut lines: Vec<String> = nb.file(today).split('\n').map(str::to_string).collect();
    lines[4] = "  - [ ] [[Martwy ciąg]] 130 kg × 5".into();
    nb.write_outside(today, &lines.join("\n"));
    let r = act(&nb, &control(&stale, "button", 1), &[]);
    assert_eq!(r.status, Status::Error);
    assert!(r.error.contains("stale"), "{}", r.error);
    assert_eq!(nb.line_of(today, 4), "  - [ ] [[Martwy ciąg]] 130 kg × 5");

    // bodyweight rows have a reps stepper only
    row = card_of(&render(&nb, "today", &no_params), "Podciąganie");
    assert_eq!(control(&row, "stepper", 1).get("unit").to_qstring(), "");
    assert!(control(&row, "stepper", 2).to_map().is_empty());
    assert_eq!(
        lines_of(&row),
        "row: check link text|row: stepper|row: button button"
    );
}

#[test]
fn a_plan_without_history() {
    // No weight in the plan and none done yet: the sets as planned, the weight left to fill in
    // (the stepper starts at 0), never "MC".
    let nb = open_pl(&[(
        "Nowy plan.md",
        "tags:: plan-treningowy\n\n- [[Przysiad]] 3×5\n- [[Pompki]] MC 3×10\n",
    )]);
    command(&nb, "start", &VariantMap::new());
    assert!(nb.engine.resume(&vtext("Nowy plan")).ok());
    assert_eq!(
        nb.file("journals/2026-11-11.md").trim(),
        "- Nowy plan #trening\n  plan:: [[Nowy plan]]\n  - [ ] [[Przysiad]] 3×5\n  - [ ] [[Pompki]] MC 3×10"
    );
    let mut row = card_of(&render(&nb, "today", &VariantMap::new()), "Przysiad");
    assert!(approx(
        control(&row, "stepper", 1).get("value").to_f64(),
        0.0
    ));
    assert!(
        act(
            &nb,
            &control(&row, "stepper", 1),
            &[("value", Variant::Int(60))]
        )
        .ok()
    );
    assert_eq!(
        nb.line_of("journals/2026-11-11.md", 2),
        "  - [ ] [[Przysiad]] 60 kg 3×5"
    ); // every set's
    row = card_of(&render(&nb, "today", &VariantMap::new()), "Pompki");
    assert!(control(&row, "stepper", 2).to_map().is_empty()); // MC: reps only
}

#[test]
fn rest_from_the_plan_page() {
    let mut notes: Vec<(&str, &str)> = SAMPLE_NOTES.to_vec();
    notes.push((
        "journals/2026-11-11.md",
        "- Trening A #trening\n  plan:: [[Trening A]]\n  - [ ] [[Przysiad]] 100 kg 3×5\n",
    ));
    let nb = open_pl(&notes);
    let row = card_of(&render(&nb, "today", &VariantMap::new()), "Przysiad");
    assert_eq!(
        control(&row, "button", 1).get("args").get("rest").to_i64(),
        180
    );
}

#[test]
fn empty_today() {
    let nb = open_pl(SAMPLE_NOTES);
    let items = render(&nb, "today", &VariantMap::new())
        .get("children")
        .to_list();
    assert_eq!(items[0].get("type").to_qstring(), "empty");
    assert_eq!(items[0].get("title").to_qstring(), "Dziś bez treningu");
    assert_eq!(items[1].get("command").to_qstring(), "start");
}

#[test]
fn add_set_from_the_palette() {
    let nb = open_pl(SAMPLE_NOTES);
    let mut r = command(&nb, "add-set", &ctx_at(&nb, "journals/2026-11-04.md", 3));
    assert_eq!(r.status, Status::Suspended);
    let fields = r.value.get("fields").to_list();
    assert!(approx(fields[0].get("value").to_f64(), 45.0));
    assert!(approx(fields[1].get("value").to_f64(), 4.0));
    r = nb.engine.resume(&vmap([
        ("weight", Variant::Double(47.5)),
        ("reps", Variant::Int(3)),
    ]));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        nb.line_of("journals/2026-11-04.md", 3),
        "  - [x] [[Wyciskanie żołnierskie]] 45 kg × 5, 5, 4; 47,5 kg × 3"
    );
    assert_eq!(nb.timers.borrow().len(), 1);
    // on a workout's title
    assert!(
        command(&nb, "add-set", &ctx_at(&nb, "journals/2026-11-04.md", 0))
            .value
            .to_qstring()
            .starts_with("Ustaw kursor")
    );
}

#[test]
fn exercise_from_the_catalog() {
    let nb = open_pl(SAMPLE_NOTES);
    let none = VariantMap::new();
    let mut r = command(&nb, "from-catalog", &none);
    assert_eq!(r.status, Status::Suspended);
    r = nb.engine.resume(&vtext("WYCISKANIE HANTLI"));
    assert_eq!(r.status, Status::Suspended);
    assert!(
        r.value
            .get("options")
            .to_string_list()
            .contains(&"Wyciskanie hantli na ławce skośnej".to_string())
    );
    r = nb
        .engine
        .resume(&vtext("Wyciskanie hantli na ławce skośnej"));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        r.value.to_qstring(),
        "Utworzono stronę „Wyciskanie hantli na ławce skośnej”"
    );
    let page = nb
        .host
        .borrow()
        .path_of("Wyciskanie hantli na ławce skośnej");
    assert!(!page.is_empty());
    // its catalog id, muscles, equipment, kind and level as properties, the instructions under them
    let text = nb.file(&page);
    assert!(
        text.starts_with(
            "katalog:: incline-dumbbell-press\nmiesnie:: klatka piersiowa\nmiesnie-pomocnicze:: barki, triceps\nsprzet:: hantle\nkategoria:: siłowe\npoziom:: początkujący\n\n## Wykonanie\n\n1. "
        ),
        "{text}"
    ); // Polish instructions: no note
    assert!(text.contains("\n2. ") && text.ends_with('\n'));
    // one match is taken at once; an existing page is kept; English names find it too
    command(&nb, "from-catalog", &none);
    r = nb.engine.resume(&vtext("deadlift"));
    assert_eq!(r.status, Status::Suspended); // Martwy ciąg, rumuński, sumo, …: the best first
    let options = r.value.get("options").to_string_list();
    assert_eq!(options[0], "Martwy ciąg");
    assert!(options.len() <= 50);
    nb.engine.cancel();
    command(&nb, "from-catalog", &none);
    r = nb.engine.resume(&vtext("kółko"));
    assert_eq!(r.value.to_qstring(), "Utworzono stronę „Kółko do brzucha”");
    command(&nb, "from-catalog", &none);
    r = nb.engine.resume(&vtext("ab wheel"));
    assert_eq!(
        r.value.to_qstring(),
        "Strona „Kółko do brzucha” już istnieje"
    );
    command(&nb, "from-catalog", &none);
    assert_eq!(
        nb.engine.resume(&vtext("xyz")).value.to_qstring(),
        "Nie ma takiego ćwiczenia w katalogu"
    );
}

/// The catalog's command for the command line: `{ total, exercises }` or `{ error, unknown }`.
fn search(nb: &Nb, args: VariantMap) -> Variant {
    let mut ctx = VariantMap::new();
    ctx.insert("page".into(), vtext(""));
    ctx.insert("args".into(), Variant::Map(args));
    let r = command(nb, "catalog-search", &ctx);
    assert!(r.ok(), "{}", r.error);
    r.value
}

fn ids(found: &Variant) -> Vec<String> {
    found
        .get("exercises")
        .to_list()
        .iter()
        .map(|e| e.get("id").to_qstring())
        .collect()
}

#[test]
fn catalog_keeps_its_ids() {
    // Brulion's 51 exercises keep their ids and names (pages and notes name them); the rest is
    // free-exercise-db's, every id once.
    let nb = open_pl(&[]);
    let all = search(&nb, params([("limit", Variant::Int(2000))]));
    assert!(
        all.get("total").to_i64() > 850,
        "{}",
        all.get("total").to_qstring()
    );
    let every = ids(&all);
    assert_eq!(every.iter().collect::<BTreeSet<_>>().len(), every.len());
    let own = [
        "back-squat",
        "front-squat",
        "goblet-squat",
        "leg-press",
        "lunge",
        "bulgarian-split-squat",
        "romanian-deadlift",
        "leg-curl",
        "leg-extension",
        "hip-thrust",
        "calf-raise",
        "deadlift",
        "sumo-deadlift",
        "pull-up",
        "chin-up",
        "barbell-row",
        "dumbbell-row",
        "lat-pulldown",
        "seated-cable-row",
        "face-pull",
        "bench-press",
        "incline-bench-press",
        "dumbbell-bench-press",
        "incline-dumbbell-press",
        "dumbbell-fly",
        "dip",
        "push-up",
        "overhead-press",
        "dumbbell-shoulder-press",
        "lateral-raise",
        "rear-delt-fly",
        "shrug",
        "barbell-curl",
        "dumbbell-curl",
        "hammer-curl",
        "triceps-pushdown",
        "skull-crusher",
        "close-grip-bench-press",
        "plank",
        "side-plank",
        "hanging-leg-raise",
        "crunch",
        "russian-twist",
        "ab-wheel",
        "kettlebell-swing",
        "clean",
        "burpee",
        "running",
        "rowing",
        "cycling",
        "jump-rope",
    ];
    assert_eq!(own.len(), 51);
    for id in own {
        assert!(every.iter().any(|e| e == id), "{id}");
    }
    let squat = search(&nb, params([("id", vtext("back-squat"))]))
        .get("exercises")
        .to_list()[0]
        .clone();
    assert_eq!(text_of(&squat, "pl"), "Przysiad ze sztangą");
    assert_eq!(text_of(&squat, "en"), "Back squat");
    assert_eq!(squat.get("primary").to_string_list(), vec!["quadriceps"]);
    assert_eq!(text_of(&squat, "muscles"), "czworogłowe uda");
    assert_eq!(text_of(&squat, "equipmentName"), "sztanga");
    assert_eq!(text_of(&squat, "source"), "Barbell_Squat");
    assert!(squat.get("instructions").to_list().len() >= 3);
    assert_eq!(
        search(&nb, params([("id", vtext("nie-ma"))]))
            .get("unknown")
            .to_qstring(),
        "id"
    );
}

/// Polish instructions (`exercise-instructions-pl.json`): at least 120 common exercises, each an
/// exercise of the catalog with an English description, step for step — a step of one is a step
/// of the other — written in Polish (diacritics), none left empty.
#[test]
fn polish_instructions_match_the_english() {
    // (Files, read when asked for: resolved_data() is what brulion.data() gives.)
    let data = builtin_extension(ID).data;
    let polish = resolved_data(&data["instructions-pl"]).to_map();
    let english = resolved_data(&data["instructions"]).to_map();
    let catalog = resolved_data(&data["exercises"]).to_map();
    let ids: BTreeSet<String> = catalog
        .get("exercises")
        .map(|e| e.to_list())
        .unwrap_or_default()
        .iter()
        .map(|e| e.get("id").to_qstring())
        .collect();
    // Every exercise with English instructions has them in Polish too.
    for key in english.keys() {
        assert!(polish.contains_key(key), "{key}");
    }
    // Metric units only: no inches, feet, pounds, miles or yards.
    let imperial = regex::Regex::new(
        r"[0-9](?-u:\s)*(?:cal[ei]?|stóp|stopy|funt(?:y|ów)?|mil[ei]?|jard(?:y|ów)?)(?-u:\b)",
    )
    .unwrap();
    let diacritics = regex::Regex::new("[ąćęłńóśźż]").unwrap();
    let mut with_diacritics = 0;
    for (id, value) in &polish {
        assert!(ids.contains(id), "{id}");
        let steps = value.to_list();
        assert!(english.contains_key(id), "{id}");
        assert_ne!(steps.len(), 0, "{id}");
        let original = english[id].to_list();
        assert_eq!(steps.len(), original.len(), "{id}");
        for (step, orig) in steps.iter().zip(&original) {
            let text = step.to_qstring();
            assert!(
                text.chars().count() >= 5 && text == text.trim(),
                "{id}: {text}"
            );
            assert_ne!(text, orig.to_qstring(), "{id}");
            assert!(!imperial.is_match(&text), "{id}: {text}");
        }
        if diacritics.is_match(&steps[0].to_qstring()) {
            with_diacritics += 1;
        }
    }
    assert!(with_diacritics >= polish.len() * 9 / 10);
}

/// The exercise view and the page made from the catalog show the Polish instructions to a Polish
/// reader (every exercise has them: `polish_instructions_match_the_english`) and the English to
/// an English one.
#[test]
fn polish_instructions_are_shown() {
    let data = builtin_extension(ID).data;
    let polish = resolved_data(&data["instructions-pl"]).to_map();
    let english = resolved_data(&data["instructions"]).to_map();
    let first = |steps: &VariantMap, id: &str| steps[id].to_list()[0].to_qstring();
    let left30 = |text: String| text.chars().take(30).collect::<String>();
    let note_english = "po angielsku";

    let nb = open_pl(SAMPLE_NOTES);
    let shown =
        |nb: &Nb, id: &str| json_text(&render(nb, "exercise", &params([("id", vtext(id))])));
    // Brulion's own exercise and one of free-exercise-db's
    for id in ["back-squat", "zottman-curl"] {
        let view = shown(&nb, id);
        assert!(view.contains(&left30(first(&polish, id))), "{id}");
        assert!(
            !view.contains(&left30(first(&english, id))) && !view.contains(note_english),
            "{id}"
        );
    }
    // the page: the Polish steps
    let mut r = act_in(
        &nb,
        "exercise",
        "createPage",
        &params([("id", vtext("back-squat"))]),
    );
    assert!(r.ok(), "{}", r.error);
    let mut page = nb.file(&nb.host.borrow().path_of("Przysiad ze sztangą"));
    assert!(page.contains(&format!(
        "## Wykonanie\n\n1. {}\n",
        first(&polish, "back-squat")
    )));
    r = act_in(
        &nb,
        "exercise",
        "createPage",
        &params([("id", vtext("zottman-curl"))]),
    );
    assert!(r.ok(), "{}", r.error);
    page = nb.file(&nb.host.borrow().path_of("Uginanie Zottmana"));
    assert!(page.contains(&format!(
        "## Wykonanie\n\n1. {}\n",
        first(&polish, "zottman-curl")
    )));
    assert!(!page.contains(note_english));

    // an English reader: the English steps
    let nb = open(SAMPLE_NOTES, "en");
    assert!(shown(&nb, "back-squat").contains(&left30(first(&english, "back-squat"))));
    assert!(!shown(&nb, "back-squat").contains(&left30(first(&polish, "back-squat"))));
}

#[test]
fn catalog_search_rows() {
    struct Row {
        name: &'static str,
        args: VariantMap,
        first: &'static str,
        at_least: usize,
    }
    let q = |query: &str| params([("query", vtext(query))]);
    let rows = vec![
        // a name people write: Brulion's own exercise first
        Row {
            name: "przysiad",
            args: q("przysiad"),
            first: "back-squat",
            at_least: 10,
        },
        Row {
            name: "case and diacritics",
            args: q("WYCISKANIE LEZAC"),
            first: "bench-press",
            at_least: 1,
        },
        Row {
            name: "english name",
            args: q("bench press"),
            first: "bench-press",
            at_least: 5,
        },
        Row {
            name: "words in any order",
            args: q("skośnej hantli"),
            first: "incline-dumbbell-press",
            at_least: 2,
        },
        Row {
            name: "polish alias",
            args: q("allahy"),
            first: "cable-crunch",
            at_least: 1,
        },
        Row {
            name: "translated upstream",
            args: q("orbitrek"),
            first: "elliptical-trainer",
            at_least: 1,
        },
        // a name starting with the words first: the untranslated "Zottman Preacher Curl" before
        // "Uginanie Zottmana" (Zottman Curl) in a Polish interface
        Row {
            name: "english only",
            args: q("zottman"),
            first: "zottman-preacher-curl",
            at_least: 2,
        },
        Row {
            name: "translated, by its english name",
            args: q("zottman curl"),
            first: "zottman-curl",
            at_least: 1,
        },
        Row {
            name: "nothing",
            args: q("zażółć gęślą jaźń"),
            first: "",
            at_least: 0,
        },
        // Brulion's own first, by name: "Rozpiętki z hantlami"
        Row {
            name: "muscle by Polish name, equipment",
            args: params([
                ("muscle", vtext("Klatka piersiowa")),
                ("equipment", vtext("hantle")),
            ]),
            first: "dumbbell-fly",
            at_least: 10,
        },
        Row {
            name: "muscle by id, query",
            args: params([("muscle", vtext("lats")), ("query", vtext("podciąganie"))]),
            first: "pull-up",
            at_least: 3,
        },
        // "Odwrotne rozpiętki"
        Row {
            name: "muscle by synonym",
            args: params([("muscle", vtext("przednie aktony barków"))]),
            first: "rear-delt-fly",
            at_least: 30,
        },
        Row {
            name: "kind",
            args: params([("category", vtext("rozciąganie"))]),
            first: "",
            at_least: 100,
        },
    ];
    let nb = open_pl(&[]);
    for Row {
        name,
        mut args,
        first,
        at_least,
    } in rows
    {
        args.insert("limit".into(), Variant::Int(2000));
        let found = search(&nb, args.clone());
        assert!(
            !found.to_map().contains_key("error"),
            "{name}: {}",
            text_of(&found, "error")
        );
        let list = ids(&found);
        assert!(list.len() >= at_least, "{name}: {}", list.join(", "));
        assert_eq!(found.get("total").to_i64() as usize, list.len(), "{name}");
        if !first.is_empty() {
            assert_eq!(list[0], first, "{name}");
        }
        // every one passes the filters
        for e in found.get("exercises").to_list() {
            if args.get("muscle").map(|m| m.to_qstring()) == Some("lats".into()) {
                assert!(
                    e.get("primary")
                        .to_string_list()
                        .contains(&"lats".to_string()),
                    "{name}"
                );
            }
            if args.contains_key("equipment") {
                assert_eq!(text_of(&e, "equipment"), "dumbbell", "{name}");
            }
            if args.contains_key("category") {
                assert_eq!(text_of(&e, "category"), "stretching", "{name}");
            }
        }
    }
}

#[test]
fn catalog_search_refuses_what_it_does_not_know() {
    let nb = open_pl(&[]);
    let unknown = |key: &str, value: &str| {
        search(&nb, params([(key, vtext(value))]))
            .get("unknown")
            .to_qstring()
    };
    assert_eq!(unknown("muscle", "skrzydła"), "muscle");
    assert_eq!(unknown("equipment", "lina okrętowa"), "equipment");
    assert_eq!(unknown("category", "szachy"), "category");
    // the limit
    assert_eq!(
        search(
            &nb,
            params([("query", vtext("curl")), ("limit", Variant::Int(3))])
        )
        .get("exercises")
        .to_list()
        .len(),
        3
    );
    // hostile queries end, without matches
    assert_eq!(
        search(&nb, params([("query", vtext("a".repeat(20000)))]))
            .get("total")
            .to_i64(),
        0
    );
    assert_eq!(
        search(&nb, params([("query", vtext("%d+.*[]("))]))
            .get("total")
            .to_i64(),
        0
    );
}

#[test]
fn picker_and_exercise_views() {
    let nb = open_pl(SAMPLE_NOTES);
    let none = VariantMap::new();
    // the picker: a search narrows, a filter too; "+ today" adds the exercise to today's
    // workout (a new one: there is none today)
    let mut view = render(&nb, "catalog", &none);
    assert!(json_text(&view).contains("879 ćwiczeń"));
    assert!(
        act_in(
            &nb,
            "catalog",
            "search",
            &params([("value", vtext("wiosłowanie"))])
        )
        .ok()
    );
    assert!(
        act_in(
            &nb,
            "catalog",
            "filter",
            &params([("key", vtext("equipment")), ("value", vtext("barbell"))])
        )
        .ok()
    );
    view = render(&nb, "catalog", &none);
    let shown = json_text(&view);
    assert!(
        shown.contains("Wiosłowanie sztangą"),
        "{}",
        shown.chars().take(3000).collect::<String>()
    );
    assert!(!shown.contains("Wiosłowanie hantlem"));
    let mut r = act_in(
        &nb,
        "catalog",
        "addToToday",
        &params([("id", vtext("barbell-row"))]),
    );
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        text_of(&r.value, "message"),
        "„Wiosłowanie sztangą” w dzisiejszym treningu"
    );
    assert_eq!(
        nb.file("journals/2026-11-11.md"),
        "- Trening #trening\n  - [ ] [[Wiosłowanie sztangą]] 3×10\n"
    );
    // a second one goes under the same workout; cardio gets a time
    r = act_in(
        &nb,
        "catalog",
        "addToToday",
        &params([("id", vtext("running"))]),
    );
    assert!(r.ok());
    assert_eq!(
        nb.file("journals/2026-11-11.md"),
        "- Trening #trening\n  - [ ] [[Wiosłowanie sztangą]] 3×10\n  - [ ] [[Bieg]] 20 min\n"
    );
    assert!(act_in(&nb, "catalog", "clear", &VariantMap::new()).ok());
    // the exercise: its muscles, its page made from the catalog, its instructions
    let rdl = params([("id", vtext("romanian-deadlift"))]);
    let exercise = json_text(&render(&nb, "exercise", &rdl));
    assert!(
        exercise.contains("Martwy ciąg rumuński")
            && exercise.contains("Mięśnie główne: dwugłowe uda")
    );
    assert!(exercise.contains("Utwórz stronę ćwiczenia"));
    r = act_in(&nb, "exercise", "createPage", &rdl);
    assert_eq!(
        text_of(&r.value, "message"),
        "Utworzono stronę „Martwy ciąg rumuński”"
    );
    let page = nb.host.borrow().path_of("Martwy ciąg rumuński");
    assert!(nb.file(&page).starts_with("katalog:: romanian-deadlift\n"));
    assert!(!json_text(&render(&nb, "exercise", &rdl)).contains("Utwórz stronę ćwiczenia"));
    assert_eq!(
        render(&nb, "exercise", &params([("id", vtext("nie-ma"))]))
            .get("type")
            .to_qstring(),
        "column"
    );
}

/// The exercise view shows free-exercise-db's two pictures (start, finish) under the facts, at
/// the pinned commit's address; an exercise upstream has none of and one of Brulion's own without
/// an upstream exercise show none.
#[test]
fn exercise_pictures() {
    let nb = open_pl(&[]);
    let pictures_of = |id: &str| {
        for child in render(&nb, "exercise", &params([("id", vtext(id))]))
            .get("children")
            .to_list()
        {
            if child.get("type").to_qstring() == "pictures" {
                return child;
            }
        }
        Variant::Null
    };
    let squat = pictures_of("back-squat");
    assert_eq!(text_of(&squat, "label"), "Zdjęcia z free-exercise-db");
    let items = squat.get("items").to_list();
    assert_eq!(items.len(), 2);
    let base = "https://raw.githubusercontent.com/yuhonas/free-exercise-db/f00c92c7dcf1216a928a52c3706c7ce8e2f71ed5/exercises/";
    assert_eq!(
        text_of(&items[0], "src"),
        format!("{base}Barbell_Squat/0.jpg")
    );
    assert_eq!(
        text_of(&items[1], "src"),
        format!("{base}Barbell_Squat/1.jpg")
    );
    assert_eq!(text_of(&items[0], "caption"), "Początek ruchu");
    assert_eq!(text_of(&items[1], "caption"), "Koniec ruchu");
    assert_eq!(
        text_of(&items[1], "alt"),
        "Przysiad ze sztangą: Koniec ruchu"
    );
    // the pictures come before the buttons, after the facts
    let children = render(&nb, "exercise", &params([("id", vtext("back-squat"))]))
        .get("children")
        .to_list();
    let position = |kind: &str| {
        children
            .iter()
            .position(|c| c.get("type").to_qstring() == kind)
    };
    let (pictures, row) = (position("pictures").unwrap(), position("row").unwrap());
    assert!(pictures > 0 && pictures < row);
    // an upstream exercise of the rest of the catalog: its own id
    assert_eq!(
        text_of(
            &pictures_of("alternate-heel-touchers")
                .get("items")
                .to_list()[0],
            "src"
        ),
        format!("{base}Alternate_Heel_Touchers/0.jpg")
    );
    // none upstream; none of Brulion's own without an upstream exercise (running)
    assert!(pictures_of("kettlebell-halo").to_map().is_empty());
    assert!(pictures_of("running").to_map().is_empty());
    assert!(
        !render(&nb, "exercise", &params([("id", vtext("kettlebell-halo"))]))
            .to_map()
            .is_empty()
    );
}

/// The volume of every muscle and week with Polish names: the catalog's muscles of "Przysiad",
/// "Wyciskanie leżąc", "Podciąganie" (with the body weight of the log), a page's own muscles,
/// secondary muscles at half, planned and cancelled sets left out, pounds as kilograms.
#[test]
fn weekly_volume() {
    let nb = open_pl(&[
        (
            "journals/2026-11-02.md",
            "- Trening A #trening\n  - [x] [[Przysiad]] 100 kg 5×5\n  - [x] [[Wyciskanie leżąc]] 80 kg 3×5\n  - [x] [[Podciąganie]] MC × 10, 8\n  - [ ] [[Martwy ciąg]] 140 kg 1×5\n  - [-] [[Wiosłowanie sztangą]] 60 kg 3×5\n- 80 kg #waga\n",
        ),
        (
            "journals/2026-11-09.md",
            "- Trening B #trening\n  - [x] [[Moje ćwiczenie]] 20 kg 3×10\n  - [x] [[Deska]] 3×60 s\n  - [x] [[Wykroki]] 225 lb 2×10\n  - [x] Rzut oszczepem 10 kg 3×5\n  - [x] [[Stare ćwiczenie]] 50 kg 2×10\n",
        ),
        (
            "Moje ćwiczenie.md",
            "miesnie:: Klatka, przednie aktony barków\nmiesnie-pomocnicze:: triceps\n",
        ),
        // a page the catalog wrote before 0.24: "mięśnie::" is no property (keys are ASCII)
        (
            "Stare ćwiczenie.md",
            "kategoria:: nogi\nmięśnie:: łydki\nsprzęt:: maszyna\n",
        ),
    ]);
    let ctx = || {
        params([
            ("page", vtext("")),
            ("args", vmap([("weeks", Variant::Int(2))])),
        ])
    };
    let r = command(&nb, "volume-report", &ctx());
    assert!(r.ok(), "{}", r.error);
    let report = r.value;
    assert_eq!(text_of(&report, "unit"), "kg");
    assert_eq!(
        report.get("weeks").to_string_list(),
        vec!["2026-11-02", "2026-11-09"]
    );
    let totals = report.get("totals").to_list();
    assert!(approx(totals[0].to_f64(), 5140.0)); // 2500 + 1200 + 80 kg × 18
    assert!(approx(totals[1].to_f64(), 3791.2)); // 600 + 0 + 225 lb × 20 + 150 + 1000
    assert!(approx(report.get("sets").to_list()[0].to_f64(), 10.0));
    assert_eq!(
        report.get("unassigned").to_string_list(),
        vec!["Rzut oszczepem"]
    );
    let muscles: BTreeMap<String, Variant> = report
        .get("muscles")
        .to_list()
        .into_iter()
        .map(|m| (m.get("id").to_qstring(), m))
        .collect();
    let volume = |id: &str, week: usize| {
        muscles.get(id).map_or(0.0, |m| {
            m.get("volume")
                .to_list()
                .get(week)
                .map_or(0.0, |v| v.to_f64())
        })
    };
    let sets = |id: &str, week: usize| {
        muscles.get(id).map_or(0.0, |m| {
            m.get("sets")
                .to_list()
                .get(week)
                .map_or(0.0, |v| v.to_f64())
        })
    };
    assert!(approx(volume("quadriceps", 0), 2500.0));
    assert!(approx(sets("quadriceps", 0), 5.0));
    assert!(approx(volume("glutes", 0), 1250.0)); // the squat's secondary: half
    assert!(approx(sets("glutes", 0), 2.5));
    assert!(approx(volume("chest", 0), 1200.0));
    assert!(approx(volume("triceps", 0), 600.0));
    assert!(approx(volume("lats", 0), 1440.0)); // bodyweight: 80 kg of the log × 18
    assert!(approx(volume("biceps", 0), 720.0));
    assert!(approx(volume("hamstrings", 0), 1250.0)); // the squat's; the deadlift was only planned
    // the second week: the page's own muscles ("Klatka" = chest, front delts = shoulders)
    assert!(approx(volume("chest", 1), 600.0));
    assert!(approx(volume("shoulders", 1), 600.0));
    assert!(approx(volume("triceps", 1), 300.0));
    assert!(approx(sets("triceps", 1), 1.5));
    assert!(approx(volume("abdominals", 1), 0.0)); // a plank: sets, no volume
    assert!(approx(sets("abdominals", 1), 3.0));
    assert!(approx(volume("quadriceps", 1), 2041.2)); // 225 lb × 20
    assert!(approx(volume("calves", 1), 1000.0 + 2041.2 / 2.0)); // the old page's "mięśnie:: łydki", the lunge's half
    assert!(approx(
        muscles["quadriceps"].get("current").to_f64(),
        2041.2
    ));
    assert!(approx(
        muscles["quadriceps"].get("average").to_f64(),
        2500.0
    ));
    assert_eq!(text_of(&muscles["quadriceps"], "name"), "czworogłowe uda");
    // the busiest first
    assert_eq!(
        text_of(&report.get("muscles").to_list()[0], "id"),
        "quadriceps"
    );

    // In pounds: the same numbers in the setting's unit.
    assert!(
        nb.engine
            .evaluate(ID, "brulion.setSetting(\"unit\", \"lb\")", "test")
            .ok()
    );
    let pounds = command(&nb, "volume-report", &ctx()).value;
    assert_eq!(text_of(&pounds, "unit"), "lb");
    assert!(approx(pounds.get("totals").to_list()[0].to_f64(), 11331.8)); // 5140 kg

    // The view: this week against the average, the heat map of every muscle, the table.
    assert!(
        nb.engine
            .evaluate(ID, "brulion.setSetting(\"unit\", \"kg\")", "test")
            .ok()
    );
    let view = render(&nb, "volume", &params([("weeks", vtext("2"))]));
    let mut heat = Variant::Null;
    for c in view.get("children").to_list() {
        if c.get("type").to_qstring() == "heatmap" {
            heat = c;
        }
    }
    assert_eq!(heat.get("columns").to_string_list(), vec!["2.11", "9.11"]);
    let first = heat.get("rows").to_list()[0].clone();
    assert_eq!(text_of(&first, "label"), "czworogłowe uda");
    assert_eq!(text_of(&first, "note"), "2041 kg");
    assert_eq!(
        first.get("texts").to_list()[0].to_qstring(),
        "czworogłowe uda, tydzień od 2.11: 2500 kg, 5 serii"
    );
    let all = json_text(&view);
    assert!(all.contains("Bez przypisanych mięśni: Rzut oszczepem"));
    assert!(all.contains("3 serie")); // the plank's abs: sets, without volume
}

#[test]
fn volume_of_no_workouts() {
    let nb = open_pl(&[("Notatka.md", "- nic\n")]);
    let report = command(
        &nb,
        "volume-report",
        &params([
            ("page", vtext("")),
            ("args", vmap([("weeks", Variant::Int(500))])),
        ]),
    )
    .value;
    assert_eq!(report.get("weeks").to_list().len(), 104); // clamped
    assert!(report.get("muscles").to_list().is_empty());
    let view = json_text(&render(&nb, "volume", &VariantMap::new()));
    assert!(view.contains("Brak treningów w tym okresie"));
}

/// The weigh-ins: what is read from a line (any order, comma or point, kg or lb, body fat,
/// notes), what is not a weigh-in.
#[test]
fn weigh_ins() {
    // (name, line, weight, unit ("": no weigh-in), fat (-1: none), notes)
    let mut rows: Vec<(&str, String, f64, &str, f64, String)> = vec![
        (
            "plain",
            "- 82,5 kg #waga".into(),
            82.5,
            "kg",
            -1.0,
            "".into(),
        ),
        (
            "all of it",
            "- 82,5 kg 18 % rano #waga".into(),
            82.5,
            "kg",
            18.0,
            "rano".into(),
        ),
        (
            "glued, point",
            "- Waga: 82.5kg 18,5% po treningu #Waga".into(),
            82.5,
            "kg",
            18.5,
            "Waga: po treningu".into(),
        ),
        (
            "pounds, english tag",
            "- 181 lb #weight".into(),
            181.0,
            "lb",
            -1.0,
            "".into(),
        ),
        (
            "lbs",
            "- 181 lbs morning #weight".into(),
            181.0,
            "lb",
            -1.0,
            "morning".into(),
        ),
        (
            "no unit: the setting's",
            "- #waga 80".into(),
            80.0,
            "kg",
            -1.0,
            "".into(),
        ),
        (
            "fat first",
            "- 20 % 79 kg #waga".into(),
            79.0,
            "kg",
            20.0,
            "".into(),
        ),
        (
            "a done task, its date",
            "- [x] 79,9 kg #waga ✅ 2026-11-02".into(),
            79.9,
            "kg",
            -1.0,
            "".into(),
        ),
        (
            "other tags stay notes",
            "- 80 kg #waga #zdrowie".into(),
            80.0,
            "kg",
            -1.0,
            "#zdrowie".into(),
        ),
        ("fat only", "- 18 % #waga".into(), 0.0, "", -1.0, "".into()),
        (
            "no number",
            "- waga bez liczby #waga".into(),
            0.0,
            "",
            -1.0,
            "".into(),
        ),
        ("zero", "- 0 kg #waga".into(), 0.0, "", -1.0, "".into()),
        (
            "hostile digits",
            format!("- {} kg #waga", "1".repeat(100000)),
            0.0,
            "",
            -1.0,
            "".into(),
        ),
        (
            "hostile percents",
            format!("- 80 kg {}#waga", "5 % ".repeat(300)),
            80.0,
            "kg",
            5.0,
            "%".into(),
        ),
    ];
    for (name, line, weight, unit, fat, notes) in rows.drain(..) {
        let text = format!("{line}\n");
        let nb = open_pl(&[("journals/2026-11-02.md", text.as_str())]);
        let clock = Instant::now();
        let ctx = params([
            ("page", vtext("")),
            ("args", Variant::Map(VariantMap::new())),
        ]);
        let r = command(&nb, "weights", &ctx);
        assert!(r.ok(), "{name}: {}", r.error);
        assert!(clock.elapsed().as_millis() < WORK_MS, "{name}");
        let entries = r.value.get("entries").to_list();
        if unit.is_empty() {
            assert!(entries.is_empty(), "{name}");
            continue;
        }
        assert_eq!(entries.len(), 1, "{name}");
        let e = &entries[0];
        assert!(approx(e.get("weight").to_f64(), weight), "{name}");
        assert_eq!(text_of(e, "unit"), unit, "{name}");
        assert_eq!(text_of(e, "date"), "2026-11-02", "{name}");
        if fat < 0.0 {
            assert!(!e.to_map().contains_key("fat"), "{name}");
        } else {
            assert!(approx(e.get("fat").to_f64(), fat), "{name}");
        }
        if !notes.starts_with('%') {
            assert_eq!(text_of(e, "notes"), notes, "{name}");
        }
        let kg = if unit == "lb" {
            (weight * 0.45359237 * 100.0).round() / 100.0
        } else {
            weight
        };
        assert!(approx(e.get("kg").to_f64(), kg), "{name}");
    }
}

/// Writing weigh-ins: the line in Brulion's spelling at the end of the day's note, every other
/// byte kept (CRLF line endings, no final line break, other blocks); the trend; the view's quick
/// entry, Undo and removal.
#[test]
fn weigh_ins_written_byte_for_byte() {
    let before = "- Śniadanie: owsianka\r\n- [ ] Zadzwonić do Łukasza\r\n- 80 kg #waga";
    let nb = open_pl(&[
        ("journals/2026-11-11.md", before),
        ("journals/2026-11-04.md", "- 81 kg 20 % #waga\n"),
    ]);
    let weight_args = |args: Variant| params([("page", vtext("")), ("args", args)]);
    let mut r = command(
        &nb,
        "weight",
        &weight_args(vmap([("text", vtext("82,5 kg 18 % rano"))])),
    );
    assert!(r.ok(), "{}", r.error);
    assert_eq!(text_of(&r.value, "line"), "82,5 kg 18 % rano #waga");
    assert_eq!(
        nb.file("journals/2026-11-11.md"),
        format!("{before}\r\n- 82,5 kg 18 % rano #waga\r\n")
    );
    // with the parts as arguments, another day, pounds
    r = command(
        &nb,
        "weight",
        &weight_args(vmap([
            ("weight", Variant::Int(181)),
            ("unit", vtext("lb")),
            ("date", vtext("2026-11-10")),
            ("notes", vtext("po urlopie")),
        ])),
    );
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        nb.file("journals/2026-11-10.md"),
        "- 181 lb po urlopie #waga\n"
    );
    // nonsense is refused, nothing written
    r = command(&nb, "weight", &weight_args(vmap([("text", vtext("dużo"))])));
    assert_eq!(text_of(&r.value, "tone"), "warning");
    r = command(
        &nb,
        "weight",
        &weight_args(vmap([
            ("weight", Variant::Int(80)),
            ("date", vtext("2026-02-30")),
        ])),
    );
    assert_eq!(text_of(&r.value, "tone"), "error");
    assert!(nb.host.borrow().path_of("2026-02-30").is_empty());

    // the log: a day's last weigh-in counts, the trend smoothed 10 % a day
    let log = command(
        &nb,
        "weights",
        &weight_args(Variant::Map(VariantMap::new())),
    )
    .value;
    assert_eq!(log.get("entries").to_list().len(), 4);
    assert!(approx(log.get("latest").to_f64(), 82.5));
    assert_eq!(text_of(&log, "latestDate"), "2026-11-11");
    // 81 → 82,1 (6 days: 1 − 0,9⁶ of the way) → 82,5 (1 day: 10 %)
    let t1 = 81.0 + (1.0 - 0.9f64.powi(6)) * (181.0 * 0.45359237 - 81.0);
    let t2 = t1 + 0.1 * (82.5 - t1);
    assert!(approx(
        log.get("trend").to_f64(),
        (t2 * 100.0).round() / 100.0
    ));
    assert!(approx(log.get("fat").to_f64(), 18.0));
    assert!(log.to_map().contains_key("change7"));

    // the view: its field writes today's weigh-in, Undo takes it back, a menu removes one
    let today = nb.file("journals/2026-11-11.md");
    r = act_in(&nb, "weight", "add", &params([("value", vtext("82,4"))]));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        nb.file("journals/2026-11-11.md"),
        format!("{today}- 82,4 kg #waga\r\n")
    );
    let undo = r.value.get("button");
    assert_eq!(text_of(&undo, "label"), "Cofnij");
    assert!(act_in(&nb, "weight", "remove", &undo.get("args").to_map()).ok());
    assert_eq!(nb.file("journals/2026-11-11.md"), today);
    r = act_in(&nb, "weight", "add", &params([("value", vtext("nic"))]));
    assert_eq!(text_of(&r.value, "tone"), "warning");
    assert_eq!(nb.file("journals/2026-11-11.md"), today);
    let shown = json_text(&render(&nb, "weight", &VariantMap::new()));
    assert!(
        shown.contains("82,5 kg") && shown.contains("Trend") && shown.contains("Tkanka tłuszczowa")
    );
    // the macro {{ext:silownia/waga}}: the latest weigh-in and the trend
    let macro_result = nb.engine.run_macro(
        ID,
        "waga",
        &params([("args", Variant::List(Vec::new()))]),
        60000,
    );
    assert!(macro_result.ok(), "{}", macro_result.error);
    let value = json_text(&macro_result.value);
    assert!(
        value.contains("82,5 kg") && value.contains("trend") && value.contains("2026-11-11"),
        "{value}"
    );
}

#[test]
fn english_notes() {
    let nb = open(
        &[
            (
                "Workout A.md",
                "tags:: workout-plan\n\n- [[Squat]] 3×5\n- [[Pull-up]] BW 3×8\n",
            ),
            (
                "journals/2026-11-09.md",
                "- Workout A #workout\n  - [x] [[Squat]] 100 kg 3×5\n  - [x] [[Pull-up]] BW × 8, 8, 8\n",
            ),
        ],
        "en",
    );
    command(&nb, "start", &VariantMap::new());
    let r = nb.engine.resume(&vtext("Workout A"));
    assert_eq!(
        r.value.to_qstring(),
        "Workout “Workout A” added to today's note"
    );
    assert_eq!(
        nb.file("journals/2026-11-11.md").trim(),
        "- Workout A #workout\n  plan:: [[Workout A]]\n  - [ ] [[Squat]] 102.5 kg 3×5\n  - [ ] [[Pull-up]] BW 3×8"
    );
    let row = card_of(&render(&nb, "today", &VariantMap::new()), "Squat");
    assert_eq!(text_of(&control(&row, "button", 1), "label"), "+ set");
}

/// A German interface over a German notebook: the interface's words German, the words written
/// into notes (tags, properties) English.
#[test]
fn german_interface() {
    let nb = open(
        &[
            ("Workout A.md", "tags:: workout-plan\n\n- [[Squat]] 3×5\n"),
            (
                "journals/2026-11-09.md",
                "- Workout A #workout\n  - [x] [[Squat]] 100 kg 3×5\n",
            ),
        ],
        "de",
    );
    command(&nb, "start", &VariantMap::new());
    let r = nb.engine.resume(&vtext("Workout A"));
    assert_eq!(
        r.value.to_qstring(),
        "Training „Workout A“ zur heutigen Notiz hinzugefügt"
    );
    let today = nb.file("journals/2026-11-11.md");
    assert!(
        today.starts_with("- Workout A #workout\n  plan:: [[Workout A]]\n  - [ ] [[Squat]] "),
        "{today}"
    );
    let row = card_of(&render(&nb, "today", &VariantMap::new()), "Squat");
    assert_eq!(text_of(&control(&row, "button", 1), "label"), "+ Satz");
    assert!(
        command(&nb, "tidy", &ctx_at(&nb, "journals/2026-11-11.md", 9))
            .value
            .to_qstring()
            .starts_with("Setz den Cursor")
    );
    let volume = json_text(&render(&nb, "volume", &VariantMap::new()));
    assert!(
        volume.contains("Wochenvolumen"),
        "{}",
        volume.chars().take(400).collect::<String>()
    );
}

#[test]
fn hostile_lines() {
    let mut big = String::from("- Trening #trening\n");
    big.push_str(&format!("  - [[X]] {}\n", "1".repeat(100000)));
    big.push_str(&format!("  - [[X]] {}\n", "@".repeat(50000)));
    big.push_str(&format!("  - [[X]] {}\n", "5x5 ".repeat(20000)));
    big.push_str("  - [[X]] 999999999999x5\n");
    big.push_str(&format!("  - [[X]] {}\n", "mc+".repeat(20000)));
    big.push_str("  - [[Y]] 100 kg 5×5\n");
    let nb = open_pl(&[("journals/2026-11-11.md", big.as_str())]);
    // Within the app's time limit of work (a wall clock here: five times the C++'s bound).
    let clock = Instant::now();
    let view = render(&nb, "today", &VariantMap::new());
    assert!(!view.to_map().is_empty());
    assert!(!card_of(&view, "Y").to_map().is_empty());
    // the capped line: 100 sets at most
    assert!(!card_of(&view, "X").to_map().is_empty());
    assert_eq!(
        render(&nb, "progress", &VariantMap::new())
            .get("type")
            .to_qstring(),
        "column"
    );
    assert!(
        clock.elapsed().as_millis() < WORK_MS,
        "{}",
        clock.elapsed().as_millis()
    );
}

#[test]
fn two_years_of_workouts() {
    let mut notes: Vec<(String, String)> = Vec::new();
    for i in 1..=400i64 {
        let day = date(2024, 11, 1)
            .checked_add(Span::new().days(i * 18 / 10))
            .unwrap();
        notes.push((
            format!("journals/{day}.md"),
            format!(
                "- Trening A #trening\n  - [x] [[Przysiad]] {} kg 3×5\n  - [x] [[Wyciskanie leżąc]] {} kg × 5, 5, 4\n  - [x] [[Podciąganie]] MC × 8, 7, 6\n  - [x] [[Plank]] 3×60 s\n",
                60 + i / 4,
                40 + i / 8
            ),
        ));
    }
    let files: Vec<(&str, &str)> = notes
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();
    let nb = open_pl(&files);
    let clock = Instant::now();
    render(&nb, "progress", &params([("exercise", vtext("Przysiad"))]));
    let one = clock.elapsed().as_millis();
    let clock = Instant::now();
    let list = render(&nb, "progress", &VariantMap::new());
    let all = clock.elapsed().as_millis();
    eprintln!(
        "progress of one exercise over 400 workouts: {one} ms; the list of exercises: {all} ms"
    );
    assert_eq!(list.get("children").to_list().len(), 4);
    assert!(one < 1500 * 5 && all < 1500 * 5);
}
