//! Habits (`commands_habits.cpp`, docs/SYNTAX.md §5 "Habits"): `habit list`, `habit set`
//! (`habit tick`, `habit skip`) — run by the built-in habits plugin (`nawyki.wasm`, falling back
//! to `nawyki.luau`; its commands `list` and `set`) over a dry-run [`NotebookHost`]: what it
//! would write goes through [`Call::edit`] like every other write of the command line (the lock,
//! `--dry-run`, `--diff`, the hashes, a daily note made from its template).

use std::cell::RefCell;
use std::rc::Rc;

use brulion_dates::{TimeZone, iso_date};
use brulion_extensions::blockedit::plain_words;
use brulion_extensions::builtin::builtin_extension;
use brulion_extensions::notebookhost::{DryWrite, NotebookHost};
use brulion_extensions::{Engine, Host, Limits, Variant, VariantExt, VariantMap, vtext};
use brulion_markdown::{TaskStatus, VaultConfig as DialectConfig, parse_note};
use brulion_notebook::{day_note, dialect_config};
use brulion_qt::{number_f, simplified};
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;
use brulion_util::unicode::{case_fold, nfc};
use brulion_wasm_plugins::{WasmEngine, WasmLimits, builtin_wasm_plugin};

use crate::commands::common::{
    creating_journal, extension_host_options, line_text, variant_array_json,
};
use crate::context::Call;
use crate::notes::{is_file_on_disk, line_ref, trimmed};
use crate::types::{CommandResult, EXIT_CONFLICT, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_USAGE};

const HABITS_ID: &str = "nawyki";

/// The instructions `habit list` may take: it reads every check there is, about 33 000
/// instructions each. Ten daily habits checked for ten years take about an eighth of this. Only
/// for this command of the built-in extension; everything else, a notebook's own plugins too, runs
/// with [`WasmLimits::default`].
const LIST_FUEL: u64 = 10_000_000_000;

