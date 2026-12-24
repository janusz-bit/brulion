//! The menu item "Log workout set" of the Gym (`extensions_m9b::builtin_contributions`): it asks
//! which of the notebook's own exercises, then the set, and `gym::log_gym_set` writes it. The
//! plugin's own command, `add-set`, repeats the last set of a workout's block, which this item is
//! not given.

use brulion_text::fold_key;
use serde_json::{Map, Value as JsonValue, json};

use crate::gym::{OwnExercise, exercise_name, format_num, round2};
use crate::protocol::{GymLogSetParams, GymSetDto, GymUnit, RpcError, UiLanguage};

/// What the item does next with the answers it has.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Step {
    /// It asks this question (as a command's: `ext_command::question_dto`).
    Ask(JsonValue),
    /// It has all it needs: this is the set to write.
    Log(GymLogSetParams),
}

fn say(lang: UiLanguage, pl: &str, en: &str, de: &str) -> String {
    match lang {
        UiLanguage::Pl => pl,
        UiLanguage::En => en,
        UiLanguage::De => de,
    }
    .to_owned()
}

/// A number of the set's form. Its bounds hold for the dialog's buttons and for what comes back.
struct Number {
    key: &'static str,
    /// In Polish, English and German.
    label: [&'static str; 3],
    min: f64,
    max: f64,
    whole: bool,
}

const WEIGHT: Number = Number {
    key: "weight",
    label: ["Ciężar", "Weight", "Gewicht"],
    min: 0.0,
    max: 1000.0,
    whole: false,
};
/// What is added to the body's own weight; a negative one is help.
const ADDED: Number = Number {
    key: "added",
    label: ["Dodatkowy ciężar", "Added weight", "Zusatzgewicht"],
    min: -500.0,
    max: 500.0,
    whole: false,
};
const REPS: Number = Number {
    key: "reps",
    label: ["Powtórzenia", "Reps", "Wiederholungen"],
    min: 1.0,
    max: 1000.0,
    whole: true,
};
const HOLD: Number = Number {
    key: "hold",
    label: ["Czas", "Time", "Zeit"],
    min: 1.0,
    max: 86_400.0,
    whole: true,
};
const DISTANCE: Number = Number {
    key: "distance",
    label: ["Dystans", "Distance", "Distanz"],
    min: 0.1,
    max: 1000.0,
    whole: false,
};
const MINUTES: Number = Number {
    key: "minutes",
    label: ["Minuty", "Minutes", "Minuten"],
    min: 0.0,
    max: 1440.0,
    whole: true,
};
const SECONDS: Number = Number {
    key: "seconds",
    label: ["Sekundy", "Seconds", "Sekunden"],
    min: 0.0,
    max: 59.0,
    whole: true,
};

impl Number {
    fn label(&self, lang: UiLanguage) -> &'static str {
        match lang {
            UiLanguage::Pl => self.label[0],
            UiLanguage::En => self.label[1],
            UiLanguage::De => self.label[2],
        }
    }

    fn field(&self, value: f64, step: f64, unit: &str, lang: UiLanguage) -> JsonValue {
        json!({
            "kind": "number",
            "key": self.key,
            "label": self.label(lang),
            "value": value,
            "step": step,
            "min": self.min,
            "max": self.max,
            "unit": unit,
        })
    }

    fn read(&self, values: &Map<String, JsonValue>, lang: UiLanguage) -> Result<f64, RpcError> {
        values
            .get(self.key)
            .and_then(JsonValue::as_f64)
            .filter(|v| (self.min..=self.max).contains(v) && (!self.whole || v.fract() == 0.0))
            .ok_or_else(|| {
                let label = self.label(lang);
                let (min, max) = (format_num(self.min, lang), format_num(self.max, lang));
                RpcError::invalid_params(match (self.whole, lang) {
                    (true, UiLanguage::Pl) => {
                        format!("„{label}” to liczba całkowita od {min} do {max}. Nic nie zapisano.")
                    }
                    (true, UiLanguage::En) => {
                        format!(
                            "“{label}” is a whole number from {min} to {max}. Nothing was saved."
                        )
                    }
                    (true, UiLanguage::De) => format!(
                        "„{label}“ ist eine ganze Zahl von {min} bis {max}. Nichts wurde gespeichert."
                    ),
                    (false, UiLanguage::Pl) => {
                        format!("„{label}” to liczba od {min} do {max}. Nic nie zapisano.")
                    }
                    (false, UiLanguage::En) => {
                        format!("“{label}” is a number from {min} to {max}. Nothing was saved.")
                    }
                    (false, UiLanguage::De) => format!(
                        "„{label}“ ist eine Zahl von {min} bis {max}. Nichts wurde gespeichert."
                    ),
                })
            })
    }
}

