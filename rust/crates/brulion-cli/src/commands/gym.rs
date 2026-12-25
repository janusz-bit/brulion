//! The gym (`commands_gym.cpp`, docs/SYNTAX.md §5 "Gym"): `gym volume`, `gym weights`,
//! `gym weigh`, `gym exercises`, `gym exercise` — run by the built-in gym extension
//! (`silownia.luau`, its commands `volume-report`, `weights`, `weight` and `catalog-search`) over
//! a dry-run [`NotebookHost`]: what `gym weigh` would write — a weigh-in at the end of a daily
//! note — goes through [`Call::edit`] like every other write of the command line (the lock,
//! `--dry-run`, `--diff`, a daily note made from its template).

use std::cell::RefCell;
use std::rc::Rc;

use brulion_dates::iso_date;
use brulion_extensions::builtin::builtin_extension;
use brulion_extensions::notebookhost::{DryWrite, NotebookHost};
use brulion_extensions::{Engine, Host, Limits, Variant, VariantExt, VariantMap, vtext};
use brulion_qt::{number_f, number_g};
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;
use brulion_wasm_plugins::{WasmEngine, WasmLimits, builtin_wasm_plugin};

use crate::commands::common::{
    extension_host_options, variant_array_json, variant_map_json, write_dry_changes,
};
use crate::context::Call;
use crate::types::{CommandResult, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_USAGE};

const GYM_ID: &str = "silownia";

/// Runs command `name` of the built-in gym extension with `args` (its `ctx.args`) over a dry-run
/// host; returns the result map and its dry writes, or `None` with `call.error`.
fn run_gym(
    call: &mut Call<'_>,
    name: &str,
    args: VariantMap,
) -> Option<(VariantMap, Vec<DryWrite>)> {
    let options = extension_host_options(call);
    let unit = call.str("unit");
    let nb = call.nb()?;
    let outcome: Result<(VariantMap, Vec<DryWrite>), (&'static str, String)> = nb
        .with_shared_parts(|vault, index| {
            let host = Rc::new(RefCell::new(NotebookHost::new(vault, index, options)));
            // The device's unit (Settings → Extensions → Gym) is the app's; here --unit says it.
            if unit == "kg" || unit == "lb" {
                let _ = host.borrow_mut().set_setting(GYM_ID, "unit", &vtext(unit));
            }
            let mut ctx = VariantMap::new();
            ctx.insert("page".into(), vtext(""));
            ctx.insert("selection".into(), vtext(""));
            ctx.insert("args".into(), Variant::Map(args));
            let r = if let Some(wasm_plugin) = builtin_wasm_plugin(GYM_ID) {
                let engine = WasmEngine::new();
                if let Err(error) = engine.start(
                    Rc::clone(&host) as Rc<RefCell<dyn Host>>,
                    WasmLimits::default(),
                ) {
                    return Err((
                        "engine_unavailable",
                        tr!("brulion::cli", "The WASM engine did not start: %1", error),
                    ));
                }
                let loaded = engine.load(&wasm_plugin);
                if !loaded.ok() {
                    return Err((
                        "extension_error",
                        tr!(
                            "brulion::cli",
                            "The gym extension does not load: %1",
                            loaded.error
                        ),
                    ));
                }
                engine.run_command(GYM_ID, name, &ctx)
            } else {
                let engine = Engine::new();
                if let Err(error) =
                    engine.start(Rc::clone(&host) as Rc<RefCell<dyn Host>>, Limits::default())
                {
                    return Err((
                        "engine_unavailable",
                        tr!("brulion::cli", "The Luau engine did not start: %1", error),
                    ));
                }
                let loaded = engine.load(&builtin_extension(GYM_ID));
                if !loaded.ok() {
                    return Err((
                        "extension_error",
                        tr!(
                            "brulion::cli",
                            "The gym extension does not load: %1",
                            loaded.error
                        ),
                    ));
                }
                engine.run_command(GYM_ID, name, &ctx)
            };
            if !r.ok() {
                let first = r.error.split('\n').next().unwrap_or("");
                return Err((
                    "extension_error",
                    tr!("brulion::cli", "The gym extension failed: %1", first),
                ));
            }
            let writes = host.borrow().dry_writes().to_vec();
            Ok((r.value.to_map(), writes))
        });
    match outcome {
        Ok(pair) => Some(pair),
        Err((code, message)) => {
            call.set_error(EXIT_INTERNAL, code, &message, Object::new());
            None
        }
    }
}

/// A number as the command line writes it for people: "1537.5", "82".
fn number(value: f64) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    let prec = if value == value.round() { 0 } else { 1 };
    number_f(rounded, prec)
}