/// Runs command `name` of the built-in habits extension with `args` (its `ctx.args`) over a
/// dry-run host; returns the result map and its dry writes, or `None` with `call.error`.
fn run_habits(
    call: &mut Call<'_>,
    name: &str,
    args: VariantMap,
) -> Option<(VariantMap, Vec<DryWrite>)> {
    let options = extension_host_options(call);
    let nb = call.nb()?;
    let outcome: Result<(VariantMap, Vec<DryWrite>), (&'static str, String)> = nb
        .with_shared_parts(|vault, index| {
            let host = Rc::new(RefCell::new(NotebookHost::new(vault, index, options)));
            let mut ctx = VariantMap::new();
            ctx.insert("page".into(), vtext(""));
            ctx.insert("selection".into(), vtext(""));
            ctx.insert("args".into(), Variant::Map(args));
            let r = if let Some(wasm_plugin) = builtin_wasm_plugin(HABITS_ID) {
                let engine = WasmEngine::new();
                let mut limits = WasmLimits::default();
                if name == "list" {
                    limits.fuel = LIST_FUEL;
                }
                if let Err(error) = engine.start(Rc::clone(&host) as Rc<RefCell<dyn Host>>, limits)
                {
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
                            "The habits extension does not load: %1",
                            loaded.error
                        ),
                    ));
                }
                engine.run_command(HABITS_ID, name, &ctx)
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
                let loaded = engine.load(&builtin_extension(HABITS_ID));
                if !loaded.ok() {
                    return Err((
                        "extension_error",
                        tr!(
                            "brulion::cli",
                            "The habits extension does not load: %1",
                            loaded.error
                        ),
                    ));
                }
                engine.run_command(HABITS_ID, name, &ctx)
            };
            if !r.ok() {
                let first = r.error.split('\n').next().unwrap_or("");
                return Err((
                    "extension_error",
                    tr!("brulion::cli", "The habits extension failed: %1", first),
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

/// One line of `--format text`: "[x] Medytacja — codziennie — seria 5 (najdłuższa 12), 80 %".
fn habit_line(o: &Object) -> String {
    if o.contains_key("problem") {
        let detail = if o.value("problem").to_qstring() == "duplicate" {
            tr!(
                "brulion::cli",
                "defined twice: %1",
                o.value("ref").to_qstring()
            )
        } else {
            tr!(
                "brulion::cli",
                "schedule not understood: %1",
                o.value("schedule").to_qstring()
            )
        };
        return format!("? {} — {detail}", o.value("name").to_qstring());
    }
    let today = o.value("today");
    let mark = today.get("mark").to_qstring();
    let box_str = if mark == "done" {
        "[x]"
    } else if mark == "skipped" {
        "[-]"
    } else {
        "[ ]"
    };
    let streak = o.value("streak");
    let mut line = format!(
        "{box_str} {} — {} — {}",
        o.value("name").to_qstring(),
        o.value("scheduleText").to_qstring(),
        tr!(
            "brulion::cli",
            "streak %1 (longest %2)",
            streak.get("current").to_int(),
            streak.get("longest").to_int()
        )
    );
    if o.value("rate").is_double() {
        let pct = number_f((o.value("rate").to_double() * 100.0).round(), 0);
        line.push_str(&format!(", {pct} %"));
    }
    if o.contains_key("period") {
        let p = o.value("period");
        line.push_str(&format!(
            ", {}",
            tr!(
                "brulion::cli",
                "%1/%2 this period",
                p.get("done").to_int(),
                p.get("target").to_int()
            )
        ));
    }
    if today.get("due").to_bool() && mark != "done" {
        line.push_str(&format!(" — {}", tr!("brulion::cli", "due today")));
    }
    line
}

pub(crate) fn habit_list(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let Some(date) = call.date(&call.str("date")) else {
        return call.failed();
    };
    let days = call.integer("days", 7).clamp(0, 400);
    let mut args = VariantMap::new();
    args.insert("date".into(), vtext(iso_date(date)));
    args.insert("days".into(), Variant::Int(i64::from(days)));
    let Some((r, _)) = run_habits(call, "list", args) else {
        return call.failed();
    };
    let mut list = Vec::new();
    let mut text = String::new();
    for value in variant_array_json(r.get("habits").unwrap_or(&Variant::Null)) {
        let mut o = value.as_object().cloned().unwrap_or_default();
        if o.value("valid").to_bool() && !o.contains_key("rate") {
            o.insert("rate", Value::Null); // nothing expected yet
        }
        text.push_str(&habit_line(&o));
        text.push('\n');
        list.push(Value::Object(o));
    }
    if list.is_empty() {
        text = format!(
            "{}\n",
            tr!(
                "brulion::cli",
                "No habits: give a block the property habit:: (e.g. \"- Medytacja\" and \"  habit:: codziennie\")"
            )
        );
    }
    let mut out = Object::new();
    out.insert("date", iso_date(date));
    out.insert("habits", list);
    out.insert(
        "undefined",
        variant_array_json(r.get("undefined").unwrap_or(&Variant::Null)),
    );
    call.ok(out, &text)
}

/// The 0-based line of the check of habit `key` in the daily note `content` (-1: none) — of the
/// first with `mark` (done, skipped), else the first one ("open"); a check is a task tagged
/// `#nawyk` / `#habit` that defines no habit (docs/SYNTAX.md §5 "Habits").
fn check_line(
    content: &str,
    path: &str,
    config: &DialectConfig,
    time_zone: &TimeZone,
    key: &str,
    mark: &str,
) -> i64 {
    let note = parse_note(path, content, config, time_zone);
    let mut first = -1;
    for b in &note.blocks {
        let Some(task) = &b.task else {
            continue;
        };
        if !b.tags.iter().any(|t| t == "nawyk" || t == "habit")
            || b.properties.contains_key("habit")
            || b.properties.contains_key("nawyk")
        {
            continue;
        }
        if simplified(&case_fold(&nfc(&plain_words(&task.text)))) != key {
            continue;
        }
        let m = match task.status {
            TaskStatus::Done => "done",
            TaskStatus::Cancelled => "skipped",
            _ => "open",
        };
        let line = i64::try_from(b.line).unwrap_or(-1);
        if first < 0 {
            first = line;
        }
        if mark != "open" && m == mark {
            return line;
        }
    }
    first
}

pub(crate) fn habit_set(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let name = trimmed(&call.text("name")).to_owned();
    // The day is told about after the name (a name no habit has comes first, as it always did).
    let date = call.date(&call.str("date"));
    let date_error = call.error.take();
    if date.is_some_and(|day| call.is_day_encrypted(day)) {
        return call.failed();
    }
    let mut args = VariantMap::new();
    args.insert("name".into(), vtext(&name));
    args.insert("state".into(), vtext(call.str("state")));
    args.insert("date".into(), vtext(date.map(iso_date).unwrap_or_default()));
    let Some((r, writes)) = run_habits(call, "set", args) else {
        return call.failed();
    };
    let error = r.get("error").map(Variant::to_qstring).unwrap_or_default();
    if error == "bad_argument" {
        let mut details = Object::new();
        details.insert("state", call.str("state"));
        return call.fail(
            EXIT_USAGE,
            "bad_argument",
            &tr!(
                "brulion::cli",
                "The state is done, skipped or open (also: zrobione, pominięte, brak; erledigt, übersprungen, offen)"
            ),
            details,
        );
    }
    if error == "habit_not_found" {
        let mut details = Object::new();
        details.insert("name", name.as_str());
        details.insert(
            "habits",
            variant_array_json(r.get("habits").unwrap_or(&Variant::Null)),
        );
        return call.fail(
            EXIT_NOT_FOUND,
            "habit_not_found",
            &tr!("brulion::cli", "No habit named %1", name),
            details,
        );
    }
    let Some(date) = date else {
        call.error = date_error;
        return call.failed();
    };
    if error == "bad_name" {
        return call.fail(
            EXIT_USAGE,
            "bad_name",
            &tr!(
                "brulion::cli",
                "The habit's name cannot be written as a check"
            ),
            Object::new(),
        );
    }
    if !error.is_empty() {
        return call.fail(
            EXIT_INTERNAL,
            "extension_error",
            &r.get("message")
                .map(Variant::to_qstring)
                .unwrap_or_default(),
            Object::new(),
        );
    }
    if writes.len() > 1 {
        return call.fail(
            EXIT_INTERNAL,
            "extension_error",
            &tr!(
                "brulion::cli",
                "The habits extension wrote more than one note"
            ),
            Object::new(),
        );
    }
    let (path, exists_on_disk, dialect) = {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let path = if writes.is_empty() {
            day_note(nb.vault(), date).to_open().to_owned()
        } else {
            writes[0].path.clone()
        };
        let exists = is_file_on_disk(nb.vault(), &path);
        let dialect = dialect_config(nb.vault().config());
        (path, exists, dialect)
    };
    let habit_name = r.get("habit").map(Variant::to_qstring).unwrap_or_default();
    let mark = r.get("mark").map(Variant::to_qstring).unwrap_or_default();
    let before = r.get("before").map(Variant::to_qstring).unwrap_or_default();
    let key = r.get("key").map(Variant::to_qstring).unwrap_or_default();
    let date_iso = iso_date(date);
    let answer = |mut o: Object, line: i64| -> Object {
        o.insert("habit", habit_name.as_str());
        o.insert("date", date_iso.as_str());
        o.insert("mark", mark.as_str());
        o.insert("before", before.as_str());
        o.insert("line", line);
        o
    };
    // Nothing to write on a day without a note ("open"): no note created for it.
    if writes.is_empty() && !exists_on_disk {
        let mut base = Object::new();
        base.insert("path", path.as_str());
        base.insert("changed", false);
        base.insert("created", false);
        return call.ok(answer(base, -1), "");
    }
    let options = creating_journal(call, &path);
    let Some(written) = call.edit(&path, options, &mut |content, _exists, diag| {
        if writes.is_empty() {
            return Some(content.to_owned());
        }
        let w = &writes[0];
        if w.existed && content != w.before {
            let mut details = Object::new();
            details.insert("path", path.as_str());
            diag.set_error(
                EXIT_CONFLICT,
                "concurrent_change",
                &tr!(
                    "brulion::cli",
                    "%1 kept changing while it was written (another program writes it): try again",
                    path
                ),
                details,
            );
            return None;
        }
        Some(w.after.clone())
    }) else {
        return call.failed();
    };
    let time_zone = call.ctx.now().time_zone;
    let line = check_line(&written.after, &path, &dialect, &time_zone, &key, &mark);
    let mut o = answer(call.write_json(&written), line);
    if line >= 0 {
        o.insert("ref", line_ref(&path, &written.after, line));
    }
    let text = if line >= 0 {
        line_text(&written.after, line)
    } else {
        String::new()
    };
    call.ok(o, &text)
}

pub(crate) fn habit_tick(call: &mut Call<'_>) -> CommandResult {
    call.args.insert("state", "done");
    habit_set(call)
}

pub(crate) fn habit_skip(call: &mut Call<'_>) -> CommandResult {
    call.args.insert("state", "skipped");
    habit_set(call)
}