/// The item's next step: `answers` are the exercise and the set's form, as far as they came.
pub(crate) fn next(
    exercises: &[OwnExercise],
    unit: GymUnit,
    answers: &[&JsonValue],
    lang: UiLanguage,
) -> Result<Step, RpcError> {
    let Some(exercise) = answers.first() else {
        return Ok(Step::Ask(exercise_question(exercises, lang)));
    };
    let named = exercise_name(exercise.as_str().unwrap_or_default());
    let key = fold_key(&named);
    let own = exercises
        .iter()
        .find(|e| fold_key(&exercise_name(&e.name)) == key);
    let name = own.map_or(named, |e| e.name.clone());
    // Any name starts the first workout; a notebook with exercises was asked for one of them.
    if name.is_empty() || (own.is_none() && !exercises.is_empty()) {
        return Err(RpcError::invalid_params(say(
            lang,
            "Nie wybrano ćwiczenia. Nic nie zapisano.",
            "No exercise was chosen. Nothing was saved.",
            "Es wurde keine Übung ausgewählt. Nichts wurde gespeichert.",
        )));
    }
    match answers.get(1) {
        None => Ok(Step::Ask(set_question(
            &name,
            own.and_then(|e| e.last.as_ref()),
            unit,
            lang,
        ))),
        Some(form) => {
            let empty = Map::new();
            let values = form.as_object().unwrap_or(&empty);
            Ok(Step::Log(set_from(name, values, lang)?))
        }
    }
}

fn exercise_question(exercises: &[OwnExercise], lang: UiLanguage) -> JsonValue {
    if exercises.is_empty() {
        return json!({
            "kind": "ask",
            "prompt": say(lang, "Jakie ćwiczenie?", "Which exercise?", "Welche Übung?"),
            "placeholder": say(lang, "Przysiad", "Squat", "Kniebeuge"),
        });
    }
    let names: Vec<&str> = exercises.iter().map(|e| e.name.as_str()).collect();
    json!({
        "kind": "choose",
        "prompt": say(lang, "Wybierz ćwiczenie", "Choose an exercise", "Übung auswählen"),
        "options": names,
    })
}

/// The set's form, filled in with the exercise's last one: its weight and repetitions, or its
/// time or distance when that is how it is written.
fn set_question(
    exercise: &str,
    last: Option<&GymSetDto>,
    unit: GymUnit,
    lang: UiLanguage,
) -> JsonValue {
    let (unit, step) = match unit {
        GymUnit::Kg => ("kg", 2.5),
        GymUnit::Lb => ("lb", 5.0),
    };
    // (A weight written in the other unit comes converted, with all its decimals.)
    let weight = round2(last.and_then(|s| s.weight).unwrap_or(0.0));
    let reps = f64::from(last.and_then(|s| s.reps).unwrap_or(8).max(1));
    let time = last.and_then(|s| s.duration_sec);
    let fields = if let Some(km) = last.and_then(|s| s.distance_km) {
        let time = time.unwrap_or(0);
        vec![
            DISTANCE.field(round2(km), 0.5, "km", lang),
            MINUTES.field(f64::from(time / 60), 1.0, "min", lang),
            SECONDS.field(f64::from(time % 60), 5.0, "s", lang),
        ]
    } else if let Some(time) = time {
        vec![HOLD.field(f64::from(time), 5.0, "s", lang)]
    } else if last.is_some_and(|s| s.bodyweight) {
        vec![
            ADDED.field(weight, step, unit, lang),
            REPS.field(reps, 1.0, "", lang),
        ]
    } else {
        vec![
            WEIGHT.field(weight, step, unit, lang),
            REPS.field(reps, 1.0, "", lang),
        ]
    };
    let heading = say(lang, "Nowa seria", "New set", "Neuer Satz");
    json!({ "kind": "form", "title": format!("{heading}: {exercise}"), "fields": fields })
}