pub(crate) fn gym_volume(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let weeks = call.integer("weeks", 12).clamp(1, 104);
    let mut args = VariantMap::new();
    args.insert("weeks".into(), Variant::Int(i64::from(weeks)));
    let Some((r, _)) = run_gym(call, "volume-report", args) else {
        return call.failed();
    };
    let o = variant_map_json(&r);
    let unit = o.value("unit").to_qstring();
    let avg = if o.value("average").is_double() {
        number(o.value("average").to_double())
    } else {
        "—".to_owned()
    };
    let last_sets = variant_array_json(r.get("sets").unwrap_or(&Variant::Null))
        .last()
        .map(Value::to_double)
        .unwrap_or(0.0);
    let mut text = format!(
        "{}\n",
        tr!(
            "brulion::cli",
            "This week: %1 %2 (average %3 %2), %4 sets",
            number(o.value("current").to_double()),
            unit,
            avg,
            number_g(last_sets, 6)
        )
    );
    if let Some(muscles) = o.value("muscles").as_array() {
        for v in muscles {
            let m_avg = if v.get("average").is_double() {
                number(v.get("average").to_double())
            } else {
                "—".to_owned()
            };
            text.push_str(&format!(
                "  {}: {} {} ({}, {})\n",
                v.get("name").to_qstring(),
                number(v.get("current").to_double()),
                unit,
                tr!(
                    "brulion::cli",
                    "%1 sets",
                    number_g(v.get("currentSets").to_double(), 6)
                ),
                tr!("brulion::cli", "average %1 %2", m_avg, unit)
            ));
        }
    }
    if let Some(unassigned) = o.value("unassigned").as_array()
        && !unassigned.is_empty()
    {
        let names: Vec<String> = unassigned.iter().map(Value::to_qstring).collect();
        text.push_str(&format!(
            "{}\n",
            tr!("brulion::cli", "No muscles known: %1", names.join(", "))
        ));
    }
    call.ok(o, &text)
}

pub(crate) fn gym_weights(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let mut args = VariantMap::new();
    for key in ["from", "to"] {
        if !call.has(key) {
            continue;
        }
        let Some(day) = call.date(&call.str(key)) else {
            return call.failed();
        };
        args.insert(key.into(), vtext(iso_date(day)));
    }
    let Some((r, _)) = run_gym(call, "weights", args) else {
        return call.failed();
    };
    let o = variant_map_json(&r);
    let mut text = String::new();
    if let Some(entries) = o.value("entries").as_array() {
        for e in entries {
            text.push_str(&format!(
                "{}  {} {}",
                e.get("date").to_qstring(),
                number(e.get("weight").to_double()),
                e.get("unit").to_qstring()
            ));
            if e.get("fat").is_double() {
                text.push_str(&format!("  {} %", number(e.get("fat").to_double())));
            }
            let notes = e.get("notes").to_qstring();
            if !notes.is_empty() {
                text.push_str(&format!("  {notes}"));
            }
            text.push('\n');
        }
    }
    if o.value("trend").is_double() {
        text.push_str(&format!(
            "{}\n",
            tr!(
                "brulion::cli",
                "Trend %1 %2",
                number(o.value("trend").to_double()),
                o.value("unit").to_qstring()
            )
        ));
    } else {
        text = format!(
            "{}\n",
            tr!(
                "brulion::cli",
                "No weigh-ins: \"- 82.5 kg #weight\" (#waga) in a daily note"
            )
        );
    }
    call.ok(o, &text)
}

pub(crate) fn gym_weigh(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let weight = call.str("weight");
    let mut args = VariantMap::new();
    if call.has("fat") {
        args.insert(
            "text".into(),
            vtext(format!("{weight} {} %", call.str("fat"))),
        );
    } else {
        args.insert("text".into(), vtext(&weight));
    }
    if call.has("note") {
        args.insert("notes".into(), vtext(call.str("note")));
    }
    let Some(day) = call.date(&call.str("date")) else {
        return call.failed();
    };
    if call.is_day_encrypted(day) {
        return call.failed();
    }
    args.insert("date".into(), vtext(iso_date(day)));
    let Some((r, dry_writes)) = run_gym(call, "weight", args) else {
        return call.failed();
    };
    if r.get("tone").map(Variant::to_qstring).as_deref() != Some("success") {
        let mut details = Object::new();
        details.insert("weight", weight.as_str());
        return call.fail(
            EXIT_USAGE,
            "bad_argument",
            &r.get("message")
                .map(Variant::to_qstring)
                .unwrap_or_default(),
            details,
        );
    }
    let Some(writes) = write_dry_changes(call, &dry_writes) else {
        return call.failed();
    };
    let date_str = r.get("date").map(Variant::to_qstring).unwrap_or_default();
    let line_str = r.get("line").map(Variant::to_qstring).unwrap_or_default();
    let mut o = Object::new();
    o.insert("date", date_str.as_str());
    o.insert("line", line_str.as_str());
    o.insert("writes", writes);
    call.ok(o, &format!("{date_str}: {line_str}\n"))
}

/// One exercise as `--format text` shows it: "back-squat  Przysiad ze sztangą — czworogłowe uda · sztanga".
fn exercise_line(e: &Object) -> String {
    let mut line = format!(
        "{}  {} — {}",
        e.value("id").to_qstring(),
        e.value("name").to_qstring(),
        e.value("muscles").to_qstring()
    );
    let equipment = e.value("equipmentName").to_qstring();
    if !equipment.is_empty() {
        line.push_str(&format!(" · {equipment}"));
    }
    line
}

pub(crate) fn gym_exercises(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let mut args = VariantMap::new();
    args.insert("query".into(), vtext(call.str("query")));
    args.insert(
        "limit".into(),
        Variant::Int(i64::from(call.integer("limit", 20).clamp(1, 2000))),
    );
    for (option, key) in [
        ("muscle", "muscle"),
        ("equipment", "equipment"),
        ("kind", "category"),
    ] {
        if call.has(option) {
            args.insert(key.into(), vtext(call.str(option)));
        }
    }
    let Some((r, _)) = run_gym(call, "catalog-search", args) else {
        return call.failed();
    };
    let unknown = r
        .get("unknown")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    if !unknown.is_empty() {
        let option = if unknown == "category" {
            "kind"
        } else {
            unknown.as_str()
        };
        let mut details = Object::new();
        details.insert("option", option);
        return call.fail(
            EXIT_USAGE,
            "bad_argument",
            &tr!(
                "brulion::cli",
                "The catalog has no such %1: %2",
                option,
                call.str(option)
            ),
            details,
        );
    }
    let o = variant_map_json(&r);
    let mut text = String::new();
    if let Some(exercises) = o.value("exercises").as_array() {
        for v in exercises {
            if let Some(e) = v.as_object() {
                text.push_str(&exercise_line(e));
                text.push('\n');
            }
        }
    }
    text.push_str(&format!(
        "{}\n",
        tr!("brulion::cli", "%1 found", o.value("total").to_int())
    ));
    call.ok(o, &text)
}

pub(crate) fn gym_exercise(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let id = call.str("id");
    let mut args = VariantMap::new();
    args.insert("id".into(), vtext(&id));
    let Some((r, _)) = run_gym(call, "catalog-search", args) else {
        return call.failed();
    };
    if r.contains_key("unknown") {
        let mut details = Object::new();
        details.insert("id", id.as_str());
        return call.fail(
            EXIT_NOT_FOUND,
            "exercise_not_found",
            &tr!("brulion::cli", "No exercise %1 in the catalog", id),
            details,
        );
    }
    let e = variant_array_json(r.get("exercises").unwrap_or(&Variant::Null))
        .into_iter()
        .next()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let mut text = format!("{}\n", exercise_line(&e));
    if let Some(instructions) = e.value("instructions").as_array() {
        for (i, step) in instructions.iter().enumerate() {
            text.push_str(&format!("{}. {}\n", i + 1, step.to_qstring()));
        }
    }
    call.ok(e, &text)
}