/// The set of the form's `values`, by the fields it has.
fn set_from(
    exercise: String,
    values: &Map<String, JsonValue>,
    lang: UiLanguage,
) -> Result<GymLogSetParams, RpcError> {
    let read = |number: &Number| number.read(values, lang);
    let mut set = GymLogSetParams {
        exercise,
        ..GymLogSetParams::default()
    };
    if values.contains_key(DISTANCE.key) {
        set.distance_km = Some(read(&DISTANCE)?);
        set.duration_sec = Some((read(&MINUTES)? * 60.0 + read(&SECONDS)?).round() as u32);
    } else if values.contains_key(HOLD.key) {
        set.duration_sec = Some(read(&HOLD)?.round() as u32);
    } else {
        set.bodyweight = values.contains_key(ADDED.key);
        set.weight = Some(read(if set.bodyweight { &ADDED } else { &WEIGHT })?);
        set.reps = Some(read(&REPS)?.round() as u32);
    }
    Ok(set)
}

/// What the item says once `set`, as the note has it, is written.
pub(crate) fn logged(exercise: &str, set: &str, lang: UiLanguage) -> String {
    let logged = say(lang, "Zapisano serię", "Set logged", "Satz eingetragen");
    format!("{logged}: {exercise} {set}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(name: &str, last: Option<GymSetDto>) -> OwnExercise {
        OwnExercise {
            name: name.into(),
            last,
        }
    }

    fn set() -> GymSetDto {
        GymSetDto {
            weight: None,
            reps: None,
            rpe: None,
            bodyweight: false,
            duration_sec: None,
            distance_km: None,
        }
    }

    /// The form of the exercise's next set, and the set as written when it is sent as it stands.
    fn form_and_set(last: Option<GymSetDto>, unit: GymUnit) -> (Vec<(String, f64)>, String) {
        let exercises = [own("Żabka", last)];
        let chosen = json!("żabka");
        let Ok(Step::Ask(form)) = next(&exercises, unit, &[&chosen], UiLanguage::Pl) else {
            panic!("no form");
        };
        assert_eq!(form["title"], "Nowa seria: Żabka");
        let fields: Vec<(String, f64)> = form["fields"]
            .as_array()
            .expect("fields")
            .iter()
            .map(|f| {
                let value = f["value"].as_f64().expect("a value");
                (f["key"].as_str().expect("a key").to_owned(), value)
            })
            .collect();
        let values = JsonValue::Object(
            fields
                .iter()
                .map(|(key, value)| (key.clone(), json!(value)))
                .collect(),
        );
        let Ok(Step::Log(set)) = next(&exercises, unit, &[&chosen, &values], UiLanguage::Pl) else {
            panic!("no set");
        };
        assert_eq!(set.exercise, "Żabka");
        let written = crate::gym::format_set_fragment(&set, unit, UiLanguage::Pl);
        (fields, written)
    }

    #[test]
    fn the_form_asks_for_what_the_last_set_was() {
        let field = |key: &str, value: f64| (key.to_owned(), value);
        for (last, unit, fields, written) in [
            (
                Some(GymSetDto {
                    weight: Some(82.5),
                    reps: Some(5),
                    ..set()
                }),
                GymUnit::Kg,
                vec![field("weight", 82.5), field("reps", 5.0)],
                "82,5 kg × 5",
            ),
            // Written as 225 lb.
            (
                Some(GymSetDto {
                    weight: Some(225.0 / 2.204_622_621_8),
                    reps: Some(5),
                    ..set()
                }),
                GymUnit::Kg,
                vec![field("weight", 102.06), field("reps", 5.0)],
                "102,06 kg × 5",
            ),
            (
                None,
                GymUnit::Lb,
                vec![field("weight", 0.0), field("reps", 8.0)],
                "1×8",
            ),
            (
                Some(GymSetDto {
                    weight: Some(-20.0),
                    reps: Some(8),
                    bodyweight: true,
                    ..set()
                }),
                GymUnit::Lb,
                vec![field("added", -20.0), field("reps", 8.0)],
                "MC-20 lb × 8",
            ),
            (
                Some(GymSetDto {
                    duration_sec: Some(45),
                    ..set()
                }),
                GymUnit::Kg,
                vec![field("hold", 45.0)],
                "45 s",
            ),
            (
                Some(GymSetDto {
                    distance_km: Some(5.0),
                    duration_sec: Some(1_640),
                    ..set()
                }),
                GymUnit::Kg,
                vec![
                    field("distance", 5.0),
                    field("minutes", 27.0),
                    field("seconds", 20.0),
                ],
                "5 km 27:20",
            ),
        ] {
            assert_eq!(form_and_set(last, unit), (fields, written.to_owned()));
        }
    }

    #[test]
    fn the_first_exercise_may_be_any_and_later_ones_and_numbers_out_of_bounds_are_refused() {
        let typed = json!("[[Martwy ciąg|Ciąg]]");
        let Ok(Step::Ask(form)) = next(&[], GymUnit::Kg, &[&typed], UiLanguage::Pl) else {
            panic!("no form");
        };
        assert_eq!(form["title"], "Nowa seria: Martwy ciąg");

        let exercises = [own("Żabka", None)];
        for chosen in [json!("Przysiad"), json!("  "), json!(3), JsonValue::Null] {
            let refused = next(&exercises, GymUnit::Kg, &[&chosen], UiLanguage::De);
            assert_eq!(
                refused.expect_err("refused").message,
                "Es wurde keine Übung ausgewählt. Nichts wurde gespeichert.",
                "{chosen}"
            );
        }
        let chosen = json!("Żabka");
        for (values, message) in [
            (
                json!({ "weight": 1e9, "reps": 5 }),
                "“Weight” is a number from 0 to 1000. Nothing was saved.",
            ),
            (
                json!({ "weight": 10 }),
                "“Reps” is a whole number from 1 to 1000. Nothing was saved.",
            ),
            (
                json!({ "weight": 10, "reps": 5.5 }),
                "“Reps” is a whole number from 1 to 1000. Nothing was saved.",
            ),
            (
                json!({ "hold": 45.5 }),
                "“Time” is a whole number from 1 to 86400. Nothing was saved.",
            ),
            (
                json!({ "distance": 5.25, "minutes": 27.5, "seconds": 30 }),
                "“Minutes” is a whole number from 0 to 1440. Nothing was saved.",
            ),
            (
                json!({ "distance": 5.25, "minutes": 27, "seconds": 30.5 }),
                "“Seconds” is a whole number from 0 to 59. Nothing was saved.",
            ),
            (
                json!({ "distance": "daleko" }),
                "“Distance” is a number from 0.1 to 1000. Nothing was saved.",
            ),
            (
                JsonValue::Null,
                "“Weight” is a number from 0 to 1000. Nothing was saved.",
            ),
        ] {
            let refused = next(&exercises, GymUnit::Kg, &[&chosen, &values], UiLanguage::En);
            assert_eq!(refused.expect_err("refused").message, message, "{values}");
        }
        // Polish/German whole-number refusal wording.
        assert_eq!(
            next(
                &exercises,
                GymUnit::Kg,
                &[&chosen, &json!({ "weight": 61.25, "reps": 5.5 })],
                UiLanguage::Pl
            )
            .expect_err("fractional reps refused in PL")
            .message,
            "„Powtórzenia” to liczba całkowita od 1 do 1000. Nic nie zapisano."
        );
        assert_eq!(
            next(
                &exercises,
                GymUnit::Kg,
                &[&chosen, &json!({ "weight": 61.25, "reps": 5.5 })],
                UiLanguage::De
            )
            .expect_err("fractional reps refused in DE")
            .message,
            "„Wiederholungen“ ist eine ganze Zahl von 1 bis 1000. Nichts wurde gespeichert."
        );
        // Decimal weights/distances and integer-valued float reps are accepted.
        let Ok(Step::Log(ok_weight)) = next(
            &exercises,
            GymUnit::Kg,
            &[&chosen, &json!({ "weight": 61.25, "reps": 7.0 })],
            UiLanguage::Pl,
        ) else {
            panic!("expected decimal weight + whole float reps to succeed");
        };
        assert_eq!((ok_weight.weight, ok_weight.reps), (Some(61.25), Some(7)));
        let Ok(Step::Log(ok_run)) = next(
            &exercises,
            GymUnit::Kg,
            &[
                &chosen,
                &json!({ "distance": 5.25, "minutes": 27.0, "seconds": 30.0 }),
            ],
            UiLanguage::Pl,
        ) else {
            panic!("expected decimal distance + whole minutes/seconds to succeed");
        };
        assert_eq!(
            (ok_run.distance_km, ok_run.duration_sec),
            (Some(5.25), Some(1650))
        );
    }
}
